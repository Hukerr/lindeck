use crate::core::archive::compress_entries_windows_style;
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
#[cfg(any(target_os = "linux", test))]
const DECKY_PLUGIN_HELPER_SCRIPT: &str = r#"#!/usr/bin/bash
set -euo pipefail

if [[ -z "${PKEXEC_UID:-}" ]] || ! [[ "${PKEXEC_UID}" =~ ^[0-9]+$ ]] || [[ "${PKEXEC_UID}" -eq 0 ]]; then
  echo "Must be invoked via pkexec by a non-root user" >&2
  exit 1
fi

USER_HOME="$(getent passwd "${PKEXEC_UID}" | cut -d: -f6)"
if [[ -z "${USER_HOME}" || "${USER_HOME}" == "/" || ! -d "${USER_HOME}" ]]; then
  echo "Failed to resolve valid user home directory" >&2
  exit 1
fi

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

restart_decky() {
  if systemctl list-unit-files plugin_loader.service --no-legend 2>/dev/null | grep -q "plugin_loader.service"; then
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
      start|stop|restart)
        systemctl "${SVC_ACT}" plugin_loader.service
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
    STAGING_SRC="${3:-}"
    if [[ -z "${STAGING_SRC}" || ! -d "${STAGING_SRC}" || -L "${STAGING_SRC}" ]]; then
      echo "Invalid staging directory" >&2
      exit 1
    fi
    REAL_SRC="$(realpath -e -- "${STAGING_SRC}")"
    REAL_HOME="$(realpath -e -- "${USER_HOME}")"
    case "${REAL_SRC}" in
      "${REAL_HOME}/"*"/lindeck/plugins/staging/"*)
        ;;
      *)
        echo "Staging path outside allowed lindeck staging directory" >&2
        exit 1
        ;;
    esac
    if [[ ! -f "${REAL_SRC}/plugin.json" || -L "${REAL_SRC}/plugin.json" ]]; then
      echo "Staging directory missing regular plugin.json" >&2
      exit 1
    fi

    mkdir -p -- "${PLUGINS_DIR}"
    REAL_PLUGINS="$(realpath -e -- "${PLUGINS_DIR}")"
    TARGET="${REAL_PLUGINS}/${DIR_NAME}"
    TMP_TARGET="${REAL_PLUGINS}/.${DIR_NAME}.lindeck_new.$$"
    OLD_TARGET="${REAL_PLUGINS}/.${DIR_NAME}.lindeck_old.$$"

    if [[ -L "${TARGET}" ]]; then
      echo "Refusing to overwrite symlink target" >&2
      exit 1
    fi

    rm -rf -- "${TMP_TARGET}" "${OLD_TARGET}"
    cp -a --no-dereference -- "${REAL_SRC}" "${TMP_TARGET}"
    chown -R root:root -- "${TMP_TARGET}"
    chmod -R a+rX -- "${TMP_TARGET}"

    if [[ -e "${TARGET}" ]]; then
      mv -- "${TARGET}" "${OLD_TARGET}"
    fi
    mv -- "${TMP_TARGET}" "${TARGET}"
    rm -rf -- "${OLD_TARGET}"

    if [[ -d "${DISABLED_DIR}/${DIR_NAME}" && ! -L "${DISABLED_DIR}/${DIR_NAME}" ]]; then
      rm -rf -- "${DISABLED_DIR}/${DIR_NAME}"
    fi

    if [[ "${ACTION}" == "install" ]]; then
      restart_decky
    fi
    ;;

  i18n-apply)
    DIR_NAME="${2:-}"
    STATE="${3:-}"
    STAGING_I18N="${4:-}"
    RESTART_MODE="${5:-}"
    validate_dir_name "${DIR_NAME}"
    check_homebrew_dirs
    case "${STATE}" in
      enabled) PARENT_DIR="${PLUGINS_DIR}" ;;
      disabled) PARENT_DIR="${DISABLED_DIR}" ;;
      *)
        echo "Invalid plugin state for i18n-apply: ${STATE}" >&2
        exit 1
        ;;
    esac
    if [[ -z "${STAGING_I18N}" || ! -d "${STAGING_I18N}" || -L "${STAGING_I18N}" ]]; then
      echo "Invalid i18n staging directory" >&2
      exit 1
    fi
    REAL_I18N="$(realpath -e -- "${STAGING_I18N}")"
    REAL_HOME="$(realpath -e -- "${USER_HOME}")"
    case "${REAL_I18N}" in
      "${REAL_HOME}/"*"/lindeck/plugins/staging/i18n-"*)
        ;;
      *)
        echo "i18n staging path outside allowed staging prefix" >&2
        exit 1
        ;;
    esac

    SRC_JS="${REAL_I18N}/dist/index.js"
    SRC_META="${REAL_I18N}/.lindeck-i18n.json"
    if [[ ! -f "${SRC_JS}" || -L "${SRC_JS}" ]]; then
      echo "Missing regular staged dist/index.js" >&2
      exit 1
    fi
    if [[ ! -f "${SRC_META}" || -L "${SRC_META}" ]]; then
      echo "Missing regular staged .lindeck-i18n.json" >&2
      exit 1
    fi
    JS_SIZE="$(stat -c '%s' -- "${SRC_JS}")"
    META_SIZE="$(stat -c '%s' -- "${SRC_META}")"
    if [[ "${JS_SIZE}" -gt 10485760 || "${META_SIZE}" -gt 65536 ]]; then
      echo "Staged i18n payload exceeds size limit" >&2
      exit 1
    fi

    TARGET_DIR="${PARENT_DIR}/${DIR_NAME}"
    TARGET_DIST="${TARGET_DIR}/dist"
    TARGET_JS="${TARGET_DIST}/index.js"
    TARGET_BACKUP="${TARGET_DIST}/index.js.lindeck-orig"
    TARGET_META="${TARGET_DIR}/.lindeck-i18n.json"
    for p in "${TARGET_DIR}" "${TARGET_DIST}" "${TARGET_JS}" "${TARGET_BACKUP}" "${TARGET_META}"; do
      if [[ -L "${p}" ]]; then
        echo "Refusing to operate on symlink path: ${p}" >&2
        exit 1
      fi
    done
    if [[ ! -d "${TARGET_DIR}" || ! -f "${TARGET_JS}" ]]; then
      echo "Target plugin dist/index.js not found: ${DIR_NAME}" >&2
      exit 1
    fi

    if [[ ! -f "${TARGET_BACKUP}" ]]; then
      TMP_BAK="${TARGET_DIST}/.index.js.bak.tmp.$$"
      cp -- "${TARGET_JS}" "${TMP_BAK}"
      chown root:root -- "${TMP_BAK}"
      chmod 0644 -- "${TMP_BAK}"
      mv -f -- "${TMP_BAK}" "${TARGET_BACKUP}"
    fi

    TMP_JS="${TARGET_DIST}/.index.js.i18n.tmp.$$"
    cp -- "${SRC_JS}" "${TMP_JS}"
    chown root:root -- "${TMP_JS}"
    chmod 0644 -- "${TMP_JS}"
    mv -f -- "${TMP_JS}" "${TARGET_JS}"

    TMP_META="${TARGET_DIR}/.lindeck-i18n.json.tmp.$$"
    cp -- "${SRC_META}" "${TMP_META}"
    chown root:root -- "${TMP_META}"
    chmod 0644 -- "${TMP_META}"
    mv -f -- "${TMP_META}" "${TARGET_META}"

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
      enabled) PARENT_DIR="${PLUGINS_DIR}" ;;
      disabled) PARENT_DIR="${DISABLED_DIR}" ;;
      *)
        echo "Invalid plugin state for i18n-restore: ${STATE}" >&2
        exit 1
        ;;
    esac
    TARGET_DIR="${PARENT_DIR}/${DIR_NAME}"
    TARGET_DIST="${TARGET_DIR}/dist"
    TARGET_JS="${TARGET_DIST}/index.js"
    TARGET_BACKUP="${TARGET_DIST}/index.js.lindeck-orig"
    TARGET_META="${TARGET_DIR}/.lindeck-i18n.json"
    for p in "${TARGET_DIR}" "${TARGET_DIST}" "${TARGET_JS}" "${TARGET_BACKUP}" "${TARGET_META}"; do
      if [[ -L "${p}" ]]; then
        echo "Refusing to operate on symlink path: ${p}" >&2
        exit 1
      fi
    done
    if [[ ! -f "${TARGET_BACKUP}" ]]; then
      echo "Backup file dist/index.js.lindeck-orig not found for ${DIR_NAME}" >&2
      exit 1
    fi

    TMP_RESTORE="${TARGET_DIST}/.index.js.restore.tmp.$$"
    cp -- "${TARGET_BACKUP}" "${TMP_RESTORE}"
    chown root:root -- "${TMP_RESTORE}"
    chmod 0644 -- "${TMP_RESTORE}"
    mv -f -- "${TMP_RESTORE}" "${TARGET_JS}"
    rm -f -- "${TARGET_BACKUP}" "${TARGET_META}"

    if [[ "${STATE}" == "enabled" && "${RESTART_MODE}" != "no-restart" ]]; then
      restart_decky
    fi
    ;;

  safe-mode-enable)
    MANIFEST_ARG="${2:-none}"
    check_homebrew_dirs
    mkdir -p -- "${DISABLED_DIR}"
    REAL_HOME="$(realpath -e -- "${USER_HOME}")"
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
      M_SIZE="$(stat -c '%s' -- "${STAGED_MANIFEST}")"
      if [[ "${M_SIZE}" -gt 65536 ]]; then
        echo "Safe-mode manifest exceeds size limit" >&2
        exit 1
      fi
    fi

    shift 2 || true
    if [[ "$#" -lt 1 ]]; then
      echo "No plugin directories specified for safe-mode-enable" >&2
      exit 1
    fi
    for d in "$@"; do
      validate_dir_name "${d}"
    done
    for d in "$@"; do
      SRC="${PLUGINS_DIR}/${d}"
      DST="${DISABLED_DIR}/${d}"
      if [[ -L "${SRC}" || -L "${DST}" ]]; then
        echo "Refusing symlink during safe-mode-enable: ${d}" >&2
        exit 1
      fi
      if [[ -d "${SRC}" ]]; then
        rm -rf -- "${DST}"
        mv -- "${SRC}" "${DST}"
      fi
    done

    if [[ -n "${STAGED_MANIFEST}" ]]; then
      MANIFEST_DST="${DISABLED_DIR}/.lindeck-safemode.json"
      if [[ -L "${MANIFEST_DST}" ]]; then
        echo "Refusing symlink safe-mode manifest destination" >&2
        exit 1
      fi
      TMP_SM="${DISABLED_DIR}/.lindeck-safemode.tmp.$$"
      cp -- "${STAGED_MANIFEST}" "${TMP_SM}"
      chown root:root -- "${TMP_SM}"
      chmod 0644 -- "${TMP_SM}"
      mv -f -- "${TMP_SM}" "${MANIFEST_DST}"
    fi
    restart_decky
    ;;

  safe-mode-restore)
    check_homebrew_dirs
    mkdir -p -- "${PLUGINS_DIR}"
    shift 1 || true
    for d in "$@"; do
      validate_dir_name "${d}"
    done
    for d in "$@"; do
      SRC="${DISABLED_DIR}/${d}"
      DST="${PLUGINS_DIR}/${d}"
      if [[ -L "${SRC}" || -L "${DST}" ]]; then
        echo "Refusing symlink during safe-mode-restore: ${d}" >&2
        exit 1
      fi
      if [[ -d "${SRC}" ]]; then
        rm -rf -- "${DST}"
        mv -- "${SRC}" "${DST}"
        chown -R root:root -- "${DST}"
        chmod -R a+rX -- "${DST}"
      fi
    done
    MANIFEST_DST="${DISABLED_DIR}/.lindeck-safemode.json"
    if [[ -f "${MANIFEST_DST}" && ! -L "${MANIFEST_DST}" ]]; then
      rm -f -- "${MANIFEST_DST}"
    fi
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
    SERVICES_DIR="${HOMEBREW_DIR}/services"
    LOADER_BIN="${SERVICES_DIR}/PluginLoader"
    if [[ -L "${SERVICES_DIR}" || -L "${LOADER_BIN}" ]]; then
      echo "Refusing symlink services directory or PluginLoader binary" >&2
      exit 1
    fi
    if [[ ! -f "${LOADER_BIN}" ]]; then
      echo "PluginLoader binary not found at ${LOADER_BIN}" >&2
      exit 1
    fi
    LOADER_UID="$(stat -c '%u' -- "${LOADER_BIN}")"
    if [[ "${LOADER_UID}" != "0" ]]; then
      echo "Refusing to start non-root-owned PluginLoader (uid=${LOADER_UID}); please run explicit installer" >&2
      exit 1
    fi
    chown root:root -- "${SERVICES_DIR}" "${LOADER_BIN}"
    chmod 0755 -- "${SERVICES_DIR}" "${LOADER_BIN}"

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

    TMP_UNIT="/etc/systemd/system/.plugin_loader.service.tmp.$$"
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
    mv -f -- "${TMP_UNIT}" "${UNIT_DST}"

    ATOMIC_DIR="/etc/atomic-update.conf.d"
    ATOMIC_DST="${ATOMIC_DIR}/lindeck-decky-loader.conf"
    if [[ ! -L "${ATOMIC_DIR}" && ! -L "${ATOMIC_DST}" ]]; then
      if [[ -d "${ATOMIC_DIR}" || -d "/usr/lib/atomic-update.conf.d" ]] || grep -qi '^ID=steamos' /etc/os-release 2>/dev/null; then
        mkdir -p -- "${ATOMIC_DIR}"
        chown root:root -- "${ATOMIC_DIR}"
        chmod 0755 -- "${ATOMIC_DIR}"
        TMP_AT="${ATOMIC_DIR}/.lindeck-decky-loader.conf.tmp.$$"
        cat > "${TMP_AT}" <<'EOF'
