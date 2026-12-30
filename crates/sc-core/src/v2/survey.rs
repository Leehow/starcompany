//! StarCompany V2 Independent Deep-Space Survey / Exploration Agency & Survey Ship Procurement.
//!
//! Hard invariants:
//! - 100% pure-integer fixed-point arithmetic (`Milli(i64)` / `u128` / `i128` / `bp`), ZERO `f64`.
//! - Daily ticks read pre-baked `world.luts().baked_rules["survey_daily"]` (`DailyLuaCalls == 0`).
//! - Command quotes, order pricing, and vessel capability formulas run in `scripts/v2/world/survey_and_galaxy.lua`.
//! - Deterministic `BTreeMap` / `BTreeSet` iteration only (ZERO `HashMap`).
//! - All monetary flows strictly via `world.ledger` honoring SFC I1–I4.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use sc_v2_data::ops::lut::BakedLutBank;
use sc_v2_data::types::CompiledV2Data;

use crate::hooks::CoreError;
use crate::milli::Milli;
use crate::v2::corp_industry;
use crate::v2::policy_host::{
    eval_data_lua_policy, eval_world_lua_policy, NullPolicyHost, PolicyHost,
};
use crate::v2::types::{
    AccountId, BlueprintV2, EmpireWonderKind, EscrowSubAccount, FrozenShipSpecs, HullClass,
    JitProcurementChannel, SurveyAgencyState, SurveyOrder, SurveyShip, SurveyShipOrderOffer,
    WorldV2, SURVEY_SHIP_MIN_PRICE_TRADE,
};

/// Base daily survey progress rate in bp (`700 bp/day` ≈ 14–15 days at 1.0x ship * 1.0x crew * 1.0x budget).
pub const BASE_SURVEY_DAILY_RATE_BP: u32 = 700;
pub const SURVEY_STANDARD_FEE: i64 = 40;
pub const SURVEY_EXPEDITED_FEE: i64 = 100;
pub const SURVEY_ROYAL_RUSH_FEE: i64 = 200;

fn fmt_milli(m: Milli) -> String {
    let raw = m.raw();
    let sign = if raw < 0 { "-" } else { "" };
    let abs = raw.unsigned_abs();
    let whole = abs / 1_000;
    let frac = (abs % 1_000) / 10;
    if frac == 0 {
        format!("{sign}{whole}")
    } else {
        format!("{sign}{whole}.{frac:02}")
    }
}

fn resource_zh_name(res_id: &str) -> &str {
    match res_id {
        "minerals" => "基础矿物",
        "energy" => "能源电池",
        "food" => "战略粮食",
        "alloys" => "星舰合金",
        "consumer_goods" => "消费品",
        "luxury_goods" => "奢侈品",
        "composites" => "复合材料",
        "superconductors" => "超导元件",
        "armor_plate" => "装甲板",
        "rare_gas" => "稀有气体",
        _ => res_id,
    }
}

fn default_agency_name(world: &WorldV2, polity_id: &str) -> String {
    if let Some(pol) = world.polities.get(polity_id) {
        let short: String = pol.name.chars().take(2).collect();
        if !short.is_empty() {
            return format!("{short}星海勘探公司");
        }
    }
    "星海深空勘探公司".to_string()
}

fn survey_daily_rule(luts: &BakedLutBank, key: &str, fallback: i64) -> i64 {
    luts.rule_i64(&format!("/survey_daily/{key}"), fallback)
}

#[derive(Clone, Copy)]
struct SurveyDailyCfg {
    base_daily_rate_bp: u128,
    min_ship_cap_bp: u32,
    min_skill_bp: u32,
    min_daily_rate_bp: u32,
    max_daily_rate_bp: u32,
    initial_ship_cap_bp: u32,
    skill_gain_per_survey_bp: u32,
    max_crew_skill_bp: u32,
    max_agency_ships: usize,
    ai_commercial_max_ships: usize,
    min_price_cr: i64,
    max_offer_reward_cr: i64,
    offer_expiry_days: u64,
    min_capability_bp: u32,
    commercial_ship_cap_bp: u32,
}

impl SurveyDailyCfg {
    fn from_bundle(_d: &CompiledV2Data, luts: Option<&BakedLutBank>) -> Self {
        let get = |key: &str, fb: i64| -> i64 {
            luts.map(|l| survey_daily_rule(l, key, fb)).unwrap_or(fb)
        };
        let min_rate = get("min_daily_rate_bp", 250).max(1) as u32;
        Self {
            base_daily_rate_bp: get("base_daily_rate_bp", BASE_SURVEY_DAILY_RATE_BP as i64).max(1)
                as u128,
            min_ship_cap_bp: get("min_ship_cap_bp", 5_000).max(1) as u32,
            min_skill_bp: get("min_skill_bp", 5_000).max(1) as u32,
            min_daily_rate_bp: min_rate,
            max_daily_rate_bp: get("max_daily_rate_bp", 5_000).max(min_rate as i64) as u32,
            initial_ship_cap_bp: get("initial_ship_cap_bp", 10_000).max(1) as u32,
            skill_gain_per_survey_bp: get("skill_gain_per_survey_bp", 250).max(0) as u32,
            max_crew_skill_bp: get("max_crew_skill_bp", 22_000).max(5_000) as u32,
            max_agency_ships: get("max_agency_ships", 4).max(1) as usize,
            ai_commercial_max_ships: get("ai_commercial_max_ships", 3).max(1) as usize,
            min_price_cr: get("min_price_cr", SURVEY_SHIP_MIN_PRICE_TRADE),
            max_offer_reward_cr: get("max_offer_reward_cr", 480),
            offer_expiry_days: get("offer_expiry_days", 90).max(1) as u64,
            min_capability_bp: get("min_capability_bp", 11_000).max(1) as u32,
            commercial_ship_cap_bp: get("commercial_ship_cap_bp", 11_500).max(1) as u32,
        }
    }

    #[inline]
    fn from_world(w: &WorldV2) -> Self {
        use crate::v2::policy_host::DerivedRules;
        thread_local! {
            static LAST: std::cell::RefCell<Option<DerivedRules<SurveyDailyCfg>>> =
                const { std::cell::RefCell::new(None) };
        }
        *LAST.with(|cached| DerivedRules::load(cached, w, Self::from_bundle))
    }
}

#[inline]
fn compute_rate_bp_with_cfg(
    cfg: &SurveyDailyCfg,
    ship_cap: u32,
    crew_skill_bp: u32,
    funding_mult_bp: u32,
) -> u32 {
    let ship_bp = ship_cap.max(cfg.min_ship_cap_bp) as u128;
    let skill_bp = crew_skill_bp.max(cfg.min_skill_bp) as u128;
    let fund_bp = funding_mult_bp.max(10_000) as u128;
    let rate =
        (cfg.base_daily_rate_bp * ship_bp / 10_000 * skill_bp / 10_000 * fund_bp / 10_000) as u32;
    rate.clamp(cfg.min_daily_rate_bp, cfg.max_daily_rate_bp)
}

#[inline]
fn compute_order_daily_rate_bp_with_cfg(
    cfg: &SurveyDailyCfg,
    agency: &SurveyAgencyState,
    order: &SurveyOrder,
) -> u32 {
    let ship_cap = order
        .assigned_ship_id
        .as_deref()
        .and_then(|sid| agency.ships.iter().find(|s| s.id == sid))
        .map(|s| s.capability_bp)
        .unwrap_or_else(|| {
            agency
                .ships
                .iter()
                .map(|s| s.capability_bp)
                .max()
                .unwrap_or(cfg.initial_ship_cap_bp)
                .max(cfg.min_ship_cap_bp)
        });
    compute_rate_bp_with_cfg(cfg, ship_cap, agency.crew_skill_bp, order.funding_mult_bp)
}

fn compute_rate_bp_with_luts(
    luts: &BakedLutBank,
    ship_cap: u32,
    crew_skill_bp: u32,
    funding_mult_bp: u32,
) -> u32 {
    let base = survey_daily_rule(luts, "base_daily_rate_bp", BASE_SURVEY_DAILY_RATE_BP as i64)
        .max(1) as u128;
    let min_ship = survey_daily_rule(luts, "min_ship_cap_bp", 5_000).max(1) as u32;
    let min_skill = survey_daily_rule(luts, "min_skill_bp", 5_000).max(1) as u32;
    let min_rate = survey_daily_rule(luts, "min_daily_rate_bp", 250).max(1) as u32;
    let max_rate = survey_daily_rule(luts, "max_daily_rate_bp", 5_000).max(min_rate as i64) as u32;

    let ship_bp = ship_cap.max(min_ship) as u128;
    let skill_bp = crew_skill_bp.max(min_skill) as u128;
    let fund_bp = funding_mult_bp.max(10_000) as u128;
    let rate = (base * ship_bp / 10_000 * skill_bp / 10_000 * fund_bp / 10_000) as u32;
    rate.clamp(min_rate, max_rate)
}

fn best_ship_cap_bp_with_luts(luts: &BakedLutBank, agency: &SurveyAgencyState) -> u32 {
    let init_cap = survey_daily_rule(luts, "initial_ship_cap_bp", 10_000).max(1) as u32;
    let min_ship = survey_daily_rule(luts, "min_ship_cap_bp", 5_000).max(1) as u32;
    agency
        .ships
        .iter()
        .map(|s| s.capability_bp)
        .max()
        .unwrap_or(init_cap)
        .max(min_ship)
}

