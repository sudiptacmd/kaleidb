//! MySQL / MariaDB driver. Paths: [] -> databases, [db] -> tables and views, [db, table] -> columns.
//!
//! Values are decoded by column type with the unchecked sqlx accessors, so both the text protocol
//! (free-form queries) and the binary protocol (bound queries) work and no type can panic.
use super::sql_common::{
    self as sc, bind_all, format_count, json_binary, json_float, json_int, json_uint, json_unknown, plan_changes, returns_rows_hint,
    split_statements, Accumulator, Ctx, Dialect,
};
use crate::driver::Driver;
use crate::error::{Error, Result};
use crate::model::*;
use async_trait::async_trait;
use futures::StreamExt;
use sqlx::Either;
use serde_json::Value;
use sqlx::mysql::types::MySqlTime;
use sqlx::mysql::{MySqlColumn, MySqlConnectOptions, MySqlPool, MySqlPoolOptions, MySqlRow, MySqlSslMode};
use sqlx::{AssertSqlSafe, Column, Row as _, SqlSafeStr, Statement, TypeInfo, ValueRef};
use std::collections::BTreeMap;
use std::str::FromStr;
use std::time::{Duration, Instant};

const D: Dialect = Dialect::Mysql;
const EXACT_COUNT_BELOW: i64 = 200_000;
const SYSTEM_DATABASES: [&str; 4] = ["mysql", "sys", "performance_schema", "information_schema"];

pub struct MysqlDriver {
    pool: MySqlPool,
    kind: DbKind,
    configured_db: Option<String>,
}

impl MysqlDriver {
    pub async fn connect(cfg: &ConnectionConfig, password: Option<String>) -> Result<Self> {
        let opts = connect_options(cfg, password)?;
        let pool = MySqlPoolOptions::new()
            .max_connections(4)
            .acquire_timeout(Duration::from_secs(8))
            .connect_with(opts)
            .await
            .map_err(|e| Error::Connection(e.to_string()))?;
        let configured_db = cfg.database.clone().filter(|d| !d.is_empty());
        Ok(MysqlDriver { pool, kind: cfg.kind, configured_db })
    }
}

fn connect_options(cfg: &ConnectionConfig, password: Option<String>) -> Result<MySqlConnectOptions> {
    let host = cfg.host.as_deref().map(str::trim).filter(|h| !h.is_empty());
    let mut o = match host {
        Some(h) if h.contains("://") => MySqlConnectOptions::from_str(h).map_err(|e| Error::Connection(format!("Invalid connection settings: {e}")))?,
        _ => MySqlConnectOptions::new().host(host.unwrap_or("localhost")).port(cfg.port.unwrap_or(3306)).username(cfg.user.as_deref().filter(|u| !u.is_empty()).unwrap_or("root")),
    };
    if let Some(db) = cfg.database.as_deref().filter(|d| !d.is_empty()) {
        o = o.database(db);
    }
    if let Some(p) = password {
        o = o.password(&p);
    }
    if let Some(ca) = cfg.options.get("sslca").or_else(|| cfg.options.get("ssl_ca")) {
        o = o.ssl_ca(ca);
    }
    Ok(o.ssl_mode(ssl_mode(cfg)).pipes_as_concat(false))
}

fn ssl_mode(cfg: &ConnectionConfig) -> MySqlSslMode {
    let mode = cfg.options.get("sslmode").or_else(|| cfg.options.get("ssl_mode")).map(|m| m.to_ascii_lowercase().replace('-', "_"));
    match mode.as_deref() {
        Some("disabled" | "disable") => MySqlSslMode::Disabled,
        Some("preferred" | "prefer") => MySqlSslMode::Preferred,
        Some("required" | "require") => MySqlSslMode::Required,
        Some("verify_ca") => MySqlSslMode::VerifyCa,
        Some("verify_identity" | "verify_full") => MySqlSslMode::VerifyIdentity,
        _ if cfg.ssl => MySqlSslMode::Required,
        _ => MySqlSslMode::Preferred,
    }
}

// ---- value conversion ----------------------------------------------------------------------