# Preserve Decky Loader systemd service across SteamOS RAUC atomic updates
/etc/systemd/system/plugin_loader.service
/etc/systemd/system/multi-user.target.wants/plugin_loader.service
EOF
        chown root:root -- "${TMP_AT}"
        chmod 0644 -- "${TMP_AT}"
        mv -f -- "${TMP_AT}" "${ATOMIC_DST}"
      fi
    fi

    USER_GID="$(getent passwd "${PKEXEC_UID}" | cut -d: -f4)"
    if [[ "${USER_GID}" =~ ^[0-9]+$ ]]; then
      for udir in "${HOMEBREW_DIR}/settings" "${HOMEBREW_DIR}/data" "${HOMEBREW_DIR}/logs"; do
        if [[ -d "${udir}" && ! -L "${udir}" ]]; then
          chown -R -- "${PKEXEC_UID}:${USER_GID}" "${udir}"
        fi
      done
    fi

    systemctl daemon-reload
    systemctl enable --now plugin_loader.service
    systemctl restart plugin_loader.service
    ;;

  disable)
    DIR_NAME="${2:-}"
    validate_dir_name "${DIR_NAME}"
    check_homebrew_dirs
    mkdir -p -- "${DISABLED_DIR}"
    SRC="${PLUGINS_DIR}/${DIR_NAME}"
    DST="${DISABLED_DIR}/${DIR_NAME}"
    if [[ ! -d "${SRC}" || -L "${SRC}" ]]; then
      echo "Enabled plugin directory not found: ${DIR_NAME}" >&2
      exit 1
    fi
    if [[ -L "${DST}" ]]; then
      echo "Refusing symlink destination" >&2
      exit 1
    fi
    rm -rf -- "${DST}"
    mv -- "${SRC}" "${DST}"
    restart_decky
    ;;

  enable)
    DIR_NAME="${2:-}"
    validate_dir_name "${DIR_NAME}"
    check_homebrew_dirs
    mkdir -p -- "${PLUGINS_DIR}"
    SRC="${DISABLED_DIR}/${DIR_NAME}"
    DST="${PLUGINS_DIR}/${DIR_NAME}"
    if [[ ! -d "${SRC}" || -L "${SRC}" ]]; then
      echo "Disabled plugin directory not found: ${DIR_NAME}" >&2
      exit 1
    fi
    if [[ -L "${DST}" ]]; then
      echo "Refusing symlink destination" >&2
      exit 1
    fi
    rm -rf -- "${DST}"
    mv -- "${SRC}" "${DST}"
    chown -R root:root -- "${DST}"
    chmod -R a+rX -- "${DST}"
    restart_decky
    ;;

  uninstall)
    DIR_NAME="${2:-}"
    validate_dir_name "${DIR_NAME}"
    check_homebrew_dirs
    REMOVED=0
    if [[ -d "${PLUGINS_DIR}/${DIR_NAME}" && ! -L "${PLUGINS_DIR}/${DIR_NAME}" ]]; then
      rm -rf -- "${PLUGINS_DIR}/${DIR_NAME}"
      REMOVED=1
    fi
    if [[ -d "${DISABLED_DIR}/${DIR_NAME}" && ! -L "${DISABLED_DIR}/${DIR_NAME}" ]]; then
      rm -rf -- "${DISABLED_DIR}/${DIR_NAME}"
      REMOVED=1
    fi
    if [[ "${REMOVED}" -eq 0 ]]; then
      echo "Plugin directory not found: ${DIR_NAME}" >&2
      exit 1
    fi
    restart_decky
    ;;

  *)
    echo "Unsupported action: ${ACTION}" >&2
    exit 1
    ;;
