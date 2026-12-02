//! MongoDB driver (mongodb crate 3.x).
//!
//! Value convention: every document value handed to the UI is **relaxed Extended JSON** as produced by
//! `Bson::into_relaxed_extjson` (ObjectId -> `{"$oid": "..."}`, dates -> `{"$date": "<iso8601>"}`, 64-bit
//! integers and doubles -> plain numbers, Decimal128 -> `{"$numberDecimal": "..."}`). The same shape is
//! accepted back in `apply_changes` (it is parsed with `Bson::try_from(serde_json::Value)`).
//!
//! Paths: `[]` databases, `[db]` collections, `[db, coll]` a collection.
//!
//! `execute` accepts either a JSON database command (`{"find": "users", "filter": {...}}`) or mongo-shell
//! style statements (`db.users.find({...}).sort({a: 1}).limit(5)`), parsed with a lenient hand-written
//! parser (unquoted keys, single quotes, `ObjectId("...")`, `ISODate("...")`, `NumberLong(..)`, regex
//! literals, comments, trailing commas).
use crate::driver::Driver;
use crate::error::{Error, Result};
use crate::model::*;
use async_trait::async_trait;
use mongodb::bson::{self, doc, Bson, Document};
use futures::TryStreamExt;
use mongodb::options::{ClientOptions, Credential, ServerAddress, Tls, TlsOptions};
use mongodb::{Client, Collection, Database};
use serde_json::Value;
use std::collections::HashMap;
use std::time::{Duration, Instant};

const SAMPLE_DESCRIBE: i64 = 100;
const SAMPLE_SCHEMA: i64 = 50;
const COUNT_EXACT_BELOW: u64 = 500_000;

pub struct MongoDriver {
    client: Client,
    default_db: Option<String>,
}

fn qerr(e: impl std::fmt::Display) -> Error {
    Error::Query(e.to_string())
}

impl MongoDriver {
    pub async fn connect(cfg: &ConnectionConfig, password: Option<String>) -> Result<Self> {
        let password = password.filter(|p| !p.is_empty());
        let user = cfg.user.clone().filter(|u| !u.is_empty());
        let mut opts = if let Some(url) = cfg.options.get("url").map(|u| u.trim()).filter(|u| !u.is_empty()) {
            ClientOptions::parse(url).await.map_err(|e| Error::Connection(e.to_string()))?
        } else {
            let mut o = ClientOptions::default();
            let host = cfg.host.clone().filter(|h| !h.is_empty()).unwrap_or_else(|| "localhost".into());
            o.hosts = vec![ServerAddress::Tcp { host, port: Some(cfg.port.unwrap_or(27017)) }];
            if let Some(rs) = cfg.options.get("replicaSet").filter(|s| !s.is_empty()) {
                o.repl_set_name = Some(rs.clone());
            }
            if cfg.options.get("directConnection").map(|v| v == "true").unwrap_or(false) {
                o.direct_connection = Some(true);
            }
            o
        };
        // Credentials: explicit fields fill in what the URL left out.
        if user.is_some() || password.is_some() || opts.credential.is_some() {
            let mut cred = opts.credential.take().unwrap_or_else(|| Credential::builder().build());
            if cred.username.is_none() {
                cred.username = user;
            }
            if cred.password.is_none() {
                cred.password = password;
            }
            if let Some(src) = cfg.options.get("authSource").filter(|s| !s.is_empty()) {
                cred.source = Some(src.clone());
            }
            if cred.username.is_some() {
                opts.credential = Some(cred);
            }
        }
        let tls_opt = cfg.options.get("tls").map(|v| matches!(v.as_str(), "true" | "1" | "yes"));
        if cfg.ssl || tls_opt == Some(true) {
            let mut t = TlsOptions::default();
            if cfg.options.get("tlsAllowInvalidCertificates").map(|v| v == "true").unwrap_or(false) {
                t.allow_invalid_certificates = Some(true);
            }
            opts.tls = Some(Tls::Enabled(t));
        }
        opts.app_name = Some("Kaleidb".into());
        opts.connect_timeout = Some(Duration::from_secs(8));
        opts.server_selection_timeout = Some(Duration::from_secs(8));
        let default_db = cfg
            .database
            .clone()
            .filter(|d| !d.is_empty())
            .or_else(|| opts.default_database.clone());
        let client = Client::with_options(opts).map_err(|e| Error::Connection(e.to_string()))?;
        // Fail fast so a bad config surfaces at connect time.
        client
            .database("admin")
            .run_command(doc! {"ping": 1})
            .await
            .map_err(|e| Error::Connection(e.to_string()))?;
        Ok(Self { client, default_db })
    }

    fn db(&self, name: &str) -> Database {
        self.client.database(name)
    }
    fn coll(&self, db: &str, coll: &str) -> Collection<Document> {
        self.client.database(db).collection::<Document>(coll)
    }
    fn context_db(&self, ctx: Option<&str>) -> String {
        ctx.filter(|c| !c.is_empty())
            .map(str::to_string)
            .or_else(|| self.default_db.clone())
            .unwrap_or_else(|| "test".into())
    }

