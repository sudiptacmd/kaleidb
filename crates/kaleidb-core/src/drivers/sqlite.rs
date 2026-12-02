//! SQLite driver. Paths: [] -> tables and views (path = [name]), [table] -> columns.
use super::sql_common::{
    self as sc, bind_all, json_binary, json_float, json_int, plan_changes, is_dml_hint, returns_rows_hint, split_statements, Accumulator, Ctx, Dialect,
};
use crate::driver::Driver;
use crate::error::{Error, Result};
use crate::model::*;
use async_trait::async_trait;
use futures::StreamExt;
use sqlx::Either;
use serde_json::Value;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePool, SqlitePoolOptions, SqliteRow};
use sqlx::{AssertSqlSafe, Column, Row as _, SqlSafeStr, Statement, TypeInfo, ValueRef};
use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, Instant};

const D: Dialect = Dialect::Sqlite;

pub struct SqliteDriver {
    pool: SqlitePool,
}

impl SqliteDriver {
    pub async fn connect(cfg: &ConnectionConfig) -> Result<Self> {
        let file = cfg.file.as_deref().filter(|f| !f.trim().is_empty()).ok_or_else(|| Error::Connection("Choose a SQLite database file".into()))?;
        if !Path::new(file).is_file() {
            return Err(Error::Connection(format!("The database file {file} doesn't exist")));
        }
        let opts = SqliteConnectOptions::new().filename(file).create_if_missing(false).foreign_keys(true).busy_timeout(Duration::from_secs(5));
        let pool = SqlitePoolOptions::new()
            .max_connections(4)
            .acquire_timeout(Duration::from_secs(8))
            .connect_with(opts)
            .await
            .map_err(|e| Error::Connection(format!("Couldn't open {file}: {e}")))?;
        let driver = SqliteDriver { pool };
        driver.ping().await?;
        Ok(driver)
    }

    async fn table_names(&self) -> Result<Vec<(String, NodeKind)>> {
        let rows = sqlx::query("SELECT name, type FROM sqlite_master WHERE type IN ('table', 'view') AND name NOT LIKE 'sqlite\\_%' ESCAPE '\\' ORDER BY name")
            .fetch_all(&self.pool)
            .await?;
        Ok(rows
            .iter()
            .map(|r| {
                let kind = if r.get::<String, _>(1) == "view" { NodeKind::View } else { NodeKind::Table };
                (r.get::<String, _>(0), kind)
            })
            .collect())
    }

    /// Columns, foreign keys and indexes for one table (or all of them) in three queries.
    async fn load_tables(&self, only: Option<&str>) -> Result<Vec<TableInfo>> {
        let filter = if only.is_some() { " AND m.name = ?1" } else { "" };
        let base = "FROM sqlite_master m JOIN";
        let cols_sql = format!(
            "SELECT m.name, m.type, m.sql, p.name, p.type, p.\"notnull\", p.dflt_value, p.pk {base} pragma_table_info(m.name) p \
             WHERE m.type IN ('table', 'view') AND m.name NOT LIKE 'sqlite\\_%' ESCAPE '\\'{filter} ORDER BY m.name, p.cid"
        );
        let fk_sql = format!(
            "SELECT m.name, f.\"from\", f.\"table\", f.\"to\" {base} pragma_foreign_key_list(m.name) f WHERE m.type = 'table'{filter}"
        );
        let idx_sql = format!(
            "SELECT m.name, il.name, il.\"unique\", il.origin, ii.name {base} pragma_index_list(m.name) il \
             JOIN pragma_index_info(il.name) ii WHERE m.type = 'table'{filter} ORDER BY m.name, il.seq, ii.seqno"
        );
        let mut tables: BTreeMap<String, TableInfo> = BTreeMap::new();
        for r in fetch_with(&self.pool, cols_sql, only).await? {
            let table = r.get::<String, _>(0);
            let kind = if r.get::<String, _>(1) == "view" { NodeKind::View } else { NodeKind::Table };
            let info = tables.entry(table.clone()).or_insert_with(|| TableInfo {
                path: vec![table],
                kind,
                columns: vec![],
                indexes: vec![],
                primary_key: vec![],
                row_estimate: None,
                ddl: r.try_get::<Option<String>, _>(2).ok().flatten(),
            });
            let pk_pos: i64 = r.try_get(7).unwrap_or(0);
            info.columns.push(ColumnInfo {
                name: r.get(3),
                data_type: r.try_get::<String, _>(4).unwrap_or_default(),
                nullable: r.try_get::<i64, _>(5).unwrap_or(0) == 0 && pk_pos == 0,
                is_primary_key: pk_pos > 0,
                default_value: r.try_get::<Option<String>, _>(6).ok().flatten(),
                foreign_key: None,
                comment: None,
            });
        }
        self.attach_foreign_keys(&mut tables, fetch_with(&self.pool, fk_sql, only).await?);
        attach_indexes(&mut tables, fetch_with(&self.pool, idx_sql, only).await?);
        for t in tables.values_mut() {
            t.primary_key = primary_key_of(t);
        }
        Ok(tables.into_values().collect())
    }

