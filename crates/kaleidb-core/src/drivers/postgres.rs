//! PostgreSQL driver. Paths: [] -> schemas, [schema] -> tables / views / materialized views,
//! [schema, table] -> columns.
//!
//! Every value is read in Postgres' text format (simple-protocol results for free-form queries,
//! `::text` casts for table browsing) and converted to JSON by type name, so no type can panic or
//! fail to decode.
use super::sql_common::{
    self as sc, bind_all, format_count, json_binary, json_float, json_int, plan_changes, returns_rows_hint, split_statements,
    Accumulator, Ctx, Dialect,
};
use crate::driver::Driver;
use crate::error::{Error, Result};
use crate::model::*;
use async_trait::async_trait;
use futures::StreamExt;
use sqlx::Either;
use serde_json::Value;
use sqlx::postgres::{PgColumn, PgConnectOptions, PgPool, PgPoolOptions, PgRow, PgSslMode};
use sqlx::{AssertSqlSafe, Column, Row as _, SqlSafeStr, Statement, TypeInfo, ValueRef};
use std::collections::{BTreeMap, HashMap};
use std::str::FromStr;
use std::time::{Duration, Instant};

const D: Dialect = Dialect::Postgres;
/// Tables with fewer estimated rows get an exact COUNT.
const EXACT_COUNT_BELOW: i64 = 200_000;

pub struct PostgresDriver {
    pool: PgPool,
}

impl PostgresDriver {
    pub async fn connect(cfg: &ConnectionConfig, password: Option<String>) -> Result<Self> {
        let opts = connect_options(cfg, password)?;
        let pool = PgPoolOptions::new()
            .max_connections(4)
            .acquire_timeout(Duration::from_secs(8))
            .connect_with(opts)
            .await
            .map_err(|e| Error::Connection(e.to_string()))?;
        Ok(PostgresDriver { pool })
    }
}

fn connect_options(cfg: &ConnectionConfig, password: Option<String>) -> Result<PgConnectOptions> {
    let bad = |e: sqlx::Error| Error::Connection(format!("Invalid connection settings: {e}"));
    let host = cfg.host.as_deref().map(str::trim).filter(|h| !h.is_empty());
    let mut o = match host {
        Some(h) if h.contains("://") => PgConnectOptions::from_str(h).map_err(bad)?,
        _ => {
            let mut o = PgConnectOptions::new_without_pgpass().host(host.unwrap_or("localhost")).port(cfg.port.unwrap_or(5432));
            if let Some(u) = cfg.user.as_deref().filter(|u| !u.is_empty()) {
                o = o.username(u);
            }
            o
        }
    };
    if let Some(db) = cfg.database.as_deref().filter(|d| !d.is_empty()) {
        o = o.database(db);
    }
    if let Some(p) = password {
        o = o.password(&p);
    }
    o = o.ssl_mode(ssl_mode(cfg));
    if let Some(cert) = cfg.options.get("sslrootcert") {
        o = o.ssl_root_cert(cert);
    }
    if let Some(app) = cfg.options.get("application_name") {
        o = o.application_name(app);
    }
    Ok(o.options(server_options(cfg)))
}

fn ssl_mode(cfg: &ConnectionConfig) -> PgSslMode {
    match cfg.options.get("sslmode").map(|m| m.to_ascii_lowercase()).as_deref() {
        Some("disable") => PgSslMode::Disable,
        Some("allow") => PgSslMode::Allow,
        Some("prefer") => PgSslMode::Prefer,
        Some("require") => PgSslMode::Require,
        Some("verify-ca") => PgSslMode::VerifyCa,
        Some("verify-full") => PgSslMode::VerifyFull,
        _ if cfg.ssl => PgSslMode::Require,
        _ => PgSslMode::Prefer,
    }
}

/// Session settings sent at startup: our output formats plus any user supplied server settings.
fn server_options(cfg: &ConnectionConfig) -> Vec<(String, String)> {
    let mut out = vec![("bytea_output".to_string(), "hex".to_string()), ("datestyle".to_string(), "ISO,MDY".to_string())];
    for key in ["statement_timeout", "lock_timeout", "idle_in_transaction_session_timeout", "search_path", "timezone"] {
        if let Some(v) = cfg.options.get(key).filter(|v| !v.is_empty() && !v.contains(char::is_whitespace)) {
            out.push((key.to_string(), v.clone()));
        }
    }
    out
}

// ---- text -> JSON ----------------------------------------------------------------------------

/// Lower-cases and unwraps array notation: `_int4` / `INT4[]` -> ("int4", true).
fn normalize_type(name: &str) -> (String, bool) {
    let n = name.trim().trim_matches('"').to_lowercase();
    if let Some(elem) = n.strip_suffix("[]") {
        (elem.to_string(), true)
    } else if let Some(elem) = n.strip_prefix('_') {
        (elem.to_string(), true)
    } else {
        (n, false)
    }
}

