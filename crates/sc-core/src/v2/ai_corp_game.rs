//! Phase 5C (`p5c-corp-regret-ai`): Corporate Game-Theoretic AI Engine (100% JSON + Lua Driven).
//!
//! Architecture:
//! 1. **Layer-1 JSON Truth (`data/v2/ai/corp_doctrine_templates.json` & `prm_and_pricing.json`)**:
//!    - Holds all 20 (`5 doctrines × 4 chassis`) `MacroBlockLayout` ship templates (including
//!      `span2_override_blocks`, `material_family`, `desired_process`, `preferred_hull_class`),
//!      doctrine classification thresholds, threat-telemetry folding weights, PRM+ regret config,
//!      workshop flow-line/capex thresholds, and 6-frontier comparative-advantage + vendor equity rules.
//! 2. **Layer-2 Monthly & On-Demand Lua (`scripts/v2/ai/corp_prm_and_capex_ai.lua` & `sovereign_and_corp_ai.lua`)**:
//!    - Executes `classify_layout_doctrine`, `synthesize_doctrine_template`, `fold_observed_threat_vector`,
//!      `compute_own_doctrine_tech_bonuses`, `step_prm_plus_regret`, `evaluate_prm_plus_epochs`,
//!      `evaluate_blueprint_counter_utility`, `plan_prm_ship_design_and_sales`, `choose_optimal_jit_channel`,
//!      `plan_workshop_and_capex`, `score_comparative_advantage_frontiers`,
//!      `estimate_quadratic_third_frontier_cost`, and `plan_rd_patents_and_vendors`.
//! 3. **Zero-Lua Daily Hot Loop (`scripts/v2/formulas/baked_ai.lua` -> `world.luts().baked_rules`)**:
//!    - `react_corp_game_daily`, `plan_layup_mooring_and_foreclosure_commands`, and
//!      `evaluate_corp_prm_plus_from_world_daily` consume pre-baked `/daily_corp/*` rules and the
//!      `"prm_payoff_5x8"` matrix so `DailyLuaCalls == 0` while 100% of weights/rules hot-reload via `lua-reload`.
//!
//! Hard Engineering Invariants:
//! - 100% pure-integer fixed-point arithmetic (`Milli(i64)` / `i64` / `i128` / `bp`), ZERO `f64`/`f32`.
//! - Deterministic `BTreeMap` / `BTreeSet` ONLY (ZERO `HashMap`/`HashSet`), zero `Uuid::new_v4()`.
//! - Strict `vtruth` isolation: NEVER reads `world.rng_secret`, hidden `true_*` physics/material
//!   constants, or rival Corps' private un-showcased draft blueprints.
//! - Stateless read-only `&WorldV2` evaluation 100% compatible with `daily_pool::daily_par_map`.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::milli::Milli;
use crate::v2::ai::V2AiWeights;
use crate::v2::corp_industry::{self, quote_ship_build_jit};
use crate::v2::military::{compute_frozen_blueprint_specs_for_data, is_warship};
use crate::v2::patent_ecosystem::{frontier_work_required_with_data, TechFrontier, VendorLicenseMode};
use crate::v2::ship_blocks::{
    resolve_ship_macro_state, BlockChassisTier, FitOutKind, HullShellKind, KeelMaterialTier,
    MacroBlockEvaluation, MacroBlockLayout, MacroBlockPlacement,
};
use crate::v2::ship_pitch::{
    compute_program_build_schedule, evaluate_emergent_naval_sustainability, is_ship_titan_chassis,
    ship_capability_score_with_data, PitchKind, PitchStage, SeaTrialOutcome,
};
use crate::v2::types::{
    AccountId, BlueprintV2, ComponentCategory, ComponentDevStage, ControllerKind, CorpDoctrine,
    CorpState, DeliveryLotStatus, DiplomaticState, FirmSector, HullClass, JitProcurementChannel,
    LocationId, MaterialFamily, OwnerId, PolityState, ProcurementStatus, ProductionLineMode,
    RfqSpec, RfqStatus, Seat, SeatCommand, SettlementMode, ShipBuildQuoteV2, WorldV2,
    YardScale,
};
use crate::v2::vic3_economy;
use crate::v2::voyagers::{capital_berth_counts, VoyageCharterStage, VoyagerCommissionClient};

/// Canonical polity identifier for the Void Bio-Swarm crisis faction (`深空噬星虫潮`).
pub const VOID_SWARM_POLITY_ID: &str = "void_swarm";

/// Default Layer-1 discount factor $\alpha = 8\,500\text{ bp} = 0.85$ in `PRM+` positive regret recurrence.
pub const PRM_PLUS_DISCOUNT_BP: i64 = 8_500;

/// Symbiotic vendor equity bounds (`15%..=45%`, strictly avoiding `>= 50%` buyout R&D damping!).
pub const MIN_SYMBIOTIC_VENDOR_EQUITY_BP: u16 = 1_500;
pub const MAX_SYMBIOTIC_VENDOR_EQUITY_BP: u16 = 4_500;

const CORP_PRM_SCRIPT: &str = "ai/corp_prm_and_capex_ai.lua";

#[inline]
fn isqrt_i128(x: i128) -> i128 {
    if x <= 0 {
        0
    } else {
        (x as u128).isqrt() as i128
    }
}

// ============================= 1. Five Non-Transitive LEGO Ship Doctrines =============================

/// Five non-transitive macro-block ship doctrines (`§2.4`, zero globally dominant ship design).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiShipDoctrine {
    SpinalKineticKiter,
    HoneycombPDWall,
    BoardingAssaultCarrier,
    AntiSwarmThermalSweeper,
    ArmedLogisticsArk,
}

impl AiShipDoctrine {
    pub const ALL: [Self; 5] = [
        Self::SpinalKineticKiter,
        Self::HoneycombPDWall,
        Self::BoardingAssaultCarrier,
        Self::AntiSwarmThermalSweeper,
        Self::ArmedLogisticsArk,
    ];

    #[inline]
    pub fn index(self) -> usize {
        match self {
            Self::SpinalKineticKiter => 0,
            Self::HoneycombPDWall => 1,
            Self::BoardingAssaultCarrier => 2,
            Self::AntiSwarmThermalSweeper => 3,
            Self::ArmedLogisticsArk => 4,
        }
    }

    pub fn from_index(idx: usize) -> Self {
        Self::ALL[idx.min(4)]
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::SpinalKineticKiter => "spinal_kinetic_kiter",
            Self::HoneycombPDWall => "honeycomb_pd_wall",
            Self::BoardingAssaultCarrier => "boarding_assault_carrier",
            Self::AntiSwarmThermalSweeper => "anti_swarm_thermal_sweeper",
            Self::ArmedLogisticsArk => "armed_logistics_ark",
        }
    }

    pub fn from_slug(s: &str) -> Option<Self> {
        match s {
            "spinal_kinetic_kiter" => Some(Self::SpinalKineticKiter),
            "honeycomb_pd_wall" => Some(Self::HoneycombPDWall),
            "boarding_assault_carrier" => Some(Self::BoardingAssaultCarrier),
            "anti_swarm_thermal_sweeper" => Some(Self::AntiSwarmThermalSweeper),
            "armed_logistics_ark" => Some(Self::ArmedLogisticsArk),
            _ => None,
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::SpinalKineticKiter => "高速火炬脊柱穿甲舰",
            Self::HoneycombPDWall => "蜂窝重甲近防堡垒舰",
            Self::BoardingAssaultCarrier => "通高机库跳帮夺舰母舰",
            Self::AntiSwarmThermalSweeper => "抗虫高热能近防清场舰",
            Self::ArmedLogisticsArk => "远洋巨舱工业补给母舰",
        }
    }

    pub fn code_tag(self) -> &'static str {
        match self {
            Self::SpinalKineticKiter => "脊柱穿甲",
            Self::HoneycombPDWall => "蜂窝近防",
            Self::BoardingAssaultCarrier => "跳帮母舰",
            Self::AntiSwarmThermalSweeper => "热能清虫",
            Self::ArmedLogisticsArk => "远洋巨舱",
        }
    }

    /// Primary `TechFrontier`s reinforcing this ship doctrine.
    pub fn primary_frontiers(self) -> [TechFrontier; 2] {
        match self {
            Self::SpinalKineticKiter => [
                TechFrontier::MagneticTorchPropulsion,
                TechFrontier::HeavyNavalOrdnance,
            ],
            Self::HoneycombPDWall => [
                TechFrontier::KeelGravityMaterials,
                TechFrontier::HeavyNavalOrdnance,
            ],
            Self::BoardingAssaultCarrier => [
                TechFrontier::ClosedLoopBiosphere,
                TechFrontier::KeelGravityMaterials,
            ],
            Self::AntiSwarmThermalSweeper => [
                TechFrontier::ThermalSuperconductors,
                TechFrontier::HeavyNavalOrdnance,
            ],
            Self::ArmedLogisticsArk => [
                TechFrontier::KeelGravityMaterials,
                TechFrontier::ClosedLoopBiosphere,
            ],
        }
    }
}

fn chassis_slug(chassis: BlockChassisTier) -> &'static str {
    match chassis {
        BlockChassisTier::Small => "small",
        BlockChassisTier::Medium => "medium",
        BlockChassisTier::Capital => "capital",
        BlockChassisTier::Titan => "titan",
    }
}

fn chassis_from_slug(s: &str) -> Option<BlockChassisTier> {
    match s {
        "small" => Some(BlockChassisTier::Small),
        "medium" => Some(BlockChassisTier::Medium),
        "capital" => Some(BlockChassisTier::Capital),
        "titan" => Some(BlockChassisTier::Titan),
        _ => None,
    }
}

fn frontier_from_slug(s: &str) -> Option<TechFrontier> {
    match s {
        "keel_gravity_materials" => Some(TechFrontier::KeelGravityMaterials),
        "magnetic_torch_propulsion" => Some(TechFrontier::MagneticTorchPropulsion),
        "thermal_superconductors" => Some(TechFrontier::ThermalSuperconductors),
        "fire_control_supercomputing" => Some(TechFrontier::FireControlSupercomputing),
        "heavy_naval_ordnance" => Some(TechFrontier::HeavyNavalOrdnance),
        "closed_loop_biosphere" => Some(TechFrontier::ClosedLoopBiosphere),
        "spacetime_fold_and_comms" => Some(TechFrontier::SpaceFoldAndComms),
        _ => None,
    }
}

#[derive(Default)]
struct LayoutCellCounts {
    heavy_guns: i64,
    pd_cells: i64,
    radiator_cells: i64,
    honeycomb_cells: i64,
    hangar_cells: i64,
    marine_cells: i64,
    hospital_cells: i64,
    fire_ctrl_cells: i64,
    cargo_refinery_cells: i64,
    workshop_cells: i64,
}

fn extract_layout_cell_counts(layout: &MacroBlockLayout) -> LayoutCellCounts {
    let mut c = LayoutCellCounts::default();
    for blk in &layout.blocks {
        let area = i64::from(blk.span_rows.max(1)) * i64::from(blk.span_cols.max(1));
        if blk.shell == HullShellKind::HoneycombCellDeck {
            c.honeycomb_cells += area;
        }
        if let Some(fo) = blk.fitout {
            match fo {
                FitOutKind::HeavyTurretOrSpinalMount => c.heavy_guns += area,
                FitOutKind::PointDefenseArray => c.pd_cells += area,
                FitOutKind::ThermalRadiatorWing => c.radiator_cells += area,
                FitOutKind::AssaultShuttleHangar => c.hangar_cells += area,
                FitOutKind::HeavyMarineBarracks => c.marine_cells += area,
                FitOutKind::FieldHospitalBioLab => c.hospital_cells += area,
                FitOutKind::FireControlSupercomputer => c.fire_ctrl_cells += area,
                FitOutKind::BulkCargoRacks
                | FitOutKind::HeavyOreSolarRefinery
                | FitOutKind::StarCommercialPromenade => c.cargo_refinery_cells += area,
                FitOutKind::ShipboardComponentWorkshop | FitOutKind::ShipboardArmsFactory => {
                    c.workshop_cells += area;
                }
                _ => {}
            }
        }
    }
    c
}

fn classify_counts_with_rule_lookup<F: Fn(&str, i64) -> i64>(
    c: &LayoutCellCounts,
    rule_i64: F,
) -> AiShipDoctrine {
    let log_min = rule_i64("logistics_min_cargo_cells", 2);
    if c.cargo_refinery_cells >= log_min && c.cargo_refinery_cells >= c.heavy_guns + c.hangar_cells
    {
        return AiShipDoctrine::ArmedLogisticsArk;
    }
    let car_min_h = rule_i64("carrier_min_hangar_cells", 1);
    let car_min_tot = rule_i64("carrier_min_assault_total_cells", 3);
    if c.hangar_cells >= car_min_h
        && (c.hangar_cells + c.marine_cells + c.hospital_cells >= car_min_tot || c.heavy_guns == 0)
    {
        return AiShipDoctrine::BoardingAssaultCarrier;
    }
    let sw_pd = rule_i64("sweeper_min_pd_cells", 2);
    let sw_rad_full = rule_i64("sweeper_min_radiators_full", 2);
    let sw_rad_light = rule_i64("sweeper_min_radiators_light", 1);
    if c.pd_cells >= sw_pd
        && (c.radiator_cells >= sw_rad_full
            || (c.radiator_cells >= sw_rad_light && c.honeycomb_cells == 0 && c.heavy_guns == 0))
        && (c.workshop_cells >= 1 || c.radiator_cells >= c.honeycomb_cells)
    {
        return AiShipDoctrine::AntiSwarmThermalSweeper;
    }
    let pd_hc_a = rule_i64("pd_wall_min_honeycomb_a", 2);
    if c.honeycomb_cells >= pd_hc_a && c.pd_cells >= c.heavy_guns && c.fire_ctrl_cells == 0 {
        return AiShipDoctrine::HoneycombPDWall;
    }
    let pd_b = rule_i64("pd_wall_min_pd_b", 2);
    let pd_hc_b = rule_i64("pd_wall_min_honeycomb_b", 3);
    if c.pd_cells >= pd_b && c.honeycomb_cells >= pd_hc_b {
        return AiShipDoctrine::HoneycombPDWall;
    }
    AiShipDoctrine::SpinalKineticKiter
}

/// Zero-Lua baked doctrine classifier (`DailyLuaCalls == 0`), reading `/daily_corp/classification_rules/*`
/// synthesized by `scripts/v2/formulas/baked_ai.lua`.
pub(crate) fn classify_layout_doctrine_baked(
    luts: &sc_v2_data::ops::lut::BakedLutBank,
    layout: &MacroBlockLayout,
) -> AiShipDoctrine {
    let c = extract_layout_cell_counts(layout);
    let cls_rules = luts.rule_at("/daily_corp/classification_rules");
    classify_counts_with_rule_lookup(&c, |key, fb| {
        cls_rules
            .and_then(|m| m.get(key))
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(fb)
    })
}

/// Classify a `MacroBlockLayout` via Layer-2 Lua (`corp_prm_and_capex_ai.lua::classify_layout_doctrine`)
/// against `data`.
pub fn classify_layout_doctrine_with_data(
    data: &Arc<sc_v2_data::types::CompiledV2Data>,
    layout: &MacroBlockLayout,
) -> AiShipDoctrine {
    let c = extract_layout_cell_counts(layout);
    let ctx = serde_json::json!({
        "heavy_guns": c.heavy_guns,
        "pd_cells": c.pd_cells,
        "radiator_cells": c.radiator_cells,
        "honeycomb_cells": c.honeycomb_cells,
        "hangar_cells": c.hangar_cells,
        "marine_cells": c.marine_cells,
        "hospital_cells": c.hospital_cells,
        "fire_ctrl_cells": c.fire_ctrl_cells,
        "cargo_refinery_cells": c.cargo_refinery_cells,
        "workshop_cells": c.workshop_cells,
    });
    if let Ok(val) = crate::v2::policy_host::eval_data_lua_policy(
        data,
        CORP_PRM_SCRIPT,
        "classify_layout_doctrine",
        &ctx,
    ) {
        if let Some(doc) = val
            .get("doctrine")
            .and_then(|v| v.as_str())
            .and_then(AiShipDoctrine::from_slug)
        {
            return doc;
        }
    }
    classify_counts_with_rule_lookup(&c, |key, fb| {
        data.i64_at(&format!("/ai/corp_doctrine_templates/classification_rules/{key}"), fb)
    })
}

/// Classify any `MacroBlockLayout` into its closest `AiShipDoctrine` based purely on block topology.
pub fn classify_layout_doctrine(layout: &MacroBlockLayout) -> AiShipDoctrine {
    classify_layout_doctrine_with_data(&sc_v2_data::types::CompiledV2Data::official_base(), layout)
}

// ============================= 2. Observable Threat Telemetry & PRM+ Regret Solver =============================

/// Pure-integer observable enemy fleet & battle telemetry vector (`0..=10_000 bp` per channel).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ObservedThreatVector {
    pub total_observed_threat_power: i64,
    pub heavy_armor_pd_share_bp: i64,
    pub boarding_assault_share_bp: i64,
    pub missile_wolfpack_share_bp: i64,
    pub hollow_megabay_capital_share_bp: i64,
    pub spinal_kinetic_share_bp: i64,
    pub thermal_sweeper_share_bp: i64,
    pub bio_swarm_share_bp: i64,
    pub avg_enemy_accel_milli: i64,
    pub peacetime_logistics_opportunity_bp: i64,
}

const NANO_PER_BP: i128 = 1_000_000_000;
const RAW_SHARE_TO_NANO: i128 = NANO_PER_BP / 10_000;

/// Pure-integer Scale-Invariant Predictive Regret Matching+ (`PRM+`) state over the 5 ship doctrines.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrmPlusRegretState {
    pub r_plus_bp: [i64; 5],
    #[serde(default)]
    pub r_plus_nano: [i128; 5],
    pub latest_payoffs_bp: [i64; 5],
    pub predictive_scores_bp: [i64; 5],
    pub strategy_weights_bp: [i64; 5],
    pub chosen_doctrine: AiShipDoctrine,
    pub epochs_folded: u32,
}

impl Default for PrmPlusRegretState {
    fn default() -> Self {
        Self {
            r_plus_bp: [0; 5],
            r_plus_nano: [0; 5],
            latest_payoffs_bp: [0; 5],
            predictive_scores_bp: [0; 5],
            strategy_weights_bp: [2_000; 5],
            chosen_doctrine: AiShipDoctrine::SpinalKineticKiter,
            epochs_folded: 0,
        }
    }
}

const PRM_PAYOFF_ROW_KEYS: [&str; 5] = [
    "spinal_kinetic_kiter",
    "honeycomb_pd_wall",
    "boarding_assault_carrier",
    "anti_swarm_thermal_sweeper",
    "armed_logistics_ark",
];

const PRM_PAYOFF_COL_KEYS: [&str; 8] = [
    "heavy_armor_pd",
    "hollow_megabay_capital",
    "thermal_sweeper",
    "missile_wolfpack",
    "boarding_assault",
    "bio_swarm",
    "peacetime_logistics",
    "spinal_kinetic",
];

#[inline]
fn threat_shares_col_order(threat: &ObservedThreatVector) -> [i128; 8] {
    [
        threat.heavy_armor_pd_share_bp as i128,
        threat.hollow_megabay_capital_share_bp as i128,
        threat.thermal_sweeper_share_bp as i128,
        threat.missile_wolfpack_share_bp as i128,
        threat.boarding_assault_share_bp as i128,
        threat.bio_swarm_share_bp as i128,
        threat.peacetime_logistics_opportunity_bp as i128,
        threat.spinal_kinetic_share_bp as i128,
    ]
}

fn compute_doctrine_payoffs_nano_from_matrix_map(
    prm_payoff_matrix: &BTreeMap<String, BTreeMap<String, i64>>,
    threat: &ObservedThreatVector,
    own_tech_bonuses_bp: &[i64; 5],
) -> [i128; 5] {
    let shares = threat_shares_col_order(threat);
    let mut out = [0i128; 5];
    for (r, row_key) in PRM_PAYOFF_ROW_KEYS.iter().enumerate() {
        let mut raw = 0i128;
        if let Some(row) = prm_payoff_matrix.get(*row_key) {
            for (c, col_key) in PRM_PAYOFF_COL_KEYS.iter().enumerate() {
                let w = row.get(*col_key).copied().unwrap_or(0) as i128;
                raw += shares[c] * w;
            }
        }
        out[r] = raw * RAW_SHARE_TO_NANO + (own_tech_bonuses_bp[r] as i128) * NANO_PER_BP;
    }
    out
}

/// Fast zero-Lua (`~15 ns`) high-precision (`i128` nano-bp) counterfactual payoffs for the 5 ship
/// doctrines using the Lua-baked `BakedMatrix2D` (`"prm_payoff_5x8"`) from `world.luts()`.
pub fn compute_doctrine_payoffs_nano_with_luts(
    luts: &sc_v2_data::ops::lut::BakedLutBank,
    threat: &ObservedThreatVector,
    own_tech_bonuses_bp: &[i64; 5],
) -> [i128; 5] {
    if let Some(mat) = luts.matrices.get("prm_payoff_5x8") {
        if mat.rows == 5 && mat.cols == 8 && mat.values.len() == 40 {
            let shares = threat_shares_col_order(threat);
            let mut out = [0i128; 5];
            for r in 0..5 {
                let base = r * 8;
                let mut raw = 0i128;
                for c in 0..8 {
                    raw += shares[c] * (mat.values[base + c] as i128);
                }
                out[r] = raw * RAW_SHARE_TO_NANO + (own_tech_bonuses_bp[r] as i128) * NANO_PER_BP;
            }
            return out;
        }
    }
    compute_doctrine_payoffs_nano_from_matrix_map(
        &sc_v2_data::types::CompiledV2Data::official_base_static()
            .prm_and_pricing
            .prm_payoff_matrix,
        threat,
        own_tech_bonuses_bp,
    )
}

/// Fast zero-Lua (`~15 ns`) counterfactual payoff $u(d, E_c)$ (`i64` basis points) backed by `luts`.
pub fn compute_doctrine_payoffs_bp_with_luts(
    luts: &sc_v2_data::ops::lut::BakedLutBank,
    threat: &ObservedThreatVector,
    own_tech_bonuses_bp: &[i64; 5],
) -> [i64; 5] {
    let nano = compute_doctrine_payoffs_nano_with_luts(luts, threat, own_tech_bonuses_bp);
    let mut out = [0i64; 5];
    for d in 0..5 {
        out[d] = (nano[d] / NANO_PER_BP) as i64;
    }
    out
}

/// High-precision (`i128` nano-bp) counterfactual payoffs evaluated via Layer-2 Lua
/// (`scripts/v2/ai/sovereign_and_corp_ai.lua::compute_prm_doctrine_payoffs`).
pub fn compute_doctrine_payoffs_nano_with_data(
    data: &Arc<sc_v2_data::types::CompiledV2Data>,
    threat: &ObservedThreatVector,
    own_tech_bonuses_bp: &[i64; 5],
) -> [i128; 5] {
    let ctx = serde_json::json!({
        "heavy_armor_pd_share_bp": threat.heavy_armor_pd_share_bp,
        "boarding_assault_share_bp": threat.boarding_assault_share_bp,
        "missile_wolfpack_share_bp": threat.missile_wolfpack_share_bp,
        "hollow_megabay_capital_share_bp": threat.hollow_megabay_capital_share_bp,
        "spinal_kinetic_share_bp": threat.spinal_kinetic_share_bp,
        "thermal_sweeper_share_bp": threat.thermal_sweeper_share_bp,
        "bio_swarm_share_bp": threat.bio_swarm_share_bp,
        "peacetime_logistics_opportunity_bp": threat.peacetime_logistics_opportunity_bp,
        "own_tech_bonuses_bp": own_tech_bonuses_bp,
    });
    if let Ok(val) = crate::v2::policy_host::eval_data_lua_policy(
        data,
        "ai/sovereign_and_corp_ai.lua",
        "compute_prm_doctrine_payoffs",
        &ctx,
    ) {
        if let Some(arr) = val.get("raw_scores").and_then(|v| v.as_array()) {
            if arr.len() == 5 {
                let mut out = [0i128; 5];
                let mut all_ok = true;
                for d in 0..5 {
                    if let Some(raw) = arr[d].as_i64() {
                        out[d] = (raw as i128) * RAW_SHARE_TO_NANO
                            + (own_tech_bonuses_bp[d] as i128) * NANO_PER_BP;
                    } else {
                        all_ok = false;
                        break;
                    }
                }
                if all_ok {
                    return out;
                }
            }
        }
    }
    compute_doctrine_payoffs_nano_from_matrix_map(
        &data.prm_and_pricing.prm_payoff_matrix,
        threat,
        own_tech_bonuses_bp,
    )
}

/// Counterfactual payoff $u(d, E_c)$ (`i64` basis points) evaluated via Layer-2 Lua against `data`.
pub fn compute_doctrine_payoffs_bp_with_data(
    data: &Arc<sc_v2_data::types::CompiledV2Data>,
    threat: &ObservedThreatVector,
    own_tech_bonuses_bp: &[i64; 5],
) -> [i64; 5] {
    let nano = compute_doctrine_payoffs_nano_with_data(data, threat, own_tech_bonuses_bp);
    let mut out = [0i64; 5];
    for d in 0..5 {
        out[d] = (nano[d] / NANO_PER_BP) as i64;
    }
    out
}

pub fn compute_doctrine_payoffs_bp(
    threat: &ObservedThreatVector,
    own_tech_bonuses_bp: &[i64; 5],
) -> [i64; 5] {
    compute_doctrine_payoffs_bp_with_data(
        &sc_v2_data::types::CompiledV2Data::official_base(),
        threat,
        own_tech_bonuses_bp,
    )
}

/// Monthly Layer-2 Lua RFQ dynamic bid margin evaluator (`ai/sovereign_and_corp_ai.lua::evaluate_rfq_bid_margin`).
pub fn evaluate_corp_rfq_bid_margin_monthly_lua(
    world: &WorldV2,
    is_monopoly_hull: bool,
    at_war: bool,
    low_cash: bool,
) -> i64 {
    let ctx = serde_json::json!({
        "corp_rfq_markup_bp": world.data().ai_weights.corp_rfq_markup_bp,
        "is_monopoly_hull": is_monopoly_hull,
        "at_war": at_war,
        "low_cash": low_cash,
    });
    if let Ok(val) = crate::v2::policy_host::eval_world_lua_policy(
        world,
        "ai/sovereign_and_corp_ai.lua",
        "evaluate_rfq_bid_margin",
        &ctx,
    ) {
        if let Some(margin_bp) = val.get("margin_bp").and_then(|v| v.as_i64()) {
            return margin_bp;
        }
    }
    let cfg = &world.data().prm_and_pricing.rfq_pricing;
    let mut margin = cfg.base_margin_bp;
    if is_monopoly_hull {
        margin += cfg.monopoly_bonus_bp;
    }
    if at_war {
        margin += cfg.wartime_bonus_bp;
    }
    if low_cash {
        margin += cfg.low_cash_discount_bp;
    }
    margin.clamp(cfg.min_margin_bp, cfg.max_margin_bp)
}

fn parse_i64_array5(v: Option<&serde_json::Value>) -> Option<[i64; 5]> {
    let arr = v?.as_array()?;
    if arr.len() != 5 {
        return None;
    }
    let mut out = [0i64; 5];
    for i in 0..5 {
        out[i] = arr[i].as_i64()?;
    }
    Some(out)
}

fn parse_prm_state_from_lua(val: &serde_json::Value) -> Option<PrmPlusRegretState> {
    let r_nano_i64 = parse_i64_array5(val.get("r_plus_nano"))?;
    let r_plus_bp = parse_i64_array5(val.get("r_plus_bp"))?;
    let latest_payoffs_bp = parse_i64_array5(val.get("latest_payoffs_bp"))?;
    let predictive_scores_bp = parse_i64_array5(val.get("predictive_scores_bp"))?;
    let strategy_weights_bp = parse_i64_array5(val.get("strategy_weights_bp"))?;
    let chosen_doctrine = val
        .get("chosen_doctrine")
        .and_then(|v| v.as_str())
        .and_then(AiShipDoctrine::from_slug)
        .or_else(|| {
            val.get("chosen_doctrine_index")
                .and_then(|v| v.as_u64())
                .map(|i| AiShipDoctrine::from_index(i as usize))
        })?;
    let epochs_folded = val
        .get("epochs_folded")
        .and_then(|v| v.as_u64())
        .unwrap_or(1) as u32;
    Some(PrmPlusRegretState {
        r_plus_bp,
        r_plus_nano: [
            r_nano_i64[0] as i128,
            r_nano_i64[1] as i128,
            r_nano_i64[2] as i128,
            r_nano_i64[3] as i128,
            r_nano_i64[4] as i128,
        ],
        latest_payoffs_bp,
        predictive_scores_bp,
        strategy_weights_bp,
        chosen_doctrine,
        epochs_folded,
    })
}

impl PrmPlusRegretState {
    fn regret_matching_weights_from_i128(scores: &[i128; 5], uniform_w: i64) -> [i64; 5] {
        let pos_sum: i128 = scores.iter().map(|&x| x.max(0)).sum();
        if pos_sum <= 0 {
            return [uniform_w; 5];
        }
        let mut w = [0i64; 5];
        let mut acc = 0i64;
        let mut max_idx = 0usize;
        for d in 0..5 {
            if scores[d] > scores[max_idx] {
                max_idx = d;
            }
            let share = ((scores[d].max(0) * 10_000) / pos_sum) as i64;
            w[d] = share;
            acc += share;
        }
        w[max_idx] += (10_000 - acc).max(0);
        w
    }

    pub fn regret_matching_weights_bp(scores: &[i64; 5]) -> [i64; 5] {
        let wide = [
            scores[0] as i128,
            scores[1] as i128,
            scores[2] as i128,
            scores[3] as i128,
            scores[4] as i128,
        ];
        Self::regret_matching_weights_from_i128(&wide, 2_000)
    }

    fn apply_payoffs_nano_with_cfg(
        &mut self,
        payoffs_nano: [i128; 5],
        played_weights_opt: Option<&[i64; 5]>,
        discount_bp: i64,
        uniform_w: i64,
    ) {
        let u_played_nano: i128 = match played_weights_opt {
            Some(pw) => {
                let pw_sum: i128 = pw.iter().map(|&x| x.max(0) as i128).sum();
                if pw_sum > 0 {
                    (0..5)
                        .map(|d| (pw[d].max(0) as i128) * payoffs_nano[d])
                        .sum::<i128>()
                        / pw_sum
                } else {
                    payoffs_nano.iter().sum::<i128>() / 5
                }
            }
            None => {
                let r_sum: i128 = self.r_plus_nano.iter().map(|&x| x.max(0)).sum();
                if r_sum > 0 {
                    (0..5)
                        .map(|d| self.r_plus_nano[d].max(0) * payoffs_nano[d])
                        .sum::<i128>()
                        / r_sum
                } else {
                    payoffs_nano.iter().sum::<i128>() / 5
                }
            }
        };

        let mut payoffs_bp = [0i64; 5];
        let mut pred_nano = [0i128; 5];
        let mut pred_scores = [0i64; 5];
        for d in 0..5 {
            let inst_regret_nano = payoffs_nano[d] - u_played_nano;
            let discounted_nano = (self.r_plus_nano[d] * (discount_bp as i128)) / 10_000;
            self.r_plus_nano[d] = (discounted_nano + inst_regret_nano).max(0);
            pred_nano[d] = (self.r_plus_nano[d] + inst_regret_nano).max(0);

            payoffs_bp[d] = (payoffs_nano[d] / NANO_PER_BP) as i64;
            self.r_plus_bp[d] = (self.r_plus_nano[d] / NANO_PER_BP) as i64;
            pred_scores[d] = (pred_nano[d] / NANO_PER_BP) as i64;
        }

        self.latest_payoffs_bp = payoffs_bp;
        self.predictive_scores_bp = pred_scores;
        self.strategy_weights_bp = Self::regret_matching_weights_from_i128(&pred_nano, uniform_w);
        self.epochs_folded = self.epochs_folded.saturating_add(1);

        let mut best_d = 0usize;
        for d in 1..5 {
            let better = pred_nano[d] > pred_nano[best_d]
                || (pred_nano[d] == pred_nano[best_d] && payoffs_nano[d] > payoffs_nano[best_d]);
            if better {
                best_d = d;
            }
        }
        self.chosen_doctrine = AiShipDoctrine::from_index(best_d);
    }

    /// Execute one pure-integer `PRM+` discounted positive regret update step via Layer-2 Lua
    /// (`corp_prm_and_capex_ai.lua::step_prm_plus_regret`).
    pub fn step_regret_update(
        &mut self,
        threat: &ObservedThreatVector,
        played_weights_opt: Option<&[i64; 5]>,
        own_tech_bonuses_bp: &[i64; 5],
    ) {
        self.step_regret_update_with_data(
            &sc_v2_data::types::CompiledV2Data::official_base(),
            threat,
            played_weights_opt,
            own_tech_bonuses_bp,
        );
    }

    /// Zero-Lua daily `PRM+` update step backed by `luts` (`baked_ai.lua` + `"prm_payoff_5x8"`).
    pub fn step_regret_update_with_luts(
        &mut self,
        luts: &sc_v2_data::ops::lut::BakedLutBank,
        threat: &ObservedThreatVector,
        played_weights_opt: Option<&[i64; 5]>,
        own_tech_bonuses_bp: &[i64; 5],
    ) {
        let payoffs_nano =
            compute_doctrine_payoffs_nano_with_luts(luts, threat, own_tech_bonuses_bp);
        let discount_bp = luts.rule_i64("/daily_corp/prm_discount_bp", PRM_PLUS_DISCOUNT_BP);
        let uniform_w = luts.rule_i64("/daily_corp/prm_uniform_weight_bp", 2_000);
        self.apply_payoffs_nano_with_cfg(payoffs_nano, played_weights_opt, discount_bp, uniform_w);
    }