fn best_available_ship_and_skill_with_luts(
    luts: &BakedLutBank,
    agency: Option<&SurveyAgencyState>,
) -> (u32, u32) {
    let init_cap = survey_daily_rule(luts, "initial_ship_cap_bp", 10_000).max(1) as u32;
    let init_skill = survey_daily_rule(luts, "initial_crew_skill_bp", 10_000).max(1) as u32;
    let min_ship = survey_daily_rule(luts, "min_ship_cap_bp", 5_000).max(1) as u32;
    let min_skill = survey_daily_rule(luts, "min_skill_bp", 5_000).max(1) as u32;
    let Some(a) = agency else {
        return (init_cap, init_skill);
    };
    let cap = a
        .ships
        .iter()
        .filter(|s| s.assigned_system_id.is_none())
        .map(|s| s.capability_bp)
        .max()
        .or_else(|| a.ships.iter().map(|s| s.capability_bp).max())
        .unwrap_or(init_cap)
        .max(min_ship);
    let skill = if a.crew_skill_bp == 0 {
        init_skill
    } else {
        a.crew_skill_bp.max(min_skill)
    };
    (cap, skill)
}

pub(super) fn cancel_expedition(
    w: &mut WorldV2,
    pid: &str,
    sys: &str,
) -> Result<String, CoreError> {
    let agency = w
        .survey_agencies
        .get_mut(pid)
        .ok_or_else(|| CoreError::InvalidAction("未设勘探局".into()))?;
    let i = agency
        .orders
        .iter()
        .position(|o| o.system_id == sys)
        .ok_or_else(|| CoreError::InvalidAction("未找到勘探任务".into()))?;
    let o = &agency.orders[i];
    let total_units = 10_000u64 + u64::from(o.transit_total_days) * 500;
    let rem_units = (10_000u64 - u64::from(o.progress_bp)) + u64::from(o.transit_days_left) * 500;
    let settle_rem = ((rem_units * 10_000) / total_units.max(1)).min(10_000);
    let kept_stage = o.discovery_stage;
    let refund = super::work_orders::settle(&mut w.ledger, &o.id, settle_rem)?;
    for ship in &mut agency.ships {
        if ship.assigned_system_id.as_deref() == Some(sys) {
            ship.assigned_system_id = None;
        }
    }
    agency.orders.remove(i);
    assign_idle_ships_to_orders(agency);
    let stage_note = if kept_stage > 0 {
        format!("（已获阶段 {kept_stage}/3 勘探情报已保留）")
    } else {
        String::new()
    };
    Ok(format!(
        "勘探委托已取消，退回 {} Cr{stage_note}",
        fmt_milli(refund)
    ))
}

fn assign_idle_ships_to_orders(agency: &mut SurveyAgencyState) {
    for order in &mut agency.orders {
        if order.assigned_ship_id.is_some() {
            continue;
        }
        let free_idx = agency
            .ships
            .iter()
            .enumerate()
            .filter(|(_, s)| s.assigned_system_id.is_none())
            .max_by(|(_, a), (_, b)| {
                a.capability_bp
                    .cmp(&b.capability_bp)
                    .then_with(|| b.id.cmp(&a.id))
            })
            .map(|(i, _)| i);
        if let Some(idx) = free_idx {
            agency.ships[idx].assigned_system_id = Some(order.system_id.clone());
            order.assigned_ship_id = Some(agency.ships[idx].id.clone());
        } else {
            break;
        }
    }
}

fn build_discovery_summary(world: &WorldV2, polity_id: &str, system_id: &str) -> String {
    let Some(sys) = world.galaxy.systems.get(system_id) else {
        return format!("🔭 探明星系 {system_id}");
    };
    let sys_name = &sys.name;
    let mut hab_count = 0u32;
    let mut res_totals: BTreeMap<String, Milli> = BTreeMap::new();
    for pid in &sys.planet_ids {
        if let Some(pl) = world.galaxy.planets.get(pid) {
            if pl.habitable {
                hab_count += 1;
            }
            for did in &pl.deposits {
                if let Some(dep) = world.galaxy.deposits.get(did) {
                    *res_totals
                        .entry(dep.resource_id.clone())
                        .or_insert(Milli::ZERO) += dep.base_capacity;
                }
            }
        }
    }
    let res_text = if res_totals.is_empty() {
        "无大型矿脉".to_string()
    } else {
        res_totals
            .iter()
            .map(|(k, v)| format!("{}{}/月", resource_zh_name(k), v.raw() / 1_000))
            .collect::<Vec<_>>()
            .join("、")
    };
    let contact_note = sys
        .owner_polity
        .as_deref()
        .filter(|o| *o != polity_id)
        .and_then(|o| world.polities.get(o))
        .map(|p| format!(" · 首次接触外星政权「{}」！", p.name))
        .unwrap_or_default();

    format!("🔭 探明 {sys_name}：{hab_count} 颗宜居星，资源 {res_text}{contact_note}")
}

/// Ensure a polity has an initialized `SurveyAgencyState` with at least one starter survey vessel.
pub fn ensure_survey_agency(world: &mut WorldV2, polity_id: &str) {
    let needs_init = match world.survey_agencies.get(polity_id) {
        None => true,
        Some(a) => a.ships.is_empty(),
    };
    if !needs_init {
        return;
    }

    let luts = world.luts();
    let init_cap = survey_daily_rule(luts, "initial_ship_cap_bp", 10_000).max(1) as u32;
    let init_skill = survey_daily_rule(luts, "initial_crew_skill_bp", 10_000).max(1) as u32;
    let name = default_agency_name(world, polity_id);
    let cap_sys = world
        .polities
        .get(polity_id)
        .map(|p| p.capital_system_id.clone());
    let initial_ship = SurveyShip {
        id: format!("sv_{polity_id}_0"),
        name: "初航号深空测绘艇".into(),
        capability_bp: init_cap,
        origin: "initial".into(),
        assigned_system_id: None,
        current_system_id: cap_sys,
    };

    match world.survey_agencies.get_mut(polity_id) {
        Some(agency) => {
            if agency.polity_id.is_empty() {
                agency.polity_id = polity_id.to_string();
            }
            if agency.name.is_empty() {
                agency.name = name;
            }
            if agency.crew_skill_bp == 0 {
                agency.crew_skill_bp = init_skill;
            }
            if agency.ships.is_empty() {
                agency.ships.push(initial_ship);
            }
        }
        None => {
            world.survey_agencies.insert(
                polity_id.to_string(),
                SurveyAgencyState {
                    polity_id: polity_id.to_string(),
                    name,
                    crew_skill_bp: init_skill,
                    ships: vec![initial_ship],
                    orders: Vec::new(),
                    completed_surveys: 0,
                    active_ship_offer: None,
                    pending_shipyard_orders: 0,
                },
            );
        }
    }
}

/// Compute pure-integer daily survey progress rate in bp using pre-baked `BakedLutBank` (`0` Lua calls).
pub fn compute_order_daily_rate_bp_with_luts(
    luts: &BakedLutBank,
    agency: &SurveyAgencyState,
    order: &SurveyOrder,
) -> u32 {
    let ship_cap = order
        .assigned_ship_id
        .as_deref()
        .and_then(|sid| agency.ships.iter().find(|s| s.id == sid))
        .map(|s| s.capability_bp)
        .unwrap_or_else(|| best_ship_cap_bp_with_luts(luts, agency));
    compute_rate_bp_with_luts(luts, ship_cap, agency.crew_skill_bp, order.funding_mult_bp)
}

/// Compute pure-integer daily survey progress rate in bp (`250..=5_000`) for a `SurveyOrder`.
pub fn compute_order_daily_rate_bp(agency: &SurveyAgencyState, order: &SurveyOrder) -> u32 {
    let base_luts = NullPolicyHost::official_base().luts();
    compute_order_daily_rate_bp_with_luts(&base_luts, agency, order)
}

/// Compute the 3 authoritative survey budget tier quotes `(tier, label, fee, funding_mult_bp, est_days)` via Lua.
pub fn compute_survey_tier_quotes(
    world: &WorldV2,
    polity_id: &str,
) -> Vec<(String, String, Milli, u32, u32)> {
    let (ship_cap, skill_bp) =
        best_available_ship_and_skill_with_luts(world.luts(), world.survey_agencies.get(polity_id));
    let has_beacon = crate::v2::planetary::has_completed_wonder(
        world,
        polity_id,
        EmpireWonderKind::AstralBeacon,
    );
    let ctx = serde_json::json!({
        "op": "quotes",
        "has_astral_beacon": has_beacon,
        "ship_cap_bp": ship_cap,
        "crew_skill_bp": skill_bp,
    });
    if let Ok(out) = eval_world_lua_policy(
        world,
        "world/survey_and_galaxy.lua",
        "evaluate_survey_quotes_and_order",
        &ctx,
    ) {
        if let Some(arr) = out.get("quotes").and_then(|v| v.as_array()) {
            let parsed: Vec<(String, String, Milli, u32, u32)> = arr
                .iter()
                .filter_map(|item| {
                    let tier = item.get("tier")?.as_str()?.to_string();
                    let label = item.get("label_zh")?.as_str()?.to_string();
                    let fee_milli = item.get("fee_milli")?.as_i64()?;
                    let mult_bp = item.get("funding_mult_bp")?.as_u64()? as u32;
                    let est_days = item.get("est_days")?.as_u64()? as u32;
                    Some((tier, label, Milli(fee_milli), mult_bp, est_days))
                })
                .collect();
            if !parsed.is_empty() {
                return parsed;
            }
        }
    }
    Vec::new()
}

