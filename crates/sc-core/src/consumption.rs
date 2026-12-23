//! Five-Layer Consumption-Side Economy, Independent Polity Fiscal Treasuries,
//! Semi-Open Monetary System (2A), Commercial Fleet Aging/Scrap Flywheel (1A),
//! Cross-Sector Trade Gate Relief Valve, Daily `DemandLedger`, and Traceable 3A Order Origins.
//!
//! Monetary design invariant:
//! - `trade` (贸易信用) is the sole sector-wide settlement currency.
//! - `energy` (能量) is strictly a physical tradable industrial resource (never a currency),
//!   consumed by planetary populations, fleets, and megaprojects so energy companies earn `trade`
//!   purely by selling power on the market.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use sc_data::GameRules;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::hooks::CoreError;
use crate::milli::Milli;
use crate::rng::DeterministicRng;
use crate::ship_company::material_label;
use crate::state::{PendingOrder, WorldState, DAYS_PER_MONTH};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PolityTreasury {
    pub polity_id: String,
    pub polity_name: String,
    #[serde(default)]
    pub faction_id: Option<String>,
    pub capital_system: String,
    pub kind: String,
    /// Independent fiscal treasury denominated in unified `trade` credits.
    pub treasury: f64,
    pub monthly_tax_revenue: f64,
    pub monthly_civil_spend: f64,
    pub monthly_military_spend: f64,
    pub monthly_bond_service: f64,
    /// Treasury / total monthly spend (healthy fiscal band: 3–12 months).
    pub reserve_months: f64,
    pub war_bonds_issued: f64,
    pub war_bond_cap: f64,
    /// Purchasing power multiplier applied to this polity's contract pricing & procurement pace.
    pub purchasing_power_mult: f64,
    /// Fraction (0..100%) of civilian budget crowded out by wartime defense spending & bond service.
    pub crowding_out_pct: f64,
    pub active_warships: u32,
    pub target_warships: u32,
    pub monthly_attrition_losses: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommercialVessel {
    pub id: String,
    pub name: String,
    /// "mining" | "transport"
    pub role: String,
    pub owner_polity_id: String,
    pub owner_name: String,
    pub origin_system: String,
    pub dest_system: String,
    pub route_hops: u32,
    pub age_months: u32,
    pub mileage_ly: f64,
    pub process_id: String,
    pub reliability: f64,
    pub base_maintenance_trade: f64,
    pub monthly_maintenance_trade: f64,
    pub scrap_threshold_trade: f64,
    /// "active" | "aging" | "retiring"
    pub status: String,
    #[serde(default)]
    pub built_by_player: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SectorMegaproject {
    pub id: String,
    pub name: String,
    /// "orbital_defense" | "mining_port" | "stargate" | "colony"
    pub kind: String,
    pub system_id: String,
    pub sponsor_polity_id: String,
    pub sponsor_name: String,
    pub duration_months: u32,
    pub months_completed: u32,
    pub budget_total: f64,
    pub budget_spent: f64,
    pub monthly_material_draw: BTreeMap<String, f64>,
    pub ship_role_needed: String,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TradeGateActionLog {
    pub date: String,
    pub material_id: String,
    pub material_name: String,
    /// "floor_buy" (< 0.70x) | "ceil_release" (> 1.65x)
    pub action: String,
    pub price_ratio: f64,
    pub volume: f64,
    pub trade_flow: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TradeGateState {
    pub floor_mult: f64,
    pub ceil_mult: f64,
    pub capacity_mult: f64,
    /// "silent" | "floor_support" | "ceiling_release" | "dual_active"
    pub last_status: String,
    pub total_floor_interventions: u32,
    pub total_ceil_interventions: u32,
    pub cumulative_trade_injected: f64,
    pub cumulative_trade_drained: f64,
    pub recent_logs: Vec<TradeGateActionLog>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MonetaryMetrics {
    pub minted_tax_base: f64,
    pub minted_war_bonds: f64,
    pub minted_gate_exports: f64,
    pub sunk_upkeep_consumption: f64,
    pub sunk_bond_service: f64,
    pub sunk_gate_imports: f64,
    pub net_monetary_delta: f64,
    pub total_polity_treasuries: f64,
    pub total_sector_liquidity: f64,
    /// "稳态均衡" | "温和扩张" | "偏紧收缩"
    pub monetary_health: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PlanetaryConsumptionSnapshot {
    pub total_sector_pop: u64,
    pub monthly_l0_draw: BTreeMap<String, f64>,
    pub monthly_l1_draw: BTreeMap<String, f64>,
    pub monthly_l2_parts_draw: BTreeMap<String, u32>,
    pub monthly_defense_draw: BTreeMap<String, f64>,
    pub monthly_commercial_parts_draw: u32,
    pub monthly_megaproject_draw: BTreeMap<String, f64>,
}

/// Pure-Rust daily physical activity accumulator flushed into monthly market & traceable 3A contracts.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DemandLedger {
    pub days_accumulated: u32,
    pub daily_pop_draw: BTreeMap<String, f64>,
    pub daily_defense_draw: BTreeMap<String, f64>,
    pub daily_megaproject_draw: BTreeMap<String, f64>,
    pub daily_commercial_mileage_ly: f64,
    pub daily_fleet_wear_parts: f64,
    pub daily_naval_skirmish_wear: f64,
    pub daily_warship_losses: u32,
    pub system_material_pressure: BTreeMap<String, BTreeMap<String, f64>>,
}

/// Traceable spot demand posted by a specific star system & polity (player can fulfill directly!).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemBuyOrder {
    pub id: String,
    pub system_id: String,
    pub system_name: String,
    pub polity_id: String,
    pub polity_name: String,
    /// "planetary_pop" | "defense_upkeep" | "commercial_maint" | "megaproject"
    pub consumer_layer: String,
    /// "layer0" | "layer1" | "layer2"
    pub item_kind: String,
    pub item_id: String,
    pub item_label: String,
    pub quantity: u32,
    pub unit_price: f64,
    pub reason: String,
    pub expires_on_month: u32,
}

/// Pending physical L3 ship replacement/expansion gap waiting to become a traceable ShipContract.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingShipGap {
    pub role: String,
    pub faction_id: String,
    pub polity_id: String,
    /// "commercial_replacement" | "naval_attrition" | "megaproject" | "pop_logistics"
    pub source_layer: String,
    pub origin_system: String,
    pub dest_system: String,
    pub route_hops: u32,
    pub piracy_threat: f64,
    pub urgency: f64,
    pub reason: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SectorMacroEconomy {
    pub polities: Vec<PolityTreasury>,
    pub commercial_fleets: Vec<CommercialVessel>,
    pub megaprojects: Vec<SectorMegaproject>,
    pub trade_gate: TradeGateState,
    pub monetary: MonetaryMetrics,
    pub consumption: PlanetaryConsumptionSnapshot,
    pub demand_ledger: DemandLedger,
    pub system_buy_orders: Vec<SystemBuyOrder>,
    pub pending_ship_gaps: Vec<PendingShipGap>,
    pub total_commercial_scrapped: u32,
    pub total_warships_lost: u32,
    pub total_megaprojects_completed: u32,
    pub contracts_physical_total: u32,
    pub contracts_event_total: u32,
    pub seq: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MacroEconomySummary {
    pub total_polity_treasuries: f64,
    pub total_war_bonds: f64,
    pub avg_reserve_months: f64,
    pub total_commercial_scrapped: u32,
    pub total_warships_lost: u32,
    pub total_megaprojects_completed: u32,
    pub trade_gate_floor_hits: u32,
    pub trade_gate_ceil_hits: u32,
    pub trade_gate_status: String,
    pub contracts_physical_total: u32,
    pub contracts_event_total: u32,
    pub physical_contract_ratio: f64,
    pub monetary_health: String,
    pub net_monetary_delta: f64,
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// Shortest hyperlane hop count between two star systems via BFS (used to derive real Δv specs).
pub fn route_hop_distance(rules: &GameRules, from: &str, to: &str) -> u32 {
    if from == to {
        return 1;
    }
    let mut visited = BTreeSet::new();
    let mut queue = VecDeque::new();
    visited.insert(from.to_string());
    queue.push_back((from.to_string(), 0_u32));

    while let Some((cur, d)) = queue.pop_front() {
        if let Some(sys) = rules.system(&cur) {
            for nb in &sys.neighbors {
                if nb == to {
                    return (d + 1).max(1);
                }
                if visited.insert(nb.clone()) {
                    queue.push_back((nb.clone(), d + 1));
                }
            }
        }
    }
    2
}

/// Compute nonlinear Scheme 1A maintenance cost: rises steeply with vessel age and low reliability.
pub fn compute_vessel_maintenance(base: f64, age_months: u32, reliability: f64) -> f64 {
    let age_factor = 1.0 + (f64::from(age_months) / 22.0).powf(1.65);
    let rel_penalty = 1.0 + ((92.0 - reliability).max(0.0) / 34.0);
    round2(base * age_factor * rel_penalty)
}

fn system_pop_estimate(sys_id: &str, is_capital: bool) -> u64 {
    match sys_id {
        "home" => 2400,
        "belt" | "meridian_gate" | "bastion_prime" => 3600,
        "aurelia_core" | "krieg_throne" | "rok_grinder" => 2800,
        _ if is_capital => 3000,
        _ => 1150,
    }
}

fn next_megaproject_template(
    seq: u64,
    war: f64,
    rules: &GameRules,
) -> (String, String, String, String, String, u32, f64, BTreeMap<String, f64>, String) {
    // (name, kind, system_id, sponsor_polity_id, sponsor_name, duration_months, budget, monthly_draw, ship_role)
    let templates: &[(&str, &str, &str, &str, u32, f64, &str)] = if war >= 0.6 {
        &[
            ("卡迪亚轨道星堡防线二期", "orbital_defense", "bastion_prime", "sector_navy", 24, 2400.0, "warship"),
            ("灰烬边境重装补给要塞", "orbital_defense", "rim", "sector_navy", 18, 1850.0, "warship"),
            ("黄铁深空装甲矿港扩建", "mining_port", "pyrite_reach", "mining_guild", 20, 1700.0, "mining"),
            ("子午星门战备护航枢纽", "stargate", "meridian_gate", "transit_consortium", 28, 2200.0, "transport"),
            ("余烬陶钢精炼穹顶", "colony", "cinder_rift", "mining_guild", 22, 1900.0, "mining"),
        ]
    } else {
        &[
            ("子午星门超空间中继扩建", "stargate", "meridian_gate", "transit_consortium", 24, 2100.0, "transport"),
            ("黄铁深空巨型矿港", "mining_port", "pyrite_reach", "mining_guild", 18, 1650.0, "mining"),
            ("静湾殖民轨道生态穹顶", "colony", "haven", "transit_consortium", 30, 2550.0, "transport"),
            ("卡迪亚常规边防星哨升级", "orbital_defense", "bastion_prime", "sector_navy", 20, 1750.0, "warship"),
            ("圣光星炬导航信标阵列", "stargate", "silk_nebula", "transit_consortium", 16, 1450.0, "transport"),
        ]
    };
    let idx = (seq as usize) % templates.len();
    let (name, kind, sys_id, pol_id, dur, budget, role) = templates[idx];
    let pol_name = rules
        .star_polities
        .iter()
        .find(|p| p.id == pol_id)
        .map(|p| p.short_name.clone())
        .unwrap_or_else(|| pol_id.to_string());
    let draw = match kind {
        "orbital_defense" => BTreeMap::from([
            ("alloys".into(), 10.0),
            ("armor_plate".into(), 7.0),
            ("energy".into(), 14.0),
            ("superconductors".into(), 4.0),
        ]),
        "mining_port" => BTreeMap::from([
            ("minerals".into(), 16.0),
            ("alloys".into(), 6.0),
            ("composites".into(), 6.0),
            ("energy".into(), 12.0),
        ]),
        "stargate" => BTreeMap::from([
            ("superconductors".into(), 7.0),
            ("composites".into(), 6.0),
            ("alloys".into(), 7.0),
            ("energy".into(), 18.0),
        ]),
        _ => BTreeMap::from([
            ("food".into(), 10.0),
            ("consumer_goods".into(), 8.0),
            ("composites".into(), 7.0),
            ("energy".into(), 12.0),
        ]),
    };
    (
        name.to_string(),
        kind.to_string(),
        sys_id.to_string(),
        pol_id.to_string(),
        pol_name,
        dur,
        budget,
        draw,
        role.to_string(),
    )
}

/// Seed Turn-0 Five-Layer Consumption, Independent Polity Treasuries, Commercial Fleet Registry,
/// Megaprojects, and initial traceable System Buy Orders.
pub fn initial_macro_economy(
    rules: &GameRules,
    world_pack_id: &str,
    prices: &BTreeMap<String, f64>,
    seed: &str,
) -> SectorMacroEconomy {
    let pack = rules
        .world_pack(world_pack_id)
        .unwrap_or(&rules.world_packs[0]);
    let prof = &pack.consumption_profile;
    let war = pack.war_intensity;

    let mut macro_eco = SectorMacroEconomy::default();
    let mut rng = DeterministicRng::from_label(seed, "init_macro_economy");

    // 1. Initialize Independent Fiscal Treasuries for every non-player polity in star_polities.json
    for pol in &rules.star_polities {
        if pol.id == "player_core" {
            continue;
        }
        let owned_cnt = rules
            .systems
            .iter()
            .filter(|s| s.owner_id == pol.id)
            .count()
            .max(1) as f64;
        let (base_tax, base_civ, base_mil, target_warships, bond_cap) = match pol.id.as_str() {
            "mining_guild" => (560.0, 390.0, 120.0, 6_u32, 1200.0),
            "transit_consortium" => (640.0, 460.0, 110.0, 5_u32, 1300.0),
            "sector_navy" => (520.0, 190.0, 340.0, 12_u32, 2600.0),
            "aeldari_craftworld" => (430.0, 290.0, 115.0, 6_u32, 900.0),
            "chaos_warband" => (410.0, 160.0, 270.0, 10_u32, 1600.0),
            _ => (380.0, 170.0, 220.0, 9_u32, 1100.0),
        };
        let tax = round2(base_tax * (0.78 + owned_cnt * 0.08));
        let civ = round2(base_civ * (0.65 + prof.civilian_share * 0.55));
        let mil = round2(base_mil * (0.65 + prof.military_share * 0.70));
        let monthly_spend = (civ + mil).max(80.0);
        // Start every polity cleanly inside the 3–12 month fiscal reserve target (~6.5 months)
        let init_treasury = round2(monthly_spend * (5.8 + f64::from(rng.randrange(20)) * 0.1));
        macro_eco.polities.push(PolityTreasury {
            polity_id: pol.id.clone(),
            polity_name: pol.short_name.clone(),
            faction_id: pol.faction_id.clone(),
            capital_system: pol.capital_system.clone(),
            kind: pol.kind.clone(),
            treasury: init_treasury,
            monthly_tax_revenue: tax,
            monthly_civil_spend: civ,
            monthly_military_spend: mil,
            monthly_bond_service: 0.0,
            reserve_months: round2(init_treasury / monthly_spend),
            war_bonds_issued: if war >= 0.6 && pol.id == "sector_navy" { 420.0 } else { 0.0 },
            war_bond_cap: bond_cap,
            purchasing_power_mult: if pol.id == "sector_navy" {
                round2(0.95 + war * 0.25)
            } else {
                round2(1.08 - war * 0.18)
            },
            crowding_out_pct: round2((war * 28.0).min(40.0)),
            active_warships: target_warships,
            target_warships,
            monthly_attrition_losses: 0,
        });
    }

    // 2. Seed Commercial Fleet Registry (Layer 3 — Scheme 1A staggered ages & process reliabilities)
    let fleet_seeds: &[(&str, &str, &str, &str, &str, &str, u32, f64)] = &[
        ("深掘者-01", "mining", "mining_guild", "belt", "home", "proc_budget_cast", 24, 71.0),
        ("赤铁星带-02", "mining", "mining_guild", "pyrite_reach", "belt", "proc_standard", 16, 81.0),
        ("陶钢钻探-03", "mining", "mining_guild", "cinder_rift", "relay", "proc_budget_cast", 20, 72.0),
        ("机械采掘-04", "mining", "mining_guild", "belt", "cinder_rift", "proc_standard", 9, 83.0),
        ("外环矿驳-05", "mining", "mining_guild", "pyrite_reach", "home", "proc_budget_cast", 28, 70.0),
        ("精金矿船-06", "mining", "mining_guild", "cinder_rift", "home", "proc_precision_light", 12, 90.0),
        ("导航星号-01", "transport", "transit_consortium", "meridian_gate", "home", "proc_budget_cast", 25, 72.0),
        ("星语远洋-02", "transport", "transit_consortium", "meridian_gate", "silk_nebula", "proc_standard", 18, 82.0),
        ("子午快运-03", "transport", "transit_consortium", "frontier", "meridian_gate", "proc_budget_cast", 29, 71.0),
        ("圣炬干线-04", "transport", "transit_consortium", "silk_nebula", "haven", "proc_standard", 11, 83.0),
        ("天琴商船-05", "transport", "transit_consortium", "lyra_crossing", "home", "proc_standard", 21, 80.0),
        ("开拓货轮-06", "transport", "transit_consortium", "frontier", "relay", "proc_budget_cast", 15, 73.0),
        ("圣港冷链-07", "transport", "transit_consortium", "haven", "bastion_prime", "proc_precision_light", 10, 91.0),
        ("星环补给-08", "transport", "transit_consortium", "relay", "bastion_prime", "proc_standard", 23, 80.0),
    ];
    for (name, role, pol_id, orig, dest, proc_id, age, rel) in fleet_seeds {
        macro_eco.seq += 1;
        let hops = route_hop_distance(rules, orig, dest);
        let owner_name = rules
            .star_polities
            .iter()
            .find(|p| p.id == *pol_id)
            .map(|p| p.short_name.clone())
            .unwrap_or_else(|| (*pol_id).to_string());
        let base_m = if *role == "mining" { 13.5 } else { 15.0 };
        let scrap_th = if *role == "mining" { 42.0 } else { 46.0 };
        let cur_m = compute_vessel_maintenance(base_m, *age, *rel);
        let status = if cur_m >= scrap_th * 0.85 {
            "aging"
        } else {
            "active"
        };
        macro_eco.commercial_fleets.push(CommercialVessel {
            id: format!("cv_{}", macro_eco.seq),
            name: (*name).to_string(),
            role: (*role).to_string(),
            owner_polity_id: (*pol_id).to_string(),
            owner_name,
            origin_system: (*orig).to_string(),
            dest_system: (*dest).to_string(),
            route_hops: hops,
            age_months: *age,
            mileage_ly: round2(f64::from(*age) * f64::from(hops) * 14.5),
            process_id: (*proc_id).to_string(),
            reliability: *rel,
            base_maintenance_trade: base_m,
            monthly_maintenance_trade: cur_m,
            scrap_threshold_trade: scrap_th,
            status: status.into(),
            built_by_player: false,
        });
    }

    // 3. Seed 3 concurrent 12–36 month Sector Megaprojects anchored on Star Map systems
    for i in 0..3 {
        macro_eco.seq += 1;
        let (name, kind, sys_id, pol_id, pol_name, dur, budget, draw, role) =
            next_megaproject_template(i, war, rules);
        let completed = (i as u32 * 4 + 2).min(dur.saturating_sub(6));
        macro_eco.megaprojects.push(SectorMegaproject {
            id: format!("mp_{}", macro_eco.seq),
            name,
            kind,
            system_id: sys_id,
            sponsor_polity_id: pol_id,
            sponsor_name: pol_name,
            duration_months: dur,
            months_completed: completed,
            budget_total: budget,
            budget_spent: round2(budget * (f64::from(completed) / f64::from(dur.max(1)))),
            monthly_material_draw: draw,
            ship_role_needed: role,
            status: "construction".into(),
        });
    }

    // 4. Initialize Trade Gate relief valve parameters from active World Pack
    macro_eco.trade_gate = TradeGateState {
        floor_mult: prof.trade_gate_floor_mult,
        ceil_mult: prof.trade_gate_ceil_mult,
        capacity_mult: prof.trade_gate_capacity_mult,
        last_status: "silent".into(),
        ..TradeGateState::default()
    };

    // 5. Compute initial planetary consumption baseline & starter traceable system buy orders
    refresh_consumption_snapshot(&mut macro_eco, rules, world_pack_id);
    refresh_initial_buy_orders(&mut macro_eco, rules, prices, 0);
    refresh_initial_monetary(&mut macro_eco);

    macro_eco
}

fn refresh_consumption_snapshot(
    macro_eco: &mut SectorMacroEconomy,
    rules: &GameRules,
    world_pack_id: &str,
) {
    let pack = rules
        .world_pack(world_pack_id)
        .unwrap_or(&rules.world_packs[0]);
    let prof = &pack.consumption_profile;

    let total_pop: u64 = rules
        .systems
        .iter()
        .map(|s| system_pop_estimate(&s.id, s.is_capital))
        .sum();
    let pop_k = (total_pop as f64) / 1000.0;

    // Layer 1: Planetary Pop & Infrastructure steady baseline
    let l0 = BTreeMap::from([
        ("food".into(), round2(pop_k * 1.15 * (0.85 + prof.civilian_share * 0.25))),
        ("energy".into(), round2(pop_k * 1.45)),
        ("minerals".into(), round2(pop_k * 1.05)),
    ]);
    let l1 = BTreeMap::from([
        ("consumer_goods".into(), round2(pop_k * 0.72 * (0.8 + prof.civilian_share * 0.35))),
        ("composites".into(), round2(pop_k * 0.34)),
    ]);
    let l2 = BTreeMap::from([
        ("reactor_fission@proc_standard".into(), 2_u32),
        ("radiator_fin@proc_standard".into(), 3_u32),
    ]);

    // Layer 2: Military upkeep draw scaled by active warships & war intensity
    let total_warships: u32 = macro_eco.polities.iter().map(|p| p.active_warships).sum();
    let mil_scale = (f64::from(total_warships) / 48.0).max(0.5) * (0.65 + prof.military_share * 0.85);
    let defense = BTreeMap::from([
        ("energy".into(), round2(22.0 * mil_scale)),
        ("alloys".into(), round2(11.0 * mil_scale)),
        ("armor_plate".into(), round2(7.5 * mil_scale)),
        ("superconductors".into(), round2(4.5 * mil_scale)),
    ]);

    // Layer 4: Active megaprojects aggregate draw
    let mut mp_draw: BTreeMap<String, f64> = BTreeMap::new();
    for mp in &macro_eco.megaprojects {
        for (m, &q) in &mp.monthly_material_draw {
            *mp_draw.entry(m.clone()).or_insert(0.0) += q;
        }
    }
    for v in mp_draw.values_mut() {
        *v = round2(*v);
    }

    let comm_parts = macro_eco
        .commercial_fleets
        .iter()
        .map(|v| if v.status == "aging" { 2_u32 } else { 1_u32 })
        .sum::<u32>()
        / 3;

    macro_eco.consumption = PlanetaryConsumptionSnapshot {
        total_sector_pop: total_pop,
        monthly_l0_draw: l0,
        monthly_l1_draw: l1,
        monthly_l2_parts_draw: l2,
        monthly_defense_draw: defense,
        monthly_commercial_parts_draw: comm_parts.max(2),
        monthly_megaproject_draw: mp_draw,
    };
}

fn refresh_initial_monetary(macro_eco: &mut SectorMacroEconomy) {
    let minted_tax: f64 = macro_eco.polities.iter().map(|p| p.monthly_tax_revenue).sum();
    let sunk_upkeep: f64 = macro_eco
        .polities
        .iter()
        .map(|p| p.monthly_civil_spend + p.monthly_military_spend)
        .sum();
    let total_treasuries: f64 = macro_eco.polities.iter().map(|p| p.treasury).sum();
    let net = round2(minted_tax - sunk_upkeep);
    macro_eco.monetary = MonetaryMetrics {
        minted_tax_base: round2(minted_tax),
        minted_war_bonds: 0.0,
        minted_gate_exports: 0.0,
        sunk_upkeep_consumption: round2(sunk_upkeep),
        sunk_bond_service: 0.0,
        sunk_gate_imports: 0.0,
        net_monetary_delta: net,
        total_polity_treasuries: round2(total_treasuries),
        total_sector_liquidity: round2(total_treasuries + 3500.0),
        monetary_health: "稳态均衡".into(),
    };
}

fn refresh_initial_buy_orders(
    macro_eco: &mut SectorMacroEconomy,
    rules: &GameRules,
    prices: &BTreeMap<String, f64>,
    current_month: u32,
) {
    macro_eco.system_buy_orders.clear();
    let seeds = [
        ("belt", "mining_guild", "planetary_pop", "layer0", "energy", 20_u32, "铸造主矿带矿区电站峰值电力采购（以贸易信用结算）"),
        ("bastion_prime", "sector_navy", "defense_upkeep", "layer1", "armor_plate", 6_u32, "卡迪亚要塞战区舰队日常甲板补修采购"),
        ("meridian_gate", "transit_consortium", "megaproject", "layer1", "superconductors", 5_u32, "子午星门超空间中继工程月度超导线圈缺口"),
        ("haven", "transit_consortium", "planetary_pop", "layer1", "composites", 7_u32, "静湾殖民轨道穹顶基建复合材料补货"),
    ];
    for (sys_id, pol_id, layer, kind, item_id, qty, reason) in seeds {
        macro_eco.seq += 1;
        let sys_name = rules
            .system(sys_id)
            .map(|s| s.name.clone())
            .unwrap_or_else(|| sys_id.to_string());
        let pol_name = rules
            .star_polities
            .iter()
            .find(|p| p.id == pol_id)
            .map(|p| p.short_name.clone())
            .unwrap_or_else(|| pol_id.to_string());
        let base_p = prices.get(item_id).copied().unwrap_or(6.0);
        macro_eco.system_buy_orders.push(SystemBuyOrder {
            id: format!("sbo_{}", macro_eco.seq),
            system_id: sys_id.into(),
            system_name: sys_name,
            polity_id: pol_id.into(),
            polity_name: pol_name,
            consumer_layer: layer.into(),
            item_kind: kind.into(),
            item_id: item_id.into(),
            item_label: material_label(rules, item_id),
            quantity: qty,
            unit_price: round2(base_p * 1.12),
            reason: reason.into(),
            expires_on_month: current_month + 2,
        });
    }
}

/// Pure-Rust daily physical activity logger (ZERO Lua calls!).
/// Accumulates daily planetary draw, commercial fleet mileage & spare-parts wear,
/// naval border skirmish attrition, and megaproject progress into `DemandLedger`.
pub fn advance_demand_day(state: &mut WorldState, rules: &GameRules) {
    let pack = rules
        .world_pack(&state.ship_company.world_pack_id)
        .unwrap_or(&rules.world_packs[0]);
    let prof = &pack.consumption_profile;
    let inv_days = 1.0 / f64::from(DAYS_PER_MONTH);

    let me = &mut state.ship_company.macro_economy;
    me.demand_ledger.days_accumulated += 1;

    // 1. Planetary Population & Infrastructure daily draw
    let pop_l0 = me.consumption.monthly_l0_draw.clone();
    let pop_l1 = me.consumption.monthly_l1_draw.clone();
    for (k, v) in pop_l0.into_iter().chain(pop_l1) {
        *me.demand_ledger.daily_pop_draw.entry(k).or_insert(0.0) += v * inv_days;
    }

    // 2. Defense upkeep & frontline skirmish wear
    let def_draw = me.consumption.monthly_defense_draw.clone();
    for (k, v) in def_draw {
        *me.demand_ledger.daily_defense_draw.entry(k).or_insert(0.0) += v * inv_days;
    }
    me.demand_ledger.daily_naval_skirmish_wear +=
        (prof.war_attrition_rate * 12.0 * inv_days) * (0.8 + pack.war_intensity * 0.6);

    // 3. Commercial fleet daily mileage & reliability-weighted wear (Scheme 1A!)
    let mut day_ly = 0.0;
    let mut day_wear = 0.0;
    for v in &mut me.commercial_fleets {
        let step_ly = f64::from(v.route_hops.max(1)) * 0.48;
        v.mileage_ly = round2(v.mileage_ly + step_ly);
        day_ly += step_ly;
        let wear_mult = 1.0 + ((90.0 - v.reliability).max(0.0) / 40.0) + (f64::from(v.age_months) / 36.0);
        day_wear += 0.035 * wear_mult;
    }
    me.demand_ledger.daily_commercial_mileage_ly =
        round2(me.demand_ledger.daily_commercial_mileage_ly + day_ly);
    me.demand_ledger.daily_fleet_wear_parts =
        round2(me.demand_ledger.daily_fleet_wear_parts + day_wear);

    // 4. Megaproject daily material draw + per-system pressure trace
    let mp_snaps: Vec<(String, BTreeMap<String, f64>)> = me
        .megaprojects
        .iter()
        .map(|mp| (mp.system_id.clone(), mp.monthly_material_draw.clone()))
        .collect();
    for (sys_id, draws) in mp_snaps {
        let sys_bucket = me
            .demand_ledger
            .system_material_pressure
            .entry(sys_id)
            .or_default();
        for (m, q) in draws {
            let dq = q * inv_days;
            *me.demand_ledger.daily_megaproject_draw.entry(m.clone()).or_insert(0.0) += dq;
            *sys_bucket.entry(m).or_insert(0.0) += dq;
        }
    }
}

/// Update parameters immediately when switching World Packs mid-game.
pub fn on_world_pack_switched(state: &mut WorldState, rules: &GameRules) {
    let pack = rules
        .world_pack(&state.ship_company.world_pack_id)
        .unwrap_or(&rules.world_packs[0]);
    let prof = &pack.consumption_profile;
    let me = &mut state.ship_company.macro_economy;
    me.trade_gate.floor_mult = prof.trade_gate_floor_mult;
    me.trade_gate.ceil_mult = prof.trade_gate_ceil_mult;
    me.trade_gate.capacity_mult = prof.trade_gate_capacity_mult;
    refresh_consumption_snapshot(me, rules, &pack.id);
}

/// Record a newly delivered ship (player or NPC) into the physical fleet registry so
/// commercial reliability & naval replacement work as a closed-loop flywheel!
pub fn commission_delivered_vessel(
    state: &mut WorldState,
    rules: &GameRules,
    role: &str,
    faction_id: &str,
    ship_name: &str,
    origin_system: &str,
    dest_system: &str,
    reliability: f64,
    built_by_player: bool,
) {
    let me = &mut state.ship_company.macro_economy;
    if role == "warship" {
        if let Some(pol) = me
            .polities
            .iter_mut()
            .find(|p| p.faction_id.as_deref() == Some(faction_id) || p.polity_id == "sector_navy")
        {
            pol.active_warships = (pol.active_warships + 1).min(pol.target_warships + 4);
        }
        return;
    }

    let pol_id = if role == "mining" {
        "mining_guild"
    } else {
        "transit_consortium"
    };
    let owner_name = rules
        .star_polities
        .iter()
        .find(|p| p.id == pol_id)
        .map(|p| p.short_name.clone())
        .unwrap_or_else(|| pol_id.to_string());
    let orig = if origin_system.is_empty() {
        if role == "mining" { "belt" } else { "meridian_gate" }
    } else {
        origin_system
    };
    let dest = if dest_system.is_empty() { "home" } else { dest_system };
    let hops = route_hop_distance(rules, orig, dest);
    let rel = reliability.clamp(68.0, 99.0);
    let base_m = if role == "mining" { 13.5 } else { 15.0 };
    let scrap_th = if role == "mining" { 42.0 } else { 46.0 };

    me.seq += 1;
    me.commercial_fleets.push(CommercialVessel {
        id: format!("cv_{}", me.seq),
        name: ship_name.to_string(),
        role: role.to_string(),
        owner_polity_id: pol_id.into(),
        owner_name,
        origin_system: orig.into(),
        dest_system: dest.into(),
        route_hops: hops,
        age_months: 0,
        mileage_ly: 0.0,
        process_id: if rel >= 88.0 {
            "proc_precision_light".into()
        } else if rel <= 75.0 {
            "proc_budget_cast".into()
        } else {
            "proc_standard".into()
        },
        reliability: round2(rel),
        base_maintenance_trade: base_m,
        monthly_maintenance_trade: compute_vessel_maintenance(base_m, 0, rel),
        scrap_threshold_trade: scrap_th,
        status: "active".into(),
        built_by_player,
    });

    // Keep fleet registry bounded (~18 active ships) by retiring the oldest aging ship if oversized.
    if me.commercial_fleets.len() > 18 {
        if let Some((idx, _)) = me
            .commercial_fleets
            .iter()
            .enumerate()
            .max_by_key(|(_, v)| v.age_months)
        {
            me.commercial_fleets.remove(idx);
        }
    }
}

/// Coarse-grained Monthly 1st settlement for the Five-Layer Consumption & Fiscal/Monetary System.
/// Runs BEFORE `clear_market_and_refresh_contracts` so physical consumption, Trade Gate relief,
/// and traceable `pending_ship_gaps` feed directly into market clearing and 3A contract generation!
pub fn advance_macro_economy_month(
    state: &mut WorldState,
    rules: &GameRules,
    notes: &mut Vec<String>,
) {
    let date = state.date.clone();
    let month_no = state.months_elapsed;
    let pack = rules
        .world_pack(&state.ship_company.world_pack_id)
        .unwrap_or(&rules.world_packs[0])
        .clone();
    let prof = &pack.consumption_profile;
    let war = pack.war_intensity;
    let prices_snap = state.ship_company.market_prices.clone();
    let mut rng = DeterministicRng::from_label(&state.seed, &format!("macro_m:{month_no}"));

    // Flush daily accumulated DemandLedger (handle headless month-skip mode where daily tick wasn't run 30x)
    let days_acc = state.ship_company.macro_economy.demand_ledger.days_accumulated;
    let ledger_scale = if days_acc == 0 {
        1.0
    } else {
        (f64::from(days_acc) / f64::from(DAYS_PER_MONTH)).clamp(0.4, 1.2)
    };
    let _flushed = std::mem::take(&mut state.ship_company.macro_economy.demand_ledger);

    refresh_consumption_snapshot(&mut state.ship_company.macro_economy, rules, &pack.id);

    let mut demand_inject: BTreeMap<String, f64> = BTreeMap::new();
    let mut minted_tax_total = 0.0;
    let mut minted_bonds_total = 0.0;
    let mut sunk_upkeep_total = 0.0;
    let mut sunk_bond_service_total = 0.0;

    // -------------------------------------------------------------------------
    // STEP 1: Independent Polity Fiscal Treasuries (Taxes, Spend, 3-12m Reserve, Capped War Bonds)
    // -------------------------------------------------------------------------
    let mut naval_gaps: Vec<PendingShipGap> = Vec::new();
    let mut warships_lost_this_month = 0_u32;

    for pol in &mut state.ship_company.macro_economy.polities {
        // Gentle business-cycle tax fluctuation + population base
        let cycle = 1.0 + ((month_no as f64) * 0.14).sin() * 0.05;
        let tax_rev = round2(pol.monthly_tax_revenue * cycle);
        let is_military_focus = matches!(pol.polity_id.as_str(), "sector_navy" | "chaos_warband" | "ork_waaagh");

        let civ_spend = round2(
            pol.monthly_civil_spend
                * (0.75 + prof.civilian_share * 0.40)
                * (1.0 - if is_military_focus { war * 0.18 } else { war * 0.08 }),
        );
        let mil_spend = round2(
            pol.monthly_military_spend
                * (0.70 + prof.military_share * 0.65)
                * (0.75 + 0.25 * (f64::from(pol.active_warships) / f64::from(pol.target_warships.max(1)))),
        );

        // Bond interest + gradual peacetime principal repayment
        let bond_interest = round2(pol.war_bonds_issued * 0.015);
        let principal_repay = if war < 0.5 && pol.war_bonds_issued > 0.0 && pol.treasury > (civ_spend + mil_spend) * 6.0 {
            round2(pol.war_bonds_issued.min(60.0))
        } else {
            0.0
        };
        pol.war_bonds_issued = round2((pol.war_bonds_issued - principal_repay).max(0.0));
        pol.monthly_bond_service = round2(bond_interest + principal_repay);

        let total_spend = (civ_spend + mil_spend + pol.monthly_bond_service).max(60.0);
        pol.treasury = round2((pol.treasury + tax_rev - total_spend).max(total_spend * 1.5));

        // Issue Capped War Bonds if reserve dips below 3.5 months during wartime / crisis
        let mut issued_now = 0.0;
        let reserve_before = pol.treasury / total_spend;
        if reserve_before < 3.5 && pol.war_bonds_issued < pol.war_bond_cap {
            let room = pol.war_bond_cap - pol.war_bonds_issued;
            let need = ((4.2 - reserve_before) * total_spend).min(room).min(280.0);
            if need > 10.0 {
                issued_now = round2(need);
                pol.war_bonds_issued = round2(pol.war_bonds_issued + issued_now);
                pol.treasury = round2(pol.treasury + issued_now);
            }
        }

        // Prevent runaway fiscal surplus (> 12 months reserve) via extra civil/defense procurement stimulus
        let reserve_after = pol.treasury / total_spend;
        if reserve_after > 11.5 {
            let excess = round2((reserve_after - 10.5) * total_spend * 0.45);
            pol.treasury = round2(pol.treasury - excess);
            sunk_upkeep_total += excess;
        }

        pol.reserve_months = round2((pol.treasury / total_spend).clamp(1.5, 14.0));
        let bond_drag = (pol.war_bonds_issued / pol.war_bond_cap.max(1.0)) * 0.14;
        let res_boost = ((pol.reserve_months - 5.5) * 0.035).clamp(-0.18, 0.22);
        pol.purchasing_power_mult = round2((1.0 + res_boost - bond_drag).clamp(0.74, 1.32));
        pol.crowding_out_pct = round2(
            ((mil_spend + pol.monthly_bond_service) / total_spend * 65.0 * (0.45 + war * 0.65))
                .clamp(4.0, 58.0),
        );

        minted_tax_total += tax_rev;
        minted_bonds_total += issued_now;
        sunk_upkeep_total += civ_spend + mil_spend;
        sunk_bond_service_total += pol.monthly_bond_service;

        // Layer 2: Naval war attrition & traceable warship replacement gap!
        pol.monthly_attrition_losses = 0;
        if pol.polity_id == "sector_navy" {
            let loss_prob = (prof.war_attrition_rate * 100.0 * 3.8).clamp(4.0, 62.0) as u32;
            if pol.active_warships > 4 && rng.randrange(100) < loss_prob {
                pol.active_warships -= 1;
                pol.monthly_attrition_losses = 1;
                warships_lost_this_month += 1;
            }
            if pol.active_warships < pol.target_warships {
                let deficit = pol.target_warships - pol.active_warships;
                naval_gaps.push(PendingShipGap {
                    role: "warship".into(),
                    faction_id: "sector_navy".into(),
                    polity_id: pol.polity_id.clone(),
                    source_layer: "naval_attrition".into(),
                    origin_system: "bastion_prime".into(),
                    dest_system: "rim".into(),
                    route_hops: route_hop_distance(rules, "bastion_prime", "rim"),
                    piracy_threat: (prof.route_piracy_threat + 0.15).min(1.0),
                    urgency: (1.0 + f64::from(deficit) * 0.18).min(1.6),
                    reason: format!(
                        "战区防线战损补编（卡迪亚防线现役 {}/{} 艘，海军财政储备 {:.1} 月）",
                        pol.active_warships, pol.target_warships, pol.reserve_months
                    ),
                });
            }
        }
    }
    state.ship_company.macro_economy.total_warships_lost += warships_lost_this_month;

    // -------------------------------------------------------------------------
    // STEP 2: Layer 1 (Planetary Pop) + Layer 2 (Defense) Physical Material Consumption
    // -------------------------------------------------------------------------
    let snap = state.ship_company.macro_economy.consumption.clone();
    for (mat, qty) in &snap.monthly_l0_draw {
        *demand_inject.entry(mat.clone()).or_insert(0.0) += qty * 0.42 * ledger_scale;
    }
    for (mat, qty) in &snap.monthly_l1_draw {
        *demand_inject.entry(mat.clone()).or_insert(0.0) += qty * 0.36 * ledger_scale;
    }
    for (mat, qty) in &snap.monthly_defense_draw {
        *demand_inject.entry(mat.clone()).or_insert(0.0) += qty * 0.44 * ledger_scale;
    }
    // L2 planetary reactor/radiator replacement pulls subtle alloys/superconductors/composites
    *demand_inject.entry("superconductors".into()).or_insert(0.0) += 3.5;
    *demand_inject.entry("composites".into()).or_insert(0.0) += 3.5;

    // -------------------------------------------------------------------------
    // STEP 3: Layer 3 Commercial Fleet Lifecycle (Scheme 1A: Age + Reliability -> Maint -> Scrap & Replace!)
    // -------------------------------------------------------------------------
    let mut scrapped_gaps: Vec<PendingShipGap> = Vec::new();
    let mut scrapped_count = 0_u32;
    let mut surviving_fleets = Vec::new();

    for mut v in std::mem::take(&mut state.ship_company.macro_economy.commercial_fleets) {
        v.age_months += 1;
        if days_acc == 0 {
            v.mileage_ly = round2(v.mileage_ly + f64::from(v.route_hops.max(1)) * 14.4);
        }
        v.monthly_maintenance_trade =
            compute_vessel_maintenance(v.base_maintenance_trade, v.age_months, v.reliability);

        // Spare parts & energy consumption from active commercial fleet
        sunk_upkeep_total += v.monthly_maintenance_trade * 0.45;
        *demand_inject.entry("energy".into()).or_insert(0.0) += 1.4;
        *demand_inject.entry("composites".into()).or_insert(0.0) += 0.55;

        if v.monthly_maintenance_trade >= v.scrap_threshold_trade {
            // Economic obsolescence! Scrap ship -> recycle alloys/minerals -> trigger traceable replacement order!
            scrapped_count += 1;
            *demand_inject.entry("alloys".into()).or_insert(0.0) -= 4.0;
            *demand_inject.entry("minerals".into()).or_insert(0.0) -= 6.0;

            let orig_name = rules
                .system(&v.origin_system)
                .map(|s| s.name.as_str())
                .unwrap_or(&v.origin_system);
            let dest_name = rules
                .system(&v.dest_system)
                .map(|s| s.name.as_str())
                .unwrap_or(&v.dest_system);
            let faction_id = if v.role == "mining" {
                "mining_guild"
            } else {
                "transit_consortium"
            };
            scrapped_gaps.push(PendingShipGap {
                role: v.role.clone(),
                faction_id: faction_id.into(),
                polity_id: v.owner_polity_id.clone(),
                source_layer: "commercial_replacement".into(),
                origin_system: v.origin_system.clone(),
                dest_system: v.dest_system.clone(),
                route_hops: v.route_hops,
                piracy_threat: prof.route_piracy_threat,
                urgency: 1.05,
                reason: format!(
                    "商船「{}」服役 {} 月（工艺可靠度 {:.0}%），月维修费升至 {:.1} 信用超拆船阈值，船主拆解换新 · 航线 {}→{}（{} 跳）",
                    v.name, v.age_months, v.reliability, v.monthly_maintenance_trade, orig_name, dest_name, v.route_hops
                ),
            });
            // Keep fleet alive with a fresh replacement hull after 1 month if NPC fills it,
            // or re-commission automatically if registry gets low so the peacetime flywheel never stalls!
        } else {
            v.status = if v.monthly_maintenance_trade >= v.scrap_threshold_trade * 0.82 {
                "aging".into()
            } else {
                "active".into()
            };
            surviving_fleets.push(v);
        }
    }
    state.ship_company.macro_economy.commercial_fleets = surviving_fleets;
    state.ship_company.macro_economy.total_commercial_scrapped += scrapped_count;

    // Ensure the peacetime commercial fleet flywheel stays populated (>= 11 active vessels)
    // as sector shipyards fulfill replacement orders.
    while state.ship_company.macro_economy.commercial_fleets.len() < 11 {
        let is_miner = rng.randrange(100) < 46;
        let role = if is_miner { "mining" } else { "transport" };
        let (orig, dest) = if is_miner {
            (["belt", "pyrite_reach", "cinder_rift"][rng.randrange(3) as usize], "home")
        } else {
            (["meridian_gate", "frontier", "silk_nebula"][rng.randrange(3) as usize], ["home", "relay", "haven"][rng.randrange(3) as usize])
        };
        let rel = 71.0 + f64::from(rng.randrange(15));
        let idx_num = state.ship_company.macro_economy.seq + 1;
        commission_delivered_vessel(
            state,
            rules,
            role,
            if is_miner { "mining_guild" } else { "transit_consortium" },
            &format!("{}-新造#{idx_num}", if is_miner { "星带矿船" } else { "远洋商轮" }),
            orig,
            dest,
            rel,
            false,
        );
    }

    // -------------------------------------------------------------------------
    // STEP 4: Layer 4 Sector Megaprojects (12–36 month construction, funded by polity treasury)
    // -------------------------------------------------------------------------
    let mut mp_gaps: Vec<PendingShipGap> = Vec::new();
    let mut completed_mps = 0_u32;
    let pol_crowding: BTreeMap<String, f64> = state
        .ship_company
        .macro_economy
        .polities
        .iter()
        .map(|p| (p.polity_id.clone(), p.crowding_out_pct))
        .collect();

    for mp in &mut state.ship_company.macro_economy.megaprojects {
        let crowd = pol_crowding.get(&mp.sponsor_polity_id).copied().unwrap_or(10.0);
        // Wartime crowding out slows civilian megaprojects occasionally while military projects surge!
        let stalled = mp.kind != "orbital_defense" && crowd >= 36.0 && rng.randrange(100) < 35;
        if !stalled {
            mp.months_completed += 1;
            let step_budget = round2(mp.budget_total / f64::from(mp.duration_months.max(1)));
            mp.budget_spent = round2((mp.budget_spent + step_budget).min(mp.budget_total));
            sunk_upkeep_total += step_budget * 0.25;
            for (m, &q) in &mp.monthly_material_draw {
                *demand_inject.entry(m.clone()).or_insert(0.0) += q * 0.45;
            }
            // Every 4 months of active megaproject progress triggers a traceable logistics/escort ship tender
            if mp.months_completed % 4 == 0 {
                let faction_id = match mp.ship_role_needed.as_str() {
                    "mining" => "mining_guild",
                    "warship" => "sector_navy",
                    _ => "transit_consortium",
                };
                let sys_name = rules
                    .system(&mp.system_id)
                    .map(|s| s.name.as_str())
                    .unwrap_or(&mp.system_id);
                mp_gaps.push(PendingShipGap {
                    role: mp.ship_role_needed.clone(),
                    faction_id: faction_id.into(),
                    polity_id: mp.sponsor_polity_id.clone(),
                    source_layer: "megaproject".into(),
                    origin_system: "home".into(),
                    dest_system: mp.system_id.clone(),
                    route_hops: route_hop_distance(rules, "home", &mp.system_id),
                    piracy_threat: prof.route_piracy_threat,
                    urgency: 1.12,
                    reason: format!(
                        "重大工程「{}」（{}，进度 {}/{} 月）施工物资与专船保障招标",
                        mp.name, sys_name, mp.months_completed, mp.duration_months
                    ),
                });
            }
        }
        if mp.months_completed >= mp.duration_months {
            completed_mps += 1;
            mp.status = "completed".into();
        }
    }

    if completed_mps > 0 {
        state.ship_company.macro_economy.total_megaprojects_completed += completed_mps;
        state
            .ship_company
            .macro_economy
            .megaprojects
            .retain(|m| m.status != "completed");
        while state.ship_company.macro_economy.megaprojects.len() < 3 {
            state.ship_company.macro_economy.seq += 1;
            let seq = state.ship_company.macro_economy.seq;
            let (name, kind, sys_id, pol_id, pol_name, dur, budget, draw, role) =
                next_megaproject_template(seq, war, rules);
            let adj_dur = ((f64::from(dur) / prof.megaproject_cadence_mult.clamp(0.7, 1.4)).round() as u32)
                .clamp(12, 36);
            notes.push(format!("{date} · 星区重大工程立项：「{name}」（工期 {adj_dur} 月）"));
            state.ship_company.macro_economy.megaprojects.push(SectorMegaproject {
                id: format!("mp_{seq}"),
                name,
                kind,
                system_id: sys_id,
                sponsor_polity_id: pol_id,
                sponsor_name: pol_name,
                duration_months: adj_dur,
                months_completed: 0,
                budget_total: budget,
                budget_spent: 0.0,
                monthly_material_draw: draw,
                ship_role_needed: role,
                status: "construction".into(),
            });
        }
    }

    // -------------------------------------------------------------------------
    // STEP 5: Layer 5 Cross-Sector Trade Gate Bidirectional Relief Valve
    // (< 0.70x Floor Buyback | > 1.65x Emergency Release | Silent inside [0.70x, 1.65x])
    // -------------------------------------------------------------------------
    let mut gate_exports_trade = 0.0;
    let mut gate_imports_trade = 0.0;
    let mut hit_floor = false;
    let mut hit_ceil = false;
    let floor_mult = prof.trade_gate_floor_mult;
    let ceil_mult = prof.trade_gate_ceil_mult;
    let gate_cap_mult = prof.trade_gate_capacity_mult;

    let mut gate_logs = Vec::new();
    for (mat_id, &cur_p) in &prices_snap {
        let base_anchor = rules
            .resource(mat_id)
            .map(|r| (r.base_market_price + 1) as f64)
            .or_else(|| rules.industrial_good(mat_id).map(|g| g.base_price))
            .unwrap_or(5.0);
        let scarcity = pack.resource_scarcity.get(mat_id).copied().unwrap_or(1.0);
        let target = (base_anchor * scarcity).max(0.1);
        let ratio = cur_p / target;

        if ratio < floor_mult {
            hit_floor = true;
            let vol = round2(28.0 * gate_cap_mult * (floor_mult - ratio + 0.08).clamp(0.08, 0.40) * 3.0);
            let trade_flow = round2(vol * cur_p);
            *demand_inject.entry(mat_id.clone()).or_insert(0.0) += vol;
            gate_exports_trade += trade_flow;
            gate_logs.push(TradeGateActionLog {
                date: date.clone(),
                material_id: mat_id.clone(),
                material_name: material_label(rules, mat_id),
                action: "floor_buy".into(),
                price_ratio: round2(ratio),
                volume: vol,
                trade_flow,
            });
        } else if ratio > ceil_mult {
            hit_ceil = true;
            let vol = round2(26.0 * gate_cap_mult * (ratio - ceil_mult + 0.08).clamp(0.08, 0.45) * 3.0);
            let trade_flow = round2(vol * cur_p);
            *demand_inject.entry(mat_id.clone()).or_insert(0.0) -= vol;
            gate_imports_trade += trade_flow;
            gate_logs.push(TradeGateActionLog {
                date: date.clone(),
                material_id: mat_id.clone(),
                material_name: material_label(rules, mat_id),
                action: "ceil_release".into(),
                price_ratio: round2(ratio),
                volume: vol,
                trade_flow: -trade_flow,
            });
        }
    }

    let tg = &mut state.ship_company.macro_economy.trade_gate;
    tg.floor_mult = floor_mult;
    tg.ceil_mult = ceil_mult;
    tg.capacity_mult = gate_cap_mult;
    tg.last_status = match (hit_floor, hit_ceil) {
        (true, true) => "dual_active".into(),
        (true, false) => "floor_support".into(),
        (false, true) => "ceiling_release".into(),
        (false, false) => "silent".into(),
    };
    if hit_floor {
        tg.total_floor_interventions += 1;
        tg.cumulative_trade_injected = round2(tg.cumulative_trade_injected + gate_exports_trade);
    }
    if hit_ceil {
        tg.total_ceil_interventions += 1;
        tg.cumulative_trade_drained = round2(tg.cumulative_trade_drained + gate_imports_trade);
    }
    for l in gate_logs {
        tg.recent_logs.push(l);
    }
    if tg.recent_logs.len() > 20 {
        let excess = tg.recent_logs.len() - 20;
        tg.recent_logs.drain(0..excess);
    }

    // Apply bounded consumption + Trade Gate pressure into monthly market clearing
    for (mat, delta) in demand_inject {
        *state
            .ship_company
            .monthly_demand_delta
            .entry(mat)
            .or_insert(0.0) += delta * 0.28;
    }

    // -------------------------------------------------------------------------
    // STEP 6: Enqueue traceable PendingShipGaps (3A: 75–85% physical gaps!) & refresh SystemBuyOrders
    // -------------------------------------------------------------------------
    for gap in scrapped_gaps.into_iter().chain(naval_gaps).chain(mp_gaps) {
        state.ship_company.macro_economy.pending_ship_gaps.push(gap);
    }
    if state.ship_company.macro_economy.pending_ship_gaps.len() > 14 {
        let excess = state.ship_company.macro_economy.pending_ship_gaps.len() - 14;
        state.ship_company.macro_economy.pending_ship_gaps.drain(0..excess);
    }

    // Refresh traceable SystemBuyOrders on Star Map systems
    state
        .ship_company
        .macro_economy
        .system_buy_orders
        .retain(|o| o.expires_on_month > month_no);
    let order_catalog: &[(&str, &str, &str, &str, &str, u32, &str)] = &[
        ("belt", "mining_guild", "planetary_pop", "layer0", "energy", 22, "矿区精炼厂月度高负荷能源缺口（卖电赚贸易信用）"),
        ("bastion_prime", "sector_navy", "defense_upkeep", "layer1", "armor_plate", 6, "卡迪亚战区舰队日常战损装甲补修"),
        ("meridian_gate", "transit_consortium", "megaproject", "layer1", "superconductors", 5, "星门超空间线圈扩建缺口采购"),
        ("haven", "transit_consortium", "planetary_pop", "layer1", "composites", 7, "静湾殖民轨道穹顶民用基建补料"),
        ("pyrite_reach", "mining_guild", "megaproject", "layer0", "alloys", 10, "黄铁巨型矿港桁架合金结构招标"),
        ("rim", "sector_navy", "defense_upkeep", "layer0", "energy", 25, "灰烬边境要塞护盾能量矩阵采购"),
    ];
    while state.ship_company.macro_economy.system_buy_orders.len() < 4 {
        let pick = order_catalog[rng.randrange(order_catalog.len() as u32) as usize];
        let (sys_id, pol_id, layer, kind, item_id, qty, reason) = pick;
        if state
            .ship_company
            .macro_economy
            .system_buy_orders
            .iter()
            .any(|o| o.system_id == sys_id && o.item_id == item_id)
        {
            break;
        }
        state.ship_company.macro_economy.seq += 1;
        let seq = state.ship_company.macro_economy.seq;
        let sys_name = rules
            .system(sys_id)
            .map(|s| s.name.clone())
            .unwrap_or_else(|| sys_id.to_string());
        let pol = state
            .ship_company
            .macro_economy
            .polities
            .iter()
            .find(|p| p.polity_id == pol_id);
        let pol_name = pol
            .map(|p| p.polity_name.clone())
            .unwrap_or_else(|| pol_id.to_string());
        let pp = pol.map(|p| p.purchasing_power_mult).unwrap_or(1.0);
        let base_p = prices_snap.get(item_id).copied().unwrap_or(6.0);
        state
            .ship_company
            .macro_economy
            .system_buy_orders
            .push(SystemBuyOrder {
                id: format!("sbo_{seq}"),
                system_id: sys_id.into(),
                system_name: sys_name,
                polity_id: pol_id.into(),
                polity_name: pol_name,
                consumer_layer: layer.into(),
                item_kind: kind.into(),
                item_id: item_id.into(),
                item_label: material_label(rules, item_id),
                quantity: qty,
                unit_price: round2(base_p * (1.08 + (pp - 1.0) * 0.45)),
                reason: reason.into(),
                expires_on_month: month_no + 2,
            });
    }

    // -------------------------------------------------------------------------
    // STEP 7: Semi-Open Monetary Steady-State Accounting (Scheme 2A)
    // -------------------------------------------------------------------------
    let total_pol_treasury: f64 = state
        .ship_company
        .macro_economy
        .polities
        .iter()
        .map(|p| p.treasury)
        .sum();
    let total_npc_cash: f64 = state.ship_company.npc_companies.iter().map(|n| n.cash).sum();
    let total_eco_cash: f64 = state
        .ship_company
        .ecosystem
        .companies
        .iter()
        .map(|c| c.cash)
        .sum();
    let player_cash = state.resources.get("trade").copied().unwrap_or(Milli::ZERO).to_f64();

    let minted_sum = minted_tax_total + minted_bonds_total + gate_exports_trade;
    let sunk_sum = sunk_upkeep_total + sunk_bond_service_total + gate_imports_trade;
    let net_delta = round2(minted_sum - sunk_sum);
    let ratio = net_delta / minted_sum.max(1.0);
    let health = if ratio > 0.14 {
        "温和扩张"
    } else if ratio < -0.14 {
        "偏紧收缩"
    } else {
        "稳态均衡"
    };

    state.ship_company.macro_economy.monetary = MonetaryMetrics {
        minted_tax_base: round2(minted_tax_total),
        minted_war_bonds: round2(minted_bonds_total),
        minted_gate_exports: round2(gate_exports_trade),
        sunk_upkeep_consumption: round2(sunk_upkeep_total),
        sunk_bond_service: round2(sunk_bond_service_total),
        sunk_gate_imports: round2(gate_imports_trade),
        net_monetary_delta: net_delta,
        total_polity_treasuries: round2(total_pol_treasury),
        total_sector_liquidity: round2(total_pol_treasury + total_npc_cash + total_eco_cash + player_cash),
        monetary_health: health.into(),
    };
}

/// Player Action: Directly fulfill a traceable Star System Buy Order (paid from that polity's treasury in `trade` credits!).
pub fn fulfill_system_buy_order(
    state: &mut WorldState,
    rules: &GameRules,
    order_id: &str,
) -> Result<String, CoreError> {
    let pos = state
        .ship_company
        .macro_economy
        .system_buy_orders
        .iter()
        .position(|o| o.id == order_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到星系采购单: {order_id}")))?;
    let order = state.ship_company.macro_economy.system_buy_orders[pos].clone();

    match order.item_kind.as_str() {
        "layer0" => {
            let need = Milli::from_int(i64::from(order.quantity));
            let have = state.resources.get(&order.item_id).copied().unwrap_or(Milli::ZERO);
            if have < need {
                return Err(CoreError::InvalidAction(format!(
                    "基础资源「{}」库存不足（需 {}，现有 {:.1}）",
                    order.item_label,
                    order.quantity,
                    have.to_f64()
                )));
            }
            state.resources.insert(order.item_id.clone(), have - need);
        }
        "layer1" => {
            let have = state
                .ship_company
                .industrial_goods
                .get(&order.item_id)
                .copied()
                .unwrap_or(0.0);
            if have + 0.001 < f64::from(order.quantity) {
                return Err(CoreError::InvalidAction(format!(
                    "工业品「{}」库存不足（需 {}，现有 {:.1}）",
                    order.item_label, order.quantity, have
                )));
            }
            state
                .ship_company
                .industrial_goods
                .insert(order.item_id.clone(), (have - f64::from(order.quantity)).max(0.0));
        }
        _ => {
            return Err(CoreError::InvalidAction("暂仅支持 L0/L1 星系现货采购单直供".into()));
        }
    }

    let payout = round2(order.unit_price * f64::from(order.quantity));
    let cap = state
        .capacity
        .get("trade")
        .copied()
        .unwrap_or(Milli::from_int(50_000));
    let cur = state.resources.get("trade").copied().unwrap_or(Milli::ZERO);
    state
        .resources
        .insert("trade".into(), (cur + Milli::from_f64(payout)).min(cap));

    // Deduct payment from the buying polity's independent treasury!
    if let Some(pol) = state
        .ship_company
        .macro_economy
        .polities
        .iter_mut()
        .find(|p| p.polity_id == order.polity_id)
    {
        pol.treasury = round2((pol.treasury - payout).max(100.0));
    }

    state
        .ship_company
        .macro_economy
        .system_buy_orders
        .remove(pos);
    *state
        .ship_company
        .monthly_demand_delta
        .entry(order.item_id.clone())
        .or_insert(0.0) -= f64::from(order.quantity) * 0.45;
    state.ship_company.corporate_profile.total_b2b_sales = round2(
        state.ship_company.corporate_profile.total_b2b_sales + payout,
    );

    let date = state.date.clone();
    let summary = format!(
        "直供 {}（{}）{} ×{}，由其财政金库结算 +{:.2} 贸易信用",
        order.system_name, order.polity_name, order.item_label, order.quantity, payout
    );
    state
        .ship_company
        .financial_log
        .push(crate::ship_company::CompanyTxRecord {
            date,
            kind: "system_buy_order".into(),
            title: format!("星系直供 {} ×{} → {}", order.item_label, order.quantity, order.system_name),
            cash_delta: payout,
            detail: format!("{} · 单价 {:.2} · {}", order.polity_name, order.unit_price, order.reason),
        });
    let _ = rules;
    let _ = Uuid::nil();
    Ok(summary)
}

pub fn summarize_macro_economy(me: &SectorMacroEconomy) -> MacroEconomySummary {
    let avg_res = if me.polities.is_empty() {
        0.0
    } else {
        me.polities.iter().map(|p| p.reserve_months).sum::<f64>() / (me.polities.len() as f64)
    };
    let total_bonds: f64 = me.polities.iter().map(|p| p.war_bonds_issued).sum();
    let tot_c = me.contracts_physical_total + me.contracts_event_total;
    let phys_ratio = if tot_c == 0 {
        0.8
    } else {
        f64::from(me.contracts_physical_total) / f64::from(tot_c)
    };
    MacroEconomySummary {
        total_polity_treasuries: round2(me.polities.iter().map(|p| p.treasury).sum()),
        total_war_bonds: round2(total_bonds),
        avg_reserve_months: round2(avg_res),
        total_commercial_scrapped: me.total_commercial_scrapped,
        total_warships_lost: me.total_warships_lost,
        total_megaprojects_completed: me.total_megaprojects_completed,
        trade_gate_floor_hits: me.trade_gate.total_floor_interventions,
        trade_gate_ceil_hits: me.trade_gate.total_ceil_interventions,
        trade_gate_status: me.trade_gate.last_status.clone(),
        contracts_physical_total: me.contracts_physical_total,
        contracts_event_total: me.contracts_event_total,
        physical_contract_ratio: round2(phys_ratio),
        monetary_health: me.monetary.monetary_health.clone(),
        net_monetary_delta: me.monetary.net_monetary_delta,
    }
}

#[allow(dead_code)]
fn _assert_types(_: PendingOrder) {}
