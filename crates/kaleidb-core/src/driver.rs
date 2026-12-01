use crate::error::{Error, Result};
use crate::model::*;
use async_trait::async_trait;

/// One live connection to one database server. Implementations must be cheap to share (`Arc<dyn Driver>`)
/// and safe to call concurrently; use a pool or a multiplexed client internally.
///
/// Paths (see `ObjectPath`):
/// - Postgres / MSSQL: [] -> schemas, [schema] -> tables/views, [schema, table] -> columns
/// - MySQL / MariaDB / ClickHouse: [] -> databases, [db] -> tables, [db, table] -> columns
/// - SQLite / DuckDB: [] -> tables/views (path = [table]), [table] -> columns
/// - MongoDB: [] -> databases, [db] -> collections, [db, coll] -> (no children; fields come from describe)
/// - Redis: [] -> logical dbs ("0".."15" that have keys), [db] -> key groups split on ':' , [db, ...prefix] -> keys;
///   a key path is [db, fullKey]
/// - Qdrant / Chroma: [] -> collections, [collection] -> no children
#[async_trait]
pub trait Driver: Send + Sync {
    fn kind(&self) -> DbKind;

    /// Round-trip check. Returns server version and latency.
    async fn ping(&self) -> Result<TestResult>;

    async fn list_children(&self, path: &[String]) -> Result<Vec<SchemaNode>>;

    async fn describe(&self, path: &[String]) -> Result<TableInfo>;

    /// All tables under a schema/database with columns + foreign keys (ER diagrams, autocomplete).
    async fn describe_schema(&self, path: &[String]) -> Result<Vec<TableInfo>>;

    /// Paged, sorted, filtered rows of one table/collection. Must not load everything into memory.
    async fn fetch_rows(&self, path: &[String], req: &BrowseRequest) -> Result<BrowseResult>;

    /// Turns grid edits into statements and runs them in one transaction (unless dry_run).
    async fn apply_changes(&self, path: &[String], changes: &[RowChange], dry_run: bool) -> Result<ApplyResult>;

    /// Runs free-form query text (SQL, Mongo shell-ish JSON command, Redis command line).
    /// Safety checks happen in the manager before this is called.
    async fn execute(&self, query: &str, opts: &ExecOptions) -> Result<Vec<QueryResult>>;

    async fn close(&self) {}

    // ---- Key-value ----
    async fn inspect_key(&self, _path: &[String]) -> Result<KeyInspect> {
        Err(Error::unsupported("Key inspection"))
    }
    async fn scan_keys(&self, _db: &str, _pattern: &str, _cursor: &str, _count: u64) -> Result<(Vec<SchemaNode>, String)> {
        Err(Error::unsupported("Key scanning"))
    }
    async fn set_key(&self, _path: &[String], _value: &KeyInspect) -> Result<()> {
        Err(Error::unsupported("Editing keys"))
    }
    async fn delete_key(&self, _path: &[String]) -> Result<()> {
        Err(Error::unsupported("Deleting keys"))
    }

    // ---- Vector ----
    async fn vector_info(&self, _path: &[String]) -> Result<VectorCollectionInfo> {
        Err(Error::unsupported("Vector collections"))
    }
    async fn vector_sample(&self, _path: &[String], _limit: u64, _with_vectors: bool) -> Result<Vec<VectorPoint>> {
        Err(Error::unsupported("Vector sampling"))
    }
    async fn vector_search(&self, _path: &[String], _req: &VectorSearchRequest) -> Result<Vec<VectorPoint>> {
        Err(Error::unsupported("Vector search"))
    }
}