/// Converts one text-format value of the named type to JSON.
fn decode_text(type_name: &str, text: &str) -> Value {
    let (base, array) = normalize_type(type_name);
    if array {
        return parse_array(text, &base).unwrap_or_else(|| Value::String(text.to_string()));
    }
    decode_scalar(&base, text)
}

fn decode_scalar(base: &str, s: &str) -> Value {
    match base {
        "bool" => Value::Bool(s == "t" || s == "true"),
        "int2" | "int4" | "int8" => s.parse::<i64>().map(json_int).unwrap_or_else(|_| Value::String(s.into())),
        "oid" => s.parse::<u64>().map(sc::json_uint).unwrap_or_else(|_| Value::String(s.into())),
        "float4" | "float8" => s.parse::<f64>().map(json_float).unwrap_or_else(|_| Value::String(s.into())),
        "json" | "jsonb" => serde_json::from_str(s).unwrap_or_else(|_| Value::String(s.into())),
        "bytea" => decode_bytea(s),
        "timestamp" | "timestamptz" => Value::String(iso_timestamp(s)),
        _ => Value::String(s.to_string()),
    }
}

fn decode_bytea(s: &str) -> Value {
    let Some(hex) = s.strip_prefix("\\x") else { return Value::String(s.into()) };
    let bytes: Option<Vec<u8>> = (0..hex.len())
        .step_by(2)
        .map(|i| hex.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok()))
        .collect();
    bytes.map(|b| json_binary(&b)).unwrap_or_else(|| Value::String(s.into()))
}

/// `2024-01-02 03:04:05+00` -> `2024-01-02T03:04:05+00:00`.
fn iso_timestamp(s: &str) -> String {
    if !s.as_bytes().first().is_some_and(u8::is_ascii_digit) {
        return s.to_string();
    }
    let mut out = s.replacen(' ', "T", 1);
    if let Some(pos) = out.rfind(['+', '-']).filter(|p| *p > 10) {
        if out.len() - pos == 3 {
            out.push_str(":00");
        }
    }
    out
}

/// Parses `{a,"b c",NULL,{1,2}}` into nested JSON arrays whose elements are decoded as `elem`.
fn parse_array(text: &str, elem: &str) -> Option<Value> {
    let body = text.find('=').filter(|_| text.starts_with('[')).map(|i| &text[i + 1..]).unwrap_or(text);
    let chars: Vec<char> = body.chars().collect();
    let mut pos = 0;
    let value = parse_array_at(&chars, &mut pos, elem)?;
    (pos == chars.len()).then_some(value)
}

fn parse_array_at(chars: &[char], pos: &mut usize, elem: &str) -> Option<Value> {
    if chars.get(*pos) != Some(&'{') {
        return None;
    }
    *pos += 1;
    let mut items = Vec::new();
    loop {
        match chars.get(*pos)? {
            '}' => {
                *pos += 1;
                return Some(Value::Array(items));
            }
            ',' => *pos += 1,
            '{' => items.push(parse_array_at(chars, pos, elem)?),
            '"' => items.push(decode_scalar(elem, &read_quoted(chars, pos)?)),
            _ => {
                let start = *pos;
                while !matches!(chars.get(*pos)?, ',' | '}') {
                    *pos += 1;
                }
                let raw: String = chars[start..*pos].iter().collect();
                items.push(if raw.eq_ignore_ascii_case("null") { Value::Null } else { decode_scalar(elem, &raw) });
            }
        }
    }
}

fn read_quoted(chars: &[char], pos: &mut usize) -> Option<String> {
    *pos += 1;
    let mut out = String::new();
    loop {
        match *chars.get(*pos)? {
            '\\' => {
                out.push(*chars.get(*pos + 1)?);
                *pos += 2;
            }
            '"' => {
                *pos += 1;
                return Some(out);
            }
            c => {
                out.push(c);
                *pos += 1;
            }
        }
    }
}

fn cell(row: &PgRow, i: usize, type_name: &str) -> Value {
    let Ok(raw) = row.try_get_raw(i) else { return Value::Null };
    if raw.is_null() {
        return Value::Null;
    }
    let Ok(bytes) = raw.as_bytes() else { return Value::Null };
    match std::str::from_utf8(bytes) {
        Ok(text) => decode_text(type_name, text),
        Err(_) => json_binary(bytes),
    }
}

fn type_name_of(col: &PgColumn) -> String {
    col.type_info().name().to_lowercase()
}

fn result_columns(cols: &[PgColumn]) -> Vec<ResultColumn> {
    cols.iter().map(|c| ResultColumn { name: c.name().to_string(), data_type: type_name_of(c) }).collect()
}

