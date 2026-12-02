//! Classifies query text as read, write or destructive before it runs.
//!
//! SQL is split into statements, parsed with `sqlparser` for the cases that need structure (WHERE
//! clauses, CTEs that hide DML, `ALTER ... DROP COLUMN`) and falls back to a token scan when the
//! parser doesn't understand a statement. Mongo commands and Redis command lines have their own
//! small classifiers. Unknown commands count as writes so read-only connections stay safe.
use crate::drivers::sql_common::{split_statements, Dialect};
use crate::model::{DbKind, Paradigm, SafetyReport};
use serde_json::Value;
use sqlparser::ast::{AlterTableOperation, Expr, FromTable, Query, SetExpr, Statement, TableFactor, TableWithJoins};
use sqlparser::dialect::{
    ClickHouseDialect, Dialect as ParserDialect, DuckDbDialect, GenericDialect, MsSqlDialect, MySqlDialect, PostgreSqlDialect,
    SQLiteDialect,
};
use sqlparser::parser::Parser;

/// Pure function, no I/O. Handles multiple statements, comments and string literals.
pub fn analyze(kind: DbKind, query: &str) -> SafetyReport {
    match kind.paradigm() {
        Paradigm::Sql => analyze_sql(kind, query),
        Paradigm::Document => analyze_mongo(query),
        Paradigm::Keyvalue => analyze_redis(query),
        Paradigm::Vector => analyze_vector(query),
    }
}

// ---------------------------------------------------------------------------------------------
// Report building
// ---------------------------------------------------------------------------------------------

impl SafetyReport {
    fn write(&mut self, reason: impl Into<String>) {
        self.writes = true;
        self.reason(reason);
    }

    fn destroy(&mut self, reason: impl Into<String>) {
        self.writes = true;
        self.destructive = true;
        self.reason(reason);
    }

