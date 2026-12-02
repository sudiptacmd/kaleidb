//! Tool definitions, argument parsing and handlers.
use crate::format::*;
use kaleidb_core::driver::Driver;
use kaleidb_core::error::Error;
use kaleidb_core::model::*;
use kaleidb_core::{Manager, Source, Store};
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use tokio::sync::OnceCell;

pub struct Opts {
    pub home: Option<PathBuf>,
    pub connection: Option<String>,
    pub read_only: bool,
}

pub struct Ctx {
    pub opts: Opts,
    mgr: OnceCell<Arc<Manager>>,
    pub client: std::sync::Mutex<Option<String>>,
}

static QUERY_SEQ: AtomicU64 = AtomicU64::new(1);

// ---------- pure helpers (unit tested) ----------

#[derive(Debug, Deserialize, PartialEq, Clone)]
#[serde(untagged)]
pub enum PathArg {
    List(Vec<String>),
    Text(String),
}

impl PathArg {
    /// Arrays are used as is. A string is split on '.' (or on the first '/' for Redis: "0/my:key").
    pub fn into_path(self, kind: DbKind) -> Vec<String> {
        match self {
            PathArg::List(v) => v,
            PathArg::Text(s) if s.trim().is_empty() => vec![],
            PathArg::Text(s) => {
                if kind == DbKind::Redis {
                    match s.split_once('/') {
                        Some((a, b)) => vec![a.to_string(), b.to_string()],
                        None => vec![s],
                    }
                } else {
                    s.split('.').map(|p| p.trim().to_string()).collect()
                }
            }
        }
    }
}

pub fn clamp_limit(v: Option<u64>, default: u64, max: u64) -> u64 {
    v.unwrap_or(default).clamp(1, max)
}

pub fn visible_connections(all: Vec<ConnectionConfig>, only: Option<&str>) -> Vec<ConnectionConfig> {
    all.into_iter()
        .filter(|c| c.ai_access != AiAccess::Off)
        .filter(|c| only.map(|o| c.id == o || c.name.eq_ignore_ascii_case(o)).unwrap_or(true))
        .collect()
}

pub fn pick_connection<'a>(list: &'a [ConnectionConfig], q: &str) -> Result<&'a ConnectionConfig, String> {
    let q = q.trim();
    if let Some(c) = list.iter().find(|c| c.id == q) {
        return Ok(c);
    }
    let ci: Vec<&ConnectionConfig> = list.iter().filter(|c| c.name.eq_ignore_ascii_case(q)).collect();
    match ci.len() {
        1 => Ok(ci[0]),
        0 => Err(format!(
            "No connection named or with id '{q}' is available to AI agents. Available: {}. (Connections whose AI access is 'off' are hidden; the user can enable access in Kaleidb.)",
            if list.is_empty() { "none".to_string() } else { list.iter().map(|c| format!("'{}'", c.name)).collect::<Vec<_>>().join(", ") }
        )),
        _ => Err(format!("Connection name '{q}' is ambiguous; use the id. Matches: {}", ci.iter().map(|c| format!("{} ({})", c.name, c.id)).collect::<Vec<_>>().join(", "))),
    }
}

pub fn explain_prefix(kind: DbKind) -> Option<&'static str> {
    match kind {
        DbKind::Postgres | DbKind::Mysql | DbKind::Mariadb | DbKind::Duckdb | DbKind::Clickhouse => Some("EXPLAIN "),
        DbKind::Sqlite => Some("EXPLAIN QUERY PLAN "),
        _ => None,
    }
}

fn is_system_namespace(n: &str) -> bool {
    matches!(n, "information_schema" | "pg_catalog" | "pg_toast" | "mysql" | "sys" | "performance_schema" | "admin" | "local" | "config" | "INFORMATION_SCHEMA" | "system")
}

pub fn name_matches(haystack: &str, needle: &str) -> bool {
    haystack.to_lowercase().contains(&needle.to_lowercase())
}

// ---------- argument structs ----------

