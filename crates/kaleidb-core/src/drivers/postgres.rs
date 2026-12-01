//! STUB — to be implemented. See ARCHITECTURE.md for the owner.
use crate::error::{Error, Result};
use crate::model::*;

pub struct PostgresDriver;

impl PostgresDriver {
    pub async fn connect(cfg: &ConnectionConfig, _password: Option<String>) -> Result<Self> {
        let _ = cfg;
        Err(Error::Unsupported("postgres driver not implemented yet".into()))
    }
}

#[async_trait::async_trait]
impl crate::driver::Driver for PostgresDriver {
    fn kind(&self) -> DbKind { unimplemented!() }
    async fn ping(&self) -> Result<TestResult> { unimplemented!() }
    async fn list_children(&self, _path: &[String]) -> Result<Vec<SchemaNode>> { unimplemented!() }
    async fn describe(&self, _path: &[String]) -> Result<TableInfo> { unimplemented!() }
    async fn describe_schema(&self, _path: &[String]) -> Result<Vec<TableInfo>> { unimplemented!() }
    async fn fetch_rows(&self, _path: &[String], _req: &BrowseRequest) -> Result<BrowseResult> { unimplemented!() }
    async fn apply_changes(&self, _path: &[String], _changes: &[RowChange], _dry_run: bool) -> Result<ApplyResult> { unimplemented!() }
    async fn execute(&self, _query: &str, _opts: &ExecOptions) -> Result<Vec<QueryResult>> { unimplemented!() }
}