    /// Execute one pure-integer `PRM+` discounted positive regret update step directly via
    /// `corp_prm_and_capex_ai.lua::step_prm_plus_regret` against `data`.
    pub fn step_regret_update_with_data(
        &mut self,
        data: &Arc<sc_v2_data::types::CompiledV2Data>,
        threat: &ObservedThreatVector,
        played_weights_opt: Option<&[i64; 5]>,
        own_tech_bonuses_bp: &[i64; 5],
    ) {
        let payoffs_nano =
            compute_doctrine_payoffs_nano_with_data(data, threat, own_tech_bonuses_bp);
        let safe_i64 = (i64::MAX as i128) / 10_000;
        if self.r_plus_nano.iter().all(|&x| x.abs() <= safe_i64)
            && payoffs_nano.iter().all(|&x| x.abs() <= safe_i64)
        {
            let ctx = serde_json::json!({
                "r_plus_nano": [
                    self.r_plus_nano[0] as i64,
                    self.r_plus_nano[1] as i64,
                    self.r_plus_nano[2] as i64,
                    self.r_plus_nano[3] as i64,
                    self.r_plus_nano[4] as i64,
                ],
                "epochs_folded": self.epochs_folded,
                "payoffs_nano": [
                    payoffs_nano[0] as i64,
                    payoffs_nano[1] as i64,
                    payoffs_nano[2] as i64,
                    payoffs_nano[3] as i64,
                    payoffs_nano[4] as i64,
                ],
                "played_weights_bp": played_weights_opt,
            });
            if let Ok(val) = crate::v2::policy_host::eval_data_lua_policy(
                data,
                CORP_PRM_SCRIPT,
                "step_prm_plus_regret",
                &ctx,
            ) {
                if let Some(next_st) = parse_prm_state_from_lua(&val) {
                    *self = next_st;
                    return;
                }
            }
        }
        let discount_bp =
            data.i64_at("/ai/prm_and_pricing/prm_regret_config/discount_bp", PRM_PLUS_DISCOUNT_BP);
        let uniform_w =
            data.i64_at("/ai/prm_and_pricing/prm_regret_config/uniform_weight_bp", 2_000);
        self.apply_payoffs_nano_with_cfg(payoffs_nano, played_weights_opt, discount_bp, uniform_w);
    }
}

fn component_matches_doctrine(
    d: AiShipDoctrine,
    category: ComponentCategory,
    subtype: &str,
) -> bool {
    matches!(
        (d, category, subtype),
        (
            AiShipDoctrine::SpinalKineticKiter,
            ComponentCategory::Thruster | ComponentCategory::Weapon | ComponentCategory::Control,
            "plasma_pinch" | "railgun" | "railgun_turret" | "quantum_ai_cic" | "ew_firecontrol",
        ) | (
            AiShipDoctrine::HoneycombPDWall,
            ComponentCategory::HullShell | ComponentCategory::Weapon,
            "composite_ceramic" | "reactive_armor" | "point_defense",
        ) | (
            AiShipDoctrine::BoardingAssaultCarrier,
            ComponentCategory::Cabin,
            "crew_habitat" | "damage_control",
        ) | (
            AiShipDoctrine::AntiSwarmThermalSweeper,
            ComponentCategory::Radiator | ComponentCategory::Weapon,
            "droplet_fin" | "droplet_radiator" | "laser" | "point_defense",
        ) | (
            AiShipDoctrine::ArmedLogisticsArk,
            ComponentCategory::Cabin | ComponentCategory::HullShell,
            "cargo_bay" | "mining_rig" | "nanoweave_frame",
        )
    )
}

fn extract_corp_doctrine_tech_facts(world: &WorldV2, corp: &CorpState) -> [(i64, i64, [i64; 2], i64); 5] {
    let mut facts = [(1i64, 1i64, [10_000i64; 2], 0i64); 5];
    for d in AiShipDoctrine::ALL {
        let [f1, f2] = d.primary_frontiers();
        let g1 = world
            .contracts
            .patent_ecosystem
            .effective_corp_frontier_gen_with_data(&corp.id, f1, world.data()) as i64;
        let g2 = world
            .contracts
            .patent_ecosystem
            .effective_corp_frontier_gen_with_data(&corp.id, f2, world.data()) as i64;
        let mut ys = [10_000i64; 2];
        for (k, f) in [f1, f2].into_iter().enumerate() {
            let dom_id = crate::v2::corp_science::cosmic_domain_for_frontier(f);
            if let Some(ds) = corp.science.domain_states.get(dom_id) {
                ys[k] = ds
                    .pool
                    .all_observations()
                    .into_iter()
                    .filter(|o| o.failure_code == 0)
                    .map(|o| o.y_bp)
                    .max()
                    .unwrap_or(10_000);
            }
        }
        let mut cert_cnt = 0i64;
        for comp in corp.science.components.values() {
            if !comp.is_baseline_gen0
                && comp.stage == ComponentDevStage::Certified
                && component_matches_doctrine(d, comp.category, comp.subtype.as_str())
            {
                cert_cnt += 1;
            }
        }
        facts[d.index()] = (g1, g2, ys, cert_cnt);
    }
    facts
}

fn eval_tech_bonuses_from_rules<F: Fn(&str, i64) -> i64>(
    facts: &[(i64, i64, [i64; 2], i64); 5],
    rule_i64: F,
) -> [i64; 5] {
    let per_gen = rule_i64("tech_per_gen_bp", 135);
    let f_cap = rule_i64("tech_frontier_cap_bp", 1_050);
    let y_floor = rule_i64("tech_empirical_y_floor_bp", 10_600);
    let y_div = rule_i64("tech_empirical_y_div", 8).max(1);
    let dom_cap = rule_i64("tech_empirical_per_domain_cap_bp", 300);
    let emp_cap = rule_i64("tech_empirical_total_cap_bp", 550);
    let cert_w = rule_i64("tech_cert_comp_bonus_bp", 85);
    let cert_cap = rule_i64("tech_cert_comp_cap_bp", 300);
    let sc_num = rule_i64("tech_total_scale_num", 145);
    let sc_den = rule_i64("tech_total_scale_den", 100).max(1);
    let tot_cap = rule_i64("tech_total_cap_bp", 2_600);

    let mut out = [0i64; 5];
    for i in 0..5 {
        let (g1, g2, ys, cert_cnt) = facts[i];
        let f_bonus = ((g1.saturating_sub(1) + g2.saturating_sub(1)) * per_gen).min(f_cap);
        let mut emp = 0i64;
        for y in ys {
            if y > y_floor {
                emp += ((y - y_floor) / y_div).min(dom_cap);
            }
        }
        emp = emp.min(emp_cap);
        let cert_bonus = (cert_cnt * cert_w).min(cert_cap);
        out[i] = (((f_bonus + emp + cert_bonus) * sc_num) / sc_den).clamp(0, tot_cap);
    }
    out
}

fn compute_corp_own_doctrine_tech_bonuses_bp_daily(world: &WorldV2, corp: &CorpState) -> [i64; 5] {
    let facts = extract_corp_doctrine_tech_facts(world, corp);
    let luts = world.luts();
    eval_tech_bonuses_from_rules(&facts, |k, fb| {
        luts.rule_i64(&format!("/daily_corp/{k}"), fb)
    })
}

/// Compute `corp`'s own certified component, effective frontier & empirical cosmos bonus per doctrine
/// via Layer-2 Lua (`corp_prm_and_capex_ai.lua::compute_own_doctrine_tech_bonuses`).
pub fn compute_corp_own_doctrine_tech_bonuses_bp(world: &WorldV2, corp: &CorpState) -> [i64; 5] {
    let facts = extract_corp_doctrine_tech_facts(world, corp);
    let mut doc_items = Vec::with_capacity(5);
    for (g1, g2, ys, cert_cnt) in &facts {
        doc_items.push(serde_json::json!({
            "g1": g1,
            "g2": g2,
            "best_ok_ys": ys,
            "matching_certified_components": cert_cnt,
        }));
    }
    let ctx = serde_json::json!({ "doctrines": doc_items });
    if let Ok(val) = crate::v2::policy_host::eval_world_lua_policy(
        world,
        CORP_PRM_SCRIPT,
        "compute_own_doctrine_tech_bonuses",
        &ctx,
    ) {
        if let Some(arr) = parse_i64_array5(val.get("bonuses_bp")) {
            return arr;
        }
    }
    let data = world.data();
    eval_tech_bonuses_from_rules(&facts, |k, fb| {
        data.i64_at(&format!("/ai/prm_and_pricing/prm_regret_config/{k}"), fb)
    })
}

fn compute_corp_deployed_doctrine_mix_bp_impl(
    world: &WorldV2,
    corp: &CorpState,
    daily_baked: bool,
) -> [i64; 5] {
    let mut raw = [0i64; 5];
    let host_owner = OwnerId::Polity(corp.host_polity_id.clone());
    let data_arc = world.data_arc();
    let luts = world.luts();

    let classify = |layout: &MacroBlockLayout| -> AiShipDoctrine {
        if daily_baked {
            classify_layout_doctrine_baked(luts, layout)
        } else {
            classify_layout_doctrine_with_data(&data_arc, layout)
        }
    };

    for bp in corp.blueprints.values() {
        if !bp.specs.valid || !is_warship(bp.hull_class) {
            continue;
        }
        let doc = if let Some(ref layout) = bp.block_layout {
            classify(layout)
        } else if bp.specs.missile_firepower_milli > bp.specs.kinetic_firepower_milli {
            AiShipDoctrine::HoneycombPDWall
        } else {
            AiShipDoctrine::SpinalKineticKiter
        };
        let weight = 1 + (bp.built_count.min(10) as i64) * 2;
        raw[doc.index()] += weight;
    }

    for sh in world.assets.ships.values() {
        if sh.hp_milli > 0 && sh.owner == host_owner && is_warship(sh.specs.hull_class) {
            if let Some(layout) = world.assets.ship_block_layouts.get(&sh.id) {
                let doc = classify(layout);
                raw[doc.index()] += sh.specs.hull_class.command_size_with_data(world.data()).max(1) as i64;
            }
        }
    }

    let total: i64 = raw.iter().sum();
    if total <= 0 {
        let uw = luts.rule_i64("/daily_corp/prm_uniform_weight_bp", 2_000);
        return [uw; 5];
    }
    let mut out = [0i64; 5];
    let mut acc = 0i64;
    let mut max_i = 0usize;
    for i in 0..5 {
        if raw[i] > raw[max_i] {
            max_i = i;
        }
        out[i] = ((raw[i] as i128 * 10_000) / (total as i128)) as i64;
        acc += out[i];
    }
    out[max_i] += (10_000 - acc).max(0);
    out
}