#[derive(Deserialize)]
struct PathArgs {
    connection: String,
    path: Option<PathArg>,
}
#[derive(Deserialize)]
struct SampleArgs {
    connection: String,
    path: PathArg,
    limit: Option<u64>,
    filters: Option<Vec<Filter>>,
    sort: Option<Vec<Sort>>,
}
#[derive(Deserialize)]
struct QueryArgs {
    connection: String,
    #[serde(alias = "sql", alias = "statement")]
    query: String,
    limit: Option<u64>,
    confirm_destructive: Option<bool>,
}
#[derive(Deserialize)]
struct ChangesArgs {
    connection: String,
    path: PathArg,
    changes: Vec<RowChange>,
    dry_run: Option<bool>,
}
#[derive(Deserialize)]
struct SearchArgs {
    connection: String,
    text: String,
}
#[derive(Deserialize)]
struct RedisArgs {
    connection: String,
    key: String,
    db: Option<String>,
}
#[derive(Deserialize)]
struct VectorArgs {
    connection: String,
    collection: String,
    vector: Option<Vec<f32>>,
    id: Option<Value>,
    top_k: Option<u64>,
    filter: Option<Record>,
}

fn parse<T: for<'de> Deserialize<'de>>(args: Value) -> Result<T, String> {
    serde_json::from_value(args).map_err(|e| format!("Invalid arguments: {e}"))
}

fn err_text(e: Error) -> String {
    match &e {
        Error::NeedsConfirmation(m) => format!("{m}\nThis looks destructive. If the user explicitly asked for it, call again with confirm_destructive=true."),
        Error::Cancelled(_) => "The request was denied or cancelled (the user may have rejected the approval in Kaleidb, or it timed out after 5 minutes).".into(),
        _ => e.to_string(),
    }
}

// ---------- tool definitions ----------

fn schema(props: Value, required: &[&str]) -> Value {
    json!({"type":"object","properties":props,"required":required})
}

const CONN: &str = "Connection id or name (case-insensitive). See list_connections.";
const PATH_DOC: &str = "Object path as an array of strings. Postgres/MSSQL: [schema, table]. MySQL/MariaDB/ClickHouse: [database, table]. SQLite/DuckDB: [table]. MongoDB: [database, collection]. Redis key: [db, key]. Qdrant/Chroma: [collection]. Omit or [] for the top level. A dotted string like \"public.users\" is also accepted.";