fn row_values(row: &PgRow) -> Vec<Value> {
    row.columns().iter().enumerate().map(|(i, c)| cell(row, i, &type_name_of(c))).collect()
}

// ---- catalog queries -------------------------------------------------------------------------

/// One column of a relation, as the catalog describes it.
struct ColRow {
    table: String,
    relkind: String,
    name: String,
    format_type: String,
    base_type: String,
    not_null: bool,
    default: Option<String>,
    comment: Option<String>,
    estimate: i64,
}

struct FkRow {
    table: String,
    name: String,
    columns: Vec<String>,
    ref_schema: String,
    ref_table: String,
    ref_columns: Vec<String>,
}

/// Everything `describe` / `describe_schema` need, loaded in four queries.
struct Catalog {
    tables: Vec<TableInfo>,
    fks: Vec<FkRow>,
    index_defs: HashMap<String, Vec<String>>,
}

const COLUMNS_SQL: &str = "\
SELECT c.relname::text, c.relkind::text, a.attname::text, format_type(a.atttypid, a.atttypmod), \
       (CASE WHEN t.typtype = 'd' THEN bt.typname ELSE t.typname END)::text, a.attnotnull, \
       pg_get_expr(d.adbin, d.adrelid), col_description(c.oid, a.attnum), c.reltuples::bigint \
FROM pg_class c \
JOIN pg_namespace n ON n.oid = c.relnamespace \
JOIN pg_attribute a ON a.attrelid = c.oid AND a.attnum > 0 AND NOT a.attisdropped \
JOIN pg_type t ON t.oid = a.atttypid \
LEFT JOIN pg_type bt ON bt.oid = t.typbasetype \
LEFT JOIN pg_attrdef d ON d.adrelid = c.oid AND d.adnum = a.attnum \
WHERE n.nspname = $1 AND c.relkind IN ('r', 'p', 'v', 'm', 'f') AND ($2::text IS NULL OR c.relname = $2) \
ORDER BY c.relname, a.attnum";

const CONSTRAINTS_SQL: &str = "\
SELECT c.relname::text, con.contype::text, con.conname::text, \
  ARRAY(SELECT a.attname::text FROM unnest(con.conkey) WITH ORDINALITY k(num, ord) \
        JOIN pg_attribute a ON a.attrelid = con.conrelid AND a.attnum = k.num ORDER BY k.ord), \
  COALESCE(fn.nspname::text, ''), COALESCE(fc.relname::text, ''), \
  ARRAY(SELECT a.attname::text FROM unnest(COALESCE(con.confkey, '{}'::int2[])) WITH ORDINALITY k(num, ord) \
        JOIN pg_attribute a ON a.attrelid = con.confrelid AND a.attnum = k.num ORDER BY k.ord) \
FROM pg_constraint con \
JOIN pg_class c ON c.oid = con.conrelid \
JOIN pg_namespace n ON n.oid = c.relnamespace \
LEFT JOIN pg_class fc ON fc.oid = con.confrelid \
LEFT JOIN pg_namespace fn ON fn.oid = fc.relnamespace \
WHERE n.nspname = $1 AND con.contype IN ('p', 'f') AND ($2::text IS NULL OR c.relname = $2) \
ORDER BY c.relname, con.conname";

const INDEXES_SQL: &str = "\
SELECT c.relname::text, i.relname::text, ix.indisunique, ix.indisprimary, \
  ARRAY(SELECT pg_get_indexdef(ix.indexrelid, k.n, true) FROM generate_series(1, ix.indnkeyatts::int) k(n) ORDER BY k.n), \
  pg_get_indexdef(ix.indexrelid) \
FROM pg_index ix \
JOIN pg_class c ON c.oid = ix.indrelid \
JOIN pg_class i ON i.oid = ix.indexrelid \
JOIN pg_namespace n ON n.oid = c.relnamespace \
WHERE n.nspname = $1 AND ($2::text IS NULL OR c.relname = $2) \
ORDER BY c.relname, i.relname";

fn node_kind(relkind: &str) -> (NodeKind, Option<&'static str>) {
    match relkind {
        "v" => (NodeKind::View, None),
        "m" => (NodeKind::MaterializedView, None),
        "p" => (NodeKind::Table, Some("partitioned")),
        "f" => (NodeKind::Table, Some("foreign")),
        _ => (NodeKind::Table, None),
    }
}

fn estimate(n: i64) -> Option<i64> {
    (n >= 0).then_some(n)
}