fn cell(row: &MySqlRow, i: usize) -> Value {
    let Ok(raw) = row.try_get_raw(i) else { return Value::Null };
    if raw.is_null() {
        return Value::Null;
    }
    let info = raw.type_info();
    let ty = effective_type(&info);
    decode_typed(row, i, &ty).unwrap_or_else(|| json_unknown(&ty))
}

/// sqlx derives the type name from the BINARY *flag*, which MySQL/MariaDB also set for text columns with a
/// `_bin` collation (MariaDB's JSON is `LONGTEXT COLLATE utf8mb4_bin`). The reliable signal is collation 63
/// ("binary"), which sqlx keeps private, so read it from the type info's debug form.
fn debug_field<T: FromStr>(info: &sqlx::mysql::MySqlTypeInfo, marker: &str) -> Option<T> {
    let d = format!("{info:?}");
    let rest = &d[d.find(marker)? + marker.len()..];
    rest[..rest.find(')')?].trim().parse().ok()
}

fn collation_id(info: &sqlx::mysql::MySqlTypeInfo) -> Option<u16> {
    debug_field(info, "Collation(")
}

fn effective_type(info: &sqlx::mysql::MySqlTypeInfo) -> String {
    let name = info.name();
    let is_blob_name = matches!(name, "BINARY" | "VARBINARY" | "TINYBLOB" | "BLOB" | "MEDIUMBLOB" | "LONGBLOB");
    match collation_id(info) {
        Some(63) | None => name.to_string(),
        // MariaDB's JSON is a LONGTEXT (4 GiB) that arrives as a BLOB-typed column with a text collation.
        Some(_) if name == "BLOB" && debug_field::<u64>(info, "max_size: Some(") == Some(u64::from(u32::MAX)) => "JSON".to_string(),
        Some(_) if is_blob_name => match name {
            "BINARY" => "CHAR",
            "VARBINARY" => "VARCHAR",
            "TINYBLOB" => "TINYTEXT",
            "BLOB" => "TEXT",
            "MEDIUMBLOB" => "MEDIUMTEXT",
            _ => "LONGTEXT",
        }
        .to_string(),
        Some(_) => name.to_string(),
    }
}

fn decode_typed(row: &MySqlRow, i: usize, ty: &str) -> Option<Value> {
    let unsigned = ty.ends_with("UNSIGNED");
    let base = ty.trim_end_matches(" UNSIGNED");
    match base {
        "NULL" => Some(Value::Null),
        "BOOLEAN" => row.try_get_unchecked::<i64, _>(i).ok().map(|n| if n == 0 || n == 1 { Value::Bool(n == 1) } else { json_int(n) }),
        "TINYINT" | "SMALLINT" | "MEDIUMINT" | "INT" | "BIGINT" if unsigned => row.try_get_unchecked::<u64, _>(i).ok().map(json_uint),
        "TINYINT" | "SMALLINT" | "MEDIUMINT" | "INT" | "BIGINT" => row.try_get_unchecked::<i64, _>(i).ok().map(json_int),
        "YEAR" => row.try_get_unchecked::<u64, _>(i).ok().map(json_uint),
        "FLOAT" => row.try_get_unchecked::<f32, _>(i).ok().and_then(|f| f.to_string().parse::<f64>().ok()).map(json_float),
        "DOUBLE" => row.try_get_unchecked::<f64, _>(i).ok().map(json_float),
        "DATE" => row.try_get_unchecked::<chrono::NaiveDate, _>(i).ok().map(|d| Value::String(d.format("%Y-%m-%d").to_string())),
        "DATETIME" => datetime(row, i, ""),
        "TIMESTAMP" => datetime(row, i, "Z"),
        "TIME" => row.try_get_unchecked::<MySqlTime, _>(i).ok().map(|t| Value::String(format_time(&t))),
        "JSON" => text(row, i).map(|s| serde_json::from_str(&s).unwrap_or(Value::String(s))),
        "BIT" => row.try_get_unchecked::<Vec<u8>, _>(i).ok().map(|b| bits_to_json(&b)),
        "BINARY" | "VARBINARY" | "TINYBLOB" | "BLOB" | "MEDIUMBLOB" | "LONGBLOB" | "GEOMETRY" | "VECTOR" => {
            row.try_get_unchecked::<Vec<u8>, _>(i).ok().map(|b| json_binary(&b))
        }
        _ => text(row, i).map(Value::String).or_else(|| row.try_get_unchecked::<Vec<u8>, _>(i).ok().map(|b| json_binary(&b))),
    }
}

