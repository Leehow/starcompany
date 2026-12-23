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
        "rules/world_pack.lua",
        "events/catalog.lua",
        "ai/utility_ai.lua",
        "ai/npc_companies.lua",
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

#[test]
fn ship_company_full_loop_manufacture_contract_delivery_and_rd_reward() {
    let root = repo_root();
    let app = AppService::new_in_memory(root.join("data"), root.join("scripts")).unwrap();

    let created = app
        .dispatch(
            "saves.new",
            json!({ "preset_id": "omni_star_corp", "world_pack_id": "frontier_trade" }),
        )
        .unwrap();
    let sid = created["state"]["save_id"].as_str().unwrap().to_string();

    // 1. Layer 0 -> Layer 1 manufacturing: produce composites.
    let after_l1 = app
        .dispatch(
            "game.act",
            json!({
                "save_id": sid,
                "action": { "type": "produce_industrial_good", "good_id": "composites", "quantity": 5 }
            }),
        )
        .unwrap();
    assert!(after_l1["state"]["ship_company"]["industrial_goods"]["composites"].as_f64().unwrap() >= 21.0);

    // 2. Layer 1 -> Layer 2 manufacturing: produce chemical thruster with standard process.
    let after_l2 = app
        .dispatch(
            "game.act",
            json!({
                "save_id": sid,
                "action": { "type": "produce_ship_part", "part_id": "thruster_chem", "process_id": "proc_standard", "quantity": 2 }
            }),
        )
        .unwrap();
    assert_eq!(
        after_l2["state"]["ship_company"]["parts_inventory"]["thruster_chem@proc_standard"],
        2
    );

    // 3. Accept a mining contract and start multi-stage shipyard build using starter miner blueprint.
    let mining_cid = after_l2["state"]["ship_company"]["contracts_available"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["role"] == "mining")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();

    app.dispatch(
        "game.act",
        json!({
            "save_id": sid,
            "action": { "type": "accept_contract", "contract_id": mining_cid }
        }),
    )
    .unwrap();

    let started = app
        .dispatch(
            "game.act",
            json!({
                "save_id": sid,
                "action": {
                    "type": "start_shipyard_build",
                    "blueprint_id": "bp_starter_miner",
                    "contract_id": mining_cid,
                    "auto_procure": true
                }
            }),
        )
        .unwrap();
    assert_eq!(
        started["state"]["ship_company"]["shipyard_builds"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    // 4. Advance 4 months so multi-stage shipyard finishes & delivers the ship.
    let delivered = app
        .dispatch(
            "game.act",
            json!({ "save_id": sid, "action": { "type": "advance", "months": 4 } }),
        )
        .unwrap();
    assert!(delivered["state"]["ship_company"]["shipyard_builds"]
        .as_array()
        .unwrap()
        .is_empty());
    assert_eq!(
        delivered["state"]["ship_company"]["deliveries"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    // Delivery grants stored engineering R&D points & faction reputation.
    assert!(
        delivered["state"]["rd"]["stored_points"]["engineering"]
            .as_f64()
            .unwrap()
            > 0.0
    );
    assert!(
        delivered["state"]["ship_company"]["factions"]["mining_guild"]["reputation"]
            .as_i64()
            .unwrap()
            > 10
    );
}

#[test]
fn world_pack_switch_changes_acceptance_via_rpc() {
    let root = repo_root();
    let app = AppService::new_in_memory(root.join("data"), root.join("scripts")).unwrap();

    let created = app
        .dispatch(
            "saves.new",
            json!({ "preset_id": "omni_star_corp", "world_pack_id": "frontier_trade" }),
        )
        .unwrap();
    let sid = created["state"]["save_id"].as_str().unwrap().to_string();
    let freighter = created["state"]["ship_company"]["blueprints"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["id"] == "bp_starter_freighter")
        .unwrap()
        .clone();

    // Evaluate under frontier_trade -> transport contract passes.
    let frontier_cid = created["state"]["ship_company"]["contracts_available"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["role"] == "transport")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let eval1 = app
        .dispatch(
            "ship.evaluate",
            json!({ "save_id": sid, "blueprint": freighter }),
        )
        .unwrap();
    assert_eq!(eval1["contract_checks"][&frontier_cid]["passed"], true);

    // Switch to iron_bastion -> same light freighter fails armor acceptance check.
    let switched = app
        .dispatch(
            "game.act",
            json!({ "save_id": sid, "action": { "type": "switch_world_pack", "world_pack_id": "iron_bastion" } }),
        )
        .unwrap();
    let bastion_cid = switched["state"]["ship_company"]["contracts_available"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["role"] == "transport")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let eval2 = app
        .dispatch(
            "ship.evaluate",
            json!({ "save_id": sid, "blueprint": freighter }),
        )
        .unwrap();
    assert_eq!(eval2["contract_checks"][&bastion_cid]["passed"], false);
}

#[test]
fn headless_ten_year_npc_economy_stability_and_strategy_divergence() {
    let root = repo_root();
    let app = AppService::new_in_memory(root.join("data"), root.join("scripts")).unwrap();

    for pack in ["frontier_trade", "iron_bastion"] {
        let bench = app
            .dispatch(
                "sim.headless_benchmark",
                json!({ "world_pack_id": pack, "months": 120 }),
            )
            .unwrap();
        assert_eq!(bench["months_simulated"], 120);
        assert_eq!(bench["final_date"], "2210.01.01");

        // 1. Price index stays bounded & finite across 10 full years (no hyperinflation / collapse).
        let min_idx = bench["price_index_range"]["min"].as_f64().unwrap();
        let max_idx = bench["price_index_range"]["max"].as_f64().unwrap();
        assert!(min_idx.is_finite() && max_idx.is_finite());
        assert!(min_idx >= 0.65 && max_idx <= 1.85, "pack={pack} range=[{min_idx}, {max_idx}]");

        let npcs = bench["npc_companies"].as_array().unwrap();
        assert_eq!(npcs.len(), 3);
        let budget = npcs.iter().find(|n| n["strategy"] == "mass_budget").unwrap();
        let defense = npcs.iter().find(|n| n["strategy"] == "heavy_defense").unwrap();
        let rd = npcs.iter().find(|n| n["strategy"] == "rd_patent").unwrap();

        for npc in npcs {
            let cash = npc["cash"].as_f64().unwrap();
            let nw = npc["net_worth"].as_f64().unwrap();
            assert!(cash.is_finite() && cash > 0.0, "NPC cash invalid: {npc}");
            assert!(nw.is_finite() && nw > 500.0, "NPC net worth collapsed: {npc}");
            assert!(npc["total_deliveries"].as_u64().unwrap() >= 25);
        }

        // 2. Verify clear strategic divergence across the 3 company archetypes:
        // - Mass budget focuses on civil (mining + transport) deliveries and expands shipyard capacity.
        let budget_civil = budget["deliveries_by_role"]["mining"].as_u64().unwrap()
            + budget["deliveries_by_role"]["transport"].as_u64().unwrap();
        let budget_war = budget["deliveries_by_role"]["warship"].as_u64().unwrap();
        assert!(budget_civil > budget_war, "mass_budget should focus on civil hulls");

        // - Heavy defense dominates warship deliveries.
        let def_war = defense["deliveries_by_role"]["warship"].as_u64().unwrap();
        assert!(def_war > budget_war, "heavy_defense should out-deliver mass_budget in warships");

        // - R&D patent innovator owns >= 2 patents and earns real licensing royalties from peers.
        assert!(rd["patents_owned"].as_u64().unwrap() >= 2, "rd_patent should file >= 2 patents: {rd}");
        assert!(
            rd["royalty_income_total"].as_f64().unwrap() > 200.0,
            "rd_patent should earn substantial licensing royalties over 10 years: {rd}"
        );

        println!(
            "[10Y Benchmark · {pack}] price_index=[{min_idx:.2}x..{max_idx:.2}x] | budget(NW={:.0}, deliv={}, cap={}) | defense(NW={:.0}, war={}) | rd_patent(NW={:.0}, patents={}, royalties={:.0})",
            budget["net_worth"].as_f64().unwrap(),
            budget["total_deliveries"].as_u64().unwrap(),
            budget["shipyard_capacity"].as_u64().unwrap(),
            defense["net_worth"].as_f64().unwrap(),
            def_war,
            rd["net_worth"].as_f64().unwrap(),
            rd["patents_owned"].as_u64().unwrap(),
            rd["royalty_income_total"].as_f64().unwrap(),
        );
    }
}
