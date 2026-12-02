//! Chroma driver over REST. Uses the v2 API
//! (`/api/v2/tenants/{tenant}/databases/{db}/collections`; tenant defaults to `default_tenant`, database to
//! `default_database`, taken from `options.tenant` / `cfg.database`) and falls back to v1 when the server
//! answers 404 for v2. Auth: the password is sent as a bearer token and as `x-chroma-token`.
//!
//! Paths: `[]` collections, `[collection]` a collection. `fetch_rows` shows `id`, `document`, flattened
//! metadata fields and an `embedding` preview in a `vector` column. Chroma has no server-side sorting, so sort
//! requests are ignored with a notice; `Contains` on the `document` column maps to `where_document`.
//!
//! `execute` accepts `METHOD /path [json]` lines relative to the server root (`GET /api/v2/heartbeat`).
use crate::driver::Driver;
use crate::drivers::qdrant::{
    base_url, build_http, infer_field_columns, json_to_result, json_vector, parse_http_script, records_to_result, urlenc,
    vector_preview, RecordRow,
};
use crate::error::{Error, Result};
use crate::model::*;
use async_trait::async_trait;
use serde_json::{json, Map, Value};
use std::time::Instant;

const SAMPLE_FOR_DESCRIBE: u64 = 100;

pub struct ChromaDriver {
    http: reqwest::Client,
    base: String,
    token: Option<String>,
    tenant: String,
    database: String,
    v2: bool,
}

fn qerr(e: impl std::fmt::Display) -> Error {
    Error::Query(e.to_string())
}

fn text_of(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        o => o.to_string(),
    }
}

impl ChromaDriver {
    pub async fn connect(cfg: &ConnectionConfig, password: Option<String>) -> Result<Self> {
        let mut d = Self {
            http: build_http(cfg)?,
            base: base_url(cfg, 8000),
            token: password.filter(|p| !p.is_empty()),
            tenant: cfg.options.get("tenant").filter(|t| !t.is_empty()).cloned().unwrap_or_else(|| "default_tenant".into()),
            database: cfg.database.clone().filter(|t| !t.is_empty()).unwrap_or_else(|| "default_database".into()),
            v2: true,
        };
        match d.raw("GET", "/api/v2/heartbeat", None).await {
            Ok(_) => {}
            Err(Error::NotFound(_)) => {
                d.raw("GET", "/api/v1/heartbeat", None).await.map_err(|e| Error::Connection(e.to_string()))?;
                d.v2 = false;
            }
            Err(e) => return Err(Error::Connection(e.to_string())),
        }
        Ok(d)
    }

    async fn raw(&self, method: &str, path: &str, body: Option<&Value>) -> Result<Value> {
        let m = reqwest::Method::from_bytes(method.to_uppercase().as_bytes()).map_err(|_| qerr(format!("Unknown HTTP method {method}")))?;
        let mut rb = self.http.request(m, format!("{}{}", self.base, path));
        if let Some(t) = &self.token {
            rb = rb.bearer_auth(t).header("x-chroma-token", t);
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
                .get("message")
                .or_else(|| parsed.get("error"))
                .or_else(|| parsed.get("detail"))
                .map(text_of)
                .unwrap_or_else(|| if text.is_empty() { status.to_string() } else { text.chars().take(500).collect() });
            return Err(match status.as_u16() {
                404 => Error::NotFound(msg),
                401 | 403 => Error::Connection(format!("Chroma rejected the credentials: {msg}")),
                c => Error::Query(format!("{msg} ({c})")),
            });
        }
        Ok(parsed)
    }

    /// Collections endpoint: `(path prefix, query suffix)`.
    fn coll_root(&self) -> (String, String) {
        if self.v2 {
            (format!("/api/v2/tenants/{}/databases/{}/collections", urlenc(&self.tenant), urlenc(&self.database)), String::new())
        } else {
            ("/api/v1/collections".into(), format!("?tenant={}&database={}", urlenc(&self.tenant), urlenc(&self.database)))
        }
    }

    async fn call(&self, method: &str, rel: &str, body: Option<&Value>) -> Result<Value> {
        let (root, q) = self.coll_root();
        // `rel` may already carry a query string (v1 appends tenant/database with `&`).
        let path = if rel.contains('?') { format!("{root}{rel}{}", q.replacen('?', "&", 1)) } else { format!("{root}{rel}{q}") };
        self.raw(method, &path, body).await
    }

