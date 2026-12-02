//! Qdrant driver over the REST API (default port 6333, `api-key` header from the password, https when
//! `ssl` is set). Paths: `[]` collections, `[collection]` a collection.
//!
//! `fetch_rows` shows `id`, the top-level payload fields (union, most frequent first) and a `vector` preview
//! such as `[0.12, -0.33, 0.51, … 384d]`. Qdrant pages with point-id cursors, so a numeric offset is reached
//! by scrolling past the earlier points without their payloads.
//!
//! `execute` takes request lines like `GET /collections` or `POST /collections/x/points/count {"exact": true}`
//! (the JSON body may follow on the same line or on the lines below); several requests can be stacked.
//! This module also hosts the HTTP-console and table helpers that the Chroma driver reuses.
use crate::driver::Driver;
use crate::drivers::mongo::human_count;
use crate::error::{Error, Result};
use crate::model::*;
use async_trait::async_trait;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::time::{Duration, Instant};

const SAMPLE_FOR_DESCRIBE: u64 = 100;
const MAX_FIELD_COLUMNS: usize = 200;
const MAX_SKIP: u64 = 100_000;
const MEMORY_SORT_CAP: usize = 10_000;

pub struct QdrantDriver {
    http: reqwest::Client,
    base: String,
    api_key: Option<String>,
}

fn qerr(e: impl std::fmt::Display) -> Error {
    Error::Query(e.to_string())
}

pub(crate) fn build_http(cfg: &ConnectionConfig) -> Result<reqwest::Client> {
    let mut b = reqwest::Client::builder()
        .timeout(Duration::from_secs(60))
        .connect_timeout(Duration::from_secs(8))
        .user_agent("Kaleidb");
    if cfg.options.get("insecure").map(|v| v == "true").unwrap_or(false) {
        b = b.danger_accept_invalid_certs(true);
    }
    b.build().map_err(|e| Error::Connection(e.to_string()))
}

pub(crate) fn base_url(cfg: &ConnectionConfig, default_port: u16) -> String {
    if let Some(u) = cfg.options.get("url").map(|u| u.trim().trim_end_matches('/')).filter(|u| !u.is_empty()) {
        return u.to_string();
    }
    let host = cfg.host.clone().filter(|h| !h.is_empty()).unwrap_or_else(|| "localhost".into());
    let scheme = if cfg.ssl { "https" } else { "http" };
    format!("{scheme}://{host}:{}", cfg.port.unwrap_or(default_port))
}

impl QdrantDriver {
    pub async fn connect(cfg: &ConnectionConfig, password: Option<String>) -> Result<Self> {
        let d = Self {
            http: build_http(cfg)?,
            base: base_url(cfg, 6333),
            api_key: password.filter(|p| !p.is_empty()),
        };
        d.request("GET", "/collections", None).await.map_err(|e| match e {
            Error::Query(m) => Error::Connection(m),
            other => other,
        })?;
        Ok(d)
    }

    async fn request(&self, method: &str, path: &str, body: Option<&Value>) -> Result<Value> {
        let m = reqwest::Method::from_bytes(method.to_uppercase().as_bytes()).map_err(|_| qerr(format!("Unknown HTTP method {method}")))?;
        let mut rb = self.http.request(m, format!("{}{}", self.base, path));
        if let Some(k) = &self.api_key {
            rb = rb.header("api-key", k);
        }
        if let Some(b) = body {
            rb = rb.json(b);
        }
        let resp = rb.send().await?;
        let status = resp.status();
        let text = resp.text().await?;
        let parsed: Value = if text.trim().is_empty() { Value::Null } else { serde_json::from_str(&text).unwrap_or(Value::String(text.clone())) };
        if !status.is_success() {
            let msg = parsed
                .pointer("/status/error")
                .and_then(|v| v.as_str())
                .map(str::to_string)
                .unwrap_or_else(|| if text.is_empty() { status.to_string() } else { text.chars().take(500).collect() });
            return Err(if status.as_u16() == 404 {
                Error::NotFound(msg)
            } else if matches!(status.as_u16(), 401 | 403) {
                Error::Connection(format!("Qdrant rejected the credentials: {msg}"))
            } else {
                Error::Query(format!("{} ({})", msg, status.as_u16()))
            });
        }
        Ok(parsed)
    }

    fn coll(path: &[String]) -> Result<String> {
        match path {
            [c] => Ok(urlenc(c)),
            _ => Err(Error::NotFound("Expected a [collection] path".into())),
        }
    }

    async fn info(&self, path: &[String]) -> Result<CollInfo> {
        let c = Self::coll(path)?;
        let v = self.request("GET", &format!("/collections/{c}"), None).await?;
        Ok(parse_info(&path[0], &v))
    }

    /// Pages through the whole collection (payloads and vectors) up to `cap` points; the flag says it stopped early.
    async fn scroll_all(&self, coll: &str, base: &Map<String, Value>, cap: usize) -> Result<(Vec<Value>, bool)> {
        let mut out: Vec<Value> = Vec::new();
        let mut cursor: Option<Value> = None;
        loop {
            let mut b = base.clone();
            b.insert("limit".into(), json!(1000));
            b.insert("with_vector".into(), json!(true));
            if let Some(c) = &cursor {
                b.insert("offset".into(), c.clone());
            }
            let (pts, next) = self.scroll(coll, b).await?;
            out.extend(pts);
            match next {
                Some(n) if out.len() < cap => cursor = Some(n),
                Some(_) => return Ok((out, true)),
                None => return Ok((out, false)),
            }
        }
    }