pub fn tool_defs() -> Value {
    let conn = json!({"type":"string","description":CONN});
    let path = json!({"type":["array","string"],"items":{"type":"string"},"description":PATH_DOC});
    json!([
      {"name":"list_connections","description":"List the database connections available to you (name, kind, environment, your access level, read-only flag). Start here. Connections the user has not enabled for AI are not shown.","inputSchema":schema(json!({}),&[])},
      {"name":"list_objects","description":"List one level of a connection's object tree (schemas/databases, then tables/collections/keys). Omit path for the top level.","inputSchema":schema(json!({"connection":conn,"path":path}),&["connection"])},
      {"name":"describe_table","description":"Describe one table, view, collection or vector collection: columns, types, primary key, foreign keys, indexes, row estimate and DDL where available.","inputSchema":schema(json!({"connection":conn,"path":path}),&["connection","path"])},
      {"name":"describe_schema","description":"Compact overview of all tables in a schema/database (or every non-system schema when path is omitted) with columns, primary keys and foreign keys (ER-style text). Best first call to understand a database.","inputSchema":schema(json!({"connection":conn,"path":path}),&["connection"])},
      {"name":"search_schema","description":"Find tables/collections and columns whose names contain the given text (case-insensitive) across the whole connection.","inputSchema":schema(json!({"connection":conn,"text":{"type":"string","description":"Substring to look for in table and column names."}}),&["connection","text"])},
      {"name":"sample_rows","description":"Fetch a few rows from a table/collection without writing SQL. Supports structured filters and sorting. Read-only.","inputSchema":schema(json!({
          "connection":conn,"path":path,
          "limit":{"type":"integer","minimum":1,"maximum":100,"description":"Rows to return (default 10, max 100)."},
          "filters":{"type":"array","description":"All filters are ANDed.","items":{"type":"object","properties":{
              "column":{"type":"string"},
              "op":{"type":"string","enum":["eq","neq","gt","gte","lt","lte","contains","starts_with","ends_with","is_null","not_null","in"]},
              "value":{"description":"Comparison value (array for 'in'; omit for is_null/not_null)."}},"required":["column","op"]}},
          "sort":{"type":"array","items":{"type":"object","properties":{"column":{"type":"string"},"dir":{"type":"string","enum":["asc","desc"]}},"required":["column","dir"]}}
        }),&["connection","path"])},
      {"name":"run_query","description":"Run a READ-ONLY query: SQL SELECT/SHOW/etc., a MongoDB JSON command, or a Redis read command. Statements that write or are destructive are rejected here; use execute_write for those. Output is a markdown table capped at 200 rows / 30 KB.","inputSchema":schema(json!({"connection":conn,"query":{"type":"string","description":"The query text (SQL, MongoDB JSON command, ...)."},"limit":{"type":"integer","minimum":1,"maximum":1000,"description":"Max rows fetched from the database (default 200, max 1000)."}}),&["connection","query"])},
      {"name":"execute_write","description":"Run a query that MODIFIES data or schema (INSERT/UPDATE/DELETE/DDL, Redis writes, ...). Depending on the connection's AI access level the user may have to approve it in the Kaleidb desktop app; the call then blocks (up to 5 minutes) until they approve or deny in the app, so do not retry while it waits. It fails if denied or timed out. Not allowed on read-only connections. Prefer small, targeted statements with a WHERE clause.","inputSchema":schema(json!({"connection":conn,"query":{"type":"string","description":"The query text (SQL, MongoDB JSON command, ...)."},"confirm_destructive":{"type":"boolean","description":"Only set true if the user explicitly asked for a destructive operation (DROP, TRUNCATE, DELETE/UPDATE without WHERE)."}}),&["connection","query"])},
      {"name":"apply_row_changes","description":"Insert, update or delete rows of one table by primary key, as one transaction. Same approval rules as execute_write. Use dry_run=true to preview the generated statements without running them.","inputSchema":schema(json!({"connection":conn,"path":path,
          "changes":{"type":"array","items":{"oneOf":[
            {"type":"object","properties":{"type":{"const":"update"},"key":{"type":"object","description":"Primary key column -> value identifying the row."},"set":{"type":"object","description":"Column -> new value."}},"required":["type","key","set"]},
            {"type":"object","properties":{"type":{"const":"insert"},"values":{"type":"object","description":"Column -> value."}},"required":["type","values"]},
            {"type":"object","properties":{"type":{"const":"delete"},"key":{"type":"object","description":"Primary key column -> value."}},"required":["type","key"]}]}},
          "dry_run":{"type":"boolean","description":"Preview only; nothing is written."}}),&["connection","path","changes"])},
      {"name":"explain_query","description":"Show the execution plan of a SQL query (EXPLAIN; the query is not executed). SQL engines only.","inputSchema":schema(json!({"connection":conn,"query":{"type":"string","description":"The query text (SQL, MongoDB JSON command, ...)."}}),&["connection","query"])},
      {"name":"redis_inspect_key","description":"Inspect a Redis key: type, TTL, size, length and value.","inputSchema":schema(json!({"connection":conn,"key":{"type":"string"},"db":{"type":"string","description":"Logical database number, default \"0\"."}}),&["connection","key"])},
      {"name":"vector_search","description":"Nearest-neighbour search in a Qdrant/Chroma collection, by an explicit vector or by the id of an existing point.","inputSchema":schema(json!({"connection":conn,"collection":{"type":"string"},
          "vector":{"type":"array","items":{"type":"number"},"description":"Query embedding. Provide this or id."},
          "id":{"description":"Id of an existing point to use as the query. Provide this or vector."},
          "top_k":{"type":"integer","minimum":1,"maximum":100,"description":"Default 10."},
          "filter":{"type":"object","description":"Optional payload filter (column -> value)."}}),&["connection","collection"])}
    ])
}

// ---------- context ----------

impl Ctx {
    pub fn new(opts: Opts) -> Self {
        Ctx { opts, mgr: OnceCell::new(), client: std::sync::Mutex::new(None) }
    }

    pub fn set_client(&self, name: Option<String>) {
        *self.client.lock().unwrap() = name;
    }

    fn source(&self) -> Source {
        Source::Mcp { client: self.client.lock().unwrap().clone() }
    }

