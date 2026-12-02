//! Shared SQL helpers: identifier quoting, WHERE / ORDER BY / paging from `BrowseRequest`,
//! DML from `RowChange`, readable dry-run previews, statement splitting and JSON value helpers.
//!
//! Statements are built once with bind placeholders (execution) and once with inlined, escaped
//! literals (previews). Both share the same builder code so they can't drift apart.
use crate::error::{Error, Result};
use crate::model::*;
use base64::Engine as _;
use serde_json::{Map, Number, Value};
use std::collections::HashMap;

/// Largest integer a JS number represents exactly.
const MAX_SAFE_INT: i64 = 9_007_199_254_740_992;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dialect {
    Postgres,
    Mysql,
    Sqlite,
    Mssql,
    Duckdb,
}

impl Dialect {
    pub fn quote_ident(self, name: &str) -> String {
        match self {
            Dialect::Mysql => format!("`{}`", name.replace('`', "``")),
            Dialect::Mssql => format!("[{}]", name.replace(']', "]]")),
            _ => format!("\"{}\"", name.replace('"', "\"\"")),
        }
    }

    /// `"schema"."table"` style dotted path.
    pub fn quote_path(self, path: &[String]) -> String {
        path.iter().map(|p| self.quote_ident(p)).collect::<Vec<_>>().join(".")
    }

    pub fn string_literal(self, s: &str) -> String {
        let escaped = if self == Dialect::Mysql { s.replace('\\', "\\\\").replace('\'', "''") } else { s.replace('\'', "''") };
        format!("'{escaped}'")
    }

    fn placeholder(self, n: usize) -> String {
        match self {
            Dialect::Postgres => format!("${n}"),
            Dialect::Mssql => format!("@p{n}"),
            _ => "?".to_string(),
        }
    }
}

/// One bound value. Drivers translate these into their native bind calls.
#[derive(Debug, Clone, PartialEq)]
pub enum Param {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Text(String),
    Bytes(Vec<u8>),
}

impl Param {
    pub fn from_value(v: &Value, dialect: Dialect) -> Param {
        match v {
            Value::Null => Param::Null,
            Value::Bool(b) => Param::Bool(*b),
            Value::Number(n) => match n.as_i64() {
                Some(i) => Param::Int(i),
                None if n.is_u64() => Param::Text(n.to_string()),
                None => n.as_f64().map(Param::Float).unwrap_or_else(|| Param::Text(n.to_string())),
            },
            Value::String(s) => Param::Text(s.clone()),
            Value::Array(items) if dialect == Dialect::Postgres => Param::Text(pg_array_literal(items)),
            Value::Object(map) => match binary_from_object(map) {
                Some(bytes) => Param::Bytes(bytes),
                None => Param::Text(v.to_string()),
            },
            Value::Array(_) => Param::Text(v.to_string()),
        }
    }

    /// Text form used when a value is bound as text and cast server side (Postgres).
    fn as_text(&self) -> Option<String> {
        match self {
            Param::Null | Param::Bytes(_) => None,
            Param::Bool(b) => Some(b.to_string()),
            Param::Int(i) => Some(i.to_string()),
            Param::Float(f) => Some(f.to_string()),
            Param::Text(s) => Some(s.clone()),
        }
    }

    /// Escaped SQL literal for previews.
    pub fn literal(&self, dialect: Dialect) -> String {
        match self {
            Param::Null => "NULL".into(),
            Param::Bool(b) => match dialect {
                Dialect::Sqlite | Dialect::Mssql => (*b as u8).to_string(),
                _ => b.to_string().to_uppercase(),
            },
            Param::Int(i) => i.to_string(),
            Param::Float(f) if f.is_finite() => Number::from_f64(*f).map(|n| n.to_string()).unwrap_or_else(|| f.to_string()),
            Param::Float(f) => dialect.string_literal(&f.to_string()),
            Param::Text(s) => dialect.string_literal(s),
            Param::Bytes(b) => {
                let hex = hex_encode(b);
                match dialect {
                    Dialect::Postgres => format!("'\\x{hex}'::bytea"),
                    Dialect::Mssql => format!("0x{hex}"),
                    _ => format!("X'{hex}'"),
                }
            }
        }
    }
}

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn binary_from_object(map: &Map<String, Value>) -> Option<Vec<u8>> {
    if map.len() != 1 {
        return None;
    }
    let encoded = map.get("$binary")?.as_str()?;
    base64::engine::general_purpose::STANDARD.decode(encoded).ok()
}

/// `{1,2,"a b",NULL}` style Postgres array literal for a JSON array.
pub fn pg_array_literal(items: &[Value]) -> String {
    let parts: Vec<String> = items
        .iter()
        .map(|item| match item {
            Value::Null => "NULL".to_string(),
            Value::Array(inner) => pg_array_literal(inner),
            Value::String(s) => quote_array_element(s),
            Value::Bool(_) | Value::Number(_) => item.to_string(),
            Value::Object(_) => quote_array_element(&item.to_string()),
        })
        .collect();
    format!("{{{}}}", parts.join(","))
}

fn quote_array_element(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// A SQL string plus its bound values (empty when built inline).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Stmt {
    pub sql: String,
    pub params: Vec<Param>,
}

/// A statement ready to run, plus its human readable form.
#[derive(Debug, Clone)]
pub struct PlannedStatement {
    pub stmt: Stmt,
    pub preview: String,
}