    async fn scroll(&self, coll: &str, mut body: Map<String, Value>) -> Result<(Vec<Value>, Option<Value>)> {
        body.entry("with_payload").or_insert(json!(true));
        let v = self.request("POST", &format!("/collections/{coll}/points/scroll"), Some(&Value::Object(body))).await?;
        let pts = v.pointer("/result/points").and_then(|p| p.as_array()).cloned().unwrap_or_default();
        let next = v.pointer("/result/next_page_offset").filter(|n| !n.is_null()).cloned();
        Ok((pts, next))
    }
}

pub(crate) fn urlenc(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect::<String>().replace('+', "%20")
}

#[derive(Debug, Clone)]
struct CollInfo {
    name: String,
    dimension: u64,
    distance: String,
    count: u64,
    vector_names: Vec<String>,
}

fn parse_info(name: &str, v: &Value) -> CollInfo {
    let r = &v["result"];
    let vectors = r.pointer("/config/params/vectors").cloned().unwrap_or(Value::Null);
    let (dimension, distance, names) = if vectors.get("size").is_some() {
        (
            vectors["size"].as_u64().unwrap_or(0),
            vectors["distance"].as_str().unwrap_or("").to_string(),
            vec![],
        )
    } else if let Some(m) = vectors.as_object() {
        let first = m.values().next();
        (
            first.and_then(|f| f["size"].as_u64()).unwrap_or(0),
            first.and_then(|f| f["distance"].as_str()).unwrap_or("").to_string(),
            m.keys().cloned().collect(),
        )
    } else {
        (0, String::new(), vec![])
    };
    let count = r["points_count"].as_u64().or_else(|| r["vectors_count"].as_u64()).unwrap_or(0);
    CollInfo { name: name.to_string(), dimension, distance, count, vector_names: names }
}

// ---------------------------------------------------------------------------------------------
// Helpers shared with the Chroma driver
// ---------------------------------------------------------------------------------------------

pub(crate) fn vector_preview(v: &[f32]) -> String {
    let fmt = |x: &f32| {
        let s = format!("{:.2}", x);
        if s == "-0.00" { "0.00".to_string() } else { s }
    };
    if v.len() <= 4 {
        format!("[{}]", v.iter().map(fmt).collect::<Vec<_>>().join(", "))
    } else {
        format!("[{}, … {}d]", v[..3].iter().map(fmt).collect::<Vec<_>>().join(", "), v.len())
    }
}

pub(crate) fn json_vector(v: &Value) -> Option<Vec<f32>> {
    match v {
        Value::Array(a) => a.iter().map(|x| x.as_f64().map(|f| f as f32)).collect(),
        // Named vectors: show the first one.
        Value::Object(m) => m.values().find_map(json_vector),
        _ => None,
    }
}

fn vector_preview_json(v: &Value) -> Option<String> {
    match v {
        Value::Object(m) if m.len() > 1 => Some(
            m.iter()
                .filter_map(|(k, x)| json_vector(x).map(|f| format!("{k}: {}", vector_preview(&f))))
                .collect::<Vec<_>>()
                .join("; "),
        ),
        other => json_vector(other).map(|f| vector_preview(&f)),
    }
}

/// One displayed record: id, optional document text, flat fields, optional vector preview.
pub(crate) struct RecordRow {
    pub id: Value,
    pub document: Option<Value>,
    pub fields: Map<String, Value>,
    pub vector: Option<String>,
}