fn text(row: &MySqlRow, i: usize) -> Option<String> {
    row.try_get_unchecked::<String, _>(i).ok()
}

fn datetime(row: &MySqlRow, i: usize, suffix: &str) -> Option<Value> {
    let dt = row.try_get_unchecked::<chrono::NaiveDateTime, _>(i).ok()?;
    Some(Value::String(format!("{}{suffix}", dt.format("%Y-%m-%dT%H:%M:%S%.f"))))
}

fn format_time(t: &MySqlTime) -> String {
    let sign = if t.is_negative() { "-" } else { "" };
    let micros = if t.microseconds() > 0 { format!(".{:06}", t.microseconds()) } else { String::new() };
    format!("{sign}{:02}:{:02}:{:02}{micros}", t.hours(), t.minutes(), t.seconds())
}

fn bits_to_json(bytes: &[u8]) -> Value {
    if bytes.len() > 8 {
        return json_binary(bytes);
    }
    json_uint(bytes.iter().fold(0u64, |acc, b| (acc << 8) | u64::from(*b)))
}

fn result_columns(cols: &[MySqlColumn]) -> Vec<ResultColumn> {
    cols.iter().map(|c| ResultColumn { name: c.name().to_string(), data_type: effective_type(c.type_info()).to_lowercase() }).collect()
}

fn row_values(row: &MySqlRow) -> Vec<Value> {
    (0..row.columns().len()).map(|i| cell(row, i)).collect()
}

// ---- catalog ---------------------------------------------------------------------------------

/// Reads a text/number cell of an information_schema query (all cast to CHAR in SQL).
fn s(row: &MySqlRow, i: usize) -> Option<String> {
    row.try_get_unchecked::<Option<Vec<u8>>, _>(i).ok().flatten().map(|b| String::from_utf8_lossy(&b).into_owned())
}

fn st(row: &MySqlRow, i: usize) -> String {
    s(row, i).unwrap_or_default()
}

fn num(row: &MySqlRow, i: usize) -> i64 {
    st(row, i).parse().unwrap_or(0)
}

const COLUMNS_SQL: &str = "\
SELECT CAST(c.table_name AS CHAR), CAST(t.table_type AS CHAR), CAST(c.column_name AS CHAR), CAST(c.column_type AS CHAR), \
       CAST(c.is_nullable AS CHAR), CAST(c.column_default AS CHAR), CAST(c.column_comment AS CHAR), \
       CAST(COALESCE(t.table_rows, 0) AS CHAR) \
FROM information_schema.columns c \
JOIN information_schema.tables t ON t.table_schema = c.table_schema AND t.table_name = c.table_name \
WHERE c.table_schema = ? AND (? IS NULL OR c.table_name = ?) \
ORDER BY c.table_name, c.ordinal_position";

const KEYS_SQL: &str = "\
SELECT CAST(table_name AS CHAR), CAST(constraint_name AS CHAR), CAST(column_name AS CHAR), \
       CAST(referenced_table_schema AS CHAR), CAST(referenced_table_name AS CHAR), CAST(referenced_column_name AS CHAR) \
FROM information_schema.key_column_usage \
WHERE table_schema = ? AND (? IS NULL OR table_name = ?) AND (constraint_name = 'PRIMARY' OR referenced_table_name IS NOT NULL) \
ORDER BY table_name, constraint_name, ordinal_position";

const INDEXES_SQL: &str = "\
SELECT CAST(table_name AS CHAR), CAST(index_name AS CHAR), CAST(non_unique AS CHAR), CAST(column_name AS CHAR) \
FROM information_schema.statistics \
WHERE table_schema = ? AND (? IS NULL OR table_name = ?) \
ORDER BY table_name, index_name, seq_in_index";

