use std::fs;
use std::path::Path;

use sc_app::{AppConfig, AppService};
use serde_json::json;
use tempfile::TempDir;

fn repo_root() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn end_to_end_rust_lua_sqlite_and_traditional_ai() {
    let root = repo_root();
    let app = AppService::new_in_memory(root.join("data"), root.join("scripts"))
        .expect("app should boot with real data and Lua scripts");

    // 1. System info & catalog check.
    let info = app.dispatch("system.info", json!({})).unwrap();
    assert_eq!(info["app"], "StarCompany");
    assert_eq!(info["scripts"]["revision"], 1);

    // 2. Create a new company save.
    let created = app
        .dispatch("saves.new", json!({ "preset_id": "dawn_frontier_labs" }))
        .unwrap();
    let sid = created["state"]["save_id"].as_str().unwrap().to_string();
    assert_eq!(created["state"]["company_name"], "黎明前沿研究院");
    assert_eq!(created["state"]["rd"]["team_capacity"], 3);

    // 3. Preview traditional Lua AI decision without mutating state.
    let preview = app
        .dispatch(
            "ai.preview",
            json!({ "save_id": sid, "profile": "rd_rush" }),
        )
        .unwrap();
    assert!(!preview["decision"]["top_candidates"].as_array().unwrap().is_empty());

    // 4. Create immutable manual checkpoint & verify auto-fork on mutation.
    let snap = app
        .dispatch("saves.checkpoint", json!({ "save_id": sid }))
        .unwrap();
    let snap_id = snap["snapshot"]["save_id"].as_str().unwrap().to_string();
    assert_ne!(snap_id, sid);

    let forked = app
        .dispatch(
            "game.act",
            json!({
                "save_id": snap_id,
                "action": { "type": "start_rd_project", "project_id": "rd_matrix_organization", "teams": 2 }
            }),
        )
        .unwrap();
    let child_id = forked["state"]["save_id"].as_str().unwrap().to_string();
    assert_ne!(child_id, snap_id);
    assert_eq!(forked["state"]["save_kind"], "active");

    // Snapshot itself remains untouched.
    let snap_loaded = app
        .dispatch("saves.load", json!({ "save_id": snap_id }))
        .unwrap();
    assert!(snap_loaded["state"]["rd"]["active"].as_array().unwrap().is_empty());

    // 5. Run traditional AI autopilot for 18 months (auto-resolving events).
    let run = app
        .dispatch(
            "ai.run",
            json!({
                "save_id": child_id,
                "months": 18,
                "profile": "rd_rush",
                "auto_resolve_events": true
            }),
        )
        .unwrap();
    assert_eq!(run["months_simulated"], 18);
    assert_eq!(run["state"]["date"], "2201.07.01");

    // Month 6 corporate board review should have been triggered & resolved via Lua.
    let flags = run["state"]["events"]["flags"].as_array().unwrap();
    assert!(flags.iter().any(|f| f == "event_first_board_review"));

    // Ledgers & AI decision traces should be persisted in SQLite.
    let ledgers = app
        .dispatch("game.ledgers", json!({ "save_id": child_id, "limit": 30 }))
        .unwrap();
    assert_eq!(ledgers["ledgers"].as_array().unwrap().len(), 18);

    let ai_logs = app
        .dispatch("ai.decisions", json!({ "save_id": child_id, "limit": 30 }))
        .unwrap();
    assert!(ai_logs["decisions"].as_array().unwrap().len() >= 18);
}

#[test]
fn lua_hot_reload_preserves_old_vm_on_syntax_error() {
    let tmp = TempDir::new().unwrap();
    let root = repo_root();

    // Copy scripts into temp dir to test hot reload + rollback safely.
    let dst_scripts = tmp.path().join("scripts");
    fs::create_dir_all(dst_scripts.join("rules")).unwrap();
    fs::create_dir_all(dst_scripts.join("events")).unwrap();
    fs::create_dir_all(dst_scripts.join("ai")).unwrap();
    for rel in [
        "main.lua",
        "rules/economy.lua",
        "events/catalog.lua",
        "ai/utility_ai.lua",
    ] {
        fs::copy(root.join("scripts").join(rel), dst_scripts.join(rel)).unwrap();
    }

    let cfg = AppConfig {
        data_dir: root.join("data"),
        scripts_dir: dst_scripts.clone(),
        db_path: tmp.path().join("test.sqlite"),
    };
    let app = AppService::new(cfg).unwrap();
    let ok = app.dispatch("system.reload_scripts", json!({})).unwrap();
    assert_eq!(ok["scripts"]["revision"], 2);

    // Introduce broken Lua syntax and verify reload fails safely without killing VM.
    fs::write(dst_scripts.join("rules/economy.lua"), "this is not valid lua (((").unwrap();
    assert!(app.dispatch("system.reload_scripts", json!({})).is_err());

    // Old VM is still alive and able to create/run games.
    let created = app
        .dispatch("saves.new", json!({ "preset_id": "omni_star_corp" }))
        .unwrap();
    assert_eq!(created["state"]["date"], "2200.01.01");
}