    fn reason(&mut self, reason: impl Into<String>) {
        let reason = reason.into();
        if !self.reasons.contains(&reason) {
            self.reasons.push(reason);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// SQL
// ---------------------------------------------------------------------------------------------

/// What a statement does, independent of how we found out.
#[derive(Debug, Clone, PartialEq)]
enum Fact {
    Read,
    Insert(String),
    Update { table: String, filtered: bool },
    Delete { table: String, filtered: bool },
    Merge(String),
    Drop { object: String, names: String },
    Truncate(String),
    AlterDropColumn { table: String, columns: String },
    Alter(String),
    Create(String),
    Permissions(String),
    Copy,
    OtherWrite(String),
    Unknown(String),
}

fn analyze_sql(kind: DbKind, query: &str) -> SafetyReport {
    let split_dialect = split_dialect(kind);
    let parser_dialect = parser_dialect(kind);
    let mut report = SafetyReport::default();
    for text in split_statements(split_dialect, query) {
        let mut facts = Vec::new();
        statement_facts(parser_dialect.as_ref(), kind, &text, &mut facts);
        for fact in &facts {
            apply_fact(fact, &mut report);
        }
    }
    report
}

fn split_dialect(kind: DbKind) -> Dialect {
    match kind {
        DbKind::Mysql | DbKind::Mariadb => Dialect::Mysql,
        DbKind::Sqlite => Dialect::Sqlite,
        DbKind::Mssql => Dialect::Mssql,
        DbKind::Duckdb | DbKind::Clickhouse => Dialect::Duckdb,
        _ => Dialect::Postgres,
    }
}

fn parser_dialect(kind: DbKind) -> Box<dyn ParserDialect> {
    match kind {
        DbKind::Postgres => Box::new(PostgreSqlDialect {}),
        DbKind::Mysql | DbKind::Mariadb => Box::new(MySqlDialect {}),
        DbKind::Sqlite => Box::new(SQLiteDialect {}),
        DbKind::Mssql => Box::new(MsSqlDialect {}),
        DbKind::Duckdb => Box::new(DuckDbDialect {}),
        DbKind::Clickhouse => Box::new(ClickHouseDialect {}),
        _ => Box::new(GenericDialect {}),
    }
}

fn statement_facts(dialect: &dyn ParserDialect, kind: DbKind, text: &str, out: &mut Vec<Fact>) {
    let toks = tokenize(text, matches!(kind, DbKind::Mysql | DbKind::Mariadb));
    // EXPLAIN is decided on tokens: only EXPLAIN ANALYZE actually runs the statement.
    if first_word_is(&toks, "EXPLAIN") {
        explain_facts(dialect, kind, &toks, text, out);
        return;
    }
    match Parser::parse_sql(dialect, text) {
        Ok(stmts) if stmts.len() == 1 && ast_facts(&stmts[0], out) => {}
        _ => token_facts(&toks, out),
    }
}

fn explain_facts(dialect: &dyn ParserDialect, kind: DbKind, toks: &[Tok], text: &str, out: &mut Vec<Fact>) {
    let analyzes = toks.iter().take(8).any(|t| t.is("ANALYZE") || t.is("ANALYSE"));
    let start = toks.iter().position(|t| ["SELECT", "INSERT", "UPDATE", "DELETE", "MERGE", "WITH", "REPLACE"].iter().any(|k| t.is(k)));
    match (analyzes, start) {
        (true, Some(i)) => {
            let inner = inner_text(text, &toks[i..]);
            statement_facts(dialect, kind, &inner, out);
        }
        _ => out.push(Fact::Read),
    }
}

/// Recovers statement text from a token slice (good enough for re-analysis).
fn inner_text(_original: &str, toks: &[Tok]) -> String {
    toks.iter().map(Tok::render).collect::<Vec<_>>().join(" ")
}

fn apply_fact(fact: &Fact, r: &mut SafetyReport) {
    match fact {
        Fact::Read => {}
        Fact::Insert(t) => r.write(format!("INSERT into {t} adds rows")),
        Fact::Update { table, filtered: true } => r.write(format!("UPDATE on {table} changes the rows matching its WHERE clause")),
        Fact::Update { table, filtered: false } => r.destroy(format!("UPDATE without WHERE on {table} will change every row")),
        Fact::Delete { table, filtered: true } => r.write(format!("DELETE on {table} removes the rows matching its WHERE clause")),
        Fact::Delete { table, filtered: false } => r.destroy(format!("DELETE without WHERE on {table} will remove every row")),
        Fact::Merge(t) => r.write(format!("MERGE into {t} can insert, update and delete rows")),
        Fact::Drop { object, names } => r.destroy(drop_reason(object, names)),
        Fact::Truncate(t) => r.destroy(format!("TRUNCATE {t} will remove every row")),
        Fact::AlterDropColumn { table, columns } => {
            r.destroy(format!("ALTER TABLE {table} DROP COLUMN {columns} will permanently delete that column's data"))
        }
        Fact::Alter(t) => r.write(format!("ALTER {t} changes the database structure")),
        Fact::Create(what) => r.write(format!("CREATE {what} changes the database structure")),
        Fact::Permissions(kw) => r.write(format!("{kw} changes who is allowed to access the database")),
        Fact::Copy => r.write("COPY moves data between a table and a file or program"),
        Fact::OtherWrite(kw) => r.write(format!("{kw} modifies the database")),
        Fact::Unknown(kw) => r.write(format!("{kw} isn't recognised as read-only, so it is treated as a write")),
    }
}

fn drop_reason(object: &str, names: &str) -> String {
    let what = match object {
        "TABLE" | "FOREIGN TABLE" | "TEMPORARY TABLE" | "TEMP TABLE" => "the table and all its data",
        "DATABASE" | "SCHEMA" => "the whole thing and everything in it",
        _ => "it",
    };
    let target = if names.is_empty() { String::new() } else { format!(" {names}") };
    format!("DROP {object}{target} will permanently remove {what}")
}

// ---- AST based facts ---------------------------------------------------------------------

/// Returns false when the AST has nothing special to say and the token scan should decide.
fn ast_facts(stmt: &Statement, out: &mut Vec<Fact>) -> bool {
    match stmt {
        Statement::Query(q) => {
            query_facts(q, out);
            true
        }
        Statement::Update(u) => {
            out.push(Fact::Update { table: table_name(&u.table), filtered: is_real_filter(u.selection.as_ref()) });
            true
        }
        Statement::Delete(d) => {
            let tables = match &d.from {
                FromTable::WithFromKeyword(t) | FromTable::WithoutKeyword(t) => t,
            };
            let table = tables.first().map(table_name).or_else(|| d.tables.first().map(ToString::to_string)).unwrap_or_default();
            out.push(Fact::Delete { table, filtered: is_real_filter(d.selection.as_ref()) });
            true
        }
        Statement::AlterTable(a) => {
            let dropped: Vec<String> = a
                .operations
                .iter()
                .filter_map(|op| match op {
                    AlterTableOperation::DropColumn { column_names, .. } => {
                        Some(column_names.iter().map(ToString::to_string).collect::<Vec<_>>().join(", "))
                    }
                    _ => None,
                })
                .collect();
            if dropped.is_empty() {
                out.push(Fact::Alter(format!("TABLE {}", a.name)));
            } else {
                out.push(Fact::AlterDropColumn { table: a.name.to_string(), columns: dropped.join(", ") });
            }
            true
        }
        _ => false,
    }
}

fn query_facts(q: &Query, out: &mut Vec<Fact>) {
    if let Some(with) = &q.with {
        for cte in &with.cte_tables {
            query_facts(&cte.query, out);
        }
    }
    let before = out.len();
    set_expr_facts(&q.body, out);
    if out.len() == before {
        out.push(Fact::Read);
    }
}

fn set_expr_facts(body: &SetExpr, out: &mut Vec<Fact>) {
    match body {
        SetExpr::Insert(s) | SetExpr::Update(s) | SetExpr::Delete(s) | SetExpr::Merge(s) => {
            if let Statement::Merge(m) = s {
                out.push(Fact::Merge(factor_name(&m.table)));
            } else if !ast_facts(s, out) {
                out.push(Fact::OtherWrite("Data-changing statement".into()));
            } else if matches!(s, Statement::Insert(_)) {
                out.push(Fact::Insert(statement_target(s)));
            }
        }
        SetExpr::Select(sel) => {
            if sel.into.is_some() {
                out.push(Fact::OtherWrite("SELECT INTO".into()));
            }
        }
        SetExpr::Query(q) => query_facts(q, out),
        SetExpr::SetOperation { left, right, .. } => {
            set_expr_facts(left, out);
            set_expr_facts(right, out);
        }
        SetExpr::Values(_) | SetExpr::Table(_) => {}
    }
}

fn statement_target(stmt: &Statement) -> String {
    match stmt {
        Statement::Insert(i) => i.table.to_string(),
        other => other.to_string().split_whitespace().take(3).collect::<Vec<_>>().join(" "),
    }
}

fn table_name(t: &TableWithJoins) -> String {
    factor_name(&t.relation)
}

fn factor_name(f: &TableFactor) -> String {
    match f {
        TableFactor::Table { name, .. } => name.to_string(),
        other => other.to_string(),
    }
}

/// A WHERE clause that is missing or always true doesn't limit anything.
fn is_real_filter(selection: Option<&Expr>) -> bool {
    let Some(expr) = selection else { return false };
    let flat: String = expr.to_string().to_lowercase().chars().filter(|c| !c.is_whitespace() && *c != '(' && *c != ')').collect();
    if matches!(flat.as_str(), "true" | "1" | "1=1" | "2=2" | "'a'='a'" | "0=0") {
        return false;
    }
    true
}

// ---- Token based facts -------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Word(String),
    Quoted(String),
    Str,
    Punct(char),
}

impl Tok {
    fn is(&self, kw: &str) -> bool {
        matches!(self, Tok::Word(w) if w.eq_ignore_ascii_case(kw))
    }

    fn render(&self) -> String {
        match self {
            Tok::Word(w) => w.clone(),
            Tok::Quoted(q) => format!("\"{}\"", q.replace('"', "\"\"")),
            Tok::Str => "''".into(),
            Tok::Punct(c) => c.to_string(),
        }
    }

    fn name_part(&self) -> Option<String> {
        match self {
            Tok::Word(w) | Tok::Quoted(w) => Some(w.clone()),
            _ => None,
        }
    }
}

fn first_word_is(toks: &[Tok], kw: &str) -> bool {
    toks.iter().find(|t| !matches!(t, Tok::Punct('('))).is_some_and(|t| t.is(kw))
}

/// Splits SQL into words, quoted identifiers and punctuation; strings and comments are dropped.
fn tokenize(sql: &str, hash_comments: bool) -> Vec<Tok> {
    let chars: Vec<char> = sql.chars().collect();
    let mut toks = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        if c.is_whitespace() {
            i += 1;
        } else if c == '-' && next == Some('-') || (c == '#' && hash_comments) {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
        } else if c == '/' && next == Some('*') {
            i = skip_block_comment(&chars, i);
        } else if c == '\'' {
            i = skip_until(&chars, i, '\'', hash_comments);
            toks.push(Tok::Str);
        } else if c == '"' || c == '`' || c == '[' {
            let close = if c == '[' { ']' } else { c };
            let end = skip_until(&chars, i, close, false);
            let inner: String = chars[i + 1..end.saturating_sub(1).max(i + 1)].iter().collect();
            toks.push(Tok::Quoted(inner));
            i = end;
        } else if c == '$' && dollar_tag_len(&chars, i).is_some() {
            i = skip_dollar(&chars, i);
            toks.push(Tok::Str);
        } else if c.is_alphanumeric() || c == '_' || c == '@' || c == '$' {
            let start = i;
            while i < chars.len() && (chars[i].is_alphanumeric() || matches!(chars[i], '_' | '$' | '@')) {
                i += 1;
            }
            toks.push(Tok::Word(chars[start..i].iter().collect()));
        } else {
            toks.push(Tok::Punct(c));
            i += 1;
        }
    }
    toks
}

fn skip_block_comment(chars: &[char], mut i: usize) -> usize {
    let mut depth = 0;
    while i < chars.len() {
        if chars[i] == '/' && chars.get(i + 1) == Some(&'*') {
            depth += 1;
            i += 2;
        } else if chars[i] == '*' && chars.get(i + 1) == Some(&'/') {
            depth -= 1;
            i += 2;
            if depth == 0 {
                break;
            }
        } else {
            i += 1;
        }
    }
    i
}

/// Index just past the closing `quote` (doubled quotes are escapes) of a run opened at `start`.
fn skip_until(chars: &[char], start: usize, quote: char, backslash: bool) -> usize {
    let mut i = start + 1;
    while i < chars.len() {
        if backslash && chars[i] == '\\' {
            i += 2;
        } else if chars[i] == quote {
            if chars.get(i + 1) == Some(&quote) && quote != ']' {
                i += 2;
            } else {
                return i + 1;
            }
        } else {
            i += 1;
        }
    }
    chars.len()
}

fn dollar_tag_len(chars: &[char], i: usize) -> Option<usize> {
    if i > 0 && (chars[i - 1].is_alphanumeric() || chars[i - 1] == '_') {
        return None;
    }
    let mut j = i + 1;
    while j < chars.len() {
        match chars[j] {
            '$' => return Some(j - i + 1),
            c if c.is_alphabetic() || c == '_' || (j > i + 1 && c.is_ascii_digit()) => j += 1,
            _ => return None,
        }
    }
    None
}

fn skip_dollar(chars: &[char], i: usize) -> usize {
    let len = dollar_tag_len(chars, i).unwrap_or(1);
    let tag = &chars[i..i + len];
    let mut j = i + len;
    while j + len <= chars.len() {
        if &chars[j..j + len] == tag {
            return j + len;
        }
        j += 1;
    }
    chars.len()
}

fn token_facts(toks: &[Tok], out: &mut Vec<Fact>) {
    let toks = strip_leading_parens(toks);
    let Some(Tok::Word(first)) = toks.first() else {
        return;
    };
    let kw = first.to_ascii_uppercase();
    match kw.as_str() {
        "WITH" => with_facts(toks, out),
        "INSERT" | "REPLACE" | "UPSERT" => out.push(Fact::Insert(name_after_any(toks, &["INTO"]).unwrap_or_else(|| "a table".into()))),
        "UPDATE" => out.push(Fact::Update { table: update_target(toks), filtered: has_word(toks, "WHERE") }),
        "DELETE" => out.push(Fact::Delete { table: name_after_any(toks, &["FROM"]).unwrap_or_else(|| "a table".into()), filtered: has_word(toks, "WHERE") }),
        "MERGE" => out.push(Fact::Merge(name_after_any(toks, &["INTO"]).unwrap_or_else(|| "a table".into()))),
        "DROP" => out.push(drop_fact(toks)),
        "TRUNCATE" => out.push(Fact::Truncate(truncate_target(toks))),
        "ALTER" => out.push(alter_fact(toks)),
        "CREATE" => out.push(Fact::Create(create_kind(toks))),
        "GRANT" | "REVOKE" => out.push(Fact::Permissions(kw)),
        "COPY" => out.push(Fact::Copy),
        "PRAGMA" if toks.iter().any(|t| *t == Tok::Punct('=')) => out.push(Fact::OtherWrite("PRAGMA assignment".into())),
        _ => out.push(classify_keyword(&kw)),
    }
}

fn strip_leading_parens(toks: &[Tok]) -> &[Tok] {
    let n = toks.iter().take_while(|t| **t == Tok::Punct('(')).count();
    &toks[n..]
}

fn classify_keyword(kw: &str) -> Fact {
    const READ: &[&str] = &[
        "SELECT", "VALUES", "TABLE", "SHOW", "DESCRIBE", "DESC", "EXPLAIN", "USE", "SET", "RESET", "BEGIN", "START", "COMMIT", "END", "ROLLBACK",
        "SAVEPOINT", "RELEASE", "ABORT", "PRAGMA", "ANALYZE", "ANALYSE", "DECLARE", "FETCH", "CLOSE", "MOVE", "PREPARE", "DEALLOCATE", "DISCARD",
        "LISTEN", "UNLISTEN", "CHECKPOINT", "HELP", "EXISTS",
    ];
    const WRITE: &[&str] = &[
        "RENAME", "COMMENT", "VACUUM", "REINDEX", "CLUSTER", "REFRESH", "LOCK", "ATTACH", "DETACH", "LOAD", "IMPORT", "SECURITY", "OPTIMIZE",
        "NOTIFY", "REASSIGN", "CALL", "EXEC", "EXECUTE", "DO", "INSTALL", "EXPORT", "OPTIMIZE",
    ];
    if READ.contains(&kw) {
        Fact::Read
    } else if WRITE.contains(&kw) {
        Fact::OtherWrite(kw.to_string())
    } else {
        Fact::Unknown(kw.to_string())
    }
}

fn has_word(toks: &[Tok], kw: &str) -> bool {
    toks.iter().any(|t| t.is(kw))
}

/// Statements hidden in a CTE or following it: every UPDATE / DELETE / INSERT / MERGE inside.
fn with_facts(toks: &[Tok], out: &mut Vec<Fact>) {
    let before = out.len();
    for (i, t) in toks.iter().enumerate() {
        let is_dml = ["INSERT", "UPDATE", "DELETE", "MERGE"].iter().any(|k| t.is(k));
        let skip = i > 0 && (toks[i - 1].is("FOR") || toks[i - 1].is("ON") || toks[i - 1].is("KEY") || toks[i - 1].is("NO"));
        if is_dml && !skip {
            token_facts(&toks[i..group_end(toks, i)], out);
        }
    }
    if out.len() == before {
        out.push(Fact::Read);
    }
}

/// End (exclusive) of the parenthesis group that contains position `from`.
fn group_end(toks: &[Tok], from: usize) -> usize {
    let mut depth = 0usize;
    for (j, t) in toks.iter().enumerate().skip(from) {
        match t {
            Tok::Punct('(') => depth += 1,
            Tok::Punct(')') if depth == 0 => return j,
            Tok::Punct(')') => depth -= 1,
            _ => {}
        }
    }
    toks.len()
}

/// Reads a possibly dotted name starting at `i`.
fn read_name(toks: &[Tok], mut i: usize) -> Option<(String, usize)> {
    let mut parts = vec![toks.get(i)?.name_part()?];
    i += 1;
    while toks.get(i) == Some(&Tok::Punct('.')) {
        match toks.get(i + 1).and_then(Tok::name_part) {
            Some(p) => parts.push(p),
            None => break,
        }
        i += 2;
    }
    Some((parts.join("."), i))
}

fn name_after_any(toks: &[Tok], markers: &[&str]) -> Option<String> {
    let pos = toks.iter().position(|t| markers.iter().any(|m| t.is(m)))?;
    let mut i = pos + 1;
    while toks.get(i).is_some_and(|t| t.is("ONLY") || t.is("TABLE")) {
        i += 1;
    }
    read_name(toks, i).map(|(n, _)| n)
}

fn update_target(toks: &[Tok]) -> String {
    let mut i = 1;
    while let Some(t) = toks.get(i) {
        if t.is("ONLY") || t.is("LOW_PRIORITY") || t.is("IGNORE") {
            i += 1;
        } else if t.is("OR") {
            i += 2;
        } else {
            break;
        }
    }
    read_name(toks, i).map(|(n, _)| n).unwrap_or_else(|| "a table".into())
}

fn drop_fact(toks: &[Tok]) -> Fact {
    let mut i = 1;
    let mut object = Vec::new();
    while let Some(Tok::Word(w)) = toks.get(i) {
        let up = w.to_ascii_uppercase();
        object.push(up.clone());
        i += 1;
        if !matches!(up.as_str(), "MATERIALIZED" | "FOREIGN" | "TEMP" | "TEMPORARY" | "UNIQUE") {
            break;
        }
    }
    if toks.get(i).is_some_and(|t| t.is("IF")) && toks.get(i + 1).is_some_and(|t| t.is("EXISTS")) {
        i += 2;
    }
    let mut names = Vec::new();
    while let Some((name, next)) = read_name(toks, i) {
        names.push(name);
        i = next;
        if toks.get(i) == Some(&Tok::Punct(',')) {
            i += 1;
        } else {
            break;
        }
    }
    Fact::Drop { object: object.join(" "), names: names.join(", ") }
}

fn truncate_target(toks: &[Tok]) -> String {
    let mut i = 1;
    while toks.get(i).is_some_and(|t| t.is("TABLE") || t.is("ONLY")) {
        i += 1;
    }
    read_name(toks, i).map(|(n, _)| n).unwrap_or_else(|| "the table".into())
}

fn alter_fact(toks: &[Tok]) -> Fact {
    let object = toks.get(1).and_then(Tok::name_part).unwrap_or_default().to_ascii_uppercase();
    let mut i = 2;
    while toks.get(i).is_some_and(|t| t.is("ONLY") || t.is("IF") || t.is("EXISTS")) {
        i += 1;
    }
    let name = read_name(toks, i).map(|(n, _)| n);
    let drops_column = toks.iter().enumerate().any(|(j, t)| {
        t.is("DROP") && toks.get(j + 1).is_some_and(|n| n.is("COLUMN") || (object == "TABLE" && !is_other_drop(n)))
    });
    match (object.as_str(), name) {
        ("TABLE", Some(n)) if drops_column => {
            let column = toks.iter().position(|t| t.is("DROP")).and_then(|j| drop_column_name(toks, j + 1)).unwrap_or_default();
            Fact::AlterDropColumn { table: n, columns: column }
        }
        (obj, Some(n)) => Fact::Alter(format!("{obj} {n}")),
        (obj, None) => Fact::Alter(obj.to_string()),
    }
}

fn is_other_drop(next: &Tok) -> bool {
    ["CONSTRAINT", "DEFAULT", "NOT", "IDENTITY", "EXPRESSION", "PRIMARY", "FOREIGN", "INDEX", "KEY", "CHECK", "EXPRESSION"].iter().any(|k| next.is(k))
}

fn drop_column_name(toks: &[Tok], mut i: usize) -> Option<String> {
    if toks.get(i).is_some_and(|t| t.is("COLUMN")) {
        i += 1;
    }
    if toks.get(i).is_some_and(|t| t.is("IF")) {
        i += 2;
    }
    toks.get(i).and_then(Tok::name_part)
}

fn create_kind(toks: &[Tok]) -> String {
    let skip = ["OR", "REPLACE", "TEMP", "TEMPORARY", "UNIQUE", "UNLOGGED", "GLOBAL", "LOCAL", "MATERIALIZED", "VIRTUAL", "CONSTRAINT"];
    let words: Vec<String> = toks
        .iter()
        .skip(1)
        .take_while(|t| matches!(t, Tok::Word(_)))
        .take(4)
        .filter_map(Tok::name_part)
        .map(|w| w.to_ascii_uppercase())
        .collect();
    let mut kind: Vec<String> = Vec::new();
    for w in words {
        kind.push(w.clone());
        if !skip.contains(&w.as_str()) {
            break;
        }
    }
    if kind.is_empty() { "object".into() } else { kind.join(" ") }
}

// ---------------------------------------------------------------------------------------------
// MongoDB
// ---------------------------------------------------------------------------------------------

const MONGO_READ: &[&str] = &[
    "find", "count", "distinct", "listCollections", "listDatabases", "listIndexes", "dbStats", "collStats", "ping", "buildInfo", "serverStatus",
    "explain", "hello", "isMaster", "ismaster", "connectionStatus", "hostInfo", "getParameter", "validate", "countDocuments", "findOne",
    "estimatedDocumentCount", "getCollectionNames", "getIndexes", "stats",
];
const MONGO_WRITE: &[&str] = &[
    "insert", "update", "delete", "findAndModify", "findandmodify", "create", "createIndexes", "collMod", "renameCollection", "convertToCapped",
    "insertOne", "insertMany", "updateOne", "updateMany", "replaceOne", "findOneAndUpdate", "findOneAndReplace", "findOneAndDelete", "deleteOne",
    "deleteMany", "bulkWrite", "createIndex", "remove", "save", "createCollection", "ensureIndex",
];
const MONGO_DROP: &[&str] = &["drop", "dropDatabase", "dropIndexes", "dropIndex", "dropAllUsers", "dropAllRoles"];

fn analyze_mongo(query: &str) -> SafetyReport {
    let mut report = SafetyReport::default();
    for part in split_statements(Dialect::Sqlite, query) {
        let part = part.trim();
        if part.starts_with('{') {
            mongo_json(part, &mut report);
        } else if part.starts_with('[') {
            mongo_pipeline_text(part, &mut report);
        } else if let Some(rest) = part.strip_prefix("db.") {
            mongo_shell(rest, &mut report);
        } else if !(part.starts_with("use ") || part.starts_with("show ")) {
            report.write("This Mongo command isn't recognised as read-only, so it is treated as a write");
        }
    }
    report
}

fn mongo_pipeline_text(text: &str, report: &mut SafetyReport) {
    if text.contains("\"$out\"") || text.contains("\"$merge\"") || text.contains("$out:") || text.contains("$merge:") {
        report.write("This aggregation writes its results to a collection ($out / $merge)");
    }
}

fn mongo_json(text: &str, report: &mut SafetyReport) {
    let doc: Value = serde_json::from_str(text).unwrap_or(Value::Null);
    let Some(obj) = doc.as_object() else {
        report.write("This Mongo command couldn't be read, so it is treated as a write");
        return;
    };
    let cmd = MONGO_DROP.iter().chain(MONGO_WRITE).chain(MONGO_READ).chain(["aggregate"].iter()).find(|c| obj.contains_key(**c));
    let Some(cmd) = cmd.copied() else {
        report.write("This Mongo command isn't recognised as read-only, so it is treated as a write");
        return;
    };
    let target = obj.get(cmd).and_then(Value::as_str).unwrap_or("the collection").to_string();
    match cmd {
        "aggregate" => mongo_pipeline_text(&obj.get("pipeline").map(Value::to_string).unwrap_or_default(), report),
        "delete" => mongo_bulk(obj.get("deletes"), "delete", &target, false, report),
        "update" => mongo_bulk(obj.get("updates"), "update", &target, true, report),
        c if MONGO_DROP.contains(&c) => report.destroy(format!("{c} permanently removes data from {target}")),
        c if MONGO_WRITE.contains(&c) => report.write(format!("{c} modifies {target}")),
        _ => {}
    }
}

/// `deletes` / `updates` arrays: an empty `q` filter hits every document.
fn mongo_bulk(items: Option<&Value>, verb: &str, target: &str, needs_multi: bool, report: &mut SafetyReport) {
    let items = items.and_then(Value::as_array).cloned().unwrap_or_default();
    let unfiltered = items.iter().any(|item| {
        let q_empty = item.get("q").and_then(Value::as_object).is_none_or(|q| q.is_empty());
        let multi = !needs_multi || item.get("multi").and_then(Value::as_bool).unwrap_or(false);
        q_empty && multi
    });
    if unfiltered {
        report.destroy(format!("{verb} with an empty filter on {target} will affect every document"));
    } else {
        report.write(format!("{verb} modifies documents in {target}"));
    }
}

fn mongo_shell(rest: &str, report: &mut SafetyReport) {
    let Some((collection, method, args)) = parse_shell_call(rest) else {
        report.write("This Mongo shell command isn't recognised as read-only, so it is treated as a write");
        return;
    };
    let where_ = if collection.is_empty() { "the database".to_string() } else { collection };
    let compact: String = args.chars().filter(|c| !c.is_whitespace()).collect();
    let empty_filter = compact.is_empty() || compact == "{}" || compact.starts_with("{},");
    match method.as_str() {
        "aggregate" => mongo_pipeline_text(&args, report),
        "deleteMany" | "remove" if empty_filter => report.destroy(format!("{method} with an empty filter on {where_} will remove every document")),
        "updateMany" if empty_filter => report.destroy(format!("updateMany with an empty filter on {where_} will change every document")),
        m if MONGO_DROP.contains(&m) => report.destroy(format!("{m} permanently removes data from {where_}")),
        m if MONGO_WRITE.contains(&m) => report.write(format!("{m} modifies {where_}")),
        m if MONGO_READ.contains(&m) || ["limit", "sort", "skip", "toArray", "pretty"].contains(&m) => {}
        m => report.write(format!("{m} isn't recognised as read-only, so it is treated as a write")),
    }
}

/// `users.find({...}).limit(1)` -> ("users", "find", "{...}"); `dropDatabase()` -> ("", "dropDatabase", "").
fn parse_shell_call(rest: &str) -> Option<(String, String, String)> {
    let (head, after) = if let Some(r) = rest.strip_prefix("getCollection(") {
        let close = matching_paren(r, 0)?;
        let name = r[..close].trim().trim_matches(|c| c == '"' || c == '\'').to_string();
        (name, r[close + 1..].strip_prefix('.')?.to_string())
    } else {
        let end = rest.find(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$'))?;
        if rest[end..].starts_with('(') {
            return Some((String::new(), rest[..end].to_string(), call_args(&rest[end..])?));
        }
        (rest[..end].to_string(), rest[end..].strip_prefix('.')?.to_string())
    };
    let end = after.find('(')?;
    Some((head, after[..end].trim().to_string(), call_args(&after[end..])?))
}

/// Arguments of the call that opens at the start of `s` (which begins with `(`).
fn call_args(s: &str) -> Option<String> {
    let inner = s.strip_prefix('(')?;
    let close = matching_paren(inner, 0)?;
    Some(inner[..close].to_string())
}

/// Index of the `)` that closes a group already opened before `from`, skipping quoted text.
fn matching_paren(s: &str, from: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for (i, c) in s.char_indices().skip_while(|(i, _)| *i < from) {
        if let Some(q) = quote {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == q {
                quote = None;
            }
            continue;
        }
        match c {
            '"' | '\'' | '`' => quote = Some(c),
            '(' => depth += 1,
            ')' if depth == 0 => return Some(i),
            ')' => depth -= 1,
            _ => {}
        }
    }
    None
}

// ---------------------------------------------------------------------------------------------
// Vector engines (Qdrant, Chroma): `METHOD /path [json]` console scripts
// ---------------------------------------------------------------------------------------------

/// Mirrors `parse_http_script` in the Qdrant / Chroma drivers: a line starting with an HTTP method (any case)
/// and a `/path` begins a request; every other line belongs to the previous request's body.
fn analyze_vector(query: &str) -> SafetyReport {
    const METHODS: [&str; 6] = ["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD"];
    let mut report = SafetyReport::default();
    let mut reqs: Vec<(String, String, String)> = Vec::new(); // method, path, body text
    for line in query.lines() {
        let mut it = line.trim().splitn(3, char::is_whitespace);
        let method = it.next().unwrap_or("").to_uppercase();
        let path = it.next().map(str::trim).unwrap_or("");
        if METHODS.contains(&method.as_str()) && path.starts_with('/') {
            reqs.push((method, path.to_string(), it.next().unwrap_or("").to_string()));
        } else if let Some(last) = reqs.last_mut() {
            last.2.push('\n');
            last.2.push_str(line);
        } else if !line.trim().is_empty() && !line.trim().starts_with('#') {
            report.write("This vector console input isn't a recognised `METHOD /path` request, so it is treated as a write");
        }
    }
    for (method, path, body) in &reqs {
        let body = body.trim();
        let body = if body.is_empty() { None } else { serde_json::from_str::<Value>(body).ok() };
        vector_request(method, path, body.as_ref(), &mut report);
    }
    report
}

fn url_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            let hex = std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok());
            if let Some(v) = hex {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Path segments, lowercased, percent-decoded, with `.` / `..` resolved and the query string dropped.
fn vector_segments(path: &str) -> Vec<String> {
    let path = path.split(['?', '#']).next().unwrap_or("");
    let mut segs: Vec<String> = Vec::new();
    for raw in path.split('/') {
        let seg = url_decode(raw);
        match seg.as_str() {
            "" | "." => {}
            ".." => {
                segs.pop();
            }
            _ => segs.push(seg.to_lowercase()),
        }
    }
    segs
}

/// An absent, null or empty filter (`{}`, `{"must": []}`, ...) matches everything.
fn filter_is_empty(f: Option<&Value>) -> bool {
    match f {
        None | Some(Value::Null) => true,
        Some(Value::Object(m)) => m.values().all(|v| filter_is_empty(Some(v))),
        Some(Value::Array(a)) => a.iter().all(|v| filter_is_empty(Some(v))),
        Some(Value::String(s)) => s.is_empty(),
        _ => false,
    }
}

fn vector_request(method: &str, path: &str, body: Option<&Value>, r: &mut SafetyReport) {
    let segs = vector_segments(path);
    let s: Vec<&str> = segs.iter().map(String::as_str).collect();
    let label = format!("{method} {}", path.split(['?', '#']).next().unwrap_or(path));
    if matches!(method, "GET" | "HEAD") {
        return;
    }
    let n = s.len();

    // Drops of whole containers and snapshots.
    if method == "DELETE" && n >= 2 {
        let what = match s[n - 2] {
            "collections" => Some("drops the whole collection"),
            "databases" => Some("drops the whole database and every collection in it"),
            "tenants" => Some("drops the whole tenant and everything in it"),
            "snapshots" => Some("deletes a snapshot"),
            "shards" => Some("deletes a shard and its points"),
            _ => None,
        };
        if let Some(what) = what {
            r.destroy(format!("{label} {what}"));
            return;
        }
    }
    // Restoring a snapshot replaces the collection's data.
    if n >= 2 && s[n - 2] == "snapshots" && matches!(s[n - 1], "recover" | "upload") {
        r.destroy(format!("{label} restores a snapshot over existing data"));
        return;
    }

    let pos = s.iter().position(|x| *x == "points");
    // Qdrant: bulk deletes with no usable selector wipe the collection.
    if let Some(i) = pos {
        let tail = &s[i + 1..];
        let has = |k: &str| body.and_then(|b| b.get(k)).is_some_and(|v| !v.is_null());
        let empty_filter = filter_is_empty(body.and_then(|b| b.get("filter")));
        if tail == ["delete"] {
            if !has("points") && empty_filter {
                r.destroy(format!("{label} with an empty filter deletes every point in the collection"));
            } else {
                r.write(format!("{label} deletes points"));
            }
            return;
        }
        if tail == ["payload", "clear"] && !has("points") && empty_filter {
            r.destroy(format!("{label} with an empty filter clears the payload of every point"));
            return;
        }
    }
    // Chroma: `.../collections/{id}/delete` with neither ids nor a where clause removes every record.
    if n >= 3 && s[n - 1] == "delete" && s[n - 3] == "collections" && pos.is_none() {
        let has = |k: &str| body.and_then(|b| b.get(k)).is_some_and(|v| !v.is_null());
        if !has("ids") && filter_is_empty(body.and_then(|b| b.get("where"))) && filter_is_empty(body.and_then(|b| b.get("where_document"))) {
            r.destroy(format!("{label} with no ids or filter deletes every record in the collection"));
        } else {
            r.write(format!("{label} deletes records"));
        }
        return;
    }

    if method == "POST" && vector_read_post(&s, body) {
        return;
    }
    r.write(format!("{label} changes data or configuration"));
}

/// POST endpoints that only read.
fn vector_read_post(s: &[&str], body: Option<&Value>) -> bool {
    let n = s.len();
    // Chroma health.
    if n >= 1 && matches!(s[n - 1], "heartbeat" | "version") {
        return true;
    }
    // Chroma: .../collections/{id}/(query|get|count)
    if n >= 3 && s[n - 3] == "collections" && matches!(s[n - 1], "query" | "get" | "count") {
        return true;
    }
    if s.first() == Some(&"collections") && n >= 2 {
        // Qdrant: /collections/{c}/facet
        if n == 3 && s[2] == "facet" {
            return true;
        }
        if n >= 3 && s[2] == "points" {
            let tail = &s[3..];
            // Retrieve by ids: POST /collections/{c}/points {"ids": [...]}
            if tail.is_empty() {
                return body
                    .and_then(Value::as_object)
                    .is_some_and(|m| m.contains_key("ids") && m.keys().all(|k| matches!(k.as_str(), "ids" | "with_payload" | "with_vector" | "with_vectors")));
            }
            let (head, rest) = (tail[0], &tail[1..]);
            if matches!(head, "search" | "query" | "scroll" | "count" | "recommend" | "discover" | "facet") {
                return rest.iter().all(|x| matches!(*x, "batch" | "groups" | "matrix" | "pairs" | "offsets"));
            }
        }
    }
    false
}

// ---------------------------------------------------------------------------------------------
// Redis
// ---------------------------------------------------------------------------------------------

const REDIS_READ: &[&str] = &[
    "GET", "MGET", "GETRANGE", "STRLEN", "EXISTS", "TTL", "PTTL", "EXPIRETIME", "PEXPIRETIME", "TYPE", "SCAN", "SSCAN", "HSCAN", "ZSCAN", "KEYS",
    "HGET", "HGETALL", "HMGET", "HKEYS", "HVALS", "HLEN", "HEXISTS", "HSTRLEN", "HRANDFIELD", "LRANGE", "LLEN", "LINDEX", "LPOS", "SMEMBERS",
    "SISMEMBER", "SMISMEMBER", "SCARD", "SRANDMEMBER", "SINTER", "SUNION", "SDIFF", "SINTERCARD", "ZRANGE", "ZRANGEBYSCORE", "ZRANGEBYLEX",
    "ZREVRANGE", "ZREVRANGEBYSCORE", "ZREVRANGEBYLEX", "ZSCORE", "ZMSCORE", "ZCARD", "ZCOUNT", "ZLEXCOUNT", "ZRANK", "ZREVRANK", "ZRANDMEMBER",
    "ZINTER", "ZUNION", "ZDIFF", "XRANGE", "XREVRANGE", "XLEN", "XREAD", "XPENDING", "DUMP", "RANDOMKEY", "ECHO", "PING", "SELECT", "INFO", "DBSIZE",
    "TIME", "LASTSAVE", "LOLWUT", "GETBIT", "BITCOUNT", "BITPOS", "PFCOUNT", "GEOPOS", "GEODIST", "GEOHASH", "GEORADIUS_RO", "GEORADIUSBYMEMBER_RO",
    "GEOSEARCH", "SUBSTR", "AUTH", "HELLO", "WAIT", "READONLY", "READWRITE", "JSON.GET", "JSON.MGET", "TS.GET", "TS.RANGE", "FT.SEARCH", "FT.INFO",
];
const REDIS_READ_SUB: &[(&str, &[&str])] = &[
    ("CONFIG", &["GET"]),
    ("CLIENT", &["LIST", "INFO", "GETNAME", "ID", "TRACKINGINFO", "GETREDIR"]),
    ("MEMORY", &["USAGE", "STATS", "DOCTOR", "MALLOC-STATS"]),
    ("OBJECT", &["ENCODING", "FREQ", "IDLETIME", "REFCOUNT", "HELP"]),
    ("XINFO", &["STREAM", "GROUPS", "CONSUMERS", "HELP"]),
    ("SLOWLOG", &["GET", "LEN"]),
    ("COMMAND", &["COUNT", "INFO", "DOCS", "LIST", "GETKEYS"]),
    ("ACL", &["WHOAMI", "LIST", "USERS", "GETUSER", "CAT", "LOG"]),
    ("CLUSTER", &["INFO", "NODES", "SLOTS", "SHARDS", "KEYSLOT", "COUNTKEYSINSLOT", "GETKEYSINSLOT", "MYID"]),
    ("MODULE", &["LIST"]),
    ("PUBSUB", &["CHANNELS", "NUMSUB", "NUMPAT", "SHARDCHANNELS", "SHARDNUMSUB"]),
    ("LATENCY", &["LATEST", "HISTORY", "DOCTOR", "GRAPH"]),
    ("FUNCTION", &["LIST", "STATS"]),
    ("SCRIPT", &["EXISTS"]),
];

fn analyze_redis(query: &str) -> SafetyReport {
    let mut report = SafetyReport::default();
    for line in query.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        redis_command(&split_args(line), &mut report);
    }
    report
}

/// Whitespace split that keeps quoted arguments together.
fn split_args(line: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut started = false;
    for c in line.chars() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), c) => cur.push(c),
            (None, '"' | '\'') => {
                quote = Some(c);
                started = true;
            }
            (None, c) if c.is_whitespace() => {
                if started || !cur.is_empty() {
                    args.push(std::mem::take(&mut cur));
                    started = false;
                }
            }
            (None, c) => cur.push(c),
        }
    }
    if started || !cur.is_empty() {
        args.push(cur);
    }
    args
}