/// How a statement is rendered.
#[derive(Clone, Copy)]
pub struct Ctx<'a> {
    pub dialect: Dialect,
    /// Inline escaped literals instead of placeholders.
    pub inline: bool,
    /// Column name -> server type, used to cast text-bound values (Postgres).
    pub types: Option<&'a HashMap<String, String>>,
    /// Qualifies column references (`"t"."col"`).
    pub alias: Option<&'a str>,
}

impl<'a> Ctx<'a> {
    pub fn new(dialect: Dialect) -> Self {
        Ctx { dialect, inline: false, types: None, alias: None }
    }
    pub fn with_types(mut self, types: &'a HashMap<String, String>) -> Self {
        self.types = Some(types);
        self
    }
    pub fn with_alias(mut self, alias: &'a str) -> Self {
        self.alias = Some(alias);
        self
    }
    pub fn inlined(mut self) -> Self {
        self.inline = true;
        self
    }
}

struct Binder<'a> {
    ctx: Ctx<'a>,
    params: Vec<Param>,
}

impl<'a> Binder<'a> {
    fn new(ctx: Ctx<'a>) -> Self {
        Binder { ctx, params: Vec::new() }
    }

    fn col(&self, name: &str) -> String {
        let quoted = self.ctx.dialect.quote_ident(name);
        match self.ctx.alias {
            Some(alias) => format!("{}.{quoted}", self.ctx.dialect.quote_ident(alias)),
            None => quoted,
        }
    }

    /// Placeholder (or literal) for a value compared with / stored into `column`.
    fn value(&mut self, column: &str, v: &Value) -> String {
        let param = Param::from_value(v, self.ctx.dialect);
        self.push(param, Some(column))
    }

    fn text(&mut self, s: String) -> String {
        self.push(Param::Text(s), None)
    }

    fn push(&mut self, param: Param, column: Option<&str>) -> String {
        let d = self.ctx.dialect;
        if self.ctx.inline {
            return param.literal(d);
        }
        if d != Dialect::Postgres {
            self.params.push(param);
            return d.placeholder(self.params.len());
        }
        // Postgres: bind as text and cast to the column type so any JSON value fits any column.
        let cast = column.and_then(|c| self.ctx.types.and_then(|t| t.get(c))).filter(|t| t.as_str() != "text");
        let bytes = matches!(param, Param::Bytes(_));
        self.params.push(if bytes { param } else { param.as_text().map(Param::Text).unwrap_or(Param::Null) });
        let ph = d.placeholder(self.params.len());
        match cast {
            Some(ty) if !bytes => format!("CAST({ph}::text AS {ty})"),
            _ => ph,
        }
    }

    fn finish(self, sql: String) -> Stmt {
        Stmt { sql, params: self.params }
    }
}

fn escape_like(s: &str) -> String {
    s.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_")
}

fn value_text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

fn like_clause(b: &mut Binder, column: &str, pattern: String) -> String {
    let d = b.ctx.dialect;
    let ph = b.text(pattern);
    let col = b.col(column);
    match d {
        Dialect::Postgres => format!("CAST({col} AS text) ILIKE {ph}"),
        Dialect::Duckdb => format!("CAST({col} AS VARCHAR) ILIKE {ph}"),
        Dialect::Mysql => format!("{col} LIKE {ph}"),
        Dialect::Sqlite | Dialect::Mssql => format!("{col} LIKE {ph} ESCAPE '\\'"),
    }
}

fn in_items(v: &Value) -> Vec<Value> {
    match v {
        Value::Array(items) => items.clone(),
        Value::String(s) => s.split(',').map(|p| Value::String(p.trim().to_string())).filter(|p| p.as_str() != Some("")).collect(),
        Value::Null => vec![],
        other => vec![other.clone()],
    }
}

fn compare_sql(op: &str, b: &mut Binder, f: &Filter) -> Result<String> {
    let v = match &f.value {
        Some(v) if !v.is_null() => v,
        _ => return Err(Error::Query(format!("The filter on \"{}\" needs a value", f.column))),
    };
    let ph = b.value(&f.column, v);
    Ok(format!("{} {op} {ph}", b.col(&f.column)))
}

fn filter_sql(b: &mut Binder, f: &Filter) -> Result<Option<String>> {
    let null = Value::Null;
    let value = f.value.as_ref().unwrap_or(&null);
    let col = b.col(&f.column);
    Ok(Some(match f.op {
        FilterOp::Raw => {
            let frag = if f.value.is_some() && !value.is_null() { value_text(value) } else { f.column.clone() };
            let frag = frag.trim().trim_end_matches(';').trim();
            if frag.is_empty() {
                return Ok(None);
            }
            format!("({frag})")
        }
        FilterOp::IsNull => format!("{col} IS NULL"),
        FilterOp::NotNull => format!("{col} IS NOT NULL"),
        FilterOp::Eq if value.is_null() => format!("{col} IS NULL"),
        FilterOp::Neq if value.is_null() => format!("{col} IS NOT NULL"),
        FilterOp::Eq => compare_sql("=", b, f)?,
        FilterOp::Neq => compare_sql("<>", b, f)?,
        FilterOp::Gt => compare_sql(">", b, f)?,
        FilterOp::Gte => compare_sql(">=", b, f)?,
        FilterOp::Lt => compare_sql("<", b, f)?,
        FilterOp::Lte => compare_sql("<=", b, f)?,
        FilterOp::Contains => like_clause(b, &f.column, format!("%{}%", escape_like(&value_text(value)))),
        FilterOp::StartsWith => like_clause(b, &f.column, format!("{}%", escape_like(&value_text(value)))),
        FilterOp::EndsWith => like_clause(b, &f.column, format!("%{}", escape_like(&value_text(value)))),
        FilterOp::In => {
            let items = in_items(value);
            if items.is_empty() {
                "1 = 0".to_string()
            } else {
                let list: Vec<String> = items.iter().map(|i| b.value(&f.column, i)).collect();
                format!("{col} IN ({})", list.join(", "))
            }
        }
    }))
}