/// Compute `corp`'s currently deployed blueprint / active ship doctrine portfolio (`sum == 10_000 bp`).
pub fn compute_corp_deployed_doctrine_mix_bp(world: &WorldV2, corp: &CorpState) -> [i64; 5] {
    compute_corp_deployed_doctrine_mix_bp_impl(world, corp, false)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum ShipThreatSig {
    Swarm {
        is_swarm: bool,
        is_active_enemy: bool,
        accel_milli: i64,
    },
    Layout {
        is_swarm: bool,
        is_active_enemy: bool,
        accel_milli: i64,
        open_bays: i64,
        honeycomb_bays: i64,
        hangars: i64,
        marines: i64,
        pd_bays: i64,
        radiators: i64,
        heavy_guns: i64,
        cargo_ind: i64,
        total_cells: i64,
        is_med_or_larger: bool,
    },
    Spec {
        is_swarm: bool,
        is_active_enemy: bool,
        accel_milli: i64,
        fp_tot: i64,
        kinetic_fp: i64,
        thermal_fp: i64,
        missile_fp: i64,
        is_assault_carrier_doc: bool,
        cargo_cap_milli: i64,
        is_capital: bool,
        is_small_screen: bool,
        pd_intercept_milli: i64,
        damage_control_bp: u32,
        evasion_bp: u32,
        thermal_resist_bp: u32,
        kinetic_resist_bp: u32,
        armor_milli: i64,
        penetration_milli: i64,
    },
}

fn emit_ship_threat_json(sig: &ShipThreatSig, command_size: i64) -> serde_json::Value {
    match *sig {
        ShipThreatSig::Swarm {
            is_swarm,
            is_active_enemy,
            accel_milli,
        } => serde_json::json!({
            "is_swarm": is_swarm,
            "is_active_enemy": is_active_enemy,
            "command_size": command_size,
            "accel_milli": accel_milli,
            "is_swarm_signature": true,
        }),
        ShipThreatSig::Layout {
            is_swarm,
            is_active_enemy,
            accel_milli,
            open_bays,
            honeycomb_bays,
            hangars,
            marines,
            pd_bays,
            radiators,
            heavy_guns,
            cargo_ind,
            total_cells,
            is_med_or_larger,
        } => serde_json::json!({
            "is_swarm": is_swarm,
            "is_active_enemy": is_active_enemy,
            "command_size": command_size,
            "accel_milli": accel_milli,
            "is_swarm_signature": false,
            "has_layout": true,
            "open_bays": open_bays,
            "honeycomb_bays": honeycomb_bays,
            "hangars": hangars,
            "marines": marines,
            "pd_bays": pd_bays,
            "radiators": radiators,
            "heavy_guns": heavy_guns,
            "cargo_ind": cargo_ind,
            "total_cells": total_cells,
            "is_med_or_larger": is_med_or_larger,
        }),
        ShipThreatSig::Spec {
            is_swarm,
            is_active_enemy,
            accel_milli,
            fp_tot,
            kinetic_fp,
            thermal_fp,
            missile_fp,
            is_assault_carrier_doc,
            cargo_cap_milli,
            is_capital,
            is_small_screen,
            pd_intercept_milli,
            damage_control_bp,
            evasion_bp,
            thermal_resist_bp,
            kinetic_resist_bp,
            armor_milli,
            penetration_milli,
        } => serde_json::json!({
            "is_swarm": is_swarm,
            "is_active_enemy": is_active_enemy,
            "command_size": command_size,
            "accel_milli": accel_milli,
            "is_swarm_signature": false,
            "has_layout": false,
            "fp_tot": fp_tot,
            "kinetic_fp": kinetic_fp,
            "thermal_fp": thermal_fp,
            "missile_fp": missile_fp,
            "is_assault_carrier_doc": is_assault_carrier_doc,
            "cargo_cap_milli": cargo_cap_milli,
            "is_capital": is_capital,
            "is_small_screen": is_small_screen,
            "pd_intercept_milli": pd_intercept_milli,
            "damage_control_bp": damage_control_bp,
            "evasion_bp": evasion_bp,
            "thermal_resist_bp": thermal_resist_bp,
            "kinetic_resist_bp": kinetic_resist_bp,
            "armor_milli": armor_milli,
            "penetration_milli": penetration_milli,
        }),
    }
}

fn build_observable_threat_facts_json(world: &WorldV2, corp: &CorpState) -> serde_json::Value {
    build_observable_threat_facts_json_impl(world, corp, true)
}

fn build_observable_threat_facts_json_impl(
    world: &WorldV2,
    corp: &CorpState,
    aggregate: bool,
) -> serde_json::Value {
    let mut clients = BTreeSet::new();
    clients.insert(corp.host_polity_id.clone());
    let mut active_enemies = BTreeSet::new();

    if let Some(host_pol) = world.polities.get(&corp.host_polity_id) {
        for (other_pid, dip) in &host_pol.diplomacy {
            match dip {
                DiplomaticState::TradePact => {
                    clients.insert(other_pid.clone());
                }
                DiplomaticState::War { .. } => {
                    active_enemies.insert(other_pid.clone());
                }
                _ => {}
            }
        }
    }
    if world.charter.arms_export {
        let pact_ids: Vec<String> = clients.iter().cloned().collect();
        for pid in pact_ids {
            if let Some(pol) = world.polities.get(&pid) {
                for (other_pid, dip) in &pol.diplomacy {
                    if !clients.contains(other_pid) && matches!(dip, DiplomaticState::War { .. }) {
                        active_enemies.insert(other_pid.clone());
                    }
                }
            }
        }
    }

    let swarm_purged =
        world.governance.void_swarm.stage == crate::v2::void_swarm::VoidSwarmStage::Purged;
    let swarm_alive = !swarm_purged
        && (world
            .polities
            .get(VOID_SWARM_POLITY_ID)
            .is_some_and(|p| !p.defeated)
            || world
                .assets
                .ships
                .values()
                .any(|s| s.hp_milli > 0 && s.owner == OwnerId::Polity(VOID_SWARM_POLITY_ID.into())));
    if swarm_alive {
        active_enemies.insert(VOID_SWARM_POLITY_ID.to_string());
    }

    let mut visible_systems = BTreeSet::new();
    for sys in world.galaxy.systems.values() {
        if sys
            .owner_polity
            .as_ref()
            .is_some_and(|op| clients.contains(op))
            || clients.iter().any(|cp| sys.surveyed_by.contains(cp))
        {
            visible_systems.insert(sys.id.clone());
            for nb in &sys.neighbors {
                visible_systems.insert(nb.clone());
            }
        }
    }

    let mut visible_ships = Vec::new();
    let mut ship_sig_cmd_sizes: BTreeMap<ShipThreatSig, i64> = BTreeMap::new();
    for ship in world.assets.ships.values() {
        if ship.hp_milli <= 0 {
            continue;
        }
        let OwnerId::Polity(ref ship_pid) = ship.owner else {
            continue;
        };
        if clients.contains(ship_pid) {
            continue;
        }
        let in_visible_sys = match &ship.location {
            LocationId::System(sid) | LocationId::Depot(sid) => visible_systems.contains(sid),
            _ => false,
        };
        let is_active_enemy = active_enemies.contains(ship_pid) || ship_pid == VOID_SWARM_POLITY_ID;
        if !is_active_enemy && !in_visible_sys {
            continue;
        }
        if !is_warship(ship.specs.hull_class) && ship.specs.cargo_cap_milli <= 0 {
            continue;
        }
        let is_swarm = ship_pid == VOID_SWARM_POLITY_ID;
        let is_swarm_sig = is_swarm
            || ship.name.contains("噬星")
            || ship.name.contains("战虫")
            || ship.name.contains("母巢");
        let cmd_size = i64::from(
            ship.specs
                .hull_class
                .command_size_with_data(world.data())
                .max(1),
        );
        let accel_milli = ship.specs.accel_milli.max(500);

        let sig = if is_swarm_sig {
            ShipThreatSig::Swarm {
                is_swarm,
                is_active_enemy,
                accel_milli,
            }
        } else if let Some(layout) = world.assets.ship_block_layouts.get(&ship.id) {
            let mut open_bays = 0i64;
            let mut honeycomb_bays = 0i64;
            let mut hangars = 0i64;
            let mut marines = 0i64;
            let mut pd_bays = 0i64;
            let mut radiators = 0i64;
            let mut heavy_guns = 0i64;
            let mut cargo_ind = 0i64;
            let total_cells = i64::from(layout.chassis.cell_count_with_data(world.data()).max(1));
            for blk in &layout.blocks {
                let area = i64::from(blk.span_rows.max(1)) * i64::from(blk.span_cols.max(1));
                match blk.shell {
                    HullShellKind::OpenMegaBay => open_bays += area,
                    HullShellKind::HoneycombCellDeck => honeycomb_bays += area,
                    _ => {}
                }
                if let Some(fo) = blk.fitout {
                    match fo {
                        FitOutKind::AssaultShuttleHangar => hangars += area,
                        FitOutKind::HeavyMarineBarracks => marines += area,
                        FitOutKind::PointDefenseArray => pd_bays += area,
                        FitOutKind::ThermalRadiatorWing => radiators += area,
                        FitOutKind::HeavyTurretOrSpinalMount => heavy_guns += area,
                        FitOutKind::BulkCargoRacks
                        | FitOutKind::StarCommercialPromenade
                        | FitOutKind::HeavyOreSolarRefinery
                        | FitOutKind::ShipboardArmsFactory
                        | FitOutKind::ShipboardComponentWorkshop => cargo_ind += area,
                        _ => {}
                    }
                }
            }
            ShipThreatSig::Layout {
                is_swarm,
                is_active_enemy,
                accel_milli,
                open_bays,
                honeycomb_bays,
                hangars,
                marines,
                pd_bays,
                radiators,
                heavy_guns,
                cargo_ind,
                total_cells,
                is_med_or_larger: matches!(
                    layout.chassis,
                    BlockChassisTier::Medium | BlockChassisTier::Capital | BlockChassisTier::Titan
                ),
            }
        } else {
            let sp = &ship.specs;
            let fp_tot = (sp.kinetic_firepower_milli.max(0)
                + sp.thermal_firepower_milli.max(0)
                + sp.missile_firepower_milli.max(0))
            .max(sp.firepower_milli.max(1));
            ShipThreatSig::Spec {
                is_swarm,
                is_active_enemy,
                accel_milli,
                fp_tot,
                kinetic_fp: sp.kinetic_firepower_milli,
                thermal_fp: sp.thermal_firepower_milli,
                missile_fp: sp.missile_firepower_milli,
                is_assault_carrier_doc: sp.weapon_doctrine == "assault_carrier",
                cargo_cap_milli: sp.cargo_cap_milli,
                is_capital: sp.hull_class.is_capital(),
                is_small_screen: sp.hull_class.is_small_screen(),
                pd_intercept_milli: sp.pd_intercept_milli,
                damage_control_bp: sp.damage_control_bp,
                evasion_bp: sp.evasion_bp,
                thermal_resist_bp: sp.thermal_resist_bp,
                kinetic_resist_bp: sp.kinetic_resist_bp,
                armor_milli: sp.armor_milli,
                penetration_milli: sp.penetration_milli,
            }
        };

        if aggregate {
            let entry = ship_sig_cmd_sizes.entry(sig).or_insert(0);
            *entry = entry.saturating_add(cmd_size);
        } else {
            visible_ships.push(emit_ship_threat_json(&sig, cmd_size));
        }
    }
    if aggregate {
        visible_ships.reserve(ship_sig_cmd_sizes.len());
        for (sig, cmd_size) in &ship_sig_cmd_sizes {
            visible_ships.push(emit_ship_threat_json(sig, *cmd_size));
        }
    }

    let mut active_boarding_marines = Vec::new();
    for camp in world.assets.active_boardings.values() {
        if clients.contains(&camp.defender_polity) {
            active_boarding_marines.push(i64::from(camp.initial_attacker_marines));
        }
    }

    let mut battle_reports = Vec::new();
    if aggregate {
        let data = world.data();
        let recent_days = data.i64_at(
            "/ai/corp_doctrine_templates/threat_telemetry/recent_report_days",
            90,
        );
        let mid_days = data.i64_at(
            "/ai/corp_doctrine_templates/threat_telemetry/mid_report_days",
            360,
        );
        let board_crew_per_ship = data.i64_at(
            "/ai/corp_doctrine_templates/threat_telemetry/report_board_crew_per_ship",
            1_500,
        );
        // Lossless exact integer bucketing by `(rec_bucket, eff_tag)` (`<= 15` rows total instead of 1,000+!).
        let mut buckets: BTreeMap<(u8, &'static str), (i64, i64, i64)> = BTreeMap::new();
        for rep in &world.battle_reports {
            let client_is_att = clients.contains(&rep.attacker_polity);
            let client_is_def = clients.contains(&rep.defender_polity);
            if !client_is_att && !client_is_def {
                continue;
            }
            let enemy_pid = if client_is_att {
                rep.defender_polity.as_str()
            } else {
                rep.attacker_polity.as_str()
            };
            let (client_ships_lost, client_crew_lost) = if client_is_att {
                (
                    i64::from(rep.attacker_ships_lost),
                    rep.attacker_crew_lost.max(0),
                )
            } else {
                (
                    i64::from(rep.defender_ships_lost),
                    rep.defender_crew_lost.max(0),
                )
            };
            let is_swarm_report = enemy_pid == VOID_SWARM_POLITY_ID
                || rep.summary.contains("噬星")
                || rep.summary.contains("虫巢")
                || rep.summary.contains("战虫");
            let tag = if is_swarm_report {
                "swarm"
            } else if rep.summary.contains("跳帮") || rep.summary.contains("夺舰") {
                "boarding"
            } else if rep.summary.contains("导弹")
                || rep.summary.contains("狼群")
                || (rep.rounds <= 2 && client_ships_lost > 0)
            {
                "wolfpack"
            } else if rep.summary.contains("脊柱") || rep.summary.contains("穿甲") {
                "kiter"
            } else if rep.summary.contains("蜂窝") || rep.rounds >= 6 {
                "armor"
            } else {
                "none"
            };
            let eff_tag: &'static str = if tag == "swarm" {
                "swarm"
            } else if tag == "boarding"
                || client_crew_lost
                    > (client_ships_lost + 1).saturating_mul(board_crew_per_ship)
            {
                "boarding"
            } else if matches!(tag, "wolfpack" | "kiter" | "armor") {
                tag
            } else {
                continue;
            };
            let age = world.clock.day.saturating_sub(rep.day) as i64;
            let rec_bucket: u8 = if age <= recent_days {
                0
            } else if age <= mid_days {
                1
            } else {
                2
            };
            let entry = buckets.entry((rec_bucket, eff_tag)).or_insert((0, 0, 0));
            entry.0 = entry.0.saturating_add(1);
            entry.1 = entry.1.saturating_add(client_ships_lost);
            entry.2 = entry.2.saturating_add(i64::from(rep.rounds));
        }
        battle_reports.reserve(buckets.len());
        let old_age = recent_days.max(mid_days).saturating_add(1);
        for ((rec_bucket, eff_tag), (count, lost_sum, rounds_sum)) in buckets {
            let rep_age = match rec_bucket {
                0 => 0,
                1 => mid_days,
                _ => old_age,
            };
            battle_reports.push(serde_json::json!({
                "age_days": rep_age,
                "client_ships_lost": lost_sum,
                "client_crew_lost": 0,
                "rounds": rounds_sum,
                "archetype_tag": eff_tag,
                "count": count,
            }));
        }
    } else {
        for rep in &world.battle_reports {
            let client_is_att = clients.contains(&rep.attacker_polity);
            let client_is_def = clients.contains(&rep.defender_polity);
            if !client_is_att && !client_is_def {
                continue;
            }
            let enemy_pid = if client_is_att {
                rep.defender_polity.as_str()
            } else {
                rep.attacker_polity.as_str()
            };
            let (client_ships_lost, client_crew_lost) = if client_is_att {
                (
                    i64::from(rep.attacker_ships_lost),
                    rep.attacker_crew_lost.max(0),
                )
            } else {
                (
                    i64::from(rep.defender_ships_lost),
                    rep.defender_crew_lost.max(0),
                )
            };
            let is_swarm_report = enemy_pid == VOID_SWARM_POLITY_ID
                || rep.summary.contains("噬星")
                || rep.summary.contains("虫巢")
                || rep.summary.contains("战虫");
            let tag = if is_swarm_report {
                "swarm"
            } else if rep.summary.contains("跳帮") || rep.summary.contains("夺舰") {
                "boarding"
            } else if rep.summary.contains("导弹")
                || rep.summary.contains("狼群")
                || (rep.rounds <= 2 && client_ships_lost > 0)
            {
                "wolfpack"
            } else if rep.summary.contains("脊柱") || rep.summary.contains("穿甲") {
                "kiter"
            } else if rep.summary.contains("蜂窝") || rep.rounds >= 6 {
                "armor"
            } else {
                "none"
            };
            battle_reports.push(serde_json::json!({
                "age_days": world.clock.day.saturating_sub(rep.day),
                "client_ships_lost": client_ships_lost,
                "client_crew_lost": client_crew_lost,
                "rounds": rep.rounds,
                "archetype_tag": tag,
            }));
        }
    }

    let tremor_warned = !swarm_alive
        && !swarm_purged
        && world
            .logs
            .iter()
            .rev()
            .take(24)
            .any(|l| l.contains("深空引力震颤") || l.contains("噬星虫潮"));

    let mut client_swarm_intel_bp = Vec::new();
    let mut combat_intel_dossiers = Vec::new();
    for client_pid in &clients {
        client_swarm_intel_bp.push(i64::from(
            crate::v2::combat_intel::effective_swarm_weakness_intel_bp(world, client_pid),
        ));
        for ((obs, enemy), dossier) in &world.governance.combat_intel {
            if obs != client_pid || enemy == VOID_SWARM_POLITY_ID {
                continue;
            }
            if world.polities.get(enemy).is_none_or(|p| p.defeated) {
                continue;
            }
            let rc = match dossier.recommended_counter {
                crate::v2::combat_intel::CounterStrategyTag::AntiMissileSwarm => {
                    "anti_missile_swarm"
                }
                crate::v2::combat_intel::CounterStrategyTag::AntiKineticHeavy => {
                    "anti_kinetic_heavy"
                }
                crate::v2::combat_intel::CounterStrategyTag::AntiThermalBeam => {
                    "anti_thermal_beam"
                }
                crate::v2::combat_intel::CounterStrategyTag::AntiBoardingAssault => {
                    "anti_boarding_assault"
                }
                crate::v2::combat_intel::CounterStrategyTag::AntiBioSwarmThermalPd => {
                    "anti_bio_swarm_thermal_pd"
                }
                crate::v2::combat_intel::CounterStrategyTag::BalancedRecon => "balanced_recon",
            };
            combat_intel_dossiers.push(serde_json::json!({
                "intel_depth_bp": dossier.intel_depth_bp,
                "recommended_counter": rc,
            }));
        }
    }

    serde_json::json!({
        "swarm_purged": swarm_purged,
        "swarm_alive": swarm_alive,
        "has_active_enemies": !active_enemies.is_empty(),
        "open_commissions": world.governance.voyager_book.open_commissions.len() as i64,
        "trade_pacts": clients.len().saturating_sub(1) as i64,
        "visible_ships": visible_ships,
        "active_boarding_marines": active_boarding_marines,
        "battle_reports": battle_reports,
        "tremor_warned": tremor_warned,
        "client_swarm_intel_bp": client_swarm_intel_bp,
        "combat_intel_dossiers": combat_intel_dossiers,
    })
}

fn fold_threat_facts_from_rules<F: Fn(&str, i64) -> i64>(
    ctx: &serde_json::Value,
    tel_i64: F,
) -> ObservedThreatVector {
    let threshold = |key: &str| tel_i64(key, 0);
    let swarm_purged = ctx.get("swarm_purged").and_then(|v| v.as_bool()).unwrap_or(false);
    let swarm_alive = ctx.get("swarm_alive").and_then(|v| v.as_bool()).unwrap_or(false);

    let mut armor_acc = 0i128;
    let mut board_acc = 0i128;
    let mut wolf_acc = 0i128;
    let mut hollow_acc = 0i128;
    let mut kiter_acc = 0i128;
    let mut thm_acc = 0i128;
    let mut swarm_acc = 0i128;
    let mut accel_sum = 0i128;
    let mut tonnage_sum = 0i128;

    if let Some(ships) = ctx.get("visible_ships").and_then(|v| v.as_array()) {
        for s in ships {
            let mult = if s.get("is_swarm").and_then(|v| v.as_bool()) == Some(true) {
                tel_i64("swarm_hostility_mult", 5)
            } else if s.get("is_active_enemy").and_then(|v| v.as_bool()) == Some(true) {
                tel_i64("active_enemy_hostility_mult", 4)
            } else {
                tel_i64("neutral_visible_hostility_mult", 1)
            } as i128;
            let cmd_ton = (s.get("command_size").and_then(|v| v.as_i64()).unwrap_or(1) as i128) * mult;
            let accel = s.get("accel_milli").and_then(|v| v.as_i64()).unwrap_or_default().max(threshold("min_observed_accel_milli")) as i128;
            tonnage_sum += cmd_ton;
            accel_sum += accel * cmd_ton;

            if s.get("is_swarm_signature").and_then(|v| v.as_bool()) == Some(true) {
                swarm_acc += cmd_ton * (tel_i64("swarm_ship_weight", 1_400) as i128);
            } else if s.get("has_layout").and_then(|v| v.as_bool()) == Some(true) {
                let hangars = s.get("hangars").and_then(|v| v.as_i64()).unwrap_or(0) as i128;
                let marines = s.get("marines").and_then(|v| v.as_i64()).unwrap_or(0) as i128;
                let open_bays = s.get("open_bays").and_then(|v| v.as_i64()).unwrap_or(0) as i128;
                let cargo_ind = s.get("cargo_ind").and_then(|v| v.as_i64()).unwrap_or(0) as i128;
                let total_cells = s.get("total_cells").and_then(|v| v.as_i64()).unwrap_or_else(|| threshold("default_layout_cells")).max(1) as i128;
                let honeycomb = s.get("honeycomb_bays").and_then(|v| v.as_i64()).unwrap_or(0) as i128;
                let pd_bays = s.get("pd_bays").and_then(|v| v.as_i64()).unwrap_or(0) as i128;
                let radiators = s.get("radiators").and_then(|v| v.as_i64()).unwrap_or(0) as i128;
                let heavy_guns = s.get("heavy_guns").and_then(|v| v.as_i64()).unwrap_or(0) as i128;
                let med_up = s.get("is_med_or_larger").and_then(|v| v.as_bool()) == Some(true);

                if hangars > 0 && hangars + marines >= i128::from(threshold("board_min_cells")) {
                    board_acc += cmd_ton
                        * ((tel_i64("lego_board_base", 700) as i128)
                            + (hangars + marines) * (tel_i64("lego_board_per_cell", 220) as i128));
                }
                if (open_bays >= i128::from(threshold("hollow_min_bays")) || cargo_ind >= i128::from(threshold("hollow_min_bays"))) && med_up && hangars == 0 {
                    let hr = (open_bays * (tel_i64("lego_hollow_ratio_scale", 1_200) as i128)) / total_cells;
                    hollow_acc += cmd_ton * ((tel_i64("lego_hollow_base", 650) as i128) + hr);
                }
                if honeycomb >= i128::from(threshold("armor_min_bays")) && pd_bays >= i128::from(threshold("screen_min_pd_bays")) {
                    armor_acc += cmd_ton
                        * ((tel_i64("lego_armor_base", 750) as i128)
                            + (honeycomb + pd_bays) * (tel_i64("lego_armor_per_cell", 160) as i128));
                }
                if radiators >= i128::from(threshold("thermal_min_radiators")) && pd_bays >= i128::from(threshold("screen_min_pd_bays")) && honeycomb <= i128::from(threshold("thermal_max_honeycomb")) {
                    thm_acc += cmd_ton * (tel_i64("lego_thermal_weight", 950) as i128);
                }
                if heavy_guns >= i128::from(threshold("kiter_min_guns")) && pd_bays <= i128::from(threshold("kiter_max_pd_bays")) && open_bays == 0 {
                    kiter_acc += cmd_ton
                        * ((tel_i64("lego_kiter_base", 700) as i128)
                            + heavy_guns * (tel_i64("lego_kiter_per_gun", 180) as i128));
                }
            } else {
                let fp_tot = s.get("fp_tot").and_then(|v| v.as_i64()).unwrap_or(1).max(1) as i128;
                let kin_fp = s.get("kinetic_fp").and_then(|v| v.as_i64()).unwrap_or(0) as i128;
                let thm_fp = s.get("thermal_fp").and_then(|v| v.as_i64()).unwrap_or(0) as i128;
                let mis_fp = s.get("missile_fp").and_then(|v| v.as_i64()).unwrap_or(0) as i128;
                if s.get("is_assault_carrier_doc").and_then(|v| v.as_bool()) == Some(true) {
                    board_acc += cmd_ton * (tel_i64("spec_assault_carrier_weight", 1_100) as i128);
                }
                let cargo_cap = s.get("cargo_cap_milli").and_then(|v| v.as_i64()).unwrap_or(0);
                let is_cap = s.get("is_capital").and_then(|v| v.as_bool()) == Some(true);
                let pd_milli = s.get("pd_intercept_milli").and_then(|v| v.as_i64()).unwrap_or(0);
                let dc_bp = s.get("damage_control_bp").and_then(|v| v.as_i64()).unwrap_or(0);
                if cargo_cap > threshold("hollow_cargo_limit_milli") || (is_cap && pd_milli < threshold("hollow_pd_limit_milli") && dc_bp < threshold("hollow_damage_control_limit_bp")) {
                    hollow_acc += cmd_ton * (tel_i64("spec_hollow_weight", 950) as i128);
                }
                let is_scr = s.get("is_small_screen").and_then(|v| v.as_bool()) == Some(true);
                let ev_bp = s.get("evasion_bp").and_then(|v| v.as_i64()).unwrap_or(0);
                let acc_m = s.get("accel_milli").and_then(|v| v.as_i64()).unwrap_or(0);
                if is_scr && ((mis_fp * 100) / fp_tot >= i128::from(threshold("wolf_screen_missile_pct")) || ev_bp >= threshold("wolf_screen_evasion_bp") || acc_m >= threshold("wolf_screen_accel_milli")) {
                    wolf_acc += cmd_ton * (tel_i64("spec_wolf_screen_weight", 950) as i128);
                } else if (mis_fp * 100) / fp_tot >= i128::from(threshold("wolf_heavy_missile_pct")) {
                    wolf_acc += cmd_ton * (tel_i64("spec_wolf_heavy_weight", 850) as i128);
                }
                let thm_res = s.get("thermal_resist_bp").and_then(|v| v.as_i64()).unwrap_or(0);
                let kin_res = s.get("kinetic_resist_bp").and_then(|v| v.as_i64()).unwrap_or(0);
                let arm_m = s.get("armor_milli").and_then(|v| v.as_i64()).unwrap_or(0);
                let pen_m = s.get("penetration_milli").and_then(|v| v.as_i64()).unwrap_or(0);
                if (thm_fp * 100) / fp_tot >= i128::from(threshold("thermal_share_pct")) || (thm_res >= threshold("thermal_resist_min_bp") && pd_milli >= threshold("thermal_pd_min_milli")) {
                    thm_acc += cmd_ton * (tel_i64("spec_thermal_weight", 900) as i128);
                } else if kin_res >= threshold("armor_kinetic_resist_bp") && (pd_milli >= threshold("armor_pd_min_milli") || dc_bp >= threshold("armor_damage_control_min_bp") || arm_m >= threshold("armor_thickness_min_milli")) {
                    armor_acc += cmd_ton * (tel_i64("spec_armor_weight", 950) as i128);
                } else if pen_m >= threshold("kiter_penetration_min_milli") || (kin_fp * 100) / fp_tot >= i128::from(threshold("kiter_kinetic_pct")) {
                    kiter_acc += cmd_ton * (tel_i64("spec_kiter_weight", 850) as i128);
                } else {
                    armor_acc += cmd_ton * (tel_i64("spec_fallback_armor_weight", 450) as i128);
                }
            }
        }
    }

    if let Some(bms) = ctx.get("active_boarding_marines").and_then(|v| v.as_array()) {
        let m_min = tel_i64("boarding_marine_min", 200);
        let m_mult = tel_i64("boarding_marine_mult", 12) as i128;
        for m in bms {
            let v = m.as_i64().unwrap_or(0).max(m_min) as i128;
            board_acc += v * m_mult;
        }
    }

    if let Some(reps) = ctx.get("battle_reports").and_then(|v| v.as_array()) {
        for r in reps {
            let age = r.get("age_days").and_then(|v| v.as_i64()).unwrap_or(0);
            let rec_w = if age <= threshold("recent_report_days") {
                tel_i64("report_recent_90d_mult", 4)
            } else if age <= threshold("mid_report_days") {
                tel_i64("report_mid_360d_mult", 2)
            } else {
                tel_i64("report_old_mult", 1)
            } as i128;
            let lost = r.get("client_ships_lost").and_then(|v| v.as_i64()).unwrap_or(0) as i128;
            let crew_lost = r.get("client_crew_lost").and_then(|v| v.as_i64()).unwrap_or(0) as i128;
            let rounds = r.get("rounds").and_then(|v| v.as_i64()).unwrap_or(1) as i128;
            let cnt = r.get("count").and_then(|v| v.as_i64()).unwrap_or(1) as i128;
            let intensity = (lost * (tel_i64("report_ship_lost_weight", 600) as i128)
                + rounds * (tel_i64("report_round_weight", 120) as i128)
                + cnt * (tel_i64("report_base_intensity", 400) as i128))
                * rec_w;
            let tag = r.get("archetype_tag").and_then(|v| v.as_str()).unwrap_or("none");
            if tag == "swarm" {
                if !swarm_purged {
                    swarm_acc += intensity * (tel_i64("report_swarm_mult", 4) as i128);
                }
            } else if tag == "boarding"
                || crew_lost > (lost + 1) * (tel_i64("report_board_crew_per_ship", 1_500) as i128)
            {
                board_acc += intensity * (tel_i64("report_board_mult", 3) as i128);
            } else if tag == "wolfpack" {
                wolf_acc += intensity * (tel_i64("report_wolf_mult", 2) as i128);
            } else if tag == "kiter" {
                kiter_acc += intensity * (tel_i64("report_kiter_mult", 2) as i128);
            } else if tag == "armor" {
                armor_acc += intensity * (tel_i64("report_armor_mult", 2) as i128);
            }
        }
    }

    if ctx.get("tremor_warned").and_then(|v| v.as_bool()) == Some(true) && !swarm_purged {
        swarm_acc += tel_i64("tremor_log_swarm_bonus", 6_000) as i128;
    }

    if swarm_alive && !swarm_purged {
        if let Some(arr) = ctx.get("client_swarm_intel_bp").and_then(|v| v.as_array()) {
            let min_bp = tel_i64("swarm_intel_min_bp", 3_500);
            let mult = tel_i64("swarm_intel_mult", 24) as i128;
            for x in arr {
                let sb = x.as_i64().unwrap_or(0);
                if sb >= min_bp {
                    swarm_acc += (sb as i128) * mult;
                }
            }
        }
    }

    if let Some(dossiers) = ctx.get("combat_intel_dossiers").and_then(|v| v.as_array()) {
        let min_d = tel_i64("human_intel_min_bp", 2_000);
        let mult = tel_i64("human_intel_mult", 3) as i128;
        for d in dossiers {
            let depth = d.get("intel_depth_bp").and_then(|v| v.as_i64()).unwrap_or(0);
            if depth < min_d {
                continue;
            }
            let w = (depth as i128) * mult;
            match d.get("recommended_counter").and_then(|v| v.as_str()).unwrap_or("") {
                "anti_missile_swarm" => wolf_acc += w,
                "anti_kinetic_heavy" => {
                    armor_acc += w;
                    kiter_acc += w / 2;
                }
                "anti_thermal_beam" => thm_acc += w,
                "anti_boarding_assault" => board_acc += w,
                "anti_bio_swarm_thermal_pd" if !swarm_purged => swarm_acc += w * 2,
                _ => {}
            }
        }
    }

    let mil_sum = armor_acc + board_acc + wolf_acc + hollow_acc + kiter_acc + thm_acc + swarm_acc;
    let has_enemies = ctx.get("has_active_enemies").and_then(|v| v.as_bool()) == Some(true);
    let peace_acc = if !has_enemies && swarm_acc == 0 {
        if mil_sum == 0 {
            10_000i128
        } else {
            let oc = ctx.get("open_commissions").and_then(|v| v.as_i64()).unwrap_or(0) as i128;
            let tp = ctx.get("trade_pacts").and_then(|v| v.as_i64()).unwrap_or(0) as i128;
            (oc * (tel_i64("peace_commission_weight", 2_500) as i128)
                + tp * (tel_i64("peace_trade_pact_weight", 1_200) as i128))
                .min(mil_sum / 2)
        }
    } else {
        0
    };

    let grand = (mil_sum + peace_acc).max(1);
    let norm = |v: i128| -> i64 { ((v * 10_000) / grand).clamp(0, 10_000) as i64 };
    ObservedThreatVector {
        total_observed_threat_power: tonnage_sum.clamp(0, i64::MAX as i128) as i64,
        heavy_armor_pd_share_bp: norm(armor_acc),
        boarding_assault_share_bp: norm(board_acc),
        missile_wolfpack_share_bp: norm(wolf_acc),
        hollow_megabay_capital_share_bp: norm(hollow_acc),
        spinal_kinetic_share_bp: norm(kiter_acc),
        thermal_sweeper_share_bp: norm(thm_acc),
        bio_swarm_share_bp: norm(swarm_acc),
        avg_enemy_accel_milli: if tonnage_sum > 0 {
            (accel_sum / tonnage_sum).clamp(i128::from(threshold("min_observed_accel_milli")), i128::from(threshold("max_observed_accel_milli"))) as i64
        } else {
            tel_i64("default_enemy_accel_milli", 3_200)
        },
        peacetime_logistics_opportunity_bp: norm(peace_acc),
    }
}

fn build_observed_threat_vector_daily(world: &WorldV2, corp: &CorpState) -> ObservedThreatVector {
    let ctx = build_observable_threat_facts_json(world, corp);
    let rules = world.luts().rule_at("/daily_corp/threat_telemetry").expect("baked threat telemetry");
    fold_threat_facts_from_rules(&ctx, |key, fallback| {
        rules[key].as_i64().unwrap_or(fallback)
    })
}

/// Build an observable `ObservedThreatVector` for `corp` strictly from public battle history,
/// active boarding campaigns, and visible hostile / rival / `"void_swarm"` fleets via Layer-2 Lua
/// (`corp_prm_and_capex_ai.lua::fold_observed_threat_vector`).
pub fn build_observed_threat_vector(world: &WorldV2, corp: &CorpState) -> ObservedThreatVector {
    let ctx = build_observable_threat_facts_json(world, corp);
    if let Ok(val) = crate::v2::policy_host::eval_world_lua_policy(
        world,
        CORP_PRM_SCRIPT,
        "fold_observed_threat_vector",
        &ctx,
    ) {
        if let Ok(tv) = serde_json::from_value::<ObservedThreatVector>(val) {
            return tv;
        }
    }
    let data = world.data();
    fold_threat_facts_from_rules(&ctx, |k, fb| {
        data.i64_at(&format!("/ai/corp_doctrine_templates/threat_telemetry/{k}"), fb)
    })
}

fn collect_history_epoch_threats(
    world: &WorldV2,
    corp: &CorpState,
    cap: usize,
) -> Vec<ObservedThreatVector> {
    let mut clients = BTreeSet::new();
    clients.insert(corp.host_polity_id.clone());
    if let Some(hp) = world.polities.get(&corp.host_polity_id) {
        for (op, dip) in &hp.diplomacy {
            if matches!(dip, DiplomaticState::TradePact) {
                clients.insert(op.clone());
            }
        }
    }
    let swarm_purged =
        world.governance.void_swarm.stage == crate::v2::void_swarm::VoidSwarmStage::Purged;
    let relevant_reports: Vec<_> = world
        .battle_reports
        .iter()
        .filter(|r| {
            if !(clients.contains(&r.attacker_polity) || clients.contains(&r.defender_polity)) {
                return false;
            }
            if swarm_purged
                && (r.attacker_polity == VOID_SWARM_POLITY_ID
                    || r.defender_polity == VOID_SWARM_POLITY_ID
                    || r.summary.contains("噬星")
                    || r.summary.contains("虫巢")
                    || r.summary.contains("战虫"))
            {
                return false;
            }
            true
        })
        .collect();
    let start_idx = relevant_reports.len().saturating_sub(cap);
    let mut out = Vec::with_capacity(relevant_reports.len().saturating_sub(start_idx));
    for rep in &relevant_reports[start_idx..] {
        let client_is_att = clients.contains(&rep.attacker_polity);
        let enemy_pid = if client_is_att {
            rep.defender_polity.as_str()
        } else {
            rep.attacker_polity.as_str()
        };
        let mut epoch_vec = ObservedThreatVector::default();
        if enemy_pid == VOID_SWARM_POLITY_ID
            || rep.summary.contains("噬星")
            || rep.summary.contains("虫巢")
            || rep.summary.contains("战虫")
        {
            epoch_vec.bio_swarm_share_bp = 10_000;
        } else if rep.summary.contains("跳帮") || rep.summary.contains("夺舰") {
            epoch_vec.boarding_assault_share_bp = 10_000;
        } else if rep.summary.contains("导弹") || rep.summary.contains("狼群") || rep.rounds <= 2 {
            epoch_vec.missile_wolfpack_share_bp = 10_000;
        } else if rep.summary.contains("巨舱") || rep.summary.contains("商船") {
            epoch_vec.hollow_megabay_capital_share_bp = 10_000;
        } else if rep.summary.contains("脊柱") || rep.summary.contains("穿甲") {
            epoch_vec.spinal_kinetic_share_bp = 10_000;
        } else {
            epoch_vec.heavy_armor_pd_share_bp = 10_000;
        }
        out.push(epoch_vec);
    }
    out
}

/// Zero-Lua daily `PRM+` evaluation (`DailyLuaCalls == 0`) backed by `world.luts()` (`baked_ai.lua`
/// + `"prm_payoff_5x8"`).
pub(crate) fn evaluate_corp_prm_plus_from_world_daily(
    world: &WorldV2,
    corp: &CorpState,
) -> (ObservedThreatVector, PrmPlusRegretState) {
    let luts = world.luts();
    let tech_bonuses = compute_corp_own_doctrine_tech_bonuses_bp_daily(world, corp);
    let deployed_mix = compute_corp_deployed_doctrine_mix_bp_impl(world, corp, true);
    let hist_cap = luts.rule_i64("/daily_corp/prm_history_cap", 12).max(0) as usize;
    let history = collect_history_epoch_threats(world, corp, hist_cap);
    let live_threat = build_observed_threat_vector_daily(world, corp);

    let mut state = PrmPlusRegretState::default();
    for epoch_vec in &history {
        state.step_regret_update_with_luts(luts, epoch_vec, None, &tech_bonuses);
    }
    state.step_regret_update_with_luts(luts, &live_threat, Some(&deployed_mix), &tech_bonuses);
    (live_threat, state)
}

/// Build per-battle historical `ObservedThreatVector` epochs + live fleet telemetry and fold
/// `PrmPlusRegretState` via Layer-2 Lua (`corp_prm_and_capex_ai.lua::evaluate_prm_plus_epochs`).
pub fn evaluate_corp_prm_plus_from_world(
    world: &WorldV2,
    corp: &CorpState,
) -> (ObservedThreatVector, PrmPlusRegretState) {
    let tech_bonuses = compute_corp_own_doctrine_tech_bonuses_bp(world, corp);
    let deployed_mix = compute_corp_deployed_doctrine_mix_bp(world, corp);
    let hist_cap = world
        .data()
        .i64_at("/ai/prm_and_pricing/prm_regret_config/history_report_cap", 12)
        .max(0) as usize;
    let history = collect_history_epoch_threats(world, corp, hist_cap);
    let live_threat = build_observed_threat_vector(world, corp);

    let ctx = serde_json::json!({
        "own_tech_bonuses_bp": tech_bonuses,
        "deployed_mix_bp": deployed_mix,
        "history_threats": history,
        "live_threat": live_threat,
    });
    if let Ok(val) = crate::v2::policy_host::eval_world_lua_policy(
        world,
        CORP_PRM_SCRIPT,
        "evaluate_prm_plus_epochs",
        &ctx,
    ) {
        if let Some(st) = parse_prm_state_from_lua(&val) {
            return (live_threat, st);
        }
    }

    let luts = world.luts();
    let mut state = PrmPlusRegretState::default();
    for epoch_vec in &history {
        state.step_regret_update_with_luts(luts, epoch_vec, None, &tech_bonuses);
    }
    state.step_regret_update_with_luts(luts, &live_threat, Some(&deployed_mix), &tech_bonuses);
    (live_threat, state)
}

// ============================= 3. Deterministic LEGO Layout Synthesis & Auto-Repair =============================

pub fn auto_repair_macro_block_layout_with_data(
    data: &Arc<sc_v2_data::types::CompiledV2Data>,
    corp: Option<&CorpState>,
    initial_layout: MacroBlockLayout,
) -> (MacroBlockLayout, MacroBlockEvaluation) {
    let mut layout = initial_layout;
    if let Some(c) = corp {
        if !crate::v2::corp_science::is_process_unlocked_with_data(data, &c.science, &c.unlocked_tags, &layout.process_id) {
            layout.process_id = "proc_standard".to_string();
        }
        let need_split = layout
            .blocks
            .iter()
            .any(|b| !crate::v2::ship_blocks::is_multi_cell_span_unlocked_with_data(data, corp, layout.chassis, b.span_rows, b.span_cols));
        if need_split {
            let mut split_blocks = Vec::new();
            for blk in &layout.blocks {
                if !crate::v2::ship_blocks::is_multi_cell_span_unlocked_with_data(data, corp, layout.chassis, blk.span_rows, blk.span_cols) {
                    if let Ok(cov) = blk.covered_cells_with_data(data, layout.chassis) {
                        for cid in cov {
                            split_blocks.push(MacroBlockPlacement {
                                anchor_cell: cid,
                                span_rows: 1,
                                span_cols: 1,
                                shell: blk.shell,
                                fitout: blk.fitout,
                            });
                        }
                        continue;
                    }
                }
                split_blocks.push(blk.clone());
            }
            layout.blocks = split_blocks;
        }
    }

    let orig_doctrine = classify_layout_doctrine_with_data(data, &layout);

    for _pass in 0..3 {
        let eval = crate::v2::ship_blocks::evaluate_macro_block_layout_with_data(data, corp, &layout);
        if eval.synthesized_specs.valid
            && eval.structural.launch_safe
            && eval.structural.fix_suggestions.is_empty()
        {
            return (layout, eval);
        }
        if !eval.structural.fix_suggestions.is_empty() {
            let mut applied = false;
            if !layout.reinforce_steel_girders {
                let mut steel_cand = layout.clone();
                steel_cand.reinforce_steel_girders = true;
                let steel_eval = crate::v2::ship_blocks::evaluate_macro_block_layout_with_data(data, corp, &steel_cand);
                if steel_eval.synthesized_specs.valid
                    && steel_eval.structural.launch_safe
                    && classify_layout_doctrine_with_data(data, &steel_cand) == orig_doctrine
                {
                    layout = steel_cand;
                    applied = true;
                }
            }
            if !applied {
                for sug in &eval.structural.fix_suggestions {
                    let cand = crate::v2::ship_blocks::apply_structural_fix_suggestion_with_data(data, &layout, sug);
                    if classify_layout_doctrine_with_data(data, &cand) != orig_doctrine {
                        continue;
                    }
                    let cand_eval = crate::v2::ship_blocks::evaluate_macro_block_layout_with_data(data, corp, &cand);
                    if cand_eval.synthesized_specs.valid && cand_eval.structural.launch_safe {
                        layout = cand;
                        applied = true;
                        break;
                    }
                }
            }
            if !applied {
                for sug in &eval.structural.fix_suggestions {
                    let cand = crate::v2::ship_blocks::apply_structural_fix_suggestion_with_data(data, &layout, sug);
                    let cand_eval = crate::v2::ship_blocks::evaluate_macro_block_layout_with_data(data, corp, &cand);
                    if cand_eval.synthesized_specs.valid && cand_eval.structural.launch_safe {
                        layout = cand;
                        applied = true;
                        break;
                    }
                }
            }
            if !applied {
                layout =
                    crate::v2::ship_blocks::apply_structural_fix_suggestion_with_data(data, &layout, &eval.structural.fix_suggestions[0]);
            }
        } else {
            layout.reinforce_steel_girders = true;
            break;
        }
    }

    let mut eval = crate::v2::ship_blocks::evaluate_macro_block_layout_with_data(data, corp, &layout);
    if !eval.synthesized_specs.valid || !eval.structural.launch_safe {
        layout.reinforce_steel_girders = true;
        if layout.keel_material == KeelMaterialTier::StandardSteel {
            layout.keel_material = KeelMaterialTier::CarbonNanoKeel;
        }
        eval = crate::v2::ship_blocks::evaluate_macro_block_layout_with_data(data, corp, &layout);
    }
    (layout, eval)
}

/// Apply up to 3 deterministic structural/chassis constraint repair passes so **100% of AI-designed
/// LEGO blueprints pass all 4 physics/gravity/thermal/power constraints** (`valid && launch_safe`).
pub fn auto_repair_macro_block_layout(
    corp: Option<&CorpState>,
    initial_layout: MacroBlockLayout,
) -> (MacroBlockLayout, MacroBlockEvaluation) {
    auto_repair_macro_block_layout_with_data(
        &sc_v2_data::types::CompiledV2Data::official_base(),
        corp,
        initial_layout,
    )
}

fn synthesize_layout_from_json_fallback(
    data: &sc_v2_data::types::CompiledV2Data,
    chassis: BlockChassisTier,
    doctrine: AiShipDoctrine,
    unlocked_gravity_mesh: bool,
    unlocked_carbon_nano: bool,
    corp: Option<&CorpState>,
    span2_ok: bool,
) -> MacroBlockLayout {
    let doc_key = doctrine.as_str();
    let ch_key = chassis_slug(chassis);
    let keel_material = if unlocked_gravity_mesh
        && matches!(chassis, BlockChassisTier::Capital | BlockChassisTier::Titan)
    {
        KeelMaterialTier::InertialGravityMesh
    } else if unlocked_carbon_nano || chassis == BlockChassisTier::Titan {
        KeelMaterialTier::CarbonNanoKeel
    } else {
        KeelMaterialTier::StandardSteel
    };

    let desired_proc = data.str_at(
        &format!("/ai/corp_doctrine_templates/doctrines/{doc_key}/desired_process"),
        "proc_mil_spec",
    );
    let process_id = if let Some(c) = corp {
        if crate::v2::corp_science::is_process_unlocked_with_data(data, &c.science, &c.unlocked_tags, desired_proc) {
            desired_proc.to_string()
        } else if crate::v2::corp_science::is_process_unlocked_with_data(data, &c.science, &c.unlocked_tags, "proc_mil_spec") {
            "proc_mil_spec".to_string()
        } else {
            "proc_standard".to_string()
        }
    } else {
        "proc_standard".to_string()
    };

    let mat_str = data.str_at(
        &format!("/ai/corp_doctrine_templates/doctrines/{doc_key}/material_family"),
        "superalloy",
    );
    let material_family = serde_json::from_value::<MaterialFamily>(serde_json::json!(mat_str))
        .unwrap_or(MaterialFamily::Superalloy);

    let tpl_val = data
        .merged_json_root
        .get("ai")
        .and_then(|v| v.get("corp_doctrine_templates"))
        .and_then(|v| v.get("templates"))
        .and_then(|v| v.get(doc_key))
        .and_then(|v| v.get(ch_key))
        .cloned()
        .unwrap_or_default();
    let blocks_val = if span2_ok
        && tpl_val
            .get("span2_override_blocks")
            .and_then(|v| v.as_array())
            .is_some_and(|a| !a.is_empty())
    {
        tpl_val.get("span2_override_blocks").cloned().unwrap_or_default()
    } else {
        tpl_val.get("blocks").cloned().unwrap_or_default()
    };
    let blocks: Vec<MacroBlockPlacement> =
        serde_json::from_value(blocks_val).unwrap_or_default();
    let preferred_hull_class: Option<HullClass> = tpl_val
        .get("preferred_hull_class")
        .cloned()
        .and_then(|v| serde_json::from_value(v).ok());

    MacroBlockLayout {
        chassis,
        blocks,
        reinforce_steel_girders: false,
        keel_material,
        material_family,
        process_id,
        preferred_hull_class,
    }
}

/// Deterministically synthesize and auto-validate a `MacroBlockLayout` (`6 / 9 / 12 / 16` cells)
/// tailored to `(chassis, doctrine)` from `corp_doctrine_templates.json` +
/// `corp_prm_and_capex_ai.lua::synthesize_doctrine_template` (0 hardcoded ship templates in Rust!).
pub fn synthesize_doctrine_macro_layout(
    world: Option<&WorldV2>,
    corp: Option<&CorpState>,
    chassis: BlockChassisTier,
    doctrine: AiShipDoctrine,
) -> (MacroBlockLayout, MacroBlockEvaluation) {
    let data = world
        .map(WorldV2::data_arc)
        .unwrap_or_else(sc_v2_data::types::CompiledV2Data::official_base);

    let unlocked_keels = match (world, corp) {
        (Some(w), Some(c)) => w.contracts.patent_ecosystem.unlocked_keel_materials_with_data(&c.id, &data),
        _ => vec![KeelMaterialTier::StandardSteel],
    };
    let unlocked_gravity_mesh = unlocked_keels.contains(&KeelMaterialTier::InertialGravityMesh);
    let unlocked_carbon_nano = unlocked_keels.contains(&KeelMaterialTier::CarbonNanoKeel);
    let span2_ok = crate::v2::ship_blocks::is_multi_cell_span_unlocked_with_data(&data, corp, chassis, 2, 1);

    let in_daily = crate::v2::policy_host::is_in_daily_sim_phase();
    let corp_fp = crate::v2::ship_blocks::corp_macro_eval_fingerprint(&data, corp, chassis);

    #[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
    struct SynthLayoutCacheKey {
        in_daily: bool,
        chassis: BlockChassisTier,
        doctrine: AiShipDoctrine,
        unlocked_gravity_mesh: bool,
        unlocked_carbon_nano: bool,
        span2_ok: bool,
        corp_fp: crate::v2::ship_blocks::CorpMacroEvalFingerprint,
    }

    thread_local! {
        static SYNTH_LAYOUT_CACHE: std::cell::RefCell<
            (String, BTreeMap<SynthLayoutCacheKey, (MacroBlockLayout, MacroBlockEvaluation)>),
        > = const { std::cell::RefCell::new((String::new(), BTreeMap::new())) };
    }

    let cache_key = SynthLayoutCacheKey {
        in_daily,
        chassis,
        doctrine,
        unlocked_gravity_mesh,
        unlocked_carbon_nano,
        span2_ok,
        corp_fp,
    };

    if let Some(hit) = SYNTH_LAYOUT_CACHE.with(|c| {
        let borrow = c.borrow();
        if borrow.0 == data.bundle_hash {
            borrow.1.get(&cache_key).cloned()
        } else {
            None
        }
    }) {
        return hit;
    }

    let mut unlocked_processes = Vec::new();
    if let Some(c) = corp {
        for pid in [
            "proc_standard",
            "proc_mil_spec",
            "proc_cryo_thermal",
            "proc_precision_light",
        ] {
            if crate::v2::corp_science::is_process_unlocked_with_data(&data, &c.science, &c.unlocked_tags, pid) {
                unlocked_processes.push(pid);
            }
        }
    }

    let ctx = serde_json::json!({
        "doctrine": doctrine.as_str(),
        "chassis": chassis_slug(chassis),
        "unlocked_inertial_gravity_mesh": unlocked_gravity_mesh,
        "unlocked_carbon_nano_keel": unlocked_carbon_nano,
        "has_corp": corp.is_some(),
        "unlocked_processes": unlocked_processes,
        "span2_ok": span2_ok,
    });

    let raw_layout = crate::v2::policy_host::eval_data_lua_policy(
        &data,
        CORP_PRM_SCRIPT,
        "synthesize_doctrine_template",
        &ctx,
    )
    .ok()
    .and_then(|val| serde_json::from_value::<MacroBlockLayout>(val).ok())
    .unwrap_or_else(|| {
        synthesize_layout_from_json_fallback(
            &data,
            chassis,
            doctrine,
            unlocked_gravity_mesh,
            unlocked_carbon_nano,
            corp,
            span2_ok,
        )
    });

    let result = auto_repair_macro_block_layout_with_data(&data, corp, raw_layout);
    SYNTH_LAYOUT_CACHE.with(|c| {
        let mut guard = c.borrow_mut();
        if guard.0 != data.bundle_hash {
            guard.0 = data.bundle_hash.clone();
            guard.1.clear();
        }
        if guard.1.len() >= 256 {
            guard.1.clear();
        }
        guard.1.insert(cache_key, result.clone());
    });
    result
}

/// Evaluate counter-utility (`i64` basis points) of an evaluated blueprint/layout against `threat`
/// using the Lua-baked `prm_payoff_5x8` matrix and `/daily_corp/*` rules in `luts` (0 Lua calls).
pub fn evaluate_blueprint_counter_utility_bp_with_luts(
    luts: &sc_v2_data::ops::lut::BakedLutBank,
    doctrine: AiShipDoctrine,
    eval_opt: Option<&MacroBlockEvaluation>,
    specs: &crate::v2::types::FrozenShipSpecs,
    threat: &ObservedThreatVector,
    own_tech_bonuses_bp: &[i64; 5],
) -> i64 {
    let invalid_bp = luts.rule_i64("/daily_corp/counter_utility_invalid_bp", -50_000);
    if !specs.valid {
        return invalid_bp;
    }
    let payoffs = compute_doctrine_payoffs_bp_with_luts(luts, threat, own_tech_bonuses_bp);
    let doc_payoff = payoffs[doctrine.index()];

    let eff_scale = luts.rule_i64("/daily_corp/counter_utility_eff_scale", 18) as i128;
    let eff_min = luts.rule_i64("/daily_corp/counter_utility_eff_min_bp", 200) as i128;
    let eff_max = luts.rule_i64("/daily_corp/counter_utility_eff_max_bp", 3_800) as i128;
    let duty_base = luts.rule_i64("/daily_corp/duty_cycle_baseline_bp", 7_500);
    let duty_div = luts.rule_i64("/daily_corp/duty_cycle_div", 5).max(1);
    let edge_div = luts.rule_i64("/daily_corp/edge_headroom_div", 10).max(1);
    let doc_mult = luts.rule_i64("/daily_corp/doc_payoff_mult", 2);

    let cap_raw = super::ship_pitch::ship_capability_score_baked(luts, specs).max(1);
    let cost_raw = specs.estimated_cost.raw().max(1_000) as i128;
    let eff_ratio_bp =
        (isqrt_i128((cap_raw * 10_000) / cost_raw) * eff_scale).clamp(eff_min, eff_max) as i64;
    let duty_bonus_bp = if let Some(ev) = eval_opt {
        ((ev.duty_cycle_bp as i64) - duty_base) / duty_div
            + (10_000i64.saturating_sub(ev.structural.max_edge_util_bp as i64)) / edge_div
    } else {
        0
    };
    doc_payoff * doc_mult + eff_ratio_bp + duty_bonus_bp
}

/// Batched counter-utility evaluation via `corp_prm_and_capex_ai.lua::evaluate_blueprint_counter_utilities_batch`
/// (evaluates every blueprint & tier candidate for a corp in ONE Lua call instead of 20–40!).
fn evaluate_blueprint_counter_utilities_batch_with_bundle(
    data: &Arc<sc_v2_data::types::CompiledV2Data>,
    luts: Option<&sc_v2_data::ops::lut::BakedLutBank>,
    items: &[(AiShipDoctrine, Option<&MacroBlockEvaluation>, &crate::v2::types::FrozenShipSpecs)],
    threat: &ObservedThreatVector,
    own_tech_bonuses_bp: &[i64; 5],
) -> Vec<i64> {
    if items.is_empty() {
        return Vec::new();
    }
    let items_json: Vec<serde_json::Value> = items
        .iter()
        .map(|&(doctrine, eval_opt, specs)| {
            let cap_raw =
                ship_capability_score_with_data(data, specs).clamp(1, i64::MAX as i128) as i64;
            serde_json::json!({
                "valid": specs.valid,
                "doctrine_index": doctrine.index(),
                "capability_score": cap_raw,
                "estimated_cost_milli": specs.estimated_cost.raw(),
                "has_block_eval": eval_opt.is_some(),
                "duty_cycle_bp": eval_opt.map(|e| i64::from(e.duty_cycle_bp)).unwrap_or(7_500),
                "max_edge_util_bp": eval_opt.map(|e| i64::from(e.structural.max_edge_util_bp)).unwrap_or(10_000),
            })
        })
        .collect();
    let ctx = serde_json::json!({
        "threat": threat,
        "own_tech_bonuses_bp": own_tech_bonuses_bp,
        "items": items_json,
    });
    if let Ok(val) = crate::v2::policy_host::eval_data_lua_policy(
        data,
        CORP_PRM_SCRIPT,
        "evaluate_blueprint_counter_utilities_batch",
        &ctx,
    ) {
        if let Some(arr) = val.get("utilities_bp").and_then(|v| v.as_array()) {
            if arr.len() == items.len() {
                return arr
                    .iter()
                    .map(|v| v.as_i64().unwrap_or(-50_000))
                    .collect();
            }
        }
    }
    items
        .iter()
        .map(|&(doctrine, eval_opt, specs)| {
            evaluate_blueprint_counter_utility_bp_with_bundle(
                data,
                luts,
                doctrine,
                eval_opt,
                specs,
                threat,
                own_tech_bonuses_bp,
            )
        })
        .collect()
}

/// Evaluate counter-utility (`i64` basis points) of an evaluated blueprint/layout via Layer-2 Lua
/// (`corp_prm_and_capex_ai.lua::evaluate_blueprint_counter_utility`), falling back to the active
/// `luts` bank when provided.
pub fn evaluate_blueprint_counter_utility_bp_with_bundle(
    data: &Arc<sc_v2_data::types::CompiledV2Data>,
    luts: Option<&sc_v2_data::ops::lut::BakedLutBank>,
    doctrine: AiShipDoctrine,
    eval_opt: Option<&MacroBlockEvaluation>,
    specs: &crate::v2::types::FrozenShipSpecs,
    threat: &ObservedThreatVector,
    own_tech_bonuses_bp: &[i64; 5],
) -> i64 {
    let cap_raw = ship_capability_score_with_data(data, specs).clamp(1, i64::MAX as i128) as i64;
    let ctx = serde_json::json!({
        "valid": specs.valid,
        "doctrine_index": doctrine.index(),
        "threat": threat,
        "own_tech_bonuses_bp": own_tech_bonuses_bp,
        "capability_score": cap_raw,
        "estimated_cost_milli": specs.estimated_cost.raw(),
        "has_block_eval": eval_opt.is_some(),
        "duty_cycle_bp": eval_opt.map(|e| i64::from(e.duty_cycle_bp)).unwrap_or(7_500),
        "max_edge_util_bp": eval_opt.map(|e| i64::from(e.structural.max_edge_util_bp)).unwrap_or(10_000),
    });
    if let Ok(val) = crate::v2::policy_host::eval_data_lua_policy(
        data,
        CORP_PRM_SCRIPT,
        "evaluate_blueprint_counter_utility",
        &ctx,
    ) {
        if let Some(u) = val.get("utility_bp").and_then(|v| v.as_i64()) {
            return u;
        }
    }
    if let Some(active_luts) = luts {
        evaluate_blueprint_counter_utility_bp_with_luts(
            active_luts,
            doctrine,
            eval_opt,
            specs,
            threat,
            own_tech_bonuses_bp,
        )
    } else {
        evaluate_blueprint_counter_utility_bp_with_luts(
            &crate::v2::policy_host::official_base_luts(),
            doctrine,
            eval_opt,
            specs,
            threat,
            own_tech_bonuses_bp,
        )
    }
}

/// Evaluate counter-utility (`i64` basis points) of an evaluated blueprint/layout via Layer-2 Lua
/// (`corp_prm_and_capex_ai.lua::evaluate_blueprint_counter_utility`).
pub fn evaluate_blueprint_counter_utility_bp_with_data(
    data: &Arc<sc_v2_data::types::CompiledV2Data>,
    doctrine: AiShipDoctrine,
    eval_opt: Option<&MacroBlockEvaluation>,
    specs: &crate::v2::types::FrozenShipSpecs,
    threat: &ObservedThreatVector,
    own_tech_bonuses_bp: &[i64; 5],
) -> i64 {
    evaluate_blueprint_counter_utility_bp_with_bundle(
        data,
        None,
        doctrine,
        eval_opt,
        specs,
        threat,
        own_tech_bonuses_bp,
    )
}

pub fn evaluate_blueprint_counter_utility_bp(
    doctrine: AiShipDoctrine,
    eval_opt: Option<&MacroBlockEvaluation>,
    specs: &crate::v2::types::FrozenShipSpecs,
    threat: &ObservedThreatVector,
    own_tech_bonuses_bp: &[i64; 5],
) -> i64 {
    evaluate_blueprint_counter_utility_bp_with_data(
        &sc_v2_data::types::CompiledV2Data::official_base(),
        doctrine,
        eval_opt,
        specs,
        threat,
        own_tech_bonuses_bp,
    )
}

// ============================= 4. Ship Design, Admiralty Pitching & Voyager Commissions =============================

fn blueprint_chassis_tier(bp: &BlueprintV2) -> BlockChassisTier {
    if let Some(ref l) = bp.block_layout {
        l.chassis
    } else {
        match bp.hull_class.yard_scale() {
            YardScale::Small => BlockChassisTier::Small,
            YardScale::Medium => BlockChassisTier::Medium,
            YardScale::Capital => BlockChassisTier::Capital,
        }
    }
}

fn blueprint_doctrine_with_data(
    data: &Arc<sc_v2_data::types::CompiledV2Data>,
    bp: &BlueprintV2,
) -> AiShipDoctrine {
    if let Some(ref l) = bp.block_layout {
        classify_layout_doctrine_with_data(data, l)
    } else if !is_warship(bp.hull_class) {
        AiShipDoctrine::ArmedLogisticsArk
    } else if bp.specs.pd_intercept_milli >= 40_000 && bp.specs.kinetic_resist_bp >= 2_000 {
        AiShipDoctrine::HoneycombPDWall
    } else {
        AiShipDoctrine::SpinalKineticKiter
    }
}

fn blueprint_doctrine_baked(
    luts: &sc_v2_data::ops::lut::BakedLutBank,
    bp: &BlueprintV2,
) -> AiShipDoctrine {
    if let Some(ref l) = bp.block_layout {
        classify_layout_doctrine_baked(luts, l)
    } else if !is_warship(bp.hull_class) {
        AiShipDoctrine::ArmedLogisticsArk
    } else if bp.specs.pd_intercept_milli >= 40_000 && bp.specs.kinetic_resist_bp >= 2_000 {
        AiShipDoctrine::HoneycombPDWall
    } else {
        AiShipDoctrine::SpinalKineticKiter
    }
}

/// Zero-Lua daily RFQ ranking helper using `classify_layout_doctrine_baked`.
pub(crate) fn rank_blueprint_for_rfq_score_baked(
    luts: &sc_v2_data::ops::lut::BakedLutBank,
    bp: &BlueprintV2,
    live_due: Milli,
    target_doctrine: AiShipDoctrine,
) -> (u8, Milli, String) {
    let matches_counter =
        bp.block_layout.is_some() && blueprint_doctrine_baked(luts, bp) == target_doctrine;
    let prio = if matches_counter { 0u8 } else { 1u8 };
    (prio, bp.specs.estimated_cost.max(live_due), bp.id.clone())
}

/// Choose the best compliant blueprint for an open `RfqSpec`, preferring `PRM+` counter-doctrine
/// LEGO blueprints whenever they fit within `spec.price_cap_per_ship` and delivery deadlines.
pub fn rank_blueprint_for_rfq_score(
    bp: &BlueprintV2,
    live_due: Milli,
    target_doctrine: AiShipDoctrine,
) -> (u8, Milli, String) {
    let base = sc_v2_data::types::CompiledV2Data::official_base();
    rank_blueprint_for_rfq_score_with_data(&base, bp, live_due, target_doctrine)
}

pub(crate) fn rank_blueprint_for_rfq_score_with_data(
    data: &Arc<sc_v2_data::types::CompiledV2Data>,
    bp: &BlueprintV2,
    live_due: Milli,
    target_doctrine: AiShipDoctrine,
) -> (u8, Milli, String) {
    let matches_counter =
        bp.block_layout.is_some() && blueprint_doctrine_with_data(data, bp) == target_doctrine;
    let prio = if matches_counter { 0u8 } else { 1u8 };
    (prio, bp.specs.estimated_cost.max(live_due), bp.id.clone())
}

fn build_commission_candidates_json(world: &WorldV2, corp: &CorpState) -> Vec<serde_json::Value> {
    let (_tot_cap, free_cap) = capital_berth_counts(world, &corp.id);
    if free_cap == 0 {
        return Vec::new();
    }
    let mut out = Vec::new();
    for comm in world.governance.voyager_book.open_commissions.values() {
        if world.clock.day > comm.expires_day {
            continue;
        }
        let buyer_acc = match &comm.client {
            VoyagerCommissionClient::VoyagerHouse {
                house_id,
                polity_id,
            } => {
                if polity_id != &corp.host_polity_id {
                    let trade_open = world.charter.arms_export
                        && world
                            .polities
                            .get(&corp.host_polity_id)
                            .and_then(|hp| hp.diplomacy.get(polity_id))
                            .is_some_and(|d| matches!(d, DiplomaticState::TradePact));
                    if !trade_open {
                        continue;
                    }
                }
                AccountId::NobleHouse(house_id.clone())
            }
            VoyagerCommissionClient::NomadGuild { guild_id } => AccountId::NpcEco(guild_id.clone()),
        };
        if comm.offered_price <= Milli::ZERO
            || world.ledger.balance(&buyer_acc) < comm.offered_price
        {
            continue;
        }

        let matching_bp = corp
            .blueprints
            .values()
            .filter(|b| {
                b.specs.valid
                    && b.hull_class.yard_scale() == YardScale::Capital
                    && (comm.preferred_layout.chassis != BlockChassisTier::Titan
                        || b.block_layout.as_ref().map(|l| l.chassis)
                            == Some(BlockChassisTier::Titan))
            })
            .min_by(|a, b| a.specs.estimated_cost.cmp(&b.specs.estimated_cost));

        if let Some(bp) = matching_bp {
            let q = corp_industry::quote_with_advance(
                world,
                &corp.id,
                &bp.id,
                None,
                Some("house_deal"),
                JitProcurementChannel::AutoCheapest,
                comm.advance_tranche,
            );
            if !(q.valid || q.can_stage) || q.hq_blockaded {
                continue;
            }
            out.push(serde_json::json!({
                "commission_id": comm.commission_id,
                "has_matching_bp": true,
                "blueprint_id": bp.id,
                "est_due_milli": q.grand_total_cash_due.raw(),
                "offered_price_milli": comm.offered_price.raw(),
                "advance_tranche_milli": comm.advance_tranche.raw(),
            }));
        } else {
            let eval = crate::v2::ship_blocks::evaluate_macro_block_layout_with_data(&world.data_arc(), Some(corp), &comm.preferred_layout);
            let (_, mat_tot, _) = vic3_economy::jit_quote_materials_batch(
                world,
                &corp.id,
                &eval.synthesized_specs.material_bom,
                JitProcurementChannel::AutoCheapest,
                None,
            )
            .unwrap_or_default();
            out.push(serde_json::json!({
                "commission_id": comm.commission_id,
                "has_matching_bp": false,
                "blueprint_id": "",
                "est_due_milli": mat_tot.raw(),
                "offered_price_milli": comm.offered_price.raw(),
                "advance_tranche_milli": comm.advance_tranche.raw(),
            }));
        }
    }
    out
}

fn build_pitch_candidates_json(
    world: &WorldV2,
    corp: &CorpState,
    d_star: AiShipDoctrine,
    threat: &ObservedThreatVector,
    tech_bonuses: &[i64; 5],
    precomputed_bp_utils: Option<&BTreeMap<&str, i64>>,
) -> Vec<serde_json::Value> {
    let mut target_polities: Vec<&PolityState> = Vec::new();
    if let Some(hp) = world
        .polities
        .get(&corp.host_polity_id)
        .filter(|p| !p.defeated && p.id != VOID_SWARM_POLITY_ID)
    {
        target_polities.push(hp);
    }
    if world.charter.arms_export {
        if let Some(hp) = world.polities.get(&corp.host_polity_id) {
            for (other_id, dip) in &hp.diplomacy {
                if other_id != VOID_SWARM_POLITY_ID && matches!(dip, DiplomaticState::TradePact) {
                    if let Some(op) = world.polities.get(other_id).filter(|p| !p.defeated) {
                        target_polities.push(op);
                    }
                }
            }
        }
    }
    if target_polities.is_empty() {
        return Vec::new();
    }

    let data_arc = world.data_arc();
    let pol_res_extra = Milli(world.data().i64_at(
        "/ai/corp_doctrine_templates/design_and_sales/pitch_polity_reserve_extra_milli",
        800_000,
    ));

    // Pre-index active fleet best capability score & spendable cash ONCE per target polity!
    let target_pol_ids: BTreeSet<&str> = target_polities.iter().map(|p| p.id.as_str()).collect();
    let mut active_stats: BTreeMap<(&str, HullClass, bool), (u32, i128)> = BTreeMap::new();
    for sh in world.assets.ships.values() {
        if sh.hp_milli <= 0 {
            continue;
        }
        let OwnerId::Polity(ref pid) = sh.owner else {
            continue;
        };
        if !target_pol_ids.contains(pid.as_str()) {
            continue;
        }
        let score = ship_capability_score_with_data(&data_arc, &sh.specs);
        let e_any = active_stats
            .entry((pid.as_str(), sh.specs.hull_class, false))
            .or_insert((0, 0));
        e_any.0 += 1;
        if e_any.0 == 1 || score > e_any.1 {
            e_any.1 = score;
        }
        if is_ship_titan_chassis(world, &sh.id, &sh.blueprint_id) {
            let e_ti = active_stats
                .entry((pid.as_str(), sh.specs.hull_class, true))
                .or_insert((0, 0));
            e_ti.0 += 1;
            if e_ti.0 == 1 || score > e_ti.1 {
                e_ti.1 = score;
            }
        }
    }
    let pol_spendable_map: BTreeMap<&str, Milli> = target_polities
        .iter()
        .map(|tp| {
            let pol_reserve = crate::v2::public_finance::reserve(world, tp) + pol_res_extra;
            let spend = (world
                .ledger
                .balance(&AccountId::Polity(tp.id.clone()))
                - pol_reserve)
                .max(Milli::ZERO);
            (tp.id.as_str(), spend)
        })
        .collect();
    let mut sustain_cache: BTreeMap<(&str, crate::v2::types::YardScale, bool), bool> =
        BTreeMap::new();

    let mut out = Vec::new();
    for bp in corp.blueprints.values() {
        if bp.prototype_tested || !bp.specs.valid || !is_warship(bp.hull_class) {
            continue;
        }
        let scale = bp.hull_class.yard_scale();
        let berths = corp.assembly_yards.get(&scale).map(|y| y.berths).unwrap_or(0);
        if berths == 0 {
            continue;
        }
        let is_titan = bp
            .block_layout
            .as_ref()
            .is_some_and(|l| l.chassis == BlockChassisTier::Titan);
        let bp_doc = blueprint_doctrine_with_data(&data_arc, bp);
        let counter_u = precomputed_bp_utils
            .and_then(|m| m.get(bp.id.as_str()).copied())
            .unwrap_or_else(|| {
                evaluate_blueprint_counter_utility_bp_with_bundle(
                    &data_arc,
                    world.try_luts(),
                    bp_doc,
                    bp.block_eval.as_ref(),
                    &bp.specs,
                    threat,
                    tech_bonuses,
                )
            });
        let bp_cap_score = ship_capability_score_with_data(&data_arc, &bp.specs);
        let baseline_cap_score = {
            let base_specs = compute_frozen_blueprint_specs_for_data(
                world.data(),
                bp.hull_class,
                1,
                1,
                1,
                0,
                "proc_standard",
            );
            ship_capability_score_with_data(&data_arc, &base_specs)
        };

        for target_pol in &target_polities {
            let (active_same, ref_cap_score) = match active_stats
                .get(&(target_pol.id.as_str(), bp.hull_class, is_titan))
            {
                Some(&(cnt, best_sc)) if cnt > 0 => (cnt, best_sc),
                _ => (0, baseline_cap_score),
            };
            let gain_bp =
                (((bp_cap_score - ref_cap_score) * 10_000) / ref_cap_score.max(1)) as i64;

            let can_sustain = *sustain_cache
                .entry((target_pol.id.as_str(), scale, is_titan))
                .or_insert_with(|| {
                    evaluate_emergent_naval_sustainability(world, target_pol, scale, is_titan)
                        .can_sustain_additional_hull
                });
            if is_titan && !can_sustain {
                continue;
            }
            let p_kind = if !is_titan && active_same > 0 && !can_sustain {
                PitchKind::FleetModernizationRefit
            } else if !is_titan && active_same >= 2 {
                PitchKind::FleetModernizationRefit
            } else if can_sustain {
                PitchKind::NewHullProgram
            } else {
                continue;
            };

            let sched =
                compute_program_build_schedule(world, &corp.id, &target_pol.id, bp, p_kind);
            let pol_spendable = pol_spendable_map
                .get(target_pol.id.as_str())
                .copied()
                .unwrap_or(Milli::ZERO);

            out.push(serde_json::json!({
                "blueprint_id": bp.id,
                "target_polity_id": target_pol.id,
                "pitch_kind": p_kind.as_str(),
                "gain_bp": gain_bp,
                "is_counter_lego": bp.block_layout.is_some() && bp_doc == d_star,
                "is_titan": is_titan,
                "counter_utility_bp": counter_u,
                "monopoly_series_unit_price_milli": sched.monopoly_series_unit_price.raw(),
                "estimated_direct_cost_milli": sched.estimated_direct_cost.raw(),
                "polity_spendable_milli": pol_spendable.raw(),
            }));
        }
    }
    out
}

/// Monthly `PRM+` counter-meta LEGO blueprint synthesis, Admiralty prototype pitching,
/// in-port `RefitShipInteriorFitOut`, and `AcceptVoyagerOrNomadCommission` driven by
/// `corp_prm_and_capex_ai.lua::plan_prm_ship_design_and_sales`.
pub fn plan_corp_prm_plus_ship_design_and_sales_month(
    world: &WorldV2,
    corp: &CorpState,
) -> Vec<(Seat, SeatCommand)> {
    plan_corp_prm_plus_ship_design_and_sales_month_with_prm(world, corp, None)
}

pub(crate) fn plan_corp_prm_plus_ship_design_and_sales_month_with_prm(
    world: &WorldV2,
    corp: &CorpState,
    precomputed_prm: Option<&(ObservedThreatVector, PrmPlusRegretState)>,
) -> Vec<(Seat, SeatCommand)> {
    let mut cmds = Vec::new();
    let seat = Seat::Corp {
        corp_id: corp.id.clone(),
    };
    let data_arc = world.data_arc();

    let owned_prm;
    let (threat, prm) = match precomputed_prm {
        Some((t, p)) => (t, p),
        None => {
            owned_prm = evaluate_corp_prm_plus_from_world(world, corp);
            (&owned_prm.0, &owned_prm.1)
        }
    };
    let d_star = prm.chosen_doctrine;
    let tech_bonuses = compute_corp_own_doctrine_tech_bonuses_bp(world, corp);
    let cur_month = world.clock.month_index();
    let corp_cash = world.ledger.balance(&AccountId::Corp(corp.id.clone()));

    let small_berths = corp
        .assembly_yards
        .get(&YardScale::Small)
        .map(|y| y.berths)
        .unwrap_or(0);
    let med_berths = corp
        .assembly_yards
        .get(&YardScale::Medium)
        .map(|y| y.berths)
        .unwrap_or(0);
    let cap_berths = corp
        .assembly_yards
        .get(&YardScale::Capital)
        .map(|y| y.berths)
        .unwrap_or(0);

    let big_scale_min = world.data().i64_at(
        "/ai/corp_doctrine_templates/design_and_sales/scale_big_threshold_bp",
        16_000,
    ) as u32;
    let small_scale_max = world.data().i64_at(
        "/ai/corp_doctrine_templates/design_and_sales/scale_small_threshold_bp",
        8_000,
    ) as u32;

    let mut big_y_sum: i64 = 0;
    let mut big_cnt: i64 = 0;
    let mut small_y_sum: i64 = 0;
    let mut small_cnt: i64 = 0;
    for ds in corp.science.domain_states.values() {
        for o in ds.pool.all_observations() {
            if o.failure_code == 0 {
                if o.scale_bp >= i64::from(big_scale_min) {
                    big_y_sum += o.y_bp;
                    big_cnt += 1;
                } else if o.scale_bp <= i64::from(small_scale_max) {
                    small_y_sum += o.y_bp;
                    small_cnt += 1;
                }
            }
        }
    }

    let keel_gen = world
        .contracts
        .patent_ecosystem
        .effective_corp_frontier_gen_with_data(&corp.id, TechFrontier::KeelGravityMaterials, world.data());
    let any_hegemon_for_titan = cap_berths > 0
        && world.polities.values().any(|pol| {
            !pol.defeated
                && pol.id != VOID_SWARM_POLITY_ID
                && (pol.id == corp.host_polity_id
                    || (world.charter.arms_export
                        && world
                            .polities
                            .get(&corp.host_polity_id)
                            .and_then(|hp| hp.diplomacy.get(&pol.id))
                            .is_some_and(|d| matches!(d, DiplomaticState::TradePact))))
                && evaluate_emergent_naval_sustainability(world, pol, YardScale::Capital, true)
                    .can_sustain_additional_hull
        });

    let referenced_bp_ids: BTreeSet<String> = world
        .contracts
        .pitch_book
        .proposals
        .values()
        .filter(|p| p.corp_id == corp.id && p.stage.is_active_open())
        .map(|p| p.blueprint_id.clone())
        .chain(
            world
                .contracts
                .tenders
                .values()
                .filter_map(|t| t.corp_quote_blueprint_id.clone()),
        )
        .chain(corp.shipyard_jobs.iter().map(|j| j.blueprint_id.clone()))
        .collect();

    let improve_margin_bp = world.data().i64_at(
        "/ai/corp_doctrine_templates/design_and_sales/counter_utility_improve_margin_bp",
        450,
    );

    // 1. Synthesize available tier candidates and precompute ALL blueprint doctrines once.
    let mut tier_synth_list: Vec<(BlockChassisTier, MacroBlockLayout, MacroBlockEvaluation, bool)> =
        Vec::with_capacity(4);
    for tier in BlockChassisTier::ALL {
        let tier_avail = match tier {
            BlockChassisTier::Small => small_berths > 0,
            BlockChassisTier::Medium => med_berths > 0,
            BlockChassisTier::Capital => cap_berths > 0,
            BlockChassisTier::Titan => cap_berths > 0 && any_hegemon_for_titan,
        };
        if !tier_avail {
            continue;
        }
        let (cand_layout, cand_eval) =
            synthesize_doctrine_macro_layout(Some(world), Some(corp), tier, d_star);
        let valid = cand_eval.synthesized_specs.valid && cand_eval.structural.launch_safe;
        tier_synth_list.push((tier, cand_layout, cand_eval, valid));
    }

    let bp_doctrines: Vec<_> = corp
        .blueprints
        .values()
        .filter(|b| b.specs.valid)
        .map(|b| (b.id.as_str(), blueprint_doctrine_with_data(&data_arc, b), b))
        .collect();

    // Batch-evaluate counter-utility for ALL valid tier candidates + ALL valid existing blueprints in ONE Lua call!
    let mut batch_items: Vec<(
        AiShipDoctrine,
        Option<&MacroBlockEvaluation>,
        &crate::v2::types::FrozenShipSpecs,
    )> = Vec::with_capacity(tier_synth_list.len() + bp_doctrines.len());
    let mut tier_batch_idx: Vec<Option<usize>> = Vec::with_capacity(tier_synth_list.len());
    for (_, _, cand_eval, valid) in &tier_synth_list {
        if *valid {
            tier_batch_idx.push(Some(batch_items.len()));
            batch_items.push((d_star, Some(cand_eval), &cand_eval.synthesized_specs));
        } else {
            tier_batch_idx.push(None);
        }
    }
    let bp_batch_offset = batch_items.len();
    for &(_, bp_doc, b) in &bp_doctrines {
        batch_items.push((bp_doc, b.block_eval.as_ref(), &b.specs));
    }
    let batch_utils = evaluate_blueprint_counter_utilities_batch_with_bundle(
        &data_arc,
        world.try_luts(),
        &batch_items,
        threat,
        &tech_bonuses,
    );
    let mut bp_util_map: BTreeMap<&str, i64> = BTreeMap::new();
    let mut bp_doc_map: BTreeMap<&str, AiShipDoctrine> = BTreeMap::new();
    for (idx, &(bid, bp_doc, _)) in bp_doctrines.iter().enumerate() {
        bp_util_map.insert(bid, batch_utils[bp_batch_offset + idx]);
        bp_doc_map.insert(bid, bp_doc);
    }

    let mut synthesized_by_tier: BTreeMap<BlockChassisTier, MacroBlockLayout> = BTreeMap::new();
    let mut tier_candidates = serde_json::Map::new();
    for ((tier, cand_layout, _cand_eval, valid), b_idx_opt) in
        tier_synth_list.into_iter().zip(tier_batch_idx)
    {
        let new_util = b_idx_opt.map(|i| batch_utils[i]).unwrap_or(-50_000);

        let mut has_any_same_doc = false;
        let mut already_has_close_same_doc = false;
        let mut best_existing: Option<i64> = None;
        for b in corp.blueprints.values() {
            if !b.specs.valid || b.block_layout.is_none() || blueprint_chassis_tier(b) != tier {
                continue;
            }
            let b_doc = bp_doc_map
                .get(b.id.as_str())
                .copied()
                .unwrap_or_else(|| blueprint_doctrine_with_data(&data_arc, b));
            let b_util = bp_util_map.get(b.id.as_str()).copied().unwrap_or(-50_000);
            if b_doc == d_star {
                has_any_same_doc = true;
                if b_util + improve_margin_bp >= new_util {
                    already_has_close_same_doc = true;
                }
            }
            best_existing = Some(best_existing.map_or(b_util, |prev| prev.max(b_util)));
        }
        let overwrite_bp_id = corp
            .blueprints
            .values()
            .find(|b| {
                b.built_count == 0
                    && !b.prototype_tested
                    && b.block_layout.is_some()
                    && blueprint_chassis_tier(b) == tier
                    && bp_doc_map
                        .get(b.id.as_str())
                        .copied()
                        .unwrap_or_else(|| blueprint_doctrine_with_data(&data_arc, b))
                        != d_star
                    && !referenced_bp_ids.contains(&b.id)
            })
            .map(|b| b.id.clone())
            .unwrap_or_default();

        if valid {
            synthesized_by_tier.insert(tier, cand_layout);
        }
        tier_candidates.insert(
            chassis_slug(tier).to_string(),
            serde_json::json!({
                "valid": valid,
                "new_utility_bp": new_util,
                "has_existing_lego": best_existing.is_some(),
                "best_existing_utility_bp": best_existing.unwrap_or(-50_000),
                "has_any_same_doc": has_any_same_doc,
                "already_has_close_same_doc": already_has_close_same_doc,
                "overwrite_bp_id": overwrite_bp_id,
            }),
        );
    }

    let swarm_purged =
        world.governance.void_swarm.stage == crate::v2::void_swarm::VoidSwarmStage::Purged;
    let swarm_share_min = world.data().i64_at(
        "/ai/corp_doctrine_templates/design_and_sales/swarm_backup_share_bp",
        800,
    );
    let swarm_crisis_active = !swarm_purged
        && (threat.bio_swarm_share_bp >= swarm_share_min
            || world
                .polities
                .get(VOID_SWARM_POLITY_ID)
                .is_some_and(|p| !p.defeated && !p.fleets.is_empty()));
    let has_anti_swarm_bp = corp.blueprints.values().any(|b| {
        b.specs.valid
            && b.block_layout.is_some()
            && bp_doc_map
                .get(b.id.as_str())
                .copied()
                .unwrap_or_else(|| blueprint_doctrine_with_data(&data_arc, b))
                == AiShipDoctrine::AntiSwarmThermalSweeper
    });

    let has_open_pitch = world
        .contracts
        .pitch_book
        .proposals
        .values()
        .any(|p| p.corp_id == corp.id && p.stage.is_active_open());
    let pitch_candidates = if has_open_pitch {
        Vec::new()
    } else {
        build_pitch_candidates_json(
            world,
            corp,
            d_star,
            threat,
            &tech_bonuses,
            Some(&bp_util_map),
        )
    };
    let commission_candidates = build_commission_candidates_json(world, corp);
    let host_at_war = world
        .polities
        .get(&corp.host_polity_id)
        .is_some_and(|hp| {
            hp.diplomacy
                .values()
                .any(|d| matches!(d, DiplomaticState::War { .. }))
        });

    let ctx = serde_json::json!({
        "big_obs_cnt": big_cnt,
        "big_y_sum": big_y_sum,
        "small_obs_cnt": small_cnt,
        "small_y_sum": small_y_sum,
        "small_berths": small_berths,
        "med_berths": med_berths,
        "cap_berths": cap_berths,
        "keel_gen": keel_gen,
        "any_hegemon_for_titan": any_hegemon_for_titan,
        "chosen_doctrine": d_star.as_str(),
        "tier_candidates": tier_candidates,
        "swarm_crisis_active": swarm_crisis_active,
        "has_anti_swarm_bp": has_anti_swarm_bp,
        "bio_swarm_share_bp": threat.bio_swarm_share_bp,
        "host_at_war": host_at_war,
        "corp_cash_milli": corp_cash.raw(),
        "pitch_candidates": pitch_candidates,
        "commission_candidates": commission_candidates,
    });

    if let Ok(plan) = crate::v2::policy_host::eval_world_lua_policy(
        world,
        CORP_PRM_SCRIPT,
        "plan_prm_ship_design_and_sales",
        &ctx,
    ) {
        if let Some(designs) = plan.get("chosen_designs").and_then(|v| v.as_array()) {
            for d in designs {
                let Some(tier) = d
                    .get("chassis")
                    .and_then(|v| v.as_str())
                    .and_then(chassis_from_slug)
                else {
                    continue;
                };
                let doc = d
                    .get("doctrine")
                    .and_then(|v| v.as_str())
                    .and_then(AiShipDoctrine::from_slug)
                    .unwrap_or(d_star);
                let layout = if doc == d_star {
                    synthesized_by_tier.remove(&tier).or_else(|| {
                        let (l, ev) =
                            synthesize_doctrine_macro_layout(Some(world), Some(corp), tier, doc);
                        (ev.synthesized_specs.valid && ev.structural.launch_safe).then_some(l)
                    })
                } else {
                    let (l, ev) =
                        synthesize_doctrine_macro_layout(Some(world), Some(corp), tier, doc);
                    (ev.synthesized_specs.valid && ev.structural.launch_safe).then_some(l)
                };
                let Some(cand_layout) = layout else {
                    continue;
                };
                let overwrite_bp_id = d
                    .get("overwrite_bp_id")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .map(ToString::to_string);
                let tier_tag = match tier {
                    BlockChassisTier::Small => "轻舰",
                    BlockChassisTier::Medium => "巡洋",
                    BlockChassisTier::Capital => "主力",
                    BlockChassisTier::Titan => "泰坦",
                };
                let bp_name = format!("{}·{}{} M{}", corp.name, doc.code_tag(), tier_tag, cur_month);
                cmds.push((
                    seat.clone(),
                    SeatCommand::DesignMacroBlockBlueprint {
                        name: bp_name.chars().take(36).collect(),
                        layout: cand_layout,
                        blueprint_id: overwrite_bp_id,
                    },
                ));
            }
        }

        if plan.get("need_swarm_backup").and_then(|v| v.as_bool()) == Some(true) {
            if let Some(tier) = plan
                .get("swarm_backup_tier")
                .and_then(|v| v.as_str())
                .and_then(chassis_from_slug)
            {
                let (sw_layout, sw_eval) = synthesize_doctrine_macro_layout(
                    Some(world),
                    Some(corp),
                    tier,
                    AiShipDoctrine::AntiSwarmThermalSweeper,
                );
                if sw_eval.synthesized_specs.valid && sw_eval.structural.launch_safe {
                    let tier_tag = match tier {
                        BlockChassisTier::Small => "轻舰",
                        BlockChassisTier::Medium => "巡洋",
                        BlockChassisTier::Capital => "主力",
                        BlockChassisTier::Titan => "泰坦",
                    };
                    let bp_name = format!(
                        "{}·{}{} M{}",
                        corp.name,
                        AiShipDoctrine::AntiSwarmThermalSweeper.code_tag(),
                        tier_tag,
                        cur_month
                    );
                    cmds.push((
                        seat.clone(),
                        SeatCommand::DesignMacroBlockBlueprint {
                            name: bp_name.chars().take(36).collect(),
                            layout: sw_layout,
                            blueprint_id: None,
                        },
                    ));
                }
            }
        }

        if let Some(pitch) = plan.get("chosen_pitch").filter(|v| v.is_object()) {
            if let (Some(bp_id), Some(tp_id), Some(ask), Some(pk)) = (
                pitch.get("blueprint_id").and_then(|v| v.as_str()),
                pitch.get("target_polity_id").and_then(|v| v.as_str()),
                pitch.get("ask_prototype_price_milli").and_then(|v| v.as_i64()),
                pitch.get("pitch_kind").and_then(|v| v.as_str()),
            ) {
                cmds.push((
                    seat.clone(),
                    SeatCommand::PitchBlueprintToPolity {
                        blueprint_id: bp_id.to_string(),
                        target_polity_id: tp_id.to_string(),
                        ask_prototype_price: Milli(ask),
                        pitch_kind: pk.to_string(),
                    },
                ));
            }
        }

        if let Some(comm) = plan.get("chosen_commission").filter(|v| v.is_object()) {
            if let Some(cid) = comm.get("commission_id").and_then(|v| v.as_str()) {
                let bp_id = comm
                    .get("blueprint_id")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .map(ToString::to_string);
                cmds.push((
                    seat.clone(),
                    SeatCommand::AcceptVoyagerOrNomadCommission {
                        commission_id: cid.to_string(),
                        blueprint_id: bp_id,
                        existing_ship_id: None,
                    },
                ));
            }
        }
    }

    if corp.dividend_payable == Milli::ZERO {
        if let Some(refit_cmd) = select_in_port_counter_fitout_refit(world, corp, d_star, threat) {
            cmds.push((seat, refit_cmd));
        }
    }

    cmds
}

/// Inspect `open_commissions` for profitable high-margin Voyager House / Nomad Guild Ark commissions
/// via Layer-2 Lua (`corp_prm_and_capex_ai.lua::plan_prm_ship_design_and_sales`).
pub fn select_voyager_or_nomad_commission_command(
    world: &WorldV2,
    corp: &CorpState,
) -> Option<SeatCommand> {
    let commission_candidates = build_commission_candidates_json(world, corp);
    if commission_candidates.is_empty() {
        return None;
    }
    let corp_cash = world.ledger.balance(&AccountId::Corp(corp.id.clone()));
    let ctx = serde_json::json!({
        "corp_cash_milli": corp_cash.raw(),
        "commission_candidates": commission_candidates,
    });
    let plan = crate::v2::policy_host::eval_world_lua_policy(
        world,
        CORP_PRM_SCRIPT,
        "plan_prm_ship_design_and_sales",
        &ctx,
    )
    .ok()?;
    let comm = plan.get("chosen_commission").filter(|v| v.is_object())?;
    let cid = comm.get("commission_id").and_then(|v| v.as_str())?;
    let bp_id = comm
        .get("blueprint_id")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);
    Some(SeatCommand::AcceptVoyagerOrNomadCommission {
        commission_id: cid.to_string(),
        blueprint_id: bp_id,
        existing_ship_id: None,
    })
}

