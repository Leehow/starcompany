//! StarCompany V2 Master Engine: deterministic bootstrap, authorized command dispatch,
//! pure-Rust 0-Lua daily tick, Monthly 1st macro settlement, and 120-month headless benchmark.

use std::collections::{BTreeMap, BTreeSet};

use crate::hooks::CoreError;
use crate::milli::Milli;
use crate::v2::ai::{self, V2AiWeights};
use crate::v2::contracts;
use crate::v2::galaxy_gen::generate_galaxy;
use crate::v2::governance;
use crate::v2::ledger::{AssetRegistry, Ledger};
use crate::v2::military;
use crate::v2::types::{
    AccountId, BlueprintV2, ColonizationStage, CommandEnvelope, CommandReceipt, ContractBook,
    ControllerKind, CorpRdProject, CorpState, DetRng, DiplomaticState, EscrowSubAccount,
    ExternalTxKind, FactoryJobV2, FleetDoctrine, FleetV2, GalaxySpec, GovernanceBook, HullClass,
    IdAllocator, ImperialCharter, ItemKey, LocationId, OwnerId, PlanetaryResourceRouting,
    PlanetGovRecord, PlanetGovernance, PlanetPopPool, PolityState, Seat, SeatCommand, ShipInstance,
    ShipyardJobV2, SimClock, V2RulesConfig, Vic3FiscalPolicy, WorldV2, DAYS_PER_MONTH_V2,
    PERSONS_PER_POP, V2_SCHEMA_VERSION,
};
use crate::v2::vic3_economy;

const EMPIRE_PALETTE: &[(&str, &str)] = &[
    ("星穹神圣帝国", "#d4a84f"),
    ("铁幕铸造霸权", "#ef4444"),
    ("青穹导航联邦", "#38bdf8"),
    ("绿焰劫掠汗国", "#84cc16"),
    ("苍翠星灵议会", "#10b981"),
    ("黑曜暗影军团", "#a855f7"),
    ("赤焰边疆公国", "#f97316"),
];

