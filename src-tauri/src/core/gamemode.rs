pub mod mako;

use crate::core::archive::compress_entries_windows_style;
use crate::core::decky_diagnostics::{self, DeckyDiagnostics};
#[cfg(target_os = "linux")]
use crate::core::archive::{extract_archive_windows_style, inspect_archive};
use crate::core::decky_i18n::{
    self, I18nPack,
};
#[cfg(target_os = "linux")]
use crate::core::env::resolve_data_dir;
use crate::core::env::resolve_home_dir;
use crate::core::error::{CoreError, CoreResult};
#[cfg(target_os = "linux")]
use crate::core::host_cmd::host_command;
use crate::core::network::{collect_proxy_overlay_status, parse_resolv_conf, parse_ss_listening};
use crate::core::steam::{
    dir_size_no_symlinks, discover_steam_libraries, parse_appmanifest_acf,
};
use crate::core::system_ops::{expand_user_path, validate_pkexec_systemctl_action_args};
use crate::core::updater::{
    decode_hex_32, encode_hex, is_newer_version, sanitize_owner_repo, DEFAULT_GITCODE_OWNER_REPO,
    GITHUB_OWNER_REPO,
};
#[cfg(target_os = "linux")]
use crate::core::updater::{concise_curl_stderr, parse_http_redirect_header};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use subtle::ConstantTimeEq;

const PLUGINS_CATALOG_TAG: &str = "plugins-catalog";
#[cfg(target_os = "linux")]
const PLUGINS_CATALOG_FILE: &str = "plugins-catalog.json";
#[cfg(target_os = "linux")]
const I18N_PACKS_CACHE_FILE: &str = "i18n-packs.json";
const MAX_DIR_WALK_ENTRIES: usize = 25_000;
const LOSSLESS_SCALING_APPID: u64 = 993090;
pub const DECKY_SYSTEMD_UNIT_PATH: &str = "/etc/systemd/system/plugin_loader.service";
pub const DECKY_SAFEMODE_MANIFEST_FILE: &str = ".lindeck-safemode.json";
#[cfg(any(target_os = "linux", test))]
pub const STEAMOS_ATOMIC_DECKY_LOADER_KEEP_PATH: &str =
    "/etc/atomic-update.conf.d/lindeck-decky-loader.conf";

#[cfg(target_os = "linux")]
const GAMEMODE_USER_AGENT: &str = "LinDeck/0.8";

#[cfg(any(target_os = "linux", test))]
pub const ROOT_DECKY_HELPER_DIR: &str = "/etc/lindeck";
pub const ROOT_DECKY_HELPER_PATH: &str = "/etc/lindeck/decky-plugin-op.sh";
#[cfg(any(target_os = "linux", test))]
pub const ROOT_DECKY_MARKER_PATH: &str = "/etc/lindeck/polkit-enabled.json";
pub const DECKY_POLKIT_RULE_PATH: &str = "/etc/polkit-1/rules.d/49-lindeck-decky.rules";
#[cfg(any(target_os = "linux", test))]
pub const STEAMOS_ATOMIC_KEEP_PATH: &str = "/etc/atomic-update.conf.d/lindeck-polkit.conf";

/// Compile-time constant privileged helper script for Decky plugin & service operations.
/// ZERO dynamic string interpolation: all user-provided arguments are validated
/// both in Rust and inside this static script before any filesystem or systemd mutation.
/// Tier-1 passwordless-eligible script: ALWAYS rejects `"flags": ["root"]` plugins!
#[cfg(any(target_os = "linux", test))]
const DECKY_PLUGIN_HELPER_SCRIPT: &str = r##"#!/usr/bin/bash
set -euo pipefail
umask 077

WORK_DIR="$(mktemp -d /tmp/lindeck-op.XXXXXX)"
cleanup() {
  rm -rf -- "${WORK_DIR}"
}
trap cleanup EXIT

if [[ -z "${PKEXEC_UID:-}" ]] || ! [[ "${PKEXEC_UID}" =~ ^[0-9]+$ ]] || [[ "${PKEXEC_UID}" -eq 0 ]]; then
  echo "Must be invoked via pkexec by a non-root user" >&2
  exit 1
fi

PASSWD_LINE="$(getent passwd "${PKEXEC_UID}")"
USER_GID="$(printf '%s' "${PASSWD_LINE}" | cut -d: -f4)"
USER_HOME="$(printf '%s' "${PASSWD_LINE}" | cut -d: -f6)"
if ! [[ "${USER_GID}" =~ ^[0-9]+$ ]]; then
  echo "Failed to resolve valid user GID" >&2
  exit 1
fi
if [[ -z "${USER_HOME}" || "${USER_HOME}" == "/" || ! -d "${USER_HOME}" || -L "${USER_HOME}" ]]; then
  echo "Failed to resolve valid non-symlink user home directory" >&2
  exit 1
fi
REAL_HOME="$(realpath -e -- "${USER_HOME}")"

ACTION="${1:-}"

validate_dir_name() {
  local name="${1:-}"
  if [[ -z "${name}" || "${#name}" -gt 96 ]]; then
    echo "Invalid plugin directory name length" >&2
    exit 1
  fi
  if [[ "${name}" != "${name## }" || "${name}" != "${name%% }" ]]; then
    echo "Leading or trailing whitespace rejected in plugin directory name" >&2
    exit 1
  fi
  if [[ "${name}" == */* || "${name}" == *".."* || "${name}" == -* || "${name}" == .* ]]; then
    echo "Unsafe plugin directory name rejected" >&2
    exit 1
  fi
  if ! [[ "${name}" =~ ^[A-Za-z0-9][A-Za-z0-9._\ -]*$ ]]; then
    echo "Plugin directory name contains disallowed characters" >&2
    exit 1
  fi
}

HOMEBREW_DIR="${USER_HOME}/homebrew"
PLUGINS_DIR="${HOMEBREW_DIR}/plugins"
DISABLED_DIR="${HOMEBREW_DIR}/plugins_disabled"

check_homebrew_dirs() {
  for d in "${HOMEBREW_DIR}" "${PLUGINS_DIR}" "${DISABLED_DIR}"; do
    if [[ -L "${d}" ]]; then
      echo "Refusing to operate on symlink directory: ${d}" >&2
      exit 1
    fi
  done
}

verify_plugin_loader_before_start() {
  python3 - "${USER_HOME}" "${REAL_HOME}" <<'PY'
import os, stat, sys

user_home, real_home = sys.argv[1], sys.argv[2]
if os.path.islink(user_home):
    raise SystemExit(f"Refusing symlink home directory: {user_home}")

dir_flags = os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW
home_fd = os.open(real_home, dir_flags)
try:
    hb_fd = os.open("homebrew", dir_flags, dir_fd=home_fd)
    try:
        svc_fd = os.open("services", dir_flags, dir_fd=hb_fd)
        try:
            svc_st = os.fstat(svc_fd)
            if not stat.S_ISDIR(svc_st.st_mode) or svc_st.st_uid != 0 or svc_st.st_gid != 0 or (svc_st.st_mode & 0o022) != 0:
                raise SystemExit("Decky 的 ~/homebrew/services 目录归属或写入权限不安全，请先在「找回小插头」检查并修复。")
            bin_fd = os.open("PluginLoader", os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK, dir_fd=svc_fd)
            try:
                bin_st = os.fstat(bin_fd)
                if not stat.S_ISREG(bin_st.st_mode) or bin_st.st_uid != 0 or bin_st.st_nlink != 1 or bin_st.st_mode & 0o022:
                    raise SystemExit("PluginLoader 归属、链接或写入权限异常，请安装校验过的正式版。")
                hdr = os.read(bin_fd, 20)
                if not (1048576 <= bin_st.st_size <= 268435456 and hdr[:6] == b"\x7fELF\x02\x01" and hdr[18:20] == b"\x3e\x00"):
                    raise SystemExit("PluginLoader 文件格式异常，请安装校验过的正式版。")
                if not bin_st.st_mode & 0o111:
                    raise SystemExit("PluginLoader 缺少执行权限，请先离线修复服务与 CEF。")
            finally:
                os.close(bin_fd)
        finally:
            os.close(svc_fd)
    finally:
        os.close(hb_fd)
finally:
    os.close(home_fd)

sys_dir_fd = os.open("/etc/systemd/system", dir_flags)
try:
    unit_fd = os.open("plugin_loader.service", os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK, dir_fd=sys_dir_fd)
    try:
        unit_st = os.fstat(unit_fd)
        if not stat.S_ISREG(unit_st.st_mode) or unit_st.st_uid != 0 or (unit_st.st_mode & 0o022) != 0:
            raise SystemExit("Unsafe plugin_loader.service unit file ownership or permissions")
        with os.fdopen(unit_fd, "r", encoding="utf-8", errors="strict") as f:
            unit_text = f.read(65536)
    except Exception:
        try:
            os.close(unit_fd)
        except OSError:
            pass
        raise
finally:
    os.close(sys_dir_fd)

allowed_exec = {
    f"{user_home}/homebrew/services/PluginLoader",
    f"{real_home}/homebrew/services/PluginLoader",
}
exec_starts = []
for raw_line in unit_text.splitlines():
    line = raw_line.strip()
    if not line or line.startswith("#") or line.startswith(";"):
        continue
    if line.startswith("ExecStart="):
        exec_starts.append(line.split("=", 1)[1].strip())

if not exec_starts or any(val not in allowed_exec for val in exec_starts):
    raise SystemExit("plugin_loader.service ExecStart mismatch; refusing to start service")
PY
}

restart_decky() {
  if systemctl list-unit-files plugin_loader.service --no-legend 2>/dev/null | grep -q "plugin_loader.service"; then
    verify_plugin_loader_before_start
    systemctl restart plugin_loader.service
  fi
}

case "${ACTION}" in
  ping)
    echo "lindeck-polkit-ok"
    ;;

  service)
    SVC_ACT="${2:-}"
    case "${SVC_ACT}" in
      start|restart)
        verify_plugin_loader_before_start
        systemctl "${SVC_ACT}" plugin_loader.service
        ;;
      stop)
        systemctl stop plugin_loader.service
        ;;
      *)
        echo "Unsupported Decky service action: ${SVC_ACT}" >&2
        exit 1
        ;;
    esac
    ;;

  revoke-polkit)
    rm -f -- \
      /etc/polkit-1/rules.d/49-lindeck-decky.rules \
      /etc/atomic-update.conf.d/lindeck-polkit.conf \
      /etc/lindeck/polkit-enabled.json \
      /etc/lindeck/decky-plugin-op.sh
    rmdir -- /etc/lindeck 2>/dev/null || true
    sleep 0.3
    ;;

  install|install-no-restart)
    DIR_NAME="${2:-}"
    validate_dir_name "${DIR_NAME}"
    check_homebrew_dirs
    verify_plugin_loader_before_start
    STAGING_SRC="${3:-}"
    if [[ -z "${STAGING_SRC}" || ! -d "${STAGING_SRC}" || -L "${STAGING_SRC}" ]]; then
      echo "Invalid staging directory" >&2
      exit 1
    fi
    REAL_SRC="$(realpath -e -- "${STAGING_SRC}")"
    case "${REAL_SRC}" in
      "${REAL_HOME}/"*"/lindeck/plugins/staging/"*)
        ;;
      *)
        echo "Staging path outside allowed lindeck staging directory" >&2
        exit 1
        ;;
    esac

    # Strictly copy, validate, harden, and atomically commit via O_NOFOLLOW + dir_fd (zero pathname TOCTOU)
    python3 - "${REAL_HOME}" "${DIR_NAME}" "${REAL_SRC}" "${WORK_DIR}" "${PKEXEC_UID}" "${USER_GID}" "0" <<'PY'
import json, os, secrets, shutil, stat, subprocess, sys

real_home, dir_name, real_src, work_dir = sys.argv[1], sys.argv[2], sys.argv[3], sys.argv[4]
uid, gid, allow_root = int(sys.argv[5]), int(sys.argv[6]), sys.argv[7] == "1"
dir_flags = os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW

def strip_acl_fd(fd):
    if hasattr(os, "removexattr"):
        proc_fd = f"/proc/self/fd/{fd}"
        for attr in ("system.posix_acl_access", "system.posix_acl_default"):
            try:
                os.removexattr(proc_fd, attr)
            except OSError:
                pass

def lexical_under_root(parent_rel, target):
    if not target or os.path.isabs(target) or "\0" in target:
        return None
    parts = list(parent_rel)
    for comp in target.split("/"):
        if comp in ("", "."):
            continue
        if comp == "..":
            if not parts:
                return None
            parts.pop()
        else:
            parts.append(comp)
    return parts

def copy_nofollow_dir_to_work(src_fd, dst_dir, rel_parts, symlinks):
    for entry in os.listdir(src_fd):
        if entry in (".", ".."):
            continue
        st = os.lstat(entry, dir_fd=src_fd)
        dst_path = os.path.join(dst_dir, entry)
        if stat.S_ISLNK(st.st_mode):
            tgt = os.readlink(entry, dir_fd=src_fd)
            resolved_parts = lexical_under_root(rel_parts, tgt)
            if resolved_parts is None:
                raise SystemExit(f"Absolute or escaping symlink rejected: {'/'.join(rel_parts + [entry])}")
            os.symlink(tgt, dst_path)
            symlinks.append((rel_parts + [entry], tgt))
        elif stat.S_ISDIR(st.st_mode):
            os.mkdir(dst_path, 0o755)
            sub_fd = os.open(entry, dir_flags, dir_fd=src_fd)
            try:
                copy_nofollow_dir_to_work(sub_fd, dst_path, rel_parts + [entry], symlinks)
            finally:
                os.close(sub_fd)
            try:
                os.utime(dst_path, ns=(st.st_atime_ns, st.st_mtime_ns), follow_symlinks=False)
            except OSError:
                pass
        elif stat.S_ISREG(st.st_mode):
            norm_mode = 0o755 if (st.st_mode & 0o111) else 0o644
            rfd = os.open(entry, os.O_RDONLY | os.O_NOFOLLOW, dir_fd=src_fd)
            try:
                rst = os.fstat(rfd)
                if not stat.S_ISREG(rst.st_mode):
                    raise SystemExit(f"Non-regular file rejected: {entry}")
                wfd = os.open(dst_path, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, norm_mode)
                try:
                    while True:
                        chunk = os.read(rfd, 131072)
                        if not chunk:
                            break
                        mv = memoryview(chunk)
                        off = 0
                        while off < len(mv):
                            off += os.write(wfd, mv[off:])
                    os.fchmod(wfd, norm_mode)
                finally:
                    os.close(wfd)
            finally:
                os.close(rfd)
            try:
                os.utime(dst_path, ns=(st.st_atime_ns, st.st_mtime_ns), follow_symlinks=False)
            except OSError:
                pass
        else:
            raise SystemExit(f"Unsupported special file rejected: {'/'.join(rel_parts + [entry])}")

safe_stage = os.path.join(work_dir, "staged_plugin")
os.mkdir(safe_stage, 0o755)
symlinks = []
src_fd = os.open(real_src, dir_flags)
try:
    copy_nofollow_dir_to_work(src_fd, safe_stage, [], symlinks)
finally:
    os.close(src_fd)

# Validate plugin.json and symlinks inside root-owned 0700 WORK_DIR
pj_fd = os.open(os.path.join(safe_stage, "plugin.json"), os.O_RDONLY | os.O_NOFOLLOW)
try:
    pj_st = os.fstat(pj_fd)
    if not stat.S_ISREG(pj_st.st_mode) or pj_st.st_size > 1048576:
        raise SystemExit("Staging directory missing regular plugin.json")
    with os.fdopen(pj_fd, "r", encoding="utf-8") as f:
        manifest = json.load(f)
except Exception:
    try:
        os.close(pj_fd)
    except OSError:
        pass
    raise

flags = manifest.get("flags") or []
if isinstance(flags, list) and not allow_root:
    if any(isinstance(x, str) and x.strip().lower() == "root" for x in flags):
        raise SystemExit("Refusing root-flagged plugin in passwordless helper; explicit authorization required")

safe_real = os.path.realpath(safe_stage)
for rel_parts, _ in symlinks:
    full = os.path.join(safe_stage, *rel_parts)
    resolved = os.path.realpath(full)
    if not (resolved == safe_real or resolved.startswith(safe_real + os.sep)):
        raise SystemExit(f"Escaping symlink rejected: {'/'.join(rel_parts)}")

if shutil.which("setfacl"):
    subprocess.run(["setfacl", "-RPb", "--", safe_stage], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

def harden_work_dir(cur_dir):
    dfd = os.open(cur_dir, dir_flags)
    try:
        strip_acl_fd(dfd)
        os.fchown(dfd, 0, 0)
        os.fchmod(dfd, 0o755)
        for entry in os.listdir(dfd):
            full = os.path.join(cur_dir, entry)
            st = os.lstat(entry, dir_fd=dfd)
            if stat.S_ISLNK(st.st_mode):
                os.chown(entry, 0, 0, dir_fd=dfd, follow_symlinks=False)
            elif stat.S_ISDIR(st.st_mode):
                harden_work_dir(full)
            elif stat.S_ISREG(st.st_mode):
                norm_mode = 0o755 if (st.st_mode & 0o111) else 0o644
                ffd = os.open(entry, os.O_RDONLY | os.O_NOFOLLOW, dir_fd=dfd)
                try:
                    strip_acl_fd(ffd)
                    os.fchown(ffd, 0, 0)
                    os.fchmod(ffd, norm_mode)
                finally:
                    os.close(ffd)
    finally:
        os.close(dfd)

harden_work_dir(safe_stage)

def copy_work_to_dir_fd(src_dir, dst_fd):
    for entry in os.listdir(src_dir):
        full = os.path.join(src_dir, entry)
        st = os.lstat(full)
        if stat.S_ISLNK(st.st_mode):
            tgt = os.readlink(full)
            os.symlink(tgt, entry, dir_fd=dst_fd)
            os.chown(entry, 0, 0, dir_fd=dst_fd, follow_symlinks=False)
        elif stat.S_ISDIR(st.st_mode):
            os.mkdir(entry, 0o755, dir_fd=dst_fd)
            sub_fd = os.open(entry, dir_flags, dir_fd=dst_fd)
            try:
                strip_acl_fd(sub_fd)
                os.fchown(sub_fd, 0, 0)
                os.fchmod(sub_fd, 0o755)
                copy_work_to_dir_fd(full, sub_fd)
            finally:
                os.close(sub_fd)
        elif stat.S_ISREG(st.st_mode):
            norm_mode = 0o755 if (st.st_mode & 0o111) else 0o644
            wfd = os.open(entry, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, norm_mode, dir_fd=dst_fd)
            try:
                with open(full, "rb") as rf:
                    while True:
                        chunk = rf.read(131072)
                        if not chunk:
                            break
                        mv = memoryview(chunk)
                        off = 0
                        while off < len(mv):
                            off += os.write(wfd, mv[off:])
                strip_acl_fd(wfd)
                os.fchown(wfd, 0, 0)
                os.fchmod(wfd, norm_mode)
            finally:
                os.close(wfd)

def rmtree_at(parent_fd, name):
    st = os.lstat(name, dir_fd=parent_fd)
    if stat.S_ISLNK(st.st_mode):
        raise SystemExit(f"Refusing to remove symlink: {name}")
    if stat.S_ISDIR(st.st_mode):
        sub_fd = os.open(name, dir_flags, dir_fd=parent_fd)
        try:
            for entry in os.listdir(sub_fd):
                est = os.lstat(entry, dir_fd=sub_fd)
                if stat.S_ISDIR(est.st_mode) and not stat.S_ISLNK(est.st_mode):
                    rmtree_at(sub_fd, entry)
                else:
                    os.unlink(entry, dir_fd=sub_fd)
        finally:
            os.close(sub_fd)
        os.rmdir(name, dir_fd=parent_fd)
    else:
        os.unlink(name, dir_fd=parent_fd)

rand_hex = secrets.token_hex(8)
tmp_name = f".{dir_name}.lindeck_new.{rand_hex}"
old_name = f".{dir_name}.lindeck_old.{rand_hex}"

home_fd = os.open(real_home, dir_flags)
try:
    try:
        hb_fd = os.open("homebrew", dir_flags, dir_fd=home_fd)
    except FileNotFoundError:
        os.mkdir("homebrew", 0o755, dir_fd=home_fd)
        hb_fd = os.open("homebrew", dir_flags, dir_fd=home_fd)
        os.fchown(hb_fd, uid, gid)
        os.fchmod(hb_fd, 0o755)
    try:
        try:
            pl_fd = os.open("plugins", dir_flags, dir_fd=hb_fd)
        except FileNotFoundError:
            os.mkdir("plugins", 0o755, dir_fd=hb_fd)
            pl_fd = os.open("plugins", dir_flags, dir_fd=hb_fd)
            os.fchown(pl_fd, 0, 0)
            os.fchmod(pl_fd, 0o755)
        try:
            os.mkdir(tmp_name, 0o700, dir_fd=pl_fd)
            tmp_fd = os.open(tmp_name, dir_flags, dir_fd=pl_fd)
            try:
                strip_acl_fd(tmp_fd)
                os.fchown(tmp_fd, 0, 0)
                os.fchmod(tmp_fd, 0o755)
                copy_work_to_dir_fd(safe_stage, tmp_fd)
            finally:
                os.close(tmp_fd)

            had_old = False
            try:
                tst = os.lstat(dir_name, dir_fd=pl_fd)
                if stat.S_ISLNK(tst.st_mode):
                    raise SystemExit("Refusing to overwrite symlink target")
                os.rename(dir_name, old_name, src_dir_fd=pl_fd, dst_dir_fd=pl_fd)
                had_old = True
            except FileNotFoundError:
                pass
            os.rename(tmp_name, dir_name, src_dir_fd=pl_fd, dst_dir_fd=pl_fd)
            if had_old:
                rmtree_at(pl_fd, old_name)
        finally:
            os.close(pl_fd)

        try:
            dis_fd = os.open("plugins_disabled", dir_flags, dir_fd=hb_fd)
            try:
                try:
                    dst = os.lstat(dir_name, dir_fd=dis_fd)
                    if stat.S_ISDIR(dst.st_mode) and not stat.S_ISLNK(dst.st_mode):
                        rmtree_at(dis_fd, dir_name)
                except FileNotFoundError:
                    pass
            finally:
                os.close(dis_fd)
        except FileNotFoundError:
            pass
    finally:
        os.close(hb_fd)
finally:
    os.close(home_fd)
PY

    if [[ "${ACTION}" == "install" ]]; then
      restart_decky
    fi
    ;;

  i18n-apply)
    DIR_NAME="${2:-}"
    STATE="${3:-}"
    STAGING_I18N="${4:-}"
    RESTART_MODE="${5:-}"
    REFRESH_MODE="${6:-keep-orig}"
    validate_dir_name "${DIR_NAME}"
    check_homebrew_dirs
    case "${STATE}" in
      enabled) PARENT_SUB="plugins" ;;
      disabled) PARENT_SUB="plugins_disabled" ;;
      *)
        echo "Invalid plugin state for i18n-apply: ${STATE}" >&2
        exit 1
        ;;
    esac
    case "${REFRESH_MODE}" in
      ""|keep-orig|refresh-orig) ;;
      *)
        echo "Invalid refresh mode for i18n-apply: ${REFRESH_MODE}" >&2
        exit 1
        ;;
    esac
    if [[ -z "${STAGING_I18N}" || ! -d "${STAGING_I18N}" || -L "${STAGING_I18N}" ]]; then
      echo "Invalid i18n staging directory" >&2
      exit 1
    fi
    REAL_I18N="$(realpath -e -- "${STAGING_I18N}")"
    case "${REAL_I18N}" in
      "${REAL_HOME}/"*"/lindeck/plugins/staging/i18n-"*)
        ;;
      *)
        echo "i18n staging path outside allowed staging prefix" >&2
        exit 1
        ;;
    esac

    python3 - "${REAL_HOME}" "${PARENT_SUB}" "${DIR_NAME}" "${REAL_I18N}" "${WORK_DIR}" "${REFRESH_MODE}" <<'PY'
import hashlib, json, os, secrets, stat, sys

real_home, parent_sub, dir_name, real_i18n, work_dir, refresh_mode = sys.argv[1:7]

def read_regular_nofollow(path_or_name, max_bytes, dir_fd=None):
    fd = os.open(path_or_name, os.O_RDONLY | os.O_NOFOLLOW, dir_fd=dir_fd)
    try:
        st = os.fstat(fd)
        if not stat.S_ISREG(st.st_mode):
            raise SystemExit(f"Refusing non-regular file: {path_or_name}")
        if st.st_size > max_bytes:
            raise SystemExit(f"File exceeds size limit ({st.st_size} > {max_bytes}): {path_or_name}")
        chunks = []
        total = 0
        while True:
            b = os.read(fd, 65536)
            if not b:
                break
            total += len(b)
            if total > max_bytes:
                raise SystemExit(f"File grew beyond size limit: {path_or_name}")
            chunks.append(b)
        return b"".join(chunks)
    finally:
        os.close(fd)

def atomic_write_dir_fd(parent_fd, target_name, data):
    try:
        st = os.lstat(target_name, dir_fd=parent_fd)
        if stat.S_ISLNK(st.st_mode):
            raise SystemExit(f"Refusing symlink target: {target_name}")
    except FileNotFoundError:
        pass
    tmp_name = f".{target_name}.lindeck.{secrets.token_hex(8)}"
    fd = os.open(tmp_name, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o644, dir_fd=parent_fd)
    try:
        mv = memoryview(data)
        off = 0
        while off < len(mv):
            off += os.write(fd, mv[off:])
        os.fchown(fd, 0, 0)
        os.fchmod(fd, 0o644)
        os.fsync(fd)
    except Exception:
        os.close(fd)
        try:
            os.unlink(tmp_name, dir_fd=parent_fd)
        except OSError:
            pass
        raise
    os.close(fd)
    os.replace(tmp_name, target_name, src_dir_fd=parent_fd, dst_dir_fd=parent_fd)

# Step 1: Copy staged user files into root-owned 0700 WORK_DIR via O_NOFOLLOW BEFORE validation/destination writes
dir_flags = os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW
i18n_fd = os.open(real_i18n, dir_flags)
try:
    i18n_dist_fd = os.open("dist", dir_flags, dir_fd=i18n_fd)
    try:
        staged_js_bytes = read_regular_nofollow("index.js", 10485760, dir_fd=i18n_dist_fd)
    finally:
        os.close(i18n_dist_fd)
    staged_meta_bytes = read_regular_nofollow(".lindeck-i18n.json", 65536, dir_fd=i18n_fd)
finally:
    os.close(i18n_fd)

# Persist inside root 0700 WORK_DIR for tamper-proof validation
work_js = os.path.join(work_dir, "index.js")
work_meta = os.path.join(work_dir, "meta.json")
with open(work_js, "wb") as f:
    f.write(staged_js_bytes)
with open(work_meta, "wb") as f:
    f.write(staged_meta_bytes)

# Step 2: Pin target plugin & dist directories step-by-step via O_NOFOLLOW
home_fd = os.open(real_home, dir_flags)
try:
    hb_fd = os.open("homebrew", dir_flags, dir_fd=home_fd)
    try:
        parent_fd = os.open(parent_sub, dir_flags, dir_fd=hb_fd)
        try:
            plug_fd = os.open(dir_name, dir_flags, dir_fd=parent_fd)
            try:
                dist_fd = os.open("dist", dir_flags, dir_fd=plug_fd)
                try:
                    cur_js_bytes = read_regular_nofollow("index.js", 16777216, dir_fd=dist_fd)
                    backup_exists = False
                    try:
                        bst = os.lstat("index.js.lindeck-orig", dir_fd=dist_fd)
                        if stat.S_ISLNK(bst.st_mode):
                            raise SystemExit("Refusing symlink index.js.lindeck-orig")
                        backup_exists = stat.S_ISREG(bst.st_mode)
                    except FileNotFoundError:
                        pass

                    should_refresh = (refresh_mode == "refresh-orig") or (not backup_exists)
                    if not should_refresh:
                        try:
                            old_meta_bytes = read_regular_nofollow(".lindeck-i18n.json", 65536, dir_fd=plug_fd)
                            old_meta = json.loads(old_meta_bytes.decode("utf-8"))
                            old_patched_sha = str(old_meta.get("patched_sha256") or "").strip().lower()
                            cur_sha = hashlib.sha256(cur_js_bytes).hexdigest().lower()
                            if old_patched_sha and cur_sha != old_patched_sha:
                                should_refresh = True
                        except FileNotFoundError:
                            should_refresh = True
                        except Exception:
                            pass

                    if should_refresh:
                        atomic_write_dir_fd(dist_fd, "index.js.lindeck-orig", cur_js_bytes)

                    with open(work_js, "rb") as f:
                        safe_js = f.read()
                    atomic_write_dir_fd(dist_fd, "index.js", safe_js)
                finally:
                    os.close(dist_fd)

                with open(work_meta, "rb") as f:
                    safe_meta = f.read()
                atomic_write_dir_fd(plug_fd, ".lindeck-i18n.json", safe_meta)
            finally:
                os.close(plug_fd)
        finally:
            os.close(parent_fd)
    finally:
        os.close(hb_fd)
finally:
    os.close(home_fd)
PY

    if [[ "${STATE}" == "enabled" && "${RESTART_MODE}" != "no-restart" ]]; then
      restart_decky
    fi
    ;;

  i18n-restore)
    DIR_NAME="${2:-}"
    STATE="${3:-}"
    RESTART_MODE="${4:-}"
    validate_dir_name "${DIR_NAME}"
    check_homebrew_dirs
    case "${STATE}" in
      enabled) PARENT_SUB="plugins" ;;
      disabled) PARENT_SUB="plugins_disabled" ;;
      *)
        echo "Invalid plugin state for i18n-restore: ${STATE}" >&2
        exit 1
        ;;
    esac

    python3 - "${REAL_HOME}" "${PARENT_SUB}" "${DIR_NAME}" <<'PY'
import os, secrets, stat, sys

real_home, parent_sub, dir_name = sys.argv[1:4]
dir_flags = os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW

def read_regular_nofollow(name, max_bytes, dir_fd):
    fd = os.open(name, os.O_RDONLY | os.O_NOFOLLOW, dir_fd=dir_fd)
    try:
        st = os.fstat(fd)
        if not stat.S_ISREG(st.st_mode) or st.st_size > max_bytes:
            raise SystemExit(f"Invalid file {name}")
        chunks = []
        total = 0
        while True:
            b = os.read(fd, 65536)
            if not b:
                break
            total += len(b)
            if total > max_bytes:
                raise SystemExit(f"File exceeds size limit: {name}")
            chunks.append(b)
        return b"".join(chunks)
    finally:
        os.close(fd)

def atomic_write_dir_fd(parent_fd, target_name, data):
    try:
        st = os.lstat(target_name, dir_fd=parent_fd)
        if stat.S_ISLNK(st.st_mode):
            raise SystemExit(f"Refusing symlink target: {target_name}")
    except FileNotFoundError:
        pass
    tmp_name = f".{target_name}.lindeck.{secrets.token_hex(8)}"
    fd = os.open(tmp_name, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o644, dir_fd=parent_fd)
    try:
        mv = memoryview(data)
        off = 0
        while off < len(mv):
            off += os.write(fd, mv[off:])
        os.fchown(fd, 0, 0)
        os.fchmod(fd, 0o644)
        os.fsync(fd)
    except Exception:
        os.close(fd)
        try:
            os.unlink(tmp_name, dir_fd=parent_fd)
        except OSError:
            pass
        raise
    os.close(fd)
    os.replace(tmp_name, target_name, src_dir_fd=parent_fd, dst_dir_fd=parent_fd)

home_fd = os.open(real_home, dir_flags)
try:
    hb_fd = os.open("homebrew", dir_flags, dir_fd=home_fd)
    try:
        parent_fd = os.open(parent_sub, dir_flags, dir_fd=hb_fd)
        try:
            plug_fd = os.open(dir_name, dir_flags, dir_fd=parent_fd)
            try:
                dist_fd = os.open("dist", dir_flags, dir_fd=plug_fd)
                try:
                    bak_bytes = read_regular_nofollow("index.js.lindeck-orig", 16777216, dist_fd)
                    atomic_write_dir_fd(dist_fd, "index.js", bak_bytes)
                    os.unlink("index.js.lindeck-orig", dir_fd=dist_fd)
                finally:
                    os.close(dist_fd)

                try:
                    mst = os.lstat(".lindeck-i18n.json", dir_fd=plug_fd)
                    if stat.S_ISLNK(mst.st_mode):
                        raise SystemExit("Refusing symlink .lindeck-i18n.json")
                    os.unlink(".lindeck-i18n.json", dir_fd=plug_fd)
                except FileNotFoundError:
                    pass
            finally:
                os.close(plug_fd)
        finally:
            os.close(parent_fd)
    finally:
        os.close(hb_fd)
finally:
    os.close(home_fd)
PY

    if [[ "${STATE}" == "enabled" && "${RESTART_MODE}" != "no-restart" ]]; then
      restart_decky
    fi
    ;;

  safe-mode-enable)
    MANIFEST_ARG="${2:-none}"
    check_homebrew_dirs
    STAGED_MANIFEST=""
    if [[ "${MANIFEST_ARG}" != "none" ]]; then
      if [[ ! -f "${MANIFEST_ARG}" || -L "${MANIFEST_ARG}" ]]; then
        echo "Invalid safe-mode manifest file" >&2
        exit 1
      fi
      STAGED_MANIFEST="$(realpath -e -- "${MANIFEST_ARG}")"
      case "${STAGED_MANIFEST}" in
        "${REAL_HOME}/"*"/lindeck/plugins/staging/safemode-"*"/.lindeck-safemode.json")
          ;;
        *)
          echo "Safe-mode manifest outside allowed staging prefix" >&2
          exit 1
          ;;
      esac
    fi

    shift 2 || true
    if [[ "$#" -lt 1 ]]; then
      echo "No plugin directories specified for safe-mode-enable" >&2
      exit 1
    fi
    for d in "$@"; do
      validate_dir_name "${d}"
    done

    python3 - "${REAL_HOME}" "${STAGED_MANIFEST}" "${WORK_DIR}" "$@" <<'PY'
import os, secrets, stat, sys

real_home, staged_manifest, work_dir = sys.argv[1], sys.argv[2], sys.argv[3]
dirs = sys.argv[4:]
dir_flags = os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW

def rmtree_at(parent_fd, name):
    st = os.lstat(name, dir_fd=parent_fd)
    if stat.S_ISLNK(st.st_mode):
        raise SystemExit(f"Refusing symlink during safe-mode-enable: {name}")
    if stat.S_ISDIR(st.st_mode):
        sub_fd = os.open(name, dir_flags, dir_fd=parent_fd)
        try:
            for entry in os.listdir(sub_fd):
                est = os.lstat(entry, dir_fd=sub_fd)
                if stat.S_ISDIR(est.st_mode) and not stat.S_ISLNK(est.st_mode):
                    rmtree_at(sub_fd, entry)
                else:
                    os.unlink(entry, dir_fd=sub_fd)
        finally:
            os.close(sub_fd)
        os.rmdir(name, dir_fd=parent_fd)
    else:
        os.unlink(name, dir_fd=parent_fd)

manifest_bytes = None
if staged_manifest:
    mfd = os.open(staged_manifest, os.O_RDONLY | os.O_NOFOLLOW)
    try:
        mst = os.fstat(mfd)
        if not stat.S_ISREG(mst.st_mode) or mst.st_size > 65536:
            raise SystemExit("Safe-mode manifest invalid or exceeds size limit")
        chunks = []
        total = 0
        while True:
            b = os.read(mfd, 65536)
            if not b:
                break
            total += len(b)
            if total > 65536:
                raise SystemExit("Safe-mode manifest exceeds size limit")
            chunks.append(b)
        manifest_bytes = b"".join(chunks)
    finally:
        os.close(mfd)
    with open(os.path.join(work_dir, "safemode.json"), "wb") as f:
        f.write(manifest_bytes)

home_fd = os.open(real_home, dir_flags)
try:
    hb_fd = os.open("homebrew", dir_flags, dir_fd=home_fd)
    try:
        try:
            dis_fd = os.open("plugins_disabled", dir_flags, dir_fd=hb_fd)
        except FileNotFoundError:
            os.mkdir("plugins_disabled", 0o755, dir_fd=hb_fd)
            dis_fd = os.open("plugins_disabled", dir_flags, dir_fd=hb_fd)
        try:
            try:
                pl_fd = os.open("plugins", dir_flags, dir_fd=hb_fd)
            except FileNotFoundError:
                pl_fd = None
            try:
                if pl_fd is not None:
                    for d in dirs:
                        try:
                            sst = os.lstat(d, dir_fd=pl_fd)
                            if stat.S_ISLNK(sst.st_mode):
                                raise SystemExit(f"Refusing symlink during safe-mode-enable: {d}")
                            if stat.S_ISDIR(sst.st_mode):
                                try:
                                    rmtree_at(dis_fd, d)
                                except FileNotFoundError:
                                    pass
                                os.rename(d, d, src_dir_fd=pl_fd, dst_dir_fd=dis_fd)
                        except FileNotFoundError:
                            pass
            finally:
                if pl_fd is not None:
                    os.close(pl_fd)

            if manifest_bytes is not None:
                try:
                    mst = os.lstat(".lindeck-safemode.json", dir_fd=dis_fd)
                    if stat.S_ISLNK(mst.st_mode):
                        raise SystemExit("Refusing symlink safe-mode manifest destination")
                except FileNotFoundError:
                    pass
                with open(os.path.join(work_dir, "safemode.json"), "rb") as f:
                    safe_manifest = f.read()
                tmp_name = f".lindeck-safemode.{secrets.token_hex(8)}"
                ofd = os.open(tmp_name, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o644, dir_fd=dis_fd)
                try:
                    mv = memoryview(safe_manifest)
                    off = 0
                    while off < len(mv):
                        off += os.write(ofd, mv[off:])
                    os.fchown(ofd, 0, 0)
                    os.fchmod(ofd, 0o644)
                    os.fsync(ofd)
                except Exception:
                    os.close(ofd)
                    try:
                        os.unlink(tmp_name, dir_fd=dis_fd)
                    except OSError:
                        pass
                    raise
                os.close(ofd)
                os.replace(tmp_name, ".lindeck-safemode.json", src_dir_fd=dis_fd, dst_dir_fd=dis_fd)
        finally:
            os.close(dis_fd)
    finally:
        os.close(hb_fd)
finally:
    os.close(home_fd)
PY
    restart_decky
    ;;

  safe-mode-restore)
    check_homebrew_dirs
    shift 1 || true
    for d in "$@"; do
      validate_dir_name "${d}"
    done

    python3 - "${REAL_HOME}" "0" "$@" <<'PY'
import json, os, stat, sys

real_home, allow_root = sys.argv[1], sys.argv[2] == "1"
dirs = sys.argv[3:]
dir_flags = os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW

def rmtree_at(parent_fd, name):
    st = os.lstat(name, dir_fd=parent_fd)
    if stat.S_ISLNK(st.st_mode):
        raise SystemExit(f"Refusing symlink during safe-mode-restore: {name}")
    if stat.S_ISDIR(st.st_mode):
        sub_fd = os.open(name, dir_flags, dir_fd=parent_fd)
        try:
            for entry in os.listdir(sub_fd):
                est = os.lstat(entry, dir_fd=sub_fd)
                if stat.S_ISDIR(est.st_mode) and not stat.S_ISLNK(est.st_mode):
                    rmtree_at(sub_fd, entry)
                else:
                    os.unlink(entry, dir_fd=sub_fd)
        finally:
            os.close(sub_fd)
        os.rmdir(name, dir_fd=parent_fd)
    else:
        os.unlink(name, dir_fd=parent_fd)

def check_not_root_plugin(parent_fd, name):
    p_fd = os.open(name, dir_flags, dir_fd=parent_fd)
    try:
        pj_fd = os.open("plugin.json", os.O_RDONLY | os.O_NOFOLLOW, dir_fd=p_fd)
        try:
            st = os.fstat(pj_fd)
            if not stat.S_ISREG(st.st_mode) or st.st_size > 1048576:
                raise SystemExit(f"Invalid plugin.json in {name}")
            with os.fdopen(pj_fd, "r", encoding="utf-8") as f:
                manifest = json.load(f)
        except Exception:
            try:
                os.close(pj_fd)
            except OSError:
                pass
            raise
    finally:
        os.close(p_fd)
    flags = manifest.get("flags") or []
    if isinstance(flags, list) and not allow_root:
        if any(isinstance(x, str) and x.strip().lower() == "root" for x in flags):
            raise SystemExit(f"Refusing root-flagged plugin in passwordless safe-mode-restore: {name}")

def strip_acl_fd(fd):
    if hasattr(os, "removexattr"):
        proc_fd = f"/proc/self/fd/{fd}"
        for attr in ("system.posix_acl_access", "system.posix_acl_default"):
            try:
                os.removexattr(proc_fd, attr)
            except OSError:
                pass

def lexical_under_root(parent_rel, target):
    if not target or os.path.isabs(target) or "\0" in target:
        return None
    parts = list(parent_rel)
    for comp in target.split("/"):
        if comp in ("", "."):
            continue
        if comp == "..":
            if not parts:
                return None
            parts.pop()
        else:
            parts.append(comp)
    return parts

def harden_plugin_fd_recursive(cur_fd, rel_parts):
    strip_acl_fd(cur_fd)
    os.fchown(cur_fd, 0, 0)
    os.fchmod(cur_fd, 0o755)
    for entry in os.listdir(cur_fd):
        if entry in (".", ".."):
            continue
        st = os.lstat(entry, dir_fd=cur_fd)
        if stat.S_ISLNK(st.st_mode):
            tgt = os.readlink(entry, dir_fd=cur_fd)
            if lexical_under_root(rel_parts, tgt) is None:
                raise SystemExit(f"Absolute or escaping symlink rejected: {'/'.join(rel_parts + [entry])}")
            os.chown(entry, 0, 0, dir_fd=cur_fd, follow_symlinks=False)
        elif stat.S_ISDIR(st.st_mode):
            sub_fd = os.open(entry, dir_flags, dir_fd=cur_fd)
            try:
                harden_plugin_fd_recursive(sub_fd, rel_parts + [entry])
            finally:
                os.close(sub_fd)
        elif stat.S_ISREG(st.st_mode):
            ffd = os.open(entry, os.O_RDONLY | os.O_NOFOLLOW, dir_fd=cur_fd)
            try:
                fst = os.fstat(ffd)
                if not stat.S_ISREG(fst.st_mode):
                    raise SystemExit(f"Non-regular file rejected: {entry}")
                strip_acl_fd(ffd)
                os.fchown(ffd, 0, 0)
                os.fchmod(ffd, 0o755 if (fst.st_mode & 0o111) else 0o644)
            finally:
                os.close(ffd)
        else:
            raise SystemExit(f"Unsupported special file rejected: {'/'.join(rel_parts + [entry])}")

home_fd = os.open(real_home, dir_flags)
try:
    hb_fd = os.open("homebrew", dir_flags, dir_fd=home_fd)
    try:
        try:
            pl_fd = os.open("plugins", dir_flags, dir_fd=hb_fd)
        except FileNotFoundError:
            os.mkdir("plugins", 0o755, dir_fd=hb_fd)
            pl_fd = os.open("plugins", dir_flags, dir_fd=hb_fd)
            os.fchown(pl_fd, 0, 0)
            os.fchmod(pl_fd, 0o755)
        try:
            try:
                dis_fd = os.open("plugins_disabled", dir_flags, dir_fd=hb_fd)
            except FileNotFoundError:
                dis_fd = None
            try:
                if dis_fd is not None:
                    for d in dirs:
                        try:
                            sst = os.lstat(d, dir_fd=dis_fd)
                            if stat.S_ISLNK(sst.st_mode):
                                raise SystemExit(f"Refusing symlink during safe-mode-restore: {d}")
                            if stat.S_ISDIR(sst.st_mode):
                                check_not_root_plugin(dis_fd, d)
                                d_fd = os.open(d, dir_flags, dir_fd=dis_fd)
                                try:
                                    harden_plugin_fd_recursive(d_fd, [])
                                finally:
                                    os.close(d_fd)
                                try:
                                    rmtree_at(pl_fd, d)
                                except FileNotFoundError:
                                    pass
                                os.rename(d, d, src_dir_fd=dis_fd, dst_dir_fd=pl_fd)
                        except FileNotFoundError:
                            pass
                    try:
                        mst = os.lstat(".lindeck-safemode.json", dir_fd=dis_fd)
                        if stat.S_ISREG(mst.st_mode) and not stat.S_ISLNK(mst.st_mode):
                            os.unlink(".lindeck-safemode.json", dir_fd=dis_fd)
                    except FileNotFoundError:
                        pass
            finally:
                if dis_fd is not None:
                    os.close(dis_fd)
        finally:
            os.close(pl_fd)
    finally:
        os.close(hb_fd)
finally:
    os.close(home_fd)
PY
    restart_decky
    ;;

  repair-unit-and-perms)
    CHANNEL="${2:-stable}"
    case "${CHANNEL}" in
      stable) LOG_LEVEL="INFO" ;;
      prerelease) LOG_LEVEL="DEBUG" ;;
      *)
        echo "Invalid Decky channel for repair-unit-and-perms: ${CHANNEL}" >&2
        exit 1
        ;;
    esac
    check_homebrew_dirs
    python3 - "${REAL_HOME}" "${PKEXEC_UID}" "${USER_GID}" <<'PY'
import os, stat, sys

real_home, uid, gid = sys.argv[1], int(sys.argv[2]), int(sys.argv[3])
dir_flags = os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW

def chown_tree_nofollow(cur_fd, target_uid, target_gid):
    os.fchown(cur_fd, target_uid, target_gid)
    for entry in os.listdir(cur_fd):
        if entry in (".", ".."):
            continue
        st = os.lstat(entry, dir_fd=cur_fd)
        if stat.S_ISLNK(st.st_mode):
            os.chown(entry, target_uid, target_gid, dir_fd=cur_fd, follow_symlinks=False)
        elif stat.S_ISDIR(st.st_mode):
            sub_fd = os.open(entry, dir_flags, dir_fd=cur_fd)
            try:
                chown_tree_nofollow(sub_fd, target_uid, target_gid)
            finally:
                os.close(sub_fd)
        elif stat.S_ISREG(st.st_mode):
            ffd = os.open(entry, os.O_RDONLY | os.O_NOFOLLOW, dir_fd=cur_fd)
            try:
                os.fchown(ffd, target_uid, target_gid)
            finally:
                os.close(ffd)

home_fd = os.open(real_home, dir_flags)
try:
    hb_fd = os.open("homebrew", dir_flags, dir_fd=home_fd)
    try:
        svc_fd = os.open("services", dir_flags, dir_fd=hb_fd)
        try:
            try:
                bin_fd = os.open("PluginLoader", os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK, dir_fd=svc_fd)
            except FileNotFoundError:
                raise SystemExit(f"PluginLoader binary not found at {real_home}/homebrew/services/PluginLoader")
            try:
                bin_st = os.fstat(bin_fd)
                if not stat.S_ISREG(bin_st.st_mode) or bin_st.st_mode & 0o022 or bin_st.st_nlink != 1:
                    raise SystemExit("Unsafe PluginLoader binary. Reinstall the stable release.")
                hdr = os.read(bin_fd, 20)
                if not (1048576 <= bin_st.st_size <= 268435456 and hdr[:6] == b"\x7fELF\x02\x01" and hdr[18:20] == b"\x3e\x00"):
                    raise SystemExit("Invalid PluginLoader ELF. Reinstall the stable release.")
                LOADER_UID = bin_st.st_uid
                if LOADER_UID != 0:
                    raise SystemExit(f"Refusing to start non-root-owned PluginLoader (uid={LOADER_UID}); please run explicit installer")
                os.fchown(hb_fd, uid, gid)
                os.fchmod(hb_fd, 0o755)
                os.fchown(svc_fd, 0, 0)
                os.fchmod(svc_fd, 0o755)
                os.fchown(bin_fd, 0, 0)
                os.fchmod(bin_fd, 0o755)
            finally:
                os.close(bin_fd)
        finally:
            os.close(svc_fd)

        for sub in ("settings", "data", "logs"):
            try:
                ust = os.lstat(sub, dir_fd=hb_fd)
                if stat.S_ISDIR(ust.st_mode) and not stat.S_ISLNK(ust.st_mode):
                    ufd = os.open(sub, dir_flags, dir_fd=hb_fd)
                    try:
                        chown_tree_nofollow(ufd, uid, gid)
                    finally:
                        os.close(ufd)
            except FileNotFoundError:
                pass
    finally:
        os.close(hb_fd)
finally:
    os.close(home_fd)
PY

    UNIT_DST="/etc/systemd/system/plugin_loader.service"
    if [[ -L "${UNIT_DST}" ]]; then
      LINK_TGT="$(readlink -- "${UNIT_DST}" || true)"
      if [[ "${LINK_TGT}" == "/dev/null" ]]; then
        systemctl unmask plugin_loader.service || rm -f -- "${UNIT_DST}"
      else
        echo "Refusing unexpected symlink systemd unit: ${UNIT_DST}" >&2
        exit 1
      fi
    fi

    TMP_UNIT="$(mktemp /etc/systemd/system/.plugin_loader.service.XXXXXX)"
    cat > "${TMP_UNIT}" <<EOF
[Unit]
Description=SteamDeck Plugin Loader
After=network.target

[Service]
Type=simple
User=root
Restart=always
KillMode=process
TimeoutStopSec=15
ExecStart=${USER_HOME}/homebrew/services/PluginLoader
WorkingDirectory=${USER_HOME}/homebrew/services
Environment=UNPRIVILEGED_PATH=${USER_HOME}/homebrew
Environment=PRIVILEGED_PATH=${USER_HOME}/homebrew
Environment=LOG_LEVEL=${LOG_LEVEL}

[Install]
WantedBy=multi-user.target
EOF
    chown root:root -- "${TMP_UNIT}"
    chmod 0644 -- "${TMP_UNIT}"
    mv -fT -- "${TMP_UNIT}" "${UNIT_DST}"

    ATOMIC_DIR="/etc/atomic-update.conf.d"
    ATOMIC_DST="${ATOMIC_DIR}/lindeck-decky-loader.conf"
    if [[ ! -L "${ATOMIC_DIR}" && ! -L "${ATOMIC_DST}" ]]; then
      if [[ -d "${ATOMIC_DIR}" || -d "/usr/lib/atomic-update.conf.d" ]] || grep -qi '^ID=steamos' /etc/os-release 2>/dev/null; then
        mkdir -p -- "${ATOMIC_DIR}"
        chown root:root -- "${ATOMIC_DIR}"
        chmod 0755 -- "${ATOMIC_DIR}"
        TMP_AT="$(mktemp "${ATOMIC_DIR}/.lindeck-decky-loader.conf.XXXXXX")"
        cat > "${TMP_AT}" <<'EOF'
# Preserve Decky Loader systemd service across SteamOS RAUC atomic updates
/etc/systemd/system/plugin_loader.service
/etc/systemd/system/multi-user.target.wants/plugin_loader.service
EOF
        chown root:root -- "${TMP_AT}"
        chmod 0644 -- "${TMP_AT}"
        mv -fT -- "${TMP_AT}" "${ATOMIC_DST}"
      fi
    fi

    systemctl daemon-reload
    verify_plugin_loader_before_start
    systemctl reset-failed plugin_loader.service 2>/dev/null || true
    systemctl enable plugin_loader.service
    systemctl restart plugin_loader.service
    ;;

  disable)
    DIR_NAME="${2:-}"
    validate_dir_name "${DIR_NAME}"
    check_homebrew_dirs
    python3 - "${REAL_HOME}" "${DIR_NAME}" <<'PY'
import os, stat, sys

real_home, dir_name = sys.argv[1], sys.argv[2]
dir_flags = os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW

def rmtree_at(parent_fd, name):
    st = os.lstat(name, dir_fd=parent_fd)
    if stat.S_ISLNK(st.st_mode):
        raise SystemExit(f"Refusing symlink destination: {name}")
    if stat.S_ISDIR(st.st_mode):
        sub_fd = os.open(name, dir_flags, dir_fd=parent_fd)
        try:
            for entry in os.listdir(sub_fd):
                est = os.lstat(entry, dir_fd=sub_fd)
                if stat.S_ISDIR(est.st_mode) and not stat.S_ISLNK(est.st_mode):
                    rmtree_at(sub_fd, entry)
                else:
                    os.unlink(entry, dir_fd=sub_fd)
        finally:
            os.close(sub_fd)
        os.rmdir(name, dir_fd=parent_fd)
    else:
        os.unlink(name, dir_fd=parent_fd)

home_fd = os.open(real_home, dir_flags)
try:
    hb_fd = os.open("homebrew", dir_flags, dir_fd=home_fd)
    try:
        pl_fd = os.open("plugins", dir_flags, dir_fd=hb_fd)
        try:
            sst = os.lstat(dir_name, dir_fd=pl_fd)
            if stat.S_ISLNK(sst.st_mode) or not stat.S_ISDIR(sst.st_mode):
                raise SystemExit(f"Enabled plugin directory not found: {dir_name}")
            try:
                dis_fd = os.open("plugins_disabled", dir_flags, dir_fd=hb_fd)
            except FileNotFoundError:
                os.mkdir("plugins_disabled", 0o755, dir_fd=hb_fd)
                dis_fd = os.open("plugins_disabled", dir_flags, dir_fd=hb_fd)
            try:
                try:
                    rmtree_at(dis_fd, dir_name)
                except FileNotFoundError:
                    pass
                os.rename(dir_name, dir_name, src_dir_fd=pl_fd, dst_dir_fd=dis_fd)
            finally:
                os.close(dis_fd)
        finally:
            os.close(pl_fd)
    finally:
        os.close(hb_fd)
finally:
    os.close(home_fd)
PY
    restart_decky
    ;;

  enable)
    DIR_NAME="${2:-}"
    validate_dir_name "${DIR_NAME}"
    check_homebrew_dirs
    python3 - "${REAL_HOME}" "${DIR_NAME}" "0" <<'PY'
import json, os, stat, sys

real_home, dir_name, allow_root = sys.argv[1], sys.argv[2], sys.argv[3] == "1"
dir_flags = os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW

def rmtree_at(parent_fd, name):
    st = os.lstat(name, dir_fd=parent_fd)
    if stat.S_ISLNK(st.st_mode):
        raise SystemExit(f"Refusing symlink destination: {name}")
    if stat.S_ISDIR(st.st_mode):
        sub_fd = os.open(name, dir_flags, dir_fd=parent_fd)
        try:
            for entry in os.listdir(sub_fd):
                est = os.lstat(entry, dir_fd=sub_fd)
                if stat.S_ISDIR(est.st_mode) and not stat.S_ISLNK(est.st_mode):
                    rmtree_at(sub_fd, entry)
                else:
                    os.unlink(entry, dir_fd=sub_fd)
        finally:
            os.close(sub_fd)
        os.rmdir(name, dir_fd=parent_fd)
    else:
        os.unlink(name, dir_fd=parent_fd)

home_fd = os.open(real_home, dir_flags)
try:
    hb_fd = os.open("homebrew", dir_flags, dir_fd=home_fd)
    try:
        dis_fd = os.open("plugins_disabled", dir_flags, dir_fd=hb_fd)
        try:
            sst = os.lstat(dir_name, dir_fd=dis_fd)
            if stat.S_ISLNK(sst.st_mode) or not stat.S_ISDIR(sst.st_mode):
                raise SystemExit(f"Disabled plugin directory not found: {dir_name}")

            p_fd = os.open(dir_name, dir_flags, dir_fd=dis_fd)
            try:
                pj_fd = os.open("plugin.json", os.O_RDONLY | os.O_NOFOLLOW, dir_fd=p_fd)
                try:
                    pst = os.fstat(pj_fd)
                    if not stat.S_ISREG(pst.st_mode) or pst.st_size > 1048576:
                        raise SystemExit("Invalid plugin.json")
                    with os.fdopen(pj_fd, "r", encoding="utf-8") as f:
                        manifest = json.load(f)
                except Exception:
                    try:
                        os.close(pj_fd)
                    except OSError:
                        pass
                    raise
            finally:
                os.close(p_fd)

            flags = manifest.get("flags") or []
            if isinstance(flags, list) and not allow_root:
                if any(isinstance(x, str) and x.strip().lower() == "root" for x in flags):
                    raise SystemExit("Refusing root-flagged plugin in passwordless enable; explicit authorization required")

            try:
                pl_fd = os.open("plugins", dir_flags, dir_fd=hb_fd)
            except FileNotFoundError:
                os.mkdir("plugins", 0o755, dir_fd=hb_fd)
                pl_fd = os.open("plugins", dir_flags, dir_fd=hb_fd)
                os.fchown(pl_fd, 0, 0)
                os.fchmod(pl_fd, 0o755)
            try:
                def strip_acl_fd(fd):
                    if hasattr(os, "removexattr"):
                        proc_fd = f"/proc/self/fd/{fd}"
                        for attr in ("system.posix_acl_access", "system.posix_acl_default"):
                            try:
                                os.removexattr(proc_fd, attr)
                            except OSError:
                                pass

                def lexical_under_root(parent_rel, target):
                    if not target or os.path.isabs(target) or "\0" in target:
                        return None
                    parts = list(parent_rel)
                    for comp in target.split("/"):
                        if comp in ("", "."):
                            continue
                        if comp == "..":
                            if not parts:
                                return None
                            parts.pop()
                        else:
                            parts.append(comp)
                    return parts

                def harden_plugin_fd_recursive(cur_fd, rel_parts):
                    strip_acl_fd(cur_fd)
                    os.fchown(cur_fd, 0, 0)
                    os.fchmod(cur_fd, 0o755)
                    for entry in os.listdir(cur_fd):
                        if entry in (".", ".."):
                            continue
                        st = os.lstat(entry, dir_fd=cur_fd)
                        if stat.S_ISLNK(st.st_mode):
                            tgt = os.readlink(entry, dir_fd=cur_fd)
                            if lexical_under_root(rel_parts, tgt) is None:
                                raise SystemExit(f"Absolute or escaping symlink rejected: {'/'.join(rel_parts + [entry])}")
                            os.chown(entry, 0, 0, dir_fd=cur_fd, follow_symlinks=False)
                        elif stat.S_ISDIR(st.st_mode):
                            sub_fd = os.open(entry, dir_flags, dir_fd=cur_fd)
                            try:
                                harden_plugin_fd_recursive(sub_fd, rel_parts + [entry])
                            finally:
                                os.close(sub_fd)
                        elif stat.S_ISREG(st.st_mode):
                            ffd = os.open(entry, os.O_RDONLY | os.O_NOFOLLOW, dir_fd=cur_fd)
                            try:
                                fst = os.fstat(ffd)
                                if not stat.S_ISREG(fst.st_mode):
                                    raise SystemExit(f"Non-regular file rejected: {entry}")
                                strip_acl_fd(ffd)
                                os.fchown(ffd, 0, 0)
                                os.fchmod(ffd, 0o755 if (fst.st_mode & 0o111) else 0o644)
                            finally:
                                os.close(ffd)
                        else:
                            raise SystemExit(f"Unsupported special file rejected: {'/'.join(rel_parts + [entry])}")

                d_fd = os.open(dir_name, dir_flags, dir_fd=dis_fd)
                try:
                    harden_plugin_fd_recursive(d_fd, [])
                finally:
                    os.close(d_fd)
                try:
                    rmtree_at(pl_fd, dir_name)
                except FileNotFoundError:
                    pass
                os.rename(dir_name, dir_name, src_dir_fd=dis_fd, dst_dir_fd=pl_fd)
            finally:
                os.close(pl_fd)
        finally:
            os.close(dis_fd)
    finally:
        os.close(hb_fd)
finally:
    os.close(home_fd)
PY
    restart_decky
    ;;

  uninstall)
    DIR_NAME="${2:-}"
    validate_dir_name "${DIR_NAME}"
    check_homebrew_dirs
    python3 - "${REAL_HOME}" "${DIR_NAME}" <<'PY'
import os, stat, sys

real_home, dir_name = sys.argv[1], sys.argv[2]
dir_flags = os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW

def rmtree_at(parent_fd, name):
    st = os.lstat(name, dir_fd=parent_fd)
    if stat.S_ISLNK(st.st_mode):
        raise SystemExit(f"Refusing symlink target: {name}")
    if stat.S_ISDIR(st.st_mode):
        sub_fd = os.open(name, dir_flags, dir_fd=parent_fd)
        try:
            for entry in os.listdir(sub_fd):
                est = os.lstat(entry, dir_fd=sub_fd)
                if stat.S_ISDIR(est.st_mode) and not stat.S_ISLNK(est.st_mode):
                    rmtree_at(sub_fd, entry)
                else:
                    os.unlink(entry, dir_fd=sub_fd)
        finally:
            os.close(sub_fd)
        os.rmdir(name, dir_fd=parent_fd)
    else:
        os.unlink(name, dir_fd=parent_fd)

removed = 0
home_fd = os.open(real_home, dir_flags)
try:
    hb_fd = os.open("homebrew", dir_flags, dir_fd=home_fd)
    try:
        for sub in ("plugins", "plugins_disabled"):
            try:
                p_fd = os.open(sub, dir_flags, dir_fd=hb_fd)
            except FileNotFoundError:
                continue
            try:
                try:
                    st = os.lstat(dir_name, dir_fd=p_fd)
                    if stat.S_ISLNK(st.st_mode):
                        raise SystemExit(f"Refusing symlink plugin directory: {sub}/{dir_name}")
                    if stat.S_ISDIR(st.st_mode):
                        rmtree_at(p_fd, dir_name)
                        removed += 1
                except FileNotFoundError:
                    pass
            finally:
                os.close(p_fd)
    finally:
        os.close(hb_fd)
finally:
    os.close(home_fd)

if removed == 0:
    raise SystemExit(f"Plugin directory not found: {dir_name}")
PY
    restart_decky
    ;;

  *)
    echo "Unsupported action: ${ACTION}" >&2
    exit 1
    ;;
esac
"##;

/// Tier-2 privileged script for plugins declaring `"flags": ["root"]`.
/// CRITICAL SECURITY BOUNDARY: NEVER placed in `/etc/lindeck/` or referenced in
/// `/etc/polkit-1/rules.d/49-lindeck-decky.rules` — ALWAYS invoked via stdin-piped
/// explicit-password `pkexec /usr/bin/bash -s -- ...`.
#[cfg(any(target_os = "linux", test))]
const DECKY_ROOT_PLUGIN_SCRIPT: &str = r##"#!/usr/bin/bash
set -euo pipefail
umask 077

WORK_DIR="$(mktemp -d /tmp/lindeck-root-op.XXXXXX)"
cleanup() {
  rm -rf -- "${WORK_DIR}"
}
trap cleanup EXIT

if [[ -z "${PKEXEC_UID:-}" ]] || ! [[ "${PKEXEC_UID}" =~ ^[0-9]+$ ]] || [[ "${PKEXEC_UID}" -eq 0 ]]; then
  echo "Must be invoked via pkexec by a non-root user" >&2
  exit 1
fi

PASSWD_LINE="$(getent passwd "${PKEXEC_UID}")"
USER_GID="$(printf '%s' "${PASSWD_LINE}" | cut -d: -f4)"
USER_HOME="$(printf '%s' "${PASSWD_LINE}" | cut -d: -f6)"
if ! [[ "${USER_GID}" =~ ^[0-9]+$ ]]; then
  echo "Failed to resolve valid user GID" >&2
  exit 1
fi
if [[ -z "${USER_HOME}" || "${USER_HOME}" == "/" || ! -d "${USER_HOME}" || -L "${USER_HOME}" ]]; then
  echo "Failed to resolve valid non-symlink user home directory" >&2
  exit 1
fi
REAL_HOME="$(realpath -e -- "${USER_HOME}")"

ACTION="${1:-}"

validate_dir_name() {
  local name="${1:-}"
  if [[ -z "${name}" || "${#name}" -gt 96 ]]; then
    echo "Invalid plugin directory name length" >&2
    exit 1
  fi
  if [[ "${name}" != "${name## }" || "${name}" != "${name%% }" ]]; then
    echo "Leading or trailing whitespace rejected in plugin directory name" >&2
    exit 1
  fi
  if [[ "${name}" == */* || "${name}" == *".."* || "${name}" == -* || "${name}" == .* ]]; then
    echo "Unsafe plugin directory name rejected" >&2
    exit 1
  fi
  if ! [[ "${name}" =~ ^[A-Za-z0-9][A-Za-z0-9._\ -]*$ ]]; then
    echo "Plugin directory name contains disallowed characters" >&2
    exit 1
  fi
}

HOMEBREW_DIR="${USER_HOME}/homebrew"
PLUGINS_DIR="${HOMEBREW_DIR}/plugins"
DISABLED_DIR="${HOMEBREW_DIR}/plugins_disabled"

check_homebrew_dirs() {
  for d in "${HOMEBREW_DIR}" "${PLUGINS_DIR}" "${DISABLED_DIR}"; do
    if [[ -L "${d}" ]]; then
      echo "Refusing to operate on symlink directory: ${d}" >&2
      exit 1
    fi
  done
}

verify_plugin_loader_before_start() {
  python3 - "${USER_HOME}" "${REAL_HOME}" <<'PY'
import os, stat, sys

user_home, real_home = sys.argv[1], sys.argv[2]
if os.path.islink(user_home):
    raise SystemExit(f"Refusing symlink home directory: {user_home}")

dir_flags = os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW
home_fd = os.open(real_home, dir_flags)
try:
    hb_fd = os.open("homebrew", dir_flags, dir_fd=home_fd)
    try:
        svc_fd = os.open("services", dir_flags, dir_fd=hb_fd)
        try:
            svc_st = os.fstat(svc_fd)
            if not stat.S_ISDIR(svc_st.st_mode) or svc_st.st_uid != 0 or svc_st.st_gid != 0 or (svc_st.st_mode & 0o022) != 0:
                raise SystemExit("Decky 的 ~/homebrew/services 目录归属或写入权限不安全，请先在「找回小插头」检查并修复。")
            bin_fd = os.open("PluginLoader", os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK, dir_fd=svc_fd)
            try:
                bin_st = os.fstat(bin_fd)
                if not stat.S_ISREG(bin_st.st_mode) or bin_st.st_uid != 0 or bin_st.st_nlink != 1 or bin_st.st_mode & 0o022:
                    raise SystemExit("PluginLoader 归属、链接或写入权限异常，请安装校验过的正式版。")
                hdr = os.read(bin_fd, 20)
                if not (1048576 <= bin_st.st_size <= 268435456 and hdr[:6] == b"\x7fELF\x02\x01" and hdr[18:20] == b"\x3e\x00"):
                    raise SystemExit("PluginLoader 文件格式异常，请安装校验过的正式版。")
                if not bin_st.st_mode & 0o111:
                    raise SystemExit("PluginLoader 缺少执行权限，请先离线修复服务与 CEF。")
            finally:
                os.close(bin_fd)
        finally:
            os.close(svc_fd)
    finally:
        os.close(hb_fd)
finally:
    os.close(home_fd)

sys_dir_fd = os.open("/etc/systemd/system", dir_flags)
try:
    unit_fd = os.open("plugin_loader.service", os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK, dir_fd=sys_dir_fd)
    try:
        unit_st = os.fstat(unit_fd)
        if not stat.S_ISREG(unit_st.st_mode) or unit_st.st_uid != 0 or (unit_st.st_mode & 0o022) != 0:
            raise SystemExit("Unsafe plugin_loader.service unit file ownership or permissions")
        with os.fdopen(unit_fd, "r", encoding="utf-8", errors="strict") as f:
            unit_text = f.read(65536)
    except Exception:
        try:
            os.close(unit_fd)
        except OSError:
            pass
        raise
finally:
    os.close(sys_dir_fd)

allowed_exec = {
    f"{user_home}/homebrew/services/PluginLoader",
    f"{real_home}/homebrew/services/PluginLoader",
}
exec_starts = []
for raw_line in unit_text.splitlines():
    line = raw_line.strip()
    if not line or line.startswith("#") or line.startswith(";"):
        continue
    if line.startswith("ExecStart="):
        exec_starts.append(line.split("=", 1)[1].strip())

if not exec_starts or any(val not in allowed_exec for val in exec_starts):
    raise SystemExit("plugin_loader.service ExecStart mismatch; refusing to start service")
PY
}

restart_decky() {
  if systemctl list-unit-files plugin_loader.service --no-legend 2>/dev/null | grep -q "plugin_loader.service"; then
    verify_plugin_loader_before_start
    systemctl restart plugin_loader.service
  fi
}

case "${ACTION}" in
  install|install-no-restart)
    DIR_NAME="${2:-}"
    validate_dir_name "${DIR_NAME}"
    check_homebrew_dirs
    verify_plugin_loader_before_start
    STAGING_SRC="${3:-}"
    if [[ -z "${STAGING_SRC}" || ! -d "${STAGING_SRC}" || -L "${STAGING_SRC}" ]]; then
      echo "Invalid staging directory" >&2
      exit 1
    fi
    REAL_SRC="$(realpath -e -- "${STAGING_SRC}")"
    case "${REAL_SRC}" in
      "${REAL_HOME}/"*"/lindeck/plugins/staging/"*)
        ;;
      *)
        echo "Staging path outside allowed lindeck staging directory" >&2
        exit 1
        ;;
    esac

    # Strictly copy, validate, harden, and atomically commit via O_NOFOLLOW + dir_fd (zero pathname TOCTOU)
    python3 - "${REAL_HOME}" "${DIR_NAME}" "${REAL_SRC}" "${WORK_DIR}" "${PKEXEC_UID}" "${USER_GID}" "1" <<'PY'
import json, os, secrets, shutil, stat, subprocess, sys

real_home, dir_name, real_src, work_dir = sys.argv[1], sys.argv[2], sys.argv[3], sys.argv[4]
uid, gid, allow_root = int(sys.argv[5]), int(sys.argv[6]), sys.argv[7] == "1"
dir_flags = os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW

def strip_acl_fd(fd):
    if hasattr(os, "removexattr"):
        proc_fd = f"/proc/self/fd/{fd}"
        for attr in ("system.posix_acl_access", "system.posix_acl_default"):
            try:
                os.removexattr(proc_fd, attr)
            except OSError:
                pass

def lexical_under_root(parent_rel, target):
    if not target or os.path.isabs(target) or "\0" in target:
        return None
    parts = list(parent_rel)
    for comp in target.split("/"):
        if comp in ("", "."):
            continue
        if comp == "..":
            if not parts:
                return None
            parts.pop()
        else:
            parts.append(comp)
    return parts

def copy_nofollow_dir_to_work(src_fd, dst_dir, rel_parts, symlinks):
    for entry in os.listdir(src_fd):
        if entry in (".", ".."):
            continue
        st = os.lstat(entry, dir_fd=src_fd)
        dst_path = os.path.join(dst_dir, entry)
        if stat.S_ISLNK(st.st_mode):
            tgt = os.readlink(entry, dir_fd=src_fd)
            resolved_parts = lexical_under_root(rel_parts, tgt)
            if resolved_parts is None:
                raise SystemExit(f"Absolute or escaping symlink rejected: {'/'.join(rel_parts + [entry])}")
            os.symlink(tgt, dst_path)
            symlinks.append((rel_parts + [entry], tgt))
        elif stat.S_ISDIR(st.st_mode):
            os.mkdir(dst_path, 0o755)
            sub_fd = os.open(entry, dir_flags, dir_fd=src_fd)
            try:
                copy_nofollow_dir_to_work(sub_fd, dst_path, rel_parts + [entry], symlinks)
            finally:
                os.close(sub_fd)
            try:
                os.utime(dst_path, ns=(st.st_atime_ns, st.st_mtime_ns), follow_symlinks=False)
            except OSError:
                pass
        elif stat.S_ISREG(st.st_mode):
            norm_mode = 0o755 if (st.st_mode & 0o111) else 0o644
            rfd = os.open(entry, os.O_RDONLY | os.O_NOFOLLOW, dir_fd=src_fd)
            try:
                rst = os.fstat(rfd)
                if not stat.S_ISREG(rst.st_mode):
                    raise SystemExit(f"Non-regular file rejected: {entry}")
                wfd = os.open(dst_path, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, norm_mode)
                try:
                    while True:
                        chunk = os.read(rfd, 131072)
                        if not chunk:
                            break
                        mv = memoryview(chunk)
                        off = 0
                        while off < len(mv):
                            off += os.write(wfd, mv[off:])
                    os.fchmod(wfd, norm_mode)
                finally:
                    os.close(wfd)
            finally:
                os.close(rfd)
            try:
                os.utime(dst_path, ns=(st.st_atime_ns, st.st_mtime_ns), follow_symlinks=False)
            except OSError:
                pass
        else:
            raise SystemExit(f"Unsupported special file rejected: {'/'.join(rel_parts + [entry])}")

safe_stage = os.path.join(work_dir, "staged_plugin")
os.mkdir(safe_stage, 0o755)
symlinks = []
src_fd = os.open(real_src, dir_flags)
try:
    copy_nofollow_dir_to_work(src_fd, safe_stage, [], symlinks)
finally:
    os.close(src_fd)

pj_fd = os.open(os.path.join(safe_stage, "plugin.json"), os.O_RDONLY | os.O_NOFOLLOW)
try:
    pj_st = os.fstat(pj_fd)
    if not stat.S_ISREG(pj_st.st_mode) or pj_st.st_size > 1048576:
        raise SystemExit("Staging directory missing regular plugin.json")
    with os.fdopen(pj_fd, "r", encoding="utf-8") as f:
        manifest = json.load(f)
except Exception:
    try:
        os.close(pj_fd)
    except OSError:
        pass
    raise

flags = manifest.get("flags") or []
if isinstance(flags, list) and not allow_root:
    if any(isinstance(x, str) and x.strip().lower() == "root" for x in flags):
        raise SystemExit("Refusing root-flagged plugin in passwordless helper")

safe_real = os.path.realpath(safe_stage)
for rel_parts, _ in symlinks:
    full = os.path.join(safe_stage, *rel_parts)
    resolved = os.path.realpath(full)
    if not (resolved == safe_real or resolved.startswith(safe_real + os.sep)):
        raise SystemExit(f"Escaping symlink rejected: {'/'.join(rel_parts)}")

if shutil.which("setfacl"):
    subprocess.run(["setfacl", "-RPb", "--", safe_stage], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

def harden_work_dir(cur_dir):
    dfd = os.open(cur_dir, dir_flags)
    try:
        strip_acl_fd(dfd)
        os.fchown(dfd, 0, 0)
        os.fchmod(dfd, 0o755)
        for entry in os.listdir(dfd):
            full = os.path.join(cur_dir, entry)
            st = os.lstat(entry, dir_fd=dfd)
            if stat.S_ISLNK(st.st_mode):
                os.chown(entry, 0, 0, dir_fd=dfd, follow_symlinks=False)
            elif stat.S_ISDIR(st.st_mode):
                harden_work_dir(full)
            elif stat.S_ISREG(st.st_mode):
                norm_mode = 0o755 if (st.st_mode & 0o111) else 0o644
                ffd = os.open(entry, os.O_RDONLY | os.O_NOFOLLOW, dir_fd=dfd)
                try:
                    strip_acl_fd(ffd)
                    os.fchown(ffd, 0, 0)
                    os.fchmod(ffd, norm_mode)
                finally:
                    os.close(ffd)
    finally:
        os.close(dfd)

harden_work_dir(safe_stage)

def copy_work_to_dir_fd(src_dir, dst_fd):
    for entry in os.listdir(src_dir):
        full = os.path.join(src_dir, entry)
        st = os.lstat(full)
        if stat.S_ISLNK(st.st_mode):
            tgt = os.readlink(full)
            os.symlink(tgt, entry, dir_fd=dst_fd)
            os.chown(entry, 0, 0, dir_fd=dst_fd, follow_symlinks=False)
        elif stat.S_ISDIR(st.st_mode):
            os.mkdir(entry, 0o755, dir_fd=dst_fd)
            sub_fd = os.open(entry, dir_flags, dir_fd=dst_fd)
            try:
                strip_acl_fd(sub_fd)
                os.fchown(sub_fd, 0, 0)
                os.fchmod(sub_fd, 0o755)
                copy_work_to_dir_fd(full, sub_fd)
            finally:
                os.close(sub_fd)
        elif stat.S_ISREG(st.st_mode):
            norm_mode = 0o755 if (st.st_mode & 0o111) else 0o644
            wfd = os.open(entry, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, norm_mode, dir_fd=dst_fd)
            try:
                with open(full, "rb") as rf:
                    while True:
                        chunk = rf.read(131072)
                        if not chunk:
                            break
                        mv = memoryview(chunk)
                        off = 0
                        while off < len(mv):
                            off += os.write(wfd, mv[off:])
                strip_acl_fd(wfd)
                os.fchown(wfd, 0, 0)
                os.fchmod(wfd, norm_mode)
            finally:
                os.close(wfd)

def rmtree_at(parent_fd, name):
    st = os.lstat(name, dir_fd=parent_fd)
    if stat.S_ISLNK(st.st_mode):
        raise SystemExit(f"Refusing to remove symlink: {name}")
    if stat.S_ISDIR(st.st_mode):
        sub_fd = os.open(name, dir_flags, dir_fd=parent_fd)
        try:
            for entry in os.listdir(sub_fd):
                est = os.lstat(entry, dir_fd=sub_fd)
                if stat.S_ISDIR(est.st_mode) and not stat.S_ISLNK(est.st_mode):
                    rmtree_at(sub_fd, entry)
                else:
                    os.unlink(entry, dir_fd=sub_fd)
        finally:
            os.close(sub_fd)
        os.rmdir(name, dir_fd=parent_fd)
    else:
        os.unlink(name, dir_fd=parent_fd)

rand_hex = secrets.token_hex(8)
tmp_name = f".{dir_name}.lindeck_new.{rand_hex}"
old_name = f".{dir_name}.lindeck_old.{rand_hex}"

home_fd = os.open(real_home, dir_flags)
try:
    try:
        hb_fd = os.open("homebrew", dir_flags, dir_fd=home_fd)
    except FileNotFoundError:
        os.mkdir("homebrew", 0o755, dir_fd=home_fd)
        hb_fd = os.open("homebrew", dir_flags, dir_fd=home_fd)
        os.fchown(hb_fd, uid, gid)
        os.fchmod(hb_fd, 0o755)
    try:
        try:
            pl_fd = os.open("plugins", dir_flags, dir_fd=hb_fd)
        except FileNotFoundError:
            os.mkdir("plugins", 0o755, dir_fd=hb_fd)
            pl_fd = os.open("plugins", dir_flags, dir_fd=hb_fd)
            os.fchown(pl_fd, 0, 0)
            os.fchmod(pl_fd, 0o755)
        try:
            os.mkdir(tmp_name, 0o700, dir_fd=pl_fd)
            tmp_fd = os.open(tmp_name, dir_flags, dir_fd=pl_fd)
            try:
                strip_acl_fd(tmp_fd)
                os.fchown(tmp_fd, 0, 0)
                os.fchmod(tmp_fd, 0o755)
                copy_work_to_dir_fd(safe_stage, tmp_fd)
            finally:
                os.close(tmp_fd)

            had_old = False
            try:
                tst = os.lstat(dir_name, dir_fd=pl_fd)
                if stat.S_ISLNK(tst.st_mode):
                    raise SystemExit("Refusing to overwrite symlink target")
                os.rename(dir_name, old_name, src_dir_fd=pl_fd, dst_dir_fd=pl_fd)
                had_old = True
            except FileNotFoundError:
                pass
            os.rename(tmp_name, dir_name, src_dir_fd=pl_fd, dst_dir_fd=pl_fd)
            if had_old:
                rmtree_at(pl_fd, old_name)
        finally:
            os.close(pl_fd)

        try:
            dis_fd = os.open("plugins_disabled", dir_flags, dir_fd=hb_fd)
            try:
                try:
                    dst = os.lstat(dir_name, dir_fd=dis_fd)
                    if stat.S_ISDIR(dst.st_mode) and not stat.S_ISLNK(dst.st_mode):
                        rmtree_at(dis_fd, dir_name)
                except FileNotFoundError:
                    pass
            finally:
                os.close(dis_fd)
        except FileNotFoundError:
            pass
    finally:
        os.close(hb_fd)
finally:
    os.close(home_fd)
PY

    if [[ "${ACTION}" == "install" ]]; then
      restart_decky
    fi
    ;;

  enable)
    DIR_NAME="${2:-}"
    validate_dir_name "${DIR_NAME}"
    check_homebrew_dirs
    python3 - "${REAL_HOME}" "${DIR_NAME}" <<'PY'
import os, stat, sys

real_home, dir_name = sys.argv[1], sys.argv[2]
dir_flags = os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW

def rmtree_at(parent_fd, name):
    st = os.lstat(name, dir_fd=parent_fd)
    if stat.S_ISLNK(st.st_mode):
        raise SystemExit(f"Refusing symlink destination: {name}")
    if stat.S_ISDIR(st.st_mode):
        sub_fd = os.open(name, dir_flags, dir_fd=parent_fd)
        try:
            for entry in os.listdir(sub_fd):
                est = os.lstat(entry, dir_fd=sub_fd)
                if stat.S_ISDIR(est.st_mode) and not stat.S_ISLNK(est.st_mode):
                    rmtree_at(sub_fd, entry)
                else:
                    os.unlink(entry, dir_fd=sub_fd)
        finally:
            os.close(sub_fd)
        os.rmdir(name, dir_fd=parent_fd)
    else:
        os.unlink(name, dir_fd=parent_fd)

home_fd = os.open(real_home, dir_flags)
try:
    hb_fd = os.open("homebrew", dir_flags, dir_fd=home_fd)
    try:
        dis_fd = os.open("plugins_disabled", dir_flags, dir_fd=hb_fd)
        try:
            sst = os.lstat(dir_name, dir_fd=dis_fd)
            if stat.S_ISLNK(sst.st_mode) or not stat.S_ISDIR(sst.st_mode):
                raise SystemExit(f"Disabled plugin directory not found: {dir_name}")
            try:
                pl_fd = os.open("plugins", dir_flags, dir_fd=hb_fd)
            except FileNotFoundError:
                os.mkdir("plugins", 0o755, dir_fd=hb_fd)
                pl_fd = os.open("plugins", dir_flags, dir_fd=hb_fd)
                os.fchown(pl_fd, 0, 0)
                os.fchmod(pl_fd, 0o755)
            try:
                def strip_acl_fd(fd):
                    if hasattr(os, "removexattr"):
                        proc_fd = f"/proc/self/fd/{fd}"
                        for attr in ("system.posix_acl_access", "system.posix_acl_default"):
                            try:
                                os.removexattr(proc_fd, attr)
                            except OSError:
                                pass

                def lexical_under_root(parent_rel, target):
                    if not target or os.path.isabs(target) or "\0" in target:
                        return None
                    parts = list(parent_rel)
                    for comp in target.split("/"):
                        if comp in ("", "."):
                            continue
                        if comp == "..":
                            if not parts:
                                return None
                            parts.pop()
                        else:
                            parts.append(comp)
                    return parts

                def harden_plugin_fd_recursive(cur_fd, rel_parts):
                    strip_acl_fd(cur_fd)
                    os.fchown(cur_fd, 0, 0)
                    os.fchmod(cur_fd, 0o755)
                    for entry in os.listdir(cur_fd):
                        if entry in (".", ".."):
                            continue
                        st = os.lstat(entry, dir_fd=cur_fd)
                        if stat.S_ISLNK(st.st_mode):
                            tgt = os.readlink(entry, dir_fd=cur_fd)
                            if lexical_under_root(rel_parts, tgt) is None:
                                raise SystemExit(f"Absolute or escaping symlink rejected: {'/'.join(rel_parts + [entry])}")
                            os.chown(entry, 0, 0, dir_fd=cur_fd, follow_symlinks=False)
                        elif stat.S_ISDIR(st.st_mode):
                            sub_fd = os.open(entry, dir_flags, dir_fd=cur_fd)
                            try:
                                harden_plugin_fd_recursive(sub_fd, rel_parts + [entry])
                            finally:
                                os.close(sub_fd)
                        elif stat.S_ISREG(st.st_mode):
                            ffd = os.open(entry, os.O_RDONLY | os.O_NOFOLLOW, dir_fd=cur_fd)
                            try:
                                fst = os.fstat(ffd)
                                if not stat.S_ISREG(fst.st_mode):
                                    raise SystemExit(f"Non-regular file rejected: {entry}")
                                strip_acl_fd(ffd)
                                os.fchown(ffd, 0, 0)
                                os.fchmod(ffd, 0o755 if (fst.st_mode & 0o111) else 0o644)
                            finally:
                                os.close(ffd)
                        else:
                            raise SystemExit(f"Unsupported special file rejected: {'/'.join(rel_parts + [entry])}")

                d_fd = os.open(dir_name, dir_flags, dir_fd=dis_fd)
                try:
                    harden_plugin_fd_recursive(d_fd, [])
                finally:
                    os.close(d_fd)
                try:
                    rmtree_at(pl_fd, dir_name)
                except FileNotFoundError:
                    pass
                os.rename(dir_name, dir_name, src_dir_fd=dis_fd, dst_dir_fd=pl_fd)
            finally:
                os.close(pl_fd)
        finally:
            os.close(dis_fd)
    finally:
        os.close(hb_fd)
finally:
    os.close(home_fd)
PY
    restart_decky
    ;;

  safe-mode-restore)
    check_homebrew_dirs
    shift 1 || true
    for d in "$@"; do
      validate_dir_name "${d}"
    done
    python3 - "${REAL_HOME}" "$@" <<'PY'
import os, stat, sys

real_home = sys.argv[1]
dirs = sys.argv[2:]
dir_flags = os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW

def rmtree_at(parent_fd, name):
    st = os.lstat(name, dir_fd=parent_fd)
    if stat.S_ISLNK(st.st_mode):
        raise SystemExit(f"Refusing symlink during safe-mode-restore: {name}")
    if stat.S_ISDIR(st.st_mode):
        sub_fd = os.open(name, dir_flags, dir_fd=parent_fd)
        try:
            for entry in os.listdir(sub_fd):
                est = os.lstat(entry, dir_fd=sub_fd)
                if stat.S_ISDIR(est.st_mode) and not stat.S_ISLNK(est.st_mode):
                    rmtree_at(sub_fd, entry)
                else:
                    os.unlink(entry, dir_fd=sub_fd)
        finally:
            os.close(sub_fd)
        os.rmdir(name, dir_fd=parent_fd)
    else:
        os.unlink(name, dir_fd=parent_fd)

def strip_acl_fd(fd):
    if hasattr(os, "removexattr"):
        proc_fd = f"/proc/self/fd/{fd}"
        for attr in ("system.posix_acl_access", "system.posix_acl_default"):
            try:
                os.removexattr(proc_fd, attr)
            except OSError:
                pass

def lexical_under_root(parent_rel, target):
    if not target or os.path.isabs(target) or "\0" in target:
        return None
    parts = list(parent_rel)
    for comp in target.split("/"):
        if comp in ("", "."):
            continue
        if comp == "..":
            if not parts:
                return None
            parts.pop()
        else:
            parts.append(comp)
    return parts

def harden_plugin_fd_recursive(cur_fd, rel_parts):
    strip_acl_fd(cur_fd)
    os.fchown(cur_fd, 0, 0)
    os.fchmod(cur_fd, 0o755)
    for entry in os.listdir(cur_fd):
        if entry in (".", ".."):
            continue
        st = os.lstat(entry, dir_fd=cur_fd)
        if stat.S_ISLNK(st.st_mode):
            tgt = os.readlink(entry, dir_fd=cur_fd)
            if lexical_under_root(rel_parts, tgt) is None:
                raise SystemExit(f"Absolute or escaping symlink rejected: {'/'.join(rel_parts + [entry])}")
            os.chown(entry, 0, 0, dir_fd=cur_fd, follow_symlinks=False)
        elif stat.S_ISDIR(st.st_mode):
            sub_fd = os.open(entry, dir_flags, dir_fd=cur_fd)
            try:
                harden_plugin_fd_recursive(sub_fd, rel_parts + [entry])
            finally:
                os.close(sub_fd)
        elif stat.S_ISREG(st.st_mode):
            ffd = os.open(entry, os.O_RDONLY | os.O_NOFOLLOW, dir_fd=cur_fd)
            try:
                fst = os.fstat(ffd)
                if not stat.S_ISREG(fst.st_mode):
                    raise SystemExit(f"Non-regular file rejected: {entry}")
                strip_acl_fd(ffd)
                os.fchown(ffd, 0, 0)
                os.fchmod(ffd, 0o755 if (fst.st_mode & 0o111) else 0o644)
            finally:
                os.close(ffd)
        else:
            raise SystemExit(f"Unsupported special file rejected: {'/'.join(rel_parts + [entry])}")

home_fd = os.open(real_home, dir_flags)
try:
    hb_fd = os.open("homebrew", dir_flags, dir_fd=home_fd)
    try:
        try:
            pl_fd = os.open("plugins", dir_flags, dir_fd=hb_fd)
        except FileNotFoundError:
            os.mkdir("plugins", 0o755, dir_fd=hb_fd)
            pl_fd = os.open("plugins", dir_flags, dir_fd=hb_fd)
            os.fchown(pl_fd, 0, 0)
            os.fchmod(pl_fd, 0o755)
        try:
            try:
                dis_fd = os.open("plugins_disabled", dir_flags, dir_fd=hb_fd)
            except FileNotFoundError:
                dis_fd = None
            try:
                if dis_fd is not None:
                    for d in dirs:
                        try:
                            sst = os.lstat(d, dir_fd=dis_fd)
                            if stat.S_ISLNK(sst.st_mode):
                                raise SystemExit(f"Refusing symlink during safe-mode-restore: {d}")
                            if stat.S_ISDIR(sst.st_mode):
                                d_fd = os.open(d, dir_flags, dir_fd=dis_fd)
                                try:
                                    harden_plugin_fd_recursive(d_fd, [])
                                finally:
                                    os.close(d_fd)
                                try:
                                    rmtree_at(pl_fd, d)
                                except FileNotFoundError:
                                    pass
                                os.rename(d, d, src_dir_fd=dis_fd, dst_dir_fd=pl_fd)
                        except FileNotFoundError:
                            pass
                    try:
                        mst = os.lstat(".lindeck-safemode.json", dir_fd=dis_fd)
                        if stat.S_ISREG(mst.st_mode) and not stat.S_ISLNK(mst.st_mode):
                            os.unlink(".lindeck-safemode.json", dir_fd=dis_fd)
                    except FileNotFoundError:
                        pass
            finally:
                if dis_fd is not None:
                    os.close(dis_fd)
        finally:
            os.close(pl_fd)
    finally:
        os.close(hb_fd)
finally:
    os.close(home_fd)
PY
    restart_decky
    ;;

  *)
    echo "Unsupported root plugin action: ${ACTION}" >&2
    exit 1
    ;;
esac
"##;

/// Compile-time constant setup script invoked via ONE user-approved `pkexec` prompt
/// to install or cleanly remove the root-owned helper (`/etc/lindeck/decky-plugin-op.sh`),
/// least-privilege Polkit rule (`/etc/polkit-1/rules.d/49-lindeck-decky.rules`),
/// and SteamOS atomic-update persistence drop-in (`/etc/atomic-update.conf.d/lindeck-polkit.conf`).
/// Never writes to SteamOS read-only root (`/usr`).
#[cfg(any(target_os = "linux", test))]
const DECKY_POLKIT_SETUP_SCRIPT: &str = r#"#!/usr/bin/bash
set -euo pipefail
umask 077

WORK_DIR="$(mktemp -d /tmp/lindeck-polkit-setup.XXXXXX)"
cleanup() {
  rm -rf -- "${WORK_DIR}"
}
trap cleanup EXIT

if [[ -z "${PKEXEC_UID:-}" ]] || ! [[ "${PKEXEC_UID}" =~ ^[0-9]+$ ]] || [[ "${PKEXEC_UID}" -eq 0 ]]; then
  echo "Must be invoked via pkexec by a non-root user" >&2
  exit 1
fi

PASSWD_LINE="$(getent passwd "${PKEXEC_UID}")"
USER_NAME="$(printf '%s' "${PASSWD_LINE}" | cut -d: -f1)"
USER_HOME="$(printf '%s' "${PASSWD_LINE}" | cut -d: -f6)"

if ! [[ "${USER_NAME}" =~ ^[a-zA-Z_][a-zA-Z0-9._-]{0,31}$ ]]; then
  echo "Unsafe username rejected: ${USER_NAME}" >&2
  exit 1
fi
if [[ -z "${USER_HOME}" || "${USER_HOME}" == "/" || ! -d "${USER_HOME}" || -L "${USER_HOME}" ]]; then
  echo "Failed to resolve valid non-symlink user home directory" >&2
  exit 1
fi

ACTION="${1:-}"
HELPER_DIR="/etc/lindeck"
HELPER_DST="${HELPER_DIR}/decky-plugin-op.sh"
MARKER_DST="${HELPER_DIR}/polkit-enabled.json"
POLKIT_DIR="/etc/polkit-1/rules.d"
RULE_DST="${POLKIT_DIR}/49-lindeck-decky.rules"
ATOMIC_DIR="/etc/atomic-update.conf.d"
ATOMIC_DST="${ATOMIC_DIR}/lindeck-polkit.conf"

for p in "${HELPER_DIR}" "${HELPER_DST}" "${MARKER_DST}" "${POLKIT_DIR}" "${RULE_DST}" "${ATOMIC_DST}"; do
  if [[ -L "${p}" ]]; then
    echo "Refusing to operate on symlink path: ${p}" >&2
    exit 1
  fi
done

case "${ACTION}" in
  enable)
    HELPER_SRC="${2:-}"
    EXPECTED_SHA="${3:-}"
    if [[ -z "${HELPER_SRC}" || ! -f "${HELPER_SRC}" || -L "${HELPER_SRC}" ]]; then
      echo "Invalid helper source file" >&2
      exit 1
    fi
    if ! [[ "${EXPECTED_SHA}" =~ ^[0-9a-f]{64}$ ]]; then
      echo "Invalid expected SHA-256 hex" >&2
      exit 1
    fi

    REAL_SRC="$(realpath -e -- "${HELPER_SRC}")"
    REAL_HOME="$(realpath -e -- "${USER_HOME}")"
    case "${REAL_SRC}" in
      "${REAL_HOME}/"*"/lindeck/bin/decky-plugin-op.sh")
        ;;
      *)
        echo "Helper source outside allowed lindeck bin directory" >&2
        exit 1
        ;;
    esac

    # Copy user-staged script into root-owned 0700 WORK_DIR via O_NOFOLLOW BEFORE SHA-256 verification
    SAFE_HELPER="${WORK_DIR}/decky-plugin-op.sh"
    python3 - "${REAL_SRC}" "${SAFE_HELPER}" <<'PY'
import os, stat, sys

src, dst = sys.argv[1], sys.argv[2]
fd = os.open(src, os.O_RDONLY | os.O_NOFOLLOW)
try:
    st = os.fstat(fd)
    if not stat.S_ISREG(st.st_mode) or st.st_size > 1048576:
        raise SystemExit("Helper source invalid or exceeds size limit")
    chunks = []
    total = 0
    while True:
        b = os.read(fd, 65536)
        if not b:
            break
        total += len(b)
        if total > 1048576:
            raise SystemExit("Helper source grew beyond size limit")
        chunks.append(b)
    data = b"".join(chunks)
finally:
    os.close(fd)
with open(dst, "wb") as f:
    f.write(data)
PY

    ACTUAL_SHA="$(sha256sum -- "${SAFE_HELPER}" | awk '{print $1}')"
    if [[ "${ACTUAL_SHA}" != "${EXPECTED_SHA}" ]]; then
      echo "Helper script SHA-256 verification failed" >&2
      exit 1
    fi

    if [[ ! -d "${POLKIT_DIR}" ]]; then
      echo "当前系统未找到 /etc/polkit-1/rules.d 目录（可能为旧版 Polkit），无法启用免密规则" >&2
      exit 1
    fi

    mkdir -p -- "${HELPER_DIR}"
    chown root:root -- "${HELPER_DIR}"
    chmod 0755 -- "${HELPER_DIR}"

    TMP_HELPER="$(mktemp "${HELPER_DIR}/.decky-plugin-op.XXXXXX")"
    cp -- "${SAFE_HELPER}" "${TMP_HELPER}"
    chown root:root -- "${TMP_HELPER}"
    chmod 0755 -- "${TMP_HELPER}"
    mv -fT -- "${TMP_HELPER}" "${HELPER_DST}"

    if ! "${HELPER_DST}" ping >/dev/null 2>&1; then
      rm -f -- "${HELPER_DST}"
      rmdir -- "${HELPER_DIR}" 2>/dev/null || true
      echo "无法直接执行 ${HELPER_DST}（/etc 分区可能带有 noexec 挂载限制），已自动回滚" >&2
      exit 1
    fi

    TMP_RULE="$(mktemp "${POLKIT_DIR}/.49-lindeck-decky.rules.XXXXXX")"
    cat > "${TMP_RULE}" <<EOF
/* Managed by LinDeck: allow local active desktop user to run root-owned Decky plugin helper without repeated password prompts */
polkit.addRule(function(action, subject) {
    if (action.id === "org.freedesktop.policykit.exec" &&
        action.lookup("user") === "root" &&
        action.lookup("program") === "/etc/lindeck/decky-plugin-op.sh" &&
        subject.local &&
        subject.active &&
        subject.user === "${USER_NAME}") {
        return polkit.Result.YES;
    }
});
EOF
    chown root:root -- "${TMP_RULE}"
    chmod 0644 -- "${TMP_RULE}"
    mv -fT -- "${TMP_RULE}" "${RULE_DST}"

    STEAMOS_PERSIST="false"
    if [[ -d "${ATOMIC_DIR}" || -d "/usr/lib/atomic-update.conf.d" ]] || grep -qi '^ID=steamos' /etc/os-release 2>/dev/null; then
      mkdir -p -- "${ATOMIC_DIR}"
      chown root:root -- "${ATOMIC_DIR}"
      chmod 0755 -- "${ATOMIC_DIR}"
      TMP_ATOMIC="$(mktemp "${ATOMIC_DIR}/.lindeck-polkit.conf.XXXXXX")"
      cat > "${TMP_ATOMIC}" <<'EOF'
# Preserve LinDeck passwordless Decky plugin helper and Polkit rule across SteamOS atomic updates
/etc/lindeck
/etc/polkit-1/rules.d/49-lindeck-decky.rules
EOF
      chown root:root -- "${TMP_ATOMIC}"
      chmod 0644 -- "${TMP_ATOMIC}"
      mv -fT -- "${TMP_ATOMIC}" "${ATOMIC_DST}"
      STEAMOS_PERSIST="true"
    fi

    TMP_MARKER="$(mktemp "${HELPER_DIR}/.polkit-enabled.json.XXXXXX")"
    cat > "${TMP_MARKER}" <<EOF
{"schema_version":1,"user":"${USER_NAME}","helper_sha256":"${ACTUAL_SHA}","rule_path":"${RULE_DST}","steamos_persist":${STEAMOS_PERSIST}}
EOF
    chown root:root -- "${TMP_MARKER}"
    chmod 0644 -- "${TMP_MARKER}"
    mv -fT -- "${TMP_MARKER}" "${MARKER_DST}"

    sleep 0.4
    ;;

  disable)
    rm -f -- "${RULE_DST}" "${ATOMIC_DST}" "${MARKER_DST}" "${HELPER_DST}"
    rmdir -- "${HELPER_DIR}" 2>/dev/null || true
    sleep 0.3
    ;;

  *)
    echo "Unsupported setup action: ${ACTION}" >&2
    exit 1
    ;;
esac
"#;

/// Compile-time constant privileged installer for Decky Loader (`PluginLoader` binary).
/// CRITICAL SECURITY BOUNDARY: This script is NEVER placed in `/etc/lindeck/` or allowed
/// in `/etc/polkit-1/rules.d/49-lindeck-decky.rules` — it ALWAYS requires an explicit
/// user-approved `pkexec` password prompt so no unprivileged user process can silently
/// replace the root-executed `PluginLoader` ELF binary.
/// Strictly preserves `~/homebrew/plugins/`, `settings/`, `data/`, and `logs/`.
#[cfg(any(target_os = "linux", test))]
const DECKY_LOADER_INSTALL_SCRIPT: &str = r#"#!/usr/bin/bash
set -euo pipefail
umask 077

WORK_DIR="$(mktemp -d /tmp/lindeck-loader.XXXXXX)"
cleanup() {
  rm -rf -- "${WORK_DIR}"
}
trap cleanup EXIT

if [[ -z "${PKEXEC_UID:-}" ]] || ! [[ "${PKEXEC_UID}" =~ ^[0-9]+$ ]] || [[ "${PKEXEC_UID}" -eq 0 ]]; then
  echo "Must be invoked via pkexec by a non-root user" >&2
  exit 1
fi

PASSWD_LINE="$(getent passwd "${PKEXEC_UID}")"
USER_GID="$(printf '%s' "${PASSWD_LINE}" | cut -d: -f4)"
USER_HOME="$(printf '%s' "${PASSWD_LINE}" | cut -d: -f6)"

if ! [[ "${USER_GID}" =~ ^[0-9]+$ ]]; then
  echo "Failed to resolve valid user GID" >&2
  exit 1
fi
if [[ -z "${USER_HOME}" || "${USER_HOME}" == "/" || ! -d "${USER_HOME}" || -L "${USER_HOME}" ]]; then
  echo "Failed to resolve valid non-symlink user home directory" >&2
  exit 1
fi

CHANNEL="${1:-}"
STAGED_BIN="${2:-}"
EXPECTED_SHA="${3:-}"
VERSION="${4:-}"

case "${CHANNEL}" in
  stable) LOG_LEVEL="INFO" ;;
  prerelease) LOG_LEVEL="DEBUG" ;;
  *)
    echo "Unsupported Decky channel: ${CHANNEL}" >&2
    exit 1
    ;;
esac

if [[ -z "${STAGED_BIN}" || ! -f "${STAGED_BIN}" || -L "${STAGED_BIN}" ]]; then
  echo "Invalid staged PluginLoader binary" >&2
  exit 1
fi
if ! [[ "${EXPECTED_SHA}" =~ ^[0-9a-f]{64}$ ]]; then
  echo "Invalid expected SHA-256 hex" >&2
  exit 1
fi
if ! [[ "${VERSION}" =~ ^[A-Za-z0-9._+-]{1,64}$ ]]; then
  echo "Invalid Decky Loader version string" >&2
  exit 1
fi

REAL_SRC="$(realpath -e -- "${STAGED_BIN}")"
REAL_HOME="$(realpath -e -- "${USER_HOME}")"
case "${REAL_SRC}" in
  "${REAL_HOME}/"*"/lindeck/plugins/staging/loader-"*"/"*)
    ;;
  *)
    echo "Staged PluginLoader outside allowed lindeck staging prefix" >&2
    exit 1
    ;;
esac

# Copy staged binary into root-owned 0700 WORK_DIR via O_NOFOLLOW BEFORE SHA-256 & ELF checks
SAFE_BIN="${WORK_DIR}/PluginLoader"
python3 - "${REAL_SRC}" "${SAFE_BIN}" <<'PY'
import os, stat, sys

src, dst = sys.argv[1], sys.argv[2]
max_bytes = 268435456
fd = os.open(src, os.O_RDONLY | os.O_NOFOLLOW)
try:
    st = os.fstat(fd)
    if not stat.S_ISREG(st.st_mode) or st.st_size > max_bytes:
        raise SystemExit("Staged PluginLoader invalid or exceeds size limit")
    total = 0
    with open(dst, "wb") as out:
        while True:
            b = os.read(fd, 131072)
            if not b:
                break
            total += len(b)
            if total > max_bytes:
                raise SystemExit("Staged PluginLoader grew beyond size limit")
            out.write(b)
finally:
    os.close(fd)
PY

# Verify SHA-256 and ELF magic strictly on root-owned WORK_DIR copy
ACTUAL_SHA="$(sha256sum -- "${SAFE_BIN}" | awk '{print $1}')"
if [[ "${ACTUAL_SHA}" != "${EXPECTED_SHA}" ]]; then
  echo "PluginLoader SHA-256 verification failed inside root" >&2
  exit 1
fi

ELF_MAGIC="$(od -An -tx1 -N4 -- "${SAFE_BIN}" | tr -d ' \t\r\n')"
if [[ "${ELF_MAGIC}" != "7f454c46" ]]; then
  echo "Staged PluginLoader is not a valid ELF binary" >&2
  exit 1
fi

HOMEBREW_DIR="${USER_HOME}/homebrew"
SERVICES_DIR="${HOMEBREW_DIR}/services"
LOADER_DST="${SERVICES_DIR}/PluginLoader"
VERSION_DST="${SERVICES_DIR}/.loader.version"
UNIT_DST="/etc/systemd/system/plugin_loader.service"
ATOMIC_DIR="/etc/atomic-update.conf.d"
ATOMIC_DST="${ATOMIC_DIR}/lindeck-decky-loader.conf"

for p in "${HOMEBREW_DIR}" "${SERVICES_DIR}" "${LOADER_DST}" "${VERSION_DST}" "${ATOMIC_DIR}" "${ATOMIC_DST}"; do
  if [[ -L "${p}" ]]; then
    echo "Refusing to operate on symlink path: ${p}" >&2
    exit 1
  fi
done

if [[ -L "${UNIT_DST}" ]]; then
  LINK_TGT="$(readlink -- "${UNIT_DST}" || true)"
  if [[ "${LINK_TGT}" == "/dev/null" ]]; then
    systemctl unmask plugin_loader.service || rm -f -- "${UNIT_DST}"
  else
    echo "Refusing unexpected symlink systemd unit: ${UNIT_DST}" >&2
    exit 1
  fi
fi

# Stop active service cleanly before swapping binary
if systemctl is-active --quiet plugin_loader.service 2>/dev/null; then
  systemctl stop plugin_loader.service || true
fi

# All ~/homebrew operations pinned step-by-step via O_NOFOLLOW + dir_fd (zero pathname TOCTOU)
python3 - "${REAL_HOME}" "${PKEXEC_UID}" "${USER_GID}" "${SAFE_BIN}" "${VERSION}" <<'PY'
import os, secrets, shutil, stat, subprocess, sys

real_home, uid, gid, safe_bin, version = sys.argv[1], int(sys.argv[2]), int(sys.argv[3]), sys.argv[4], sys.argv[5]
dir_flags = os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW

def open_or_mkdir_fd(parent_fd, name, mode, owner_uid=None, owner_gid=None):
    try:
        st = os.lstat(name, dir_fd=parent_fd)
        if stat.S_ISLNK(st.st_mode):
            raise SystemExit(f"Refusing symlink directory: {name}")
    except FileNotFoundError:
        os.mkdir(name, mode, dir_fd=parent_fd)
    fd = os.open(name, dir_flags, dir_fd=parent_fd)
    if owner_uid is not None and owner_gid is not None:
        os.fchown(fd, owner_uid, owner_gid)
    os.fchmod(fd, mode)
    return fd

def chown_tree_nofollow(cur_fd, target_uid, target_gid):
    os.fchown(cur_fd, target_uid, target_gid)
    for entry in os.listdir(cur_fd):
        if entry in (".", ".."):
            continue
        st = os.lstat(entry, dir_fd=cur_fd)
        if stat.S_ISLNK(st.st_mode):
            os.chown(entry, target_uid, target_gid, dir_fd=cur_fd, follow_symlinks=False)
        elif stat.S_ISDIR(st.st_mode):
            sub_fd = os.open(entry, dir_flags, dir_fd=cur_fd)
            try:
                chown_tree_nofollow(sub_fd, target_uid, target_gid)
            finally:
                os.close(sub_fd)
        elif stat.S_ISREG(st.st_mode):
            ffd = os.open(entry, os.O_RDONLY | os.O_NOFOLLOW, dir_fd=cur_fd)
            try:
                os.fchown(ffd, target_uid, target_gid)
            finally:
                os.close(ffd)

selinux_enforcing = False
if shutil.which("getenforce") and shutil.which("chcon"):
    try:
        res = subprocess.run(["getenforce"], capture_output=True, text=True, timeout=3)
        selinux_enforcing = res.stdout.strip() == "Enforcing"
    except Exception:
        selinux_enforcing = False

home_fd = os.open(real_home, dir_flags)
try:
    hb_fd = open_or_mkdir_fd(home_fd, "homebrew", 0o755, uid, gid)
    try:
        pl_fd = open_or_mkdir_fd(hb_fd, "plugins", 0o755)
        os.close(pl_fd)

        for udir in ("settings", "data", "logs"):
            ufd = open_or_mkdir_fd(hb_fd, udir, 0o755, uid, gid)
            try:
                chown_tree_nofollow(ufd, uid, gid)
            finally:
                os.close(ufd)

        svc_fd = open_or_mkdir_fd(hb_fd, "services", 0o755, 0, 0)
        try:
            for target in ("PluginLoader", ".loader.version"):
                try:
                    st = os.lstat(target, dir_fd=svc_fd)
                    if stat.S_ISLNK(st.st_mode):
                        raise SystemExit(f"Refusing symlink target: {target}")
                except FileNotFoundError:
                    pass

            tmp_bin = f".PluginLoader.{secrets.token_hex(8)}"
            bfd = os.open(tmp_bin, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o755, dir_fd=svc_fd)
            try:
                with open(safe_bin, "rb") as rf:
                    while True:
                        chunk = rf.read(131072)
                        if not chunk:
                            break
                        mv = memoryview(chunk)
                        off = 0
                        while off < len(mv):
                            off += os.write(bfd, mv[off:])
                os.fchown(bfd, 0, 0)
                os.fchmod(bfd, 0o755)
                os.fsync(bfd)
                if selinux_enforcing:
                    try:
                        subprocess.run(
                            ["chcon", "-t", "bin_t", f"/proc/self/fd/{bfd}"],
                            pass_fds=(bfd,),
                            stdout=subprocess.DEVNULL,
                            stderr=subprocess.DEVNULL,
                        )
                    except Exception:
                        pass
            except Exception:
                os.close(bfd)
                try:
                    os.unlink(tmp_bin, dir_fd=svc_fd)
                except OSError:
                    pass
                raise
            os.close(bfd)
            os.replace(tmp_bin, "PluginLoader", src_dir_fd=svc_fd, dst_dir_fd=svc_fd)

            tmp_ver = f".loader.version.{secrets.token_hex(8)}"
            ver_bytes = (version + "\n").encode("utf-8")
            vfd = os.open(tmp_ver, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o644, dir_fd=svc_fd)
            try:
                mv = memoryview(ver_bytes)
                off = 0
                while off < len(mv):
                    off += os.write(vfd, mv[off:])
                os.fchown(vfd, 0, 0)
                os.fchmod(vfd, 0o644)
                os.fsync(vfd)
            except Exception:
                os.close(vfd)
                try:
                    os.unlink(tmp_ver, dir_fd=svc_fd)
                except OSError:
                    pass
                raise
            os.close(vfd)
            os.replace(tmp_ver, ".loader.version", src_dir_fd=svc_fd, dst_dir_fd=svc_fd)
        finally:
            os.close(svc_fd)
    finally:
        os.close(hb_fd)
finally:
    os.close(home_fd)
PY

TMP_UNIT="$(mktemp /etc/systemd/system/.plugin_loader.service.XXXXXX)"
cat > "${TMP_UNIT}" <<EOF
[Unit]
Description=SteamDeck Plugin Loader
After=network.target

[Service]
Type=simple
User=root
Restart=always
KillMode=process
TimeoutStopSec=15
ExecStart=${USER_HOME}/homebrew/services/PluginLoader
WorkingDirectory=${USER_HOME}/homebrew/services
Environment=UNPRIVILEGED_PATH=${USER_HOME}/homebrew
Environment=PRIVILEGED_PATH=${USER_HOME}/homebrew
Environment=LOG_LEVEL=${LOG_LEVEL}

[Install]
WantedBy=multi-user.target
EOF
chown root:root -- "${TMP_UNIT}"
chmod 0644 -- "${TMP_UNIT}"
mv -fT -- "${TMP_UNIT}" "${UNIT_DST}"

if [[ -d "${ATOMIC_DIR}" || -d "/usr/lib/atomic-update.conf.d" ]] || grep -qi '^ID=steamos' /etc/os-release 2>/dev/null; then
  mkdir -p -- "${ATOMIC_DIR}"
  chown root:root -- "${ATOMIC_DIR}"
  chmod 0755 -- "${ATOMIC_DIR}"
  TMP_AT="$(mktemp "${ATOMIC_DIR}/.lindeck-decky-loader.conf.XXXXXX")"
  cat > "${TMP_AT}" <<'EOF'
# Preserve Decky Loader systemd service across SteamOS RAUC atomic updates
/etc/systemd/system/plugin_loader.service
/etc/systemd/system/multi-user.target.wants/plugin_loader.service
EOF
  chown root:root -- "${TMP_AT}"
  chmod 0644 -- "${TMP_AT}"
  mv -fT -- "${TMP_AT}" "${ATOMIC_DST}"
fi

systemctl daemon-reload
systemctl reset-failed plugin_loader.service 2>/dev/null || true
systemctl enable --now plugin_loader.service
"#;

// ==================== Data Models (All Carry #[serde(default)]) ====================

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SteamCheckItem {
    pub id: String,
    pub title: String,
    /// "ok" | "warn" | "error"
    pub status: String,
    pub summary: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SteamEndpointProbe {
    pub id: String,
    pub label: String,
    pub host: String,
    pub ok: bool,
    pub latency_ms: u64,
    pub ip_version: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SteamLoginDiagnostics {
    pub checked_at: String,
    pub active_wifi_name: Option<String>,
    pub active_wifi_device: Option<String>,
    pub wifi_ipv6_method: String,
    pub wifi_dns_servers: Vec<String>,
    pub wifi_ignore_auto_dns: bool,
    pub resolv_nameservers: Vec<String>,
    pub stale_proxy_dns_detected: bool,
    pub endpoints: Vec<SteamEndpointProbe>,
    pub htmlcache_bytes: u64,
    pub httpcache_bytes: u64,
    pub package_tmp_bytes: u64,
    pub decky_service_active: bool,
    pub cef_enabled: bool,
    pub port_8080_conflict: Option<String>,
    pub ntp_synchronized: Option<bool>,
    pub home_available_bytes: u64,
    pub checks: Vec<SteamCheckItem>,
    pub recommended_actions: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SteamCacheRepairResult {
    pub steam_stopped: bool,
    pub cleared_paths: Vec<String>,
    pub freed_bytes: u64,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct WifiOptimizeResult {
    pub connection_name: String,
    pub mode: String,
    pub applied_ipv6_method: String,
    pub applied_dns: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct InstalledDeckyPlugin {
    pub dir_name: String,
    pub name: String,
    pub author: String,
    pub version: String,
    pub description: String,
    pub enabled: bool,
    pub requires_root: bool,
    pub flags: Vec<String>,
    pub size_bytes: u64,
    pub settings_bytes: u64,
    pub path: String,
    /// "lindeck_patched" | "pack_upgradable" | "needs_repatch" | "native_zh" | "steam_tokens" | "patch_available" | "english_only"
    pub i18n_status: String,
    pub i18n_label: String,
    pub i18n_patched_entries: usize,
    pub i18n_pack_id: Option<String>,
    pub i18n_can_apply: bool,
    pub i18n_can_restore: bool,
    pub i18n_needs_repatch: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct FramegenEnvStatus {
    pub lossless_scaling_installed: bool,
    pub lossless_scaling_path: Option<String>,
    pub lossless_beta_key: Option<String>,
    pub lossless_beta_ready: bool,
    pub lsfg_vk_dll_found: bool,
    pub lsfg_vk_dll_path: Option<String>,
    pub lossless_dll_found: bool,
    pub lossless_dll_path: Option<String>,
    pub lsfg_vk_layer_found: bool,
    pub lsfg_vk_config_found: bool,
    pub bundled_lsfg_tar_found: bool,
    pub bundled_lsfg_tar_path: Option<String>,
    pub legacy_v1_leftovers: Vec<String>,
    pub decky_lsfg_vk_installed: bool,
    pub decky_lsfg_vk_version: Option<String>,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct LsfgDeployResult {
    pub extracted_from: String,
    pub cleaned_legacy_items: Vec<String>,
    pub config_path: String,
    pub dll_configured: Option<String>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct DeckyPasswordlessStatus {
    pub enabled: bool,
    pub needs_refresh: bool,
    pub configured_user: Option<String>,
    pub steamos_persist: bool,
    pub helper_path: String,
    pub rule_path: String,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct DeckyPasswordlessResult {
    pub enabled: bool,
    pub steamos_persist: bool,
    pub message: String,
    pub status: DeckyPasswordlessStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct DeckyEnvironmentStatus {
    pub decky_installed: bool,
    pub loader_binary_path: Option<String>,
    pub service_active: bool,
    pub service_enabled: bool,
    pub cef_enabled: bool,
    pub homebrew_dir: String,
    pub plugins_dir_writable: bool,
    pub user_password_set: Option<bool>,
    pub port_8080_conflict: Option<String>,
    pub installed_plugins: Vec<InstalledDeckyPlugin>,
    pub framegen: FramegenEnvStatus,
    pub passwordless: DeckyPasswordlessStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct DeckyServiceResult {
    pub action: String,
    pub service_active: bool,
    pub service_enabled: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct I18nPacksMeta {
    #[serde(alias = "asset_name")]
    pub file_name: String,
    pub sha256: String,
    pub size_bytes: u64,
    pub pack_count: usize,
    pub download_url_gitcode: String,
    pub download_url_github: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct DeckyLoaderReleaseInfo {
    pub version: String,
    pub published_at: String,
    pub asset_name: String,
    pub sha256: String,
    pub size_bytes: u64,
    pub source_url: String,
    pub steam_beta_note: String,
    pub download_url_gitcode: String,
    pub download_url_github: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct DeckyLoaderMirrors {
    pub license: String,
    pub upstream_url: String,
    pub stable: Option<DeckyLoaderReleaseInfo>,
    pub prerelease: Option<DeckyLoaderReleaseInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct CatalogPluginItem {
    pub id: String,
    pub plugin_dir: String,
    pub name: String,
    pub zh_name: String,
    pub aliases: Vec<String>,
    pub downloads: u64,
    pub shard_tag: String,
    pub i18n_status: String,
    pub i18n_entry_count: usize,
    pub is_first_party: bool,
    pub category: String,
    pub summary: String,
    pub description: String,
    pub author: String,
    pub license: String,
    pub upstream_url: String,
    pub version: String,
    pub zip_name: String,
    pub sha256: String,
    pub size_bytes: u64,
    pub requires_root: bool,
    /// "direct" | "partial" | "overseas"
    pub cn_network_tier: String,
    pub cn_network_note: String,
    pub download_url_gitcode: String,
    pub download_url_github: String,
    pub installed: bool,
    pub installed_version: Option<String>,
    pub update_available: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct DeckyCatalogResponse {
    pub schema_version: u32,
    pub generated_at: Option<String>,
    pub tag: String,
    pub plugins: Vec<CatalogPluginItem>,
    pub i18n_packs: Option<I18nPacksMeta>,
    pub decky_loader: Option<DeckyLoaderMirrors>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct PluginCatalogReport {
    pub fetched_at: String,
    pub selected_source: Option<String>,
    pub selected_label: String,
    pub gitcode_ok: bool,
    pub gitcode_latency_ms: u64,
    pub github_ok: bool,
    pub github_latency_ms: u64,
    pub catalog_updated_at: Option<String>,
    pub notice: Option<String>,
    pub plugins: Vec<CatalogPluginItem>,
    pub i18n_packs: Option<I18nPacksMeta>,
    pub decky_loader: Option<DeckyLoaderMirrors>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct PluginInstallResult {
    pub plugin_name: String,
    pub plugin_dir: String,
    pub version: String,
    pub source_used: String,
    pub sha256_hex: Option<String>,
    pub requires_root: bool,
    pub restarted_decky: bool,
    pub localized: bool,
    pub i18n_status: String,
    pub i18n_entries: usize,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct DeckyActionResult {
    pub ok: bool,
    pub dir_name: String,
    pub restarted_decky: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct PluginI18nItemOutcome {
    pub dir_name: String,
    pub name: String,
    /// "patched" | "skipped_native_zh" | "skipped_already_patched" | "skipped_no_pack" | "error"
    pub status: String,
    pub matched_entries: usize,
    pub pack_id: Option<String>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct BatchI18nResult {
    pub total: usize,
    pub patched_count: usize,
    pub skipped_count: usize,
    pub failed_count: usize,
    pub restarted_decky: bool,
    pub items: Vec<PluginI18nItemOutcome>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct DeckyCulpritPlugin {
    pub dir_name: String,
    pub name: String,
    /// "journalctl" | "plugin_log" | "webhelper" | "loader_disabled"
    pub source: String,
    pub reason: String,
    pub sample_line: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct DeckyRecoveryReport {
    pub checked_at: String,
    pub icon_action: String,
    pub icon_hint: String,
    pub retained_plugin_count: usize,
    pub settings_present: bool,
    pub backend_listening: Option<bool>,
    pub loader_binary_valid: bool,
    /// "healthy" | "degraded" | "broken" | "not_installed"
    pub overall_status: String,
    pub headline: String,
    pub unit_exists: bool,
    pub unit_enabled: bool,
    pub unit_active: bool,
    pub unit_masked: bool,
    pub legacy_user_unit_exists: bool,
    pub cef_enabled: bool,
    pub loader_binary_exists: bool,
    pub loader_binary_root_owned: bool,
    pub installed_loader_version: Option<String>,
    /// "stable" | "prerelease" | "testing"
    pub loader_branch: Option<String>,
    pub mirrored_stable_version: Option<String>,
    pub mirrored_prerelease_version: Option<String>,
    pub loader_update_available: bool,
    pub steamos_channel: Option<String>,
    pub steam_beta_channel: Option<String>,
    pub atomic_keep_exists: bool,
    pub permissions_ok: bool,
    pub permission_issues: Vec<String>,
    pub port_8080_conflict: Option<String>,
    pub port_1337_conflict: Option<String>,
    pub crash_loop_detected: bool,
    pub safe_mode_active: bool,
    pub safe_mode_saved_count: usize,
    pub loader_disabled_plugins: Vec<String>,
    pub outdated_plugins_count: usize,
    pub outdated_plugin_ids: Vec<String>,
    pub culprit_plugins: Vec<DeckyCulpritPlugin>,
    pub checks: Vec<SteamCheckItem>,
    pub recommended_actions: Vec<String>,
    pub decky_loader_mirrors: Option<DeckyLoaderMirrors>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct DeckyRecoveryActionResult {
    pub ok: bool,
    pub backend_listening: Option<bool>,
    pub backup_path: Option<String>,
    pub action: String,
    pub channel: Option<String>,
    pub version: Option<String>,
    pub source_used: Option<String>,
    pub sha256_hex: Option<String>,
    pub service_active: bool,
    pub service_enabled: bool,
    pub atomic_keep_written: bool,
    pub cef_enabled: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct BatchPluginUpdateItem {
    pub plugin_id: String,
    pub plugin_name: String,
    pub plugin_dir: String,
    pub from_version: Option<String>,
    pub to_version: String,
    pub ok: bool,
    pub localized: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct BatchPluginUpdateResult {
    pub total: usize,
    pub updated_count: usize,
    pub failed_count: usize,
    pub localized_count: usize,
    pub restarted_decky: bool,
    pub items: Vec<BatchPluginUpdateItem>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct DeckySafeModeResult {
    pub safe_mode_active: bool,
    pub affected_dirs: Vec<String>,
    pub restarted_decky: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SafeModeManifest {
    pub schema_version: u32,
    pub created_at: String,
    pub disabled_dirs: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct DeckyBackupResult {
    pub output_path: String,
    pub filename: String,
    pub size_bytes: u64,
    pub plugin_count: usize,
}

#[derive(Debug, Clone, Default)]
pub struct ParsedPluginManifest {
    pub name: String,
    pub author: String,
    pub version: String,
    pub description: String,
    pub flags: Vec<String>,
    pub requires_root: bool,
}

#[derive(Debug, Clone, Default)]
pub struct StagedPluginInfo {
    pub dir_name: String,
    pub root_path: PathBuf,
    pub manifest: ParsedPluginManifest,
}

// ==================== Pure Cross-Platform Parsers & Validators ====================

/// Split a single `nmcli -t` terse line respecting `\:` and `\\` escapes.
fn split_nmcli_terse_fields(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut current = String::new();
    let mut escaped = false;

    for ch in line.chars() {
        if escaped {
            current.push(ch);
            escaped = false;
            continue;
        }
        if ch == '\\' {
            escaped = true;
            continue;
        }
        if ch == ':' {
            fields.push(std::mem::take(&mut current));
        } else {
            current.push(ch);
        }
    }
    if escaped {
        current.push('\\');
    }
    fields.push(current);
    fields
}

/// Parse `nmcli -t -f NAME,TYPE,DEVICE connection show --active` to find the active Wi-Fi connection.
pub fn parse_nmcli_active_wifi(output: &str) -> Option<(String, String)> {
    for line in output.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let fields = split_nmcli_terse_fields(trimmed);
        if fields.len() < 3 {
            continue;
        }
        let name = fields[0].trim();
        let conn_type = fields[1].trim().to_lowercase();
        let device = fields[2].trim();
        if (conn_type == "802-11-wireless" || conn_type == "wifi") && !name.is_empty() {
            return Some((name.to_string(), device.to_string()));
        }
    }
    None
}

/// Parse `nmcli -g ipv6.method,ipv4.dns,ipv4.ignore-auto-dns connection show <conn>`
/// (also tolerates `key:value` format from `nmcli -t -f ...`).
/// Returns `(ipv6_method, ipv4_dns_servers, ipv4_ignore_auto_dns)`.
pub fn parse_nmcli_wifi_details(output: &str) -> (String, Vec<String>, bool) {
    let parse_dns_list = |raw: &str| -> Vec<String> {
        let unescaped = raw.replace("\\,", ",").replace("\\;", ";");
        let mut out = Vec::new();
        for tok in unescaped.split(|c: char| c == ',' || c == ';' || c.is_whitespace()) {
            let t = tok.trim();
            if !t.is_empty() && t != "--" && !out.iter().any(|x| x == t) {
                out.push(t.to_string());
            }
        }
        out
    };
    let parse_bool = |raw: &str| -> bool {
        let lower = raw.trim().to_lowercase();
        matches!(lower.as_str(), "yes" | "true" | "1")
    };

    let has_keyed = output.lines().any(|l| {
        let t = l.trim();
        t.starts_with("ipv6.method:")
            || t.starts_with("ipv4.dns:")
            || t.starts_with("ipv4.ignore-auto-dns:")
    });

    if has_keyed {
        let mut ipv6 = String::new();
        let mut dns = Vec::new();
        let mut ignore_auto = false;
        for line in output.lines() {
            let t = line.trim();
            if let Some(v) = t.strip_prefix("ipv6.method:") {
                ipv6 = v.trim().to_lowercase();
            } else if let Some(v) = t.strip_prefix("ipv4.dns:") {
                dns = parse_dns_list(v);
            } else if let Some(v) = t.strip_prefix("ipv4.ignore-auto-dns:") {
                ignore_auto = parse_bool(v);
            }
        }
        return (ipv6, dns, ignore_auto);
    }

    let lines: Vec<&str> = output.lines().collect();
    let ipv6 = lines
        .first()
        .map(|s| s.trim().to_lowercase())
        .unwrap_or_default();
    let dns = lines
        .get(1)
        .map(|s| parse_dns_list(s))
        .unwrap_or_default();
    let ignore_auto = lines.get(2).map(|s| parse_bool(s)).unwrap_or(false);
    (ipv6, dns, ignore_auto)
}

/// Parse `/etc/resolv.conf` and detect stale proxy/TUN DNS stubs when no proxy is currently active.
/// Normal `systemd-resolved` stubs (`127.0.0.53`, `127.0.0.54`) are NEVER flagged as stale.
pub fn parse_resolv_conf_stale_proxy(content: &str, proxy_active: bool) -> (Vec<String>, bool) {
    let nameservers = parse_resolv_conf(content);
    let has_proxy_stub = nameservers.iter().any(|ns| {
        let ip = ns.trim();
        if ip == "127.0.0.53" || ip == "127.0.0.54" {
            return false;
        }
        ip == "127.0.0.1"
            || ip == "::1"
            || ip == "0.0.0.0"
            || ip.starts_with("198.18.")
            || ip.starts_with("198.19.")
    });
    let stale = !proxy_active && has_proxy_stub;
    (nameservers, stale)
}

/// Parse `ss -tulpnH` output to detect any non-Steam / non-PluginLoader process occupying port 8080.
pub fn parse_ss_port_8080_conflict(ss_output: &str) -> Option<String> {
    let ports = parse_ss_listening(ss_output);
    for p in ports {
        if p.port != 8080 || !p.proto.starts_with("tcp") {
            continue;
        }
        let proc_lower = p.process.trim().to_lowercase();
        if matches!(
            proc_lower.as_str(),
            "steam" | "steamwebhelper" | "pluginloader" | "plugin_loader"
        ) {
            continue;
        }
        if !p.process.trim().is_empty() {
            if let Some(pid) = p.pid {
                return Some(format!(
                    "{} (PID {}) 占用 {}:8080",
                    p.process.trim(),
                    pid,
                    p.local_addr
                ));
            }
            return Some(format!("{} 占用 {}:8080", p.process.trim(), p.local_addr));
        }
        return Some(format!(
            "未知系统进程占用 {}:8080（可能与 Steam CEF 冲突）",
            p.local_addr
        ));
    }
    None
}

/// Parse `passwd -S` output (2nd field: `P`/`PS` = password set, `NP`/`L`/`LK` = unset/locked).
pub fn parse_passwd_status(output: &str) -> Option<bool> {
    let line = output.lines().find(|l| !l.trim().is_empty())?;
    let status = line.split_whitespace().nth(1)?.trim();
    match status {
        "P" | "PS" => Some(true),
        "NP" | "L" | "LK" => Some(false),
        _ => None,
    }
}

/// Validate a NetworkManager Wi-Fi connection name before passing to `nmcli`.
pub fn validate_wifi_connection_name(raw: &str) -> CoreResult<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(CoreError::InvalidInput("Wi-Fi 连接名称不能为空".into()));
    }
    if trimmed.chars().count() > 128 {
        return Err(CoreError::InvalidInput(
            "Wi-Fi 连接名称长度超过 128 字符限制".into(),
        ));
    }
    if trimmed.chars().any(|c| c.is_control()) {
        return Err(CoreError::SecurityViolation(
            "Wi-Fi 连接名称包含非法控制字符".into(),
        ));
    }
    if trimmed.starts_with('-') {
        return Err(CoreError::SecurityViolation(
            "Wi-Fi 连接名称不能以 '-' 开头".into(),
        ));
    }
    Ok(trimmed.to_string())
}

/// Strictly validate a Decky plugin directory name (single safe folder name, no traversal or flags).
pub fn validate_plugin_dir_name(raw: &str) -> CoreResult<String> {
    if raw.is_empty() {
        return Err(CoreError::InvalidInput("插件目录名不能为空".into()));
    }
    if raw != raw.trim() {
        return Err(CoreError::SecurityViolation(
            "插件目录名不能包含首尾空白字符".into(),
        ));
    }
    if raw.len() > 96 {
        return Err(CoreError::InvalidInput(
            "插件目录名过长（上限 96 字符）".into(),
        ));
    }
    if raw.starts_with('-') || raw.starts_with('.') {
        return Err(CoreError::SecurityViolation(format!(
            "插件目录名不能以 '-' 或 '.' 开头：{}",
            raw
        )));
    }
    if raw.contains('/') || raw.contains('\\') || raw.contains("..") {
        return Err(CoreError::SecurityViolation(format!(
            "插件目录名包含非法路径字符：{}",
            raw
        )));
    }
    if !raw.chars().all(|c| {
        c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ' ')
    }) {
        return Err(CoreError::SecurityViolation(format!(
            "插件目录名仅允许 ASCII 字母、数字、空格与 - _ .：{}",
            raw
        )));
    }
    Ok(raw.to_string())
}

/// Parse a Decky plugin's `plugin.json` (and optional `package.json` for version fallback).
pub fn parse_plugin_manifest(
    dir_name: &str,
    plugin_json: &str,
    package_json: Option<&str>,
) -> CoreResult<ParsedPluginManifest> {
    validate_plugin_dir_name(dir_name)?;
    let val: serde_json::Value = serde_json::from_str(plugin_json).map_err(|e| {
        CoreError::InvalidInput(format!("plugin.json 解析失败（{}）：{}", dir_name, e))
    })?;

    let name = val
        .get("name")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            CoreError::InvalidInput(format!("plugin.json 缺少有效的 name 字段（{}）", dir_name))
        })?
        .to_string();

    let author = val
        .get("author")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .unwrap_or("")
        .to_string();

    let flags: Vec<String> = val
        .get("flags")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str().map(|s| s.trim().to_string()))
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();

    let requires_root = flags.iter().any(|f| f.eq_ignore_ascii_case("root"));

    let description = val
        .get("publish")
        .and_then(|p| p.get("description"))
        .and_then(|v| v.as_str())
        .or_else(|| val.get("description").and_then(|v| v.as_str()))
        .map(str::trim)
        .unwrap_or("")
        .to_string();

    let mut version = val
        .get("version")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .unwrap_or("")
        .to_string();

    if version.is_empty() {
        if let Some(pkg_raw) = package_json {
            if let Ok(pkg_val) = serde_json::from_str::<serde_json::Value>(pkg_raw) {
                if let Some(v) = pkg_val.get("version").and_then(|v| v.as_str()) {
                    version = v.trim().to_string();
                }
            }
        }
    }

    Ok(ParsedPluginManifest {
        name,
        author,
        version,
        description,
        flags,
        requires_root,
    })
}

/// Strictly validate plugin catalog / ZIP download URLs (HTTPS-443 + allowed GitCode / GitHub hosts).
pub fn validate_plugin_download_url(url: &str, source: &str) -> CoreResult<String> {
    let trimmed = url.trim();
    if trimmed.is_empty() || trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(CoreError::SecurityViolation(
            "插件下载地址为空或包含非法空白/控制字符".into(),
        ));
    }
    let Some(rest) = trimmed.strip_prefix("https://") else {
        return Err(CoreError::SecurityViolation(format!(
            "插件下载仅允许 HTTPS-443 链接，已拒绝：{}",
            trimmed
        )));
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') || authority.contains('\\') {
        return Err(CoreError::SecurityViolation(
            "插件下载地址主机无效或包含内嵌凭据".into(),
        ));
    }

    let host = if let Some((h, port)) = authority.split_once(':') {
        if port != "443" {
            return Err(CoreError::SecurityViolation(format!(
                "已拒绝非 443 端口 '{}' 的插件下载链接",
                port
            )));
        }
        h.to_lowercase()
    } else {
        authority.to_lowercase()
    };

    let allowed = match source.trim().to_lowercase().as_str() {
        "gitcode" => {
            host == "gitcode.com"
                || host == "api.gitcode.com"
                || host == "raw.gitcode.com"
                || host.ends_with(".gitcode.com")
                || host == "gitcode.net"
                || host.ends_with(".gitcode.net")
                || host.ends_with(".myhuaweicloud.com")
                || host.ends_with(".huaweicloud.com")
                || host.ends_with(".aliyuncs.com")
        }
        "github" => {
            host == "github.com"
                || host == "api.github.com"
                || host == "objects.githubusercontent.com"
                || host == "release-assets.githubusercontent.com"
                || host == "github-releases.githubusercontent.com"
                || host.ends_with(".githubusercontent.com")
        }
        other => {
            return Err(CoreError::InvalidInput(format!(
                "不支持的插件下载源：{}",
                other
            )))
        }
    };

    if !allowed {
        return Err(CoreError::SecurityViolation(format!(
            "域名 '{}' 不在 {} 源 HTTPS-443 白名单内",
            host, source
        )));
    }
    Ok(host)
}

#[cfg(any(target_os = "linux", test))]
fn is_gitcode_token_host(host: &str) -> bool {
    matches!(host, "gitcode.com" | "api.gitcode.com" | "raw.gitcode.com")
}

fn normalize_plugin_match_key(raw: &str) -> String {
    raw.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

fn apply_installed_status_to_catalog(
    items: &mut [CatalogPluginItem],
    installed: &[InstalledDeckyPlugin],
) {
    for item in items.iter_mut() {
        let dir_key = normalize_plugin_match_key(&item.plugin_dir);
        let name_key = normalize_plugin_match_key(&item.name);
        let id_key = normalize_plugin_match_key(&item.id);

        let matched = installed.iter().find(|inst| {
            inst.dir_name.eq_ignore_ascii_case(&item.plugin_dir)
                || inst.name.eq_ignore_ascii_case(&item.name)
                || {
                    let inst_dir_key = normalize_plugin_match_key(&inst.dir_name);
                    let inst_name_key = normalize_plugin_match_key(&inst.name);
                    (!dir_key.is_empty() && (inst_dir_key == dir_key || inst_name_key == dir_key))
                        || (!name_key.is_empty()
                            && (inst_dir_key == name_key || inst_name_key == name_key))
                        || (!id_key.is_empty() && inst_dir_key == id_key)
                }
        });

        if let Some(inst) = matched {
            item.installed = true;
            let inst_ver = inst.version.trim().to_string();
            item.installed_version = if inst_ver.is_empty() {
                None
            } else {
                Some(inst_ver.clone())
            };
            item.update_available = !item.version.trim().is_empty()
                && !inst_ver.is_empty()
                && is_newer_version(&inst_ver, item.version.trim());
        } else {
            item.installed = false;
            item.installed_version = None;
            item.update_available = false;
        }
    }
}

fn is_safe_release_tag(raw: &str) -> bool {
    !raw.is_empty()
        && raw.len() <= 64
        && raw
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

fn is_safe_asset_filename(raw: &str) -> bool {
    !raw.is_empty()
        && !raw.contains('/')
        && !raw.contains('\\')
        && !raw.contains("..")
        && !raw.chars().any(|c| c.is_control() || c.is_whitespace())
}

fn parse_decky_loader_release_info(
    val: &serde_json::Value,
    default_asset_name: &str,
    gitcode_repo: &str,
    tag: &str,
) -> Option<DeckyLoaderReleaseInfo> {
    if !val.is_object() {
        return None;
    }
    let version = val
        .get("version")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let sha256 = val
        .get("sha256")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_lowercase();
    if version.is_empty() && sha256.is_empty() {
        return None;
    }
    let asset_name = val
        .get("asset_name")
        .or_else(|| val.get("file_name"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(default_asset_name)
        .to_string();
    let safe_asset = is_safe_asset_filename(&asset_name);

    let download_url_gitcode = val
        .get("download_url_gitcode")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .unwrap_or_else(|| {
            if safe_asset {
                format!(
                    "https://gitcode.com/{}/releases/download/{}/{}",
                    gitcode_repo, tag, asset_name
                )
            } else {
                String::new()
            }
        });
    let download_url_github = val
        .get("download_url_github")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .unwrap_or_else(|| {
            if safe_asset {
                format!(
                    "https://github.com/{}/releases/download/{}/{}",
                    GITHUB_OWNER_REPO, tag, asset_name
                )
            } else {
                String::new()
            }
        });

    Some(DeckyLoaderReleaseInfo {
        version,
        published_at: val
            .get("published_at")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string(),
        asset_name,
        sha256,
        size_bytes: val.get("size_bytes").and_then(|v| v.as_u64()).unwrap_or(0),
        source_url: val
            .get("source_url")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string(),
        steam_beta_note: val
            .get("steam_beta_note")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string(),
        download_url_gitcode,
        download_url_github,
    })
}

/// Parse remote `plugins-catalog.json` (v1 & v2 backward-compatible), synthesizing
/// GitCode/GitHub URLs (respecting per-item `shard_tag`), extracting `i18n_packs` and
/// `decky_loader` mirror metadata, and cross-referencing locally installed Decky plugins.
pub fn parse_plugins_catalog_v2_json(
    json_str: &str,
    gitcode_repo_raw: &str,
    installed: &[InstalledDeckyPlugin],
) -> CoreResult<DeckyCatalogResponse> {
    let root: serde_json::Value = serde_json::from_str(json_str)
        .map_err(|e| CoreError::InvalidInput(format!("插件目录 JSON 解析失败：{}", e)))?;

    let plugins_arr = root
        .get("plugins")
        .and_then(|v| v.as_array())
        .ok_or_else(|| CoreError::InvalidInput("插件目录 JSON 缺少 plugins 数组".into()))?;

    let schema_version = root
        .get("schema_version")
        .and_then(|v| v.as_u64())
        .unwrap_or(1) as u32;

    let generated_at = root
        .get("generated_at")
        .or_else(|| root.get("updated_at"))
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let tag = root
        .get("tag")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| is_safe_release_tag(s))
        .unwrap_or(PLUGINS_CATALOG_TAG);

    let gitcode_repo = sanitize_owner_repo(gitcode_repo_raw, DEFAULT_GITCODE_OWNER_REPO);

    let mut items = Vec::with_capacity(plugins_arr.len());
    for entry in plugins_arr {
        let id = entry
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let name = entry
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if id.is_empty() || name.is_empty() {
            continue;
        }

        let plugin_dir = entry
            .get("plugin_dir")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&name)
            .to_string();
        let zh_name = entry
            .get("zh_name")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&name)
            .to_string();
        let aliases: Vec<String> = entry
            .get("aliases")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|x| x.as_str().map(|s| s.trim().to_string()))
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        let downloads = entry
            .get("downloads")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let shard_tag = entry
            .get("shard_tag")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| is_safe_release_tag(s))
            .unwrap_or(tag)
            .to_string();
        let i18n_status = entry
            .get("i18n_status")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_ascii_lowercase())
            .unwrap_or_default();
        let i18n_entry_count = entry
            .get("i18n_entry_count")
            .and_then(|v| v.as_u64())
            .unwrap_or(0) as usize;
        let is_first_party = entry
            .get("is_first_party")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);

        let raw_category = entry
            .get("category")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("utility");
        let category = if raw_category.eq_ignore_ascii_case("framegen") {
            "gameplay".to_string()
        } else {
            raw_category.to_string()
        };
        let summary = entry
            .get("summary")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let description = entry
            .get("description")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&summary)
            .to_string();
        let author = entry
            .get("author")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let license = entry
            .get("license")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let upstream_url = entry
            .get("upstream_url")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let version = entry
            .get("version")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .trim_start_matches(['v', 'V'])
            .to_string();
        let zip_name = entry
            .get("zip_name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let sha256 = entry
            .get("sha256")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_lowercase();
        let size_bytes = entry
            .get("size_bytes")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let requires_root = entry
            .get("requires_root")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let cn_network_tier = match entry
            .get("cn_network_tier")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_ascii_lowercase())
            .as_deref()
        {
            Some("direct") => "direct".to_string(),
            Some("partial") => "partial".to_string(),
            Some("overseas") => "overseas".to_string(),
            _ => "direct".to_string(),
        };
        let cn_network_note = entry
            .get("cn_network_note")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();

        let safe_zip_for_url = is_safe_asset_filename(&zip_name);

        let download_url_gitcode = entry
            .get("download_url_gitcode")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .unwrap_or_else(|| {
                if safe_zip_for_url {
                    format!(
                        "https://gitcode.com/{}/releases/download/{}/{}",
                        gitcode_repo, shard_tag, zip_name
                    )
                } else {
                    String::new()
                }
            });

        let download_url_github = entry
            .get("download_url_github")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .unwrap_or_else(|| {
                if safe_zip_for_url {
                    format!(
                        "https://github.com/{}/releases/download/{}/{}",
                        GITHUB_OWNER_REPO, shard_tag, zip_name
                    )
                } else {
                    String::new()
                }
            });

        items.push(CatalogPluginItem {
            id,
            plugin_dir,
            name,
            zh_name,
            aliases,
            downloads,
            shard_tag,
            i18n_status,
            i18n_entry_count,
            is_first_party,
            category,
            summary,
            description,
            author,
            license,
            upstream_url,
            version,
            zip_name,
            sha256,
            size_bytes,
            requires_root,
            cn_network_tier,
            cn_network_note,
            download_url_gitcode,
            download_url_github,
            installed: false,
            installed_version: None,
            update_available: false,
        });
    }

    // Parse optional i18n_packs metadata (also accepts flat i18n_packs_sha256 fallback)
    let i18n_packs = if let Some(ip) = root.get("i18n_packs").filter(|v| v.is_object()) {
        let file_name = ip
            .get("file_name")
            .or_else(|| ip.get("asset_name"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("i18n-packs.json")
            .to_string();
        let sha256 = ip
            .get("sha256")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_lowercase();
        let safe_name = is_safe_asset_filename(&file_name);
        let download_url_gitcode = ip
            .get("download_url_gitcode")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .unwrap_or_else(|| {
                if safe_name {
                    format!(
                        "https://gitcode.com/{}/releases/download/{}/{}",
                        gitcode_repo, tag, file_name
                    )
                } else {
                    String::new()
                }
            });
        let download_url_github = ip
            .get("download_url_github")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .unwrap_or_else(|| {
                if safe_name {
                    format!(
                        "https://github.com/{}/releases/download/{}/{}",
                        GITHUB_OWNER_REPO, tag, file_name
                    )
                } else {
                    String::new()
                }
            });
        Some(I18nPacksMeta {
            file_name,
            sha256,
            size_bytes: ip.get("size_bytes").and_then(|v| v.as_u64()).unwrap_or(0),
            pack_count: ip.get("pack_count").and_then(|v| v.as_u64()).unwrap_or(0) as usize,
            download_url_gitcode,
            download_url_github,
        })
    } else if let Some(flat_sha) = root
        .get("i18n_packs_sha256")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(I18nPacksMeta {
            file_name: "i18n-packs.json".into(),
            sha256: flat_sha.to_lowercase(),
            size_bytes: 0,
            pack_count: 0,
            download_url_gitcode: format!(
                "https://gitcode.com/{}/releases/download/{}/i18n-packs.json",
                gitcode_repo, tag
            ),
            download_url_github: format!(
                "https://github.com/{}/releases/download/{}/i18n-packs.json",
                GITHUB_OWNER_REPO, tag
            ),
        })
    } else {
        None
    };

    // Parse optional decky_loader Stable & Pre-Release mirror metadata
    let decky_loader = root
        .get("decky_loader")
        .filter(|v| v.is_object())
        .and_then(|dl| {
            let stable = dl.get("stable").and_then(|v| {
                parse_decky_loader_release_info(v, "PluginLoader-stable", &gitcode_repo, tag)
            });
            let prerelease = dl.get("prerelease").and_then(|v| {
                parse_decky_loader_release_info(v, "PluginLoader-prerelease", &gitcode_repo, tag)
            });
            if stable.is_none() && prerelease.is_none() {
                return None;
            }
            Some(DeckyLoaderMirrors {
                license: dl
                    .get("license")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("GPL-2.0")
                    .to_string(),
                upstream_url: dl
                    .get("upstream_url")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("https://github.com/SteamDeckHomebrew/decky-loader")
                    .to_string(),
                stable,
                prerelease,
            })
        });

    apply_installed_status_to_catalog(&mut items, installed);
    Ok(DeckyCatalogResponse {
        schema_version,
        generated_at,
        tag: tag.to_string(),
        plugins: items,
        i18n_packs,
        decky_loader,
    })
}

/// Backward-compatible wrapper returning `(generated_at, plugins)`.
pub fn parse_plugins_catalog_json(
    json_str: &str,
    gitcode_repo_raw: &str,
    installed: &[InstalledDeckyPlugin],
) -> CoreResult<(Option<String>, Vec<CatalogPluginItem>)> {
    let resp = parse_plugins_catalog_v2_json(json_str, gitcode_repo_raw, installed)?;
    Ok((resp.generated_at, resp.plugins))
}

/// Curated 2025–2026 popular Steam Deck Game Mode plugins (built-in fallback when remote mirror is offline).
pub fn builtin_fallback_catalog(installed: &[InstalledDeckyPlugin]) -> Vec<CatalogPluginItem> {
    // Tuple fields:
    // (id, plugin_dir, name, zh_name, category, summary, author, license, upstream_url, requires_root, cn_network_tier, cn_network_note)
    let specs: &[(
        &str,
        &str,
        &str,
        &str,
        &str,
        &str,
        &str,
        &str,
        &str,
        bool,
        &str,
        &str,
    )] = &[
        // ===== gameplay (玩法与补帧) =====
        (
            "decky-lsfg-vk",
            "Decky LSFG-VK",
            "Decky LSFG-VK",
            "小黄鸭补帧面板 (LSFG-VK v2.0)",
            "gameplay",
            "Lossless Scaling (lsfg-vk v2.0) 游戏模式 2X/3X 插帧控制面板，支持内置离线底层部署（需配合 Steam 正版 Lossless Scaling）",
            "xXJSONDeruloXx",
            "BSD-3-Clause (含未修改 lsfg-vk 2.0.0 CC BY-NC-ND 4.0)",
            "https://github.com/xXJSONDeruloXx/decky-lsfg-vk",
            false,
            "direct",
            "内置 lsfg-vk v2.0 离线部署包，正版用户国内直连满血可用",
        ),
        (
            "cheatdeck",
            "CheatDeck",
            "CheatDeck",
            "CheatDeck 风灵月影修改器",
            "gameplay",
            "在游戏模式一键挂载并启动风灵月影等单机修改器，免切桌面折腾 Proton 路径",
            "SheffeyG",
            "GPL-3.0",
            "https://github.com/SheffeyG/CheatDeck",
            false,
            "direct",
            "纯本地加载修改器程序，国内直连完全离线可用",
        ),
        (
            "reroll",
            "Reroll",
            "Reroll",
            "Reroll 离线内存修改器",
            "gameplay",
            "游戏侧边栏原生内存搜索与数值锁定工具，掌机端轻量化 Cheat Engine",
            "kayon",
            "GPL-3.0",
            "https://github.com/kayon/decky-reroll",
            true,
            "direct",
            "纯本地扫描与修改游戏内存数值，无需联网",
        ),
        (
            "decky-guide",
            "Decky Guide",
            "Decky Guide",
            "Decky Guide 游民中文攻略",
            "gameplay",
            "在游戏侧边栏按当前游戏直查游民星空等中文图文攻略，卡关随时翻阅",
            "Logic-mle",
            "MIT",
            "https://github.com/Logic-mle/decky-guide",
            false,
            "direct",
            "直连国内中文攻略站，国内家庭 Wi-Fi 流畅打开",
        ),
        (
            "decky-llm-translator",
            "Decky-LLM-Translator",
            "Decky-LLM-Translator",
            "大模型游戏截屏翻译",
            "gameplay",
            "一键截取游戏画面并通过大模型 OCR 翻译生肉对话与界面",
            "Raindropx",
            "GPL-3.0",
            "https://github.com/Raindropx/Decky-LLM-Translator",
            false,
            "direct",
            "配置 DeepSeek / 通义千问等国内 API 即可直连实时翻译",
        ),
        (
            "playtime",
            "PlayTime",
            "PlayTime",
            "PlayTime 全游戏时长统计",
            "gameplay",
            "完整记录 Steam、非 Steam 及模拟器游戏游玩时长与日/周统计报表",
            "0u73r-h34v3n",
            "BSD-3-Clause",
            "https://github.com/0u73r-h34v3n/SDH-PlayTime",
            false,
            "direct",
            "纯本地 SQLite 记录游戏时长统计，完全离线可用",
        ),
        (
            "game-sync",
            "Game Sync",
            "Game Sync",
            "Game Sync 云存档同步",
            "gameplay",
            "为非 Steam 与模拟器游戏提供跨设备云存档自动同步",
            "AkazaRenn",
            "BSD-3-Clause",
            "https://github.com/AkazaRenn/SDH-GameSync",
            false,
            "direct",
            "配坚果云或自建 WebDAV 即可国内直连同步存档",
        ),
        (
            "decky-ludusavi",
            "Decky Ludusavi",
            "Decky Ludusavi",
            "Ludusavi 多版本存档备份",
            "gameplay",
            "一键对游戏存档执行多版本本地快照备份与回滚，防坏档误删",
            "GedasFX",
            "BSD-3-Clause",
            "https://github.com/GedasFX/decky-ludusavi",
            false,
            "direct",
            "纯本地多版本存档备份与还原，无需外网",
        ),
        (
            "pause-games",
            "Pause Games",
            "Pause Games",
            "Pause Games 游戏暂停",
            "gameplay",
            "一键冻结/恢复运行中的游戏进程，切后台省电防掉帧",
            "wynn1212",
            "GPL-3.0",
            "https://github.com/wynn1212/SDH-PauseGames",
            true,
            "direct",
            "纯本地信号冻结/恢复进程，无需任何网络",
        ),
        (
            "decky-clipper",
            "Decky-Clipper",
            "Decky-Clipper",
            "Decky-Clipper 全屏录屏",
            "gameplay",
            "基于 Gamescope PipeWire 的现代录屏插件，支持录制 Steam UI 与非游戏画面",
            "Managor",
            "GPL-2.0",
            "https://github.com/Managor/Decky-Clipper",
            false,
            "direct",
            "纯本地硬件录屏与回放保存，完全离线可用",
        ),
        (
            "protondb-badges",
            "ProtonDB Badges",
            "ProtonDB Badges",
            "ProtonDB 兼容性徽章",
            "gameplay",
            "在游戏详情页直接显示白金/黄金兼容评级与社区调优建议",
            "bschelst",
            "GPL-3.0",
            "https://github.com/bschelst/protondb-decky",
            false,
            "overseas",
            "需访问 ProtonDB 海外接口，国内直连加载较慢或需代理",
        ),
        (
            "hltb-for-deck",
            "HLTB for Deck",
            "HLTB for Deck",
            "HLTB 通关时长",
            "gameplay",
            "直接在游戏详情页显示主线/全收集平均通关时长",
            "morwy",
            "MIT",
            "https://github.com/morwy/hltb-for-deck",
            false,
            "overseas",
            "查询 HowLongToBeat 海外接口，国内直连可能超时",
        ),
        // ===== appearance (美化与音乐) =====
        (
            "tabmaster",
            "TabMaster",
            "TabMaster",
            "TabMaster 游戏库标签",
            "appearance",
            "自由新建、排序、隐藏游戏库标签页，按规则自动归类非 Steam 与模拟器游戏",
            "Tormak9970",
            "GPL-3.0",
            "https://github.com/Tormak9970/TabMaster",
            false,
            "direct",
            "纯本地管理游戏库自定义标签页，完全离线可用",
        ),
        (
            "deck-shelves",
            "Deck Shelves",
            "Deck Shelves",
            "Deck Shelves 首页货架",
            "appearance",
            "在主屏幕直接注入自定义收藏、标签与筛选游戏货架，大幅提升找游戏效率",
            "santojon",
            "BSD-3-Clause",
            "https://github.com/santojon/Deck-Shelves",
            false,
            "direct",
            "纯本地自定义主页游戏货架布局，完全离线可用",
        ),
        (
            "decky-music",
            "Decky Music",
            "Decky Music",
            "Decky Music QQ/网易云音乐",
            "appearance",
            "游戏模式原生大屏听 QQ 音乐与网易云音乐，支持扫码登录与边玩边听",
            "jinzhongjia",
            "MIT",
            "https://github.com/jinzhongjia/decky-music",
            false,
            "direct",
            "直连 QQ 音乐与网易云音乐国内服务，国内 Wi-Fi 满血流畅",
        ),
        (
            "themedeck",
            "ThemeDeck",
            "ThemeDeck",
            "ThemeDeck 本地游戏主题曲",
            "appearance",
            "离线优先的游戏背景音乐插件，直接绑定本地 MP3/FLAC/OGG 作游戏详情页 BGM",
            "BrenticusMaximus",
            "BSD-3-Clause",
            "https://github.com/BrenticusMaximus/ThemeDeck",
            false,
            "direct",
            "纯本地播放自备音乐文件，100% 国内离线可用",
        ),
        (
            "decky-font-picker",
            "DeckyFontPicker",
            "DeckyFontPicker",
            "DeckyFontPicker 中文字体",
            "appearance",
            "一键替换 SteamOS 游戏模式默认界面字体，提升中文渲染清晰度与美感",
            "redsoap-blip",
            "MIT",
            "https://github.com/redsoap-blip/DeckyFontPicker",
            false,
            "direct",
            "纯本地字体切换与还原，完全离线可用",
        ),
        (
            "css-loader",
            "CSS Loader",
            "CSS Loader",
            "CSS Loader 界面主题",
            "appearance",
            "动态加载社区 CSS 主题，全面自定义游戏模式界面布局、圆角与状态栏样式",
            "DeckThemes",
            "GPL-3.0",
            "https://github.com/DeckThemes/SDH-CssLoader",
            false,
            "partial",
            "已安装主题本地离线生效；在线浏览下载新主题商店可能需外网",
        ),
        (
            "audio-loader",
            "Audio Loader",
            "Audio Loader",
            "Audio Loader 界面音效",
            "appearance",
            "替换 SteamOS 菜单按键音效并添加主界面背景音乐（Switch/PS5 等音色包）",
            "DeckThemes",
            "MIT",
            "https://github.com/DeckThemes/SDH-AudioLoader",
            false,
            "partial",
            "本地音效包离线可用；在线浏览下载社区音效商店可能需外网",
        ),
        (
            "animation-changer",
            "Animation Changer",
            "Animation Changer",
            "开机动画切换",
            "appearance",
            "一键更换或随机轮播 Steam Deck 开机动画与休眠唤醒动画",
            "TheLogicMaster",
            "BSD-3-Clause",
            "https://github.com/TheLogicMaster/SDH-AnimationChanger",
            false,
            "partial",
            "本地视频动画离线可用；在线拉取社区动画仓库可能需外网",
        ),
        (
            "steamgriddb",
            "SteamGridDB",
            "SteamGridDB",
            "SteamGridDB 封面美化",
            "appearance",
            "一键更换 Steam 与非 Steam 游戏封面、背景横幅、Logo 与图标",
            "SteamGridDB",
            "GPL-3.0-or-later",
            "https://github.com/SteamGridDB/decky-steamgriddb",
            false,
            "overseas",
            "封面图床与搜索接口位于海外，国内直连加载较慢或需代理",
        ),
        // ===== performance (性能与存储) =====
        (
            "powertools",
            "PowerTools",
            "PowerTools",
            "PowerTools 性能调校",
            "performance",
            "深度调节 CPU 核心开关、SMT 超线程、频率上限与电池充电限制",
            "NGnius",
            "GPL-3.0-or-later",
            "https://gitlab.com/NGnius/PowerTools",
            true,
            "direct",
            "纯本地硬件与电源调校，完全离线可用",
        ),
        (
            "simple-decky-tdp",
            "SimpleDeckyTDP",
            "SimpleDeckyTDP",
            "SimpleDeckyTDP 分游戏功耗",
            "performance",
            "支持 Steam Deck 及多款掌机的分游戏 TDP 功耗墙、睿频与 GPU 频率调控",
            "aarron-lee",
            "BSD-3-Clause",
            "https://github.com/aarron-lee/SimpleDeckyTDP",
            true,
            "direct",
            "纯本地功耗与频率控制，完全离线可用",
        ),
        (
            "mangopeel",
            "MangoPeel",
            "MangoPeel",
            "MangoPeel 监控浮层美化",
            "performance",
            "在游戏模式可视化自定义 MangoHud 帧率、温度与功耗监控浮层样式",
            "Gawah",
            "BSD-3-Clause",
            "https://github.com/Gawah/MangoPeel",
            false,
            "direct",
            "纯本地生成与切换 MangoHud 配置文件，离线可用",
        ),
        (
            "muradeck",
            "MuraDeck",
            "MuraDeck",
            "MuraDeck OLED 抹布屏校准",
            "performance",
            "专为 Steam Deck OLED 提供自适应 Mura、Gamma 与低亮度色彩抖动校正",
            "Moonveil-Kanata",
            "GPL-3.0",
            "https://github.com/Moonveil-Kanata/MuraDeck",
            false,
            "direct",
            "纯本地 OLED 屏幕色彩校准，完全离线可用",
        ),
        (
            "storage-cleaner",
            "Storage Cleaner",
            "Storage Cleaner",
            "Storage Cleaner 着色器清理",
            "performance",
            "在游戏模式直观查看并清理各游戏的着色器缓存与兼容前缀，释放 SSD 空间",
            "mcarlucci",
            "GPL-3.0",
            "https://github.com/mcarlucci/decky-storage-cleaner",
            false,
            "direct",
            "纯本地磁盘与缓存扫描清理，无需网络",
        ),
        (
            "wine-cellar",
            "Wine Cellar",
            "Wine Cellar",
            "Wine Cellar 红酒杯 · 兼容层管理",
            "performance",
            "在游戏模式一键管理与切换 GE-Proton 等自定义兼容层（桌面端同名「红酒杯」Protontricks 可在 Discover 商店安装）",
            "FlashyReese",
            "MIT",
            "https://github.com/FlashyReese/decky-wine-cellar",
            false,
            "partial",
            "安装包已镜像 GitCode 国内直连；管理已装兼容层离线可用，在线拉取新版 GE-Proton 需连 GitHub/Codeberg；调整前缀 DLL 的同名「红酒杯」Protontricks 为 Discover 桌面应用",
        ),
        (
            "games-prefix-manager",
            "Games Prefix Manager",
            "Games Prefix Manager",
            "Proton 兼容前缀管理",
            "performance",
            "在游戏模式可视化管理、备份与清理各游戏 Proton compatdata 虚拟 C 盘前缀",
            "Saad-Alareqi",
            "GPL-3.0",
            "https://github.com/Saad-Alareqi/GamesPrefixManager",
            false,
            "direct",
            "纯本地 Proton 前缀管理与清理，无需外网",
        ),
        (
            "fantastic",
            "Fantastic",
            "Fantastic",
            "Fantastic 自定义风扇曲线",
            "performance",
            "自定义 Steam Deck 温度-风扇转速曲线，按需实现更静音或更强力散热",
            "NGnius",
            "GPL-3.0",
            "https://github.com/NGnius/Fantastic",
            true,
            "direct",
            "纯本地硬件风扇温控调节，完全离线可用",
        ),
        (
            "battery-tracker",
            "Battery Tracker",
            "Battery Tracker",
            "Battery Tracker 电池续航监测",
            "performance",
            "实时追踪耗电曲线、充电循环与电池健康度，直观评估游戏续航表现",
            "safijari",
            "BSD-3-Clause",
            "https://github.com/safijari/steam-deck-battery-tracker",
            false,
            "direct",
            "纯本地读取电池状态并绘制图表，完全离线可用",
        ),
        (
            "microsdeck",
            "MicroSDeck",
            "MicroSDeck",
            "MicroSDeck 多 TF 卡管理",
            "performance",
            "为多张 microSD 存储卡命名打标，在游戏封面直接提示该游戏位于哪张 TF 卡",
            "CEbbinghaus",
            "GPL-2.0",
            "https://github.com/CEbbinghaus/MicroSDeck",
            false,
            "direct",
            "纯本地多存储卡索引与徽章提示，完全离线可用",
        ),
        // ===== utility (传文件与实用) =====
        (
            "lindeck-companion",
            "LinDeckCompanion",
            "LinDeck 助手",
            "LinDeck 助手 · Wi-Fi快切 & 模组开关",
            "utility",
            "LinDeck 官方原生中文伴侣插件：按 ... 键秒切 Wi-Fi 热点，并同步一键开关桌面端已安装的游戏模组",
            "LinDeck",
            "MIT",
            "https://github.com/Hukerr/lindeck",
            true,
            "direct",
            "LinDeck 官方原生中文插件，纯本地运行无需外网",
        ),
        (
            "decky-localsend",
            "Decky Localsend",
            "Decky Localsend",
            "LocalSend 局域网免线快传",
            "utility",
            "与手机、Windows、Mac 同局域网零配置高速互传游戏文件、存档与截图",
            "MoYoez",
            "BSD-3-Clause",
            "https://github.com/MoYoez/decky-localsend",
            false,
            "direct",
            "纯局域网 LocalSend 协议传输，国内直连无需外网",
        ),
        (
            "kde-connect",
            "KDE Connect",
            "KDE Connect",
            "KDE Connect 手机互联",
            "utility",
            "在游戏模式配对安卓/iOS 手机，接收通知、同步剪贴板并互传文件",
            "safijari",
            "BSD-3-Clause",
            "https://github.com/safijari/Decky-KDE-Connect",
            false,
            "direct",
            "纯局域网手机与掌机互联，国内直连可用",
        ),
        (
            "controller-tools",
            "Controller Tools",
            "Controller Tools",
            "Controller Tools 外接手柄工具",
            "utility",
            "查看 PS5 DualSense / Switch / Xbox 外接手柄精确电量并自定义灯条颜色与亮度",
            "jfernandez",
            "GPL-3.0",
            "https://github.com/jfernandez/ControllerTools",
            false,
            "direct",
            "纯本地读取外接蓝牙/USB 手柄状态，完全离线可用",
        ),
        (
            "volume-boost",
            "Volume Boost",
            "Volume Boost",
            "Volume Boost 音量突破增强",
            "utility",
            "突破 SteamOS 100% 音量上限，放大扬声器与耳机输出音量",
            "saumya-banthia",
            "BSD-3-Clause",
            "https://github.com/saumya-banthia/volume-boost",
            false,
            "direct",
            "纯本地 PipeWire 音量增益调节，完全离线可用",
        ),
        (
            "junk-store",
            "Junk-Store",
            "Junk-Store",
            "Junk-Store 第三方商店启动器",
            "gameplay",
            "在游戏模式直接登录、安装并启动 Epic Games 等第三方平台游戏，免切桌面折腾 Heroic",
            "ebenbruyns",
            "BSD-3-Clause",
            "https://github.com/ebenbruyns/junkstore",
            false,
            "overseas",
            "插件包已镜像 GitCode 直连安装；登录下载 Epic 游戏需联网访问对应商店接口",
        ),
        (
            "emudecky",
            "EmuDecky",
            "EmuDecky",
            "EmuDecky 模拟器快捷键面板",
            "gameplay",
            "在侧边栏随时查看各模拟器手柄组合快捷键并快速开关 EmuDeck 常用设置",
            "EmuDeck",
            "GPL-3.0",
            "https://github.com/EmuDeck/EmuDecky",
            false,
            "direct",
            "纯本地读取 EmuDeck 配置与模拟器按键说明，离线可用",
        ),
        (
            "decky-cloud-save",
            "Decky Cloud Save",
            "Decky Cloud Save",
            "Decky Cloud Save 多云盘存档同步",
            "gameplay",
            "基于 rclone 为任意游戏提供自动双向云存档同步，支持坚果云 WebDAV 国内直连",
            "GedasFX",
            "BSD-3-Clause",
            "https://github.com/GedasFX/decky-cloud-save",
            false,
            "partial",
            "插件包 GitCode 直连安装；配坚果云/自建 WebDAV 可国内直连同步，配海外网盘需外网",
        ),
        (
            "deck-settings",
            "Deck Settings",
            "Deck Settings",
            "Deck Settings 社区最佳画质",
            "gameplay",
            "按游戏一键查看全球 Steam Deck 玩家实测的推荐画质、帧率与 TDP 功耗设置",
            "DeckSettings",
            "BSD-3-Clause",
            "https://github.com/DeckSettings/decky-game-settings",
            false,
            "overseas",
            "插件包 GitCode 直连安装；在线拉取社区画质报告需访问海外接口",
        ),
        (
            "free-loader",
            "Free Loader",
            "Free Loader",
            "Free Loader 喜加一限免提醒",
            "gameplay",
            "自动汇总 Steam、Epic、GOG 等平台当前限免喜加一游戏并提醒领取",
            "jwhitlow45",
            "BSD-3-Clause",
            "https://github.com/jwhitlow45/free-loader",
            false,
            "overseas",
            "插件包 GitCode 直连安装；查询实时限免信息需访问海外接口",
        ),
        (
            "isthereanydeal",
            "IsThereAnyDeal for Deck",
            "IsThereAnyDeal for Deck",
            "IsThereAnyDeal 史低比价",
            "gameplay",
            "在 Steam 商店页面直接显示游戏历史最低价（史低）与全平台当前最低价",
            "JtdeGraaf",
            "GPL-3.0",
            "https://github.com/JtdeGraaf/IsThereAnyDeal-DeckyPlugin",
            false,
            "overseas",
            "插件包 GitCode 直连安装；查询实时史低价格需访问海外接口",
        ),
        (
            "volume-mixer",
            "Volume Mixer",
            "Volume Mixer",
            "Volume Mixer 音量合成器",
            "utility",
            "像 Windows 音量合成器一样在侧边栏分别调节游戏、语音与后台音乐音量",
            "isiah-lloyd",
            "MIT",
            "https://github.com/isiah-lloyd/VolumeMixer-decky",
            false,
            "direct",
            "纯本地 PipeWire 音轨独立调音，离线可用",
        ),
        (
            "deckmtp",
            "DeckMTP",
            "DeckMTP",
            "DeckMTP USB 传文件",
            "utility",
            "插上 USB 线即变身手机/U 盘模式向 Windows/Mac 电脑直接拷文件，免折腾局域网",
            "dafta",
            "BSD-3-Clause",
            "https://github.com/dafta/DeckMTP",
            false,
            "direct",
            "纯本地 USB 有线传输文件，完全离线可用",
        ),
        (
            "friendeck",
            "Friendeck",
            "Friendeck",
            "Friendeck 局域网免线互传",
            "utility",
            "国人开源局域网扫码互传文件、剪贴板与安装包，手机电脑浏览器即连即传",
            "panyiwei-home",
            "GPL-3.0",
            "https://github.com/panyiwei-home/Friendeck",
            false,
            "direct",
            "纯局域网高速免线互传，国内直连无需外网",
        ),
        (
            "moondeck",
            "MoonDeck",
            "MoonDeck",
            "MoonDeck 电脑串流 3A",
            "utility",
            "无缝联动 Moonlight / Sunshine 局域网高画质串流高配电脑 3A 大作",
            "MoonDeckTeam",
            "GPL-3.0",
            "https://github.com/MoonDeckTeam/moondeck",
            false,
            "direct",
            "纯局域网电脑串流控制，国内直连满血可用",
        ),
        (
            "wifi-locker",
            "WiFi Locker",
            "WiFi Locker",
            "WiFi Locker 锁频防卡顿",
            "utility",
            "锁定当前 Wi-Fi 接入点，防止后台周期性扫描导致串流与联机高延迟抖动",
            "felipejfc",
            "BSD-3-Clause",
            "https://github.com/felipejfc/decky-wifi-locker",
            false,
            "direct",
            "纯本地网卡与 NetworkManager 锁频控制，离线可用",
        ),
        (
            "bluetooth",
            "Bluetooth",
            "Bluetooth",
            "Bluetooth 蓝牙快切",
            "utility",
            "按 ... 键极速连接、断开和切换蓝牙耳机与无线手柄",
            "Outpox",
            "BSD-3-Clause",
            "https://github.com/Outpox/Bluetooth",
            false,
            "direct",
            "纯本地蓝牙设备快速管理，完全离线可用",
        ),
        (
            "magicpods",
            "MagicPods",
            "MagicPods",
            "MagicPods AirPods 面板",
            "utility",
            "在游戏侧边栏查看 AirPods 等蓝牙耳机精确电量并切换降噪/通透模式",
            "steam3d",
            "GPL-3.0",
            "https://github.com/steam3d/MagicPodsDecky",
            false,
            "direct",
            "纯本地蓝牙协议通信，完全离线可用",
        ),
        (
            "magicblack",
            "MagicBlack",
            "MagicBlack",
            "MagicBlack OLED 息屏",
            "utility",
            "一键纯黑屏幕遮罩挂机下载游戏，保护 OLED 面板防烧屏并大幅省电",
            "steam3d",
            "GPL-3.0",
            "https://github.com/steam3d/MagicBlackDecky",
            false,
            "direct",
            "纯本地纯黑息屏遮罩，完全离线可用",
        ),
        (
            "autosuspend",
            "AutoSuspend",
            "AutoSuspend",
            "AutoSuspend 低电量休眠",
            "utility",
            "电量低于阈值自动提示并安全休眠防断电丢档，支持高电量充电提醒",
            "jurassicplayer",
            "BSD-3-Clause",
            "https://github.com/jurassicplayer/decky-autosuspend",
            false,
            "direct",
            "纯本地电池状态监测与自动休眠，离线可用",
        ),
        (
            "autoflatpaks",
            "AutoFlatpaks",
            "AutoFlatpaks",
            "AutoFlatpaks 自动更新软件",
            "utility",
            "无需切桌面模式，在游戏模式一键检查并更新全部 Flatpak 软件",
            "jurassicplayer",
            "BSD-3-Clause",
            "https://github.com/jurassicplayer/decky-autoflatpaks",
            false,
            "direct",
            "调用本机 Flatpak 更新，配置国内镜像后直连流畅",
        ),
        (
            "web-browser",
            "Web Browser",
            "Web Browser",
            "Web Browser 游戏内浏览器",
            "utility",
            "游戏侧边栏随时打开多标签网页查攻略、看 B 站视频并支持后台听声",
            "jessebofill",
            "GPL-3.0",
            "https://github.com/jessebofill/DeckWebBrowser",
            false,
            "direct",
            "访问国内攻略与视频站直连可用",
        ),
    ];

    let embedded_packs = decky_i18n::embedded_i18n_packs();
    let fallback_meta = |id: &str| -> (Vec<String>, u64, bool, &'static str) {
        match id {
            "lindeck-companion" => (
                vec![
                    "WiFi".into(),
                    "Wi-Fi".into(),
                    "无线切换".into(),
                    "模组".into(),
                    "Mod".into(),
                    "LinDeck".into(),
                    "伴侣".into(),
                ],
                999_999,
                true,
                "native_zh",
            ),
            "wine-cellar" => (
                vec![
                    "红酒杯".into(),
                    "酒窖".into(),
                    "GE-Proton".into(),
                    "Proton-GE".into(),
                    "Protontricks".into(),
                ],
                254_417,
                false,
                "patch_available",
            ),
            "decky-lsfg-vk" => (
                vec!["小黄鸭".into(), "补帧".into(), "插帧".into(), "LSFG".into()],
                320_000,
                false,
                "patch_available",
            ),
            "cheatdeck" => (
                vec!["风灵月影".into(), "修改器".into(), "金手指".into()],
                180_000,
                false,
                "native_zh",
            ),
            "css-loader" => (vec!["主题".into(), "美化".into(), "CSS".into()], 1_900_000, false, "patch_available"),
            "steamgriddb" => (vec!["封面".into(), "海报".into(), "图标".into()], 1_600_000, false, "native_zh"),
            "protondb-badges" => (vec!["兼容性".into(), "白金".into(), "评级".into()], 1_500_000, false, "native_zh"),
            "powertools" => (vec!["性能".into(), "CPU".into(), "SMT".into(), "充电限制".into()], 1_100_000, false, "native_zh"),
            "hltb-for-deck" => (vec!["通关时长".into(), "流程".into()], 1_050_000, false, "patch_available"),
            "audio-loader" => (vec!["音效".into(), "背景音乐".into()], 850_000, false, "patch_available"),
            "animation-changer" => (vec!["开机动画".into(), "休眠动画".into()], 780_000, false, "patch_available"),
            "tabmaster" => (vec!["标签页".into(), "游戏库分类".into()], 620_000, false, "patch_available"),
            "storage-cleaner" => (vec!["着色器".into(), "清理缓存".into(), "Compatdata".into()], 590_000, false, "patch_available"),
            "emudecky" => (vec!["模拟器".into(), "EmuDeck".into(), "快捷键".into()], 574_000, false, "english_only"),
            "bluetooth" => (vec!["蓝牙".into(), "耳机".into(), "手柄".into()], 510_000, false, "steam_tokens"),
            "pause-games" => (vec!["暂停".into(), "冻结".into()], 420_000, false, "patch_available"),
            "junk-store" => (vec!["Epic".into(), "第三方商店".into()], 380_000, false, "patch_available"),
            "playtime" => (vec!["时长".into(), "统计".into()], 340_000, false, "patch_available"),
            "moondeck" => (vec!["串流".into(), "Moonlight".into(), "Sunshine".into()], 290_000, false, "patch_available"),
            "magicpods" => (vec!["AirPods".into(), "降噪".into(), "蓝牙耳机".into()], 260_000, false, "native_zh"),
            "magicblack" => (vec!["息屏".into(), "黑屏".into(), "防烧屏".into(), "挂机下载".into()], 240_000, false, "native_zh"),
            "free-loader" => (vec!["喜加一".into(), "限免".into(), "免费游戏".into()], 198_000, false, "patch_available"),
            "isthereanydeal" => (vec!["史低".into(), "比价".into(), "打折".into()], 178_000, false, "patch_available"),
            "fantastic" => (vec!["风扇".into(), "静音".into(), "散热".into()], 177_000, false, "patch_available"),
            "deck-settings" => (vec!["画质".into(), "推荐设置".into()], 137_000, false, "patch_available"),
            "controller-tools" => (vec!["手柄".into(), "DualSense".into(), "PS5".into(), "灯条".into()], 134_000, false, "patch_available"),
            "battery-tracker" => (vec!["电池".into(), "续航".into(), "健康度".into()], 118_000, false, "english_only"),
            "volume-boost" => (vec!["音量放大".into(), "增益".into()], 111_000, false, "english_only"),
            "volume-mixer" => (vec!["混音器".into(), "分应用音量".into()], 125_000, false, "patch_available"),
            "deckmtp" => (vec!["USB传文件".into(), "有线传输".into(), "MTP".into()], 160_000, false, "patch_available"),
            "friendeck" => (vec!["局域网传文件".into(), "免线互传".into(), "扫码传文件".into()], 120_000, false, "native_zh"),
            "decky-localsend" => (vec!["局域网传文件".into(), "LocalSend".into(), "快传".into()], 94_000, false, "english_only"),
            "decky-cloud-save" => (vec!["云存档".into(), "rclone".into(), "坚果云".into()], 70_000, false, "patch_available"),
            "kde-connect" => (vec!["手机互联".into(), "剪贴板".into()], 60_000, false, "english_only"),
            "microsdeck" => (vec!["TF卡".into(), "microSD".into(), "多卡管理".into()], 58_000, false, "patch_available"),
            "deck-shelves" | "mangopeel" | "reroll" | "simple-decky-tdp" | "decky-music"
            | "decky-font-picker" | "decky-llm-translator" | "decky-guide" => {
                (Vec::new(), 90_000, false, "native_zh")
            }
            _ => (Vec::new(), 45_000, false, ""),
        }
    };

    let mut items: Vec<CatalogPluginItem> = specs
        .iter()
        .map(
            |(
                id,
                plugin_dir,
                name,
                zh_name,
                category,
                summary,
                author,
                license,
                upstream_url,
                requires_root,
                cn_network_tier,
                cn_network_note,
            )| {
                let (aliases, downloads, is_first_party, default_i18n) = fallback_meta(id);
                let matched_pack = decky_i18n::find_matching_pack(&embedded_packs, plugin_dir, name);
                let i18n_status = if !default_i18n.is_empty() {
                    default_i18n.to_string()
                } else if matched_pack.is_some() {
                    "patch_available".to_string()
                } else {
                    "english_only".to_string()
                };
                let i18n_entry_count = if i18n_status == "patch_available" {
                    matched_pack.map(|p| p.entries.len()).unwrap_or(0)
                } else {
                    0
                };
                CatalogPluginItem {
                    id: (*id).into(),
                    plugin_dir: (*plugin_dir).into(),
                    name: (*name).into(),
                    zh_name: (*zh_name).into(),
                    aliases,
                    downloads,
                    shard_tag: PLUGINS_CATALOG_TAG.into(),
                    i18n_status,
                    i18n_entry_count,
                    is_first_party,
                    category: (*category).into(),
                    summary: (*summary).into(),
                    description: (*summary).into(),
                    author: (*author).into(),
                    license: (*license).into(),
                    upstream_url: (*upstream_url).into(),
                    version: String::new(),
                    zip_name: String::new(),
                    sha256: String::new(),
                    size_bytes: 0,
                    requires_root: *requires_root,
                    cn_network_tier: (*cn_network_tier).into(),
                    cn_network_note: (*cn_network_note).into(),
                    download_url_gitcode: String::new(),
                    download_url_github: String::new(),
                    installed: false,
                    installed_version: None,
                    update_available: false,
                }
            },
        )
        .collect();

    apply_installed_status_to_catalog(&mut items, installed);
    items
}

// ==================== Bounded Filesystem Helpers ====================

fn bounded_dir_size_no_symlinks(path: &Path, max_entries: usize) -> u64 {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return 0;
    };
    if meta.file_type().is_symlink() {
        return 0;
    }
    if meta.is_file() {
        return meta.len();
    }
    if !meta.is_dir() {
        return 0;
    }

    let mut total = 0u64;
    let mut visited = 0usize;
    let mut stack = vec![path.to_path_buf()];

    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            visited += 1;
            if visited > max_entries {
                return total;
            }
            let p = entry.path();
            let Ok(m) = std::fs::symlink_metadata(&p) else {
                continue;
            };
            if m.file_type().is_symlink() {
                continue;
            }
            if m.is_file() {
                total = total.saturating_add(m.len());
            } else if m.is_dir() {
                stack.push(p);
            }
        }
    }
    total
}

fn format_bytes_zh(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{} B", bytes)
    }
}

#[cfg(target_os = "linux")]
fn statvfs_avail_bytes(path: &Path) -> u64 {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;

    let Ok(cpath) = CString::new(path.as_os_str().as_bytes()) else {
        return 0;
    };
    let mut buf: libc::statvfs = unsafe { std::mem::zeroed() };
    let rc = unsafe { libc::statvfs(cpath.as_ptr(), &mut buf) };
    if rc != 0 {
        return 0;
    }
    let frsize = if buf.f_frsize > 0 {
        buf.f_frsize as u64
    } else {
        buf.f_bsize as u64
    };
    (buf.f_bavail as u64).saturating_mul(frsize)
}

#[cfg(not(target_os = "linux"))]
fn statvfs_avail_bytes(_path: &Path) -> u64 {
    0
}

#[cfg(target_os = "linux")]
fn path_is_writable_by_user(path: &Path) -> bool {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;

    if !path.is_dir() {
        return false;
    }
    let Ok(cpath) = CString::new(path.as_os_str().as_bytes()) else {
        return false;
    };
    unsafe { libc::access(cpath.as_ptr(), libc::W_OK) == 0 }
}

#[cfg(not(target_os = "linux"))]
fn path_is_writable_by_user(path: &Path) -> bool {
    path.is_dir()
        && std::fs::metadata(path)
            .map(|m| !m.permissions().readonly())
            .unwrap_or(false)
}

/// Compute streaming SHA-256 hex of a file, optionally enforcing ZIP magic (`PK`) and constant-time equality.
pub fn hash_and_verify_plugin_zip(
    file_path: &Path,
    expected_sha256: Option<&[u8; 32]>,
) -> CoreResult<String> {
    let mut file = File::open(file_path)?;
    let mut magic = [0u8; 2];
    file.read_exact(&mut magic).map_err(|_| {
        CoreError::SecurityViolation("插件文件过小，不是有效的 ZIP 压缩包".into())
    })?;
    if &magic != b"PK" {
        return Err(CoreError::SecurityViolation(
            "文件头校验失败（不是有效的 .zip 压缩包，可能下载了错误页面）".into(),
        ));
    }

    let mut hasher = Sha256::new();
    hasher.update(&magic);
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest: [u8; 32] = hasher.finalize().into();

    if let Some(expected) = expected_sha256 {
        if !bool::from(digest.ct_eq(expected)) {
            return Err(CoreError::SecurityViolation(format!(
                "插件 ZIP SHA-256 校验失败！预期={}，实际={}",
                encode_hex(expected),
                encode_hex(&digest)
            )));
        }
    }

    Ok(encode_hex(&digest))
}

/// Locate and validate the single plugin root directory inside an unprivileged staging directory.
/// Rejects raw source ZIPs lacking `plugin.json` or compiled `dist/index.js`, and rejects symlinks.
pub fn locate_and_validate_staged_plugin(staging_dir: &Path) -> CoreResult<StagedPluginInfo> {
    let mut top_dirs = Vec::new();
    let mut top_files = Vec::new();

    for entry in std::fs::read_dir(staging_dir)?.flatten() {
        let fname = entry.file_name().to_string_lossy().into_owned();
        if fname == "__MACOSX" || fname == ".DS_Store" || fname.starts_with("._") {
            continue;
        }
        let p = entry.path();
        let meta = std::fs::symlink_metadata(&p)?;
        if meta.file_type().is_symlink() {
            return Err(CoreError::SecurityViolation(format!(
                "压缩包顶层包含非法符号链接：{}",
                fname
            )));
        }
        if meta.is_dir() {
            top_dirs.push((fname, p));
        } else {
            top_files.push(fname);
        }
    }

    if top_dirs.len() != 1 || !top_files.is_empty() {
        return Err(CoreError::InvalidInput(
            "无效的 Decky 插件包结构：压缩包必须包含且仅包含单个顶层插件文件夹（内含 plugin.json）"
                .into(),
        ));
    }

    let (dir_name, root_path) = top_dirs.remove(0);
    validate_plugin_dir_name(&dir_name)?;

    let plugin_json_path = root_path.join("plugin.json");
    let pj_meta = std::fs::symlink_metadata(&plugin_json_path).map_err(|_| {
        CoreError::InvalidInput(format!(
            "插件文件夹「{}」缺少 plugin.json，不是有效的 Decky 插件",
            dir_name
        ))
    })?;
    if pj_meta.file_type().is_symlink() || !pj_meta.is_file() {
        return Err(CoreError::SecurityViolation(
            "plugin.json 必须是普通文件，已拒绝符号链接".into(),
        ));
    }

    let dist_index = root_path.join("dist").join("index.js");
    let main_py = root_path.join("main.py");
    let has_dist = std::fs::symlink_metadata(&dist_index)
        .map(|m| !m.file_type().is_symlink() && m.is_file())
        .unwrap_or(false);
    let has_main_py = std::fs::symlink_metadata(&main_py)
        .map(|m| !m.file_type().is_symlink() && m.is_file())
        .unwrap_or(false);

    if !has_dist {
        if root_path.join("src").is_dir() {
            return Err(CoreError::InvalidInput(format!(
                "「{}」疑似 GitHub 原始源码压缩包（缺少编译产物 dist/index.js），请下载 Release 页面已编译的插件 .zip 包",
                dir_name
            )));
        }
        return Err(CoreError::InvalidInput(format!(
            "插件「{}」缺少前端编译产物 dist/index.js，无法在游戏模式加载",
            dir_name
        )));
    }
    if !has_main_py && !root_path.join("bin").is_dir() && !root_path.join("package.json").is_file() {
        return Err(CoreError::InvalidInput(format!(
            "插件「{}」缺少 main.py 或 package.json 元数据，包结构不完整",
            dir_name
        )));
    }

    let plugin_json_str = std::fs::read_to_string(&plugin_json_path)?;
    let package_json_str = std::fs::read_to_string(root_path.join("package.json")).ok();
    let manifest = parse_plugin_manifest(&dir_name, &plugin_json_str, package_json_str.as_deref())?;

    // Defense-in-depth: ensure extracted plugin tree contains zero escaping symlinks
    verify_no_escaping_symlinks(&root_path)?;

    Ok(StagedPluginInfo {
        dir_name,
        root_path,
        manifest,
    })
}

fn lexical_resolve_under_root(
    parent_rel: &Path,
    target: &Path,
) -> Option<PathBuf> {
    use std::path::Component;

    if target.as_os_str().is_empty() || target.is_absolute() {
        return None;
    }
    let raw_bytes = target.to_string_lossy();
    if raw_bytes.contains('\0') || raw_bytes.contains('\\') {
        return None;
    }

    let mut stack: Vec<std::ffi::OsString> = Vec::new();
    for comp in parent_rel.components() {
        match comp {
            Component::CurDir => {}
            Component::Normal(s) => stack.push(s.to_os_string()),
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }

    for comp in target.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                stack.pop()?;
            }
            Component::Normal(s) => stack.push(s.to_os_string()),
            Component::RootDir | Component::Prefix(_) => return None,
        }
    }

    let mut out = PathBuf::new();
    for s in stack {
        out.push(s);
    }
    Some(out)
}

fn verify_no_escaping_symlinks(root: &Path) -> CoreResult<()> {
    let root_canon = std::fs::canonicalize(root)?;
    let mut stack = vec![root.to_path_buf()];
    let mut visited = 0usize;
    let mut symlinks: std::collections::HashMap<PathBuf, PathBuf> = std::collections::HashMap::new();

    while let Some(dir) = stack.pop() {
        let entries = std::fs::read_dir(&dir)?;
        for entry in entries.flatten() {
            visited += 1;
            if visited > MAX_DIR_WALK_ENTRIES {
                return Err(CoreError::SecurityViolation(
                    "插件压缩包文件数超过安全上限".into(),
                ));
            }
            let p = entry.path();
            let meta = std::fs::symlink_metadata(&p)?;
            if meta.file_type().is_symlink() {
                let target = std::fs::read_link(&p)?;
                if target.is_absolute() {
                    return Err(CoreError::SecurityViolation(format!(
                        "插件包内包含绝对路径符号链接，已拒绝安装：{}",
                        p.display()
                    )));
                }
                let rel_path = p.strip_prefix(root).map_err(|_| {
                    CoreError::SecurityViolation("符号链接路径超出根目录范围".into())
                })?;
                let parent_rel = rel_path.parent().unwrap_or_else(|| Path::new(""));
                if lexical_resolve_under_root(parent_rel, &target).is_none() {
                    return Err(CoreError::SecurityViolation(format!(
                        "插件/归档内相对符号链接越界逃逸出根目录，已拒绝：{}",
                        p.display()
                    )));
                }
                let resolved = std::fs::canonicalize(&p).map_err(|_| {
                    CoreError::SecurityViolation(format!(
                        "插件包内包含悬空或不可解析的符号链接：{}",
                        p.display()
                    ))
                })?;
                if !resolved.starts_with(&root_canon) {
                    return Err(CoreError::SecurityViolation(format!(
                        "插件包内符号链接逃逸出插件目录，已拒绝安装：{}",
                        p.display()
                    )));
                }
                symlinks.insert(rel_path.to_path_buf(), target);
            } else if meta.is_dir() {
                stack.push(p);
            }
        }
    }

    // Verify chained symlink hops do not escape root or form cycles
    for start_rel in symlinks.keys() {
        let mut cur = start_rel.clone();
        let mut hops = 0usize;
        while let Some(target) = symlinks.get(&cur) {
            hops += 1;
            if hops > 16 {
                return Err(CoreError::SecurityViolation(format!(
                    "插件/归档内检测到过深或循环的符号链接链：{}",
                    start_rel.display()
                )));
            }
            let parent_rel = cur.parent().unwrap_or_else(|| Path::new(""));
            let Some(next_rel) = lexical_resolve_under_root(parent_rel, target) else {
                return Err(CoreError::SecurityViolation(format!(
                    "插件/归档内链式符号链接越界逃逸出根目录：{}",
                    start_rel.display()
                )));
            };
            cur = next_rel;
        }
    }
    Ok(())
}

// ==================== Part A: Steam Login Freeze Diagnostics & Lossless Repair ====================

#[cfg(target_os = "linux")]
fn probe_steam_endpoint_linux(
    id: &str,
    label: &str,
    host: &str,
    url: &str,
    force_ipv4: bool,
) -> SteamEndpointProbe {
    let ip_version = if force_ipv4 { "ipv4" } else { "auto" }.to_string();
    let started = std::time::Instant::now();

    let mut cmd = host_command("curl");
    cmd.args([
        "--noproxy",
        "*",
        "--proto",
        "=https",
        "--tlsv1.2",
        "--connect-timeout",
        "5",
        "--max-time",
        "7",
        "-sS",
        "-o",
        "/dev/null",
        "-w",
        "%{http_code}\n%{time_total}",
    ]);
    if force_ipv4 {
        cmd.arg("-4");
    }
    cmd.arg(url);

    let out = match cmd.output() {
        Ok(o) => o,
        Err(e) => {
            return SteamEndpointProbe {
                id: id.into(),
                label: label.into(),
                host: host.into(),
                ok: false,
                latency_ms: started.elapsed().as_millis() as u64,
                ip_version,
                error: Some(format!("无法执行 curl: {}", e)),
            };
        }
    };

    let elapsed_fallback = started.elapsed().as_millis() as u64;
    let stdout = String::from_utf8_lossy(&out.stdout);
    let mut lines = stdout.lines();
    let http_code = lines
        .next()
        .and_then(|s| s.trim().parse::<u16>().ok())
        .unwrap_or(0);
    let latency_ms = lines
        .next()
        .and_then(|s| s.trim().parse::<f64>().ok())
        .filter(|t| *t > 0.0)
        .map(|t| (t * 1000.0).round() as u64)
        .unwrap_or(elapsed_fallback);

    let reachable = out.status.success() && (200..500).contains(&http_code);
    let error = if reachable {
        None
    } else {
        let stderr = concise_curl_stderr(&String::from_utf8_lossy(&out.stderr));
        if http_code > 0 {
            Some(format!("HTTP {}", http_code))
        } else if !stderr.is_empty() {
            Some(stderr)
        } else {
            Some("连接超时或握手失败".into())
        }
    };

    SteamEndpointProbe {
        id: id.into(),
        label: label.into(),
        host: host.into(),
        ok: reachable,
        latency_ms,
        ip_version,
        error,
    }
}

#[cfg(target_os = "linux")]
fn is_systemd_unit_active(unit: &str) -> bool {
    host_command("systemctl")
        .args(["is-active", unit])
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim() == "active")
        .unwrap_or(false)
}

#[cfg(target_os = "linux")]
fn is_systemd_unit_enabled(unit: &str) -> bool {
    host_command("systemctl")
        .args(["is-enabled", unit])
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim() == "enabled")
        .unwrap_or(false)
}

fn check_cef_marker_exists(home: &Path) -> bool {
    [".local/share/Steam", ".steam/steam"].iter().any(|dir| {
        std::fs::symlink_metadata(home.join(dir).join(".cef-enable-remote-debugging"))
            .is_ok_and(|m| m.is_file())
    })
}

/// Build the 6 structured Chinese diagnostic check cards & actionable recommendations.
fn build_steam_login_checks(diag: &SteamLoginDiagnostics) -> (Vec<SteamCheckItem>, Vec<String>) {
    let mut checks = Vec::with_capacity(6);
    let mut recs = Vec::new();

    // 1. Wi-Fi IPv6 stack check
    let api_v4 = diag.endpoints.iter().find(|e| e.id == "steam_api_v4");
    let api_def = diag.endpoints.iter().find(|e| e.id == "steam_api_default");
    let ipv6_slowing = matches!((api_v4, api_def), (Some(v4), Some(def)) if v4.ok && (!def.ok || def.latency_ms > v4.latency_ms.saturating_add(600)));

    if let Some(ref wifi) = diag.active_wifi_name {
        let method = diag.wifi_ipv6_method.trim();
        if method == "disabled" || method == "ignore" {
            checks.push(SteamCheckItem {
                id: "wifi_ipv6".into(),
                title: "Wi-Fi IPv6 协议栈".into(),
                status: "ok".into(),
                summary: format!("「{}」已禁用 IPv6（直连最佳状态）", wifi),
                detail: format!(
                    "当前连接设备 {} 的 ipv6.method = {}，可避免国内直连 Steam 握手回退超时。",
                    diag.active_wifi_device.as_deref().unwrap_or("wlan"),
                    method
                ),
            });
        } else {
            let status = if ipv6_slowing { "error" } else { "warn" };
            let shown = if method.is_empty() { "auto (默认)" } else { method };
            checks.push(SteamCheckItem {
                id: "wifi_ipv6".into(),
                title: "Wi-Fi IPv6 协议栈".into(),
                status: status.into(),
                summary: format!("「{}」仍开启 IPv6（{}），国内直连易卡登录转圈", wifi, shown),
                detail: "中国大陆家庭 Wi-Fi 开启 IPv6 时，Steam 客户端会优先尝试不稳定 IPv6 链路导致长时间卡在徽标转圈。点击「直连 Wi-Fi 专项优化」即可一键关闭 IPv6 并切换干净 DNS。".into(),
            });
            recs.push(format!(
                "对当前 Wi-Fi「{}」执行「直连 Wi-Fi 专项优化」（关闭 IPv6 并设置 223.5.5.5 / 119.29.29.29 DNS）",
                wifi
            ));
        }
    } else {
        checks.push(SteamCheckItem {
            id: "wifi_ipv6".into(),
            title: "Wi-Fi IPv6 协议栈".into(),
            status: "ok".into(),
            summary: "当前未连接 Wi-Fi（可能使用有线网或离线）".into(),
            detail: "未检测到活动中的 802-11-wireless 连接；如改用 Wi-Fi 出现登录转圈可重新体检。".into(),
        });
    }

    // 2. DNS & stale proxy residue
    if diag.stale_proxy_dns_detected {
        checks.push(SteamCheckItem {
            id: "dns_health".into(),
            title: "DNS 与代理残留".into(),
            status: "error".into(),
            summary: "检测到已停止的代理/TUN 遗留 DNS（127.0.0.1 / 198.18.*）".into(),
            detail: format!(
                "/etc/resolv.conf 当前指向 [{}]，但未检测到运行中的代理核心，会导致所有域名解析失败。建议点击「直连 Wi-Fi 专项优化」重置 DNS。",
                diag.resolv_nameservers.join(", ")
            ),
        });
        recs.push("重置被残留代理劫持的 DNS（执行直连 Wi-Fi 优化或重启 NetworkManager）".into());
    } else if diag.wifi_ignore_auto_dns && !diag.wifi_dns_servers.is_empty() {
        checks.push(SteamCheckItem {
            id: "dns_health".into(),
            title: "DNS 与代理残留".into(),
            status: "ok".into(),
            summary: format!("已启用干净静态 DNS（{}）", diag.wifi_dns_servers.join(" / ")),
            detail: format!(
                "/etc/resolv.conf 正常（{}），无代理 DNS 劫持残留。",
                if diag.resolv_nameservers.is_empty() {
                    "systemd-resolved".into()
                } else {
                    diag.resolv_nameservers.join(", ")
                }
            ),
        });
    } else {
        checks.push(SteamCheckItem {
            id: "dns_health".into(),
            title: "DNS 与代理残留".into(),
            status: "ok".into(),
            summary: "未检测到代理 DNS 残留".into(),
            detail: format!(
                "当前系统解析器：{}。若运营商默认 DNS 劫持 Steam 域名，可一键切换阿里/腾讯公共 DNS。",
                if diag.resolv_nameservers.is_empty() {
                    "默认 DHCP".into()
                } else {
                    diag.resolv_nameservers.join(", ")
                }
            ),
        });
    }

    // 3. Steam endpoints reachability
    let cdn_v4 = diag.endpoints.iter().find(|e| e.id == "steam_cdn_v4");
    let v4_ok = api_v4.map(|e| e.ok).unwrap_or(false) && cdn_v4.map(|e| e.ok).unwrap_or(false);
    if v4_ok && !ipv6_slowing {
        let v4_ms = api_v4.map(|e| e.latency_ms).unwrap_or(0);
        let cdn_ms = cdn_v4.map(|e| e.latency_ms).unwrap_or(0);
        checks.push(SteamCheckItem {
            id: "steam_endpoints".into(),
            title: "Steam 节点连通性".into(),
            status: "ok".into(),
            summary: format!("直连节点畅通（API {} ms · 更新节点 {} ms）", v4_ms, cdn_ms),
            detail: "Steam 登录 API 与客户端更新分发节点均响应正常。".into(),
        });
    } else if v4_ok && ipv6_slowing {
        let v4_ms = api_v4.map(|e| e.latency_ms).unwrap_or(0);
        let def_desc = api_def
            .map(|e| {
                if e.ok {
                    format!("{} ms", e.latency_ms)
                } else {
                    "超时失败".into()
                }
            })
            .unwrap_or_else(|| "超时".into());
        checks.push(SteamCheckItem {
            id: "steam_endpoints".into(),
            title: "Steam 节点连通性".into(),
            status: "warn".into(),
            summary: format!("IPv4 仅 {} ms，但默认网络栈 {}（明显受 IPv6 拖慢）", v4_ms, def_desc),
            detail: "强信号：强制 IPv4 连接 Steam 秒开，说明禁用当前 Wi-Fi 的 IPv6 即可立竿见影解决转圈卡死。".into(),
        });
    } else if diag.endpoints.is_empty() {
        checks.push(SteamCheckItem {
            id: "steam_endpoints".into(),
            title: "Steam 节点连通性".into(),
            status: "warn".into(),
            summary: "非 Linux 运行环境，已跳过本机网络探针".into(),
            detail: "请在 SteamOS / Linux 设备上执行实时节点测速。".into(),
        });
    } else {
        let failed: Vec<String> = diag
            .endpoints
            .iter()
            .filter(|e| !e.ok)
            .map(|e| format!("{}({})", e.host, e.error.as_deref().unwrap_or("超时")))
            .collect();
        checks.push(SteamCheckItem {
            id: "steam_endpoints".into(),
            title: "Steam 节点连通性".into(),
            status: "error".into(),
            summary: "部分 Steam 直连节点不可达或超时".into(),
            detail: format!("异常节点：{}。建议优化 DNS 或切换手机热点测试。", failed.join("；")),
        });
        recs.push("尝试优化 Wi-Fi DNS 或临时切换 4G/5G 手机热点完成首次登录校验".into());
    }

    // 4. Steam login & update cache
    let total_cache = diag
        .htmlcache_bytes
        .saturating_add(diag.httpcache_bytes)
        .saturating_add(diag.package_tmp_bytes);
    if diag.package_tmp_bytes > 0 || total_cache > 300 * 1024 * 1024 {
        checks.push(SteamCheckItem {
            id: "steam_cache".into(),
            title: "Steam 登录与更新缓存".into(),
            status: "warn".into(),
            summary: format!(
                "待清理缓存 {}（含更新临时目录 {}）",
                format_bytes_zh(total_cache),
                format_bytes_zh(diag.package_tmp_bytes)
            ),
            detail: "残留的 package/tmp 或损坏的 htmlcache 常导致 Steam 无限卡在「正在验证安装」或黑屏登录。清理仅删除网页/更新临时缓存，绝不动游戏与存档。".into(),
        });
        recs.push("执行「清理 Steam 登录与更新缓存」（无损重置网页与更新临时缓存）".into());
    } else {
        checks.push(SteamCheckItem {
            id: "steam_cache".into(),
            title: "Steam 登录与更新缓存".into(),
            status: "ok".into(),
            summary: format!("缓存状态正常（合计 {}）", format_bytes_zh(total_cache)),
            detail: format!(
                "htmlcache {} · httpcache {} · package/tmp {}。如仍遇到白屏/转圈，可随时执行无损清理。",
                format_bytes_zh(diag.htmlcache_bytes),
                format_bytes_zh(diag.httpcache_bytes),
                format_bytes_zh(diag.package_tmp_bytes)
            ),
        });
    }

    // 5. Decky injection & port 8080 conflict
    if let Some(ref conflict) = diag.port_8080_conflict {
        checks.push(SteamCheckItem {
            id: "decky_port_8080".into(),
            title: "Decky 注入与 8080 端口".into(),
            status: "error".into(),
            summary: format!("端口 8080 冲突：{}", conflict),
            detail: "Steam CEF 远程调试硬编码占用 127.0.0.1:8080，Syncthing 等后台服务抢占 8080 会导致 Decky 彻底消失或界面异常。请修改该服务端口或停止占用进程。".into(),
        });
        recs.push(format!("释放被 {} 占用的 8080 端口以恢复 Steam CEF / Decky 注入", conflict));
    } else if diag.decky_service_active {
        checks.push(SteamCheckItem {
            id: "decky_port_8080".into(),
            title: "Decky 注入与 8080 端口".into(),
            status: "ok".into(),
            summary: format!(
                "无 8080 冲突 · Decky 运行中（CEF {}）",
                if diag.cef_enabled { "已开启" } else { "未开启" }
            ),
            detail: "若刚更新完 Steam 客户端导致游戏模式黑屏/崩溃循环，可先临时暂停 Decky 服务排查。".into(),
        });
    } else {
        checks.push(SteamCheckItem {
            id: "decky_port_8080".into(),
            title: "Decky 注入与 8080 端口".into(),
            status: "ok".into(),
            summary: "无 8080 端口冲突 · Decky 当前未运行".into(),
            detail: "Steam 界面未受 Decky 注入影响。".into(),
        });
    }

    // 6. System clock (NTP) & /home free disk space
    let low_disk = diag.home_available_bytes > 0 && diag.home_available_bytes < 2 * 1024 * 1024 * 1024;
    let ntp_bad = diag.ntp_synchronized == Some(false);
    if ntp_bad || low_disk {
        let mut issues = Vec::new();
        if ntp_bad {
            issues.push("系统时钟未通过 NTP 同步（可能导致 Steam TLS 证书校验失败）".to_string());
            recs.push("联网并等待系统时间同步（避免 TLS 证书错误导致无法登录 Steam）".into());
        }
        if low_disk {
            issues.push(format!(
                "/home 剩余空间不足（仅剩 {}，低于 2 GB 可能引发 Steam 更新与登录卡死）",
                format_bytes_zh(diag.home_available_bytes)
            ));
            recs.push("前往「存储与清理」释放 /home 空间至 2 GB 以上".into());
        }
        checks.push(SteamCheckItem {
            id: "clock_and_disk".into(),
            title: "系统时钟与 /home 空间".into(),
            status: if low_disk { "error" } else { "warn" }.into(),
            summary: issues.join("；"),
            detail: format!(
                "NTP 同步：{} · /home 可用：{}",
                match diag.ntp_synchronized {
                    Some(true) => "已同步",
                    Some(false) => "未同步",
                    None => "未知",
                },
                format_bytes_zh(diag.home_available_bytes)
            ),
        });
    } else {
        checks.push(SteamCheckItem {
            id: "clock_and_disk".into(),
            title: "系统时钟与 /home 空间".into(),
            status: "ok".into(),
            summary: format!(
                "时钟{} · /home 剩余 {}",
                match diag.ntp_synchronized {
                    Some(true) => "已同步",
                    _ => "正常",
                },
                if diag.home_available_bytes > 0 {
                    format_bytes_zh(diag.home_available_bytes)
                } else {
                    "充足".into()
                }
            ),
            detail: "系统时间准确且 /home 分区有足够空间写入 Steam 登录凭证与更新缓存。".into(),
        });
    }

    (checks, recs)
}

/// Run the 6-point Steam direct-Wi-Fi login freeze diagnostics.
pub fn diagnose_steam_login() -> SteamLoginDiagnostics {
    let home = resolve_home_dir();
    let steam_root = home.join(".local/share/Steam");
    let htmlcache_bytes =
        bounded_dir_size_no_symlinks(&steam_root.join("config/htmlcache"), MAX_DIR_WALK_ENTRIES);
    let httpcache_bytes =
        bounded_dir_size_no_symlinks(&steam_root.join("appcache/httpcache"), MAX_DIR_WALK_ENTRIES);
    let package_tmp_bytes =
        bounded_dir_size_no_symlinks(&steam_root.join("package/tmp"), MAX_DIR_WALK_ENTRIES);
    let cef_enabled = check_cef_marker_exists(&home);
    let home_available_bytes = statvfs_avail_bytes(&home);
    let overlay = collect_proxy_overlay_status();

    #[cfg(target_os = "linux")]
    let (
        active_wifi_name,
        active_wifi_device,
        wifi_ipv6_method,
        wifi_dns_servers,
        wifi_ignore_auto_dns,
        resolv_nameservers,
        stale_proxy_dns_detected,
        endpoints,
        decky_service_active,
        port_8080_conflict,
        ntp_synchronized,
    ) = {
        let active_wifi = host_command("nmcli")
            .args(["-t", "-f", "NAME,TYPE,DEVICE", "connection", "show", "--active"])
            .output()
            .ok()
            .and_then(|o| parse_nmcli_active_wifi(&String::from_utf8_lossy(&o.stdout)));

        let (wifi_name, wifi_dev, ipv6_method, wifi_dns, ignore_auto_dns) =
            if let Some((name, dev)) = active_wifi {
                let details = host_command("nmcli")
                    .args([
                        "-g",
                        "ipv6.method,ipv4.dns,ipv4.ignore-auto-dns",
                        "connection",
                        "show",
                        &name,
                    ])
                    .output()
                    .ok()
                    .map(|o| parse_nmcli_wifi_details(&String::from_utf8_lossy(&o.stdout)))
                    .unwrap_or_default();
                (Some(name), Some(dev), details.0, details.1, details.2)
            } else {
                (None, None, String::new(), Vec::new(), false)
            };

        let resolv_raw = std::fs::read_to_string("/etc/resolv.conf").unwrap_or_default();
        let (resolv_ns, stale_proxy_dns) =
            parse_resolv_conf_stale_proxy(&resolv_raw, overlay.split_active);

        let endpoints = std::thread::scope(|s| {
            let h1 = s.spawn(|| {
                probe_steam_endpoint_linux(
                    "steam_api_v4",
                    "Steam 登录 API · IPv4",
                    "api.steampowered.com",
                    "https://api.steampowered.com/ISteamWebAPIUtil/GetServerInfo/v1/",
                    true,
                )
            });
            let h2 = s.spawn(|| {
                probe_steam_endpoint_linux(
                    "steam_cdn_v4",
                    "Steam 更新节点 · IPv4",
                    "client-update.fastly.steamstatic.com",
                    "https://client-update.fastly.steamstatic.com/",
                    true,
                )
            });
            let h3 = s.spawn(|| {
                probe_steam_endpoint_linux(
                    "steam_api_default",
                    "默认网络栈 · 对比是否 IPv6 拖慢",
                    "api.steampowered.com",
                    "https://api.steampowered.com/ISteamWebAPIUtil/GetServerInfo/v1/",
                    false,
                )
            });
            vec![
                h1.join().unwrap_or_default(),
                h2.join().unwrap_or_default(),
                h3.join().unwrap_or_default(),
            ]
        });

        let decky_active = is_systemd_unit_active("plugin_loader.service");
        let port_8080 = host_command("ss")
            .args(["-tulpnH"])
            .output()
            .ok()
            .and_then(|o| parse_ss_port_8080_conflict(&String::from_utf8_lossy(&o.stdout)));
        let ntp = host_command("timedatectl")
            .args(["show", "-p", "NTPSynchronized", "--value"])
            .output()
            .ok()
            .and_then(|o| {
                let s = String::from_utf8_lossy(&o.stdout).trim().to_lowercase();
                match s.as_str() {
                    "yes" => Some(true),
                    "no" => Some(false),
                    _ => None,
                }
            });

        (
            wifi_name,
            wifi_dev,
            ipv6_method,
            wifi_dns,
            ignore_auto_dns,
            resolv_ns,
            stale_proxy_dns,
            endpoints,
            decky_active,
            port_8080,
            ntp,
        )
    };

    #[cfg(not(target_os = "linux"))]
    let (
        active_wifi_name,
        active_wifi_device,
        wifi_ipv6_method,
        wifi_dns_servers,
        wifi_ignore_auto_dns,
        resolv_nameservers,
        stale_proxy_dns_detected,
        endpoints,
        decky_service_active,
        port_8080_conflict,
        ntp_synchronized,
    ) = {
        let _ = overlay;
        (
            None,
            None,
            String::new(),
            Vec::new(),
            false,
            Vec::new(),
            false,
            Vec::new(),
            false,
            None,
            None,
        )
    };

    let mut diag = SteamLoginDiagnostics {
        checked_at: Utc::now().to_rfc3339(),
        active_wifi_name,
        active_wifi_device,
        wifi_ipv6_method,
        wifi_dns_servers,
        wifi_ignore_auto_dns,
        resolv_nameservers,
        stale_proxy_dns_detected,
        endpoints,
        htmlcache_bytes,
        httpcache_bytes,
        package_tmp_bytes,
        decky_service_active,
        cef_enabled,
        port_8080_conflict,
        ntp_synchronized,
        home_available_bytes,
        checks: Vec::new(),
        recommended_actions: Vec::new(),
    };

    let (checks, recommended_actions) = build_steam_login_checks(&diag);
    diag.checks = checks;
    diag.recommended_actions = recommended_actions;
    diag
}

#[cfg(target_os = "linux")]
fn is_steam_process_running() -> bool {
    let Ok(entries) = std::fs::read_dir("/proc") else {
        return false;
    };
    for entry in entries.flatten() {
        let fname = entry.file_name();
        let Some(name_str) = fname.to_str() else {
            continue;
        };
        if !name_str.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        if let Ok(comm) = std::fs::read_to_string(entry.path().join("comm")) {
            let c = comm.trim();
            if c == "steam" || c == "steamwebhelper" {
                return true;
            }
        }
    }
    false
}

/// Losslessly clear ONLY the 3 allowlisted Steam login/update cache subdirectories inside `steam_root`.
/// NEVER touches `steamapps`, `userdata`, `config/config.vdf`, or game saves.
pub fn clear_allowlisted_steam_caches_in(steam_root: &Path) -> CoreResult<(Vec<String>, u64)> {
    if !steam_root.is_dir() {
        return Ok((Vec::new(), 0));
    }
    let root_canon = std::fs::canonicalize(steam_root)?;
    const ALLOWLIST: &[(&str, &str)] = &[
        ("config", "htmlcache"),
        ("appcache", "httpcache"),
        ("package", "tmp"),
    ];

    let mut cleared = Vec::new();
    let mut freed = 0u64;

    for (parent_rel, leaf_rel) in ALLOWLIST {
        let target = root_canon.join(parent_rel).join(leaf_rel);
        let Ok(meta) = std::fs::symlink_metadata(&target) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            return Err(CoreError::SecurityViolation(format!(
                "拒绝清理符号链接目录：{}",
                target.display()
            )));
        }
        if !meta.is_dir() {
            continue;
        }
        let target_canon = std::fs::canonicalize(&target)?;
        if !target_canon.starts_with(&root_canon) || target_canon == root_canon {
            return Err(CoreError::SecurityViolation(format!(
                "目标目录超出 Steam 根目录范围：{}",
                target_canon.display()
            )));
        }

        let sz = dir_size_no_symlinks(&target_canon);
        std::fs::remove_dir_all(&target_canon)?;
        let _ = std::fs::create_dir_all(&target_canon);
        freed = freed.saturating_add(sz);
        cleared.push(target_canon.to_string_lossy().into_owned());
    }

    Ok((cleared, freed))
}

/// Gracefully stop Steam (if running) and clear ONLY allowlisted login/update caches (`htmlcache`, `httpcache`, `package/tmp`).
pub fn repair_steam_login_cache() -> CoreResult<SteamCacheRepairResult> {
    #[cfg(target_os = "linux")]
    {
        let mut steam_stopped = false;
        if is_steam_process_running() {
            let _ = host_command("steam")
                .arg("-shutdown")
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn();

            for _ in 0..12 {
                std::thread::sleep(std::time::Duration::from_millis(250));
                if !is_steam_process_running() {
                    steam_stopped = true;
                    break;
                }
            }
        }

        let steam_root = resolve_home_dir().join(".local/share/Steam");
        let (cleared_paths, freed_bytes) = clear_allowlisted_steam_caches_in(&steam_root)?;

        let message = if cleared_paths.is_empty() {
            "未发现待清理的 Steam 网页/更新缓存目录（游戏与存档完全未动）".into()
        } else {
            format!(
                "已无损清理 {} 个 Steam 登录/更新缓存目录，释放 {}（绝未触碰 steamapps、userdata 与游戏存档）",
                cleared_paths.len(),
                format_bytes_zh(freed_bytes)
            )
        };

        Ok(SteamCacheRepairResult {
            steam_stopped,
            cleared_paths,
            freed_bytes,
            message,
        })
    }

    #[cfg(not(target_os = "linux"))]
    {
        Err(CoreError::UnsupportedPlatform(
            "Steam 登录缓存无损修复仅在 SteamOS / Linux 环境下可用".into(),
        ))
    }
}

/// Optimize active Wi-Fi connection via `nmcli` (disable IPv6 + clean CN DNS, or restore auto DHCP).
pub fn optimize_wifi_for_steam(
    connection_name: &str,
    mode: &str,
) -> CoreResult<WifiOptimizeResult> {
    let conn = validate_wifi_connection_name(connection_name)?;
    let normalized_mode = mode.trim();
    if normalized_mode != "cn_ipv4_clean" && normalized_mode != "restore_auto" {
        return Err(CoreError::InvalidInput(format!(
            "不支持的 Wi-Fi 优化模式：{}（仅支持 cn_ipv4_clean / restore_auto）",
            mode
        )));
    }

    #[cfg(target_os = "linux")]
    {
        let (modify_args, applied_ipv6, applied_dns, msg): (Vec<&str>, &str, &str, String) =
            if normalized_mode == "cn_ipv4_clean" {
                (
                    vec![
                        "connection",
                        "modify",
                        &conn,
                        "ipv6.method",
                        "disabled",
                        "ipv4.dns",
                        "223.5.5.5 119.29.29.29",
                        "ipv4.ignore-auto-dns",
                        "yes",
                    ],
                    "disabled",
                    "223.5.5.5 119.29.29.29",
                    format!(
                        "已为 Wi-Fi「{}」关闭 IPv6 并应用国内干净 DNS（223.5.5.5 / 119.29.29.29），连接已重新激活",
                        conn
                    ),
                )
            } else {
                (
                    vec![
                        "connection",
                        "modify",
                        &conn,
                        "ipv6.method",
                        "auto",
                        "ipv4.dns",
                        "",
                        "ipv4.ignore-auto-dns",
                        "no",
                    ],
                    "auto",
                    "自动获取 (DHCP)",
                    format!("已为 Wi-Fi「{}」恢复自动 IPv6 与 DHCP DNS，连接已重新激活", conn),
                )
            };

        let out_mod = host_command("nmcli")
            .args(&modify_args)
            .output()
            .map_err(|e| CoreError::CommandFailed(format!("调用 nmcli 修改连接失败: {}", e)))?;
        if !out_mod.status.success() {
            let err = String::from_utf8_lossy(&out_mod.stderr).trim().to_string();
            return Err(CoreError::CommandFailed(if err.is_empty() {
                "nmcli connection modify 执行失败".into()
            } else {
                err
            }));
        }

        let out_up = host_command("nmcli")
            .args(["connection", "up", &conn])
            .output()
            .map_err(|e| CoreError::CommandFailed(format!("调用 nmcli 重连 Wi-Fi 失败: {}", e)))?;
        if !out_up.status.success() {
            let err = String::from_utf8_lossy(&out_up.stderr).trim().to_string();
            return Err(CoreError::CommandFailed(if err.is_empty() {
                "nmcli connection up 重新激活失败".into()
            } else {
                err
            }));
        }

        Ok(WifiOptimizeResult {
            connection_name: conn,
            mode: normalized_mode.into(),
            applied_ipv6_method: applied_ipv6.into(),
            applied_dns: applied_dns.into(),
            message: msg,
        })
    }

    #[cfg(not(target_os = "linux"))]
    {
        let _ = conn;
        Err(CoreError::UnsupportedPlatform(
            "nmcli Wi-Fi 优化仅在 SteamOS / Linux 环境下可用".into(),
        ))
    }
}

// ==================== Part B: Decky Loader, Catalog, Installer & FrameGen ====================

fn resolve_i18n_packs_cache_path_opt() -> Option<PathBuf> {
    #[cfg(target_os = "linux")]
    {
        Some(resolve_plugin_cache_dir().join(I18N_PACKS_CACHE_FILE))
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

fn load_runtime_i18n_packs() -> Vec<I18nPack> {
    let cache = resolve_i18n_packs_cache_path_opt();
    decky_i18n::load_effective_i18n_packs(cache.as_deref())
}

fn read_single_decky_plugin(
    plugin_dir: &Path,
    settings_root: &Path,
    enabled: bool,
    packs: &[I18nPack],
) -> Option<InstalledDeckyPlugin> {
    let meta = std::fs::symlink_metadata(plugin_dir).ok()?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return None;
    }
    let dir_name = plugin_dir.file_name()?.to_str()?.to_string();
    if dir_name.starts_with('.') {
        return None;
    }
    let plugin_json_raw = std::fs::read_to_string(plugin_dir.join("plugin.json")).ok()?;
    let package_json_raw = std::fs::read_to_string(plugin_dir.join("package.json")).ok();
    let parsed = parse_plugin_manifest(&dir_name, &plugin_json_raw, package_json_raw.as_deref()).ok()?;

    let size_bytes = bounded_dir_size_no_symlinks(plugin_dir, MAX_DIR_WALK_ENTRIES);
    let settings_by_dir = settings_root.join(&dir_name);
    let settings_bytes = if settings_by_dir.exists() {
        bounded_dir_size_no_symlinks(&settings_by_dir, MAX_DIR_WALK_ENTRIES)
    } else if parsed.name != dir_name {
        let settings_by_name = settings_root.join(&parsed.name);
        if settings_by_name.exists() {
            bounded_dir_size_no_symlinks(&settings_by_name, MAX_DIR_WALK_ENTRIES)
        } else {
            0
        }
    } else {
        0
    };

    let det = decky_i18n::detect_plugin_i18n_status(plugin_dir, &dir_name, &parsed.name, packs);

    Some(InstalledDeckyPlugin {
        dir_name,
        name: parsed.name,
        author: parsed.author,
        version: parsed.version,
        description: parsed.description,
        enabled,
        requires_root: parsed.requires_root,
        flags: parsed.flags,
        size_bytes,
        settings_bytes,
        path: plugin_dir.to_string_lossy().into_owned(),
        i18n_status: det.status,
        i18n_label: det.label,
        i18n_patched_entries: det.matched_entries,
        i18n_pack_id: det.pack_id,
        i18n_can_apply: det.can_apply,
        i18n_can_restore: det.can_restore,
        i18n_needs_repatch: det.needs_repatch,
    })
}

/// Scan `homebrew/plugins` (enabled) and `homebrew/plugins_disabled` (disabled),
/// including pure-userspace empirical localization detection for every plugin.
pub fn scan_decky_plugins_in_homebrew(homebrew_dir: &Path) -> Vec<InstalledDeckyPlugin> {
    let settings_root = homebrew_dir.join("settings");
    let packs = load_runtime_i18n_packs();
    let mut plugins = Vec::new();
    let mut seen_dirs: HashSet<String> = HashSet::new();

    for (subdir, enabled) in [("plugins", true), ("plugins_disabled", false)] {
        let parent = homebrew_dir.join(subdir);
        let Ok(entries) = std::fs::read_dir(&parent) else {
            continue;
        };
        for entry in entries.flatten() {
            if let Some(item) =
                read_single_decky_plugin(&entry.path(), &settings_root, enabled, &packs)
            {
                if seen_dirs.insert(item.dir_name.clone()) {
                    plugins.push(item);
                }
            }
        }
    }

    plugins.sort_by(|a, b| {
        b.enabled
            .cmp(&a.enabled)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    plugins
}

/// Tokenize Valve KeyValues (ACF/VDF) into quoted strings and `{` / `}` braces, skipping `//` comments.
fn tokenize_acf_tokens(content: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut chars = content.chars().peekable();

    while let Some(ch) = chars.next() {
        if ch.is_whitespace() {
            continue;
        }
        if ch == '/' && chars.peek() == Some(&'/') {
            for c in chars.by_ref() {
                if c == '\n' {
                    break;
                }
            }
            continue;
        }
        if ch == '{' || ch == '}' {
            tokens.push(ch.to_string());
            continue;
        }
        if ch == '"' {
            let mut s = String::new();
            while let Some(c) = chars.next() {
                if c == '\\' {
                    if let Some(esc) = chars.next() {
                        match esc {
                            'n' => s.push('\n'),
                            't' => s.push('\t'),
                            '\\' => s.push('\\'),
                            '"' => s.push('"'),
                            other => s.push(other),
                        }
                    }
                } else if c == '"' {
                    break;
                } else {
                    s.push(c);
                }
            }
            tokens.push(s);
            continue;
        }
        let mut s = String::from(ch);
        while let Some(&c) = chars.peek() {
            if c.is_whitespace() || c == '{' || c == '}' || c == '"' {
                break;
            }
            s.push(c);
            chars.next();
        }
        tokens.push(s);
    }

    tokens
}

/// Parse `"BetaKey"` inside Steam's `appmanifest_993090.acf` (prefers `UserConfig.BetaKey`,
/// falling back to `MountedConfig.BetaKey` or any nested section).
pub fn parse_acf_beta_key(content: &str) -> Option<String> {
    let tokens = tokenize_acf_tokens(content);
    let mut section_stack: Vec<String> = Vec::new();
    let mut user_config_beta: Option<String> = None;
    let mut mounted_config_beta: Option<String> = None;
    let mut fallback_beta: Option<String> = None;

    let mut i = 0;
    while i < tokens.len() {
        let tok = &tokens[i];
        if tok == "}" {
            section_stack.pop();
            i += 1;
            continue;
        }
        if tok == "{" {
            section_stack.push(String::new());
            i += 1;
            continue;
        }
        if i + 1 < tokens.len() {
            let next = &tokens[i + 1];
            if next == "{" {
                section_stack.push(tok.to_ascii_lowercase());
                i += 2;
                continue;
            }
            if next != "}" {
                if tok.eq_ignore_ascii_case("betakey") {
                    let val = next.trim();
                    if !val.is_empty() {
                        let cur_section = section_stack.last().map(String::as_str).unwrap_or("");
                        if cur_section == "userconfig" {
                            user_config_beta = Some(val.to_string());
                        } else if cur_section == "mountedconfig" {
                            mounted_config_beta = Some(val.to_string());
                        } else if fallback_beta.is_none() {
                            fallback_beta = Some(val.to_string());
                        }
                    }
                }
                i += 2;
                continue;
            }
        }
        i += 1;
    }

    user_config_beta
        .or(mounted_config_beta)
        .or(fallback_beta)
}

/// Parse top-level `version = <N>` from `~/.config/lsfg-vk/conf.toml`.
pub fn parse_lsfg_config_version(content: &str) -> Option<u32> {
    for raw_line in content.lines() {
        let stripped = raw_line.split('#').next().unwrap_or("").trim();
        if stripped.is_empty() {
            continue;
        }
        if stripped.starts_with('[') {
            break;
        }
        if let Some((k, v)) = stripped.split_once('=') {
            if k.trim().eq_ignore_ascii_case("version") {
                let cleaned = v.trim().trim_matches('"').trim_matches('\'');
                if let Ok(ver) = cleaned.parse::<u32>() {
                    return Some(ver);
                }
            }
        }
    }
    None
}

/// Strict allowlist of the 3 legacy lsfg-vk v1 leftover file paths inside `$HOME`.
fn legacy_lsfg_v1_candidate_paths(home: &Path) -> [PathBuf; 3] {
    [
        home.join("lsfg"),
        home.join(".local/lib/liblsfg-vk.so"),
        home.join(".local/share/vulkan/implicit_layer.d/VkLayer_LS_frame_generation.json"),
    ]
}

/// Detect any of the 3 legacy lsfg-vk v1 leftover files strictly inside `$HOME`.
pub fn detect_legacy_lsfg_v1_leftovers(home: &Path) -> Vec<String> {
    legacy_lsfg_v1_candidate_paths(home)
        .into_iter()
        .filter(|p| {
            std::fs::symlink_metadata(p)
                .map(|m| m.is_file() || m.file_type().is_symlink())
                .unwrap_or(false)
        })
        .map(|p| p.to_string_lossy().into_owned())
        .collect()
}

/// Safely remove ONLY the strictly allowlisted 3 legacy lsfg-vk v1 leftover files under `$HOME`.
pub fn clean_legacy_lsfg_v1_leftovers(home: &Path) -> CoreResult<Vec<String>> {
    let home_canon = std::fs::canonicalize(home).unwrap_or_else(|_| home.to_path_buf());
    let mut removed = Vec::new();

    for path in legacy_lsfg_v1_candidate_paths(home) {
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.is_dir() {
            continue;
        }
        if let Some(parent) = path.parent() {
            let parent_canon = std::fs::canonicalize(parent).unwrap_or_else(|_| parent.to_path_buf());
            if !parent_canon.starts_with(&home_canon) {
                return Err(CoreError::SecurityViolation(format!(
                    "旧版 v1 残留文件路径超出用户主目录范围，已拒绝删除：{}",
                    path.display()
                )));
            }
        }
        std::fs::remove_file(&path)?;
        removed.push(path.to_string_lossy().into_owned());
    }

    Ok(removed)
}

/// Locate the bundled `lsfg-vk-*.tar.xz` inside `~/homebrew/plugins/Decky LSFG-VK/bin/`
/// (or any installed case-insensitive `*lsfg*` plugin directory's `bin/`).
pub fn find_bundled_lsfg_tar(
    home: &Path,
    installed_plugins: &[InstalledDeckyPlugin],
) -> Option<PathBuf> {
    let mut bin_dirs: Vec<PathBuf> = Vec::new();

    for p in installed_plugins {
        let d = p.dir_name.to_ascii_lowercase();
        let n = p.name.to_ascii_lowercase();
        if d.contains("lsfg") || n.contains("lsfg") {
            let candidate = PathBuf::from(&p.path).join("bin");
            if !bin_dirs.contains(&candidate) {
                bin_dirs.push(candidate);
            }
        }
    }

    let default_bin = home.join("homebrew/plugins/Decky LSFG-VK/bin");
    if !bin_dirs.contains(&default_bin) {
        bin_dirs.push(default_bin);
    }

    if let Ok(entries) = std::fs::read_dir(home.join("homebrew/plugins")) {
        for entry in entries.flatten() {
            let fname = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if fname.contains("lsfg") {
                let candidate = entry.path().join("bin");
                if !bin_dirs.contains(&candidate) {
                    bin_dirs.push(candidate);
                }
            }
        }
    }

    let mut matches: Vec<PathBuf> = Vec::new();
    for dir in bin_dirs {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in rd.flatten() {
            let p = entry.path();
            let Ok(meta) = std::fs::symlink_metadata(&p) else {
                continue;
            };
            if meta.file_type().is_symlink() || !meta.is_file() {
                continue;
            }
            let lower = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if lower.starts_with("lsfg-vk-") && lower.ends_with(".tar.xz") {
                matches.push(p);
            }
        }
    }

    matches.sort();
    matches.pop()
}

fn dir_has_lsfg_subdirs(dir: &Path) -> bool {
    dir.join("bin").is_dir()
        || dir.join("lib").is_dir()
        || dir.join("lib64").is_dir()
        || dir.join("share").is_dir()
}

/// Find the payload root containing `bin/`, `lib/`, `share/` inside an extracted `lsfg-vk-*.tar.xz` staging tree.
pub fn find_lsfg_payload_root(staging_dir: &Path) -> PathBuf {
    if dir_has_lsfg_subdirs(staging_dir) {
        return staging_dir.to_path_buf();
    }
    let usr_dir = staging_dir.join("usr");
    if dir_has_lsfg_subdirs(&usr_dir) {
        return usr_dir;
    }
    let mut subdirs = Vec::new();
    if let Ok(rd) = std::fs::read_dir(staging_dir) {
        for entry in rd.flatten() {
            let fname = entry.file_name().to_string_lossy().into_owned();
            if fname.starts_with('.') {
                continue;
            }
            let p = entry.path();
            if let Ok(m) = std::fs::symlink_metadata(&p) {
                if !m.file_type().is_symlink() && m.is_dir() {
                    subdirs.push(p);
                }
            }
        }
    }
    if subdirs.len() == 1 {
        let single = &subdirs[0];
        if dir_has_lsfg_subdirs(single) {
            return single.clone();
        }
        let single_usr = single.join("usr");
        if dir_has_lsfg_subdirs(&single_usr) {
            return single_usr;
        }
    }
    staging_dir.to_path_buf()
}

fn copy_lsfg_subdir_recursive(
    src_dir: &Path,
    dst_dir: &Path,
    payload_root: &Path,
    make_exec_by_default: bool,
    copied_count: &mut usize,
) -> CoreResult<()> {
    std::fs::create_dir_all(dst_dir)?;
    for entry in std::fs::read_dir(src_dir)? {
        let entry = entry?;
        let fname = entry.file_name();
        let src_path = entry.path();
        let dst_path = dst_dir.join(&fname);
        let meta = std::fs::symlink_metadata(&src_path)?;

        if meta.file_type().is_symlink() {
            let link_target = std::fs::read_link(&src_path)?;
            if link_target.is_absolute() {
                return Err(CoreError::SecurityViolation(format!(
                    "lsfg-vk 压缩包包含绝对路径符号链接，已拒绝：{}",
                    src_path.display()
                )));
            }
            let parent_rel = src_dir.strip_prefix(payload_root).map_err(|_| {
                CoreError::SecurityViolation("lsfg-vk 源目录超出负载根目录".into())
            })?;
            if lexical_resolve_under_root(parent_rel, &link_target).is_none() {
                return Err(CoreError::SecurityViolation(format!(
                    "lsfg-vk 压缩包包含越界逃逸的相对符号链接，已拒绝：{}",
                    src_path.display()
                )));
            }
            let resolved = std::fs::canonicalize(&src_path).map_err(|_| {
                CoreError::SecurityViolation(format!(
                    "lsfg-vk 压缩包包含悬空符号链接，已拒绝：{}",
                    src_path.display()
                ))
            })?;
            let payload_canon = std::fs::canonicalize(payload_root)?;
            if !resolved.starts_with(&payload_canon) {
                return Err(CoreError::SecurityViolation(format!(
                    "lsfg-vk 符号链接逃逸出负载根目录，已拒绝：{}",
                    src_path.display()
                )));
            }
            #[cfg(unix)]
            {
                if std::fs::symlink_metadata(&dst_path).is_ok() {
                    let _ = std::fs::remove_file(&dst_path);
                }
                std::os::unix::fs::symlink(&link_target, &dst_path)?;
                *copied_count += 1;
            }
            continue;
        }

        if meta.is_dir() {
            copy_lsfg_subdir_recursive(
                &src_path,
                &dst_path,
                payload_root,
                make_exec_by_default,
                copied_count,
            )?;
        } else if meta.is_file() {
            if let Ok(dst_meta) = std::fs::symlink_metadata(&dst_path) {
                if dst_meta.file_type().is_symlink() {
                    let _ = std::fs::remove_file(&dst_path);
                }
            }
            let tmp_path = dst_dir.join(format!(
                ".{}.{}.tmp",
                fname.to_string_lossy(),
                uuid::Uuid::new_v4()
            ));
            if let Err(e) = std::fs::copy(&src_path, &tmp_path) {
                let _ = std::fs::remove_file(&tmp_path);
                return Err(e.into());
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let src_mode = meta.permissions().mode();
                let lower = fname.to_string_lossy().to_ascii_lowercase();
                let should_exec = make_exec_by_default
                    || (src_mode & 0o111 != 0)
                    || lower.ends_with(".so")
                    || lower.contains(".so.");
                let mut perms = std::fs::metadata(&tmp_path)?.permissions();
                perms.set_mode(if should_exec { 0o755 } else { 0o644 });
                let _ = std::fs::set_permissions(&tmp_path, perms);
            }
            if let Err(e) = std::fs::rename(&tmp_path, &dst_path) {
                let _ = std::fs::remove_file(&tmp_path);
                return Err(e.into());
            }
            *copied_count += 1;
        }
    }
    Ok(())
}

/// Copy `bin/`, `lib/` (or `lib64/`), and `share/` from an extracted `lsfg-vk` staging tree into `local_root` (`~/.local`).
pub fn install_extracted_lsfg_tree(staging_dir: &Path, local_root: &Path) -> CoreResult<usize> {
    verify_no_escaping_symlinks(staging_dir)?;
    let payload_root = find_lsfg_payload_root(staging_dir);
    if payload_root != staging_dir {
        verify_no_escaping_symlinks(&payload_root)?;
    }
    let mut copied = 0usize;

    for (src_name, dst_name, exec_default) in [
        ("bin", "bin", true),
        ("lib", "lib", false),
        ("lib64", "lib", false),
        ("share", "share", false),
    ] {
        let src_sub = payload_root.join(src_name);
        if src_sub.is_dir() {
            copy_lsfg_subdir_recursive(
                &src_sub,
                &local_root.join(dst_name),
                &payload_root,
                exec_default,
                &mut copied,
            )?;
        }
    }

    if copied == 0 {
        return Err(CoreError::InvalidInput(
            "lsfg-vk 压缩包内未找到有效的 bin/、lib/ 或 share/ 文件结构".into(),
        ));
    }
    Ok(copied)
}

fn toml_escape_basic_string(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' | '\r' | '\0' => {}
            other => out.push(other),
        }
    }
    out
}

fn build_fresh_lsfg_v2_toml(dll_path: Option<&str>) -> String {
    match dll_path.map(str::trim).filter(|s| !s.is_empty()) {
        Some(dll) => format!(
            "version = 2\n\n[global]\ndll = \"{}\"\n",
            toml_escape_basic_string(dll)
        ),
        None => "version = 2\n\n[global]\n# 请在 Steam 中将 Lossless Scaling 切换至 lsfg-vk 测试分支后，重新点击一键部署以自动写入 dll 路径\n"
            .to_string(),
    }
}

/// Update `dll = "..."` inside an existing v2 `conf.toml`, preserving all `[[game]]` / `[[profile]]` sections.
fn update_v2_toml_dll(existing: &str, dll_path: &str) -> String {
    let escaped = toml_escape_basic_string(dll_path);
    let new_dll_line = format!("dll = \"{}\"", escaped);
    let lines: Vec<String> = existing.lines().map(|l| l.to_string()).collect();

    let mut out: Vec<String> = Vec::with_capacity(lines.len() + 3);
    let mut found_global = false;
    let mut in_global = false;
    let mut replaced_dll = false;
    let mut global_header_out_idx: Option<usize> = None;

    for line in lines {
        let trimmed = line.trim();
        let is_section = trimmed.starts_with('[') && trimmed.ends_with(']');
        if is_section {
            if in_global && !replaced_dll {
                out.push(new_dll_line.clone());
                replaced_dll = true;
            }
            let lower = trimmed.to_ascii_lowercase();
            in_global = lower == "[global]";
            if in_global {
                found_global = true;
                global_header_out_idx = Some(out.len());
            }
            out.push(line);
            continue;
        }

        if in_global {
            let code_part = line.split('#').next().unwrap_or("").trim();
            if let Some((k, _)) = code_part.split_once('=') {
                if k.trim().eq_ignore_ascii_case("dll") {
                    if !replaced_dll {
                        out.push(new_dll_line.clone());
                        replaced_dll = true;
                    }
                    continue;
                }
            }
        }
        out.push(line);
    }

    if in_global && !replaced_dll {
        out.push(new_dll_line.clone());
        replaced_dll = true;
    }

    if !found_global {
        // Insert [global]\ndll = "..." right after the `version = 2` line (before any [[game]]/[[profile]]).
        let insert_pos = out
            .iter()
            .position(|l| {
                let s = l.split('#').next().unwrap_or("").trim();
                s.split_once('=')
                    .map(|(k, _)| k.trim().eq_ignore_ascii_case("version"))
                    .unwrap_or(false)
            })
            .map(|idx| idx + 1)
            .unwrap_or(0);
        out.insert(insert_pos, String::new());
        out.insert(insert_pos + 1, "[global]".to_string());
        out.insert(insert_pos + 2, new_dll_line);
    } else if !replaced_dll {
        if let Some(idx) = global_header_out_idx {
            out.insert(idx + 1, new_dll_line);
        }
    }

    let mut joined = out.join("\n");
    if !joined.ends_with('\n') {
        joined.push('\n');
    }
    joined
}

/// Create or update `<config_dir>/conf.toml` for `lsfg-vk` v2.0.
///
/// - If existing `conf.toml` is already `version = 2`, preserves all `[[game]]` and `[[profile]]` sections
///   while updating `[global] dll = "..."` when `dll_path` is provided.
/// - If existing `conf.toml` is v1 (or non-v2), backs it up to `conf.toml.v1.bak` before writing v2 config.
pub fn upsert_lsfg_v2_config(
    config_dir: &Path,
    dll_path: Option<&str>,
) -> CoreResult<(PathBuf, Option<String>)> {
    std::fs::create_dir_all(config_dir)?;
    let conf_path = config_dir.join("conf.toml");
    let bak_path = config_dir.join("conf.toml.v1.bak");

    if let Ok(meta) = std::fs::symlink_metadata(&conf_path) {
        if meta.file_type().is_symlink() {
            return Err(CoreError::SecurityViolation(format!(
                "拒绝修改符号链接配置文件：{}",
                conf_path.display()
            )));
        }
    }

    let clean_dll = dll_path
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string());

    let new_content = if conf_path.is_file() {
        let existing = std::fs::read_to_string(&conf_path)?;
        if parse_lsfg_config_version(&existing) == Some(2) {
            if let Some(ref dll) = clean_dll {
                update_v2_toml_dll(&existing, dll)
            } else {
                existing
            }
        } else {
            if let Ok(bak_meta) = std::fs::symlink_metadata(&bak_path) {
                if bak_meta.file_type().is_symlink() {
                    return Err(CoreError::SecurityViolation(format!(
                        "拒绝覆盖符号链接备份文件：{}",
                        bak_path.display()
                    )));
                }
            }
            std::fs::write(&bak_path, existing.as_bytes())?;
            build_fresh_lsfg_v2_toml(clean_dll.as_deref())
        }
    } else {
        build_fresh_lsfg_v2_toml(clean_dll.as_deref())
    };

    let tmp_path = config_dir.join(format!(".conf.toml.{}.tmp", uuid::Uuid::new_v4()));
    if let Err(e) = std::fs::write(&tmp_path, new_content.as_bytes()) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(e.into());
    }
    if let Err(e) = std::fs::rename(&tmp_path, &conf_path) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(e.into());
    }

    Ok((conf_path, clean_dll))
}

pub fn inspect_framegen_environment(
    home: &Path,
    installed_plugins: &[InstalledDeckyPlugin],
) -> FramegenEnvStatus {
    let libs = discover_steam_libraries(home);
    let mut lossless_scaling_installed = false;
    let mut lossless_scaling_path: Option<String> = None;
    let mut lossless_beta_key: Option<String> = None;
    let mut lsfg_vk_dll_found = false;
    let mut lsfg_vk_dll_path: Option<String> = None;
    let mut lossless_dll_found = false;
    let mut lossless_dll_path: Option<String> = None;

    for lib in &libs {
        let steamapps = lib.join("steamapps");
        let acf_path = steamapps.join(format!("appmanifest_{}.acf", LOSSLESS_SCALING_APPID));
        let mut candidate_dirs = Vec::new();

        if let Ok(content) = std::fs::read_to_string(&acf_path) {
            if let Some(manifest) = parse_appmanifest_acf(&content, &lib.to_string_lossy()) {
                lossless_scaling_installed = true;
                if !manifest.install_dir.trim().is_empty()
                    && !manifest.install_dir.contains("..")
                    && !manifest.install_dir.starts_with('/')
                {
                    candidate_dirs.push(steamapps.join("common").join(manifest.install_dir.trim()));
                }
            }
            if lossless_beta_key.is_none() {
                lossless_beta_key = parse_acf_beta_key(&content);
            }
        }
        let default_dir = steamapps.join("common").join("Lossless Scaling");
        if !candidate_dirs.contains(&default_dir) {
            candidate_dirs.push(default_dir);
        }

        for dir in candidate_dirs {
            if dir.is_dir() {
                lossless_scaling_installed = true;
                if lossless_scaling_path.is_none() {
                    lossless_scaling_path = Some(dir.to_string_lossy().into_owned());
                }
                let v2_dll = dir.join("lsfg-vk.dll");
                if v2_dll.is_file() && !lsfg_vk_dll_found {
                    lsfg_vk_dll_found = true;
                    lsfg_vk_dll_path = Some(v2_dll.to_string_lossy().into_owned());
                }
                let legacy_dll = dir.join("Lossless.dll");
                if legacy_dll.is_file() && !lossless_dll_found {
                    lossless_dll_found = true;
                    lossless_dll_path = Some(legacy_dll.to_string_lossy().into_owned());
                }
            }
        }
        if lsfg_vk_dll_found && lossless_beta_key.is_some() {
            break;
        }
    }

    let lossless_beta_ready = lossless_beta_key
        .as_deref()
        .map(|k| k.eq_ignore_ascii_case("lsfg-vk"))
        .unwrap_or(false);

    let implicit_layer_dir = home.join(".local/share/vulkan/implicit_layer.d");
    let has_user_v2_lsfg_json = std::fs::read_dir(&implicit_layer_dir)
        .ok()
        .map(|rd| {
            rd.flatten().any(|e| {
                let n = e.file_name().to_string_lossy().to_ascii_lowercase();
                n.contains("lsfgvk") && n.ends_with(".json")
            })
        })
        .unwrap_or(false);

    let lsfg_vk_layer_found = home.join(".local/lib/liblsfg-vk-layer.so").is_file()
        || has_user_v2_lsfg_json
        || Path::new("/usr/share/vulkan/implicit_layer.d/VkLayer_LSFGVK_frame_generation.json")
            .is_file();

    let conf_path = home.join(".config/lsfg-vk/conf.toml");
    let lsfg_vk_config_found = conf_path.is_file()
        && std::fs::read_to_string(&conf_path)
            .ok()
            .and_then(|c| parse_lsfg_config_version(&c))
            == Some(2);

    let legacy_v1_leftovers = detect_legacy_lsfg_v1_leftovers(home);

    let matched_plugin = installed_plugins.iter().find(|p| {
        let d = p.dir_name.to_ascii_lowercase();
        let n = p.name.to_ascii_lowercase();
        d.contains("lsfg") || n.contains("lsfg")
    });
    let decky_lsfg_vk_installed = matched_plugin.is_some();
    let decky_lsfg_vk_version = matched_plugin
        .map(|p| p.version.trim().to_string())
        .filter(|v| !v.is_empty());

    let bundled_tar = find_bundled_lsfg_tar(home, installed_plugins);
    let bundled_lsfg_tar_found = bundled_tar.is_some();
    let bundled_lsfg_tar_path = bundled_tar.map(|p| p.to_string_lossy().into_owned());

    let summary = if lossless_beta_ready
        && lsfg_vk_dll_found
        && lsfg_vk_layer_found
        && lsfg_vk_config_found
        && decky_lsfg_vk_installed
        && legacy_v1_leftovers.is_empty()
    {
        "小黄鸭 LSFG-VK v2.0 全链路已就绪：已检测到 lsfg-vk 分支、正版 lsfg-vk.dll、v2.0 底层与 Decky 面板，游戏模式按 ... 即可一键开关补帧。".into()
    } else if bundled_lsfg_tar_found
        && (!lsfg_vk_layer_found || !lsfg_vk_config_found || !legacy_v1_leftovers.is_empty())
    {
        "已检测到插件内置的 lsfg-vk v2.0 离线部署包，点击「一键部署/修复 v2.0 底层」即可零密码完成解压部署并清理旧版 v1 残留。".into()
    } else if lossless_scaling_installed && (!lossless_beta_ready || !lsfg_vk_dll_found) {
        "已检测到正版 Lossless Scaling，但尚未切换至 lsfg-vk 测试分支（缺少 lsfg-vk.dll）：请在 Steam 库右键 Lossless Scaling → 属性 → 测试版 → 选择 lsfg-vk。".into()
    } else if lsfg_vk_dll_found && !decky_lsfg_vk_installed {
        "已检测到本机正版 lsfg-vk.dll，请前往插件商店安装「小黄鸭补帧面板 (Decky LSFG-VK)」并一键部署 v2.0 底层。".into()
    } else {
        "小黄鸭补帧需先在 Steam 购买安装正版 Lossless Scaling (993090) 并切换至 lsfg-vk 测试分支；LinDeck 仅使用本机正版文件，绝不附带盗版。".into()
    };

    FramegenEnvStatus {
        lossless_scaling_installed,
        lossless_scaling_path,
        lossless_beta_key,
        lossless_beta_ready,
        lsfg_vk_dll_found,
        lsfg_vk_dll_path,
        lossless_dll_found,
        lossless_dll_path,
        lsfg_vk_layer_found,
        lsfg_vk_config_found,
        bundled_lsfg_tar_found,
        bundled_lsfg_tar_path,
        legacy_v1_leftovers,
        decky_lsfg_vk_installed,
        decky_lsfg_vk_version,
        summary,
    }
}

/// Zero-root userspace one-click deployment for `lsfg-vk` v2.0:
/// 1. Removes strictly allowlisted legacy v1 leftover files in `$HOME`.
/// 2. Verifies & extracts bundled `lsfg-vk-*.tar.xz` from installed `Decky LSFG-VK/bin/` into `~/.local/`.
/// 3. Creates/updates `~/.config/lsfg-vk/conf.toml` (`version = 2` + `[global] dll = ...`), backing up v1 config.
pub fn deploy_lsfg_vk_v2() -> CoreResult<LsfgDeployResult> {
    #[cfg(target_os = "linux")]
    {
        let home = resolve_home_dir();
        let installed = scan_decky_plugins_in_homebrew(&home.join("homebrew"));
        let env_before = inspect_framegen_environment(&home, &installed);

        let tar_path = find_bundled_lsfg_tar(&home, &installed).ok_or_else(|| {
            CoreError::NotFound(
                "未在 ~/homebrew/plugins/Decky LSFG-VK/bin/ 找到内置的 lsfg-vk-*.tar.xz，请先在插件商店安装或更新「小黄鸭补帧面板 (Decky LSFG-VK)」v0.14.4+"
                    .into(),
            )
        })?;
        let tar_str = tar_path.to_string_lossy().into_owned();

        // Zip-Slip & symlink-escape safety inspection before extraction
        let inspection = inspect_archive(&tar_str)?;
        if !inspection.can_extract {
            return Err(CoreError::CommandFailed(
                inspection
                    .missing_tool_hint
                    .unwrap_or_else(|| "无法读取或解压内置 lsfg-vk-*.tar.xz 归档".into()),
            ));
        }

        let cleaned_legacy_items = clean_legacy_lsfg_v1_leftovers(&home)?;

        let staging_dir =
            resolve_plugin_staging_base(&home).join(format!("lsfg-v2-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&staging_dir)?;
        let _staging_guard = TempDirGuard(staging_dir.clone());

        let staging_str = staging_dir.to_string_lossy().into_owned();
        extract_archive_windows_style(&tar_str, "custom", Some(&staging_str), false)?;

        let copied_count = install_extracted_lsfg_tree(&staging_dir, &home.join(".local"))?;

        let (conf_path, dll_configured) = upsert_lsfg_v2_config(
            &home.join(".config/lsfg-vk"),
            env_before.lsfg_vk_dll_path.as_deref(),
        )?;

        let cleanup_note = if cleaned_legacy_items.is_empty() {
            String::new()
        } else {
            format!("，已清理 {} 项旧版 v1 残留", cleaned_legacy_items.len())
        };
        let dll_note = if dll_configured.is_some() {
            "并已自动写入本机正版 lsfg-vk.dll 路径"
        } else {
            "（尚未检测到 lsfg-vk.dll，请在 Steam 将 Lossless Scaling 切至 lsfg-vk 分支后再点一次以自动写入路径）"
        };
        let message = format!(
            "已完成 lsfg-vk v2.0 底层零密码部署（写入 {} 个文件{}），{}",
            copied_count, cleanup_note, dll_note
        );

        Ok(LsfgDeployResult {
            extracted_from: tar_str,
            cleaned_legacy_items,
            config_path: conf_path.to_string_lossy().into_owned(),
            dll_configured,
            message,
        })
    }

    #[cfg(not(target_os = "linux"))]
    {
        Err(CoreError::UnsupportedPlatform(
            "小黄鸭 lsfg-vk v2.0 底层一键部署仅在 SteamOS / Linux 环境下可用".into(),
        ))
    }
}

/// Inspect Decky Loader installation, service health, CEF marker, installed/disabled plugins, and FrameGen readiness.
pub fn inspect_decky_environment() -> DeckyEnvironmentStatus {
    let home = resolve_home_dir();
    let homebrew_dir = home.join("homebrew");
    let loader_bin = homebrew_dir.join("services/PluginLoader");
    let loader_binary_path = loader_bin
        .is_file()
        .then(|| loader_bin.to_string_lossy().into_owned());
    let decky_installed = loader_binary_path.is_some()
        || Path::new("/etc/systemd/system/plugin_loader.service").exists();
    let cef_enabled = check_cef_marker_exists(&home);
    let plugins_dir_writable = path_is_writable_by_user(&homebrew_dir.join("plugins"));
    let installed_plugins = scan_decky_plugins_in_homebrew(&homebrew_dir);
    let framegen = inspect_framegen_environment(&home, &installed_plugins);

    #[cfg(target_os = "linux")]
    let (service_active, service_enabled, user_password_set, port_8080_conflict) = {
        let active = is_systemd_unit_active("plugin_loader.service");
        let enabled = is_systemd_unit_enabled("plugin_loader.service");
        let pw_set = host_command("passwd")
            .args(["-S"])
            .output()
            .ok()
            .and_then(|o| parse_passwd_status(&String::from_utf8_lossy(&o.stdout)));
        let conflict = host_command("ss")
            .args(["-tulpnH"])
            .output()
            .ok()
            .and_then(|o| parse_ss_port_8080_conflict(&String::from_utf8_lossy(&o.stdout)));
        (active, enabled, pw_set, conflict)
    };

    #[cfg(not(target_os = "linux"))]
    let (service_active, service_enabled, user_password_set, port_8080_conflict) =
        (false, false, None, None);

    let passwordless = inspect_decky_passwordless_status();

    DeckyEnvironmentStatus {
        decky_installed,
        loader_binary_path,
        service_active,
        service_enabled,
        cef_enabled,
        homebrew_dir: homebrew_dir.to_string_lossy().into_owned(),
        plugins_dir_writable,
        user_password_set,
        port_8080_conflict,
        installed_plugins,
        framegen,
        passwordless,
    }
}

/// Use the same privileged startup checks with or without passwordless mode.
pub fn set_decky_service_state(action: &str) -> CoreResult<DeckyServiceResult> {
    validate_pkexec_systemctl_action_args(action, "plugin_loader.service")?;
    let clean_action = action.trim().to_string();

    #[cfg(target_os = "linux")]
    {
        if clean_action != "stop" {
            require_decky_restart_ready(&resolve_home_dir())?;
        }
        run_static_decky_helper(&["service", &clean_action])?;

        let service_active = is_systemd_unit_active("plugin_loader.service");
        let service_enabled = is_systemd_unit_enabled("plugin_loader.service");
        let action_zh = match clean_action.as_str() {
            "start" => "启动",
            "stop" => "暂停",
            "restart" => "重启",
            _ => "操作",
        };
        Ok(DeckyServiceResult {
            action: clean_action,
            service_active,
            service_enabled,
            message: format!(
                "已{} Decky Loader 服务（当前状态：{}）",
                action_zh,
                if service_active { "运行中" } else { "已停止" }
            ),
        })
    }

    #[cfg(not(target_os = "linux"))]
    {
        let _ = clean_action;
        Err(CoreError::UnsupportedPlatform(
            "Decky Loader 服务控制仅在 SteamOS / Linux 环境下可用".into(),
        ))
    }
}

/// Pure helper to toggle `.cef-enable-remote-debugging` inside a Steam directory (zero root needed).
pub fn toggle_cef_marker_in_steam_dir(steam_dir: &Path, enable: bool) -> CoreResult<bool> {
    let marker = steam_dir.join(".cef-enable-remote-debugging");
    if enable {
        std::fs::create_dir_all(steam_dir)?;
        if let Ok(meta) = std::fs::symlink_metadata(&marker) {
            if !meta.is_file() {
                return Err(CoreError::SecurityViolation(
                    "CEF 标记不是普通文件，已停止操作".into(),
                ));
            }
            return Ok(true);
        }
        File::create_new(&marker)?;
        Ok(true)
    } else {
        if let Ok(meta) = std::fs::symlink_metadata(&marker) {
            if meta.file_type().is_symlink() {
                return Err(CoreError::SecurityViolation(
                    "拒绝删除符号链接类型的 CEF 标记文件".into(),
                ));
            }
            if meta.is_file() {
                std::fs::remove_file(&marker)?;
            }
        }
        Ok(false)
    }
}

/// Enable or disable Steam CEF remote debugging marker file in user-writable Steam directory (0 `pkexec`).
pub fn toggle_cef_debugging(enable: bool) -> CoreResult<bool> {
    #[cfg(target_os = "linux")]
    {
        let home = resolve_home_dir();
        let primary = home.join(".local/share/Steam");
        let result = toggle_cef_marker_in_steam_dir(&primary, enable)?;
        if !enable {
            let secondary = home.join(".steam/steam/.cef-enable-remote-debugging");
            if let Ok(meta) = std::fs::symlink_metadata(&secondary) {
                if !meta.file_type().is_symlink() && meta.is_file() {
                    let _ = std::fs::remove_file(&secondary);
                }
            }
        }
        Ok(result)
    }

    #[cfg(not(target_os = "linux"))]
    {
        let _ = enable;
        Err(CoreError::UnsupportedPlatform(
            "CEF 调试标记切换仅在 SteamOS / Linux 环境下可用".into(),
        ))
    }
}

// ==================== Dual-Source Catalog Racing & Verified Download ====================

#[cfg(target_os = "linux")]
fn download_plugin_with_hop_validation(
    initial_url: &str,
    source: &str,
    dest_path: &Path,
    gitcode_token: &str,
    max_time_secs: u32,
) -> CoreResult<u64> {
    let started = std::time::Instant::now();
    let mut current_url = initial_url.trim().to_string();
    let initial_host = validate_plugin_download_url(&current_url, source)?;
    let header_path = dest_path.with_extension("hdr");

    for _hop in 0..=5 {
        let cur_host = validate_plugin_download_url(&current_url, source)?;
        let _ = std::fs::remove_file(&header_path);

        let max_time_str = max_time_secs.to_string();
        let ua_header = format!("User-Agent: {}", GAMEMODE_USER_AGENT);
        let mut cmd = host_command("curl");
        cmd.args([
            "--silent",
            "--show-error",
            "--proto",
            "=https",
            "--tlsv1.2",
            "--http1.1",
            "--connect-timeout",
            "6",
            "--max-time",
            max_time_str.as_str(),
            "--dump-header",
        ]);
        cmd.arg(&header_path);
        cmd.arg("-o");
        cmd.arg(dest_path);
        cmd.args(["-H", ua_header.as_str()]);

        if source == "gitcode" {
            cmd.args(["--noproxy", "*"]);
            let tok = gitcode_token.trim();
            if !tok.is_empty() && cur_host == initial_host && is_gitcode_token_host(&cur_host) {
                let auth_header = format!("Authorization: Bearer {}", tok);
                cmd.args(["-H", auth_header.as_str()]);
            }
        }
        cmd.arg(&current_url);

        let out = cmd
            .output()
            .map_err(|e| CoreError::CommandFailed(format!("curl 调用失败: {}", e)))?;
        if !out.status.success() {
            let _ = std::fs::remove_file(&header_path);
            let err = concise_curl_stderr(&String::from_utf8_lossy(&out.stderr));
            return Err(CoreError::CommandFailed(if err.is_empty() {
                format!("从 {} 下载失败 ({})", cur_host, out.status)
            } else {
                format!("从 {} 下载失败: {}", cur_host, err)
            }));
        }

        let headers = std::fs::read_to_string(&header_path).unwrap_or_default();
        let _ = std::fs::remove_file(&header_path);
        let (status, location) = parse_http_redirect_header(&headers);

        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            let Some(loc) = location else {
                return Err(CoreError::CommandFailed("HTTP 重定向缺少 Location 头".into()));
            };
            current_url = if loc.starts_with("https://") {
                loc
            } else if loc.starts_with('/') {
                format!("https://{}{}", cur_host, loc)
            } else {
                return Err(CoreError::SecurityViolation(format!(
                    "已拒绝非 HTTPS 重定向目标：{}",
                    loc
                )));
            };
            continue;
        }

        if status == 200 {
            return Ok(started.elapsed().as_millis() as u64);
        }

        let err = concise_curl_stderr(&String::from_utf8_lossy(&out.stderr));
        return Err(CoreError::CommandFailed(if err.is_empty() {
            format!("下载 {} 返回异常状态码 HTTP {}", cur_host, status)
        } else {
            format!("下载 {} 返回 HTTP {} ({})", cur_host, status, err)
        }));
    }

    Err(CoreError::SecurityViolation(
        "HTTPS 重定向次数超过上限（5 跳）".into(),
    ))
}

#[cfg(target_os = "linux")]
fn probe_catalog_source_linux(
    source: &str,
    url: &str,
    gitcode_token: &str,
) -> (bool, u64, Option<String>) {
    let cache_dir = resolve_plugin_cache_dir();
    if std::fs::create_dir_all(&cache_dir).is_err() {
        return (false, 0, None);
    }
    let tmp_path = cache_dir.join(format!("catalog-{}-{}.json", source, uuid::Uuid::new_v4()));
    let res = download_plugin_with_hop_validation(url, source, &tmp_path, gitcode_token, 10);
    let out = match res {
        Ok(ms) => match std::fs::read_to_string(&tmp_path) {
            Ok(body) if !body.trim().is_empty() => (true, ms, Some(body)),
            _ => (false, ms, None),
        },
        Err(_) => (false, 0, None),
    };
    let _ = std::fs::remove_file(&tmp_path);
    out
}

#[cfg(any(target_os = "linux", test))]
pub fn verify_i18n_packs_bytes_sha256(bytes: &[u8], expected_sha: &str) -> bool {
    let trimmed = expected_sha.trim();
    if trimmed.is_empty() {
        return false;
    }
    let Some(expected_digest) = decode_hex_32(trimmed) else {
        return false;
    };
    let actual_digest: [u8; 32] = Sha256::digest(bytes).into();
    bool::from(actual_digest.ct_eq(&expected_digest))
}

#[cfg(target_os = "linux")]
fn refresh_i18n_packs_cache_linux(
    meta: &I18nPacksMeta,
    preferred_source: &str,
    gitcode_token: &str,
) {
    let expected_sha = meta.sha256.trim().to_lowercase();
    if expected_sha.is_empty() || decode_hex_32(&expected_sha).is_none() {
        return;
    }
    let cache_dir = resolve_plugin_cache_dir();
    if std::fs::create_dir_all(&cache_dir).is_err() {
        return;
    }
    let cache_path = cache_dir.join(I18N_PACKS_CACHE_FILE);

    // Skip download if local cache already matches remote SHA-256
    if let Ok(existing_bytes) = std::fs::read(&cache_path) {
        if verify_i18n_packs_bytes_sha256(&existing_bytes, &expected_sha) {
            return;
        }
    }

    let attempts: [(&str, &str); 2] = if preferred_source == "github" {
        [
            ("github", meta.download_url_github.as_str()),
            ("gitcode", meta.download_url_gitcode.as_str()),
        ]
    } else {
        [
            ("gitcode", meta.download_url_gitcode.as_str()),
            ("github", meta.download_url_github.as_str()),
        ]
    };

    for (src, url) in attempts {
        if url.trim().is_empty() {
            continue;
        }
        let tmp_path = cache_dir.join(format!("i18n-packs-{}.tmp", uuid::Uuid::new_v4()));
        let tok = if src == "gitcode" { gitcode_token } else { "" };
        if download_plugin_with_hop_validation(url, src, &tmp_path, tok, 15).is_ok() {
            if let Ok(bytes) = std::fs::read(&tmp_path) {
                let sha_ok = verify_i18n_packs_bytes_sha256(&bytes, &expected_sha);
                let json_ok = sha_ok
                    && std::str::from_utf8(&bytes)
                        .ok()
                        .and_then(|s| decky_i18n::parse_i18n_packs_bundle_json(s).ok())
                        .is_some();
                if json_ok && std::fs::rename(&tmp_path, &cache_path).is_ok() {
                    return;
                }
            }
        }
        let _ = std::fs::remove_file(&tmp_path);
    }
}

/// Race GitCode (CN direct `--noproxy '*'`) vs GitHub (system proxy/TUN) for `plugins-catalog.json`,
/// cross-reference installed plugins, refresh cached `i18n-packs.json`, and fall back to the built-in catalog when offline.
pub fn fetch_plugin_catalog(gitcode_repo_raw: &str, gitcode_token: &str) -> PluginCatalogReport {
    let fetched_at = Utc::now().to_rfc3339();
    let gitcode_repo = sanitize_owner_repo(gitcode_repo_raw, DEFAULT_GITCODE_OWNER_REPO);
    let home = resolve_home_dir();
    let installed = scan_decky_plugins_in_homebrew(&home.join("homebrew"));

    #[cfg(target_os = "linux")]
    {
        let gc_url = format!(
            "https://gitcode.com/{}/releases/download/{}/{}",
            gitcode_repo, PLUGINS_CATALOG_TAG, PLUGINS_CATALOG_FILE
        );
        let gh_url = format!(
            "https://github.com/{}/releases/download/{}/{}",
            GITHUB_OWNER_REPO, PLUGINS_CATALOG_TAG, PLUGINS_CATALOG_FILE
        );

        let ((gc_raw_ok, gc_ms, gc_body), (gh_raw_ok, gh_ms, gh_body)) = std::thread::scope(|s| {
            let h_gc = s.spawn(|| probe_catalog_source_linux("gitcode", &gc_url, gitcode_token));
            let h_gh = s.spawn(|| probe_catalog_source_linux("github", &gh_url, ""));
            (
                h_gc.join().unwrap_or((false, 0, None)),
                h_gh.join().unwrap_or((false, 0, None)),
            )
        });

        let gc_parsed = gc_raw_ok
            .then_some(gc_body)
            .flatten()
            .and_then(|b| parse_plugins_catalog_v2_json(&b, &gitcode_repo, &installed).ok())
            .filter(|resp| !resp.plugins.is_empty());
        let gh_parsed = gh_raw_ok
            .then_some(gh_body)
            .flatten()
            .and_then(|b| parse_plugins_catalog_v2_json(&b, &gitcode_repo, &installed).ok())
            .filter(|resp| !resp.plugins.is_empty());

        let gitcode_ok = gc_parsed.is_some();
        let github_ok = gh_parsed.is_some();

        let report = match (gc_parsed, gh_parsed) {
            (Some(gc_resp), Some(gh_resp)) => {
                // The two releases are published sequentially. Choose the newest
                // Loader independently of the fastest catalog during that window.
                let freshest_loader = freshest_stable(
                    gc_resp.decky_loader.as_ref(), gh_resp.decky_loader.as_ref(),
                );
                let pick_gc = gc_ms <= gh_ms;
                let (selected_source, selected_label, chosen) = if pick_gc {
                    (Some("gitcode".into()), "GitCode 国内源".into(), gc_resp)
                } else {
                    (Some("github".into()), "GitHub 国际源".into(), gh_resp)
                };
                PluginCatalogReport {
                    fetched_at,
                    selected_source,
                    selected_label,
                    gitcode_ok,
                    gitcode_latency_ms: gc_ms,
                    github_ok,
                    github_latency_ms: gh_ms,
                    catalog_updated_at: chosen.generated_at,
                    notice: None,
                    plugins: chosen.plugins,
                    i18n_packs: chosen.i18n_packs,
                    decky_loader: freshest_loader.or(chosen.decky_loader),
                }
            }
            (Some(gc_resp), None) => PluginCatalogReport {
                fetched_at,
                selected_source: Some("gitcode".into()),
                selected_label: "GitCode 国内源".into(),
                gitcode_ok: true,
                gitcode_latency_ms: gc_ms,
                github_ok: false,
                github_latency_ms: gh_ms,
                catalog_updated_at: gc_resp.generated_at,
                notice: None,
                plugins: gc_resp.plugins,
                i18n_packs: gc_resp.i18n_packs,
                decky_loader: gc_resp.decky_loader,
            },
            (None, Some(gh_resp)) => PluginCatalogReport {
                fetched_at,
                selected_source: Some("github".into()),
                selected_label: "GitHub 国际源".into(),
                gitcode_ok: false,
                gitcode_latency_ms: gc_ms,
                github_ok: true,
                github_latency_ms: gh_ms,
                catalog_updated_at: gh_resp.generated_at,
                notice: Some("GitCode 国内镜像暂未就绪，已自动切换至 GitHub 国际源".into()),
                plugins: gh_resp.plugins,
                i18n_packs: gh_resp.i18n_packs,
                decky_loader: gh_resp.decky_loader,
            },
            (None, None) => {
                let fallback = builtin_fallback_catalog(&installed);
                let count = fallback.len();
                PluginCatalogReport {
                    fetched_at,
                    selected_source: None,
                    selected_label: "内置精选目录（离线回退）".into(),
                    gitcode_ok: false,
                    gitcode_latency_ms: gc_ms,
                    github_ok: false,
                    github_latency_ms: gh_ms,
                    catalog_updated_at: None,
                    notice: Some(format!(
                        "GitCode 与 GitHub 插件镜像暂未同步或当前网络不可达，已展示 {} 款精选插件内置清单；可稍后刷新或点击「导入本地 .zip」离线安装。",
                        count
                    )),
                    plugins: fallback,
                    i18n_packs: None,
                    decky_loader: None,
                }
            }
        };

        if let Some(ref ip_meta) = report.i18n_packs {
            let pref = report.selected_source.as_deref().unwrap_or("gitcode");
            refresh_i18n_packs_cache_linux(ip_meta, pref, gitcode_token);
        }
        report
    }

    #[cfg(not(target_os = "linux"))]
    {
        let _ = (gitcode_repo, gitcode_token);
        let fallback = builtin_fallback_catalog(&installed);
        let count = fallback.len();
        PluginCatalogReport {
            fetched_at,
            selected_source: None,
            selected_label: "内置精选目录（非 Linux 环境）".into(),
            gitcode_ok: false,
            gitcode_latency_ms: 0,
            github_ok: false,
            github_latency_ms: 0,
            catalog_updated_at: None,
            notice: Some(format!(
                "当前非 Linux 运行环境，已加载 {} 款精选插件内置目录。",
                count
            )),
            plugins: fallback,
            i18n_packs: None,
            decky_loader: None,
        }
    }
}

// ==================== Staging, Static Helper Deployment & Lifecycle ====================

#[cfg(target_os = "linux")]
fn resolve_plugin_cache_dir() -> PathBuf {
    resolve_data_dir().join("plugins").join("cache")
}

#[cfg(target_os = "linux")]
fn resolve_plugin_staging_base(home: &Path) -> PathBuf {
    let data_dir = resolve_data_dir();
    // Keep staging strictly inside $HOME so both archive::ensure_user_writable_path
    // and the static pkexec helper's confinement check always agree.
    if data_dir.starts_with(home) {
        data_dir.join("plugins").join("staging")
    } else {
        home.join(".local/share/lindeck/plugins/staging")
    }
}

#[cfg(target_os = "linux")]
struct TempDirGuard(PathBuf);

#[cfg(target_os = "linux")]
impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(any(target_os = "linux", test))]
#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
struct PolkitEnabledMarker {
    schema_version: u32,
    user: String,
    helper_sha256: String,
    rule_path: String,
    steamos_persist: bool,
}

#[cfg(any(target_os = "linux", test))]
#[derive(Debug, Clone, Default)]
struct RootHelperFileFacts {
    dir_ok: bool,
    helper_exists: bool,
    helper_is_regular_root_nonwritable_exec: bool,
    helper_sha256: Option<String>,
    marker_exists: bool,
    marker_is_regular_root: bool,
    marker_json: Option<String>,
    atomic_keep_exists: bool,
}

/// Normalize embedded static bash scripts to strict LF (`\n`) so shebang execution on Linux
/// never breaks even if checked out on Windows with CRLF.
#[cfg(any(target_os = "linux", test))]
pub fn normalized_decky_helper_script() -> String {
    DECKY_PLUGIN_HELPER_SCRIPT.replace("\r\n", "\n")
}

#[cfg(any(target_os = "linux", test))]
pub fn normalized_decky_root_plugin_script() -> String {
    DECKY_ROOT_PLUGIN_SCRIPT.replace("\r\n", "\n")
}

#[cfg(any(target_os = "linux", test))]
pub fn normalized_polkit_setup_script() -> String {
    DECKY_POLKIT_SETUP_SCRIPT.replace("\r\n", "\n")
}

#[cfg(any(target_os = "linux", test))]
pub fn normalized_decky_loader_install_script() -> String {
    DECKY_LOADER_INSTALL_SCRIPT.replace("\r\n", "\n")
}

#[cfg(any(target_os = "linux", test))]
pub fn decky_helper_script_sha256() -> String {
    let script = normalized_decky_helper_script();
    let digest: [u8; 32] = Sha256::digest(script.as_bytes()).into();
    encode_hex(&digest)
}

#[cfg(any(target_os = "linux", test))]
fn evaluate_passwordless_status(
    facts: &RootHelperFileFacts,
    current_user: Option<&str>,
    expected_helper_sha256: &str,
) -> DeckyPasswordlessStatus {
    let helper_path = ROOT_DECKY_HELPER_PATH.to_string();
    let rule_path = DECKY_POLKIT_RULE_PATH.to_string();

    if !facts.helper_exists && !facts.marker_exists {
        return DeckyPasswordlessStatus {
            enabled: false,
            needs_refresh: false,
            configured_user: None,
            steamos_persist: facts.atomic_keep_exists,
            helper_path,
            rule_path,
            summary: "未开启免密：每次安装、卸载或启停插件需输入系统密码；开启后只需输最后 1 次密码。"
                .into(),
        };
    }

    if !facts.dir_ok
        || !facts.helper_exists
        || !facts.helper_is_regular_root_nonwritable_exec
        || !facts.marker_exists
        || !facts.marker_is_regular_root
    {
        return DeckyPasswordlessStatus {
            enabled: false,
            needs_refresh: true,
            configured_user: None,
            steamos_persist: facts.atomic_keep_exists,
            helper_path,
            rule_path,
            summary: "检测到 /etc/lindeck 免密配置不完整或权限异常，已自动回退为弹窗授权，建议重新开启或关闭清理。"
                .into(),
        };
    }

    let marker = facts
        .marker_json
        .as_deref()
        .and_then(|raw| serde_json::from_str::<PolkitEnabledMarker>(raw).ok());

    let Some(marker) = marker else {
        return DeckyPasswordlessStatus {
            enabled: false,
            needs_refresh: true,
            configured_user: None,
            steamos_persist: facts.atomic_keep_exists,
            helper_path,
            rule_path,
            summary: "免密状态标记损坏，已回退为弹窗授权，请点击「刷新免密授权」修复。".into(),
        };
    };

    if marker.schema_version != 1 || marker.rule_path.trim() != DECKY_POLKIT_RULE_PATH {
        return DeckyPasswordlessStatus {
            enabled: false,
            needs_refresh: true,
            configured_user: (!marker.user.trim().is_empty())
                .then(|| marker.user.trim().to_string()),
            steamos_persist: facts.atomic_keep_exists || marker.steamos_persist,
            helper_path,
            rule_path,
            summary: "免密规则版本或路径已更新，请点击「刷新免密授权」（输 1 次密码）同步。".into(),
        };
    }

    let configured_user = (!marker.user.trim().is_empty()).then(|| marker.user.trim().to_string());
    let steamos_persist = facts.atomic_keep_exists || marker.steamos_persist;

    let user_matches = match (configured_user.as_deref(), current_user.map(str::trim)) {
        (Some(cfg_u), Some(cur_u)) if !cur_u.is_empty() => cfg_u == cur_u,
        _ => false,
    };
    if !user_matches {
        return DeckyPasswordlessStatus {
            enabled: false,
            needs_refresh: true,
            configured_user,
            steamos_persist,
            helper_path,
            rule_path,
            summary: "当前免密规则绑定了其他系统账号，请点击「重新开启」为当前用户授权。".into(),
        };
    }

    let actual_sha = facts.helper_sha256.as_deref().unwrap_or("");
    let sha_matches = actual_sha.eq_ignore_ascii_case(expected_helper_sha256)
        && marker
            .helper_sha256
            .trim()
            .eq_ignore_ascii_case(expected_helper_sha256);

    if !sha_matches {
        return DeckyPasswordlessStatus {
            enabled: false,
            needs_refresh: true,
            configured_user,
            steamos_persist,
            helper_path,
            rule_path,
            summary: "LinDeck 已升级插件助手脚本，请点击「刷新免密授权」（输 1 次密码）同步至最新版本。"
                .into(),
        };
    }

    let summary = if steamos_persist {
        "已开启免密管理（root 只读受限脚本 + SteamOS 更新自动保留），装卸/启停插件与重启 Decky 均不再弹密码框。"
            .into()
    } else {
        "已开启免密管理（root 只读受限脚本），装卸/启停插件与重启 Decky 均不再弹密码框。".into()
    };

    DeckyPasswordlessStatus {
        enabled: true,
        needs_refresh: false,
        configured_user,
        steamos_persist,
        helper_path,
        rule_path,
        summary,
    }
}

#[cfg(target_os = "linux")]
fn resolve_current_username() -> Option<String> {
    if let Ok(out) = host_command("id").args(["-un"]).output() {
        if out.status.success() {
            let name = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !name.is_empty() {
                return Some(name);
            }
        }
    }
    std::env::var("USER")
        .ok()
        .or_else(|| std::env::var("LOGNAME").ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// Inspect whether LinDeck's root-owned Polkit passwordless Decky helper is active and verified.
/// Pure read-only filesystem check; NEVER triggers `pkexec` or any password prompt.
pub fn inspect_decky_passwordless_status() -> DeckyPasswordlessStatus {
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::MetadataExt;

        let dir_path = Path::new(ROOT_DECKY_HELPER_DIR);
        let helper_path = Path::new(ROOT_DECKY_HELPER_PATH);
        let marker_path = Path::new(ROOT_DECKY_MARKER_PATH);
        let atomic_path = Path::new(STEAMOS_ATOMIC_KEEP_PATH);

        let dir_ok = std::fs::symlink_metadata(dir_path)
            .map(|m| {
                !m.file_type().is_symlink()
                    && m.is_dir()
                    && m.uid() == 0
                    && (m.mode() & 0o022 == 0)
            })
            .unwrap_or(false);

        let helper_meta = std::fs::symlink_metadata(helper_path).ok();
        let helper_exists = helper_meta.is_some();
        let helper_is_regular_root_nonwritable_exec = helper_meta
            .as_ref()
            .map(|m| {
                !m.file_type().is_symlink()
                    && m.is_file()
                    && m.uid() == 0
                    && (m.mode() & 0o022 == 0)
                    && (m.mode() & 0o100 != 0)
            })
            .unwrap_or(false);

        let helper_sha256 = if helper_is_regular_root_nonwritable_exec {
            std::fs::read(helper_path).ok().map(|bytes| {
                let digest: [u8; 32] = Sha256::digest(&bytes).into();
                encode_hex(&digest)
            })
        } else {
            None
        };

        let marker_meta = std::fs::symlink_metadata(marker_path).ok();
        let marker_exists = marker_meta.is_some();
        let marker_is_regular_root = marker_meta
            .as_ref()
            .map(|m| {
                !m.file_type().is_symlink()
                    && m.is_file()
                    && m.uid() == 0
                    && (m.mode() & 0o022 == 0)
            })
            .unwrap_or(false);
        let marker_json = if marker_is_regular_root {
            std::fs::read_to_string(marker_path).ok()
        } else {
            None
        };

        let atomic_keep_exists = std::fs::symlink_metadata(atomic_path)
            .map(|m| !m.file_type().is_symlink() && m.is_file())
            .unwrap_or(false);

        let facts = RootHelperFileFacts {
            dir_ok,
            helper_exists,
            helper_is_regular_root_nonwritable_exec,
            helper_sha256,
            marker_exists,
            marker_is_regular_root,
            marker_json,
            atomic_keep_exists,
        };
        let current_user = resolve_current_username();
        let expected_sha = decky_helper_script_sha256();
        evaluate_passwordless_status(&facts, current_user.as_deref(), &expected_sha)
    }

    #[cfg(not(target_os = "linux"))]
    {
        DeckyPasswordlessStatus {
            enabled: false,
            needs_refresh: false,
            configured_user: None,
            steamos_persist: false,
            helper_path: ROOT_DECKY_HELPER_PATH.into(),
            rule_path: DECKY_POLKIT_RULE_PATH.into(),
            summary: "插件免密授权仅在 SteamOS / Linux 环境下可用。".into(),
        }
    }
}

#[cfg(target_os = "linux")]
fn resolve_plugin_bin_dir(home: &Path) -> PathBuf {
    let data_dir = resolve_data_dir();
    if data_dir.starts_with(home) {
        data_dir.join("bin")
    } else {
        home.join(".local/share/lindeck/bin")
    }
}

#[cfg(target_os = "linux")]
fn write_static_script_to_bin(filename: &str, content: &str) -> CoreResult<PathBuf> {
    use std::os::unix::fs::PermissionsExt;

    let home = resolve_home_dir();
    let bin_dir = resolve_plugin_bin_dir(&home);
    std::fs::create_dir_all(&bin_dir)?;
    let script_path = bin_dir.join(filename);

    let needs_write = match std::fs::read_to_string(&script_path) {
        Ok(existing) => existing != content,
        Err(_) => true,
    };

    if needs_write {
        let tmp_path = bin_dir.join(format!(".{}.{}.tmp", filename, uuid::Uuid::new_v4()));
        std::fs::write(&tmp_path, content.as_bytes())?;
        let mut perms = std::fs::metadata(&tmp_path)?.permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&tmp_path, perms)?;
        std::fs::rename(&tmp_path, &script_path)?;
    } else {
        let mut perms = std::fs::metadata(&script_path)?.permissions();
        if perms.mode() & 0o111 == 0 {
            perms.set_mode(0o755);
            std::fs::set_permissions(&script_path, perms)?;
        }
    }

    Ok(script_path)
}

#[cfg(target_os = "linux")]
fn ensure_static_decky_helper_script() -> CoreResult<PathBuf> {
    let script = normalized_decky_helper_script();
    write_static_script_to_bin("decky-plugin-op.sh", &script)
}

#[cfg(target_os = "linux")]
fn run_pkexec_stdin_script(script: &str, args: &[&str], cancel_hint: &str) -> CoreResult<()> {
    use std::io::Write;
    use std::process::Stdio;

    let mut cmd = host_command("pkexec");
    cmd.arg("/usr/bin/bash").arg("-s").arg("--");
    for a in args {
        cmd.arg(a);
    }
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = cmd
        .spawn()
        .map_err(|e| CoreError::CommandFailed(format!("无法调用 pkexec: {}", e)))?;

    let stdin_pipe = child.stdin.take();
    let out = std::thread::scope(|s| {
        let writer = s.spawn(move || {
            if let Some(mut pipe) = stdin_pipe {
                let _ = pipe.write_all(script.as_bytes());
                let _ = pipe.flush();
                drop(pipe);
            }
        });
        let wait_res = child.wait_with_output();
        let _ = writer.join();
        wait_res
    })
    .map_err(|e| CoreError::CommandFailed(format!("等待 pkexec 执行结果失败: {}", e)))?;

    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(CoreError::CommandFailed(if stderr.is_empty() {
            cancel_hint.to_string()
        } else {
            stderr
        }));
    }
    Ok(())
}

/// Enable (or refresh) or cleanly disable Polkit passwordless management for Decky plugins & service.
///
/// - Enable: prompts `pkexec` ONCE to install `/etc/lindeck/decky-plugin-op.sh` (`root:root 0755`),
///   `/etc/polkit-1/rules.d/49-lindeck-decky.rules` (local active desktop session + exact user + exact program),
///   and SteamOS atomic-update persistence drop-in. Never touches `/usr`.
/// - Disable: revokes cleanly (zero-password via `revoke-polkit` when active, else via setup script)
///   and deletes all installed files in `/etc`.
pub fn set_decky_passwordless_mode(enable: bool) -> CoreResult<DeckyPasswordlessResult> {
    #[cfg(target_os = "linux")]
    {
        if enable {
            let helper_src = ensure_static_decky_helper_script()?;
            let expected_sha = decky_helper_script_sha256();
            let helper_src_str = helper_src.to_string_lossy().into_owned();
            let setup_script = normalized_polkit_setup_script();

            run_pkexec_stdin_script(
                &setup_script,
                &["enable", &helper_src_str, &expected_sha],
                "管理员授权已取消或开启免密失败（如未设置 deck 用户密码，请先在终端执行 passwd）",
            )?;

            let status = inspect_decky_passwordless_status();
            if !status.enabled {
                return Err(CoreError::CommandFailed(
                    "已执行授权脚本，但免密校验未通过，请确认 /etc/lindeck 与 Polkit 目录可正常读写"
                        .into(),
                ));
            }

            let message = if status.steamos_persist {
                "已开启插件免密管理（并写入 SteamOS 更新保留清单），此后装卸/启停插件与重启 Decky 均无需再输密码！"
                    .into()
            } else {
                "已开启插件免密管理，此后装卸/启停插件与重启 Decky 均无需再输密码！".into()
            };

            Ok(DeckyPasswordlessResult {
                enabled: true,
                steamos_persist: status.steamos_persist,
                message,
                status,
            })
        } else {
            let before = inspect_decky_passwordless_status();
            let mut revoked_via_self = false;
            if before.enabled && !before.needs_refresh {
                if let Ok(out) = host_command("pkexec")
                    .args([ROOT_DECKY_HELPER_PATH, "revoke-polkit"])
                    .output()
                {
                    if out.status.success() {
                        revoked_via_self = true;
                    }
                }
            }

            if !revoked_via_self {
                let setup_script = normalized_polkit_setup_script();
                run_pkexec_stdin_script(
                    &setup_script,
                    &["disable"],
                    "管理员授权已取消或关闭免密失败",
                )?;
            }

            let status = inspect_decky_passwordless_status();
            Ok(DeckyPasswordlessResult {
                enabled: status.enabled,
                steamos_persist: status.steamos_persist,
                message: "已关闭插件免密管理并彻底清理 Polkit 规则与受限脚本，已恢复为每次弹窗输密码。"
                    .into(),
                status,
            })
        }
    }

    #[cfg(not(target_os = "linux"))]
    {
        let _ = enable;
        Err(CoreError::UnsupportedPlatform(
            "插件免密管理仅在 SteamOS / Linux 环境下可用".into(),
        ))
    }
}

#[cfg(target_os = "linux")]
fn run_static_decky_helper(args: &[&str]) -> CoreResult<()> {
    run_decky_install_helper(args, true)
}

#[cfg(target_os = "linux")]
fn run_decky_install_helper(args: &[&str], interactive: bool) -> CoreResult<()> {
    let pw_status = inspect_decky_passwordless_status();
    if pw_status.enabled && !pw_status.needs_refresh {
        let mut cmd = host_command("pkexec");
        if !interactive {
            cmd.arg("--disable-internal-agent");
        }
        cmd.arg(ROOT_DECKY_HELPER_PATH);
        for a in args {
            cmd.arg(a);
        }
        let out = cmd
            .output()
            .map_err(|e| CoreError::CommandFailed(format!("无法调用 pkexec 执行插件操作: {}", e)))?;
        if !out.status.success() {
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
            return Err(CoreError::CommandFailed(if stderr.is_empty() {
                "管理员授权已取消或操作失败（如未设置 deck 用户密码，请先在终端执行 passwd）".into()
            } else {
                stderr
            }));
        }
        return Ok(());
    }
    if !interactive {
        return Err(CoreError::CommandFailed("免密授权不可用，请手动更新。".into()));
    }
    let script = normalized_decky_helper_script();
    run_pkexec_stdin_script(
        &script,
        args,
        "管理员授权已取消或操作失败（如未设置 deck 用户密码，请先在终端执行 passwd）",
    )
}

#[cfg(target_os = "linux")]
fn run_tier2_root_plugin_helper(args: &[&str]) -> CoreResult<()> {
    let script = normalized_decky_root_plugin_script();
    run_pkexec_stdin_script(
        &script,
        args,
        "该插件声明了 root 权限，必须通过管理员密码授权后才能安装或启用（如未设置 deck 用户密码，请先在终端执行 passwd）",
    )
}

#[cfg(target_os = "linux")]
fn stage_and_deploy_plugin_zip_linux(
    zip_path: &Path,
    source_used: &str,
    sha256_hex: Option<String>,
    auto_localize: bool,
    restart_after: bool,
) -> CoreResult<PluginInstallResult> {
    let home = resolve_home_dir();
    require_decky_restart_ready(&home)?;
    let zip_str = zip_path.to_string_lossy().into_owned();
    let inspection = inspect_archive(&zip_str)?;
    if !inspection.can_extract {
        return Err(CoreError::CommandFailed(
            inspection
                .missing_tool_hint
                .unwrap_or_else(|| "无法读取或解压该插件 ZIP 文件".into()),
        ));
    }

    let staging_dir = resolve_plugin_staging_base(&home).join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&staging_dir)?;
    let _staging_guard = TempDirGuard(staging_dir.clone());

    let staging_str = staging_dir.to_string_lossy().into_owned();
    extract_archive_windows_style(&zip_str, "custom", Some(&staging_str), false)?;

    let staged = locate_and_validate_staged_plugin(&staging_dir)?;

    // Optional zero-extra-pkexec localization inside userspace staging BEFORE privileged install
    let mut localized = false;
    let mut i18n_entries = 0usize;
    let mut i18n_status = String::new();
    let packs = load_runtime_i18n_packs();
    if auto_localize {
        if let Ok(Some(meta)) = decky_i18n::localize_staged_plugin_dir(
            &staged.root_path,
            &staged.dir_name,
            &staged.manifest.name,
            &packs,
        ) {
            localized = true;
            i18n_entries = meta.applied_entries;
            i18n_status = "lindeck_patched".into();
        }
    }
    if i18n_status.is_empty() {
        let det = decky_i18n::detect_plugin_i18n_status(
            &staged.root_path,
            &staged.dir_name,
            &staged.manifest.name,
            &packs,
        );
        i18n_status = det.status;
    }

    let staged_root_str = staged.root_path.to_string_lossy().into_owned();
    let install_action = if restart_after {
        "install"
    } else {
        "install-no-restart"
    };
    if staged.manifest.requires_root {
        run_tier2_root_plugin_helper(&[install_action, &staged.dir_name, &staged_root_str])?;
    } else {
        run_static_decky_helper(&[install_action, &staged.dir_name, &staged_root_str])?;
    }
    let restarted_decky = restart_after && is_systemd_unit_active("plugin_loader.service");

    let ver_display = if staged.manifest.version.is_empty() {
        "latest".to_string()
    } else {
        staged.manifest.version.clone()
    };
    let i18n_note = if localized {
        format!("（已同步自动汉化 {} 处界面）", i18n_entries)
    } else {
        String::new()
    };

    let message = if restarted_decky {
        format!(
            "已安装插件「{}」({}){}并自动重启 Decky Loader",
            staged.manifest.name, ver_display, i18n_note
        )
    } else {
        format!(
            "已安装插件「{}」({}){}到 ~/homebrew/plugins/{}",
            staged.manifest.name, ver_display, i18n_note, staged.dir_name
        )
    };

    Ok(PluginInstallResult {
        plugin_name: staged.manifest.name,
        plugin_dir: staged.dir_name,
        version: staged.manifest.version,
        source_used: source_used.into(),
        sha256_hex,
        requires_root: staged.manifest.requires_root,
        restarted_decky,
        localized,
        i18n_status,
        i18n_entries,
        message,
    })
}

/// Download a catalog plugin `.zip`, enforce HTTPS-443 + constant-time SHA-256 + Zip-Slip checks,
/// stage in userspace (optionally applying safe Chinese localization before deployment),
/// deploy via single `pkexec` static helper call, and restart Decky.
pub fn install_catalog_plugin(
    plugin_id: &str,
    source: &str,
    download_url: &str,
    expected_sha256: &str,
    gitcode_token: &str,
    auto_localize: bool,
) -> CoreResult<PluginInstallResult> {
    let clean_source = source.trim().to_lowercase();
    if clean_source != "gitcode" && clean_source != "github" {
        return Err(CoreError::InvalidInput(format!(
            "无效的插件下载源：{}（仅支持 gitcode / github）",
            source
        )));
    }
    if download_url.trim().is_empty() || expected_sha256.trim().is_empty() {
        return Err(CoreError::InvalidInput(format!(
            "插件「{}」当前暂无已同步的在线镜像链接或 SHA-256 校验值，请先刷新商店或使用「导入本地 .zip」",
            plugin_id
        )));
    }

    validate_plugin_download_url(download_url, &clean_source)?;
    let expected_digest = decode_hex_32(expected_sha256).ok_or_else(|| {
        CoreError::SecurityViolation("插件预期 SHA-256 格式无效（必须为 64 位十六进制）".into())
    })?;

    #[cfg(target_os = "linux")]
    {
        let cache_dir = resolve_plugin_cache_dir();
        std::fs::create_dir_all(&cache_dir)?;
        let cached_zip = cache_dir.join(format!("{}.zip", uuid::Uuid::new_v4()));

        let dl_res = download_plugin_with_hop_validation(
            download_url,
            &clean_source,
            &cached_zip,
            gitcode_token,
            180,
        );
        if let Err(e) = dl_res {
            let _ = std::fs::remove_file(&cached_zip);
            return Err(e);
        }

        let verified_hex = match hash_and_verify_plugin_zip(&cached_zip, Some(&expected_digest)) {
            Ok(hex) => hex,
            Err(e) => {
                let _ = std::fs::remove_file(&cached_zip);
                return Err(e);
            }
        };

        let source_label = if clean_source == "gitcode" {
            "GitCode 国内源"
        } else {
            "GitHub 国际源"
        };
        let result = stage_and_deploy_plugin_zip_linux(
            &cached_zip,
            source_label,
            Some(verified_hex),
            auto_localize,
            true,
        );
        let _ = std::fs::remove_file(&cached_zip);
        result
    }

    #[cfg(not(target_os = "linux"))]
    {
        let _ = (plugin_id, expected_digest, gitcode_token, auto_localize);
        Err(CoreError::UnsupportedPlatform(
            "插件安装仅在 SteamOS / Linux 环境下可用".into(),
        ))
    }
}

/// Install any user-provided local `.zip` Decky plugin (offline escape hatch),
/// optionally applying safe Chinese localization inside staging prior to install.
pub fn install_local_plugin_zip(
    zip_path: &str,
    auto_localize: bool,
) -> CoreResult<PluginInstallResult> {
    let trimmed = zip_path.trim();
    if trimmed.is_empty() {
        return Err(CoreError::InvalidInput("请提供本地插件 .zip 文件路径".into()));
    }
    if trimmed.chars().any(|c| c.is_control()) {
        return Err(CoreError::SecurityViolation("文件路径包含非法控制字符".into()));
    }

    let expanded = expand_user_path(trimmed);
    let file_name = expanded
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    if !file_name.to_lowercase().ends_with(".zip") {
        return Err(CoreError::InvalidInput("离线导入仅支持 .zip 格式的 Decky 插件包".into()));
    }

    let meta = std::fs::metadata(&expanded)
        .map_err(|_| CoreError::NotFound(format!("找不到插件压缩包：{}", expanded.display())))?;
    if !meta.is_file() {
        return Err(CoreError::InvalidInput("目标路径不是普通 .zip 文件".into()));
    }

    let sha256_hex = hash_and_verify_plugin_zip(&expanded, None)?;

    #[cfg(target_os = "linux")]
    {
        stage_and_deploy_plugin_zip_linux(
            &expanded,
            "本地离线 .zip",
            Some(sha256_hex),
            auto_localize,
            true,
        )
    }

    #[cfg(not(target_os = "linux"))]
    {
        let _ = (sha256_hex, auto_localize);
        Err(CoreError::UnsupportedPlatform(
            "离线插件安装仅在 SteamOS / Linux 环境下可用".into(),
        ))
    }
}

/// Losslessly enable or disable an installed Decky plugin by moving between `plugins/` and `plugins_disabled/`
/// while preserving `~/homebrew/settings/<dir>`.
pub fn toggle_decky_plugin(dir_name: &str, enable: bool) -> CoreResult<InstalledDeckyPlugin> {
    let safe_dir = validate_plugin_dir_name(dir_name)?;

    #[cfg(target_os = "linux")]
    {
        let homebrew = resolve_home_dir().join("homebrew");
        let action = if enable { "enable" } else { "disable" };
        let mut needs_root_prompt = false;
        if enable {
            let disabled_plugin = homebrew.join("plugins_disabled").join(&safe_dir);
            if let Ok(pj) = std::fs::read_to_string(disabled_plugin.join("plugin.json")) {
                if let Ok(manifest) = parse_plugin_manifest(&safe_dir, &pj, None) {
                    needs_root_prompt = manifest.requires_root;
                }
            }
        }
        if enable && needs_root_prompt {
            run_tier2_root_plugin_helper(&[action, &safe_dir])?;
        } else {
            run_static_decky_helper(&[action, &safe_dir])?;
        }

        let target_parent = if enable {
            homebrew.join("plugins")
        } else {
            homebrew.join("plugins_disabled")
        };
        let target_dir = target_parent.join(&safe_dir);
        let settings_root = homebrew.join("settings");
        let packs = load_runtime_i18n_packs();

        if let Some(updated) =
            read_single_decky_plugin(&target_dir, &settings_root, enable, &packs)
        {
            return Ok(updated);
        }
        Ok(InstalledDeckyPlugin {
            dir_name: safe_dir.clone(),
            name: safe_dir,
            enabled: enable,
            path: target_dir.to_string_lossy().into_owned(),
            ..Default::default()
        })
    }

    #[cfg(not(target_os = "linux"))]
    {
        let _ = (safe_dir, enable);
        Err(CoreError::UnsupportedPlatform(
            "插件启停仅在 SteamOS / Linux 环境下可用".into(),
        ))
    }
}

/// Safely remove user-owned plugin settings folder inside `settings_root` (no symlinks, canonical containment).
#[cfg(any(target_os = "linux", test))]
fn remove_plugin_settings_safe(settings_root: &Path, folder_name: &str) -> CoreResult<()> {
    let safe = validate_plugin_dir_name(folder_name)?;
    if !settings_root.is_dir() {
        return Ok(());
    }
    let root_canon = std::fs::canonicalize(settings_root)?;
    let target = root_canon.join(&safe);
    let Ok(meta) = std::fs::symlink_metadata(&target) else {
        return Ok(());
    };
    if meta.file_type().is_symlink() {
        return Err(CoreError::SecurityViolation(format!(
            "拒绝删除符号链接配置目录：{}",
            target.display()
        )));
    }
    let target_canon = std::fs::canonicalize(&target)?;
    if !target_canon.starts_with(&root_canon) || target_canon == root_canon {
        return Err(CoreError::SecurityViolation(
            "目标配置目录超出 ~/homebrew/settings 范围".into(),
        ));
    }
    if target_canon.is_dir() {
        std::fs::remove_dir_all(&target_canon)?;
    } else if target_canon.is_file() {
        std::fs::remove_file(&target_canon)?;
    }
    Ok(())
}

/// Uninstall a Decky plugin (from `plugins/` or `plugins_disabled/`), restart Decky,
/// and optionally remove its user-owned settings directory under `~/homebrew/settings/`.
pub fn uninstall_decky_plugin(dir_name: &str, remove_settings: bool) -> CoreResult<bool> {
    let safe_dir = validate_plugin_dir_name(dir_name)?;

    #[cfg(target_os = "linux")]
    {
        let homebrew = resolve_home_dir().join("homebrew");
        let settings_root = homebrew.join("settings");
        let packs = load_runtime_i18n_packs();

        // Capture manifest name before uninstall in case settings were keyed by plugin name
        let alt_name = read_single_decky_plugin(
            &homebrew.join("plugins").join(&safe_dir),
            &settings_root,
            true,
            &packs,
        )
        .or_else(|| {
            read_single_decky_plugin(
                &homebrew.join("plugins_disabled").join(&safe_dir),
                &settings_root,
                false,
                &packs,
            )
        })
        .map(|p| p.name);

        run_static_decky_helper(&["uninstall", &safe_dir])?;

        if remove_settings {
            let _ = remove_plugin_settings_safe(&settings_root, &safe_dir);
            if let Some(name) = alt_name {
                if name != safe_dir && validate_plugin_dir_name(&name).is_ok() {
                    let _ = remove_plugin_settings_safe(&settings_root, &name);
                }
            }
        }

        Ok(true)
    }

    #[cfg(not(target_os = "linux"))]
    {
        let _ = (safe_dir, remove_settings);
        Err(CoreError::UnsupportedPlatform(
            "插件卸载仅在 SteamOS / Linux 环境下可用".into(),
        ))
    }
}

/// Apply safe Chinese localization to one or more already-installed Decky plugins.
/// Stages patched `dist/index.js` + `.lindeck-i18n.json` under `staging/i18n-*`, applies
/// all items via `decky-plugin-op.sh i18n-apply ... no-restart`, and restarts Decky ONCE.
/// When `dir_names` is empty, automatically targets all installed plugins eligible for localization.
pub fn localize_installed_plugins(dir_names: Vec<String>) -> CoreResult<BatchI18nResult> {
    for raw in &dir_names {
        validate_plugin_dir_name(raw)?;
    }

    #[cfg(target_os = "linux")]
    {
        let home = resolve_home_dir();
        let homebrew = home.join("homebrew");
        let installed = scan_decky_plugins_in_homebrew(&homebrew);
        let packs = load_runtime_i18n_packs();

        let targets: Vec<InstalledDeckyPlugin> = if dir_names.is_empty() {
            installed
                .into_iter()
                .filter(|p| p.i18n_can_apply)
                .collect()
        } else {
            let mut out = Vec::new();
            for d in &dir_names {
                if let Some(found) = installed.iter().find(|p| p.dir_name == *d) {
                    out.push(found.clone());
                } else {
                    out.push(InstalledDeckyPlugin {
                        dir_name: d.clone(),
                        name: d.clone(),
                        ..Default::default()
                    });
                }
            }
            out
        };

        if targets.is_empty() {
            return Ok(BatchI18nResult {
                total: 0,
                patched_count: 0,
                skipped_count: 0,
                failed_count: 0,
                restarted_decky: false,
                items: Vec::new(),
                message: "所有已装插件均为原生中文或已完成汉化，暂无待汉化插件。".into(),
            });
        }

        let mut items = Vec::with_capacity(targets.len());
        let mut patched_count = 0usize;
        let mut skipped_count = 0usize;
        let mut failed_count = 0usize;
        let mut need_restart = false;

        for plugin in &targets {
            let plugin_path = if plugin.path.is_empty() {
                homebrew.join("plugins").join(&plugin.dir_name)
            } else {
                PathBuf::from(&plugin.path)
            };
            if !plugin_path.is_dir() {
                failed_count += 1;
                items.push(PluginI18nItemOutcome {
                    dir_name: plugin.dir_name.clone(),
                    name: plugin.name.clone(),
                    status: "error".into(),
                    matched_entries: 0,
                    pack_id: None,
                    message: format!("未找到已安装插件目录：{}", plugin.dir_name),
                });
                continue;
            }

            let staging_i18n = resolve_plugin_staging_base(&home)
                .join(format!("i18n-{}", uuid::Uuid::new_v4()));
            if let Err(e) = std::fs::create_dir_all(&staging_i18n) {
                failed_count += 1;
                items.push(PluginI18nItemOutcome {
                    dir_name: plugin.dir_name.clone(),
                    name: plugin.name.clone(),
                    status: "error".into(),
                    matched_entries: 0,
                    pack_id: None,
                    message: format!("创建汉化暂存目录失败：{}", e),
                });
                continue;
            }
            let _guard = TempDirGuard(staging_i18n.clone());

            match decky_i18n::stage_i18n_patch_for_installed_plugin(
                &plugin_path,
                &plugin.dir_name,
                &plugin.name,
                &staging_i18n,
                &packs,
            ) {
                Ok((det, None)) => {
                    skipped_count += 1;
                    let outcome_status = match det.status.as_str() {
                        "native_zh" | "steam_tokens" => "skipped_native_zh",
                        "lindeck_patched" => "skipped_already_patched",
                        _ => "skipped_no_pack",
                    };
                    items.push(PluginI18nItemOutcome {
                        dir_name: plugin.dir_name.clone(),
                        name: plugin.name.clone(),
                        status: outcome_status.into(),
                        matched_entries: det.matched_entries,
                        pack_id: det.pack_id,
                        message: det.detail,
                    });
                }
                Ok((det, Some(meta))) => {
                    let state_str = if plugin.enabled { "enabled" } else { "disabled" };
                    let stage_str = staging_i18n.to_string_lossy().into_owned();
                    let refresh_mode = if det.needs_repatch {
                        "refresh-orig"
                    } else {
                        "keep-orig"
                    };
                    match run_static_decky_helper(&[
                        "i18n-apply",
                        &plugin.dir_name,
                        state_str,
                        &stage_str,
                        "no-restart",
                        refresh_mode,
                    ]) {
                        Ok(()) => {
                            patched_count += 1;
                            if plugin.enabled {
                                need_restart = true;
                            }
                            items.push(PluginI18nItemOutcome {
                                dir_name: plugin.dir_name.clone(),
                                name: plugin.name.clone(),
                                status: "patched".into(),
                                matched_entries: meta.applied_entries,
                                pack_id: Some(meta.pack_id),
                                message: format!(
                                    "已汉化 {} 处界面文案（原版已自动备份，可随时一键还原）",
                                    meta.applied_entries
                                ),
                            });
                        }
                        Err(e) => {
                            failed_count += 1;
                            items.push(PluginI18nItemOutcome {
                                dir_name: plugin.dir_name.clone(),
                                name: plugin.name.clone(),
                                status: "error".into(),
                                matched_entries: 0,
                                pack_id: Some(meta.pack_id),
                                message: e.to_string(),
                            });
                        }
                    }
                }
                Err(e) => {
                    failed_count += 1;
                    items.push(PluginI18nItemOutcome {
                        dir_name: plugin.dir_name.clone(),
                        name: plugin.name.clone(),
                        status: "error".into(),
                        matched_entries: 0,
                        pack_id: None,
                        message: e.to_string(),
                    });
                }
            }
        }

        let mut restarted_decky = false;
        if need_restart {
            if run_static_decky_helper(&["service", "restart"]).is_ok() {
                restarted_decky = is_systemd_unit_active("plugin_loader.service");
            }
        }

        let total = items.len();
        let message = if patched_count > 0 {
            format!(
                "已完成 {} 款插件中文汉化（跳过 {} 款，失败 {} 款）{}",
                patched_count,
                skipped_count,
                failed_count,
                if restarted_decky {
                    "，已统一重启一次 Decky Loader 使中文生效"
                } else {
                    ""
                }
            )
        } else if failed_count > 0 {
            format!("汉化未能应用（失败 {} 款，跳过 {} 款）", failed_count, skipped_count)
        } else {
            format!("已跳过 {} 款插件（均为原生中文、已汉化或暂未匹配词典）", skipped_count)
        };

        Ok(BatchI18nResult {
            total,
            patched_count,
            skipped_count,
            failed_count,
            restarted_decky,
            items,
            message,
        })
    }

    #[cfg(not(target_os = "linux"))]
    {
        let _ = dir_names;
        Err(CoreError::UnsupportedPlatform(
            "已装插件一键汉化仅在 SteamOS / Linux 环境下可用".into(),
        ))
    }
}

/// Restore a LinDeck-localized Decky plugin back to its unmodified original `dist/index.js`
/// from `dist/index.js.lindeck-orig` and remove `.lindeck-i18n.json`.
pub fn restore_installed_plugin_i18n(dir_name: &str) -> CoreResult<DeckyActionResult> {
    let safe_dir = validate_plugin_dir_name(dir_name)?;

    #[cfg(target_os = "linux")]
    {
        let homebrew = resolve_home_dir().join("homebrew");
        let enabled_dir = homebrew.join("plugins").join(&safe_dir);
        let disabled_dir = homebrew.join("plugins_disabled").join(&safe_dir);

        let (state_str, is_enabled) = if enabled_dir.is_dir() {
            ("enabled", true)
        } else if disabled_dir.is_dir() {
            ("disabled", false)
        } else {
            return Err(CoreError::NotFound(format!(
                "未找到已安装的插件目录：{}",
                safe_dir
            )));
        };

        run_static_decky_helper(&["i18n-restore", &safe_dir, state_str])?;
        let restarted_decky = is_enabled && is_systemd_unit_active("plugin_loader.service");

        Ok(DeckyActionResult {
            ok: true,
            dir_name: safe_dir.clone(),
            restarted_decky,
            message: format!(
                "已将插件「{}」无损还原为英文原版{}",
                safe_dir,
                if restarted_decky {
                    "并重启 Decky Loader"
                } else {
                    ""
                }
            ),
        })
    }

    #[cfg(not(target_os = "linux"))]
    {
        let _ = safe_dir;
        Err(CoreError::UnsupportedPlatform(
            "插件还原英文原版仅在 SteamOS / Linux 环境下可用".into(),
        ))
    }
}

/// Back up user-owned `~/homebrew/settings` into `~/Downloads/LinDeck-Decky配置备份-YYYYMMDD-HHMMSS.zip` (0 root!).
pub fn backup_decky_settings() -> CoreResult<DeckyBackupResult> {
    let home = resolve_home_dir();
    let settings_dir = home.join("homebrew").join("settings");
    if !settings_dir.is_dir() {
        return Err(CoreError::NotFound(format!(
            "未找到 Decky 配置目录：{}",
            settings_dir.display()
        )));
    }

    let plugin_count = std::fs::read_dir(&settings_dir)
        .map(|rd| {
            rd.flatten()
                .filter(|e| {
                    let n = e.file_name().to_string_lossy().into_owned();
                    !n.starts_with('.') && n != "loader.json"
                })
                .count()
        })
        .unwrap_or(0);

    let downloads_dir = home.join("Downloads");
    std::fs::create_dir_all(&downloads_dir)?;

    let filename = format!(
        "LinDeck-Decky配置备份-{}.zip",
        chrono::Local::now().format("%Y%m%d-%H%M%S")
    );
    let compressed = compress_entries_windows_style(
        &[settings_dir.to_string_lossy().into_owned()],
        &downloads_dir.to_string_lossy(),
        &filename,
        "zip",
    )?;

    Ok(DeckyBackupResult {
        output_path: compressed.output_path,
        filename: compressed.output_name,
        size_bytes: compressed.archive_size_bytes,
        plugin_count,
    })
}

// ==================== Part C: Post-SteamOS-Update Decky Recovery & Forensics ====================

/// Parse `~/homebrew/settings/loader.json` for `branch` (`"stable" | "prerelease" | "testing"`)
/// and Decky's own `disabled_plugins` list.
pub fn parse_loader_json_state(content: &str) -> (Option<String>, Vec<String>) {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(content) else {
        return (None, Vec::new());
    };
    let branch = val.get("branch").and_then(|v| {
        if let Some(n) = v.as_i64() {
            match n {
                0 => Some("stable".to_string()),
                1 => Some("prerelease".to_string()),
                2 => Some("testing".to_string()),
                _ => None,
            }
        } else if let Some(s) = v.as_str() {
            match s.trim().to_ascii_lowercase().as_str() {
                "0" | "stable" | "release" => Some("stable".to_string()),
                "1" | "prerelease" | "pre-release" | "beta" => Some("prerelease".to_string()),
                "2" | "testing" => Some("testing".to_string()),
                _ => None,
            }
        } else {
            None
        }
    });

    let disabled_plugins: Vec<String> = val
        .get("disabled_plugins")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str().map(|s| s.trim().to_string()))
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();

    (branch, disabled_plugins)
}

/// Safely update `loader.json["branch"]` (`0` for stable, `1` for prerelease) inside user-owned
/// `settings_dir`, preserving all other existing settings keys atomically.
pub fn sync_loader_json_branch_in(settings_dir: &Path, channel: &str) -> CoreResult<()> {
    let branch_val: i64 = match channel.trim().to_ascii_lowercase().as_str() {
        "stable" => 0,
        "prerelease" => 1,
        other => {
            return Err(CoreError::InvalidInput(format!(
                "不支持的 Decky 频道：{}（仅支持 stable / prerelease）",
                other
            )));
        }
    };

    std::fs::create_dir_all(settings_dir)?;
    let loader_path = settings_dir.join("loader.json");
    if let Ok(meta) = std::fs::symlink_metadata(&loader_path) {
        if meta.file_type().is_symlink() {
            return Err(CoreError::SecurityViolation(
                "拒绝修改符号链接类型的 loader.json".into(),
            ));
        }
    }

    let mut obj: serde_json::Map<String, serde_json::Value> = if loader_path.is_file() {
        let raw = std::fs::read_to_string(&loader_path)?;
        serde_json::from_str(&raw).map_err(|_| {
            CoreError::InvalidInput("loader.json 格式异常，原配置已保留，未写入频道".into())
        })?
    } else {
        serde_json::Map::new()
    };

    obj.insert("branch".to_string(), serde_json::Value::from(branch_val));
    let serialized = serde_json::to_string_pretty(&serde_json::Value::Object(obj))?;

    let tmp_path = settings_dir.join(format!(".loader.json.{}.tmp", uuid::Uuid::new_v4()));
    if let Err(e) = std::fs::write(&tmp_path, serialized.as_bytes()) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(e.into());
    }
    if let Err(e) = std::fs::rename(&tmp_path, &loader_path) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(e.into());
    }
    Ok(())
}

/// Detect any non-PluginLoader process occupying Decky's backend port `1337`.
/// When `plugin_loader_active == true`, empty `p.process` (hidden by non-root `ss -tulpnH`
/// for root-owned `PluginLoader`) is NOT flagged as a conflict.
pub fn parse_ss_port_1337_conflict(ss_output: &str, plugin_loader_active: bool) -> Option<String> {
    let ports = parse_ss_listening(ss_output);
    for p in ports {
        if p.port != 1337 || !p.proto.starts_with("tcp") {
            continue;
        }
        let proc_lower = p.process.trim().to_lowercase();
        if matches!(proc_lower.as_str(), "pluginloader" | "plugin_loader" | "decky" | "decky loader") {
            continue;
        }
        if !p.process.trim().is_empty() {
            if let Some(pid) = p.pid {
                return Some(format!(
                    "{} (PID {}) 占用 {}:1337",
                    p.process.trim(),
                    pid,
                    p.local_addr
                ));
            }
            return Some(format!("{} 占用 {}:1337", p.process.trim(), p.local_addr));
        }
        if plugin_loader_active {
            continue;
        }
        return Some(format!(
            "未知进程占用 {}:1337（可能阻止 Decky Loader 启动）",
            p.local_addr
        ));
    }
    None
}

/// Verify an x86_64 ELF64 binary (`\x7fELF`, class=64, LE, e_machine=0x3e) + minimum size + constant-time SHA-256.
pub fn verify_elf64_x86_64_and_sha256_min_size(
    file_path: &Path,
    expected_sha256: &[u8; 32],
    min_bytes: u64,
) -> CoreResult<String> {
    let meta = std::fs::symlink_metadata(file_path)?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(CoreError::SecurityViolation(
            "PluginLoader 文件必须为普通文件，已拒绝符号链接".into(),
        ));
    }
    if meta.len() < min_bytes {
        return Err(CoreError::SecurityViolation(format!(
            "PluginLoader 文件体积异常过小（{} 字节），可能下载不完整",
            meta.len()
        )));
    }

    let mut file = File::open(file_path)?;
    let mut header = [0u8; 20];
    file.read_exact(&mut header).map_err(|_| {
        CoreError::SecurityViolation("PluginLoader 文件过小，不是有效的 ELF64 可执行文件".into())
    })?;

    let is_elf64_x86_64 = header[0..4] == [0x7F, b'E', b'L', b'F']
        && header[4] == 2
        && header[5] == 1
        && header[18] == 0x3E
        && header[19] == 0x00;
    if !is_elf64_x86_64 {
        return Err(CoreError::SecurityViolation(
            "PluginLoader 文件头校验失败（不是有效的 Linux x86_64 ELF64 二进制）".into(),
        ));
    }

    let mut hasher = Sha256::new();
    hasher.update(&header);
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest: [u8; 32] = hasher.finalize().into();

    if !bool::from(digest.ct_eq(expected_sha256)) {
        return Err(CoreError::SecurityViolation(format!(
            "PluginLoader SHA-256 校验失败！预期={}，实际={}",
            encode_hex(expected_sha256),
            encode_hex(&digest)
        )));
    }

    Ok(encode_hex(&digest))
}

/// Verify a production `PluginLoader` binary (>= 1 MiB, ELF64 x86_64, constant-time SHA-256).
pub fn verify_elf64_x86_64_and_sha256(
    file_path: &Path,
    expected_sha256: &[u8; 32],
) -> CoreResult<String> {
    verify_elf64_x86_64_and_sha256_min_size(file_path, expected_sha256, 1024 * 1024)
}

fn match_installed_plugin_by_hint<'a>(
    hint: &str,
    installed: &'a [InstalledDeckyPlugin],
) -> Option<&'a InstalledDeckyPlugin> {
    let clean = hint.trim().replace("%20", " ");
    if clean.is_empty() {
        return None;
    }
    let norm = normalize_plugin_match_key(&clean);
    installed.iter().find(|p| {
        p.dir_name.eq_ignore_ascii_case(&clean)
            || p.name.eq_ignore_ascii_case(&clean)
            || (!norm.is_empty()
                && (normalize_plugin_match_key(&p.dir_name) == norm
                    || normalize_plugin_match_key(&p.name) == norm))
    })
}

fn truncate_sample_line(line: &str, max_chars: usize) -> String {
    let trimmed = line.trim();
    if trimmed.chars().count() <= max_chars {
        trimmed.to_string()
    } else {
        let mut s: String = trimmed.chars().take(max_chars).collect();
        s.push('…');
        s
    }
}

/// Parse recent `journalctl -u plugin_loader.service` output for crash loops,
/// Decky Loader startup version, and backend failing plugins.
pub fn parse_decky_journal_forensics(
    journal_text: &str,
    installed_plugins: &[InstalledDeckyPlugin],
) -> (bool, Option<String>, Vec<DeckyCulpritPlugin>) {
    let mut crash_loop = false;
    let mut inject_failures = 0usize;
    let mut detected_version: Option<String> = None;
    let mut culprits: Vec<DeckyCulpritPlugin> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    let mut push_culprit = |raw_name: &str, reason: &str, line: &str| {
        let cleaned = raw_name
            .trim()
            .trim_matches(|c: char| matches!(c, '\'' | '"' | '!' | '.' | ':' | '(' | ')'));
        if cleaned.is_empty() {
            return;
        }
        let (dir_name, disp_name) =
            if let Some(inst) = match_installed_plugin_by_hint(cleaned, installed_plugins) {
                (inst.dir_name.clone(), inst.name.clone())
            } else {
                (cleaned.to_string(), cleaned.to_string())
            };
        let key = dir_name.to_ascii_lowercase();
        if seen.insert(key) {
            culprits.push(DeckyCulpritPlugin {
                dir_name,
                name: disp_name,
                source: "journalctl".into(),
                reason: reason.into(),
                sample_line: truncate_sample_line(line, 180),
            });
        }
    };

    for line in journal_text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let lower = trimmed.to_ascii_lowercase();

        if lower.contains("webhelper crashed within a minute")
            || lower.contains("crash loop has been detected")
        {
            crash_loop = true;
        }
        if let Some(pos) = lower.find("crash count:") {
            let num_str: String = lower[pos + 12..]
                .trim_start()
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            if num_str.parse::<u32>().unwrap_or(0) >= 3 {
                crash_loop = true;
            }
        }
        if lower.contains("failed to inject javascript") {
            inject_failures += 1;
            if inject_failures >= 3 {
                crash_loop = true;
            }
        }

        // Extract `Starting Decky version v3.3.1`
        if let Some(idx) = trimmed.find("Starting Decky version ") {
            let ver_tok = trimmed[idx + "Starting Decky version ".len()..]
                .split_whitespace()
                .next()
                .unwrap_or("")
                .trim_matches(|c: char| matches!(c, ',' | ';' | ')'));
            if !ver_tok.is_empty() {
                detected_version = Some(ver_tok.to_string());
            }
        }

        // Pattern 1: `Failed to start <Name> (v<ver>)!` or `Failed to start <Name>!`
        if let Some(idx) = trimmed.find("Failed to start ") {
            let rest = &trimmed[idx + "Failed to start ".len()..];
            let candidate = rest
                .split(" (")
                .next()
                .unwrap_or(rest)
                .trim_end_matches('!')
                .trim();
            push_culprit(candidate, "插件后端启动失败（Decky 日志报错）", trimmed);
        }

        // Pattern 2: `Loop exited for <Name>`
        if let Some(idx) = trimmed.find("Loop exited for ") {
            let rest = &trimmed[idx + "Loop exited for ".len()..];
            let candidate = rest.split(['!', '\n', ':']).next().unwrap_or(rest).trim();
            push_culprit(candidate, "插件后台事件循环异常退出", trimmed);
        }

        // Pattern 3: `Could not load .../plugins/<dir>/main.py`
        if trimmed.contains("Could not load") || trimmed.contains("Error loading") {
            if let Some(pidx) = trimmed.find("/plugins/") {
                let after = &trimmed[pidx + "/plugins/".len()..];
                if let Some(dir_seg) = after.split('/').next() {
                    push_culprit(dir_seg, "加载插件后端 main.py 失败", trimmed);
                }
            }
        }
    }

    (crash_loop, detected_version, culprits)
}

fn extract_plugin_slug_from_url_line(line: &str) -> Option<String> {
    for needle in [":1337/plugins/", "decky://decky/plugin/"] {
        if let Some(idx) = line.find(needle) {
            let after = &line[idx + needle.len()..];
            let slug = after
                .split(['/', '?', '#', '"', '\'', ' ', ')', ']'])
                .next()
                .unwrap_or("")
                .trim();
            if !slug.is_empty() {
                return Some(slug.replace("%20", " "));
            }
        }
    }
    None
}

/// Scan the tail of `~/.local/share/Steam/logs/webhelper.txt` for frontend React/JS errors
/// tied to a specific Decky plugin URL (`127.0.0.1:1337/plugins/<name>/` or `decky://decky/plugin/<name>/`).
pub fn parse_webhelper_plugin_crashes(
    webhelper_tail: &str,
    installed_plugins: &[InstalledDeckyPlugin],
) -> Vec<DeckyCulpritPlugin> {
    let lines: Vec<&str> = webhelper_tail.lines().collect();
    let is_error_line = |s: &str| -> bool {
        let l = s.to_ascii_lowercase();
        l.contains("minified react error")
            || l.contains("typeerror")
            || l.contains("referenceerror")
            || l.contains("errorboundary")
            || l.contains("uncaught")
            || l.contains("something went wrong")
            || l.contains("chunkloaderror")
    };

    let mut culprits = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    for (idx, line) in lines.iter().enumerate() {
        let Some(slug) = extract_plugin_slug_from_url_line(line) else {
            continue;
        };
        let win_start = idx.saturating_sub(3);
        let win_end = (idx + 4).min(lines.len());
        let has_nearby_error = lines[win_start..win_end].iter().any(|l| is_error_line(l));
        if !has_nearby_error {
            continue;
        }
        let (dir_name, name) =
            if let Some(inst) = match_installed_plugin_by_hint(&slug, installed_plugins) {
                (inst.dir_name.clone(), inst.name.clone())
            } else {
                (slug.clone(), slug.clone())
            };
        if seen.insert(dir_name.to_ascii_lowercase()) {
            culprits.push(DeckyCulpritPlugin {
                dir_name,
                name,
                source: "webhelper".into(),
                reason: "Steam 界面前端渲染崩溃（webhelper 日志指向此插件）".into(),
                sample_line: truncate_sample_line(line, 180),
            });
        }
    }

    culprits
}

/// Scan the tail of a per-plugin log file (`~/homebrew/logs/<dir>/*.log`) for fatal Python exceptions.
pub fn parse_plugin_log_errors(
    dir_name: &str,
    plugin_name: &str,
    log_tail: &str,
) -> Option<DeckyCulpritPlugin> {
    let mut matched_line: Option<&str> = None;
    let mut reason = "插件日志记录到异常错误";

    for line in log_tail.lines().rev() {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        if t.contains("PermissionError") {
            matched_line = Some(t);
            reason = "插件读写配置/日志权限受阻（PermissionError）";
            break;
        }
        if t.contains("ModuleNotFoundError") || t.contains("ImportError") {
            matched_line = Some(t);
            reason = "插件 Python 依赖缺失或与新版系统不兼容";
            break;
        }
        if t.contains("Traceback (most recent call last):")
            || t.contains("[CRITICAL]")
            || t.contains("[ERROR]")
        {
            matched_line = Some(t);
            reason = "插件近期运行日志出现严重报错（Traceback / ERROR）";
            break;
        }
    }

    matched_line.map(|line| DeckyCulpritPlugin {
        dir_name: dir_name.to_string(),
        name: plugin_name.to_string(),
        source: "plugin_log".into(),
        reason: reason.into(),
        sample_line: truncate_sample_line(line, 180),
    })
}

#[cfg(target_os = "linux")]
fn read_file_tail_utf8(path: &Path, max_bytes: usize) -> Option<String> {
    use std::io::{Seek, SeekFrom};

    let meta = std::fs::symlink_metadata(path).ok()?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return None;
    }
    let len = meta.len();
    let mut f = File::open(path).ok()?;
    if len > max_bytes as u64 {
        let _ = f.seek(SeekFrom::End(-(max_bytes as i64)));
    }
    let mut buf = Vec::with_capacity((len as usize).min(max_bytes));
    let _ = f.read_to_end(&mut buf);
    Some(String::from_utf8_lossy(&buf).into_owned())
}

#[cfg(target_os = "linux")]
fn scan_recent_plugin_log_culprits(
    homebrew_dir: &Path,
    installed_plugins: &[InstalledDeckyPlugin],
) -> Vec<DeckyCulpritPlugin> {
    let logs_root = homebrew_dir.join("logs");
    if !logs_root.is_dir() {
        return Vec::new();
    }
    let cutoff = std::time::SystemTime::now()
        .checked_sub(std::time::Duration::from_secs(48 * 3600))
        .unwrap_or(std::time::UNIX_EPOCH);

    let mut out = Vec::new();
    for plugin in installed_plugins.iter().filter(|p| p.enabled) {
        let p_log_dir = logs_root.join(&plugin.dir_name);
        let Ok(entries) = std::fs::read_dir(&p_log_dir) else {
            continue;
        };
        let mut newest: Option<(std::time::SystemTime, PathBuf)> = None;
        for entry in entries.flatten() {
            let p = entry.path();
            let fname = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if !fname.ends_with(".log") {
                continue;
            }
            if let Ok(m) = std::fs::symlink_metadata(&p) {
                if !m.file_type().is_symlink() && m.is_file() {
                    if let Ok(mt) = m.modified() {
                        if mt >= cutoff
                            && newest.as_ref().map(|(best, _)| mt > *best).unwrap_or(true)
                        {
                            newest = Some((mt, p));
                        }
                    }
                }
            }
        }
        if let Some((_, log_path)) = newest {
            if let Some(tail) = read_file_tail_utf8(&log_path, 64 * 1024) {
                if let Some(culprit) =
                    parse_plugin_log_errors(&plugin.dir_name, &plugin.name, &tail)
                {
                    out.push(culprit);
                }
            }
        }
    }
    out
}

fn read_safe_mode_manifest(homebrew_dir: &Path) -> Option<SafeModeManifest> {
    let path = homebrew_dir
        .join("plugins_disabled")
        .join(DECKY_SAFEMODE_MANIFEST_FILE);
    let meta = std::fs::symlink_metadata(&path).ok()?;
    if meta.file_type().is_symlink() || !meta.is_file() || meta.len() > 64 * 1024 {
        return None;
    }
    let raw = std::fs::read_to_string(&path).ok()?;
    let manifest: SafeModeManifest = serde_json::from_str(&raw).ok()?;
    if manifest.disabled_dirs.is_empty() {
        return None;
    }
    Some(manifest)
}

#[derive(Debug)]
enum DeckyRestartIssue {
    Repair(String),
    Reinstall(String),
    Blocked(String),
}

impl DeckyRestartIssue {
    fn plan(&self) -> (&'static str, String) {
        match self {
            Self::Repair(reason) => ("repair", format!(
                "{reason}。请到「游戏模式与插件 → 找回小插头」选择「离线修复服务与 CEF」。"
            )),
            Self::Reinstall(reason) => ("stable", format!(
                "{reason}。请到「游戏模式与插件 → 找回小插头」安装校验过的 Decky 正式版，保留已有插件。"
            )),
            Self::Blocked(reason) => ("blocked", format!(
                "{reason}。无法安全自动修复，请先核实该路径的类型和访问权限，再重新检测。"
            )),
        }
    }
}

#[cfg(any(target_os = "linux", test))]
fn decky_services_issue(uid: u32, gid: u32, mode: u32) -> Option<String> {
    if uid == 0 && gid == 0 && mode & 0o022 == 0 {
        return None;
    }
    Some(format!(
        "~/homebrew/services 当前属主和属组为 {uid}:{gid}，权限为 {:04o}，需要 root:root 且组和其他用户不可写",
        mode & 0o7777
    ))
}

#[cfg(any(target_os = "linux", test))]
fn decky_loader_issue(
    services_issue: Option<String>,
    reusable: bool,
    executable: bool,
) -> Option<DeckyRestartIssue> {
    // The official installer can leave services owned by deck, while PluginLoader
    // itself is root-owned. Only an explicit repair may normalize that directory.
    if !reusable {
        let reason = "PluginLoader 未通过属主、写入权限、硬链接数或 ELF 格式检查";
        return Some(DeckyRestartIssue::Reinstall(match services_issue {
            Some(dir) => format!("{dir}。{reason}"),
            None => reason.into(),
        }));
    }
    if let Some(reason) = services_issue {
        return Some(DeckyRestartIssue::Repair(reason));
    }
    (!executable).then(|| DeckyRestartIssue::Repair("PluginLoader 缺少执行权限".into()))
}

#[cfg(any(target_os = "linux", test))]
fn decky_exec_matches(text: &str, home: &Path, real_home: &Path) -> bool {
    let allowed = [home, real_home].map(|dir| format!("{}/homebrew/services/PluginLoader", dir.display()));
    let mut found = false;
    for line in text.lines().map(str::trim) {
        if let Some(exec) = line.strip_prefix("ExecStart=") {
            if !allowed.iter().any(|path| path == exec.trim()) {
                return false;
            }
            found = true;
        }
    }
    found
}

/// Read-only user-facing preflight. The privileged helpers independently recheck
/// the descriptors before committing the plugin and again before service startup.
#[cfg(target_os = "linux")]
fn decky_restart_issue(home: &Path, unit: &Path) -> Option<DeckyRestartIssue> {
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
    use self::DeckyRestartIssue::{Blocked, Reinstall, Repair};

    let hb = home.join("homebrew");
    let services = hb.join("services");
    let loader = services.join("PluginLoader");
    let mut missing = None;
    let mut services_issue = None;
    for (path, label) in [
        (home, "用户主目录"),
        (hb.as_path(), "~/homebrew"),
        (services.as_path(), "~/homebrew/services"),
    ] {
        match std::fs::symlink_metadata(path) {
            Ok(m) if !m.is_dir() => return Some(Blocked(format!("{label} 是符号链接或非常规目录"))),
            Ok(m) => {
                if path == services.as_path() {
                    services_issue = decky_services_issue(m.uid(), m.gid(), m.mode());
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && path != home => {
                missing = Some(Reinstall(format!("未找到 {label} 目录")));
                break;
            }
            Err(_) => return Some(Blocked(format!("无法检查 {label}"))),
        }
    }

    // Do not suggest either installer for an unexpected unit symlink. The
    // masking symlink to /dev/null is handled explicitly by both repair paths.
    let unit_issue = match std::fs::symlink_metadata(unit) {
        Ok(m) if m.file_type().is_symlink() => {
            if std::fs::read_link(unit).ok().as_deref() != Some(Path::new("/dev/null")) {
                return Some(Blocked("plugin_loader.service 指向了异常的符号链接".into()));
            }
            Some(Repair("Decky 服务已被系统屏蔽".into()))
        }
        Ok(m) if !m.is_file() => return Some(Blocked("plugin_loader.service 不是普通文件".into())),
        Ok(m) if m.uid() != 0 || m.mode() & 0o022 != 0 => {
            Some(Repair("plugin_loader.service 未归 root 所有或允许组和其他用户写入".into()))
        }
        Ok(_) => {
            let mut text = String::new();
            let read = File::options()
                .read(true)
                .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
                .open(unit)
                .and_then(|file| file.take(65537).read_to_string(&mut text));
            let real_home = home.canonicalize().unwrap_or_else(|_| home.to_path_buf());
            if !matches!(read, Ok(0..=65536)) || !decky_exec_matches(&text, home, &real_home) {
                Some(Repair("无法验证 plugin_loader.service 的启动路径".into()))
            } else {
                None
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            Some(Repair("未找到 plugin_loader.service".into()))
        }
        Err(_) => return Some(Blocked("无法检查 plugin_loader.service".into())),
    };
    if missing.is_some() {
        return missing;
    }
    let executable = match std::fs::symlink_metadata(&loader) {
        Ok(m) if m.is_file() => m.mode() & 0o111 != 0,
        Ok(_) => return Some(Blocked("PluginLoader 是符号链接或非常规文件".into())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Some(Reinstall("未找到 Decky 主程序 PluginLoader".into()));
        }
        Err(_) => return Some(Blocked("无法检查 ~/homebrew/services/PluginLoader".into())),
    };
    decky_loader_issue(services_issue, decky_loader_safe_to_reuse(&loader), executable).or(unit_issue)
}

#[cfg(not(target_os = "linux"))]
fn decky_restart_issue(_home: &Path, _unit: &Path) -> Option<DeckyRestartIssue> {
    None
}

pub fn decky_restart_blocker(home: &Path, unit: &Path) -> Option<String> {
    decky_restart_issue(home, unit).map(|issue| issue.plan().1)
}

#[cfg(target_os = "linux")]
fn require_decky_restart_ready(home: &Path) -> CoreResult<()> {
    if let Some(reason) = decky_restart_blocker(home, Path::new(DECKY_SYSTEMD_UNIT_PATH)) {
        return Err(CoreError::SecurityViolation(reason));
    }
    Ok(())
}

/// Distinguish a missing QAM entry from a broken plugin. A listening backend
/// alone cannot tell us whether Steam actually rendered the plug icon.
fn decky_icon_plan(
    r: &DeckyRecoveryReport,
    restart_issue: Option<&DeckyRestartIssue>,
) -> (&'static str, String) {
    if let Some(issue @ DeckyRestartIssue::Blocked(_)) = restart_issue {
        return issue.plan();
    }
    if let Some(conflict) = r.port_8080_conflict.as_ref().or(r.port_1337_conflict.as_ref()) {
        return ("ports", format!("{}。请先为占用程序更换端口，再重新检测。", conflict));
    }
    if let Some(issue) = restart_issue {
        return issue.plan();
    }
    if !r.loader_binary_valid {
        let why = if !r.loader_binary_exists {
            "未找到 Decky 主程序"
        } else {
            "主程序的文件格式或权限不符合安全要求"
        };
        return ("stable", format!("{}。建议下载校验后的正式版，原有插件无需逐个重装。", why));
    }
    if !r.unit_exists || r.unit_masked || !r.unit_enabled || !r.unit_active || !r.permissions_ok {
        return ("repair", "主程序仍在。可离线重建服务、自启和 Steam 注入开关，并修正目录权限。".into());
    }
    if !r.cef_enabled {
        return ("cef", "Steam 的 CEF 注入开关已关闭。恢复开关后，请完全重启 Steam。".into());
    }
    if r.crash_loop_detected && !r.safe_mode_active && r.retained_plugin_count > 0 {
        return ("safe_mode", "日志显示界面反复崩溃。可以暂时停用插件，确认小插头恢复后再退出安全模式。".into());
    }
    if r.backend_listening == Some(false) {
        return ("repair", "服务已启动，但没有检测到 Decky 后台监听 1337 端口。可先重建并重启服务。".into());
    }
    if r.safe_mode_active {
        return ("restore", "当前处于安全模式。确认游戏模式不再报错后，可恢复进入安全模式前启用的插件。".into());
    }
    ("verify", "服务和注入开关已就绪。请完全重启 Steam，回到游戏模式按「…」确认小插头。仍未出现时可重装正式版。".into())
}

fn decky_backend_listening(ss: &str) -> bool {
    parse_ss_listening(ss).iter().any(|p| {
        p.proto.starts_with("tcp") && p.port == 1337
            && (p.is_loopback || matches!(p.local_addr.as_str(), "*" | "0.0.0.0" | "::"))
    })
}

#[cfg(target_os = "linux")]
fn decky_sockets() -> Option<String> {
    let mut cmd = host_command("ss");
    cmd.arg("-tulpnH");
    crate::core::host_cmd::run_command_with_timeout(cmd, std::time::Duration::from_secs(2))
        .ok().filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
}

#[cfg(target_os = "linux")]
fn decky_loader_safe_to_reuse(loader: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    std::fs::symlink_metadata(loader)
        .is_ok_and(|m| m.is_file() && m.uid() == 0 && m.nlink() == 1 && m.mode() & 0o022 == 0)
        && crate::core::runtime_download::validate_elf64_x86_64_file(
            loader, 1024 * 1024, 256 * 1024 * 1024,
        ).is_ok()
}

fn loader_version(raw: &str) -> Option<semver::Version> {
    let mut version = semver::Version::parse(raw.trim().trim_start_matches(['v', 'V'])).ok()?;
    // Decky publishes "pre2", "pre10", etc. Compare their counters numerically.
    if let Some(n) = version.pre.as_str().strip_prefix("pre").and_then(|s| s.parse::<u32>().ok()) {
        version.pre = semver::Prerelease::new(&format!("pre.{n}")).ok()?;
    }
    version.build = semver::BuildMetadata::EMPTY;
    Some(version)
}

fn freshest_stable(
    gc: Option<&DeckyLoaderMirrors>,
    gh: Option<&DeckyLoaderMirrors>,
) -> Option<DeckyLoaderMirrors> {
    let stable = |m: Option<&DeckyLoaderMirrors>| {
        let ver = loader_version(&m?.stable.as_ref()?.version)?;
        ver.pre.is_empty().then_some(ver)
    };
    match stable(gc).cmp(&stable(gh)) {
        std::cmp::Ordering::Greater => gc.cloned(),
        std::cmp::Ordering::Less => gh.cloned(),
        std::cmp::Ordering::Equal => None,
    }
}

fn needs_module_upgrade(module_ui: bool, installed: Option<&str>) -> bool {
    module_ui && !installed.and_then(loader_version).is_some_and(|v| v >= semver::Version::new(4, 0, 0))
}

fn check_loader_target(
    channel: &str,
    release: &DeckyLoaderReleaseInfo,
    expected: Option<&str>,
    installed: Option<&str>,
    module_ui: bool,
) -> CoreResult<()> {
    let target = release.version.trim();
    if expected.is_some_and(|expected| expected.trim() != target) {
        return Err(CoreError::InvalidInput("镜像版本已变化，请联网复检并确认目标版本。".into()));
    }
    let version = loader_version(target).ok_or_else(|| CoreError::InvalidInput(
        "无法识别 Decky 镜像版本，请刷新插件目录。".into()
    ))?;
    if (channel == "stable") != version.pre.is_empty() {
        return Err(CoreError::InvalidInput("镜像版本与所选 Decky 频道不一致，未安装。".into()));
    }
    if needs_module_upgrade(module_ui, Some(target)) {
        return Err(CoreError::InvalidInput(
            "新版 Steam 界面需要 Decky 4.0.0 或更新版本，请联网刷新正式版镜像。".into()
        ));
    }
    if installed.and_then(loader_version).is_some_and(|current| version < current) {
        return Err(CoreError::InvalidInput(format!(
            "镜像 {target} 早于本机已安装的 Decky，已阻止降级。请刷新插件目录。"
        )));
    }
    // Identical to the upstream x86_64 release used in the hardware check.
    if version == semver::Version::new(4, 0, 0)
        && !release.sha256.eq_ignore_ascii_case("e8f10df8b2f7e213c70edf64567575bcffffe361518b03b5b023f1e9688560b5")
    {
        return Err(CoreError::SecurityViolation("Decky 4.0.0 镜像与官方 x86_64 校验值不符。".into()));
    }
    Ok(())
}

/// The icon repair path and its post-check never wait for the remote catalog.
pub fn diagnose_decky_recovery(mirrors: Option<(&str, &str)>) -> DeckyRecoveryReport {
    let checked_at = Utc::now().to_rfc3339();
    let home = resolve_home_dir();
    let homebrew_dir = home.join("homebrew");
    let loader_bin = homebrew_dir.join("services").join("PluginLoader");
    let restart_issue = decky_restart_issue(&home, Path::new(DECKY_SYSTEMD_UNIT_PATH));
    let cef_enabled = check_cef_marker_exists(&home);
    let installed_plugins = scan_decky_plugins_in_homebrew(&homebrew_dir);

    let loader_json_raw =
        std::fs::read_to_string(homebrew_dir.join("settings/loader.json")).unwrap_or_default();
    let (loader_branch, loader_disabled_plugins) = parse_loader_json_state(&loader_json_raw);

    let mut installed_loader_version =
        std::fs::read_to_string(homebrew_dir.join("services/.loader.version"))
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

    let steam_beta_channel = std::fs::read_to_string(home.join(".local/share/Steam/package/beta"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let safe_mode_manifest = read_safe_mode_manifest(&homebrew_dir);
    let safe_mode_active = safe_mode_manifest.is_some();
    let safe_mode_saved_count = safe_mode_manifest
        .as_ref()
        .map(|m| m.disabled_dirs.len())
        .unwrap_or(0);

    let catalog = mirrors.map(|(repo, token)| fetch_plugin_catalog(repo, token)).unwrap_or_default();
    let catalog_available = catalog.selected_source.is_some();
    #[cfg(target_os = "linux")]
    let sockets = decky_sockets();
    #[cfg(not(target_os = "linux"))]
    let sockets: Option<String> = None;
    let backend_listening = sockets.as_deref().map(decky_backend_listening);
    #[cfg(target_os = "linux")]
    let loader_binary_valid = !matches!(
        &restart_issue,
        Some(DeckyRestartIssue::Reinstall(_) | DeckyRestartIssue::Blocked(_))
    );
    #[cfg(not(target_os = "linux"))]
    let loader_binary_valid = false;
    let outdated_plugin_ids: Vec<String> = catalog
        .plugins
        .iter()
        .filter(|p| p.installed && p.update_available)
        .map(|p| p.id.clone())
        .collect();
    let outdated_plugins_count = outdated_plugin_ids.len();

    let mirrored_stable_version = catalog
        .decky_loader
        .as_ref()
        .and_then(|d| d.stable.as_ref())
        .map(|r| r.version.clone())
        .filter(|s| !s.is_empty());
    let mirrored_prerelease_version = catalog
        .decky_loader
        .as_ref()
        .and_then(|d| d.prerelease.as_ref())
        .map(|r| r.version.clone())
        .filter(|s| !s.is_empty());

    #[cfg(target_os = "linux")]
    let (
        unit_exists,
        unit_masked,
        unit_enabled,
        unit_active,
        legacy_user_unit_exists,
        loader_binary_exists,
        loader_binary_root_owned,
        atomic_keep_exists,
        permission_issues,
        port_8080_conflict,
        port_1337_conflict,
        steamos_channel,
        journal_text,
        webhelper_tail,
        plugin_log_culprits,
    ) = {
        use std::os::unix::fs::MetadataExt;

        let unit_path = Path::new(DECKY_SYSTEMD_UNIT_PATH);
        let unit_meta = std::fs::symlink_metadata(unit_path).ok();
        let unit_masked = unit_meta
            .as_ref()
            .map(|m| {
                m.file_type().is_symlink()
                    && std::fs::read_link(unit_path)
                        .map(|t| t == Path::new("/dev/null"))
                        .unwrap_or(false)
            })
            .unwrap_or(false);
        let unit_exists = unit_meta
            .as_ref()
            .map(|m| !m.file_type().is_symlink() && m.is_file())
            .unwrap_or(false);
        let unit_active = is_systemd_unit_active("plugin_loader.service");
        let unit_enabled = is_systemd_unit_enabled("plugin_loader.service");
        let legacy_user_unit_exists = home
            .join(".config/systemd/user/plugin_loader.service")
            .exists();

        let loader_meta = std::fs::symlink_metadata(&loader_bin).ok();
        let loader_binary_exists = loader_meta
            .as_ref()
            .map(|m| !m.file_type().is_symlink() && m.is_file())
            .unwrap_or(false);
        let loader_binary_root_owned = loader_meta
            .as_ref()
            .map(|m| !m.file_type().is_symlink() && m.is_file() && m.uid() == 0)
            .unwrap_or(false);

        let atomic_keep_exists = std::fs::symlink_metadata(STEAMOS_ATOMIC_DECKY_LOADER_KEEP_PATH)
            .map(|m| !m.file_type().is_symlink() && m.is_file())
            .unwrap_or(false);

        let cur_uid = unsafe { libc::getuid() };
        let mut perm_issues = Vec::new();
        if let Ok(hm) = std::fs::symlink_metadata(&homebrew_dir) {
            if hm.file_type().is_symlink() {
                perm_issues.push("~/homebrew 目录为符号链接，存在安全或权限异常".into());
            } else if hm.is_dir() && hm.uid() != cur_uid {
                perm_issues.push(format!(
                    "~/homebrew 目录归属异常（uid={}，应为当前用户）",
                    hm.uid()
                ));
            }
        }
        if let Some(issue) = &restart_issue {
            perm_issues.push(issue.plan().1);
        }
        for sub in ["settings", "data", "logs"] {
            let p = homebrew_dir.join(sub);
            if let Ok(m) = std::fs::symlink_metadata(&p) {
                if m.file_type().is_symlink() {
                    perm_issues.push(format!("~/homebrew/{} 目录为符号链接，存在权限或安全异常", sub));
                } else if m.is_dir() && m.uid() != cur_uid {
                    perm_issues.push(format!(
                        "~/homebrew/{} 目录归属异常（uid={}，应为当前用户）",
                        sub,
                        m.uid()
                    ));
                }
            }
        }

        let p8080 = sockets.as_deref().and_then(parse_ss_port_8080_conflict);
        let p1337 = sockets.as_deref().and_then(|ss| parse_ss_port_1337_conflict(ss, unit_active));

        let os_branch = host_command("steamos-select-branch")
            .arg("-c")
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .filter(|s| !s.is_empty());

        let journal = host_command("journalctl")
            .args([
                "-u",
                "plugin_loader.service",
                "-b",
                "-n",
                "250",
                "--no-pager",
                "-o",
                "short-iso",
            ])
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
            .unwrap_or_default();

        let webhelper =
            read_file_tail_utf8(&home.join(".local/share/Steam/logs/webhelper.txt"), 64 * 1024)
                .unwrap_or_default();
        let plog_culprits = scan_recent_plugin_log_culprits(&homebrew_dir, &installed_plugins);

        (
            unit_exists,
            unit_masked,
            unit_enabled,
            unit_active,
            legacy_user_unit_exists,
            loader_binary_exists,
            loader_binary_root_owned,
            atomic_keep_exists,
            perm_issues,
            p8080,
            p1337,
            os_branch,
            journal,
            webhelper,
            plog_culprits,
        )
    };

    #[cfg(not(target_os = "linux"))]
    let (
        unit_exists,
        unit_masked,
        unit_enabled,
        unit_active,
        legacy_user_unit_exists,
        loader_binary_exists,
        loader_binary_root_owned,
        atomic_keep_exists,
        permission_issues,
        port_8080_conflict,
        port_1337_conflict,
        steamos_channel,
        journal_text,
        webhelper_tail,
        plugin_log_culprits,
    ) = (
        false,
        false,
        false,
        false,
        false,
        loader_bin.is_file(),
        false,
        false,
        Vec::<String>::new(),
        None,
        None,
        None,
        String::new(),
        String::new(),
        Vec::<DeckyCulpritPlugin>::new(),
    );

    let (crash_loop_detected, journal_ver, journal_culprits) =
        parse_decky_journal_forensics(&journal_text, &installed_plugins);
    if installed_loader_version.is_none() {
        installed_loader_version = journal_ver;
    }
    let webhelper_culprits = parse_webhelper_plugin_crashes(&webhelper_tail, &installed_plugins);

    // Merge & deduplicate suspected culprit plugins from all forensics sources
    let mut culprit_plugins = Vec::new();
    let mut seen_culprits: HashSet<String> = HashSet::new();
    for item in webhelper_culprits
        .into_iter()
        .chain(journal_culprits.into_iter())
        .chain(plugin_log_culprits.into_iter())
    {
        if seen_culprits.insert(item.dir_name.to_ascii_lowercase()) {
            culprit_plugins.push(item);
        }
    }
    // Manual exclusions are not crash evidence.
    culprit_plugins.retain(|item| !loader_disabled_plugins.contains(&item.name));

    let module_ui = decky_diagnostics::module_ui_in(&home).unwrap_or(false);
    let needs_upgrade = needs_module_upgrade(module_ui, installed_loader_version.as_deref());
    let target_mirror_ver = if !needs_upgrade && loader_branch.as_deref() == Some("prerelease") {
        mirrored_prerelease_version
            .as_deref()
            .or(mirrored_stable_version.as_deref())
    } else {
        mirrored_stable_version.as_deref()
    };
    let loader_update_available = installed_loader_version.as_deref().and_then(loader_version)
        .zip(target_mirror_ver.and_then(loader_version))
        .is_some_and(|(cur, latest)| latest > cur && (!module_ui || latest.major >= 4));

    let permissions_ok = permission_issues.is_empty();
    let mut checks = Vec::with_capacity(7);
    let mut recommended_actions = Vec::new();

    // Check 1: Systemd Service & Ports
    if let Some(DeckyRestartIssue::Blocked(reason)) = &restart_issue {
        checks.push(SteamCheckItem {
            id: "decky_service".into(),
            title: "Decky 后台服务".into(),
            status: "error".into(),
            summary: "Decky 服务路径异常，已阻止自动修改".into(),
            detail: reason.clone(),
        });
        recommended_actions.push("请先核实 Decky 服务文件与目录，处理异常路径后再检测。".into());
    } else if !loader_binary_valid {
        checks.push(SteamCheckItem {
            id: "decky_service".into(),
            title: "Decky 后台服务".into(),
            status: "error".into(),
            summary: "Decky Loader 主程序缺失或未通过安全检查".into(),
            detail: "可通过国内镜像安装正式版，无需删除已有插件与配置。".into(),
        });
        recommended_actions.push("点击「一键安装/恢复 Decky（正式版）」通过国内镜像部署 Decky Loader".into());
    } else if !unit_exists || unit_masked || !unit_active || !unit_enabled {
        let reason = if unit_masked {
            "Decky 服务被系统屏蔽 (masked)"
        } else if !unit_exists {
            "未找到 Decky 后台服务文件"
        } else if !unit_active {
            "Decky 后台服务当前未运行"
        } else {
            "Decky 后台服务未设置开机自启"
        };
        checks.push(SteamCheckItem {
            id: "decky_service".into(),
            title: "Decky 后台服务".into(),
            status: "error".into(),
            summary: reason.into(),
            detail: format!(
                "unit={} · active={} · enabled={} · masked={}{}",
                unit_exists,
                unit_active,
                unit_enabled,
                unit_masked,
                if legacy_user_unit_exists {
                    " · 检测到旧版用户级 unit 残留"
                } else {
                    ""
                }
            ),
        });
        if loader_binary_exists && loader_binary_root_owned {
            recommended_actions
                .push("点击「离线修复服务与 CEF」重建服务与 SteamOS 保留清单".into());
        } else {
            recommended_actions.push("点击「一键无损修复/升级 Decky（正式版）」重建主程序与服务".into());
        }
    } else if port_8080_conflict.is_some() || port_1337_conflict.is_some() {
        let msg = port_8080_conflict
            .clone()
            .or_else(|| port_1337_conflict.clone())
            .unwrap_or_default();
        checks.push(SteamCheckItem {
            id: "decky_service".into(),
            title: "Decky 后台服务".into(),
            status: "error".into(),
            summary: format!("端口被其他程序抢占：{}", msg),
            detail: "Steam CEF 依赖 8080 端口，Decky 依赖 1337 端口，端口冲突会导致插件图标消失。".into(),
        });
        recommended_actions.push(format!("关闭或修改占用端口的进程：{}", msg));
    } else if backend_listening != Some(true) {
        checks.push(SteamCheckItem {
            id: "decky_service".into(),
            title: "Decky 后台服务".into(),
            status: "warn".into(),
            summary: if backend_listening.is_none() {
                "服务已运行，无法读取端口状态"
            } else {
                "服务已运行，尚未检测到 1337 端口监听"
            }.into(),
            detail: "稍候重新检测，仍无监听时检查服务日志与插件崩溃记录。".into(),
        });
    } else {
        checks.push(SteamCheckItem {
            id: "decky_service".into(),
            title: "Decky 后台服务".into(),
            status: "ok".into(),
            summary: "plugin_loader.service 正常运行且已开机自启".into(),
            detail: "未检测到 8080 / 1337 端口冲突。".into(),
        });
    }

    // Check 2: CEF Marker
    if cef_enabled {
        checks.push(SteamCheckItem {
            id: "decky_cef".into(),
            title: "游戏模式注入开关 (CEF)".into(),
            status: "ok".into(),
            summary: "已开启 .cef-enable-remote-debugging".into(),
            detail: "开关文件已就绪。重启 Steam 后，请在游戏模式下按「…」检查小插头。".into(),
        });
    } else {
        checks.push(SteamCheckItem {
            id: "decky_cef".into(),
            title: "游戏模式注入开关 (CEF)".into(),
            status: "error".into(),
            summary: "缺少 .cef-enable-remote-debugging 标记（插件图标会消失）".into(),
            detail: "Steam 客户端重置后可能丢失该文件，恢复开关后需完全重启 Steam。".into(),
        });
        recommended_actions.push("重建 Steam CEF 远程调试标记文件以恢复插件图标".into());
    }

    // Check 3: Decky Core Version & Steam Channel
    let is_steam_beta = steam_beta_channel
        .as_deref()
        .map(|s| !matches!(s.to_ascii_lowercase().as_str(), "" | "public" | "stable" | "steamdeck_stable"))
        .unwrap_or(false);
    if needs_upgrade {
        checks.push(SteamCheckItem {
            id: "decky_version".into(),
            title: "Steam 界面与 Decky 兼容性".into(),
            status: "warn".into(),
            summary: "检测到新版 Steam 界面，请使用 Decky 4.0.0 或更新版本。".into(),
            detail: format!("当前版本 {}，正式版镜像 {}。无需切换 SteamOS 更新通道。",
                installed_loader_version.as_deref().unwrap_or("未知"),
                mirrored_stable_version.as_deref().unwrap_or("待联网检查")),
        });
        recommended_actions.push("联网检查 Decky 正式版，确认版本后安装。".into());
    } else if loader_update_available {
        checks.push(SteamCheckItem {
            id: "decky_version".into(),
            title: "Decky 核心版本与频道".into(),
            status: "warn".into(),
            summary: format!(
                "当前版本 {}，国内镜像已有新版 {}",
                installed_loader_version.as_deref().unwrap_or("未知"),
                target_mirror_ver.unwrap_or("未知")
            ),
            detail: "Steam 大更新后旧版 PluginLoader 易触发界面白屏/报错，建议一键升级并保留全部插件配置。".into(),
        });
        recommended_actions.push("点击「一键无损升级 Decky」同步到最新镜像版本".into());
    } else if !module_ui && is_steam_beta && loader_branch.as_deref() != Some("prerelease") && crash_loop_detected {
        checks.push(SteamCheckItem {
            id: "decky_version".into(),
            title: "Decky 核心版本与频道".into(),
            status: "warn".into(),
            summary: "检测到处于 Steam Beta 频道且发生崩溃，建议切换 Decky 抢先测试版".into(),
            detail: format!(
                "Steam 测试频道={} · 当前 Decky 频道={}",
                steam_beta_channel.as_deref().unwrap_or("Beta"),
                loader_branch.as_deref().unwrap_or("stable")
            ),
        });
        recommended_actions.push("切换至「Decky 抢先测试版」适配最新 Steam Beta 界面变动".into());
    } else {
        checks.push(SteamCheckItem {
            id: "decky_version".into(),
            title: "Decky 核心版本与频道".into(),
            status: "ok".into(),
            summary: format!(
                "版本 {} · 频道 {}",
                installed_loader_version.as_deref().unwrap_or("未记录"),
                match loader_branch.as_deref() {
                    Some("prerelease") => "抢先测试版 (Pre-Release)",
                    _ => "正式版 (Stable)",
                }
            ),
            detail: format!(
                "镜像正式版={} · 镜像抢先版={}",
                mirrored_stable_version.as_deref().unwrap_or("离线"),
                mirrored_prerelease_version.as_deref().unwrap_or("离线")
            ),
        });
    }

    // Check 4: Crash Forensics & Culprit Plugins
    if crash_loop_detected || !culprit_plugins.is_empty() {
        let names: Vec<&str> = culprit_plugins.iter().map(|c| c.name.as_str()).collect();
        checks.push(SteamCheckItem {
            id: "decky_forensics".into(),
            title: "崩溃日志与故障插件定位".into(),
            status: if crash_loop_detected { "error" } else { "warn" }.into(),
            summary: if crash_loop_detected && !names.is_empty() {
                format!("检测到游戏模式崩溃循环，疑似故障插件：{}", names.join("、"))
            } else if crash_loop_detected {
                "检测到 Steam 游戏模式连续崩溃保护（Decky 已被临时熔断）".into()
            } else {
                format!("近期日志发现 {} 款插件异常：{}", names.len(), names.join("、"))
            },
            detail: "历史日志只作参考。请以本次启动的报错名单为准，确认后可临时停用并还原。".into(),
        });
        if !culprit_plugins.is_empty() {
            recommended_actions.push("在「找回小插头」查看本次启动的插件报错。".into());
        } else {
            recommended_actions.push("点击「一键进入安全模式」排查崩溃循环，或切换最新 Decky 核心".into());
        }
    } else {
        checks.push(SteamCheckItem {
            id: "decky_forensics".into(),
            title: "崩溃日志与故障插件定位".into(),
            status: "ok".into(),
            summary: "近期日志未发现崩溃循环或报错插件".into(),
            detail: "已检查 plugin_loader 系统日志、插件运行日志与 Steam webhelper 崩溃记录。".into(),
        });
    }

    // Check 5: SteamOS Atomic Update Keep Rule
    if atomic_keep_exists {
        checks.push(SteamCheckItem {
            id: "decky_atomic_keep".into(),
            title: "SteamOS 更新防丢失保护".into(),
            status: "ok".into(),
            summary: "已写入 /etc/atomic-update.conf.d/lindeck-decky-loader.conf".into(),
            detail: "此规则用于在 SteamOS 更新时保留服务文件，Steam 界面更新仍可能影响兼容性。".into(),
        });
    } else {
        checks.push(SteamCheckItem {
            id: "decky_atomic_keep".into(),
            title: "SteamOS 更新防丢失保护".into(),
            status: "warn".into(),
            summary: "未配置 SteamOS 更新保留清单（官方脚本默认不写此文件）".into(),
            detail: "支持此机制的 SteamOS 设备可通过「离线修复服务与 CEF」补齐保留规则。".into(),
        });
        recommended_actions.push("写入 SteamOS 更新保留清单，防止下次系统更新后再次丢失 Decky 服务".into());
    }

    // Check 6: Directory Permissions
    if permissions_ok {
        checks.push(SteamCheckItem {
            id: "decky_perms".into(),
            title: "目录与权限完整性".into(),
            status: "ok".into(),
            summary: "~/homebrew 配置、数据与核心文件权限正常".into(),
            detail: "已检查 settings、data、logs，以及 services、PluginLoader 和服务启动路径。".into(),
        });
    } else {
        checks.push(SteamCheckItem {
            id: "decky_perms".into(),
            title: "目录与权限完整性".into(),
            status: "error".into(),
            summary: format!("检测到 {} 项权限或启动路径异常", permission_issues.len()),
            detail: permission_issues.join("；"),
        });
        recommended_actions.push(match &restart_issue {
            Some(issue) => issue.plan().1,
            None => "修复 ~/homebrew 目录权限以消除插件 PermissionError".into(),
        });
    }

    // Check 7: Outdated Plugins & Safe Mode
    if safe_mode_active {
        checks.push(SteamCheckItem {
            id: "decky_plugins_updates".into(),
            title: "安全模式与插件更新".into(),
            status: "warn".into(),
            summary: format!(
                "当前处于安全模式（已暂存 {} 款待恢复插件）",
                safe_mode_saved_count
            ),
            detail: "确认游戏模式不再报错后，点击「一键退出安全模式」即可精确恢复原有已启用插件。".into(),
        });
    } else if !catalog_available {
        checks.push(SteamCheckItem {
            id: "decky_plugins_updates".into(),
            title: "已装插件与安全模式".into(),
            status: "ok".into(),
            summary: format!("检测到 {} 款插件，未进入安全模式", installed_plugins.len()),
            detail: "未核对在线版本，可点击联网体检检查可用更新。".into(),
        });
    } else if outdated_plugins_count > 0 {
        checks.push(SteamCheckItem {
            id: "decky_plugins_updates".into(),
            title: "已装插件更新状态".into(),
            status: "warn".into(),
            summary: format!("有 {} 款已装插件可从国内镜像一键更新", outdated_plugins_count),
            detail: "Steam 大更新后旧版 CSS Loader / TabMaster 等常引发界面报错，建议一键全量更新（全程仅重启一次 Decky）。".into(),
        });
        recommended_actions.push(format!(
            "点击「一键全量更新 {} 款插件」（国内镜像加速，自动同步汉化）",
            outdated_plugins_count
        ));
    } else {
        checks.push(SteamCheckItem {
            id: "decky_plugins_updates".into(),
            title: "已装插件更新状态".into(),
            status: "ok".into(),
            summary: format!("已装 {} 款插件均为当前镜像最新版本", installed_plugins.len()),
            detail: "全部插件配置均完整保存在 ~/homebrew/settings 中。".into(),
        });
    }

    let has_error = checks.iter().any(|c| c.status == "error");
    let has_warn = checks.iter().any(|c| c.status == "warn");
    let (overall_status, headline) = if !loader_binary_exists && !unit_exists {
        (
            "not_installed".into(),
            "未找到 Decky 主程序和服务，可通过国内镜像重新安装正式版".into(),
        )
    } else if has_error {
        (
            "broken".into(),
            "检测到 Decky 服务、注入开关或崩溃异常，请按检测结果处理。".into(),
        )
    } else if has_warn {
        (
            "degraded".into(),
            "Decky 基础服务在线，但发现可优化项（防丢失保护 / 可更新插件或核心版本）".into(),
        )
    } else {
        (
            "healthy".into(),
            "Decky 基础检查通过。小插头是否显示仍需在游戏模式中确认。".into(),
        )
    };

    let mut report = DeckyRecoveryReport {
        checked_at,
        icon_action: String::new(),
        icon_hint: String::new(),
        retained_plugin_count: installed_plugins.len(),
        settings_present: homebrew_dir.join("settings").is_dir(),
        backend_listening,
        loader_binary_valid,
        overall_status,
        headline,
        unit_exists,
        unit_enabled,
        unit_active,
        unit_masked,
        legacy_user_unit_exists,
        cef_enabled,
        loader_binary_exists,
        loader_binary_root_owned,
        installed_loader_version,
        loader_branch,
        mirrored_stable_version,
        mirrored_prerelease_version,
        loader_update_available,
        steamos_channel,
        steam_beta_channel,
        atomic_keep_exists,
        permissions_ok,
        permission_issues,
        port_8080_conflict,
        port_1337_conflict,
        crash_loop_detected,
        safe_mode_active,
        safe_mode_saved_count,
        loader_disabled_plugins,
        outdated_plugins_count,
        outdated_plugin_ids,
        culprit_plugins,
        checks,
        recommended_actions,
        decky_loader_mirrors: catalog.decky_loader,
    };
    let (action, hint) = decky_icon_plan(&report, restart_issue.as_ref());
    if needs_upgrade && !matches!(action, "blocked" | "ports") {
        report.icon_action = "stable".into();
        report.icon_hint = "新版 Steam 界面需要 Decky 4.0.0 或更新版本。请联网检查并安装匹配的正式版，保留插件和设置。".into();
    } else {
        report.icon_action = action.into();
        report.icon_hint = hint;
    }
    report
}

/// Snapshot regular settings files before a service rebuild or Loader replacement.
/// The archive never contains plugins or saves and lives outside ~/homebrew.
#[cfg(any(target_os = "linux", test))]
fn snapshot_decky_settings(home: &Path, data_dir: &Path, replacing: bool) -> CoreResult<Option<String>> {
    use crate::core::save_archive::{
        collect_regular_files_non_symlink, ensure_not_symlink, write_stored_zip_archive,
    };
    let hb = home.join("homebrew");
    ensure_not_symlink(&hb)?;
    ensure_not_symlink(&hb.join("services"))?;
    let mut entries = Vec::new();
    collect_regular_files_non_symlink(&hb.join("settings"), "settings", 32, 10000, &mut entries)?;
    // Keep a copy of the previous executable for recovery. Never execute files
    // from this archive, and never include unrelated services or partial downloads.
    if replacing {
        for (name, limit) in [("services/PluginLoader", 268435456), ("services/.loader.version", 128)] {
            let path = hb.join(name);
            if std::fs::symlink_metadata(&path).is_ok_and(|m| m.is_file() && m.len() <= limit) {
                entries.push((name.into(), path));
            }
        }
    }
    if entries.is_empty() {
        return Ok(None);
    }
    let dir = data_dir.join("decky-recovery");
    ensure_not_symlink(&dir)?;
    std::fs::create_dir_all(&dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))?;
    }
    let path = dir.join(format!(
        "settings-{}-{}.zip",
        chrono::Local::now().format("%Y%m%d-%H%M%S"),
        uuid::Uuid::new_v4().simple()
    ));
    write_stored_zip_archive(&path, &entries, &[])?;
    Ok(Some(path.to_string_lossy().into_owned()))
}

#[cfg(target_os = "linux")]
fn prepare_decky_recovery(home: &Path, replacing: bool) -> CoreResult<Option<String>> {
    if let Some(issue @ DeckyRestartIssue::Blocked(_)) =
        decky_restart_issue(home, Path::new(DECKY_SYSTEMD_UNIT_PATH))
    {
        return Err(CoreError::SecurityViolation(issue.plan().1));
    }
    if let Some(ss) = decky_sockets() {
        if let Some(conflict) = parse_ss_port_8080_conflict(&ss).or_else(|| {
            parse_ss_port_1337_conflict(&ss, is_systemd_unit_active("plugin_loader.service"))
        }) {
            return Err(CoreError::InvalidInput(format!("{}。请处理端口冲突后重试。", conflict)));
        }
    }
    snapshot_decky_settings(home, &resolve_data_dir(), replacing).map_err(|e| {
        CoreError::CommandFailed(format!("无法安全备份 Decky 配置，未执行修复。{}", e))
    })
}

#[cfg(any(target_os = "linux", test))]
fn decky_verification_problem<'a>(
    result: &DeckyRecoveryActionResult,
    restart_blocker: Option<&'a str>,
) -> Option<&'a str> {
    if restart_blocker.is_some() {
        restart_blocker
    } else if !result.service_enabled {
        Some("服务未启用开机自启")
    } else if !result.service_active {
        Some("Decky 后台服务没有稳定运行")
    } else if !result.cef_enabled {
        Some("Steam 注入开关未成功写入")
    } else {
        match result.backend_listening {
            Some(true) => None,
            Some(false) => Some("尚未检测到 Decky 监听 1337 端口，稍候请重新检测"),
            None => Some("无法读取 1337 端口状态，请检查服务日志"),
        }
    }
}

#[cfg(target_os = "linux")]
fn finish_decky_recovery(
    home: &Path,
    mut result: DeckyRecoveryActionResult,
    channel_error: Option<CoreError>,
) -> DeckyRecoveryActionResult {
    use std::time::{Duration, Instant};
    // systemd Type=simple reports 'active' before PluginLoader binds its socket.
    let deadline = Instant::now() + Duration::from_secs(6);
    let mut ready_once = false;
    loop {
        result.service_active = is_systemd_unit_active("plugin_loader.service");
        result.backend_listening = decky_sockets().map(|ss| {
            decky_backend_listening(&ss) && parse_ss_port_1337_conflict(&ss, result.service_active).is_none()
        });
        let ready = result.service_active && result.backend_listening == Some(true);
        if (ready && ready_once) || result.backend_listening.is_none() || Instant::now() >= deadline {
            break;
        }
        ready_once = ready;
        std::thread::sleep(Duration::from_millis(400));
    }
    result.service_enabled = is_systemd_unit_enabled("plugin_loader.service");
    result.cef_enabled = check_cef_marker_exists(home);
    result.atomic_keep_written = Path::new(STEAMOS_ATOMIC_DECKY_LOADER_KEEP_PATH).is_file();
    let blocker = decky_restart_blocker(home, Path::new(DECKY_SYSTEMD_UNIT_PATH));
    if let Some(problem) = decky_verification_problem(&result, blocker.as_deref()) {
        result.ok = false;
        result.message.push_str(&format!("。复检未通过，{}。", problem.trim_end_matches('。')));
    } else {
        result.ok = channel_error.is_none();
        result.message.push_str("。服务路径与权限、自启、1337 端口和 CEF 标记已通过复检。请完全重启 Steam，回到游戏模式按「…」确认小插头。");
    }
    if let Some(err) = channel_error {
        result.message.push_str(&format!(" 频道设置未更新，{}", err));
    }
    result
}

#[cfg(target_os = "linux")]
fn decky_recovery_error(err: CoreError, backup: Option<&str>) -> CoreError {
    match backup {
        Some(path) => CoreError::CommandFailed(format!("{}。修复前的配置备份位于 {}", err, path)),
        None => err,
    }
}

// Serialise settings changes and service restarts. On authorization failure
// the UI re-reads the saved list so the user can retry or undo it.
static DECKY_RECOVERY: parking_lot::Mutex<()> = parking_lot::Mutex::new(());

pub fn change_decky_isolation(isolate: bool, expected: &[String]) -> CoreResult<DeckyDiagnostics> {
    #[cfg(target_os = "linux")]
    {
        let _guard = DECKY_RECOVERY.try_lock().ok_or_else(|| {
            CoreError::InvalidInput("Decky 正在修复，请稍后复检。".into())
        })?;
        let home = resolve_home_dir();
        require_decky_restart_ready(&home)?;
        let mut report = decky_diagnostics::set_isolated_checked(isolate, expected)?;
        let result = set_decky_service_state("restart").map_err(|err| {
            CoreError::CommandFailed(format!("{} 重启未完成，请重新启动 Decky。{}", report.note, err))
        })?;
        if !result.service_active {
            return Err(CoreError::CommandFailed(format!("{} 服务仍未运行，请检查 Decky 服务。", report.note)));
        }
        let action = if isolate { "临时停用" } else { "还原" };
        report.note = format!("已{action} {} 个插件并重启 Decky，请稍后复检菜单。", expected.len());
        Ok(report)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (isolate, expected);
        Err(CoreError::UnsupportedPlatform("Decky 插件修复仅在 SteamOS / Linux 可用。".into()))
    }
}

/// Fast 1-click service, CEF marker, SteamOS atomic-keep, and permissions repair (zero download!).
/// Security invariant: invokes Tier-1 `repair-unit-and-perms`, which ONLY starts `plugin_loader.service`
/// when `~/homebrew/services/PluginLoader` is ALREADY a regular file owned by `root:root`.
pub fn repair_decky_service_and_cef() -> CoreResult<DeckyRecoveryActionResult> {
    let _guard = DECKY_RECOVERY.lock();
    #[cfg(target_os = "linux")]
    {
        let home = resolve_home_dir();
        if let Some(issue) = decky_restart_issue(&home, Path::new(DECKY_SYSTEMD_UNIT_PATH)) {
            if !matches!(issue, DeckyRestartIssue::Repair(_)) {
                return Err(CoreError::SecurityViolation(issue.plan().1));
            }
        }
        let backup_path = prepare_decky_recovery(&home, false)?;

        let loader_json_raw =
            std::fs::read_to_string(home.join("homebrew/settings/loader.json")).unwrap_or_default();
        let (branch, _) = parse_loader_json_state(&loader_json_raw);
        let channel = if branch.as_deref() == Some("prerelease") {
            "prerelease"
        } else {
            "stable"
        };

        run_static_decky_helper(&["repair-unit-and-perms", channel])
            .and_then(|_| toggle_cef_debugging(true))
            .map_err(|e| decky_recovery_error(e, backup_path.as_deref()))?;

        let result = DeckyRecoveryActionResult {
            action: "repair_service_and_cef".into(),
            channel: Some(channel.into()),
            version: std::fs::read_to_string(home.join("homebrew/services/.loader.version"))
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            backup_path,
            message: "已重建并重启 Decky 服务".into(),
            ..Default::default()
        };
        Ok(finish_decky_recovery(&home, result, None))
    }

    #[cfg(not(target_os = "linux"))]
    {
        Err(CoreError::UnsupportedPlatform(
            "Decky 服务与 CEF 极速修复仅在 SteamOS / Linux 环境下可用".into(),
        ))
    }
}

/// Download mirrored `PluginLoader` (`"stable"` or `"prerelease"`) from GitCode/GitHub with
/// HTTPS-443 hop validation + ELF64 x86_64 magic + constant-time SHA-256, then install via the
/// explicitly-prompted NON-passwordless `~/.local/share/lindeck/bin/decky-loader-install.sh`.
/// Strictly preserves all `~/homebrew/plugins/`, `settings/`, `data/`, and `logs/`.
pub fn install_or_switch_decky_loader(
    channel: &str,
    expected_version: Option<&str>,
    gitcode_repo_raw: &str,
    gitcode_token: &str,
) -> CoreResult<DeckyRecoveryActionResult> {
    let _guard = DECKY_RECOVERY.lock();
    let clean_channel = channel.trim().to_ascii_lowercase();
    if clean_channel != "stable" && clean_channel != "prerelease" {
        return Err(CoreError::InvalidInput(format!(
            "不支持的 Decky Loader 频道：{}（仅支持 stable / prerelease）",
            channel
        )));
    }

    #[cfg(target_os = "linux")]
    {
        let catalog = fetch_plugin_catalog(gitcode_repo_raw, gitcode_token);
        let mirrors = catalog.decky_loader.ok_or_else(|| {
            CoreError::NotFound(
                "当前插件镜像清单中暂未包含 Decky Loader 二进制元数据，请先联网刷新镜像或稍后重试"
                    .into(),
            )
        })?;
        let release = if clean_channel == "prerelease" {
            mirrors.prerelease.ok_or_else(|| {
                CoreError::NotFound("当前镜像暂未发布 Decky 抢先测试版（Pre-Release）".into())
            })?
        } else {
            mirrors.stable.ok_or_else(|| {
                CoreError::NotFound("当前镜像暂未发布 Decky 正式版（Stable）".into())
            })?
        };

        let home = resolve_home_dir();
        let verify_target = || -> CoreResult<()> {
            let version = home.join("homebrew/services/.loader.version");
            let installed = match std::fs::symlink_metadata(&version) {
                Ok(m) if m.is_file() && m.len() <= 128 => Some(std::fs::read_to_string(version)?),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                _ => return Err(CoreError::SecurityViolation("无法安全检查现有 Decky 版本。".into())),
            };
            check_loader_target(
                &clean_channel, &release, expected_version, installed.as_deref(),
                decky_diagnostics::module_ui_in(&home)?,
            )
        };
        verify_target()?;
        let expected_digest = decode_hex_32(&release.sha256).ok_or_else(|| {
            CoreError::SecurityViolation(
                "镜像元数据中的 Decky Loader SHA-256 校验值格式无效，已拒绝安装".into(),
            )
        })?;
        let clean_version = release.version.trim();
        if clean_version.is_empty()
            || clean_version.len() > 64
            || !clean_version
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '+' | '-'))
        {
            return Err(CoreError::SecurityViolation(
                "镜像元数据中的 Decky Loader 版本号包含非法字符".into(),
            ));
        }

        let staging_dir = resolve_plugin_staging_base(&home)
            .join(format!("loader-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&staging_dir)?;
        let _staging_guard = TempDirGuard(staging_dir.clone());
        let staged_bin = staging_dir.join("PluginLoader");

        let pref_is_github = catalog.selected_source.as_deref() == Some("github");
        let candidates: [(&str, &str, &str); 2] = if pref_is_github {
            [
                ("github", "GitHub 国际源", release.download_url_github.as_str()),
                ("gitcode", "GitCode 国内源", release.download_url_gitcode.as_str()),
            ]
        } else {
            [
                ("gitcode", "GitCode 国内源", release.download_url_gitcode.as_str()),
                ("github", "GitHub 国际源", release.download_url_github.as_str()),
            ]
        };

        let mut source_used: Option<String> = None;
        let mut last_err = String::new();
        for (src, label, url) in candidates {
            if url.trim().is_empty() {
                continue;
            }
            let tok = if src == "gitcode" { gitcode_token } else { "" };
            match download_plugin_with_hop_validation(url, src, &staged_bin, tok, 240) {
                Ok(_) => {
                    source_used = Some(label.to_string());
                    break;
                }
                Err(e) => {
                    let _ = std::fs::remove_file(&staged_bin);
                    last_err = e.to_string();
                }
            }
        }
        let Some(chosen_source_label) = source_used else {
            return Err(CoreError::CommandFailed(format!(
                "从国内与国际镜像下载 Decky Loader 均失败：{}",
                last_err
            )));
        };

        let verified_sha = verify_elf64_x86_64_and_sha256(&staged_bin, &expected_digest)?;
        verify_target()?;
        let backup_path = prepare_decky_recovery(&home, true)?;

        // Tier-2 explicit `pkexec` prompt via stdin-piped static script (NEVER in Polkit passwordless rules!)
        let installer_script = normalized_decky_loader_install_script();
        let staged_bin_str = staged_bin.to_string_lossy().into_owned();
        run_pkexec_stdin_script(
            &installer_script,
            &[
                clean_channel.as_str(),
                &staged_bin_str,
                &verified_sha,
                clean_version,
            ],
            "管理员授权已取消或 Decky Loader 安装失败（如未设置 deck 密码请先执行 passwd）",
        )
        .and_then(|_| toggle_cef_debugging(true))
        .map_err(|e| decky_recovery_error(e, backup_path.as_deref()))?;

        // Sync user-owned ~/homebrew/settings/loader.json["branch"] in userspace
        let channel_error = sync_loader_json_branch_in(&home.join("homebrew/settings"), &clean_channel).err();

        let channel_zh = if clean_channel == "prerelease" {
            "抢先测试版 (Pre-Release)"
        } else {
            "正式版 (Stable)"
        };
        let message = format!(
            "已通过{}安装 Decky Loader {} ({})",
            chosen_source_label,
            channel_zh,
            clean_version,
        );

        let result = DeckyRecoveryActionResult {
            action: format!("install_loader_{}", clean_channel),
            channel: Some(clean_channel),
            version: Some(clean_version.to_string()),
            source_used: Some(chosen_source_label),
            sha256_hex: Some(verified_sha),
            backup_path,
            message,
            ..Default::default()
        };
        Ok(finish_decky_recovery(&home, result, channel_error))
    }

    #[cfg(not(target_os = "linux"))]
    {
        let _ = (clean_channel, expected_version, gitcode_repo_raw, gitcode_token);
        Err(CoreError::UnsupportedPlatform(
            "Decky Loader 安装与频道切换仅在 SteamOS / Linux 环境下可用".into(),
        ))
    }
}

/// Batch-update all (or selected) updatable installed Decky plugins via CN mirror,
/// optionally applying safe localization in staging, deploying via `install-no-restart`,
/// and restarting `plugin_loader.service` ONCE at the end.
pub fn batch_update_installed_plugins(
    plugin_ids: Vec<String>,
    auto_localize: bool,
    gitcode_repo_raw: &str,
    gitcode_token: &str,
) -> CoreResult<BatchPluginUpdateResult> {
    #[cfg(target_os = "linux")]
    {
        let catalog = fetch_plugin_catalog(gitcode_repo_raw, gitcode_token);
        let filter_set: HashSet<String> = plugin_ids
            .iter()
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .collect();

        let targets: Vec<CatalogPluginItem> = catalog
            .plugins
            .into_iter()
            .filter(|p| {
                p.installed
                    && p.update_available
                    && (filter_set.is_empty() || filter_set.contains(&p.id.to_ascii_lowercase()))
            })
            .collect();

        if targets.is_empty() {
            return Ok(BatchPluginUpdateResult {
                total: 0,
                updated_count: 0,
                failed_count: 0,
                localized_count: 0,
                restarted_decky: false,
                items: Vec::new(),
                message: "所有已装插件均为最新版本，无需批量更新。".into(),
            });
        }

        require_decky_restart_ready(&resolve_home_dir())?;
        let pref_is_github = catalog.selected_source.as_deref() == Some("github");
        let cache_dir = resolve_plugin_cache_dir();
        std::fs::create_dir_all(&cache_dir)?;

        let mut items = Vec::with_capacity(targets.len());
        let mut updated_count = 0usize;
        let mut failed_count = 0usize;
        let mut localized_count = 0usize;

        for plugin in &targets {
            let Some(expected_digest) = decode_hex_32(&plugin.sha256) else {
                failed_count += 1;
                items.push(BatchPluginUpdateItem {
                    plugin_id: plugin.id.clone(),
                    plugin_name: plugin.name.clone(),
                    plugin_dir: plugin.plugin_dir.clone(),
                    from_version: plugin.installed_version.clone(),
                    to_version: plugin.version.clone(),
                    ok: false,
                    localized: false,
                    message: "镜像元数据缺少有效 SHA-256，已跳过".into(),
                });
                continue;
            };

            let cached_zip = cache_dir.join(format!("batch-{}.zip", uuid::Uuid::new_v4()));
            let candidates: [(&str, &str, &str); 2] = if pref_is_github {
                [
                    ("github", "GitHub 国际源", plugin.download_url_github.as_str()),
                    ("gitcode", "GitCode 国内源", plugin.download_url_gitcode.as_str()),
                ]
            } else {
                [
                    ("gitcode", "GitCode 国内源", plugin.download_url_gitcode.as_str()),
                    ("github", "GitHub 国际源", plugin.download_url_github.as_str()),
                ]
            };

            let mut dl_label: Option<&str> = None;
            let mut last_err = String::new();
            for (src, label, url) in candidates {
                if url.trim().is_empty() {
                    continue;
                }
                let tok = if src == "gitcode" { gitcode_token } else { "" };
                match download_plugin_with_hop_validation(url, src, &cached_zip, tok, 180) {
                    Ok(_) => {
                        dl_label = Some(label);
                        break;
                    }
                    Err(e) => {
                        let _ = std::fs::remove_file(&cached_zip);
                        last_err = e.to_string();
                    }
                }
            }

            let Some(source_label) = dl_label else {
                failed_count += 1;
                items.push(BatchPluginUpdateItem {
                    plugin_id: plugin.id.clone(),
                    plugin_name: plugin.name.clone(),
                    plugin_dir: plugin.plugin_dir.clone(),
                    from_version: plugin.installed_version.clone(),
                    to_version: plugin.version.clone(),
                    ok: false,
                    localized: false,
                    message: format!("下载失败：{}", last_err),
                });
                continue;
            };

            let deploy_res = match hash_and_verify_plugin_zip(&cached_zip, Some(&expected_digest)) {
                Ok(verified_hex) => stage_and_deploy_plugin_zip_linux(
                    &cached_zip,
                    source_label,
                    Some(verified_hex),
                    auto_localize,
                    false, // Single restart at the end of batch!
                ),
                Err(e) => Err(e),
            };
            let _ = std::fs::remove_file(&cached_zip);

            match deploy_res {
                Ok(done) => {
                    updated_count += 1;
                    if done.localized {
                        localized_count += 1;
                    }
                    items.push(BatchPluginUpdateItem {
                        plugin_id: plugin.id.clone(),
                        plugin_name: done.plugin_name,
                        plugin_dir: done.plugin_dir,
                        from_version: plugin.installed_version.clone(),
                        to_version: plugin.version.clone(),
                        ok: true,
                        localized: done.localized,
                        message: done.message,
                    });
                }
                Err(e) => {
                    failed_count += 1;
                    items.push(BatchPluginUpdateItem {
                        plugin_id: plugin.id.clone(),
                        plugin_name: plugin.name.clone(),
                        plugin_dir: plugin.plugin_dir.clone(),
                        from_version: plugin.installed_version.clone(),
                        to_version: plugin.version.clone(),
                        ok: false,
                        localized: false,
                        message: e.to_string(),
                    });
                }
            }
        }

        let restart_note = if updated_count > 0 {
            match run_static_decky_helper(&["service", "restart"]) {
                Ok(()) if is_systemd_unit_active("plugin_loader.service") => None,
                Ok(()) => Some("未确认 Decky 服务运行状态，请到「找回小插头」重新检测。".to_string()),
                Err(err) => Some(format!("插件文件已更新，但 Decky 重启失败。{err}")),
            }
        } else {
            None
        };
        let restarted_decky = updated_count > 0 && restart_note.is_none();

        let total = items.len();
        let mut message = format!(
            "批量更新完成：成功 {} 款，失败 {} 款{}{}",
            updated_count,
            failed_count,
            if localized_count > 0 {
                format!("（其中 {} 款已同步自动汉化）", localized_count)
            } else {
                String::new()
            },
            if restarted_decky {
                "，已统一重启一次 Decky Loader"
            } else {
                ""
            }
        );
        if let Some(note) = restart_note {
            message.push_str("。");
            message.push_str(&note);
        }

        Ok(BatchPluginUpdateResult {
            total,
            updated_count,
            failed_count,
            localized_count,
            restarted_decky,
            items,
            message,
        })
    }

    #[cfg(not(target_os = "linux"))]
    {
        let _ = (plugin_ids, auto_localize, gitcode_repo_raw, gitcode_token);
        Err(CoreError::UnsupportedPlatform(
            "批量更新已装插件仅在 SteamOS / Linux 环境下可用".into(),
        ))
    }
}

/// Non-destructively enter or exit Decky Safe Mode (preserving 100% of plugin settings/data).
/// - `enable = true`, `target_dirs = None`: snapshots all currently-enabled plugin dirs into
///   `~/homebrew/plugins_disabled/.lindeck-safemode.json`, moves them to `plugins_disabled/`,
///   and restarts Decky ONCE.
/// - `enable = true`, `target_dirs = Some(dirs)`: targeted mode — moves ONLY the specified
///   suspected culprit plugin dirs to `plugins_disabled/` and restarts Decky ONCE.
/// - `enable = false`: reads `.lindeck-safemode.json` (or explicit `target_dirs`) and restores
///   ONLY the plugins enabled prior to safe mode, removing the manifest and restarting Decky ONCE.
pub fn set_decky_safe_mode(
    enable: bool,
    target_dirs: Option<Vec<String>>,
) -> CoreResult<DeckySafeModeResult> {
    if let Some(ref dirs) = target_dirs {
        for d in dirs {
            validate_plugin_dir_name(d)?;
        }
    }

    #[cfg(target_os = "linux")]
    {
        let home = resolve_home_dir();
        let homebrew = home.join("homebrew");

        if enable {
            let is_targeted = target_dirs.is_some();
            let dirs_to_disable: Vec<String> = match target_dirs {
                Some(explicit) => explicit,
                None => scan_decky_plugins_in_homebrew(&homebrew)
                    .into_iter()
                    .filter(|p| p.enabled)
                    .map(|p| p.dir_name)
                    .collect(),
            };

            if dirs_to_disable.is_empty() {
                return Ok(DeckySafeModeResult {
                    safe_mode_active: read_safe_mode_manifest(&homebrew).is_some(),
                    affected_dirs: Vec::new(),
                    restarted_decky: false,
                    message: "当前没有处于启用状态的插件，无需进入安全模式。".into(),
                });
            }

            let (manifest_arg, _guard_opt): (String, Option<TempDirGuard>) = if is_targeted {
                ("none".to_string(), None)
            } else {
                let stage_dir = resolve_plugin_staging_base(&home)
                    .join(format!("safemode-{}", uuid::Uuid::new_v4()));
                std::fs::create_dir_all(&stage_dir)?;
                let manifest = SafeModeManifest {
                    schema_version: 1,
                    created_at: Utc::now().to_rfc3339(),
                    disabled_dirs: dirs_to_disable.clone(),
                };
                let manifest_path = stage_dir.join(DECKY_SAFEMODE_MANIFEST_FILE);
                std::fs::write(
                    &manifest_path,
                    serde_json::to_string_pretty(&manifest)?.as_bytes(),
                )?;
                (
                    manifest_path.to_string_lossy().into_owned(),
                    Some(TempDirGuard(stage_dir)),
                )
            };

            let mut argv: Vec<&str> = Vec::with_capacity(2 + dirs_to_disable.len());
            argv.push("safe-mode-enable");
            argv.push(&manifest_arg);
            for d in &dirs_to_disable {
                argv.push(d.as_str());
            }
            run_static_decky_helper(&argv)?;

            let restarted_decky = is_systemd_unit_active("plugin_loader.service");
            let safe_mode_active = read_safe_mode_manifest(&homebrew).is_some();
            let message = if is_targeted {
                format!(
                    "已精准停用 {} 款疑似故障插件（配置完全保留）{}",
                    dirs_to_disable.len(),
                    if restarted_decky {
                        "，已重启 Decky Loader"
                    } else {
                        ""
                    }
                )
            } else {
                format!(
                    "已进入安全模式：临时停用全部 {} 款已启用插件并记录快照（配置 100% 保留），排障后可一键恢复",
                    dirs_to_disable.len()
                )
            };

            Ok(DeckySafeModeResult {
                safe_mode_active,
                affected_dirs: dirs_to_disable,
                restarted_decky,
                message,
            })
        } else {
            let dirs_to_restore: Vec<String> = match target_dirs {
                Some(explicit) if !explicit.is_empty() => explicit,
                _ => read_safe_mode_manifest(&homebrew)
                    .map(|m| m.disabled_dirs)
                    .unwrap_or_default(),
            };
            for d in &dirs_to_restore {
                validate_plugin_dir_name(d)?;
            }

            if dirs_to_restore.is_empty() {
                return Ok(DeckySafeModeResult {
                    safe_mode_active: false,
                    affected_dirs: Vec::new(),
                    restarted_decky: false,
                    message: "当前未处于安全模式，或没有需要恢复的插件快照。".into(),
                });
            }

            let mut argv: Vec<&str> = Vec::with_capacity(1 + dirs_to_restore.len());
            argv.push("safe-mode-restore");
            let mut any_requires_root = false;
            for d in &dirs_to_restore {
                let pj_path = homebrew.join("plugins_disabled").join(d).join("plugin.json");
                if let Ok(pj) = std::fs::read_to_string(&pj_path) {
                    if let Ok(manifest) = parse_plugin_manifest(d, &pj, None) {
                        if manifest.requires_root {
                            any_requires_root = true;
                        }
                    }
                }
                argv.push(d.as_str());
            }
            if any_requires_root {
                run_tier2_root_plugin_helper(&argv)?;
            } else {
                run_static_decky_helper(&argv)?;
            }

            let restarted_decky = is_systemd_unit_active("plugin_loader.service");
            Ok(DeckySafeModeResult {
                safe_mode_active: false,
                affected_dirs: dirs_to_restore.clone(),
                restarted_decky,
                message: format!(
                    "已退出安全模式，精准恢复此前启用的 {} 款插件{}",
                    dirs_to_restore.len(),
                    if restarted_decky {
                        "并重启 Decky Loader"
                    } else {
                        ""
                    }
                ),
            })
        }
    }

    #[cfg(not(target_os = "linux"))]
    {
        let _ = (enable, target_dirs);
        Err(CoreError::UnsupportedPlatform(
            "Decky 安全模式切换仅在 SteamOS / Linux 环境下可用".into(),
        ))
    }
}

// ==================== Cross-Platform Unit Tests ====================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::system_ops::{
        validate_pkexec_systemctl_action_args, validate_pkexec_systemctl_args,
    };
    use uuid::Uuid;

    #[test]
    fn parses_nmcli_active_wifi_and_wifi_details() {
        let active_out = "\
lo:loopback:lo
My\\:Home_5G:802-11-wireless:wlan0
Wired connection 1:802-3-ethernet:eth0
";
        let (name, dev) = parse_nmcli_active_wifi(active_out).expect("active wifi");
        assert_eq!(name, "My:Home_5G");
        assert_eq!(dev, "wlan0");

        let no_wifi = "lo:loopback:lo\nWired connection 1:802-3-ethernet:eth0\n";
        assert!(parse_nmcli_active_wifi(no_wifi).is_none());

        // nmcli -g format: auto IPv6 + empty DNS
        let details_auto = "auto\n\nno\n";
        let (v6, dns, ignore) = parse_nmcli_wifi_details(details_auto);
        assert_eq!(v6, "auto");
        assert!(dns.is_empty());
        assert!(!ignore);

        // nmcli -g format: disabled IPv6 + static CN DNS
        let details_clean = "disabled\n223.5.5.5, 119.29.29.29\nyes\n";
        let (v6_2, dns_2, ignore_2) = parse_nmcli_wifi_details(details_clean);
        assert_eq!(v6_2, "disabled");
        assert_eq!(dns_2, vec!["223.5.5.5", "119.29.29.29"]);
        assert!(ignore_2);
    }

    #[test]
    fn parses_resolv_conf_and_detects_stale_proxy_dns() {
        // Stale 127.0.0.1 when proxy is NOT running -> flagged
        let (ns1, stale1) = parse_resolv_conf_stale_proxy("nameserver 127.0.0.1\n", false);
        assert_eq!(ns1, vec!["127.0.0.1"]);
        assert!(stale1);

        // Stale Clash/ToMoon fake-IP 198.18.0.1 when proxy is NOT running -> flagged
        let (ns2, stale2) = parse_resolv_conf_stale_proxy("nameserver 198.18.0.1\n", false);
        assert_eq!(ns2, vec!["198.18.0.1"]);
        assert!(stale2);

        // Active proxy using 127.0.0.1 -> NOT stale
        let (_, stale_active) = parse_resolv_conf_stale_proxy("nameserver 127.0.0.1\n", true);
        assert!(!stale_active);

        // Normal systemd-resolved stub 127.0.0.53 -> NEVER flagged
        let (ns3, stale3) = parse_resolv_conf_stale_proxy("nameserver 127.0.0.53\n", false);
        assert_eq!(ns3, vec!["127.0.0.53"]);
        assert!(!stale3);

        // Clean public DNS 223.5.5.5 -> NOT flagged
        let (ns4, stale4) =
            parse_resolv_conf_stale_proxy("nameserver 223.5.5.5\nnameserver 119.29.29.29\n", false);
        assert_eq!(ns4, vec!["223.5.5.5", "119.29.29.29"]);
        assert!(!stale4);
    }

    #[test]
    fn parses_ss_port_8080_conflict_and_ignores_steam_and_pluginloader() {
        let ss_clean = r#"
tcp LISTEN 0 128 127.0.0.1:8080 0.0.0.0:* users:(("steam",pid=1200,fd=45))
tcp LISTEN 0 128 127.0.0.1:1337 0.0.0.0:* users:(("PluginLoader",pid=900,fd=12))
"#;
        assert!(parse_ss_port_8080_conflict(ss_clean).is_none());

        let ss_pluginloader_8080 = r#"
tcp LISTEN 0 128 127.0.0.1:8080 0.0.0.0:* users:(("PluginLoader",pid=900,fd=12))
"#;
        assert!(parse_ss_port_8080_conflict(ss_pluginloader_8080).is_none());

        let ss_syncthing = r#"
tcp LISTEN 0 128 127.0.0.1:8080 0.0.0.0:* users:(("syncthing",pid=2411,fd=19))
"#;
        let conflict = parse_ss_port_8080_conflict(ss_syncthing).expect("detect syncthing conflict");
        assert!(conflict.contains("syncthing"));
        assert!(conflict.contains("2411"));
    }

    #[test]
    fn parses_plugin_json_and_validates_dir_names() {
        let powertools_json = r#"{
            "name": "PowerTools",
            "author": "NGnius",
            "flags": ["root", "_debug"],
            "publish": {
                "description": "Tweaks for power users"
            }
        }"#;
        let pkg_json = r#"{"name": "powertools", "version": "1.6.2"}"#;
        let parsed = parse_plugin_manifest("PowerTools", powertools_json, Some(pkg_json)).unwrap();
        assert_eq!(parsed.name, "PowerTools");
        assert_eq!(parsed.author, "NGnius");
        assert_eq!(parsed.version, "1.6.2");
        assert!(parsed.requires_root);
        assert_eq!(parsed.description, "Tweaks for power users");

        // Non-root plugin with spaces in directory name (e.g. Decky LSFG-VK)
        let lsfg_json = r#"{"name": "Decky LSFG-VK", "author": "xXJSONDeruloXx", "flags": []}"#;
        let parsed2 = parse_plugin_manifest("Decky LSFG-VK", lsfg_json, None).unwrap();
        assert!(!parsed2.requires_root);

        // Reject path traversal, leading hyphen, empty name, and shell metachars
        assert!(validate_plugin_dir_name("../evil").is_err());
        assert!(validate_plugin_dir_name("-flag").is_err());
        assert!(validate_plugin_dir_name("").is_err());
        assert!(validate_plugin_dir_name("bad;rm -rf /").is_err());
        assert!(validate_plugin_dir_name("a/b").is_err());
        assert!(validate_plugin_dir_name(".hidden").is_err());
    }

    #[test]
    fn parses_plugins_catalog_json_and_computes_installed_updates() {
        let catalog_json = r#"{
            "schema_version": 1,
            "generated_at": "2026-04-12T04:00:00Z",
            "tag": "plugins-catalog",
            "plugins": [
                {
                    "id": "steamgriddb",
                    "plugin_dir": "SteamGridDB",
                    "name": "SteamGridDB",
                    "zh_name": "SteamGridDB 封面美化",
                    "category": "appearance",
                    "summary": "一键换封面",
                    "author": "SteamGridDB",
                    "license": "GPL-3.0-or-later",
                    "upstream_url": "https://github.com/SteamGridDB/decky-steamgriddb",
                    "version": "1.6.0",
                    "zip_name": "steamgriddb-1.6.0.zip",
                    "sha256": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                    "size_bytes": 524288,
                    "requires_root": false,
                    "cn_network_tier": "overseas",
                    "cn_network_note": "图床位于海外，国内直连较慢"
                },
                {
                    "id": "decky-lsfg-vk",
                    "plugin_dir": "Decky LSFG-VK",
                    "name": "Decky LSFG-VK",
                    "zh_name": "小黄鸭补帧面板 (LSFG-VK v2.0)",
                    "category": "framegen",
                    "summary": "LSFG-VK v2.0 补帧",
                    "author": "xXJSONDeruloXx",
                    "license": "BSD-3-Clause",
                    "upstream_url": "https://github.com/xXJSONDeruloXx/decky-lsfg-vk",
                    "version": "0.14.4",
                    "zip_name": "decky-lsfg-vk-0.14.4.zip",
                    "sha256": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
                    "size_bytes": 5242880,
                    "requires_root": false
                }
            ]
        }"#;

        let installed = vec![InstalledDeckyPlugin {
            dir_name: "SteamGridDB".into(),
            name: "SteamGridDB".into(),
            version: "1.5.1".into(),
            enabled: true,
            ..Default::default()
        }];

        let (updated_at, list) =
            parse_plugins_catalog_json(catalog_json, "alltogether/lindeck", &installed).unwrap();
        assert_eq!(updated_at.as_deref(), Some("2026-04-12T04:00:00Z"));
        assert_eq!(list.len(), 2);

        let sgdb = &list[0];
        assert!(sgdb.installed);
        assert_eq!(sgdb.installed_version.as_deref(), Some("1.5.1"));
        assert!(sgdb.update_available);
        assert_eq!(sgdb.cn_network_tier, "overseas");
        assert_eq!(sgdb.cn_network_note, "图床位于海外，国内直连较慢");
        assert_eq!(
            sgdb.download_url_gitcode,
            "https://gitcode.com/alltogether/lindeck/releases/download/plugins-catalog/steamgriddb-1.6.0.zip"
        );
        assert_eq!(
            sgdb.download_url_github,
            "https://github.com/Hukerr/lindeck/releases/download/plugins-catalog/steamgriddb-1.6.0.zip"
        );

        // Legacy catalog omitting cn_network_tier defaults to "direct", and legacy "framegen" maps to "gameplay"
        let lsfg = &list[1];
        assert!(!lsfg.installed);
        assert!(!lsfg.update_available);
        assert_eq!(lsfg.category, "gameplay");
        assert_eq!(lsfg.cn_network_tier, "direct");
        assert!(lsfg.cn_network_note.is_empty());

        // Builtin fallback catalog excludes decky-framegen and assigns valid tiers & categories
        let fallback = builtin_fallback_catalog(&installed);
        assert!(fallback.len() >= 30);
        assert!(!fallback.iter().any(|p| p.id == "decky-framegen"));
        assert!(fallback.iter().any(|p| p.id == "decky-lsfg-vk" && p.category == "gameplay"));
        for item in &fallback {
            assert!(
                matches!(item.cn_network_tier.as_str(), "direct" | "partial" | "overseas"),
                "unexpected tier {} for {}",
                item.cn_network_tier,
                item.id
            );
            assert!(
                matches!(
                    item.category.as_str(),
                    "gameplay" | "appearance" | "performance" | "utility"
                ),
                "unexpected category {} for {}",
                item.category,
                item.id
            );
            assert!(!item.cn_network_note.is_empty());
        }
    }

    #[test]
    fn validates_plugin_download_url_strictly() {
        assert!(validate_plugin_download_url(
            "https://gitcode.com/alltogether/lindeck/releases/download/plugins-catalog/plugins-catalog.json",
            "gitcode"
        )
        .is_ok());
        assert!(validate_plugin_download_url(
            "https://objects.githubusercontent.com/assets/plugin.zip",
            "github"
        )
        .is_ok());
        assert!(validate_plugin_download_url(
            "https://release-assets.githubusercontent.com/assets/plugin.zip",
            "github"
        )
        .is_ok());

        // Reject HTTP downgrade, non-443 port, rogue host, cross-source host, query/fragment tricks, and credentials
        assert!(validate_plugin_download_url("http://gitcode.com/a.zip", "gitcode").is_err());
        assert!(validate_plugin_download_url("https://github.com:8443/a.zip", "github").is_err());
        assert!(validate_plugin_download_url("https://evil.example.com/a.zip", "github").is_err());
        assert!(validate_plugin_download_url("https://evil.example.com/a.zip", "gitcode").is_err());
        assert!(validate_plugin_download_url("https://user@github.com/a.zip", "github").is_err());
        assert!(validate_plugin_download_url("https://gitcode.com/a.zip", "github").is_err());
        assert!(validate_plugin_download_url("https://evil.example.com?gitcode.com", "gitcode").is_err());
        assert!(validate_plugin_download_url("https://evil.example.com#gitcode.com", "gitcode").is_err());
        assert!(validate_plugin_download_url("https://gitcode.com:8443?foo", "gitcode").is_err());
        assert!(validate_plugin_download_url("https://evil.example.com\\@gitcode.com/a.zip", "gitcode").is_err());
        assert_eq!(
            validate_plugin_download_url("https://gitcode.com?foo=bar", "gitcode").unwrap(),
            "gitcode.com"
        );
        assert!(is_gitcode_token_host("gitcode.com"));
        assert!(is_gitcode_token_host("api.gitcode.com"));
        assert!(is_gitcode_token_host("raw.gitcode.com"));
        assert!(!is_gitcode_token_host("obs.myhuaweicloud.com"));
        assert!(!is_gitcode_token_host("github.com"));

        // P1-01: empty or invalid sha256 MUST NEVER pass i18n-packs.json verification
        let sample = br#"{"schema_version":1,"packs":[]}"#;
        let sample_digest: [u8; 32] = Sha256::digest(sample).into();
        let sample_sha = encode_hex(&sample_digest);
        assert!(!verify_i18n_packs_bytes_sha256(sample, ""));
        assert!(!verify_i18n_packs_bytes_sha256(sample, "   "));
        assert!(!verify_i18n_packs_bytes_sha256(sample, "not-hex"));
        assert!(!verify_i18n_packs_bytes_sha256(sample, &"0".repeat(64)));
        assert!(verify_i18n_packs_bytes_sha256(sample, &sample_sha));
    }

    #[test]
    fn pkexec_systemctl_allowlist_accepts_plugin_loader_and_blocks_arbitrary_units() {
        assert_eq!(
            validate_pkexec_systemctl_args(true, "plugin_loader.service").unwrap(),
            vec!["systemctl", "enable", "--now", "plugin_loader.service"]
        );
        assert_eq!(
            validate_pkexec_systemctl_action_args("restart", "plugin_loader.service").unwrap(),
            vec!["systemctl", "restart", "plugin_loader.service"]
        );
        assert_eq!(
            validate_pkexec_systemctl_action_args("stop", "plugin_loader.service").unwrap(),
            vec!["systemctl", "stop", "plugin_loader.service"]
        );
        assert_eq!(
            validate_pkexec_systemctl_action_args("start", "plugin_loader.service").unwrap(),
            vec!["systemctl", "start", "plugin_loader.service"]
        );
        assert!(validate_pkexec_systemctl_args(true, "dbus.service").is_err());
        assert!(validate_pkexec_systemctl_action_args("restart", "dbus.service").is_err());
        assert!(validate_pkexec_systemctl_action_args("daemon-reload", "plugin_loader.service").is_err());
    }

    #[test]
    fn validates_staged_plugin_layout_and_rejects_raw_source_zip() {
        let base = std::env::temp_dir().join(format!("lindeck_stage_test_{}", Uuid::new_v4()));
        let good_plugin = base.join("DemoPlugin");
        std::fs::create_dir_all(good_plugin.join("dist")).unwrap();
        std::fs::write(
            good_plugin.join("plugin.json"),
            r#"{"name":"Demo Plugin","author":"LinDeck","flags":[]}"#,
        )
        .unwrap();
        std::fs::write(good_plugin.join("dist").join("index.js"), "console.log(1);").unwrap();
        std::fs::write(good_plugin.join("main.py"), "class Plugin: pass\n").unwrap();

        let staged = locate_and_validate_staged_plugin(&base).expect("valid staged plugin");
        assert_eq!(staged.dir_name, "DemoPlugin");
        assert_eq!(staged.manifest.name, "Demo Plugin");

        // Remove dist/index.js and add src/ -> raw source archive must be rejected
        std::fs::remove_dir_all(good_plugin.join("dist")).unwrap();
        std::fs::create_dir_all(good_plugin.join("src")).unwrap();
        let err = locate_and_validate_staged_plugin(&base).unwrap_err();
        assert!(err.to_string().contains("dist/index.js"));

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn steam_cache_repair_clears_only_allowlisted_subdirs_and_preserves_userdata() {
        let root = std::env::temp_dir().join(format!("lindeck_steam_fix_{}", Uuid::new_v4()));
        std::fs::create_dir_all(root.join("config/htmlcache")).unwrap();
        std::fs::create_dir_all(root.join("appcache/httpcache")).unwrap();
        std::fs::create_dir_all(root.join("package/tmp")).unwrap();
        std::fs::create_dir_all(root.join("userdata/12345")).unwrap();
        std::fs::write(root.join("config/htmlcache/cache.bin"), vec![1u8; 2048]).unwrap();
        std::fs::write(root.join("package/tmp/part.zip"), vec![2u8; 1024]).unwrap();
        std::fs::write(root.join("config/config.vdf"), "keep_me").unwrap();
        std::fs::write(root.join("userdata/12345/save.dat"), "save_data").unwrap();

        let (cleared, freed) = clear_allowlisted_steam_caches_in(&root).unwrap();
        assert_eq!(cleared.len(), 3);
        assert_eq!(freed, 3072);
        assert!(root.join("config/config.vdf").is_file());
        assert!(root.join("userdata/12345/save.dat").is_file());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn parses_passwd_status_cleanly() {
        assert_eq!(parse_passwd_status("deck P 01/01/2026 0 99999 7 -1"), Some(true));
        assert_eq!(parse_passwd_status("deck NP 01/01/2026 0 99999 7 -1"), Some(false));
        assert_eq!(parse_passwd_status("deck L 01/01/2026 0 99999 7 -1"), Some(false));
        assert_eq!(parse_passwd_status(""), None);
    }

    #[test]
    fn hashes_and_verifies_plugin_zip_with_constant_time_sha256() {
        let tmp = std::env::temp_dir().join(format!("lindeck_plugin_{}.zip", Uuid::new_v4()));
        let mut zip_bytes = b"PK\x03\x04".to_vec();
        zip_bytes.extend_from_slice(&vec![0x5Au8; 512]);
        std::fs::write(&tmp, &zip_bytes).unwrap();

        let digest: [u8; 32] = Sha256::digest(&zip_bytes).into();
        let hex = hash_and_verify_plugin_zip(&tmp, Some(&digest)).unwrap();
        assert_eq!(hex, encode_hex(&digest));

        let mut wrong = digest;
        wrong[0] ^= 0xFF;
        assert!(hash_and_verify_plugin_zip(&tmp, Some(&wrong)).is_err());

        // Non-ZIP payload rejected even if SHA-256 matches
        let html = b"<html>not a zip</html>";
        std::fs::write(&tmp, html).unwrap();
        let html_digest: [u8; 32] = Sha256::digest(html).into();
        assert!(hash_and_verify_plugin_zip(&tmp, Some(&html_digest)).is_err());

        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    fn removes_plugin_settings_safely_and_rejects_traversal() {
        let root = std::env::temp_dir().join(format!("lindeck_settings_rm_{}", Uuid::new_v4()));
        std::fs::create_dir_all(root.join("SteamGridDB")).unwrap();
        std::fs::write(root.join("SteamGridDB/settings.json"), "{}").unwrap();
        std::fs::write(root.join("loader.json"), "{}").unwrap();

        assert!(remove_plugin_settings_safe(&root, "../etc").is_err());
        remove_plugin_settings_safe(&root, "SteamGridDB").unwrap();
        assert!(!root.join("SteamGridDB").exists());
        assert!(root.join("loader.json").is_file());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn parses_acf_beta_key_across_userconfig_and_mountedconfig() {
        let acf_user = r#"
"AppState"
{
    "appid"     "993090"
    "name"      "Lossless Scaling"
    "installdir"    "Lossless Scaling"
    "UserConfig"
    {
        "language"      "schinese"
        "BetaKey"       "lsfg-vk"
    }
    "MountedConfig"
    {
        "BetaKey"       "old-beta"
    }
}
"#;
        assert_eq!(parse_acf_beta_key(acf_user).as_deref(), Some("lsfg-vk"));

        // Falls back to MountedConfig if UserConfig omits BetaKey
        let acf_mounted = r#"
"AppState"
{
    "appid" "993090"
    "UserConfig"
    {
        "language" "english"
    }
    "MountedConfig"
    {
        "betakey" "lsfg-vk"
    }
}
"#;
        assert_eq!(parse_acf_beta_key(acf_mounted).as_deref(), Some("lsfg-vk"));

        // Empty BetaKey or comment-only returns None
        let acf_stable = r#"
"AppState"
{
    "appid" "993090"
    // "BetaKey" "lsfg-vk"
    "UserConfig"
    {
        "BetaKey" ""
    }
}
"#;
        assert!(parse_acf_beta_key(acf_stable).is_none());
    }

    #[test]
    fn detects_and_cleans_legacy_lsfg_v1_leftovers_and_generates_v2_config() {
        let home = std::env::temp_dir().join(format!("lindeck_lsfg_v2_{}", Uuid::new_v4()));
        std::fs::create_dir_all(home.join(".local/lib")).unwrap();
        std::fs::create_dir_all(home.join(".local/share/vulkan/implicit_layer.d")).unwrap();
        std::fs::create_dir_all(home.join(".config/lsfg-vk")).unwrap();

        // Plant all 3 allowlisted legacy v1 files + an unrelated file that MUST remain untouched
        std::fs::write(home.join("lsfg"), "#!/bin/sh\n").unwrap();
        std::fs::write(home.join(".local/lib/liblsfg-vk.so"), b"old_so").unwrap();
        std::fs::write(
            home.join(".local/share/vulkan/implicit_layer.d/VkLayer_LS_frame_generation.json"),
            "{}",
        )
        .unwrap();
        std::fs::write(home.join(".local/lib/keep_me.so"), b"keep").unwrap();

        let detected = detect_legacy_lsfg_v1_leftovers(&home);
        assert_eq!(detected.len(), 3);

        let cleaned = clean_legacy_lsfg_v1_leftovers(&home).unwrap();
        assert_eq!(cleaned.len(), 3);
        assert!(detect_legacy_lsfg_v1_leftovers(&home).is_empty());
        assert!(home.join(".local/lib/keep_me.so").is_file());

        // Test v1 conf.toml -> backed up to conf.toml.v1.bak and replaced with v2
        let conf_dir = home.join(".config/lsfg-vk");
        std::fs::write(conf_dir.join("conf.toml"), "version = 1\n[global]\n").unwrap();
        let (conf_path, dll_out) = upsert_lsfg_v2_config(
            &conf_dir,
            Some("/home/deck/.local/share/Steam/steamapps/common/Lossless Scaling/lsfg-vk.dll"),
        )
        .unwrap();
        assert!(conf_dir.join("conf.toml.v1.bak").is_file());
        assert_eq!(
            dll_out.as_deref(),
            Some("/home/deck/.local/share/Steam/steamapps/common/Lossless Scaling/lsfg-vk.dll")
        );
        let v2_text = std::fs::read_to_string(&conf_path).unwrap();
        assert_eq!(parse_lsfg_config_version(&v2_text), Some(2));
        assert!(v2_text.contains("[global]"));
        assert!(v2_text.contains("lsfg-vk.dll"));

        // Test existing v2 conf.toml preserves [[game]] and [[profile]] sections while updating dll
        let existing_v2 = "\
version = 2

[global]
dll = \"/old/path/lsfg-vk.dll\"
allow_fp16 = true

[[game]]
exe = \"eldenring.exe\"
multiplier = 2

[[profile]]
name = \"2x Balanced\"
multiplier = 2
";
        std::fs::write(&conf_path, existing_v2).unwrap();
        upsert_lsfg_v2_config(&conf_dir, Some("/new/path/lsfg-vk.dll")).unwrap();
        let updated_v2 = std::fs::read_to_string(&conf_path).unwrap();
        assert_eq!(parse_lsfg_config_version(&updated_v2), Some(2));
        assert!(updated_v2.contains("dll = \"/new/path/lsfg-vk.dll\""));
        assert!(!updated_v2.contains("/old/path/lsfg-vk.dll"));
        assert!(updated_v2.contains("allow_fp16 = true"));
        assert!(updated_v2.contains("[[game]]"));
        assert!(updated_v2.contains("exe = \"eldenring.exe\""));
        assert!(updated_v2.contains("[[profile]]"));
        assert!(updated_v2.contains("name = \"2x Balanced\""));

        // Test install_extracted_lsfg_tree copies nested payload cleanly into ~/.local
        let staging = home.join("staging");
        let payload = staging.join("lsfg-vk-2.0.0");
        std::fs::create_dir_all(payload.join("bin")).unwrap();
        std::fs::create_dir_all(payload.join("lib")).unwrap();
        std::fs::create_dir_all(payload.join("share/vulkan/implicit_layer.d")).unwrap();
        std::fs::write(payload.join("bin/lsfg-vk-cli"), b"cli").unwrap();
        std::fs::write(payload.join("lib/liblsfg-vk-layer.so"), b"layer").unwrap();
        std::fs::write(
            payload.join("share/vulkan/implicit_layer.d/VkLayer_LSFGVK_frame_generation.json"),
            r#"{"layer":{}}"#,
        )
        .unwrap();

        let copied = install_extracted_lsfg_tree(&staging, &home.join(".local")).unwrap();
        assert_eq!(copied, 3);
        assert!(home.join(".local/bin/lsfg-vk-cli").is_file());
        assert!(home.join(".local/lib/liblsfg-vk-layer.so").is_file());
        assert!(home
            .join(".local/share/vulkan/implicit_layer.d/VkLayer_LSFGVK_frame_generation.json")
            .is_file());

        // Test inspect_framegen_environment end-to-end with Lossless Scaling + bundled tar
        let steamapps = home.join(".local/share/Steam/steamapps");
        let ls_dir = steamapps.join("common/Lossless Scaling");
        std::fs::create_dir_all(&ls_dir).unwrap();
        std::fs::write(
            steamapps.join("appmanifest_993090.acf"),
            r#""AppState" { "appid" "993090" "name" "Lossless Scaling" "installdir" "Lossless Scaling" "UserConfig" { "BetaKey" "lsfg-vk" } }"#,
        )
        .unwrap();
        std::fs::write(ls_dir.join("lsfg-vk.dll"), b"dll").unwrap();
        let plugin_bin = home.join("homebrew/plugins/Decky LSFG-VK/bin");
        std::fs::create_dir_all(&plugin_bin).unwrap();
        std::fs::write(plugin_bin.join("lsfg-vk-2.0.0.tar.xz"), b"tar").unwrap();

        let plugins = vec![InstalledDeckyPlugin {
            dir_name: "Decky LSFG-VK".into(),
            name: "Decky LSFG-VK".into(),
            version: "0.14.4".into(),
            enabled: true,
            path: home
                .join("homebrew/plugins/Decky LSFG-VK")
                .to_string_lossy()
                .into_owned(),
            ..Default::default()
        }];
        let status = inspect_framegen_environment(&home, &plugins);
        assert!(status.lossless_scaling_installed);
        assert_eq!(status.lossless_beta_key.as_deref(), Some("lsfg-vk"));
        assert!(status.lossless_beta_ready);
        assert!(status.lsfg_vk_dll_found);
        assert!(!status.lossless_dll_found);
        assert!(status.lsfg_vk_layer_found);
        assert!(status.lsfg_vk_config_found);
        assert!(status.bundled_lsfg_tar_found);
        assert!(status.legacy_v1_leftovers.is_empty());
        assert!(status.decky_lsfg_vk_installed);
        assert_eq!(status.decky_lsfg_vk_version.as_deref(), Some("0.14.4"));

        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn polkit_passwordless_scripts_and_status_evaluation_enforce_security_invariants() {
        let helper = normalized_decky_helper_script();
        let root_helper = normalized_decky_root_plugin_script();
        let setup = normalized_polkit_setup_script();

        // Strict LF line endings so Linux shebang execution never fails with CRLF
        assert!(helper.starts_with("#!/usr/bin/bash\n"));
        assert!(root_helper.starts_with("#!/usr/bin/bash\n"));
        assert!(setup.starts_with("#!/usr/bin/bash\n"));
        assert!(!helper.contains('\r'));
        assert!(!root_helper.contains('\r'));
        assert!(!setup.contains('\r'));

        let expected_sha = decky_helper_script_sha256();
        assert_eq!(expected_sha.len(), 64);
        assert!(expected_sha.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));

        // Helper supports scoped Decky operations + self-revoke + ping + v2 i18n/recovery subcommands
        for required in [
            "ping)",
            "service)",
            "revoke-polkit)",
            "install|install-no-restart)",
            "i18n-apply)",
            "i18n-restore)",
            "safe-mode-enable)",
            "safe-mode-restore)",
            "repair-unit-and-perms)",
            "disable)",
            "enable)",
            "uninstall)",
            "plugin_loader.service",
            "LOADER_UID",
            "lindeck-decky-loader.conf",
            "mktemp -d",
            "umask 077",
            "trap cleanup EXIT",
            "O_NOFOLLOW",
            "os.replace",
            "mv -fT",
            "REAL_HOME",
            "verify_plugin_loader_before_start",
            "\"-RPb\"",
            "system.posix_acl_access",
            "copy_nofollow_dir_to_work",
            "harden_plugin_fd_recursive",
            "chown_tree_nofollow",
            "refresh-orig",
        ] {
            assert!(helper.contains(required), "helper missing {}", required);
        }

        // CRITICAL SECURITY INVARIANT:
        // - passwordless helper MUST NEVER overwrite PluginLoader binary
        // - NO predictable .tmp.$$ temp filenames, NO cp -a --no-dereference, NO chmod -R a+rX
        // - NO post-dir_fd pathname harden_plugin_tree, NO setfacl -Rb (without -P),
        //   NO pathname chown/chmod/cp/mktemp on user-owned ~/homebrew/*
        assert!(!helper.contains("install-loader"));
        assert!(!helper.contains("PluginLoader.tmp"));
        assert!(!helper.contains(".tmp.$$"));
        assert!(!helper.contains(".lindeck_new.$$"));
        assert!(!helper.contains("cp -a --no-dereference"));
        assert!(!helper.contains("cp -r --no-dereference"));
        assert!(!helper.contains("chmod -R a+rX"));
        assert!(!helper.contains("harden_plugin_tree"));
        assert!(!helper.contains("setfacl -Rb"));
        assert!(!helper.contains("chown root:root -- \"${SERVICES_DIR}\""));
        assert!(!helper.contains("chown \"${PKEXEC_UID}:${USER_GID}\" -- \"${HOMEBREW_DIR}\""));
        assert!(!helper.contains("chown -R -- \"${PKEXEC_UID}:${USER_GID}\" \"${udir}\""));

        assert!(!root_helper.contains(".tmp.$$"));
        assert!(!root_helper.contains("cp -a --no-dereference"));
        assert!(!root_helper.contains("cp -r --no-dereference"));
        assert!(!root_helper.contains("chmod -R a+rX"));
        assert!(!root_helper.contains("harden_plugin_tree"));
        assert!(!root_helper.contains("setfacl -Rb"));
        assert!(root_helper.contains("copy_nofollow_dir_to_work"));
        assert!(root_helper.contains("harden_plugin_fd_recursive"));
        assert!(root_helper.contains("\"-RPb\""));
        assert!(!setup.contains(".tmp.$$"));

        // Tier-2 root plugin script is NEVER referenced in Polkit setup rules
        assert!(!setup.contains("lindeck-root-op"));
        assert!(!setup.contains("decky-root-plugin"));

        // Explicit non-passwordless loader installer MUST use LF, copy via O_NOFOLLOW to root 0700 WORK_DIR
        // BEFORE SHA-256 + ELF checks, and operate on ~/homebrew/* strictly via dir_fd + O_NOFOLLOW,
        // write atomic-update keep list, and NEVER touch Polkit rules
        let loader_installer = normalized_decky_loader_install_script();
        assert!(loader_installer.starts_with("#!/usr/bin/bash\n"));
        assert!(!loader_installer.contains('\r'));
        assert!(!loader_installer.contains(".tmp.$$"));
        assert!(!loader_installer.contains("chown root:root -- \"${SERVICES_DIR}\""));
        assert!(!loader_installer.contains("chmod 0755 -- \"${SERVICES_DIR}\""));
        assert!(!loader_installer.contains("chown \"${PKEXEC_UID}:${USER_GID}\" -- \"${HOMEBREW_DIR}\""));
        assert!(!loader_installer.contains("chown -R -- \"${PKEXEC_UID}:${USER_GID}\" \"${udir}\""));
        assert!(!loader_installer.contains("mktemp \"${SERVICES_DIR}"));
        for required in [
            "mktemp -d /tmp/lindeck-loader.XXXXXX",
            "O_NOFOLLOW",
            "sha256sum",
            "7f454c46",
            "open_or_mkdir_fd",
            "chown_tree_nofollow",
            "open_or_mkdir_fd(home_fd, \"homebrew\", 0o755, uid, gid)",
            "open_or_mkdir_fd(hb_fd, \"services\", 0o755, 0, 0)",
            "os.fchown(bfd, 0, 0)",
            "os.replace(tmp_bin, \"PluginLoader\"",
            "lindeck-decky-loader.conf",
            "plugin_loader.service",
            "staging/loader-",
            "mv -fT",
        ] {
            assert!(
                loader_installer.contains(required),
                "decky-loader-install.sh missing {}",
                required
            );
        }
        assert!(!setup.contains("decky-loader-install.sh"));

        // Setup script locks Polkit rule strictly to root + exact /etc/lindeck helper + local active user
        for required in [
            r#"action.id === "org.freedesktop.policykit.exec""#,
            r#"action.lookup("user") === "root""#,
            r#"action.lookup("program") === "/etc/lindeck/decky-plugin-op.sh""#,
            "subject.local",
            "subject.active",
            "subject.user ===",
            "/etc/polkit-1/rules.d",
            "/etc/atomic-update.conf.d",
            "O_NOFOLLOW",
            "sha256sum",
            "mv -fT",
        ] {
            assert!(setup.contains(required), "setup script missing {}", required);
        }

        // Case 1: not enabled
        let empty = RootHelperFileFacts::default();
        let st_empty = evaluate_passwordless_status(&empty, Some("deck"), &expected_sha);
        assert!(!st_empty.enabled);
        assert!(!st_empty.needs_refresh);

        // Case 2: valid root-owned helper + matching user + matching SHA + SteamOS persistence
        let marker_ok = format!(
            r#"{{"schema_version":1,"user":"deck","helper_sha256":"{}","rule_path":"{}","steamos_persist":true}}"#,
            expected_sha, DECKY_POLKIT_RULE_PATH
        );
        let valid_facts = RootHelperFileFacts {
            dir_ok: true,
            helper_exists: true,
            helper_is_regular_root_nonwritable_exec: true,
            helper_sha256: Some(expected_sha.clone()),
            marker_exists: true,
            marker_is_regular_root: true,
            marker_json: Some(marker_ok.clone()),
            atomic_keep_exists: true,
        };
        let st_ok = evaluate_passwordless_status(&valid_facts, Some("deck"), &expected_sha);
        assert!(st_ok.enabled);
        assert!(!st_ok.needs_refresh);
        assert!(st_ok.steamos_persist);
        assert_eq!(st_ok.configured_user.as_deref(), Some("deck"));

        // Case 3: tampered / non-root or group-writable helper MUST be rejected
        let mut bad_perms = valid_facts.clone();
        bad_perms.helper_is_regular_root_nonwritable_exec = false;
        let st_bad_perms = evaluate_passwordless_status(&bad_perms, Some("deck"), &expected_sha);
        assert!(!st_bad_perms.enabled);
        assert!(st_bad_perms.needs_refresh);

        // Case 4: different current user MUST NOT reuse rule
        let st_other_user = evaluate_passwordless_status(&valid_facts, Some("alice"), &expected_sha);
        assert!(!st_other_user.enabled);
        assert!(st_other_user.needs_refresh);
        assert_eq!(st_other_user.configured_user.as_deref(), Some("deck"));

        // Case 5: upgraded LinDeck version (SHA mismatch) triggers needs_refresh
        let mut outdated = valid_facts.clone();
        outdated.helper_sha256 = Some("0".repeat(64));
        let st_outdated = evaluate_passwordless_status(&outdated, Some("deck"), &expected_sha);
        assert!(!st_outdated.enabled);
        assert!(st_outdated.needs_refresh);

        // Case 6: corrupt marker JSON falls back safely
        let mut bad_json = valid_facts;
        bad_json.marker_json = Some("{not valid json".into());
        let st_bad_json = evaluate_passwordless_status(&bad_json, Some("deck"), &expected_sha);
        assert!(!st_bad_json.enabled);
        assert!(st_bad_json.needs_refresh);
    }

    #[test]
    fn parses_catalog_v2_aliases_sharded_urls_i18n_and_decky_loader_mirrors() {
        let v2_json = r#"{
            "schema_version": 1,
            "generated_at": "2026-12-12T08:00:00Z",
            "tag": "plugins-catalog",
            "i18n_packs": {
                "file_name": "i18n-packs.json",
                "sha256": "1111111111111111111111111111111111111111111111111111111111111111",
                "size_bytes": 92160,
                "pack_count": 30
            },
            "decky_loader": {
                "license": "GPL-2.0",
                "upstream_url": "https://github.com/SteamDeckHomebrew/decky-loader",
                "stable": {
                    "version": "v3.3.1",
                    "asset_name": "PluginLoader-stable",
                    "sha256": "2222222222222222222222222222222222222222222222222222222222222222",
                    "size_bytes": 35277600
                },
                "prerelease": {
                    "version": "v4.0.0-pre2",
                    "asset_name": "PluginLoader-prerelease",
                    "sha256": "3333333333333333333333333333333333333333333333333333333333333333",
                    "size_bytes": 35325176,
                    "steam_beta_note": "适配 Steam Beta 界面变动"
                }
            },
            "plugins": [
                {
                    "id": "wine-cellar",
                    "plugin_dir": "Wine Cellar",
                    "name": "Wine Cellar",
                    "zh_name": "Wine Cellar 红酒杯 · 兼容层管理",
                    "aliases": ["红酒杯", "酒窖", "GE-Proton"],
                    "downloads": 254417,
                    "shard_tag": "plugins-catalog-s2",
                    "i18n_status": "patch_available",
                    "i18n_entry_count": 26,
                    "is_first_party": false,
                    "category": "performance",
                    "version": "0.2.1",
                    "zip_name": "wine-cellar-0.2.1.zip",
                    "sha256": "4444444444444444444444444444444444444444444444444444444444444444"
                },
                {
                    "id": "lindeck-companion",
                    "plugin_dir": "LinDeckCompanion",
                    "name": "LinDeck 助手",
                    "zh_name": "LinDeck 助手 · Wi-Fi快切 & 模组开关",
                    "aliases": ["WiFi", "模组"],
                    "downloads": 999999,
                    "shard_tag": "plugins-catalog-s1",
                    "i18n_status": "native_zh",
                    "i18n_entry_count": 0,
                    "is_first_party": true,
                    "category": "utility",
                    "version": "1.0.0",
                    "zip_name": "lindeck-companion-1.0.0.zip",
                    "sha256": "5555555555555555555555555555555555555555555555555555555555555555"
                }
            ]
        }"#;

        let resp = parse_plugins_catalog_v2_json(v2_json, "alltogether/lindeck", &[]).unwrap();
        assert_eq!(resp.plugins.len(), 2);

        let wc = &resp.plugins[0];
        assert!(wc.aliases.iter().any(|a| a == "红酒杯"));
        assert_eq!(wc.downloads, 254_417);
        assert_eq!(wc.shard_tag, "plugins-catalog-s2");
        assert_eq!(wc.i18n_status, "patch_available");
        assert_eq!(wc.i18n_entry_count, 26);
        assert_eq!(
            wc.download_url_gitcode,
            "https://gitcode.com/alltogether/lindeck/releases/download/plugins-catalog-s2/wine-cellar-0.2.1.zip"
        );

        let comp = &resp.plugins[1];
        assert!(comp.is_first_party);
        assert_eq!(comp.i18n_status, "native_zh");

        let ip = resp.i18n_packs.expect("i18n_packs metadata");
        assert_eq!(ip.pack_count, 30);
        assert!(ip.download_url_gitcode.ends_with("/plugins-catalog/i18n-packs.json"));

        let dl = resp.decky_loader.expect("decky_loader mirrors");
        assert_eq!(dl.license, "GPL-2.0");
        let stable = dl.stable.expect("stable release");
        assert_eq!(stable.version, "v3.3.1");
        assert!(stable
            .download_url_gitcode
            .ends_with("/plugins-catalog/PluginLoader-stable"));
        let pre = dl.prerelease.expect("prerelease");
        assert_eq!(pre.version, "v4.0.0-pre2");

        // Builtin fallback includes Wine Cellar 红酒杯 alias + first-party LinDeck Companion
        let fallback = builtin_fallback_catalog(&[]);
        let fb_wc = fallback.iter().find(|p| p.id == "wine-cellar").expect("wine-cellar");
        assert!(fb_wc.zh_name.contains("红酒杯"));
        assert!(fb_wc.aliases.iter().any(|a| a == "红酒杯"));
        assert!(fb_wc.cn_network_note.contains("Protontricks"));
        let fb_comp = fallback
            .iter()
            .find(|p| p.id == "lindeck-companion")
            .expect("lindeck-companion");
        assert!(fb_comp.is_first_party);
        assert_eq!(fb_comp.i18n_status, "native_zh");
    }

    #[test]
    fn parses_decky_recovery_log_forensics_and_loader_json_state() {
        let installed = vec![
            InstalledDeckyPlugin {
                dir_name: "CSS Loader".into(),
                name: "CSS Loader".into(),
                enabled: true,
                ..Default::default()
            },
            InstalledDeckyPlugin {
                dir_name: "TabMaster".into(),
                name: "TabMaster".into(),
                enabled: true,
                ..Default::default()
            },
        ];

        let journal = "\
2026-12-12T08:00:01+0800 steamdeck PluginLoader[900]: Starting Decky version v3.3.1
2026-12-12T08:00:04+0800 steamdeck PluginLoader[900]: webhelper crashed within a minute from last crash! crash count: 3
2026-12-12T08:00:05+0800 steamdeck PluginLoader[900]: Failed to start TabMaster (v2.6.0)!
2026-12-12T08:00:06+0800 steamdeck PluginLoader[900]: Could not load /home/deck/homebrew/plugins/CSS Loader/main.py
";
        let (crash_loop, ver, culprits) = parse_decky_journal_forensics(journal, &installed);
        assert!(crash_loop);
        assert_eq!(ver.as_deref(), Some("v3.3.1"));
        assert_eq!(culprits.len(), 2);
        assert!(culprits.iter().any(|c| c.dir_name == "TabMaster"));
        assert!(culprits.iter().any(|c| c.dir_name == "CSS Loader"));

        let webhelper = "\
[1212/080010] INFO: Loading plugin bundle http://127.0.0.1:1337/plugins/CSS%20Loader/dist/index.js
[1212/080010] ERROR: Uncaught TypeError: Cannot read properties of undefined (reading 'NavTree')
";
        let wh_culprits = parse_webhelper_plugin_crashes(webhelper, &installed);
        assert_eq!(wh_culprits.len(), 1);
        assert_eq!(wh_culprits[0].dir_name, "CSS Loader");
        assert_eq!(wh_culprits[0].source, "webhelper");

        let plugin_log = "\
2026-12-12 08:00:01 [INFO] Booting
2026-12-12 08:00:02 [ERROR] PermissionError: [Errno 13] Permission denied: '/home/deck/homebrew/settings/TabMaster/settings.json'
";
        let log_culprit = parse_plugin_log_errors("TabMaster", "TabMaster", plugin_log)
            .expect("detect PermissionError");
        assert!(log_culprit.reason.contains("PermissionError"));

        let loader_json = r#"{"branch": 1, "disabled_plugins": ["CSS Loader"], "store": 0}"#;
        let (branch, disabled) = parse_loader_json_state(loader_json);
        assert_eq!(branch.as_deref(), Some("prerelease"));
        assert_eq!(disabled, vec!["CSS Loader"]);

        let ss_conflict = r#"tcp LISTEN 0 128 127.0.0.1:1337 0.0.0.0:* users:(("python3",pid=4444,fd=9))"#;
        assert!(parse_ss_port_1337_conflict(ss_conflict, true).is_some());
        let ss_ok = r#"tcp LISTEN 0 128 127.0.0.1:1337 0.0.0.0:* users:(("PluginLoader",pid=900,fd=9))"#;
        assert!(parse_ss_port_1337_conflict(ss_ok, true).is_none());

        // P1-03: non-root `ss -tulpnH` hides root-owned PluginLoader's process name (p.process == "")
        let ss_hidden_proc = "tcp LISTEN 0 128 127.0.0.1:1337 0.0.0.0:*\n";
        assert!(parse_ss_port_1337_conflict(ss_hidden_proc, true).is_none());
        assert!(parse_ss_port_1337_conflict(ss_hidden_proc, false).is_some());
    }

    #[test]
    fn decky_services_drift_uses_explicit_offline_repair_only_for_a_trusted_loader() {
        let healthy = DeckyRecoveryReport {
            loader_binary_valid: true,
            unit_active: true,
            unit_enabled: true,
            unit_exists: true,
            cef_enabled: true,
            permissions_ok: true,
            backend_listening: Some(true),
            ..Default::default()
        };
        assert!(decky_services_issue(0, 0, 0o40755).is_none());
        for (uid, gid, mode) in [(1000, 1000, 0o755), (0, 1000, 0o755), (0, 0, 0o775), (0, 0, 0o757)] {
            let dir = decky_services_issue(uid, gid, mode);
            assert!(dir.is_some());
            let offline = decky_loader_issue(dir.clone(), true, true);
            let (action, hint) = decky_icon_plan(&healthy, offline.as_ref());
            assert_eq!(action, "repair");
            assert!(hint.contains("~/homebrew/services") && hint.contains("离线修复"));
            let replace = decky_loader_issue(dir, false, true);
            assert_eq!(decky_icon_plan(&healthy, replace.as_ref()).0, "stable");
        }
        assert!(decky_loader_issue(None, true, true).is_none());
        assert_eq!(decky_loader_issue(None, true, false).unwrap().plan().0, "repair");
        let blocked = DeckyRestartIssue::Blocked("异常路径".into());
        assert_eq!(decky_icon_plan(&healthy, Some(&blocked)).0, "blocked");
    }

    #[test]
    fn decky_start_path_must_match_the_expected_user_or_canonical_home() {
        let home = Path::new("/home/deck");
        let real = Path::new("/var/home/deck");
        let check = |unit: &str| decky_exec_matches(unit, home, real);
        assert!(check("[Service]\nExecStart=/home/deck/homebrew/services/PluginLoader"));
        assert!(check("ExecStart=/var/home/deck/homebrew/services/PluginLoader\n"));
        assert!(!check("# ExecStart=/home/deck/homebrew/services/PluginLoader"));
        assert!(!check("ExecStart=/home/deck/homebrew/services/PluginLoader\nExecStart=/tmp/other"));
    }

    #[test]
    fn decky_install_helpers_check_permissions_before_deploy_and_before_restart() {
        for script in [normalized_decky_helper_script(), normalized_decky_root_plugin_script()] {
            let install = script.split_once("install|install-no-restart)").unwrap().1;
            let check = install.find("verify_plugin_loader_before_start").unwrap();
            assert!(check < install.find("copy_work_to_dir_fd").unwrap());
            assert!(check < install.find("os.rename(tmp_name, dir_name").unwrap());
            assert!(script.contains("svc_st.st_uid != 0 or svc_st.st_gid != 0"));
            assert!(script.contains("svc_st.st_mode & 0o022"));
            assert!(script.contains("bin_st.st_uid != 0 or bin_st.st_nlink != 1"));
            assert!(script.contains("verify_plugin_loader_before_start\n    systemctl restart plugin_loader.service"));
        }
        let helper = normalized_decky_helper_script();
        let repair = helper.split_once("repair-unit-and-perms)").unwrap().1;
        assert!(repair.find("if LOADER_UID != 0").unwrap() < repair.find("os.fchown(svc_fd, 0, 0)").unwrap());
        assert!(repair.find("os.fchmod(svc_fd, 0o755)").unwrap() < repair.find("verify_plugin_loader_before_start").unwrap());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn decky_restart_preflight_rejects_links_without_changing_the_target() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let temp = crate::core::save_archive::StagingDirGuard::create_in(&std::env::temp_dir()).unwrap();
        let hb = temp.path.join("homebrew");
        let unit = temp.path.join("plugin_loader.service");
        std::fs::create_dir(&hb).unwrap();
        let target = temp.path.join("other");
        std::fs::create_dir(&target).unwrap();
        std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o777)).unwrap();
        symlink(&target, hb.join("services")).unwrap();
        let issue = decky_restart_blocker(&temp.path, &unit).unwrap();
        assert!(issue.contains("services") && issue.contains("无法安全自动修复"));
        assert_eq!(std::fs::metadata(target).unwrap().permissions().mode() & 0o777, 0o777);
        std::fs::remove_file(hb.join("services")).unwrap();
        assert!(decky_restart_blocker(&temp.path, &unit).unwrap().contains("正式版"));
        symlink("unexpected", &unit).unwrap();
        assert!(decky_restart_blocker(&temp.path, &unit).unwrap().contains("无法安全自动修复"));
    }

    #[test]
    fn missing_plug_repair_plan_preserves_local_loader_unless_invalid() {
        let mut report = DeckyRecoveryReport {
            retained_plugin_count: 3,
            settings_present: true,
            permissions_ok: true,
            ..Default::default()
        };
        assert_eq!(decky_icon_plan(&report, None).0, "stable");
        report.loader_binary_exists = true;
        assert_eq!(decky_icon_plan(&report, None).0, "stable");
        report.loader_binary_valid = true;
        assert_eq!(decky_icon_plan(&report, None).0, "repair");
        report.unit_exists = true;
        report.unit_enabled = true;
        report.unit_active = true;
        report.backend_listening = Some(true);
        assert_eq!(decky_icon_plan(&report, None).0, "cef");
        report.cef_enabled = true;
        assert_eq!(decky_icon_plan(&report, None).0, "verify");
        report.backend_listening = Some(false);
        assert_eq!(decky_icon_plan(&report, None).0, "repair");
        report.backend_listening = Some(true);
        report.crash_loop_detected = true;
        assert_eq!(decky_icon_plan(&report, None).0, "safe_mode");
        report.safe_mode_active = true;
        assert_eq!(decky_icon_plan(&report, None).0, "restore");
        report.port_1337_conflict = Some("busy".into());
        assert_eq!(decky_icon_plan(&report, None).0, "ports");
    }

    #[test]
    fn decky_repair_requires_live_backend_not_only_active_systemd() {
        let udp = "udp UNCONN 0 0 127.0.0.1:1337 0.0.0.0:*";
        assert!(!decky_backend_listening(udp));
        assert!(parse_ss_port_1337_conflict(udp, false).is_none());
        assert!(decky_backend_listening("tcp LISTEN 0 128 127.0.0.1:1337 0.0.0.0:*"));
        assert!(!decky_backend_listening("tcp LISTEN 0 128 127.0.0.1:8080 0.0.0.0:*"));
        let mut result = DeckyRecoveryActionResult {
            service_active: true,
            service_enabled: true,
            cef_enabled: true,
            ..Default::default()
        };
        assert!(decky_verification_problem(&result, None).is_some());
        result.backend_listening = Some(false);
        assert!(decky_verification_problem(&result, None).is_some());
        result.backend_listening = Some(true);
        assert!(decky_verification_problem(&result, None).is_none());
        let blocker = "服务目录权限复检失败";
        assert_eq!(decky_verification_problem(&result, Some(blocker)), Some(blocker));
        result.service_enabled = false;
        assert!(decky_verification_problem(&result, None).is_some());
        result.service_enabled = true;
        result.cef_enabled = false;
        assert!(decky_verification_problem(&result, None).is_some());
    }

    #[test]
    fn decky_upgrade_rejects_stale_mirrors_and_changed_targets() {
        let make = |v: &str| DeckyLoaderReleaseInfo {
            version: v.into(),
            sha256: "e8f10df8b2f7e213c70edf64567575bcffffe361518b03b5b023f1e9688560b5".into(),
            ..Default::default()
        };
        let stable = make("v4.0.0");
        let pre = make("v4.0.0-pre2");
        let old = make("v3.3.1");
        assert!(check_loader_target("stable", &stable, Some("v4.0.0"), Some("v4.0.0-pre2"), true).is_ok());
        assert!(check_loader_target("stable", &stable, Some("v4.0.1"), None, true).is_err());
        assert!(check_loader_target("stable", &old, None, None, true).is_err());
        assert!(check_loader_target("stable", &old, None, Some("4.0.0"), false).is_err());
        assert!(check_loader_target("prerelease", &pre, None, Some("4.0.0"), false).is_err());
        assert!(check_loader_target("stable", &pre, None, None, false).is_err());
        assert!(check_loader_target("prerelease", &make("4.0.1-pre1"), None, Some("4.0.0"), true).is_ok());
        assert!(loader_version("v4.0.0-pre10") > loader_version("v4.0.0-pre2"));
        let a = DeckyLoaderMirrors { stable: Some(stable.clone()), ..Default::default() };
        let b = DeckyLoaderMirrors { stable: Some(old), ..Default::default() };
        for (first, second) in [(&a, &b), (&b, &a)] {
            assert_eq!(freshest_stable(Some(first), Some(second)).unwrap().stable.unwrap().version, "v4.0.0");
        }
        let mut mismatched = stable;
        mismatched.sha256 = "00".repeat(32);
        assert!(check_loader_target("stable", &mismatched, None, None, true).is_err());
    }

    #[test]
    fn decky_repair_snapshots_settings_without_overwriting_bad_json_or_cef_marker() {
        let root = std::env::temp_dir().join(format!("lindeck_decky_backup_{}", Uuid::new_v4()));
        let home = root.join("home");
        let data_dir = root.join("data");
        assert!(snapshot_decky_settings(&home, &data_dir, false).unwrap().is_none());
        let settings = home.join("homebrew/settings");
        std::fs::create_dir_all(settings.join("TestPlugin")).unwrap();
        let loader = settings.join("loader.json");
        std::fs::write(&loader, "{bad json").unwrap();
        std::fs::write(settings.join("TestPlugin/config.json"), "{}").unwrap();
        let services = home.join("homebrew/services");
        std::fs::create_dir_all(&services).unwrap();
        std::fs::write(services.join("PluginLoader"), "loader").unwrap();
        std::fs::write(services.join("PluginLoader.new"), "unfinished").unwrap();
        std::fs::write(services.join(".loader.version"), "v3.3.1").unwrap();
        let archive = snapshot_decky_settings(&home, &data_dir, true).unwrap().unwrap();
        let mut f = File::open(&archive).unwrap();
        let (_, entries) = crate::core::save_archive::parse_zip_central_directory_with_limit(&mut f, 5).unwrap();
        assert_eq!(entries.len(), 4);
        assert!(entries.iter().any(|e| e.name == "services/PluginLoader"));
        assert!(entries.iter().any(|e| e.name == "services/.loader.version"));
        assert!(entries.iter().any(|e| e.name == "settings/TestPlugin/config.json"));
        assert!(entries.iter().any(|e| e.name == "settings/loader.json"));
        drop(f);
        assert!(sync_loader_json_branch_in(&settings, "stable").is_err());
        assert_eq!(std::fs::read_to_string(&loader).unwrap(), "{bad json");
        let steam = home.join(".local/share/Steam");
        assert!(toggle_cef_marker_in_steam_dir(&steam, true).unwrap());
        let marker = steam.join(".cef-enable-remote-debugging");
        std::fs::write(&marker, "existing").unwrap();
        assert!(toggle_cef_marker_in_steam_dir(&steam, true).unwrap());
        assert_eq!(std::fs::read_to_string(&marker).unwrap(), "existing");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&loader, settings.join("link")).unwrap();
            assert!(snapshot_decky_settings(&home, &data_dir, false).is_err());
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn verifies_elf64_x86_64_binary_and_syncs_loader_json_branch() {
        let dir = std::env::temp_dir().join(format!("lindeck_elf_test_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();

        // Construct valid minimal ELF64 LE x86_64 header
        let mut elf = vec![0u8; 256];
        elf[0..4].copy_from_slice(&[0x7F, b'E', b'L', b'F']);
        elf[4] = 2; // ELFCLASS64
        elf[5] = 1; // ELFDATA2LSB
        elf[18] = 0x3E; // EM_X86_64
        elf[19] = 0x00;

        let bin_path = dir.join("PluginLoader");
        std::fs::write(&bin_path, &elf).unwrap();
        let digest: [u8; 32] = Sha256::digest(&elf).into();

        let verified = verify_elf64_x86_64_and_sha256_min_size(&bin_path, &digest, 64).unwrap();
        assert_eq!(verified, encode_hex(&digest));

        // Non-x86_64 (ARM64 0xB7) must be rejected
        let mut arm_elf = elf.clone();
        arm_elf[18] = 0xB7;
        std::fs::write(&bin_path, &arm_elf).unwrap();
        let arm_digest: [u8; 32] = Sha256::digest(&arm_elf).into();
        assert!(verify_elf64_x86_64_and_sha256_min_size(&bin_path, &arm_digest, 64).is_err());

        // sync_loader_json_branch_in preserves unrelated keys
        let settings_dir = dir.join("settings");
        std::fs::create_dir_all(&settings_dir).unwrap();
        std::fs::write(
            settings_dir.join("loader.json"),
            r#"{"branch": 0, "disabled_plugins": ["Foo"], "developer": true}"#,
        )
        .unwrap();
        sync_loader_json_branch_in(&settings_dir, "prerelease").unwrap();
        let updated = std::fs::read_to_string(settings_dir.join("loader.json")).unwrap();
        let (branch, disabled) = parse_loader_json_state(&updated);
        assert_eq!(branch.as_deref(), Some("prerelease"));
        assert_eq!(disabled, vec!["Foo"]);
        assert!(updated.contains("\"developer\": true"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn deduplicates_decky_plugins_across_enabled_and_disabled_preferring_enabled() {
        let hb = std::env::temp_dir().join(format!("lindeck_dedup_plugins_{}", Uuid::new_v4()));
        let en_dir = hb.join("plugins").join("DemoPlugin");
        let dis_dir = hb.join("plugins_disabled").join("DemoPlugin");
        std::fs::create_dir_all(&en_dir).unwrap();
        std::fs::create_dir_all(&dis_dir).unwrap();

        std::fs::write(
            en_dir.join("plugin.json"),
            r#"{"name":"Demo Plugin","author":"LinDeck","version":"2.0.0","flags":[]}"#,
        )
        .unwrap();
        std::fs::write(
            dis_dir.join("plugin.json"),
            r#"{"name":"Demo Plugin","author":"LinDeck","version":"1.0.0","flags":[]}"#,
        )
        .unwrap();

        let plugins = scan_decky_plugins_in_homebrew(&hb);
        assert_eq!(plugins.len(), 1);
        assert_eq!(plugins[0].dir_name, "DemoPlugin");
        assert!(plugins[0].enabled);
        assert_eq!(plugins[0].version, "2.0.0");

        let _ = std::fs::remove_dir_all(&hb);
    }

    #[test]
    fn rejects_escaping_and_dangling_relative_symlinks_in_lsfg_and_plugins() {
        // Pure lexical containment check for relative symlinks
        assert!(lexical_resolve_under_root(Path::new("lib"), Path::new("libfoo.so.1")).is_some());
        assert!(lexical_resolve_under_root(Path::new("lib"), Path::new("../share/x")).is_some());
        assert!(lexical_resolve_under_root(Path::new("lib"), Path::new("../../etc/passwd")).is_none());
        assert!(lexical_resolve_under_root(Path::new("lib"), Path::new("/etc/passwd")).is_none());

        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;

            // Case 1: relative symlink inside payload_root/lib pointing to ../../secret.txt
            // (target exists inside staging_dir, outside payload_root -> MUST be rejected!)
            let staging = std::env::temp_dir().join(format!("lindeck_lsfg_esc_{}", Uuid::new_v4()));
            let payload = staging.join("lsfg-vk-2.0.0");
            std::fs::create_dir_all(payload.join("lib")).unwrap();
            std::fs::write(staging.join("secret.txt"), b"secret").unwrap();
            symlink("../../secret.txt", payload.join("lib/leak.so")).unwrap();

            let local_dest = staging.join("local_dest");
            let err = install_extracted_lsfg_tree(&staging, &local_dest).unwrap_err();
            assert!(matches!(err, CoreError::SecurityViolation(_)));
            let _ = std::fs::remove_dir_all(&staging);

            // Case 2: dangling relative symlink MUST be rejected
            let staging2 = std::env::temp_dir().join(format!("lindeck_lsfg_dang_{}", Uuid::new_v4()));
            let payload2 = staging2.join("lsfg-vk-2.0.0");
            std::fs::create_dir_all(payload2.join("lib")).unwrap();
            symlink("../../nonexistent", payload2.join("lib/dangling.so")).unwrap();
            assert!(matches!(
                install_extracted_lsfg_tree(&staging2, &staging2.join("local_dest")),
                Err(CoreError::SecurityViolation(_))
            ));
            let _ = std::fs::remove_dir_all(&staging2);

            // Case 3: valid intra-payload relative symlink SUCCEEDS
            let staging3 = std::env::temp_dir().join(format!("lindeck_lsfg_ok_{}", Uuid::new_v4()));
            let payload3 = staging3.join("lsfg-vk-2.0.0");
            std::fs::create_dir_all(payload3.join("lib")).unwrap();
            std::fs::write(payload3.join("lib/liblsfg.so.2"), b"so").unwrap();
            symlink("liblsfg.so.2", payload3.join("lib/liblsfg.so")).unwrap();
            let copied = install_extracted_lsfg_tree(&staging3, &staging3.join("local_dest")).unwrap();
            assert_eq!(copied, 2);
            let _ = std::fs::remove_dir_all(&staging3);
        }
    }
}