    fn coll_path<'a>(&self, path: &'a [String]) -> Result<(&'a str, &'a str)> {
        match path {
            [db, coll] => Ok((db, coll)),
            _ => Err(Error::NotFound("Expected a [database, collection] path".into())),
        }
    }

    async fn sample_docs(&self, db: &str, coll: &str, n: i64, estimated: u64) -> Result<Vec<Document>> {
        let c = self.coll(db, coll);
        if estimated > 5_000 {
            if let Ok(cur) = c.aggregate(vec![doc! {"$sample": {"size": n}}]).await {
                if let Ok(docs) = cur.try_collect::<Vec<_>>().await {
                    return Ok(docs);
                }
            }
        }
        let cur = c.find(doc! {}).limit(n).await.map_err(qerr)?;
        cur.try_collect().await.map_err(qerr)
    }

    async fn describe_inner(&self, db: &str, coll: &str, sample: i64) -> Result<TableInfo> {
        let c = self.coll(db, coll);
        let estimated = c.estimated_document_count().await.unwrap_or(0);
        let docs = self.sample_docs(db, coll, sample, estimated).await?;
        let mut columns = infer_columns(&docs);
        if columns.is_empty() {
            columns.push(ColumnInfo {
                name: "_id".into(),
                data_type: "objectId".into(),
                nullable: false,
                is_primary_key: true,
                default_value: None,
                foreign_key: None,
                comment: None,
            });
        }
        let mut indexes = Vec::new();
        if let Ok(cur) = c.list_indexes().await {
            if let Ok(list) = cur.try_collect::<Vec<_>>().await {
                for ix in list {
                    let name = ix.options.as_ref().and_then(|o| o.name.clone()).unwrap_or_default();
                    indexes.push(IndexInfo {
                        primary: name == "_id_",
                        unique: ix.options.as_ref().and_then(|o| o.unique).unwrap_or(false) || name == "_id_",
                        columns: ix.keys.keys().cloned().collect(),
                        name,
                    });
                }
            }
        }
        Ok(TableInfo {
            path: vec![db.to_string(), coll.to_string()],
            kind: NodeKind::Collection,
            columns,
            indexes,
            primary_key: vec!["_id".into()],
            row_estimate: Some(estimated as i64),
            ddl: None,
        })
    }

    /// Reads documents out of a command reply that carries a cursor (`find`, `aggregate`, `listCollections`...).
    async fn drain_cursor_reply(&self, db: &str, reply: &Document, cap: usize) -> Result<(Vec<Document>, bool)> {
        let Ok(cursor) = reply.get_document("cursor") else { return Ok((vec![], false)) };
        let mut docs: Vec<Document> = cursor
            .get_array("firstBatch")
            .map(|a| a.iter().filter_map(|b| b.as_document().cloned()).collect())
            .unwrap_or_default();
        let id = cursor.get("id").and_then(|b| match b {
            Bson::Int64(i) => Some(*i),
            Bson::Int32(i) => Some(*i as i64),
            _ => None,
        });
        let ns = cursor.get_str("ns").unwrap_or("").to_string();
        let coll_name = ns.split_once('.').map(|(_, c)| c.to_string()).unwrap_or_default();
        let mut open = id.unwrap_or(0);
        while open != 0 && docs.len() <= cap {
            let more = self
                .db(db)
                .run_command(doc! {"getMore": open, "collection": &coll_name, "batchSize": (cap + 1 - docs.len().min(cap)) as i64 + 100})
                .await
                .map_err(qerr)?;
            let c = more.get_document("cursor").map_err(qerr)?;
            if let Ok(batch) = c.get_array("nextBatch") {
                docs.extend(batch.iter().filter_map(|b| b.as_document().cloned()));
            }
            open = match c.get("id") {
                Some(Bson::Int64(i)) => *i,
                Some(Bson::Int32(i)) => *i as i64,
                _ => 0,
            };
        }
        if open != 0 {
            let _ = self.db(db).run_command(doc! {"killCursors": &coll_name, "cursors": [open]}).await;
        }
        let truncated = docs.len() > cap;
        docs.truncate(cap);
        Ok((docs, truncated))
    }

    async fn run_json_command(&self, cmd: Document, ctx: &str, cap: usize, started: Instant) -> Result<QueryResult> {
        let reply = self.db(ctx).run_command(cmd).await.map_err(qerr)?;
        if reply.get_document("cursor").is_ok() {
            let (docs, truncated) = self.drain_cursor_reply(ctx, &reply, cap).await?;
            return Ok(docs_to_result(&docs, truncated, started));
        }
        let affected = ["nModified", "n"]
            .iter()
            .find_map(|k| reply.get(k).and_then(bson_as_u64));
        let mut r = docs_to_result(&[reply], false, started);
        r.rows_affected = affected;
        Ok(r)
    }

    async fn run_call(&self, call: ShellCall, ctx: &str, cap: usize, started: Instant) -> Result<QueryResult> {
        let db = call.db.clone().unwrap_or_else(|| ctx.to_string());
        let Some(coll_name) = call.collection.clone() else {
            return self.run_db_call(&db, &call, cap, started).await;
        };
        let coll = self.coll(&db, &coll_name);
        let args = &call.args;
        match call.method.as_str() {
            "find" | "findOne" => {
                let filter = arg_doc(args, 0)?;
                let mut limit: Option<i64> = if call.method == "findOne" { Some(1) } else { None };
                let mut skip = 0u64;
                let mut sort = None;
                let mut projection = arg_doc_opt(args, 1)?;
                let mut count_only = false;
                for (name, cargs) in &call.chain {
                    match name.as_str() {
                        "sort" => sort = Some(arg_doc(cargs, 0)?),
                        "limit" => limit = Some(arg_i64(cargs, 0)?),
                        "skip" => skip = arg_i64(cargs, 0)?.max(0) as u64,
                        "project" | "projection" => projection = arg_doc_opt(cargs, 0)?,
                        "count" | "itcount" | "size" => count_only = true,
                        "toArray" | "pretty" | "forEach" | "hint" | "maxTimeMS" | "batchSize" | "allowDiskUse" => {}
                        other => return Err(Error::Unsupported(format!("Cursor method .{other}() isn't supported"))),
                    }
                }
                if count_only {
                    let mut c = coll.count_documents(filter).skip(skip);
                    if let Some(l) = limit.filter(|l| *l > 0) {
                        c = c.limit(l as u64);
                    }
                    let n = c.await.map_err(qerr)?;
                    return Ok(scalar_result("count", Bson::Int64(n as i64), started));
                }
                let want = match limit {
                    Some(l) if l > 0 => (l as usize).min(cap + 1),
                    _ => cap + 1,
                };
                let mut q = coll.find(filter).skip(skip).limit(want as i64);
                if let Some(s) = sort {
                    q = q.sort(s);
                }
                if let Some(p) = projection {
                    q = q.projection(p);
                }
                let mut docs: Vec<Document> = q.await.map_err(qerr)?.try_collect().await.map_err(qerr)?;
                let truncated = docs.len() > cap;
                docs.truncate(cap);
                Ok(docs_to_result(&docs, truncated, started))
            }
            "aggregate" => {
                let pipeline: Vec<Document> = match args.first() {
                    Some(Bson::Array(a)) => a
                        .iter()
                        .map(|b| b.as_document().cloned().ok_or_else(|| qerr("Pipeline stages must be documents")))
                        .collect::<Result<_>>()?,
                    _ => return Err(qerr("aggregate() expects an array of stages")),
                };
                let writes = pipeline.iter().any(|s| s.contains_key("$out") || s.contains_key("$merge"));
                let mut cur = coll.aggregate(pipeline).await.map_err(qerr)?;
                let mut docs = Vec::new();
                let mut truncated = false;
                while let Some(d) = cur.try_next().await.map_err(qerr)? {
                    if docs.len() >= cap {
                        truncated = true;
                        break;
                    }
                    docs.push(d);
                }
                let mut r = docs_to_result(&docs, truncated, started);
                if writes {
                    r.notices.push("Pipeline wrote to a collection ($out / $merge).".into());
                }
                Ok(r)
            }
            "countDocuments" | "count" => {
                let n = coll.count_documents(arg_doc(args, 0)?).await.map_err(qerr)?;
                Ok(scalar_result("count", Bson::Int64(n as i64), started))
            }
            "estimatedDocumentCount" => {
                let n = coll.estimated_document_count().await.map_err(qerr)?;
                Ok(scalar_result("count", Bson::Int64(n as i64), started))
            }
            "distinct" => {
                let field = args.first().and_then(|b| b.as_str()).ok_or_else(|| qerr("distinct() expects a field name"))?;
                let values = coll.distinct(field, arg_doc(args, 1)?).await.map_err(qerr)?;
                let truncated = values.len() > cap;
                let rows = values.into_iter().take(cap).map(|v| vec![bson_json(&v)]).collect();
                Ok(QueryResult {
                    columns: vec![ResultColumn { name: field.to_string(), data_type: "mixed".into() }],
                    rows,
                    duration_ms: started.elapsed().as_millis() as u64,
                    truncated,
                    ..Default::default()
                })
            }
            "insertOne" => {
                let d = arg_doc(args, 0)?;
                let r = coll.insert_one(d).await.map_err(qerr)?;
                let mut q = kv_result(vec![("acknowledged", Bson::Boolean(true)), ("insertedId", r.inserted_id)], started);
                q.rows_affected = Some(1);
                Ok(q)
            }
            "insertMany" => {
                let docs: Vec<Document> = match args.first() {
                    Some(Bson::Array(a)) => a.iter().filter_map(|b| b.as_document().cloned()).collect(),
                    _ => return Err(qerr("insertMany() expects an array of documents")),
                };
                if docs.is_empty() {
                    return Err(qerr("insertMany() needs at least one document"));
                }
                let r = coll.insert_many(docs).await.map_err(qerr)?;
                let mut ids: Vec<(usize, Bson)> = r.inserted_ids.into_iter().collect();
                ids.sort_by_key(|(i, _)| *i);
                let n = ids.len();
                let mut q = kv_result(
                    vec![
                        ("acknowledged", Bson::Boolean(true)),
                        ("insertedCount", Bson::Int64(n as i64)),
                        ("insertedIds", Bson::Array(ids.into_iter().map(|(_, b)| b).collect())),
                    ],
                    started,
                );
                q.rows_affected = Some(n as u64);
                Ok(q)
            }
            "updateOne" | "updateMany" => {
                let filter = arg_doc(args, 0)?;
                let upsert = arg_doc_opt(args, 2)?.and_then(|o| o.get_bool("upsert").ok()).unwrap_or(false);
                let modifications: mongodb::options::UpdateModifications = match args.get(1) {
                    Some(Bson::Document(d)) => {
                        if !d.keys().all(|k| k.starts_with('$')) {
                            return Err(qerr("Update documents must use operators like $set (use replaceOne to replace a document)"));
                        }
                        d.clone().into()
                    }
                    Some(Bson::Array(a)) => a.iter().filter_map(|b| b.as_document().cloned()).collect::<Vec<_>>().into(),
                    _ => return Err(qerr("Missing update document")),
                };
                let r = if call.method == "updateOne" {
                    coll.update_one(filter, modifications).upsert(upsert).await
                } else {
                    coll.update_many(filter, modifications).upsert(upsert).await
                }
                .map_err(qerr)?;
                let mut q = kv_result(
                    vec![
                        ("acknowledged", Bson::Boolean(true)),
                        ("matchedCount", Bson::Int64(r.matched_count as i64)),
                        ("modifiedCount", Bson::Int64(r.modified_count as i64)),
                        ("upsertedId", r.upserted_id.unwrap_or(Bson::Null)),
                    ],
                    started,
                );
                q.rows_affected = Some(r.modified_count);
                Ok(q)
            }
            "replaceOne" => {
                let upsert = arg_doc_opt(args, 2)?.and_then(|o| o.get_bool("upsert").ok()).unwrap_or(false);
                let r = coll.replace_one(arg_doc(args, 0)?, arg_doc(args, 1)?).upsert(upsert).await.map_err(qerr)?;
                let mut q = kv_result(
                    vec![
                        ("acknowledged", Bson::Boolean(true)),
                        ("matchedCount", Bson::Int64(r.matched_count as i64)),
                        ("modifiedCount", Bson::Int64(r.modified_count as i64)),
                        ("upsertedId", r.upserted_id.unwrap_or(Bson::Null)),
                    ],
                    started,
                );
                q.rows_affected = Some(r.modified_count);
                Ok(q)
            }
            "deleteOne" | "deleteMany" => {
                let filter = arg_doc(args, 0)?;
                let r = if call.method == "deleteOne" {
                    coll.delete_one(filter).await
                } else {
                    coll.delete_many(filter).await
                }
                .map_err(qerr)?;
                let mut q = kv_result(
                    vec![("acknowledged", Bson::Boolean(true)), ("deletedCount", Bson::Int64(r.deleted_count as i64))],
                    started,
                );
                q.rows_affected = Some(r.deleted_count);
                Ok(q)
            }
            "drop" => {
                coll.drop().await.map_err(qerr)?;
                Ok(scalar_result("dropped", Bson::String(coll_name), started))
            }
            "createIndex" => {
                let keys = arg_doc(args, 0)?;
                let mut spec = doc! {"key": keys.clone()};
                let mut name = keys.iter().map(|(k, v)| format!("{k}_{}", v.to_string().trim_matches('"'))).collect::<Vec<_>>().join("_");
                if let Some(o) = arg_doc_opt(args, 1)? {
                    if let Ok(n) = o.get_str("name") {
                        name = n.to_string();
                    }
                    for (k, v) in o {
                        if k != "name" {
                            spec.insert(k, v);
                        }
                    }
                }
                spec.insert("name", name.clone());
                self.db(&db)
                    .run_command(doc! {"createIndexes": &coll_name, "indexes": [spec]})
                    .await
                    .map_err(qerr)?;
                Ok(scalar_result("createdIndex", Bson::String(name), started))
            }
            "getIndexes" => {
                let list: Vec<Document> = coll.list_indexes().await.map_err(qerr)?.try_collect::<Vec<_>>().await.map_err(qerr)?
                    .into_iter()
                    .map(|ix| {
                        let mut d = doc! {"key": ix.keys};
                        if let Some(o) = ix.options {
                            if let Some(n) = o.name {
                                d.insert("name", n);
                            }
                            if let Some(u) = o.unique {
                                d.insert("unique", u);
                            }
                        }
                        d
                    })
                    .collect();
                Ok(docs_to_result(&list, false, started))
            }
            other => Err(Error::Unsupported(format!("Collection method {other}() isn't supported"))),
        }
    }

    async fn run_db_call(&self, db: &str, call: &ShellCall, cap: usize, started: Instant) -> Result<QueryResult> {
        match call.method.as_str() {
            "getCollectionNames" => {
                let mut names = self.db(db).list_collection_names().await.map_err(qerr)?;
                names.sort();
                Ok(QueryResult {
                    columns: vec![ResultColumn { name: "name".into(), data_type: "string".into() }],
                    rows: names.into_iter().map(|n| vec![Value::String(n)]).collect(),
                    duration_ms: started.elapsed().as_millis() as u64,
                    ..Default::default()
                })
            }
            "getName" => Ok(scalar_result("name", Bson::String(db.to_string()), started)),
            "runCommand" | "adminCommand" => {
                let cmd = arg_doc(&call.args, 0)?;
                let target = if call.method == "adminCommand" { "admin" } else { db };
                self.run_json_command(cmd, target, cap, started).await
            }
            "stats" => self.run_json_command(doc! {"dbStats": 1}, db, cap, started).await,
            "version" => {
                let r = self.db("admin").run_command(doc! {"buildInfo": 1}).await.map_err(qerr)?;
                Ok(scalar_result("version", Bson::String(r.get_str("version").unwrap_or("").to_string()), started))
            }
            "dropDatabase" => {
                self.db(db).drop().await.map_err(qerr)?;
                Ok(scalar_result("dropped", Bson::String(db.to_string()), started))
            }
            other => Err(Error::Unsupported(format!("Database method {other}() isn't supported"))),
        }
    }
}

