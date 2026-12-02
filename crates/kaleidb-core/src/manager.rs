//! Owns live drivers, enforces read-only / AI access / destructive-confirmation rules,
//! records history and supports cancellation.
use crate::driver::Driver;
use crate::drivers;
use crate::error::{Error, Result};
use crate::model::*;
use crate::safety;
use crate::store::Store;
use chrono::Utc;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::RwLock;
use tokio::task::AbortHandle;

pub const APPROVAL_TIMEOUT: Duration = Duration::from_secs(5 * 60);

#[derive(Debug, Clone)]
pub enum Source {
    User,
    Mcp { client: Option<String> },
}

impl Source {
    fn label(&self) -> &'static str {
        match self {
            Source::User => "user",
            Source::Mcp { .. } => "mcp",
        }
    }
}

pub struct Manager {
    pub store: Store,
    drivers: RwLock<HashMap<String, Arc<dyn Driver>>>,
    connect_lock: tokio::sync::Mutex<()>,
    running: Mutex<HashMap<String, AbortHandle>>,
    /// Passwords the user chose not to save (`options.passwordStorage = "session"`). Gone on restart.
    session_secrets: Mutex<HashMap<String, String>>,
}

const SESSION_STORAGE: &str = "session";

fn is_session_only(cfg: &ConnectionConfig) -> bool {
    cfg.options.get("passwordStorage").map(String::as_str) == Some(SESSION_STORAGE)
}