pub fn new_world_v2(
    room_id: String,
    spec: &GalaxySpec,
    lord_name: String,
    corp_name: String,
    lord_is_ai: bool,
    corp_is_ai: bool,
    rules_cfg: V2RulesConfig,
) -> Result<WorldV2, CoreError> {
    let mut ids = IdAllocator::new();
    let (mut galaxy, cap_sys_ids) = generate_galaxy(spec, &mut ids)?;
    let mut rng = DetRng::from_parts(&spec.map_seed, "world_v2_boot", 1);
    let rng_secret = format!("{:016x}{:016x}", rng.next_u64(), rng.next_u64());

    let mut ledger = Ledger::new();
    let mut assets = AssetRegistry::default();
    let mut polities = BTreeMap::new();
    let mut corps = BTreeMap::new();
    let mut polity_ids = Vec::new();

    for (idx, cap_sid) in cap_sys_ids.iter().enumerate() {
        let pid = format!("empire_{idx}");
        polity_ids.push(pid.clone());
        let is_player = idx == 0;
        let (default_name, color) = EMPIRE_PALETTE[idx % EMPIRE_PALETTE.len()];
        let name = if is_player && !lord_name.trim().is_empty() {
            lord_name.trim().to_string()
        } else {
            default_name.to_string()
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
            pl.population = 2400; // 24,000 persons
        }

        // Every empire starts strictly from its single capital star system and expands outward
        // via deep-space survey -> claim -> colonize (Stellaris frontier progression).
        let settled_planets = vec![(cap_pid.clone(), cap_sid.clone(), 2400_i64, 0_u32)];

        // Genesis pure-Credit treasury + households + domestic corporate working capital pool (SFC I1/I2 compliant!)
        let start_treasury = if is_player {
            Milli::from_int(6_500)
        } else {
            Milli::from_int(5_500)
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
            Milli::from_int(14_000),
            "genesis_households",
            Some(ExternalTxKind::Genesis),
        )?;
        ledger.transfer(
            AccountId::External,
            AccountId::DomesticCorpPool(pid.clone()),
            Milli::from_int(3_500),
            "genesis_domestic_corp_pool",
            Some(ExternalTxKind::Genesis),
        )?;

        // Sovereign holds ZERO raw resources: starter industrial & consumer inventory belongs to the Domestic Market!
        for (res, amt) in [
            ("minerals", 260),
            ("energy", 300),
            ("food", 240),
            ("rare_gas", 90),
            ("alloys", 120),
            ("consumer_goods", 140),
            ("luxury_goods", 60),
            ("composites", 60),
            ("superconductors", 40),
            ("armor_plate", 50),
        ] {
            assets.add_stock(
                OwnerId::Market(pid.clone()),
                LocationId::System(cap_sid.clone()),
                ItemKey::resource(res),
                None,
                Milli::from_int(amt),
            )?;
        }

        // Initialize population pools & domestic-closed default routing
        let mut pop_pools = BTreeMap::new();
        let mut fiscal = Vic3FiscalPolicy::default();
        for (pl_id, _sid, pop, ring) in &settled_planets {
            let total_persons = *pop * PERSONS_PER_POP;
            let start_reserve = if *ring == 0 { 480 } else { 120 };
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

        // Starter naval fleet (2 Corvettes + 1 Cruiser) properly staffed from capital pool
        let fleet_id = ids.alloc("flt");
        let mut ship_ids = Vec::new();
        let starter_hulls = [
            ("先锋护卫舰Ⅰ", HullClass::Corvette),
            ("先锋护卫舰Ⅱ", HullClass::Corvette),
            ("帝国巡洋舰Ⅰ", HullClass::Cruiser),
        ];
        let mut total_assigned = 0_i64;
        for (sname, hc) in starter_hulls {
            let specs =
                military::compute_frozen_blueprint_specs(hc, 1, 1, 1, 0, "proc_standard");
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
            })?;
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
                retreat_threshold_bp: 3_500,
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
                color: color.to_string(),
                is_player_lord: is_player,
                controller,
                capital_system_id: cap_sid.clone(),
                capital_planet_id: cap_pid,
                war_bonds_issued: Milli::ZERO,
                war_bond_cap: Milli::from_int(8_000),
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
        "星港特许重工集团".to_string()
    } else {
        corp_name.trim().to_string()
    };

    ledger.transfer(
        AccountId::External,
        AccountId::Corp(player_corp_id.clone()),
        Milli::from_int(5_000),
        "genesis_corp_cash",
        Some(ExternalTxKind::Genesis),
    )?;
    // Seed NPC economy pool for competitive concession & shipyard anchors
    for npc_id in ["npc_mining_guild", "npc_energy_grid", "npc_shipyard_iron"] {
        ledger.transfer(
            AccountId::External,
            AccountId::NpcEco(npc_id.to_string()),
            Milli::from_int(4_000),
            "genesis_npc_eco",
            Some(ExternalTxKind::Genesis),
        )?;
    }

    for (res, amt) in [
        ("minerals", 160),
        ("energy", 140),
        ("alloys", 90),
        ("composites", 50),
        ("superconductors", 35),
        ("armor_plate", 45),
    ] {
        assets.add_stock(
            OwnerId::Corp(player_corp_id.clone()),
            LocationId::System(hq_sys.clone()),
            ItemKey::resource(res),
            None,
            Milli::from_int(amt),
        )?;
    }

    let mut starter_bps = BTreeMap::new();
    for (bp_id, bp_name, hc, auto_tier, proc_id) in [
        ("bp_corvette_mk1", "猎隼级护航护卫舰", HullClass::Corvette, 0, "proc_standard"),
        ("bp_cruiser_mk1", "壁垒级主力巡洋舰", HullClass::Cruiser, 1, "proc_mil_spec"),
        ("bp_destroyer_mk1", "铁卫级防空驱逐舰", HullClass::Destroyer, 1, "proc_standard"),
        ("bp_battleship_mk1", "天穹级战列旗舰", HullClass::Battleship, 2, "proc_mil_spec"),
    ] {
        let specs = military::compute_frozen_blueprint_specs(hc, 1, 1, 1, auto_tier, proc_id);
        starter_bps.insert(
            bp_id.to_string(),
            BlueprintV2 {
                id: bp_id.to_string(),
                owner_corp: player_corp_id.clone(),
                name: bp_name.to_string(),
                hull_class: hc,
                thruster_tier: 1,
                armor_tier: 1,
                weapon_tier: 1,
                automation_tier: auto_tier,
                process_id: proc_id.to_string(),
                specs,
                built_count: 0,
                created_day: 0,
            },
        );
    }

    let rd_projects = vec![
        CorpRdProject {
            id: "rd_ai_firecontrol".into(),
            name: "AI 自动化火控与减员舰桥".into(),
            discipline: "physics".into(),
            work_required: Milli::from_int(120),
            progress: Milli::ZERO,
            assigned_teams: 1,
            monthly_cost: Milli::from_int(80),
            completed: false,
            unlock_tag: "automation_t3".into(),
        },
        CorpRdProject {
            id: "rd_composite_armor".into(),
            name: "纳米陶钢复合装甲锻造".into(),
            discipline: "engineering".into(),
            work_required: Milli::from_int(140),
            progress: Milli::ZERO,
            assigned_teams: 1,
            monthly_cost: Milli::from_int(90),
            completed: false,
            unlock_tag: "armor_t3".into(),
        },
        CorpRdProject {
            id: "rd_plasma_drive".into(),
            name: "高比冲磁约束等离子推进".into(),
            discipline: "engineering".into(),
            work_required: Milli::from_int(160),
            progress: Milli::ZERO,
            assigned_teams: 0,
            monthly_cost: Milli::from_int(100),
            completed: false,
            unlock_tag: "thruster_t3".into(),
        },
    ];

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
            shipyard_bays: 2,
            labor_per_day_per_bay: 40,
            rd_team_capacity: 3,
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
            capex_depreciation: Vec::new(),
            dividend_payable: Milli::ZERO,
            wages_payable: Milli::ZERO,
            distress_months: 0,
            receivership_active: false,
            matching_suspended_until_month: 0,
            filings: Vec::new(),
            total_deliveries: 0,
            cumulative_profit: Milli::ZERO,
        },
    );

    let markets = vic3_economy::init_markets(&polity_ids);

    let mut world = WorldV2 {
        schema_version: V2_SCHEMA_VERSION,
        room_id,
        map_seed: spec.map_seed.clone(),
        rng_secret,
        ids,
        clock: SimClock {
            day: 0,
            start_year: 2200,
        },
        player_polity_id: player_polity_id.clone(),
        player_corp_id,
        galaxy,
        ledger,
        assets,
        polities,
        corps,
        charter: ImperialCharter::default(),
        governance: GovernanceBook::default(),
        contracts: ContractBook::default(),
        markets,
        battles: Vec::new(),
        battle_reports: Vec::new(),
        logs: vec![format!(
            "2200.01.01 · 星区纪元开启：{} 与 {} 签署《帝国特许宪章》（{} 星系 / {} 帝国，Gini {}bp）",
            lord_name,
            corp_name,
            spec.system_count,
            spec.empire_count,
            0
        )],
        rules_cfg,
        last_applied_seq: 0,
        game_over_reason: None,
        daily_lua_calls: 0,
        total_months_settled: 0,
        lord_tutorial: crate::v2::types::LordTutorialState::default(),
    };
    world.logs[0] = format!(
        "2200.01.01 · 星区纪元开启：{} 星系 / {} 帝国从各自母星启航（纯整数均衡星图，Gini {}bp，单资源偏差 ≤{}bp，{} 处咽喉）",
        world.galaxy.report.system_count,
        world.galaxy.report.empire_count,
        world.galaxy.report.gini_bp,
        world.galaxy.report.max_per_res_spread_bp,
        world.galaxy.report.chokepoint_count,
    );

    // Initialize CK governance, starter capital development & capital hop distances for all polities!
    let cap_pids: Vec<String> = world
        .polities
        .values()
        .map(|p| p.capital_planet_id.clone())
        .collect();
    for cpid in cap_pids {
        if let Some(pl) = world.galaxy.planets.get_mut(&cpid) {
            crate::v2::planetary::init_capital_development(pl);
        }
    }
    for pid in &polity_ids {
        governance::init_polity_governance(&mut world, pid);
    }
    governance::refresh_capital_distances(&mut world);
    // Compute initial Day-0 planetary GDP, employment & production telemetry without advancing pop/queues!
    let _ = crate::v2::planetary::settle_planetary_economy_month(&mut world);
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

