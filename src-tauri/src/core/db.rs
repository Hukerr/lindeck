use crate::core::error::{CoreError, CoreResult};
use crate::core::system_ops::validate_bento_target;
use crate::core::updater::{sanitize_owner_repo, UpdatePrefsState, DEFAULT_GITCODE_OWNER_REPO};
use chrono::Utc;
use parking_lot::Mutex;
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use uuid::Uuid;

const SETTINGS_KV_KEY: &str = "app_settings_v1";
const UPDATE_STATE_KV_KEY: &str = "update_state_v1";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct AppSettings {
    pub theme: String,
    pub dark_tint: String,
    pub minimize_to_tray_on_close: bool,
    pub overview_refresh_ms: u64,
    pub preferred_speedtest_node: String,
    pub ping_target: String,
    /// "auto" | "gitcode" | "github"
    pub update_source_pref: String,
    pub gitcode_repo: String,
    /// Stored only in local SQLite; cleared during config JSON export to prevent accidental leakage.
    pub gitcode_token: String,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: "dark".into(),
            dark_tint: "dusk".into(),
            minimize_to_tray_on_close: true,
            overview_refresh_ms: 2000,
            preferred_speedtest_node: "cloudflare".into(),
            ping_target: "1.1.1.1".into(),
            update_source_pref: "auto".into(),
            gitcode_repo: DEFAULT_GITCODE_OWNER_REPO.into(),
            gitcode_token: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct BentoShortcut {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    /// One of: "directory" | "appimage" | "desktop" | "script"
    pub kind: String,
    pub target: String,
    pub icon: String,
    pub sort_order: i64,
    pub created_at: String,
}

impl Default for BentoShortcut {
    fn default() -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            title: String::new(),
            subtitle: String::new(),
            kind: "directory".into(),
            target: String::new(),
            icon: "folder".into(),
            sort_order: 0,
            created_at: Utc::now().to_rfc3339(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AuditEntry {
    pub id: i64,
    pub timestamp: String,
    pub category: String,
    pub action: String,
    pub target: String,
    pub detail: String,
    pub freed_bytes: u64,
    pub status: String,
}

impl Default for AuditEntry {
    fn default() -> Self {
        Self {
            id: 0,
            timestamp: Utc::now().to_rfc3339(),
            category: "system".into(),
            action: String::new(),
            target: String::new(),
            detail: String::new(),
            freed_bytes: 0,
            status: "ok".into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DbStats {
    pub db_path: String,
    pub db_size_bytes: u64,
    pub journal_mode: String,
    pub audit_count: u64,
    pub shortcut_count: u64,
    pub total_freed_bytes: u64,
}

impl Default for DbStats {
    fn default() -> Self {
        Self {
            db_path: String::new(),
            db_size_bytes: 0,
            journal_mode: "wal".into(),
            audit_count: 0,
            shortcut_count: 0,
            total_freed_bytes: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ConfigExport {
    pub schema_version: u32,
    pub exported_at: String,
    pub settings: AppSettings,
    pub bento_shortcuts: Vec<BentoShortcut>,
}

impl Default for ConfigExport {
    fn default() -> Self {
        Self {
            schema_version: 1,
            exported_at: Utc::now().to_rfc3339(),
            settings: AppSettings::default(),
            bento_shortcuts: Vec::new(),
        }
    }
}

pub struct Database {
    path: PathBuf,
    conn: Mutex<Connection>,
}

impl Database {
    pub fn open(db_path: &Path) -> CoreResult<Self> {
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(db_path)?;
        let db = Self {
            path: db_path.to_path_buf(),
            conn: Mutex::new(conn),
        };
        db.init_schema()?;
        Ok(db)
    }

    fn init_schema(&self) -> CoreResult<()> {
        let conn = self.conn.lock();
        conn.execute_batch(
            r#"
            PRAGMA busy_timeout = 5000;
            PRAGMA journal_mode = WAL;
            PRAGMA synchronous = NORMAL;
            PRAGMA foreign_keys = ON;

            CREATE TABLE IF NOT EXISTS kv_store (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS audit_log (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                timestamp TEXT NOT NULL,
                category TEXT NOT NULL,
                action TEXT NOT NULL,
                target TEXT NOT NULL,
                detail TEXT NOT NULL,
                freed_bytes INTEGER NOT NULL DEFAULT 0,
                status TEXT NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_audit_timestamp ON audit_log(timestamp DESC);
            CREATE INDEX IF NOT EXISTS idx_audit_category ON audit_log(category);

            CREATE TABLE IF NOT EXISTS bento_shortcuts (
                id TEXT PRIMARY KEY,
                title TEXT NOT NULL,
                subtitle TEXT NOT NULL DEFAULT '',
                kind TEXT NOT NULL,
                target TEXT NOT NULL,
                icon TEXT NOT NULL DEFAULT 'rocket',
                sort_order INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL
            );
            "#,
        )?;

        // Seed sensible default desktop shortcuts only on first run.
        let seeded: Option<String> = conn
            .query_row(
                "SELECT value FROM kv_store WHERE key = 'bento_seeded_v1'",
                [],
                |row| row.get(0),
            )
            .ok();

        if seeded.is_none() {
            let now = Utc::now().to_rfc3339();
            let defaults = [
                (
                    "Steam 库目录",
                    "快速打开 Steam 数据目录",
                    "directory",
                    "~/.local/share/Steam",
                    "gamepad",
                    10i64,
                ),
                (
                    "Home 主目录",
                    "打开当前用户主目录",
                    "directory",
                    "~",
                    "home",
                    20i64,
                ),
                (
                    "下载目录",
                    "浏览 AppImage 与安装包",
                    "directory",
                    "~/Downloads",
                    "download",
                    30i64,
                ),
                (
                    "microSD 挂载",
                    "进入 /run/media 外置存储",
                    "directory",
                    "/run/media",
                    "hard-drive",
                    40i64,
                ),
            ];
            for (title, subtitle, kind, target, icon, order) in defaults {
                conn.execute(
                    "INSERT INTO bento_shortcuts (id, title, subtitle, kind, target, icon, sort_order, created_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                    params![
                        Uuid::new_v4().to_string(),
                        title,
                        subtitle,
                        kind,
                        target,
                        icon,
                        order,
                        &now
                    ],
                )?;
            }
            conn.execute(
                "INSERT OR REPLACE INTO kv_store (key, value, updated_at) VALUES ('bento_seeded_v1', 'true', ?1)",
                params![&now],
            )?;
        }

        Ok(())
    }

    pub fn get_kv<T: serde::de::DeserializeOwned + Default>(&self, key: &str) -> CoreResult<T> {
        let conn = self.conn.lock();
        Self::get_kv_conn(&conn, key)
    }

    fn get_kv_conn<T: serde::de::DeserializeOwned + Default>(
        conn: &Connection,
        key: &str,
    ) -> CoreResult<T> {
        let raw: Option<String> = conn
            .query_row(
                "SELECT value FROM kv_store WHERE key = ?1",
                params![key],
                |row| row.get(0),
            )
            .optional()?;
        match raw {
            Some(json) => Ok(serde_json::from_str(&json)?),
            None => Ok(T::default()),
        }
    }

    pub fn set_kv<T: Serialize>(&self, key: &str, value: &T) -> CoreResult<()> {
        let conn = self.conn.lock();
        Self::set_kv_conn(&conn, key, value)
    }

    /// Keep a read-modify-write in one transaction, including across SQLite connections.
    pub(crate) fn update_kv<T, R>(
        &self,
        key: &str,
        update: impl FnOnce(&mut T) -> CoreResult<R>,
    ) -> CoreResult<R>
    where
        T: serde::de::DeserializeOwned + Default + Serialize,
    {
        let mut conn = self.conn.lock();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut value = Self::get_kv_conn(&tx, key)?;
        let result = update(&mut value)?;
        Self::set_kv_conn(&tx, key, &value)?;
        tx.commit()?;
        Ok(result)
    }

    fn set_kv_conn<T: Serialize>(conn: &Connection, key: &str, value: &T) -> CoreResult<()> {
        let json = serde_json::to_string(value)?;
        let now = Utc::now().to_rfc3339();
        conn.execute(
            "INSERT OR REPLACE INTO kv_store (key, value, updated_at) VALUES (?1, ?2, ?3)",
            params![key, json, now],
        )?;
        Ok(())
    }

    pub fn get_settings(&self) -> CoreResult<AppSettings> {
        self.get_kv::<AppSettings>(SETTINGS_KV_KEY)
    }

    fn sanitize_settings(settings: &AppSettings) -> AppSettings {
        let mut sanitized = settings.clone();
        if !matches!(sanitized.theme.as_str(), "dark" | "light" | "system") {
            sanitized.theme = "dark".into();
        }
        if !matches!(sanitized.dark_tint.as_str(), "dusk" | "titanium" | "warm") {
            sanitized.dark_tint = "dusk".into();
        }
        sanitized.overview_refresh_ms = sanitized.overview_refresh_ms.clamp(1000, 10000);
        if sanitized.ping_target.trim().is_empty() {
            sanitized.ping_target = "1.1.1.1".into();
        }
        if !matches!(
            sanitized.update_source_pref.as_str(),
            "auto" | "gitcode" | "github"
        ) {
            sanitized.update_source_pref = "auto".into();
        }
        sanitized.gitcode_repo =
            sanitize_owner_repo(&sanitized.gitcode_repo, DEFAULT_GITCODE_OWNER_REPO);
        sanitized.gitcode_token = sanitized.gitcode_token.trim().to_string();
        sanitized
    }

    fn save_settings_conn(conn: &Connection, settings: &AppSettings) -> CoreResult<AppSettings> {
        let sanitized = Self::sanitize_settings(settings);
        Self::set_kv_conn(conn, SETTINGS_KV_KEY, &sanitized)?;
        Ok(sanitized)
    }

    pub fn save_settings(&self, settings: &AppSettings) -> CoreResult<AppSettings> {
        let conn = self.conn.lock();
        Self::save_settings_conn(&conn, settings)
    }

    pub fn get_update_prefs_state(&self) -> CoreResult<UpdatePrefsState> {
        self.get_kv::<UpdatePrefsState>(UPDATE_STATE_KV_KEY)
    }

    pub fn save_update_prefs_state(&self, state: &UpdatePrefsState) -> CoreResult<()> {
        self.set_kv(UPDATE_STATE_KV_KEY, state)
    }

    fn record_audit_conn(
        conn: &Connection,
        category: &str,
        action: &str,
        target: &str,
        detail: &str,
        freed_bytes: u64,
        status: &str,
    ) -> CoreResult<i64> {
        let now = Utc::now().to_rfc3339();
        conn.execute(
            "INSERT INTO audit_log (timestamp, category, action, target, detail, freed_bytes, status)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                now,
                category,
                action,
                target,
                detail,
                freed_bytes as i64,
                status
            ],
        )?;
        Ok(conn.last_insert_rowid())
    }

    pub fn record_audit(
        &self,
        category: &str,
        action: &str,
        target: &str,
        detail: &str,
        freed_bytes: u64,
        status: &str,
    ) -> CoreResult<i64> {
        let conn = self.conn.lock();
        Self::record_audit_conn(&conn, category, action, target, detail, freed_bytes, status)
    }

    pub fn list_audit(
        &self,
        category: Option<&str>,
        limit: usize,
    ) -> CoreResult<Vec<AuditEntry>> {
        let conn = self.conn.lock();
        let clamped_limit = limit.clamp(1, 500) as i64;
        let mut out = Vec::new();
        if let Some(cat) = category.filter(|c| !c.is_empty() && *c != "all") {
            let mut stmt = conn.prepare(
                "SELECT id, timestamp, category, action, target, detail, freed_bytes, status
                 FROM audit_log WHERE category = ?1 ORDER BY id DESC LIMIT ?2",
            )?;
            let rows = stmt.query_map(params![cat, clamped_limit], map_audit_row)?;
            for row in rows {
                out.push(row?);
            }
        } else {
            let mut stmt = conn.prepare(
                "SELECT id, timestamp, category, action, target, detail, freed_bytes, status
                 FROM audit_log ORDER BY id DESC LIMIT ?1",
            )?;
            let rows = stmt.query_map(params![clamped_limit], map_audit_row)?;
            for row in rows {
                out.push(row?);
            }
        }
        Ok(out)
    }

    pub fn list_shortcuts(&self) -> CoreResult<Vec<BentoShortcut>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT id, title, subtitle, kind, target, icon, sort_order, created_at
             FROM bento_shortcuts ORDER BY sort_order ASC, created_at ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(BentoShortcut {
                id: row.get(0)?,
                title: row.get(1)?,
                subtitle: row.get(2)?,
                kind: row.get(3)?,
                target: row.get(4)?,
                icon: row.get(5)?,
                sort_order: row.get(6)?,
                created_at: row.get(7)?,
            })
        })?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    fn upsert_shortcut_conn(conn: &Connection, mut item: BentoShortcut) -> CoreResult<BentoShortcut> {
        if item.title.trim().is_empty() {
            return Err(CoreError::InvalidInput("Shortcut title cannot be empty".into()));
        }
        let validated_target = validate_bento_target(item.kind.trim(), &item.target)?;
        item.target = validated_target;
        item.kind = item.kind.trim().to_string();
        item.title = item.title.trim().to_string();
        item.subtitle = item.subtitle.trim().to_string();
        if item.id.trim().is_empty() {
            item.id = Uuid::new_v4().to_string();
        }
        if item.created_at.trim().is_empty() {
            item.created_at = Utc::now().to_rfc3339();
        }
        if item.icon.trim().is_empty() {
            item.icon = "rocket".into();
        } else {
            item.icon = item.icon.trim().to_string();
        }

        conn.execute(
            "INSERT OR REPLACE INTO bento_shortcuts (id, title, subtitle, kind, target, icon, sort_order, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                &item.id,
                &item.title,
                &item.subtitle,
                &item.kind,
                &item.target,
                &item.icon,
                item.sort_order,
                &item.created_at
            ],
        )?;
        Ok(item)
    }

    pub fn upsert_shortcut(&self, item: BentoShortcut) -> CoreResult<BentoShortcut> {
        let conn = self.conn.lock();
        Self::upsert_shortcut_conn(&conn, item)
    }

    pub fn delete_shortcut(&self, id: &str) -> CoreResult<bool> {
        let conn = self.conn.lock();
        let affected = conn.execute("DELETE FROM bento_shortcuts WHERE id = ?1", params![id])?;
        Ok(affected > 0)
    }

    pub fn get_stats(&self) -> CoreResult<DbStats> {
        let conn = self.conn.lock();
        let journal_mode: String = conn
            .query_row("PRAGMA journal_mode", [], |r| r.get(0))
            .unwrap_or_else(|_| "unknown".into());
        let audit_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM audit_log", [], |r| r.get(0))
            .unwrap_or(0);
        let shortcut_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM bento_shortcuts", [], |r| r.get(0))
            .unwrap_or(0);
        let total_freed: i64 = conn
            .query_row("SELECT COALESCE(SUM(freed_bytes), 0) FROM audit_log", [], |r| {
                r.get(0)
            })
            .unwrap_or(0);

        let db_size_bytes = std::fs::metadata(&self.path).map(|m| m.len()).unwrap_or(0);

        Ok(DbStats {
            db_path: self.path.to_string_lossy().into_owned(),
            db_size_bytes,
            journal_mode,
            audit_count: audit_count.max(0) as u64,
            shortcut_count: shortcut_count.max(0) as u64,
            total_freed_bytes: total_freed.max(0) as u64,
        })
    }

    pub fn export_config(&self) -> CoreResult<String> {
        let mut settings = self.get_settings()?;
        // Never leak local private access tokens into exported JSON backups.
        settings.gitcode_token.clear();
        let export = ConfigExport {
            schema_version: 1,
            exported_at: Utc::now().to_rfc3339(),
            settings,
            bento_shortcuts: self.list_shortcuts()?,
        };
        Ok(serde_json::to_string_pretty(&export)?)
    }

    pub fn import_config(&self, json_str: &str) -> CoreResult<ConfigExport> {
        let mut parsed: ConfigExport = serde_json::from_str(json_str)?;

        let mut conn = self.conn.lock();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;

        // Preserve existing non-empty local gitcode_token when imported settings have empty token.
        let existing_settings = Self::get_kv_conn::<AppSettings>(&tx, SETTINGS_KV_KEY)?;
        if parsed.settings.gitcode_token.trim().is_empty()
            && !existing_settings.gitcode_token.trim().is_empty()
        {
            parsed.settings.gitcode_token = existing_settings.gitcode_token;
        }

        let saved_settings = Self::save_settings_conn(&tx, &parsed.settings)?;

        tx.execute("DELETE FROM bento_shortcuts", [])?;
        let mut saved_shortcuts = Vec::with_capacity(parsed.bento_shortcuts.len());
        for sc in parsed.bento_shortcuts {
            saved_shortcuts.push(Self::upsert_shortcut_conn(&tx, sc)?);
        }

        Self::record_audit_conn(
            &tx,
            "settings",
            "config_import",
            "kv_store",
            &format!("Imported settings and {} Bento shortcuts", saved_shortcuts.len()),
            0,
            "ok",
        )?;

        tx.commit()?;

        Ok(ConfigExport {
            schema_version: 1,
            exported_at: Utc::now().to_rfc3339(),
            settings: saved_settings,
            bento_shortcuts: saved_shortcuts,
        })
    }
}

fn map_audit_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<AuditEntry> {
    let freed: i64 = row.get(6)?;
    Ok(AuditEntry {
        id: row.get(0)?,
        timestamp: row.get(1)?,
        category: row.get(2)?,
        action: row.get(3)?,
        target: row.get(4)?,
        detail: row.get(5)?,
        freed_bytes: freed.max(0) as u64,
        status: row.get(7)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_db_path(label: &str) -> PathBuf {
        std::env::temp_dir().join(format!("lindeck_test_{}_{}.db", label, Uuid::new_v4()))
    }

    #[test]
    fn opens_wal_db_seeds_defaults_and_audits() {
        let path = temp_db_path("wal");
        let db = Database::open(&path).expect("open db");

        let stats = db.get_stats().expect("stats");
        assert_eq!(stats.journal_mode.to_lowercase(), "wal");
        assert!(stats.shortcut_count >= 4);

        let id = db
            .record_audit("steam", "clean_shadercache", "1091500", "Removed shader cache", 123_456, "ok")
            .expect("record audit");
        assert!(id > 0);

        let logs = db.list_audit(Some("steam"), 10).expect("list audit");
        assert_eq!(logs.len(), 1);
        assert_eq!(logs[0].freed_bytes, 123_456);

        let stats2 = db.get_stats().expect("stats2");
        assert_eq!(stats2.total_freed_bytes, 123_456);

        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(path.with_extension("db-wal"));
        let _ = std::fs::remove_file(path.with_extension("db-shm"));
    }

    #[test]
    fn kv_deserialization_survives_missing_fields_via_serde_default() {
        let partial_json = r#"{"theme":"light"}"#;
        let parsed: AppSettings = serde_json::from_str(partial_json).expect("partial deserialize");
        assert_eq!(parsed.theme, "light");
        assert_eq!(parsed.dark_tint, "dusk");
        assert!(parsed.minimize_to_tray_on_close);
        assert_eq!(parsed.overview_refresh_ms, 2000);
    }

    #[test]
    fn config_export_and_import_roundtrip() {
        let path = temp_db_path("cfg");
        let db = Database::open(&path).expect("open db");
        let mut s = db.get_settings().unwrap();
        s.dark_tint = "warm".into();
        db.save_settings(&s).unwrap();

        let exported = db.export_config().unwrap();
        let imported = db.import_config(&exported).unwrap();
        assert_eq!(imported.settings.dark_tint, "warm");
        assert!(!imported.bento_shortcuts.is_empty());

        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(path.with_extension("db-wal"));
        let _ = std::fs::remove_file(path.with_extension("db-shm"));
    }

    #[test]
    fn sets_busy_timeout_and_import_config_is_atomic_and_preserves_token() {
        let path = temp_db_path("import_atomic");
        let db = Database::open(&path).expect("open db");

        let busy_ms: i64 = db
            .conn
            .lock()
            .query_row("PRAGMA busy_timeout", [], |r| r.get(0))
            .expect("query busy_timeout");
        assert_eq!(busy_ms, 5000);

        let mut initial = db.get_settings().unwrap();
        initial.dark_tint = "dusk".into();
        initial.gitcode_token = "secret_pat_token_123".into();
        db.save_settings(&initial).unwrap();

        let original_shortcuts = db.list_shortcuts().unwrap();
        assert!(!original_shortcuts.is_empty());

        // Export strips gitcode_token; re-importing must preserve local non-empty token
        let exported = db.export_config().unwrap();
        assert!(!exported.contains("secret_pat_token_123"));
        let imported = db.import_config(&exported).unwrap();
        assert_eq!(imported.settings.gitcode_token, "secret_pat_token_123");
        assert_eq!(db.get_settings().unwrap().gitcode_token, "secret_pat_token_123");

        // Invalid shortcut target inside import_config must fail AND roll back both settings and shortcuts
        let bad_export = ConfigExport {
            schema_version: 1,
            exported_at: Utc::now().to_rfc3339(),
            settings: AppSettings {
                dark_tint: "titanium".into(),
                gitcode_token: String::new(),
                ..AppSettings::default()
            },
            bento_shortcuts: vec![BentoShortcut {
                id: "bad-1".into(),
                title: "Bad Script".into(),
                subtitle: String::new(),
                kind: "script".into(),
                target: "relative/evil.sh".into(),
                icon: "terminal".into(),
                sort_order: 1,
                created_at: Utc::now().to_rfc3339(),
            }],
        };
        let bad_json = serde_json::to_string(&bad_export).unwrap();
        assert!(db.import_config(&bad_json).is_err());

        // Verify rollback: settings & shortcuts remain intact
        let after_fail_settings = db.get_settings().unwrap();
        assert_eq!(after_fail_settings.dark_tint, "dusk");
        assert_eq!(after_fail_settings.gitcode_token, "secret_pat_token_123");
        assert_eq!(db.list_shortcuts().unwrap().len(), original_shortcuts.len());

        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(path.with_extension("db-wal"));
        let _ = std::fs::remove_file(path.with_extension("db-shm"));
    }
}