fn kind_of(table_type: &str) -> NodeKind {
    if table_type.contains("VIEW") { NodeKind::View } else { NodeKind::Table }
}

fn db_table(path: &[String]) -> Result<(&str, &str)> {
    match path {
        [d, t] => Ok((d, t)),
        _ => Err(sc::path_error("[database, table]", path)),
    }
}

impl MysqlDriver {
    async fn catalog_rows(&self, sql: &'static str, db: &str, table: Option<&str>) -> Result<Vec<MySqlRow>> {
        Ok(sqlx::query(sql).bind(db).bind(table).bind(table).fetch_all(&self.pool).await?)
    }

    async fn load_tables(&self, db: &str, table: Option<&str>) -> Result<Vec<TableInfo>> {
        let mut tables: BTreeMap<String, TableInfo> = BTreeMap::new();
        for r in self.catalog_rows(COLUMNS_SQL, db, table).await? {
            let name = st(&r, 0);
            let info = tables.entry(name.clone()).or_insert_with(|| TableInfo {
                path: vec![db.to_string(), name],
                kind: kind_of(&st(&r, 1)),
                columns: vec![],
                indexes: vec![],
                primary_key: vec![],
                row_estimate: Some(num(&r, 7)).filter(|_| kind_of(&st(&r, 1)) == NodeKind::Table),
                ddl: None,
            });
            info.columns.push(ColumnInfo {
                name: st(&r, 2),
                data_type: st(&r, 3),
                nullable: st(&r, 4) == "YES",
                is_primary_key: false,
                default_value: s(&r, 5),
                foreign_key: None,
                comment: s(&r, 6).filter(|c| !c.is_empty()),
            });
        }
        apply_keys(&mut tables, &self.catalog_rows(KEYS_SQL, db, table).await?);
        apply_indexes(&mut tables, &self.catalog_rows(INDEXES_SQL, db, table).await?);
        Ok(tables.into_values().collect())
    }

    async fn show_create(&self, db: &str, table: &str) -> Option<String> {
        let sql = format!("SHOW CREATE TABLE {}", D.quote_path(&[db.to_string(), table.to_string()]));
        let rows = sqlx::raw_sql(AssertSqlSafe(sql)).fetch_all(&self.pool).await.ok()?;
        rows.first().and_then(|r| s(r, 1))
    }

    /// Estimated rows from information_schema, `None` for views.
    async fn estimate(&self, db: &str, table: &str) -> Option<i64> {
        let sql = "SELECT CAST(COALESCE(table_rows, 0) AS CHAR), CAST(table_type AS CHAR) FROM information_schema.tables WHERE table_schema = ? AND table_name = ?";
        let row = sqlx::query(sql).bind(db).bind(table).fetch_optional(&self.pool).await.ok()??;
        Some(num(&row, 0)).filter(|_| kind_of(&st(&row, 1)) == NodeKind::Table)
    }

    async fn total_rows(&self, table_sql: &str, req: &BrowseRequest, est: Option<i64>) -> Option<i64> {
        let small = est.is_none_or(|e| e < EXACT_COUNT_BELOW);
        if !small && req.filters.is_empty() {
            return est;
        }
        let count = sc::count_stmt(Ctx::new(D), table_sql, &req.filters).ok()?;
        let sql = if small { count.sql } else { count.sql.replacen("SELECT", "SELECT /*+ MAX_EXECUTION_TIME(3000) */", 1) };
        let row = bind_all!(sqlx::query(AssertSqlSafe(sql)), count.params).fetch_one(&self.pool).await.ok()?;
        row.try_get_unchecked::<i64, _>(0).ok()
    }
}

fn apply_keys(tables: &mut BTreeMap<String, TableInfo>, rows: &[MySqlRow]) {
    for r in rows {
        let (table, constraint, column) = (st(r, 0), st(r, 1), st(r, 2));
        let Some(t) = tables.get_mut(&table) else { continue };
        if constraint == "PRIMARY" {
            t.primary_key.push(column.clone());
            if let Some(c) = t.columns.iter_mut().find(|c| c.name == column) {
                c.is_primary_key = true;
                c.nullable = false;
            }
        } else if let Some(c) = t.columns.iter_mut().find(|c| c.name == column) {
            c.foreign_key = Some(ForeignKeyRef { path: vec![st(r, 3), st(r, 4)], column: st(r, 5) });
        }
    }
}

