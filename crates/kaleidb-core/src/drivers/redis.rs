//! Redis driver (redis crate 1.x, one `ConnectionManager` per logical database).
//!
//! Paths: `[]` keyspaces ("0".."N" that hold keys), `[db]` top-level key groups (split on `:`),
//! `[db, "prefix:"]` the next level, and a key itself is `[db, fullKey]`. The key tree is built from `SCAN`
//! (never `KEYS`) and capped at ~2000 keys per level.
//!
//! `KeyInspect.type` is the Redis type name (`string`, `hash`, `list`, `set`, `zset`, `stream`), with
//! `json` for the RedisJSON module. Values: string -> string, hash -> object, list/set -> array,
//! zset -> `[[member, score], ...]`, stream -> `[{id, fields}, ...]`, json -> the document.
use crate::driver::Driver;
use crate::error::{Error, Result};
use crate::model::*;
use async_trait::async_trait;
use redis::aio::ConnectionManager;
use redis::Value as Reply;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::Instant;
use tokio::sync::Mutex;

const TREE_KEY_CAP: usize = 2000;
const SCAN_ITER_CAP: usize = 400;
const VALUE_CAP: usize = 1000;
const STREAM_CAP: usize = 200;
const LOAD_ALL_CAP: usize = 5000;
const DELIM: char = ':';

pub struct RedisDriver {
    base: url::Url,
    default_db: i64,
    conns: Mutex<HashMap<i64, ConnectionManager>>,
}

fn qerr(e: impl std::fmt::Display) -> Error {
    Error::Query(e.to_string())
}

impl RedisDriver {
    pub async fn connect(cfg: &ConnectionConfig, password: Option<String>) -> Result<Self> {
        let mut base = match cfg.options.get("url").map(|u| u.trim()).filter(|u| !u.is_empty()) {
            Some(u) => url::Url::parse(u).map_err(|e| Error::Connection(format!("Invalid Redis URL: {e}")))?,
            None => {
                let mut u = url::Url::parse(if cfg.ssl { "rediss://localhost" } else { "redis://localhost" }).unwrap();
                let host = cfg.host.clone().filter(|h| !h.is_empty()).unwrap_or_else(|| "localhost".into());
                u.set_host(Some(&host)).map_err(|e| Error::Connection(format!("Invalid host: {e}")))?;
                let _ = u.set_port(Some(cfg.port.unwrap_or(6379)));
                u
            }
        };
        if let Some(user) = cfg.user.as_deref().filter(|u| !u.is_empty()) {
            let _ = base.set_username(user);
        }
        if let Some(pw) = password.as_deref().filter(|p| !p.is_empty()) {
            let _ = base.set_password(Some(pw));
        }
        if cfg.options.get("insecure").map(|v| v == "true").unwrap_or(false) {
            base.set_fragment(Some("insecure"));
        }
        let from_url = base.path().trim_start_matches('/').parse::<i64>().ok();
        let default_db = cfg
            .options
            .get("db")
            .and_then(|d| d.trim().parse::<i64>().ok())
            .or_else(|| cfg.database.as_deref().and_then(|d| d.trim().parse::<i64>().ok()))
            .or(from_url)
            .unwrap_or(0);
        let d = Self { base, default_db, conns: Mutex::new(HashMap::new()) };
        let mut c = d.conn(default_db).await?;
        redis::cmd("PING").query_async::<String>(&mut c).await.map_err(|e| Error::Connection(e.to_string()))?;
        Ok(d)
    }

    async fn conn(&self, db: i64) -> Result<ConnectionManager> {
        let mut map = self.conns.lock().await;
        if let Some(c) = map.get(&db) {
            return Ok(c.clone());
        }
        let mut u = self.base.clone();
        u.set_path(&format!("/{db}"));
        let client = redis::Client::open(u.as_str()).map_err(|e| Error::Connection(e.to_string()))?;
        let cm = ConnectionManager::new(client).await.map_err(|e| Error::Connection(e.to_string()))?;
        map.insert(db, cm.clone());
        Ok(cm)
    }

    fn parse_db(&self, s: &str) -> Result<i64> {
        s.trim().parse::<i64>().map_err(|_| Error::NotFound(format!("`{s}` is not a Redis database index")))
    }