pub(crate) fn json_type_name(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "bool",
        Value::Number(n) if n.is_f64() => "float",
        Value::Number(_) => "int",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

pub(crate) fn records_to_result(rows: &[RecordRow], with_document: bool, started: Instant) -> QueryResult {
    let mut freq: HashMap<&str, (usize, usize)> = HashMap::new();
    let mut types: HashMap<&str, Vec<&'static str>> = HashMap::new();
    let mut order = 0;
    for r in rows {
        for (k, v) in &r.fields {
            let e = freq.entry(k.as_str()).or_insert_with(|| {
                order += 1;
                (0, order)
            });
            e.0 += 1;
            let t = types.entry(k.as_str()).or_default();
            let n = json_type_name(v);
            if n != "null" && !t.contains(&n) {
                t.push(n);
            }
        }
    }
    let mut names: Vec<&str> = freq.keys().copied().collect();
    names.sort_by(|a, b| freq[b].0.cmp(&freq[a].0).then(freq[a].1.cmp(&freq[b].1)));
    names.truncate(MAX_FIELD_COLUMNS);
    let has_vec = rows.iter().any(|r| r.vector.is_some());
    let id_type = rows.first().map(|r| json_type_name(&r.id)).unwrap_or("string");
    let mut columns = vec![ResultColumn { name: "id".into(), data_type: id_type.into() }];
    if with_document {
        columns.push(ResultColumn { name: "document".into(), data_type: "string".into() });
    }
    for n in &names {
        let t = types.get(n).map(|t| t.join("|")).filter(|t| !t.is_empty()).unwrap_or_else(|| "null".into());
        columns.push(ResultColumn { name: (*n).into(), data_type: t });
    }
    if has_vec {
        columns.push(ResultColumn { name: "vector".into(), data_type: "vector".into() });
    }
    let out_rows = rows
        .iter()
        .map(|r| {
            let mut row = vec![r.id.clone()];
            if with_document {
                row.push(r.document.clone().unwrap_or(Value::Null));
            }
            for n in &names {
                row.push(r.fields.get(*n).cloned().unwrap_or(Value::Null));
            }
            if has_vec {
                row.push(r.vector.clone().map(Value::String).unwrap_or(Value::Null));
            }
            row
        })
        .collect();
    QueryResult { columns, rows: out_rows, duration_ms: started.elapsed().as_millis() as u64, ..Default::default() }
}

pub(crate) fn infer_field_columns(rows: &[RecordRow], with_document: bool, vector_dim: u64) -> Vec<ColumnInfo> {
    let total = rows.len();
    let mut cols = vec![col("id", if rows.first().map(|r| r.id.is_number()).unwrap_or(false) { "int" } else { "string" }, false, true)];
    if with_document {
        cols.push(col("document", "string", true, false));
    }
    let mut stats: Vec<(String, usize, Vec<&'static str>)> = Vec::new();
    for r in rows {
        for (k, v) in &r.fields {
            let t = json_type_name(v);
            match stats.iter_mut().find(|s| s.0 == *k) {
                Some(s) => {
                    s.1 += 1;
                    if !s.2.contains(&t) {
                        s.2.push(t);
                    }
                }
                None => stats.push((k.clone(), 1, vec![t])),
            }
        }
    }
    stats.sort_by(|a, b| b.1.cmp(&a.1));
    for (k, n, t) in stats {
        cols.push(col(&k, &t.join("|"), n < total || t.contains(&"null"), false));
    }
    if vector_dim > 0 {
        cols.push(col("vector", &format!("vector({vector_dim})"), false, false));
    }
    cols
}

fn col(name: &str, ty: &str, nullable: bool, pk: bool) -> ColumnInfo {
    ColumnInfo { name: name.into(), data_type: ty.into(), nullable, is_primary_key: pk, default_value: None, foreign_key: None, comment: None }
}

/// A console script: `METHOD /path [json]` blocks.
#[derive(Debug, PartialEq)]
pub(crate) struct HttpRequestSpec {
    pub method: String,
    pub path: String,
    pub body: Option<Value>,
    pub label: String,
}

fn starts_request(line: &str) -> Option<(String, String, String)> {
    let mut it = line.trim().splitn(3, char::is_whitespace);
    let m = it.next()?.to_uppercase();
    if !["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD"].contains(&m.as_str()) {
        return None;
    }
    let p = it.next()?.trim();
    if !p.starts_with('/') {
        return None;
    }
    Some((m, p.to_string(), it.next().unwrap_or("").to_string()))
}

pub(crate) fn parse_http_script(text: &str) -> Result<Vec<HttpRequestSpec>> {
    let mut out: Vec<(String, String, String, String)> = Vec::new(); // method, path, body text, label
    for line in text.lines() {
        if let Some((m, p, rest)) = starts_request(line) {
            out.push((m, p, rest, line.trim().to_string()));
        } else if let Some(last) = out.last_mut() {
            last.2.push('\n');
            last.2.push_str(line);
        } else if !line.trim().is_empty() && !line.trim().starts_with('#') {
            return Err(qerr("Start with a request line such as `GET /collections`"));
        }
    }
    if out.is_empty() {
        return Err(qerr("Start with a request line such as `GET /collections`"));
    }
    out.into_iter()
        .map(|(method, path, body, label)| {
            let body = body.trim();
            let body = if body.is_empty() {
                None
            } else {
                Some(serde_json::from_str::<Value>(body).map_err(|e| qerr(format!("Invalid JSON body for {method} {path}: {e}")))?)
            };
            Ok(HttpRequestSpec { method, path, body, label })
        })
        .collect()
}

fn scalar_table(v: &Value) -> QueryResult {
    QueryResult {
        columns: vec![ResultColumn { name: "result".into(), data_type: json_type_name(v).into() }],
        rows: vec![vec![v.clone()]],
        ..Default::default()
    }
}

fn objects_table(items: &[Value]) -> QueryResult {
    let mut names: Vec<String> = Vec::new();
    for it in items {
        if let Some(m) = it.as_object() {
            for k in m.keys() {
                if !names.contains(k) {
                    names.push(k.clone());
                }
            }
        }
    }
    let columns = names
        .iter()
        .map(|n| {
            let mut t: Vec<&'static str> = Vec::new();
            for it in items {
                let ty = json_type_name(it.get(n).unwrap_or(&Value::Null));
                if ty != "null" && !t.contains(&ty) {
                    t.push(ty);
                }
            }
            ResultColumn { name: n.clone(), data_type: if t.is_empty() { "null".into() } else { t.join("|") } }
        })
        .collect();
    let rows = items.iter().map(|it| names.iter().map(|n| it.get(n).cloned().unwrap_or(Value::Null)).collect()).collect();
    QueryResult { columns, rows, ..Default::default() }
}

/// Shapes a REST reply into a grid: `result` is unwrapped, arrays of objects become rows, an object whose
/// only interesting member is such an array (`points`, `collections`) is unwrapped further.
pub(crate) fn json_to_result(reply: &Value) -> QueryResult {
    let v = reply.get("result").filter(|r| !r.is_null()).unwrap_or(reply);
    match v {
        Value::Array(a) if a.iter().all(|x| x.is_object()) && !a.is_empty() => objects_table(a),
        Value::Array(a) => QueryResult {
            columns: vec![ResultColumn { name: "index".into(), data_type: "int".into() }, ResultColumn { name: "value".into(), data_type: "mixed".into() }],
            rows: a.iter().enumerate().map(|(i, x)| vec![json!(i), x.clone()]).collect(),
            ..Default::default()
        },
        Value::Object(m) => {
            let arrays: Vec<(&String, &Vec<Value>)> =
                m.iter().filter_map(|(k, x)| x.as_array().filter(|a| !a.is_empty() && a.iter().all(|e| e.is_object())).map(|a| (k, a))).collect();
            if arrays.len() == 1 {
                let mut r = objects_table(arrays[0].1);
                if !r.rows.is_empty() {
                    let extras: Vec<String> = m.iter().filter(|(k, x)| *k != arrays[0].0 && !x.is_null()).map(|(k, x)| format!("{k}: {x}")).collect();
                    if !extras.is_empty() {
                        r.notices.push(extras.join(", "));
                    }
                    return r;
                }
            }
            objects_table(std::slice::from_ref(v))
        }
        other => scalar_table(other),
    }
}

// ---------------------------------------------------------------------------------------------
// Filters
// ---------------------------------------------------------------------------------------------

fn text_of(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        o => o.to_string(),
    }
}

/// Typed alternatives for a UI string: "5" may mean the keyword "5" or the integer 5.
fn typed_variants(v: &Value) -> Vec<Value> {
    let mut out = vec![v.clone()];
    if let Value::String(s) = v {
        let t = s.trim();
        if let Ok(i) = t.parse::<i64>() {
            out.push(json!(i));
        } else if let Ok(f) = t.parse::<f64>() {
            if f.is_finite() {
                out.push(json!(f));
            }
        }
        match t {
            "true" => out.push(json!(true)),
            "false" => out.push(json!(false)),
            _ => {}
        }
    }
    out
}

fn range_operand(v: &Value) -> Value {
    typed_variants(v).pop().unwrap_or(Value::Null)
}

/// Maps grid filters to a Qdrant filter (`must` / `must_not`). `Raw` is a JSON filter object that is merged in.
pub(crate) fn build_filter(filters: &[Filter]) -> Result<Option<Value>> {
    let mut must: Vec<Value> = Vec::new();
    let mut must_not: Vec<Value> = Vec::new();
    let mut should_wrap: Vec<Value> = Vec::new();
    for f in filters {
        let key = f.column.as_str();
        let val = f.value.clone().unwrap_or(Value::Null);
        let eq_cond = |v: &Value| -> Value {
            let variants = typed_variants(v);
            if variants.len() == 1 {
                json!({"key": key, "match": {"value": variants[0]}})
            } else {
                json!({"should": variants.iter().map(|x| json!({"key": key, "match": {"value": x}})).collect::<Vec<_>>()})
            }
        };
        match f.op {
            FilterOp::Eq => must.push(eq_cond(&val)),
            FilterOp::Neq => must_not.push(eq_cond(&val)),
            FilterOp::Gt => must.push(json!({"key": key, "range": {"gt": range_operand(&val)}})),
            FilterOp::Gte => must.push(json!({"key": key, "range": {"gte": range_operand(&val)}})),
            FilterOp::Lt => must.push(json!({"key": key, "range": {"lt": range_operand(&val)}})),
            FilterOp::Lte => must.push(json!({"key": key, "range": {"lte": range_operand(&val)}})),
            FilterOp::Contains | FilterOp::StartsWith | FilterOp::EndsWith => {
                must.push(json!({"key": key, "match": {"text": text_of(&val)}}))
            }
            FilterOp::IsNull => must.push(json!({"is_null": {"key": key}})),
            FilterOp::NotNull => must_not.push(json!({"is_null": {"key": key}})),
            FilterOp::In => {
                let items: Vec<Value> = match &val {
                    Value::Array(a) => a.clone(),
                    Value::String(s) => s.split(',').map(|p| Value::String(p.trim().to_string())).collect(),
                    o => vec![o.clone()],
                };
                let any: Vec<Value> = items.iter().flat_map(typed_variants).collect();
                // `any` must be homogeneous: split into strings and integers.
                let strs: Vec<&Value> = any.iter().filter(|x| x.is_string()).collect();
                let ints: Vec<&Value> = any.iter().filter(|x| x.is_i64() || x.is_u64()).collect();
                let mut alts = Vec::new();
                if !strs.is_empty() {
                    alts.push(json!({"key": key, "match": {"any": strs}}));
                }
                if !ints.is_empty() {
                    alts.push(json!({"key": key, "match": {"any": ints}}));
                }
                match alts.len() {
                    0 => {}
                    1 => must.push(alts.remove(0)),
                    _ => must.push(json!({"should": alts})),
                }
            }
            FilterOp::Raw => {
                let text = text_of(&val);
                if text.trim().is_empty() {
                    continue;
                }
                let raw: Value = serde_json::from_str(&text).map_err(|e| qerr(format!("Invalid filter JSON: {e}")))?;
                if !raw.is_object() {
                    return Err(qerr("A raw filter must be a JSON object"));
                }
                should_wrap.push(raw);
            }
        }
    }
    if must.is_empty() && must_not.is_empty() && should_wrap.is_empty() {
        return Ok(None);
    }
    let mut obj = Map::new();
    if !must.is_empty() || !should_wrap.is_empty() {
        let mut m = must;
        m.extend(should_wrap);
        obj.insert("must".into(), Value::Array(m));
    }
    if !must_not.is_empty() {
        obj.insert("must_not".into(), Value::Array(must_not));
    }
    Ok(Some(Value::Object(obj)))
}

/// `VectorSearchRequest.filter` (field -> value) as exact-match conditions.
fn record_filter(r: &Record) -> Option<Value> {
    if r.is_empty() {
        return None;
    }
    let must: Vec<Value> = r
        .iter()
        .map(|(k, v)| match v {
            Value::Array(a) => json!({"key": k, "match": {"any": a}}),
            other => json!({"key": k, "match": {"value": other}}),
        })
        .collect();
    Some(json!({"must": must}))
}

/// Missing / null values sort last in ascending order; numbers numerically, everything else by text.
fn cmp_values(a: Option<&Value>, b: Option<&Value>) -> std::cmp::Ordering {
    use std::cmp::Ordering::*;
    let a = a.filter(|v| !v.is_null());
    let b = b.filter(|v| !v.is_null());
    match (a, b) {
        (None, None) => Equal,
        (None, Some(_)) => Greater,
        (Some(_), None) => Less,
        (Some(x), Some(y)) => match (x.as_f64(), y.as_f64()) {
            (Some(p), Some(q)) => p.partial_cmp(&q).unwrap_or(Equal),
            _ => text_of(x).cmp(&text_of(y)),
        },
    }
}

fn point_to_vp(p: &Value) -> VectorPoint {
    VectorPoint {
        id: p["id"].clone(),
        vector: p.get("vector").and_then(json_vector),
        payload: p.get("payload").and_then(|x| x.as_object()).map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect()).unwrap_or_default(),
        score: p.get("score").and_then(|s| s.as_f64()).map(|s| s as f32),
    }
}

