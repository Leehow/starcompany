//! Phase 5C (`p5c-corp-regret-ai`): Corporate Game-Theoretic AI Engine.
//!
//! Implements:
//! 1. **Scale-Invariant Predictive Regret Matching+ (`PRM+`) Non-Transitive Counter-Meta LEGO Ship Architect (`§2.4`)**:
//!    - 5 Non-Transitive `AiShipDoctrine`s (`SpinalKineticKiter`, `HoneycombPDWall`,
//!      `BoardingAssaultCarrier`, `AntiSwarmThermalSweeper`, `ArmedLogisticsArk`) with zero single
//!      dominant ship template;
//!    - Observable-only `ObservedThreatVector` built strictly from public `world.battle_reports`,
//!      active boarding fronts, and visible hostile / `"void_swarm"` fleets (`0` `vtruth` leaks!);
//!    - Pure-integer discounted positive regret recurrence (`PRM+`):
//!      `R_plus[d] = (R_plus[d] * 8_500 / 10_000 + (u(d, E_c) - u_played)).max(0)`;
//!    - Deterministic `6 / 9 / 12 / 16`-cell `MacroBlockLayout` synthesis + up-to-3-pass automatic
//!      4-constraint structural repair (`evaluate_macro_block_layout` + `apply_structural_fix`),
//!      Admiralty pitching (`PitchBlueprintToPolity`, `ReplyPitchCounterOffer`,
//!      `SettleSeaTrialCalibration`), in-port `RefitShipInteriorFitOut`, and
//!      `AcceptVoyagerOrNomadCommission`.
//! 2. **Workshop Production-Line Scheduler (`DedicatedFlowLine` vs `FlexibleJobShop`) & Slipway Anti-Deadlock (`§2.5.1`)**:
//!    - Switches workshops into `ProductionLineMode::DedicatedFlowLine` (`-30%` labor, `-10%` BOM)
//!      when `>= 3` standardized batch hulls dominate a workshop's queue, and back into
//!      `ProductionLineMode::FlexibleJobShop` (`0 Cr` retool) when bespoke prototypes, multi-variant
//!      `Capital`/`Titan` hulls, or diverse refits dominate;
//!    - Selects optimal `JitProcurementChannel`, expands bottleneck yards/workshops/tooling, and
//!      tows stalled `RollingMilestone` hulls into `LayupMooring` (`ForecloseLayupHull` at 1,080d)
//!      so slipways never deadlock.
//! 3. **7-MegaCorp Comparative-Advantage 2-Frontier R&D, Patent Exchange & Symbiotic Vendor Equity (`§2.5.2`)**:
//!    - Focuses each AI Corp on its top 2 comparative-advantage `TechFrontier`s (maximizing
//!      organizational focus share & empirical FoM ceiling with `0` extra multi-frontier surcharge)
//!      so 7 MegaCorps diversify organically;
//!    - Publishes `Gen.2+` breakthroughs (`PublishPatentListing`) and cross-licenses complementary
//!      higher-gen patents (`LicenseVendorPatent`) from `ComponentVendors` and `VoyagerHouse`s
//!      whenever `royalty_cost < quadratic_self_rd_cost`;
//!    - Acquires `15%–45%` (`1_500..=4_500 bp`) symbiotic vendor equity (`AcquireVendorEquity`,
//!      strictly avoiding `>= 50%` buyout R&D damping) and toggles `ToggleVendorExportEmbargo`
//!      on controlled vendors during inter-human wars while lifting embargoes for peacetime exports
//!      or **Void Bio-Swarm** pan-galactic defense.
//!
//! Hard Engineering Invariants:
//! - 100% pure-integer fixed-point arithmetic (`Milli(i64)` / `i64` / `i128` / `bp`), ZERO `f64`/`f32`.
//! - Deterministic `BTreeMap` / `BTreeSet` ONLY (ZERO `HashMap`/`HashSet`), zero `Uuid::new_v4()`.
//! - Strict `vtruth` isolation: NEVER reads `world.rng_secret`, hidden `true_*` physics/material
//!   constants, or rival Corps' private un-showcased draft blueprints.
//! - Stateless read-only `&WorldV2` evaluation 100% compatible with `rayon::par_iter()`.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::milli::Milli;
use crate::v2::ai::V2AiWeights;
use crate::v2::corp_industry::{self, quote_ship_build_jit, TOOLING_CATALOG};
use crate::v2::corp_science::is_process_unlocked;
use crate::v2::military::{compute_frozen_blueprint_specs, is_warship};
use crate::v2::patent_ecosystem::{
    frontier_work_required, TechFrontier, VendorLicenseMode,
};
use crate::v2::ship_blocks::{
    apply_structural_fix_suggestion, evaluate_macro_block_layout, is_multi_cell_span_unlocked,
    resolve_ship_macro_state, BlockChassisTier, FitOutKind, HullShellKind, KeelMaterialTier,
    MacroBlockEvaluation, MacroBlockLayout, MacroBlockPlacement,
};
use crate::v2::ship_pitch::{
    compute_program_build_schedule, evaluate_emergent_naval_sustainability, is_ship_titan_chassis,
    ship_capability_score, PitchKind, PitchStage, SeaTrialOutcome,
    PEACETIME_GENERATIONAL_GAIN_THRESHOLD_BP,
};
use crate::v2::types::{
    AccountId, BlueprintV2, ComponentCategory, ComponentDevStage,
    ControllerKind, CorpDoctrine, CorpState, DeliveryLotStatus, DiplomaticState, FirmSector,
    HullClass, JitProcurementChannel, LocationId, MaterialFamily, OwnerId, PolityState,
    ProcurementStatus, ProductionLineMode, RfqSpec, RfqStatus, Seat, SeatCommand, SettlementMode,
    ShipBuildQuoteV2, ShipInstance, WorldV2, YardScale,
};
use crate::v2::vic3_economy;
use crate::v2::voyagers::{capital_berth_counts, VoyageCharterStage, VoyagerCommissionClient};

/// Canonical polity identifier for the Void Bio-Swarm crisis faction (`深空噬星虫潮`).
pub const VOID_SWARM_POLITY_ID: &str = "void_swarm";

/// Discount factor $\alpha = 8\,500\text{ bp} = 0.85$ in `PRM+` positive regret recurrence.
pub const PRM_PLUS_DISCOUNT_BP: i64 = 8_500;

/// Symbiotic vendor equity bounds (`15%..=45%`, strictly avoiding `>= 50%` buyout R&D damping!).
pub const MIN_SYMBIOTIC_VENDOR_EQUITY_BP: u16 = 1_500;
pub const MAX_SYMBIOTIC_VENDOR_EQUITY_BP: u16 = 4_500;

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
    /// 1. 高速火炬脊柱穿甲舰: high thrust-to-weight `MagneticTorchEngine` + `ArmoredCitadelVault` +
    ///    `HeavyTurretOrSpinalMount` + `FireControlSupercomputer`.
    ///    Counters `HoneycombPDWall` & `AntiSwarmThermalSweeper`; countered by missile/nozzle wolfpacks & flanking boarding.
    SpinalKineticKiter,
    /// 2. 蜂窝重甲近防堡垒舰: dense `HoneycombCellDeck` shear-walls + `PointDefenseArray` + `ArmoredCitadelVault`.
    ///    Counters `BoardingAssaultCarrier` & missile wolfpacks; countered by `SpinalKineticKiter`.
    HoneycombPDWall,
    /// 3. 通高机库跳帮夺舰母舰: `OpenMegaBay` (`AssaultShuttleHangar`) + `HoneycombCellDeck` (`HeavyMarineBarracks` + `FieldHospitalBioLab`).
    ///    Counters hollow `OpenMegaBay` Capital / `ArmedLogisticsArk` & isolated heavy hulls by intact capture; countered by `HoneycombPDWall`.
    BoardingAssaultCarrier,
    /// 4. 抗虫高热能近防清场舰: sustained thermal mounts + dual `PointDefenseArray` + `ThermalRadiatorWing` +
    ///    (`Capital`/`Titan`) `OpenMegaBay` `ShipboardComponentWorkshop`.
    ///    Counters `"void_swarm"` organic broods; countered by civilized `SpinalKineticKiter`.
    AntiSwarmThermalSweeper,
    /// 5. 远洋巨舱工业补给母舰: `OpenMegaBay` (`BulkCargoRacks` + `HeavyOreSolarRefinery` + `ShipboardComponentWorkshop` on `Capital`/`Titan`) + PD.
    ///    High peacetime trade/expeditionary logistics yield; countered by `BoardingAssaultCarrier` & raiders.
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

/// Classify any `MacroBlockLayout` into its closest `AiShipDoctrine` based purely on block topology.
pub fn classify_layout_doctrine(layout: &MacroBlockLayout) -> AiShipDoctrine {
    let mut heavy_guns: i32 = 0;
    let mut pd_cells: i32 = 0;
    let mut radiator_cells: i32 = 0;
    let mut honeycomb_cells: i32 = 0;
    let mut hangar_cells: i32 = 0;
    let mut marine_cells: i32 = 0;
    let mut hospital_cells: i32 = 0;
    let mut fire_ctrl_cells: i32 = 0;
    let mut cargo_refinery_cells: i32 = 0;
    let mut workshop_cells: i32 = 0;

    for blk in &layout.blocks {
        let area = (blk.span_rows.max(1) * blk.span_cols.max(1)) as i32;
        if blk.shell == HullShellKind::HoneycombCellDeck {
            honeycomb_cells += area;
        }
        if let Some(fo) = blk.fitout {
            match fo {
                FitOutKind::HeavyTurretOrSpinalMount => heavy_guns += area,
                FitOutKind::PointDefenseArray => pd_cells += area,
                FitOutKind::ThermalRadiatorWing => radiator_cells += area,
                FitOutKind::AssaultShuttleHangar => hangar_cells += area,
                FitOutKind::HeavyMarineBarracks => marine_cells += area,
                FitOutKind::FieldHospitalBioLab => hospital_cells += area,
                FitOutKind::FireControlSupercomputer => fire_ctrl_cells += area,
                FitOutKind::BulkCargoRacks
                | FitOutKind::HeavyOreSolarRefinery
                | FitOutKind::StarCommercialPromenade => cargo_refinery_cells += area,
                FitOutKind::ShipboardComponentWorkshop | FitOutKind::ShipboardArmsFactory => {
                    workshop_cells += area;
                }
                _ => {}
            }
        }
    }

    if cargo_refinery_cells >= 2 && cargo_refinery_cells >= heavy_guns + hangar_cells {
        return AiShipDoctrine::ArmedLogisticsArk;
    }
    if hangar_cells >= 1 && (hangar_cells + marine_cells + hospital_cells >= 3 || heavy_guns == 0) {
        return AiShipDoctrine::BoardingAssaultCarrier;
    }
    if pd_cells >= 2
        && (radiator_cells >= 2
            || (radiator_cells >= 1 && honeycomb_cells == 0 && heavy_guns == 0))
        && (workshop_cells >= 1 || radiator_cells >= honeycomb_cells)
    {
        return AiShipDoctrine::AntiSwarmThermalSweeper;
    }
    if honeycomb_cells >= 2 && pd_cells >= heavy_guns && fire_ctrl_cells == 0 {
        return AiShipDoctrine::HoneycombPDWall;
    }
    if pd_cells >= 2 && honeycomb_cells >= 3 {
        return AiShipDoctrine::HoneycombPDWall;
    }
    AiShipDoctrine::SpinalKineticKiter
}

// ============================= 2. Observable Threat Telemetry & PRM+ Regret Solver =============================

/// Pure-integer observable enemy fleet & battle telemetry vector (`0..=10_000 bp` per channel).
/// Constructed strictly from public battle reports, active boardings, and visible active fleets
/// (`0` reads of `rng_secret`, hidden `true_*` constants, or rival Corps' private draft blueprints!).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ObservedThreatVector {
    pub total_observed_threat_power: i64,
    /// Heavy armor / Honeycomb PD wall share (`0..=10_000 bp`) -> countered by `SpinalKineticKiter`.
    pub heavy_armor_pd_share_bp: i64,
    /// Boarding assault carrier & marine shuttle share (`0..=10_000 bp`) -> countered by `HoneycombPDWall`.
    pub boarding_assault_share_bp: i64,
    /// Fast missile / nozzle-crippling wolfpack share (`0..=10_000 bp`) -> countered by `HoneycombPDWall`.
    pub missile_wolfpack_share_bp: i64,
    /// Hollow `OpenMegaBay` / expensive low-PD Capital & logistics share (`0..=10_000 bp`) -> countered by `BoardingAssaultCarrier`.
    pub hollow_megabay_capital_share_bp: i64,
    /// Long-range spinal kinetic kiter share (`0..=10_000 bp`) -> countered by wolfpacks / flanking boarding.
    pub spinal_kinetic_share_bp: i64,
    /// Sustained thermal sweeper share (`0..=10_000 bp`) -> countered by `SpinalKineticKiter`.
    pub thermal_sweeper_share_bp: i64,
    /// Void Bio-Swarm (`"void_swarm"`) organic brood share (`0..=10_000 bp`) -> countered by `AntiSwarmThermalSweeper`.
    pub bio_swarm_share_bp: i64,
    /// Weighted enemy acceleration in milli-g.
    pub avg_enemy_accel_milli: i64,
    /// Peacetime low-threat commercial / expeditionary opportunity (`0..=10_000 bp`) -> favors `ArmedLogisticsArk`.
    pub peacetime_logistics_opportunity_bp: i64,
}

const NANO_PER_BP: i128 = 1_000_000_000;
const RAW_SHARE_TO_NANO: i128 = NANO_PER_BP / 10_000;

/// Pure-integer Scale-Invariant Predictive Regret Matching+ (`PRM+`) state over the 5 ship doctrines.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrmPlusRegretState {
    /// Cumulative discounted positive regret $R^+[d]$ (`>= 0`, `i64` basis points).
    pub r_plus_bp: [i64; 5],
    /// High-precision pure-integer internal regret accumulator (`10^9` nano-units per `1 bp`)
    /// preserving exact positive scale invariance without floating-point arithmetic.
    #[serde(default)]
    pub r_plus_nano: [i128; 5],
    /// Latest counterfactual payoffs $u(d, E_c)$ (`i64` basis points).
    pub latest_payoffs_bp: [i64; 5],
    /// Predictive regret-matching scores $\max(0, R^+[d] + \hat{m}_{t+1}[d])$.
    pub predictive_scores_bp: [i64; 5],
    /// Normalized mixed strategy probabilities $\sigma[d] \in [0, 10\,000]$, $\sum \sigma = 10\,000$.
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
/// Safe inside BOTH daily (`react_corp_daily`, `DailyLuaCalls == 0`) and monthly Rayon parallel loops,
/// and automatically reflects custom mods / live `lua-reload` edits via `daily_curves.lua::build_matrices()`.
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

/// Fast zero-Lua (`~15 ns`) counterfactual payoff $u(d, E_c)$ (`i64` basis points) backed by the
/// Lua-baked `prm_payoff_5x8` matrix in `luts`.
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

/// High-precision (`i128` nano-bp) counterfactual payoffs for the 5 ship doctrines executed directly
/// via Layer-2 Lua (`scripts/v2/ai/sovereign_and_corp_ai.lua::compute_prm_doctrine_payoffs`)
/// against the exact `CompiledV2Data` bundle.
/// Strictly for monthly/direct evaluation (NEVER call inside daily hot loops; use
/// `compute_doctrine_payoffs_nano_with_luts(world.luts(), ...)` on hot/daily paths!).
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

/// Counterfactual payoff $u(d, E_c)$ (`i64` basis points) evaluated directly through Layer-2 Lua
/// (`ai/sovereign_and_corp_ai.lua::compute_prm_doctrine_payoffs`) against `data`.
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

fn compute_doctrine_payoffs_nano(
    threat: &ObservedThreatVector,
    own_tech_bonuses_bp: &[i64; 5],
) -> [i128; 5] {
    compute_doctrine_payoffs_nano_with_data(
        &sc_v2_data::types::CompiledV2Data::official_base(),
        threat,
        own_tech_bonuses_bp,
    )
}