    /// Opens the store and manager on first use so process startup is instant.
    pub async fn mgr(&self) -> Result<&Arc<Manager>, String> {
        self.mgr
            .get_or_try_init(|| async {
                let dir = self.opts.home.clone().unwrap_or_else(Store::default_dir);
                let store = Store::open(dir.clone()).await.map_err(|e| format!("Could not open the Kaleidb store at {}: {e}", dir.display()))?;
                Manager::open(store).await.map_err(|e| format!("Could not start the connection manager: {e}"))
            })
            .await
    }

    pub async fn visible(&self) -> Result<Vec<ConnectionConfig>, String> {
        let mgr = self.mgr().await?;
        let all = mgr.store.list_connections().await.map_err(err_text)?;
        Ok(visible_connections(all, self.opts.connection.as_deref()))
    }

    async fn resolve(&self, q: &str) -> Result<ConnectionConfig, String> {
        let list = self.visible().await?;
        pick_connection(&list, q).cloned()
    }

    fn require_writable(&self, c: &ConnectionConfig) -> Result<(), String> {
        if self.opts.read_only {
            return Err("The Kaleidb MCP server was started with --read-only; writes are disabled.".into());
        }
        if c.read_only {
            return Err(format!("Connection '{}' is marked read-only in Kaleidb.", c.name));
        }
        if c.ai_access == AiAccess::Read {
            return Err(format!("Connection '{}' only allows AI agents to read. The user can raise its AI access to 'approve' or 'write' in Kaleidb.", c.name));
        }
        Ok(())
    }

    async fn driver(&self, c: &ConnectionConfig) -> Result<Arc<dyn Driver>, String> {
        self.mgr().await?.driver(&c.id).await.map_err(err_text)
    }