    fn attach_foreign_keys(&self, tables: &mut BTreeMap<String, TableInfo>, rows: Vec<SqliteRow>) {
        for r in rows {
            let (table, from, target): (String, String, String) = (r.get(0), r.get(1), r.get(2));
            let to: Option<String> = r.try_get(3).ok().flatten();
            let column = to.or_else(|| tables.get(&target).and_then(|t| t.primary_key_guess())).unwrap_or_default();
            if let Some(col) = tables.get_mut(&table).and_then(|t| t.columns.iter_mut().find(|c| c.name == from)) {
                col.foreign_key = Some(ForeignKeyRef { path: vec![target], column });
            }
        }
    }

    /// Key columns used to address rows: the primary key, else the hidden rowid.
    async fn table_info(&self, table: &str) -> Result<TableInfo> {
        self.load_tables(Some(table)).await?.into_iter().next().ok_or_else(|| Error::NotFound(format!("Table {table} not found")))
    }
}

trait PrimaryKeyGuess {
    fn primary_key_guess(&self) -> Option<String>;
}

impl PrimaryKeyGuess for TableInfo {
    fn primary_key_guess(&self) -> Option<String> {
        self.columns.iter().find(|c| c.is_primary_key).map(|c| c.name.clone())
    }
}

/// SQLite treats a double-quoted name it can't resolve as a string literal, so a typo in a column name would
/// silently filter on a constant. Check names against the table first.
fn check_columns<'a>(info: &TableInfo, names: impl IntoIterator<Item = &'a str>) -> Result<()> {
    for n in names {
        let hidden = ["rowid", "oid", "_rowid_"].iter().any(|h| n.eq_ignore_ascii_case(h));
        if !hidden && !info.columns.iter().any(|c| c.name.eq_ignore_ascii_case(n)) {
            return Err(Error::Query(format!("no such column: {n}")));
        }
    }
    Ok(())
}

fn primary_key_of(t: &TableInfo) -> Vec<String> {
    t.columns.iter().filter(|c| c.is_primary_key).map(|c| c.name.clone()).collect()
}

async fn fetch_with(pool: &SqlitePool, sql: String, only: Option<&str>) -> Result<Vec<SqliteRow>> {
    let q = sqlx::query(AssertSqlSafe(sql));
    Ok(match only {
        Some(name) => q.bind(name.to_string()).fetch_all(pool).await?,
        None => q.fetch_all(pool).await?,
    })
}