fn select_in_port_counter_fitout_refit(
    world: &WorldV2,
    corp: &CorpState,
    d_star: AiShipDoctrine,
    threat: &ObservedThreatVector,
) -> Option<SeatCommand> {
    if threat.total_observed_threat_power <= 0 || corp.receivership_active {
        return None;
    }
    let min_cash = Milli(world.data().i64_at(
        "/ai/corp_doctrine_templates/design_and_sales/in_port_refit_min_cash_milli",
        3_800_000,
    ));
    let corp_cash = world.ledger.balance(&AccountId::Corp(corp.id.clone()));
    if corp_cash < min_cash {
        return None;
    }
    let data_arc = world.data_arc();
    let corp_owner = OwnerId::Corp(corp.id.clone());

    for sh in world.assets.ships.values() {
        if sh.hp_milli <= 0 || sh.owner != corp_owner {
            continue;
        }
        let sys_id = match &sh.location {
            LocationId::System(s) | LocationId::Depot(s) => s,
            _ => continue,
        };
        if world
            .galaxy
            .systems
            .get(sys_id)
            .is_some_and(|s| s.blockaded_days > 0 || s.occupied_by.is_some())
        {
            continue;
        }
        let Some((layout, _eval)) = resolve_ship_macro_state(world, &sh.id) else {
            continue;
        };
        if classify_layout_doctrine_with_data(&data_arc, &layout) == d_star {
            continue;
        }

        let coords = crate::v2::ship_blocks::chassis_cell_catalog_with_data(world.data(), layout.chassis);
        let mut overrides = BTreeMap::new();
        for blk in &layout.blocks {
            if blk.span_rows != 1 || blk.span_cols != 1 {
                continue;
            }
            if blk.shell == HullShellKind::OpenMegaBay
                && matches!(
                    blk.fitout,
                    Some(FitOutKind::BulkCargoRacks | FitOutKind::StarCommercialPromenade)
                )
            {
                let cdef = &coords[blk.anchor_cell as usize];
                if d_star == AiShipDoctrine::BoardingAssaultCarrier && cdef.is_exterior_perimeter {
                    overrides.insert(blk.anchor_cell, FitOutKind::AssaultShuttleHangar);
                } else if matches!(
                    d_star,
                    AiShipDoctrine::AntiSwarmThermalSweeper | AiShipDoctrine::SpinalKineticKiter
                ) && cdef.is_spine
                    && FitOutKind::ShipboardComponentWorkshop.is_chassis_compatible_with_data(world.data(), layout.chassis)
                {
                    overrides.insert(blk.anchor_cell, FitOutKind::ShipboardComponentWorkshop);
                }
            }
        }
        if overrides.is_empty() {
            continue;
        }
        let mut trial = layout.clone();
        for (&cid, &fo) in &overrides {
            if let Some(b) = trial.blocks.iter_mut().find(|b| b.anchor_cell == cid) {
                b.fitout = Some(fo);
            }
        }
        let trial_eval = crate::v2::ship_blocks::evaluate_macro_block_layout_with_data(&world.data_arc(), Some(corp), &trial);
        let already_refitting = world
            .governance
            .timed_ops
            .ship_refits
            .iter()
            .any(|j| j.ship_id == sh.id);
        if !already_refitting && trial_eval.synthesized_specs.valid && trial_eval.structural.launch_safe {
            return Some(SeatCommand::RefitShipInteriorFitOut {
                ship_id: sh.id.clone(),
                cell_fitouts: overrides,
            });
        }
    }
    None
}

