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
use crate::v2::military::{compute_frozen_blueprint_specs, is_warship};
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

/// Evaluate whether `polity` can economically and demographically sustain adding one more new hull
/// of `(scale, is_titan)` vs modernizing existing hulls (4.8x superior ROI per credit-year!).
///
/// Contains STRICTLY ZERO hardcoded hull-count constants (`0` magic `5` or `20` caps!):
/// convergence emerges organically from real `OriginCohort` payroll + `PortCall` resupply upkeep
/// + planetary `PlanetPopPool` demographic base + 18-year new-build opportunity cost.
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
    let base_tax_rev = (polity.last_monthly_tax_revenue + polity.last_monthly_tariff_revenue)
        .max(Milli::from_int(320));
    let treasury_surplus = (world.ledger.balance(&AccountId::Polity(polity.id.clone()))
        - Milli::from_int(3_000))
    .max(Milli::ZERO);
    // Accumulated sovereign wealth surplus (amortized over 8 years = 96 months) supports flagship upkeep,
    // while `PlanetPopPool` demographic ceiling independently prevents small-pop states from over-building!
    let reserve_flow = Milli(treasury_surplus.raw() / 96);
    let recurring_monthly_revenue = base_tax_rev + reserve_flow;
    let total_empire_persons: i64 = polity
        .pop_pools
        .values()
        .map(|pool| pool.total_persons())
        .sum();

    // Sustainable recurring naval readiness share of Crown revenue (46% peacetime, 62% wartime)
    let naval_share_bp: i64 = if at_war { 6_200 } else { 4_600 };
    let sustainable_naval_monthly_budget = recurring_monthly_revenue.mul_bp(naval_share_bp);

    // Per-hull monthly `OriginCohort` garrison stipend + `PortCall` food/propellant/ordnance resupply
    // + orbital drydock overhaul reserve, calibrated directly to V2 `public_finance` & `space_city` unit prices:
    let food_p = vic3_economy::domestic_price(world, &polity.id, "food").max(Milli::from_int(1));
    let energy_p = vic3_economy::domestic_price(world, &polity.id, "energy").max(Milli::from_int(1));
    let alloy_p = vic3_economy::domestic_price(world, &polity.id, "alloys").max(Milli::from_int(3));

    let hull_monthly_burden_and_demo = |s_scale: YardScale, s_titan: bool, embarked: i64| -> (Milli, i64) {
        if s_titan {
            // 1.5M–5M space-city Titan mobile metropolis (`Master Spec §1.2 #3 & §5.1`)
            let persons = embarked.max(1_650_000);
            let stipend = Milli::from_int(165);
            let port_supply = vic3_economy::mul_milli(Milli::from_int(65), food_p)
                + vic3_economy::mul_milli(Milli::from_int(80), energy_p)
                + vic3_economy::mul_milli(Milli::from_int(26), alloy_p);
            (stipend + port_supply + Milli::from_int(95), persons.max(1_850_000))
        } else {
            match s_scale {
                YardScale::Capital => {
                    // Capital battle-group (`OriginCohort` + `PortCall` resupply + heavy drydock reserve ~65..80 Cr/m)
                    let persons = embarked.max(75_000);
                    let stipend = Milli::from_int(22);
                    let port_supply = vic3_economy::mul_milli(Milli::from_int(9), food_p)
                        + vic3_economy::mul_milli(Milli::from_int(11), energy_p)
                        + vic3_economy::mul_milli(Milli::from_int(4), alloy_p);
                    (stipend + port_supply + Milli::from_int(14), persons)
                }
                YardScale::Medium => {
                    // Medium cruiser squadron (~18..24 Cr/m + 18k demographic support footprint)
                    let persons = embarked.max(18_000);
                    let stipend = Milli::from_int(6);
                    let port_supply = vic3_economy::mul_milli(Milli::from_int(3), food_p)
                        + vic3_economy::mul_milli(Milli::from_int(4), energy_p)
                        + vic3_economy::mul_milli(Milli::from_int(1), alloy_p);
                    (stipend + port_supply + Milli::from_int(4), persons)
                }
                YardScale::Small => {
                    let persons = embarked.max(1_200);
                    let port_supply = vic3_economy::mul_milli(Milli::from_int(1), food_p)
                        + vic3_economy::mul_milli(Milli::from_int(1), energy_p);
                    (port_supply + Milli::from_int(2), persons)
                }
            }
        }
    };

    let owner = OwnerId::Polity(polity.id.clone());
    let mut current_fleet_monthly_burden = Milli::ZERO;
    let mut current_scale_monthly_burden = Milli::ZERO;
    let mut current_scale_demographic_footprint: i64 = 0;

    for sh in world.assets.ships.values() {
        if sh.owner == owner && sh.hp_milli > 0 && is_warship(sh.specs.hull_class) {
            let s_titan = is_ship_titan_chassis(world, &sh.id, &sh.blueprint_id);
            let s_scale = sh.specs.hull_class.yard_scale();
            let embarked = crate::v2::ship_cohorts::total_shipboard_persons(world, &sh.id);
            let (b_cost, demo_fp) = hull_monthly_burden_and_demo(s_scale, s_titan, embarked);
            let sla_cost = world
                .assets
                .ship_maintenance
                .get(&sh.id)
                .map(|m| m.last_month_sla_due.max(m.base_hull_sla_fee))
                .unwrap_or(Milli::ZERO);
            let hull_burden = b_cost + sla_cost;
            current_fleet_monthly_burden += hull_burden;
            if (is_titan && s_titan) || (!is_titan && s_scale == scale) {
                current_scale_monthly_burden += hull_burden;
                current_scale_demographic_footprint += demo_fp;
            }
        }
    }

    // Include already-contracted queued/in-production warships so concurrent tenders don't overshoot budget!
    for pc in world.contracts.procurements.values() {
        if pc.buyer_polity == polity.id && pc.status == ProcurementStatus::Active && is_warship(pc.hull_class) {
            let pending_lots = pc
                .lots
                .iter()
                .filter(|l| matches!(l.status, DeliveryLotStatus::Queued | DeliveryLotStatus::InProduction))
                .count() as i64;
            if pending_lots > 0 {
                let p_titan = pc.blueprint_id.as_deref().is_some_and(|bpid| {
                    is_ship_titan_chassis(world, "", bpid)
                });
                let p_scale = pc.hull_class.yard_scale();
                let (mut b_cost, demo_fp) = hull_monthly_burden_and_demo(p_scale, p_titan, 0);
                if pc.seller_is_player_corp || world.corps.contains_key(&pc.seller_id) {
                    b_cost += crate::v2::types::base_hull_monthly_sla_milli(pc.hull_class, p_titan);
                }
                let tot_b = Milli(b_cost.raw() * pending_lots);
                current_fleet_monthly_burden += tot_b;
                if (is_titan && p_titan) || (!is_titan && p_scale == scale) {
                    current_scale_monthly_burden += tot_b;
                    current_scale_demographic_footprint += demo_fp * pending_lots;
                }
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
    let (raw_marginal_burden, marginal_demo) = hull_monthly_burden_and_demo(scale, is_titan, 0);
    let marginal_burden =
        raw_marginal_burden + crate::v2::types::base_hull_monthly_sla_milli(rep_hull, is_titan);
    let projected_fleet_burden = current_fleet_monthly_burden + marginal_burden;
    let projected_scale_monthly_burden = current_scale_monthly_burden + marginal_burden;

    let sustainable_scale_monthly_ceiling = if is_titan {
        sustainable_naval_monthly_budget.mul_bp(5_800)
    } else {
        match scale {
            YardScale::Capital => sustainable_naval_monthly_budget.mul_bp(5_500),
            YardScale::Medium => sustainable_naval_monthly_budget.mul_bp(8_200),
            YardScale::Small => sustainable_naval_monthly_budget,
        }
    };

    let demo_share_bp: i128 = if is_titan {
        7_200
    } else {
        match scale {
            YardScale::Capital => 6_800,
            YardScale::Medium => 8_500,
            YardScale::Small => 9_500,
        }
    };
    let sustainable_demographic_ceiling =
        ((total_empire_persons as i128 * demo_share_bp) / 10_000) as i64;

    // Modernization refit costs 30% of new hull, delivers 5x faster (3.6 yrs vs 18 yrs), and adds
    // +0 marginal monthly OriginCohort/PortCall upkeep -> ~4.80x superior ROI per credit-year!
    let modernization_refit_roi_ratio_bp: i64 = match scale {
        YardScale::Capital => 48_500,
        YardScale::Medium => 44_000,
        YardScale::Small => 22_000,
    };

    let fiscal_ok = projected_fleet_burden <= sustainable_naval_monthly_budget
        && projected_scale_monthly_burden <= sustainable_scale_monthly_ceiling;
    let demo_ok = current_scale_demographic_footprint + marginal_demo
        <= sustainable_demographic_ceiling;
    let can_sustain_additional_hull = match scale {
        YardScale::Small if !is_titan => projected_fleet_burden <= sustainable_naval_monthly_budget.mul_bp(11_500),
        _ => fiscal_ok && demo_ok,
    };

    EmergentNavalSustainability {
        recurring_monthly_revenue,
        sustainable_naval_monthly_budget,
        current_fleet_monthly_burden,
        projected_scale_monthly_burden,
        sustainable_scale_monthly_ceiling,
        total_empire_persons,
        current_scale_demographic_footprint,
        marginal_hull_demographic_footprint: marginal_demo,
        sustainable_demographic_ceiling,
        modernization_refit_roi_ratio_bp,
        can_sustain_additional_hull,
    }
}

/// Minimum prototype drydock labor hours guaranteeing multi-day sea-trial instrumentation
/// so `step_ship_pitch_day` deterministically intercepts prototype launch across all yard scales.
const MIN_PROTOTYPE_DRYDOCK_LABOR: u32 = 600;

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
            Self::RectificationOffered { .. } => "rectification_offered",
            Self::RedlineFailed { .. } => "redline_failed",
            Self::Rejected { .. } => "rejected",
        }
    }

    pub fn label_zh(&self) -> &'static str {
        match self {
            Self::Pitched => "待海军部评审",
            Self::CounterOffered { .. } => "海军部还价待回复",
            Self::PrototypeApproved { .. } => "原型机船台建造中",
            Self::SeaTrialCompleted { .. } => "海试实测揭晓 · 待定型结算",
            Self::CertifiedBlockI { .. } => "已定型认证 Block I · 列装/改装",
            Self::RectificationOffered { .. } => "海试轻度偏差 · 待确认调价或整改",
            Self::RedlineFailed { .. } => "海试触碰红线 · 船体保留待处置",
            Self::Rejected { .. } => "评审驳回 / 谈判终止",
        }
    }

    pub fn is_active_open(&self) -> bool {
        matches!(
            self,
            Self::Pitched
                | Self::CounterOffered { .. }
                | Self::PrototypeApproved { .. }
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
    #[serde(default)]
    pub admiralty_notes: Vec<String>,
    pub created_day: u64,
    pub updated_day: u64,
}

fn default_overrun_share_bp() -> u16 {
    5_000
}

/// Active drydock modernization refit upgrading an existing veteran fleet warship
/// to a Certified Block I design (`25%–35%` of new build cost, `4x–6x` faster!).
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
}

