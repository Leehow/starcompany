//! StarCompany V2 Master Engine: deterministic bootstrap, authorized command dispatch,
//! pure-Rust 0-Lua daily tick, Monthly 1st macro settlement, and 120-month headless benchmark.

use std::collections::{BTreeMap, BTreeSet};

use crate::hooks::CoreError;
use crate::milli::Milli;
use crate::v2::ai::{self, V2AiWeights};
use crate::v2::contracts;
use crate::v2::corp_industry;
use crate::v2::corp_logistics;
use crate::v2::corp_science;
use crate::v2::galaxy_gen::generate_galaxy_with_data;
use crate::v2::governance;
use crate::v2::ledger::{AssetRegistry, Ledger};
use crate::v2::military;
use crate::v2::survey;
use crate::v2::types::{
    AccountId, BlueprintV2, ColonizationStage, CommandEnvelope, CommandReceipt, ContractBook,
    ControllerKind, CorpRdProject, CorpState, DetRng, DiplomaticState, ExternalTxKind,
    FleetDoctrine, FleetV2, GalaxySpec, GovernanceBook, HullClass, IdAllocator, ImperialCharter,
    ItemKey, LocationId, OwnerId, PlanetaryResourceRouting, PlanetGovRecord, PlanetGovernance,
    PlanetPopPool, PolityState, Seat, SeatCommand, ShipInstance, SimClock, V2RulesConfig,
    Vic3FiscalPolicy, WorldV2, DAYS_PER_MONTH_V2, PERSONS_PER_POP, V2_SCHEMA_VERSION,
};
use crate::v2::vic3_economy;