/// Compute standard survey fee in `Milli` from pre-baked `survey_daily` rules or active `CompiledV2Data` (`0` Lua calls).
pub fn compute_standard_survey_cost_milli(world: &WorldV2) -> Milli {
    let base_cr = world
        .try_luts()
        .and_then(|l| l.rule_at("/survey_daily/standard_base_fee_cr"))
        .and_then(serde_json::Value::as_i64)
        .unwrap_or_else(|| {
            world.data().i64_at(
                "/world/survey_and_galaxy/survey/tiers/standard/base_fee_cr",
                40,
            )
        });
    Milli::from_int(base_cr.max(0))
}

/// Compute polity-specific standard survey fee in `Milli` (honoring `AstralBeacon` discount, `0` Lua calls).
pub fn compute_standard_survey_cost_for_polity_milli(world: &WorldV2, polity_id: &str) -> Milli {
    let raw = compute_standard_survey_cost_milli(world).raw();
    if crate::v2::planetary::has_completed_wonder(world, polity_id, EmpireWonderKind::AstralBeacon)
    {
        let mult_bp = world
            .try_luts()
            .and_then(|l| l.rule_at("/survey_daily/astral_beacon_fee_mult_bp"))
            .and_then(serde_json::Value::as_i64)
            .unwrap_or_else(|| {
                world.data().i64_at(
                    "/world/survey_and_galaxy/survey/astral_beacon_fee_mult_bp",
                    6_000,
                )
            });
        let min_cr = world
            .try_luts()
            .and_then(|l| l.rule_at("/survey_daily/astral_beacon_min_fee_cr"))
            .and_then(serde_json::Value::as_i64)
            .unwrap_or_else(|| {
                world.data().i64_at(
                    "/world/survey_and_galaxy/survey/astral_beacon_min_fee_cr",
                    10,
                )
            });
        let disc = sc_v2_data::ops::math::mul_bp(raw, mult_bp);
        Milli((min_cr.max(0) * 1_000).max(disc))
    } else {
        Milli(raw)
    }
}

/// Compute survey vessel capability in bp from pre-baked `survey_daily.blueprint_capability` rules (`0` Lua calls).
pub fn compute_blueprint_survey_capability_bp_with_bundle(
    data: &CompiledV2Data,
    luts: Option<&BakedLutBank>,
    specs: &FrozenShipSpecs,
) -> u32 {
    let bc_i64 = |field: &str, fb: i64| -> i64 {
        let lp = format!("/survey_daily/blueprint_capability/{field}");
        let dp = format!("/world/survey_and_galaxy/survey/blueprint_capability/{field}");
        luts.and_then(|l| l.rule_at(&lp))
            .and_then(serde_json::Value::as_i64)
            .unwrap_or_else(|| data.i64_at(&dp, fb))
    };
    let base_bp = bc_i64("base_bp", 10_500);
    let max_bp = bc_i64("max_bp", 18_000);
    let dv_bonus = bc_i64("dv_cap_bp", 3_000).min(
        0.max(specs.delta_v_milli - bc_i64("dv_floor_milli", 3_500))
            .div_euclid(bc_i64("dv_div", 2).max(1)),
    );
    let accel_bonus = bc_i64("accel_cap_bp", 1_500).min(
        0.max(specs.accel_milli - bc_i64("accel_floor_milli", 1_200))
            .div_euclid(bc_i64("accel_div", 2).max(1)),
    );
    let ew_bonus = bc_i64("ew_cap_bp", 1_500).min(
        0.max(i64::from(specs.ew_power_bp))
            .div_euclid(bc_i64("ew_div", 2).max(1)),
    );
    let rel_bonus = bc_i64("rel_cap_bp", 1_500).min(
        0.max(i64::from(specs.reliability_bp) - bc_i64("rel_floor_bp", 8_000))
            .div_euclid(bc_i64("rel_div", 2).max(1)),
    );
    (base_bp + dv_bonus + accel_bonus + ew_bonus + rel_bonus)
        .clamp(base_bp, max_bp)
        .max(0) as u32
}

/// Compute survey vessel capability in bp bound to `data`: delegates to live
/// `world/survey_and_galaxy.lua::compute_blueprint_survey_capability` outside daily ticks
/// and baked `survey_daily.blueprint_capability` rules inside daily ticks (`0` daily Lua calls).
pub fn compute_blueprint_survey_capability_bp_with_data(
    data: &Arc<CompiledV2Data>,
    specs: &FrozenShipSpecs,
) -> u32 {
    if !crate::v2::policy_host::is_in_daily_sim_phase() {
        let ctx = serde_json::json!({
            "delta_v_milli": specs.delta_v_milli,
            "accel_milli": specs.accel_milli,
            "ew_power_bp": specs.ew_power_bp,
            "reliability_bp": specs.reliability_bp,
        });
        if let Ok(out) = eval_data_lua_policy(
            data,
            "world/survey_and_galaxy.lua",
            "compute_blueprint_survey_capability",
            &ctx,
        ) {
            if let Some(cap) = out.get("capability_bp").and_then(serde_json::Value::as_u64) {
                return cap as u32;
            }
        }
    }
    let base = CompiledV2Data::official_base();
    if data.bundle_hash == base.bundle_hash {
        let luts = crate::v2::policy_host::official_base_luts();
        compute_blueprint_survey_capability_bp_with_bundle(data, Some(&luts), specs)
    } else {
        compute_blueprint_survey_capability_bp_with_bundle(data, None, specs)
    }
}

/// Compute survey vessel capability in bp (`10_500..=18_000`) derived strictly from real ship specs.
pub fn compute_blueprint_survey_capability_bp(specs: &FrozenShipSpecs) -> u32 {
    compute_blueprint_survey_capability_bp_with_data(&CompiledV2Data::official_base(), specs)
}

/// Emit a survey ship order offer to the host MegaCorp (or purchase a commercial vessel for AI polities)
/// once the agency has sufficient accumulated fees and active workload (`0` Lua calls — uses `survey_daily` LUTs).
pub fn maybe_emit_survey_ship_offer(
    world: &mut WorldV2,
    polity_id: &str,
) -> Result<Option<String>, CoreError> {
    let cfg = SurveyDailyCfg::from_world(world);
    maybe_emit_survey_ship_offer_with_cfg(world, polity_id, &cfg)
}

fn maybe_emit_survey_ship_offer_with_cfg(
    world: &mut WorldV2,
    polity_id: &str,
    cfg: &SurveyDailyCfg,
) -> Result<Option<String>, CoreError> {
    if world.polities.get(polity_id).is_none_or(|p| p.defeated) {
        return Ok(None);
    }
    let has_host_corp = world
        .corps
        .get(&world.player_corp_id)
        .is_some_and(|c| c.host_polity_id == polity_id);
    let effective_max_ships = if has_host_corp {
        cfg.max_agency_ships
    } else {
        cfg.max_agency_ships.min(cfg.ai_commercial_max_ships)
    };
    let Some((ships_len, orders_len, completed, has_offer, pending)) =
        world.survey_agencies.get(polity_id).map(|a| {
            (
                a.ships.len(),
                a.orders.len(),
                a.completed_surveys,
                a.active_ship_offer.is_some(),
                a.pending_shipyard_orders,
            )
        })
    else {
        return Ok(None);
    };

    let workload_ready = orders_len >= ships_len || (completed as usize) >= ships_len;
    if ships_len >= effective_max_ships || has_offer || pending > 0 || !workload_ready {
        return Ok(None);
    }

    let min_price = Milli::from_int(cfg.min_price_cr);
    let bal = world
        .ledger
        .balance(&AccountId::SurveyAgency(polity_id.to_string()));
    if bal < min_price {
        return Ok(None);
    }

    let agency_name = world.survey_agencies[polity_id].name.clone();
    if has_host_corp {
        let reward_trade = bal
            .min(Milli::from_int(cfg.max_offer_reward_cr))
            .max(min_price);
        let offer_id = world.ids.alloc("svord");
        let expires_day = world.clock.day + cfg.offer_expiry_days;
        let offer = SurveyShipOrderOffer {
            id: offer_id,
            polity_id: polity_id.to_string(),
            agency_name: agency_name.clone(),
            hull_class: HullClass::Survey,
            min_capability_bp: cfg.min_capability_bp,
            reward_trade,
            expires_day,
        };
        if let Some(agency) = world.survey_agencies.get_mut(polity_id) {
            agency.active_ship_offer = Some(offer);
        }
        return Ok(Some(format!(
            "🛸 「{agency_name}」资金充裕，向星港特许公司发出新探测船采购意向（预算 {} 信用币，{} 日内有效）",
            fmt_milli(reward_trade),
            cfg.offer_expiry_days
        )));
    } else if ships_len < cfg.ai_commercial_max_ships {
        world.ledger.transfer(
            AccountId::SurveyAgency(polity_id.to_string()),
            AccountId::DomesticCorpPool(polity_id.to_string()),
            min_price,
            format!("{agency_name} 商业购置新型深空测绘艇"),
            None,
        )?;
        let sv_id = world.ids.alloc("svship");
        let num = ships_len + 1;
        let cap_sys = world
            .polities
            .get(polity_id)
            .map(|p| p.capital_system_id.clone());
        if let Some(agency) = world.survey_agencies.get_mut(polity_id) {
            agency.ships.push(SurveyShip {
                id: sv_id,
                name: format!("远望-{num}号商用测绘艇"),
                capability_bp: cfg.commercial_ship_cap_bp,
                origin: "commercial".into(),
                assigned_system_id: None,
                current_system_id: cap_sys,
            });
        }
    }

    Ok(None)
}