fn redis_command(args: &[String], report: &mut SafetyReport) {
    let Some(cmd) = args.first().map(|c| c.to_ascii_uppercase()) else { return };
    let sub = args.get(1).map(|s| s.to_ascii_uppercase()).unwrap_or_default();
    match cmd.as_str() {
        "FLUSHALL" => report.destroy("FLUSHALL removes every key from every database"),
        "FLUSHDB" => report.destroy("FLUSHDB removes every key in the current database"),
        "SHUTDOWN" => report.destroy("SHUTDOWN stops the Redis server"),
        "FUNCTION" if sub == "FLUSH" => report.destroy("FUNCTION FLUSH removes every loaded function"),
        "KEYS" => report.reason("KEYS walks the whole keyspace and can block a busy server; SCAN is safer"),
        "SORT" if args.iter().any(|a| a.eq_ignore_ascii_case("STORE")) => report.write("SORT ... STORE writes its result to a key"),
        "SORT" => {}
        "EVAL" | "EVALSHA" | "FCALL" | "EVAL_RO" | "EVALSHA_RO" | "FCALL_RO" if !cmd.ends_with("_RO") => {
            report.write(format!("{cmd} runs a script that may modify data"))
        }
        c if REDIS_READ.contains(&c) => {}
        c if REDIS_READ_SUB.iter().any(|(name, subs)| *name == c && subs.contains(&sub.as_str())) => {}
        c if c.ends_with("_RO") => {}
        "DEL" | "UNLINK" => report.write(format!("{cmd} removes keys")),
        c => report.write(format!("{c} modifies data or server state")),
    }
}