#[async_trait]
impl Driver for MongoDriver {
    fn kind(&self) -> DbKind {
        DbKind::Mongodb
    }

    async fn ping(&self) -> Result<TestResult> {
        let t = Instant::now();
        let admin = self.db("admin");
        admin.run_command(doc! {"ping": 1}).await.map_err(|e| Error::Connection(e.to_string()))?;
        let latency = t.elapsed().as_millis() as u64;
        let version = admin
            .run_command(doc! {"buildInfo": 1})
            .await
            .ok()
            .and_then(|d| d.get_str("version").ok().map(str::to_string));
        Ok(TestResult { ok: true, latency_ms: Some(latency), server_version: version, error: None })
    }

    async fn list_children(&self, path: &[String]) -> Result<Vec<SchemaNode>> {
        match path {
            [] => {
                match self.client.list_databases().await {
                    Ok(mut dbs) => {
                        dbs.sort_by(|a, b| a.name.cmp(&b.name));
                        Ok(dbs
                            .into_iter()
                            .map(|d| SchemaNode {
                                path: vec![d.name.clone()],
                                name: d.name,
                                kind: NodeKind::Database,
                                has_children: true,
                                detail: Some(human_bytes(d.size_on_disk)),
                                subtype: None,
                            })
                            .collect())
                    }
                    // Users without the listDatabases privilege can still browse their own database.
                    Err(e) => match &self.default_db {
                        Some(d) => Ok(vec![SchemaNode {
                            name: d.clone(),
                            kind: NodeKind::Database,
                            path: vec![d.clone()],
                            has_children: true,
                            detail: None,
                            subtype: None,
                        }]),
                        None => Err(qerr(e)),
                    },
                }
            }
            [db] => {
                let mut specs: Vec<_> = self
                    .db(db)
                    .list_collections()
                    .await
                    .map_err(qerr)?
                    .try_collect::<Vec<_>>()
                    .await
                    .map_err(qerr)?;
                specs.retain(|s| !s.name.starts_with("system.views"));
                specs.sort_by(|a, b| a.name.cmp(&b.name));
                let counts = futures::future::join_all(specs.iter().map(|s| {
                    let c = self.coll(db, &s.name);
                    let is_view = matches!(s.collection_type, mongodb::results::CollectionType::View);
                    async move {
                        if is_view {
                            None
                        } else {
                            c.estimated_document_count().await.ok()
                        }
                    }
                }))
                .await;
                Ok(specs
                    .into_iter()
                    .zip(counts)
                    .map(|(s, n)| {
                        let view = matches!(s.collection_type, mongodb::results::CollectionType::View);
                        SchemaNode {
                            path: vec![db.clone(), s.name.clone()],
                            name: s.name,
                            kind: if view { NodeKind::View } else { NodeKind::Collection },
                            has_children: false,
                            detail: if view { Some("view".into()) } else { n.map(human_count) },
                            subtype: None,
                        }
                    })
                    .collect())
            }
            _ => Ok(vec![]),
        }
    }

    async fn describe(&self, path: &[String]) -> Result<TableInfo> {
        let (db, coll) = self.coll_path(path)?;
        self.describe_inner(db, coll, SAMPLE_DESCRIBE).await
    }

    async fn describe_schema(&self, path: &[String]) -> Result<Vec<TableInfo>> {
        let db = path.first().ok_or_else(|| Error::NotFound("Expected a database path".into()))?;
        let mut names = self.db(db).list_collection_names().await.map_err(qerr)?;
        names.retain(|n| !n.starts_with("system."));
        names.sort();
        let results = futures::future::join_all(names.iter().map(|n| self.describe_inner(db, n, SAMPLE_SCHEMA))).await;
        Ok(results.into_iter().filter_map(|r| r.ok()).collect())
    }

    async fn fetch_rows(&self, path: &[String], req: &BrowseRequest) -> Result<BrowseResult> {
        let (db, coll) = self.coll_path(path)?;
        let started = Instant::now();
        let c = self.coll(db, coll);
        let filter = build_filter(&req.filters)?;
        let mut q = c.find(filter.clone()).skip(req.offset).limit(req.limit.max(1) as i64);
        if !req.sort.is_empty() {
            let mut s = Document::new();
            for sort in &req.sort {
                s.insert(sort.column.clone(), if sort.dir == SortDir::Asc { 1 } else { -1 });
            }
            q = q.sort(s);
        }
        let docs: Vec<Document> = q.await.map_err(qerr)?.try_collect().await.map_err(qerr)?;
        let estimated = c.estimated_document_count().await.unwrap_or(0);
        let total = if estimated < COUNT_EXACT_BELOW {
            c.count_documents(filter).await.ok().map(|n| n as i64)
        } else if req.filters.is_empty() {
            Some(estimated as i64)
        } else {
            c.count_documents(filter).max_time(Duration::from_secs(3)).await.ok().map(|n| n as i64)
        };
        let truncated = total.map(|t| (req.offset + docs.len() as u64) < t as u64).unwrap_or(false);
        Ok(BrowseResult { result: docs_to_result(&docs, truncated, started), total_rows: total })
    }

    async fn apply_changes(&self, path: &[String], changes: &[RowChange], dry_run: bool) -> Result<ApplyResult> {
        let (db, coll) = self.coll_path(path)?;
        let c = self.coll(db, coll);
        let target = shell_collection(coll);
        let mut out = ApplyResult::default();
        for change in changes {
            match change {
                RowChange::Update { key, set } => {
                    if key.is_empty() {
                        return Err(qerr("This row has no _id, so it can't be updated"));
                    }
                    if set.is_empty() {
                        continue;
                    }
                    out.statements.push(format!(
                        "{target}.updateOne({}, {{$set: {}}})",
                        record_shell(key),
                        record_shell(set)
                    ));
                    if !dry_run {
                        let r = c.update_one(record_doc(key)?, doc! {"$set": record_doc(set)?}).await.map_err(qerr)?;
                        out.applied += r.modified_count.max(r.matched_count.min(1));
                    }
                }
                RowChange::Insert { values } => {
                    out.statements.push(format!("{target}.insertOne({})", record_shell(values)));
                    if !dry_run {
                        c.insert_one(record_doc(values)?).await.map_err(qerr)?;
                        out.applied += 1;
                    }
                }
                RowChange::Delete { key } => {
                    if key.is_empty() {
                        return Err(qerr("This row has no _id, so it can't be deleted"));
                    }
                    out.statements.push(format!("{target}.deleteOne({})", record_shell(key)));
                    if !dry_run {
                        let r = c.delete_one(record_doc(key)?).await.map_err(qerr)?;
                        out.applied += r.deleted_count;
                    }
                }
            }
        }
        Ok(out)
    }

