//! Ship company management core: 4-tier manufacturing, dynamic differentiated contract market,
//! 4-stage shipyard builds, transparent BOM & cash settlement, prototypes, early workshop utility
//! patents, two-way licensing, faction relations, and multi-NPC headless market simulation.

use std::collections::{BTreeMap, BTreeSet};

use sc_data::GameRules;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::hooks::{CoreError, NpcMonthInstruction, ScriptHooks};
use crate::milli::Milli;
use crate::rng::DeterministicRng;
use crate::ship_design::{
    check_contract_acceptance, evaluate_blueprint_with_bonuses, starter_blueprints,
    BuildCostBreakdown, CompanyEngineeringBonuses, ContractRequirements, MaterialCostLine,
    ShipBlueprint, ShipEngineeringReport, SlotInstall,
};
use crate::state::{CashflowLine, PendingOrder, WorldState, DAYS_PER_MONTH};

pub const BUILD_STAGES: &[&str] = &["备料排产", "龙骨总装", "动力热控集成", "试航验收"];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShipContract {
    pub id: String,
    pub faction_id: String,
    pub faction_name: String,
    pub title: String,
    pub role: String,
    #[serde(default)]
    pub archetype: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub client_brief: String,
    pub world_pack_id: String,
    pub created_on: String,
    pub deadline_months: u32,
    pub months_remaining: u32,
    #[serde(default)]
    pub days_remaining: u32,
    pub reward_trade: f64,
    pub penalty_trade: f64,
    pub rd_reward: BTreeMap<String, f64>,
    pub reputation_reward: i32,
    pub requirements: ContractRequirements,
    /// Scheme 3A origin classification: "physical_gap" (75-85%) | "event_special" (15-25%)
    #[serde(default)]
    pub source_kind: String,
    /// "commercial_replacement" | "naval_attrition" | "megaproject" | "pop_logistics" | "event_special"
    #[serde(default)]
    pub source_layer: String,
    #[serde(default)]
    pub origin_system: String,
    #[serde(default)]
    pub dest_system: String,
    #[serde(default)]
    pub route_hops: u32,
    #[serde(default)]
    pub trace_reason: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ShipSpecsSummary {
    pub dry_mass: f64,
    pub wet_mass: f64,
    pub acceleration_ms2: f64,
    pub delta_v_ms: f64,
    pub armor: f64,
    pub reliability: f64,
    pub cargo_capacity: f64,
    pub mining_power: f64,
    pub firepower: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FactoryJob {
    pub id: String,
    /// "layer1" (composites / superconductors / armor_plate) or "layer2" (ship parts)
    pub kind: String,
    /// Machine slot id: "composites", "superconductors", "armor_plate", or "parts"
    pub machine_id: String,
    pub item_id: String,
    pub process_id: Option<String>,
    pub label: String,
    pub quantity: u32,
    pub total_labor: f64,
    pub completed_labor: f64,
    pub started_on: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShipyardBuildJob {
    pub id: String,
    pub blueprint_id: String,
    pub blueprint_name: String,
    #[serde(default)]
    pub hull_id: String,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub slots_snapshot: Vec<SlotInstall>,
    pub contract_id: Option<String>,
    pub is_prototype: bool,
    pub total_labor: u32,
    pub completed_labor: u32,
    #[serde(default)]
    pub completed_labor_exact: f64,
    pub stage_index: usize,
    pub stage_name: String,
    pub started_on: String,
    #[serde(default)]
    pub months_elapsed: u32,
    #[serde(default)]
    pub days_elapsed: u32,
    pub material_cost_paid: f64,
    #[serde(default)]
    pub cost_breakdown: BuildCostBreakdown,
    #[serde(default)]
    pub specs_summary: ShipSpecsSummary,
    #[serde(default)]
    pub stage_history: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PatentRecord {
    pub id: String,
    pub owner_id: String,
    pub owner_name: String,
    pub process_id: String,
    pub process_name: String,
    #[serde(default = "default_patent_kind")]
    pub kind: String,
    pub registered_on: String,
    pub royalty_per_month: f64,
    pub licensees: Vec<String>,
    pub total_royalties_earned: f64,
}

fn default_patent_kind() -> String {
    "process".into()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FactionStanding {
    pub id: String,
    pub name: String,
    pub role: String,
    pub reputation: i32,
    pub completed_contracts: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NpcCompanyState {
    pub id: String,
    pub name: String,
    pub strategy: String,
    pub tagline: String,
    pub cash: f64,
    pub net_worth: f64,
    pub shipyard_capacity: u32,
    pub rd_points: f64,
    pub unlocked_processes: Vec<String>,
    pub licensed_processes: Vec<String>,
    pub patents_owned: u32,
    pub royalty_income_total: f64,
    pub royalty_paid_total: f64,
    pub deliveries_by_role: BTreeMap<String, u32>,
    pub total_deliveries: u32,
    pub revenue_total: f64,
    pub active_build_months: u32,
    pub active_build_reward: f64,
    pub active_build_role: Option<String>,
    pub reputation: BTreeMap<String, i32>,
    pub last_action_note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeliveryRecord {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub contract_id: Option<String>,
    pub date: String,
    pub contract_title: String,
    pub faction_name: String,
    pub blueprint_name: String,
    #[serde(default)]
    pub hull_id: String,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub slots_snapshot: Vec<SlotInstall>,
    pub reward_trade: f64,
    #[serde(default)]
    pub cash_spent: f64,
    #[serde(default)]
    pub total_bom_value: f64,
    #[serde(default)]
    pub net_profit: f64,
    #[serde(default)]
    pub cost_breakdown: BuildCostBreakdown,
    #[serde(default)]
    pub specs_summary: ShipSpecsSummary,
    pub rd_gained: BTreeMap<String, f64>,
    #[serde(default)]
    pub reputation_gained: i32,
    pub is_prototype: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompanyTxRecord {
    pub date: String,
    pub kind: String,
    pub title: String,
    pub cash_delta: f64,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MarketSnapshot {
    pub date: String,
    pub avg_price_index: f64,
    pub alloy_price: f64,
    pub composites_price: f64,
    pub armor_plate_price: f64,
    pub open_contracts: usize,
    pub total_npc_cash: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShipCompanyState {
    pub world_pack_id: String,
    pub shipyard_labor_capacity: u32,
    pub factory_labor_capacity: u32,
    pub factory_labor_used_this_month: u32,
    /// Layer 1 industrial goods inventory (composites, superconductors, armor_plate).
    pub industrial_goods: BTreeMap<String, f64>,
    /// Layer 2 parts inventory keyed by `part_id@process_id`.
    pub parts_inventory: BTreeMap<String, u32>,
    /// Active daily machining queue for Layer 1 industrial goods & Layer 2 ship parts.
    #[serde(default)]
    pub factory_queue: Vec<FactoryJob>,
    /// Layer 3 saved modular ship blueprints.
    pub blueprints: Vec<ShipBlueprint>,
    pub contracts_available: Vec<ShipContract>,
    pub contracts_active: Vec<ShipContract>,
    pub shipyard_builds: Vec<ShipyardBuildJob>,
    pub patents: Vec<PatentRecord>,
    /// Early Turn-1 workshop utility improvements unlocked by the player.
    #[serde(default)]
    pub unlocked_improvements: Vec<String>,
    /// Tier-2 processes currently licensed by the player from NPC patent holders.
    #[serde(default)]
    pub licensed_processes: Vec<String>,
    pub factions: BTreeMap<String, FactionStanding>,
    pub npc_companies: Vec<NpcCompanyState>,
    /// Organically evolving multi-tier sector companies (mining/energy/materials/parts/design/assembly/shipyard/transport).
    #[serde(default)]
    pub ecosystem: crate::ecosystem::EcosystemState,
    /// Player specialization focus & per-layer make-vs-buy strategy + blueprint licensing contracts.
    #[serde(default)]
    pub corporate_profile: crate::ecosystem::PlayerCorporateProfile,
    /// Five-layer end-consumer economy, independent polity fiscal treasuries, 1A fleet lifecycle, 2A monetary steady-state & Trade Gate.
    #[serde(default)]
    pub macro_economy: crate::consumption::SectorMacroEconomy,
    /// Dynamic regional unit prices for Layer 0 & Layer 1 materials.
    pub market_prices: BTreeMap<String, f64>,
    /// Cumulative demand pressure during the current month (for market clearing).
    pub monthly_demand_delta: BTreeMap<String, f64>,
    pub deliveries: Vec<DeliveryRecord>,
    #[serde(default)]
    pub financial_log: Vec<CompanyTxRecord>,
    pub market_history: Vec<MarketSnapshot>,
    pub contract_seq: u64,
}

/// Pure-Rust daily tick summary returned to the engine for auto-pause & UI notifications.
#[derive(Debug, Clone, Default)]
pub struct DailyTickOutcome {
    pub ship_delivered: bool,
    pub completed_factory_jobs: Vec<(String, String)>,
}

/// Monthly settlement deltas produced by the ship company subsystem, folded directly
/// into `EconomyLedger` so every single credit reconciles exactly.
#[derive(Debug, Clone, Default)]
pub struct ShipCompanyMonthSettlement {
    pub cashflows: Vec<CashflowLine>,
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn push_tx(sc: &mut ShipCompanyState, date: &str, kind: &str, title: String, cash_delta: f64, detail: String) {
    sc.financial_log.push(CompanyTxRecord {
        date: date.to_string(),
        kind: kind.to_string(),
        title,
        cash_delta: round2(cash_delta),
        detail,
    });
    if sc.financial_log.len() > 48 {
        let excess = sc.financial_log.len() - 48;
        sc.financial_log.drain(0..excess);
    }
}

pub fn material_label(rules: &GameRules, mat_id: &str) -> String {
    if let Some(r) = rules.resource(mat_id) {
        return r.name.clone();
    }
    if let Some(g) = rules.industrial_good(mat_id) {
        return g.name.clone();
    }
    mat_id.to_string()
}

pub fn material_unit_price(state: &WorldState, rules: &GameRules, mat_id: &str) -> f64 {
    state
        .ship_company
        .market_prices
        .get(mat_id)
        .copied()
        .or_else(|| rules.resource(mat_id).map(|r| (r.base_market_price + 1) as f64))
        .or_else(|| rules.industrial_good(mat_id).map(|g| g.base_price))
        .unwrap_or(5.0)
}

/// Compute active engineering bonuses from unlocked early workshop improvements & licensed processes.
pub fn company_engineering_bonuses(state: &WorldState, rules: &GameRules) -> CompanyEngineeringBonuses {
    let mut thermal_bonus = 0.0;
    let mut reliability_add = 0.0;
    for imp_id in &state.ship_company.unlocked_improvements {
        if let Some(def) = rules.workshop_improvement(imp_id) {
            thermal_bonus += def.thermal_bonus;
            reliability_add += def.reliability_bonus;
        }
    }
    CompanyEngineeringBonuses {
        thermal_mult: 1.0 + thermal_bonus,
        reliability_add,
        licensed_processes: state.ship_company.licensed_processes.clone(),
    }
}

/// Pure BOM & inventory settlement preview (exact same math as `start_shipyard_build`),
/// showing L2 parts used, L1/L0 inventory consumed, and exact cash required for spot procurement.
pub fn preview_build_cost(
    state: &WorldState,
    rules: &GameRules,
    blueprint: &ShipBlueprint,
    report: &ShipEngineeringReport,
) -> BuildCostBreakdown {
    let mut parts_used = Vec::new();
    let mut raw_materials_needed: BTreeMap<String, f64> = BTreeMap::new();
    let mut parts_stock_value = 0.0;

    if let Some(hull) = rules.hull(&blueprint.hull_id) {
        for (mat, &qty) in &hull.base_cost_materials {
            *raw_materials_needed.entry(mat.clone()).or_insert(0.0) += qty;
        }
    }

    for (batch_key, &qty_needed) in &report.part_bom {
        let in_stock = state
            .ship_company
            .parts_inventory
            .get(batch_key)
            .copied()
            .unwrap_or(0);
        let use_stock = in_stock.min(qty_needed);
        if let Some((part_id, proc_id)) = batch_key.split_once('@') {
            if let (Some(part), Some(proc)) = (rules.part(part_id), rules.process(proc_id)) {
                let mut unit_mat_val = 0.0;
                for (mat, &m_qty) in &part.base_materials {
                    let q = round2(m_qty * proc.cost_mult);
                    unit_mat_val += round2(q * material_unit_price(state, rules, mat));
                }
                if use_stock > 0 {
                    let tot = round2(unit_mat_val * f64::from(use_stock));
                    parts_stock_value += tot;
                    parts_used.push(MaterialCostLine {
                        id: batch_key.clone(),
                        label: format!("{} [{}]", part.name, proc.name),
                        quantity: f64::from(use_stock),
                        unit_price: round2(unit_mat_val),
                        total_value: tot,
                    });
                }
                let missing_parts = qty_needed - use_stock;
                if missing_parts > 0 {
                    for (mat, &m_qty) in &part.base_materials {
                        *raw_materials_needed.entry(mat.clone()).or_insert(0.0) +=
                            round2(m_qty * proc.cost_mult * f64::from(missing_parts));
                    }
                }
            }
        }
    }

    let mut stock_used = Vec::new();
    let mut procured = Vec::new();
    let mut stock_mat_value = 0.0;
    let mut cash_to_spend = 0.0;

    for (mat, &need_raw) in &raw_materials_needed {
        let need = round2(need_raw);
        let price = material_unit_price(state, rules, mat);
        let have = available_material(state, mat);
        let label = material_label(rules, mat);
        if have + 0.001 >= need {
            let val = round2(need * price);
            stock_mat_value += val;
            stock_used.push(MaterialCostLine {
                id: mat.clone(),
                label,
                quantity: need,
                unit_price: round2(price),
                total_value: val,
            });
        } else {
            let use_have = round2(have.max(0.0));
            if use_have > 0.001 {
                let val = round2(use_have * price);
                stock_mat_value += val;
                stock_used.push(MaterialCostLine {
                    id: mat.clone(),
                    label: label.clone(),
                    quantity: use_have,
                    unit_price: round2(price),
                    total_value: val,
                });
            }
            let short = round2((need - use_have).max(0.0));
            if short > 0.001 {
                let cost = round2(short * price);
                cash_to_spend += cost;
                procured.push(MaterialCostLine {
                    id: mat.clone(),
                    label,
                    quantity: short,
                    unit_price: round2(price),
                    total_value: cost,
                });
            }
        }
    }

    let stock_value_used = round2(parts_stock_value + stock_mat_value);
    let cash_to_spend = round2(cash_to_spend);
    let total_bom_value = round2(stock_value_used + cash_to_spend);

    BuildCostBreakdown {
        total_bom_value,
        parts_used,
        stock_used,
        procured,
        stock_value_used,
        cash_to_spend,
    }
}

pub fn initial_state(
    rules: &GameRules,
    world_pack_id: &str,
    start_date: &str,
    seed: &str,
) -> Result<ShipCompanyState, CoreError> {
    let pack = rules
        .world_pack(world_pack_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("未知世界包: {world_pack_id}")))?;

    let mut industrial_goods = BTreeMap::new();
    for g in &rules.manufacturing.industrial_goods {
        industrial_goods.insert(g.id.clone(), 16.0);
    }

    let mut market_prices = BTreeMap::new();
    for res in &rules.resources {
        if res.tradable {
            let mult = pack.resource_scarcity.get(&res.id).copied().unwrap_or(1.0);
            market_prices.insert(
                res.id.clone(),
                round2(((res.base_market_price + 1) as f64) * mult),
            );
        }
    }
    for g in &rules.manufacturing.industrial_goods {
        let mult = pack.resource_scarcity.get(&g.id).copied().unwrap_or(1.0);
        market_prices.insert(g.id.clone(), round2(g.base_price * mult));
    }

    let mut factions = BTreeMap::new();
    for f in &rules.manufacturing.factions {
        factions.insert(
            f.id.clone(),
            FactionStanding {
                id: f.id.clone(),
                name: f.name.clone(),
                role: f.role.clone(),
                reputation: f.initial_reputation,
                completed_contracts: 0,
            },
        );
    }

    let mut npc_companies = Vec::new();
    for def in &rules.manufacturing.npc_companies {
        let unlocked = vec!["proc_standard".to_string(), "proc_budget_cast".to_string()];
        let rep = rules
            .manufacturing
            .factions
            .iter()
            .map(|f| (f.id.clone(), f.initial_reputation))
            .collect();
        npc_companies.push(NpcCompanyState {
            id: def.id.clone(),
            name: def.name.clone(),
            strategy: def.strategy.clone(),
            tagline: def.tagline.clone(),
            cash: def.starting_cash,
            net_worth: def.starting_cash,
            shipyard_capacity: def.shipyard_capacity,
            rd_points: 0.0,
            unlocked_processes: unlocked,
            licensed_processes: Vec::new(),
            patents_owned: 0,
            royalty_income_total: 0.0,
            royalty_paid_total: 0.0,
            deliveries_by_role: BTreeMap::from([
                ("mining".to_string(), 0),
                ("transport".to_string(), 0),
                ("warship".to_string(), 0),
            ]),
            total_deliveries: 0,
            revenue_total: 0.0,
            active_build_months: 0,
            active_build_reward: 0.0,
            active_build_role: None,
            reputation: rep,
            last_action_note: "公司设立完成，待命接单".into(),
        });
    }

    let ecosystem =
        crate::ecosystem::initial_ecosystem(rules, &pack.id, &market_prices, start_date, seed);
    let macro_economy =
        crate::consumption::initial_macro_economy(rules, &pack.id, &market_prices, seed);
    let mut sc = ShipCompanyState {
        world_pack_id: pack.id.clone(),
        // Tuned so 4-stage builds take ~4 months (1 clear visible stage per month) and match refresh_capacities base.
        shipyard_labor_capacity: 40,
        factory_labor_capacity: 90,
        factory_labor_used_this_month: 0,
        industrial_goods,
        parts_inventory: BTreeMap::new(),
        factory_queue: Vec::new(),
        blueprints: starter_blueprints(start_date),
        contracts_available: Vec::new(),
        contracts_active: Vec::new(),
        shipyard_builds: Vec::new(),
        patents: Vec::new(),
        unlocked_improvements: Vec::new(),
        licensed_processes: Vec::new(),
        factions,
        npc_companies,
        ecosystem,
        corporate_profile: crate::ecosystem::PlayerCorporateProfile::default(),
        macro_economy,
        market_prices,
        monthly_demand_delta: BTreeMap::new(),
        deliveries: Vec::new(),
        financial_log: Vec::new(),
        market_history: Vec::new(),
        contract_seq: 0,
    };

    // Seed initial contract board: 5 physical-gap traceable orders (83.3%) + 1 event-special order (16.7%) -> exact Scheme 3A!
    let mut rng = DeterministicRng::from_label(seed, "init_contracts");
    let starter_seed: &[(&str, &str, &str, &str, &str, &str, &str)] = &[
        (
            "mining",
            "mining_standard",
            "physical_gap",
            "commercial_replacement",
            "belt",
            "home",
            "铸造主矿带老旧廉价矿船维修费超标拆解，船主补订标准矿船（航线 铸造主矿带→总部星系）",
        ),
        (
            "transport",
            "transport_standard",
            "physical_gap",
            "commercial_replacement",
            "meridian_gate",
            "home",
            "子午星语圣港商队干线货轮到龄换新，维持母星与商路运力（航线 子午星语圣港→总部星系）",
        ),
        (
            "warship",
            "warship_standard",
            "physical_gap",
            "naval_attrition",
            "bastion_prime",
            "rim",
            "卡迪亚要塞边境巡弋战损补编，战区海军从独立军费金库立项招标护卫舰",
        ),
        (
            "transport",
            "transport_express",
            "event_special",
            "event_special",
            "silk_nebula",
            "home",
            "【突发特单】圣光星炬幕航电芯片急运专线：临时高溢价快运加急单（防止开局冷场）",
        ),
        (
            "mining",
            "mining_armored_belt",
            "physical_gap",
            "megaproject",
            "pyrite_reach",
            "belt",
            "重大工程「黄铁深空巨型矿港」外环碎石带施工专船招标（含海盗/绿皮威胁装甲要求）",
        ),
        (
            "warship",
            "warship_brawler",
            "physical_gap",
            "megaproject",
            "bastion_prime",
            "rim",
            "重大工程「卡迪亚轨道星堡防线」护航主力舰编队补强招标",
        ),
    ];
    for &(role, arch, src_kind, src_layer, orig, dest, reason) in starter_seed {
        let mut c = generate_contract_with_archetype(rules, &mut sc, role, arch, start_date, &mut rng, 1.0);
        c.source_kind = src_kind.into();
        c.source_layer = src_layer.into();
        c.origin_system = orig.into();
        c.dest_system = dest.into();
        c.route_hops = crate::consumption::route_hop_distance(rules, orig, dest);
        c.trace_reason = reason.into();
        if src_kind == "physical_gap" {
            sc.macro_economy.contracts_physical_total += 1;
        } else {
            sc.macro_economy.contracts_event_total += 1;
        }
        sc.contracts_available.push(c);
    }

    Ok(sc)
}

fn archetypes_for_role(role: &str) -> &'static [&'static str] {
    match role {
        "mining" => &[
            "mining_standard",
            "mining_heavy_rig",
            "mining_armored_belt",
            "mining_bulk_budget",
        ],
        "warship" => &[
            "warship_standard",
            "warship_interceptor",
            "warship_brawler",
            "warship_long_patrol",
        ],
        _ => &[
            "transport_standard",
            "transport_long_haul",
            "transport_express",
            "transport_convoy_armored",
        ],
    }
}

fn pick_diverse_role_and_archetype<'a>(
    pack: &'a sc_data::WorldPackDef,
    existing: &[ShipContract],
    rng: &mut DeterministicRng,
) -> (&'a str, &'static str) {
    // Count how many open contracts already exist per role to prevent homogeneous flooding.
    let roles = ["mining", "transport", "warship"];
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for r in roles {
        counts.insert(r, existing.iter().filter(|c| c.role == r).count());
    }

    // Build weighted pool penalizing roles that already have >= 2 open offers.
    let mut weighted: Vec<(&str, u32)> = Vec::new();
    for &r in &roles {
        let base_w = pack.contract_weights.get(r).copied().unwrap_or(30).max(5);
        let cnt = counts.get(r).copied().unwrap_or(0);
        let w = match cnt {
            0 => base_w * 3, // strongly ensure all 3 roles appear
            1 => base_w,
            2 => (base_w / 4).max(3),
            _ => 1,
        };
        weighted.push((r, w));
    }
    let total: u32 = weighted.iter().map(|(_, w)| *w).sum();
    let mut roll = rng.randrange(total.max(1));
    let mut chosen_role = "transport";
    for &(r, w) in &weighted {
        if roll < w {
            chosen_role = r;
            break;
        }
        roll -= w;
    }

    // Pick an archetype not already present on the board for this role.
    let all_archs = archetypes_for_role(chosen_role);
    let unused: Vec<&'static str> = all_archs
        .iter()
        .copied()
        .filter(|a| !existing.iter().any(|c| c.role == chosen_role && c.archetype == *a))
        .collect();
    let pool = if unused.is_empty() { all_archs } else { &unused };
    let chosen_arch = pool[rng.randrange(pool.len() as u32) as usize];

    (chosen_role, chosen_arch)
}

pub fn generate_contract_for_role(
    rules: &GameRules,
    sc: &mut ShipCompanyState,
    role: &str,
    date: &str,
    rng: &mut DeterministicRng,
    lua_reward_mult: f64,
) -> ShipContract {
    let archs = archetypes_for_role(role);
    let unused: Vec<&'static str> = archs
        .iter()
        .copied()
        .filter(|a| !sc.contracts_available.iter().any(|c| c.role == role && c.archetype == *a))
        .collect();
    let pool = if unused.is_empty() { archs } else { &unused };
    let arch = pool[rng.randrange(pool.len() as u32) as usize];
    generate_contract_with_archetype(rules, sc, role, arch, date, rng, lua_reward_mult)
}

pub fn generate_contract_with_archetype(
    rules: &GameRules,
    sc: &mut ShipCompanyState,
    role: &str,
    archetype: &str,
    date: &str,
    rng: &mut DeterministicRng,
    lua_reward_mult: f64,
) -> ShipContract {
    sc.contract_seq += 1;
    let seq = sc.contract_seq;
    let pack = rules
        .world_pack(&sc.world_pack_id)
        .unwrap_or(&rules.world_packs[0]);
    let am = pack.acceptance_modifiers.get(role);

    let (faction_id, title_prefix, tags, client_brief, base_req, base_reward, deadline, rep_reward, extra_rd): (
        &str,
        &str,
        Vec<&str>,
        &str,
        ContractRequirements,
        f64,
        u32,
        i32,
        (&str, f64),
    ) = match archetype {
        "mining_heavy_rig" => (
            "mining_guild",
            "深层重载采矿船定制单",
            vec!["高功率", "大矿舱", "高溢价"],
            "外环富矿带要求更高开采功率与更大矿仓，适合双采矿机或精锻轻量化方案。",
            ContractRequirements {
                role: "mining".into(),
                min_cargo: 75.0,
                min_mining: 56.0,
                min_firepower: 0.0,
                min_armor: 10.0,
                min_accel: 7.5,
                min_delta_v: 760.0,
                min_reliability: 76.0,
            },
            465.0,
            11,
            8,
            ("engineering", 85.0),
        ),
        "mining_armored_belt" => (
            "mining_guild",
            "高危碎石带装甲矿船单",
            vec!["重防护", "高可靠"],
            "微陨石与劫掠者频繁出没，矿企愿为加厚外壁装甲的矿船支付高额溢价。",
            ContractRequirements {
                role: "mining".into(),
                min_cargo: 40.0,
                min_mining: 45.0,
                min_firepower: 0.0,
                min_armor: 24.0,
                min_accel: 7.2,
                min_delta_v: 720.0,
                min_reliability: 78.0,
            },
            455.0,
            11,
            8,
            ("engineering", 75.0),
        ),
        "mining_bulk_budget" => (
            "mining_guild",
            "外环平价矿船加急单",
            vec!["平价走量", "工期紧"],
            "低预算矿站急需一批能跑起来的入门矿船，要求宽松但交期紧凑，适合廉价模压工艺。",
            ContractRequirements {
                role: "mining".into(),
                min_cargo: 40.0,
                min_mining: 42.0,
                min_firepower: 0.0,
                min_armor: 6.0,
                min_accel: 7.2,
                min_delta_v: 700.0,
                min_reliability: 68.0,
            },
            345.0,
            7,
            5,
            ("engineering", 50.0),
        ),
        "mining_standard" => (
            "mining_guild",
            "小行星标准采掘船采购单",
            vec!["标准制式", "稳健回款"],
            "矿业联盟常规扩编采购，指标均衡，初始蓝图即可直接承接。",
            ContractRequirements {
                role: "mining".into(),
                min_cargo: 40.0,
                min_mining: 45.0,
                min_firepower: 0.0,
                min_armor: 8.0,
                min_accel: 8.0,
                min_delta_v: 800.0,
                min_reliability: 74.0,
            },
            395.0,
            10,
            6,
            ("engineering", 65.0),
        ),
        "transport_long_haul" => (
            "transit_consortium",
            "跨星域远洋干线货船单",
            vec!["长航程 Δv", "高回报"],
            "深空跨系冷链专线要求极高满载 Delta-v，需增配燃料舱或采用轻量化工艺减重。",
            ContractRequirements {
                role: "transport".into(),
                min_cargo: 170.0,
                min_mining: 0.0,
                min_firepower: 0.0,
                min_armor: 14.0,
                min_accel: 8.5,
                min_delta_v: 840.0,
                min_reliability: 78.0,
            },
            545.0,
            12,
            9,
            ("society", 70.0),
        ),
        "transport_express" => (
            "transit_consortium",
            "高加速精密快运急单",
            vec!["高加速急单", "高溢价"],
            "高价值医疗与芯片急运线要求高推重比快速变轨，可适当缩减货舱换取加速度。",
            ContractRequirements {
                role: "transport".into(),
                min_cargo: 100.0,
                min_mining: 0.0,
                min_firepower: 0.0,
                min_armor: 14.0,
                min_accel: 12.2,
                min_delta_v: 720.0,
                min_reliability: 78.0,
            },
            515.0,
            8,
            8,
            ("engineering", 65.0),
        ),
        "transport_convoy_armored" => (
            "transit_consortium",
            "武装护航商船特许单",
            vec!["武装商船", "重甲"],
            "危险航道商队要求货船在武器挂架加装自卫轨炮并强化外壁装甲，单价极高。",
            ContractRequirements {
                role: "transport".into(),
                min_cargo: 100.0,
                min_mining: 0.0,
                min_firepower: 35.0,
                min_armor: 32.0,
                min_accel: 8.5,
                min_delta_v: 620.0,
                min_reliability: 78.0,
            },
            590.0,
            12,
            10,
            ("physics", 60.0),
        ),
        "warship_interceptor" => (
            "sector_navy",
            "高速截击护卫舰急单",
            vec!["高加速", "长航程"],
            "海军快速反应中队要求极高机动加速与追击航程，可适度减轻装甲换取推重比。",
            ContractRequirements {
                role: "warship".into(),
                min_cargo: 0.0,
                min_mining: 0.0,
                min_firepower: 72.0,
                min_armor: 36.0,
                min_accel: 14.5,
                min_delta_v: 880.0,
                min_reliability: 78.0,
            },
            640.0,
            10,
            9,
            ("physics", 75.0),
        ),
        "warship_brawler" => (
            "sector_navy",
            "重甲破交主力护航舰单",
            vec!["重甲", "高火力", "军工高溢价"],
            "要塞防线需要抗揍的高防护重炮护航舰，需结合重型装甲与军规工艺或龙骨强化。",
            ContractRequirements {
                role: "warship".into(),
                min_cargo: 0.0,
                min_mining: 0.0,
                min_firepower: 82.0,
                min_armor: 60.0,
                min_accel: 10.8,
                min_delta_v: 680.0,
                min_reliability: 80.0,
            },
            710.0,
            13,
            11,
            ("physics", 85.0),
        ),
        "warship_long_patrol" => (
            "sector_navy",
            "深空远巡防卫舰采购单",
            vec!["深空远巡", "高可靠"],
            "长期脱离补给站巡弋星区边境，对航程与综合可靠性有严苛要求。",
            ContractRequirements {
                role: "warship".into(),
                min_cargo: 0.0,
                min_mining: 0.0,
                min_firepower: 75.0,
                min_armor: 46.0,
                min_accel: 12.0,
                min_delta_v: 900.0,
                min_reliability: 84.0,
            },
            670.0,
            12,
            10,
            ("engineering", 80.0),
        ),
        "warship_standard" => (
            "sector_navy",
            "星区护航战船制式军工单",
            vec!["军工制式", "双学科研发"],
            "星区海军标准护航舰换装采购，兼顾火力、装甲与机动。",
            ContractRequirements {
                role: "warship".into(),
                min_cargo: 0.0,
                min_mining: 0.0,
                min_firepower: 75.0,
                min_armor: 46.0,
                min_accel: 12.0,
                min_delta_v: 750.0,
                min_reliability: 76.0,
            },
            560.0,
            12,
            8,
            ("physics", 60.0),
        ),
        _ => (
            "transit_consortium",
            "星际干线标准货船订单",
            vec!["干线标准", "大货舱"],
            "环宇航运商会主力货运航线补船，看重货舱容量与稳定航程。",
            ContractRequirements {
                role: "transport".into(),
                min_cargo: 180.0,
                min_mining: 0.0,
                min_firepower: 0.0,
                min_armor: 14.0,
                min_accel: 9.0,
                min_delta_v: 680.0,
                min_reliability: 76.0,
            },
            510.0,
            11,
            7,
            ("society", 50.0),
        ),
    };

    let jitter = 0.94 + (f64::from(rng.randrange(13)) / 100.0); // 0.94 .. 1.06
    let mut req = base_req;
    let mut pack_reward_mult = 1.0;
    if let Some(m) = am {
        req.min_armor = round2(req.min_armor + m.min_armor_add);
        req.min_accel = round2(req.min_accel * m.min_accel_mult);
        req.min_delta_v = round2(req.min_delta_v * m.min_delta_v_mult);
        req.min_reliability = round2((req.min_reliability + m.min_reliability_add).min(95.0));
        pack_reward_mult = m.reward_mult;
    }

    let rep = sc.factions.get(faction_id).map(|f| f.reputation).unwrap_or(0);
    let rep_bonus = 1.0 + (f64::from(rep.clamp(-50, 100)) * 0.002);
    let polity_pp = sc
        .macro_economy
        .polities
        .iter()
        .find(|p| p.faction_id.as_deref() == Some(faction_id))
        .map(|p| p.purchasing_power_mult)
        .unwrap_or(1.0);
    let reward_trade = round2(
        base_reward * pack_reward_mult * lua_reward_mult * polity_pp * jitter * rep_bonus,
    );
    let penalty_trade = round2(reward_trade * 0.25);

    let faction_name = sc
        .factions
        .get(faction_id)
        .map(|f| f.name.clone())
        .unwrap_or_else(|| faction_id.to_string());

    let mut rd_reward = BTreeMap::new();
    rd_reward.insert("engineering".into(), 50.0);
    *rd_reward.entry(extra_rd.0.into()).or_insert(0.0) = extra_rd.1;

    let (default_orig, default_dest) = match role {
        "mining" => ("belt", "home"),
        "warship" => ("bastion_prime", "rim"),
        _ => ("meridian_gate", "home"),
    };
    let default_hops = crate::consumption::route_hop_distance(rules, default_orig, default_dest);

    ShipContract {
        id: format!("ctr_{seq}"),
        faction_id: faction_id.into(),
        faction_name,
        title: format!("{title_prefix} #{seq}"),
        role: role.into(),
        archetype: archetype.into(),
        tags: tags.into_iter().map(str::to_string).collect(),
        client_brief: client_brief.into(),
        world_pack_id: sc.world_pack_id.clone(),
        created_on: date.into(),
        deadline_months: deadline,
        months_remaining: deadline,
        days_remaining: deadline * DAYS_PER_MONTH,
        reward_trade,
        penalty_trade,
        rd_reward,
        reputation_reward: rep_reward,
        requirements: req,
        source_kind: "physical_gap".into(),
        source_layer: "pop_logistics".into(),
        origin_system: default_orig.into(),
        dest_system: default_dest.into(),
        route_hops: default_hops,
        trace_reason: format!("{faction_id} 常规运力缺口补编"),
    }
}

/// Convert a real physical-gap record (1A commercial scrap, naval attrition, megaproject) into a
/// traceable L3 ShipContract with route-derived Δv and piracy-derived armor requirements.
fn generate_contract_from_gap(
    rules: &GameRules,
    sc: &mut ShipCompanyState,
    gap: crate::consumption::PendingShipGap,
    date: &str,
    rng: &mut DeterministicRng,
    lua_reward_mult: f64,
) -> ShipContract {
    let archs = archetypes_for_role(&gap.role);
    let unused: Vec<&'static str> = archs
        .iter()
        .copied()
        .filter(|a| !sc.contracts_available.iter().any(|c| c.role == gap.role && c.archetype == *a))
        .collect();
    let pool = if unused.is_empty() { archs } else { &unused };
    let arch = if gap.source_layer == "naval_attrition" && gap.urgency >= 1.25 {
        "warship_interceptor"
    } else if gap.source_layer == "commercial_replacement" && gap.route_hops >= 3 {
        if gap.role == "transport" { "transport_long_haul" } else { "mining_heavy_rig" }
    } else if gap.piracy_threat >= 0.7 && gap.role == "mining" {
        "mining_armored_belt"
    } else {
        pool[rng.randrange(pool.len() as u32) as usize]
    };

    let mut c = generate_contract_with_archetype(
        rules,
        sc,
        &gap.role,
        arch,
        date,
        rng,
        lua_reward_mult * gap.urgency.clamp(0.92, 1.25),
    );
    // Apply physical route distance -> Δv & route piracy threat -> armor tweaks (bounded cleanly)
    if gap.route_hops >= 3 {
        c.requirements.min_delta_v = round2((c.requirements.min_delta_v + f64::from(gap.route_hops - 2) * 35.0).min(960.0));
    }
    if gap.piracy_threat >= 0.65 && gap.role != "warship" {
        c.requirements.min_armor = round2((c.requirements.min_armor + (gap.piracy_threat - 0.55) * 14.0).min(56.0));
    }
    if gap.source_layer == "naval_attrition" && gap.urgency >= 1.2 {
        c.tags.push("战损加急".into());
        c.deadline_months = c.deadline_months.saturating_sub(1).max(7);
        c.months_remaining = c.deadline_months;
        c.days_remaining = c.deadline_months * DAYS_PER_MONTH;
    }
    c.source_kind = "physical_gap".into();
    c.source_layer = gap.source_layer;
    c.origin_system = gap.origin_system;
    c.dest_system = gap.dest_system;
    c.route_hops = gap.route_hops;
    c.trace_reason = gap.reason;
    sc.macro_economy.contracts_physical_total += 1;
    c
}

/// Generate a 15-25% Event / Special Order (preventing early-game dry spells & adding narrative spikes).
fn generate_event_special_contract(
    rules: &GameRules,
    sc: &mut ShipCompanyState,
    date: &str,
    rng: &mut DeterministicRng,
    lua_reward_mult: f64,
) -> ShipContract {
    let specials: &[(&str, &str, &str, &str, &str)] = &[
        ("transport", "transport_express", "silk_nebula", "home", "【突发特单】星区航电芯片断供抢运：客户追加 12% 紧急交付溢价"),
        ("mining", "mining_heavy_rig", "cinder_rift", "home", "【突发特单】余烬小行星带发现高纯稀土矿脉，矿企临时加购特种矿船"),
        ("warship", "warship_interceptor", "bastion_prime", "ashen_march", "【突发特单】亚空间裂隙前沿侦测到混沌侦察舰，战区急召高速截击舰"),
        ("transport", "transport_convoy_armored", "meridian_gate", "rim", "【突发特单】星语商团高价值圣物专列招标武装护航商船"),
    ];
    let (role, arch, orig, dest, reason) = specials[rng.randrange(specials.len() as u32) as usize];
    let mut c = generate_contract_with_archetype(rules, sc, role, arch, date, rng, lua_reward_mult * 1.08);
    c.source_kind = "event_special".into();
    c.source_layer = "event_special".into();
    c.origin_system = orig.into();
    c.dest_system = dest.into();
    c.route_hops = crate::consumption::route_hop_distance(rules, orig, dest);
    c.trace_reason = reason.into();
    if !c.tags.iter().any(|t| t == "突发特单") {
        c.tags.push("突发特单".into());
    }
    sc.macro_economy.contracts_event_total += 1;
    c
}

/// Layer 0 -> Layer 1 manufacturing: deduct base resources and enqueue a daily machine job.
pub fn produce_industrial_good(
    state: &mut WorldState,
    rules: &GameRules,
    good_id: &str,
    quantity: u32,
) -> Result<(), CoreError> {
    if quantity == 0 || quantity > 500 {
        return Err(CoreError::InvalidAction("加工数量须为 1~500".into()));
    }
    if state.ship_company.factory_queue.len() >= 12 {
        return Err(CoreError::InvalidAction("产线排产队列已满（最多同时排入 12 项）".into()));
    }
    let def = rules
        .industrial_good(good_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("未知工业品: {good_id}")))?;
    let labor_need = def.labor_hours * quantity;

    for (res, &amt) in &def.inputs {
        let need = Milli::from_f64(amt * f64::from(quantity));
        let have = state.resources.get(res).copied().unwrap_or(Milli::ZERO);
        if have < need {
            return Err(CoreError::InvalidAction(format!(
                "原料 {} 不足（需要 {:.1}，当前 {:.1}）",
                material_label(rules, res),
                need.to_f64(),
                have.to_f64()
            )));
        }
    }
    let mut consumed_parts = Vec::new();
    for (res, &amt) in &def.inputs {
        let tot = round2(amt * f64::from(quantity));
        let entry = state.resources.entry(res.clone()).or_insert(Milli::ZERO);
        *entry -= Milli::from_f64(tot);
        *state
            .ship_company
            .monthly_demand_delta
            .entry(res.clone())
            .or_insert(0.0) += tot;
        consumed_parts.push(format!("{} -{:.1}", material_label(rules, res), tot));
    }

    let date = state.date.clone();
    state.ship_company.factory_queue.push(FactoryJob {
        id: format!("fac_{}", &Uuid::new_v4().simple().to_string()[..8]),
        kind: "layer1".into(),
        machine_id: good_id.to_string(),
        item_id: good_id.to_string(),
        process_id: None,
        label: def.name.clone(),
        quantity,
        total_labor: f64::from(labor_need),
        completed_labor: 0.0,
        started_on: date.clone(),
    });

    push_tx(
        &mut state.ship_company,
        &date,
        "layer1_mfg",
        format!("产线投料加工 {} ×{}", def.name, quantity),
        0.0,
        format!("消耗 {} · 排产工时 {}h（按日推进完工入库）", consumed_parts.join("、"), labor_need),
    );
    Ok(())
}

/// Layer 1 -> Layer 2 manufacturing: deduct inputs and enqueue a daily process-differentiated part job.
pub fn produce_ship_part(
    state: &mut WorldState,
    rules: &GameRules,
    part_id: &str,
    process_id: &str,
    quantity: u32,
) -> Result<(), CoreError> {
    if quantity == 0 || quantity > 100 {
        return Err(CoreError::InvalidAction("零部件排产数量须为 1~100".into()));
    }
    if state.ship_company.factory_queue.len() >= 12 {
        return Err(CoreError::InvalidAction("产线排产队列已满（最多同时排入 12 项）".into()));
    }
    let part = rules
        .part(part_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("未知零部件: {part_id}")))?;
    let proc = rules
        .process(process_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("未知制造工艺: {process_id}")))?;

    if let Some(ref pre) = part.prerequisite_rd {
        if !state.rd.completed.contains(pre) {
            return Err(CoreError::InvalidAction(format!(
                "部件「{}」需先完成研发课题 {pre}",
                part.name
            )));
        }
    }
    if let Some(ref pre) = proc.prerequisite_rd {
        let licensed = state.ship_company.licensed_processes.contains(&proc.id);
        if !state.rd.completed.contains(pre) && !licensed {
            return Err(CoreError::InvalidAction(format!(
                "工艺「{}」需先完成研发课题 {pre} 或购买专利授权",
                proc.name
            )));
        }
    }

    let labor_need = (f64::from(part.labor_hours * quantity) * proc.labor_mult).round() as u32;

    for (mat, &qty) in &part.base_materials {
        let need = round2(qty * proc.cost_mult * f64::from(quantity));
        let have = available_material(state, mat);
        if have + 0.001 < need {
            return Err(CoreError::InvalidAction(format!(
                "材料 {} 不足（需要 {need:.1}，当前 {have:.1}）",
                material_label(rules, mat)
            )));
        }
    }
    let mut consumed_parts = Vec::new();
    for (mat, &qty) in &part.base_materials {
        let need = round2(qty * proc.cost_mult * f64::from(quantity));
        consume_material(state, mat, need);
        *state
            .ship_company
            .monthly_demand_delta
            .entry(mat.clone())
            .or_insert(0.0) += need;
        consumed_parts.push(format!("{} -{:.1}", material_label(rules, mat), need));
    }

    let date = state.date.clone();
    state.ship_company.factory_queue.push(FactoryJob {
        id: format!("fac_{}", &Uuid::new_v4().simple().to_string()[..8]),
        kind: "layer2".into(),
        machine_id: "parts".into(),
        item_id: part_id.to_string(),
        process_id: Some(process_id.to_string()),
        label: format!("{} [{}]", part.name, proc.name),
        quantity,
        total_labor: f64::from(labor_need.max(4)),
        completed_labor: 0.0,
        started_on: date.clone(),
    });

    push_tx(
        &mut state.ship_company,
        &date,
        "layer2_mfg",
        format!("产线排产 {} [{}] ×{}", part.name, proc.name, quantity),
        0.0,
        format!("消耗 {} · 排产工时 {}h（按日推进完工入库）", consumed_parts.join("、"), labor_need),
    );
    Ok(())
}

fn available_material(state: &WorldState, mat: &str) -> f64 {
    if let Some(&v) = state.ship_company.industrial_goods.get(mat) {
        v
    } else {
        state
            .resources
            .get(mat)
            .map(|m| m.to_f64())
            .unwrap_or(0.0)
    }
}

fn consume_material(state: &mut WorldState, mat: &str, amount: f64) {
    if let Some(v) = state.ship_company.industrial_goods.get_mut(mat) {
        *v = (*v - amount).max(0.0);
    } else if let Some(m) = state.resources.get_mut(mat) {
        *m = m.saturating_sub(Milli::from_f64(amount));
    }
}

pub fn save_blueprint(
    state: &mut WorldState,
    rules: &GameRules,
    mut blueprint: ShipBlueprint,
) -> Result<(), CoreError> {
    if blueprint.name.trim().is_empty() {
        return Err(CoreError::InvalidAction("蓝图名称不能为空".into()));
    }
    let bonuses = company_engineering_bonuses(state, rules);
    let report = evaluate_blueprint_with_bonuses(
        rules,
        &blueprint,
        Some(&state.rd.completed),
        Some(&state.ship_company.market_prices),
        &bonuses,
    );
    if !report.valid {
        return Err(CoreError::InvalidAction(format!(
            "蓝图工程校验未通过：{}",
            report.errors.join("；")
        )));
    }
    if blueprint.id.trim().is_empty() {
        blueprint.id = format!("bp_{}", &Uuid::new_v4().simple().to_string()[..8]);
    }
    if blueprint.created_on.is_empty() {
        blueprint.created_on = state.date.clone();
    }
    if let Some(existing) = state
        .ship_company
        .blueprints
        .iter_mut()
        .find(|b| b.id == blueprint.id)
    {
        if existing.hull_id == blueprint.hull_id && existing.slots == blueprint.slots {
            existing.name = blueprint.name;
        } else {
            blueprint.maturity = 0;
            blueprint.built_count = 0;
            blueprint.prototype_tested = false;
            *existing = blueprint;
        }
    } else {
        state.ship_company.blueprints.push(blueprint);
    }
    Ok(())
}

pub fn accept_contract(state: &mut WorldState, contract_id: &str) -> Result<(), CoreError> {
    if state.ship_company.contracts_active.len() >= 4 {
        return Err(CoreError::InvalidAction("最多同时承接 4 份活跃造船订单".into()));
    }
    let idx = state
        .ship_company
        .contracts_available
        .iter()
        .position(|c| c.id == contract_id)
        .ok_or_else(|| CoreError::InvalidAction("找不到指定市场订单".into()))?;
    let contract = state.ship_company.contracts_available.remove(idx);
    state.ship_company.contracts_active.push(contract);
    Ok(())
}

/// Start building a ship in the shipyard (either to fulfill an active contract or as a prototype run).
/// Records a complete, transparent BOM / stock / spot-procurement breakdown on the build job.
pub fn start_shipyard_build(
    state: &mut WorldState,
    rules: &GameRules,
    blueprint_id: &str,
    contract_id: Option<&str>,
    auto_procure: bool,
) -> Result<(), CoreError> {
    let bp = state
        .ship_company
        .blueprints
        .iter()
        .find(|b| b.id == blueprint_id)
        .cloned()
        .ok_or_else(|| CoreError::InvalidAction("找不到指定飞船蓝图".into()))?;

    let bonuses = company_engineering_bonuses(state, rules);
    let report = evaluate_blueprint_with_bonuses(
        rules,
        &bp,
        Some(&state.rd.completed),
        Some(&state.ship_company.market_prices),
        &bonuses,
    );
    if !report.valid {
        return Err(CoreError::InvalidAction(format!(
            "蓝图不满足工程约束：{}",
            report.errors.join("；")
        )));
    }

    if let Some(cid) = contract_id {
        let contract = state
            .ship_company
            .contracts_active
            .iter()
            .find(|c| c.id == cid)
            .ok_or_else(|| CoreError::InvalidAction("请先承接该订单再安排船坞排产".into()))?;
        if state
            .ship_company
            .shipyard_builds
            .iter()
            .any(|b| b.contract_id.as_deref() == Some(cid))
        {
            return Err(CoreError::InvalidAction("该订单已有在建飞船排产".into()));
        }
        let check = check_contract_acceptance(&report, &contract.requirements);
        if !check.passed {
            return Err(CoreError::InvalidAction(format!(
                "蓝图「{}」未通过该订单验收标准：{}",
                bp.name,
                check.reasons.join("；")
            )));
        }
    }

    let breakdown = preview_build_cost(state, rules, &bp, &report);

    if !breakdown.procured.is_empty() && !auto_procure {
        let missing_txt = breakdown
            .procured
            .iter()
            .map(|l| format!("{} {:.1}", l.label, l.quantity))
            .collect::<Vec<_>>()
            .join("、");
        return Err(CoreError::InvalidAction(format!(
            "备料不足：缺少 {missing_txt}（可先自行加工或勾选自动补采）"
        )));
    }

    let trade_have = state
        .resources
        .get("trade")
        .map(|m| m.to_f64())
        .unwrap_or(0.0);
    if breakdown.cash_to_spend > trade_have + 0.001 {
        return Err(CoreError::InvalidAction(format!(
            "贸易信用不足以补购缺口材料（需 {:.2}，现有 {:.2}）",
            breakdown.cash_to_spend, trade_have
        )));
    }

    // Commit deductions atomically matching `breakdown`.
    for line in &breakdown.parts_used {
        let qty = line.quantity.round() as u32;
        if let Some(cur) = state.ship_company.parts_inventory.get_mut(&line.id) {
            *cur = cur.saturating_sub(qty);
            if *cur == 0 {
                state.ship_company.parts_inventory.remove(&line.id);
            }
        }
    }
    for line in &breakdown.stock_used {
        consume_material(state, &line.id, line.quantity);
        *state
            .ship_company
            .monthly_demand_delta
            .entry(line.id.clone())
            .or_insert(0.0) += line.quantity;
    }
    for line in &breakdown.procured {
        *state
            .ship_company
            .monthly_demand_delta
            .entry(line.id.clone())
            .or_insert(0.0) += line.quantity * 1.25;
    }
    if breakdown.cash_to_spend > 0.0 {
        if let Some(t) = state.resources.get_mut("trade") {
            *t = t.saturating_sub(Milli::from_f64(breakdown.cash_to_spend));
        }
    }

    let job_id = format!("build_{}", &Uuid::new_v4().simple().to_string()[..8]);
    let is_prototype = contract_id.is_none() || !bp.prototype_tested;
    let specs_summary = ShipSpecsSummary {
        dry_mass: report.dry_mass,
        wet_mass: report.wet_mass,
        acceleration_ms2: report.acceleration_ms2,
        delta_v_ms: report.delta_v_ms,
        armor: report.armor,
        reliability: report.reliability,
        cargo_capacity: report.cargo_capacity,
        mining_power: report.mining_power,
        firepower: report.firepower,
    };

    let stock_desc = breakdown
        .stock_used
        .iter()
        .map(|l| format!("{}×{:.1}", l.label, l.quantity))
        .collect::<Vec<_>>()
        .join("、");
    let buy_desc = if breakdown.procured.is_empty() {
        "无需现金补采".to_string()
    } else {
        breakdown
            .procured
            .iter()
            .map(|l| format!("{}×{:.1}(-{:.2})", l.label, l.quantity, l.total_value))
            .collect::<Vec<_>>()
            .join("、")
    };
    let date = state.date.clone();
    push_tx(
        &mut state.ship_company,
        &date,
        "shipyard_start",
        format!("船坞入坞排产「{}」", bp.name),
        -breakdown.cash_to_spend,
        format!(
            "总料值 {:.2} = 库存抵扣 {:.2}（{}）+ 现金补采 {:.2}（{}）",
            breakdown.total_bom_value,
            breakdown.stock_value_used,
            if stock_desc.is_empty() { "预制件" } else { &stock_desc },
            breakdown.cash_to_spend,
            buy_desc
        ),
    );

    let init_stage_note = format!(
        "{} · 阶段 1/4【{}】入坞备料完毕（总料值 {:.2}，现金补采 {:.2}）",
        date, BUILD_STAGES[0], breakdown.total_bom_value, breakdown.cash_to_spend
    );

    state.ship_company.shipyard_builds.push(ShipyardBuildJob {
        id: job_id,
        blueprint_id: bp.id,
        blueprint_name: bp.name,
        hull_id: bp.hull_id,
        role: report.role,
        slots_snapshot: bp.slots,
        contract_id: contract_id.map(str::to_string),
        is_prototype,
        total_labor: report.total_labor_hours,
        completed_labor: 0,
        completed_labor_exact: 0.0,
        stage_index: 0,
        stage_name: BUILD_STAGES[0].into(),
        started_on: date,
        months_elapsed: 0,
        days_elapsed: 0,
        material_cost_paid: breakdown.cash_to_spend,
        cost_breakdown: breakdown,
        specs_summary,
        stage_history: vec![init_stage_note],
    });

    Ok(())
}

/// Turn-1 playable early workshop improvement: immediately improves factory/shipyard/ships
/// AND registers a player-owned utility patent that NPC companies can license for monthly royalties.
pub fn unlock_workshop_improvement(
    state: &mut WorldState,
    rules: &GameRules,
    improvement_id: &str,
) -> Result<(), CoreError> {
    let def = rules
        .workshop_improvement(improvement_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("未知工艺改良项目: {improvement_id}")))?;
    if state
        .ship_company
        .unlocked_improvements
        .contains(&def.id)
    {
        return Err(CoreError::InvalidAction("该厂房工艺改良已完成落地".into()));
    }

    let trade_cost = Milli::from_f64(def.cost_trade);
    let trade_have = state.resources.get("trade").copied().unwrap_or(Milli::ZERO);
    if trade_have < trade_cost {
        return Err(CoreError::InvalidAction(format!(
            "贸易信用不足（需 {:.2}，现有 {:.2}）",
            def.cost_trade,
            trade_have.to_f64()
        )));
    }
    for (mat, &qty) in &def.cost_materials {
        let have = available_material(state, mat);
        if have + 0.001 < qty {
            return Err(CoreError::InvalidAction(format!(
                "材料 {} 不足（需要 {:.1}，当前 {:.1}）",
                material_label(rules, mat),
                qty,
                have
            )));
        }
    }

    // Deduct cash + materials.
    state.resources.insert("trade".into(), trade_have - trade_cost);
    let mut mat_notes = Vec::new();
    for (mat, &qty) in &def.cost_materials {
        consume_material(state, mat, qty);
        mat_notes.push(format!("{} -{:.1}", material_label(rules, mat), qty));
    }

    state.ship_company.unlocked_improvements.push(def.id.clone());

    // Immediately register as a player-owned Utility Patent so NPCs can license it!
    if !state
        .ship_company
        .patents
        .iter()
        .any(|p| p.process_id == def.id)
    {
        // Sign the best-matching NPC company immediately as first pilot licensee when cash allows.
        let mut initial_licensees = Vec::new();
        if let Some(npc) = state.ship_company.npc_companies.first() {
            initial_licensees.push(npc.id.clone());
        }
        state.ship_company.patents.push(PatentRecord {
            id: format!("pat_{}", &Uuid::new_v4().simple().to_string()[..8]),
            owner_id: "player".into(),
            owner_name: state.company_name.clone(),
            process_id: def.id.clone(),
            process_name: def.name.clone(),
            kind: "workshop".into(),
            registered_on: state.date.clone(),
            royalty_per_month: def.royalty_per_month,
            licensees: initial_licensees,
            total_royalties_earned: 0.0,
        });
    }

    // Refresh capacities immediately so UI reflects bonus right away.
    refresh_capacities(state);

    let date = state.date.clone();
    push_tx(
        &mut state.ship_company,
        &date,
        "workshop_improvement",
        format!("落地实用专利「{}」", def.name),
        -def.cost_trade,
        format!(
            "投入贸易信用 {:.2}{}",
            def.cost_trade,
            if mat_notes.is_empty() {
                String::new()
            } else {
                format!(" + {}", mat_notes.join("、"))
            }
        ),
    );
    Ok(())
}

/// Register a patent on an unlocked tier-2 manufacturing process to collect monthly NPC licensing royalties.
pub fn register_patent(
    state: &mut WorldState,
    rules: &GameRules,
    process_id: &str,
) -> Result<(), CoreError> {
    let proc = rules
        .process(process_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("未知工艺配方: {process_id}")))?;
    if !proc.patentable {
        return Err(CoreError::InvalidAction(
            "标准/廉价基础工艺属于公有技术，不可申请专利".into(),
        ));
    }
    if let Some(ref pre) = proc.prerequisite_rd {
        if !state.rd.completed.contains(pre) {
            return Err(CoreError::InvalidAction(
                "尚未完成该工艺的研发课题，无法登记专利".into(),
            ));
        }
    }
    if state
        .ship_company
        .patents
        .iter()
        .any(|p| p.process_id == process_id)
    {
        return Err(CoreError::InvalidAction("该工艺技术已存在登记专利".into()));
    }

    let filing_fee = Milli::from_int(80);
    let trade_have = state.resources.get("trade").copied().unwrap_or(Milli::ZERO);
    if trade_have < filing_fee {
        return Err(CoreError::InvalidAction(
            "专利注册需 80.00 贸易信用，当前资金不足".into(),
        ));
    }
    state.resources.insert("trade".into(), trade_have - filing_fee);

    state.ship_company.patents.push(PatentRecord {
        id: format!("pat_{}", &Uuid::new_v4().simple().to_string()[..8]),
        owner_id: "player".into(),
        owner_name: state.company_name.clone(),
        process_id: proc.id.clone(),
        process_name: proc.name.clone(),
        kind: "process".into(),
        registered_on: state.date.clone(),
        royalty_per_month: proc.royalty_per_month,
        licensees: Vec::new(),
        total_royalties_earned: 0.0,
    });

    let date = state.date.clone();
    push_tx(
        &mut state.ship_company,
        &date,
        "patent_register",
        format!("注册核心工艺专利「{}」", proc.name),
        -80.0,
        format!("月度对外授权费 {:.2}/家", proc.royalty_per_month),
    );
    Ok(())
}

/// Player licenses an NPC-held process patent to use that process immediately in design & production.
pub fn license_patent(
    state: &mut WorldState,
    rules: &GameRules,
    patent_id: &str,
) -> Result<(), CoreError> {
    let pat = state
        .ship_company
        .patents
        .iter_mut()
        .find(|p| p.id == patent_id)
        .ok_or_else(|| CoreError::InvalidAction("找不到指定专利记录".into()))?;
    if pat.owner_id == "player" {
        return Err(CoreError::InvalidAction("本公司已是该专利持有人".into()));
    }
    if pat.kind != "process" || rules.process(&pat.process_id).is_none() {
        return Err(CoreError::InvalidAction("仅可引进核心制造工艺专利".into()));
    }
    if pat.licensees.iter().any(|l| l == "player") {
        return Err(CoreError::InvalidAction("已签约该工艺授权".into()));
    }
    let upfront = round2(pat.royalty_per_month);
    let trade_have = state.resources.get("trade").copied().unwrap_or(Milli::ZERO);
    if trade_have < Milli::from_f64(upfront) {
        return Err(CoreError::InvalidAction(format!(
            "首期授权费需 {:.2} 贸易信用，当前不足",
            upfront
        )));
    }
    state
        .resources
        .insert("trade".into(), trade_have - Milli::from_f64(upfront));
    pat.licensees.push("player".into());
    pat.total_royalties_earned = round2(pat.total_royalties_earned + upfront);
    let proc_id = pat.process_id.clone();
    let proc_name = pat.process_name.clone();
    let owner_id = pat.owner_id.clone();
    let owner_name = pat.owner_name.clone();

    if let Some(npc) = state
        .ship_company
        .npc_companies
        .iter_mut()
        .find(|n| n.id == owner_id)
    {
        npc.cash = round2(npc.cash + upfront);
        npc.royalty_income_total = round2(npc.royalty_income_total + upfront);
    }

    if !state.ship_company.licensed_processes.contains(&proc_id) {
        state.ship_company.licensed_processes.push(proc_id);
    }

    let date = state.date.clone();
    push_tx(
        &mut state.ship_company,
        &date,
        "patent_license_in",
        format!("引进工艺授权「{}」", proc_name),
        -upfront,
        format!("向 {} 支付首月版税 {:.2}，设计院与产线立即解锁使用", owner_name, upfront),
    );
    Ok(())
}

/// Player invests 30 trade credits in commercial patent outreach to sign an additional NPC licensee.
pub fn promote_patent(state: &mut WorldState, patent_id: &str) -> Result<(), CoreError> {
    let fee = Milli::from_int(30);
    let trade_have = state.resources.get("trade").copied().unwrap_or(Milli::ZERO);
    if trade_have < fee {
        return Err(CoreError::InvalidAction("商业授权路演需 30.00 贸易信用".into()));
    }

    let pat_idx = state
        .ship_company
        .patents
        .iter()
        .position(|p| p.id == patent_id && p.owner_id == "player")
        .ok_or_else(|| CoreError::InvalidAction("只能推广本公司持有的专利".into()))?;

    let existing_licensees = state.ship_company.patents[pat_idx].licensees.clone();
    let proc_id = state.ship_company.patents[pat_idx].process_id.clone();
    let candidate = state
        .ship_company
        .npc_companies
        .iter()
        .find(|n| !existing_licensees.contains(&n.id) && !n.unlocked_processes.contains(&proc_id))
        .map(|n| (n.id.clone(), n.name.clone()));

    let Some((npc_id, npc_name)) = candidate else {
        return Err(CoreError::InvalidAction(
            "星区所有潜在竞争船厂均已签约该专利，无需重复推广".into(),
        ));
    };

    state.resources.insert("trade".into(), trade_have - fee);
    state.ship_company.patents[pat_idx].licensees.push(npc_id.clone());
    let pat_name = state.ship_company.patents[pat_idx].process_name.clone();
    let rpm = state.ship_company.patents[pat_idx].royalty_per_month;
    let is_process = state.ship_company.patents[pat_idx].kind == "process";

    if let Some(npc) = state
        .ship_company
        .npc_companies
        .iter_mut()
        .find(|n| n.id == npc_id)
    {
        if is_process && !npc.licensed_processes.contains(&proc_id) {
            npc.licensed_processes.push(proc_id);
        }
        npc.last_action_note = format!("签约引进「{}」技术授权", pat_name);
    }

    let date = state.date.clone();
    push_tx(
        &mut state.ship_company,
        &date,
        "patent_promote",
        format!("商业推广专利「{}」签约 {}", pat_name, npc_name),
        -30.0,
        format!("自下月起新增月度授权费 +{:.2}/月", rpm),
    );
    Ok(())
}

/// Switch world pack (useful for live comparison or scenario progression) and refresh market benchmarks.
pub fn switch_world_pack(
    state: &mut WorldState,
    rules: &GameRules,
    world_pack_id: &str,
) -> Result<(), CoreError> {
    let pack = rules
        .world_pack(world_pack_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("未知世界包: {world_pack_id}")))?;
    state.ship_company.world_pack_id = pack.id.clone();

    for res in &rules.resources {
        if res.tradable {
            let mult = pack.resource_scarcity.get(&res.id).copied().unwrap_or(1.0);
            state.ship_company.market_prices.insert(
                res.id.clone(),
                round2(((res.base_market_price + 1) as f64) * mult),
            );
        }
    }
    for g in &rules.manufacturing.industrial_goods {
        let mult = pack.resource_scarcity.get(&g.id).copied().unwrap_or(1.0);
        state
            .ship_company
            .market_prices
            .insert(g.id.clone(), round2(g.base_price * mult));
    }

    state.ship_company.contracts_available.clear();
    let mut rng = DeterministicRng::from_label(
        &state.seed,
        &format!("pack_switch:{}:{}", pack.id, state.months_elapsed),
    );
    let seed_set = [
        ("mining", "mining_standard"),
        ("transport", "transport_standard"),
        ("warship", "warship_standard"),
        ("transport", "transport_convoy_armored"),
        ("mining", "mining_heavy_rig"),
        ("warship", "warship_interceptor"),
    ];
    for (role, arch) in seed_set {
        let c = generate_contract_with_archetype(
            rules,
            &mut state.ship_company,
            role,
            arch,
            &state.date,
            &mut rng,
            1.0,
        );
        state.ship_company.contracts_available.push(c);
    }
    crate::ecosystem::refresh_niche_health(state, rules);
    crate::consumption::on_world_pack_switched(state, rules);
    Ok(())
}

pub fn refresh_capacities_pub(state: &mut WorldState) {
    refresh_capacities(state);
}

fn refresh_capacities(state: &mut WorldState) {
    let rd_eff = state
        .rd
        .unlocked_modifiers
        .get("shipyard_efficiency_mult")
        .copied()
        .unwrap_or(0.0);
    let imp_eff = if state
        .ship_company
        .unlocked_improvements
        .iter()
        .any(|id| id == "imp_quick_jig")
    {
        0.12
    } else {
        0.0
    };
    let imp_factory_bonus = if state
        .ship_company
        .unlocked_improvements
        .iter()
        .any(|id| id == "imp_hull_weld_qa")
    {
        15
    } else {
        0
    };
    let (focus_shipyard_mult, focus_factory_mult) = match state
        .ship_company
        .corporate_profile
        .focus_mode
        .as_str()
    {
        "pure_assembler" => (1.22, 0.90),
        "design_house" => (0.85, 0.95),
        "parts_specialist" => (0.95, 1.25),
        "raw_materials" => (0.92, 1.30),
        _ => (1.0, 1.0),
    };
    let eff_mult = 1.0 + rd_eff + imp_eff;
    let foundry_cnt = state
        .homeworld
        .buildings
        .get("building_foundry_1")
        .copied()
        .unwrap_or(0);
    let factory_cnt = state
        .homeworld
        .buildings
        .get("building_factory_1")
        .copied()
        .unwrap_or(0);
    state.ship_company.shipyard_labor_capacity =
        ((40.0 + f64::from(foundry_cnt) * 12.0) * eff_mult * focus_shipyard_mult)
            .round()
            .max(24.0) as u32;
    state.ship_company.factory_labor_capacity =
        ((90.0 + f64::from(factory_cnt + foundry_cnt) * 30.0) * eff_mult * focus_factory_mult)
            .round()
            .max(45.0) as u32
            + imp_factory_bonus;
}

/// Pure-Rust daily tick (zero Lua calls):
/// 0. Accumulate daily physical consumption & fleet wear into DemandLedger
/// 1. Advance queued Layer 1 / Layer 2 factory machine jobs
/// 2. Advance multi-stage shipyard builds & settle deliveries immediately on completion day
/// 3. Tick active & open contract daily countdowns (30 days / month)
pub fn advance_day(
    state: &mut WorldState,
    rules: &GameRules,
    notes: &mut Vec<String>,
) -> DailyTickOutcome {
    let mut outcome = DailyTickOutcome::default();

    // 0. Pure-Rust daily physical demand ledger accumulation (zero Lua crossings).
    crate::consumption::advance_demand_day(state, rules);

    // 1. Advance factory machine queues (parallel across distinct machine bays).
    if !state.ship_company.factory_queue.is_empty() {
        let base_daily = (f64::from(state.ship_company.factory_labor_capacity) / f64::from(DAYS_PER_MONTH)).max(1.0);
        let mut active_machines: BTreeSet<String> = BTreeSet::new();
        for job in &state.ship_company.factory_queue {
            active_machines.insert(job.machine_id.clone());
        }
        let active_cnt = active_machines.len().max(1) as f64;
        // Multiple machines share total factory power with mild parallel efficiency bonus.
        let per_machine_labor = ((base_daily * 1.35) / active_cnt).min(base_daily).max(1.2);

        let mut seen_machine: BTreeSet<String> = BTreeSet::new();
        let mut remaining_factory = Vec::new();
        let mut finished_factory = Vec::new();

        for mut job in std::mem::take(&mut state.ship_company.factory_queue) {
            if seen_machine.insert(job.machine_id.clone()) {
                job.completed_labor = (job.completed_labor + per_machine_labor).min(job.total_labor);
            }
            if job.completed_labor + 1e-5 >= job.total_labor {
                finished_factory.push(job);
            } else {
                remaining_factory.push(job);
            }
        }
        state.ship_company.factory_queue = remaining_factory;

        for job in finished_factory {
            if job.kind == "layer1" {
                *state
                    .ship_company
                    .industrial_goods
                    .entry(job.item_id.clone())
                    .or_insert(0.0) += f64::from(job.quantity);
            } else {
                let proc_id = job.process_id.clone().unwrap_or_else(|| "proc_standard".into());
                let batch_key = format!("{}@{}", job.item_id, proc_id);
                *state
                    .ship_company
                    .parts_inventory
                    .entry(batch_key)
                    .or_insert(0) += job.quantity;
            }
            let date = state.date.clone();
            let toast = format!("+{} {}", job.quantity, job.label);
            outcome.completed_factory_jobs.push((job.machine_id, toast));
            notes.push(format!("{} · 产线完工入库：{} ×{}", date, job.label, job.quantity));
            push_tx(
                &mut state.ship_company,
                &date,
                "factory_done",
                format!("产线完工入库 {} ×{}", job.label, job.quantity),
                0.0,
                format!("排产于 {} · 共 {:.0} 工时", job.started_on, job.total_labor),
            );
        }
    }

    // 2. Advance shipyard builds smoothly day-by-day across 4 engineering stages.
    if !state.ship_company.shipyard_builds.is_empty() {
        let mut labor_pool =
            f64::from(state.ship_company.shipyard_labor_capacity) / f64::from(DAYS_PER_MONTH);
        let mut finished_jobs = Vec::new();
        let mut remaining_jobs = Vec::new();

        for mut job in std::mem::take(&mut state.ship_company.shipyard_builds) {
            let prev_stage = job.stage_index;
            // Support saves loaded from before `completed_labor_exact` existed.
            if job.completed_labor_exact < f64::from(job.completed_labor) {
                job.completed_labor_exact = f64::from(job.completed_labor);
            }
            if labor_pool > 1e-6 {
                let need = (f64::from(job.total_labor) - job.completed_labor_exact).max(0.0);
                let spend = need.min(labor_pool);
                job.completed_labor_exact += spend;
                labor_pool -= spend;
            }
            job.days_elapsed += 1;
            job.months_elapsed = job.days_elapsed / DAYS_PER_MONTH;
            job.completed_labor = (job.completed_labor_exact + 1e-6)
                .floor()
                .min(f64::from(job.total_labor)) as u32;

            let ratio = (job.completed_labor_exact / f64::from(job.total_labor.max(1))).clamp(0.0, 1.0);
            let idx = ((ratio * (BUILD_STAGES.len() as f64)).floor() as usize)
                .min(BUILD_STAGES.len() - 1);
            job.stage_index = idx;
            job.stage_name = BUILD_STAGES[idx].into();

            if job.completed_labor_exact + 1e-4 >= f64::from(job.total_labor) {
                job.completed_labor = job.total_labor;
                job.completed_labor_exact = f64::from(job.total_labor);
                job.stage_history.push(format!(
                    "{} · 阶段 4/4【{}】全部完工（{}/{} 工时，100%）",
                    state.date, BUILD_STAGES[3], job.total_labor, job.total_labor
                ));
                finished_jobs.push(job);
            } else {
                if idx > prev_stage {
                    let pct = (ratio * 100.0).round() as u32;
                    let milestone = format!(
                        "{} · 船坞推进「{}」进入阶段 {}/4【{}】（{}/{} 工时，{}%）",
                        state.date,
                        job.blueprint_name,
                        idx + 1,
                        job.stage_name,
                        job.completed_labor,
                        job.total_labor,
                        pct
                    );
                    job.stage_history.push(milestone.clone());
                    notes.push(milestone);
                }
                remaining_jobs.push(job);
            }
        }
        state.ship_company.shipyard_builds = remaining_jobs;

        for job in finished_jobs {
            outcome.ship_delivered = true;
            if let Some(bp) = state
                .ship_company
                .blueprints
                .iter_mut()
                .find(|b| b.id == job.blueprint_id)
            {
                bp.built_count += 1;
                bp.maturity = (bp.maturity + if bp.prototype_tested { 1 } else { 2 }).min(10);
                bp.prototype_tested = true;
            }
            if let Some(cid) = job.contract_id {
                if let Some(pos) = state
                    .ship_company
                    .contracts_active
                    .iter()
                    .position(|c| c.id == cid)
                {
                    let contract = state.ship_company.contracts_active.remove(pos);
                    state.ship_company.contracts_active.retain(|c| c.id != cid);
                    let reward_milli = Milli::from_f64(contract.reward_trade);
                    let cap = state
                        .capacity
                        .get("trade")
                        .copied()
                        .unwrap_or(Milli::from_int(50_000));
                    let cur = state.resources.get("trade").copied().unwrap_or(Milli::ZERO);
                    let next_trade = (cur + reward_milli).min(cap);
                    let actual_added = next_trade - cur;
                    state.resources.insert("trade".into(), next_trade);

                    // Record exact delivery credit in `pending_orders` so Monthly 1st
                    // ledger `before_orders -> opening` reconciles to 0.001!
                    if actual_added.raw() != 0 {
                        state.pending_orders.push(PendingOrder {
                            action: "ship_delivery".into(),
                            summary: format!(
                                "{} · 交付订单「{}」（{}）",
                                state.date, contract.title, job.blueprint_name
                            ),
                            delta: BTreeMap::from([("trade".to_string(), actual_added)]),
                        });
                    }

                    for (disc, &pts) in &contract.rd_reward {
                        *state
                            .rd
                            .stored_points
                            .entry(disc.clone())
                            .or_insert(Milli::ZERO) += Milli::from_f64(pts);
                    }
                    if let Some(f) = state.ship_company.factions.get_mut(&contract.faction_id) {
                        f.reputation = (f.reputation + contract.reputation_reward).clamp(-100, 100);
                        f.completed_contracts += 1;
                    }
                    // Charge the buying polity's independent fiscal treasury symmetrically (no floor minting, respects war_bond_cap).
                    if let Some(pol) = state
                        .ship_company
                        .macro_economy
                        .polities
                        .iter_mut()
                        .find(|p| p.faction_id.as_deref() == Some(contract.faction_id.as_str()))
                    {
                        let paid_from_treasury = contract.reward_trade.min(pol.treasury.max(0.0));
                        pol.treasury = round2((pol.treasury - paid_from_treasury).max(0.0));
                        let shortfall = (contract.reward_trade - paid_from_treasury).max(0.0);
                        let bond_room = (pol.war_bond_cap - pol.war_bonds_issued).max(0.0);
                        let bond_draw = shortfall.min(bond_room);
                        if bond_draw > 0.01 {
                            pol.war_bonds_issued = round2(pol.war_bonds_issued + bond_draw);
                        }
                    }
                    let delivered_rel = if job.specs_summary.reliability > 1.0 {
                        job.specs_summary.reliability
                    } else {
                        82.0
                    };
                    crate::consumption::commission_delivered_vessel(
                        state,
                        rules,
                        &contract.role,
                        &contract.faction_id,
                        &job.blueprint_name,
                        &contract.origin_system,
                        &contract.dest_system,
                        delivered_rel,
                        true,
                    );

                    let net_profit = round2(contract.reward_trade - job.cost_breakdown.total_bom_value);
                    notes.push(format!(
                        "{} · 竣工交付「{}」（{}）：回款 +{:.2} 贸易信用（总料值 {:.2}，现金补采 {:.2}，估算毛利 {:+.2}）",
                        state.date,
                        contract.title,
                        job.blueprint_name,
                        contract.reward_trade,
                        job.cost_breakdown.total_bom_value,
                        job.material_cost_paid,
                        net_profit
                    ));
                    let date = state.date.clone();
                    push_tx(
                        &mut state.ship_company,
                        &date,
                        "ship_delivery",
                        format!("竣工交付「{}」", contract.title),
                        contract.reward_trade,
                        format!(
                            "蓝图 {} · 现金回款 +{:.2} · 派系声望 +{}",
                            job.blueprint_name, contract.reward_trade, contract.reputation_reward
                        ),
                    );
                    state.ship_company.deliveries.push(DeliveryRecord {
                        id: format!("del_{}", &Uuid::new_v4().simple().to_string()[..8]),
                        contract_id: Some(cid),
                        date,
                        contract_title: contract.title,
                        faction_name: contract.faction_name,
                        blueprint_name: job.blueprint_name,
                        hull_id: job.hull_id,
                        role: job.role,
                        slots_snapshot: job.slots_snapshot,
                        reward_trade: contract.reward_trade,
                        cash_spent: job.material_cost_paid,
                        total_bom_value: job.cost_breakdown.total_bom_value,
                        net_profit,
                        cost_breakdown: job.cost_breakdown,
                        specs_summary: job.specs_summary,
                        rd_gained: contract.rd_reward,
                        reputation_gained: contract.reputation_reward,
                        is_prototype: job.is_prototype,
                    });
                }
            } else {
                let pts = 85.0;
                *state
                    .rd
                    .stored_points
                    .entry("engineering".into())
                    .or_insert(Milli::ZERO) += Milli::from_f64(pts);
                notes.push(format!(
                    "{} · 原型机「{}」下水试航完成：蓝图成熟度提升，入账 +{:.2} 工程学研发点",
                    state.date, job.blueprint_name, pts
                ));
                let date = state.date.clone();
                push_tx(
                    &mut state.ship_company,
                    &date,
                    "prototype_trial",
                    format!("原型机试航完成「{}」", job.blueprint_name),
                    0.0,
                    format!("工程学研发点 +{:.0} · 蓝图成熟度提升", pts),
                );
                state.ship_company.deliveries.push(DeliveryRecord {
                    id: format!("del_{}", &Uuid::new_v4().simple().to_string()[..8]),
                    contract_id: None,
                    date,
                    contract_title: "内部原型下水试航".into(),
                    faction_name: state.company_name.clone(),
                    blueprint_name: job.blueprint_name,
                    hull_id: job.hull_id,
                    role: job.role,
                    slots_snapshot: job.slots_snapshot,
                    reward_trade: 0.0,
                    cash_spent: job.material_cost_paid,
                    total_bom_value: job.cost_breakdown.total_bom_value,
                    net_profit: round2(-job.cost_breakdown.total_bom_value),
                    cost_breakdown: job.cost_breakdown,
                    specs_summary: job.specs_summary,
                    rd_gained: BTreeMap::from([("engineering".into(), pts)]),
                    reputation_gained: 0,
                    is_prototype: true,
                });
            }
        }
    }

    // 3. Tick active & open contract daily countdowns.
    if !state.ship_company.contracts_active.is_empty() {
        let mut still_active = Vec::new();
        for mut c in std::mem::take(&mut state.ship_company.contracts_active) {
            if c.days_remaining == 0 && c.months_remaining > 0 {
                c.days_remaining = c.months_remaining * DAYS_PER_MONTH;
            }
            c.days_remaining = c.days_remaining.saturating_sub(1);
            c.months_remaining = c.days_remaining.div_ceil(DAYS_PER_MONTH);
            if c.days_remaining == 0 {
                let pen_milli = Milli::from_f64(c.penalty_trade);
                let cur = state.resources.get("trade").copied().unwrap_or(Milli::ZERO);
                let actual_deduct = cur.min(pen_milli);
                state.resources.insert("trade".into(), cur - actual_deduct);
                if actual_deduct.raw() > 0 {
                    state.pending_orders.push(PendingOrder {
                        action: "contract_penalty".into(),
                        summary: format!("{} · 订单违约罚金「{}」", state.date, c.title),
                        delta: BTreeMap::from([("trade".to_string(), -actual_deduct)]),
                    });
                }
                if let Some(f) = state.ship_company.factions.get_mut(&c.faction_id) {
                    f.reputation = (f.reputation - 8).clamp(-100, 100);
                }
                notes.push(format!(
                    "{} · 订单「{}」逾期违约：扣除罚金 -{:.2} 贸易信用",
                    state.date,
                    c.title,
                    actual_deduct.to_f64()
                ));
                let date = state.date.clone();
                push_tx(
                    &mut state.ship_company,
                    &date,
                    "contract_penalty",
                    format!("订单逾期违约「{}」", c.title),
                    -actual_deduct.to_f64(),
                    "派系声望 -8".into(),
                );
            } else {
                still_active.push(c);
            }
        }
        state.ship_company.contracts_active = still_active;
    }

    for c in &mut state.ship_company.contracts_available {
        if c.days_remaining == 0 && c.months_remaining > 0 {
            c.days_remaining = c.months_remaining * DAYS_PER_MONTH;
        }
        c.days_remaining = c.days_remaining.saturating_sub(1);
        c.months_remaining = c.days_remaining.div_ceil(DAYS_PER_MONTH);
    }

    outcome
}

/// Monthly 1st macro settlement for ship-company subsystems:
/// 1. Refresh monthly shipyard & factory capacities
/// 2. Collect ongoing monthly patent royalties (folded into EconomyLedger)
/// 3. Coarse-grained Lua NPC simulation (1 call / month)
/// 4. Coarse-grained Lua world-pack market clearing & diverse contract board replenishment
pub fn advance_month_macro(
    state: &mut WorldState,
    rules: &GameRules,
    hooks: &dyn ScriptHooks,
    notes: &mut Vec<String>,
) -> Result<ShipCompanyMonthSettlement, CoreError> {
    let mut settlement = ShipCompanyMonthSettlement::default();

    refresh_capacities(state);
    state.ship_company.factory_labor_used_this_month = 0;

    // Collect ongoing monthly royalties on all active patents (both player-owned and NPC-owned).
    let mut player_royalty_in_lines: Vec<(String, f64)> = Vec::new();
    let mut player_royalty_out_lines: Vec<(String, f64)> = Vec::new();

    for pat in &mut state.ship_company.patents {
        let active_licensees = pat.licensees.len();
        if active_licensees == 0 {
            continue;
        }
        let mut earned_this_month = 0.0;

        for lic_id in &pat.licensees {
            if lic_id == "player" {
                let due = Milli::from_f64(pat.royalty_per_month);
                let cur = state.resources.get("trade").copied().unwrap_or(Milli::ZERO);
                let paid = cur.min(due);
                state.resources.insert("trade".into(), cur - paid);
                let paid_f = round2(paid.to_f64());
                earned_this_month += paid_f;
                if paid_f > 0.0 {
                    player_royalty_out_lines.push((
                        format!("支付工艺专利授权费「{}」({})", pat.process_name, pat.owner_name),
                        paid_f,
                    ));
                }
            } else if let Some(lic_npc) = state
                .ship_company
                .npc_companies
                .iter_mut()
                .find(|n| n.id == *lic_id)
            {
                let pay_amt = round2(pat.royalty_per_month.min(lic_npc.cash.max(0.0)));
                lic_npc.cash = round2(lic_npc.cash - pay_amt);
                lic_npc.royalty_paid_total = round2(lic_npc.royalty_paid_total + pay_amt);
                earned_this_month += pay_amt;
            }
        }

        earned_this_month = round2(earned_this_month);
        pat.total_royalties_earned = round2(pat.total_royalties_earned + earned_this_month);

        if pat.owner_id == "player" && earned_this_month > 0.0 {
            let cap = state
                .capacity
                .get("trade")
                .copied()
                .unwrap_or(Milli::from_int(50_000));
            let cur = state.resources.get("trade").copied().unwrap_or(Milli::ZERO);
            state
                .resources
                .insert("trade".into(), (cur + Milli::from_f64(earned_this_month)).min(cap));
            player_royalty_in_lines.push((
                format!(
                    "专利授权收入「{}」（{} 家签约）",
                    pat.process_name,
                    pat.licensees.len()
                ),
                earned_this_month,
            ));
        } else if let Some(owner_npc) = state
            .ship_company
            .npc_companies
            .iter_mut()
            .find(|n| n.id == pat.owner_id)
        {
            owner_npc.cash = round2(owner_npc.cash + earned_this_month);
            owner_npc.royalty_income_total = round2(owner_npc.royalty_income_total + earned_this_month);
        }
    }

    for (label, amt) in player_royalty_in_lines {
        settlement.cashflows.push(CashflowLine {
            kind: "patent_royalty".into(),
            label,
            resource: "trade".into(),
            amount: Milli::from_f64(amt),
        });
    }
    for (label, amt) in player_royalty_out_lines {
        settlement.cashflows.push(CashflowLine {
            kind: "patent_fee".into(),
            label,
            resource: "trade".into(),
            amount: -Milli::from_f64(amt),
        });
    }

    // 4. Coarse-grained Lua simulation for flagship NPC shipyards (1 call per month).
    let npc_instructions = hooks.simulate_npc_month(state, rules)?;
    apply_npc_instructions(state, rules, npc_instructions);

    // 4.5. Organic full-chain corporate ecosystem evolution (births, expansions, pivots, exits, blueprint royalties & supply relief).
    crate::ecosystem::advance_ecosystem_month(state, rules, &mut settlement.cashflows, notes);

    // 4.8. Five-layer consumption, independent polity fiscal treasuries, 1A fleet aging/scrap, 2A monetary flow & Trade Gate relief!
    crate::consumption::advance_macro_economy_month(state, rules, notes);

    // 5. Coarse-grained Lua world-pack market clearing & 3A traceable contract board replenishment.
    let market_adj = hooks.evaluate_world_market(state, rules)?;
    clear_market_and_refresh_contracts(
        state,
        rules,
        market_adj.reward_mult,
        market_adj.price_pressure,
    );

    Ok(settlement)
}

fn apply_npc_instructions(
    state: &mut WorldState,
    rules: &GameRules,
    instructions: Vec<NpcMonthInstruction>,
) {
    let mut claimed_contracts = BTreeSet::new();
    let date = state.date.clone();

    for inst in instructions {
        let Some(npc_idx) = state
            .ship_company
            .npc_companies
            .iter()
            .position(|n| n.id == inst.npc_id)
        else {
            continue;
        };

        // Tick existing in-progress NPC ship delivery.
        let mut completed_npc_ship: Option<(String, String, f64, f64)> = None;
        {
            let npc = &mut state.ship_company.npc_companies[npc_idx];
            let overhead = 24.0 + (f64::from(npc.shipyard_capacity) * 0.12);
            let paid_overhead = overhead.min(npc.cash.max(0.0));
            npc.cash = round2((npc.cash - paid_overhead).max(0.0));

            if npc.active_build_months > 0 {
                npc.active_build_months -= 1;
                if npc.active_build_months == 0 {
                    let reward = npc.active_build_reward;
                    npc.cash = round2(npc.cash + reward);
                    npc.revenue_total = round2(npc.revenue_total + reward);
                    npc.total_deliveries += 1;
                    npc.rd_points = round2(npc.rd_points + 45.0);
                    if let Some(role) = npc.active_build_role.take() {
                        *npc.deliveries_by_role.entry(role.clone()).or_insert(0) += 1;
                        let rel = match npc.strategy.as_str() {
                            "mass_budget" => 72.0,
                            "rd_patent" => 89.0,
                            _ => 83.0,
                        };
                        completed_npc_ship = Some((
                            role,
                            format!("{}·交船#{}", npc.name, npc.total_deliveries),
                            rel,
                            reward,
                        ));
                    }
                    npc.active_build_reward = 0.0;
                }
            }
        }
        if let Some((role, ship_name, rel, reward)) = completed_npc_ship {
            let faction_id = match role.as_str() {
                "mining" => "mining_guild",
                "warship" => "sector_navy",
                _ => "transit_consortium",
            };
            if let Some(pol) = state
                .ship_company
                .macro_economy
                .polities
                .iter_mut()
                .find(|p| p.faction_id.as_deref() == Some(faction_id))
            {
                let paid_from_treasury = reward.min(pol.treasury.max(0.0));
                pol.treasury = round2((pol.treasury - paid_from_treasury).max(0.0));
                let shortfall = (reward - paid_from_treasury).max(0.0);
                let bond_room = (pol.war_bond_cap - pol.war_bonds_issued).max(0.0);
                let bond_draw = shortfall.min(bond_room);
                if bond_draw > 0.01 {
                    pol.war_bonds_issued = round2(pol.war_bonds_issued + bond_draw);
                }
            }
            crate::consumption::commission_delivered_vessel(
                state,
                rules,
                &role,
                faction_id,
                &ship_name,
                "",
                "home",
                rel,
                false,
            );
        }

        // Apply strategy-specific R&D investment & patent filing / licensing.
        if inst.rd_spend > 0.0 {
            let npc = &mut state.ship_company.npc_companies[npc_idx];
            let spend = inst.rd_spend.min((npc.cash - 140.0).max(0.0));
            if spend > 0.0 {
                npc.cash = round2(npc.cash - spend);
                npc.rd_points = round2(npc.rd_points + spend * 0.85);
            }
        }

        if let Some(proc_id) = inst.unlock_and_patent_process {
            if let Some(proc_def) = rules.process(&proc_id) {
                let can_unlock = {
                    let npc = &state.ship_company.npc_companies[npc_idx];
                    npc.rd_points >= 220.0 && !npc.unlocked_processes.contains(&proc_id)
                };
                if can_unlock {
                    let owner_id;
                    let owner_name;
                    {
                        let npc = &mut state.ship_company.npc_companies[npc_idx];
                        npc.rd_points = round2(npc.rd_points - 220.0);
                        npc.unlocked_processes.push(proc_id.clone());
                        owner_id = npc.id.clone();
                        owner_name = npc.name.clone();
                    }
                    if proc_def.patentable
                        && !state
                            .ship_company
                            .patents
                            .iter()
                            .any(|p| p.process_id == proc_id)
                    {
                        state.ship_company.patents.push(PatentRecord {
                            id: format!("pat_{}", &Uuid::new_v4().simple().to_string()[..8]),
                            owner_id,
                            owner_name,
                            process_id: proc_def.id.clone(),
                            process_name: proc_def.name.clone(),
                            kind: "process".into(),
                            registered_on: date.clone(),
                            royalty_per_month: proc_def.royalty_per_month,
                            licensees: Vec::new(),
                            total_royalties_earned: 0.0,
                        });
                        state.ship_company.npc_companies[npc_idx].patents_owned += 1;
                    }
                }
            }
        }

        if let Some(proc_id) = inst.license_process {
            let npc_id = state.ship_company.npc_companies[npc_idx].id.clone();
            let already_has = state.ship_company.npc_companies[npc_idx]
                .unlocked_processes
                .contains(&proc_id)
                || state.ship_company.npc_companies[npc_idx]
                    .licensed_processes
                    .contains(&proc_id);
            if !already_has {
                if let Some(pat) = state
                    .ship_company
                    .patents
                    .iter_mut()
                    .find(|p| p.process_id == proc_id && p.owner_id != npc_id)
                {
                    if !pat.licensees.contains(&npc_id) {
                        pat.licensees.push(npc_id);
                        state.ship_company.npc_companies[npc_idx]
                            .licensed_processes
                            .push(proc_id);
                    }
                }
            }
        }

        // Accept & start an open market contract if idle.
        if let Some(ref cid) = inst.accept_contract_id {
            if !claimed_contracts.contains(cid)
                && state.ship_company.npc_companies[npc_idx].active_build_months == 0
            {
                if let Some(pos) = state
                    .ship_company
                    .contracts_available
                    .iter()
                    .position(|c| c.id == *cid)
                {
                    let contract = state.ship_company.contracts_available.remove(pos);
                    claimed_contracts.insert(cid.clone());

                    let cost = inst.material_cost.clamp(40.0, contract.reward_trade * 0.88);
                    let npc = &mut state.ship_company.npc_companies[npc_idx];
                    npc.cash = round2((npc.cash - cost).max(60.0));
                    npc.active_build_months = inst.build_months.clamp(1, 6);
                    npc.active_build_reward = contract.reward_trade;
                    npc.active_build_role = Some(contract.role.clone());

                    for (mat, amt) in &inst.material_demand {
                        *state
                            .ship_company
                            .monthly_demand_delta
                            .entry(mat.clone())
                            .or_insert(0.0) += amt;
                    }
                }
            }
        }

        if inst.expand_shipyard {
            let npc = &mut state.ship_company.npc_companies[npc_idx];
            if npc.cash >= 950.0 && npc.shipyard_capacity < 260 {
                npc.cash = round2(npc.cash - 360.0);
                npc.shipyard_capacity += 20;
            }
        }

        let npc = &mut state.ship_company.npc_companies[npc_idx];
        npc.net_worth = round2(
            npc.cash
                + f64::from(npc.shipyard_capacity) * 4.0
                + f64::from(npc.patents_owned) * 280.0
                + npc.rd_points * 1.2,
        );
        if !inst.note.is_empty() {
            npc.last_action_note = inst.note;
        }
    }
}

fn clear_market_and_refresh_contracts(
    state: &mut WorldState,
    rules: &GameRules,
    lua_reward_mult: f64,
    lua_price_pressure: BTreeMap<String, f64>,
) {
    let pack = rules
        .world_pack(&state.ship_company.world_pack_id)
        .unwrap_or(&rules.world_packs[0]);

    let demand = std::mem::take(&mut state.ship_company.monthly_demand_delta);
    let mut sum_index = 0.0;
    let mut count_index = 0.0;

    let keys: Vec<String> = state.ship_company.market_prices.keys().cloned().collect();
    for key in keys {
        let base_anchor = rules
            .resource(&key)
            .map(|r| (r.base_market_price + 1) as f64)
            .or_else(|| rules.industrial_good(&key).map(|g| g.base_price))
            .unwrap_or(5.0);
        let scarcity = pack.resource_scarcity.get(&key).copied().unwrap_or(1.0);
        let target = base_anchor * scarcity;
        let current = state
            .ship_company
            .market_prices
            .get(&key)
            .copied()
            .unwrap_or(target);

        let d = demand.get(&key).copied().unwrap_or(0.0);
        let extra = lua_price_pressure.get(&key).copied().unwrap_or(0.0);
        let demand_push = (d / 180.0).clamp(-0.08, 0.12) + extra.clamp(-0.05, 0.08);
        let reverted = current + (target - current) * 0.18 + target * demand_push;
        let clamped = reverted.clamp(target * 0.65, target * 1.85);
        state
            .ship_company
            .market_prices
            .insert(key, round2(clamped));
        sum_index += clamped / target.max(0.01);
        count_index += 1.0;
    }

    // Expire stale open contracts (already ticked daily) and replenish board using Scheme 3A:
    // 75-85% traceable physical-gap orders + 15-25% event/special orders.
    state
        .ship_company
        .contracts_available
        .retain(|c| c.months_remaining > 2);

    let mut rng = DeterministicRng::from_label(
        &state.seed,
        &format!("contracts_m:{}", state.months_elapsed),
    );
    let target_open = 6_usize;
    let reward_m = lua_reward_mult.clamp(0.75, 1.45);

    while state.ship_company.contracts_available.len() < target_open {
        let phys_tot = state.ship_company.macro_economy.contracts_physical_total;
        let ev_tot = state.ship_company.macro_economy.contracts_event_total;
        let tot = phys_tot + ev_tot;
        let ev_ratio = if tot == 0 {
            0.0
        } else {
            f64::from(ev_tot) / f64::from(tot)
        };
        let has_event_open = state
            .ship_company
            .contracts_available
            .iter()
            .any(|c| c.source_kind == "event_special");

        // Keep cumulative ratio strictly within 75-85% physical_gap (~80%) & 15-25% event_special (~20%)!
        let want_event = !has_event_open && ev_ratio < 0.20;
        let contract = if want_event {
            generate_event_special_contract(
                rules,
                &mut state.ship_company,
                &state.date,
                &mut rng,
                reward_m,
            )
        } else if !state.ship_company.macro_economy.pending_ship_gaps.is_empty() {
            // Prefer a pending physical gap matching an under-represented role so all 3 roles stay balanced
            let role_counts = |r: &str| {
                state
                    .ship_company
                    .contracts_available
                    .iter()
                    .filter(|c| c.role == r)
                    .count()
            };
            let pick_idx = state
                .ship_company
                .macro_economy
                .pending_ship_gaps
                .iter()
                .enumerate()
                .min_by_key(|(_, g)| role_counts(&g.role))
                .map(|(i, _)| i)
                .unwrap_or(0);
            let gap = state
                .ship_company
                .macro_economy
                .pending_ship_gaps
                .remove(pick_idx);
            generate_contract_from_gap(
                rules,
                &mut state.ship_company,
                gap,
                &state.date,
                &mut rng,
                reward_m,
            )
        } else {
            // Synthesize a traceable physical-gap logistics/replacement contract anchored on Star Map routes!
            let (role, _arch) =
                pick_diverse_role_and_archetype(pack, &state.ship_company.contracts_available, &mut rng);
            let prof = &pack.consumption_profile;
            let (faction_id, orig, dest, layer, reason) = match role {
                "mining" => {
                    let o = ["belt", "pyrite_reach", "cinder_rift"][rng.randrange(3) as usize];
                    let o_name = rules.system(o).map(|s| s.name.as_str()).unwrap_or(o);
                    (
                        "mining_guild",
                        o,
                        "home",
                        "pop_logistics",
                        format!("{} 矿区人口与精炼原矿运力缺口补编（海盗威胁 {:.0}%）", o_name, prof.route_piracy_threat * 100.0),
                    )
                }
                "warship" => {
                    let d = ["rim", "ashen_march", "vanguard_watch"][rng.randrange(3) as usize];
                    let d_name = rules.system(d).map(|s| s.name.as_str()).unwrap_or(d);
                    (
                        "sector_navy",
                        "bastion_prime",
                        d,
                        "naval_attrition",
                        format!("卡迪亚战区舰队巡航 {} 前线日常耗损补船", d_name),
                    )
                }
                _ => {
                    let o = ["meridian_gate", "silk_nebula", "frontier"][rng.randrange(3) as usize];
                    let d = ["home", "haven", "relay"][rng.randrange(3) as usize];
                    let o_name = rules.system(o).map(|s| s.name.as_str()).unwrap_or(o);
                    let d_name = rules.system(d).map(|s| s.name.as_str()).unwrap_or(d);
                    (
                        "transit_consortium",
                        o,
                        d,
                        "pop_logistics",
                        format!("{}→{} 星球人口消费品与干线货运量增长扩编招标", o_name, d_name),
                    )
                }
            };
            let gap = crate::consumption::PendingShipGap {
                role: role.into(),
                faction_id: faction_id.into(),
                polity_id: faction_id.into(),
                source_layer: layer.into(),
                origin_system: orig.into(),
                dest_system: dest.into(),
                route_hops: crate::consumption::route_hop_distance(rules, orig, dest),
                piracy_threat: prof.route_piracy_threat,
                urgency: 1.0,
                reason,
            };
            generate_contract_from_gap(
                rules,
                &mut state.ship_company,
                gap,
                &state.date,
                &mut rng,
                reward_m,
            )
        };
        state.ship_company.contracts_available.push(contract);
    }

    let total_npc_cash: f64 = state
        .ship_company
        .npc_companies
        .iter()
        .map(|n| n.cash)
        .sum();
    state.ship_company.market_history.push(MarketSnapshot {
        date: state.date.clone(),
        avg_price_index: round2(if count_index > 0.0 {
            sum_index / count_index
        } else {
            1.0
        }),
        alloy_price: state
            .ship_company
            .market_prices
            .get("alloys")
            .copied()
            .unwrap_or(5.0),
        composites_price: state
            .ship_company
            .market_prices
            .get("composites")
            .copied()
            .unwrap_or(6.0),
        armor_plate_price: state
            .ship_company
            .market_prices
            .get("armor_plate")
            .copied()
            .unwrap_or(9.0),
        open_contracts: state.ship_company.contracts_available.len(),
        total_npc_cash: round2(total_npc_cash),
    });
    if state.ship_company.market_history.len() > 120 {
        let excess = state.ship_company.market_history.len() - 120;
        state.ship_company.market_history.drain(0..excess);
    }
}
