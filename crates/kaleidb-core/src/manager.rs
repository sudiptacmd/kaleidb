//! STUB — owns live drivers, enforces read-only / AI access / destructive-confirmation rules,
//! records history and supports cancellation. Owned by the platform agent.
use crate::driver::Driver;
use crate::error::Result;
use crate::model::*;
use crate::store::Store;
use std::sync::Arc;

#[derive(Debug, Clone)]
pub enum Source {
    User,
    Mcp { client: Option<String> },
}

pub struct Manager {
    pub store: Store,
}

impl Manager {
    pub async fn open(store: Store) -> Result<Arc<Self>> { let _ = store; todo!() }

    pub async fn test(&self, cfg: &ConnectionConfig, password: Option<String>) -> TestResult { let _ = (cfg, password); todo!() }
    pub async fn connect(&self, id: &str) -> Result<TestResult> { let _ = id; todo!() }
    pub async fn disconnect(&self, id: &str) { let _ = id; todo!() }
    /// Lazily connects on first use.
    pub async fn driver(&self, id: &str) -> Result<Arc<dyn Driver>> { let _ = id; todo!() }

    pub async fn analyze(&self, id: &str, query: &str) -> Result<SafetyReport> { let _ = (id, query); todo!() }
    /// Read-only and AI access rules, destructive confirmation, cancellation via opts.query_id, history.
    pub async fn execute(&self, id: &str, query: &str, opts: ExecOptions, source: Source) -> Result<Vec<QueryResult>> { let _ = (id, query, opts, source); todo!() }
    pub async fn apply_changes(&self, id: &str, path: &[String], changes: &[RowChange], dry_run: bool, source: Source) -> Result<ApplyResult> { let _ = (id, path, changes, dry_run, source); todo!() }
    pub fn cancel(&self, query_id: &str) { let _ = query_id; todo!() }
}