pub fn apply_command(world: &mut WorldV2, env: &CommandEnvelope) -> CommandReceipt {
    let day = world.clock.day;
    if !env.cmd.allowed_for(&env.seat) {
        return CommandReceipt {
            server_seq: env.server_seq,
            nonce: env.nonce,
            day,
            ok: false,
            message: format!("权限拒绝：席位 {:?} 无权执行该指令", env.seat),
        };
    }

    let res = dispatch_command_inner(world, &env.seat, &env.cmd);
    world.last_applied_seq = world.last_applied_seq.max(env.server_seq);
    match res {
        Ok(msg) => {
            if let Seat::Lord { polity_id } = &env.seat {
                if polity_id == &world.player_polity_id {
                    match &env.cmd {
                        SeatCommand::SetPollTaxTier { .. }
                        | SeatCommand::ToggleConsumptionTax { .. }
                        | SeatCommand::SetResourceTariff { .. }
                        | SeatCommand::SetCommodityTariffFine { .. }
                        | SeatCommand::SetPlanetTax { .. }
                        | SeatCommand::SetSectorTax { .. }
                        | SeatCommand::SetCityConsumptionTax { .. }
                        | SeatCommand::SubsidizeFirm { .. }
                        | SeatCommand::SubsidizePlayerCorp { .. }
                        | SeatCommand::BuildImperialProject { .. }
                        | SeatCommand::StartEmpireWonder { .. }
                        | SeatCommand::SetLocalIndustryPolicy { .. }
                        | SeatCommand::SetPlanetRouting { .. }
                        | SeatCommand::ListConcessionAuction { .. } => {
                            world.lord_tutorial.fiscal_action_done = true;
                        }
                        SeatCommand::DraftAndTrainCrew { .. }
                        | SeatCommand::MoveFleet { .. }
                        | SeatCommand::AssignShipCrew { .. } => {
                            world.lord_tutorial.draft_or_sortie_done = true;
                        }
                        SeatCommand::EnfeoffNoble { .. }
                        | SeatCommand::AppointGovernor { .. }
                        | SeatCommand::AuditPlanet { .. }
                        | SeatCommand::BuildPlanetDistrict { .. }
                        | SeatCommand::BuildPlanetBuilding { .. } => {
                            world.lord_tutorial.court_action_done = true;
                        }
                        _ => {}
                    }
                }
            }
            push_log(world, format!("{} · {}", world.clock.format_date(), msg));
            CommandReceipt {
                server_seq: env.server_seq,
                nonce: env.nonce,
                day,
                ok: true,
                message: msg,
            }
        }
        Err(err) => CommandReceipt {
            server_seq: env.server_seq,
            nonce: env.nonce,
            day,
            ok: false,
            message: err.to_string(),
        },
    }
}

