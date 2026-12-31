use sc_core::v2::{
    corp_industry,
    engine::new_world_v2,
    projection::project_both_seats,
    ship,
    ship_blocks::{self, BlockChassisTier::*},
    types::{GalaxySpec, Seat, V2RulesConfig},
};
use serde_json::json;
// Offline transport for tools/qa/v2_phase_b_dom.mjs. Always starts from a new in-memory game.
fn main() {
    let spec = GalaxySpec {
        map_seed: "hud_read_model".into(),
        system_count: 30,
        empire_count: 3,
        use_static_test_map: false,
    };
    let mut w = new_world_v2(
        "hud_test".into(),
        &spec,
        "晨星".into(),
        "远航".into(),
        false,
        false,
        V2RulesConfig::default(),
    )
    .unwrap();
    let l = Seat::Lord {
        polity_id: w.player_polity_id.clone(),
    };
    let c = Seat::Corp {
        corp_id: w.player_corp_id.clone(),
    };
    // Phase C can start with survey contact so both the projected controls
    // and command replays see the very same diplomatic state.
    if std::env::var_os("SC_QA_CONTACT").is_some() {
        for system in w.galaxy.systems.values_mut() {
            system.surveyed_by.insert(w.player_polity_id.clone());
        }
    }
    if let Some(role) = std::env::args().nth(1) {
        if role == "schema" {
            println!(
                "{}",
                serde_json::to_string(&sc_core::v2::types::SeatCommand::schema_catalog()).unwrap()
            );
            return;
        }
        let cmd: sc_core::v2::types::SeatCommand =
            serde_json::from_reader(std::io::stdin()).unwrap();
        let seat = match role.as_str() {
            "lord" => l,
            "corp" => c,
            _ => panic!("expected lord or corp"),
        };
        let receipt = sc_core::v2::engine::apply_command(
            &mut w,
            &sc_core::v2::types::CommandEnvelope {
                room_id: "hud_test".into(),
                server_seq: 1,
                seat,
                nonce: 1,
                target_day: None,
                cmd,
            },
        );
        w.ledger.verify_invariants().unwrap();
        println!("{}", serde_json::to_string(&receipt).unwrap());
        return;
    }
    let (lord, corp) = project_both_seats(&w, &l, &c);
    let data = w.data_arc();
    let mut layouts = Vec::new();
    for h in [Small, Medium, Capital, Titan] {
        let layout = ship::synthesize_multideck_preset_with_data(&data, h, "dreadnought");
        let geometry = ship::build_deck_geometry_with_data(&data, h);
        let evaluation = ship::evaluate_deck_layout_with_data(&data, &layout);
        let catalog = ship::build_deck_module_catalog_with_data(&data);
        let mac = ship_blocks::preview_ship_macro_layout_with_data(
            &data,
            w.corps.get(&w.player_corp_id),
            ship_blocks::synthesize_preset_layout_with_data(&data, h, "armed_merchantman"),
            None,
        );
        layouts.push(json!({
            "deck": {
               "ok":true,"layout":layout,"geometry":geometry,
               "evaluation":evaluation,"catalog":catalog,"repairs":[]
            },
            "mac":mac,
        }));
    }
    let quote = corp
        .corp
        .blueprints
        .iter()
        .map(|bp| {
            corp_industry::quote_ship_build_jit(
                &w,
                &w.player_corp_id,
                &bp.id,
                None,
                Some("export"),
                Default::default(),
            )
        })
        .find(|q| q.affordable && (q.valid || q.can_stage))
        .expect("no affordable hull");
    let refit = ship_blocks::preview_ship_interior_refit(
        &w,
        &l,
        &lord.military.ships[0].id,
        None,
        Some("boarding_carrier"),
    );
    println!(
        "{}",
        json!({"views":[lord,corp],"layouts":layouts,"refit":refit,"quote":quote})
    );
}
