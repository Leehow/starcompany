//! Tauri 2 desktop entrypoint delegating all frontend calls straight into `sc-app`.

use std::path::PathBuf;
use std::sync::Arc;

use sc_app::{AppConfig, AppService};
use serde_json::{json, Value};
use tauri::{Manager, State};

#[tauri::command]
fn dispatch(
    app: State<'_, Arc<AppService>>,
    method: String,
    params: Option<Value>,
) -> Result<Value, Value> {
    app.dispatch(&method, params.unwrap_or_else(|| json!({})))
        .map_err(|err| {
            json!({
                "code": err.code(),
                "message": err.to_string(),
            })
        })
}

fn resolve_config(handle: &tauri::AppHandle) -> AppConfig {
    // In dev mode, read directly from workspace root so Lua hot-reload works seamlessly.
    let dev_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    if dev_root.join("data").is_dir() && dev_root.join("scripts").is_dir() {
        let mut cfg = AppConfig::from_root(&dev_root);
        if let Ok(app_data) = handle.path().app_data_dir() {
            cfg.db_path = app_data.join("starcompany.sqlite");
        }
        return cfg;
    }

    // In packaged desktop builds, load bundled resources + writable app data SQLite.
    let resource_dir = handle
        .path()
        .resource_dir()
        .unwrap_or_else(|_| PathBuf::from("."));
    let data_dir = handle
        .path()
        .app_data_dir()
        .unwrap_or_else(|_| PathBuf::from("./local"));
    AppConfig {
        data_dir: resource_dir.join("data"),
        scripts_dir: resource_dir.join("scripts"),
        db_path: data_dir.join("starcompany.sqlite"),
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let cfg = resolve_config(app.handle());
            let service = Arc::new(AppService::new(cfg)?);
            app.manage(service);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![dispatch])
        .run(tauri::generate_context!())
        .expect("运行 StarCompany Tauri 2 桌面端失败");
}