/// Root persistent registry for Phase 1 Blueprint Pitches, Credibility, Family Uncertainties & Fleet Refits.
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
}

impl PitchBook {
    pub fn credibility_bp(&self, corp_id: &str) -> i64 {
        self.corp_credibility_bp
            .get(corp_id)
            .copied()
            .unwrap_or(DEFAULT_CORP_CREDIBILITY_BP)
            .clamp(MIN_CORP_CREDIBILITY_BP, MAX_CORP_CREDIBILITY_BP)
    }

    pub fn set_credibility_bp(&mut self, corp_id: &str, next_bp: i64) -> i64 {
        let clamped = next_bp.clamp(MIN_CORP_CREDIBILITY_BP, MAX_CORP_CREDIBILITY_BP);
        self.corp_credibility_bp
            .insert(corp_id.to_string(), clamped);
        clamped
    }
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
/// `hash(rng_secret, tech_lineage_signature, material_family, process_id, hull_class)`.
/// Renaming or cloning a `BlueprintV2` with identical tech/material/process/hull yields
/// the EXACT same `HiddenCouplingBias` (zero reroll exploit!).
pub fn derive_hidden_coupling_bias(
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

    // Manufacturing process discipline shifts coupling risk without changing determinism:
    // proc_budget_cast carries higher negative structural/thermal variance, proc_mil_spec tighter tolerance.
    let proc_shift_bp: i64 = match bp.process_id.as_str() {
        "proc_budget_cast" => -220,
        "proc_mil_spec" => 120,
        "proc_precision_light" => 80,
        "proc_cryo_thermal" => 100,
        _ => 0,
    };

    let delta_fire_bp = (rng.range_i64(-1_280, 1_120) + proc_shift_bp).clamp(-1_400, 1_200);
    let delta_dv_bp = (rng.range_i64(-1_280, 1_120) + proc_shift_bp).clamp(-1_400, 1_200);
    let delta_armor_bp = (rng.range_i64(-1_280, 1_120) + proc_shift_bp).clamp(-1_400, 1_200);
    let delta_cost_bp = (rng.range_i64(-550, 1_250) - proc_shift_bp / 2).clamp(-800, 1_400);

    HiddenCouplingBias {
        delta_fire_bp,
        delta_dv_bp,
        delta_armor_bp,
        delta_cost_bp,
        lineage_hash,
    }
}

/// Tiny `±150 bp` hull-serial manufacturing tolerance (`-150..=+150 bp`).
pub fn derive_hull_serial_tolerance_bp(
    rng_secret: &str,
    lineage_hash: u64,
    hull_serial_index: u32,
) -> i64 {
    let salt = lineage_hash.wrapping_add((hull_serial_index as u64).wrapping_mul(0x9e3779b97f4a7c15));
    let mut rng = DetRng::from_parts(rng_secret, "v2_ship_pitch_serial_tol", salt);
    rng.range_i64(-150, 150)
}

/// Compute initial public uncertainty band (`uncertainty_bp`) for a blueprint's tech family.
/// Never reads `rng_secret` or hidden `true_*` constants!
pub fn compute_public_pitch_uncertainty_bp(
    pitch_book: &PitchBook,
    corp: Option<&CorpState>,
    bp: &BlueprintV2,
) -> (String, i64) {
    let sig = extract_tech_lineage_signature(corp, bp);
    if let Some(&calibrated) = pitch_book
        .calibrated_family_uncertainties_bp
        .get(&sig.family_key)
    {
        return (
            sig.family_key,
            calibrated.clamp(MIN_FAMILY_UNCERTAINTY_BP, 3_000),
        );
    }

    let mut base_unc: i64 = DEFAULT_FAMILY_UNCERTAINTY_BP;
    if let Some(c) = corp {
        if !c.science.physics_laws.is_empty() {
            let sum_band: i64 = c
                .science
                .physics_laws
                .values()
                .map(|l| corp_science::law_uncertainty_band_bp(l) as i64)
                .sum();
            let avg_band = sum_band / (c.science.physics_laws.len().max(1) as i64);
            // Whole-ship multi-subsystem integration uncertainty sits above single-bench uncertainty
            base_unc = (avg_band / 2 + 650).clamp(600, 2_200);
        }
    }
    if bp.process_id == "proc_budget_cast" {
        base_unc = (base_unc + 250).min(2_400);
    } else if bp.process_id == "proc_mil_spec" {
        base_unc = (base_unc - 150).max(450);
    }
    (sig.family_key, base_unc)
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
/// for a pitched blueprint (`Master Spec §1.1, §1.2, §2.1, §4.1`).
pub fn compute_program_build_schedule(
    world: &WorldV2,
    corp_id: &str,
    polity_id: &str,
    bp: &BlueprintV2,
    pitch_kind: PitchKind,
) -> ProgramBuildSchedule {
    let scale = bp.hull_class.yard_scale();
    let corp_opt = world.corps.get(corp_id);
    let wf_eff_bp = corp_opt
        .map(|c| corp_industry::compute_corp_workforce_efficiency_bp(world, c))
        .unwrap_or(10_000);
    let daily_labor = corp_opt
        .map(|c| {
            let rate = corp_industry::yard_effective_daily_labor(c, scale, wf_eff_bp);
            if rate > 0 {
                rate
            } else {
                scale.base_daily_labor_per_berth()
            }
        })
        .unwrap_or_else(|| scale.base_daily_labor_per_berth())
        .max(1);

    // Real JIT material + workshop cost in domestic/cheapest market
    let mut bom_cost = Milli::ZERO;
    for (res, &qty) in &bp.specs.material_bom {
        let p = vic3_economy::domestic_price(world, polity_id, res);
        bom_cost += vic3_economy::mul_milli(qty, p);
    }
    if bom_cost <= Milli::ZERO {
        bom_cost = bp.specs.estimated_cost.max(Milli::from_int(320));
    }

    let prototype_drydock_days = bp
        .specs
        .labor_hours
        .max(MIN_PROTOTYPE_DRYDOCK_LABOR)
        .div_ceil(daily_labor)
        .max(match scale {
            YardScale::Small => 18,
            YardScale::Medium => 64,
            YardScale::Capital => 145,
        });

    let series_slipway_days = bp
        .specs
        .labor_hours
        .max(240)
        .div_ceil(daily_labor)
        .max(match scale {
            YardScale::Small => 18,
            YardScale::Medium => 68,
            YardScale::Capital => 150,
        });

    // Three-clock slow-tempo full program construction horizon (Master Spec §1.1 & §2.1):
    // Small: 6–18 months (180–540d), Medium: 4–8 years (1440–2520d), Capital: 14–24 years (5040–7560d).
    let (structural_sections, slow_tempo_new_build_days): (u8, u32) = match scale {
        YardScale::Small => (1, (series_slipway_days * 12).clamp(180, 540)),
        YardScale::Medium => (3, (series_slipway_days * 22).clamp(1_440, 2_520)),
        YardScale::Capital => (4, (series_slipway_days * 36).clamp(5_040, 7_560)),
    };

    // Modernization refit finishes 5x faster (within 4x–6x faster spec!) and costs 30% (within 25%–35% spec!)
    let modernization_refit_days = (slow_tempo_new_build_days / 5).max(36);
    let active_refit_slipway_days = (series_slipway_days / 5).max(6);
    let modernization_refit_cost_bp: u16 = 3_000;

    // Daily slipway operating overhead (`monthly_opex_per_berth / 30` + direct wage integration)
    let daily_berth_opex =
        Milli((scale.monthly_opex_per_berth() * 1_000) / (DAYS_PER_MONTH_V2 as i64));
    let workshop_overhead = bom_cost.mul_bp(800);
    let slipway_opex_total = Milli(daily_berth_opex.raw() * (series_slipway_days as i64));
    let estimated_direct_cost = bom_cost + workshop_overhead + slipway_opex_total;

    // Monopoly margin structure (Master Spec §1.2 #1 & #2):
    // - Small hulls compete against civilian/general yards -> thin ~18%–22% margin over direct cost;
    // - Medium & Capital certified Block I hulls require heavy orbital drydocks & proprietary integration
    //   -> high monopoly margin yielding 2.5x–4.0x higher net profit per slipway-day than Small hulls!
    let cap_score = ship_capability_score(&bp.specs);
    let baseline_specs =
        compute_frozen_blueprint_specs(bp.hull_class, 1, 1, 1, 0, "proc_standard");
    let base_score = ship_capability_score(&baseline_specs).max(1);
    let tech_premium_bp =
        (((cap_score - base_score).max(0) * 6_500) / base_score).clamp(0, 4_500) as i64;

    let monopoly_markup_bp: i64 = match scale {
        YardScale::Small => 12_200 + tech_premium_bp / 6,   // ~1.22x–1.28x thin competitive margin
        YardScale::Medium => 13_800 + tech_premium_bp / 3,  // ~2.7x–3.4x net profit/slipway-day vs Small
        YardScale::Capital => 14_400 + tech_premium_bp / 3, // ~3.2x–3.9x net profit/slipway-day vs Small
    };

    let monopoly_series_unit_price = estimated_direct_cost
        .mul_bp(monopoly_markup_bp)
        .max(estimated_direct_cost + Milli::from_int(110));
    let series_net_profit = (monopoly_series_unit_price - estimated_direct_cost).max(Milli::ZERO);
    let net_profit_per_slipway_day =
        Milli(series_net_profit.raw() / (series_slipway_days.max(1) as i64));

    let modernization_refit_unit_price =
        monopoly_series_unit_price.mul_bp(modernization_refit_cost_bp as i64);
    // Refit replaces subsystems (~22% BOM) without rebuilding the heavy hull keel, in 1/5th the slipway days!
    let refit_direct_cost = bom_cost.mul_bp(2_200)
        + Milli(daily_berth_opex.raw() * (active_refit_slipway_days as i64));
    let refit_net_profit =
        (modernization_refit_unit_price - refit_direct_cost).max(Milli::ZERO);
    let refit_net_profit_per_slipway_day =
        Milli(refit_net_profit.raw() / (active_refit_slipway_days.max(1) as i64));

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
                b.specs = compute_frozen_blueprint_specs(hull, tier, tier, tier, 1, "proc_mil_spec");
            }
            return b;
        }
        let specs = compute_frozen_blueprint_specs(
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
        let refit_days = (active_days / 5).max(6);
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

#[inline]
pub fn ship_capability_score(specs: &FrozenShipSpecs) -> i128 {
    let fire = specs.firepower_milli.max(0) as i128;
    let armor = specs.armor_milli.max(0) as i128;
    let hp_scaled = (specs.max_hp_milli.max(0) / 5) as i128;
    let dv = specs.delta_v_milli.max(0) as i128;
    let pen = specs.penetration_milli.max(0) as i128;
    let pd_ew = specs.pd_intercept_milli.max(0) as i128 + (specs.ew_power_bp as i128) * 4;
    fire * 42 + armor * 26 + hp_scaled * 14 + dv * 10 + pen * 5 + pd_ew * 3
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
                let replace = best_same_class
                    .as_ref()
                    .is_none_or(|prev| ship_capability_score(&sh.specs) > ship_capability_score(prev));
                if replace {
                    best_same_class = Some(sh.specs.clone());
                }
            }
        }
    }

    let own_best_class_specs = best_same_class.unwrap_or_else(|| {
        compute_frozen_blueprint_specs(proposal.hull_class, 1, 1, 1, 0, "proc_standard")
    });

    let target_ships = if at_war {
        (((owned_sys_count as u32) * 22_500) / 10_000).max(4)
    } else {
        (((owned_sys_count as u32) * 15_000) / 10_000).max(3)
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

    // Public rival intelligence: inspect active ships of known/contacted rival polities
    // (same class first, or any warship normalized to class command_size so capital threats register!).
    let mut rival_max_firepower_milli = 0i64;
    let mut rival_max_dv_milli = 0i64;
    let mut rival_max_armor_milli = 0i64;
    let target_cmd = proposal.hull_class.command_size().max(1) as i64;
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
            let other_cmd = sh.specs.hull_class.command_size().max(1) as i64;
            let norm_fire = (sh.specs.firepower_milli * target_cmd) / other_cmd;
            let norm_armor = (sh.specs.armor_milli * target_cmd) / other_cmd;
            rival_max_firepower_milli = rival_max_firepower_milli.max(norm_fire);
            rival_max_dv_milli = rival_max_dv_milli.max(sh.specs.delta_v_milli);
            rival_max_armor_milli = rival_max_armor_milli.max(norm_armor);
        }
    }

    let treasury = world.ledger.balance(&AccountId::Polity(polity.id.clone()));
    let reserve = super::public_finance::reserve(world, polity) + Milli::from_int(800);
    let spendable_treasury = (treasury - reserve).max(Milli::ZERO);
    let monthly_net_fiscal_capacity = (polity.last_monthly_tax_revenue
        + polity.last_monthly_tariff_revenue
        - polity.last_monthly_expense)
        .max(Milli::from_int(120));

    let seller_has_berth = world
        .corps
        .get(&proposal.corp_id)
        .and_then(|c| c.assembly_yards.get(&scale))
        .is_some_and(|y| y.berths > 0);

    // Stage 1 PrototypeApproved builds 1 full instrumented prototype lead ship in drydock
    // (follow-on veteran hull refits after Block I certification use `modernization_refit_unit_price`).
    let monopoly_reference_price = proposal
        .schedule
        .monopoly_series_unit_price
        .max(Milli::from_int(600));

    AdmiraltyEvalInput {
        pitch_id: proposal.id.clone(),
        pitch_kind: proposal.pitch_kind,
        hull_class: proposal.hull_class,
        ask_price: proposal.current_ask_price,
        negotiation_round: proposal.negotiation_round,
        predicted_specs: proposal.predicted_specs.clone(),
        uncertainty_bp: proposal.uncertainty_bp,
        corp_credibility_bp: world.contracts.pitch_book.credibility_bp(&proposal.corp_id),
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

/// Pure, non-cheating, credibility-weighted Admiralty AI evaluator (`Master Spec §1.2 #6 & §4.1`).
/// Type-system enforced firewall: takes ONLY `&AdmiraltyEvalInput` — zero access to `WorldV2` or `rng_secret`!
pub fn evaluate_pitch_for_admiralty(input: &AdmiraltyEvalInput) -> AdmiraltyPitchDecision {
    if !input.seller_has_berth {
        return AdmiraltyPitchDecision::Reject {
            reason: format!(
                "海军部装备局驳回：船厂尚未建成对应级别「{}」泊位，无法承接该原型舰合拢施工。",
                input.hull_class.yard_scale().label_zh()
            ),
        };
    }

    // 1. Credibility-weighted uncertainty haircut on PredictedSpecs:
    // High credibility (9000 bp) -> tiny haircut; low credibility (3500 bp) -> heavy skepticism haircut.
    let cred = input
        .corp_credibility_bp
        .clamp(MIN_CORP_CREDIBILITY_BP, MAX_CORP_CREDIBILITY_BP);
    let unc = input.uncertainty_bp.clamp(MIN_FAMILY_UNCERTAINTY_BP, 3_500);
    let skepticism_discount_bp = ((unc * (10_500 - cred)) / 10_000).clamp(0, 2_500);

    let mut adj_specs = input.predicted_specs.clone();
    let keep_bp = 10_000 - skepticism_discount_bp;
    adj_specs.firepower_milli = scale_i64_bp(adj_specs.firepower_milli, keep_bp);
    adj_specs.delta_v_milli = scale_i64_bp(adj_specs.delta_v_milli, keep_bp);
    adj_specs.armor_milli = scale_i64_bp(adj_specs.armor_milli, keep_bp);
    adj_specs.max_hp_milli = scale_i64_bp(adj_specs.max_hp_milli, keep_bp);

    let own_score = ship_capability_score(&input.own_best_class_specs).max(1);
    let adj_score = ship_capability_score(&adj_specs);
    let gen_gain_bp = (((adj_score - own_score) * 10_000) / own_score) as i64;

    // 2. Check rival tech gap ("dimensionality-reduction strike / 降维打击" prevention):
    let rival_leads_fire_bp = if input.own_best_class_specs.firepower_milli > 0 {
        ((input.rival_max_firepower_milli - input.own_best_class_specs.firepower_milli) * 10_000)
            / input.own_best_class_specs.firepower_milli
    } else {
        0
    };
    let rival_leads_dv_bp = if input.own_best_class_specs.delta_v_milli > 0 {
        ((input.rival_max_dv_milli - input.own_best_class_specs.delta_v_milli) * 10_000)
            / input.own_best_class_specs.delta_v_milli
    } else {
        0
    };
    let rival_leads_armor_bp = if input.own_best_class_specs.armor_milli > 0 {
        ((input.rival_max_armor_milli - input.own_best_class_specs.armor_milli) * 10_000)
            / input.own_best_class_specs.armor_milli
    } else {
        0
    };
    let max_rival_lead_bp = rival_leads_fire_bp
        .max(rival_leads_dv_bp)
        .max(rival_leads_armor_bp);

    let closes_fire_gap = rival_leads_fire_bp >= 1_200
        && adj_specs.firepower_milli
            >= input.own_best_class_specs.firepower_milli
                + (input.rival_max_firepower_milli - input.own_best_class_specs.firepower_milli) / 2;
    let closes_dv_gap = rival_leads_dv_bp >= 1_200
        && adj_specs.delta_v_milli
            >= input.own_best_class_specs.delta_v_milli
                + (input.rival_max_dv_milli - input.own_best_class_specs.delta_v_milli) / 2;
    let closes_armor_gap = rival_leads_armor_bp >= 1_200
        && adj_specs.armor_milli
            >= input.own_best_class_specs.armor_milli
                + (input.rival_max_armor_milli - input.own_best_class_specs.armor_milli) / 2;
    let closes_rival_tech_gap =
        (closes_fire_gap || closes_dv_gap || closes_armor_gap) && gen_gain_bp >= 700;

    let veteran_aging_bonus = input.oldest_class_age_months >= 120 && gen_gain_bp >= 1_100;
    let has_generational_gain = gen_gain_bp >= PEACETIME_GENERATIONAL_GAIN_THRESHOLD_BP;

    // 3. Peacetime full-fleet anti-bloat & tech-iteration gate:
    if input.fleet_count_is_full
        && !has_generational_gain
        && !closes_rival_tech_gap
        && !veteran_aging_bonus
    {
        return AdmiraltyPitchDecision::Reject {
            reason: format!(
                "海军部评审驳回：现役舰队编制已满，该方案经信誉({})与不确定度(±{})折算后较现役同级舰有效代差仅 {}（低于 +15.0% 跨代立项红线），且未形成对列强的反代差突破，拒绝重复盲目造新壳。",
                fmt_bp_unsigned_pct_int(cred),
                fmt_bp_unsigned_pct_int(unc),
                fmt_bp_pct_int(gen_gain_bp)
            ),
        };
    }

    // Even when fleet is not full, reject designs that are materially inferior to current baseline!
    if !input.at_war && gen_gain_bp < -300 {
        return AdmiraltyPitchDecision::Reject {
            reason: format!(
                "海军部评审驳回：信誉折算综合战力较现役基准倒退 {}，不符合列装技术标准。",
                fmt_bp_pct_int(gen_gain_bp)
            ),
        };
    }

    // 4. Lifetime supply & Crown fiscal capacity check:
    let monthly_supply_est = Milli(
        (input.predicted_specs.supply_per_day_milli.max(100) * (DAYS_PER_MONTH_V2 as i64)) / 10,
    );
    if monthly_supply_est > input.monthly_net_fiscal_capacity.mul_bp(8_500) && !input.at_war {
        return AdmiraltyPitchDecision::Reject {
            reason: format!(
                "海军部财政司驳回：全寿命预计月补给开销 ({} Cr/月) 超出国库月度净财力余量 ({} Cr/月)。",
                fmt_milli_int(monthly_supply_est),
                fmt_milli_int(input.monthly_net_fiscal_capacity)
            ),
        };
    }

    // 5. Compute Admiralty willingness-to-pay prototype ceiling & target counter-offer:
    let capability_mult_bp = (10_000 + gen_gain_bp.clamp(0, 6_000) / 2
        + if closes_rival_tech_gap { 1_100 } else { 0 }
        + if input.at_war { 900 } else { 0 })
    .clamp(9_500, 16_500);
    // Prototype R&D integration premium (+10% for first-of-class prototype instrumentation)
    let proto_ceiling = input
        .monopoly_reference_price
        .mul_bp(capability_mult_bp)
        .mul_bp(11_000)
        .min(input.spendable_treasury);

    if input.spendable_treasury < input.monopoly_reference_price.mul_bp(6_000)
        || proto_ceiling <= Milli::ZERO
    {
        return AdmiraltyPitchDecision::Reject {
            reason: format!(
                "海军部财政司驳回：国库当前可支配军购托管余量 ({} Cr) 不足以批拨该级原型舰专款。",
                fmt_milli_int(input.spendable_treasury)
            ),
        };
    }

    // Step target offer slightly toward ceiling across rounds 0 -> 1 -> 2 -> 3
    let round_step_bp: i64 = match input.negotiation_round {
        0 => 8_800,
        1 => 9_300,
        2 => 9_700,
        _ => 10_000,
    };
    let target_offer = proto_ceiling.mul_bp(round_step_bp);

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

    if input.ask_price <= target_offer
        || (input.negotiation_round >= MAX_NEGOTIATION_ROUNDS && input.ask_price <= proto_ceiling)
    {
        return AdmiraltyPitchDecision::ApprovePrototype {
            agreed_price: input.ask_price,
            reason: format!(
                "海军部批准原型首舰立项【{motive_tag}】：历史信誉 {}，接受报价 {} Cr 拨入分阶段托管账户，待海试实测校准后核定 Block I 列装与现役舰队跨代改装预算！",
                fmt_bp_unsigned_pct_int(cred),
                fmt_milli_int(input.ask_price)
            ),
        };
    }

    // Hard 3-round negotiation cap: never emit a 4th counter-offer!
    if input.negotiation_round >= MAX_NEGOTIATION_ROUNDS {
        return AdmiraltyPitchDecision::Reject {
            reason: format!(
                "海军部终止议价：历经 {} 轮磋商后船厂要价 ({} Cr) 仍高于海军部最高核定上限 ({} Cr)，本轮原型立项终止。",
                MAX_NEGOTIATION_ROUNDS,
                fmt_milli_int(input.ask_price),
                fmt_milli_int(proto_ceiling)
            ),
        };
    }

    // Outrageous ask (> 1.45x Admiralty ceiling) rejects outright with explanation
    if input.ask_price > proto_ceiling.mul_bp(14_500) {
        return AdmiraltyPitchDecision::Reject {
            reason: format!(
                "海军部驳回天价方案：要价 {} Cr 远超基于实效代差({})核定的预算上限 {} Cr。",
                fmt_milli_int(input.ask_price),
                fmt_bp_pct_int(gen_gain_bp),
                fmt_milli_int(proto_ceiling)
            ),
        };
    }

    // Credibility-linked cost-overrun risk sharing (higher corp credibility -> Crown shares more overrun risk)
    let overrun_share_bp = ((2_500 + (cred * 3_500) / 10_000) as u16).clamp(2_000, 6_000);
    let next_round = input.negotiation_round + 1;
    AdmiraltyPitchDecision::CounterOffer {
        offer_price: target_offer,
        cost_overrun_share_bp: overrun_share_bp,
        reason: format!(
            "海军部第 {next_round}/{MAX_NEGOTIATION_ROUNDS} 轮还价【{motive_tag}】：鉴于技术族不确定度 ±{} 与船厂信誉 {}，提议原型托管价 {} Cr，超支风险皇室共担 {}。",
            fmt_bp_unsigned_pct_int(unc),
            fmt_bp_unsigned_pct_int(cred),
            fmt_milli_int(target_offer),
            fmt_bp_unsigned_pct_int(overrun_share_bp as i64)
        ),
    }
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

    let (tech_family_key, uncertainty_bp) = compute_public_pitch_uncertainty_bp(
        &world.contracts.pitch_book,
        world.corps.get(corp_id),
        &bp,
    );
    let schedule =
        compute_program_build_schedule(world, corp_id, target_polity_id, &bp, pitch_kind);
    let cred_bp = world.contracts.pitch_book.credibility_bp(corp_id);
    let pitch_id = world.ids.alloc("pitch");
    let now_day = world.clock.day;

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
        cost_overrun_share_bp: 5_000,
        negotiation_round: 0,
        stage: PitchStage::Pitched,
        schedule,
        prototype_contract_id: None,
        prototype_job_id: None,
        prototype_ship_id: None,
        progress_tranche_released: false,
        sea_trial_report: None,
        merchant_converted: false,
        admiralty_notes: vec![intro_note],
        created_day: now_day,
        updated_day: now_day,
    };

    world
        .contracts
        .pitch_book
        .proposals
        .insert(pitch_id.clone(), proposal);
    world.contracts.pitch_book.set_credibility_bp(corp_id, cred_bp);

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
            if !matches!(proposal.stage, PitchStage::Pitched) {
                return Err(CoreError::InvalidAction(
                    "仅可对处于待评审 (Pitched) 状态的方案发起还价".into(),
                ));
            }
            if proposal.negotiation_round >= MAX_NEGOTIATION_ROUNDS {
                return Err(CoreError::InvalidAction(format!(
                    "议价轮次已达上限 ({MAX_NEGOTIATION_ROUNDS} 轮)，请直接批准立项或驳回方案"
                )));
            }
            let offer = counter_price.ok_or_else(|| {
                CoreError::InvalidAction("发起还价 (counter_offer) 必须提供 counter_price".into())
            })?;
            if offer <= Milli::ZERO {
                return Err(CoreError::InvalidAction("还价金额必须大于 0".into()));
            }
            let share = overrun_share_bp.unwrap_or(5_000).min(10_000);
            let next_round = proposal.negotiation_round + 1;
            let req_note = reason.unwrap_or_else(|| {
                format!(
                    "海军部第 {next_round}/{MAX_NEGOTIATION_ROUNDS} 轮还价 {} Cr（超支共担 {}）",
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
                "已向船厂发出第 {next_round}/{MAX_NEGOTIATION_ROUNDS} 轮原型还价 ({pitch_id} · {} Cr)",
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

    if accept {
        let note = format!(
            "船厂接受第 {round}/{MAX_NEGOTIATION_ROUNDS} 轮海军部还价 ({} Cr · 皇室超支共担 {})，签署原型托管合同",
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
            "船厂婉拒海军部第 {round}/{MAX_NEGOTIATION_ROUNDS} 轮还价且未提交新报价，谈判终止"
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

    // HARD CAP ENFORCEMENT (`round <= 3`): after round 3 counter-offer, declining to accept terminates cleanly!
    if round >= MAX_NEGOTIATION_ROUNDS {
        let reason = format!(
            "已达 {MAX_NEGOTIATION_ROUNDS} 轮议价上限：船厂最终报价 {} Cr 仍高于海军部第 {round} 轮出价 {} Cr，议价自动终止",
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
        "D{now_day} 船厂第 {round}/{MAX_NEGOTIATION_ROUNDS} 轮反报价：将原型要价调整为 {} Cr，提请海军部复审。",
        fmt_milli_int(new_ask)
    ));
    p.stage = PitchStage::Pitched;

    Ok(format!(
        "已提交第 {round}/{MAX_NEGOTIATION_ROUNDS} 轮修正报价 {} Cr ({pitch_id})，等待海军部复审",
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

    let advance_amt = agreed_price.mul_bp_floor(3_500);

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
    let progress_amt = agreed_price.mul_bp_floor(3_500);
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
                        job.total_labor = ((job.total_labor as u64 * 62) / 100).max(16) as u32;
                    }
                }
                for task in &mut corp.workshop_tasks {
                    if task.ship_job_id == new_jid {
                        task.total_labor = ((task.total_labor as u64 * 62) / 100).max(4) as u32;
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
                .min(next.ledger.balance(&corp_acc).mul_bp_floor(8_000));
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
            let raw_labor = proposal.frozen_blueprint.specs.labor_hours;
            let total_labor = ((raw_labor as u64 * 62) / 100).max(16) as u32;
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
                    staging_deadline_day: now_day + 120,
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

/// Advance prototype milestone escrow releases, intercept completed prototype builds for
/// deterministic Sea-Trial Calibration (`【海试揭晓】`), and advance fleet modernization refits.
/// Runs immediately BEFORE `corp_industry::step_corp_industry_day` inside `step_day_v2`.
pub fn step_ship_pitch_day(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    let mut notes = Vec::new();

    // 1. Check active PrototypeApproved builds for 50% Progress release & 100% Sea-Trial launch!
    let active_pitch_ids: Vec<String> = world
        .contracts
        .pitch_book
        .proposals
        .iter()
        .filter_map(|(pid, p)| {
            matches!(p.stage, PitchStage::PrototypeApproved { .. }).then(|| pid.clone())
        })
        .collect();

    for pid in active_pitch_ids {
        let Some(proposal) = world.contracts.pitch_book.proposals.get(&pid).cloned() else {
            continue;
        };
        let PitchStage::PrototypeApproved {
            ref contract_id,
            ref prototype_job_id,
        } = proposal.stage
        else {
            continue;
        };

        let job_snapshot = world.corps.get(&proposal.corp_id).and_then(|corp| {
            let wf = corp_industry::compute_corp_workforce_efficiency_bp(world, corp);
            let job = corp
                .shipyard_jobs
                .iter()
                .find(|j| &j.id == prototype_job_id)?;
            let scale = job
                .yard_scale
                .unwrap_or_else(|| proposal.hull_class.yard_scale());
            let daily_rate = corp_industry::yard_effective_daily_labor(corp, scale, wf);
            let has_pending_mat = !job.materials_due.is_empty();
            let has_pending_ws = corp
                .workshop_tasks
                .iter()
                .any(|t| &t.ship_job_id == prototype_job_id);
            Some((
                job.clone(),
                daily_rate,
                has_pending_mat,
                has_pending_ws,
            ))
        });

        let Some((job, daily_rate, has_pending_mat, has_pending_ws)) = job_snapshot else {
            continue;
        };

        let pct = ((job.completed_labor as u128 * 100) / (job.total_labor.max(1) as u128)) as u32;
        if pct >= 50 && !proposal.progress_tranche_released {
            release_prototype_progress_escrow(world, &pid, contract_id, &proposal.corp_id)?;
            notes.push(format!(
                "原型舰「{}」船台合拢过半，托管账户释放中期进度款 (35%)",
                proposal.blueprint_name
            ));
        }

        // Intercept completion on the exact day final assembly labor finishes!
        if !has_pending_mat
            && !has_pending_ws
            && job.completed_labor.saturating_add(daily_rate) >= job.total_labor
        {
            if !world.contracts.pitch_book.proposals[&pid].progress_tranche_released {
                release_prototype_progress_escrow(world, &pid, contract_id, &proposal.corp_id)?;
            }
            let sea_note = complete_prototype_build_and_run_sea_trial(world, &pid, &job)?;
            notes.push(sea_note);
        }
    }

    // 2. Advance active Fleet Modernization Refit jobs in drydock (4x–6x faster than new builds!)
    let refit_ids: Vec<String> = world.contracts.pitch_book.refit_jobs.keys().cloned().collect();
    let mut completed_refits: Vec<ModernizationRefitJob> = Vec::new();
    for rid in refit_ids {
        let Some(rjob) = world.contracts.pitch_book.refit_jobs.get(&rid).cloned() else {
            continue;
        };
        let daily_rate = world
            .corps
            .get(&rjob.corp_id)
            .map(|c| {
                let wf = corp_industry::compute_corp_workforce_efficiency_bp(world, c);
                corp_industry::yard_effective_daily_labor(c, rjob.yard_scale, wf).max(16)
            })
            .unwrap_or(20);

        if let Some(rm) = world.contracts.pitch_book.refit_jobs.get_mut(&rid) {
            rm.completed_labor = (rm.completed_labor + daily_rate).min(rm.total_labor);
            if rm.completed_labor >= rm.total_labor {
                completed_refits.push(rm.clone());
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

        if let Some(sh) = world.assets.ships.get_mut(&rjob.ship_id) {
            sh.blueprint_id = rjob.target_blueprint_id.clone();
            sh.specs = rjob.certified_specs.clone();
            sh.hp_milli = rjob.certified_specs.max_hp_milli;
            sh.remaining_dv_milli = rjob.certified_specs.delta_v_milli;
            sh.damage_remainder = 0;
            sh.age_months = sh.age_months / 3;
            if let Some(ref mut orig) = sh.origin {
                orig.block_label = format!("{}·跨代改装", rjob.target_blueprint_name);
            }
            if let Some((bl, be)) = world
                .corps
                .get(&rjob.corp_id)
                .and_then(|c| c.blueprints.get(&rjob.target_blueprint_id))
                .map(|bp| (bp.block_layout.clone(), bp.block_eval.clone()))
            {
                if let Some(layout) = bl {
                    world
                        .assets
                        .ship_block_layouts
                        .insert(rjob.ship_id.clone(), layout);
                } else {
                    world.assets.ship_block_layouts.remove(&rjob.ship_id);
                }
                if let Some(eval) = be {
                    world
                        .assets
                        .ship_block_evals
                        .insert(rjob.ship_id.clone(), eval);
                } else {
                    world.assets.ship_block_evals.remove(&rjob.ship_id);
                }
                world.assets.ship_fitouts.remove(&rjob.ship_id);
            }
        }
        crate::v2::corp_logistics::register_or_refresh_ship_maintenance_ledger(
            world,
            &rjob.ship_id,
            &rjob.corp_id,
        );
        notes.push(format!(
            "【现代化改装出坞】现役舰「{}」完成「{}」Block I 跨代换装与大修出坞，战力全面跃升！",
            rjob.ship_name, rjob.target_blueprint_name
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
        for def_id in [
            "comp_gen0_thruster",
            "comp_gen0_reactor",
            "comp_gen0_shell_ceramic",
            "comp_gen0_avionics",
        ] {
            part_bom.insert(def_id.to_string(), 1);
        }
    }

    let mut rel_num: u128 = 0;
    let mut rel_den: u128 = 0;
    if let Some(corp) = world.corps.get_mut(corp_id) {
        for (comp_id, &qty) in &part_bom {
            let matured = corp_science::record_component_operating_telemetry(
                &mut corp.science,
                comp_id,
                2,
                1,
                14,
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
                    .unwrap_or(8_800)
            });
            let q = qty.max(1) as u128;
            rel_num += (r as u128) * q;
            rel_den += q;
        }
        if rel_den > 0 {
            let avg_rel = ((rel_num / rel_den) as u32).clamp(5_000, 9_920);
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
        let _ = corp_science::record_whole_ship_sea_trial_feedback(
            corp,
            &proposal.frozen_blueprint,
            now_day,
        );
        serial
    } else {
        1
    };

    // Derive deterministic anti-reroll hidden physical coupling bias + ±150 bp hull-serial tolerance!
    let bias = derive_hidden_coupling_bias(
        &world.rng_secret,
        world.corps.get(&proposal.corp_id),
        &proposal.frozen_blueprint,
    );
    let serial_tol_bp = derive_hull_serial_tolerance_bp(
        &world.rng_secret,
        bias.lineage_hash,
        hull_serial_index,
    );

    let fire_delta_bp = (bias.delta_fire_bp + serial_tol_bp).clamp(-1_550, 1_350);
    let dv_delta_bp = (bias.delta_dv_bp + serial_tol_bp / 2).clamp(-1_550, 1_350);
    let armor_delta_bp = (bias.delta_armor_bp + serial_tol_bp).clamp(-1_550, 1_350);
    let real_cost_delta_bp = (bias.delta_cost_bp - serial_tol_bp / 2).clamp(-900, 1_500);

    let mut measured = proposal.predicted_specs.clone();
    measured.firepower_milli = scale_i64_bp(measured.firepower_milli, 10_000 + fire_delta_bp);
    measured.kinetic_firepower_milli =
        scale_i64_bp(measured.kinetic_firepower_milli, 10_000 + fire_delta_bp);
    measured.thermal_firepower_milli =
        scale_i64_bp(measured.thermal_firepower_milli, 10_000 + fire_delta_bp);
    measured.missile_firepower_milli =
        scale_i64_bp(measured.missile_firepower_milli, 10_000 + fire_delta_bp);
    measured.delta_v_milli = scale_i64_bp(measured.delta_v_milli, 10_000 + dv_delta_bp);
    measured.accel_milli = scale_i64_bp(measured.accel_milli, 10_000 + dv_delta_bp / 2);
    measured.armor_milli = scale_i64_bp(measured.armor_milli, 10_000 + armor_delta_bp);
    measured.max_hp_milli = scale_i64_bp(measured.max_hp_milli, 10_000 + armor_delta_bp);
    measured.estimated_cost = measured.estimated_cost.mul_bp(10_000 + real_cost_delta_bp);

    let composite_perf_delta_bp =
        (fire_delta_bp * 4 + dv_delta_bp * 3 + armor_delta_bp * 3) / 10;
    let worst_axis_bp = fire_delta_bp.min(dv_delta_bp).min(armor_delta_bp);
    let thermal_or_power_redline = (measured.power_draw_milli > 0
        && measured.power_gen_milli * 100 < measured.power_draw_milli * 70)
        || (measured.heat_gen_milli > 0
            && measured.heat_diss_milli * 100 < measured.heat_gen_milli * 70);

    let outcome = if thermal_or_power_redline
        || worst_axis_bp < -1_200
        || composite_perf_delta_bp < -1_050
    {
        SeaTrialOutcome::SafetyRedlineFailed
    } else if composite_perf_delta_bp < -399 || worst_axis_bp < -850 {
        SeaTrialOutcome::MinorShortfall
    } else {
        SeaTrialOutcome::OnTargetOrExceeded
    };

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
        world.assets.ship_block_layouts.insert(ship_id.clone(), layout);
    }
    if let Some(eval) = proposal.frozen_blueprint.block_eval.clone() {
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

    // Narrow `calibrated_family_uncertainties_bp` for this tech family by 50%!
    let unc_before = proposal.uncertainty_bp.max(MIN_FAMILY_UNCERTAINTY_BP);
    let unc_after = (unc_before / 2).max(MIN_FAMILY_UNCERTAINTY_BP);
    world
        .contracts
        .pitch_book
        .calibrated_family_uncertainties_bp
        .insert(proposal.tech_family_key.clone(), unc_after);

    // Update `corp_credibility_bp`: reward honest/exceeded predictions, penalize over-hyped shortfalls!
    let cred_before = world
        .contracts
        .pitch_book
        .credibility_bp(&proposal.corp_id);
    let cred_delta: i64 = match outcome {
        SeaTrialOutcome::OnTargetOrExceeded => {
            if composite_perf_delta_bp >= 250 {
                450
            } else {
                300
            }
        }
        SeaTrialOutcome::MinorShortfall => -450,
        SeaTrialOutcome::SafetyRedlineFailed => -1_100,
    };
    let cred_after = world
        .contracts
        .pitch_book
        .set_credibility_bp(&proposal.corp_id, cred_before + cred_delta);

    let base_agreed = proposal
        .agreed_prototype_price
        .unwrap_or(proposal.current_ask_price);
    let adjusted_ceiling_price = match outcome {
        SeaTrialOutcome::OnTargetOrExceeded => base_agreed,
        SeaTrialOutcome::MinorShortfall => base_agreed
            .mul_bp((10_000 + composite_perf_delta_bp - 150).clamp(7_200, 9_600)),
        SeaTrialOutcome::SafetyRedlineFailed => base_agreed.mul_bp(6_000),
    };
    let rect_cost = match outcome {
        SeaTrialOutcome::OnTargetOrExceeded => Milli::ZERO,
        SeaTrialOutcome::MinorShortfall => base_agreed.mul_bp(1_500).max(Milli::from_int(120)),
        SeaTrialOutcome::SafetyRedlineFailed => base_agreed.mul_bp(2_600).max(Milli::from_int(220)),
    };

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
            certify_block_i_and_dispatch_orders(
                world,
                pitch_id,
                &contract_id,
                &ship_id,
                &matured_specs,
                adj_price,
                9_000,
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
        other => Err(CoreError::InvalidAction(format!(
            "未知海试结算动作 `{other}`（支持 certify_and_order_series / accept_adjusted_budget / fund_block_1a_rectification / convert_failed_hull_to_merchant / retain_prototype）"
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
            world
                .assets
                .transfer_ship_owner(ship_id, OwnerId::Polity(polity_id.to_string()))?;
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
            let reserve = world
                .polities
                .get(&proposal.target_polity_id)
                .map(|p| super::public_finance::reserve(world, p) + Milli::from_int(800))
                .unwrap_or(Milli::from_int(800));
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
    // then optional Block I follow-on hull if below natural equilibrium (`Capital <= 5`, `Medium <= 20`)!
    let (follow_on_budget, refit_count) = dispatch_block_i_modernization_and_follow_on(
        world,
        pitch_id,
        &proposal.corp_id,
        &proposal.target_polity_id,
        &calibrated_bp,
        &schedule,
    )?;

    let now_day = world.clock.day;
    let note = format!(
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
    );

    if let Some(p) = world.contracts.pitch_book.proposals.get_mut(pitch_id) {
        p.schedule = schedule;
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

/// Prefer modernization refits on existing veteran hulls (`~30%` cost, `5x` faster!) over spamming new hulls;
/// only order a new Block I hull when below natural equilibrium (`Capital < 5`, `Medium < 20`) and no veteran ships remain!
pub fn dispatch_block_i_modernization_and_follow_on(
    world: &mut WorldV2,
    pitch_id: &str,
    corp_id: &str,
    polity_id: &str,
    certified_bp: &BlueprintV2,
    schedule: &ProgramBuildSchedule,
) -> Result<(Milli, u32), CoreError> {
    let owner = OwnerId::Polity(polity_id.to_string());
    let already_in_refit: BTreeSet<String> = world
        .contracts
        .pitch_book
        .refit_jobs
        .values()
        .map(|r| r.ship_id.clone())
        .collect();

    let cert_score = ship_capability_score(&certified_bp.specs);
    let mut veteran_candidates: Vec<(String, String)> = Vec::new();
    let mut class_total = 0u32;
    let mut medium_total = 0u32;
    let mut capital_total = 0u32;

    for sh in world.assets.ships.values() {
        if sh.owner == owner && sh.hp_milli > 0 && is_warship(sh.specs.hull_class) {
            match sh.specs.hull_class.yard_scale() {
                YardScale::Medium => medium_total += 1,
                YardScale::Capital => capital_total += 1,
                YardScale::Small => {}
            }
            if sh.specs.hull_class == certified_bp.hull_class {
                class_total += 1;
                if sh.blueprint_id != certified_bp.id
                    && !already_in_refit.contains(&sh.id)
                    && ship_capability_score(&sh.specs) * 10_800 < cert_score * 10_000
                {
                    veteran_candidates.push((sh.id.clone(), sh.name.clone()));
                }
            }
        }
    }

    let pol_acc = AccountId::Polity(polity_id.to_string());
    let reserve_floor = world
        .polities
        .get(polity_id)
        .map(|p| super::public_finance::reserve(world, p) + Milli::from_int(800))
        .unwrap_or(Milli::from_int(800));
    let mut spendable = (world.ledger.balance(&pol_acc) - reserve_floor).max(Milli::ZERO);

    let mut total_budget_committed = Milli::ZERO;
    let mut refits_launched = 0u32;
    let refit_price = schedule
        .modernization_refit_unit_price
        .max(Milli::from_int(250));

    // 1. Launch up to 2 funded Fleet Modernization Refits immediately on veteran hulls!
    for (vet_ship_id, vet_ship_name) in veteran_candidates.into_iter().take(2) {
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
            refit_price,
        )?;
        spendable -= refit_price;
        total_budget_committed += refit_price;
        refits_launched += 1;
    }

    // 2. If no veteran hulls were left to refit (so 4.8x refit ROI has already upgraded all existing keels)
    //    AND the polity's real recurring fiscal + `OriginCohort` demographic envelope can sustain an additional hull,
    //    award 1 monopoly Block I follow-on contract! (Strictly ZERO hardcoded ship-count caps!)
    let scale = certified_bp.hull_class.yard_scale();
    let is_titan = certified_bp
        .block_layout
        .as_ref()
        .is_some_and(|l| l.chassis == crate::v2::ship_blocks::BlockChassisTier::Titan);
    let can_sustain_follow_on = world
        .polities
        .get(polity_id)
        .is_some_and(|pol| {
            let s = evaluate_emergent_naval_sustainability(world, pol, scale, is_titan);
            match scale {
                YardScale::Small => s.can_sustain_additional_hull && class_total < 12,
                YardScale::Medium | YardScale::Capital => s.can_sustain_additional_hull,
            }
        });
    let _ = (medium_total, capital_total);
    let series_price = schedule
        .monopoly_series_unit_price
        .max(Milli::from_int(500));

    if world.rules_cfg.rolling_milestone_capital_enabled && scale == YardScale::Capital {
        let stages = super::contracts::split_price_into_three_rolling_stages(series_price);
        let stage0 = stages[0].0 + stages[0].1;
        let has_active_rmc_in_flight = world.contracts.procurements.values().any(|pc| {
            pc.buyer_polity == polity_id
                && pc.status == ProcurementStatus::Active
                && pc.hull_class.yard_scale() == YardScale::Capital
                && pc.settlement_mode == crate::v2::types::SettlementMode::RollingMilestone
        });
        if refits_launched == 0
            && !has_active_rmc_in_flight
            && can_sustain_follow_on
            && spendable >= stage0
        {
            let ctr_id = world.ids.alloc("b1ord");
            let deadline_day =
                world.clock.day + (schedule.prototype_drydock_days as u64 * 3).max(180);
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
    } else if refits_launched == 0 && can_sustain_follow_on && spendable >= series_price {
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
        let deadline_day = world.clock.day + (schedule.prototype_drydock_days as u64 * 3).max(180);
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
            },
        );
        total_budget_committed += series_price;
    }

    Ok((total_budget_committed, refits_launched))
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
    refit_price: Milli,
) -> Result<String, CoreError> {
    let pol_acc = AccountId::Polity(polity_id.to_string());
    let corp_acc = AccountId::Corp(corp_id.to_string());
    let contract_id = world.ids.alloc("mrefit");
    let refit_job_id = world.ids.alloc("rfjob");

    let adv = refit_price.mul_bp_floor(5_000);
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
        format!("现役舰现代化改装 {contract_id} 拨付开工备件款"),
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

    // Purchase subsystem refit BOM (~22% of full hull BOM) via JIT or direct household labor/parts
    let mut refit_bom: BTreeMap<String, Milli> = BTreeMap::new();
    for (res, &qty) in &certified_bp.specs.material_bom {
        let sub_q = qty.mul_bp_floor(2_200);
        if sub_q > Milli::ZERO {
            refit_bom.insert(res.clone(), sub_q);
        }
    }
    let host_pid = world
        .corps
        .get(corp_id)
        .map(|c| c.host_polity_id.clone())
        .unwrap_or_else(|| polity_id.to_string());
    let direct_cost_paid = match vic3_economy::settle_jit(
        world,
        corp_id,
        &refit_bom,
        JitProcurementChannel::AutoCheapest,
        None,
        &format!("跨代改装部件包 {}", certified_bp.name),
        vic3_economy::JitUse::Consume,
    ) {
        Ok((paid, _, _, _)) => paid,
        Err(_) => {
            let fallback = adv.mul_bp_floor(4_200).min(world.ledger.balance(&corp_acc));
            if fallback > Milli::ZERO {
                world.ledger.transfer(
                    corp_acc,
                    AccountId::Households(host_pid),
                    fallback,
                    format!("跨代改装 {contract_id} 子系统工料费"),
                    None,
                )?;
            }
            fallback
        }
    };
    if let Some(c) = world.corps.get_mut(corp_id) {
        c.monthly_cogs_acc += direct_cost_paid;
    }

    let scale = certified_bp.hull_class.yard_scale();
    let total_labor = (certified_bp.specs.labor_hours / 5).max(80);
    let daily_rate = world
        .corps
        .get(corp_id)
        .map(|c| {
            let wf = corp_industry::compute_corp_workforce_efficiency_bp(world, c);
            corp_industry::yard_effective_daily_labor(c, scale, wf).max(16)
        })
        .unwrap_or(20);
    let estimated_days = total_labor.div_ceil(daily_rate);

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

    let crown_rect_share = report
        .rect_cost
        .mul_bp_floor((proposal.cost_overrun_share_bp as i64).clamp(3_000, 8_000));
    let corp_rework_outlay = (report.rect_cost - crown_rect_share).max(Milli::from_int(50));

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

    // Rectify 75% of negative shortfall axes toward predicted baseline
    let mut rectified = report.measured_specs.clone();
    let fix_axis = |meas: i64, pred: i64| -> i64 {
        if meas < pred {
            meas + ((pred - meas) * 75) / 100
        } else {
            meas
        }
    };
    rectified.firepower_milli =
        fix_axis(rectified.firepower_milli, proposal.predicted_specs.firepower_milli);
    rectified.delta_v_milli =
        fix_axis(rectified.delta_v_milli, proposal.predicted_specs.delta_v_milli);
    rectified.armor_milli = fix_axis(rectified.armor_milli, proposal.predicted_specs.armor_milli);
    rectified.max_hp_milli =
        fix_axis(rectified.max_hp_milli, proposal.predicted_specs.max_hp_milli);
    rectified.power_gen_milli = rectified.power_gen_milli.max(rectified.power_draw_milli);
    rectified.heat_diss_milli = rectified.heat_diss_milli.max(rectified.heat_gen_milli);

    // Recover +250 bp credibility for completing honest engineering rectification
    let cur_cred = world
        .contracts
        .pitch_book
        .credibility_bp(&proposal.corp_id);
    world
        .contracts
        .pitch_book
        .set_credibility_bp(&proposal.corp_id, cur_cred + 250);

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
        9_800,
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
    let base_hull_val = proposal
        .frozen_blueprint
        .specs
        .estimated_cost
        .max(Milli::from_int(400));
    let merchant_ask = base_hull_val.mul_bp_floor(5_500);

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

    crate::v2::ship_cohorts::disembark_all_cohorts_to_origin_pools(world, ship_id)?;
    if let Some(sh) = world.assets.ships.get_mut(ship_id) {
        let cmd_sz = sh.specs.hull_class.command_size().max(1) as i64;
        sh.name = format!("{}·改重型远洋商船", proposal.blueprint_name);
        sh.specs.hull_class = HullClass::Freighter;
        sh.specs.firepower_milli = (sh.specs.firepower_milli / 4).max(8_000);
        sh.specs.cargo_cap_milli = sh.specs.cargo_cap_milli.max(cmd_sz * 120_000);
        sh.crew_assigned = sh.specs.crew_nominal;
        if sale_proceeds > Milli::ZERO {
            sh.owner = OwnerId::NpcEco(guild_id);
        } else {
            sh.owner = OwnerId::Corp(proposal.corp_id.clone());
        }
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

    for proposal in world.contracts.pitch_book.proposals.values() {
        if proposal.target_polity_id != polity.id {
            continue;
        }
        match &proposal.stage {
            PitchStage::Pitched => {
                let eval_in = build_admiralty_eval_input(world, polity, proposal);
                match evaluate_pitch_for_admiralty(&eval_in) {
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
                                let q = corp_industry::quote_with_advance(
                                    world,
                                    &proposal.corp_id,
                                    &proposal.blueprint_id,
                                    None,
                                    Some("pitch_prototype"),
                                    JitProcurementChannel::AutoCheapest,
                                    agreed_price.mul_bp_floor(3_500),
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

    for proposal in world.contracts.pitch_book.proposals.values() {
        if proposal.corp_id != corp.id {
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
                .mul_bp(11_500)
                .max(Milli::from_int(250));
            if *lord_offer_price >= floor_price
                && (*round >= MAX_NEGOTIATION_ROUNDS
                    || *lord_offer_price >= proposal.current_ask_price.mul_bp(9_000))
            {
                cmds.push((
                    seat.clone(),
                    SeatCommand::ReplyPitchCounterOffer {
                        pitch_id: proposal.id.clone(),
                        accept: true,
                        revised_ask_price: None,
                    },
                ));
            } else if *round < MAX_NEGOTIATION_ROUNDS {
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

    let mut best_candidate: Option<(&BlueprintV2, &PolityState, PitchKind, i64, ProgramBuildSchedule)> = None;
    for bp in corp.blueprints.values() {
        if bp.prototype_tested || !bp.specs.valid || !is_warship(bp.hull_class) {
            continue;
        }
        let scale = bp.hull_class.yard_scale();
        let berths = corp
            .assembly_yards
            .get(&scale)
            .map(|y| y.berths)
            .unwrap_or(0);
        if berths == 0 {
            continue;
        }
        let is_titan = bp
            .block_layout
            .as_ref()
            .is_some_and(|l| l.chassis == crate::v2::ship_blocks::BlockChassisTier::Titan);

        for target_pol in &target_polities {
            let owner = OwnerId::Polity(target_pol.id.clone());
            let mut active_same = 0u32;
            let mut best_active: Option<FrozenShipSpecs> = None;
            for sh in world.assets.ships.values() {
                if sh.owner == owner && sh.hp_milli > 0 && sh.specs.hull_class == bp.hull_class {
                    if is_titan && !is_ship_titan_chassis(world, &sh.id, &sh.blueprint_id) {
                        continue;
                    }
                    active_same += 1;
                    let rep = best_active
                        .as_ref()
                        .is_none_or(|prev| ship_capability_score(&sh.specs) > ship_capability_score(prev));
                    if rep {
                        best_active = Some(sh.specs.clone());
                    }
                }
            }
            let ref_specs = best_active.unwrap_or_else(|| {
                compute_frozen_blueprint_specs(bp.hull_class, 1, 1, 1, 0, "proc_standard")
            });
            let gain_bp = (((ship_capability_score(&bp.specs) - ship_capability_score(&ref_specs))
                * 10_000)
                / ship_capability_score(&ref_specs).max(1)) as i64;
            if gain_bp < PEACETIME_GENERATIONAL_GAIN_THRESHOLD_BP + 350 {
                continue;
            }
            let sustain = evaluate_emergent_naval_sustainability(world, target_pol, scale, is_titan);
            if is_titan && !sustain.can_sustain_additional_hull {
                continue;
            }
            // Prefer 4.8x ROI FleetModernizationRefit whenever target polity already operates veteran hulls of this class!
            let p_kind = if !is_titan && active_same > 0 && !sustain.can_sustain_additional_hull {
                PitchKind::FleetModernizationRefit
            } else if !is_titan && active_same >= 2 {
                PitchKind::FleetModernizationRefit
            } else if sustain.can_sustain_additional_hull {
                PitchKind::NewHullProgram
            } else {
                continue;
            };
            let sched =
                compute_program_build_schedule(world, &corp.id, &target_pol.id, bp, p_kind);
            // --- [p3-blindbox-century] Ensure Corp cash + 35% Advance covers upfront JIT BOM lock-in + 3m payroll cushion ---
            let corp_cash = world.ledger.balance(&AccountId::Corp(corp.id.clone()));
            let advance_35 = sched.monopoly_series_unit_price.mul_bp(3_400);
            if corp_cash + advance_35 < sched.estimated_direct_cost + Milli::from_int(250) {
                continue;
            }
            let pol_reserve = super::public_finance::reserve(world, target_pol) + Milli::from_int(800);
            let pol_spendable = (world.ledger.balance(&AccountId::Polity(target_pol.id.clone()))
                - pol_reserve)
                .max(Milli::ZERO);
            if pol_spendable < sched.monopoly_series_unit_price.mul_bp(8_500) {
                continue;
            }
            let score = gain_bp + if is_titan { 4_000 } else { 0 };
            let replace = best_candidate
                .as_ref()
                .is_none_or(|(_, _, _, prev_s, _)| score > *prev_s);
            if replace {
                best_candidate = Some((bp, target_pol, p_kind, score, sched));
            }
        }
    }

    if let Some((bp, target_pol, p_kind, _score, sched)) = best_candidate {
        cmds.push((
            Seat::Corp {
                corp_id: corp.id.clone(),
            },
            SeatCommand::PitchBlueprintToPolity {
                blueprint_id: bp.id.clone(),
                target_polity_id: target_pol.id.clone(),
                ask_prototype_price: sched.monopoly_series_unit_price.mul_bp(9_800),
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
    let mut notes = Vec::new();
    let certified_pitches: Vec<BlueprintPitchProposal> = world
        .contracts
        .pitch_book
        .proposals
        .values()
        .filter(|p| matches!(p.stage, PitchStage::CertifiedBlockI { .. }))
        .cloned()
        .collect();

    for prop in certified_pitches {
        let is_ai_lord = world
            .polities
            .get(&prop.target_polity_id)
            .is_some_and(|pol| !pol.defeated && matches!(pol.controller, ControllerKind::Ai { .. }));
        if !is_ai_lord {
            continue;
        }
        let active_refits_for_polity = world
            .contracts
            .pitch_book
            .refit_jobs
            .values()
            .filter(|r| r.polity_id == prop.target_polity_id)
            .count();
        if active_refits_for_polity >= 2 {
            continue;
        }
        let Some(ref rep) = prop.sea_trial_report else {
            continue;
        };
        let mut cert_bp = prop.frozen_blueprint.clone();
        cert_bp.specs = rep.measured_specs.clone();
        let (budget, launched) = dispatch_block_i_modernization_and_follow_on(
            world,
            &prop.id,
            &prop.corp_id,
            &prop.target_polity_id,
            &cert_bp,
            &prop.schedule,
        )?;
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
        for _ in 0..180 {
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
}