// ============================= 5. Workshop Line Mode & Slipway Bottleneck Scheduler =============================

/// Zero-Lua daily corporate game-theoretic checks (`DailyLuaCalls == 0`), driven 100% by
/// pre-baked `/daily_corp/*` rules from `scripts/v2/formulas/baked_ai.lua`.
pub fn react_corp_game_daily(world: &WorldV2, corp: &CorpState) -> Vec<(Seat, SeatCommand)> {
    react_corp_game_daily_with_pitches(world, corp, None)
}

pub(crate) fn react_corp_game_daily_with_pitches(
    world: &WorldV2,
    corp: &CorpState,
    pre_filtered_pitches: Option<&[&crate::v2::ship_pitch::BlueprintPitchProposal]>,
) -> Vec<(Seat, SeatCommand)> {
    let mut cmds = Vec::new();
    let seat = Seat::Corp {
        corp_id: corp.id.clone(),
    };

    cmds.extend(plan_layup_mooring_and_foreclosure_commands(world, corp));

    if pre_filtered_pitches.is_some_and(|s| s.is_empty())
        || world.contracts.pitch_book.proposals.is_empty()
    {
        return cmds;
    }

    let luts = world.luts();
    let pol_buf = Milli(luts.rule_i64("/daily_corp/rect_polity_buffer_milli", 600_000));
    let corp_buf = Milli(luts.rule_i64("/daily_corp/rect_corp_buffer_milli", 400_000));
    let share_min = luts.rule_i64("/daily_corp/rect_share_min_bp", 3_000);
    let share_max = luts.rule_i64("/daily_corp/rect_share_max_bp", 8_000);

    let corp_cash = world.ledger.balance(&AccountId::Corp(corp.id.clone()));
    let mut process_prop = |prop: &crate::v2::ship_pitch::BlueprintPitchProposal| {
        if prop.corp_id != corp.id {
            return;
        }
        match &prop.stage {
            PitchStage::RectificationOffered { rect_cost, .. } => {
                let pol_bal = world
                    .ledger
                    .balance(&AccountId::Polity(prop.target_polity_id.clone()));
                let crown_share = rect_cost
                    .mul_bp_floor((prop.cost_overrun_share_bp as i64).clamp(share_min, share_max));
                if pol_bal >= crown_share + pol_buf && corp_cash + crown_share >= *rect_cost + corp_buf
                {
                    cmds.push((
                        seat.clone(),
                        SeatCommand::SettleSeaTrialCalibration {
                            pitch_id: prop.id.clone(),
                            action: "fund_block_1a_rectification".into(),
                        },
                    ));
                } else {
                    cmds.push((
                        seat.clone(),
                        SeatCommand::SettleSeaTrialCalibration {
                            pitch_id: prop.id.clone(),
                            action: "accept_adjusted_budget".into(),
                        },
                    ));
                }
            }
            PitchStage::RedlineFailed { .. } if !prop.merchant_converted => {
                cmds.push((
                    seat.clone(),
                    SeatCommand::SettleSeaTrialCalibration {
                        pitch_id: prop.id.clone(),
                        action: "convert_failed_hull_to_merchant".into(),
                    },
                ));
            }
            PitchStage::SeaTrialCompleted { outcome, .. } => {
                let lord_is_human = world
                    .polities
                    .get(&prop.target_polity_id)
                    .is_some_and(|p| matches!(p.controller, ControllerKind::Human { .. }));
                if lord_is_human
                    && matches!(outcome, SeaTrialOutcome::SafetyRedlineFailed)
                    && !prop.merchant_converted
                {
                    cmds.push((
                        seat.clone(),
                        SeatCommand::SettleSeaTrialCalibration {
                            pitch_id: prop.id.clone(),
                            action: "convert_failed_hull_to_merchant".into(),
                        },
                    ));
                }
            }
            _ => {}
        }
    };
    if let Some(pitches) = pre_filtered_pitches {
        for prop in pitches {
            process_prop(prop);
        }
    } else {
        for prop in world.contracts.pitch_book.proposals.values() {
            process_prop(prop);
        }
    }

    cmds
}

/// Scan `corp.shipyard_jobs` for stalled `RollingMilestone` builds using `/daily_corp/*` rules
/// from `baked_ai.lua` (`DailyLuaCalls == 0`).
pub fn plan_layup_mooring_and_foreclosure_commands(
    world: &WorldV2,
    corp: &CorpState,
) -> Vec<(Seat, SeatCommand)> {
    let mut cmds = Vec::new();
    let seat = Seat::Corp {
        corp_id: corp.id.clone(),
    };
    let luts = world.luts();
    let layup_hold_days = luts.rule_i64("/daily_corp/layup_hold_days", 90).max(1) as u32;
    let foreclose_hold_days = luts.rule_i64("/daily_corp/foreclose_hold_days", 1_080).max(1) as u32;
    let resume_pol_buf =
        Milli(luts.rule_i64("/daily_corp/layup_resume_polity_buffer_milli", 300_000));

    let mut free_by_scale: BTreeMap<YardScale, u32> = BTreeMap::new();
    for sc in YardScale::ALL {
        let berths = corp.assembly_yards.get(&sc).map(|y| y.berths).unwrap_or(0);
        let busy = corp
            .shipyard_jobs
            .iter()
            .filter(|j| !j.is_in_layup_mooring() && j.yard_scale.unwrap_or(sc) == sc)
            .count() as u32;
        free_by_scale.insert(sc, berths.saturating_sub(busy));
    }

    for job in &corp.shipyard_jobs {
        if job.settlement_mode != SettlementMode::RollingMilestone {
            continue;
        }
        let Some(ref sched) = job.milestone_schedule else {
            continue;
        };
        let scale = job.yard_scale.unwrap_or(YardScale::Small);

        if !sched.in_layup_mooring {
            if sched.funding_hold && sched.funding_hold_days >= layup_hold_days {
                cmds.push((
                    seat.clone(),
                    SeatCommand::MoveBuildJobToLayupMooring {
                        job_id: job.id.clone(),
                        resume_to_slipway: false,
                    },
                ));
                *free_by_scale.entry(scale).or_insert(0) += 1;
            }
        } else if sched.funding_hold_days >= foreclose_hold_days {
            cmds.push((
                seat.clone(),
                SeatCommand::ForecloseLayupHull {
                    job_id: job.id.clone(),
                },
            ));
        } else if free_by_scale.get(&scale).copied().unwrap_or(0) > 0 && !sched.stages.is_empty() {
            let cur_idx = (sched.current_stage as usize).min(sched.stages.len() - 1);
            let st = &sched.stages[cur_idx];
            let stage_need = st.material_pass_through + st.service_fee;
            let buyer_can_fund = job
                .contract_id
                .as_ref()
                .and_then(|cid| world.contracts.procurements.get(cid))
                .and_then(|pc| world.polities.get(&pc.buyer_polity))
                .is_some_and(|pol| {
                    let bal = world.ledger.balance(&AccountId::Polity(pol.id.clone()));
                    let res = crate::v2::public_finance::reserve(world, pol);
                    st.funded || bal >= stage_need + res + resume_pol_buf
                });
            if buyer_can_fund {
                *free_by_scale.entry(scale).or_insert(0) -= 1;
                cmds.push((
                    seat.clone(),
                    SeatCommand::MoveBuildJobToLayupMooring {
                        job_id: job.id.clone(),
                        resume_to_slipway: true,
                    },
                ));
            }
        }
    }

    cmds
}

fn jit_channel_slug(ch: JitProcurementChannel) -> &'static str {
    match ch {
        JitProcurementChannel::AutoCheapest => "auto_cheapest",
        JitProcurementChannel::DomesticOnly => "domestic_only",
        JitProcurementChannel::InternationalOnly => "international_only",
    }
}

fn jit_channel_from_slug(s: &str) -> Option<JitProcurementChannel> {
    match s {
        "auto_cheapest" => Some(JitProcurementChannel::AutoCheapest),
        "domestic_only" => Some(JitProcurementChannel::DomesticOnly),
        "international_only" => Some(JitProcurementChannel::InternationalOnly),
        _ => None,
    }
}

/// Compare all 3 `JitProcurementChannel`s via `quote_ship_build_jit` and pick the optimal channel
/// via Layer-2 Lua (`corp_prm_and_capex_ai.lua::choose_optimal_jit_channel`).
pub fn choose_optimal_jit_channel(
    world: &WorldV2,
    corp_id: &str,
    blueprint_id: &str,
    contract_id: Option<&str>,
    deployment_mode: Option<&str>,
) -> (JitProcurementChannel, ShipBuildQuoteV2) {
    let channels = [
        JitProcurementChannel::AutoCheapest,
        JitProcurementChannel::DomesticOnly,
        JitProcurementChannel::InternationalOnly,
    ];
    let mut quotes: Vec<(JitProcurementChannel, ShipBuildQuoteV2)> = Vec::with_capacity(3);
    let mut cands_json = Vec::with_capacity(3);

    for ch in channels {
        let q = quote_ship_build_jit(world, corp_id, blueprint_id, contract_id, deployment_mode, ch);
        cands_json.push(serde_json::json!({
            "channel": jit_channel_slug(ch),
            "hq_blockaded": q.hq_blockaded,
            "valid": q.valid,
            "can_stage": q.can_stage,
            "grand_total_cash_due_milli": q.grand_total_cash_due.raw(),
            "estimated_build_days": q.estimated_build_days,
        }));
        quotes.push((ch, q));
    }

    let ctx = serde_json::json!({ "channels": cands_json });
    if let Ok(val) = crate::v2::policy_host::eval_world_lua_policy(
        world,
        CORP_PRM_SCRIPT,
        "choose_optimal_jit_channel",
        &ctx,
    ) {
        if val.get("found").and_then(|v| v.as_bool()) == Some(true) {
            if let Some(chosen) = val
                .get("channel")
                .and_then(|v| v.as_str())
                .and_then(jit_channel_from_slug)
            {
                if let Some(idx) = quotes.iter().position(|(c, _)| *c == chosen) {
                    return quotes.swap_remove(idx);
                }
            }
        }
    }

    quotes.into_iter().next().expect("3 channels quoted")
}

fn blueprint_matches_rfq_spec(bp: &BlueprintV2, spec: &RfqSpec) -> bool {
    bp.specs.valid
        && bp.hull_class == spec.hull_class
        && bp.specs.armor_milli >= spec.min_armor_milli
        && bp.specs.firepower_milli >= spec.min_firepower_milli
        && bp.specs.delta_v_milli >= spec.min_delta_v_milli
        && (spec.max_crew_nominal == 0 || bp.specs.crew_nominal <= spec.max_crew_nominal)
}

fn collect_workshop_queue_facts_json(
    world: &WorldV2,
    corp: &CorpState,
) -> (usize, Vec<serde_json::Value>) {
    let mut sku_hulls_by_shop: BTreeMap<String, BTreeMap<String, u32>> = BTreeMap::new();
    let mut total_hulls_by_shop: BTreeMap<String, u32> = BTreeMap::new();
    let mut bespoke_hulls_by_shop: BTreeMap<String, u32> = BTreeMap::new();
    let mut proc_counts_by_shop: BTreeMap<String, BTreeMap<String, u32>> = BTreeMap::new();
    let mut distinct_bps: BTreeSet<String> = BTreeSet::new();
    let mut job_ids_seen: BTreeSet<String> = BTreeSet::new();

    let mut record_bp_hulls = |bp: &BlueprintV2, hulls: u32, is_bespoke: bool| {
        if hulls == 0 {
            return;
        }
        distinct_bps.insert(bp.id.clone());
        let mut touched_shops = BTreeSet::new();
        let mut part_entries: BTreeMap<String, u32> = bp.specs.part_bom.clone();
        for sl in &bp.slots {
            *part_entries.entry(sl.component_id.clone()).or_insert(0) += 1;
        }
        if part_entries.is_empty() {
            for base_cid in [
                "comp_gen0_thruster",
                "comp_gen0_reactor",
                "comp_gen0_armor",
                "comp_gen0_avionics",
            ] {
                if corp.science.components.contains_key(base_cid) {
                    part_entries.insert(base_cid.to_string(), 1);
                }
            }
            let role_cid = if is_warship(bp.hull_class) {
                "comp_gen0_railgun"
            } else {
                "comp_gen0_cargo"
            };
            if corp.science.components.contains_key(role_cid) {
                part_entries.insert(role_cid.to_string(), 1);
            }
        }
        for comp_id in part_entries.keys() {
            let Some(comp) = corp.science.components.get(comp_id) else {
                continue;
            };
            if comp.stage != ComponentDevStage::Certified {
                continue;
            }
            let wid = comp.category.workshop_id().to_string();
            *sku_hulls_by_shop
                .entry(wid.clone())
                .or_default()
                .entry(comp_id.clone())
                .or_insert(0) += hulls;
            touched_shops.insert(wid);
        }
        for wid in touched_shops {
            *total_hulls_by_shop.entry(wid.clone()).or_insert(0) += hulls;
            if is_bespoke {
                *bespoke_hulls_by_shop.entry(wid.clone()).or_insert(0) += hulls;
            }
            *proc_counts_by_shop
                .entry(wid)
                .or_default()
                .entry(bp.process_id.clone())
                .or_insert(0) += hulls;
        }
    };

    for job in &corp.shipyard_jobs {
        if job.is_in_layup_mooring() {
            continue;
        }
        job_ids_seen.insert(job.id.clone());
        if let Some(bp) = job
            .frozen_blueprint
            .as_ref()
            .or_else(|| corp.blueprints.get(&job.blueprint_id))
        {
            let is_titan = bp
                .block_layout
                .as_ref()
                .is_some_and(|l| l.chassis == BlockChassisTier::Titan);
            let is_bespoke = job.is_prototype_trial || is_titan;
            record_bp_hulls(bp, 1, is_bespoke);
        }
    }

    for pc in world.contracts.procurements.values() {
        if pc.seller_id != corp.id || pc.status != ProcurementStatus::Active {
            continue;
        }
        let queued = pc
            .lots
            .iter()
            .filter(|l| l.status == DeliveryLotStatus::Queued && l.build_job_id.is_none())
            .count() as u32;
        if queued > 0 {
            if let Some(bp) = pc
                .blueprint_id
                .as_ref()
                .and_then(|bid| corp.blueprints.get(bid))
            {
                record_bp_hulls(bp, queued, false);
            }
        }
    }

    for tender in world.contracts.tenders.values() {
        if !matches!(tender.status, RfqStatus::Open | RfqStatus::CorpQuoted)
            || tender.spec.deadline_day <= world.clock.day
            || tender.buyer_polity != corp.host_polity_id
        {
            continue;
        }
        let bp_opt = tender
            .corp_quote_blueprint_id
            .as_ref()
            .and_then(|bid| corp.blueprints.get(bid))
            .or_else(|| {
                corp.blueprints
                    .values()
                    .filter(|b| blueprint_matches_rfq_spec(b, &tender.spec))
                    .min_by(|a, b| a.specs.estimated_cost.cmp(&b.specs.estimated_cost))
            });
        if let Some(bp) = bp_opt {
            record_bp_hulls(bp, tender.spec.quantity, false);
        }
    }

    for task in &corp.workshop_tasks {
        if task.completed_labor >= task.total_labor || job_ids_seen.contains(&task.ship_job_id) {
            continue;
        }
        if let Some(comp) = corp.science.components.get(&task.component_id) {
            if comp.stage == ComponentDevStage::Certified {
                let wid = comp.category.workshop_id().to_string();
                *sku_hulls_by_shop
                    .entry(wid.clone())
                    .or_default()
                    .entry(task.component_id.clone())
                    .or_insert(0) += 1;
                *total_hulls_by_shop.entry(wid).or_insert(0) += 1;
            }
        }
    }

    let active_refits_cnt = world
        .contracts
        .pitch_book
        .refit_jobs
        .values()
        .filter(|r| r.corp_id == corp.id)
        .count() as u32;
    if active_refits_cnt > 0 {
        for wid in corp.workshops.keys() {
            *bespoke_hulls_by_shop.entry(wid.clone()).or_insert(0) += active_refits_cnt;
        }
    }

    let wf_eff = corp_industry::compute_corp_workforce_efficiency_bp(world, corp);
    let mut workshops_json = Vec::with_capacity(corp.workshops.len());
    for (wid, w) in &corp.workshops {
        let mut ranked_skus: Vec<(String, u32)> = sku_hulls_by_shop
            .get(wid)
            .map(|m| m.iter().map(|(k, &v)| (k.clone(), v)).collect())
            .unwrap_or_default();
        ranked_skus.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

        let has_unassigned_active = ranked_skus
            .iter()
            .any(|(cid, cnt)| *cnt > 0 && !w.assigned_component_ids.contains(cid));
        let ranked_json: Vec<serde_json::Value> = ranked_skus
            .into_iter()
            .map(|(id, count)| serde_json::json!({ "id": id, "count": count }))
            .collect();

        let best_proc = proc_counts_by_shop
            .get(wid)
            .and_then(|pm| {
                pm.iter()
                    .filter(|(pid, _)| crate::v2::corp_science::is_process_unlocked_with_data(world.data(), &corp.science, &corp.unlocked_tags, pid))
                    .max_by(|a, b| a.1.cmp(b.1).then_with(|| b.0.cmp(a.0)))
                    .map(|(pid, _)| pid.clone())
            })
            .unwrap_or_else(|| "proc_standard".to_string());
        let fallback_proc =
            if crate::v2::corp_science::is_process_unlocked_with_data(world.data(), &corp.science, &corp.unlocked_tags, &w.specialized_process) {
                w.specialized_process.clone()
            } else {
                "proc_standard".to_string()
            };

        let mut sorted_assigned = w.assigned_component_ids.clone();
        sorted_assigned.sort();

        let rem_labor: u32 = corp
            .workshop_tasks
            .iter()
            .filter(|t| &t.workshop_id == wid)
            .map(|t| t.total_labor.saturating_sub(t.completed_labor))
            .sum();
        let daily = crate::v2::corp_industry::workshop_effective_daily_labor_with_bundle(world.data(), world.try_luts(), corp, w, wf_eff).max(1);
        let wait_days = rem_labor.div_ceil(daily);

        let mode_slug = match w.line_mode {
            ProductionLineMode::FlexibleJobShop => "flexible_job_shop",
            ProductionLineMode::DedicatedFlowLine => "dedicated_flow_line",
            ProductionLineMode::OemOutsource => "oem_outsource",
        };

        workshops_json.push(serde_json::json!({
            "id": wid,
            "level": w.level,
            "upgrading": corp.infra_build_queue.iter().any(|j|matches!(&j.kind,
                super::types::CorpInfraBuildKind::WorkshopUpgrade{workshop_id,..} if workshop_id==wid)),
            "retool_days_left": w.retool_days_left,
            "line_mode": mode_slug,
            "assigned_component_ids": sorted_assigned,
            "ranked_skus": ranked_json,
            "total_hulls": total_hulls_by_shop.get(wid).copied().unwrap_or(0),
            "bespoke_hulls": bespoke_hulls_by_shop.get(wid).copied().unwrap_or(0),
            "has_unassigned_active": has_unassigned_active,
            "best_process": best_proc,
            "fallback_process": fallback_proc,
            "wait_days": wait_days,
        }));
    }

    (distinct_bps.len(), workshops_json)
}

fn decode_line_commands(seat: &Seat, plan: &serde_json::Value) -> Vec<(Seat, SeatCommand)> {
    let mut cmds = Vec::new();
    let Some(arr) = plan.get("line_commands").and_then(|v| v.as_array()) else {
        return cmds;
    };
    for item in arr {
        let Some(wid) = item.get("workshop_id").and_then(|v| v.as_str()) else {
            continue;
        };
        let line_mode = match item.get("line_mode").and_then(|v| v.as_str()) {
            Some("dedicated_flow_line") => ProductionLineMode::DedicatedFlowLine,
            _ => ProductionLineMode::FlexibleJobShop,
        };
        let specialized_process = item
            .get("specialized_process")
            .and_then(|v| v.as_str())
            .unwrap_or("proc_standard")
            .to_string();
        let assigned_component_ids: Vec<String> = item
            .get("assigned_component_ids")
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(ToString::to_string))
                    .collect()
            })
            .unwrap_or_default();
        cmds.push((
            seat.clone(),
            SeatCommand::ConfigureProductionLine {
                workshop_id: wid.to_string(),
                line_mode,
                specialized_process,
                assigned_component_ids,
            },
        ));
    }
    cmds
}

/// Evaluate `DedicatedFlowLine` vs `FlexibleJobShop` across all 7 component workshops via
/// Layer-2 Lua (`corp_prm_and_capex_ai.lua::plan_workshop_and_capex`).
pub fn plan_workshop_production_line_commands(
    world: &WorldV2,
    corp: &CorpState,
    avail_cash: &mut Milli,
) -> Vec<(Seat, SeatCommand)> {
    let seat = Seat::Corp {
        corp_id: corp.id.clone(),
    };
    let (distinct_cnt, workshops_json) = collect_workshop_queue_facts_json(world, corp);
    let line_floor = world.data().i64_at(
        "/ai/corp_doctrine_templates/production_and_capex/line_retool_floor_milli",
        620_000,
    );
    let ctx = serde_json::json!({
        "only_lines": true,
        "corp_cash_milli": avail_cash.raw().saturating_add(line_floor),
        "reserved_cash_milli": 0,
        "distinct_bps_count": distinct_cnt,
        "workshops": workshops_json,
    });
    if let Ok(plan) = crate::v2::policy_host::eval_world_lua_policy(
        world,
        CORP_PRM_SCRIPT,
        "plan_workshop_and_capex",
        &ctx,
    ) {
        if let Some(rem) = plan.get("remaining_line_cash_milli").and_then(|v| v.as_i64()) {
            *avail_cash = Milli(rem.max(0));
        }
        return decode_line_commands(&seat, &plan);
    }
    Vec::new()
}

/// Monthly capacity, workshop upgrade, tooling improvement, and layup scheduler via
/// `corp_prm_and_capex_ai.lua::plan_workshop_and_capex`.
pub fn plan_corp_production_and_capacity_month(
    world: &WorldV2,
    corp: &CorpState,
    weights: &V2AiWeights,
    reserved_cash: &mut Milli,
) -> Vec<(Seat, SeatCommand)> {
    let mut cmds = Vec::new();
    let seat = Seat::Corp {
        corp_id: corp.id.clone(),
    };
    let corp_cash = world.ledger.balance(&AccountId::Corp(corp.id.clone()));

    cmds.extend(plan_layup_mooring_and_foreclosure_commands(world, corp));
    if corp.receivership_active || corp.dividend_payable > Milli::ZERO {
        return cmds;
    }

    let (distinct_cnt, workshops_json) = collect_workshop_queue_facts_json(world, corp);
    let small_berths = corp
        .assembly_yards
        .get(&YardScale::Small)
        .map(|y| y.berths)
        .unwrap_or(0);
    let med_berths = corp
        .assembly_yards
        .get(&YardScale::Medium)
        .map(|y| y.berths)
        .unwrap_or(0);
    let cap_berths = corp
        .assembly_yards
        .get(&YardScale::Capital)
        .map(|y| y.berths)
        .unwrap_or(0);

    let has_cap_demand = !world.governance.voyager_book.open_commissions.is_empty()
        || world.contracts.tenders.values().any(|t| {
            t.status == RfqStatus::Open
                && t.spec.hull_class.yard_scale() == YardScale::Capital
                && t.buyer_polity == corp.host_polity_id
        });
    let active_small_jobs = corp
        .shipyard_jobs
        .iter()
        .filter(|j| !j.is_in_layup_mooring() && j.yard_scale == Some(YardScale::Small))
        .count();

    let mut tooling_candidates = Vec::new();
    for entry in &world.data().workshops_and_yards.tooling_catalog {
        if corp.unlocked_tooling.contains(&entry.id) || corp.infra_build_queue.iter().any(|j| matches!(&j.kind,
            super::types::CorpInfraBuildKind::ToolingInstall{tooling_id} if tooling_id==&entry.id)) {
            continue;
        }
        let mut mat_demands = BTreeMap::new();
        mat_demands.insert(
            entry.material_id.to_string(),
            Milli::from_int(entry.material_qty),
        );
        if let Ok((lines, est_mat, _)) = vic3_economy::jit_quote_materials_batch(
            world,
            &corp.id,
            &mat_demands,
            JitProcurementChannel::AutoCheapest,
            None,
        ) {
            let blocked = lines.iter().any(|l| l.channel == "blocked");
            let tot_cost = Milli::from_int(entry.cash_cost_cr) + est_mat;
            tooling_candidates.push(serde_json::json!({
                "id": entry.id,
                "blocked": blocked,
                "total_cost_milli": tot_cost.raw(),
            }));
        }
    }

    let ctx = serde_json::json!({
        "only_lines": false,
        "corp_cash_milli": corp_cash.raw(),
        "reserved_cash_milli": reserved_cash.raw(),
        "corp_expand_cash_milli": weights.corp_expand_cash_milli,
        "cur_month": world.clock.month_index(),
        "distinct_bps_count": distinct_cnt,
        "workshops": workshops_json,
        "small_berths": small_berths,
        "med_berths": med_berths,
        "cap_berths": cap_berths,
        "pending_cap": super::work_orders::pending_berths(world,corp,YardScale::Capital),
        "pending_med": super::work_orders::pending_berths(world,corp,YardScale::Medium),
        "pending_small": super::work_orders::pending_berths(world,corp,YardScale::Small),
        "has_cap_demand": has_cap_demand,
        "active_small_jobs": active_small_jobs,
        "cap_capex_milli": Milli::from_int(YardScale::Capital.expand_capex_trade_with_data(world.data())).raw(),
        "med_capex_milli": Milli::from_int(YardScale::Medium.expand_capex_trade_with_data(world.data())).raw(),
        "small_capex_milli": Milli::from_int(YardScale::Small.expand_capex_trade_with_data(world.data())).raw(),
        "tooling_candidates": tooling_candidates,
    });

    if let Ok(plan) = crate::v2::policy_host::eval_world_lua_policy(
        world,
        CORP_PRM_SCRIPT,
        "plan_workshop_and_capex",
        &ctx,
    ) {
        cmds.extend(decode_line_commands(&seat, &plan));
        if let Some(scale_slug) = plan
            .get("expand_yard_scale")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
        {
            let scale = match scale_slug {
                "capital" => Some(YardScale::Capital),
                "medium" => Some(YardScale::Medium),
                "small" => Some(YardScale::Small),
                _ => None,
            };
            if let Some(sc) = scale.filter(|&s| super::work_orders::pending_berths(world,corp,s)==0) {
                cmds.push((seat.clone(), SeatCommand::ExpandAssemblyYard { scale: sc }));
            }
        }
        if let Some(wid) = plan
            .get("upgrade_workshop_id")
            .and_then(|v| v.as_str())
            .filter(|wid| !corp.infra_build_queue.iter().any(|j| matches!(&j.kind, super::types::CorpInfraBuildKind::WorkshopUpgrade{workshop_id,..} if workshop_id==*wid)))
            .filter(|s| !s.is_empty())
        {
            cmds.push((
                seat.clone(),
                SeatCommand::UpgradeWorkshop {
                    workshop_id: wid.to_string(),
                },
            ));
        }
        if let Some(tid) = plan
            .get("unlock_tooling_id")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
        {
            cmds.push((
                seat,
                SeatCommand::UnlockToolingImprovement {
                    tooling_id: tid.to_string(),
                },
            ));
        }
        if let Some(res_milli) = plan.get("reserved_cash_milli").and_then(|v| v.as_i64()) {
            *reserved_cash = Milli(res_milli.max(reserved_cash.raw()));
        }
    }

    cmds
}

// ============================= 6. 7-MegaCorp Comparative-Advantage R&D, Patents & Vendors =============================

fn build_frontier_scoring_ctx_json(
    world: &WorldV2,
    corp: &CorpState,
    chosen_ship_doctrine: AiShipDoctrine,
) -> serde_json::Value {
    let [doc_f1, doc_f2] = chosen_ship_doctrine.primary_frontiers();

    let mut owned_planets_json = Vec::new();
    for pl in world.galaxy.planets.values() {
        if pl.owner_polity.as_deref() != Some(corp.host_polity_id.as_str()) {
            continue;
        }
        let e = &pl.endowment;
        let star_class = world
            .galaxy
            .systems
            .get(&pl.system_id)
            .map(|s| s.star_class.as_str())
            .unwrap_or("");
        let mut firms_json = Vec::with_capacity(pl.dev.firms.len());
        for fm in pl.dev.firms.values() {
            let sector_slug = match fm.sector {
                FirmSector::Mining => "mining",
                FirmSector::HeavyAlloy => "heavy_alloy",
                FirmSector::HiTech => "hi_tech",
                FirmSector::LuxuryAtelier => "luxury_atelier",
                FirmSector::RareGas => "rare_gas",
                FirmSector::EnergyGrid => "energy_grid",
                FirmSector::AgriFood => "agri_food",
                FirmSector::LightConsumer => "light_consumer",
                FirmSector::MachineWorks => "machine_works",
                FirmSector::OrdnanceWorks => "ordnance_works",
                FirmSector::AiCompute => "ai_compute",
            };
            firms_json.push(serde_json::json!({
                "sector": sector_slug,
                "installed_scale_milli": fm.installed_scale.raw(),
            }));
        }
        owned_planets_json.push(serde_json::json!({
            "planet_class": pl.planet_class,
            "star_class": star_class,
            "mineral_flow_milli": e.mineral_flow_cap.raw(),
            "mineral_grade_bp": e.mineral_grade_bp,
            "rare_gas_flow_milli": e.rare_gas_flow_cap.raw(),
            "rare_gas_grade_bp": e.rare_gas_grade_bp,
            "energy_flow_milli": e.energy_flow_cap.raw(),
            "energy_grade_bp": e.energy_grade_bp,
            "agri_flow_milli": e.agri_flow_cap.raw(),
            "agri_grade_bp": e.agri_grade_bp,
            "firms": firms_json,
        }));
    }

    let mut market_prices_map = serde_json::Map::new();
    for res in [
        "alloys",
        "composites",
        "rare_gas",
        "energy",
        "superconductors",
        "luxury_goods",
        "armor_plate",
        "food",
        "consumer_goods",
    ] {
        let base = world
            .markets
            .international
            .base_prices
            .get(res)
            .copied()
            .unwrap_or_else(|| vic3_economy::default_base_price_with_data(world.data(), res))
            .raw()
            .max(1);
        let dom = vic3_economy::domestic_price(world, &corp.host_polity_id, res)
            .raw()
            .max(1);
        market_prices_map.insert(
            res.to_string(),
            serde_json::json!({
                "base_milli": base,
                "dom_milli": dom,
            }),
        );
    }

    let book = &world.contracts.patent_ecosystem;
    let plan_opt = book.corp_rd_plans.get(&corp.id);

    let mut civ_demand_by_frontier: BTreeMap<TechFrontier, i64> = BTreeMap::new();
    for st in book.civilian_demand.by_polity.values() {
        *civ_demand_by_frontier
            .entry(TechFrontier::MagneticTorchPropulsion)
            .or_insert(0) += (st.target_hauling_hulls + st.target_survey_hulls) as i64;
        *civ_demand_by_frontier
            .entry(TechFrontier::KeelGravityMaterials)
            .or_insert(0) += (st.target_hauling_hulls + st.target_mining_hulls) as i64;
        *civ_demand_by_frontier
            .entry(TechFrontier::HeavyNavalOrdnance)
            .or_insert(0) += st.target_mining_hulls as i64;
        *civ_demand_by_frontier
            .entry(TechFrontier::ThermalSuperconductors)
            .or_insert(0) += st.target_solar_hulls as i64;
        *civ_demand_by_frontier
            .entry(TechFrontier::ClosedLoopBiosphere)
            .or_insert(0) += st.target_solar_hulls as i64;
        *civ_demand_by_frontier
            .entry(TechFrontier::FireControlSupercomputing)
            .or_insert(0) += st.target_survey_hulls as i64;
    }

    let mut frontiers_map = serde_json::Map::new();
    for f in TechFrontier::ALL {
        let own_prog = plan_opt.and_then(|p| p.frontiers.get(&f));
        let own_gen = own_prog.map(|p| p.own_gen).unwrap_or(1);

        let mut local_primary = 0i64;
        let mut local_secondary = 0i64;
        let mut vendor_gen_lead_sum = 0i64;

        for v in book.vendors.values() {
            if v.home_polity_id == corp.host_polity_id {
                if v.primary_frontier == f {
                    local_primary += 1;
                } else if v.secondary_frontier == Some(f) {
                    local_secondary += 1;
                }
            }
            if !v.embargo_foreign && v.serves_frontier(f) && v.tech_gen > own_gen {
                vendor_gen_lead_sum += i64::from(v.tech_gen - own_gen);
            }
        }

        let active_rival_listings: Vec<_> = book
            .listings
            .values()
            .filter(|l| l.active && !l.in_public_pool && l.frontier == f && l.owner_corp_id != corp.id)
            .collect();
        let mut rival_same_or_higher_count = 0i64;
        let mut rival_gen_lead_sum = 0i64;
        let mut rival_lower_count = 0i64;
        for l in &active_rival_listings {
            if l.tech_gen >= own_gen {
                rival_same_or_higher_count += 1;
                rival_gen_lead_sum += i64::from(l.tech_gen - own_gen);
            } else {
                rival_lower_count += 1;
            }
        }

        let matches_corp_doc = matches!(
            (corp.doctrine, f),
            (
                CorpDoctrine::VerticalTitan,
                TechFrontier::KeelGravityMaterials | TechFrontier::HeavyNavalOrdnance
            ) | (
                CorpDoctrine::SkunkWorks,
                TechFrontier::FireControlSupercomputing
                    | TechFrontier::ThermalSuperconductors
                    | TechFrontier::SpaceFoldAndComms
            ) | (
                CorpDoctrine::DefensePrime,
                TechFrontier::HeavyNavalOrdnance | TechFrontier::FireControlSupercomputing
            ) | (
                CorpDoctrine::PatentSyndicate,
                TechFrontier::ThermalSuperconductors | TechFrontier::FireControlSupercomputing
            ) | (
                CorpDoctrine::FreeTrader,
                TechFrontier::MagneticTorchPropulsion
                    | TechFrontier::ClosedLoopBiosphere
                    | TechFrontier::SpaceFoldAndComms
            )
        );

        let (progress_pct_bp, is_active_prog) = if let Some(fp) = own_prog {
            let req = frontier_work_required_with_data(fp.own_gen, world.data()).raw().max(1);
            let pct = ((fp.progress.raw() as i128 * 10_000) / (req as i128)).clamp(0, 10_000) as i64;
            let act = plan_opt.is_some_and(|pl| pl.active_frontiers.contains(&f))
                && fp.progress > Milli::ZERO;
            (pct, act)
        } else {
            (0, false)
        };

        let mut n_obs = 0u32;
        let mut n_ok_obs = 0u32;
        let mut best_ok_y = 10_000i64;
        let mut fail_cnt = 0i64;
        let mut confirmed_anoms = 0i64;
        let dom_id = crate::v2::corp_science::cosmic_domain_for_frontier(f);
        if let Some(ds) = corp.science.domain_states.get(dom_id) {
            n_obs = ds.fitted.n_observations;
            n_ok_obs = ds.fitted.n_ok_observations;
            if n_obs > 0 {
                for o in ds.pool.all_observations() {
                    if o.failure_code == 0 {
                        best_ok_y = best_ok_y.max(o.y_bp);
                    } else {
                        fail_cnt += 1;
                    }
                }
                if n_ok_obs >= 3 {
                    let (_, _, est_y) = ds.fitted.estimated_best_operating_point(
                        &ds.pool,
                        ds.last_slice_scale_bp as i64,
                        ds.last_slice_material.index() as u8,
                        0,
                        0,
                    );
                    best_ok_y = best_ok_y.max(est_y);
                }
                confirmed_anoms = ds
                    .fitted
                    .anomaly_clusters
                    .iter()
                    .filter(|c| c.confirmed)
                    .count() as i64;
            }
        }

        frontiers_map.insert(
            f.slug().to_string(),
            serde_json::json!({
                "own_gen": own_gen,
                "local_primary_vendors": local_primary,
                "local_secondary_vendors": local_secondary,
                "matches_corp_doctrine": matches_corp_doc,
                "matches_ship_doctrine": f == doc_f1 || f == doc_f2,
                "rival_listing_count": active_rival_listings.len() as i64,
                "civ_demand_hulls": civ_demand_by_frontier.get(&f).copied().unwrap_or(10),
                "vendor_gen_lead_sum": vendor_gen_lead_sum,
                "rival_same_or_higher_count": rival_same_or_higher_count,
                "rival_gen_lead_sum": rival_gen_lead_sum,
                "rival_lower_count": rival_lower_count,
                "progress_pct_bp": progress_pct_bp,
                "is_currently_active_with_progress": is_active_prog,
                "n_observations": n_obs,
                "n_ok_observations": n_ok_obs,
                "best_ok_y_bp": best_ok_y,
                "fail_cnt": fail_cnt,
                "confirmed_anomalies": confirmed_anoms,
            }),
        );
    }

    let cap_sys = world
        .polities
        .get(&corp.host_polity_id)
        .map(|p| p.capital_system_id.as_str())
        .unwrap_or("");
    let mut owned_sys_cnt = 0i64;
    let mut span_sum_mly = 0u64;
    for sys in world.galaxy.systems.values() {
        if sys.owner_polity.as_deref() == Some(corp.host_polity_id.as_str()) {
            owned_sys_cnt += 1;
            if !cap_sys.is_empty() && sys.id != cap_sys {
                span_sum_mly = span_sum_mly.saturating_add(
                    crate::v2::spacetime::direct_distance_mly(world, cap_sys, &sys.id),
                );
            }
        }
    }
    let avg_span_mly = if owned_sys_cnt > 1 {
        (span_sum_mly / ((owned_sys_cnt - 1) as u64)) as i64
    } else {
        0
    };

    serde_json::json!({
        "owned_planets_count": (owned_planets_json.len() as i64).max(1),
        "owned_systems_count": owned_sys_cnt.max(1),
        "empire_avg_span_mly": avg_span_mly,
        "owned_planets": owned_planets_json,
        "market_prices": market_prices_map,
        "frontiers": frontiers_map,
    })
}

