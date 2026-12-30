//! Phase 5 Two-Century (200-Year / 72,000-Day) 7-Civilization × 7-MegaCorp Game-Theoretic AI
//! & Void Bio-Swarm Invasion (`深空噬星虫潮`) Full-Autonomy Stress Benchmark.
//!
//! Usage:
//!   CARGO_TARGET_DIR=/Users/haoli/leehow/code2/star/target \
//!     cargo run --release -p sc-core --example two_century_7civ_swarm_bench -- 200

use std::collections::BTreeMap;
use std::time::Instant;

use rayon::prelude::*;

use sc_core::v2::ai::V2AiWeights;
use sc_core::v2::ai_corp_game::{
    classify_layout_doctrine, evaluate_corp_prm_plus_from_world, AiShipDoctrine,
};
use sc_core::v2::ai_sovereign_game::evaluate_geopolitical_system;
use sc_core::v2::engine::{
    new_world_v2, run_in_sim_pool, step_day_v2, step_day_v2_profiled, StepDayPhaseTimings,
};
use sc_core::v2::rebellion_regime::RegimeKind;
use sc_core::v2::ship_cohorts::verify_all_ship_cohorts_conserved;
use sc_core::v2::types::{
    ColonizationStage, DiplomaticState, GalaxySpec, OwnerId, PlanetGovernance,
    ProductionLineMode, TariffPolicy, V2RulesConfig, WorldV2, DAYS_PER_MONTH_V2,
};
use sc_core::v2::void_swarm::{
    configure_void_swarm_crisis, current_civilized_galaxy_fleet_power,
    current_void_swarm_fleet_power, VoidSwarmStage, VOID_SWARM_POLITY_ID,
};
use sc_core::v2::wild_factions::is_non_civilized_polity;

fn fmt_us_as_ms(us: u64) -> String {
    format!("{}.{:03}", us / 1_000, us % 1_000)
}

fn percentile_us(sorted_us: &[u64], num: usize, den: usize) -> u64 {
    if sorted_us.is_empty() {
        return 0;
    }
    sorted_us[((sorted_us.len() - 1) * num) / den]
}

fn count_human_wars_and_pacts(world: &WorldV2) -> (u32, u32) {
    let mut wars = 0u32;
    let mut pacts = 0u32;
    let ids: Vec<String> = world
        .polities
        .keys()
        .filter(|pid| !is_non_civilized_polity(pid) && !world.polities[*pid].defeated)
        .cloned()
        .collect();
    for i in 0..ids.len() {
        for j in (i + 1)..ids.len() {
            if let Some(d) = world.polities[&ids[i]].diplomacy.get(&ids[j]) {
                match d {
                    DiplomaticState::War { .. } => wars += 1,
                    DiplomaticState::TradePact => pacts += 1,
                    _ => {}
                }
            }
        }
    }
    (wars, pacts)
}

fn main() {
    run_in_sim_pool(run_benchmark);
}