    fn name(path: &[String]) -> Result<&str> {
        match path {
            [c] => Ok(c),
            _ => Err(Error::NotFound("Expected a [collection] path".into())),
        }
    }

    /// Resolves a collection name to its id and metadata.
    async fn resolve(&self, path: &[String]) -> Result<Value> {
        let name = Self::name(path)?;
        self.call("GET", &format!("/{}", urlenc(name)), None).await
    }

    async fn id_of(&self, path: &[String]) -> Result<String> {
        let c = self.resolve(path).await?;
        c["id"].as_str().map(str::to_string).ok_or_else(|| Error::NotFound("Collection has no id".into()))
    }

    async fn count_of(&self, id: &str) -> Option<u64> {
        self.call("GET", &format!("/{id}/count"), None).await.ok().and_then(|v| v.as_u64())
    }

    async fn get_records(&self, id: &str, extra: Map<String, Value>, with_embeddings: bool) -> Result<Vec<RecordRow>> {
        let mut body = extra;
        let mut include = vec!["documents", "metadatas"];
        if with_embeddings {
            include.push("embeddings");
        }
        body.insert("include".into(), json!(include));
        let v = self.call("POST", &format!("/{id}/get"), Some(&Value::Object(body))).await?;
        Ok(rows_from_get(&v))
    }
}

fn embedding_preview(v: &Value) -> Option<String> {
    json_vector(v).map(|e| vector_preview(&e))
}

/// `{ids, documents, metadatas, embeddings}` (parallel arrays) -> rows.
pub(crate) fn rows_from_get(v: &Value) -> Vec<RecordRow> {
    let ids = v["ids"].as_array().cloned().unwrap_or_default();
    ids.iter()
        .enumerate()
        .map(|(i, id)| row_at(id.clone(), v, i, None))
        .collect()
}

fn row_at(id: Value, v: &Value, i: usize, group: Option<usize>) -> RecordRow {
    let pick = |key: &str| -> Option<&Value> {
        let a = v.get(key)?;
        let a = match group {
            Some(g) => a.get(g)?,
            None => a,
        };
        a.get(i).filter(|x| !x.is_null())
    };
    RecordRow {
        id,
        document: pick("documents").cloned(),
        fields: pick("metadatas").and_then(|m| m.as_object()).cloned().unwrap_or_default(),
        vector: pick("embeddings").and_then(embedding_preview),
    }
}

// ---------------------------------------------------------------------------------------------
// Filters
// ---------------------------------------------------------------------------------------------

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

fn op_cond(key: &str, op: &str, v: &Value) -> Value {
    json!({ key: { op: v } })
}

fn any_typed(key: &str, op: &str, v: &Value) -> Value {
    let vs = typed_variants(v);
    if vs.len() == 1 {
        op_cond(key, op, &vs[0])
    } else if op == "$ne" {
        json!({"$and": vs.iter().map(|x| op_cond(key, op, x)).collect::<Vec<_>>()})
    } else {
        json!({"$or": vs.iter().map(|x| op_cond(key, op, x)).collect::<Vec<_>>()})
    }
}

fn combine(mut conds: Vec<Value>) -> Option<Value> {
    match conds.len() {
        0 => None,
        1 => Some(conds.remove(0)),
        _ => Some(json!({"$and": conds})),
    }
}