fn point_to_row(p: &Value) -> RecordRow {
    RecordRow {
        id: p["id"].clone(),
        document: None,
        fields: p.get("payload").and_then(|x| x.as_object()).cloned().unwrap_or_default(),
        vector: p.get("vector").and_then(vector_preview_json),
    }
}

#[async_trait]
impl Driver for QdrantDriver {
    fn kind(&self) -> DbKind {
        DbKind::Qdrant
    }

    async fn ping(&self) -> Result<TestResult> {
        let t = Instant::now();
        let root = self.request("GET", "/", None).await.map_err(|e| Error::Connection(e.to_string()))?;
        self.request("GET", "/collections", None).await.map_err(|e| Error::Connection(e.to_string()))?;
        Ok(TestResult {
            ok: true,
            latency_ms: Some(t.elapsed().as_millis() as u64),
            server_version: root.get("version").and_then(|v| v.as_str()).map(str::to_string),
            error: None,
        })
    }

    async fn list_children(&self, path: &[String]) -> Result<Vec<SchemaNode>> {
        if !path.is_empty() {
            return Ok(vec![]);
        }
        let v = self.request("GET", "/collections", None).await?;
        let mut names: Vec<String> = v
            .pointer("/result/collections")
            .and_then(|c| c.as_array())
            .map(|a| a.iter().filter_map(|c| c["name"].as_str().map(str::to_string)).collect())
            .unwrap_or_default();
        names.sort();
        let infos = futures::future::join_all(names.iter().map(|n| async move { self.info(&[n.clone()]).await.ok() })).await;
        Ok(names
            .into_iter()
            .zip(infos)
            .map(|(n, i)| SchemaNode {
                path: vec![n.clone()],
                name: n,
                kind: NodeKind::Collection,
                has_children: false,
                detail: i.map(|i| format!("{}d · {}", i.dimension, human_count(i.count))),
                subtype: None,
            })
            .collect())
    }