    pub async fn call(&self, name: &str, args: Value) -> Result<String, String> {
        match name {
            "list_connections" => self.list_connections().await,
            "list_objects" => {
                let a: PathArgs = parse(args)?;
                let c = self.resolve(&a.connection).await?;
                let path = a.path.map(|p| p.into_path(c.kind)).unwrap_or_default();
                let d = self.driver(&c).await?;
                let nodes = d.list_children(&path).await.map_err(err_text)?;
                Ok(format!("{} ({}) at [{}]\n\n{}", c.name, enum_str(&c.kind), path.join(", "), format_nodes(&nodes)))
            }
            "describe_table" => {
                let a: PathArgs = parse(args)?;
                let c = self.resolve(&a.connection).await?;
                let path = a.path.map(|p| p.into_path(c.kind)).unwrap_or_default();
                if path.is_empty() {
                    return Err("describe_table needs a path, e.g. [\"public\",\"users\"]. Use list_objects to find one.".into());
                }
                let d = self.driver(&c).await?;
                if c.kind.paradigm() == Paradigm::Vector {
                    let i = d.vector_info(&path).await.map_err(err_text)?;
                    return Ok(format!("### {} (vector collection)\n- dimension: {}\n- distance: {}\n- points: {}\n", i.name, i.dimension, i.distance, i.count));
                }
                let info = d.describe(&path).await.map_err(err_text)?;
                Ok(format_table_info(&info))
            }
            "describe_schema" => {
                let a: PathArgs = parse(args)?;
                let c = self.resolve(&a.connection).await?;
                let path = a.path.map(|p| p.into_path(c.kind)).unwrap_or_default();
                let d = self.driver(&c).await?;
                let tables = if path.is_empty() { all_tables(d.as_ref()).await? } else { d.describe_schema(&path).await.map_err(err_text)? };
                Ok(format_schema_overview(&tables, MAX_BYTES))
            }
            "search_schema" => {
                let a: SearchArgs = parse(args)?;
                if a.text.trim().is_empty() {
                    return Err("`text` must not be empty.".into());
                }
                let c = self.resolve(&a.connection).await?;
                let d = self.driver(&c).await?;
                let tables = all_tables(d.as_ref()).await?;
                Ok(search_tables(&tables, a.text.trim()))
            }
            "sample_rows" => {
                let a: SampleArgs = parse(args)?;
                let c = self.resolve(&a.connection).await?;
                let path = a.path.into_path(c.kind);
                let filters = a.filters.unwrap_or_default();
                if filters.iter().any(|f| f.op == FilterOp::Raw) {
                    return Err("The 'raw' filter operator is not available to AI agents.".into());
                }
                let req = BrowseRequest { offset: 0, limit: clamp_limit(a.limit, 10, 100), sort: a.sort.unwrap_or_default(), filters };
                let d = self.driver(&c).await?;
                let r = d.fetch_rows(&path, &req).await.map_err(err_text)?;
                let mut out = format_query_result(&r.result);
                if let Some(t) = r.total_rows {
                    out.push_str(&format!("Total rows matching: {t}\n"));
                }
                Ok(out)
            }
            "run_query" => {
                let a: QueryArgs = parse(args)?;
                let c = self.resolve(&a.connection).await?;
                let mgr = self.mgr().await?;
                let report = mgr.analyze(&c.id, &a.query).await.map_err(err_text)?;
                if report.writes || report.destructive {
                    return Err(format!("run_query is read-only, but this query looks like it modifies data ({}). Use execute_write for writes.", report.reasons.join("; ")));
                }
                self.exec(&c, &a.query, clamp_limit(a.limit, 200, 1000), false).await
            }
            "execute_write" => {
                let a: QueryArgs = parse(args)?;
                let c = self.resolve(&a.connection).await?;
                self.require_writable(&c)?;
                let mut out = self.exec(&c, &a.query, 200, a.confirm_destructive.unwrap_or(false)).await?;
                out.insert_str(0, "Write executed.\n");
                Ok(out)
            }
            "apply_row_changes" => {
                let a: ChangesArgs = parse(args)?;
                let c = self.resolve(&a.connection).await?;
                let dry = a.dry_run.unwrap_or(false);
                if !dry {
                    self.require_writable(&c)?;
                }
                if a.changes.is_empty() {
                    return Err("`changes` is empty.".into());
                }
                let path = a.path.into_path(c.kind);
                let r = self.mgr().await?.apply_changes(&c.id, &path, &a.changes, dry, self.source()).await.map_err(err_text)?;
                let mut out = if dry { "Dry run (nothing was written). Statements:\n".to_string() } else { format!("Applied {} change(s) in one transaction. Statements:\n", r.applied) };
                for s in &r.statements {
                    out.push_str(&format!("- `{}`\n", s.replace('\n', " ")));
                }
                Ok(out)
            }
            "explain_query" => {
                let a: QueryArgs = parse(args)?;
                let c = self.resolve(&a.connection).await?;
                let Some(prefix) = explain_prefix(c.kind) else {
                    return Err(format!("explain_query is only available for SQL engines (this is {}).", enum_str(&c.kind)));
                };
                let q = a.query.trim().trim_end_matches(';');
                if q.to_lowercase().starts_with("explain") {
                    return Err("Pass the query itself without an EXPLAIN prefix.".into());
                }
                let mgr = self.mgr().await?;
                let report = mgr.analyze(&c.id, q).await.map_err(err_text)?;
                if report.writes || report.destructive {
                    return Err("explain_query only accepts read queries.".into());
                }
                self.exec(&c, &format!("{prefix}{q}"), 500, false).await
            }
            "redis_inspect_key" => {
                let a: RedisArgs = parse(args)?;
                let c = self.resolve(&a.connection).await?;
                if c.kind != DbKind::Redis {
                    return Err(format!("redis_inspect_key needs a Redis connection (this is {}).", enum_str(&c.kind)));
                }
                let d = self.driver(&c).await?;
                let k = d.inspect_key(&[a.db.unwrap_or_else(|| "0".into()), a.key]).await.map_err(err_text)?;
                let mut val = serde_json::to_string_pretty(&k.value).unwrap_or_default();
                if val.chars().count() > MAX_BYTES {
                    val = format!("{}\n... (truncated)", val.chars().take(MAX_BYTES).collect::<String>());
                }
                Ok(format!(
                    "key: {}\ntype: {}\nttl: {}\nsize: {}\nlength: {}\nvalue:\n```json\n{}\n```\n",
                    k.key,
                    k.key_type,
                    k.ttl.map(|t| if t < 0 { "none".to_string() } else { format!("{t}s") }).unwrap_or("none".into()),
                    k.size_bytes.map(|s| format!("{s} bytes")).unwrap_or("?".into()),
                    k.length.map(|s| s.to_string()).unwrap_or("?".into()),
                    val
                ))
            }
            "vector_search" => {
                let a: VectorArgs = parse(args)?;
                let c = self.resolve(&a.connection).await?;
                if a.vector.is_none() && a.id.is_none() {
                    return Err("Provide either `vector` or `id`.".into());
                }
                let req = VectorSearchRequest { vector: a.vector, by_id: a.id, top_k: clamp_limit(a.top_k, 10, 100), filter: a.filter };
                let d = self.driver(&c).await?;
                let pts = d.vector_search(&[a.collection], &req).await.map_err(err_text)?;
                Ok(format_points(&pts))
            }
            other => Err(format!("Unknown tool '{other}'.")),
        }
    }