impl PostgresDriver {
    async fn load_columns(&self, schema: &str, table: Option<&str>) -> Result<Vec<ColRow>> {
        let rows = sqlx::query(COLUMNS_SQL).bind(schema).bind(table).fetch_all(&self.pool).await?;
        rows.iter()
            .map(|r| {
                Ok(ColRow {
                    table: r.try_get(0)?,
                    relkind: r.try_get(1)?,
                    name: r.try_get(2)?,
                    format_type: r.try_get(3)?,
                    base_type: r.try_get(4)?,
                    not_null: r.try_get(5)?,
                    default: r.try_get(6)?,
                    comment: r.try_get(7)?,
                    estimate: r.try_get(8)?,
                })
            })
            .collect::<std::result::Result<_, sqlx::Error>>()
            .map_err(Error::from)
    }

    async fn load_catalog(&self, schema: &str, table: Option<&str>) -> Result<Catalog> {
        let cols = self.load_columns(schema, table).await?;
        let cons = sqlx::query(CONSTRAINTS_SQL).bind(schema).bind(table).fetch_all(&self.pool).await?;
        let idx = sqlx::query(INDEXES_SQL).bind(schema).bind(table).fetch_all(&self.pool).await?;
        let mut tables = tables_from_columns(schema, cols);
        let mut fks = Vec::new();
        for r in &cons {
            let (t, kind): (String, String) = (r.try_get(0)?, r.try_get(1)?);
            let columns: Vec<String> = r.try_get(3)?;
            if kind == "p" {
                mark_primary_key(&mut tables, &t, &columns);
            } else {
                fks.push(FkRow {
                    table: t,
                    name: r.try_get(2)?,
                    columns,
                    ref_schema: r.try_get(4)?,
                    ref_table: r.try_get(5)?,
                    ref_columns: r.try_get(6)?,
                });
            }
        }
        attach_foreign_keys(&mut tables, &fks);
        let index_defs = attach_indexes(&mut tables, &idx)?;
        Ok(Catalog { tables: tables.into_values().collect(), fks, index_defs })
    }

    async fn type_maps(&self, schema: &str, table: &str) -> Result<(HashMap<String, String>, Vec<ColRow>, Option<i64>)> {
        let cols = self.load_columns(schema, Some(table)).await?;
        if cols.is_empty() {
            return Err(Error::NotFound(format!("Table {schema}.{table} not found")));
        }
        let types = cols.iter().map(|c| (c.name.clone(), c.format_type.clone())).collect();
        let est = estimate(cols[0].estimate);
        Ok((types, cols, est))
    }

    async fn view_definition(&self, schema: &str, name: &str, materialized: bool) -> Option<String> {
        let sql = "SELECT pg_get_viewdef(c.oid, true) FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace WHERE n.nspname = $1 AND c.relname = $2";
        let def: Option<String> = sqlx::query_scalar(sql).bind(schema).bind(name).fetch_one(&self.pool).await.ok()?;
        let kw = if materialized { "MATERIALIZED VIEW" } else { "VIEW" };
        def.map(|d| format!("CREATE {kw} {} AS\n{}", D.quote_path(&[schema.to_string(), name.to_string()]), d.trim()))
    }
}

fn tables_from_columns(schema: &str, cols: Vec<ColRow>) -> BTreeMap<String, TableInfo> {
    let mut tables: BTreeMap<String, TableInfo> = BTreeMap::new();
    for c in cols {
        let (kind, _) = node_kind(&c.relkind);
        let info = tables.entry(c.table.clone()).or_insert_with(|| TableInfo {
            path: vec![schema.to_string(), c.table.clone()],
            kind,
            columns: vec![],
            indexes: vec![],
            primary_key: vec![],
            row_estimate: estimate(c.estimate),
            ddl: None,
        });
        info.columns.push(ColumnInfo {
            name: c.name,
            data_type: c.format_type,
            nullable: !c.not_null,
            is_primary_key: false,
            default_value: c.default,
            foreign_key: None,
            comment: c.comment,
        });
    }
    tables
}

fn mark_primary_key(tables: &mut BTreeMap<String, TableInfo>, table: &str, columns: &[String]) {
    let Some(t) = tables.get_mut(table) else { return };
    t.primary_key = columns.to_vec();
    for c in t.columns.iter_mut().filter(|c| columns.contains(&c.name)) {
        c.is_primary_key = true;
    }
}

fn attach_foreign_keys(tables: &mut BTreeMap<String, TableInfo>, fks: &[FkRow]) {
    for fk in fks {
        let Some(t) = tables.get_mut(&fk.table) else { continue };
        for (col, target) in fk.columns.iter().zip(&fk.ref_columns) {
            if let Some(c) = t.columns.iter_mut().find(|c| &c.name == col) {
                c.foreign_key = Some(ForeignKeyRef { path: vec![fk.ref_schema.clone(), fk.ref_table.clone()], column: target.clone() });
            }
        }
    }
}