/// Grid filters -> (`where` on metadata, `where_document`). The `document` column maps to `where_document`.
pub(crate) fn build_where(filters: &[Filter]) -> Result<(Option<Value>, Option<Value>)> {
    let mut wh: Vec<Value> = Vec::new();
    let mut wd: Vec<Value> = Vec::new();
    for f in filters {
        let key = f.column.as_str();
        let val = f.value.clone().unwrap_or(Value::Null);
        if f.op == FilterOp::Raw {
            let t = text_of(&val);
            if t.trim().is_empty() {
                continue;
            }
            let raw: Value = serde_json::from_str(&t).map_err(|e| qerr(format!("Invalid filter JSON: {e}")))?;
            if !raw.is_object() {
                return Err(qerr("A raw filter must be a JSON object"));
            }
            // Raw may carry either a `where` clause or a `where_document` clause ($contains/$not_contains).
            if raw.get("$contains").is_some() || raw.get("$not_contains").is_some() {
                wd.push(raw);
            } else {
                wh.push(raw);
            }
            continue;
        }
        if key == "document" {
            match f.op {
                FilterOp::Contains | FilterOp::StartsWith | FilterOp::EndsWith | FilterOp::Eq => wd.push(json!({"$contains": text_of(&val)})),
                FilterOp::Neq => wd.push(json!({"$not_contains": text_of(&val)})),
                _ => return Err(Error::Unsupported("Chroma can only filter documents with contains / not contains".into())),
            }
            continue;
        }
        if key == "id" {
            return Err(Error::Unsupported("Chroma can't filter by id in the grid; use a metadata field or the document text".into()));
        }
        match f.op {
            FilterOp::Eq => wh.push(any_typed(key, "$eq", &val)),
            FilterOp::Neq => wh.push(any_typed(key, "$ne", &val)),
            FilterOp::Gt => wh.push(op_cond(key, "$gt", typed_variants(&val).last().unwrap())),
            FilterOp::Gte => wh.push(op_cond(key, "$gte", typed_variants(&val).last().unwrap())),
            FilterOp::Lt => wh.push(op_cond(key, "$lt", typed_variants(&val).last().unwrap())),
            FilterOp::Lte => wh.push(op_cond(key, "$lte", typed_variants(&val).last().unwrap())),
            FilterOp::In => {
                let items: Vec<Value> = match &val {
                    Value::Array(a) => a.clone(),
                    Value::String(s) => s.split(',').map(|p| Value::String(p.trim().to_string())).collect(),
                    o => vec![o.clone()],
                };
                let all: Vec<Value> = items.iter().flat_map(typed_variants).collect();
                wh.push(op_cond(key, "$in", &Value::Array(all)));
            }
            FilterOp::Contains | FilterOp::StartsWith | FilterOp::EndsWith => {
                return Err(Error::Unsupported("Chroma can't do substring matches on metadata; use equality, or filter the document column".into()))
            }
            FilterOp::IsNull | FilterOp::NotNull => {
                return Err(Error::Unsupported("Chroma metadata has no null filter".into()));
            }
            FilterOp::Raw => {}
        }
    }
    Ok((combine(wh), combine(wd)))
}

/// `VectorSearchRequest.filter` -> metadata `where`.
fn record_where(r: &Record) -> Option<Value> {
    combine(r.iter().map(|(k, v)| match v {
        Value::Array(a) => op_cond(k, "$in", &Value::Array(a.clone())),
        o => op_cond(k, "$eq", o),
    }).collect())
}

fn to_vp(v: &Value, g: usize, i: usize) -> VectorPoint {
    let row_vec = v["embeddings"].get(g).and_then(|e| e.get(i)).and_then(json_vector);
    let payload: Record = {
        let mut m = Record::new();
        if let Some(md) = v["metadatas"].get(g).and_then(|e| e.get(i)).and_then(|m| m.as_object()) {
            for (k, val) in md {
                m.insert(k.clone(), val.clone());
            }
        }
        if let Some(doc) = v["documents"].get(g).and_then(|e| e.get(i)).filter(|d| !d.is_null()) {
            m.insert("document".into(), doc.clone());
        }
        m
    };
    VectorPoint {
        id: v["ids"][g][i].clone(),
        vector: row_vec,
        payload,
        score: v["distances"].get(g).and_then(|e| e.get(i)).and_then(|d| d.as_f64()).map(|d| d as f32),
    }
}

#[async_trait]
impl Driver for ChromaDriver {
    fn kind(&self) -> DbKind {
        DbKind::Chroma
    }

    async fn ping(&self) -> Result<TestResult> {
        let t = Instant::now();
        let hb = if self.v2 { "/api/v2/heartbeat" } else { "/api/v1/heartbeat" };
        self.raw("GET", hb, None).await.map_err(|e| Error::Connection(e.to_string()))?;
        let latency = t.elapsed().as_millis() as u64;
        let ver = self.raw("GET", if self.v2 { "/api/v2/version" } else { "/api/v1/version" }, None).await.ok().map(|v| text_of(&v));
        // Make sure the credentials and tenant/database actually work.
        self.call("GET", "?limit=1", None).await.map_err(|e| Error::Connection(e.to_string()))?;
        Ok(TestResult { ok: true, latency_ms: Some(latency), server_version: ver, error: None })
    }