fn run_benchmark() {
    let years: u32 = std::env::args()
        .nth(1)
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(100)
        .clamp(10, 400);
    let default_swarm_year = if years <= 120 { 45 } else { 75 };
    let swarm_year: u32 = std::env::args()
        .nth(2)
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(default_swarm_year);
    let map_seed: String = std::env::args()
        .nth(3)
        .unwrap_or_else(|| "phase5_7civ_200y_grand_game_v1".to_string());

    let spec = GalaxySpec {
        map_seed,
        system_count: 100,
        empire_count: 7,
        use_static_test_map: false,
    };

    let t_boot = Instant::now();
    let mut world = new_world_v2(
        "bench_200y_7civ".to_string(),
        &spec,
        "星穹神圣帝国".to_string(),
        "天工巨构总装集团".to_string(),
        true,
        true,
        V2RulesConfig::default(),
    )
    .expect("7-civilization 100-system world boot must succeed");

    configure_void_swarm_crisis(&mut world, true, swarm_year * 12, 10_000);
    let genesis_external_flow = world.ledger.cumulative_external_flow;
    let weights = V2AiWeights::default();

    println!(
        "=== StarCompany Phase 5 · {years}-Year ({} Days) 7-Civ × 7-MegaCorp + Void Bio-Swarm Benchmark ===",
        u64::from(years) * DAYS_PER_MONTH_V2 * 12
    );
    println!(
        "Booted in {:.1} ms: systems={} polities={} corps={} swarm_trigger_year=Y{}",
        t_boot.elapsed().as_secs_f64() * 1000.0,
        world.galaxy.systems.len(),
        world.polities.len(),
        world.corps.len(),
        swarm_year
    );

    let days_per_year = DAYS_PER_MONTH_V2 * 12;
    let total_days = u64::from(years) * days_per_year;
    let mut tick_latencies_us: Vec<u64> = Vec::with_capacity(total_days as usize);
    let mut ordinary_day_latencies_us: Vec<u64> = Vec::with_capacity(total_days as usize);
    let mut monthly_day_latencies_us: Vec<u64> = Vec::with_capacity((total_days / DAYS_PER_MONTH_V2) as usize + 1);

    // Cumulative multi-epoch game-theoretic counters
    let mut pre_swarm_human_war_months = 0u32;
    let mut during_swarm_human_war_months = 0u32;
    let mut during_swarm_trade_pact_pair_months = 0u32;
    let mut post_swarm_human_war_months = 0u32;
    let mut anti_hegemon_coalition_months = 0u32;
    let mut anti_hegemon_containment_war_months = 0u32;
    let mut swarm_invasion_months = 0u32;
    let mut doctrine_choice_counts_pre: [u32; 5] = [0; 5];
    let mut doctrine_choice_counts_swarm: [u32; 5] = [0; 5];
    let mut doctrine_choice_counts_post: [u32; 5] = [0; 5];
    let mut dedicated_flow_workshop_months = 0u64;
    let mut flexible_shop_workshop_months = 0u64;
    let mut food_encourage_polity_months = 0u64;
    let mut seen_battle_ids = std::collections::BTreeSet::<String>::new();
    // Non-gameable boarding campaign tracker: campaign_id -> (uses_3d, max_ext_att, max_ext_def, max_mid_battle)
    let mut seen_boardings = BTreeMap::<String, (bool, u16, u16, u16)>::new();
    let mut seen_swarm_boardings = std::collections::BTreeSet::<String>::new();
    let mut seen_wild_boardings = std::collections::BTreeSet::<String>::new();
    let mut seen_eligible_swarm_hulls = std::collections::BTreeSet::<String>::new();
    let mut seen_wild_flagships = std::collections::BTreeSet::<String>::new();
    let mut boarding_captures = 0u32;
    let mut boarding_sabotages = 0u32;
    let mut boarding_destructions = 0u32;
    let mut boarding_repels = 0u32;

    println!(
        "\nyear | civs | col_sys | hum_wars | pacts | top_civ(share%) | b2_coal | swarm_stage(ships/kill/devour) | reg_yards | parl_rep | lego_bps | flow_ws | p95_ms"
    );
    println!("{}", "-".repeat(148));

    let profile_phases = std::env::var_os("SC_PROFILE_PHASES").is_some();
    let diag_fiscal = std::env::var_os("SC_DIAG_FISCAL").is_some();
    let diag_fleet = std::env::var_os("SC_DIAG_FLEET").is_some();
    let diag_rebel = std::env::var_os("SC_DIAG_REBEL").is_some();
    let mut phase_timings = StepDayPhaseTimings::default();

    let t_sim = Instant::now();
    for day_idx in 1..=total_days {
        let t0 = Instant::now();
        let day_notes = if profile_phases {
            step_day_v2_profiled(&mut world, &weights, &mut phase_timings)
        } else {
            step_day_v2(&mut world, &weights)
        }
        .expect("step_day_v2 must never fail across 200 years");
        let dt_us = t0.elapsed().as_micros() as u64;
        tick_latencies_us.push(dt_us);
        if day_idx % DAYS_PER_MONTH_V2 == 0 {
            monthly_day_latencies_us.push(dt_us);
        } else {
            ordinary_day_latencies_us.push(dt_us);
        }
        for br in &world.battle_reports {
            seen_battle_ids.insert(br.id.clone());
        }
        for camp in world.assets.active_boardings.values() {
            let e = seen_boardings
                .entry(camp.campaign_id.clone())
                .or_insert((camp.uses_3d_multideck, 0, 0, 0));
            e.0 |= camp.uses_3d_multideck;
            e.1 = e.1.max(camp.ext_waves_landed_att);
            e.2 = e.2.max(camp.ext_waves_landed_def);
            e.3 = e.3.max(camp.mid_battle_arrival_waves);
            if camp.defender_polity == VOID_SWARM_POLITY_ID {
                seen_swarm_boardings.insert(camp.campaign_id.clone());
            } else if is_non_civilized_polity(&camp.defender_polity) {
                seen_wild_boardings.insert(camp.campaign_id.clone());
            }
        }
        if day_idx % 10 == 0 {
            for (sid, sh) in &world.assets.ships {
                if sh.hp_milli <= 0 {
                    continue;
                }
                if sh.owner == OwnerId::Polity(VOID_SWARM_POLITY_ID.to_string())
                    && matches!(
                        sh.specs.hull_class,
                        sc_core::v2::types::HullClass::Cruiser
                            | sc_core::v2::types::HullClass::Battleship
                    )
                {
                    seen_eligible_swarm_hulls.insert(sid.clone());
                } else if let OwnerId::Polity(ref pid) = sh.owner {
                    if is_non_civilized_polity(pid)
                        && sh.specs.hull_class == sc_core::v2::types::HullClass::Battleship
                    {
                        seen_wild_flagships.insert(sid.clone());
                    }
                }
            }
        }
        for note in &day_notes {
            if diag_rebel
                && (note.contains("裂土")
                    || note.contains("独立")
                    || note.contains("内战")
                    || note.contains("叛乱")
                    || note.contains("共和")
                    || note.contains("宪章")
                    || note.contains("逼宫")
                    || note.contains("请愿")
                    || note.contains("篡位")
                    || note.contains("契约"))
            {
                println!("  [REBEL d={day_idx} m={}] {note}", world.clock.month_index());
            }
            if note.contains("【跳帮夺舰") {
                boarding_captures += 1;
            } else if note.contains("【跳帮破袭撤离完成】") {
                boarding_sabotages += 1;
            } else if note.contains("【跳帮毁舰】") {
                boarding_destructions += 1;
            } else if note.contains("【跳帮击退】") {
                boarding_repels += 1;
            }
        }

        // Monthly sampling
        if day_idx % DAYS_PER_MONTH_V2 == 0 {
            if diag_rebel && world.clock.month_index() % 24 == 0 {
                let m = world.clock.month_index();
                for (pid, p) in &world.polities {
                    if is_non_civilized_polity(pid) || p.defeated {
                        continue;
                    }
                    let reg = world.governance.regime_book.polities.get(pid);
                    let crisis = reg.is_some_and(|r| r.legitimacy_crisis);
                    let rkind = reg.map(|r| format!("{:?}", r.regime)).unwrap_or_default();
                    let charter_zh = world.society.polities.get(pid).map(|ps| {
                        ps.charter.emergent_title_zh(
                            ps.wings.living_deity_proclaimed,
                            ps.runtime.silicon_coprocessor_online,
                        )
                    }).unwrap_or_default();
                    let mut top_h: Vec<(u16, String, String)> = world
                        .governance
                        .houses
                        .values()
                        .filter(|h| h.polity_id == *pid)
                        .map(|h| {
                            let g = world.governance.regime_book.house_grievance_bp.get(&h.id).copied().unwrap_or(0);
                            let d = world.governance.regime_book.house_grievance_drivers.get(&h.id).map(|v| v.join("|")).unwrap_or_default();
                            (g, h.id.clone(), d)
                        })
                        .filter(|(g, _, _)| *g >= 2000)
                        .collect();
                    top_h.sort_by(|a, b| b.0.cmp(&a.0));
                    let mut top_p: Vec<(u16, String, String)> = world
                        .galaxy
                        .planets
                        .values()
                        .filter(|pl| pl.owner_polity.as_deref() == Some(pid.as_str()))
                        .map(|pl| {
                            let g = world.governance.regime_book.planet_grievance_bp.get(&pl.id).copied().unwrap_or(0);
                            let d = world.governance.regime_book.planet_grievance_drivers.get(&pl.id).map(|v| v.join("|")).unwrap_or_default();
                            (g, pl.id.clone(), d)
                        })
                        .filter(|(g, _, _)| *g >= 2000)
                        .collect();
                    top_p.sort_by(|a, b| b.0.cmp(&a.0));
                    if crisis || !top_h.is_empty() || !top_p.is_empty() {
                        println!(
                            "  [GRIEV m={m:3}] {pid}({rkind}/{charter_zh} crisis={crisis}): H={:?} P={:?}",
                            top_h.iter().take(2).collect::<Vec<_>>(),
                            top_p.iter().take(2).collect::<Vec<_>>()
                        );
                    }
                }
            }
            if diag_fiscal {
                let m = world.clock.month_index();
                for (pid, p) in &world.polities {
                    if is_non_civilized_polity(pid) || p.defeated {
                        continue;
                    }
                    let bal = world.ledger.balance(&sc_core::v2::types::AccountId::Polity(pid.clone())).raw() / 1_000;
                    if p.insolvent_months > 0 || (bal == 0 && p.war_bonds_issued >= p.war_bond_cap) {
                        println!(
                            "  [FISCAL m={m:3}] {pid}: bal={bal}Cr bonds={}/{}Cr tax={}Cr exp={}Cr insolv_m={} cap_occ_m={}",
                            p.war_bonds_issued.raw() / 1_000,
                            p.war_bond_cap.raw() / 1_000,
                            p.last_monthly_tax_revenue.raw() / 1_000,
                            p.last_monthly_expense.raw() / 1_000,
                            p.insolvent_months,
                            p.capital_occupied_months
                        );
                    }
                }
            }
            let geo = evaluate_geopolitical_system(&world);
            let (hwars, hpacts) = count_human_wars_and_pacts(&world);
            let sw_stage = world.governance.void_swarm.stage;

            if geo.b2_coalition_ready_to_contain && !geo.b2_balancing_coalition.is_empty() {
                anti_hegemon_coalition_months += 1;
                if let Some(ref hid) = geo.hegemon_polity_id {
                    let at_war_with_heg = geo.b2_balancing_coalition.iter().any(|cid| {
                        world
                            .polities
                            .get(cid)
                            .and_then(|p| p.diplomacy.get(hid))
                            .is_some_and(|d| matches!(d, DiplomaticState::War { .. }))
                    });
                    if at_war_with_heg {
                        anti_hegemon_containment_war_months += 1;
                    }
                }
            }

            match sw_stage {
                VoidSwarmStage::Dormant | VoidSwarmStage::SubspaceTremors => {
                    pre_swarm_human_war_months += hwars;
                }
                VoidSwarmStage::BroodInvasion => {
                    swarm_invasion_months += 1;
                    during_swarm_human_war_months += hwars;
                    during_swarm_trade_pact_pair_months += hpacts;
                }
                VoidSwarmStage::Purged => {
                    post_swarm_human_war_months += hwars;
                }
            }

            for (pid, pol) in &world.polities {
                if pol.defeated || is_non_civilized_polity(pid) {
                    continue;
                }
                if pol
                    .fiscal
                    .tariffs
                    .get("food")
                    .is_some_and(|t| t.import_policy == TariffPolicy::Encourage)
                {
                    food_encourage_polity_months += 1;
                }
            }

            let corps_vec: Vec<_> = world.corps.values().collect();
            let prm_doctrines: Vec<usize> = corps_vec
                .par_iter()
                .with_max_len(1)
                .map(|corp| evaluate_corp_prm_plus_from_world(&world, corp).1.chosen_doctrine.index())
                .collect();
            for (corp, didx) in corps_vec.into_iter().zip(prm_doctrines) {
                match sw_stage {
                    VoidSwarmStage::Dormant => doctrine_choice_counts_pre[didx] += 1,
                    VoidSwarmStage::SubspaceTremors | VoidSwarmStage::BroodInvasion => {
                        doctrine_choice_counts_swarm[didx] += 1
                    }
                    VoidSwarmStage::Purged => doctrine_choice_counts_post[didx] += 1,
                }
                for ws in corp.workshops.values() {
                    match ws.line_mode {
                        ProductionLineMode::DedicatedFlowLine => dedicated_flow_workshop_months += 1,
                        ProductionLineMode::FlexibleJobShop => flexible_shop_workshop_months += 1,
                        ProductionLineMode::OemOutsource => {}
                    }
                }
            }
        }

        // Strict yearly conservation audit + 5-year milestone table row
        if day_idx % days_per_year == 0 {
            let yr = (day_idx / days_per_year) as u32;
            world
                .ledger
                .verify_invariants()
                .unwrap_or_else(|e| panic!("Year {yr} ledger invariant failed: {e}"));
            let ext_drift = (world.ledger.cumulative_external_flow - genesis_external_flow).raw();
            assert_eq!(
                ext_drift, 0,
                "Year {yr} post-genesis External SFC money drift must be 0 mCr, got {ext_drift}"
            );
            verify_all_ship_cohorts_conserved(&world)
                .unwrap_or_else(|e| panic!("Year {yr} human natural-person conservation failed: {e}"));

            // Anti-explosion redline: verify zero exponential stat compounding on any active ship or shared regional blueprint
            for sh in world.assets.ships.values() {
                if sh.hp_milli > 0 {
                    let is_titan =
                        sc_core::v2::ship_pitch::is_ship_titan_chassis(&world, &sh.id, &sh.blueprint_id);
                    let (fp_cap, hp_cap) = if is_titan {
                        (260_000_000, 750_000_000)
                    } else {
                        (45_000_000, 140_000_000)
                    };
                    assert!(
                        sh.specs.firepower_milli <= fp_cap && sh.specs.max_hp_milli <= hp_cap,
                        "Year {yr} ship {} ({:?}, titan={is_titan}) exceeded bounded physical ceiling: fp={} hp={}",
                        sh.id,
                        sh.specs.hull_class,
                        sh.specs.firepower_milli,
                        sh.specs.max_hp_milli
                    );
                }
            }
            for book in world.contracts.regional_shipyards.tech_sharing_by_polity.values() {
                for entry in book.entries.values() {
                    if let Some(ref sp) = entry.specs_snapshot {
                        let is_titan = entry.creator_yard_id.is_none()
                            && entry.diffused_corp_blueprint_id.as_deref().is_some_and(|bid| {
                                sc_core::v2::ship_pitch::is_ship_titan_chassis(&world, "", bid)
                            });
                        let (fp_cap, hp_cap) = if is_titan {
                            (260_000_000, 750_000_000)
                        } else if entry.creator_yard_id.is_some() {
                            (35_000_000, 95_000_000)
                        } else {
                            (45_000_000, 140_000_000)
                        };
                        assert!(
                            sp.firepower_milli <= fp_cap && sp.max_hp_milli <= hp_cap,
                            "Year {yr} shared tech {} ({:?}, regional={}, titan={is_titan}) compounded past ceiling: fp={} hp={}",
                            entry.entry_id,
                            entry.hull_class,
                            entry.creator_yard_id.is_some(),
                            sp.firepower_milli,
                            sp.max_hp_milli
                        );
                    }
                }
            }

            if yr % 5 == 0 || yr == swarm_year || yr == swarm_year + 2 || yr == years {
                let geo = evaluate_geopolitical_system(&world);
                let (hwars, hpacts) = count_human_wars_and_pacts(&world);
                let living_civs = world
                    .polities
                    .iter()
                    .filter(|(pid, p)| !p.defeated && !is_non_civilized_polity(pid))
                    .count();
                if living_civs >= 3 && world.governance.void_swarm.stage != VoidSwarmStage::BroodInvasion {
                    let max_share = geo
                        .power_by_polity
                        .values()
                        .map(|p| p.power_share_bp)
                        .max()
                        .unwrap_or(0);
                    assert!(
                        max_share <= 8_500,
                        "Year {yr} runaway single-polity power monopoly ({max_share} bp > 85%) detected across {living_civs} living civs"
                    );
                }
                let colonized_sys = world
                    .galaxy
                    .systems
                    .values()
                    .filter(|s| {
                        s.owner_polity
                            .as_deref()
                            .is_some_and(|o| !is_non_civilized_polity(o))
                    })
                    .count();
                let top_civ = geo
                    .power_by_polity
                    .values()
                    .max_by_key(|p| p.power_share_bp)
                    .map(|p| format!("{}({:.1}%)", p.polity_id, p.power_share_bp as f64 / 100.0))
                    .unwrap_or_else(|| "-".to_string());
                let sw = &world.governance.void_swarm;
                let sw_ships = world
                    .assets
                    .ships
                    .values()
                    .filter(|s| {
                        s.hp_milli > 0
                            && s.owner == OwnerId::Polity(VOID_SWARM_POLITY_ID.to_string())
                    })
                    .count();
                let reg_yards = world
                    .contracts
                    .regional_shipyards
                    .yards
                    .values()
                    .filter(|y| !y.is_shutdown_by_crown)
                    .count();
                let parl_cnt = world
                    .governance
                    .regime_book
                    .polities
                    .values()
                    .filter(|r| r.regime == RegimeKind::ParliamentaryRepublic)
                    .count();
                let lego_bps: usize = world
                    .corps
                    .values()
                    .map(|c| c.blueprints.values().filter(|b| b.block_layout.is_some()).count())
                    .sum();
                let flow_ws: usize = world
                    .corps
                    .values()
                    .map(|c| {
                        c.workshops
                            .values()
                            .filter(|w| w.line_mode == ProductionLineMode::DedicatedFlowLine)
                            .count()
                    })
                    .sum();
                let ord_per_yr = ((DAYS_PER_MONTH_V2 - 1) * 12) as usize;
                let slice_start = ordinary_day_latencies_us.len().saturating_sub(ord_per_yr);
                let mut yr_lat = ordinary_day_latencies_us[slice_start..].to_vec();
                yr_lat.sort_unstable();
                let p95 = percentile_us(&yr_lat, 95, 100);

                println!(
                    "Y{yr:03} | {:4} | {:7} | {:8} | {:5} | {:15} | {:2}({:3}m) | {:18}({:3}/{:4}/{:2}) | {:9} | {:8} | {:8} | {:7} | {}ms",
                    living_civs,
                    colonized_sys,
                    hwars,
                    hpacts,
                    top_civ,
                    geo.b2_balancing_coalition.len(),
                    anti_hegemon_coalition_months,
                    sw.stage.as_str(),
                    sw_ships,
                    sw.brood_ships_destroyed_by_civs,
                    sw.planets_devoured,
                    reg_yards,
                    parl_cnt,
                    lego_bps,
                    flow_ws,
                    fmt_us_as_ms(p95),
                );
                if diag_fleet && matches!(yr, 5 | 15 | 20 | 35 | 50 | 100 | 150 | 180 | 205 | 215) {
                    println!("  --- [DIAG-FLEET Y{yr:03}] ---");
                    let mut acct_sums: std::collections::BTreeMap<&'static str, i64> = std::collections::BTreeMap::new();
                    let mut top_accts: Vec<(i64, String)> = Vec::new();
                    for (acc, bal) in &world.ledger.balances {
                        use sc_core::v2::types::AccountId;
                        let tag = match acc {
                            AccountId::Polity(_) => "Polity",
                            AccountId::Corp(_) => "Corp",
                            AccountId::NpcEco(_) => "NpcEco",
                            AccountId::Households(_) => "Households",
                            AccountId::Bank(_) => "Bank",
                            AccountId::Founder(_) => "Founder",
                            AccountId::DomesticCorpPool(_) => "DomPool",
                            AccountId::DomesticFirm(_) => "DomFirm",
                            AccountId::LocalAdmin(_) => "LocalAdmin",
                            AccountId::NobleHouse(_) => "NobleHouse",
                            AccountId::GovernorEstate(_) => "GovEstate",
                            AccountId::SurveyAgency(_) => "SurveyAg",
                            AccountId::Escrow { .. } => "Escrow",
                            AccountId::External => continue,
                        };
                        *acct_sums.entry(tag).or_insert(0) += bal.raw() / 1_000;
                        if bal.raw() >= 5_000_000 {
                            top_accts.push((bal.raw() / 1_000, format!("{acc:?}")));
                        }
                    }
                    top_accts.sort_by(|a, b| b.0.cmp(&a.0));
                    println!("    LEDGER(Cr): {:?}", acct_sums);
                    println!("    TOP_ACCTS(Cr): {:?}", &top_accts[..top_accts.len().min(8)]);
                    for (pid, p) in &world.polities {
                        if is_non_civilized_polity(pid) {
                            continue;
                        }
                        let owner = OwnerId::Polity(pid.clone());
                        let (mut sm, mut cp, mut pwr) = (0usize, 0usize, 0i64);
                        for sh in world.assets.ships.values() {
                            if sh.owner == owner && sh.hp_milli > 0 && matches!(sh.specs.hull_class, sc_core::v2::types::HullClass::Corvette | sc_core::v2::types::HullClass::Destroyer | sc_core::v2::types::HullClass::Cruiser | sc_core::v2::types::HullClass::Battleship) {
                                if sh.specs.hull_class.is_small_screen() { sm += 1; } else { cp += 1; }
                                pwr += sh.specs.firepower_milli;
                            }
                        }
                        let tenders = world.contracts.tenders.values().filter(|t| t.buyer_polity == *pid && matches!(t.status, sc_core::v2::types::RfqStatus::Open | sc_core::v2::types::RfqStatus::CorpQuoted)).count();
                        let procs = world.contracts.procurements.values().filter(|pr| pr.buyer_polity == *pid && pr.status == sc_core::v2::types::ProcurementStatus::Active).count();
                        let sys_cnt = world.galaxy.systems.values().filter(|s| s.owner_polity.as_deref() == Some(pid.as_str())).count();
                        let bal = world.ledger.balance(&sc_core::v2::types::AccountId::Polity(pid.clone())).raw() / 1_000;
                        println!("    POL {pid} def={} sys={sys_cnt} ships={sm}s/{cp}c fp={}k bal={bal}Cr bonds={}/{}Cr tax={}Cr exp={}Cr tenders={tenders} procs={procs}",
                            p.defeated, pwr / 1_000, p.war_bonds_issued.raw()/1_000, p.war_bond_cap.raw()/1_000, p.last_monthly_tax_revenue.raw()/1_000, p.last_monthly_expense.raw()/1_000);
                    }
                    for (cid, c) in &world.corps {
                        let bal = world.ledger.balance(&sc_core::v2::types::AccountId::Corp(cid.clone())).raw() / 1_000;
                        let overdue = sc_core::v2::banking::view(&world, &sc_core::v2::types::Seat::Corp { corp_id: cid.clone() }).map_or(0, |v| v.overdue.raw() / 1_000);
                        let last_rev = c.filings.last().map_or(0, |f| f.revenue.raw() / 1_000);
                        let last_opex = c.filings.last().map_or(0, |f| f.wages_and_opex.raw() / 1_000);
                        println!("    CORP {cid} host={} recv={} bal={bal}Cr wages={}Cr ovd={overdue}Cr div={}Cr jobs={} bays={} rev={last_rev}Cr opex={last_opex}Cr",
                            c.host_polity_id, c.receivership_active, c.wages_payable.raw()/1_000, c.dividend_payable.raw()/1_000, c.shipyard_jobs.len(), c.shipyard_bays);
                    }
                    let mut wild_ships = 0usize;
                    let mut wild_pwr = 0i64;
                    for sh in world.assets.ships.values() {
                        if sh.hp_milli > 0 {
                            if let OwnerId::Polity(ref pid) = sh.owner {
                                if sc_core::v2::wild_factions::is_wild_faction_polity(pid) {
                                    wild_ships += 1;
                                    wild_pwr += sh.specs.firepower_milli;
                                }
                            }
                        }
                    }
                    println!("    WILD active_ships={wild_ships} fp={}k | SWARM stage={} scale={} hives={}",
                        wild_pwr / 1_000, sw.stage.as_str(), sw.dynamic_scale_bp, sw.hive_system_ids.len());
                }
            }
        }
    }

    if world.clock.day != total_days {
        let sw = &world.governance.void_swarm;
        println!(
            "\n[EARLY-HALT-DIAG] day={} (Y{:.1}) reason={:?} | swarm_cycle={} strain={} scale_bp={} intel_bp={} waves={} hives={:?}",
            world.clock.day,
            world.clock.day as f64 / days_per_year as f64,
            world.game_over_reason,
            sw.cycle_count,
            sw.active_strain_id,
            sw.dynamic_scale_bp,
            sw.weakness_intel_bp,
            sw.brood_waves_spawned,
            sw.hive_system_ids,
        );
        for (pid, p) in &world.polities {
            if is_non_civilized_polity(pid) {
                continue;
            }
            let cap_occ = world
                .galaxy
                .systems
                .get(&p.capital_system_id)
                .and_then(|s| s.occupied_by.as_deref())
                .unwrap_or("none");
            let bal = world.ledger.balance(&sc_core::v2::types::AccountId::Polity(pid.clone())).raw() / 1_000;
            println!(
                "  polity {pid} ({}): defeated={} cap={} occ_by={cap_occ} cap_occ_m={} insolv_m={} bal={}Cr",
                p.name, p.defeated, p.capital_system_id, p.capital_occupied_months, p.insolvent_months, bal
            );
        }
        for log in world.logs.iter().filter(|l| l.contains("覆灭") || l.contains("破产") || l.contains("虫潮") || l.contains("变异株系") || l.contains("大远征") || l.contains("圣战")) {
            println!("  LOG: {log}");
        }
    }
    assert_eq!(
        world.clock.day, total_days,
        "Benchmark halted early at day {} / {} (game_over_reason={:?})",
        world.clock.day, total_days, world.game_over_reason
    );

    let wall_secs = t_sim.elapsed().as_secs_f64();
    let mut all_sorted = tick_latencies_us.clone();
    all_sorted.sort_unstable();
    let p50 = percentile_us(&all_sorted, 50, 100);
    let p95 = percentile_us(&all_sorted, 95, 100);
    let p99 = percentile_us(&all_sorted, 99, 100);
    let mut ord_sorted = ordinary_day_latencies_us.clone();
    ord_sorted.sort_unstable();
    let ord_p50 = percentile_us(&ord_sorted, 50, 100);
    let ord_p95 = percentile_us(&ord_sorted, 95, 100);
    let ord_p99 = percentile_us(&ord_sorted, 99, 100);
    let mut mon_sorted = monthly_day_latencies_us.clone();
    mon_sorted.sort_unstable();
    let mon_p50 = percentile_us(&mon_sorted, 50, 100);
    let mon_p95 = percentile_us(&mon_sorted, 95, 100);

    // Count actual LEGO blueprints created across all 7 MegaCorps by classified doctrine
    let mut built_lego_by_doc: [u32; 5] = [0; 5];
    let mut frontier_pairs: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (cid, corp) in &world.corps {
        for bp in corp.blueprints.values() {
            if let Some(ref lay) = bp.block_layout {
                let doc = classify_layout_doctrine(lay);
                built_lego_by_doc[doc.index()] += 1;
            }
        }
        let act: Vec<String> = world
            .contracts
            .patent_ecosystem
            .corp_rd_plans
            .get(cid)
            .map(|pl| {
                let mut gens: Vec<_> = pl
                    .frontiers
                    .iter()
                    .map(|(f, fp)| (*f, fp.own_gen, fp.figure_of_merit_bp, fp.route_id.clone()))
                    .collect();
                gens.sort_by(|a, b| (b.1, b.2).cmp(&(a.1, a.2)));
                gens.into_iter()
                    .take(2)
                    .map(|(f, g, fom, rid)| {
                        format!(
                            "{f:?}:G{g}({}.{:02}x:{rid})",
                            fom / 10_000,
                            (fom % 10_000) / 100
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        frontier_pairs.insert(cid.clone(), act);
    }

    // Governance & economy summary at Year 200
    let mut fief_planets = 0usize;
    let mut gov_planets = 0usize;
    let mut direct_planets = 0usize;
    for (pl_id, pl) in &world.galaxy.planets {
        if pl.stage != ColonizationStage::Operational
            || pl.owner_polity.as_deref().is_none_or(is_non_civilized_polity)
        {
            continue;
        }
        match world.governance.planets.get(pl_id).map(|g| &g.governance) {
            Some(PlanetGovernance::FeudalFief { .. }) => fief_planets += 1,
            Some(PlanetGovernance::AppointedGov { .. }) => gov_planets += 1,
            _ => direct_planets += 1,
        }
    }

    println!("\n=== {years}-YEAR GRAND GAME-THEORY & VOID BIO-SWARM SUMMARY ===");
    println!(
        "Runtime: {:.2}s ({} days) | Ordinary-Day Latency: P50={}ms, P95={}ms, P99={}ms | Monthly-Boundary: P50={}ms, P95={}ms | Combined: P50={}ms, P95={}ms, P99={}ms",
        wall_secs,
        total_days,
        fmt_us_as_ms(ord_p50),
        fmt_us_as_ms(ord_p95),
        fmt_us_as_ms(ord_p99),
        fmt_us_as_ms(mon_p50),
        fmt_us_as_ms(mon_p95),
        fmt_us_as_ms(p50),
        fmt_us_as_ms(p95),
        fmt_us_as_ms(p99)
    );
    println!(
        "Conservation: Post-Genesis External Money Drift = 0 mCr | Human OriginCohort Drift = 0 persons"
    );
    println!(
        "Geopolitics: Pre-Swarm War-Months={} | Anti-Hegemon Coalition-Months={} (Containment War-Months={}) | Swarm Invasion Months={} (During-Swarm Human War-Months={}, TradePact Pair-Months={}) | Post-Swarm War-Months={}",
        pre_swarm_human_war_months,
        anti_hegemon_coalition_months,
        anti_hegemon_containment_war_months,
        swarm_invasion_months,
        during_swarm_human_war_months,
        during_swarm_trade_pact_pair_months,
        post_swarm_human_war_months
    );
    let sw = &world.governance.void_swarm;
    let peacetime_cum_rent: i64 = world
        .assets
        .peacetime_ship_ops
        .values()
        .map(|r| (r.cumulative_rent_income + r.cumulative_upkeep_offset).raw() / 1_000)
        .sum();
    let peacetime_active_ships = world.assets.peacetime_ship_ops.len();
    let human_intel_dossiers = world
        .governance
        .combat_intel
        .iter()
        .filter(|((_, e), d)| e != VOID_SWARM_POLITY_ID && d.wreckage_samples > 0)
        .count();
    println!(
        "Void Bio-Swarm (3-Act Arc): FinalStage={:?} | PeakSwarmSystems={}/{} | WavesSpawned={} | BroodShipsKilledByCivs={} | PlanetsDevoured={} | WeaknessAutopsy={}.{}% (Samples={}) | PeakSwarmPower={} vs FinalCivPower={} (FinalSwarmPower={})",
        sw.stage,
        sw.peak_swarm_systems,
        world.galaxy.systems.len(),
        sw.brood_waves_spawned,
        sw.brood_ships_destroyed_by_civs,
        sw.planets_devoured,
        sw.weakness_intel_bp / 100,
        (sw.weakness_intel_bp % 100) / 10,
        sw.wreckage_samples_collected,
        sw.peak_swarm_power,
        current_civilized_galaxy_fleet_power(&world),
        current_void_swarm_fleet_power(&world),
    );
    println!(
        "Peacetime Dual-Use & Spear-vs-Shield Intel: TrackedShips={} | CumRentAndUpkeepOffset={} Cr | InterHumanWreckageDossiers={}",
        peacetime_active_ships,
        peacetime_cum_rent,
        human_intel_dossiers,
    );
    let gw = &world.governance.ground_warfare;
    let total_ground_standing: i64 = gw
        .planet_forces
        .values()
        .flat_map(|pf| pf.garrison_slices.iter())
        .map(|s| s.heads)
        .sum();
    let total_ground_paladins: i64 = gw
        .planet_forces
        .values()
        .flat_map(|pf| pf.garrison_slices.iter())
        .chain(gw.ship_ground_slices.values().flat_map(|v| v.iter()))
        .filter(|s| s.unit_kind == sc_core::v2::ground_warfare::GroundUnitKind::GenePaladin)
        .map(|s| s.heads)
        .sum();
    let total_ground_embarked: i64 = gw
        .ship_ground_slices
        .values()
        .flat_map(|v| v.iter())
        .map(|s| s.heads)
        .sum();
    println!(
        "Ground & Boarding Multi-Branch Corps: StandingHeads={} | EmbarkedMarineSlices={} | GenePaladins={} | CompletedPlanetaryInvasions={} (HumanLandings={}/Conquests={} WildLandings={}/Conquests={} Liberations={} EnclavePurges={} BranchesFought={}) | ActiveCampaigns={}",
        total_ground_standing,
        total_ground_embarked,
        total_ground_paladins,
        gw.completed_invasions_total,
        gw.human_landings_launched,
        gw.human_conquests_completed,
        gw.wild_landings_launched,
        gw.wild_conquests_completed,
        gw.liberations_completed,
        gw.enclave_purges_completed,
        gw.branches_fought_mask.count_ones(),
        gw.active_campaigns.len(),
    );
    let brd_total = seen_boardings.len();
    let brd_3d = seen_boardings.values().filter(|v| v.0).count();
    let brd_ext_att: u32 = seen_boardings.values().map(|v| v.1 as u32).sum();
    let brd_ext_def: u32 = seen_boardings.values().map(|v| v.2 as u32).sum();
    let brd_mid: u32 = seen_boardings.values().map(|v| v.3 as u32).sum();
    println!(
        "3D Multi-Deck Boarding & External Relief: TotalCampaigns={} (3DMultiDeck={}) | ExtWaves(Att={} / Def={} / MidBattle={}) | Outcomes(Captures={} / Sabotages={} / Destructions={} / Repels={})",
        brd_total,
        brd_3d,
        brd_ext_att,
        brd_ext_def,
        brd_mid,
        boarding_captures,
        boarding_sabotages,
        boarding_destructions,
        boarding_repels,
    );
    let sw_soul_ledger = world
        .governance
        .wild_factions
        .factions
        .get("starweave_court")
        .map(|f| (f.ecological_stock, f.starweave_souls_committed, f.starweave_souls_lost))
        .unwrap_or((0, 0, 0));
    println!(
        "Alien & Living Bio-Ship Telemetry: EligibleSwarmTargets={} | SwarmBoardingLaunches={} | WildAlienBoardings={} | BioSamplesExtracted={} | GalaxyBioExcisionBonusBp={} | WildFlagshipsSeen={} | StarweaveSouls(free={} + committed={} + lost={} = {})",
        seen_eligible_swarm_hulls.len(),
        seen_swarm_boardings.len(),
        seen_wild_boardings.len(),
        world.governance.void_swarm.bio_excision_samples_extracted,
        world.governance.void_swarm.galaxy_bio_excision_bonus_bp,
        seen_wild_flagships.len(),
        sw_soul_ledger.0,
        sw_soul_ledger.1,
        sw_soul_ledger.2,
        sw_soul_ledger.0 + sw_soul_ledger.1 + sw_soul_ledger.2,
    );
    let wf = &world.governance.wild_factions;
    let wf_summary: Vec<String> = wf
        .factions
        .iter()
        .map(|(fid, f)| {
            let ships = world
                .assets
                .ships
                .values()
                .filter(|s| s.hp_milli > 0 && s.owner == OwnerId::Polity(fid.clone()))
                .count();
            let held = sc_core::v2::wild_factions::count_wild_occupied_planets(&world, fid);
            format!(
                "{}(phase={:?},ships={},held={},crusades={},captured={},stock={},raids={},contracts={},purged={})",
                fid,
                f.invasion_phase,
                ships,
                held,
                f.crusades_launched,
                f.planets_captured_total,
                f.ecological_stock,
                f.raids_launched,
                f.contracts_fulfilled,
                f.purged
            )
        })
        .collect();
    println!(
        "Wild Deep-Space Factions (awakened={}, purges={}): {}",
        wf.awakened,
        wf.total_purges_performed,
        if wf_summary.is_empty() {
            "-".to_string()
        } else {
            wf_summary.join(" | ")
        }
    );
    println!(
        "Governance & Stationary-Bandit: TotalPolitiesEver={} | OperationalPlanets(Direct={} / Gov={} / Fief={}) | FoodEncourageTariff-PolityMonths={} | RegionalYards={} (SharedTechEntries={}) | Voyagers={} | TotalBattles={}",
        world.polities.len(),
        direct_planets,
        gov_planets,
        fief_planets,
        food_encourage_polity_months,
        world.contracts.regional_shipyards.yards.len(),
        world
            .contracts
            .regional_shipyards
            .tech_sharing_by_polity
            .values()
            .map(|b| b.entries.len())
            .sum::<usize>(),
        world.governance.voyager_book.charters.len(),
        seen_battle_ids.len(),
    );
    println!(
        "Workshop Scheduling: DedicatedFlowLine Workshop-Months={} vs FlexibleJobShop Workshop-Months={}",
        dedicated_flow_workshop_months, flexible_shop_workshop_months
    );
    println!("PRM+ Non-Transitive Ship Doctrine Choices (Pre-Swarm / Swarm-Crisis / Post-Swarm) & Saved LEGO Blueprints:");
    for d in AiShipDoctrine::ALL {
        let i = d.index();
        println!(
            "  - {:26} ({}): Pre={:4} | Swarm={:4} | Post={:4} | SavedBlueprints={}",
            format!("{d:?}"),
            d.label_zh(),
            doctrine_choice_counts_pre[i],
            doctrine_choice_counts_swarm[i],
            doctrine_choice_counts_post[i],
            built_lego_by_doc[i],
        );
    }
    let vendor_stakes: Vec<String> = world
        .contracts
        .patent_ecosystem
        .vendors
        .values()
        .map(|v| format!("{}:{}bp", v.id, v.corp_equity_bp))
        .collect();
    let rd_summary: Vec<String> = frontier_pairs
        .iter()
        .map(|(cid, fs)| format!("{cid}=>[{}]", fs.join(",")))
        .collect();
    println!(
        "Patent & Vendor Ecosystem: PatentListings={} | Licenses={} | VendorEquity=[{}]",
        world.contracts.patent_ecosystem.listings.len(),
        world.contracts.patent_ecosystem.corp_vendor_licenses.len(),
        vendor_stakes.join(", ")
    );
    println!("7-MegaCorp R&D Specialization: {}", rd_summary.join(" | "));
    println!("7-Civilization Social, Ideological & Constitutional Emergence:");
    let mut distinct_regimes: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let mut active_compact_polities = 0usize;
    let mut living_deity_polities = 0usize;
    let mut appointed_laureate_total = 0usize;
    let mut self_crowned_total = 0usize;
    let mut puppet_regencies_total = 0usize;
    let mut total_purged_houses = 0usize;
    let mut total_strongman_consolidations = 0usize;
    for (pid, pol) in &world.polities {
        if pol.defeated || is_non_civilized_polity(pid) {
            continue;
        }
        let Some(ps) = world.society.polities.get(pid) else {
            continue;
        };
        let reg_st = world.governance.regime_book.polities.get(pid);
        let puppet_active = reg_st.is_some_and(|r| r.puppet_monarch_active);
        let turmoil_stage = reg_st.map(|r| r.turmoil_stage.as_str()).unwrap_or("stable");
        if puppet_active {
            puppet_regencies_total += 1;
        }
        total_purged_houses += reg_st.map(|r| usize::from(r.purged_houses_count)).unwrap_or(0);
        total_strongman_consolidations += reg_st
            .map(|r| usize::from(r.strongman_consolidations))
            .unwrap_or(0);
        let emergent = if puppet_active {
            if turmoil_stage == "regent_terror" {
                "权臣恐怖摄政制".to_string()
            } else {
                "权臣傀儡摄政制".to_string()
            }
        } else {
            ps.charter.emergent_title_zh(
                ps.wings.living_deity_proclaimed,
                ps.runtime.silicon_coprocessor_online,
            )
        };
        distinct_regimes.insert(emergent.clone());
        let grand_title = ps.wings.sovereign_grand_title_zh(&pol.name);
        if ps.wings.living_deity_proclaimed {
            living_deity_polities += 1;
        }
        let self_cnt = ps.wings.self_held_title_count() as usize;
        self_crowned_total += self_cnt;
        let app_laur = ps
            .wings
            .laureate_seats
            .values()
            .filter(|s| matches!(s, sc_core::v2::society::CeremonialSeatState::Appointed { .. }))
            .count();
        appointed_laureate_total += app_laur;
        let compact_str = match ps.active_compact.as_ref().filter(|c| c.active) {
            Some(c) => {
                active_compact_polities += 1;
                format!("Active({}pl/{}h)", c.signatory_planets.len(), c.signatory_houses.len())
            }
            None => "None".to_string(),
        };
        let mut tot_civ = 0i64;
        let mut tot_lit = 0i64;
        let mut tot_sk = 0i64;
        let mut p_acc: BTreeMap<String, (u64, u64)> = BTreeMap::new();
        for pl in world.galaxy.planets.values() {
            if pl.stage != ColonizationStage::Operational
                || pl.owner_polity.as_deref() != Some(pid.as_str())
            {
                continue;
            }
            if let Some(sv) = world.society.strata.planet_civilians.get(&pl.id) {
                tot_civ += sv.total();
                tot_lit += sv.literate + sv.skilled + sv.researcher;
                tot_sk += sv.skilled + sv.researcher;
            }
            if let Some(adopts) = ps.planet_adoptions.get(&pl.id) {
                for (vid, e) in adopts {
                    let en = p_acc.entry(vid.clone()).or_insert((0, 0));
                    en.0 += u64::from(e.x_bp);
                    en.1 += 1;
                }
            }
        }
        let lit_pct = if tot_civ > 0 { (tot_lit * 100) / tot_civ } else { 0 };
        let sk_pct = if tot_civ > 0 { (tot_sk * 100) / tot_civ } else { 0 };
        let mut top_pr: Vec<(u64, String)> = p_acc
            .into_iter()
            .map(|(vid, (s, c))| {
                let lbl = ps
                    .practice_versions
                    .get(&vid)
                    .map(|v| v.label_zh.as_str())
                    .unwrap_or(vid.as_str());
                (s / c.max(1), lbl.to_string())
            })
            .collect();
        top_pr.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        let top_pr_str: Vec<String> = top_pr
            .into_iter()
            .take(3)
            .map(|(x, lbl)| format!("{lbl}({}%)", x / 100))
            .collect();
        let top_asc = ps
            .ascension_routes
            .values()
            .max_by_key(|r| (r.eligible as u8, r.covered_layers, r.tag_coverage_bp))
            .map(|r| {
                let blk_s = if r.blockers_zh.is_empty() {
                    String::new()
                } else {
                    format!(",卡={}", r.blockers_zh.join(";"))
                };
                format!(
                    "{}[{}/3层,思潮{}%,物质{}%,就绪={}{}]",
                    r.label_zh,
                    r.covered_layers,
                    r.tag_coverage_bp / 100,
                    r.material_coverage_bp / 100,
                    r.eligible,
                    blk_s
                )
            })
            .unwrap_or_else(|| "-".to_string());
        let filled_min = ps
            .charter
            .minister_seats
            .iter()
            .filter(|m| m.holder_id.is_some())
            .count();
        println!(
            "  - {:12} | 政体={:<10} | 路线={:<23} | 偏好={:<11} | 内阁={}/{} 通道={}+{} | 契约={:<12} | 识字/技工={}%/{}% | 桂冠/自封={}/{} | 思潮=[{}] | 飞升={} | 御号={}",
            pid,
            emergent,
            if ps.directive.focus.is_empty() { "balanced_feudal" } else { ps.directive.focus.as_str() },
            ps.dynasty_preference,
            filled_min,
            ps.charter.minister_seats.len(),
            ps.runtime.crown_channels_total,
            ps.runtime.minister_channels_total,
            compact_str,
            lit_pct,
            sk_pct,
            app_laur,
            self_cnt,
            top_pr_str.join(" / "),
            top_asc,
            grand_title,
        );
    }
    println!(
        "  => Constitutional Diversity Summary: DistinctRegimes={} ({:?}) | ActiveCompacts={} | LivingDeities={} | PuppetRegencies={} | PurgedHouses={} | StrongmanConsolidations={} | AppointedLaureates={} | SelfCrownedTitles={}",
        distinct_regimes.len(),
        distinct_regimes,
        active_compact_polities,
        living_deity_polities,
        puppet_regencies_total,
        total_purged_houses,
        total_strongman_consolidations,
        appointed_laureate_total,
        self_crowned_total,
    );
    let mut tot_maint_hulls = 0u32;
    let mut tot_active_parts = 0u32;
    let mut tot_vendor_parts = 0u32;
    let mut tot_destroyed_or_scrapped = 0u32;
    let mut cum_sla_rev_cr = 0i64;
    let mut cum_vendor_upkeep_cr = 0i64;
    let mut cum_inhouse_service_cr = 0i64;
    for corp in world.corps.values() {
        let ms = &corp.science.maintenance_summary;
        tot_maint_hulls += ms.active_maintained_hulls;
        tot_active_parts += ms.active_maintained_parts;
        tot_vendor_parts += ms.vendor_sourced_active_parts;
        tot_destroyed_or_scrapped += ms.destroyed_or_scrapped_parts_total;
        cum_sla_rev_cr += ms.cumulative_sla_revenue.raw() / 1_000;
        cum_vendor_upkeep_cr += ms.cumulative_vendor_part_upkeep.raw() / 1_000;
        cum_inhouse_service_cr += ms.cumulative_inhouse_service_cost.raw() / 1_000;
    }
    println!(
        "Fleet SLA & Installed-Part Lifecycle: ActiveMaintainedHulls={} | ActiveMaintainedParts={} (VendorSourced={}) | DestroyedOrScrappedParts={} | CumSlaRevenue={} Cr | CumVendorPartUpkeep={} Cr | CumInhouseServiceCost={} Cr",
        tot_maint_hulls,
        tot_active_parts,
        tot_vendor_parts,
        tot_destroyed_or_scrapped,
        cum_sla_rev_cr,
        cum_vendor_upkeep_cr,
        cum_inhouse_service_cr,
    );

    // P1 400-Year Recurring Dual-Tier Crises & Starweave Sister-Ark Conservation Report
    let wf = &world.governance.wild_factions;
    let wf_summary: Vec<String> = wf
        .factions
        .values()
        .map(|f| {
            format!(
                "{}(crusades={},resurg={},purged={},held_cap={})",
                f.kind.polity_id(),
                f.crusades_launched,
                f.resurgence_count,
                f.purged,
                f.planets_captured_total
            )
        })
        .collect();
    let sw_soul_ok = wf
        .factions
        .get("starweave_court")
        .map(|f| {
            let sum = f.ecological_stock + f.starweave_souls_committed + f.starweave_souls_lost;
            (sum == f.starweave_total_ark_pool, sum, f.starweave_total_ark_pool)
        })
        .unwrap_or((true, 0, 0));
    println!(
        "P1 Recurring Crises (JSON+Lua): SwarmCycles={} (PurgedCycles={} TotalWaves={} Strain={} NextTriggerM={:?} ScaleBp={} Devoured={} PendingRecover={}) | WildResurgences={} WildScaleBp={} PeakPower={} | StarweaveSouls={}/{} (ok={}) | DailyLuaCalls={}",
        sw.cycle_count,
        sw.total_cycles_purged,
        sw.total_waves_all_cycles,
        if sw.active_strain_id.is_empty() { "default" } else { sw.active_strain_id.as_str() },
        sw.next_trigger_month,
        sw.dynamic_scale_bp,
        sw.planets_devoured,
        sw.devoured_planet_recovery_month.len(),
        wf.total_resurgences,
        wf.last_wild_power_scale_bp,
        wf.peak_galactic_composite_power,
        sw_soul_ok.1,
        sw_soul_ok.2,
        sw_soul_ok.0,
        world.daily_lua_calls,
    );
    println!("Wild Rotation Breakdown: {}", wf_summary.join(" | "));
    assert!(sw_soul_ok.0, "Starweave Sister-Ark soul conservation drifted!");
    assert_eq!(world.daily_lua_calls, 0, "Daily hot loop MUST execute 0 Lua calls!");

    if profile_phases {
        let d = phase_timings.days_profiled.max(1);
        println!(
            "\n[PHASE_PROFILE] days={} | corp={:.2}s({}us/d) | mil={:.2}s({}us/d) | board={:.2}s({}us/d) | ground={:.2}s({}us/d) | scity={:.2}s({}us/d) | reg_cmb={:.2}s({}us/d) | peace={:.2}s({}us/d) | wsys={:.2}s({}us/d) | wild_sw={:.2}s({}us/d) | ai_react={:.2}s({}us/d) | ai_gnd={:.2}s({}us/d) | ai_apply={:.2}s({}us/d) | bank={:.2}s({}us/d) | month={:.2}s",
            d,
            phase_timings.corp_us as f64 / 1e6, phase_timings.corp_us / d,
            phase_timings.military_us as f64 / 1e6, phase_timings.military_us / d,
            phase_timings.boarding_us as f64 / 1e6, phase_timings.boarding_us / d,
            phase_timings.ground_us as f64 / 1e6, phase_timings.ground_us / d,
            phase_timings.space_city_us as f64 / 1e6, phase_timings.space_city_us / d,
            phase_timings.regional_combat_us as f64 / 1e6, phase_timings.regional_combat_us / d,
            phase_timings.peacetime_policy_us as f64 / 1e6, phase_timings.peacetime_policy_us / d,
            phase_timings.world_systems_us as f64 / 1e6, phase_timings.world_systems_us / d,
            phase_timings.wild_swarm_us as f64 / 1e6, phase_timings.wild_swarm_us / d,
            phase_timings.ai_react_us as f64 / 1e6, phase_timings.ai_react_us / d,
            phase_timings.ai_ground_us as f64 / 1e6, phase_timings.ai_ground_us / d,
            phase_timings.ai_apply_us as f64 / 1e6, phase_timings.ai_apply_us / d,
            phase_timings.banking_us as f64 / 1e6, phase_timings.banking_us / d,
            phase_timings.month_boundary_us as f64 / 1e6,
        );
        let m = (d / 30).max(1);
        println!(
            "[MONTH_PROFILE] months={} | pre_econ={:.2}s({}us/m) | planetary={:.2}s({}us/m) | gov_pol={:.2}s({}us/m) | corp_mkt={:.2}s({}us/m) | vassal_ai={:.2}s({}us/m) | vic3={:.2}s({}us/m) | pitch_scity={:.2}s({}us/m) | patent_voy={:.2}s({}us/m) | reg_rebel={:.2}s({}us/m) | crises={:.2}s({}us/m) | sci_ai={:.2}s({}us/m) | plan_ai={:.2}s({}us/m) | apply_ai={:.2}s({}us/m) | flush_narr={:.2}s({}us/m)",
            m,
            phase_timings.m_pre_econ_us as f64 / 1e6, phase_timings.m_pre_econ_us / m,
            phase_timings.m_planetary_us as f64 / 1e6, phase_timings.m_planetary_us / m,
            phase_timings.m_gov_policy_us as f64 / 1e6, phase_timings.m_gov_policy_us / m,
            phase_timings.m_corp_mkt_us as f64 / 1e6, phase_timings.m_corp_mkt_us / m,
            phase_timings.m_vassal_ai_us as f64 / 1e6, phase_timings.m_vassal_ai_us / m,
            phase_timings.m_vic3_us as f64 / 1e6, phase_timings.m_vic3_us / m,
            phase_timings.m_pitch_scity_us as f64 / 1e6, phase_timings.m_pitch_scity_us / m,
            phase_timings.m_patent_voy_us as f64 / 1e6, phase_timings.m_patent_voy_us / m,
            phase_timings.m_reg_rebel_us as f64 / 1e6, phase_timings.m_reg_rebel_us / m,
            phase_timings.m_crises_us as f64 / 1e6, phase_timings.m_crises_us / m,
            phase_timings.m_sci_ai_us as f64 / 1e6, phase_timings.m_sci_ai_us / m,
            phase_timings.m_plan_ai_us as f64 / 1e6, phase_timings.m_plan_ai_us / m,
            phase_timings.m_apply_ai_us as f64 / 1e6, phase_timings.m_apply_ai_us / m,
            phase_timings.m_flush_narr_us as f64 / 1e6, phase_timings.m_flush_narr_us / m,
        );
    }

    // 14-Commodity Prices/Inventory & 11-Sector Industrial Health + MegaCorp/Polity Shipbuild Telemetry
    {
        let mut res_prices: std::collections::BTreeMap<&str, Vec<i64>> =
            std::collections::BTreeMap::new();
        for dm in world.markets.domestic.values() {
            for (r, p) in &dm.prices {
                res_prices.entry(r.as_str()).or_default().push(p.raw());
            }
        }
        let mut res_inv: std::collections::BTreeMap<String, i64> =
            std::collections::BTreeMap::new();
        let mut sec_stats: std::collections::BTreeMap<
            sc_core::v2::types::FirmSector,
            (u32, i64, i64),
        > = std::collections::BTreeMap::new();
        for pl in world.galaxy.planets.values() {
            if pl.stage != sc_core::v2::types::ColonizationStage::Operational {
                continue;
            }
            for (&sec, f) in &pl.dev.firms {
                let ent = sec_stats.entry(sec).or_insert((0, 0, 0));
                ent.0 += 1;
                ent.1 += f.installed_scale.raw();
                ent.2 += f.last_utilization_bp as i64;
                for (r, q) in &f.output_inventory {
                    *res_inv.entry(r.clone()).or_insert(0) += q.raw();
                }
            }
        }
        let base_prices = world
            .data()
            .merged_json_root
            .pointer("/economy/finance_contracts_supply/default_market_prices_milli")
            .and_then(|v| v.as_object());
        let mut c_parts = Vec::new();
        for (r, mut ps) in res_prices {
            ps.sort_unstable();
            let med = ps[ps.len() / 2];
            let bp = base_prices
                .and_then(|o| o.get(r))
                .and_then(|v| v.as_i64())
                .unwrap_or(1_000)
                .max(1);
            let inv_u = res_inv.get(r).copied().unwrap_or(0) / 1_000;
            c_parts.push(format!("{r}:{:.1}({}%/inv={inv_u})", med as f64 / 1000.0, med * 100 / bp));
        }
        println!("14-Commodity Market Health: {}", c_parts.join(" | "));
        let mut s_parts = Vec::new();
        for (sec, (cnt, scale_m, util_sum)) in sec_stats {
            let avg_u = if cnt > 0 { util_sum / (cnt as i64 * 100) } else { 0 };
            s_parts.push(format!("{}(n={},sc={},util={}%)", sec.key(), cnt, scale_m / 1000, avg_u));
        }
        println!("11-Sector Capacity Health: {}", s_parts.join(" | "));
        let open_tenders = world
            .contracts
            .tenders
            .values()
            .filter(|t| {
                matches!(
                    t.status,
                    sc_core::v2::types::RfqStatus::Open | sc_core::v2::types::RfqStatus::CorpQuoted
                )
            })
            .count();
        let active_orders = world
            .contracts
            .procurements
            .values()
            .filter(|o| o.status == sc_core::v2::types::ProcurementStatus::Active)
            .count();
        let mut corp_parts = Vec::new();
        for (cid, c) in &world.corps {
            let cash = world
                .ledger
                .balance(&sc_core::v2::types::AccountId::Corp(cid.clone()))
                .raw()
                / 1_000;
            let q_len = c.shipyard_jobs.len();
            let inv_m = world
                .assets
                .stock(
                    &sc_core::v2::types::OwnerId::Corp(cid.clone()),
                    &sc_core::v2::types::LocationId::System(c.hq_system_id.clone()),
                    &sc_core::v2::types::ItemKey::resource("machinery"),
                    None,
                )
                .raw()
                / 1_000;
            let inv_ai = world
                .assets
                .stock(
                    &sc_core::v2::types::OwnerId::Corp(cid.clone()),
                    &sc_core::v2::types::LocationId::System(c.hq_system_id.clone()),
                    &sc_core::v2::types::ItemKey::resource("ai_cores"),
                    None,
                )
                .raw()
                / 1_000;
            let inv_al = world
                .assets
                .stock(
                    &sc_core::v2::types::OwnerId::Corp(cid.clone()),
                    &sc_core::v2::types::LocationId::System(c.hq_system_id.clone()),
                    &sc_core::v2::types::ItemKey::resource("alloys"),
                    None,
                )
                .raw()
                / 1_000;
            corp_parts.push(format!(
                "{cid}(cash={cash}Cr,recv={},deliv={},q={q_len},al={inv_al},mch={inv_m},ai={inv_ai})",
                c.receivership_active as u8, c.total_deliveries
            ));
        }
        println!(
            "Shipbuilding Pipeline (openRFQs={open_tenders}, activeOrders={active_orders}): {}",
            corp_parts.join(" | ")
        );
        let mut pol_parts = Vec::new();
        for (pid, pol) in &world.polities {
            if pol.defeated || is_non_civilized_polity(pid) {
                continue;
            }
            let cash = world
                .ledger
                .balance(&sc_core::v2::types::AccountId::Polity(pid.clone()))
                .raw()
                / 1_000;
            let hh = world
                .ledger
                .balance(&sc_core::v2::types::AccountId::Households(pid.clone()))
                .raw()
                / 1_000;
            let y_jobs: usize = world
                .contracts
                .regional_shipyards
                .yards
                .values()
                .filter(|y| &y.polity_id == pid)
                .map(|y| y.active_jobs.len())
                .sum();
            let warships = world
                .assets
                .ships
                .values()
                .filter(|s| {
                    s.hp_milli > 0
                        && sc_core::v2::military::is_warship(s.specs.hull_class)
                        && matches!(&s.owner, sc_core::v2::types::OwnerId::Polity(p) if p == pid)
                })
                .count();
            let mut pol_pop = 0i64;
            let mut pol_ann_w = 0i128;
            for pl in world.galaxy.planets.values() {
                if pl.owner_polity.as_deref() == Some(pid.as_str())
                    && pl.stage == sc_core::v2::types::ColonizationStage::Operational
                {
                    let p = pl.population.max(0);
                    pol_pop += p;
                    pol_ann_w += i128::from(p) * i128::from(pl.dev.economy.demographics.annualized_natural_bp);
                }
            }
            let pol_ann_pct = if pol_pop > 0 {
                (pol_ann_w / i128::from(pol_pop)) as f64 / 100.0
            } else {
                0.0
            };
            let pop_yi = (pol_pop as f64) * (sc_core::v2::types::PERSONS_PER_POP as f64) / 100_000_000.0;
            pol_parts.push(format!(
                "{pid}(pop={pop_yi:.1}亿[{pol_ann_pct:+.2}%/y],cash={cash}Cr,hh={hh}Cr,bonds={}/{},tax={},ships={warships},ryJobs={y_jobs})",
                pol.war_bonds_issued.raw() / 1_000,
                pol.war_bond_cap.raw() / 1_000,
                pol.last_monthly_tax_revenue.raw() / 1_000
            ));
        }
        println!("Polity Treasury & Fleet Health: {}", pol_parts.join(" | "));
        if sw.stage != VoidSwarmStage::Purged {
            println!("  [DIAG-ORDERS] active procurements:");
            for (oid, o) in &world.contracts.procurements {
                if o.status == sc_core::v2::types::ProcurementStatus::Active {
                    println!(
                        "    order={oid} buyer={} seller={} hull={:?} price={}Cr mode={:?} lots={} deadline_d={}",
                        o.buyer_polity,
                        o.seller_id,
                        o.hull_class,
                        o.total_price.raw() / 1_000,
                        o.settlement_mode,
                        o.lots.len(),
                        o.deadline_day
                    );
                }
            }
            let mut rfq_by_buyer: std::collections::BTreeMap<String, usize> =
                std::collections::BTreeMap::new();
            for t in world.contracts.tenders.values() {
                if matches!(
                    t.status,
                    sc_core::v2::types::RfqStatus::Open | sc_core::v2::types::RfqStatus::CorpQuoted
                ) {
                    *rfq_by_buyer.entry(t.buyer_polity.clone()).or_insert(0) += 1;
                }
            }
            println!("  [DIAG-RFQS] open/quoted by buyer: {:?}", rfq_by_buyer);
            for (cid, c) in &world.corps {
                let hq = world.galaxy.systems.get(&c.hq_system_id);
                let hq_occ = hq.and_then(|s| s.occupied_by.as_deref()).unwrap_or("none");
                let hq_blk = hq.map(|s| s.blockaded_days).unwrap_or(0);
                let hq_own = hq.and_then(|s| s.owner_polity.as_deref()).unwrap_or("none");
                println!(
                    "  [DIAG-CORP] {cid} host={} hq={} (own={hq_own},occ={hq_occ},blk={hq_blk}) susp_until_m={} m={} fjobs={} wtasks={} sjobs={}",
                    c.host_polity_id,
                    c.hq_system_id,
                    c.matching_suspended_until_month,
                    world.clock.month_index(),
                    c.factory_jobs.len(),
                    c.workshop_tasks.len(),
                    c.shipyard_jobs.len()
                );
                if hq_blk > 0 {
                    for (bpid, bpol) in &world.polities {
                        for bf in bpol.fleets.values() {
                            if !bf.ship_ids.is_empty() && bf.system_id == c.hq_system_id {
                                let dip = bpol.diplomacy.get(hq_own);
                                let h_st = bf.owner_house.as_ref().and_then(|h| world.governance.houses.get(h)).map(|h| h.stance);
                                println!(
                                    "    [BLK-FLEET @ {}] pol={bpid} fid={} house={:?}({:?}) ships={} dip_vs_hq={:?}",
                                    c.hq_system_id, bf.id, bf.owner_house, h_st, bf.ship_ids.len(), dip
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    if sw.stage != VoidSwarmStage::Purged {
        println!("\n[DIAG] Void Bio-Swarm still active ({:?}):", sw.stage);
        for b in &world.battles {
            println!(
                "  ActiveBattle {} @ {}: {} vs {} (rounds={})",
                b.id, b.system_id, b.attacker_polity, b.defender_polity, b.rounds
            );
        }
        if let Some(sw_pol) = world.polities.get(VOID_SWARM_POLITY_ID) {
            for flt in sw_pol.fleets.values() {
                if flt.ship_ids.is_empty() {
                    continue;
                }
                let sys = world.galaxy.systems.get(&flt.system_id);
                let owner = sys.and_then(|s| s.owner_polity.as_deref()).unwrap_or("none");
                let occ = sys.and_then(|s| s.occupied_by.as_deref()).unwrap_or("none");
                let sb_hp = sys.map(|s| s.starbase_hp).unwrap_or(0);
                println!(
                    "  SwarmFleet {} @ {} (owner={owner}, occ={occ}, sb_hp={sb_hp}): ships={} route_len={}",
                    flt.id, flt.system_id, flt.ship_ids.len(), flt.route.len()
                );
            }
        }
        for (pid, pol) in &world.polities {
            if pol.defeated || is_non_civilized_polity(pid) {
                continue;
            }
            for flt in pol.fleets.values() {
                if flt.owner_house.is_some() || flt.ship_ids.is_empty() {
                    continue;
                }
                let mut ready = 0usize;
                let mut low_hp = 0usize;
                let mut imm_cnt = 0usize;
                let mut min_fuel = 10_000u32;
                let mut min_rem_dv = i64::MAX;
                let mut min_max_dv = i64::MAX;
                for sid in &flt.ship_ids {
                    if let Some(sh) = world.assets.ships.get(sid) {
                        if sh.crew_assigned < sh.specs.crew_min {
                            continue;
                        }
                        ready += 1;
                        if sh.hp_milli * 100 < sh.specs.max_hp_milli.max(1) * 45 {
                            low_hp += 1;
                        }
                        if sc_core::v2::regional_combat::compute_ship_combat_modifiers(&world, sid)
                            .immobilized
                        {
                            imm_cnt += 1;
                        }
                        min_fuel = min_fuel.min(sh.fuel_ratio_bp);
                        min_rem_dv = min_rem_dv.min(sh.remaining_dv_milli);
                        min_max_dv = min_max_dv.min(sh.specs.delta_v_milli);
                    }
                }
                let fsys = world.galaxy.systems.get(&flt.system_id);
                let f_own = fsys.and_then(|s| s.owner_polity.as_deref()).unwrap_or("none");
                let f_occ = fsys.and_then(|s| s.occupied_by.as_deref()).unwrap_or("none");
                let f_orb = fsys.and_then(|s| s.orbital_control_by.as_deref()).unwrap_or("none");
                let f_blk = fsys.map(|s| s.blockaded_days).unwrap_or(0);
                let dest = flt.route.last().map(String::as_str).unwrap_or("none");
                let dsys = flt.route.last().and_then(|d| world.galaxy.systems.get(d));
                let d_own = dsys.and_then(|s| s.owner_polity.as_deref()).unwrap_or("none");
                let d_occ = dsys.and_then(|s| s.occupied_by.as_deref()).unwrap_or("none");
                let d_orb = dsys.and_then(|s| s.orbital_control_by.as_deref()).unwrap_or("none");
                let d_blk = dsys.map(|s| s.blockaded_days).unwrap_or(0);
                println!(
                    "  CivFleet {pid}/{} @ {}(own={f_own},occ={f_occ},orb={f_orb},blk={f_blk}): total={} ready={ready} low_hp={low_hp} imm={imm_cnt} min_fuel={min_fuel} min_rem_dv={min_rem_dv} tdays={} route_len={} dest={dest}(own={d_own},occ={d_occ},orb={d_orb},blk={d_blk})",
                    flt.id, flt.system_id, flt.ship_ids.len(), flt.travel_days_left, flt.route.len()
                );
            }
        }
    }
    if built_lego_by_doc[AiShipDoctrine::AntiSwarmThermalSweeper.index()] == 0 {
        println!("\n[DIAG] AntiSwarmThermalSweeper SavedBlueprints=0:");
        for (cid, corp) in &world.corps {
            let (thr, prm) = evaluate_corp_prm_plus_from_world(&world, corp);
            let cmds = sc_core::v2::ai_corp_game::plan_corp_prm_plus_ship_design_and_sales_month(&world, corp);
            let design_cmds: Vec<_> = cmds
                .iter()
                .filter_map(|(_, c)| match c {
                    sc_core::v2::types::SeatCommand::DesignMacroBlockBlueprint { name, layout, blueprint_id } => {
                        Some((name.clone(), classify_layout_doctrine(layout), blueprint_id.clone()))
                    }
                    _ => None,
                })
                .collect();
            let yards: Vec<_> = corp.assembly_yards.iter().map(|(k, y)| format!("{k:?}:{}", y.berths)).collect();
            println!(
                "  {cid}: recv={} div={} d_star={:?} bio_thr={} yards=[{}] design_cmds={:?}",
                corp.receivership_active,
                corp.dividend_payable.raw(),
                prm.chosen_doctrine,
                thr.bio_swarm_share_bp,
                yards.join(","),
                design_cmds
            );
        }
    }
}