fn where_sql(b: &mut Binder, filters: &[Filter]) -> Result<String> {
    let mut parts = Vec::new();
    for f in filters {
        if let Some(sql) = filter_sql(b, f)? {
            parts.push(sql);
        }
    }
    Ok(if parts.is_empty() { String::new() } else { format!("\nWHERE {}", parts.join("\n  AND ")) })
}

fn from_sql(b: &Binder, table: &str) -> String {
    match b.ctx.alias {
        Some(a) => format!("FROM {table} AS {}", b.ctx.dialect.quote_ident(a)),
        None => format!("FROM {table}"),
    }
}

fn order_sql(b: &Binder, sort: &[Sort]) -> String {
    if sort.is_empty() {
        return String::new();
    }
    let parts: Vec<String> = sort
        .iter()
        .map(|s| format!("{} {}", b.col(&s.column), if s.dir == SortDir::Desc { "DESC" } else { "ASC" }))
        .collect();
    format!("\nORDER BY {}", parts.join(", "))
}

fn page_sql(d: Dialect, sort_empty: bool, offset: u64, limit: u64) -> String {
    if d == Dialect::Mssql {
        let order = if sort_empty { "\nORDER BY (SELECT NULL)" } else { "" };
        return format!("{order}\nOFFSET {offset} ROWS FETCH NEXT {limit} ROWS ONLY");
    }
    if offset == 0 {
        format!("\nLIMIT {limit}")
    } else {
        format!("\nLIMIT {limit} OFFSET {offset}")
    }
}

/// `SELECT <projection> FROM <table> [WHERE ..] [ORDER BY ..] LIMIT .. OFFSET ..`.
/// `table` is already quoted; `projection` is a ready-made select list such as `*`.
pub fn select_stmt(ctx: Ctx, table: &str, projection: &str, req: &BrowseRequest) -> Result<Stmt> {
    let mut b = Binder::new(ctx);
    let where_part = where_sql(&mut b, &req.filters)?;
    let order = order_sql(&b, &req.sort);
    let page = page_sql(ctx.dialect, req.sort.is_empty(), req.offset, req.limit);
    let sql = format!("SELECT {projection}\n{}{where_part}{order}{page}", from_sql(&b, table));
    Ok(b.finish(sql))
}

/// `SELECT COUNT(*) FROM <table> [WHERE ..]` with the same filters as `select_stmt`.
pub fn count_stmt(ctx: Ctx, table: &str, filters: &[Filter]) -> Result<Stmt> {
    let mut b = Binder::new(ctx);
    let where_part = where_sql(&mut b, filters)?;
    let sql = format!("SELECT COUNT(*)\n{}{where_part}", from_sql(&b, table));
    Ok(b.finish(sql))
}

fn key_condition(b: &mut Binder, key: &Record) -> Result<String> {
    if key.is_empty() {
        return Err(Error::Query(
            "This row can't be updated or deleted because the table has no primary key".into(),
        ));
    }
    let parts: Vec<String> = key
        .iter()
        .map(|(col, v)| {
            if v.is_null() {
                format!("{} IS NULL", b.col(col))
            } else {
                let ph = b.value(col, v);
                format!("{} = {ph}", b.col(col))
            }
        })
        .collect();
    Ok(parts.join("\n  AND "))
}

/// UPDATE / INSERT / DELETE for one grid edit. Update and delete need a non-empty key.
pub fn dml_stmt(ctx: Ctx, table: &str, change: &RowChange) -> Result<Stmt> {
    let mut b = Binder::new(ctx);
    let sql = match change {
        RowChange::Update { key, set } => {
            if set.is_empty() {
                return Err(Error::Query("There are no changed values to save".into()));
            }
            let assignments: Vec<String> = set
                .iter()
                .map(|(col, v)| {
                    let ph = b.value(col, v);
                    format!("{} = {ph}", b.col(col))
                })
                .collect();
            let cond = key_condition(&mut b, key)?;
            format!("UPDATE {table}\nSET {}\nWHERE {cond}", assignments.join(", "))
        }
        RowChange::Insert { values } => insert_sql(&mut b, table, values),
        RowChange::Delete { key } => {
            let cond = key_condition(&mut b, key)?;
            format!("DELETE FROM {table}\nWHERE {cond}")
        }
    };
    Ok(b.finish(sql))
}

fn insert_sql(b: &mut Binder, table: &str, values: &Record) -> String {
    if values.is_empty() {
        return match b.ctx.dialect {
            Dialect::Mysql => format!("INSERT INTO {table} () VALUES ()"),
            _ => format!("INSERT INTO {table} DEFAULT VALUES"),
        };
    }
    let cols: Vec<String> = values.keys().map(|c| b.col(c)).collect();
    let vals: Vec<String> = values.iter().map(|(c, v)| b.value(c, v)).collect();
    format!("INSERT INTO {table} ({})\nVALUES ({})", cols.join(", "), vals.join(", "))
}