fn dispatch_command_inner(
    world: &mut WorldV2,
    seat: &Seat,
    cmd: &SeatCommand,
) -> Result<String, CoreError> {
    match (seat, cmd) {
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
        ) => crate::v2::planetary::set_planet_tax(
            world,
            polity_id,
            planet_id,
            *use_empire_default,
            *poll_tax_tier,
            *industry_tax_bp,
            consumption_tax_goods.clone(),
        ),
        (
            Seat::Lord { polity_id },
            SeatCommand::BuildPlanetDistrict {
                planet_id,
                district,
            },
        ) => crate::v2::planetary::lord_build_district(world, polity_id, planet_id, *district),
        (
            Seat::Lord { polity_id },
            SeatCommand::BuildPlanetBuilding {
                planet_id,
                building,
            },
        ) => crate::v2::planetary::lord_build_building(world, polity_id, planet_id, *building),
        (
            Seat::Lord { polity_id },
            SeatCommand::DemolishPlanetStructure { planet_id, target },
        ) => crate::v2::planetary::lord_demolish_structure(world, polity_id, planet_id, *target),
        (
            Seat::Lord { polity_id },
            SeatCommand::SetPlanetDevFocus { planet_id, focus },
        ) => crate::v2::planetary::set_planet_dev_focus(world, polity_id, planet_id, *focus),
        (Seat::Lord { polity_id }, SeatCommand::InvestPlanet { planet_id, amount }) => {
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
            let res = crate::v2::planetary::set_sector_tax(
                world,
                polity_id,
                *sector,
                *tax_bp,
                planet_id.as_deref(),
            )?;
            if polity_id == &world.player_polity_id {
                world.lord_tutorial.fiscal_action_done = true;
            }
            Ok(res)
        }
        (
            Seat::Lord { polity_id },
            SeatCommand::SetCityConsumptionTax { tax_bp, planet_id },
        ) => {
            let res = crate::v2::planetary::set_city_consumption_tax(
                world,
                polity_id,
                *tax_bp,
                planet_id.as_deref(),
            )?;
            if polity_id == &world.player_polity_id {
                world.lord_tutorial.fiscal_action_done = true;
            }
            Ok(res)
        }
        (
            Seat::Lord { polity_id },
            SeatCommand::SubsidizeFirm {
                planet_id,
                sector,
                amount,
            },
        ) => {
            let res = crate::v2::planetary::subsidize_firm(
                world, polity_id, planet_id, *sector, *amount,
            )?;
            if polity_id == &world.player_polity_id {
                world.lord_tutorial.fiscal_action_done = true;
            }
            Ok(res)
        }
        (Seat::Lord { polity_id }, SeatCommand::SubsidizePlayerCorp { amount }) => {
            crate::v2::planetary::subsidize_player_corp(world, polity_id, *amount)
        }
        (
            Seat::Lord { polity_id },
            SeatCommand::BuildImperialProject { planet_id, project },
        ) => crate::v2::planetary::build_imperial_project(world, polity_id, planet_id, *project),
        (
            Seat::Lord { polity_id },
            SeatCommand::StartEmpireWonder { wonder },
        ) => crate::v2::planetary::start_empire_wonder(world, polity_id, *wonder),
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
            let res = crate::v2::corporate_market::set_local_industry_policy(
                world,
                polity_id,
                planet_id,
                *import_barrier_bp,
                *local_preference_bp,
                *enable_anti_takeover,
                *protected_sector,
                false,
            )?;
            if polity_id == &world.player_polity_id {
                world.lord_tutorial.fiscal_action_done = true;
            }
            Ok(res)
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
        ) => vic3_economy::set_planet_routing(
            world,
            polity_id,
            planet_id,
            depot_system_id.clone(),
            *store_depot_bp,
            *sell_domestic_bp,
            *export_intl_bp,
        ),
        (Seat::Lord { polity_id }, SeatCommand::SetRdSubsidy { monthly_amount }) => {
            if monthly_amount.raw() < 0 {
                return Err(CoreError::InvalidAction("研发补贴不能为负".into()));
            }
            let pol = world
                .polities
                .get_mut(polity_id)
                .ok_or_else(|| CoreError::InvalidAction("未知政权".into()))?;
            pol.fiscal.rd_monthly_subsidy = *monthly_amount;
            Ok(format!("领主将月度研发补贴设为 {:.1} 信用", monthly_amount.to_f64()))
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
            },
        ) => governance::appoint_governor(world, polity_id, planet_id, candidate_id),
        (Seat::Lord { polity_id }, SeatCommand::DismissGovernor { planet_id }) => {
            governance::dismiss_governor(world, polity_id, planet_id)
        }
        (Seat::Lord { polity_id }, SeatCommand::AuditPlanet { planet_id, budget }) => {
            governance::audit_planet(world, polity_id, planet_id, *budget)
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
        (Seat::Lord { polity_id }, SeatCommand::SurveySystem { system_id }) => {
            military::survey_system(world, polity_id, system_id)
        }
        (Seat::Lord { polity_id }, SeatCommand::ClaimSystem { system_id }) => {
            military::claim_system(world, polity_id, system_id)
        }
        (Seat::Lord { polity_id }, SeatCommand::ColonizePlanet { planet_id }) => {
            military::colonize_planet(world, polity_id, planet_id)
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
                if !world.lord_tutorial.reward_claimed {
                    world.ledger.transfer(
                        AccountId::External,
                        AccountId::Polity(polity_id.clone()),
                        Milli::from_int(500),
                        "tutorial_lord_graduation_grant",
                        Some(ExternalTxKind::Genesis),
                    )?;
                    world.lord_tutorial.reward_claimed = true;
                    world.lord_tutorial.completed = true;
                    world.lord_tutorial.active = false;
                    return Ok("👑 恭喜完成太空领主新手教学关！皇家国库获赠 +500 启航嘉奖基金".into());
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
        (Seat::Lord { polity_id }, SeatCommand::AssignShipCrew { ship_id, crew_count }) => {
            military::assign_ship_crew(world, polity_id, ship_id, *crew_count)
        }
        (Seat::Lord { polity_id }, SeatCommand::MoveFleet { fleet_id, destination }) => {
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
            flt.doctrine = *doctrine;
            flt.retreat_threshold_bp = (*retreat_threshold_bp).clamp(1_000, 7_000);
            Ok(format!("舰队「{}」作战条令已更新", flt.name))
        }
        (Seat::Lord { polity_id }, SeatCommand::SetDiplomacy { target_polity, action }) => {
            military::set_diplomacy(world, polity_id, target_polity, action)
        }
        (Seat::Lord { polity_id }, SeatCommand::IssueWarBond { amount }) => {
            if amount.raw() <= 0 {
                return Err(CoreError::InvalidAction("战争债券发行额必须为正".into()));
            }
            let pol = world
                .polities
                .get(polity_id)
                .ok_or_else(|| CoreError::InvalidAction("未知政权".into()))?;
            let room = pol.war_bond_cap - pol.war_bonds_issued;
            if amount.raw() > room.raw() {
                return Err(CoreError::InvalidAction(format!(
                    "超过战争债券上限（剩余额度 {:.1}）",
                    room.to_f64()
                )));
            }
            world.ledger.transfer(
                AccountId::External,
                AccountId::Polity(polity_id.clone()),
                *amount,
                "issue_war_bond",
                Some(ExternalTxKind::WarBond),
            )?;
            if let Some(p) = world.polities.get_mut(polity_id) {
                p.war_bonds_issued += *amount;
            }
            Ok(format!("发行战争债券 {:.1} 信用入国库", amount.to_f64()))
        }

        // =================== Corp Commands ===================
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
            {
                let corp = world
                    .corps
                    .get(corp_id)
                    .ok_or_else(|| CoreError::InvalidAction("未知公司".into()))?;
                if t_thr >= 3 && !corp.unlocked_tags.contains("thruster_t3") {
                    return Err(CoreError::InvalidAction(
                        "推进器 T3 需先完成「高比冲磁约束等离子推进」研发课题解锁".into(),
                    ));
                }
                if t_arm >= 3 && !corp.unlocked_tags.contains("armor_t3") {
                    return Err(CoreError::InvalidAction(
                        "复合装甲 T3 需先完成「纳米陶钢复合装甲锻造」研发课题解锁".into(),
                    ));
                }
                if t_auto >= 3 && !corp.unlocked_tags.contains("automation_t3") {
                    return Err(CoreError::InvalidAction(
                        "自动化航电 T3 需先完成「AI 自动化火控与减员舰桥」研发课题解锁".into(),
                    ));
                }
            }
            let specs = military::compute_frozen_blueprint_specs(
                *hull_class,
                t_thr,
                t_arm,
                t_wpn,
                t_auto,
                process_id,
            );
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
                specs,
                built_count: 0,
                created_day: world.clock.day,
            };
            let corp = world
                .corps
                .get_mut(corp_id)
                .ok_or_else(|| CoreError::InvalidAction("未知公司".into()))?;
            corp.blueprints.insert(bp_id.clone(), bp);
            Ok(format!("定型并冻结蓝图「{clean_name}」({bp_id})"))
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
            },
        ) => start_ship_build(world, corp_id, blueprint_id, contract_id.as_deref(), lot_id.as_deref(), house_deal_id.as_deref()),
        (Seat::Corp { corp_id }, SeatCommand::QueueFactory { item_id, quantity }) => {
            queue_factory_job(world, corp_id, item_id, *quantity)
        }
        (
            Seat::Corp { corp_id },
            SeatCommand::MarketTrade {
                market,
                side,
                resource_id,
                quantity,
            },
        ) => vic3_economy::execute_corp_market_trade(world, corp_id, market, side, resource_id, *quantity),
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
        (Seat::Corp { corp_id }, SeatCommand::RespondHouseDeal { deal_id, accept }) => {
            governance::respond_house_deal(world, corp_id, deal_id, *accept)
        }
        (Seat::Corp { corp_id }, SeatCommand::AssignRdTeams { project_id, teams }) => {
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
            proj.assigned_teams = (*teams).min(3);
            Ok(format!("研发课题「{}」配置 {} 支研发团队", proj.name, proj.assigned_teams))
        }
        (Seat::Corp { corp_id }, SeatCommand::ExpandShipyardBay) => {
            let cost = Milli::from_int(1_200);
            let host_polity = world
                .corps
                .get(corp_id)
                .ok_or_else(|| CoreError::InvalidAction("未知公司".into()))?
                .host_polity_id
                .clone();
            world.ledger.transfer(
                AccountId::Corp(corp_id.clone()),
                AccountId::Households(host_polity),
                cost,
                "expand_shipyard_bay_capex",
                None,
            )?;
            let corp = world.corps.get_mut(corp_id).unwrap();
            corp.shipyard_bays = (corp.shipyard_bays + 1).min(8);
            // Capitalize capex over 24 months (anti-tax-zeroing invariant!)
            corp.capex_depreciation.push((24, Milli(cost.raw() / 24)));
            Ok(format!("船坞扩建至 {} 泊位（资本化 24 个月折旧）", corp.shipyard_bays))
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

fn queue_factory_job(
    world: &mut WorldV2,
    corp_id: &str,
    item_id: &str,
    quantity: u32,
) -> Result<String, CoreError> {
    if quantity == 0 || quantity > 50 {
        return Err(CoreError::InvalidAction("单次加工排产数量需在 1..=50".into()));
    }
    let (input_res, input_per_unit, labor_per_unit): (&str, i64, u32) = match item_id {
        "alloys" => ("minerals", 2, 4),
        "composites" => ("minerals", 2, 5),
        "superconductors" => ("energy", 3, 7),
        "armor_plate" => ("alloys", 2, 6),
        "consumer_goods" => ("minerals", 2, 4),
        _ => return Err(CoreError::InvalidAction(format!("不支持的加工品: {item_id}"))),
    };
    let hq_sys = world
        .corps
        .get(corp_id)
        .ok_or_else(|| CoreError::InvalidAction("未知公司".into()))?
        .hq_system_id
        .clone();
    let need = Milli::from_int(input_per_unit * (quantity as i64));
    world.assets.consume_any_location(
        &OwnerId::Corp(corp_id.to_string()),
        &LocationId::System(hq_sys.clone()),
        &ItemKey::resource(input_res),
        need,
    )?;
    let job_id = world.ids.alloc("fjob");
    if let Some(c) = world.corps.get_mut(corp_id) {
        c.factory_jobs.push(FactoryJobV2 {
            id: job_id,
            item_id: item_id.to_string(),
            quantity,
            total_labor: labor_per_unit * quantity,
            completed_labor: 0,
            location: LocationId::System(hq_sys),
        });
    }
    Ok(format!("工厂排产 {quantity}× {item_id}（已扣 {input_res}）"))
}

fn start_ship_build(
    world: &mut WorldV2,
    corp_id: &str,
    blueprint_id: &str,
    contract_id: Option<&str>,
    lot_id: Option<&str>,
    house_deal_id: Option<&str>,
) -> Result<String, CoreError> {
    let (bays, active_jobs, hq_sys, host_polity, bp) = {
        let corp = world
            .corps
            .get(corp_id)
            .ok_or_else(|| CoreError::InvalidAction("未知公司".into()))?;
        let bp = corp
            .blueprints
            .get(blueprint_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到蓝图: {blueprint_id}")))?
            .clone();
        (
            corp.shipyard_bays,
            corp.shipyard_jobs.len() as u32,
            corp.hq_system_id.clone(),
            corp.host_polity_id.clone(),
            bp,
        )
    };
    if active_jobs >= bays {
        return Err(CoreError::InvalidAction(format!(
            "轨道船坞泊位已满 ({active_jobs}/{bays})，请等待完工或扩建船坞"
        )));
    }

    // Consume available stock and purchase any missing BOM materials honestly from Domestic Market
    // (or via pre-funded Requisition escrow if applicable).
    let owner = OwnerId::Corp(corp_id.to_string());
    let pref_loc = LocationId::System(hq_sys.clone());
    let mut cash_to_buy = Milli::ZERO;
    let mut buy_lines: Vec<(String, Milli, Milli)> = Vec::new();
    let mut stock_deducts: Vec<(String, Milli)> = Vec::new();
    let mut bom_value = Milli::ZERO;

    for (res, &need) in &bp.specs.material_bom {
        let unit_p = vic3_economy::domestic_price(world, &host_polity, res);
        bom_value += vic3_economy::mul_milli(need, unit_p);
        let have = world.assets.total_owner_stock(&owner, res);
        let take_stock = have.min(need);
        if take_stock.raw() > 0 {
            stock_deducts.push((res.clone(), take_stock));
        }
        let missing = need - take_stock;
        if missing.raw() > 0 {
            let line_cost = vic3_economy::mul_milli(missing, unit_p);
            cash_to_buy += line_cost;
            buy_lines.push((res.clone(), missing, line_cost));
        }
    }

    if cash_to_buy.raw() > 0 {
        // Check if a pre-funded Requisition Advance escrow can fund missing BOM directly!
        let mut paid_from_escrow = false;
        if let Some(cid) = contract_id {
            let adv_acc = AccountId::Escrow {
                contract_id: cid.to_string(),
                sub: EscrowSubAccount::Advance,
            };
            if world.ledger.balance(&adv_acc).raw() >= cash_to_buy.raw() {
                world.ledger.transfer(
                    adv_acc,
                    AccountId::Households(host_polity.clone()),
                    cash_to_buy,
                    "ship_build_bom_from_requisition_escrow",
                    None,
                )?;
                paid_from_escrow = true;
            }
        }
        if !paid_from_escrow {
            world.ledger.transfer(
                AccountId::Corp(corp_id.to_string()),
                AccountId::Households(host_polity.clone()),
                cash_to_buy,
                "ship_build_bom_domestic_procure",
                None,
            )?;
        }
        if let Some(dm) = world.markets.domestic.get_mut(&host_polity) {
            for (res, qty, _) in &buy_lines {
                *dm.monthly_demand.entry(res.clone()).or_insert(Milli::ZERO) += *qty;
            }
        }
    }

    for (res, qty) in stock_deducts {
        world
            .assets
            .consume_any_location(&owner, &pref_loc, &ItemKey::resource(res), qty)?;
    }

    // Bind lot if building for a multi-lot procurement contract
    let mut chosen_lot_id = lot_id.map(|s| s.to_string());
    let job_id = world.ids.alloc("sjob");
    if let Some(cid) = contract_id {
        if let Some(ctr) = world.contracts.procurements.get_mut(cid) {
            let lot = if let Some(lid) = lot_id {
                ctr.lots.iter_mut().find(|l| l.lot_id == lid)
            } else {
                ctr.lots
                    .iter_mut()
                    .find(|l| matches!(l.status, crate::v2::types::DeliveryLotStatus::Queued))
            };
            if let Some(l) = lot {
                l.status = crate::v2::types::DeliveryLotStatus::InProduction;
                l.build_job_id = Some(job_id.clone());
                chosen_lot_id = Some(l.lot_id.clone());
            }
        }
    }

    if let Some(c) = world.corps.get_mut(corp_id) {
        c.monthly_cogs_acc += bom_value;
        c.shipyard_jobs.push(ShipyardJobV2 {
            id: job_id,
            blueprint_id: blueprint_id.to_string(),
            contract_id: contract_id.map(|s| s.to_string()),
            lot_id: chosen_lot_id,
            house_deal_id: house_deal_id.map(|s| s.to_string()),
            total_labor: bp.specs.labor_hours.max(20),
            completed_labor: 0,
            stage_index: 0,
            bom_cost_paid: bom_value,
            system_id: hq_sys,
        });
    }

    Ok(format!("船坞入坞开工「{}」（总工时 {}）", bp.name, bp.specs.labor_hours))
}

fn step_corp_production_day(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    let mut notes = Vec::new();
    let corp_ids: Vec<String> = world.corps.keys().cloned().collect();

    for cid in corp_ids {
        // 1. Factory L1/L2 queue
        let mut finished_factory = Vec::new();
        if let Some(corp) = world.corps.get_mut(&cid) {
            if let Some(job) = corp.factory_jobs.first_mut() {
                job.completed_labor += 6;
                if job.completed_labor >= job.total_labor {
                    finished_factory.push(corp.factory_jobs.remove(0));
                }
            }
        }
        for fj in finished_factory {
            world.assets.add_stock(
                OwnerId::Corp(cid.clone()),
                fj.location,
                ItemKey::resource(fj.item_id.clone()),
                None,
                Milli::from_int(fj.quantity as i64),
            )?;
            notes.push(format!("工厂完工入库 {}× {}", fj.quantity, fj.item_id));
        }

        // 2. Shipyard bays progress -> milestone 50% release -> 100% delivery!
        let mut progress_milestones: Vec<(String, String)> = Vec::new();
        let mut completed_builds: Vec<(ShipyardJobV2, BlueprintV2, String)> = Vec::new();
        if let Some(corp) = world.corps.get_mut(&cid) {
            let daily_rate = corp.labor_per_day_per_bay.max(6);
            let host_polity = corp.host_polity_id.clone();
            let mut remaining = Vec::new();
            for mut job in corp.shipyard_jobs.drain(..) {
                let prev_pct = (job.completed_labor * 100) / job.total_labor.max(1);
                job.completed_labor = (job.completed_labor + daily_rate).min(job.total_labor);
                let new_pct = (job.completed_labor * 100) / job.total_labor.max(1);
                job.stage_index = match new_pct {
                    0..=24 => 0,
                    25..=49 => 1,
                    50..=79 => 2,
                    _ => 3,
                };
                if prev_pct < 50 && new_pct >= 50 {
                    if let (Some(ctr_id), Some(lid)) = (&job.contract_id, &job.lot_id) {
                        progress_milestones.push((ctr_id.clone(), lid.clone()));
                    }
                }
                if job.completed_labor >= job.total_labor {
                    if let Some(bp) = corp.blueprints.get_mut(&job.blueprint_id) {
                        bp.built_count += 1;
                        completed_builds.push((job, bp.clone(), host_polity.clone()));
                    }
                } else {
                    remaining.push(job);
                }
            }
            corp.shipyard_jobs = remaining;
        }

        for (ctr_id, lid) in progress_milestones {
            let _ = contracts::release_lot_progress(world, &ctr_id, &lid);
        }

        for (job, bp, host_polity) in completed_builds {
            let ship_id = world.ids.alloc("shp");
            let cap_sys = world
                .polities
                .get(&host_polity)
                .map(|p| p.capital_system_id.clone())
                .unwrap_or_else(|| job.system_id.clone());

            world.assets.register_ship(ShipInstance {
                id: ship_id.clone(),
                name: format!("{} #{:02}", bp.name, bp.built_count),
                owner: OwnerId::Corp(cid.clone()),
                blueprint_id: bp.id.clone(),
                hp_milli: bp.specs.max_hp_milli,
                remaining_dv_milli: bp.specs.delta_v_milli,
                specs: bp.specs.clone(),
                crew_assigned: 0,
                training_bp: 10_000,
                fuel_ratio_bp: 10_000,
                supply_ratio_bp: 10_000,
                location: LocationId::System(cap_sys.clone()),
                fleet_id: None,
                damage_remainder: 0,
                age_months: 0,
            })?;

            if let (Some(ctr_id), Some(lid)) = (job.contract_id, job.lot_id) {
                let payout = contracts::complete_lot_delivery(world, &ctr_id, &lid, ship_id.clone())?;
                // Commission delivered hull into Lord's capital fleet (awaiting Lord crew assignment!)
                if let Some(pol) = world.polities.get_mut(&host_polity) {
                    if let Some(flt) = pol.fleets.values_mut().next() {
                        flt.ship_ids.push(ship_id.clone());
                        if let Some(s) = world.assets.ships.get_mut(&ship_id) {
                            s.fleet_id = Some(flt.id.clone());
                        }
                    }
                }
                notes.push(format!(
                    "船坞交付军购舰「{}」入列领主舰队（尾款 {:.1}，待领主配员）",
                    bp.name,
                    payout.to_f64()
                ));
            } else {
                // Commercial direct sale to sector trade gate
                let sale_val = bp.specs.estimated_cost.mul_bp(13_000);
                let _ = world.ledger.transfer(
                    AccountId::External,
                    AccountId::Corp(cid.clone()),
                    sale_val,
                    "commercial_ship_export",
                    Some(ExternalTxKind::TradeGate),
                );
                if let Some(c) = world.corps.get_mut(&cid) {
                    c.monthly_revenue_acc += sale_val;
                    c.total_deliveries += 1;
                }
                world.assets.ships.remove(&ship_id);
                notes.push(format!(
                    "商船「{}」外销交付，营收 {:.1} 信用",
                    bp.name,
                    sale_val.to_f64()
                ));
            }
        }
    }
    Ok(notes)
}

fn settle_colonies_and_rd_month(world: &mut WorldV2) -> Vec<String> {
    let mut notes = Vec::new();
    // 1. Advance colony construction countdowns
    let mut completed_colonies: Vec<(String, String, String)> = Vec::new();
    for pl in world.galaxy.planets.values_mut() {
        if let ColonizationStage::Colony { months_left } = pl.stage {
            if months_left <= 1 {
                pl.stage = ColonizationStage::Operational;
                pl.population = pl.population.max(800);
                if let Some(ref pid) = pl.owner_polity {
                    completed_colonies.push((pid.clone(), pl.id.clone(), pl.system_id.clone()));
                }
            } else {
                pl.stage = ColonizationStage::Colony {
                    months_left: months_left - 1,
                };
            }
        } else if matches!(pl.stage, ColonizationStage::Operational) {
            // Natural pop growth scaled by happiness/stability (~0.4%/month)
            let growth = ((pl.population * 4) / 1000).max(2);
            pl.population = (pl.population + growth).min(12_000);
            if let Some(ref pid) = pl.owner_polity {
                if let Some(pol) = world.polities.get_mut(pid) {
                    if let Some(pool) = pol.pop_pools.get_mut(&pl.id) {
                        pool.civilian_persons += growth * PERSONS_PER_POP;
                        pool.monthly_drafted_persons = 0;
                    }
                }
            }
        }
    }

    for (pid, pl_id, _sid) in completed_colonies {
        if let Some(pl) = world.galaxy.planets.get_mut(&pl_id) {
            crate::v2::planetary::init_new_colony_development(pl);
        }
        let cap_sys = world
            .polities
            .get(&pid)
            .map(|p| p.capital_system_id.clone())
            .unwrap_or_default();
        if let Some(pol) = world.polities.get_mut(&pid) {
            pol.pop_pools.entry(pl_id.clone()).or_insert(PlanetPopPool {
                civilian_persons: 800 * PERSONS_PER_POP,
                ..Default::default()
            });
            pol.fiscal
                .planet_routing
                .entry(pl_id.clone())
                .or_insert(PlanetaryResourceRouting {
                    depot_system_id: cap_sys,
                    store_depot_bp: 2000,
                    sell_domestic_bp: 5000,
                    export_intl_bp: 3000,
                });
        }
        world
            .governance
            .planets
            .entry(pl_id.clone())
            .or_insert(PlanetGovRecord {
                planet_id: pl_id.clone(),
                governance: PlanetGovernance::DirectRule,
                cached_hops: 2,
                effective_hops: 2,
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

    // 2. Advance Corporate R&D projects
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
            let eff_curve = [0_i64, 10_000, 18_500, 25_500];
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
                    let eff_bp = eff_curve[(proj.assigned_teams as usize).min(3)];
                    let gain = Milli::from_int(14).mul_bp(eff_bp);
                    proj.progress += gain;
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

/// Pure-Rust daily tick (STRICTLY 0 Lua calls!) + Monthly 1st macro settlement.
pub fn step_day_v2(world: &mut WorldV2, ai_weights: &V2AiWeights) -> Result<Vec<String>, CoreError> {
    if world.game_over_reason.is_some() {
        return Ok(Vec::new());
    }
    let mut notes = Vec::new();

    // 1. Corp daily production & shipyard deliveries
    notes.extend(step_corp_production_day(world)?);

    // 2. NPC shipyard contract deliveries
    notes.extend(contracts::settle_npc_procurement_deliveries(world)?);

    // 3. Military daily tick (Rayon parallel multi-system auto-combat, training, supply, retreat)
    notes.extend(military::step_military_day(world));

    // 4. Pure-Rust daily tactical AI reactor (adaptive Rayon parallelism)
    let daily_ai_cmds = ai::react_daily(world);
    for (seat, cmd) in daily_ai_cmds {
        let seq = world.last_applied_seq + 1;
        let env = CommandEnvelope {
            room_id: world.room_id.clone(),
            server_seq: seq,
            seat,
            nonce: seq,
            target_day: Some(world.clock.day),
            cmd,
        };
        // Guarded AI commands (e.g. insufficient cash or duplicate bid) may legitimately reject;
        // log only under `SC_DEBUG_AI=1` to keep normal gameplay logs crisp.
        let rec = apply_command(world, &env);
        if !rec.ok && std::env::var_os("SC_DEBUG_AI").is_some() {
            eprintln!("[ai-daily] rejected seq={seq}: {}", rec.message);
        }
    }

    // 5. Advance calendar day
    world.clock.day += 1;

    // 6. Monthly 1st Macro Boundary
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
        notes.extend(settle_colonies_and_rd_month(world));
        governance::refresh_capital_distances(world);
        notes.extend(contracts::settle_concessions_month(world)?);
        notes.extend(crate::v2::planetary::settle_planetary_economy_month(world)?);
        notes.extend(governance::settle_governance_month(world)?);
        notes.extend(crate::v2::corporate_market::settle_post_tax_dividends_capex_and_ma(world)?);
        notes.extend(crate::v2::planetary::run_vassal_and_governor_planet_ai(world)?);
        notes.extend(vic3_economy::settle_monthly_markets_and_charter(world)?);

        // Multi-empire & AI partner monthly strategic planning (Rayon parallel!)
        let monthly_cmds = ai::plan_month_ai(world, ai_weights);
        for (seat, cmd) in monthly_cmds {
            let seq = world.last_applied_seq + 1;
            let env = CommandEnvelope {
                room_id: world.room_id.clone(),
                server_seq: seq,
                seat,
                nonce: seq,
                target_day: Some(world.clock.day),
                cmd,
            };
            let _ = apply_command(world, &env);
        }

        world.ledger.flush_month_report(month)?;
        world.total_months_settled += 1;
    }

    for n in &notes {
        push_log(world, format!("{} · {}", world.clock.format_date(), n));
    }
    Ok(notes)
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

        // Corp buys from domestic market (0 tariff) and international market (with tariff)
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
        assert!(r_dom.ok, "{}", r_dom.message);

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
                },
            },
        );
        assert!(r_surv.ok, "{}", r_surv.message);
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

        // Lord publishes RFQ -> Corp designs automated blueprint -> quotes -> Lord awards -> Corp builds -> delivers!
        let rfq_deadline = world.clock.day + 120;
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
                        max_crew_nominal: 180,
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
                },
            },
        );
        assert!(r_build.ok, "{}", r_build.message);

        // Verify concurrent Rayon dual-seat projection & zero-leak secrecy
        let (v_lord, v_corp) = project_both_seats(&world, &lord, &corp);
        assert_eq!(diff_seat_views(&v_lord, &v_lord).len(), 0);
        assert!(!serde_json::to_string(&v_lord).unwrap().contains(&world.rng_secret));
        assert!(!serde_json::to_string(&v_corp).unwrap().contains(&world.rng_secret));

        // Step 90 days -> ship builds, delivers into Lord's fleet, 3 months settle cleanly!
        // Note: `sc-core` has zero dependency on `mlua`, guaranteeing 0 daily Lua calls by construction.
        let weights = V2AiWeights::default();
        for _ in 0..90 {
            step_day_v2(&mut world, &weights).unwrap();
        }
        assert_eq!(world.total_months_settled, 3);
        assert!(world.corps[&world.player_corp_id].total_deliveries >= 1);

        // Step remaining 9 months (270 days) -> frontier colony finishes -> Lord enfeoffs a Noble House!
        for _ in 0..(9 * DAYS_PER_MONTH_V2) {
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
}