    fn key_path<'a>(&self, path: &'a [String]) -> Result<(i64, &'a str)> {
        match path {
            [db, key] => Ok((self.parse_db(db)?, key)),
            _ => Err(Error::NotFound("Expected a [db, key] path".into())),
        }
    }

    async fn type_of(&self, c: &mut ConnectionManager, key: &str) -> Result<String> {
        let t: String = redis::cmd("TYPE").arg(key).query_async(c).await?;
        if t == "none" {
            return Err(Error::NotFound(format!("Key `{key}` does not exist")));
        }
        if t == "ReJSON-RL" {
            return Ok("json".into());
        }
        Ok(t)
    }

    /// Collects up to `cap` distinct keys matching `pattern` with `SCAN`.
    async fn scan_collect(&self, c: &mut ConnectionManager, pattern: &str, cap: usize) -> Result<(Vec<String>, bool)> {
        let mut cursor = "0".to_string();
        let mut seen: HashSet<String> = HashSet::new();
        let mut keys = Vec::new();
        let mut complete = false;
        for _ in 0..SCAN_ITER_CAP {
            let (next, batch) = scan_once(c, &cursor, pattern, 1000).await?;
            for k in batch {
                if seen.insert(k.clone()) {
                    keys.push(k);
                }
            }
            cursor = next;
            if cursor == "0" {
                complete = true;
                break;
            }
            if keys.len() >= cap {
                break;
            }
        }
        let truncated = !complete || keys.len() > cap;
        keys.truncate(cap);
        Ok((keys, truncated))
    }

    /// TYPE and PTTL (ms, negative = none) for each key in one round trip.
    async fn types_of(&self, c: &mut ConnectionManager, keys: &[String]) -> Vec<(String, i64)> {
        if keys.is_empty() {
            return vec![];
        }
        let mut pipe = redis::pipe();
        for k in keys {
            pipe.cmd("TYPE").arg(k);
            pipe.cmd("PTTL").arg(k);
        }
        match pipe.query_async::<Vec<Reply>>(c).await {
            Ok(v) => v
                .chunks(2)
                .map(|p| {
                    let ty = text_of(&p[0]);
                    let ty = if ty == "ReJSON-RL" { "json".to_string() } else { ty };
                    let ttl = match p.get(1) {
                        Some(Reply::Int(n)) => *n,
                        _ => -1,
                    };
                    (ty, ttl)
                })
                .collect(),
            Err(_) => vec![("unknown".to_string(), -1); keys.len()],
        }
    }

    async fn length_of(&self, c: &mut ConnectionManager, key: &str, ty: &str) -> Option<i64> {
        let cmd = match ty {
            "string" => "STRLEN",
            "hash" => "HLEN",
            "list" => "LLEN",
            "set" => "SCARD",
            "zset" => "ZCARD",
            "stream" => "XLEN",
            _ => return None,
        };
        redis::cmd(cmd).arg(key).query_async::<i64>(c).await.ok()
    }

    async fn read_value(&self, c: &mut ConnectionManager, key: &str, ty: &str) -> Result<Value> {
        Ok(match ty {
            "string" => {
                let bytes: Vec<u8> = redis::cmd("GET").arg(key).query_async(c).await?;
                Value::String(String::from_utf8_lossy(&bytes).into_owned())
            }
            "hash" => {
                let pairs = load_hash(c, key, VALUE_CAP).await?;
                Value::Object(pairs.into_iter().collect())
            }
            "list" => {
                let items: Reply = redis::cmd("LRANGE").arg(key).arg(0).arg(VALUE_CAP as i64 - 1).query_async(c).await?;
                Value::Array(reply_items(&items).iter().map(|r| Value::String(text_of(r))).collect())
            }
            "set" => Value::Array(load_set(c, key, VALUE_CAP).await?.into_iter().map(Value::String).collect()),
            "zset" => {
                let items: Reply = redis::cmd("ZRANGE").arg(key).arg(0).arg(VALUE_CAP as i64 - 1).arg("WITHSCORES").query_async(c).await?;
                Value::Array(
                    zset_pairs(&items).into_iter().map(|(m, s)| json!([m, s])).collect(),
                )
            }
            "stream" => {
                let items: Reply = redis::cmd("XREVRANGE").arg(key).arg("+").arg("-").arg("COUNT").arg(STREAM_CAP).query_async(c).await?;
                Value::Array(stream_entries(&items))
            }
            "json" => {
                let s: String = redis::cmd("JSON.GET").arg(key).arg(".").query_async(c).await?;
                serde_json::from_str(&s).unwrap_or(Value::String(s))
            }
            other => return Err(Error::Unsupported(format!("Reading `{other}` keys isn't supported"))),
        })
    }

    /// Rows for the generic grid: (columns, all loaded rows, total length, whether we stopped early).
    async fn load_rows(&self, c: &mut ConnectionManager, key: &str, ty: &str, cap: usize) -> Result<(Vec<&'static str>, Vec<Vec<Value>>, bool)> {
        Ok(match ty {
            "string" => {
                let bytes: Vec<u8> = redis::cmd("GET").arg(key).query_async(c).await?;
                (vec!["field", "value"], vec![vec![json!("value"), Value::String(String::from_utf8_lossy(&bytes).into_owned())]], false)
            }
            "hash" => {
                let pairs = load_hash(c, key, cap + 1).await?;
                let more = pairs.len() > cap;
                (vec!["field", "value"], pairs.into_iter().take(cap).map(|(k, v)| vec![Value::String(k), v]).collect(), more)
            }
            "list" => {
                let items: Reply = redis::cmd("LRANGE").arg(key).arg(0).arg(cap as i64).query_async(c).await?;
                let items = reply_items(&items);
                let more = items.len() > cap;
                (
                    vec!["index", "value"],
                    items.iter().take(cap).enumerate().map(|(i, r)| vec![json!(i), Value::String(text_of(r))]).collect(),
                    more,
                )
            }
            "set" => {
                let members = load_set(c, key, cap + 1).await?;
                let more = members.len() > cap;
                (
                    vec!["index", "value"],
                    members.into_iter().take(cap).enumerate().map(|(i, m)| vec![json!(i), Value::String(m)]).collect(),
                    more,
                )
            }
            "zset" => {
                let items: Reply = redis::cmd("ZRANGE").arg(key).arg(0).arg(cap as i64).arg("WITHSCORES").query_async(c).await?;
                let pairs = zset_pairs(&items);
                let more = pairs.len() > cap;
                (vec!["member", "score"], pairs.into_iter().take(cap).map(|(m, s)| vec![Value::String(m), json!(s)]).collect(), more)
            }
            "stream" => {
                let items: Reply = redis::cmd("XRANGE").arg(key).arg("-").arg("+").arg("COUNT").arg(cap + 1).query_async(c).await?;
                let entries = stream_entries(&items);
                let more = entries.len() > cap;
                (
                    vec!["id", "fields"],
                    entries.into_iter().take(cap).map(|e| vec![e["id"].clone(), e["fields"].clone()]).collect(),
                    more,
                )
            }
            "json" => {
                let s: String = redis::cmd("JSON.GET").arg(key).arg(".").query_async(c).await?;
                let v: Value = serde_json::from_str(&s).unwrap_or(Value::String(s));
                let rows = match v {
                    Value::Object(m) => m.into_iter().map(|(k, v)| vec![Value::String(k), v]).collect(),
                    other => vec![vec![json!("$"), other]],
                };
                (vec!["field", "value"], rows, false)
            }
            other => return Err(Error::Unsupported(format!("Browsing `{other}` keys isn't supported"))),
        })
    }
}

async fn scan_once(c: &mut ConnectionManager, cursor: &str, pattern: &str, count: u64) -> Result<(String, Vec<String>)> {
    let mut cmd = redis::cmd("SCAN");
    cmd.arg(cursor);
    if !pattern.is_empty() && pattern != "*" {
        cmd.arg("MATCH").arg(pattern);
    }
    cmd.arg("COUNT").arg(count);
    let reply: Reply = cmd.query_async(c).await?;
    match reply {
        Reply::Array(mut parts) if parts.len() == 2 => {
            let keys = reply_items(&parts[1]).iter().map(text_of).collect();
            let cur = text_of(&parts.remove(0));
            Ok((cur, keys))
        }
        _ => Err(qerr("Unexpected SCAN reply")),
    }
}