/// Builds every change twice: with bind parameters to execute and with inlined literals to show.
pub fn plan_changes(
    dialect: Dialect,
    table: &str,
    changes: &[RowChange],
    types: Option<&HashMap<String, String>>,
) -> Result<Vec<PlannedStatement>> {
    let mut base = Ctx::new(dialect);
    if let Some(t) = types {
        base = base.with_types(t);
    }
    changes
        .iter()
        .map(|c| {
            let stmt = dml_stmt(base, table, c)?;
            let preview = dml_stmt(base.inlined(), table, c)?.sql;
            Ok(PlannedStatement { stmt, preview: format!("{preview};") })
        })
        .collect()
}

// ---------------------------------------------------------------------------------------------
// Statement splitting
// ---------------------------------------------------------------------------------------------

fn is_ident_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

struct Scanner {
    chars: Vec<char>,
    pos: usize,
    dialect: Dialect,
}

impl Scanner {
    fn peek(&self, offset: usize) -> Option<char> {
        self.chars.get(self.pos + offset).copied()
    }

    fn starts_with(&self, s: &str) -> bool {
        s.chars().enumerate().all(|(i, c)| self.peek(i) == Some(c))
    }

    /// Moves past a quoted run starting at `pos` (the opening quote). `backslash` enables `\x` escapes.
    fn skip_quoted(&mut self, quote: char, backslash: bool) {
        self.pos += 1;
        while let Some(c) = self.peek(0) {
            self.pos += 1;
            if backslash && c == '\\' {
                self.pos += 1;
            } else if c == quote {
                if self.peek(0) == Some(quote) {
                    self.pos += 1;
                } else {
                    return;
                }
            }
        }
    }

    fn skip_line_comment(&mut self) {
        while let Some(c) = self.peek(0) {
            if c == '\n' {
                return;
            }
            self.pos += 1;
        }
    }

    fn skip_block_comment(&mut self) {
        let nested = self.dialect == Dialect::Postgres;
        let mut depth = 0usize;
        while self.pos < self.chars.len() {
            if self.starts_with("/*") && (nested || depth == 0) {
                depth += 1;
                self.pos += 2;
            } else if self.starts_with("*/") {
                self.pos += 2;
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return;
                }
            } else {
                self.pos += 1;
            }
        }
    }

    /// Reads a `$tag$` opener at `pos`, returning the full delimiter.
    fn dollar_tag(&self) -> Option<String> {
        if self.dialect != Dialect::Postgres || self.peek(0) != Some('$') {
            return None;
        }
        if self.pos > 0 && is_ident_char(self.chars[self.pos - 1]) {
            return None;
        }
        let mut i = 1;
        while let Some(c) = self.peek(i) {
            if c == '$' {
                return Some(self.chars[self.pos..=self.pos + i].iter().collect());
            }
            let first = i == 1;
            if !(c == '_' || c.is_alphabetic() || (!first && c.is_ascii_digit())) {
                return None;
            }
            i += 1;
        }
        None
    }

    fn skip_dollar_quoted(&mut self, tag: &str) {
        self.pos += tag.chars().count();
        while self.pos < self.chars.len() {
            if self.starts_with(tag) {
                self.pos += tag.chars().count();
                return;
            }
            self.pos += 1;
        }
    }

    fn prev_is_escape_prefix(&self) -> bool {
        // E'...' strings in Postgres treat backslash as an escape.
        self.pos > 0
            && matches!(self.chars[self.pos - 1], 'e' | 'E')
            && (self.pos < 2 || !is_ident_char(self.chars[self.pos - 2]))
    }
}

/// Splits a script into statements on `;`, ignoring semicolons inside strings, quoted identifiers,
/// comments and Postgres dollar quotes. Comment-only fragments are dropped.
pub fn split_statements(dialect: Dialect, sql: &str) -> Vec<String> {
    let mut sc = Scanner { chars: sql.chars().collect(), pos: 0, dialect };
    let mut out = Vec::new();
    let mut start = 0usize;
    let mut has_content = false;
    let mut words = WordTracker::default();
    while let Some(c) = sc.peek(0) {
        let before = sc.pos;
        match c {
            ';' if words.can_end(dialect) => {
                push_statement(&sc.chars[start..sc.pos], has_content, &mut out);
                sc.pos += 1;
                start = sc.pos;
                has_content = false;
                words = WordTracker::default();
                continue;
            }
            '-' if sc.peek(1) == Some('-') => sc.skip_line_comment(),
            '#' if dialect == Dialect::Mysql => sc.skip_line_comment(),
            '/' if sc.peek(1) == Some('*') => sc.skip_block_comment(),
            '\'' => {
                let backslash = dialect == Dialect::Mysql || (dialect == Dialect::Postgres && sc.prev_is_escape_prefix());
                sc.skip_quoted('\'', backslash);
                has_content = true;
            }
            '"' => {
                sc.skip_quoted('"', dialect == Dialect::Mysql);
                has_content = true;
            }
            '`' if dialect == Dialect::Mysql => {
                sc.skip_quoted('`', false);
                has_content = true;
            }
            '[' if dialect == Dialect::Mssql => {
                sc.skip_quoted(']', false);
                has_content = true;
            }
            '$' if sc.dollar_tag().is_some() => {
                let tag = sc.dollar_tag().unwrap_or_default();
                sc.skip_dollar_quoted(&tag);
                has_content = true;
            }
            c if is_ident_char(c) => {
                let mut word = String::new();
                while let Some(ch) = sc.peek(0).filter(|ch| is_ident_char(*ch)) {
                    word.push(ch);
                    sc.pos += 1;
                }
                words.feed(&word);
                has_content = true;
                continue;
            }
            c if !c.is_whitespace() => {
                has_content = true;
                sc.pos += 1;
                continue;
            }
            _ => {
                sc.pos += 1;
                continue;
            }
        }
        if sc.pos == before {
            sc.pos += 1;
        }
    }
    push_statement(&sc.chars[start.min(sc.chars.len())..], has_content, &mut out);
    out
}