    async fn list_connections(&self) -> Result<String, String> {
        let list = self.visible().await?;
        Ok(connections_markdown(&list, self.opts.read_only))
    }

    async fn exec(&self, c: &ConnectionConfig, query: &str, limit: u64, confirmed: bool) -> Result<String, String> {
        let opts = ExecOptions {
            query_id: format!("mcp-{}-{}", std::process::id(), QUERY_SEQ.fetch_add(1, Ordering::Relaxed)),
            limit,
            confirmed_destructive: confirmed,
            context: Some("MCP".into()),
        };
        let rs = self.mgr().await?.execute(&c.id, query, opts, self.source()).await.map_err(err_text)?;
        Ok(format_results(&rs))
    }

    pub async fn schema_text(&self, conn: &str) -> Result<String, String> {
        let c = self.resolve(conn).await?;
        let d = self.driver(&c).await?;
        let tables = all_tables(d.as_ref()).await?;
        Ok(format!("# {} ({})\n\n{}", c.name, enum_str(&c.kind), format_schema_overview(&tables, MAX_BYTES)))
    }
}

pub fn connections_markdown(list: &[ConnectionConfig], force_read_only: bool) -> String {
    if list.is_empty() {
        return "No connections are available to AI agents. The user can enable AI access per connection in Kaleidb (Connection settings → AI access).".into();
    }
    let mut out = String::from("| name | id | kind | env | AI access | read-only |\n| --- | --- | --- | --- | --- | --- |\n");
    for c in list {
        out.push_str(&format!(
            "| {} | {} | {} | {} | {} | {} |\n",
            render_value(&Value::String(c.name.clone())),
            c.id,
            enum_str(&c.kind),
            enum_str(&c.env),
            enum_str(&c.ai_access),
            if c.read_only || force_read_only || c.ai_access == AiAccess::Read { "yes" } else { "no" }
        ));
    }
    out.push_str("\nAI access: read = reads only; approve = writes need the user's approval in Kaleidb; write = writes run directly.\n");
    out
}

/// Walks the tree to collect every table (skipping system schemas).
async fn all_tables(d: &dyn Driver) -> Result<Vec<TableInfo>, String> {
    let top = d.list_children(&[]).await.map_err(err_text)?;
    let is_leafish = |k: NodeKind| matches!(k, NodeKind::Table | NodeKind::View | NodeKind::MaterializedView | NodeKind::Collection);
    if top.iter().any(|n| is_leafish(n.kind)) {
        return d.describe_schema(&[]).await.map_err(err_text);
    }
    let mut out = vec![];
    for n in top.iter().filter(|n| !is_system_namespace(&n.name)).take(50) {
        match d.describe_schema(&n.path).await {
            Ok(mut t) => out.append(&mut t),
            Err(e) => eprintln!("kaleidb-mcp: describe_schema {:?} failed: {e}", n.path),
        }
    }
    Ok(out)
}