async fn load_hash(c: &mut ConnectionManager, key: &str, cap: usize) -> Result<Vec<(String, Value)>> {
    let mut cursor = "0".to_string();
    let mut out: Vec<(String, Value)> = Vec::new();
    let mut seen = HashSet::new();
    loop {
        let reply: Reply = redis::cmd("HSCAN").arg(key).arg(&cursor).arg("COUNT").arg(500).query_async(c).await?;
        let Reply::Array(parts) = reply else { break };
        if parts.len() != 2 {
            break;
        }
        for pair in reply_items(&parts[1]).chunks(2) {
            if let [k, v] = pair {
                let k = text_of(k);
                if seen.insert(k.clone()) {
                    out.push((k, Value::String(text_of(v))));
                }
            }
        }
        cursor = text_of(&parts[0]);
        if cursor == "0" || out.len() >= cap {
            break;
        }
    }
    out.truncate(cap);
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

async fn load_set(c: &mut ConnectionManager, key: &str, cap: usize) -> Result<Vec<String>> {
    let mut cursor = "0".to_string();
    let mut out: Vec<String> = Vec::new();
    let mut seen = HashSet::new();
    loop {
        let reply: Reply = redis::cmd("SSCAN").arg(key).arg(&cursor).arg("COUNT").arg(500).query_async(c).await?;
        let Reply::Array(parts) = reply else { break };
        if parts.len() != 2 {
            break;
        }
        for m in reply_items(&parts[1]) {
            let m = text_of(m);
            if seen.insert(m.clone()) {
                out.push(m);
            }
        }
        cursor = text_of(&parts[0]);
        if cursor == "0" || out.len() >= cap {
            break;
        }
    }
    out.truncate(cap);
    out.sort();
    Ok(out)
}

// ---------------------------------------------------------------------------------------------
// Reply helpers (pure)
// ---------------------------------------------------------------------------------------------

fn reply_items(v: &Reply) -> &[Reply] {
    match v {
        Reply::Array(a) | Reply::Set(a) => a,
        _ => &[],
    }
}

fn text_of(v: &Reply) -> String {
    match v {
        Reply::BulkString(b) => String::from_utf8_lossy(b).into_owned(),
        Reply::SimpleString(s) => s.clone(),
        Reply::Okay => "OK".into(),
        Reply::Int(i) => i.to_string(),
        Reply::Double(d) => d.to_string(),
        Reply::Boolean(b) => b.to_string(),
        Reply::VerbatimString { text, .. } => text.clone(),
        Reply::Nil => String::new(),
        other => reply_json(other).to_string(),
    }
}

fn zset_pairs(v: &Reply) -> Vec<(String, f64)> {
    let items = reply_items(v);
    if items.iter().all(|i| matches!(i, Reply::Array(_))) && !items.is_empty() {
        // RESP3 shape: [[member, score], ...]
        return items
            .iter()
            .filter_map(|p| match reply_items(p) {
                [m, s] => Some((text_of(m), text_of(s).parse().unwrap_or(0.0))),
                _ => None,
            })
            .collect();
    }
    items.chunks(2).filter_map(|p| match p {
        [m, s] => Some((text_of(m), text_of(s).parse().unwrap_or(0.0))),
        _ => None,
    }).collect()
}

/// `[[id, [field, value, ...]], ...]` -> `[{id, fields: {field: value}}]`
fn stream_entries(v: &Reply) -> Vec<Value> {
    reply_items(v)
        .iter()
        .filter_map(|e| match reply_items(e) {
            [id, fields] => {
                let mut m = Map::new();
                for kv in reply_items(fields).chunks(2) {
                    if let [k, val] = kv {
                        m.insert(text_of(k), Value::String(text_of(val)));
                    }
                }
                Some(json!({"id": text_of(id), "fields": Value::Object(m)}))
            }
            _ => None,
        })
        .collect()
}

/// Generic reply -> JSON (maps become objects, bulk strings become strings).
pub(crate) fn reply_json(v: &Reply) -> Value {
    match v {
        Reply::Nil => Value::Null,
        Reply::Int(i) => json!(i),
        Reply::BulkString(b) => Value::String(String::from_utf8_lossy(b).into_owned()),
        Reply::SimpleString(s) => Value::String(s.clone()),
        Reply::Okay => Value::String("OK".into()),
        Reply::Array(a) | Reply::Set(a) => Value::Array(a.iter().map(reply_json).collect()),
        Reply::Map(m) => Value::Object(m.iter().map(|(k, v)| (text_of(k), reply_json(v))).collect()),
        Reply::Attribute { data, .. } => reply_json(data),
        Reply::Double(d) => serde_json::Number::from_f64(*d).map(Value::Number).unwrap_or_else(|| Value::String(d.to_string())),
        Reply::Boolean(b) => Value::Bool(*b),
        Reply::VerbatimString { text, .. } => Value::String(text.clone()),
        Reply::BigNumber(n) => Value::String(format!("{n:?}")),
        Reply::Push { data, .. } => Value::Array(data.iter().map(reply_json).collect()),
        Reply::ServerError(e) => Value::String(format!("{} {}", e.code(), e.details().unwrap_or(""))),
        #[allow(unreachable_patterns)]
        _ => Value::Null,
    }
}

fn json_type(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "bool",
        Value::Number(n) if n.is_i64() || n.is_u64() => "int",
        Value::Number(_) => "float",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

fn col_type(rows: &[Vec<Value>], i: usize) -> String {
    let mut seen: Vec<&'static str> = Vec::new();
    for r in rows {
        let t = json_type(&r[i]);
        if t != "null" && !seen.contains(&t) {
            seen.push(t);
        }
    }
    if seen.is_empty() { "null".into() } else { seen.join("|") }
}

fn table(cols: &[&str], rows: Vec<Vec<Value>>) -> QueryResult {
    QueryResult {
        columns: cols.iter().enumerate().map(|(i, c)| ResultColumn { name: (*c).into(), data_type: col_type(&rows, i) }).collect(),
        rows,
        ..Default::default()
    }
}

fn is_scalar(v: &Reply) -> bool {
    !matches!(v, Reply::Array(_) | Reply::Set(_) | Reply::Map(_) | Reply::Push { .. } | Reply::Attribute { .. })
}

/// Turns any reply into a grid-friendly table. `command` is the upper-cased command name (it decides how
/// RESP2 flat arrays that really are maps are shown).
pub(crate) fn reply_to_result(command: &str, reply: &Reply, limit: usize) -> QueryResult {
    let flat_map_cmd = matches!(command, "HGETALL" | "CONFIG" | "XINFO" | "FUNCTION") ;
    let mut result = match reply {
        Reply::Map(m) => table(
            &["field", "value"],
            m.iter().map(|(k, v)| vec![Value::String(text_of(k)), reply_json(v)]).collect(),
        ),
        Reply::BulkString(_) | Reply::VerbatimString { .. } if command == "INFO" => {
            let text = text_of(reply);
            let rows = text
                .lines()
                .filter_map(|l| {
                    let l = l.trim();
                    if l.is_empty() || l.starts_with('#') {
                        return None;
                    }
                    l.split_once(':').map(|(k, v)| vec![Value::String(k.into()), Value::String(v.into())])
                })
                .collect();
            table(&["key", "value"], rows)
        }
        Reply::Array(items) | Reply::Set(items) => {
            if flat_map_cmd && items.len() % 2 == 0 && items.iter().step_by(2).all(is_scalar) {
                table(
                    &["field", "value"],
                    items.chunks(2).map(|p| vec![Value::String(text_of(&p[0])), reply_json(&p[1])]).collect(),
                )
            } else if !items.is_empty()
                && items.iter().all(|i| matches!(i, Reply::Array(a) if a.len() == items.len().min(a.len()) && a.iter().all(is_scalar)))
                && {
                    let w = reply_items(&items[0]).len();
                    w > 0 && w <= 12 && items.iter().all(|i| reply_items(i).len() == w)
                }
            {
                let w = reply_items(&items[0]).len();
                let names: Vec<String> = (1..=w).map(|i| format!("col{i}")).collect();
                let rows: Vec<Vec<Value>> = items.iter().map(|i| reply_items(i).iter().map(reply_json).collect()).collect();
                let refs: Vec<&str> = names.iter().map(String::as_str).collect();
                table(&refs, rows)
            } else if items.is_empty() {
                table(&["index", "value"], vec![])
            } else {
                table(&["index", "value"], items.iter().enumerate().map(|(i, r)| vec![json!(i), reply_json(r)]).collect())
            }
        }
        other => table(&["result"], vec![vec![reply_json(other)]]),
    };
    if result.rows.len() > limit {
        result.rows.truncate(limit);
        result.truncated = true;
    }
    result
}

// ---------------------------------------------------------------------------------------------
// Command-line tokenizer (redis-cli compatible quoting)
// ---------------------------------------------------------------------------------------------

/// Splits one command line into arguments. Double quotes support `\n \r \t \b \a \\ \" \xHH`, single quotes
/// only `\'`; unquoted words end at whitespace.
pub(crate) fn tokenize(line: &str) -> Result<Vec<Vec<u8>>> {
    let b = line.as_bytes();
    let mut i = 0;
    let mut out: Vec<Vec<u8>> = Vec::new();
    while i < b.len() {
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= b.len() {
            break;
        }
        let mut cur: Vec<u8> = Vec::new();
        match b[i] {
            b'"' => {
                i += 1;
                loop {
                    let Some(&c) = b.get(i) else { return Err(qerr("Unterminated double quote")) };
                    if c == b'\\' && i + 1 < b.len() {
                        i += 1;
                        let e = b[i];
                        if e == b'x' && i + 2 < b.len() + 0 && b.get(i + 1).map(|h| h.is_ascii_hexdigit()).unwrap_or(false) && b.get(i + 2).map(|h| h.is_ascii_hexdigit()).unwrap_or(false) {
                            let hex = std::str::from_utf8(&b[i + 1..i + 3]).unwrap();
                            cur.push(u8::from_str_radix(hex, 16).unwrap());
                            i += 3;
                            continue;
                        }
                        cur.push(match e {
                            b'n' => b'\n',
                            b'r' => b'\r',
                            b't' => b'\t',
                            b'b' => 8,
                            b'a' => 7,
                            other => other,
                        });
                        i += 1;
                    } else if c == b'"' {
                        i += 1;
                        if i < b.len() && !b[i].is_ascii_whitespace() {
                            return Err(qerr("Closing quote must be followed by a space"));
                        }
                        break;
                    } else {
                        cur.push(c);
                        i += 1;
                    }
                }
            }
            b'\'' => {
                i += 1;
                loop {
                    let Some(&c) = b.get(i) else { return Err(qerr("Unterminated single quote")) };
                    if c == b'\\' && b.get(i + 1) == Some(&b'\'') {
                        cur.push(b'\'');
                        i += 2;
                    } else if c == b'\'' {
                        i += 1;
                        if i < b.len() && !b[i].is_ascii_whitespace() {
                            return Err(qerr("Closing quote must be followed by a space"));
                        }
                        break;
                    } else {
                        cur.push(c);
                        i += 1;
                    }
                }
            }
            _ => {
                while i < b.len() && !b[i].is_ascii_whitespace() {
                    cur.push(b[i]);
                    i += 1;
                }
            }
        }
        out.push(cur);
    }
    Ok(out)
}

/// Splits a script into command lines: blank lines and `#` / `//` comment lines are skipped.
pub(crate) fn command_lines(text: &str) -> Vec<&str> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with("//"))
        .collect()
}