fn apply_indexes(tables: &mut BTreeMap<String, TableInfo>, rows: &[MySqlRow]) {
    for r in rows {
        let (table, index, column) = (st(r, 0), st(r, 1), st(r, 3));
        let Some(t) = tables.get_mut(&table) else { continue };
        match t.indexes.iter_mut().find(|i| i.name == index) {
            Some(i) => i.columns.push(column),
            None => t.indexes.push(IndexInfo { primary: index == "PRIMARY", unique: st(r, 2) == "0", name: index, columns: vec![column] }),
        }
    }
}

// ---- Driver ----------------------------------------------------------------------------------

#[async_trait]
impl Driver for MysqlDriver {
    fn kind(&self) -> DbKind {
        self.kind
    }

    async fn ping(&self) -> Result<TestResult> {
        let start = Instant::now();
        let row = sqlx::raw_sql("SELECT VERSION()").fetch_one(&self.pool).await?;
        let version = s(&row, 0).unwrap_or_default();
        let label = if version.to_lowercase().contains("mariadb") { "MariaDB" } else { "MySQL" };
        let version = version.split('-').next().unwrap_or_default();
        Ok(TestResult { ok: true, latency_ms: Some(start.elapsed().as_millis() as u64), server_version: Some(format!("{label} {version}")), error: None })
    }

    async fn list_children(&self, path: &[String]) -> Result<Vec<SchemaNode>> {
        match path {
            [] => self.list_databases().await,
            [db] => self.list_relations(db).await,
            [db, table] => self.list_columns(db, table).await,
            _ => Err(sc::path_error("[], [database] or [database, table]", path)),
        }
    }

    async fn describe(&self, path: &[String]) -> Result<TableInfo> {
        let (db, table) = db_table(path)?;
        let mut info = self.load_tables(db, Some(table)).await?.into_iter().next().ok_or_else(|| Error::NotFound(format!("Table {db}.{table} not found")))?;
        info.ddl = self.show_create(db, table).await;
        Ok(info)
    }

    async fn describe_schema(&self, path: &[String]) -> Result<Vec<TableInfo>> {
        match path {
            [db] => self.load_tables(db, None).await,
            _ => Err(sc::path_error("[database]", path)),
        }
    }

    async fn fetch_rows(&self, path: &[String], req: &BrowseRequest) -> Result<BrowseResult> {
        db_table(path)?;
        let table_sql = D.quote_path(path);
        let select = sc::select_stmt(Ctx::new(D), &table_sql, "*", req)?;
        let started = Instant::now();
        let rows = bind_all!(sqlx::query(AssertSqlSafe(select.sql.clone())), select.params).fetch_all(&self.pool).await?;
        let columns = match rows.first() {
            Some(r) => result_columns(r.columns()),
            None => describe_columns(&mut *self.pool.acquire().await?, &select.sql).await,
        };
        let result = QueryResult {
            columns,
            rows: rows.iter().map(row_values).collect(),
            rows_affected: None,
            duration_ms: started.elapsed().as_millis() as u64,
            truncated: false,
            statement: Some(select.sql),
            notices: vec![],
        };
        let est = self.estimate(&path[0], &path[1]).await;
        let total = self.total_rows(&table_sql, req, est).await;
        Ok(BrowseResult { result, total_rows: total })
    }

    async fn apply_changes(&self, path: &[String], changes: &[RowChange], dry_run: bool) -> Result<ApplyResult> {
        db_table(path)?;
        let plan = plan_changes(D, &D.quote_path(path), changes, None)?;
        let statements: Vec<String> = plan.iter().map(|p| p.preview.clone()).collect();
        if dry_run {
            return Ok(ApplyResult { statements, applied: 0 });
        }
        let mut tx = self.pool.begin().await?;
        let mut applied = 0;
        for p in &plan {
            applied += bind_all!(sqlx::query(AssertSqlSafe(p.stmt.sql.clone())), p.stmt.params).execute(&mut *tx).await?.rows_affected();
        }
        tx.commit().await?;
        Ok(ApplyResult { statements, applied })
    }