/// Score all 6 `TechFrontier`s for `corp` via Layer-2 Lua
/// (`corp_prm_and_capex_ai.lua::score_comparative_advantage_frontiers`).
pub fn score_corp_comparative_advantage_frontiers(
    world: &WorldV2,
    corp: &CorpState,
) -> Vec<(TechFrontier, i64)> {
    score_corp_comparative_advantage_frontiers_with_prm(world, corp, None)
}

pub(crate) fn score_corp_comparative_advantage_frontiers_with_prm(
    world: &WorldV2,
    corp: &CorpState,
    precomputed_prm: Option<&(ObservedThreatVector, PrmPlusRegretState)>,
) -> Vec<(TechFrontier, i64)> {
    let chosen_doctrine = match precomputed_prm {
        Some((_, prm)) => prm.chosen_doctrine,
        None => evaluate_corp_prm_plus_from_world(world, corp).1.chosen_doctrine,
    };
    let ctx = build_frontier_scoring_ctx_json(world, corp, chosen_doctrine);
    if let Ok(val) = crate::v2::policy_host::eval_world_lua_policy(
        world,
        CORP_PRM_SCRIPT,
        "score_comparative_advantage_frontiers",
        &ctx,
    ) {
        if let Some(arr) = val.get("ranked").and_then(|v| v.as_array()) {
            let mut out = Vec::with_capacity(arr.len());
            for row in arr {
                if let (Some(f), Some(sc)) = (
                    row.get("frontier")
                        .and_then(|v| v.as_str())
                        .and_then(frontier_from_slug),
                    row.get("score").and_then(|v| v.as_i64()),
                ) {
                    out.push((f, sc));
                }
            }
            if out.len() == TechFrontier::ALL.len() {
                return out;
            }
        }
    }
    TechFrontier::ALL.into_iter().map(|f| (f, 0)).collect()
}

fn compute_remaining_frontier_work_milli(data: &sc_v2_data::types::CompiledV2Data, own_gen: u8, own_progress: Milli, target_gen: u8) -> i64 {
    if target_gen <= own_gen {
        return 0;
    }
    let mut total_work: i64 = 0;
    for g in own_gen..target_gen {
        let req = frontier_work_required_with_data(g, data).raw();
        let rem = if g == own_gen {
            (req - own_progress.raw()).max(1_000)
        } else {
            req
        };
        total_work = total_work.saturating_add(rem);
    }
    total_work
}

/// Estimate the quadratic self-R&D cost (`Milli`) to advance a 3rd complementary frontier via
/// Layer-2 Lua (`corp_prm_and_capex_ai.lua::estimate_quadratic_third_frontier_cost`).
pub fn estimate_quadratic_third_frontier_self_rd_cost(
    base_budget_b: Milli,
    own_gen: u8,
    own_progress: Milli,
    target_gen: u8,
) -> Milli {
    let total_work = compute_remaining_frontier_work_milli(sc_v2_data::types::CompiledV2Data::official_base_static(), own_gen, own_progress, target_gen);
    if total_work <= 0 {
        return Milli::ZERO;
    }
    let data = sc_v2_data::types::CompiledV2Data::official_base();
    let ctx = serde_json::json!({
        "base_budget_milli": base_budget_b.raw(),
        "total_work_milli": total_work,
    });
    if let Ok(val) = crate::v2::policy_host::eval_data_lua_policy(
        &data,
        CORP_PRM_SCRIPT,
        "estimate_quadratic_third_frontier_cost",
        &ctx,
    ) {
        if let Some(c) = val.get("cost_milli").and_then(|v| v.as_i64()) {
            return Milli(c.max(0));
        }
    }
    Milli::ZERO
}

/// Monthly planner for Deliverable 3 (`§2.5.2`) via Layer-2 Lua
/// (`corp_prm_and_capex_ai.lua::plan_rd_patents_and_vendors`).
pub fn plan_corp_rd_patents_and_vendors_month(
    world: &WorldV2,
    corp: &CorpState,
    reserved_cash: &mut Milli,
) -> Vec<(Seat, SeatCommand)> {
    plan_corp_rd_patents_and_vendors_month_with_prm(world, corp, reserved_cash, None)
}

pub(crate) fn plan_corp_rd_patents_and_vendors_month_with_prm(
    world: &WorldV2,
    corp: &CorpState,
    reserved_cash: &mut Milli,
    precomputed_prm: Option<&(ObservedThreatVector, PrmPlusRegretState)>,
) -> Vec<(Seat, SeatCommand)> {
    let mut cmds = Vec::new();
    let seat = Seat::Corp {
        corp_id: corp.id.clone(),
    };
    let corp_cash = world.ledger.balance(&AccountId::Corp(corp.id.clone()));
    let book = &world.contracts.patent_ecosystem;
    let plan_opt = book.corp_rd_plans.get(&corp.id);

    let owned_prm;
    let (threat, prm) = match precomputed_prm {
        Some((t, p)) => (t, p),
        None => {
            owned_prm = evaluate_corp_prm_plus_from_world(world, corp);
            (&owned_prm.0, &owned_prm.1)
        }
    };
    let void_swarm_alive = world
        .polities
        .get(VOID_SWARM_POLITY_ID)
        .is_some_and(|p| !p.defeated)
        || world
            .assets
            .ships
            .values()
            .any(|s| s.hp_milli > 0 && s.owner == OwnerId::Polity(VOID_SWARM_POLITY_ID.into()));
    let in_inter_human_war = world
        .polities
        .get(&corp.host_polity_id)
        .is_some_and(|hp| {
            hp.diplomacy.iter().any(|(other_id, dip)| {
                other_id != VOID_SWARM_POLITY_ID && matches!(dip, DiplomaticState::War { .. })
            })
        });

    let controlled_vendors: Vec<serde_json::Value> = book
        .vendors
        .values()
        .filter(|v| v.is_full_buyout() && v.equity_holder_corp.as_deref() == Some(corp.id.as_str()))
        .map(|v| {
            serde_json::json!({
                "id": v.id,
                "embargo_foreign": v.embargo_foreign,
            })
        })
        .collect();

    let mut unpublished_breakthroughs = Vec::new();
    let mut own_gen_by_frontier = serde_json::Map::new();
    if let Some(plan) = plan_opt {
        for (frontier, prog) in &plan.frontiers {
            own_gen_by_frontier.insert(
                frontier.slug().to_string(),
                serde_json::json!(prog.own_gen),
            );
            let pub_gen = book.public_pool_gen.get(frontier).copied().unwrap_or(1);
            if prog.own_gen < 2 || prog.own_gen <= pub_gen {
                continue;
            }
            let already_listed = book.listings.values().any(|l| {
                l.active
                    && !l.in_public_pool
                    && l.owner_house_id.is_none()
                    && l.owner_corp_id == corp.id
                    && l.frontier == *frontier
                    && l.tech_gen >= prog.own_gen
            });
            if !already_listed {
                unpublished_breakthroughs.push(serde_json::json!({
                    "frontier": frontier.slug(),
                    "own_gen": prog.own_gen,
                }));
            }
        }
    }

    let frontier_scoring_ctx = build_frontier_scoring_ctx_json(world, corp, prm.chosen_doctrine);
    let avail_for_rd = corp_cash.saturating_sub(*reserved_cash);
    let home_climate_opt = book.polity_innovation_climate.get(&corp.host_polity_id);

    let init_eq_bp = world
        .data()
        .i64_at(
            "/ai/corp_doctrine_templates/comparative_advantage_and_vendors/initial_symbiotic_equity_bp",
            2_000,
        )
        .clamp(
            i64::from(MIN_SYMBIOTIC_VENDOR_EQUITY_BP),
            i64::from(MAX_SYMBIOTIC_VENDOR_EQUITY_BP),
        ) as u16;
    let step_eq_bp = world
        .data()
        .i64_at(
            "/ai/corp_doctrine_templates/comparative_advantage_and_vendors/step_symbiotic_equity_bp",
            1_250,
        )
        .max(100) as u16;

    let mut equity_candidates = Vec::new();
    for v in book.vendors.values() {
        if v.corp_equity_bp >= MAX_SYMBIOTIC_VENDOR_EQUITY_BP {
            continue;
        }
        if let Some(ref holder) = v.equity_holder_corp {
            if holder != &corp.id {
                continue;
            }
        }
        let is_foreign = v.home_polity_id != corp.host_polity_id;
        let at_war = is_foreign
            && world
                .polities
                .get(&corp.host_polity_id)
                .and_then(|hp| hp.diplomacy.get(&v.home_polity_id))
                .is_some_and(|d| matches!(d, DiplomaticState::War { .. }));
        if at_war || (is_foreign && v.embargo_foreign) {
            continue;
        }
        let target_bp = if v.corp_equity_bp == 0 {
            init_eq_bp
        } else {
            (v.corp_equity_bp + step_eq_bp).min(MAX_SYMBIOTIC_VENDOR_EQUITY_BP)
        }
        .clamp(MIN_SYMBIOTIC_VENDOR_EQUITY_BP, MAX_SYMBIOTIC_VENDOR_EQUITY_BP);
        let v_cash = world.ledger.balance(&v.account_id());
        let cost = v.equity_cost_with_data(&world.data_arc(),target_bp, v_cash);
        equity_candidates.push(serde_json::json!({
            "id": v.id,
            "corp_equity_bp": v.corp_equity_bp,
            "acquisition_cost_milli": cost.raw(),
            "tech_gen": v.tech_gen,
            "last_month_net_profit_milli": v.last_month_net_profit.raw(),
            "is_foreign": is_foreign,
            "primary_frontier": v.primary_frontier.slug(),
        }));
    }

    let now_month = world.clock.month_index();
    let voy_sh_disc_bp = world.data().i64_at(
        "/ai/corp_doctrine_templates/comparative_advantage_and_vendors/lic_voyager_single_bp",
        7_000,
    );
    let voy_sh_min_milli = world.data().i64_at(
        "/ai/corp_doctrine_templates/comparative_advantage_and_vendors/lic_voyager_single_min_milli",
        60_000,
    );
    let mut license_candidates = Vec::new();
    for f in TechFrontier::ALL {
        let cur_eff = book.effective_corp_frontier_gen_with_data(&corp.id, f, world.data());
        let (own_g, own_prog_m) = plan_opt
            .and_then(|p| p.frontiers.get(&f))
            .map(|fp| (fp.own_gen, fp.progress))
            .unwrap_or((1, Milli::ZERO));

        for l in book.listings.values() {
            if !l.active || l.in_public_pool || l.frontier != f || l.tech_gen <= cur_eff {
                continue;
            }
            let Some(ref hid) = l.owner_house_id else {
                continue;
            };
            let house_alive = world
                .governance
                .voyager_book
                .charters
                .get(hid)
                .is_some_and(|r| !matches!(r.state, VoyageCharterStage::Dissolved { .. }));
            if !house_alive {
                continue;
            }
            let tot_work = compute_remaining_frontier_work_milli(world.data(), own_g, own_prog_m, l.tech_gen);
            let sh_up = l
                .upfront_fee
                .mul_bp(voy_sh_disc_bp)
                .max(Milli(voy_sh_min_milli));
            license_candidates.push(serde_json::json!({
                "id": l.id,
                "frontier": f.slug(),
                "total_work_milli": tot_work,
                "per_hull_upfront_milli": l.upfront_fee.raw(),
                "per_hull_royalty_milli": l.per_hull_royalty.raw(),
                "single_hull_upfront_milli": sh_up.raw(),
                "gen_gain": l.tech_gen - cur_eff,
                "carries_peer_patent": false,
            }));
        }

        for v in book.vendors.values() {
            if !v.serves_frontier(f) || v.tech_gen <= cur_eff {
                continue;
            }
            let is_foreign = v.home_polity_id != corp.host_polity_id;
            let at_war = is_foreign
                && world
                    .polities
                    .get(&corp.host_polity_id)
                    .and_then(|hp| hp.diplomacy.get(&v.home_polity_id))
                    .is_some_and(|d| matches!(d, DiplomaticState::War { .. }));
            let corp_owns =
                v.is_full_buyout() && v.equity_holder_corp.as_deref() == Some(corp.id.as_str());
            if !corp_owns && ((v.embargo_foreign && is_foreign) || at_war) {
                continue;
            }
            let excl_blocked = v.exclusive_licensee_corp.as_deref().is_some_and(|holder| {
                holder != corp.id && now_month < v.exclusive_until_month
            });
            if excl_blocked {
                continue;
            }
            let tot_work = compute_remaining_frontier_work_milli(world.data(), own_g, own_prog_m, v.tech_gen);
            let (up_ph, roy_ph) = v.license_quote_with_data(&world.data_arc(),&corp.id, VendorLicenseMode::PerHull);
            let (up_sh, _) = v.license_quote_with_data(&world.data_arc(),&corp.id, VendorLicenseMode::SingleHull);
            let carries_peer_patent = book.listings.values().any(|l| {
                l.active
                    && l.owner_corp_id != corp.id
                    && l.licensed_entities.contains(&format!("vendor:{}", v.id))
            });
            license_candidates.push(serde_json::json!({
                "id": v.id,
                "frontier": f.slug(),
                "total_work_milli": tot_work,
                "per_hull_upfront_milli": up_ph.raw(),
                "per_hull_royalty_milli": roy_ph.raw(),
                "single_hull_upfront_milli": up_sh.raw(),
                "gen_gain": v.tech_gen - cur_eff,
                "carries_peer_patent": carries_peer_patent,
            }));
        }
    }

    let cur_active_frontiers: Vec<String> = plan_opt
        .map(|p| p.active_frontiers.iter().map(|f| f.slug().to_string()).collect())
        .unwrap_or_default();
    let cur_budget_milli = plan_opt
        .map(|p| p.monthly_budget_per_frontier.raw())
        .unwrap_or(0);

    let ctx = serde_json::json!({
        "void_swarm_alive": void_swarm_alive,
        "bio_swarm_share_bp": threat.bio_swarm_share_bp,
        "in_inter_human_war": in_inter_human_war,
        "controlled_vendors": controlled_vendors,
        "unpublished_breakthroughs": unpublished_breakthroughs,
        "receivership_active": corp.receivership_active,
        "frontier_scoring_ctx": frontier_scoring_ctx,
        "avail_for_rd_milli": avail_for_rd.raw(),
        "cur_month": now_month,
        "currently_has_active_rd": !cur_active_frontiers.is_empty(),
        "own_gen_by_frontier": own_gen_by_frontier,
        "private_starved": home_climate_opt.is_some_and(|c| c.corp_forced_broad_rd),
        "private_capital_index_bp": home_climate_opt.map(|c| i64::from(c.private_capital_index_bp)).unwrap_or(10_000),
        "cur_active_frontiers": cur_active_frontiers,
        "cur_budget_milli": cur_budget_milli,
        "dividend_payable_milli": corp.dividend_payable.raw(),
        "equity_candidates": equity_candidates,
        "license_candidates": license_candidates,
    });

    if let Ok(plan) = crate::v2::policy_host::eval_world_lua_policy(
        world,
        CORP_PRM_SCRIPT,
        "plan_rd_patents_and_vendors",
        &ctx,
    ) {
        if let Some(toggles) = plan.get("embargo_toggles").and_then(|v| v.as_array()) {
            for t in toggles {
                if let (Some(vid), Some(emb)) = (
                    t.get("vendor_id").and_then(|v| v.as_str()),
                    t.get("embargo_foreign").and_then(|v| v.as_bool()),
                ) {
                    cmds.push((
                        seat.clone(),
                        SeatCommand::ToggleVendorExportEmbargo {
                            vendor_id: vid.to_string(),
                            embargo_foreign: emb,
                        },
                    ));
                }
            }
        }

        if let Some(pubs) = plan.get("publish_listings").and_then(|v| v.as_array()) {
            for p in pubs {
                if let (Some(f), Some(lm), Some(up), Some(roy)) = (
                    p.get("frontier").and_then(|v| v.as_str()),
                    p.get("license_mode").and_then(|v| v.as_str()),
                    p.get("upfront_fee_milli").and_then(|v| v.as_i64()),
                    p.get("per_hull_royalty_milli").and_then(|v| v.as_i64()),
                ) {
                    cmds.push((
                        seat.clone(),
                        SeatCommand::PublishPatentListing {
                            frontier_or_patent_id: f.to_string(),
                            license_mode: lm.to_string(),
                            upfront_fee: Milli(up),
                            per_hull_royalty: Milli(roy),
                        },
                    ));
                }
            }
        }

        if plan.get("pause_all_rd").and_then(|v| v.as_bool()) == Some(true) {
            cmds.push((
                seat.clone(),
                SeatCommand::SetActiveRdFrontiers {
                    frontiers: Vec::new(),
                    monthly_budget_per_frontier: Milli::ZERO,
                },
            ));
            return cmds;
        }

        if plan.get("emit_set_rd").and_then(|v| v.as_bool()) == Some(true) {
            let frontiers: Vec<String> = plan
                .get("chosen_frontiers")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(ToString::to_string))
                        .collect()
                })
                .unwrap_or_default();
            let bud = plan
                .get("desired_budget_milli")
                .and_then(|v| v.as_i64())
                .unwrap_or(0);
            if !frontiers.is_empty() {
                cmds.push((
                    seat.clone(),
                    SeatCommand::SetActiveRdFrontiers {
                        frontiers,
                        monthly_budget_per_frontier: Milli(bud),
                    },
                ));
            }
        }

        if let Some(eq) = plan.get("chosen_equity").filter(|v| v.is_object()) {
            if let (Some(vid), Some(sh), Some(cost)) = (
                eq.get("vendor_id").and_then(|v| v.as_str()),
                eq.get("target_share_bp").and_then(|v| v.as_u64()),
                eq.get("cost_milli").and_then(|v| v.as_i64()),
            ) {
                let target_share_bp = (sh as u16)
                    .clamp(MIN_SYMBIOTIC_VENDOR_EQUITY_BP, MAX_SYMBIOTIC_VENDOR_EQUITY_BP);
                *reserved_cash += Milli(cost);
                cmds.push((
                    seat.clone(),
                    SeatCommand::AcquireVendorEquity {
                        vendor_id: vid.to_string(),
                        target_share_bp,
                    },
                ));
            }
        }

        if let Some(lic) = plan.get("chosen_license").filter(|v| v.is_object()) {
            if let (Some(vid), Some(lm), Some(up)) = (
                lic.get("vendor_id").and_then(|v| v.as_str()),
                lic.get("license_mode").and_then(|v| v.as_str()),
                lic.get("upfront_milli").and_then(|v| v.as_i64()),
            ) {
                *reserved_cash += Milli(up);
                cmds.push((
                    seat,
                    SeatCommand::LicenseVendorPatent {
                        vendor_id: vid.to_string(),
                        license_mode: lm.to_string(),
                    },
                ));
            }
        }
    }

    cmds
}

/// Evaluate all AI MegaCorps (`corp_0..corp_6`) concurrently via `daily_pool::daily_par_map` over
/// read-only `&WorldV2`, followed by deterministic sorted merge (`100%` bit-exact!).
pub fn plan_all_ai_corps_parallel(
    world: &WorldV2,
    weights: &V2AiWeights,
) -> Vec<(Seat, SeatCommand)> {
    let ai_corps: Vec<&CorpState> = world
        .corps
        .values()
        .filter(|c| matches!(c.controller, ControllerKind::Ai { .. }))
        .collect();
    let mut buckets: Vec<(String, Vec<(Seat, SeatCommand)>)> =
        crate::v2::daily_pool::daily_par_map(&ai_corps, |c| {
            let mut reserved = Milli::ZERO;
            let mut cmds = Vec::new();
            let precomputed_prm = evaluate_corp_prm_plus_from_world(world, c);
            cmds.extend(plan_corp_production_and_capacity_month(
                world,
                c,
                weights,
                &mut reserved,
            ));
            cmds.extend(plan_corp_rd_patents_and_vendors_month_with_prm(
                world,
                c,
                &mut reserved,
                Some(&precomputed_prm),
            ));
            cmds.extend(plan_corp_prm_plus_ship_design_and_sales_month_with_prm(
                world,
                c,
                Some(&precomputed_prm),
            ));
            (c.id.clone(), cmds)
        });
    buckets.sort_by(|a, b| a.0.cmp(&b.0));
    buckets.into_iter().flat_map(|(_, cmds)| cmds).collect()
}

// ============================= 7. Comprehensive Unit & Integration Tests =============================

#[cfg(test)]
mod tests {
    use crate::v2::ship_blocks::evaluate_macro_block_layout;
    use super::*;
    use crate::v2::ai::{plan_month_ai, react_daily};
    use crate::v2::corp_industry::{init_assembly_yards, init_corp_workshops};
    use crate::v2::corp_science::init_corp_science;
    use crate::v2::engine::{apply_command, new_world_v2};
    use crate::v2::patent_ecosystem::ensure_patent_ecosystem_initialized;
    use crate::v2::ship_blocks::synthesize_preset_layout;
    use crate::v2::types::{
        AssemblyYardState, BattleReport, CommandEnvelope, FleetDoctrine, FleetV2, GalaxySpec,
        ItemKey, MilestoneStageEscrow, ProcurementContract, RollingMilestoneSchedule,
        ShipyardJobV2, ShipInstance, V2RulesConfig, DAYS_PER_MONTH_V2,
    };
    use crate::v2::voyagers::{
        synthesize_voyager_ark_layout, VoyageCharterRecord, VoyagerShipCommission,
    };

    #[cfg(feature = "lua-runtime")]
    #[test]
    fn threat_threshold_reload_reaches_baked_and_live_assessments() {
        use crate::v2::policy_host::{PolicyHost, V2LuaPolicyHost};
        let facts = serde_json::json!({
            "has_active_enemies": true,
            "visible_ships": [{"cargo_cap_milli": 70000, "command_size": 2, "fp_tot": 1}]
        });
        let assess = |data: Arc<sc_v2_data::types::CompiledV2Data>| {
            let host = V2LuaPolicyHost::compile_and_bake(data.clone()).unwrap();
            let luts = host.luts();
            let tel = luts.rule_at("/daily_corp/threat_telemetry").unwrap();
            let daily = fold_threat_facts_from_rules(&facts, |key, fallback| {
                tel[key].as_i64().unwrap_or(fallback)
            });
            let live = crate::v2::policy_host::eval_data_lua_policy(
                &data, CORP_PRM_SCRIPT, "fold_observed_threat_vector", &facts,
            ).unwrap();
            assert_eq!(daily.hollow_megabay_capital_share_bp,
                live["hollow_megabay_capital_share_bp"].as_i64().unwrap());
            daily.hollow_megabay_capital_share_bp
        };
        let base = sc_v2_data::types::CompiledV2Data::official_base();
        assert_eq!(assess(base.clone()), 0);
        let mut tuned = (*base).clone();
        tuned.merged_json_root["ai"]["corp_doctrine_templates"]["threat_telemetry"]
            ["hollow_cargo_limit_milli"] = serde_json::json!(60000);
        tuned.bundle_hash.push_str("-cargo-limit");
        assert!(assess(Arc::new(tuned)) > 0);
    }

    fn make_7civ_7corp_world(seed: &str) -> WorldV2 {
        let spec = GalaxySpec {
            map_seed: seed.into(),
            system_count: 96,
            empire_count: 7,
            use_static_test_map: false,
        };
        let mut w = new_world_v2(
            "p5c_room".into(),
            &spec,
            "天枢皇室".into(),
            "天枢特许造船总厂".into(),
            true,
            true,
            V2RulesConfig::default(),
        )
        .unwrap();

        let corp_names = [
            "天枢特许造船总厂",
            "铁幕重工船坞集团",
            "青穹远航动力重工",
            "绿焰军工联合船厂",
            "苍翠生态星舰工坊",
            "黑曜超算军械重工",
            "赤焰深空铸舰集团",
        ];
        let base_bps = w.corps["corp_0"].blueprints.clone();
        for idx in 1..7usize {
            let cid = format!("corp_{idx}");
            let pid = format!("empire_{idx}");
            if w.corps.contains_key(&cid) || !w.polities.contains_key(&pid) {
                continue;
            }
            let cap_sys = w.polities[&pid].capital_system_id.clone();
            let pool_acc = AccountId::DomesticCorpPool(pid.clone());
            let pool_bal = w.ledger.balance(&pool_acc);
            let pol_acc = AccountId::Polity(pid.clone());
            if pool_bal >= Milli::from_int(2_500) {
                w.ledger
                    .transfer(
                        pool_acc,
                        AccountId::Corp(cid.clone()),
                        Milli::from_int(2_500),
                        "seed_rival_corp_pool",
                        None,
                    )
                    .unwrap();
            }
            w.ledger
                .transfer(
                    pol_acc,
                    AccountId::Corp(cid.clone()),
                    Milli::from_int(4_000),
                    "seed_rival_corp_charter",
                    None,
                )
                .unwrap();

            let mut bps = BTreeMap::new();
            for (old_id, mut bp) in base_bps.clone() {
                let new_id = format!("bp_c{idx}_{old_id}");
                bp.id = new_id.clone();
                bp.owner_corp = cid.clone();
                bps.insert(new_id, bp);
            }
            let doctrine = match idx % 5 {
                0 => CorpDoctrine::VerticalTitan,
                1 => CorpDoctrine::DefensePrime,
                2 => CorpDoctrine::FreeTrader,
                3 => CorpDoctrine::SkunkWorks,
                _ => CorpDoctrine::PatentSyndicate,
            };
            w.corps.insert(
                cid.clone(),
                CorpState {
                    id: cid.clone(),
                    name: corp_names[idx].to_string(),
                    host_polity_id: pid,
                    hq_system_id: cap_sys,
                    controller: ControllerKind::Ai {
                        profile: "corp_rival".into(),
                    },
                    shipyard_bays: 3,
                    labor_per_day_per_bay: 30,
                    rd_team_capacity: 2,
                    rd_projects: Vec::new(),
                    unlocked_tags: BTreeSet::new(),
                    blueprints: bps,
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
                    science: init_corp_science(&format!("sci_{idx}")),
                    workshops: init_corp_workshops(),
                    workshop_tasks: Vec::new(),
                    assembly_yards: init_assembly_yards(),
                    unlocked_tooling: BTreeSet::new(),
                    overtime_shift: false,
                    doctrine,
                    branches: Vec::new(),
                    convoys: Vec::new(),
                    auto_haul_concessions: true,
                    mining_assignments: BTreeMap::new(),
                    smuggling_level: Default::default(),
                    smuggling_heat_bp: 0,
                    corp_bonds_issued: Milli::ZERO,
                    last_workforce_eff_bp: 10_000,
                    tutorial: Default::default(),
                },
            );
            w.contracts
                .patent_ecosystem
                .corp_rd_plans
                .entry(cid)
                .or_default();
        }
        ensure_patent_ecosystem_initialized(&mut w);
        w.clock.day = 8 * DAYS_PER_MONTH_V2;
        w.ledger.verify_invariants().unwrap();
        w
    }

    fn exec_ok(w: &mut WorldV2, seq: u64, seat: Seat, cmd: SeatCommand, ctx: &str) {
        let room_id = w.room_id.clone();
        let rec = apply_command(
            w,
            &CommandEnvelope {
                room_id,
                server_seq: seq,
                seat,
                nonce: seq,
                target_day: None,
                cmd,
            },
        );
        assert!(rec.ok, "{ctx} failed: {}", rec.message);
    }

    fn spawn_test_enemy_lego_fleet(
        w: &mut WorldV2,
        enemy_pid: &str,
        sys_id: &str,
        chassis: BlockChassisTier,
        doctrine: AiShipDoctrine,
        count: usize,
        ship_name_prefix: &str,
    ) {
        let (layout, eval) = synthesize_doctrine_macro_layout(None, None, chassis, doctrine);
        assert!(eval.synthesized_specs.valid);
        let flt_id = w.ids.alloc("flt");
        let mut sids = Vec::new();
        for k in 0..count {
            let sid = w.ids.alloc("shp");
            w.assets
                .register_ship(ShipInstance {
                    id: sid.clone(),
                    name: format!("{ship_name_prefix}_{k}"),
                    owner: OwnerId::Polity(enemy_pid.to_string()),
                    blueprint_id: "bp_enemy_obs".into(),
                    specs: eval.synthesized_specs.clone(),
                    hp_milli: eval.synthesized_specs.max_hp_milli,
                    crew_assigned: 0,
                    training_bp: 10_000,
                    remaining_dv_milli: eval.synthesized_specs.delta_v_milli,
                    fuel_ratio_bp: 10_000,
                    supply_ratio_bp: 10_000,
                    location: LocationId::System(sys_id.to_string()),
                    fleet_id: Some(flt_id.clone()),
                    damage_remainder: 0,
                    age_months: 0,
                    origin: None,
                })
                .unwrap();
            w.assets
                .ship_block_layouts
                .insert(sid.clone(), layout.clone());
            w.assets.ship_block_evals.insert(sid.clone(), eval.clone());
            sids.push(sid);
        }
        if let Some(pol) = w.polities.get_mut(enemy_pid) {
            pol.fleets.insert(
                flt_id.clone(),
                FleetV2 {
                    id: flt_id,
                    name: format!("{ship_name_prefix}编队"),
                    owner_polity: enemy_pid.to_string(),
                    owner_house: None,
                    system_id: sys_id.to_string(),
                    route: Vec::new(),
                    travel_days_left: 0,
                    ship_ids: sids,
                    doctrine: FleetDoctrine::BattleLine,
                    retreat_threshold_bp: 2_500,
                },
            );
        }
    }

    fn clear_polity_ships(w: &mut WorldV2, pid: &str) {
        let owner = OwnerId::Polity(pid.to_string());
        let drop_ids: Vec<String> = w
            .assets
            .ships
            .iter()
            .filter(|(_, s)| s.owner == owner && s.crew_assigned == 0)
            .map(|(id, _)| id.clone())
            .collect();
        for sid in drop_ids {
            w.assets.ships.remove(&sid);
            w.assets.ship_block_layouts.remove(&sid);
            w.assets.ship_block_evals.remove(&sid);
        }
        if let Some(pol) = w.polities.get_mut(pid) {
            pol.fleets.retain(|_, f| {
                f.ship_ids.retain(|sid| w.assets.ships.contains_key(sid));
                !f.ship_ids.is_empty()
            });
        }
    }