    async fn describe(&self, path: &[String]) -> Result<TableInfo> {
        let info = self.info(path).await?;
        let c = Self::coll(path)?;
        let mut body = Map::new();
        body.insert("limit".into(), json!(SAMPLE_FOR_DESCRIBE));
        let (pts, _) = self.scroll(&c, body).await?;
        let rows: Vec<RecordRow> = pts.iter().map(point_to_row).collect();
        let pv = self.request("GET", &format!("/collections/{c}"), None).await.ok();
        let mut indexes = Vec::new();
        if let Some(schema) = pv.as_ref().and_then(|v| v.pointer("/result/payload_schema")).and_then(|s| s.as_object()) {
            for (field, def) in schema {
                indexes.push(IndexInfo {
                    name: format!("{field} ({})", def["data_type"].as_str().unwrap_or("index")),
                    columns: vec![field.clone()],
                    unique: false,
                    primary: false,
                });
            }
        }
        Ok(TableInfo {
            path: path.to_vec(),
            kind: NodeKind::Collection,
            columns: infer_field_columns(&rows, false, info.dimension),
            indexes,
            primary_key: vec!["id".into()],
            row_estimate: Some(info.count as i64),
            ddl: None,
        })
    }

    async fn describe_schema(&self, path: &[String]) -> Result<Vec<TableInfo>> {
        if !path.is_empty() {
            return Ok(vec![]);
        }
        let nodes = self.list_children(&[]).await?;
        let res = futures::future::join_all(nodes.iter().map(|n| self.describe(&n.path))).await;
        Ok(res.into_iter().filter_map(|r| r.ok()).collect())
    }