/// Commission the polity's Survey Agency to chart an adjacent (or fleet-occupied) unsurveyed system.
///
/// Strictly transfers fees `Polity -> SurveyAgency` via `world.ledger.transfer`, schedules the
/// expedition order, dispatches an idle survey vessel immediately if available, and checks whether
/// the agency now qualifies to place a ship procurement order.
pub fn order_survey_expedition(
    world: &mut WorldV2,
    polity_id: &str,
    system_id: &str,
    budget_tier: Option<&str>,
    extra_funding: Option<Milli>,
) -> Result<String, CoreError> {
    if !world.polities.contains_key(polity_id) {
        return Err(CoreError::InvalidAction(format!("找不到政权: {polity_id}")));
    }

    let (sys_name, already_surveyed, neighbors) = {
        let sys = world
            .galaxy
            .systems
            .get(system_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到星系: {system_id}")))?;
        (
            sys.name.clone(),
            sys.surveyed_by.contains(polity_id) || sys.owner_polity.as_deref() == Some(polity_id),
            sys.neighbors.clone(),
        )
    };
    if already_surveyed {
        return Err(CoreError::InvalidAction(format!(
            "{sys_name} 已完成深空勘探，无需重复测绘"
        )));
    }

    if world
        .survey_agencies
        .get(polity_id)
        .is_some_and(|a| a.orders.iter().any(|o| o.system_id == system_id))
    {
        return Err(CoreError::InvalidAction(
            "该星系已列入勘探排程，探测船正在赶赴测绘中".into(),
        ));
    }

    let adjacent_known = neighbors.iter().any(|nbr| {
        world.galaxy.systems.get(nbr).is_some_and(|ns| {
            ns.owner_polity.as_deref() == Some(polity_id) || ns.surveyed_by.contains(polity_id)
        })
    });
    let fleet_present = world.polities[polity_id]
        .fleets
        .values()
        .any(|f| f.system_id == system_id && !f.ship_ids.is_empty());
    if !adjacent_known && !fleet_present {
        return Err(CoreError::InvalidAction(
            "深空勘探失败：目标星系超出探测航道范围，请先勘探相邻星系或派遣舰队前进".into(),
        ));
    }

    let raw_extra = match extra_funding {
        Some(m) if m.raw() < 0 => {
            return Err(CoreError::InvalidAction("额外追加勘探经费不能为负".into()));
        }
        Some(m) => m.raw(),
        None => 0,
    };
    let req_tier = budget_tier.unwrap_or("standard");
    let (ship_cap, skill_bp) =
        best_available_ship_and_skill_with_luts(world.luts(), world.survey_agencies.get(polity_id));
    let has_beacon = crate::v2::planetary::has_completed_wonder(
        world,
        polity_id,
        EmpireWonderKind::AstralBeacon,
    );
    let order_eval = eval_world_lua_policy(
        world,
        "world/survey_and_galaxy.lua",
        "evaluate_survey_quotes_and_order",
        &serde_json::json!({
            "op": "order",
            "tier": req_tier,
            "extra_funding_milli": raw_extra,
            "has_astral_beacon": has_beacon,
            "ship_cap_bp": ship_cap,
            "crew_skill_bp": skill_bp,
        }),
    )?;
    if !order_eval
        .get("valid_tier")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
    {
        return Err(CoreError::InvalidAction(format!(
            "未知勘探档位 `{req_tier}`（可选：standard / expedited / royal_rush）"
        )));
    }
    let tier_key = order_eval
        .get("tier_key")
        .and_then(|v| v.as_str())
        .unwrap_or("standard")
        .to_string();
    let tier_label = order_eval
        .get("tier_label")
        .and_then(|v| v.as_str())
        .unwrap_or("标准测绘")
        .to_string();
    let funding_mult_bp = order_eval
        .get("funding_mult_bp")
        .and_then(|v| v.as_u64())
        .unwrap_or(10_000) as u32;
    let total_fee = Milli(
        order_eval
            .get("total_fee_milli")
            .and_then(|v| v.as_i64())
            .unwrap_or(40_000),
    );

    let order_id = world.ids.alloc("svexp");
    super::work_orders::hold(world,&order_id,AccountId::Polity(polity_id.into()),
        AccountId::SurveyAgency(polity_id.into()),total_fee,10_000,
        format!("深空勘探委托 ({sys_name} · {tier_label})"))?;
    ensure_survey_agency(world, polity_id);
    let now_day = world.clock.day;
    let luts = world
        .runtime_luts
        .clone()
        .expect("WorldV2.runtime_luts must be bound");
    let cap_sys = world.polities[polity_id].capital_system_id.clone();

    // Compute real physical star-distance flight time for the dispatched survey vessel before mutating agency!
    let selected_origin_sys = world
        .survey_agencies
        .get(polity_id)
        .and_then(|ag| {
            ag.ships
                .iter()
                .filter(|s| s.assigned_system_id.is_none())
                .max_by(|a, b| a.capability_bp.cmp(&b.capability_bp).then_with(|| b.id.cmp(&a.id)))
                .and_then(|s| s.current_system_id.clone())
        })
        .unwrap_or_else(|| cap_sys.clone());
    let transit_days = if selected_origin_sys != system_id {
        crate::v2::spacetime::ship_path_transit(
            world,
            polity_id,
            &selected_origin_sys,
            system_id,
            0,
            crate::v2::spacetime::MassTransitClass::Survey,
            true,
        )
        .map(|p| p.total_days.clamp(1, 45))
        .unwrap_or(4)
    } else {
        0
    };
    let prev_stage = world
        .galaxy
        .systems
        .get(system_id)
        .and_then(|s| s.partial_survey_stage_by.get(polity_id).copied())
        .unwrap_or(0);
    let init_progress_bp = match prev_stage {
        2 => 6_000,
        1 => 2_500,
        _ => 0,
    };

    let (agency_name, assigned_ship_name, est_days) = {
        let agency = world.survey_agencies.get_mut(polity_id).unwrap();
        let free_idx = agency
            .ships
            .iter()
            .enumerate()
            .filter(|(_, s)| s.assigned_system_id.is_none())
            .max_by(|(_, a), (_, b)| {
                a.capability_bp
                    .cmp(&b.capability_bp)
                    .then_with(|| b.id.cmp(&a.id))
            })
            .map(|(i, _)| i);

        let (assigned_ship_id, ship_name_opt) = if let Some(idx) = free_idx {
            agency.ships[idx].assigned_system_id = Some(system_id.to_string());
            (
                Some(agency.ships[idx].id.clone()),
                Some(agency.ships[idx].name.clone()),
            )
        } else {
            (None, None)
        };

        let order = SurveyOrder {
            id: order_id,
            system_id: system_id.to_string(),
            tier: tier_key,
            fee_paid: total_fee,
            funding_mult_bp,
            progress_bp: init_progress_bp,
            assigned_ship_id,
            ordered_day: now_day,
            transit_days_left: transit_days,
            transit_total_days: transit_days,
            discovery_stage: prev_stage,
        };
        let daily_rate = compute_order_daily_rate_bp_with_luts(&luts, agency, &order);
        let scan_days = (10_000u32.saturating_sub(init_progress_bp)).div_ceil(daily_rate.max(1));
        let est_days = transit_days.saturating_add(scan_days);
        agency.orders.push(order);
        (agency.name.clone(), ship_name_opt, est_days)
    };

    let offer_suffix = match maybe_emit_survey_ship_offer(world, polity_id)? {
        Some(_) => "；勘探公司已积蓄充足经费，向星港特许公司发出新探测船采购意向",
        None => "",
    };

    match assigned_ship_name {
        Some(ship_name) => Ok(format!(
            "🔭 已委托「{agency_name}」对「{sys_name}」执行{tier_label}（经费 {} 信用币，派遣「{ship_name}」启程，预计约 {est_days} 天探明）{offer_suffix}",
            fmt_milli(total_fee)
        )),
        None => Ok(format!(
            "🔭 已委托「{agency_name}」对「{sys_name}」执行{tier_label}（经费 {} 信用币，探测船均已派出，已列入待命队列，出勤后预计约 {est_days} 天探明）{offer_suffix}",
            fmt_milli(total_fee)
        )),
    }
}

/// Deterministic daily tick across all polities' Survey Agencies (sorted `BTreeMap` order).
pub fn tick_survey_agencies_day(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    let mut notes = Vec::new();
    let now_day = world.clock.day;
    let cfg = SurveyDailyCfg::from_world(world);
    let skill_gain_bp = cfg.skill_gain_per_survey_bp;
    let max_skill_bp = cfg.max_crew_skill_bp;
    let player_pid = world.player_polity_id.clone();

    let polity_ids: Vec<String> = world
        .polities
        .iter()
        .filter_map(|(pid, pol)| {
            if pol.defeated || crate::v2::wild_factions::is_non_civilized_polity(pid) {
                return None;
            }
            if pid == &player_pid || world.survey_agencies.contains_key(pid) {
                Some(pid.clone())
            } else {
                None
            }
        })
        .collect();

    for pid in polity_ids {
        let is_player = pid == player_pid;
        if world
            .survey_agencies
            .get(&pid)
            .is_none_or(|a| a.ships.is_empty())
        {
            ensure_survey_agency(world, &pid);
        }

        // Fast path when this agency has zero active survey orders:
        // avoid allocating BTreeSets / Vecs, only clean stray ship assignments, expire offers, and check ship offer.
        if world
            .survey_agencies
            .get(&pid)
            .is_some_and(|ag| ag.orders.is_empty())
        {
            if let Some(agency) = world.survey_agencies.get_mut(&pid) {
                for ship in &mut agency.ships {
                    if ship.assigned_system_id.is_some() {
                        ship.assigned_system_id = None;
                    }
                }
                if let Some(ref offer) = agency.active_ship_offer {
                    if now_day > offer.expires_day {
                        agency.active_ship_offer = None;
                    }
                }
            }
            if let Some(offer_note) = maybe_emit_survey_ship_offer_with_cfg(world, &pid, &cfg)? {
                if is_player {
                    notes.push(offer_note);
                }
            }
            continue;
        }

        // 1. Prune orders whose target system became surveyed/owned externally (e.g., fleet/claim).
        let already_known: BTreeSet<String> = world
            .survey_agencies
            .get(&pid)
            .map(|ag| {
                ag.orders
                    .iter()
                    .filter(|o| {
                        world.galaxy.systems.get(&o.system_id).is_none_or(|s| {
                            s.surveyed_by.contains(&pid)
                                || s.owner_polity.as_deref() == Some(pid.as_str())
                        })
                    })
                    .map(|o| o.system_id.clone())
                    .collect()
            })
            .unwrap_or_default();

        // 2. Assign idle vessels, advance transit & iterative survey stages, finalize completions, expire stale offers.
        let stage1_bp = world
            .try_luts()
            .map(|l| l.rule_i64("/timed_ops_daily/survey_stage1_bp", 2_500))
            .unwrap_or(2_500) as u32;
        let stage2_bp = world
            .try_luts()
            .map(|l| l.rule_i64("/timed_ops_daily/survey_stage2_bp", 6_000))
            .unwrap_or(6_000) as u32;

        let (completed_systems, interim_stage_hits): (Vec<(String, u32)>, Vec<(String, u8)>) = {
            let agency = world.survey_agencies.get_mut(&pid).unwrap();

            if !already_known.is_empty() {
                for o in agency.orders.iter().filter(|o| already_known.contains(&o.system_id)){
                    if world.ledger.work_funds.contains_key(&o.id) {
                        super::work_orders::settle(&mut world.ledger,&o.id,10_000-u64::from(o.progress_bp))?;
                    }
                }
                agency
                    .orders
                    .retain(|o| !already_known.contains(&o.system_id));
                for ship in &mut agency.ships {
                    if ship
                        .assigned_system_id
                        .as_ref()
                        .is_some_and(|sid| already_known.contains(sid))
                    {
                        ship.assigned_system_id = None;
                    }
                }
            }

            let active_ship_ids: BTreeSet<String> = agency
                .orders
                .iter()
                .filter_map(|o| o.assigned_ship_id.clone())
                .collect();
            for ship in &mut agency.ships {
                if ship.assigned_system_id.is_some() && !active_ship_ids.contains(&ship.id) {
                    ship.assigned_system_id = None;
                }
            }

            assign_idle_ships_to_orders(agency);

            let rates: Vec<u32> = agency
                .orders
                .iter()
                .map(|o| {
                    if o.assigned_ship_id.is_some() {
                        compute_order_daily_rate_bp_with_cfg(&cfg, agency, o)
                    } else {
                        0
                    }
                })
                .collect();

            let mut done_sys: Vec<(String, u32)> = Vec::new();
            let mut stage_hits: Vec<(String, u8)> = Vec::new();
            let mut freed_ships: BTreeMap<String, String> = BTreeMap::new();
            let mut arrived_ships: Vec<(String, String)> = Vec::new();
            let mut remaining_orders = Vec::with_capacity(agency.orders.len());

            for (mut order, rate) in agency.orders.drain(..).zip(rates.into_iter()) {
                if order.assigned_ship_id.is_some() && order.transit_days_left > 0 {
                    order.transit_days_left -= 1;
                    if order.transit_days_left == 0 {
                        if let Some(ref sid) = order.assigned_ship_id {
                            arrived_ships.push((sid.clone(), order.system_id.clone()));
                        }
                    }
                    remaining_orders.push(order);
                    continue;
                }
                if rate > 0 {
                    order.progress_bp = order.progress_bp.saturating_add(rate).min(10_000);
                }
                if order.discovery_stage < 1 && order.progress_bp >= stage1_bp {
                    order.discovery_stage = 1;
                    stage_hits.push((order.system_id.clone(), 1));
                }
                if order.discovery_stage < 2 && order.progress_bp >= stage2_bp {
                    order.discovery_stage = 2;
                    stage_hits.push((order.system_id.clone(), 2));
                }
                if order.progress_bp >= 10_000 {
                    order.discovery_stage = 3;
                    super::work_orders::settle(&mut world.ledger,&order.id,0)?;
                    if let Some(sid) = order.assigned_ship_id.take() {
                        freed_ships.insert(sid, order.system_id.clone());
                    }
                    agency.completed_surveys = agency.completed_surveys.saturating_add(1);
                    agency.crew_skill_bp = (agency.crew_skill_bp + skill_gain_bp).min(max_skill_bp);
                    done_sys.push((order.system_id, agency.crew_skill_bp));
                } else {
                    remaining_orders.push(order);
                }
            }
            agency.orders = remaining_orders;

            for (ship_id, dest_sys) in arrived_ships {
                if let Some(sh) = agency.ships.iter_mut().find(|s| s.id == ship_id) {
                    sh.current_system_id = Some(dest_sys);
                }
            }
            for ship in &mut agency.ships {
                if let Some(last_sys) = freed_ships.get(&ship.id) {
                    ship.assigned_system_id = None;
                    ship.current_system_id = Some(last_sys.clone());
                }
            }

            // Dispatch newly freed vessels to waiting orders (starts progressing tomorrow).
            if !freed_ships.is_empty() && !agency.orders.is_empty() {
                assign_idle_ships_to_orders(agency);
            }

            if let Some(ref offer) = agency.active_ship_offer {
                if now_day > offer.expires_day {
                    agency.active_ship_offer = None;
                }
            }

            (done_sys, stage_hits)
        };

        // 2b. Record progressive interim discovery stages (Stage 1: star/lanes, Stage 2: habitable planets)
        for (sys_id, stage) in interim_stage_hits {
            if let Some(sys) = world.galaxy.systems.get_mut(&sys_id) {
                let entry = sys.partial_survey_stage_by.entry(pid.clone()).or_insert(0);
                if stage > *entry {
                    *entry = stage;
                }
            }
            if is_player {
                if let Some(sys) = world.galaxy.systems.get(&sys_id) {
                    if stage == 1 {
                        notes.push(format!(
                            "📡 阶段 1/3 勘探回报「{}」：测得恒星谱型 {}，确认 {} 条超空间航道连接",
                            sys.name,
                            sys.star_class,
                            sys.neighbors.len()
                        ));
                    } else if stage == 2 {
                        let hab_n = sys
                            .planet_ids
                            .iter()
                            .filter(|plid| {
                                world.galaxy.planets.get(*plid).is_some_and(|p| p.habitable)
                            })
                            .count();
                        notes.push(format!(
                            "📡 阶段 2/3 勘探回报「{}」：发现 {} 颗天体（其中宜居行星 {} 颗），正展开精细矿脉测绘",
                            sys.name,
                            sys.planet_ids.len(),
                            hab_n
                        ));
                    }
                }
            }
        }

        // 3. Lift Fog of War and record discovery notices.
        for (sys_id, new_skill_bp) in completed_systems {
            if let Some(sys) = world.galaxy.systems.get_mut(&sys_id) {
                sys.surveyed_by.insert(pid.clone());
                sys.partial_survey_stage_by.insert(pid.clone(), 3);
            }
            if is_player {
                let summary = build_discovery_summary(world, &pid, &sys_id);
                let skill_whole = new_skill_bp / 100;
                let skill_tenth = (new_skill_bp % 100) / 10;
                notes.push(format!(
                    "{summary}（勘探队熟练度升至 {skill_whole}.{skill_tenth}%）"
                ));
            }
        }

        // 4. Trigger new survey ship offer / commercial purchase if agency has cash & workload.
        if let Some(offer_note) = maybe_emit_survey_ship_offer_with_cfg(world, &pid, &cfg)? {
            if is_player {
                notes.push(offer_note);
            }
        }
    }

    Ok(notes)
}

/// Accept or decline a Survey Agency's new survey ship order offer.
///
/// Commit payment and the immediate shipyard build as a single transaction.
pub fn respond_survey_ship_order(
    world: &mut WorldV2,
    corp_id: &str,
    offer_id: &str,
    accept: bool,
    blueprint_id: Option<&str>,
) -> Result<String, CoreError> {
    let host_polity_id = if let Some(c) = world.corps.get(corp_id) {
        c.host_polity_id.clone()
    } else {
        return Err(CoreError::InvalidAction(format!("找不到公司: {corp_id}")));
    };

    let found = world.survey_agencies.iter().find_map(|(pid, ag)| {
        ag.active_ship_offer
            .as_ref()
            .filter(|o| o.id == offer_id)
            .map(|o| (pid.clone(), o.clone()))
    });
    let Some((polity_id, offer)) = found else {
        return Err(CoreError::InvalidAction(format!(
            "找不到勘探船采购单: {offer_id}"
        )));
    };
    if polity_id != host_polity_id {
        return Err(CoreError::InvalidAction(
            "只能承接本国星海勘探公司的探测船采购单".into(),
        ));
    }

    if world.clock.day > offer.expires_day {
        if let Some(ag) = world.survey_agencies.get_mut(&polity_id) {
            ag.active_ship_offer = None;
        }
        return Err(CoreError::InvalidAction("该勘探船采购单已过有效期".into()));
    }
    if !accept {
        if let Some(ag) = world.survey_agencies.get_mut(&polity_id) {
            ag.active_ship_offer = None;
        }
        return Ok(format!("已婉拒「{}」的探测船采购单", offer.agency_name));
    }

    let agency_acc = AccountId::SurveyAgency(polity_id.clone());
    if offer.reward_trade <= Milli::ZERO || world.ledger.balance(&agency_acc) < offer.reward_trade {
        return Err(CoreError::InvalidAction(
            "勘探公司余额不足以全额支付探测船订单".into(),
        ));
    }
    // Zero-clone preflight check BEFORE `world.clone()`: verify blueprint, berth & JIT quote
    // (with upfront survey payment) so rejected daily AI attempts never pay full `WorldV2::clone()` cost!
    let clean_bp_req = blueprint_id.map(str::trim).filter(|s| !s.is_empty());
    let preflight_bp: Option<(String, HullClass)> = if let Some(req_bid) = clean_bp_req {
        let bp = world
            .corps
            .get(corp_id)
            .and_then(|c| c.blueprints.get(req_bid))
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到蓝图: {req_bid}")))?;
        if !bp.specs.valid {
            return Err(CoreError::InvalidAction(format!(
                "蓝图「{}」物理校验未通过，不可用于承造探测船",
                bp.name
            )));
        }
        if bp.hull_class != offer.hull_class
            && !crate::v2::ship_blocks::blueprint_capabilities(bp).can_survey
            && !matches!(
                bp.hull_class,
                HullClass::Survey | HullClass::Corvette | HullClass::Freighter | HullClass::Mining
            )
        {
            return Err(CoreError::InvalidAction(format!(
                "蓝图「{}」缺少深空勘探模块或高 Δv 机动能力，不适用于探测船采购单",
                bp.name
            )));
        }
        Some((bp.id.clone(), bp.hull_class))
    } else {
        world.corps.get(corp_id).and_then(|c| {
            c.blueprints
                .values()
                .filter(|b| {
                    b.specs.valid
                        && (b.hull_class == offer.hull_class
                            || crate::v2::ship_blocks::blueprint_capabilities(b).can_survey)
                })
                .min_by(|a, b| {
                    a.specs
                        .estimated_cost
                        .cmp(&b.specs.estimated_cost)
                        .then_with(|| a.id.cmp(&b.id))
                })
                .or_else(|| {
                    c.blueprints
                        .values()
                        .filter(|b| {
                            matches!(
                                b.hull_class,
                                HullClass::Survey
                                    | HullClass::Corvette
                                    | HullClass::Freighter
                                    | HullClass::Mining
                            ) && b.specs.valid
                        })
                        .min_by(|a, b| {
                            a.specs
                                .estimated_cost
                                .cmp(&b.specs.estimated_cost)
                                .then_with(|| a.id.cmp(&b.id))
                        })
                })
                .map(|b| (b.id.clone(), b.hull_class))
        })
    };
    let check_hull = preflight_bp
        .as_ref()
        .map(|(_, h)| *h)
        .unwrap_or(HullClass::Survey);
    let check_scale = check_hull.yard_scale();
    let (berths, busy) = world
        .corps
        .get(corp_id)
        .map(|c| {
            let b = c.assembly_yards.get(&check_scale).map(|y| y.berths).unwrap_or(0);
            let u = c
                .shipyard_jobs
                .iter()
                .filter(|j| !j.is_in_layup_mooring() && j.yard_scale.unwrap_or(check_scale) == check_scale)
                .count() as u32;
            (b, u)
        })
        .unwrap_or((0, 0));
    if busy >= berths {
        return Err(CoreError::InvalidAction(format!(
            "承接探测船采购单需占用「{}」泊位，当前已满 ({busy}/{berths})",
            check_scale.label_zh()
        )));
    }
    if let Some((ref pre_bp_id, _)) = preflight_bp {
        let q = corp_industry::quote_with_advance(
            world,
            corp_id,
            pre_bp_id,
            None,
            Some("survey_ship"),
            JitProcurementChannel::AutoCheapest,
            offer.reward_trade,
        );
        if !q.valid && !q.can_stage {
            return Err(CoreError::InvalidAction(format!(
                "无法开造探测船「{}」：{}",
                q.blueprint_name,
                q.errors.join("；")
            )));
        }
    }

    // JIT startup can touch suppliers, inventories, employees, IDs and the
    // shipyard. A failed build must roll all of them back, including the offer.
    let mut staged = world.clone();
    let result = start_survey_build(&mut staged, corp_id, polity_id, offer, blueprint_id)?;
    *world = staged;
    Ok(result)
}

fn start_survey_build(
    world: &mut WorldV2,
    corp_id: &str,
    polity_id: String,
    offer: SurveyShipOrderOffer,
    blueprint_id: Option<&str>,
) -> Result<String, CoreError> {
    let rules_data = world.data_arc();
    let rng_secret = world.rng_secret.clone();
    corp_industry::migrate_corp_v23_with_data(&world.data_arc(), world.corps.get_mut(corp_id).unwrap(), &rng_secret);

    // Select a valid blueprint matching `offer.hull_class` (or Corvette/Freighter/Mining), or synthesize one.
    let clean_bp_req = blueprint_id.map(str::trim).filter(|s| !s.is_empty());
    let (chosen_bp_id, chosen_hull) = if let Some(req_bid) = clean_bp_req {
        let bp = world
            .corps
            .get(corp_id)
            .and_then(|c| c.blueprints.get(req_bid))
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到蓝图: {req_bid}")))?;
        if !bp.specs.valid {
            return Err(CoreError::InvalidAction(format!(
                "蓝图「{}」物理校验未通过，不可用于承造探测船",
                bp.name
            )));
        }
        if bp.hull_class != offer.hull_class
            && !crate::v2::ship_blocks::blueprint_capabilities(bp).can_survey
            && !matches!(
                bp.hull_class,
                HullClass::Survey | HullClass::Corvette | HullClass::Freighter | HullClass::Mining
            )
        {
            return Err(CoreError::InvalidAction(format!(
                "蓝图「{}」缺少深空勘探模块或高 Δv 机动能力，不适用于探测船采购单",
                bp.name
            )));
        }
        (bp.id.clone(), bp.hull_class)
    } else {
        let existing = world.corps.get(corp_id).and_then(|c| {
            c.blueprints
                .values()
                .filter(|b| {
                    b.specs.valid
                        && (b.hull_class == offer.hull_class
                            || crate::v2::ship_blocks::blueprint_capabilities(b).can_survey)
                })
                .min_by(|a, b| {
                    a.specs
                        .estimated_cost
                        .cmp(&b.specs.estimated_cost)
                        .then_with(|| a.id.cmp(&b.id))
                })
                .or_else(|| {
                    c.blueprints
                        .values()
                        .filter(|b| {
                            matches!(
                                b.hull_class,
                                HullClass::Survey
                                    | HullClass::Corvette
                                    | HullClass::Freighter
                                    | HullClass::Mining
                            ) && b.specs.valid
                        })
                        .min_by(|a, b| {
                            a.specs
                                .estimated_cost
                                .cmp(&b.specs.estimated_cost)
                                .then_with(|| a.id.cmp(&b.id))
                        })
                })
                .map(|b| (b.id.clone(), b.hull_class))
        });

        if let Some(found_bp) = existing {
            found_bp
        } else {
            let slots = crate::v2::corp_industry::synthesize_slots_for_role_with_data(
                &rules_data,
                world.corps.get(corp_id),
                HullClass::Survey,
                "survey_scout",
            );
            let specs = if crate::v2::policy_host::is_in_daily_sim_phase() {
                super::contracts::build_npc_anchor_quote(
                    world,
                    &polity_id,
                    &crate::v2::types::RfqSpec {
                        hull_class: HullClass::Survey,
                        quantity: 1,
                        min_armor_milli: 0,
                        min_firepower_milli: 0,
                        min_delta_v_milli: 0,
                        max_crew_nominal: 0,
                        deadline_day: world.clock.day,
                        price_cap_per_ship: Milli::ZERO,
                    },
                )
                .specs
            } else {
                crate::v2::corp_industry::evaluate_modular_blueprint_specs_with_data(
                    &rules_data,
                    world.corps.get(corp_id),
                    HullClass::Survey,
                    &slots,
                    "proc_budget_cast",
                )
            };
            let bid = world.ids.alloc("bp");
            if let Some(c) = world.corps.get_mut(corp_id) {
                c.blueprints.insert(
                    bid.clone(),
                    BlueprintV2 {
                        id: bid.clone(),
                        owner_corp: corp_id.to_string(),
                        name: "微光级深空探测艇".to_string(),
                        hull_class: HullClass::Survey,
                        thruster_tier: 1,
                        armor_tier: 1,
                        weapon_tier: 0,
                        automation_tier: 0,
                        process_id: "proc_budget_cast".to_string(),
                        slots,
                        parent_blueprint_id: None,
                        block_number: 1,
                        prototype_tested: true,
                        maturity_bp: 1_000,
                        patent_id: None,
                        specs,
                        built_count: 0,
                        created_day: world.clock.day,
                        // --- [lego-ship-architect] ---
                        block_layout: None,
                        block_eval: None,
                    },
                );
            }
            (bid, HullClass::Survey)
        }
    };

    // An accepted order must have a berth available immediately.
    let scale = chosen_hull.yard_scale();
    let (berths, busy) = world
        .corps
        .get(corp_id)
        .map(|c| {
            let b = c.assembly_yards.get(&scale).map(|y| y.berths).unwrap_or(0);
            let u = c
                .shipyard_jobs
                .iter()
                .filter(|j| !j.is_in_layup_mooring() && j.yard_scale.unwrap_or(scale) == scale)
                .count() as u32;
            (b, u)
        })
        .unwrap_or((0, 0));
    if busy >= berths {
        return Err(CoreError::InvalidAction(format!(
            "承接探测船采购单需占用「{}」泊位，当前已满 ({busy}/{berths})",
            scale.label_zh()
        )));
    }

    let key = format!("sdeal|{}|{}", offer.id, polity_id);
    world.ledger.transfer(
        AccountId::SurveyAgency(polity_id.clone()),
        AccountId::Corp(corp_id.into()),
        offer.reward_trade,
        format!("{} 探测船成交全款", offer.agency_name),
        None,
    )?;
    corp_industry::start_ship_build_v2(
        world,
        corp_id,
        &chosen_bp_id,
        None,
        None,
        Some(&key),
        Some("survey_ship"),
        None,
        Some(JitProcurementChannel::AutoCheapest),
        None,
        None,
    )?;
    world.corps.get_mut(corp_id).unwrap().monthly_revenue_acc += offer.reward_trade;
    let agency = world.survey_agencies.get_mut(&polity_id).unwrap();
    agency.active_ship_offer = None;
    agency.pending_shipyard_orders = agency.pending_shipyard_orders.saturating_add(1);
    Ok(format!(
        "已签约「{}」探测船采购单并入坞排产，全款 {} 已到账",
        offer.agency_name,
        fmt_milli(offer.reward_trade)
    ))
}

fn settle_legacy_order(world: &mut WorldV2, corp_id: &str, key: &str) -> Result<(), CoreError> {
    let escrow = AccountId::Escrow {
        contract_id: key.into(),
        sub: EscrowSubAccount::Retention,
    };
    let balance = world.ledger.balance(&escrow);
    if balance > Milli::ZERO {
        world.ledger.transfer(
            escrow.clone(),
            AccountId::Corp(corp_id.into()),
            balance,
            format!("旧探测船订单 {key} 补付剩余托管款"),
            None,
        )?;
        world.corps.get_mut(corp_id).unwrap().monthly_revenue_acc += balance;
    }
    world.ledger.close_account(&escrow)
}

/// Match legacy escrow to its actual builder by the persisted order key.
/// A completed migration leaves no balance to pay on reload or delivery.
pub fn settle_legacy_survey_orders(world: &mut WorldV2) -> Result<(), CoreError> {
    let orders = world
        .corps
        .iter()
        .flat_map(|(cid, c)| {
            c.shipyard_jobs.iter().filter_map(move |job| {
                job.house_deal_id
                    .as_ref()
                    .filter(|key| key.starts_with("sdeal|"))
                    .map(|key| (cid.clone(), key.clone()))
            })
        })
        .collect::<Vec<_>>();
    for (cid, key) in orders {
        settle_legacy_order(world, &cid, &key)?;
    }
    Ok(())
}

/// Convert the finished hull to an agency ship without charging the buyer again.
pub fn complete_survey_ship_delivery(
    world: &mut WorldV2,
    corp_id: &str,
    escrow_key: &str,
    ship_name: &str,
    bp: &BlueprintV2,
    ship_id: &str,
) -> Result<String, CoreError> {
    let parts: Vec<&str> = escrow_key.split('|').collect();
    let polity_id = parts
        .get(2)
        .copied()
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| world.corps.get(corp_id).map(|c| c.host_polity_id.clone()))
        .unwrap_or_else(|| world.player_polity_id.clone());

    if !escrow_key.starts_with("sdeal|")
        || !world.corps.contains_key(corp_id)
        || !world
            .assets
            .ships
            .get(ship_id)
            .is_some_and(|s| s.owner == crate::v2::types::OwnerId::Corp(corp_id.into()))
    {
        return Err(CoreError::InvalidAction(
            "探测船不存在、已交付或不属于该船厂".into(),
        ));
    }
    settle_legacy_order(world, corp_id, escrow_key)?;
    world.corps.get_mut(corp_id).unwrap().total_deliveries += 1;

    let capability_bp = if crate::v2::policy_host::is_in_daily_sim_phase() {
        compute_blueprint_survey_capability_bp_with_bundle(
            world.data(),
            world.try_luts(),
            &bp.specs,
        )
    } else {
        compute_blueprint_survey_capability_bp_with_data(&world.data_arc(), &bp.specs)
    };
    world.assets.ships.remove(ship_id);
    world.assets.ship_cohorts.remove(ship_id);

    ensure_survey_agency(world, &polity_id);
    let sv_id = world.ids.alloc("svship");
    let cap_sys = world
        .polities
        .get(&polity_id)
        .map(|p| p.capital_system_id.clone());
    let agency_name = {
        let agency = world.survey_agencies.get_mut(&polity_id).unwrap();
        agency.ships.push(SurveyShip {
            id: sv_id,
            name: format!("{ship_name} (测绘型)"),
            capability_bp,
            origin: "shipyard_built".into(),
            assigned_system_id: None,
            current_system_id: cap_sys,
        });
        agency.pending_shipyard_orders = agency.pending_shipyard_orders.saturating_sub(1);
        agency.name.clone()
    };

    Ok(format!(
        "总装厂完工交付新型深空测绘艇「{ship_name} (测绘型)」予「{agency_name}」（测绘性能 {}%）",
        capability_bp / 100
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::v2::ai::V2AiWeights;
    use crate::v2::engine::{apply_command, new_world_v2, step_day_v2};
    use crate::v2::types::{CommandEnvelope, GalaxySpec, Seat, SeatCommand, V2RulesConfig};

    fn make_world() -> WorldV2 {
        let spec = GalaxySpec {
            map_seed: "survey_loop_seed".into(),
            system_count: 32,
            empire_count: 3,
            use_static_test_map: false,
        };
        new_world_v2(
            "room_survey".into(),
            &spec,
            "星穹皇室".into(),
            "轨道重工".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap()
    }

    fn exec(world: &mut WorldV2, seat: Seat, cmd: SeatCommand) -> crate::v2::types::CommandReceipt {
        let seq = world.last_applied_seq + 1;
        apply_command(
            world,
            &CommandEnvelope {
                room_id: world.room_id.clone(),
                server_seq: seq,
                seat,
                nonce: seq,
                target_day: Some(world.clock.day),
                cmd,
            },
        )
    }

    #[test]
    fn survey_offer_requires_full_funds_and_reverts_failed_jit() {
        let mut w = make_world();
        let pid = w.player_polity_id.clone();
        let cid = w.player_corp_id.clone();
        let buyer = AccountId::SurveyAgency(pid.clone());
        let seller = AccountId::Corp(cid.clone());
        let starting = w.ledger.balance(&buyer);
        let price = starting + Milli::from_int(320);
        w.survey_agencies.get_mut(&pid).unwrap().active_ship_offer = Some(SurveyShipOrderOffer {
            id: "survey-test".into(),
            polity_id: pid.clone(),
            agency_name: "勘探公司".into(),
            hull_class: HullClass::Survey,
            min_capability_bp: 11000,
            reward_trade: price,
            expires_day: w.clock.day + 90,
        });
        let attempt = |w: &mut WorldV2| {
            respond_survey_ship_order(w, &cid, "survey-test", true, Some("bp_survey_mk1"))
        };
        let cash = w.ledger.balance(&seller);
        let revenue = w.corps[&cid].monthly_revenue_acc;
        assert!(attempt(&mut w).is_err());
        assert_eq!(w.ledger.balance(&buyer), starting);
        assert_eq!(w.ledger.balance(&seller), cash);
        w.ledger
            .transfer(
                AccountId::Polity(pid.clone()),
                buyer.clone(),
                price - starting,
                "勘探经费",
                None,
            )
            .unwrap();
        // Force a JIT failure after the agency has offered and funded the full price.
        w.corps
            .get_mut(&cid)
            .unwrap()
            .blueprints
            .get_mut("bp_survey_mk1")
            .unwrap()
            .specs
            .material_bom
            .insert("alloys".into(), Milli::from_int(1_000_000));
        let tx = w.ledger.tx_count;
        assert!(attempt(&mut w).is_err());
        assert_eq!(w.ledger.tx_count, tx);
        assert_eq!(w.ledger.balance(&buyer), price);
        assert_eq!(w.ledger.balance(&seller), cash);
        assert_eq!(w.corps[&cid].monthly_revenue_acc, revenue);
        assert!(w.survey_agencies[&pid].active_ship_offer.is_some());
        assert_eq!(w.survey_agencies[&pid].pending_shipyard_orders, 0);
        assert!(w.corps[&cid].shipyard_jobs.is_empty());
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn survey_speed_scales_with_funding_and_skill_and_orders_shipyard_expansion() {
        let mut world = make_world();
        let pid = world.player_polity_id.clone();
        let cid = world.player_corp_id.clone();
        let lord = Seat::Lord {
            polity_id: pid.clone(),
        };
        let corp = Seat::Corp {
            corp_id: cid.clone(),
        };
        let weights = V2AiWeights::default();

        // Agency boots with 1 initial ship and 10_000 bp initial crew skill
        let init_agency = &world.survey_agencies[&pid];
        assert_eq!(init_agency.ships.len(), 1);
        assert_eq!(init_agency.crew_skill_bp, 10_000);

        // Corp boots with a low-cost starter Survey Scout blueprint (`bp_survey_mk1`)
        // that is physics-valid, strictly cheaper than min Survey Agency offer (320 Cr), and >= 110% capability!
        let starter_survey_bp = world.corps[&cid]
            .blueprints
            .get("bp_survey_mk1")
            .expect("starter corp must have bp_survey_mk1 cheap survey boat blueprint");
        assert_eq!(starter_survey_bp.hull_class, HullClass::Survey);
        assert!(
            starter_survey_bp.specs.valid,
            "bp_survey_mk1 must pass all physics checks: {:?}",
            starter_survey_bp.specs.validation_errors
        );
        assert!(
            starter_survey_bp.specs.estimated_cost < Milli::from_int(SURVEY_SHIP_MIN_PRICE_TRADE),
            "bp_survey_mk1 estimated_cost ({:?}) must be below min offer ({SURVEY_SHIP_MIN_PRICE_TRADE} Cr) so Corp turns a profit!",
            starter_survey_bp.specs.estimated_cost
        );
        let starter_cap = compute_blueprint_survey_capability_bp(&starter_survey_bp.specs);
        assert!(
            starter_cap >= 11_000,
            "bp_survey_mk1 capability ({starter_cap} bp) must meet min_capability_bp (11000)"
        );

        let cap_sys = world.polities[&pid].capital_system_id.clone();
        let frontier_neighbors: Vec<String> = world.galaxy.systems[&cap_sys]
            .neighbors
            .iter()
            .filter(|nid| !world.galaxy.systems[*nid].surveyed_by.contains(&pid))
            .cloned()
            .collect();
        assert!(
            frontier_neighbors.len() >= 2,
            "capital should have at least 2 unsurveyed frontier neighbors"
        );
        let sys_a = frontier_neighbors[0].clone();
        let sys_b = frontier_neighbors[1].clone();

        // Compare daily rates: royal_rush + extra_funding MUST be strictly faster than standard!
        let mut standard_world = world.clone();
        let r_std = exec(
            &mut standard_world,
            lord.clone(),
            SeatCommand::SurveySystem {
                system_id: sys_a.clone(),
                budget_tier: Some("standard".into()),
                extra_funding: None,
            },
        );
        assert!(r_std.ok, "{}", r_std.message);
        let std_rate = compute_order_daily_rate_bp(
            &standard_world.survey_agencies[&pid],
            &standard_world.survey_agencies[&pid].orders[0],
        );

        let r_rush = exec(
            &mut world,
            lord.clone(),
            SeatCommand::SurveySystem {
                system_id: sys_a.clone(),
                budget_tier: Some("royal_rush".into()),
                extra_funding: Some(Milli::from_int(140)),
            },
        );
        assert!(r_rush.ok, "{}", r_rush.message);
        let rush_rate = compute_order_daily_rate_bp(
            &world.survey_agencies[&pid],
            &world.survey_agencies[&pid].orders[0],
        );
        assert!(
            rush_rate > std_rate * 2,
            "royal_rush + extra_funding ({rush_rate} bp/d) must strongly outpace standard ({std_rate} bp/d)"
        );

        // Survey cash becomes spendable only once each assignment completes.
        let r_b = exec(
            &mut world,
            lord.clone(),
            SeatCommand::SurveySystem {
                system_id: sys_b.clone(),
                budget_tier: Some("expedited".into()),
                extra_funding: None,
            },
        );
        assert!(r_b.ok, "{}", r_b.message);
        assert!(world.survey_agencies[&pid].active_ship_offer.is_none());
        for _ in 0..40 {
            if world.survey_agencies[&pid].active_ship_offer.is_some(){ break; }
            step_day_v2(&mut world, &weights).unwrap();
        }

        let agency_cash = world.ledger.balance(&AccountId::SurveyAgency(pid.clone()));
        assert!(
            agency_cash >= Milli::from_int(SURVEY_SHIP_MIN_PRICE_TRADE),
            "agency should hold >= {SURVEY_SHIP_MIN_PRICE_TRADE} Cr, got {agency_cash:?}"
        );
        let offer_id = world.survey_agencies[&pid]
            .active_ship_offer
            .as_ref()
            .expect("Survey Agency must emit a SurveyShipOrderOffer to MegaCorp once funded & busy")
            .id
            .clone();

        let price = world.survey_agencies[&pid]
            .active_ship_offer
            .as_ref()
            .unwrap()
            .reward_trade;
        let revenue = world.corps[&cid].monthly_revenue_acc;
        let key = format!("sdeal|{offer_id}|{pid}");
        let escrow = AccountId::Escrow {
            contract_id: key,
            sub: EscrowSubAccount::Retention,
        };
        // MegaCorp accepts the Survey Company's ship order!
        world.rules_cfg.ship_build_time_scale_bp = 500;
        let r_accept = exec(
            &mut world,
            corp.clone(),
            SeatCommand::RespondSurveyShipOrder {
                offer_id: offer_id.clone(),
                accept: true,
                blueprint_id: None,
            },
        );
        assert!(r_accept.ok, "{}", r_accept.message);
        assert_eq!(world.survey_agencies[&pid].pending_shipyard_orders, 1);
        assert_eq!(
            world.ledger.balance(&AccountId::SurveyAgency(pid.clone())),
            agency_cash - price
        );
        assert_eq!(world.corps[&cid].monthly_revenue_acc, revenue + price);
        assert!(!world.ledger.balances.contains_key(&escrow));
        world.ledger.verify_invariants().unwrap();

        // Reconstruct an old pending order and verify the exact outstanding
        // balance is booked once, without touching the buyer or the build.
        let mut legacy = world.clone();
        let seller = AccountId::Corp(cid.clone());
        let paid = legacy.ledger.balance(&seller);
        let retained = price.mul_bp_floor(7500);
        legacy
            .ledger
            .transfer(seller.clone(), escrow.clone(), retained, "旧存档托管", None)
            .unwrap();
        legacy.corps.get_mut(&cid).unwrap().monthly_revenue_acc -= retained;
        settle_legacy_survey_orders(&mut legacy).unwrap();
        let tx = legacy.ledger.tx_count;
        settle_legacy_survey_orders(&mut legacy).unwrap();
        assert_eq!(legacy.ledger.tx_count, tx);
        assert_eq!(legacy.ledger.balance(&seller), paid);
        assert_eq!(legacy.corps[&cid].monthly_revenue_acc, revenue + price);
        assert!(!legacy.ledger.balances.contains_key(&escrow));
        assert_eq!(legacy.survey_agencies[&pid].pending_shipyard_orders, 1);
        legacy.ledger.verify_invariants().unwrap();

        // Step days until both surveys finish and the shipyard delivers the 2nd survey ship!
        for _ in 0..40 {
            step_day_v2(&mut world, &weights).unwrap();
        }

        assert!(
            world.galaxy.systems[&sys_a].surveyed_by.contains(&pid),
            "sys_a must be surveyed after stepping days"
        );
        assert!(
            world.galaxy.systems[&sys_b].surveyed_by.contains(&pid),
            "sys_b must be surveyed after stepping days"
        );
        let final_agency = &world.survey_agencies[&pid];
        assert!(
            final_agency.completed_surveys >= 2,
            "completed_surveys should increment (got {})",
            final_agency.completed_surveys
        );
        assert!(
            final_agency.crew_skill_bp > 10_000,
            "crew_skill_bp must grow with field experience (got {})",
            final_agency.crew_skill_bp
        );
        assert!(
            final_agency.ships.len() >= 2,
            "MegaCorp shipyard must deliver 2nd SurveyShip (got {})",
            final_agency.ships.len()
        );
        assert_eq!(final_agency.pending_shipyard_orders, 0);
        let built_ship = final_agency
            .ships
            .iter()
            .find(|s| s.origin == "shipyard_built")
            .expect("delivered vessel must be tagged origin='shipyard_built'");
        assert!(
            built_ship.capability_bp >= 10_500,
            "shipyard-built survey ship capability should be >= 105% (got {})",
            built_ship.capability_bp
        );
        world.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn survey_hot_reload_override_updates_tier_quotes_and_baked_daily_rate() {
        use crate::v2::policy_host::V2LuaPolicyHost;

        let mut w = make_world();
        let pid = w.player_polity_id.clone();
        let base_quotes = compute_survey_tier_quotes(&w, &pid);
        assert_eq!(base_quotes[0].2, Milli::from_int(40));

        let mut custom = (*CompiledV2Data::official_base()).clone();
        custom.bundle_hash = "test_survey_hot_reload_override".to_string();
        if let Some(sv) = custom
            .merged_json_root
            .pointer_mut("/world/survey_and_galaxy/survey")
            .and_then(|v| v.as_object_mut())
        {
            sv.insert("base_daily_rate_bp".to_string(), serde_json::json!(1400));
        }
        if let Some(std_t) = custom
            .merged_json_root
            .pointer_mut("/world/survey_and_galaxy/survey/tiers/standard")
            .and_then(|v| v.as_object_mut())
        {
            std_t.insert("base_fee_cr".to_string(), serde_json::json!(55));
        }
        let custom_arc = Arc::new(custom);
        let host = V2LuaPolicyHost::compile_and_bake(custom_arc.clone()).unwrap();
        w.bundle_hash = custom_arc.bundle_hash.clone();
        w.bind_runtime(custom_arc, host.luts());

        let new_quotes = compute_survey_tier_quotes(&w, &pid);
        assert_eq!(new_quotes[0].2, Milli::from_int(55));
        assert!(new_quotes[0].4 < base_quotes[0].4);

        let dummy_order = SurveyOrder {
            id: "svexp_test".into(),
            system_id: "sys_001".into(),
            tier: "standard".into(),
            fee_paid: Milli::from_int(55),
            funding_mult_bp: 10_000,
            progress_bp: 0,
            assigned_ship_id: None,
            ordered_day: 1,
            transit_days_left: 0,
            transit_total_days: 0,
            discovery_stage: 0,
        };
        let baked_rate =
            compute_order_daily_rate_bp_with_luts(w.luts(), &w.survey_agencies[&pid], &dummy_order);
        assert_eq!(baked_rate, 1400);
    }
}
