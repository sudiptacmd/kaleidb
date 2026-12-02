//! One command per `Backend` method (src/lib/api/backend.ts). Command name = snake_case method name;
//! Tauri maps the camelCase keys in the JS args object to these snake_case parameters.
use kaleidb_core::manager::Source;
use kaleidb_core::model::*;
use kaleidb_core::{Error, Manager, Result};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::Arc;
use tauri::{AppHandle, State};
use tauri_plugin_dialog::DialogExt;

type M<'a> = State<'a, Arc<Manager>>;

// ---- Connections ----

#[tauri::command]
pub async fn list_connections(m: M<'_>) -> Result<Vec<ConnectionConfig>> {
    m.store.list_connections().await
}

#[tauri::command]
pub async fn save_connection(m: M<'_>, config: ConnectionConfig, password: Option<String>) -> Result<ConnectionConfig> {
    m.save_connection(config, password).await
}

#[tauri::command]
pub async fn delete_connection(m: M<'_>, id: String) -> Result<()> {
    m.delete_connection(&id).await
}

#[tauri::command]
pub async fn test_connection(m: M<'_>, config: ConnectionConfig, password: Option<String>) -> Result<TestResult> {
    Ok(m.test(&config, password).await)
}

#[tauri::command]
pub async fn connect(m: M<'_>, id: String) -> Result<TestResult> {
    m.connect(&id).await
}

#[tauri::command]
pub async fn disconnect(m: M<'_>, id: String) -> Result<()> {
    m.disconnect(&id).await;
    Ok(())
}

// ---- Schema ----

#[tauri::command]
pub async fn list_children(m: M<'_>, connection_id: String, path: ObjectPath) -> Result<Vec<SchemaNode>> {
    m.driver(&connection_id).await?.list_children(&path).await
}

#[tauri::command]
pub async fn describe(m: M<'_>, connection_id: String, path: ObjectPath) -> Result<TableInfo> {
    m.driver(&connection_id).await?.describe(&path).await
}

#[tauri::command]
pub async fn describe_schema(m: M<'_>, connection_id: String, path: ObjectPath) -> Result<Vec<TableInfo>> {
    m.driver(&connection_id).await?.describe_schema(&path).await
}

// ---- Data ----

#[tauri::command]
pub async fn fetch_rows(m: M<'_>, connection_id: String, path: ObjectPath, request: BrowseRequest) -> Result<BrowseResult> {
    m.driver(&connection_id).await?.fetch_rows(&path, &request).await
}

#[tauri::command]
pub async fn apply_changes(m: M<'_>, connection_id: String, path: ObjectPath, changes: Vec<RowChange>, dry_run: bool) -> Result<ApplyResult> {
    m.apply_changes(&connection_id, &path, &changes, dry_run, Source::User).await
}

#[tauri::command]
pub async fn analyze_query(m: M<'_>, connection_id: String, query: String) -> Result<SafetyReport> {
    m.analyze(&connection_id, &query).await
}

#[tauri::command]
pub async fn execute(m: M<'_>, connection_id: String, query: String, options: ExecOptions) -> Result<Vec<QueryResult>> {
    m.execute(&connection_id, &query, options, Source::User).await
}

#[tauri::command]
pub async fn cancel(m: M<'_>, query_id: String) -> Result<()> {
    m.cancel(&query_id);
    Ok(())
}

// ---- Key-value ----

#[tauri::command]
pub async fn inspect_key(m: M<'_>, connection_id: String, path: ObjectPath) -> Result<KeyInspect> {
    m.driver(&connection_id).await?.inspect_key(&path).await
}

#[derive(Serialize)]
pub struct ScanKeysResult {
    keys: Vec<SchemaNode>,
    cursor: String,
}

#[tauri::command]
pub async fn scan_keys(m: M<'_>, connection_id: String, db: String, pattern: String, cursor: String, count: u64) -> Result<ScanKeysResult> {
    let (keys, cursor) = m.driver(&connection_id).await?.scan_keys(&db, &pattern, &cursor, count).await?;
    Ok(ScanKeysResult { keys, cursor })
}

#[tauri::command]
pub async fn set_key(m: M<'_>, connection_id: String, path: ObjectPath, value: KeyInspect) -> Result<()> {
    m.ensure_writable(&connection_id).await?;
    m.driver(&connection_id).await?.set_key(&path, &value).await
}

#[tauri::command]
pub async fn delete_key(m: M<'_>, connection_id: String, path: ObjectPath) -> Result<()> {
    m.ensure_writable(&connection_id).await?;
    m.driver(&connection_id).await?.delete_key(&path).await
}

// ---- Vector ----

#[tauri::command]
pub async fn vector_info(m: M<'_>, connection_id: String, path: ObjectPath) -> Result<VectorCollectionInfo> {
    m.driver(&connection_id).await?.vector_info(&path).await
}

#[tauri::command]
pub async fn vector_sample(m: M<'_>, connection_id: String, path: ObjectPath, limit: u64, with_vectors: bool) -> Result<Vec<VectorPoint>> {
    m.driver(&connection_id).await?.vector_sample(&path, limit, with_vectors).await
}

#[tauri::command]
pub async fn vector_search(m: M<'_>, connection_id: String, path: ObjectPath, request: VectorSearchRequest) -> Result<Vec<VectorPoint>> {
    m.driver(&connection_id).await?.vector_search(&path, &request).await
}

// ---- History and saved queries ----