esac
"#;

/// Compile-time constant setup script invoked via ONE user-approved `pkexec` prompt
/// to install or cleanly remove the root-owned helper (`/etc/lindeck/decky-plugin-op.sh`),
/// least-privilege Polkit rule (`/etc/polkit-1/rules.d/49-lindeck-decky.rules`),
/// and SteamOS atomic-update persistence drop-in (`/etc/atomic-update.conf.d/lindeck-polkit.conf`).
/// Never writes to SteamOS read-only root (`/usr`).
#[cfg(any(target_os = "linux", test))]
const DECKY_POLKIT_SETUP_SCRIPT: &str = r#"#!/usr/bin/bash
set -euo pipefail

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
if [[ -z "${USER_HOME}" || "${USER_HOME}" == "/" || ! -d "${USER_HOME}" ]]; then
  echo "Failed to resolve valid user home directory" >&2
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

    ACTUAL_SHA="$(sha256sum -- "${REAL_SRC}" | awk '{print $1}')"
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

    TMP_HELPER="${HELPER_DIR}/.decky-plugin-op.tmp.$$"
    cp -- "${REAL_SRC}" "${TMP_HELPER}"
    chown root:root -- "${TMP_HELPER}"
    chmod 0755 -- "${TMP_HELPER}"
    mv -f -- "${TMP_HELPER}" "${HELPER_DST}"

    if ! "${HELPER_DST}" ping >/dev/null 2>&1; then
      rm -f -- "${HELPER_DST}"
      rmdir -- "${HELPER_DIR}" 2>/dev/null || true
      echo "无法直接执行 ${HELPER_DST}（/etc 分区可能带有 noexec 挂载限制），已自动回滚" >&2
      exit 1
    fi

    TMP_RULE="${POLKIT_DIR}/.49-lindeck-decky.rules.tmp.$$"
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
    mv -f -- "${TMP_RULE}" "${RULE_DST}"

    STEAMOS_PERSIST="false"
    if [[ -d "${ATOMIC_DIR}" || -d "/usr/lib/atomic-update.conf.d" ]] || grep -qi '^ID=steamos' /etc/os-release 2>/dev/null; then
      mkdir -p -- "${ATOMIC_DIR}"
      chown root:root -- "${ATOMIC_DIR}"
      chmod 0755 -- "${ATOMIC_DIR}"
      TMP_ATOMIC="${ATOMIC_DIR}/.lindeck-polkit.conf.tmp.$$"
      cat > "${TMP_ATOMIC}" <<'EOF'