fn attach_indexes(tables: &mut BTreeMap<String, TableInfo>, rows: Vec<SqliteRow>) {
    for r in rows {
        let (table, index, column): (String, String, String) = (r.get(0), r.get(1), r.try_get(4).unwrap_or_default());
        let Some(t) = tables.get_mut(&table) else { continue };
        match t.indexes.iter_mut().find(|i| i.name == index) {
            Some(i) => i.columns.push(column),
            None => t.indexes.push(IndexInfo {
                name: index,
                columns: vec![column],
                unique: r.get::<i64, _>(2) != 0,
                primary: r.get::<String, _>(3) == "pk",
            }),
        }
    }
}

fn table_of(path: &[String]) -> Result<&str> {
    match path {
        [t] => Ok(t),
        _ => Err(sc::path_error("[table]", path)),
    }
}

// ---- value conversion ----------------------------------------------------------------------

fn cell(row: &SqliteRow, i: usize, declared: &str) -> Value {
    let Ok(raw) = row.try_get_raw(i) else { return Value::Null };
    if raw.is_null() {
        return Value::Null;
    }
    let ty = raw.type_info().name().to_uppercase();
    let value = if ty.contains("INT") || ty.contains("BOOL") {
        row.try_get_unchecked::<i64, _>(i).map(json_int).ok()
    } else if ty.contains("REAL") || ty.contains("FLOAT") || ty.contains("DOUB") || ty.contains("NUMERIC") {
        row.try_get_unchecked::<f64, _>(i).map(json_float).ok()
    } else if ty.contains("BLOB") {
        row.try_get_unchecked::<Vec<u8>, _>(i).map(|b| json_binary(&b)).ok()
    } else {
        text_cell(row, i, declared)
    };
    value.unwrap_or_else(|| sc::json_unknown(&ty))
}

fn text_cell(row: &SqliteRow, i: usize, declared: &str) -> Option<Value> {
    match row.try_get_unchecked::<String, _>(i) {
        Ok(s) if declared.to_uppercase().contains("JSON") => Some(serde_json::from_str(&s).unwrap_or(Value::String(s))),
        Ok(s) => Some(Value::String(s)),
        Err(_) => row.try_get_unchecked::<Vec<u8>, _>(i).map(|b| json_binary(&b)).ok(),
    }
}

fn row_values(row: &SqliteRow) -> Vec<Value> {
    row.columns().iter().enumerate().map(|(i, c)| cell(row, i, c.type_info().name())).collect()
}

/// Like `row_values`, but uses the table's declared column types (result sets only report storage types).
fn row_values_declared(row: &SqliteRow, declared: &[String]) -> Vec<Value> {
    (0..row.columns().len()).map(|i| cell(row, i, declared.get(i).map(String::as_str).unwrap_or(""))).collect()
}

fn result_columns(cols: &[sqlx::sqlite::SqliteColumn]) -> Vec<ResultColumn> {
    cols.iter().map(|c| ResultColumn { name: c.name().to_string(), data_type: c.type_info().name().to_string() }).collect()
}

async fn describe_columns(conn: &mut sqlx::SqliteConnection, sql: &str) -> Vec<ResultColumn> {
    match sqlx::Executor::prepare(&mut *conn, AssertSqlSafe(sql.to_string()).into_sql_str()).await {
        Ok(stmt) => result_columns(stmt.columns()),
        Err(_) => Vec::new(),
    }
}

// ---- Driver --------------------------------------------------------------------------------

#[async_trait]
impl Driver for SqliteDriver {
    fn kind(&self) -> DbKind {
        DbKind::Sqlite
    }

    async fn ping(&self) -> Result<TestResult> {
        let start = Instant::now();
        let version: String = sqlx::query_scalar("SELECT sqlite_version()").fetch_one(&self.pool).await?;
        Ok(TestResult { ok: true, latency_ms: Some(start.elapsed().as_millis() as u64), server_version: Some(format!("SQLite {version}")), error: None })
    }