    async fn fetch_rows(&self, path: &[String], req: &BrowseRequest) -> Result<BrowseResult> {
        let started = Instant::now();
        let c = Self::coll(path)?;
        let filter = build_filter(&req.filters)?;
        let limit = req.limit.max(1);
        let mut base = Map::new();
        if let Some(f) = &filter {
            base.insert("filter".into(), f.clone());
        }
        let sort = req.sort.first();
        let mut notices: Vec<String> = Vec::new();
        let (points, more) = if let Some(s) = sort {
            // `order_by` has no cursor offset, so fetch offset+limit and slice. It needs a range payload index;
            // without one (or for the `id` column) sort in memory over the first MEMORY_SORT_CAP points.
            let want = (req.offset + limit).min(MAX_SKIP);
            let mut b = base.clone();
            b.insert("limit".into(), json!(want));
            b.insert("with_vector".into(), json!(true));
            b.insert("order_by".into(), json!({"key": s.column, "direction": if s.dir == SortDir::Asc { "asc" } else { "desc" }}));
            let server_sorted = if s.column == "id" || s.column == "vector" { None } else { self.scroll(&c, b).await.ok() };
            match server_sorted {
                Some((pts, next)) => (pts.into_iter().skip(req.offset as usize).collect(), next.is_some()),
                None => {
                    let (mut all, capped) = self.scroll_all(&c, &base, MEMORY_SORT_CAP).await?;
                    all.sort_by(|a, b| {
                        let (x, y) = if s.column == "id" { (Some(&a["id"]), Some(&b["id"])) } else { (a.pointer(&format!("/payload/{}", s.column.replace('~', "~0").replace('/', "~1"))), b.pointer(&format!("/payload/{}", s.column.replace('~', "~0").replace('/', "~1")))) };
                        let o = cmp_values(x, y);
                        if s.dir == SortDir::Desc { o.reverse() } else { o }
                    });
                    let more = capped || all.len() as u64 > req.offset + limit;
                    notices.push(if capped {
                        format!("No payload index on `{}`: sorted in memory over the first {MEMORY_SORT_CAP} points only.", s.column)
                    } else {
                        format!("No payload index on `{}`: sorted in memory.", s.column)
                    });
                    (all.into_iter().skip(req.offset as usize).take(limit as usize + 1).collect(), more)
                }
            }
        } else {
            // Walk the cursor past `offset` points without payloads, then read the page.
            let mut cursor: Option<Value> = None;
            let mut skipped = 0u64;
            while skipped < req.offset {
                let step = (req.offset - skipped).min(5000);
                let mut b = base.clone();
                b.insert("limit".into(), json!(step));
                b.insert("with_payload".into(), json!(false));
                b.insert("with_vector".into(), json!(false));
                if let Some(cur) = &cursor {
                    b.insert("offset".into(), cur.clone());
                }
                let (pts, next) = self.scroll(&c, b).await?;
                skipped += pts.len() as u64;
                match next {
                    Some(n) if !pts.is_empty() => cursor = Some(n),
                    _ => {
                        return Ok(BrowseResult { result: records_to_result(&[], false, started), total_rows: Some(skipped as i64) });
                    }
                }
            }
            let mut b = base.clone();
            b.insert("limit".into(), json!(limit));
            b.insert("with_vector".into(), json!(true));
            if let Some(cur) = cursor {
                b.insert("offset".into(), cur);
            }
            self.scroll(&c, b).await.map(|(p, n)| (p, n.is_some()))?
        };
        let page: Vec<Value> = points.into_iter().take(limit as usize).collect();
        let rows: Vec<RecordRow> = page.iter().map(point_to_row).collect();
        let mut result = records_to_result(&rows, false, started);
        result.truncated = more;
        let mut cbody = json!({"exact": true});
        if let Some(f) = filter {
            cbody["filter"] = f;
        }
        let total = self
            .request("POST", &format!("/collections/{c}/points/count"), Some(&cbody))
            .await
            .ok()
            .and_then(|v| v.pointer("/result/count").and_then(|n| n.as_i64()));
        result.notices.extend(notices);
        if req.sort.len() > 1 {
            result.notices.push("Qdrant can only order by one indexed payload field; extra sort columns were ignored.".into());
        }
        Ok(BrowseResult { result, total_rows: total })
    }

    async fn apply_changes(&self, path: &[String], changes: &[RowChange], dry_run: bool) -> Result<ApplyResult> {
        let c = Self::coll(path)?;
        let mut out = ApplyResult::default();
        let id_of = |k: &Record| k.get("id").cloned().ok_or_else(|| qerr("This row has no id"));
        for ch in changes {
            let (method, url, body) = match ch {
                RowChange::Update { key, set } => {
                    let id = id_of(key)?;
                    let payload: Map<String, Value> = set.iter().filter(|(k, _)| *k != "id" && *k != "vector").map(|(k, v)| (k.clone(), v.clone())).collect();
                    if payload.is_empty() {
                        continue;
                    }
                    ("POST", format!("/collections/{c}/points/payload?wait=true"), json!({"payload": payload, "points": [id]}))
                }
                RowChange::Delete { key } => ("POST", format!("/collections/{c}/points/delete?wait=true"), json!({"points": [id_of(key)?]})),
                RowChange::Insert { values } => {
                    let id = id_of(values)?;
                    let vector = values.get("vector").filter(|v| v.is_array()).cloned().ok_or_else(|| qerr("A new point needs a `vector` array of numbers"))?;
                    let payload: Map<String, Value> = values.iter().filter(|(k, _)| *k != "id" && *k != "vector").map(|(k, v)| (k.clone(), v.clone())).collect();
                    ("PUT", format!("/collections/{c}/points?wait=true"), json!({"points": [{"id": id, "vector": vector, "payload": payload}]}))
                }
            };
            out.statements.push(format!("{method} {} {}", url.split('?').next().unwrap_or(""), body));
            if !dry_run {
                self.request(method, &url, Some(&body)).await?;
                out.applied += 1;
            }
        }
        Ok(out)
    }