    #[test]
    fn prm_plus_non_transitive_counter_meta_cycles_across_all_enemy_archetypes() {
        let mut w = make_7civ_7corp_world("prm_cycle_seed");
        w.corps.get_mut("corp_0").unwrap().assembly_yards.insert(
            YardScale::Capital,
            AssemblyYardState {
                scale: YardScale::Capital,
                berths: 1,
                daily_labor_per_berth: 22,
            },
        );
        let host_cap = w.polities["empire_0"].capital_system_id.clone();

        w.polities
            .get_mut("empire_0")
            .unwrap()
            .diplomacy
            .insert("empire_1".into(), DiplomaticState::War { war_score_bp: 0 });
        w.polities
            .get_mut("empire_1")
            .unwrap()
            .diplomacy
            .insert("empire_0".into(), DiplomaticState::War { war_score_bp: 0 });

        spawn_test_enemy_lego_fleet(
            &mut w,
            "empire_1",
            &host_cap,
            BlockChassisTier::Capital,
            AiShipDoctrine::ArmedLogisticsArk,
            4,
            "敌方通高巨舱母舰",
        );
        let (threat_a, prm_a) = evaluate_corp_prm_plus_from_world(&w, &w.corps["corp_0"]);
        assert!(
            threat_a.hollow_megabay_capital_share_bp >= 5_500,
            "Expected high hollow OpenMegaBay share, got {threat_a:?}"
        );
        assert_eq!(
            prm_a.chosen_doctrine,
            AiShipDoctrine::BoardingAssaultCarrier,
            "Hollow OpenMegaBay Capital fleet must drive PRM+ to BoardingAssaultCarrier: {prm_a:?}"
        );
        let cmds_a = plan_corp_prm_plus_ship_design_and_sales_month(&w, &w.corps["corp_0"]);
        assert!(
            cmds_a.iter().any(|(_, c)| matches!(
                c,
                SeatCommand::DesignMacroBlockBlueprint { layout, .. }
                    if classify_layout_doctrine(layout) == AiShipDoctrine::BoardingAssaultCarrier
            )),
            "Corp AI must emit DesignMacroBlockBlueprint for BoardingAssaultCarrier: {cmds_a:?}"
        );

        clear_polity_ships(&mut w, "empire_1");
        w.battle_reports.clear();
        spawn_test_enemy_lego_fleet(
            &mut w,
            "empire_1",
            &host_cap,
            BlockChassisTier::Capital,
            AiShipDoctrine::HoneycombPDWall,
            5,
            "敌方蜂窝重甲铁乌龟",
        );
        let (threat_b, prm_b) = evaluate_corp_prm_plus_from_world(&w, &w.corps["corp_0"]);
        assert!(threat_b.heavy_armor_pd_share_bp >= 5_500);
        assert_eq!(
            prm_b.chosen_doctrine,
            AiShipDoctrine::SpinalKineticKiter,
            "Heavy HoneycombPDWall bricks must drive PRM+ to SpinalKineticKiter: {prm_b:?}"
        );

        clear_polity_ships(&mut w, "empire_1");
        spawn_test_enemy_lego_fleet(
            &mut w,
            "empire_1",
            &host_cap,
            BlockChassisTier::Capital,
            AiShipDoctrine::BoardingAssaultCarrier,
            5,
            "敌方跳帮夺舰母舰",
        );
        w.battle_reports.push(BattleReport {
            id: "br_board_1".into(),
            system_id: host_cap.clone(),
            system_name: "前线".into(),
            attacker_polity: "empire_1".into(),
            defender_polity: "empire_0".into(),
            winner_polity: Some("empire_1".into()),
            day: w.clock.day - 2,
            rounds: 2,
            attacker_ships_lost: 0,
            defender_ships_lost: 2,
            attacker_crew_lost: 40,
            defender_crew_lost: 4_500,
            summary: "敌方突击登陆艇强行破舱跳帮夺舰与导弹狼群齐射".into(),
        });
        let (threat_c, prm_c) = evaluate_corp_prm_plus_from_world(&w, &w.corps["corp_0"]);
        assert!(threat_c.boarding_assault_share_bp + threat_c.missile_wolfpack_share_bp >= 5_500);
        assert_eq!(
            prm_c.chosen_doctrine,
            AiShipDoctrine::HoneycombPDWall,
            "Boarding + missile telemetry must shift PRM+ to HoneycombPDWall: {prm_c:?}"
        );

        clear_polity_ships(&mut w, "empire_1");
        w.battle_reports.clear();
        let mut swarm_pol = w.polities["empire_1"].clone();
        swarm_pol.id = VOID_SWARM_POLITY_ID.to_string();
        swarm_pol.name = "噬星母巢虫群".into();
        swarm_pol.fleets.clear();
        swarm_pol.pop_pools.clear();
        w.polities.insert(VOID_SWARM_POLITY_ID.into(), swarm_pol);
        spawn_test_enemy_lego_fleet(
            &mut w,
            VOID_SWARM_POLITY_ID,
            &host_cap,
            BlockChassisTier::Medium,
            AiShipDoctrine::SpinalKineticKiter,
            12,
            "噬星撕裂战虫",
        );
        w.battle_reports.push(BattleReport {
            id: "br_swarm_1".into(),
            system_id: host_cap.clone(),
            system_name: "外环突破口".into(),
            attacker_polity: VOID_SWARM_POLITY_ID.into(),
            defender_polity: "empire_0".into(),
            winner_polity: Some(VOID_SWARM_POLITY_ID.into()),
            day: w.clock.day - 1,
            rounds: 4,
            attacker_ships_lost: 3,
            defender_ships_lost: 2,
            attacker_crew_lost: 0,
            defender_crew_lost: 800,
            summary: "噬星母巢虫群海量战虫涌入外环星系".into(),
        });
        let (threat_d, prm_d) = evaluate_corp_prm_plus_from_world(&w, &w.corps["corp_0"]);
        assert!(
            threat_d.bio_swarm_share_bp >= 7_000,
            "Void swarm telemetry must dominate bio_swarm_share_bp, got {threat_d:?}"
        );
        assert_eq!(
            prm_d.chosen_doctrine,
            AiShipDoctrine::AntiSwarmThermalSweeper,
            "Void swarm telemetry must shift PRM+ to AntiSwarmThermalSweeper: {prm_d:?}"
        );
        let cmds_d = plan_corp_prm_plus_ship_design_and_sales_month(&w, &w.corps["corp_0"]);
        assert!(
            cmds_d.iter().any(|(_, c)| matches!(
                c,
                SeatCommand::DesignMacroBlockBlueprint { layout, .. }
                    if classify_layout_doctrine(layout) == AiShipDoctrine::AntiSwarmThermalSweeper
                        && layout
                            .blocks
                            .iter()
                            .any(|b| b.fitout == Some(FitOutKind::ShipboardComponentWorkshop))
            )),
            "Capital AntiSwarmThermalSweeper must carry OpenMegaBay ShipboardComponentWorkshop: {cmds_d:?}"
        );

        let mut s1 = PrmPlusRegretState::default();
        let mut s37 = PrmPlusRegretState::default();
        for tv in [&threat_a, &threat_b, &threat_c, &threat_d] {
            let mut tv37 = tv.clone();
            tv37.heavy_armor_pd_share_bp *= 37;
            tv37.boarding_assault_share_bp *= 37;
            tv37.missile_wolfpack_share_bp *= 37;
            tv37.hollow_megabay_capital_share_bp *= 37;
            tv37.spinal_kinetic_share_bp *= 37;
            tv37.thermal_sweeper_share_bp *= 37;
            tv37.bio_swarm_share_bp *= 37;
            tv37.peacetime_logistics_opportunity_bp *= 37;
            s1.step_regret_update(tv, None, &[100, 80, 60, 120, 40]);
            s37.step_regret_update(&tv37, None, &[3_700, 2_960, 2_220, 4_440, 1_480]);
            assert_eq!(s1.chosen_doctrine, s37.chosen_doctrine);
            assert_eq!(
                s1.strategy_weights_bp, s37.strategy_weights_bp,
                "PRM+ mixed strategy weights must be 100% scale-invariant!"
            );
        }
    }

    #[test]
    fn all_twenty_chassis_doctrine_lego_layouts_and_broken_inputs_pass_structural_validation() {
        let mut w = make_7civ_7corp_world("lego_20_valid_seed");
        let starter_corp = w.corps["corp_0"].clone();
        for chassis in BlockChassisTier::ALL {
            for doctrine in AiShipDoctrine::ALL {
                let (layout, eval) = synthesize_doctrine_macro_layout(
                    Some(&w),
                    Some(&starter_corp),
                    chassis,
                    doctrine,
                );
                assert!(
                    eval.synthesized_specs.valid,
                    "Starter ({chassis:?}, {doctrine:?}) failed specs validation: {:?}",
                    eval.synthesized_specs.validation_errors
                );
                assert!(
                    eval.structural.launch_safe && eval.structural.max_edge_util_bp <= 10_000,
                    "Starter ({chassis:?}, {doctrine:?}) exceeded structural shear limit: {} bp",
                    eval.structural.max_edge_util_bp
                );
                assert!(
                    eval.duty_cycle_bp >= 7_500,
                    "Starter ({chassis:?}, {doctrine:?}) brownout/overheat duty_cycle_bp={} < 7500",
                    eval.duty_cycle_bp
                );
                let has_ws = layout
                    .blocks
                    .iter()
                    .any(|b| b.fitout == Some(FitOutKind::ShipboardComponentWorkshop));
                if matches!(chassis, BlockChassisTier::Small | BlockChassisTier::Medium) {
                    assert!(!has_ws, "Small/Medium must never mount ShipboardComponentWorkshop");
                } else if matches!(
                    doctrine,
                    AiShipDoctrine::AntiSwarmThermalSweeper | AiShipDoctrine::ArmedLogisticsArk
                ) {
                    assert!(
                        has_ws,
                        "Capital/Titan {doctrine:?} must mount OpenMegaBay ShipboardComponentWorkshop"
                    );
                }
            }
        }

        for f in TechFrontier::ALL {
            w.contracts
                .patent_ecosystem
                .corp_rd_plans
                .get_mut("corp_0")
                .unwrap()
                .frontiers
                .get_mut(&f)
                .unwrap()
                .own_gen = 4;
        }
        crate::v2::patent_ecosystem::sync_corp_frontier_unlocks(&mut w, "corp_0");
        let adv_corp = w.corps["corp_0"].clone();
        for chassis in BlockChassisTier::ALL {
            for doctrine in AiShipDoctrine::ALL {
                let (_layout, eval) =
                    synthesize_doctrine_macro_layout(Some(&w), Some(&adv_corp), chassis, doctrine);
                assert!(
                    eval.synthesized_specs.valid && eval.structural.launch_safe,
                    "Advanced ({chassis:?}, {doctrine:?}) invalid: {:?}",
                    eval.synthesized_specs.validation_errors
                );
                assert!(eval.structural.max_edge_util_bp <= 10_000);
            }
        }

        let mut cracked = synthesize_preset_layout(BlockChassisTier::Capital, "armed_merchantman");
        for blk in &mut cracked.blocks {
            if blk.anchor_cell == 3 {
                blk.shell = HullShellKind::OpenMegaBay;
                blk.fitout = Some(FitOutKind::ShipboardArmsFactory);
            }
            if blk.anchor_cell == 7 {
                blk.shell = HullShellKind::OpenMegaBay;
                blk.fitout = Some(FitOutKind::BulkCargoRacks);
            }
        }
        let raw_eval = evaluate_macro_block_layout(Some(&starter_corp), &cracked);
        assert!(!raw_eval.synthesized_specs.valid && raw_eval.structural.max_edge_util_bp > 10_000);
        let (_repaired, rep_eval) = auto_repair_macro_block_layout(Some(&starter_corp), cracked);
        assert!(
            rep_eval.synthesized_specs.valid && rep_eval.structural.launch_safe,
            "auto_repair_macro_block_layout must repair cracked layout: {:?}",
            rep_eval.synthesized_specs.validation_errors
        );

        let mut bad_small = synthesize_preset_layout(BlockChassisTier::Small, "armed_merchantman");
        bad_small.blocks[0].shell = HullShellKind::OpenMegaBay;
        bad_small.blocks[0].fitout = Some(FitOutKind::ShipboardComponentWorkshop);
        assert!(
            !evaluate_macro_block_layout(Some(&starter_corp), &bad_small).synthesized_specs.valid
        );
        let (_fixed_small, fixed_small_eval) =
            auto_repair_macro_block_layout(Some(&starter_corp), bad_small);
        assert!(fixed_small_eval.synthesized_specs.valid && fixed_small_eval.structural.launch_safe);
    }