    async fn execute(&self, query: &str, opts: &ExecOptions) -> Result<Vec<QueryResult>> {
        let text = query.trim();
        if text.is_empty() {
            return Err(qerr("Empty query"));
        }
        let cap = if opts.limit == 0 { 1000 } else { opts.limit as usize };
        let mut ctx = self.context_db(opts.context.as_deref());
        if text.starts_with('{') {
            let started = Instant::now();
            let cmd = parse_document(text)?;
            let mut r = self.run_json_command(cmd, &ctx, cap, started).await?;
            r.statement = Some(text.to_string());
            return Ok(vec![r]);
        }
        let stmts = parse_shell(text)?;
        if stmts.is_empty() {
            return Err(qerr("Nothing to run"));
        }
        let mut out = Vec::new();
        for stmt in stmts {
            let started = Instant::now();
            match stmt {
                ShellStmt::Use(db) => {
                    ctx = db.clone();
                    let mut r = scalar_result("database", Bson::String(db.clone()), started);
                    r.statement = Some(format!("use {db}"));
                    out.push(r);
                }
                ShellStmt::Show(what) => {
                    let mut r = match what.as_str() {
                        "dbs" | "databases" => {
                            let mut dbs = self.client.list_databases().await.map_err(qerr)?;
                            dbs.sort_by(|a, b| a.name.cmp(&b.name));
                            let list: Vec<Document> = dbs
                                .into_iter()
                                .map(|d| doc! {"name": d.name, "sizeOnDisk": d.size_on_disk as i64, "empty": d.empty})
                                .collect();
                            docs_to_result(&list, false, started)
                        }
                        "collections" | "tables" => {
                            let call = ShellCall { db: Some(ctx.clone()), method: "getCollectionNames".into(), ..Default::default() };
                            self.run_call(call, &ctx, cap, started).await?
                        }
                        other => return Err(qerr(format!("Unknown `show {other}`"))),
                    };
                    r.statement = Some(format!("show {what}"));
                    out.push(r);
                }
                ShellStmt::Call(call) => {
                    let label = call.label.clone();
                    let mut r = self.run_call(call, &ctx, cap, started).await?;
                    r.statement = Some(label);
                    out.push(r);
                }
            }
        }
        Ok(out)
    }
}

// ---------------------------------------------------------------------------------------------
// Result shaping
// ---------------------------------------------------------------------------------------------

pub(crate) fn human_bytes(n: u64) -> String {
    const U: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = n as f64;
    let mut i = 0;
    while v >= 1024.0 && i < U.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{n} B")
    } else {
        format!("{v:.1} {}", U[i])
    }
}

pub(crate) fn human_count(n: u64) -> String {
    match n {
        0..=999 => n.to_string(),
        1_000..=999_999 => format!("{:.1}k", n as f64 / 1e3).replace(".0k", "k"),
        1_000_000..=999_999_999 => format!("{:.1}M", n as f64 / 1e6).replace(".0M", "M"),
        _ => format!("{:.1}B", n as f64 / 1e9).replace(".0B", "B"),
    }
}

fn bson_as_u64(b: &Bson) -> Option<u64> {
    match b {
        Bson::Int32(i) => Some((*i).max(0) as u64),
        Bson::Int64(i) => Some((*i).max(0) as u64),
        Bson::Double(d) => Some(d.max(0.0) as u64),
        _ => None,
    }
}

const MAX_SAFE_INT: i64 = 9_007_199_254_740_992; // 2^53

/// Relaxed extended JSON, except 64-bit integers a JS client can't hold exactly, which keep their digits as
/// `{"$numberLong": "..."}`.
fn bson_json(b: &Bson) -> Value {
    fn guard(b: &Bson) -> Bson {
        match b {
            Bson::Int64(n) if n.unsigned_abs() > MAX_SAFE_INT as u64 => Bson::Document(doc! {"$numberLong": n.to_string()}),
            Bson::Document(d) => Bson::Document(d.iter().map(|(k, v)| (k.clone(), guard(v))).collect()),
            Bson::Array(a) => Bson::Array(a.iter().map(guard).collect()),
            other => other.clone(),
        }
    }
    guard(b).into_relaxed_extjson()
}

pub(crate) fn bson_type_name(b: &Bson) -> &'static str {
    match b {
        Bson::Double(_) => "double",
        Bson::String(_) => "string",
        Bson::Array(_) => "array",
        Bson::Document(_) => "object",
        Bson::Boolean(_) => "bool",
        Bson::Null => "null",
        Bson::RegularExpression(_) => "regex",
        Bson::JavaScriptCode(_) | Bson::JavaScriptCodeWithScope(_) => "javascript",
        Bson::Int32(_) => "int",
        Bson::Int64(_) => "long",
        Bson::Timestamp(_) => "timestamp",
        Bson::Binary(_) => "binData",
        Bson::ObjectId(_) => "objectId",
        Bson::DateTime(_) => "date",
        Bson::Symbol(_) => "symbol",
        Bson::Decimal128(_) => "decimal",
        Bson::Undefined => "undefined",
        Bson::MaxKey => "maxKey",
        Bson::MinKey => "minKey",
        Bson::DbPointer(_) => "dbPointer",
    }
}

