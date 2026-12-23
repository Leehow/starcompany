//! Ship company management core: 4-tier manufacturing, dynamic contract market,
//! multi-stage shipyard builds, prototypes, patent licensing, faction relations,
//! and multi-NPC headless market simulation.

use std::collections::{BTreeMap, BTreeSet};

use sc_data::GameRules;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::hooks::{CoreError, NpcMonthInstruction, ScriptHooks};
use crate::milli::Milli;
use crate::rng::DeterministicRng;
use crate::ship_design::{
    check_contract_acceptance, evaluate_blueprint, starter_blueprints, ContractRequirements,
    ShipBlueprint,
};
use crate::state::WorldState;

pub const BUILD_STAGES: &[&str] = &["备料排产", "龙骨总装", "动力热控集成", "试航验收"];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShipContract {
    pub id: String,
    pub faction_id: String,
    pub faction_name: String,
    pub title: String,
    pub role: String,
    pub world_pack_id: String,
    pub created_on: String,
    pub deadline_months: u32,
    pub months_remaining: u32,
    pub reward_trade: f64,
    pub penalty_trade: f64,
    pub rd_reward: BTreeMap<String, f64>,
    pub reputation_reward: i32,
    pub requirements: ContractRequirements,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShipyardBuildJob {
    pub id: String,
    pub blueprint_id: String,
    pub blueprint_name: String,
    pub contract_id: Option<String>,
    pub is_prototype: bool,
    pub total_labor: u32,
    pub completed_labor: u32,
    pub stage_index: usize,
    pub stage_name: String,
    pub started_on: String,
    pub material_cost_paid: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PatentRecord {
    pub id: String,
    pub owner_id: String,
    pub owner_name: String,
    pub process_id: String,
    pub process_name: String,
    pub registered_on: String,
    pub royalty_per_month: f64,
    pub licensees: Vec<String>,
    pub total_royalties_earned: f64,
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
    pub date: String,
    pub contract_title: String,
    pub faction_name: String,
    pub blueprint_name: String,
    pub reward_trade: f64,
    pub rd_gained: BTreeMap<String, f64>,
    pub is_prototype: bool,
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
    /// Layer 3 saved modular ship blueprints.
    pub blueprints: Vec<ShipBlueprint>,
    pub contracts_available: Vec<ShipContract>,
    pub contracts_active: Vec<ShipContract>,
    pub shipyard_builds: Vec<ShipyardBuildJob>,
    pub patents: Vec<PatentRecord>,
    pub factions: BTreeMap<String, FactionStanding>,
    pub npc_companies: Vec<NpcCompanyState>,
    /// Dynamic regional unit prices for Layer 0 & Layer 1 materials.
    pub market_prices: BTreeMap<String, f64>,
    /// Cumulative demand pressure during the current month (for market clearing).
    pub monthly_demand_delta: BTreeMap<String, f64>,
    pub deliveries: Vec<DeliveryRecord>,
    pub market_history: Vec<MarketSnapshot>,
    pub contract_seq: u64,
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

pub fn initial_state(rules: &GameRules, world_pack_id: &str, start_date: &str, seed: &str) -> Result<ShipCompanyState, CoreError> {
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
            market_prices.insert(res.id.clone(), round2(((res.base_market_price + 1) as f64) * mult));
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
        let mut unlocked = vec!["proc_standard".to_string(), "proc_budget_cast".to_string()];
        // Give heavy_defense & rd_patent distinct starting process/R&D momentum without breaking fairness.
        if def.strategy == "heavy_defense" && !unlocked.contains(&"proc_standard".to_string()) {
            unlocked.push("proc_standard".into());
        }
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

    let mut sc = ShipCompanyState {
        world_pack_id: pack.id.clone(),
        shipyard_labor_capacity: 110,
        factory_labor_capacity: 90,
        factory_labor_used_this_month: 0,
        industrial_goods,
        parts_inventory: BTreeMap::new(),
        blueprints: starter_blueprints(start_date),
        contracts_available: Vec::new(),
        contracts_active: Vec::new(),
        shipyard_builds: Vec::new(),
        patents: Vec::new(),
        factions,
        npc_companies,
        market_prices,
        monthly_demand_delta: BTreeMap::new(),
        deliveries: Vec::new(),
        market_history: Vec::new(),
        contract_seq: 0,
    };

    // Seed initial contract board covering all 3 roles (mining, transport, warship).
    let mut rng = DeterministicRng::from_label(seed, "init_contracts");
    for role in ["mining", "transport", "warship"] {
        let c = generate_contract_for_role(rules, &mut sc, role, start_date, &mut rng, 1.0);
        sc.contracts_available.push(c);
    }
    let extra_role = pick_weighted_role(pack, &mut rng);
    let extra = generate_contract_for_role(rules, &mut sc, extra_role, start_date, &mut rng, 1.0);
    sc.contracts_available.push(extra);

    Ok(sc)
}

fn pick_weighted_role<'a>(pack: &'a sc_data::WorldPackDef, rng: &mut DeterministicRng) -> &'a str {
    let total: u32 = pack.contract_weights.values().sum();
    if total == 0 {
        return "transport";
    }
    let mut roll = rng.randrange(total);
    for (role, &w) in &pack.contract_weights {
        if roll < w {
            return role.as_str();
        }
        roll -= w;
    }
    "transport"
}

pub fn generate_contract_for_role(
    rules: &GameRules,
    sc: &mut ShipCompanyState,
    role: &str,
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

    let (faction_id, title_prefix, base_req, base_reward, deadline) = match role {
        "mining" => (
            "mining_guild",
            "小行星采掘船采购单",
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
            310.0,
            10_u32,
        ),
        "warship" => (
            "sector_navy",
            "星区护航战船军工单",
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
            540.0,
            12_u32,
        ),
        _ => (
            "transit_consortium",
            "星际干线货运船订单",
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
            420.0,
            11_u32,
        ),
    };

    let jitter = 0.92 + (f64::from(rng.randrange(17)) / 100.0); // 0.92 .. 1.08
    let mut req = base_req;
    let mut pack_reward_mult = 1.0;
    if let Some(m) = am {
        req.min_armor = round2(req.min_armor + m.min_armor_add);
        req.min_accel = round2(req.min_accel * m.min_accel_mult);
        req.min_delta_v = round2(req.min_delta_v * m.min_delta_v_mult);
        req.min_reliability = round2((req.min_reliability + m.min_reliability_add).min(95.0));
        pack_reward_mult = m.reward_mult;
    }

    let rep = sc
        .factions
        .get(faction_id)
        .map(|f| f.reputation)
        .unwrap_or(0);
    let rep_bonus = 1.0 + (f64::from(rep.clamp(-50, 100)) * 0.002);
    let reward_trade = round2(base_reward * pack_reward_mult * lua_reward_mult * jitter * rep_bonus);
    let penalty_trade = round2(reward_trade * 0.25);

    let faction_name = sc
        .factions
        .get(faction_id)
        .map(|f| f.name.clone())
        .unwrap_or_else(|| faction_id.to_string());

    let mut rd_reward = BTreeMap::new();
    match role {
        "mining" => {
            rd_reward.insert("engineering".into(), 65.0);
        }
        "warship" => {
            rd_reward.insert("engineering".into(), 60.0);
            rd_reward.insert("physics".into(), 55.0);
        }
        _ => {
            rd_reward.insert("engineering".into(), 45.0);
            rd_reward.insert("society".into(), 45.0);
        }
    }

    ShipContract {
        id: format!("ctr_{seq}"),
        faction_id: faction_id.into(),
        faction_name,
        title: format!("{title_prefix} #{seq}"),
        role: role.into(),
        world_pack_id: sc.world_pack_id.clone(),
        created_on: date.into(),
        deadline_months: deadline,
        months_remaining: deadline,
        reward_trade,
        penalty_trade,
        rd_reward,
        reputation_reward: 6,
        requirements: req,
    }
}

/// Layer 0 -> Layer 1 manufacturing: convert Stellaris base resources into industrial goods.
pub fn produce_industrial_good(
    state: &mut WorldState,
    rules: &GameRules,
    good_id: &str,
    quantity: u32,
) -> Result<(), CoreError> {
    if quantity == 0 || quantity > 500 {
        return Err(CoreError::InvalidAction("加工数量须为 1~500".into()));
    }
    let def = rules
        .industrial_good(good_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("未知工业品: {good_id}")))?;
    let labor_need = def.labor_hours * quantity;
    let remaining_labor = state
        .ship_company
        .factory_labor_capacity
        .saturating_sub(state.ship_company.factory_labor_used_this_month);
    if labor_need > remaining_labor {
        return Err(CoreError::InvalidAction(format!(
            "本月工业产线剩余工时不足（需要 {labor_need}，剩余 {remaining_labor}）"
        )));
    }

    for (res, &amt) in &def.inputs {
        let need = Milli::from_f64(amt * f64::from(quantity));
        let have = state.resources.get(res).copied().unwrap_or(Milli::ZERO);
        if have < need {
            return Err(CoreError::InvalidAction(format!(
                "原料 {res} 不足（需要 {:.1}，当前 {:.1}）",
                need.to_f64(),
                have.to_f64()
            )));
        }
    }
    for (res, &amt) in &def.inputs {
        let entry = state.resources.entry(res.clone()).or_insert(Milli::ZERO);
        *entry -= Milli::from_f64(amt * f64::from(quantity));
        *state
            .ship_company
            .monthly_demand_delta
            .entry(res.clone())
            .or_insert(0.0) += amt * f64::from(quantity);
    }

    state.ship_company.factory_labor_used_this_month += labor_need;
    *state
        .ship_company
        .industrial_goods
        .entry(good_id.to_string())
        .or_insert(0.0) += f64::from(quantity);
    Ok(())
}