    #[test]
    fn ai_designs_counter_blueprint_pitches_to_admiralty_and_accepts_voyager_commission() {
        let mut w = make_7civ_7corp_world("pitch_and_voyager_seed");
        let cid = "corp_0".to_string();
        let pid = "empire_0".to_string();
        let cap_sys = w.polities[&pid].capital_system_id.clone();

        w.corps.get_mut(&cid).unwrap().assembly_yards.insert(
            YardScale::Capital,
            AssemblyYardState {
                scale: YardScale::Capital,
                berths: 2,
                daily_labor_per_berth: 22,
            },
        );
        for (res, amt) in [
            ("minerals", 8_000),
            ("energy", 8_000),
            ("alloys", 8_000),
            ("composites", 6_000),
            ("superconductors", 6_000),
            ("armor_plate", 6_000),
        ] {
            w.assets
                .add_stock(
                    OwnerId::Market(pid.clone()),
                    LocationId::System(cap_sys.clone()),
                    ItemKey::resource(res),
                    None,
                    Milli::from_int(amt),
                )
                .unwrap();
        }
        w.polities
            .get_mut(&pid)
            .unwrap()
            .pop_pools
            .values_mut()
            .next()
            .unwrap()
            .civilian_persons += 300_000;
        w.polities.get_mut(&pid).unwrap().last_monthly_tax_revenue = Milli::from_int(2_800);

        let mut swarm_pol = w.polities["empire_1"].clone();
        swarm_pol.id = VOID_SWARM_POLITY_ID.into();
        swarm_pol.fleets.clear();
        swarm_pol.pop_pools.clear();
        w.polities.insert(VOID_SWARM_POLITY_ID.into(), swarm_pol);
        spawn_test_enemy_lego_fleet(
            &mut w,
            VOID_SWARM_POLITY_ID,
            &cap_sys,
            BlockChassisTier::Medium,
            AiShipDoctrine::SpinalKineticKiter,
            10,
            "噬星战虫",
        );

        let nomad_id = w
            .governance
            .voyager_book
            .nomad_guilds
            .keys()
            .next()
            .cloned()
            .unwrap();
        w.ledger
            .transfer(
                AccountId::Polity("empire_2".into()),
                AccountId::NpcEco(nomad_id.clone()),
                Milli::from_int(4_000),
                "fund_nomad_for_commission_test",
                None,
            )
            .unwrap();
        for donor_corp in ["corp_1", "corp_2", "corp_3", "corp_4", "corp_5"] {
            w.ledger
                .transfer(
                    AccountId::Corp(donor_corp.into()),
                    AccountId::Polity(pid.clone()),
                    Milli::from_int(5_000),
                    "fund_empire0_capital_pitch_treasury",
                    None,
                )
                .unwrap();
        }
        w.ledger
            .transfer(
                AccountId::Corp("corp_6".into()),
                AccountId::Corp(cid.clone()),
                Milli::from_int(5_500),
                "fund_corp0_dual_capital_working_cash",
                None,
            )
            .unwrap();
        for npc_id in ["npc_mining_guild", "npc_energy_grid", "npc_shipyard_iron"] {
            w.ledger
                .transfer(
                    AccountId::NpcEco(npc_id.into()),
                    AccountId::Corp(cid.clone()),
                    Milli::from_int(3_500),
                    "fund_corp0_dual_capital_working_cash_npc",
                    None,
                )
                .unwrap();
        }
        w.governance.voyager_book.open_commissions.insert(
            "vcomm_test_1".into(),
            VoyagerShipCommission {
                commission_id: "vcomm_test_1".into(),
                client: VoyagerCommissionClient::NomadGuild {
                    guild_id: nomad_id.clone(),
                },
                client_name: "天风自由船团".into(),
                title_zh: "天风远洋武装方舟定制单".into(),
                proposed_ship_name: "天风二号方舟".into(),
                hull_class: HullClass::Battleship,
                yard_scale: YardScale::Capital,
                offered_price: Milli::from_int(5_800),
                advance_tranche: Milli::from_int(4_350),
                delivery_retention: Milli::from_int(1_450),
                preferred_layout: synthesize_voyager_ark_layout(),
                created_day: w.clock.day,
                expires_day: w.clock.day + 60,
            },
        );

        let cmds1 = plan_corp_prm_plus_ship_design_and_sales_month(&w, &w.corps[&cid]);
        assert!(cmds1
            .iter()
            .any(|(_, c)| matches!(c, SeatCommand::DesignMacroBlockBlueprint { .. })));
        assert!(cmds1
            .iter()
            .any(|(_, c)| matches!(c, SeatCommand::AcceptVoyagerOrNomadCommission { .. })));
        let mut seq = 1u64;
        for (seat, cmd) in cmds1 {
            exec_ok(&mut w, seq, seat, cmd, "Month 1 cmd");
            seq += 1;
        }
        assert!(w.governance.voyager_book.open_commissions.is_empty());
        w.ledger.verify_invariants().unwrap();

        let cmds2 = plan_corp_prm_plus_ship_design_and_sales_month(&w, &w.corps[&cid]);
        let pitch_cmd = cmds2
            .iter()
            .find(|(_, c)| matches!(c, SeatCommand::PitchBlueprintToPolity { .. }))
            .cloned();
        assert!(
            pitch_cmd.is_some(),
            "Corp must pitch newly designed counter-swarm LEGO blueprint to Admiralty: {cmds2:?}"
        );
        let (p_seat, p_cmd) = pitch_cmd.unwrap();
        exec_ok(&mut w, seq, p_seat, p_cmd, "PitchBlueprintToPolity");
        assert_eq!(w.contracts.pitch_book.proposals.len(), 1);
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn workshop_switches_to_dedicated_flow_line_on_batch_orders_and_back_to_flexible_job_shop_on_prototypes() {
        let mut w = make_7civ_7corp_world("flow_vs_flexible_seed");
        let cid = "corp_0".to_string();
        let pid = "empire_0".to_string();

        w.contracts.procurements.insert(
            "ctr_batch_corv".into(),
            ProcurementContract {
                id: "ctr_batch_corv".into(),
                buyer_polity: pid.clone(),
                seller_is_player_corp: true,
                seller_id: cid.clone(),
                blueprint_id: Some("bp_corvette_mk1".into()),
                hull_class: HullClass::Corvette,
                total_price: Milli::from_int(3_200),
                tax_bp_at_award: 1_500,
                deadline_day: w.clock.day + 180,
                is_requisition: false,
                lots: (0..4)
                    .map(|i| crate::v2::types::DeliveryLot {
                        lot_id: format!("lot_b_{i}"),
                        contract_id: "ctr_batch_corv".into(),
                        unit_price: Milli::from_int(800),
                        advance_released: true,
                        progress_released: false,
                        retention_released: false,
                        build_job_id: None,
                        delivered_ship_id: None,
                        status: DeliveryLotStatus::Queued,
                    })
                    .collect(),
                status: ProcurementStatus::Active,
                settlement_mode: SettlementMode::LegacyPrepaid,
                milestone_schedule: None,
                spec_revision: 0,
                law_epoch: 0,
            },
        );

        let mut avail = Milli::from_int(4_000);
        let flow_cmds = plan_workshop_production_line_commands(&w, &w.corps[&cid], &mut avail);
        assert!(
            flow_cmds.iter().any(|(_, c)| matches!(
                c,
                SeatCommand::ConfigureProductionLine {
                    line_mode: ProductionLineMode::DedicatedFlowLine,
                    assigned_component_ids,
                    ..
                } if !assigned_component_ids.is_empty()
            )),
            "Standardized >=3 hull batch must switch workshops into DedicatedFlowLine: {flow_cmds:?}"
        );
        let mut seq = 1u64;
        for (seat, cmd) in flow_cmds {
            exec_ok(&mut w, seq, seat, cmd, "DedicatedFlowLine command");
            seq += 1;
        }
        assert!(w.corps[&cid]
            .workshops
            .values()
            .any(|ws| ws.line_mode == ProductionLineMode::DedicatedFlowLine));

        for ws in w.corps.get_mut(&cid).unwrap().workshops.values_mut() {
            ws.retool_days_left = 0;
        }
        w.contracts.procurements.clear();
        let hq_sys = w.corps[&cid].hq_system_id.clone();
        for (idx, bp_id) in ["bp_battleship_mk1", "bp_cruiser_mk1", "bp_colony_mk1"]
            .into_iter()
            .enumerate()
        {
            let bp = w.corps[&cid].blueprints[bp_id].clone();
            w.corps
                .get_mut(&cid)
                .unwrap()
                .shipyard_jobs
                .push(ShipyardJobV2 {
                    materials_prepaid: BTreeMap::new(),
                    spot_replacement: false,
                    materials_ordered: BTreeMap::new(),
                    materials_due: BTreeMap::new(),
                    procurement_channel: JitProcurementChannel::AutoCheapest,
                    staging_deadline_day: w.clock.day + 90,
                    locked_unused_stock: BTreeMap::new(),
                    failed_suppliers: BTreeMap::new(),
                    id: format!("proto_job_{idx}"),
                    blueprint_id: bp.id.clone(),
                    contract_id: None,
                    lot_id: None,
                    house_deal_id: None,
                    deployment_mode: "contract".into(),
                    yard_scale: Some(bp.hull_class.yard_scale()),
                    hull_custom_name: None,
                    keel_laid_day: w.clock.day,
                    frozen_origin: None,
                    is_prototype_trial: true,
                    l2_parts_prestocked: 0,
                    total_labor: 800,
                    completed_labor: 100,
                    stage_index: 1,
                    bom_cost_paid: Milli::from_int(600),
                    system_id: hq_sys.clone(),
                    frozen_blueprint: Some(bp),
                    settlement_mode: SettlementMode::LegacyPrepaid,
                    milestone_schedule: None,
                    spec_revision: 0,
                    law_epoch: 0,
                });
        }

        let mut avail2 = Milli::from_int(4_000);
        let flex_cmds = plan_workshop_production_line_commands(&w, &w.corps[&cid], &mut avail2);
        assert!(
            flex_cmds.iter().any(|(_, c)| matches!(
                c,
                SeatCommand::ConfigureProductionLine {
                    line_mode: ProductionLineMode::FlexibleJobShop,
                    ..
                }
            )),
            "Bespoke multi-variant prototypes must switch workshops back to FlexibleJobShop: {flex_cmds:?}"
        );
        for (seat, cmd) in flex_cmds {
            exec_ok(&mut w, seq, seat, cmd, "FlexibleJobShop switch");
            seq += 1;
        }
        assert!(w.corps[&cid]
            .workshops
            .values()
            .all(|ws| ws.line_mode == ProductionLineMode::FlexibleJobShop));
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn slipway_scheduler_moves_stalled_rolling_milestone_to_layup_mooring_and_forecloses_at_1080_days() {
        let mut w = make_7civ_7corp_world("layup_anti_deadlock_seed");
        let cid = "corp_0".to_string();
        let pid = "empire_0".to_string();
        let bp = w.corps[&cid].blueprints["bp_cruiser_mk1"].clone();

        let sched = RollingMilestoneSchedule {
            stages: vec![
                MilestoneStageEscrow {
                    stage_index: 0,
                    material_pass_through: Milli::from_int(300),
                    service_fee: Milli::from_int(200),
                    funded: true,
                    material_released: Milli::from_int(300),
                    service_released: Milli::from_int(200),
                    completed: true,
                },
                MilestoneStageEscrow {
                    stage_index: 1,
                    material_pass_through: Milli::from_int(300),
                    service_fee: Milli::from_int(200),
                    funded: false,
                    material_released: Milli::ZERO,
                    service_released: Milli::ZERO,
                    completed: false,
                },
            ],
            current_stage: 1,
            funding_hold: true,
            funding_hold_days: 92,
            in_layup_mooring: false,
        };
        w.contracts.procurements.insert(
            "ctr_stall_1".into(),
            ProcurementContract {
                id: "ctr_stall_1".into(),
                buyer_polity: pid,
                seller_is_player_corp: true,
                seller_id: cid.clone(),
                blueprint_id: Some(bp.id.clone()),
                hull_class: HullClass::Cruiser,
                total_price: Milli::from_int(1_000),
                tax_bp_at_award: 1_500,
                deadline_day: w.clock.day + 300,
                is_requisition: false,
                lots: vec![crate::v2::types::DeliveryLot {
                    lot_id: "lot_stall_1".into(),
                    contract_id: "ctr_stall_1".into(),
                    unit_price: Milli::from_int(1_000),
                    advance_released: true,
                    progress_released: false,
                    retention_released: false,
                    build_job_id: Some("job_stall_1".into()),
                    delivered_ship_id: None,
                    status: DeliveryLotStatus::InProduction,
                }],
                status: ProcurementStatus::Active,
                settlement_mode: SettlementMode::RollingMilestone,
                milestone_schedule: Some(sched.clone()),
                spec_revision: 0,
                law_epoch: 0,
            },
        );
        let hq_sys = w.corps[&cid].hq_system_id.clone();
        w.corps
            .get_mut(&cid)
            .unwrap()
            .shipyard_jobs
            .push(ShipyardJobV2 {
                materials_prepaid: BTreeMap::new(),
                spot_replacement: false,
                materials_ordered: BTreeMap::new(),
                materials_due: BTreeMap::new(),
                procurement_channel: JitProcurementChannel::DomesticOnly,
                staging_deadline_day: w.clock.day + 90,
                locked_unused_stock: BTreeMap::new(),
                failed_suppliers: BTreeMap::new(),
                id: "job_stall_1".into(),
                blueprint_id: bp.id.clone(),
                contract_id: Some("ctr_stall_1".into()),
                lot_id: Some("lot_stall_1".into()),
                house_deal_id: None,
                deployment_mode: "contract".into(),
                yard_scale: Some(YardScale::Medium),
                hull_custom_name: Some("断供巡洋舰".into()),
                keel_laid_day: w.clock.day - 120,
                frozen_origin: None,
                is_prototype_trial: false,
                l2_parts_prestocked: 0,
                total_labor: 1_000,
                completed_labor: 500,
                stage_index: 2,
                bom_cost_paid: Milli::from_int(500),
                system_id: hq_sys,
                frozen_blueprint: Some(bp),
                settlement_mode: SettlementMode::RollingMilestone,
                milestone_schedule: Some(sched),
                spec_revision: 0,
                law_epoch: 0,
            });

        let cmds_tow = react_corp_game_daily(&w, &w.corps[&cid]);
        let tow_cmd = cmds_tow
            .iter()
            .find(|(_, c)| {
                matches!(
                    c,
                    SeatCommand::MoveBuildJobToLayupMooring {
                        job_id,
                        resume_to_slipway: false
                    } if job_id == "job_stall_1"
                )
            })
            .cloned()
            .expect("Must emit MoveBuildJobToLayupMooring past 90d FundingHold");
        exec_ok(&mut w, 1, tow_cmd.0, tow_cmd.1, "MoveBuildJobToLayupMooring");
        assert!(w.corps[&cid].shipyard_jobs[0].is_in_layup_mooring());

        w.corps.get_mut(&cid).unwrap().shipyard_jobs[0]
            .milestone_schedule
            .as_mut()
            .unwrap()
            .funding_hold_days = 1_085;
        let cmds_fc = react_corp_game_daily(&w, &w.corps[&cid]);
        let fc_cmd = cmds_fc
            .iter()
            .find(|(_, c)| {
                matches!(c, SeatCommand::ForecloseLayupHull { job_id } if job_id == "job_stall_1")
            })
            .cloned()
            .expect("Must emit ForecloseLayupHull at >= 1080d in LayupMooring");
        exec_ok(&mut w, 2, fc_cmd.0, fc_cmd.1, "ForecloseLayupHull");
        assert!(w.corps[&cid].shipyard_jobs.is_empty());
        assert!(w
            .assets
            .ships
            .values()
            .any(|s| s.owner == OwnerId::Corp(cid.clone()) && s.name.contains("断供巡洋舰")));
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn seven_ai_megacorps_diversify_across_distinct_two_frontier_rd_pairs() {
        let mut w = make_7civ_7corp_world("seven_corp_rd_diversify_seed");
        let cmds = plan_all_ai_corps_parallel(&w, &V2AiWeights::default());

        let mut pairs: BTreeSet<(String, String)> = BTreeSet::new();
        let mut frontiers_covered: BTreeSet<String> = BTreeSet::new();
        let mut rd_cmds_count = 0usize;
        let mut seq = 1u64;

        for (seat, cmd) in cmds {
            if let SeatCommand::SetActiveRdFrontiers { ref frontiers, .. } = cmd {
                assert_eq!(
                    frontiers.len(),
                    2,
                    "Each AI Corp must focus on exactly 2 TechFrontiers (1x golden org zone): {frontiers:?}"
                );
                let mut sorted_pair = frontiers.clone();
                sorted_pair.sort();
                for f in &sorted_pair {
                    frontiers_covered.insert(f.clone());
                }
                pairs.insert((sorted_pair[0].clone(), sorted_pair[1].clone()));
                rd_cmds_count += 1;

                exec_ok(&mut w, seq, seat, cmd, "SetActiveRdFrontiers");
                seq += 1;
            }
        }

        assert_eq!(rd_cmds_count, 7, "All 7 AI MegaCorps must schedule 2-frontier R&D");
        assert!(
            pairs.len() >= 4,
            "7 AI MegaCorps must diversify across >= 4 distinct TechFrontier pairs, got {}: {:?}",
            pairs.len(),
            pairs
        );
        assert!(
            frontiers_covered.len() >= 5,
            "7 AI MegaCorps should collectively cover >= 5 of the 6 galactic TechFrontiers, got {:?}",
            frontiers_covered
        );
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn megacorps_publish_breakthrough_patents_cross_license_and_cap_symbiotic_equity_15_to_45_pct() {
        let mut w = make_7civ_7corp_world("patent_and_symbiotic_equity_seed");
        let cid = "corp_0".to_string();
        let pid = "empire_0".to_string();

        w.ledger
            .transfer(
                AccountId::Polity(pid.clone()),
                AccountId::Corp(cid.clone()),
                Milli::from_int(16_000),
                "fund_corp_for_equity_and_patent_test",
                None,
            )
            .unwrap();

        let ranked = score_corp_comparative_advantage_frontiers(&w, &w.corps[&cid]);
        let top1 = ranked[0].0;
        let top2 = ranked[1].0;
        let comp_frontier = ranked
            .iter()
            .map(|(f, _)| *f)
            .find(|f| *f != top1 && *f != top2)
            .unwrap();
        w.contracts
            .patent_ecosystem
            .corp_rd_plans
            .get_mut(&cid)
            .unwrap()
            .frontiers
            .get_mut(&top1)
            .unwrap()
            .own_gen = 3;

        let v_house_id = "vhouse_deep_1".to_string();
        w.ledger
            .transfer(
                AccountId::Polity(pid.clone()),
                AccountId::NobleHouse(v_house_id.clone()),
                Milli::from_int(1_000),
                "seed_voyager_house",
                None,
            )
            .unwrap();
        let cap_pl = w.polities[&pid].capital_planet_id.clone();
        let cap_sys = w.polities[&pid].capital_system_id.clone();
        w.governance.voyager_book.charters.insert(
            v_house_id.clone(),
            VoyageCharterRecord::new(
                v_house_id.clone(),
                "星澜远洋世家".into(),
                pid.clone(),
                cap_pl,
                VoyageCharterStage::Operating {
                    voyage_due_bp: 2_500,
                    charter_fee_paid: Milli::from_int(687),
                    flagship_id: "shp_dummy".into(),
                    current_system_id: cap_sys.clone(),
                    dest_system_id: cap_sys,
                    cargo_lots_avg_cost: BTreeMap::new(),
                    loss_carry: Milli::ZERO,
                    cumulative_profit: Milli::ZERO,
                    cumulative_tribute_paid: Milli::ZERO,
                },
                w.clock.day,
            ),
        );
        let v_listing_id = crate::v2::patent_ecosystem::publish_voyager_house_patent_listing(
            &mut w,
            &v_house_id,
            "星澜远洋世家",
            "voy_gen3_comp",
            format!("{} 远洋深空实测 Gen.3 专利", comp_frontier.label_zh()),
            comp_frontier,
            3,
        )
        .expect("Voyager Gen.3 listing must publish");

        let mut saw_publish = false;
        let mut saw_license = false;
        let mut saw_voyager_license = false;
        let mut saw_equity = false;
        let mut seq = 1u64;

        for _round in 0..5 {
            let mut reserved = Milli::ZERO;
            let cmds = plan_corp_rd_patents_and_vendors_month(&w, &w.corps[&cid], &mut reserved);
            for (seat, cmd) in cmds {
                match &cmd {
                    SeatCommand::PublishPatentListing { .. } => saw_publish = true,
                    SeatCommand::LicenseVendorPatent { vendor_id, .. } => {
                        saw_license = true;
                        if vendor_id == &v_listing_id {
                            saw_voyager_license = true;
                        }
                    }
                    SeatCommand::AcquireVendorEquity {
                        target_share_bp, ..
                    } => {
                        assert!(
                            (1_500..=4_500).contains(target_share_bp),
                            "Symbiotic vendor equity must stay strictly in 15%..=45% (1500..=4500 bp), got {target_share_bp}"
                        );
                        saw_equity = true;
                    }
                    _ => {}
                }
                exec_ok(&mut w, seq, seat, cmd, "Patent/Vendor command");
                seq += 1;
            }
        }

        assert!(saw_publish, "AI Corp must publish Gen.3 breakthrough onto PatentExchange");
        assert!(saw_license, "AI Corp must cross-license higher-gen complementary frontiers");
        assert!(
            saw_voyager_license,
            "AI Corp must be able to cross-license Gen.3 Voyager House patent listing"
        );
        assert!(saw_equity, "AI Corp must acquire symbiotic vendor equity");
        for v in w.contracts.patent_ecosystem.vendors.values() {
            if v.equity_holder_corp.as_deref() == Some(cid.as_str()) {
                assert!(
                    (1_500..=4_500).contains(&v.corp_equity_bp),
                    "Held vendor {} equity {} bp must remain in 15%..=45% symbiotic zone",
                    v.id,
                    v.corp_equity_bp
                );
                assert_eq!(
                    v.volume_learning_mult_bp(),
                    10_000,
                    "Symbiotic stake must preserve 100% vendor civilian volume-learning R&D speed!"
                );
            }
        }
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn vendor_export_embargo_toggles_on_in_inter_human_war_and_lifts_for_void_swarm_or_peace() {
        let mut w = make_7civ_7corp_world("embargo_game_seed");
        let cid = "corp_0".to_string();
        let vid = "tianshu_lattice".to_string();

        if let Some(v) = w.contracts.patent_ecosystem.vendors.get_mut(&vid) {
            v.corp_equity_bp = 10_000;
            v.equity_holder_corp = Some(cid.clone());
            v.embargo_foreign = false;
        }

        w.polities
            .get_mut("empire_0")
            .unwrap()
            .diplomacy
            .insert("empire_1".into(), DiplomaticState::War { war_score_bp: 0 });
        let mut res1 = Milli::ZERO;
        let cmds_war = plan_corp_rd_patents_and_vendors_month(&w, &w.corps[&cid], &mut res1);
        let emb_on = cmds_war
            .iter()
            .find(|(_, c)| {
                matches!(
                    c,
                    SeatCommand::ToggleVendorExportEmbargo {
                        vendor_id,
                        embargo_foreign: true
                    } if vendor_id == &vid
                )
            })
            .cloned()
            .expect("Inter-human war without swarm crisis must enable vendor export embargo");
        exec_ok(&mut w, 1, emb_on.0, emb_on.1, "ToggleVendorExportEmbargo(true)");
        assert!(w.contracts.patent_ecosystem.vendors[&vid].embargo_foreign);

        let mut swarm_pol = w.polities["empire_1"].clone();
        swarm_pol.id = VOID_SWARM_POLITY_ID.into();
        swarm_pol.defeated = false;
        swarm_pol.fleets.clear();
        swarm_pol.pop_pools.clear();
        w.polities.insert(VOID_SWARM_POLITY_ID.into(), swarm_pol);

        let mut res2 = Milli::ZERO;
        let cmds_swarm = plan_corp_rd_patents_and_vendors_month(&w, &w.corps[&cid], &mut res2);
        let emb_off = cmds_swarm
            .iter()
            .find(|(_, c)| {
                matches!(
                    c,
                    SeatCommand::ToggleVendorExportEmbargo {
                        vendor_id,
                        embargo_foreign: false
                    } if vendor_id == &vid
                )
            })
            .cloned()
            .expect("Void Bio-Swarm crisis must lift vendor export embargo for pan-galactic defense");
        exec_ok(&mut w, 2, emb_off.0, emb_off.1, "ToggleVendorExportEmbargo(false)");
        assert!(!w.contracts.patent_ecosystem.vendors[&vid].embargo_foreign);
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn strict_vtruth_isolation_and_rayon_par_iter_bit_exact_determinism() {
        let mut w_a = make_7civ_7corp_world("vtruth_and_rayon_seed");
        let weights = V2AiWeights::default();

        let baseline_eval = evaluate_corp_prm_plus_from_world(&w_a, &w_a.corps["corp_0"]);
        let mut r0_a = Milli::ZERO;
        let baseline_corp0_rd =
            plan_corp_rd_patents_and_vendors_month(&w_a, &w_a.corps["corp_0"], &mut r0_a);
        let baseline_corp0_ship =
            plan_corp_prm_plus_ship_design_and_sales_month(&w_a, &w_a.corps["corp_0"]);
        let baseline_daily_c0: Vec<_> = react_daily(&w_a)
            .into_iter()
            .filter(|(s, _)| matches!(s, Seat::Corp { corp_id } if corp_id == "corp_0"))
            .collect();

        let mut w_b = w_a.clone();
        for c in [&mut w_a, &mut w_b] {
            for law in c.corps.get_mut("corp_0").unwrap().science.physics_laws.values_mut() {
                law.fit_precision_bp = 2_500;
            }
        }
        let pre_mut_eval = evaluate_corp_prm_plus_from_world(&w_a, &w_a.corps["corp_0"]);
        let pre_mut_month: Vec<_> = plan_month_ai(&w_a, &weights)
            .into_iter()
            .filter(|(s, _)| matches!(s, Seat::Corp { corp_id } if corp_id == "corp_0"))
            .collect();

        w_b.rng_secret = "completely_different_top_secret_999999999".into();
        for law in w_b.corps.get_mut("corp_0").unwrap().science.physics_laws.values_mut() {
            law.true_sweet_spot_bp = 9_199;
            law.true_gain_slope_bp = 12_999;
            law.true_instability_knee_bp = 5_001;
        }
        for mat in w_b.corps.get_mut("corp_0").unwrap().science.materials.values_mut() {
            mat.true_stress_ceiling_bp = 13_999;
            mat.true_mass_saving_bp = 13_999;
        }
        let (secret_rival_layout, secret_rival_eval) = synthesize_doctrine_macro_layout(
            None,
            None,
            BlockChassisTier::Capital,
            AiShipDoctrine::BoardingAssaultCarrier,
        );
        w_b.corps.get_mut("corp_1").unwrap().blueprints.insert(
            "bp_rival_top_secret_unshowcased".into(),
            BlueprintV2 {
                id: "bp_rival_top_secret_unshowcased".into(),
                owner_corp: "corp_1".into(),
                name: "绝密未公开跳帮母舰草稿".into(),
                hull_class: HullClass::Battleship,
                thruster_tier: 3,
                armor_tier: 3,
                weapon_tier: 3,
                automation_tier: 2,
                process_id: "proc_standard".into(),
                slots: Vec::new(),
                parent_blueprint_id: None,
                block_number: 1,
                prototype_tested: false,
                maturity_bp: 0,
                patent_id: None,
                specs: secret_rival_eval.synthesized_specs.clone(),
                built_count: 0,
                created_day: w_b.clock.day,
                block_layout: Some(secret_rival_layout),
                block_eval: Some(secret_rival_eval),
            },
        );

        let post_mut_eval = evaluate_corp_prm_plus_from_world(&w_b, &w_b.corps["corp_0"]);
        let post_mut_month: Vec<_> = plan_month_ai(&w_b, &weights)
            .into_iter()
            .filter(|(s, _)| matches!(s, Seat::Corp { corp_id } if corp_id == "corp_0"))
            .collect();
        let mut r0_b = Milli::ZERO;
        let post_corp0_rd =
            plan_corp_rd_patents_and_vendors_month(&w_b, &w_b.corps["corp_0"], &mut r0_b);
        let post_corp0_ship =
            plan_corp_prm_plus_ship_design_and_sales_month(&w_b, &w_b.corps["corp_0"]);
        let post_daily_c0: Vec<_> = react_daily(&w_b)
            .into_iter()
            .filter(|(s, _)| matches!(s, Seat::Corp { corp_id } if corp_id == "corp_0"))
            .collect();

        assert_eq!(pre_mut_eval, post_mut_eval, "vtruth leak in PRM+ evaluation!");
        assert_eq!(
            serde_json::to_string(&pre_mut_month).unwrap(),
            serde_json::to_string(&post_mut_month).unwrap(),
            "vtruth or rival private blueprint leaked into plan_month_ai for corp_0!"
        );
        assert_eq!(
            serde_json::to_string(&baseline_corp0_rd).unwrap(),
            serde_json::to_string(&post_corp0_rd).unwrap()
        );
        assert_eq!(
            serde_json::to_string(&baseline_corp0_ship).unwrap(),
            serde_json::to_string(&post_corp0_ship).unwrap()
        );
        assert_eq!(
            serde_json::to_string(&baseline_daily_c0).unwrap(),
            serde_json::to_string(&post_daily_c0).unwrap()
        );
        let _ = baseline_eval;

        use rayon::prelude::*;
        let ref_par = serde_json::to_string(&plan_all_ai_corps_parallel(&w_a, &weights)).unwrap();
        let repeated: Vec<String> = (0..16)
            .into_par_iter()
            .map(|_| serde_json::to_string(&plan_all_ai_corps_parallel(&w_a, &weights)).unwrap())
            .collect();
        for run_json in &repeated {
            assert_eq!(
                run_json, &ref_par,
                "rayon::par_iter() across 7 AI MegaCorps must be 100% bit-exact!"
            );
        }
    }

    #[test]
    fn post_swarm_purged_prm_plus_pivots_away_from_anti_swarm_to_human_counter() {
        let mut world = make_7civ_7corp_world("post_swarm_prm_pivot_seed");
        let host_pid = world.corps["corp_0"].host_polity_id.clone();
        let rival_pid = world
            .polities
            .keys()
            .find(|pid| pid.as_str() != host_pid.as_str())
            .cloned()
            .unwrap();
        let host_cap = world.polities[&host_pid].capital_system_id.clone();

        for idx in 0..12u32 {
            world.battle_reports.push(BattleReport {
                id: format!("br_swarm_{idx}"),
                day: 20_000 + idx as u64 * 10,
                system_id: host_cap.clone(),
                system_name: "核心星系".into(),
                attacker_polity: host_pid.clone(),
                defender_polity: VOID_SWARM_POLITY_ID.into(),
                attacker_ships_lost: 1,
                defender_ships_lost: 4,
                attacker_crew_lost: 200,
                defender_crew_lost: 0,
                winner_polity: Some(host_pid.clone()),
                rounds: 4,
                summary: "噬星虫巢清剿战".into(),
            });
        }

        world
            .polities
            .get_mut(&host_pid)
            .unwrap()
            .diplomacy
            .insert(rival_pid.clone(), DiplomaticState::War { war_score_bp: 0 });
        world
            .polities
            .get_mut(&rival_pid)
            .unwrap()
            .diplomacy
            .insert(host_pid.clone(), DiplomaticState::War { war_score_bp: 0 });
        let (pd_layout, pd_eval) = synthesize_doctrine_macro_layout(
            None,
            None,
            BlockChassisTier::Capital,
            AiShipDoctrine::HoneycombPDWall,
        );
        for i in 0..4u32 {
            let sid = format!("rival_pd_bb_{i}");
            let mut specs = pd_eval.synthesized_specs.clone();
            specs.hull_class = HullClass::Battleship;
            world.assets.ships.insert(
                sid.clone(),
                ShipInstance {
                    id: sid.clone(),
                    name: format!("重甲堡垒舰 #{i}"),
                    owner: OwnerId::Polity(rival_pid.clone()),
                    blueprint_id: "bp_rival_pd".into(),
                    specs: specs.clone(),
                    hp_milli: specs.max_hp_milli,
                    crew_assigned: 240,
                    training_bp: 10_000,
                    remaining_dv_milli: specs.delta_v_milli,
                    fuel_ratio_bp: 10_000,
                    supply_ratio_bp: 10_000,
                    location: LocationId::System(host_cap.clone()),
                    fleet_id: None,
                    damage_remainder: 0,
                    age_months: 12,
                    origin: None,
                },
            );
            world
                .assets
                .ship_block_layouts
                .insert(sid.clone(), pd_layout.clone());
            world.assets.ship_block_evals.insert(sid, pd_eval.clone());
        }

        for tier in [
            BlockChassisTier::Small,
            BlockChassisTier::Medium,
            BlockChassisTier::Capital,
            BlockChassisTier::Titan,
        ] {
            let (lay, ev) = synthesize_doctrine_macro_layout(
                Some(&world),
                Some(&world.corps["corp_0"]),
                tier,
                AiShipDoctrine::AntiSwarmThermalSweeper,
            );
            let cls = classify_layout_doctrine(&lay);
            assert!(
                ev.synthesized_specs.valid
                    && ev.structural.launch_safe
                    && cls == AiShipDoctrine::AntiSwarmThermalSweeper,
                "AntiSwarmThermalSweeper tier={tier:?} failed: valid={} launch_safe={} cls={cls:?} errs={:?} blocks={:?}",
                ev.synthesized_specs.valid,
                ev.structural.launch_safe,
                ev.synthesized_specs.validation_errors,
                lay.blocks
            );
        }

        world.governance.void_swarm.stage = crate::v2::void_swarm::VoidSwarmStage::BroodInvasion;
        let (threat_during, _) = evaluate_corp_prm_plus_from_world(&world, &world.corps["corp_0"]);
        assert!(threat_during.bio_swarm_share_bp > 0);

        world.governance.void_swarm.stage = crate::v2::void_swarm::VoidSwarmStage::Purged;
        let (threat_post, prm_post) =
            evaluate_corp_prm_plus_from_world(&world, &world.corps["corp_0"]);
        assert_eq!(
            threat_post.bio_swarm_share_bp, 0,
            "purged void swarm must yield 0 live bio_swarm_share_bp"
        );
        assert_ne!(
            prm_post.chosen_doctrine,
            AiShipDoctrine::AntiSwarmThermalSweeper,
            "post-swarm PRM+ must pivot away from AntiSwarmThermalSweeper toward countering surviving human fleets"
        );
    }

    #[cfg(feature = "lua-runtime")]
    #[test]
    fn prm_plus_lua_and_json_override_reverses_doctrine_choice_live() {
        use crate::v2::policy_host::{PolicyHost, V2LuaPolicyHost};

        let mut w = make_7civ_7corp_world("prm_lua_override_seed");
        let host_cap = w.polities["empire_0"].capital_system_id.clone();

        let mut swarm_pol = w.polities["empire_1"].clone();
        swarm_pol.id = VOID_SWARM_POLITY_ID.to_string();
        swarm_pol.name = "噬星母巢虫群".into();
        swarm_pol.defeated = false;
        swarm_pol.fleets.clear();
        swarm_pol.pop_pools.clear();
        w.polities.insert(VOID_SWARM_POLITY_ID.into(), swarm_pol);
        spawn_test_enemy_lego_fleet(
            &mut w,
            VOID_SWARM_POLITY_ID,
            &host_cap,
            BlockChassisTier::Medium,
            AiShipDoctrine::SpinalKineticKiter,
            12,
            "噬星撕裂战虫",
        );

        let swarm_threat = ObservedThreatVector {
            bio_swarm_share_bp: 10_000,
            ..Default::default()
        };

        let base_data = sc_v2_data::types::CompiledV2Data::official_base();
        let base_lua_payoffs =
            compute_doctrine_payoffs_bp_with_data(&base_data, &swarm_threat, &[0; 5]);
        let base_lut_payoffs =
            compute_doctrine_payoffs_bp_with_luts(w.luts(), &swarm_threat, &[0; 5]);
        assert_eq!(base_lua_payoffs, base_lut_payoffs);
        assert_eq!(
            base_lua_payoffs[AiShipDoctrine::AntiSwarmThermalSweeper.index()],
            5_800
        );
        assert_eq!(
            base_lua_payoffs[AiShipDoctrine::ArmedLogisticsArk.index()],
            -4_800
        );

        let (thr_before, prm_before) = evaluate_corp_prm_plus_from_world(&w, &w.corps["corp_0"]);
        assert!(thr_before.bio_swarm_share_bp >= 7_000);
        assert_eq!(
            prm_before.chosen_doctrine,
            AiShipDoctrine::AntiSwarmThermalSweeper
        );
        assert_eq!(
            evaluate_corp_rfq_bid_margin_monthly_lua(&w, true, true, false),
            3_900
        );
        assert_eq!(
            evaluate_corp_rfq_bid_margin_monthly_lua(&w, false, false, true),
            1_200
        );

        let mut custom = (*base_data).clone();
        custom.bundle_hash = format!("{}-prm-override-live", custom.bundle_hash);
        custom
            .prm_and_pricing
            .prm_payoff_matrix
            .get_mut("armed_logistics_ark")
            .expect("armed_logistics_ark row must exist")
            .insert("bio_swarm".to_string(), 9_500);
        *custom
            .merged_json_root
            .pointer_mut("/ai/prm_and_pricing/prm_payoff_matrix/armed_logistics_ark/bio_swarm")
            .expect("armed_logistics_ark bio_swarm pointer must exist") = serde_json::json!(9_500);
        custom.prm_and_pricing.rfq_pricing.base_margin_bp = 2_400;
        *custom
            .merged_json_root
            .pointer_mut("/ai/prm_and_pricing/rfq_pricing/base_margin_bp")
            .expect("rfq_pricing base_margin_bp pointer must exist") = serde_json::json!(2_400);

        let custom_arc = Arc::new(custom);
        let host = V2LuaPolicyHost::compile_and_bake(custom_arc.clone()).unwrap();
        w.bundle_hash = custom_arc.bundle_hash.clone();
        w.bind_runtime(custom_arc.clone(), host.luts());

        let mod_lua_payoffs =
            compute_doctrine_payoffs_bp_with_data(&custom_arc, &swarm_threat, &[0; 5]);
        let mod_lut_payoffs =
            compute_doctrine_payoffs_bp_with_luts(w.luts(), &swarm_threat, &[0; 5]);
        assert_eq!(
            mod_lua_payoffs, mod_lut_payoffs,
            "Direct Lua and Lua-baked prm_payoff_5x8 matrix must be 100% bit-identical!"
        );
        assert_eq!(
            mod_lua_payoffs[AiShipDoctrine::ArmedLogisticsArk.index()],
            9_500
        );
        assert_eq!(
            mod_lua_payoffs[AiShipDoctrine::AntiSwarmThermalSweeper.index()],
            5_800
        );

        let (thr_after, prm_after) = evaluate_corp_prm_plus_from_world(&w, &w.corps["corp_0"]);
        assert!(thr_after.bio_swarm_share_bp >= 7_000);
        assert_eq!(
            prm_after.chosen_doctrine,
            AiShipDoctrine::ArmedLogisticsArk,
            "Overridden PRM+ payoff matrix must reverse doctrine choice to ArmedLogisticsArk live: {prm_after:?}"
        );
        assert_eq!(
            evaluate_corp_rfq_bid_margin_monthly_lua(&w, true, true, false),
            4_500
        );
        assert_eq!(
            evaluate_corp_rfq_bid_margin_monthly_lua(&w, false, false, true),
            1_800
        );
        assert_eq!(w.daily_lua_calls, 0);
    }

    #[cfg(feature = "lua-runtime")]
    #[test]
    fn corp_prm_and_capex_ai_lua_hot_reload_overrides_doctrine_and_rd_frontiers_without_recompile() {
        use crate::v2::policy_host::{PolicyHost, V2LuaPolicyHost};

        let mut w = make_7civ_7corp_world("corp_prm_capex_hot_reload_seed");
        w.corps.get_mut("corp_0").unwrap().assembly_yards.insert(
            YardScale::Capital,
            AssemblyYardState {
                scale: YardScale::Capital,
                berths: 1,
                daily_labor_per_berth: 22,
            },
        );
        let host_cap = w.polities["empire_0"].capital_system_id.clone();

        // Put empire_0 at war against a heavy HoneycombPDWall enemy so baseline chooses SpinalKineticKiter
        w.polities
            .get_mut("empire_0")
            .unwrap()
            .diplomacy
            .insert("empire_1".into(), DiplomaticState::War { war_score_bp: 0 });
        w.polities
            .get_mut("empire_1")
            .unwrap()
            .diplomacy
            .insert("empire_0".into(), DiplomaticState::War { war_score_bp: 0 });
        spawn_test_enemy_lego_fleet(
            &mut w,
            "empire_1",
            &host_cap,
            BlockChassisTier::Capital,
            AiShipDoctrine::HoneycombPDWall,
            5,
            "敌方重甲近防铁乌龟",
        );

        let (_, prm_base) = evaluate_corp_prm_plus_from_world(&w, &w.corps["corp_0"]);
        assert_eq!(prm_base.chosen_doctrine, AiShipDoctrine::SpinalKineticKiter);
        let mut r_base = Milli::ZERO;
        let rd_base = plan_corp_rd_patents_and_vendors_month(&w, &w.corps["corp_0"], &mut r_base);
        let base_frontiers = rd_base
            .iter()
            .find_map(|(_, c)| match c {
                SeatCommand::SetActiveRdFrontiers { frontiers, .. } => Some(frontiers.clone()),
                _ => None,
            })
            .expect("Baseline corp_0 must emit SetActiveRdFrontiers");

        // Live hot-reload `scripts/v2/ai/corp_prm_and_capex_ai.lua` WITHOUT recompiling Rust:
        // 1) Force `evaluate_prm_plus_epochs` to choose `"boarding_assault_carrier"`;
        // 2) Override `score_comparative_advantage_frontiers` to rank `"closed_loop_biosphere"` &
        //    `"magnetic_torch_propulsion"` above all others!
        let base_data = sc_v2_data::types::CompiledV2Data::official_base();
        let mut custom = (*base_data).clone();
        custom.bundle_hash = format!("{}-corp-prm-lua-hot-reload", custom.bundle_hash);
        let orig_lua = custom
            .lua_sources
            .get(CORP_PRM_SCRIPT)
            .expect("corp_prm_and_capex_ai.lua must be mounted")
            .clone();
        let orig_lua = orig_lua.trim_end().strip_suffix("return M").unwrap();
        let patched_lua = format!(
            "{orig_lua}\n\
            local _orig_eval_prm = M.evaluate_prm_plus_epochs\n\
            function M.evaluate_prm_plus_epochs(ctx)\n\
              local st = _orig_eval_prm(ctx)\n\
              st.chosen_doctrine_index = 2\n\
              st.chosen_doctrine = \"boarding_assault_carrier\"\n\
              return st\n\
            end\n\
            function M.score_comparative_advantage_frontiers(ctx)\n\
              return {{\n\
                ranked = {{\n\
                  {{ frontier = \"closed_loop_biosphere\", order_idx = 6, score = 99000 }},\n\
                  {{ frontier = \"magnetic_torch_propulsion\", order_idx = 2, score = 88000 }},\n\
                  {{ frontier = \"thermal_superconductors\", order_idx = 3, score = 1000 }},\n\
                  {{ frontier = \"fire_control_supercomputing\", order_idx = 4, score = 900 }},\n\
                  {{ frontier = \"heavy_naval_ordnance\", order_idx = 5, score = 800 }},\n\
                  {{ frontier = \"keel_gravity_materials\", order_idx = 1, score = 700 }},\n\
                  {{ frontier = \"spacetime_fold_and_comms\", order_idx = 7, score = 600 }},\n\
                }}\n\
              }}\n\
            end\nreturn M\n"
        );
        custom
            .lua_sources
            .insert(CORP_PRM_SCRIPT.to_string(), patched_lua);

        let custom_arc = Arc::new(custom);
        let host = V2LuaPolicyHost::compile_and_bake(custom_arc.clone()).unwrap();
        w.bundle_hash = custom_arc.bundle_hash.clone();
        w.bind_runtime(custom_arc.clone(), host.luts());

        let (_, prm_after) = evaluate_corp_prm_plus_from_world(&w, &w.corps["corp_0"]);
        assert_eq!(
            prm_after.chosen_doctrine,
            AiShipDoctrine::BoardingAssaultCarrier,
            "Hot-reloaded corp_prm_and_capex_ai.lua must switch chosen ship doctrine live!"
        );
        let ship_cmds_after = plan_corp_prm_plus_ship_design_and_sales_month(&w, &w.corps["corp_0"]);
        assert!(
            ship_cmds_after.iter().any(|(_, c)| matches!(
                c,
                SeatCommand::DesignMacroBlockBlueprint { layout, .. }
                    if classify_layout_doctrine_with_data(&custom_arc, layout)
                        == AiShipDoctrine::BoardingAssaultCarrier
            )),
            "Hot-reloaded corp_prm_and_capex_ai.lua must emit BoardingAssaultCarrier blueprint design!"
        );

        let mut r_after = Milli::ZERO;
        let rd_after = plan_corp_rd_patents_and_vendors_month(&w, &w.corps["corp_0"], &mut r_after);
        let after_frontiers = rd_after
            .iter()
            .find_map(|(_, c)| match c {
                SeatCommand::SetActiveRdFrontiers { frontiers, .. } => Some(frontiers.clone()),
                _ => None,
            })
            .expect("Hot-reloaded corp_0 must emit SetActiveRdFrontiers");
        assert_ne!(base_frontiers, after_frontiers);
        assert_eq!(
            after_frontiers,
            vec![
                "closed_loop_biosphere".to_string(),
                "magnetic_torch_propulsion".to_string()
            ]
        );
        assert_eq!(w.daily_lua_calls, 0);
    }

    #[test]
    fn observable_threat_ship_signature_aggregation_is_bit_exact_across_all_ship_kinds() {
        let mut w = make_7civ_7corp_world("ship_sig_agg_parity_seed");
        let host_cap = w.polities["empire_0"].capital_system_id.clone();

        // Active war enemy empire_1; neutral visible polity empire_2 in host_cap.
        w.polities
            .get_mut("empire_0")
            .unwrap()
            .diplomacy
            .insert("empire_1".into(), DiplomaticState::War { war_score_bp: 0 });
        w.polities
            .get_mut("empire_1")
            .unwrap()
            .diplomacy
            .insert("empire_0".into(), DiplomaticState::War { war_score_bp: 0 });

        // 1) Duplicate layout ships across multiple doctrines & hostilities.
        spawn_test_enemy_lego_fleet(
            &mut w,
            "empire_1",
            &host_cap,
            BlockChassisTier::Capital,
            AiShipDoctrine::HoneycombPDWall,
            6,
            "重甲铁壁",
        );
        spawn_test_enemy_lego_fleet(
            &mut w,
            "empire_1",
            &host_cap,
            BlockChassisTier::Medium,
            AiShipDoctrine::BoardingAssaultCarrier,
            5,
            "跳帮母舰",
        );
        spawn_test_enemy_lego_fleet(
            &mut w,
            "empire_2",
            &host_cap,
            BlockChassisTier::Capital,
            AiShipDoctrine::ArmedLogisticsArk,
            4,
            "中立巨舱商舰",
        );

        // 2) Duplicate swarm ships (VOID_SWARM_POLITY_ID) + duplicate non-layout spec ships.
        let (_, base_eval) = synthesize_doctrine_macro_layout(
            None,
            None,
            BlockChassisTier::Small,
            AiShipDoctrine::SpinalKineticKiter,
        );
        let mut spec_wolf = base_eval.synthesized_specs.clone();
        spec_wolf.missile_firepower_milli = 9_000;
        spec_wolf.kinetic_firepower_milli = 1_000;
        spec_wolf.thermal_firepower_milli = 0;

        let mut spec_carrier = base_eval.synthesized_specs.clone();
        spec_carrier.weapon_doctrine = "assault_carrier".to_string();
        spec_carrier.thermal_firepower_milli = 8_000;
        spec_carrier.kinetic_firepower_milli = 1_000;
        spec_carrier.missile_firepower_milli = 1_000;

        let push_non_layout = |w: &mut WorldV2,
                               owner_pid: &str,
                               name: &str,
                               specs: crate::v2::types::FrozenShipSpecs,
                               count: usize| {
                for k in 0..count {
                    let sid = w.ids.alloc("shp");
                    w.assets
                        .register_ship(ShipInstance {
                            id: sid,
                            name: format!("{name}_{k}"),
                            owner: OwnerId::Polity(owner_pid.to_string()),
                            blueprint_id: "bp_agg_test".into(),
                            specs: specs.clone(),
                            hp_milli: specs.max_hp_milli.max(1_000),
                            crew_assigned: specs.crew_nominal,
                            training_bp: 10_000,
                            remaining_dv_milli: specs.delta_v_milli,
                            fuel_ratio_bp: 10_000,
                            supply_ratio_bp: 10_000,
                            location: LocationId::System(host_cap.clone()),
                            fleet_id: None,
                            damage_remainder: 0,
                            age_months: 0,
                            origin: None,
                        })
                        .unwrap();
                }
            };

        push_non_layout(&mut w, VOID_SWARM_POLITY_ID, "噬星战虫", spec_wolf.clone(), 8);
        push_non_layout(&mut w, "empire_1", "狼群护卫", spec_wolf, 7);
        push_non_layout(&mut w, "empire_2", "中立热能航母", spec_carrier, 5);

        let corp = &w.corps["corp_0"];
        let agg_ctx = build_observable_threat_facts_json_impl(&w, corp, true);
        let unagg_ctx = build_observable_threat_facts_json_impl(&w, corp, false);

        let agg_len = agg_ctx["visible_ships"].as_array().unwrap().len();
        let unagg_len = unagg_ctx["visible_ships"].as_array().unwrap().len();
        assert!(
            agg_len < unagg_len && unagg_len >= 35,
            "Expected significant aggregation of duplicate ships: agg={agg_len}, unagg={unagg_len}"
        );

        let data = w.data();
        let tv_rust_agg = fold_threat_facts_from_rules(&agg_ctx, |k, fb| {
            data.i64_at(
                &format!("/ai/corp_doctrine_templates/threat_telemetry/{k}"),
                fb,
            )
        });
        let tv_rust_unagg = fold_threat_facts_from_rules(&unagg_ctx, |k, fb| {
            data.i64_at(
                &format!("/ai/corp_doctrine_templates/threat_telemetry/{k}"),
                fb,
            )
        });
        assert_eq!(
            tv_rust_agg, tv_rust_unagg,
            "Rust folded ObservedThreatVector must be 100% bit-exact after signature aggregation"
        );

        let tv_daily = build_observed_threat_vector_daily(&w, corp);
        assert_eq!(tv_daily, tv_rust_unagg);

        let tv_lua_agg = build_observed_threat_vector(&w, corp);
        assert_eq!(
            tv_lua_agg, tv_rust_unagg,
            "Lua build_observed_threat_vector must be 100% bit-exact with unaggregated reference"
        );
        if let Ok(unagg_val) = crate::v2::policy_host::eval_world_lua_policy(
            &w,
            CORP_PRM_SCRIPT,
            "fold_observed_threat_vector",
            &unagg_ctx,
        ) {
            let tv_lua_unagg: ObservedThreatVector = serde_json::from_value(unagg_val).unwrap();
            assert_eq!(tv_lua_agg, tv_lua_unagg);
        }
    }

    #[test]
    fn observable_threat_battle_report_aggregation_is_bit_exact_across_recency_and_tags() {
        let mut w = make_7civ_7corp_world("battle_report_agg_parity_seed");
        w.clock.day = 1_000;
        let cap_sys = w.polities["empire_0"].capital_system_id.clone();

        // Construct reports covering all 3 recency buckets (recent <= 90d, mid <= 360d, old > 360d)
        // and all 6 tags (swarm, boarding, wolfpack, kiter, armor, none) plus crew-triggered boarding!
        let ages: [u64; 6] = [0, 45, 90, 91, 360, 700];
        let specs: [(&str, &str, u32, u32, i64, &str); 9] = [
            // (attacker, defender, rounds, client_ships_lost, client_crew_lost, summary)
            ("empire_0", VOID_SWARM_POLITY_ID, 4, 2, 12_000, "遭遇噬星战虫"),
            (VOID_SWARM_POLITY_ID, "empire_0", 5, 3, 500, "虫巢伏击"),
            ("empire_0", "empire_1", 3, 1, 200, "敌军跳帮夺舰"),
            ("empire_1", "empire_0", 2, 2, 100, "导弹狼群齐射"),
            ("empire_0", "empire_1", 4, 1, 300, "远程脊柱穿甲炮战"),
            ("empire_1", "empire_0", 7, 2, 400, "蜂窝重甲拉锯"),
            // Crew-triggered boarding on an otherwise "none" report: crew_lost > (lost + 1) * 1500
            ("empire_0", "empire_1", 4, 0, 2_000, "近距离常规交火"),
            // Crew-triggered boarding on an otherwise "armor" report: crew_lost > (lost + 1) * 1500
            ("empire_1", "empire_0", 6, 1, 4_000, "重甲近战"),
            // Plain "none" report (contributes 0 in Lua and is skipped in aggregated buckets)
            ("empire_0", "empire_1", 4, 0, 100, "例行巡逻摩擦"),
        ];

        let mut seq = 0usize;
        for &age in &ages {
            for repeat in 0..3 {
                for &(att, def, rounds, ships_lost, crew_lost, summary) in &specs {
                    seq += 1;
                    let (a_ships, d_ships, a_crew, d_crew) = if att == "empire_0" {
                        (ships_lost + repeat as u32, 0, crew_lost, 0)
                    } else {
                        (0, ships_lost + repeat as u32, 0, crew_lost)
                    };
                    w.battle_reports.push(crate::v2::types::BattleReport {
                        id: format!("br_agg_{seq}"),
                        system_id: cap_sys.clone(),
                        system_name: "TestSys".into(),
                        attacker_polity: att.into(),
                        defender_polity: def.into(),
                        winner_polity: None,
                        day: w.clock.day.saturating_sub(age),
                        rounds: rounds + repeat as u32,
                        attacker_ships_lost: a_ships,
                        defender_ships_lost: d_ships,
                        attacker_crew_lost: a_crew,
                        defender_crew_lost: d_crew,
                        summary: summary.into(),
                    });
                }
            }
        }
        // Unrelated polity battle report must be excluded in both paths
        w.battle_reports.push(crate::v2::types::BattleReport {
            id: "br_unrelated".into(),
            system_id: cap_sys,
            system_name: "TestSys".into(),
            attacker_polity: "empire_2".into(),
            defender_polity: "empire_3".into(),
            winner_polity: None,
            day: w.clock.day,
            rounds: 5,
            attacker_ships_lost: 4,
            defender_ships_lost: 3,
            attacker_crew_lost: 9_000,
            defender_crew_lost: 9_000,
            summary: "导弹跳帮".into(),
        });

        let corp = &w.corps["corp_0"];
        let agg_ctx = build_observable_threat_facts_json_impl(&w, corp, true);
        let unagg_ctx = build_observable_threat_facts_json_impl(&w, corp, false);

        let agg_reps = agg_ctx["battle_reports"].as_array().unwrap().len();
        let unagg_reps = unagg_ctx["battle_reports"].as_array().unwrap().len();
        assert!(
            agg_reps <= 15 && unagg_reps >= 150,
            "Expected lossless battle_reports compression <= 15 rows: agg={agg_reps}, unagg={unagg_reps}"
        );

        let data = w.data();
        let tv_rust_agg = fold_threat_facts_from_rules(&agg_ctx, |k, fb| {
            data.i64_at(
                &format!("/ai/corp_doctrine_templates/threat_telemetry/{k}"),
                fb,
            )
        });
        let tv_rust_unagg = fold_threat_facts_from_rules(&unagg_ctx, |k, fb| {
            data.i64_at(
                &format!("/ai/corp_doctrine_templates/threat_telemetry/{k}"),
                fb,
            )
        });
        assert_eq!(
            tv_rust_agg, tv_rust_unagg,
            "Rust folded ObservedThreatVector must be 100% bit-exact after battle_reports aggregation"
        );

        let tv_daily = build_observed_threat_vector_daily(&w, corp);
        assert_eq!(tv_daily, tv_rust_unagg);

        let tv_lua_agg = build_observed_threat_vector(&w, corp);
        assert_eq!(
            tv_lua_agg, tv_rust_unagg,
            "Lua build_observed_threat_vector must be 100% bit-exact after battle_reports aggregation"
        );
        let unagg_val = crate::v2::policy_host::eval_world_lua_policy(
            &w,
            CORP_PRM_SCRIPT,
            "fold_observed_threat_vector",
            &unagg_ctx,
        )
        .expect("Lua fold_observed_threat_vector must succeed on unaggregated reports");
        let tv_lua_unagg: ObservedThreatVector = serde_json::from_value(unagg_val).unwrap();
        assert_eq!(tv_lua_agg, tv_lua_unagg);
    }
}
