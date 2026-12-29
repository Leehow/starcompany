//! Phase 1 Active Blueprint Pitch -> Max-3-Round Admiralty AI Negotiation ->
//! Anti-Reroll Prototype Sea-Trial Calibration -> Slow-Tempo Shipyard Modernization Flywheel.
//!
//! Hard Engineering Invariants:
//! - 100% pure-integer fixed-point arithmetic (`Milli(i64)` / `i64` / `i128` / `bp`), ZERO `f64`.
//! - Deterministic `BTreeMap` / `BTreeSet` only (ZERO `HashMap`), ZERO `Uuid::new_v4()`.
//! - Strict Information Firewall: Admiralty AI (`evaluate_pitch_for_admiralty`) inspects ONLY
//!   public `PredictedSpecs`, `uncertainty_bp`, `corp_credibility_bp`, public rival fleet specs,
//!   own active fleet age/capability, and real Crown fiscal capacity — NEVER `rng_secret` or
//!   hidden physical coupling bias!
//! - Anti-Reroll Deterministic Calibration: Hidden sea-trial coupling bias derives strictly from
//!   `(world.rng_secret, tech_lineage_signature, material_family_signature, process_id, hull_class)`
//!   — renaming or cloning a `BlueprintV2` with identical tech/material/process/hull produces
//!   the EXACT same physical coupling bias (zero reroll exploit!), plus a bounded `±150 bp`
//!   hull-serial manufacturing tolerance.
//! - Closed SFC Ledger Conservation (I1–I4): Every prototype approval, milestone release,
//!   budget adjustment refund, Block IA rectification, merchant hull conversion, and fleet
//!   modernization refit settles through `world.ledger` (`AccountId::Polity <-> AccountId::Escrow <-> AccountId::Corp`),
//!   closing every terminal `AccountId::Escrow` sub-account at strictly zero balance.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::hooks::CoreError;
use crate::milli::Milli;
use crate::v2::corp_industry;
use crate::v2::corp_science;
use crate::v2::military::{is_warship};
use crate::v2::types::{
    fnv1a64, AccountId, BlueprintId, BlueprintV2, ContractId, ControllerKind,
    CorpId, CorpState, DeliveryLot, DeliveryLotStatus, DetRng, DiplomaticState, EscrowSubAccount,
    FrozenShipSpecs, HullClass, JitProcurementChannel, LocationId, MaterialFamily, OwnerId,
    PolityId, PolityState, ProcurementContract, ProcurementStatus, Seat, SeatCommand,
    ShipId, ShipInstance, ShipOriginV2, ShipyardJobV2, WorldV2, YardScale, DAYS_PER_MONTH_V2,
};
use crate::v2::vic3_economy;

pub const DEFAULT_CORP_CREDIBILITY_BP: i64 = 7_500;
pub const MIN_CORP_CREDIBILITY_BP: i64 = 1_500;
pub const MAX_CORP_CREDIBILITY_BP: i64 = 10_000;
pub const DEFAULT_FAMILY_UNCERTAINTY_BP: i64 = 1_400;
pub const MIN_FAMILY_UNCERTAINTY_BP: i64 = 150;
pub const MAX_NEGOTIATION_ROUNDS: u8 = 3;

/// Peacetime generational capability improvement threshold (`1_500 bp` = `+15.0%`) required
/// for Admiralty AI to approve a next-generation prototype when fleet readiness is economically saturated.
pub const PEACETIME_GENERATIONAL_GAIN_THRESHOLD_BP: i64 = 1_500;

// --- [p3-blindbox-century] Pure Emergent Fleet Scale Economics (ZERO hardcoded hull count caps!) ---
/// Pure-integer fiscal, `OriginCohort` demographic, `PortCall` supply upkeep, and 4.8x Modernization
/// Refit ROI evaluation driving natural force-structure convergence without any hardcoded ship caps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmergentNavalSustainability {
    pub recurring_monthly_revenue: Milli,
    pub sustainable_naval_monthly_budget: Milli,
    pub current_fleet_monthly_burden: Milli,
    pub projected_scale_monthly_burden: Milli,
    pub sustainable_scale_monthly_ceiling: Milli,
    pub total_empire_persons: i64,
    pub current_scale_demographic_footprint: i64,
    pub marginal_hull_demographic_footprint: i64,
    pub sustainable_demographic_ceiling: i64,
    pub modernization_refit_roi_ratio_bp: i64,
    pub can_sustain_additional_hull: bool,
}

/// Detect whether an existing `ShipInstance` was built on a `BlockChassisTier::Titan` (16-cell) frame.
pub fn is_ship_titan_chassis(world: &WorldV2, ship_id: &str, blueprint_id: &str) -> bool {
    if world
        .assets
        .ship_block_layouts
        .get(ship_id)
        .is_some_and(|l| l.chassis == crate::v2::ship_blocks::BlockChassisTier::Titan)
    {
        return true;
    }
    world.corps.values().any(|c| {
        c.blueprints.get(blueprint_id).is_some_and(|bp| {
            bp.block_layout
                .as_ref()
                .is_some_and(|l| l.chassis == crate::v2::ship_blocks::BlockChassisTier::Titan)
        })
    })
}

#[inline]
fn active_pitch_luts(world: &WorldV2) -> Option<&sc_v2_data::ops::lut::BakedLutBank> {
    let luts_arc = world.runtime_luts.as_ref()?;
    if world.data().bundle_hash
        != sc_v2_data::types::CompiledV2Data::official_base_static().bundle_hash
        && crate::v2::policy_host::try_official_base_luts()
            .is_some_and(|base_luts| std::sync::Arc::ptr_eq(luts_arc, &base_luts))
    {
        return None;
    }
    Some(luts_arc.as_ref())
}

#[inline]
fn pitch_rule_i64(
    data: &sc_v2_data::types::CompiledV2Data,
    luts: Option<&sc_v2_data::ops::lut::BakedLutBank>,
    lut_ptr: &str,
    data_ptr: &str,
    fallback: i64,
) -> i64 {
    let df = data.i64_at(data_ptr, fallback);
    luts.map(|l| l.rule_i64(lut_ptr, df)).unwrap_or(df)
}

#[inline]
fn pitch_section<'a>(
    data: &'a sc_v2_data::types::CompiledV2Data,
    luts: Option<&'a sc_v2_data::ops::lut::BakedLutBank>,
    lut_ptr: &str,
    data_ptr: &str,
) -> Option<&'a serde_json::Value> {
    luts.and_then(|l| l.rule_at(lut_ptr))
        .or_else(|| data.section(data_ptr))
}

#[inline]
fn json_i64(node: Option<&serde_json::Value>, key: &str, fallback: i64) -> i64 {
    node.and_then(|v| v.get(key))
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(fallback)
}

#[inline]
fn pitch_scale_profile_key(scale: YardScale, is_titan: bool) -> &'static str {
    if is_titan {
        "titan"
    } else {
        match scale {
            YardScale::Capital => "capital",
            YardScale::Medium => "medium",
            YardScale::Small => "small",
        }
    }
}

/// Evaluate whether `polity` can economically and demographically sustain adding one more new hull
/// of `(scale, is_titan)` vs modernizing existing hulls (4.8x superior ROI per credit-year!).
///
/// Sourced 100% from Layer-1 `data/v2/shipbuilding/pitch_and_admiralty.json` and Layer-2
/// `scripts/v2/shipbuilding/admiralty_pitch.lua::evaluate_emergent_naval_sustainability`.
pub fn evaluate_emergent_naval_sustainability(
    world: &WorldV2,
    polity: &PolityState,
    scale: YardScale,
    is_titan: bool,
) -> EmergentNavalSustainability {
    let at_war = polity
        .diplomacy
        .values()
        .any(|d| matches!(d, DiplomaticState::War { .. }));
    let raw_tax_and_tariff = polity.last_monthly_tax_revenue + polity.last_monthly_tariff_revenue;
    let treasury = world.ledger.balance(&AccountId::Polity(polity.id.clone()));
    let total_empire_persons: i64 = polity
        .pop_pools
        .values()
        .map(|pool| pool.total_persons())
        .sum();

    let food_p = vic3_economy::domestic_price(world, &polity.id, "food");
    let energy_p = vic3_economy::domestic_price(world, &polity.id, "energy");
    let alloy_p = vic3_economy::domestic_price(world, &polity.id, "alloys");

    let owner = OwnerId::Polity(polity.id.clone());
    let mut active_ships: Vec<serde_json::Value> = Vec::new();
    for sh in world.assets.ships.values() {
        if sh.owner == owner && sh.hp_milli > 0 && is_warship(sh.specs.hull_class) {
            let s_titan = is_ship_titan_chassis(world, &sh.id, &sh.blueprint_id);
            let s_scale = sh.specs.hull_class.yard_scale();
            let embarked = crate::v2::ship_cohorts::total_shipboard_persons(world, &sh.id);
            let sla_cost = world
                .assets
                .ship_maintenance
                .get(&sh.id)
                .map(|m| m.last_month_sla_due.max(m.base_hull_sla_fee))
                .unwrap_or(Milli::ZERO);
            let counts_for_target = (is_titan && s_titan) || (!is_titan && s_scale == scale);
            active_ships.push(serde_json::json!({
                "profile_key": pitch_scale_profile_key(s_scale, s_titan),
                "counts_for_target": counts_for_target,
                "embarked_persons": embarked,
                "sla_milli": sla_cost.raw(),
            }));
        }
    }

    let mut pending_contracts: Vec<serde_json::Value> = Vec::new();
    for pc in world.contracts.procurements.values() {
        if pc.buyer_polity == polity.id
            && pc.status == ProcurementStatus::Active
            && is_warship(pc.hull_class)
        {
            let pending_lots = pc
                .lots
                .iter()
                .filter(|l| {
                    matches!(
                        l.status,
                        DeliveryLotStatus::Queued | DeliveryLotStatus::InProduction
                    )
                })
                .count() as i64;
            if pending_lots > 0 {
                let p_titan = pc
                    .blueprint_id
                    .as_deref()
                    .is_some_and(|bpid| is_ship_titan_chassis(world, "", bpid));
                let p_scale = pc.hull_class.yard_scale();
                let sla_milli = if pc.seller_is_player_corp || world.corps.contains_key(&pc.seller_id)
                {
                    crate::v2::types::base_hull_monthly_sla_milli_with_data(
                        world.data(),
                        pc.hull_class,
                        p_titan,
                    )
                    .raw()
                } else {
                    0
                };
                let counts_for_target = (is_titan && p_titan) || (!is_titan && p_scale == scale);
                pending_contracts.push(serde_json::json!({
                    "profile_key": pitch_scale_profile_key(p_scale, p_titan),
                    "counts_for_target": counts_for_target,
                    "pending_lots": pending_lots,
                    "sla_milli": sla_milli,
                }));
            }
        }
    }

    let rep_hull = if is_titan {
        HullClass::Battleship
    } else {
        match scale {
            YardScale::Capital => HullClass::Battleship,
            YardScale::Medium => HullClass::Cruiser,
            YardScale::Small => HullClass::Corvette,
        }
    };
    let rep_base_sla =
        crate::v2::types::base_hull_monthly_sla_milli_with_data(world.data(), rep_hull, is_titan);

    let lua_ctx = serde_json::json!({
        "at_war": at_war,
        "raw_tax_and_tariff_milli": raw_tax_and_tariff.raw(),
        "treasury_milli": treasury.raw(),
        "total_empire_persons": total_empire_persons,
        "food_price_milli": food_p.raw(),
        "energy_price_milli": energy_p.raw(),
        "alloys_price_milli": alloy_p.raw(),
        "target_profile": pitch_scale_profile_key(scale, is_titan),
        "rep_base_sla_milli": rep_base_sla.raw(),
        "active_ships": active_ships,
        "pending_contracts": pending_contracts,
    });
    let res = if crate::v2::policy_host::is_in_daily_sim_phase() {
        evaluate_emergent_naval_sustainability_baked(
            world.data(),
            active_pitch_luts(world),
            &lua_ctx,
        )
    } else {
        crate::v2::policy_host::eval_world_lua_policy(
            world,
            "shipbuilding/admiralty_pitch.lua",
            "evaluate_emergent_naval_sustainability",
            &lua_ctx,
        )
        .expect("shipbuilding/admiralty_pitch.lua:evaluate_emergent_naval_sustainability must evaluate")
    };

    EmergentNavalSustainability {
        recurring_monthly_revenue: Milli(
            res.get("recurring_monthly_revenue_milli")
                .and_then(|v| v.as_i64())
                .unwrap_or(0),
        ),
        sustainable_naval_monthly_budget: Milli(
            res.get("sustainable_naval_monthly_budget_milli")
                .and_then(|v| v.as_i64())
                .unwrap_or(0),
        ),
        current_fleet_monthly_burden: Milli(
            res.get("current_fleet_monthly_burden_milli")
                .and_then(|v| v.as_i64())
                .unwrap_or(0),
        ),
        projected_scale_monthly_burden: Milli(
            res.get("projected_scale_monthly_burden_milli")
                .and_then(|v| v.as_i64())
                .unwrap_or(0),
        ),
        sustainable_scale_monthly_ceiling: Milli(
            res.get("sustainable_scale_monthly_ceiling_milli")
                .and_then(|v| v.as_i64())
                .unwrap_or(0),
        ),
        total_empire_persons,
        current_scale_demographic_footprint: res
            .get("current_scale_demographic_footprint")
            .and_then(|v| v.as_i64())
            .unwrap_or(0),
        marginal_hull_demographic_footprint: res
            .get("marginal_hull_demographic_footprint")
            .and_then(|v| v.as_i64())
            .unwrap_or(0),
        sustainable_demographic_ceiling: res
            .get("sustainable_demographic_ceiling")
            .and_then(|v| v.as_i64())
            .unwrap_or(0),
        modernization_refit_roi_ratio_bp: res
            .get("modernization_refit_roi_ratio_bp")
            .and_then(|v| v.as_i64())
            .unwrap_or(22_000),
        can_sustain_additional_hull: res
            .get("can_sustain_additional_hull")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
    }
}

fn evaluate_emergent_naval_sustainability_baked(
    data: &sc_v2_data::types::CompiledV2Data,
    luts: Option<&sc_v2_data::ops::lut::BakedLutBank>,
    ctx: &serde_json::Value,
) -> serde_json::Value {
    use sc_v2_data::ops::math::mul_bp;

    let sus = pitch_section(
        data,
        luts,
        "/pitch_daily/sustainability",
        "/shipbuilding/pitch_and_admiralty/sustainability",
    );
    let pitch_pol = pitch_section(
        data,
        luts,
        "/pitch_daily/pitch_policy",
        "/economy/peacetime_and_pitch/pitch",
    );
    let hull_profiles = sus.and_then(|v| v.get("hull_profiles"));
    let hull_burden_and_demo = |pk: &str, embarked: i64, food_p: i64, energy_p: i64, alloys_p: i64| -> (i64, i64) {
        let hp = hull_profiles
            .and_then(|m| m.get(pk).or_else(|| m.get("small")));
        let min_persons = json_i64(hp, "min_persons", 1_200);
        let fp_floor = json_i64(hp, "footprint_floor_persons", 1_200);
        let persons = embarked.max(min_persons);
        let demo_fp = persons.max(fp_floor);
        let stipend_milli = json_i64(hp, "stipend_cr", 0) * 1_000;
        let port_supply = json_i64(hp, "food_units", 1) * food_p
            + json_i64(hp, "energy_units", 1) * energy_p
            + json_i64(hp, "alloys_units", 0) * alloys_p;
        let reserve_milli = json_i64(hp, "drydock_reserve_cr", 2) * 1_000;
        (stipend_milli + port_supply + reserve_milli, demo_fp)
    };

    let at_war = ctx.get("at_war").and_then(serde_json::Value::as_bool).unwrap_or(false);
    let min_base_tax_milli = json_i64(sus, "min_base_tax_rev_cr", 320) * 1_000;
    let base_tax_rev = json_i64(Some(ctx), "raw_tax_and_tariff_milli", 0).max(min_base_tax_milli);
    let floor_cr = json_i64(
        pitch_pol,
        "treasury_surplus_floor_cr",
        data.peacetime_and_pitch.pitch.treasury_surplus_floor_cr,
    )
    .max(0);
    let treasury_surplus = (json_i64(Some(ctx), "treasury_milli", 0) - floor_cr * 1_000).max(0);
    let amort_months = json_i64(
        pitch_pol,
        "treasury_amortize_months",
        data.peacetime_and_pitch.pitch.treasury_amortize_months,
    )
    .max(1);
    let reserve_flow = treasury_surplus / amort_months;
    let recurring_rev = base_tax_rev + reserve_flow;

    let naval_share_bp = if at_war {
        json_i64(
            pitch_pol,
            "wartime_naval_revenue_share_bp",
            data.peacetime_and_pitch.pitch.wartime_naval_revenue_share_bp,
        )
    } else {
        json_i64(
            pitch_pol,
            "peacetime_naval_revenue_share_bp",
            data.peacetime_and_pitch.pitch.peacetime_naval_revenue_share_bp,
        )
    };
    let sustainable_budget = mul_bp(recurring_rev, naval_share_bp);

    let food_p = json_i64(Some(ctx), "food_price_milli", 0).max(json_i64(sus, "min_food_price_cr", 1) * 1_000);
    let energy_p = json_i64(Some(ctx), "energy_price_milli", 0).max(json_i64(sus, "min_energy_price_cr", 1) * 1_000);
    let alloys_p = json_i64(Some(ctx), "alloys_price_milli", 0).max(json_i64(sus, "min_alloys_price_cr", 3) * 1_000);

    let target_profile = ctx
        .get("target_profile")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("small");
    let mut current_fleet_burden = 0i64;
    let mut current_scale_burden = 0i64;
    let mut current_scale_demo = 0i64;

    if let Some(ships) = ctx.get("active_ships").and_then(serde_json::Value::as_array) {
        for sh in ships {
            let pk = sh.get("profile_key").and_then(serde_json::Value::as_str).unwrap_or("small");
            let embarked = json_i64(Some(sh), "embarked_persons", 0);
            let (b_cost, demo_fp) = hull_burden_and_demo(pk, embarked, food_p, energy_p, alloys_p);
            let hull_burden = b_cost + json_i64(Some(sh), "sla_milli", 0);
            current_fleet_burden += hull_burden;
            let match_scale = sh
                .get("counts_for_target")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(pk == target_profile);
            if match_scale {
                current_scale_burden += hull_burden;
                current_scale_demo += demo_fp;
            }
        }
    }

    if let Some(contracts) = ctx.get("pending_contracts").and_then(serde_json::Value::as_array) {
        for pc in contracts {
            let lots = json_i64(Some(pc), "pending_lots", 0);
            if lots > 0 {
                let pk = pc.get("profile_key").and_then(serde_json::Value::as_str).unwrap_or("small");
                let (mut b_cost, demo_fp) = hull_burden_and_demo(pk, 0, food_p, energy_p, alloys_p);
                b_cost += json_i64(Some(pc), "sla_milli", 0);
                let tot_b = b_cost * lots;
                current_fleet_burden += tot_b;
                let match_scale = pc
                    .get("counts_for_target")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(pk == target_profile);
                if match_scale {
                    current_scale_burden += tot_b;
                    current_scale_demo += demo_fp * lots;
                }
            }
        }
    }

    let (raw_marg, marginal_demo) = hull_burden_and_demo(target_profile, 0, food_p, energy_p, alloys_p);
    let marginal_burden = raw_marg + json_i64(Some(ctx), "rep_base_sla_milli", 0);
    let projected_fleet_burden = current_fleet_burden + marginal_burden;
    let projected_scale_burden = current_scale_burden + marginal_burden;

    let t_prof = hull_profiles.and_then(|m| m.get(target_profile).or_else(|| m.get("small")));
    let scale_budget_ceiling = mul_bp(sustainable_budget, json_i64(t_prof, "budget_ceiling_share_bp", 10_000));
    let total_persons = json_i64(Some(ctx), "total_empire_persons", 0);
    let demo_share_bp = json_i64(t_prof, "demo_ceiling_share_bp", 9_500);
    let demo_ceiling = ((i128::from(total_persons) * i128::from(demo_share_bp)).div_euclid(10_000)) as i64;
    let refit_roi_bp = json_i64(t_prof, "refit_roi_ratio_bp", 22_000);

    let fiscal_ok = projected_fleet_burden <= sustainable_budget
        && projected_scale_burden <= scale_budget_ceiling;
    let demo_ok = (current_scale_demo + marginal_demo) <= demo_ceiling;
    let can_sustain = if target_profile == "small" {
        projected_fleet_burden <= mul_bp(sustainable_budget, json_i64(sus, "small_hull_budget_flex_bp", 11_500))
    } else {
        fiscal_ok && demo_ok
    };

    serde_json::json!({
        "recurring_monthly_revenue_milli": recurring_rev,
        "sustainable_naval_monthly_budget_milli": sustainable_budget,
        "current_fleet_monthly_burden_milli": current_fleet_burden,
        "projected_scale_monthly_burden_milli": projected_scale_burden,
        "sustainable_scale_monthly_ceiling_milli": scale_budget_ceiling,
        "current_scale_demographic_footprint": current_scale_demo,
        "marginal_hull_demographic_footprint": marginal_demo,
        "sustainable_demographic_ceiling": demo_ceiling,
        "modernization_refit_roi_ratio_bp": refit_roi_bp,
        "can_sustain_additional_hull": can_sustain,
    })
}

#[inline]
fn fmt_milli_int(m: Milli) -> String {
    let raw = m.raw();
    let sign = if raw < 0 { "-" } else { "" };
    let abs = raw.unsigned_abs();
    let whole = abs / 1_000;
    let frac = (abs % 1_000) / 10;
    format!("{sign}{whole}.{frac:02}")
}

#[inline]
fn fmt_bp_pct_int(bp: i64) -> String {
    let sign = if bp < 0 { "-" } else if bp > 0 { "+" } else { "" };
    let abs = bp.unsigned_abs();
    let whole = abs / 100;
    let frac = (abs % 100) / 10;
    format!("{sign}{whole}.{frac}%")
}

#[inline]
fn fmt_bp_unsigned_pct_int(bp: i64) -> String {
    let abs = bp.max(0) as u64;
    let whole = abs / 100;
    let frac = (abs % 100) / 10;
    format!("{whole}.{frac}%")
}

#[inline]
fn scale_i64_bp(val: i64, mult_bp: i64) -> i64 {
    let prod = (val as i128) * (mult_bp as i128);
    let rounded = if prod >= 0 {
        (prod + 5_000) / 10_000
    } else {
        (prod - 5_000) / 10_000
    };
    rounded.clamp(1, i64::MAX as i128) as i64
}

// ============================= Core Data Structures =============================

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PitchKind {
    #[default]
    NewHullProgram,
    FleetModernizationRefit,
}

impl PitchKind {
    pub fn parse_str(raw: &str) -> Result<Self, CoreError> {
        match raw.trim() {
            "new_hull_program" => Ok(Self::NewHullProgram),
            "fleet_modernization_refit" => Ok(Self::FleetModernizationRefit),
            other => Err(CoreError::InvalidAction(format!(
                "无效推销类型 `{other}`（须为 new_hull_program 或 fleet_modernization_refit）"
            ))),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::NewHullProgram => "new_hull_program",
            Self::FleetModernizationRefit => "fleet_modernization_refit",
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::NewHullProgram => "新舰型原型首舰立项",
            Self::FleetModernizationRefit => "现役舰队跨代改装立项",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SeaTrialOutcome {
    OnTargetOrExceeded,
    MinorShortfall,
    SafetyRedlineFailed,
}

impl SeaTrialOutcome {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::OnTargetOrExceeded => "on_target_or_exceeded",
            Self::MinorShortfall => "minor_shortfall",
            Self::SafetyRedlineFailed => "safety_redline_failed",
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::OnTargetOrExceeded => "达标/超预期 (可定型认证 Block I)",
            Self::MinorShortfall => "轻度性能偏差 (-4%..-12% · 调价或 Block IA 整改)",
            Self::SafetyRedlineFailed => "触碰安全红线 (保留实体船壳 · 可返坞整改或改建重商船)",
        }
    }
}

/// Slow-tempo shipyard construction schedule & slipway margin economics for a pitched program
/// (`Master Spec §1.1, §1.2, §2.1, §4.1`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ProgramBuildSchedule {
    pub hull_class: Option<HullClass>,
    pub yard_scale: Option<YardScale>,
    pub pitch_kind: PitchKind,
    /// Number of serial structural assembly stages (`1` Small, `3` Medium, `4` Capital).
    pub structural_sections: u8,
    /// Active drydock days for 1-ship instrumented prototype build & sea-trial bed.
    pub prototype_drydock_days: u32,
    /// Slow-tempo multi-year full series construction horizon (days):
    /// Small `180..540d`, Medium `1440..2520d` (4–7 yrs), Capital `5040..7560d` (14–21 yrs).
    pub slow_tempo_new_build_days: u32,
    /// Modernization refit duration on existing veteran hull (`4x–6x` faster than new build!).
    pub modernization_refit_days: u32,
    /// Modernization refit price ratio in bp of new-build unit price (`2500..3500 bp` = `25%..35%`).
    pub modernization_refit_cost_bp: u16,
    /// Recommended monopoly Block I series unit price (`Milli`).
    pub monopoly_series_unit_price: Milli,
    /// Recommended modernization refit unit price (`Milli`).
    pub modernization_refit_unit_price: Milli,
    /// Estimated direct production & slipway opex cost per series hull (`Milli`).
    pub estimated_direct_cost: Milli,
    /// Realized net profit per active slipway-day (`Milli`).
    /// Medium & Capital monopoly programs yield `2.5x–4.0x` higher net profit per slipway-day than Small hulls!
    pub net_profit_per_slipway_day: Milli,
    /// Modernization refit net profit per active slipway-day (`Milli`).
    pub refit_net_profit_per_slipway_day: Milli,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SeaTrialCalibrationReport {
    pub day: u64,
    pub prototype_ship_id: ShipId,
    pub measured_specs: FrozenShipSpecs,
    pub firepower_delta_bp: i64,
    pub dv_delta_bp: i64,
    pub armor_delta_bp: i64,
    pub composite_perf_delta_bp: i64,
    pub real_cost_delta_bp: i64,
    pub serial_tolerance_bp: i64,
    pub credibility_before_bp: i64,
    pub credibility_after_bp: i64,
    pub uncertainty_before_bp: i64,
    pub uncertainty_after_bp: i64,
    pub adjusted_ceiling_price: Milli,
    pub rect_cost: Milli,
    pub outcome: SeaTrialOutcome,
    pub summary_note: String,
}

/// Authoritative lifecycle state machine for `BlueprintPitchProposal` (`Master Spec §4.1`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum PitchStage {
    Pitched,
    CounterOffered {
        round: u8,
        lord_offer_price: Milli,
        cost_overrun_share_bp: u16,
        requested_note: String,
    },
    PrototypeApproved {
        contract_id: ContractId,
        prototype_job_id: String,
    },
    SeaTrialCompleted {
        measured_specs: FrozenShipSpecs,
        real_cost_delta_bp: i64,
        outcome: SeaTrialOutcome,
    },
    CertifiedBlockI {
        follow_on_budget: Milli,
        modernization_refit_slots: u32,
    },
    /// Customer (Lord/Admiralty) requested a targeted non-keel design revision (pre-keel OR post-bare-hull).
    RevisionRequested {
        round: u8,
        directive: String,
        note: String,
    },
    /// Physical Bare-Hull Core passed sea trials and is now undergoing in-place final outfitting
    /// (+45% armor/weapons/fitouts) to graduate directly as the official Lead Warship (zero wasted keel!).
    OutfittingLeadShip {
        contract_id: ContractId,
        outfitting_job_id: String,
        ship_id: ShipId,
    },
    RectificationOffered {
        adjusted_ceiling_price: Milli,
        rect_cost: Milli,
    },
    RedlineFailed {
        hull_ship_id: Option<ShipId>,
    },
    Rejected {
        reason: String,
    },
}

impl PitchStage {
    pub fn kind_str(&self) -> &'static str {
        match self {
            Self::Pitched => "pitched",
            Self::CounterOffered { .. } => "counter_offered",
            Self::PrototypeApproved { .. } => "prototype_approved",
            Self::SeaTrialCompleted { .. } => "sea_trial_completed",
            Self::CertifiedBlockI { .. } => "certified_block_i",
            Self::RevisionRequested { .. } => "revision_requested",
            Self::OutfittingLeadShip { .. } => "outfitting_lead_ship",
            Self::RectificationOffered { .. } => "rectification_offered",
            Self::RedlineFailed { .. } => "redline_failed",
            Self::Rejected { .. } => "rejected",
        }
    }

    pub fn label_zh(&self) -> &'static str {
        match self {
            Self::Pitched => "待海军部评审",
            Self::CounterOffered { .. } => "海军部还价待回复",
            Self::PrototypeApproved { .. } => "毛坯核心测试舰在建中",
            Self::SeaTrialCompleted { .. } => "海试实测揭晓 · 待舾装转正/裁定",
            Self::CertifiedBlockI { .. } => "已定型认证 Block I · 列装/改装",
            Self::RevisionRequested { .. } => "客户要求定向修改设计",
            Self::OutfittingLeadShip { .. } => "毛坯首舰原地舾装转正中",
            Self::RectificationOffered { .. } => "海试轻度偏差 · 待调价/改图/整改",
            Self::RedlineFailed { .. } => "海试触碰红线 · 船体保留待处置",
            Self::Rejected { .. } => "评审驳回 / 谈判终止",
        }
    }

    pub fn is_active_open(&self) -> bool {
        matches!(
            self,
            Self::Pitched
                | Self::CounterOffered { .. }
                | Self::RevisionRequested { .. }
                | Self::PrototypeApproved { .. }
                | Self::OutfittingLeadShip { .. }
                | Self::SeaTrialCompleted { .. }
                | Self::RectificationOffered { .. }
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlueprintPitchProposal {
    pub id: String,
    pub corp_id: CorpId,
    pub target_polity_id: PolityId,
    pub blueprint_id: BlueprintId,
    pub blueprint_name: String,
    pub hull_class: HullClass,
    pub pitch_kind: PitchKind,
    pub tech_family_key: String,
    /// Immutable snapshot of the pitched blueprint revision at pitch time (zero hidden fields!).
    pub frozen_blueprint: BlueprintV2,
    pub predicted_specs: FrozenShipSpecs,
    pub uncertainty_bp: i64,
    pub initial_ask_price: Milli,
    pub current_ask_price: Milli,
    #[serde(default)]
    pub agreed_prototype_price: Option<Milli>,
    #[serde(default = "default_overrun_share_bp")]
    pub cost_overrun_share_bp: u16,
    #[serde(default)]
    pub negotiation_round: u8,
    pub stage: PitchStage,
    #[serde(default)]
    pub schedule: ProgramBuildSchedule,
    #[serde(default)]
    pub prototype_contract_id: Option<ContractId>,
    #[serde(default)]
    pub prototype_job_id: Option<String>,
    #[serde(default)]
    pub prototype_ship_id: Option<ShipId>,
    #[serde(default)]
    pub progress_tranche_released: bool,
    /// Populated ONLY when prototype sea trial physically completes (`None` beforehand -> zero leak!).
    #[serde(default)]
    pub sea_trial_report: Option<SeaTrialCalibrationReport>,
    #[serde(default)]
    pub merchant_converted: bool,
    /// True for Medium/Capital/Titan proposals where the 62% stage is a Bare-Hull Core Sea-Trial Shell
    /// ready for seamless in-place final outfitting (+45% remaining armor/weapons/fitouts) into Lead Ship!
    #[serde(default)]
    pub bare_hull_core_stage: bool,
    #[serde(default)]
    pub pending_revision_directive: Option<String>,
    #[serde(default)]
    pub revision_count: u8,
    #[serde(default)]
    pub follow_on_truncated: bool,
    #[serde(default)]
    pub bare_hull_sold_to_buyer: Option<String>,
    #[serde(default)]
    pub admiralty_notes: Vec<String>,
    pub created_day: u64,
    pub updated_day: u64,
}

fn default_overrun_share_bp() -> u16 {
    sc_v2_data::types::CompiledV2Data::official_base_static().u16_at(
        "/shipbuilding/pitch_and_admiralty/admiralty_eval/default_overrun_share_bp",
        5_000,
    )
}

/// Transparent, zero-hardcoding additive quote for upgrading a specific ship (or class baseline)
/// to a modernized variant blueprint:
/// `net_contract_price = new_parts_bom + dock_opex + conversion_overhead + rd_amortization + corp_profit - old_parts_salvage_credit`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct RefitQuoteBreakdown {
    pub changed_parts_count: u32,
    pub retained_parts_count: u32,
    pub changed_subsystem_share_bp: u32,
    pub changed_parts_summary: Vec<String>,
    pub new_parts_bom_cost: Milli,
    pub dock_opex_cost: Milli,
    pub conversion_overhead_cost: Milli,
    pub rd_amortization_cost: Milli,
    pub corp_profit: Milli,
    pub old_parts_salvage_credit: Milli,
    pub net_contract_price: Milli,
    pub direct_cost_after_salvage: Milli,
    pub refit_labor_hours: u32,
    pub refit_drydock_days: u32,
    pub net_profit_per_slipway_day: Milli,
    pub net_refit_bom: BTreeMap<String, Milli>,
}

/// Execution style for a modernization refit (non-keel sectional vs full drydock gutting).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum RefitExecutionStyle {
    /// Non-keel partial / exterior sectional refit (`changed_subsystem_share_bp <= 4_500`):
    /// work isolates to swapped external mounts or individual compartments (+25% sectional staging labor),
    /// so the ship stays LIVE in port — commercial tenants keep operating (85% rent) & adjacent troops keep drilling!
    RollingZoneExterior,
    /// Full drydock structural/core overhaul (`changed_subsystem_share_bp > 4_500` or major reactor/propulsion gutting):
    /// fastest 1.0x labor schedule, full drydock detention (`fleet_id = None`), pauses peacetime commercial leasing.
    #[default]
    FullDrydockOverhaul,
}

impl RefitExecutionStyle {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::RollingZoneExterior => "rolling_zone_exterior",
            Self::FullDrydockOverhaul => "full_drydock_overhaul",
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::RollingZoneExterior => "非龙骨局部/外部轮流改装（不停租·不停训）",
            Self::FullDrydockOverhaul => "全舰干坞扣留大拆改装",
        }
    }
}

/// Active drydock modernization refit upgrading an existing veteran fleet warship
/// to a Certified Block I design (component-diff additive pricing minus automatic old-part salvage,
/// rolling-zone non-keel coexistence OR full drydock detention, and veteran reliability inheritance!).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModernizationRefitJob {
    pub id: String,
    pub pitch_id: String,
    pub contract_id: ContractId,
    pub corp_id: CorpId,
    pub polity_id: PolityId,
    pub ship_id: ShipId,
    pub ship_name: String,
    pub hull_class: HullClass,
    pub yard_scale: YardScale,
    pub target_blueprint_id: BlueprintId,
    pub target_blueprint_name: String,
    pub certified_specs: FrozenShipSpecs,
    pub contract_price: Milli,
    pub direct_cost_paid: Milli,
    pub total_labor: u32,
    pub completed_labor: u32,
    pub started_day: u64,
    pub estimated_days: u32,
    #[serde(default)]
    pub execution_style: RefitExecutionStyle,
    #[serde(default)]
    pub previous_fleet_id: Option<String>,
    #[serde(default)]
    pub original_system_id: String,
    #[serde(default)]
    pub shipyard_system_id: String,
    #[serde(default)]
    pub recall_transit_days_remaining: u32,
    #[serde(default)]
    pub inherited_reliability_bp: u32,
    #[serde(default)]
    pub quote_breakdown: RefitQuoteBreakdown,
}

/// Returns `true` when `ship_id` has ANY active modernization refit job (rolling-zone or full drydock).
pub fn is_ship_in_modernization_refit(world: &WorldV2, ship_id: &str) -> bool {
    world
        .contracts
        .pitch_book
        .refit_jobs
        .values()
        .any(|r| r.ship_id == ship_id)
}

/// Returns `true` when `ship_id` is undergoing a non-keel `RollingZoneExterior` refit
/// (remains in port/fleet while commercial tenants keep operating & adjacent troops keep drilling!).
pub fn is_ship_in_rolling_zone_refit(world: &WorldV2, ship_id: &str) -> bool {
    world.contracts.pitch_book.refit_jobs.values().any(|r| {
        r.ship_id == ship_id && r.execution_style == RefitExecutionStyle::RollingZoneExterior
    })
}

/// Returns `true` when `ship_id` is physically detained in a `FullDrydockOverhaul`
/// (detached from active fleet, commercial tenants paused, remote crew moves blocked until undocking).
pub fn is_ship_in_full_drydock_refit(world: &WorldV2, ship_id: &str) -> bool {
    world.contracts.pitch_book.refit_jobs.values().any(|r| {
        r.ship_id == ship_id && r.execution_style == RefitExecutionStyle::FullDrydockOverhaul
    })
}

/// Standing reusable Corporate Comprehensive Testbed vessel (often converted from an owned or
/// secondhand Medium/Small ship): mounts new subsystems across decades to accelerate Duane
/// reliability maturation and reduce downstream pitch uncertainty before laying any capital keel!
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TestbedShipRecord {
    pub ship_id: ShipId,
    pub corp_id: CorpId,
    #[serde(default)]
    pub mounted_component_id: Option<String>,
    #[serde(default)]
    pub mounted_component_name: Option<String>,
    #[serde(default)]
    pub cumulative_test_months: u32,
    #[serde(default)]
    pub cumulative_reliability_gain_bp: u32,
    #[serde(default)]
    pub converted_day: u64,
    #[serde(default)]
    pub was_secondhand: bool,
}

/// Active in-place final outfitting job turning a tested Bare-Hull Core (`62%`) directly into
/// an official commissioned Lead Warship (`+45%` remaining armor, weapons & fitouts; total `~107%`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BareHullOutfittingJob {
    pub id: String,
    pub pitch_id: String,
    pub contract_id: ContractId,
    pub corp_id: CorpId,
    pub polity_id: PolityId,
    pub ship_id: ShipId,
    pub blueprint_id: BlueprintId,
    pub blueprint_name: String,
    pub hull_class: HullClass,
    pub yard_scale: YardScale,
    pub target_specs: FrozenShipSpecs,
    #[serde(default)]
    pub revision_directive: Option<String>,
    pub settled_total_price: Milli,
    pub total_labor: u32,
    pub completed_labor: u32,
    pub started_day: u64,
    #[serde(default)]
    pub truncate_follow_on: bool,
    pub follow_on_price_scale_bp: i64,
}

/// Root persistent registry for Phase 1 Blueprint Pitches, Credibility, Family Uncertainties,
/// Standing Reusable Testbed Ships, Bare-Hull Lead-Ship Outfitting & Fleet Refits.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PitchBook {
    #[serde(default)]
    pub proposals: BTreeMap<String, BlueprintPitchProposal>,
    #[serde(default)]
    pub corp_credibility_bp: BTreeMap<CorpId, i64>,
    #[serde(default)]
    pub calibrated_family_uncertainties_bp: BTreeMap<String, i64>,
    #[serde(default)]
    pub refit_jobs: BTreeMap<String, ModernizationRefitJob>,
    #[serde(default)]
    pub testbed_ships: BTreeMap<ShipId, TestbedShipRecord>,
    #[serde(default)]
    pub bare_hull_outfitting_jobs: BTreeMap<String, BareHullOutfittingJob>,
    #[serde(default)]
    pub lead_ship_refurbished_ids: BTreeSet<ShipId>,
}

impl PitchBook {
    pub fn credibility_bp_with_policy(
        &self,
        corp_id: &str,
        cfg: &sc_v2_data::types::PitchPolicyData,
    ) -> i64 {
        let lo = cfg.min_corp_credibility_bp.min(cfg.max_corp_credibility_bp);
        let hi = cfg.max_corp_credibility_bp.max(lo);
        self.corp_credibility_bp
            .get(corp_id)
            .copied()
            .unwrap_or(cfg.default_corp_credibility_bp)
            .clamp(lo, hi)
    }

    pub fn set_credibility_bp_with_policy(
        &mut self,
        corp_id: &str,
        next_bp: i64,
        cfg: &sc_v2_data::types::PitchPolicyData,
    ) -> i64 {
        let lo = cfg.min_corp_credibility_bp.min(cfg.max_corp_credibility_bp);
        let hi = cfg.max_corp_credibility_bp.max(lo);
        let clamped = next_bp.clamp(lo, hi);
        self.corp_credibility_bp
            .insert(corp_id.to_string(), clamped);
        clamped
    }

    pub fn credibility_bp_with_data(
        &self,
        data: &sc_v2_data::types::CompiledV2Data,
        corp_id: &str,
    ) -> i64 {
        self.credibility_bp_with_policy(corp_id, &data.peacetime_and_pitch.pitch)
    }

    pub fn set_credibility_bp_with_data(
        &mut self,
        data: &sc_v2_data::types::CompiledV2Data,
        corp_id: &str,
        next_bp: i64,
    ) -> i64 {
        self.set_credibility_bp_with_policy(corp_id, next_bp, &data.peacetime_and_pitch.pitch)
    }

    pub fn credibility_mult_bp_with_data(
        &self,
        data: &sc_v2_data::types::CompiledV2Data,
        corp_id: &str,
    ) -> i64 {
        self.credibility_bp_with_data(data, corp_id)
    }

    pub fn credibility_bp(&self, corp_id: &str) -> i64 {
        self.credibility_bp_with_policy(
            corp_id,
            &sc_v2_data::types::CompiledV2Data::official_base_static()
                .peacetime_and_pitch
                .pitch,
        )
    }

    pub fn set_credibility_bp(&mut self, corp_id: &str, next_bp: i64) -> i64 {
        self.set_credibility_bp_with_policy(
            corp_id,
            next_bp,
            &sc_v2_data::types::CompiledV2Data::official_base_static()
                .peacetime_and_pitch
                .pitch,
        )
    }
}

pub fn credibility_bp_with_data(
    data: &sc_v2_data::types::CompiledV2Data,
    pitch_book: &PitchBook,
    corp_id: &str,
) -> i64 {
    pitch_book.credibility_bp_with_data(data, corp_id)
}

pub fn credibility_mult_bp_with_data(
    data: &sc_v2_data::types::CompiledV2Data,
    pitch_book: &PitchBook,
    corp_id: &str,
) -> i64 {
    pitch_book.credibility_mult_bp_with_data(data, corp_id)
}

// ============================= Anti-Reroll Tech Lineage & Hidden Sea-Trial Bias =============================

/// Canonical physical lineage identity of a blueprint, completely invariant under renaming,
/// cloning (`CloneBlueprintBlock`), or re-saving (`SaveBlueprint`)!
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TechLineageSignature {
    pub tech_lineage: String,
    pub material_family_sig: String,
    pub process_id: String,
    pub hull_class: HullClass,
    pub family_key: String,
}

/// Hidden universe physical coupling bias (`-1400..=+1200 bp`) evaluated strictly at sea trial.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HiddenCouplingBias {
    pub delta_fire_bp: i64,
    pub delta_dv_bp: i64,
    pub delta_armor_bp: i64,
    pub delta_cost_bp: i64,
    pub lineage_hash: u64,
}

/// Extract canonical `(tech_lineage_signature, material_family, process_id, hull_class)` from a blueprint.
/// Strictly ignores `bp.id`, `bp.name`, `bp.parent_blueprint_id`, `bp.block_number`, and `bp.created_day`!
pub fn extract_tech_lineage_signature(
    corp: Option<&CorpState>,
    bp: &BlueprintV2,
) -> TechLineageSignature {
    let mut comp_tokens: Vec<String> = Vec::new();
    let mut family_subtypes: BTreeSet<String> = BTreeSet::new();
    let mut mat_counts: BTreeMap<MaterialFamily, u32> = BTreeMap::new();

    if let Some(c) = corp {
        for sl in &bp.slots {
            if let Some(comp) = c.science.components.get(&sl.component_id) {
                // Bucket intensity/tuning by 250 bp coarse bands for family key, exact physical coordinates for lineage
                comp_tokens.push(format!(
                    "{:?}:{}:{:?}:{}:{}:{}",
                    comp.category,
                    comp.subtype,
                    comp.material_family,
                    comp.process_id,
                    comp.intensity_bp,
                    comp.tuning_bp
                ));
                family_subtypes.insert(format!("{:?}:{}", comp.category, comp.subtype));
                *mat_counts.entry(comp.material_family).or_insert(0) += 1;
            }
        }
    }

    if let Some(ref ml) = bp.block_layout {
        let mut block_tokens: Vec<String> = ml
            .blocks
            .iter()
            .map(|b| {
                format!(
                    "{}:{}x{}:{:?}:{:?}",
                    b.anchor_cell,
                    b.span_rows,
                    b.span_cols,
                    b.shell,
                    b.fitout
                )
            })
            .collect();
        block_tokens.sort();
        comp_tokens.push(format!(
            "macro:{:?}:{:?}:{}:{}",
            ml.chassis,
            ml.keel_material,
            if ml.reinforce_steel_girders { 1 } else { 0 },
            block_tokens.join(",")
        ));
        family_subtypes.insert(format!("macro:{:?}:{:?}", ml.chassis, ml.keel_material));
    }

    comp_tokens.sort();
    let tech_lineage = if comp_tokens.is_empty() {
        format!(
            "tiers:{}:{}:{}:{}",
            bp.thruster_tier, bp.armor_tier, bp.weapon_tier, bp.automation_tier
        )
    } else {
        comp_tokens.join("|")
    };

    let dominant_mat = mat_counts
        .iter()
        .max_by_key(|(fam, cnt)| (**cnt, 10usize.saturating_sub(fam.index())))
        .map(|(fam, _)| *fam)
        .unwrap_or(MaterialFamily::Superalloy);

    let material_family_sig = if let Some(ref ml) = bp.block_layout {
        format!("keel:{:?}", ml.keel_material)
    } else if mat_counts.is_empty() {
        format!("{:?}", dominant_mat)
    } else {
        mat_counts
            .keys()
            .map(|m| format!("{:?}", m))
            .collect::<Vec<_>>()
            .join("+")
    };

    let arch_tag = if family_subtypes.is_empty() {
        format!("tier_{}_{}_{}", bp.thruster_tier, bp.armor_tier, bp.weapon_tier)
    } else {
        family_subtypes.into_iter().collect::<Vec<_>>().join(",")
    };
    let family_key = format!(
        "{:?}|{}|{}|{}",
        bp.hull_class, material_family_sig, bp.process_id, arch_tag
    );

    TechLineageSignature {
        tech_lineage,
        material_family_sig,
        process_id: bp.process_id.clone(),
        hull_class: bp.hull_class,
        family_key,
    }
}

/// Deterministically derive hidden multi-subsystem coupling bias from
/// `hash(rng_secret, tech_lineage_signature, material_family, process_id, hull_class)`
/// parameterized by Layer-1 `data/v2/shipbuilding/pitch_and_admiralty.json`.
pub fn derive_hidden_coupling_bias_with_data(
    data: &sc_v2_data::types::CompiledV2Data,
    rng_secret: &str,
    corp: Option<&CorpState>,
    bp: &BlueprintV2,
) -> HiddenCouplingBias {
    let sig = extract_tech_lineage_signature(corp, bp);
    let canonical = format!(
        "v2_pitch_coupling|{:?}|{}|{}|{}",
        sig.hull_class, sig.process_id, sig.material_family_sig, sig.tech_lineage
    );
    let lineage_hash = fnv1a64(canonical.as_bytes());
    let mut rng = DetRng::from_parts(rng_secret, "v2_ship_pitch_sea_trial_bias", lineage_hash);

    let default_shift = data.i64_at(
        "/shipbuilding/pitch_and_admiralty/coupling_and_uncertainty/process_coupling_shifts_bp/default",
        0,
    );
    let proc_ptr = format!(
        "/shipbuilding/pitch_and_admiralty/coupling_and_uncertainty/process_coupling_shifts_bp/{}",
        bp.process_id
    );
    let proc_shift_bp = data.i64_at(&proc_ptr, default_shift);

    let perf_rng_min = data.i64_at(
        "/shipbuilding/pitch_and_admiralty/coupling_and_uncertainty/perf_rng_min_bp",
        -1_280,
    );
    let perf_rng_max = data.i64_at(
        "/shipbuilding/pitch_and_admiralty/coupling_and_uncertainty/perf_rng_max_bp",
        1_120,
    );
    let perf_clamp_min = data.i64_at(
        "/shipbuilding/pitch_and_admiralty/coupling_and_uncertainty/perf_clamp_min_bp",
        -1_400,
    );
    let perf_clamp_max = data.i64_at(
        "/shipbuilding/pitch_and_admiralty/coupling_and_uncertainty/perf_clamp_max_bp",
        1_200,
    );
    let cost_rng_min = data.i64_at(
        "/shipbuilding/pitch_and_admiralty/coupling_and_uncertainty/cost_rng_min_bp",
        -550,
    );
    let cost_rng_max = data.i64_at(
        "/shipbuilding/pitch_and_admiralty/coupling_and_uncertainty/cost_rng_max_bp",
        1_250,
    );
    let cost_shift_div = data
        .i64_at(
            "/shipbuilding/pitch_and_admiralty/coupling_and_uncertainty/cost_proc_shift_div",
            2,
        )
        .max(1);
    let cost_clamp_min = data.i64_at(
        "/shipbuilding/pitch_and_admiralty/coupling_and_uncertainty/cost_clamp_min_bp",
        -800,
    );
    let cost_clamp_max = data.i64_at(
        "/shipbuilding/pitch_and_admiralty/coupling_and_uncertainty/cost_clamp_max_bp",
        1_400,
    );

    let delta_fire_bp = (rng.range_i64(perf_rng_min, perf_rng_max) + proc_shift_bp)
        .clamp(perf_clamp_min, perf_clamp_max);
    let delta_dv_bp = (rng.range_i64(perf_rng_min, perf_rng_max) + proc_shift_bp)
        .clamp(perf_clamp_min, perf_clamp_max);
    let delta_armor_bp = (rng.range_i64(perf_rng_min, perf_rng_max) + proc_shift_bp)
        .clamp(perf_clamp_min, perf_clamp_max);
    let delta_cost_bp = (rng.range_i64(cost_rng_min, cost_rng_max)
        - proc_shift_bp / cost_shift_div)
        .clamp(cost_clamp_min, cost_clamp_max);

    HiddenCouplingBias {
        delta_fire_bp,
        delta_dv_bp,
        delta_armor_bp,
        delta_cost_bp,
        lineage_hash,
    }
}

/// Deterministically derive hidden multi-subsystem coupling bias from
/// `hash(rng_secret, tech_lineage_signature, material_family, process_id, hull_class)`.
/// Renaming or cloning a `BlueprintV2` with identical tech/material/process/hull yields
/// the EXACT same `HiddenCouplingBias` (zero reroll exploit!).
pub fn derive_hidden_coupling_bias(
    rng_secret: &str,
    corp: Option<&CorpState>,
    bp: &BlueprintV2,
) -> HiddenCouplingBias {
    derive_hidden_coupling_bias_with_data(
        sc_v2_data::types::CompiledV2Data::official_base_static(),
        rng_secret,
        corp,
        bp,
    )
}

/// Hull-serial manufacturing tolerance parameterized by `pitch_and_admiralty.json`.
pub fn derive_hull_serial_tolerance_bp_with_data(
    data: &sc_v2_data::types::CompiledV2Data,
    rng_secret: &str,
    lineage_hash: u64,
    hull_serial_index: u32,
) -> i64 {
    let abs_bp = data
        .i64_at(
            "/shipbuilding/pitch_and_admiralty/coupling_and_uncertainty/serial_tolerance_abs_bp",
            150,
        )
        .max(0);
    let salt = lineage_hash
        .wrapping_add((hull_serial_index as u64).wrapping_mul(0x9e3779b97f4a7c15));
    let mut rng = DetRng::from_parts(rng_secret, "v2_ship_pitch_serial_tol", salt);
    rng.range_i64(-abs_bp, abs_bp)
}

/// Bounded hull-serial manufacturing tolerance.
pub fn derive_hull_serial_tolerance_bp(
    rng_secret: &str,
    lineage_hash: u64,
    hull_serial_index: u32,
) -> i64 {
    derive_hull_serial_tolerance_bp_with_data(
        sc_v2_data::types::CompiledV2Data::official_base_static(),
        rng_secret,
        lineage_hash,
        hull_serial_index,
    )
}

/// Compute initial public uncertainty band (`uncertainty_bp`) for a blueprint's tech family
/// through active Layer-2 `scripts/v2/shipbuilding/admiralty_pitch.lua::compute_public_pitch_uncertainty`.
/// Never reads `rng_secret` or hidden `true_*` constants!
pub fn compute_public_pitch_uncertainty_bp_with_data(
    data: &std::sync::Arc<sc_v2_data::types::CompiledV2Data>,
    pitch_book: &PitchBook,
    corp: Option<&CorpState>,
    bp: &BlueprintV2,
    cfg: &sc_v2_data::types::PitchPolicyData,
    tb_cfg: &sc_v2_data::types::TestbedData,
) -> (String, i64) {
    let sig = extract_tech_lineage_signature(corp, bp);
    let calibrated_opt = pitch_book
        .calibrated_family_uncertainties_bp
        .get(&sig.family_key)
        .copied();
    let (law_count, sum_law_band_bp) = corp
        .map(|c| {
            let cnt = c.science.physics_laws.len() as i64;
            let sum: i64 = c
                .science
                .physics_laws
                .values()
                .map(|l| crate::v2::corp_science::law_uncertainty_band_bp_with_data(data, l) as i64)
                .sum();
            (cnt, sum)
        })
        .unwrap_or((0, 0));
    let mut testbeds: Vec<serde_json::Value> = Vec::new();
    if let Some(c) = corp {
        for tb in pitch_book.testbed_ships.values() {
            if tb.corp_id != c.id {
                continue;
            }
            let comp_matches = tb
                .mounted_component_id
                .as_ref()
                .is_some_and(|cid| bp.specs.part_bom.contains_key(cid));
            testbeds.push(serde_json::json!({
                "cumulative_test_months": i64::from(tb.cumulative_test_months),
                "comp_matches": comp_matches,
            }));
        }
    }

    let lua_ctx = serde_json::json!({
        "has_calibrated": calibrated_opt.is_some(),
        "calibrated_bp": calibrated_opt.unwrap_or(0),
        "min_family_uncertainty_bp": cfg.min_family_uncertainty_bp,
        "default_family_uncertainty_bp": cfg.default_family_uncertainty_bp,
        "law_count": law_count,
        "sum_law_band_bp": sum_law_band_bp,
        "process_id": bp.process_id,
        "per_testbed_reduction_bp": tb_cfg.pitch_uncertainty_reduction_per_testbed_bp,
        "testbed_reduction_cap_bp": tb_cfg.pitch_uncertainty_reduction_cap_bp,
        "testbeds": testbeds,
    });
    let unc_bp = if crate::v2::policy_host::is_in_daily_sim_phase() {
        compute_public_pitch_uncertainty_baked(data, None, &lua_ctx)
    } else {
        crate::v2::policy_host::eval_data_lua_policy(
            data,
            "shipbuilding/admiralty_pitch.lua",
            "compute_public_pitch_uncertainty",
            &lua_ctx,
        )
        .ok()
        .and_then(|v| v.get("uncertainty_bp").and_then(|x| x.as_i64()))
        .unwrap_or_else(|| cfg.default_family_uncertainty_bp.max(cfg.min_family_uncertainty_bp))
    };
    (sig.family_key, unc_bp)
}

fn compute_public_pitch_uncertainty_baked(
    data: &sc_v2_data::types::CompiledV2Data,
    luts: Option<&sc_v2_data::ops::lut::BakedLutBank>,
    ctx: &serde_json::Value,
) -> i64 {
    use sc_v2_data::ops::math::clamp_i64;
    let cu = pitch_section(
        data,
        luts,
        "/pitch_daily/coupling_and_uncertainty",
        "/shipbuilding/pitch_and_admiralty/coupling_and_uncertainty",
    );
    let cal_max = json_i64(cu, "calibrated_uncertainty_max_bp", 3_000);
    let min_unc = clamp_i64(json_i64(Some(ctx), "min_family_uncertainty_bp", 150), 50, cal_max);
    if ctx
        .get("has_calibrated")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false)
    {
        return clamp_i64(json_i64(Some(ctx), "calibrated_bp", min_unc), min_unc, cal_max);
    }
    let mut base_unc = min_unc.max(json_i64(Some(ctx), "default_family_uncertainty_bp", 1_400));
    let law_count = json_i64(Some(ctx), "law_count", 0);
    if law_count > 0 {
        let avg_band = json_i64(Some(ctx), "sum_law_band_bp", 0) / law_count;
        let div_l = json_i64(cu, "law_band_div", 2).max(1);
        base_unc = clamp_i64(
            avg_band / div_l + json_i64(cu, "law_band_offset_bp", 650),
            json_i64(cu, "law_band_min_bp", 600),
            json_i64(cu, "law_band_max_bp", 2_200),
        );
    }
    let proc_id = ctx
        .get("process_id")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("proc_standard");
    if proc_id == "proc_budget_cast" {
        base_unc = json_i64(cu, "budget_cast_unc_cap_bp", 2_400)
            .min(base_unc + json_i64(cu, "budget_cast_unc_add_bp", 250));
    } else if proc_id == "proc_mil_spec" {
        base_unc = json_i64(cu, "mil_spec_unc_floor_bp", 450)
            .max(base_unc - json_i64(cu, "mil_spec_unc_sub_bp", 150));
    }
    let per_tb = json_i64(Some(ctx), "per_testbed_reduction_bp", 0).max(0);
    let cap_bp = json_i64(Some(ctx), "testbed_reduction_cap_bp", 0).max(0);
    let full_m = json_i64(cu, "testbed_full_tenure_months", 6).max(1);
    let match_div = json_i64(cu, "testbed_comp_match_div", 2).max(1);
    let mut tb_disc = 0i64;
    if let Some(testbeds) = ctx.get("testbeds").and_then(serde_json::Value::as_array) {
        for tb in testbeds {
            let tenure_m = json_i64(Some(tb), "cumulative_test_months", 0).min(full_m);
            let tenure_d = (per_tb * tenure_m).div_euclid(full_m);
            let match_d = if tb
                .get("comp_matches")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false)
            {
                per_tb.div_euclid(match_div)
            } else {
                0
            };
            let single_d = per_tb.min(tenure_d + match_d);
            tb_disc = cap_bp.min(tb_disc + single_d);
        }
    }
    if tb_disc > 0 {
        base_unc = min_unc.max(base_unc - tb_disc);
    }
    base_unc
}

/// Compute initial public uncertainty band (`uncertainty_bp`) for a blueprint's tech family
/// parameterized directly by `PitchPolicyData` and `TestbedData`. Never reads `rng_secret` or hidden `true_*` constants!
pub fn compute_public_pitch_uncertainty_bp_with_policies(
    pitch_book: &PitchBook,
    corp: Option<&CorpState>,
    bp: &BlueprintV2,
    cfg: &sc_v2_data::types::PitchPolicyData,
    tb_cfg: &sc_v2_data::types::TestbedData,
) -> (String, i64) {
    compute_public_pitch_uncertainty_bp_with_data(
        &sc_v2_data::types::CompiledV2Data::official_base(),
        pitch_book,
        corp,
        bp,
        cfg,
        tb_cfg,
    )
}

/// Compute initial public uncertainty band (`uncertainty_bp`) for a blueprint's tech family
/// parameterized directly by `PitchPolicyData`. Never reads `rng_secret` or hidden `true_*` constants!
pub fn compute_public_pitch_uncertainty_bp_with_policy(
    pitch_book: &PitchBook,
    corp: Option<&CorpState>,
    bp: &BlueprintV2,
    cfg: &sc_v2_data::types::PitchPolicyData,
) -> (String, i64) {
    compute_public_pitch_uncertainty_bp_with_policies(
        pitch_book,
        corp,
        bp,
        cfg,
        &sc_v2_data::types::CompiledV2Data::official_base_static()
            .shipbuilding_formulas
            .testbed,
    )
}

/// Compute initial public uncertainty band (`uncertainty_bp`) for a blueprint's tech family.
/// Never reads `rng_secret` or hidden `true_*` constants!
pub fn compute_public_pitch_uncertainty_bp(
    pitch_book: &PitchBook,
    corp: Option<&CorpState>,
    bp: &BlueprintV2,
) -> (String, i64) {
    compute_public_pitch_uncertainty_bp_with_policy(
        pitch_book,
        corp,
        bp,
        &sc_v2_data::types::CompiledV2Data::official_base_static()
            .peacetime_and_pitch
            .pitch,
    )
}

// ============================= Slow-Tempo Schedule & Monopoly Slipway Margin Economics =============================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlipwayClassEconomics {
    pub yard_scale: YardScale,
    pub sample_hull: HullClass,
    pub label_zh: String,
    pub active_slipway_days: u32,
    pub slow_tempo_program_days: u32,
    pub modernization_refit_days: u32,
    pub unit_contract_price: Milli,
    pub direct_build_cost: Milli,
    pub net_profit: Milli,
    pub net_profit_per_slipway_day: Milli,
    pub refit_unit_price: Milli,
    pub refit_direct_cost: Milli,
    pub refit_net_profit_per_slipway_day: Milli,
    pub margin_ratio_vs_small_bp: i64,
}

/// Compute slow-tempo `ProgramBuildSchedule` and realized slipway-day margin economics
/// for a pitched blueprint via `scripts/v2/shipbuilding/admiralty_pitch.lua::compute_program_build_schedule_core`.
pub fn compute_program_build_schedule(
    world: &WorldV2,
    corp_id: &str,
    polity_id: &str,
    bp: &BlueprintV2,
    pitch_kind: PitchKind,
) -> ProgramBuildSchedule {
    let scale = bp.hull_class.yard_scale();
    let (_, base_berth_labor, _, monthly_opex_per_berth_cr, _) =
        corp_industry::yard_scale_spec_with_data(world.data(), scale);
    let corp_opt = world.corps.get(corp_id);
    let wf_eff_bp = corp_opt
        .map(|c| corp_industry::compute_corp_workforce_efficiency_bp(world, c))
        .unwrap_or(10_000);
    let daily_labor = corp_opt
        .map(|c| {
            let rate = crate::v2::corp_industry::yard_effective_daily_labor_with_bundle(world.data(), world.try_luts(), c, scale, wf_eff_bp);
            if rate > 0 {
                rate
            } else {
                base_berth_labor
            }
        })
        .unwrap_or(base_berth_labor)
        .max(1);

    let mut bom_cost = Milli::ZERO;
    for (res, &qty) in &bp.specs.material_bom {
        let p = vic3_economy::domestic_price(world, polity_id, res);
        bom_cost += vic3_economy::mul_milli(qty, p);
    }

    let is_titan = bp
        .block_layout
        .as_ref()
        .is_some_and(|l| l.chassis == crate::v2::ship_blocks::BlockChassisTier::Titan);
    let daily_berth_opex =
        Milli((monthly_opex_per_berth_cr * 1_000) / (DAYS_PER_MONTH_V2 as i64));

    let data_arc = world.data_arc();
    let in_daily = crate::v2::policy_host::is_in_daily_sim_phase();
    let cap_score = if in_daily {
        active_pitch_luts(world)
            .map(|l| ship_capability_score_baked(l, &bp.specs))
            .unwrap_or_else(|| ship_capability_score_with_data(&data_arc, &bp.specs)) as i64
    } else {
        ship_capability_score_with_data(&data_arc, &bp.specs) as i64
    };
    let baseline_specs =
        crate::v2::military::compute_frozen_blueprint_specs_for_data(world.data(), bp.hull_class, 1, 1, 1, 0, "proc_standard");
    let base_score = if in_daily {
        active_pitch_luts(world)
            .map(|l| ship_capability_score_baked(l, &baseline_specs))
            .unwrap_or_else(|| ship_capability_score_with_data(&data_arc, &baseline_specs))
            .max(1) as i64
    } else {
        ship_capability_score_with_data(&data_arc, &baseline_specs).max(1) as i64
    };

    let lua_ctx = serde_json::json!({
        "ship_build_time_scale_bp": i64::from(world.rules_cfg.ship_build_time_scale_bp),
        "daily_labor": i64::from(daily_labor),
        "bp_labor_hours": i64::from(bp.specs.labor_hours),
        "scale_key": pitch_scale_profile_key(scale, is_titan),
        "bom_cost_milli": bom_cost.raw(),
        "estimated_cost_milli": bp.specs.estimated_cost.raw(),
        "daily_berth_opex_milli": daily_berth_opex.raw(),
        "cap_score": cap_score,
        "base_score": base_score,
    });
    let core_res = if in_daily {
        compute_program_build_schedule_core_baked(
            world.data(),
            active_pitch_luts(world),
            &lua_ctx,
        )
    } else {
        crate::v2::policy_host::eval_world_lua_policy(
            world,
            "shipbuilding/admiralty_pitch.lua",
            "compute_program_build_schedule_core",
            &lua_ctx,
        )
        .expect("shipbuilding/admiralty_pitch.lua:compute_program_build_schedule_core must evaluate")
    };

    let structural_sections = core_res
        .get("structural_sections")
        .and_then(|v| v.as_i64())
        .unwrap_or(1)
        .clamp(1, 255) as u8;
    let series_slipway_days = core_res
        .get("series_slipway_days")
        .and_then(|v| v.as_i64())
        .unwrap_or(90)
        .max(1) as u32;
    let prototype_drydock_days = core_res
        .get("prototype_drydock_days")
        .and_then(|v| v.as_i64())
        .unwrap_or(18)
        .max(1) as u32;
    let slow_tempo_new_build_days = series_slipway_days;
    let estimated_direct_cost = Milli(
        core_res
            .get("estimated_direct_cost_milli")
            .and_then(|v| v.as_i64())
            .unwrap_or(0),
    );
    let tech_premium_bp = core_res
        .get("tech_premium_bp")
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    let monopoly_markup_bp = core_res
        .get("monopoly_markup_bp")
        .and_then(|v| v.as_i64())
        .unwrap_or(11_600);
    let monopoly_series_unit_price = Milli(
        core_res
            .get("monopoly_series_unit_price_milli")
            .and_then(|v| v.as_i64())
            .unwrap_or(0),
    );
    let net_profit_per_slipway_day = Milli(
        core_res
            .get("net_profit_per_slipway_day_milli")
            .and_then(|v| v.as_i64())
            .unwrap_or(0),
    );

    let sample_veteran = world
        .assets
        .ships
        .values()
        .filter(|s| {
            s.owner == OwnerId::Polity(polity_id.to_string())
                && s.hp_milli > 0
                && s.specs.hull_class == bp.hull_class
                && s.blueprint_id != bp.id
        })
        .max_by_key(|s| (s.age_months, s.id.clone()));
    let refit_quote = compute_component_diff_refit_quote(
        world,
        corp_id,
        polity_id,
        sample_veteran,
        bp,
        monopoly_markup_bp,
        tech_premium_bp,
        daily_labor,
    );
    let modernization_refit_days = refit_quote.refit_drydock_days;
    let modernization_refit_unit_price = refit_quote.net_contract_price;
    let ratio_min = world.data().i64_at(
        "/shipbuilding/pitch_and_admiralty/schedule_and_pricing/refit_cost_ratio_min_bp",
        500,
    ) as i128;
    let ratio_max = world.data().i64_at(
        "/shipbuilding/pitch_and_admiralty/schedule_and_pricing/refit_cost_ratio_max_bp",
        9_500,
    ) as i128;
    let modernization_refit_cost_bp = (((modernization_refit_unit_price.raw() as i128 * 10_000)
        / monopoly_series_unit_price.raw().max(1) as i128)
        .clamp(ratio_min, ratio_max.max(ratio_min))) as u16;
    let refit_net_profit_per_slipway_day = refit_quote.net_profit_per_slipway_day;

    ProgramBuildSchedule {
        hull_class: Some(bp.hull_class),
        yard_scale: Some(scale),
        pitch_kind,
        structural_sections,
        prototype_drydock_days,
        slow_tempo_new_build_days,
        modernization_refit_days,
        modernization_refit_cost_bp,
        monopoly_series_unit_price,
        modernization_refit_unit_price,
        estimated_direct_cost,
        net_profit_per_slipway_day,
        refit_net_profit_per_slipway_day,
    }
}

/// Pure-integer first-principles component-diff modernization refit calculator.
/// Diffs `ship_opt`'s currently installed parts/subsystems against `target_bp`, prices ONLY the swapped parts
/// using live domestic JIT prices, adds drydock berth opex + conversion tooling + R&D amortization + monopoly margin,
/// and automatically deducts depreciated salvage value for stripped old parts!
#[allow(clippy::too_many_arguments)]
pub fn compute_component_diff_refit_quote(
    world: &WorldV2,
    corp_id: &str,
    polity_id: &str,
    ship_opt: Option<&ShipInstance>,
    target_bp: &BlueprintV2,
    monopoly_markup_bp: i64,
    tech_premium_bp: i64,
    daily_labor: u32,
) -> RefitQuoteBreakdown {
    let refit_cfg = &world.data().shipbuilding_formulas.component_diff_refit;
    let scale = target_bp.hull_class.yard_scale();
    let min_scaled_labor = world
        .data()
        .i64_at(
            "/shipbuilding/pitch_and_admiralty/schedule_and_pricing/min_scaled_labor_hours",
            240,
        )
        .max(1) as u64;
    let empty_part_default_share_bp = world
        .data()
        .u32_at(
            "/shipbuilding/pitch_and_admiralty/schedule_and_pricing/refit_diff_prep/empty_part_default_share_bp",
            1_500,
        );
    let axis_trigger_pct = world
        .data()
        .i64_at(
            "/shipbuilding/pitch_and_admiralty/schedule_and_pricing/refit_diff_prep/axis_perf_gain_trigger_pct",
            105,
        )
        .max(100);
    let fallback_min_axis_share_bp = world
        .data()
        .u32_at(
            "/shipbuilding/pitch_and_admiralty/schedule_and_pricing/refit_diff_prep/fallback_min_axis_share_bp",
            1_800,
        );
    let fallback_min_new_bom_cr = world
        .data()
        .i64_at(
            "/shipbuilding/pitch_and_admiralty/schedule_and_pricing/refit_diff_prep/fallback_min_new_bom_cr",
            80,
        );

    let time_scale_bp = world.rules_cfg.ship_build_time_scale_bp.clamp(500, 30_000) as u64;
    let scaled_hull_labor = ((target_bp.specs.labor_hours as u64) * time_scale_bp / 10_000)
        .max(min_scaled_labor) as i128;

    let mut changed_parts_count: u32 = 0;
    let mut retained_parts_count: u32 = 0;
    let mut changed_parts_summary: Vec<String> = Vec::new();
    let old_bom_ref: BTreeMap<String, Milli>;
    let mut avg_old_wear_bp: i128 = 0;

    let changed_subsystem_share_bp: u32 = if let Some(sh) = ship_opt {
        old_bom_ref = sh.specs.material_bom.clone();
        if let Some(maint) = world.assets.ship_maintenance.get(&sh.id) {
            let mut wear_sum = 0i128;
            let mut qty_sum = 0i128;
            for p in &maint.active_parts {
                if p.condition.bills_monthly_upkeep() {
                    let q = p.quantity.max(1) as i128;
                    wear_sum += (p.wear_bp as i128) * q;
                    qty_sum += q;
                }
            }
            if qty_sum > 0 {
                avg_old_wear_bp = wear_sum / qty_sum;
            }
        }

        if !target_bp.specs.part_bom.is_empty() && !sh.specs.part_bom.is_empty() {
            let mut total_target_parts: u32 = 0;
            for (cid, &new_qty) in &target_bp.specs.part_bom {
                let nq = new_qty.max(1);
                total_target_parts = total_target_parts.saturating_add(nq);
                let old_qty = sh.specs.part_bom.get(cid).copied().unwrap_or(0);
                let kept = old_qty.min(nq);
                let added = nq.saturating_sub(kept);
                retained_parts_count = retained_parts_count.saturating_add(kept);
                if added > 0 {
                    changed_parts_count = changed_parts_count.saturating_add(added);
                    changed_parts_summary.push(format!("+{added}×{cid}"));
                }
            }
            for (old_cid, &old_qty) in &sh.specs.part_bom {
                let new_qty = target_bp.specs.part_bom.get(old_cid).copied().unwrap_or(0);
                if old_qty > new_qty {
                    changed_parts_summary
                        .push(format!("回收{}×{old_cid}", old_qty - new_qty));
                }
            }
            if total_target_parts == 0 {
                empty_part_default_share_bp
            } else {
                let ratio = ((changed_parts_count as i128
                    * refit_cfg.non_keel_material_share_bp as i128)
                    / total_target_parts as i128)
                    .clamp(
                        refit_cfg.part_diff_min_share_bp as i128,
                        refit_cfg.part_diff_max_share_bp as i128,
                    );
                ratio as u32
            }
        } else {
            let old_bp_opt = world
                .corps
                .values()
                .find_map(|c| c.blueprints.get(&sh.blueprint_id));
            let (ot, oa, ow, oau, oproc) = old_bp_opt
                .map(|b| {
                    (
                        b.thruster_tier,
                        b.armor_tier,
                        b.weapon_tier,
                        b.automation_tier,
                        b.process_id.as_str(),
                    )
                })
                .unwrap_or((1, 1, 1, 0, "proc_standard"));
            let mut share_bp: u32 = 0;
            if target_bp.thruster_tier != ot
                || (sh.specs.delta_v_milli * axis_trigger_pct < target_bp.specs.delta_v_milli * 100)
            {
                share_bp += refit_cfg.axis_thruster_share_bp;
                changed_parts_count += 1;
                changed_parts_summary
                    .push(format!("推进 T{ot}→T{}", target_bp.thruster_tier));
            } else {
                retained_parts_count += 1;
            }
            if target_bp.weapon_tier != ow
                || (sh.specs.firepower_milli * axis_trigger_pct
                    < target_bp.specs.firepower_milli * 100)
            {
                share_bp += refit_cfg.axis_weapon_share_bp;
                changed_parts_count += 1;
                changed_parts_summary
                    .push(format!("武备 T{ow}→T{}", target_bp.weapon_tier));
            } else {
                retained_parts_count += 1;
            }
            if target_bp.armor_tier != oa
                || (sh.specs.armor_milli * axis_trigger_pct < target_bp.specs.armor_milli * 100)
            {
                share_bp += refit_cfg.axis_armor_share_bp;
                changed_parts_count += 1;
                changed_parts_summary
                    .push(format!("复合装甲 T{oa}→T{}", target_bp.armor_tier));
            } else {
                retained_parts_count += 1;
            }
            if target_bp.automation_tier != oau {
                share_bp += refit_cfg.axis_automation_share_bp;
                changed_parts_count += 1;
                changed_parts_summary
                    .push(format!("火控/自动化 T{oau}→T{}", target_bp.automation_tier));
            } else {
                retained_parts_count += 1;
            }
            if target_bp.process_id != oproc {
                share_bp += refit_cfg.axis_process_share_bp;
                changed_parts_summary.push(format!("精工工艺→{}", target_bp.process_id));
            }
            share_bp.clamp(refit_cfg.axis_min_share_bp, refit_cfg.axis_max_share_bp)
        }
    } else {
        let base_specs =
            crate::v2::military::compute_frozen_blueprint_specs_for_data(world.data(), target_bp.hull_class, 1, 1, 1, 0, "proc_standard");
        old_bom_ref = base_specs.material_bom;
        let mut share_bp: u32 = 0;
        if target_bp.thruster_tier > 1
            || target_bp.specs.delta_v_milli > base_specs.delta_v_milli * axis_trigger_pct / 100
        {
            share_bp += refit_cfg.axis_thruster_share_bp;
            changed_parts_count += 1;
            changed_parts_summary.push("推进换代".into());
        } else {
            retained_parts_count += 1;
        }
        if target_bp.weapon_tier > 1
            || target_bp.specs.firepower_milli
                > base_specs.firepower_milli * axis_trigger_pct / 100
        {
            share_bp += refit_cfg.axis_weapon_share_bp;
            changed_parts_count += 1;
            changed_parts_summary.push("武备换代".into());
        } else {
            retained_parts_count += 1;
        }
        if target_bp.armor_tier > 1
            || target_bp.specs.armor_milli > base_specs.armor_milli * axis_trigger_pct / 100
        {
            share_bp += refit_cfg.axis_armor_share_bp;
            changed_parts_count += 1;
            changed_parts_summary.push("装甲换代".into());
        } else {
            retained_parts_count += 1;
        }
        if target_bp.automation_tier > 0 {
            share_bp += refit_cfg.axis_automation_share_bp;
            changed_parts_count += 1;
            changed_parts_summary.push("自动化火控升级".into());
        } else {
            retained_parts_count += 1;
        }
        if share_bp == 0 {
            share_bp = fallback_min_axis_share_bp.max(refit_cfg.axis_min_share_bp);
            changed_parts_count = 1;
            changed_parts_summary.push("核心子系统模块化延寿换代".into());
        }
        share_bp.clamp(refit_cfg.axis_min_share_bp, refit_cfg.axis_max_share_bp)
    };

    let salvage_rate_bp: i128 = (((refit_cfg.salvage_base_rate_bp as i128)
        * (10_000 - (avg_old_wear_bp / 2).clamp(0, 5_000)))
        / 10_000)
        .clamp(
            refit_cfg.salvage_min_rate_bp as i128,
            refit_cfg.salvage_max_rate_bp as i128,
        );
    let mut new_parts_bom_cost = Milli::ZERO;
    let mut old_parts_salvage_credit = Milli::ZERO;
    let mut net_refit_bom = BTreeMap::new();
    for (res, &full_new_qty) in &target_bp.specs.material_bom {
        let p = vic3_economy::domestic_price(world, polity_id, res);
        let raw_new_q = full_new_qty.mul_bp_floor(changed_subsystem_share_bp as i64);
        new_parts_bom_cost += vic3_economy::mul_milli(raw_new_q, p);

        let old_full_q = old_bom_ref.get(res).copied().unwrap_or(full_new_qty);
        let stripped_old_q = old_full_q.mul_bp_floor(changed_subsystem_share_bp as i64);
        let salvaged_q = stripped_old_q.mul_bp_floor(salvage_rate_bp as i64).min(raw_new_q);
        old_parts_salvage_credit += vic3_economy::mul_milli(salvaged_q, p);

        let net_q = (raw_new_q - salvaged_q).max(Milli::ZERO);
        if net_q > Milli::ZERO {
            net_refit_bom.insert(res.clone(), net_q);
        }
    }
    if new_parts_bom_cost <= Milli::ZERO {
        new_parts_bom_cost = target_bp
            .specs
            .estimated_cost
            .mul_bp(changed_subsystem_share_bp as i64)
            .max(Milli::from_int(fallback_min_new_bom_cr));
        old_parts_salvage_credit = new_parts_bom_cost.mul_bp_floor(salvage_rate_bp as i64);
    }

    let (_, _, _, monthly_opex_per_berth_cr, _) =
        corp_industry::yard_scale_spec_with_data(world.data(), scale);
    let daily_berth_opex =
        Milli((monthly_opex_per_berth_cr * 1_000) / (DAYS_PER_MONTH_V2 as i64));
    let active_frontiers = world
        .contracts
        .patent_ecosystem
        .corp_rd_plans
        .get(corp_id)
        .map(|p| p.active_frontiers.len() as i64)
        .unwrap_or(0);
    let lua_ctx = serde_json::json!({
        "scaled_hull_labor": scaled_hull_labor as i64,
        "changed_subsystem_share_bp": i64::from(changed_subsystem_share_bp),
        "changed_parts_count": i64::from(changed_parts_count.max(1)),
        "daily_labor": i64::from(daily_labor.max(1)),
        "new_parts_bom_cost_milli": new_parts_bom_cost.raw(),
        "old_parts_salvage_credit_milli": old_parts_salvage_credit.raw(),
        "daily_berth_opex_milli": daily_berth_opex.raw(),
        "monopoly_markup_bp": monopoly_markup_bp,
        "tech_premium_bp": tech_premium_bp,
        "active_frontiers": active_frontiers,
        "keel_changed": false,
    });
    let lua_res = if crate::v2::policy_host::is_in_daily_sim_phase() {
        compute_component_diff_refit_quote_baked(
            world.data(),
            active_pitch_luts(world),
            &lua_ctx,
        )
    } else {
        crate::v2::policy_host::eval_world_lua_policy(
            world,
            "shipbuilding/ship_pricing_and_revision.lua",
            "compute_component_diff_refit_quote",
            &lua_ctx,
        )
        .expect("shipbuilding/ship_pricing_and_revision.lua:compute_component_diff_refit_quote must evaluate")
    };

    let refit_labor_hours = lua_res
        .get("refit_labor_hours")
        .and_then(|v| v.as_i64())
        .expect("Lua compute_component_diff_refit_quote missing refit_labor_hours")
        .clamp(1, i64::from(u32::MAX)) as u32;
    let refit_drydock_days = lua_res
        .get("refit_drydock_days")
        .and_then(|v| v.as_i64())
        .expect("Lua compute_component_diff_refit_quote missing refit_drydock_days")
        .clamp(1, i64::from(u32::MAX)) as u32;
    let dock_opex_cost = Milli(
        lua_res
            .get("dock_opex_cost_milli")
            .and_then(|v| v.as_i64())
            .expect("Lua compute_component_diff_refit_quote missing dock_opex_cost_milli"),
    );
    let conversion_overhead_cost = Milli(
        lua_res
            .get("conversion_overhead_cost_milli")
            .and_then(|v| v.as_i64())
            .expect("Lua compute_component_diff_refit_quote missing conversion_overhead_cost_milli"),
    );
    let rd_amortization_cost = Milli(
        lua_res
            .get("rd_amortization_cost_milli")
            .and_then(|v| v.as_i64())
            .expect("Lua compute_component_diff_refit_quote missing rd_amortization_cost_milli"),
    );
    let direct_cost_after_salvage = Milli(
        lua_res
            .get("direct_cost_after_salvage_milli")
            .and_then(|v| v.as_i64())
            .expect("Lua compute_component_diff_refit_quote missing direct_cost_after_salvage_milli"),
    );
    let corp_profit = Milli(
        lua_res
            .get("corp_profit_milli")
            .and_then(|v| v.as_i64())
            .expect("Lua compute_component_diff_refit_quote missing corp_profit_milli"),
    );
    let net_contract_price = Milli(
        lua_res
            .get("net_contract_price_milli")
            .and_then(|v| v.as_i64())
            .expect("Lua compute_component_diff_refit_quote missing net_contract_price_milli"),
    );
    let net_profit_per_slipway_day = Milli(
        lua_res
            .get("net_profit_per_slipway_day_milli")
            .and_then(|v| v.as_i64())
            .expect("Lua compute_component_diff_refit_quote missing net_profit_per_slipway_day_milli"),
    );

    RefitQuoteBreakdown {
        changed_parts_count,
        retained_parts_count,
        changed_subsystem_share_bp,
        changed_parts_summary,
        new_parts_bom_cost,
        dock_opex_cost,
        conversion_overhead_cost,
        rd_amortization_cost,
        corp_profit,
        old_parts_salvage_credit,
        net_contract_price,
        direct_cost_after_salvage,
        refit_labor_hours,
        refit_drydock_days,
        net_profit_per_slipway_day,
        net_refit_bom,
    }
}

/// Compute comparative slipway-day net profit across `Small`, `Medium`, and `Capital` classes
/// for UI / CLI decision support and quantitative verification (`Medium` & `Capital` >= `2.5x` `Small`).
pub fn compute_slipway_economics_comparison(
    world: &WorldV2,
    corp_id: &str,
    polity_id: &str,
) -> Vec<SlipwayClassEconomics> {
    let pick_bp = |hull: HullClass, tier: u8| -> BlueprintV2 {
        if let Some(existing) = world
            .corps
            .get(corp_id)
            .and_then(|c| c.blueprints.values().find(|b| b.hull_class == hull))
        {
            let mut b = existing.clone();
            if tier >= 2 && b.thruster_tier < 2 {
                b.thruster_tier = tier;
                b.armor_tier = tier;
                b.weapon_tier = tier;
                b.automation_tier = 1;
                b.process_id = "proc_mil_spec".into();
                b.specs = crate::v2::military::compute_frozen_blueprint_specs_for_data(world.data(), hull, tier, tier, tier, 1, "proc_mil_spec");
            }
            return b;
        }
        let specs = crate::v2::military::compute_frozen_blueprint_specs_for_data(
            world.data(),
            hull,
            tier,
            tier,
            tier,
            if tier >= 2 { 1 } else { 0 },
            if tier >= 2 { "proc_mil_spec" } else { "proc_standard" },
        );
        BlueprintV2 {
            id: format!("ref_{hull:?}"),
            owner_corp: corp_id.to_string(),
            name: format!("{hull:?} Reference"),
            hull_class: hull,
            thruster_tier: tier,
            armor_tier: tier,
            weapon_tier: tier,
            automation_tier: if tier >= 2 { 1 } else { 0 },
            process_id: if tier >= 2 {
                "proc_mil_spec".into()
            } else {
                "proc_standard".into()
            },
            slots: Vec::new(),
            parent_blueprint_id: None,
            block_number: 1,
            prototype_tested: true,
            maturity_bp: 0,
            patent_id: None,
            specs,
            built_count: 1,
            created_day: 0,
            block_layout: None,
            block_eval: None,
        }
    };

    let small_bp = pick_bp(HullClass::Corvette, 1);
    let med_bp = pick_bp(HullClass::Cruiser, 2);
    let cap_bp = pick_bp(HullClass::Battleship, 2);

    let s_sched =
        compute_program_build_schedule(world, corp_id, polity_id, &small_bp, PitchKind::NewHullProgram);
    let m_sched =
        compute_program_build_schedule(world, corp_id, polity_id, &med_bp, PitchKind::NewHullProgram);
    let c_sched =
        compute_program_build_schedule(world, corp_id, polity_id, &cap_bp, PitchKind::NewHullProgram);

    let small_day_raw = s_sched.net_profit_per_slipway_day.raw().max(1) as i128;

    let build_row = |scale: YardScale,
                     hull: HullClass,
                     label: &str,
                     bp: &BlueprintV2,
                     sc: &ProgramBuildSchedule|
     -> SlipwayClassEconomics {
        let net = (sc.monopoly_series_unit_price - sc.estimated_direct_cost).max(Milli::ZERO);
        let active_days = (net.raw() / sc.net_profit_per_slipway_day.raw().max(1)).max(1) as u32;
        let refit_days = sc.modernization_refit_days.max(1);
        let refit_cost = (sc.modernization_refit_unit_price
            - Milli(sc.refit_net_profit_per_slipway_day.raw() * (refit_days as i64)))
        .max(Milli::ZERO);
        let ratio_bp =
            ((sc.net_profit_per_slipway_day.raw() as i128 * 10_000) / small_day_raw) as i64;
        let _ = bp;
        SlipwayClassEconomics {
            yard_scale: scale,
            sample_hull: hull,
            label_zh: label.to_string(),
            active_slipway_days: active_days,
            slow_tempo_program_days: sc.slow_tempo_new_build_days,
            modernization_refit_days: sc.modernization_refit_days,
            unit_contract_price: sc.monopoly_series_unit_price,
            direct_build_cost: sc.estimated_direct_cost,
            net_profit: net,
            net_profit_per_slipway_day: sc.net_profit_per_slipway_day,
            refit_unit_price: sc.modernization_refit_unit_price,
            refit_direct_cost: refit_cost,
            refit_net_profit_per_slipway_day: sc.refit_net_profit_per_slipway_day,
            margin_ratio_vs_small_bp: ratio_bp,
        }
    };

    vec![
        build_row(
            YardScale::Small,
            HullClass::Corvette,
            "小型护航/民用船台 (薄利走量)",
            &small_bp,
            &s_sched,
        ),
        build_row(
            YardScale::Medium,
            HullClass::Cruiser,
            "中型主力巡洋干船坞 (高毛利垄断 + 舰队改装)",
            &med_bp,
            &m_sched,
        ),
        build_row(
            YardScale::Capital,
            HullClass::Battleship,
            "巨型主力舰重型船坞 (极高垄断毛利 + 跨代改装)",
            &cap_bp,
            &c_sched,
        ),
    ]
}

// ============================= Non-Cheating Admiralty AI Evaluator =============================

fn compute_program_build_schedule_core_baked(
    data: &sc_v2_data::types::CompiledV2Data,
    luts: Option<&sc_v2_data::ops::lut::BakedLutBank>,
    ctx: &serde_json::Value,
) -> serde_json::Value {
    use sc_v2_data::ops::math::{clamp_i64, mul_bp};
    let sp = pitch_section(
        data,
        luts,
        "/pitch_daily/schedule_and_pricing",
        "/shipbuilding/pitch_and_admiralty/schedule_and_pricing",
    );
    let bho = pitch_section(
        data,
        luts,
        "/pitch_daily/bare_hull_outfitting",
        "/shipbuilding/shipbuilding_formulas/bare_hull_outfitting",
    );
    let time_scale_bp = clamp_i64(json_i64(Some(ctx), "ship_build_time_scale_bp", 10_000), 500, 30_000);
    let daily_labor = json_i64(Some(ctx), "daily_labor", 1).max(1);
    let min_scaled_labor = json_i64(sp, "min_scaled_labor_hours", 240);
    let scaled_labor = min_scaled_labor
        .max((json_i64(Some(ctx), "bp_labor_hours", 240) * time_scale_bp) / 10_000);
    let skey = ctx
        .get("scale_key")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("small");
    let sc = sp
        .and_then(|v| v.get("scale_schedule"))
        .and_then(|m| m.get(skey).or_else(|| m.get("small")));
    let floor_days = json_i64(sc, "floor_days", 12);
    let base_min_days = json_i64(sc, "base_min_days", 90);
    let scale_min_days = floor_days.max((base_min_days * time_scale_bp) / 10_000);
    let series_slipway_days = scale_min_days.max((scaled_labor + daily_labor - 1) / daily_labor);

    let proto_pct = json_i64(
        bho,
        "prototype_bare_hull_labor_pct",
        data.shipbuilding_formulas
            .bare_hull_outfitting
            .prototype_bare_hull_labor_pct as i64,
    )
    .max(1);
    let proto_labor = json_i64(sp, "min_prototype_drydock_labor", 600)
        .max((scaled_labor * proto_pct) / 100);
    let prototype_drydock_days = json_i64(sp, "min_prototype_drydock_days", 18)
        .max((proto_labor + daily_labor - 1) / daily_labor);

    let mut bom_cost = json_i64(Some(ctx), "bom_cost_milli", 0);
    if bom_cost <= 0 {
        bom_cost = json_i64(Some(ctx), "estimated_cost_milli", 0)
            .max(json_i64(sp, "min_bom_fallback_cr", 320) * 1_000);
    }
    let workshop_overhead = mul_bp(bom_cost, json_i64(sp, "workshop_overhead_bp", 800));
    let slipway_opex = json_i64(Some(ctx), "daily_berth_opex_milli", 0) * series_slipway_days;
    let direct_cost = bom_cost + workshop_overhead + slipway_opex;

    let cap_score = json_i64(Some(ctx), "cap_score", 1);
    let base_score = json_i64(Some(ctx), "base_score", 1).max(1);
    let gain_raw = (cap_score - base_score).max(0);
    let tech_premium_bp = clamp_i64(
        ((i128::from(gain_raw) * i128::from(json_i64(sp, "tech_premium_scale_bp", 6_500)))
            / i128::from(base_score)) as i64,
        0,
        json_i64(sp, "tech_premium_cap_bp", 4_500),
    );
    let den = json_i64(sc, "tech_premium_den", 10).max(1);
    let monopoly_markup_bp = json_i64(sc, "base_markup_bp", 11_600)
        + (tech_premium_bp * json_i64(sc, "tech_premium_num", 1)).div_euclid(den);
    let min_margin_cr = sc
        .and_then(|v| v.get("min_series_margin_cr"))
        .and_then(serde_json::Value::as_i64)
        .unwrap_or_else(|| json_i64(sp, "min_series_margin_cr", 110));
    let series_price =
        (direct_cost + min_margin_cr * 1_000).max(mul_bp(direct_cost, monopoly_markup_bp));
    let series_profit = (series_price - direct_cost).max(0);
    let profit_per_day = series_profit / series_slipway_days.max(1);

    serde_json::json!({
        "structural_sections": json_i64(sc, "structural_sections", 1),
        "series_slipway_days": series_slipway_days,
        "prototype_drydock_days": prototype_drydock_days,
        "estimated_direct_cost_milli": direct_cost,
        "tech_premium_bp": tech_premium_bp,
        "monopoly_markup_bp": monopoly_markup_bp,
        "monopoly_series_unit_price_milli": series_price,
        "net_profit_per_slipway_day_milli": profit_per_day,
    })
}

fn compute_component_diff_refit_quote_baked(
    data: &sc_v2_data::types::CompiledV2Data,
    luts: Option<&sc_v2_data::ops::lut::BakedLutBank>,
    ctx: &serde_json::Value,
) -> serde_json::Value {
    use sc_v2_data::ops::math::{clamp_i64, mul_bp};
    let rcfg_json = pitch_section(
        data,
        luts,
        "/pitch_daily/component_diff_refit",
        "/shipbuilding/shipbuilding_formulas/component_diff_refit",
    );
    let df = &data.shipbuilding_formulas.component_diff_refit;
    let scaled_hull_labor = i128::from(json_i64(Some(ctx), "scaled_hull_labor", 240));
    let share_bp = i128::from(json_i64(Some(ctx), "changed_subsystem_share_bp", 1_500));
    let changed_parts = json_i64(Some(ctx), "changed_parts_count", 1).max(1);
    let daily_labor = json_i64(Some(ctx), "daily_labor", 1).max(1);
    let new_bom_cost = json_i64(Some(ctx), "new_parts_bom_cost_milli", 0);
    let old_salvage = json_i64(Some(ctx), "old_parts_salvage_credit_milli", 0);
    let daily_berth_opex = json_i64(Some(ctx), "daily_berth_opex_milli", 0);
    let monopoly_markup_bp = json_i64(Some(ctx), "monopoly_markup_bp", 12_000);
    let tech_premium_bp = json_i64(Some(ctx), "tech_premium_bp", 0);
    let active_frontiers = json_i64(Some(ctx), "active_frontiers", 0);

    let non_keel_pct = i128::from(json_i64(rcfg_json, "non_keel_labor_pct", df.non_keel_labor_pct as i64));
    let strip_pct = i128::from(json_i64(rcfg_json, "strip_and_install_pct", df.strip_and_install_pct as i64));
    let refit_labor_raw =
        ((((scaled_hull_labor * non_keel_pct).div_euclid(100)) * share_bp).div_euclid(10_000)
            * strip_pct)
            .div_euclid(100) as i64;
    let refit_labor_hours = clamp_i64(
        refit_labor_raw,
        json_i64(rcfg_json, "min_refit_labor_hours", df.min_refit_labor_hours as i64),
        json_i64(rcfg_json, "max_refit_labor_hours", df.max_refit_labor_hours as i64),
    );
    let min_refit_days = json_i64(rcfg_json, "min_refit_days", df.min_refit_days as i64).max(1);
    let refit_drydock_days = ((refit_labor_hours + daily_labor - 1) / daily_labor).max(min_refit_days);

    let dock_opex_cost = daily_berth_opex * refit_drydock_days;
    let conversion_overhead_cost = mul_bp(
        new_bom_cost,
        json_i64(rcfg_json, "conversion_overhead_bp", df.conversion_overhead_bp),
    ) + json_i64(rcfg_json, "conversion_per_part_milli", df.conversion_per_part_milli)
        * changed_parts;

    let tech_den = json_i64(rcfg_json, "rd_amort_tech_den", df.rd_amort_tech_den).max(1);
    let corp_rd_scale_bp = clamp_i64(
        json_i64(rcfg_json, "rd_amort_base_bp", df.rd_amort_base_bp)
            + (tech_premium_bp * json_i64(rcfg_json, "rd_amort_tech_num", df.rd_amort_tech_num))
                .div_euclid(tech_den)
            + active_frontiers
                * json_i64(rcfg_json, "rd_amort_per_frontier_bp", df.rd_amort_per_frontier_bp),
        json_i64(rcfg_json, "rd_amort_min_bp", df.rd_amort_min_bp),
        json_i64(rcfg_json, "rd_amort_max_bp", df.rd_amort_max_bp),
    );
    let rd_amortization_cost = mul_bp(new_bom_cost, corp_rd_scale_bp);

    let gross_before_salvage =
        new_bom_cost + dock_opex_cost + conversion_overhead_cost + rd_amortization_cost;
    let direct_after_salvage = (gross_before_salvage - old_salvage)
        .max(json_i64(rcfg_json, "min_direct_cost_milli", df.min_direct_cost_milli));

    let profit_margin_bp = clamp_i64(
        monopoly_markup_bp - 10_000,
        json_i64(rcfg_json, "profit_margin_min_bp", df.profit_margin_min_bp),
        json_i64(rcfg_json, "profit_margin_max_bp", df.profit_margin_max_bp),
    );
    let corp_profit = mul_bp(gross_before_salvage, profit_margin_bp)
        .max(json_i64(rcfg_json, "min_profit_milli", df.min_profit_milli));
    let net_contract_price = direct_after_salvage + corp_profit;
    let net_profit_per_slipway_day = corp_profit / refit_drydock_days.max(1);
    let is_rolling_zone = (share_bp as i64)
        <= json_i64(
            rcfg_json,
            "rolling_zone_max_share_bp",
            df.rolling_zone_max_share_bp as i64,
        )
        && !ctx
            .get("keel_changed")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);

    serde_json::json!({
        "refit_labor_hours": refit_labor_hours,
        "refit_drydock_days": refit_drydock_days,
        "dock_opex_cost_milli": dock_opex_cost,
        "conversion_overhead_cost_milli": conversion_overhead_cost,
        "rd_amortization_cost_milli": rd_amortization_cost,
        "direct_cost_after_salvage_milli": direct_after_salvage,
        "corp_profit_milli": corp_profit,
        "net_contract_price_milli": net_contract_price,
        "net_profit_per_slipway_day_milli": net_profit_per_slipway_day,
        "is_rolling_zone": is_rolling_zone,
    })
}

fn ship_capability_score_from_weights_json(
    weights: Option<&serde_json::Value>,
    specs: &FrozenShipSpecs,
) -> i128 {
    let weight = |key: &str, fb: i64| -> i128 { i128::from(json_i64(weights, key, fb)) };
    let fw = weight("firepower_w", 42);
    let aw = weight("armor_w", 26);
    let hp_div = weight("hp_div", 5).max(1);
    let hw = weight("hp_w", 14);
    let dvw = weight("dv_w", 10);
    let pw = weight("pen_w", 5);
    let ew_mult = weight("ew_mult", 4);
    let pew = weight("pd_ew_w", 3);
    let fire = specs.firepower_milli.max(0) as i128;
    let armor = specs.armor_milli.max(0) as i128;
    let hp_scaled = (specs.max_hp_milli.max(0) as i128) / hp_div;
    let dv = specs.delta_v_milli.max(0) as i128;
    let pen = specs.penetration_milli.max(0) as i128;
    let pd_ew = specs.pd_intercept_milli.max(0) as i128 + (specs.ew_power_bp as i128) * ew_mult;
    fire * fw + armor * aw + hp_scaled * hw + dv * dvw + pen * pw + pd_ew * pew
}

/// Evaluate ship capability score via Layer-2 `scripts/v2/shipbuilding/admiralty_pitch.lua::compute_ship_capability_score`
/// (zero-Lua baked representation during daily simulation steps `1..=5`).
pub fn ship_capability_score_with_data(
    data: &std::sync::Arc<sc_v2_data::types::CompiledV2Data>,
    specs: &FrozenShipSpecs,
) -> i128 {
    if crate::v2::policy_host::is_in_daily_sim_phase() {
        return ship_capability_score_from_weights_json(
            data.section("/shipbuilding/pitch_and_admiralty/capability_score_weights"),
            specs,
        );
    }
    let lua_ctx = serde_json::json!({
        "firepower_milli": specs.firepower_milli,
        "armor_milli": specs.armor_milli,
        "max_hp_milli": specs.max_hp_milli,
        "delta_v_milli": specs.delta_v_milli,
        "penetration_milli": specs.penetration_milli,
        "pd_intercept_milli": specs.pd_intercept_milli,
        "ew_power_bp": i64::from(specs.ew_power_bp),
    });
    crate::v2::policy_host::eval_data_lua_policy(
        data,
        "shipbuilding/admiralty_pitch.lua",
        "compute_ship_capability_score",
        &lua_ctx,
    ).expect("validated admiralty policy")["score"]
        .as_i64().expect("integer capability score") as i128
}

pub(crate) fn ship_capability_score_baked(
    luts: &sc_v2_data::ops::lut::BakedLutBank,
    specs: &FrozenShipSpecs,
) -> i128 {
    let weights = luts
        .rule_at("/daily_corp/capability_score_weights")
        .or_else(|| luts.rule_at("/pitch_daily/capability_score_weights"))
        .expect("baked capability weights");
    ship_capability_score_from_weights_json(Some(weights), specs)
}

#[inline]
pub fn ship_capability_score(specs: &FrozenShipSpecs) -> i128 {
    ship_capability_score_with_data(&sc_v2_data::types::CompiledV2Data::official_base(), specs)
}

type SpecsCapKey = (i64, i64, i64, i64, i64, i64, u32);

#[inline]
fn specs_capability_key(s: &FrozenShipSpecs) -> SpecsCapKey {
    (
        s.firepower_milli,
        s.armor_milli,
        s.max_hp_milli,
        s.delta_v_milli,
        s.penetration_milli,
        s.pd_intercept_milli,
        s.ew_power_bp,
    )
}

#[inline]
fn cached_ship_capability_score(
    data: &std::sync::Arc<sc_v2_data::types::CompiledV2Data>,
    cache: &mut BTreeMap<SpecsCapKey, i128>,
    specs: &FrozenShipSpecs,
) -> i128 {
    let key = specs_capability_key(specs);
    if let Some(&sc) = cache.get(&key) {
        return sc;
    }
    let sc = ship_capability_score_with_data(data, specs);
    cache.insert(key, sc);
    sc
}

/// Strictly firewalled public input to Admiralty AI — contains ZERO `rng_secret` or hidden bias!
#[derive(Debug, Clone)]
pub struct AdmiraltyEvalInput {
    pub pitch_id: String,
    pub pitch_kind: PitchKind,
    pub hull_class: HullClass,
    pub ask_price: Milli,
    pub negotiation_round: u8,
    pub predicted_specs: FrozenShipSpecs,
    pub uncertainty_bp: i64,
    pub corp_credibility_bp: i64,
    pub monopoly_reference_price: Milli,
    pub fleet_count_is_full: bool,
    pub active_same_class_count: u32,
    pub active_medium_count: u32,
    pub active_capital_count: u32,
    pub own_best_class_specs: FrozenShipSpecs,
    pub oldest_class_age_months: u32,
    pub rival_max_firepower_milli: i64,
    pub rival_max_dv_milli: i64,
    pub rival_max_armor_milli: i64,
    pub spendable_treasury: Milli,
    pub monthly_net_fiscal_capacity: Milli,
    pub seller_has_berth: bool,
    pub at_war: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AdmiraltyPitchDecision {
    ApprovePrototype {
        agreed_price: Milli,
        reason: String,
    },
    CounterOffer {
        offer_price: Milli,
        cost_overrun_share_bp: u16,
        reason: String,
    },
    Reject {
        reason: String,
    },
}

/// Gather public intelligence & fleet telemetry for `polity_id` (STRICTLY zero `rng_secret` access!).
pub fn build_admiralty_eval_input(
    world: &WorldV2,
    polity: &PolityState,
    proposal: &BlueprintPitchProposal,
) -> AdmiraltyEvalInput {
    let data_arc = world.data_arc();
    let owner = OwnerId::Polity(polity.id.clone());
    let owned_sys_count = world
        .galaxy
        .systems
        .values()
        .filter(|s| s.owner_polity.as_deref() == Some(polity.id.as_str()))
        .count()
        .max(1);
    let at_war = polity
        .diplomacy
        .values()
        .any(|d| matches!(d, DiplomaticState::War { .. }));

    let mut total_warships = 0u32;
    let mut active_same_class_count = 0u32;
    let mut active_medium_count = 0u32;
    let mut active_capital_count = 0u32;
    let mut oldest_class_age_months = 0u32;
    let mut best_same_class: Option<FrozenShipSpecs> = None;

    for sh in world.assets.ships.values() {
        if sh.owner == owner && sh.hp_milli > 0 && is_warship(sh.specs.hull_class) {
            total_warships += 1;
            match sh.specs.hull_class.yard_scale() {
                YardScale::Medium => active_medium_count += 1,
                YardScale::Capital => active_capital_count += 1,
                YardScale::Small => {}
            }
            if sh.specs.hull_class == proposal.hull_class {
                active_same_class_count += 1;
                oldest_class_age_months = oldest_class_age_months.max(sh.age_months);
                let replace = best_same_class.as_ref().is_none_or(|prev| {
                    ship_capability_score_with_data(&data_arc, &sh.specs)
                        > ship_capability_score_with_data(&data_arc, prev)
                });
                if replace {
                    best_same_class = Some(sh.specs.clone());
                }
            }
        }
    }

    let own_best_class_specs = best_same_class.unwrap_or_else(|| {
        crate::v2::military::compute_frozen_blueprint_specs_for_data(world.data(), proposal.hull_class, 1, 1, 1, 0, "proc_standard")
    });

    let war_per_sys_bp = world
        .data()
        .u32_at(
            "/shipbuilding/pitch_and_admiralty/sustainability/wartime_ships_per_system_bp",
            22_500,
        );
    let war_min_ships = world
        .data()
        .u32_at(
            "/shipbuilding/pitch_and_admiralty/sustainability/wartime_min_target_ships",
            4,
        );
    let peace_per_sys_bp = world
        .data()
        .u32_at(
            "/shipbuilding/pitch_and_admiralty/sustainability/peacetime_ships_per_system_bp",
            15_000,
        );
    let peace_min_ships = world
        .data()
        .u32_at(
            "/shipbuilding/pitch_and_admiralty/sustainability/peacetime_min_target_ships",
            3,
        );

    let target_ships = if at_war {
        (((owned_sys_count as u32) * war_per_sys_bp) / 10_000).max(war_min_ships)
    } else {
        (((owned_sys_count as u32) * peace_per_sys_bp) / 10_000).max(peace_min_ships)
    };
    let scale = proposal.hull_class.yard_scale();
    let is_titan = proposal
        .frozen_blueprint
        .block_layout
        .as_ref()
        .is_some_and(|l| l.chassis == crate::v2::ship_blocks::BlockChassisTier::Titan);
    let sustain = evaluate_emergent_naval_sustainability(world, polity, scale, is_titan);
    let fleet_count_is_full =
        !at_war && (total_warships >= target_ships || !sustain.can_sustain_additional_hull);

    let mut rival_max_firepower_milli = 0i64;
    let mut rival_max_dv_milli = 0i64;
    let mut rival_max_armor_milli = 0i64;
    let target_cmd = proposal.hull_class.command_size_with_data(world.data()).max(1) as i64;
    for sh in world.assets.ships.values() {
        let OwnerId::Polity(ref other_pid) = sh.owner else {
            continue;
        };
        if other_pid == &polity.id || sh.hp_milli <= 0 || !is_warship(sh.specs.hull_class) {
            continue;
        }
        if world.polities.get(other_pid).is_some_and(|p| p.defeated) {
            continue;
        }
        if sh.specs.hull_class == proposal.hull_class {
            rival_max_firepower_milli = rival_max_firepower_milli.max(sh.specs.firepower_milli);
            rival_max_dv_milli = rival_max_dv_milli.max(sh.specs.delta_v_milli);
            rival_max_armor_milli = rival_max_armor_milli.max(sh.specs.armor_milli);
        } else {
            let other_cmd = sh.specs.hull_class.command_size_with_data(world.data()).max(1) as i64;
            let norm_fire = (sh.specs.firepower_milli * target_cmd) / other_cmd;
            let norm_armor = (sh.specs.armor_milli * target_cmd) / other_cmd;
            rival_max_firepower_milli = rival_max_firepower_milli.max(norm_fire);
            rival_max_dv_milli = rival_max_dv_milli.max(sh.specs.delta_v_milli);
            rival_max_armor_milli = rival_max_armor_milli.max(norm_armor);
        }
    }

    let extra_reserve_cr = world.data().i64_at(
        "/shipbuilding/pitch_and_admiralty/admiralty_eval/treasury_extra_reserve_cr",
        800,
    );
    let min_fiscal_cap_cr = world.data().i64_at(
        "/shipbuilding/pitch_and_admiralty/admiralty_eval/min_monthly_fiscal_cap_cr",
        120,
    );
    let min_ref_price_cr = world.data().i64_at(
        "/shipbuilding/pitch_and_admiralty/admiralty_eval/min_monopoly_ref_price_cr",
        600,
    );

    let treasury = world.ledger.balance(&AccountId::Polity(polity.id.clone()));
    let reserve = super::public_finance::reserve(world, polity) + Milli::from_int(extra_reserve_cr);
    let spendable_treasury = (treasury - reserve).max(Milli::ZERO);
    let monthly_net_fiscal_capacity = (polity.last_monthly_tax_revenue
        + polity.last_monthly_tariff_revenue
        - polity.last_monthly_expense)
        .max(Milli::from_int(min_fiscal_cap_cr));

    let seller_has_berth = world
        .corps
        .get(&proposal.corp_id)
        .and_then(|c| c.assembly_yards.get(&scale))
        .is_some_and(|y| y.berths > 0);

    let monopoly_reference_price = proposal
        .schedule
        .monopoly_series_unit_price
        .max(Milli::from_int(min_ref_price_cr));

    AdmiraltyEvalInput {
        pitch_id: proposal.id.clone(),
        pitch_kind: proposal.pitch_kind,
        hull_class: proposal.hull_class,
        ask_price: proposal.current_ask_price,
        negotiation_round: proposal.negotiation_round,
        predicted_specs: proposal.predicted_specs.clone(),
        uncertainty_bp: proposal.uncertainty_bp,
        corp_credibility_bp: world.contracts.pitch_book.credibility_bp_with_policy(
            &proposal.corp_id,
            &world.data().peacetime_and_pitch.pitch,
        ),
        monopoly_reference_price,
        fleet_count_is_full,
        active_same_class_count,
        active_medium_count,
        active_capital_count,
        own_best_class_specs,
        oldest_class_age_months,
        rival_max_firepower_milli,
        rival_max_dv_milli,
        rival_max_armor_milli,
        spendable_treasury,
        monthly_net_fiscal_capacity,
        seller_has_berth,
        at_war,
    }
}

pub fn evaluate_pitch_for_admiralty_baked(
    data: &sc_v2_data::types::CompiledV2Data,
    luts: Option<&sc_v2_data::ops::lut::BakedLutBank>,
    input: &AdmiraltyEvalInput,
    cfg: &sc_v2_data::types::PitchPolicyData,
) -> AdmiraltyPitchDecision {
    use sc_v2_data::ops::math::{clamp_i64, mul_bp};
    let ae = pitch_section(
        data,
        luts,
        "/pitch_daily/admiralty_eval",
        "/shipbuilding/pitch_and_admiralty/admiralty_eval",
    );
    let weights = luts
        .and_then(|l| {
            l.rule_at("/daily_corp/capability_score_weights")
                .or_else(|| l.rule_at("/pitch_daily/capability_score_weights"))
        })
        .or_else(|| data.section("/shipbuilding/pitch_and_admiralty/capability_score_weights"));

    if !input.seller_has_berth {
        return AdmiraltyPitchDecision::Reject {
            reason: format!(
                "海军部装备局驳回：船厂尚未建成对应级别「{}」泊位，无法承接该原型舰合拢施工。",
                input.hull_class.yard_scale().label_zh()
            ),
        };
    }

    let cred_lo = cfg.min_corp_credibility_bp.min(cfg.max_corp_credibility_bp);
    let cred_hi = cfg.max_corp_credibility_bp.max(cred_lo);
    let cred = clamp_i64(input.corp_credibility_bp, cred_lo, cred_hi);
    let max_eval_unc = json_i64(ae, "max_eval_uncertainty_bp", 3_500);
    let min_unc = clamp_i64(cfg.min_family_uncertainty_bp, 50, max_eval_unc);
    let unc = clamp_i64(input.uncertainty_bp, min_unc, max_eval_unc);

    let pivot = json_i64(ae, "skepticism_cred_pivot_bp", 10_500);
    let raw_skep = ((i128::from(unc) * i128::from(pivot - cred)) / 10_000) as i64;
    let skep_disc = clamp_i64(raw_skep, 0, json_i64(ae, "max_skepticism_discount_bp", 2_500));
    let keep_bp = 10_000 - skep_disc;
    let scale_pos = |val: i64| -> i64 { mul_bp(val, keep_bp).max(1) };

    let mut adj_specs = input.predicted_specs.clone();
    adj_specs.firepower_milli = scale_pos(input.predicted_specs.firepower_milli);
    adj_specs.delta_v_milli = scale_pos(input.predicted_specs.delta_v_milli);
    adj_specs.armor_milli = scale_pos(input.predicted_specs.armor_milli);
    adj_specs.max_hp_milli = scale_pos(input.predicted_specs.max_hp_milli);

    let own_score = ship_capability_score_from_weights_json(weights, &input.own_best_class_specs).max(1);
    let adj_score = ship_capability_score_from_weights_json(weights, &adj_specs);
    let gen_gain_bp = (((adj_score - own_score) * 10_000) / own_score) as i64;

    let own_fp = input.own_best_class_specs.firepower_milli;
    let own_dv = input.own_best_class_specs.delta_v_milli;
    let own_arm = input.own_best_class_specs.armor_milli;
    let riv_fp = input.rival_max_firepower_milli;
    let riv_dv = input.rival_max_dv_milli;
    let riv_arm = input.rival_max_armor_milli;

    let rival_leads_fire_bp = if own_fp > 0 {
        (((i128::from(riv_fp - own_fp)) * 10_000) / i128::from(own_fp)) as i64
    } else {
        0
    };
    let rival_leads_dv_bp = if own_dv > 0 {
        (((i128::from(riv_dv - own_dv)) * 10_000) / i128::from(own_dv)) as i64
    } else {
        0
    };
    let rival_leads_armor_bp = if own_arm > 0 {
        (((i128::from(riv_arm - own_arm)) * 10_000) / i128::from(own_arm)) as i64
    } else {
        0
    };
    let max_rival_lead_bp = rival_leads_fire_bp.max(rival_leads_dv_bp.max(rival_leads_armor_bp));

    let lead_trigger = json_i64(ae, "rival_lead_trigger_bp", 1_200);
    let gap_den = json_i64(ae, "rival_gap_close_fraction_den", 2).max(1);
    let closes_fire = rival_leads_fire_bp >= lead_trigger
        && adj_specs.firepower_milli >= own_fp + (riv_fp - own_fp) / gap_den;
    let closes_dv = rival_leads_dv_bp >= lead_trigger
        && adj_specs.delta_v_milli >= own_dv + (riv_dv - own_dv) / gap_den;
    let closes_armor = rival_leads_armor_bp >= lead_trigger
        && adj_specs.armor_milli >= own_arm + (riv_arm - own_arm) / gap_den;
    let closes_rival_tech_gap = (closes_fire || closes_dv || closes_armor)
        && gen_gain_bp >= json_i64(ae, "rival_gap_min_gen_gain_bp", 700);

    let veteran_aging_bonus = (input.oldest_class_age_months as i64)
        >= json_i64(ae, "veteran_aging_months", 120)
        && gen_gain_bp >= json_i64(ae, "veteran_aging_min_gain_bp", 1_100);
    let gen_threshold_bp = cfg.peacetime_generational_gain_threshold_bp;
    let has_generational_gain = gen_gain_bp >= gen_threshold_bp;

    if input.fleet_count_is_full
        && !has_generational_gain
        && !closes_rival_tech_gap
        && !veteran_aging_bonus
    {
        return AdmiraltyPitchDecision::Reject {
            reason: format!(
                "海军部评审驳回：现役舰队编制已满，该方案经信誉({})与不确定度(±{})折算后较现役同级舰有效代差仅 {}（低于 {} 跨代立项红线），且未形成对列强的反代差突破，拒绝重复盲目造新壳。",
                fmt_bp_unsigned_pct_int(cred),
                fmt_bp_unsigned_pct_int(unc),
                fmt_bp_pct_int(gen_gain_bp),
                fmt_bp_pct_int(gen_threshold_bp),
            ),
        };
    }

    if !input.at_war && gen_gain_bp < json_i64(ae, "inferior_reject_gain_bp", -300) {
        return AdmiraltyPitchDecision::Reject {
            reason: format!(
                "海军部评审驳回：信誉折算综合战力较现役基准倒退 {}，不符合列装技术标准。",
                fmt_bp_pct_int(gen_gain_bp)
            ),
        };
    }

    let daily_supply = json_i64(ae, "min_daily_supply_milli", 100)
        .max(input.predicted_specs.supply_per_day_milli);
    let monthly_supply_est = (daily_supply * (DAYS_PER_MONTH_V2 as i64)) / 10;
    let fiscal_cap = input.monthly_net_fiscal_capacity.raw();
    if !input.at_war
        && monthly_supply_est > mul_bp(fiscal_cap, json_i64(ae, "supply_fiscal_cap_share_bp", 8_500))
    {
        return AdmiraltyPitchDecision::Reject {
            reason: format!(
                "海军部财政司驳回：全寿命预计月补给开销 ({} Cr/月) 超出国库月度净财力余量 ({} Cr/月)。",
                fmt_milli_int(Milli(monthly_supply_est)),
                fmt_milli_int(Milli(fiscal_cap)),
            ),
        };
    }

    let gain_clamped = clamp_i64(gen_gain_bp, 0, json_i64(ae, "cap_mult_gain_cap_bp", 6_000));
    let mut cap_mult_bp = 10_000 + gain_clamped / json_i64(ae, "cap_mult_gain_div", 2).max(1);
    if closes_rival_tech_gap {
        cap_mult_bp += json_i64(ae, "cap_mult_rival_gap_bonus_bp", 1_100);
    }
    if input.at_war {
        cap_mult_bp += json_i64(ae, "cap_mult_war_bonus_bp", 900);
    }
    cap_mult_bp = clamp_i64(
        cap_mult_bp,
        json_i64(ae, "cap_mult_min_bp", 9_500),
        json_i64(ae, "cap_mult_max_bp", 16_500),
    );

    let ref_price = input.monopoly_reference_price.raw();
    let spendable = input.spendable_treasury.raw();
    let raw_ceiling = mul_bp(
        mul_bp(ref_price, cap_mult_bp),
        json_i64(ae, "proto_rd_premium_mult_bp", 11_000),
    );
    let proto_ceiling = raw_ceiling.min(spendable);

    if spendable < mul_bp(ref_price, json_i64(ae, "min_treasury_vs_ref_bp", 6_000))
        || proto_ceiling <= 0
    {
        return AdmiraltyPitchDecision::Reject {
            reason: format!(
                "海军部财政司驳回：国库当前可支配军购托管余量 ({} Cr) 不足以批拨该级原型舰专款。",
                fmt_milli_int(Milli(spendable))
            ),
        };
    }

    let round = i64::from(input.negotiation_round);
    let round_step_bp = ae
        .and_then(|v| v.get("round_offer_steps_bp"))
        .and_then(serde_json::Value::as_array)
        .filter(|arr| !arr.is_empty())
        .and_then(|arr| {
            let idx = (round.max(0) as usize).min(arr.len() - 1);
            arr[idx].as_i64()
        })
        .unwrap_or(10_000);
    let target_offer = mul_bp(proto_ceiling, round_step_bp);

    let motive_tag = if closes_rival_tech_gap {
        format!(
            "弥合列强技术代差(敌领先 {})·防降维打击",
            fmt_bp_pct_int(max_rival_lead_bp)
        )
    } else if has_generational_gain {
        format!("跨代技术跃升({})", fmt_bp_pct_int(gen_gain_bp))
    } else {
        format!("编制补齐/现役迭代({})", fmt_bp_pct_int(gen_gain_bp))
    };

    let max_rounds = i64::from(cfg.max_negotiation_rounds.max(1));
    let ask = input.ask_price.raw();

    if ask <= target_offer || (round >= max_rounds && ask <= proto_ceiling) {
        return AdmiraltyPitchDecision::ApprovePrototype {
            agreed_price: Milli(ask),
            reason: format!(
                "海军部批准原型首舰立项【{motive_tag}】：历史信誉 {}，接受报价 {} Cr 拨入分阶段托管账户，待海试实测校准后核定 Block I 列装与现役舰队跨代改装预算！",
                fmt_bp_unsigned_pct_int(cred),
                fmt_milli_int(Milli(ask)),
            ),
        };
    }

    if round >= max_rounds {
        return AdmiraltyPitchDecision::Reject {
            reason: format!(
                "海军部终止议价：历经 {max_rounds} 轮磋商后船厂要价 ({} Cr) 仍高于海军部最高核定上限 ({} Cr)，本轮原型立项终止。",
                fmt_milli_int(Milli(ask)),
                fmt_milli_int(Milli(proto_ceiling)),
            ),
        };
    }

    if ask > mul_bp(proto_ceiling, json_i64(ae, "outrageous_ask_mult_bp", 14_500)) {
        return AdmiraltyPitchDecision::Reject {
            reason: format!(
                "海军部驳回天价方案：要价 {} Cr 远超基于实效代差({})核定的预算上限 {} Cr。",
                fmt_milli_int(Milli(ask)),
                fmt_bp_pct_int(gen_gain_bp),
                fmt_milli_int(Milli(proto_ceiling)),
            ),
        };
    }

    let raw_overrun = json_i64(ae, "overrun_share_base_bp", 2_500)
        + (cred * json_i64(ae, "overrun_share_cred_weight_bp", 3_500)).div_euclid(10_000);
    let overrun_share_bp = clamp_i64(
        raw_overrun,
        json_i64(ae, "overrun_share_min_bp", 2_000),
        json_i64(ae, "overrun_share_max_bp", 6_000),
    )
    .clamp(0, 10_000) as u16;
    let next_round = round + 1;

    AdmiraltyPitchDecision::CounterOffer {
        offer_price: Milli(target_offer),
        cost_overrun_share_bp: overrun_share_bp,
        reason: format!(
            "海军部第 {next_round}/{max_rounds} 轮还价【{motive_tag}】：鉴于技术族不确定度 ±{} 与船厂信誉 {}，提议原型托管价 {} Cr，超支风险皇室共担 {}。",
            fmt_bp_unsigned_pct_int(unc),
            fmt_bp_unsigned_pct_int(cred),
            fmt_milli_int(Milli(target_offer)),
            fmt_bp_unsigned_pct_int(i64::from(overrun_share_bp)),
        ),
    }
}

/// Pure, non-cheating, credibility-weighted Admiralty AI evaluator executing 100% through Layer-2 Lua
/// (`scripts/v2/shipbuilding/admiralty_pitch.lua::evaluate_pitch_for_admiralty`) against `data`
/// (and zero-Lua baked parameters during daily simulation ticks).
/// Type-system enforced firewall: takes ONLY `&AdmiraltyEvalInput` — zero access to `WorldV2` or `rng_secret`!
pub fn evaluate_pitch_for_admiralty_with_data(
    data: &std::sync::Arc<sc_v2_data::types::CompiledV2Data>,
    input: &AdmiraltyEvalInput,
    cfg: &sc_v2_data::types::PitchPolicyData,
) -> AdmiraltyPitchDecision {
    if crate::v2::policy_host::is_in_daily_sim_phase() {
        return evaluate_pitch_for_admiralty_baked(data, None, input, cfg);
    }
    let lua_ctx = serde_json::json!({
        "seller_has_berth": input.seller_has_berth,
        "yard_scale_label_zh": input.hull_class.yard_scale().label_zh(),
        "corp_credibility_bp": input.corp_credibility_bp,
        "uncertainty_bp": input.uncertainty_bp,
        "negotiation_round": i64::from(input.negotiation_round),
        "ask_price_milli": input.ask_price.raw(),
        "monopoly_reference_price_milli": input.monopoly_reference_price.raw(),
        "fleet_count_is_full": input.fleet_count_is_full,
        "oldest_class_age_months": i64::from(input.oldest_class_age_months),
        "rival_max_firepower_milli": input.rival_max_firepower_milli,
        "rival_max_dv_milli": input.rival_max_dv_milli,
        "rival_max_armor_milli": input.rival_max_armor_milli,
        "spendable_treasury_milli": input.spendable_treasury.raw(),
        "monthly_net_fiscal_capacity_milli": input.monthly_net_fiscal_capacity.raw(),
        "at_war": input.at_war,
        "days_per_month": DAYS_PER_MONTH_V2 as i64,
        "policy": {
            "min_corp_credibility_bp": cfg.min_corp_credibility_bp,
            "max_corp_credibility_bp": cfg.max_corp_credibility_bp,
            "default_corp_credibility_bp": cfg.default_corp_credibility_bp,
            "min_family_uncertainty_bp": cfg.min_family_uncertainty_bp,
            "default_family_uncertainty_bp": cfg.default_family_uncertainty_bp,
            "peacetime_generational_gain_threshold_bp": cfg.peacetime_generational_gain_threshold_bp,
            "max_negotiation_rounds": i64::from(cfg.max_negotiation_rounds),
        },
        "predicted_specs": {
            "firepower_milli": input.predicted_specs.firepower_milli,
            "delta_v_milli": input.predicted_specs.delta_v_milli,
            "armor_milli": input.predicted_specs.armor_milli,
            "max_hp_milli": input.predicted_specs.max_hp_milli,
            "penetration_milli": input.predicted_specs.penetration_milli,
            "pd_intercept_milli": input.predicted_specs.pd_intercept_milli,
            "ew_power_bp": i64::from(input.predicted_specs.ew_power_bp),
            "supply_per_day_milli": input.predicted_specs.supply_per_day_milli,
        },
        "own_best_class_specs": {
            "firepower_milli": input.own_best_class_specs.firepower_milli,
            "delta_v_milli": input.own_best_class_specs.delta_v_milli,
            "armor_milli": input.own_best_class_specs.armor_milli,
            "max_hp_milli": input.own_best_class_specs.max_hp_milli,
            "penetration_milli": input.own_best_class_specs.penetration_milli,
            "pd_intercept_milli": input.own_best_class_specs.pd_intercept_milli,
            "ew_power_bp": i64::from(input.own_best_class_specs.ew_power_bp),
        },
    });
    let res = crate::v2::policy_host::eval_data_lua_policy(
        data,
        "shipbuilding/admiralty_pitch.lua",
        "evaluate_pitch_for_admiralty",
        &lua_ctx,
    )
    .expect("shipbuilding/admiralty_pitch.lua:evaluate_pitch_for_admiralty must evaluate");

    let reason = res
        .get("reason")
        .and_then(|v| v.as_str())
        .unwrap_or("海军部评审完成")
        .to_string();
    match res.get("decision").and_then(|v| v.as_str()).unwrap_or("reject") {
        "approve_prototype" => AdmiraltyPitchDecision::ApprovePrototype {
            agreed_price: Milli(
                res.get("agreed_price_milli")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(input.ask_price.raw()),
            ),
            reason,
        },
        "counter_offer" => AdmiraltyPitchDecision::CounterOffer {
            offer_price: Milli(
                res.get("offer_price_milli")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0),
            ),
            cost_overrun_share_bp: res
                .get("cost_overrun_share_bp")
                .and_then(|v| v.as_i64())
                .unwrap_or(5_000)
                .clamp(0, 10_000) as u16,
            reason,
        },
        _ => AdmiraltyPitchDecision::Reject { reason },
    }
}

/// Pure, non-cheating, credibility-weighted Admiralty AI evaluator (`Master Spec §1.2 #6 & §4.1`).
/// Type-system enforced firewall: takes ONLY `&AdmiraltyEvalInput` — zero access to `WorldV2` or `rng_secret`!
pub fn evaluate_pitch_for_admiralty(input: &AdmiraltyEvalInput) -> AdmiraltyPitchDecision {
    evaluate_pitch_for_admiralty_with_policy(
        input,
        &sc_v2_data::types::CompiledV2Data::official_base_static()
            .peacetime_and_pitch
            .pitch,
    )
}

/// Pure, non-cheating, credibility-weighted Admiralty AI evaluator parameterized directly by `PitchPolicyData`.
pub fn evaluate_pitch_for_admiralty_with_policy(
    input: &AdmiraltyEvalInput,
    cfg: &sc_v2_data::types::PitchPolicyData,
) -> AdmiraltyPitchDecision {
    evaluate_pitch_for_admiralty_with_data(
        &sc_v2_data::types::CompiledV2Data::official_base(),
        input,
        cfg,
    )
}

// ============================= Authoritative Command Handlers =============================

/// `SeatCommand::PitchBlueprintToPolity` (`Seat::Corp`).
pub fn pitch_blueprint_to_polity(
    world: &mut WorldV2,
    corp_id: &str,
    blueprint_id: &str,
    target_polity_id: &str,
    ask_prototype_price: Milli,
    pitch_kind_str: &str,
) -> Result<String, CoreError> {
    let pitch_kind = PitchKind::parse_str(pitch_kind_str)?;
    if ask_prototype_price <= Milli::ZERO {
        return Err(CoreError::InvalidAction(
            "原型机推销报价必须大于 0 信用".into(),
        ));
    }
    let pol = world
        .polities
        .get(target_polity_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到目标政权: {target_polity_id}")))?;
    if pol.defeated {
        return Err(CoreError::InvalidAction("目标政权已覆灭，无法推销舰船蓝图".into()));
    }

    let (host_polity_id, bp) = {
        let corp = world
            .corps
            .get(corp_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到公司: {corp_id}")))?;
        let bp = corp
            .blueprints
            .get(blueprint_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到蓝图: {blueprint_id}")))?
            .clone();
        if !bp.specs.valid {
            return Err(CoreError::InvalidAction(format!(
                "蓝图「{}」尚未通过工程校验，不可向外推销",
                bp.name
            )));
        }
        (corp.host_polity_id.clone(), bp)
    };

    if target_polity_id != host_polity_id {
        if is_warship(bp.hull_class)
            && host_polity_id == world.player_polity_id
            && !world.charter.arms_export
        {
            return Err(CoreError::InvalidAction(
                "帝国特许宪章当前禁止向外国政权推销军用战舰蓝图".into(),
            ));
        }
        let pact = world
            .polities
            .get(&host_polity_id)
            .and_then(|p| p.diplomacy.get(target_polity_id))
            .is_some_and(|d| matches!(d, DiplomaticState::TradePact));
        if !pact {
            return Err(CoreError::InvalidAction(
                "跨境向外国领主推销蓝图须两国已缔结通商条约 (TradePact)".into(),
            ));
        }
    }

    // Prevent duplicate concurrent active pitches of the exact same blueprint to the same polity
    let duplicate_open = world.contracts.pitch_book.proposals.values().any(|p| {
        p.corp_id == corp_id
            && p.target_polity_id == target_polity_id
            && p.blueprint_id == blueprint_id
            && p.stage.is_active_open()
    });
    if duplicate_open {
        return Err(CoreError::InvalidAction(format!(
            "蓝图「{}」已有一份向该政权递交的在审/在建推销案，请先推进当前提案",
            bp.name
        )));
    }

    let pitch_cfg = world.data().peacetime_and_pitch.pitch.clone();
    let testbed_cfg = world.data().shipbuilding_formulas.testbed.clone();
    let data_arc = world.data_arc();
    let (tech_family_key, uncertainty_bp) = compute_public_pitch_uncertainty_bp_with_data(
        &data_arc,
        &world.contracts.pitch_book,
        world.corps.get(corp_id),
        &bp,
        &pitch_cfg,
        &testbed_cfg,
    );
    let schedule =
        compute_program_build_schedule(world, corp_id, target_polity_id, &bp, pitch_kind);
    let cred_bp = world
        .contracts
        .pitch_book
        .credibility_bp_with_policy(corp_id, &pitch_cfg);
    let pitch_id = world.ids.alloc("pitch");
    let now_day = world.clock.day;
    let init_overrun_share = world.data().u16_at(
        "/shipbuilding/pitch_and_admiralty/admiralty_eval/default_overrun_share_bp",
        5_000,
    );

    let intro_note = format!(
        "D{now_day} 船厂递交《{}》({})：原型报价 {} Cr，预测火力 {} / Δv {} / 装甲 {}，技术族不确定度 ±{}，当前信誉 {}。",
        bp.name,
        pitch_kind.label_zh(),
        fmt_milli_int(ask_prototype_price),
        bp.specs.firepower_milli / 1_000,
        bp.specs.delta_v_milli,
        bp.specs.armor_milli / 1_000,
        fmt_bp_unsigned_pct_int(uncertainty_bp),
        fmt_bp_unsigned_pct_int(cred_bp),
    );

    let bare_hull_core_stage = !matches!(bp.hull_class.yard_scale(), YardScale::Small);
    let proposal = BlueprintPitchProposal {
        id: pitch_id.clone(),
        corp_id: corp_id.to_string(),
        target_polity_id: target_polity_id.to_string(),
        blueprint_id: bp.id.clone(),
        blueprint_name: bp.name.clone(),
        hull_class: bp.hull_class,
        pitch_kind,
        tech_family_key,
        predicted_specs: bp.specs.clone(),
        frozen_blueprint: bp.clone(),
        uncertainty_bp,
        initial_ask_price: ask_prototype_price,
        current_ask_price: ask_prototype_price,
        agreed_prototype_price: None,
        cost_overrun_share_bp: init_overrun_share,
        negotiation_round: 0,
        stage: PitchStage::Pitched,
        schedule,
        prototype_contract_id: None,
        prototype_job_id: None,
        prototype_ship_id: None,
        progress_tranche_released: false,
        sea_trial_report: None,
        merchant_converted: false,
        bare_hull_core_stage,
        pending_revision_directive: None,
        revision_count: 0,
        follow_on_truncated: false,
        bare_hull_sold_to_buyer: None,
        admiralty_notes: vec![intro_note],
        created_day: now_day,
        updated_day: now_day,
    };

    world
        .contracts
        .pitch_book
        .proposals
        .insert(pitch_id.clone(), proposal);
    world
        .contracts
        .pitch_book
        .set_credibility_bp_with_policy(corp_id, cred_bp, &pitch_cfg);

    Ok(format!(
        "已向 {} 海军部递交「{}」{}推销案 ({pitch_id} · 报价 {} Cr · 不确定度 ±{})",
        world.polities[target_polity_id].name,
        bp.name,
        pitch_kind.label_zh(),
        fmt_milli_int(ask_prototype_price),
        fmt_bp_unsigned_pct_int(uncertainty_bp)
    ))
}

/// `SeatCommand::ReviewBlueprintPitch` (`Seat::Lord`).
pub fn review_blueprint_pitch(
    world: &mut WorldV2,
    polity_id: &str,
    pitch_id: &str,
    decision: &str,
    counter_price: Option<Milli>,
    overrun_share_bp: Option<u16>,
    reason: Option<String>,
) -> Result<String, CoreError> {
    let proposal = world
        .contracts
        .pitch_book
        .proposals
        .get(pitch_id)
        .cloned()
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到蓝图推销案: {pitch_id}")))?;

    if proposal.target_polity_id != polity_id {
        return Err(CoreError::InvalidAction(
            "无权审批递交予其他政权的蓝图推销案".into(),
        ));
    }

    match decision.trim() {
        "approve_prototype" => {
            let agreed_price = match &proposal.stage {
                PitchStage::Pitched => counter_price.unwrap_or(proposal.current_ask_price),
                PitchStage::CounterOffered {
                    lord_offer_price, ..
                } => counter_price.unwrap_or(*lord_offer_price),
                _ => {
                    return Err(CoreError::InvalidAction(format!(
                        "当前推销案状态 ({}) 不支持批准原型机",
                        proposal.stage.label_zh()
                    )));
                }
            };
            if agreed_price <= Milli::ZERO {
                return Err(CoreError::InvalidAction("批准的原型托管金额必须大于 0".into()));
            }
            let share = overrun_share_bp
                .unwrap_or(proposal.cost_overrun_share_bp)
                .min(10_000);
            let note = reason.unwrap_or_else(|| {
                format!(
                    "海军部御批立项：核准 1 艘原型机托管合同 ({} Cr · 皇室超支共担 {})",
                    fmt_milli_int(agreed_price),
                    fmt_bp_unsigned_pct_int(share as i64)
                )
            });
            approve_and_fund_prototype(world, pitch_id, agreed_price, share, note)
        }
        "counter_offer" => {
            let max_rounds = world
                .data()
                .peacetime_and_pitch
                .pitch
                .max_negotiation_rounds
                .max(1);
            if !matches!(proposal.stage, PitchStage::Pitched) {
                return Err(CoreError::InvalidAction(
                    "仅可对处于待评审 (Pitched) 状态的方案发起还价".into(),
                ));
            }
            if proposal.negotiation_round >= max_rounds {
                return Err(CoreError::InvalidAction(format!(
                    "议价轮次已达上限 ({max_rounds} 轮)，请直接批准立项或驳回方案"
                )));
            }
            let offer = counter_price.ok_or_else(|| {
                CoreError::InvalidAction("发起还价 (counter_offer) 必须提供 counter_price".into())
            })?;
            if offer <= Milli::ZERO {
                return Err(CoreError::InvalidAction("还价金额必须大于 0".into()));
            }
            let default_share = world.data().u16_at(
                "/shipbuilding/pitch_and_admiralty/admiralty_eval/default_overrun_share_bp",
                5_000,
            );
            let share = overrun_share_bp.unwrap_or(default_share).min(10_000);
            let next_round = proposal.negotiation_round + 1;
            let req_note = reason.unwrap_or_else(|| {
                format!(
                    "海军部第 {next_round}/{max_rounds} 轮还价 {} Cr（超支共担 {}）",
                    fmt_milli_int(offer),
                    fmt_bp_unsigned_pct_int(share as i64)
                )
            });
            let now_day = world.clock.day;
            let p = world
                .contracts
                .pitch_book
                .proposals
                .get_mut(pitch_id)
                .unwrap();
            p.negotiation_round = next_round;
            p.cost_overrun_share_bp = share;
            p.updated_day = now_day;
            p.admiralty_notes
                .push(format!("D{now_day} {req_note}"));
            p.stage = PitchStage::CounterOffered {
                round: next_round,
                lord_offer_price: offer,
                cost_overrun_share_bp: share,
                requested_note: req_note.clone(),
            };
            Ok(format!(
                "已向船厂发出第 {next_round}/{max_rounds} 轮原型还价 ({pitch_id} · {} Cr)",
                fmt_milli_int(offer)
            ))
        }
        "reject" => {
            if !matches!(
                proposal.stage,
                PitchStage::Pitched | PitchStage::CounterOffered { .. }
            ) {
                return Err(CoreError::InvalidAction(
                    "已签约或已结案的推销案不可直接驳回".into(),
                ));
            }
            let why = reason.unwrap_or_else(|| "海军部评审未通过：当前预算或技术代差不符列装要求".into());
            let now_day = world.clock.day;
            let p = world
                .contracts
                .pitch_book
                .proposals
                .get_mut(pitch_id)
                .unwrap();
            p.updated_day = now_day;
            p.admiralty_notes.push(format!("D{now_day} 驳回：{why}"));
            p.stage = PitchStage::Rejected {
                reason: why.clone(),
            };
            Ok(format!("已驳回蓝图推销案 {pitch_id}：{why}"))
        }
        other => Err(CoreError::InvalidAction(format!(
            "未知审批决策 `{other}`（须为 approve_prototype / counter_offer / reject）"
        ))),
    }
}

/// `SeatCommand::ReplyPitchCounterOffer` (`Seat::Corp`), strictly enforcing `round <= 3` hard cap!
pub fn reply_pitch_counter_offer(
    world: &mut WorldV2,
    corp_id: &str,
    pitch_id: &str,
    accept: bool,
    revised_ask_price: Option<Milli>,
) -> Result<String, CoreError> {
    let proposal = world
        .contracts
        .pitch_book
        .proposals
        .get(pitch_id)
        .cloned()
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到蓝图推销案: {pitch_id}")))?;

    if proposal.corp_id != corp_id {
        return Err(CoreError::InvalidAction("无权回复其他船厂的推销议价".into()));
    }

    let PitchStage::CounterOffered {
        round,
        lord_offer_price,
        cost_overrun_share_bp,
        ..
    } = proposal.stage
    else {
        return Err(CoreError::InvalidAction(
            "当前推销案未处于海军部还价待回复 (CounterOffered) 状态".into(),
        ));
    };

    let max_rounds = world
        .data()
        .peacetime_and_pitch
        .pitch
        .max_negotiation_rounds
        .max(1);

    if accept {
        let note = format!(
            "船厂接受第 {round}/{max_rounds} 轮海军部还价 ({} Cr · 皇室超支共担 {})，签署原型托管合同",
            fmt_milli_int(lord_offer_price),
            fmt_bp_unsigned_pct_int(cost_overrun_share_bp as i64)
        );
        return approve_and_fund_prototype(
            world,
            pitch_id,
            lord_offer_price,
            cost_overrun_share_bp,
            note,
        );
    }

    let now_day = world.clock.day;
    let Some(new_ask) = revised_ask_price else {
        let reason = format!(
            "船厂婉拒海军部第 {round}/{max_rounds} 轮还价且未提交新报价，谈判终止"
        );
        let p = world
            .contracts
            .pitch_book
            .proposals
            .get_mut(pitch_id)
            .unwrap();
        p.updated_day = now_day;
        p.admiralty_notes.push(format!("D{now_day} {reason}"));
        p.stage = PitchStage::Rejected {
            reason: reason.clone(),
        };
        return Ok(reason);
    };

    if new_ask <= Milli::ZERO {
        return Err(CoreError::InvalidAction("修正报价必须大于 0".into()));
    }

    // If Corp revised its ask down to or below Lord's standing offer, settle immediately!
    if new_ask <= lord_offer_price {
        let note = format!(
            "船厂第 {round} 轮让步报价 {} Cr（不高于海军部还价 {} Cr），当场成交立项",
            fmt_milli_int(new_ask),
            fmt_milli_int(lord_offer_price)
        );
        return approve_and_fund_prototype(world, pitch_id, new_ask, cost_overrun_share_bp, note);
    }

    // HARD CAP ENFORCEMENT (`round <= max_rounds`): after final counter-offer, declining to accept terminates cleanly!
    if round >= max_rounds {
        let reason = format!(
            "已达 {max_rounds} 轮议价上限：船厂最终报价 {} Cr 仍高于海军部第 {round} 轮出价 {} Cr，议价自动终止",
            fmt_milli_int(new_ask),
            fmt_milli_int(lord_offer_price)
        );
        let p = world
            .contracts
            .pitch_book
            .proposals
            .get_mut(pitch_id)
            .unwrap();
        p.current_ask_price = new_ask;
        p.updated_day = now_day;
        p.admiralty_notes.push(format!("D{now_day} {reason}"));
        p.stage = PitchStage::Rejected {
            reason: reason.clone(),
        };
        return Ok(reason);
    }

    let p = world
        .contracts
        .pitch_book
        .proposals
        .get_mut(pitch_id)
        .unwrap();
    p.current_ask_price = new_ask;
    p.updated_day = now_day;
    p.admiralty_notes.push(format!(
        "D{now_day} 船厂第 {round}/{max_rounds} 轮反报价：将原型要价调整为 {} Cr，提请海军部复审。",
        fmt_milli_int(new_ask)
    ));
    p.stage = PitchStage::Pitched;

    Ok(format!(
        "已提交第 {round}/{max_rounds} 轮修正报价 {} Cr ({pitch_id})，等待海军部复审",
        fmt_milli_int(new_ask)
    ))
}

/// Atomically fund `AccountId::Polity -> AccountId::Escrow` (`Advance` 35% + `Progress` 35% + `Retention` 30%),
/// release `Advance` to `Corp`, and launch the physical prototype drydock job!
fn approve_and_fund_prototype(
    world: &mut WorldV2,
    pitch_id: &str,
    agreed_price: Milli,
    cost_overrun_share_bp: u16,
    decision_note: String,
) -> Result<String, CoreError> {
    let proposal = world
        .contracts
        .pitch_book
        .proposals
        .get(pitch_id)
        .cloned()
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到推销案: {pitch_id}")))?;

    let scale = proposal.hull_class.yard_scale();
    let (berths, busy) = world
        .corps
        .get(&proposal.corp_id)
        .map(|c| {
            let b = c.assembly_yards.get(&scale).map(|y| y.berths).unwrap_or(0);
            let u = c
                .shipyard_jobs
                .iter()
                .filter(|j| !j.is_in_layup_mooring() && j.yard_scale.unwrap_or(scale) == scale)
                .count() as u32;
            (b, u)
        })
        .ok_or_else(|| CoreError::InvalidAction("找不到承建船厂".into()))?;

    if berths == 0 {
        return Err(CoreError::InvalidAction(format!(
            "承建船厂尚未建成「{}」（0 泊位），请先扩建对应规模船坞",
            scale.label_zh()
        )));
    }
    if busy >= berths {
        return Err(CoreError::InvalidAction(format!(
            "承建船厂「{}」当前泊位已满 ({busy}/{berths})，请待现有船台空出后再批立项",
            scale.label_zh()
        )));
    }

    let buyer_acc = AccountId::Polity(proposal.target_polity_id.clone());
    let have_bal = world.ledger.balance(&buyer_acc);
    if have_bal < agreed_price {
        return Err(CoreError::InvalidAction(format!(
            "国库余额不足：原型舰托管需 {} Cr，当前国库仅 {} Cr",
            fmt_milli_int(agreed_price),
            fmt_milli_int(have_bal)
        )));
    }

    let advance_tranche_bp = world
        .data()
        .i64_at(
            "/shipbuilding/pitch_and_admiralty/escrow_and_sea_trial/proto_advance_tranche_bp",
            3_500,
        )
        .clamp(0, 10_000);
    let progress_tranche_bp = world
        .data()
        .i64_at(
            "/shipbuilding/pitch_and_admiralty/escrow_and_sea_trial/proto_progress_tranche_bp",
            3_500,
        )
        .clamp(0, 10_000 - advance_tranche_bp);
    let synthetic_fab_cash_cap_bp = world.data().i64_at(
        "/shipbuilding/pitch_and_admiralty/escrow_and_sea_trial/synthetic_fab_cash_cap_bp",
        8_000,
    );
    let synthetic_staging_days = world
        .data()
        .i64_at(
            "/shipbuilding/pitch_and_admiralty/escrow_and_sea_trial/synthetic_staging_days",
            120,
        )
        .max(1) as u64;
    let min_proto_job_labor = world
        .data()
        .u32_at(
            "/shipbuilding/pitch_and_admiralty/escrow_and_sea_trial/min_proto_job_labor",
            16,
        )
        .max(1);
    let min_proto_ws_task_labor = world
        .data()
        .u32_at(
            "/shipbuilding/pitch_and_admiralty/escrow_and_sea_trial/min_proto_ws_task_labor",
            4,
        )
        .max(1);

    let advance_amt = agreed_price.mul_bp_floor(advance_tranche_bp);

    // Pre-check supply chain feasibility BEFORE `world.clone()` when planetary firms exist
    // so temporary material/freight shortages fail fast without cloning the entire WorldV2!
    let any_firms_pre = world
        .galaxy
        .planets
        .values()
        .any(|p| !p.dev.firms.is_empty());
    if any_firms_pre
        && world
            .corps
            .get(&proposal.corp_id)
            .is_some_and(|c| c.blueprints.contains_key(&proposal.blueprint_id))
    {
        let pre_q = corp_industry::quote_with_advance(
            world,
            &proposal.corp_id,
            &proposal.blueprint_id,
            None,
            Some("pitch_prototype"),
            JitProcurementChannel::AutoCheapest,
            advance_amt,
        );
        if !(pre_q.valid || pre_q.can_stage) {
            return Err(CoreError::InvalidAction(format!(
                "无法开造「{}」：{}",
                proposal.blueprint_name,
                pre_q.errors.join("；")
            )));
        }
    }

    // Execute atomically on a cloned scratch state so any downstream build error rolls back 100%!
    let mut next = world.clone();
    let contract_id = next.ids.alloc("pprog");
    let corp_acc = AccountId::Corp(proposal.corp_id.clone());
    let progress_amt = agreed_price.mul_bp_floor(progress_tranche_bp);
    let retention_amt = agreed_price - advance_amt - progress_amt;

    let esc_adv = AccountId::Escrow {
        contract_id: contract_id.clone(),
        sub: EscrowSubAccount::Advance,
    };
    let esc_prog = AccountId::Escrow {
        contract_id: contract_id.clone(),
        sub: EscrowSubAccount::Progress,
    };
    let esc_ret = AccountId::Escrow {
        contract_id: contract_id.clone(),
        sub: EscrowSubAccount::Retention,
    };

    // 1. Fund all 3 milestone tranches `AccountId::Polity -> AccountId::Escrow`
    next.ledger.transfer(
        buyer_acc.clone(),
        esc_adv.clone(),
        advance_amt,
        format!("原型立项 {contract_id} 开工备料托管款 (35%)"),
        None,
    )?;
    next.ledger.transfer(
        buyer_acc.clone(),
        esc_prog,
        progress_amt,
        format!("原型立项 {contract_id} 船台合拢里程碑托管款 (35%)"),
        None,
    )?;
    next.ledger.transfer(
        buyer_acc,
        esc_ret,
        retention_amt,
        format!("原型立项 {contract_id} 海试校准尾款托管款 (30%)"),
        None,
    )?;
    if let Some(pol) = next.polities.get_mut(&proposal.target_polity_id) {
        pol.last_monthly_expense += agreed_price;
    }

    // 2. Release Advance tranche (`Escrow::Advance -> Corp`) & close `Escrow::Advance` (I4!)
    next.ledger.transfer(
        esc_adv.clone(),
        corp_acc.clone(),
        advance_amt,
        format!("原型立项 {contract_id} 拨付首期备料款"),
        None,
    )?;
    next.ledger.close_account(&esc_adv)?;
    if let Some(corp) = next.corps.get_mut(&proposal.corp_id) {
        corp.monthly_revenue_acc += advance_amt;
        corp.monthly_state_rev_acc += advance_amt;
        // Ensure frozen blueprint is registered if Corp modified/deleted original
        corp.blueprints
            .entry(proposal.blueprint_id.clone())
            .or_insert_with(|| proposal.frozen_blueprint.clone());
    }

    // 3. Launch physical prototype drydock job (real JIT supply chain + 7 workshops, with safe
    //    synthetic-fixture fallback only when market has zero firms & zero stock and zero embargoes).
    let proto_custom_name = format!("{}·原型验证一号舰", proposal.blueprint_name);
    let jobs_before: BTreeSet<String> = next.corps[&proposal.corp_id]
        .shipyard_jobs
        .iter()
        .map(|j| j.id.clone())
        .collect();

    let proto_bare_hull_pct = next
        .data()
        .shipbuilding_formulas
        .bare_hull_outfitting
        .prototype_bare_hull_labor_pct
        .max(1);
    let prototype_job_id = match corp_industry::start_ship_build_v2(
        &mut next,
        &proposal.corp_id,
        &proposal.blueprint_id,
        None,
        None,
        None,
        Some("pitch_prototype"),
        Some(&proto_custom_name),
        Some(JitProcurementChannel::AutoCheapest),
        None,
        None,
    ) {
        Ok(_) => {
            let new_jid = next.corps[&proposal.corp_id]
                .shipyard_jobs
                .iter()
                .find(|j| !jobs_before.contains(&j.id))
                .map(|j| j.id.clone())
                .ok_or_else(|| CoreError::InvalidAction("原型舰船台任务创建异常".into()))?;
            if let Some(corp) = next.corps.get_mut(&proposal.corp_id) {
                if let Some(job) = corp.shipyard_jobs.iter_mut().find(|j| j.id == new_jid) {
                    let already_proto_scaled = job.is_prototype_trial;
                    job.deployment_mode = "pitch_prototype".into();
                    job.is_prototype_trial = true;
                    if !already_proto_scaled {
                        job.total_labor = ((job.total_labor as u64 * proto_bare_hull_pct) / 100)
                            .max(min_proto_job_labor as u64)
                            as u32;
                    }
                }
                for task in &mut corp.workshop_tasks {
                    if task.ship_job_id == new_jid {
                        task.total_labor = ((task.total_labor as u64 * proto_bare_hull_pct) / 100)
                            .max(min_proto_ws_task_labor as u64)
                            as u32;
                    }
                }
            }
            new_jid
        }
        Err(err) => {
            // Check if blocked by embargo or HQ blockade — never bypass real constraints!
            let q = corp_industry::quote_ship_build_jit(
                &next,
                &proposal.corp_id,
                &proposal.blueprint_id,
                None,
                Some("pitch_prototype"),
                JitProcurementChannel::AutoCheapest,
            );
            let has_embargo_or_blockade =
                q.hq_blockaded || q.material_lines.iter().any(|l| l.embargo_blocked);
            let any_firms = next
                .galaxy
                .planets
                .values()
                .any(|p| !p.dev.firms.is_empty());
            if has_embargo_or_blockade || any_firms {
                return Err(err);
            }
            // Minimal synthetic unit-test fixture without planetary firms/market stock:
            // pay direct fabrication outlay `Corp -> Households` so ledger stays 100% conserved!
            let host_pid = next.corps[&proposal.corp_id].host_polity_id.clone();
            let hq_sys = next.corps[&proposal.corp_id].hq_system_id.clone();
            let fab_outlay = proposal
                .frozen_blueprint
                .specs
                .estimated_cost
                .min(
                    next.ledger
                        .balance(&corp_acc)
                        .mul_bp_floor(synthetic_fab_cash_cap_bp),
                );
            if fab_outlay > Milli::ZERO {
                next.ledger.transfer(
                    corp_acc,
                    AccountId::Households(host_pid),
                    fab_outlay,
                    format!("原型舰 {contract_id} 船台工料直付"),
                    None,
                )?;
            }
            let jid = next.ids.alloc("sjob");
            let time_scale_bp = next.rules_cfg.ship_build_time_scale_bp.clamp(500, 30_000) as u64;
            let raw_labor = ((proposal.frozen_blueprint.specs.labor_hours as u64) * time_scale_bp) / 10_000;
            let total_labor = ((raw_labor * proto_bare_hull_pct) / 100)
                .max(min_proto_job_labor as u64) as u32;
            let now_day = next.clock.day;
            let year = next.clock.year();
            if let Some(c) = next.corps.get_mut(&proposal.corp_id) {
                c.monthly_cogs_acc += fab_outlay;
                c.shipyard_jobs.push(ShipyardJobV2 {
                    materials_prepaid: BTreeMap::new(),
                    spot_replacement: false,
                    materials_ordered: BTreeMap::new(),
                    materials_due: BTreeMap::new(),
                    procurement_channel: JitProcurementChannel::AutoCheapest,
                    staging_deadline_day: now_day + synthetic_staging_days,
                    locked_unused_stock: BTreeMap::new(),
                    failed_suppliers: BTreeMap::new(),
                    id: jid.clone(),
                    blueprint_id: proposal.blueprint_id.clone(),
                    contract_id: None,
                    lot_id: None,
                    house_deal_id: None,
                    deployment_mode: "pitch_prototype".into(),
                    yard_scale: Some(scale),
                    hull_custom_name: Some(proto_custom_name),
                    keel_laid_day: now_day,
                    frozen_origin: Some(ShipOriginV2 {
                        hull_serial: format!("PROTO-{year}-01"),
                        block_label: "Prototype X-1".into(),
                        keel_laid_day: now_day,
                        commissioned_day: 0,
                        yard_scale: scale,
                        installed_components: Vec::new(),
                    }),
                    is_prototype_trial: true,
                    l2_parts_prestocked: 0,
                    total_labor,
                    completed_labor: 0,
                    stage_index: 1,
                    bom_cost_paid: fab_outlay,
                    system_id: hq_sys,
                    frozen_blueprint: Some(proposal.frozen_blueprint.clone()),
                    settlement_mode: crate::v2::types::SettlementMode::LegacyPrepaid,
                    milestone_schedule: None,
                    spec_revision: proposal.frozen_blueprint.specs.spec_revision.max(1),
                    law_epoch: world.law_epoch,
                });
            }
            jid
        }
    };

    let now_day = next.clock.day;
    if let Some(p) = next.contracts.pitch_book.proposals.get_mut(pitch_id) {
        p.agreed_prototype_price = Some(agreed_price);
        p.cost_overrun_share_bp = cost_overrun_share_bp;
        p.prototype_contract_id = Some(contract_id.clone());
        p.prototype_job_id = Some(prototype_job_id.clone());
        p.progress_tranche_released = false;
        p.updated_day = now_day;
        p.admiralty_notes.push(format!("D{now_day} {decision_note}"));
        p.stage = PitchStage::PrototypeApproved {
            contract_id: contract_id.clone(),
            prototype_job_id: prototype_job_id.clone(),
        };
    }

    next.ledger.verify_invariants()?;
    *world = next;

    Ok(format!(
        "原型首舰立项获批 ({pitch_id} -> 合同 {contract_id} / 船台 {prototype_job_id})：皇室注资托管 {} Cr（已拨首期 35% = {} Cr，剩余 65% 留存托管账户）",
        fmt_milli_int(agreed_price),
        fmt_milli_int(advance_amt)
    ))
}

// ============================= Daily Prototype Build, Sea-Trial Reveal & Modernization Refit Tick =============================

#[derive(Clone, Copy)]
struct PitchDailyCfg {
    progress_release_pct: u32,
    min_daily_refit_rate: u32,
    fallback_daily_refit_rate: u32,
    undock_fleet_retreat_bp: u32,
    hull_rel_min_bp: u32,
    hull_rel_max_bp: u32,
    lead_wiring_mass_pct: i64,
}

impl PitchDailyCfg {
    fn from_bundle(
        d: &sc_v2_data::types::CompiledV2Data,
        luts: Option<&sc_v2_data::ops::lut::BakedLutBank>,
    ) -> Self {
        let hull_rel_min_bp = pitch_rule_i64(
            d,
            luts,
            "/pitch_daily/hull_rel_min_bp",
            "/shipbuilding/logistics_and_overhaul/maintenance_settlement/hull_rel_min_bp",
            6_500,
        )
        .max(0) as u32;
        Self {
            progress_release_pct: pitch_rule_i64(
                d,
                luts,
                "/pitch_daily/proto_progress_release_pct",
                "/shipbuilding/pitch_and_admiralty/escrow_and_sea_trial/proto_progress_release_pct",
                50,
            )
            .max(1) as u32,
            min_daily_refit_rate: pitch_rule_i64(
                d,
                luts,
                "/pitch_daily/min_daily_refit_rate",
                "/shipbuilding/pitch_and_admiralty/modernization_and_follow_on/min_daily_refit_rate",
                16,
            )
            .max(1) as u32,
            fallback_daily_refit_rate: pitch_rule_i64(
                d,
                luts,
                "/pitch_daily/fallback_daily_refit_rate",
                "/shipbuilding/pitch_and_admiralty/modernization_and_follow_on/fallback_daily_refit_rate",
                20,
            )
            .max(1) as u32,
            undock_fleet_retreat_bp: pitch_rule_i64(
                d,
                luts,
                "/pitch_daily/undock_fleet_retreat_bp",
                "/shipbuilding/pitch_and_admiralty/modernization_and_follow_on/undock_fleet_retreat_bp",
                3_500,
            )
            .clamp(0, 10_000) as u32,
            hull_rel_min_bp,
            hull_rel_max_bp: pitch_rule_i64(
                d,
                luts,
                "/pitch_daily/hull_rel_max_bp",
                "/shipbuilding/logistics_and_overhaul/maintenance_settlement/hull_rel_max_bp",
                9_920,
            )
            .max(hull_rel_min_bp as i64) as u32,
            lead_wiring_mass_pct: pitch_rule_i64(
                d,
                luts,
                "/pitch_daily/lead_ship_test_wiring_mass_pct",
                "/shipbuilding/shipbuilding_formulas/bare_hull_outfitting/lead_ship_test_wiring_mass_pct",
                104,
            )
            .max(1),
        }
    }

    #[inline]
    fn from_world(w: &WorldV2) -> Self {
        use crate::v2::policy_host::DerivedRules;
        thread_local! {
            static LAST: std::cell::RefCell<Option<DerivedRules<PitchDailyCfg>>> =
                const { std::cell::RefCell::new(None) };
        }
        *LAST.with(|cached| DerivedRules::load(cached, w, Self::from_bundle))
    }
}

/// Advance prototype milestone escrow releases, intercept completed prototype builds for
/// deterministic Sea-Trial Calibration (`【海试揭晓】`), and advance fleet modernization refits.
/// Runs immediately BEFORE `corp_industry::step_corp_industry_day` inside `step_day_v2`.
pub fn step_ship_pitch_day(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    let active_pitch_ids: Vec<String> = world
        .contracts
        .pitch_book
        .proposals
        .iter()
        .filter_map(|(pid, p)| {
            matches!(p.stage, PitchStage::PrototypeApproved { .. }).then(|| pid.clone())
        })
        .collect();
    let has_refits = !world.contracts.pitch_book.refit_jobs.is_empty();
    let has_bare_hull_outfits = !world
        .contracts
        .pitch_book
        .bare_hull_outfitting_jobs
        .is_empty();
    if active_pitch_ids.is_empty() && !has_refits && !has_bare_hull_outfits {
        return Ok(Vec::new());
    }

    let rules_data = world.data_arc();
    let rules_luts = world.runtime_luts.clone();
    let cfg = PitchDailyCfg::from_world(world);
    let progress_release_pct = cfg.progress_release_pct;
    let min_daily_refit_rate = cfg.min_daily_refit_rate;
    let fallback_daily_refit_rate = cfg.fallback_daily_refit_rate;
    let undock_fleet_retreat_bp = cfg.undock_fleet_retreat_bp;
    let hull_rel_min_bp = cfg.hull_rel_min_bp;
    let hull_rel_max_bp = cfg.hull_rel_max_bp;
    let lead_wiring_mass_pct = cfg.lead_wiring_mass_pct;
    let mut notes = Vec::new();

    // 1. Check active PrototypeApproved builds for Progress release & 100% Sea-Trial launch!
    // Read proposal and shipyard job strictly by reference on normal build days (ZERO `ShipyardJobV2::clone`
    // or `ShipPitchProposal::clone`), cloning `job` ONLY on the exact day completion triggers sea-trial launch.
    for pid in active_pitch_ids {
        enum PitchDayAction {
            None,
            ProgressOnly {
                contract_id: String,
                corp_id: String,
                blueprint_name: String,
            },
            Complete {
                need_progress_release: bool,
                contract_id: String,
                corp_id: String,
                blueprint_name: String,
                job: ShipyardJobV2,
            },
        }

        let action = {
            let Some(proposal) = world.contracts.pitch_book.proposals.get(&pid) else {
                continue;
            };
            let PitchStage::PrototypeApproved {
                ref contract_id,
                ref prototype_job_id,
            } = proposal.stage
            else {
                continue;
            };
            let Some(corp) = world.corps.get(&proposal.corp_id) else {
                continue;
            };
            let Some(job) = corp
                .shipyard_jobs
                .iter()
                .find(|j| &j.id == prototype_job_id)
            else {
                continue;
            };

            let pct =
                ((job.completed_labor as u128 * 100) / (job.total_labor.max(1) as u128)) as u32;
            let need_progress_release =
                pct >= progress_release_pct && !proposal.progress_tranche_released;

            let can_finish_today = if job.materials_due.is_empty()
                && !corp
                    .workshop_tasks
                    .iter()
                    .any(|t| &t.ship_job_id == prototype_job_id)
            {
                let wf = corp_industry::compute_corp_workforce_efficiency_bp(world, corp);
                let scale = job
                    .yard_scale
                    .unwrap_or_else(|| proposal.hull_class.yard_scale());
                let daily_rate =
                    crate::v2::corp_industry::yard_effective_daily_labor_with_bundle(
                        &rules_data,
                        rules_luts.as_deref(),
                        corp,
                        scale,
                        wf,
                    );
                job.completed_labor.saturating_add(daily_rate) >= job.total_labor
            } else {
                false
            };

            if can_finish_today {
                PitchDayAction::Complete {
                    need_progress_release,
                    contract_id: contract_id.clone(),
                    corp_id: proposal.corp_id.clone(),
                    blueprint_name: proposal.blueprint_name.clone(),
                    job: job.clone(),
                }
            } else if need_progress_release {
                PitchDayAction::ProgressOnly {
                    contract_id: contract_id.clone(),
                    corp_id: proposal.corp_id.clone(),
                    blueprint_name: proposal.blueprint_name.clone(),
                }
            } else {
                PitchDayAction::None
            }
        };

        match action {
            PitchDayAction::None => {}
            PitchDayAction::ProgressOnly {
                contract_id,
                corp_id,
                blueprint_name,
            } => {
                release_prototype_progress_escrow(world, &pid, &contract_id, &corp_id)?;
                notes.push(format!(
                    "原型舰「{}」船台合拢过半，托管账户释放中期进度款 (35%)",
                    blueprint_name
                ));
            }
            PitchDayAction::Complete {
                need_progress_release,
                contract_id,
                corp_id,
                blueprint_name,
                job,
            } => {
                if need_progress_release {
                    release_prototype_progress_escrow(world, &pid, &contract_id, &corp_id)?;
                    notes.push(format!(
                        "原型舰「{}」船台合拢过半，托管账户释放中期进度款 (35%)",
                        blueprint_name
                    ));
                }
                if !world.contracts.pitch_book.proposals[&pid].progress_tranche_released {
                    release_prototype_progress_escrow(world, &pid, &contract_id, &corp_id)?;
                }
                let sea_note = complete_prototype_build_and_run_sea_trial(world, &pid, &job)?;
                notes.push(sea_note);
            }
        }
    }

    // 2. Advance active Fleet Modernization Refit jobs:
    //    First recall transit back to shipyard HQ -> then drydock detention labor -> then undock with
    //    inherited veteran reliability & surgically swapped parts!
    let refit_ids: Vec<String> = world.contracts.pitch_book.refit_jobs.keys().cloned().collect();
    let mut completed_refits: Vec<ModernizationRefitJob> = Vec::new();
    for rid in refit_ids {
        enum RefitStep {
            RecallTransit {
                next_days: u32,
                arrived_ship_and_sys: Option<(String, String)>,
            },
            DrydockWork {
                daily_rate: u32,
            },
        }
        let step = {
            let Some(rjob) = world.contracts.pitch_book.refit_jobs.get(&rid) else {
                continue;
            };
            if rjob.recall_transit_days_remaining > 0 {
                let next_days = rjob.recall_transit_days_remaining.saturating_sub(1);
                let arrived_ship_and_sys = (next_days == 0 && !rjob.shipyard_system_id.is_empty())
                    .then(|| (rjob.ship_id.clone(), rjob.shipyard_system_id.clone()));
                RefitStep::RecallTransit {
                    next_days,
                    arrived_ship_and_sys,
                }
            } else {
                let daily_rate = world
                    .corps
                    .get(&rjob.corp_id)
                    .map(|c| {
                        let wf = corp_industry::compute_corp_workforce_efficiency_bp(world, c);
                        crate::v2::corp_industry::yard_effective_daily_labor_with_bundle(
                            &rules_data,
                            rules_luts.as_deref(),
                            c,
                            rjob.yard_scale,
                            wf,
                        )
                        .max(min_daily_refit_rate)
                    })
                    .unwrap_or(fallback_daily_refit_rate);
                RefitStep::DrydockWork { daily_rate }
            }
        };

        match step {
            RefitStep::RecallTransit {
                next_days,
                arrived_ship_and_sys,
            } => {
                if let Some(rm) = world.contracts.pitch_book.refit_jobs.get_mut(&rid) {
                    rm.recall_transit_days_remaining = next_days;
                }
                if let Some((ship_id, shipyard_sys)) = arrived_ship_and_sys {
                    if let Some(sh) = world.assets.ships.get_mut(&ship_id) {
                        sh.location = LocationId::System(shipyard_sys);
                    }
                }
            }
            RefitStep::DrydockWork { daily_rate } => {
                if let Some(rm) = world.contracts.pitch_book.refit_jobs.get_mut(&rid) {
                    rm.completed_labor = (rm.completed_labor + daily_rate).min(rm.total_labor);
                    if rm.completed_labor >= rm.total_labor {
                        completed_refits.push(rm.clone());
                    }
                }
            }
        }
    }

    for rjob in completed_refits {
        world.contracts.pitch_book.refit_jobs.remove(&rjob.id);
        let esc_ret = AccountId::Escrow {
            contract_id: rjob.contract_id.clone(),
            sub: EscrowSubAccount::Retention,
        };
        let rem_bal = world.ledger.balance(&esc_ret);
        if rem_bal > Milli::ZERO {
            world.ledger.transfer(
                esc_ret.clone(),
                AccountId::Corp(rjob.corp_id.clone()),
                rem_bal,
                format!("现代化改装 {} 竣工验收尾款", rjob.contract_id),
                None,
            )?;
            if let Some(c) = world.corps.get_mut(&rjob.corp_id) {
                c.monthly_revenue_acc += rem_bal;
                c.monthly_state_rev_acc += rem_bal;
                c.total_deliveries += 1;
            }
        }
        if world.ledger.balances.contains_key(&esc_ret) {
            world.ledger.close_account(&esc_ret)?;
        }

        let target_bp_pair = world
            .corps
            .get(&rjob.corp_id)
            .and_then(|c| c.blueprints.get(&rjob.target_blueprint_id))
            .map(|bp| (bp.block_layout.clone(), bp.block_eval.clone()));
        let undock_sys = if !rjob.shipyard_system_id.is_empty() {
            rjob.shipyard_system_id.clone()
        } else {
            world
                .polities
                .get(&rjob.polity_id)
                .map(|p| p.capital_system_id.clone())
                .unwrap_or_default()
        };

        let final_rel_bp = rjob
            .certified_specs
            .reliability_bp
            .max(rjob.inherited_reliability_bp)
            .clamp(hull_rel_min_bp, hull_rel_max_bp);

        if let Some(sh) = world.assets.ships.get_mut(&rjob.ship_id) {
            sh.blueprint_id = rjob.target_blueprint_id.clone();
            let mut upgraded_specs = rjob.certified_specs.clone();
            // Inherit service-proven veteran hull reliability (strictly superior to a brand-new green hull!)
            upgraded_specs.reliability_bp = final_rel_bp;
            sh.specs = upgraded_specs;
            sh.hp_milli = rjob.certified_specs.max_hp_milli;
            sh.remaining_dv_milli = rjob.certified_specs.delta_v_milli;
            sh.damage_remainder = 0;
            // Preserve hull service lineage (`age_months` records seasoned hull service history!)
            if !undock_sys.is_empty() {
                sh.location = LocationId::System(undock_sys.clone());
            }
            if let Some(ref mut orig) = sh.origin {
                orig.block_label = format!("{}·跨代改装", rjob.target_blueprint_name);
            }
            // Preserve immutable Layer-1 `HullShell` skeleton when upgrading a LEGO hull of matching chassis!
            if let Some((Some(new_layout), target_eval_opt)) = target_bp_pair {
                let final_layout = if let Some(existing_layout) =
                    world.assets.ship_block_layouts.get(&rjob.ship_id).cloned()
                {
                    if existing_layout.chassis == new_layout.chassis {
                        let mut merged_layout = existing_layout;
                        for blk in &mut merged_layout.blocks {
                            if let Some(t_blk) = new_layout
                                .blocks
                                .iter()
                                .find(|nb| nb.anchor_cell == blk.anchor_cell)
                            {
                                if let Some(fo) = t_blk.fitout {
                                    if fo.is_compatible_with_data(&rules_data, blk.shell) {
                                        blk.fitout = Some(fo);
                                    }
                                }
                            }
                        }
                        merged_layout
                    } else {
                        new_layout.clone()
                    }
                } else {
                    new_layout.clone()
                };
                let final_eval = if final_layout == new_layout {
                    target_eval_opt.unwrap_or_else(|| {
                        crate::v2::ship_blocks::evaluate_macro_block_layout_with_data(
                            &rules_data,
                            world.corps.get(&rjob.corp_id),
                            &final_layout,
                        )
                    })
                } else {
                    crate::v2::ship_blocks::evaluate_macro_block_layout_with_data(
                        &rules_data,
                        world.corps.get(&rjob.corp_id),
                        &final_layout,
                    )
                };
                if let Some(ref luts_arc) = rules_luts {
                    if world.assets.ship_deck_states.contains_key(&rjob.ship_id) {
                        let cohorts_snap = world
                            .assets
                            .ship_cohorts
                            .get(&rjob.ship_id)
                            .cloned()
                            .unwrap_or_default();
                        let deck_ord = pitch_rule_i64(
                            world.data(),
                            Some(luts_arc),
                            "/industry_daily/deck_init_default_integrity_bp",
                            "/shipbuilding/workshops_and_yards/staging_and_salvage/deck_init_default_integrity_bp",
                            10_000,
                        );
                        let deck_l = crate::v2::ship::deck_layout_from_legacy_with_data(
                            &rules_data,
                            &final_layout,
                        );
                        let rt = crate::v2::ship::init_ship_deck_runtime_state_with_data(
                            &rules_data,
                            luts_arc,
                            deck_l,
                            deck_ord,
                            &cohorts_snap,
                        );
                        world
                            .assets
                            .ship_deck_states
                            .insert(rjob.ship_id.clone(), rt);
                    }
                }
                world
                    .assets
                    .ship_block_layouts
                    .insert(rjob.ship_id.clone(), final_layout);
                world
                    .assets
                    .ship_block_evals
                    .insert(rjob.ship_id.clone(), final_eval);
                world.assets.ship_fitouts.remove(&rjob.ship_id);
            }
        }

        // Surgically preserve unchanged veteran parts' operating months/reliability while retiring replaced old parts!
        crate::v2::corp_logistics::apply_surgical_modernization_refit_parts(
            world,
            &rjob.ship_id,
            &rjob.corp_id,
            final_rel_bp,
        );

        // Undock ship cleanly back into its original fleet (for FullDrydockOverhaul; RollingZoneExterior
        // stayed live in its garrison fleet the whole time so only reattach if detached!).
        if world
            .assets
            .ships
            .get(&rjob.ship_id)
            .is_some_and(|s| s.fleet_id.is_none())
        {
            let reattach_fid: Option<String> = world.polities.get(&rjob.polity_id).and_then(|pol| {
                if let Some(ref prev_fid) = rjob.previous_fleet_id {
                    if pol
                        .fleets
                        .get(prev_fid)
                        .is_some_and(|f| f.owner_house.is_none() && f.system_id == undock_sys)
                    {
                        return Some(prev_fid.clone());
                    }
                }
                pol.fleets
                    .values()
                    .find(|f| f.owner_house.is_none() && f.system_id == undock_sys)
                    .map(|f| f.id.clone())
            });
            let target_fid = match reattach_fid {
                Some(fid) => fid,
                None => {
                    let fid = world.ids.alloc("flt");
                    if let Some(pol) = world.polities.get_mut(&rjob.polity_id) {
                        pol.fleets.insert(
                            fid.clone(),
                            crate::v2::types::FleetV2 {
                                id: fid.clone(),
                                name: format!("改装出坞编队·{}", rjob.ship_name),
                                owner_polity: rjob.polity_id.clone(),
                                owner_house: None,
                                system_id: undock_sys.clone(),
                                route: Vec::new(),
                                travel_days_left: 0,
                                ship_ids: Vec::new(),
                                doctrine: crate::v2::types::FleetDoctrine::BattleLine,
                                retreat_threshold_bp: undock_fleet_retreat_bp,
                            },
                        );
                    }
                    fid
                }
            };
            if let Some(sh) = world.assets.ships.get_mut(&rjob.ship_id) {
                sh.fleet_id = Some(target_fid.clone());
            }
            if let Some(pol) = world.polities.get_mut(&rjob.polity_id) {
                if let Some(flt) = pol.fleets.get_mut(&target_fid) {
                    if !flt.ship_ids.contains(&rjob.ship_id) {
                        flt.ship_ids.push(rjob.ship_id.clone());
                    }
                }
            }
        }

        notes.push(format!(
            "【{}完工】现役舰「{}」完成「{}」换装（老船继承可靠性 {}.{}% · 自动折价回收旧件 {} Cr）！",
            rjob.execution_style.label_zh(),
            rjob.ship_name,
            rjob.target_blueprint_name,
            final_rel_bp / 100,
            (final_rel_bp % 100) / 10,
            fmt_milli_int(rjob.quote_breakdown.old_parts_salvage_credit),
        ));
    }

    // 3. Advance active Bare-Hull Core -> Official Lead Warship in-place outfitting jobs (`+45%` final outfitting)!
    let outfit_ids: Vec<String> = world
        .contracts
        .pitch_book
        .bare_hull_outfitting_jobs
        .keys()
        .cloned()
        .collect();
    let mut completed_outfits: Vec<BareHullOutfittingJob> = Vec::new();
    for oid in outfit_ids {
        let Some(ojob) = world
            .contracts
            .pitch_book
            .bare_hull_outfitting_jobs
            .get(&oid)
            .cloned()
        else {
            continue;
        };
        let daily_rate = world
            .corps
            .get(&ojob.corp_id)
            .map(|c| {
                let wf = corp_industry::compute_corp_workforce_efficiency_bp(world, c);
                crate::v2::corp_industry::yard_effective_daily_labor_with_bundle(&rules_data, rules_luts.as_deref(), c, ojob.yard_scale, wf)
                    .max(min_daily_refit_rate)
            })
            .unwrap_or(fallback_daily_refit_rate);
        if let Some(om) = world
            .contracts
            .pitch_book
            .bare_hull_outfitting_jobs
            .get_mut(&oid)
        {
            om.completed_labor = (om.completed_labor + daily_rate).min(om.total_labor);
            if om.completed_labor >= om.total_labor {
                completed_outfits.push(om.clone());
            }
        }
    }

    for ojob in completed_outfits {
        world
            .contracts
            .pitch_book
            .bare_hull_outfitting_jobs
            .remove(&ojob.id);
        world
            .contracts
            .pitch_book
            .lead_ship_refurbished_ids
            .insert(ojob.ship_id.clone());
        let _ = lead_wiring_mass_pct;
        let lead_specs = ojob.target_specs.clone();
        if let Some(sh) = world.assets.ships.get_mut(&ojob.ship_id) {
            if let Some(ref mut orig) = sh.origin {
                orig.block_label = if let Some(ref dir) = ojob.revision_directive {
                    format!("Lead Ship·舾装转正({dir})")
                } else {
                    "Lead Ship·毛坯舾装转正首舰".into()
                };
            }
            sh.name = format!("{}·首舰(转正)", ojob.blueprint_name);
        }
        let cert_note = certify_block_i_and_dispatch_orders_ex(
            world,
            &ojob.pitch_id,
            &ojob.contract_id,
            &ojob.ship_id,
            &lead_specs,
            ojob.settled_total_price,
            ojob.follow_on_price_scale_bp,
            ojob.truncate_follow_on,
        )?;
        notes.push(format!(
            "【毛坯首舰原地舾装转正完工】「{}」补装装甲、全套武器与舱室后正式转正入列帝国主力舰队（{}）！",
            ojob.blueprint_name, cert_note
        ));
    }

    Ok(notes)
}

fn mature_blueprint_components_from_sea_trial(
    world: &mut WorldV2,
    corp_id: &str,
    blueprint_id: &str,
    frozen_bp: &BlueprintV2,
    ship_id_opt: Option<&str>,
) {
    let mut part_bom: BTreeMap<String, u32> = BTreeMap::new();
    for (cid, &q) in &frozen_bp.specs.part_bom {
        if q > 0 {
            part_bom.insert(cid.clone(), q);
        }
    }
    if let Some(corp) = world.corps.get(corp_id) {
        if let Some(bp) = corp.blueprints.get(blueprint_id) {
            for (cid, &q) in &bp.specs.part_bom {
                if q > 0 {
                    part_bom.entry(cid.clone()).or_insert(q);
                }
            }
        }
    }
    if part_bom.is_empty() {
        let defaults: Vec<String> = world
            .data()
            .section("/shipbuilding/pitch_and_admiralty/escrow_and_sea_trial/default_trial_part_ids")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|x| x.as_str().map(ToString::to_string))
                    .collect()
            })
            .unwrap_or_default();
        for def_id in defaults {
            part_bom.insert(def_id, 1);
        }
    }

    let trial_bench = world.data().u32_at(
        "/shipbuilding/pitch_and_admiralty/escrow_and_sea_trial/trial_bench_cycles",
        2,
    );
    let trial_sea = world.data().u32_at(
        "/shipbuilding/pitch_and_admiralty/escrow_and_sea_trial/trial_sea_cycles",
        1,
    );
    let trial_months = world.data().u32_at(
        "/shipbuilding/pitch_and_admiralty/escrow_and_sea_trial/trial_part_months",
        14,
    );
    let fallback_rel = world.data().u32_at(
        "/shipbuilding/pitch_and_admiralty/escrow_and_sea_trial/fallback_comp_rel_bp",
        8_800,
    );
    let min_matured_rel = world.data().u32_at(
        "/shipbuilding/pitch_and_admiralty/escrow_and_sea_trial/min_matured_bp_rel_bp",
        5_000,
    );
    let max_matured_rel = world
        .data()
        .u32_at(
            "/shipbuilding/pitch_and_admiralty/escrow_and_sea_trial/max_matured_bp_rel_bp",
            9_920,
        )
        .max(min_matured_rel);

    let mut rel_num: u128 = 0;
    let mut rel_den: u128 = 0;
    let data = world.data_arc();
    let luts = world.runtime_luts.clone().expect("bound trial runtime");
    if let Some(corp) = world.corps.get_mut(corp_id) {
        for (comp_id, &qty) in &part_bom {
            let matured = corp_science::record_component_operating_telemetry_with_bundle(
                &mut corp.science,
                &data,
                &luts,
                comp_id,
                trial_bench,
                trial_sea,
                u64::from(trial_months),
            );
            let r = matured.unwrap_or_else(|| {
                corp.science
                    .components
                    .get(comp_id)
                    .map(|c| {
                        c.measured_specs
                            .as_ref()
                            .unwrap_or(&c.predicted_specs)
                            .reliability_bp
                    })
                    .unwrap_or(fallback_rel)
            });
            let q = qty.max(1) as u128;
            rel_num += (r as u128) * q;
            rel_den += q;
        }
        if rel_den > 0 {
            let avg_rel = ((rel_num / rel_den) as u32).clamp(min_matured_rel, max_matured_rel);
            if let Some(bp) = corp.blueprints.get_mut(blueprint_id) {
                bp.specs.reliability_bp = bp.specs.reliability_bp.max(avg_rel);
            }
        }
    }

    if let Some(sid) = ship_id_opt {
        if world.assets.ships.contains_key(sid) {
            crate::v2::corp_logistics::register_or_refresh_ship_maintenance_ledger(
                world, sid, corp_id,
            );
        }
    }
}

fn release_prototype_progress_escrow(
    world: &mut WorldV2,
    pitch_id: &str,
    contract_id: &str,
    corp_id: &str,
) -> Result<(), CoreError> {
    let esc_prog = AccountId::Escrow {
        contract_id: contract_id.to_string(),
        sub: EscrowSubAccount::Progress,
    };
    let bal = world.ledger.balance(&esc_prog);
    if bal > Milli::ZERO {
        world.ledger.transfer(
            esc_prog.clone(),
            AccountId::Corp(corp_id.to_string()),
            bal,
            format!("原型立项 {contract_id} 50% 合拢进度款释放"),
            None,
        )?;
        if let Some(corp) = world.corps.get_mut(corp_id) {
            corp.monthly_revenue_acc += bal;
            corp.monthly_state_rev_acc += bal;
        }
    }
    if world.ledger.balances.contains_key(&esc_prog) {
        world.ledger.close_account(&esc_prog)?;
    }
    if let Some(p) = world.contracts.pitch_book.proposals.get_mut(pitch_id) {
        p.progress_tranche_released = true;
    }
    Ok(())
}

/// Complete physical prototype drydock assembly, register the real `ShipInstance` asset,
/// and run anti-reroll `evaluate_prototype_sea_trial` (`Master Spec §4.1`).
fn complete_prototype_build_and_run_sea_trial(
    world: &mut WorldV2,
    pitch_id: &str,
    job: &ShipyardJobV2,
) -> Result<String, CoreError> {
    let now_day = world.clock.day;
    let proposal = world.contracts.pitch_book.proposals[pitch_id].clone();

    // Remove completed prototype job from drydock slipway & record physics-law sea-trial feedback
    let hull_serial_index = if let Some(corp) = world.corps.get_mut(&proposal.corp_id) {
        corp.shipyard_jobs.retain(|j| j.id != job.id);
        corp.workshop_tasks.retain(|t| t.ship_job_id != job.id);
        let serial = if let Some(bp) = corp.blueprints.get_mut(&proposal.blueprint_id) {
            bp.prototype_tested = true;
            bp.built_count += 1;
            bp.built_count
        } else {
            1
        };
        serial
    } else {
        1
    };
    let _ = corp_science::record_whole_ship_sea_trial_feedback_world(
        world,
        &proposal.corp_id,
        &proposal.frozen_blueprint,
    );

    // Derive deterministic anti-reroll hidden physical coupling bias + hull-serial tolerance!
    let bias = derive_hidden_coupling_bias_with_data(
        world.data(),
        &world.rng_secret,
        world.corps.get(&proposal.corp_id),
        &proposal.frozen_blueprint,
    );
    let serial_tol_bp = derive_hull_serial_tolerance_bp_with_data(
        world.data(),
        &world.rng_secret,
        bias.lineage_hash,
        hull_serial_index,
    );

    let outcome_ctx = serde_json::json!({
        "bias_fire_bp": bias.delta_fire_bp,
        "bias_dv_bp": bias.delta_dv_bp,
        "bias_armor_bp": bias.delta_armor_bp,
        "bias_cost_bp": bias.delta_cost_bp,
        "serial_tolerance_bp": serial_tol_bp,
        "power_draw_milli": proposal.predicted_specs.power_draw_milli,
        "power_gen_milli": proposal.predicted_specs.power_gen_milli,
        "heat_gen_milli": proposal.predicted_specs.heat_gen_milli,
        "heat_diss_milli": proposal.predicted_specs.heat_diss_milli,
    });
    let outcome_res = if crate::v2::policy_host::is_in_daily_sim_phase() {
        evaluate_sea_trial_outcome_baked(
            world.data(),
            active_pitch_luts(world),
            &outcome_ctx,
        )
    } else {
        crate::v2::policy_host::eval_world_lua_policy(
            world,
            "shipbuilding/admiralty_pitch.lua",
            "evaluate_sea_trial_outcome",
            &outcome_ctx,
        )?
    };
    let fire_delta_bp = outcome_res
        .get("fire_delta_bp")
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    let dv_delta_bp = outcome_res
        .get("dv_delta_bp")
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    let armor_delta_bp = outcome_res
        .get("armor_delta_bp")
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    let real_cost_delta_bp = outcome_res
        .get("real_cost_delta_bp")
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    let accel_delta_bp = outcome_res
        .get("accel_delta_bp")
        .and_then(|v| v.as_i64())
        .unwrap_or(dv_delta_bp / 2);
    let composite_perf_delta_bp = outcome_res
        .get("composite_perf_delta_bp")
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    let outcome = match outcome_res
        .get("outcome")
        .and_then(|v| v.as_str())
        .unwrap_or("on_target_or_exceeded")
    {
        "safety_redline_failed" => SeaTrialOutcome::SafetyRedlineFailed,
        "minor_shortfall" => SeaTrialOutcome::MinorShortfall,
        _ => SeaTrialOutcome::OnTargetOrExceeded,
    };

    let mut measured = proposal.predicted_specs.clone();
    measured.firepower_milli = scale_i64_bp(measured.firepower_milli, 10_000 + fire_delta_bp);
    measured.kinetic_firepower_milli =
        scale_i64_bp(measured.kinetic_firepower_milli, 10_000 + fire_delta_bp);
    measured.thermal_firepower_milli =
        scale_i64_bp(measured.thermal_firepower_milli, 10_000 + fire_delta_bp);
    measured.missile_firepower_milli =
        scale_i64_bp(measured.missile_firepower_milli, 10_000 + fire_delta_bp);
    measured.delta_v_milli = scale_i64_bp(measured.delta_v_milli, 10_000 + dv_delta_bp);
    measured.accel_milli = scale_i64_bp(measured.accel_milli, 10_000 + accel_delta_bp);
    measured.armor_milli = scale_i64_bp(measured.armor_milli, 10_000 + armor_delta_bp);
    measured.max_hp_milli = scale_i64_bp(measured.max_hp_milli, 10_000 + armor_delta_bp);
    measured.estimated_cost = measured.estimated_cost.mul_bp(10_000 + real_cost_delta_bp);

    // Register the real physical hull in `world.assets.ships` (NEVER deleted even on SafetyRedlineFailed!)
    let ship_id = world.ids.alloc("shp");
    let mut origin = job.frozen_origin.clone();
    if let Some(ref mut o) = origin {
        o.commissioned_day = now_day;
    }
    let ship_name = job
        .hull_custom_name
        .clone()
        .unwrap_or_else(|| format!("{}·原型首舰", proposal.blueprint_name));

    world.assets.register_ship(ShipInstance {
        id: ship_id.clone(),
        name: ship_name.clone(),
        owner: OwnerId::Corp(proposal.corp_id.clone()),
        blueprint_id: proposal.blueprint_id.clone(),
        hp_milli: measured.max_hp_milli,
        remaining_dv_milli: measured.delta_v_milli,
        specs: measured.clone(),
        crew_assigned: 0,
        training_bp: 10_000,
        fuel_ratio_bp: 10_000,
        supply_ratio_bp: 10_000,
        location: LocationId::System(job.system_id.clone()),
        fleet_id: None,
        damage_remainder: 0,
        age_months: 0,
        origin,
    })?;
    if let Some(layout) = proposal.frozen_blueprint.block_layout.clone() {
        let eval = proposal
            .frozen_blueprint
            .block_eval
            .clone()
            .unwrap_or_else(|| {
                crate::v2::ship_blocks::evaluate_macro_block_layout_with_data(
                    &world.data_arc(),
                    world.corps.get(&proposal.corp_id),
                    &layout,
                )
            });
        if let Some(luts_arc) = world.runtime_luts.clone() {
            let data_arc = world.data_arc();
            let deck_ord = pitch_rule_i64(
                &data_arc,
                Some(&luts_arc),
                "/industry_daily/deck_init_default_integrity_bp",
                "/shipbuilding/workshops_and_yards/staging_and_salvage/deck_init_default_integrity_bp",
                10_000,
            );
            let deck_l =
                crate::v2::ship::deck_layout_from_legacy_with_data(&data_arc, &layout);
            let rt = crate::v2::ship::init_ship_deck_runtime_state_with_data(
                &data_arc,
                &luts_arc,
                deck_l,
                deck_ord,
                &[],
            );
            world.assets.ship_deck_states.insert(ship_id.clone(), rt);
        }
        world.assets.ship_block_layouts.insert(ship_id.clone(), layout);
        world.assets.ship_block_evals.insert(ship_id.clone(), eval);
    } else if let Some(eval) = proposal.frozen_blueprint.block_eval.clone() {
        world.assets.ship_block_evals.insert(ship_id.clone(), eval);
    }
    mature_blueprint_components_from_sea_trial(
        world,
        &proposal.corp_id,
        &proposal.blueprint_id,
        &proposal.frozen_blueprint,
        Some(&ship_id),
    );
    if let Some(sh) = world.assets.ships.get(&ship_id) {
        measured.reliability_bp = sh.specs.reliability_bp;
    }

    // Evaluate sea-trial uncertainty narrowing, corp credibility adjustment, adjusted price ceiling,
    // and Block IA rectification cost via zero-Lua baked parameters from `ship_pricing_and_revision.lua`!
    let pitch_cfg = world.data().peacetime_and_pitch.pitch.clone();
    let min_unc = pitch_cfg.min_family_uncertainty_bp;
    let unc_before = proposal.uncertainty_bp.max(min_unc);
    let cred_before = world
        .contracts
        .pitch_book
        .credibility_bp_with_policy(&proposal.corp_id, &pitch_cfg);
    let base_agreed = proposal
        .agreed_prototype_price
        .unwrap_or(proposal.current_ask_price);
    let outcome_key = match outcome {
        SeaTrialOutcome::OnTargetOrExceeded => "on_target_or_exceeded",
        SeaTrialOutcome::MinorShortfall => "minor_shortfall",
        SeaTrialOutcome::SafetyRedlineFailed => "safety_redline_failed",
    };
    let sea_trial_ctx = serde_json::json!({
        "outcome": outcome_key,
        "composite_perf_delta_bp": composite_perf_delta_bp,
        "uncertainty_before_bp": unc_before,
        "credibility_before_bp": cred_before,
        "base_agreed_price_milli": base_agreed.raw(),
    });
    let sea_trial_res = if crate::v2::policy_host::is_in_daily_sim_phase() {
        evaluate_sea_trial_calibration_baked(
            world.data(),
            active_pitch_luts(world),
            &sea_trial_ctx,
        )
    } else {
        crate::v2::policy_host::eval_world_lua_policy(
            world,
            "shipbuilding/ship_pricing_and_revision.lua",
            "evaluate_sea_trial_calibration",
            &sea_trial_ctx,
        )?
    };
    let unc_after = sea_trial_res
        .get("uncertainty_after_bp")
        .and_then(|v| v.as_i64())
        .ok_or_else(|| {
            CoreError::InvalidAction(
                "Lua evaluate_sea_trial_calibration missing uncertainty_after_bp".into(),
            )
        })?
        .max(min_unc);
    let cred_after_raw = sea_trial_res
        .get("credibility_after_bp")
        .and_then(|v| v.as_i64())
        .ok_or_else(|| {
            CoreError::InvalidAction(
                "Lua evaluate_sea_trial_calibration missing credibility_after_bp".into(),
            )
        })?;
    let adjusted_ceiling_price = Milli(
        sea_trial_res
            .get("adjusted_ceiling_price_milli")
            .and_then(|v| v.as_i64())
            .ok_or_else(|| {
                CoreError::InvalidAction(
                    "Lua evaluate_sea_trial_calibration missing adjusted_ceiling_price_milli".into(),
                )
            })?,
    );
    let rect_cost = Milli(
        sea_trial_res
            .get("rect_cost_milli")
            .and_then(|v| v.as_i64())
            .ok_or_else(|| {
                CoreError::InvalidAction(
                    "Lua evaluate_sea_trial_calibration missing rect_cost_milli".into(),
                )
            })?,
    );

    world
        .contracts
        .pitch_book
        .calibrated_family_uncertainties_bp
        .insert(proposal.tech_family_key.clone(), unc_after);

    let cred_after = world
        .contracts
        .pitch_book
        .set_credibility_bp_with_policy(&proposal.corp_id, cred_after_raw, &pitch_cfg);

    let summary_note = format!(
        "【海试揭晓】「{ship_name}」({pitch_id}) 完成深空全功率海试：实测综合偏差 {}（火力 {} / Δv {} / 装甲 {}，造价偏差 {}）→ {}！同技术族不确定度收窄 50% ({} → {})，船厂信誉 {} → {}。",
        fmt_bp_pct_int(composite_perf_delta_bp),
        fmt_bp_pct_int(fire_delta_bp),
        fmt_bp_pct_int(dv_delta_bp),
        fmt_bp_pct_int(armor_delta_bp),
        fmt_bp_pct_int(real_cost_delta_bp),
        outcome.label_zh(),
        fmt_bp_unsigned_pct_int(unc_before),
        fmt_bp_unsigned_pct_int(unc_after),
        fmt_bp_unsigned_pct_int(cred_before),
        fmt_bp_unsigned_pct_int(cred_after),
    );

    let report = SeaTrialCalibrationReport {
        day: now_day,
        prototype_ship_id: ship_id.clone(),
        measured_specs: measured.clone(),
        firepower_delta_bp: fire_delta_bp,
        dv_delta_bp,
        armor_delta_bp,
        composite_perf_delta_bp,
        real_cost_delta_bp,
        serial_tolerance_bp: serial_tol_bp,
        credibility_before_bp: cred_before,
        credibility_after_bp: cred_after,
        uncertainty_before_bp: unc_before,
        uncertainty_after_bp: unc_after,
        adjusted_ceiling_price,
        rect_cost,
        outcome,
        summary_note: summary_note.clone(),
    };

    if let Some(p) = world.contracts.pitch_book.proposals.get_mut(pitch_id) {
        p.prototype_ship_id = Some(ship_id);
        p.uncertainty_bp = unc_after;
        p.updated_day = now_day;
        p.admiralty_notes.push(format!("D{now_day} {summary_note}"));
        p.sea_trial_report = Some(report);
        p.stage = PitchStage::SeaTrialCompleted {
            measured_specs: measured,
            real_cost_delta_bp,
            outcome,
        };
    }

    Ok(summary_note)
}

// ============================= Post-Sea-Trial Calibration & Follow-On / Refit Settlement =============================

/// `SeatCommand::SettleSeaTrialCalibration` (`Seat::Lord` or `Seat::Corp`).
/// Actions:
/// - `"certify_and_order_series"`
/// - `"accept_adjusted_budget"`
/// - `"fund_block_1a_rectification"`
/// - `"convert_failed_hull_to_merchant"`
pub fn settle_sea_trial_calibration(
    world: &mut WorldV2,
    seat: &Seat,
    pitch_id: &str,
    action: &str,
) -> Result<String, CoreError> {
    let proposal = world
        .contracts
        .pitch_book
        .proposals
        .get(pitch_id)
        .cloned()
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到蓝图推销案: {pitch_id}")))?;

    match seat {
        Seat::Lord { polity_id } if polity_id != &proposal.target_polity_id => {
            return Err(CoreError::InvalidAction("无权结算其他政权的海试方案".into()));
        }
        Seat::Corp { corp_id } if corp_id != &proposal.corp_id => {
            return Err(CoreError::InvalidAction("无权结算其他船厂的海试方案".into()));
        }
        Seat::Corp { .. } => {
            let target_is_human = world
                .polities
                .get(&proposal.target_polity_id)
                .is_some_and(|p| matches!(p.controller, ControllerKind::Human { .. }));
            let spends_lord_treasury = matches!(
                action.trim(),
                "certify_and_order_series"
                    | "accept_adjusted_budget"
                    | "fund_block_1a_rectification"
            );
            if target_is_human && spends_lord_treasury {
                return Err(CoreError::InvalidAction(
                    "目标政权为真人领主席位，定型列装、调价接装与国库注资整改须由领主本人批复确认".into(),
                ));
            }
        }
        Seat::System => {}
        _ => {}
    }

    let report = proposal.sea_trial_report.clone().ok_or_else(|| {
        CoreError::InvalidAction("该推销案尚未完成原型机海试，无法执行海试校准结算".into())
    })?;
    let contract_id = proposal
        .prototype_contract_id
        .clone()
        .ok_or_else(|| CoreError::InvalidAction("缺少原型托管合同编号".into()))?;
    let ship_id = proposal
        .prototype_ship_id
        .clone()
        .unwrap_or_else(|| report.prototype_ship_id.clone());

    match action.trim() {
        "certify_and_order_series" => {
            let valid_stage = matches!(
                proposal.stage,
                PitchStage::SeaTrialCompleted {
                    outcome: SeaTrialOutcome::OnTargetOrExceeded,
                    ..
                }
            );
            if !valid_stage {
                return Err(CoreError::InvalidAction(
                    "仅海试达标/超预期 (OnTargetOrExceeded) 的方案可直接定型认证 Block I（偏差方案请走调价接装或 Block IA 整改）".into(),
                ));
            }
            mature_blueprint_components_from_sea_trial(
                world,
                &proposal.corp_id,
                &proposal.blueprint_id,
                &proposal.frozen_blueprint,
                Some(&ship_id),
            );
            let mut matured_specs = report.measured_specs.clone();
            if let Some(sh) = world.assets.ships.get(&ship_id) {
                matured_specs.reliability_bp =
                    matured_specs.reliability_bp.max(sh.specs.reliability_bp);
            }
            certify_block_i_and_dispatch_orders(
                world,
                pitch_id,
                &contract_id,
                &ship_id,
                &matured_specs,
                proposal
                    .agreed_prototype_price
                    .unwrap_or(proposal.current_ask_price),
                10_000,
            )
        }
        "accept_adjusted_budget" => {
            let valid_stage = matches!(
                proposal.stage,
                PitchStage::SeaTrialCompleted {
                    outcome: SeaTrialOutcome::MinorShortfall,
                    ..
                } | PitchStage::RectificationOffered { .. }
            );
            if !valid_stage {
                return Err(CoreError::InvalidAction(
                    "仅轻度性能偏差 (MinorShortfall / RectificationOffered) 方案支持按实测调价接装".into(),
                ));
            }
            let adj_price = match proposal.stage {
                PitchStage::RectificationOffered {
                    adjusted_ceiling_price,
                    ..
                } => adjusted_ceiling_price,
                _ => report.adjusted_ceiling_price,
            };
            mature_blueprint_components_from_sea_trial(
                world,
                &proposal.corp_id,
                &proposal.blueprint_id,
                &proposal.frozen_blueprint,
                Some(&ship_id),
            );
            let mut matured_specs = report.measured_specs.clone();
            if let Some(sh) = world.assets.ships.get(&ship_id) {
                matured_specs.reliability_bp =
                    matured_specs.reliability_bp.max(sh.specs.reliability_bp);
            }
            let minor_scale_bp = world.data().i64_at(
                "/shipbuilding/pitch_and_admiralty/escrow_and_sea_trial/minor_shortfall_follow_on_scale_bp",
                9_000,
            );
            certify_block_i_and_dispatch_orders(
                world,
                pitch_id,
                &contract_id,
                &ship_id,
                &matured_specs,
                adj_price,
                minor_scale_bp,
            )
        }
        "fund_block_1a_rectification" => {
            let valid_stage = matches!(
                proposal.stage,
                PitchStage::SeaTrialCompleted {
                    outcome: SeaTrialOutcome::MinorShortfall | SeaTrialOutcome::SafetyRedlineFailed,
                    ..
                }
                    | PitchStage::RectificationOffered { .. }
                    | PitchStage::RedlineFailed { .. }
            );
            if !valid_stage || proposal.merchant_converted {
                return Err(CoreError::InvalidAction(
                    "当前状态不支持追加 Block IA 返坞整改（或船壳已改建为商船）".into(),
                ));
            }
            mature_blueprint_components_from_sea_trial(
                world,
                &proposal.corp_id,
                &proposal.blueprint_id,
                &proposal.frozen_blueprint,
                Some(&ship_id),
            );
            execute_block_1a_rectification(world, pitch_id, &contract_id, &ship_id, &report)
        }
        "convert_failed_hull_to_merchant" => {
            let valid_stage = matches!(
                proposal.stage,
                PitchStage::SeaTrialCompleted {
                    outcome: SeaTrialOutcome::SafetyRedlineFailed,
                    ..
                } | PitchStage::RedlineFailed { .. }
            );
            if !valid_stage {
                return Err(CoreError::InvalidAction(
                    "仅海试触碰安全红线 (SafetyRedlineFailed / RedlineFailed) 的原型船壳可降级改建为重型商船".into(),
                ));
            }
            if proposal.merchant_converted {
                return Err(CoreError::InvalidAction("该红线原型船体已完成商船改建".into()));
            }
            convert_redline_hull_to_merchant(world, pitch_id, &contract_id, &ship_id)
        }
        "retain_prototype" => {
            if matches!(
                proposal.stage,
                PitchStage::SeaTrialCompleted {
                    outcome: SeaTrialOutcome::SafetyRedlineFailed,
                    ..
                } | PitchStage::RedlineFailed { .. }
            ) {
                if proposal.merchant_converted {
                    return Err(CoreError::InvalidAction("该原型船体已完成留用改建".into()));
                }
                return convert_redline_hull_to_merchant(world, pitch_id, &contract_id, &ship_id);
            }
            let valid_stage = matches!(
                proposal.stage,
                PitchStage::SeaTrialCompleted { .. } | PitchStage::RectificationOffered { .. }
            );
            if !valid_stage {
                return Err(CoreError::InvalidAction(
                    "当前状态不支持海试原型船体自留结算".into(),
                ));
            }
            let agreed_total = proposal
                .agreed_prototype_price
                .unwrap_or(proposal.current_ask_price);
            let esc_ret = AccountId::Escrow {
                contract_id: contract_id.clone(),
                sub: EscrowSubAccount::Retention,
            };
            let ret_bal = world.ledger.balance(&esc_ret);
            let already_paid = (agreed_total - ret_bal).max(Milli::ZERO);
            let (_to_corp, refunded) = close_all_pitch_escrows_settling_target(
                world,
                &contract_id,
                &proposal.target_polity_id,
                &proposal.corp_id,
                agreed_total,
                already_paid,
            )?;
            mature_blueprint_components_from_sea_trial(
                world,
                &proposal.corp_id,
                &proposal.blueprint_id,
                &proposal.frozen_blueprint,
                Some(&ship_id),
            );
            let mut matured_specs = report.measured_specs.clone();
            if let Some(sh) = world.assets.ships.get(&ship_id) {
                matured_specs.reliability_bp =
                    matured_specs.reliability_bp.max(sh.specs.reliability_bp);
            }
            if let Some(corp) = world.corps.get_mut(&proposal.corp_id) {
                if let Some(bp) = corp.blueprints.get_mut(&proposal.blueprint_id) {
                    bp.prototype_tested = true;
                    bp.specs = matured_specs;
                }
            }
            let now_day = world.clock.day;
            let note = format!(
                "原型首舰海试验证完成并留归船厂名下 ({pitch_id} / 船体 {ship_id})：退回国库尾款托管 {} Cr，子系统工况可靠性已熟化升级！",
                fmt_milli_int(refunded)
            );
            if let Some(p) = world.contracts.pitch_book.proposals.get_mut(pitch_id) {
                p.updated_day = now_day;
                p.admiralty_notes.push(format!("D{now_day} {note}"));
                p.stage = PitchStage::CertifiedBlockI {
                    follow_on_budget: Milli::ZERO,
                    modernization_refit_slots: 0,
                };
            }
            world.ledger.verify_invariants()?;
            Ok(note)
        }
        "outfit_bare_hull_to_lead_ship" => {
            let valid_stage = matches!(
                proposal.stage,
                PitchStage::SeaTrialCompleted {
                    outcome: SeaTrialOutcome::OnTargetOrExceeded | SeaTrialOutcome::MinorShortfall,
                    ..
                } | PitchStage::RectificationOffered { .. }
            );
            if !valid_stage {
                return Err(CoreError::InvalidAction(
                    "仅海试达标或轻度偏差的毛坯测试舰可原地启动补舾装转正为正式首舰".into(),
                ));
            }
            mature_blueprint_components_from_sea_trial(
                world,
                &proposal.corp_id,
                &proposal.blueprint_id,
                &proposal.frozen_blueprint,
                Some(&ship_id),
            );
            let mut matured_specs = report.measured_specs.clone();
            if let Some(sh) = world.assets.ships.get(&ship_id) {
                matured_specs.reliability_bp =
                    matured_specs.reliability_bp.max(sh.specs.reliability_bp);
            }
            let is_minor = matches!(report.outcome, SeaTrialOutcome::MinorShortfall);
            let settled_price = if is_minor {
                report.adjusted_ceiling_price
            } else {
                proposal
                    .agreed_prototype_price
                    .unwrap_or(proposal.current_ask_price)
            };
            let minor_scale_bp = world.data().i64_at(
                "/shipbuilding/pitch_and_admiralty/escrow_and_sea_trial/minor_shortfall_follow_on_scale_bp",
                9_000,
            );
            launch_bare_hull_outfitting_job(
                world,
                pitch_id,
                &contract_id,
                &ship_id,
                matured_specs,
                None,
                settled_price,
                if is_minor { minor_scale_bp } else { 10_000 },
                false,
            )
        }
        "accept_lead_truncate_series" => {
            let valid_stage = matches!(
                proposal.stage,
                PitchStage::SeaTrialCompleted {
                    outcome: SeaTrialOutcome::OnTargetOrExceeded | SeaTrialOutcome::MinorShortfall,
                    ..
                } | PitchStage::RectificationOffered { .. }
            );
            if !valid_stage {
                return Err(CoreError::InvalidAction(
                    "仅海试达标或轻度偏差的方案可执行「仅收首舰 · 砍单止损」".into(),
                ));
            }
            mature_blueprint_components_from_sea_trial(
                world,
                &proposal.corp_id,
                &proposal.blueprint_id,
                &proposal.frozen_blueprint,
                Some(&ship_id),
            );
            let mut matured_specs = report.measured_specs.clone();
            if let Some(sh) = world.assets.ships.get(&ship_id) {
                matured_specs.reliability_bp =
                    matured_specs.reliability_bp.max(sh.specs.reliability_bp);
            }
            let base_agreed = proposal
                .agreed_prototype_price
                .unwrap_or(proposal.current_ask_price);
            let default_truncate_bp = world
                .data()
                .shipbuilding_formulas
                .bare_hull_outfitting
                .truncate_series_discount_bp;
            let min_scaled_labor = world
                .data()
                .u32_at(
                    "/shipbuilding/pitch_and_admiralty/schedule_and_pricing/min_scaled_labor_hours",
                    240,
                )
                .max(1);
            let floor_offset_bp = world.data().i64_at(
                "/shipbuilding/pitch_and_admiralty/escrow_and_sea_trial/truncate_floor_offset_bp",
                500,
            );
            let lua_ctx = serde_json::json!({
                "full_labor": i64::from(proposal.frozen_blueprint.specs.labor_hours.max(min_scaled_labor)),
                "has_revision": proposal.pending_revision_directive.is_some(),
                "agreed_price_milli": base_agreed.raw(),
            });
            let outfitting_res = if crate::v2::policy_host::is_in_daily_sim_phase() {
                compute_bare_hull_outfitting_params_baked(
                    world.data(),
                    active_pitch_luts(world),
                    &lua_ctx,
                )
            } else {
                crate::v2::policy_host::eval_world_lua_policy(
                    world,
                    "shipbuilding/ship_pricing_and_revision.lua",
                    "compute_bare_hull_outfitting_params",
                    &lua_ctx,
                )?
            };
            let truncate_disc_bp = outfitting_res
            .get("truncate_series_discount_bp")
            .and_then(|v| v.as_i64())
            .unwrap_or(default_truncate_bp)
            .clamp(1_000, 10_000);
            let floor_disc_bp = (truncate_disc_bp - floor_offset_bp).max(1_000);
            let disc_price = base_agreed
                .mul_bp_floor(truncate_disc_bp)
                .min(report.adjusted_ceiling_price.max(base_agreed.mul_bp_floor(floor_disc_bp)));
            world
                .contracts
                .pitch_book
                .lead_ship_refurbished_ids
                .insert(ship_id.clone());
            certify_block_i_and_dispatch_orders_ex(
                world,
                pitch_id,
                &contract_id,
                &ship_id,
                &matured_specs,
                disc_price,
                truncate_disc_bp,
                true,
            )
        }
        "sell_bare_hull_to_voyager" => {
            let valid_stage = matches!(
                proposal.stage,
                PitchStage::SeaTrialCompleted { .. }
                    | PitchStage::RectificationOffered { .. }
                    | PitchStage::RedlineFailed { .. }
                    | PitchStage::RevisionRequested { .. }
            );
            if !valid_stage || proposal.merchant_converted {
                return Err(CoreError::InvalidAction(
                    "当前状态不支持将毛坯船壳改建转卖行商浪人/远洋行会（或已完成处置）".into(),
                ));
            }
            sell_bare_hull_to_voyager_or_market(world, pitch_id, &contract_id, &ship_id)
        }
        other => Err(CoreError::InvalidAction(format!(
            "未知海试结算动作 `{other}`（支持 certify_and_order_series / outfit_bare_hull_to_lead_ship / accept_lead_truncate_series / accept_adjusted_budget / fund_block_1a_rectification / convert_failed_hull_to_merchant / sell_bare_hull_to_voyager / retain_prototype）"
        ))),
    }
}

/// Offer `RectificationOffered` on a `MinorShortfall` sea trial or transition `SafetyRedlineFailed`
/// into `RedlineFailed { hull_ship_id }` while preserving `sea_trial_report` & escrow balance.
pub fn transition_sea_trial_to_admiralty_offer(
    world: &mut WorldV2,
    pitch_id: &str,
) -> Option<String> {
    let p = world.contracts.pitch_book.proposals.get_mut(pitch_id)?;
    let report = p.sea_trial_report.clone()?;
    let now_day = world.clock.day;
    match p.stage {
        PitchStage::SeaTrialCompleted {
            outcome: SeaTrialOutcome::MinorShortfall,
            ..
        } => {
            p.updated_day = now_day;
            let msg = format!(
                "海军部海试核价裁定 ({pitch_id})：按实测重算心理上限 {} Cr，船厂可选择「按实测调价接装」或「启动 Block IA 返坞整改 (整改预算 {} Cr)」。",
                fmt_milli_int(report.adjusted_ceiling_price),
                fmt_milli_int(report.rect_cost)
            );
            p.admiralty_notes.push(format!("D{now_day} {msg}"));
            p.stage = PitchStage::RectificationOffered {
                adjusted_ceiling_price: report.adjusted_ceiling_price,
                rect_cost: report.rect_cost,
            };
            Some(msg)
        }
        PitchStage::SeaTrialCompleted {
            outcome: SeaTrialOutcome::SafetyRedlineFailed,
            ..
        } => {
            let sid = p.prototype_ship_id.clone();
            p.updated_day = now_day;
            let msg = format!(
                "海军部安全红线冻结令 ({pitch_id})：原型舰体 ({}) 已封存保留于船坞（绝不销毁实体资产），可拨款返坞执行 Block IA 整改或降级改建为重型商船。",
                sid.as_deref().unwrap_or("-")
            );
            p.admiralty_notes.push(format!("D{now_day} {msg}"));
            p.stage = PitchStage::RedlineFailed { hull_ship_id: sid };
            Some(msg)
        }
        _ => None,
    }
}

fn close_all_pitch_escrows_settling_target(
    world: &mut WorldV2,
    contract_id: &str,
    polity_id: &str,
    corp_id: &str,
    agreed_total: Milli,
    final_settled_price: Milli,
) -> Result<(Milli, Milli), CoreError> {
    let pol_acc = AccountId::Polity(polity_id.to_string());
    let corp_acc = AccountId::Corp(corp_id.to_string());
    let mut paid_to_corp = Milli::ZERO;
    let mut refunded_to_polity = Milli::ZERO;

    // Ensure Advance & Progress are already released/closed if any balance remained
    for sub in [EscrowSubAccount::Advance, EscrowSubAccount::Progress] {
        let esc = AccountId::Escrow {
            contract_id: contract_id.to_string(),
            sub,
        };
        let bal = world.ledger.balance(&esc);
        if bal > Milli::ZERO {
            world.ledger.transfer(
                esc.clone(),
                corp_acc.clone(),
                bal,
                format!("原型立项 {contract_id} 阶段托管款结转"),
                None,
            )?;
            paid_to_corp += bal;
        }
        if world.ledger.balances.contains_key(&esc) {
            world.ledger.close_account(&esc)?;
        }
    }

    let esc_ret = AccountId::Escrow {
        contract_id: contract_id.to_string(),
        sub: EscrowSubAccount::Retention,
    };
    let ret_bal = world.ledger.balance(&esc_ret);
    let already_paid = (agreed_total - ret_bal).max(Milli::ZERO);
    let target_total = final_settled_price.max(already_paid).min(agreed_total);
    let ret_to_corp = (target_total - already_paid).min(ret_bal).max(Milli::ZERO);
    let ret_refund = (ret_bal - ret_to_corp).max(Milli::ZERO);

    if ret_to_corp > Milli::ZERO {
        world.ledger.transfer(
            esc_ret.clone(),
            corp_acc,
            ret_to_corp,
            format!("原型海试定型 {contract_id} 验收尾款释放"),
            None,
        )?;
        paid_to_corp += ret_to_corp;
    }
    if ret_refund > Milli::ZERO {
        world.ledger.transfer(
            esc_ret.clone(),
            pol_acc,
            ret_refund,
            format!("原型海试核价调减 {contract_id} 退回国库托管余款"),
            None,
        )?;
        refunded_to_polity += ret_refund;
    }
    if world.ledger.balances.contains_key(&esc_ret) {
        world.ledger.close_account(&esc_ret)?;
    }

    if paid_to_corp > Milli::ZERO {
        if let Some(c) = world.corps.get_mut(corp_id) {
            c.monthly_revenue_acc += paid_to_corp;
            c.monthly_state_rev_acc += paid_to_corp;
        }
    }
    Ok((paid_to_corp, refunded_to_polity))
}

fn commission_prototype_ship_to_polity(
    world: &mut WorldV2,
    ship_id: &str,
    polity_id: &str,
    corp_id: &str,
    measured_specs: &FrozenShipSpecs,
) -> Result<(), CoreError> {
    if world.assets.ships.contains_key(ship_id) {
        let cap_sys = world
            .polities
            .get(polity_id)
            .map(|p| p.capital_system_id.clone())
            .unwrap_or_default();
        if !matches!(
            world.assets.ships[ship_id].owner,
            OwnerId::Polity(ref pid) if pid == polity_id
        ) {
            let new_owner = OwnerId::Polity(polity_id.to_string());
            world
                .assets
                .transfer_ship_owner(ship_id, new_owner.clone())?;
            crate::v2::ship_cohorts::normalize_ship_cohorts_on_owner_change(
                world,
                ship_id,
                &new_owner,
            );
        }
        let fleet_id_opt = world
            .polities
            .get_mut(polity_id)
            .and_then(|pol| {
                let flt = pol.fleets.values_mut().find(|f| f.owner_house.is_none())?;
                if !flt.ship_ids.iter().any(|s| s == ship_id) {
                    flt.ship_ids.push(ship_id.to_string());
                }
                Some(flt.id.clone())
            });
        if let Some(sh) = world.assets.ships.get_mut(ship_id) {
            sh.specs = measured_specs.clone();
            sh.hp_milli = measured_specs.max_hp_milli;
            sh.remaining_dv_milli = measured_specs.delta_v_milli;
            sh.location = LocationId::System(cap_sys);
            if let Some(fid) = fleet_id_opt {
                sh.fleet_id = Some(fid);
            }
        }
        if let Some(c) = world.corps.get_mut(corp_id) {
            c.total_deliveries += 1;
        }
        crate::v2::corp_logistics::register_or_refresh_ship_maintenance_ledger(
            world, ship_id, corp_id,
        );
    }
    Ok(())
}

/// Certify Block I, deliver prototype lead ship into Royal Navy, update blueprint to `MeasuredSpecs`,
/// and dispatch funded high-margin **Fleet Modernization Refits** (preferred!) and/or Block I follow-on orders!
fn certify_block_i_and_dispatch_orders(
    world: &mut WorldV2,
    pitch_id: &str,
    contract_id: &str,
    ship_id: &str,
    measured_specs: &FrozenShipSpecs,
    settled_proto_price: Milli,
    price_scale_bp: i64,
) -> Result<String, CoreError> {
    certify_block_i_and_dispatch_orders_ex(
        world,
        pitch_id,
        contract_id,
        ship_id,
        measured_specs,
        settled_proto_price,
        price_scale_bp,
        false,
    )
}

#[allow(clippy::too_many_arguments)]
fn certify_block_i_and_dispatch_orders_ex(
    world: &mut WorldV2,
    pitch_id: &str,
    contract_id: &str,
    ship_id: &str,
    measured_specs: &FrozenShipSpecs,
    settled_proto_price: Milli,
    price_scale_bp: i64,
    truncate_follow_on: bool,
) -> Result<String, CoreError> {
    let proposal = world.contracts.pitch_book.proposals[pitch_id].clone();
    let agreed_total = proposal
        .agreed_prototype_price
        .unwrap_or(proposal.current_ask_price);

    let (_released, refunded) = close_all_pitch_escrows_settling_target(
        world,
        contract_id,
        &proposal.target_polity_id,
        &proposal.corp_id,
        agreed_total,
        settled_proto_price,
    )?;

    // Account for Crown's agreed cost-overrun share if `real_cost_delta_bp > 0`
    let mut overrun_topup = Milli::ZERO;
    if let Some(ref rep) = proposal.sea_trial_report {
        if rep.real_cost_delta_bp > 0 && price_scale_bp >= 10_000 {
            let raw_overrun = proposal
                .frozen_blueprint
                .specs
                .estimated_cost
                .mul_bp(rep.real_cost_delta_bp);
            let crown_share = raw_overrun.mul_bp_floor(proposal.cost_overrun_share_bp as i64);
            let pol_acc = AccountId::Polity(proposal.target_polity_id.clone());
            let extra_reserve_cr = world.data().i64_at(
                "/shipbuilding/pitch_and_admiralty/admiralty_eval/treasury_extra_reserve_cr",
                800,
            );
            let reserve = world
                .polities
                .get(&proposal.target_polity_id)
                .map(|p| super::public_finance::reserve(world, p) + Milli::from_int(extra_reserve_cr))
                .unwrap_or(Milli::from_int(extra_reserve_cr));
            let avail = (world.ledger.balance(&pol_acc) - reserve).max(Milli::ZERO);
            let pay = crown_share.min(avail);
            if pay > Milli::ZERO {
                world.ledger.transfer(
                    pol_acc,
                    AccountId::Corp(proposal.corp_id.clone()),
                    pay,
                    format!("原型海试 {contract_id} 实测超支皇室共担拨款"),
                    None,
                )?;
                if let Some(c) = world.corps.get_mut(&proposal.corp_id) {
                    c.monthly_revenue_acc += pay;
                    c.monthly_state_rev_acc += pay;
                }
                if let Some(pol) = world.polities.get_mut(&proposal.target_polity_id) {
                    pol.last_monthly_expense += pay;
                }
                overrun_topup = pay;
            }
        }
    }

    // Deliver Prototype X-1 directly as Lead Ship of Block I!
    commission_prototype_ship_to_polity(
        world,
        ship_id,
        &proposal.target_polity_id,
        &proposal.corp_id,
        measured_specs,
    )?;

    // Calibrate blueprint specs in Corp registry to real `MeasuredSpecs`
    if let Some(corp) = world.corps.get_mut(&proposal.corp_id) {
        if let Some(bp) = corp.blueprints.get_mut(&proposal.blueprint_id) {
            bp.prototype_tested = true;
            bp.specs = measured_specs.clone();
        }
    }

    // Recompute Block I monopoly schedule with calibrated `MeasuredSpecs`
    let mut calibrated_bp = proposal.frozen_blueprint.clone();
    calibrated_bp.specs = measured_specs.clone();
    let mut schedule = compute_program_build_schedule(
        world,
        &proposal.corp_id,
        &proposal.target_polity_id,
        &calibrated_bp,
        proposal.pitch_kind,
    );
    schedule.monopoly_series_unit_price =
        schedule.monopoly_series_unit_price.mul_bp(price_scale_bp);
    schedule.modernization_refit_unit_price =
        schedule.modernization_refit_unit_price.mul_bp(price_scale_bp);

    // Dispatch high-margin Fleet Modernization Refits on existing veteran hulls FIRST,
    // then optional Block I follow-on hull if below natural equilibrium (`Capital <= 5`, `Medium <= 20`),
    // UNLESS Admiralty explicitly truncated follow-on orders (`accept_lead_truncate_series`)!
    let (follow_on_budget, refit_count) = if truncate_follow_on {
        (Milli::ZERO, 0)
    } else {
        dispatch_block_i_modernization_and_follow_on(
            world,
            pitch_id,
            &proposal.corp_id,
            &proposal.target_polity_id,
            &calibrated_bp,
            &schedule,
        )?
    };

    let now_day = world.clock.day;
    let note = if truncate_follow_on {
        format!(
            "首舰折价收编并砍单止损 ({pitch_id})：首舰入列皇家舰队{}，已砍掉全部后续批量单与改装名额！",
            if refunded > Milli::ZERO {
                format!("（退回核减托管 {} Cr）", fmt_milli_int(refunded))
            } else {
                String::new()
            },
        )
    } else {
        format!(
            "定型认证 Block I 生效 ({pitch_id})：原型首舰入列皇家舰队{}，签发跨代改装 {} 艘 + 后续预算 {} Cr（船台日净利 {} Cr/日）！",
            if refunded > Milli::ZERO {
                format!("（退回核减托管 {} Cr）", fmt_milli_int(refunded))
            } else if overrun_topup > Milli::ZERO {
                format!("（兑现超支共担 +{} Cr）", fmt_milli_int(overrun_topup))
            } else {
                String::new()
            },
            refit_count,
            fmt_milli_int(follow_on_budget),
            fmt_milli_int(schedule.net_profit_per_slipway_day),
        )
    };

    if let Some(p) = world.contracts.pitch_book.proposals.get_mut(pitch_id) {
        p.schedule = schedule;
        p.follow_on_truncated = truncate_follow_on;
        p.updated_day = now_day;
        p.admiralty_notes.push(format!("D{now_day} {note}"));
        p.stage = PitchStage::CertifiedBlockI {
            follow_on_budget,
            modernization_refit_slots: refit_count,
        };
    }

    world.ledger.verify_invariants()?;
    Ok(note)
}

/// Launch in-place final outfitting (`+45%` remaining armor/weapons/fitout labor) on an already-built
/// Bare-Hull Core sea-trial vessel so Lead Ship total build time is `~107%` (vs `90%` mature Block II)
/// and ZERO steel/keel investment is wasted!
#[allow(clippy::too_many_arguments)]
fn launch_bare_hull_outfitting_job(
    world: &mut WorldV2,
    pitch_id: &str,
    contract_id: &str,
    ship_id: &str,
    mut target_specs: FrozenShipSpecs,
    revision_directive: Option<String>,
    settled_total_price: Milli,
    follow_on_price_scale_bp: i64,
    truncate_follow_on: bool,
) -> Result<String, CoreError> {
    let proposal = world.contracts.pitch_book.proposals[pitch_id].clone();
    if !world.assets.ships.contains_key(ship_id) {
        return Err(CoreError::InvalidAction(format!(
            "找不到待原地舾装的毛坯船体: {ship_id}"
        )));
    }
    let scale = proposal.hull_class.yard_scale();
    let time_scale_bp = world.rules_cfg.ship_build_time_scale_bp.clamp(500, 30_000) as u64;
    let full_labor =
        ((proposal.frozen_blueprint.specs.labor_hours as u64) * time_scale_bp / 10_000).max(240);
    // Compute remaining final armor/weapon/fitout labor & wiring mass via Layer-2 policy (`M13`)!
    let lua_ctx = serde_json::json!({
        "full_labor": full_labor as i64,
        "has_revision": revision_directive.is_some(),
        "agreed_price_milli": settled_total_price.raw(),
    });
    let lua_res = if crate::v2::policy_host::is_in_daily_sim_phase() {
        compute_bare_hull_outfitting_params_baked(
            world.data(),
            active_pitch_luts(world),
            &lua_ctx,
        )
    } else {
        crate::v2::policy_host::eval_world_lua_policy(
            world,
            "shipbuilding/ship_pricing_and_revision.lua",
            "compute_bare_hull_outfitting_params",
            &lua_ctx,
        )?
    };
    let outfitting_labor = lua_res
        .get("outfitting_labor")
        .and_then(|v| v.as_i64())
        .ok_or_else(|| {
            CoreError::InvalidAction(
                "Lua compute_bare_hull_outfitting_params missing outfitting_labor".into(),
            )
        })?
        .max(24) as u32;
    let wiring_mass_pct = lua_res
        .get("lead_ship_test_wiring_mass_pct")
        .and_then(|v| v.as_i64())
        .unwrap_or_else(|| {
            world
                .data()
                .shipbuilding_formulas
                .bare_hull_outfitting
                .lead_ship_test_wiring_mass_pct as i64
        })
        .max(1);
    target_specs.dry_mass_milli = (target_specs.dry_mass_milli * wiring_mass_pct) / 100;
    let oid = world.ids.alloc("outfit");
    let now_day = world.clock.day;

    let job = BareHullOutfittingJob {
        id: oid.clone(),
        pitch_id: pitch_id.to_string(),
        contract_id: contract_id.to_string(),
        corp_id: proposal.corp_id.clone(),
        polity_id: proposal.target_polity_id.clone(),
        ship_id: ship_id.to_string(),
        blueprint_id: proposal.blueprint_id.clone(),
        blueprint_name: proposal.blueprint_name.clone(),
        hull_class: proposal.hull_class,
        yard_scale: scale,
        target_specs,
        revision_directive: revision_directive.clone(),
        settled_total_price,
        total_labor: outfitting_labor,
        completed_labor: 0,
        started_day: now_day,
        truncate_follow_on,
        follow_on_price_scale_bp,
    };
    world
        .contracts
        .pitch_book
        .bare_hull_outfitting_jobs
        .insert(oid.clone(), job);

    let msg = format!(
        "毛坯核心首舰 ({ship_id}) 转入原地最终舾装 ({oid} · 补装工时 {outfitting_labor}h{})：完工后直接转正入列帝国主力舰队（零龙骨浪费）！",
        revision_directive
            .as_deref()
            .map(|d| format!(" · 已按客户要求执行定向改图 `{d}`"))
            .unwrap_or_default()
    );
    if let Some(p) = world.contracts.pitch_book.proposals.get_mut(pitch_id) {
        p.updated_day = now_day;
        p.pending_revision_directive = revision_directive;
        p.admiralty_notes.push(format!("D{now_day} {msg}"));
        p.stage = PitchStage::OutfittingLeadShip {
            contract_id: contract_id.to_string(),
            outfitting_job_id: oid,
            ship_id: ship_id.to_string(),
        };
    }
    world.ledger.verify_invariants()?;
    Ok(msg)
}

fn build_targeted_revision_ctx(specs: &FrozenShipSpecs, directive: &str) -> serde_json::Value {
    serde_json::json!({
        "directive": directive.trim(),
        "estimated_cost_milli": specs.estimated_cost.raw(),
        "armor_milli": specs.armor_milli,
        "max_hp_milli": specs.max_hp_milli,
        "delta_v_milli": specs.delta_v_milli,
        "accel_milli": specs.accel_milli,
        "pd_intercept_milli": specs.pd_intercept_milli,
        "firepower_milli": specs.firepower_milli,
        "penetration_milli": specs.penetration_milli,
        "ew_power_bp": i64::from(specs.ew_power_bp),
        "reliability_bp": i64::from(specs.reliability_bp),
    })
}

fn parse_targeted_revision_result(
    specs: &FrozenShipSpecs,
    directive: &str,
    val: &serde_json::Value,
) -> Result<(FrozenShipSpecs, i64, String), CoreError> {
    if !val.get("ok").and_then(|v| v.as_bool()).unwrap_or(false) {
        let err_msg = val
            .get("error")
            .and_then(|v| v.as_str())
            .map(ToString::to_string)
            .unwrap_or_else(|| {
                format!(
                    "未知定向改图指令 `{}`（可选：lower_cost / boost_speed_dv / boost_thermal_anti_swarm / boost_armor_reliability）",
                    directive.trim()
                )
            });
        return Err(CoreError::InvalidAction(err_msg));
    }
    let mut next = specs.clone();
    next.estimated_cost = Milli(
        val.get("estimated_cost_milli")
            .and_then(|v| v.as_i64())
            .unwrap_or(next.estimated_cost.raw()),
    );
    next.armor_milli = val
        .get("armor_milli")
        .and_then(|v| v.as_i64())
        .unwrap_or(next.armor_milli);
    next.max_hp_milli = val
        .get("max_hp_milli")
        .and_then(|v| v.as_i64())
        .unwrap_or(next.max_hp_milli);
    next.delta_v_milli = val
        .get("delta_v_milli")
        .and_then(|v| v.as_i64())
        .unwrap_or(next.delta_v_milli);
    next.accel_milli = val
        .get("accel_milli")
        .and_then(|v| v.as_i64())
        .unwrap_or(next.accel_milli);
    next.pd_intercept_milli = val
        .get("pd_intercept_milli")
        .and_then(|v| v.as_i64())
        .unwrap_or(next.pd_intercept_milli);
    next.firepower_milli = val
        .get("firepower_milli")
        .and_then(|v| v.as_i64())
        .unwrap_or(next.firepower_milli);
    next.penetration_milli = val
        .get("penetration_milli")
        .and_then(|v| v.as_i64())
        .unwrap_or(next.penetration_milli);
    next.ew_power_bp = val
        .get("ew_power_bp")
        .and_then(|v| v.as_i64())
        .unwrap_or(i64::from(next.ew_power_bp))
        .max(0) as u32;
    next.reliability_bp = val
        .get("reliability_bp")
        .and_then(|v| v.as_i64())
        .unwrap_or(i64::from(next.reliability_bp))
        .clamp(0, 10_000) as u32;
    next.spec_revision = next.spec_revision.saturating_add(1);
    let price_scale_bp = val
        .get("price_scale_bp")
        .and_then(|v| v.as_i64())
        .unwrap_or(10_000);
    let label_zh = val
        .get("label_zh")
        .and_then(|v| v.as_str())
        .unwrap_or(directive.trim())
        .to_string();
    Ok((next, price_scale_bp, label_zh))
}

/// Pure-integer non-keel engineering trade-off applied when a customer requests a targeted revision
/// (`lower_cost` / `boost_speed_dv` / `boost_thermal_anti_swarm` / `boost_armor_reliability`),
/// evaluated directly through the active `WorldV2` Lua bundle (`shipbuilding/ship_pricing_and_revision.lua`,
/// or zero-Lua baked parameters during daily simulation phases).
pub fn apply_targeted_design_revision_to_specs_with_world(
    world: &WorldV2,
    specs: &FrozenShipSpecs,
    directive: &str,
) -> Result<(FrozenShipSpecs, i64, String), CoreError> {
    let ctx = build_targeted_revision_ctx(specs, directive);
    let val = if crate::v2::policy_host::is_in_daily_sim_phase() {
        apply_targeted_design_revision_baked(world.data(), active_pitch_luts(world), &ctx)
    } else {
        crate::v2::policy_host::eval_world_lua_policy(
            world,
            "shipbuilding/ship_pricing_and_revision.lua",
            "apply_targeted_design_revision",
            &ctx,
        )?
    };
    parse_targeted_revision_result(specs, directive, &val)
}

/// Pure-integer non-keel engineering trade-off applied when a customer requests a targeted revision
/// (`lower_cost` / `boost_speed_dv` / `boost_thermal_anti_swarm` / `boost_armor_reliability`).
/// Delegates directly to `official_base` Layer-2 Lua (`shipbuilding/ship_pricing_and_revision.lua`).
pub fn apply_targeted_design_revision_to_specs(
    specs: &FrozenShipSpecs,
    directive: &str,
) -> Result<(FrozenShipSpecs, i64, String), CoreError> {
    let ctx = build_targeted_revision_ctx(specs, directive);
    let base = sc_v2_data::types::CompiledV2Data::official_base();
    let val = if crate::v2::policy_host::is_in_daily_sim_phase() {
        apply_targeted_design_revision_baked(
            &base,
            Some(&crate::v2::policy_host::official_base_luts()),
            &ctx,
        )
    } else {
        crate::v2::policy_host::eval_data_lua_policy(
            &base,
            "shipbuilding/ship_pricing_and_revision.lua",
            "apply_targeted_design_revision",
            &ctx,
        )?
    };
    parse_targeted_revision_result(specs, directive, &val)
}

/// `SeatCommand::RevisePitchDesign` (`Seat::Lord` requests revision; `Seat::Corp` executes non-keel
/// engineering revision on the same blueprint pre-keel OR directly onto the bare-hull core post-sea-trial!).
pub fn revise_pitch_design(
    world: &mut WorldV2,
    seat: &Seat,
    pitch_id: &str,
    directive: &str,
    revised_ask_price: Option<Milli>,
    note: Option<&str>,
) -> Result<String, CoreError> {
    let proposal = world
        .contracts
        .pitch_book
        .proposals
        .get(pitch_id)
        .cloned()
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到推销案: {pitch_id}")))?;
    let check_dir = if matches!(seat, Seat::Corp { .. }) && directive.trim().is_empty() {
        match &proposal.stage {
            PitchStage::RevisionRequested { directive: d, .. } => d.as_str(),
            _ => directive,
        }
    } else {
        directive
    };
    let (_, _, dir_label) = apply_targeted_design_revision_to_specs_with_world(
        world,
        &proposal.predicted_specs,
        check_dir,
    )?;

    let now_day = world.clock.day;

    match seat {
        Seat::Lord { polity_id } => {
            if proposal.target_polity_id != *polity_id {
                return Err(CoreError::InvalidAction("只能对面向本国的推销案提出定向改图要求".into()));
            }
            let max_revs = world
                .data()
                .i64_at(
                    "/shipbuilding/pitch_and_admiralty/admiralty_eval/max_design_revisions",
                    3,
                )
                .clamp(1, 255) as u8;
            if proposal.revision_count >= max_revs {
                return Err(CoreError::InvalidAction(format!(
                    "本推销案已达最大定向改图次数上限 ({max_revs} 轮)"
                )));
            }
            let can_request = matches!(
                proposal.stage,
                PitchStage::Pitched
                    | PitchStage::CounterOffered { .. }
                    | PitchStage::SeaTrialCompleted { .. }
                    | PitchStage::RectificationOffered { .. }
                    | PitchStage::RedlineFailed { .. }
            );
            if !can_request {
                return Err(CoreError::InvalidAction(format!(
                    "当前阶段「{}」不支持发起定向改图要求",
                    proposal.stage.label_zh()
                )));
            }
            let next_round = proposal.revision_count.saturating_add(1);
            let extra_note = note
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .unwrap_or(dir_label.as_str());
            let phase_txt = if proposal.prototype_ship_id.is_some() {
                "毛坯船壳海试后定向换装"
            } else {
                "铺龙骨前图纸修改"
            };
            let msg = format!(
                "海军部发出第 {next_round}/{max_revs} 轮定向改图指令 ({pitch_id} · {phase_txt})：{dir_label}（{extra_note}）。"
            );
            if let Some(p) = world.contracts.pitch_book.proposals.get_mut(pitch_id) {
                p.revision_count = next_round;
                p.pending_revision_directive = Some(directive.trim().to_string());
                p.updated_day = now_day;
                p.admiralty_notes.push(format!("D{now_day} {msg}"));
                p.stage = PitchStage::RevisionRequested {
                    round: next_round,
                    directive: directive.trim().to_string(),
                    note: extra_note.to_string(),
                };
            }
            Ok(msg)
        }
        Seat::Corp { corp_id } => {
            if proposal.corp_id != *corp_id {
                return Err(CoreError::InvalidAction("只能修改本公司的推销蓝图方案".into()));
            }
            let req_dir = match &proposal.stage {
                PitchStage::RevisionRequested { directive: d, .. } => d.clone(),
                PitchStage::CounterOffered { .. } => directive.trim().to_string(),
                _ => {
                    return Err(CoreError::InvalidAction(format!(
                        "当前阶段「{}」无需提交定向改图方案",
                        proposal.stage.label_zh()
                    )));
                }
            };
            let effective_dir = if directive.trim().is_empty() {
                req_dir.as_str()
            } else {
                directive.trim()
            };

            // Case 1: Post-bare-hull sea trial revision -> keep the exact same physical bare hull
            // and launch in-place final outfitting with the revised non-keel weapons/armor/fitouts!
            if let (Some(ship_id), Some(contract_id)) = (
                proposal.prototype_ship_id.clone(),
                proposal.prototype_contract_id.clone(),
            ) {
                let base_specs = proposal
                    .sea_trial_report
                    .as_ref()
                    .map(|r| &r.measured_specs)
                    .unwrap_or(&proposal.predicted_specs);
                let (revised_specs, price_scale_bp, rev_label) =
                    apply_targeted_design_revision_to_specs_with_world(
                        world,
                        base_specs,
                        effective_dir,
                    )?;
                let base_price = proposal
                    .agreed_prototype_price
                    .unwrap_or(proposal.current_ask_price);
                let target_price = revised_ask_price
                    .unwrap_or_else(|| base_price.mul_bp(price_scale_bp))
                    .min(base_price);

                if let Some(corp) = world.corps.get_mut(corp_id) {
                    if let Some(bp) = corp.blueprints.get_mut(&proposal.blueprint_id) {
                        bp.specs = revised_specs.clone();
                    }
                }
                if let Some(p) = world.contracts.pitch_book.proposals.get_mut(pitch_id) {
                    p.frozen_blueprint.specs = revised_specs.clone();
                    if let Some(ref mut rep) = p.sea_trial_report {
                        rep.measured_specs = revised_specs.clone();
                    }
                }
                let out_msg = launch_bare_hull_outfitting_job(
                    world,
                    pitch_id,
                    &contract_id,
                    &ship_id,
                    revised_specs,
                    Some(effective_dir.to_string()),
                    target_price,
                    price_scale_bp,
                    false,
                )?;
                return Ok(format!(
                    "船厂已在原毛坯船壳上执行「{rev_label}」（保留已铺龙骨零报废）：{out_msg}"
                ));
            }

            // Case 2: Pre-keel cheap blueprint revision -> mutate non-keel specs & re-submit to Pitched!
            let (revised_specs, price_scale_bp, rev_label) =
                apply_targeted_design_revision_to_specs_with_world(
                    world,
                    &proposal.frozen_blueprint.specs,
                    effective_dir,
                )?;
            let mut revised_bp = proposal.frozen_blueprint.clone();
            revised_bp.specs = revised_specs.clone();
            if let Some(corp) = world.corps.get_mut(corp_id) {
                if let Some(bp) = corp.blueprints.get_mut(&proposal.blueprint_id) {
                    bp.specs = revised_specs.clone();
                }
            }
            let new_schedule = compute_program_build_schedule(
                world,
                corp_id,
                &proposal.target_polity_id,
                &revised_bp,
                proposal.pitch_kind,
            );
            let min_rev_ask_cr = world.data().i64_at(
                "/shipbuilding/pitch_and_admiralty/admiralty_eval/min_revised_ask_cr",
                150,
            );
            let new_ask = revised_ask_price
                .filter(|m| m.raw() > 0)
                .unwrap_or_else(|| {
                    proposal
                        .current_ask_price
                        .mul_bp(price_scale_bp)
                        .max(Milli::from_int(min_rev_ask_cr))
                });
            let msg = format!(
                "船厂已完成铺龙骨前定向改图「{rev_label}」并重新递交海军部审批：新报价 {} Cr（火力 {} / Δv {} / 装甲 {}）。",
                fmt_milli_int(new_ask),
                revised_specs.firepower_milli / 1_000,
                revised_specs.delta_v_milli,
                revised_specs.armor_milli / 1_000,
            );
            if let Some(p) = world.contracts.pitch_book.proposals.get_mut(pitch_id) {
                p.frozen_blueprint = revised_bp;
                p.predicted_specs = revised_specs;
                p.schedule = new_schedule;
                p.current_ask_price = new_ask;
                p.pending_revision_directive = Some(effective_dir.to_string());
                p.updated_day = now_day;
                p.admiralty_notes.push(format!("D{now_day} {msg}"));
                p.stage = PitchStage::Pitched;
            }
            Ok(msg)
        }
        Seat::System => Err(CoreError::InvalidAction("系统席位不能直接调用定向改图".into())),
    }
}

/// `SeatCommand::ConfigureTestbedShip` (`Seat::Corp`):
/// Convert an owned ship (or purchase a secondhand domestic Market hull at 45% price!) into a
/// standing reusable Comprehensive Testbed vessel, mount a subsystem for accelerated Duane
/// reliability maturation & lower future pitch uncertainty, or retire it back to normal duty!
pub fn configure_testbed_ship(
    world: &mut WorldV2,
    corp_id: &str,
    ship_id: &str,
    action: &str,
    component_id: Option<&str>,
) -> Result<String, CoreError> {
    let Some(host_pid) = world.corps.get(corp_id).map(|c| c.host_polity_id.clone()) else {
        return Err(CoreError::InvalidAction(format!("找不到公司: {corp_id}")));
    };
    let tb_cfg = world.data().shipbuilding_formulas.testbed.clone();
    let corp_acc = AccountId::Corp(corp_id.to_string());
    let hh_acc = AccountId::Households(host_pid.clone());

    let secondhand_min_est_cr = world.data().i64_at(
        "/shipbuilding/pitch_and_admiralty/testbed_and_ai/secondhand_min_est_cost_cr",
        300,
    );
    let secondhand_min_fee_cr = world.data().i64_at(
        "/shipbuilding/pitch_and_admiralty/testbed_and_ai/secondhand_min_purchase_fee_cr",
        180,
    );
    let mount_rig_fee_cr = world.data().i64_at(
        "/shipbuilding/pitch_and_admiralty/testbed_and_ai/testbed_mount_rig_fee_cr",
        45,
    );

    match action.trim() {
        "convert" => {
            if world.contracts.pitch_book.testbed_ships.contains_key(ship_id) {
                return Err(CoreError::InvalidAction(format!(
                    "舰船 {ship_id} 已是本公司常备综合试验舰"
                )));
            }
            let (ship_owner, est_cost, bp_id, ship_name) = {
                let sh = world
                    .assets
                    .ships
                    .get(ship_id)
                    .ok_or_else(|| CoreError::InvalidAction(format!("找不到舰船: {ship_id}")))?;
                if sh.hp_milli <= 0 {
                    return Err(CoreError::InvalidAction("损毁舰船无法改建为综合试验舰".into()));
                }
                if sh.fleet_id.is_some() {
                    return Err(CoreError::InvalidAction(
                        "在编战备舰队中的舰船不可直接改建为公司试验舰".into(),
                    ));
                }
                (
                    sh.owner.clone(),
                    sh.specs
                        .estimated_cost
                        .max(Milli::from_int(secondhand_min_est_cr)),
                    sh.blueprint_id.clone(),
                    sh.name.clone(),
                )
            };
            if is_ship_titan_chassis(world, ship_id, &bp_id) {
                return Err(CoreError::InvalidAction("泰坦巨舰不适合改装为常备试验舰".into()));
            }
            let was_secondhand = match &ship_owner {
                OwnerId::Corp(cid) if cid == corp_id => false,
                OwnerId::Market(pid) if pid == &host_pid => true,
                _ => {
                    return Err(CoreError::InvalidAction(
                        "仅可将本公司自有空闲船或本国二手市场船改装为常备综合试验舰".into(),
                    ));
                }
            };
            // Validate requested component and required funds BEFORE any financial or asset mutation (`B24`)!
            let (mounted_id, mounted_name) =
                resolve_testbed_component(world, corp_id, component_id)?;
            let purchase_fee = if was_secondhand {
                est_cost
                    .mul_bp_floor(tb_cfg.secondhand_purchase_discount_bp)
                    .max(Milli::from_int(secondhand_min_fee_cr))
            } else {
                Milli::ZERO
            };
            let retrofit_fee = est_cost
                .mul_bp(tb_cfg.retrofit_cost_share_bp)
                .max(Milli(tb_cfg.retrofit_min_cost_milli));
            let total_needed = purchase_fee + retrofit_fee;
            if world.ledger.balance(&corp_acc) < total_needed {
                return Err(CoreError::InvalidAction(format!(
                    "公司现金不足：改装常备试验舰需 {} Cr（含二手购置 {} Cr + 测试台架改装 {} Cr）",
                    fmt_milli_int(total_needed),
                    fmt_milli_int(purchase_fee),
                    fmt_milli_int(retrofit_fee)
                )));
            }
            if purchase_fee > Milli::ZERO {
                world.ledger.transfer(
                    corp_acc.clone(),
                    AccountId::DomesticCorpPool(host_pid.clone()),
                    purchase_fee,
                    format!("收购二手舰 {ship_id} 改建综合试验舰"),
                    None,
                )?;
                world
                    .assets
                    .transfer_ship_owner(ship_id, OwnerId::Corp(corp_id.to_string()))?;
            }
            world.ledger.transfer(
                corp_acc,
                hh_acc,
                retrofit_fee,
                format!("综合试验舰 {ship_id} 传感器与试车挂架改装费"),
                None,
            )?;
            if let Some(c) = world.corps.get_mut(corp_id) {
                c.monthly_cogs_acc += total_needed;
            }
            if let Some(sh) = world.assets.ships.get_mut(ship_id) {
                if !sh.name.contains("试验舰") {
                    sh.name = format!("{}·综合试验舰", sh.name);
                }
            }
            world.contracts.pitch_book.testbed_ships.insert(
                ship_id.to_string(),
                TestbedShipRecord {
                    ship_id: ship_id.to_string(),
                    corp_id: corp_id.to_string(),
                    mounted_component_id: mounted_id.clone(),
                    mounted_component_name: mounted_name.clone(),
                    cumulative_test_months: 0,
                    cumulative_reliability_gain_bp: 0,
                    converted_day: world.clock.day,
                    was_secondhand,
                },
            );
            world.ledger.verify_invariants()?;
            Ok(format!(
                "已将「{ship_name}」({ship_id}{})改装为公司常备综合试验舰（耗资 {} Cr），当前挂装试验部件：{}！",
                if was_secondhand { "·二手收购" } else { "" },
                fmt_milli_int(total_needed),
                mounted_name.as_deref().unwrap_or("待挂装"),
            ))
        }
        "mount" => {
            let Some(tb_corp) = world
                .contracts
                .pitch_book
                .testbed_ships
                .get(ship_id)
                .map(|t| t.corp_id.clone())
            else {
                return Err(CoreError::InvalidAction(format!(
                    "舰船 {ship_id} 尚未改装为常备综合试验舰"
                )));
            };
            if tb_corp != corp_id {
                return Err(CoreError::InvalidAction("只能操作本公司的常备综合试验舰".into()));
            }
            let (mounted_id, mounted_name) = resolve_testbed_component(world, corp_id, component_id)?;
            let Some(cid) = mounted_id else {
                return Err(CoreError::InvalidAction("找不到可供挂装测试的部件".into()));
            };
            let rig_fee = Milli::from_int(mount_rig_fee_cr).max(Milli::ZERO);
            let have_bal = world.ledger.balance(&corp_acc);
            if have_bal < rig_fee {
                return Err(CoreError::InvalidAction(format!(
                    "公司现金不足：综合试验舰换装试验部件需 {} Cr，当前余额仅 {} Cr",
                    fmt_milli_int(rig_fee),
                    fmt_milli_int(have_bal),
                )));
            }
            if rig_fee > Milli::ZERO {
                world.ledger.transfer(
                    corp_acc,
                    hh_acc,
                    rig_fee,
                    format!("试验舰 {ship_id} 换装试验部件 {cid}"),
                    None,
                )?;
                if let Some(c) = world.corps.get_mut(corp_id) {
                    c.monthly_cogs_acc += rig_fee;
                }
            }
            if let Some(tb) = world.contracts.pitch_book.testbed_ships.get_mut(ship_id) {
                tb.mounted_component_id = Some(cid.clone());
                tb.mounted_component_name = mounted_name.clone();
            }
            world.ledger.verify_invariants()?;
            Ok(format!(
                "综合试验舰 {ship_id} 已换装「{}」({cid})，每月持续产出 {} 件月实海工况数据加速可靠性爬坡！",
                mounted_name.as_deref().unwrap_or(&cid),
                tb_cfg.monthly_duane_part_months_bonus,
            ))
        }
        "retire" => {
            let Some(tb) = world.contracts.pitch_book.testbed_ships.get(ship_id) else {
                return Err(CoreError::InvalidAction(format!(
                    "舰船 {ship_id} 当前不在综合试验舰编制中"
                )));
            };
            if tb.corp_id != corp_id {
                return Err(CoreError::InvalidAction("只能退役本公司的综合试验舰".into()));
            }
            world.contracts.pitch_book.testbed_ships.remove(ship_id);
            Ok(format!("已解除 {ship_id} 的常备综合试验舰编制，恢复普通船队运营。"))
        }
        other => Err(CoreError::InvalidAction(format!(
            "未知试验舰动作 `{other}`（可选：convert / mount / retire）"
        ))),
    }
}

fn resolve_testbed_component(
    world: &WorldV2,
    corp_id: &str,
    requested: Option<&str>,
) -> Result<(Option<String>, Option<String>), CoreError> {
    let Some(corp) = world.corps.get(corp_id) else {
        return Ok((None, None));
    };
    if let Some(cid) = requested.map(|s| s.trim()).filter(|s| !s.is_empty()) {
        let comp = corp
            .science
            .components
            .get(cid)
            .ok_or_else(|| CoreError::InvalidAction(format!("本公司部件库中找不到 `{cid}`")))?;
        return Ok((Some(comp.id.clone()), Some(comp.name.clone())));
    }
    // Auto-select the Corp's newest lowest-reliability component still maturing (`< auto_select_rel_threshold_bp`)
    let auto_sel_threshold = world
        .data()
        .shipbuilding_formulas
        .testbed
        .auto_select_rel_threshold_bp;
    let rel_of = |c: &crate::v2::types::ComponentDesignV2| -> u32 {
        corp.science
            .reliability_telemetry
            .get(&c.id)
            .map(|t| t.current_matured_rel_bp)
            .unwrap_or_else(|| {
                c.measured_specs
                    .as_ref()
                    .unwrap_or(&c.predicted_specs)
                    .reliability_bp
            })
    };
    let best = corp
        .science
        .components
        .values()
        .filter(|c| rel_of(c) < auto_sel_threshold)
        .min_by_key(|c| (rel_of(c), c.id.clone()))
        .or_else(|| corp.science.components.values().next());
    Ok(best
        .map(|c| (Some(c.id.clone()), Some(c.name.clone())))
        .unwrap_or((None, None)))
}

/// Convert an unsold/rejected/cancelled Bare-Hull Core into a heavy Armed Voyager Ark / Merchant Hull
/// and immediately liquidate it to the wealthiest solvent Voyager Charter House, Nomad Guild, or Iron Guild
/// buyer (100% SFC conserved — real cash transfer, real physical hull transferred, zero steel wasted!).
fn sell_bare_hull_to_voyager_or_market(
    world: &mut WorldV2,
    pitch_id: &str,
    contract_id: &str,
    ship_id: &str,
) -> Result<String, CoreError> {
    let rules_data = world.data_arc();
    let proposal = world.contracts.pitch_book.proposals[pitch_id].clone();
    if !world.assets.ships.contains_key(ship_id) {
        return Err(CoreError::InvalidAction(format!(
            "找不到待转售的毛坯船体: {ship_id}"
        )));
    }
    let agreed_total = proposal
        .agreed_prototype_price
        .unwrap_or(proposal.current_ask_price);
    let esc_ret = AccountId::Escrow {
        contract_id: contract_id.to_string(),
        sub: EscrowSubAccount::Retention,
    };
    let ret_bal = world.ledger.balance(&esc_ret);
    let already_paid = (agreed_total - ret_bal).max(Milli::ZERO);
    let (_to_corp, refunded_to_polity) = close_all_pitch_escrows_settling_target(
        world,
        contract_id,
        &proposal.target_polity_id,
        &proposal.corp_id,
        agreed_total,
        already_paid,
    )?;

    let full_labor = ((proposal.frozen_blueprint.specs.labor_hours as u64)
        * world.rules_cfg.ship_build_time_scale_bp.clamp(500, 30_000) as u64
        / 10_000)
        .max(240);
    let lua_ctx = serde_json::json!({
        "full_labor": full_labor as i64,
        "has_revision": proposal.pending_revision_directive.is_some(),
        "agreed_price_milli": agreed_total.raw(),
    });
    let lua_res = if crate::v2::policy_host::is_in_daily_sim_phase() {
        compute_bare_hull_outfitting_params_baked(
            world.data(),
            active_pitch_luts(world),
            &lua_ctx,
        )
    } else {
        crate::v2::policy_host::eval_world_lua_policy(
            world,
            "shipbuilding/ship_pricing_and_revision.lua",
            "compute_bare_hull_outfitting_params",
            &lua_ctx,
        )?
    };
    let voyager_ask = Milli(
        lua_res
            .get("liquidation_ask_milli")
            .and_then(|v| v.as_i64())
            .ok_or_else(|| {
                CoreError::InvalidAction(
                    "Lua compute_bare_hull_outfitting_params missing liquidation_ask_milli".into(),
                )
            })?,
    );

    let (cur_cmd_sz, cur_fp, cur_cargo) = world
        .assets
        .ships
        .get(ship_id)
        .map(|s| {
            (
                s.specs.hull_class.command_size_with_data(&rules_data).max(1) as i64,
                s.specs.firepower_milli,
                s.specs.cargo_cap_milli,
            )
        })
        .unwrap_or((1, 0, 0));
    let conv_ctx = serde_json::json!({
        "mode": "voyager_ark",
        "command_size": cur_cmd_sz,
        "firepower_milli": cur_fp,
        "cargo_cap_milli": cur_cargo,
    });
    let conv_res = if crate::v2::policy_host::is_in_daily_sim_phase() {
        evaluate_failed_hull_conversion_baked(
            world.data(),
            active_pitch_luts(world),
            &conv_ctx,
        )
    } else {
        crate::v2::policy_host::eval_world_lua_policy(
            world,
            "shipbuilding/ship_pricing_and_revision.lua",
            "evaluate_failed_hull_conversion",
            &conv_ctx,
        )?
    };
    let voy_spend_bp = conv_res
        .get("voyager_spendable_share_bp")
        .and_then(|v| v.as_i64())
        .unwrap_or(6_500);
    let voy_accept_bp = conv_res
        .get("voyager_min_accept_share_bp")
        .and_then(|v| v.as_i64())
        .unwrap_or(7_500);
    let nom_spend_bp = conv_res
        .get("nomad_spendable_share_bp")
        .and_then(|v| v.as_i64())
        .unwrap_or(5_500);
    let nom_accept_bp = conv_res
        .get("nomad_min_accept_share_bp")
        .and_then(|v| v.as_i64())
        .unwrap_or(7_000);
    let iron_spend_bp = conv_res
        .get("iron_guild_spendable_share_bp")
        .and_then(|v| v.as_i64())
        .unwrap_or(6_000);
    let ark_fp_milli = conv_res
        .get("firepower_milli")
        .and_then(|v| v.as_i64())
        .unwrap_or(12_000);
    let ark_cargo_milli = conv_res
        .get("cargo_cap_milli")
        .and_then(|v| v.as_i64())
        .unwrap_or(180_000);

    // Search wealthiest solvent real buyer: 1) Active Voyager Charter House -> 2) Nomad Guild -> 3) Iron Guild
    let mut best_buyer: Option<(Milli, AccountId, OwnerId, String)> = None;
    for (hid, ch) in &world.governance.voyager_book.charters {
        if matches!(
            ch.state,
            crate::v2::voyagers::VoyageCharterStage::Dissolved { .. }
        ) {
            continue;
        }
        let acc = AccountId::NobleHouse(hid.clone());
        let bal = world.ledger.balance(&acc);
        let spendable = bal.mul_bp_floor(voy_spend_bp);
        if spendable >= voyager_ask.mul_bp_floor(voy_accept_bp) {
            let take = voyager_ask.min(spendable);
            if best_buyer.as_ref().is_none_or(|b| take > b.0) {
                best_buyer = Some((
                    take,
                    acc,
                    OwnerId::NobleHouse(hid.clone()),
                    format!("行商世家「{}」", ch.house_name),
                ));
            }
        }
    }
    if best_buyer.is_none() {
        for (gid, g) in &world.governance.voyager_book.nomad_guilds {
            let acc = AccountId::NpcEco(format!("nomad:{gid}"));
            let bal = world.ledger.balance(&acc);
            let spendable = bal.mul_bp_floor(nom_spend_bp);
            if spendable >= voyager_ask.mul_bp_floor(nom_accept_bp) {
                let take = voyager_ask.min(spendable);
                if best_buyer.as_ref().is_none_or(|b| take > b.0) {
                    best_buyer = Some((
                        take,
                        acc,
                        OwnerId::NpcEco(format!("nomad:{gid}")),
                        format!("深空游牧行会「{}」", g.name),
                    ));
                }
            }
        }
    }
    if best_buyer.is_none() {
        let guild_acc = AccountId::NpcEco("npc_shipyard_iron".into());
        let bal = world.ledger.balance(&guild_acc);
        let take = voyager_ask.min(bal.mul_bp_floor(iron_spend_bp));
        if take > Milli::ZERO {
            best_buyer = Some((
                take,
                guild_acc,
                OwnerId::NpcEco("npc_shipyard_iron".into()),
                "星际重工二手商船收购财团".into(),
            ));
        }
    }

    let (sale_proceeds, buyer_label) = if let Some((pay, b_acc, b_owner, label)) = best_buyer {
        if pay > Milli::ZERO {
            world.ledger.transfer(
                b_acc,
                AccountId::Corp(proposal.corp_id.clone()),
                pay,
                format!("退单毛坯船壳 {ship_id} 改建远洋武装商船转卖 ({label})"),
                None,
            )?;
            if let Some(c) = world.corps.get_mut(&proposal.corp_id) {
                c.monthly_revenue_acc += pay;
                c.total_deliveries += 1;
            }
        }
        world.governance.ground_warfare.ship_ground_slices.remove(ship_id);
        crate::v2::ship_cohorts::disembark_all_cohorts_to_origin_pools(world, ship_id)?;
        world.assets.transfer_ship_owner(ship_id, b_owner.clone())?;
        crate::v2::ship_cohorts::normalize_ship_cohorts_on_owner_change(world, ship_id, &b_owner);
        (pay, label)
    } else {
        world.governance.ground_warfare.ship_ground_slices.remove(ship_id);
    crate::v2::ship_cohorts::disembark_all_cohorts_to_origin_pools(world, ship_id)?;
        (Milli::ZERO, "公司自持远洋商船资产".into())
    };

    if let Some(sh) = world.assets.ships.get_mut(ship_id) {
        sh.name = format!("{}·毛坯改远洋武装方舟", proposal.blueprint_name);
        sh.specs.hull_class = HullClass::Freighter;
        sh.specs.firepower_milli = ark_fp_milli;
        sh.specs.cargo_cap_milli = ark_cargo_milli;
        sh.fleet_id = None;
    }

    let now_day = world.clock.day;
    let note = format!(
        "退单毛坯船壳止损变现 ({pitch_id} / {ship_id})：退回买方尾款 {} Cr，原龙骨改建为远洋武装商船售予{}，实收回血 {} Cr（零龙骨报废）！",
        fmt_milli_int(refunded_to_polity),
        buyer_label,
        fmt_milli_int(sale_proceeds),
    );
    if let Some(p) = world.contracts.pitch_book.proposals.get_mut(pitch_id) {
        p.merchant_converted = true;
        p.bare_hull_sold_to_buyer = Some(buyer_label);
        p.updated_day = now_day;
        p.admiralty_notes.push(format!("D{now_day} {note}"));
        p.stage = PitchStage::RedlineFailed {
            hull_ship_id: Some(ship_id.to_string()),
        };
    }
    world.ledger.verify_invariants()?;
    Ok(note)
}

struct PreEvaluatedModernization {
    veteran_candidates: Vec<(u32, u32, String, String)>,
    class_total: u32,
    total_warships: u32,
    active_warships_on_station: u32,
    active_class_on_station: u32,
    yard_hq_sys: String,
    daily_labor: u32,
    plan_ctx: serde_json::Value,
    plan_res: serde_json::Value,
    core_ctx: serde_json::Value,
    core_res: serde_json::Value,
    quotes: BTreeMap<String, RefitQuoteBreakdown>,
    sustain: EmergentNavalSustainability,
}

fn pre_evaluate_modernization_for_pitch(
    world: &WorldV2,
    prop: &BlueprintPitchProposal,
    certified_bp: &BlueprintV2,
) -> Result<PreEvaluatedModernization, CoreError> {
    let corp_id = prop.corp_id.as_str();
    let polity_id = prop.target_polity_id.as_str();
    let rules_data = world.data_arc();
    let rules_luts = world.runtime_luts.clone();
    let owner = OwnerId::Polity(polity_id.to_string());
    let already_in_refit: BTreeSet<String> = world
        .contracts
        .pitch_book
        .refit_jobs
        .values()
        .map(|r| r.ship_id.clone())
        .collect();
    let battle_systems: BTreeSet<String> =
        world.battles.iter().map(|b| b.system_id.clone()).collect();
    let yard_hq_sys = world
        .corps
        .get(corp_id)
        .map(|c| c.hq_system_id.clone())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            world
                .polities
                .get(polity_id)
                .map(|p| p.capital_system_id.clone())
        })
        .unwrap_or_default();
    let at_war = world.polities.get(polity_id).is_some_and(|p| {
        p.diplomacy
            .values()
            .any(|d| matches!(d, DiplomaticState::War { .. }))
    });
    let owned_systems_count = world
        .galaxy
        .systems
        .values()
        .filter(|s| s.owner_polity.as_deref() == Some(polity_id) && s.occupied_by.is_none())
        .count() as u32;
    let min_upgrade_gain_bp = world.data().i64_at(
        "/shipbuilding/pitch_and_admiralty/modernization_and_follow_on/min_upgrade_gain_bp",
        800,
    ) as i128;
    let wartime_max_hops = world.data().u32_at(
        "/shipbuilding/pitch_and_admiralty/modernization_and_follow_on/wartime_max_frontier_hops",
        4,
    );

    let mut score_cache: BTreeMap<SpecsCapKey, i128> = BTreeMap::new();
    let cert_score = cached_ship_capability_score(&rules_data, &mut score_cache, &certified_bp.specs);
    let mut veteran_candidates: Vec<(u32, u32, String, String)> = Vec::new();
    let mut class_total = 0u32;
    let mut total_warships = 0u32;
    let mut active_warships_on_station = 0u32;
    let mut active_class_on_station = 0u32;

    for sh in world.assets.ships.values() {
        if sh.owner == owner && sh.hp_milli > 0 && is_warship(sh.specs.hull_class) {
            total_warships += 1;
            let in_refit = already_in_refit.contains(&sh.id);
            if !in_refit {
                active_warships_on_station += 1;
            }
            if sh.specs.hull_class == certified_bp.hull_class {
                class_total += 1;
                if !in_refit {
                    active_class_on_station += 1;
                }
                if sh.blueprint_id != certified_bp.id
                    && !in_refit
                    && !world.assets.active_boardings.contains_key(&sh.id)
                    && cached_ship_capability_score(&rules_data, &mut score_cache, &sh.specs)
                        * (10_000 + min_upgrade_gain_bp)
                        < cert_score * 10_000
                {
                    let ship_sys = match &sh.location {
                        LocationId::System(s) | LocationId::Depot(s) => Some(s.as_str()),
                        _ => None,
                    };
                    if let Some(sys_id) = ship_sys {
                        if battle_systems.contains(sys_id) {
                            continue;
                        }
                        let hops_opt = if sys_id == yard_hq_sys {
                            Some(0u32)
                        } else {
                            crate::v2::military::find_system_route(
                                world,
                                sys_id,
                                &yard_hq_sys,
                                Some(polity_id),
                            )
                            .map(|r| r.len().saturating_sub(1) as u32)
                        };
                        if let Some(hops) = hops_opt {
                            if hops <= wartime_max_hops || !at_war {
                                veteran_candidates.push((
                                    hops,
                                    u32::MAX.saturating_sub(sh.age_months),
                                    sh.id.clone(),
                                    sh.name.clone(),
                                ));
                            }
                        }
                    }
                }
            }
        }
    }
    veteran_candidates.sort();

    let plan_ctx = serde_json::json!({
        "at_war": at_war,
        "total_warships": i64::from(total_warships),
        "owned_systems_count": i64::from(owned_systems_count),
        "active_warships_on_station": i64::from(active_warships_on_station),
        "active_class_on_station": i64::from(active_class_on_station),
        "any_in_refit": !already_in_refit.is_empty(),
    });
    let plan_res = crate::v2::policy_host::eval_data_lua_policy(
        &rules_data,
        "shipbuilding/admiralty_pitch.lua",
        "evaluate_modernization_dispatch_plan",
        &plan_ctx,
    )?;
    let rotational_drydock_slots = plan_res
        .get("rotational_drydock_slots")
        .and_then(|v| v.as_i64())
        .unwrap_or(0)
        .max(0) as usize;

    let scale = certified_bp.hull_class.yard_scale();
    let is_titan = certified_bp
        .block_layout
        .as_ref()
        .is_some_and(|l| l.chassis == crate::v2::ship_blocks::BlockChassisTier::Titan);
    let min_daily_refit_rate = world
        .data()
        .u32_at(
            "/shipbuilding/pitch_and_admiralty/modernization_and_follow_on/min_daily_refit_rate",
            16,
        )
        .max(1);
    let fallback_daily_refit_rate = world
        .data()
        .u32_at(
            "/shipbuilding/pitch_and_admiralty/modernization_and_follow_on/fallback_daily_refit_rate",
            20,
        )
        .max(1);
    let daily_labor = world
        .corps
        .get(corp_id)
        .map(|c| {
            let wf = corp_industry::compute_corp_workforce_efficiency_bp(world, c);
            crate::v2::corp_industry::yard_effective_daily_labor_with_bundle(
                &rules_data,
                rules_luts.as_deref(),
                c,
                scale,
                wf,
            )
            .max(min_daily_refit_rate)
        })
        .unwrap_or(fallback_daily_refit_rate);

    let baseline_specs = crate::v2::military::compute_frozen_blueprint_specs_for_data(
        &rules_data,
        certified_bp.hull_class,
        1,
        1,
        1,
        0,
        "proc_standard",
    );
    let base_score =
        cached_ship_capability_score(&rules_data, &mut score_cache, &baseline_specs).max(1) as i64;
    let core_ctx = serde_json::json!({
        "ship_build_time_scale_bp": i64::from(world.rules_cfg.ship_build_time_scale_bp),
        "daily_labor": i64::from(daily_labor),
        "bp_labor_hours": i64::from(certified_bp.specs.labor_hours),
        "scale_key": pitch_scale_profile_key(scale, is_titan),
        "bom_cost_milli": certified_bp.specs.estimated_cost.raw(),
        "estimated_cost_milli": certified_bp.specs.estimated_cost.raw(),
        "daily_berth_opex_milli": 0,
        "cap_score": cert_score as i64,
        "base_score": base_score,
    });
    let core_res = crate::v2::policy_host::eval_data_lua_policy(
        &rules_data,
        "shipbuilding/admiralty_pitch.lua",
        "compute_program_build_schedule_core",
        &core_ctx,
    )?;
    let tech_premium_bp = core_res
        .get("tech_premium_bp")
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    let monopoly_markup_bp = core_res
        .get("monopoly_markup_bp")
        .and_then(|v| v.as_i64())
        .unwrap_or(11_600);

    let mut quotes = BTreeMap::new();
    for (_, _, vet_ship_id, _) in veteran_candidates.iter().take(rotational_drydock_slots) {
        if let Some(ship_snap) = world.assets.ships.get(vet_ship_id) {
            let q = compute_component_diff_refit_quote(
                world,
                corp_id,
                polity_id,
                Some(ship_snap),
                certified_bp,
                monopoly_markup_bp,
                tech_premium_bp,
                daily_labor,
            );
            quotes.insert(vet_ship_id.clone(), q);
        }
    }
    let pol = &world.polities[polity_id];
    let sustain = evaluate_emergent_naval_sustainability(world, pol, scale, is_titan);

    Ok(PreEvaluatedModernization {
        veteran_candidates,
        class_total,
        total_warships,
        active_warships_on_station,
        active_class_on_station,
        yard_hq_sys,
        daily_labor,
        plan_ctx,
        plan_res,
        core_ctx,
        core_res,
        quotes,
        sustain,
    })
}

/// Prefer component-diff modernization refits on reachable veteran hulls (cheaper, faster, and higher
/// service-proven reliability than green new builds!), while balancing spatial fleet coverage across star systems:
/// detaining a hull in drydock removes it from active patrol duty, so Admiralty enforces a rotational drydock quota
/// and supplements with new Block I hulls whenever spatial coverage is too thin!
pub fn dispatch_block_i_modernization_and_follow_on(
    world: &mut WorldV2,
    pitch_id: &str,
    corp_id: &str,
    polity_id: &str,
    certified_bp: &BlueprintV2,
    schedule: &ProgramBuildSchedule,
) -> Result<(Milli, u32), CoreError> {
    dispatch_block_i_modernization_and_follow_on_inner(
        world,
        pitch_id,
        corp_id,
        polity_id,
        certified_bp,
        schedule,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
fn dispatch_block_i_modernization_and_follow_on_inner(
    world: &mut WorldV2,
    pitch_id: &str,
    corp_id: &str,
    polity_id: &str,
    certified_bp: &BlueprintV2,
    schedule: &ProgramBuildSchedule,
    pre_opt: Option<(&PreEvaluatedModernization, bool, bool)>,
) -> Result<(Milli, u32), CoreError> {
    let rules_data = world.data_arc();
    let rules_luts = world.runtime_luts.clone();
    let any_in_refit_now = !world.contracts.pitch_book.refit_jobs.is_empty();
    let at_war = world
        .polities
        .get(polity_id)
        .is_some_and(|p| p.diplomacy.values().any(|d| matches!(d, DiplomaticState::War { .. })));
    let owned_systems_count = world
        .galaxy
        .systems
        .values()
        .filter(|s| s.owner_polity.as_deref() == Some(polity_id) && s.occupied_by.is_none())
        .count() as u32;

    let mut score_cache: BTreeMap<SpecsCapKey, i128> = BTreeMap::new();
    let (
        veteran_candidates,
        class_total,
        total_warships,
        active_warships_on_station,
        active_class_on_station,
        yard_hq_sys,
        cert_score_opt,
    ) = if let Some((pre, true, _)) = pre_opt {
        (
            pre.veteran_candidates.clone(),
            pre.class_total,
            pre.total_warships,
            pre.active_warships_on_station,
            pre.active_class_on_station,
            pre.yard_hq_sys.clone(),
            None,
        )
    } else {
        let owner = OwnerId::Polity(polity_id.to_string());
        let already_in_refit: BTreeSet<String> = world
            .contracts
            .pitch_book
            .refit_jobs
            .values()
            .map(|r| r.ship_id.clone())
            .collect();
        let battle_systems: BTreeSet<String> = world
            .battles
            .iter()
            .map(|b| b.system_id.clone())
            .collect();
        let yard_hq_sys = world
            .corps
            .get(corp_id)
            .map(|c| c.hq_system_id.clone())
            .filter(|s| !s.is_empty())
            .or_else(|| {
                world
                    .polities
                    .get(polity_id)
                    .map(|p| p.capital_system_id.clone())
            })
            .unwrap_or_default();
        let min_upgrade_gain_bp = world.data().i64_at(
            "/shipbuilding/pitch_and_admiralty/modernization_and_follow_on/min_upgrade_gain_bp",
            800,
        ) as i128;
        let wartime_max_hops = world.data().u32_at(
            "/shipbuilding/pitch_and_admiralty/modernization_and_follow_on/wartime_max_frontier_hops",
            4,
        );
        let cert_score =
            cached_ship_capability_score(&rules_data, &mut score_cache, &certified_bp.specs);
        let mut veteran_candidates: Vec<(u32, u32, String, String)> = Vec::new();
        let mut class_total = 0u32;
        let mut total_warships = 0u32;
        let mut active_warships_on_station = 0u32;
        let mut active_class_on_station = 0u32;

        for sh in world.assets.ships.values() {
            if sh.owner == owner && sh.hp_milli > 0 && is_warship(sh.specs.hull_class) {
                total_warships += 1;
                let in_refit = already_in_refit.contains(&sh.id);
                if !in_refit {
                    active_warships_on_station += 1;
                }
                if sh.specs.hull_class == certified_bp.hull_class {
                    class_total += 1;
                    if !in_refit {
                        active_class_on_station += 1;
                    }
                    if sh.blueprint_id != certified_bp.id
                        && !in_refit
                        && !world.assets.active_boardings.contains_key(&sh.id)
                        && cached_ship_capability_score(&rules_data, &mut score_cache, &sh.specs)
                            * (10_000 + min_upgrade_gain_bp)
                            < cert_score * 10_000
                    {
                        let ship_sys = match &sh.location {
                            LocationId::System(s) | LocationId::Depot(s) => Some(s.clone()),
                            _ => None,
                        };
                        if let Some(sys_id) = ship_sys {
                            if battle_systems.contains(&sys_id) {
                                continue;
                            }
                            let hops_opt = if sys_id == yard_hq_sys {
                                Some(0u32)
                            } else {
                                crate::v2::military::find_system_route(
                                    world,
                                    &sys_id,
                                    &yard_hq_sys,
                                    Some(polity_id),
                                )
                                .map(|r| r.len().saturating_sub(1) as u32)
                            };
                            if let Some(hops) = hops_opt {
                                if hops <= wartime_max_hops || !at_war {
                                    veteran_candidates.push((
                                        hops,
                                        u32::MAX.saturating_sub(sh.age_months),
                                        sh.id.clone(),
                                        sh.name.clone(),
                                    ));
                                }
                            }
                        }
                    }
                }
            }
        }
        veteran_candidates.sort();
        (
            veteran_candidates,
            class_total,
            total_warships,
            active_warships_on_station,
            active_class_on_station,
            yard_hq_sys,
            Some(cert_score),
        )
    };

    let plan_ctx = serde_json::json!({
        "at_war": at_war,
        "total_warships": i64::from(total_warships),
        "owned_systems_count": i64::from(owned_systems_count),
        "active_warships_on_station": i64::from(active_warships_on_station),
        "active_class_on_station": i64::from(active_class_on_station),
        "any_in_refit": any_in_refit_now,
    });
    let plan_res = if let Some((pre, _, _)) = pre_opt.filter(|(p, _, _)| p.plan_ctx == plan_ctx) {
        pre.plan_res.clone()
    } else if crate::v2::policy_host::is_in_daily_sim_phase() {
        evaluate_modernization_dispatch_plan_baked(
            world.data(),
            active_pitch_luts(world),
            &plan_ctx,
        )
    } else {
        crate::v2::policy_host::eval_world_lua_policy(
            world,
            "shipbuilding/admiralty_pitch.lua",
            "evaluate_modernization_dispatch_plan",
            &plan_ctx,
        )?
    };
    let rotational_drydock_slots = plan_res
        .get("rotational_drydock_slots")
        .and_then(|v| v.as_i64())
        .unwrap_or(0)
        .max(0) as usize;
    let min_spatial_coverage = plan_res
        .get("min_spatial_coverage")
        .and_then(|v| v.as_i64())
        .unwrap_or(3)
        .max(1) as u32;

    let extra_reserve_cr = world.data().i64_at(
        "/shipbuilding/pitch_and_admiralty/admiralty_eval/treasury_extra_reserve_cr",
        800,
    );
    let pol_acc = AccountId::Polity(polity_id.to_string());
    let reserve_floor = world
        .polities
        .get(polity_id)
        .map(|p| super::public_finance::reserve(world, p) + Milli::from_int(extra_reserve_cr))
        .unwrap_or(Milli::from_int(extra_reserve_cr));
    let mut spendable = (world.ledger.balance(&pol_acc) - reserve_floor).max(Milli::ZERO);

    let scale = certified_bp.hull_class.yard_scale();
    let is_titan = certified_bp
        .block_layout
        .as_ref()
        .is_some_and(|l| l.chassis == crate::v2::ship_blocks::BlockChassisTier::Titan);
    let (daily_labor, core_res) = if let Some((pre, true, _)) = pre_opt {
        (pre.daily_labor, pre.core_res.clone())
    } else {
        let min_daily_refit_rate = world
            .data()
            .u32_at(
                "/shipbuilding/pitch_and_admiralty/modernization_and_follow_on/min_daily_refit_rate",
                16,
            )
            .max(1);
        let fallback_daily_refit_rate = world
            .data()
            .u32_at(
                "/shipbuilding/pitch_and_admiralty/modernization_and_follow_on/fallback_daily_refit_rate",
                20,
            )
            .max(1);
        let daily_labor = world
            .corps
            .get(corp_id)
            .map(|c| {
                let wf = corp_industry::compute_corp_workforce_efficiency_bp(world, c);
                crate::v2::corp_industry::yard_effective_daily_labor_with_bundle(
                    &rules_data,
                    rules_luts.as_deref(),
                    c,
                    scale,
                    wf,
                )
                .max(min_daily_refit_rate)
            })
            .unwrap_or(fallback_daily_refit_rate);

        let cert_score = cert_score_opt.unwrap_or_else(|| {
            cached_ship_capability_score(&rules_data, &mut score_cache, &certified_bp.specs)
        });
        let baseline_specs = crate::v2::military::compute_frozen_blueprint_specs_for_data(
            &rules_data,
            certified_bp.hull_class,
            1,
            1,
            1,
            0,
            "proc_standard",
        );
        let base_score =
            cached_ship_capability_score(&rules_data, &mut score_cache, &baseline_specs).max(1)
                as i64;
        let core_ctx = serde_json::json!({
            "ship_build_time_scale_bp": i64::from(world.rules_cfg.ship_build_time_scale_bp),
            "daily_labor": i64::from(daily_labor),
            "bp_labor_hours": i64::from(certified_bp.specs.labor_hours),
            "scale_key": pitch_scale_profile_key(scale, is_titan),
            "bom_cost_milli": certified_bp.specs.estimated_cost.raw(),
            "estimated_cost_milli": certified_bp.specs.estimated_cost.raw(),
            "daily_berth_opex_milli": 0,
            "cap_score": cert_score as i64,
            "base_score": base_score,
        });
        let core_res = if let Some((pre, _, _)) = pre_opt.filter(|(p, _, _)| p.core_ctx == core_ctx)
        {
            pre.core_res.clone()
        } else if crate::v2::policy_host::is_in_daily_sim_phase() {
            compute_program_build_schedule_core_baked(
                world.data(),
                active_pitch_luts(world),
                &core_ctx,
            )
        } else {
            crate::v2::policy_host::eval_world_lua_policy(
                world,
                "shipbuilding/admiralty_pitch.lua",
                "compute_program_build_schedule_core",
                &core_ctx,
            )?
        };
        (daily_labor, core_res)
    };
    let tech_premium_bp = core_res
        .get("tech_premium_bp")
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    let monopoly_markup_bp = core_res
        .get("monopoly_markup_bp")
        .and_then(|v| v.as_i64())
        .unwrap_or(11_600);

    let min_refit_price_cr = world.data().i64_at(
        "/shipbuilding/pitch_and_admiralty/modernization_and_follow_on/min_refit_price_cr",
        150,
    );
    let mut total_budget_committed = Milli::ZERO;
    let mut refits_launched = 0u32;
    let mut local_market_clean = pre_opt.is_some_and(|(_, _, mc)| mc);

    // 1. Launch up to `rotational_drydock_slots` funded component-diff Modernization Refits!
    for (hops_to_yard, _, vet_ship_id, vet_ship_name) in
        veteran_candidates.into_iter().take(rotational_drydock_slots)
    {
        let quote = if local_market_clean {
            if let Some(q) = pre_opt.and_then(|(pre, _, _)| pre.quotes.get(&vet_ship_id).cloned()) {
                q
            } else {
                let Some(ship_snap) = world.assets.ships.get(&vet_ship_id).cloned() else {
                    continue;
                };
                compute_component_diff_refit_quote(
                    world,
                    corp_id,
                    polity_id,
                    Some(&ship_snap),
                    certified_bp,
                    monopoly_markup_bp,
                    tech_premium_bp,
                    daily_labor,
                )
            }
        } else {
            let Some(ship_snap) = world.assets.ships.get(&vet_ship_id).cloned() else {
                continue;
            };
            compute_component_diff_refit_quote(
                world,
                corp_id,
                polity_id,
                Some(&ship_snap),
                certified_bp,
                monopoly_markup_bp,
                tech_premium_bp,
                daily_labor,
            )
        };
        let refit_price = quote
            .net_contract_price
            .max(Milli::from_int(min_refit_price_cr));
        if spendable < refit_price {
            break;
        }
        launch_single_modernization_refit(
            world,
            pitch_id,
            corp_id,
            polity_id,
            &vet_ship_id,
            &vet_ship_name,
            certified_bp,
            quote,
            &yard_hq_sys,
            hops_to_yard,
        )?;
        spendable -= refit_price;
        total_budget_committed += refit_price;
        refits_launched += 1;
        local_market_clean = false;
    }

    let spatial_quantity_shortage =
        active_warships_on_station.saturating_sub(refits_launched) < min_spatial_coverage;
    let small_max_class_total = world.data().u32_at(
        "/shipbuilding/pitch_and_admiralty/modernization_and_follow_on/small_follow_on_max_class_total",
        12,
    );
    let can_sustain_follow_on = world.polities.get(polity_id).is_some_and(|pol| {
        let s = if local_market_clean {
            pre_opt
                .map(|(pre, _, _)| pre.sustain.clone())
                .unwrap_or_else(|| {
                    evaluate_emergent_naval_sustainability(world, pol, scale, is_titan)
                })
        } else {
            evaluate_emergent_naval_sustainability(world, pol, scale, is_titan)
        };
        match scale {
            YardScale::Small => s.can_sustain_additional_hull && class_total < small_max_class_total,
            YardScale::Medium | YardScale::Capital => s.can_sustain_additional_hull,
        }
    });
    let min_series_price_cr = world.data().i64_at(
        "/shipbuilding/pitch_and_admiralty/modernization_and_follow_on/min_series_price_cr",
        500,
    );
    let slow_mult = world
        .data()
        .i64_at(
            "/shipbuilding/pitch_and_admiralty/modernization_and_follow_on/follow_on_deadline_slow_mult",
            2,
        )
        .max(1) as u64;
    let proto_mult = world
        .data()
        .i64_at(
            "/shipbuilding/pitch_and_admiralty/modernization_and_follow_on/follow_on_deadline_proto_mult",
            3,
        )
        .max(1) as u64;
    let min_deadline_days = world
        .data()
        .i64_at(
            "/shipbuilding/pitch_and_admiralty/modernization_and_follow_on/follow_on_min_deadline_days",
            360,
        )
        .max(1) as u64;
    let series_price = schedule
        .monopoly_series_unit_price
        .max(Milli::from_int(min_series_price_cr));

    if world.rules_cfg.rolling_milestone_capital_enabled
        && matches!(scale, YardScale::Medium | YardScale::Capital)
    {
        let stages = super::contracts::split_price_into_three_rolling_stages_for_world(world, series_price);
        let stage0 = stages[0].0 + stages[0].1;
        let has_active_rmc_in_flight = world.contracts.procurements.values().any(|pc| {
            pc.buyer_polity == polity_id
                && pc.status == ProcurementStatus::Active
                && pc.hull_class.yard_scale() == scale
                && pc.settlement_mode == crate::v2::types::SettlementMode::RollingMilestone
        });
        if (refits_launched == 0 || spatial_quantity_shortage)
            && !has_active_rmc_in_flight
            && can_sustain_follow_on
            && spendable >= stage0
        {
            let ctr_id = world.ids.alloc("b1ord");
            let deadline_day = world.clock.day
                + (schedule.slow_tempo_new_build_days as u64 * slow_mult)
                    .max(schedule.prototype_drydock_days as u64 * proto_mult)
                    .max(min_deadline_days);
            super::contracts::award_rolling_milestone_contract_with_id(
                world,
                Some(&ctr_id),
                polity_id,
                corp_id,
                &certified_bp.id,
                certified_bp.hull_class,
                deadline_day,
                &stages,
            )?;
            total_budget_committed += stage0;
        }
    } else if (refits_launched == 0 || spatial_quantity_shortage)
        && can_sustain_follow_on
        && spendable >= series_price
    {
        let ctr_id = world.ids.alloc("b1ord");
        let lot_id = world.ids.alloc("lot");
        world.ledger.transfer(
            pol_acc,
            AccountId::Corp(corp_id.to_string()),
            series_price,
            format!("Block I 定型列装专单 {ctr_id} 全款"),
            None,
        )?;
        if let Some(c) = world.corps.get_mut(corp_id) {
            c.monthly_revenue_acc += series_price;
            c.monthly_state_rev_acc += series_price;
        }
        if let Some(pol) = world.polities.get_mut(polity_id) {
            pol.last_monthly_expense += series_price;
        }
        let deadline_day = world.clock.day
            + (schedule.slow_tempo_new_build_days as u64 * slow_mult)
                .max(schedule.prototype_drydock_days as u64 * proto_mult)
                .max(min_deadline_days);
        world.contracts.procurements.insert(
            ctr_id.clone(),
            ProcurementContract {
                id: ctr_id.clone(),
                buyer_polity: polity_id.to_string(),
                seller_is_player_corp: true,
                seller_id: corp_id.to_string(),
                blueprint_id: Some(certified_bp.id.clone()),
                hull_class: certified_bp.hull_class,
                total_price: series_price,
                tax_bp_at_award: world.charter.corp_tax_bp,
                deadline_day,
                is_requisition: false,
                lots: vec![DeliveryLot {
                    lot_id,
                    contract_id: ctr_id,
                    unit_price: series_price,
                    advance_released: true,
                    progress_released: true,
                    retention_released: true,
                    build_job_id: None,
                    delivered_ship_id: None,
                    status: DeliveryLotStatus::Queued,
                }],
                status: ProcurementStatus::Active,
                settlement_mode: crate::v2::types::SettlementMode::LegacyPrepaid,
                milestone_schedule: None,
                spec_revision: 1,
                law_epoch: world.law_epoch,
            },
        );
        total_budget_committed += series_price;
    }

    Ok((total_budget_committed, refits_launched))
}

#[allow(clippy::too_many_arguments)]
pub fn launch_single_modernization_refit_pub(
    world: &mut WorldV2,
    pitch_id: &str,
    corp_id: &str,
    polity_id: &str,
    ship_id: &str,
    ship_name: &str,
    certified_bp: &BlueprintV2,
    quote: RefitQuoteBreakdown,
    yard_hq_sys: &str,
    hops_to_yard: u32,
) -> Result<String, CoreError> {
    launch_single_modernization_refit(
        world,
        pitch_id,
        corp_id,
        polity_id,
        ship_id,
        ship_name,
        certified_bp,
        quote,
        yard_hq_sys,
        hops_to_yard,
    )
}

#[allow(clippy::too_many_arguments)]
fn launch_single_modernization_refit(
    world: &mut WorldV2,
    pitch_id: &str,
    corp_id: &str,
    polity_id: &str,
    ship_id: &str,
    ship_name: &str,
    certified_bp: &BlueprintV2,
    quote: RefitQuoteBreakdown,
    yard_hq_sys: &str,
    hops_to_yard: u32,
) -> Result<String, CoreError> {
    let rules_data = world.data_arc();
    let min_refit_price_cr = world.data().i64_at(
        "/shipbuilding/pitch_and_admiralty/modernization_and_follow_on/min_refit_price_cr",
        150,
    );
    let refit_adv_bp = world
        .data()
        .i64_at(
            "/shipbuilding/pitch_and_admiralty/modernization_and_follow_on/refit_advance_tranche_bp",
            5_000,
        )
        .clamp(0, 10_000);
    let jit_fallback_bp = world.data().i64_at(
        "/shipbuilding/pitch_and_admiralty/modernization_and_follow_on/refit_jit_fallback_share_bp",
        4_200,
    );
    let refit_price = quote
        .net_contract_price
        .max(Milli::from_int(min_refit_price_cr));
    let pol_acc = AccountId::Polity(polity_id.to_string());
    let corp_acc = AccountId::Corp(corp_id.to_string());
    let contract_id = world.ids.alloc("mrefit");
    let refit_job_id = world.ids.alloc("rfjob");

    let adv = refit_price.mul_bp_floor(refit_adv_bp);
    let ret = refit_price - adv;

    let esc_adv = AccountId::Escrow {
        contract_id: contract_id.clone(),
        sub: EscrowSubAccount::Advance,
    };
    let esc_ret = AccountId::Escrow {
        contract_id: contract_id.clone(),
        sub: EscrowSubAccount::Retention,
    };

    world.ledger.transfer(
        pol_acc.clone(),
        esc_adv.clone(),
        adv,
        format!("现役舰现代化改装 {contract_id} 首期托管款 (50%)"),
        None,
    )?;
    world.ledger.transfer(
        pol_acc,
        esc_ret,
        ret,
        format!("现役舰现代化改装 {contract_id} 出坞验收托管款 (50%)"),
        None,
    )?;
    world.ledger.transfer(
        esc_adv.clone(),
        corp_acc.clone(),
        adv,
        format!("现役舰现代化改装 {contract_id} 拨付开工换件款"),
        None,
    )?;
    world.ledger.close_account(&esc_adv)?;

    if let Some(pol) = world.polities.get_mut(polity_id) {
        pol.last_monthly_expense += refit_price;
    }
    if let Some(c) = world.corps.get_mut(corp_id) {
        c.monthly_revenue_acc += adv;
        c.monthly_state_rev_acc += adv;
    }

    // Purchase ONLY the net component-diff BOM (after automatic old-part salvage offset!) via JIT
    let host_pid = world
        .corps
        .get(corp_id)
        .map(|c| c.host_polity_id.clone())
        .unwrap_or_else(|| polity_id.to_string());
    let direct_cost_paid = if quote.net_refit_bom.is_empty() {
        Milli::ZERO
    } else {
        match vic3_economy::settle_jit(
            world,
            corp_id,
            &quote.net_refit_bom,
            JitProcurementChannel::AutoCheapest,
            None,
            &format!("跨代改装差量换件包 {}", certified_bp.name),
            vic3_economy::JitUse::Consume,
        ) {
            Ok((paid, _, _, _)) => paid,
            Err(_) => {
                let fallback = adv
                    .mul_bp_floor(jit_fallback_bp)
                    .min(world.ledger.balance(&corp_acc));
                if fallback > Milli::ZERO {
                    world.ledger.transfer(
                        corp_acc,
                        AccountId::Households(host_pid),
                        fallback,
                        format!("跨代改装 {contract_id} 换件工料费"),
                        None,
                    )?;
                }
                fallback
            }
        }
    };
    if let Some(c) = world.corps.get_mut(corp_id) {
        c.monthly_cogs_acc += direct_cost_paid;
    }

    // Automatically choose execution style from actual engineering scope (driven by Layer-1 JSON!):
    // - Non-keel partial / exterior upgrades (`changed_subsystem_share_bp <= rolling_zone_max_share_bp`):
    //   `RollingZoneExterior` (sectional isolation labor %, ship stays LIVE in port!);
    // - Major core / propulsion / full-ship overhaul: `FullDrydockOverhaul` (1.0x labor, full fleet detachment in drydock).
    let refit_cfg = world.data().shipbuilding_formulas.component_diff_refit.clone();
    let execution_style = if quote.changed_subsystem_share_bp <= refit_cfg.rolling_zone_max_share_bp {
        RefitExecutionStyle::RollingZoneExterior
    } else {
        RefitExecutionStyle::FullDrydockOverhaul
    };

    let (previous_fleet_id, original_system_id, ship_accel, veteran_rel_bp, ship_age_months) = {
        let sh = world.assets.ships.get(ship_id);
        let prev_fid = sh.and_then(|s| s.fleet_id.clone());
        let orig_sys = sh
            .map(|s| match &s.location {
                LocationId::System(sid) | LocationId::Depot(sid) => sid.clone(),
                LocationId::InTransit { from, .. } => from.clone(),
                LocationId::TradeGate => yard_hq_sys.to_string(),
            })
            .unwrap_or_else(|| yard_hq_sys.to_string());
        let accel = sh.map(|s| s.specs.accel_milli).unwrap_or(4_000);
        let rel = sh.map(|s| s.specs.reliability_bp).unwrap_or(9_000);
        let age = sh.map(|s| s.age_months).unwrap_or(0);
        (prev_fid, orig_sys, accel, rel, age)
    };
    let recall_transit_days_remaining = if hops_to_yard == 0 {
        0
    } else {
        hops_to_yard.saturating_mul(crate::v2::military::hop_travel_days_for_data(&rules_data, ship_accel))
    };

    // Only `FullDrydockOverhaul` physically detaches the hull out of its active fleet!
    // `RollingZoneExterior` works zone-by-zone / externally while the ship stays live in port!
    if execution_style == RefitExecutionStyle::FullDrydockOverhaul {
        if let Some(ref fid) = previous_fleet_id {
            if let Some(pol) = world.polities.get_mut(polity_id) {
                if let Some(flt) = pol.fleets.get_mut(fid) {
                    flt.ship_ids.retain(|sid| sid != ship_id);
                }
            }
        }
        if let Some(sh) = world.assets.ships.get_mut(ship_id) {
            sh.fleet_id = None;
            if recall_transit_days_remaining == 0 && !yard_hq_sys.is_empty() {
                sh.location = LocationId::System(yard_hq_sys.to_string());
            }
        }
    }

    // Inherit veteran hull service-proven reliability (maintenance-aged hull + wiring shake-down bonus):
    // strictly superior to a fresh green ship of the same new blueprint!
    let vet_base_bonus = world.data().u32_at(
        "/shipbuilding/pitch_and_admiralty/modernization_and_follow_on/refit_veteran_base_bonus_bp",
        120,
    );
    let vet_per_month = world.data().u32_at(
        "/shipbuilding/pitch_and_admiralty/modernization_and_follow_on/refit_veteran_per_month_bp",
        6,
    );
    let vet_max_bonus = world.data().u32_at(
        "/shipbuilding/pitch_and_admiralty/modernization_and_follow_on/refit_veteran_max_bonus_bp",
        480,
    );
    let vet_rel_min = world.data().u32_at(
        "/shipbuilding/pitch_and_admiralty/modernization_and_follow_on/refit_veteran_rel_min_bp",
        7_000,
    );
    let vet_rel_max = world
        .data()
        .u32_at(
            "/shipbuilding/pitch_and_admiralty/modernization_and_follow_on/refit_veteran_rel_max_bp",
            9_920,
        )
        .max(vet_rel_min);
    let maint_rel = world
        .assets
        .ship_maintenance
        .get(ship_id)
        .map(|m| m.hull_reliability_bp)
        .unwrap_or(veteran_rel_bp);
    let veteran_shakedown_bonus = vet_base_bonus
        .saturating_add(ship_age_months.saturating_mul(vet_per_month))
        .min(vet_max_bonus);
    let inherited_reliability_bp = veteran_rel_bp
        .max(maint_rel)
        .saturating_add(veteran_shakedown_bonus)
        .clamp(vet_rel_min, vet_rel_max);

    let scale = certified_bp.hull_class.yard_scale();
    let min_labor = refit_cfg.min_refit_labor_hours.max(1);
    let min_days = refit_cfg.min_refit_days.max(1);
    let rolling_pct = refit_cfg.rolling_zone_labor_pct.max(1);
    let base_labor = quote.refit_labor_hours.max(min_labor);
    let total_labor = if execution_style == RefitExecutionStyle::RollingZoneExterior {
        ((base_labor as u64 * rolling_pct) / 100).max(min_labor as u64) as u32
    } else {
        base_labor
    };
    let est_work_days = if execution_style == RefitExecutionStyle::RollingZoneExterior {
        ((quote.refit_drydock_days as u64 * rolling_pct) / 100).max(min_days as u64) as u32
    } else {
        quote.refit_drydock_days
    };
    let estimated_days = est_work_days.saturating_add(recall_transit_days_remaining);

    world.contracts.pitch_book.refit_jobs.insert(
        refit_job_id.clone(),
        ModernizationRefitJob {
            id: refit_job_id.clone(),
            pitch_id: pitch_id.to_string(),
            contract_id,
            corp_id: corp_id.to_string(),
            polity_id: polity_id.to_string(),
            ship_id: ship_id.to_string(),
            ship_name: ship_name.to_string(),
            hull_class: certified_bp.hull_class,
            yard_scale: scale,
            target_blueprint_id: certified_bp.id.clone(),
            target_blueprint_name: certified_bp.name.clone(),
            certified_specs: certified_bp.specs.clone(),
            contract_price: refit_price,
            direct_cost_paid,
            total_labor,
            completed_labor: 0,
            started_day: world.clock.day,
            estimated_days,
            execution_style,
            previous_fleet_id,
            original_system_id,
            shipyard_system_id: yard_hq_sys.to_string(),
            recall_transit_days_remaining,
            inherited_reliability_bp,
            quote_breakdown: quote,
        },
    );

    Ok(refit_job_id)
}

/// Execute `Block IA` dock rectification on a `MinorShortfall` or `SafetyRedlineFailed` prototype:
/// dampens 75% of negative coupling residuals, funds real rework (`Polity -> Corp -> Households`),
/// preserves the real hull asset, and certifies Block I!
fn execute_block_1a_rectification(
    world: &mut WorldV2,
    pitch_id: &str,
    contract_id: &str,
    ship_id: &str,
    report: &SeaTrialCalibrationReport,
) -> Result<String, CoreError> {
    let proposal = world.contracts.pitch_book.proposals[pitch_id].clone();
    let pol_acc = AccountId::Polity(proposal.target_polity_id.clone());
    let corp_acc = AccountId::Corp(proposal.corp_id.clone());
    let host_pid = world
        .corps
        .get(&proposal.corp_id)
        .map(|c| c.host_polity_id.clone())
        .unwrap_or_else(|| proposal.target_polity_id.clone());

    let rect_ctx = serde_json::json!({
        "rect_cost_milli": report.rect_cost.raw(),
        "cost_overrun_share_bp": i64::from(proposal.cost_overrun_share_bp),
        "measured_specs": {
            "firepower_milli": report.measured_specs.firepower_milli,
            "delta_v_milli": report.measured_specs.delta_v_milli,
            "armor_milli": report.measured_specs.armor_milli,
            "max_hp_milli": report.measured_specs.max_hp_milli,
            "power_gen_milli": report.measured_specs.power_gen_milli,
            "power_draw_milli": report.measured_specs.power_draw_milli,
            "heat_diss_milli": report.measured_specs.heat_diss_milli,
            "heat_gen_milli": report.measured_specs.heat_gen_milli,
        },
        "predicted_specs": {
            "firepower_milli": proposal.predicted_specs.firepower_milli,
            "delta_v_milli": proposal.predicted_specs.delta_v_milli,
            "armor_milli": proposal.predicted_specs.armor_milli,
            "max_hp_milli": proposal.predicted_specs.max_hp_milli,
        },
    });
    let rect_res = if crate::v2::policy_host::is_in_daily_sim_phase() {
        evaluate_block_1a_rectification_baked(
            world.data(),
            active_pitch_luts(world),
            &rect_ctx,
        )
    } else {
        crate::v2::policy_host::eval_world_lua_policy(
            world,
            "shipbuilding/ship_pricing_and_revision.lua",
            "evaluate_block_1a_rectification",
            &rect_ctx,
        )?
    };
    let crown_rect_share = Milli(
        rect_res
            .get("crown_rect_share_milli")
            .and_then(|v| v.as_i64())
            .unwrap_or(0),
    );
    let corp_rework_outlay = Milli(
        rect_res
            .get("corp_rework_outlay_milli")
            .and_then(|v| v.as_i64())
            .unwrap_or(50_000),
    );

    if world.ledger.balance(&pol_acc) < crown_rect_share {
        return Err(CoreError::InvalidAction(format!(
            "国库余额不足以拨付 Block IA 整改专款（需 {} Cr）",
            fmt_milli_int(crown_rect_share)
        )));
    }
    if world.ledger.balance(&corp_acc) + crown_rect_share < corp_rework_outlay {
        return Err(CoreError::InvalidAction(
            "船厂可用资金不足以承担 Block IA 返坞整改工料费".into(),
        ));
    }

    if crown_rect_share > Milli::ZERO {
        world.ledger.transfer(
            pol_acc,
            corp_acc.clone(),
            crown_rect_share,
            format!("原型舰 {contract_id} Block IA 返坞整改追加专款"),
            None,
        )?;
        if let Some(pol) = world.polities.get_mut(&proposal.target_polity_id) {
            pol.last_monthly_expense += crown_rect_share;
        }
        if let Some(c) = world.corps.get_mut(&proposal.corp_id) {
            c.monthly_revenue_acc += crown_rect_share;
            c.monthly_state_rev_acc += crown_rect_share;
        }
    }
    world.ledger.transfer(
        corp_acc,
        AccountId::Households(host_pid),
        corp_rework_outlay,
        format!("原型舰 {contract_id} Block IA 返坞阻尼与热控整改工料"),
        None,
    )?;
    if let Some(c) = world.corps.get_mut(&proposal.corp_id) {
        c.monthly_cogs_acc += corp_rework_outlay;
    }

    let mut rectified = report.measured_specs.clone();
    rectified.firepower_milli = rect_res
        .get("firepower_milli")
        .and_then(|v| v.as_i64())
        .unwrap_or(rectified.firepower_milli);
    rectified.delta_v_milli = rect_res
        .get("delta_v_milli")
        .and_then(|v| v.as_i64())
        .unwrap_or(rectified.delta_v_milli);
    rectified.armor_milli = rect_res
        .get("armor_milli")
        .and_then(|v| v.as_i64())
        .unwrap_or(rectified.armor_milli);
    rectified.max_hp_milli = rect_res
        .get("max_hp_milli")
        .and_then(|v| v.as_i64())
        .unwrap_or(rectified.max_hp_milli);
    rectified.power_gen_milli = rect_res
        .get("power_gen_milli")
        .and_then(|v| v.as_i64())
        .unwrap_or(rectified.power_gen_milli.max(rectified.power_draw_milli));
    rectified.heat_diss_milli = rect_res
        .get("heat_diss_milli")
        .and_then(|v| v.as_i64())
        .unwrap_or(rectified.heat_diss_milli.max(rectified.heat_gen_milli));

    let cred_recovery_bp = rect_res
        .get("credibility_recovery_bp")
        .and_then(|v| v.as_i64())
        .unwrap_or(250);
    let follow_on_scale_bp = rect_res
        .get("follow_on_price_scale_bp")
        .and_then(|v| v.as_i64())
        .unwrap_or(9_800);

    let pitch_cfg = world.data().peacetime_and_pitch.pitch.clone();
    let cur_cred = world
        .contracts
        .pitch_book
        .credibility_bp_with_policy(&proposal.corp_id, &pitch_cfg);
    world.contracts.pitch_book.set_credibility_bp_with_policy(
        &proposal.corp_id,
        cur_cred + cred_recovery_bp,
        &pitch_cfg,
    );

    if let Some(p) = world.contracts.pitch_book.proposals.get_mut(pitch_id) {
        if let Some(ref mut rep) = p.sea_trial_report {
            rep.measured_specs = rectified.clone();
            rep.outcome = SeaTrialOutcome::OnTargetOrExceeded;
        }
    }

    let agreed_total = proposal
        .agreed_prototype_price
        .unwrap_or(proposal.current_ask_price);
    certify_block_i_and_dispatch_orders(
        world,
        pitch_id,
        contract_id,
        ship_id,
        &rectified,
        agreed_total,
        follow_on_scale_bp,
    )
}

/// Convert a `SafetyRedlineFailed` prototype hull into a heavy merchant vessel:
/// - Refunds unspent `Escrow::Retention` cleanly back to `AccountId::Polity` and closes `Escrow` (SFC I4!);
/// - **NEVER deletes `ship_id` from `world.assets.ships`** — strips unstable combat overdrive,
///   configures heavy cargo bays, and either sells title to a funded merchant guild (`NpcEco` / `DomesticCorpPool`)
///   or retains the physical heavy freighter in `OwnerId::Corp` fleet!
fn convert_redline_hull_to_merchant(
    world: &mut WorldV2,
    pitch_id: &str,
    contract_id: &str,
    ship_id: &str,
) -> Result<String, CoreError> {
    let rules_data = world.data_arc();
    let proposal = world.contracts.pitch_book.proposals[pitch_id].clone();
    if !world.assets.ships.contains_key(ship_id) {
        return Err(CoreError::InvalidAction(format!(
            "找不到待改建原型船体资产: {ship_id}"
        )));
    }

    // 1. Refund remaining `Escrow::Retention` back to `Polity` and close all escrow sub-accounts (SFC I4!)
    let agreed_total = proposal
        .agreed_prototype_price
        .unwrap_or(proposal.current_ask_price);
    let esc_ret = AccountId::Escrow {
        contract_id: contract_id.to_string(),
        sub: EscrowSubAccount::Retention,
    };
    let ret_bal = world.ledger.balance(&esc_ret);
    let already_paid = (agreed_total - ret_bal).max(Milli::ZERO);
    let (_to_corp, refunded_to_polity) = close_all_pitch_escrows_settling_target(
        world,
        contract_id,
        &proposal.target_polity_id,
        &proposal.corp_id,
        agreed_total,
        already_paid,
    )?;

    // 2. Reconfigure the physical hull in-place as a heavy merchant freighter (NEVER delete `ship_id`!)
    let (cur_cmd_sz, cur_fp, cur_cargo) = world
        .assets
        .ships
        .get(ship_id)
        .map(|s| {
            (
                s.specs.hull_class.command_size_with_data(&rules_data).max(1) as i64,
                s.specs.firepower_milli,
                s.specs.cargo_cap_milli,
            )
        })
        .unwrap_or((1, 0, 0));
    let conv_ctx = serde_json::json!({
        "mode": "redline_merchant",
        "estimated_cost_milli": proposal.frozen_blueprint.specs.estimated_cost.raw(),
        "command_size": cur_cmd_sz,
        "firepower_milli": cur_fp,
        "cargo_cap_milli": cur_cargo,
    });
    let conv_res = if crate::v2::policy_host::is_in_daily_sim_phase() {
        evaluate_failed_hull_conversion_baked(
            world.data(),
            active_pitch_luts(world),
            &conv_ctx,
        )
    } else {
        crate::v2::policy_host::eval_world_lua_policy(
            world,
            "shipbuilding/ship_pricing_and_revision.lua",
            "evaluate_failed_hull_conversion",
            &conv_ctx,
        )?
    };
    let merchant_ask = Milli(
        conv_res
            .get("merchant_ask_milli")
            .and_then(|v| v.as_i64())
            .unwrap_or(0),
    );
    let merch_fp = conv_res
        .get("firepower_milli")
        .and_then(|v| v.as_i64())
        .unwrap_or(8_000);
    let merch_cargo = conv_res
        .get("cargo_cap_milli")
        .and_then(|v| v.as_i64())
        .unwrap_or(120_000);

    let guild_id = "npc_shipyard_iron".to_string();
    let guild_acc = AccountId::NpcEco(guild_id.clone());
    let guild_bal = world.ledger.balance(&guild_acc);
    let sale_proceeds = if guild_bal >= merchant_ask && merchant_ask > Milli::ZERO {
        world.ledger.transfer(
            guild_acc,
            AccountId::Corp(proposal.corp_id.clone()),
            merchant_ask,
            format!("红线原型船壳 {ship_id} 降级改建重型武装商船转售"),
            None,
        )?;
        if let Some(c) = world.corps.get_mut(&proposal.corp_id) {
            c.monthly_revenue_acc += merchant_ask;
            c.total_deliveries += 1;
        }
        merchant_ask
    } else {
        Milli::ZERO
    };

    world.governance.ground_warfare.ship_ground_slices.remove(ship_id);
    crate::v2::ship_cohorts::disembark_all_cohorts_to_origin_pools(world, ship_id)?;
    let new_owner = if sale_proceeds > Milli::ZERO {
        OwnerId::NpcEco(guild_id)
    } else {
        OwnerId::Corp(proposal.corp_id.clone())
    };
    world.assets.transfer_ship_owner(ship_id, new_owner)?;
    if let Some(sh) = world.assets.ships.get_mut(ship_id) {
        sh.name = format!("{}·改重型远洋商船", proposal.blueprint_name);
        sh.specs.hull_class = HullClass::Freighter;
        sh.specs.firepower_milli = merch_fp;
        sh.specs.cargo_cap_milli = merch_cargo;
        sh.crew_assigned = sh.specs.crew_nominal;
        sh.fleet_id = None;
    }
    mature_blueprint_components_from_sea_trial(
        world,
        &proposal.corp_id,
        &proposal.blueprint_id,
        &proposal.frozen_blueprint,
        Some(ship_id),
    );

    let now_day = world.clock.day;
    let note = format!(
        "红线原型船体保留并改建重型商船 ({pitch_id} / 船体 {ship_id})：退回国库尾款托管 {} Cr，实体船壳改建为远洋重商船{}",
        fmt_milli_int(refunded_to_polity),
        if sale_proceeds > Milli::ZERO {
            format!("并转售行会回笼 {} Cr", fmt_milli_int(sale_proceeds))
        } else {
            "编入公司自营远洋船队".to_string()
        }
    );

    if let Some(p) = world.contracts.pitch_book.proposals.get_mut(pitch_id) {
        p.merchant_converted = true;
        p.updated_day = now_day;
        p.admiralty_notes.push(format!("D{now_day} {note}"));
        p.stage = PitchStage::RedlineFailed {
            hull_ship_id: Some(ship_id.to_string()),
        };
    }

    world.ledger.verify_invariants()?;
    Ok(note)
}

// ============================= AI Integration Helpers (`ai.rs` Daily & Monthly Hooks) =============================

fn evaluate_sea_trial_outcome_baked(
    data: &sc_v2_data::types::CompiledV2Data,
    luts: Option<&sc_v2_data::ops::lut::BakedLutBank>,
    ctx: &serde_json::Value,
) -> serde_json::Value {
    use sc_v2_data::ops::math::clamp_i64;
    let es = pitch_section(
        data,
        luts,
        "/pitch_daily/escrow_and_sea_trial",
        "/shipbuilding/pitch_and_admiralty/escrow_and_sea_trial",
    );
    let serial_tol = json_i64(Some(ctx), "serial_tolerance_bp", 0);
    let p_min = json_i64(es, "perf_delta_clamp_min_bp", -1_550);
    let p_max = json_i64(es, "perf_delta_clamp_max_bp", 1_350);
    let fire_delta = clamp_i64(json_i64(Some(ctx), "bias_fire_bp", 0) + serial_tol, p_min, p_max);
    let dv_delta = clamp_i64(json_i64(Some(ctx), "bias_dv_bp", 0) + serial_tol / 2, p_min, p_max);
    let armor_delta = clamp_i64(json_i64(Some(ctx), "bias_armor_bp", 0) + serial_tol, p_min, p_max);
    let cost_delta = clamp_i64(
        json_i64(Some(ctx), "bias_cost_bp", 0) - serial_tol / 2,
        json_i64(es, "cost_delta_clamp_min_bp", -900),
        json_i64(es, "cost_delta_clamp_max_bp", 1_500),
    );

    let w_den = json_i64(es, "composite_weight_den", 10).max(1);
    let composite_delta = (fire_delta * json_i64(es, "composite_fire_weight", 4)
        + dv_delta * json_i64(es, "composite_dv_weight", 3)
        + armor_delta * json_i64(es, "composite_armor_weight", 3))
        / w_den;
    let worst_axis = fire_delta.min(dv_delta.min(armor_delta));

    let p_draw = json_i64(Some(ctx), "power_draw_milli", 0);
    let p_gen = json_i64(Some(ctx), "power_gen_milli", 0);
    let h_gen = json_i64(Some(ctx), "heat_gen_milli", 0);
    let h_diss = json_i64(Some(ctx), "heat_diss_milli", 0);
    let red_pct = json_i64(es, "power_heat_redline_pct", 70);
    let thermal_or_power_redline =
        (p_draw > 0 && p_gen * 100 < p_draw * red_pct) || (h_gen > 0 && h_diss * 100 < h_gen * red_pct);

    let outcome = if thermal_or_power_redline
        || worst_axis < json_i64(es, "redline_worst_axis_cutoff_bp", -1_200)
        || composite_delta < json_i64(es, "redline_composite_cutoff_bp", -1_050)
    {
        "safety_redline_failed"
    } else if composite_delta < json_i64(es, "minor_shortfall_composite_cutoff_bp", -399)
        || worst_axis < json_i64(es, "minor_shortfall_worst_axis_cutoff_bp", -850)
    {
        "minor_shortfall"
    } else {
        "on_target_or_exceeded"
    };

    serde_json::json!({
        "fire_delta_bp": fire_delta,
        "dv_delta_bp": dv_delta,
        "armor_delta_bp": armor_delta,
        "real_cost_delta_bp": cost_delta,
        "accel_delta_bp": dv_delta / 2,
        "composite_perf_delta_bp": composite_delta,
        "outcome": outcome,
    })
}

fn evaluate_sea_trial_calibration_baked(
    data: &sc_v2_data::types::CompiledV2Data,
    luts: Option<&sc_v2_data::ops::lut::BakedLutBank>,
    ctx: &serde_json::Value,
) -> serde_json::Value {
    use sc_v2_data::ops::math::{clamp_i64, mul_bp};
    let stc = pitch_section(
        data,
        luts,
        "/pitch_daily/sea_trial_calibration",
        "/shipbuilding/shipbuilding_formulas/sea_trial_calibration",
    );
    let pitch_pol = pitch_section(
        data,
        luts,
        "/pitch_daily/pitch_policy",
        "/economy/peacetime_and_pitch/pitch",
    );
    let df = &data.shipbuilding_formulas.sea_trial_calibration;
    let p_df = &data.peacetime_and_pitch.pitch;

    let outcome = ctx
        .get("outcome")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("on_target_or_exceeded");
    let comp_delta_bp = json_i64(Some(ctx), "composite_perf_delta_bp", 0);
    let min_unc = json_i64(pitch_pol, "min_family_uncertainty_bp", p_df.min_family_uncertainty_bp);
    let def_unc = json_i64(
        pitch_pol,
        "default_family_uncertainty_bp",
        p_df.default_family_uncertainty_bp,
    );
    let unc_before = json_i64(Some(ctx), "uncertainty_before_bp", def_unc).max(min_unc);
    let mut div_u = json_i64(stc, "uncertainty_halving_div", df.uncertainty_halving_div);
    if div_u < 1 {
        div_u = 2;
    }
    let unc_after = (unc_before.div_euclid(div_u)).max(min_unc);

    let cred_delta = if outcome == "on_target_or_exceeded" {
        if comp_delta_bp >= json_i64(stc, "exceed_bonus_threshold_bp", df.exceed_bonus_threshold_bp)
        {
            json_i64(stc, "cred_delta_exceeded_high_bp", df.cred_delta_exceeded_high_bp)
        } else {
            json_i64(stc, "cred_delta_on_target_bp", df.cred_delta_on_target_bp)
        }
    } else if outcome == "minor_shortfall" {
        json_i64(stc, "cred_delta_minor_shortfall_bp", df.cred_delta_minor_shortfall_bp)
    } else {
        json_i64(stc, "cred_delta_redline_failed_bp", df.cred_delta_redline_failed_bp)
    };

    let cred_before = json_i64(
        Some(ctx),
        "credibility_before_bp",
        json_i64(pitch_pol, "default_corp_credibility_bp", p_df.default_corp_credibility_bp),
    );
    let cred_after = clamp_i64(
        cred_before + cred_delta,
        json_i64(pitch_pol, "min_corp_credibility_bp", p_df.min_corp_credibility_bp),
        json_i64(pitch_pol, "max_corp_credibility_bp", p_df.max_corp_credibility_bp),
    );

    let base_agreed = json_i64(Some(ctx), "base_agreed_price_milli", 1_000_000);
    let mut ceiling_price = base_agreed;
    let mut rect_cost = 0i64;
    if outcome == "minor_shortfall" {
        let mult = clamp_i64(
            10_000
                + comp_delta_bp
                + json_i64(
                    stc,
                    "minor_shortfall_price_offset_bp",
                    df.minor_shortfall_price_offset_bp,
                ),
            json_i64(stc, "minor_shortfall_price_min_bp", df.minor_shortfall_price_min_bp),
            json_i64(stc, "minor_shortfall_price_max_bp", df.minor_shortfall_price_max_bp),
        );
        ceiling_price = mul_bp(base_agreed, mult);
        rect_cost = mul_bp(base_agreed, json_i64(stc, "minor_rect_cost_bp", df.minor_rect_cost_bp))
            .max(json_i64(stc, "minor_rect_min_milli", df.minor_rect_min_milli));
    } else if outcome == "safety_redline_failed" {
        ceiling_price = mul_bp(
            base_agreed,
            json_i64(stc, "redline_failed_price_bp", df.redline_failed_price_bp),
        );
        rect_cost = mul_bp(
            base_agreed,
            json_i64(stc, "redline_rect_cost_bp", df.redline_rect_cost_bp),
        )
        .max(json_i64(stc, "redline_rect_min_milli", df.redline_rect_min_milli));
    }

    serde_json::json!({
        "uncertainty_after_bp": unc_after,
        "credibility_delta_bp": cred_delta,
        "credibility_after_bp": cred_after,
        "adjusted_ceiling_price_milli": ceiling_price,
        "rect_cost_milli": rect_cost,
    })
}

fn compute_bare_hull_outfitting_params_baked(
    data: &sc_v2_data::types::CompiledV2Data,
    luts: Option<&sc_v2_data::ops::lut::BakedLutBank>,
    ctx: &serde_json::Value,
) -> serde_json::Value {
    use sc_v2_data::ops::math::mul_bp;
    let bho = pitch_section(
        data,
        luts,
        "/pitch_daily/bare_hull_outfitting",
        "/shipbuilding/shipbuilding_formulas/bare_hull_outfitting",
    );
    let df = &data.shipbuilding_formulas.bare_hull_outfitting;
    let full_labor = json_i64(Some(ctx), "full_labor", 240);
    let has_revision = ctx
        .get("has_revision")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    let pct = if has_revision {
        json_i64(
            bho,
            "revised_outfitting_labor_pct",
            df.revised_outfitting_labor_pct as i64,
        )
    } else {
        json_i64(
            bho,
            "standard_outfitting_labor_pct",
            df.standard_outfitting_labor_pct as i64,
        )
    };
    let outfitting_labor = ((full_labor * pct).div_euclid(100)).max(24);
    let agreed = json_i64(Some(ctx), "agreed_price_milli", 1_000_000);
    let liquidation_ask = mul_bp(
        agreed,
        json_i64(bho, "voyager_liquidation_price_bp", df.voyager_liquidation_price_bp),
    )
    .max(json_i64(
        bho,
        "voyager_liquidation_min_price_milli",
        df.voyager_liquidation_min_price_milli,
    ));
    serde_json::json!({
        "outfitting_labor": outfitting_labor,
        "lead_ship_test_wiring_mass_pct": json_i64(
            bho,
            "lead_ship_test_wiring_mass_pct",
            df.lead_ship_test_wiring_mass_pct as i64
        ),
        "truncate_series_discount_bp": json_i64(
            bho,
            "truncate_series_discount_bp",
            df.truncate_series_discount_bp
        ),
        "liquidation_ask_milli": liquidation_ask,
    })
}

fn apply_targeted_design_revision_baked(
    data: &sc_v2_data::types::CompiledV2Data,
    luts: Option<&sc_v2_data::ops::lut::BakedLutBank>,
    ctx: &serde_json::Value,
) -> serde_json::Value {
    use sc_v2_data::ops::math::{clamp_i64, mul_bp};
    let dir_name = ctx
        .get("directive")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("");
    let directives = pitch_section(
        data,
        luts,
        "/pitch_daily/targeted_revisions",
        "/shipbuilding/shipbuilding_formulas/targeted_revisions",
    );
    let Some(spec) = directives.and_then(|m| m.get(dir_name)) else {
        return serde_json::json!({
            "ok": false,
            "error": format!("未知定向改图指令 `{dir_name}`"),
        });
    };
    let cost = mul_bp(
        json_i64(Some(ctx), "estimated_cost_milli", 0),
        json_i64(Some(spec), "cost_mult_bp", 10_000),
    )
    .max(json_i64(Some(spec), "min_cost_milli", 150_000));

    let cur_armor = json_i64(Some(ctx), "armor_milli", 0);
    let mut armor = (cur_armor * json_i64(Some(spec), "armor_mult_bp", 10_000)).div_euclid(10_000);
    let armor_min_add = json_i64(Some(spec), "armor_min_add_milli", 0);
    if armor_min_add > 0 {
        armor = armor.max(cur_armor + armor_min_add);
    }

    let max_hp = (json_i64(Some(ctx), "max_hp_milli", 0)
        * json_i64(Some(spec), "max_hp_mult_bp", 10_000))
    .div_euclid(10_000);
    let dv = (json_i64(Some(ctx), "delta_v_milli", 0)
        * json_i64(Some(spec), "dv_mult_bp", 10_000))
    .div_euclid(10_000);
    let accel = (json_i64(Some(ctx), "accel_milli", 0)
        * json_i64(Some(spec), "accel_mult_bp", 10_000))
    .div_euclid(10_000);
    let cur_fp = json_i64(Some(ctx), "firepower_milli", 0);
    let fp = (cur_fp * json_i64(Some(spec), "firepower_mult_bp", 10_000)).div_euclid(10_000);
    let pen = (json_i64(Some(ctx), "penetration_milli", 0)
        * json_i64(Some(spec), "penetration_mult_bp", 10_000))
    .div_euclid(10_000);

    let cur_pd = json_i64(Some(ctx), "pd_intercept_milli", 0);
    let mut pd = (cur_pd * json_i64(Some(spec), "pd_mult_bp", 10_000)).div_euclid(10_000);
    let pd_pct = json_i64(Some(spec), "pd_min_firepower_pct", 0);
    let pd_add_min = json_i64(Some(spec), "pd_min_add_milli", 0);
    if pd_pct > 0 || pd_add_min > 0 {
        let add_pd = ((cur_fp * pd_pct).div_euclid(100)).max(pd_add_min);
        pd = pd.max(cur_pd + add_pd);
    }

    let ew = (json_i64(Some(ctx), "ew_power_bp", 0)
        + json_i64(Some(spec), "ew_power_delta_bp", 0))
    .max(0);
    let rel = clamp_i64(
        json_i64(Some(ctx), "reliability_bp", 9_000)
            + json_i64(Some(spec), "reliability_delta_bp", 0),
        5_000,
        json_i64(Some(spec), "reliability_cap_bp", 9_900),
    );
    let label_zh = spec
        .get("label_zh")
        .and_then(serde_json::Value::as_str)
        .unwrap_or(dir_name);

    serde_json::json!({
        "ok": true,
        "estimated_cost_milli": cost,
        "armor_milli": armor,
        "max_hp_milli": max_hp,
        "delta_v_milli": dv,
        "accel_milli": accel,
        "pd_intercept_milli": pd,
        "firepower_milli": fp,
        "penetration_milli": pen,
        "ew_power_bp": ew,
        "reliability_bp": rel,
        "price_scale_bp": json_i64(Some(spec), "price_scale_bp", 10_000),
        "label_zh": label_zh,
    })
}

fn evaluate_modernization_dispatch_plan_baked(
    data: &sc_v2_data::types::CompiledV2Data,
    luts: Option<&sc_v2_data::ops::lut::BakedLutBank>,
    ctx: &serde_json::Value,
) -> serde_json::Value {
    let mf = pitch_section(
        data,
        luts,
        "/pitch_daily/modernization_and_follow_on",
        "/shipbuilding/pitch_and_admiralty/modernization_and_follow_on",
    );
    let at_war = ctx.get("at_war").and_then(serde_json::Value::as_bool).unwrap_or(false);
    let total_warships = json_i64(Some(ctx), "total_warships", 0);
    let owned_systems = json_i64(Some(ctx), "owned_systems_count", 1);
    let active_on_station = json_i64(Some(ctx), "active_warships_on_station", 0);
    let active_class_on_station = json_i64(Some(ctx), "active_class_on_station", 0);
    let any_in_refit = ctx
        .get("any_in_refit")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);

    let min_on_station = if at_war {
        let den = json_i64(mf, "wartime_on_station_den", 4).max(1);
        json_i64(mf, "wartime_min_on_station", 2)
            .max((total_warships * json_i64(mf, "wartime_on_station_num", 3) + den - 1).div_euclid(den))
    } else {
        let half = total_warships.div_euclid(json_i64(mf, "peacetime_on_station_div", 2).max(1));
        let sg_div = json_i64(mf, "peacetime_sector_guard_div", 3).max(1);
        let sector_guard = (owned_systems + sg_div - 1).div_euclid(sg_div);
        let upper = (total_warships - 1).max(0);
        upper.min(half.max(sector_guard))
    };

    let mut raw_slots = (active_on_station - min_on_station).max(0);
    if !at_war && active_class_on_station >= 1 && !any_in_refit && raw_slots < 1 {
        raw_slots = 1;
    }
    let rotational_slots = json_i64(mf, "max_rotational_drydock_slots", 2).min(raw_slots);
    let cov_div = json_i64(mf, "spatial_coverage_sys_div", 2).max(1);
    let min_spatial_cov = json_i64(mf, "min_spatial_coverage_ships", 3)
        .max((owned_systems + cov_div - 1).div_euclid(cov_div));

    serde_json::json!({
        "min_fleet_on_station": min_on_station,
        "rotational_drydock_slots": rotational_slots,
        "min_spatial_coverage": min_spatial_cov,
    })
}

fn evaluate_block_1a_rectification_baked(
    data: &sc_v2_data::types::CompiledV2Data,
    luts: Option<&sc_v2_data::ops::lut::BakedLutBank>,
    ctx: &serde_json::Value,
) -> serde_json::Value {
    use sc_v2_data::ops::math::clamp_i64;
    let rl = pitch_section(
        data,
        luts,
        "/pitch_daily/rectification_and_liquidation",
        "/shipbuilding/pitch_and_admiralty/rectification_and_liquidation",
    );
    let rect_cost = json_i64(Some(ctx), "rect_cost_milli", 0).max(0);
    let share_bp = clamp_i64(
        json_i64(Some(ctx), "cost_overrun_share_bp", 5_000),
        json_i64(rl, "rect_crown_share_min_bp", 3_000),
        json_i64(rl, "rect_crown_share_max_bp", 8_000),
    );
    let crown_share = if rect_cost <= 0 || share_bp <= 0 {
        0
    } else {
        ((i128::from(rect_cost) * i128::from(share_bp)) / 10_000) as i64
    };
    let corp_outlay = (json_i64(rl, "rect_min_corp_outlay_cr", 50) * 1_000).max(rect_cost - crown_share);
    let pct = json_i64(rl, "rect_shortfall_recovery_pct", 75);
    let meas = ctx.get("measured_specs");
    let pred = ctx.get("predicted_specs");
    let fix_axis = |k: &str| -> i64 {
        let m = json_i64(meas, k, 0);
        let p = json_i64(pred, k, 0);
        if m < p {
            m + ((p - m) * pct).div_euclid(100)
        } else {
            m
        }
    };
    let p_gen = json_i64(meas, "power_gen_milli", 0).max(json_i64(meas, "power_draw_milli", 0));
    let h_diss = json_i64(meas, "heat_diss_milli", 0).max(json_i64(meas, "heat_gen_milli", 0));

    serde_json::json!({
        "crown_rect_share_milli": crown_share,
        "corp_rework_outlay_milli": corp_outlay,
        "firepower_milli": fix_axis("firepower_milli"),
        "delta_v_milli": fix_axis("delta_v_milli"),
        "armor_milli": fix_axis("armor_milli"),
        "max_hp_milli": fix_axis("max_hp_milli"),
        "power_gen_milli": p_gen,
        "heat_diss_milli": h_diss,
        "credibility_recovery_bp": json_i64(rl, "rect_credibility_recovery_bp", 250),
        "follow_on_price_scale_bp": json_i64(rl, "rect_follow_on_price_scale_bp", 9_800),
    })
}

fn evaluate_failed_hull_conversion_baked(
    data: &sc_v2_data::types::CompiledV2Data,
    luts: Option<&sc_v2_data::ops::lut::BakedLutBank>,
    ctx: &serde_json::Value,
) -> serde_json::Value {
    let rl = pitch_section(
        data,
        luts,
        "/pitch_daily/rectification_and_liquidation",
        "/shipbuilding/pitch_and_admiralty/rectification_and_liquidation",
    );
    let cmd_sz = json_i64(Some(ctx), "command_size", 1).max(1);
    let cur_fp = json_i64(Some(ctx), "firepower_milli", 0);
    let cur_cargo = json_i64(Some(ctx), "cargo_cap_milli", 0);
    let mode = ctx
        .get("mode")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("redline_merchant");
    if mode == "voyager_ark" {
        let f_div = json_i64(rl, "voyager_ark_firepower_div", 3).max(1);
        let next_fp = json_i64(rl, "voyager_ark_min_firepower_milli", 12_000)
            .max(cur_fp.div_euclid(f_div));
        let next_cargo = cur_cargo.max(cmd_sz * json_i64(rl, "voyager_ark_cargo_per_cmd_milli", 180_000));
        return serde_json::json!({
            "voyager_spendable_share_bp": json_i64(rl, "voyager_spendable_share_bp", 6_500),
            "voyager_min_accept_share_bp": json_i64(rl, "voyager_min_accept_share_bp", 7_500),
            "nomad_spendable_share_bp": json_i64(rl, "nomad_spendable_share_bp", 5_500),
            "nomad_min_accept_share_bp": json_i64(rl, "nomad_min_accept_share_bp", 7_000),
            "iron_guild_spendable_share_bp": json_i64(rl, "iron_guild_spendable_share_bp", 6_000),
            "firepower_milli": next_fp,
            "cargo_cap_milli": next_cargo,
        });
    }
    let base_val = (json_i64(rl, "redline_merchant_min_hull_val_cr", 400) * 1_000)
        .max(json_i64(Some(ctx), "estimated_cost_milli", 0));
    let ask_bp = json_i64(rl, "redline_merchant_ask_bp", 5_500);
    let merchant_ask = if base_val <= 0 || ask_bp <= 0 {
        0
    } else {
        ((i128::from(base_val) * i128::from(ask_bp)) / 10_000) as i64
    };
    let m_div = json_i64(rl, "redline_merchant_firepower_div", 4).max(1);
    let next_fp = json_i64(rl, "redline_merchant_min_firepower_milli", 8_000)
        .max(cur_fp.div_euclid(m_div));
    let next_cargo = cur_cargo.max(cmd_sz * json_i64(rl, "redline_merchant_cargo_per_cmd_milli", 120_000));
    serde_json::json!({
        "merchant_ask_milli": merchant_ask,
        "firepower_milli": next_fp,
        "cargo_cap_milli": next_cargo,
    })
}

fn build_admiralty_eval_input_daily(
    world: &WorldV2,
    polity: &PolityState,
    proposal: &BlueprintPitchProposal,
) -> AdmiraltyEvalInput {
    let luts_opt = active_pitch_luts(world);
    let weights = luts_opt
        .and_then(|l| {
            l.rule_at("/daily_corp/capability_score_weights")
                .or_else(|| l.rule_at("/pitch_daily/capability_score_weights"))
        })
        .or_else(|| {
            world
                .data()
                .section("/shipbuilding/pitch_and_admiralty/capability_score_weights")
        });
    let owner = OwnerId::Polity(polity.id.clone());
    let owned_sys_count = world
        .galaxy
        .systems
        .values()
        .filter(|s| s.owner_polity.as_deref() == Some(polity.id.as_str()))
        .count()
        .max(1);
    let at_war = polity
        .diplomacy
        .values()
        .any(|d| matches!(d, DiplomaticState::War { .. }));

    let mut total_warships = 0u32;
    let mut active_same_class_count = 0u32;
    let mut active_medium_count = 0u32;
    let mut active_capital_count = 0u32;
    let mut oldest_class_age_months = 0u32;
    let mut best_same_class: Option<FrozenShipSpecs> = None;

    for sh in world.assets.ships.values() {
        if sh.owner == owner && sh.hp_milli > 0 && is_warship(sh.specs.hull_class) {
            total_warships += 1;
            match sh.specs.hull_class.yard_scale() {
                YardScale::Medium => active_medium_count += 1,
                YardScale::Capital => active_capital_count += 1,
                YardScale::Small => {}
            }
            if sh.specs.hull_class == proposal.hull_class {
                active_same_class_count += 1;
                oldest_class_age_months = oldest_class_age_months.max(sh.age_months);
                let replace = best_same_class.as_ref().is_none_or(|prev| {
                    ship_capability_score_from_weights_json(weights, &sh.specs)
                        > ship_capability_score_from_weights_json(weights, prev)
                });
                if replace {
                    best_same_class = Some(sh.specs.clone());
                }
            }
        }
    }

    let own_best_class_specs = best_same_class.unwrap_or_else(|| {
        crate::v2::military::compute_frozen_blueprint_specs_for_data(
            world.data(),
            proposal.hull_class,
            1,
            1,
            1,
            0,
            "proc_standard",
        )
    });

    let sus = pitch_section(
        world.data(),
        luts_opt,
        "/pitch_daily/sustainability",
        "/shipbuilding/pitch_and_admiralty/sustainability",
    );
    let war_per_sys_bp = json_i64(sus, "wartime_ships_per_system_bp", 22_500).max(0) as u32;
    let war_min_ships = json_i64(sus, "wartime_min_target_ships", 4).max(0) as u32;
    let peace_per_sys_bp = json_i64(sus, "peacetime_ships_per_system_bp", 15_000).max(0) as u32;
    let peace_min_ships = json_i64(sus, "peacetime_min_target_ships", 3).max(0) as u32;
    let target_ships = if at_war {
        (((owned_sys_count as u32) * war_per_sys_bp) / 10_000).max(war_min_ships)
    } else {
        (((owned_sys_count as u32) * peace_per_sys_bp) / 10_000).max(peace_min_ships)
    };
    let scale = proposal.hull_class.yard_scale();
    let is_titan = proposal
        .frozen_blueprint
        .block_layout
        .as_ref()
        .is_some_and(|l| l.chassis == crate::v2::ship_blocks::BlockChassisTier::Titan);
    let sustain = evaluate_emergent_naval_sustainability_daily(world, polity, scale, is_titan);
    let fleet_count_is_full =
        !at_war && (total_warships >= target_ships || !sustain.can_sustain_additional_hull);

    let mut rival_max_firepower_milli = 0i64;
    let mut rival_max_dv_milli = 0i64;
    let mut rival_max_armor_milli = 0i64;
    let target_cmd = proposal
        .hull_class
        .command_size_with_data(world.data())
        .max(1) as i64;
    for sh in world.assets.ships.values() {
        let OwnerId::Polity(ref other_pid) = sh.owner else {
            continue;
        };
        if other_pid == &polity.id || sh.hp_milli <= 0 || !is_warship(sh.specs.hull_class) {
            continue;
        }
        if world.polities.get(other_pid).is_some_and(|p| p.defeated) {
            continue;
        }
        if sh.specs.hull_class == proposal.hull_class {
            rival_max_firepower_milli = rival_max_firepower_milli.max(sh.specs.firepower_milli);
            rival_max_dv_milli = rival_max_dv_milli.max(sh.specs.delta_v_milli);
            rival_max_armor_milli = rival_max_armor_milli.max(sh.specs.armor_milli);
        } else {
            let other_cmd = sh
                .specs
                .hull_class
                .command_size_with_data(world.data())
                .max(1) as i64;
            let norm_fire = (sh.specs.firepower_milli * target_cmd) / other_cmd;
            let norm_armor = (sh.specs.armor_milli * target_cmd) / other_cmd;
            rival_max_firepower_milli = rival_max_firepower_milli.max(norm_fire);
            rival_max_dv_milli = rival_max_dv_milli.max(sh.specs.delta_v_milli);
            rival_max_armor_milli = rival_max_armor_milli.max(norm_armor);
        }
    }

    let ae = pitch_section(
        world.data(),
        luts_opt,
        "/pitch_daily/admiralty_eval",
        "/shipbuilding/pitch_and_admiralty/admiralty_eval",
    );
    let extra_reserve_cr = json_i64(ae, "treasury_extra_reserve_cr", 800);
    let min_fiscal_cap_cr = json_i64(ae, "min_monthly_fiscal_cap_cr", 120);
    let min_ref_price_cr = json_i64(ae, "min_monopoly_ref_price_cr", 600);

    let treasury = world.ledger.balance(&AccountId::Polity(polity.id.clone()));
    let reserve = super::public_finance::reserve(world, polity) + Milli::from_int(extra_reserve_cr);
    let spendable_treasury = (treasury - reserve).max(Milli::ZERO);
    let monthly_net_fiscal_capacity = (polity.last_monthly_tax_revenue
        + polity.last_monthly_tariff_revenue
        - polity.last_monthly_expense)
        .max(Milli::from_int(min_fiscal_cap_cr));

    let seller_has_berth = world
        .corps
        .get(&proposal.corp_id)
        .and_then(|c| c.assembly_yards.get(&scale))
        .is_some_and(|y| y.berths > 0);
    let monopoly_reference_price = proposal
        .schedule
        .monopoly_series_unit_price
        .max(Milli::from_int(min_ref_price_cr));

    AdmiraltyEvalInput {
        pitch_id: proposal.id.clone(),
        pitch_kind: proposal.pitch_kind,
        hull_class: proposal.hull_class,
        ask_price: proposal.current_ask_price,
        negotiation_round: proposal.negotiation_round,
        predicted_specs: proposal.predicted_specs.clone(),
        uncertainty_bp: proposal.uncertainty_bp,
        corp_credibility_bp: world.contracts.pitch_book.credibility_bp_with_policy(
            &proposal.corp_id,
            &world.data().peacetime_and_pitch.pitch,
        ),
        monopoly_reference_price,
        fleet_count_is_full,
        active_same_class_count,
        active_medium_count,
        active_capital_count,
        own_best_class_specs,
        oldest_class_age_months,
        rival_max_firepower_milli,
        rival_max_dv_milli,
        rival_max_armor_milli,
        spendable_treasury,
        monthly_net_fiscal_capacity,
        seller_has_berth,
        at_war,
    }
}

fn evaluate_emergent_naval_sustainability_daily(
    world: &WorldV2,
    polity: &PolityState,
    scale: YardScale,
    is_titan: bool,
) -> EmergentNavalSustainability {
    let at_war = polity
        .diplomacy
        .values()
        .any(|d| matches!(d, DiplomaticState::War { .. }));
    let raw_tax_and_tariff = polity.last_monthly_tax_revenue + polity.last_monthly_tariff_revenue;
    let treasury = world.ledger.balance(&AccountId::Polity(polity.id.clone()));
    let total_empire_persons: i64 = polity.pop_pools.values().map(|p| p.total_persons()).sum();
    let food_p = vic3_economy::domestic_price(world, &polity.id, "food");
    let energy_p = vic3_economy::domestic_price(world, &polity.id, "energy");
    let alloy_p = vic3_economy::domestic_price(world, &polity.id, "alloys");

    let owner = OwnerId::Polity(polity.id.clone());
    let mut active_ships: Vec<serde_json::Value> = Vec::new();
    for sh in world.assets.ships.values() {
        if sh.owner == owner && sh.hp_milli > 0 && is_warship(sh.specs.hull_class) {
            let sh_titan = is_ship_titan_chassis(world, &sh.id, &sh.blueprint_id);
            let sh_scale = sh.specs.hull_class.yard_scale();
            let embarked = world
                .assets
                .ship_cohorts
                .get(&sh.id)
                .map(|cs| cs.iter().filter(|c| c.persons > 0).map(|c| c.persons).sum::<i64>())
                .unwrap_or(sh.crew_assigned as i64);
            let sla = world
                .assets
                .ship_maintenance
                .get(&sh.id)
                .map(|m| m.last_month_sla_due.max(m.base_hull_sla_fee).raw())
                .unwrap_or(0);
            let counts_for_target = (is_titan && sh_titan) || (!is_titan && sh_scale == scale);
            active_ships.push(serde_json::json!({
                "profile_key": pitch_scale_profile_key(sh_scale, sh_titan),
                "counts_for_target": counts_for_target,
                "embarked_persons": embarked,
                "sla_milli": sla,
            }));
        }
    }

    let mut pending_contracts: Vec<serde_json::Value> = Vec::new();
    for pc in world.contracts.procurements.values() {
        if pc.buyer_polity == polity.id
            && pc.status == ProcurementStatus::Active
            && is_warship(pc.hull_class)
        {
            let pending_lots = pc
                .lots
                .iter()
                .filter(|l| {
                    matches!(
                        l.status,
                        DeliveryLotStatus::Queued | DeliveryLotStatus::InProduction
                    )
                })
                .count() as i64;
            if pending_lots > 0 {
                let p_titan = pc
                    .blueprint_id
                    .as_deref()
                    .is_some_and(|bpid| is_ship_titan_chassis(world, "", bpid));
                let p_scale = pc.hull_class.yard_scale();
                let sla_milli = if pc.seller_is_player_corp || world.corps.contains_key(&pc.seller_id)
                {
                    crate::v2::types::base_hull_monthly_sla_milli_with_data(
                        world.data(),
                        pc.hull_class,
                        p_titan,
                    )
                    .raw()
                } else {
                    0
                };
                let counts_for_target = (is_titan && p_titan) || (!is_titan && p_scale == scale);
                pending_contracts.push(serde_json::json!({
                    "profile_key": pitch_scale_profile_key(p_scale, p_titan),
                    "counts_for_target": counts_for_target,
                    "pending_lots": pending_lots,
                    "sla_milli": sla_milli,
                }));
            }
        }
    }

    let rep_hull = if is_titan {
        HullClass::Battleship
    } else {
        match scale {
            YardScale::Capital => HullClass::Battleship,
            YardScale::Medium => HullClass::Cruiser,
            YardScale::Small => HullClass::Corvette,
        }
    };
    let rep_base_sla =
        crate::v2::types::base_hull_monthly_sla_milli_with_data(world.data(), rep_hull, is_titan);
    let lua_ctx = serde_json::json!({
        "at_war": at_war,
        "raw_tax_and_tariff_milli": raw_tax_and_tariff.raw(),
        "treasury_milli": treasury.raw(),
        "total_empire_persons": total_empire_persons,
        "food_price_milli": food_p.raw(),
        "energy_price_milli": energy_p.raw(),
        "alloys_price_milli": alloy_p.raw(),
        "target_profile": pitch_scale_profile_key(scale, is_titan),
        "rep_base_sla_milli": rep_base_sla.raw(),
        "active_ships": active_ships,
        "pending_contracts": pending_contracts,
    });
    let res = evaluate_emergent_naval_sustainability_baked(
        world.data(),
        active_pitch_luts(world),
        &lua_ctx,
    );
    EmergentNavalSustainability {
        recurring_monthly_revenue: Milli(json_i64(Some(&res), "recurring_monthly_revenue_milli", 0)),
        sustainable_naval_monthly_budget: Milli(json_i64(Some(&res), "sustainable_naval_monthly_budget_milli", 0)),
        current_fleet_monthly_burden: Milli(json_i64(Some(&res), "current_fleet_monthly_burden_milli", 0)),
        projected_scale_monthly_burden: Milli(json_i64(Some(&res), "projected_scale_monthly_burden_milli", 0)),
        sustainable_scale_monthly_ceiling: Milli(json_i64(Some(&res), "sustainable_scale_monthly_ceiling_milli", 0)),
        total_empire_persons,
        current_scale_demographic_footprint: json_i64(Some(&res), "current_scale_demographic_footprint", 0),
        marginal_hull_demographic_footprint: json_i64(Some(&res), "marginal_hull_demographic_footprint", 0),
        sustainable_demographic_ceiling: json_i64(Some(&res), "sustainable_demographic_ceiling", 0),
        modernization_refit_roi_ratio_bp: json_i64(Some(&res), "modernization_refit_roi_ratio_bp", 22_000),
        can_sustain_additional_hull: res
            .get("can_sustain_additional_hull")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false),
    }
}

/// Pure read-only daily Admiralty AI reaction for an AI-controlled `PolityState`:
/// - Reviews newly `Pitched` (or counter-replied) blueprint proposals using `evaluate_pitch_for_admiralty`
///   (strictly firewalled from `rng_secret` / hidden bias!);
/// - Settles `SeaTrialCompleted` outcomes deterministically (`OnTargetOrExceeded` -> `certify_and_order_series`,
///   `MinorShortfall` -> `accept_adjusted_budget` or `fund_block_1a_rectification`,
///   `SafetyRedlineFailed` -> `convert_failed_hull_to_merchant`).
pub fn plan_admiralty_daily_commands(
    world: &WorldV2,
    polity: &PolityState,
) -> Vec<(Seat, SeatCommand)> {
    let mut cmds = Vec::new();
    if polity.defeated {
        return cmds;
    }
    let seat = Seat::Lord {
        polity_id: polity.id.clone(),
    };

    let proto_advance_bp = pitch_rule_i64(
        world.data(),
        world.try_luts(),
        "/pitch_daily/proto_advance_tranche_bp",
        "/shipbuilding/pitch_and_admiralty/escrow_and_sea_trial/proto_advance_tranche_bp",
        3_500,
    );

    for proposal in world.contracts.pitch_book.proposals.values() {
        if proposal.target_polity_id != polity.id {
            continue;
        }
        match &proposal.stage {
            PitchStage::Pitched => {
                let eval_in = build_admiralty_eval_input_daily(world, polity, proposal);
                match evaluate_pitch_for_admiralty_baked(
                    world.data(),
                    active_pitch_luts(world),
                    &eval_in,
                    &world.data().peacetime_and_pitch.pitch,
                ) {
                    AdmiraltyPitchDecision::ApprovePrototype {
                        agreed_price,
                        reason,
                    } => {
                        let scale = proposal.hull_class.yard_scale();
                        let berth_and_supply_ready = world.corps.get(&proposal.corp_id).is_some_and(|c| {
                            let berths = c.assembly_yards.get(&scale).map(|y| y.berths).unwrap_or(0);
                            let busy = c
                                .shipyard_jobs
                                .iter()
                                .filter(|j| !j.is_in_layup_mooring() && j.yard_scale.unwrap_or(scale) == scale)
                                .count() as u32;
                            if busy >= berths {
                                return false;
                            }
                            let any_firms = world.galaxy.planets.values().any(|p| !p.dev.firms.is_empty());
                            if any_firms && c.blueprints.contains_key(&proposal.blueprint_id) {
                                let q = corp_industry::quote_with_advance_daily(
                                    world,
                                    &proposal.corp_id,
                                    &proposal.blueprint_id,
                                    None,
                                    Some("pitch_prototype"),
                                    JitProcurementChannel::AutoCheapest,
                                    agreed_price.mul_bp_floor(proto_advance_bp),
                                );
                                q.valid || q.can_stage
                            } else {
                                true
                            }
                        });
                        if berth_and_supply_ready {
                            cmds.push((
                                seat.clone(),
                                SeatCommand::ReviewBlueprintPitch {
                                    pitch_id: proposal.id.clone(),
                                    decision: "approve_prototype".into(),
                                    counter_price: Some(agreed_price),
                                    overrun_share_bp: Some(proposal.cost_overrun_share_bp),
                                    reason: Some(reason),
                                },
                            ));
                        }
                    }
                    AdmiraltyPitchDecision::CounterOffer {
                        offer_price,
                        cost_overrun_share_bp,
                        reason,
                    } => {
                        cmds.push((
                            seat.clone(),
                            SeatCommand::ReviewBlueprintPitch {
                                pitch_id: proposal.id.clone(),
                                decision: "counter_offer".into(),
                                counter_price: Some(offer_price),
                                overrun_share_bp: Some(cost_overrun_share_bp),
                                reason: Some(reason),
                            },
                        ));
                    }
                    AdmiraltyPitchDecision::Reject { reason } => {
                        cmds.push((
                            seat.clone(),
                            SeatCommand::ReviewBlueprintPitch {
                                pitch_id: proposal.id.clone(),
                                decision: "reject".into(),
                                counter_price: None,
                                overrun_share_bp: None,
                                reason: Some(reason),
                            },
                        ));
                    }
                }
            }
            PitchStage::SeaTrialCompleted { outcome, .. } => {
                let corp_is_ai = world
                    .corps
                    .get(&proposal.corp_id)
                    .is_some_and(|c| matches!(c.controller, ControllerKind::Ai { .. }));
                match outcome {
                    SeaTrialOutcome::OnTargetOrExceeded => {
                        cmds.push((
                            seat.clone(),
                            SeatCommand::SettleSeaTrialCalibration {
                                pitch_id: proposal.id.clone(),
                                action: "certify_and_order_series".into(),
                            },
                        ));
                    }
                    SeaTrialOutcome::MinorShortfall if corp_is_ai => {
                        cmds.push((
                            seat.clone(),
                            SeatCommand::SettleSeaTrialCalibration {
                                pitch_id: proposal.id.clone(),
                                action: "accept_adjusted_budget".into(),
                            },
                        ));
                    }
                    SeaTrialOutcome::SafetyRedlineFailed if corp_is_ai => {
                        cmds.push((
                            seat.clone(),
                            SeatCommand::SettleSeaTrialCalibration {
                                pitch_id: proposal.id.clone(),
                                action: "convert_failed_hull_to_merchant".into(),
                            },
                        ));
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    cmds
}

/// Pure read-only daily Corp AI reaction for an AI-controlled `CorpState`:
/// replies to `CounterOffered` proposals (accepting profitable offers, counter-splitting within 3 rounds).
pub fn plan_corp_pitch_daily_commands(
    world: &WorldV2,
    corp: &CorpState,
) -> Vec<(Seat, SeatCommand)> {
    let mut cmds = Vec::new();
    let seat = Seat::Corp {
        corp_id: corp.id.clone(),
    };

    let max_rounds = world
        .data()
        .peacetime_and_pitch
        .pitch
        .max_negotiation_rounds
        .max(1);
    let floor_markup_bp = pitch_rule_i64(
        world.data(),
        world.try_luts(),
        "/pitch_daily/ai_daily_counter_floor_markup_bp",
        "/shipbuilding/pitch_and_admiralty/testbed_and_ai/ai_daily_counter_floor_markup_bp",
        11_500,
    );
    let df_min_floor_milli = world.data().i64_at(
        "/shipbuilding/pitch_and_admiralty/testbed_and_ai/ai_daily_counter_min_floor_cr",
        250,
    ) * 1_000;
    let min_floor_milli = world
        .try_luts()
        .map(|l| l.rule_i64("/pitch_daily/ai_daily_counter_min_floor_milli", df_min_floor_milli))
        .unwrap_or(df_min_floor_milli);
    let accept_ask_share_bp = pitch_rule_i64(
        world.data(),
        world.try_luts(),
        "/pitch_daily/ai_daily_counter_accept_ask_share_bp",
        "/shipbuilding/pitch_and_admiralty/testbed_and_ai/ai_daily_counter_accept_ask_share_bp",
        9_000,
    );
    for proposal in world.contracts.pitch_book.proposals.values() {
        if proposal.corp_id != corp.id {
            continue;
        }
        if let PitchStage::RevisionRequested { directive, .. } = &proposal.stage {
            cmds.push((
                seat.clone(),
                SeatCommand::RevisePitchDesign {
                    pitch_id: proposal.id.clone(),
                    directive: directive.clone(),
                    revised_ask_price: None,
                    note: Some("船厂 AI 已按海军部诉求完成非龙骨工程调整".into()),
                },
            ));
            continue;
        }
        if let PitchStage::CounterOffered {
            round,
            lord_offer_price,
            ..
        } = &proposal.stage
        {
            let floor_price = proposal
                .schedule
                .estimated_direct_cost
                .mul_bp(floor_markup_bp)
                .max(Milli(min_floor_milli));
            if *lord_offer_price >= floor_price
                && (*round >= max_rounds
                    || *lord_offer_price
                        >= proposal.current_ask_price.mul_bp(accept_ask_share_bp))
            {
                cmds.push((
                    seat.clone(),
                    SeatCommand::ReplyPitchCounterOffer {
                        pitch_id: proposal.id.clone(),
                        accept: true,
                        revised_ask_price: None,
                    },
                ));
            } else if *round < max_rounds {
                let mid = Milli((proposal.current_ask_price.raw() + lord_offer_price.raw()) / 2)
                    .max(floor_price);
                cmds.push((
                    seat.clone(),
                    SeatCommand::ReplyPitchCounterOffer {
                        pitch_id: proposal.id.clone(),
                        accept: false,
                        revised_ask_price: Some(mid),
                    },
                ));
            } else {
                cmds.push((
                    seat.clone(),
                    SeatCommand::ReplyPitchCounterOffer {
                        pitch_id: proposal.id.clone(),
                        accept: *lord_offer_price >= floor_price,
                        revised_ask_price: None,
                    },
                ));
            }
        }
    }

    cmds
}

/// Monthly Corp AI proactive pitch planner: when AI Corp has researched an un-trialed next-gen
/// blueprint (`!bp.prototype_tested`) with `>= 15%` capability gain over host polity's active fleet
/// and has an open berth, pitches it to host polity!
/// Note: ignores starter `prototype_tested == true` blueprints so existing baseline AI tests stay untouched.
pub fn plan_corp_pitch_monthly_commands(
    world: &WorldV2,
    corp: &CorpState,
) -> Vec<(Seat, SeatCommand)> {
    let mut cmds = Vec::new();
    let has_open_pitch = world
        .contracts
        .pitch_book
        .proposals
        .values()
        .any(|p| p.corp_id == corp.id && p.stage.is_active_open());
    if has_open_pitch {
        return cmds;
    }

    let host_pid = &corp.host_polity_id;
    // Collect eligible Admiralty customers: host polity first, plus any TradePact partner when arms_export is open!
    let mut target_polities: Vec<&PolityState> = Vec::new();
    if let Some(hp) = world.polities.get(host_pid).filter(|p| !p.defeated) {
        target_polities.push(hp);
    }
    if host_pid != &world.player_polity_id || world.charter.arms_export {
        if let Some(hp) = world.polities.get(host_pid) {
            for (other_id, dip) in &hp.diplomacy {
                if matches!(dip, DiplomaticState::TradePact) {
                    if let Some(op) = world.polities.get(other_id).filter(|p| !p.defeated) {
                        target_polities.push(op);
                    }
                }
            }
        }
    }
    if target_polities.is_empty() {
        return cmds;
    }

    let eligible_bps: Vec<&BlueprintV2> = corp
        .blueprints
        .values()
        .filter(|bp| {
            !bp.prototype_tested
                && bp.specs.valid
                && is_warship(bp.hull_class)
                && corp
                    .assembly_yards
                    .get(&bp.hull_class.yard_scale())
                    .map(|y| y.berths)
                    .unwrap_or(0)
                    > 0
        })
        .collect();
    if eligible_bps.is_empty() {
        return cmds;
    }

    let data_arc = world.data_arc();
    let extra_reserve_cr = world.data().i64_at(
        "/shipbuilding/pitch_and_admiralty/admiralty_eval/treasury_extra_reserve_cr",
        800,
    );
    let corp_cash = world.ledger.balance(&AccountId::Corp(corp.id.clone()));
    let pol_spendables: Vec<Milli> = target_polities
        .iter()
        .map(|tp| {
            let pol_reserve =
                super::public_finance::reserve(world, tp) + Milli::from_int(extra_reserve_cr);
            (world.ledger.balance(&AccountId::Polity(tp.id.clone())) - pol_reserve).max(Milli::ZERO)
        })
        .collect();

    // Deduplicate all unique FrozenShipSpecs capability score lookups across candidate blueprints,
    // baseline hull classes, and active ships of target polities, evaluating in parallel if >= 2.
    let mut needed_hull_classes: BTreeSet<HullClass> = BTreeSet::new();
    let mut unique_specs_map: BTreeMap<SpecsCapKey, FrozenShipSpecs> = BTreeMap::new();
    for bp in &eligible_bps {
        needed_hull_classes.insert(bp.hull_class);
        unique_specs_map
            .entry(specs_capability_key(&bp.specs))
            .or_insert_with(|| bp.specs.clone());
    }
    let mut baseline_by_hull: BTreeMap<HullClass, FrozenShipSpecs> = BTreeMap::new();
    for &hc in &needed_hull_classes {
        let base_sp = crate::v2::military::compute_frozen_blueprint_specs_for_data(
            world.data(),
            hc,
            1,
            1,
            1,
            0,
            "proc_standard",
        );
        unique_specs_map
            .entry(specs_capability_key(&base_sp))
            .or_insert_with(|| base_sp.clone());
        baseline_by_hull.insert(hc, base_sp);
    }
    let target_owners: BTreeSet<OwnerId> = target_polities
        .iter()
        .map(|tp| OwnerId::Polity(tp.id.clone()))
        .collect();
    for sh in world.assets.ships.values() {
        if sh.hp_milli > 0
            && needed_hull_classes.contains(&sh.specs.hull_class)
            && target_owners.contains(&sh.owner)
        {
            unique_specs_map
                .entry(specs_capability_key(&sh.specs))
                .or_insert_with(|| sh.specs.clone());
        }
    }
    let unique_specs_vec: Vec<(SpecsCapKey, FrozenShipSpecs)> =
        unique_specs_map.into_iter().collect();
    let score_lookup: BTreeMap<SpecsCapKey, i128> = if unique_specs_vec.len() >= 2 {
        crate::v2::daily_pool::daily_par_map(&unique_specs_vec, |(k, sp)| {
            (*k, ship_capability_score_with_data(&data_arc, sp))
        })
        .into_iter()
        .collect()
    } else {
        unique_specs_vec
            .into_iter()
            .map(|(k, sp)| (k, ship_capability_score_with_data(&data_arc, &sp)))
            .collect()
    };

    // Precompute `(active_same_count, ref_score)` per `(pol_idx, hull_class, is_titan)` in one pass,
    // and deduplicate `evaluate_emergent_naval_sustainability` per `(pol_idx, scale, is_titan)`.
    let mut needed_class_keys: BTreeSet<(usize, HullClass, bool)> = BTreeSet::new();
    let mut needed_sustain_keys: BTreeSet<(usize, YardScale, bool)> = BTreeSet::new();
    let mut cand_pairs: Vec<(usize, usize, bool)> = Vec::new();
    for (bp_idx, bp) in eligible_bps.iter().enumerate() {
        let is_titan = bp
            .block_layout
            .as_ref()
            .is_some_and(|l| l.chassis == crate::v2::ship_blocks::BlockChassisTier::Titan);
        let scale = bp.hull_class.yard_scale();
        for pol_idx in 0..target_polities.len() {
            needed_class_keys.insert((pol_idx, bp.hull_class, is_titan));
            needed_sustain_keys.insert((pol_idx, scale, is_titan));
            cand_pairs.push((bp_idx, pol_idx, is_titan));
        }
    }

    let mut active_best_by_key: BTreeMap<(usize, HullClass, bool), (u32, Option<i128>)> =
        needed_class_keys.iter().map(|&k| (k, (0u32, None))).collect();
    for sh in world.assets.ships.values() {
        if sh.hp_milli <= 0 || !needed_hull_classes.contains(&sh.specs.hull_class) {
            continue;
        }
        let Some(pol_idx) = target_polities
            .iter()
            .position(|tp| sh.owner == OwnerId::Polity(tp.id.clone()))
        else {
            continue;
        };
        let sh_score = score_lookup[&specs_capability_key(&sh.specs)];
        if let Some(entry) = active_best_by_key.get_mut(&(pol_idx, sh.specs.hull_class, false)) {
            entry.0 += 1;
            if entry.1.is_none_or(|prev| sh_score > prev) {
                entry.1 = Some(sh_score);
            }
        }
        if needed_class_keys.contains(&(pol_idx, sh.specs.hull_class, true))
            && is_ship_titan_chassis(world, &sh.id, &sh.blueprint_id)
        {
            if let Some(entry) = active_best_by_key.get_mut(&(pol_idx, sh.specs.hull_class, true)) {
                entry.0 += 1;
                if entry.1.is_none_or(|prev| sh_score > prev) {
                    entry.1 = Some(sh_score);
                }
            }
        }
    }

    let sustain_keys_vec: Vec<(usize, YardScale, bool)> = needed_sustain_keys.into_iter().collect();
    let sustain_lookup: BTreeMap<(usize, YardScale, bool), bool> = if sustain_keys_vec.len() >= 2 {
        crate::v2::daily_pool::daily_par_map(&sustain_keys_vec, |&(pol_idx, sc, is_t)| {
            let s = evaluate_emergent_naval_sustainability(
                world,
                target_polities[pol_idx],
                sc,
                is_t,
            );
            ((pol_idx, sc, is_t), s.can_sustain_additional_hull)
        })
        .into_iter()
        .collect()
    } else {
        sustain_keys_vec
            .into_iter()
            .map(|(pol_idx, sc, is_t)| {
                let s = evaluate_emergent_naval_sustainability(
                    world,
                    target_polities[pol_idx],
                    sc,
                    is_t,
                );
                ((pol_idx, sc, is_t), s.can_sustain_additional_hull)
            })
            .collect()
    };

    let eval_cand = |&(bp_idx, pol_idx, is_titan): &(usize, usize, bool)|
        -> Option<(usize, usize, PitchKind, i64, Milli)>
    {
        let bp = eligible_bps[bp_idx];
        let target_pol = target_polities[pol_idx];
        let scale = bp.hull_class.yard_scale();
        let (active_same, best_opt) = active_best_by_key[&(pol_idx, bp.hull_class, is_titan)];
        let ref_score = best_opt
            .unwrap_or_else(|| score_lookup[&specs_capability_key(&baseline_by_hull[&bp.hull_class])])
            .max(1);
        let bp_score = score_lookup[&specs_capability_key(&bp.specs)];
        let gain_bp = (((bp_score - ref_score) * 10_000) / ref_score) as i64;
        let can_sustain = sustain_lookup[&(pol_idx, scale, is_titan)];
        let sched = compute_program_build_schedule(
            world,
            &corp.id,
            &target_pol.id,
            bp,
            PitchKind::NewHullProgram,
        );
        let cand_res = crate::v2::policy_host::eval_data_lua_policy(
            &data_arc,
            "shipbuilding/admiralty_pitch.lua",
            "evaluate_monthly_corp_pitch_candidate",
            &serde_json::json!({
                "gain_bp": gain_bp,
                "is_titan": is_titan,
                "can_sustain_additional_hull": can_sustain,
                "active_same_count": i64::from(active_same),
                "monopoly_series_unit_price_milli": sched.monopoly_series_unit_price.raw(),
                "estimated_direct_cost_milli": sched.estimated_direct_cost.raw(),
                "corp_cash_milli": corp_cash.raw(),
                "polity_spendable_milli": pol_spendables[pol_idx].raw(),
            }),
        )
        .ok()?;
        if !cand_res
            .get("eligible")
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
        {
            return None;
        }
        let p_kind = match cand_res
            .get("pitch_kind")
            .and_then(|v| v.as_str())
            .unwrap_or("new_hull_program")
        {
            "fleet_modernization_refit" => PitchKind::FleetModernizationRefit,
            _ => PitchKind::NewHullProgram,
        };
        let score = cand_res
            .get("score")
            .and_then(|v| v.as_i64())
            .unwrap_or(gain_bp);
        let ask_price = Milli(
            cand_res
                .get("ask_prototype_price_milli")
                .and_then(|v| v.as_i64())
                .unwrap_or(sched.monopoly_series_unit_price.raw()),
        );
        Some((bp_idx, pol_idx, p_kind, score, ask_price))
    };

    let cand_outs: Vec<Option<(usize, usize, PitchKind, i64, Milli)>> = if cand_pairs.len() >= 2 {
        crate::v2::daily_pool::daily_par_map(&cand_pairs, eval_cand)
    } else {
        cand_pairs.iter().map(eval_cand).collect()
    };

    let mut best_candidate: Option<(&BlueprintV2, &PolityState, PitchKind, i64, Milli)> = None;
    for item in cand_outs.into_iter().flatten() {
        let (bp_idx, pol_idx, p_kind, score, ask_price) = item;
        let replace = best_candidate
            .as_ref()
            .is_none_or(|(_, _, _, prev_s, _)| score > *prev_s);
        if replace {
            best_candidate = Some((
                eligible_bps[bp_idx],
                target_polities[pol_idx],
                p_kind,
                score,
                ask_price,
            ));
        }
    }

    if let Some((bp, target_pol, p_kind, _score, ask_price)) = best_candidate {
        cmds.push((
            Seat::Corp {
                corp_id: corp.id.clone(),
            },
            SeatCommand::PitchBlueprintToPolity {
                blueprint_id: bp.id.clone(),
                target_polity_id: target_pol.id.clone(),
                ask_prototype_price: ask_price,
                pitch_kind: p_kind.as_str().to_string(),
            },
        ));
    }

    cmds
}

/// Monthly Admiralty fleet-modernization flywheel check: for already-certified Block I programs,
/// if an AI polity still has un-upgraded veteran Medium/Capital hulls and healthy spendable treasury,
/// dispatches an additional modernization refit order to keep slipways busy without bloating hull count!
pub fn step_admiralty_modernization_month(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    let rules_data = world.data_arc();
    let rules_luts = world.runtime_luts.clone().expect("bound simulation LUTs");
    let mut notes = Vec::new();

    // Step 0A: Advance standing reusable Comprehensive Testbed ships — accelerating Duane reliability
    // maturation (+`monthly_duane_part_months_bonus` operating part-months/mo) & building testbed tenure!
    let tb_cfg = world.data().shipbuilding_formulas.testbed.clone();
    let tb_ship_ids: Vec<String> = world
        .contracts
        .pitch_book
        .testbed_ships
        .keys()
        .cloned()
        .collect();
    for sid in tb_ship_ids {
        let Some(tb) = world.contracts.pitch_book.testbed_ships.get(&sid).cloned() else {
            continue;
        };
        let still_owned = world.assets.ships.get(&sid).is_some_and(|sh| {
            sh.hp_milli > 0 && sh.owner == OwnerId::Corp(tb.corp_id.clone())
        });
        if !still_owned || !world.corps.contains_key(&tb.corp_id) {
            world.contracts.pitch_book.testbed_ships.remove(&sid);
            continue;
        }
        let active_comp = tb
            .mounted_component_id
            .clone()
            .filter(|cid| {
                let sc = &world.corps[&tb.corp_id].science;
                sc.components.get(cid).is_some_and(|c| {
                    let rel = sc
                        .reliability_telemetry
                        .get(&c.id)
                        .map(|t| t.current_matured_rel_bp)
                        .unwrap_or_else(|| {
                            c.measured_specs
                                .as_ref()
                                .unwrap_or(&c.predicted_specs)
                                .reliability_bp
                        });
                    rel < tb_cfg.monthly_rel_ceiling_bp
                })
            })
            .or_else(|| {
                resolve_testbed_component(world, &tb.corp_id, None)
                    .ok()
                    .and_then(|(id, _)| id)
            });
        let mut gained_bp = 0u32;
        let mut comp_name_opt = tb.mounted_component_name.clone();
        if let Some(ref cid) = active_comp {
            if let Some(corp) = world.corps.get_mut(&tb.corp_id) {
                let before_rel = corp
                    .science
                    .reliability_telemetry
                    .get(cid)
                    .map(|t| t.current_matured_rel_bp)
                    .or_else(|| {
                        corp.science.components.get(cid).map(|c| {
                            c.measured_specs
                                .as_ref()
                                .unwrap_or(&c.predicted_specs)
                                .reliability_bp
                        })
                    })
                    .unwrap_or(0);
                comp_name_opt = corp
                    .science
                    .components
                    .get(cid)
                    .map(|c| c.name.clone());
                if let Some(after_rel) =
                    crate::v2::corp_science::record_component_operating_telemetry_with_bundle(
                        &mut corp.science,
                        &rules_data, &rules_luts,
                        cid,
                        0,
                        1,
                        tb_cfg.monthly_duane_part_months_bonus,
                    )
                {
                    gained_bp = after_rel.saturating_sub(before_rel);
                }
            }
        }
        if let Some(tbm) = world.contracts.pitch_book.testbed_ships.get_mut(&sid) {
            tbm.mounted_component_id = active_comp;
            tbm.mounted_component_name = comp_name_opt;
            tbm.cumulative_test_months = tbm.cumulative_test_months.saturating_add(1);
            tbm.cumulative_reliability_gain_bp =
                tbm.cumulative_reliability_gain_bp.saturating_add(gained_bp);
        }
    }

    // Step 0B: AI MegaCorps with 0 Testbed ships & comfortable cash (>= 2500 Cr) automatically
    // convert 1 owned idle Small/Medium hull (or buy 1 secondhand market hull) as a reusable Testbed!
    let ai_testbed_min_cash_cr = world.data().i64_at(
        "/shipbuilding/pitch_and_admiralty/testbed_and_ai/ai_testbed_min_cash_cr",
        2_500,
    );
    let ai_max_active_refits = world
        .data()
        .i64_at(
            "/shipbuilding/pitch_and_admiralty/testbed_and_ai/ai_monthly_max_active_refits",
            2,
        )
        .max(1) as usize;

    let ai_corp_ids: Vec<(String, String)> = world
        .corps
        .values()
        .filter(|c| matches!(c.controller, ControllerKind::Ai { .. }) && !c.receivership_active)
        .map(|c| (c.id.clone(), c.host_polity_id.clone()))
        .collect();
    for (cid, host_pid) in ai_corp_ids {
        let already_has_tb = world
            .contracts
            .pitch_book
            .testbed_ships
            .values()
            .any(|t| t.corp_id == cid);
        if already_has_tb {
            continue;
        }
        if world.ledger.balance(&AccountId::Corp(cid.clone()))
            < Milli::from_int(ai_testbed_min_cash_cr)
        {
            continue;
        }
        let cand_ship = world
            .assets
            .ships
            .values()
            .find(|s| {
                s.hp_milli > 0
                    && s.fleet_id.is_none()
                    && matches!(
                        s.specs.hull_class.yard_scale(),
                        YardScale::Small | YardScale::Medium
                    )
                    && (s.owner == OwnerId::Corp(cid.clone())
                        || s.owner == OwnerId::Market(host_pid.clone()))
                    && !world.contracts.pitch_book.testbed_ships.contains_key(&s.id)
            })
            .map(|s| s.id.clone());
        if let Some(sid) = cand_ship {
            let _ = configure_testbed_ship(world, &cid, &sid, "convert", None);
        }
    }

    let eligible_pitches: Vec<(BlueprintPitchProposal, BlueprintV2)> = world
        .contracts
        .pitch_book
        .proposals
        .values()
        .filter(|p| {
            matches!(p.stage, PitchStage::CertifiedBlockI { .. })
                && !p.follow_on_truncated
                && p.sea_trial_report.is_some()
                && world.polities.get(&p.target_polity_id).is_some_and(|pol| {
                    !pol.defeated && matches!(pol.controller, ControllerKind::Ai { .. })
                })
                && world
                    .contracts
                    .pitch_book
                    .refit_jobs
                    .values()
                    .filter(|r| r.polity_id == p.target_polity_id)
                    .count()
                    < ai_max_active_refits
        })
        .map(|p| {
            let mut cert_bp = p.frozen_blueprint.clone();
            cert_bp.specs = p.sea_trial_report.as_ref().unwrap().measured_specs.clone();
            (p.clone(), cert_bp)
        })
        .collect();

    let pre_evals: Vec<Option<PreEvaluatedModernization>> = if eligible_pitches.len() >= 2 {
        let world_ref: &WorldV2 = &*world;
        crate::v2::daily_pool::daily_par_map(&eligible_pitches, |(prop, cert_bp)| {
            pre_evaluate_modernization_for_pitch(world_ref, prop, cert_bp).ok()
        })
    } else {
        (0..eligible_pitches.len()).map(|_| None).collect()
    };

    let mut dirty_polities: BTreeSet<PolityId> = BTreeSet::new();
    let mut dirty_corps: BTreeSet<CorpId> = BTreeSet::new();
    let mut any_market_or_order_mutated = false;

    for ((prop, cert_bp), pre_item) in eligible_pitches.into_iter().zip(pre_evals) {
        let active_refits_for_polity = world
            .contracts
            .pitch_book
            .refit_jobs
            .values()
            .filter(|r| r.polity_id == prop.target_polity_id)
            .count();
        if active_refits_for_polity >= ai_max_active_refits {
            continue;
        }
        let fleet_clean = !dirty_polities.contains(&prop.target_polity_id)
            && !dirty_corps.contains(&prop.corp_id);
        let market_clean = fleet_clean && !any_market_or_order_mutated;
        let (budget, launched) = dispatch_block_i_modernization_and_follow_on_inner(
            world,
            &prop.id,
            &prop.corp_id,
            &prop.target_polity_id,
            &cert_bp,
            &prop.schedule,
            pre_item.as_ref().map(|p| (p, fleet_clean, market_clean)),
        )?;
        if budget > Milli::ZERO || launched > 0 {
            any_market_or_order_mutated = true;
            dirty_polities.insert(prop.target_polity_id.clone());
            dirty_corps.insert(prop.corp_id.clone());
        }
        if launched > 0 {
            if let Some(p) = world.contracts.pitch_book.proposals.get_mut(&prop.id) {
                if let PitchStage::CertifiedBlockI {
                    ref mut follow_on_budget,
                    ref mut modernization_refit_slots,
                } = p.stage
                {
                    *follow_on_budget += budget;
                    *modernization_refit_slots += launched;
                }
            }
            notes.push(format!(
                "{} 海军部按 Block I 定型标准追加 {} 艘现役舰跨代改装订单（{} Cr）",
                world.polities[&prop.target_polity_id].name,
                launched,
                fmt_milli_int(budget)
            ));
        }
    }

    Ok(notes)
}

// ============================= Unit Tests (Done Criteria 1, 2 & 3) =============================

#[cfg(test)]
mod tests {
    use crate::v2::military::compute_frozen_blueprint_specs;
    use super::*;
    use crate::v2::ai::{react_daily, V2AiWeights};
    use crate::v2::engine::{apply_command, new_world_v2, step_day_v2};
    use crate::v2::projection::project_both_seats;
    use crate::v2::types::{CommandEnvelope, GalaxySpec, V2RulesConfig};

    fn make_full_test_world(seed: &str, lord_is_ai: bool, corp_is_ai: bool) -> WorldV2 {
        let spec = GalaxySpec {
            map_seed: seed.into(),
            system_count: 24,
            empire_count: 2,
            use_static_test_map: false,
        };
        let mut w = new_world_v2(
            "room_pitch_test".into(),
            &spec,
            "星穹皇室".into(),
            "轨道重工".into(),
            lord_is_ai,
            corp_is_ai,
            V2RulesConfig::default(),
        )
        .unwrap();
        // Ensure domestic market has ample shipbuilding materials for Medium & Capital drydock tests
        let cap_sys = w.polities[&w.player_polity_id].capital_system_id.clone();
        for (res, amt) in [
            ("minerals", 4_000),
            ("energy", 4_000),
            ("alloys", 4_000),
            ("composites", 3_000),
            ("superconductors", 2_500),
            ("armor_plate", 3_000),
        ] {
            w.assets
                .add_stock(
                    OwnerId::Market(w.player_polity_id.clone()),
                    LocationId::System(cap_sys.clone()),
                    crate::v2::types::ItemKey::resource(res),
                    None,
                    Milli::from_int(amt),
                )
                .unwrap();
        }
        w
    }

    fn exec_cmd(w: &mut WorldV2, seq: u64, seat: Seat, cmd: SeatCommand) -> String {
        let rec = apply_command(
            w,
            &CommandEnvelope {
                room_id: w.room_id.clone(),
                server_seq: seq,
                seat,
                nonce: seq,
                target_day: None,
                cmd,
            },
        );
        assert!(rec.ok, "command failed (seq={seq}): {}", rec.message);
        w.ledger.verify_invariants().unwrap();
        rec.message
    }

    #[test]
    fn anti_reroll_invariance_and_zero_fog_of_war_leak_before_sea_trial() {
        let mut w = make_full_test_world("anti_reroll_seed_42", false, false);
        let corp_id = w.player_corp_id.clone();
        let polity_id = w.player_polity_id.clone();
        let corp_seat = Seat::Corp {
            corp_id: corp_id.clone(),
        };
        let lord_seat = Seat::Lord {
            polity_id: polity_id.clone(),
        };

        // 1. Save a next-gen Cruiser blueprint ("天枢巡洋舰 Alpha")
        w.corps
            .get_mut(&corp_id)
            .unwrap()
            .unlocked_tags
            .extend(["thruster_t3".into(), "armor_t3".into(), "proc_mil_spec".into()]);
        exec_cmd(
            &mut w,
            1,
            corp_seat.clone(),
            SeatCommand::SaveBlueprint {
                name: "天枢巡洋舰 Alpha".into(),
                hull_class: HullClass::Cruiser,
                thruster_tier: 3,
                armor_tier: 3,
                weapon_tier: 3,
                automation_tier: 2,
                process_id: "proc_mil_spec".into(),
                slots: None,
            },
        );
        let bp_alpha_id = w.corps[&corp_id]
            .blueprints
            .values()
            .find(|b| b.name == "天枢巡洋舰 Alpha")
            .unwrap()
            .id
            .clone();

        // 2. Clone it under a completely different name ("天枢巡洋舰 Beta 克隆改名")
        exec_cmd(
            &mut w,
            2,
            corp_seat.clone(),
            SeatCommand::CloneBlueprintBlock {
                source_blueprint_id: bp_alpha_id.clone(),
                new_name: "天枢巡洋舰 Beta 克隆改名".into(),
                slot_overrides: Vec::new(),
            },
        );
        // 3. Re-save an independent fresh blueprint with identical tech/material/process/hull ("无敌战神重巡号")
        exec_cmd(
            &mut w,
            3,
            corp_seat.clone(),
            SeatCommand::SaveBlueprint {
                name: "无敌战神重巡号".into(),
                hull_class: HullClass::Cruiser,
                thruster_tier: 3,
                armor_tier: 3,
                weapon_tier: 3,
                automation_tier: 2,
                process_id: "proc_mil_spec".into(),
                slots: None,
            },
        );

        let corp = &w.corps[&corp_id];
        let bp_alpha = &corp.blueprints[&bp_alpha_id];
        let bp_beta = corp
            .blueprints
            .values()
            .find(|b| b.name == "天枢巡洋舰 Beta 克隆改名")
            .unwrap();
        let bp_gamma = corp
            .blueprints
            .values()
            .find(|b| b.name == "无敌战神重巡号")
            .unwrap();

        let bias_alpha = derive_hidden_coupling_bias(&w.rng_secret, Some(corp), bp_alpha);
        let bias_beta = derive_hidden_coupling_bias(&w.rng_secret, Some(corp), bp_beta);
        let bias_gamma = derive_hidden_coupling_bias(&w.rng_secret, Some(corp), bp_gamma);
        assert_eq!(
            bias_alpha, bias_beta,
            "cloning/renaming blueprint MUST yield exact same hidden sea-trial coupling bias"
        );
        assert_eq!(
            bias_alpha, bias_gamma,
            "re-saving identical tech/material/process/hull blueprint MUST yield exact same hidden bias"
        );

        // 4. Pitch Alpha and approve Prototype -> verify SeatView NEVER leaks hidden bias or rng_secret before sea trial!
        exec_cmd(
            &mut w,
            4,
            corp_seat.clone(),
            SeatCommand::PitchBlueprintToPolity {
                blueprint_id: bp_alpha_id.clone(),
                target_polity_id: polity_id.clone(),
                ask_prototype_price: Milli::from_int(4_200),
                pitch_kind: "new_hull_program".into(),
            },
        );
        let pitch_id = w
            .contracts
            .pitch_book
            .proposals
            .keys()
            .next()
            .unwrap()
            .clone();
        exec_cmd(
            &mut w,
            5,
            lord_seat.clone(),
            SeatCommand::ReviewBlueprintPitch {
                pitch_id: pitch_id.clone(),
                decision: "approve_prototype".into(),
                counter_price: None,
                overrun_share_bp: Some(5_000),
                reason: None,
            },
        );

        // Mutate `rng_secret` on a clone while prototype is still building:
        // SeatView for BOTH Lord and Corp must be 100% bit-for-bit identical (zero hidden bias leakage!).
        let mut w_alt = w.clone();
        w_alt.rng_secret = "TOTALLY_DIFFERENT_UNIVERSE_SECRET_XYZ".into();
        let (v_lord_1, v_corp_1) = project_both_seats(&w, &lord_seat, &corp_seat);
        let (v_lord_2, v_corp_2) = project_both_seats(&w_alt, &lord_seat, &corp_seat);
        assert_eq!(v_lord_1, v_lord_2, "Lord SeatView leaked hidden sea-trial bias prior to sea-trial completion!");
        assert_eq!(v_corp_1, v_corp_2, "Corp SeatView leaked hidden sea-trial bias prior to sea-trial completion!");

        let vp = &v_lord_1.contracts.pitch_book.proposals[0];
        assert!(vp.measured_firepower_milli.is_none());
        assert!(vp.composite_perf_delta_bp.is_none());
        assert!(vp.sea_trial_outcome.is_none());
    }

    #[test]
    fn max_3_round_negotiation_escrow_calibration_and_redline_hull_preservation() {
        let mut w = make_full_test_world("pitch_lifecycle_seed_7", false, false);
        let corp_id = w.player_corp_id.clone();
        let polity_id = w.player_polity_id.clone();
        let corp_seat = Seat::Corp {
            corp_id: corp_id.clone(),
        };
        let lord_seat = Seat::Lord {
            polity_id: polity_id.clone(),
        };

        // Part A: Verify hard 3-round negotiation cap terminates cleanly on Round 3 rejection!
        exec_cmd(
            &mut w,
            1,
            corp_seat.clone(),
            SeatCommand::PitchBlueprintToPolity {
                blueprint_id: "bp_cruiser_mk1".into(),
                target_polity_id: polity_id.clone(),
                ask_prototype_price: Milli::from_int(5_000),
                pitch_kind: "new_hull_program".into(),
            },
        );
        let p1_id = w
            .contracts
            .pitch_book
            .proposals
            .keys()
            .next()
            .unwrap()
            .clone();

        for r in 1..=3u8 {
            exec_cmd(
                &mut w,
                10 + (r as u64) * 2,
                lord_seat.clone(),
                SeatCommand::ReviewBlueprintPitch {
                    pitch_id: p1_id.clone(),
                    decision: "counter_offer".into(),
                    counter_price: Some(Milli::from_int(3_000 + (r as i64) * 200)),
                    overrun_share_bp: Some(5_000),
                    reason: Some(format!("Round {r} counter")),
                },
            );
            assert_eq!(w.contracts.pitch_book.proposals[&p1_id].negotiation_round, r);
            exec_cmd(
                &mut w,
                11 + (r as u64) * 2,
                corp_seat.clone(),
                SeatCommand::ReplyPitchCounterOffer {
                    pitch_id: p1_id.clone(),
                    accept: false,
                    revised_ask_price: Some(Milli::from_int(4_800 - (r as i64) * 200)),
                },
            );
        }
        // After Round 3 refusal with ask > offer, proposal MUST be terminated (`Rejected`), never looping to Round 4!
        assert!(
            matches!(
                w.contracts.pitch_book.proposals[&p1_id].stage,
                PitchStage::Rejected { .. }
            ),
            "3rd round unaccepted counter-offer must terminate into Rejected"
        );

        // Part B: Pitch #2 -> Round 1 CounterOffer -> Accept -> Real Polity->Escrow funding -> Sea-Trial Calibration!
        w.corps
            .get_mut(&corp_id)
            .unwrap()
            .unlocked_tags
            .extend(["thruster_t3".into(), "armor_t3".into(), "proc_mil_spec".into()]);
        exec_cmd(
            &mut w,
            30,
            corp_seat.clone(),
            SeatCommand::SaveBlueprint {
                name: "苍穹级跨代巡洋舰".into(),
                hull_class: HullClass::Cruiser,
                thruster_tier: 3,
                armor_tier: 3,
                weapon_tier: 3,
                automation_tier: 1,
                process_id: "proc_mil_spec".into(),
                slots: None,
            },
        );
        let next_gen_bp_id = w.corps[&corp_id]
            .blueprints
            .values()
            .find(|b| b.name == "苍穹级跨代巡洋舰")
            .unwrap()
            .id
            .clone();

        let pol_bal_before = w.ledger.balance(&AccountId::Polity(polity_id.clone()));
        w.rules_cfg.ship_build_time_scale_bp = 500;
        exec_cmd(
            &mut w,
            31,
            corp_seat.clone(),
            SeatCommand::PitchBlueprintToPolity {
                blueprint_id: next_gen_bp_id.clone(),
                target_polity_id: polity_id.clone(),
                ask_prototype_price: Milli::from_int(4_400),
                pitch_kind: "new_hull_program".into(),
            },
        );
        let p2_id = w
            .contracts
            .pitch_book
            .proposals
            .iter()
            .find(|(k, p)| *k != &p1_id && p.corp_id == corp_id && p.blueprint_id == next_gen_bp_id)
            .map(|(k, _)| k.clone())
            .unwrap();
        let unc_before = w.contracts.pitch_book.proposals[&p2_id].uncertainty_bp;

        exec_cmd(
            &mut w,
            32,
            lord_seat.clone(),
            SeatCommand::ReviewBlueprintPitch {
                pitch_id: p2_id.clone(),
                decision: "counter_offer".into(),
                counter_price: Some(Milli::from_int(4_000)),
                overrun_share_bp: Some(5_000),
                reason: None,
            },
        );
        exec_cmd(
            &mut w,
            33,
            corp_seat.clone(),
            SeatCommand::ReplyPitchCounterOffer {
                pitch_id: p2_id.clone(),
                accept: true,
                revised_ask_price: None,
            },
        );

        let (ctr_id, pjob_id) = match &w.contracts.pitch_book.proposals[&p2_id].stage {
            PitchStage::PrototypeApproved {
                contract_id,
                prototype_job_id,
            } => (contract_id.clone(), prototype_job_id.clone()),
            other => panic!("expected PrototypeApproved, got {other:?}"),
        };

        // Verify exact Polity -> Escrow funding (`4000 Cr` debited from Polity; 65% = `2600 Cr` sitting in Escrow::Progress + Retention!)
        let pol_bal_after = w.ledger.balance(&AccountId::Polity(polity_id.clone()));
        assert_eq!(pol_bal_before - pol_bal_after, Milli::from_int(4_000));
        let esc_prog_bal = w.ledger.balance(&AccountId::Escrow {
            contract_id: ctr_id.clone(),
            sub: EscrowSubAccount::Progress,
        });
        let esc_ret_bal = w.ledger.balance(&AccountId::Escrow {
            contract_id: ctr_id.clone(),
            sub: EscrowSubAccount::Retention,
        });
        assert_eq!(esc_prog_bal + esc_ret_bal, Milli::from_int(2_600));
        w.ledger.verify_invariants().unwrap();

        // Step days until prototype build finishes and triggers `evaluate_prototype_sea_trial`
        let weights = V2AiWeights::default();
        for _ in 0..160 {
            step_day_v2(&mut w, &weights).unwrap();
            w.ledger.verify_invariants().unwrap();
            if matches!(
                w.contracts.pitch_book.proposals[&p2_id].stage,
                PitchStage::SeaTrialCompleted { .. }
            ) {
                break;
            }
        }
        assert!(
            matches!(
                w.contracts.pitch_book.proposals[&p2_id].stage,
                PitchStage::SeaTrialCompleted { .. }
            ),
            "prototype build must complete and enter SeaTrialCompleted, job={:?}",
            w.corps[&corp_id]
                .shipyard_jobs
                .iter()
                .find(|j| j.id == pjob_id)
        );

        let rep = w.contracts.pitch_book.proposals[&p2_id]
            .sea_trial_report
            .clone()
            .expect("sea_trial_report must be populated");
        assert_eq!(rep.uncertainty_after_bp, (unc_before / 2).max(MIN_FAMILY_UNCERTAINTY_BP));
        assert_ne!(
            w.contracts.pitch_book.credibility_bp(&corp_id),
            DEFAULT_CORP_CREDIBILITY_BP,
            "sea trial must update corp_credibility_bp"
        );
        assert!(
            w.logs.iter().any(|l| l.contains("【海试揭晓】")),
            "logs must record 【海试揭晓】"
        );

        // Settle p2 according to its deterministic outcome and verify all Escrow accounts close cleanly (I4)
        let settle_action = match rep.outcome {
            SeaTrialOutcome::OnTargetOrExceeded => "certify_and_order_series",
            SeaTrialOutcome::MinorShortfall => "accept_adjusted_budget",
            SeaTrialOutcome::SafetyRedlineFailed => "fund_block_1a_rectification",
        };
        exec_cmd(
            &mut w,
            40,
            lord_seat.clone(),
            SeatCommand::SettleSeaTrialCalibration {
                pitch_id: p2_id.clone(),
                action: settle_action.into(),
            },
        );
        for sub in [
            EscrowSubAccount::Advance,
            EscrowSubAccount::Progress,
            EscrowSubAccount::Retention,
        ] {
            assert!(
                !w.ledger.balances.contains_key(&AccountId::Escrow {
                    contract_id: ctr_id.clone(),
                    sub,
                }),
                "Escrow sub-account {sub:?} must be closed at zero balance (SFC I4)"
            );
        }

        // Part C: Redline Failure MUST preserve the physical hull asset (never deleting it) and allow merchant conversion!
        exec_cmd(
            &mut w,
            50,
            corp_seat.clone(),
            SeatCommand::SaveBlueprint {
                name: "粗铸超载试验艇".into(),
                hull_class: HullClass::Corvette,
                thruster_tier: 2,
                armor_tier: 1,
                weapon_tier: 2,
                automation_tier: 0,
                process_id: "proc_budget_cast".into(),
                slots: None,
            },
        );
        let red_bp_id = w.corps[&corp_id]
            .blueprints
            .values()
            .find(|b| b.name == "粗铸超载试验艇")
            .unwrap()
            .id
            .clone();
        // Simulate unbuffered thermal overload on the experimental prototype (`heat_diss < 70% heat_gen`)
        {
            let bp_mut = w
                .corps
                .get_mut(&corp_id)
                .unwrap()
                .blueprints
                .get_mut(&red_bp_id)
                .unwrap();
            bp_mut.specs.heat_gen_milli = 100_000;
            bp_mut.specs.heat_diss_milli = 55_000;
        }
        exec_cmd(
            &mut w,
            51,
            corp_seat.clone(),
            SeatCommand::PitchBlueprintToPolity {
                blueprint_id: red_bp_id.clone(),
                target_polity_id: polity_id.clone(),
                ask_prototype_price: Milli::from_int(900),
                pitch_kind: "new_hull_program".into(),
            },
        );
        let p3_id = w
            .contracts
            .pitch_book
            .proposals
            .iter()
            .find(|(_, p)| p.corp_id == corp_id && p.blueprint_id == red_bp_id)
            .map(|(k, _)| k.clone())
            .unwrap();
        exec_cmd(
            &mut w,
            52,
            lord_seat,
            SeatCommand::ReviewBlueprintPitch {
                pitch_id: p3_id.clone(),
                decision: "approve_prototype".into(),
                counter_price: None,
                overrun_share_bp: Some(5_000),
                reason: None,
            },
        );

        let ships_count_before = w.assets.ships.len();
        for _ in 0..90 {
            step_day_v2(&mut w, &weights).unwrap();
            if matches!(
                w.contracts.pitch_book.proposals[&p3_id].stage,
                PitchStage::SeaTrialCompleted { .. }
            ) {
                break;
            }
        }
        let p3_rep = w.contracts.pitch_book.proposals[&p3_id]
            .sea_trial_report
            .clone()
            .expect("redline prototype must finish sea trial");
        assert_eq!(p3_rep.outcome, SeaTrialOutcome::SafetyRedlineFailed);
        let failed_ship_id = p3_rep.prototype_ship_id.clone();
        assert!(
            w.assets.ships.contains_key(&failed_ship_id),
            "Redline failure MUST preserve the physical hull asset in world.assets.ships!"
        );
        assert_eq!(w.assets.ships.len(), ships_count_before + 1);

        // Convert failed hull to heavy merchant -> hull STILL exists as Freighter and all Escrows close cleanly!
        exec_cmd(
            &mut w,
            60,
            corp_seat,
            SeatCommand::SettleSeaTrialCalibration {
                pitch_id: p3_id.clone(),
                action: "convert_failed_hull_to_merchant".into(),
            },
        );
        assert!(
            w.assets.ships.contains_key(&failed_ship_id),
            "Merchant conversion MUST preserve physical ship asset!"
        );
        assert_eq!(
            w.assets.ships[&failed_ship_id].specs.hull_class,
            HullClass::Freighter
        );
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn peacetime_full_fleet_admiralty_ai_rejects_stagnant_approves_next_gen_and_yields_2_5x_slipway_margin() {
        // AI Lord + Human Corp so Admiralty AI autonomously evaluates pitches in peacetime!
        let mut w = make_full_test_world("admiralty_flywheel_seed_19", true, false);
        let corp_id = w.player_corp_id.clone();
        let polity_id = w.player_polity_id.clone();
        let corp_seat = Seat::Corp {
            corp_id: corp_id.clone(),
        };

        // Expand Capital assembly yard (1 berth) so Corp can pitch both Medium and Capital programs
        exec_cmd(
            &mut w,
            1,
            corp_seat.clone(),
            SeatCommand::ExpandAssemblyYard {
                scale: YardScale::Capital,
            },
        );

        crate::v2::work_orders::finish_test_builds(&mut w);

        // Verify starter fleet is ALREADY full in peacetime (`3` active starter ships >= `target_ships = 3` for 1 capital system!)
        let starter_cruiser_id = w
            .assets
            .ships
            .values()
            .find(|s| {
                s.owner == OwnerId::Polity(polity_id.clone())
                    && s.specs.hull_class == HullClass::Cruiser
            })
            .unwrap()
            .id
            .clone();

        // 1. Pitch a stagnant duplicate Tier-1 Cruiser (`bp_cruiser_mk1`, 0% generational gain over active starter Cruiser)
        exec_cmd(
            &mut w,
            2,
            corp_seat.clone(),
            SeatCommand::PitchBlueprintToPolity {
                blueprint_id: "bp_cruiser_mk1".into(),
                target_polity_id: polity_id.clone(),
                ask_prototype_price: Milli::from_int(3_200),
                pitch_kind: "new_hull_program".into(),
            },
        );
        let stagnant_pitch_id = w
            .contracts
            .pitch_book
            .proposals
            .keys()
            .next()
            .unwrap()
            .clone();

        // Run 1 daily AI tick -> Peacetime full-fleet Admiralty AI MUST reject the stagnant design with an explainable reason!
        let ai_cmds = react_daily(&w);
        assert!(
            ai_cmds.iter().any(|(_, c)| matches!(
                c,
                SeatCommand::ReviewBlueprintPitch { pitch_id, decision, .. }
                    if pitch_id == &stagnant_pitch_id && decision == "reject"
            )),
            "Admiralty AI must reject stagnant duplicate pitch when peacetime fleet is full: {ai_cmds:?}"
        );
        let weights = V2AiWeights::default();
        step_day_v2(&mut w, &weights).unwrap();
        match &w.contracts.pitch_book.proposals[&stagnant_pitch_id].stage {
            PitchStage::Rejected { reason } => {
                assert!(
                    reason.contains("15.0%") || reason.contains("代差"),
                    "Rejection must give explainable capability-gap reason, got: {reason}"
                );
            }
            other => panic!("expected Rejected on stagnant pitch, got {other:?}"),
        }

        // 2. Design & pitch a genuinely superior Next-Gen Tier-3 Cruiser (>= +40% capability gain over active starter Cruiser!)
        w.corps
            .get_mut(&corp_id)
            .unwrap()
            .unlocked_tags
            .extend(["thruster_t3".into(), "armor_t3".into(), "proc_mil_spec".into()]);
        exec_cmd(
            &mut w,
            3,
            corp_seat.clone(),
            SeatCommand::SaveBlueprint {
                name: "天罚级跨代重巡洋舰".into(),
                hull_class: HullClass::Cruiser,
                thruster_tier: 3,
                armor_tier: 3,
                weapon_tier: 3,
                automation_tier: 1,
                process_id: "proc_mil_spec".into(),
                slots: None,
            },
        );
        let superior_bp_id = w.corps[&corp_id]
            .blueprints
            .values()
            .find(|b| b.name == "天罚级跨代重巡洋舰")
            .unwrap()
            .id
            .clone();

        w.rules_cfg.ship_build_time_scale_bp = 500;
        let sched_preview = compute_program_build_schedule(
            &w,
            &corp_id,
            &polity_id,
            &w.corps[&corp_id].blueprints[&superior_bp_id],
            PitchKind::FleetModernizationRefit,
        );
        exec_cmd(
            &mut w,
            4,
            corp_seat.clone(),
            SeatCommand::PitchBlueprintToPolity {
                blueprint_id: superior_bp_id.clone(),
                target_polity_id: polity_id.clone(),
                ask_prototype_price: sched_preview.monopoly_series_unit_price.mul_bp(9_000),
                pitch_kind: "fleet_modernization_refit".into(),
            },
        );
        let next_gen_pitch_id = w
            .contracts
            .pitch_book
            .proposals
            .keys()
            .find(|k| *k != &stagnant_pitch_id)
            .unwrap()
            .clone();

        // Step 1 day -> Admiralty AI approves (or counters within budget; at 0.90x reference it approves directly!)
        step_day_v2(&mut w, &weights).unwrap();
        if let PitchStage::CounterOffered { .. } =
            &w.contracts.pitch_book.proposals[&next_gen_pitch_id].stage
        {
            exec_cmd(
                &mut w,
                5,
                corp_seat.clone(),
                SeatCommand::ReplyPitchCounterOffer {
                    pitch_id: next_gen_pitch_id.clone(),
                    accept: true,
                    revised_ask_price: None,
                },
            );
        }
        assert!(
            matches!(
                w.contracts.pitch_book.proposals[&next_gen_pitch_id].stage,
                PitchStage::PrototypeApproved { .. }
            ),
            "Peacetime full-fleet Admiralty AI MUST approve genuinely superior next-gen prototype pitch!"
        );

        // Step through prototype build -> sea trial -> Block I certification & modernization refit on veteran starter Cruiser!
        w.rules_cfg.ship_build_time_scale_bp = 500;
        for _ in 0..220 {
            step_day_v2(&mut w, &weights).unwrap();
            if let PitchStage::SeaTrialCompleted { outcome, .. } =
                &w.contracts.pitch_book.proposals[&next_gen_pitch_id].stage
            {
                if *outcome != SeaTrialOutcome::OnTargetOrExceeded {
                    exec_cmd(
                        &mut w,
                        6,
                        corp_seat.clone(),
                        SeatCommand::SettleSeaTrialCalibration {
                            pitch_id: next_gen_pitch_id.clone(),
                            action: "fund_block_1a_rectification".into(),
                        },
                    );
                }
            }
            if matches!(
                w.contracts.pitch_book.proposals[&next_gen_pitch_id].stage,
                PitchStage::CertifiedBlockI { .. }
            ) && w.contracts.pitch_book.refit_jobs.is_empty()
            {
                break;
            }
        }

        match &w.contracts.pitch_book.proposals[&next_gen_pitch_id].stage {
            PitchStage::CertifiedBlockI {
                follow_on_budget,
                modernization_refit_slots,
            } => {
                assert!(
                    *modernization_refit_slots >= 1,
                    "Admiralty AI must issue modernization refit on existing veteran Cruiser!"
                );
                assert!(follow_on_budget.raw() > 0);
            }
            other => panic!("expected CertifiedBlockI, got {other:?}"),
        }
        // Veteran starter cruiser must now be upgraded in-place to the new certified Block I blueprint!
        assert_eq!(
            w.assets.ships[&starter_cruiser_id].blueprint_id,
            superior_bp_id,
            "Veteran cruiser must be modernized in-place rather than spamming excess empty hulls"
        );

        // 3. Verify slipway-day margin economics: Medium & Capital net profit per slipway-day >= 2.5x Small hulls!
        let econ = compute_slipway_economics_comparison(&w, &corp_id, &polity_id);
        let small = econ.iter().find(|e| e.yard_scale == YardScale::Small).unwrap();
        let medium = econ.iter().find(|e| e.yard_scale == YardScale::Medium).unwrap();
        let capital = econ.iter().find(|e| e.yard_scale == YardScale::Capital).unwrap();

        assert!(
            medium.margin_ratio_vs_small_bp >= 25_000,
            "Medium net profit/slipway-day ({}) must be >= 2.5x Small ({}), ratio={} bp",
            fmt_milli_int(medium.net_profit_per_slipway_day),
            fmt_milli_int(small.net_profit_per_slipway_day),
            medium.margin_ratio_vs_small_bp
        );
        assert!(
            capital.margin_ratio_vs_small_bp >= 25_000,
            "Capital net profit/slipway-day ({}) must be >= 2.5x Small ({}), ratio={} bp",
            fmt_milli_int(capital.net_profit_per_slipway_day),
            fmt_milli_int(small.net_profit_per_slipway_day),
            capital.margin_ratio_vs_small_bp
        );
        assert!(
            medium.refit_net_profit_per_slipway_day.raw() * 10_000
                >= small.net_profit_per_slipway_day.raw() * 25_000,
            "Medium modernization refit net profit/slipway-day must also be >= 2.5x Small hulls!"
        );
        println!(
            "[QUANTITATIVE SLIPWAY ECONOMICS] Small={} Cr/d (1.00x) | Medium={} Cr/d ({} bp, refit={} Cr/d) | Capital={} Cr/d ({} bp, refit={} Cr/d)",
            fmt_milli_int(small.net_profit_per_slipway_day),
            fmt_milli_int(medium.net_profit_per_slipway_day),
            medium.margin_ratio_vs_small_bp,
            fmt_milli_int(medium.refit_net_profit_per_slipway_day),
            fmt_milli_int(capital.net_profit_per_slipway_day),
            capital.margin_ratio_vs_small_bp,
            fmt_milli_int(capital.refit_net_profit_per_slipway_day),
        );
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn rival_tech_gap_triggers_admiralty_approval_to_prevent_dimensionality_reduction_strike() {
        let mut w = make_full_test_world("rival_gap_seed_88", true, false);
        let corp_id = w.player_corp_id.clone();
        let polity_id = w.player_polity_id.clone();

        // Give rival empire_1 a superior Cruiser (+30% firepower/armor over empire_0's starter Cruiser)
        for sh in w.assets.ships.values_mut() {
            if sh.owner == OwnerId::Polity("empire_1".into())
                && sh.specs.hull_class == HullClass::Cruiser
            {
                sh.specs.firepower_milli = scale_i64_bp(sh.specs.firepower_milli, 12_400);
                sh.specs.armor_milli = scale_i64_bp(sh.specs.armor_milli, 12_400);
            }
        }

        // Pitch a blueprint whose credibility-discounted gain over active starter Cruiser is ~+11% (< +15.0% threshold!),
        // proving it is REJECTED without rival threat, yet APPROVED/COUNTERED because it closes >50% of rival gap!
        let active_cruiser_specs = w
            .assets
            .ships
            .values()
            .find(|s| {
                s.owner == OwnerId::Polity(polity_id.clone())
                    && s.specs.hull_class == HullClass::Cruiser
            })
            .unwrap()
            .specs
            .clone();
        let mut closing_bp = w.corps[&corp_id].blueprints["bp_cruiser_mk1"].clone();
        closing_bp.id = "bp_cruiser_gap_closer".into();
        closing_bp.name = "破壁级反代差巡洋舰".into();
        closing_bp.prototype_tested = false;
        closing_bp.specs = active_cruiser_specs;
        closing_bp.specs.firepower_milli = scale_i64_bp(closing_bp.specs.firepower_milli, 12_350);
        closing_bp.specs.armor_milli = scale_i64_bp(closing_bp.specs.armor_milli, 12_350);
        let sched_gap = compute_program_build_schedule(
            &w,
            &corp_id,
            &polity_id,
            &closing_bp,
            PitchKind::FleetModernizationRefit,
        );
        w.corps
            .get_mut(&corp_id)
            .unwrap()
            .blueprints
            .insert(closing_bp.id.clone(), closing_bp);

        exec_cmd(
            &mut w,
            1,
            Seat::Corp {
                corp_id: corp_id.clone(),
            },
            SeatCommand::PitchBlueprintToPolity {
                blueprint_id: "bp_cruiser_gap_closer".into(),
                target_polity_id: polity_id.clone(),
                ask_prototype_price: sched_gap.monopoly_series_unit_price.mul_bp(9_200),
                pitch_kind: "fleet_modernization_refit".into(),
            },
        );
        let pid = w
            .contracts
            .pitch_book
            .proposals
            .keys()
            .next()
            .unwrap()
            .clone();
        let mut eval_no_rival = build_admiralty_eval_input(
            &w,
            &w.polities[&polity_id],
            &w.contracts.pitch_book.proposals[&pid],
        );
        eval_no_rival.rival_max_firepower_milli = eval_no_rival.own_best_class_specs.firepower_milli;
        eval_no_rival.rival_max_armor_milli = eval_no_rival.own_best_class_specs.armor_milli;
        assert!(
            matches!(
                evaluate_pitch_for_admiralty(&eval_no_rival),
                AdmiraltyPitchDecision::Reject { .. }
            ),
            "Without rival tech gap, < +15% discounted gain must be rejected when peacetime fleet is full"
        );

        let eval_in = build_admiralty_eval_input(
            &w,
            &w.polities[&polity_id],
            &w.contracts.pitch_book.proposals[&pid],
        );
        let dec = evaluate_pitch_for_admiralty(&eval_in);
        assert!(
            matches!(
                dec,
                AdmiraltyPitchDecision::ApprovePrototype { .. }
                    | AdmiraltyPitchDecision::CounterOffer { .. }
            ),
            "Closing a dangerous rival tech gap must be approved/countered even below +15% peacetime threshold: {dec:?}"
        );
    }

    #[test]
    fn modernization_refit_component_diff_salvage_drydock_detention_and_veteran_reliability() {
        let mut w = make_full_test_world("refit_diff_detention_seed_99", true, false);
        w.rules_cfg.ship_build_time_scale_bp = 500;
        let corp_id = w.player_corp_id.clone();
        let polity_id = w.player_polity_id.clone();
        let hq_sys = w.corps[&corp_id].hq_system_id.clone();

        // Pick existing veteran cruiser and age it 60 months of steady paid maintenance -> high veteran reliability!
        let vet_ship_id = w
            .assets
            .ships
            .values()
            .find(|s| {
                s.owner == OwnerId::Polity(polity_id.clone())
                    && s.specs.hull_class == HullClass::Cruiser
            })
            .unwrap()
            .id
            .clone();
        if let Some(sh) = w.assets.ships.get_mut(&vet_ship_id) {
            sh.age_months = 60;
            sh.specs.reliability_bp = 9_450;
            sh.location = LocationId::System(hq_sys.clone());
        }
        crate::v2::corp_logistics::register_or_refresh_ship_maintenance_ledger(
            &mut w,
            &vet_ship_id,
            &corp_id,
        );

        // Compare small partial variant (weapon-only upgrade) vs major full overhaul (engines+armor+weapons+auto):
        let mut partial_bp = w.corps[&corp_id].blueprints["bp_cruiser_mk1"].clone();
        partial_bp.id = "bp_cruiser_gun_only".into();
        partial_bp.name = "巡洋舰·火炮局部改型".into();
        partial_bp.weapon_tier = 3;
        partial_bp.specs =
            compute_frozen_blueprint_specs(HullClass::Cruiser, 1, 1, 3, 0, "proc_standard");

        let mut major_bp = w.corps[&corp_id].blueprints["bp_cruiser_mk1"].clone();
        major_bp.id = "bp_cruiser_major_blk2".into();
        major_bp.name = "巡洋舰·全系统跨代改型".into();
        major_bp.thruster_tier = 3;
        major_bp.armor_tier = 3;
        major_bp.weapon_tier = 3;
        major_bp.automation_tier = 1;
        major_bp.process_id = "proc_mil_spec".into();
        major_bp.specs =
            compute_frozen_blueprint_specs(HullClass::Cruiser, 3, 3, 3, 1, "proc_mil_spec");
        let green_new_build_rel = major_bp.specs.reliability_bp;

        let vet_snap = w.assets.ships[&vet_ship_id].clone();
        let q_partial = compute_component_diff_refit_quote(
            &w,
            &corp_id,
            &polity_id,
            Some(&vet_snap),
            &partial_bp,
            19_500,
            2_200,
            26,
        );
        let q_major = compute_component_diff_refit_quote(
            &w,
            &corp_id,
            &polity_id,
            Some(&vet_snap),
            &major_bp,
            19_500,
            3_800,
            26,
        );
        let new_sched = compute_program_build_schedule(
            &w,
            &corp_id,
            &polity_id,
            &major_bp,
            PitchKind::NewHullProgram,
        );

        // 1. Component-diff pricing: partial swap is strictly cheaper & faster than major overhaul,
        //    both credit automatic old-part salvage, and both beat brand-new hull build cost & time!
        assert!(
            q_partial.changed_subsystem_share_bp < q_major.changed_subsystem_share_bp
                && q_partial.net_contract_price < q_major.net_contract_price
                && q_partial.refit_drydock_days < q_major.refit_drydock_days,
            "Partial refit ({:?} Cr, {}d) must be cheaper & faster than major overhaul ({:?} Cr, {}d)",
            q_partial.net_contract_price,
            q_partial.refit_drydock_days,
            q_major.net_contract_price,
            q_major.refit_drydock_days
        );
        assert!(
            q_partial.old_parts_salvage_credit > Milli::ZERO
                && q_major.old_parts_salvage_credit > q_partial.old_parts_salvage_credit,
            "Stripped old parts must automatically deduct depreciated salvage credit"
        );
        assert!(
            q_major.net_contract_price < new_sched.monopoly_series_unit_price
                && q_major.refit_drydock_days < new_sched.slow_tempo_new_build_days,
            "Modernization refit must stay cheaper & faster than welding a brand-new hull"
        );

        // 2. Real drydock detention: launching refit detaches ship from active combat fleet until completion,
        //    and completing refit undocks it back into a fleet with higher veteran reliability than green build!
        w.corps
            .get_mut(&corp_id)
            .unwrap()
            .blueprints
            .insert(major_bp.id.clone(), major_bp.clone());
        let ship_name = w.assets.ships[&vet_ship_id].name.clone();
        launch_single_modernization_refit(
            &mut w,
            "pitch_test_refit",
            &corp_id,
            &polity_id,
            &vet_ship_id,
            &ship_name,
            &major_bp,
            q_major,
            &hq_sys,
            0,
        )
        .unwrap();
        assert!(
            is_ship_in_modernization_refit(&w, &vet_ship_id),
            "Ship must be marked detained in modernization drydock"
        );
        assert!(
            w.assets.ships[&vet_ship_id].fleet_id.is_none(),
            "Drydocked ship must be detached from active combat fleet while upgrading"
        );
        assert!(
            crate::v2::military::assign_ship_crew(&mut w, &polity_id, &vet_ship_id, 1_000).is_err(),
            "Detained drydock ship cannot be crew-manipulated remotely mid-refit"
        );

        // Step until drydock finishes -> ship undocks back into active fleet with veteran reliability > green build!
        for _ in 0..80 {
            let _ = step_ship_pitch_day(&mut w).unwrap();
            if w.contracts.pitch_book.refit_jobs.is_empty() {
                break;
            }
        }
        assert!(
            !is_ship_in_modernization_refit(&w, &vet_ship_id),
            "Refit job must finish and undock ship"
        );
        let upgraded_ship = &w.assets.ships[&vet_ship_id];
        assert_eq!(upgraded_ship.blueprint_id, major_bp.id);
        assert!(
            upgraded_ship.fleet_id.is_some(),
            "Completed refit must undock ship back into an active fleet"
        );
        assert!(
            upgraded_ship.specs.reliability_bp > green_new_build_rel,
            "Modernized veteran hull reliability ({}) must exceed brand-new green hull ({})",
            upgraded_ship.specs.reliability_bp,
            green_new_build_rel
        );
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn testbed_bare_hull_outfitting_targeted_revision_truncate_and_voyager_liquidation_conserve_sfc() {
        let mut w = make_full_test_world("testbed_bare_hull_lifecycle", false, false);
        let pid = w.player_polity_id.clone();
        let cid = w.player_corp_id.clone();
        let hq_sys = w.corps[&cid].hq_system_id.clone();

        // Give Corp and Polity comfortable working cash (conserved internal transfers from Households)
        let _ = w.ledger.transfer(
            AccountId::Households(pid.clone()),
            AccountId::Corp(cid.clone()),
            Milli::from_int(4_000),
            "test_corp_seed",
            None,
        );
        let _ = w.ledger.transfer(
            AccountId::Households(pid.clone()),
            AccountId::Polity(pid.clone()),
            Milli::from_int(8_000),
            "test_pol_seed",
            None,
        );

        // Ensure Corp owns an idle Small hull to convert into a Standing Reusable Testbed!
        let tb_ship_id = w.ids.alloc("shp");
        let corv_specs = compute_frozen_blueprint_specs(HullClass::Corvette, 1, 1, 1, 0, "proc_standard");
        w.assets.ships.insert(
            tb_ship_id.clone(),
            crate::v2::types::ShipInstance {
                id: tb_ship_id.clone(),
                name: "旧星鹰护卫艇".into(),
                owner: OwnerId::Corp(cid.clone()),
                blueprint_id: "bp_old_corv".into(),
                specs: corv_specs.clone(),
                hp_milli: corv_specs.max_hp_milli,
                crew_assigned: 0,
                training_bp: 10_000,
                remaining_dv_milli: corv_specs.delta_v_milli,
                fuel_ratio_bp: 10_000,
                supply_ratio_bp: 10_000,
                location: LocationId::System(hq_sys.clone()),
                fleet_id: None,
                damage_remainder: 0,
                age_months: 60,
                origin: None,
            },
        );

        // 1. Convert owned hull -> Standing Reusable Testbed & run 6 months of accelerated maturation!
        let cruiser_bp = w.corps[&cid]
            .blueprints
            .values()
            .find(|b| b.hull_class == HullClass::Cruiser)
            .cloned()
            .unwrap_or_else(|| w.corps[&cid].blueprints.values().next().cloned().unwrap());
        let (_, unc_before) = compute_public_pitch_uncertainty_bp(
            &w.contracts.pitch_book,
            w.corps.get(&cid),
            &cruiser_bp,
        );
        let msg_tb = configure_testbed_ship(&mut w, &cid, &tb_ship_id, "convert", None).unwrap();
        assert!(msg_tb.contains("综合试验舰"));
        for _ in 0..6 {
            let _ = step_admiralty_modernization_month(&mut w).unwrap();
        }
        let tb_rec = &w.contracts.pitch_book.testbed_ships[&tb_ship_id];
        assert_eq!(tb_rec.cumulative_test_months, 6);
        let (_, unc_after) = compute_public_pitch_uncertainty_bp(
            &w.contracts.pitch_book,
            w.corps.get(&cid),
            &cruiser_bp,
        );
        assert!(
            unc_after < unc_before,
            "Reusable Testbed tenure must reduce future pitch uncertainty ({unc_after} < {unc_before})"
        );

        // 2. Pitch -> Lord requests pre-keel targeted design revision -> Corp revises non-keel specs!
        let _ = pitch_blueprint_to_polity(
            &mut w,
            &cid,
            &cruiser_bp.id,
            &pid,
            Milli::from_int(3_200),
            "new_hull_program",
        )
        .unwrap();
        let pitch_id = w.contracts.pitch_book.proposals.keys().next().unwrap().clone();
        let orig_pd = w.contracts.pitch_book.proposals[&pitch_id]
            .predicted_specs
            .pd_intercept_milli;
        let _ = revise_pitch_design(
            &mut w,
            &Seat::Lord {
                polity_id: pid.clone(),
            },
            &pitch_id,
            "boost_thermal_anti_swarm",
            None,
            Some("请强化抗虫近防"),
        )
        .unwrap();
        assert!(matches!(
            w.contracts.pitch_book.proposals[&pitch_id].stage,
            PitchStage::RevisionRequested { .. }
        ));
        let _ = revise_pitch_design(
            &mut w,
            &Seat::Corp {
                corp_id: cid.clone(),
            },
            &pitch_id,
            "boost_thermal_anti_swarm",
            None,
            None,
        )
        .unwrap();
        let p_rev = &w.contracts.pitch_book.proposals[&pitch_id];
        assert!(matches!(p_rev.stage, PitchStage::Pitched));
        assert!(
            p_rev.predicted_specs.pd_intercept_milli > orig_pd,
            "Targeted anti-swarm revision must boost PD intercept"
        );

        // 3. Simulate completed bare-hull sea trial -> In-Place Outfitting to Lead Ship -> Completes cleanly!
        let bare_ship_id = w.ids.alloc("shp");
        let bare_specs = p_rev.predicted_specs.clone();
        w.assets.ships.insert(
            bare_ship_id.clone(),
            crate::v2::types::ShipInstance {
                id: bare_ship_id.clone(),
                name: "毛坯验证一号舰".into(),
                owner: OwnerId::Corp(cid.clone()),
                blueprint_id: cruiser_bp.id.clone(),
                specs: bare_specs.clone(),
                hp_milli: bare_specs.max_hp_milli,
                crew_assigned: 0,
                training_bp: 10_000,
                remaining_dv_milli: bare_specs.delta_v_milli,
                fuel_ratio_bp: 10_000,
                supply_ratio_bp: 10_000,
                location: LocationId::System(hq_sys.clone()),
                fleet_id: None,
                damage_remainder: 0,
                age_months: 0,
                origin: None,
            },
        );
        let contract_id = w.ids.alloc("pprog");
        let esc_ret = AccountId::Escrow {
            contract_id: contract_id.clone(),
            sub: EscrowSubAccount::Retention,
        };
        w.ledger
            .transfer(
                AccountId::Polity(pid.clone()),
                esc_ret,
                Milli::from_int(960),
                "test_ret",
                None,
            )
            .unwrap();
        {
            let p = w.contracts.pitch_book.proposals.get_mut(&pitch_id).unwrap();
            p.agreed_prototype_price = Some(Milli::from_int(3_200));
            p.prototype_contract_id = Some(contract_id.clone());
            p.prototype_ship_id = Some(bare_ship_id.clone());
            p.sea_trial_report = Some(SeaTrialCalibrationReport {
                day: w.clock.day,
                prototype_ship_id: bare_ship_id.clone(),
                measured_specs: bare_specs.clone(),
                firepower_delta_bp: 200,
                dv_delta_bp: 100,
                armor_delta_bp: 0,
                composite_perf_delta_bp: 150,
                real_cost_delta_bp: 0,
                serial_tolerance_bp: 150,
                credibility_before_bp: 7_500,
                credibility_after_bp: 7_800,
                uncertainty_before_bp: unc_after,
                uncertainty_after_bp: unc_after / 2,
                adjusted_ceiling_price: Milli::from_int(3_200),
                rect_cost: Milli::ZERO,
                outcome: SeaTrialOutcome::OnTargetOrExceeded,
                summary_note: "达标".into(),
            });
            p.stage = PitchStage::SeaTrialCompleted {
                measured_specs: bare_specs.clone(),
                real_cost_delta_bp: 0,
                outcome: SeaTrialOutcome::OnTargetOrExceeded,
            };
        }

        let _ = settle_sea_trial_calibration(
            &mut w,
            &Seat::Lord {
                polity_id: pid.clone(),
            },
            &pitch_id,
            "outfit_bare_hull_to_lead_ship",
        )
        .unwrap();
        assert!(matches!(
            w.contracts.pitch_book.proposals[&pitch_id].stage,
            PitchStage::OutfittingLeadShip { .. }
        ));
        assert!(!w.contracts.pitch_book.bare_hull_outfitting_jobs.is_empty());

        let mut days_taken = 0u32;
        for _ in 0..3_000 {
            days_taken += 1;
            let _ = step_ship_pitch_day(&mut w).unwrap();
            if w.contracts.pitch_book.bare_hull_outfitting_jobs.is_empty() {
                break;
            }
        }
        assert!(
            w.contracts.pitch_book.bare_hull_outfitting_jobs.is_empty(),
            "Bare-hull outfitting must complete (ran {days_taken} days)"
        );
        assert!(
            w.contracts
                .pitch_book
                .lead_ship_refurbished_ids
                .contains(&bare_ship_id),
            "Same physical bare hull must graduate cleanly as Lead Ship"
        );
        assert_eq!(w.assets.ships[&bare_ship_id].owner, OwnerId::Polity(pid.clone()));

        // 4. Test `sell_bare_hull_to_voyager` on a rejected bare hull -> sells physical hull & conserves SFC!
        let _ = pitch_blueprint_to_polity(
            &mut w,
            &cid,
            &cruiser_bp.id,
            &pid,
            Milli::from_int(2_800),
            "new_hull_program",
        )
        .unwrap();
        let pitch2 = w
            .contracts
            .pitch_book
            .proposals
            .keys()
            .find(|k| *k != &pitch_id)
            .unwrap()
            .clone();
        let bare2 = w.ids.alloc("shp");
        let c2 = w.ids.alloc("pprog");
        w.assets.ships.insert(
            bare2.clone(),
            crate::v2::types::ShipInstance {
                id: bare2.clone(),
                name: "退单毛坯验证壳".into(),
                owner: OwnerId::Corp(cid.clone()),
                blueprint_id: cruiser_bp.id.clone(),
                specs: bare_specs.clone(),
                hp_milli: bare_specs.max_hp_milli,
                crew_assigned: 0,
                training_bp: 10_000,
                remaining_dv_milli: bare_specs.delta_v_milli,
                fuel_ratio_bp: 10_000,
                supply_ratio_bp: 10_000,
                location: LocationId::System(hq_sys),
                fleet_id: None,
                damage_remainder: 0,
                age_months: 0,
                origin: None,
            },
        );
        w.ledger
            .transfer(
                AccountId::Polity(pid.clone()),
                AccountId::Escrow {
                    contract_id: c2.clone(),
                    sub: EscrowSubAccount::Retention,
                },
                Milli::from_int(840),
                "test_ret2",
                None,
            )
            .unwrap();
        {
            let p2 = w.contracts.pitch_book.proposals.get_mut(&pitch2).unwrap();
            p2.agreed_prototype_price = Some(Milli::from_int(2_800));
            p2.prototype_contract_id = Some(c2);
            p2.prototype_ship_id = Some(bare2.clone());
            p2.sea_trial_report = Some(SeaTrialCalibrationReport {
                day: w.clock.day,
                prototype_ship_id: bare2.clone(),
                measured_specs: bare_specs.clone(),
                firepower_delta_bp: -1_100,
                dv_delta_bp: -900,
                armor_delta_bp: -400,
                composite_perf_delta_bp: -950,
                real_cost_delta_bp: 1_500,
                serial_tolerance_bp: 200,
                credibility_before_bp: 7_800,
                credibility_after_bp: 6_600,
                uncertainty_before_bp: unc_after,
                uncertainty_after_bp: unc_after / 2,
                adjusted_ceiling_price: Milli::from_int(2_100),
                rect_cost: Milli::from_int(600),
                outcome: SeaTrialOutcome::SafetyRedlineFailed,
                summary_note: "红线退单".into(),
            });
            p2.stage = PitchStage::RedlineFailed {
                hull_ship_id: Some(bare2.clone()),
            };
        }
        let msg_sell = settle_sea_trial_calibration(
            &mut w,
            &Seat::Corp { corp_id: cid },
            &pitch2,
            "sell_bare_hull_to_voyager",
        )
        .unwrap();
        assert!(msg_sell.contains("止损变现"));
        assert_eq!(w.assets.ships[&bare2].specs.hull_class, HullClass::Freighter);
        assert!(w.contracts.pitch_book.proposals[&pitch2].merchant_converted);
        assert!(w.contracts.pitch_book.proposals[&pitch2]
            .bare_hull_sold_to_buyer
            .is_some());
        w.ledger.verify_invariants().unwrap();
    }

    #[cfg(feature = "lua-runtime")]
    #[test]
    fn shipbuilding_lua_and_json_override_changes_revision_and_outfitting_live() {
        let mut w = make_full_test_world("shipbuilding_lua_override_live", false, false);
        let mut base_specs =
            compute_frozen_blueprint_specs(HullClass::Cruiser, 2, 2, 2, 1, "proc_standard");
        base_specs.estimated_cost = Milli::from_int(2_000);

        // 1. Baseline official_base evaluation via Lua (`lower_cost` cost_mult_bp=8600, standard_outfitting_labor_pct=45, cred_delta_on_target_bp=300)
        let (base_rev, base_scale_bp, base_label) =
            apply_targeted_design_revision_to_specs_with_world(&w, &base_specs, "lower_cost")
                .expect("official_base lower_cost revision must succeed");
        assert_eq!(base_rev.estimated_cost, Milli::from_int(1_720));
        assert_eq!(base_scale_bp, 8_800);
        assert!(base_label.contains("降本减配"));

        let outfitting_ctx = serde_json::json!({
            "full_labor": 10_000i64,
            "has_revision": false,
            "agreed_price_milli": 2_000_000i64,
        });
        let base_outfitting = crate::v2::policy_host::eval_world_lua_policy(
            &w,
            "shipbuilding/ship_pricing_and_revision.lua",
            "compute_bare_hull_outfitting_params",
            &outfitting_ctx,
        )
        .expect("official_base outfitting params must evaluate");
        assert_eq!(
            base_outfitting
                .get("outfitting_labor")
                .and_then(|v| v.as_i64()),
            Some(4_500)
        );

        let sea_ctx = serde_json::json!({
            "outcome": "on_target_or_exceeded",
            "composite_perf_delta_bp": 100i64,
            "uncertainty_before_bp": 1_400i64,
            "credibility_before_bp": 7_500i64,
            "base_agreed_price_milli": 2_000_000i64,
        });
        let base_sea = crate::v2::policy_host::eval_world_lua_policy(
            &w,
            "shipbuilding/ship_pricing_and_revision.lua",
            "evaluate_sea_trial_calibration",
            &sea_ctx,
        )
        .expect("official_base sea trial calibration must evaluate");
        assert_eq!(
            base_sea.get("credibility_delta_bp").and_then(|v| v.as_i64()),
            Some(300)
        );

        // 2. Construct modified CompiledV2Data overriding Layer-1 JSON parameters and bind live to WorldV2
        let mut modified_data = (*sc_v2_data::types::CompiledV2Data::official_base()).clone();
        modified_data
            .shipbuilding_formulas
            .targeted_revisions
            .get_mut("lower_cost")
            .expect("lower_cost targeted revision must exist")
            .cost_mult_bp = 7_000;
        modified_data
            .shipbuilding_formulas
            .bare_hull_outfitting
            .standard_outfitting_labor_pct = 25;
        modified_data
            .shipbuilding_formulas
            .sea_trial_calibration
            .cred_delta_on_target_bp = 550;
        *modified_data
            .merged_json_root
            .pointer_mut(
                "/shipbuilding/shipbuilding_formulas/targeted_revisions/lower_cost/cost_mult_bp",
            )
            .expect("merged_json_root lower_cost.cost_mult_bp must exist") = serde_json::json!(7000);
        *modified_data
            .merged_json_root
            .pointer_mut(
                "/shipbuilding/shipbuilding_formulas/bare_hull_outfitting/standard_outfitting_labor_pct",
            )
            .expect("merged_json_root standard_outfitting_labor_pct must exist") =
            serde_json::json!(25);
        *modified_data
            .merged_json_root
            .pointer_mut(
                "/shipbuilding/shipbuilding_formulas/sea_trial_calibration/cred_delta_on_target_bp",
            )
            .expect("merged_json_root cred_delta_on_target_bp must exist") = serde_json::json!(550);
        modified_data.bundle_hash = format!(
            "{}_shipbuilding_override_live_test",
            modified_data.bundle_hash
        );

        let rules_clone = w.rules_cfg.clone();
        crate::v2::engine::update_runtime_bundle_v2(
            &mut w,
            std::sync::Arc::new(modified_data),
            crate::v2::policy_host::official_base_luts(),
            rules_clone,
        );

        // 3. Re-evaluate through WorldV2 -> Lua immediately reflects overridden JSON parameters live!
        let (mod_rev, _, _) =
            apply_targeted_design_revision_to_specs_with_world(&w, &base_specs, "lower_cost")
                .expect("overridden lower_cost revision must succeed");
        assert_eq!(
            mod_rev.estimated_cost,
            Milli::from_int(1_400),
            "Overriding lower_cost.cost_mult_bp 8600 -> 7000 must drop 2000 Cr cost to 1400 Cr live via Lua"
        );
        assert!(mod_rev.estimated_cost < base_rev.estimated_cost);

        let mod_outfitting = crate::v2::policy_host::eval_world_lua_policy(
            &w,
            "shipbuilding/ship_pricing_and_revision.lua",
            "compute_bare_hull_outfitting_params",
            &outfitting_ctx,
        )
        .expect("overridden outfitting params must evaluate");
        assert_eq!(
            mod_outfitting
                .get("outfitting_labor")
                .and_then(|v| v.as_i64()),
            Some(2_500),
            "Overriding standard_outfitting_labor_pct 45 -> 25 must change outfitting_labor 4500 -> 2500 live via Lua"
        );

        let mod_sea = crate::v2::policy_host::eval_world_lua_policy(
            &w,
            "shipbuilding/ship_pricing_and_revision.lua",
            "evaluate_sea_trial_calibration",
            &sea_ctx,
        )
        .expect("overridden sea trial calibration must evaluate");
        assert_eq!(
            mod_sea.get("credibility_delta_bp").and_then(|v| v.as_i64()),
            Some(550),
            "Overriding cred_delta_on_target_bp 300 -> 550 must take effect live via Lua"
        );
    }

    #[cfg(feature = "lua-runtime")]
    #[test]
    fn admiralty_pitch_json_and_lua_hot_reload_changes_admiralty_decision_live() {
        use crate::v2::policy_host::PolicyHost;
        use sc_v2_data::types::CompiledV2Data;

        let mut w = make_full_test_world("seed_admiralty_hotreload_live", true, false);
        let pid = w.player_polity_id.clone();
        let cid = w.player_corp_id.clone();

        let base_specs =
            compute_frozen_blueprint_specs(HullClass::Cruiser, 1, 1, 1, 0, "proc_standard");
        let eval_in = AdmiraltyEvalInput {
            pitch_id: "pitch_hotreload_1".into(),
            pitch_kind: PitchKind::NewHullProgram,
            hull_class: HullClass::Cruiser,
            ask_price: Milli::from_int(2_150),
            negotiation_round: 0,
            predicted_specs: base_specs.clone(),
            uncertainty_bp: 1_000,
            corp_credibility_bp: 7_500,
            monopoly_reference_price: Milli::from_int(2_000),
            fleet_count_is_full: false,
            active_same_class_count: 1,
            active_medium_count: 1,
            active_capital_count: 0,
            own_best_class_specs: base_specs.clone(),
            oldest_class_age_months: 24,
            rival_max_firepower_milli: 0,
            rival_max_dv_milli: 0,
            rival_max_armor_milli: 0,
            spendable_treasury: Milli::from_int(20_000),
            monthly_net_fiscal_capacity: Milli::from_int(2_000),
            seller_has_berth: true,
            at_war: false,
        };

        let base_decision = evaluate_pitch_for_admiralty_with_data(
            &w.data_arc(),
            &eval_in,
            &w.data().peacetime_and_pitch.pitch,
        );
        assert_eq!(
            base_decision,
            AdmiraltyPitchDecision::CounterOffer {
                offer_price: Milli::from_int(1_936),
                cost_overrun_share_bp: 5_125,
                reason: match &base_decision {
                    AdmiraltyPitchDecision::CounterOffer { reason, .. } => reason.clone(),
                    other => panic!("expected CounterOffer under official_base, got {other:?}"),
                },
            }
        );

        let sample_bp = w.corps[&cid]
            .blueprints
            .values()
            .find(|bp| bp.hull_class.yard_scale() == YardScale::Small)
            .expect("starter blueprint with the overridden small schedule")
            .clone();
        let base_sched =
            compute_program_build_schedule(&w, &cid, &pid, &sample_bp, PitchKind::NewHullProgram);

        // Write overridden `pitch_and_admiralty.json` + `admiralty_pitch.lua` on disk and hot-reload!
        let tmp_root = std::env::temp_dir().join(format!(
            "sc_opt2_admiralty_pitch_hotreload_{}",
            std::process::id()
        ));
        let data_dir = tmp_root.join("data");
        let scripts_dir = tmp_root.join("scripts");
        std::fs::create_dir_all(data_dir.join("shipbuilding")).unwrap();
        std::fs::create_dir_all(scripts_dir.join("shipbuilding")).unwrap();

        let base_bundle = CompiledV2Data::official_base();
        let mut pa_json = base_bundle
            .merged_json_root
            .pointer("/shipbuilding/pitch_and_admiralty")
            .cloned()
            .expect("official_base has /shipbuilding/pitch_and_admiralty");
        let base_score = ship_capability_score_baked(w.luts(), &base_specs);
        assert_eq!(base_score, ship_capability_score_with_data(&w.data_arc(), &base_specs));
        pa_json["capability_score_weights"]["firepower_w"] = serde_json::json!(77);
        pa_json["admiralty_eval"]["proto_rd_premium_mult_bp"] = serde_json::json!(13000);
        pa_json["schedule_and_pricing"]["scale_schedule"]["small"]["base_markup_bp"] =
            serde_json::json!(16500);
        pa_json["schedule_and_pricing"]["scale_schedule"]["medium"]["base_markup_bp"] =
            serde_json::json!(26000);
        std::fs::write(
            data_dir.join("shipbuilding/pitch_and_admiralty.json"),
            serde_json::to_string_pretty(&pa_json).unwrap(),
        )
        .unwrap();

        let orig_lua = base_bundle
            .lua_sources
            .get("shipbuilding/admiralty_pitch.lua")
            .expect("official_base has shipbuilding/admiralty_pitch.lua");
        let mod_lua = orig_lua.replace(
            "\"海军部批准原型首舰立项【\"",
            "\"海军部【热重载新公式】批准原型首舰立项【\"",
        );
        assert_ne!(orig_lua, &mod_lua);
        std::fs::write(scripts_dir.join("shipbuilding/admiralty_pitch.lua"), mod_lua).unwrap();

        let mod_data = CompiledV2Data::load_from_dirs(&data_dir, &scripts_dir, &[])
            .expect("hot-reloaded pitch_and_admiralty JSON + Lua bundle must compile cleanly");
        let _ = std::fs::remove_dir_all(&tmp_root);

        let mod_host = crate::v2::policy_host::V2LuaPolicyHost::compile_and_bake(mod_data.clone())
            .expect("hot-reloaded pitch_and_admiralty bundle must bake cleanly");
        let rules_cfg = w.rules_cfg.clone();
        crate::v2::engine::update_runtime_bundle_v2(&mut w, mod_data, mod_host.luts(), rules_cfg);

        let baked_score = ship_capability_score_baked(w.luts(), &base_specs);
        assert_ne!(base_score, baked_score);
        assert_eq!(baked_score, ship_capability_score_with_data(&w.data_arc(), &base_specs));
        let mod_decision = evaluate_pitch_for_admiralty_with_data(
            &w.data_arc(),
            &eval_in,
            &w.data().peacetime_and_pitch.pitch,
        );
        match mod_decision {
            AdmiraltyPitchDecision::ApprovePrototype {
                agreed_price,
                reason,
            } => {
                assert_eq!(agreed_price, Milli::from_int(2_150));
                assert!(
                    reason.contains("海军部【热重载新公式】批准原型首舰立项"),
                    "Lua script hot-reload edit must appear in Admiralty approval reason: {reason}"
                );
            }
            other => panic!(
                "Overriding proto_rd_premium_mult_bp 11000 -> 13000 must flip CounterOffer -> ApprovePrototype live, got {other:?}"
            ),
        }

        let mod_sched =
            compute_program_build_schedule(&w, &cid, &pid, &sample_bp, PitchKind::NewHullProgram);
        assert!(
            mod_sched.monopoly_series_unit_price > base_sched.monopoly_series_unit_price,
            "Overriding scale_schedule.base_markup_bp must raise monopoly_series_unit_price live ({:?} vs {:?})",
            mod_sched.monopoly_series_unit_price,
            base_sched.monopoly_series_unit_price
        );
        assert_eq!(w.daily_lua_calls, 0);
        w.ledger.verify_invariants().unwrap();
    }
}