    async fn list_children(&self, path: &[String]) -> Result<Vec<SchemaNode>> {
        if !path.is_empty() {
            return Ok(vec![]);
        }
        let mut cols: Vec<Value> = Vec::new();
        let page = 200usize;
        loop {
            let v = self.call("GET", &format!("?limit={page}&offset={}", cols.len()), None).await?;
            let a = v.as_array().cloned().unwrap_or_default();
            let n = a.len();
            cols.extend(a);
            if n < page {
                break;
            }
        }
        cols.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
        let counts = futures::future::join_all(cols.iter().map(|c| async move {
            match c["id"].as_str() {
                Some(id) => self.count_of(id).await,
                None => None,
            }
        }))
        .await;
        Ok(cols
            .iter()
            .zip(counts)
            .filter_map(|(c, n)| {
                let name = c["name"].as_str()?.to_string();
                let dim = c["dimension"].as_u64();
                let detail = match (dim, n) {
                    (Some(d), Some(n)) => Some(format!("{d}d · {}", crate::drivers::mongo::human_count(n))),
                    (None, Some(n)) => Some(crate::drivers::mongo::human_count(n)),
                    _ => None,
                };
                Some(SchemaNode { path: vec![name.clone()], name, kind: NodeKind::Collection, has_children: false, detail, subtype: None })
            })
            .collect())
    }