    async fn execute(&self, query: &str, opts: &ExecOptions) -> Result<Vec<QueryResult>> {
        let mut raw = self.pool.acquire().await?;
        let thread_id: u64 = sqlx::raw_sql("SELECT CONNECTION_ID()").fetch_one(&mut *raw).await.ok().and_then(|r| s(&r, 0)).and_then(|t| t.parse().ok()).unwrap_or(0);
        let pool = self.pool.clone();
        let mut conn = sc::ConnGuard::new(
            raw,
            Box::new(move || {
                sc::spawn_detached(async move {
                    if thread_id != 0 {
                        let _ = sqlx::raw_sql(AssertSqlSafe(format!("KILL QUERY {thread_id}"))).execute(&pool).await;
                    }
                })
            }),
        );
        let context = opts.context.as_deref().filter(|c| !c.is_empty());
        let statements = split_statements(D, query);
        // `USE`, `SET`, open transactions: session state that must not go back to the pool, or later
        // queries would silently run against the wrong database / settings.
        let tainted = context.is_some() || statements.iter().any(|s| sc::starts_with_word(s, &["USE", "SET", "BEGIN", "START", "LOCK", "PREPARE"]));
        let outcome: Result<Vec<QueryResult>> = async {
            if let Some(db) = context {
                sqlx::raw_sql(AssertSqlSafe(format!("USE {}", D.quote_ident(db)))).execute(&mut *conn).await?;
            }
            let mut results = Vec::new();
            for stmt in &statements {
                results.push(run_statement(&mut conn, stmt, opts.limit).await?);
            }
            Ok(results)
        }
        .await;
        conn.finish(tainted);
        outcome
    }

    async fn close(&self) {
        self.pool.close().await;
    }
}

impl MysqlDriver {
    async fn list_databases(&self) -> Result<Vec<SchemaNode>> {
        let sql = "SELECT CAST(s.schema_name AS CHAR), \
                   CAST((SELECT COUNT(*) FROM information_schema.tables t WHERE t.table_schema = s.schema_name AND t.table_type = 'BASE TABLE') AS CHAR) \
                   FROM information_schema.schemata s ORDER BY s.schema_name";
        let rows = sqlx::raw_sql(sql).fetch_all(&self.pool).await?;
        Ok(rows
            .iter()
            .map(|r| (st(r, 0), num(r, 1)))
            .filter(|(name, _)| !SYSTEM_DATABASES.contains(&name.to_lowercase().as_str()) || self.configured_db.as_deref() == Some(name))
            .map(|(name, count)| SchemaNode {
                path: vec![name.clone()],
                name,
                kind: NodeKind::Database,
                has_children: true,
                detail: Some(format!("{count} {}", if count == 1 { "table" } else { "tables" })),
                subtype: None,
            })
            .collect())
    }

    async fn list_relations(&self, db: &str) -> Result<Vec<SchemaNode>> {
        let sql = "SELECT CAST(table_name AS CHAR), CAST(table_type AS CHAR), CAST(COALESCE(table_rows, 0) AS CHAR) \
                   FROM information_schema.tables WHERE table_schema = ? ORDER BY table_name";
        let rows = sqlx::query(sql).bind(db).fetch_all(&self.pool).await?;
        Ok(rows
            .iter()
            .map(|r| {
                let (name, kind) = (st(r, 0), kind_of(&st(r, 1)));
                let detail = Some(num(r, 2)).filter(|n| *n > 0 && kind == NodeKind::Table).map(format_count);
                SchemaNode { path: vec![db.to_string(), name.clone()], name, kind, has_children: true, detail, subtype: None }
            })
            .collect())
    }

    async fn list_columns(&self, db: &str, table: &str) -> Result<Vec<SchemaNode>> {
        let info = self.load_tables(db, Some(table)).await?.into_iter().next().ok_or_else(|| Error::NotFound(format!("Table {db}.{table} not found")))?;
        Ok(info
            .columns
            .into_iter()
            .map(|c| SchemaNode {
                path: vec![db.to_string(), table.to_string(), c.name.clone()],
                name: c.name,
                kind: NodeKind::Column,
                has_children: false,
                detail: Some(c.data_type),
                subtype: None,
            })
            .collect())
    }
}

