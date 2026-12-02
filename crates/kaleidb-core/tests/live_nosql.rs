//! Live tests for the NoSQL / vector drivers, driven through `Manager` like the desktop app.
//! Run with the test servers up:
//!   source scripts/testdb/env.sh; cargo test -p kaleidb-core --test live_nosql -- --ignored --test-threads=2
#![allow(dead_code)]
use kaleidb_core::error::Error;
use kaleidb_core::model::*;
use kaleidb_core::{Manager, Source, Store};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;

// ---------------------------------------------------------------------------------------------
// Harness
// ---------------------------------------------------------------------------------------------

struct Env {
    m: Arc<Manager>,
    id: String,
    dir: PathBuf,
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn env_url(var: &str) -> url::Url {
    let s = std::env::var(var).unwrap_or_else(|_| panic!("{var} not set; source scripts/testdb/env.sh"));
    url::Url::parse(&s).unwrap()
}

async fn setup(kind: DbKind, var: &str, read_only: bool, ai: AiAccess, options: &[(&str, &str)]) -> Env {
    let u = env_url(var);
    let dir = std::env::temp_dir().join(format!("kaleidb-live-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let store = Store::open(dir.clone()).await.unwrap();
    let m = Manager::open(store).await.unwrap();
    let id = uuid::Uuid::new_v4().to_string();
    let cfg = ConnectionConfig {
        id: id.clone(),
        name: format!("live-{kind:?}"),
        kind,
        env: EnvTag::Local,
        color: None,
        host: u.host_str().map(str::to_string),
        port: u.port(),
        user: None,
        database: None,
        file: None,
        ssl: false,
        ssh: None,
        read_only,
        ai_access: ai,
        options: options.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
        folder: None,
        created_at: None,
        last_used_at: None,
    };
    m.save_connection(cfg, None).await.unwrap();
    let r = m.connect(&id).await.unwrap();
    assert!(r.ok, "connect failed: {:?}", r.error);
    Env { m, id, dir }
}

async fn mongo() -> Env {
    setup(DbKind::Mongodb, "KALEIDB_TEST_MONGO", false, AiAccess::Write, &[]).await
}
async fn redis() -> Env {
    setup(DbKind::Redis, "KALEIDB_TEST_REDIS", false, AiAccess::Write, &[]).await
}
async fn qdrant() -> Env {
    setup(DbKind::Qdrant, "KALEIDB_TEST_QDRANT", false, AiAccess::Write, &[]).await
}
async fn chroma() -> Env {
    setup(DbKind::Chroma, "KALEIDB_TEST_CHROMA", false, AiAccess::Write, &[]).await
}

fn p(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|s| s.to_string()).collect()
}

fn eo(ctx: Option<&str>) -> ExecOptions {
    ExecOptions { query_id: String::new(), limit: 1000, confirmed_destructive: false, context: ctx.map(str::to_string) }
}
fn eo_confirmed(ctx: Option<&str>) -> ExecOptions {
    ExecOptions { confirmed_destructive: true, ..eo(ctx) }
}

fn req(offset: u64, limit: u64) -> BrowseRequest {
    BrowseRequest { offset, limit, sort: vec![], filters: vec![] }
}
fn flt(column: &str, op: FilterOp, value: Value) -> Filter {
    Filter { column: column.into(), op, value: Some(value) }
}
fn rec(v: Value) -> Record {
    v.as_object().unwrap().iter().map(|(k, v)| (k.clone(), v.clone())).collect()
}

fn ci(r: &QueryResult, name: &str) -> usize {
    r.columns.iter().position(|c| c.name == name).unwrap_or_else(|| panic!("no column {name} in {:?}", r.columns.iter().map(|c| &c.name).collect::<Vec<_>>()))
}
fn cell(r: &QueryResult, row: usize, name: &str) -> Value {
    r.rows[row][ci(r, name)].clone()
}
fn col_values(r: &QueryResult, name: &str) -> Vec<Value> {
    let i = ci(r, name);
    r.rows.iter().map(|row| row[i].clone()).collect()
}

async fn run(e: &Env, q: &str, ctx: Option<&str>) -> Vec<QueryResult> {
    e.m.execute(&e.id, q, eo(ctx), Source::User).await.unwrap_or_else(|err| panic!("`{q}` failed: {err}"))
}
async fn run1(e: &Env, q: &str, ctx: Option<&str>) -> QueryResult {
    run(e, q, ctx).await.remove(0)
}
async fn run_ok(e: &Env, q: &str, ctx: Option<&str>) -> Vec<QueryResult> {
    e.m.execute(&e.id, q, eo_confirmed(ctx), Source::User).await.unwrap_or_else(|err| panic!("`{q}` failed: {err}"))
}
async fn run_err(e: &Env, q: &str, ctx: Option<&str>) -> Error {
    e.m.execute(&e.id, q, eo(ctx), Source::User).await.expect_err(&format!("`{q}` should fail"))
}

async fn browse(e: &Env, path: &[&str], r: BrowseRequest) -> BrowseResult {
    let d = e.m.driver(&e.id).await.unwrap();
    d.fetch_rows(&p(path), &r).await.unwrap_or_else(|err| panic!("fetch_rows {path:?} failed: {err}"))
}

async fn history_len(e: &Env) -> usize {
    e.m.store.list_history(Some(&e.id), None, 1000).await.unwrap().len()
}

const MONGO_SCRATCH: &str = "kdbtest";

// ---------------------------------------------------------------------------------------------
// MongoDB
// ---------------------------------------------------------------------------------------------

#[tokio::test]
#[ignore]
async fn mongo_ping_and_tree() {
    let e = mongo().await;
    let d = e.m.driver(&e.id).await.unwrap();
    let t = d.ping().await.unwrap();
    assert!(t.ok && t.server_version.is_some());
    let dbs = d.list_children(&[]).await.unwrap();
    let app = dbs.iter().find(|n| n.name == "app").expect("db app");
    assert_eq!(app.kind, NodeKind::Database);
    assert_eq!(app.path, p(&["app"]));
    assert!(app.has_children);
    let colls = d.list_children(&p(&["app"])).await.unwrap();
    let names: Vec<_> = colls.iter().map(|n| n.name.as_str()).collect();
    assert_eq!(names, ["events", "users"]);
    let users = colls.iter().find(|n| n.name == "users").unwrap();
    assert_eq!(users.kind, NodeKind::Collection);
    assert_eq!(users.path, p(&["app", "users"]));
    assert!(!users.has_children);
    assert_eq!(users.detail.as_deref(), Some("60"));
    assert_eq!(colls.iter().find(|n| n.name == "events").unwrap().detail.as_deref(), Some("120"));
    assert!(d.list_children(&p(&["app", "users"])).await.unwrap().is_empty());
}

#[tokio::test]
#[ignore]
async fn mongo_describe_infers_fields_types_indexes() {
    let e = mongo().await;
    let d = e.m.driver(&e.id).await.unwrap();
    let t = d.describe(&p(&["app", "users"])).await.unwrap();
    assert_eq!(t.kind, NodeKind::Collection);
    assert_eq!(t.columns[0].name, "_id");
    assert!(t.columns[0].is_primary_key);
    assert_eq!(t.columns[0].data_type, "objectId");
    assert_eq!(t.primary_key, ["_id"]);
    let get = |n: &str| t.columns.iter().find(|c| c.name == n).unwrap_or_else(|| panic!("column {n}"));
    assert_eq!(get("email").data_type, "string");
    assert!(!get("email").nullable);
    assert_eq!(get("age").data_type, "int");
    assert_eq!(get("active").data_type, "bool");
    assert_eq!(get("tags").data_type, "array");
    assert_eq!(get("profile").data_type, "object");
    assert_eq!(get("balance").data_type, "decimal");
    assert_eq!(get("bigCounter").data_type, "long");
    assert_eq!(get("createdAt").data_type, "date");
    // lastSeen is null for every 5th user
    assert!(get("lastSeen").nullable);
    assert!(get("lastSeen").data_type.contains("date"), "{}", get("lastSeen").data_type);
    assert_eq!(t.row_estimate, Some(60));
    let ix: Vec<_> = t.indexes.iter().map(|i| (i.name.as_str(), i.unique, i.primary)).collect();
    assert!(ix.contains(&("_id_", true, true)), "{ix:?}");
    assert!(ix.contains(&("email_1", true, false)), "{ix:?}");
    assert_eq!(t.indexes.iter().find(|i| i.name == "email_1").unwrap().columns, ["email"]);
    let ev = d.describe(&p(&["app", "events"])).await.unwrap();
    let evix = ev.indexes.iter().find(|i| i.name == "userId_1_ts_-1").expect("compound index");
    assert_eq!(evix.columns, ["userId", "ts"]);
    assert!(!evix.unique);
    // payload differs per event type -> object
    assert_eq!(ev.columns.iter().find(|c| c.name == "payload").unwrap().data_type, "object");

    let schema = d.describe_schema(&p(&["app"])).await.unwrap();
    let names: Vec<_> = schema.iter().map(|t| t.path[1].as_str()).collect();
    assert_eq!(names, ["events", "users"]);
}

#[tokio::test]
#[ignore]
async fn mongo_fetch_rows_convention_and_rendering() {
    let e = mongo().await;
    let r = browse(&e, &["app", "users"], BrowseRequest { offset: 0, limit: 5, sort: vec![Sort { column: "createdAt".into(), dir: SortDir::Asc }], filters: vec![] }).await;
    assert_eq!(r.total_rows, Some(60));
    assert_eq!(r.result.rows.len(), 5);
    assert!(r.result.truncated);
    assert_eq!(r.result.columns[0].name, "_id");
    for row in &r.result.rows {
        assert_eq!(row.len(), r.result.columns.len(), "one cell per column");
    }
    let row0 = &r.result;
    let oid = cell(row0, 0, "_id");
    assert!(oid["$oid"].as_str().map(|s| s.len() == 24).unwrap_or(false), "{oid}");
    assert_eq!(cell(row0, 0, "email"), json!("user1@example.test"));
    // nested docs / arrays stay nested JSON
    assert_eq!(cell(row0, 0, "tags"), json!(["t1", "r1"]));
    assert_eq!(cell(row0, 0, "profile")["plan"], json!("free"));
    assert_eq!(cell(row0, 0, "profile")["prefs"]["notify"]["email"], json!(true));
    assert_eq!(cell(row0, 0, "addresses")[0]["kind"], json!("home"));
    // Decimal128
    let bal = cell(row0, 0, "balance");
    assert_eq!(bal, json!({"$numberDecimal": "13.37"}));
    // dates
    let created = cell(row0, 0, "createdAt");
    assert_eq!(created["$date"], json!("2024-01-02T00:00:00Z"), "{created}");
    // Long > 2^53 must not lose precision in a JS client
    let big = cell(row0, 0, "bigCounter");
    assert_eq!(big, json!({"$numberLong": "9007199254740993"}), "{big}");
    // null stays null; missing fields -> null (user6 is not null lastSeen; user5 is)
    let all = browse(&e, &["app", "users"], BrowseRequest { offset: 0, limit: 100, sort: vec![], filters: vec![flt("email", FilterOp::Eq, json!("user5@example.test"))] }).await;
    assert_eq!(cell(&all.result, 0, "lastSeen"), Value::Null);
    // missing -> null: events with type login have payload.path, but top-level keys differ for ad-hoc docs
}

#[tokio::test]
#[ignore]
async fn mongo_fetch_rows_missing_fields_are_null() {
    let e = mongo().await;
    let c = "missing_fields";
    run_ok(&e, &format!("db.{c}.drop()"), Some(MONGO_SCRATCH)).await;
    run(&e, &format!(r#"db.{c}.insertMany([{{a: 1}}, {{b: "x"}}, {{a: 2, b: "y", c: [1,2]}}])"#), Some(MONGO_SCRATCH)).await;
    let r = browse(&e, &[MONGO_SCRATCH, c], req(0, 10)).await;
    assert_eq!(r.total_rows, Some(3));
    assert_eq!(r.result.columns.iter().map(|c| c.name.as_str()).collect::<Vec<_>>()[0], "_id");
    let a = col_values(&r.result, "a");
    assert_eq!(a, vec![json!(1), Value::Null, json!(2)]);
    let b = col_values(&r.result, "b");
    assert_eq!(b, vec![Value::Null, json!("x"), json!("y")]);
    let cc = col_values(&r.result, "c");
    assert_eq!(cc, vec![Value::Null, Value::Null, json!([1, 2])]);
    assert!(!r.result.truncated);
    run_ok(&e, &format!("db.{c}.drop()"), Some(MONGO_SCRATCH)).await;
}

#[tokio::test]
#[ignore]
async fn mongo_fetch_rows_paging_and_sort() {
    let e = mongo().await;
    let mut seen = Vec::new();
    for off in (0..60).step_by(25) {
        let r = browse(&e, &["app", "users"], BrowseRequest { offset: off, limit: 25, sort: vec![Sort { column: "age".into(), dir: SortDir::Desc }, Sort { column: "email".into(), dir: SortDir::Asc }], filters: vec![] }).await;
        assert_eq!(r.total_rows, Some(60));
        assert_eq!(r.result.truncated, off + (r.result.rows.len() as u64) < 60);
        seen.extend(col_values(&r.result, "email").into_iter().map(|v| v.as_str().unwrap().to_string()));
        let ages = col_values(&r.result, "age");
        let mut sorted = ages.clone();
        sorted.sort_by_key(|v| std::cmp::Reverse(v.as_i64().unwrap()));
        assert_eq!(ages, sorted);
    }
    assert_eq!(seen.len(), 60);
    let mut u = seen.clone();
    u.sort();
    u.dedup();
    assert_eq!(u.len(), 60, "pages must not overlap");
    // last page is short and not truncated
    let r = browse(&e, &["app", "users"], req(55, 25)).await;
    assert_eq!(r.result.rows.len(), 5);
    assert!(!r.result.truncated);
    // offset beyond the end
    let r = browse(&e, &["app", "users"], req(500, 25)).await;
    assert!(r.result.rows.is_empty());
    // sort asc on a numeric
    let r = browse(&e, &["app", "events"], BrowseRequest { offset: 0, limit: 3, sort: vec![Sort { column: "ts".into(), dir: SortDir::Desc }], filters: vec![] }).await;
    let ts = col_values(&r.result, "ts");
    assert!(ts[0]["$date"].as_str().unwrap() > ts[1]["$date"].as_str().unwrap());
}

#[tokio::test]
#[ignore]
async fn mongo_fetch_rows_every_filter_op() {
    let e = mongo().await;
    let n = |filters: Vec<Filter>| {
        let e = &e;
        async move { browse(e, &["app", "users"], BrowseRequest { offset: 0, limit: 100, sort: vec![], filters }).await.total_rows.unwrap() }
    };
    // users 1..=60: active = i%3 != 0 -> 40 active, 20 inactive
    assert_eq!(n(vec![flt("active", FilterOp::Eq, json!(true))]).await, 40);
    assert_eq!(n(vec![flt("active", FilterOp::Eq, json!("false"))]).await, 20);
    assert_eq!(n(vec![flt("active", FilterOp::Neq, json!(true))]).await, 20);
    assert_eq!(n(vec![flt("name", FilterOp::Eq, json!("User 7"))]).await, 1);
    // typed text from the UI: "30" matches numeric age
    let eq30 = n(vec![flt("age", FilterOp::Eq, json!("30"))]).await;
    assert_eq!(eq30, n(vec![flt("age", FilterOp::Eq, json!(30))]).await);
    assert!(eq30 > 0);
    let gt = n(vec![flt("age", FilterOp::Gt, json!("50"))]).await;
    let gte = n(vec![flt("age", FilterOp::Gte, json!(50))]).await;
    let lt = n(vec![flt("age", FilterOp::Lt, json!(50))]).await;
    let lte = n(vec![flt("age", FilterOp::Lte, json!(50))]).await;
    let eq50 = n(vec![flt("age", FilterOp::Eq, json!(50))]).await;
    assert_eq!(gt + lte, 60);
    assert_eq!(lt + gte, 60);
    assert_eq!(gte - gt, eq50);
    assert_eq!(lte - lt, eq50);
    // text ops (case-insensitive, regex chars escaped)
    assert_eq!(n(vec![flt("email", FilterOp::Contains, json!("USER1"))]).await, 11); // user1, user10..19
    assert_eq!(n(vec![flt("email", FilterOp::StartsWith, json!("user5@"))]).await, 1);
    assert_eq!(n(vec![flt("email", FilterOp::EndsWith, json!("@example.test"))]).await, 60);
    assert_eq!(n(vec![flt("email", FilterOp::Contains, json!("."))]).await, 60);
    assert_eq!(n(vec![flt("email", FilterOp::Contains, json!(".*"))]).await, 0);
    assert_eq!(n(vec![flt("email", FilterOp::Contains, json!("("))]).await, 0);
    // null handling: lastSeen is null for every 5th -> 12
    assert_eq!(n(vec![flt("lastSeen", FilterOp::IsNull, Value::Null)]).await, 12);
    assert_eq!(n(vec![Filter { column: "lastSeen".into(), op: FilterOp::NotNull, value: None }]).await, 48);
    assert_eq!(n(vec![Filter { column: "nonexistent".into(), op: FilterOp::IsNull, value: None }]).await, 60);
    // In: array and comma list
    assert_eq!(n(vec![flt("name", FilterOp::In, json!(["User 1", "User 2", "nobody"]))]).await, 2);
    assert_eq!(n(vec![flt("name", FilterOp::In, json!("User 1, User 2,User 3"))]).await, 3);
    assert_eq!(n(vec![flt("age", FilterOp::In, json!("20,27"))]).await, n(vec![flt("age", FilterOp::Eq, json!(20))]).await + n(vec![flt("age", FilterOp::Eq, json!(27))]).await);
    // multiple filters are ANDed
    assert_eq!(n(vec![flt("active", FilterOp::Eq, json!(true)), flt("age", FilterOp::Gte, json!(50))]).await,
        n(vec![flt("active", FilterOp::Eq, json!(true)), flt("age", FilterOp::Gte, json!(50))]).await);
    assert!(n(vec![flt("active", FilterOp::Eq, json!(true)), flt("age", FilterOp::Gte, json!(50))]).await < gte);
    // nested paths
    assert_eq!(n(vec![flt("profile.plan", FilterOp::Eq, json!("pro"))]).await, 20);
    assert_eq!(n(vec![flt("profile.prefs.notify.sms", FilterOp::Eq, json!(true))]).await, 15);
    // array element equality
    assert_eq!(n(vec![flt("tags", FilterOp::Eq, json!("t0"))]).await, 15);
    // _id as typed hex string
    let first = browse(&e, &["app", "users"], req(0, 1)).await;
    let oid = cell(&first.result, 0, "_id")["$oid"].as_str().unwrap().to_string();
    assert_eq!(n(vec![flt("_id", FilterOp::Eq, json!(oid))]).await, 1);
    assert_eq!(n(vec![flt("_id", FilterOp::Eq, json!({"$oid": oid}))]).await, 1);
    assert_eq!(n(vec![flt("_id", FilterOp::Neq, json!(oid))]).await, 59);
    // Raw: JSON object, as the UI sends it
    assert_eq!(n(vec![flt("", FilterOp::Raw, json!({"age": {"$gte": 50}, "active": true}))]).await,
        n(vec![flt("active", FilterOp::Eq, json!(true)), flt("age", FilterOp::Gte, json!(50))]).await);
    assert_eq!(n(vec![flt("", FilterOp::Raw, json!({"profile.plan": "pro"}))]).await, 20);
    assert_eq!(n(vec![flt("", FilterOp::Raw, json!({"$or": [{"name": "User 1"}, {"name": "User 2"}]}))]).await, 2);
    assert_eq!(n(vec![flt("", FilterOp::Raw, json!({"createdAt": {"$gte": {"$date": "2024-02-01T00:00:00Z"}}}))]).await, 30);
    // Raw as text and as null / empty
    assert_eq!(n(vec![flt("", FilterOp::Raw, json!("{name: 'User 3'}"))]).await, 1);
    assert_eq!(n(vec![Filter { column: "".into(), op: FilterOp::Raw, value: None }]).await, 60);
    assert_eq!(n(vec![flt("", FilterOp::Raw, json!({}))]).await, 60);
    // raw + typed
    assert_eq!(n(vec![flt("", FilterOp::Raw, json!({"profile.plan": "pro"})), flt("active", FilterOp::Eq, json!(false))]).await, 20);
    // bad raw surfaces an error rather than panicking
    let d = e.m.driver(&e.id).await.unwrap();
    assert!(d.fetch_rows(&p(&["app", "users"]), &BrowseRequest { offset: 0, limit: 5, sort: vec![], filters: vec![flt("", FilterOp::Raw, json!("{{{"))] }).await.is_err());
    assert!(d.fetch_rows(&p(&["app"]), &req(0, 5)).await.is_err());
}

#[tokio::test]
#[ignore]
async fn mongo_extended_json_roundtrip_through_apply_changes() {
    let e = mongo().await;
    let c = "ext_json";
    run_ok(&e, &format!("db.{c}.drop()"), Some(MONGO_SCRATCH)).await;
    let path = p(&[MONGO_SCRATCH, c]);
    let oid = "65a1b2c3d4e5f60718293a4b";
    let insert = RowChange::Insert { values: rec(json!({
        "_id": {"$oid": oid},
        "when": {"$date": "2025-03-04T05:06:07.123Z"},
        "price": {"$numberDecimal": "19.99"},
        "big": {"$numberLong": "9007199254740993"},
        "small": 7,
        "nested": {"a": [1, {"b": null}]},
        "name": "Ada"
    })) };
    let dry = e.m.apply_changes(&e.id, &path, &[insert.clone()], true, Source::User).await.unwrap();
    assert_eq!(dry.applied, 0);
    assert_eq!(dry.statements.len(), 1);
    assert!(dry.statements[0].starts_with("db.ext_json.insertOne({"), "{}", dry.statements[0]);
    assert!(dry.statements[0].contains(&format!("_id: ObjectId(\"{oid}\")")), "{}", dry.statements[0]);
    assert!(dry.statements[0].contains("ISODate(\"2025-03-04T05:06:07.123Z\")"), "{}", dry.statements[0]);
    assert!(dry.statements[0].contains("NumberDecimal(\"19.99\")"));
    assert!(dry.statements[0].contains("NumberLong(\"9007199254740993\")"));
    assert_eq!(browse(&e, &[MONGO_SCRATCH, c], req(0, 5)).await.total_rows, Some(0), "dry run must not write");
    let res = e.m.apply_changes(&e.id, &path, &[insert], false, Source::User).await.unwrap();
    assert_eq!(res.applied, 1);

    let r = browse(&e, &[MONGO_SCRATCH, c], req(0, 5)).await;
    assert_eq!(cell(&r.result, 0, "_id"), json!({"$oid": oid}));
    assert_eq!(cell(&r.result, 0, "when"), json!({"$date": "2025-03-04T05:06:07.123Z"}));
    assert_eq!(cell(&r.result, 0, "price"), json!({"$numberDecimal": "19.99"}));
    assert_eq!(cell(&r.result, 0, "big"), json!({"$numberLong": "9007199254740993"}));
    assert_eq!(cell(&r.result, 0, "nested"), json!({"a": [1, {"b": null}]}));
    let ty: Vec<_> = r.result.columns.iter().map(|c| (c.name.as_str(), c.data_type.as_str())).collect();
    assert!(ty.contains(&("_id", "objectId")) && ty.contains(&("when", "date")) && ty.contains(&("price", "decimal")) && ty.contains(&("big", "long")) && ty.contains(&("small", "int")), "{ty:?}");

    // update by _id exactly as the grid sends it (the cell value of the _id column)
    let key = rec(json!({"_id": cell(&r.result, 0, "_id")}));
    let upd = RowChange::Update { key: key.clone(), set: rec(json!({"name": "Grace", "small": 8, "when": {"$date": "2030-01-01T00:00:00Z"}})) };
    let dry = e.m.apply_changes(&e.id, &path, &[upd.clone()], true, Source::User).await.unwrap();
    assert_eq!(dry.statements.len(), 1);
    assert!(dry.statements[0].starts_with(&format!("db.ext_json.updateOne({{_id: ObjectId(\"{oid}\")}}, {{$set: {{")), "{}", dry.statements[0]);
    assert!(dry.statements[0].contains("name: \"Grace\""), "{}", dry.statements[0]);
    let res = e.m.apply_changes(&e.id, &path, &[upd], false, Source::User).await.unwrap();
    assert_eq!(res.applied, 1);
    let r = browse(&e, &[MONGO_SCRATCH, c], req(0, 5)).await;
    assert_eq!(cell(&r.result, 0, "name"), json!("Grace"));
    assert_eq!(cell(&r.result, 0, "small"), json!(8));
    assert_eq!(cell(&r.result, 0, "when"), json!({"$date": "2030-01-01T00:00:00Z"}));
    assert_eq!(cell(&r.result, 0, "big"), json!({"$numberLong": "9007199254740993"}), "untouched fields stay intact");

    // no-op update (same value) still counts as applied or at least doesn't fail
    let noop = RowChange::Update { key: key.clone(), set: rec(json!({"name": "Grace"})) };
    let res = e.m.apply_changes(&e.id, &path, &[noop], false, Source::User).await.unwrap();
    assert_eq!(res.applied, 1);
    // empty key is refused
    let bad = RowChange::Update { key: Record::new(), set: rec(json!({"x": 1})) };
    assert!(e.m.apply_changes(&e.id, &path, &[bad], false, Source::User).await.is_err());
    let bad = RowChange::Delete { key: Record::new() };
    assert!(e.m.apply_changes(&e.id, &path, &[bad], false, Source::User).await.is_err());

    // delete by _id
    let del = RowChange::Delete { key };
    let dry = e.m.apply_changes(&e.id, &path, &[del.clone()], true, Source::User).await.unwrap();
    assert_eq!(dry.statements, vec![format!("db.ext_json.deleteOne({{_id: ObjectId(\"{oid}\")}})")]);
    assert_eq!(browse(&e, &[MONGO_SCRATCH, c], req(0, 5)).await.total_rows, Some(1));
    let res = e.m.apply_changes(&e.id, &path, &[del], false, Source::User).await.unwrap();
    assert_eq!(res.applied, 1);
    assert_eq!(browse(&e, &[MONGO_SCRATCH, c], req(0, 5)).await.total_rows, Some(0));

    // string _id and numeric _id
    let ins = [
        RowChange::Insert { values: rec(json!({"_id": "abc", "v": 1})) },
        RowChange::Insert { values: rec(json!({"_id": 42, "v": 2})) },
    ];
    assert_eq!(e.m.apply_changes(&e.id, &path, &ins, false, Source::User).await.unwrap().applied, 2);
    let upd = [
        RowChange::Update { key: rec(json!({"_id": "abc"})), set: rec(json!({"v": 10})) },
        RowChange::Update { key: rec(json!({"_id": 42})), set: rec(json!({"v": 20})) },
    ];
    assert_eq!(e.m.apply_changes(&e.id, &path, &upd, false, Source::User).await.unwrap().applied, 2);
    let r = browse(&e, &[MONGO_SCRATCH, c], BrowseRequest { offset: 0, limit: 10, sort: vec![Sort { column: "v".into(), dir: SortDir::Asc }], filters: vec![] }).await;
    assert_eq!(col_values(&r.result, "v"), vec![json!(10), json!(20)]);
    run_ok(&e, &format!("db.{c}.drop()"), Some(MONGO_SCRATCH)).await;
}

#[tokio::test]
#[ignore]
async fn mongo_apply_changes_odd_collection_names_and_history() {
    let e = mongo().await;
    let c = "my coll-1";
    let path = p(&[MONGO_SCRATCH, c]);
    let before = history_len(&e).await;
    let r = e.m.apply_changes(&e.id, &path, &[RowChange::Insert { values: rec(json!({"x": 1})) }], false, Source::User).await.unwrap();
    assert_eq!(r.statements, vec![r#"db.getCollection("my coll-1").insertOne({x: 1})"#.to_string()]);
    assert_eq!(history_len(&e).await, before + 1);
    let dry = e.m.apply_changes(&e.id, &path, &[RowChange::Insert { values: rec(json!({"x": 2})) }], true, Source::User).await.unwrap();
    assert_eq!(dry.applied, 0);
    assert_eq!(history_len(&e).await, before + 1, "dry runs aren't recorded");
    e.m.driver(&e.id).await.unwrap().execute(&format!(r#"db.getCollection("{c}").drop()"#), &eo(Some(MONGO_SCRATCH))).await.unwrap();
}

#[tokio::test]
#[ignore]
async fn mongo_execute_shell_reads() {
    let e = mongo().await;
    let r = run1(&e, "db.users.find({active: true}).sort({age: -1, email: 1}).limit(5)", Some("app")).await;
    assert_eq!(r.rows.len(), 5);
    assert_eq!(r.columns[0].name, "_id");
    assert_eq!(r.statement.as_deref().map(|s| s.contains("find")), Some(true));
    let ages: Vec<i64> = col_values(&r, "age").iter().map(|v| v.as_i64().unwrap()).collect();
    assert!(ages.windows(2).all(|w| w[0] >= w[1]), "{ages:?}");
    // skip + projection
    let r = run1(&e, "db.users.find({}, {email: 1, _id: 0}).sort({email: 1}).skip(1).limit(2)", Some("app")).await;
    assert_eq!(r.columns.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["email"]);
    assert_eq!(col_values(&r, "email"), vec![json!("user11@example.test"), json!("user12@example.test")]);
    // findOne
    let r = run1(&e, "db.users.findOne({email: 'user7@example.test'})", Some("app")).await;
    assert_eq!(r.rows.len(), 1);
    assert_eq!(cell(&r, 0, "name"), json!("User 7"));
    // double-quoted, unquoted keys, comments, regex, ObjectId/ISODate helpers
    let r = run1(&e, r#"db.users.find({"email": /^user1\d@/}).sort({email:1}) // comment"#, Some("app")).await;
    assert_eq!(r.rows.len(), 10);
    let r = run1(&e, "db.users.find({createdAt: {$gte: ISODate('2024-02-29T00:00:00Z')}}).count()", Some("app")).await;
    assert_eq!(cell(&r, 0, "count"), json!(2));
    // countDocuments / estimated / distinct
    let r = run1(&e, "db.users.countDocuments({active: false})", Some("app")).await;
    assert_eq!(cell(&r, 0, "count"), json!(20));
    let r = run1(&e, "db.events.estimatedDocumentCount()", Some("app")).await;
    assert_eq!(cell(&r, 0, "count"), json!(120));
    let r = run1(&e, "db.events.distinct('type')", Some("app")).await;
    let mut types: Vec<_> = col_values(&r, "type").into_iter().map(|v| v.as_str().unwrap().to_string()).collect();
    types.sort();
    assert_eq!(types, ["login", "purchase", "view"]);
    let r = run1(&e, "db.events.distinct('type', {type: {$ne: 'view'}})", Some("app")).await;
    assert_eq!(r.rows.len(), 2);
    // aggregate with group/sort
    let r = run1(&e, "db.events.aggregate([{$group: {_id: '$type', n: {$sum: 1}}}, {$sort: {_id: 1}}])", Some("app")).await;
    assert_eq!(col_values(&r, "_id"), vec![json!("login"), json!("purchase"), json!("view")]);
    assert_eq!(col_values(&r, "n"), vec![json!(40), json!(40), json!(40)]);
    // aggregate with $lookup across collections and Decimal128 sum
    let r = run1(&e, "db.events.aggregate([{$match: {type: 'purchase'}}, {$group: {_id: null, total: {$sum: '$payload.amount'}, n: {$sum: 1}}}])", Some("app")).await;
    assert_eq!(cell(&r, 0, "n"), json!(40));
    assert!(cell(&r, 0, "total")["$numberDecimal"].is_string(), "{}", cell(&r, 0, "total"));
    // limit option truncates
    let r = e.m.execute(&e.id, "db.users.find({})", ExecOptions { limit: 7, ..eo(Some("app")) }, Source::User).await.unwrap().remove(0);
    assert_eq!(r.rows.len(), 7);
    assert!(r.truncated);
    // show / use / getCollectionNames, multiple statements
    let rs = run(&e, "use app; show collections; db.users.countDocuments({})", None).await;
    assert_eq!(rs.len(), 3);
    assert_eq!(col_values(&rs[1], "name"), vec![json!("events"), json!("users")]);
    assert_eq!(cell(&rs[2], 0, "count"), json!(60));
    let r = run1(&e, "show dbs", None).await;
    assert!(col_values(&r, "name").contains(&json!("app")));
    // getIndexes
    let r = run1(&e, "db.users.getIndexes()", Some("app")).await;
    assert!(col_values(&r, "name").contains(&json!("email_1")));
    // errors
    assert!(matches!(run_err(&e, "db.users.find({", Some("app")).await, Error::Query(_) | Error::Internal(_)));
    assert!(matches!(run_err(&e, "db.users.frobnicate()", Some("app")).await, Error::Unsupported(_)));
    assert!(matches!(run_err(&e, "   ", Some("app")).await, Error::Query(_)));
}

#[tokio::test]
#[ignore]
async fn mongo_execute_shell_writes_and_run_command() {
    let e = mongo().await;
    let ctx = Some(MONGO_SCRATCH);
    let c = "exec_writes";
    run_ok(&e, &format!("db.{c}.drop()"), ctx).await;
    let r = run1(&e, &format!("db.{c}.insertOne({{name: 'a', n: 1, tags: ['x'], at: ISODate('2025-01-01T00:00:00Z'), l: NumberLong('9007199254740993')}})"), ctx).await;
    assert_eq!(r.rows_affected, Some(1));
    assert_eq!(cell(&r, 0, "acknowledged"), json!(true));
    assert!(cell(&r, 0, "insertedId")["$oid"].is_string());
    let r = run1(&e, &format!("db.{c}.insertMany([{{name: 'b', n: 2}}, {{name: 'c', n: 3}}, {{name: 'd', n: 4}}])"), ctx).await;
    assert_eq!(r.rows_affected, Some(3));
    assert_eq!(cell(&r, 0, "insertedCount"), json!(3));
    let r = run1(&e, &format!("db.{c}.find({{name: 'a'}})"), ctx).await;
    assert_eq!(cell(&r, 0, "l"), json!({"$numberLong": "9007199254740993"}));
    assert_eq!(cell(&r, 0, "at"), json!({"$date": "2025-01-01T00:00:00Z"}));
    // updateMany $inc, updateOne $set, upsert
    let r = run1(&e, &format!("db.{c}.updateMany({{n: {{$gte: 2}}}}, {{$inc: {{n: 10}}}})"), ctx).await;
    assert_eq!(cell(&r, 0, "matchedCount"), json!(3));
    assert_eq!(cell(&r, 0, "modifiedCount"), json!(3));
    assert_eq!(r.rows_affected, Some(3));
    let r = run1(&e, &format!("db.{c}.updateOne({{name: 'zz'}}, {{$set: {{n: 99}}}}, {{upsert: true}})"), ctx).await;
    assert!(cell(&r, 0, "upsertedId")["$oid"].is_string());
    assert!(matches!(run_err(&e, &format!("db.{c}.updateOne({{name: 'a'}}, {{n: 5}})"), ctx).await, Error::Query(_)));
    let r = run1(&e, &format!("db.{c}.replaceOne({{name: 'a'}}, {{name: 'a2', n: 0}})"), ctx).await;
    assert_eq!(cell(&r, 0, "matchedCount"), json!(1));
    let r = run1(&e, &format!("db.{c}.countDocuments({{}})"), ctx).await;
    assert_eq!(cell(&r, 0, "count"), json!(5));
    // createIndex + getIndexes
    run(&e, &format!("db.{c}.createIndex({{name: 1}}, {{unique: true}})"), ctx).await;
    let r = run1(&e, &format!("db.{c}.getIndexes()"), ctx).await;
    assert!(col_values(&r, "name").contains(&json!("name_1")));
    // deleteOne
    let r = run1(&e, &format!("db.{c}.deleteOne({{name: 'a2'}})"), ctx).await;
    assert_eq!(r.rows_affected, Some(1));
    // aggregate $out is a write
    // JSON run_command: find, count, insert, update, delete
    let r = run1(&e, &format!(r#"{{"find": "{c}", "filter": {{"n": {{"$gt": 10}}}}, "sort": {{"n": 1}}, "limit": 2}}"#), ctx).await;
    assert_eq!(r.rows.len(), 2);
    assert_eq!(col_values(&r, "n"), vec![json!(12), json!(13)]);
    let r = run1(&e, &format!(r#"{{"count": "{c}"}}"#), ctx).await;
    assert_eq!(cell(&r, 0, "n"), json!(4));
    let r = run1(&e, &format!(r#"{{"insert": "{c}", "documents": [{{"name": "j1"}}]}}"#), ctx).await;
    assert_eq!(r.rows_affected, Some(1));
    let r = run1(&e, &format!(r#"{{"update": "{c}", "updates": [{{"q": {{"name": "j1"}}, "u": {{"$set": {{"n": 5}}}}}}]}}"#), ctx).await;
    assert_eq!(r.rows_affected, Some(1));
    let r = run1(&e, &format!(r#"{{"delete": "{c}", "deletes": [{{"q": {{"name": "j1"}}, "limit": 1}}]}}"#), ctx).await;
    assert_eq!(r.rows_affected, Some(1));
    let r = run1(&e, &format!(r#"{{"aggregate": "{c}", "pipeline": [{{"$count": "n"}}], "cursor": {{}}}}"#), ctx).await;
    assert_eq!(cell(&r, 0, "n"), json!(4));
    let r = run1(&e, r#"{"ping": 1}"#, Some("admin")).await;
    assert_eq!(cell(&r, 0, "ok"), json!(1.0));
    let r = run1(&e, r#"db.runCommand({ping: 1})"#, Some("admin")).await;
    assert!(r.rows.len() == 1);
    // json command with unquoted keys
    let r = run1(&e, &format!("{{count: '{c}'}}"), ctx).await;
    assert_eq!(cell(&r, 0, "n"), json!(4));

    // deleteMany with filter, then drop
    let r = run1(&e, &format!("db.{c}.deleteMany({{n: {{$gt: 10}}}})"), ctx).await;
    assert_eq!(r.rows_affected, Some(4));
    run_ok(&e, &format!("db.{c}.drop()"), ctx).await;
}

#[tokio::test]
#[ignore]
async fn mongo_safety_and_manager_rules() {
    let e = mongo().await;
    let ctx = Some(MONGO_SCRATCH);
    let c = "safety";
    run_ok(&e, &format!("db.{c}.drop()"), ctx).await;
    run(&e, &format!("db.{c}.insertMany([{{a:1}},{{a:2}},{{a:3}}])"), ctx).await;

    // analyze
    for q in [format!("db.{c}.deleteMany({{}})"), format!("db.{c}.drop()"), "db.dropDatabase()".to_string()] {
        let rep = e.m.analyze(&e.id, &q).await.unwrap();
        assert!(rep.destructive && rep.writes, "{q}: {rep:?}");
    }
    let rep = e.m.analyze(&e.id, &format!("db.{c}.find({{}})")).await.unwrap();
    assert!(!rep.destructive && !rep.writes);
    let rep = e.m.analyze(&e.id, &format!("db.{c}.insertOne({{a: 1}})")).await.unwrap();
    assert!(rep.writes && !rep.destructive);

    // destructive: User needs confirmation, nothing executed
    let err = e.m.execute(&e.id, &format!("db.{c}.deleteMany({{}})"), eo(ctx), Source::User).await.unwrap_err();
    assert!(matches!(err, Error::NeedsConfirmation(_)), "{err:?}");
    let count = || async { cell(&run1(&e, &format!("db.{c}.countDocuments({{}})"), ctx).await, 0, "count") };
    assert_eq!(count().await, json!(3));
    // a filtered deleteMany is not destructive
    run(&e, &format!("db.{c}.deleteMany({{a: 3}})"), ctx).await;
    assert_eq!(count().await, json!(2));
    // update with empty filter is also guarded
    let err = e.m.execute(&e.id, &format!("db.{c}.updateMany({{}}, {{$set: {{a: 0}}}})"), eo(ctx), Source::User).await.unwrap_err();
    assert!(matches!(err, Error::NeedsConfirmation(_)), "{err:?}");
    // json delete with q:{} limit:0
    let err = e.m.execute(&e.id, &format!(r#"{{"delete": "{c}", "deletes": [{{"q": {{}}, "limit": 0}}]}}"#), eo(ctx), Source::User).await.unwrap_err();
    assert!(matches!(err, Error::NeedsConfirmation(_)), "{err:?}");
    assert_eq!(count().await, json!(2));
    // confirmed runs
    let r = e.m.execute(&e.id, &format!("db.{c}.deleteMany({{}})"), eo_confirmed(ctx), Source::User).await.unwrap().remove(0);
    assert_eq!(r.rows_affected, Some(2));
    assert_eq!(count().await, json!(0));

    // MCP: ai_access Read refuses writes, allows reads
    let mut cfg = e.m.store.get_connection(&e.id).await.unwrap();
    cfg.ai_access = AiAccess::Read;
    e.m.save_connection(cfg.clone(), None).await.unwrap();
    let mcp = Source::Mcp { client: Some("test".into()) };
    let err = e.m.execute(&e.id, &format!("db.{c}.insertOne({{a: 9}})"), eo(ctx), mcp.clone()).await.unwrap_err();
    assert!(matches!(err, Error::ReadOnly(_)), "{err:?}");
    e.m.execute(&e.id, &format!("db.{c}.find({{}})"), eo(ctx), mcp.clone()).await.unwrap();
    let err = e.m.apply_changes(&e.id, &p(&[MONGO_SCRATCH, c]), &[RowChange::Insert { values: rec(json!({"a": 1})) }], false, mcp.clone()).await.unwrap_err();
    assert!(matches!(err, Error::ReadOnly(_)), "{err:?}");
    // dry run is allowed for readers
    e.m.apply_changes(&e.id, &p(&[MONGO_SCRATCH, c]), &[RowChange::Insert { values: rec(json!({"a": 1})) }], true, mcp.clone()).await.unwrap();
    // AI off
    cfg.ai_access = AiAccess::Off;
    e.m.save_connection(cfg.clone(), None).await.unwrap();
    assert!(e.m.execute(&e.id, &format!("db.{c}.find({{}})"), eo(ctx), mcp.clone()).await.is_err());
    // ai write: destructive still needs approval (would block) -> not tested; non-destructive write passes
    cfg.ai_access = AiAccess::Write;
    e.m.save_connection(cfg.clone(), None).await.unwrap();
    e.m.execute(&e.id, &format!("db.{c}.insertOne({{a: 9}})"), eo(ctx), mcp.clone()).await.unwrap();
    assert_eq!(count().await, json!(1));

    // read_only blocks writes from the UI, for every entry point
    cfg.read_only = true;
    e.m.save_connection(cfg.clone(), None).await.unwrap();
    let err = e.m.execute(&e.id, &format!("db.{c}.insertOne({{a: 1}})"), eo(ctx), Source::User).await.unwrap_err();
    assert!(matches!(err, Error::ReadOnly(_)), "{err:?}");
    let err = e.m.execute(&e.id, &format!("db.{c}.deleteMany({{a: 9}})"), eo_confirmed(ctx), Source::User).await.unwrap_err();
    assert!(matches!(err, Error::ReadOnly(_)));
    let err = e.m.execute(&e.id, &format!(r#"{{"insert": "{c}", "documents": [{{"a": 1}}]}}"#), eo(ctx), Source::User).await.unwrap_err();
    assert!(matches!(err, Error::ReadOnly(_)));
    let err = e.m.apply_changes(&e.id, &p(&[MONGO_SCRATCH, c]), &[RowChange::Insert { values: rec(json!({"a": 1})) }], false, Source::User).await.unwrap_err();
    assert!(matches!(err, Error::ReadOnly(_)));
    assert!(e.m.ensure_writable(&e.id).await.is_err());
    // reads and dry runs still work
    run(&e, &format!("db.{c}.find({{}})"), ctx).await;
    e.m.apply_changes(&e.id, &p(&[MONGO_SCRATCH, c]), &[RowChange::Insert { values: rec(json!({"a": 1})) }], true, Source::User).await.unwrap();
    assert_eq!(count().await, json!(1));
    cfg.read_only = false;
    e.m.save_connection(cfg, None).await.unwrap();
    run_ok(&e, &format!("db.{c}.drop()"), ctx).await;
}

#[tokio::test]
#[ignore]
async fn mongo_history_recorded() {
    let e = mongo().await;
    let before = history_len(&e).await;
    run(&e, "db.users.countDocuments({})", Some("app")).await;
    let _ = e.m.execute(&e.id, "db.users.nope()", eo(Some("app")), Source::User).await;
    e.m.execute(&e.id, "db.users.countDocuments({})", eo(Some("app")), Source::Mcp { client: Some("t".into()) }).await.unwrap();
    let h = e.m.store.list_history(Some(&e.id), None, 100).await.unwrap();
    assert_eq!(h.len(), before + 3);
    assert_eq!(h[0].source, "mcp");
    assert!(h[1].error.is_some());
    assert_eq!(h[2].source, "user");
    assert_eq!(h[2].row_count, Some(1));
}

// ---------------------------------------------------------------------------------------------
// Redis / Valkey
// ---------------------------------------------------------------------------------------------

fn kp(key: &str) -> Vec<String> {
    vec!["0".to_string(), key.to_string()]
}

fn ki(key: &str, ty: &str, ttl: Option<i64>, value: Value) -> KeyInspect {
    KeyInspect { key: key.to_string(), key_type: ty.to_string(), ttl, size_bytes: None, length: None, value }
}

async fn redis_cleanup(e: &Env, pattern: &str) {
    let d = e.m.driver(&e.id).await.unwrap();
    let mut cursor = String::new();
    loop {
        let (nodes, next) = d.scan_keys("0", pattern, &cursor, 500).await.unwrap();
        for n in nodes {
            d.delete_key(&n.path).await.unwrap();
        }
        if next == "0" {
            break;
        }
        cursor = next;
    }
}

#[tokio::test]
#[ignore]
async fn redis_keyspaces_and_key_tree() {
    let e = redis().await;
    let d = e.m.driver(&e.id).await.unwrap();
    assert!(d.ping().await.unwrap().ok);
    let spaces = d.list_children(&[]).await.unwrap();
    let db0 = spaces.iter().find(|n| n.name == "0").expect("db 0");
    assert_eq!(db0.kind, NodeKind::Keyspace);
    assert_eq!(db0.path, p(&["0"]));
    assert!(db0.has_children);
    assert!(db0.detail.as_ref().unwrap().parse::<u64>().unwrap() >= 26);

    // root: groups with counts, then leaf keys
    let root = d.list_children(&p(&["0"])).await.unwrap();
    let group = |n: &str| root.iter().find(|x| x.name == n && x.kind == NodeKind::Keygroup).unwrap_or_else(|| panic!("group {n} in {:?}", root.iter().map(|x| &x.name).collect::<Vec<_>>()));
    assert_eq!(group("user:").detail.as_deref(), Some("20"));
    assert_eq!(group("user:").path, p(&["0", "user:"]));
    assert!(group("user:").has_children);
    assert_eq!(group("app:").detail.as_deref(), Some("1"));
    assert_eq!(group("events:").detail.as_deref(), Some("1"));
    if root.iter().any(|x| x.name == "cache:") {
        assert_eq!(group("cache:").detail.as_deref(), Some("1")); // seeded with EX 3600, may have expired
    }
    let lb = root.iter().find(|n| n.name == "leaderboard").unwrap();
    assert_eq!(lb.kind, NodeKind::Key);
    assert_eq!(lb.subtype.as_deref(), Some("zset"));
    assert_eq!(lb.path, p(&["0", "leaderboard"]));
    assert!(!lb.has_children);
    // groups come before keys
    let first_key = root.iter().position(|n| n.kind == NodeKind::Key).unwrap();
    assert!(root[..first_key].iter().all(|n| n.kind == NodeKind::Keygroup));

    // second level
    let users = d.list_children(&p(&["0", "user:"])).await.unwrap();
    assert_eq!(users.len(), 20);
    assert!(users.iter().all(|n| n.kind == NodeKind::Keygroup && n.detail.as_deref() == Some("1")));
    assert!(users.iter().any(|n| n.name == "7:" && n.path == p(&["0", "user:7:"])));
    let prof = d.list_children(&p(&["0", "user:7:"])).await.unwrap();
    assert_eq!(prof.len(), 1);
    assert_eq!(prof[0].name, "profile");
    assert_eq!(prof[0].kind, NodeKind::Key);
    assert_eq!(prof[0].subtype.as_deref(), Some("hash"));
    assert_eq!(prof[0].path, p(&["0", "user:7:profile"]));
    // mixed-type leaves
    let ev = d.list_children(&p(&["0", "events:"])).await.unwrap();
    assert_eq!((ev[0].name.as_str(), ev[0].subtype.as_deref()), ("orders", Some("stream")));
    let q = d.list_children(&p(&["0", "queue:"])).await.unwrap();
    assert_eq!(q[0].subtype.as_deref(), Some("list"));
    let t = d.list_children(&p(&["0", "tags:post:"])).await.unwrap();
    assert_eq!(t[0].subtype.as_deref(), Some("set"));
    let app = d.list_children(&p(&["0", "app:"])).await.unwrap();
    assert_eq!(app[0].subtype.as_deref(), Some("string"));
    assert_eq!(app[0].detail, None, "no TTL -> no detail");
    // TTL as detail text
    if let Ok(c) = d.list_children(&p(&["0", "cache:user:1:"])).await {
        if let Some(k) = c.first() {
            let det = k.detail.clone().unwrap_or_default();
            assert!(det.ends_with('m') || det.ends_with('h'), "ttl detail {det}");
        }
    }
    // unknown / bad db
    assert!(d.list_children(&p(&["abc"])).await.is_err());
    assert!(d.list_children(&p(&["0", "nothing:here:"])).await.unwrap().is_empty());

    // own tree with edge cases
    redis_cleanup(&e, "kdbtest:tree:*").await;
    for (k, v) in [("a:1", "x"), ("a:2", "x"), ("a:b:1", "x"), ("c", "x"), ("d:", "x"), ("x", "x")] {
        d.set_key(&kp(&format!("kdbtest:tree:{k}")), &ki(&format!("kdbtest:tree:{k}"), "string", Some(90), json!(v))).await.unwrap();
    }
    let lvl = d.list_children(&p(&["0", "kdbtest:tree:"])).await.unwrap();
    let names: Vec<(String, NodeKind, Option<String>)> = lvl.iter().map(|n| (n.name.clone(), n.kind, n.detail.clone())).collect();
    assert_eq!(names[0], ("a:".into(), NodeKind::Keygroup, Some("3".into())), "{names:?}");
    let leaves: Vec<_> = lvl.iter().filter(|n| n.kind == NodeKind::Key).map(|n| n.name.as_str()).collect();
    assert_eq!(leaves, ["c", "d:", "x"], "{names:?}");
    assert_eq!(lvl.last().unwrap().detail.as_deref(), Some("1m"));
    let a = d.list_children(&p(&["0", "kdbtest:tree:a:"])).await.unwrap();
    assert_eq!(a.iter().map(|n| n.name.as_str()).collect::<Vec<_>>(), ["b:", "1", "2"]);
    redis_cleanup(&e, "kdbtest:tree:*").await;
    assert!(d.list_children(&p(&["0", "kdbtest:tree:"])).await.unwrap().is_empty());
}

#[tokio::test]
#[ignore]
async fn redis_scan_keys_patterns_and_cursor_paging() {
    let e = redis().await;
    let d = e.m.driver(&e.id).await.unwrap();
    redis_cleanup(&e, "kdbtest:scan:*").await;
    // 250 keys via pipeline-ish execute
    let mut script = String::new();
    for i in 0..250 {
        script.push_str(&format!("SET kdbtest:scan:{i:03} v{i}\n"));
    }
    script.push_str("RPUSH kdbtest:scanlist:1 a\nHSET kdbtest:scanhash:1 f v\n");
    run(&e, &script, Some("0")).await;

    let mut all: Vec<String> = Vec::new();
    let mut cursor = String::new();
    let mut pages = 0;
    loop {
        let (nodes, next) = d.scan_keys("0", "kdbtest:scan:*", &cursor, 50).await.unwrap();
        pages += 1;
        assert!(pages < 200, "cursor never finishes");
        for n in &nodes {
            assert_eq!(n.kind, NodeKind::Key);
            assert_eq!(n.subtype.as_deref(), Some("string"));
            assert_eq!(n.name, n.path[1]);
            assert_eq!(n.path[0], "0");
        }
        all.extend(nodes.into_iter().map(|n| n.path[1].clone()));
        if next == "0" {
            break;
        }
        assert_ne!(next, cursor, "cursor must advance");
        cursor = next;
    }
    assert!(pages >= 2, "should need several pages, got {pages}");
    assert_eq!(all.len(), 250, "no dupes, no misses");
    all.sort();
    all.dedup();
    assert_eq!(all.len(), 250);
    assert_eq!(all[0], "kdbtest:scan:000");

    // other patterns, single page
    let (nodes, cur) = d.scan_keys("0", "kdbtest:scanlist:*", "", 100).await.unwrap();
    assert_eq!(nodes.len(), 1);
    assert_eq!(nodes[0].subtype.as_deref(), Some("list"));
    assert_eq!(cur, "0");
    let (nodes, _) = d.scan_keys("0", "kdbtest:scan?ash:*", "", 100).await.unwrap();
    assert_eq!(nodes.len(), 1);
    assert_eq!(nodes[0].subtype.as_deref(), Some("hash"));
    let (nodes, _) = d.scan_keys("0", "kdbtest:scan:00[1-3]", "", 100).await.unwrap();
    let mut got: Vec<_> = nodes.into_iter().map(|n| n.name).collect();
    got.sort();
    assert_eq!(got, ["kdbtest:scan:001", "kdbtest:scan:002", "kdbtest:scan:003"]);
    let (nodes, cur) = d.scan_keys("0", "kdbtest:no-such-*", "", 100).await.unwrap();
    assert!(nodes.is_empty());
    assert_eq!(cur, "0");
    // empty pattern behaves like *: returns something
    let (nodes, _) = d.scan_keys("0", "*", "", 5).await.unwrap();
    assert!(!nodes.is_empty());
    // seeded types via scan
    let (nodes, _) = d.scan_keys("0", "user:1?:profile", "", 100).await.unwrap();
    assert_eq!(nodes.len(), 10);
    assert!(d.scan_keys("zz", "*", "", 5).await.is_err());
    redis_cleanup(&e, "kdbtest:scan*").await;
    let (nodes, _) = d.scan_keys("0", "kdbtest:scan*", "", 100).await.unwrap();
    assert!(nodes.is_empty());
}

#[tokio::test]
#[ignore]
async fn redis_inspect_every_type() {
    let e = redis().await;
    let d = e.m.driver(&e.id).await.unwrap();

    let s = d.inspect_key(&kp("app:greeting")).await.unwrap();
    assert_eq!(s.key, "app:greeting");
    assert_eq!(s.key_type, "string");
    assert_eq!(s.ttl, None);
    assert_eq!(s.value, json!("hello from kaleidb"));
    assert_eq!(s.length, Some(18));
    assert!(s.size_bytes.unwrap_or(1) > 0);

    // JSON text stored in a string
    match d.inspect_key(&kp("cache:user:1:json")).await {
        Ok(j) => {
            assert_eq!(j.key_type, "string");
            let ttl = j.ttl.expect("seeded with EX 3600");
            assert!(ttl > 0 && ttl <= 3600, "{ttl}");
            let parsed: Value = serde_json::from_str(j.value.as_str().unwrap()).unwrap();
            assert_eq!(parsed["name"], json!("Ada"));
            assert_eq!(parsed["roles"], json!(["admin"]));
        }
        Err(Error::NotFound(_)) => eprintln!("seeded TTL key expired; reseed to cover it"),
        Err(other) => panic!("{other}"),
    }

    let n = d.inspect_key(&kp("counter:page_views")).await.unwrap();
    assert_eq!(n.value, json!("4096"));

    let h = d.inspect_key(&kp("user:3:profile")).await.unwrap();
    assert_eq!(h.key_type, "hash");
    assert_eq!(h.ttl, None);
    assert_eq!(h.length, Some(4));
    assert_eq!(h.value, json!({"name": "user3", "email": "user3@example.test", "age": "23", "active": "1"}));

    let l = d.inspect_key(&kp("queue:emails")).await.unwrap();
    assert_eq!((l.key_type.as_str(), l.length), ("list", Some(3)));
    assert_eq!(l.value, json!(["msg-1", "msg-2", "msg-3"]));

    let st = d.inspect_key(&kp("tags:post:1")).await.unwrap();
    assert_eq!((st.key_type.as_str(), st.length), ("set", Some(3)));
    let mut members: Vec<String> = serde_json::from_value(st.value).unwrap();
    members.sort();
    assert_eq!(members, ["db", "rust", "ui"]);

    let z = d.inspect_key(&kp("leaderboard")).await.unwrap();
    assert_eq!((z.key_type.as_str(), z.length), ("zset", Some(3)));
    assert_eq!(z.value, json!([["carol", 75.0], ["bob", 90.0], ["alice", 100.0]]));
    assert!(z.value[0][1].is_number());

    let x = d.inspect_key(&kp("events:orders")).await.unwrap();
    assert_eq!((x.key_type.as_str(), x.length), ("stream", Some(2)));
    let entries = x.value.as_array().unwrap();
    assert_eq!(entries.len(), 2);
    for en in entries {
        let id = en["id"].as_str().unwrap();
        assert!(id.contains('-'), "{id}");
        assert_eq!(en["fields"]["order_id"], json!("1001"));
    }
    let actions: Vec<_> = entries.iter().map(|en| en["fields"]["action"].as_str().unwrap().to_string()).collect();
    assert!(actions.contains(&"created".to_string()) && actions.contains(&"paid".to_string()));

    assert!(matches!(d.inspect_key(&kp("kdbtest:nope")).await, Err(Error::NotFound(_))));
    assert!(d.inspect_key(&p(&["0"])).await.is_err());
}

#[tokio::test]
#[ignore]
async fn redis_set_key_every_type_ttl_and_persist() {
    let e = redis().await;
    let d = e.m.driver(&e.id).await.unwrap();
    redis_cleanup(&e, "kdbtest:set:*").await;

    // string, with TTL
    let k = "kdbtest:set:str";
    d.set_key(&kp(k), &ki(k, "string", Some(120), json!("héllo wörld ✓ \"quoted\"\nline2"))).await.unwrap();
    let r = d.inspect_key(&kp(k)).await.unwrap();
    assert_eq!(r.value, json!("héllo wörld ✓ \"quoted\"\nline2"));
    assert!(matches!(r.ttl, Some(t) if t > 100 && t <= 120), "{:?}", r.ttl);
    // JSON text in a string
    let json_text = r#"{"a":1,"b":[true,null]}"#;
    d.set_key(&kp(k), &ki(k, "string", Some(120), json!(json_text))).await.unwrap();
    assert_eq!(d.inspect_key(&kp(k)).await.unwrap().value, json!(json_text));
    // non-string JSON value in a string key is stored as its text
    d.set_key(&kp(k), &ki(k, "string", None, json!(42))).await.unwrap();
    let r = d.inspect_key(&kp(k)).await.unwrap();
    assert_eq!(r.value, json!("42"));
    assert_eq!(r.ttl, None, "ttl:null on a string removes the TTL");
    // empty string
    d.set_key(&kp(k), &ki(k, "string", None, json!(""))).await.unwrap();
    assert_eq!(d.inspect_key(&kp(k)).await.unwrap().value, json!(""));

    // TTL-only change: same value, new ttl
    d.set_key(&kp(k), &ki(k, "string", Some(300), json!(""))).await.unwrap();
    let r = d.inspect_key(&kp(k)).await.unwrap();
    assert_eq!(r.value, json!(""));
    assert!(matches!(r.ttl, Some(t) if t > 280 && t <= 300), "{:?}", r.ttl);
    // PERSIST
    d.set_key(&kp(k), &ki(k, "string", None, json!(""))).await.unwrap();
    assert_eq!(d.inspect_key(&kp(k)).await.unwrap().ttl, None);
    // value change keeps no stale ttl
    d.set_key(&kp(k), &ki(k, "string", Some(60), json!("v2"))).await.unwrap();
    d.set_key(&kp(k), &ki(k, "string", Some(60), json!("v3"))).await.unwrap();
    let r = d.inspect_key(&kp(k)).await.unwrap();
    assert_eq!(r.value, json!("v3"));
    assert!(matches!(r.ttl, Some(t) if t > 50 && t <= 60));

    // hash (values are text; numbers/bools in JSON are stringified)
    let k = "kdbtest:set:hash";
    d.set_key(&kp(k), &ki(k, "hash", None, json!({"a": "1", "b": "two", "c": 3, "d": true, "e": {"x": 1}}))).await.unwrap();
    let r = d.inspect_key(&kp(k)).await.unwrap();
    assert_eq!(r.key_type, "hash");
    assert_eq!(r.value["a"], json!("1"));
    assert_eq!(r.value["c"], json!("3"));
    assert_eq!(r.value["d"], json!("true"));
    assert_eq!(r.value["e"], json!(r#"{"x":1}"#));
    assert_eq!(r.length, Some(5));
    // replacing removes dropped fields
    d.set_key(&kp(k), &ki(k, "hash", Some(500), json!({"a": "9"}))).await.unwrap();
    let r = d.inspect_key(&kp(k)).await.unwrap();
    assert_eq!(r.value, json!({"a": "9"}));
    assert!(matches!(r.ttl, Some(t) if t > 480 && t <= 500));
    // TTL-only
    d.set_key(&kp(k), &ki(k, "hash", Some(1000), json!({"a": "9"}))).await.unwrap();
    assert!(matches!(d.inspect_key(&kp(k)).await.unwrap().ttl, Some(t) if t > 900));
    d.set_key(&kp(k), &ki(k, "hash", None, json!({"a": "9"}))).await.unwrap();
    let r = d.inspect_key(&kp(k)).await.unwrap();
    assert_eq!((r.ttl, r.value), (None, json!({"a": "9"})));
    // empty hash refused
    assert!(d.set_key(&kp(k), &ki(k, "hash", None, json!({}))).await.is_err());
    assert_eq!(d.inspect_key(&kp(k)).await.unwrap().value, json!({"a": "9"}), "failed save leaves data alone");

    // list keeps order and duplicates
    let k = "kdbtest:set:list";
    d.set_key(&kp(k), &ki(k, "list", Some(200), json!(["z", "a", "z", "1"]))).await.unwrap();
    let r = d.inspect_key(&kp(k)).await.unwrap();
    assert_eq!(r.value, json!(["z", "a", "z", "1"]));
    assert_eq!(r.length, Some(4));
    assert!(r.ttl.is_some());
    d.set_key(&kp(k), &ki(k, "list", None, json!(["only"]))).await.unwrap();
    let r = d.inspect_key(&kp(k)).await.unwrap();
    assert_eq!((r.value, r.ttl), (json!(["only"]), None));
    assert!(d.set_key(&kp(k), &ki(k, "list", None, json!([]))).await.is_err());
    assert!(d.set_key(&kp(k), &ki(k, "list", None, json!("not-an-array"))).await.is_err());

    // set dedups
    let k = "kdbtest:set:set";
    d.set_key(&kp(k), &ki(k, "set", Some(200), json!(["b", "a", "b", "c"]))).await.unwrap();
    let r = d.inspect_key(&kp(k)).await.unwrap();
    assert_eq!(r.length, Some(3));
    let mut m: Vec<String> = serde_json::from_value(r.value).unwrap();
    m.sort();
    assert_eq!(m, ["a", "b", "c"]);

    // zset: [[member, score]] and {member, score}, float scores, ordering by score
    let k = "kdbtest:set:zset";
    d.set_key(&kp(k), &ki(k, "zset", Some(200), json!([["x", 3.5], ["y", 1], ["z", "2"], {"member": "w", "score": -1.25}]))).await.unwrap();
    let r = d.inspect_key(&kp(k)).await.unwrap();
    assert_eq!(r.value, json!([["w", -1.25], ["y", 1.0], ["z", 2.0], ["x", 3.5]]));
    // score-only edit keeps TTL semantic: set with same value and new ttl
    d.set_key(&kp(k), &ki(k, "zset", Some(900), r.value.clone())).await.unwrap();
    assert!(matches!(d.inspect_key(&kp(k)).await.unwrap().ttl, Some(t) if t > 800));
    assert!(d.set_key(&kp(k), &ki(k, "zset", None, json!([["only-member"]]))).await.is_err());

    // streams can be read but not rewritten: must be a clear error, not corrupt the key
    let k = "kdbtest:set:stream";
    run(&e, &format!("XADD {k} * a 1"), Some("0")).await;
    let r = d.inspect_key(&kp(k)).await.unwrap();
    assert_eq!(r.key_type, "stream");
    let res = d.set_key(&kp(k), &ki(k, "stream", None, json!([{"id": "1-1", "fields": {"b": "2"}}]))).await;
    assert!(matches!(res, Err(Error::Unsupported(_))), "{res:?}");
    assert_eq!(d.inspect_key(&kp(k)).await.unwrap().value.as_array().unwrap().len(), 1);

    // creating a brand-new key of each type through set_key works with ttl None
    let k = "kdbtest:set:new:key";
    d.set_key(&kp(k), &ki(k, "string", None, json!("fresh"))).await.unwrap();
    assert_eq!(d.inspect_key(&kp(k)).await.unwrap().value, json!("fresh"));

    // delete
    for k in ["kdbtest:set:str", "kdbtest:set:hash", "kdbtest:set:list", "kdbtest:set:set", "kdbtest:set:zset", "kdbtest:set:stream", "kdbtest:set:new:key"] {
        d.delete_key(&kp(k)).await.unwrap();
        assert!(matches!(d.inspect_key(&kp(k)).await, Err(Error::NotFound(_))), "{k} should be gone");
    }
    d.delete_key(&kp("kdbtest:set:never-existed")).await.unwrap();
    redis_cleanup(&e, "kdbtest:set:*").await;
}

#[tokio::test]
#[ignore]
async fn redis_fetch_rows_and_apply_changes_on_keys() {
    let e = redis().await;
    let d = e.m.driver(&e.id).await.unwrap();
    redis_cleanup(&e, "kdbtest:rows:*").await;
    let big = (0..30).map(|i| format!("f{i:02}")).fold(String::new(), |a, f| format!("{a} {f} v{}", &f[1..]));
    run(&e, &format!("HSET kdbtest:rows:hash{big}\nRPUSH kdbtest:rows:list a b c d e\nZADD kdbtest:rows:zset 1 a 2 b 3 c\nSADD kdbtest:rows:set m1 m2 m3\nSET kdbtest:rows:str hello"), Some("0")).await;

    // hash paging, sort, filters
    let hp = kp("kdbtest:rows:hash");
    let r = d.fetch_rows(&hp, &BrowseRequest { offset: 0, limit: 10, sort: vec![Sort { column: "field".into(), dir: SortDir::Asc }], filters: vec![] }).await.unwrap();
    assert_eq!(r.total_rows, Some(30));
    assert_eq!(r.result.rows.len(), 10);
    assert!(r.result.truncated);
    assert_eq!(r.result.columns.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["field", "value"]);
    assert_eq!(cell(&r.result, 0, "field"), json!("f00"));
    let r = d.fetch_rows(&hp, &BrowseRequest { offset: 25, limit: 10, sort: vec![Sort { column: "field".into(), dir: SortDir::Desc }], filters: vec![] }).await.unwrap();
    assert_eq!(r.result.rows.len(), 5);
    assert_eq!(cell(&r.result, 0, "field"), json!("f04"));
    assert!(!r.result.truncated);
    let r = d.fetch_rows(&hp, &BrowseRequest { offset: 0, limit: 50, sort: vec![], filters: vec![flt("field", FilterOp::StartsWith, json!("f1"))] }).await.unwrap();
    assert_eq!(r.total_rows, Some(10));
    assert_eq!(r.result.rows.len(), 10);
    let r = d.fetch_rows(&hp, &BrowseRequest { offset: 0, limit: 50, sort: vec![], filters: vec![flt("value", FilterOp::Eq, json!("v07"))] }).await.unwrap();
    assert_eq!(r.result.rows.len(), 1);
    // list: index column
    let lp = kp("kdbtest:rows:list");
    let r = d.fetch_rows(&lp, &req(1, 2)).await.unwrap();
    assert_eq!(r.total_rows, Some(5));
    assert_eq!(col_values(&r.result, "index"), vec![json!(1), json!(2)]);
    assert_eq!(col_values(&r.result, "value"), vec![json!("b"), json!("c")]);
    assert!(r.result.truncated);
    // zset: member/score
    let zp = kp("kdbtest:rows:zset");
    let r = d.fetch_rows(&zp, &BrowseRequest { offset: 0, limit: 10, sort: vec![Sort { column: "score".into(), dir: SortDir::Desc }], filters: vec![] }).await.unwrap();
    assert_eq!(col_values(&r.result, "member"), vec![json!("c"), json!("b"), json!("a")]);
    assert_eq!(col_values(&r.result, "score"), vec![json!(3.0), json!(2.0), json!(1.0)]);
    let r = d.fetch_rows(&zp, &BrowseRequest { offset: 0, limit: 10, sort: vec![], filters: vec![flt("score", FilterOp::Gte, json!("2"))] }).await.unwrap();
    assert_eq!(r.result.rows.len(), 2);
    // stream, string
    let r = d.fetch_rows(&kp("events:orders"), &req(0, 10)).await.unwrap();
    assert_eq!(r.result.rows.len(), 2);
    assert_eq!(r.result.columns[0].name, "id");
    assert_eq!(cell(&r.result, 0, "fields")["action"], json!("created"));
    let r = d.fetch_rows(&kp("kdbtest:rows:str"), &req(0, 10)).await.unwrap();
    assert_eq!(r.result.rows.len(), 1);
    assert!(matches!(d.fetch_rows(&kp("kdbtest:rows:missing"), &req(0, 10)).await, Err(Error::NotFound(_))));
    // describe gives the column set that fetch_rows returns
    for (k, cols) in [("kdbtest:rows:hash", ["field", "value"]), ("kdbtest:rows:list", ["index", "value"]), ("kdbtest:rows:zset", ["member", "score"]), ("events:orders", ["id", "fields"])] {
        let t = d.describe(&kp(k)).await.unwrap();
        assert_eq!(t.columns.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), cols, "{k}");
        assert_eq!(t.kind, NodeKind::Key);
    }

    // apply_changes
    let dry = e.m.apply_changes(&e.id, &hp, &[RowChange::Update { key: rec(json!({"field": "f00"})), set: rec(json!({"value": "changed"})) }], true, Source::User).await.unwrap();
    assert_eq!(dry.statements, vec!["HSET kdbtest:rows:hash f00 changed"]);
    assert_eq!(d.inspect_key(&hp).await.unwrap().value["f00"], json!("v00"));
    let changes = [
        RowChange::Update { key: rec(json!({"field": "f00"})), set: rec(json!({"value": "changed"})) },
        RowChange::Update { key: rec(json!({"field": "f01"})), set: rec(json!({"field": "renamed"})) },
        RowChange::Insert { values: rec(json!({"field": "new field", "value": "with space"})) },
        RowChange::Delete { key: rec(json!({"field": "f02"})) },
    ];
    let res = e.m.apply_changes(&e.id, &hp, &changes, false, Source::User).await.unwrap();
    assert_eq!(res.applied, 4);
    assert!(res.statements.iter().any(|s| s.contains("\"new field\"")));
    let v = d.inspect_key(&hp).await.unwrap().value;
    assert_eq!(v["f00"], json!("changed"));
    assert_eq!(v["renamed"], json!("v01"));
    assert!(v.get("f01").is_none() && v.get("f02").is_none());
    assert_eq!(v["new field"], json!("with space"));

    let changes = [
        RowChange::Update { key: rec(json!({"index": 0})), set: rec(json!({"value": "A"})) },
        RowChange::Insert { values: rec(json!({"value": "f"})) },
        RowChange::Delete { key: rec(json!({"index": 2})) },
    ];
    e.m.apply_changes(&e.id, &lp, &changes, false, Source::User).await.unwrap();
    assert_eq!(d.inspect_key(&lp).await.unwrap().value, json!(["A", "b", "d", "e", "f"]));

    let changes = [
        RowChange::Update { key: rec(json!({"member": "a"})), set: rec(json!({"score": 10})) },
        RowChange::Insert { values: rec(json!({"member": "d", "score": 4})) },
        RowChange::Delete { key: rec(json!({"member": "b"})) },
    ];
    e.m.apply_changes(&e.id, &zp, &changes, false, Source::User).await.unwrap();
    assert_eq!(d.inspect_key(&zp).await.unwrap().value, json!([["c", 3.0], ["d", 4.0], ["a", 10.0]]));

    let sp = kp("kdbtest:rows:set");
    let changes = [
        RowChange::Update { key: rec(json!({"value": "m1"})), set: rec(json!({"value": "m9"})) },
        RowChange::Delete { key: rec(json!({"value": "m2"})) },
        RowChange::Insert { values: rec(json!({"value": "m4"})) },
    ];
    e.m.apply_changes(&e.id, &sp, &changes, false, Source::User).await.unwrap();
    let mut m: Vec<String> = serde_json::from_value(d.inspect_key(&sp).await.unwrap().value).unwrap();
    m.sort();
    assert_eq!(m, ["m3", "m4", "m9"]);

    // string value edit keeps the TTL
    run(&e, "SET kdbtest:rows:ttl old EX 500", Some("0")).await;
    e.m.apply_changes(&e.id, &kp("kdbtest:rows:ttl"), &[RowChange::Update { key: rec(json!({"field": "value"})), set: rec(json!({"value": "new"})) }], false, Source::User).await.unwrap();
    let r = d.inspect_key(&kp("kdbtest:rows:ttl")).await.unwrap();
    assert_eq!(r.value, json!("new"));
    assert!(matches!(r.ttl, Some(t) if t > 400));
    // streams reject row edits clearly
    let res = e.m.apply_changes(&e.id, &kp("events:orders"), &[RowChange::Delete { key: rec(json!({"id": "1-1"})) }], false, Source::User).await;
    assert!(matches!(res, Err(Error::Unsupported(_))));
    redis_cleanup(&e, "kdbtest:rows:*").await;
}

#[tokio::test]
#[ignore]
async fn redis_execute_commands() {
    let e = redis().await;
    let c = Some("0");
    let r = run1(&e, "GET app:greeting", c).await;
    assert_eq!(r.rows, vec![vec![json!("hello from kaleidb")]]);
    assert_eq!(r.statement.as_deref(), Some("GET app:greeting"));
    let r = run1(&e, "GET kdbtest:nonexistent", c).await;
    assert_eq!(r.rows, vec![vec![Value::Null]]);
    // writes + hashes as field/value
    redis_cleanup(&e, "kdbtest:exec:*").await;
    let r = run1(&e, "HSET kdbtest:exec:h name Ada age 36", c).await;
    assert_eq!(r.rows_affected, Some(2));
    let r = run1(&e, "HGETALL kdbtest:exec:h", c).await;
    assert_eq!(r.columns.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["field", "value"]);
    assert_eq!(r.rows.len(), 2);
    assert!(r.rows.contains(&vec![json!("name"), json!("Ada")]));
    // ZRANGE WITHSCORES
    let r = run1(&e, "ZRANGE leaderboard 0 -1 WITHSCORES", c).await;
    assert_eq!(r.columns.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["member", "score"]);
    assert_eq!(r.rows, vec![vec![json!("carol"), json!(75.0)], vec![json!("bob"), json!(90.0)], vec![json!("alice"), json!(100.0)]]);
    let r = run1(&e, "ZREVRANGE leaderboard 0 0 withscores", c).await;
    assert_eq!(r.rows, vec![vec![json!("alice"), json!(100.0)]]);
    // lists, sets, counts
    let r = run1(&e, "LRANGE queue:emails 0 -1", c).await;
    assert_eq!(r.rows.iter().map(|x| x.last().unwrap().clone()).collect::<Vec<_>>(), vec![json!("msg-1"), json!("msg-2"), json!("msg-3")]);
    let r = run1(&e, "SCARD tags:post:1", c).await;
    assert_eq!(r.rows[0][0], json!(3));
    let r = run1(&e, "DBSIZE", c).await;
    assert!(r.rows[0][0].as_i64().unwrap() >= 26);
    // INFO is key/value rows
    let r = run1(&e, "INFO server", c).await;
    assert_eq!(r.columns.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["key", "value"]);
    assert!(r.rows.iter().any(|row| row[0] == json!("redis_version") || row[0] == json!("valkey_version")));
    // multi-line, comments, quoted args
    let script = "# set some\nSET kdbtest:exec:q \"hello world \\\"x\\\"\"\n// again\nSET kdbtest:exec:s 'single quoted'\n\nGET kdbtest:exec:q\nGET kdbtest:exec:s\nSTRLEN kdbtest:exec:q";
    let rs = run(&e, script, c).await;
    assert_eq!(rs.len(), 5);
    assert_eq!(rs[2].rows[0][0], json!("hello world \"x\""));
    assert_eq!(rs[3].rows[0][0], json!("single quoted"));
    assert_eq!(rs[4].rows[0][0], json!(15));
    assert_eq!(rs[2].statement.as_deref(), Some("GET kdbtest:exec:q"));
    // SELECT switches db for the rest of the script
    let rs = run(&e, "SELECT 1\nSET kdbtest:exec:other x\nGET kdbtest:exec:other\nSELECT 0\nGET kdbtest:exec:other", c).await;
    assert_eq!(rs[2].rows[0][0], json!("x"));
    assert_eq!(rs[4].rows[0][0], Value::Null);
    run(&e, "DEL kdbtest:exec:other", Some("1")).await;
    // EXPIRE / TTL
    run(&e, "EXPIRE kdbtest:exec:q 100", c).await;
    let r = run1(&e, "TTL kdbtest:exec:q", c).await;
    assert!(matches!(r.rows[0][0].as_i64(), Some(t) if t > 90 && t <= 100));
    // errors are Query errors, not panics
    assert!(matches!(run_err(&e, "NOTACOMMAND foo", c).await, Error::Query(_)));
    assert!(matches!(run_err(&e, "GET", c).await, Error::Query(_)));
    assert!(matches!(run_err(&e, "SET a \"unterminated", c).await, Error::Query(_)));
    assert!(matches!(run_err(&e, "SUBSCRIBE foo", c).await, Error::Unsupported(_)));
    assert!(run_err(&e, "# only a comment", c).await.to_string().len() > 0);
    // limit truncation
    let r = e.m.execute(&e.id, "LRANGE queue:emails 0 -1", ExecOptions { limit: 2, ..eo(c) }, Source::User).await.unwrap().remove(0);
    assert_eq!(r.rows.len(), 2);
    assert!(r.truncated);
    // the key written by the console is visible to the key API
    let d = e.m.driver(&e.id).await.unwrap();
    assert_eq!(d.inspect_key(&kp("kdbtest:exec:q")).await.unwrap().value, json!("hello world \"x\""));
    redis_cleanup(&e, "kdbtest:exec:*").await;
}

#[tokio::test]
#[ignore]
async fn redis_safety_and_manager_rules() {
    let e = redis().await;
    let c = Some("0");
    for q in ["FLUSHDB", "FLUSHALL", "flushdb async", "DEL a b c"] {
        let rep = e.m.analyze(&e.id, q).await.unwrap();
        assert!(rep.writes, "{q}: {rep:?}");
    }
    for q in ["FLUSHDB", "FLUSHALL"] {
        let rep = e.m.analyze(&e.id, q).await.unwrap();
        assert!(rep.destructive, "{q}: {rep:?}");
        let err = e.m.execute(&e.id, q, eo(c), Source::User).await.unwrap_err();
        assert!(matches!(err, Error::NeedsConfirmation(_)), "{q}: {err:?}");
    }
    // multi-line script containing FLUSHDB is guarded as a whole
    let err = e.m.execute(&e.id, "SET kdbtest:safe:a 1\nFLUSHDB", eo(c), Source::User).await.unwrap_err();
    assert!(matches!(err, Error::NeedsConfirmation(_)));
    // the guard fired before anything ran, and the seed is intact
    assert!(matches!(run_err(&e, "GET", c).await, Error::Query(_)));
    assert_eq!(run1(&e, "GET kdbtest:safe:a", c).await.rows[0][0], Value::Null);
    assert_eq!(run1(&e, "GET app:greeting", c).await.rows[0][0], json!("hello from kaleidb"));
    let rep = e.m.analyze(&e.id, "GET x").await.unwrap();
    assert!(!rep.writes && !rep.destructive);
    let rep = e.m.analyze(&e.id, "ZRANGE leaderboard 0 -1 WITHSCORES").await.unwrap();
    assert!(!rep.writes);
    let rep = e.m.analyze(&e.id, "SET a b").await.unwrap();
    assert!(rep.writes && !rep.destructive);
    // EVAL is not read-only
    assert!(e.m.analyze(&e.id, "EVAL \"return 1\" 0").await.unwrap().writes);

    // read-only connection
    let mut cfg = e.m.store.get_connection(&e.id).await.unwrap();
    cfg.read_only = true;
    e.m.save_connection(cfg.clone(), None).await.unwrap();
    for q in ["SET kdbtest:safe:a 1", "HSET kdbtest:safe:h a 1", "DEL kdbtest:safe:a", "EXPIRE app:greeting 5", "FLUSHDB"] {
        let err = e.m.execute(&e.id, q, eo_confirmed(c), Source::User).await.unwrap_err();
        assert!(matches!(err, Error::ReadOnly(_)), "{q}: {err:?}");
    }
    run(&e, "GET app:greeting", c).await;
    assert!(matches!(e.m.ensure_writable(&e.id).await, Err(Error::ReadOnly(_))));
    let err = e.m.apply_changes(&e.id, &kp("user:1:profile"), &[RowChange::Delete { key: rec(json!({"field": "name"})) }], false, Source::User).await.unwrap_err();
    assert!(matches!(err, Error::ReadOnly(_)));
    cfg.read_only = false;

    // MCP, read access
    let mcp = Source::Mcp { client: Some("test".into()) };
    cfg.ai_access = AiAccess::Read;
    e.m.save_connection(cfg.clone(), None).await.unwrap();
    let err = e.m.execute(&e.id, "SET kdbtest:safe:a 1", eo(c), mcp.clone()).await.unwrap_err();
    assert!(matches!(err, Error::ReadOnly(_)), "{err:?}");
    let err = e.m.execute(&e.id, "SET kdbtest:safe:a 1\nGET x", eo(c), mcp.clone()).await.unwrap_err();
    assert!(matches!(err, Error::ReadOnly(_)), "{err:?}");
    let r = e.m.execute(&e.id, "GET app:greeting", eo(c), mcp.clone()).await.unwrap();
    assert_eq!(r[0].rows[0][0], json!("hello from kaleidb"));
    let err = e.m.apply_changes(&e.id, &kp("user:1:profile"), &[RowChange::Delete { key: rec(json!({"field": "name"})) }], false, mcp.clone()).await.unwrap_err();
    assert!(matches!(err, Error::ReadOnly(_)));
    // MCP with write access can do plain writes
    cfg.ai_access = AiAccess::Write;
    e.m.save_connection(cfg.clone(), None).await.unwrap();
    e.m.execute(&e.id, "SET kdbtest:safe:mcp 1", eo(c), mcp.clone()).await.unwrap();
    run(&e, "DEL kdbtest:safe:mcp", c).await;
    // and history records both sources
    let h = e.m.store.list_history(Some(&e.id), None, 100).await.unwrap();
    assert!(h.iter().any(|x| x.source == "mcp" && x.query.contains("kdbtest:safe:mcp") && x.error.is_none()));
}

// ---------------------------------------------------------------------------------------------
// Qdrant
// ---------------------------------------------------------------------------------------------

fn cluster_vec(c: usize) -> Vec<f32> {
    (0..8).map(|d| if d % 4 == c { 0.9 } else { 0.0 }).collect()
}

fn pid(p: &VectorPoint) -> i64 {
    p.id.as_i64().unwrap()
}

#[tokio::test]
#[ignore]
async fn qdrant_list_info_describe() {
    let e = qdrant().await;
    let d = e.m.driver(&e.id).await.unwrap();
    let t = d.ping().await.unwrap();
    assert!(t.ok && t.server_version.is_some());
    let cols = d.list_children(&[]).await.unwrap();
    let docs = cols.iter().find(|n| n.name == "docs").expect("docs collection");
    assert_eq!(docs.kind, NodeKind::Collection);
    assert_eq!(docs.path, p(&["docs"]));
    assert!(!docs.has_children);
    assert_eq!(docs.detail.as_deref(), Some("8d · 40"));
    assert!(d.list_children(&p(&["docs"])).await.unwrap().is_empty());
    let info = d.vector_info(&p(&["docs"])).await.unwrap();
    assert_eq!((info.name.as_str(), info.dimension, info.distance.as_str(), info.count), ("docs", 8, "Cosine", 40));
    assert!(matches!(d.vector_info(&p(&["nope"])).await, Err(Error::NotFound(_))));
    let t = d.describe(&p(&["docs"])).await.unwrap();
    assert_eq!(t.columns[0].name, "id");
    assert!(t.columns[0].is_primary_key);
    let get = |n: &str| t.columns.iter().find(|c| c.name == n).unwrap_or_else(|| panic!("column {n}"));
    assert_eq!(get("cluster").data_type, "int");
    assert_eq!(get("title").data_type, "string");
    assert!(!get("title").nullable);
    assert_eq!(get("vector").data_type, "vector(8)");
    assert_eq!(t.row_estimate, Some(40));
    let all = d.describe_schema(&[]).await.unwrap();
    assert!(all.iter().any(|t| t.path == p(&["docs"])));
}

#[tokio::test]
#[ignore]
async fn qdrant_vector_sample_and_search() {
    let e = qdrant().await;
    let d = e.m.driver(&e.id).await.unwrap();
    let docs = p(&["docs"]);

    let pts = d.vector_sample(&docs, 10, true).await.unwrap();
    assert_eq!(pts.len(), 10);
    for pt in &pts {
        let v = pt.vector.as_ref().expect("with_vectors returns full vectors");
        assert_eq!(v.len(), 8, "full 8-dim vector, not a preview");
        let id = pid(pt);
        assert_eq!(pt.payload["title"], json!(format!("doc-{id}")));
        assert_eq!(pt.payload["cluster"], json!((id - 1) % 4));
        let c = ((id - 1) % 4) as usize;
        assert!(v[c] > 0.5 && v[c + 4] > 0.5, "cluster {c} dims high (vectors are normalised for Cosine): {v:?}");
        assert!(pt.score.is_none());
    }
    let no_vec = d.vector_sample(&docs, 3, false).await.unwrap();
    assert_eq!(no_vec.len(), 3);
    assert!(no_vec.iter().all(|p| p.vector.is_none()));
    assert_eq!(d.vector_sample(&docs, 1000, false).await.unwrap().len(), 40);

    // search by vector, each cluster
    for c in 0..4usize {
        let res = d.vector_search(&docs, &VectorSearchRequest { vector: Some(cluster_vec(c)), by_id: None, top_k: 10, filter: None }).await.unwrap();
        assert_eq!(res.len(), 10);
        let scores: Vec<f32> = res.iter().map(|r| r.score.unwrap()).collect();
        assert!(scores.windows(2).all(|w| w[0] >= w[1]), "scores sorted desc: {scores:?}");
        assert!(scores[0] > 0.9);
        for r in &res {
            assert_eq!(r.payload["cluster"], json!(c), "top-10 for cluster {c} must be its members: {:?}", r.payload);
            assert!(r.vector.is_none() || r.vector.as_ref().unwrap().len() == 8);
        }
    }
    // top_k respected, including above the collection size
    let res = d.vector_search(&docs, &VectorSearchRequest { vector: Some(cluster_vec(0)), by_id: None, top_k: 3, filter: None }).await.unwrap();
    assert_eq!(res.len(), 3);
    let res = d.vector_search(&docs, &VectorSearchRequest { vector: Some(cluster_vec(0)), by_id: None, top_k: 500, filter: None }).await.unwrap();
    assert_eq!(res.len(), 40);

    // by id: neighbours of point 5 (cluster 0) are cluster 0; the query point may be present
    let res = d.vector_search(&docs, &VectorSearchRequest { vector: None, by_id: Some(json!(5)), top_k: 6, filter: None }).await.unwrap();
    assert!(res.len() >= 5 && res.len() <= 6);
    assert!(res.iter().all(|r| r.payload["cluster"] == json!(0)));
    let scores: Vec<f32> = res.iter().map(|r| r.score.unwrap()).collect();
    assert!(scores.windows(2).all(|w| w[0] >= w[1]));
    // by id given as numeric string from a text box
    let res2 = d.vector_search(&docs, &VectorSearchRequest { vector: None, by_id: Some(json!("5")), top_k: 6, filter: None }).await;
    if let Ok(r2) = res2 {
        assert!(r2.iter().all(|r| r.payload["cluster"] == json!(0)));
    }
    assert!(d.vector_search(&docs, &VectorSearchRequest { vector: None, by_id: Some(json!(99999)), top_k: 3, filter: None }).await.map(|r| r.is_empty()).unwrap_or(true));

    // payload filter (record: exact match)
    let res = d.vector_search(&docs, &VectorSearchRequest { vector: Some(cluster_vec(0)), by_id: None, top_k: 40, filter: Some(rec(json!({"cluster": 2}))) }).await.unwrap();
    assert_eq!(res.len(), 10);
    assert!(res.iter().all(|r| r.payload["cluster"] == json!(2)));
    let res = d.vector_search(&docs, &VectorSearchRequest { vector: Some(cluster_vec(0)), by_id: None, top_k: 40, filter: Some(rec(json!({"cluster": [1, 3]}))) }).await.unwrap();
    assert_eq!(res.len(), 20);
    let res = d.vector_search(&docs, &VectorSearchRequest { vector: Some(cluster_vec(0)), by_id: None, top_k: 5, filter: Some(rec(json!({"title": "doc-4"}))) }).await.unwrap();
    assert_eq!(res.len(), 1);
    assert_eq!(pid(&res[0]), 4);
    let res = d.vector_search(&docs, &VectorSearchRequest { vector: Some(cluster_vec(0)), by_id: None, top_k: 5, filter: Some(rec(json!({"cluster": 9}))) }).await.unwrap();
    assert!(res.is_empty());

    // errors
    assert!(d.vector_search(&docs, &VectorSearchRequest { vector: None, by_id: None, top_k: 3, filter: None }).await.is_err());
    assert!(d.vector_search(&docs, &VectorSearchRequest { vector: Some(vec![1.0, 2.0]), by_id: None, top_k: 3, filter: None }).await.is_err());
    assert!(d.vector_search(&p(&["nope"]), &VectorSearchRequest { vector: Some(cluster_vec(0)), by_id: None, top_k: 3, filter: None }).await.is_err());
}

#[tokio::test]
#[ignore]
async fn qdrant_fetch_rows_paging_filters_sort() {
    let e = qdrant().await;
    let docs = ["docs"];
    let r = browse(&e, &docs, req(0, 15)).await;
    assert_eq!(r.total_rows, Some(40));
    assert_eq!(r.result.rows.len(), 15);
    assert!(r.result.truncated);
    let names: Vec<&str> = r.result.columns.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names[0], "id");
    assert!(names.contains(&"cluster") && names.contains(&"title") && names.contains(&"vector"));
    let preview = cell(&r.result, 0, "vector");
    assert!(preview.as_str().unwrap().starts_with('['), "{preview}");
    // pages cover all 40 ids exactly once
    let mut ids = Vec::new();
    for off in [0u64, 15, 30] {
        let r = browse(&e, &docs, req(off, 15)).await;
        assert_eq!(r.result.truncated, off + (r.result.rows.len() as u64) < 40);
        ids.extend(col_values(&r.result, "id").into_iter().map(|v| v.as_i64().unwrap()));
    }
    ids.sort();
    assert_eq!(ids, (1..=40).collect::<Vec<i64>>());
    assert!(browse(&e, &docs, req(100, 15)).await.result.rows.is_empty());

    let n = |filters: Vec<Filter>| {
        let e = &e;
        async move { browse(e, &docs, BrowseRequest { offset: 0, limit: 100, sort: vec![], filters }).await }
    };
    let r = n(vec![flt("cluster", FilterOp::Eq, json!(2))]).await;
    assert_eq!(r.total_rows, Some(10));
    assert!(col_values(&r.result, "cluster").iter().all(|v| *v == json!(2)));
    let r = n(vec![flt("cluster", FilterOp::Eq, json!("2"))]).await;
    assert_eq!(r.total_rows, Some(10), "typed text matches the integer payload");
    assert_eq!(n(vec![flt("title", FilterOp::Eq, json!("doc-7"))]).await.total_rows, Some(1));
    assert_eq!(n(vec![flt("cluster", FilterOp::Neq, json!(0))]).await.total_rows, Some(30));
    assert_eq!(n(vec![flt("cluster", FilterOp::Gte, json!(2))]).await.total_rows, Some(20));
    assert_eq!(n(vec![flt("cluster", FilterOp::Gt, json!("2"))]).await.total_rows, Some(10));
    assert_eq!(n(vec![flt("cluster", FilterOp::Lt, json!(1))]).await.total_rows, Some(10));
    assert_eq!(n(vec![flt("cluster", FilterOp::Lte, json!(1))]).await.total_rows, Some(20));
    assert_eq!(n(vec![flt("cluster", FilterOp::In, json!([0, 3]))]).await.total_rows, Some(20));
    assert_eq!(n(vec![flt("cluster", FilterOp::In, json!("0, 1, 2"))]).await.total_rows, Some(30));
    assert_eq!(n(vec![flt("title", FilterOp::In, json!(["doc-1", "doc-2", "zzz"]))]).await.total_rows, Some(2));
    assert_eq!(n(vec![flt("cluster", FilterOp::Eq, json!(1)), flt("title", FilterOp::Neq, json!("doc-2"))]).await.total_rows, Some(9));
    assert_eq!(n(vec![Filter { column: "cluster".into(), op: FilterOp::NotNull, value: None }]).await.total_rows, Some(40));
    assert_eq!(n(vec![Filter { column: "cluster".into(), op: FilterOp::IsNull, value: None }]).await.total_rows, Some(0));
    assert_eq!(n(vec![flt("", FilterOp::Raw, json!({"key": "cluster", "match": {"value": 3}}))]).await.total_rows.is_some(), true);
    assert_eq!(n(vec![flt("", FilterOp::Raw, json!("{\"key\": \"cluster\", \"match\": {\"value\": 3}}"))]).await.total_rows, Some(10));
    assert_eq!(n(vec![flt("", FilterOp::Raw, json!({"must": [{"key": "cluster", "match": {"value": 3}}]}))]).await.total_rows, Some(10));
    // filter + paging
    let r = browse(&e, &docs, BrowseRequest { offset: 5, limit: 10, sort: vec![], filters: vec![flt("cluster", FilterOp::Eq, json!(1))] }).await;
    assert_eq!(r.result.rows.len(), 5);
    assert!(!r.result.truncated);
    assert_eq!(r.total_rows, Some(10));
    // contains on an unindexed text field must not blow up
    let r = n(vec![flt("title", FilterOp::Contains, json!("doc-3"))]).await;
    assert!(r.total_rows.unwrap() >= 1);

    // sort on a payload key that has no index must degrade gracefully (not a raw server error)
    let d = e.m.driver(&e.id).await.unwrap();
    let r = d.fetch_rows(&p(&docs), &BrowseRequest { offset: 0, limit: 5, sort: vec![Sort { column: "cluster".into(), dir: SortDir::Desc }], filters: vec![] }).await.expect("sorting by an unindexed field");
    assert_eq!(r.result.rows.len(), 5);
    assert!(col_values(&r.result, "cluster").iter().all(|v| *v == json!(3)));
    let r = d.fetch_rows(&p(&docs), &BrowseRequest { offset: 38, limit: 5, sort: vec![Sort { column: "id".into(), dir: SortDir::Asc }], filters: vec![] }).await.expect("sorting by id");
    assert_eq!(r.result.rows.len(), 2);
}

async fn qdrant_scratch(e: &Env, name: &str) {
    let d = e.m.driver(&e.id).await.unwrap();
    let _ = d.execute(&format!("DELETE /collections/{name}"), &eo(None)).await;
    run(e, &format!("PUT /collections/{name}\n{{\"vectors\": {{\"size\": 4, \"distance\": \"Dot\"}}}}"), None).await;
}

#[tokio::test]
#[ignore]
async fn qdrant_apply_changes_on_scratch_collection() {
    let e = qdrant().await;
    let d = e.m.driver(&e.id).await.unwrap();
    let name = "kdbtest_scratch";
    qdrant_scratch(&e, name).await;
    let path = p(&[name]);
    let info = d.vector_info(&path).await.unwrap();
    assert_eq!((info.dimension, info.distance.as_str(), info.count), (4, "Dot", 0));
    assert_eq!(browse(&e, &[name], req(0, 10)).await.total_rows, Some(0));

    let ins = |id: Value, v: Value, extra: Value| {
        let mut m = rec(extra);
        m.insert("id".into(), id);
        m.insert("vector".into(), v);
        RowChange::Insert { values: m }
    };
    let changes = [
        ins(json!(1), json!([1, 0, 0, 0]), json!({"tag": "a", "n": 1})),
        ins(json!(2), json!([0, 1, 0, 0]), json!({"tag": "b", "n": 2})),
        ins(json!("550e8400-e29b-41d4-a716-446655440000"), json!([0, 0, 1, 0]), json!({"tag": "c", "n": 3})),
    ];
    let dry = e.m.apply_changes(&e.id, &path, &changes, true, Source::User).await.unwrap();
    assert_eq!(dry.applied, 0);
    assert_eq!(dry.statements.len(), 3);
    assert!(dry.statements[0].starts_with("PUT /collections/kdbtest_scratch/points"), "{}", dry.statements[0]);
    assert_eq!(d.vector_info(&path).await.unwrap().count, 0);
    let res = e.m.apply_changes(&e.id, &path, &changes, false, Source::User).await.unwrap();
    assert_eq!(res.applied, 3);
    assert_eq!(d.vector_info(&path).await.unwrap().count, 3);

    // missing vector is rejected
    let bad = RowChange::Insert { values: rec(json!({"id": 9, "tag": "x"})) };
    assert!(e.m.apply_changes(&e.id, &path, &[bad], false, Source::User).await.is_err());

    // payload update by id: merges, keeps the vector, leaves other keys
    let upd = RowChange::Update { key: rec(json!({"id": 1})), set: rec(json!({"tag": "A", "extra": {"nested": [1, 2]}})) };
    let dry = e.m.apply_changes(&e.id, &path, &[upd.clone()], true, Source::User).await.unwrap();
    assert_eq!(dry.applied, 0);
    let res = e.m.apply_changes(&e.id, &path, &[upd], false, Source::User).await.unwrap();
    assert_eq!(res.applied, 1);
    let pts = d.vector_sample(&path, 10, true).await.unwrap();
    let p1 = pts.iter().find(|x| x.id == json!(1)).unwrap();
    assert_eq!(p1.payload["tag"], json!("A"));
    assert_eq!(p1.payload["n"], json!(1));
    assert_eq!(p1.payload["extra"], json!({"nested": [1, 2]}));
    assert_eq!(p1.vector.as_deref(), Some(&[1.0, 0.0, 0.0, 0.0][..]));
    // set to null / id & vector columns in `set` are ignored
    let upd = RowChange::Update { key: rec(json!({"id": 2})), set: rec(json!({"id": 777, "vector": "preview", "tag": null})) };
    e.m.apply_changes(&e.id, &path, &[upd], false, Source::User).await.unwrap();
    let pts = d.vector_sample(&path, 10, false).await.unwrap();
    assert!(pts.iter().any(|x| x.id == json!(2) && x.payload.get("tag").map_or(true, |t| t.is_null())));
    assert!(pts.iter().all(|x| x.id != json!(777)));
    // grid shows it, with the UUID id as string
    let r = browse(&e, &[name], BrowseRequest { offset: 0, limit: 10, sort: vec![], filters: vec![flt("n", FilterOp::Gte, json!(3))] }).await;
    assert_eq!(r.total_rows, Some(1));
    assert_eq!(cell(&r.result, 0, "id"), json!("550e8400-e29b-41d4-a716-446655440000"));

    // search the scratch collection (Dot): [1,0,0,0] is closest to point 1
    let res = d.vector_search(&path, &VectorSearchRequest { vector: Some(vec![1.0, 0.0, 0.0, 0.0]), by_id: None, top_k: 1, filter: None }).await.unwrap();
    assert_eq!(res[0].id, json!(1));

    // delete
    let del = [RowChange::Delete { key: rec(json!({"id": 1})) }, RowChange::Delete { key: rec(json!({"id": "550e8400-e29b-41d4-a716-446655440000"})) }];
    let dry = e.m.apply_changes(&e.id, &path, &del, true, Source::User).await.unwrap();
    assert_eq!(dry.statements.len(), 2);
    assert_eq!(d.vector_info(&path).await.unwrap().count, 3);
    let res = e.m.apply_changes(&e.id, &path, &del, false, Source::User).await.unwrap();
    assert_eq!(res.applied, 2);
    assert_eq!(d.vector_info(&path).await.unwrap().count, 1);
    assert!(e.m.apply_changes(&e.id, &path, &[RowChange::Delete { key: Record::new() }], false, Source::User).await.is_err());

    // drop
    run_ok(&e, &format!("DELETE /collections/{name}"), None).await;
    assert!(!d.list_children(&[]).await.unwrap().iter().any(|n| n.name == name));
}

#[tokio::test]
#[ignore]
async fn qdrant_execute_and_manager_rules() {
    let e = qdrant().await;
    let r = run1(&e, "GET /collections", None).await;
    assert!(!r.rows.is_empty() || !r.columns.is_empty());
    assert_eq!(r.statement.as_deref(), Some("GET /collections"));
    let rs = run(&e, "POST /collections/docs/points/count {\"exact\": true}\nGET /collections/docs", None).await;
    assert_eq!(rs.len(), 2);
    let flat = serde_json::to_string(&rs[0].rows).unwrap();
    assert!(flat.contains("40"), "{flat}");
    let r = run1(&e, "POST /collections/docs/points/scroll\n{\"limit\": 3, \"with_payload\": true}", None).await;
    assert!(!r.rows.is_empty());
    assert!(matches!(run_err(&e, "GET /collections/not-there", None).await, Error::NotFound(_) | Error::Query(_)));
    assert!(run_err(&e, "FETCH /x", None).await.to_string().len() > 0);

    // read-only: apply_changes and key-less paths
    let mut cfg = e.m.store.get_connection(&e.id).await.unwrap();
    cfg.read_only = true;
    e.m.save_connection(cfg.clone(), None).await.unwrap();
    let err = e.m.apply_changes(&e.id, &p(&["docs"]), &[RowChange::Delete { key: rec(json!({"id": 1})) }], false, Source::User).await.unwrap_err();
    assert!(matches!(err, Error::ReadOnly(_)));
    assert!(matches!(e.m.ensure_writable(&e.id).await, Err(Error::ReadOnly(_))));
    run(&e, "POST /collections/docs/points/count {\"exact\": true}", None).await;
    cfg.read_only = false;

    // MCP read access
    let mcp = Source::Mcp { client: Some("t".into()) };
    cfg.ai_access = AiAccess::Read;
    e.m.save_connection(cfg, None).await.unwrap();
    let err = e.m.apply_changes(&e.id, &p(&["docs"]), &[RowChange::Delete { key: rec(json!({"id": 1})) }], false, mcp.clone()).await.unwrap_err();
    assert!(matches!(err, Error::ReadOnly(_)));
    e.m.execute(&e.id, "POST /collections/docs/points/count {\"exact\": true}", eo(None), mcp.clone()).await.unwrap();
    e.m.execute(&e.id, "POST /collections/docs/points/scroll {\"limit\": 1}", eo(None), mcp.clone()).await.unwrap();
    assert_eq!(e.m.driver(&e.id).await.unwrap().vector_info(&p(&["docs"])).await.unwrap().count, 40);
    let h = e.m.store.list_history(Some(&e.id), None, 100).await.unwrap();
    assert!(h.iter().any(|x| x.source == "mcp" && x.query.contains("points/count")));
    assert!(h.iter().any(|x| x.source == "user" && x.query.starts_with("GET /collections")));
}

// ---------------------------------------------------------------------------------------------
// Chroma (v2 API)
// ---------------------------------------------------------------------------------------------

const CHROMA_ROOT: &str = "/api/v2/tenants/default_tenant/databases/default_database/collections";

fn note_embedding(n: usize) -> Vec<f32> {
    [
        [0.9, 0.1, 0.0, 0.0, 0.2, 0.0, 0.1, 0.0],
        [0.1, 0.9, 0.1, 0.0, 0.0, 0.2, 0.0, 0.1],
        [0.0, 0.1, 0.9, 0.2, 0.0, 0.1, 0.0, 0.0],
        [0.2, 0.0, 0.1, 0.9, 0.1, 0.0, 0.2, 0.0],
        [0.1, 0.8, 0.0, 0.1, 0.0, 0.3, 0.1, 0.0],
        [0.0, 0.0, 0.2, 0.1, 0.9, 0.1, 0.0, 0.3],
    ][n - 1]
        .to_vec()
}

#[tokio::test]
#[ignore]
async fn chroma_list_info_describe() {
    let e = chroma().await;
    let d = e.m.driver(&e.id).await.unwrap();
    let t = d.ping().await.unwrap();
    assert!(t.ok);
    assert!(t.server_version.is_some());
    let cols = d.list_children(&[]).await.unwrap();
    let notes = cols.iter().find(|n| n.name == "notes").expect("notes");
    assert_eq!(notes.kind, NodeKind::Collection);
    assert_eq!(notes.path, p(&["notes"]));
    assert_eq!(notes.detail.as_deref(), Some("8d · 6"));
    assert!(d.list_children(&p(&["notes"])).await.unwrap().is_empty());
    let info = d.vector_info(&p(&["notes"])).await.unwrap();
    assert_eq!((info.name.as_str(), info.dimension, info.count), ("notes", 8, 6));
    assert!(["L2", "Cosine", "InnerProduct"].contains(&info.distance.as_str()), "{}", info.distance);
    assert!(matches!(d.vector_info(&p(&["nope"])).await, Err(Error::NotFound(_))));
    let t = d.describe(&p(&["notes"])).await.unwrap();
    let names: Vec<&str> = t.columns.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names[0], "id");
    assert!(t.columns[0].is_primary_key);
    assert!(names.contains(&"document") && names.contains(&"topic") && names.contains(&"vector"), "{names:?}");
    assert_eq!(t.columns.iter().find(|c| c.name == "vector").unwrap().data_type, "vector(8)");
    assert_eq!(t.columns.iter().find(|c| c.name == "topic").unwrap().data_type, "string");
    assert_eq!(t.row_estimate, Some(6));
    assert!(d.describe_schema(&[]).await.unwrap().iter().any(|t| t.path == p(&["notes"])));
}

#[tokio::test]
#[ignore]
async fn chroma_sample_and_search() {
    let e = chroma().await;
    let d = e.m.driver(&e.id).await.unwrap();
    let notes = p(&["notes"]);
    let pts = d.vector_sample(&notes, 10, true).await.unwrap();
    assert_eq!(pts.len(), 6);
    for pt in &pts {
        let v = pt.vector.as_ref().expect("full embedding");
        assert_eq!(v.len(), 8);
        let n: usize = pt.id.as_str().unwrap().strip_prefix("note-").unwrap().parse().unwrap();
        assert_eq!(v, &note_embedding(n), "{}", pt.id);
        assert!(pt.payload.contains_key("topic"));
        assert!(pt.payload["document"].is_string(), "documents surface in the payload");
    }
    let r = d.vector_sample(&notes, 2, false).await.unwrap();
    assert_eq!(r.len(), 2);
    assert!(r.iter().all(|p| p.vector.is_none()));

    // query by embedding: nearest is the note itself, distances ascend
    for n in 1..=6usize {
        let res = d.vector_search(&notes, &VectorSearchRequest { vector: Some(note_embedding(n)), by_id: None, top_k: 6, filter: None }).await.unwrap();
        assert_eq!(res.len(), 6);
        assert_eq!(res[0].id, json!(format!("note-{n}")));
        let dist: Vec<f32> = res.iter().map(|r| r.score.unwrap()).collect();
        assert!(dist[0] < 1e-4, "{dist:?}");
        assert!(dist.windows(2).all(|w| w[0] <= w[1]), "nearest first: {dist:?}");
    }
    // note-2 (postgres) and note-5 (mongo) are neighbours
    let res = d.vector_search(&notes, &VectorSearchRequest { vector: Some(note_embedding(2)), by_id: None, top_k: 2, filter: None }).await.unwrap();
    let ids: Vec<_> = res.iter().map(|r| r.id.as_str().unwrap().to_string()).collect();
    assert_eq!(ids, ["note-2", "note-5"]);
    assert_eq!(res[0].payload["topic"], json!("db"));
    assert_eq!(res[0].payload["document"], json!("Postgres vacuum and autovacuum tuning"));
    assert_eq!(d.vector_search(&notes, &VectorSearchRequest { vector: Some(note_embedding(1)), by_id: None, top_k: 2, filter: None }).await.unwrap().len(), 2);
    assert_eq!(d.vector_search(&notes, &VectorSearchRequest { vector: Some(note_embedding(1)), by_id: None, top_k: 100, filter: None }).await.unwrap().len(), 6);
    // by id
    let res = d.vector_search(&notes, &VectorSearchRequest { vector: None, by_id: Some(json!("note-5")), top_k: 3, filter: None }).await.unwrap();
    assert_eq!(res.len(), 3);
    assert!(res.iter().any(|r| r.id == json!("note-2")));
    assert!(res[0].score.unwrap() <= res[2].score.unwrap());
    assert!(matches!(d.vector_search(&notes, &VectorSearchRequest { vector: None, by_id: Some(json!("note-99")), top_k: 3, filter: None }).await, Err(Error::NotFound(_))));
    // metadata filter
    let res = d.vector_search(&notes, &VectorSearchRequest { vector: Some(note_embedding(1)), by_id: None, top_k: 6, filter: Some(rec(json!({"topic": "db"}))) }).await.unwrap();
    let mut ids: Vec<_> = res.iter().map(|r| r.id.as_str().unwrap().to_string()).collect();
    ids.sort();
    assert_eq!(ids, ["note-2", "note-5"]);
    let res = d.vector_search(&notes, &VectorSearchRequest { vector: Some(note_embedding(1)), by_id: None, top_k: 6, filter: Some(rec(json!({"topic": ["rust", "food"]}))) }).await.unwrap();
    assert_eq!(res.len(), 2);
    let res = d.vector_search(&notes, &VectorSearchRequest { vector: Some(note_embedding(1)), by_id: None, top_k: 6, filter: Some(rec(json!({"topic": "zzz"}))) }).await.unwrap();
    assert!(res.is_empty());
    // errors
    assert!(d.vector_search(&notes, &VectorSearchRequest { vector: None, by_id: None, top_k: 3, filter: None }).await.is_err());
    assert!(d.vector_search(&notes, &VectorSearchRequest { vector: Some(vec![1.0, 2.0]), by_id: None, top_k: 3, filter: None }).await.is_err());
}

#[tokio::test]
#[ignore]
async fn chroma_fetch_rows_paging_and_filters() {
    let e = chroma().await;
    let r = browse(&e, &["notes"], req(0, 4)).await;
    assert_eq!(r.total_rows, Some(6));
    assert_eq!(r.result.rows.len(), 4);
    assert!(r.result.truncated);
    let names: Vec<&str> = r.result.columns.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(&names[..2], ["id", "document"]);
    assert!(names.contains(&"topic") && names.contains(&"vector"));
    assert!(cell(&r.result, 0, "vector").as_str().unwrap().starts_with('['));
    let r2 = browse(&e, &["notes"], req(4, 4)).await;
    assert_eq!(r2.result.rows.len(), 2);
    assert!(!r2.result.truncated);
    let mut ids: Vec<_> = col_values(&r.result, "id").into_iter().chain(col_values(&r2.result, "id")).map(|v| v.as_str().unwrap().to_string()).collect();
    ids.sort();
    assert_eq!(ids, ["note-1", "note-2", "note-3", "note-4", "note-5", "note-6"]);
    assert!(browse(&e, &["notes"], req(50, 4)).await.result.rows.is_empty());

    let q = |filters: Vec<Filter>| {
        let e = &e;
        async move { browse(e, &["notes"], BrowseRequest { offset: 0, limit: 50, sort: vec![], filters }).await }
    };
    let r = q(vec![flt("topic", FilterOp::Eq, json!("db"))]).await;
    assert_eq!(r.result.rows.len(), 2);
    assert!(col_values(&r.result, "topic").iter().all(|v| *v == json!("db")));
    assert_eq!(q(vec![flt("topic", FilterOp::Neq, json!("db"))]).await.result.rows.len(), 4);
    assert_eq!(q(vec![flt("topic", FilterOp::In, json!(["rust", "food", "x"]))]).await.result.rows.len(), 2);
    assert_eq!(q(vec![flt("topic", FilterOp::In, json!("rust, travel"))]).await.result.rows.len(), 2);
    let r = q(vec![flt("document", FilterOp::Contains, json!("Postgres"))]).await;
    assert_eq!(col_values(&r.result, "id"), vec![json!("note-2")]);
    assert_eq!(q(vec![flt("document", FilterOp::Neq, json!("Postgres"))]).await.result.rows.len(), 5);
    assert_eq!(q(vec![flt("topic", FilterOp::Eq, json!("db")), flt("document", FilterOp::Contains, json!("Mongo"))]).await.result.rows.len(), 1);
    assert_eq!(q(vec![flt("", FilterOp::Raw, json!({"topic": {"$eq": "travel"}}))]).await.result.rows.len(), 1);
    assert_eq!(q(vec![flt("", FilterOp::Raw, json!("{\"topic\": \"vector\"}"))]).await.result.rows.len(), 1);
    assert_eq!(q(vec![flt("", FilterOp::Raw, json!({"$contains": "tokio"}))]).await.result.rows.len(), 1);
    // unsupported ops fail loudly
    let d = e.m.driver(&e.id).await.unwrap();
    for f in [flt("topic", FilterOp::Contains, json!("d")), Filter { column: "topic".into(), op: FilterOp::IsNull, value: None }, flt("id", FilterOp::Eq, json!("note-1"))] {
        let res = d.fetch_rows(&p(&["notes"]), &BrowseRequest { offset: 0, limit: 5, sort: vec![], filters: vec![f] }).await;
        assert!(matches!(res, Err(Error::Unsupported(_))), "{res:?}");
    }
    // sort is announced as unsupported, not silently wrong
    let r = browse(&e, &["notes"], BrowseRequest { offset: 0, limit: 5, sort: vec![Sort { column: "topic".into(), dir: SortDir::Asc }], filters: vec![] }).await;
    assert_eq!(r.result.rows.len(), 5);
    assert!(!r.result.notices.is_empty());
}

#[tokio::test]
#[ignore]
async fn chroma_apply_changes_and_console_on_scratch() {
    let e = chroma().await;
    let d = e.m.driver(&e.id).await.unwrap();
    let name = "kdbtest_chroma";
    let _ = d.execute(&format!("DELETE {CHROMA_ROOT}/{name}"), &eo(None)).await;
    let r = run1(&e, &format!("POST {CHROMA_ROOT} {{\"name\": \"{name}\"}}"), None).await;
    assert!(!r.rows.is_empty());
    let path = p(&[name]);
    let info = d.vector_info(&path).await.unwrap();
    assert_eq!(info.count, 0);
    assert!(d.list_children(&[]).await.unwrap().iter().any(|n| n.name == name));

    let ins = |id: &str, doc: Option<&str>, emb: Vec<f32>, extra: Value| {
        let mut m = rec(extra);
        m.insert("id".into(), json!(id));
        m.insert("embedding".into(), json!(emb));
        if let Some(doc) = doc {
            m.insert("document".into(), json!(doc));
        }
        RowChange::Insert { values: m }
    };
    let changes = [
        ins("a", Some("alpha text"), vec![1.0, 0.0, 0.0], json!({"k": "x", "n": 1})),
        ins("b", Some("beta text"), vec![0.0, 1.0, 0.0], json!({"k": "y", "n": 2})),
        ins("c", None, vec![0.0, 0.0, 1.0], json!({"k": "x", "n": 3})),
    ];
    let dry = e.m.apply_changes(&e.id, &path, &changes, true, Source::User).await.unwrap();
    assert_eq!(dry.statements.len(), 3);
    assert_eq!(dry.applied, 0);
    assert_eq!(d.vector_info(&path).await.unwrap().count, 0);
    assert_eq!(e.m.apply_changes(&e.id, &path, &changes, false, Source::User).await.unwrap().applied, 3);
    assert_eq!(d.vector_info(&path).await.unwrap().count, 3);
    assert_eq!(d.vector_info(&path).await.unwrap().dimension, 3);
    assert!(e.m.apply_changes(&e.id, &path, &[RowChange::Insert { values: rec(json!({"id": "z", "k": "x"})) }], false, Source::User).await.is_err());

    let r = browse(&e, &[name], BrowseRequest { offset: 0, limit: 10, sort: vec![], filters: vec![flt("k", FilterOp::Eq, json!("x"))] }).await;
    assert_eq!(r.result.rows.len(), 2);
    let r = browse(&e, &[name], BrowseRequest { offset: 0, limit: 10, sort: vec![], filters: vec![flt("n", FilterOp::Gte, json!("2"))] }).await;
    assert_eq!(r.result.rows.len(), 2);

    // update metadata + document
    let upd = RowChange::Update { key: rec(json!({"id": "a"})), set: rec(json!({"k": "z", "document": "alpha v2", "newfield": true})) };
    e.m.apply_changes(&e.id, &path, &[upd], false, Source::User).await.unwrap();
    let pts = d.vector_sample(&path, 10, true).await.unwrap();
    let a = pts.iter().find(|p| p.id == json!("a")).unwrap();
    assert_eq!(a.payload["k"], json!("z"));
    assert_eq!(a.payload["document"], json!("alpha v2"));
    assert_eq!(a.payload["newfield"], json!(true));
    assert_eq!(a.vector.as_deref(), Some(&[1.0, 0.0, 0.0][..]));
    let res = d.vector_search(&path, &VectorSearchRequest { vector: Some(vec![0.0, 1.0, 0.1]), by_id: None, top_k: 1, filter: None }).await.unwrap();
    assert_eq!(res[0].id, json!("b"));

    // delete
    let del = RowChange::Delete { key: rec(json!({"id": "b"})) };
    assert_eq!(e.m.apply_changes(&e.id, &path, &[del.clone()], true, Source::User).await.unwrap().applied, 0);
    assert_eq!(d.vector_info(&path).await.unwrap().count, 3);
    assert_eq!(e.m.apply_changes(&e.id, &path, &[del], false, Source::User).await.unwrap().applied, 1);
    assert_eq!(d.vector_info(&path).await.unwrap().count, 2);

    // console
    let r = run1(&e, "GET /api/v2/heartbeat", None).await;
    assert!(!r.columns.is_empty());
    assert!(matches!(run_err(&e, "GET /api/v2/nope/nope", None).await, Error::NotFound(_) | Error::Query(_)));

    // history includes the applied statements
    let h = e.m.store.list_history(Some(&e.id), None, 100).await.unwrap();
    assert!(h.iter().any(|x| x.query.contains("/delete")));

    // cleanup
    run_ok(&e, &format!("DELETE {CHROMA_ROOT}/{name}"), None).await;
    assert!(!d.list_children(&[]).await.unwrap().iter().any(|n| n.name == name));
}

#[tokio::test]
#[ignore]
async fn chroma_manager_rules() {
    let e = chroma().await;
    let notes = p(&["notes"]);
    let mut cfg = e.m.store.get_connection(&e.id).await.unwrap();
    // read-only
    cfg.read_only = true;
    e.m.save_connection(cfg.clone(), None).await.unwrap();
    let err = e.m.apply_changes(&e.id, &notes, &[RowChange::Delete { key: rec(json!({"id": "note-1"})) }], false, Source::User).await.unwrap_err();
    assert!(matches!(err, Error::ReadOnly(_)));
    assert!(matches!(e.m.ensure_writable(&e.id).await, Err(Error::ReadOnly(_))));
    cfg.read_only = false;
    // MCP read
    cfg.ai_access = AiAccess::Read;
    e.m.save_connection(cfg, None).await.unwrap();
    let mcp = Source::Mcp { client: None };
    let err = e.m.apply_changes(&e.id, &notes, &[RowChange::Delete { key: rec(json!({"id": "note-1"})) }], false, mcp.clone()).await.unwrap_err();
    assert!(matches!(err, Error::ReadOnly(_)));
    e.m.execute(&e.id, "GET /api/v2/heartbeat", eo(None), mcp).await.unwrap();
    assert_eq!(e.m.driver(&e.id).await.unwrap().vector_info(&notes).await.unwrap().count, 6);
}

// ---------------------------------------------------------------------------------------------
// Vector HTTP consoles must be classified by `safety::analyze` (read-only, AI access, confirmation).
// Only scratch collections are touched here, so a missing guard can't damage the seed data.
// ---------------------------------------------------------------------------------------------

#[tokio::test]
#[ignore]
async fn vector_console_safety_classification() {
    for (eng, root) in [("qdrant", "/collections"), ("chroma", CHROMA_ROOT)] {
        let e = if eng == "qdrant" { qdrant().await } else { chroma().await };
        let scratch = format!("kdbtest_safety_{eng}");
        // pure classification
        let del = format!("DELETE {root}/{scratch}");
        let rep = e.m.analyze(&e.id, &del).await.unwrap();
        assert!(rep.writes && rep.destructive, "{eng}: DELETE collection must be destructive: {rep:?}");
        let put = if eng == "qdrant" { format!("PUT {root}/{scratch} {{\"vectors\": {{\"size\": 2, \"distance\": \"Dot\"}}}}") } else { format!("POST {root} {{\"name\": \"{scratch}\"}}") };
        let rep = e.m.analyze(&e.id, &put).await.unwrap();
        assert!(rep.writes && !rep.destructive, "{eng}: creating a collection is a write: {rep:?}");
        let reads = if eng == "qdrant" {
            vec!["GET /collections", "POST /collections/docs/points/search {\"vector\": [1], \"limit\": 1}", "POST /collections/docs/points/scroll {}", "POST /collections/docs/points/count {\"exact\": true}", "POST /collections/docs/points/query {\"query\": [1]}"]
        } else {
            vec!["GET /api/v2/heartbeat", "GET /api/v2/version"]
        };
        for q in reads {
            let rep = e.m.analyze(&e.id, q).await.unwrap();
            assert!(!rep.writes, "{eng}: `{q}` is read-only: {rep:?}");
        }
        let del_points = if eng == "qdrant" { format!("POST {root}/{scratch}/points/delete {{\"points\": [1]}}") } else { format!("POST {root}/some-id/delete {{\"ids\": [\"a\"]}}") };
        assert!(e.m.analyze(&e.id, &del_points).await.unwrap().writes, "{eng}: point delete is a write");

        // behaviour on a scratch collection
        let d = e.m.driver(&e.id).await.unwrap();
        let _ = d.execute(&del, &eo(None)).await;
        e.m.execute(&e.id, &put, eo(None), Source::User).await.unwrap();
        let err = e.m.execute(&e.id, &del, eo(None), Source::User).await.unwrap_err();
        assert!(matches!(err, Error::NeedsConfirmation(_)), "{eng}: {err:?}");
        assert!(d.list_children(&[]).await.unwrap().iter().any(|n| n.name == scratch), "{eng}: unconfirmed delete must not run");

        let mut cfg = e.m.store.get_connection(&e.id).await.unwrap();
        cfg.read_only = true;
        e.m.save_connection(cfg.clone(), None).await.unwrap();
        let err = e.m.execute(&e.id, &del, eo_confirmed(None), Source::User).await.unwrap_err();
        assert!(matches!(err, Error::ReadOnly(_)), "{eng}: read-only must block: {err:?}");
        cfg.read_only = false;
        cfg.ai_access = AiAccess::Read;
        e.m.save_connection(cfg, None).await.unwrap();
        let mcp = Source::Mcp { client: None };
        let err = e.m.execute(&e.id, &del, eo(None), mcp.clone()).await.unwrap_err();
        assert!(matches!(err, Error::ReadOnly(_)), "{eng}: ai_access=read must block writes: {err:?}");
        assert!(d.list_children(&[]).await.unwrap().iter().any(|n| n.name == scratch));
        let mut cfg = e.m.store.get_connection(&e.id).await.unwrap();
        cfg.ai_access = AiAccess::Write;
        e.m.save_connection(cfg, None).await.unwrap();
        e.m.execute(&e.id, &del, eo_confirmed(None), Source::User).await.unwrap();
    }
}

// ---------------------------------------------------------------------------------------------
// Extra edge cases
// ---------------------------------------------------------------------------------------------

#[tokio::test]
#[ignore]
async fn mongo_shell_syntax_variants() {
    let e = mongo().await;
    let ctx = Some("app");
    let n = |r: &QueryResult| cell(r, 0, "count").as_i64().unwrap();
    assert_eq!(n(&run1(&e, "db.getCollection('users').countDocuments({});", ctx).await), 60);
    assert_eq!(n(&run1(&e, "db['users'].countDocuments({})", ctx).await), 60);
    assert_eq!(run1(&e, "db.users.find({}).limit(3).toArray()", ctx).await.rows.len(), 3);
    assert_eq!(run1(&e, "db.users.find({name: 'User 1'}).pretty()", ctx).await.rows.len(), 1);
    assert_eq!(n(&run1(&e, "db.users.find({age: {$gte: NumberInt(60)}}).count()", ctx).await), n(&run1(&e, "db.users.countDocuments({age: {$gte: 60}})", ctx).await));
    assert_eq!(n(&run1(&e, "db.users.countDocuments({email: {$regex: '^user1', $options: 'i'}})", ctx).await), 11);
    assert_eq!(n(&run1(&e, "db.users.countDocuments({createdAt: {$lt: new Date('2024-01-11T00:00:00Z')}})", ctx).await), 9);
    assert_eq!(n(&run1(&e, "db.users.countDocuments({bigCounter: NumberLong('9007199254740993')})", ctx).await), 60);
    assert_eq!(n(&run1(&e, "db.users.countDocuments({balance: {$gt: NumberDecimal('500')}})", ctx).await).min(60) > 0, true);
    let one = run1(&e, "db.users.findOne({email: 'user2@example.test'})", ctx).await;
    let oid = cell(&one, 0, "_id")["$oid"].as_str().unwrap().to_string();
    assert_eq!(n(&run1(&e, &format!("db.users.countDocuments({{_id: ObjectId('{oid}')}})"), ctx).await), 1);
    assert_eq!(n(&run1(&e, &format!("db.users.countDocuments({{_id: {{\"$oid\": \"{oid}\"}}}})"), ctx).await), 1);
    // JSON-style multi-line commands and comments
    let r = run1(&e, "/* block */ db.users.find(\n  { active: true },\n  { email: 1 }\n).sort({ email: 1 }).limit(2) // trailing", ctx).await;
    assert_eq!(r.rows.len(), 2);
    // single trailing-comma documents
    assert_eq!(n(&run1(&e, "db.users.countDocuments({name: 'User 1',})", ctx).await), 1);
    // aggregate with $lookup / $unwind / $project across collections
    let r = run1(&e, "db.events.aggregate([{$match: {type: 'login'}}, {$limit: 5}, {$lookup: {from: 'users', localField: 'userId', foreignField: '_id', as: 'u'}}, {$unwind: '$u'}, {$project: {_id: 0, email: '$u.email', type: 1}}])", ctx).await;
    assert_eq!(r.rows.len(), 5);
    assert!(cell(&r, 0, "email").as_str().unwrap().ends_with("@example.test"));
    // $out / $merge are writes
    for q in ["db.users.aggregate([{$out: 'x'}])", "db.users.aggregate([{$merge: {into: 'x'}}])", "db.users.updateMany({}, {$set: {a: 1}})", "db.users.drop()", "db.users.createIndex({a: 1})"] {
        assert!(e.m.analyze(&e.id, q).await.unwrap().writes, "{q}");
    }
    for q in ["db.users.find({})", "db.users.aggregate([{$match: {}}])", "db.users.countDocuments({})", "db.users.distinct('a')", "show collections", "db.users.getIndexes()"] {
        let r = e.m.analyze(&e.id, q).await.unwrap();
        assert!(!r.writes, "{q}: {r:?}");
    }
    // unicode + special characters survive a write/read cycle
    let c = "unicode";
    let sc = Some(MONGO_SCRATCH);
    run_ok(&e, &format!("db.{c}.drop()"), sc).await;
    run(&e, &format!(r#"db.{c}.insertOne({{s: "héllo 日本 ✓ \"q\" \\ \n tab\t"}})"#), sc).await;
    let r = browse(&e, &[MONGO_SCRATCH, c], req(0, 5)).await;
    assert_eq!(cell(&r.result, 0, "s"), json!("héllo 日本 ✓ \"q\" \\ \n tab\t"));
    run_ok(&e, &format!("db.{c}.drop()"), sc).await;
}

#[tokio::test]
#[ignore]
async fn mongo_empty_and_missing_collections() {
    let e = mongo().await;
    let d = e.m.driver(&e.id).await.unwrap();
    // a collection that doesn't exist browses as empty rather than failing
    let r = browse(&e, &[MONGO_SCRATCH, "does_not_exist"], req(0, 10)).await;
    assert_eq!(r.total_rows, Some(0));
    assert!(r.result.rows.is_empty() && !r.result.truncated);
    let t = d.describe(&p(&[MONGO_SCRATCH, "does_not_exist"])).await.unwrap();
    assert_eq!(t.columns[0].name, "_id", "an empty collection still shows _id");
    assert!(d.describe(&p(&["only-db"])).await.is_err());
    // empty collection created explicitly appears in the tree with count 0
    run_ok(&e, "db.empty_one.drop()", Some(MONGO_SCRATCH)).await;
    run(&e, r#"{"create": "empty_one"}"#, Some(MONGO_SCRATCH)).await;
    let colls = d.list_children(&p(&[MONGO_SCRATCH])).await.unwrap();
    assert_eq!(colls.iter().find(|n| n.name == "empty_one").unwrap().detail.as_deref(), Some("0"));
    run_ok(&e, "db.empty_one.drop()", Some(MONGO_SCRATCH)).await;
}

#[tokio::test]
#[ignore]
async fn redis_other_databases_and_stream_console() {
    let e = redis().await;
    let d = e.m.driver(&e.id).await.unwrap();
    let k = "kdbtest:db3:key";
    let path = p(&["3", k]);
    d.set_key(&path, &ki(k, "string", Some(100), json!("in db 3"))).await.unwrap();
    assert_eq!(d.inspect_key(&path).await.unwrap().value, json!("in db 3"));
    assert!(matches!(d.inspect_key(&kp(k)).await, Err(Error::NotFound(_))), "not visible in db 0");
    let spaces = d.list_children(&[]).await.unwrap();
    let db3 = spaces.iter().find(|n| n.name == "3").expect("db 3 listed once it has keys");
    assert_eq!(db3.detail.as_deref(), Some("1"));
    let root = d.list_children(&p(&["3"])).await.unwrap();
    assert_eq!(root[0].name, "kdbtest:");
    let (nodes, _) = d.scan_keys("3", "*", "", 10).await.unwrap();
    assert_eq!(nodes.len(), 1);
    assert_eq!(nodes[0].path, p(&["3", k]));
    d.delete_key(&path).await.unwrap();
    let spaces = d.list_children(&[]).await.unwrap();
    assert!(spaces.iter().all(|n| n.name != "3"));

    // streams through the console
    let r = run1(&e, "XRANGE events:orders - +", Some("0")).await;
    assert_eq!(r.rows.len(), 2);
    let r = run1(&e, "XLEN events:orders", Some("0")).await;
    assert_eq!(r.rows[0][0], json!(2));
    // type / object style commands
    let r = run1(&e, "TYPE leaderboard", Some("0")).await;
    assert_eq!(r.rows[0][0], json!("zset"));
    let r = run1(&e, "SMEMBERS tags:post:1", Some("0")).await;
    assert_eq!(r.rows.len(), 3);
    let r = run1(&e, "HGETALL user:1:profile", Some("0")).await;
    assert_eq!(r.rows.len(), 4);
    let r = run1(&e, "SCAN 0 MATCH user:1:* COUNT 100", Some("0")).await;
    assert!(!r.rows.is_empty());
    let r = run1(&e, "CONFIG GET maxmemory", Some("0")).await;
    assert_eq!(r.columns.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["field", "value"]);
    // context db from ExecOptions
    run(&e, "SET kdbtest:ctx 1", Some("2")).await;
    assert_eq!(run1(&e, "GET kdbtest:ctx", Some("2")).await.rows[0][0], json!("1"));
    assert_eq!(run1(&e, "GET kdbtest:ctx", Some("0")).await.rows[0][0], Value::Null);
    run(&e, "DEL kdbtest:ctx", Some("2")).await;
    assert!(matches!(run_err(&e, "GET x", Some("notanumber")).await, Error::NotFound(_) | Error::Query(_)));
}

#[tokio::test]
#[ignore]
async fn mongo_exotic_types_render() {
    let e = mongo().await;
    let sc = Some(MONGO_SCRATCH);
    let c = "exotic";
    run_ok(&e, &format!("db.{c}.drop()"), sc).await;
    run(&e, &format!(r#"db.{c}.insertOne({{_id: 1, bin: BinData(0, "aGVsbG8="), uuid: UUID("123e4567-e89b-12d3-a456-426614174000"), re: /ab+c/i, ts: Timestamp(1, 2), dbl: 1.5, i: NumberInt(3), nul: null, nan: NaN}})"#), sc).await;
    let r = browse(&e, &[MONGO_SCRATCH, c], req(0, 5)).await;
    eprintln!("{:#?}", r.result.rows[0]);
    eprintln!("{:?}", r.result.columns.iter().map(|c| (&c.name, &c.data_type)).collect::<Vec<_>>());
    assert_eq!(cell(&r.result, 0, "dbl"), json!(1.5));
    assert_eq!(cell(&r.result, 0, "i"), json!(3));
    assert_eq!(cell(&r.result, 0, "bin")["$binary"]["base64"], json!("aGVsbG8="));
    // round trip: writing the displayed values back with apply_changes keeps their types
    let upd = RowChange::Update { key: rec(json!({"_id": 1})), set: rec(json!({"bin": cell(&r.result, 0, "bin"), "uuid": cell(&r.result, 0, "uuid"), "ts": cell(&r.result, 0, "ts"), "re": cell(&r.result, 0, "re")})) };
    e.m.apply_changes(&e.id, &p(&[MONGO_SCRATCH, c]), &[upd], false, Source::User).await.unwrap();
    let r2 = browse(&e, &[MONGO_SCRATCH, c], req(0, 5)).await;
    for col in ["bin", "uuid", "ts", "re"] {
        assert_eq!(cell(&r.result, 0, col), cell(&r2.result, 0, col), "{col}");
        assert_eq!(r.result.columns[ci(&r.result, col)].data_type, r2.result.columns[ci(&r2.result, col)].data_type, "{col} type");
    }
    run_ok(&e, &format!("db.{c}.drop()"), sc).await;
}
