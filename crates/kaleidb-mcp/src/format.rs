//! Pure helpers that turn database values into compact text for LLMs.
use kaleidb_core::model::*;
use serde_json::Value;

pub const MAX_ROWS: usize = 200;
pub const MAX_BYTES: usize = 30 * 1024;
const MAX_CELL_CHARS: usize = 300;

fn truncate_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max).collect();
    out.push('…');
    out
}

/// Renders one value as a single-line markdown table cell.
pub fn render_value(v: &Value) -> String {
    let raw = match v {
        Value::Null => "NULL".to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    let cleaned = raw.replace('|', "\\|").replace("\r\n", "\\n").replace('\n', "\\n").replace('\r', "\\n");
    truncate_chars(&cleaned, MAX_CELL_CHARS)
}

pub struct TableOut {
    pub text: String,
    pub shown: usize,
    pub truncated: bool,
}

/// Markdown table capped by row count and byte size. Appends a note when truncated.
pub fn table_to_markdown(columns: &[String], rows: &[Vec<Value>], max_rows: usize, max_bytes: usize) -> TableOut {
    let mut out = String::new();
    out.push_str(&format!("| {} |\n", columns.iter().map(|c| render_value(&Value::String(c.clone()))).collect::<Vec<_>>().join(" | ")));
    out.push_str(&format!("|{}|\n", columns.iter().map(|_| " --- ").collect::<Vec<_>>().join("|")));
    let mut shown = 0;
    for row in rows.iter().take(max_rows) {
        let line = format!("| {} |\n", row.iter().map(render_value).collect::<Vec<_>>().join(" | "));
        if out.len() + line.len() > max_bytes && shown > 0 {
            break;
        }
        out.push_str(&line);
        shown += 1;
    }
    let truncated = shown < rows.len();
    if truncated {
        out.push_str(&format!("\n(showing {shown} of {} rows; output truncated. Narrow the query with WHERE/LIMIT or select fewer columns.)\n", rows.len()));
    }
    TableOut { text: out, shown, truncated }
}

pub fn format_query_result(r: &QueryResult) -> String {
    let mut out = String::new();
    if let Some(s) = &r.statement {
        out.push_str(&format!("Statement: `{}`\n", truncate_chars(&s.replace('\n', " "), 200)));
    }
    if r.columns.is_empty() {
        match r.rows_affected {
            Some(n) => out.push_str(&format!("OK. {n} row(s) affected ({} ms).\n", r.duration_ms)),
            None => out.push_str(&format!("OK ({} ms).\n", r.duration_ms)),
        }
    } else {
        let cols: Vec<String> = r.columns.iter().map(|c| c.name.clone()).collect();
        let t = table_to_markdown(&cols, &r.rows, MAX_ROWS, MAX_BYTES);
        out.push_str(&t.text);
        out.push_str(&format!("\n{} row(s) returned, {} ms.", r.rows.len(), r.duration_ms));
        if r.truncated {
            out.push_str(" The database result was cut off at the row limit; there are more rows.");
        }
        out.push('\n');
    }
    for n in &r.notices {
        out.push_str(&format!("Notice: {n}\n"));
    }
    out
}

pub fn format_results(rs: &[QueryResult]) -> String {
    if rs.is_empty() {
        return "OK (no result sets).".into();
    }
    if rs.len() == 1 {
        return format_query_result(&rs[0]);
    }
    rs.iter().enumerate().map(|(i, r)| format!("### Result {}\n{}", i + 1, format_query_result(r))).collect::<Vec<_>>().join("\n")
}

pub fn dotted(path: &[String]) -> String {
    path.join(".")
}

pub fn node_kind_str(k: NodeKind) -> String {
    serde_json::to_value(k).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default()
}

pub fn enum_str<T: serde::Serialize>(v: &T) -> String {
    serde_json::to_value(v).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default()
}

pub fn format_nodes(nodes: &[SchemaNode]) -> String {
    if nodes.is_empty() {
        return "(no objects at this level)".into();
    }
    let mut out = String::from("| name | kind | has children | path | detail |\n| --- | --- | --- | --- | --- |\n");
    for n in nodes.iter().take(MAX_ROWS * 5) {
        out.push_str(&format!(
            "| {} | {} | {} | {} | {} |\n",
            render_value(&Value::String(n.name.clone())),
            node_kind_str(n.kind),
            if n.has_children { "yes" } else { "no" },
            render_value(&serde_json::json!(n.path)),
            n.detail.as_deref().map(|d| render_value(&Value::String(d.into()))).unwrap_or_default()
        ));
    }
    if nodes.len() > MAX_ROWS * 5 {
        out.push_str(&format!("\n(showing {} of {} objects)\n", MAX_ROWS * 5, nodes.len()));
    }
    out.push_str("\nPass a node's `path` array to list_objects/describe_table to go deeper.\n");
    out
}

pub fn format_table_info(t: &TableInfo) -> String {
    let mut out = format!("### {} ({})", dotted(&t.path), node_kind_str(t.kind));
    if let Some(n) = t.row_estimate {
        out.push_str(&format!(", ~{n} rows"));
    }
    out.push('\n');
    out.push_str("\n| column | type | nullable | key | default | references | comment |\n| --- | --- | --- | --- | --- | --- | --- |\n");
    for c in &t.columns {
        let fk = c.foreign_key.as_ref().map(|f| format!("{}.{}", dotted(&f.path), f.column)).unwrap_or_default();
        out.push_str(&format!(
            "| {} | {} | {} | {} | {} | {} | {} |\n",
            render_value(&Value::String(c.name.clone())),
            render_value(&Value::String(c.data_type.clone())),
            if c.nullable { "yes" } else { "no" },
            if c.is_primary_key { "PK" } else { "" },
            c.default_value.as_deref().map(|d| render_value(&Value::String(d.into()))).unwrap_or_default(),
            fk,
            c.comment.as_deref().map(|d| render_value(&Value::String(d.into()))).unwrap_or_default(),
        ));
    }
    if !t.primary_key.is_empty() {
        out.push_str(&format!("\nPrimary key: ({})\n", t.primary_key.join(", ")));
    }
    if !t.indexes.is_empty() {
        out.push_str("\nIndexes:\n");
        for i in &t.indexes {
            out.push_str(&format!("- {}{}{} ({})\n", i.name, if i.primary { " PRIMARY" } else { "" }, if i.unique { " UNIQUE" } else { "" }, i.columns.join(", ")));
        }
    }
    if let Some(d) = &t.ddl {
        let d = if d.chars().count() > 8000 { format!("{}\n-- (truncated)", d.chars().take(8000).collect::<String>()) } else { d.clone() };
        out.push_str(&format!("\nDDL:\n```sql\n{d}\n```\n"));
    }
    out
}

/// One line per table, ER style: `schema.users (~10 rows): id int PK, org_id int -> schema.orgs.id`
pub fn format_schema_overview(tables: &[TableInfo], max_bytes: usize) -> String {
    let mut out = String::new();
    let mut shown = 0;
    for t in tables {
        let cols: Vec<String> = t
            .columns
            .iter()
            .map(|c| {
                let mut s = format!("{} {}", c.name, c.data_type);
                if c.is_primary_key {
                    s.push_str(" PK");
                } else if !c.nullable {
                    s.push_str(" NOT NULL");
                }
                if let Some(f) = &c.foreign_key {
                    s.push_str(&format!(" -> {}.{}", dotted(&f.path), f.column));
                }
                s
            })
            .collect();
        let est = t.row_estimate.map(|n| format!(" (~{n} rows)")).unwrap_or_default();
        let line = format!("- {}{}{}: {}\n", dotted(&t.path), if matches!(t.kind, NodeKind::View | NodeKind::MaterializedView) { " [view]" } else { "" }, est, cols.join(", "));
        if out.len() + line.len() > max_bytes && shown > 0 {
            break;
        }
        out.push_str(&line);
        shown += 1;
    }
    if shown == 0 {
        return "(no tables found)".into();
    }
    if shown < tables.len() {
        out.push_str(&format!("\n(showing {shown} of {} tables; pass a narrower `path` or use search_schema.)\n", tables.len()));
    }
    out
}

pub fn format_points(points: &[VectorPoint]) -> String {
    if points.is_empty() {
        return "(no results)".into();
    }
    let mut out = String::from("| id | score | payload |\n| --- | --- | --- |\n");
    for p in points.iter().take(MAX_ROWS) {
        out.push_str(&format!(
            "| {} | {} | {} |\n",
            render_value(&p.id),
            p.score.map(|s| format!("{s:.4}")).unwrap_or_default(),
            render_value(&serde_json::to_value(&p.payload).unwrap_or(Value::Null))
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn renders_values() {
        assert_eq!(render_value(&json!(null)), "NULL");
        assert_eq!(render_value(&json!(1.5)), "1.5");
        assert_eq!(render_value(&json!("a|b\nc")), "a\\|b\\nc");
        assert_eq!(render_value(&json!({"a":1})), "{\"a\":1}");
        let long = "x".repeat(1000);
        assert!(render_value(&json!(long)).chars().count() <= 301);
    }

    #[test]
    fn table_truncates_rows() {
        let rows: Vec<Vec<Value>> = (0..10).map(|i| vec![json!(i)]).collect();
        let t = table_to_markdown(&["n".into()], &rows, 3, MAX_BYTES);
        assert_eq!(t.shown, 3);
        assert!(t.truncated);
        assert!(t.text.contains("showing 3 of 10"));
        assert!(t.text.starts_with("| n |\n| --- |\n| 0 |"));
    }

    #[test]
    fn table_truncates_bytes() {
        let rows: Vec<Vec<Value>> = (0..100).map(|_| vec![json!("y".repeat(100))]).collect();
        let t = table_to_markdown(&["c".into()], &rows, 200, 1000);
        assert!(t.shown < 100 && t.shown > 0);
        assert!(t.truncated);
    }

    #[test]
    fn table_not_truncated() {
        let t = table_to_markdown(&["a".into(), "b".into()], &[vec![json!(1), json!("x")]], 200, MAX_BYTES);
        assert!(!t.truncated);
        assert!(t.text.contains("| 1 | x |"));
    }

    #[test]
    fn write_result() {
        let r = QueryResult { rows_affected: Some(3), duration_ms: 5, ..Default::default() };
        assert!(format_query_result(&r).contains("3 row(s) affected"));
    }
}
