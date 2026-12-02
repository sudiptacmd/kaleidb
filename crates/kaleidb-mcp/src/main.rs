//! kaleidb-mcp: stdio MCP server exposing Kaleidb connections to AI agents.
//! stdout carries the protocol only; all logging goes to stderr.
mod format;
mod tools;

use clap::Parser;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tools::{Ctx, Opts};

const SUPPORTED: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

#[derive(Parser, Debug)]
#[command(name = "kaleidb-mcp", version, about = "MCP server that lets AI agents explore and edit your Kaleidb connections")]
struct Args {
    /// Kaleidb data directory (default: the platform data dir or $KALEIDB_HOME)
    #[arg(long)]
    home: Option<PathBuf>,
    /// Restrict the agent to a single connection (id or name)
    #[arg(long)]
    connection: Option<String>,
    /// Force read-only for every connection
    #[arg(long)]
    read_only: bool,
}

pub fn negotiate_version(requested: Option<&str>) -> &'static str {
    match requested {
        Some(r) => SUPPORTED.iter().copied().find(|v| *v == r).unwrap_or(SUPPORTED[0]),
        None => SUPPORTED[0],
    }
}

fn ok(id: Value, result: Value) -> Value {
    json!({"jsonrpc":"2.0","id":id,"result":result})
}
fn rpc_err(id: Value, code: i64, msg: impl Into<String>) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":msg.into()}})
}
fn text_result(r: Result<String, String>) -> Value {
    match r {
        Ok(t) => json!({"content":[{"type":"text","text":t}],"isError":false}),
        Err(e) => json!({"content":[{"type":"text","text":e}],"isError":true}),
    }
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Some(v) = std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok()) {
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

/// `kaleidb://{connection}/schema` -> connection
pub fn parse_schema_uri(uri: &str) -> Option<String> {
    let rest = uri.strip_prefix("kaleidb://")?;
    let conn = rest.strip_suffix("/schema")?;
    if conn.is_empty() { None } else { Some(percent_decode(conn)) }
}

fn encode_segment(s: &str) -> String {
    s.chars().map(|c| if c.is_ascii_alphanumeric() || "-_.~".contains(c) { c.to_string() } else { c.to_string().bytes().map(|b| format!("%{b:02X}")).collect() }).collect()
}

async fn handle(ctx: &Ctx, method: &str, params: Value) -> Result<Value, (i64, String)> {
    match method {
        "initialize" => {
            let v = negotiate_version(params["protocolVersion"].as_str());
            ctx.set_client(params["clientInfo"]["name"].as_str().map(String::from));
            Ok(json!({
                "protocolVersion": v,
                "capabilities": {"tools": {}, "resources": {}},
                "serverInfo": {"name": "kaleidb", "version": env!("CARGO_PKG_VERSION")},
                "instructions": "Kaleidb gives you access to the user's databases. Start with list_connections, then describe_schema or search_schema before writing queries. Use run_query for reads and execute_write for changes (the user may need to approve writes in the Kaleidb app)."
            }))
        }
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({"tools": tools::tool_defs()})),
        "tools/call" => {
            let name = params["name"].as_str().ok_or((-32602, "missing tool name".to_string()))?.to_string();
            let args = match params.get("arguments") {
                Some(Value::Null) | None => json!({}),
                Some(a) => a.clone(),
            };
            Ok(text_result(ctx.call(&name, args).await))
        }
        "resources/list" => {
            let mut res = vec![json!({"uri":"kaleidb://connections","name":"connections","description":"Database connections available to AI agents","mimeType":"text/markdown"})];
            if let Ok(list) = ctx.visible().await {
                for c in list {
                    res.push(json!({"uri": format!("kaleidb://{}/schema", encode_segment(&c.name)), "name": format!("{} schema", c.name), "description": format!("Schema overview of {}", c.name), "mimeType":"text/markdown"}));
                }
            }
            Ok(json!({"resources": res}))
        }
        "resources/templates/list" => Ok(json!({"resourceTemplates":[{"uriTemplate":"kaleidb://{connection}/schema","name":"connection-schema","description":"Text overview of every table, column and foreign key of a connection","mimeType":"text/markdown"}]})),
        "resources/read" => {
            let uri = params["uri"].as_str().ok_or((-32602, "missing uri".to_string()))?;
            let text = if uri == "kaleidb://connections" {
                ctx.call("list_connections", json!({})).await
            } else if let Some(c) = parse_schema_uri(uri) {
                ctx.schema_text(&c).await
            } else {
                return Err((-32002, format!("Unknown resource {uri}")));
            };
            match text {
                Ok(t) => Ok(json!({"contents":[{"uri":uri,"mimeType":"text/markdown","text":t}]})),
                Err(e) => Err((-32603, e)),
            }
        }
        _ => Err((-32601, format!("Method not found: {method}"))),
    }
}

#[tokio::main]
async fn main() {
    let args = Args::parse();
    let ctx = Arc::new(Ctx::new(Opts { home: args.home, connection: args.connection, read_only: args.read_only }));
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    let writer = tokio::spawn(async move {
        let mut out = tokio::io::stdout();
        while let Some(line) = rx.recv().await {
            if out.write_all(line.as_bytes()).await.is_err() || out.write_all(b"\n").await.is_err() || out.flush().await.is_err() {
                break;
            }
        }
    });
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        if line.trim().is_empty() {
            continue;
        }
        let msg: Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(e) => {
                let _ = tx.send(rpc_err(Value::Null, -32700, format!("Parse error: {e}")).to_string());
                continue;
            }
        };
        let id = msg.get("id").cloned();
        let Some(method) = msg["method"].as_str().map(String::from) else { continue }; // responses from client: ignore
        let Some(id) = id else { continue }; // notifications need no reply
        let params = msg.get("params").cloned().unwrap_or(json!({}));
        let (ctx, tx) = (ctx.clone(), tx.clone());
        tokio::spawn(async move {
            // Run in a nested task so a panic becomes an error response instead of silence.
            let c2 = ctx.clone();
            let m2 = method.clone();
            let res = tokio::spawn(async move { handle(&c2, &m2, params).await }).await;
            let reply = match res {
                Ok(Ok(v)) => ok(id, v),
                Ok(Err((code, m))) => rpc_err(id, code, m),
                Err(_) if method == "tools/call" => ok(id, text_result(Err("Internal error: the tool crashed. Check kaleidb-mcp's stderr.".into()))),
                Err(_) => rpc_err(id, -32603, "Internal error"),
            };
            let _ = tx.send(reply.to_string());
        });
    }
    // stdin closed: let pending replies drain briefly, then exit.
    drop(tx);
    let _ = tokio::time::timeout(std::time::Duration::from_secs(2), writer).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_negotiation() {
        assert_eq!(negotiate_version(Some("2024-11-05")), "2024-11-05");
        assert_eq!(negotiate_version(Some("2099-01-01")), SUPPORTED[0]);
        assert_eq!(negotiate_version(None), SUPPORTED[0]);
    }

    #[test]
    fn schema_uri() {
        assert_eq!(parse_schema_uri("kaleidb://My%20DB/schema").as_deref(), Some("My DB"));
        assert_eq!(parse_schema_uri("kaleidb://connections"), None);
        assert_eq!(encode_segment("My DB"), "My%20DB");
    }
}