    async fn list_children(&self, path: &[String]) -> Result<Vec<SchemaNode>> {
        match path {
            [] => Ok(self
                .table_names()
                .await?
                .into_iter()
                .map(|(name, kind)| SchemaNode { path: vec![name.clone()], name, kind, has_children: true, detail: None, subtype: None })
                .collect()),
            [table] => {
                let info = self.load_tables(Some(table)).await?.into_iter().next().ok_or_else(|| Error::NotFound(format!("Table {table} not found")))?;
                Ok(info
                    .columns
                    .into_iter()
                    .map(|c| SchemaNode {
                        path: vec![table.clone(), c.name.clone()],
                        name: c.name,
                        kind: NodeKind::Column,
                        has_children: false,
                        detail: Some(c.data_type),
                        subtype: None,
                    })
                    .collect())
            }
            _ => Err(sc::path_error("[] or [table]", path)),
        }
    }

    async fn describe(&self, path: &[String]) -> Result<TableInfo> {
        let table = table_of(path)?;
        let mut info = self.load_tables(Some(table)).await?.into_iter().next().ok_or_else(|| Error::NotFound(format!("Table {table} not found")))?;
        if info.kind == NodeKind::Table {
            let count_sql = format!("SELECT COUNT(*) FROM {}", D.quote_ident(table));
            info.row_estimate = sqlx::query_scalar::<_, i64>(AssertSqlSafe(count_sql)).fetch_one(&self.pool).await.ok();
        }
        Ok(info)
    }

    async fn describe_schema(&self, _path: &[String]) -> Result<Vec<TableInfo>> {
        self.load_tables(None).await
    }

    async fn fetch_rows(&self, path: &[String], req: &BrowseRequest) -> Result<BrowseResult> {
        let table = D.quote_ident(table_of(path)?);
        let info = self.table_info(&path[0]).await?;
        check_columns(&info, req.sort.iter().map(|s| s.column.as_str()).chain(req.filters.iter().filter(|f| f.op != FilterOp::Raw).map(|f| f.column.as_str())))?;
        let uses_rowid = info.primary_key.is_empty() && info.kind == NodeKind::Table && !info.columns.iter().any(|c| c.name.eq_ignore_ascii_case("rowid"));
        let declared: Vec<String> = info.columns.iter().map(|c| c.data_type.clone()).collect();
        let projection = if uses_rowid { "*, rowid AS \"rowid\"" } else { "*" };
        let select = sc::select_stmt(Ctx::new(D), &table, projection, req)?;
        let started = Instant::now();
        let rows = bind_all!(sqlx::query(AssertSqlSafe(select.sql.clone())), select.params).fetch_all(&self.pool).await?;
        let mut acc = Accumulator::new(0);
        if let Some(first) = rows.first() {
            acc.columns = result_columns(first.columns());
        } else {
            let mut conn = self.pool.acquire().await?;
            acc.columns = describe_columns(&mut conn, &select.sql).await;
        }
        for r in &rows {
            acc.push(row_values_declared(r, &declared));
        }
        let mut result = acc.finish(&select.sql, None);
        result.duration_ms = started.elapsed().as_millis() as u64;
        let count = sc::count_stmt(Ctx::new(D), &table, &req.filters)?;
        let total: i64 = bind_all!(sqlx::query_scalar::<_, i64>(AssertSqlSafe(count.sql)), count.params).fetch_one(&self.pool).await?;
        Ok(BrowseResult { result, total_rows: Some(total) })
    }

    async fn apply_changes(&self, path: &[String], changes: &[RowChange], dry_run: bool) -> Result<ApplyResult> {
        let table = D.quote_ident(table_of(path)?);
        let info = self.table_info(&path[0]).await?;
        for c in changes {
            match c {
                RowChange::Update { key, set } => check_columns(&info, key.keys().chain(set.keys()).map(String::as_str))?,
                RowChange::Insert { values } => check_columns(&info, values.keys().map(String::as_str))?,
                RowChange::Delete { key } => check_columns(&info, key.keys().map(String::as_str))?,
            }
        }
        let plan = plan_changes(D, &table, changes, None)?;
        let statements: Vec<String> = plan.iter().map(|p| p.preview.clone()).collect();
        if dry_run {
            return Ok(ApplyResult { statements, applied: 0 });
        }
        let mut tx = self.pool.begin().await?;
        let mut applied = 0;
        for p in &plan {
            let done = bind_all!(sqlx::query(AssertSqlSafe(p.stmt.sql.clone())), p.stmt.params).execute(&mut *tx).await?;
            applied += done.rows_affected();
        }
        tx.commit().await?;
        Ok(ApplyResult { statements, applied })
    }