    async fn execute(&self, query: &str, opts: &ExecOptions) -> Result<Vec<QueryResult>> {
        let specs = parse_http_script(query)?;
        let limit = if opts.limit == 0 { 1000 } else { opts.limit as usize };
        let mut out = Vec::new();
        for s in specs {
            let started = Instant::now();
            let reply = self.request(&s.method, &s.path, s.body.as_ref()).await?;
            let mut r = json_to_result(&reply);
            if r.rows.len() > limit {
                r.rows.truncate(limit);
                r.truncated = true;
            }
            r.duration_ms = started.elapsed().as_millis() as u64;
            r.statement = Some(s.label);
            out.push(r);
        }
        Ok(out)
    }

    async fn vector_info(&self, path: &[String]) -> Result<VectorCollectionInfo> {
        let i = self.info(path).await?;
        Ok(VectorCollectionInfo { name: i.name, dimension: i.dimension, distance: i.distance, count: i.count })
    }

    async fn vector_sample(&self, path: &[String], limit: u64, with_vectors: bool) -> Result<Vec<VectorPoint>> {
        let c = Self::coll(path)?;
        let mut b = Map::new();
        b.insert("limit".into(), json!(limit.max(1)));
        b.insert("with_vector".into(), json!(with_vectors));
        let (pts, _) = self.scroll(&c, b).await?;
        Ok(pts.iter().map(point_to_vp).collect())
    }