fn push_statement(chars: &[char], has_content: bool, out: &mut Vec<String>) {
    if !has_content {
        return;
    }
    let text: String = chars.iter().collect();
    let text = text.trim();
    if !text.is_empty() {
        out.push(text.to_string());
    }
}

/// Tracks `CREATE TRIGGER ... BEGIN ... END` so SQLite/MySQL trigger bodies stay in one statement.
#[derive(Default)]
struct WordTracker {
    words: Vec<String>,
    last: String,
    depth: i32,
}

impl WordTracker {
    fn feed(&mut self, word: &str) {
        let w = word.to_ascii_uppercase();
        if self.words.len() < 4 {
            self.words.push(w.clone());
        }
        if self.is_trigger() {
            match w.as_str() {
                "BEGIN" | "CASE" => self.depth += 1,
                "END" => self.depth -= 1,
                _ => {}
            }
        }
        self.last = w;
    }

    fn is_trigger(&self) -> bool {
        self.words.first().map(String::as_str) == Some("CREATE") && self.words.iter().any(|w| w == "TRIGGER")
    }

    fn can_end(&self, dialect: Dialect) -> bool {
        !(matches!(dialect, Dialect::Sqlite | Dialect::Mysql) && self.is_trigger() && self.depth > 0)
    }
}

/// True for INSERT / UPDATE / DELETE / REPLACE / MERGE statements.
pub fn is_dml_hint(sql: &str) -> bool {
    matches!(first_keyword(sql).as_str(), "INSERT" | "UPDATE" | "DELETE" | "REPLACE" | "MERGE" | "WITH")
}

fn first_keyword(sql: &str) -> String {
    let mut rest = sql.trim_start();
    loop {
        if let Some(r) = rest.strip_prefix("--") {
            rest = r.split_once('\n').map(|x| x.1).unwrap_or("").trim_start();
        } else if let Some(r) = rest.strip_prefix("/*") {
            rest = r.split_once("*/").map(|x| x.1).unwrap_or("").trim_start();
        } else {
            break;
        }
    }
    rest.trim_start_matches('(').chars().take_while(|c| c.is_alphabetic()).collect::<String>().to_ascii_uppercase()
}

/// True when the statement is the kind that normally produces a result set.
pub fn returns_rows_hint(sql: &str) -> bool {
    matches!(first_keyword(sql).as_str(), "SELECT" | "WITH" | "SHOW" | "EXPLAIN" | "VALUES" | "TABLE" | "PRAGMA" | "DESCRIBE" | "DESC")
}

// ---------------------------------------------------------------------------------------------
// Value helpers
// ---------------------------------------------------------------------------------------------

/// Integers within JS-safe range stay numbers, larger ones become strings.
pub fn json_int(n: i64) -> Value {
    if (-MAX_SAFE_INT..=MAX_SAFE_INT).contains(&n) {
        Value::from(n)
    } else {
        Value::String(n.to_string())
    }
}

pub fn json_uint(n: u64) -> Value {
    match i64::try_from(n) {
        Ok(i) => json_int(i),
        Err(_) => Value::String(n.to_string()),
    }
}

/// Non-finite floats can't be JSON numbers, so they become strings.
pub fn json_float(f: f64) -> Value {
    match Number::from_f64(f) {
        Some(n) => Value::Number(n),
        None if f.is_nan() => Value::String("NaN".into()),
        None => Value::String(if f > 0.0 { "Infinity" } else { "-Infinity" }.into()),
    }
}

pub fn json_binary(bytes: &[u8]) -> Value {
    let mut m = Map::new();
    m.insert("$binary".into(), Value::String(base64::engine::general_purpose::STANDARD.encode(bytes)));
    Value::Object(m)
}

/// Marker for values we can't render.
pub fn json_unknown(type_name: &str) -> Value {
    Value::String(format!("<{}>", type_name.to_lowercase()))
}

/// "12.4k", "3.1M", "2.0B" for row counts. Values under 1000 print as is.
pub fn format_count(n: i64) -> String {
    let n = n.max(0) as f64;
    let (value, suffix) = if n >= 1e9 {
        (n / 1e9, "B")
    } else if n >= 1e6 {
        (n / 1e6, "M")
    } else if n >= 1e3 {
        (n / 1e3, "k")
    } else {
        return format!("{}", n as i64);
    };
    let text = format!("{value:.1}");
    format!("{}{suffix}", text.strip_suffix(".0").unwrap_or(&text))
}

/// Collects streamed rows into a `QueryResult`, stopping once `limit` rows are held.
pub struct Accumulator {
    limit: usize,
    started: std::time::Instant,
    pub columns: Vec<ResultColumn>,
    rows: Vec<Row>,
    pub truncated: bool,
}