fn attach_indexes(tables: &mut BTreeMap<String, TableInfo>, rows: &[PgRow]) -> Result<HashMap<String, Vec<String>>> {
    let mut defs: HashMap<String, Vec<String>> = HashMap::new();
    for r in rows {
        let (table, name): (String, String) = (r.try_get(0)?, r.try_get(1)?);
        let (unique, primary): (bool, bool) = (r.try_get(2)?, r.try_get(3)?);
        if !primary {
            defs.entry(table.clone()).or_default().push(r.try_get(5)?);
        }
        if let Some(t) = tables.get_mut(&table) {
            t.indexes.push(IndexInfo { name, columns: r.try_get(4)?, unique, primary });
        }
    }
    Ok(defs)
}

/// Rebuilds a CREATE TABLE statement (columns, primary key, foreign keys) plus its indexes.
fn build_ddl(t: &TableInfo, fks: &[FkRow], index_defs: &[String]) -> String {
    let q = |s: &str| D.quote_ident(s);
    let list = |cols: &[String]| cols.iter().map(|c| q(c)).collect::<Vec<_>>().join(", ");
    let mut lines: Vec<String> = t
        .columns
        .iter()
        .map(|c| {
            let not_null = if c.nullable { "" } else { " NOT NULL" };
            let default = c.default_value.as_ref().map(|d| format!(" DEFAULT {d}")).unwrap_or_default();
            format!("  {} {}{not_null}{default}", q(&c.name), c.data_type)
        })
        .collect();
    if !t.primary_key.is_empty() {
        lines.push(format!("  PRIMARY KEY ({})", list(&t.primary_key)));
    }
    for fk in fks.iter().filter(|f| t.path.get(1) == Some(&f.table)) {
        let target = D.quote_path(&[fk.ref_schema.clone(), fk.ref_table.clone()]);
        lines.push(format!("  CONSTRAINT {} FOREIGN KEY ({}) REFERENCES {target} ({})", q(&fk.name), list(&fk.columns), list(&fk.ref_columns)));
    }
    let mut ddl = format!("CREATE TABLE {} (\n{}\n);", D.quote_path(&t.path), lines.join(",\n"));
    for def in index_defs {
        ddl.push_str(&format!("\n{def};"));
    }
    ddl
}

fn schema_table(path: &[String]) -> Result<(&str, &str)> {
    match path {
        [s, t] => Ok((s, t)),
        _ => Err(sc::path_error("[schema, table]", path)),
    }
}

fn browse_projection(cols: &[ColRow]) -> String {
    cols.iter().map(|c| format!("{}::text AS {}", format!("{}.{}", D.quote_ident("t"), D.quote_ident(&c.name)), D.quote_ident(&c.name))).collect::<Vec<_>>().join(", ")
}

impl PostgresDriver {
    /// Exact COUNT for small tables, the planner's estimate for big ones.
    async fn total_rows(&self, table_sql: &str, req: &BrowseRequest, types: &HashMap<String, String>, est: Option<i64>) -> Option<i64> {
        let ctx = Ctx::new(D).with_types(types).with_alias("t");
        let count = sc::count_stmt(ctx, table_sql, &req.filters).ok()?;
        let small = est.is_none_or(|e| e < EXACT_COUNT_BELOW);
        if !small && req.filters.is_empty() {
            return est;
        }
        let mut tx = self.pool.begin().await.ok()?;
        if !small {
            sqlx::query("SET LOCAL statement_timeout = 3000").execute(&mut *tx).await.ok()?;
        }
        let total = bind_all!(sqlx::query_scalar::<_, i64>(AssertSqlSafe(count.sql)), count.params).fetch_one(&mut *tx).await.ok();
        total
    }
}

// ---- Driver ----------------------------------------------------------------------------------

#[async_trait]
impl Driver for PostgresDriver {
    fn kind(&self) -> DbKind {
        DbKind::Postgres
    }

    async fn ping(&self) -> Result<TestResult> {
        let start = Instant::now();
        let version: String = sqlx::query_scalar("SELECT version()").fetch_one(&self.pool).await?;
        let short = version.split_whitespace().take(2).collect::<Vec<_>>().join(" ");
        Ok(TestResult { ok: true, latency_ms: Some(start.elapsed().as_millis() as u64), server_version: Some(short), error: None })
    }

    async fn list_children(&self, path: &[String]) -> Result<Vec<SchemaNode>> {
        match path {
            [] => self.list_schemas().await,
            [schema] => self.list_relations(schema).await,
            [schema, table] => self.list_columns(schema, table).await,
            _ => Err(sc::path_error("[], [schema] or [schema, table]", path)),
        }
    }