pub fn search_tables(tables: &[TableInfo], text: &str) -> String {
    let mut out = String::new();
    let mut hits = 0;
    for t in tables {
        let tname = t.path.last().cloned().unwrap_or_default();
        let t_match = name_matches(&tname, text);
        let cols: Vec<&ColumnInfo> = t.columns.iter().filter(|c| name_matches(&c.name, text)).collect();
        if t_match || !cols.is_empty() {
            hits += 1;
            if hits > 100 {
                continue;
            }
            out.push_str(&format!("- {}{}", dotted(&t.path), if t_match { " (table name matches)" } else { "" }));
            if !cols.is_empty() {
                out.push_str(&format!(": columns {}", cols.iter().map(|c| format!("{} {}", c.name, c.data_type)).collect::<Vec<_>>().join(", ")));
            }
            out.push('\n');
        }
    }
    if hits == 0 {
        return format!("No tables or columns match '{text}'.");
    }
    if hits > 100 {
        out.push_str(&format!("\n(showing 100 of {hits} matching tables)\n"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(id: &str, name: &str, ai: AiAccess) -> ConnectionConfig {
        serde_json::from_value(json!({"id":id,"name":name,"kind":"sqlite","env":"local","readOnly":false,"aiAccess":ai})).unwrap()
    }

    #[test]
    fn path_parsing() {
        assert_eq!(PathArg::Text("public.users".into()).into_path(DbKind::Postgres), vec!["public", "users"]);
        assert_eq!(PathArg::Text("0/a:b".into()).into_path(DbKind::Redis), vec!["0", "a:b"]);
        assert_eq!(PathArg::List(vec!["t".into()]).into_path(DbKind::Sqlite), vec!["t"]);
        assert!(PathArg::Text("".into()).into_path(DbKind::Sqlite).is_empty());
        let p: PathArg = serde_json::from_value(json!(["a", "b"])).unwrap();
        assert_eq!(p, PathArg::List(vec!["a".into(), "b".into()]));
        let p: PathArg = serde_json::from_value(json!("a.b")).unwrap();
        assert_eq!(p, PathArg::Text("a.b".into()));
    }

    #[test]
    fn limits() {
        assert_eq!(clamp_limit(None, 10, 100), 10);
        assert_eq!(clamp_limit(Some(5000), 10, 100), 100);
        assert_eq!(clamp_limit(Some(0), 10, 100), 1);
    }

    #[test]
    fn visibility_and_picking() {
        let all = vec![cfg("a1", "Prod DB", AiAccess::Read), cfg("b2", "Secret", AiAccess::Off), cfg("c3", "Dev", AiAccess::Write)];
        let vis = visible_connections(all.clone(), None);
        assert_eq!(vis.len(), 2);
        assert!(pick_connection(&vis, "secret").is_err());
        assert_eq!(pick_connection(&vis, "prod db").unwrap().id, "a1");
        assert_eq!(pick_connection(&vis, "c3").unwrap().name, "Dev");
        let only = visible_connections(all, Some("dev"));
        assert_eq!(only.len(), 1);
        let msg = pick_connection(&vis, "nope").unwrap_err();
        assert!(msg.contains("'Prod DB'"));
    }

    #[test]
    fn argument_validation() {
        let r: Result<SampleArgs, _> = parse(json!({"connection":"x"}));
        assert!(r.is_err());
        let a: SampleArgs = parse(json!({"connection":"x","path":["t"],"filters":[{"column":"id","op":"gt","value":3}],"sort":[{"column":"id","dir":"desc"}]})).unwrap();
        assert_eq!(a.filters.unwrap()[0].op, FilterOp::Gt);
        let a: ChangesArgs = parse(json!({"connection":"x","path":"t","changes":[{"type":"update","key":{"id":1},"set":{"n":2}}]})).unwrap();
        assert_eq!(a.changes.len(), 1);
    }

    #[test]
    fn explain_and_defs() {
        assert_eq!(explain_prefix(DbKind::Sqlite), Some("EXPLAIN QUERY PLAN "));
        assert!(explain_prefix(DbKind::Redis).is_none());
        let defs = tool_defs();
        assert_eq!(defs.as_array().unwrap().len(), 12);
        for d in defs.as_array().unwrap() {
            assert!(d["inputSchema"]["type"] == "object");
            assert!(d["description"].as_str().unwrap().len() > 20);
        }
    }

    #[test]
    fn connections_table() {
        let s = connections_markdown(&[cfg("a1", "Prod|DB", AiAccess::Read)], false);
        assert!(s.contains("Prod\\|DB"));
        assert!(s.contains("| yes |"));
        assert!(connections_markdown(&[], false).contains("No connections"));
    }
}
