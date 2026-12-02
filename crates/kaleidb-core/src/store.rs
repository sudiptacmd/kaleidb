//! Local persistence: one SQLite file (`kaleidb.db`, WAL mode) in the app data dir, shared by the
//! desktop app and the MCP server process. Passwords live in the OS keychain (service "kaleidb",
//! account = connection id).
//!
//! Keychain fallback: on systems without a keychain service (e.g. a Linux box with no Secret Service
//! running) `set_secret` stores the value in the `secrets` table of `kaleidb.db` instead, in PLAIN TEXT
//! (protected only by file permissions, 0600 on Unix). [`Store::secrets_fallback_used`] then returns
//! true so the UI can warn. `get_secret` checks the keychain first and then the table.
use crate::error::{Error, Result};
use crate::model::*;
use chrono::Utc;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use sqlx::{Row, SqlitePool};
use std::future::Future;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const KEYRING_SERVICE: &str = "kaleidb";
const HISTORY_CAP: i64 = 5000;

pub struct Store {
    pub dir: PathBuf,
    pool: SqlitePool,
    fallback_used: AtomicBool,
}

fn now() -> String {
    Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn db_err(e: sqlx::Error) -> Error {
    Error::Internal(format!("Local store error: {e}"))
}

/// Runs an async store call from sync code (the secret API is sync because keyring is sync).
fn block_on<F: Future + Send>(fut: F) -> Result<F::Output>
where
    F::Output: Send,
{
    use tokio::runtime::{Handle, RuntimeFlavor};
    let handle = Handle::try_current().map_err(|_| Error::Internal("No async runtime available".into()))?;
    if handle.runtime_flavor() == RuntimeFlavor::MultiThread {
        Ok(tokio::task::block_in_place(|| handle.block_on(fut)))
    } else {
        std::thread::scope(|s| {
            s.spawn(|| handle.block_on(fut))
                .join()
                .map_err(|_| Error::Internal("Secret lookup panicked".into()))
        })
    }
}

impl Store {
    /// Platform data dir, e.g. ~/.local/share/kaleidb, ~/Library/Application Support/dev.kaleidb.app. Overridable via KALEIDB_HOME.
    pub fn default_dir() -> PathBuf {
        if let Some(p) = std::env::var_os("KALEIDB_HOME").filter(|p| !p.is_empty()) {
            return PathBuf::from(p);
        }
        directories::ProjectDirs::from("dev", "kaleidb", "Kaleidb")
            .map(|d| d.data_dir().to_path_buf())
            .unwrap_or_else(|| std::env::temp_dir().join("kaleidb"))
    }

    pub async fn open(dir: PathBuf) -> Result<Self> {
        std::fs::create_dir_all(&dir).map_err(|e| Error::Internal(format!("Can't create {}: {e}", dir.display())))?;
        let path = dir.join("kaleidb.db");
        let opts = SqliteConnectOptions::new()
            .filename(&path)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Normal)
            .busy_timeout(Duration::from_secs(5));
        let pool = SqlitePoolOptions::new()
            .max_connections(4)
            .connect_with(opts)
            .await
            .map_err(db_err)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
        }
        let store = Store { dir, pool, fallback_used: AtomicBool::new(false) };
        store.migrate().await?;
        Ok(store)
    }

    async fn migrate(&self) -> Result<()> {
        const SCHEMA: &[&str] = &[
            "CREATE TABLE IF NOT EXISTS connections (id TEXT PRIMARY KEY, json TEXT NOT NULL, created_at TEXT NOT NULL, last_used_at TEXT)",
            "CREATE TABLE IF NOT EXISTS history (id TEXT PRIMARY KEY, connection_id TEXT NOT NULL, query TEXT NOT NULL, ran_at TEXT NOT NULL, duration_ms INTEGER NOT NULL, row_count INTEGER, error TEXT, source TEXT NOT NULL)",
            "CREATE INDEX IF NOT EXISTS history_conn_ran ON history (connection_id, ran_at)",
            "CREATE TABLE IF NOT EXISTS saved_queries (id TEXT PRIMARY KEY, json TEXT NOT NULL, updated_at TEXT NOT NULL)",
            "CREATE TABLE IF NOT EXISTS workbooks (id TEXT PRIMARY KEY, json TEXT NOT NULL)",
            "CREATE TABLE IF NOT EXISTS approvals (id TEXT PRIMARY KEY, connection_id TEXT NOT NULL, query TEXT NOT NULL, reasons TEXT NOT NULL, requested_at TEXT NOT NULL, client TEXT, status TEXT NOT NULL DEFAULT 'pending')",
            "CREATE TABLE IF NOT EXISTS secrets (id TEXT PRIMARY KEY, value TEXT NOT NULL)",
        ];
        for sql in SCHEMA {
            sqlx::query(*sql).execute(&self.pool).await.map_err(db_err)?;
        }
        Ok(())
    }

    // ---- connections ----

    pub async fn list_connections(&self) -> Result<Vec<ConnectionConfig>> {
        let rows = sqlx::query("SELECT json, created_at, last_used_at FROM connections ORDER BY created_at, rowid")
            .fetch_all(&self.pool)
            .await
            .map_err(db_err)?;
        rows.iter().map(Self::connection_from_row).collect()
    }

    fn connection_from_row(r: &sqlx::sqlite::SqliteRow) -> Result<ConnectionConfig> {
        let mut cfg: ConnectionConfig = serde_json::from_str(&r.get::<String, _>("json"))?;
        cfg.created_at = Some(r.get::<String, _>("created_at"));
        cfg.last_used_at = r.get::<Option<String>, _>("last_used_at");
        Ok(cfg)
    }

    pub async fn get_connection(&self, id: &str) -> Result<ConnectionConfig> {
        let row = sqlx::query("SELECT json, created_at, last_used_at FROM connections WHERE id = ?")
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .map_err(db_err)?;
        match row {
            Some(r) => Self::connection_from_row(&r),
            None => Err(Error::NotFound(format!("Connection {id} no longer exists"))),
        }
    }

    pub async fn save_connection(&self, cfg: &ConnectionConfig) -> Result<()> {
        let json = serde_json::to_string(cfg)?;
        let created = cfg.created_at.clone().unwrap_or_else(now);
        sqlx::query(
            "INSERT INTO connections (id, json, created_at, last_used_at) VALUES (?, ?, ?, ?)
             ON CONFLICT(id) DO UPDATE SET json = excluded.json",
        )
        .bind(&cfg.id)
        .bind(json)
        .bind(created)
        .bind(&cfg.last_used_at)
        .execute(&self.pool)
        .await
        .map_err(db_err)?;
        Ok(())
    }

    pub async fn delete_connection(&self, id: &str) -> Result<()> {
        sqlx::query("DELETE FROM connections WHERE id = ?").bind(id).execute(&self.pool).await.map_err(db_err)?;
        sqlx::query("DELETE FROM history WHERE connection_id = ?").bind(id).execute(&self.pool).await.map_err(db_err)?;
        let _ = self.set_secret(id, None);
        Ok(())
    }

    pub async fn touch_connection(&self, id: &str) -> Result<()> {
        sqlx::query("UPDATE connections SET last_used_at = ? WHERE id = ?")
            .bind(now())
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(db_err)?;
        Ok(())
    }

    // ---- secrets ----

    /// True once a secret had to be stored in the local DB because no OS keychain was available.
    pub fn secrets_fallback_used(&self) -> bool {
        self.fallback_used.load(Ordering::Relaxed)
    }

    /// OS keychain (service "kaleidb", account = connection id). None deletes.
    pub fn set_secret(&self, id: &str, secret: Option<&str>) -> Result<()> {
        self.set_secret_ex(id, secret).map(|_| ())
    }

    /// Like `set_secret`; returns true when the value went to the OS keychain, false when the plain-text
    /// DB fallback was used (see module docs).
    pub fn set_secret_ex(&self, id: &str, secret: Option<&str>) -> Result<bool> {
        let entry = keyring::Entry::new(KEYRING_SERVICE, id);
        match secret {
            Some(s) => {
                if let Ok(e) = &entry {
                    if e.set_password(s).is_ok() {
                        self.delete_fallback(id)?;
                        return Ok(true);
                    }
                }
                self.fallback_used.store(true, Ordering::Relaxed);
                tracing::warn!("OS keychain unavailable; storing the secret for {id} in the local database");
                let pool = self.pool.clone();
                let (id, s) = (id.to_string(), s.to_string());
                block_on(async move {
                    sqlx::query("INSERT INTO secrets (id, value) VALUES (?, ?) ON CONFLICT(id) DO UPDATE SET value = excluded.value")
                        .bind(id)
                        .bind(s)
                        .execute(&pool)
                        .await
                        .map_err(db_err)
                })??;
                Ok(false)
            }
            None => {
                if let Ok(e) = &entry {
                    let _ = e.delete_credential();
                }
                self.delete_fallback(id)?;
                Ok(true)
            }
        }
    }

    fn delete_fallback(&self, id: &str) -> Result<()> {
        let pool = self.pool.clone();
        let id = id.to_string();
        block_on(async move { sqlx::query("DELETE FROM secrets WHERE id = ?").bind(id).execute(&pool).await.map_err(db_err) })??;
        Ok(())
    }

    pub fn get_secret(&self, id: &str) -> Result<Option<String>> {
        if let Ok(e) = keyring::Entry::new(KEYRING_SERVICE, id) {
            if let Ok(p) = e.get_password() {
                return Ok(Some(p));
            }
        }
        let pool = self.pool.clone();
        let id = id.to_string();
        let row = block_on(async move {
            sqlx::query("SELECT value FROM secrets WHERE id = ?").bind(id).fetch_optional(&pool).await.map_err(db_err)
        })??;
        Ok(row.map(|r| r.get::<String, _>("value")))
    }

    // ---- history ----

    pub async fn add_history(&self, e: &HistoryEntry) -> Result<()> {
        sqlx::query("INSERT OR REPLACE INTO history (id, connection_id, query, ran_at, duration_ms, row_count, error, source) VALUES (?,?,?,?,?,?,?,?)")
            .bind(&e.id)
            .bind(&e.connection_id)
            .bind(&e.query)
            .bind(&e.ran_at)
            .bind(e.duration_ms as i64)
            .bind(e.row_count)
            .bind(&e.error)
            .bind(&e.source)
            .execute(&self.pool)
            .await
            .map_err(db_err)?;
        sqlx::query(
            "DELETE FROM history WHERE connection_id = ?1 AND rowid <= \
             (SELECT rowid FROM history WHERE connection_id = ?1 ORDER BY rowid DESC LIMIT 1 OFFSET ?2)",
        )
        .bind(&e.connection_id)
        .bind(HISTORY_CAP)
        .execute(&self.pool)
        .await
        .map_err(db_err)?;
        Ok(())
    }

    pub async fn list_history(&self, connection_id: Option<&str>, search: Option<&str>, limit: u32) -> Result<Vec<HistoryEntry>> {
        let pattern = search.filter(|s| !s.is_empty()).map(|s| {
            let esc = s.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_");
            format!("%{esc}%")
        });
        let rows = sqlx::query(
            "SELECT id, connection_id, query, ran_at, duration_ms, row_count, error, source FROM history \
             WHERE (?1 IS NULL OR connection_id = ?1) AND (?2 IS NULL OR query LIKE ?2 ESCAPE '\\') \
             ORDER BY ran_at DESC, rowid DESC LIMIT ?3",
        )
        .bind(connection_id)
        .bind(pattern)
        .bind(limit as i64)
        .fetch_all(&self.pool)
        .await
        .map_err(db_err)?;
        Ok(rows
            .iter()
            .map(|r| HistoryEntry {
                id: r.get("id"),
                connection_id: r.get("connection_id"),
                query: r.get("query"),
                ran_at: r.get("ran_at"),
                duration_ms: r.get::<i64, _>("duration_ms") as u64,
                row_count: r.get("row_count"),
                error: r.get("error"),
                source: r.get("source"),
            })
            .collect())
    }

    pub async fn clear_history(&self, connection_id: Option<&str>) -> Result<()> {
        sqlx::query("DELETE FROM history WHERE (?1 IS NULL OR connection_id = ?1)")
            .bind(connection_id)
            .execute(&self.pool)
            .await
            .map_err(db_err)?;
        Ok(())
    }

    // ---- saved queries ----

    pub async fn list_saved(&self) -> Result<Vec<SavedQuery>> {
        let rows = sqlx::query("SELECT json FROM saved_queries ORDER BY updated_at DESC, rowid DESC")
            .fetch_all(&self.pool)
            .await
            .map_err(db_err)?;
        rows.iter().map(|r| Ok(serde_json::from_str(&r.get::<String, _>("json"))?)).collect()
    }

    pub async fn save_query(&self, q: &SavedQuery) -> Result<()> {
        sqlx::query("INSERT INTO saved_queries (id, json, updated_at) VALUES (?,?,?) ON CONFLICT(id) DO UPDATE SET json = excluded.json, updated_at = excluded.updated_at")
            .bind(&q.id)
            .bind(serde_json::to_string(q)?)
            .bind(&q.updated_at)
            .execute(&self.pool)
            .await
            .map_err(db_err)?;
        Ok(())
    }

    pub async fn delete_saved(&self, id: &str) -> Result<()> {
        sqlx::query("DELETE FROM saved_queries WHERE id = ?").bind(id).execute(&self.pool).await.map_err(db_err)?;
        Ok(())
    }

    // ---- workbooks (opaque JSON; must carry a string "id") ----

    pub async fn list_workbooks(&self) -> Result<Vec<Workbook>> {
        let rows = sqlx::query("SELECT json FROM workbooks ORDER BY rowid").fetch_all(&self.pool).await.map_err(db_err)?;
        rows.iter().map(|r| Ok(serde_json::from_str(&r.get::<String, _>("json"))?)).collect()
    }

    pub async fn save_workbook(&self, wb: &Workbook) -> Result<()> {
        let id = wb
            .get("id")
            .and_then(|v| v.as_str())
            .ok_or_else(|| Error::Internal("Workbook needs a string id".into()))?;
        sqlx::query("INSERT INTO workbooks (id, json) VALUES (?, ?) ON CONFLICT(id) DO UPDATE SET json = excluded.json")
            .bind(id)
            .bind(serde_json::to_string(wb)?)
            .execute(&self.pool)
            .await
            .map_err(db_err)?;
        Ok(())
    }

    pub async fn delete_workbook(&self, id: &str) -> Result<()> {
        sqlx::query("DELETE FROM workbooks WHERE id = ?").bind(id).execute(&self.pool).await.map_err(db_err)?;
        Ok(())
    }

    // ---- MCP approvals ----

    /// MCP write approvals: the MCP process creates one and waits; the app lists and resolves them.
    pub async fn create_approval(&self, a: &PendingApproval) -> Result<()> {
        sqlx::query("INSERT INTO approvals (id, connection_id, query, reasons, requested_at, client, status) VALUES (?,?,?,?,?,?, 'pending')")
            .bind(&a.id)
            .bind(&a.connection_id)
            .bind(&a.query)
            .bind(serde_json::to_string(&a.reasons)?)
            .bind(&a.requested_at)
            .bind(&a.client)
            .execute(&self.pool)
            .await
            .map_err(db_err)?;
        Ok(())
    }

    /// Pending approvals only, oldest first.
    pub async fn list_approvals(&self) -> Result<Vec<PendingApproval>> {
        let rows = sqlx::query("SELECT id, connection_id, query, reasons, requested_at, client FROM approvals WHERE status = 'pending' ORDER BY requested_at, rowid")
            .fetch_all(&self.pool)
            .await
            .map_err(db_err)?;
        rows.iter()
            .map(|r| {
                Ok(PendingApproval {
                    id: r.get("id"),
                    connection_id: r.get("connection_id"),
                    query: r.get("query"),
                    reasons: serde_json::from_str(&r.get::<String, _>("reasons")).unwrap_or_default(),
                    requested_at: r.get("requested_at"),
                    client: r.get("client"),
                })
            })
            .collect()
    }

    pub async fn resolve_approval(&self, id: &str, approve: bool) -> Result<()> {
        sqlx::query("UPDATE approvals SET status = ? WHERE id = ? AND status = 'pending'")
            .bind(if approve { "approved" } else { "denied" })
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(db_err)?;
        Ok(())
    }

    /// Polls (every 300 ms) until resolved or timeout. Some(true) approved, Some(false) denied, None timed out
    /// (a timed-out request is marked denied so it disappears from the app).
    pub async fn wait_approval(&self, id: &str, timeout: Duration) -> Result<Option<bool>> {
        let deadline = tokio::time::Instant::now() + timeout;
        loop {
            let row = sqlx::query("SELECT status FROM approvals WHERE id = ?").bind(id).fetch_optional(&self.pool).await.map_err(db_err)?;
            match row.map(|r| r.get::<String, _>("status")).as_deref() {
                Some("approved") => return Ok(Some(true)),
                Some("denied") | None => return Ok(Some(false)),
                _ => {}
            }
            if tokio::time::Instant::now() >= deadline {
                self.resolve_approval(id, false).await?;
                return Ok(None);
            }
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
    }
}