    async fn describe(&self, path: &[String]) -> Result<TableInfo> {
        let (schema, table) = schema_table(path)?;
        let cat = self.load_catalog(schema, Some(table)).await?;
        let mut info = cat.tables.into_iter().next().ok_or_else(|| Error::NotFound(format!("Table {schema}.{table} not found")))?;
        info.ddl = match info.kind {
            NodeKind::View => self.view_definition(schema, table, false).await,
            NodeKind::MaterializedView => self.view_definition(schema, table, true).await,
            _ => Some(build_ddl(&info, &cat.fks, cat.index_defs.get(table).map(Vec::as_slice).unwrap_or(&[]))),
        };
        Ok(info)
    }

    async fn describe_schema(&self, path: &[String]) -> Result<Vec<TableInfo>> {
        match path {
            [schema] => Ok(self.load_catalog(schema, None).await?.tables),
            _ => Err(sc::path_error("[schema]", path)),
        }
    }

    async fn fetch_rows(&self, path: &[String], req: &BrowseRequest) -> Result<BrowseResult> {
        let (schema, table) = schema_table(path)?;
        let (types, cols, est) = self.type_maps(schema, table).await?;
        let table_sql = D.quote_path(path);
        let ctx = Ctx::new(D).with_types(&types).with_alias("t");
        let select = sc::select_stmt(ctx, &table_sql, &browse_projection(&cols), req)?;
        let started = Instant::now();
        let rows = bind_all!(sqlx::query(AssertSqlSafe(select.sql.clone())), select.params).fetch_all(&self.pool).await?;
        let columns: Vec<ResultColumn> = cols.iter().map(|c| ResultColumn { name: c.name.clone(), data_type: c.format_type.clone() }).collect();
        let data = rows.iter().map(|r| cols.iter().enumerate().map(|(i, c)| cell(r, i, &c.base_type)).collect()).collect();
        let result = QueryResult {
            columns,
            rows: data,
            rows_affected: None,
            duration_ms: started.elapsed().as_millis() as u64,
            truncated: false,
            statement: Some(select.sql),
            notices: vec![],
        };
        let total = self.total_rows(&table_sql, req, &types, est).await;
        Ok(BrowseResult { result, total_rows: total })
    }

    async fn apply_changes(&self, path: &[String], changes: &[RowChange], dry_run: bool) -> Result<ApplyResult> {
        let (schema, table) = schema_table(path)?;
        let types = self.type_maps(schema, table).await?.0;
        let plan = plan_changes(D, &D.quote_path(path), changes, Some(&types))?;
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
        let pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()").fetch_one(&mut *raw).await?;
        let pool = self.pool.clone();
        let mut conn = sc::ConnGuard::new(
            raw,
            Box::new(move || {
                sc::spawn_detached(async move {
                    let _ = sqlx::query("SELECT pg_cancel_backend($1)").bind(pid).execute(&pool).await;
                })
            }),
        );
        let scoped = opts.context.as_deref().filter(|c| !c.is_empty());
        let statements = split_statements(D, query);
        // SET / RESET / BEGIN change session state for good; such a connection must not return to the pool.
        let tainted = statements.iter().any(|s| sc::starts_with_word(s, &["SET", "RESET", "DISCARD", "BEGIN", "START", "LISTEN", "PREPARE"]) || s.to_lowercase().contains("set_config("));
        let mut results = Vec::new();
        let mut failure = None;
        if let Some(schema) = scoped {
            if let Err(e) = sqlx::raw_sql(AssertSqlSafe(format!("SET search_path TO {}, public", D.quote_ident(schema)))).execute(&mut *conn).await {
                conn.finish(true);
                return Err(e.into());
            }
        }
        for stmt in &statements {
            match run_statement(&mut conn, stmt, opts.limit).await {
                Ok(r) => results.push(r),
                Err(e) => {
                    failure = Some(e);
                    break;
                }
            }
        }
        let mut discard = tainted;
        if scoped.is_some() && !discard {
            discard = sqlx::raw_sql("RESET search_path").execute(&mut *conn).await.is_err();
        }
        conn.finish(discard);
        failure.map_or(Ok(results), Err)
    }

    async fn close(&self) {
        self.pool.close().await;
    }
}

impl PostgresDriver {
    async fn list_schemas(&self) -> Result<Vec<SchemaNode>> {
        let sql = "SELECT n.nspname::text, (SELECT count(*) FROM pg_class c WHERE c.relnamespace = n.oid AND c.relkind IN ('r', 'p', 'f')) \
                   FROM pg_namespace n \
                   WHERE n.nspname NOT IN ('pg_catalog', 'information_schema') AND n.nspname NOT LIKE 'pg\\_toast%' AND n.nspname NOT LIKE 'pg\\_temp\\_%' \
                   ORDER BY (n.nspname = 'public') DESC, n.nspname";
        let rows = sqlx::query(sql).fetch_all(&self.pool).await?;
        rows.iter()
            .map(|r| {
                let (name, count): (String, i64) = (r.try_get(0)?, r.try_get(1)?);
                let detail = format!("{count} {}", if count == 1 { "table" } else { "tables" });
                Ok(SchemaNode { path: vec![name.clone()], name, kind: NodeKind::Schema, has_children: true, detail: Some(detail), subtype: None })
            })
            .collect::<std::result::Result<_, sqlx::Error>>()
            .map_err(Error::from)
    }