    async fn describe(&self, path: &[String]) -> Result<TableInfo> {
        let meta = self.resolve(path).await?;
        let id = meta["id"].as_str().ok_or_else(|| Error::NotFound("Collection has no id".into()))?.to_string();
        let mut extra = Map::new();
        extra.insert("limit".into(), json!(SAMPLE_FOR_DESCRIBE));
        let rows = self.get_records(&id, extra, false).await?;
        let dim = meta["dimension"].as_u64().unwrap_or(0);
        Ok(TableInfo {
            path: path.to_vec(),
            kind: NodeKind::Collection,
            columns: infer_field_columns(&rows, true, dim),
            indexes: vec![],
            primary_key: vec!["id".into()],
            row_estimate: self.count_of(&id).await.map(|n| n as i64),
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
        let id = self.id_of(path).await?;
        let (wh, wd) = build_where(&req.filters)?;
        let limit = req.limit.max(1);
        let mut extra = Map::new();
        extra.insert("limit".into(), json!(limit + 1));
        extra.insert("offset".into(), json!(req.offset));
        if let Some(w) = &wh {
            extra.insert("where".into(), w.clone());
        }
        if let Some(w) = &wd {
            extra.insert("where_document".into(), w.clone());
        }
        let mut rows = self.get_records(&id, extra, true).await?;
        let truncated = rows.len() as u64 > limit;
        rows.truncate(limit as usize);
        let mut result = records_to_result(&rows, true, started);
        result.truncated = truncated;
        if !req.sort.is_empty() {
            result.notices.push("Chroma can't sort on the server; rows are in storage order.".into());
        }
        let total = if req.filters.is_empty() { self.count_of(&id).await.map(|n| n as i64) } else { None };
        Ok(BrowseResult { result, total_rows: total })
    }

    async fn apply_changes(&self, path: &[String], changes: &[RowChange], dry_run: bool) -> Result<ApplyResult> {
        let id = self.id_of(path).await?;
        let name = Self::name(path)?;
        let mut out = ApplyResult::default();
        let id_of = |k: &Record| k.get("id").map(text_of).ok_or_else(|| qerr("This row has no id"));
        for ch in changes {
            let (action, body) = match ch {
                RowChange::Update { key, set } => {
                    let rid = id_of(key)?;
                    let mut body = json!({"ids": [rid]});
                    let mut md = Map::new();
                    for (k, v) in set {
                        match k.as_str() {
                            "id" | "vector" | "embedding" => {}
                            "document" => body["documents"] = json!([v]),
                            _ => {
                                md.insert(k.clone(), v.clone());
                            }
                        }
                    }
                    if !md.is_empty() {
                        body["metadatas"] = json!([md]);
                    }
                    if body.as_object().map(|o| o.len()).unwrap_or(0) == 1 {
                        continue;
                    }
                    ("update", body)
                }
                RowChange::Delete { key } => ("delete", json!({"ids": [id_of(key)?]})),
                RowChange::Insert { values } => {
                    let rid = id_of(values)?;
                    let emb = values
                        .get("embedding")
                        .or_else(|| values.get("vector"))
                        .filter(|v| v.is_array())
                        .cloned()
                        .ok_or_else(|| qerr("A new record needs an `embedding` array of numbers"))?;
                    let md: Map<String, Value> =
                        values.iter().filter(|(k, _)| !matches!(k.as_str(), "id" | "document" | "embedding" | "vector")).map(|(k, v)| (k.clone(), v.clone())).collect();
                    let mut body = json!({"ids": [rid], "embeddings": [emb]});
                    if let Some(d) = values.get("document") {
                        body["documents"] = json!([d]);
                    }
                    if !md.is_empty() {
                        body["metadatas"] = json!([md]);
                    }
                    ("add", body)
                }
            };
            out.statements.push(format!("POST {}/{name}/{action} {body}", self.coll_root().0));
            if !dry_run {
                self.call("POST", &format!("/{id}/{action}"), Some(&body)).await?;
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
            let reply = self.raw(&s.method, &s.path, s.body.as_ref()).await?;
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
        let meta = self.resolve(path).await?;
        let id = meta["id"].as_str().ok_or_else(|| Error::NotFound("Collection has no id".into()))?;
        let distance = ["/configuration/hnsw/space", "/configuration_json/hnsw/space", "/metadata/hnsw:space"]
            .iter()
            .find_map(|p| meta.pointer(p).and_then(|v| v.as_str()))
            .map(|s| match s {
                "l2" => "L2".to_string(),
                "cosine" => "Cosine".to_string(),
                "ip" => "InnerProduct".to_string(),
                o => o.to_string(),
            })
            .unwrap_or_else(|| "L2".into());
        Ok(VectorCollectionInfo {
            name: path[0].clone(),
            dimension: meta["dimension"].as_u64().unwrap_or(0),
            distance,
            count: self.count_of(id).await.unwrap_or(0),
        })
    }

    async fn vector_sample(&self, path: &[String], limit: u64, with_vectors: bool) -> Result<Vec<VectorPoint>> {
        let id = self.id_of(path).await?;
        let mut include = vec!["documents", "metadatas"];
        if with_vectors {
            include.push("embeddings");
        }
        let v = self.call("POST", &format!("/{id}/get"), Some(&json!({"limit": limit.max(1), "include": include}))).await?;
        // Normalise to the grouped shape used by `query` replies.
        let grouped = json!({
            "ids": [v["ids"].clone()], "documents": [v["documents"].clone()],
            "metadatas": [v["metadatas"].clone()], "embeddings": [v["embeddings"].clone()],
        });
        let n = v["ids"].as_array().map(|a| a.len()).unwrap_or(0);
        Ok((0..n).map(|i| to_vp(&grouped, 0, i)).collect())
    }

    async fn vector_search(&self, path: &[String], req: &VectorSearchRequest) -> Result<Vec<VectorPoint>> {
        let id = self.id_of(path).await?;
        let embedding: Vec<f32> = match (&req.vector, &req.by_id) {
            (Some(v), _) => v.clone(),
            (None, Some(pid)) => {
                let v = self
                    .call("POST", &format!("/{id}/get"), Some(&json!({"ids": [text_of(pid)], "include": ["embeddings"]})))
                    .await?;
                v["embeddings"].get(0).and_then(json_vector).ok_or_else(|| Error::NotFound(format!("No embedding stored for id {}", text_of(pid))))?
            }
            _ => return Err(qerr("Provide a vector or a record id to search with")),
        };
        let mut body = json!({
            "query_embeddings": [embedding],
            "n_results": req.top_k.max(1),
            "include": ["documents", "metadatas", "distances"],
        });
        if let Some(w) = req.filter.as_ref().and_then(record_where) {
            body["where"] = w;
        }
        let v = self.call("POST", &format!("/{id}/query"), Some(&body)).await?;
        let n = v["ids"].get(0).and_then(|a| a.as_array()).map(|a| a.len()).unwrap_or(0);
        Ok((0..n).map(|i| to_vp(&v, 0, i)).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(c: &str, op: FilterOp, v: Option<Value>) -> Filter {
        Filter { column: c.into(), op, value: v }
    }

    #[test]
    fn where_building() {
        let (w, d) = build_where(&[]).unwrap();
        assert!(w.is_none() && d.is_none());
        let (w, d) = build_where(&[f("lang", FilterOp::Eq, Some(json!("en"))), f("year", FilterOp::Gte, Some(json!("2020"))), f("document", FilterOp::Contains, Some(json!("cat")))]).unwrap();
        assert_eq!(w.unwrap(), json!({"$and": [{"lang": {"$eq": "en"}}, {"year": {"$gte": 2020}}]}));
        assert_eq!(d.unwrap(), json!({"$contains": "cat"}));
        let (w, _) = build_where(&[f("n", FilterOp::Eq, Some(json!("3")))]).unwrap();
        assert_eq!(w.unwrap(), json!({"$or": [{"n": {"$eq": "3"}}, {"n": {"$eq": 3}}]}));
        assert!(build_where(&[f("lang", FilterOp::Contains, Some(json!("e")))]).is_err());
        let (w, d) = build_where(&[f("", FilterOp::Raw, Some(json!(r#"{"a": {"$eq": 1}}"#))), f("", FilterOp::Raw, Some(json!(r#"{"$contains": "x"}"#)))]).unwrap();
        assert!(w.is_some() && d.is_some());
    }

    #[test]
    fn get_reply_to_rows() {
        let v = json!({"ids": ["a", "b"], "documents": ["hello", null], "metadatas": [{"k": 1}, null], "embeddings": [[0.1, 0.2, 0.3, 0.4, 0.5], null]});
        let rows = rows_from_get(&v);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].document, Some(json!("hello")));
        assert_eq!(rows[0].vector.as_deref(), Some("[0.10, 0.20, 0.30, … 5d]"));
        assert!(rows[1].fields.is_empty());
        let r = records_to_result(&rows, true, Instant::now());
        let names: Vec<_> = r.columns.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, vec!["id", "document", "k", "vector"]);
    }

    #[test]
    fn query_reply_to_points() {
        let v = json!({"ids": [["a", "b"]], "distances": [[0.1, 0.5]], "documents": [["x", "y"]], "metadatas": [[{"k": 1}, null]]});
        let p = to_vp(&v, 0, 1);
        assert_eq!(p.id, json!("b"));
        assert_eq!(p.score, Some(0.5));
        assert_eq!(p.payload.get("document"), Some(&json!("y")));
        assert_eq!(to_vp(&v, 0, 0).payload.get("k"), Some(&json!(1)));
    }

    #[test]
    fn record_filter_where() {
        let r: Record = [("a".to_string(), json!(1)), ("b".to_string(), json!(["x", "y"]))].into_iter().collect();
        assert_eq!(record_where(&r).unwrap(), json!({"$and": [{"a": {"$eq": 1}}, {"b": {"$in": ["x", "y"]}}]}));
        assert!(record_where(&Record::new()).is_none());
    }

    /// `KALEIDB_TEST_CHROMA=http://localhost:8000 cargo test -p kaleidb-core chroma -- --ignored`
    #[tokio::test]
    #[ignore]
    async fn integration_roundtrip() {
        let url = std::env::var("KALEIDB_TEST_CHROMA").unwrap_or_else(|_| "http://localhost:8000".into());
        let mut cfg = ConnectionConfig {
            id: "t".into(), name: "t".into(), kind: DbKind::Chroma, env: EnvTag::Local, color: None, host: None, port: None,
            user: None, database: None, file: None, ssl: false, ssh: None, read_only: false, ai_access: AiAccess::Off,
            options: Default::default(), folder: None, created_at: None, last_used_at: None,
        };
        cfg.options.insert("url".into(), url);
        let d = ChromaDriver::connect(&cfg, None).await.unwrap();
        assert!(d.ping().await.unwrap().ok);
        assert!(d.list_children(&[]).await.is_ok());
    }
}