// ---------------------------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn pg(q: &str) -> SafetyReport {
        analyze(DbKind::Postgres, q)
    }

    fn assert_class(r: &SafetyReport, writes: bool, destructive: bool) {
        assert_eq!((r.writes, r.destructive), (writes, destructive), "{r:?}");
    }

    // ---- vector consoles ----

    fn qd(q: &str) -> SafetyReport {
        analyze(DbKind::Qdrant, q)
    }
    fn ch(q: &str) -> SafetyReport {
        analyze(DbKind::Chroma, q)
    }

    #[test]
    fn vector_reads() {
        for q in [
            "GET /collections",
            "get /collections/docs",
            "HEAD /collections/docs",
            "  GET /collections/docs/points/1  \n",
            "# list\nGET /collections",
            "POST /collections/docs/points/search {\"vector\": [1], \"limit\": 1}",
            "POST /collections/docs/points/scroll {}",
            "POST /collections/docs/points/query\n{\"query\": [1]}",
            "POST /collections/docs/points/count {\"exact\": true}",
            "POST /collections/docs/points/search/batch {\"searches\": []}",
            "POST /collections/docs/points/query/groups {}",
            "POST /collections/docs/points/recommend {}",
            "POST /collections/docs/points {\"ids\": [1, 2], \"with_payload\": true}",
            "post /collections/docs/points/search?timeout=5 {}",
        ] {
            assert_class(&qd(q), false, false);
        }
        for q in [
            "GET /api/v2/heartbeat",
            "GET /api/v1/collections",
            "POST /api/v2/tenants/default_tenant/databases/default_database/collections/abc/query {\"query_embeddings\": [[1]]}",
            "POST /api/v2/tenants/t/databases/d/collections/abc/get {}",
            "POST /api/v1/collections/abc/count",
            "POST /api/v1/collections/abc/query {}",
            "POST /api/v2/heartbeat",
        ] {
            assert_class(&ch(q), false, false);
        }
    }

    #[test]
    fn vector_writes() {
        for q in [
            "PUT /collections/docs/points {\"points\": []}",
            "POST /collections/docs/points {\"points\": []}",
            "POST /collections/docs/points",
            "PUT /collections/docs {\"vectors\": {\"size\": 2, \"distance\": \"Dot\"}}",
            "PATCH /collections/docs {}",
            "POST /collections/docs/points/delete {\"points\": [1]}",
            "POST /collections/docs/points/delete {\"filter\": {\"must\": [{\"key\": \"a\", \"match\": {\"value\": 1}}]}}",
            "POST /collections/docs/points/search/../upsert {}",
            "DELETE /collections/docs/index/field",
            "FLUSH /collections",
            "not a request",
        ] {
            let r = qd(q);
            assert!(r.writes && !r.destructive, "{q}: {r:?}");
        }
        for q in ["POST /api/v1/collections {\"name\": \"x\"}", "POST /api/v2/tenants/t/databases/d/collections/abc/add {}", "POST /api/v2/tenants/t/databases/d/collections/abc/delete {\"ids\": [\"a\"]}"] {
            let r = ch(q);
            assert!(r.writes && !r.destructive, "{q}: {r:?}");
        }
    }

    #[test]
    fn vector_destructive() {
        let r = qd("DELETE /collections/docs");
        assert_class(&r, true, true);
        assert_eq!(r.reasons, vec!["DELETE /collections/docs drops the whole collection"]);
        for q in [
            "delete /collections/docs",
            "  DELETE /collections/docs?timeout=5  ",
            "DELETE /collections/docs/",
            "DELETE /collections/%64ocs",
            "DELETE /collections/docs/snapshots/s1",
            "DELETE /snapshots/s1",
            "POST /collections/docs/snapshots/recover {\"location\": \"x\"}",
            "POST /collections/docs/points/delete {\"filter\": {}}",
            "POST /collections/docs/points/delete {}",
            "POST /collections/docs/points/delete",
            "POST /collections/docs/points/delete {\"filter\": {\"must\": []}}",
            "POST /collections/docs/points/payload/clear {\"filter\": {}}",
            "GET /collections\nDELETE /collections/docs",
            "POST /collections/docs/points/search {}\nPOST /collections/docs/points/delete\n{\"filter\": {}}\n",
        ] {
            assert_class(&qd(q), true, true);
        }
        for q in [
            "DELETE /api/v1/collections/docs",
            "DELETE /api/v2/tenants/default_tenant/databases/default_database/collections/docs",
            "delete /api/v2/tenants/t/databases/d",
            "DELETE /api/v2/tenants/t",
            "DELETE /api/v1/databases/d",
            "POST /api/v2/tenants/t/databases/d/collections/abc/delete {}",
            "POST /api/v1/collections/abc/delete {\"where\": {}}",
            "GET /api/v2/heartbeat\n\nDELETE /api/v1/collections/x",
        ] {
            assert_class(&ch(q), true, true);
        }
    }

    #[test]
    fn plain_reads() {
        for q in ["select * from users", "SELECT 1", "show tables", "explain select 1", "with a as (select 1) select * from a", "values (1)", "begin", "set search_path = x"] {
            assert_class(&pg(q), false, false);
        }
        assert!(pg("select 1").reasons.is_empty());
    }

    #[test]
    fn delete_without_where_is_destructive() {
        let r = pg("DELETE FROM users");
        assert_class(&r, true, true);
        assert_eq!(r.reasons, vec!["DELETE without WHERE on users will remove every row"]);
        assert_class(&pg("delete from users where id = 1"), true, false);
    }

    #[test]
    fn update_without_where_is_destructive() {
        let r = pg("UPDATE public.users SET active = false");
        assert_class(&r, true, true);
        assert!(r.reasons[0].contains("UPDATE without WHERE on public.users"));
        assert_class(&pg("update users set a = 1 where id = 2"), true, false);
    }

    #[test]
    fn always_true_where_does_not_count() {
        assert_class(&pg("delete from users where 1 = 1"), true, true);
        assert_class(&pg("update users set a = 1 where true"), true, true);
    }

    #[test]
    fn drop_and_truncate() {
        let r = pg("DROP TABLE IF EXISTS users, orders");
        assert_class(&r, true, true);
        assert!(r.reasons[0].contains("DROP TABLE users, orders"), "{:?}", r.reasons);
        assert_class(&pg("truncate table users"), true, true);
        assert_class(&pg("DROP INDEX idx"), true, true);
        assert_class(&pg("drop schema app cascade"), true, true);
    }

    #[test]
    fn alter_table() {
        let r = pg("ALTER TABLE users DROP COLUMN email");
        assert_class(&r, true, true);
        assert!(r.reasons[0].contains("DROP COLUMN email"), "{:?}", r.reasons);
        assert_class(&pg("alter table users add column x int"), true, false);
        assert_class(&pg("alter table users drop constraint fk"), true, false);
    }

    #[test]
    fn ddl_and_grants_are_writes() {
        for q in ["create table t (id int)", "CREATE OR REPLACE VIEW v AS SELECT 1", "grant select on t to bob", "revoke all on t from bob", "copy t from '/tmp/x'", "insert into t values (1)"] {
            assert_class(&pg(q), true, false);
        }
    }

    #[test]
    fn keywords_inside_strings_and_comments_are_ignored() {
        assert_class(&pg("select 'drop table users; delete from x'"), false, false);
        assert_class(&pg("select 1 -- drop table users"), false, false);
        assert_class(&pg("/* delete from users */ select 1"), false, false);
        assert_class(&pg("select $$drop table x$$"), false, false);
        assert_class(&pg("select \"drop\" from t"), false, false);
    }

    #[test]
    fn multiple_statements_are_all_checked() {
        let r = pg("select 1; update a set x = 1 where id = 1; drop table b;");
        assert_class(&r, true, true);
        assert_eq!(r.reasons.len(), 2);
        assert_class(&pg("select 1; select 2"), false, false);
    }

    #[test]
    fn cte_hiding_dml() {
        let r = pg("WITH gone AS (DELETE FROM users RETURNING *) SELECT * FROM gone");
        assert_class(&r, true, true);
        assert!(r.reasons[0].contains("DELETE without WHERE on users"));
        assert_class(&pg("with x as (delete from users where id = 1 returning id) select * from x"), true, false);
        assert_class(&pg("with s as (select 1) insert into t select * from s"), true, false);
        assert_class(&pg("with s as (select 1) select * from s for update"), false, false);
    }

    #[test]
    fn explain_analyze_runs_the_statement() {
        assert_class(&pg("EXPLAIN DELETE FROM users"), false, false);
        assert_class(&pg("EXPLAIN ANALYZE DELETE FROM users"), true, true);
        assert_class(&pg("explain (analyze, buffers) update t set a = 1 where id = 1"), true, false);
    }

    #[test]
    fn select_into_creates_a_table() {
        assert_class(&pg("select * into backup from users"), true, false);
    }

    #[test]
    fn unparseable_sql_falls_back_to_tokens() {
        assert_class(&pg("delete from users where @@@ nonsense ((("), true, false);
        assert_class(&pg("delete from users nonsense @@@ (("), true, true);
        assert_class(&pg("DROP FANCY THING x ~~~"), true, true);
    }

    #[test]
    fn unknown_statements_count_as_writes() {
        assert_class(&pg("frobnicate the database"), true, false);
        assert_class(&pg("call do_things()"), true, false);
    }

    #[test]
    fn dialect_specifics() {
        assert_class(&analyze(DbKind::Mysql, "DELETE FROM `users`"), true, true);
        assert_class(&analyze(DbKind::Mysql, "select 1 # drop table x"), false, false);
        assert_class(&analyze(DbKind::Mariadb, "replace into t values (1)"), true, false);
        assert_class(&analyze(DbKind::Sqlite, "PRAGMA journal_mode = wal"), true, false);
        assert_class(&analyze(DbKind::Sqlite, "PRAGMA table_info(users)"), false, false);
        assert_class(&analyze(DbKind::Sqlite, "DELETE FROM users"), true, true);
        assert_class(&analyze(DbKind::Sqlite, "create trigger t after insert on a begin delete from b; end; select 1"), true, false);
    }

    #[test]
    fn mongo_json_commands() {
        let k = DbKind::Mongodb;
        assert_class(&analyze(k, r#"{"find": "users", "filter": {}}"#), false, false);
        assert_class(&analyze(k, r#"{"insert": "users", "documents": [{"a": 1}]}"#), true, false);
        assert_class(&analyze(k, r#"{"delete": "users", "deletes": [{"q": {}, "limit": 0}]}"#), true, true);
        assert_class(&analyze(k, r#"{"delete": "users", "deletes": [{"q": {"a": 1}, "limit": 1}]}"#), true, false);
        assert_class(&analyze(k, r#"{"update": "users", "updates": [{"q": {}, "u": {"$set": {"a": 1}}, "multi": true}]}"#), true, true);
        assert_class(&analyze(k, r#"{"update": "users", "updates": [{"q": {}, "u": {"$set": {"a": 1}}}]}"#), true, false);
        assert_class(&analyze(k, r#"{"drop": "users"}"#), true, true);
        assert_class(&analyze(k, r#"{"dropDatabase": 1}"#), true, true);
        assert_class(&analyze(k, r#"{"aggregate": "u", "pipeline": [{"$match": {}}, {"$out": "copy"}]}"#), true, false);
        assert_class(&analyze(k, r#"{"aggregate": "u", "pipeline": [{"$match": {}}]}"#), false, false);
    }

    #[test]
    fn mongo_shell_commands() {
        let k = DbKind::Mongodb;
        assert_class(&analyze(k, "db.users.find({a: 1}).limit(5)"), false, false);
        assert_class(&analyze(k, "db.users.deleteMany({})"), true, true);
        assert_class(&analyze(k, "db.users.deleteMany( { } )"), true, true);
        assert_class(&analyze(k, "db.users.deleteMany({a: 1})"), true, false);
        assert_class(&analyze(k, "db.users.updateMany({}, {$set: {a: 1}})"), true, true);
        assert_class(&analyze(k, "db.users.insertOne({a: 1})"), true, false);
        assert_class(&analyze(k, "db.users.drop()"), true, true);
        assert_class(&analyze(k, "db.dropDatabase()"), true, true);
        assert_class(&analyze(k, "db.getCollection('my users').deleteMany({})"), true, true);
        assert_class(&analyze(k, "db.users.aggregate([{$match: {}}, {$merge: 'x'}])"), true, false);
        assert_class(&analyze(k, "db.users.find({note: \"db.users.drop()\"})"), false, false);
    }

    #[test]
    fn redis_commands() {
        let k = DbKind::Redis;
        assert_class(&analyze(k, "GET foo"), false, false);
        assert_class(&analyze(k, "flushall"), true, true);
        assert_class(&analyze(k, "FLUSHDB ASYNC"), true, true);
        assert_class(&analyze(k, "DEL a b"), true, false);
        assert_class(&analyze(k, "SET a \"hello world\""), true, false);
        assert_class(&analyze(k, "CONFIG SET maxmemory 1gb"), true, false);
        assert_class(&analyze(k, "CONFIG GET maxmemory"), false, false);
        assert_class(&analyze(k, "EVAL \"return 1\" 0"), true, false);
        assert_class(&analyze(k, "SORT mylist"), false, false);
        assert_class(&analyze(k, "SORT mylist STORE dest"), true, false);
        assert_class(&analyze(k, "GET a\nFLUSHALL"), true, true);
        let keys = analyze(k, "KEYS *");
        assert_class(&keys, false, false);
        assert_eq!(keys.reasons.len(), 1);
    }

    #[test]
    fn vector_unparseable_input_is_a_write() {
        assert_class(&analyze(DbKind::Qdrant, "anything"), true, false);
        assert_class(&analyze(DbKind::Qdrant, ""), false, false);
    }
}
