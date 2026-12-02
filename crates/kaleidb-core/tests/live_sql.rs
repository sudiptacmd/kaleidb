//! Live SQL tests that drive `Manager` the way the desktop app does.
//!
//! Run: `source scripts/testdb/env.sh; cargo test -p kaleidb-core --test live_sql -- --ignored --test-threads=2`
//! Needs KALEIDB_TEST_PG_URL and KALEIDB_TEST_MYSQL_URL (MariaDB) and the data from scripts/testdb/seed.sh.
//! Tests that mutate use their own `kdb_test_*` objects and drop them afterwards; seeded tables are only read.
use kaleidb_core::model::*;
use kaleidb_core::{Error, Manager, Source, Store};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

// ---------------------------------------------------------------------------------------------
// Harness
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Debug)]
enum Flavor {
    Pg,
    My,
    Lite,
}

struct Env {
    m: Arc<Manager>,
    id: String,
    tag: String,
    f: Flavor,
    /// Schema (pg) / database (mysql); empty for sqlite.
    ns: String,
    dir: std::path::PathBuf,
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn tmpdir(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("kdb-live-{name}-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn base_cfg(id: &str, kind: DbKind) -> ConnectionConfig {
    serde_json::from_value(json!({
        "id": id, "name": id, "kind": kind, "env": "local", "readOnly": false, "aiAccess": "write",
        "options": {"passwordStorage": "session"}
    }))
    .unwrap()
}

fn url_cfg(id: &str, kind: DbKind, var: &str) -> (ConnectionConfig, String) {
    let raw = std::env::var(var).unwrap_or_else(|_| panic!("{var} not set (source scripts/testdb/env.sh)"));
    let u = url::Url::parse(&raw).unwrap();
    let mut c = base_cfg(id, kind);
    c.host = u.host_str().map(String::from);
    c.port = u.port();
    c.user = Some(u.username().to_string());
    c.database = Some(u.path().trim_start_matches('/').to_string());
    (c, u.password().unwrap_or_default().to_string())
}

fn opts(q: &str) -> ExecOptions {
    ExecOptions { query_id: q.into(), limit: 1000, confirmed_destructive: true, context: None }
}

impl Env {
    async fn open(tag: &str, f: Flavor, kind: DbKind, var: &str, ns: &str) -> Env {
        let dir = tmpdir(tag);
        let store = Store::open(dir.join("home")).await.unwrap();
        let m = Manager::open(store).await.unwrap();
        let id = format!("c-{tag}");
        let (cfg, pw) = url_cfg(&id, kind, var);
        m.save_connection(cfg, Some(pw)).await.unwrap();
        Env { m, id, tag: tag.into(), f, ns: ns.into(), dir }
    }

    async fn pg() -> Env {
        Env::open("pg", Flavor::Pg, DbKind::Postgres, "KALEIDB_TEST_PG_URL", "public").await
    }

    async fn my(kind: DbKind) -> Env {
        let tag = if kind == DbKind::Mariadb { "mariadb" } else { "mysql" };
        Env::open(tag, Flavor::My, kind, "KALEIDB_TEST_MYSQL_URL", "kaleidb").await
    }

    /// Fresh sqlite file populated with the same shape as the seeded server schema.
    async fn lite() -> Env {
        let dir = tmpdir("sqlite");
        let file = dir.join("data.db");
        {
            use sqlx::ConnectOptions;
            let o = sqlx::sqlite::SqliteConnectOptions::new().filename(&file).create_if_missing(true).foreign_keys(true);
            let mut c = o.connect().await.unwrap();
            for ddl in [
                "CREATE TABLE users (id INTEGER PRIMARY KEY, uuid TEXT NOT NULL, email TEXT NOT NULL UNIQUE, name TEXT, age INTEGER, balance NUMERIC, external_ref INTEGER, profile TEXT, avatar BLOB, created_at TEXT NOT NULL, last_login TEXT)",
                "CREATE TABLE teams (id INTEGER PRIMARY KEY, name TEXT NOT NULL, founded TEXT)",
                "CREATE TABLE team_members (team_id INTEGER NOT NULL REFERENCES teams(id), user_id INTEGER NOT NULL REFERENCES users(id), role TEXT, joined_at TEXT, PRIMARY KEY (team_id, user_id))",
                "CREATE TABLE products (id INTEGER PRIMARY KEY, sku TEXT NOT NULL UNIQUE, name TEXT NOT NULL, category TEXT, price NUMERIC NOT NULL, attributes TEXT)",
                "CREATE TABLE orders (id INTEGER PRIMARY KEY, user_id INTEGER NOT NULL REFERENCES users(id), status TEXT NOT NULL, total NUMERIC NOT NULL DEFAULT 0, placed_at TEXT NOT NULL, shipping TEXT, note TEXT)",
                "CREATE INDEX orders_user_id_idx ON orders (user_id)",
                "CREATE TABLE order_items (id INTEGER PRIMARY KEY AUTOINCREMENT, order_id INTEGER NOT NULL REFERENCES orders(id), product_id INTEGER NOT NULL REFERENCES products(id), quantity INTEGER NOT NULL, unit_price NUMERIC NOT NULL)",
                "CREATE VIEW user_order_summary AS SELECT u.id AS user_id, u.email, COUNT(o.id) AS order_count, COALESCE(SUM(o.total), 0) AS total_spent FROM users u LEFT JOIN orders o ON o.user_id = u.id GROUP BY u.id, u.email",
            ] {
                sqlx::query(ddl).execute(&mut c).await.unwrap();
            }
            for g in 1..=120i64 {
                let name = if g % 7 == 0 { None } else { Some(format!("User {g}")) };
                let age = if g % 5 == 0 { None } else { Some(18 + (g * 3) % 60) };
                let last = if g % 4 == 0 { None } else { Some(format!("2026-01-{:02}T10:00:00", g % 28 + 1)) };
                sqlx::query("INSERT INTO users VALUES (?,?,?,?,?,?,?,?,?,?,?)")
                    .bind(g)
                    .bind(format!("00000000-0000-0000-0000-{g:012}"))
                    .bind(format!("user{g}@example.test"))
                    .bind(name)
                    .bind(age)
                    .bind(((g as f64 * 13.37) % 1000.0 * 100.0).round() / 100.0)
                    .bind(9007199254740992i64 + g)
                    .bind(format!("{{\"plan\":\"{}\"}}", if g % 3 == 0 { "pro" } else { "free" }))
                    .bind((g as u32).to_be_bytes().to_vec())
                    .bind(format!("2025-12-{:02}T08:30:00.123", g % 28 + 1))
                    .bind(last)
                    .execute(&mut c)
                    .await
                    .unwrap();
            }
            for t in 1..=6i64 {
                sqlx::query("INSERT INTO teams VALUES (?,?,?)").bind(t).bind(format!("Team {t}")).bind(Option::<String>::None).execute(&mut c).await.unwrap();
            }
            for p in 1..=30i64 {
                sqlx::query("INSERT INTO products VALUES (?,?,?,?,?,?)")
                    .bind(p).bind(format!("SKU-{p:04}")).bind(format!("Product {p}")).bind(["books", "tools", "toys"][(p % 3) as usize]).bind(p as f64 * 1.5 + 1.0).bind("{}")
                    .execute(&mut c).await.unwrap();
            }
            for o in 1..=150i64 {
                sqlx::query("INSERT INTO orders VALUES (?,?,?,?,?,?,?)")
                    .bind(o).bind((o * 7) % 120 + 1).bind(["pending", "paid", "shipped", "cancelled"][(o % 4) as usize]).bind(o as f64)
                    .bind("2026-01-01T00:00:00").bind(if o % 3 == 0 { None } else { Some("{\"city\":\"X\"}") }).bind(if o % 4 == 0 { None } else { Some(format!("order {o}")) })
                    .execute(&mut c).await.unwrap();
            }
            for i in 1..=180i64 {
                sqlx::query("INSERT INTO order_items (order_id, product_id, quantity, unit_price) VALUES (?,?,?,?)")
                    .bind((i - 1) % 150 + 1).bind(i % 30 + 1).bind(1 + i % 4).bind(2.5f64).execute(&mut c).await.unwrap();
            }
        }
        let store = Store::open(dir.join("home")).await.unwrap();
        let m = Manager::open(store).await.unwrap();
        let mut cfg = base_cfg("c-sqlite", DbKind::Sqlite);
        cfg.file = Some(file.to_str().unwrap().into());
        m.save_connection(cfg, None).await.unwrap();
        Env { m, id: "c-sqlite".into(), tag: "sqlite".into(), f: Flavor::Lite, ns: String::new(), dir }
    }

    fn p(&self, table: &str) -> Vec<String> {
        if self.f == Flavor::Lite { vec![table.into()] } else { vec![self.ns.clone(), table.into()] }
    }

    fn scratch(&self, base: &str) -> String {
        format!("kdb_test_{base}_{}", self.tag)
    }

    /// Runs statements as the user with destructive operations pre-confirmed.
    async fn run(&self, sql: &str) -> Vec<QueryResult> {
        self.m.execute(&self.id, sql, opts("t"), Source::User).await.unwrap_or_else(|e| panic!("{sql}\n  -> {e}"))
    }

    async fn run_err(&self, sql: &str) -> Error {
        self.m.execute(&self.id, sql, opts("t"), Source::User).await.expect_err(sql)
    }

    async fn rows(&self, sql: &str) -> Vec<Vec<Value>> {
        self.run(sql).await.remove(0).rows
    }

    async fn scalar(&self, sql: &str) -> Value {
        self.rows(sql).await[0][0].clone()
    }

    async fn count(&self, sql: &str) -> i64 {
        num(&self.scalar(sql).await)
    }

    async fn fetch(&self, table: &str, req: BrowseRequest) -> BrowseResult {
        self.m.driver(&self.id).await.unwrap().fetch_rows(&self.p(table), &req).await.unwrap_or_else(|e| panic!("fetch {table}: {e}"))
    }

    async fn drop_scratch(&self, table: &str) {
        let _ = self.m.execute(&self.id, &format!("DROP TABLE IF EXISTS {table}"), opts("t"), Source::User).await;
    }

    /// Saves another connection to the same server/file with a tweak (read-only, AI access, ...).
    async fn variant(&self, suffix: &str, tweak: impl FnOnce(&mut ConnectionConfig)) -> String {
        let id = format!("{}-{suffix}", self.id);
        let mut cfg = self.m.store.get_connection(&self.id).await.unwrap();
        cfg.id = id.clone();
        tweak(&mut cfg);
        let pw = match self.f {
            Flavor::Pg => url_cfg("x", DbKind::Postgres, "KALEIDB_TEST_PG_URL").1,
            Flavor::My => url_cfg("x", DbKind::Mysql, "KALEIDB_TEST_MYSQL_URL").1,
            Flavor::Lite => String::new(),
        };
        self.m.save_connection(cfg, Some(pw)).await.unwrap();
        id
    }
}

fn num(v: &Value) -> i64 {
    match v {
        Value::Number(n) => n.as_i64().unwrap_or_else(|| n.as_f64().unwrap() as i64),
        Value::String(s) => s.parse().unwrap_or_else(|_| panic!("not a number: {s}")),
        other => panic!("not a number: {other}"),
    }
}

fn s(v: &Value) -> &str {
    v.as_str().unwrap_or_else(|| panic!("not a string: {v}"))
}

fn ids(rows: &[Vec<Value>], col: usize) -> Vec<i64> {
    rows.iter().map(|r| num(&r[col])).collect()
}

fn col_idx(r: &QueryResult, name: &str) -> usize {
    r.columns.iter().position(|c| c.name == name).unwrap_or_else(|| panic!("no column {name} in {:?}", r.columns.iter().map(|c| &c.name).collect::<Vec<_>>()))
}

fn is_iso(v: &Value) -> bool {
    let Some(t) = v.as_str() else { return false };
    chrono::DateTime::parse_from_rfc3339(t).is_ok() || chrono::NaiveDateTime::parse_from_str(t, "%Y-%m-%dT%H:%M:%S%.f").is_ok()
}

fn req(offset: u64, limit: u64) -> BrowseRequest {
    BrowseRequest { offset, limit, sort: vec![], filters: vec![] }
}

fn flt(column: &str, op: FilterOp, value: Option<Value>) -> Filter {
    Filter { column: column.into(), op, value }
}

fn sort(column: &str, dir: SortDir) -> Sort {
    Sort { column: column.into(), dir }
}

fn set<const N: usize>(items: [(&str, Value); N]) -> Record {
    items.into_iter().map(|(k, v)| (k.to_string(), v)).collect::<BTreeMap<_, _>>()
}

// ---------------------------------------------------------------------------------------------
// Catalog
// ---------------------------------------------------------------------------------------------

async fn t_catalog(e: &Env) {
    // connect / ping
    let r = e.m.connect(&e.id).await.unwrap();
    assert!(r.ok, "{:?}", r.error);
    let v = r.server_version.clone().unwrap();
    match e.f {
        Flavor::Pg => assert!(v.starts_with("PostgreSQL"), "{v}"),
        Flavor::My => assert!(v.contains("MariaDB") || v.contains("MySQL"), "{v}"),
        Flavor::Lite => assert!(v.to_lowercase().contains("sqlite"), "{v}"),
    }
    assert!(r.latency_ms.is_some());
    let d = e.m.driver(&e.id).await.unwrap();
    assert!(d.ping().await.unwrap().ok);
    // unsaved config test
    let cfg = e.m.store.get_connection(&e.id).await.unwrap();
    assert!(e.m.test(&cfg, None).await.ok || e.f != Flavor::Lite);

    // level 0
    let top = d.list_children(&[]).await.unwrap();
    let names: Vec<&str> = top.iter().map(|n| n.name.as_str()).collect();
    let tables = ["order_items", "orders", "products", "team_members", "teams", "users"];
    match e.f {
        Flavor::Pg => {
            assert!(names.contains(&"public"));
            assert!(!names.contains(&"pg_catalog") && !names.contains(&"information_schema"));
            assert!(top.iter().all(|n| n.kind == NodeKind::Schema && n.has_children && n.path == vec![n.name.clone()]));
            assert_eq!(top[0].name, "public");
        }
        Flavor::My => {
            assert!(names.contains(&"kaleidb"));
            for sys in ["information_schema", "mysql", "performance_schema", "sys"] {
                assert!(!names.contains(&sys), "{sys} listed");
            }
            assert!(top.iter().all(|n| n.kind == NodeKind::Database));
            let k = top.iter().find(|n| n.name == "kaleidb").unwrap();
            assert!(k.detail.as_deref().unwrap_or("").contains("tables"), "{:?}", k.detail);
        }
        Flavor::Lite => {
            for t in tables {
                assert!(names.contains(&t), "{t} missing in {names:?}");
            }
            assert!(!names.iter().any(|n| n.starts_with("sqlite_")));
        }
    }

    // level 1: tables and views
    let level1 = if e.f == Flavor::Lite { top.clone() } else { d.list_children(&[e.ns.clone()]).await.unwrap() };
    for t in tables {
        let n = level1.iter().find(|n| n.name == t).unwrap_or_else(|| panic!("{t} missing"));
        assert_eq!(n.kind, NodeKind::Table);
        assert_eq!(n.path, e.p(t));
        assert!(n.has_children);
    }
    let view = level1.iter().find(|n| n.name == "user_order_summary").expect("view listed");
    assert_eq!(view.kind, NodeKind::View);

    // row estimates appear once statistics exist
    match e.f {
        Flavor::Pg => {
            e.run("ANALYZE users").await;
        }
        Flavor::My => {
            e.run("ANALYZE TABLE users").await;
        }
        Flavor::Lite => {}
    }
    if e.f != Flavor::Lite {
        let level1 = d.list_children(&[e.ns.clone()]).await.unwrap();
        let users = level1.iter().find(|n| n.name == "users").unwrap();
        assert!(users.detail.is_some(), "users should show a row estimate");
        let info = d.describe(&e.p("users")).await.unwrap();
        let est = info.row_estimate.expect("row estimate");
        assert!((100..=140).contains(&est), "estimate {est}");
    }

    // level 2: columns
    let cols = d.list_children(&e.p("users")).await.unwrap();
    let cn: Vec<&str> = cols.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(cn, ["id", "uuid", "email", "name", "age", "balance", "external_ref", "profile", "avatar", "created_at", "last_login"]);
    assert!(cols.iter().all(|c| c.kind == NodeKind::Column && !c.has_children && c.detail.is_some()));
    assert_eq!(cols[0].path, [e.p("users"), vec!["id".to_string()]].concat());
    // columns of a view
    let vcols = d.list_children(&e.p("user_order_summary")).await.unwrap();
    assert_eq!(vcols.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["user_id", "email", "order_count", "total_spent"]);

    // describe
    let u = d.describe(&e.p("users")).await.unwrap();
    assert_eq!(u.path, e.p("users"));
    assert_eq!(u.kind, NodeKind::Table);
    assert_eq!(u.primary_key, ["id"]);
    assert!(u.columns[0].is_primary_key && !u.columns[0].nullable);
    assert!(u.columns.iter().find(|c| c.name == "name").unwrap().nullable);
    assert!(!u.columns.iter().find(|c| c.name == "email").unwrap().nullable);
    assert!(u.columns.iter().all(|c| !c.data_type.is_empty()));
    let email_idx = u.indexes.iter().find(|i| i.columns == ["email"]).expect("unique email index");
    assert!(email_idx.unique && !email_idx.primary);
    let pk_idx = u.indexes.iter().find(|i| i.primary);
    if e.f != Flavor::Lite {
        assert_eq!(pk_idx.expect("primary index").columns, ["id"]);
    }
    let ddl = u.ddl.clone().expect("ddl");
    assert!(ddl.to_uppercase().contains("CREATE TABLE") && ddl.contains("email"), "{ddl}");

    let orders = d.describe(&e.p("orders")).await.unwrap();
    let fk = orders.columns.iter().find(|c| c.name == "user_id").unwrap().foreign_key.clone().expect("orders.user_id fk");
    assert_eq!((fk.path, fk.column.as_str()), (e.p("users"), "id"));
    assert!(orders.indexes.iter().any(|i| i.columns == ["user_id"]));
    let oi = d.describe(&e.p("order_items")).await.unwrap();
    let fk = |t: &TableInfo, c: &str| t.columns.iter().find(|x| x.name == c).unwrap().foreign_key.clone();
    assert_eq!(fk(&oi, "order_id").unwrap().path, e.p("orders"));
    assert_eq!(fk(&oi, "product_id").unwrap().path, e.p("products"));
    assert_eq!(oi.primary_key, ["id"]);
    let tm = d.describe(&e.p("team_members")).await.unwrap();
    assert_eq!(tm.primary_key, ["team_id", "user_id"]);
    assert_eq!(fk(&tm, "team_id").unwrap().path, e.p("teams"));
    assert_eq!(fk(&tm, "user_id").unwrap().path, e.p("users"));
    assert!(tm.columns.iter().find(|c| c.name == "team_id").unwrap().is_primary_key);

    let v = d.describe(&e.p("user_order_summary")).await.unwrap();
    assert_eq!(v.kind, NodeKind::View);
    assert_eq!(v.columns.len(), 4);
    assert!(v.row_estimate.is_none() || e.f == Flavor::Lite);

    assert!(matches!(d.describe(&e.p("kdb_no_such_table")).await, Err(Error::NotFound(_) | Error::Query(_))));
    assert!(d.list_children(&["a".into(), "b".into(), "c".into(), "d".into()]).await.is_err());

    // describe_schema
    let all = if e.f == Flavor::Lite { d.describe_schema(&[]).await.unwrap() } else { d.describe_schema(&[e.ns.clone()]).await.unwrap() };
    let by: BTreeMap<String, &TableInfo> = all.iter().map(|t| (t.path.last().unwrap().clone(), t)).collect();
    for t in tables {
        assert!(by.contains_key(t), "describe_schema lacks {t}");
    }
    assert!(by.contains_key("user_order_summary") || e.f == Flavor::Lite);
    let edge = |t: &str, c: &str| by[t].columns.iter().find(|x| x.name == c).unwrap().foreign_key.clone().map(|f| (f.path, f.column));
    assert_eq!(edge("orders", "user_id"), Some((e.p("users"), "id".into())));
    assert_eq!(edge("order_items", "order_id"), Some((e.p("orders"), "id".into())));
    assert_eq!(edge("order_items", "product_id"), Some((e.p("products"), "id".into())));
    assert_eq!(edge("team_members", "team_id"), Some((e.p("teams"), "id".into())));
    assert_eq!(edge("team_members", "user_id"), Some((e.p("users"), "id".into())));
    assert_eq!(edge("users", "id"), None);
    assert_eq!(by["users"].primary_key, ["id"]);
    assert_eq!(by["users"].columns.len(), 11);
}

// ---------------------------------------------------------------------------------------------
// fetch_rows
// ---------------------------------------------------------------------------------------------

async fn t_fetch(e: &Env) {
    // paging
    let r = e.fetch("users", BrowseRequest { sort: vec![sort("id", SortDir::Asc)], ..req(0, 10) }).await;
    assert_eq!(ids(&r.result.rows, 0), (1..=10).collect::<Vec<_>>());
    assert_eq!(r.total_rows, Some(120));
    assert_eq!(r.result.columns.len(), 11);
    assert_eq!(r.result.columns[0].name, "id");
    assert!(r.result.statement.as_deref().unwrap().to_uppercase().contains("SELECT"));
    let r = e.fetch("users", BrowseRequest { sort: vec![sort("id", SortDir::Asc)], ..req(10, 10) }).await;
    assert_eq!(ids(&r.result.rows, 0), (11..=20).collect::<Vec<_>>());
    let r = e.fetch("users", BrowseRequest { sort: vec![sort("id", SortDir::Desc)], ..req(115, 10) }).await;
    assert_eq!(ids(&r.result.rows, 0), vec![5, 4, 3, 2, 1]);
    let r = e.fetch("users", req(500, 10)).await;
    assert!(r.result.rows.is_empty());
    assert_eq!(r.total_rows, Some(120));
    assert_eq!(r.result.columns.len(), 11, "columns even for an empty page");
    let r = e.fetch("users", req(0, 1000)).await;
    assert_eq!(r.result.rows.len(), 120);
    assert!(!r.result.truncated);

    // multi-column sort vs independent query
    let r = e
        .fetch("users", BrowseRequest { sort: vec![sort("age", SortDir::Desc), sort("id", SortDir::Asc)], ..req(5, 20) })
        .await;
    let want = e.rows("SELECT id FROM users ORDER BY age DESC, id ASC LIMIT 20 OFFSET 5").await;
    assert_eq!(ids(&r.result.rows, 0), ids(&want, 0));
    let ages: Vec<i64> = r.result.rows.iter().filter_map(|x| x[4].as_i64()).collect();
    assert!(ages.windows(2).all(|w| w[0] >= w[1]), "{ages:?}");
    let r = e
        .fetch("orders", BrowseRequest { sort: vec![sort("status", SortDir::Asc), sort("total", SortDir::Desc), sort("id", SortDir::Asc)], ..req(0, 30) })
        .await;
    let want = e.rows("SELECT id FROM orders ORDER BY status ASC, total DESC, id ASC LIMIT 30").await;
    assert_eq!(ids(&r.result.rows, 0), ids(&want, 0));
    // sorting by a reserved-ish / mixed-case name needs quoting
    let r = e.fetch("users", BrowseRequest { sort: vec![sort("created_at", SortDir::Desc), sort("id", SortDir::Asc)], ..req(0, 3) }).await;
    assert_eq!(r.result.rows.len(), 3);

    // filters, each verified against an independent count / id list
    let check = |filters: Vec<Filter>, table: &'static str, where_sql: &'static str| async move {
        let r = e.fetch(table, BrowseRequest { sort: vec![sort("id", SortDir::Asc)], filters: filters.clone(), ..req(0, 1000) }).await;
        let want = e.rows(&format!("SELECT id FROM {table} WHERE {where_sql} ORDER BY id")).await;
        assert_eq!(ids(&r.result.rows, 0), ids(&want, 0), "{filters:?} / {where_sql}");
        assert_eq!(r.total_rows, Some(want.len() as i64), "total_rows for {where_sql}");
        want.len()
    };
    assert_eq!(check(vec![flt("id", FilterOp::Eq, Some(json!(5)))], "users", "id = 5").await, 1);
    assert_eq!(check(vec![flt("id", FilterOp::Eq, Some(json!("5")))], "users", "id = 5").await, 1);
    assert_eq!(check(vec![flt("name", FilterOp::Eq, Some(json!("User 3")))], "users", "name = 'User 3'").await, 1);
    assert_eq!(check(vec![flt("name", FilterOp::Eq, Some(Value::Null))], "users", "name IS NULL").await, 17);
    assert_eq!(check(vec![flt("name", FilterOp::Eq, None)], "users", "name IS NULL").await, 17);
    assert_eq!(check(vec![flt("status", FilterOp::Neq, Some(json!("paid")))], "orders", "status <> 'paid'").await, 112);
    assert_eq!(check(vec![flt("name", FilterOp::Neq, Some(Value::Null))], "users", "name IS NOT NULL").await, 103);
    check(vec![flt("age", FilterOp::Gt, Some(json!(50)))], "users", "age > 50").await;
    check(vec![flt("age", FilterOp::Gte, Some(json!(50)))], "users", "age >= 50").await;
    check(vec![flt("age", FilterOp::Lt, Some(json!(30)))], "users", "age < 30").await;
    check(vec![flt("age", FilterOp::Lte, Some(json!(30)))], "users", "age <= 30").await;
    check(vec![flt("age", FilterOp::Gte, Some(json!("50")))], "users", "age >= 50").await;
    check(vec![flt("total", FilterOp::Gt, Some(json!(100.5)))], "orders", "total > 100.5").await;
    check(vec![flt("created_at", FilterOp::Gt, Some(json!("2020-01-01")))], "users", "created_at > '2020-01-01'").await;
    check(vec![flt("email", FilterOp::Contains, Some(json!("ser1")))], "users", "email LIKE '%ser1%'").await;
    check(vec![flt("email", FilterOp::Contains, Some(json!("SER1")))], "users", "email LIKE '%ser1%'").await;
    check(vec![flt("email", FilterOp::StartsWith, Some(json!("user12")))], "users", "email LIKE 'user12%'").await;
    check(vec![flt("email", FilterOp::EndsWith, Some(json!("9@example.test")))], "users", "email LIKE '%9@example.test'").await;
    // LIKE metacharacters in the value are literal
    assert_eq!(check(vec![flt("name", FilterOp::Contains, Some(json!("%")))], "users", "1 = 0").await, 0);
    assert_eq!(check(vec![flt("name", FilterOp::Contains, Some(json!("r_")))], "users", "1 = 0").await, 0);
    assert_eq!(check(vec![flt("name", FilterOp::StartsWith, Some(json!("User 1_")))], "users", "1 = 0").await, 0);
    assert_eq!(check(vec![flt("name", FilterOp::Contains, Some(json!("\\")))], "users", "1 = 0").await, 0);
    assert_eq!(check(vec![flt("name", FilterOp::Contains, Some(json!("'; DROP TABLE users; --")))], "users", "1 = 0").await, 0);
    assert_eq!(check(vec![flt("name", FilterOp::IsNull, None)], "users", "name IS NULL").await, 17);
    assert_eq!(check(vec![flt("name", FilterOp::NotNull, None)], "users", "name IS NOT NULL").await, 103);
    assert_eq!(check(vec![flt("id", FilterOp::In, Some(json!([1, 2, 3, 500])))], "users", "id IN (1,2,3)").await, 3);
    assert_eq!(check(vec![flt("id", FilterOp::In, Some(json!("4, 5,6")))], "users", "id IN (4,5,6)").await, 3);
    assert_eq!(check(vec![flt("status", FilterOp::In, Some(json!(["paid", "shipped"])))], "orders", "status IN ('paid','shipped')").await, 76);
    assert_eq!(check(vec![flt("id", FilterOp::In, Some(json!([])))], "users", "1 = 0").await, 0);
    check(vec![flt("", FilterOp::Raw, Some(json!("age > 30 AND name IS NOT NULL")))], "users", "age > 30 AND name IS NOT NULL").await;
    check(vec![flt("age > 30 OR id = 1;", FilterOp::Raw, None)], "users", "age > 30 OR id = 1").await;
    // filters combine with AND, and with sort + paging
    check(
        vec![flt("age", FilterOp::Gte, Some(json!(30))), flt("name", FilterOp::NotNull, None), flt("email", FilterOp::Contains, Some(json!("1")))],
        "users",
        "age >= 30 AND name IS NOT NULL AND email LIKE '%1%'",
    )
    .await;
    let r = e
        .fetch(
            "orders",
            BrowseRequest { sort: vec![sort("id", SortDir::Desc)], filters: vec![flt("status", FilterOp::Eq, Some(json!("paid")))], ..req(5, 5) },
        )
        .await;
    let want = e.rows("SELECT id FROM orders WHERE status = 'paid' ORDER BY id DESC LIMIT 5 OFFSET 5").await;
    assert_eq!(ids(&r.result.rows, 0), ids(&want, 0));
    assert_eq!(r.total_rows, Some(e.count("SELECT COUNT(*) FROM orders WHERE status = 'paid'").await));
    // views browse too
    let r = e.fetch("user_order_summary", BrowseRequest { sort: vec![sort("user_id", SortDir::Asc)], ..req(0, 5) }).await;
    assert_eq!(r.result.rows.len(), 5);
    // bad filters / paths are errors, not panics
    let d = e.m.driver(&e.id).await.unwrap();
    let bad = BrowseRequest { filters: vec![flt("no_such_col", FilterOp::Eq, Some(json!(1)))], ..req(0, 5) };
    assert!(d.fetch_rows(&e.p("users"), &bad).await.is_err());
    let bad = BrowseRequest { filters: vec![flt("age", FilterOp::Gt, None)], ..req(0, 5) };
    assert!(d.fetch_rows(&e.p("users"), &bad).await.is_err());
    assert!(d.fetch_rows(&e.p("kdb_no_such_table"), &req(0, 5)).await.is_err());
    assert!(d.fetch_rows(&["x".into(), "y".into(), "z".into()], &req(0, 5)).await.is_err());
}

// ---------------------------------------------------------------------------------------------
// Type fidelity
// ---------------------------------------------------------------------------------------------

async fn t_types(e: &Env) {
    // seeded users via fetch_rows and via execute must agree and be well typed
    let f = e.fetch("users", BrowseRequest { filters: vec![flt("id", FilterOp::Eq, Some(json!(1)))], ..req(0, 5) }).await;
    let x = e.run("SELECT * FROM users WHERE id = 1").await.remove(0);
    assert_eq!(f.result.rows, x.rows, "fetch_rows and execute decode differently");
    let c = |n: &str| col_idx(&f.result, n);
    let row = &f.result.rows[0];
    assert_eq!(row[c("id")], json!(1));
    assert_eq!(row[c("external_ref")], json!("9007199254740993"), "bigint > 2^53 must stay exact as a string");
    assert_eq!(row[c("email")], json!("user1@example.test"));
    assert_eq!(row[c("avatar")], json!({"$binary": "AAAAAQ=="}));
    assert!(is_iso(&row[c("created_at")]), "{}", row[c("created_at")]);
    assert!(is_iso(&row[c("last_login")]), "{}", row[c("last_login")]);
    assert_eq!(row[c("age")], json!(21));
    match e.f {
        Flavor::Lite => assert_eq!(row[c("profile")], json!("{\"plan\":\"free\"}")),
        _ => assert_eq!(row[c("profile")], json!({"plan": "free", "tags": ["t1", "r1"], "newsletter": false})),
    }
    if e.f != Flavor::Lite {
        assert_eq!(row[c("balance")], json!("13.37"), "numeric is an exact string");
        assert_eq!(s(&row[c("uuid")]).len(), 36);
    }
    if e.f == Flavor::Pg {
        let want = e.scalar("SELECT uuid::text FROM users WHERE id = 1").await;
        assert_eq!(row[c("uuid")], want);
        assert_eq!(f.result.columns[c("uuid")].data_type.to_lowercase(), "uuid");
    }
    // nulls
    let n = e.fetch("users", BrowseRequest { filters: vec![flt("id", FilterOp::In, Some(json!([4, 5, 7])))], sort: vec![sort("id", SortDir::Asc)], ..req(0, 5) }).await;
    assert_eq!(n.result.rows[0][c("last_login")], Value::Null); // id 4
    assert_eq!(n.result.rows[1][c("age")], Value::Null); // id 5
    assert_eq!(n.result.rows[2][c("name")], Value::Null); // id 7
    // JSON null inside an otherwise present JSON column
    let o = e.fetch("orders", BrowseRequest { filters: vec![flt("id", FilterOp::In, Some(json!([3, 1])))], sort: vec![sort("id", SortDir::Asc)], ..req(0, 5) }).await;
    let sc = col_idx(&o.result, "shipping");
    assert!(o.result.rows[0][sc].is_object() || e.f == Flavor::Lite);
    assert_eq!(o.result.rows[1][sc], Value::Null); // id 3 has NULL shipping
    // products.attributes has a JSON null member
    if e.f != Flavor::Lite {
        let p = e.fetch("products", BrowseRequest { filters: vec![flt("id", FilterOp::Eq, Some(json!(1)))], ..req(0, 1) }).await;
        assert_eq!(p.result.rows[0][col_idx(&p.result, "attributes")], json!({"weight_g": 110, "color": null}));
        assert_eq!(p.result.rows[0][col_idx(&p.result, "price")], json!("8.25"));
    }

    match e.f {
        Flavor::Pg => types_pg(e).await,
        Flavor::My => types_my(e).await,
        Flavor::Lite => types_lite(e).await,
    }
}

async fn types_pg(e: &Env) {
    let r = e
        .run(
            "SELECT 9007199254740993::bigint AS big, -9007199254740993::bigint AS nbig, 9007199254740991::bigint AS safe, \
             12345678901234567890.123456789::numeric AS nm, 0.1::numeric AS tenth, 1.5::float8 AS f, 2.5::float4 AS f4, \
             true AS t, false AS fl, NULL::text AS nul, '{\"a\":[1,2],\"b\":null}'::json AS j, '{\"a\":1}'::jsonb AS jb, \
             '\\xdeadbeef'::bytea AS bin, '2024-01-02 03:04:05.678+00'::timestamptz AS tz, '2024-01-02 03:04:05'::timestamp AS ts, \
             '2024-01-02'::date AS d, '03:04:05'::time AS tm, '123e4567-e89b-12d3-a456-426614174000'::uuid AS u, \
             ARRAY[1,2,3] AS arr, ARRAY['a','b'] AS tarr, 'héllo wörld ✓'::text AS uni, '1 day 02:03:04'::interval AS iv, 'NaN'::float8 AS nan, \
             '192.168.0.1'::inet AS ip, 42::int2 AS small, 7::oid AS o",
        )
        .await
        .remove(0);
    let row = &r.rows[0];
    let c = |n: &str| row[col_idx(&r, n)].clone();
    assert_eq!(c("big"), json!("9007199254740993"));
    assert_eq!(c("nbig"), json!("-9007199254740993"));
    assert_eq!(c("safe"), json!(9007199254740991i64));
    assert_eq!(c("nm"), json!("12345678901234567890.123456789"));
    assert_eq!(c("tenth"), json!("0.1"));
    assert_eq!(c("f"), json!(1.5));
    assert_eq!(c("f4"), json!(2.5));
    assert_eq!(c("t"), json!(true));
    assert_eq!(c("fl"), json!(false));
    assert_eq!(c("nul"), Value::Null);
    assert_eq!(c("j"), json!({"a": [1, 2], "b": null}));
    assert_eq!(c("jb"), json!({"a": 1}));
    assert_eq!(c("bin"), json!({"$binary": "3q2+7w=="}));
    assert!(is_iso(&c("tz")) && s(&c("tz")).starts_with("2024-01-02T03:04:05.678"), "{}", c("tz"));
    assert_eq!(c("ts"), json!("2024-01-02T03:04:05"));
    assert_eq!(c("d"), json!("2024-01-02"));
    assert_eq!(c("tm"), json!("03:04:05"));
    assert_eq!(c("u"), json!("123e4567-e89b-12d3-a456-426614174000"));
    assert_eq!(c("arr"), json!([1, 2, 3]));
    assert_eq!(c("tarr"), json!(["a", "b"]));
    assert_eq!(c("uni"), json!("héllo wörld ✓"));
    assert_eq!(c("small"), json!(42));
    for k in ["iv", "ip", "o", "nan"] {
        assert!(!c(k).is_null(), "{k} decoded to null");
    }
    assert_eq!(r.columns[col_idx(&r, "t")].data_type.to_lowercase(), "bool");

    // typed writes through apply_changes: strings are cast to column types
    let t = e.scratch("ty");
    e.drop_scratch(&t).await;
    e.run(&format!("CREATE TABLE {t} (id integer PRIMARY KEY, j jsonb, b bytea, n numeric(20,4), u uuid, ts timestamptz, flag boolean, arr text[])")).await;
    let d = e.m.driver(&e.id).await.unwrap();
    let res = d
        .apply_changes(
            &e.p(&t),
            &[RowChange::Insert { values: set([("id", json!(1)), ("j", json!({"k": [1, 2]})), ("n", json!("123456789012.1234")), ("u", json!("123e4567-e89b-12d3-a456-426614174000")), ("ts", json!("2024-05-06T07:08:09Z")), ("flag", json!(true)), ("b", json!({"$binary": "3q2+7w=="}))]) }],
            false,
        )
        .await;
    let res = res.unwrap_or_else(|err| panic!("{err}"));
    assert_eq!(res.applied, 1);
    let got = e.fetch(&t, req(0, 5)).await;
    let row = &got.result.rows[0];
    let gc = |n: &str| row[col_idx(&got.result, n)].clone();
    assert_eq!(gc("j"), json!({"k": [1, 2]}));
    assert_eq!(gc("n"), json!("123456789012.1234"));
    assert_eq!(gc("u"), json!("123e4567-e89b-12d3-a456-426614174000"));
    assert_eq!(gc("flag"), json!(true));
    assert_eq!(gc("b"), json!({"$binary": "3q2+7w=="}));
    assert!(s(&gc("ts")).starts_with("2024-05-06T07:08:09"));
    assert_eq!(gc("arr"), Value::Null);
    e.drop_scratch(&t).await;
}

async fn types_my(e: &Env) {
    let t = e.scratch("ty");
    e.drop_scratch(&t).await;
    e.run(&format!(
        "CREATE TABLE {t} (id INT PRIMARY KEY, b TINYINT(1), big BIGINT, ubig BIGINT UNSIGNED, d DECIMAL(30,10), j JSON, bl BLOB, vb VARBINARY(20), \
         dt DATETIME(3), ts TIMESTAMP NULL, tm TIME, dd DATE, f DOUBLE, fl FLOAT, n VARCHAR(10) NULL, tx TEXT, \
         bin_txt VARCHAR(20) COLLATE utf8mb4_bin, bin_long LONGTEXT COLLATE utf8mb4_bin, plain_long LONGTEXT, yr YEAR, en ENUM('a','b'), sm SMALLINT UNSIGNED)"
    ))
    .await;
    e.run(&format!(
        "INSERT INTO {t} VALUES (1, 1, 9007199254740993, 18446744073709551615, 12345678901234567890.1234567890, '{{\"a\":[1,2],\"b\":null}}', X'DEADBEEF', X'00FF', \
         '2024-01-02 03:04:05.678', '2024-01-02 03:04:05', '-10:20:30', '2024-01-02', 1.5, 2.5, NULL, 'héllo ✓', 'MiXed', 'LONG bin', '{{\"x\":1}}', 2024, 'b', 65535), \
         (2, 0, -9007199254740993, 0, -0.5, NULL, NULL, '', NULL, NULL, '00:00:00', NULL, -0.25, 0, '', NULL, '', '', '', NULL, NULL, 0), \
         (3, 2, 9007199254740991, 1, 0, 'null', X'', X'', NULL, NULL, NULL, NULL, 0, 0, 'x', 'y', 'z', 'w', 'v', 1999, 'a', 1)"
    ))
    .await;
    let want_dt = "2024-01-02T03:04:05.678";
    // identical results through the text protocol (execute) and the binary protocol (fetch_rows)
    let x = e.run(&format!("SELECT * FROM {t} ORDER BY id")).await.remove(0);
    let f = e.fetch(&t, BrowseRequest { sort: vec![sort("id", SortDir::Asc)], ..req(0, 10) }).await;
    assert_eq!(x.rows, f.result.rows, "text and binary protocol decode differently");
    let get = |i: usize, n: &str| x.rows[i][col_idx(&x, n)].clone();
    assert_eq!(get(0, "b"), json!(true));
    assert_eq!(get(1, "b"), json!(false));
    assert_eq!(get(2, "b"), json!(2));
    assert_eq!(get(0, "big"), json!("9007199254740993"));
    assert_eq!(get(1, "big"), json!("-9007199254740993"));
    assert_eq!(get(2, "big"), json!(9007199254740991i64));
    assert_eq!(get(0, "ubig"), json!("18446744073709551615"));
    assert_eq!(get(0, "d"), json!("12345678901234567890.1234567890"));
    assert_eq!(get(1, "d"), json!("-0.5000000000"));
    assert_eq!(get(0, "j"), json!({"a": [1, 2], "b": null}));
    assert_eq!(get(1, "j"), Value::Null);
    assert_eq!(get(0, "bl"), json!({"$binary": "3q2+7w=="}));
    assert_eq!(get(2, "bl"), json!({"$binary": ""}));
    assert_eq!(get(0, "vb"), json!({"$binary": "AP8="}));
    assert_eq!(get(0, "dt"), json!(want_dt));
    assert_eq!(get(0, "ts"), json!("2024-01-02T03:04:05Z"));
    assert_eq!(get(0, "tm"), json!("-10:20:30"));
    assert_eq!(get(0, "dd"), json!("2024-01-02"));
    assert_eq!(get(0, "f"), json!(1.5));
    assert_eq!(get(0, "fl"), json!(2.5));
    assert_eq!(get(0, "n"), Value::Null);
    assert_eq!(get(1, "n"), json!(""));
    assert_eq!(get(0, "tx"), json!("héllo ✓"));
    assert_eq!(get(0, "bin_txt"), json!("MiXed"), "text with a _bin collation is text, not binary");
    assert_eq!(get(0, "bin_long"), json!("LONG bin"));
    assert_eq!(get(0, "plain_long"), json!("{\"x\":1}"), "plain LONGTEXT stays a string");
    assert_eq!(get(0, "yr"), json!(2024));
    assert_eq!(get(0, "en"), json!("b"));
    assert_eq!(get(0, "sm"), json!(65535));
    // result column type names
    let ty = |n: &str| x.columns[col_idx(&x, n)].data_type.to_lowercase();
    assert!(ty("bl").contains("blob"), "{}", ty("bl"));
    assert!(ty("tx").contains("text"), "{}", ty("tx"));
    assert!(ty("bin_txt").contains("char"), "{}", ty("bin_txt"));
    // expressions
    let r = e.run("SELECT 9007199254740993 AS big, 1 = 1 AS t, NULL AS nul, 'x' AS s, 1.5 AS dec1, CAST(1 AS UNSIGNED) AS u, 123456789012345678901234567890.5 AS huge").await.remove(0);
    assert_eq!(r.rows[0][0], json!("9007199254740993"));
    assert_eq!(r.rows[0][1], json!(1));
    assert_eq!(r.rows[0][2], Value::Null);
    assert_eq!(r.rows[0][4], json!("1.5"));
    assert_eq!(r.rows[0][6], json!("123456789012345678901234567890.5"));
    // typed writes through apply_changes
    let d = e.m.driver(&e.id).await.unwrap();
    let res = d
        .apply_changes(
            &e.p(&t),
            &[RowChange::Insert { values: set([("id", json!(10)), ("j", json!({"k": [1, 2]})), ("d", json!("123456789012.1234")), ("dt", json!("2024-05-06 07:08:09")), ("b", json!(true)), ("bl", json!({"$binary": "3q2+7w=="})), ("big", json!("9007199254740993"))]) }],
            false,
        )
        .await
        .unwrap_or_else(|err| panic!("{err}"));
    assert_eq!(res.applied, 1);
    let got = e.fetch(&t, BrowseRequest { filters: vec![flt("id", FilterOp::Eq, Some(json!(10)))], ..req(0, 5) }).await;
    let gc = |n: &str| got.result.rows[0][col_idx(&got.result, n)].clone();
    assert_eq!(gc("j"), json!({"k": [1, 2]}));
    assert_eq!(gc("d"), json!("123456789012.1234000000"));
    assert_eq!(gc("b"), json!(true));
    assert_eq!(gc("bl"), json!({"$binary": "3q2+7w=="}));
    assert_eq!(gc("big"), json!("9007199254740993"));
    assert_eq!(gc("dt"), json!("2024-05-06T07:08:09"));
    e.drop_scratch(&t).await;
}

async fn types_lite(e: &Env) {
    let r = e.run("SELECT 9007199254740993 AS big, -9007199254740993 AS nbig, 9007199254740991 AS safe, 1.5 AS f, NULL AS nul, X'DEADBEEF' AS bin, 'héllo ✓' AS t, 7 AS i, 0.1 AS tenth").await.remove(0);
    let row = &r.rows[0];
    assert_eq!(row[0], json!("9007199254740993"));
    assert_eq!(row[1], json!("-9007199254740993"));
    assert_eq!(row[2], json!(9007199254740991i64));
    assert_eq!(row[3], json!(1.5));
    assert_eq!(row[4], Value::Null);
    assert_eq!(row[5], json!({"$binary": "3q2+7w=="}));
    assert_eq!(row[6], json!("héllo ✓"));
    assert_eq!(row[7], json!(7));
    assert_eq!(row[8], json!(0.1));
}

// ---------------------------------------------------------------------------------------------
// apply_changes
// ---------------------------------------------------------------------------------------------

async fn t_apply(e: &Env) {
    let t = e.scratch("ac");
    e.drop_scratch(&t).await;
    e.run(&format!("CREATE TABLE {t} (id INTEGER PRIMARY KEY, name VARCHAR(50) NOT NULL UNIQUE, qty INTEGER)")).await;
    e.run(&format!("INSERT INTO {t} (id, name, qty) VALUES (1, 'one', 10), (2, 'two', 20), (3, 'three', 30)")).await;
    let snap_sql = format!("SELECT id, name, qty FROM {t} ORDER BY id");
    let snapshot = || e.rows(&snap_sql);
    let before = snapshot().await;
    let m = &e.m;
    let changes = vec![
        RowChange::Update { key: set([("id", json!(1))]), set: set([("qty", json!(99)), ("name", json!("uno"))]) },
        RowChange::Insert { values: set([("id", json!(10)), ("name", json!("ten")), ("qty", json!(100))]) },
        RowChange::Delete { key: set([("id", json!(2))]) },
    ];

    // dry run
    let dry = m.apply_changes(&e.id, &e.p(&t), &changes, true, Source::User).await.unwrap();
    assert_eq!(dry.applied, 0);
    assert_eq!(dry.statements.len(), 3);
    assert!(dry.statements[0].to_uppercase().contains("UPDATE") && dry.statements[0].contains("uno") && dry.statements[0].contains("99"), "{:?}", dry.statements);
    assert!(dry.statements[1].to_uppercase().contains("INSERT") && dry.statements[1].contains("ten"));
    assert!(dry.statements[2].to_uppercase().contains("DELETE"));
    assert!(dry.statements.iter().all(|s| s.trim_end().ends_with(';')));
    assert_eq!(snapshot().await, before, "dry run changed data");
    // dry run is allowed on a read-only connection and logs nothing
    let hist = m.store.list_history(Some(&e.id), None, 100).await.unwrap();
    assert!(!hist.iter().any(|h| h.query.to_uppercase().contains("UPDATE")), "dry run recorded in history");

    // real run
    let res = m.apply_changes(&e.id, &e.p(&t), &changes, false, Source::User).await.unwrap();
    assert_eq!(res.applied, 3);
    assert_eq!(snapshot().await, vec![vec![json!(1), json!("uno"), json!(99)], vec![json!(3), json!("three"), json!(30)], vec![json!(10), json!("ten"), json!(100)]]);
    let hist = m.store.list_history(Some(&e.id), None, 100).await.unwrap();
    assert!(hist.iter().any(|h| h.error.is_none() && h.query.to_uppercase().contains("UPDATE") && h.row_count == Some(3)), "{hist:?}");

    // NULL assignment, composite-ish key by name, and special characters
    m.apply_changes(&e.id, &e.p(&t), &[RowChange::Update { key: set([("name", json!("three"))]), set: set([("qty", Value::Null), ("name", json!("o'brien; -- \"q\" \\"))]) }], false, Source::User)
        .await
        .unwrap();
    assert_eq!(e.scalar(&format!("SELECT qty FROM {t} WHERE id = 3")).await, Value::Null);
    assert_eq!(e.scalar(&format!("SELECT name FROM {t} WHERE id = 3")).await, json!("o'brien; -- \"q\" \\"));
    // delete with a key that matches nothing applies 0
    let r = m.apply_changes(&e.id, &e.p(&t), &[RowChange::Delete { key: set([("id", json!(999))]) }], false, Source::User).await.unwrap();
    assert_eq!(r.applied, 0);

    // a failing change rolls back everything before it
    let before = snapshot().await;
    let bad = vec![
        RowChange::Update { key: set([("id", json!(1))]), set: set([("qty", json!(5))]) },
        RowChange::Insert { values: set([("id", json!(11)), ("name", json!("fresh")), ("qty", json!(1))]) },
        RowChange::Insert { values: set([("id", json!(12)), ("name", json!("ten")), ("qty", json!(1))]) }, // unique violation
        RowChange::Delete { key: set([("id", json!(10))]) },
    ];
    let err = m.apply_changes(&e.id, &e.p(&t), &bad, false, Source::User).await.unwrap_err();
    assert!(matches!(err, Error::Query(_)), "{err:?}");
    assert_eq!(snapshot().await, before, "partial changes were committed");
    let hist = m.store.list_history(Some(&e.id), None, 100).await.unwrap();
    assert!(hist.iter().any(|h| h.error.is_some() && h.query.contains(&t)), "failed apply not in history");
    // and the pool still works afterwards
    assert_eq!(e.count(&format!("SELECT COUNT(*) FROM {t}")).await, 3);

    // empty keys are refused (would update/delete every row) and nothing is applied
    let before = snapshot().await;
    for ch in [
        RowChange::Update { key: Record::new(), set: set([("qty", json!(0))]) },
        RowChange::Delete { key: Record::new() },
    ] {
        let batch = vec![RowChange::Update { key: set([("id", json!(1))]), set: set([("qty", json!(7))]) }, ch];
        assert!(m.apply_changes(&e.id, &e.p(&t), &batch, false, Source::User).await.is_err());
        assert!(m.apply_changes(&e.id, &e.p(&t), &batch, true, Source::User).await.is_err(), "dry run must refuse too");
        assert_eq!(snapshot().await, before);
    }
    // update with nothing to set
    let nothing = RowChange::Update { key: set([("id", json!(1))]), set: Record::new() };
    assert!(m.apply_changes(&e.id, &e.p(&t), &[nothing], false, Source::User).await.is_err());
    // unknown column
    let unk = RowChange::Update { key: set([("id", json!(1))]), set: set([("nope", json!(1))]) };
    assert!(m.apply_changes(&e.id, &e.p(&t), &[unk], false, Source::User).await.is_err());
    assert_eq!(snapshot().await, before);
    // empty change list is a no-op
    assert_eq!(m.apply_changes(&e.id, &e.p(&t), &[], false, Source::User).await.unwrap().applied, 0);
    // bad path
    assert!(m.apply_changes(&e.id, &["a".into(), "b".into(), "c".into()], &changes, true, Source::User).await.is_err());

    // read-only connection refuses real writes but allows previews
    let ro = e.variant("ro-apply", |c| c.read_only = true).await;
    let err = m.apply_changes(&ro, &e.p(&t), &changes, false, Source::User).await.unwrap_err();
    assert!(matches!(err, Error::ReadOnly(_)), "{err:?}");
    assert!(m.apply_changes(&ro, &e.p(&t), &changes, true, Source::User).await.is_ok());
    assert_eq!(snapshot().await, before);
    // MCP with read-only AI access can preview but not write
    let air = e.variant("air-apply", |c| c.ai_access = AiAccess::Read).await;
    assert!(m.apply_changes(&air, &e.p(&t), &changes, true, Source::Mcp { client: None }).await.is_ok());
    let err = m.apply_changes(&air, &e.p(&t), &changes, false, Source::Mcp { client: None }).await.unwrap_err();
    assert!(matches!(err, Error::ReadOnly(_)), "{err:?}");
    assert_eq!(snapshot().await, before);

    e.drop_scratch(&t).await;
}

// ---------------------------------------------------------------------------------------------
// execute
// ---------------------------------------------------------------------------------------------

async fn t_execute(e: &Env) {
    // several statements, several results
    let r = e.run("SELECT 1 AS a; SELECT 2 AS b, 3 AS c;\n-- a comment\nSELECT 'x;y' AS semi; ").await;
    assert_eq!(r.len(), 3);
    assert_eq!(r[0].columns.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["a"]);
    assert_eq!(r[1].columns.len(), 2);
    assert_eq!(r[1].rows, vec![vec![json!(2), json!(3)]]);
    assert_eq!(r[2].rows[0][0], json!("x;y"));
    assert!(r.iter().all(|q| !q.truncated && q.statement.is_some()));
    // semicolons in comments/strings/quoted identifiers do not split
    let r = e.run("SELECT 'a;b' /* ; */ AS \"x;y\" -- ; trailing").await;
    assert_eq!(r.len(), 1);

    // row limit and truncation flag (exact boundaries)
    let lim = |n: u64| ExecOptions { query_id: "lim".into(), limit: n, confirmed_destructive: false, context: None };
    let r = e.m.execute(&e.id, "SELECT * FROM orders ORDER BY id", lim(10), Source::User).await.unwrap();
    assert_eq!((r[0].rows.len(), r[0].truncated), (10, true));
    let r = e.m.execute(&e.id, "SELECT * FROM teams ORDER BY id", lim(6), Source::User).await.unwrap();
    assert_eq!((r[0].rows.len(), r[0].truncated), (6, false));
    let r = e.m.execute(&e.id, "SELECT * FROM teams ORDER BY id", lim(5), Source::User).await.unwrap();
    assert_eq!((r[0].rows.len(), r[0].truncated), (5, true));
    let r = e.m.execute(&e.id, "SELECT * FROM teams; SELECT * FROM orders", lim(3), Source::User).await.unwrap();
    assert_eq!(r.len(), 2);
    assert!(r[0].truncated && r[1].truncated && r[1].rows.len() == 3);
    // truncation doesn't poison the pool (connection must be usable after an early break)
    for _ in 0..8 {
        let r = e.m.execute(&e.id, "SELECT * FROM orders ORDER BY id", lim(2), Source::User).await.unwrap();
        assert_eq!(ids(&r[0].rows, 0), vec![1, 2]);
    }
    // zero-row results keep their columns
    let r = e.run("SELECT id, email FROM users WHERE id = -1").await;
    assert!(r[0].rows.is_empty());
    assert_eq!(r[0].columns.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["id", "email"]);

    // DML rows_affected
    let t = e.scratch("ex");
    e.drop_scratch(&t).await;
    let r = e.run(&format!("CREATE TABLE {t} (id INTEGER PRIMARY KEY, v INTEGER)")).await;
    assert_eq!(r.len(), 1);
    let r = e.run(&format!("INSERT INTO {t} VALUES (1, 1), (2, 2), (3, 3); UPDATE {t} SET v = v + 10 WHERE id > 1; DELETE FROM {t} WHERE id = 1; SELECT COUNT(*) FROM {t}")).await;
    assert_eq!(r.len(), 4);
    assert_eq!(r[0].rows_affected, Some(3));
    assert_eq!(r[1].rows_affected, Some(2));
    assert_eq!(r[2].rows_affected, Some(1));
    assert!(r[0].rows.is_empty());
    assert_eq!(num(&r[3].rows[0][0]), 2);
    let r = e.run(&format!("UPDATE {t} SET v = 0 WHERE id = -5")).await;
    assert_eq!(r[0].rows_affected, Some(0));
    // a failure in the middle of a script surfaces an error; earlier statements already ran
    let err = e.run_err(&format!("INSERT INTO {t} VALUES (9, 9); SELECT * FROM kdb_no_such_table_x; INSERT INTO {t} VALUES (10, 10)")).await;
    assert!(matches!(err, Error::Query(_)), "{err:?}");
    assert_eq!(e.count(&format!("SELECT COUNT(*) FROM {t} WHERE id = 10")).await, 0);
    let err = e.run_err(&format!("INSERT INTO {t} VALUES (2, 2)")).await; // duplicate key
    assert!(matches!(err, Error::Query(_)));
    assert!(!err.to_string().is_empty());
    let err = e.run_err("SELEC 1").await;
    assert!(matches!(err, Error::Query(_)));
    // errors don't break later queries
    assert_eq!(e.count("SELECT 1").await, 1);
    e.drop_scratch(&t).await;

    // history records every call, with errors
    let h = e.m.store.list_history(Some(&e.id), None, 500).await.unwrap();
    assert!(h.iter().any(|x| x.query == "SELEC 1" && x.error.is_some() && x.source == "user"));
    assert!(h.iter().any(|x| x.query.contains("SELECT * FROM teams") && x.error.is_none() && x.row_count.is_some()));

    // many concurrent queries across the pool
    let futs: Vec<_> = (0..24).map(|i| e.m.execute(&e.id, "SELECT COUNT(*) FROM users", ExecOptions { query_id: format!("par{i}"), limit: 10, confirmed_destructive: false, context: None }, Source::User)).collect();
    for r in futures::future::join_all(futs).await {
        assert_eq!(num(&r.unwrap()[0].rows[0][0]), 120);
    }
}

// ---------------------------------------------------------------------------------------------
// ExecOptions.context
// ---------------------------------------------------------------------------------------------

async fn t_context(e: &Env) {
    // The MariaDB test user can't create databases, so there the context is information_schema.
    let (ns, cur, tbl) = match e.f {
        Flavor::Pg => (format!("kdb_test_ctx_{}", e.tag), "SELECT current_schema()", "ctx_t"),
        Flavor::My => ("information_schema".to_string(), "SELECT DATABASE()", "schemata"),
        Flavor::Lite => return,
    };
    let drop = format!("DROP SCHEMA IF EXISTS {ns} CASCADE");
    if e.f == Flavor::Pg {
        e.run(&drop).await;
        e.run(&format!("CREATE SCHEMA {ns}")).await;
        e.run(&format!("CREATE TABLE {ns}.ctx_t (v INTEGER); INSERT INTO {ns}.ctx_t VALUES (41), (42)")).await;
    }
    let want_sum = if e.f == Flavor::Pg { 83 } else { e.count("SELECT COUNT(*) FROM information_schema.schemata").await };
    let want_cnt = if e.f == Flavor::Pg { 2 } else { want_sum };
    let sum_q = if e.f == Flavor::Pg { "SELECT SUM(v) FROM ctx_t" } else { "SELECT COUNT(*) FROM schemata" };
    let base = e.ns.clone();
    let with = |q: &str, ctx: Option<&str>| ExecOptions { query_id: q.into(), limit: 100, confirmed_destructive: true, context: ctx.map(String::from) };
    let m = &e.m;

    let r = m.execute(&e.id, cur, with("c1", Some(&ns)), Source::User).await.unwrap();
    assert_eq!(r[0].rows[0][0], json!(ns));
    // unqualified names resolve inside the context...
    let r = m.execute(&e.id, sum_q, with("c2", Some(&ns)), Source::User).await.unwrap();
    assert_eq!(num(&r[0].rows[0][0]), want_sum);
    // ...and a script with several statements keeps it for all of them
    let r = m.execute(&e.id, &format!("{cur}; SELECT COUNT(*) FROM {tbl}"), with("c3", Some(&ns)), Source::User).await.unwrap();
    assert_eq!((r[0].rows[0][0].clone(), num(&r[1].rows[0][0])), (json!(ns), want_cnt));
    // without context, the base namespace again, and the scratch table is not visible
    let err = m.execute(&e.id, &format!("SELECT * FROM {tbl}"), with("c4", None), Source::User).await;
    assert!(err.is_err(), "context leaked to a later query");

    // many queries after, spread over all pool connections
    for round in 0..3 {
        let futs: Vec<_> = (0..16).map(|i| m.execute(&e.id, cur, with(&format!("leak{round}-{i}"), None), Source::User)).collect();
        for r in futures::future::join_all(futs).await {
            assert_eq!(r.unwrap()[0].rows[0][0], json!(base), "context leaked into the pool");
        }
        // interleave more context queries between rounds
        let r = m.execute(&e.id, cur, with("again", Some(&ns)), Source::User).await.unwrap();
        assert_eq!(r[0].rows[0][0], json!(ns));
    }
    // context for a failing query must not leak either
    let _ = m.execute(&e.id, "SELECT * FROM nope_nope", with("c5", Some(&ns)), Source::User).await.unwrap_err();
    let futs: Vec<_> = (0..12).map(|i| m.execute(&e.id, cur, with(&format!("leakf{i}"), None), Source::User)).collect();
    for r in futures::future::join_all(futs).await {
        assert_eq!(r.unwrap()[0].rows[0][0], json!(base), "context leaked after a failing query");
    }
    // the user switching database/schema inside a script must not leak either
    let switch = if e.f == Flavor::Pg { format!("SET search_path TO {ns}") } else { format!("USE {ns}") };
    let r = m.execute(&e.id, &format!("{switch}; {cur}"), with("c6", None), Source::User).await.unwrap();
    assert_eq!(r[1].rows[0][0], json!(ns));
    let futs: Vec<_> = (0..12).map(|i| m.execute(&e.id, cur, with(&format!("leaks{i}"), None), Source::User)).collect();
    for r in futures::future::join_all(futs).await {
        assert_eq!(r.unwrap()[0].rows[0][0], json!(base), "user-issued namespace switch leaked into the pool");
    }
    // a context that doesn't exist is an error, not silently ignored
    assert!(m.execute(&e.id, "SELECT 1", with("c7", Some("kdb_no_such_ns")), Source::User).await.is_err() || e.f == Flavor::Pg);
    assert_eq!(e.count("SELECT 1").await, 1);
    // identifiers with odd characters are quoted
    assert!(m.execute(&e.id, "SELECT 1", with("c8", Some("we\"ird`name; DROP TABLE users")), Source::User).await.is_err() || e.f == Flavor::Pg);
    assert_eq!(e.count("SELECT COUNT(*) FROM users").await, 120);
    if e.f == Flavor::Pg {
        e.run(&drop).await;
    }
}

// ---------------------------------------------------------------------------------------------
// Cancellation
// ---------------------------------------------------------------------------------------------

async fn t_cancel(e: &Env) {
    if e.f == Flavor::Lite {
        return;
    }
    let sleep = if e.f == Flavor::Pg { "SELECT pg_sleep(5)" } else { "SELECT SLEEP(5)" };
    for round in 0..3 {
        let qid = format!("cancel-{round}");
        let m = e.m.clone();
        let (id, q, qid2) = (e.id.clone(), sleep.to_string(), qid.clone());
        let started = Instant::now();
        let task = tokio::spawn(async move {
            m.execute(&id, &q, ExecOptions { query_id: qid2, limit: 10, confirmed_destructive: false, context: None }, Source::User).await
        });
        tokio::time::sleep(Duration::from_millis(300)).await;
        e.m.cancel(&qid);
        let res = tokio::time::timeout(Duration::from_secs(3), task).await.expect("cancel took too long").unwrap();
        assert!(matches!(res, Err(Error::Cancelled(_))), "{res:?}");
        assert!(started.elapsed() < Duration::from_secs(3), "{:?}", started.elapsed());
    }
    // a cancelled query with a context also cleans up after itself
    let ns = if e.f == Flavor::Pg { format!("kdb_test_cc_{}", e.tag) } else { "information_schema".to_string() };
    if e.f == Flavor::Pg {
        e.run(&format!("DROP SCHEMA IF EXISTS {ns} CASCADE")).await;
        e.run(&format!("CREATE SCHEMA {ns}")).await;
    }
    {
        let m = e.m.clone();
        let (id, q, ns2) = (e.id.clone(), sleep.to_string(), ns.clone());
        let task = tokio::spawn(async move {
            m.execute(&id, &q, ExecOptions { query_id: "cancel-ctx".into(), limit: 10, confirmed_destructive: false, context: Some(ns2) }, Source::User).await
        });
        tokio::time::sleep(Duration::from_millis(300)).await;
        e.m.cancel("cancel-ctx");
        assert!(matches!(tokio::time::timeout(Duration::from_secs(3), task).await.unwrap().unwrap(), Err(Error::Cancelled(_))));
    }
    // the pool still works, promptly, on every connection, and nothing leaked
    let cur = if e.f == Flavor::Pg { "SELECT current_schema()" } else { "SELECT DATABASE()" };
    let t0 = Instant::now();
    for round in 0..3 {
        let futs: Vec<_> = (0..12)
            .map(|i| e.m.execute(&e.id, cur, ExecOptions { query_id: format!("after{round}-{i}"), limit: 10, confirmed_destructive: false, context: None }, Source::User))
            .collect();
        for r in futures::future::join_all(futs).await {
            assert_eq!(r.unwrap()[0].rows[0][0], json!(e.ns));
        }
    }
    assert!(t0.elapsed() < Duration::from_secs(4), "pool stalled after cancel: {:?}", t0.elapsed());
    // the server stopped working on the cancelled statements
    tokio::time::sleep(Duration::from_millis(200)).await;
    let running = if e.f == Flavor::Pg {
        e.count("SELECT COUNT(*) FROM pg_stat_activity WHERE query LIKE 'SELECT pg_sleep(5)%' AND state = 'active' AND pid <> pg_backend_pid()").await
    } else {
        e.count("SELECT COUNT(*) FROM information_schema.processlist WHERE info LIKE 'SELECT SLEEP(5)%' AND id <> CONNECTION_ID()").await
    };
    assert_eq!(running, 0, "cancelled statements are still running on the server");
    // cancelling an unknown / finished id is harmless
    e.m.cancel("nope");
    e.m.cancel("cancel-0");
    // history has the cancelled attempts
    let h = e.m.store.list_history(Some(&e.id), Some("sleep"), 50).await.unwrap();
    assert!(h.iter().any(|x| x.error.as_deref() == Some("Query cancelled")), "{h:?}");
    if e.f == Flavor::Pg {
        e.run(&format!("DROP SCHEMA IF EXISTS {ns} CASCADE")).await;
    }
}

// ---------------------------------------------------------------------------------------------
// Manager rules
// ---------------------------------------------------------------------------------------------

async fn t_rules(e: &Env) {
    let t = e.scratch("mr");
    e.drop_scratch(&t).await;
    e.run(&format!("CREATE TABLE {t} (id INTEGER PRIMARY KEY, v INTEGER)")).await;
    e.run(&format!("INSERT INTO {t} VALUES (1, 1), (2, 2), (3, 3)")).await;
    let m = &e.m;
    let plain = |id: &str| ExecOptions { query_id: id.into(), limit: 100, confirmed_destructive: false, context: None };
    let confirmed = |id: &str| ExecOptions { confirmed_destructive: true, ..plain(id) };

    // read-only connection
    let ro = e.variant("ro", |c| c.read_only = true).await;
    for w in [format!("INSERT INTO {t} VALUES (9, 9)"), format!("UPDATE {t} SET v = 0 WHERE id = 1"), format!("DELETE FROM {t} WHERE id = 1"), format!("DROP TABLE {t}"), format!("CREATE TABLE {t}_x (a INT)"), format!("SELECT 1; DELETE FROM {t} WHERE id = 1")] {
        let err = m.execute(&ro, &w, confirmed("ro1"), Source::User).await.unwrap_err();
        assert!(matches!(err, Error::ReadOnly(_)), "{w}: {err:?}");
    }
    let r = m.execute(&ro, &format!("SELECT COUNT(*) FROM {t}"), plain("ro2"), Source::User).await.unwrap();
    assert_eq!(num(&r[0].rows[0][0]), 3);
    assert!(m.execute(&ro, &format!("WITH x AS (SELECT * FROM {t}) SELECT * FROM x"), plain("ro3"), Source::User).await.is_ok());
    // data writes through a CTE are still writes
    if e.f != Flavor::My {
        let w = format!("WITH d AS (DELETE FROM {t} WHERE id = 1 RETURNING id) SELECT * FROM d");
        if e.f == Flavor::Pg {
            let err = m.execute(&ro, &w, confirmed("ro4"), Source::User).await.unwrap_err();
            assert!(matches!(err, Error::ReadOnly(_)), "{err:?}");
        }
    }
    assert_eq!(e.count(&format!("SELECT COUNT(*) FROM {t}")).await, 3);
    assert!(m.analyze(&ro, &format!("DELETE FROM {t}")).await.unwrap().destructive);
    assert!(m.ensure_writable(&ro).await.is_err());
    assert!(m.ensure_writable(&e.id).await.is_ok());

    // destructive statements need confirmation for the user
    let destructive = vec![format!("DELETE FROM {t}"), format!("DROP TABLE {t}"), format!("SELECT 1; DELETE FROM {t}")];
    let mut destructive = destructive;
    if e.f != Flavor::Lite {
        destructive.push(format!("TRUNCATE TABLE {t}"));
    }
    for q in &destructive {
        let err = m.execute(&e.id, q, plain("d1"), Source::User).await.unwrap_err();
        assert!(matches!(err, Error::NeedsConfirmation(_)), "{q}: {err:?}");
        assert!(!err.to_string().is_empty());
    }
    assert_eq!(e.count(&format!("SELECT COUNT(*) FROM {t}")).await, 3, "refused statements ran anyway");
    // safe writes need no confirmation
    for q in [format!("DELETE FROM {t} WHERE id = 3"), format!("UPDATE {t} SET v = 5 WHERE id = 1"), format!("INSERT INTO {t} VALUES (4, 4)")] {
        m.execute(&e.id, &q, plain("d2"), Source::User).await.unwrap_or_else(|er| panic!("{q}: {er}"));
    }
    assert_eq!(e.count(&format!("SELECT COUNT(*) FROM {t}")).await, 3);
    // confirmed destructive runs
    let r = m.execute(&e.id, &format!("DELETE FROM {t}"), confirmed("d3"), Source::User).await.unwrap();
    assert_eq!(r[0].rows_affected, Some(3));
    assert_eq!(e.count(&format!("SELECT COUNT(*) FROM {t}")).await, 0);

    // MCP, ai_access = read: reads fine, writes refused (even before touching the database)
    e.run(&format!("INSERT INTO {t} VALUES (1, 1), (2, 2)")).await;
    let air = e.variant("air", |c| c.ai_access = AiAccess::Read).await;
    let mcp = || Source::Mcp { client: Some("test".into()) };
    let r = m.execute(&air, &format!("SELECT COUNT(*) FROM {t}"), plain("m1"), mcp()).await.unwrap();
    assert_eq!(num(&r[0].rows[0][0]), 2);
    for q in [format!("INSERT INTO {t} VALUES (7, 7)"), format!("UPDATE {t} SET v = 9 WHERE id = 1"), format!("DELETE FROM {t} WHERE id = 1"), format!("DROP TABLE {t}"), format!("SELECT 1; INSERT INTO {t} VALUES (8, 8)")] {
        let err = m.execute(&air, &q, confirmed("m2"), mcp()).await.unwrap_err();
        assert!(matches!(err, Error::ReadOnly(_)), "{q}: {err:?}");
    }
    assert_eq!(e.count(&format!("SELECT COUNT(*) FROM {t}")).await, 2);
    let h = m.store.list_history(Some(&air), None, 50).await.unwrap();
    assert!(h.iter().any(|x| x.source == "mcp" && x.error.is_none()), "{h:?}");
    // ai_access = off
    let aoff = e.variant("aoff", |c| c.ai_access = AiAccess::Off).await;
    assert!(m.execute(&aoff, "SELECT 1", plain("m3"), mcp()).await.is_err());
    // the user is unaffected by ai_access
    assert!(m.execute(&aoff, "SELECT 1", plain("m4"), Source::User).await.is_ok());
    // ai_access = approve: a write creates a pending approval; deny it from "the app"
    let aap = e.variant("aap", |c| c.ai_access = AiAccess::Approve).await;
    {
        let (m2, aap2, q) = (e.m.clone(), aap.clone(), format!("UPDATE {t} SET v = 100 WHERE id = 1"));
        let task = tokio::spawn(async move { m2.execute(&aap2, &q, ExecOptions { query_id: "ap".into(), limit: 10, confirmed_destructive: false, context: None }, Source::Mcp { client: Some("c".into()) }).await });
        let mut pending = vec![];
        for _ in 0..50 {
            pending = m.store.list_approvals().await.unwrap();
            if !pending.is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        assert_eq!(pending.len(), 1, "no approval requested");
        assert_eq!(pending[0].connection_id, aap);
        assert!(pending[0].query.contains("UPDATE"));
        m.store.resolve_approval(&pending[0].id, false).await.unwrap();
        let err = task.await.unwrap().unwrap_err();
        assert!(err.to_string().contains("denied"), "{err}");
        assert_eq!(e.count(&format!("SELECT v FROM {t} WHERE id = 1")).await, 1);
    }
    // reads need no approval in approve mode
    assert!(m.execute(&aap, "SELECT 1", plain("m5"), mcp()).await.is_ok());

    // history carries failures with the error text
    let bad = "SELECT * FROM kdb_missing_table_zz";
    let err = m.execute(&e.id, bad, plain("h1"), Source::User).await.unwrap_err();
    let h = m.store.list_history(Some(&e.id), Some("kdb_missing_table_zz"), 10).await.unwrap();
    assert_eq!(h.len(), 1);
    assert_eq!(h[0].error.as_deref(), Some(err.to_string().as_str()));
    assert!(h[0].row_count.is_none() && h[0].source == "user");
    let ok = m.execute(&e.id, &format!("SELECT * FROM {t}"), plain("h2"), Source::User).await.unwrap();
    let h = m.store.list_history(Some(&e.id), Some(&format!("SELECT * FROM {t}")), 10).await.unwrap();
    assert_eq!((h[0].row_count, h[0].error.clone()), (Some(ok[0].rows.len() as i64), None));
    // refused statements (read-only / confirmation) are not run, hence not logged as executed
    assert!(m.store.list_history(Some(&ro), None, 50).await.unwrap().iter().all(|h| h.query.starts_with("SELECT COUNT") || h.query.starts_with("WITH")));

    // a missing connection
    assert!(matches!(m.execute("nope", "SELECT 1", plain("x"), Source::User).await, Err(Error::NotFound(_))));
    e.drop_scratch(&t).await;
}

/// connect() failures are reported in the result, not thrown.
async fn t_connect_errors(e: &Env) {
    if e.f == Flavor::Lite {
        let mut cfg = e.m.store.get_connection(&e.id).await.unwrap();
        cfg.id = "bad".into();
        cfg.file = Some("/nonexistent/x.db".into());
        e.m.save_connection(cfg, None).await.unwrap();
        let r = e.m.connect("bad").await.unwrap();
        assert!(!r.ok && r.error.is_some());
        return;
    }
    if e.f == Flavor::Pg {
        // the test server uses trust auth, so only reachability can fail
        let mut cfg = e.m.store.get_connection(&e.id).await.unwrap();
        cfg.port = Some(1);
        let r = e.m.test(&cfg, Some("x".into())).await;
        assert!(!r.ok && r.error.is_some());
        cfg.id = "unreach".into();
        e.m.save_connection(cfg, Some("x".into())).await.unwrap();
        let r = e.m.connect("unreach").await.unwrap();
        assert!(!r.ok && r.error.is_some());
        return;
    }
    let bad = e.variant("badpw", |_| {}).await;
    let c = e.m.store.get_connection(&bad).await.unwrap();
    e.m.save_connection(c, Some("wrong-password".into())).await.unwrap();
    let r = e.m.connect(&bad).await.unwrap();
    assert!(!r.ok, "wrong password connected");
    assert!(r.error.is_some());
    let mut cfg = e.m.store.get_connection(&e.id).await.unwrap();
    cfg.id = "unreach".into();
    cfg.port = Some(1);
    e.m.save_connection(cfg.clone(), Some("x".into())).await.unwrap();
    let r = e.m.test(&cfg, Some("x".into())).await;
    assert!(!r.ok && r.error.is_some());
}

// ---------------------------------------------------------------------------------------------
// Test entry points
// ---------------------------------------------------------------------------------------------

const MYSQLS: [DbKind; 2] = [DbKind::Mariadb, DbKind::Mysql];

macro_rules! engine_tests {
    ($($test:ident => $f:ident),* $(,)?) => {
        mod pg {
            use super::*;
            $(#[tokio::test(flavor = "multi_thread")] #[ignore] async fn $test() { $f(&Env::pg().await).await }
            )*
        }
        mod mysql_family {
            use super::*;
            $(#[tokio::test(flavor = "multi_thread")] #[ignore] async fn $test() { for k in MYSQLS { $f(&Env::my(k).await).await } }
            )*
        }
        mod sqlite {
            use super::*;
            $(#[tokio::test(flavor = "multi_thread")] #[ignore] async fn $test() { $f(&Env::lite().await).await }
            )*
        }
    };
}

engine_tests! {
    catalog => t_catalog,
    fetch_rows => t_fetch,
    type_fidelity => t_types,
    apply_changes => t_apply,
    execute => t_execute,
    context => t_context,
    cancel => t_cancel,
    manager_rules => t_rules,
    connect_errors => t_connect_errors,
}