# Preserve LinDeck passwordless Decky plugin helper and Polkit rule across SteamOS atomic updates
/etc/lindeck
/etc/polkit-1/rules.d/49-lindeck-decky.rules
EOF
      chown root:root -- "${TMP_ATOMIC}"
      chmod 0644 -- "${TMP_ATOMIC}"
      mv -f -- "${TMP_ATOMIC}" "${ATOMIC_DST}"
      STEAMOS_PERSIST="true"
    fi

    TMP_MARKER="${HELPER_DIR}/.polkit-enabled.json.tmp.$$"
    cat > "${TMP_MARKER}" <<EOF
{"schema_version":1,"user":"${USER_NAME}","helper_sha256":"${ACTUAL_SHA}","rule_path":"${RULE_DST}","steamos_persist":${STEAMOS_PERSIST}}
EOF
    chown root:root -- "${TMP_MARKER}"
    chmod 0644 -- "${TMP_MARKER}"
    mv -f -- "${TMP_MARKER}" "${MARKER_DST}"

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
if [[ -z "${USER_HOME}" || "${USER_HOME}" == "/" || ! -d "${USER_HOME}" ]]; then
  echo "Failed to resolve valid user home directory" >&2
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

# Re-verify SHA-256 and ELF magic inside root to prevent TOCTOU swaps
ACTUAL_SHA="$(sha256sum -- "${REAL_SRC}" | awk '{print $1}')"
if [[ "${ACTUAL_SHA}" != "${EXPECTED_SHA}" ]]; then
  echo "PluginLoader SHA-256 verification failed inside root" >&2
  exit 1
fi

ELF_MAGIC="$(od -An -tx1 -N4 -- "${REAL_SRC}" | tr -d ' \t\r\n')"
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

mkdir -p -- "${HOMEBREW_DIR}" "${SERVICES_DIR}" "${HOMEBREW_DIR}/plugins" "${HOMEBREW_DIR}/settings" "${HOMEBREW_DIR}/data" "${HOMEBREW_DIR}/logs"
chown root:root -- "${SERVICES_DIR}"
chmod 0755 -- "${SERVICES_DIR}"

TMP_BIN="${SERVICES_DIR}/.PluginLoader.tmp.$$"
cp -- "${REAL_SRC}" "${TMP_BIN}"
chown root:root -- "${TMP_BIN}"
chmod 0755 -- "${TMP_BIN}"
if command -v chcon >/dev/null 2>&1 && command -v getenforce >/dev/null 2>&1; then
  if [[ "$(getenforce 2>/dev/null || true)" == "Enforcing" ]]; then
    chcon -t bin_t -- "${TMP_BIN}" || true
  fi
fi
mv -f -- "${TMP_BIN}" "${LOADER_DST}"

TMP_VER="${SERVICES_DIR}/.loader.version.tmp.$$"
printf '%s\n' "${VERSION}" > "${TMP_VER}"
chown root:root -- "${TMP_VER}"
chmod 0644 -- "${TMP_VER}"
mv -f -- "${TMP_VER}" "${VERSION_DST}"

TMP_UNIT="/etc/systemd/system/.plugin_loader.service.tmp.$$"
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
mv -f -- "${TMP_UNIT}" "${UNIT_DST}"

