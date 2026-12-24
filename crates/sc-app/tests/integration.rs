use std::fs;

use sc_app::{AppConfig, AppService};
use serde_json::json;
use tempfile::TempDir;

fn repo_root() -> std::path::PathBuf {
    std::env::var_os("CARGO_MANIFEST_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")))
        .join("../..")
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

    // 1. Layer 0 -> Layer 1 manufacturing: enqueue composites onto daily factory machine queue.
    let queued_l1 = app
        .dispatch(
            "game.act",
            json!({
                "save_id": sid,
                "action": { "type": "produce_industrial_good", "good_id": "composites", "quantity": 5 }
            }),
        )
        .unwrap();
    assert_eq!(
        queued_l1["state"]["ship_company"]["factory_queue"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    // Advance 8 days so composites batch finishes daily machining and enters inventory.
    let after_l1 = app
        .dispatch(
            "game.act",
            json!({ "save_id": sid, "action": { "type": "advance_days", "days": 8 } }),
        )
        .unwrap();
    assert!(after_l1["state"]["ship_company"]["factory_queue"]
        .as_array()
        .unwrap()
        .is_empty());
    assert!(after_l1["state"]["ship_company"]["industrial_goods"]["composites"].as_f64().unwrap() >= 21.0);

    // 2. Layer 1 -> Layer 2 manufacturing: enqueue chemical thrusters and complete via daily ticks.
    let queued_l2 = app
        .dispatch(
            "game.act",
            json!({
                "save_id": sid,
                "action": { "type": "produce_ship_part", "part_id": "thruster_chem", "process_id": "proc_standard", "quantity": 2 }
            }),
        )
        .unwrap();
    assert_eq!(
        queued_l2["state"]["ship_company"]["factory_queue"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let after_l2 = app
        .dispatch(
            "game.act",
            json!({ "save_id": sid, "action": { "type": "advance_days", "days": 10 } }),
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

#[test]
fn ship_company_ledger_stages_diversity_and_early_patents() {
    let root = repo_root();
    let app = AppService::new_in_memory(root.join("data"), root.join("scripts")).unwrap();

    let created = app
        .dispatch(
            "saves.new",
            json!({ "preset_id": "omni_star_corp", "world_pack_id": "frontier_trade" }),
        )
        .unwrap();
    let sid = created["state"]["save_id"].as_str().unwrap().to_string();

    // 1. Contract pool diversity: 6 distinct open contracts with unique archetypes covering all 3 roles.
    let open = created["state"]["ship_company"]["contracts_available"]
        .as_array()
        .unwrap();
    assert_eq!(open.len(), 6);
    let archetypes: std::collections::BTreeSet<&str> = open
        .iter()
        .map(|c| c["archetype"].as_str().unwrap())
        .collect();
    assert_eq!(archetypes.len(), 6, "initial 6 contracts should have 6 distinct archetypes");

    // 2. Turn-1 Workshop Utility Patent: unlock imp_thermal_coating immediately on Month 0!
    let miner_bp = created["state"]["ship_company"]["blueprints"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["id"] == "bp_starter_miner")
        .unwrap()
        .clone();
    let eval_before = app
        .dispatch(
            "ship.evaluate",
            json!({ "save_id": sid, "blueprint": miner_bp }),
        )
        .unwrap();
    let diss_before = eval_before["report"]["heat_dissipation"].as_f64().unwrap();

    let unlocked = app
        .dispatch(
            "game.act",
            json!({
                "save_id": sid,
                "action": { "type": "unlock_workshop_improvement", "improvement_id": "imp_thermal_coating" }
            }),
        )
        .unwrap();
    let pat_id = unlocked["state"]["ship_company"]["patents"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();

    let eval_after = app
        .dispatch(
            "ship.evaluate",
            json!({ "save_id": sid, "blueprint": miner_bp }),
        )
        .unwrap();
    let diss_after = eval_after["report"]["heat_dissipation"].as_f64().unwrap();
    assert!(
        diss_after > diss_before + 5.0,
        "thermal coating utility patent should boost dissipation immediately: {diss_before} -> {diss_after}"
    );

    // Promote the Turn-1 utility patent to sign a second NPC licensee.
    let promoted = app
        .dispatch(
            "game.act",
            json!({
                "save_id": sid,
                "action": { "type": "promote_patent", "patent_id": pat_id }
            }),
        )
        .unwrap();
    assert!(
        promoted["state"]["ship_company"]["patents"][0]["licensees"]
            .as_array()
            .unwrap()
            .len()
            >= 2
    );

    // 3. Preview stock breakdown == exact cash spent when starting shipyard build.
    let std_mining = open
        .iter()
        .find(|c| c["archetype"] == "mining_standard")
        .unwrap();
    let cid = std_mining["id"].as_str().unwrap().to_string();
    let expected_reward = std_mining["reward_trade"].as_f64().unwrap();

    app.dispatch(
        "game.act",
        json!({ "save_id": sid, "action": { "type": "accept_contract", "contract_id": cid } }),
    )
    .unwrap();
    let preview = app
        .dispatch(
            "ship.evaluate",
            json!({ "save_id": sid, "blueprint": miner_bp }),
        )
        .unwrap();
    let preview_cash = preview["stock_breakdown"]["cash_to_spend"].as_f64().unwrap();
    let preview_bom = preview["stock_breakdown"]["total_bom_value"].as_f64().unwrap();
    let preview_stock = preview["stock_breakdown"]["stock_value_used"].as_f64().unwrap();
    assert!((preview_bom - (preview_stock + preview_cash)).abs() < 0.02);

    let trade_before_build = app
        .dispatch("saves.load", json!({ "save_id": sid }))
        .unwrap()["state"]["resources"]["trade"]
        .as_f64()
        .unwrap();
    let started = app
        .dispatch(
            "game.act",
            json!({
                "save_id": sid,
                "action": {
                    "type": "start_shipyard_build",
                    "blueprint_id": "bp_starter_miner",
                    "contract_id": cid,
                    "auto_procure": true
                }
            }),
        )
        .unwrap();
    let trade_after_build = started["state"]["resources"]["trade"].as_f64().unwrap();
    assert!(
        ((trade_before_build - trade_after_build) - preview_cash).abs() < 0.02,
        "actual cash deducted must match preview_build_cost exactly"
    );
    assert_eq!(started["state"]["ship_company"]["shipyard_builds"][0]["stage_index"], 0);

    // 4. Verify visible 4-stage build progression across Months 1, 2, 3 and Delivery on Month 4!
    let mut seen_stages = vec![0_u64];
    for m in 1..=3 {
        let step = app
            .dispatch(
                "game.act",
                json!({ "save_id": sid, "action": { "type": "advance", "months": 1 } }),
            )
            .unwrap();
        let builds = step["state"]["ship_company"]["shipyard_builds"]
            .as_array()
            .unwrap();
        assert_eq!(builds.len(), 1, "miner should still be building at month {m}");
        let stage = builds[0]["stage_index"].as_u64().unwrap();
        seen_stages.push(stage);
    }
    assert_eq!(seen_stages, vec![0, 1, 2, 3], "build should visibly pass through all 4 stages");

    // Month 4 delivers the ship AND reconciles exact 2-decimal reward + royalties into EconomyLedger!
    let delivered = app
        .dispatch(
            "game.act",
            json!({ "save_id": sid, "action": { "type": "advance", "months": 1 } }),
        )
        .unwrap();
    assert!(delivered["state"]["ship_company"]["shipyard_builds"]
        .as_array()
        .unwrap()
        .is_empty());
    let delivery = &delivered["state"]["ship_company"]["deliveries"][0];
    assert!((delivery["reward_trade"].as_f64().unwrap() - expected_reward).abs() < 0.01);

    let ledger = &delivered["state"]["last_ledger"];
    let open_t = ledger["opening"]["trade"].as_f64().unwrap();
    let prod_t = ledger["produced"]["trade"].as_f64().unwrap();
    let cons_t = ledger["consumed"]["trade"].as_f64().unwrap();
    let over_t = ledger["overflow"]["trade"].as_f64().unwrap();
    let close_t = ledger["closing"]["trade"].as_f64().unwrap();
    let actual_t = delivered["state"]["resources"]["trade"].as_f64().unwrap();
    assert!(
        (open_t + prod_t - cons_t - over_t - close_t).abs() < 0.01,
        "ledger equation must reconcile exactly"
    );
    assert!(
        (close_t - actual_t).abs() < 0.01,
        "ledger closing trade ({close_t}) must match actual resources.trade ({actual_t})"
    );
    let orders = ledger["orders"].as_array().unwrap();
    assert!(
        orders.iter().any(|o| o["action"] == "ship_delivery"
            && (o["delta"]["trade"].as_f64().unwrap() - expected_reward).abs() < 0.01),
        "mid-month ship delivery credit must be recorded in Monthly 1st ledger orders"
    );
    let cashflows = ledger["cashflows"].as_array().unwrap();
    assert!(cashflows.iter().any(|c| c["kind"] == "patent_royalty"));
}

#[test]
fn stellaris_daily_calendar_factory_queue_and_auto_pause() {
    let root = repo_root();
    let app = AppService::new_in_memory(root.join("data"), root.join("scripts")).unwrap();

    let created = app
        .dispatch(
            "saves.new",
            json!({ "preset_id": "omni_star_corp", "world_pack_id": "frontier_trade" }),
        )
        .unwrap();
    let sid = created["state"]["save_id"].as_str().unwrap().to_string();
    assert_eq!(created["state"]["date"], "2200.01.01");
    assert_eq!(created["state"]["days_elapsed"], 0);

    // 1. Verify fixed 30-day calendar stepping: Day 1 -> Day 2 -> Day 30 -> Next Month 1st.
    let d1 = app
        .dispatch(
            "game.act",
            json!({ "save_id": sid, "action": { "type": "advance_days", "days": 1 } }),
        )
        .unwrap();
    assert_eq!(d1["state"]["date"], "2200.01.02");
    assert_eq!(d1["state"]["days_elapsed"], 1);
    assert_eq!(d1["state"]["months_elapsed"], 0);
    assert_eq!(d1["settled_months"], 0);

    let d29 = app
        .dispatch(
            "game.act",
            json!({ "save_id": sid, "action": { "type": "advance_days", "days": 28 } }),
        )
        .unwrap();
    assert_eq!(d29["state"]["date"], "2200.01.30");
    assert_eq!(d29["state"]["days_elapsed"], 29);
    assert_eq!(d29["state"]["months_elapsed"], 0);
    assert_eq!(d29["settled_months"], 0);

    let m1 = app
        .dispatch(
            "game.act",
            json!({ "save_id": sid, "action": { "type": "advance_days", "days": 1 } }),
        )
        .unwrap();
    assert_eq!(m1["state"]["date"], "2200.02.01");
    assert_eq!(m1["state"]["days_elapsed"], 30);
    assert_eq!(m1["state"]["months_elapsed"], 1);
    assert_eq!(m1["settled_months"], 1);

    // 2. Enqueue a factory machine batch and verify progressive daily work + automatic completion.
    let queued = app
        .dispatch(
            "game.act",
            json!({
                "save_id": sid,
                "action": { "type": "produce_industrial_good", "good_id": "composites", "quantity": 6 }
            }),
        )
        .unwrap();
    let stock_before = queued["state"]["ship_company"]["industrial_goods"]["composites"]
        .as_f64()
        .unwrap();
    let job0 = &queued["state"]["ship_company"]["factory_queue"][0];
    assert_eq!(job0["machine_id"], "composites");
    assert_eq!(job0["completed_labor"].as_f64().unwrap(), 0.0);

    let mid = app
        .dispatch(
            "game.act",
            json!({ "save_id": sid, "action": { "type": "advance_days", "days": 1 } }),
        )
        .unwrap();
    let mid_job = &mid["state"]["ship_company"]["factory_queue"][0];
    assert!(mid_job["completed_labor"].as_f64().unwrap() > 0.0);
    assert!(mid_job["completed_labor"].as_f64().unwrap() < mid_job["total_labor"].as_f64().unwrap());

    let done_fac = app
        .dispatch(
            "game.act",
            json!({ "save_id": sid, "action": { "type": "advance_days", "days": 10 } }),
        )
        .unwrap();
    assert!(done_fac["state"]["ship_company"]["factory_queue"]
        .as_array()
        .unwrap()
        .is_empty());
    let stock_after = done_fac["state"]["ship_company"]["industrial_goods"]["composites"]
        .as_f64()
        .unwrap();
    assert!((stock_after - stock_before - 6.0).abs() < 0.01);

    // 3. Accept a mining contract, start build, and run AdvanceDays with stop_on_delivery=true.
    let cid = done_fac["state"]["ship_company"]["contracts_available"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["archetype"] == "mining_standard" || c["role"] == "mining")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    app.dispatch(
        "game.act",
        json!({ "save_id": sid, "action": { "type": "accept_contract", "contract_id": cid } }),
    )
    .unwrap();
    app.dispatch(
        "game.act",
        json!({
            "save_id": sid,
            "action": {
                "type": "start_shipyard_build",
                "blueprint_id": "bp_starter_miner",
                "contract_id": cid,
                "auto_procure": true
            }
        }),
    )
    .unwrap();

    // Advance up to 200 days in small chunks, stopping on events or delivery.
    let mut paused_on_delivery = false;
    let mut final_state = json!({});
    for _ in 0..20 {
        let res = app
            .dispatch(
                "game.act",
                json!({
                    "save_id": sid,
                    "action": { "type": "advance_days", "days": 15, "stop_on_delivery": true }
                }),
            )
            .unwrap();
        let st = res["state"].clone();
        if st["auto_pause_reason"].as_str() == Some("event") {
            let card = &st["events"]["pending"][0];
            app.dispatch(
                "game.act",
                json!({
                    "save_id": sid,
                    "action": {
                        "type": "resolve_event",
                        "instance_id": card["instance_id"],
                        "option_id": card["options"][0]["id"]
                    }
                }),
            )
            .unwrap();
            continue;
        }
        if st["auto_pause_reason"].as_str() == Some("ship_delivered") {
            paused_on_delivery = true;
            final_state = st;
            break;
        }
    }
    assert!(
        paused_on_delivery,
        "AdvanceDays with stop_on_delivery=true must auto-pause on exact delivery day"
    );
    assert_eq!(
        final_state["ship_company"]["deliveries"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let delivery_date = final_state["date"].as_str().unwrap().to_string();
    assert_eq!(
        final_state["ship_company"]["deliveries"][0]["date"].as_str().unwrap(),
        delivery_date
    );

    // Advance to the next Monthly 1st and verify exact ledger closing == resources.trade.
    let rem_days = 30 - (final_state["days_elapsed"].as_u64().unwrap() % 30);
    let settled = app
        .dispatch(
            "game.act",
            json!({ "save_id": sid, "action": { "type": "advance_days", "days": rem_days } }),
        )
        .unwrap();
    let ledger = &settled["state"]["last_ledger"];
    let close_t = ledger["closing"]["trade"].as_f64().unwrap();
    let actual_t = settled["state"]["resources"]["trade"].as_f64().unwrap();
    assert!(
        (close_t - actual_t).abs() < 0.01,
        "post-delivery Monthly 1st ledger closing ({close_t}) must match resources.trade ({actual_t})"
    );
}

#[test]
fn ecosystem_organic_evolution_make_vs_buy_and_ten_year_stability() {
    let root = repo_root();
    let app = AppService::new_in_memory(root.join("data"), root.join("scripts")).unwrap();

    let created = app
        .dispatch(
            "saves.new",
            json!({ "preset_id": "omni_star_corp", "world_pack_id": "frontier_trade" }),
        )
        .unwrap();
    let sid = created["state"]["save_id"].as_str().unwrap().to_string();

    // 1. Verify Turn-0 ecosystem spans upstream, midstream & downstream across star systems.
    let eco_init = created["state"]["ship_company"]["ecosystem"]["companies"]
        .as_array()
        .unwrap();
    assert_eq!(eco_init.len(), 7);
    let parts_maker_id = eco_init
        .iter()
        .find(|c| c["company_type"] == "parts_manufacturer")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let studio_id = eco_init
        .iter()
        .find(|c| c["company_type"] == "design_studio")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let assembler_id = eco_init
        .iter()
        .find(|c| c["company_type"] == "assembly_contractor")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let transport_id = eco_init
        .iter()
        .find(|c| c["company_type"] == "transport_line")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();

    // 2. Player specializes as pure_assembler -> shipyard capacity increases immediately!
    let base_cap = created["state"]["ship_company"]["shipyard_labor_capacity"]
        .as_u64()
        .unwrap();
    let as_asm = app
        .dispatch(
            "game.act",
            json!({
                "save_id": sid,
                "action": {
                    "type": "set_corporate_strategy",
                    "focus_mode": "pure_assembler",
                    "sourcing_policies": { "layer1": "outsource", "layer2": "outsource", "assembly": "in_house" }
                }
            }),
        )
        .unwrap();
    assert!(
        as_asm["state"]["ship_company"]["shipyard_labor_capacity"]
            .as_u64()
            .unwrap()
            > base_cap
    );

    // 3. Make-vs-Buy: buy ready-made L2 part directly from ecosystem parts manufacturer!
    let bought_part = app
        .dispatch(
            "game.act",
            json!({
                "save_id": sid,
                "action": { "type": "buy_from_ecosystem_company", "company_id": parts_maker_id, "quantity": 1 }
            }),
        )
        .unwrap();
    assert!(
        !bought_part["state"]["ship_company"]["parts_inventory"]
            .as_object()
            .unwrap()
            .is_empty(),
        "purchasing from parts_manufacturer must stock L2 parts_inventory directly"
    );

    // 4. Sell self-held L1 composites & armor_plate into sector supply chain for trade credits!
    let sold_l1 = app
        .dispatch(
            "game.act",
            json!({
                "save_id": sid,
                "action": { "type": "sell_to_ecosystem", "item_kind": "layer1", "item_id": "composites", "quantity": 12 }
            }),
        )
        .unwrap();
    app.dispatch(
        "game.act",
        json!({
            "save_id": sid,
            "action": { "type": "sell_to_ecosystem", "item_kind": "layer1", "item_id": "armor_plate", "quantity": 10 }
        }),
    )
    .unwrap();
    assert!(
        sold_l1["state"]["ship_company"]["corporate_profile"]["total_b2b_sales"]
            .as_f64()
            .unwrap()
            > 0.0
    );

    // 5. Switch to design_house, license a starter blueprint out to transport_line for upfront + monthly royalty!
    app.dispatch(
        "game.act",
        json!({
            "save_id": sid,
            "action": { "type": "set_corporate_strategy", "focus_mode": "design_house" }
        }),
    )
    .unwrap();
    let licensed = app
        .dispatch(
            "game.act",
            json!({
                "save_id": sid,
                "action": {
                    "type": "license_blueprint_out",
                    "blueprint_id": "bp_starter_freighter",
                    "buyer_company_id": transport_id
                }
            }),
        )
        .unwrap();
    assert_eq!(
        licensed["state"]["ship_company"]["corporate_profile"]["blueprint_licenses"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    // 6. Buy a turnkey validated blueprint from an ecosystem design_studio & start prototype build,
    // then outsource 25h assembly labor from assembly_contractor!
    let bought_bp = app
        .dispatch(
            "game.act",
            json!({
                "save_id": sid,
                "action": { "type": "buy_studio_blueprint", "company_id": studio_id }
            }),
        )
        .unwrap();
    let new_bp = bought_bp["state"]["ship_company"]["blueprints"]
        .as_array()
        .unwrap()
        .last()
        .unwrap();
    assert!(new_bp["id"].as_str().unwrap().starts_with("bp_eco_"));
    assert_eq!(new_bp["maturity"].as_u64().unwrap(), 2);

    let started = app
        .dispatch(
            "game.act",
            json!({
                "save_id": sid,
                "action": {
                    "type": "start_shipyard_build",
                    "blueprint_id": "bp_starter_miner",
                    "contract_id": null,
                    "auto_procure": true
                }
            }),
        )
        .unwrap();
    let build_id = started["state"]["ship_company"]["shipyard_builds"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();

    let outsourced = app
        .dispatch(
            "game.act",
            json!({
                "save_id": sid,
                "action": {
                    "type": "outsource_build_assembly",
                    "build_id": build_id,
                    "company_id": assembler_id,
                    "labor_hours": 25
                }
            }),
        )
        .unwrap();
    assert!(
        outsourced["state"]["ship_company"]["shipyard_builds"][0]["completed_labor_exact"]
            .as_f64()
            .unwrap()
            >= 24.9
    );

    // 7. Advance 1 month and verify exact EconomyLedger reconciliation including blueprint_royalty!
    let settled = app
        .dispatch(
            "game.act",
            json!({ "save_id": sid, "action": { "type": "advance", "months": 1 } }),
        )
        .unwrap();
    let ledger = &settled["state"]["last_ledger"];
    let close_t = ledger["closing"]["trade"].as_f64().unwrap();
    let actual_t = settled["state"]["resources"]["trade"].as_f64().unwrap();
    assert!(
        (close_t - actual_t).abs() < 0.01,
        "ecosystem B2B + blueprint royalty ledger closing ({close_t}) must equal trade ({actual_t})"
    );
    assert!(ledger["cashflows"]
        .as_array()
        .unwrap()
        .iter()
        .any(|c| c["kind"] == "blueprint_royalty"));

    // 8. 10-year headless benchmark across both world packs confirms organic births/evolution & bounded stability!
    for pack in ["frontier_trade", "iron_bastion"] {
        let bench = app
            .dispatch(
                "sim.headless_benchmark",
                json!({ "world_pack_id": pack, "months": 120 }),
            )
            .unwrap();
        let eco_sum = &bench["ecosystem_summary"];
        let total = eco_sum["total_companies"].as_u64().unwrap();
        let births = eco_sum["total_births"].as_u64().unwrap();
        let pivots = eco_sum["total_pivots"].as_u64().unwrap();
        let exits = eco_sum["total_exits"].as_u64().unwrap();
        let min_p = bench["price_index_range"]["min"].as_f64().unwrap();
        let max_p = bench["price_index_range"]["max"].as_f64().unwrap();

        eprintln!(
            "[10Y Eco · {pack}] live={total} births={births} pivots={pivots} exits={exits} price=[{min_p:.2}x..{max_p:.2}x]"
        );
        assert!(
            (5..=16).contains(&total),
            "ecosystem company count must stay bounded in 5..=16, got {total}"
        );
        assert!(births >= 3, "ecosystem should organically birth new companies over 10 years");
        assert!(min_p >= 0.64 && max_p <= 1.86, "10-year price index must stay bounded");
    }
}

#[test]
fn consumption_fiscal_monetary_and_ten_year_peacetime_flywheel() {
    let root = repo_root();
    let app = AppService::new_in_memory(root.join("data"), root.join("scripts")).unwrap();

    // 1. Verify currency (`trade`) vs tradable industrial resource (`energy`) separation.
    let catalog = app.dispatch("rules.catalog", json!({})).unwrap();
    let resources = catalog["resources"].as_array().unwrap();
    let trade_def = resources.iter().find(|r| r["id"] == "trade").unwrap();
    let energy_def = resources.iter().find(|r| r["id"] == "energy").unwrap();
    assert_eq!(trade_def["category"], "currency");
    assert_eq!(trade_def["tradable"], false);
    assert_eq!(energy_def["category"], "basic");
    assert_eq!(energy_def["tradable"], true);
    assert_eq!(energy_def["name"], "能量");

    // 2. Verify Scheme 1A maintenance physics: aging + low reliability drives much higher upkeep.
    let maint_low_rel = sc_core::consumption::compute_vessel_maintenance(14.0, 28, 70.0);
    let maint_high_rel = sc_core::consumption::compute_vessel_maintenance(14.0, 28, 92.0);
    assert!(
        maint_low_rel > maint_high_rel * 1.45,
        "1A physics: budget low-reliability hull ({maint_low_rel}) must incur far higher aging upkeep than precision hull ({maint_high_rel})"
    );

    // 3. Create new game and inspect independent polity treasuries, 5-layer consumers, and daily DemandLedger.
    let created = app
        .dispatch(
            "saves.new",
            json!({ "preset_id": "omni_star_corp", "world_pack_id": "frontier_trade" }),
        )
        .unwrap();
    let sid = created["state"]["save_id"].as_str().unwrap().to_string();
    let me = &created["state"]["ship_company"]["macro_economy"];
    assert_eq!(me["polities"].as_array().unwrap().len(), 6);
    assert!(me["commercial_fleets"].as_array().unwrap().len() >= 12);
    assert_eq!(me["megaprojects"].as_array().unwrap().len(), 3);
    assert!(me["system_buy_orders"].as_array().unwrap().len() >= 4);

    // Verify daily pure-Rust DemandLedger accumulates across 15 days.
    let mid_month = app
        .dispatch(
            "game.act",
            json!({
                "save_id": sid,
                "action": { "type": "advance_days", "days": 15, "stop_on_delivery": false }
            }),
        )
        .unwrap();
    let ledger_days = mid_month["state"]["ship_company"]["macro_economy"]["demand_ledger"]["days_accumulated"]
        .as_u64()
        .unwrap();
    assert_eq!(ledger_days, 15);
    assert!(
        mid_month["state"]["ship_company"]["macro_economy"]["demand_ledger"]["daily_commercial_mileage_ly"]
            .as_f64()
            .unwrap()
            > 50.0
    );

    // 4. Directly fulfill a traceable SystemBuyOrder (selling `energy` for `trade` credits from polity treasury!)
    // and verify Monthly 1st EconomyLedger exact reconciliation.
    let energy_order_id = mid_month["state"]["ship_company"]["macro_economy"]["system_buy_orders"]
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["item_id"] == "energy")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let cash_before = mid_month["state"]["resources"]["trade"].as_f64().unwrap();
    let energy_before = mid_month["state"]["resources"]["energy"].as_f64().unwrap();
    let fulfilled = app
        .dispatch(
            "game.act",
            json!({
                "save_id": sid,
                "action": { "type": "fulfill_system_buy_order", "order_id": energy_order_id }
            }),
        )
        .unwrap();
    assert!(fulfilled["state"]["resources"]["trade"].as_f64().unwrap() > cash_before);
    assert!(fulfilled["state"]["resources"]["energy"].as_f64().unwrap() < energy_before);

    // Finish the month & verify EconomyLedger reconciles to 0.01!
    let settled = app
        .dispatch(
            "game.act",
            json!({
                "save_id": sid,
                "action": { "type": "advance_days", "days": 15, "stop_on_delivery": false }
            }),
        )
        .unwrap();
    let last_l = &settled["state"]["last_ledger"];
    let close_t = last_l["closing"]["trade"].as_f64().unwrap();
    let actual_t = settled["state"]["resources"]["trade"].as_f64().unwrap();
    assert!(
        (close_t - actual_t).abs() < 0.01,
        "system buy order ledger closing ({close_t}) must match actual trade ({actual_t})"
    );

    // 5. 10-year headless benchmark across both frontier_trade (70% civil) & iron_bastion (70% military):
    // Verify continuous peacetime L3 deliveries, 3A 75-85% traceable physical-gap order ratio,
    // bounded prices [0.65x, 1.85x], capped war bonds, and higher wartime crowding-out in iron_bastion!
    let mut bastion_crowding = 0.0;
    let mut frontier_crowding = 0.0;

    for pack in ["frontier_trade", "iron_bastion"] {
        let bench = app
            .dispatch(
                "sim.headless_benchmark",
                json!({ "world_pack_id": pack, "months": 120 }),
            )
            .unwrap();
        let ms = &bench["macro_summary"];
        let min_p = bench["price_index_range"]["min"].as_f64().unwrap();
        let max_p = bench["price_index_range"]["max"].as_f64().unwrap();
        let phys_ratio = ms["physical_contract_ratio"].as_f64().unwrap();
        let scrapped = ms["total_commercial_scrapped"].as_u64().unwrap();
        let mps_done = ms["total_megaprojects_completed"].as_u64().unwrap();
        let avg_res = ms["avg_reserve_months"].as_f64().unwrap();
        let total_l3_deliv: u64 = bench["npc_companies"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| n["total_deliveries"].as_u64().unwrap())
            .sum();

        let pols = bench["polity_treasuries"].as_array().unwrap();
        let mean_crowd = pols
            .iter()
            .map(|p| p["crowding_out_pct"].as_f64().unwrap())
            .sum::<f64>()
            / (pols.len() as f64);
        for p in pols {
            assert!(
                p["war_bonds_issued"].as_f64().unwrap() <= p["war_bond_cap"].as_f64().unwrap() + 0.01,
                "war bonds must remain strictly capped"
            );
        }
        if pack == "iron_bastion" {
            bastion_crowding = mean_crowd;
        } else {
            frontier_crowding = mean_crowd;
        }

        eprintln!(
            "[10Y Macro · {pack}] L3_deliv={total_l3_deliv} scrapped={scrapped} mps={mps_done} phys_ratio={:.1}% avg_res={avg_res:.1}m crowd={mean_crowd:.1}% price=[{min_p:.2}x..{max_p:.2}x]",
            phys_ratio * 100.0
        );

        assert!(
            total_l3_deliv >= 95,
            "L3 ship deliveries must stay continuous over 10 years in {pack}, got {total_l3_deliv}"
        );
        assert!(
            scrapped >= 12,
            "1A commercial vessel aging/scrap flywheel must produce ongoing replacements in {pack}, got {scrapped}"
        );
        assert!(
            (0.75..=0.86).contains(&phys_ratio),
            "3A traceable physical-gap contract ratio must stay in 75%-85% band, got {:.1}%",
            phys_ratio * 100.0
        );
        assert!(
            min_p >= 0.65 && max_p <= 1.85,
            "10-year price index must stay inside [0.65x, 1.85x], got [{min_p:.2}x, {max_p:.2}x]"
        );
        assert!(
            (3.0..=12.5).contains(&avg_res),
            "polity average fiscal reserves must stay inside healthy 3-12 month band, got {avg_res:.2}m"
        );
    }

    assert!(
        bastion_crowding > frontier_crowding + 8.0,
        "iron_bastion wartime crowding-out ({bastion_crowding:.1}%) must clearly exceed frontier_trade ({frontier_crowding:.1}%)"
    );
}

#[test]
fn playtest_custom_name_fleet_reroute_and_delivery_sync() {
    let root = repo_root();
    let app = AppService::new_in_memory(root.join("data"), root.join("scripts")).unwrap();

    // 1. Custom company name persists in state and saves.list
    let created = app
        .dispatch(
            "saves.new",
            json!({
                "preset_id": "omni_star_corp",
                "world_pack_id": "frontier_trade",
                "company_name": "  晨星轨道重工集团  "
            }),
        )
        .unwrap();
    let sid = created["state"]["save_id"].as_str().unwrap().to_string();
    assert_eq!(
        created["state"]["company_name"].as_str().unwrap(),
        "晨星轨道重工集团"
    );
    let list = app.dispatch("saves.list", json!({})).unwrap();
    assert_eq!(
        list["saves"][0]["company_name"].as_str().unwrap(),
        "晨星轨道重工集团"
    );

    // 2. Fleet dispatch from home -> belt, reroute while in transit -> forge_alpha, then halt at home
    let moved = app
        .dispatch(
            "game.act",
            json!({
                "save_id": sid,
                "action": { "type": "move_fleet", "fleet_id": "fleet_1", "destination": "belt" }
            }),
        )
        .unwrap();
    assert!(
        !moved["state"]["industry"]["fleets"][0]["route"]
            .as_array()
            .unwrap()
            .is_empty(),
        "fleet should have active hyperlane route after dispatch"
    );
    let rerouted = app
        .dispatch(
            "game.act",
            json!({
                "save_id": sid,
                "action": { "type": "move_fleet", "fleet_id": "fleet_1", "destination": "cinder_rift" }
            }),
        )
        .unwrap();
    let route_end = rerouted["state"]["industry"]["fleets"][0]["route"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()
        .as_str()
        .unwrap();
    assert_eq!(route_end, "cinder_rift");

    let halted = app
        .dispatch(
            "game.act",
            json!({
                "save_id": sid,
                "action": { "type": "move_fleet", "fleet_id": "fleet_1", "destination": "home" }
            }),
        )
        .unwrap();
    assert!(
        halted["state"]["industry"]["fleets"][0]["route"]
            .as_array()
            .unwrap()
            .is_empty(),
        "targeting current system while in transit should cleanly cancel route"
    );

    // 3. Accept a mining contract, build it to delivery, verify contracts_active is cleared and contract_id is recorded
    let mining_ctr_id = halted["state"]["ship_company"]["contracts_available"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["role"] == "mining")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let bp_id = halted["state"]["ship_company"]["blueprints"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["hull_id"] == "hull_utility")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();

    app.dispatch(
        "game.act",
        json!({ "save_id": sid, "action": { "type": "accept_contract", "contract_id": mining_ctr_id } }),
    )
    .unwrap();
    app.dispatch(
        "game.act",
        json!({
            "save_id": sid,
            "action": {
                "type": "start_shipyard_build",
                "blueprint_id": bp_id,
                "contract_id": mining_ctr_id,
                "auto_procure": true
            }
        }),
    )
    .unwrap();

    let mut delivered_state = json!({});
    for _ in 0..30 {
        let step = app
            .dispatch(
                "game.act",
                json!({
                    "save_id": sid,
                    "action": { "type": "advance_days", "days": 5, "stop_on_delivery": true }
                }),
            )
            .unwrap();
        let st = step["state"].clone();
        if st["auto_pause_reason"].as_str() == Some("event") {
            let card = &st["events"]["pending"][0];
            app.dispatch(
                "game.act",
                json!({
                    "save_id": sid,
                    "action": {
                        "type": "resolve_event",
                        "instance_id": card["instance_id"],
                        "option_id": card["options"][0]["id"]
                    }
                }),
            )
            .unwrap();
            continue;
        }
        if st["auto_pause_reason"].as_str() == Some("ship_delivered") {
            delivered_state = st;
            break;
        }
    }
    assert!(
        delivered_state["ship_company"]["contracts_active"]
            .as_array()
            .unwrap()
            .is_empty(),
        "delivered contract must be removed from contracts_active"
    );
    assert!(
        delivered_state["ship_company"]["shipyard_builds"]
            .as_array()
            .unwrap()
            .is_empty(),
        "completed build must be removed from shipyard_builds"
    );
    assert_eq!(
        delivered_state["ship_company"]["deliveries"][0]["contract_id"].as_str(),
        Some(mining_ctr_id.as_str())
    );
}

#[test]
fn tutorial_persistence_and_graduation_reward_idempotency() {
    let root = repo_root();
    let app = AppService::new_in_memory(root.join("data"), root.join("scripts")).unwrap();

    // 1. Create new game with tutorial_mode = true
    let created = app
        .dispatch(
            "saves.new",
            json!({
                "preset_id": "omni_star_corp",
                "world_pack_id": "frontier_trade",
                "tutorial_mode": true
            }),
        )
        .unwrap();
    let sid = created["state"]["save_id"].as_str().unwrap().to_string();
    assert_eq!(created["state"]["tutorial"]["active"], json!(true));
    assert_eq!(created["state"]["tutorial"]["step"], json!(0));
    let initial_trade = created["state"]["resources"]["trade"].as_f64().unwrap();

    // 2. Advance step & reload from SQLite to confirm persistence
    app.dispatch(
        "game.act",
        json!({
            "save_id": sid,
            "action": { "type": "update_tutorial", "step": 2 }
        }),
    )
    .unwrap();
    let reloaded = app.dispatch("saves.load", json!({ "save_id": sid })).unwrap();
    assert_eq!(reloaded["state"]["tutorial"]["step"], json!(2));
    assert_eq!(reloaded["state"]["tutorial"]["active"], json!(true));

    // 3. Claim graduation reward once -> +120 trade, +30 engineering R&D, flag added
    let claimed = app
        .dispatch(
            "game.act",
            json!({
                "save_id": sid,
                "action": { "type": "update_tutorial", "claim_reward": true, "completed": true }
            }),
        )
        .unwrap();
    let trade_after_claim = claimed["state"]["resources"]["trade"].as_f64().unwrap();
    assert!((trade_after_claim - (initial_trade + 120.0)).abs() < 0.01);
    assert_eq!(
        claimed["state"]["rd"]["stored_points"]["engineering"].as_f64().unwrap(),
        30.0
    );
    assert_eq!(claimed["state"]["tutorial"]["reward_claimed"], json!(true));
    assert_eq!(claimed["state"]["tutorial"]["completed"], json!(true));
    assert_eq!(claimed["state"]["tutorial"]["active"], json!(false));
    assert!(claimed["state"]["events"]["flags"]
        .as_array()
        .unwrap()
        .iter()
        .any(|f| f.as_str() == Some("首舰启航认证")));

    // 4. Attempting to claim again must be idempotent (no duplicate reward)
    let claimed_again = app
        .dispatch(
            "game.act",
            json!({
                "save_id": sid,
                "action": { "type": "update_tutorial", "claim_reward": true }
            }),
        )
        .unwrap();
    assert!(
        (claimed_again["state"]["resources"]["trade"].as_f64().unwrap() - trade_after_claim).abs()
            < 0.01
    );
}