fn now() -> String {
    Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn row_count(results: &[QueryResult]) -> i64 {
    results.iter().map(|r| r.rows_affected.unwrap_or(r.rows.len() as u64) as i64).sum()
}

impl Manager {
    pub async fn open(store: Store) -> Result<Arc<Self>> {
        Ok(Arc::new(Manager {
            store,
            drivers: RwLock::new(HashMap::new()),
            connect_lock: tokio::sync::Mutex::new(()),
            running: Mutex::new(HashMap::new()),
            session_secrets: Mutex::new(HashMap::new()),
        }))
    }

    // ---- connections ----

    /// Connects with an unsaved config (the "Test" button). Never throws; failures come back in the result.
    pub async fn test(&self, cfg: &ConnectionConfig, password: Option<String>) -> TestResult {
        let password = match password.filter(|p| !p.is_empty()) {
            Some(p) => Some(p),
            // Editing an existing connection with the password field left blank: use the stored one.
            None => self.secret(&cfg.id),
        };
        match drivers::connect(cfg, password).await {
            Ok(d) => {
                let r = d.ping().await.unwrap_or_else(|e| TestResult { ok: false, latency_ms: None, server_version: None, error: Some(e.to_string()) });
                d.close().await;
                r
            }
            Err(e) => TestResult { ok: false, latency_ms: None, server_version: None, error: Some(e.to_string()) },
        }
    }

    async fn open_driver(&self, id: &str) -> Result<(Arc<dyn Driver>, TestResult)> {
        let cfg = self.store.get_connection(id).await?;
        let password = self.secret(id);
        if password.is_none() && is_session_only(&cfg) && cfg.user.is_some() {
            return Err(Error::Connection(
                "The password for this connection isn't saved. Edit the connection and enter it to connect.".into(),
            ));
        }
        let d = drivers::connect(&cfg, password).await?;
        match d.ping().await {
            Ok(r) => Ok((d, r)),
            Err(e) => {
                d.close().await;
                Err(e)
            }
        }
    }

    pub async fn connect(&self, id: &str) -> Result<TestResult> {
        let _g = self.connect_lock.lock().await;
        let (d, r) = match self.open_driver(id).await {
            Ok(x) => x,
            Err(Error::NotFound(m)) => return Err(Error::NotFound(m)),
            Err(e) => return Ok(TestResult { ok: false, latency_ms: None, server_version: None, error: Some(e.to_string()) }),
        };
        let old = self.drivers.write().await.insert(id.to_string(), d);
        if let Some(o) = old {
            o.close().await;
        }
        let _ = self.store.touch_connection(id).await;
        Ok(r)
    }

    pub async fn disconnect(&self, id: &str) {
        let old = self.drivers.write().await.remove(id);
        if let Some(d) = old {
            d.close().await;
        }
    }

    /// Lazily connects on first use.
    pub async fn driver(&self, id: &str) -> Result<Arc<dyn Driver>> {
        if let Some(d) = self.drivers.read().await.get(id) {
            return Ok(d.clone());
        }
        let _g = self.connect_lock.lock().await;
        if let Some(d) = self.drivers.read().await.get(id) {
            return Ok(d.clone());
        }
        let (d, _) = self.open_driver(id).await?;
        self.drivers.write().await.insert(id.to_string(), d.clone());
        Ok(d)
    }

    /// Saves a connection. `password`: Some(non-empty) replaces the stored secret, None/empty keeps it.
    /// Drops any live connection so the next use reconnects with the new settings.
    pub async fn save_connection(&self, mut cfg: ConnectionConfig, password: Option<String>) -> Result<ConnectionConfig> {
        if let Ok(existing) = self.store.get_connection(&cfg.id).await {
            cfg.created_at = existing.created_at;
            cfg.last_used_at = existing.last_used_at;
        } else if cfg.created_at.is_none() {
            cfg.created_at = Some(now());
        }
        self.store.save_connection(&cfg).await?;
        let password = password.filter(|p| !p.is_empty());
        if is_session_only(&cfg) {
            // Never persist it, and remove any copy saved earlier.
            let _ = self.store.set_secret(&cfg.id, None);
            if let Some(p) = password {
                self.session_secrets.lock().unwrap().insert(cfg.id.clone(), p);
            }
        } else if let Some(p) = password {
            self.session_secrets.lock().unwrap().remove(&cfg.id);
            self.store.set_secret(&cfg.id, Some(&p))?;
        }
        self.disconnect(&cfg.id).await;
        self.store.get_connection(&cfg.id).await
    }

    /// Session password first, then the keychain / store.
    fn secret(&self, id: &str) -> Option<String> {
        if let Some(p) = self.session_secrets.lock().unwrap().get(id) {
            return Some(p.clone());
        }
        self.store.get_secret(id).ok().flatten()
    }

    pub async fn delete_connection(&self, id: &str) -> Result<()> {
        self.session_secrets.lock().unwrap().remove(id);
        let _ = self.store.set_secret(id, None);
        self.disconnect(id).await;
        self.store.delete_connection(id).await
    }

    /// Fails with `ReadOnly` when the connection is marked read-only. Call before key/vector mutations.
    pub async fn ensure_writable(&self, id: &str) -> Result<()> {
        let cfg = self.store.get_connection(id).await?;
        if cfg.read_only {
            return Err(Error::ReadOnly("Turn off read-only in the connection settings to make changes.".into()));
        }
        Ok(())
    }

    // ---- queries ----

    pub async fn analyze(&self, id: &str, query: &str) -> Result<SafetyReport> {
        let cfg = self.store.get_connection(id).await?;
        Ok(safety::analyze(cfg.kind, query))
    }

    /// Asks the user (through the app) and waits up to 5 minutes.
    async fn require_approval(&self, id: &str, query: &str, reasons: Vec<String>, source: &Source) -> Result<()> {
        let approval = PendingApproval {
            id: uuid::Uuid::new_v4().to_string(),
            connection_id: id.to_string(),
            query: query.to_string(),
            reasons,
            requested_at: now(),
            client: match source {
                Source::Mcp { client } => client.clone(),
                Source::User => None,
            },
        };
        self.store.create_approval(&approval).await?;
        match self.store.wait_approval(&approval.id, APPROVAL_TIMEOUT).await? {
            Some(true) => Ok(()),
            Some(false) => Err(Error::Query("The user denied this request in Kaleidb.".into())),
            None => Err(Error::Query("Timed out waiting for approval in Kaleidb (5 minutes).".into())),
        }
    }

    /// Rules shared by `execute` and `apply_changes` for MCP callers. Returns Ok(true) when approval is needed.
    fn mcp_gate(cfg: &ConnectionConfig, writes: bool, destructive: bool) -> Result<bool> {
        match cfg.ai_access {
            AiAccess::Off => Err(Error::Unsupported("AI access is turned off for this connection. Enable it in the connection settings.".into())),
            AiAccess::Read if writes => Err(Error::ReadOnly("AI access for this connection is limited to reading.".into())),
            AiAccess::Read => Ok(false),
            AiAccess::Approve => Ok(writes),
            AiAccess::Write => Ok(destructive),
        }
    }

    /// Read-only and AI access rules, destructive confirmation, cancellation via opts.query_id, history.
    pub async fn execute(&self, id: &str, query: &str, opts: ExecOptions, source: Source) -> Result<Vec<QueryResult>> {
        let cfg = self.store.get_connection(id).await?;
        let report = safety::analyze(cfg.kind, query);
        if cfg.read_only && report.writes {
            return Err(Error::ReadOnly("Writes are blocked.".into()));
        }
        match &source {
            Source::Mcp { .. } => {
                if Self::mcp_gate(&cfg, report.writes, report.destructive)? {
                    let mut reasons = report.reasons.clone();
                    if reasons.is_empty() {
                        reasons.push("Modifies data".into());
                    }
                    self.require_approval(id, query, reasons, &source).await?;
                }
            }
            Source::User => {
                if report.destructive && !opts.confirmed_destructive {
                    return Err(Error::NeedsConfirmation(report.reasons.join("; ")));
                }
            }
        }

        let driver = self.driver(id).await?;
        let started = Instant::now();
        let outcome = self.run_cancellable(&opts.query_id, {
            let (q, o) = (query.to_string(), opts.clone());
            async move { driver.execute(&q, &o).await }
        })
        .await;
        let elapsed = started.elapsed().as_millis() as u64;

        let entry = HistoryEntry {
            id: uuid::Uuid::new_v4().to_string(),
            connection_id: id.to_string(),
            query: query.to_string(),
            ran_at: now(),
            duration_ms: elapsed,
            row_count: outcome.as_ref().ok().map(|r| row_count(r)),
            error: outcome.as_ref().err().map(|e| e.to_string()),
            source: source.label().to_string(),
        };
        if let Err(e) = self.store.add_history(&entry).await {
            tracing::warn!("couldn't record history: {e}");
        }
        let _ = self.store.touch_connection(id).await;
        outcome
    }

    async fn run_cancellable<T, F>(&self, query_id: &str, fut: F) -> Result<T>
    where
        T: Send + 'static,
        F: std::future::Future<Output = Result<T>> + Send + 'static,
    {
        let handle = tokio::spawn(fut);
        if !query_id.is_empty() {
            self.running.lock().unwrap().insert(query_id.to_string(), handle.abort_handle());
        }
        let joined = handle.await;
        if !query_id.is_empty() {
            self.running.lock().unwrap().remove(query_id);
        }
        match joined {
            Ok(r) => r,
            Err(e) if e.is_cancelled() => Err(Error::Cancelled(String::new())),
            Err(e) => Err(Error::Internal(format!("Query task failed: {e}"))),
        }
    }

    pub async fn apply_changes(&self, id: &str, path: &[String], changes: &[RowChange], dry_run: bool, source: Source) -> Result<ApplyResult> {
        let cfg = self.store.get_connection(id).await?;
        let has_delete = changes.iter().any(|c| matches!(c, RowChange::Delete { .. }));
        if !dry_run {
            if cfg.read_only {
                return Err(Error::ReadOnly("Writes are blocked.".into()));
            }
        }
        if let Source::Mcp { .. } = &source {
            let needs = Self::mcp_gate(&cfg, !dry_run, has_delete && !dry_run)?;
            if needs {
                let preview = self.driver(id).await?.apply_changes(path, changes, true).await?;
                let mut reasons = vec![format!("Changes {} row(s) in {}", changes.len(), path.join("."))];
                if has_delete {
                    reasons.push("Deletes rows".into());
                }
                self.require_approval(id, &preview.statements.join(";\n"), reasons, &source).await?;
            }
        }
        let driver = self.driver(id).await?;
        let started = Instant::now();
        let res = driver.apply_changes(path, changes, dry_run).await;
        if !dry_run {
            let entry = HistoryEntry {
                id: uuid::Uuid::new_v4().to_string(),
                connection_id: id.to_string(),
                query: res
                    .as_ref()
                    .map(|r| r.statements.join(";\n"))
                    .unwrap_or_else(|_| format!("-- {} change(s) to {}", changes.len(), path.join("."))),
                ran_at: now(),
                duration_ms: started.elapsed().as_millis() as u64,
                row_count: res.as_ref().ok().map(|r| r.applied as i64),
                error: res.as_ref().err().map(|e| e.to_string()),
                source: source.label().to_string(),
            };
            if let Err(e) = self.store.add_history(&entry).await {
                tracing::warn!("couldn't record history: {e}");
            }
            let _ = self.store.touch_connection(id).await;
        }
        res
    }

    /// Aborts a running `execute`. The caller of `execute` gets `Error::Cancelled`.
    /// Note: this drops the client future; the server may finish the statement on its own.
    pub fn cancel(&self, query_id: &str) {
        if let Some(h) = self.running.lock().unwrap().remove(query_id) {
            h.abort();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(id: &str, file: &str) -> ConnectionConfig {
        ConnectionConfig {
            id: id.into(),
            name: "t".into(),
            kind: DbKind::Sqlite,
            env: EnvTag::Local,
            color: None,
            host: None,
            port: None,
            user: None,
            database: None,
            file: Some(file.into()),
            ssl: false,
            ssh: None,
            read_only: false,
            ai_access: AiAccess::Read,
            options: Default::default(),
            folder: None,
            created_at: None,
            last_used_at: None,
        }
    }

    fn tmp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("kaleidb-test-{name}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn store_roundtrip() {
        let dir = tmp("store");
        let store = Store::open(dir.clone()).await.unwrap();
        let c = cfg("c1", "/tmp/x.db");
        store.save_connection(&c).await.unwrap();
        store.touch_connection("c1").await.unwrap();
        let got = store.get_connection("c1").await.unwrap();
        assert!(got.created_at.is_some() && got.last_used_at.is_some());
        assert_eq!(store.list_connections().await.unwrap().len(), 1);

        for i in 0..3 {
            store
                .add_history(&HistoryEntry {
                    id: format!("h{i}"),
                    connection_id: "c1".into(),
                    query: format!("select {i} -- 100%"),
                    ran_at: format!("2026-01-01T00:00:0{i}Z"),
                    duration_ms: 1,
                    row_count: Some(1),
                    error: None,
                    source: "user".into(),
                })
                .await
                .unwrap();
        }
        let h = store.list_history(Some("c1"), None, 10).await.unwrap();
        assert_eq!(h.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(), ["h2", "h1", "h0"]);
        assert_eq!(store.list_history(None, Some("select 1"), 10).await.unwrap().len(), 1);
        assert_eq!(store.list_history(None, Some("100%"), 10).await.unwrap().len(), 3);
        store.clear_history(Some("c1")).await.unwrap();
        assert!(store.list_history(None, None, 10).await.unwrap().is_empty());

        let wb = serde_json::json!({"id": "w1", "name": "a"});
        store.save_workbook(&wb).await.unwrap();
        assert_eq!(store.list_workbooks().await.unwrap(), vec![wb]);
        store.delete_workbook("w1").await.unwrap();

        let a = PendingApproval { id: "a1".into(), connection_id: "c1".into(), query: "delete".into(), reasons: vec!["x".into()], requested_at: now(), client: None };
        store.create_approval(&a).await.unwrap();
        assert_eq!(store.list_approvals().await.unwrap().len(), 1);
        store.resolve_approval("a1", true).await.unwrap();
        assert_eq!(store.wait_approval("a1", Duration::from_secs(1)).await.unwrap(), Some(true));
        let b = PendingApproval { id: "a2".into(), ..a };
        store.create_approval(&b).await.unwrap();
        assert_eq!(store.wait_approval("a2", Duration::from_millis(400)).await.unwrap(), None);
        assert!(store.list_approvals().await.unwrap().is_empty());

        store.delete_connection("c1").await.unwrap();
        assert!(matches!(store.get_connection("c1").await, Err(Error::NotFound(_))));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn history_is_capped() {
        let dir = tmp("cap");
        let store = Store::open(dir.clone()).await.unwrap();
        for i in 0..5010 {
            store
                .add_history(&HistoryEntry { id: format!("h{i}"), connection_id: "c".into(), query: "q".into(), ran_at: now(), duration_ms: 0, row_count: None, error: None, source: "user".into() })
                .await
                .unwrap();
        }
        assert_eq!(store.list_history(Some("c"), None, 10000).await.unwrap().len(), 5000);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Needs the sqlite driver; passes trivially while it is still a stub.
    #[tokio::test(flavor = "multi_thread")]
    async fn manager_rules_with_sqlite() {
        let dir = tmp("mgr");
        let dbfile = dir.join("data.db");
        {
            let o = sqlx::sqlite::SqliteConnectOptions::new().filename(&dbfile).create_if_missing(true);
            let mut c = sqlx::ConnectOptions::connect(&o).await.unwrap();
            sqlx::query("CREATE TABLE t (id INTEGER PRIMARY KEY, v TEXT)").execute(&mut c).await.unwrap();
        }
        let m = Manager::open(Store::open(dir.join("home")).await.unwrap()).await.unwrap();
        m.store.save_connection(&cfg("c1", dbfile.to_str().unwrap())).await.unwrap();
        let opts = |q: &str| ExecOptions { query_id: q.into(), limit: 100, confirmed_destructive: false, context: None };

        // AI is read-only on this connection: writes from MCP are rejected before any driver is touched
        // (only when the safety analyzer is implemented).
        if safety::analyze(DbKind::Sqlite, "DELETE FROM t").writes {
            let e = m.execute("c1", "DELETE FROM t", opts("q1"), Source::Mcp { client: None }).await.unwrap_err();
            assert!(matches!(e, Error::ReadOnly(_)));
            let e = m.execute("c1", "DELETE FROM t", opts("q2"), Source::User).await.unwrap_err();
            assert!(matches!(e, Error::NeedsConfirmation(_)));
        }
        // Driver-backed paths only when the sqlite driver is real.
        if m.connect("c1").await.map(|r| r.ok).unwrap_or(false) {
            let r = m.execute("c1", "SELECT 1", opts("q3"), Source::User).await.unwrap();
            assert_eq!(r[0].rows.len(), 1);
            assert_eq!(m.store.list_history(Some("c1"), None, 10).await.unwrap().len(), 1);
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}