#[tauri::command]
pub async fn list_history(m: M<'_>, connection_id: Option<String>, search: Option<String>, limit: u32) -> Result<Vec<HistoryEntry>> {
    m.store.list_history(connection_id.as_deref(), search.as_deref(), limit).await
}

#[tauri::command]
pub async fn clear_history(m: M<'_>, connection_id: Option<String>) -> Result<()> {
    m.store.clear_history(connection_id.as_deref()).await
}

#[tauri::command]
pub async fn list_saved(m: M<'_>) -> Result<Vec<SavedQuery>> {
    m.store.list_saved().await
}

#[tauri::command]
pub async fn save_query(m: M<'_>, query: SavedQuery) -> Result<SavedQuery> {
    m.store.save_query(&query).await?;
    Ok(query)
}

#[tauri::command]
pub async fn delete_saved(m: M<'_>, id: String) -> Result<()> {
    m.store.delete_saved(&id).await
}

// ---- Workbooks ----

#[tauri::command]
pub async fn list_workbooks(m: M<'_>) -> Result<Vec<Workbook>> {
    m.store.list_workbooks().await
}

#[tauri::command]
pub async fn save_workbook(m: M<'_>, workbook: Workbook) -> Result<Workbook> {
    m.store.save_workbook(&workbook).await?;
    Ok(workbook)
}

#[tauri::command]
pub async fn delete_workbook(m: M<'_>, id: String) -> Result<()> {
    m.store.delete_workbook(&id).await
}

// ---- MCP ----

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpStatus {
    command: String,
    args: Vec<String>,
    config_snippet: String,
}

/// Path of the bundled `kaleidb-mcp` sidecar (tauri `externalBin`), which the bundlers place next to the
/// app executable: /usr/bin (deb/rpm), Contents/MacOS (macOS), the install dir (Windows). In dev
/// (`tauri dev`) the exe lives in target/debug beside the workspace's kaleidb-mcp build, so the same lookup works.
fn mcp_binary() -> PathBuf {
    let name = if cfg!(windows) { "kaleidb-mcp.exe" } else { "kaleidb-mcp" };
    let beside = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join(name)))
        .unwrap_or_else(|| PathBuf::from(name));
    // An AppImage runs from a temporary mount that disappears on exit, which would break an MCP client
    // config. Keep a stable copy in the data dir instead.
    if std::env::var_os("APPIMAGE").is_some() && beside.is_file() {
        let stable = kaleidb_core::Store::default_dir().join("bin").join(name);
        let fresh = match (std::fs::metadata(&beside), std::fs::metadata(&stable)) {
            (Ok(a), Ok(b)) => a.len() != b.len(),
            _ => true,
        };
        if !fresh || stable.parent().is_some_and(|d| std::fs::create_dir_all(d).is_ok()) && std::fs::copy(&beside, &stable).is_ok() {
            return stable;
        }
    }
    beside
}

#[tauri::command]
pub async fn mcp_status() -> Result<McpStatus> {
    let command = mcp_binary().to_string_lossy().into_owned();
    let snippet = serde_json::json!({ "mcpServers": { "kaleidb": { "command": command, "args": [] } } });
    Ok(McpStatus {
        command,
        args: vec![],
        config_snippet: serde_json::to_string_pretty(&snippet)?,
    })
}

#[tauri::command]
pub async fn list_approvals(m: M<'_>) -> Result<Vec<PendingApproval>> {
    m.store.list_approvals().await
}

#[tauri::command]
pub async fn resolve_approval(m: M<'_>, id: String, approve: bool) -> Result<()> {
    m.store.resolve_approval(&id, approve).await
}

// ---- Files ----

fn internal(e: impl std::fmt::Display) -> Error {
    Error::Internal(e.to_string())
}

#[derive(Serialize)]
pub struct OpenedFile {
    name: String,
    contents: String,
}

/// Returns the saved path, or null when the user cancelled.
#[tauri::command]
pub async fn save_file(app: AppHandle, suggested_name: String, contents: String) -> Result<Option<String>> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog().file().set_file_name(suggested_name).save_file(move |p| {
        let _ = tx.send(p);
    });
    let Some(picked) = rx.await.map_err(internal)? else { return Ok(None) };
    let path = picked.into_path().map_err(internal)?;
    tokio::fs::write(&path, contents).await.map_err(|e| Error::Internal(format!("Can't write {}: {e}", path.display())))?;
    Ok(Some(path.to_string_lossy().into_owned()))
}

/// Returns the picked file's name and text, or null when the user cancelled.
#[tauri::command]
pub async fn open_file(app: AppHandle, extensions: Vec<String>) -> Result<Option<OpenedFile>> {
    let exts: Vec<String> = extensions.iter().map(|e| e.trim_start_matches("*.").trim_start_matches('.').to_string()).collect();
    let ext_refs: Vec<&str> = exts.iter().map(String::as_str).collect();
    let (tx, rx) = tokio::sync::oneshot::channel();
    let mut dlg = app.dialog().file();
    if !ext_refs.is_empty() {
        dlg = dlg.add_filter("Supported files", &ext_refs);
    }
    dlg.pick_file(move |p| {
        let _ = tx.send(p);
    });
    let Some(picked) = rx.await.map_err(internal)? else { return Ok(None) };
    let path = picked.into_path().map_err(internal)?;
    let contents = tokio::fs::read_to_string(&path).await.map_err(|e| Error::Internal(format!("Can't read {}: {e}", path.display())))?;
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    Ok(Some(OpenedFile { name, contents }))
}