async fn describe_columns(conn: &mut sqlx::MySqlConnection, sql: &str) -> Vec<ResultColumn> {
    match sqlx::Executor::prepare(&mut *conn, AssertSqlSafe(sql.to_string()).into_sql_str()).await {
        Ok(stmt) => result_columns(stmt.columns()),
        Err(_) => Vec::new(),
    }
}

async fn run_statement(conn: &mut sqlx::MySqlConnection, sql: &str, limit: u64) -> Result<QueryResult> {
    let mut acc = Accumulator::new(limit);
    let mut affected = None;
    {
        let mut stream = sqlx::raw_sql(AssertSqlSafe(sql.to_string())).fetch_many(&mut *conn);
        while let Some(item) = stream.next().await {
            match item? {
                Either::Left(done) => affected = Some(done.rows_affected()),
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

    fn cfg(v: Value) -> ConnectionConfig {
        let mut base = json!({"id": "m", "name": "m", "kind": "mysql", "env": "local", "readOnly": false, "aiAccess": "off"});
        base.as_object_mut().unwrap().extend(v.as_object().unwrap().clone());
        serde_json::from_value(base).unwrap()
    }

    #[test]
    fn ssl_modes() {
        assert!(matches!(ssl_mode(&cfg(json!({}))), MySqlSslMode::Preferred));
        assert!(matches!(ssl_mode(&cfg(json!({"ssl": true}))), MySqlSslMode::Required));
        assert!(matches!(ssl_mode(&cfg(json!({"options": {"sslmode": "verify-ca"}}))), MySqlSslMode::VerifyCa));
    }

    #[test]
    fn bit_values() {
        assert_eq!(bits_to_json(&[0x01, 0x00]), json!(256));
        assert_eq!(bits_to_json(&[0; 9]), json_binary(&[0; 9]));
    }

    #[test]
    fn url_host_is_parsed() {
        assert!(connect_options(&cfg(json!({"host": "mysql://u:p@localhost:3307/db"})), None).is_ok());
        assert!(connect_options(&cfg(json!({"host": "mysql://[bad"})), None).is_err());
    }

    /// Needs a live server: KALEIDB_TEST_MYSQL_URL=mysql://user:pass@host/db
    #[tokio::test]
    #[ignore]
    async fn live_roundtrip() {
        let url = std::env::var("KALEIDB_TEST_MYSQL_URL").expect("KALEIDB_TEST_MYSQL_URL");
        let d = MysqlDriver::connect(&cfg(json!({"host": url})), None).await.unwrap();
        let opts = ExecOptions { query_id: "q".into(), limit: 3, confirmed_destructive: false, context: None };
        let setup = "drop table if exists kaleidb_t; create table kaleidb_t (id int auto_increment primary key, n decimal(30,5), j json, b blob, d datetime, t time, flag tinyint(1)); \
                     insert into kaleidb_t (n, j, b, d, t, flag) select 1.5, '{\"x\":1}', 'ab', now(), '10:20:30', 1 from information_schema.tables limit 10;";
        d.execute(setup, &opts).await.unwrap();
        let db: String = sqlx::query_scalar("SELECT DATABASE()").fetch_one(&d.pool).await.unwrap();
        let path = vec![db, "kaleidb_t".to_string()];
        assert_eq!(d.describe(&path).await.unwrap().primary_key, vec!["id"]);
        let rows = d.fetch_rows(&path, &BrowseRequest { offset: 0, limit: 5, sort: vec![], filters: vec![] }).await.unwrap();
        assert_eq!(rows.result.rows[0][2], json!({"x": 1}));
        assert_eq!(rows.result.rows[0][3], json!({"$binary": "YWI="}));
        let r = d.execute("select * from kaleidb_t; select 1", &opts).await.unwrap();
        assert!(r[0].truncated && r[0].rows.len() == 3 && r.len() == 2);
        d.execute("drop table kaleidb_t", &opts).await.unwrap();
    }
}