pub fn new_world_v2(
    room_id: String,
    spec: &GalaxySpec,
    lord_name: String,
    corp_name: String,
    lord_is_ai: bool,
    corp_is_ai: bool,
    rules_cfg: V2RulesConfig,
) -> Result<WorldV2, CoreError> {
    let base_data = sc_v2_data::types::CompiledV2Data::official_base();
    let _ = crate::v2::policy_host::official_base_luts();
    let base_luts = super::policy_host::official_base_luts();
    new_world_v2_with_bundle(
        room_id,
        spec,
        lord_name,
        corp_name,
        lord_is_ai,
        corp_is_ai,
        rules_cfg,
        base_data,
        base_luts,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn new_world_v2_with_bundle(
    room_id: String,
    spec: &GalaxySpec,
    lord_name: String,
    corp_name: String,
    lord_is_ai: bool,
    corp_is_ai: bool,
    rules_cfg: V2RulesConfig,
    base_data: std::sync::Arc<sc_v2_data::types::CompiledV2Data>,
    base_luts: std::sync::Arc<sc_v2_data::ops::lut::BakedLutBank>,
) -> Result<WorldV2, CoreError> {
    let mut ids = IdAllocator::new();
    let (mut galaxy, cap_sys_ids) = generate_galaxy_with_data(&base_data, spec, &mut ids)?;
    let mut rng = DetRng::from_parts(&spec.map_seed, "world_v2_boot", 1);
    let rng_secret = format!("{:016x}{:016x}", rng.next_u64(), rng.next_u64());

    let empire_palette: Vec<(String, String)> = base_data
        .section("/rules/genesis_and_engine/empire_palette")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|item| {
                    Some((
                        item.get("name")?.as_str()?.to_string(),
                        item.get("color")?.as_str()?.to_string(),
                    ))
                })
                .collect()
        })
        .filter(|v: &Vec<_>| !v.is_empty())
        .ok_or_else(|| CoreError::InvalidAction("缺少 genesis_and_engine.empire_palette".into()))?;
    let corp_palette: Vec<String> = base_data
        .section("/rules/genesis_and_engine/corp_palette")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect()
        })
        .filter(|v: &Vec<_>| !v.is_empty())
        .ok_or_else(|| CoreError::InvalidAction("缺少 genesis_and_engine.corp_palette".into()))?;

    let cap_pop = base_data.i64_at("/rules/genesis_and_engine/genesis_balances/capital_pop", 2_400);
    let player_treasury_cr =
        base_data.i64_at("/rules/genesis_and_engine/genesis_balances/player_treasury_cr", 26_000);
    let ai_treasury_cr =
        base_data.i64_at("/rules/genesis_and_engine/genesis_balances/ai_treasury_cr", 22_000);
    let households_cr =
        base_data.i64_at("/rules/genesis_and_engine/genesis_balances/households_cr", 14_000);
    let dom_corp_pool_cr = base_data.i64_at(
        "/rules/genesis_and_engine/genesis_balances/domestic_corp_pool_cr",
        3_500,
    );
    let corp_cash_cr =
        base_data.i64_at("/rules/genesis_and_engine/genesis_balances/corp_cash_cr", 6_500);
    let npc_eco_cash_cr =
        base_data.i64_at("/rules/genesis_and_engine/genesis_balances/npc_eco_cash_cr", 4_000);
    let war_bond_cap_cr =
        base_data.i64_at("/rules/genesis_and_engine/genesis_balances/war_bond_cap_cr", 8_000);
    let cap_reserve_persons = base_data.i64_at(
        "/rules/genesis_and_engine/genesis_balances/capital_reserve_persons",
        2_000_000,
    );
    let frontier_reserve_persons = base_data.i64_at(
        "/rules/genesis_and_engine/genesis_balances/frontier_reserve_persons",
        500_000,
    );
    let shipyard_bays =
        base_data.u32_at("/rules/genesis_and_engine/genesis_balances/shipyard_bays", 3);
    let labor_per_day_per_bay = base_data.u32_at(
        "/rules/genesis_and_engine/genesis_balances/labor_per_day_per_bay",
        30,
    );
    let rd_team_capacity =
        base_data.u32_at("/rules/genesis_and_engine/genesis_balances/rd_team_capacity", 3);

    let starter_stocks: Vec<(String, i64)> = base_data
        .section("/rules/genesis_and_engine/starter_market_stocks")
        .and_then(|v| v.as_object())
        .map(|obj| {
            obj.iter()
                .filter_map(|(k, val)| Some((k.clone(), val.as_i64()?)))
                .collect()
        })
        .unwrap_or_default();
    let starter_retreat_bp = base_data.u32_at(
        "/rules/genesis_and_engine/starter_fleet/retreat_threshold_bp",
        3_500,
    );
    let starter_ships_cfg: Vec<(String, HullClass, i64)> = base_data
        .section("/rules/genesis_and_engine/starter_fleet/ships")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|item| {
                    let sname = item.get("name")?.as_str()?.to_string();
                    let hc: HullClass = serde_json::from_value(item.get("hull")?.clone()).ok()?;
                    let ammo = item.get("deck_ammo").and_then(|x| x.as_i64()).unwrap_or(22_000);
                    Some((sname, hc, ammo))
                })
                .collect()
        })
        .unwrap_or_default();
    let starter_bp_templates: Vec<(String, String, HullClass, String, u8, String)> = base_data
        .section("/rules/genesis_and_engine/starter_blueprints")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|item| {
                    let id = item.get("id")?.as_str()?.to_string();
                    let nm = item.get("name")?.as_str()?.to_string();
                    let hc: HullClass = serde_json::from_value(item.get("hull")?.clone()).ok()?;
                    let role = item.get("role")?.as_str()?.to_string();
                    let auto_tier =
                        item.get("auto_tier").and_then(|x| x.as_u64()).unwrap_or(0) as u8;
                    let proc_id = item.get("process_id")?.as_str()?.to_string();
                    Some((id, nm, hc, role, auto_tier, proc_id))
                })
                .collect()
        })
        .unwrap_or_default();
    let rd_project_templates: Vec<CorpRdProject> = base_data
        .section("/rules/genesis_and_engine/legacy_rd_projects/projects")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|item| {
                    Some(CorpRdProject {
                        id: item.get("id")?.as_str()?.to_string(),
                        name: item.get("name")?.as_str()?.to_string(),
                        discipline: item.get("discipline")?.as_str()?.to_string(),
                        work_required: Milli::from_int(item.get("work_required_cr")?.as_i64()?),
                        progress: Milli::ZERO,
                        assigned_teams: 0,
                        monthly_cost: Milli::from_int(item.get("monthly_cost_cr")?.as_i64()?),
                        completed: false,
                        unlock_tag: item.get("unlock_tag")?.as_str()?.to_string(),
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let mut ledger = Ledger::new();
    let mut assets = AssetRegistry::default();
    let mut polities = BTreeMap::new();
    let mut corps = BTreeMap::new();
    let mut polity_ids = Vec::new();

    for (idx, cap_sid) in cap_sys_ids.iter().enumerate() {
        let pid = format!("empire_{idx}");
        polity_ids.push(pid.clone());
        let is_player = idx == 0;
        let (default_name, color) = &empire_palette[idx % empire_palette.len()];
        let name = if is_player && !lord_name.trim().is_empty() {
            lord_name.trim().to_string()
        } else {
            default_name.clone()
        };

        // Mark capital system & planet as Operational.
        let cap_pid = galaxy
            .systems
            .get(cap_sid)
            .and_then(|s| s.planet_ids.first().cloned())
            .ok_or_else(|| CoreError::InvalidAction("首都星系缺少主星".into()))?;

        if let Some(sn) = galaxy.systems.get_mut(cap_sid) {
            sn.owner_polity = Some(pid.clone());
            sn.surveyed_by.insert(pid.clone());
        }
        if let Some(pl) = galaxy.planets.get_mut(&cap_pid) {
            pl.stage = ColonizationStage::Operational;
            pl.owner_polity = Some(pid.clone());
            pl.population = cap_pop;
        }

        // Every empire starts strictly from its single capital star system and expands outward
        // via deep-space survey -> claim -> colonize (Stellaris frontier progression).
        let settled_planets = vec![(cap_pid.clone(), cap_sid.clone(), cap_pop, 0_u32)];

        // Genesis pure-Credit treasury + households + domestic corporate working capital pool (SFC I1/I2 compliant!)
        // Sovereign opening reserves cover several procurements; recurring receipts still use the tax ledger.
        let start_treasury = if is_player {
            Milli::from_int(player_treasury_cr)
        } else {
            Milli::from_int(ai_treasury_cr)
        };
        ledger.transfer(
            AccountId::External,
            AccountId::Polity(pid.clone()),
            start_treasury,
            "genesis_polity_treasury",
            Some(ExternalTxKind::Genesis),
        )?;
        ledger.transfer(
            AccountId::External,
            AccountId::Households(pid.clone()),
            Milli::from_int(households_cr),
            "genesis_households",
            Some(ExternalTxKind::Genesis),
        )?;
        ledger.transfer(
            AccountId::External,
            AccountId::DomesticCorpPool(pid.clone()),
            Milli::from_int(dom_corp_pool_cr),
            "genesis_domestic_corp_pool",
            Some(ExternalTxKind::Genesis),
        )?;

        // Sovereign holds ZERO raw resources: starter industrial & consumer inventory belongs to the Domestic Market!
        for (res, amt) in &starter_stocks {
            assets.add_stock(
                OwnerId::Market(pid.clone()),
                LocationId::System(cap_sid.clone()),
                ItemKey::resource(res.as_str()),
                None,
                Milli::from_int(*amt),
            )?;
        }

        // Initialize population pools & domestic-closed default routing
        let mut pop_pools = BTreeMap::new();
        let mut fiscal = Vic3FiscalPolicy::from_data(&base_data);
        for (pl_id, _sid, pop, ring) in &settled_planets {
            let total_persons = *pop * PERSONS_PER_POP;
            let raw_reserve = if *ring == 0 {
                cap_reserve_persons
            } else {
                frontier_reserve_persons
            };
            let start_reserve = raw_reserve.min(((total_persons / 20) / 1_000) * 1_000);
            pop_pools.insert(
                pl_id.clone(),
                PlanetPopPool {
                    civilian_persons: total_persons - start_reserve,
                    training_persons: 0,
                    naval_reserve_persons: start_reserve,
                    demob_persons: 0,
                    assigned_ship_persons: 0,
                    training_cohorts: Vec::new(),
                    demob_cohorts: Vec::new(),
                    monthly_drafted_persons: 0,
                    ..Default::default()
                },
            );
            fiscal.planet_routing.insert(
                pl_id.clone(),
                PlanetaryResourceRouting {
                    depot_system_id: cap_sid.clone(),
                    store_depot_bp: 0,
                    sell_domestic_bp: 10_000,
                    export_intl_bp: 0,
                },
            );
        }

        // Starter naval fleet properly staffed from capital pool
        let fleet_id = ids.alloc("flt");
        let mut ship_ids = Vec::new();
        let mut total_assigned = 0_i64;
        for (sname, hc, deck_ammo) in &starter_ships_cfg {
            let specs =
                military::compute_frozen_blueprint_specs_for_data(&base_data, *hc, 1, 1, 1, 0, "proc_standard");
            let crew = specs.crew_nominal;
            total_assigned += crew as i64;
            let ship_id = ids.alloc("shp");
            assets.register_ship(ShipInstance {
                id: ship_id.clone(),
                name: format!("{name}·{sname}"),
                owner: OwnerId::Polity(pid.clone()),
                blueprint_id: format!("bp_std_{hc:?}").to_lowercase(),
                hp_milli: specs.max_hp_milli,
                remaining_dv_milli: specs.delta_v_milli,
                specs,
                crew_assigned: crew,
                training_bp: 10_000,
                fuel_ratio_bp: 10_000,
                supply_ratio_bp: 10_000,
                location: LocationId::System(cap_sid.clone()),
                fleet_id: Some(fleet_id.clone()),
                damage_remainder: 0,
                age_months: 0,
                origin: None,
            })?;
            if crew > 0 {
                assets.ship_cohorts.insert(
                    ship_id.clone(),
                    vec![super::ship_cohorts::ShipOriginCohort {
                        origin_planet: cap_pid.clone(),
                        role: super::ship_cohorts::ShipCohortRole::NavalCrew,
                        persons: crew as i64,
                    }],
                );
            }
            let (starter_tier, starter_preset) = match hc {
                HullClass::Cruiser => (
                    crate::v2::ship_blocks::BlockChassisTier::Medium,
                    "dreadnought",
                ),
                _ => (
                    crate::v2::ship_blocks::BlockChassisTier::Small,
                    "armed_merchantman",
                ),
            };
            let starter_deck = crate::v2::ship::synthesize_multideck_preset_with_data(&base_data, starter_tier, starter_preset);
            let starter_macro = crate::v2::ship_blocks::synthesize_preset_layout_with_data(&base_data, starter_tier, starter_preset);
            let starter_eval = crate::v2::ship_blocks::evaluate_macro_block_layout_with_data(&base_data, None, &starter_macro);
            let cohorts_snap = assets.ship_cohorts.get(&ship_id).cloned().unwrap_or_default();
            let starter_rt = crate::v2::ship::init_ship_deck_runtime_state_with_data(
                &base_data, &base_luts,
                starter_deck,
                *deck_ammo,
                &cohorts_snap,
            );
            assets.ship_block_layouts.insert(ship_id.clone(), starter_macro);
            assets.ship_block_evals.insert(ship_id.clone(), starter_eval);
            assets.ship_deck_states.insert(ship_id.clone(), starter_rt);
            ship_ids.push(ship_id);
        }
        if let Some(pool) = pop_pools.get_mut(&cap_pid) {
            pool.naval_reserve_persons = (pool.naval_reserve_persons - total_assigned).max(0);
            pool.assigned_ship_persons += total_assigned;
        }

        let mut fleets = BTreeMap::new();
        fleets.insert(
            fleet_id.clone(),
            FleetV2 {
                id: fleet_id,
                name: format!("{name}·第1近卫舰队"),
                owner_polity: pid.clone(),
                owner_house: None,
                system_id: cap_sid.clone(),
                route: Vec::new(),
                travel_days_left: 0,
                ship_ids,
                doctrine: FleetDoctrine::BattleLine,
                retreat_threshold_bp: starter_retreat_bp,
            },
        );

        let controller = if is_player && !lord_is_ai {
            ControllerKind::Human { session_id: None }
        } else {
            ControllerKind::Ai {
                profile: if is_player {
                    "lord_balanced".into()
                } else {
                    "rival_empire".into()
                },
            }
        };

        polities.insert(
            pid.clone(),
            PolityState {
                id: pid,
                name,
                color: color.clone(),
                is_player_lord: is_player,
                controller,
                capital_system_id: cap_sid.clone(),
                capital_planet_id: cap_pid,
                war_bonds_issued: Milli::ZERO,
                war_bond_cap: Milli::from_int(war_bond_cap_cr),
                fiscal,
                diplomacy: BTreeMap::new(),
                pop_pools,
                fleets,
                last_monthly_tax_revenue: Milli::from_int(380),
                last_city_consumption_tax: Milli::from_int(110),
                last_domestic_corp_tax: Milli::from_int(270),
                last_player_corp_tax: Milli::ZERO,
                last_monthly_tariff_revenue: Milli::ZERO,
                current_month_tariff_acc: Milli::ZERO,
                last_monthly_expense: Milli::from_int(180),
                wonders: BTreeMap::new(),
                capital_occupied_months: 0,
                insolvent_months: 0,
                defeated: false,
            },
        );
    }

    // Initialize pairwise diplomacy (all Peace at day 0).
    for a in &polity_ids {
        for b in &polity_ids {
            if a != b {
                if let Some(pol) = polities.get_mut(a) {
                    pol.diplomacy.insert(b.clone(), DiplomaticState::Peace);
                }
            }
        }
    }

    // Initialize Player Chartered Monopoly Corporation (`corp_0`) at empire_0's capital!
    let player_polity_id = polity_ids[0].clone();
    let player_corp_id = "corp_0".to_string();
    let hq_sys = cap_sys_ids[0].clone();
    let corp_title = if corp_name.trim().is_empty() {
        corp_palette[0].clone()
    } else {
        corp_name.trim().to_string()
    };

    ledger.transfer(
        AccountId::External,
        AccountId::Corp(player_corp_id.clone()),
        Milli::from_int(corp_cash_cr),
        "genesis_corp_cash",
        Some(ExternalTxKind::Genesis),
    )?;
    // Seed NPC economy pool for competitive concession & shipyard anchors
    let npc_ids: Vec<String> = base_data
        .section("/rules/genesis_and_engine/genesis_balances/npc_eco_ids")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    for npc_id in npc_ids {
        ledger.transfer(
            AccountId::External,
            AccountId::NpcEco(npc_id),
            Milli::from_int(npc_eco_cash_cr),
            "genesis_npc_eco",
            Some(ExternalTxKind::Genesis),
        )?;
    }

    // V2.3 Zero-Hoarding Mandate: Company starts with 0 hoarded market stock & working capital from JSON!
    let science_book = corp_science::init_corp_science_with_data(&rng_secret, &base_data);
    let workshops_book = corp_industry::init_corp_workshops_with_data(&base_data);
    let yards_book = corp_industry::init_assembly_yards_with_data(&base_data);

    let mut starter_bps = BTreeMap::new();
    for (bp_id, bp_name, hc, role, auto_tier, proc_id) in &starter_bp_templates {
        let slots = corp_industry::synthesize_slots_for_role_with_data(&base_data, None, *hc, role);
        let specs = corp_industry::evaluate_modular_blueprint_specs_with_data(&base_data, None, *hc, &slots, proc_id);
        starter_bps.insert(
            bp_id.clone(),
            BlueprintV2 {
                id: bp_id.clone(),
                owner_corp: player_corp_id.clone(),
                name: bp_name.clone(),
                hull_class: *hc,
                thruster_tier: 1,
                armor_tier: 1,
                weapon_tier: 1,
                automation_tier: *auto_tier,
                process_id: proc_id.clone(),
                slots,
                parent_blueprint_id: None,
                block_number: 1,
                prototype_tested: true,
                maturity_bp: if hc.yard_scale() == crate::v2::types::YardScale::Small {
                    1_000
                } else {
                    0
                },
                patent_id: None,
                specs,
                built_count: 0,
                created_day: 0,
                block_layout: None,
                block_eval: None,
            },
        );
    }

    let rd_projects = rd_project_templates.clone();

    corps.insert(
        player_corp_id.clone(),
        CorpState {
            id: player_corp_id.clone(),
            name: corp_title,
            host_polity_id: player_polity_id.clone(),
            hq_system_id: hq_sys,
            controller: if corp_is_ai {
                ControllerKind::Ai {
                    profile: "corp_balanced".into(),
                }
            } else {
                ControllerKind::Human { session_id: None }
            },
            shipyard_bays,
            labor_per_day_per_bay,
            rd_team_capacity,
            rd_projects,
            unlocked_tags: BTreeSet::new(),
            blueprints: starter_bps,
            factory_jobs: Vec::new(),
            shipyard_jobs: Vec::new(),
            monthly_revenue_acc: Milli::ZERO,
            monthly_state_rev_acc: Milli::ZERO,
            monthly_cogs_acc: Milli::ZERO,
            monthly_rd_acc: Milli::ZERO,
            rd_carryforward: Milli::ZERO,
            infra_build_queue: Vec::new(),
            capex_depreciation: Vec::new(),
            dividend_payable: Milli::ZERO,
            wages_payable: Milli::ZERO,
            distress_months: 0,
            receivership_active: false,
            matching_suspended_until_month: 0,
            filings: Vec::new(),
            total_deliveries: 0,
            cumulative_profit: Milli::ZERO,
            science: science_book,
            workshops: workshops_book,
            workshop_tasks: Vec::new(),
            assembly_yards: yards_book,
            unlocked_tooling: BTreeSet::new(),
            overtime_shift: false,
            doctrine: crate::v2::types::CorpDoctrine::VerticalTitan,
            branches: Vec::new(),
            convoys: Vec::new(),
            auto_haul_concessions: true,
            mining_assignments: BTreeMap::new(),
            smuggling_level: crate::v2::types::SmugglingLevel::None,
            smuggling_heat_bp: 0,
            corp_bonds_issued: Milli::ZERO,
            last_workforce_eff_bp: 10_000,
            tutorial: crate::v2::types::CorpTutorialState {
                active: !corp_is_ai,
                ..Default::default()
            },
        },
    );

    // --- [p5a-swarm-multicorp] Symmetric Chartered Shipyard MegaCorps (`corp_1 .. corp_6`) ---
    for idx in 1..cap_sys_ids.len() {
        let rival_cid = format!("corp_{idx}");
        let rival_pid = polity_ids[idx].clone();
        let rival_hq_sys = cap_sys_ids[idx].clone();
        let rival_corp_title = corp_palette[idx % corp_palette.len()].clone();

        ledger.transfer(
            AccountId::External,
            AccountId::Corp(rival_cid.clone()),
            Milli::from_int(corp_cash_cr),
            "genesis_corp_cash",
            Some(ExternalTxKind::Genesis),
        )?;

        let rival_science = corp_science::init_corp_science_with_data(&rng_secret, &base_data);
        let rival_workshops = corp_industry::init_corp_workshops_with_data(&base_data);
        let rival_yards = corp_industry::init_assembly_yards_with_data(&base_data);

        let mut rival_bps = BTreeMap::new();
        for (raw_bp_id, bp_name, hc, role, auto_tier, proc_id) in &starter_bp_templates {
            let bp_suffix = raw_bp_id.strip_prefix("bp_").unwrap_or(raw_bp_id.as_str());
            let bp_id = format!("bp_c{idx}_{bp_suffix}");
            let slots = corp_industry::synthesize_slots_for_role_with_data(&base_data, None, *hc, role);
            let specs = corp_industry::evaluate_modular_blueprint_specs_with_data(&base_data, None, *hc, &slots, proc_id);
            rival_bps.insert(
                bp_id.clone(),
                BlueprintV2 {
                    id: bp_id,
                    owner_corp: rival_cid.clone(),
                    name: bp_name.clone(),
                    hull_class: *hc,
                    thruster_tier: 1,
                    armor_tier: 1,
                    weapon_tier: 1,
                    automation_tier: *auto_tier,
                    process_id: proc_id.clone(),
                    slots,
                    parent_blueprint_id: None,
                    block_number: 1,
                    prototype_tested: true,
                    maturity_bp: if hc.yard_scale() == crate::v2::types::YardScale::Small {
                        1_000
                    } else {
                        0
                    },
                    patent_id: None,
                    specs,
                    built_count: 0,
                    created_day: 0,
                    block_layout: None,
                    block_eval: None,
                },
            );
        }

        let rival_rd_projects = rd_project_templates.clone();

        corps.insert(
            rival_cid.clone(),
            CorpState {
                id: rival_cid,
                name: rival_corp_title,
                host_polity_id: rival_pid,
                hq_system_id: rival_hq_sys,
                controller: ControllerKind::Ai {
                    profile: "corp_rival".into(),
                },
                shipyard_bays,
                labor_per_day_per_bay,
                rd_team_capacity,
                rd_projects: rival_rd_projects,
                unlocked_tags: BTreeSet::new(),
                blueprints: rival_bps,
                factory_jobs: Vec::new(),
                shipyard_jobs: Vec::new(),
                monthly_revenue_acc: Milli::ZERO,
                monthly_state_rev_acc: Milli::ZERO,
                monthly_cogs_acc: Milli::ZERO,
                monthly_rd_acc: Milli::ZERO,
                rd_carryforward: Milli::ZERO,
                infra_build_queue: Vec::new(),
                capex_depreciation: Vec::new(),
                dividend_payable: Milli::ZERO,
                wages_payable: Milli::ZERO,
                distress_months: 0,
                receivership_active: false,
                matching_suspended_until_month: 0,
                filings: Vec::new(),
                total_deliveries: 0,
                cumulative_profit: Milli::ZERO,
                science: rival_science,
                workshops: rival_workshops,
                workshop_tasks: Vec::new(),
                assembly_yards: rival_yards,
                unlocked_tooling: BTreeSet::new(),
                overtime_shift: false,
                doctrine: crate::v2::types::CorpDoctrine::VerticalTitan,
                branches: Vec::new(),
                convoys: Vec::new(),
                auto_haul_concessions: true,
                mining_assignments: BTreeMap::new(),
                smuggling_level: crate::v2::types::SmugglingLevel::None,
                smuggling_heat_bp: 0,
                corp_bonds_issued: Milli::ZERO,
                last_workforce_eff_bp: 10_000,
                tutorial: crate::v2::types::CorpTutorialState {
                    active: false,
                    ..Default::default()
                },
            },
        );
    }

    let markets = vic3_economy::init_markets_with_data(&base_data, &polity_ids);

    let cosmos_genesis_id = format!("genesis:{}:{}", room_id, spec.map_seed);
    let bundle_hash = base_data.bundle_hash.clone();
    let cosmic_truth = super::policy_host::generate_cosmic_truth_transient(
        &base_data,
        &cosmos_genesis_id,
        &spec.map_seed,
        &rng_secret,
    )
    .ok();

    let mut governance_book = GovernanceBook::default();
    governance_book.void_swarm = crate::v2::void_swarm::void_swarm_default_from_data(&base_data);
    for pid in &polity_ids {
        ledger
            .mobilization
            .insert(pid.clone(), crate::v2::mobilization::book_from_data(&base_data));
    }
    let start_year =
        base_data.i64_at("/rules/genesis_and_engine/genesis_balances/start_year", 2200) as i32;

    let mut world = WorldV2 {
        schema_version: V2_SCHEMA_VERSION,
        room_id,
        map_seed: spec.map_seed.clone(),
        rng_secret,
        ids,
        clock: SimClock {
            day: 0,
            start_year,
        },
        player_polity_id: player_polity_id.clone(),
        player_corp_id,
        galaxy,
        ledger,
        assets,
        polities,
        corps,
        charter: ImperialCharter::default(),
        governance: governance_book,
        contracts: ContractBook::default(),
        survey_agencies: BTreeMap::new(),
        markets,
        battles: Vec::new(),
        battle_reports: Vec::new(),
        logs: vec![format!(
            "2200.01.01 · 星区纪元开启：{} 与 {} 签署《帝国特许宪章》，{} 个星系、{} 大星际政权就此启航。",
            lord_name,
            corp_name,
            spec.system_count,
            spec.empire_count,
        )],
        rules_cfg,
        last_applied_seq: 0,
        internal_sim_seq: 0,
        cosmos_genesis_id,
        cosmic_truth,
        law_epoch: 1,
        bundle_hash,
        script_epoch: 1,
        last_monthly_event_id: None,
        pending_monthly_narrative_briefs: Vec::new(),
        game_over_reason: None,
        daily_lua_calls: 0,
        total_months_settled: 0,
        lord_tutorial: crate::v2::types::LordTutorialState::default(),
        society: crate::v2::society::SocietyBook::default(),
        runtime_data: Some(base_data.clone()),
        runtime_luts: Some(base_luts),
    };
    world.logs[0] = format!(
        "2200.01.01 · 星区纪元开启：{} 个星系、{} 大星际政权从各自母星启航，探索、商贸与星海博弈就此展开。",
        world.galaxy.report.system_count,
        world.galaxy.report.empire_count,
    );

    // Initialize CK governance, starter capital development & capital hop distances for all polities!
    let cap_pids: Vec<String> = world
        .polities
        .values()
        .map(|p| p.capital_planet_id.clone())
        .collect();
    for cpid in cap_pids {
        if let Some(pl) = world.galaxy.planets.get_mut(&cpid) {
            crate::v2::planetary::init_capital_development_with_data(pl, &base_data);
        }
    }
    for pid in &polity_ids {
        governance::init_polity_governance(&mut world, pid);
        survey::ensure_survey_agency(&mut world, pid);
    }
    governance::refresh_capital_distances(&mut world);
    // Differentiate AI civilizations' capital endowments, starter firm scales & Day-0 comparative prices!
    crate::v2::corporate_market::apply_ai_empire_capital_specialization(&mut world);
    // Compute initial Day-0 planetary GDP, employment & production telemetry without advancing pop/queues!
    let _ = crate::v2::planetary::settle_planetary_economy_month(&mut world);
    for pid in &polity_ids { super::banking::init(&mut world, pid)?; }
    super::exchange::seed(&mut world)?;
    // --- [phase2-patent-ecosystem] ---
    crate::v2::patent_ecosystem::init_patent_ecosystem_genesis(&mut world)?;
    // --- [phase2-voyager-nomads] ---
    crate::v2::voyagers::seed_nomad_guilds_at_genesis(&mut world)?;
    // --- [p3-blindbox-century] ---
    crate::v2::blind_box::init_blind_box_genesis(&mut world)?;
    // --- [p4b-regional-yards] ---
    crate::v2::regional_shipyards::init_regional_shipyards_genesis(&mut world);
    // --- [phase0-clock-ledger] ---
    crate::v2::ship_cohorts::reconcile_or_migrate_ship_cohorts(&mut world);
    crate::v2::ship_cohorts::verify_all_ship_cohorts_conserved(&world)?;
    // --- [phase2-space-city] ---
    crate::v2::space_city::reconcile_space_cities(&mut world);
    // --- [lord-social-science] ---
    crate::v2::society::ensure_society_initialized(&mut world);
    super::policy::refresh_initial_demographic_breakdowns(&mut world);
    world.ledger.seal();
    world.ledger.verify_invariants()?;
    Ok(world)
}

/// Enable the 6-step guided Space Lord tutorial campaign on a newly created V2 world.
pub fn enable_lord_tutorial(world: &mut WorldV2) {
    world.lord_tutorial.active = true;
    world.lord_tutorial.skipped = false;
    world.lord_tutorial.completed = false;
    world.logs.push(
        "2200.01.01 · 👑 太空领主新手教学关启动：从母星启程，拨开星海迷雾、拓荒殖民并执掌帝国朝政！"
            .to_string(),
    );
}

/// Atomically swap hot-reloaded Layer-1 data, batch-baked daily LUTs, and rules config
/// without touching immutable `cosmos_genesis_id` or active warships (`FrozenParameters`!).
pub fn update_runtime_bundle_v2(
    world: &mut WorldV2,
    data: std::sync::Arc<sc_v2_data::types::CompiledV2Data>,
    luts: std::sync::Arc<sc_v2_data::ops::lut::BakedLutBank>,
    rules_cfg: V2RulesConfig,
) {
    let prev_eval = world
        .runtime_data
        .as_ref()
        .and_then(|d| d.lua_sources.get("cosmos/eval.lua"))
        .map(String::as_str);
    let next_eval = data.lua_sources.get("cosmos/eval.lua").map(String::as_str);
    let prev_gen = world
        .runtime_data
        .as_ref()
        .and_then(|d| d.lua_sources.get("cosmos/generate.lua"))
        .map(String::as_str);
    let next_gen = data.lua_sources.get("cosmos/generate.lua").map(String::as_str);
    if prev_eval != next_eval || prev_gen != next_gen {
        world.law_epoch = world.law_epoch.saturating_add(1);
    }
    world.bundle_hash = data.bundle_hash.clone();
    world.script_epoch = world.script_epoch.saturating_add(1);
    world.runtime_data = Some(data);
    world.runtime_luts = Some(luts);
    corp_science::refresh_pending_bench_outcomes_for_world(world);
    update_rules_v2(world, rules_cfg);
}

pub fn update_rules_v2(world: &mut WorldV2, rules_cfg: V2RulesConfig) {
    world.rules_cfg = rules_cfg;
    // Re-sync polity tariff bp tables against hot-reloaded Lua rule coefficients.
    for pol in world.polities.values_mut() {
        for cfg in pol.fiscal.tariffs.values_mut() {
            cfg.import_bp =
                vic3_economy::tariff_bp_for_policy(&world.rules_cfg, cfg.import_policy, true);
            cfg.export_bp =
                vic3_economy::tariff_bp_for_policy(&world.rules_cfg, cfg.export_policy, false);
        }
    }
    push_log(
        world,
        format!(
            "{} · Lua 规则热重载完成 (r{})",
            world.clock.format_date(),
            world.rules_cfg.lua_revision
        ),
    );
}

fn push_log(world: &mut WorldV2, msg: String) {
    world.logs.push(msg);
    if world.logs.len() > 80 {
        let excess = world.logs.len() - 80;
        world.logs.drain(0..excess);
    }
}

/// Migrate before either an order command or the first production tick. The
/// marker is persisted only after every legacy seller has received its balance.
fn settle_legacy_orders(world: &mut WorldV2) -> Result<(), CoreError> {
    if !world.ledger.orders_paid_upfront {
        contracts::migrate_procurement_payments(world)?;
        corp_industry::settle_legacy_house_orders(world)?;
        survey::settle_legacy_survey_orders(world)?;
        world.ledger.orders_paid_upfront = true;
    }
    Ok(())
}

/// Apply an external sequenced command (human / CLI / `Seat::System`), updating `last_applied_seq`.
pub fn apply_command(world: &mut WorldV2, env: &CommandEnvelope) -> CommandReceipt {
    apply_command_core(world, &env.seat, &env.cmd, env.server_seq, env.nonce, false)
}

/// Apply an internal simulation AI command during `step_day_v2`, strictly incrementing
/// `internal_sim_seq` WITHOUT colliding with external `v2_cmd_log` `last_applied_seq`!
pub fn apply_internal_command(world: &mut WorldV2, seat: &Seat, cmd: &SeatCommand) -> CommandReceipt {
    let iseq = world.internal_sim_seq.saturating_add(1);
    apply_command_core(world, seat, cmd, iseq, iseq, true)
}

fn apply_command_core(
    world: &mut WorldV2,
    seat: &Seat,
    cmd: &SeatCommand,
    seq: u64,
    nonce: u64,
    is_internal: bool,
) -> CommandReceipt {
    world.ledger.seal();
    let day = world.clock.day;
    if !cmd.allowed_for(seat) {
        return CommandReceipt {
            server_seq: seq,
            nonce,
            day,
            ok: false,
            message: format!("权限拒绝：席位 {:?} 无权执行该指令", seat),
        };
    }

    let res = settle_legacy_orders(world).and_then(|()| dispatch_command_inner(world, seat, cmd));
    if is_internal {
        world.internal_sim_seq = world.internal_sim_seq.max(seq);
    } else {
        world.last_applied_seq = world.last_applied_seq.max(seq);
    }
    match res {
        Ok(msg) => {
            match seat {
                Seat::Lord { polity_id } => {
                    if !is_internal && polity_id == &world.player_polity_id {
                        let mask = if !crate::v2::policy_host::is_in_daily_sim_phase() {
                            crate::v2::policy_host::eval_world_lua_policy(
                                world,
                                "ui/tutorials_and_keyframes.lua",
                                "classify_tutorial_command",
                                &serde_json::json!({
                                    "seat_role": "lord",
                                    "cmd_kind": cmd.kind_name(),
                                }),
                            )
                            .ok()
                            .map(|v| {
                                let mut m = 0i64;
                                if v["fiscal_action_done"].as_bool() == Some(true) {
                                    m |= 1;
                                }
                                if v["draft_or_sortie_done"].as_bool() == Some(true) {
                                    m |= 2;
                                }
                                if v["court_action_done"].as_bool() == Some(true) {
                                    m |= 4;
                                }
                                m
                            })
                            .unwrap_or_else(|| {
                                world.luts().rule_i64(
                                    &format!("/ui_tutorial/lord_cmd_mask/{}", cmd.kind_name()),
                                    0,
                                )
                            })
                        } else {
                            world.luts().rule_i64(
                                &format!("/ui_tutorial/lord_cmd_mask/{}", cmd.kind_name()),
                                0,
                            )
                        };
                        if (mask & 1) != 0 {
                            world.lord_tutorial.fiscal_action_done = true;
                        }
                        if (mask & 2) != 0 {
                            world.lord_tutorial.draft_or_sortie_done = true;
                        }
                        if (mask & 4) != 0 {
                            world.lord_tutorial.court_action_done = true;
                        }
                    }
                    // --- [p4c-rebellion-parliament] Reactive grievance drivers ---
                    super::rebellion_regime::on_lord_command_applied(world, polity_id, cmd);
                }
                Seat::Corp { corp_id } => {
                    if !is_internal {
                        let mask = if !crate::v2::policy_host::is_in_daily_sim_phase() {
                            crate::v2::policy_host::eval_world_lua_policy(
                                world,
                                "ui/tutorials_and_keyframes.lua",
                                "classify_tutorial_command",
                                &serde_json::json!({
                                    "seat_role": "corp",
                                    "cmd_kind": cmd.kind_name(),
                                }),
                            )
                            .ok()
                            .map(|v| {
                                let mut m = 0i64;
                                if v["science_configured"].as_bool() == Some(true) {
                                    m |= 1;
                                }
                                if v["prototype_tested"].as_bool() == Some(true) {
                                    m |= 2;
                                }
                                if v["blueprint_saved"].as_bool() == Some(true) {
                                    m |= 4;
                                }
                                if v["workshop_or_trade_done"].as_bool() == Some(true) {
                                    m |= 8;
                                }
                                if v["order_or_build_done"].as_bool() == Some(true) {
                                    m |= 16;
                                }
                                if v["patent_or_concession_done"].as_bool() == Some(true) {
                                    m |= 32;
                                }
                                m
                            })
                            .unwrap_or_else(|| {
                                world.luts().rule_i64(
                                    &format!("/ui_tutorial/corp_cmd_mask/{}", cmd.kind_name()),
                                    0,
                                )
                            })
                        } else {
                            world.luts().rule_i64(
                                &format!("/ui_tutorial/corp_cmd_mask/{}", cmd.kind_name()),
                                0,
                            )
                        };
                        if mask != 0 {
                            if let Some(c) = world.corps.get_mut(corp_id) {
                                if (mask & 1) != 0 {
                                    c.tutorial.science_configured = true;
                                }
                                if (mask & 2) != 0 {
                                    c.tutorial.prototype_tested = true;
                                }
                                if (mask & 4) != 0 {
                                    c.tutorial.blueprint_saved = true;
                                }
                                if (mask & 8) != 0 {
                                    c.tutorial.workshop_or_trade_done = true;
                                }
                                if (mask & 16) != 0 {
                                    c.tutorial.order_or_build_done = true;
                                }
                                if (mask & 32) != 0 {
                                    c.tutorial.patent_or_concession_done = true;
                                }
                            }
                        }
                    }
                }
                Seat::System => {}
            }
            push_log(world, format!("{} · {}", world.clock.format_date(), msg));
            CommandReceipt {
                server_seq: seq,
                nonce,
                day,
                ok: true,
                message: msg,
            }
        }
        Err(err) => CommandReceipt {
            server_seq: seq,
            nonce,
            day,
            ok: false,
            message: err.to_string(),
        },
    }
}

fn ensure_monarch_direct_rule_available(
    world: &WorldV2,
    polity_id: &str,
    planet_id: Option<&str>,
) -> Result<(), CoreError> {
    let Some(lock_reason) = crate::v2::vanguard::is_monarch_away_direct_rule_locked(world, polity_id)
    else {
        return Ok(());
    };
    if let Some(pid) = planet_id {
        if let Some(planet) = world.galaxy.planets.get(pid) {
            if planet.owner_polity.as_deref() == Some(polity_id) {
                let is_direct = world
                    .governance
                    .planets
                    .get(pid)
                    .map(|r| matches!(r.governance, PlanetGovernance::DirectRule))
                    .unwrap_or(true);
                if !is_direct {
                    // Vassal fiefs and Governor planets continue running autonomously;
                    // only direct-rule royal domains are locked while the Emperor campaigns away.
                    return Ok(());
                }
            }
        }
    }
    Err(CoreError::InvalidAction(lock_reason))
}

fn dispatch_command_inner(
    world: &mut WorldV2,
    seat: &Seat,
    cmd: &SeatCommand,
) -> Result<String, CoreError> {
    let rules_data = world.data_arc();
    // --- [p4c-rebellion-parliament] Constitutional command gate under ParliamentaryRepublic ---
    if let Seat::Lord { polity_id } = seat {
        super::rebellion_regime::enforce_parliament_command_gate(world, polity_id, cmd)?;
    }
    match (seat, cmd) {
        (_, SeatCommand::AcceptOffer {quote}) => super::exchange::trade(world,seat,quote),
        (_, SeatCommand::BankAction {action,amount,days}) => super::banking::operate(world,seat,action,*amount,*days),
        (Seat::Lord { polity_id }, SeatCommand::SetPollTaxTier { tier }) => {
            vic3_economy::set_poll_tax_tier(world, polity_id, *tier)
        }
        (Seat::Lord { polity_id }, SeatCommand::ToggleConsumptionTax { resource_id, enabled }) => {
            vic3_economy::toggle_consumption_tax(world, polity_id, resource_id, *enabled)
        }
        (
            Seat::Lord { polity_id },
            SeatCommand::SetResourceTariff {
                resource_id,
                import_policy,
                export_policy,
            },
        ) => vic3_economy::set_resource_tariff(
            world,
            polity_id,
            resource_id,
            *import_policy,
            *export_policy,
        ),
        (
            Seat::Lord { polity_id },
            SeatCommand::SetCommodityTariffFine {
                resource_id,
                import_bp,
                export_bp,
                import_embargo,
                export_embargo,
            },
        ) => vic3_economy::set_commodity_tariff_fine(
            world,
            polity_id,
            resource_id,
            *import_bp,
            *export_bp,
            *import_embargo,
            *export_embargo,
        ),
        (
            Seat::Lord { polity_id },
            SeatCommand::SetPlanetTax {
                planet_id,
                use_empire_default,
                poll_tax_tier,
                industry_tax_bp,
                consumption_tax_goods,
            },
        ) => {
            ensure_monarch_direct_rule_available(world, polity_id, Some(planet_id))?;
            crate::v2::planetary::set_planet_tax(
                world,
                polity_id,
                planet_id,
                *use_empire_default,
                *poll_tax_tier,
                *industry_tax_bp,
                consumption_tax_goods.clone(),
            )
        }
        (
            Seat::Lord { polity_id },
            SeatCommand::BuildPlanetDistrict {
                planet_id,
                district,
            },
        ) => {
            ensure_monarch_direct_rule_available(world, polity_id, Some(planet_id))?;
            crate::v2::planetary::lord_build_district(world, polity_id, planet_id, *district)
        }
        (
            Seat::Lord { polity_id },
            SeatCommand::BuildPlanetBuilding {
                planet_id,
                building,
            },
        ) => {
            ensure_monarch_direct_rule_available(world, polity_id, Some(planet_id))?;
            crate::v2::planetary::lord_build_building(world, polity_id, planet_id, *building)
        }
        (
            Seat::Lord { polity_id },
            SeatCommand::DemolishPlanetStructure { planet_id, target },
        ) => {
            ensure_monarch_direct_rule_available(world, polity_id, Some(planet_id))?;
            crate::v2::planetary::lord_demolish_structure(world, polity_id, planet_id, *target)
        }
        (
            Seat::Lord { polity_id },
            SeatCommand::SetPlanetDevFocus { planet_id, focus },
        ) => {
            ensure_monarch_direct_rule_available(world, polity_id, Some(planet_id))?;
            crate::v2::planetary::set_planet_dev_focus(world, polity_id, planet_id, *focus)
        }
        (Seat::Lord { polity_id }, SeatCommand::InvestPlanet { planet_id, amount }) => {
            ensure_monarch_direct_rule_available(world, polity_id, Some(planet_id))?;
            crate::v2::planetary::invest_planet(world, polity_id, planet_id, *amount)
        }
        (
            Seat::Lord { polity_id },
            SeatCommand::SetSectorTax {
                sector,
                tax_bp,
                planet_id,
            },
        ) => {
            ensure_monarch_direct_rule_available(world, polity_id, planet_id.as_deref())?;
            crate::v2::planetary::set_sector_tax(
                world,
                polity_id,
                *sector,
                *tax_bp,
                planet_id.as_deref(),
            )
        }
        (
            Seat::Lord { polity_id },
            SeatCommand::SetCityConsumptionTax { tax_bp, planet_id },
        ) => {
            ensure_monarch_direct_rule_available(world, polity_id, planet_id.as_deref())?;
            crate::v2::planetary::set_city_consumption_tax(
                world,
                polity_id,
                *tax_bp,
                planet_id.as_deref(),
            )
        }
        (
            Seat::Lord { polity_id },
            SeatCommand::SubsidizeFirm {
                planet_id,
                sector,
                amount,
            },
        ) => {
            ensure_monarch_direct_rule_available(world, polity_id, Some(planet_id))?;
            crate::v2::planetary::subsidize_firm(world, polity_id, planet_id, *sector, *amount)
        }
        (Seat::Lord { polity_id }, SeatCommand::SubsidizePlayerCorp { amount }) => {
            crate::v2::planetary::subsidize_player_corp(world, polity_id, *amount)
        }
        (
            Seat::Lord { polity_id },
            SeatCommand::BuildImperialProject { planet_id, project },
        ) => {
            ensure_monarch_direct_rule_available(world, polity_id, Some(planet_id))?;
            crate::v2::planetary::build_imperial_project(world, polity_id, planet_id, *project)
        }
        (
            Seat::Lord { polity_id },
            SeatCommand::StartEmpireWonder { wonder },
        ) => {
            ensure_monarch_direct_rule_available(world, polity_id, None)?;
            crate::v2::planetary::start_empire_wonder(world, polity_id, *wonder)
        }
        (
            Seat::Lord { polity_id },
            SeatCommand::SetLocalIndustryPolicy {
                planet_id,
                import_barrier_bp,
                local_preference_bp,
                enable_anti_takeover,
                protected_sector,
            },
        ) => {
            ensure_monarch_direct_rule_available(world, polity_id, Some(planet_id))?;
            crate::v2::corporate_market::set_local_industry_policy(
                world,
                polity_id,
                planet_id,
                *import_barrier_bp,
                *local_preference_bp,
                *enable_anti_takeover,
                *protected_sector,
                false,
            )
        }
        (
            Seat::Lord { polity_id },
            SeatCommand::SetPlanetRouting {
                planet_id,
                depot_system_id,
                store_depot_bp,
                sell_domestic_bp,
                export_intl_bp,
            },
        ) => {
            ensure_monarch_direct_rule_available(world, polity_id, Some(planet_id))?;
            vic3_economy::set_planet_routing(
                world,
                polity_id,
                planet_id,
                depot_system_id.clone(),
                *store_depot_bp,
                *sell_domestic_bp,
                *export_intl_bp,
            )
        }
        (Seat::Lord { polity_id }, SeatCommand::SetRdSubsidy { monthly_amount }) => {
            if monthly_amount.raw() < 0 {
                return Err(CoreError::InvalidAction("研发补贴不能为负".into()));
            }
            let pol = world
                .polities
                .get_mut(polity_id)
                .ok_or_else(|| CoreError::InvalidAction("未知政权".into()))?;
            pol.fiscal.rd_monthly_subsidy = *monthly_amount;
            Ok(format!("领主将月度研发补贴设为 {} 信用", super::ledger::fmt_amount(*monthly_amount, 1)))
        }
        (Seat::Lord { polity_id }, SeatCommand::SetCorpTaxRate { new_tax_bp }) => {
            contracts::set_corp_tax_rate(world, polity_id, *new_tax_bp)
        }
        (
            Seat::Lord { polity_id },
            SeatCommand::EnfeoffNoble {
                planet_id,
                house_name,
                due_bp,
                seed_grant,
            },
        ) => governance::enfeoff_noble(
            world,
            polity_id,
            planet_id,
            house_name.clone(),
            *due_bp,
            *seed_grant,
        ),
        (
            Seat::Lord { polity_id },
            SeatCommand::AppointGovernor {
                planet_id,
                candidate_id,
                local_retention_bp,
            },
        ) => governance::appoint_governor(
            world,
            polity_id,
            planet_id,
            candidate_id,
            *local_retention_bp,
        ),
        (
            Seat::Lord { polity_id },
            SeatCommand::SetGovernorRetention {
                planet_id,
                local_retention_bp,
            },
        ) => governance::set_governor_retention(world, polity_id, planet_id, *local_retention_bp),
        (Seat::Lord { polity_id }, SeatCommand::DismissGovernor { planet_id }) => {
            governance::dismiss_governor(world, polity_id, planet_id)
        }
        (Seat::Lord { polity_id }, SeatCommand::AuditPlanet { planet_id, budget }) => {
            super::timed_ops::queue_audit_planet(world, polity_id, planet_id, *budget)
        }
        (Seat::Lord { polity_id }, SeatCommand::PurgeGovernor { planet_id }) => {
            governance::purge_governor(world, polity_id, planet_id)
        }
        (Seat::Lord { polity_id }, SeatCommand::AppeaseHouse { house_id, gift }) => {
            governance::appease_house(world, polity_id, house_id, *gift)
        }
        (Seat::Lord { polity_id }, SeatCommand::RevokeHouse { house_id }) => {
            governance::revoke_house(world, polity_id, house_id)
        }
        (
            Seat::Lord { polity_id },
            SeatCommand::SurveySystem {
                system_id,
                budget_tier,
                extra_funding,
            },
        ) => survey::order_survey_expedition(
            world,
            polity_id,
            system_id,
            budget_tier.as_deref(),
            *extra_funding,
        ),
        (
            Seat::Lord { polity_id },
            SeatCommand::SettleSystem {
                system_id,
                mode,
                planet_id,
                candidate_id,
                local_retention_bp,
                house_id,
                house_name,
                due_bp,
            },
        ) => governance::settle_system(
            world,
            polity_id,
            system_id,
            mode,
            planet_id.as_deref(),
            candidate_id.as_deref(),
            *local_retention_bp,
            house_id.as_deref(),
            house_name.as_deref(),
            *due_bp,
        ),
        (Seat::Lord { polity_id }, SeatCommand::ClaimSystem { system_id }) => {
            super::timed_ops::queue_system_claim(world, polity_id, system_id)
        }
        (Seat::Lord { polity_id }, SeatCommand::CancelSystemClaim { system_id }) => {
            super::timed_ops::cancel_system_claim(world, polity_id, system_id)
        }
        (Seat::Lord { polity_id }, SeatCommand::ColonizePlanet { planet_id }) => {
            military::colonize_planet(world, polity_id, planet_id)
        }
        (Seat::Lord { polity_id }, SeatCommand::CancelColonization { planet_id }) => {
            military::cancel_colonization(world, polity_id, planet_id)
        }
        (
            Seat::Lord { polity_id },
            SeatCommand::UpdateLordTutorial {
                active,
                skipped,
                mark_court_visited,
                claim_reward,
            },
        ) => {
            if let Some(a) = active {
                world.lord_tutorial.active = *a;
                if *a {
                    world.lord_tutorial.skipped = false;
                }
            }
            if let Some(sk) = skipped {
                world.lord_tutorial.skipped = *sk;
                if *sk {
                    world.lord_tutorial.active = false;
                }
            }
            if *mark_court_visited {
                world.lord_tutorial.court_action_done = true;
            }
            if *claim_reward {
                let reward_cr = world
                    .data()
                    .ux_and_tutorials
                    .lord_tutorial
                    .graduation_reward_cr
                    .max(0);
                if !world.lord_tutorial.reward_claimed {
                    world.ledger.transfer(
                        AccountId::DomesticCorpPool(polity_id.clone()),
                        AccountId::Polity(polity_id.clone()),
                        Milli::from_int(reward_cr),
                        "tutorial_lord_graduation_grant",
                        None,
                    )?;
                    world.lord_tutorial.reward_claimed = true;
                    world.lord_tutorial.completed = true;
                    world.lord_tutorial.active = false;
                    return Ok(format!(
                        "👑 恭喜完成太空领主新手教学关！皇家国库获赠 +{reward_cr} 启航嘉奖基金"
                    ));
                } else {
                    world.lord_tutorial.completed = true;
                    world.lord_tutorial.active = false;
                    return Ok("太空领主教学关已毕业（嘉奖已领取）".into());
                }
            }
            Ok(if world.lord_tutorial.active {
                "太空领主教学引导已开启".into()
            } else {
                "太空领主教学引导已隐藏".into()
            })
        }
        (Seat::Lord { polity_id }, SeatCommand::CancelPlanetConstruction { planet_id, job_id }) =>
            super::planetary::cancel_construction(world, polity_id, planet_id, job_id),
        (Seat::Lord { polity_id }, SeatCommand::CancelEmpireWonder { wonder }) =>
            super::planetary::cancel_wonder(world, polity_id, *wonder),
        (Seat::Lord { polity_id }, SeatCommand::CancelSurveyExpedition { system_id }) =>
            survey::cancel_expedition(world, polity_id, system_id),
        (Seat::Lord { polity_id }, SeatCommand::CancelRfq { contract_id }) =>
            contracts::retract_rfq(world, contract_id, Some(polity_id), None),
        (Seat::Lord { polity_id }, SeatCommand::CancelGroundTraining { planet_id, job_id }) =>
            super::work_orders::cancel_training(world, polity_id, planet_id, job_id),
        (Seat::Lord { polity_id }, SeatCommand::CancelSocialSurvey { survey_id }) =>
            super::society::academy::cancel_survey(world, polity_id, survey_id),
        (Seat::Corp { corp_id }, SeatCommand::CancelCorpInfraBuild { job_id }) =>
            super::work_orders::cancel_infra(world, corp_id, job_id),
        (Seat::Corp { corp_id }, SeatCommand::WithdrawRfqQuote { contract_id }) =>
            contracts::retract_rfq(world, contract_id, None, Some(corp_id)),
        (Seat::Corp { corp_id }, SeatCommand::CancelComponentBenchTest { component_id }) =>
            corp_science::cancel_bench(world, corp_id, component_id),
        (Seat::Lord { polity_id }, SeatCommand::PublishRfq { title, spec }) => {
            let cid = contracts::publish_rfq(world, polity_id, title.clone(), spec.clone())?;
            Ok(format!("发布定制军购标书「{title}」({cid})"))
        }
        (Seat::Lord { polity_id }, SeatCommand::AwardRfq { contract_id, to_corp }) => {
            contracts::award_rfq(world, polity_id, contract_id, *to_corp)
        }
        (Seat::Lord { polity_id }, SeatCommand::IssueRequisition { contract_id }) => {
            contracts::issue_requisition(world, polity_id, contract_id)
        }
        (Seat::Lord { polity_id }, SeatCommand::ResolveReceivership { branch }) => {
            contracts::resolve_receivership(world, polity_id, *branch)
        }
        (
            Seat::Lord { polity_id },
            SeatCommand::ListConcessionAuction {
                deposit_id,
                term_months,
                min_upfront,
                royalty_bp,
            },
        ) => {
            let aid = contracts::list_concession_auction(
                world,
                polity_id,
                deposit_id,
                *term_months,
                *min_upfront,
                *royalty_bp,
            )?;
            Ok(format!("挂牌星球资源开采特许权拍卖 ({aid})"))
        }
        (Seat::Lord { polity_id }, SeatCommand::DraftAndTrainCrew { planet_id, persons }) => {
            military::draft_and_train_crew(world, polity_id, planet_id, *persons)
        }
        (Seat::Lord { polity_id }, SeatCommand::DemobilizeCrew { planet_id, persons }) => {
            military::demobilize_crew(world, polity_id, planet_id, *persons)
        }
        (
            Seat::Lord { polity_id },
            SeatCommand::CancelDemobilization {
                planet_id,
                cohort_id,
            },
        ) => military::cancel_demobilization(world, polity_id, planet_id, cohort_id),
        (
            Seat::Lord { polity_id },
            SeatCommand::CancelProcurementContract { contract_id },
        ) => contracts::cancel_procurement_contract(world, polity_id, contract_id),
        (Seat::Lord { polity_id }, SeatCommand::AssignShipCrew { ship_id, crew_count }) => {
            military::assign_ship_crew(world, polity_id, ship_id, *crew_count)
        }
        (Seat::Lord { polity_id }, SeatCommand::MoveFleet { fleet_id, destination }) => {
            if world
                .polities
                .get(polity_id)
                .and_then(|p| p.fleets.get(fleet_id))
                .is_some_and(|f| f.owner_house.is_some())
            {
                return Err(CoreError::InvalidAction(
                    "贵族私军舰队归世袭家族自主统辖，中央领主不可直接调遣".into(),
                ));
            }
            military::move_fleet(world, polity_id, fleet_id, destination)
        }
        (
            Seat::Lord { polity_id },
            SeatCommand::SetFleetDoctrine {
                fleet_id,
                doctrine,
                retreat_threshold_bp,
            },
        ) => {
            let pol = world
                .polities
                .get_mut(polity_id)
                .ok_or_else(|| CoreError::InvalidAction("未知政权".into()))?;
            let flt = pol
                .fleets
                .get_mut(fleet_id)
                .ok_or_else(|| CoreError::InvalidAction("未知舰队".into()))?;
            if flt.owner_house.is_some() {
                return Err(CoreError::InvalidAction(
                    "贵族私军舰队归世袭家族自主统辖，中央领主不可更改其作战条令".into(),
                ));
            }
            flt.doctrine = *doctrine;
            flt.retreat_threshold_bp = (*retreat_threshold_bp).clamp(1_000, 7_000);
            Ok(format!("舰队「{}」作战条令已更新", flt.name))
        }
        (Seat::Lord { polity_id }, SeatCommand::SetDiplomacy { target_polity, action }) => {
            military::set_diplomacy(world, polity_id, target_polity, action)
        }
        (Seat::Lord { polity_id }, SeatCommand::SetWarGoal { target_polity, goal }) => {
            military::set_war_goal(world, polity_id, target_polity, *goal)
        }
        (Seat::Lord { polity_id }, SeatCommand::SetEconomicPolicy { mode, rates, security, defense_credit }) =>
            super::policy::schedule(world, polity_id, mode, *rates, *security, *defense_credit),
        (Seat::Lord { polity_id }, SeatCommand::SetPayrollPlan { tax_bp, monthly_offer }) => {
            if *tax_bp > 10000 || monthly_offer.raw() < 0 || !world.polities.contains_key(polity_id) {
                return Err(CoreError::InvalidAction("工资税率或发售额无效".into()));
            }
            let b = world.ledger.mobilization.entry(polity_id.clone()).or_default();
            b.tax_bp = *tax_bp;
            b.monthly_offer = *monthly_offer;
            Ok("工资代扣与每月国债发售计划已更新".into())
        }
        (Seat::Lord { polity_id }, SeatCommand::IssueWarBond { amount }) => {
            super::mobilization::issue(world, polity_id, *amount)?;
            Ok(format!("居民认购战争债券 {} 信用", super::ledger::fmt_amount(*amount, 1)))
        }
        // --- [prototype-pitch-ai] ---
        (
            Seat::Lord { polity_id },
            SeatCommand::ReviewBlueprintPitch {
                pitch_id,
                decision,
                counter_price,
                overrun_share_bp,
                reason,
            },
        ) => super::ship_pitch::review_blueprint_pitch(
            world,
            polity_id,
            pitch_id,
            decision,
            *counter_price,
            *overrun_share_bp,
            reason.clone(),
        ),
        // --- [phase2-voyager-nomads] ---
        (
            Seat::Lord { polity_id },
            SeatCommand::ReviewVoyageCharter {
                house_id,
                approve,
                voyage_due_bp,
            },
        ) => super::voyagers::review_voyage_charter(
            world,
            polity_id,
            house_id,
            *approve,
            *voyage_due_bp,
        ),
        (
            seat,
            SeatCommand::AcceptVoyagerOrNomadCommission {
                commission_id,
                blueprint_id,
                existing_ship_id,
            },
        ) => {
            if let Some(sid) = existing_ship_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                super::voyagers::fulfill_voyager_commission_with_existing_ship(
                    world,
                    seat,
                    commission_id,
                    sid,
                )
            } else if let Seat::Corp { corp_id } = seat {
                super::voyagers::accept_voyager_or_nomad_commission(
                    world,
                    corp_id,
                    commission_id,
                    blueprint_id.as_deref(),
                )
            } else {
                Err(CoreError::InvalidAction(
                    "领主席位响应远洋巨轮悬赏单须提供要出售改装的现役/闲置舰船 existing_ship_id（新建排产请由公司席位承接）".into(),
                ))
            }
        }
        // --- [p4b-regional-yards] ---
        (
            Seat::Lord { polity_id },
            SeatCommand::SetGovernorShipyardShutdown {
                planet_id,
                shutdown,
            },
        ) => super::regional_shipyards::set_governor_shipyard_shutdown(
            world, polity_id, planet_id, *shutdown,
        ),
        // --- [p4c-rebellion-parliament] ---
        (
            Seat::Lord { polity_id },
            SeatCommand::RespondPeacePetition {
                petition_id,
                accept,
            },
        ) => super::rebellion_regime::respond_peace_petition(
            world,
            polity_id,
            petition_id,
            *accept,
        ),
        (
            Seat::Lord { polity_id },
            SeatCommand::ProposeParliamentBill {
                bill_kind,
                target_id,
                param_bp,
            },
        ) => super::rebellion_regime::propose_parliament_bill(
            world,
            polity_id,
            bill_kind,
            target_id.clone(),
            *param_bp,
        ),
        (
            Seat::Lord { polity_id },
            SeatCommand::WhipParliamentVote {
                bill_id,
                tactic,
                grant_amount,
            },
        ) => super::rebellion_regime::whip_parliament_vote(
            world,
            polity_id,
            bill_id,
            tactic,
            *grant_amount,
        ),

        // =================== Corp Commands ===================
        (Seat::Corp {corp_id},SeatCommand::BuildDemonstrator{blueprint_id}) =>
            super::catalog::build(world,corp_id,blueprint_id),
        (Seat::Corp {corp_id},SeatCommand::ShowcaseBlueprint{blueprint_id,audience,price,lead_days}) =>
            super::catalog::publish(world,corp_id,blueprint_id,audience,*price,*lead_days),
        (
            Seat::Corp { corp_id },
            SeatCommand::SaveBlueprint {
                name,
                hull_class,
                thruster_tier,
                armor_tier,
                weapon_tier,
                automation_tier,
                process_id,
                slots,
            },
        ) => {
            let clean_name = name.trim();
            if clean_name.is_empty() {
                return Err(CoreError::InvalidAction("蓝图名称不能为空".into()));
            }
            let t_thr = (*thruster_tier).clamp(1, 3);
            let t_arm = (*armor_tier).clamp(1, 3);
            let t_wpn = (*weapon_tier).clamp(1, 3);
            let t_auto = (*automation_tier).clamp(0, 3);
            let (final_slots, specs) = if let Some(custom_slots) = slots {
                let s = crate::v2::corp_industry::evaluate_modular_blueprint_specs_with_data(
                    &rules_data,
                    world.corps.get(corp_id),
                    *hull_class,
                    custom_slots,
                    process_id,
                );
                if !s.valid {
                    return Err(CoreError::InvalidAction(format!(
                        "蓝图物理工程校验未通过：{}",
                        s.validation_errors.join("；")
                    )));
                }
                (custom_slots.clone(), s)
            } else {
                {
                    let corp = world
                        .corps
                        .get(corp_id)
                        .ok_or_else(|| CoreError::InvalidAction("未知公司".into()))?;
                    if t_thr >= 3 && !corp.unlocked_tags.contains("thruster_t3") {
                        return Err(CoreError::InvalidAction(
                            "推进器 T3 需先完成磁流体推进定律拟合或对应课题解锁".into(),
                        ));
                    }
                    if t_arm >= 3 && !corp.unlocked_tags.contains("armor_t3") {
                        return Err(CoreError::InvalidAction(
                            "复合装甲 T3 需先完成超材料装甲表征或对应课题解锁".into(),
                        ));
                    }
                    if t_auto >= 3 && !corp.unlocked_tags.contains("automation_t3") {
                        return Err(CoreError::InvalidAction(
                            "自动化航电 T3 需先完成量子飞控场论拟合或对应课题解锁".into(),
                        ));
                    }
                }
                let synth = corp_industry::synthesize_slots_for_hull_with_data(
                    world.data(),
                    world.corps.get(corp_id),
                    *hull_class,
                    t_auto,
                    t_arm >= 2,
                );
                let s = crate::v2::military::compute_frozen_blueprint_specs_for_data(
                    &rules_data,
                    *hull_class,
                    t_thr,
                    t_arm,
                    t_wpn,
                    t_auto,
                    process_id,
                );
                (synth, s)
            };
            let bp_id = world.ids.alloc("bp");
            let bp = BlueprintV2 {
                id: bp_id.clone(),
                owner_corp: corp_id.clone(),
                name: clean_name.chars().take(36).collect(),
                hull_class: *hull_class,
                thruster_tier: t_thr,
                armor_tier: t_arm,
                weapon_tier: t_wpn,
                automation_tier: t_auto,
                process_id: process_id.clone(),
                slots: final_slots,
                parent_blueprint_id: None,
                block_number: 1,
                prototype_tested: false,
                maturity_bp: 0,
                patent_id: None,
                specs,
                built_count: 0,
                created_day: world.clock.day,
                // --- [lego-ship-architect] ---
                block_layout: None,
                block_eval: None,
            };
            let corp = world
                .corps
                .get_mut(corp_id)
                .ok_or_else(|| CoreError::InvalidAction("未知公司".into()))?;
            corp.blueprints.insert(bp_id.clone(), bp);
            // --- [p4b-regional-yards] Register new Corp blueprint into 2A 450-day sharing pool ---
            let _ = crate::v2::regional_shipyards::register_imperial_corp_blueprint_for_sharing(
                world, corp_id, &bp_id,
            );
            Ok(format!(
                "定型并冻结蓝图「{clean_name}」({bp_id} · 首艘入坞将执行原型试航拟合)"
            ))
        }
        (
            Seat::Corp { corp_id },
            SeatCommand::SubmitRfqQuote {
                contract_id,
                blueprint_id,
                unit_price,
            },
        ) => contracts::submit_rfq_quote(world, corp_id, contract_id, blueprint_id, *unit_price),
        (
            Seat::Corp { corp_id },
            SeatCommand::StartShipBuild {
                blueprint_id,
                contract_id,
                lot_id,
                house_deal_id,
                deployment_mode,
                hull_custom_name,
                procurement_channel,
                max_quote_total,
                expected_quote_hash,
            },
        ) => corp_industry::start_ship_build_v2(
            world,
            corp_id,
            blueprint_id,
            contract_id.as_deref(),
            lot_id.as_deref(),
            house_deal_id.as_deref(),
            deployment_mode.as_deref(),
            hull_custom_name.as_deref(),
            *procurement_channel,
            *max_quote_total,
            expected_quote_hash.as_deref(),
        ),
        (Seat::Corp { corp_id }, SeatCommand::CancelShipBuild { job_id }) => {
            corp_industry::cancel_ship_build(world, corp_id, job_id)
        }
        // --- [phase0-clock-ledger] ---
        (
            Seat::Corp { corp_id },
            SeatCommand::MoveBuildJobToLayupMooring {
                job_id,
                resume_to_slipway,
            },
        ) => corp_industry::move_build_job_to_layup_mooring(
            world,
            corp_id,
            job_id,
            *resume_to_slipway,
        ),
        (Seat::Corp { corp_id }, SeatCommand::ForecloseLayupHull { job_id }) => {
            corp_industry::foreclose_layup_hull(world, corp_id, job_id)
        }
        (
            Seat::Corp { corp_id },
            SeatCommand::CloneBlueprintBlock {
                source_blueprint_id,
                new_name,
                slot_overrides,
            },
        ) => corp_industry::clone_blueprint_block(
            world,
            corp_id,
            source_blueprint_id,
            new_name.clone(),
            slot_overrides.clone(),
        ),
        (Seat::Corp { corp_id }, SeatCommand::ExpandAssemblyYard { scale }) => {
            corp_industry::expand_assembly_yard(world, corp_id, *scale)
        }
        (Seat::Corp { .. }, SeatCommand::QueueFactory { .. }) => Err(CoreError::InvalidAction(
            "V2.3 禁囤货制度生效：已取消旧仓库囤料队列，请使用 configure_production_line 配置七大组件车间产线，建造舰船时自动按单 JIT 排产！".into(),
        )),
        (
            Seat::Corp { corp_id },
            SeatCommand::MarketTrade {
                market,
                side,
                resource_id,
                quantity,
            },
        ) => {
            if side == "buy" {
                return Err(CoreError::InvalidAction(
                    "V2.3 禁囤货制度生效：严禁手动从市场买料囤货！造船/试车/大修时系统将按实时物价与关税 JIT 核价直订（仅允许 side=sell 变现矿权自产余矿）。".into(),
                ));
            }
            vic3_economy::execute_corp_market_trade(world, corp_id, market, side, resource_id, *quantity)
        }
        (
            Seat::Corp { corp_id },
            SeatCommand::BidConcession {
                auction_id,
                upfront_bid,
                committed_output,
            },
        ) => contracts::bid_concession(world, corp_id, auction_id, *upfront_bid, *committed_output),
        (Seat::Corp { corp_id }, SeatCommand::UpgradeConcessionInfra { concession_id }) => {
            contracts::upgrade_concession_infra(world, corp_id, concession_id)
        }
        (Seat::Corp { corp_id }, SeatCommand::ReplyKickback { demand_id, reply }) => {
            governance::reply_kickback(world, corp_id, demand_id, reply)
        }
        (
            Seat::Corp { corp_id },
            SeatCommand::RespondHouseDeal {
                deal_id,
                accept,
                blueprint_id,
            },
        ) => corp_industry::respond_house_deal_v2(
            world,
            corp_id,
            deal_id,
            *accept,
            blueprint_id.as_deref(),
        ),
        (
            Seat::Corp { corp_id },
            SeatCommand::RespondSurveyShipOrder {
                offer_id,
                accept,
                blueprint_id,
            },
        ) => survey::respond_survey_ship_order(
            world,
            corp_id,
            offer_id,
            *accept,
            blueprint_id.as_deref(),
        ),
        (
            Seat::Corp { corp_id },
            SeatCommand::ConfigureScienceBudgets {
                basic_monthly_budget,
                materials_monthly_budget,
                physics_weights_bp,
                materials_weights_bp,
            },
        ) => corp_science::configure_science_budgets(
            world,
            corp_id,
            *basic_monthly_budget,
            *materials_monthly_budget,
            *physics_weights_bp,
            *materials_weights_bp,
        ),
        (
            Seat::Corp { corp_id },
            SeatCommand::DesignComponentPrototype {
                name,
                category,
                subtype,
                material_family,
                process_id,
                intensity_bp,
                tuning_bp,
            },
        ) => corp_science::design_component_prototype(
            world,
            corp_id,
            name.clone(),
            *category,
            subtype.clone(),
            *material_family,
            process_id.clone(),
            *intensity_bp,
            *tuning_bp,
        ),
        (Seat::Corp { corp_id }, SeatCommand::RunComponentBenchTest { design_id }) => {
            corp_science::run_component_bench_test(world, corp_id, design_id)
        }
        (
            Seat::Corp { corp_id },
            SeatCommand::ScheduleScienceProbe {
                domain_id,
                intensity_bp,
                tuning_bp,
                material_family,
                scale_bp,
                idempotency_key,
            },
        ) => corp_science::schedule_science_probe(
            world,
            corp_id,
            domain_id,
            *intensity_bp,
            *tuning_bp,
            *material_family,
            *scale_bp,
            idempotency_key.as_deref().unwrap_or(""),
        ),
        (Seat::Corp { corp_id }, SeatCommand::CancelScienceProbe { probe_id }) => {
            corp_science::cancel_science_probe(world, corp_id, probe_id)
        }
        (Seat::Corp { corp_id }, SeatCommand::CancelLogisticsConvoy { convoy_id }) => {
            corp_logistics::cancel_logistics_convoy(world, corp_id, convoy_id)
        }
        (
            Seat::Corp { corp_id },
            SeatCommand::IterateComponentPrototype {
                design_id,
                intensity_bp,
                tuning_bp,
                material_family,
                process_id,
            },
        ) => corp_science::iterate_component_prototype(
            world,
            corp_id,
            design_id,
            *intensity_bp,
            *tuning_bp,
            *material_family,
            process_id.clone(),
        ),
        (
            Seat::Corp { corp_id },
            SeatCommand::RegisterPatent {
                target_kind,
                target_id,
                policy,
            },
        ) => corp_science::register_patent(world, corp_id, target_kind, target_id, *policy),
        (Seat::Corp { corp_id }, SeatCommand::SetPatentPolicy { patent_id, policy }) => {
            corp_science::set_patent_policy(world, corp_id, patent_id, *policy)
        }
        (Seat::Corp { corp_id }, SeatCommand::UpgradeWorkshop { workshop_id }) => {
            corp_industry::upgrade_workshop(world, corp_id, workshop_id)
        }
        (
            Seat::Corp { corp_id },
            SeatCommand::ConfigureProductionLine {
                workshop_id,
                line_mode,
                specialized_process,
                assigned_component_ids,
            },
        ) => corp_industry::configure_production_line(
            world,
            corp_id,
            workshop_id,
            *line_mode,
            specialized_process,
            assigned_component_ids.clone(),
        ),
        (Seat::Corp { corp_id }, SeatCommand::UnlockToolingImprovement { tooling_id }) => {
            corp_industry::unlock_tooling_improvement(world, corp_id, tooling_id)
        }
        (Seat::Corp { corp_id }, SeatCommand::SetShiftPolicy { overtime }) => {
            let corp = world
                .corps
                .get_mut(corp_id)
                .ok_or_else(|| CoreError::InvalidAction("未知公司".into()))?;
            corp.overtime_shift = *overtime;
            Ok(if *overtime {
                "已启用双班赶工制：船坞与四大车间日工时 +60%，月度固定薪资运维 +45%".into()
            } else {
                "已恢复标准常白班制：薪资运维与工时回归正常基准".into()
            })
        }
        (Seat::Corp { corp_id }, SeatCommand::SetCorpDoctrine { doctrine }) => {
            let corp = world
                .corps
                .get_mut(corp_id)
                .ok_or_else(|| CoreError::InvalidAction("未知公司".into()))?;
            corp.doctrine = *doctrine;
            let doc_zh = match doctrine {
                crate::v2::types::CorpDoctrine::VerticalTitan => "垂直整合巨企",
                crate::v2::types::CorpDoctrine::SkunkWorks => "前沿原型臭鼬院",
                crate::v2::types::CorpDoctrine::DefensePrime => "军工主承包商",
                crate::v2::types::CorpDoctrine::PatentSyndicate => "专利授权辛迪加",
                crate::v2::types::CorpDoctrine::FreeTrader => "星海自由商团",
            };
            Ok(format!("董事会已切换企业核心经营信条至「{doc_zh}」"))
        }
        (Seat::Corp { corp_id }, SeatCommand::BuildBranchFacility { planet_id, kind }) => {
            corp_logistics::build_branch_facility(world, corp_id, planet_id, *kind)
        }
        (
            Seat::Corp { corp_id },
            SeatCommand::DispatchWarehouseHaul {
                from_system_id,
                to_system_id,
                item_id,
                quantity,
            },
        ) => corp_logistics::dispatch_warehouse_haul(
            world,
            corp_id,
            from_system_id,
            to_system_id,
            item_id,
            *quantity,
        ),
        (Seat::Corp { corp_id }, SeatCommand::SetAutoHaulConcessions { enabled }) => {
            let corp = world
                .corps
                .get_mut(corp_id)
                .ok_or_else(|| CoreError::InvalidAction("未知公司".into()))?;
            corp.auto_haul_concessions = *enabled;
            Ok(if *enabled {
                "已开启外环矿区自动回运：闲置货船或商业船队将沿畅通航道自动将外地矿砂调回总部".into()
            } else {
                "已关闭外环矿区自动回运（外地矿产将留存当地仓库待手动调拨）".into()
            })
        }
        (
            Seat::Corp { corp_id },
            SeatCommand::AssignMiningVessel {
                ship_id,
                concession_id,
            },
        ) => corp_logistics::assign_mining_vessel(
            world,
            corp_id,
            ship_id,
            concession_id.as_deref(),
        ),
        (Seat::Corp { corp_id }, SeatCommand::ServiceNavalOverhaul { ship_id }) => {
            super::timed_ops::queue_naval_overhaul(world, corp_id, ship_id)
        }
        (
            Seat::Lord { .. } | Seat::Corp { .. },
            SeatCommand::CancelNavalOverhaul { job_id },
        ) => super::timed_ops::cancel_naval_overhaul(world, job_id),
        (Seat::Corp { corp_id }, SeatCommand::LobbyNobleHouse { house_id, gift }) => {
            corp_logistics::lobby_noble_house(world, corp_id, house_id, *gift)
        }
        (Seat::Corp { corp_id }, SeatCommand::SetSmugglingPosture { level }) => {
            let corp = world
                .corps
                .get_mut(corp_id)
                .ok_or_else(|| CoreError::InvalidAction("未知公司".into()))?;
            corp.smuggling_level = *level;
            Ok(format!("国际贸易关务策略已切换为 {:?}", level))
        }
        (Seat::Corp { corp_id }, SeatCommand::IssueCorpBond { amount }) => {
            corp_logistics::issue_corp_bond(world, corp_id, *amount)
        }
        (Seat::Corp { corp_id }, SeatCommand::RepayCorpBond { amount }) => {
            corp_logistics::repay_corp_bond(world, corp_id, *amount)
        }
        // --- [lego-ship-architect] ---
        (
            Seat::Corp { corp_id },
            SeatCommand::DesignMacroBlockBlueprint {
                name,
                layout,
                blueprint_id,
            },
        ) => {
            let msg = crate::v2::ship_blocks::design_macro_block_blueprint(
                world,
                corp_id,
                name.clone(),
                layout.clone(),
                blueprint_id.clone(),
            )?;
            // --- [p4b-regional-yards] ---
            crate::v2::regional_shipyards::sync_corp_innovations_to_sharing_pool(world);
            Ok(msg)
        }
        (
            Seat::Corp { corp_id },
            SeatCommand::DesignMultiDeckBlueprint {
                name,
                deck_layout,
                blueprint_id,
            },
        ) => {
            let msg = crate::v2::ship_blocks::design_multi_deck_blueprint(
                world,
                corp_id,
                name.clone(),
                deck_layout.clone(),
                blueprint_id.clone(),
            )?;
            // --- [p4b-regional-yards] ---
            crate::v2::regional_shipyards::sync_corp_innovations_to_sharing_pool(world);
            Ok(msg)
        }
        (
            seat,
            SeatCommand::RefitShipInteriorFitOut {
                ship_id,
                cell_fitouts,
            },
        ) => {
            let refit_corp_id = match seat {
                Seat::Corp { corp_id } => corp_id.clone(),
                Seat::Lord { polity_id } => {
                    let owns_or_vassal = world.assets.ships.get(ship_id).is_some_and(|sh| {
                        sh.owner == OwnerId::Polity(polity_id.clone())
                            || matches!(&sh.owner, OwnerId::NobleHouse(hid) if world.governance.houses.get(hid).is_some_and(|h| h.polity_id == *polity_id))
                    });
                    if !owns_or_vassal {
                        return Err(CoreError::InvalidAction(
                            "领主仅可为本国帝国舰船或本国贵族世家舰船申请港口内部重装修".into(),
                        ));
                    }
                    world
                        .host_corp_id_for_polity(polity_id)
                        .unwrap_or_else(|| world.player_corp_id.clone())
                }
                Seat::System => return Err(CoreError::InvalidAction("系统席位不可执行舰船重装修".into())),
            };
            super::timed_ops::queue_ship_interior_refit(
                world,
                &refit_corp_id,
                ship_id,
                cell_fitouts,
            )
        }
        (
            Seat::Lord { .. } | Seat::Corp { .. },
            SeatCommand::CancelShipRefit { job_id },
        ) => super::timed_ops::cancel_ship_refit(world, job_id),
        (
            seat @ (Seat::Lord { .. } | Seat::Corp { .. }),
            SeatCommand::CancelImperialDispatch { dispatch_id },
        ) => {
            let (pid, cid) = match seat {
                Seat::Lord { polity_id } => (polity_id.clone(), None),
                Seat::Corp { corp_id } => (
                    world
                        .corps
                        .get(corp_id)
                        .map(|c| c.host_polity_id.clone())
                        .unwrap_or_default(),
                    Some(corp_id.as_str()),
                ),
                Seat::System => (String::new(), None),
            };
            super::timed_ops::cancel_imperial_dispatch(world, &pid, cid, dispatch_id)
        }
        (
            Seat::Corp { corp_id },
            SeatCommand::UpdateCorpTutorial {
                active,
                skipped,
                claim_reward,
            },
        ) => {
            let host_pid = world
                .corps
                .get(corp_id)
                .ok_or_else(|| CoreError::InvalidAction("未知公司".into()))?
                .host_polity_id
                .clone();
            if *claim_reward {
                let already = world.corps[corp_id].tutorial.reward_claimed;
                if !already {
                    let reward_cr = world
                        .data()
                        .ux_and_tutorials
                        .corp_tutorial
                        .graduation_reward_cr
                        .max(0);
                    // Closed SFC reward transfer from household savings or the domestic enterprise fund.
                    let hh_acc = AccountId::Households(host_pid.clone());
                    let bonus = Milli::from_int(reward_cr);
                    if world.ledger.balance(&hh_acc) >= bonus + bonus {
                        world.ledger.transfer(
                            hh_acc,
                            AccountId::Corp(corp_id.clone()),
                            bonus,
                            "tutorial_corp_graduation_venture_grant",
                            None,
                        )?;
                    } else {
                        world.ledger.transfer(
                            AccountId::DomesticCorpPool(host_pid),
                            AccountId::Corp(corp_id.clone()),
                            bonus,
                            "tutorial_corp_graduation_industry_grant",
                            None,
                        )?;
                    }
                    let c = world.corps.get_mut(corp_id).unwrap();
                    c.tutorial.reward_claimed = true;
                    c.tutorial.completed = true;
                    c.tutorial.active = false;
                    return Ok(format!(
                        "🏭 恭喜从星港重工总师研修班毕业！企业账户获拨 +{reward_cr} 工业启动基金"
                    ));
                }
            }
            let c = world.corps.get_mut(corp_id).unwrap();
            if let Some(a) = active {
                c.tutorial.active = *a;
                if *a {
                    c.tutorial.skipped = false;
                }
            }
            if let Some(sk) = skipped {
                c.tutorial.skipped = *sk;
                if *sk {
                    c.tutorial.active = false;
                }
            }
            Ok(if c.tutorial.active {
                "企业总师新手引导已开启".into()
            } else {
                "企业总师新手引导已隐藏".into()
            })
        }
        (Seat::Corp { corp_id }, SeatCommand::AssignRdTeams { project_id, teams }) => {
            let max_teams = world.data().u32_at(
                "/rules/genesis_and_engine/legacy_rd_projects/max_teams_per_project",
                3,
            );
            let corp = world
                .corps
                .get_mut(corp_id)
                .ok_or_else(|| CoreError::InvalidAction("未知公司".into()))?;
            if corp.dividend_payable.raw() > 0 && *teams > 0 {
                return Err(CoreError::InvalidAction(
                    "存在未清偿的国有利润分成挂账 (DividendPayable)，暂禁新立/扩编高额研发".into(),
                ));
            }
            let other_used: u32 = corp
                .rd_projects
                .iter()
                .filter(|p| p.id != *project_id && !p.completed)
                .map(|p| p.assigned_teams)
                .sum();
            if other_used + *teams > corp.rd_team_capacity {
                return Err(CoreError::InvalidAction(format!(
                    "研发团队上限不足（总量 {}，已用 {}）",
                    corp.rd_team_capacity, other_used
                )));
            }
            let proj = corp
                .rd_projects
                .iter_mut()
                .find(|p| p.id == *project_id && !p.completed)
                .ok_or_else(|| CoreError::InvalidAction("未找到进行中的研发课题".into()))?;
            proj.assigned_teams = (*teams).min(max_teams);
            Ok(format!("研发课题「{}」配置 {} 支研发团队", proj.name, proj.assigned_teams))
        }
        (Seat::Corp { corp_id }, SeatCommand::ExpandShipyardBay) => {
            corp_industry::expand_assembly_yard(world, corp_id, crate::v2::types::YardScale::Small)
        }
        (
            Seat::Corp { corp_id },
            SeatCommand::InvestInDomesticFirm {
                firm_id,
                buy_stake_bp,
                offer_lift_veto,
            },
        ) => crate::v2::corporate_market::invest_in_domestic_firm(
            world,
            corp_id,
            firm_id,
            *buy_stake_bp,
            *offer_lift_veto,
        ),
        (
            Seat::Corp { corp_id },
            SeatCommand::DivestDomesticFirmEquity {
                firm_id,
                sell_stake_bp,
            },
        ) => crate::v2::corporate_market::divest_domestic_firm_equity(
            world,
            corp_id,
            firm_id,
            *sell_stake_bp,
        ),
        (Seat::Corp { corp_id }, SeatCommand::SellCorpShip { ship_id }) => {
            crate::v2::corp_logistics::sell_corp_ship(world, corp_id, ship_id)
        }
        (
            Seat::Corp { corp_id },
            SeatCommand::ToggleFirmSupplyContract { firm_id, enabled },
        ) => crate::v2::corporate_market::toggle_firm_supply_contract(
            world,
            corp_id,
            firm_id,
            *enabled,
        ),

        // =================== Shared Charter ===================
        (
            seat,
            SeatCommand::ProposeCharter {
                corp_tax_bp,
                profit_share_bp,
                audit_right,
                reserved_labor_bp,
                arms_export,
            },
        ) => contracts::propose_charter(
            world,
            seat,
            *corp_tax_bp,
            *profit_share_bp,
            *audit_right,
            *reserved_labor_bp,
            *arms_export,
        ),
        (seat, SeatCommand::RespondCharterProposal { accept }) => {
            contracts::respond_charter_proposal(world, seat, *accept)
        }
        // --- [prototype-pitch-ai] ---
        (
            Seat::Corp { corp_id },
            SeatCommand::PitchBlueprintToPolity {
                blueprint_id,
                target_polity_id,
                ask_prototype_price,
                pitch_kind,
            },
        ) => super::ship_pitch::pitch_blueprint_to_polity(
            world,
            corp_id,
            blueprint_id,
            target_polity_id,
            *ask_prototype_price,
            pitch_kind,
        ),
        (
            Seat::Corp { corp_id },
            SeatCommand::ReplyPitchCounterOffer {
                pitch_id,
                accept,
                revised_ask_price,
            },
        ) => super::ship_pitch::reply_pitch_counter_offer(
            world,
            corp_id,
            pitch_id,
            *accept,
            *revised_ask_price,
        ),
        (seat, SeatCommand::SettleSeaTrialCalibration { pitch_id, action }) => {
            super::ship_pitch::settle_sea_trial_calibration(world, seat, pitch_id, action)
        }
        (
            Seat::Corp { corp_id },
            SeatCommand::ConfigureTestbedShip {
                ship_id,
                action,
                component_id,
            },
        ) => super::ship_pitch::configure_testbed_ship(
            world,
            corp_id,
            ship_id,
            action,
            component_id.as_deref(),
        ),
        (
            seat,
            SeatCommand::RevisePitchDesign {
                pitch_id,
                directive,
                revised_ask_price,
                note,
            },
        ) => super::ship_pitch::revise_pitch_design(
            world,
            seat,
            pitch_id,
            directive,
            *revised_ask_price,
            note.as_deref(),
        ),
        // --- [phase2-space-city] ---
        (
            seat,
            SeatCommand::ConfigureShipSpaceCity {
                ship_id,
                resupply_policy,
                promenade_rent_bp,
                onboard_factory_mode,
            },
        ) => super::space_city::configure_ship_space_city(
            world,
            seat,
            ship_id,
            resupply_policy,
            *promenade_rent_bp,
            onboard_factory_mode,
        ),
        // --- [p4a-workshop-voyager] ---
        (
            seat,
            SeatCommand::ConfigureShipboardWorkshop {
                ship_id,
                target_component_kind,
                enabled,
            },
        ) => super::space_city::configure_shipboard_workshop(
            world,
            seat,
            ship_id,
            target_component_kind,
            *enabled,
        ),
        // --- [p3-damage-limphome] ---
        (
            seat,
            SeatCommand::SetFleetTargetRegionDoctrine {
                fleet_id,
                target_region,
            },
        ) => super::regional_combat::set_fleet_target_region_doctrine(
            world,
            seat,
            fleet_id,
            target_region,
        ),
        // --- [peacetime-dual-use-ops] ---
        (
            Seat::Lord { polity_id },
            SeatCommand::SetShipPeacetimeMode {
                ship_id,
                mode,
                target_planet_id,
            },
        ) => super::peacetime_ops::set_ship_peacetime_mode(
            world,
            polity_id,
            ship_id,
            mode,
            target_planet_id.clone(),
        ),
        (
            Seat::Lord { polity_id },
            SeatCommand::ApplyFleetPeacetimePreset { preset_id },
        ) => super::peacetime_ops::apply_fleet_peacetime_preset(world, polity_id, preset_id),
        // --- [ground-boarding-multi-branch] ---
        (
            Seat::Lord { polity_id },
            SeatCommand::ConfigureGroundDoctrine {
                training_rigor,
                env_kit,
                paladin_lineage,
            },
        ) => super::ground_warfare::configure_ground_doctrine(
            world,
            polity_id,
            training_rigor,
            env_kit,
            paladin_lineage,
        ),
        (
            Seat::Lord { polity_id },
            SeatCommand::RecruitGroundRegiment {
                planet_id,
                unit_kind,
                count_k,
            },
        ) => {
            ensure_monarch_direct_rule_available(world, polity_id, Some(planet_id))?;
            super::ground_warfare::recruit_ground_regiment(
                world, polity_id, planet_id, unit_kind, *count_k,
            )
        }
        (
            Seat::Lord { polity_id },
            SeatCommand::EmbarkGroundForces {
                planet_id,
                ship_id,
                unit_kind,
                heads,
            },
        ) => super::ground_warfare::embark_ground_forces(
            world, polity_id, planet_id, ship_id, unit_kind, *heads,
        ),
        (
            Seat::Lord { polity_id },
            SeatCommand::LaunchPlanetaryInvasion {
                planet_id,
                attacker_fleet_id,
            },
        ) => super::ground_warfare::launch_planetary_invasion(
            world,
            polity_id,
            planet_id,
            attacker_fleet_id,
        ),
        // --- [vanguard-elite-wargear & streamlined 1..=3 strike armadas] ---
        (
            Seat::Lord { polity_id },
            SeatCommand::SetForceDoctrine {
                posture,
                preferred_route,
            },
        ) => super::vanguard::set_force_doctrine(
            world,
            polity_id,
            posture,
            preferred_route.as_deref(),
        ),
        (
            Seat::Lord { polity_id },
            SeatCommand::StartVanguardRecruit {
                planet_id,
                is_apex,
                is_monarch_self,
                route_kind,
                custom_name,
            },
        ) => super::vanguard::start_vanguard_recruit(
            world,
            polity_id,
            planet_id,
            *is_apex,
            *is_monarch_self,
            route_kind.as_deref(),
            custom_name.as_deref(),
        ),
        (
            Seat::Lord { polity_id },
            SeatCommand::CancelVanguardRecruit { job_id },
        ) => super::vanguard::cancel_vanguard_recruit(world, polity_id, job_id),
        (
            Seat::Lord { polity_id },
            SeatCommand::StartWargearForgeOrRd {
                part_id,
                is_rd_prototype,
            },
        ) => super::vanguard::start_wargear_forge_or_rd(
            world,
            polity_id,
            None,
            part_id,
            *is_rd_prototype,
        ),
        (
            Seat::Corp { corp_id },
            SeatCommand::StartWargearForgeOrRd {
                part_id,
                is_rd_prototype,
            },
        ) => {
            let host_pid = world
                .corps
                .get(corp_id)
                .map(|c| c.host_polity_id.clone())
                .ok_or_else(|| CoreError::InvalidAction(format!("找不到巨企: {corp_id}")))?;
            super::vanguard::start_wargear_forge_or_rd(
                world,
                &host_pid,
                Some(corp_id),
                part_id,
                *is_rd_prototype,
            )
        }
        (Seat::Lord { polity_id }, SeatCommand::CancelWargearJob { job_id }) => {
            super::vanguard::cancel_wargear_job(world, polity_id, job_id)
        }
        (Seat::Corp { corp_id }, SeatCommand::CancelWargearJob { job_id }) => {
            let host_pid = world
                .corps
                .get(corp_id)
                .map(|c| c.host_polity_id.clone())
                .ok_or_else(|| CoreError::InvalidAction(format!("找不到巨企: {corp_id}")))?;
            super::vanguard::cancel_wargear_job(world, &host_pid, job_id)
        }
        (
            Seat::Lord { polity_id },
            SeatCommand::StartVanguardEquipRefit {
                warrior_id,
                slot_items,
            },
        ) => super::vanguard::start_vanguard_equip_refit(world, polity_id, warrior_id, slot_items),
        (
            Seat::Lord { polity_id },
            SeatCommand::CancelVanguardRefit { job_id },
        ) => super::vanguard::cancel_vanguard_refit(world, polity_id, job_id),
        (
            Seat::Lord { polity_id },
            SeatCommand::EmbarkVanguardWarrior {
                warrior_id,
                ship_id,
            },
        ) => super::vanguard::embark_vanguard_warrior(
            world,
            polity_id,
            warrior_id,
            ship_id.as_deref(),
        ),
        (
            Seat::Lord { polity_id },
            SeatCommand::CustomizeVanguardWarrior {
                warrior_id,
                custom_name,
                honorific_title,
            },
        ) => super::vanguard::customize_vanguard_warrior(
            world,
            polity_id,
            warrior_id,
            custom_name.as_deref(),
            honorific_title.as_deref(),
        ),
        (
            Seat::Lord { polity_id },
            SeatCommand::StartVanguardRevival {
                warrior_id,
                deluxe_protocol,
            },
        ) => super::vanguard::start_vanguard_revival(world, polity_id, warrior_id, *deluxe_protocol),
        (
            Seat::Lord { polity_id },
            SeatCommand::CancelVanguardRevival { job_id },
        ) => super::vanguard::cancel_vanguard_revival(world, polity_id, job_id),
        (Seat::Lord { polity_id }, SeatCommand::ConsolidateStrikeFleets) => {
            super::vanguard::consolidate_strike_fleets(world, polity_id, true)
        }
        // --- [wild-deep-space-factions] ---
        (
            seat @ (Seat::Lord { .. } | Seat::Corp { .. }),
            SeatCommand::InteractWildFaction {
                faction_id,
                action,
                target_polity_id,
            },
        ) => super::wild_factions::interact_wild_faction(
            world,
            seat,
            faction_id,
            action,
            target_polity_id.as_deref(),
        ),
        (
            Seat::Lord { polity_id },
            SeatCommand::PurgeRiftCorruption { planet_id },
        ) => super::timed_ops::queue_purge_rift_corruption(world, polity_id, planet_id),
        // --- [multideck-boarding-v2 & occupation] ---
        (
            Seat::Lord { polity_id },
            SeatCommand::SetShipBoardingDoctrine {
                fleet_id,
                ship_id,
                ext_offense,
                int_offense,
                ext_defense,
                int_defense,
            },
        ) => super::boarding_combat::set_ship_boarding_doctrine(
            world,
            polity_id,
            fleet_id.as_deref(),
            ship_id.as_deref(),
            super::boarding_combat::BoardingDoctrineSet {
                ext_offense: *ext_offense,
                int_offense: *int_offense,
                ext_defense: *ext_defense,
                int_defense: *int_defense,
            },
            true,
        ),
        (
            Seat::Lord { polity_id },
            SeatCommand::RequestBoardingSupport {
                campaign_id,
                target_ship_id,
                side,
                desired_heads,
                expiry_day,
            },
        ) => super::boarding_combat::request_boarding_support(
            world,
            polity_id,
            campaign_id,
            target_ship_id,
            *side,
            *desired_heads,
            *expiry_day,
        ),
        (
            Seat::Lord { polity_id },
            SeatCommand::DispatchBoardingWave {
                campaign_id,
                target_ship_id,
                source_fleet_id,
                source_ship_id,
                side,
                unit_kind,
                heads,
                entry_face_idx,
            },
        ) => super::boarding_combat::dispatch_boarding_wave(
            world,
            polity_id,
            campaign_id,
            target_ship_id,
            source_fleet_id,
            source_ship_id.as_deref(),
            *side,
            unit_kind.as_deref(),
            *heads,
            *entry_face_idx,
            true,
        ),
        (
            Seat::Lord { polity_id },
            SeatCommand::TriggerBoardingEmergency {
                campaign_id,
                target_ship_id,
                action,
                deck_z,
            },
        ) => super::boarding_combat::trigger_boarding_emergency(
            world,
            polity_id,
            campaign_id,
            target_ship_id,
            *action,
            *deck_z,
        ),
        (
            Seat::Lord { polity_id },
            SeatCommand::SetBoardingMissionPlan {
                campaign_id,
                target_ship_id,
                mission_plan,
            },
        ) => super::boarding_combat::set_boarding_mission_plan(
            world,
            polity_id,
            campaign_id,
            target_ship_id,
            *mission_plan,
        ),
        (
            Seat::Lord { polity_id },
            SeatCommand::InfiltrateShipIntel {
                target_ship_id,
                deep_core_probe,
            },
        ) => super::timed_ops::queue_infiltrate_ship_intel(
            world,
            polity_id,
            target_ship_id,
            *deep_core_probe,
        ),
        (
            Seat::Lord { polity_id },
            SeatCommand::SetOrbitalOperation { system_id, stance },
        ) => super::occupation::set_orbital_operation(world, polity_id, system_id, *stance),
        // --- [phase2-patent-ecosystem] ---
        (
            Seat::Corp { corp_id },
            SeatCommand::SetActiveRdFrontiers {
                frontiers,
                monthly_budget_per_frontier,
            },
        ) => crate::v2::patent_ecosystem::set_active_rd_frontiers(
            world,
            corp_id,
            frontiers.clone(),
            *monthly_budget_per_frontier,
        ),
        (
            Seat::Corp { corp_id },
            SeatCommand::PublishPatentListing {
                frontier_or_patent_id,
                license_mode,
                upfront_fee,
                per_hull_royalty,
            },
        ) => crate::v2::patent_ecosystem::publish_patent_listing(
            world,
            corp_id,
            frontier_or_patent_id.clone(),
            license_mode.clone(),
            *upfront_fee,
            *per_hull_royalty,
        ),
        (
            Seat::Corp { corp_id },
            SeatCommand::LicenseVendorPatent {
                vendor_id,
                license_mode,
            },
        ) => crate::v2::patent_ecosystem::license_vendor_patent(
            world,
            corp_id,
            vendor_id.clone(),
            license_mode.clone(),
        ),
        (
            Seat::Corp { corp_id },
            SeatCommand::AcquireVendorEquity {
                vendor_id,
                target_share_bp,
            },
        ) => crate::v2::patent_ecosystem::acquire_vendor_equity(
            world,
            corp_id,
            vendor_id.clone(),
            *target_share_bp,
        ),
        (
            Seat::Corp { corp_id },
            SeatCommand::ToggleVendorExportEmbargo {
                vendor_id,
                embargo_foreign,
            },
        ) => crate::v2::patent_ecosystem::toggle_vendor_export_embargo(
            world,
            corp_id,
            vendor_id.clone(),
            *embargo_foreign,
        ),
        // --- [p3-boarding-cutaway] ---
        (
            Seat::Lord { polity_id },
            SeatCommand::LaunchMarineBoardingAssault {
                attacker_fleet_id,
                target_ship_id,
            },
        ) => super::boarding_combat::launch_marine_boarding_assault(
            world,
            polity_id,
            attacker_fleet_id,
            target_ship_id,
            true,
        ),
        (
            _,
            SeatCommand::ManageShipPrisoners {
                ship_id,
                action,
                ransom_price,
            },
        ) => super::boarding_combat::manage_ship_prisoners(
            world,
            seat,
            ship_id,
            action,
            *ransom_price,
        ),
        (_, SeatCommand::ReverseEngineerCapturedShip { ship_id }) => {
            super::timed_ops::queue_reverse_engineer_captured_ship(world, seat, ship_id)
        }
        // --- [p3-blindbox-century] ---
        (
            seat,
            SeatCommand::ResolveBlindBoxAnomaly {
                anomaly_id,
                tactic,
            },
        ) => crate::v2::blind_box::resolve_blind_box_anomaly(world, seat, anomaly_id, tactic),
        (
            seat,
            SeatCommand::RedeemBlindBoxSampleForRd {
                sample_id,
                target_frontier,
            },
        ) => crate::v2::blind_box::redeem_blind_box_sample_for_rd(
            world,
            seat,
            sample_id,
            target_frontier,
        ),

        // --- [lord-social-science] ---
        (
            Seat::Lord { polity_id },
            cmd @ (SeatCommand::LaunchSocialSurvey { .. }
            | SeatCommand::RegisterPracticeVersion { .. }
            | SeatCommand::StartSocialPilot { .. }
            | SeatCommand::CancelSocialPilot { .. }
            | SeatCommand::SetSocialSteering { .. }
            | SeatCommand::SetCivicLineDirective { .. }
            | SeatCommand::OfferCapitalCompact { .. }
            | SeatCommand::TerminateCapitalCompact { .. }
            | SeatCommand::AmendCouncilCharter { .. }
            | SeatCommand::AppointCouncilSeat { .. }
            | SeatCommand::SetContingencyRule { .. }
            | SeatCommand::SetCulturalVision { .. }
            | SeatCommand::SetSocialResearchPlan { .. }
            | SeatCommand::LaunchCompetingStudy { .. }
            | SeatCommand::CancelSocialStudy { .. }
            | SeatCommand::SaveInstitutionBlueprint { .. }
            | SeatCommand::StartInstitutionPilot { .. }
            | SeatCommand::CancelInstitutionPilot { .. }
            | SeatCommand::SubmitInstitutionForEnactment { .. }
            | SeatCommand::RetireInstitution { .. }
            | SeatCommand::CancelInstitutionRollout { .. }
            | SeatCommand::ProclaimAscension { .. }),
        ) => super::society::apply_society_command(world, polity_id, cmd),

        (
            seat @ (Seat::Lord { .. } | Seat::Corp { .. }),
            SeatCommand::CustomAction { action_id, params },
        ) => execute_custom_action(world, seat, action_id, params),

        // =================== System Commands ===================
        (
            Seat::System,
            SeatCommand::SystemSwitchController {
                seat: target_seat,
                controller,
                reason,
            },
        ) => {
            match target_seat {
                Seat::Lord { polity_id } => {
                    if let Some(p) = world.polities.get_mut(polity_id) {
                        p.controller = controller.clone();
                    }
                }
                Seat::Corp { corp_id } => {
                    if let Some(c) = world.corps.get_mut(corp_id) {
                        c.controller = controller.clone();
                    }
                }
                Seat::System => {}
            }
            Ok(format!("系统切换席位 {:?} 控制器 -> {:?}（{}）", target_seat, controller, reason))
        }
        _ => Err(CoreError::InvalidAction("席位与指令不匹配".into())),
    }
}

fn execute_custom_action(
    world: &mut WorldV2,
    seat: &Seat,
    action_id: &str,
    params: &BTreeMap<String, serde_json::Value>,
) -> Result<String, CoreError> {
    let (seat_role, own_polity_id, own_corp_id) = match seat {
        Seat::Lord { polity_id } => (
            "lord",
            polity_id.clone(),
            world.host_corp_id_for_polity(polity_id).unwrap_or_default(),
        ),
        Seat::Corp { corp_id } => (
            "corp",
            world
                .corps
                .get(corp_id)
                .map(|c| c.host_polity_id.clone())
                .unwrap_or_default(),
            corp_id.clone(),
        ),
        Seat::System => {
            return Err(CoreError::InvalidAction(
                "系统席位不可执行动态玩家命令".into(),
            ))
        }
    };
    let treasury_milli = world
        .ledger
        .balance(&AccountId::Polity(own_polity_id.clone()))
        .raw();
    let corp_cash_milli = if own_corp_id.is_empty() {
        0
    } else {
        world
            .ledger
            .balance(&AccountId::Corp(own_corp_id.clone()))
            .raw()
    };
    let ctx = serde_json::json!({
        "action_id": action_id,
        "seat_role": seat_role,
        "polity_id": own_polity_id,
        "corp_id": own_corp_id,
        "treasury_milli": treasury_milli,
        "corp_cash_milli": corp_cash_milli,
        "day": world.clock.day,
        "month": world.clock.month_index(),
        "params": params,
    });
    let out = super::policy_host::eval_world_lua_policy(
        world,
        "commands/custom_actions.lua",
        "execute_action",
        &ctx,
    )?;
    if out.get("ok").and_then(|v| v.as_bool()) != Some(true) {
        let err_msg = out
            .get("error")
            .and_then(|v| v.as_str())
            .unwrap_or("动态脚本指令被拒绝");
        return Err(CoreError::InvalidAction(err_msg.to_string()));
    }
    if let Some(effects) = out.get("effects").and_then(|v| v.as_array()) {
        for eff in effects {
            let kind = eff
                .get("kind")
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            match kind {
                "set_custom_state" => {
                    let scope = eff
                        .get("scope")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default();
                    let allowed = match seat_role {
                        "lord" => scope == format!("lord:{own_polity_id}") || scope == "shared",
                        "corp" => scope == format!("corp:{own_corp_id}") || scope == "shared",
                        _ => false,
                    };
                    if !allowed {
                        return Err(CoreError::InvalidAction(format!(
                            "动态命令越权写入自定义状态域 `{scope}`"
                        )));
                    }
                    let key = eff
                        .get("key")
                        .and_then(|v| v.as_str())
                        .filter(|s| !s.is_empty())
                        .ok_or_else(|| {
                            CoreError::InvalidAction("set_custom_state 缺少非空 key".into())
                        })?;
                    let val = eff.get("value").cloned().unwrap_or(serde_json::Value::Null);
                    world
                        .custom_state_mut()
                        .entry(scope.to_string())
                        .or_default()
                        .insert(key.to_string(), val);
                }
                "ledger_transfer_polity_to_households" => {
                    if seat_role != "lord" {
                        return Err(CoreError::InvalidAction(
                            "仅领主席位可划拨国库资金至居民账户".into(),
                        ));
                    }
                    let pid = eff
                        .get("polity_id")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default();
                    if pid != own_polity_id {
                        return Err(CoreError::InvalidAction("国库划拨政权 ID 不匹配".into()));
                    }
                    let amt = eff.get("amount_milli").and_then(|v| v.as_i64()).unwrap_or(0);
                    if amt <= 0 {
                        return Err(CoreError::InvalidAction("划拨金额必须为正整数".into()));
                    }
                    let memo = eff
                        .get("memo")
                        .and_then(|v| v.as_str())
                        .unwrap_or("custom_action_polity_to_households");
                    world.ledger.transfer(
                        AccountId::Polity(own_polity_id.clone()),
                        AccountId::Households(own_polity_id.clone()),
                        Milli(amt),
                        memo,
                        None,
                    )?;
                }
                "ledger_transfer_corp_to_households" => {
                    if seat_role != "corp" {
                        return Err(CoreError::InvalidAction(
                            "仅公司席位可划拨企业资金至居民账户".into(),
                        ));
                    }
                    let cid = eff
                        .get("corp_id")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default();
                    if cid != own_corp_id {
                        return Err(CoreError::InvalidAction("企业划拨公司 ID 不匹配".into()));
                    }
                    let amt = eff.get("amount_milli").and_then(|v| v.as_i64()).unwrap_or(0);
                    if amt <= 0 {
                        return Err(CoreError::InvalidAction("划拨金额必须为正整数".into()));
                    }
                    let memo = eff
                        .get("memo")
                        .and_then(|v| v.as_str())
                        .unwrap_or("custom_action_corp_to_households");
                    world.ledger.transfer(
                        AccountId::Corp(own_corp_id.clone()),
                        AccountId::Households(own_polity_id.clone()),
                        Milli(amt),
                        memo,
                        None,
                    )?;
                }
                "adjust_capital_stability_bp" => {
                    if seat_role != "lord" {
                        return Err(CoreError::InvalidAction(
                            "仅领主席位可调整首都稳定度".into(),
                        ));
                    }
                    let delta = eff.get("delta_bp").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
                    if let Some(cap_pid) = world
                        .polities
                        .get(&own_polity_id)
                        .map(|p| p.capital_planet_id.clone())
                    {
                        if let Some(pl) = world.galaxy.planets.get_mut(&cap_pid) {
                            pl.stability_bp = (pl.stability_bp + delta).clamp(0, 10_000);
                        }
                    }
                }
                other => {
                    return Err(CoreError::InvalidAction(format!(
                        "未知的动态命令效果类型 `{other}`"
                    )));
                }
            }
        }
    }
    world.ledger.verify_invariants()?;
    Ok(out
        .get("message")
        .and_then(|v| v.as_str())
        .unwrap_or("动态指令已执行")
        .to_string())
}

fn settle_colonies_and_rd_month(world: &mut WorldV2) -> Vec<String> {
    let colony_data = world.data_arc();
    let mut notes = Vec::new();
    let colony_min_pop = world
        .data()
        .i64_at("/rules/genesis_and_engine/colony_and_events/colony_completion_min_pop", 800);
    let planet_pop_cap = world
        .data()
        .i64_at("/rules/genesis_and_engine/colony_and_events/planet_pop_cap", 12_000);
    let routing_bp: [u16; 3] = world
        .data()
        .section("/rules/genesis_and_engine/colony_and_events/new_colony_routing_bp")
        .and_then(|v| v.as_array())
        .filter(|a| a.len() == 3)
        .map(|a| {
            [
                a[0].as_u64().unwrap_or(2_000) as u16,
                a[1].as_u64().unwrap_or(5_000) as u16,
                a[2].as_u64().unwrap_or(3_000) as u16,
            ]
        })
        .unwrap_or([2_000, 5_000, 3_000]);
    let default_hops = world
        .data()
        .u32_at("/rules/genesis_and_engine/colony_and_events/new_colony_default_hops", 2);

    // 1. Advance colony construction countdowns
    let mut completed_colonies: Vec<(String, String, String)> = Vec::new();
    let mut operational_planets: Vec<(String, String, i64)> = Vec::new();
    for pl in world.galaxy.planets.values_mut() {
        if let ColonizationStage::Colony { months_left } = pl.stage {
            if months_left <= 1 {
                pl.stage = ColonizationStage::Operational;
                pl.population = pl.population.max(colony_min_pop);
                if let Some(ref pid) = pl.owner_polity {
                    completed_colonies.push((pid.clone(), pl.id.clone(), pl.system_id.clone()));
                }
            } else {
                pl.stage = ColonizationStage::Colony {
                    months_left: months_left - 1,
                };
            }
        } else if matches!(pl.stage, ColonizationStage::Operational) {
            if let Some(ref pid) = pl.owner_polity {
                operational_planets.push((pid.clone(), pl.id.clone(), pl.population));
            }
        }
    }
    let min_planet_pop = world
        .data()
        .i64_at("/economy/macro_and_sectors/planet_construction_and_demographics/min_planet_pop", 50)
        .max(1);
    let dem_outcomes = super::policy::advance_planet_demographics_batch(world, &operational_planets);
    for ((pid, pl_id, _), mut outcome) in operational_planets.into_iter().zip(dem_outcomes) {
        // Single authoritative working-age stock-flow commit:
        // ΔWorkforce = maturing_workforce (lagged birth cohort) − retirement & excess mortality exits.
        // Applied atomically in exact lockstep to both `pl.population` and `pool.civilian_persons` (0 drift!).
        let raw_net = outcome.maturing_workforce - outcome.total_exits;
        let applied_net = if let Some(pl) = world.galaxy.planets.get_mut(&pl_id) {
            let prev_pop = pl.population;
            let next_pop = (prev_pop + raw_net).clamp(min_planet_pop, planet_pop_cap);
            pl.population = next_pop;
            let applied = next_pop - prev_pop;
            outcome.breakdown.last_migration_persons = 0;
            outcome.breakdown.net_change_persons = applied.saturating_mul(PERSONS_PER_POP);
            pl.dev.economy.pop_growth_delta = applied;
            pl.dev.economy.demographics = outcome.breakdown;
            applied
        } else {
            0
        };
        if let Some(pol) = world.polities.get_mut(&pid) {
            if let Some(pool) = pol.pop_pools.get_mut(&pl_id) {
                if applied_net != 0 {
                    pool.civilian_persons = (pool.civilian_persons
                        + applied_net.saturating_mul(PERSONS_PER_POP))
                    .max(PERSONS_PER_POP);
                }
                pool.monthly_drafted_persons = 0;
            }
        }
        if outcome.maturing_workforce > 0 || outcome.total_exits > 0 {
            crate::v2::society::strata::apply_demographic_turnover(
                world,
                &pid,
                &pl_id,
                outcome.maturing_workforce.saturating_mul(PERSONS_PER_POP),
                outcome.total_exits.saturating_mul(PERSONS_PER_POP),
            );
        }
    }

    for (pid, pl_id, _sid) in completed_colonies {
        if let Some(rec) = world.governance.timed_ops.colony_records.remove(&pl_id) {
            if world.ledger.work_funds.contains_key(&rec.work_order_id) {
                let _ = super::work_orders::settle(&mut world.ledger, &rec.work_order_id, 0);
            }
        }
        if let Some(pl) = world.galaxy.planets.get_mut(&pl_id) {
            crate::v2::planetary::init_new_colony_development_with_data(pl, &colony_data);
        }
        let cap_sys = world
            .polities
            .get(&pid)
            .map(|p| p.capital_system_id.clone())
            .unwrap_or_default();
        if let Some(pol) = world.polities.get_mut(&pid) {
            pol.pop_pools.entry(pl_id.clone()).or_insert(PlanetPopPool {
                civilian_persons: colony_min_pop * PERSONS_PER_POP,
                ..Default::default()
            });
            pol.fiscal
                .planet_routing
                .entry(pl_id.clone())
                .or_insert(PlanetaryResourceRouting {
                    depot_system_id: cap_sys,
                    store_depot_bp: routing_bp[0],
                    sell_domestic_bp: routing_bp[1],
                    export_intl_bp: routing_bp[2],
                });
        }
        world
            .governance
            .planets
            .entry(pl_id.clone())
            .or_insert(PlanetGovRecord {
                planet_id: pl_id.clone(),
                governance: PlanetGovernance::DirectRule,
                cached_hops: default_hops,
                effective_hops: default_hops,
                blockade_hysteresis_months: 0,
                turnover_penalty_months: 0,
                kickback_refused_months: 0,
                last_tax_gross: Milli::ZERO,
                last_tax_remitted: Milli::ZERO,
                last_admin_cost: Milli::ZERO,
            });
        if pid == world.player_polity_id {
            let pname = world
                .galaxy
                .planets
                .get(&pl_id)
                .map(|p| p.name.clone())
                .unwrap_or_else(|| pl_id.clone());
            notes.push(format!("新殖民地「{pname}」建成投产，领主可决定直辖/分封贵族/委任总督"));
        }
    }

    // 2. Advance Corporate R&D projects via `narrative/engine_rules.lua`
    let corp_data = world.data_arc();
    let corp_ids: Vec<String> = world.corps.keys().cloned().collect();
    for cid in corp_ids {
        let host_polity = world
            .corps
            .get(&cid)
            .map(|c| c.host_polity_id.clone())
            .unwrap_or_default();
        let mut rd_spend_total = Milli::ZERO;
        let mut unlocked_names = Vec::new();

        if let Some(corp) = world.corps.get_mut(&cid) {
            for proj in &mut corp.rd_projects {
                if proj.completed || proj.assigned_teams == 0 {
                    continue;
                }
                let cost = proj.monthly_cost.mul_bp((proj.assigned_teams as i64) * 10_000);
                if world
                    .ledger
                    .transfer(
                        AccountId::Corp(cid.clone()),
                        AccountId::Households(host_polity.clone()),
                        cost,
                        format!("rd_budget:{}", proj.id),
                        None,
                    )
                    .is_ok()
                {
                    rd_spend_total += cost;
                    let gain_milli = super::policy_host::eval_data_lua_policy(
                        &corp_data,
                        "narrative/engine_rules.lua",
                        "compute_legacy_rd_project_gain",
                        &serde_json::json!({ "assigned_teams": proj.assigned_teams }),
                    )
                    .ok()
                    .and_then(|v| v.get("gain_milli").and_then(|x| x.as_i64()))
                    .unwrap_or(0);
                    proj.progress += Milli(gain_milli);
                    if proj.progress.raw() >= proj.work_required.raw() {
                        proj.completed = true;
                        proj.assigned_teams = 0;
                        corp.unlocked_tags.insert(proj.unlock_tag.clone());
                        unlocked_names.push(proj.name.clone());
                    }
                }
            }
            corp.monthly_rd_acc += rd_spend_total;
        }
        for name in unlocked_names {
            notes.push(format!("公司研发结项：「{name}」已解锁新一代舰船部件"));
        }
    }
    notes
}

// --- [p3-blindbox-century] Consolidate stationary detached retreat splinter fleets at the same port ---
fn consolidate_idle_retreat_splinter_fleets(world: &mut WorldV2) {
    let retreat_prefix = world
        .data()
        .str_at(
            "/rules/genesis_and_engine/colony_and_events/retreat_splinter_prefix",
            "撤退分舰队",
        )
        .to_string();
    let reserve_prefix = world
        .data()
        .str_at(
            "/rules/genesis_and_engine/colony_and_events/reserve_splinter_prefix",
            "待编预备分舰队",
        )
        .to_string();
    let battle_sys: std::collections::BTreeSet<String> =
        world.battles.iter().map(|b| b.system_id.clone()).collect();
    let polity_ids: Vec<String> = world.polities.keys().cloned().collect();
    for pid in polity_ids {
        if crate::v2::wild_factions::is_non_civilized_polity(&pid) {
            continue;
        }
        // Automatically fold idle same-system sovereign warship splinters into primary strike armadas!
        let _ = super::vanguard::consolidate_strike_fleets(world, &pid, false);
        let merges: Vec<(String, Option<String>, Vec<String>)> = {
            let Some(pol) = world.polities.get(&pid) else {
                continue;
            };
            if pol.fleets.len() <= 2 {
                continue;
            };
            // Primary stationary royal fleet per non-battle system (preferring active combat fleets over reserve anchorages)
            let mut anchor_by_sys: std::collections::BTreeMap<String, String> =
                std::collections::BTreeMap::new();
            for f in pol.fleets.values() {
                if f.owner_house.is_none()
                    && !f.name.starts_with(&retreat_prefix)
                    && !f.name.starts_with(&reserve_prefix)
                    && f.route.is_empty()
                    && f.travel_days_left == 0
                    && !f.ship_ids.is_empty()
                    && !battle_sys.contains(&f.system_id)
                {
                    anchor_by_sys
                        .entry(f.system_id.clone())
                        .or_insert_with(|| f.id.clone());
                }
            }
            for f in pol.fleets.values() {
                if f.owner_house.is_none()
                    && f.route.is_empty()
                    && f.travel_days_left == 0
                    && !f.ship_ids.is_empty()
                    && !battle_sys.contains(&f.system_id)
                {
                    anchor_by_sys
                        .entry(f.system_id.clone())
                        .or_insert_with(|| f.id.clone());
                }
            }
            let mut list = Vec::new();
            for f in pol.fleets.values() {
                let is_retreat_splinter = f.name.starts_with(&retreat_prefix);
                let is_crewed_reserve_splinter = f.name.starts_with(&reserve_prefix)
                    && f.ship_ids.iter().all(|sid| {
                        world.assets.ships.get(sid).is_none_or(|s| {
                            !military::is_warship(s.specs.hull_class)
                                || s.crew_assigned >= s.specs.crew_min
                        })
                    });
                if f.owner_house.is_none()
                    && (is_retreat_splinter || is_crewed_reserve_splinter)
                    && f.route.is_empty()
                    && f.travel_days_left == 0
                    && !battle_sys.contains(&f.system_id)
                {
                    if let Some(anchor_id) = anchor_by_sys.get(&f.system_id) {
                        if anchor_id != &f.id {
                            list.push((f.id.clone(), Some(anchor_id.clone()), f.ship_ids.clone()));
                        }
                    } else if f.ship_ids.is_empty() {
                        list.push((f.id.clone(), None, Vec::new()));
                    }
                }
            }
            list
        };
        for (src_fid, dst_fid_opt, ship_ids) in merges {
            if let Some(ref dst_fid) = dst_fid_opt {
                for sid in &ship_ids {
                    if let Some(sh) = world.assets.ships.get_mut(sid) {
                        sh.fleet_id = Some(dst_fid.clone());
                    }
                }
            }
            if let Some(pol) = world.polities.get_mut(&pid) {
                if let Some(dst_fid) = dst_fid_opt {
                    if let Some(dst) = pol.fleets.get_mut(&dst_fid) {
                        for sid in ship_ids {
                            if !dst.ship_ids.contains(&sid) {
                                dst.ship_ids.push(sid);
                            }
                        }
                    }
                }
                pol.fleets.remove(&src_fid);
            }
        }
    }
}
/// Pure-Rust daily tick (STRICTLY 0 Lua calls!) + Monthly 1st macro settlement.
/// Optional zero-state-impact micro-phase wall-clock breakdown (in microseconds) for benchmark profiling.
#[derive(Debug, Default, Clone)]
pub struct StepDayPhaseTimings {
    pub corp_us: u64,
    pub military_us: u64,
    pub boarding_us: u64,
    pub ground_us: u64,
    pub space_city_us: u64,
    pub regional_combat_us: u64,
    pub peacetime_policy_us: u64,
    pub world_systems_us: u64,
    pub wild_swarm_us: u64,
    pub ai_react_us: u64,
    pub ai_ground_us: u64,
    pub ai_apply_us: u64,
    pub banking_us: u64,
    pub month_boundary_us: u64,
    pub days_profiled: u64,
    // Fine-grained monthly breakdown (populated only when profiling is enabled)
    pub m_pre_econ_us: u64,
    pub m_planetary_us: u64,
    pub m_gov_policy_us: u64,
    pub m_corp_mkt_us: u64,
    pub m_vassal_ai_us: u64,
    pub m_vic3_us: u64,
    pub m_pitch_scity_us: u64,
    pub m_patent_voy_us: u64,
    pub m_reg_rebel_us: u64,
    pub m_crises_us: u64,
    pub m_sci_ai_us: u64,
    pub m_plan_ai_us: u64,
    pub m_apply_ai_us: u64,
    pub m_flush_narr_us: u64,
}

thread_local! {
    static BUNDLE_THREAD_POLICY_HOSTS: std::cell::RefCell<
        std::collections::BTreeMap<String, super::policy_host::V2LuaPolicyHost>,
    > = const { std::cell::RefCell::new(std::collections::BTreeMap::new()) };
}

fn with_world_thread_policy_host<R>(
    world: &mut WorldV2,
    f: impl FnOnce(&mut WorldV2, &mut super::policy_host::V2LuaPolicyHost) -> Result<R, CoreError>,
) -> Result<R, CoreError> {
    let data = world.data_arc();
    let luts = world
        .runtime_luts
        .clone()
        .unwrap_or_else(super::policy_host::official_base_luts);
    let key = data.bundle_hash.clone();
    // Take ownership out of the thread-local map BEFORE calling `f` so Rayon work-stealing
    // re-entering `with_world_thread_policy_host` on the same worker thread NEVER hits RefCell
    // borrow contention!
    let cached_host = BUNDLE_THREAD_POLICY_HOSTS.with(|cell| cell.borrow_mut().remove(&key));
    let host = match cached_host {
        Some(h) => h,
        None => super::policy_host::V2LuaPolicyHost::from_compiled_with_luts(data, luts)?,
    };
    struct ReturnHostGuard {
        key: String,
        host: Option<super::policy_host::V2LuaPolicyHost>,
    }
    impl Drop for ReturnHostGuard {
        fn drop(&mut self) {
            if let Some(h) = self.host.take() {
                let key = std::mem::take(&mut self.key);
                BUNDLE_THREAD_POLICY_HOSTS.with(|cell| {
                    let mut map = cell.borrow_mut();
                    if map.len() >= 4 && !map.contains_key(&key) {
                        if let Some(oldest) = map.keys().next().cloned() {
                            map.remove(&oldest);
                        }
                    }
                    map.insert(key, h);
                });
            }
        }
    }
    let mut guard = ReturnHostGuard {
        key,
        host: Some(host),
    };
    let host_ref = guard.host.as_mut().expect("policy host present");
    f(world, host_ref)
}

/// Execute `f` directly on the caller thread so all simulation parallel barriers share the
/// single unified zero-`swtch_pri` `daily_pool` (caller as Worker 0 + `N - 1` persistent
/// Condvar workers) without spawning a second competing Rayon thread pool.
#[inline]
pub fn run_in_sim_pool<R: Send>(f: impl FnOnce() -> R + Send) -> R {
    f()
}

pub fn step_day_v2(world: &mut WorldV2, ai_weights: &V2AiWeights) -> Result<Vec<String>, CoreError> {
    run_in_sim_pool(|| {
        with_world_thread_policy_host(world, |w, host| step_day_v2_inner(w, ai_weights, host, None))
    })
}

pub fn step_day_v2_profiled(
    world: &mut WorldV2,
    ai_weights: &V2AiWeights,
    timings: &mut StepDayPhaseTimings,
) -> Result<Vec<String>, CoreError> {
    run_in_sim_pool(|| {
        with_world_thread_policy_host(world, |w, host| {
            step_day_v2_inner(w, ai_weights, host, Some(timings))
        })
    })
}

/// Authoritative day-step entry with an explicit caller-owned `PolicyHost` (e.g. `RoomActor`'s
/// resident `V2LuaPolicyHost` or `NullPolicyHost` for three-way benchmarking).
pub fn step_day_v2_with_host(
    world: &mut WorldV2,
    ai_weights: &V2AiWeights,
    host: &mut dyn super::policy_host::PolicyHost,
    timings: Option<&mut StepDayPhaseTimings>,
) -> Result<Vec<String>, CoreError> {
    step_day_v2_inner(world, ai_weights, host, timings)
}

fn step_day_v2_inner(
    world: &mut WorldV2,
    ai_weights: &V2AiWeights,
    host: &mut dyn super::policy_host::PolicyHost,
    mut prof: Option<&mut StepDayPhaseTimings>,
) -> Result<Vec<String>, CoreError> {
    world.pending_monthly_narrative_briefs.clear();
    macro_rules! prof_mark {
        () => {
            if prof.is_some() {
                Some(std::time::Instant::now())
            } else {
                None
            }
        };
    }
    macro_rules! prof_add {
        ($t0:expr, $field:ident) => {
            if let (Some(p), Some(t0)) = (prof.as_deref_mut(), $t0) {
                p.$field += t0.elapsed().as_micros() as u64;
            }
        };
    }

    world.ledger.seal();
    settle_legacy_orders(world)?;
    if world.game_over_reason.is_some() {
        return Ok(Vec::new());
    }
    if let Some(p) = prof.as_deref_mut() {
        p.days_profiled += 1;
    }
    let mut notes = Vec::new();

    let (daily_res, day_lua_calls) = super::policy_host::run_in_daily_sim_phase(|| -> Result<(), CoreError> {
        // 1. Corp daily test-stand firing, prototype sea-trial calibration, 4-workshop manufacturing, drydock builds & physical logistics convoys!
        let t0 = prof_mark!();
        notes.extend(corp_science::step_science_bench_tests_day(world));
        // --- [prototype-pitch-ai] ---
        notes.extend(super::ship_pitch::step_ship_pitch_day(world)?);
        notes.extend(corp_industry::step_corp_industry_day(world)?);
        notes.extend(corp_logistics::step_corp_logistics_day(world)?);
        if !world.ledger.demos.is_empty() {
            super::catalog::refresh(world);
        }
        notes.extend(contracts::settle_npc_procurement_deliveries(world)?);
        prof_add!(t0, corp_us);

        // 3. Military daily tick (Rayon parallel multi-system auto-combat, training, supply, retreat)
        // --- [p3-blindbox-century] ---
        let t0 = prof_mark!();
        consolidate_idle_retreat_splinter_fleets(world);
        notes.extend(military::step_military_day(world));
        prof_add!(t0, military_us);
        let t0 = prof_mark!();
        notes.extend(super::boarding_combat::step_boarding_combat_day(world)?);
        prof_add!(t0, boarding_us);
        // --- [ground-boarding-multi-branch] ---
        let t0 = prof_mark!();
        notes.extend(super::vanguard::step_vanguard_day(world)?);
        notes.extend(super::ground_warfare::step_ground_warfare_day(world)?);
        prof_add!(t0, ground_us);
        // --- [phase2-space-city] ---
        let t0 = prof_mark!();
        notes.extend(super::space_city::step_space_city_day(world)?);
        prof_add!(t0, space_city_us);
        // --- [p3-damage-limphome] ---
        let t0 = prof_mark!();
        notes.extend(super::regional_combat::step_regional_combat_day(world)?);
        prof_add!(t0, regional_combat_us);
        // --- [peacetime-dual-use-ops] ---
        let t0 = prof_mark!();
        notes.extend(super::peacetime_ops::step_peacetime_ship_ops_day(world));
        super::policy::advance_support(world);
        prof_add!(t0, peacetime_policy_us);

        // 3b. Independent Survey Agencies daily exploration progress & survey ship order generation
        let t0 = prof_mark!();
        notes.extend(survey::tick_survey_agencies_day(world)?);
        // --- [phase2-voyager-nomads] ---
        notes.extend(super::voyagers::step_voyagers_and_nomads_day(world)?);
        // --- [p3-blindbox-century] ---
        notes.extend(super::blind_box::step_blind_box_day(world)?);
        // --- [p4b-regional-yards] ---
        notes.extend(super::regional_shipyards::step_regional_shipyards_day(world)?);
        // --- [p4c-rebellion-parliament] ---
        notes.extend(super::rebellion_regime::step_rebellion_regime_day(world)?);
        // --- [lord-social-science] O(1) quiet-day expiry buckets (0 daily Lua calls!) ---
        notes.extend(super::society::step_society_day(world));
        // --- [timed-operations-zero-instant] Daily countdowns & atomic commits (0 daily Lua calls!) ---
        notes.extend(super::timed_ops::step_timed_ops_day(world)?);
        prof_add!(t0, world_systems_us);
        // --- [p5a-swarm-multicorp] ---
        let t0 = prof_mark!();
        notes.extend(super::void_swarm::step_void_swarm_day(world)?);
        // --- [wild-deep-space-factions] ---
        notes.extend(super::wild_factions::step_wild_factions_day(world)?);
        prof_add!(t0, wild_swarm_us);

        // 4. Pure-Rust daily tactical AI reactor fused with ground invasion AI (`daily_pool::daily_par_map`)
        let t0 = prof_mark!();
        let daily_ai_cmds = ai::react_daily_with_ground(world);
        prof_add!(t0, ai_react_us);
        let t0 = prof_mark!();
        for (seat, cmd) in daily_ai_cmds {
            // Guarded AI commands (e.g. insufficient cash or duplicate bid) may legitimately reject;
            // strictly use `apply_internal_command` so internal AI NEVER touches external `last_applied_seq`!
            let is_war_decl = matches!(
                &cmd,
                SeatCommand::SetDiplomacy { action, .. } if action == "declare_war"
            );
            let rec = apply_internal_command(world, &seat, &cmd);
            if rec.ok && is_war_decl && !rec.message.is_empty() {
                notes.push(rec.message);
            } else if !rec.ok && std::env::var_os("SC_DEBUG_AI").is_some() {
                eprintln!("[ai-daily] rejected iseq={}: {}", rec.server_seq, rec.message);
            }
        }
        prof_add!(t0, ai_apply_us);

        // 5. Advance calendar day
        let t0 = prof_mark!();
        world.clock.day += 1;
        notes.extend(super::banking::settle(world)?);
        prof_add!(t0, banking_us);
        Ok(())
    });
    world.daily_lua_calls = world.daily_lua_calls.saturating_add(day_lua_calls);
    daily_res?;

    // 6. Monthly 1st Macro Boundary
    let t0_month = prof_mark!();
    if world.clock.day % DAYS_PER_MONTH_V2 == 0 {
        let month = world.clock.month_index();
        // Reset per-month fiscal accumulators so HUD & war-bond cap reflect genuine monthly flows,
        // NOT multi-month cumulative sums!
        for pol in world.polities.values_mut() {
            pol.last_monthly_tax_revenue = Milli::ZERO;
            pol.last_monthly_expense = Milli::ZERO;
            pol.last_monthly_tariff_revenue = pol.current_month_tariff_acc;
            pol.current_month_tariff_acc = Milli::ZERO;
        }
        for ship in world.assets.ships.values_mut() {
            if ship.hp_milli > 0 {
                ship.age_months = ship.age_months.saturating_add(1);
            }
        }
        let tm = prof_mark!();
        super::policy::apply_pending(world);
        notes.extend(corp_science::settle_science_and_patents_month(world)?);
        governance::refresh_capital_distances(world);
        notes.extend(contracts::settle_concessions_month(world)?);
        // --- [peacetime-dual-use-ops] Settle commercial bay leases, armed merchant charter upkeep offsets,
        // orbital mobile factory boosts, deep-space science R&D & royal inspection BEFORE monthly SLA billing! ---
        notes.extend(super::peacetime_ops::settle_peacetime_ship_ops_month(world)?);
        notes.extend(corp_logistics::settle_corp_logistics_and_finance_month(world)?);
        prof_add!(tm, m_pre_econ_us);

        let tm = prof_mark!();
        // --- [lord-social-science] Phase S0: freeze policy & reconcile 4-stratum civilian ledgers ---
        super::society::freeze_monthly_policy_and_demand(world);
        notes.extend(crate::v2::planetary::settle_planetary_economy_month(world)?);
        prof_add!(tm, m_planetary_us);

        let tm = prof_mark!();
        // Settle planet war fatigue & unrest AFTER real planetary wages/prices clear this month,
        // and BEFORE demographic birth cohorts read updated fatigue!
        notes.extend(super::policy::settle(world)?);
        notes.extend(settle_colonies_and_rd_month(world));
        notes.extend(governance::settle_governance_month(world)?);
        prof_add!(tm, m_gov_policy_us);

        let tm = prof_mark!();
        world.ledger.exchange.royalties.clear();
        world.ledger.exchange.dividends.clear();
        super::exchange::tax(world)?;
        super::patrimony::invest(world)?;
        notes.extend(crate::v2::corporate_market::settle_post_tax_dividends_capex_and_ma(world)?);
        super::banking::rebalance(world)?;
        prof_add!(tm, m_corp_mkt_us);

        let tm = prof_mark!();
        notes.extend(crate::v2::planetary::run_vassal_and_governor_planet_ai_with_host(world, host)?);
        prof_add!(tm, m_vassal_ai_us);

        let tm = prof_mark!();
        notes.extend(vic3_economy::settle_monthly_markets_and_charter(world)?);
        super::banking::recover_month(world)?;
        notes.extend(vic3_economy::lift_solvent_receivership_post_recovery(world));
        super::dynasty::update(world)?;
        super::nobility::record(world);
        prof_add!(tm, m_vic3_us);

        let tm = prof_mark!();
        // --- [prototype-pitch-ai] ---
        notes.extend(super::ship_pitch::step_admiralty_modernization_month(world)?);
        // --- [phase2-space-city] ---
        notes.extend(super::space_city::settle_space_city_month(world)?);
        prof_add!(tm, m_pitch_scity_us);

        let tm = prof_mark!();
        // --- [phase2-patent-ecosystem] ---
        notes.extend(crate::v2::patent_ecosystem::settle_patent_ecosystem_month(world)?);
        // --- [phase2-voyager-nomads] ---
        notes.extend(super::voyagers::settle_voyagers_and_nomads_month(world)?);
        prof_add!(tm, m_patent_voy_us);

        let tm = prof_mark!();
        // --- [p4b-regional-yards] ---
        notes.extend(super::regional_shipyards::settle_regional_shipyards_month(world)?);
        // --- [p4c-rebellion-parliament] ---
        notes.extend(super::rebellion_regime::settle_rebellion_and_parliament_month(world)?);
        prof_add!(tm, m_reg_rebel_us);

        let tm = prof_mark!();
        // --- [p5a-swarm-multicorp] Slot 9a: Lua SwarmDirector (authorizes Cycle 1 & 2+ strain/scale/breach) + Slot 9b: Rust settlement ---
        notes.extend(super::void_swarm::run_swarm_director_month(world, host)?);
        notes.extend(super::void_swarm::settle_void_swarm_month(world)?);
        // --- [ground-boarding-multi-branch] Slot 10: Ground warfare & Vanguard upkeep settlement ---
        notes.extend(super::ground_warfare::settle_ground_warfare_month(world)?);
        notes.extend(super::vanguard::settle_vanguard_month(world)?);
        // --- [wild-deep-space-factions] Slot 11a: Rust ecology/purge + Slot 11b: Lua WildDirector ---
        notes.extend(super::wild_factions::settle_wild_factions_month_core(world)?);
        notes.extend(super::wild_factions::run_wild_director_month(world, host)?);
        // --- [lord-social-science] Phase S3-S4: education, 4-layer ecology, pilots, compact, council & ascension ---
        notes.extend(super::society::settle_monthly_post_settlement(world, host)?);
        prof_add!(tm, m_crises_us);

        let tm = prof_mark!();
        // --- [p2-procedural-physics-ai] Monthly cognitive science probe & frontier steering via `corp_science_ai.lua` ---
        notes.extend(corp_science::run_corp_science_ai_month(world, host)?);
        prof_add!(tm, m_sci_ai_us);

        let tm = prof_mark!();
        // Multi-empire & AI partner monthly strategic planning (Rayon parallel + Layer-2 Lua sovereign/corp policy!)
        let mut monthly_cmds = ai::plan_month_ai_with_host(world, ai_weights, host);
        // --- [p3-blindbox-century] ---
        monthly_cmds.extend(super::blind_box::plan_ai_blind_box_sample_redemptions(world));
        // --- [lord-social-science] Quarterly 7-civ evolutionary social AI ---
        monthly_cmds.extend(super::society::plan_quarterly_society_ai_cmds(world));
        prof_add!(tm, m_plan_ai_us);

        let tm = prof_mark!();
        for (seat, cmd) in monthly_cmds {
            let is_war_decl = matches!(
                &cmd,
                SeatCommand::SetDiplomacy { action, .. } if action == "declare_war"
            );
            let rec = apply_internal_command(world, &seat, &cmd);
            if rec.ok && is_war_decl && !rec.message.is_empty() {
                notes.push(rec.message);
            }
        }
        prof_add!(tm, m_apply_ai_us);

        let tm = prof_mark!();
        world.ledger.flush_month_report(month)?;
        world.total_months_settled += 1;

        // Post-settlement Monthly Narrative Event Slot (`scripts/v2/narrative/events.lua`):
        // strictly evaluated ONCE per month inside the authoritative engine (0 daily Lua calls!),
        // preserving exact post-`clear_market_book` causality and persisting `last_monthly_event_id`.
        settle_monthly_narrative_events(world, host, month)?;
        super::projection::record_month(world);
        host.gc_collect();
        prof_add!(tm, m_flush_narr_us);
    }
    prof_add!(t0_month, month_boundary_us);

    for n in &notes {
        push_log(world, format!("{} · {}", world.clock.format_date(), n));
    }
    Ok(notes)
}

/// Evaluate `scripts/v2/narrative/events.lua` strictly at monthly boundary after `flush_month_report`,
/// applying deterministic non-monetary market shocks and emitting dual-seat briefs inside `WorldV2`.
fn settle_monthly_narrative_events(
    world: &mut WorldV2,
    host: &mut dyn super::policy_host::PolicyHost,
    month: u32,
) -> Result<(), CoreError> {
    let mut rng = DetRng::from_parts(&world.rng_secret, "v2_month_events", u64::from(month));
    let month_roll = rng.range_i64(0, 9_999) as u32;
    let operational_planets = world
        .galaxy
        .planets
        .values()
        .filter(|p| {
            p.owner_polity.as_deref() == Some(world.player_polity_id.as_str())
                && p.stage == ColonizationStage::Operational
        })
        .count() as u32;
    let governor_count = world
        .governance
        .governors
        .values()
        .filter(|g| g.polity_id == world.player_polity_id)
        .count() as u32;
    let noble_house_count = world
        .governance
        .houses
        .values()
        .filter(|h| h.polity_id == world.player_polity_id)
        .count() as u32;
    let corp_shipyard_bays = world
        .corps
        .get(&world.player_corp_id)
        .map(|c| c.shipyard_bays)
        .unwrap_or(0);

    let input = super::policy_host::MonthlyNarrativeInput {
        month,
        month_roll,
        system_count: world.galaxy.systems.len() as u32,
        operational_planets,
        governor_count,
        noble_house_count,
        corp_shipyard_bays,
        last_monthly_event_id: world.last_monthly_event_id.clone(),
    };

    let triggered_ids = host.evaluate_monthly_narrative(&input)?;
    if triggered_ids.is_empty() {
        return Ok(());
    }

    let date = world.clock.format_date();
    let pid = world.player_polity_id.clone();
    let defs: Vec<sc_v2_data::types::NarrativeEventDef> = {
        let data = world.data();
        triggered_ids
            .iter()
            .filter_map(|id| data.narrative_events.get(id).cloned())
            .collect()
    };

    for evt in defs {
        if world.last_monthly_event_id.as_deref() == Some(evt.id.as_str()) {
            continue;
        }
        world.last_monthly_event_id = Some(evt.id.clone());
        if evt.supply_bonus_bp != 0 && !evt.market_resource.is_empty() {
            let bundle = world.data_arc();
            let mut apply_book_shock =
                |book: &mut crate::v2::types::MarketBook| -> Result<(), CoreError> {
                    let base = book
                        .base_prices
                        .get(&evt.market_resource)
                        .copied()
                        .unwrap_or(Milli::from_int(2));
                    let cur = book.prices.get(&evt.market_resource).copied().unwrap_or(base);
                    let shock_ctx = serde_json::json!({
                        "supply_bonus_bp": evt.supply_bonus_bp,
                        "base_price_milli": base.raw(),
                        "cur_price_milli": cur.raw(),
                    });
                    let out = match host.eval_json_policy(
                        "narrative/engine_rules.lua",
                        "compute_narrative_market_shock",
                        &shock_ctx,
                    )? {
                        Some(v) => v,
                        None => super::policy_host::eval_data_lua_policy(
                            &bundle,
                            "narrative/engine_rules.lua",
                            "compute_narrative_market_shock",
                            &shock_ctx,
                        )?,
                    };
                    let next_milli = out
                        .get("next_price_milli")
                        .and_then(|v| v.as_i64())
                        .unwrap_or_else(|| cur.raw());
                    let qty_milli = out
                        .get("qty_shock_milli")
                        .and_then(|v| v.as_i64())
                        .unwrap_or(0);
                    let is_sup = out
                        .get("is_supply_shock")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(evt.supply_bonus_bp > 0);
                    book.prices
                        .insert(evt.market_resource.clone(), Milli(next_milli));
                    if is_sup {
                        *book
                            .monthly_supply
                            .entry(evt.market_resource.clone())
                            .or_insert(Milli::ZERO) += Milli(qty_milli);
                    } else {
                        *book
                            .monthly_demand
                            .entry(evt.market_resource.clone())
                            .or_insert(Milli::ZERO) += Milli(qty_milli);
                    }
                    Ok(())
                };
            if let Some(dom) = world.markets.domestic.get_mut(&pid) {
                apply_book_shock(dom)?;
            }
            apply_book_shock(&mut world.markets.international)?;
        }
        world.pending_monthly_narrative_briefs.push(
            crate::v2::types::MonthlyNarrativeBrief {
                id: evt.id.clone(),
                title: evt.title.clone(),
                effect_tag: evt.effect_tag.clone(),
                lord_msg: format!("【月度事件】{}：{}", evt.title, evt.lord_brief),
                corp_msg: format!("【月度事件】{}：{}", evt.title, evt.corp_brief),
            },
        );
        push_log(
            world,
            format!("{date} · 【月度事件】{}（{}）", evt.title, evt.effect_tag),
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::v2::projection::{diff_seat_views, project_both_seats};
    use std::time::Instant;

    #[test]
    fn two_player_end_to_end_ck_vic3_rfq_concession_and_combat_loop() {
        let spec = GalaxySpec {
            map_seed: "e2e_v2_seed".into(),
            system_count: 48,
            empire_count: 4,
            use_static_test_map: false,
        };
        let mut world = new_world_v2(
            "room_e2e".into(),
            &spec,
            "星穹皇室".into(),
            "轨道重工".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap();

        let lord = Seat::Lord {
            polity_id: world.player_polity_id.clone(),
        };
        let corp = Seat::Corp {
            corp_id: world.player_corp_id.clone(),
        };

        // Cross-role command must be hard-rejected!
        let bad = apply_command(
            &mut world,
            &CommandEnvelope {
                room_id: "room_e2e".into(),
                server_seq: 1,
                seat: corp.clone(),
                nonce: 1,
                target_day: None,
                cmd: SeatCommand::SetPollTaxTier {
                    tier: crate::v2::types::PollTaxTier::High,
                },
            },
        );
        assert!(!bad.ok);

        // Lord adjusts Vic3 import tariff on minerals to Protect (+30%), affecting Corp import quote!
        let (before_imp, _, _) =
            vic3_economy::effective_import_quote(&world, &world.player_polity_id, "minerals");
        let r_tar = apply_command(
            &mut world,
            &CommandEnvelope {
                room_id: "room_e2e".into(),
                server_seq: 2,
                seat: lord.clone(),
                nonce: 1,
                target_day: None,
                cmd: SeatCommand::SetResourceTariff {
                    resource_id: "minerals".into(),
                    import_policy: crate::v2::types::TariffPolicy::Protect,
                    export_policy: crate::v2::types::TariffPolicy::Protect,
                },
            },
        );
        assert!(r_tar.ok, "{}", r_tar.message);
        let (after_imp, _, _) =
            vic3_economy::effective_import_quote(&world, &world.player_polity_id, "minerals");
        assert!(after_imp.raw() > before_imp.raw());

        // V2.3 Zero-Hoarding: Corp manual MarketTrade(buy) MUST be hard-rejected!
        let r_dom = apply_command(
            &mut world,
            &CommandEnvelope {
                room_id: "room_e2e".into(),
                server_seq: 3,
                seat: corp.clone(),
                nonce: 2,
                target_day: None,
                cmd: SeatCommand::MarketTrade {
                    market: "domestic".into(),
                    side: "buy".into(),
                    resource_id: "minerals".into(),
                    quantity: Milli::from_int(10),
                },
            },
        );
        assert!(
            !r_dom.ok && r_dom.message.contains("禁囤货"),
            "V2.3 must reject manual buy hoarding: {}",
            r_dom.message
        );

        // Lord starts with 1 capital system -> surveys an adjacent habitable system, claims it,
        // colonizes it, waits 12 months for completion, and enfeoffs a Noble House!
        let cap_sys_id = world.polities[&world.player_polity_id].capital_system_id.clone();
        let (target_sys_id, target_pl_id) = world.galaxy.systems[&cap_sys_id]
            .neighbors
            .iter()
            .find_map(|nbr| {
                let s = world.galaxy.systems.get(nbr)?;
                if s.owner_polity.is_some() {
                    return None;
                }
                let pl = s.planet_ids.iter().find(|pid| {
                    world.galaxy.planets.get(*pid).is_some_and(|p| p.habitable)
                })?;
                Some((nbr.clone(), pl.clone()))
            })
            .expect("capital must have an adjacent habitable frontier system");

        let r_surv = apply_command(
            &mut world,
            &CommandEnvelope {
                room_id: "room_e2e".into(),
                server_seq: 4,
                seat: lord.clone(),
                nonce: 20,
                target_day: None,
                cmd: SeatCommand::SurveySystem {
                    system_id: target_sys_id.clone(),
                    budget_tier: Some("royal_rush".into()),
                    extra_funding: None,
                },
            },
        );
        assert!(r_surv.ok, "{}", r_surv.message);
        let survey_weights = V2AiWeights::default();
        for _ in 0..20 {
            if world.galaxy.systems[&target_sys_id]
                .surveyed_by
                .contains(&world.player_polity_id)
            {
                break;
            }
            step_day_v2(&mut world, &survey_weights).unwrap();
        }
        assert!(
            world.galaxy.systems[&target_sys_id]
                .surveyed_by
                .contains(&world.player_polity_id),
            "royal_rush survey expedition should finish within 20 days"
        );
        let r_claim = apply_command(
            &mut world,
            &CommandEnvelope {
                room_id: "room_e2e".into(),
                server_seq: 5,
                seat: lord.clone(),
                nonce: 21,
                target_day: None,
                cmd: SeatCommand::ClaimSystem {
                    system_id: target_sys_id.clone(),
                },
            },
        );
        assert!(r_claim.ok, "{}", r_claim.message);
        assert!(
            world.galaxy.systems[&target_sys_id].owner_polity.is_none(),
            "ClaimSystem must execute as a timed frontier build, not instant 0-day claim"
        );
        for _ in 0..90 {
            if world.galaxy.systems[&target_sys_id].owner_polity.as_deref()
                == Some(world.player_polity_id.as_str())
            {
                break;
            }
            step_day_v2(&mut world, &survey_weights).unwrap();
        }
        assert_eq!(
            world.galaxy.systems[&target_sys_id].owner_polity.as_deref(),
            Some(world.player_polity_id.as_str()),
            "Timed frontier claim must complete within 90 days"
        );
        let r_col = apply_command(
            &mut world,
            &CommandEnvelope {
                room_id: "room_e2e".into(),
                server_seq: 6,
                seat: lord.clone(),
                nonce: 22,
                target_day: None,
                cmd: SeatCommand::ColonizePlanet {
                    planet_id: target_pl_id.clone(),
                },
            },
        );
        assert!(r_col.ok, "{}", r_col.message);

        // Stock this contract fixture's local exchange before ordering a cruiser.
        stock_yard_test_market(&mut world);
        world.rules_cfg.ship_build_time_scale_bp = 500;
        // Lord publishes RFQ -> Corp designs automated blueprint -> quotes -> Lord awards -> Corp builds -> delivers!
        let rfq_deadline = world.clock.day + 180;
        let r_rfq = apply_command(
            &mut world,
            &CommandEnvelope {
                room_id: "room_e2e".into(),
                server_seq: 8,
                seat: lord.clone(),
                nonce: 3,
                target_day: None,
                cmd: SeatCommand::PublishRfq {
                    title: "边疆自动化巡洋舰采购".into(),
                    spec: crate::v2::types::RfqSpec {
                        hull_class: HullClass::Cruiser,
                        quantity: 1,
                        min_armor_milli: 20_000,
                        min_firepower_milli: 20_000,
                        min_delta_v_milli: 4_000,
                        max_crew_nominal: 18_000,
                        deadline_day: rfq_deadline,
                        price_cap_per_ship: Milli::from_int(1_500),
                    },
                },
            },
        );
        assert!(r_rfq.ok, "{}", r_rfq.message);
        let rfq_id = world
            .contracts
            .tenders
            .values()
            .find(|t| {
                t.buyer_polity == world.player_polity_id
                    && matches!(t.status, crate::v2::types::RfqStatus::Open)
            })
            .unwrap()
            .id
            .clone();

        let r_bp = apply_command(
            &mut world,
            &CommandEnvelope {
                room_id: "room_e2e".into(),
                server_seq: 6,
                seat: corp.clone(),
                nonce: 3,
                target_day: None,
                cmd: SeatCommand::SaveBlueprint {
                    name: "智控巡洋Mk2".into(),
                    hull_class: HullClass::Cruiser,
                    thruster_tier: 2,
                    armor_tier: 2,
                    weapon_tier: 2,
                    automation_tier: 2,
                    process_id: "proc_mil_spec".into(),
                    slots: None,
                },
            },
        );
        assert!(r_bp.ok, "{}", r_bp.message);
        let bp_id = world
            .corps
            .get(&world.player_corp_id)
            .unwrap()
            .blueprints
            .keys()
            .find(|k| k.starts_with("bp_"))
            .unwrap()
            .clone();

        let r_quote = apply_command(
            &mut world,
            &CommandEnvelope {
                room_id: "room_e2e".into(),
                server_seq: 7,
                seat: corp.clone(),
                nonce: 4,
                target_day: None,
                cmd: SeatCommand::SubmitRfqQuote {
                    contract_id: rfq_id.clone(),
                    blueprint_id: bp_id.clone(),
                    unit_price: Milli::from_int(1_100),
                },
            },
        );
        assert!(r_quote.ok, "{}", r_quote.message);

        let r_award = apply_command(
            &mut world,
            &CommandEnvelope {
                room_id: "room_e2e".into(),
                server_seq: 8,
                seat: lord.clone(),
                nonce: 4,
                target_day: None,
                cmd: SeatCommand::AwardRfq {
                    contract_id: rfq_id.clone(),
                    to_corp: true,
                },
            },
        );
        assert!(r_award.ok, "{}", r_award.message);

        let r_build = apply_command(
            &mut world,
            &CommandEnvelope {
                room_id: "room_e2e".into(),
                server_seq: 9,
                seat: corp.clone(),
                nonce: 5,
                target_day: None,
                cmd: SeatCommand::StartShipBuild {
                    blueprint_id: bp_id,
                    contract_id: Some(rfq_id),
                    lot_id: None,
                    house_deal_id: None,
                    deployment_mode: None,
                    hull_custom_name: None,
                    procurement_channel: None,
                    max_quote_total: None,
                    expected_quote_hash: None,
                },
            },
        );
        assert!(r_build.ok, "{}", r_build.message);

        // Verify concurrent Rayon dual-seat projection & zero-leak secrecy
        let (v_lord, v_corp) = project_both_seats(&world, &lord, &corp);
        assert_eq!(diff_seat_views(&v_lord, &v_lord).len(), 0);
        assert!(!serde_json::to_string(&v_lord).unwrap().contains(&world.rng_secret));
        assert!(!serde_json::to_string(&v_corp).unwrap().contains(&world.rng_secret));

        // Step 120 days -> Medium Cruiser builds cleanly (80-95d realistic duration!), delivers into Lord's fleet!
        // Note: `sc-core` has zero dependency on `mlua`, guaranteeing 0 daily Lua calls by construction.
        let weights = V2AiWeights::default();
        let months_before_build_step = world.total_months_settled;
        for _ in 0..120 {
            step_day_v2(&mut world, &weights).unwrap();
        }
        assert_eq!(world.total_months_settled, months_before_build_step + 4);
        assert!(world.corps[&world.player_corp_id].total_deliveries >= 1);

        // Step remaining 8 months (240 days) -> frontier colony finishes -> Lord enfeoffs a Noble House!
        for _ in 0..(8 * DAYS_PER_MONTH_V2) {
            step_day_v2(&mut world, &weights).unwrap();
        }
        let r_enf = apply_command(
            &mut world,
            &CommandEnvelope {
                room_id: "room_e2e".into(),
                server_seq: 20,
                seat: lord.clone(),
                nonce: 25,
                target_day: None,
                cmd: SeatCommand::EnfeoffNoble {
                    planet_id: target_pl_id,
                    house_name: "天狼星大公府".into(),
                    due_bp: 4000,
                    seed_grant: Milli::from_int(300),
                },
            },
        );
        assert!(r_enf.ok, "{}", r_enf.message);
        world.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn headless_120_month_multicore_stability_and_sfc_conservation() {
        let spec = GalaxySpec {
            map_seed: "bench_120m_multicore".into(),
            system_count: 72,
            empire_count: 6,
            use_static_test_map: false,
        };
        let mut world = new_world_v2(
            "bench_room".into(),
            &spec,
            "中央帝国".into(),
            "国家船厂".into(),
            true,
            true,
            V2RulesConfig::default(),
        )
        .unwrap();
        let weights = V2AiWeights::default();
        let t0 = Instant::now();
        for _ in 0..(120 * DAYS_PER_MONTH_V2) {
            step_day_v2(&mut world, &weights).unwrap();
        }
        let elapsed = t0.elapsed();
        assert_eq!(world.total_months_settled, 120);
        world.ledger.verify_invariants().unwrap();
        // Verify price index stayed bounded within [0.65x, 1.85x]
        for &idx in &world.markets.price_history_index_bp {
            assert!(
                (6_500..=18_500).contains(&idx),
                "price index drifted out of bounds: {idx}"
            );
        }
        eprintln!(
            "[V2 120-month single-room benchmark] 72 systems / 6 empires / {} threads -> {:?} (tx={}, months={})",
            rayon::current_num_threads(),
            elapsed,
            world.ledger.tx_count,
            world.total_months_settled
        );
    }

    #[test]
    fn multi_room_parallel_120_month_throughput() {
        use rayon::prelude::*;

        // Simulates 8 independent multiplayer rooms advancing 60 months concurrently across CPU cores
        // (matching `sc-server`'s dedicated OS-thread-per-room architecture).
        let weights = V2AiWeights::default();
        let seeds: Vec<String> = (0..8).map(|i| format!("multi_room_seed_{i}")).collect();
        let mut worlds: Vec<WorldV2> = seeds
            .par_iter()
            .enumerate()
            .map(|(i, seed)| {
                let spec = GalaxySpec {
                    map_seed: seed.clone(),
                    system_count: 48,
                    empire_count: 4,
                    use_static_test_map: false,
                };
                new_world_v2(
                    format!("room_par_{i}"),
                    &spec,
                    "中央帝国".into(),
                    "国家船厂".into(),
                    true,
                    true,
                    V2RulesConfig::default(),
                )
                .unwrap()
            })
            .collect();

        let t0 = Instant::now();
        worlds.par_iter_mut().for_each(|w| {
            for _ in 0..(60 * DAYS_PER_MONTH_V2) {
                step_day_v2(w, &weights).unwrap();
            }
            w.ledger.verify_invariants().unwrap();
        });
        let elapsed = t0.elapsed();
        let total_tx: u64 = worlds.iter().map(|w| w.ledger.tx_count).sum();
        assert_eq!(worlds.len(), 8);
        eprintln!(
            "[V2 8-room concurrent server benchmark] 8 rooms x 48 systems x 60 months / {} threads -> {:?} (total_tx={})",
            rayon::current_num_threads(),
            elapsed,
            total_tx
        );
    }

    #[test]
    fn physics_laws_bench_test_iteration_certification_patent_and_zero_leak() {
        use crate::v2::types::{
            ComponentCategory, ComponentDevStage, MaterialFamily, PatentPolicy, PhysicsDomain,
        };

        let spec = GalaxySpec {
            map_seed: "corp_science_v22_seed".into(),
            system_count: 36,
            empire_count: 3,
            use_static_test_map: false,
        };
        let mut world = new_world_v2(
            "room_sci".into(),
            &spec,
            "星穹皇室".into(),
            "深空物理院重工".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap();

        let lord = Seat::Lord {
            polity_id: world.player_polity_id.clone(),
        };
        let corp = Seat::Corp {
            corp_id: world.player_corp_id.clone(),
        };
        let mut seq = 1u64;
        let mut exec = |w: &mut WorldV2, seat: Seat, cmd: SeatCommand| -> CommandReceipt {
            let s = seq;
            seq += 1;
            apply_command(
                w,
                &CommandEnvelope {
                    room_id: "room_sci".into(),
                    server_seq: s,
                    seat,
                    nonce: s,
                    target_day: None,
                    cmd,
                },
            )
        };

        // 1. Configure Basic Science + Materials Science budgets concentrating on Magnetoplasma & Nanocomposite
        let r_bud = exec(
            &mut world,
            corp.clone(),
            SeatCommand::ConfigureScienceBudgets {
                basic_monthly_budget: Milli::from_int(140),
                materials_monthly_budget: Milli::from_int(120),
                physics_weights_bp: [7_000, 1_000, 1_000, 1_000],
                materials_weights_bp: [2_000, 5_000, 2_000, 1_000],
            },
        );
        assert!(r_bud.ok, "{}", r_bud.message);

        let fit0 = world.corps[&world.player_corp_id].science.physics_laws
            [&PhysicsDomain::Magnetoplasma]
            .fit_precision_bp;
        let weights = V2AiWeights::default();
        // Step 2 months: theoretical funding fits law & unlocks `proc_precision_light` once Nanocomposite >= 5000 bp
        for _ in 0..(2 * DAYS_PER_MONTH_V2) {
            step_day_v2(&mut world, &weights).unwrap();
        }
        let fit_after_theory = world.corps[&world.player_corp_id].science.physics_laws
            [&PhysicsDomain::Magnetoplasma]
            .fit_precision_bp;
        assert!(
            fit_after_theory > fit0,
            "Basic science funding must advance law fit: {fit0} -> {fit_after_theory}"
        );

        // 2. Design a custom Thruster prototype (`fusion_torch`), initially off-sweet-spot so we exercise bench test -> iteration
        let r_des = exec(
            &mut world,
            corp.clone(),
            SeatCommand::DesignComponentPrototype {
                name: "猎户座磁等离子体火炬".into(),
                category: ComponentCategory::Thruster,
                subtype: "fusion_torch".into(),
                material_family: MaterialFamily::Superconductor,
                process_id: "proc_standard".into(),
                intensity_bp: 5_800,
                tuning_bp: 5_200,
            },
        );
        assert!(r_des.ok, "{}", r_des.message);

        let comp_id = world.corps[&world.player_corp_id]
            .science
            .components
            .values()
            .find(|c| !c.is_baseline_gen0)
            .unwrap()
            .id
            .clone();

        // Uncertified prototype CANNOT be patented yet
        let r_pat_early = exec(
            &mut world,
            corp.clone(),
            SeatCommand::RegisterPatent {
                target_kind: "component".into(),
                target_id: comp_id.clone(),
                policy: PatentPolicy::OpenLicense,
            },
        );
        assert!(!r_pat_early.ok);

        // 3. Fire physical bench test (8 days) -> empirical residual increases law fit & material characterization!
        let r_bench1 = exec(
            &mut world,
            corp.clone(),
            SeatCommand::RunComponentBenchTest {
                design_id: comp_id.clone(),
            },
        );
        assert!(r_bench1.ok, "{}", r_bench1.message);
        for _ in 0..10 {
            step_day_v2(&mut world, &weights).unwrap();
        }

        let c_after_b1 = world.corps[&world.player_corp_id]
            .science
            .components
            .get(&comp_id)
            .unwrap()
            .clone();
        assert_eq!(c_after_b1.tests_run, 1);
        assert!(c_after_b1.last_report.is_some());
        let law_after_b1 = world.corps[&world.player_corp_id]
            .science
            .physics_laws[&PhysicsDomain::Magnetoplasma]
            .clone();
        assert!(law_after_b1.empirical_test_count >= 1);
        assert!(!law_after_b1.samples.is_empty());

        // If NeedsIteration (or even to optimize closer to estimated sweet spot), iterate and certify!
        if c_after_b1.stage != ComponentDevStage::Certified {
            let est_sweet =
                corp_science::estimated_law_sweet_spot_bp(&law_after_b1).clamp(3_500, 9_200) as u16;
            let r_iter = exec(
                &mut world,
                corp.clone(),
                SeatCommand::IterateComponentPrototype {
                    design_id: comp_id.clone(),
                    intensity_bp: 5_800,
                    tuning_bp: est_sweet,
                    material_family: None,
                    process_id: None,
                },
            );
            assert!(r_iter.ok, "{}", r_iter.message);
            let r_bench2 = exec(
                &mut world,
                corp.clone(),
                SeatCommand::RunComponentBenchTest {
                    design_id: comp_id.clone(),
                },
            );
            assert!(r_bench2.ok, "{}", r_bench2.message);
            for _ in 0..10 {
                step_day_v2(&mut world, &weights).unwrap();
            }
        }

        let c_cert = world.corps[&world.player_corp_id]
            .science
            .components
            .get(&comp_id)
            .unwrap()
            .clone();
        assert_eq!(
            c_cert.stage,
            ComponentDevStage::Certified,
            "Prototype should certify after guided iteration: {:?}",
            c_cert.last_report
        );

        // 4. File OpenLicense Patent -> advance across month boundary -> verify real NpcEco -> Corp royalties!
        let r_pat = exec(
            &mut world,
            corp.clone(),
            SeatCommand::RegisterPatent {
                target_kind: "component".into(),
                target_id: comp_id.clone(),
                policy: PatentPolicy::OpenLicense,
            },
        );
        assert!(r_pat.ok, "{}", r_pat.message);
        let pat_id = world.corps[&world.player_corp_id]
            .science
            .patents
            .keys()
            .next()
            .unwrap()
            .clone();

        for _ in 0..DAYS_PER_MONTH_V2 {
            step_day_v2(&mut world, &weights).unwrap();
        }
        let earned_open = world.corps[&world.player_corp_id].science.patents[&pat_id]
            .total_royalties_earned;
        assert!(
            earned_open.raw() > 0,
            "OpenLicense patent must earn monthly closed-ledger royalties from NpcEco"
        );

        // Switch to ProprietaryMonopoly -> monthly royalty estimate drops to 0
        let r_mono = exec(
            &mut world,
            corp.clone(),
            SeatCommand::SetPatentPolicy {
                patent_id: pat_id.clone(),
                policy: PatentPolicy::ProprietaryMonopoly,
            },
        );
        assert!(r_mono.ok, "{}", r_mono.message);
        assert_eq!(
            world.corps[&world.player_corp_id].science.patents[&pat_id]
                .monthly_royalty_est
                .raw(),
            0
        );

        // 5. Strict Non-Interference Secrecy Check: hidden `true_*` constants & `rng_secret` NEVER leak to SeatView!
        let (v_lord, v_corp) = project_both_seats(&world, &lord, &corp);
        let j_lord = serde_json::to_string(&v_lord).unwrap();
        let j_corp = serde_json::to_string(&v_corp).unwrap();
        for forbidden in [
            world.rng_secret.as_str(),
            "true_sweet_spot_bp",
            "true_peak_efficiency_bp",
            "true_stress_limit_bp",
            "true_thermal_ceiling_bp",
        ] {
            assert!(!j_lord.contains(forbidden), "Lord view leaked {forbidden}");
            assert!(!j_corp.contains(forbidden), "Corp view leaked {forbidden}");
        }
        world.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn modular_slot_blueprint_constraints_workshops_sea_trial_and_series_maturity() {
        use crate::v2::types::{
            BlueprintSlotInstallV2, ComponentCategory, MaterialFamily, PatentPolicy, PhysicsDomain,
        };

        let spec = GalaxySpec {
            map_seed: "corp_modular_bp_v22".into(),
            system_count: 36,
            empire_count: 3,
            use_static_test_map: false,
        };
        let mut world = new_world_v2(
            "room_mod_bp".into(),
            &spec,
            "星穹皇室".into(),
            "天工模块化船厂".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap();

        let corp = Seat::Corp {
            corp_id: world.player_corp_id.clone(),
        };
        let mut seq = 1u64;
        let mut exec = |w: &mut WorldV2, cmd: SeatCommand| -> CommandReceipt {
            let s = seq;
            seq += 1;
            apply_command(
                w,
                &CommandEnvelope {
                    room_id: "room_mod_bp".into(),
                    server_seq: s,
                    seat: corp.clone(),
                    nonce: s,
                    target_day: None,
                    cmd,
                },
            )
        };

        // Verify ALL 7 hull classes produce valid physical specs out-of-the-box via `synthesize_slots_for_hull`!
        {
            let corp_ref = world.corps.get(&world.player_corp_id);
            for hc in [
                HullClass::Corvette,
                HullClass::Destroyer,
                HullClass::Cruiser,
                HullClass::Battleship,
                HullClass::Mining,
                HullClass::Freighter,
                HullClass::Colony,
            ] {
                for &(auto_t, heavy) in &[(0u8, false), (1u8, true)] {
                    let s = corp_industry::synthesize_slots_for_hull(corp_ref, hc, auto_t, heavy);
                    let sp = corp_industry::evaluate_modular_blueprint_specs(
                        corp_ref,
                        hc,
                        &s,
                        "proc_standard",
                    );
                    assert!(
                        sp.valid,
                        "Synthesized {:?} (auto={auto_t}, heavy={heavy}) failed validation: {:?}",
                        hc,
                        sp.validation_errors
                    );
                }
            }
        }

        // 1. Reject slot blueprint missing core radiator / weapon or wrong zone placement
        let r_bad_zone = exec(
            &mut world,
            SeatCommand::SaveBlueprint {
                name: "错误分区舰".into(),
                hull_class: HullClass::Corvette,
                thruster_tier: 1,
                armor_tier: 1,
                weapon_tier: 1,
                automation_tier: 0,
                process_id: "proc_standard".into(),
                slots: Some(vec![
                    // Thruster illegally placed in `internal` core_1 slot!
                    BlueprintSlotInstallV2 {
                        slot_id: "core_1".into(),
                        component_id: "comp_gen0_thruster".into(),
                    },
                ]),
            },
        );
        assert!(!r_bad_zone.ok);

        // 2. Reject uncertified prototype component in blueprint slot
        let r_proto = exec(
            &mut world,
            SeatCommand::DesignComponentPrototype {
                name: "未定型高能激光".into(),
                category: ComponentCategory::Weapon,
                subtype: "laser".into(),
                material_family: MaterialFamily::Superconductor,
                process_id: "proc_standard".into(),
                intensity_bp: 7_000,
                tuning_bp: 6_000,
            },
        );
        assert!(r_proto.ok);
        let uncert_id = world.corps[&world.player_corp_id]
            .science
            .components
            .values()
            .find(|c| !c.is_baseline_gen0)
            .unwrap()
            .id
            .clone();

        let r_uncert_bp = exec(
            &mut world,
            SeatCommand::SaveBlueprint {
                name: "违规装舰测试".into(),
                hull_class: HullClass::Corvette,
                thruster_tier: 1,
                armor_tier: 1,
                weapon_tier: 1,
                automation_tier: 0,
                process_id: "proc_standard".into(),
                slots: Some(vec![
                    BlueprintSlotInstallV2 {
                        slot_id: "stern_1".into(),
                        component_id: "comp_gen0_thruster".into(),
                    },
                    BlueprintSlotInstallV2 {
                        slot_id: "core_1".into(),
                        component_id: "comp_gen0_reactor".into(),
                    },
                    BlueprintSlotInstallV2 {
                        slot_id: "bridge_1".into(),
                        component_id: "comp_gen0_avionics".into(),
                    },
                    BlueprintSlotInstallV2 {
                        slot_id: "ext_1".into(),
                        component_id: "comp_gen0_radiator".into(),
                    },
                    BlueprintSlotInstallV2 {
                        slot_id: "hp_1".into(),
                        component_id: uncert_id,
                    },
                ]),
            },
        );
        assert!(!r_uncert_bp.ok, "Uncertified component must be rejected from SaveBlueprint");

        // 3. Save a valid modular slot-engineered Corvette blueprint (7 categories incl. mandatory `shell_1`)
        let valid_slots = vec![
            BlueprintSlotInstallV2 {
                slot_id: "shell_1".into(),
                component_id: "comp_gen0_shell_ceramic".into(),
            },
            BlueprintSlotInstallV2 {
                slot_id: "stern_1".into(),
                component_id: "comp_gen0_thruster".into(),
            },
            BlueprintSlotInstallV2 {
                slot_id: "core_1".into(),
                component_id: "comp_gen0_reactor".into(),
            },
            BlueprintSlotInstallV2 {
                slot_id: "bridge_1".into(),
                component_id: "comp_gen0_auto_cic".into(),
            },
            BlueprintSlotInstallV2 {
                slot_id: "util_1".into(),
                component_id: "comp_gen0_fuel".into(),
            },
            BlueprintSlotInstallV2 {
                slot_id: "ext_1".into(),
                component_id: "comp_gen0_radiator".into(),
            },
            BlueprintSlotInstallV2 {
                slot_id: "ext_2".into(),
                component_id: "comp_gen0_armor".into(),
            },
            BlueprintSlotInstallV2 {
                slot_id: "hp_1".into(),
                component_id: "comp_gen0_railgun".into(),
            },
        ];
        let r_valid_bp = exec(
            &mut world,
            SeatCommand::SaveBlueprint {
                name: "模块化轻护卫舰V2".into(),
                hull_class: HullClass::Corvette,
                thruster_tier: 1,
                armor_tier: 1,
                weapon_tier: 1,
                automation_tier: 1,
                process_id: "proc_standard".into(),
                slots: Some(valid_slots),
            },
        );
        assert!(r_valid_bp.ok, "{}", r_valid_bp.message);
        let bp_id = world.corps[&world.player_corp_id]
            .blueprints
            .values()
            .find(|b| b.name == "模块化轻护卫舰V2")
            .unwrap()
            .id
            .clone();

        // 4. Unlock tooling `imp_quick_jig` via JIT (zero warehouse hoarding!), upgrade `propulsion_shop`,
        //    and configure a DedicatedFlowLine on `propulsion_shop`!
        let r_tool = exec(
            &mut world,
            SeatCommand::UnlockToolingImprovement {
                tooling_id: "imp_quick_jig".into(),
            },
        );
        assert!(r_tool.ok, "{}", r_tool.message);

        let r_upg = exec(
            &mut world,
            SeatCommand::UpgradeWorkshop {
                workshop_id: "propulsion_shop".into(),
            },
        );
        assert!(r_upg.ok, "{}", r_upg.message);
        assert_eq!(world.corps[&world.player_corp_id].infra_build_queue.len(),2);
        super::super::work_orders::finish_test_builds(&mut world);
        assert!(world.corps[&world.player_corp_id].unlocked_tooling.contains("imp_quick_jig"));

        // Old QueueFactory must be rejected under V2.3 JIT!
        assert!(
            !exec(
                &mut world,
                SeatCommand::QueueFactory {
                    item_id: "alloys".into(),
                    quantity: 4,
                    process_id: None,
                }
            )
            .ok
        );

        let r_cfg = exec(
            &mut world,
            SeatCommand::ConfigureProductionLine {
                workshop_id: "propulsion_shop".into(),
                line_mode: crate::v2::types::ProductionLineMode::DedicatedFlowLine,
                specialized_process: "proc_standard".into(),
                assigned_component_ids: vec!["comp_gen0_thruster".into()],
            },
        );
        assert!(r_cfg.ok, "{}", r_cfg.message);

        let weights = V2AiWeights::default();
        // Finish 15d retool cooldown so DedicatedFlowLine is fully online!
        for _ in 0..16 {
            step_day_v2(&mut world, &weights).unwrap();
        }

        // 5. Build Hull #1 (Prototype Sea Trial) with L2 pre-stocked parts -> verify sea-trial law feedback & Hull #2 maturity reduction!
        world.rules_cfg.ship_build_time_scale_bp = 500;
        let law_fit_before_trial = world.corps[&world.player_corp_id].science.physics_laws
            [&PhysicsDomain::Magnetoplasma]
            .fit_precision_bp;
        let r_hull1 = exec(
            &mut world,
            SeatCommand::StartShipBuild {
                blueprint_id: bp_id.clone(),
                contract_id: None,
                lot_id: None,
                house_deal_id: None,
                deployment_mode: Some("export".into()),
                hull_custom_name: None,
                procurement_channel: None,
                max_quote_total: None,
                expected_quote_hash: None,
            },
        );
        assert!(r_hull1.ok, "{}", r_hull1.message);
        let job1 = world.corps[&world.player_corp_id].shipyard_jobs[0].clone();
        assert!(job1.is_prototype_trial, "First hull of custom blueprint must run Prototype Sea Trial");

        for _ in 0..35 {
            step_day_v2(&mut world, &weights).unwrap();
        }
        let bp_after_1 = world.corps[&world.player_corp_id].blueprints[&bp_id].clone();
        assert!(bp_after_1.prototype_tested);
        assert_eq!(bp_after_1.built_count, 1);
        assert!(bp_after_1.maturity_bp > 0);
        let law_fit_after_trial = world.corps[&world.player_corp_id].science.physics_laws
            [&PhysicsDomain::Magnetoplasma]
            .fit_precision_bp;
        assert!(
            law_fit_after_trial > law_fit_before_trial,
            "Prototype sea trial must feed empirical coupling data back into Physics Laws"
        );

        // Now ship_platform patent can be filed on the flight-tested blueprint!
        let r_ship_pat = exec(
            &mut world,
            SeatCommand::RegisterPatent {
                target_kind: "ship_platform".into(),
                target_id: bp_id.clone(),
                policy: PatentPolicy::OpenLicense,
            },
        );
        assert!(r_ship_pat.ok, "{}", r_ship_pat.message);

        // Build Hull #2 (Small-hull series learning curve vs Prototype)
        let (_, mult_proto, _) =
            corp_industry::blueprint_maturity_profile(HullClass::Corvette, false, 0);
        let (_, mult_series, rel_bonus) = corp_industry::blueprint_maturity_profile(
            HullClass::Corvette,
            bp_after_1.prototype_tested,
            bp_after_1.built_count,
        );
        assert_eq!(
            mult_proto, 6_200,
            "Untested prototype assembles fast (62% labor) before Duane reliability maturation"
        );
        assert!(
            mult_series < 10_000,
            "Series production learning reduces labor below 100% baseline"
        );
        assert!(rel_bonus > 0);
        world.ledger.verify_invariants().unwrap();
    }

    // Multi-hull tests buy from a stocked local exchange, not a corporate warehouse.
    fn stock_yard_test_market(world: &mut WorldV2) {
        let id = world.player_polity_id.clone();
        let cap = world.polities[&id].capital_system_id.clone();
        for &(res, _) in vic3_economy::CORE_RESOURCES {
            world.assets.add_stock(
                OwnerId::Market(id.clone()),
                LocationId::System(cap.clone()),
                ItemKey::resource(res),
                None,
                Milli::from_int(1_000),
            ).unwrap();
        }
    }

    #[test]
    fn corporate_fleets_convoy_blockade_mining_house_deal_overhaul_and_bonds() {
        use crate::v2::types::{
            BranchFacilityKind, CorpDoctrine, HouseDealOffer, ItemKey, LocationId, OwnerId,
            SmugglingLevel,
        };

        let spec = GalaxySpec {
            map_seed: "corp_logistics_v22_seed".into(),
            system_count: 48,
            empire_count: 4,
            use_static_test_map: false,
        };
        let mut world = new_world_v2(
            "room_log".into(),
            &spec,
            "星穹皇室".into(),
            "泛星系远洋重工".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap();
        stock_yard_test_market(&mut world);

        let lord = Seat::Lord {
            polity_id: world.player_polity_id.clone(),
        };
        let corp = Seat::Corp {
            corp_id: world.player_corp_id.clone(),
        };
        let mut seq = 1u64;
        let mut exec = |w: &mut WorldV2, seat: Seat, cmd: SeatCommand| -> CommandReceipt {
            let s = seq;
            seq += 1;
            apply_command(
                w,
                &CommandEnvelope {
                    room_id: "room_log".into(),
                    server_seq: s,
                    seat,
                    nonce: s,
                    target_day: None,
                    cmd,
                },
            )
        };

        // 1. Set corporate doctrine, issue corporate bond, build regional refinery branch, and buy BOM stocks
        assert!(
            exec(
                &mut world,
                corp.clone(),
                SeatCommand::SetCorpDoctrine {
                    doctrine: CorpDoctrine::FreeTrader,
                }
            )
            .ok
        );
        let r_bond = exec(
            &mut world,
            corp.clone(),
            SeatCommand::IssueCorpBond {
                amount: Milli::from_int(2_000),
            },
        );
        assert!(r_bond.ok, "{}", r_bond.message);

        let cap_planet = world.polities[&world.player_polity_id].capital_planet_id.clone();
        let r_branch = exec(
            &mut world,
            corp.clone(),
            SeatCommand::BuildBranchFacility {
                planet_id: cap_planet,
                kind: BranchFacilityKind::RegionalRefinery,
            },
        );
        assert!(r_branch.ok, "{}", r_branch.message);
        assert!(world.corps[&world.player_corp_id].branches.is_empty());
        super::super::work_orders::finish_test_builds(&mut world);
        assert_eq!(world.corps[&world.player_corp_id].branches.len(),1);

        for (res, qty) in [
            ("alloys", 90),
            ("composites", 60),
            ("armor_plate", 50),
            ("superconductors", 35),
            ("energy", 60),
        ] {
            let _ = exec(
                &mut world,
                corp.clone(),
                SeatCommand::MarketTrade {
                    market: "domestic".into(),
                    side: "buy".into(),
                    resource_id: res.into(),
                    quantity: Milli::from_int(qty),
                },
            );
        }

        // 2. Save & build a corporate `Freighter` + corporate `Mining` vessel into `OwnerId::Corp`!
        world.rules_cfg.ship_build_time_scale_bp = 500;
        assert!(
            exec(
                &mut world,
                corp.clone(),
                SeatCommand::SaveBlueprint {
                    name: "远洋集装箱母舰".into(),
                    hull_class: HullClass::Freighter,
                    thruster_tier: 1,
                    armor_tier: 1,
                    weapon_tier: 1,
                    automation_tier: 0,
                    process_id: "proc_standard".into(),
                    slots: None,
                }
            )
            .ok
        );
        assert!(
            exec(
                &mut world,
                corp.clone(),
                SeatCommand::SaveBlueprint {
                    name: "深空采掘工程船".into(),
                    hull_class: HullClass::Mining,
                    thruster_tier: 1,
                    armor_tier: 1,
                    weapon_tier: 1,
                    automation_tier: 0,
                    process_id: "proc_standard".into(),
                    slots: None,
                }
            )
            .ok
        );

        let freighter_bp = world.corps[&world.player_corp_id]
            .blueprints
            .values()
            .find(|b| b.hull_class == HullClass::Freighter)
            .unwrap()
            .id
            .clone();
        let mining_bp = world.corps[&world.player_corp_id]
            .blueprints
            .values()
            .find(|b| b.hull_class == HullClass::Mining)
            .unwrap()
            .id
            .clone();

        assert!(
            exec(
                &mut world,
                corp.clone(),
                SeatCommand::StartShipBuild {
                    blueprint_id: freighter_bp,
                    contract_id: None,
                    lot_id: None,
                    house_deal_id: None,
                    deployment_mode: Some("corp_fleet".into()),
                    hull_custom_name: None,
                    procurement_channel: None,
                    max_quote_total: None,
                    expected_quote_hash: None,
                }
            )
            .ok
        );
        assert!(
            exec(
                &mut world,
                corp.clone(),
                SeatCommand::StartShipBuild {
                    blueprint_id: mining_bp,
                    contract_id: None,
                    lot_id: None,
                    house_deal_id: None,
                    deployment_mode: Some("corp_fleet".into()),
                    hull_custom_name: None,
                    procurement_channel: None,
                    max_quote_total: None,
                    expected_quote_hash: None,
                }
            )
            .ok
        );

        // Also save & build a corporate `Colony` ship so Lord's 1-star frontier expansion uses it!
        assert!(
            exec(
                &mut world,
                corp.clone(),
                SeatCommand::ExpandShipyardBay
            )
            .ok
        );
        for (res, qty) in [
            ("alloys", 90),
            ("composites", 60),
            ("consumer_goods", 40),
            ("energy", 50),
        ] {
            let _ = exec(
                &mut world,
                corp.clone(),
                SeatCommand::MarketTrade {
                    market: "domestic".into(),
                    side: "buy".into(),
                    resource_id: res.into(),
                    quantity: Milli::from_int(qty),
                },
            );
        }
        assert!(
            exec(
                &mut world,
                corp.clone(),
                SeatCommand::SaveBlueprint {
                    name: "星域拓荒母舰".into(),
                    hull_class: HullClass::Colony,
                    thruster_tier: 1,
                    armor_tier: 1,
                    weapon_tier: 1,
                    automation_tier: 0,
                    process_id: "proc_standard".into(),
                    slots: None,
                }
            )
            .ok
        );
        let colony_bp = world.corps[&world.player_corp_id]
            .blueprints
            .values()
            .find(|b| b.hull_class == HullClass::Colony)
            .unwrap()
            .id
            .clone();
        world.rules_cfg.ship_build_time_scale_bp = 500;
        assert!(
            exec(
                &mut world,
                corp.clone(),
                SeatCommand::StartShipBuild {
                    blueprint_id: colony_bp,
                    contract_id: None,
                    lot_id: None,
                    house_deal_id: None,
                    deployment_mode: Some("corp_fleet".into()),
                    hull_custom_name: None,
                    procurement_channel: None,
                    max_quote_total: None,
                    expected_quote_hash: None,
                }
            )
            .ok
        );

        let weights = V2AiWeights::default();
        // Realistic Medium-scale Colony build (~52-60d) + Small Freighter/Mining (~12-15d)
        for _ in 0..72 {
            step_day_v2(&mut world, &weights).unwrap();
        }

        let corp_owner = OwnerId::Corp(world.player_corp_id.clone());
        let freighter_ship_id = world
            .assets
            .ships
            .values()
            .find(|s| s.owner == corp_owner && s.specs.hull_class == HullClass::Freighter)
            .expect("Corporate Freighter should be commissioned into OwnerId::Corp")
            .id
            .clone();
        let mining_ship_id = world
            .assets
            .ships
            .values()
            .find(|s| s.owner == corp_owner && s.specs.hull_class == HullClass::Mining)
            .expect("Corporate Mining vessel should be commissioned into OwnerId::Corp")
            .id
            .clone();
        assert!(
            world
                .assets
                .ships
                .values()
                .any(|s| s.owner == corp_owner && s.specs.hull_class == HullClass::Colony),
            "Corporate Colony vessel should be ready in OwnerId::Corp before Lord colonizes"
        );

        // 3. Under 1-star start, Lord surveys, claims & colonizes adjacent habitable system (automatically buying Corp's Colony ship!)
        let hq_sys = world.corps[&world.player_corp_id].hq_system_id.clone();
        let (remote_sys, remote_pl) = world.galaxy.systems[&hq_sys]
            .neighbors
            .iter()
            .find_map(|nbr| {
                let s = world.galaxy.systems.get(nbr)?;
                if s.owner_polity.is_some() {
                    return None;
                }
                let pl = s.planet_ids.iter().find(|pid| {
                    world.galaxy.planets.get(*pid).is_some_and(|p| p.habitable)
                })?;
                Some((nbr.clone(), pl.clone()))
            })
            .expect("HQ system must have an adjacent habitable frontier system");
        assert!(
            exec(
                &mut world,
                lord.clone(),
                SeatCommand::SurveySystem {
                    system_id: remote_sys.clone(),
                    budget_tier: Some("royal_rush".into()),
                    extra_funding: None,
                }
            )
            .ok
        );
        for _ in 0..20 {
            if world.galaxy.systems[&remote_sys]
                .surveyed_by
                .contains(&world.player_polity_id)
            {
                break;
            }
            step_day_v2(&mut world, &weights).unwrap();
        }
        assert!(
            world.galaxy.systems[&remote_sys]
                .surveyed_by
                .contains(&world.player_polity_id),
            "survey expedition should complete within 20 days"
        );
        assert!(
            exec(
                &mut world,
                lord.clone(),
                SeatCommand::ClaimSystem {
                    system_id: remote_sys.clone(),
                }
            )
            .ok
        );
        for _ in 0..90 {
            if world.galaxy.systems[&remote_sys].owner_polity.as_deref()
                == Some(world.player_polity_id.as_str())
            {
                break;
            }
            step_day_v2(&mut world, &weights).unwrap();
        }
        assert_eq!(
            world.galaxy.systems[&remote_sys].owner_polity.as_deref(),
            Some(world.player_polity_id.as_str()),
            "Timed frontier claim must complete before colonization"
        );
        let r_col = exec(
            &mut world,
            lord.clone(),
            SeatCommand::ColonizePlanet {
                planet_id: remote_pl.clone(),
            },
        );
        assert!(r_col.ok, "{}", r_col.message);
        match world.galaxy.planets[&remote_pl].stage {
            crate::v2::types::ColonizationStage::Colony { months_left } => {
                assert!(
                    months_left <= 6,
                    "Corporate Colony ship must cut colonization build time from 12m to <=6m (got {months_left})"
                );
            }
            other => panic!("Expected Colony stage, got {other:?}"),
        }

        // Seed 25 minerals at remote outpost warehouse
        world
            .assets
            .add_stock(
                corp_owner.clone(),
                LocationId::System(remote_sys.clone()),
                ItemKey::resource("minerals"),
                None,
                Milli::from_int(25),
            )
            .unwrap();

        // Disable auto-haul briefly so we test explicit `DispatchWarehouseHaul`
        assert!(
            exec(
                &mut world,
                corp.clone(),
                SeatCommand::SetAutoHaulConcessions { enabled: false }
            )
            .ok
        );

        // If `remote_sys` is blockaded, convoy dispatch MUST fail!
        world.galaxy.systems.get_mut(&remote_sys).unwrap().blockaded_days = 4;
        let r_blocked = exec(
            &mut world,
            corp.clone(),
            SeatCommand::DispatchWarehouseHaul {
                from_system_id: remote_sys.clone(),
                to_system_id: hq_sys.clone(),
                item_id: "minerals".into(),
                quantity: Milli::from_int(20),
            },
        );
        assert!(!r_blocked.ok, "Blockaded system must block warehouse convoy dispatch");
        world.galaxy.systems.get_mut(&remote_sys).unwrap().blockaded_days = 0;

        let cash_before_haul = world
            .ledger
            .balance(&crate::v2::types::AccountId::Corp(world.player_corp_id.clone()));
        let r_haul = exec(
            &mut world,
            corp.clone(),
            SeatCommand::DispatchWarehouseHaul {
                from_system_id: remote_sys.clone(),
                to_system_id: hq_sys.clone(),
                item_id: "minerals".into(),
                quantity: Milli::from_int(20),
            },
        );
        assert!(r_haul.ok, "{}", r_haul.message);
        let cash_after_haul = world
            .ledger
            .balance(&crate::v2::types::AccountId::Corp(world.player_corp_id.clone()));
        assert_eq!(
            cash_before_haul, cash_after_haul,
            "Corporate Freighter convoy must charge 0 third-party freight fee"
        );
        assert_eq!(
            world.corps[&world.player_corp_id].convoys[0].ship_id.as_deref(),
            Some(freighter_ship_id.as_str())
        );
        let in_transit_qty = world.assets.stock(
            &corp_owner,
            &LocationId::InTransit {
                from: remote_sys.clone(),
                to: hq_sys.clone(),
            },
            &ItemKey::resource("minerals"),
            None,
        );
        assert_eq!(in_transit_qty, Milli::from_int(20));

        // Step until convoy arrives at HQ warehouse
        for _ in 0..16 {
            step_day_v2(&mut world, &weights).unwrap();
        }
        assert!(world.corps[&world.player_corp_id].convoys.is_empty());

        // 4. Auction & win a mining concession, deploy the corporate `Mining` vessel, and verify bonus yield!
        let dep_id = world
            .galaxy
            .deposits
            .values()
            .find(|d| {
                d.concession_id.is_none()
                    && d.remaining_reserve.raw() > 0
                    && !world.contracts.auctions.values().any(|a| a.deposit_id == d.id)
                    && world.galaxy.planets.get(&d.planet_id).is_some_and(|p| {
                        p.owner_polity.as_deref() == Some(world.player_polity_id.as_str())
                            && p.stage == crate::v2::types::ColonizationStage::Operational
                    })
            })
            .unwrap()
            .id
            .clone();
        let r_list = exec(
            &mut world,
            lord.clone(),
            SeatCommand::ListConcessionAuction {
                deposit_id: dep_id.clone(),
                term_months: 24,
                min_upfront: Milli::from_int(80),
                royalty_bp: 2_000,
            },
        );
        assert!(r_list.ok, "{}", r_list.message);
        let auc_id = world
            .contracts
            .auctions
            .values()
            .find(|a| a.deposit_id == dep_id)
            .unwrap()
            .id
            .clone();
        assert!(
            exec(
                &mut world,
                corp.clone(),
                SeatCommand::BidConcession {
                    auction_id: auc_id,
                    upfront_bid: Milli::from_int(100),
                    committed_output: Milli::from_int(6),
                }
            )
            .ok
        );
        for _ in 0..DAYS_PER_MONTH_V2 {
            step_day_v2(&mut world, &weights).unwrap();
        }
        let conc_id = world
            .contracts
            .concessions
            .values()
            .find(|c| c.holder_id == world.player_corp_id)
            .unwrap()
            .id
            .clone();
        let r_assign = exec(
            &mut world,
            corp.clone(),
            SeatCommand::AssignMiningVessel {
                ship_id: mining_ship_id,
                concession_id: Some(conc_id.clone()),
            },
        );
        assert!(r_assign.ok, "{}", r_assign.message);
        assert!(
            corp_logistics::concession_mining_ship_bonus_bp(
                &world,
                &world.player_corp_id,
                &conc_id
            ) >= 1_000
        );

        // 5. Advance until `remote_pl` completes fast 6-month colonization -> True Noble House Shipyard Escrow Deal + Lobbying!
        for _ in 0..(6 * DAYS_PER_MONTH_V2) {
            step_day_v2(&mut world, &weights).unwrap();
        }
        assert_eq!(
            world.galaxy.planets[&remote_pl].stage,
            crate::v2::types::ColonizationStage::Operational
        );
        let non_cap = remote_pl;
        assert!(
            exec(
                &mut world,
                lord.clone(),
                SeatCommand::EnfeoffNoble {
                    planet_id: non_cap.clone(),
                    house_name: "猎户公爵府".into(),
                    due_bp: 3_500,
                    seed_grant: Milli::from_int(900),
                }
            )
            .ok
        );
        // Issue a working-capital bond tranche after 6 months of heavy capex & bay overhead
        assert!(
            exec(
                &mut world,
                corp.clone(),
                SeatCommand::IssueCorpBond {
                    amount: Milli::from_int(1_000),
                }
            )
            .ok
        );
        let house_id = world
            .governance
            .houses
            .values()
            .find(|h| h.polity_id == world.player_polity_id)
            .unwrap()
            .id
            .clone();
        let r_lobby = exec(
            &mut world,
            corp.clone(),
            SeatCommand::LobbyNobleHouse {
                house_id: house_id.clone(),
                gift: Milli::from_int(120),
            },
        );
        assert!(r_lobby.ok, "{}", r_lobby.message);

        // Insert a HouseDealOffer for 1 Corvette and accept via `RespondHouseDeal` -> locks Escrow & queues real drydock job!
        world.governance.active_house_deals.push(HouseDealOffer {
            id: "hdeal_test_1".into(),
            house_id: house_id.clone(),
            house_name: "猎户公爵府".into(),
            planet_id: non_cap,
            is_arms_contraband: false,
            ship_role: "领地护航艇".into(),
            hull_class: HullClass::Corvette,
            reward_trade: Milli::from_int(550),
            expires_day: world.clock.day + 120,
        });
        let house_ships_before = world
            .assets
            .ships
            .values()
            .filter(|s| s.owner == OwnerId::NobleHouse(house_id.clone()))
            .count();
        let corvette_bp = world.corps[&world.player_corp_id]
            .blueprints
            .values()
            .find(|b| b.hull_class == HullClass::Corvette)
            .unwrap()
            .id
            .clone();
        let r_hdeal = exec(
            &mut world,
            corp.clone(),
            SeatCommand::RespondHouseDeal {
                deal_id: "hdeal_test_1".into(),
                accept: true,
                blueprint_id: Some(corvette_bp),
            },
        );
        assert!(r_hdeal.ok, "{}", r_hdeal.message);
        let house_ships_immediate = world
            .assets
            .ships
            .values()
            .filter(|s| s.owner == OwnerId::NobleHouse(house_id.clone()))
            .count();
        assert_eq!(
            house_ships_before, house_ships_immediate,
            "House deal must NOT magically spawn instant ships before drydock completion!"
        );
        for _ in 0..32 {
            step_day_v2(&mut world, &weights).unwrap();
        }
        let house_ships_after = world
            .assets
            .ships
            .values()
            .filter(|s| s.owner == OwnerId::NobleHouse(house_id.clone()))
            .count();
        assert_eq!(
            house_ships_after,
            house_ships_before + 1,
            "Completed drydock job must deliver real warship to Noble House fleet and settle Escrow"
        );

        // 6. Damage a Lord warship and service Naval Battle-Damage Overhaul + Repay Bond + Smuggling posture!
        let lord_ship_id = world
            .assets
            .ships
            .values()
            .find(|s| s.owner == OwnerId::Polity(world.player_polity_id.clone()))
            .unwrap()
            .id
            .clone();
        {
            let sh = world.assets.ships.get_mut(&lord_ship_id).unwrap();
            sh.hp_milli = sh.specs.max_hp_milli / 2;
        }
        let r_ovh = exec(
            &mut world,
            corp.clone(),
            SeatCommand::ServiceNavalOverhaul {
                ship_id: lord_ship_id.clone(),
            },
        );
        assert!(r_ovh.ok, "{}", r_ovh.message);
        assert!(
            world.assets.ships[&lord_ship_id].hp_milli
                < world.assets.ships[&lord_ship_id].specs.max_hp_milli,
            "Naval overhaul must run as a timed drydock job, not instant 0-day heal"
        );
        for _ in 0..95 {
            let _ = crate::v2::timed_ops::step_timed_ops_day(&mut world).unwrap();
            if world.governance.timed_ops.naval_overhauls.is_empty() {
                break;
            }
        }
        assert_eq!(
            world.assets.ships[&lord_ship_id].hp_milli,
            world.assets.ships[&lord_ship_id].specs.max_hp_milli
        );

        assert!(
            exec(
                &mut world,
                corp.clone(),
                SeatCommand::SetSmugglingPosture {
                    level: SmugglingLevel::Discreet,
                }
            )
            .ok
        );
        let r_rep = exec(
            &mut world,
            corp.clone(),
            SeatCommand::RepayCorpBond {
                amount: Milli::from_int(40),
            },
        );
        assert!(r_rep.ok, "{}", r_rep.message);

        world.ledger.verify_invariants().unwrap();
    }

    /// True zero-cheat, public-`SeatView`-only 24-month Company playthrough with AI Lord active:
    /// - Starts strictly from Day 0 (`5000` cash, default starting stocks, ZERO stock seeding, ZERO peeking at `true_*`!)
    /// - Reads ONLY `project_seat_view(&world, &corp)` to make every decision (science budgets, prototype design,
    ///   bench testing, reading public `estimated_sweet_spot_bp` + `tuning_hint` to iterate -> Certify -> Patent,
    ///   mounting the certified component into a slot-engineered blueprint, L1+L2 workshop manufacturing,
    ///   buying scarce inputs on the cheaper domestic/intl market, building Prototype Sea Trial + Series hulls,
    ///   bidding/delivering real AI Lord RFQs, and collecting patent royalties).
    #[test]
    fn zero_cheat_24_month_public_seatview_company_closure() {
        run_company_closure(24);
    }

    #[test]
    #[ignore = "long-running ten-year replay of the same public-seat strategy"]
    fn company_closure_120_months() {
        run_company_closure(120);
    }

    fn run_company_closure(months: u64) {
        use crate::v2::projection::project_seat_view;
        use crate::v2::types::{
            BlueprintSlotInstallV2, ComponentCategory, ComponentDevStage, MaterialFamily,
            PatentPolicy, PhysicsDomain,
        };

        let spec = GalaxySpec {
            map_seed: "true_closure_24m_seed".into(),
            system_count: 36,
            empire_count: 3,
            use_static_test_map: false,
        };
        let mut world = new_world_v2(
            "room_closure_24m".into(),
            &spec,
            "星穹皇室".into(),
            "实测闭环重工".into(),
            true,  // AI Lord plays actively!
            false, // Corp controlled purely by our public-SeatView human-equivalent driver!
            V2RulesConfig::default(),
        )
        .unwrap();

        let corp = Seat::Corp {
            corp_id: world.player_corp_id.clone(),
        };
        let mut seq = 1u64;
        let mut send = |w: &mut WorldV2, cmd: SeatCommand| -> CommandReceipt {
            let s = seq;
            seq += 1;
            apply_command(
                w,
                &CommandEnvelope {
                    room_id: "room_closure_24m".into(),
                    server_seq: s,
                    seat: corp.clone(),
                    nonce: s,
                    target_day: None,
                    cmd,
                },
            )
        };

        let mut custom_comp_id: Option<String> = None;
        let mut custom_bp_id: Option<String> = None;
        let mut component_patented = false;
        let mut platform_patented = false;
        let mut min_cash_raw: i64 = i64::MAX;
        let mut ever_distressed = false;
        let mut ever_wages_unpaid = false;
        let mut bench_tests_started = 0u32;
        let mut rfq_quotes_sent = 0u32;
        let mut l2_jobs_queued = 0u32;
        let mut ships_started = 0u32;
        let mut batches = 0u32;
        let mut science_throttled = false;
        let mut marketed = std::collections::BTreeSet::new();

        // Day 0: Configure science budgets (moderate sustainable pace) & design a custom Thruster prototype
        let r0 = send(
            &mut world,
            SeatCommand::ConfigureScienceBudgets {
                basic_monthly_budget: Milli::from_int(140),
                materials_monthly_budget: Milli::from_int(120),
                physics_weights_bp: [5_500, 1_500, 1_500, 1_500],
                materials_weights_bp: [2_500, 3_500, 2_500, 1_500],
            },
        );
        assert!(r0.ok, "Day 0 science config failed: {}", r0.message);

        let r1 = send(
            &mut world,
            SeatCommand::DesignComponentPrototype {
                name: "青鸾-I 磁等离子体引擎".into(),
                category: ComponentCategory::Thruster,
                subtype: "plasma_pinch".into(),
                material_family: MaterialFamily::Superalloy,
                process_id: "proc_standard".into(),
                intensity_bp: 5_200,
                tuning_bp: 5_400,
            },
        );
        assert!(r1.ok, "Day 0 prototype design failed: {}", r1.message);

        let weights = V2AiWeights::default();
        for day in 0..(months * DAYS_PER_MONTH_V2) {
            let v = project_seat_view(&world, &corp);
            let cash = v.corp.cash.unwrap_or(Milli::ZERO);
            if cash.raw() < min_cash_raw {
                min_cash_raw = cash.raw();
            }
            if v.corp.receivership_active {
                ever_distressed = true;
            }
            if v.corp.wages_payable.unwrap_or(Milli::ZERO).raw() > 0 {
                ever_wages_unpaid = true;
            }

            // Keep the two research lines active but reduce spending when cash is low.
            if component_patented && platform_patented && !science_throttled && cash.raw() < 1_600_000 {
                let r_th = send(
                    &mut world,
                    SeatCommand::ConfigureScienceBudgets {
                        basic_monthly_budget: Milli::from_int(30),
                        materials_monthly_budget: Milli::from_int(30),
                        physics_weights_bp: [5_500, 1_500, 1_500, 1_500],
                        materials_weights_bp: [2_500, 3_500, 2_500, 1_500],
                    },
                );
                if r_th.ok {
                    science_throttled = true;
                }
            }

            // Read ONLY public `v.corp.science` to drive Prototype -> Bench Test -> Iterate -> Certify -> Patent!
            if let Some(sci) = v.corp.science.as_ref() {
                if custom_comp_id.is_none() {
                    custom_comp_id = sci
                        .components
                        .iter()
                        .find(|c| !c.is_baseline_gen0)
                        .map(|c| c.id.clone());
                }

                if let Some(ref cid) = custom_comp_id {
                    if let Some(comp) = sci.components.iter().find(|c| &c.id == cid) {
                        let law_est = sci
                            .physics_laws
                            .iter()
                            .find(|l| l.domain == PhysicsDomain::Magnetoplasma)
                            .map(|l| l.estimated_sweet_spot_bp)
                            .unwrap_or(6_200);
                        let safe_inten = sci
                            .materials
                            .iter()
                            .find(|m| m.family == comp.material_family)
                            .map(|m| m.estimated_safe_intensity_bp)
                            .unwrap_or(5_600);

                        match comp.stage {
                            ComponentDevStage::Draft => {
                                if cash.raw() > 600_000 {
                                    let r = send(
                                        &mut world,
                                        SeatCommand::RunComponentBenchTest {
                                            design_id: cid.clone(),
                                        },
                                    );
                                    if r.ok {
                                        bench_tests_started += 1;
                                    }
                                }
                            }
                            ComponentDevStage::NeedsIteration => {
                                // Pure public-hint steering: read ONLY `last_report.tuning_hint` & `stress_margin_bp`!
                                let mut next_inten = comp.intensity_bp;
                                let mut next_tune = law_est.clamp(4_000, 8_800) as u16;
                                if let Some(rep) = comp.last_report.as_ref() {
                                    if rep.stress_margin_bp < 0 {
                                        next_inten = ((comp.intensity_bp as i64)
                                            + rep.stress_margin_bp
                                            - 250)
                                            .clamp(3_500, safe_inten)
                                            as u16;
                                    } else if comp.intensity_bp < (safe_inten - 300) as u16 {
                                        next_inten = (safe_inten - 300).clamp(4_500, 8_200) as u16;
                                    }
                                    if rep.tuning_hint.contains("上调") {
                                        next_tune = (comp.tuning_bp as i64 + 650).clamp(4_000, 9_000) as u16;
                                    } else if rep.tuning_hint.contains("下调") {
                                        next_tune = (comp.tuning_bp as i64 - 650).clamp(4_000, 9_000) as u16;
                                    }
                                }
                                let r_it = send(
                                    &mut world,
                                    SeatCommand::IterateComponentPrototype {
                                        design_id: cid.clone(),
                                        intensity_bp: next_inten,
                                        tuning_bp: next_tune,
                                        material_family: None,
                                        process_id: None,
                                    },
                                );
                                if r_it.ok {
                                    let r_bt = send(
                                        &mut world,
                                        SeatCommand::RunComponentBenchTest {
                                            design_id: cid.clone(),
                                        },
                                    );
                                    if r_bt.ok {
                                        bench_tests_started += 1;
                                    }
                                }
                            }
                            ComponentDevStage::Certified => {
                                if !component_patented && cash.raw() > 800_000 {
                                    let r_p = send(
                                        &mut world,
                                        SeatCommand::RegisterPatent {
                                            target_kind: "component".into(),
                                            target_id: cid.clone(),
                                            policy: PatentPolicy::OpenLicense,
                                        },
                                    );
                                    if r_p.ok {
                                        component_patented = true;
                                    }
                                }
                                // Save modular slot-engineered Corvette mounting our newly Certified Thruster!
                                if custom_bp_id.is_none() {
                                    let slots = vec![
                                        BlueprintSlotInstallV2 {
                                            slot_id: "shell_1".into(),
                                            component_id: "comp_gen0_shell_nanoweave".into(),
                                        },
                                        BlueprintSlotInstallV2 {
                                            slot_id: "stern_1".into(),
                                            component_id: cid.clone(),
                                        },
                                        BlueprintSlotInstallV2 {
                                            slot_id: "core_1".into(),
                                            component_id: "comp_gen0_reactor".into(),
                                        },
                                        BlueprintSlotInstallV2 {
                                            slot_id: "bridge_1".into(),
                                            component_id: "comp_gen0_auto_cic".into(),
                                        },
                                        BlueprintSlotInstallV2 {
                                            slot_id: "util_1".into(),
                                            component_id: "comp_gen0_fuel".into(),
                                        },
                                        BlueprintSlotInstallV2 {
                                            slot_id: "ext_1".into(),
                                            component_id: "comp_gen0_radiator".into(),
                                        },
                                        BlueprintSlotInstallV2 {
                                            slot_id: "ext_2".into(),
                                            component_id: "comp_gen0_armor".into(),
                                        },
                                        BlueprintSlotInstallV2 {
                                            slot_id: "hp_1".into(),
                                            component_id: "comp_gen0_railgun".into(),
                                        },
                                    ];
                                    let r_bp = send(
                                        &mut world,
                                        SeatCommand::SaveBlueprint {
                                            name: "青鸾改模块化护卫舰".into(),
                                            hull_class: HullClass::Corvette,
                                            thruster_tier: 1,
                                            armor_tier: 1,
                                            weapon_tier: 1,
                                            automation_tier: 1,
                                            process_id: "proc_standard".into(),
                                            slots: Some(slots),
                                        },
                                    );
                                    assert!(r_bp.ok, "Custom slot BP failed: {}", r_bp.message);
                                    let v2 = project_seat_view(&world, &corp);
                                    custom_bp_id = v2
                                        .corp
                                        .blueprints
                                        .iter()
                                        .find(|b| b.name == "青鸾改模块化护卫舰")
                                        .map(|b| b.id.clone());
                                }
                            }
                            ComponentDevStage::BenchTesting { .. } => {}
                        }
                    }
                }
            }

            // Offer each registered invention once on the public patent exchange.
            if let Some(science) = &v.corp.science {
                for patent in &science.patents {
                    if marketed.insert(patent.id.clone()) {
                        let receipt = send(&mut world, SeatCommand::PublishPatentListing {
                            frontier_or_patent_id: patent.id.clone(),
                            license_mode: "per_hull".into(),
                            upfront_fee: Milli::from_int(140),
                            per_hull_royalty: Milli::from_int(35),
                        });
                        assert!(receipt.ok, "Patent listing failed: {}", receipt.message);
                    }
                }
            }

            // Quote open AI Lord RFQs matching the public blueprint catalog.
            for rfq in &v.contracts.tenders {
                if rfq.status == crate::v2::types::RfqStatus::Open && rfq.corp_quote_unit_price.is_none() {
                    if let Some(bp) = v.corp.blueprints.iter().find(|b| {
                        b.hull_class == rfq.hull_class
                            && b.armor_milli >= rfq.min_armor_milli
                            && b.firepower_milli >= rfq.min_firepower_milli
                            && b.delta_v_milli >= rfq.min_delta_v_milli
                            && b.crew_nominal <= rfq.max_crew_nominal
                    }) {
                        let est = bp.estimated_cost.unwrap_or(Milli::from_int(700));
                        let quote = est.mul_bp(12_800).min(rfq.price_cap_per_ship);
                        if quote.raw() >= est.raw() {
                            let r_q = send(
                                &mut world,
                                SeatCommand::SubmitRfqQuote {
                                    contract_id: rfq.id.clone(),
                                    blueprint_id: bp.id.clone(),
                                    unit_price: quote,
                                },
                            );
                            if r_q.ok {
                                rfq_quotes_sent += 1;

                            }
                        }
                    }
                }
            }

            // Configure `propulsion_shop` DedicatedFlowLine once our custom thruster certifies!
            if l2_jobs_queued == 0 {
                if let Some(ref cid) = custom_comp_id {
                    if v.corp.science.as_ref().is_some_and(|s| {
                        s.components
                            .iter()
                            .any(|c| &c.id == cid && c.stage == ComponentDevStage::Certified)
                    }) && cash.raw() > 800_000
                    {
                        let r_line = send(
                            &mut world,
                            SeatCommand::ConfigureProductionLine {
                                workshop_id: "propulsion_shop".into(),
                                line_mode: crate::v2::types::ProductionLineMode::DedicatedFlowLine,
                                specialized_process: "proc_standard".into(),
                                assigned_component_ids: vec![cid.clone()],
                            },
                        );
                        if r_line.ok {
                            l2_jobs_queued += 1;
                        }
                    }
                }
            }

            // Keep Small Slipway & Medium Drydock productive via pure JIT ordering (ZERO warehouse hoarding!)
            let small_berths = v
                .corp
                .assembly_yards
                .iter()
                .find(|y| y.scale == crate::v2::types::YardScale::Small)
                .map(|y| y.berths)
                .unwrap_or(2);
            let small_busy = v
                .corp
                .shipyard_jobs
                .iter()
                .filter(|j| j.yard_scale == crate::v2::types::YardScale::Small)
                .count() as u32;
            if small_busy < small_berths && cash.raw() > 950_000 {
                let mut launched = false;
                for pc in &v.contracts.procurements {
                    if pc.seller_is_player_corp && pc.status == crate::v2::types::ProcurementStatus::Active {
                        if let Some(lot) = pc.lots.iter().find(|l| l.status == crate::v2::types::DeliveryLotStatus::Queued) {
                            if let Some(bp_id) = pc.blueprint_id.clone() {
                                let r_b = send(
                                    &mut world,
                                    SeatCommand::StartShipBuild {
                                        blueprint_id: bp_id,
                                        contract_id: Some(pc.id.clone()),
                                        lot_id: Some(lot.lot_id.clone()),
                                        house_deal_id: None,
                                        deployment_mode: Some("contract".into()),
                                        hull_custom_name: None,
                                        procurement_channel: None,
                                        max_quote_total: None,
                                        expected_quote_hash: None,
                                    },
                                );
                                if r_b.ok {
                                    if project_seat_view(&world, &corp).corp.shipyard_jobs.len() > v.corp.shipyard_jobs.len() {
                                        ships_started += 1;
                                    } else {
                                        batches += 1;
                                    }
                                    launched = true;
                                    break;
                                }
                            }
                        }
                    }
                }
                // An export is a listing until a funded buyer takes title. Keep
                // fulfilling contracts, but stop adding speculative inventory when
                // the public seat already shows a completed hull awaiting a buyer.
                if !launched && v.corp.unsold_hulls == Some(0) && cash.raw() > 2_000_000 {
                    let bp_pick = custom_bp_id
                        .clone()
                        .unwrap_or_else(|| "bp_corvette_mk1".to_string());
                    let r_b = send(
                        &mut world,
                        SeatCommand::StartShipBuild {
                            blueprint_id: bp_pick,
                            contract_id: None,
                            lot_id: None,
                            house_deal_id: None,
                            deployment_mode: Some("export".into()),
                            hull_custom_name: None,
                            procurement_channel: None,
                            max_quote_total: None,
                            expected_quote_hash: None,
                        },
                    );
                    if r_b.ok {
                        if project_seat_view(&world, &corp).corp.shipyard_jobs.len() > v.corp.shipyard_jobs.len() {
                            ships_started += 1;
                        } else {
                            batches += 1;
                        }
                    }
                }
            }

            // File ship_platform patent once our custom Corvette finishes its Prototype Sea Trial!
            if !platform_patented {
                if let Some(ref bpid) = custom_bp_id {
                    if v.corp
                        .blueprints
                        .iter()
                        .any(|b| &b.id == bpid && b.prototype_tested && b.built_count >= 1)
                        && cash.raw() > 800_000
                    {
                        let r_sp = send(
                            &mut world,
                            SeatCommand::RegisterPatent {
                                target_kind: "ship_platform".into(),
                                target_id: bpid.clone(),
                                policy: PatentPolicy::OpenLicense,
                            },
                        );
                        if r_sp.ok {
                            platform_patented = true;
                        }
                    }
                }
            }

            step_day_v2(&mut world, &weights).unwrap();
            world.ledger.verify_invariants().unwrap();
            if (day + 1) % DAYS_PER_MONTH_V2 == 0 {
                let id = &world.player_polity_id;
                let scale = |sector| world.galaxy.planets.values()
                    .filter(|p| p.owner_polity.as_ref() == Some(id))
                    .filter_map(|p| p.dev.firms.get(&sector))
                    .map(|f| f.installed_scale.raw()).sum::<i64>();
                let yard = &world.corps[&world.player_corp_id];
                eprintln!("supply,{},{},{},{},{},{},{},{},{}",
                    (day+1)/DAYS_PER_MONTH_V2, batches, yard.total_deliveries,
                    world.ledger.balance(&AccountId::Corp(yard.id.clone())).raw(),
                    world.ledger.balance(&AccountId::Polity(id.clone())).raw(),
                    scale(crate::v2::types::FirmSector::HeavyAlloy), scale(crate::v2::types::FirmSector::HiTech),
                    world.ledger.cumulative_external_flow.raw(), yard.receivership_active);
            }

            if (day + 1) % (6 * DAYS_PER_MONTH_V2) == 0 {
                let vf = project_seat_view(&world, &corp);
                let sci = vf.corp.science.as_ref().unwrap();
                let mag_fit = sci
                    .physics_laws
                    .iter()
                    .find(|l| l.domain == PhysicsDomain::Magnetoplasma)
                    .map(|l| l.fit_precision_bp)
                    .unwrap_or(0);
                let roy_total: i64 = sci
                    .patents
                    .iter()
                    .map(|p| p.total_royalties_earned.raw())
                    .sum();
                eprintln!(
                    "[{months}m Zero-Cheat Closure M{:02}] cash={} deliv={} patents={} royalties={} mag_fit={}% wages_due={} distress={}",
                    (day + 1) / DAYS_PER_MONTH_V2,
                    crate::v2::ledger::fmt_amount(vf.corp.cash.unwrap_or(Milli::ZERO), 1),
                    vf.corp.total_deliveries,
                    vf.corp.patent_count,
                    crate::v2::ledger::fmt_amount(Milli(roy_total), 1),
                    crate::v2::ledger::fmt_amount(Milli(i64::from(mag_fit) * 10), 1),
                    crate::v2::ledger::fmt_amount(vf.corp.wages_payable.unwrap_or(Milli::ZERO), 1),
                    vf.corp.receivership_active,
                );
            }
        }

        assert_eq!(world.total_months_settled as u64, months);
        let v_end = project_seat_view(&world, &corp);
        let sci_end = v_end.corp.science.as_ref().unwrap();
        let royalties_total: i64 = sci_end
            .patents
            .iter()
            .map(|p| p.total_royalties_earned.raw())
            .sum();
        let custom_bp_end = custom_bp_id
            .as_ref()
            .and_then(|id| v_end.corp.blueprints.iter().find(|b| &b.id == id));

        eprintln!(
            "[{months}m SUMMARY] end_cash={} min_cash={} deliveries={} ships_started={} l2_jobs={} bench_tests={} rfq_quotes={} comp_pat={} plat_pat={} royalties={} custom_bp_built={} maturity_bp={} ever_wages_unpaid={} ever_distressed={}",
            crate::v2::ledger::fmt_amount(v_end.corp.cash.unwrap_or(Milli::ZERO), 1),
            crate::v2::ledger::fmt_amount(Milli(min_cash_raw), 1),
            v_end.corp.total_deliveries,
            ships_started,
            l2_jobs_queued,
            bench_tests_started,
            rfq_quotes_sent,
            component_patented,
            platform_patented,
            crate::v2::ledger::fmt_amount(Milli(royalties_total), 1),
            custom_bp_end.map(|b| b.built_count).unwrap_or(0),
            custom_bp_end.map(|b| b.maturity_bp).unwrap_or(0),
            ever_wages_unpaid,
            ever_distressed,
        );

        world.ledger.verify_invariants().unwrap();
        assert!(component_patented, "Custom component should certify & patent purely from public hints");
        assert!(platform_patented, "Custom slot-engineered ship platform should complete sea trial & patent");
        assert!(l2_jobs_queued >= 1, "L2 subsystem workshop should produce custom component pre-stocks");
        assert_eq!(marketed.len(), 2, "Both original inventions must reach the exchange");
        assert!(v_end.patent_ecosystem.cumulative_patent_royalties_to_corp > Milli::ZERO);
        assert!(royalties_total > 0, "Open-license patents should pay real monthly royalties");
        let total_galaxy_deliveries: u32 = world.corps.values().map(|c| c.total_deliveries).sum();
        let total_galaxy_in_progress: u32 = world
            .corps
            .values()
            .map(|c| c.shipyard_jobs.len() as u32)
            .sum();
        let corp0_in_progress = v_end.corp.shipyard_jobs.len() as u32;
        assert!(
            v_end.corp.total_deliveries >= 6
                && (v_end.corp.total_deliveries + corp0_in_progress) >= 7
                && ships_started >= 9
                && total_galaxy_deliveries >= 11
                && (total_galaxy_deliveries + total_galaxy_in_progress) >= 14,
            "Shipyard should maintain steady slow-tempo series production + multi-year drydock keels in 3-MegaCorp galaxy (corp_0={}, corp_0_in_progress={}, galaxy_deliv={}, in_progress={})",
            v_end.corp.total_deliveries,
            corp0_in_progress,
            total_galaxy_deliveries,
            total_galaxy_in_progress
        );
        assert!(!ever_distressed, "Healthy zero-cheat player company must NOT fall into receivership!");
        assert!(!ever_wages_unpaid, "Healthy zero-cheat player company must NOT miss payroll!");
    }

    #[test]
    fn v23_jit_anti_hoarding_quote_hash_subsidy_embargo_and_cancel_atomicity() {
        use crate::v2::types::{JitProcurementChannel, SmugglingLevel};

        let spec = GalaxySpec {
            map_seed: "v23_jit_atomicity_seed".into(),
            system_count: 36,
            empire_count: 3,
            use_static_test_map: false,
        };
        let mut world = new_world_v2(
            "room_v23_jit".into(),
            &spec,
            "星穹皇室".into(),
            "零囤货即时重工".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap();
        stock_yard_test_market(&mut world);

        // A tariff can only stale an import quote if the partner is reachable and
        // the original offer actually beats the domestic landed price.
        let home = world.player_polity_id.clone();
        let partner = world.polities.keys().find(|id| **id != home).unwrap().clone();
        for (a, b) in [(&home, &partner), (&partner, &home)] {
            world.polities.get_mut(a).unwrap().diplomacy.insert(b.clone(), DiplomaticState::TradePact);
            let from = world.polities[a].capital_system_id.clone();
            let to = world.polities[b].capital_system_id.clone();
            let neighbors = &mut world.galaxy.systems.get_mut(&from).unwrap().neighbors;
            if !neighbors.contains(&to) {
                neighbors.push(to);
            }
        }
        world.rules_cfg.merchant_capacity = 1_000;
        let domestic = vic3_economy::domestic_price(&world, &home, "alloys");
        world.markets.domestic.get_mut(&partner).unwrap().prices
            .insert("alloys".into(), domestic.mul_bp_floor(9_000));

        let lord = Seat::Lord {
            polity_id: world.player_polity_id.clone(),
        };
        let corp = Seat::Corp {
            corp_id: world.player_corp_id.clone(),
        };
        let mut seq = 1u64;
        let mut exec = |w: &mut WorldV2, seat: Seat, cmd: SeatCommand| -> CommandReceipt {
            let s = seq;
            seq += 1;
            apply_command(
                w,
                &CommandEnvelope {
                    room_id: "room_v23_jit".into(),
                    server_seq: s,
                    seat,
                    nonce: s,
                    target_day: None,
                    cmd,
                },
            )
        };

        // 1. Company starts with 0 hoarded stock & hard-rejects MarketTrade(buy) and QueueFactory!
        let corp_owner = OwnerId::Corp(world.player_corp_id.clone());
        assert_eq!(world.assets.total_owner_stock(&corp_owner, "alloys"), Milli::ZERO);
        assert!(!exec(&mut world, corp.clone(), SeatCommand::MarketTrade {
            market: "domestic".into(),
            side: "buy".into(),
            resource_id: "alloys".into(),
            quantity: Milli::from_int(10),
        }).ok);
        assert!(!exec(&mut world, corp.clone(), SeatCommand::QueueFactory {
            item_id: "alloys".into(),
            quantity: 5,
            process_id: None,
        }).ok);

        // 2. Hard import embargo MUST block InternationalOnly JIT even under Aggressive smuggling (B4/A3)!
        assert!(exec(&mut world, corp.clone(), SeatCommand::SetSmugglingPosture {
            level: SmugglingLevel::Aggressive,
        }).ok);
        assert!(exec(&mut world, lord.clone(), SeatCommand::SetCommodityTariffFine {
            resource_id: "alloys".into(),
            import_bp: 1_000,
            export_bp: 1_000,
            import_embargo: true,
            export_embargo: false,
        }).ok);
        let q_embargo = corp_industry::quote_ship_build_jit(
            &world,
            &world.player_corp_id,
            "bp_corvette_mk1",
            None,
            Some("export"),
            JitProcurementChannel::InternationalOnly,
        );
        assert!(!q_embargo.valid, "Hard import embargo must block InternationalOnly even with Aggressive smuggling");
        assert!(q_embargo.material_lines.iter().any(|l| l.resource_id == "alloys" && l.embargo_blocked));

        // Reset embargo and test shared decreasing Polity subsidy budget (B3)!
        assert!(exec(&mut world, corp.clone(), SeatCommand::SetSmugglingPosture {
            level: SmugglingLevel::None,
        }).ok);
        for res in ["alloys", "armor_plate", "composites"] {
            assert!(exec(&mut world, lord.clone(), SeatCommand::SetCommodityTariffFine {
                resource_id: res.into(),
                import_bp: -2_000, // -20% import subsidy
                export_bp: 0,
                import_embargo: false,
                export_embargo: false,
            }).ok);
        }
        // Drain Polity treasury to just 15.00 so shared subsidy budget binds across multiple commodities!
        let pol_acc = AccountId::Polity(world.player_polity_id.clone());
        let drain_amt = world.ledger.balance(&pol_acc) - Milli::from_int(15);
        world.ledger.transfer(pol_acc.clone(), AccountId::Households(world.player_polity_id.clone()), drain_amt, "test_drain", None).unwrap();

        let q_sub = corp_industry::quote_ship_build_jit(
            &world,
            &world.player_corp_id,
            "bp_corvette_mk1",
            None,
            Some("export"),
            JitProcurementChannel::AutoCheapest,
        );
        assert!(q_sub.valid, "{:?}", q_sub.errors);
        assert!(
            (-q_sub.tariff_net_total.raw()) <= Milli::from_int(15).raw(),
            "Shared decreasing subsidy budget must never promise more than Polity treasury (promised {})",
            -q_sub.tariff_net_total.raw()
        );

        // 3. Binding quote_hash check (B1): changing tariff invalidates old quote_hash with ZERO side effects!
        let stale_hash = q_sub.quote_hash.clone();
        assert!(exec(&mut world, lord.clone(), SeatCommand::SetCommodityTariffFine {
            resource_id: "alloys".into(),
            import_bp: 3_500,
            export_bp: 0,
            import_embargo: false,
            export_embargo: false,
        }).ok);
        let cash_before = world.ledger.balance(&AccountId::Corp(world.player_corp_id.clone()));
        let r_stale = exec(&mut world, corp.clone(), SeatCommand::StartShipBuild {
            blueprint_id: "bp_corvette_mk1".into(),
            contract_id: None,
            lot_id: None,
            house_deal_id: None,
            deployment_mode: Some("export".into()),
            hull_custom_name: None,
            procurement_channel: Some(JitProcurementChannel::AutoCheapest),
            max_quote_total: None,
            expected_quote_hash: Some(stale_hash),
        });
        assert!(!r_stale.ok && r_stale.message.contains("QuoteStale"), "Expected QuoteStale, got: {}", r_stale.message);
        assert_eq!(world.ledger.balance(&AccountId::Corp(world.player_corp_id.clone())), cash_before);
        assert!(world.corps[&world.player_corp_id].shipyard_jobs.is_empty());

        // 4. Fresh quote_hash commits exact cash_due & CancelShipBuild returns 45% cash salvage with ZERO hoarded stock!
        let q_fresh = corp_industry::quote_ship_build_jit(
            &world,
            &world.player_corp_id,
            "bp_corvette_mk1",
            None,
            Some("export"),
            JitProcurementChannel::AutoCheapest,
        );
        let r_ok = exec(&mut world, corp.clone(), SeatCommand::StartShipBuild {
            blueprint_id: "bp_corvette_mk1".into(),
            contract_id: None,
            lot_id: None,
            house_deal_id: None,
            deployment_mode: Some("export".into()),
            hull_custom_name: Some("零囤测试一号".into()),
            procurement_channel: Some(JitProcurementChannel::AutoCheapest),
            max_quote_total: Some(q_fresh.grand_total_cash_due),
            expected_quote_hash: Some(q_fresh.quote_hash.clone()),
        });
        assert!(r_ok.ok, "{}", r_ok.message);
        let cash_after_start = world.ledger.balance(&AccountId::Corp(world.player_corp_id.clone()));
        assert_eq!(
            cash_before - cash_after_start,
            q_fresh.grand_total_cash_due,
            "Actual JIT cash debit MUST equal quoted grand_total_cash_due to the exact milli!"
        );
        let job_id = world.corps[&world.player_corp_id].shipyard_jobs[0].id.clone();
        let r_cancel = exec(&mut world, corp.clone(), SeatCommand::CancelShipBuild { job_id });
        assert!(r_cancel.ok, "{}", r_cancel.message);
        assert!(world.corps[&world.player_corp_id].shipyard_jobs.is_empty());
        assert!(world.corps[&world.player_corp_id].workshop_tasks.is_empty());
        assert_eq!(world.assets.total_owner_stock(&corp_owner, "alloys"), Milli::ZERO);
        assert_eq!(world.ledger.balance(&AccountId::Corp(world.player_corp_id.clone())),cash_before);
        world.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn v23_seven_workshops_queue_retool_scaled_yards_block_lineage_and_zero_secret_leak() {
        use crate::v2::projection::project_seat_view;
        use crate::v2::types::{
            BlueprintSlotInstallV2, JitProcurementChannel, ProductionLineMode, YardScale,
        };

        let spec = GalaxySpec {
            map_seed: "v23_yards_lineage_seed".into(),
            system_count: 36,
            empire_count: 3,
            use_static_test_map: false,
        };
        let mut world = new_world_v2(
            "room_v23_yards".into(),
            &spec,
            "星穹皇室".into(),
            "分级船坞重工".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap();
        stock_yard_test_market(&mut world);
        let corp = Seat::Corp {
            corp_id: world.player_corp_id.clone(),
        };
        let mut seq = 1u64;
        let mut exec = |w: &mut WorldV2, cmd: SeatCommand| -> CommandReceipt {
            let s = seq;
            seq += 1;
            apply_command(
                w,
                &CommandEnvelope {
                    room_id: "room_v23_yards".into(),
                    server_seq: s,
                    seat: corp.clone(),
                    nonce: s,
                    target_day: None,
                    cmd,
                },
            )
        };

        // 1. All 7 component workshops & 3 scaled yards initialized (Small=2, Medium=1, Capital=0)!
        assert_eq!(world.corps[&world.player_corp_id].workshops.len(), 7);
        assert_eq!(world.corps[&world.player_corp_id].assembly_yards[&YardScale::Small].berths, 2);
        assert_eq!(world.corps[&world.player_corp_id].assembly_yards[&YardScale::Medium].berths, 1);
        assert_eq!(world.corps[&world.player_corp_id].assembly_yards[&YardScale::Capital].berths, 0);

        // Battleship cannot build before Capital Megadock is built!
        let q_bb_blocked = corp_industry::quote_ship_build_jit(
            &world,
            &world.player_corp_id,
            "bp_battleship_mk1",
            None,
            Some("export"),
            JitProcurementChannel::AutoCheapest,
        );
        assert!(!q_bb_blocked.valid);

        // Expand Capital Megadock & verify Battleship realistic duration (160-220d) vs Corvette (8-18d) vs Cruiser (70-115d)!
        assert!(exec(&mut world, SeatCommand::ExpandAssemblyYard { scale: YardScale::Capital }).ok);
        super::super::work_orders::finish_test_builds(&mut world);
        let q_corv = corp_industry::quote_ship_build_jit(
            &world,
            &world.player_corp_id,
            "bp_corvette_mk1",
            None,
            Some("export"),
            JitProcurementChannel::AutoCheapest,
        );
        let q_cruiser = corp_industry::quote_ship_build_jit(
            &world,
            &world.player_corp_id,
            "bp_cruiser_mk1",
            None,
            Some("export"),
            JitProcurementChannel::AutoCheapest,
        );
        let q_bb = corp_industry::quote_ship_build_jit(
            &world,
            &world.player_corp_id,
            "bp_battleship_mk1",
            None,
            Some("export"),
            JitProcurementChannel::AutoCheapest,
        );
        assert!(
            q_corv.estimated_build_days >= 90 && q_corv.estimated_build_days <= 260,
            "Corvette slow-tempo duration out of band (3–8.5 months): {}d",
            q_corv.estimated_build_days
        );
        assert!(
            q_cruiser.estimated_build_days >= 1_400 && q_cruiser.estimated_build_days <= 2_400,
            "Cruiser slow-tempo duration out of band (4–6.5 years): {}d",
            q_cruiser.estimated_build_days
        );
        assert!(
            q_bb.estimated_build_days >= 4_500 && q_bb.estimated_build_days <= 7_200,
            "Battleship slow-tempo duration out of band (12.5–20 years): {}d",
            q_bb.estimated_build_days
        );
        let titan_eval = crate::v2::ship_blocks::evaluate_macro_block_layout(
            None,
            &crate::v2::ship_blocks::synthesize_preset_layout(
                crate::v2::ship_blocks::BlockChassisTier::Titan,
                "space_city",
            ),
        );
        let titan_days = titan_eval.synthesized_specs.labor_hours
            / YardScale::Capital.base_daily_labor_per_berth();
        assert!(
            titan_days >= 36_000,
            "Titan slow-tempo construction must span >= 100 years (>=36000d), got {}d",
            titan_days
        );
        assert!(
            titan_eval.population_capacity_persons >= 1_500_000,
            "Titan must house >= 1.5M persons, got {}",
            titan_eval.population_capacity_persons
        );
        // Compress build clock strictly for the downstream 28-day launch & ShipOriginV2 verification section
        world.rules_cfg.ship_build_time_scale_bp = 500;

        // Small hulls get series learning discount; Medium/Capital get 0% whole-ship learning discount!
        let (_, small_l10, _) = corp_industry::blueprint_maturity_profile(HullClass::Corvette, true, 10);
        let (_, med_l10, _) = corp_industry::blueprint_maturity_profile(HullClass::Cruiser, true, 10);
        let (_, cap_l10, _) = corp_industry::blueprint_maturity_profile(HullClass::Battleship, true, 10);
        assert_eq!(small_l10, 7_500);
        assert_eq!(med_l10, 10_000);
        assert_eq!(cap_l10, 10_000);

        // 2. OemOutsource bypasses workshop queue wait & DedicatedFlowLine triggers 15d retool cooldown (B5/A6)!
        let r_retool = exec(&mut world, SeatCommand::ConfigureProductionLine {
            workshop_id: "propulsion_shop".into(),
            line_mode: ProductionLineMode::DedicatedFlowLine,
            specialized_process: "proc_standard".into(),
            assigned_component_ids: vec!["comp_gen0_thruster".into()],
        });
        assert!(r_retool.ok, "{}", r_retool.message);
        assert_eq!(world.corps[&world.player_corp_id].workshops["propulsion_shop"].retool_days_left, 15);

        let r_oem = exec(&mut world, SeatCommand::ConfigureProductionLine {
            workshop_id: "ordnance_shop".into(),
            line_mode: ProductionLineMode::OemOutsource,
            specialized_process: "proc_standard".into(),
            assigned_component_ids: Vec::new(),
        });
        assert!(r_oem.ok, "{}", r_oem.message);
        let q_with_oem = corp_industry::quote_ship_build_jit(
            &world,
            &world.player_corp_id,
            "bp_corvette_mk1",
            None,
            Some("export"),
            JitProcurementChannel::AutoCheapest,
        );
        let wpn_line = q_with_oem.component_lines.iter().find(|l| l.workshop_id == "ordnance_shop").unwrap();
        assert_eq!(wpn_line.source_kind, "external_oem");
        assert_eq!(wpn_line.workshop_labor_hours, 0);

        // 3. CloneBlueprintBlock creates Block 2 with slot override & freezes ShipOriginV2 on build!
        let r_clone = exec(&mut world, SeatCommand::CloneBlueprintBlock {
            source_blueprint_id: "bp_cruiser_mk1".into(),
            new_name: "壁垒级 Block II 镜面改型".into(),
            slot_overrides: vec![BlueprintSlotInstallV2 {
                slot_id: "shell_1".into(),
                component_id: "comp_gen0_shell_mirror".into(),
            }],
        });
        assert!(r_clone.ok, "{}", r_clone.message);
        let bp_b2 = world.corps[&world.player_corp_id]
            .blueprints
            .values()
            .find(|b| b.name == "壁垒级 Block II 镜面改型")
            .unwrap()
            .clone();
        assert_eq!(bp_b2.block_number, 2);
        assert_eq!(bp_b2.parent_blueprint_id.as_deref(), Some("bp_cruiser_mk1"));

        // 4. B6 & M6: Prototype Sea Trial NEVER leaks `true_sweet_spot_bp` into `SeatView` samples AND deduplicates clones!
        let r_start = exec(&mut world, SeatCommand::StartShipBuild {
            blueprint_id: "bp_freighter_mk1".into(),
            contract_id: None,
            lot_id: None,
            house_deal_id: None,
            deployment_mode: Some("corp_fleet".into()),
            hull_custom_name: Some("星河号·首舰".into()),
            procurement_channel: None,
            max_quote_total: None,
            expected_quote_hash: None,
        });
        assert!(r_start.ok, "{}", r_start.message);
        // Also save a fresh un-tested Corvette to trigger real Prototype Sea Trial!
        let r_proto_bp = exec(&mut world, SeatCommand::SaveBlueprint {
            name: "海试零泄露护卫舰".into(),
            hull_class: HullClass::Corvette,
            thruster_tier: 1,
            armor_tier: 1,
            weapon_tier: 1,
            automation_tier: 0,
            process_id: "proc_standard".into(),
            slots: Some(corp_industry::synthesize_slots_for_role(None, HullClass::Corvette, "stealth_raider")),
        });
        assert!(r_proto_bp.ok, "{}", r_proto_bp.message);
        let proto_bp_id = world.corps[&world.player_corp_id]
            .blueprints
            .values()
            .find(|b| b.name == "海试零泄露护卫舰")
            .unwrap()
            .id
            .clone();
        assert!(exec(&mut world, SeatCommand::StartShipBuild {
            blueprint_id: proto_bp_id.clone(),
            contract_id: None,
            lot_id: None,
            house_deal_id: None,
            deployment_mode: Some("export".into()),
            hull_custom_name: None,
            procurement_channel: None,
            max_quote_total: None,
            expected_quote_hash: None,
        }).ok);

        let weights = V2AiWeights::default();
        for _ in 0..28 {
            step_day_v2(&mut world, &weights).unwrap();
        }
        // Check commissioned Freighter has frozen `ShipOriginV2`!
        let corp_owner = OwnerId::Corp(world.player_corp_id.clone());
        let fr = world.assets.ships.values().find(|s| s.owner == corp_owner && s.name == "星河号·首舰").unwrap();
        let orig = fr.origin.as_ref().expect("ShipOriginV2 must be frozen on launch");
        assert!(orig.commissioned_day > orig.keel_laid_day);
        assert!(!orig.installed_components.is_empty());

        // B6 Audit: `law.samples` in `SeatView` must NOT expose hidden `true_sweet_spot_bp`!
        let view_after = project_seat_view(&world, &corp);
        let sci_view = view_after.corp.science.as_ref().unwrap();
        for l_view in &sci_view.physics_laws {
            let true_sweet = world.corps[&world.player_corp_id].science.physics_laws[&l_view.domain].true_sweet_spot_bp as u16;
            for sample in &l_view.samples {
                assert_ne!(
                    sample.tuning_bp, true_sweet,
                    "B6 secret leak! Law {:?} sample exposed hidden true_sweet_spot_bp={true_sweet}",
                    l_view.domain
                );
            }
        }
        // M6 Dedup: cloning identical component signature grants 0 duplicate sea trial gain!
        let bp_clone_same = world.corps[&world.player_corp_id].blueprints[&proto_bp_id].clone();
        let dup_gain = corp_science::record_whole_ship_sea_trial_feedback(
            world.corps.get_mut(&world.player_corp_id).unwrap(),
            &bp_clone_same,
            world.clock.day,
        );
        assert_eq!(dup_gain, 0, "Identical component signature must not farm duplicate sea-trial feedback!");
        world.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn v23_anti_dominant_meta_pareto_matrix_holds() {
        // M5: Prove NO single ship loadout dominates across diverse mission/combat scenarios!
        let build_role = |hull: HullClass, role: &str| {
            let slots = corp_industry::synthesize_slots_for_role(None, hull, role);
            let specs = corp_industry::evaluate_modular_blueprint_specs(None, hull, &slots, "proc_standard");
            assert!(specs.valid, "Role {role} on {hull:?} invalid: {:?}", specs.validation_errors);
            specs
        };

        let stealth = build_role(HullClass::Corvette, "stealth_raider");
        let laser_hunter = build_role(HullClass::Destroyer, "laser_hunter");
        let mirror_escort = build_role(HullClass::Destroyer, "mirror_escort");
        let heavy_brawler = build_role(HullClass::Cruiser, "heavy_brawler");
        let missile_barrage = build_role(HullClass::Cruiser, "missile_barrage");
        let auto_exped = build_role(HullClass::Cruiser, "automated_expedition");

        // 1. Stealth Raider vs Heavy Railgun: Stealth has huge evasion + 2-round burst!
        assert!(stealth.evasion_bp > heavy_brawler.evasion_bp + 2_000);
        assert_eq!(stealth.burst_rounds, 2);
        // 2. Laser Hunter shreds evasive Stealth Raiders much better than Heavy Railgun per firepower!
        let (lh_hp, st_hp_vs_lh, _) = military::simulate_fleet_duel_score(&[laser_hunter.clone()], &[stealth.clone(), stealth.clone()], 8);
        let (me_hp_vs_lh, lh_hp_vs_me, _) = military::simulate_fleet_duel_score(&[mirror_escort.clone()], &[laser_hunter.clone()], 12);
        assert!(lh_hp > st_hp_vs_lh, "Laser hunter should counter stealth swarm (lh={lh_hp}, st={st_hp_vs_lh})");
        // 3. Ablative Mirror hull shell strongly counters Laser Hunter (`thermal_resist_bp >= 3000`)!
        assert!(mirror_escort.thermal_resist_bp >= 3_000);
        assert!(me_hp_vs_lh > lh_hp_vs_me || mirror_escort.thermal_resist_bp > heavy_brawler.thermal_resist_bp + 2_000);
        // 4. Heavy Railgun Brawler crushes Mirror Escort (low kinetic resist) in fleet slugfest!
        let (hb_hp, me_hp_vs_hb, _) = military::simulate_fleet_duel_score(&[heavy_brawler.clone()], &[mirror_escort.clone(), mirror_escort.clone()], 10);
        assert!(hb_hp > me_hp_vs_hb, "Heavy railgun brawler should crush mirror escorts (hb={hb_hp}, me={me_hp_vs_hb})");
        // 5. Point-Defense Escort intercepts Missile Barrage massively!
        let (_, mb_vs_pd_target_hp, _) = military::simulate_fleet_duel_score(&[missile_barrage.clone()], &[mirror_escort.clone(), mirror_escort.clone()], 4);
        let (_, mb_vs_nopd_target_hp, _) = military::simulate_fleet_duel_score(&[missile_barrage.clone()], &[auto_exped.clone()], 4);
        assert!(mirror_escort.pd_intercept_milli > 0);
        assert!(mb_vs_pd_target_hp > mb_vs_nopd_target_hp, "PD screen must heavily mitigate missile barrage (vs_pd={mb_vs_pd_target_hp}, vs_nopd={mb_vs_nopd_target_hp})");
        // 6. Automated Expedition saves massive Lord manpower & supply, but has high EW vulnerability vs EW Firecontrol!
        assert!(auto_exped.crew_nominal * 100 <= heavy_brawler.crew_nominal * 70, "Automated expedition must save >=30% crew");
        assert!(auto_exped.delta_v_milli > heavy_brawler.delta_v_milli, "Ion expedition must out-range plasma brawler");
        assert!(auto_exped.supply_per_day_milli < heavy_brawler.supply_per_day_milli, "Crew habitat must cut daily supply");
        assert!(laser_hunter.ew_power_bp > auto_exped.ew_resist_bp, "EW firecontrol must jam automated bridge");
    }

    #[test]
    fn p0_gate_60_month_continuous_vs_30_month_reload_fresh_vm_is_bit_identical() {
        use crate::v2::policy_host::PolicyHost;
        let spec = GalaxySpec {
            map_seed: "p0_det_replay_seed_60m".into(),
            system_count: 48,
            empire_count: 4,
            use_static_test_map: false,
        };
        let weights = V2AiWeights::default();

        // Run A: 60 continuous months (1,800 days) on one V2LuaPolicyHost
        let mut w_cont = new_world_v2(
            "room_p0_det".into(),
            &spec,
            "中央帝国".into(),
            "轨道巨企".into(),
            true,
            true,
            V2RulesConfig::default(),
        )
        .unwrap();
        let mut host_a = crate::v2::policy_host::V2LuaPolicyHost::official_base().unwrap();
        let mut ord_day_us_lua: Vec<u64> = Vec::with_capacity(1_800);
        let mut month_day_us_lua: Vec<u64> = Vec::with_capacity(60);
        for d in 1..=1_800u32 {
            let t0 = Instant::now();
            step_day_v2_with_host(&mut w_cont, &weights, &mut host_a, None).unwrap();
            let dt = t0.elapsed().as_micros() as u64;
            if d % 30 == 0 {
                month_day_us_lua.push(dt);
            } else {
                ord_day_us_lua.push(dt);
            }
        }
        assert_eq!(w_cont.last_applied_seq, 0, "Internal AI must NEVER bump external last_applied_seq!");
        assert!(w_cont.internal_sim_seq > 0, "Internal AI commands must track internal_sim_seq");
        assert_eq!(w_cont.daily_lua_calls, 0);
        w_cont.ledger.verify_invariants().unwrap();

        // Run B: 30 months -> JSON serialize/deserialize -> bind fresh data & fresh Lua VM -> 30 more months!
        let mut w_split = new_world_v2(
            "room_p0_det".into(),
            &spec,
            "中央帝国".into(),
            "轨道巨企".into(),
            true,
            true,
            V2RulesConfig::default(),
        )
        .unwrap();
        let mut host_b1 = crate::v2::policy_host::V2LuaPolicyHost::official_base().unwrap();
        for _ in 0..900 {
            step_day_v2_with_host(&mut w_split, &weights, &mut host_b1, None).unwrap();
        }
        let saved_json = serde_json::to_string(&w_split).unwrap();
        drop(host_b1);
        drop(w_split);

        let restored: WorldV2 = serde_json::from_str(&saved_json).unwrap();
        let mut host_b2 = crate::v2::policy_host::V2LuaPolicyHost::official_base().unwrap();
        let mut w_reloaded = restored
            .into_bound_world(host_b2.data(), host_b2.luts(), false)
            .unwrap();
        for _ in 0..900 {
            step_day_v2_with_host(&mut w_reloaded, &weights, &mut host_b2, None).unwrap();
        }

        let hash_cont = sc_v2_data::hash::sha256_hex(serde_json::to_string(&w_cont).unwrap().as_bytes());
        let hash_split = sc_v2_data::hash::sha256_hex(serde_json::to_string(&w_reloaded).unwrap().as_bytes());
        assert_eq!(
            hash_cont, hash_split,
            "60-month continuous run and 30m save/load + fresh Lua VM run MUST produce identical SHA-256!"
        );

        // Baseline C: NullPolicyHost comparison over same 60 months for P0 perf telemetry.
        let mut w_null = new_world_v2(
            "room_p0_det".into(),
            &spec,
            "中央帝国".into(),
            "轨道巨企".into(),
            true,
            true,
            V2RulesConfig::default(),
        )
        .unwrap();
        let mut host_null = crate::v2::policy_host::NullPolicyHost::official_base();
        let mut ord_day_us_null: Vec<u64> = Vec::with_capacity(1_800);
        let mut month_day_us_null: Vec<u64> = Vec::with_capacity(60);
        for d in 1..=1_800u32 {
            let t0 = Instant::now();
            step_day_v2_with_host(&mut w_null, &weights, &mut host_null, None).unwrap();
            let dt = t0.elapsed().as_micros() as u64;
            if d % 30 == 0 {
                month_day_us_null.push(dt);
            } else {
                ord_day_us_null.push(dt);
            }
        }
        ord_day_us_lua.sort_unstable();
        ord_day_us_null.sort_unstable();
        let p95_lua = ord_day_us_lua[(ord_day_us_lua.len() * 95) / 100];
        let p95_null = ord_day_us_null[(ord_day_us_null.len() * 95) / 100];
        let avg_m_lua = month_day_us_lua.iter().sum::<u64>() / month_day_us_lua.len().max(1) as u64;
        let avg_m_null = month_day_us_null.iter().sum::<u64>() / month_day_us_null.len().max(1) as u64;
        let luts = host_a.luts();
        eprintln!(
            "[P0-PERF] bake_us={} lut_bytes={} | NullHost: ord_p95={}us month_avg={}us | V2LuaHost: ord_p95={}us month_avg={}us | hash={}",
            luts.bake_us,
            luts.memory_bytes(),
            p95_null,
            avg_m_null,
            p95_lua,
            avg_m_lua,
            &hash_cont[..16]
        );
        assert!(p95_lua <= 12_000, "Ordinary day P95 ({p95_lua}us) exceeded 12ms budget!");
    }
}