impl Accumulator {
    /// `limit == 0` means no cap.
    pub fn new(limit: u64) -> Self {
        let limit = if limit == 0 { usize::MAX } else { usize::try_from(limit).unwrap_or(usize::MAX) };
        Accumulator { limit, started: std::time::Instant::now(), columns: Vec::new(), rows: Vec::new(), truncated: false }
    }

    /// Adds a row. Returns false (and marks the result truncated) when the cap is already reached,
    /// which is the signal to stop reading.
    pub fn push(&mut self, row: Row) -> bool {
        if self.rows.len() >= self.limit {
            self.truncated = true;
            return false;
        }
        self.rows.push(row);
        true
    }

    pub fn finish(self, statement: &str, rows_affected: Option<u64>) -> QueryResult {
        let is_set = !self.columns.is_empty();
        QueryResult {
            columns: self.columns,
            rows: self.rows,
            rows_affected: if is_set { None } else { rows_affected },
            duration_ms: self.started.elapsed().as_millis() as u64,
            truncated: self.truncated,
            statement: Some(statement.to_string()),
            notices: Vec::new(),
        }
    }
}

/// Binds every `Param` onto a sqlx query and evaluates to the new query.
macro_rules! bind_all {
    ($query:expr, $params:expr) => {{
        let mut q = $query;
        for p in $params.iter() {
            q = match p {
                $crate::drivers::sql_common::Param::Null => q.bind(None::<String>),
                $crate::drivers::sql_common::Param::Bool(b) => q.bind(*b),
                $crate::drivers::sql_common::Param::Int(i) => q.bind(*i),
                $crate::drivers::sql_common::Param::Float(f) => q.bind(*f),
                $crate::drivers::sql_common::Param::Text(t) => q.bind(t.clone()),
                $crate::drivers::sql_common::Param::Bytes(b) => q.bind(b.clone()),
            };
        }
        q
    }};
}
pub(crate) use bind_all;

/// "not found" error for a path with the wrong shape for this driver.
/// A pooled connection that is thrown away (and the running statement killed on the server) if the
/// future using it is dropped before `finish`. The manager cancels queries by aborting their task, which
/// would otherwise hand a connection with a statement still running back to the pool.
pub struct ConnGuard<DB: sqlx::Database> {
    conn: Option<sqlx::pool::PoolConnection<DB>>,
    kill: Option<Box<dyn FnOnce() + Send>>,
}

impl<DB: sqlx::Database> ConnGuard<DB> {
    /// `kill` runs when the guard is dropped without `finish`; it should ask the server to stop the statement.
    pub fn new(conn: sqlx::pool::PoolConnection<DB>, kill: Box<dyn FnOnce() + Send>) -> Self {
        ConnGuard { conn: Some(conn), kill: Some(kill) }
    }

    /// Normal completion. `discard` closes the connection instead of returning it to the pool
    /// (use after anything that changes session state).
    pub fn finish(mut self, discard: bool) {
        self.kill = None;
        if discard {
            if let Some(c) = self.conn.as_mut() {
                c.close_on_drop();
            }
        }
    }
}

impl<DB: sqlx::Database> std::ops::Deref for ConnGuard<DB> {
    type Target = DB::Connection;
    fn deref(&self) -> &Self::Target {
        self.conn.as_ref().expect("connection present")
    }
}

impl<DB: sqlx::Database> std::ops::DerefMut for ConnGuard<DB> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.conn.as_mut().expect("connection present")
    }
}

impl<DB: sqlx::Database> Drop for ConnGuard<DB> {
    fn drop(&mut self) {
        if let Some(kill) = self.kill.take() {
            if let Some(c) = self.conn.as_mut() {
                c.close_on_drop();
            }
            kill();
        }
    }
}

/// Runs a future in the background when a Tokio runtime is available.
pub fn spawn_detached(fut: impl std::future::Future<Output = ()> + Send + 'static) {
    if let Ok(h) = tokio::runtime::Handle::try_current() {
        h.spawn(fut);
    }
}

/// True when the statement starts with one of `words` (case-insensitive, whole word).
pub fn starts_with_word(stmt: &str, words: &[&str]) -> bool {
    let first = stmt.trim_start().split(|c: char| !c.is_ascii_alphanumeric() && c != '_').next().unwrap_or("");
    words.iter().any(|w| first.eq_ignore_ascii_case(w))
}