// ---------------------------------------------------------------------------------------------
// Key tree (pure)
// ---------------------------------------------------------------------------------------------

/// One level of the `:`-delimited key tree below `prefix`: (groups with key counts, leaf keys).
pub(crate) fn split_level(keys: &[String], prefix: &str) -> (Vec<(String, u64)>, Vec<String>) {
    let mut groups: BTreeMap<String, u64> = BTreeMap::new();
    let mut leaves = Vec::new();
    for k in keys {
        let Some(rest) = k.strip_prefix(prefix) else { continue };
        match rest.find(DELIM) {
            // A group needs something after the delimiter; a trailing `:` alone is a plain key.
            Some(pos) if pos > 0 && pos + 1 < rest.len() => {
                let name = &rest[..pos + 1];
                *groups.entry(format!("{prefix}{name}")).or_default() += 1;
            }
            _ => leaves.push(k.clone()),
        }
    }
    leaves.sort();
    (groups.into_iter().collect(), leaves)
}

/// Short human TTL text ("45s", "5m", "3h", "2d"); `None` when the key doesn't expire.
pub(crate) fn ttl_text(pttl_ms: i64) -> Option<String> {
    if pttl_ms < 0 {
        return None;
    }
    let s = (pttl_ms + 999) / 1000;
    Some(match s {
        0..=59 => format!("{s}s"),
        60..=3599 => format!("{}m", s / 60),
        3600..=86399 => format!("{}h", s / 3600),
        _ => format!("{}d", s / 86400),
    })
}

fn glob_escape(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        if matches!(c, '*' | '?' | '[' | ']' | '\\') {
            o.push('\\');
        }
        o.push(c);
    }
    o
}

/// `INFO keyspace` -> [(db index, key count)].
pub(crate) fn parse_keyspace(info: &str) -> Vec<(i64, u64)> {
    let mut v: Vec<(i64, u64)> = info
        .lines()
        .filter_map(|l| {
            let (name, rest) = l.trim().split_once(':')?;
            let idx = name.strip_prefix("db")?.parse::<i64>().ok()?;
            let keys = rest.split(',').find_map(|p| p.strip_prefix("keys="))?.parse::<u64>().ok()?;
            Some((idx, keys))
        })
        .collect();
    v.sort();
    v
}

fn leaf_name(key: &str, prefix: &str) -> String {
    key.strip_prefix(prefix).filter(|s| !s.is_empty()).unwrap_or(key).to_string()
}

fn cmp_json(a: &Value, b: &Value) -> std::cmp::Ordering {
    match (a.as_f64(), b.as_f64()) {
        (Some(x), Some(y)) => x.partial_cmp(&y).unwrap_or(std::cmp::Ordering::Equal),
        _ => text_json(a).cmp(&text_json(b)),
    }
}