    async fn list_relations(&self, schema: &str) -> Result<Vec<SchemaNode>> {
        let sql = "SELECT c.relname::text, c.relkind::text, c.reltuples::bigint FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace \
                   WHERE n.nspname = $1 AND c.relkind IN ('r', 'p', 'v', 'm', 'f') AND NOT c.relispartition \
                   ORDER BY c.relname";
        let rows = sqlx::query(sql).bind(schema).fetch_all(&self.pool).await?;
        rows.iter()
            .map(|r| {
                let (name, relkind, tuples): (String, String, i64) = (r.try_get(0)?, r.try_get(1)?, r.try_get(2)?);
                let (kind, subtype) = node_kind(&relkind);
                let detail = if relkind == "v" { None } else { estimate(tuples).filter(|n| *n > 0).map(format_count) };
                Ok(SchemaNode { path: vec![schema.to_string(), name.clone()], name, kind, has_children: true, detail, subtype: subtype.map(String::from) })
            })
            .collect::<std::result::Result<_, sqlx::Error>>()
            .map_err(Error::from)
    }

    async fn list_columns(&self, schema: &str, table: &str) -> Result<Vec<SchemaNode>> {
        let cols = self.load_columns(schema, Some(table)).await?;
        Ok(cols
            .into_iter()
            .map(|c| SchemaNode {
                path: vec![schema.to_string(), table.to_string(), c.name.clone()],
                name: c.name,
                kind: NodeKind::Column,
                has_children: false,
                detail: Some(c.format_type),
                subtype: None,
            })
            .collect())
    }
}

async fn describe_columns(conn: &mut sqlx::PgConnection, sql: &str) -> Vec<ResultColumn> {
    match sqlx::Executor::prepare(&mut *conn, AssertSqlSafe(sql.to_string()).into_sql_str()).await {
        Ok(stmt) => result_columns(stmt.columns()),
        Err(_) => Vec::new(),
    }
}