/// Compute counterfactual payoff $u(d, E_c)$ (`i64` basis points) of each doctrine $d \in \{0..4\}$
/// against `threat` using the Layer-1 JSON + Layer-2 Lua non-transitive payoff matrix + Corp's own
/// certified tech multipliers.
///
/// Non-transitive dominance cycle (zero dominant template):
/// - `HollowMegaBay / ArmedLogisticsArk` -> beaten by `BoardingAssaultCarrier`
/// - `BoardingAssaultCarrier / MissileWolfpack` -> beaten by `HoneycombPDWall`
/// - `HoneycombPDWall / AntiSwarmThermalSweeper` -> beaten by `SpinalKineticKiter`
/// - `"void_swarm"` Bio-Broods -> beaten by `AntiSwarmThermalSweeper` -> beaten by `SpinalKineticKiter`
/// - Deep peacetime commercial expansion -> favors `ArmedLogisticsArk` -> invites `BoardingAssaultCarrier`.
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
/// Returns `margin_bp` (e.g. `1_800` for `+18%`; add `10_000` for `price_mult_bp`).
/// Strictly for monthly planning / quote policy evaluation (NEVER invoke inside daily hot loops!).
pub fn evaluate_corp_rfq_bid_margin_monthly_lua(
    world: &WorldV2,
    is_monopoly_hull: bool,
    at_war: bool,
    low_cash: bool,
) -> i64 {
    let ctx = serde_json::json!({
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

impl PrmPlusRegretState {
    fn regret_matching_weights_from_i128(scores: &[i128; 5]) -> [i64; 5] {
        let pos_sum: i128 = scores.iter().map(|&x| x.max(0)).sum();
        if pos_sum <= 0 {
            return [2_000; 5];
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

    /// Compute current normalized mixed strategy $\sigma_t \in [0, 10\,000]^5$ ($\sum \sigma_t = 10\,000$)
    /// from positive regrets (uniform `2_000` each when all regrets are `0`).
    pub fn regret_matching_weights_bp(scores: &[i64; 5]) -> [i64; 5] {
        let wide = [
            scores[0] as i128,
            scores[1] as i128,
            scores[2] as i128,
            scores[3] as i128,
            scores[4] as i128,
        ];
        Self::regret_matching_weights_from_i128(&wide)
    }

    fn apply_payoffs_nano(&mut self, payoffs_nano: [i128; 5], played_weights_opt: Option<&[i64; 5]>) {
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
            let discounted_nano = (self.r_plus_nano[d] * (PRM_PLUS_DISCOUNT_BP as i128)) / 10_000;
            self.r_plus_nano[d] = (discounted_nano + inst_regret_nano).max(0);
            pred_nano[d] = (self.r_plus_nano[d] + inst_regret_nano).max(0);

            payoffs_bp[d] = (payoffs_nano[d] / NANO_PER_BP) as i64;
            self.r_plus_bp[d] = (self.r_plus_nano[d] / NANO_PER_BP) as i64;
            pred_scores[d] = (pred_nano[d] / NANO_PER_BP) as i64;
        }

        self.latest_payoffs_bp = payoffs_bp;
        self.predictive_scores_bp = pred_scores;
        self.strategy_weights_bp = Self::regret_matching_weights_from_i128(&pred_nano);
        self.epochs_folded = self.epochs_folded.saturating_add(1);

        // Select doctrine d* with highest predictive score (breaking ties by latest payoff, then index)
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

    /// Execute one pure-integer `PRM+` discounted positive regret update step using the official
    /// Lua payoff matrix (`compute_prm_doctrine_payoffs`):
    /// `R_plus[d] = (R_plus[d] * 8_500 / 10_000 + (u(d, E_c) - u_played)).max(0)`
    /// plus predictive next-step lookahead $\hat{m}_{t+1}[d] = u(d, E_c) - u_{\text{played}}$.
    pub fn step_regret_update(
        &mut self,
        threat: &ObservedThreatVector,
        played_weights_opt: Option<&[i64; 5]>,
        own_tech_bonuses_bp: &[i64; 5],
    ) {
        let payoffs_nano = compute_doctrine_payoffs_nano(threat, own_tech_bonuses_bp);
        self.apply_payoffs_nano(payoffs_nano, played_weights_opt);
    }

    /// Execute one pure-integer `PRM+` discounted positive regret update step backed by the
    /// Lua-baked `"prm_payoff_5x8"` matrix in `luts` (`~15 ns`, zero daily Lua calls).
    pub fn step_regret_update_with_luts(
        &mut self,
        luts: &sc_v2_data::ops::lut::BakedLutBank,
        threat: &ObservedThreatVector,
        played_weights_opt: Option<&[i64; 5]>,
        own_tech_bonuses_bp: &[i64; 5],
    ) {
        let payoffs_nano =
            compute_doctrine_payoffs_nano_with_luts(luts, threat, own_tech_bonuses_bp);
        self.apply_payoffs_nano(payoffs_nano, played_weights_opt);
    }

    /// Execute one pure-integer `PRM+` discounted positive regret update step directly against
    /// `data` via Layer-2 Lua (`ai/sovereign_and_corp_ai.lua::compute_prm_doctrine_payoffs`).
    pub fn step_regret_update_with_data(
        &mut self,
        data: &Arc<sc_v2_data::types::CompiledV2Data>,
        threat: &ObservedThreatVector,
        played_weights_opt: Option<&[i64; 5]>,
        own_tech_bonuses_bp: &[i64; 5],
    ) {
        let payoffs_nano =
            compute_doctrine_payoffs_nano_with_data(data, threat, own_tech_bonuses_bp);
        self.apply_payoffs_nano(payoffs_nano, played_weights_opt);
    }
}

/// Compute `corp`'s own certified component, effective frontier & empirical cosmos bonus (`0..=1_650 bp`) per doctrine.
/// Strictly inspects ONLY `corp`'s own `science.components`, `science.domain_states`, and public/licensed
/// `patent_ecosystem.effective_corp_frontier_gen(&corp.id, ..)` — ZERO rival `vtruth` or hidden cosmos access!
pub fn compute_corp_own_doctrine_tech_bonuses_bp(world: &WorldV2, corp: &CorpState) -> [i64; 5] {
    let mut bonuses = [0i64; 5];
    for d in AiShipDoctrine::ALL {
        let [f1, f2] = d.primary_frontiers();
        let g1 = world
            .contracts
            .patent_ecosystem
            .effective_corp_frontier_gen(&corp.id, f1) as i64;
        let g2 = world
            .contracts
            .patent_ecosystem
            .effective_corp_frontier_gen(&corp.id, f2) as i64;
        let frontier_bonus = ((g1.saturating_sub(1) + g2.saturating_sub(1)) * 135).min(1_050);

        let mut empirical_bonus = 0i64;
        for f in [f1, f2] {
            let dom_id = crate::v2::corp_science::cosmic_domain_for_frontier(f);
            if let Some(ds) = corp.science.domain_states.get(dom_id) {
                let best_ok = ds
                    .pool
                    .all_observations()
                    .into_iter()
                    .filter(|o| o.failure_code == 0)
                    .map(|o| o.y_bp)
                    .max()
                    .unwrap_or(10_000);
                if best_ok > 10_600 {
                    empirical_bonus += ((best_ok - 10_600) / 8).min(300);
                }
            }
        }
        empirical_bonus = empirical_bonus.min(550);

        let mut custom_cert_bonus = 0i64;
        for comp in corp.science.components.values() {
            if !comp.is_baseline_gen0 && comp.stage == ComponentDevStage::Certified {
                let matches_doc = match (d, comp.category, comp.subtype.as_str()) {
                    (
                        AiShipDoctrine::SpinalKineticKiter,
                        ComponentCategory::Thruster | ComponentCategory::Weapon | ComponentCategory::Control,
                        "plasma_pinch" | "railgun" | "railgun_turret" | "quantum_ai_cic" | "ew_firecontrol",
                    ) => true,
                    (
                        AiShipDoctrine::HoneycombPDWall,
                        ComponentCategory::HullShell | ComponentCategory::Weapon,
                        "composite_ceramic" | "reactive_armor" | "point_defense",
                    ) => true,
                    (
                        AiShipDoctrine::BoardingAssaultCarrier,
                        ComponentCategory::Cabin,
                        "crew_habitat" | "damage_control",
                    ) => true,
                    (
                        AiShipDoctrine::AntiSwarmThermalSweeper,
                        ComponentCategory::Radiator | ComponentCategory::Weapon,
                        "droplet_fin" | "droplet_radiator" | "laser" | "point_defense",
                    ) => true,
                    (
                        AiShipDoctrine::ArmedLogisticsArk,
                        ComponentCategory::Cabin | ComponentCategory::HullShell,
                        "cargo_bay" | "mining_rig" | "nanoweave_frame",
                    ) => true,
                    _ => false,
                };
                if matches_doc {
                    custom_cert_bonus = (custom_cert_bonus + 85).min(300);
                }
            }
        }
        bonuses[d.index()] =
            ((frontier_bonus + empirical_bonus + custom_cert_bonus) * 145 / 100).clamp(0, 2_600);
    }
    bonuses
}

/// Compute `corp`'s currently deployed blueprint / active ship doctrine portfolio (`sum == 10_000 bp`).
pub fn compute_corp_deployed_doctrine_mix_bp(world: &WorldV2, corp: &CorpState) -> [i64; 5] {
    let mut raw = [0i64; 5];
    let host_owner = OwnerId::Polity(corp.host_polity_id.clone());

    for bp in corp.blueprints.values() {
        if !bp.specs.valid || !is_warship(bp.hull_class) {
            continue;
        }
        let doc = if let Some(ref layout) = bp.block_layout {
            classify_layout_doctrine(layout)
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
                let doc = classify_layout_doctrine(layout);
                raw[doc.index()] += sh.specs.hull_class.command_size().max(1) as i64;
            }
        }
    }

    let total: i64 = raw.iter().sum();
    if total <= 0 {
        return [2_000; 5];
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

/// Inspect a single visible active `ShipInstance` in space (`world.assets.ships`) and accumulate
/// its observable threat signature into channel accumulators.
/// NEVER reads rival `CorpState.blueprints`! Reads ONLY public `ship.specs` and physical
/// `world.assets.ship_block_layouts.get(&ship.id)` of active ships in space.
#[allow(clippy::too_many_arguments)]
fn accumulate_visible_ship_threat(
    world: &WorldV2,
    ship: &ShipInstance,
    polity_id: &str,
    hostility_mult: i128,
    armor_acc: &mut i128,
    board_acc: &mut i128,
    wolf_acc: &mut i128,
    hollow_acc: &mut i128,
    kiter_acc: &mut i128,
    thm_acc: &mut i128,
    swarm_acc: &mut i128,
    accel_weighted_sum: &mut i128,
    tonnage_sum: &mut i128,
) {
    if ship.hp_milli <= 0 {
        return;
    }
    let cmd_tonnage = (ship.specs.hull_class.command_size().max(1) as i128) * hostility_mult;
    *tonnage_sum += cmd_tonnage;
    *accel_weighted_sum += (ship.specs.accel_milli.max(500) as i128) * cmd_tonnage;

    // 1. Void Bio-Swarm organic brood signature ("void_swarm")
    if polity_id == VOID_SWARM_POLITY_ID
        || ship.name.contains("噬星")
        || ship.name.contains("战虫")
        || ship.name.contains("母巢")
    {
        *swarm_acc += cmd_tonnage * 1_400;
        return;
    }

    // 2. Active physical ship macro-block layout scan (public hull topology of launched ships in space)
    if let Some(layout) = world.assets.ship_block_layouts.get(&ship.id) {
        let mut open_bays = 0i128;
        let mut honeycomb_bays = 0i128;
        let mut hangars = 0i128;
        let mut marines = 0i128;
        let mut pd_bays = 0i128;
        let mut radiators = 0i128;
        let mut heavy_guns = 0i128;
        let mut cargo_ind = 0i128;
        let total_cells = layout.chassis.cell_count().max(1) as i128;

        for blk in &layout.blocks {
            let area = (blk.span_rows.max(1) * blk.span_cols.max(1)) as i128;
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

        if hangars > 0 && (hangars + marines >= 2) {
            *board_acc += cmd_tonnage * (700 + (hangars + marines) * 220);
        }
        // Hollow / expensive OpenMegaBay Capital/Titan/Cruiser hulls (vulnerable to boarding capture!)
        if (open_bays >= 2 || cargo_ind >= 2)
            && matches!(
                layout.chassis,
                BlockChassisTier::Medium | BlockChassisTier::Capital | BlockChassisTier::Titan
            )
            && hangars == 0
        {
            let hollow_ratio = (open_bays * 1_200) / total_cells;
            *hollow_acc += cmd_tonnage * (650 + hollow_ratio);
        }
        if honeycomb_bays >= 2 && pd_bays >= 2 {
            *armor_acc += cmd_tonnage * (750 + (honeycomb_bays + pd_bays) * 160);
        }
        if radiators >= 2 && pd_bays >= 2 && honeycomb_bays <= 1 {
            *thm_acc += cmd_tonnage * 950;
        }
        if heavy_guns >= 2 && pd_bays <= 1 && open_bays == 0 {
            *kiter_acc += cmd_tonnage * (700 + heavy_guns * 180);
        }
        return;
    }

    // 3. Standard / modular non-LEGO ship specs telemetry
    let sp = &ship.specs;
    let fp_tot = (sp.kinetic_firepower_milli.max(0)
        + sp.thermal_firepower_milli.max(0)
        + sp.missile_firepower_milli.max(0))
        .max(sp.firepower_milli.max(1)) as i128;

    if sp.weapon_doctrine == "assault_carrier" {
        *board_acc += cmd_tonnage * 1_100;
    }
    if sp.cargo_cap_milli > 80_000
        || (sp.hull_class.is_capital() && sp.pd_intercept_milli < 25_000 && sp.damage_control_bp < 900)
    {
        *hollow_acc += cmd_tonnage * 950;
    }
    if sp.hull_class.is_small_screen()
        && (sp.missile_firepower_milli as i128 * 100 / fp_tot >= 35
            || sp.evasion_bp >= 1_400
            || sp.accel_milli >= 5_800)
    {
        *wolf_acc += cmd_tonnage * 950;
    } else if sp.missile_firepower_milli as i128 * 100 / fp_tot >= 45 {
        *wolf_acc += cmd_tonnage * 850;
    }

    if sp.thermal_firepower_milli as i128 * 100 / fp_tot >= 45
        || (sp.thermal_resist_bp >= 2_200 && sp.pd_intercept_milli >= 50_000)
    {
        *thm_acc += cmd_tonnage * 900;
    } else if sp.kinetic_resist_bp >= 2_200
        && (sp.pd_intercept_milli >= 40_000 || sp.damage_control_bp >= 1_200 || sp.armor_milli >= 150_000)
    {
        *armor_acc += cmd_tonnage * 950;
    } else if sp.penetration_milli >= 75_000 || sp.kinetic_firepower_milli as i128 * 100 / fp_tot >= 55 {
        *kiter_acc += cmd_tonnage * 850;
    } else {
        *armor_acc += cmd_tonnage * 450;
    }
}

/// Build an observable `ObservedThreatVector` for `corp` strictly from public battle history,
/// active boarding campaigns, and visible hostile / rival / `"void_swarm"` fleets.
pub fn build_observed_threat_vector(world: &WorldV2, corp: &CorpState) -> ObservedThreatVector {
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
    // Also include enemies currently at war with our TradePact defence partners when arms_export is open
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

    // Check systems visible to client polities (owned, surveyed, or bordering owned systems)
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

    let mut armor_acc: i128 = 0;
    let mut board_acc: i128 = 0;
    let mut wolf_acc: i128 = 0;
    let mut hollow_acc: i128 = 0;
    let mut kiter_acc: i128 = 0;
    let mut thm_acc: i128 = 0;
    let mut swarm_acc: i128 = 0;
    let mut accel_weighted_sum: i128 = 0;
    let mut tonnage_sum: i128 = 0;

    // 1. Scan visible hostile & rival fleets / active ships in visible systems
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
        let mult: i128 = if ship_pid == VOID_SWARM_POLITY_ID {
            5
        } else if is_active_enemy {
            4
        } else {
            1
        };
        accumulate_visible_ship_threat(
            world,
            ship,
            ship_pid,
            mult,
            &mut armor_acc,
            &mut board_acc,
            &mut wolf_acc,
            &mut hollow_acc,
            &mut kiter_acc,
            &mut thm_acc,
            &mut swarm_acc,
            &mut accel_weighted_sum,
            &mut tonnage_sum,
        );
    }

    // 2. Scan active Marine boarding campaigns against client ships
    for camp in world.assets.active_boardings.values() {
        if clients.contains(&camp.defender_polity) {
            board_acc += (camp.initial_attacker_marines.max(200) as i128) * 12;
        }
    }

    // 3. Scan recent public `world.battle_reports` involving client polities (last 180 days weighted highest)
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
        let age_days = world.clock.day.saturating_sub(rep.day);
        let recency_w: i128 = if age_days <= 90 {
            4
        } else if age_days <= 360 {
            2
        } else {
            1
        };
        let (client_ships_lost, client_crew_lost) = if client_is_att {
            (rep.attacker_ships_lost as i128, rep.attacker_crew_lost.max(0) as i128)
        } else {
            (rep.defender_ships_lost as i128, rep.defender_crew_lost.max(0) as i128)
        };
        let intensity = (client_ships_lost * 600 + (rep.rounds as i128) * 120 + 400) * recency_w;

        let is_swarm_report = enemy_pid == VOID_SWARM_POLITY_ID
            || rep.summary.contains("噬星")
            || rep.summary.contains("虫巢")
            || rep.summary.contains("战虫");
        if is_swarm_report {
            if !swarm_purged {
                swarm_acc += intensity * 4;
            }
        } else if rep.summary.contains("跳帮") || rep.summary.contains("夺舰") || client_crew_lost > (client_ships_lost + 1) * 1_500 {
            board_acc += intensity * 3;
        } else if rep.summary.contains("导弹") || rep.summary.contains("狼群") || (rep.rounds <= 2 && client_ships_lost > 0) {
            wolf_acc += intensity * 2;
        } else if rep.summary.contains("脊柱") || rep.summary.contains("穿甲") {
            kiter_acc += intensity * 2;
        } else if rep.summary.contains("蜂窝") || rep.rounds >= 6 {
            armor_acc += intensity * 2;
        }
    }

    // 4. Also inspect public logs for early SubspaceTremors bio-swarm pre-warning ("深空引力震颤")
    if !swarm_alive && !swarm_purged {
        let tremor_warned = world
            .logs
            .iter()
            .rev()
            .take(24)
            .any(|l| l.contains("深空引力震颤") || l.contains("噬星虫潮"));
        if tremor_warned {
            swarm_acc += 6_000;
        }
    }

    // 5. --- [spear-shield-combat-intel] Feed salvaged wreckage & Swarm bio-autopsy dossiers into PRM+! ---
    // Shipyards pivot directly into tailored counter-doctrines & refits once clients analyze enemy wreckage.
    for client_pid in &clients {
        let swarm_intel_bp =
            crate::v2::combat_intel::effective_swarm_weakness_intel_bp(world, client_pid);
        if swarm_alive && !swarm_purged && swarm_intel_bp >= 3_500 {
            // Post-breakthrough Swarm weakness discovered: surge AntiSwarmThermalSweeper (Thermal + PD) priority!
            swarm_acc += (swarm_intel_bp as i128) * 24;
        }
        for ((obs, enemy), dossier) in &world.governance.combat_intel {
            if obs != client_pid || enemy == VOID_SWARM_POLITY_ID || dossier.intel_depth_bp < 2_000
            {
                continue;
            }
            if world.polities.get(enemy).is_none_or(|p| p.defeated) {
                continue;
            }
            let w = (dossier.intel_depth_bp as i128) * 3;
            match dossier.recommended_counter {
                crate::v2::combat_intel::CounterStrategyTag::AntiMissileSwarm => {
                    wolf_acc += w;
                }
                crate::v2::combat_intel::CounterStrategyTag::AntiKineticHeavy => {
                    armor_acc += w;
                    kiter_acc += w / 2;
                }
                crate::v2::combat_intel::CounterStrategyTag::AntiThermalBeam => {
                    thm_acc += w;
                }
                crate::v2::combat_intel::CounterStrategyTag::AntiBoardingAssault => {
                    board_acc += w;
                }
                crate::v2::combat_intel::CounterStrategyTag::AntiBioSwarmThermalPd => {
                    if !swarm_purged {
                        swarm_acc += w * 2;
                    }
                }
                crate::v2::combat_intel::CounterStrategyTag::BalancedRecon => {}
            }
        }
    }

    let military_sum = armor_acc + board_acc + wolf_acc + hollow_acc + kiter_acc + thm_acc + swarm_acc;
    let open_commissions = world.governance.voyager_book.open_commissions.len() as i128;
    let trade_pacts = clients.len().saturating_sub(1) as i128;
    let peace_acc: i128 = if active_enemies.is_empty() && swarm_acc == 0 {
        if military_sum == 0 {
            10_000
        } else {
            (open_commissions * 2_500 + trade_pacts * 1_200).min(military_sum / 2)
        }
    } else {
        0
    };

    let grand_total = (military_sum + peace_acc).max(1);
    let norm = |v: i128| -> i64 { ((v * 10_000) / grand_total).clamp(0, 10_000) as i64 };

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
            (accel_weighted_sum / tonnage_sum).clamp(500, 18_000) as i64
        } else {
            3_200
        },
        peacetime_logistics_opportunity_bp: norm(peace_acc),
    }
}

/// Build per-battle historical `ObservedThreatVector` epochs from chronological `world.battle_reports`
/// + final live fleet telemetry, folding `PrmPlusRegretState` deterministically over `&WorldV2`!
pub fn evaluate_corp_prm_plus_from_world(world: &WorldV2, corp: &CorpState) -> (ObservedThreatVector, PrmPlusRegretState) {
    let luts = world.luts();
    let tech_bonuses = compute_corp_own_doctrine_tech_bonuses_bp(world, corp);
    let deployed_mix = compute_corp_deployed_doctrine_mix_bp(world, corp);
    let mut state = PrmPlusRegretState::default();

    let mut clients = BTreeSet::new();
    clients.insert(corp.host_polity_id.clone());
    if let Some(hp) = world.polities.get(&corp.host_polity_id) {
        for (op, dip) in &hp.diplomacy {
            if matches!(dip, DiplomaticState::TradePact) {
                clients.insert(op.clone());
            }
        }
    }

    // Fold up to the most recent 12 chronological battle reports involving client polities.
    // Once the Void Bio-Swarm has been permanently `Purged`, discount extinct swarm battle logs
    // so MegaCorps immediately pivot back to countering surviving human fleet doctrines!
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
    let start_idx = relevant_reports.len().saturating_sub(12);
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
        state.step_regret_update_with_luts(luts, &epoch_vec, None, &tech_bonuses);
    }

    // Final predictive step on live observable threat vector using Corp's actual deployed doctrine mix
    let live_threat = build_observed_threat_vector(world, corp);
    state.step_regret_update_with_luts(luts, &live_threat, Some(&deployed_mix), &tech_bonuses);
    (live_threat, state)
}

// ============================= 3. Deterministic LEGO Layout Synthesis & Auto-Repair =============================

/// Select best unlocked `KeelMaterialTier` and manufacturing `process_id` for `corp` & `doctrine`.
fn select_corp_unlocked_keel_and_process(
    world: Option<&WorldV2>,
    corp: Option<&CorpState>,
    chassis: BlockChassisTier,
    doctrine: AiShipDoctrine,
) -> (KeelMaterialTier, MaterialFamily, String) {
    let unlocked_keels = match (world, corp) {
        (Some(w), Some(c)) => w.contracts.patent_ecosystem.unlocked_keel_materials(&c.id),
        _ => vec![KeelMaterialTier::StandardSteel],
    };
    let best_keel = if unlocked_keels.contains(&KeelMaterialTier::InertialGravityMesh)
        && matches!(chassis, BlockChassisTier::Capital | BlockChassisTier::Titan)
    {
        KeelMaterialTier::InertialGravityMesh
    } else if unlocked_keels.contains(&KeelMaterialTier::CarbonNanoKeel)
        || chassis == BlockChassisTier::Titan
    {
        // Note: `evaluate_macro_block_layout` does not block `CarbonNanoKeel` on Titan preset,
        // and uses unlocked advanced keel whenever available!
        KeelMaterialTier::CarbonNanoKeel
    } else {
        KeelMaterialTier::StandardSteel
    };

    let desired_proc = match doctrine {
        AiShipDoctrine::AntiSwarmThermalSweeper => "proc_cryo_thermal",
        AiShipDoctrine::SpinalKineticKiter | AiShipDoctrine::HoneycombPDWall => "proc_mil_spec",
        AiShipDoctrine::BoardingAssaultCarrier | AiShipDoctrine::ArmedLogisticsArk => {
            "proc_precision_light"
        }
    };
    let proc_id = if let Some(c) = corp {
        if is_process_unlocked(&c.science, &c.unlocked_tags, desired_proc) {
            desired_proc.to_string()
        } else if is_process_unlocked(&c.science, &c.unlocked_tags, "proc_mil_spec") {
            "proc_mil_spec".to_string()
        } else {
            "proc_standard".to_string()
        }
    } else {
        "proc_standard".to_string()
    };

    let mat_fam = match doctrine {
        AiShipDoctrine::HoneycombPDWall => MaterialFamily::MetamaterialArmor,
        AiShipDoctrine::AntiSwarmThermalSweeper => MaterialFamily::Superconductor,
        AiShipDoctrine::ArmedLogisticsArk => MaterialFamily::Nanocomposite,
        _ => MaterialFamily::Superalloy,
    };

    (best_keel, mat_fam, proc_id)
}

/// Apply up to 3 deterministic structural/chassis constraint repair passes so **100% of AI-designed
/// LEGO blueprints pass all 4 physics/gravity/thermal/power constraints** (`valid && launch_safe`).
pub fn auto_repair_macro_block_layout(
    corp: Option<&CorpState>,
    initial_layout: MacroBlockLayout,
) -> (MacroBlockLayout, MacroBlockEvaluation) {
    let mut layout = initial_layout;
    if let Some(c) = corp {
        if !is_process_unlocked(&c.science, &c.unlocked_tags, &layout.process_id) {
            layout.process_id = "proc_standard".to_string();
        }
        // Downgrade any un-unlocked multi-cell blocks cleanly to 1x1 fill before evaluation
        let need_split = layout
            .blocks
            .iter()
            .any(|b| !is_multi_cell_span_unlocked(corp, layout.chassis, b.span_rows, b.span_cols));
        if need_split {
            let mut split_blocks = Vec::new();
            for blk in &layout.blocks {
                if !is_multi_cell_span_unlocked(corp, layout.chassis, blk.span_rows, blk.span_cols) {
                    if let Ok(cov) = blk.covered_cells(layout.chassis) {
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

    let orig_doctrine = classify_layout_doctrine(&layout);

    for _pass in 0..3 {
        let eval = evaluate_macro_block_layout(corp, &layout);
        if eval.synthesized_specs.valid
            && eval.structural.launch_safe
            && eval.structural.fix_suggestions.is_empty()
        {
            return (layout, eval);
        }
        if !eval.structural.fix_suggestions.is_empty() {
            // Pass A: Prefer a structural fix that achieves `valid && launch_safe` while PRESERVING
            // the intended ship doctrine (so e.g. `AntiSwarmThermalSweeper` uses steel girder
            // reinforcement instead of replacing radiators with Honeycomb walls!).
            let mut applied = false;
            if !layout.reinforce_steel_girders {
                let mut steel_cand = layout.clone();
                steel_cand.reinforce_steel_girders = true;
                let steel_eval = evaluate_macro_block_layout(corp, &steel_cand);
                if steel_eval.synthesized_specs.valid
                    && steel_eval.structural.launch_safe
                    && classify_layout_doctrine(&steel_cand) == orig_doctrine
                {
                    layout = steel_cand;
                    applied = true;
                }
            }
            if !applied {
                for sug in &eval.structural.fix_suggestions {
                    let cand = apply_structural_fix_suggestion(&layout, sug);
                    if classify_layout_doctrine(&cand) != orig_doctrine {
                        continue;
                    }
                    let cand_eval = evaluate_macro_block_layout(corp, &cand);
                    if cand_eval.synthesized_specs.valid && cand_eval.structural.launch_safe {
                        layout = cand;
                        applied = true;
                        break;
                    }
                }
            }
            // Pass B: Fall back to any `valid && launch_safe` suggestion if no doctrine-preserving fix suffices
            if !applied {
                for sug in &eval.structural.fix_suggestions {
                    let cand = apply_structural_fix_suggestion(&layout, sug);
                    let cand_eval = evaluate_macro_block_layout(corp, &cand);
                    if cand_eval.synthesized_specs.valid && cand_eval.structural.launch_safe {
                        layout = cand;
                        applied = true;
                        break;
                    }
                }
            }
            if !applied {
                layout = apply_structural_fix_suggestion(&layout, &eval.structural.fix_suggestions[0]);
            }
        } else {
            // Fallback repair if missing essential engine/reactor/bridge or invalid interior aperture
            layout.reinforce_steel_girders = true;
            break;
        }
    }

    let mut eval = evaluate_macro_block_layout(corp, &layout);
    if !eval.synthesized_specs.valid || !eval.structural.launch_safe {
        layout.reinforce_steel_girders = true;
        if layout.keel_material == KeelMaterialTier::StandardSteel {
            layout.keel_material = KeelMaterialTier::CarbonNanoKeel;
        }
        eval = evaluate_macro_block_layout(corp, &layout);
    }
    (layout, eval)
}

/// Deterministically synthesize and auto-validate a `MacroBlockLayout` (`6 / 9 / 12 / 16` cells)
/// tailored to `(chassis, doctrine)` for `corp`.
pub fn synthesize_doctrine_macro_layout(
    world: Option<&WorldV2>,
    corp: Option<&CorpState>,
    chassis: BlockChassisTier,
    doctrine: AiShipDoctrine,
) -> (MacroBlockLayout, MacroBlockEvaluation) {
    let b = |anchor_cell: u8,
             span_rows: u8,
             span_cols: u8,
             shell: HullShellKind,
             fitout: FitOutKind| MacroBlockPlacement {
        anchor_cell,
        span_rows,
        span_cols,
        shell,
        fitout: Some(fitout),
    };

    let (keel_material, material_family, process_id) =
        select_corp_unlocked_keel_and_process(world, corp, chassis, doctrine);
    let span2_ok = is_multi_cell_span_unlocked(corp, chassis, 2, 1);

    let (blocks, preferred_hull_class) = match (chassis, doctrine) {
        // ===================== 1. SpinalKineticKiter (高速火炬脊柱穿甲舰) =====================
        (BlockChassisTier::Small, AiShipDoctrine::SpinalKineticKiter) => (
            vec![
                b(0, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::HeavyTurretOrSpinalMount),
                b(1, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::ThermalRadiatorWing),
                b(2, 1, 1, HullShellKind::HoneycombCellDeck, FitOutKind::FireControlSupercomputer),
                b(3, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::ArmoredCommandBridge),
                b(4, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
                b(5, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::FusionReactorCore),
            ],
            Some(HullClass::Destroyer),
        ),
        (BlockChassisTier::Medium, AiShipDoctrine::SpinalKineticKiter) => (
            vec![
                b(0, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::HeavyTurretOrSpinalMount),
                b(1, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::HeavyTurretOrSpinalMount),
                b(2, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::ArmoredCommandBridge),
                b(3, 1, 1, HullShellKind::HoneycombCellDeck, FitOutKind::FireControlSupercomputer),
                b(4, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::FusionReactorCore),
                b(5, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::ThermalRadiatorWing),
                b(6, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
                b(7, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::FusionReactorCore),
                b(8, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
            ],
            Some(HullClass::Cruiser),
        ),
        (BlockChassisTier::Capital, AiShipDoctrine::SpinalKineticKiter) => {
            let mut blks = vec![
                b(0, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::HeavyTurretOrSpinalMount),
                b(2, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::HeavyTurretOrSpinalMount),
                b(3, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::ThermalRadiatorWing),
                b(5, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::ThermalRadiatorWing),
                b(6, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::ArmoredCommandBridge),
                b(7, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::FusionReactorCore),
                b(8, 1, 1, HullShellKind::HoneycombCellDeck, FitOutKind::FireControlSupercomputer),
                b(9, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
                b(10, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::FusionReactorCore),
                b(11, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
            ];
            if span2_ok {
                blks.push(b(1, 2, 1, HullShellKind::ExteriorApertureBay, FitOutKind::HeavyTurretOrSpinalMount));
            } else {
                blks.push(b(1, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::HeavyTurretOrSpinalMount));
                blks.push(b(4, 1, 1, HullShellKind::HoneycombCellDeck, FitOutKind::FireControlSupercomputer));
            }
            blks.sort_by_key(|x| x.anchor_cell);
            (blks, Some(HullClass::Battleship))
        }
        (BlockChassisTier::Titan, AiShipDoctrine::SpinalKineticKiter) => {
            let mut blks = vec![
                b(0, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::HeavyTurretOrSpinalMount),
                b(2, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::HeavyTurretOrSpinalMount),
                b(3, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::ThermalRadiatorWing),
                b(5, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::ThermalRadiatorWing),
                b(6, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::PointDefenseArray),
                b(7, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::ArmoredCommandBridge),
                b(8, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::ThermalRadiatorWing),
                b(9, 1, 1, HullShellKind::HoneycombCellDeck, FitOutKind::FireControlSupercomputer),
                b(10, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::FusionReactorCore),
                b(11, 1, 1, HullShellKind::HoneycombCellDeck, FitOutKind::FireControlSupercomputer),
                b(12, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
                b(13, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
                b(14, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
                b(15, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::FusionReactorCore),
            ];
            if span2_ok {
                blks.push(b(1, 2, 1, HullShellKind::ExteriorApertureBay, FitOutKind::HeavyTurretOrSpinalMount));
            } else {
                blks.push(b(1, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::HeavyTurretOrSpinalMount));
                blks.push(b(4, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::FusionReactorCore));
            }
            blks.sort_by_key(|x| x.anchor_cell);
            (blks, Some(HullClass::Battleship))
        }

        // ===================== 2. HoneycombPDWall (蜂窝重甲近防堡垒舰) =====================
        (BlockChassisTier::Small, AiShipDoctrine::HoneycombPDWall) => (
            vec![
                b(0, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::PointDefenseArray),
                b(1, 1, 1, HullShellKind::HoneycombCellDeck, FitOutKind::HeavyMarineBarracks),
                b(2, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::ThermalRadiatorWing),
                b(3, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::ArmoredCommandBridge),
                b(4, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
                b(5, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::FusionReactorCore),
            ],
            Some(HullClass::Corvette),
        ),
        (BlockChassisTier::Medium, AiShipDoctrine::HoneycombPDWall) => (
            vec![
                b(0, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::PointDefenseArray),
                b(1, 1, 1, HullShellKind::HoneycombCellDeck, FitOutKind::HeavyMarineBarracks),
                b(2, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::PointDefenseArray),
                b(3, 1, 1, HullShellKind::HoneycombCellDeck, FitOutKind::HeavyMarineBarracks),
                b(4, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::ArmoredCommandBridge),
                b(5, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::ThermalRadiatorWing),
                b(6, 1, 1, HullShellKind::HoneycombCellDeck, FitOutKind::FieldHospitalBioLab),
                b(7, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
                b(8, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::FusionReactorCore),
            ],
            Some(HullClass::Cruiser),
        ),
        (BlockChassisTier::Capital, AiShipDoctrine::HoneycombPDWall) => (
            vec![
                b(0, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::PointDefenseArray),
                b(1, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::HeavyTurretOrSpinalMount),
                b(2, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::PointDefenseArray),
                b(3, 1, 1, HullShellKind::HoneycombCellDeck, FitOutKind::HeavyMarineBarracks),
                b(4, 1, 1, HullShellKind::HoneycombCellDeck, FitOutKind::FieldHospitalBioLab),
                b(5, 1, 1, HullShellKind::HoneycombCellDeck, FitOutKind::HeavyMarineBarracks),
                b(6, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::PointDefenseArray),
                b(7, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::ArmoredCommandBridge),
                b(8, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::ThermalRadiatorWing),
                b(9, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
                b(10, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::FusionReactorCore),
                b(11, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
            ],
            Some(HullClass::Battleship),
        ),
        (BlockChassisTier::Titan, AiShipDoctrine::HoneycombPDWall) => (
            vec![
                b(0, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::PointDefenseArray),
                b(1, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::HeavyTurretOrSpinalMount),
                b(2, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::PointDefenseArray),
                b(3, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::PointDefenseArray),
                b(4, 1, 1, HullShellKind::HoneycombCellDeck, FitOutKind::HeavyMarineBarracks),
                b(5, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::PointDefenseArray),
                b(6, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::ThermalRadiatorWing),
                b(7, 1, 1, HullShellKind::HoneycombCellDeck, FitOutKind::FieldHospitalBioLab),
                b(8, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::ThermalRadiatorWing),
                b(9, 1, 1, HullShellKind::HoneycombCellDeck, FitOutKind::HeavyMarineBarracks),
                b(10, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::FusionReactorCore),
                b(11, 1, 1, HullShellKind::HoneycombCellDeck, FitOutKind::HeavyMarineBarracks),
                b(12, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
                b(13, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::ArmoredCommandBridge),
                b(14, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
                b(15, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::FusionReactorCore),
            ],
            Some(HullClass::Battleship),
        ),

        // ===================== 3. BoardingAssaultCarrier (通高机库跳帮夺舰母舰) =====================
        (BlockChassisTier::Small, AiShipDoctrine::BoardingAssaultCarrier) => (
            vec![
                b(0, 1, 1, HullShellKind::OpenMegaBay, FitOutKind::AssaultShuttleHangar),
                b(1, 1, 1, HullShellKind::HoneycombCellDeck, FitOutKind::HeavyMarineBarracks),
                b(2, 1, 1, HullShellKind::HoneycombCellDeck, FitOutKind::FieldHospitalBioLab),
                b(3, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::ArmoredCommandBridge),
                b(4, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
                b(5, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::FusionReactorCore),
            ],
            Some(HullClass::Corvette),
        ),
        (BlockChassisTier::Medium, AiShipDoctrine::BoardingAssaultCarrier) => (
            vec![
                b(0, 1, 1, HullShellKind::OpenMegaBay, FitOutKind::AssaultShuttleHangar),
                b(1, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::ArmoredCommandBridge),
                b(2, 1, 1, HullShellKind::OpenMegaBay, FitOutKind::AssaultShuttleHangar),
                b(3, 1, 1, HullShellKind::HoneycombCellDeck, FitOutKind::HeavyMarineBarracks),
                b(4, 1, 1, HullShellKind::HoneycombCellDeck, FitOutKind::FieldHospitalBioLab),
                b(5, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::ThermalRadiatorWing),
                b(6, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
                b(7, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::FusionReactorCore),
                b(8, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
            ],
            Some(HullClass::Cruiser),
        ),
        (BlockChassisTier::Capital, AiShipDoctrine::BoardingAssaultCarrier) => (
            vec![
                b(0, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::PointDefenseArray),
                b(1, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::ArmoredCommandBridge),
                b(2, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::ThermalRadiatorWing),
                b(3, 1, 1, HullShellKind::OpenMegaBay, FitOutKind::AssaultShuttleHangar),
                b(4, 1, 1, HullShellKind::HoneycombCellDeck, FitOutKind::HeavyMarineBarracks),
                b(5, 1, 1, HullShellKind::OpenMegaBay, FitOutKind::AssaultShuttleHangar),
                b(6, 1, 1, HullShellKind::OpenMegaBay, FitOutKind::AssaultShuttleHangar),
                b(7, 1, 1, HullShellKind::HoneycombCellDeck, FitOutKind::FieldHospitalBioLab),
                b(8, 1, 1, HullShellKind::HoneycombCellDeck, FitOutKind::HeavyMarineBarracks),
                b(9, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
                b(10, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::FusionReactorCore),
                b(11, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
            ],
            Some(HullClass::Battleship),
        ),
        (BlockChassisTier::Titan, AiShipDoctrine::BoardingAssaultCarrier) => (
            vec![
                b(0, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::PointDefenseArray),
                b(1, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::ArmoredCommandBridge),
                b(2, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::PointDefenseArray),
                b(3, 1, 1, HullShellKind::OpenMegaBay, FitOutKind::AssaultShuttleHangar),
                b(4, 1, 1, HullShellKind::HoneycombCellDeck, FitOutKind::HeavyMarineBarracks),
                b(5, 1, 1, HullShellKind::OpenMegaBay, FitOutKind::AssaultShuttleHangar),
                b(6, 1, 1, HullShellKind::OpenMegaBay, FitOutKind::AssaultShuttleHangar),
                b(7, 1, 1, HullShellKind::HoneycombCellDeck, FitOutKind::FieldHospitalBioLab),
                b(8, 1, 1, HullShellKind::OpenMegaBay, FitOutKind::AssaultShuttleHangar),
                b(9, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::ThermalRadiatorWing),
                b(10, 1, 1, HullShellKind::HoneycombCellDeck, FitOutKind::HeavyMarineBarracks),
                b(11, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::ThermalRadiatorWing),
                b(12, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
                b(13, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::FusionReactorCore),
                b(14, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
                b(15, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::FusionReactorCore),
            ],
            Some(HullClass::Battleship),
        ),

        // ===================== 4. AntiSwarmThermalSweeper (抗虫高热能近防清场舰) =====================
        (BlockChassisTier::Small, AiShipDoctrine::AntiSwarmThermalSweeper) => (
            vec![
                b(0, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::PointDefenseArray),
                b(1, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::ThermalRadiatorWing),
                b(2, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::PointDefenseArray),
                b(3, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::ThermalRadiatorWing),
                b(4, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
                b(5, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::FusionReactorCore),
            ]
            .into_iter()
            .map(|mut blk| {
                if blk.anchor_cell == 3 {
                    // Small needs 1 bridge; keep dual PD (#0, #2) + ThermalRadiatorWing (#1) + Bridge (#3)!
                    blk.shell = HullShellKind::ArmoredCitadelVault;
                    blk.fitout = Some(FitOutKind::ArmoredCommandBridge);
                }
                blk
            })
            .collect(),
            Some(HullClass::Corvette),
        ),
        (BlockChassisTier::Medium, AiShipDoctrine::AntiSwarmThermalSweeper) => (
            vec![
                b(0, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::HeavyTurretOrSpinalMount),
                b(1, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::PointDefenseArray),
                b(2, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::PointDefenseArray),
                b(3, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::ThermalRadiatorWing),
                b(4, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::ArmoredCommandBridge),
                b(5, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::ThermalRadiatorWing),
                b(6, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
                b(7, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::FusionReactorCore),
                b(8, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
            ],
            Some(HullClass::Cruiser),
        ),
        (BlockChassisTier::Capital, AiShipDoctrine::AntiSwarmThermalSweeper) => (
            vec![
                b(0, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::HeavyTurretOrSpinalMount),
                b(1, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::PointDefenseArray),
                b(2, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::PointDefenseArray),
                b(3, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::ThermalRadiatorWing),
                b(4, 1, 1, HullShellKind::OpenMegaBay, FitOutKind::ShipboardComponentWorkshop),
                b(5, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::ThermalRadiatorWing),
                b(6, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::HeavyTurretOrSpinalMount),
                b(7, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::FusionReactorCore),
                b(8, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::ArmoredCommandBridge),
                b(9, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
                b(10, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::FusionReactorCore),
                b(11, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
            ],
            Some(HullClass::Battleship),
        ),
        (BlockChassisTier::Titan, AiShipDoctrine::AntiSwarmThermalSweeper) => (
            vec![
                b(0, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::HeavyTurretOrSpinalMount),
                b(1, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::HeavyTurretOrSpinalMount),
                b(2, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::PointDefenseArray),
                b(3, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::PointDefenseArray),
                b(4, 1, 1, HullShellKind::OpenMegaBay, FitOutKind::ShipboardComponentWorkshop),
                b(5, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::PointDefenseArray),
                b(6, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::ThermalRadiatorWing),
                b(7, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::ArmoredCommandBridge),
                b(8, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::ThermalRadiatorWing),
                b(9, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::ThermalRadiatorWing),
                b(10, 1, 1, HullShellKind::HoneycombCellDeck, FitOutKind::FieldHospitalBioLab),
                b(11, 1, 1, HullShellKind::HoneycombCellDeck, FitOutKind::FireControlSupercomputer),
                b(12, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
                b(13, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::FusionReactorCore),
                b(14, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
                b(15, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::FusionReactorCore),
            ],
            Some(HullClass::Battleship),
        ),

        // ===================== 5. ArmedLogisticsArk (远洋巨舱工业补给母舰) =====================
        (BlockChassisTier::Small, AiShipDoctrine::ArmedLogisticsArk) => (
            vec![
                b(0, 1, 1, HullShellKind::OpenMegaBay, FitOutKind::BulkCargoRacks),
                b(1, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::ThermalRadiatorWing),
                b(2, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::PointDefenseArray),
                b(3, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::ArmoredCommandBridge),
                b(4, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
                b(5, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::FusionReactorCore),
            ],
            Some(HullClass::Freighter),
        ),
        (BlockChassisTier::Medium, AiShipDoctrine::ArmedLogisticsArk) => (
            vec![
                b(0, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::PointDefenseArray),
                b(1, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::ArmoredCommandBridge),
                b(2, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::ThermalRadiatorWing),
                b(3, 1, 1, HullShellKind::OpenMegaBay, FitOutKind::BulkCargoRacks),
                b(4, 1, 1, HullShellKind::OpenMegaBay, FitOutKind::HeavyOreSolarRefinery),
                b(5, 1, 1, HullShellKind::OpenMegaBay, FitOutKind::BulkCargoRacks),
                b(6, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
                b(7, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::FusionReactorCore),
                b(8, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
            ],
            Some(HullClass::Cruiser),
        ),
        (BlockChassisTier::Capital, AiShipDoctrine::ArmedLogisticsArk) => (
            vec![
                b(0, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::PointDefenseArray),
                b(1, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::ArmoredCommandBridge),
                b(2, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::ThermalRadiatorWing),
                b(3, 1, 1, HullShellKind::OpenMegaBay, FitOutKind::BulkCargoRacks),
                b(4, 1, 1, HullShellKind::OpenMegaBay, FitOutKind::ShipboardComponentWorkshop),
                b(5, 1, 1, HullShellKind::OpenMegaBay, FitOutKind::BulkCargoRacks),
                b(6, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::ThermalRadiatorWing),
                b(7, 1, 1, HullShellKind::OpenMegaBay, FitOutKind::HeavyOreSolarRefinery),
                b(8, 1, 1, HullShellKind::HoneycombCellDeck, FitOutKind::HeavyMarineBarracks),
                b(9, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
                b(10, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::FusionReactorCore),
                b(11, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
            ],
            Some(HullClass::Battleship),
        ),
        (BlockChassisTier::Titan, AiShipDoctrine::ArmedLogisticsArk) => (
            vec![
                b(0, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::PointDefenseArray),
                b(1, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::ArmoredCommandBridge),
                b(2, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::PointDefenseArray),
                b(3, 1, 1, HullShellKind::OpenMegaBay, FitOutKind::BulkCargoRacks),
                b(4, 1, 1, HullShellKind::OpenMegaBay, FitOutKind::ShipboardComponentWorkshop),
                b(5, 1, 1, HullShellKind::OpenMegaBay, FitOutKind::BulkCargoRacks),
                b(6, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::ThermalRadiatorWing),
                b(7, 1, 1, HullShellKind::OpenMegaBay, FitOutKind::HeavyOreSolarRefinery),
                b(8, 1, 1, HullShellKind::ExteriorApertureBay, FitOutKind::ThermalRadiatorWing),
                b(9, 1, 1, HullShellKind::HoneycombCellDeck, FitOutKind::CivilianHabitatCity),
                b(10, 1, 1, HullShellKind::OpenMegaBay, FitOutKind::BulkCargoRacks),
                b(11, 1, 1, HullShellKind::HoneycombCellDeck, FitOutKind::HeavyMarineBarracks),
                b(12, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
                b(13, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::FusionReactorCore),
                b(14, 1, 1, HullShellKind::SternNozzleBay, FitOutKind::MagneticTorchEngine),
                b(15, 1, 1, HullShellKind::ArmoredCitadelVault, FitOutKind::FusionReactorCore),
            ],
            Some(HullClass::Battleship),
        ),
    };

    let raw_layout = MacroBlockLayout {
        chassis,
        blocks,
        reinforce_steel_girders: false,
        keel_material,
        material_family,
        process_id,
        preferred_hull_class,
    };

    auto_repair_macro_block_layout(corp, raw_layout)
}

/// Evaluate counter-utility (`i64` basis points) of an evaluated blueprint/layout against `threat`
/// using the Lua-baked `prm_payoff_5x8` matrix in `luts` (zero daily Lua calls, live mod aware).
pub fn evaluate_blueprint_counter_utility_bp_with_luts(
    luts: &sc_v2_data::ops::lut::BakedLutBank,
    doctrine: AiShipDoctrine,
    eval_opt: Option<&MacroBlockEvaluation>,
    specs: &crate::v2::types::FrozenShipSpecs,
    threat: &ObservedThreatVector,
    own_tech_bonuses_bp: &[i64; 5],
) -> i64 {
    if !specs.valid {
        return -50_000;
    }
    let payoffs = compute_doctrine_payoffs_bp_with_luts(luts, threat, own_tech_bonuses_bp);
    let doc_payoff = payoffs[doctrine.index()];

    let cap_raw = ship_capability_score(specs).max(1);
    let cost_raw = specs.estimated_cost.raw().max(1_000) as i128;
    let eff_ratio_bp = (isqrt_i128((cap_raw * 10_000) / cost_raw) * 18).clamp(200, 3_800) as i64;
    let duty_bonus_bp = if let Some(ev) = eval_opt {
        ((ev.duty_cycle_bp as i64) - 7_500) / 5
            + ((10_000i64.saturating_sub(ev.structural.max_edge_util_bp as i64)) / 10)
    } else {
        0
    };
    doc_payoff * 2 + eff_ratio_bp + duty_bonus_bp
}

/// Evaluate counter-utility (`i64` basis points) of an evaluated blueprint/layout against `threat`.
pub fn evaluate_blueprint_counter_utility_bp(
    doctrine: AiShipDoctrine,
    eval_opt: Option<&MacroBlockEvaluation>,
    specs: &crate::v2::types::FrozenShipSpecs,
    threat: &ObservedThreatVector,
    own_tech_bonuses_bp: &[i64; 5],
) -> i64 {
    if !specs.valid {
        return -50_000;
    }
    let payoffs = compute_doctrine_payoffs_bp(threat, own_tech_bonuses_bp);
    let doc_payoff = payoffs[doctrine.index()];

    let cap_raw = ship_capability_score(specs).max(1);
    let cost_raw = specs.estimated_cost.raw().max(1_000) as i128;
    let eff_ratio_bp = (isqrt_i128((cap_raw * 10_000) / cost_raw) * 18).clamp(200, 3_800) as i64;
    let duty_bonus_bp = if let Some(ev) = eval_opt {
        ((ev.duty_cycle_bp as i64) - 7_500) / 5
            + ((10_000i64.saturating_sub(ev.structural.max_edge_util_bp as i64)) / 10)
    } else {
        0
    };
    doc_payoff * 2 + eff_ratio_bp + duty_bonus_bp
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

fn blueprint_doctrine(bp: &BlueprintV2) -> AiShipDoctrine {
    if let Some(ref l) = bp.block_layout {
        classify_layout_doctrine(l)
    } else if !is_warship(bp.hull_class) {
        AiShipDoctrine::ArmedLogisticsArk
    } else if bp.specs.pd_intercept_milli >= 40_000 && bp.specs.kinetic_resist_bp >= 2_000 {
        AiShipDoctrine::HoneycombPDWall
    } else {
        AiShipDoctrine::SpinalKineticKiter
    }
}

/// Choose the best compliant blueprint for an open `RfqSpec`, preferring `PRM+` counter-doctrine
/// LEGO blueprints whenever they fit within `spec.price_cap_per_ship` and delivery deadlines.
pub fn rank_blueprint_for_rfq_score(
    bp: &BlueprintV2,
    live_due: Milli,
    target_doctrine: AiShipDoctrine,
) -> (u8, Milli, String) {
    let matches_counter = bp.block_layout.is_some() && blueprint_doctrine(bp) == target_doctrine;
    let prio = if matches_counter { 0u8 } else { 1u8 };
    (prio, bp.specs.estimated_cost.max(live_due), bp.id.clone())
}

/// Monthly `PRM+` counter-meta LEGO blueprint synthesis, Admiralty prototype pitching,
/// in-port `RefitShipInteriorFitOut`, and `AcceptVoyagerOrNomadCommission`.
pub fn plan_corp_prm_plus_ship_design_and_sales_month(
    world: &WorldV2,
    corp: &CorpState,
) -> Vec<(Seat, SeatCommand)> {
    let mut cmds = Vec::new();
    let seat = Seat::Corp {
        corp_id: corp.id.clone(),
    };
    // Zero-cost `PRM+` counter-meta blueprint synthesis & Admiralty pitching remain active even during
    // temporary receivership so a stressed yard can pitch counter-Swarm designs and earn its way back;
    // cash-spending self-funded in-port refits remain gated below when `corp.receivership_active`.

    let (threat, prm) = evaluate_corp_prm_plus_from_world(world, corp);
    let d_star = prm.chosen_doctrine;
    let tech_bonuses = compute_corp_own_doctrine_tech_bonuses_bp(world, corp);
    let cur_month = world.clock.month_index();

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

    // Determine eligible chassis tiers ordered by empirically discovered scale polarity in THIS cosmos!
    // Strictly reads ONLY `corp.science.domain_states` (`scale_bp >= 16_000` vs `<= 8_000` yields, ZERO truth access!).
    let mut big_y_sum: i64 = 0;
    let mut big_cnt: i64 = 0;
    let mut small_y_sum: i64 = 0;
    let mut small_cnt: i64 = 0;
    for ds in corp.science.domain_states.values() {
        for o in ds.pool.all_observations() {
            if o.failure_code == 0 {
                if o.scale_bp >= 16_000 {
                    big_y_sum += o.y_bp;
                    big_cnt += 1;
                } else if o.scale_bp <= 8_000 {
                    small_y_sum += o.y_bp;
                    small_cnt += 1;
                }
            }
        }
    }
    let scale_bias = if big_cnt >= 2 && small_cnt >= 2 {
        (big_y_sum / big_cnt) - (small_y_sum / small_cnt)
    } else {
        0
    };

    let mut target_tiers = Vec::new();
    let push_cap = |v: &mut Vec<BlockChassisTier>| {
        if cap_berths > 0 {
            let keel_gen = world
                .contracts
                .patent_ecosystem
                .effective_corp_frontier_gen(&corp.id, TechFrontier::KeelGravityMaterials);
            let any_hegemon_for_titan = keel_gen >= 3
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
                        && evaluate_emergent_naval_sustainability(
                            world,
                            pol,
                            YardScale::Capital,
                            true,
                        )
                        .can_sustain_additional_hull
                });
            if any_hegemon_for_titan {
                v.push(BlockChassisTier::Titan);
            }
            v.push(BlockChassisTier::Capital);
        }
    };
    if scale_bias <= -180 {
        if small_berths > 0 {
            target_tiers.push(BlockChassisTier::Small);
        }
        if med_berths > 0 {
            target_tiers.push(BlockChassisTier::Medium);
        }
        push_cap(&mut target_tiers);
    } else if scale_bias >= 180 {
        push_cap(&mut target_tiers);
        if med_berths > 0 {
            target_tiers.push(BlockChassisTier::Medium);
        }
        if small_berths > 0 {
            target_tiers.push(BlockChassisTier::Small);
        }
    } else {
        // Neutral scale -> Capital & Medium flagship line first, Small screens alongside
        push_cap(&mut target_tiers);
        if med_berths > 0 {
            target_tiers.push(BlockChassisTier::Medium);
        }
        if small_berths > 0 {
            target_tiers.push(BlockChassisTier::Small);
        }
    }

    // 1. Emit `DesignMacroBlockBlueprint` for the highest-priority chassis tier where `d_star`
    //    materially improves counter-utility over the Corp's current LEGO blueprint on that tier!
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
        .chain(
            corp.shipyard_jobs
                .iter()
                .map(|j| j.blueprint_id.clone()),
        )
        .collect();

    let mut designed_this_month = 0usize;
    for &tier in &target_tiers {
        let (cand_layout, cand_eval) =
            synthesize_doctrine_macro_layout(Some(world), Some(corp), tier, d_star);
        if !cand_eval.synthesized_specs.valid || !cand_eval.structural.launch_safe {
            continue;
        }
        let new_util = evaluate_blueprint_counter_utility_bp_with_luts(
            world.luts(),
            d_star,
            Some(&cand_eval),
            &cand_eval.synthesized_specs,
            &threat,
            &tech_bonuses,
        );

        let has_any_same_doc_lego = corp.blueprints.values().any(|b| {
            b.specs.valid
                && b.block_layout.is_some()
                && blueprint_chassis_tier(b) == tier
                && blueprint_doctrine(b) == d_star
        });
        let already_has_same_doc_lego = corp.blueprints.values().any(|b| {
            b.specs.valid
                && b.block_layout.is_some()
                && blueprint_chassis_tier(b) == tier
                && blueprint_doctrine(b) == d_star
                && evaluate_blueprint_counter_utility_bp_with_luts(
                    world.luts(),
                    d_star,
                    b.block_eval.as_ref(),
                    &b.specs,
                    &threat,
                    &tech_bonuses,
                ) + 450
                    >= new_util
        });
        if already_has_same_doc_lego {
            continue;
        }

        let best_existing_lego_util = corp
            .blueprints
            .values()
            .filter(|b| b.specs.valid && b.block_layout.is_some() && blueprint_chassis_tier(b) == tier)
            .map(|b| {
                evaluate_blueprint_counter_utility_bp_with_luts(
                    world.luts(),
                    blueprint_doctrine(b),
                    b.block_eval.as_ref(),
                    &b.specs,
                    &threat,
                    &tech_bonuses,
                )
            })
            .max();

        let improves_counter_utility = match best_existing_lego_util {
            None => true,
            Some(_prev_u)
                if !has_any_same_doc_lego && d_star == AiShipDoctrine::AntiSwarmThermalSweeper =>
            {
                true
            }
            Some(prev_u) => new_util >= prev_u + 450,
        };
        if !improves_counter_utility {
            continue;
        }

        // Reuse an obsolete unbuilt LEGO slot (`built_count == 0`) if safe, preventing 200-yr catalog bloat
        let overwrite_bp_id = corp
            .blueprints
            .values()
            .find(|b| {
                b.built_count == 0
                    && !b.prototype_tested
                    && b.block_layout.is_some()
                    && blueprint_chassis_tier(b) == tier
                    && blueprint_doctrine(b) != d_star
                    && !referenced_bp_ids.contains(&b.id)
            })
            .map(|b| b.id.clone());

        let tier_tag = match tier {
            BlockChassisTier::Small => "轻舰",
            BlockChassisTier::Medium => "巡洋",
            BlockChassisTier::Capital => "主力",
            BlockChassisTier::Titan => "泰坦",
        };
        let bp_name = format!("{}·{}{} M{}", corp.name, d_star.code_tag(), tier_tag, cur_month);
        cmds.push((
            seat.clone(),
            SeatCommand::DesignMacroBlockBlueprint {
                name: bp_name.chars().take(36).collect(),
                layout: cand_layout,
                blueprint_id: overwrite_bp_id,
            },
        ));
        designed_this_month += 1;
        if designed_this_month >= 2 {
            break; // Design up to 2 counter-doctrine chassis tiers per month (e.g. Capital + Medium)
        }
    }

    // 1b. During active Void Bio-Swarm crisis, ensure every MegaCorp fields at least one dedicated
    //     high-PD/thermal `AntiSwarmThermalSweeper` blueprint for coalition defense tenders & pitches!
    let swarm_purged =
        world.governance.void_swarm.stage == crate::v2::void_swarm::VoidSwarmStage::Purged;
    let swarm_crisis_active = !swarm_purged
        && (threat.bio_swarm_share_bp >= 800
            || world
                .polities
                .get(VOID_SWARM_POLITY_ID)
                .is_some_and(|p| !p.defeated && !p.fleets.is_empty()));
    let has_anti_swarm_bp = corp.blueprints.values().any(|b| {
        b.specs.valid
            && b.block_layout.is_some()
            && blueprint_doctrine(b) == AiShipDoctrine::AntiSwarmThermalSweeper
    });
    if designed_this_month < 2
        && swarm_crisis_active
        && !has_anti_swarm_bp
        && d_star != AiShipDoctrine::AntiSwarmThermalSweeper
    {
        let sweeper_tier = [
            BlockChassisTier::Medium,
            BlockChassisTier::Capital,
            BlockChassisTier::Small,
        ]
        .into_iter()
        .find(|t| target_tiers.contains(t));
        if let Some(tier) = sweeper_tier {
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

    // 2. Proactive Admiralty Pitch (`PitchBlueprintToPolity`) prioritizing our counter-doctrine blueprints!
    let has_open_pitch = world
        .contracts
        .pitch_book
        .proposals
        .values()
        .any(|p| p.corp_id == corp.id && p.stage.is_active_open());
    if !has_open_pitch {
        if let Some(pitch_cmd) =
            select_counter_meta_pitch_command(world, corp, d_star, &threat, &tech_bonuses)
        {
            cmds.push((seat.clone(), pitch_cmd));
        }
    }

    // 3. Accept high-margin Voyager House / Nomad Guild Capital or Titan Ark Commissions!
    if let Some(comm_cmd) = select_voyager_or_nomad_commission_command(world, corp) {
        cmds.push((seat.clone(), comm_cmd));
    }

    // 4. Optional fast in-port `RefitShipInteriorFitOut` on Corp-owned docked LEGO hulls when meta shifts
    //    between peacetime commercial trade and wartime combat/anti-swarm mobilization!
    if corp.dividend_payable == Milli::ZERO {
        if let Some(refit_cmd) = select_in_port_counter_fitout_refit(world, corp, d_star, &threat) {
            cmds.push((seat, refit_cmd));
        }
    }

    cmds
}

fn select_counter_meta_pitch_command(
    world: &WorldV2,
    corp: &CorpState,
    d_star: AiShipDoctrine,
    threat: &ObservedThreatVector,
    tech_bonuses: &[i64; 5],
) -> Option<SeatCommand> {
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
        return None;
    }

    let corp_cash = world.ledger.balance(&AccountId::Corp(corp.id.clone()));
    let urgent_threat = threat.bio_swarm_share_bp >= 2_000
        || world
            .polities
            .get(&corp.host_polity_id)
            .is_some_and(|hp| hp.diplomacy.values().any(|d| matches!(d, DiplomaticState::War { .. })));
    let min_gain_bp = if urgent_threat {
        450
    } else {
        PEACETIME_GENERATIONAL_GAIN_THRESHOLD_BP
    };

    let mut best: Option<(i64, String, String, Milli, PitchKind)> = None;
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
        let bp_doc = blueprint_doctrine(bp);

        for target_pol in &target_polities {
            let owner = OwnerId::Polity(target_pol.id.clone());
            let mut active_same = 0u32;
            let mut best_active_specs = None;
            for sh in world.assets.ships.values() {
                if sh.owner == owner && sh.hp_milli > 0 && sh.specs.hull_class == bp.hull_class {
                    if is_titan && !is_ship_titan_chassis(world, &sh.id, &sh.blueprint_id) {
                        continue;
                    }
                    active_same += 1;
                    let better = best_active_specs
                        .as_ref()
                        .is_none_or(|prev| ship_capability_score(&sh.specs) > ship_capability_score(prev));
                    if better {
                        best_active_specs = Some(sh.specs.clone());
                    }
                }
            }
            let ref_specs = best_active_specs.unwrap_or_else(|| {
                compute_frozen_blueprint_specs(bp.hull_class, 1, 1, 1, 0, "proc_standard")
            });
            let gain_bp = (((ship_capability_score(&bp.specs) - ship_capability_score(&ref_specs))
                * 10_000)
                / ship_capability_score(&ref_specs).max(1)) as i64;
            let is_counter_lego = bp.block_layout.is_some() && bp_doc == d_star;
            let counter_floor_bp = if urgent_threat { -4_000 } else { -300 };
            if gain_bp < min_gain_bp && !(is_counter_lego && gain_bp >= counter_floor_bp) {
                continue;
            }

            let sustain = evaluate_emergent_naval_sustainability(world, target_pol, scale, is_titan);
            if is_titan && !sustain.can_sustain_additional_hull {
                continue;
            }
            let p_kind = if !is_titan && active_same > 0 && !sustain.can_sustain_additional_hull {
                PitchKind::FleetModernizationRefit
            } else if !is_titan && active_same >= 2 {
                PitchKind::FleetModernizationRefit
            } else if sustain.can_sustain_additional_hull {
                PitchKind::NewHullProgram
            } else {
                continue;
            };

            let sched = compute_program_build_schedule(world, &corp.id, &target_pol.id, bp, p_kind);
            let advance_35 = sched.monopoly_series_unit_price.mul_bp(3_400);
            if corp_cash + advance_35 < sched.estimated_direct_cost + Milli::from_int(250) {
                continue;
            }
            let pol_reserve =
                crate::v2::public_finance::reserve(world, target_pol) + Milli::from_int(800);
            let pol_spendable = (world
                .ledger
                .balance(&AccountId::Polity(target_pol.id.clone()))
                - pol_reserve)
                .max(Milli::ZERO);
            if pol_spendable < sched.monopoly_series_unit_price.mul_bp(6_000) {
                continue;
            }

            let counter_u = evaluate_blueprint_counter_utility_bp_with_luts(
                world.luts(),
                bp_doc,
                bp.block_eval.as_ref(),
                &bp.specs,
                threat,
                tech_bonuses,
            );
            let score = counter_u
                + gain_bp
                + if is_counter_lego { 3_500 } else { 0 }
                + if is_titan { 2_500 } else { 0 };
            if best.as_ref().is_none_or(|b| score > b.0) {
                best = Some((
                    score,
                    bp.id.clone(),
                    target_pol.id.clone(),
                    sched.monopoly_series_unit_price.mul_bp(9_800),
                    p_kind,
                ));
            }
        }
    }

    best.map(|(_, blueprint_id, target_polity_id, ask_prototype_price, p_kind)| {
        SeatCommand::PitchBlueprintToPolity {
            blueprint_id,
            target_polity_id,
            ask_prototype_price,
            pitch_kind: p_kind.as_str().to_string(),
        }
    })
}

/// Inspect `open_commissions` for profitable high-margin Voyager House / Nomad Guild Ark commissions.
pub fn select_voyager_or_nomad_commission_command(
    world: &WorldV2,
    corp: &CorpState,
) -> Option<SeatCommand> {
    let (_tot_cap, free_cap) = capital_berth_counts(world, &corp.id);
    if free_cap == 0 {
        return None;
    }
    let corp_cash = world.ledger.balance(&AccountId::Corp(corp.id.clone()));

    for comm in world.governance.voyager_book.open_commissions.values() {
        if world.clock.day > comm.expires_day {
            continue;
        }
        // Check client diplomatic eligibility & account solvency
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

        // Find matching Capital/Titan blueprint if one already exists on `corp`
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

        let profitable_and_feasible = if let Some(bp) = matching_bp {
            let q = corp_industry::quote_with_advance(
                world,
                &corp.id,
                &bp.id,
                None,
                Some("house_deal"),
                JitProcurementChannel::AutoCheapest,
                comm.advance_tranche,
            );
            (q.valid || q.can_stage)
                && !q.hq_blockaded
                && corp_cash + comm.advance_tranche
                    >= q.grand_total_cash_due + Milli::from_int(350)
                && comm.offered_price >= q.grand_total_cash_due.mul_bp(11_200)
        } else {
            let eval = evaluate_macro_block_layout(Some(corp), &comm.preferred_layout);
            let (_, mat_tot, _) = vic3_economy::jit_quote_materials_batch(
                world,
                &corp.id,
                &eval.synthesized_specs.material_bom,
                JitProcurementChannel::AutoCheapest,
                None,
            )
            .unwrap_or_default();
            let est_due = mat_tot.max(Milli::from_int(1_200));
            corp_cash + comm.advance_tranche >= est_due + Milli::from_int(400)
                && comm.offered_price >= est_due.mul_bp(11_200)
        };

        if profitable_and_feasible {
            return Some(SeatCommand::AcceptVoyagerOrNomadCommission {
                commission_id: comm.commission_id.clone(),
                blueprint_id: matching_bp.map(|b| b.id.clone()),
                existing_ship_id: None,
            });
        }
    }
    None
}

fn select_in_port_counter_fitout_refit(
    world: &WorldV2,
    corp: &CorpState,
    d_star: AiShipDoctrine,
    threat: &ObservedThreatVector,
) -> Option<SeatCommand> {
    if threat.total_observed_threat_power <= 0 {
        return None;
    }
    let corp_cash = world.ledger.balance(&AccountId::Corp(corp.id.clone()));
    if corp_cash < Milli::from_int(3_800) {
        return None;
    }
    if corp.receivership_active {
        return None;
    }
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
        if classify_layout_doctrine(&layout) == d_star {
            continue;
        }

        // Convert non-essential OpenMegaBay cargo/promenade cells into wartime counter-fitouts without rebuilding HullShell!
        let coords = crate::v2::ship_blocks::chassis_cell_catalog(layout.chassis);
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
                    && FitOutKind::ShipboardComponentWorkshop.is_chassis_compatible(layout.chassis)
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
        let trial_eval = evaluate_macro_block_layout(Some(corp), &trial);
        if trial_eval.synthesized_specs.valid && trial_eval.structural.launch_safe {
            return Some(SeatCommand::RefitShipInteriorFitOut {
                ship_id: sh.id.clone(),
                cell_fitouts: overrides,
            });
        }
    }
    None
}

// ============================= 5. Workshop Line Mode & Slipway Bottleneck Scheduler =============================

/// Daily corporate game-theoretic checks:
/// - Anti-deadlock `MoveBuildJobToLayupMooring` (`>= 90d` `FundingHold`) & `ForecloseLayupHull` (`>= 1,080d`);
/// - Sea-trial settlement (`SettleSeaTrialCalibration`) on `RectificationOffered` / `RedlineFailed`;
/// - High-margin `AcceptVoyagerOrNomadCommission` when a Capital berth opens up.
pub fn react_corp_game_daily(world: &WorldV2, corp: &CorpState) -> Vec<(Seat, SeatCommand)> {
    let mut cmds = Vec::new();
    let seat = Seat::Corp {
        corp_id: corp.id.clone(),
    };

    // 1. Slipway anti-deadlock: LayupMooring & 36-month Foreclosure
    cmds.extend(plan_layup_mooring_and_foreclosure_commands(world, corp));

    // 2. Post-sea-trial corporate resolution on RectificationOffered / RedlineFailed proposals
    let corp_cash = world.ledger.balance(&AccountId::Corp(corp.id.clone()));
    for prop in world.contracts.pitch_book.proposals.values() {
        if prop.corp_id != corp.id {
            continue;
        }
        match &prop.stage {
            PitchStage::RectificationOffered { rect_cost, .. } => {
                let pol_bal = world
                    .ledger
                    .balance(&AccountId::Polity(prop.target_polity_id.clone()));
                let crown_share = rect_cost
                    .mul_bp_floor((prop.cost_overrun_share_bp as i64).clamp(3_000, 8_000));
                if pol_bal >= crown_share + Milli::from_int(600)
                    && corp_cash + crown_share >= *rect_cost + Milli::from_int(400)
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
                // Only convert redline-failed hulls when target Lord is human; never unilaterally spend
                // a Human Lord's treasury on Block I certification or adjusted-budget follow-on orders!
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
    }

    cmds
}

/// Scan `corp.shipyard_jobs` for stalled `RollingMilestone` builds:
/// - Tow `funding_hold && funding_hold_days >= 90` hulls into orbital `LayupMooring` to free slipways;
/// - Foreclose `in_layup_mooring && funding_hold_days >= 1_080` hulls cleanly (`ForecloseLayupHull`);
/// - Resume `in_layup_mooring` hulls back onto an open slipway once the buyer polity has funded treasury!
pub fn plan_layup_mooring_and_foreclosure_commands(
    world: &WorldV2,
    corp: &CorpState,
) -> Vec<(Seat, SeatCommand)> {
    let mut cmds = Vec::new();
    let seat = Seat::Corp {
        corp_id: corp.id.clone(),
    };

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
            if sched.funding_hold && sched.funding_hold_days >= 90 {
                cmds.push((
                    seat.clone(),
                    SeatCommand::MoveBuildJobToLayupMooring {
                        job_id: job.id.clone(),
                        resume_to_slipway: false,
                    },
                ));
                *free_by_scale.entry(scale).or_insert(0) += 1;
            }
        } else if sched.funding_hold_days >= 1_080 {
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
                    st.funded || bal >= stage_need + res + Milli::from_int(300)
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

/// Compare all 3 `JitProcurementChannel`s (`AutoCheapest`, `DomesticOnly`, `InternationalOnly`)
/// via authoritative `quote_ship_build_jit` and pick the valid/stageable channel minimizing
/// landed cash outlay + workshop queue delay.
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
    let mut best: Option<(u8, i128, JitProcurementChannel, ShipBuildQuoteV2)> = None;

    for ch in channels {
        let q = quote_ship_build_jit(world, corp_id, blueprint_id, contract_id, deployment_mode, ch);
        if q.hq_blockaded || !(q.valid || q.can_stage) {
            continue;
        }
        // Prefer immediately valid full-stock channels (`prio = 0`) over staged backorders (`prio = 1`)
        let prio = if q.valid { 0u8 } else { 1u8 };
        let eff_cost = (q.grand_total_cash_due.raw() as i128)
            + (q.estimated_build_days as i128) * 3_500;
        let better = match &best {
            None => true,
            Some((b_prio, b_cost, _, _)) => {
                prio < *b_prio || (prio == *b_prio && eff_cost < *b_cost)
            }
        };
        if better {
            best = Some((prio, eff_cost, ch, q));
        }
    }

    if let Some((_, _, ch, q)) = best {
        (ch, q)
    } else {
        let fallback = quote_ship_build_jit(
            world,
            corp_id,
            blueprint_id,
            contract_id,
            deployment_mode,
            JitProcurementChannel::AutoCheapest,
        );
        (JitProcurementChannel::AutoCheapest, fallback)
    }
}

fn blueprint_matches_rfq_spec(bp: &BlueprintV2, spec: &RfqSpec) -> bool {
    bp.specs.valid
        && bp.hull_class == spec.hull_class
        && bp.specs.armor_milli >= spec.min_armor_milli
        && bp.specs.firepower_milli >= spec.min_firepower_milli
        && bp.specs.delta_v_milli >= spec.min_delta_v_milli
        && (spec.max_crew_nominal == 0 || bp.specs.crew_nominal <= spec.max_crew_nominal)
}

/// Evaluate `DedicatedFlowLine` (`-30%` labor, `-10%` material BOM) vs `FlexibleJobShop` across all
/// 7 component workshops by inspecting `corp.shipyard_jobs`, `corp.workshop_tasks`, active queued
/// procurement lots, and open domestic RFQs (`§2.5.1`).
pub fn plan_workshop_production_line_commands(
    world: &WorldV2,
    corp: &CorpState,
    avail_cash: &mut Milli,
) -> Vec<(Seat, SeatCommand)> {
    let mut cmds = Vec::new();
    let seat = Seat::Corp {
        corp_id: corp.id.clone(),
    };

    // Aggregate hull-level component SKU demand, dominant process, and bespoke/prototype diversity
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
        // Inspect both `part_bom` AND `slots` (plus baseline certified gen-0 components for legacy
        // tier-slider hulls whose `part_bom` is empty) so modular, LEGO, and standard naval batches
        // all map cleanly to the 7 workshops.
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

    // 1. Active `corp.shipyard_jobs` (excluding stalled layup mooring)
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

    // 2. Queued lots on active `ProcurementContract`s awarded to `corp`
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

    // 3. Open domestic / quoted RFQs (`world.contracts.tenders`)
    for tender in world.contracts.tenders.values() {
        if !matches!(tender.status, RfqStatus::Open | RfqStatus::CorpQuoted)
            || tender.spec.deadline_day <= world.clock.day
        {
            continue;
        }
        let is_dom = tender.buyer_polity == corp.host_polity_id;
        if !is_dom {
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

    // 4. Standalone `corp.workshop_tasks` (for tasks whose `ship_job_id` wasn't already counted above)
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

    // 5. Active fleet modernization refits (`pitch_book.refit_jobs`) count as bespoke custom refit work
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

    let multi_variant_custom = distinct_bps.len() >= 3;

    for (wid, w) in &corp.workshops {
        if w.retool_days_left > 0 {
            continue;
        }
        let cap = (w.level.max(1) as usize) * 2;
        let sku_map = sku_hulls_by_shop.get(wid);
        let total_hulls = total_hulls_by_shop.get(wid).copied().unwrap_or(0);
        let mut bespoke_hulls = bespoke_hulls_by_shop.get(wid).copied().unwrap_or(0);
        if multi_variant_custom && sku_map.is_some_and(|m| m.len() > cap) {
            bespoke_hulls = bespoke_hulls.saturating_add(2);
        }

        let mut ranked_skus: Vec<(String, u32)> = sku_map
            .map(|m| m.iter().map(|(k, &v)| (k.clone(), v)).collect())
            .unwrap_or_default();
        ranked_skus.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

        let max_single_sku_hulls = ranked_skus.first().map(|(_, c)| *c).unwrap_or(0);
        let top_cap_sum: u32 = ranked_skus.iter().take(cap).map(|(_, c)| *c).sum();
        let total_sku_instances: u32 = ranked_skus.iter().map(|(_, c)| *c).sum();
        let concentration_bp = if total_sku_instances > 0 {
            ((top_cap_sum as i64) * 10_000) / (total_sku_instances as i64)
        } else {
            0
        };

        let batch_dominates = max_single_sku_hulls >= 2
            && total_hulls >= 2
            && concentration_bp >= 6_500
            && top_cap_sum > bespoke_hulls.saturating_mul(2);

        if batch_dominates {
            let mut target_skus: Vec<String> = ranked_skus
                .iter()
                .take(cap)
                .filter(|(_, c)| *c >= 2 || *c == max_single_sku_hulls)
                .map(|(id, _)| id.clone())
                .collect();
            target_skus.sort();

            let best_proc = proc_counts_by_shop
                .get(wid)
                .and_then(|pm| {
                    pm.iter()
                        .filter(|(pid, _)| is_process_unlocked(&corp.science, &corp.unlocked_tags, pid))
                        .max_by(|a, b| a.1.cmp(b.1).then_with(|| b.0.cmp(a.0)))
                        .map(|(pid, _)| pid.clone())
                })
                .unwrap_or_else(|| "proc_standard".to_string());

            let mut cur_assigned = w.assigned_component_ids.clone();
            cur_assigned.sort();
            let needs_change = w.line_mode != ProductionLineMode::DedicatedFlowLine
                || cur_assigned != target_skus;

            if needs_change && *avail_cash >= Milli::from_int(380) {
                *avail_cash -= Milli::from_int(120);
                cmds.push((
                    seat.clone(),
                    SeatCommand::ConfigureProductionLine {
                        workshop_id: wid.clone(),
                        line_mode: ProductionLineMode::DedicatedFlowLine,
                        specialized_process: best_proc,
                        assigned_component_ids: target_skus,
                    },
                ));
            }
        } else if w.line_mode != ProductionLineMode::FlexibleJobShop {
            let has_unassigned_active = ranked_skus
                .iter()
                .any(|(cid, cnt)| *cnt > 0 && !w.assigned_component_ids.contains(cid));
            let bespoke_dominates = (bespoke_hulls > 0 && bespoke_hulls >= max_single_sku_hulls)
                || (ranked_skus.len() > cap && concentration_bp < 6_500)
                || (has_unassigned_active && max_single_sku_hulls < 2);

            if bespoke_dominates {
                let proc = if is_process_unlocked(&corp.science, &corp.unlocked_tags, &w.specialized_process) {
                    w.specialized_process.clone()
                } else {
                    "proc_standard".to_string()
                };
                cmds.push((
                    seat.clone(),
                    SeatCommand::ConfigureProductionLine {
                        workshop_id: wid.clone(),
                        line_mode: ProductionLineMode::FlexibleJobShop,
                        specialized_process: proc,
                        assigned_component_ids: Vec::new(),
                    },
                ));
            }
        }
    }

    cmds
}

/// Monthly capacity, workshop upgrade, tooling improvement, and layup scheduler (`§2.5.1`).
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

    // 1. LayupMooring & Foreclosure check so deadlocked slipways free up before scheduling builds
    cmds.extend(plan_layup_mooring_and_foreclosure_commands(world, corp));

    if corp.receivership_active || corp.dividend_payable > Milli::ZERO {
        return cmds;
    }

    let working_floor = Milli::from_int(1_850);
    let mut line_retool_cash = (corp_cash - *reserved_cash - Milli::from_int(620)).max(Milli::ZERO);

    // 2. Dynamic `DedicatedFlowLine` vs `FlexibleJobShop` mode switching across the 7 workshops
    //    (saves -30% labor & -10% BOM on active batch builds, so evaluated above heavy expansion floor)
    let before_line_cash = line_retool_cash;
    cmds.extend(plan_workshop_production_line_commands(
        world,
        corp,
        &mut line_retool_cash,
    ));
    *reserved_cash += before_line_cash - line_retool_cash;
    let mut avail_cash = (corp_cash - *reserved_cash - working_floor).max(Milli::ZERO);

    // 3. Expand Size-Scaled Assembly Yards (`Capital` / `Medium` / `Small`) when order demand & cash justify capex
    let cur_m = world.clock.month_index();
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
    let cap_capex = Milli::from_int(YardScale::Capital.expand_capex_trade());
    let med_capex = Milli::from_int(YardScale::Medium.expand_capex_trade());
    let small_capex = Milli::from_int(YardScale::Small.expand_capex_trade());

    if cap_berths == 0
        && (corp_cash.raw() >= weights.corp_expand_cash_milli + 600_000
            || (cur_m >= 12 && corp_cash - *reserved_cash >= Milli::from_int(9_200))
            || (has_cap_demand && corp_cash - *reserved_cash >= cap_capex + Milli::from_int(3_200)))
    {
        *reserved_cash += cap_capex;
        avail_cash = (avail_cash - cap_capex).max(Milli::ZERO);
        cmds.push((
            seat.clone(),
            SeatCommand::ExpandAssemblyYard {
                scale: YardScale::Capital,
            },
        ));
    } else if med_berths == 0
        && (corp_cash.raw() >= weights.corp_expand_cash_milli
            || (cur_m >= 6 && corp_cash - *reserved_cash >= Milli::from_int(5_200)))
    {
        *reserved_cash += med_capex;
        avail_cash = (avail_cash - med_capex).max(Milli::ZERO);
        cmds.push((
            seat.clone(),
            SeatCommand::ExpandAssemblyYard {
                scale: YardScale::Medium,
            },
        ));
    } else if small_berths < 4
        && corp_cash.raw() >= weights.corp_expand_cash_milli
        && corp
            .shipyard_jobs
            .iter()
            .filter(|j| !j.is_in_layup_mooring() && j.yard_scale == Some(YardScale::Small))
            .count()
            >= small_berths as usize
        && avail_cash >= small_capex + Milli::from_int(1_500)
    {
        *reserved_cash += small_capex;
        avail_cash = (avail_cash - small_capex).max(Milli::ZERO);
        cmds.push((
            seat.clone(),
            SeatCommand::ExpandAssemblyYard {
                scale: YardScale::Small,
            },
        ));
    }

    // 4. Upgrade bottleneck Component Workshop (`UpgradeWorkshop`) when backlog >= 20 days & cash is healthy
    if cur_m >= 4 && avail_cash >= Milli::from_int(1_800) {
        let wf_eff = corp_industry::compute_corp_workforce_efficiency_bp(world, corp);
        let mut worst_shop: Option<(u32, Milli, String)> = None;
        for (wid, w) in &corp.workshops {
            if w.level >= 4 {
                continue;
            }
            let rem_labor: u32 = corp
                .workshop_tasks
                .iter()
                .filter(|t| &t.workshop_id == wid)
                .map(|t| t.total_labor.saturating_sub(t.completed_labor))
                .sum();
            let daily = corp_industry::workshop_effective_daily_labor(corp, w, wf_eff).max(1);
            let wait_days = rem_labor.div_ceil(daily);
            let upg_cost = match w.level {
                1 => Milli::from_int(480),
                2 => Milli::from_int(820),
                _ => Milli::from_int(1_250),
            };
            if wait_days >= 18 && avail_cash >= upg_cost + Milli::from_int(1_200) {
                if worst_shop.as_ref().is_none_or(|b| wait_days > b.0) {
                    worst_shop = Some((wait_days, upg_cost, wid.clone()));
                }
            }
        }
        if let Some((_, cost, wid)) = worst_shop {
            *reserved_cash += cost;
            avail_cash = (avail_cash - cost).max(Milli::ZERO);
            cmds.push((seat.clone(), SeatCommand::UpgradeWorkshop { workshop_id: wid }));
        }
    }

    // 5. Unlock high-ROI industrial tooling improvements (`UnlockToolingImprovement`) when well-funded
    if cur_m >= 6 && avail_cash >= Milli::from_int(2_600) {
        for entry in TOOLING_CATALOG {
            if corp.unlocked_tooling.contains(entry.id) {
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
                let tot_cost = Milli::from_int(entry.cash_cost) + est_mat;
                if !blocked && avail_cash >= tot_cost + Milli::from_int(1_800) {
                    *reserved_cash += tot_cost;
                    cmds.push((
                        seat,
                        SeatCommand::UnlockToolingImprovement {
                            tooling_id: entry.id.to_string(),
                        },
                    ));
                    break;
                }
            }
        }
    }

    cmds
}

// ============================= 6. 7-MegaCorp Comparative-Advantage R&D, Patents & Vendors =============================

/// Score all 6 `TechFrontier`s for `corp` by:
/// `(host_planet_resource_comparative_advantage + unmet_galaxy_royalty_potential - crowding_by_existing_high_gen_patents)`
/// plus sunk progress momentum (`0` `vtruth` leaks — reads ONLY owned planet endowments, domestic firms,
/// domestic market prices, public `PatentExchange` listings, and public `ComponentVendors`!).
pub fn score_corp_comparative_advantage_frontiers(
    world: &WorldV2,
    corp: &CorpState,
) -> Vec<(TechFrontier, i64)> {
    let (_threat, prm) = evaluate_corp_prm_plus_from_world(world, corp);
    let [doc_f1, doc_f2] = prm.chosen_doctrine.primary_frontiers();

    // 1. Host Polity Planetary Resource & Industrial Firm Endowment
    let mut mineral_score: i64 = 0;
    let mut rare_gas_score: i64 = 0;
    let mut energy_score: i64 = 0;
    let mut agri_score: i64 = 0;
    let mut alloy_firm_score: i64 = 0;
    let mut hitech_firm_score: i64 = 0;
    let mut biome_bonus: [i64; 6] = [0; 6];
    let mut owned_planets = 0i64;

    for pl in world.galaxy.planets.values() {
        if pl.owner_polity.as_deref() != Some(corp.host_polity_id.as_str()) {
            continue;
        }
        owned_planets += 1;
        let e = &pl.endowment;
        mineral_score += ((e.mineral_flow_cap.raw() as i128 * e.mineral_grade_bp as i128)
            / (280 * 1_000)) as i64;
        rare_gas_score += ((e.rare_gas_flow_cap.raw() as i128 * e.rare_gas_grade_bp as i128)
            / (110 * 1_000)) as i64;
        energy_score += ((e.energy_flow_cap.raw() as i128 * e.energy_grade_bp as i128)
            / (320 * 1_000)) as i64;
        agri_score +=
            ((e.agri_flow_cap.raw() as i128 * e.agri_grade_bp as i128) / (240 * 1_000)) as i64;

        match pl.planet_class.as_str() {
            "continental" | "ocean" | "gaia" | "tropical" => {
                biome_bonus[5] += 420; // ClosedLoopBiosphere
                biome_bonus[3] += 180; // FireControlSupercomputing
            }
            "arid" | "desert" | "savanna" => {
                biome_bonus[1] += 420; // MagneticTorchPropulsion
                biome_bonus[4] += 240; // HeavyNavalOrdnance
            }
            "tundra" | "arctic" | "alpine" | "cryo" => {
                biome_bonus[2] += 480; // ThermalSuperconductors
                biome_bonus[3] += 240; // FireControlSupercomputing
            }
            _ => {
                biome_bonus[0] += 450; // KeelGravityMaterials
                biome_bonus[4] += 280; // HeavyNavalOrdnance
            }
        }
        if let Some(sys) = world.galaxy.systems.get(&pl.system_id) {
            match sys.star_class.as_str() {
                "O" | "B" | "A" => biome_bonus[2] += 360,
                "F" | "G" => biome_bonus[5] += 280,
                "K" => biome_bonus[0] += 280,
                "M" => biome_bonus[1] += 340,
                _ => biome_bonus[3] += 220,
            }
        }
        for fm in pl.dev.firms.values() {
            let scale_pts = (fm.installed_scale.raw() / 1_000).clamp(0, 400);
            match fm.sector {
                FirmSector::Mining | FirmSector::HeavyAlloy => alloy_firm_score += scale_pts,
                FirmSector::HiTech | FirmSector::LuxuryAtelier => hitech_firm_score += scale_pts,
                FirmSector::RareGas => rare_gas_score += scale_pts * 8,
                FirmSector::EnergyGrid => energy_score += scale_pts * 8,
                FirmSector::AgriFood | FirmSector::LightConsumer => agri_score += scale_pts * 8,
            }
        }
    }
    let p_div = owned_planets.max(1);
    mineral_score /= p_div;
    rare_gas_score /= p_div;
    energy_score /= p_div;
    agri_score /= p_div;

    // Domestic price comparative advantage (lower domestic input price vs base = resource abundance!)
    let price_adv = |res: &str| -> i64 {
        let base = world
            .markets
            .international
            .base_prices
            .get(res)
            .copied()
            .unwrap_or(Milli::from_int(4))
            .raw()
            .max(1);
        let dom = vic3_economy::domestic_price(world, &corp.host_polity_id, res)
            .raw()
            .max(1);
        (((base - dom) as i128 * 900) / (base as i128)).clamp(-600, 900) as i64
    };

    let book = &world.contracts.patent_ecosystem;
    let plan_opt = book.corp_rd_plans.get(&corp.id);

    // Precompute galaxy-wide civilian ship hull demand per frontier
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

    let frontier_index = |f: TechFrontier| -> usize {
        match f {
            TechFrontier::KeelGravityMaterials => 0,
            TechFrontier::MagneticTorchPropulsion => 1,
            TechFrontier::ThermalSuperconductors => 2,
            TechFrontier::FireControlSupercomputing => 3,
            TechFrontier::HeavyNavalOrdnance => 4,
            TechFrontier::ClosedLoopBiosphere => 5,
        }
    };

    let mut scored = Vec::with_capacity(6);
    for f in TechFrontier::ALL {
        let f_idx = frontier_index(f);
        let own_prog = plan_opt.and_then(|p| p.frontiers.get(&f));
        let own_gen = own_prog.map(|p| p.own_gen).unwrap_or(1);
        if own_gen >= 6 {
            // Already maxed out at Gen.6
            scored.push((f, -100_000));
            continue;
        }

        // A. Host planet resource, firm, price & domestic industrial cluster comparative advantage
        let mut comp_adv: i64 = biome_bonus[f_idx] / p_div;
        comp_adv += match f {
            TechFrontier::KeelGravityMaterials => {
                (mineral_score - 10_000) / 8 + alloy_firm_score + price_adv("alloys") + price_adv("composites")
            }
            TechFrontier::MagneticTorchPropulsion => {
                (rare_gas_score - 10_000) / 7 + (energy_score - 10_000) / 14 + price_adv("rare_gas") + price_adv("energy")
            }
            TechFrontier::ThermalSuperconductors => {
                (energy_score - 10_000) / 7 + hitech_firm_score + price_adv("superconductors")
            }
            TechFrontier::FireControlSupercomputing => {
                hitech_firm_score * 2 + price_adv("superconductors") + price_adv("luxury_goods") / 2
            }
            TechFrontier::HeavyNavalOrdnance => {
                (mineral_score - 10_000) / 10 + alloy_firm_score + price_adv("armor_plate") + price_adv("alloys") / 2
            }
            TechFrontier::ClosedLoopBiosphere => {
                (agri_score - 10_000) / 7 + price_adv("food") + price_adv("consumer_goods")
            }
        };

        // Domestic supplier cluster synergy (modest local advantage, never overriding cosmos physics!)
        for v in book.vendors.values() {
            if v.home_polity_id == corp.host_polity_id {
                if v.primary_frontier == f {
                    comp_adv += 450;
                } else if v.secondary_frontier == Some(f) {
                    comp_adv += 220;
                }
            }
        }

        // Corporate industrial doctrine & PRM+ counter-meta demand alignment
        comp_adv += match (corp.doctrine, f) {
            (CorpDoctrine::VerticalTitan, TechFrontier::KeelGravityMaterials | TechFrontier::HeavyNavalOrdnance) => 260,
            (CorpDoctrine::SkunkWorks, TechFrontier::FireControlSupercomputing | TechFrontier::ThermalSuperconductors) => 260,
            (CorpDoctrine::DefensePrime, TechFrontier::HeavyNavalOrdnance | TechFrontier::FireControlSupercomputing) => 260,
            (CorpDoctrine::PatentSyndicate, TechFrontier::ThermalSuperconductors | TechFrontier::FireControlSupercomputing) => 260,
            (CorpDoctrine::FreeTrader, TechFrontier::MagneticTorchPropulsion | TechFrontier::ClosedLoopBiosphere) => 260,
            _ => 0,
        };
        if f == doc_f1 || f == doc_f2 {
            comp_adv += 260;
        }

        // B. Unmet galaxy royalty potential (scaled gently so it doesn't artificially flatten 7 corps onto all 6 domains!)
        let civ_hulls = civ_demand_by_frontier.get(&f).copied().unwrap_or(10);
        let active_rival_listings: Vec<_> = book
            .listings
            .values()
            .filter(|l| l.active && !l.in_public_pool && l.frontier == f && l.owner_corp_id != corp.id)
            .collect();
        let scarcity_bonus = match active_rival_listings.len() {
            0 => 320,
            1 => 120,
            _ => 0,
        };
        let unmet_royalty_potential = (civ_hulls * 12).min(720) + scarcity_bonus;

        // C. Modest patent competition & agile-private-vendor substitution:
        let mut crowding_penalty: i64 = 0;
        for l in &active_rival_listings {
            if l.tech_gen >= own_gen {
                crowding_penalty += 340 + ((l.tech_gen - own_gen) as i64) * 260;
            } else {
                crowding_penalty += 100;
            }
        }
        for v in book.vendors.values() {
            if !v.embargo_foreign && v.serves_frontier(f) && v.tech_gen > own_gen {
                crowding_penalty += ((v.tech_gen - own_gen) as i64) * 320;
            }
        }

        // D. Sunk R&D momentum
        let mut momentum: i64 = 0;
        if let Some(fp) = own_prog {
            let req = frontier_work_required(fp.own_gen).raw().max(1);
            let pct_bp = ((fp.progress.raw() as i128 * 10_000) / (req as i128)).clamp(0, 10_000) as i64;
            momentum += (pct_bp * 10) / 100;
            if plan_opt.is_some_and(|pl| pl.active_frontiers.contains(&f)) && fp.progress > Milli::ZERO {
                momentum += 280;
            }
        }

        // E. Empirical Cosmic Physics Discovery Signal (strictly from corp's OWN `domain_states`, ZERO hidden truth!)
        let mut empirical_cosmos_signal: i64 = 0;
        let dom_id = crate::v2::corp_science::cosmic_domain_for_frontier(f);
        if let Some(ds) = corp.science.domain_states.get(dom_id) {
            if ds.fitted.n_observations > 0 {
                let mut best_ok_y: i64 = 10_000;
                let mut fail_cnt: i64 = 0;
                for o in ds.pool.all_observations() {
                    if o.failure_code == 0 {
                        if o.y_bp > best_ok_y {
                            best_ok_y = o.y_bp;
                        }
                    } else {
                        fail_cnt += 1;
                    }
                }
                if ds.fitted.n_ok_observations >= 3 {
                    let (_, _, est_y) = ds.fitted.estimated_best_operating_point(
                        &ds.pool,
                        ds.last_slice_scale_bp as i64,
                        ds.last_slice_material.index() as u8,
                        0,
                        0,
                    );
                    best_ok_y = best_ok_y.max(est_y);
                }
                let yield_bonus = (((best_ok_y - 10_400).max(0) * 240) / 100).min(8_800);
                let cliff_pen = (fail_cnt * 520).min(3_200);
                let anomaly_bonus = (ds
                    .fitted
                    .anomaly_clusters
                    .iter()
                    .filter(|c| c.confirmed)
                    .count() as i64
                    * 900)
                    .min(1_800);
                let wall_pen = if ds.fitted.n_ok_observations >= 4 && best_ok_y <= 11_750 {
                    1_200
                } else {
                    0
                };
                empirical_cosmos_signal = yield_bonus + anomaly_bonus - cliff_pen - wall_pen;
            }
        }

        let total_score =
            comp_adv + unmet_royalty_potential - crowding_penalty + momentum + empirical_cosmos_signal;
        scored.push((f, total_score));
    }

    scored.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    scored
}

/// Estimate the quadratic self-R&D cost (`Milli`) to advance a 3rd complementary frontier from
/// `own_gen` to `target_gen` (`N = 2 -> 3` escalates total org multiplier from `1x` to `2x`,
/// costing marginal `3 * 2 * B - 2 * 1 * B = 4 * B` per month!).
pub fn estimate_quadratic_third_frontier_self_rd_cost(
    base_budget_b: Milli,
    own_gen: u8,
    own_progress: Milli,
    target_gen: u8,
) -> Milli {
    if target_gen <= own_gen {
        return Milli::ZERO;
    }
    let b = base_budget_b.max(Milli::from_int(50));
    let b_raw = b.raw() as i128;
    let monthly_gain_raw = (isqrt_i128(b_raw * 1_000) * 8 + b_raw / 3).max(1_000);

    let mut total_work_raw: i128 = 0;
    for g in own_gen..target_gen {
        let req = frontier_work_required(g).raw() as i128;
        let rem = if g == own_gen {
            (req - own_progress.raw() as i128).max(1_000)
        } else {
            req
        };
        total_work_raw += rem;
    }
    let months = ((total_work_raw + monthly_gain_raw - 1) / monthly_gain_raw).max(2);
    let marginal_monthly_org_cost = b_raw * 4; // (3 * 2 - 2 * 1) * B = 4 * B
    Milli((marginal_monthly_org_cost * months).clamp(0, i64::MAX as i128) as i64)
}

/// Monthly planner for Deliverable 3 (`§2.5.2`):
/// - Comparative-Advantage 2-Frontier R&D focus (`SetActiveRdFrontiers`);
/// - Breakthrough patent publishing (`PublishPatentListing`);
/// - Cross-licensing higher-gen complementary patents (`LicenseVendorPatent`) when `royalty_cost < quadratic_self_rd_cost`;
/// - Symbiotic vendor equity acquisition (`15%–45%`, `AcquireVendorEquity`) & wartime `ToggleVendorExportEmbargo`.
pub fn plan_corp_rd_patents_and_vendors_month(
    world: &WorldV2,
    corp: &CorpState,
    reserved_cash: &mut Milli,
) -> Vec<(Seat, SeatCommand)> {
    let mut cmds = Vec::new();
    let seat = Seat::Corp {
        corp_id: corp.id.clone(),
    };
    let corp_cash = world.ledger.balance(&AccountId::Corp(corp.id.clone()));
    let book = &world.contracts.patent_ecosystem;
    let plan_opt = book.corp_rd_plans.get(&corp.id);

    // 1. Toggle wartime export embargoes on any controlled (`100%`) vendors FIRST (0 cash cost!):
    //    - Embargo ON (`true`) during inter-human war when NO Void Bio-Swarm crisis is active;
    //    - Embargo OFF (`false`) during peacetime exports OR Void Bio-Swarm pan-galactic defense!
    let (threat, _prm) = evaluate_corp_prm_plus_from_world(world, corp);
    let void_swarm_crisis = world
        .polities
        .get(VOID_SWARM_POLITY_ID)
        .is_some_and(|p| !p.defeated)
        || world
            .assets
            .ships
            .values()
            .any(|s| s.hp_milli > 0 && s.owner == OwnerId::Polity(VOID_SWARM_POLITY_ID.into()))
        || threat.bio_swarm_share_bp >= 1_500;
    let in_inter_human_war = world
        .polities
        .get(&corp.host_polity_id)
        .is_some_and(|hp| {
            hp.diplomacy.iter().any(|(other_id, dip)| {
                other_id != VOID_SWARM_POLITY_ID && matches!(dip, DiplomaticState::War { .. })
            })
        });
    let desired_embargo = in_inter_human_war && !void_swarm_crisis;
    for v in book.vendors.values() {
        if v.is_full_buyout()
            && v.equity_holder_corp.as_deref() == Some(corp.id.as_str())
            && v.embargo_foreign != desired_embargo
        {
            cmds.push((
                seat.clone(),
                SeatCommand::ToggleVendorExportEmbargo {
                    vendor_id: v.id.clone(),
                    embargo_foreign: desired_embargo,
                },
            ));
        }
    }

    // 2. Publish `Gen.2+` own breakthroughs onto `PatentExchange` (`PublishPatentListing`, earns cash!)
    if let Some(plan) = plan_opt {
        for (frontier, prog) in &plan.frontiers {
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
                let g = prog.own_gen as i64;
                let upfront_fee = Milli::from_int(175 * g);
                let per_hull_royalty = Milli::from_int(44 * g);
                cmds.push((
                    seat.clone(),
                    SeatCommand::PublishPatentListing {
                        frontier_or_patent_id: frontier.as_str().to_string(),
                        license_mode: "per_hull".into(),
                        upfront_fee,
                        per_hull_royalty,
                    },
                ));
            }
        }
    }

    if corp.receivership_active {
        return cmds;
    }

    // 3. Outcome-Constrained Comparative-Advantage Specialization (`SetActiveRdFrontiers`, 1–2 Core Domains)
    let ranked_frontiers = score_corp_comparative_advantage_frontiers(world, corp);
    let avail_for_rd = corp_cash.saturating_sub(*reserved_cash);
    let mut chosen_two: Vec<TechFrontier> = Vec::new();
    let cur_m = world.clock.month_index();
    let min_keep_rd = if cur_m < 18 {
        Milli::from_int(680)
    } else {
        Milli::from_int(220)
    };
    let min_start_rd = if cur_m < 18 {
        Milli::from_int(920)
    } else {
        Milli::from_int(340)
    };
    let desired_budget =
        (avail_for_rd.mul_bp(520)).clamp(Milli::from_int(32), Milli::from_int(145));

    if avail_for_rd < min_keep_rd {
        if plan_opt.is_some_and(|p| !p.active_frontiers.is_empty()) {
            cmds.push((
                seat.clone(),
                SeatCommand::SetActiveRdFrontiers {
                    frontiers: Vec::new(),
                    monthly_budget_per_frontier: Milli::ZERO,
                },
            ));
        }
        return cmds;
    }

    let top1_own_gen = plan_opt
        .and_then(|p| {
            ranked_frontiers
                .first()
                .and_then(|(f, _)| p.frontiers.get(f))
        })
        .map(|fp| fp.own_gen)
        .unwrap_or(1);
    // Emergent Specialization Breadth interlocked with Private Capital & Social Development:
    let home_climate_opt = book.polity_innovation_climate.get(&corp.host_polity_id);
    let private_starved = home_climate_opt.is_some_and(|c| c.corp_forced_broad_rd);
    let target_focus_count = if private_starved && avail_for_rd >= Milli::from_int(800) {
        if home_climate_opt.is_some_and(|c| c.private_capital_index_bp < 5_800)
            && avail_for_rd >= Milli::from_int(1_600)
        {
            4usize
        } else {
            3usize
        }
    } else if cur_m >= 25 && (avail_for_rd < Milli::from_int(1_400) || top1_own_gen >= 4) {
        1usize
    } else {
        2usize
    };

    for (f, sc) in &ranked_frontiers {
        if *sc > -50_000 && chosen_two.len() < target_focus_count {
            chosen_two.push(*f);
        }
    }

    let cur_active = plan_opt
        .map(|p| p.active_frontiers.as_slice())
        .unwrap_or(&[]);
    let cur_budget = plan_opt
        .map(|p| p.monthly_budget_per_frontier)
        .unwrap_or(Milli::ZERO);
    // Avoid micro-jitter on budget if active focus set is unchanged; re-focus if active set changed!
    let pair_changed = cur_active != chosen_two.as_slice();
    let budget_changed = (cur_budget - desired_budget).raw().abs() >= 25_000;
    if !chosen_two.is_empty() && avail_for_rd >= min_start_rd && (pair_changed || budget_changed) {
        cmds.push((
            seat.clone(),
            SeatCommand::SetActiveRdFrontiers {
                frontiers: chosen_two.iter().map(|f| f.as_str().to_string()).collect(),
                monthly_budget_per_frontier: desired_budget,
            },
        ));
    }

    // 4. Symbiotic Vendor Equity (`15%–45%`, `AcquireVendorEquity`) in supply-chain vendors
    //    Strictly capped at `MAX_SYMBIOTIC_VENDOR_EQUITY_BP = 4_500` (`45%`), NEVER `>= 50%`!
    let mut spendable = avail_for_rd.saturating_sub(Milli::from_int(2_350));
    if spendable >= Milli::from_int(380) && corp.dividend_payable == Milli::ZERO {
        let mut best_eq: Option<(i64, String, u16, Milli)> = None;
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
                2_000u16 // 20% initial symbiotic stake (inside 15%..=45%)
            } else {
                (v.corp_equity_bp + 1_250).min(MAX_SYMBIOTIC_VENDOR_EQUITY_BP)
            }
            .clamp(MIN_SYMBIOTIC_VENDOR_EQUITY_BP, MAX_SYMBIOTIC_VENDOR_EQUITY_BP);

            if target_bp <= v.corp_equity_bp {
                continue;
            }
            let v_cash = world.ledger.balance(&v.account_id());
            let cost = v.equity_acquisition_cost(target_bp, v_cash);
            if cost <= Milli::ZERO || cost > spendable {
                continue;
            }

            let mut synergy_score: i64 = (v.tech_gen as i64) * 300
                + (v.last_month_net_profit.raw() / 4_000).clamp(0, 600);
            if !is_foreign {
                synergy_score += 1_400;
            }
            // High synergy for complementary frontiers (gives -25% license discount!) & active supply chain
            let complementary = !chosen_two.contains(&v.primary_frontier);
            if complementary {
                synergy_score += 950;
            } else {
                synergy_score += 650;
            }

            if best_eq.as_ref().is_none_or(|b| synergy_score > b.0) {
                best_eq = Some((synergy_score, v.id.clone(), target_bp, cost));
            }
        }

        if let Some((_, vendor_id, target_share_bp, cost)) = best_eq {
            debug_assert!((MIN_SYMBIOTIC_VENDOR_EQUITY_BP..=MAX_SYMBIOTIC_VENDOR_EQUITY_BP).contains(&target_share_bp));
            spendable = (spendable - cost).max(Milli::ZERO);
            *reserved_cash += cost;
            cmds.push((
                seat.clone(),
                SeatCommand::AcquireVendorEquity {
                    vendor_id,
                    target_share_bp,
                },
            ));
        }
    }

    // 5. Cross-Licensing Complementary Frontiers (`LicenseVendorPatent`) from ComponentVendors,
    //    Voyager Houses, or vendor-adopted peer MegaCorp patents whenever `royalty_cost < quadratic_self_rd_cost`!
    if spendable >= Milli::from_int(160) && corp.dividend_payable == Milli::ZERO {
        let now_month = world.clock.month_index();
        let expected_hulls: i64 = 3;
        let mut best_lic: Option<(i64, String, VendorLicenseMode, Milli)> = None;

        for (comp_f, _) in &ranked_frontiers {
            if chosen_two.contains(comp_f) {
                continue;
            }
            let cur_eff = book.effective_corp_frontier_gen(&corp.id, *comp_f);
            let (own_g, own_prog_m) = plan_opt
                .and_then(|p| p.frontiers.get(comp_f))
                .map(|fp| (fp.own_gen, fp.progress))
                .unwrap_or((1, Milli::ZERO));

            // 5a. Check high-gen Chartered Voyager House patent listings on `PatentExchange`
            for l in book.listings.values() {
                if !l.active
                    || l.in_public_pool
                    || l.frontier != *comp_f
                    || l.tech_gen <= cur_eff
                {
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
                let quad_cost = estimate_quadratic_third_frontier_self_rd_cost(
                    desired_budget,
                    own_g,
                    own_prog_m,
                    l.tech_gen,
                );
                let per_hull_tot =
                    l.upfront_fee + Milli(l.per_hull_royalty.raw() * expected_hulls);
                let single_upfront = l.upfront_fee.mul_bp(7_000).max(Milli::from_int(60));
                let (mode, upfront, tot_royalty_cost) =
                    if per_hull_tot < quad_cost && l.upfront_fee <= spendable {
                        (VendorLicenseMode::PerHull, l.upfront_fee, per_hull_tot)
                    } else if single_upfront < quad_cost && single_upfront <= spendable {
                        (VendorLicenseMode::SingleHull, single_upfront, single_upfront)
                    } else {
                        continue;
                    };
                let net_saving = (quad_cost - tot_royalty_cost).raw() / 1_000
                    + ((l.tech_gen - cur_eff) as i64) * 500;
                if best_lic.as_ref().is_none_or(|b| net_saving > b.0) {
                    best_lic = Some((net_saving, l.id.clone(), mode, upfront));
                }
            }

            // 5b. Check ComponentVendors (including vendors carrying adopted peer MegaCorp patent listings!)
            for v in book.vendors.values() {
                if !v.serves_frontier(*comp_f) || v.tech_gen <= cur_eff {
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

                let quad_cost = estimate_quadratic_third_frontier_self_rd_cost(
                    desired_budget,
                    own_g,
                    own_prog_m,
                    v.tech_gen,
                );
                let (up_ph, roy_ph) = v.license_fee_quote(&corp.id, VendorLicenseMode::PerHull);
                let tot_ph = up_ph + Milli(roy_ph.raw() * expected_hulls);
                let (up_sh, _) = v.license_fee_quote(&corp.id, VendorLicenseMode::SingleHull);

                let (mode, upfront, tot_royalty_cost) =
                    if tot_ph < quad_cost && up_ph <= spendable {
                        (VendorLicenseMode::PerHull, up_ph, tot_ph)
                    } else if up_sh < quad_cost && up_sh <= spendable {
                        (VendorLicenseMode::SingleHull, up_sh, up_sh)
                    } else {
                        continue;
                    };

                let carries_peer_patent = book.listings.values().any(|l| {
                    l.active
                        && l.owner_corp_id != corp.id
                        && l.licensed_entities.contains(&format!("vendor:{}", v.id))
                });
                let net_saving = (quad_cost - tot_royalty_cost).raw() / 1_000
                    + ((v.tech_gen - cur_eff) as i64) * 500
                    + if carries_peer_patent { 220 } else { 0 };
                if best_lic.as_ref().is_none_or(|b| net_saving > b.0) {
                    best_lic = Some((net_saving, v.id.clone(), mode, upfront));
                }
            }
        }

        if let Some((_, vendor_id, mode, upfront)) = best_lic {
            *reserved_cash += upfront;
            cmds.push((
                seat,
                SeatCommand::LicenseVendorPatent {
                    vendor_id,
                    license_mode: mode.as_str().to_string(),
                },
            ));
        }
    }

    cmds
}

/// Evaluate all AI MegaCorps (`corp_0..corp_6`) concurrently via `rayon::par_iter()` over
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
    let mut buckets: Vec<(String, Vec<(Seat, SeatCommand)>)> = ai_corps
        .par_iter()
        .map(|c| {
            let mut reserved = Milli::ZERO;
            let mut cmds = Vec::new();
            cmds.extend(plan_corp_production_and_capacity_month(
                world,
                c,
                weights,
                &mut reserved,
            ));
            cmds.extend(plan_corp_rd_patents_and_vendors_month(
                world,
                c,
                &mut reserved,
            ));
            cmds.extend(plan_corp_prm_plus_ship_design_and_sales_month(world, c));
            (c.id.clone(), cmds)
        })
        .collect();
    buckets.sort_by(|a, b| a.0.cmp(&b.0));
    buckets.into_iter().flat_map(|(_, cmds)| cmds).collect()
}

// ============================= 7. Comprehensive Unit & Integration Tests =============================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::v2::ai::{plan_month_ai, react_daily};
    use crate::v2::corp_industry::{init_assembly_yards, init_corp_workshops};
    use crate::v2::corp_science::init_corp_science;
    use crate::v2::engine::{apply_command, new_world_v2};
    use crate::v2::patent_ecosystem::ensure_patent_ecosystem_initialized;
    use crate::v2::ship_blocks::synthesize_preset_layout;
    use crate::v2::types::{
        AssemblyYardState, BattleReport, CommandEnvelope, FleetDoctrine, FleetV2,
        GalaxySpec, ItemKey, MilestoneStageEscrow, ProcurementContract, RollingMilestoneSchedule,
        ShipyardJobV2, V2RulesConfig, DAYS_PER_MONTH_V2,
    };
    use crate::v2::voyagers::{
        synthesize_voyager_ark_layout, VoyageCharterRecord, VoyagerShipCommission,
    };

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

        // Ensure all 7 empires have their symmetric Chartered MegaCorps `corp_0..corp_6`
        // (compatible both before and after `p5a` merges 7-corp genesis into `new_world_v2`!)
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
            // Fund from DomesticCorpPool -> Corp so post-seal SFC External net flow stays strictly 0!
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
                    crew_assigned: 0, // zero human cohort mutation needed for observation test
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
        // Give corp_0 a Capital berth so it designs Capital counter-meta LEGO ships
        w.corps
            .get_mut("corp_0")
            .unwrap()
            .assembly_yards
            .insert(
                YardScale::Capital,
                AssemblyYardState {
                    scale: YardScale::Capital,
                    berths: 1,
                    daily_labor_per_berth: 22,
                },
            );
        let host_cap = w.polities["empire_0"].capital_system_id.clone();

        // Put empire_0 at war with empire_1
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

        // Phase A: Enemy deploys hollow OpenMegaBay ArmedLogisticsArk Capital ships -> PRM+ chooses BoardingAssaultCarrier!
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

        // Phase B: Enemy switches to heavy HoneycombPDWall fortresses -> PRM+ shifts to SpinalKineticKiter!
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

        // Phase C: Enemy switches to BoardingAssaultCarriers & missile wolfpacks -> PRM+ shifts to HoneycombPDWall!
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

        // Phase D: Void Bio-Swarm ("void_swarm") invades -> PRM+ shifts to AntiSwarmThermalSweeper!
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
                        && layout.blocks.iter().any(|b| b.fitout == Some(FitOutKind::ShipboardComponentWorkshop))
            )),
            "Capital AntiSwarmThermalSweeper must carry OpenMegaBay ShipboardComponentWorkshop: {cmds_d:?}"
        );

        // Verify exact Scale Invariance of PRM+ strategy weights under positive integer payoff scaling (1x vs 37x)!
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
        // Test 1: Starter Corp (Gen.1 tech, StandardSteel keel, proc_standard) across all 4x5 = 20 combinations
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

        // Test 2: High-tech Corp (Gen.4 unlocked across all frontiers -> InertialGravityMesh, 2x1 spans, mil-spec/cryo)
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

        // Test 3: Auto-repair loop fixes an intentionally overloaded/cracked layout AND a Small workshop violation!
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
        assert!(!evaluate_macro_block_layout(Some(&starter_corp), &bad_small).synthesized_specs.valid);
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

        // Give corp_0 2 Capital berths and ample domestic stock + working cash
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
        // Populate empire_0 with >= 250k persons & high revenue so Admiralty sustainability supports a Capital hull!
        w.polities
            .get_mut(&pid)
            .unwrap()
            .pop_pools
            .values_mut()
            .next()
            .unwrap()
            .civilian_persons += 300_000;
        w.polities.get_mut(&pid).unwrap().last_monthly_tax_revenue = Milli::from_int(2_800);

        // Spawn Void Bio-Swarm threat -> Corp designs Capital AntiSwarmThermalSweeper, then pitches to empire_0!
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

        // Post an open Nomad Guild Capital Ark commission funded from empire_2 (so empire_0 keeps its full war treasury!)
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

        // Month pass 1: Corp emits DesignMacroBlockBlueprint AND AcceptVoyagerOrNomadCommission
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

        // Month pass 2: Now that the untested counter-swarm LEGO Capital blueprint is in `corp.blueprints`,
        // Corp pitches it to Admiralty via `PitchBlueprintToPolity`!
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

        // Queue an active 4-ship standardized Corvette batch contract on `corp_0`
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

        // Clear the 15d retool cooldown, complete the batch contract, and queue diverse bespoke prototypes!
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

        // 1. At 92 funding_hold_days -> emits MoveBuildJobToLayupMooring(resume_to_slipway: false)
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

        // 2. Advance funding_hold_days to 1,085 -> emits ForecloseLayupHull!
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

        // Give corp_0 ample capital from Polity treasury (zero External flow) to test multi-step equity cap!
        w.ledger
            .transfer(
                AccountId::Polity(pid.clone()),
                AccountId::Corp(cid.clone()),
                Milli::from_int(16_000),
                "fund_corp_for_equity_and_patent_test",
                None,
            )
            .unwrap();

        // Give corp_0 a Gen.3 breakthrough on its primary focus frontier so it publishes a patent listing,
        // AND publish a Gen.3 Voyager House patent on a complementary frontier (`ClosedLoopBiosphere`)!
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

        // Seed an active Operating Voyager House & publish its Gen.3 complementary patent on PatentExchange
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

        // Run 5 monthly planning rounds for corp_0 -> verify:
        // 1) Publishes its Gen.3 breakthrough via `PublishPatentListing`,
        // 2) Cross-licenses complementary higher-gen patents via `LicenseVendorPatent` (including Voyager / Vendor),
        // 3) Acquires vendor equity strictly inside 1,500..=4,500 bp (15%..=45%), NEVER >= 5,000 bp!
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

        // Pre-position corp_0 with a controlled vendor so ToggleVendorExportEmbargo is legally actionable
        if let Some(v) = w.contracts.patent_ecosystem.vendors.get_mut(&vid) {
            v.corp_equity_bp = 10_000;
            v.equity_holder_corp = Some(cid.clone());
            v.embargo_foreign = false;
        }

        // 1. Inter-human war breaks out (empire_0 vs empire_1, no Void Bio-Swarm) -> embargo_foreign: true!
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

        // 2. Void Bio-Swarm ("void_swarm") invades while war still exists -> pan-galactic defense LIFTS embargo!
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

        // Snapshot baseline corp_0 decisions & PRM+ evaluation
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

        // Mutate ALL forbidden `vtruth` secrets in `w_b`:
        // 1) `world.rng_secret`
        // 2) Hidden `true_sweet_spot_bp` & `true_stress_ceiling_bp` (setting fit_precision_bp = 2500 so public fitted estimate has 0 lock_weight on true_sweet_spot_bp!)
        // 3) Rival `corp_1`'s private un-showcased draft LEGO blueprints!
        let mut w_b = w_a.clone();
        for c in [&mut w_a, &mut w_b] {
            for law in c.corps.get_mut("corp_0").unwrap().science.physics_laws.values_mut() {
                law.fit_precision_bp = 2_500; // lock_weight == 0 -> estimated_law_sweet_spot_bp uses pure classical prior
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

        // Verify bit-exact Rayon par_iter() determinism across 16 parallel evaluations of all 7 AI MegaCorps!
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

        // Seed 12 historical Void Bio-Swarm battle reports during the crisis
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

        // Rival human empire now fields heavy armor / PD battleships and declares post-swarm war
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
            world
                .assets
                .ship_block_evals
                .insert(sid, pd_eval.clone());
        }

        // Verify all 4 chassis tiers of AntiSwarmThermalSweeper synthesize cleanly & classify back to AntiSwarmThermalSweeper!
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

        // Before Purged: historical Swarm reports still keep bio_swarm threat alive
        world.governance.void_swarm.stage = crate::v2::void_swarm::VoidSwarmStage::BroodInvasion;
        let (threat_during, _) = evaluate_corp_prm_plus_from_world(&world, &world.corps["corp_0"]);
        assert!(threat_during.bio_swarm_share_bp > 0);

        // Once Void Bio-Swarm is permanently Purged: extinct swarm logs are discounted,
        // bio_swarm_share_bp drops to 0, and PRM+ immediately pivots away from AntiSwarmThermalSweeper!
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

        // Spawn visible Void Bio-Swarm brood so `evaluate_corp_prm_plus_from_world` sees high `bio_swarm_share_bp`.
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

        // 1. Official base: AntiSwarmThermalSweeper (+5800) crushes ArmedLogisticsArk (-4800),
        //    and baked LUT matrix matches live Lua execution bit-for-bit.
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

        // 2. Override `/ai/prm_and_pricing/prm_payoff_matrix/armed_logistics_ark/bio_swarm` (-4800 -> 9500)
        //    and `/ai/prm_and_pricing/rfq_pricing/base_margin_bp` (1800 -> 2400), re-bake via Lua, bind to WorldV2!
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

        // 3. Prove BOTH direct Lua (`compute_doctrine_payoffs_bp_with_data`) AND Lua-baked matrix
        //    (`compute_doctrine_payoffs_bp_with_luts` + `evaluate_corp_prm_plus_from_world`) reverse live!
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
        assert!(
            mod_lua_payoffs[AiShipDoctrine::ArmedLogisticsArk.index()]
                > mod_lua_payoffs[AiShipDoctrine::AntiSwarmThermalSweeper.index()]
        );

        let (thr_after, prm_after) = evaluate_corp_prm_plus_from_world(&w, &w.corps["corp_0"]);
        assert!(thr_after.bio_swarm_share_bp >= 7_000);
        assert_eq!(
            prm_after.chosen_doctrine,
            AiShipDoctrine::ArmedLogisticsArk,
            "Overridden PRM+ payoff matrix must reverse doctrine choice to ArmedLogisticsArk live: {prm_after:?}"
        );
        assert!(
            prm_after.latest_payoffs_bp[AiShipDoctrine::ArmedLogisticsArk.index()]
                > prm_after.latest_payoffs_bp[AiShipDoctrine::AntiSwarmThermalSweeper.index()]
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
}
