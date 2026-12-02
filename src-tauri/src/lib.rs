mod commands;

use kaleidb_core::{Manager, Store};
use tauri::Manager as _;

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .setup(|app| {
            let manager = tauri::async_runtime::block_on(async {
                let store = Store::open(Store::default_dir()).await?;
                Manager::open(store).await
            })?;
            app.manage(manager);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_connections,
            commands::save_connection,
            commands::delete_connection,
            commands::test_connection,
            commands::connect,
            commands::disconnect,
            commands::list_children,
            commands::describe,
            commands::describe_schema,
            commands::fetch_rows,
            commands::apply_changes,
            commands::analyze_query,
            commands::execute,
            commands::cancel,
            commands::inspect_key,
            commands::scan_keys,
            commands::set_key,
            commands::delete_key,
            commands::vector_info,
            commands::vector_sample,
            commands::vector_search,
            commands::list_history,
            commands::clear_history,
            commands::list_saved,
            commands::save_query,
            commands::delete_saved,
            commands::list_workbooks,
            commands::save_workbook,
            commands::delete_workbook,
            commands::mcp_status,
            commands::list_approvals,
            commands::resolve_approval,
            commands::save_file,
            commands::open_file,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Kaleidb");
}