/// Layer 1 -> Layer 2 manufacturing: produce a process-differentiated ship component batch.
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
        if !state.rd.completed.contains(pre) {
            return Err(CoreError::InvalidAction(format!(
                "工艺「{}」需先完成研发课题 {pre}",
                proc.name
            )));
        }
    }

    let labor_need = (f64::from(part.labor_hours * quantity) * proc.labor_mult).round() as u32;
    let remaining_labor = state
        .ship_company
        .factory_labor_capacity
        .saturating_sub(state.ship_company.factory_labor_used_this_month);
    if labor_need > remaining_labor {
        return Err(CoreError::InvalidAction(format!(
            "本月加工工时不足（需要 {labor_need}，剩余 {remaining_labor}）"
        )));
    }

    // Check materials (can come from Layer 0/Stellaris resources or Layer 1 industrial_goods).
    for (mat, &qty) in &part.base_materials {
        let need = round2(qty * proc.cost_mult * f64::from(quantity));
        let have = available_material(state, mat);
        if have + 0.001 < need {
            return Err(CoreError::InvalidAction(format!(
                "材料 {mat} 不足（需要 {need:.1}，当前 {have:.1}）"
            )));
        }
    }
    for (mat, &qty) in &part.base_materials {
        let need = round2(qty * proc.cost_mult * f64::from(quantity));
        consume_material(state, mat, need);
        *state
            .ship_company
            .monthly_demand_delta
            .entry(mat.clone())
            .or_insert(0.0) += need;
    }

    state.ship_company.factory_labor_used_this_month += labor_need;
    let batch_key = format!("{part_id}@{process_id}");
    *state
        .ship_company
        .parts_inventory
        .entry(batch_key)
        .or_insert(0) += quantity;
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
    let report = evaluate_blueprint(
        rules,
        &blueprint,
        Some(&state.rd.completed),
        Some(&state.ship_company.market_prices),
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
        // Keep maturity if hull & slot composition unchanged; reset prototype if modified.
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

    let report = evaluate_blueprint(
        rules,
        &bp,
        Some(&state.rd.completed),
        Some(&state.ship_company.market_prices),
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

    // Resolve BOM: consume stocked Layer 2 parts first; missing parts fall back to Layer 1/0 materials.
    let mut parts_to_consume: Vec<(String, u32)> = Vec::new();
    let mut raw_materials_needed: BTreeMap<String, f64> = BTreeMap::new();

    // Hull base materials are always required.
    if let Some(hull) = rules.hull(&bp.hull_id) {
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
        if use_stock > 0 {
            parts_to_consume.push((batch_key.clone(), use_stock));
        }
        let missing_parts = qty_needed - use_stock;
        if missing_parts > 0 {
            if let Some((part_id, proc_id)) = batch_key.split_once('@') {
                if let (Some(part), Some(proc)) = (rules.part(part_id), rules.process(proc_id)) {
                    for (mat, &m_qty) in &part.base_materials {
                        *raw_materials_needed.entry(mat.clone()).or_insert(0.0) +=
                            round2(m_qty * proc.cost_mult * f64::from(missing_parts));
                    }
                }
            }
        }
    }

    // Check material availability + optional spot procurement via trade credits.
    let mut trade_to_spend = 0.0;
    let mut mat_to_consume: Vec<(String, f64)> = Vec::new();
    let mut procured: Vec<(String, f64)> = Vec::new();

    for (mat, &need) in &raw_materials_needed {
        let have = available_material(state, mat);
        if have + 0.001 >= need {
            mat_to_consume.push((mat.clone(), need));
        } else if auto_procure {
            let short = round2(need - have);
            let price = state
                .ship_company
                .market_prices
                .get(mat)
                .copied()
                .unwrap_or(8.0);
            trade_to_spend += round2(short * price);
            if have > 0.0 {
                mat_to_consume.push((mat.clone(), have));
            }
            procured.push((mat.clone(), short));
        } else {
            return Err(CoreError::InvalidAction(format!(
                "备料不足：缺少 {mat} {:.1}（可先自行加工或勾选自动采购补足）",
                need - have
            )));
        }
    }

    let trade_have = state
        .resources
        .get("trade")
        .map(|m| m.to_f64())
        .unwrap_or(0.0);
    if trade_to_spend > trade_have + 0.001 {
        return Err(CoreError::InvalidAction(format!(
            "贸易信用不足以补购缺口材料（需 {:.1}，现有 {:.1}）",
            trade_to_spend, trade_have
        )));
    }

    // Commit deductions atomically.
    for (k, n) in parts_to_consume {
        if let Some(cur) = state.ship_company.parts_inventory.get_mut(&k) {
            *cur = cur.saturating_sub(n);
            if *cur == 0 {
                state.ship_company.parts_inventory.remove(&k);
            }
        }
    }
    for (mat, amt) in mat_to_consume {
        consume_material(state, &mat, amt);
        *state
            .ship_company
            .monthly_demand_delta
            .entry(mat)
            .or_insert(0.0) += amt;
    }
    for (mat, amt) in procured {
        *state
            .ship_company
            .monthly_demand_delta
            .entry(mat)
            .or_insert(0.0) += amt * 1.25;
    }
    if trade_to_spend > 0.0 {
        if let Some(t) = state.resources.get_mut("trade") {
            *t = t.saturating_sub(Milli::from_f64(trade_to_spend));
        }
    }

    let job_id = format!("build_{}", &Uuid::new_v4().simple().to_string()[..8]);
    let is_prototype = contract_id.is_none() || !bp.prototype_tested;

    state.ship_company.shipyard_builds.push(ShipyardBuildJob {
        id: job_id,
        blueprint_id: bp.id,
        blueprint_name: bp.name,
        contract_id: contract_id.map(str::to_string),
        is_prototype,
        total_labor: report.total_labor_hours,
        completed_labor: 0,
        stage_index: 0,
        stage_name: BUILD_STAGES[0].into(),
        started_on: state.date.clone(),
        material_cost_paid: round2(trade_to_spend),
    });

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
        return Err(CoreError::InvalidAction("标准/廉价基础工艺属于公有技术，不可申请专利".into()));
    }
    if let Some(ref pre) = proc.prerequisite_rd {
        if !state.rd.completed.contains(pre) {
            return Err(CoreError::InvalidAction("尚未完成该工艺的研发课题，无法登记专利".into()));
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
        return Err(CoreError::InvalidAction("专利注册需 80 贸易信用，当前资金不足".into()));
    }
    state.resources.insert("trade".into(), trade_have - filing_fee);

    state.ship_company.patents.push(PatentRecord {
        id: format!("pat_{}", &Uuid::new_v4().simple().to_string()[..8]),
        owner_id: "player".into(),
        owner_name: state.company_name.clone(),
        process_id: proc.id.clone(),
        process_name: proc.name.clone(),
        registered_on: state.date.clone(),
        royalty_per_month: proc.royalty_per_month,
        licensees: Vec::new(),
        total_royalties_earned: 0.0,
    });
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

    // Update price anchors to the new world pack scarcity and regenerate open market contracts.
    for res in &rules.resources {
        if res.tradable {
            let mult = pack.resource_scarcity.get(&res.id).copied().unwrap_or(1.0);
            state
                .ship_company
                .market_prices
                .insert(res.id.clone(), round2(((res.base_market_price + 1) as f64) * mult));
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
    for role in ["mining", "transport", "warship"] {
        let c = generate_contract_for_role(
            rules,
            &mut state.ship_company,
            role,
            &state.date,
            &mut rng,
            1.0,
        );
        state.ship_company.contracts_available.push(c);
    }
    Ok(())
}

/// Advance all ship-company subsystems for 1 month:
/// 1. Shipyard multi-stage builds & contract deliveries
/// 2. Contract deadlines & penalties
/// 3. Patent royalties
/// 4. Coarse-grained Lua NPC company simulation (all NPCs in one batch call)
/// 5. World-pack market clearing & new contract generation
pub fn advance_month(
    state: &mut WorldState,
    rules: &GameRules,
    hooks: &dyn ScriptHooks,
    notes: &mut Vec<String>,
) -> Result<(), CoreError> {
    // Refresh monthly capacities from homeworld buildings + R&D modifiers.
    let eff_mult = 1.0
        + state
            .rd
            .unlocked_modifiers
            .get("shipyard_efficiency_mult")
            .copied()
            .unwrap_or(0.0);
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
        ((110.0 + f64::from(foundry_cnt) * 35.0) * eff_mult).round() as u32;
    state.ship_company.factory_labor_capacity =
        ((90.0 + f64::from(factory_cnt + foundry_cnt) * 30.0) * eff_mult).round() as u32;
    state.ship_company.factory_labor_used_this_month = 0;

    // 1. Advance shipyard builds across 4 engineering stages.
    let mut labor_pool = state.ship_company.shipyard_labor_capacity;
    let mut finished_jobs = Vec::new();
    let mut remaining_jobs = Vec::new();
    for mut job in std::mem::take(&mut state.ship_company.shipyard_builds) {
        if labor_pool > 0 {
            let need = job.total_labor.saturating_sub(job.completed_labor);
            let spend = need.min(labor_pool);
            job.completed_labor += spend;
            labor_pool -= spend;
        }
        let ratio = f64::from(job.completed_labor) / f64::from(job.total_labor.max(1));
        let idx = ((ratio * (BUILD_STAGES.len() as f64)).floor() as usize)
            .min(BUILD_STAGES.len() - 1);
        job.stage_index = idx;
        job.stage_name = BUILD_STAGES[idx].into();
        if job.completed_labor >= job.total_labor {
            finished_jobs.push(job);
        } else {
            remaining_jobs.push(job);
        }
    }
    state.ship_company.shipyard_builds = remaining_jobs;

    for job in finished_jobs {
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
                // Pay trade credit reward & grant R&D points + faction reputation.
                let cap = state
                    .capacity
                    .get("trade")
                    .copied()
                    .unwrap_or(Milli::from_int(50_000));
                let cur = state.resources.get("trade").copied().unwrap_or(Milli::ZERO);
                let next_trade = (cur + Milli::from_f64(contract.reward_trade)).min(cap);
                state.resources.insert("trade".into(), next_trade);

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
                notes.push(format!(
                    "{} · 交付「{}」（蓝图 {}）：回款 +{:.0} 贸易信用，获研发点与派系声望",
                    state.date, contract.title, job.blueprint_name, contract.reward_trade
                ));
                state.ship_company.deliveries.push(DeliveryRecord {
                    date: state.date.clone(),
                    contract_title: contract.title,
                    faction_name: contract.faction_name,
                    blueprint_name: job.blueprint_name,
                    reward_trade: contract.reward_trade,
                    rd_gained: contract.rd_reward,
                    is_prototype: job.is_prototype,
                });
            }
        } else {
            // Prototype trial completed: grant engineering R&D breakthrough points.
            let pts = 85.0;
            *state
                .rd
                .stored_points
                .entry("engineering".into())
                .or_insert(Milli::ZERO) += Milli::from_f64(pts);
            notes.push(format!(
                "{} · 原型机「{}」试航验收完成：蓝图成熟度提升，入账 +{:.0} 工程学研发点",
                state.date, job.blueprint_name, pts
            ));
            state.ship_company.deliveries.push(DeliveryRecord {
                date: state.date.clone(),
                contract_title: "内部原型试航".into(),
                faction_name: state.company_name.clone(),
                blueprint_name: job.blueprint_name,
                reward_trade: 0.0,
                rd_gained: BTreeMap::from([("engineering".into(), pts)]),
                is_prototype: true,
            });
        }
    }

    // 2. Tick active contract deadlines; apply penalty on expiration.
    let mut still_active = Vec::new();
    for mut c in std::mem::take(&mut state.ship_company.contracts_active) {
        c.months_remaining = c.months_remaining.saturating_sub(1);
        if c.months_remaining == 0 {
            let cur = state.resources.get("trade").copied().unwrap_or(Milli::ZERO);
            state.resources.insert(
                "trade".into(),
                cur.saturating_sub(Milli::from_f64(c.penalty_trade)),
            );
            if let Some(f) = state.ship_company.factions.get_mut(&c.faction_id) {
                f.reputation = (f.reputation - 8).clamp(-100, 100);
            }
            notes.push(format!(
                "{} · 订单「{}」逾期违约：扣除罚金 {:.0} 贸易信用",
                state.date, c.title, c.penalty_trade
            ));
        } else {
            still_active.push(c);
        }
    }
    state.ship_company.contracts_active = still_active;

    // 3. Collect ongoing monthly royalties on all active patents.
    for pat in &mut state.ship_company.patents {
        let active_licensees = pat.licensees.len();
        if active_licensees == 0 {
            continue;
        }
        let total = round2(pat.royalty_per_month * (active_licensees as f64));
        pat.total_royalties_earned = round2(pat.total_royalties_earned + total);

        if pat.owner_id == "player" {
            let cap = state
                .capacity
                .get("trade")
                .copied()
                .unwrap_or(Milli::from_int(50_000));
            let cur = state.resources.get("trade").copied().unwrap_or(Milli::ZERO);
            state
                .resources
                .insert("trade".into(), (cur + Milli::from_f64(total)).min(cap));
        } else if let Some(owner_npc) = state
            .ship_company
            .npc_companies
            .iter_mut()
            .find(|n| n.id == pat.owner_id)
        {
            owner_npc.cash = round2(owner_npc.cash + total);
            owner_npc.royalty_income_total = round2(owner_npc.royalty_income_total + total);
        }

        for lic_id in &pat.licensees {
            if let Some(lic_npc) = state
                .ship_company
                .npc_companies
                .iter_mut()
                .find(|n| n.id == *lic_id)
            {
                let pay_amt = pat.royalty_per_month.min(lic_npc.cash.max(0.0));
                lic_npc.cash = round2(lic_npc.cash - pay_amt);
                lic_npc.royalty_paid_total = round2(lic_npc.royalty_paid_total + pay_amt);
            }
        }
    }

    // 4. Coarse-grained Lua simulation for all NPC ship companies (1 call per month).
    let npc_instructions = hooks.simulate_npc_month(state, rules)?;
    apply_npc_instructions(state, rules, npc_instructions);

    // 5. Coarse-grained Lua world-pack market clearing & contract board replenishment.
    let market_adj = hooks.evaluate_world_market(state, rules)?;
    clear_market_and_refresh_contracts(state, rules, market_adj.reward_mult, market_adj.price_pressure);

    Ok(())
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
        {
            let npc = &mut state.ship_company.npc_companies[npc_idx];
            // Fixed overhead keeps cash from diverging exponentially over 10 years.
            let overhead = 24.0 + (f64::from(npc.shipyard_capacity) * 0.12);
            npc.cash = round2((npc.cash - overhead).max(80.0));

            if npc.active_build_months > 0 {
                npc.active_build_months -= 1;
                if npc.active_build_months == 0 {
                    let reward = npc.active_build_reward;
                    npc.cash = round2(npc.cash + reward);
                    npc.revenue_total = round2(npc.revenue_total + reward);
                    npc.total_deliveries += 1;
                    npc.rd_points = round2(npc.rd_points + 45.0);
                    if let Some(role) = npc.active_build_role.take() {
                        *npc.deliveries_by_role.entry(role).or_insert(0) += 1;
                    }
                    npc.active_build_reward = 0.0;
                }
            }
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

                    // Feed NPC material demand into shared market clearing pressure.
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

        // Optional shipyard expansion when cash reserve is strong.
        if inst.expand_shipyard {
            let npc = &mut state.ship_company.npc_companies[npc_idx];
            if npc.cash >= 950.0 && npc.shipyard_capacity < 260 {
                npc.cash = round2(npc.cash - 360.0);
                npc.shipyard_capacity += 20;
            }
        }

        // Recompute net worth (cash + shipyard valuation + patents + R&D assets).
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

    // Mean-reverting price update bounded strictly to [0.65x, 1.85x] of baseline anchor.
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
        // Gentle demand impact + 18% mean reversion per month guarantees 10-year stability.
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

    // Expire stale open contracts and replenish board to 5-6 offers based on world pack weights.
    state
        .ship_company
        .contracts_available
        .retain_mut(|c| {
            c.months_remaining = c.months_remaining.saturating_sub(1);
            c.months_remaining > 2
        });

    let mut rng = DeterministicRng::from_label(
        &state.seed,
        &format!("contracts_m:{}", state.months_elapsed),
    );
    let target_open = 6_usize;
    while state.ship_company.contracts_available.len() < target_open {
        let role = pick_weighted_role(pack, &mut rng);
        let c = generate_contract_for_role(
            rules,
            &mut state.ship_company,
            role,
            &state.date,
            &mut rng,
            lua_reward_mult.clamp(0.75, 1.45),
        );
        state.ship_company.contracts_available.push(c);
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