if [[ -d "${ATOMIC_DIR}" || -d "/usr/lib/atomic-update.conf.d" ]] || grep -qi '^ID=steamos' /etc/os-release 2>/dev/null; then
  mkdir -p -- "${ATOMIC_DIR}"
  chown root:root -- "${ATOMIC_DIR}"
  chmod 0755 -- "${ATOMIC_DIR}"
  TMP_AT="${ATOMIC_DIR}/.lindeck-decky-loader.conf.tmp.$$"
  cat > "${TMP_AT}" <<'EOF'
# Preserve Decky Loader systemd service across SteamOS RAUC atomic updates
/etc/systemd/system/plugin_loader.service
/etc/systemd/system/multi-user.target.wants/plugin_loader.service
EOF
  chown root:root -- "${TMP_AT}"
  chmod 0644 -- "${TMP_AT}"
  mv -f -- "${TMP_AT}" "${ATOMIC_DST}"
fi

# Strictly preserve plugins/, settings/, data/, logs/; repair user ownership on user-owned dirs
for udir in "${HOMEBREW_DIR}/settings" "${HOMEBREW_DIR}/data" "${HOMEBREW_DIR}/logs"; do
  if [[ -d "${udir}" && ! -L "${udir}" ]]; then
    chown -R -- "${PKEXEC_UID}:${USER_GID}" "${udir}"
  fi
done

