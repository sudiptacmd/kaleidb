//! STUB — local persistence (kaleidb.db SQLite file in the app data dir) + OS keychain secrets.
//! Shared by the desktop app and the MCP server process, so everything goes through SQLite (WAL mode).
//! Owned by the platform agent.
use crate::error::Result;
use crate::model::*;
use std::path::PathBuf;

pub struct Store {
    pub dir: PathBuf,
}

impl Store {
    /// Platform data dir, e.g. ~/.local/share/kaleidb, ~/Library/Application Support/dev.kaleidb.app. Overridable via KALEIDB_HOME.
    pub fn default_dir() -> PathBuf { todo!() }
    pub async fn open(dir: PathBuf) -> Result<Self> { let _ = dir; todo!() }

    pub async fn list_connections(&self) -> Result<Vec<ConnectionConfig>> { todo!() }
    pub async fn get_connection(&self, id: &str) -> Result<ConnectionConfig> { let _ = id; todo!() }
    pub async fn save_connection(&self, cfg: &ConnectionConfig) -> Result<()> { let _ = cfg; todo!() }
    pub async fn delete_connection(&self, id: &str) -> Result<()> { let _ = id; todo!() }
    pub async fn touch_connection(&self, id: &str) -> Result<()> { let _ = id; todo!() }

    /// OS keychain (service "kaleidb", account = connection id). None deletes.
    pub fn set_secret(&self, id: &str, secret: Option<&str>) -> Result<()> { let _ = (id, secret); todo!() }
    pub fn get_secret(&self, id: &str) -> Result<Option<String>> { let _ = id; todo!() }

    pub async fn add_history(&self, e: &HistoryEntry) -> Result<()> { let _ = e; todo!() }
    pub async fn list_history(&self, connection_id: Option<&str>, search: Option<&str>, limit: u32) -> Result<Vec<HistoryEntry>> { let _ = (connection_id, search, limit); todo!() }
    pub async fn clear_history(&self, connection_id: Option<&str>) -> Result<()> { let _ = connection_id; todo!() }

    pub async fn list_saved(&self) -> Result<Vec<SavedQuery>> { todo!() }
    pub async fn save_query(&self, q: &SavedQuery) -> Result<()> { let _ = q; todo!() }
    pub async fn delete_saved(&self, id: &str) -> Result<()> { let _ = id; todo!() }

    pub async fn list_workbooks(&self) -> Result<Vec<Workbook>> { todo!() }
    pub async fn save_workbook(&self, wb: &Workbook) -> Result<()> { let _ = wb; todo!() }
    pub async fn delete_workbook(&self, id: &str) -> Result<()> { let _ = id; todo!() }

    /// MCP write approvals: the MCP process creates one and waits; the app lists and resolves them.
    pub async fn create_approval(&self, a: &PendingApproval) -> Result<()> { let _ = a; todo!() }
    pub async fn list_approvals(&self) -> Result<Vec<PendingApproval>> { todo!() }
    pub async fn resolve_approval(&self, id: &str, approve: bool) -> Result<()> { let _ = (id, approve); todo!() }
    /// Polls until resolved or timeout. Some(true) approved, Some(false) denied, None timed out.
    pub async fn wait_approval(&self, id: &str, timeout: std::time::Duration) -> Result<Option<bool>> { let _ = (id, timeout); todo!() }
}