fn text_json(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

fn row_matches(row: &[Value], cols: &[&str], f: &Filter) -> bool {
    let Some(i) = cols.iter().position(|c| *c == f.column) else { return true };
    let cell = text_json(&row[i]);
    let want = f.value.as_ref().map(text_json).unwrap_or_default();
    match f.op {
        FilterOp::Eq => cell == want,
        FilterOp::Neq => cell != want,
        FilterOp::Gt => cmp_json(&row[i], &json!(want.parse::<f64>().map(Value::from).unwrap_or(Value::String(want.clone())))).is_gt(),
        FilterOp::Gte => cmp_json(&row[i], &json!(want.parse::<f64>().map(Value::from).unwrap_or(Value::String(want.clone())))).is_ge(),
        FilterOp::Lt => cmp_json(&row[i], &json!(want.parse::<f64>().map(Value::from).unwrap_or(Value::String(want.clone())))).is_lt(),
        FilterOp::Lte => cmp_json(&row[i], &json!(want.parse::<f64>().map(Value::from).unwrap_or(Value::String(want.clone())))).is_le(),
        FilterOp::Contains => cell.to_lowercase().contains(&want.to_lowercase()),
        FilterOp::StartsWith => cell.to_lowercase().starts_with(&want.to_lowercase()),
        FilterOp::EndsWith => cell.to_lowercase().ends_with(&want.to_lowercase()),
        FilterOp::IsNull => row[i].is_null() || cell.is_empty(),
        FilterOp::NotNull => !row[i].is_null() && !cell.is_empty(),
        FilterOp::In => match &f.value {
            Some(Value::Array(a)) => a.iter().any(|x| text_json(x) == cell),
            _ => want.split(',').any(|p| p.trim() == cell),
        },
        FilterOp::Raw => true,
    }
}

// ---------------------------------------------------------------------------------------------
// Driver
// ---------------------------------------------------------------------------------------------

#[async_trait]
impl Driver for RedisDriver {
    fn kind(&self) -> DbKind {
        DbKind::Redis
    }

    async fn ping(&self) -> Result<TestResult> {
        let mut c = self.conn(self.default_db).await?;
        let t = Instant::now();
        redis::cmd("PING").query_async::<String>(&mut c).await.map_err(|e| Error::Connection(e.to_string()))?;
        let latency = t.elapsed().as_millis() as u64;
        let info: String = redis::cmd("INFO").arg("server").query_async(&mut c).await.unwrap_or_default();
        let version = info.lines().find_map(|l| l.strip_prefix("redis_version:")).map(|v| v.trim().to_string());
        Ok(TestResult { ok: true, latency_ms: Some(latency), server_version: version, error: None })
    }

    async fn list_children(&self, path: &[String]) -> Result<Vec<SchemaNode>> {
        match path {
            [] => {
                let mut c = self.conn(self.default_db).await?;
                let info: String = redis::cmd("INFO").arg("keyspace").query_async(&mut c).await?;
                let mut spaces = parse_keyspace(&info);
                if spaces.is_empty() {
                    spaces.push((self.default_db, 0));
                }
                Ok(spaces
                    .into_iter()
                    .map(|(i, n)| SchemaNode {
                        name: i.to_string(),
                        kind: NodeKind::Keyspace,
                        path: vec![i.to_string()],
                        has_children: n > 0,
                        detail: Some(n.to_string()),
                        subtype: None,
                    })
                    .collect())
            }
            [db] | [db, _] => {
                let dbi = self.parse_db(db)?;
                let prefix = path.get(1).map(String::as_str).unwrap_or("");
                let mut c = self.conn(dbi).await?;
                let pattern = if prefix.is_empty() { "*".to_string() } else { format!("{}*", glob_escape(prefix)) };
                let (keys, capped) = self.scan_collect(&mut c, &pattern, TREE_KEY_CAP).await?;
                let (groups, leaves) = split_level(&keys, prefix);
                let plus = if capped { "+" } else { "" };
                let mut nodes: Vec<SchemaNode> = groups
                    .into_iter()
                    .map(|(full, n)| SchemaNode {
                        name: leaf_name(&full, prefix),
                        kind: NodeKind::Keygroup,
                        path: vec![db.clone(), full],
                        has_children: true,
                        detail: Some(format!("{n}{plus}")),
                        subtype: None,
                    })
                    .collect();
                let types = self.types_of(&mut c, &leaves).await;
                nodes.extend(leaves.into_iter().zip(types).map(|(k, (t, ttl))| SchemaNode {
                    name: leaf_name(&k, prefix),
                    kind: NodeKind::Key,
                    path: vec![db.clone(), k],
                    has_children: false,
                    detail: ttl_text(ttl),
                    subtype: Some(t),
                }));
                Ok(nodes)
            }
            _ => Ok(vec![]),
        }
    }

    async fn describe(&self, path: &[String]) -> Result<TableInfo> {
        let ty = if let Ok((db, key)) = self.key_path(path) {
            let mut c = self.conn(db).await?;
            self.type_of(&mut c, key).await.ok()
        } else {
            None
        };
        let (a, b) = match ty.as_deref() {
            Some("list") => ("index", "value"),
            Some("zset") => ("member", "score"),
            Some("stream") => ("id", "fields"),
            _ => ("field", "value"),
        };
        let col = |name: &str, pk: bool| ColumnInfo {
            name: name.into(),
            data_type: "string".into(),
            nullable: false,
            is_primary_key: pk,
            default_value: None,
            foreign_key: None,
            comment: None,
        };
        Ok(TableInfo {
            path: path.to_vec(),
            kind: NodeKind::Key,
            columns: vec![col(a, true), col(b, false)],
            indexes: vec![],
            primary_key: vec![a.into()],
            row_estimate: None,
            ddl: None,
        })
    }

    async fn describe_schema(&self, _path: &[String]) -> Result<Vec<TableInfo>> {
        Ok(vec![])
    }

    async fn fetch_rows(&self, path: &[String], req: &BrowseRequest) -> Result<BrowseResult> {
        let started = Instant::now();
        let (db, key) = self.key_path(path)?;
        let mut c = self.conn(db).await?;
        let ty = self.type_of(&mut c, key).await?;
        let total = self.length_of(&mut c, key, &ty).await;
        let offset = req.offset as usize;
        let limit = req.limit.max(1) as usize;
        let unfiltered = req.filters.is_empty() && req.sort.is_empty();
        // Cheap server-side paging where the type allows it.
        if unfiltered && total.map(|t| t as usize > LOAD_ALL_CAP).unwrap_or(false) {
            match ty.as_str() {
                "list" => {
                    let items: Reply = redis::cmd("LRANGE").arg(key).arg(offset as i64).arg((offset + limit) as i64 - 1).query_async(&mut c).await?;
                    let rows = reply_items(&items).iter().enumerate().map(|(i, r)| vec![json!(offset + i), Value::String(text_of(r))]).collect();
                    let mut r = table(&["index", "value"], rows);
                    r.duration_ms = started.elapsed().as_millis() as u64;
                    r.truncated = total.map(|t| (offset + limit) < t as usize).unwrap_or(false);
                    return Ok(BrowseResult { result: r, total_rows: total });
                }
                "zset" => {
                    let items: Reply = redis::cmd("ZRANGE").arg(key).arg(offset as i64).arg((offset + limit) as i64 - 1).arg("WITHSCORES").query_async(&mut c).await?;
                    let rows = zset_pairs(&items).into_iter().map(|(m, s)| vec![Value::String(m), json!(s)]).collect();
                    let mut r = table(&["member", "score"], rows);
                    r.duration_ms = started.elapsed().as_millis() as u64;
                    r.truncated = total.map(|t| (offset + limit) < t as usize).unwrap_or(false);
                    return Ok(BrowseResult { result: r, total_rows: total });
                }
                _ => {}
            }
        }
        let cap = if unfiltered { (offset + limit).min(LOAD_ALL_CAP.max(offset + limit)) } else { LOAD_ALL_CAP };
        let (cols, mut rows, more) = self.load_rows(&mut c, key, &ty, cap).await?;
        for f in &req.filters {
            rows.retain(|r| row_matches(r, &cols, f));
        }
        for s in req.sort.iter().rev() {
            if let Some(i) = cols.iter().position(|c| *c == s.column) {
                rows.sort_by(|a, b| {
                    let o = cmp_json(&a[i], &b[i]);
                    if s.dir == SortDir::Desc { o.reverse() } else { o }
                });
            }
        }
        let matched = rows.len();
        let page: Vec<Vec<Value>> = rows.into_iter().skip(offset).take(limit).collect();
        let total_rows = if req.filters.is_empty() { total } else { Some(matched as i64) };
        let mut r = table(&cols, page);
        r.duration_ms = started.elapsed().as_millis() as u64;
        r.truncated = more || total_rows.map(|t| (offset + r.rows.len()) < t as usize).unwrap_or(false);
        Ok(BrowseResult { result: r, total_rows })
    }

    async fn apply_changes(&self, path: &[String], changes: &[RowChange], dry_run: bool) -> Result<ApplyResult> {
        let (db, key) = self.key_path(path)?;
        let mut c = self.conn(db).await?;
        let ty = self.type_of(&mut c, key).await?;
        let mut cmds: Vec<Vec<String>> = Vec::new();
        let get = |r: &Record, k: &str| r.get(k).map(text_json);
        let missing = |what: &str| Error::Query(format!("Missing `{what}` in the row"));
        for ch in changes {
            match (ty.as_str(), ch) {
                ("hash", RowChange::Update { key: k, set }) => {
                    let field = get(k, "field").ok_or_else(|| missing("field"))?;
                    if let Some(new_field) = set.get("field").map(text_json).filter(|n| *n != field) {
                        let v = match set.get("value") {
                            Some(v) => text_json(v),
                            None => {
                                let cur: Option<Vec<u8>> = redis::cmd("HGET").arg(key).arg(&field).query_async(&mut c).await?;
                                String::from_utf8_lossy(&cur.unwrap_or_default()).into_owned()
                            }
                        };
                        cmds.push(vec!["HDEL".into(), key.into(), field.clone()]);
                        cmds.push(vec!["HSET".into(), key.into(), new_field, v]);
                    } else if let Some(v) = set.get("value") {
                        cmds.push(vec!["HSET".into(), key.into(), field, text_json(v)]);
                    }
                }
                ("hash", RowChange::Insert { values }) => {
                    let f = get(values, "field").ok_or_else(|| missing("field"))?;
                    cmds.push(vec!["HSET".into(), key.into(), f, get(values, "value").unwrap_or_default()]);
                }
                ("hash", RowChange::Delete { key: k }) => {
                    cmds.push(vec!["HDEL".into(), key.into(), get(k, "field").ok_or_else(|| missing("field"))?]);
                }
                ("list", RowChange::Update { key: k, set }) => {
                    let i = get(k, "index").ok_or_else(|| missing("index"))?;
                    if let Some(v) = set.get("value") {
                        cmds.push(vec!["LSET".into(), key.into(), i, text_json(v)]);
                    }
                }
                ("list", RowChange::Insert { values }) => {
                    cmds.push(vec!["RPUSH".into(), key.into(), get(values, "value").unwrap_or_default()]);
                }
                ("list", RowChange::Delete { key: k }) => {
                    // Mark the element, then remove the marker (the canonical way to delete by index).
                    let i = get(k, "index").ok_or_else(|| missing("index"))?;
                    let marker = format!("__kaleidb_del_{}__", uuid::Uuid::new_v4());
                    cmds.push(vec!["LSET".into(), key.into(), i, marker.clone()]);
                    cmds.push(vec!["LREM".into(), key.into(), "1".into(), marker]);
                }
                ("set", RowChange::Update { key: k, set }) => {
                    let old = get(k, "value").ok_or_else(|| missing("value"))?;
                    if let Some(v) = set.get("value") {
                        cmds.push(vec!["SREM".into(), key.into(), old]);
                        cmds.push(vec!["SADD".into(), key.into(), text_json(v)]);
                    }
                }
                ("set", RowChange::Insert { values }) => {
                    cmds.push(vec!["SADD".into(), key.into(), get(values, "value").ok_or_else(|| missing("value"))?]);
                }
                ("set", RowChange::Delete { key: k }) => {
                    cmds.push(vec!["SREM".into(), key.into(), get(k, "value").ok_or_else(|| missing("value"))?]);
                }
                ("zset", RowChange::Update { key: k, set }) => {
                    let m = get(k, "member").ok_or_else(|| missing("member"))?;
                    let new_m = set.get("member").map(text_json).unwrap_or_else(|| m.clone());
                    let score = match set.get("score") {
                        Some(s) => text_json(s),
                        None => redis::cmd("ZSCORE").arg(key).arg(&m).query_async::<Option<String>>(&mut c).await?.unwrap_or_else(|| "0".into()),
                    };
                    if new_m != m {
                        cmds.push(vec!["ZREM".into(), key.into(), m]);
                    }
                    cmds.push(vec!["ZADD".into(), key.into(), score, new_m]);
                }
                ("zset", RowChange::Insert { values }) => {
                    let m = get(values, "member").ok_or_else(|| missing("member"))?;
                    cmds.push(vec!["ZADD".into(), key.into(), get(values, "score").unwrap_or_else(|| "0".into()), m]);
                }
                ("zset", RowChange::Delete { key: k }) => {
                    cmds.push(vec!["ZREM".into(), key.into(), get(k, "member").ok_or_else(|| missing("member"))?]);
                }
                ("string", RowChange::Update { set, .. }) => {
                    if let Some(v) = set.get("value") {
                        cmds.push(vec!["SET".into(), key.into(), text_json(v), "KEEPTTL".into()]);
                    }
                }
                (other, _) => return Err(Error::Unsupported(format!("Row edits aren't supported for `{other}` keys; edit the whole value instead"))),
            }
        }
        let statements: Vec<String> = cmds.iter().map(|c| c.iter().map(|a| quote_arg(a)).collect::<Vec<_>>().join(" ")).collect();
        if dry_run || cmds.is_empty() {
            return Ok(ApplyResult { statements, applied: 0 });
        }
        let mut pipe = redis::pipe();
        pipe.atomic();
        for cmd in &cmds {
            let mut r = redis::cmd(&cmd[0]);
            for a in &cmd[1..] {
                r.arg(a.as_str());
            }
            pipe.add_command(r).ignore();
        }
        pipe.query_async::<()>(&mut c).await?;
        Ok(ApplyResult { statements, applied: changes.len() as u64 })
    }

    async fn execute(&self, query: &str, opts: &ExecOptions) -> Result<Vec<QueryResult>> {
        let lines = command_lines(query);
        if lines.is_empty() {
            return Err(qerr("Empty command"));
        }
        let limit = if opts.limit == 0 { 1000 } else { opts.limit as usize };
        let mut db = match opts.context.as_deref().map(str::trim).filter(|c| !c.is_empty()) {
            Some(ctx) => self.parse_db(ctx)?,
            None => self.default_db,
        };
        let mut out = Vec::new();
        for line in lines {
            let started = Instant::now();
            let args = tokenize(line)?;
            let Some(name) = args.first().map(|a| String::from_utf8_lossy(a).to_uppercase()) else { continue };
            match name.as_str() {
                "SUBSCRIBE" | "PSUBSCRIBE" | "SSUBSCRIBE" | "MONITOR" | "SYNC" | "PSYNC" => {
                    return Err(Error::Unsupported(format!("{name} streams aren't supported in the console")));
                }
                "SELECT" => {
                    let n = args.get(1).map(|a| String::from_utf8_lossy(a).to_string()).unwrap_or_default();
                    db = self.parse_db(&n)?;
                    let mut c = self.conn(db).await?;
                    redis::cmd("PING").query_async::<String>(&mut c).await?;
                    let mut r = table(&["result"], vec![vec![json!("OK")]]);
                    r.statement = Some(line.to_string());
                    r.notices.push(format!("Using database {db} for the rest of this script"));
                    out.push(r);
                    continue;
                }
                _ => {}
            }
            let mut c = self.conn(db).await?;
            let mut cmd = redis::cmd(&name);
            for a in &args[1..] {
                cmd.arg(a.as_slice());
            }
            let reply: Reply = cmd.query_async(&mut c).await?;
            let sub = args.get(1).map(|a| String::from_utf8_lossy(a).to_uppercase()).unwrap_or_default();
            let class = if name == "CONFIG" && sub != "GET" { "CONFIG_OTHER" } else { name.as_str() };
            let with_scores = args[1..].iter().any(|a| a.eq_ignore_ascii_case(b"WITHSCORES"));
            let mut r = if with_scores && matches!(reply, Reply::Array(_) | Reply::Set(_)) {
                // ZRANGE ... WITHSCORES and friends: show member / score columns instead of a flat list.
                let pairs = zset_pairs(&reply);
                let mut t = table(&["member", "score"], pairs.into_iter().map(|(m, s)| vec![Value::String(m), json!(s)]).collect());
                if t.rows.len() > limit {
                    t.rows.truncate(limit);
                    t.truncated = true;
                }
                t
            } else {
                reply_to_result(class, &reply, limit)
            };
            r.duration_ms = started.elapsed().as_millis() as u64;
            r.statement = Some(line.to_string());
            if let Reply::Int(n) = reply {
                r.rows_affected = Some(n.max(0) as u64);
            }
            out.push(r);
        }
        Ok(out)
    }

    async fn inspect_key(&self, path: &[String]) -> Result<KeyInspect> {
        let (db, key) = self.key_path(path)?;
        let mut c = self.conn(db).await?;
        let ty = self.type_of(&mut c, key).await?;
        let pttl: i64 = redis::cmd("PTTL").arg(key).query_async(&mut c).await?;
        let ttl = if pttl >= 0 { Some((pttl + 999) / 1000) } else { None };
        let size_bytes = redis::cmd("MEMORY").arg("USAGE").arg(key).query_async::<Option<i64>>(&mut c).await.ok().flatten();
        let length = self.length_of(&mut c, key, &ty).await;
        let value = self.read_value(&mut c, key, &ty).await?;
        Ok(KeyInspect { key: key.to_string(), key_type: ty, ttl, size_bytes, length, value })
    }

    async fn scan_keys(&self, db: &str, pattern: &str, cursor: &str, count: u64) -> Result<(Vec<SchemaNode>, String)> {
        let dbi = self.parse_db(db)?;
        let mut c = self.conn(dbi).await?;
        let want = count.max(1) as usize;
        let mut cursor = if cursor.is_empty() { "0".to_string() } else { cursor.to_string() };
        let mut seen = HashSet::new();
        let mut keys: Vec<String> = Vec::new();
        for _ in 0..100 {
            let (next, batch) = scan_once(&mut c, &cursor, pattern, count.max(10)).await?;
            for k in batch {
                if seen.insert(k.clone()) {
                    keys.push(k);
                }
            }
            cursor = next;
            if cursor == "0" || keys.len() >= want {
                break;
            }
        }
        let types = self.types_of(&mut c, &keys).await;
        let nodes = keys
            .into_iter()
            .zip(types)
            .map(|(k, (t, ttl))| SchemaNode {
                name: k.clone(),
                kind: NodeKind::Key,
                path: vec![db.to_string(), k],
                has_children: false,
                detail: ttl_text(ttl),
                subtype: Some(t),
            })
            .collect();
        Ok((nodes, cursor))
    }

    async fn set_key(&self, path: &[String], value: &KeyInspect) -> Result<()> {
        let (db, key) = self.key_path(path)?;
        let mut c = self.conn(db).await?;
        let mut pipe = redis::pipe();
        pipe.atomic();
        let v = &value.value;
        // Only the TTL changed (or the value is one we can't rewrite faithfully): leave the data alone.
        let current_ty = self.type_of(&mut c, key).await.ok();
        if current_ty.as_deref() == Some(value.key_type.as_str()) {
            let current = self.read_value(&mut c, key, &value.key_type).await.ok();
            if current.as_ref() == Some(v) {
                apply_ttl(&mut pipe, key, value.ttl);
                pipe.query_async::<()>(&mut c).await?;
                return Ok(());
            }
            let len = self.length_of(&mut c, key, &value.key_type).await.unwrap_or(0);
            if len as usize > VALUE_CAP && value.key_type != "string" {
                return Err(Error::Unsupported(format!(
                    "This key has {len} entries, more than the {VALUE_CAP} the editor loads; use the console to change it"
                )));
            }
        }
        match value.key_type.as_str() {
            "string" => {
                let mut cmd = redis::cmd("SET");
                cmd.arg(key).arg(text_json(v));
                if let Some(t) = value.ttl.filter(|t| *t > 0) {
                    cmd.arg("EX").arg(t);
                }
                pipe.add_command(cmd).ignore();
            }
            "hash" => {
                let Value::Object(m) = v else { return Err(qerr("A hash value must be an object")) };
                if m.is_empty() {
                    return Err(qerr("A hash can't be empty; delete the key instead"));
                }
                pipe.cmd("DEL").arg(key).ignore();
                let mut cmd = redis::cmd("HSET");
                cmd.arg(key);
                for (f, val) in m {
                    cmd.arg(f).arg(text_json(val));
                }
                pipe.add_command(cmd).ignore();
            }
            "list" | "set" => {
                let Value::Array(a) = v else { return Err(qerr("This value must be an array")) };
                if a.is_empty() {
                    return Err(qerr("An empty list/set can't be stored; delete the key instead"));
                }
                pipe.cmd("DEL").arg(key).ignore();
                let mut cmd = redis::cmd(if value.key_type == "list" { "RPUSH" } else { "SADD" });
                cmd.arg(key);
                for item in a {
                    cmd.arg(text_json(item));
                }
                pipe.add_command(cmd).ignore();
            }
            "zset" => {
                let Value::Array(a) = v else { return Err(qerr("A sorted set value must be an array of [member, score]")) };
                if a.is_empty() {
                    return Err(qerr("An empty sorted set can't be stored; delete the key instead"));
                }
                pipe.cmd("DEL").arg(key).ignore();
                let mut cmd = redis::cmd("ZADD");
                cmd.arg(key);
                for item in a {
                    let (m, s) = match item {
                        Value::Array(p) if p.len() == 2 => (text_json(&p[0]), text_json(&p[1])),
                        Value::Object(o) => (
                            o.get("member").map(text_json).unwrap_or_default(),
                            o.get("score").map(text_json).unwrap_or_else(|| "0".into()),
                        ),
                        _ => return Err(qerr("Sorted set entries must be [member, score]")),
                    };
                    cmd.arg(s).arg(m);
                }
                pipe.add_command(cmd).ignore();
            }
            "json" => {
                pipe.cmd("JSON.SET").arg(key).arg("$").arg(v.to_string()).ignore();
            }
            other => return Err(Error::Unsupported(format!("Editing `{other}` keys isn't supported"))),
        }
        if value.key_type != "string" {
            apply_ttl(&mut pipe, key, value.ttl);
        } else if value.ttl.is_none() {
            pipe.cmd("PERSIST").arg(key).ignore();
        }
        pipe.query_async::<()>(&mut c).await?;
        Ok(())
    }

    async fn delete_key(&self, path: &[String]) -> Result<()> {
        let (db, key) = self.key_path(path)?;
        let mut c = self.conn(db).await?;
        redis::cmd("UNLINK").arg(key).query_async::<i64>(&mut c).await?;
        Ok(())
    }
}

fn apply_ttl(pipe: &mut redis::Pipeline, key: &str, ttl: Option<i64>) {
    match ttl {
        Some(t) if t > 0 => pipe.cmd("EXPIRE").arg(key).arg(t).ignore(),
        _ => pipe.cmd("PERSIST").arg(key).ignore(),
    };
}

fn quote_arg(a: &str) -> String {
    if !a.is_empty() && a.chars().all(|c| c.is_ascii_alphanumeric() || "_-.:/".contains(c)) {
        a.to_string()
    } else {
        format!("\"{}\"", a.replace('\\', "\\\\").replace('"', "\\\""))
    }
}

// ---------------------------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[Vec<u8>]) -> Vec<String> {
        v.iter().map(|b| String::from_utf8_lossy(b).into_owned()).collect()
    }

    #[test]
    fn tokenizer_handles_quotes() {
        assert_eq!(s(&tokenize(r#"SET "my key" 'it\'s' plain"#).unwrap()), vec!["SET", "my key", "it's", "plain"]);
        assert_eq!(s(&tokenize(r#"SET k "a\nb\"c\\d""#).unwrap()), vec!["SET", "k", "a\nb\"c\\d"]);
        assert_eq!(tokenize(r#"SET k "\xff\x41""#).unwrap()[2], vec![0xff, b'A']);
        assert_eq!(s(&tokenize("  GET   k  ").unwrap()), vec!["GET", "k"]);
        assert_eq!(s(&tokenize(r#"SET k """#).unwrap()), vec!["SET", "k", ""]);
        assert!(tokenize(r#"SET "oops"#).is_err());
        assert!(tokenize(r#"SET "a"b"#).is_err());
        assert!(tokenize("").unwrap().is_empty());
    }

    #[test]
    fn script_lines_skip_comments() {
        assert_eq!(command_lines("# hi\n\nSET a 1\n  // x\nGET a "), vec!["SET a 1", "GET a"]);
    }

    fn keys(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn key_tree_grouping() {
        let k = keys(&["user:1", "user:2", "user:profile:1", "session:a", "plain", "trailing:"]);
        let (groups, leaves) = split_level(&k, "");
        assert_eq!(groups, vec![("session:".into(), 1), ("user:".into(), 3)]);
        assert_eq!(leaves, vec!["plain".to_string(), "trailing:".to_string()]);

        let (groups, leaves) = split_level(&k, "user:");
        assert_eq!(groups, vec![("user:profile:".into(), 1)]);
        assert_eq!(leaves, vec!["user:1".to_string(), "user:2".to_string()]);
        assert_eq!(leaf_name("user:profile:", "user:"), "profile:");
        assert_eq!(leaf_name("user:1", "user:"), "1");
    }

    #[test]
    fn keyspace_parsing() {
        let info = "# Keyspace\r\ndb0:keys=12,expires=1,avg_ttl=0\r\ndb3:keys=2,expires=0,avg_ttl=0\r\n";
        assert_eq!(parse_keyspace(info), vec![(0, 12), (3, 2)]);
        assert!(parse_keyspace("# Keyspace\r\n").is_empty());
    }

    #[test]
    fn ttl_labels() {
        assert_eq!(ttl_text(-1), None);
        assert_eq!(ttl_text(45_000).as_deref(), Some("45s"));
        assert_eq!(ttl_text(300_000).as_deref(), Some("5m"));
        assert_eq!(ttl_text(7_200_000).as_deref(), Some("2h"));
        assert_eq!(ttl_text(172_800_000).as_deref(), Some("2d"));
    }

    #[test]
    fn glob_escaping() {
        assert_eq!(glob_escape("a*b?[c]\\"), "a\\*b\\?\\[c\\]\\\\");
    }

    fn bulk(s: &str) -> Reply {
        Reply::BulkString(s.as_bytes().to_vec())
    }

    #[test]
    fn replies_to_tables() {
        let r = reply_to_result("GET", &bulk("hello"), 100);
        assert_eq!(r.columns[0].name, "result");
        assert_eq!(r.rows, vec![vec![json!("hello")]]);

        let r = reply_to_result("LRANGE", &Reply::Array(vec![bulk("a"), bulk("b")]), 100);
        assert_eq!(r.columns.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), vec!["index", "value"]);
        assert_eq!(r.rows[1], vec![json!(1), json!("b")]);

        let r = reply_to_result("HGETALL", &Reply::Array(vec![bulk("f1"), bulk("v1"), bulk("f2"), bulk("v2")]), 100);
        assert_eq!(r.rows, vec![vec![json!("f1"), json!("v1")], vec![json!("f2"), json!("v2")]]);

        let r = reply_to_result("X", &Reply::Map(vec![(bulk("a"), Reply::Int(1))]), 100);
        assert_eq!(r.rows, vec![vec![json!("a"), json!(1)]]);

        let r = reply_to_result("GET", &Reply::Nil, 100);
        assert_eq!(r.rows, vec![vec![Value::Null]]);

        let r = reply_to_result("INFO", &bulk("# Server\r\nredis_version:7.0.0\r\nuptime:5\r\n"), 100);
        assert_eq!(r.rows[0], vec![json!("redis_version"), json!("7.0.0")]);

        let nested = Reply::Array(vec![
            Reply::Array(vec![bulk("1-0"), bulk("x")]),
            Reply::Array(vec![bulk("2-0"), bulk("y")]),
        ]);
        let r = reply_to_result("XRANGE", &nested, 100);
        assert_eq!(r.columns.len(), 2);
        assert_eq!(r.rows[1][0], json!("2-0"));

        let big = Reply::Array((0..10).map(Reply::Int).collect());
        let r = reply_to_result("X", &big, 3);
        assert!(r.truncated);
        assert_eq!(r.rows.len(), 3);
    }

    #[test]
    fn stream_and_zset_parsing() {
        let e = Reply::Array(vec![Reply::Array(vec![bulk("1-1"), Reply::Array(vec![bulk("a"), bulk("b")])])]);
        assert_eq!(stream_entries(&e), vec![json!({"id": "1-1", "fields": {"a": "b"}})]);
        let z = Reply::Array(vec![bulk("m1"), bulk("1.5"), bulk("m2"), bulk("2")]);
        assert_eq!(zset_pairs(&z), vec![("m1".into(), 1.5), ("m2".into(), 2.0)]);
    }

    #[test]
    fn client_side_filters() {
        let cols = ["field", "value"];
        let row = vec![json!("name"), json!("Alice")];
        let f = |op, v: &str| Filter { column: "value".into(), op, value: Some(json!(v)) };
        assert!(row_matches(&row, &cols, &f(FilterOp::Contains, "lic")));
        assert!(!row_matches(&row, &cols, &f(FilterOp::StartsWith, "x")));
        assert!(row_matches(&row, &cols, &f(FilterOp::Eq, "Alice")));
    }

    #[test]
    fn arg_quoting() {
        assert_eq!(quote_arg("abc:1"), "abc:1");
        assert_eq!(quote_arg("a b\"c"), "\"a b\\\"c\"");
        assert_eq!(quote_arg(""), "\"\"");
    }

    /// `KALEIDB_TEST_REDIS=redis://localhost:6379 cargo test -p kaleidb-core redis -- --ignored`
    #[tokio::test]
    #[ignore]
    async fn integration_roundtrip() {
        let url = std::env::var("KALEIDB_TEST_REDIS").unwrap_or_else(|_| "redis://localhost:6379".into());
        let mut cfg = ConnectionConfig {
            id: "t".into(),
            name: "t".into(),
            kind: DbKind::Redis,
            env: EnvTag::Local,
            color: None,
            host: None,
            port: None,
            user: None,
            database: Some("9".into()),
            file: None,
            ssl: false,
            ssh: None,
            read_only: false,
            ai_access: AiAccess::Off,
            options: Default::default(),
            folder: None,
            created_at: None,
            last_used_at: None,
        };
        cfg.options.insert("url".into(), url);
        let d = RedisDriver::connect(&cfg, None).await.unwrap();
        assert!(d.ping().await.unwrap().ok);
        let o = ExecOptions { query_id: "q".into(), limit: 100, confirmed_destructive: true, context: Some("9".into()) };
        d.execute("FLUSHDB\nSET kb:a:1 hello\nHSET kb:h f1 v1 f2 v2\nRPUSH kb:l x y z\nZADD kb:z 1 a 2 b\nSADD kb:s p q", &o).await.unwrap();
        let root = d.list_children(&["9".into()]).await.unwrap();
        assert!(root.iter().any(|n| n.name == "kb:"));
        let h = d.inspect_key(&["9".into(), "kb:h".into()]).await.unwrap();
        assert_eq!(h.key_type, "hash");
        assert_eq!(h.length, Some(2));
        let rows = d.fetch_rows(&["9".into(), "kb:z".into()], &BrowseRequest { offset: 0, limit: 10, sort: vec![], filters: vec![] }).await.unwrap();
        assert_eq!(rows.total_rows, Some(2));
        d.delete_key(&["9".into(), "kb:h".into()]).await.unwrap();
        d.execute("FLUSHDB", &o).await.unwrap();
    }
}