pub fn path_error(expected: &str, path: &[String]) -> Error {
    Error::NotFound(format!("Can't open {:?}: expected {expected}", path))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn rec(pairs: &[(&str, Value)]) -> Record {
        pairs.iter().map(|(k, v)| (k.to_string(), v.clone())).collect()
    }

    fn req(filters: Vec<Filter>, sort: Vec<Sort>) -> BrowseRequest {
        BrowseRequest { offset: 0, limit: 100, sort, filters }
    }

    fn filt(column: &str, op: FilterOp, value: Option<Value>) -> Filter {
        Filter { column: column.into(), op, value }
    }

    #[test]
    fn quotes_identifiers_per_dialect() {
        assert_eq!(Dialect::Postgres.quote_ident("a\"b"), "\"a\"\"b\"");
        assert_eq!(Dialect::Mysql.quote_ident("a`b"), "`a``b`");
        assert_eq!(Dialect::Mssql.quote_ident("a]b"), "[a]]b]");
        assert_eq!(Dialect::Sqlite.quote_path(&["s".into(), "t".into()]), "\"s\".\"t\"");
    }

    #[test]
    fn string_literals_are_escaped() {
        assert_eq!(Dialect::Postgres.string_literal("it's"), "'it''s'");
        assert_eq!(Dialect::Mysql.string_literal("a\\'b"), "'a\\\\''b'");
    }

    #[test]
    fn select_with_filters_sort_and_paging() {
        let r = BrowseRequest {
            offset: 50,
            limit: 25,
            sort: vec![Sort { column: "name".into(), dir: SortDir::Desc }],
            filters: vec![filt("age", FilterOp::Gte, Some(json!(18))), filt("name", FilterOp::Contains, Some(json!("a_b%")))],
        };
        let s = select_stmt(Ctx::new(Dialect::Sqlite), "\"t\"", "*", &r).unwrap();
        assert_eq!(
            s.sql,
            "SELECT *\nFROM \"t\"\nWHERE \"age\" >= ?\n  AND \"name\" LIKE ? ESCAPE '\\'\nORDER BY \"name\" DESC\nLIMIT 25 OFFSET 50"
        );
        assert_eq!(s.params, vec![Param::Int(18), Param::Text("%a\\_b\\%%".into())]);
    }

    #[test]
    fn postgres_casts_bound_values_and_qualifies_columns() {
        let mut types = HashMap::new();
        types.insert("id".to_string(), "integer".to_string());
        let ctx = Ctx::new(Dialect::Postgres).with_types(&types).with_alias("t");
        let r = req(vec![filt("id", FilterOp::In, Some(json!([1, 2])))], vec![Sort { column: "id".into(), dir: SortDir::Asc }]);
        let s = select_stmt(ctx, "\"public\".\"u\"", "*", &r).unwrap();
        assert!(s.sql.contains("\"t\".\"id\" IN (CAST($1::text AS integer), CAST($2::text AS integer))"), "{}", s.sql);
        assert!(s.sql.contains("FROM \"public\".\"u\" AS \"t\""));
        assert!(s.sql.contains("ORDER BY \"t\".\"id\" ASC"));
        assert_eq!(s.params, vec![Param::Text("1".into()), Param::Text("2".into())]);
    }

    #[test]
    fn all_filter_ops_render() {
        let cases = [
            (FilterOp::Eq, Some(json!("x")), "\"c\" = ?"),
            (FilterOp::Eq, Some(Value::Null), "\"c\" IS NULL"),
            (FilterOp::Neq, Some(json!(1)), "\"c\" <> ?"),
            (FilterOp::Neq, None, "\"c\" IS NOT NULL"),
            (FilterOp::Gt, Some(json!(1)), "\"c\" > ?"),
            (FilterOp::Lt, Some(json!(1)), "\"c\" < ?"),
            (FilterOp::Lte, Some(json!(1)), "\"c\" <= ?"),
            (FilterOp::IsNull, None, "\"c\" IS NULL"),
            (FilterOp::NotNull, None, "\"c\" IS NOT NULL"),
            (FilterOp::StartsWith, Some(json!("a")), "\"c\" LIKE ? ESCAPE"),
            (FilterOp::EndsWith, Some(json!("a")), "\"c\" LIKE ? ESCAPE"),
            (FilterOp::In, Some(json!("a, b")), "\"c\" IN (?, ?)"),
            (FilterOp::In, Some(json!([])), "1 = 0"),
            (FilterOp::Raw, Some(json!("a > 1 OR b < 2;")), "(a > 1 OR b < 2)"),
        ];
        for (op, value, expect) in cases {
            let s = count_stmt(Ctx::new(Dialect::Sqlite), "\"t\"", &[filt("c", op, value)]).unwrap();
            assert!(s.sql.contains(expect), "{op:?}: {} should contain {expect}", s.sql);
        }
    }

    #[test]
    fn comparison_without_value_is_an_error() {
        assert!(count_stmt(Ctx::new(Dialect::Sqlite), "t", &[filt("c", FilterOp::Gt, None)]).is_err());
    }

    #[test]
    fn empty_raw_filter_is_ignored() {
        let s = count_stmt(Ctx::new(Dialect::Mysql), "`t`", &[filt("", FilterOp::Raw, Some(json!("  ")))]).unwrap();
        assert_eq!(s.sql, "SELECT COUNT(*)\nFROM `t`");
    }

    #[test]
    fn mssql_paging() {
        let s = select_stmt(Ctx::new(Dialect::Mssql), "[t]", "*", &req(vec![], vec![])).unwrap();
        assert!(s.sql.ends_with("ORDER BY (SELECT NULL)\nOFFSET 0 ROWS FETCH NEXT 100 ROWS ONLY"), "{}", s.sql);
    }

    #[test]
    fn update_insert_delete() {
        let ctx = Ctx::new(Dialect::Mysql);
        let up = RowChange::Update { key: rec(&[("id", json!(7))]), set: rec(&[("name", json!("O'Neil")), ("age", json!(3))]) };
        let s = dml_stmt(ctx, "`t`", &up).unwrap();
        assert_eq!(s.sql, "UPDATE `t`\nSET `age` = ?, `name` = ?\nWHERE `id` = ?");
        assert_eq!(s.params, vec![Param::Int(3), Param::Text("O'Neil".into()), Param::Int(7)]);

        let ins = RowChange::Insert { values: rec(&[("a", json!(1)), ("b", Value::Null)]) };
        assert_eq!(dml_stmt(ctx, "`t`", &ins).unwrap().sql, "INSERT INTO `t` (`a`, `b`)\nVALUES (?, ?)");
        let empty = RowChange::Insert { values: Record::new() };
        assert_eq!(dml_stmt(ctx, "`t`", &empty).unwrap().sql, "INSERT INTO `t` () VALUES ()");

        let del = RowChange::Delete { key: rec(&[("a", json!(1)), ("b", Value::Null)]) };
        assert_eq!(dml_stmt(ctx, "`t`", &del).unwrap().sql, "DELETE FROM `t`\nWHERE `a` = ?\n  AND `b` IS NULL");
    }

    #[test]
    fn update_and_delete_refuse_empty_key() {
        let ctx = Ctx::new(Dialect::Sqlite);
        let up = RowChange::Update { key: Record::new(), set: rec(&[("a", json!(1))]) };
        assert!(dml_stmt(ctx, "t", &up).is_err());
        assert!(dml_stmt(ctx, "t", &RowChange::Delete { key: Record::new() }).is_err());
        let no_set = RowChange::Update { key: rec(&[("id", json!(1))]), set: Record::new() };
        assert!(dml_stmt(ctx, "t", &no_set).is_err());
    }

    #[test]
    fn previews_inline_escaped_values() {
        let changes = vec![RowChange::Update { key: rec(&[("id", json!(1))]), set: rec(&[("note", json!("it's; DROP TABLE x"))]) }];
        let plan = plan_changes(Dialect::Postgres, "\"public\".\"t\"", &changes, None).unwrap();
        assert_eq!(plan[0].preview, "UPDATE \"public\".\"t\"\nSET \"note\" = 'it''s; DROP TABLE x'\nWHERE \"id\" = 1;");
        assert_eq!(plan[0].stmt.params.len(), 2);
        assert!(!plan[0].stmt.sql.contains("DROP"));
    }

    #[test]
    fn binary_values_round_trip_to_literals() {
        let v = json!({"$binary": "AQID"});
        let p = Param::from_value(&v, Dialect::Sqlite);
        assert_eq!(p, Param::Bytes(vec![1, 2, 3]));
        assert_eq!(p.literal(Dialect::Sqlite), "X'010203'");
        assert_eq!(p.literal(Dialect::Postgres), "'\\x010203'::bytea");
    }

    #[test]
    fn postgres_arrays() {
        let p = Param::from_value(&json!([1, "a b", null, ["x\"y"]]), Dialect::Postgres);
        assert_eq!(p, Param::Text("{1,\"a b\",NULL,{\"x\\\"y\"}}".into()));
    }

    #[test]
    fn splits_statements_safely() {
        let s = split_statements(Dialect::Postgres, "select 1; -- c; x\nselect 'a;b'; /* ; */ select \"x;y\";;");
        assert_eq!(s, vec!["select 1", "-- c; x\nselect 'a;b'", "/* ; */ select \"x;y\""]);
    }

    #[test]
    fn splits_dollar_quotes_and_nested_comments() {
        let sql = "create function f() returns int as $$ begin select 1; return 1; end $$ language plpgsql; /* a /* b; */ c; */ select $t$;$t$; select $1;";
        let s = split_statements(Dialect::Postgres, sql);
        assert_eq!(s.len(), 3, "{s:?}");
        assert!(s[0].ends_with("language plpgsql"));
        assert!(s[1].ends_with("select $t$;$t$"));
        assert_eq!(s[2], "select $1");
    }

    #[test]
    fn splits_mysql_escapes_and_comments() {
        let s = split_statements(Dialect::Mysql, "select 'a\\';b'; # x;y\nselect `a;b`");
        assert_eq!(s, vec!["select 'a\\';b'", "# x;y\nselect `a;b`"]);
    }

    #[test]
    fn postgres_escape_strings() {
        let s = split_statements(Dialect::Postgres, "select E'a\\';b'; select 1");
        assert_eq!(s, vec!["select E'a\\';b'", "select 1"]);
        let s = split_statements(Dialect::Postgres, "select 'a\\'; select 1");
        assert_eq!(s, vec!["select 'a\\'", "select 1"]);
    }

    #[test]
    fn sqlite_trigger_stays_whole() {
        let sql = "create trigger t after insert on a begin insert into b values (1); update c set x = case when 1 then 2 end; end; select 1";
        let s = split_statements(Dialect::Sqlite, sql);
        assert_eq!(s.len(), 2, "{s:?}");
        assert!(s[0].ends_with("end"));
    }

    #[test]
    fn comment_only_input_has_no_statements() {
        assert!(split_statements(Dialect::Postgres, "  -- nothing\n /* here */ ;").is_empty());
    }

    #[test]
    fn row_hints() {
        assert!(returns_rows_hint("  -- hi\n select 1"));
        assert!(returns_rows_hint("(select 1)"));
        assert!(!returns_rows_hint("update t set a = 1"));
    }

    #[test]
    fn json_numbers() {
        assert_eq!(json_int(5), json!(5));
        assert_eq!(json_int(9_007_199_254_740_993), json!("9007199254740993"));
        assert_eq!(json_uint(u64::MAX), json!("18446744073709551615"));
        assert_eq!(json_float(f64::NAN), json!("NaN"));
        assert_eq!(json_float(1.5), json!(1.5));
    }

    #[test]
    fn formats_counts() {
        assert_eq!(format_count(0), "0");
        assert_eq!(format_count(999), "999");
        assert_eq!(format_count(12_400), "12.4k");
        assert_eq!(format_count(12_000), "12k");
        assert_eq!(format_count(3_100_000), "3.1M");
        assert_eq!(format_count(2_000_000_000), "2B");
    }
}