struct FieldStat {
    first_seen: usize,
    docs: usize,
    types: Vec<(&'static str, usize)>,
}

/// Union of top-level fields: `_id` first, then by frequency (ties keep first-seen order).
fn field_stats(docs: &[Document]) -> Vec<(String, FieldStat)> {
    let mut map: HashMap<&str, FieldStat> = HashMap::new();
    let mut order = 0usize;
    for d in docs {
        for (k, v) in d {
            let s = map.entry(k.as_str()).or_insert_with(|| {
                order += 1;
                FieldStat { first_seen: order, docs: 0, types: vec![] }
            });
            s.docs += 1;
            let t = bson_type_name(v);
            match s.types.iter_mut().find(|(n, _)| *n == t) {
                Some((_, c)) => *c += 1,
                None => s.types.push((t, 1)),
            }
        }
    }
    let mut v: Vec<(String, FieldStat)> = map.into_iter().map(|(k, s)| (k.to_string(), s)).collect();
    v.sort_by(|(ka, a), (kb, b)| {
        (kb == "_id")
            .cmp(&(ka == "_id"))
            .then(b.docs.cmp(&a.docs))
            .then(a.first_seen.cmp(&b.first_seen))
    });
    v
}

fn type_label(types: &[(&'static str, usize)], drop_null: bool) -> String {
    let mut t: Vec<_> = types.to_vec();
    t.sort_by(|a, b| b.1.cmp(&a.1));
    if drop_null && t.len() > 1 {
        t.retain(|(n, _)| *n != "null");
    }
    t.iter().map(|(n, _)| *n).collect::<Vec<_>>().join("|")
}

pub(crate) fn infer_columns(docs: &[Document]) -> Vec<ColumnInfo> {
    let total = docs.len();
    field_stats(docs)
        .into_iter()
        .map(|(name, s)| ColumnInfo {
            is_primary_key: name == "_id",
            nullable: name != "_id" && (s.docs < total || s.types.iter().any(|(t, _)| *t == "null")),
            data_type: type_label(&s.types, false),
            name,
            default_value: None,
            foreign_key: None,
            comment: None,
        })
        .collect()
}

pub(crate) fn docs_to_result(docs: &[Document], truncated: bool, started: Instant) -> QueryResult {
    let stats = field_stats(docs);
    let columns: Vec<ResultColumn> = stats
        .iter()
        .map(|(n, s)| ResultColumn { name: n.clone(), data_type: type_label(&s.types, true) })
        .collect();
    let rows = docs
        .iter()
        .map(|d| {
            columns
                .iter()
                .map(|c| d.get(&c.name).map(bson_json).unwrap_or(Value::Null))
                .collect()
        })
        .collect();
    QueryResult {
        columns,
        rows,
        rows_affected: None,
        duration_ms: started.elapsed().as_millis() as u64,
        truncated,
        statement: None,
        notices: vec![],
    }
}

fn kv_result(pairs: Vec<(&str, Bson)>, started: Instant) -> QueryResult {
    QueryResult {
        columns: pairs
            .iter()
            .map(|(k, v)| ResultColumn { name: (*k).into(), data_type: bson_type_name(v).into() })
            .collect(),
        rows: vec![pairs.iter().map(|(_, v)| bson_json(v)).collect()],
        duration_ms: started.elapsed().as_millis() as u64,
        ..Default::default()
    }
}

fn scalar_result(name: &str, v: Bson, started: Instant) -> QueryResult {
    kv_result(vec![(name, v)], started)
}

fn arg_doc(args: &[Bson], i: usize) -> Result<Document> {
    Ok(arg_doc_opt(args, i)?.unwrap_or_default())
}

fn arg_doc_opt(args: &[Bson], i: usize) -> Result<Option<Document>> {
    match args.get(i) {
        None | Some(Bson::Null) => Ok(None),
        Some(Bson::Document(d)) => Ok(Some(d.clone())),
        Some(other) => Err(qerr(format!("Argument {} must be a document, got {}", i + 1, bson_type_name(other)))),
    }
}

fn arg_i64(args: &[Bson], i: usize) -> Result<i64> {
    match args.get(i) {
        Some(Bson::Int32(n)) => Ok(*n as i64),
        Some(Bson::Int64(n)) => Ok(*n),
        Some(Bson::Double(n)) => Ok(*n as i64),
        _ => Err(qerr(format!("Argument {} must be a number", i + 1))),
    }
}

// ---------------------------------------------------------------------------------------------
// Filters
// ---------------------------------------------------------------------------------------------

pub(crate) fn regex_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 4);
    for ch in s.chars() {
        if "\\.^$|?*+()[]{}".contains(ch) {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

fn json_bson(v: &Value) -> Result<Bson> {
    Bson::try_from(v.clone()).map_err(qerr)
}

fn looks_like_object_id(s: &str) -> bool {
    s.len() == 24 && s.chars().all(|c| c.is_ascii_hexdigit())
}

/// The UI sends everything as typed text, so a string may stand for a number or an ObjectId.
fn candidates(column: &str, v: &Value) -> Result<Vec<Bson>> {
    let mut out = vec![json_bson(v)?];
    if let Value::String(s) = v {
        let t = s.trim();
        if let Ok(i) = t.parse::<i64>() {
            out.push(json_bson(&Value::from(i))?);
        } else if let Ok(f) = t.parse::<f64>() {
            if f.is_finite() {
                out.push(Bson::Double(f));
            }
        }
        match t {
            "true" => out.push(Bson::Boolean(true)),
            "false" => out.push(Bson::Boolean(false)),
            _ => {}
        }
        if column == "_id" && looks_like_object_id(t) {
            if let Ok(oid) = bson::oid::ObjectId::parse_str(t) {
                out.push(Bson::ObjectId(oid));
            }
        }
    }
    Ok(out)
}

fn ordered_operand(v: &Value) -> Result<Bson> {
    if let Value::String(s) = v {
        if let Ok(i) = s.trim().parse::<i64>() {
            return json_bson(&Value::from(i));
        }
        if let Ok(f) = s.trim().parse::<f64>() {
            if f.is_finite() {
                return Ok(Bson::Double(f));
            }
        }
    }
    json_bson(v)
}

fn text_of(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

pub(crate) fn build_filter(filters: &[Filter]) -> Result<Document> {
    let mut clauses: Vec<Document> = Vec::new();
    for f in filters {
        let col = f.column.as_str();
        let val = f.value.clone().unwrap_or(Value::Null);
        let clause = match f.op {
            FilterOp::Raw => match &val {
                Value::Null => continue,
                Value::Object(_) => match json_bson(&val)? {
                    Bson::Document(d) => d,
                    _ => return Err(qerr("A raw filter must be a JSON object")),
                },
                other => {
                    let text = text_of(other);
                    if text.trim().is_empty() {
                        continue;
                    }
                    parse_document(&text)?
                }
            },
            FilterOp::Eq => {
                let c = candidates(col, &val)?;
                if c.len() == 1 {
                    doc! {col: c.into_iter().next().unwrap()}
                } else {
                    doc! {col: {"$in": c}}
                }
            }
            FilterOp::Neq => {
                let c = candidates(col, &val)?;
                if c.len() == 1 {
                    doc! {col: {"$ne": c.into_iter().next().unwrap()}}
                } else {
                    doc! {col: {"$nin": c}}
                }
            }
            FilterOp::Gt => doc! {col: {"$gt": ordered_operand(&val)?}},
            FilterOp::Gte => doc! {col: {"$gte": ordered_operand(&val)?}},
            FilterOp::Lt => doc! {col: {"$lt": ordered_operand(&val)?}},
            FilterOp::Lte => doc! {col: {"$lte": ordered_operand(&val)?}},
            FilterOp::Contains => doc! {col: {"$regex": regex_escape(&text_of(&val)), "$options": "i"}},
            FilterOp::StartsWith => doc! {col: {"$regex": format!("^{}", regex_escape(&text_of(&val))), "$options": "i"}},
            FilterOp::EndsWith => doc! {col: {"$regex": format!("{}$", regex_escape(&text_of(&val))), "$options": "i"}},
            FilterOp::IsNull => doc! {col: Bson::Null},
            FilterOp::NotNull => doc! {col: {"$ne": Bson::Null}},
            FilterOp::In => {
                let items: Vec<Value> = match &val {
                    Value::Array(a) => a.clone(),
                    Value::String(s) => s.split(',').map(|p| Value::String(p.trim().to_string())).collect(),
                    other => vec![other.clone()],
                };
                let mut all = Vec::new();
                for it in &items {
                    all.extend(candidates(col, it)?);
                }
                doc! {col: {"$in": all}}
            }
        };
        clauses.push(clause);
    }
    Ok(match clauses.len() {
        0 => Document::new(),
        1 => clauses.remove(0),
        _ => doc! {"$and": clauses.into_iter().map(Bson::Document).collect::<Vec<_>>()},
    })
}

fn record_doc(r: &Record) -> Result<Document> {
    let mut d = Document::new();
    for (k, v) in r {
        d.insert(k.clone(), json_bson(v)?);
    }
    Ok(d)
}

// ---------------------------------------------------------------------------------------------
// Shell-style rendering (for dry runs)
// ---------------------------------------------------------------------------------------------

fn is_identifier(s: &str) -> bool {
    let mut ch = s.chars();
    matches!(ch.next(), Some(c) if c.is_ascii_alphabetic() || c == '_' || c == '$')
        && ch.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$')
}

fn shell_collection(name: &str) -> String {
    if is_identifier(name) {
        format!("db.{name}")
    } else {
        format!("db.getCollection({})", serde_json::to_string(name).unwrap_or_default())
    }
}

fn record_shell(r: &Record) -> String {
    let parts: Vec<String> = r.iter().map(|(k, v)| format!("{}: {}", shell_key(k), shell_value(v))).collect();
    format!("{{{}}}", parts.join(", "))
}

fn shell_key(k: &str) -> String {
    if is_identifier(k) && !k.starts_with('$') || k.starts_with('$') && is_identifier(k) {
        k.to_string()
    } else {
        serde_json::to_string(k).unwrap_or_default()
    }
}

/// Renders extended JSON the way the mongo shell would print it.
pub(crate) fn shell_value(v: &Value) -> String {
    match v {
        Value::Object(m) if m.len() == 1 => {
            let (k, inner) = m.iter().next().unwrap();
            match (k.as_str(), inner) {
                ("$oid", Value::String(s)) => format!("ObjectId(\"{s}\")"),
                ("$date", Value::String(s)) => format!("ISODate(\"{s}\")"),
                ("$date", Value::Object(o)) => match o.get("$numberLong").and_then(|n| n.as_str()) {
                    Some(ms) => format!("new Date({ms})"),
                    None => plain_object(m),
                },
                ("$numberLong", Value::String(s)) => format!("NumberLong(\"{s}\")"),
                ("$numberInt", Value::String(s)) => format!("NumberInt({s})"),
                ("$numberDecimal", Value::String(s)) => format!("NumberDecimal(\"{s}\")"),
                ("$numberDouble", Value::String(s)) => s.clone(),
                ("$uuid", Value::String(s)) => format!("UUID(\"{s}\")"),
                _ => plain_object(m),
            }
        }
        Value::Object(m) => plain_object(m),
        Value::Array(a) => format!("[{}]", a.iter().map(shell_value).collect::<Vec<_>>().join(", ")),
        other => other.to_string(),
    }
}

fn plain_object(m: &serde_json::Map<String, Value>) -> String {
    let parts: Vec<String> = m.iter().map(|(k, v)| format!("{}: {}", shell_key(k), shell_value(v))).collect();
    format!("{{{}}}", parts.join(", "))
}

// ---------------------------------------------------------------------------------------------
// Relaxed JSON / mongo shell parser
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Default, Clone)]
pub(crate) struct ShellCall {
    pub db: Option<String>,
    pub collection: Option<String>,
    pub method: String,
    pub args: Vec<Bson>,
    pub chain: Vec<(String, Vec<Bson>)>,
    /// Original source text of the statement, for history and result labels.
    pub label: String,
}

#[derive(Debug, Clone)]
pub(crate) enum ShellStmt {
    Use(String),
    Show(String),
    Call(ShellCall),
}

const EXT_KEYS: [&str; 15] = [
    "$oid", "$date", "$numberLong", "$numberInt", "$numberDouble", "$numberDecimal", "$binary", "$uuid",
    "$regularExpression", "$timestamp", "$minKey", "$maxKey", "$symbol", "$code", "$undefined",
];

struct Parser {
    s: Vec<char>,
    i: usize,
}

impl Parser {
    fn new(src: &str) -> Self {
        Parser { s: src.chars().collect(), i: 0 }
    }

    fn err<T>(&self, msg: impl std::fmt::Display) -> Result<T> {
        let line = self.s[..self.i.min(self.s.len())].iter().filter(|c| **c == '\n').count() + 1;
        let col = self.s[..self.i.min(self.s.len())].iter().rev().take_while(|c| **c != '\n').count() + 1;
        Err(Error::Query(format!("Parse error at line {line}, column {col}: {msg}")))
    }

    fn peek(&self) -> Option<char> {
        self.s.get(self.i).copied()
    }

    fn skip_ws(&mut self) {
        loop {
            match self.peek() {
                Some(c) if c.is_whitespace() => self.i += 1,
                Some('/') if self.s.get(self.i + 1) == Some(&'/') => {
                    while !matches!(self.peek(), None | Some('\n')) {
                        self.i += 1;
                    }
                }
                Some('/') if self.s.get(self.i + 1) == Some(&'*') => {
                    self.i += 2;
                    while self.i < self.s.len() && !(self.s[self.i] == '*' && self.s.get(self.i + 1) == Some(&'/')) {
                        self.i += 1;
                    }
                    self.i = (self.i + 2).min(self.s.len());
                }
                _ => break,
            }
        }
    }

    fn eat(&mut self, c: char) -> bool {
        self.skip_ws();
        if self.peek() == Some(c) {
            self.i += 1;
            true
        } else {
            false
        }
    }

    fn expect(&mut self, c: char) -> Result<()> {
        if self.eat(c) {
            Ok(())
        } else {
            let found = self.peek().map(|c| format!("`{c}`")).unwrap_or_else(|| "end of input".into());
            self.err(format!("expected `{c}`, found {found}"))
        }
    }

    fn at_end(&mut self) -> bool {
        self.skip_ws();
        self.i >= self.s.len()
    }

    fn ident(&mut self) -> Option<String> {
        self.skip_ws();
        let start = self.i;
        match self.peek() {
            Some(c) if c.is_alphabetic() || c == '_' || c == '$' => self.i += 1,
            _ => return None,
        }
        while matches!(self.peek(), Some(c) if c.is_alphanumeric() || c == '_' || c == '$') {
            self.i += 1;
        }
        Some(self.s[start..self.i].iter().collect())
    }

    fn string(&mut self) -> Result<String> {
        self.skip_ws();
        let quote = match self.peek() {
            Some(q @ ('"' | '\'' | '`')) => q,
            _ => return self.err("expected a string"),
        };
        self.i += 1;
        let mut out = String::new();
        loop {
            let Some(c) = self.peek() else { return self.err("unterminated string") };
            self.i += 1;
            if c == quote {
                return Ok(out);
            }
            if c != '\\' {
                out.push(c);
                continue;
            }
            let Some(e) = self.peek() else { return self.err("unterminated string") };
            self.i += 1;
            match e {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                'r' => out.push('\r'),
                'b' => out.push('\u{8}'),
                'f' => out.push('\u{c}'),
                '0' => out.push('\0'),
                'u' => {
                    let hex: String = self.s.iter().skip(self.i).take(4).collect();
                    let Ok(cp) = u32::from_str_radix(&hex, 16) else { return self.err("bad \\u escape") };
                    self.i += 4;
                    if (0xD800..0xDC00).contains(&cp) && self.peek() == Some('\\') && self.s.get(self.i + 1) == Some(&'u') {
                        let lo_hex: String = self.s.iter().skip(self.i + 2).take(4).collect();
                        if let Ok(lo) = u32::from_str_radix(&lo_hex, 16) {
                            if (0xDC00..0xE000).contains(&lo) {
                                self.i += 6;
                                let full = 0x10000 + ((cp - 0xD800) << 10) + (lo - 0xDC00);
                                out.push(char::from_u32(full).unwrap_or('\u{FFFD}'));
                                continue;
                            }
                        }
                    }
                    out.push(char::from_u32(cp).unwrap_or('\u{FFFD}'));
                }
                'x' => {
                    let hex: String = self.s.iter().skip(self.i).take(2).collect();
                    let Ok(cp) = u32::from_str_radix(&hex, 16) else { return self.err("bad \\x escape") };
                    self.i += 2;
                    out.push(char::from_u32(cp).unwrap_or('\u{FFFD}'));
                }
                other => out.push(other),
            }
        }
    }

    fn number(&mut self) -> Result<Bson> {
        let start = self.i;
        if matches!(self.peek(), Some('-' | '+')) {
            self.i += 1;
        }
        if self.s.get(self.i) == Some(&'0') && matches!(self.s.get(self.i + 1), Some('x' | 'X')) {
            self.i += 2;
            let hs = self.i;
            while matches!(self.peek(), Some(c) if c.is_ascii_hexdigit()) {
                self.i += 1;
            }
            let text: String = self.s[hs..self.i].iter().collect();
            let neg = self.s[start] == '-';
            return match i64::from_str_radix(&text, 16) {
                Ok(n) => Ok(int_bson(if neg { -n } else { n })),
                Err(_) => self.err("bad hex number"),
            };
        }
        if self.s[self.i..].starts_with(&['I', 'n', 'f', 'i', 'n', 'i', 't', 'y']) {
            self.i += 8;
            return Ok(Bson::Double(if self.s[start] == '-' { f64::NEG_INFINITY } else { f64::INFINITY }));
        }
        let mut is_float = false;
        while let Some(c) = self.peek() {
            match c {
                '0'..='9' => self.i += 1,
                '.' | 'e' | 'E' => {
                    is_float = true;
                    self.i += 1;
                    if matches!(c, 'e' | 'E') && matches!(self.peek(), Some('-' | '+')) {
                        self.i += 1;
                    }
                }
                _ => break,
            }
        }
        let text: String = self.s[start..self.i].iter().collect();
        let text = text.trim_start_matches('+');
        if !is_float {
            if let Ok(n) = text.parse::<i64>() {
                return Ok(int_bson(n));
            }
        }
        match text.parse::<f64>() {
            Ok(f) => Ok(Bson::Double(f)),
            Err(_) => self.err(format!("invalid number `{text}`")),
        }
    }

    fn value(&mut self) -> Result<Bson> {
        self.skip_ws();
        match self.peek() {
            None => self.err("unexpected end of input"),
            Some('{') => self.object(),
            Some('[') => self.array(),
            Some('"' | '\'' | '`') => Ok(Bson::String(self.string()?)),
            Some('/') => self.regex_literal(),
            Some(c) if c.is_ascii_digit() || c == '-' || c == '+' || c == '.' => self.number(),
            Some(c) if c.is_alphabetic() || c == '_' || c == '$' => self.word(),
            Some(c) => self.err(format!("unexpected `{c}`")),
        }
    }

    fn object(&mut self) -> Result<Bson> {
        self.expect('{')?;
        let mut d = Document::new();
        loop {
            if self.eat('}') {
                break;
            }
            self.skip_ws();
            let key = match self.peek() {
                Some('"' | '\'' | '`') => self.string()?,
                Some(c) if c.is_ascii_digit() || c == '-' => {
                    let n = self.number()?;
                    n.to_string()
                }
                _ => match self.ident() {
                    Some(k) => k,
                    None => return self.err("expected a field name"),
                },
            };
            self.expect(':')?;
            let v = self.value()?;
            d.insert(key, v);
            if self.eat(',') {
                continue;
            }
            self.expect('}')?;
            break;
        }
        Ok(normalize_ext(d))
    }

    fn array(&mut self) -> Result<Bson> {
        self.expect('[')?;
        let mut v = Vec::new();
        loop {
            if self.eat(']') {
                break;
            }
            v.push(self.value()?);
            if self.eat(',') {
                continue;
            }
            self.expect(']')?;
            break;
        }
        Ok(Bson::Array(v))
    }

    fn regex_literal(&mut self) -> Result<Bson> {
        self.expect('/')?;
        let mut pat = String::new();
        let mut in_class = false;
        loop {
            let Some(c) = self.peek() else { return self.err("unterminated regex") };
            self.i += 1;
            match c {
                '\\' => {
                    pat.push('\\');
                    if let Some(n) = self.peek() {
                        pat.push(n);
                        self.i += 1;
                    }
                }
                '[' => {
                    in_class = true;
                    pat.push(c);
                }
                ']' => {
                    in_class = false;
                    pat.push(c);
                }
                '/' if !in_class => break,
                '\n' => return self.err("unterminated regex"),
                _ => pat.push(c),
            }
        }
        let mut flags = String::new();
        while matches!(self.peek(), Some(c) if "gimsuxy".contains(c)) {
            flags.push(self.peek().unwrap());
            self.i += 1;
        }
        flags.retain(|c| "imsx".contains(c));
        Ok(Bson::RegularExpression(bson::Regex { pattern: pat, options: flags }))
    }

    /// Bare words: literals and constructor calls (`ObjectId("..")`, `new Date()`, `NumberLong(5)`).
    fn word(&mut self) -> Result<Bson> {
        let mut name = self.ident().unwrap_or_default();
        if name == "new" {
            name = match self.ident() {
                Some(n) => n,
                None => return self.err("expected a constructor after `new`"),
            };
        }
        match name.as_str() {
            "true" => return Ok(Bson::Boolean(true)),
            "false" => return Ok(Bson::Boolean(false)),
            "null" => return Ok(Bson::Null),
            "undefined" => return Ok(Bson::Null),
            "NaN" => return Ok(Bson::Double(f64::NAN)),
            "Infinity" => return Ok(Bson::Double(f64::INFINITY)),
            "MinKey" => return Ok(Bson::MinKey),
            "MaxKey" => return Ok(Bson::MaxKey),
            _ => {}
        }
        self.skip_ws();
        if self.peek() != Some('(') {
            return self.err(format!("unknown identifier `{name}`"));
        }
        let args = self.args()?;
        self.construct(&name, args)
    }

    fn args(&mut self) -> Result<Vec<Bson>> {
        self.expect('(')?;
        let mut v = Vec::new();
        loop {
            if self.eat(')') {
                break;
            }
            v.push(self.value()?);
            if self.eat(',') {
                continue;
            }
            self.expect(')')?;
            break;
        }
        Ok(v)
    }

    fn construct(&self, name: &str, args: Vec<Bson>) -> Result<Bson> {
        let str_arg = |i: usize| -> Option<String> {
            match args.get(i) {
                Some(Bson::String(s)) => Some(s.clone()),
                Some(Bson::Int32(n)) => Some(n.to_string()),
                Some(Bson::Int64(n)) => Some(n.to_string()),
                Some(Bson::Double(n)) => Some(n.to_string()),
                _ => None,
            }
        };
        match name {
            "ObjectId" => match str_arg(0) {
                None => Ok(Bson::ObjectId(bson::oid::ObjectId::new())),
                Some(s) => bson::oid::ObjectId::parse_str(s.trim())
                    .map(Bson::ObjectId)
                    .or_else(|_| self.err("ObjectId() expects a 24 character hex string")),
            },
            "ISODate" | "Date" => match args.first() {
                None => Ok(Bson::DateTime(bson::DateTime::now())),
                Some(Bson::String(s)) => match parse_date(s) {
                    Some(d) => Ok(Bson::DateTime(d)),
                    None => self.err(format!("invalid date `{s}`")),
                },
                Some(Bson::Int32(n)) => Ok(Bson::DateTime(bson::DateTime::from_millis(*n as i64))),
                Some(Bson::Int64(n)) => Ok(Bson::DateTime(bson::DateTime::from_millis(*n))),
                Some(Bson::Double(n)) => Ok(Bson::DateTime(bson::DateTime::from_millis(*n as i64))),
                Some(Bson::DateTime(d)) => Ok(Bson::DateTime(*d)),
                _ => self.err("invalid Date() argument"),
            },
            "NumberLong" | "Long" => match str_arg(0).and_then(|s| s.trim().parse::<i64>().ok()) {
                Some(n) => Ok(Bson::Int64(n)),
                None => self.err("NumberLong() expects an integer"),
            },
            "NumberInt" | "Int32" => match str_arg(0).and_then(|s| s.trim().parse::<i32>().ok()) {
                Some(n) => Ok(Bson::Int32(n)),
                None => self.err("NumberInt() expects a 32-bit integer"),
            },
            "Number" | "Double" | "NumberDouble" => match str_arg(0).and_then(|s| s.trim().parse::<f64>().ok()) {
                Some(n) => Ok(Bson::Double(n)),
                None => self.err("Number() expects a number"),
            },
            "NumberDecimal" | "Decimal128" => match str_arg(0).and_then(|s| s.trim().parse::<bson::Decimal128>().ok()) {
                Some(n) => Ok(Bson::Decimal128(n)),
                None => self.err("NumberDecimal() expects a decimal string"),
            },
            "UUID" => match str_arg(0).and_then(|s| uuid::Uuid::parse_str(s.trim()).ok()) {
                Some(u) => Ok(Bson::Binary(bson::Binary { subtype: bson::spec::BinarySubtype::Uuid, bytes: u.as_bytes().to_vec() })),
                None => self.err("UUID() expects a UUID string"),
            },
            "Timestamp" => {
                let t = str_arg(0).and_then(|s| s.parse::<u32>().ok()).unwrap_or(0);
                let i = str_arg(1).and_then(|s| s.parse::<u32>().ok()).unwrap_or(0);
                Ok(Bson::Timestamp(bson::Timestamp { time: t, increment: i }))
            }
            "RegExp" => {
                let pattern = str_arg(0).unwrap_or_default();
                let options = str_arg(1).unwrap_or_default();
                Ok(Bson::RegularExpression(bson::Regex { pattern, options }))
            }
            "BinData" => {
                use base64::Engine;
                let sub = str_arg(0).and_then(|s| s.parse::<u8>().ok()).unwrap_or(0);
                let data = str_arg(1).unwrap_or_default();
                match base64::engine::general_purpose::STANDARD.decode(data.as_bytes()) {
                    Ok(bytes) => Ok(Bson::Binary(bson::Binary { subtype: sub.into(), bytes })),
                    Err(_) => self.err("BinData() expects base64 data"),
                }
            }
            other => self.err(format!("unknown function `{other}()`")),
        }
    }
}

fn int_bson(n: i64) -> Bson {
    if n >= i32::MIN as i64 && n <= i32::MAX as i64 {
        Bson::Int32(n as i32)
    } else {
        Bson::Int64(n)
    }
}

fn parse_date(s: &str) -> Option<bson::DateTime> {
    let s = s.trim();
    if let Ok(d) = chrono::DateTime::parse_from_rfc3339(s) {
        return Some(bson::DateTime::from_millis(d.timestamp_millis()));
    }
    for fmt in ["%Y-%m-%dT%H:%M:%S%.f", "%Y-%m-%d %H:%M:%S%.f", "%Y-%m-%dT%H:%M", "%Y-%m-%d %H:%M"] {
        if let Ok(n) = chrono::NaiveDateTime::parse_from_str(s, fmt) {
            return Some(bson::DateTime::from_millis(n.and_utc().timestamp_millis()));
        }
    }
    if let Ok(d) = chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d") {
        return Some(bson::DateTime::from_millis(d.and_hms_opt(0, 0, 0)?.and_utc().timestamp_millis()));
    }
    None
}

/// `{"$oid": "..."}`-style objects typed as Extended JSON become real BSON values.
fn normalize_ext(d: Document) -> Bson {
    if !d.is_empty() && d.keys().all(|k| EXT_KEYS.contains(&k.as_str())) {
        let v = Bson::Document(d.clone()).into_relaxed_extjson();
        if let Ok(b) = Bson::try_from(v) {
            if !matches!(b, Bson::Document(_)) {
                return b;
            }
        }
    }
    Bson::Document(d)
}

/// Parses a relaxed JSON value (also used for JSON database commands and Raw filters).
pub(crate) fn parse_relaxed(text: &str) -> Result<Bson> {
    let mut p = Parser::new(text);
    let v = p.value()?;
    p.eat(';');
    if !p.at_end() {
        return p.err("unexpected trailing text");
    }
    Ok(v)
}

pub(crate) fn parse_document(text: &str) -> Result<Document> {
    match parse_relaxed(text)? {
        Bson::Document(d) => Ok(d),
        _ => Err(qerr("Expected a JSON object")),
    }
}

struct Segment {
    name: String,
    args: Option<Vec<Bson>>,
}

fn parse_chain(p: &mut Parser) -> Result<ShellCall> {
    let start = p.i;
    let mut segs: Vec<Segment> = Vec::new();
    loop {
        p.skip_ws();
        match p.peek() {
            Some('.') => {
                p.i += 1;
                let Some(name) = p.ident() else { return p.err("expected a name after `.`") };
                p.skip_ws();
                let args = if p.peek() == Some('(') { Some(p.args()?) } else { None };
                segs.push(Segment { name, args });
            }
            Some('[') => {
                p.i += 1;
                let name = p.string()?;
                p.expect(']')?;
                segs.push(Segment { name, args: None });
            }
            _ => break,
        }
    }
    let mut call = ShellCall::default();
    let mut have_method = false;
    for seg in segs {
        if have_method {
            call.chain.push((seg.name, seg.args.unwrap_or_default()));
            continue;
        }
        match (seg.name.as_str(), seg.args) {
            ("getSiblingDB", Some(a)) if call.collection.is_none() => match a.first() {
                Some(Bson::String(s)) => call.db = Some(s.clone()),
                _ => return p.err("getSiblingDB() expects a name"),
            },
            ("getCollection", Some(a)) => match a.first() {
                Some(Bson::String(s)) => call.collection = Some(s.clone()),
                _ => return p.err("getCollection() expects a name"),
            },
            (_, None) => {
                call.collection = Some(match call.collection.take() {
                    Some(c) => format!("{c}.{}", seg.name),
                    None => seg.name,
                })
            }
            (name, Some(args)) => {
                call.method = name.to_string();
                call.args = args;
                have_method = true;
            }
        }
    }
    if !have_method {
        return p.err("expected a method call, e.g. db.users.find({})");
    }
    call.label = p.s[start..p.i].iter().collect::<String>().trim().to_string();
    call.label = format!("db{}", call.label);
    Ok(call)
}

/// Parses one or more shell statements separated by `;` or newlines.
pub(crate) fn parse_shell(text: &str) -> Result<Vec<ShellStmt>> {
    let mut p = Parser::new(text);
    let mut out = Vec::new();
    loop {
        while p.eat(';') {}
        if p.at_end() {
            break;
        }
        let save = p.i;
        let Some(word) = p.ident() else { return p.err("expected a statement like db.users.find({})") };
        match word.as_str() {
            "use" => match p.ident() {
                Some(name) => out.push(ShellStmt::Use(name)),
                None => out.push(ShellStmt::Use(p.string()?)),
            },
            "show" => match p.ident() {
                Some(what) => out.push(ShellStmt::Show(what)),
                None => return p.err("expected `dbs` or `collections` after `show`"),
            },
            "db" => out.push(ShellStmt::Call(parse_chain(&mut p)?)),
            "await" | "return" => continue,
            _ => {
                p.i = save;
                return p.err("statements must start with `db.`");
            }
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn json(b: Bson) -> Value {
        b.into_relaxed_extjson()
    }

    #[test]
    fn relaxed_parser_handles_js_style_input() {
        let v = parse_relaxed("{ name: 'Ann', 'age': 30, tags: [\"a\", b_c,], nested: {x: -1.5e2}, // c\n ok: true, n: null }");
        // `b_c` is an unknown identifier, so that must fail
        assert!(v.is_err());
        let v = parse_relaxed("{ name: 'Ann', 'age': 30, tags: [\"a\", 'b',], nested: {x: -1.5e2}, /* c */ ok: true, n: null }").unwrap();
        assert_eq!(
            json(v),
            serde_json::json!({"name": "Ann", "age": 30, "tags": ["a", "b"], "nested": {"x": -150.0}, "ok": true, "n": null})
        );
    }

    #[test]
    fn relaxed_parser_constructors() {
        let v = parse_relaxed(r#"{_id: ObjectId("507f1f77bcf86cd799439011"), at: ISODate("2020-01-02T03:04:05Z"), big: NumberLong("9007199254740993"), d: NumberDecimal("1.5"), r: /ab+c/i, small: NumberInt(3)}"#).unwrap();
        let j = json(v);
        assert_eq!(j["_id"], serde_json::json!({"$oid": "507f1f77bcf86cd799439011"}));
        assert_eq!(j["at"], serde_json::json!({"$date": "2020-01-02T03:04:05Z"}));
        assert_eq!(j["big"], serde_json::json!(9007199254740993i64));
        assert_eq!(j["d"], serde_json::json!({"$numberDecimal": "1.5"}));
        assert_eq!(j["r"], serde_json::json!({"$regularExpression": {"pattern": "ab+c", "options": "i"}}));
        assert_eq!(j["small"], serde_json::json!(3));
    }

    #[test]
    fn relaxed_parser_extended_json_and_dates() {
        let v = parse_relaxed(r#"{"a": {"$oid": "507f1f77bcf86cd799439011"}, "b": {"$gt": 3}, "c": new Date("2021-05-06"), "d": ISODate("2021-05-06T10:00:00")}"#).unwrap();
        let d = match v { Bson::Document(d) => d, _ => panic!() };
        assert!(matches!(d.get("a"), Some(Bson::ObjectId(_))));
        assert!(matches!(d.get("b"), Some(Bson::Document(_))));
        assert_eq!(json(d.get("c").unwrap().clone()), serde_json::json!({"$date": "2021-05-06T00:00:00Z"}));
        assert_eq!(json(d.get("d").unwrap().clone()), serde_json::json!({"$date": "2021-05-06T10:00:00Z"}));
    }

    #[test]
    fn relaxed_parser_preserves_key_order_and_strings() {
        let d = parse_document(r#"{find: "users", filter: {}, "limit": 5}"#).unwrap();
        assert_eq!(d.keys().collect::<Vec<_>>(), vec!["find", "filter", "limit"]);
        let s = parse_relaxed(r#""a\né\"b""#).unwrap();
        assert_eq!(s, Bson::String("a\né\"b".into()));
    }

    #[test]
    fn relaxed_parser_errors_are_located() {
        let e = parse_relaxed("{a: }").unwrap_err().to_string();
        assert!(e.contains("line 1"), "{e}");
        assert!(parse_relaxed("{a: 1} x").is_err());
        assert!(parse_relaxed("{a: ObjectId('zz')}").is_err());
    }

    #[test]
    fn shell_parser_basic() {
        let stmts = parse_shell("db.users.find({age: {$gt: 21}}).sort({name: 1}).limit(5)").unwrap();
        assert_eq!(stmts.len(), 1);
        let ShellStmt::Call(c) = &stmts[0] else { panic!() };
        assert_eq!(c.collection.as_deref(), Some("users"));
        assert_eq!(c.method, "find");
        assert_eq!(c.chain.len(), 2);
        assert_eq!(c.chain[1].0, "limit");
        assert_eq!(c.chain[1].1, vec![Bson::Int32(5)]);
    }

    #[test]
    fn shell_parser_variants() {
        let stmts = parse_shell(
            "use shop; db.getCollection('order-items').countDocuments({}); db.getSiblingDB('x').a.b.find()\n db.getCollectionNames()\nshow collections",
        )
        .unwrap();
        assert_eq!(stmts.len(), 5);
        assert!(matches!(&stmts[0], ShellStmt::Use(d) if d == "shop"));
        let ShellStmt::Call(c) = &stmts[1] else { panic!() };
        assert_eq!(c.collection.as_deref(), Some("order-items"));
        assert_eq!(c.method, "countDocuments");
        let ShellStmt::Call(c) = &stmts[2] else { panic!() };
        assert_eq!(c.db.as_deref(), Some("x"));
        assert_eq!(c.collection.as_deref(), Some("a.b"));
        let ShellStmt::Call(c) = &stmts[3] else { panic!() };
        assert!(c.collection.is_none());
        assert_eq!(c.method, "getCollectionNames");
        assert!(matches!(&stmts[4], ShellStmt::Show(s) if s == "collections"));
    }

    #[test]
    fn shell_parser_multiline_chain_and_errors() {
        let stmts = parse_shell("db.t.aggregate([\n {$match: {a: 1}},\n {$group: {_id: '$b', n: {$sum: 1}}}\n])\n  .toArray()").unwrap();
        let ShellStmt::Call(c) = &stmts[0] else { panic!() };
        assert_eq!(c.method, "aggregate");
        assert_eq!(c.chain[0].0, "toArray");
        assert!(parse_shell("select * from x").is_err());
        assert!(parse_shell("db.users").is_err());
    }

    #[test]
    fn regex_escaping() {
        assert_eq!(regex_escape("a.b*c(d)[e]{f}|g^h$i\\j+k?"), "a\\.b\\*c\\(d\\)\\[e\\]\\{f\\}\\|g\\^h\\$i\\\\j\\+k\\?");
    }

    fn f(column: &str, op: FilterOp, value: Option<Value>) -> Filter {
        Filter { column: column.into(), op, value }
    }

    #[test]
    fn filter_building() {
        let d = build_filter(&[f("name", FilterOp::Contains, Some("a.b".into()))]).unwrap();
        assert_eq!(json(Bson::Document(d)), serde_json::json!({"name": {"$regex": "a\\.b", "$options": "i"}}));

        let d = build_filter(&[f("age", FilterOp::Gte, Some("21".into())), f("x", FilterOp::IsNull, None)]).unwrap();
        assert_eq!(json(Bson::Document(d)), serde_json::json!({"$and": [{"age": {"$gte": 21}}, {"x": null}]}));

        let d = build_filter(&[f("_id", FilterOp::Eq, Some("507f1f77bcf86cd799439011".into()))]).unwrap();
        let s = json(Bson::Document(d)).to_string();
        assert!(s.contains("$in") && s.contains("$oid"), "{s}");

        let d = build_filter(&[f("tag", FilterOp::Eq, Some("hello".into()))]).unwrap();
        assert_eq!(json(Bson::Document(d)), serde_json::json!({"tag": "hello"}));

        let d = build_filter(&[f("n", FilterOp::In, Some("1, 2".into()))]).unwrap();
        assert!(json(Bson::Document(d)).to_string().contains("$in"));

        let d = build_filter(&[f("", FilterOp::Raw, Some("{status: 'a', n: {$lt: 3}}".into()))]).unwrap();
        assert_eq!(json(Bson::Document(d)), serde_json::json!({"status": "a", "n": {"$lt": 3}}));

        let d = build_filter(&[Filter { column: String::new(), op: FilterOp::Raw, value: Some(serde_json::json!({"n": {"$gt": 1}})) }]).unwrap();
        assert_eq!(json(Bson::Document(d)), serde_json::json!({"n": {"$gt": 1}}));
        assert!(build_filter(&[]).unwrap().is_empty());
        assert!(build_filter(&[f("", FilterOp::Raw, Some("not json".into()))]).is_err());
    }

    #[test]
    fn rows_are_ordered_id_first_then_frequency() {
        let docs = vec![
            doc! {"b": 1, "_id": 1, "a": "x"},
            doc! {"_id": 2, "a": "y", "c": Bson::Null},
            doc! {"_id": 3, "a": 5},
        ];
        let r = docs_to_result(&docs, false, Instant::now());
        let names: Vec<_> = r.columns.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, vec!["_id", "a", "b", "c"]);
        assert_eq!(r.columns[1].data_type, "string|int");
        assert_eq!(r.rows[2][2], Value::Null);
        assert_eq!(r.rows[0][1], serde_json::json!("x"));

        let cols = infer_columns(&docs);
        assert!(cols[0].is_primary_key && !cols[0].nullable);
        assert!(cols[2].nullable); // b missing in some docs
        assert!(cols[3].nullable);
    }

    #[test]
    fn shell_rendering() {
        let v = serde_json::json!({"_id": {"$oid": "507f1f77bcf86cd799439011"}, "when": {"$date": "2020-01-01T00:00:00Z"}, "n": 1, "weird key": [1, "a"]});
        let s = shell_value(&v);
        assert!(s.contains("_id: ObjectId(\"507f1f77bcf86cd799439011\")"), "{s}");
        assert!(s.contains("ISODate(\"2020-01-01T00:00:00Z\")"), "{s}");
        assert!(s.contains("\"weird key\": [1, \"a\"]"), "{s}");
        assert_eq!(shell_collection("users"), "db.users");
        assert_eq!(shell_collection("order-items"), "db.getCollection(\"order-items\")");
    }

    #[test]
    fn human_formats() {
        assert_eq!(human_count(12_345), "12.3k");
        assert_eq!(human_count(2_000), "2k");
        assert_eq!(human_count(999), "999");
        assert_eq!(human_bytes(1536), "1.5 KB");
    }

    /// Needs a server: `KALEIDB_TEST_MONGO=mongodb://localhost:27017 cargo test -p kaleidb-core mongo -- --ignored`
    #[tokio::test]
    #[ignore]
    async fn integration_roundtrip() {
        let url = std::env::var("KALEIDB_TEST_MONGO").unwrap_or_else(|_| "mongodb://localhost:27017".into());
        let mut cfg = test_cfg();
        cfg.options.insert("url".into(), url);
        let d = MongoDriver::connect(&cfg, None).await.unwrap();
        assert!(d.ping().await.unwrap().ok);
        let opts = ExecOptions { query_id: "q".into(), limit: 100, confirmed_destructive: true, context: Some("kaleidb_it".into()) };
        d.execute("db.items.drop()", &opts).await.ok();
        d.execute("db.items.insertMany([{n: 1, name: 'a'}, {n: 2, name: 'b'}, {n: 3}])", &opts).await.unwrap();
        let r = d.execute("db.items.find({n: {$gte: 2}}).sort({n: -1})", &opts).await.unwrap();
        assert_eq!(r[0].rows.len(), 2);
        let r = d.execute(r#"{"find": "items", "filter": {"n": 1}}"#, &opts).await.unwrap();
        assert_eq!(r[0].rows.len(), 1);
        let path = vec!["kaleidb_it".to_string(), "items".to_string()];
        let b = d
            .fetch_rows(&path, &BrowseRequest { offset: 0, limit: 10, sort: vec![], filters: vec![f("name", FilterOp::Contains, Some("A".into()))] })
            .await
            .unwrap();
        assert_eq!(b.total_rows, Some(1));
        let info = d.describe(&path).await.unwrap();
        assert_eq!(info.columns[0].name, "_id");
        let id = b.result.rows[0][0].clone();
        let mut key = Record::new();
        key.insert("_id".into(), id);
        let mut set = Record::new();
        set.insert("name".into(), "z".into());
        let applied = d.apply_changes(&path, &[RowChange::Update { key, set }], false).await.unwrap();
        assert_eq!(applied.applied, 1);
        d.execute("db.items.drop()", &opts).await.unwrap();
    }

    fn test_cfg() -> ConnectionConfig {
        ConnectionConfig {
            id: "t".into(),
            name: "t".into(),
            kind: DbKind::Mongodb,
            env: EnvTag::Local,
            color: None,
            host: None,
            port: None,
            user: None,
            database: None,
            file: None,
            ssl: false,
            ssh: None,
            read_only: false,
            ai_access: AiAccess::Off,
            options: Default::default(),
            folder: None,
            created_at: None,
            last_used_at: None,
        }
    }
}