systemctl daemon-reload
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
    /// "lindeck_patched" | "needs_repatch" | "native_zh" | "steam_tokens" | "patch_available" | "english_only"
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
        if p.port != 8080 {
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
    let authority = rest.split('/').next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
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

fn verify_no_escaping_symlinks(root: &Path) -> CoreResult<()> {
    let root_canon = std::fs::canonicalize(root)?;
    let mut stack = vec![root_canon.clone()];
    let mut visited = 0usize;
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
            } else if meta.is_dir() {
                stack.push(p);
            }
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
    home.join(".local/share/Steam/.cef-enable-remote-debugging")
        .exists()
        || home.join(".steam/steam/.cef-enable-remote-debugging").exists()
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

    for (subdir, enabled) in [("plugins", true), ("plugins_disabled", false)] {
        let parent = homebrew_dir.join(subdir);
        let Ok(entries) = std::fs::read_dir(&parent) else {
            continue;
        };
        for entry in entries.flatten() {
            if let Some(item) =
                read_single_decky_plugin(&entry.path(), &settings_root, enabled, &packs)
            {
                plugins.push(item);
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
            copy_lsfg_subdir_recursive(&src_path, &dst_path, make_exec_by_default, copied_count)?;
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
    let mut copied = 0usize;

    for (src_name, dst_name, exec_default) in [
        ("bin", "bin", true),
        ("lib", "lib", false),
        ("lib64", "lib", false),
        ("share", "share", false),
    ] {
        let src_sub = payload_root.join(src_name);
        if src_sub.is_dir() {
            copy_lsfg_subdir_recursive(&src_sub, &local_root.join(dst_name), exec_default, &mut copied)?;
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

/// Start, stop, or restart `plugin_loader.service` via strictly allowlisted `pkexec systemctl`
/// (or via the root-owned Polkit passwordless helper when enabled).
pub fn set_decky_service_state(action: &str) -> CoreResult<DeckyServiceResult> {
    let args = validate_pkexec_systemctl_action_args(action, "plugin_loader.service")?;
    let clean_action = action.trim().to_string();

    #[cfg(target_os = "linux")]
    {
        let pw_status = inspect_decky_passwordless_status();
        if pw_status.enabled && !pw_status.needs_refresh {
            run_static_decky_helper(&["service", &clean_action])?;
        } else {
            let out = host_command("pkexec")
                .args(&args)
                .output()
                .map_err(|e| CoreError::CommandFailed(format!("无法调用 pkexec: {}", e)))?;

            if !out.status.success() {
                let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
                return Err(CoreError::CommandFailed(if stderr.is_empty() {
                    "管理员授权已取消或执行失败（如未设置 deck 密码，请先在终端运行 passwd）".into()
                } else {
                    stderr
                }));
            }
        }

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
        let _ = (args, clean_action);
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
            if meta.file_type().is_symlink() {
                return Err(CoreError::SecurityViolation(
                    "拒绝操作符号链接类型的 CEF 标记文件".into(),
                ));
            }
        }
        std::fs::write(&marker, b"")?;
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
            if !tok.is_empty() && cur_host == initial_host {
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

#[cfg(target_os = "linux")]
fn refresh_i18n_packs_cache_linux(
    meta: &I18nPacksMeta,
    preferred_source: &str,
    gitcode_token: &str,
) {
    let cache_dir = resolve_plugin_cache_dir();
    if std::fs::create_dir_all(&cache_dir).is_err() {
        return;
    }
    let cache_path = cache_dir.join(I18N_PACKS_CACHE_FILE);
    let expected_sha = meta.sha256.trim().to_lowercase();

    // Skip download if local cache already matches remote SHA-256
    if !expected_sha.is_empty() {
        if let Ok(existing_bytes) = std::fs::read(&cache_path) {
            let digest: [u8; 32] = Sha256::digest(&existing_bytes).into();
            if encode_hex(&digest).eq_ignore_ascii_case(&expected_sha) {
                return;
            }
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
                let sha_ok = if let Some(expected_digest) = decode_hex_32(&expected_sha) {
                    let actual_digest: [u8; 32] = Sha256::digest(&bytes).into();
                    bool::from(actual_digest.ct_eq(&expected_digest))
                } else {
                    expected_sha.is_empty()
                };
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
                    decky_loader: chosen.decky_loader,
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
fn ensure_static_polkit_setup_script() -> CoreResult<PathBuf> {
    let script = normalized_polkit_setup_script();
    write_static_script_to_bin("decky-polkit-setup.sh", &script)
}

#[cfg(target_os = "linux")]
fn ensure_static_decky_loader_install_script() -> CoreResult<PathBuf> {
    let script = normalized_decky_loader_install_script();
    write_static_script_to_bin("decky-loader-install.sh", &script)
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
            let setup_src = ensure_static_polkit_setup_script()?;
            let expected_sha = decky_helper_script_sha256();
            let helper_src_str = helper_src.to_string_lossy().into_owned();

            let out = host_command("pkexec")
                .arg("/usr/bin/bash")
                .arg(&setup_src)
                .args(["enable", &helper_src_str, &expected_sha])
                .output()
                .map_err(|e| {
                    CoreError::CommandFailed(format!("无法调用 pkexec 开启免密管理: {}", e))
                })?;

            if !out.status.success() {
                let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
                return Err(CoreError::CommandFailed(if stderr.is_empty() {
                    "管理员授权已取消或开启免密失败（如未设置 deck 用户密码，请先在终端执行 passwd）"
                        .into()
                } else {
                    stderr
                }));
            }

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
                let setup_src = ensure_static_polkit_setup_script()?;
                let out = host_command("pkexec")
                    .arg("/usr/bin/bash")
                    .arg(&setup_src)
                    .arg("disable")
                    .output()
                    .map_err(|e| {
                        CoreError::CommandFailed(format!("无法调用 pkexec 关闭免密管理: {}", e))
                    })?;
                if !out.status.success() {
                    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
                    return Err(CoreError::CommandFailed(if stderr.is_empty() {
                        "管理员授权已取消或关闭免密失败".into()
                    } else {
                        stderr
                    }));
                }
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
    let pw_status = inspect_decky_passwordless_status();
    let mut cmd = host_command("pkexec");
    if pw_status.enabled && !pw_status.needs_refresh {
        cmd.arg(ROOT_DECKY_HELPER_PATH);
    } else {
        let helper_path = ensure_static_decky_helper_script()?;
        cmd.arg("/usr/bin/bash").arg(&helper_path);
    }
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
    Ok(())
}

#[cfg(target_os = "linux")]
fn stage_and_deploy_plugin_zip_linux(
    zip_path: &Path,
    source_used: &str,
    sha256_hex: Option<String>,
    auto_localize: bool,
    restart_after: bool,
) -> CoreResult<PluginInstallResult> {
    let zip_str = zip_path.to_string_lossy().into_owned();
    let inspection = inspect_archive(&zip_str)?;
    if !inspection.can_extract {
        return Err(CoreError::CommandFailed(
            inspection
                .missing_tool_hint
                .unwrap_or_else(|| "无法读取或解压该插件 ZIP 文件".into()),
        ));
    }

    let home = resolve_home_dir();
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
    run_static_decky_helper(&[install_action, &staged.dir_name, &staged_root_str])?;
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
        let action = if enable { "enable" } else { "disable" };
        run_static_decky_helper(&[action, &safe_dir])?;

        let homebrew = resolve_home_dir().join("homebrew");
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
                Ok((_, Some(meta))) => {
                    let state_str = if plugin.enabled { "enabled" } else { "disabled" };
                    let stage_str = staging_i18n.to_string_lossy().into_owned();
                    match run_static_decky_helper(&[
                        "i18n-apply",
                        &plugin.dir_name,
                        state_str,
                        &stage_str,
                        "no-restart",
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
        std::fs::read_to_string(&loader_path)
            .ok()
            .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default()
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
pub fn parse_ss_port_1337_conflict(ss_output: &str) -> Option<String> {
    let ports = parse_ss_listening(ss_output);
    for p in ports {
        if p.port != 1337 {
            continue;
        }
        let proc_lower = p.process.trim().to_lowercase();
        if matches!(proc_lower.as_str(), "pluginloader" | "plugin_loader") {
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

/// Pure read-only (0 root) 7-point Post-SteamOS-Update Decky Recovery & Forensics diagnosis.
pub fn diagnose_decky_recovery(
    gitcode_repo_raw: &str,
    gitcode_token: &str,
) -> DeckyRecoveryReport {
    let checked_at = Utc::now().to_rfc3339();
    let home = resolve_home_dir();
    let homebrew_dir = home.join("homebrew");
    let loader_bin = homebrew_dir.join("services").join("PluginLoader");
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

    let catalog = fetch_plugin_catalog(gitcode_repo_raw, gitcode_token);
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
        if loader_binary_exists && !loader_binary_root_owned {
            perm_issues.push("PluginLoader 二进制文件归属非 root，受保护服务将拒绝直接拉起".into());
        }
        for sub in ["settings", "data", "logs"] {
            let p = homebrew_dir.join(sub);
            if let Ok(m) = std::fs::symlink_metadata(&p) {
                if !m.file_type().is_symlink() && m.is_dir() && m.uid() != cur_uid {
                    perm_issues.push(format!(
                        "~/homebrew/{} 目录归属异常（uid={}，应为当前用户）",
                        sub,
                        m.uid()
                    ));
                }
            }
        }

        let ss_out = host_command("ss")
            .args(["-tulpnH"])
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
            .unwrap_or_default();
        let p8080 = parse_ss_port_8080_conflict(&ss_out);
        let p1337 = parse_ss_port_1337_conflict(&ss_out);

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
    for disabled_name in &loader_disabled_plugins {
        if let Some(inst) = match_installed_plugin_by_hint(disabled_name, &installed_plugins) {
            if seen_culprits.insert(inst.dir_name.to_ascii_lowercase()) {
                culprit_plugins.push(DeckyCulpritPlugin {
                    dir_name: inst.dir_name.clone(),
                    name: inst.name.clone(),
                    source: "loader_disabled".into(),
                    reason: "该插件此前曾在游戏模式崩溃保护页被 Decky 自动停用".into(),
                    sample_line: format!("loader.json disabled_plugins: {}", disabled_name),
                });
            }
        }
    }

    let target_mirror_ver = if loader_branch.as_deref() == Some("prerelease") {
        mirrored_prerelease_version
            .as_deref()
            .or(mirrored_stable_version.as_deref())
    } else {
        mirrored_stable_version.as_deref()
    };
    let loader_update_available = match (installed_loader_version.as_deref(), target_mirror_ver) {
        (Some(cur), Some(latest)) => is_newer_version(
            cur.trim_start_matches(['v', 'V']),
            latest.trim_start_matches(['v', 'V']),
        ),
        _ => false,
    };

    let permissions_ok = permission_issues.is_empty();
    let mut checks = Vec::with_capacity(7);
    let mut recommended_actions = Vec::new();

    // Check 1: Systemd Service & Ports
    if !loader_binary_exists && !unit_exists {
        checks.push(SteamCheckItem {
            id: "decky_service".into(),
            title: "Decky 后台服务".into(),
            status: "error".into(),
            summary: "尚未检测到 Decky Loader 主程序与系统服务".into(),
            detail: "可通过「一键安装/恢复 Decky（国内镜像）」直连安装正式版，完整保留已有插件配置。".into(),
        });
        recommended_actions.push("点击「一键安装/恢复 Decky（正式版）」通过国内镜像部署 Decky Loader".into());
    } else if !unit_exists || unit_masked || !unit_active || !unit_enabled {
        let reason = if unit_masked {
            "Decky 服务被系统屏蔽 (masked)"
        } else if !unit_exists {
            "Decky 后台服务文件被 SteamOS 系统更新清掉了（插件与数据完好）"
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
                .push("点击「极速修复服务与注入开关」（免下载，1 秒重建服务与 SteamOS 保留清单）".into());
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
            detail: "Steam 客户端已允许 Decky 在游戏模式右侧快捷菜单挂载插件入口。".into(),
        });
    } else {
        checks.push(SteamCheckItem {
            id: "decky_cef".into(),
            title: "游戏模式注入开关 (CEF)".into(),
            status: "error".into(),
            summary: "缺少 .cef-enable-remote-debugging 标记（插件图标会消失）".into(),
            detail: "Steam 客户端重置后可能丢失该文件，点击「极速修复服务与注入开关」即可零密码重建。".into(),
        });
        recommended_actions.push("重建 Steam CEF 远程调试标记文件以恢复插件图标".into());
    }

    // Check 3: Decky Core Version & Steam Channel
    let is_steam_beta = steam_beta_channel
        .as_deref()
        .map(|s| !s.is_empty() && !s.eq_ignore_ascii_case("public"))
        .unwrap_or(false);
    if loader_update_available {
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
    } else if is_steam_beta && loader_branch.as_deref() != Some("prerelease") && crash_loop_detected {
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
            detail: "可点击「仅停用疑似故障插件」或「一键进入安全模式」（绝不删除插件配置与存档）。".into(),
        });
        if !culprit_plugins.is_empty() {
            recommended_actions.push(format!(
                "临时停用疑似冲突插件（{}）或进入「安全模式」验证",
                names.join("、")
            ));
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
            detail: "下次 SteamOS 系统更新后会自动保留 plugin_loader.service，不再丢失插件入口。".into(),
        });
    } else {
        checks.push(SteamCheckItem {
            id: "decky_atomic_keep".into(),
            title: "SteamOS 更新防丢失保护".into(),
            status: "warn".into(),
            summary: "未配置 SteamOS 更新保留清单（官方脚本默认不写此文件）".into(),
            detail: "点击「极速修复服务与注入开关」即可补齐保留规则，防止下次 SteamOS 更新后 Decky 再次消失。".into(),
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
            detail: "settings / data / logs 均归属当前用户，PluginLoader 权限完整。".into(),
        });
    } else {
        checks.push(SteamCheckItem {
            id: "decky_perms".into(),
            title: "目录与权限完整性".into(),
            status: "error".into(),
            summary: format!("检测到 {} 项目录权限漂移", permission_issues.len()),
            detail: permission_issues.join("；"),
        });
        recommended_actions.push("修复 ~/homebrew 目录权限以消除插件 PermissionError".into());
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
            "当前尚未安装 Decky Loader，可通过国内镜像一键安装正式版".into(),
        )
    } else if has_error {
        (
            "broken".into(),
            "检测到 Decky 服务、注入开关或崩溃异常，按下方推荐方案即可 1 键无损恢复".into(),
        )
    } else if has_warn {
        (
            "degraded".into(),
            "Decky 基础服务在线，但发现可优化项（防丢失保护 / 可更新插件或核心版本）".into(),
        )
    } else {
        (
            "healthy".into(),
            "Decky Loader 与已装插件全部健康，且已开启 SteamOS 更新防丢失保护".into(),
        )
    };

    DeckyRecoveryReport {
        checked_at,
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
    }
}

/// Fast 1-click service, CEF marker, SteamOS atomic-keep, and permissions repair (zero download!).
/// Security invariant: invokes Tier-1 `repair-unit-and-perms`, which ONLY starts `plugin_loader.service`
/// when `~/homebrew/services/PluginLoader` is ALREADY a regular file owned by `root:root`.
pub fn repair_decky_service_and_cef() -> CoreResult<DeckyRecoveryActionResult> {
    #[cfg(target_os = "linux")]
    {
        let home = resolve_home_dir();
        let steam_dir = home.join(".local/share/Steam");
        let cef_enabled = toggle_cef_marker_in_steam_dir(&steam_dir, true)?;

        let loader_json_raw =
            std::fs::read_to_string(home.join("homebrew/settings/loader.json")).unwrap_or_default();
        let (branch, _) = parse_loader_json_state(&loader_json_raw);
        let channel = if branch.as_deref() == Some("prerelease") {
            "prerelease"
        } else {
            "stable"
        };

        run_static_decky_helper(&["repair-unit-and-perms", channel])?;

        let service_active = is_systemd_unit_active("plugin_loader.service");
        let service_enabled = is_systemd_unit_enabled("plugin_loader.service");
        let atomic_keep_written = Path::new(STEAMOS_ATOMIC_DECKY_LOADER_KEEP_PATH).is_file();

        let message = format!(
            "已完成极速修复：CEF 注入开关已开启、plugin_loader 服务已重建并{}（{}），原有插件与配置 100% 保留",
            if service_active { "正常运行" } else { "写入完成" },
            if atomic_keep_written {
                "已写入 SteamOS 更新防丢失保护"
            } else {
                "目录权限已修正"
            }
        );

        Ok(DeckyRecoveryActionResult {
            ok: service_active,
            action: "repair_service_and_cef".into(),
            channel: Some(channel.into()),
            version: std::fs::read_to_string(home.join("homebrew/services/.loader.version"))
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            source_used: None,
            sha256_hex: None,
            service_active,
            service_enabled,
            atomic_keep_written,
            cef_enabled,
            message,
        })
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
    gitcode_repo_raw: &str,
    gitcode_token: &str,
) -> CoreResult<DeckyRecoveryActionResult> {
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

        let home = resolve_home_dir();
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
        let cef_enabled = toggle_cef_marker_in_steam_dir(&home.join(".local/share/Steam"), true)?;

        // Tier-2 explicit `pkexec` prompt (NEVER in Polkit passwordless rules!)
        let installer_script = ensure_static_decky_loader_install_script()?;
        let staged_bin_str = staged_bin.to_string_lossy().into_owned();
        let out = host_command("pkexec")
            .arg("/usr/bin/bash")
            .arg(&installer_script)
            .args([
                clean_channel.as_str(),
                &staged_bin_str,
                &verified_sha,
                clean_version,
            ])
            .output()
            .map_err(|e| {
                CoreError::CommandFailed(format!("无法调用 pkexec 安装 Decky Loader: {}", e))
            })?;

        if !out.status.success() {
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
            return Err(CoreError::CommandFailed(if stderr.is_empty() {
                "管理员授权已取消或 Decky Loader 安装失败（如未设置 deck 密码请先执行 passwd）"
                    .into()
            } else {
                stderr
            }));
        }

        // Sync user-owned ~/homebrew/settings/loader.json["branch"] in userspace
        let _ = sync_loader_json_branch_in(&home.join("homebrew/settings"), &clean_channel);

        let service_active = is_systemd_unit_active("plugin_loader.service");
        let service_enabled = is_systemd_unit_enabled("plugin_loader.service");
        let atomic_keep_written = Path::new(STEAMOS_ATOMIC_DECKY_LOADER_KEEP_PATH).is_file();

        let channel_zh = if clean_channel == "prerelease" {
            "抢先测试版 (Pre-Release)"
        } else {
            "正式版 (Stable)"
        };
        let message = format!(
            "已通过{}无损安装 Decky Loader {} ({})，{}，原有全部插件与配置完整保留",
            chosen_source_label,
            channel_zh,
            clean_version,
            if service_active {
                "服务已启动运行"
            } else {
                "服务已注册"
            }
        );

        Ok(DeckyRecoveryActionResult {
            ok: service_active,
            action: format!("install_loader_{}", clean_channel),
            channel: Some(clean_channel),
            version: Some(clean_version.to_string()),
            source_used: Some(chosen_source_label),
            sha256_hex: Some(verified_sha),
            service_active,
            service_enabled,
            atomic_keep_written,
            cef_enabled,
            message,
        })
    }

    #[cfg(not(target_os = "linux"))]
    {
        let _ = (clean_channel, gitcode_repo_raw, gitcode_token);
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

        let mut restarted_decky = false;
        if updated_count > 0 && run_static_decky_helper(&["service", "restart"]).is_ok() {
            restarted_decky = is_systemd_unit_active("plugin_loader.service");
        }

        let total = items.len();
        let message = format!(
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
            for d in &dirs_to_restore {
                argv.push(d.as_str());
            }
            run_static_decky_helper(&argv)?;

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

        // Reject HTTP downgrade, non-443 port, rogue host, cross-source host, and credentials
        assert!(validate_plugin_download_url("http://gitcode.com/a.zip", "gitcode").is_err());
        assert!(validate_plugin_download_url("https://github.com:8443/a.zip", "github").is_err());
        assert!(validate_plugin_download_url("https://evil.example.com/a.zip", "github").is_err());
        assert!(validate_plugin_download_url("https://evil.example.com/a.zip", "gitcode").is_err());
        assert!(validate_plugin_download_url("https://user@github.com/a.zip", "github").is_err());
        assert!(validate_plugin_download_url("https://gitcode.com/a.zip", "github").is_err());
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
        let setup = normalized_polkit_setup_script();

        // Strict LF line endings so Linux shebang execution never fails with CRLF
        assert!(helper.starts_with("#!/usr/bin/bash\n"));
        assert!(setup.starts_with("#!/usr/bin/bash\n"));
        assert!(!helper.contains('\r'));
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
        ] {
            assert!(helper.contains(required), "helper missing {}", required);
        }

        // CRITICAL SECURITY INVARIANT: passwordless helper MUST NEVER overwrite PluginLoader binary
        assert!(!helper.contains("install-loader"));
        assert!(!helper.contains("PluginLoader.tmp"));

        // Explicit non-passwordless loader installer MUST use LF, re-verify SHA-256 + ELF magic inside root,
        // lock services dir to root:root 0755, write atomic-update keep list, and NEVER touch Polkit rules
        let loader_installer = normalized_decky_loader_install_script();
        assert!(loader_installer.starts_with("#!/usr/bin/bash\n"));
        assert!(!loader_installer.contains('\r'));
        for required in [
            "sha256sum",
            "7f454c46",
            "chown root:root -- \"${SERVICES_DIR}\"",
            "chmod 0755 -- \"${SERVICES_DIR}\"",
            "lindeck-decky-loader.conf",
            "plugin_loader.service",
            "staging/loader-",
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
            "sha256sum",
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
        assert!(parse_ss_port_1337_conflict(ss_conflict).is_some());
        let ss_ok = r#"tcp LISTEN 0 128 127.0.0.1:1337 0.0.0.0:* users:(("PluginLoader",pid=900,fd=9))"#;
        assert!(parse_ss_port_1337_conflict(ss_ok).is_none());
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
}