async fn run_statement(conn: &mut sqlx::PgConnection, sql: &str, limit: u64) -> Result<QueryResult> {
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

    #[test]
    fn decodes_scalars() {
        assert_eq!(decode_text("bool", "t"), json!(true));
        assert_eq!(decode_text("int4", "42"), json!(42));
        assert_eq!(decode_text("int8", "9007199254740993"), json!("9007199254740993"));
        assert_eq!(decode_text("float8", "1.5"), json!(1.5));
        assert_eq!(decode_text("float8", "NaN"), json!("NaN"));
        assert_eq!(decode_text("float4", "Infinity"), json!("Infinity"));
        assert_eq!(decode_text("numeric", "12345678901234567890.123456789"), json!("12345678901234567890.123456789"));
        assert_eq!(decode_text("jsonb", "{\"a\": [1, 2]}"), json!({"a": [1, 2]}));
        assert_eq!(decode_text("json", "not json"), json!("not json"));
        assert_eq!(decode_text("bytea", "\\x0102"), json!({"$binary": "AQI="}));
        assert_eq!(decode_text("uuid", "a0eebc99-9c0b-4ef8-bb6d-6bb9bd380a11"), json!("a0eebc99-9c0b-4ef8-bb6d-6bb9bd380a11"));
        assert_eq!(decode_text("mood", "happy"), json!("happy"));
        assert_eq!(decode_text("int4", "oops"), json!("oops"));
    }

    #[test]
    fn decodes_timestamps_to_iso() {
        assert_eq!(decode_text("timestamptz", "2024-01-02 03:04:05.5+00"), json!("2024-01-02T03:04:05.5+00:00"));
        assert_eq!(decode_text("timestamptz", "2024-01-02 03:04:05-05:30"), json!("2024-01-02T03:04:05-05:30"));
        assert_eq!(decode_text("timestamp", "2024-01-02 03:04:05"), json!("2024-01-02T03:04:05"));
        assert_eq!(decode_text("timestamp", "infinity"), json!("infinity"));
        assert_eq!(decode_text("date", "2024-01-02"), json!("2024-01-02"));
    }

    #[test]
    fn decodes_arrays() {
        assert_eq!(decode_text("_int4", "{1,2,NULL}"), json!([1, 2, null]));
        assert_eq!(decode_text("TEXT[]", "{a,\"b c\",\"q\\\"uote\",\"NULL\"}"), json!(["a", "b c", "q\"uote", "NULL"]));
        assert_eq!(decode_text("_int4", "{{1,2},{3,4}}"), json!([[1, 2], [3, 4]]));
        assert_eq!(decode_text("_int4", "{}"), json!([]));
        assert_eq!(decode_text("_jsonb", "{\"{\\\"a\\\": 1}\"}"), json!([{"a": 1}]));
        assert_eq!(decode_text("_int4", "[0:1]={5,6}"), json!([5, 6]));
        assert_eq!(decode_text("_bool", "{t,f}"), json!([true, false]));
        assert_eq!(decode_text("_int4", "{1,2"), json!("{1,2"));
    }

    #[test]
    fn ddl_is_reconstructed() {
        let t = TableInfo {
            path: vec!["public".into(), "posts".into()],
            kind: NodeKind::Table,
            columns: vec![
                ColumnInfo { name: "id".into(), data_type: "integer".into(), nullable: false, is_primary_key: true, default_value: Some("nextval('s'::regclass)".into()), foreign_key: None, comment: None },
                ColumnInfo { name: "user_id".into(), data_type: "integer".into(), nullable: true, is_primary_key: false, default_value: None, foreign_key: None, comment: None },
            ],
            indexes: vec![],
            primary_key: vec!["id".into()],
            row_estimate: None,
            ddl: None,
        };
        let fk = FkRow { table: "posts".into(), name: "posts_user".into(), columns: vec!["user_id".into()], ref_schema: "public".into(), ref_table: "users".into(), ref_columns: vec!["id".into()] };
        let ddl = build_ddl(&t, &[fk], &["CREATE INDEX i ON public.posts USING btree (user_id)".into()]);
        assert_eq!(
            ddl,
            "CREATE TABLE \"public\".\"posts\" (\n  \"id\" integer NOT NULL DEFAULT nextval('s'::regclass),\n  \"user_id\" integer,\n  PRIMARY KEY (\"id\"),\n  CONSTRAINT \"posts_user\" FOREIGN KEY (\"user_id\") REFERENCES \"public\".\"users\" (\"id\")\n);\nCREATE INDEX i ON public.posts USING btree (user_id);"
        );
    }

    #[test]
    fn ssl_options() {
        let mut cfg: ConnectionConfig = serde_json::from_value(json!({
            "id": "p", "name": "p", "kind": "postgres", "env": "local", "readOnly": false, "aiAccess": "off", "ssl": true
        }))
        .unwrap();
        assert!(matches!(ssl_mode(&cfg), PgSslMode::Require));
        cfg.options.insert("sslmode".into(), "verify-full".into());
        assert!(matches!(ssl_mode(&cfg), PgSslMode::VerifyFull));
        cfg.options.insert("statement_timeout".into(), "5000".into());
        assert!(server_options(&cfg).contains(&("statement_timeout".to_string(), "5000".to_string())));
    }

    /// Needs a live server: KALEIDB_TEST_PG_URL=postgres://user:pass@host/db
    #[tokio::test]
    #[ignore]
    async fn live_roundtrip() {
        let url = std::env::var("KALEIDB_TEST_PG_URL").expect("KALEIDB_TEST_PG_URL");
        let cfg: ConnectionConfig = serde_json::from_value(json!({
            "id": "p", "name": "p", "kind": "postgres", "env": "local", "readOnly": false, "aiAccess": "off", "host": url
        }))
        .unwrap();
        let d = PostgresDriver::connect(&cfg, None).await.unwrap();
        let opts = ExecOptions { query_id: "q".into(), limit: 3, confirmed_destructive: false, context: None };
        let setup = "drop table if exists kaleidb_t; create table kaleidb_t (id serial primary key, n numeric, tags text[], j jsonb, b bytea, ts timestamptz default now()); \
                     insert into kaleidb_t (n, tags, j, b) select i, array['a','b'], '{\"x\":1}', '\\x0102' from generate_series(1, 10) i;";
        d.execute(setup, &opts).await.unwrap();
        let path = vec!["public".to_string(), "kaleidb_t".to_string()];
        let info = d.describe(&path).await.unwrap();
        assert_eq!(info.primary_key, vec!["id"]);
        let rows = d.fetch_rows(&path, &BrowseRequest { offset: 0, limit: 5, sort: vec![], filters: vec![] }).await.unwrap();
        assert_eq!(rows.total_rows, Some(10));
        assert_eq!(rows.result.rows[0][2], json!(["a", "b"]));
        let r = d.execute("select * from kaleidb_t; select 1", &opts).await.unwrap();
        assert!(r[0].truncated && r[0].rows.len() == 3 && r.len() == 2);
        d.execute("drop table kaleidb_t", &opts).await.unwrap();
    }
}