    async fn vector_search(&self, path: &[String], req: &VectorSearchRequest) -> Result<Vec<VectorPoint>> {
        let c = Self::coll(path)?;
        let info = self.info(path).await?;
        let using = info.vector_names.first().cloned();
        let query = match (&req.vector, &req.by_id) {
            (Some(v), _) => json!(v),
            (None, Some(id)) => id.clone(),
            _ => return Err(qerr("Provide a vector or a point id to search with")),
        };
        let mut body = json!({"query": query, "limit": req.top_k.max(1), "with_payload": true, "with_vector": false});
        if let Some(f) = req.filter.as_ref().and_then(record_filter) {
            body["filter"] = f;
        }
        if let Some(u) = &using {
            body["using"] = json!(u);
        }
        match self.request("POST", &format!("/collections/{c}/points/query"), Some(&body)).await {
            Ok(v) => {
                let pts = v.pointer("/result/points").and_then(|p| p.as_array()).cloned().unwrap_or_default();
                Ok(pts.iter().map(point_to_vp).collect())
            }
            // Servers older than 1.10 only know search / recommend.
            Err(Error::NotFound(_)) | Err(Error::Query(_)) if req.vector.is_some() || req.by_id.is_some() => {
                let (url, mut b) = match (&req.vector, &req.by_id) {
                    (Some(v), _) => (format!("/collections/{c}/points/search"), json!({"vector": v})),
                    (None, Some(id)) => (format!("/collections/{c}/points/recommend"), json!({"positive": [id]})),
                    _ => unreachable!(),
                };
                b["limit"] = json!(req.top_k.max(1));
                b["with_payload"] = json!(true);
                if let Some(f) = req.filter.as_ref().and_then(record_filter) {
                    b["filter"] = f;
                }
                if let Some(u) = &using {
                    b["using"] = json!(u);
                }
                let v = self.request("POST", &url, Some(&b)).await?;
                let pts = v.get("result").and_then(|p| p.as_array()).cloned().unwrap_or_default();
                Ok(pts.iter().map(point_to_vp).collect())
            }
            Err(e) => Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn previews() {
        assert_eq!(vector_preview(&[0.123, -0.331, 0.5, 0.9, 1.0]), "[0.12, -0.33, 0.50, … 5d]");
        assert_eq!(vector_preview(&[0.1, 0.2]), "[0.10, 0.20]");
        assert_eq!(vector_preview(&[-0.001, 0.2]), "[0.00, 0.20]");
    }

    #[test]
    fn script_parsing() {
        let r = parse_http_script("GET /collections\n\nPOST /collections/x/points/count\n{\"exact\": true}\nDELETE /collections/y").unwrap();
        assert_eq!(r.len(), 3);
        assert_eq!(r[0].method, "GET");
        assert!(r[0].body.is_none());
        assert_eq!(r[1].body, Some(json!({"exact": true})));
        let r = parse_http_script("post /collections/x/points/count {\"a\": 1}").unwrap();
        assert_eq!(r[0].method, "POST");
        assert_eq!(r[0].body, Some(json!({"a": 1})));
        assert!(parse_http_script("select 1").is_err());
        assert!(parse_http_script("POST /x {bad").is_err());
    }

    #[test]
    fn replies_to_tables() {
        let r = json_to_result(&json!({"result": {"collections": [{"name": "a"}, {"name": "b"}]}, "status": "ok"}));
        assert_eq!(r.columns[0].name, "name");
        assert_eq!(r.rows.len(), 2);
        let r = json_to_result(&json!({"result": {"count": 5}}));
        assert_eq!(r.rows, vec![vec![json!(5)]]);
        let r = json_to_result(&json!({"result": [1, 2]}));
        assert_eq!(r.rows[1], vec![json!(1), json!(2)]);
        let r = json_to_result(&json!("pong"));
        assert_eq!(r.rows, vec![vec![json!("pong")]]);
        let r = json_to_result(&json!({"result": {"points": [{"id": 1, "payload": {"a": 1}}], "next_page_offset": null}}));
        assert_eq!(r.columns.len(), 2);
    }

    fn f(c: &str, op: FilterOp, v: Option<Value>) -> Filter {
        Filter { column: c.into(), op, value: v }
    }

    #[test]
    fn filters() {
        assert!(build_filter(&[]).unwrap().is_none());
        let v = build_filter(&[f("city", FilterOp::Eq, Some(json!("Paris"))), f("n", FilterOp::Gt, Some(json!("5"))), f("x", FilterOp::NotNull, None)]).unwrap().unwrap();
        assert_eq!(v["must"][0], json!({"key": "city", "match": {"value": "Paris"}}));
        assert_eq!(v["must"][1], json!({"key": "n", "range": {"gt": 5}}));
        assert_eq!(v["must_not"][0], json!({"is_null": {"key": "x"}}));
        let v = build_filter(&[f("n", FilterOp::Eq, Some(json!("7")))]).unwrap().unwrap();
        assert_eq!(v["must"][0]["should"].as_array().unwrap().len(), 2);
        let v = build_filter(&[f("", FilterOp::Raw, Some(json!(r#"{"must": []}"#)))]).unwrap().unwrap();
        assert!(v["must"][0].is_object());
        assert!(build_filter(&[f("", FilterOp::Raw, Some(json!("[1]")))]).is_err());
        let v = record_filter(&[("a".to_string(), json!(1))].into_iter().collect()).unwrap();
        assert_eq!(v["must"][0]["match"]["value"], json!(1));
    }

    #[test]
    fn info_parsing() {
        let v = json!({"result": {"points_count": 12300, "config": {"params": {"vectors": {"size": 384, "distance": "Cosine"}}}}});
        let i = parse_info("c", &v);
        assert_eq!((i.dimension, i.distance.as_str(), i.count), (384, "Cosine", 12300));
        let v = json!({"result": {"points_count": 1, "config": {"params": {"vectors": {"img": {"size": 8, "distance": "Dot"}}}}}});
        let i = parse_info("c", &v);
        assert_eq!((i.dimension, i.vector_names), (8, vec!["img".to_string()]));
    }

    #[test]
    fn table_shape() {
        let rows = vec![
            RecordRow { id: json!(1), document: None, fields: json!({"a": 1, "b": "x"}).as_object().unwrap().clone(), vector: Some("[0.10]".into()) },
            RecordRow { id: json!(2), document: None, fields: json!({"a": 2}).as_object().unwrap().clone(), vector: None },
        ];
        let r = records_to_result(&rows, false, Instant::now());
        let names: Vec<_> = r.columns.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, vec!["id", "a", "b", "vector"]);
        assert_eq!(r.rows[1][2], Value::Null);
        let cols = infer_field_columns(&rows, false, 4);
        assert!(cols.iter().find(|c| c.name == "b").unwrap().nullable);
        assert_eq!(cols.last().unwrap().data_type, "vector(4)");
    }

    /// `KALEIDB_TEST_QDRANT=http://localhost:6333 cargo test -p kaleidb-core qdrant -- --ignored`
    #[tokio::test]
    #[ignore]
    async fn integration_roundtrip() {
        let url = std::env::var("KALEIDB_TEST_QDRANT").unwrap_or_else(|_| "http://localhost:6333".into());
        let mut cfg = ConnectionConfig {
            id: "t".into(), name: "t".into(), kind: DbKind::Qdrant, env: EnvTag::Local, color: None, host: None, port: None,
            user: None, database: None, file: None, ssl: false, ssh: None, read_only: false, ai_access: AiAccess::Off,
            options: Default::default(), folder: None, created_at: None, last_used_at: None,
        };
        cfg.options.insert("url".into(), url);
        let d = QdrantDriver::connect(&cfg, None).await.unwrap();
        let o = ExecOptions { query_id: "q".into(), limit: 100, confirmed_destructive: true, context: None };
        d.execute("DELETE /collections/kb_it", &o).await.ok();
        d.execute("PUT /collections/kb_it\n{\"vectors\": {\"size\": 3, \"distance\": \"Cosine\"}}", &o).await.unwrap();
        d.execute("PUT /collections/kb_it/points?wait=true\n{\"points\": [{\"id\": 1, \"vector\": [0.1,0.2,0.3], \"payload\": {\"city\": \"Paris\"}}, {\"id\": 2, \"vector\": [0.9,0.1,0.1], \"payload\": {\"city\": \"Rome\"}}]}", &o).await.unwrap();
        let p = vec!["kb_it".to_string()];
        assert_eq!(d.vector_info(&p).await.unwrap().dimension, 3);
        let hits = d.vector_search(&p, &VectorSearchRequest { vector: Some(vec![0.1, 0.2, 0.3]), by_id: None, top_k: 1, filter: None }).await.unwrap();
        assert_eq!(hits[0].id, json!(1));
        let b = d.fetch_rows(&p, &BrowseRequest { offset: 1, limit: 10, sort: vec![], filters: vec![] }).await.unwrap();
        assert_eq!(b.result.rows.len(), 1);
        d.execute("DELETE /collections/kb_it", &o).await.unwrap();
    }
}