    async fn execute(&self, query: &str, opts: &ExecOptions) -> Result<Vec<QueryResult>> {
        let mut conn = self.pool.acquire().await?;
        let mut results = Vec::new();
        for stmt in split_statements(D, query) {
            results.push(run_statement(&mut conn, &stmt, opts.limit).await?);
        }
        Ok(results)
    }

    async fn close(&self) {
        self.pool.close().await;
    }
}

async fn run_statement(conn: &mut sqlx::SqliteConnection, sql: &str, limit: u64) -> Result<QueryResult> {
    let mut acc = Accumulator::new(limit);
    // SQLite reports the previous statement's change count for DDL, so only trust it for DML.
    let mut affected = if is_dml_hint(sql) { None } else { Some(0) };
    {
        let mut stream = sqlx::raw_sql(AssertSqlSafe(sql.to_string())).fetch_many(&mut *conn);
        while let Some(item) = stream.next().await {
            match item? {
                Either::Left(done) if is_dml_hint(sql) => affected = Some(done.rows_affected()),
                Either::Left(_) => {}
                Either::Right(row) => {
                    if acc.columns.is_empty() {
                        acc.columns = result_columns(row.columns());
                    }
                    if !acc.push(row_values(&row)) {
                        break;
                    }
                }
            }
        }
    }
    if acc.columns.is_empty() && returns_rows_hint(sql) {
        acc.columns = describe_columns(conn, sql).await;
    }
    Ok(acc.finish(sql, affected))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    async fn temp_db() -> (SqliteDriver, std::path::PathBuf) {
        let path = std::env::temp_dir().join(format!("kaleidb-test-{}.db", uuid::Uuid::new_v4()));
        let opts = SqliteConnectOptions::new().filename(&path).create_if_missing(true);
        let pool = SqlitePool::connect_with(opts).await.unwrap();
        for stmt in [
            "CREATE TABLE users (id INTEGER PRIMARY KEY, name TEXT NOT NULL, age INTEGER, score REAL, avatar BLOB, meta JSON)",
            "CREATE TABLE posts (id INTEGER PRIMARY KEY, user_id INTEGER REFERENCES users(id), title TEXT)",
            "CREATE TABLE loose (a TEXT, b TEXT)",
            "CREATE UNIQUE INDEX users_name ON users(name)",
            "CREATE VIEW adults AS SELECT * FROM users WHERE age >= 18",
            "INSERT INTO users VALUES (1, 'ann', 30, 1.5, x'0102', '{\"a\":1}'), (2, 'bob', 12, NULL, NULL, NULL), (3, 'cy_d', 40, 2.0, NULL, NULL)",
            "INSERT INTO posts VALUES (1, 1, 'hello')",
            "INSERT INTO loose VALUES ('x', 'y'), ('z', 'w')",
        ] {
            sqlx::query(AssertSqlSafe(stmt)).execute(&pool).await.unwrap();
        }
        pool.close().await;
        let cfg = config(path.to_str().unwrap());
        (SqliteDriver::connect(&cfg).await.unwrap(), path)
    }

    fn config(file: &str) -> ConnectionConfig {
        serde_json::from_value(json!({
            "id": "t", "name": "t", "kind": "sqlite", "env": "local", "file": file, "readOnly": false, "aiAccess": "off"
        }))
        .unwrap()
    }

    fn browse(filters: Vec<Filter>) -> BrowseRequest {
        BrowseRequest { offset: 0, limit: 50, sort: vec![Sort { column: "id".into(), dir: SortDir::Asc }], filters }
    }

    fn opts(limit: u64) -> ExecOptions {
        ExecOptions { query_id: "q".into(), limit, confirmed_destructive: false, context: None }
    }

    #[tokio::test]
    async fn missing_file_is_a_clear_error() {
        let err = SqliteDriver::connect(&config("/nonexistent/none.db")).await.err().unwrap();
        assert!(err.to_string().contains("doesn't exist"), "{err}");
    }

    #[tokio::test]
    async fn lists_tables_views_and_columns() {
        let (d, path) = temp_db().await;
        let nodes = d.list_children(&[]).await.unwrap();
        let names: Vec<_> = nodes.iter().map(|n| (n.name.as_str(), n.kind)).collect();
        assert_eq!(names, vec![("adults", NodeKind::View), ("loose", NodeKind::Table), ("posts", NodeKind::Table), ("users", NodeKind::Table)]);
        let cols = d.list_children(&["users".into()]).await.unwrap();
        assert_eq!(cols[1].name, "name");
        assert_eq!(cols[0].detail.as_deref(), Some("INTEGER"));
        std::fs::remove_file(path).ok();
    }

    #[tokio::test]
    async fn describes_keys_indexes_and_ddl() {
        let (d, path) = temp_db().await;
        let users = d.describe(&["users".into()]).await.unwrap();
        assert_eq!(users.primary_key, vec!["id"]);
        assert_eq!(users.row_estimate, Some(3));
        assert!(users.ddl.unwrap().starts_with("CREATE TABLE users"));
        assert!(users.indexes.iter().any(|i| i.name == "users_name" && i.unique && i.columns == vec!["name"]));
        let posts = d.describe(&["posts".into()]).await.unwrap();
        let fk = posts.columns[1].foreign_key.clone().unwrap();
        assert_eq!((fk.path, fk.column), (vec!["users".to_string()], "id".to_string()));
        let all = d.describe_schema(&[]).await.unwrap();
        assert_eq!(all.len(), 4);
        std::fs::remove_file(path).ok();
    }

    #[tokio::test]
    async fn browses_with_filters_and_total() {
        let (d, path) = temp_db().await;
        let f = |c: &str, op, v| Filter { column: c.into(), op, value: Some(v) };
        let r = d.fetch_rows(&["users".into()], &browse(vec![f("age", FilterOp::Gte, json!(18))])).await.unwrap();
        assert_eq!(r.total_rows, Some(2));
        assert_eq!(r.result.rows.len(), 2);
        assert_eq!(r.result.rows[0][0], json!(1));
        assert_eq!(r.result.rows[0][3], json!(1.5));
        assert_eq!(r.result.rows[0][4], json!({"$binary": "AQI="}));
        assert_eq!(r.result.rows[0][5], json!({"a": 1}));
        assert_eq!(r.result.rows[1][3], json!(2.0));
        let like = d.fetch_rows(&["users".into()], &browse(vec![f("name", FilterOp::Contains, json!("y_d"))])).await.unwrap();
        assert_eq!(like.result.rows.len(), 1);
        let none = d.fetch_rows(&["users".into()], &browse(vec![f("name", FilterOp::Eq, json!("zzz"))])).await.unwrap();
        assert_eq!(none.result.columns.len(), 6);
        assert!(none.result.rows.is_empty());
        std::fs::remove_file(path).ok();
    }

    #[tokio::test]
    async fn tables_without_primary_key_expose_rowid() {
        let (d, path) = temp_db().await;
        let r = d.fetch_rows(&["loose".into()], &BrowseRequest { offset: 0, limit: 10, sort: vec![], filters: vec![] }).await.unwrap();
        assert_eq!(r.result.columns.last().unwrap().name, "rowid");
        assert_eq!(r.result.rows[1][2], json!(2));
        let change = RowChange::Update {
            key: [("rowid".to_string(), json!(2))].into_iter().collect(),
            set: [("a".to_string(), json!("changed"))].into_iter().collect(),
        };
        let applied = d.apply_changes(&["loose".into()], &[change], false).await.unwrap();
        assert_eq!(applied.applied, 1);
        let r = d.execute("select a from loose where rowid = 2", &opts(10)).await.unwrap();
        assert_eq!(r[0].rows[0][0], json!("changed"));
        std::fs::remove_file(path).ok();
    }

    #[tokio::test]
    async fn apply_changes_dry_run_and_transaction() {
        let (d, path) = temp_db().await;
        let rec = |p: &[(&str, Value)]| -> Record { p.iter().map(|(k, v)| (k.to_string(), v.clone())).collect() };
        let changes = vec![
            RowChange::Insert { values: rec(&[("id", json!(10)), ("name", json!("o'hara"))]) },
            RowChange::Update { key: rec(&[("id", json!(1))]), set: rec(&[("age", json!(31))]) },
            RowChange::Delete { key: rec(&[("id", json!(2))]) },
        ];
        let dry = d.apply_changes(&["users".into()], &changes, true).await.unwrap();
        assert_eq!(dry.applied, 0);
        assert!(dry.statements[0].contains("'o''hara'"));
        assert_eq!(d.fetch_rows(&["users".into()], &browse(vec![])).await.unwrap().total_rows, Some(3));
        let done = d.apply_changes(&["users".into()], &changes, false).await.unwrap();
        assert_eq!(done.applied, 3);
        assert_eq!(d.fetch_rows(&["users".into()], &browse(vec![])).await.unwrap().total_rows, Some(3));
        // A failing change rolls the whole batch back.
        let bad = vec![RowChange::Delete { key: rec(&[("id", json!(1))]) }, RowChange::Insert { values: rec(&[("id", json!(10)), ("name", json!("dup"))]) }];
        assert!(d.apply_changes(&["users".into()], &bad, false).await.is_err());
        assert_eq!(d.fetch_rows(&["users".into()], &browse(vec![])).await.unwrap().total_rows, Some(3));
        let no_key = vec![RowChange::Delete { key: Record::new() }];
        assert!(d.apply_changes(&["users".into()], &no_key, false).await.is_err());
        std::fs::remove_file(path).ok();
    }

    #[tokio::test]
    async fn executes_multiple_statements() {
        let (d, path) = temp_db().await;
        let r = d.execute("update users set age = 1 where id = 1; select id, name from users order by id; select * from users where 1 = 0; create table z (a int);", &opts(2)).await.unwrap();
        assert_eq!(r.len(), 4);
        assert_eq!(r[0].rows_affected, Some(1));
        assert_eq!(r[1].rows.len(), 2);
        assert!(r[1].truncated);
        assert_eq!(r[1].columns[1].name, "name");
        assert!(!r[2].truncated && r[2].rows.is_empty());
        assert_eq!(r[2].columns.len(), 6);
        assert_eq!(r[3].rows_affected, Some(0));
        let err = d.execute("select * from nope", &opts(10)).await;
        assert!(err.is_err());
        std::fs::remove_file(path).ok();
    }

    #[tokio::test]
    async fn never_panics_on_odd_values() {
        let (d, path) = temp_db().await;
        let r = d.execute("select 9007199254740993, 1e308*10, x'ff', null, 'é', cast(1 as boolean), 1.5", &opts(10)).await.unwrap();
        let row = &r[0].rows[0];
        assert_eq!(row[0], json!("9007199254740993"));
        assert_eq!(row[2], json!({"$binary": "/w=="}));
        assert_eq!(row[3], Value::Null);
        assert_eq!(row[4], json!("é"));
        std::fs::remove_file(path).ok();
    }

    #[tokio::test]
    async fn ping_reports_version() {
        let (d, path) = temp_db().await;
        let t = d.ping().await.unwrap();
        assert!(t.ok && t.server_version.unwrap().starts_with("SQLite 3"));
        std::fs::remove_file(path).ok();
    }
}
