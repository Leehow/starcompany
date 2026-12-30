//! Phase 2: Specialized Multi-Frontier R&D Quadratic Cost Escalation,
//! Bidirectional Interstellar `PatentExchange`, and 3-Tier Supply Flywheel
//! (`CivilianDemandRegistry` & 10 Multi-Lineage `ComponentVendors`).
//!
//! Hard Engineering Invariants (`AGENTS.md` & Master Spec §3.1–§3.2):
//! - 100% pure-integer fixed-point math (`Milli(i64)` / `i128` / `bp` / integer `isqrt`).
//!   ZERO `f64`, ZERO `f32`, ZERO `HashMap` / `HashSet`.
//! - Strictly closed SFC double-entry ledger (`I1–I4`):
//!   10 `AccountId::NpcEco("vendor:<id>")` accounts are seeded ONLY at genesis in
//!   `new_world_v2` via `ExternalTxKind::Genesis` (or lazily initialized at `0 Cr` on legacy
//!   saves with ZERO post-genesis `External` flow).
//! - Every functional domain has >= 2 independent physics lineages across distinct vendors
//!   PLUS 1 domestic low-efficiency baseline fallback so wartime embargoes or 100% vendor
//!   buyouts NEVER soft-lock civilian or naval shipbuilding.
//! - Anti-extortion public reference pool: any technology `>= 2` generations behind the
//!   galactic frontier automatically enters the low-cost public reference pool.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::hooks::CoreError;
use crate::milli::Milli;
use crate::v2::ship_blocks::KeelMaterialTier;
use crate::v2::types::{
    compute_duane_matured_reliability_bp_with_bundle, AccountId, CertifiedComponentSnapshotV2,
    ColonizationStage, ComponentCategory, ComponentDesignV2, ComponentDevStage,
    ComponentReliabilityTelemetry, DiplomaticState, ExternalTxKind, MaterialFamily, PhysicsDomain,
    Seat, WorldV2,
};
use crate::v2::{corp_science, policy_host};
use sc_v2_data::types::CompiledV2Data;
use serde_json::{json, Value};
use std::sync::Arc;

// The public, world-free compatibility APIs use the official bundle. Simulation,
// AI and projections pass their own immutable bundle through the same rules.
const MAX_TECH_GEN: u8 = DEFAULT_RD_GEN_METRIC_THRESHOLDS_BP.len() as u8 + 1;
pub(super) fn catalog(data: &CompiledV2Data) -> &Value {
    &data.merged_json_root["shipbuilding"]["vendors_and_regional_yards"]
}
fn param(data: &CompiledV2Data, key: &str) -> i64 {
    catalog(data)["patent_ecosystem"][key]
        .as_i64()
        .unwrap_or_else(|| panic!("missing patent_ecosystem.{key}"))
}

pub(super) fn rule(data: &Arc<CompiledV2Data>, name: &str, ctx: Value) -> Value {
    policy_host::eval_data_lua_policy(data, "science/vendors_and_regional.lua", name, &ctx)
        .unwrap_or_else(|err| panic!("vendor/yard rule {name}: {err}"))
}
pub(super) fn num(value: &Value, key: &str) -> i64 {
    value[key]
        .as_i64()
        .unwrap_or_else(|| panic!("missing vendor/yard integer: {key}"))
}
pub(super) fn flag(value: &Value, key: &str) -> bool {
    value[key]
        .as_bool()
        .unwrap_or_else(|| panic!("missing vendor/yard flag: {key}"))
}
fn official() -> &'static CompiledV2Data {
    CompiledV2Data::official_base_static()
}
fn frontier_slug(v: &Value) -> TechFrontier {
    TechFrontier::parse(v.as_str().expect("frontier slug")).expect("known frontier")
}

fn fmt_milli(m: Milli) -> String {
    let raw = m.raw();
    let sign = if raw < 0 { "-" } else { "" };
    let abs = raw.unsigned_abs();
    let whole = abs / 1_000;
    let frac = (abs % 1_000) / 10;
    format!("{sign}{whole}.{frac:02}")
}

fn normalize_token(raw: &str) -> String {
    raw.trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

pub fn normalize_vendor_id(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some(stripped) = trimmed.strip_prefix("vendor:") {
        stripped.trim().to_string()
    } else {
        trimmed.to_string()
    }
}

// ============================= 1. Six Technological Frontiers =============================

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum TechFrontier {
    KeelGravityMaterials,
    MagneticTorchPropulsion,
    ThermalSuperconductors,
    FireControlSupercomputing,
    HeavyNavalOrdnance,
    ClosedLoopBiosphere,
    SpaceFoldAndComms,
}

impl TechFrontier {
    pub const ALL: [Self; 7] = [
        Self::KeelGravityMaterials,
        Self::MagneticTorchPropulsion,
        Self::ThermalSuperconductors,
        Self::FireControlSupercomputing,
        Self::HeavyNavalOrdnance,
        Self::ClosedLoopBiosphere,
        Self::SpaceFoldAndComms,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::KeelGravityMaterials => "KeelGravityMaterials",
            Self::MagneticTorchPropulsion => "MagneticTorchPropulsion",
            Self::ThermalSuperconductors => "ThermalSuperconductors",
            Self::FireControlSupercomputing => "FireControlSupercomputing",
            Self::HeavyNavalOrdnance => "HeavyNavalOrdnance",
            Self::ClosedLoopBiosphere => "ClosedLoopBiosphere",
            Self::SpaceFoldAndComms => "SpaceFoldAndComms",
        }
    }

    pub fn slug(self) -> &'static str {
        match self {
            Self::KeelGravityMaterials => "keel_gravity_materials",
            Self::MagneticTorchPropulsion => "magnetic_torch_propulsion",
            Self::ThermalSuperconductors => "thermal_superconductors",
            Self::FireControlSupercomputing => "fire_control_supercomputing",
            Self::HeavyNavalOrdnance => "heavy_naval_ordnance",
            Self::ClosedLoopBiosphere => "closed_loop_biosphere",
            Self::SpaceFoldAndComms => "spacetime_fold_and_comms",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match normalize_token(raw).as_str() {
            "keelgravitymaterials" | "keelgravity" | "keelmaterials" => {
                Some(Self::KeelGravityMaterials)
            }
            "magnetictorchpropulsion" | "magnetictorch" | "torchpropulsion" => {
                Some(Self::MagneticTorchPropulsion)
            }
            "thermalsuperconductors" | "thermalsuperconductor" => {
                Some(Self::ThermalSuperconductors)
            }
            "firecontrolsupercomputing" | "firecontrol" => Some(Self::FireControlSupercomputing),
            "heavynavalordnance" | "navalordnance" | "heavyordnance" => {
                Some(Self::HeavyNavalOrdnance)
            }
            "closedloopbiosphere" | "biosphere" => Some(Self::ClosedLoopBiosphere),
            "spacefoldandcomms" | "spacetimefoldandcomms" | "spacefold" | "warp" | "subspace" => {
                Some(Self::SpaceFoldAndComms)
            }
            _ => None,
        }
    }

    fn spec(self, data: &CompiledV2Data) -> &Value {
        &catalog(data)["frontiers"][self.slug()]
    }

    pub fn label_zh(self) -> &'static str {
        self.label_with_data(official())
    }
    pub(super) fn label_with_data(self, data: &CompiledV2Data) -> &str {
        self.spec(data)["label_zh"].as_str().unwrap()
    }
    pub fn domestic_fallback_name_zh(self) -> &'static str {
        self.spec(official())["domestic_fallback_name_zh"]
            .as_str()
            .unwrap()
    }
    pub fn domestic_fallback_efficiency_bp(self) -> u16 {
        param(official(), "domestic_fallback_efficiency_bp") as u16
    }
    pub fn component_mapping(
        self,
    ) -> (
        ComponentCategory,
        &'static str,
        MaterialFamily,
        &'static str,
    ) {
        self.component_mapping_with_data(official())
    }
    pub(super) fn component_mapping_with_data(
        self,
        data: &CompiledV2Data,
    ) -> (ComponentCategory, &str, MaterialFamily, &str) {
        let spec = self.spec(data);
        (
            corp_science::category_from_slug(spec["category"].as_str().unwrap()).unwrap(),
            spec["default_subtype"].as_str().unwrap(),
            corp_science::material_from_slug(spec["default_material"].as_str().unwrap()).unwrap(),
            spec["default_process"].as_str().unwrap(),
        )
    }

    pub fn from_component_category(cat: ComponentCategory) -> Self {
        match cat {
            ComponentCategory::HullShell => Self::KeelGravityMaterials,
            ComponentCategory::Thruster => Self::MagneticTorchPropulsion,
            ComponentCategory::Reactor | ComponentCategory::Radiator => {
                Self::ThermalSuperconductors
            }
            ComponentCategory::Control => Self::FireControlSupercomputing,
            ComponentCategory::Weapon => Self::HeavyNavalOrdnance,
            ComponentCategory::Cabin => Self::ClosedLoopBiosphere,
        }
    }

    /// Map a technical route/lineage (or component subtype) onto concrete physical subsystem synthesis parameters:
    /// `(canonical_route_id, route_label_zh, ComponentCategory, subtype, MaterialFamily, process_id)`.
    pub fn route_mapping_for_lineage(
        self,
        lineage_or_subtype: &str,
    ) -> (
        &'static str,
        &'static str,
        ComponentCategory,
        &'static str,
        MaterialFamily,
        &'static str,
    ) {
        self.route_with_data(official(), lineage_or_subtype)
    }
    fn route_with_data<'a>(
        self,
        data: &'a CompiledV2Data,
        lineage_or_subtype: &str,
    ) -> (
        &'a str,
        &'a str,
        ComponentCategory,
        &'a str,
        MaterialFamily,
        &'a str,
    ) {
        let routes = self.spec(data)["routes"].as_array().unwrap();
        let defs = &catalog(data)["technical_routes"];
        let idx = routes
            .iter()
            .position(|r| {
                r == lineage_or_subtype
                    || defs[r.as_str().unwrap()]["subtype"] == lineage_or_subtype
            })
            .unwrap_or_else(|| {
                let key = normalize_token(lineage_or_subtype);
                match self {
                    Self::KeelGravityMaterials => {
                        if key.contains("prestress")
                            || key.contains("ceramic")
                            || key.contains("reactive")
                            || key.contains("mirror")
                        {
                            1
                        } else {
                            0
                        }
                    }
                    Self::MagneticTorchPropulsion => {
                        let is_ion_lineage = key == "ion"
                            || key.starts_with("ion")
                            || key.contains("hallion")
                            || (key.contains("ion")
                                && !key.contains("fusion")
                                && !key.contains("tion")
                                && !key.contains("sion"));
                        if key.contains("helicon") || key.contains("mirror") || is_ion_lineage {
                            0
                        } else {
                            1
                        }
                    }
                    Self::ThermalSuperconductors => {
                        if key.contains("droplet")
                            || key.contains("microchannel")
                            || key.contains("heatsink")
                            || key.ends_with("fin")
                            || key.contains("radiator")
                        {
                            1
                        } else {
                            0
                        }
                    }
                    Self::FireControlSupercomputing => {
                        let is_ew_lineage = key.contains("ew")
                            && !key.contains("crew")
                            && !key.contains("new")
                            && !key.contains("view")
                            && !key.contains("skew");
                        if key.contains("neuromorphic")
                            || key.contains("radar")
                            || is_ew_lineage
                            || key.contains("manual")
                        {
                            1
                        } else {
                            0
                        }
                    }
                    Self::HeavyNavalOrdnance => {
                        if key.contains("fel")
                            || key.contains("lance")
                            || key.contains("laser")
                            || key.contains("pointdefense")
                            || key.contains("pd")
                        {
                            1
                        } else {
                            0
                        }
                    }
                    Self::ClosedLoopBiosphere => {
                        if key.contains("synthetic")
                            || key.contains("damage")
                            || key.contains("flag")
                        {
                            1
                        } else {
                            0
                        }
                    }
                    Self::SpaceFoldAndComms => {
                        if key.contains("relay") || key.contains("comm") || key.contains("wave") {
                            1
                        } else {
                            0
                        }
                    }
                }
            });
        let rid = routes[idx].as_str().unwrap();
        let route = &defs[rid];
        (
            rid,
            route["label_zh"].as_str().unwrap(),
            corp_science::category_from_slug(route["category"].as_str().unwrap()).unwrap(),
            route["subtype"].as_str().unwrap(),
            corp_science::material_from_slug(route["material"].as_str().unwrap()).unwrap(),
            route["process_id"].as_str().unwrap(),
        )
    }

    /// Deterministically assign a Corp's indigenous engineering school/route (`0` vs `1`)
    /// so different MegaCorps across the galaxy pursue distinct US-vs-Soviet style design philosophies.
    pub fn default_route_for_corp(self, corp_id: &str) -> (&'static str, &'static str) {
        self.default_route_with_data(official(), corp_id)
    }
    pub fn default_route_with_data<'a>(
        self,
        data: &'a CompiledV2Data,
        corp_id: &str,
    ) -> (&'a str, &'a str) {
        let mut seed_buf = String::with_capacity(corp_id.len() + 32);
        seed_buf.push_str(corp_id);
        seed_buf.push(':');
        seed_buf.push_str(self.slug());
        let routes = self.spec(data)["routes"].as_array().unwrap();
        let idx = (crate::v2::types::fnv1a64(seed_buf.as_bytes()) % (routes.len() as u64)) as usize;
        let probe = routes[idx].as_str().unwrap();
        let (rid, rzh, ..) = self.route_with_data(data, probe);
        (rid, rzh)
    }
}

pub const DEFAULT_RD_GEN_METRIC_THRESHOLDS_BP: [i64; 5] = [10_600, 11_300, 12_050, 12_750, 13_400];

fn default_fom_10000() -> i64 {
    10_000
}

/// Extract the 5 objective `[Gen.2 ..= Gen.6]` Figure-of-Merit thresholds (`bp`) from
/// Layer-1 `RdSpecializationData.fom_gen_thresholds_bp` (`[Gen.1, Gen.2, Gen.3, Gen.4, Gen.5, Gen.6]`).
#[inline]
pub fn rd_gen_thresholds_from_spec(spec: &sc_v2_data::types::RdSpecializationData) -> [i64; 5] {
    let thrs = &spec.fom_gen_thresholds_bp;
    if thrs.len() >= 6 {
        [thrs[1], thrs[2], thrs[3], thrs[4], thrs[5]]
    } else if thrs.len() == 5 {
        [thrs[0], thrs[1], thrs[2], thrs[3], thrs[4]]
    } else {
        DEFAULT_RD_GEN_METRIC_THRESHOLDS_BP
    }
}

#[inline]
pub fn rd_gen_thresholds_from_data(data: &sc_v2_data::types::CompiledV2Data) -> [i64; 5] {
    rd_gen_thresholds_from_spec(&data.shipbuilding_formulas.rd_specialization)
}

/// Resolve the active `[Gen.2 ..= Gen.6]` Figure-of-Merit thresholds (`bp`) for `world`:
/// prioritizes active modded/hot-reloaded `world.data()` / `world.try_luts()` whenever `bundle_hash`
/// differs from `official_base_static()`, while preserving direct `world.rules_cfg` overrides in tests.
#[inline]
pub fn resolve_world_rd_gen_thresholds_bp(world: &WorldV2) -> [i64; 5] {
    let data = world.data();
    let spec = &data.shipbuilding_formulas.rd_specialization;
    if data.bundle_hash != sc_v2_data::types::CompiledV2Data::official_base_static().bundle_hash {
        if let Some(arr) = world
            .try_luts()
            .and_then(|l| l.rule_at("/science_daily/fom_gen_thresholds_bp"))
            .and_then(Value::as_array)
        {
            if arr.len() >= 5 {
                if let (Some(a0), Some(a1), Some(a2), Some(a3), Some(a4)) = (
                    arr[0].as_i64(),
                    arr[1].as_i64(),
                    arr[2].as_i64(),
                    arr[3].as_i64(),
                    arr[4].as_i64(),
                ) {
                    return [a0, a1, a2, a3, a4];
                }
            }
        }
        return rd_gen_thresholds_from_spec(spec);
    }
    if world.rules_cfg.rd_gen_metric_thresholds_bp != data.rules.rd_gen_metric_thresholds_bp {
        return world.rules_cfg.rd_gen_metric_thresholds_bp;
    }
    rd_gen_thresholds_from_spec(spec)
}

/// Classify technological generation (`Gen.1 ..= Gen.6`) strictly by checking which objective
/// physical Figure-of-Merit (`FoM`) benchmark threshold the subsystem's real metrics have crossed.
#[inline]
pub fn classify_gen_from_fom_bp(fom_bp: i64, thresholds: &[i64; 5]) -> u8 {
    let mut g = 1u8;
    for &th in thresholds {
        if fom_bp >= th {
            g += 1;
        } else {
            break;
        }
    }
    g.min(MAX_TECH_GEN)
}

#[inline]
pub fn classify_gen_from_fom_bp_with_data(
    fom_bp: i64,
    data: &sc_v2_data::types::CompiledV2Data,
) -> u8 {
    let th = rd_gen_thresholds_from_data(data);
    let max_gen = param(data, "max_tech_gen").clamp(1, 16) as u8;
    let mut g = 1u8;
    for &t in &th {
        if fom_bp >= t {
            g += 1;
        } else {
            break;
        }
    }
    g.min(max_gen)
}

#[inline]
pub fn baseline_fom_for_gen(gen: u8, thresholds: &[i64; 5]) -> i64 {
    baseline_with_data(official(), gen, thresholds)
}
fn baseline_with_data(data: &CompiledV2Data, gen: u8, thresholds: &[i64; 5]) -> i64 {
    match gen {
        0 | 1 => 10_000,
        g => {
            let idx = (g.min(MAX_TECH_GEN) - 2) as usize;
            thresholds[idx] + param(data, "baseline_gen_fom_offset_bp")
        }
    }
}

/// Metric distance (`bp`) between `current_gen` threshold floor and `current_gen + 1` threshold target,
/// reading thresholds from `data.shipbuilding_formulas.rd_specialization.fom_gen_thresholds_bp`.
pub fn frontier_work_required_with_data(
    current_gen: u8,
    data: &sc_v2_data::types::CompiledV2Data,
) -> Milli {
    let spec = &data.shipbuilding_formulas.rd_specialization;
    let gen1_floor = spec
        .fom_gen_thresholds_bp
        .first()
        .copied()
        .unwrap_or(10_000);
    let th = rd_gen_thresholds_from_spec(spec);
    let span_bp = match current_gen {
        0 | 1 => th[0] - gen1_floor,
        2 => th[1] - th[0],
        3 => th[2] - th[1],
        4 => th[3] - th[2],
        _ => th[4] - th[3],
    };
    Milli(span_bp.max(param(data, "min_work_span_bp")) * 1_000)
}

/// Metric distance (`bp`) between `current_gen` threshold floor and `current_gen + 1` threshold target
/// on the official base `CompiledV2Data`.
pub fn frontier_work_required(current_gen: u8) -> Milli {
    let base = sc_v2_data::types::CompiledV2Data::official_base();
    frontier_work_required_with_data(current_gen, &base)
}

/// Organization cost multiplier is strictly `1x` (zero hardcoded count penalty!).
/// Specialization emerges organically from `compute_domain_achievable_ceiling_bp` —
/// spreading focus across 6 domains caps achievable physical mastery at industrial `Gen.3`,
/// whereas concentrating organizational focus + market adoption flywheel unlocks `Gen.5–Gen.6` pinnacle.
#[inline]
pub fn compute_rd_org_multiplier(_active_frontiers_count: usize) -> i64 {
    1
}

fn focus_lut(luts: Option<&sc_v2_data::ops::lut::BakedLutBank>, share: u16) -> Option<i64> {
    luts.and_then(|l| l.eval_1d("rd_focus_ceiling_bonus_1d", i64::from(share.min(10_000))))
}
fn ceiling(
    data: &Arc<CompiledV2Data>,
    luts: Option<&sc_v2_data::ops::lut::BakedLutBank>,
    share: u16,
    budget: Milli,
    samples: u32,
    generalist: i64,
    specialist: i64,
) -> i64 {
    let out = rule(
        data,
        "compute_achievable_ceiling_and_advance",
        json!({
            "focus_share_bp": share,
            "monthly_budget_milli": budget.raw(),
            "empirical_samples": samples,
            "generalist_cap_bp": generalist,
            "specialist_cap_bp": specialist,
            "focus_lut_bp": focus_lut(luts,share),
        }),
    );
    num(&out, "raw_ceiling_bp")
}
pub fn compute_domain_achievable_ceiling_bp_with_bundle(
    data: &sc_v2_data::types::CompiledV2Data,
    luts: Option<&sc_v2_data::ops::lut::BakedLutBank>,
    focus_share_bp: u16,
    monthly_budget: Milli,
    empirical_samples: u32,
    generalist_cap_bp: i64,
    specialist_cap_bp: i64,
) -> i64 {
    ceiling(
        &corp_science::data_arc_from_ref(data),
        luts,
        focus_share_bp,
        monthly_budget,
        empirical_samples,
        generalist_cap_bp,
        specialist_cap_bp,
    )
}

#[inline]
pub fn compute_domain_achievable_ceiling_bp_for_world(
    world: &WorldV2,
    focus_share_bp: u16,
    monthly_budget: Milli,
    empirical_samples: u32,
    generalist_cap_bp: i64,
    specialist_cap_bp: i64,
) -> i64 {
    ceiling(
        &world.data_arc(),
        world.try_luts(),
        focus_share_bp,
        monthly_budget,
        empirical_samples,
        generalist_cap_bp,
        specialist_cap_bp,
    )
}

/// Outcome-constrained physical mastery ceiling (`10_000 ..= specialist_cap_bp`) on official base data & LUTs.
pub fn compute_domain_achievable_ceiling_bp(
    focus_share_bp: u16,
    monthly_budget: Milli,
    empirical_samples: u32,
    generalist_cap_bp: i64,
    specialist_cap_bp: i64,
) -> i64 {
    let base = sc_v2_data::types::CompiledV2Data::official_base();
    let luts = crate::v2::policy_host::official_base_luts();
    compute_domain_achievable_ceiling_bp_with_bundle(
        &base,
        Some(&luts),
        focus_share_bp,
        monthly_budget,
        empirical_samples,
        generalist_cap_bp,
        specialist_cap_bp,
    )
}

/// Monthly altitude-damped physical Figure-of-Merit advancement toward `ceiling_bp`.
/// Fast early industrial convergence (`Gen.1 -> Gen.2/3`), followed by steep high-frontier
/// thermodynamic/tolerance resistance requiring sustained multi-year focus & empirical samples for `Gen.5/6`.
pub fn advance_fom_toward_ceiling_bp(
    cur_fom_bp: i64,
    ceiling_bp: i64,
    monthly_budget: Milli,
    focus_share_bp: u16,
    damping_bp: i64,
) -> i64 {
    let out = rule(
        &CompiledV2Data::official_base(),
        "compute_achievable_ceiling_and_advance",
        json!({
            "cur_fom_bp": cur_fom_bp,
            "ceiling_override_bp": ceiling_bp,
            "advance_budget_milli": monthly_budget.raw(),
            "focus_share_bp": focus_share_bp,
            "damping_bp": damping_bp,
        }),
    );
    num(&out, "next_fom_bp")
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CorpFrontierProgress {
    pub frontier: TechFrontier,
    pub own_gen: u8,
    pub mil_spec_gen: u8,
    pub progress: Milli,
    pub cumulative_rd_invested: Milli,
    #[serde(default = "default_fom_10000")]
    pub figure_of_merit_bp: i64,
    #[serde(default)]
    pub focus_share_bp: u16,
    #[serde(default = "default_fom_10000")]
    pub achievable_ceiling_bp: i64,
    #[serde(default)]
    pub empirical_samples: u32,
    #[serde(default)]
    pub route_id: String,
    #[serde(default)]
    pub route_zh: String,
}

impl CorpFrontierProgress {
    pub fn new(frontier: TechFrontier) -> Self {
        Self::for_corp(frontier, official(), "corp_0")
    }
    pub fn for_corp(frontier: TechFrontier, data: &CompiledV2Data, id: &str) -> Self {
        let (rid, rzh) = frontier.default_route_with_data(data, id);
        Self {
            frontier,
            own_gen: 1,
            mil_spec_gen: 1,
            progress: Milli::ZERO,
            cumulative_rd_invested: Milli::ZERO,
            figure_of_merit_bp: 10_000,
            focus_share_bp: 0,
            achievable_ceiling_bp: 10_000,
            empirical_samples: 0,
            route_id: rid.to_string(),
            route_zh: rzh.to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RdCostQuote {
    pub active_count: usize,
    pub org_multiplier: i64,
    pub per_frontier_base_budget: Milli,
    pub per_frontier_escalated_cost: Milli,
    pub base_cost_sum: Milli,
    pub escalated_org_cost: Milli,
    pub frontier_maintenance_cost: Milli,
    pub total_monthly_required: Milli,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CorpFrontierRdPlan {
    pub active_frontiers: Vec<TechFrontier>,
    pub monthly_budget_per_frontier: Milli,
    #[serde(default)]
    pub domain_budgets: BTreeMap<TechFrontier, Milli>,
    pub frontiers: BTreeMap<TechFrontier, CorpFrontierProgress>,
    pub last_month_org_multiplier: i64,
    pub last_month_required_cost: Milli,
    pub last_month_paid_cost: Milli,
    pub last_month_maintenance_paid: Milli,
    pub last_month_funded_frontiers: Vec<TechFrontier>,
    pub last_month_stalled_frontiers: Vec<TechFrontier>,
}

impl Default for CorpFrontierRdPlan {
    fn default() -> Self {
        Self::for_corp(official(), "corp_0")
    }
}

impl CorpFrontierRdPlan {
    pub fn for_corp(data: &CompiledV2Data, id: &str) -> Self {
        let mut frontiers = BTreeMap::new();
        for f in TechFrontier::ALL {
            frontiers.insert(f, CorpFrontierProgress::for_corp(f, data, id));
        }
        Self {
            active_frontiers: Vec::new(),
            monthly_budget_per_frontier: Milli::from_int(param(data, "default_rd_budget_cr")),
            domain_budgets: BTreeMap::new(),
            frontiers,
            last_month_org_multiplier: 1,
            last_month_required_cost: Milli::ZERO,
            last_month_paid_cost: Milli::ZERO,
            last_month_maintenance_paid: Milli::ZERO,
            last_month_funded_frontiers: Vec::new(),
            last_month_stalled_frontiers: Vec::new(),
        }
    }

    pub fn budget_for_frontier(&self, frontier: TechFrontier) -> Milli {
        if let Some(&b) = self.domain_budgets.get(&frontier) {
            if b > Milli::ZERO {
                return b;
            }
        }
        if self.active_frontiers.contains(&frontier) {
            self.monthly_budget_per_frontier.max(Milli::ZERO)
        } else {
            Milli::ZERO
        }
    }

    pub fn total_active_budget(&self) -> Milli {
        let mut sum = Milli::ZERO;
        for f in TechFrontier::ALL {
            let b = self.budget_for_frontier(f);
            if b > Milli::ZERO {
                sum += b;
            }
        }
        sum
    }

    pub fn focus_share_for_frontier(&self, frontier: TechFrontier) -> u16 {
        let b = self.budget_for_frontier(frontier);
        let tot = self.total_active_budget();
        if b <= Milli::ZERO || tot <= Milli::ZERO {
            0
        } else {
            (((b.raw() as i128) * 10_000) / (tot.raw() as i128)).clamp(1, 10_000) as u16
        }
    }

    pub fn quote(&self) -> RdCostQuote {
        self.quote_with_data(official())
    }
    pub(super) fn quote_with_data(&self, data: &CompiledV2Data) -> RdCostQuote {
        let active_count = TechFrontier::ALL
            .into_iter()
            .filter(|&f| self.budget_for_frontier(f) > Milli::ZERO)
            .count();
        let org_multiplier = 1i64;
        let b = self.monthly_budget_per_frontier.max(Milli::ZERO);
        let base_cost_sum = self.total_active_budget();
        let free = param(data, "frontier_maint_free_gen") as u8;
        let maint_cr = self
            .frontiers
            .values()
            .map(|p| i64::from(p.own_gen.saturating_sub(free)))
            .sum::<i64>()
            .saturating_mul(param(data, "frontier_maint_per_gen_cr"));
        let frontier_maintenance_cost = Milli::from_int(maint_cr);
        RdCostQuote {
            active_count,
            org_multiplier,
            per_frontier_base_budget: b,
            per_frontier_escalated_cost: b,
            base_cost_sum,
            escalated_org_cost: base_cost_sum,
            frontier_maintenance_cost,
            total_monthly_required: base_cost_sum + frontier_maintenance_cost,
        }
    }
}

// ============================= 2. Ten Multi-Lineage ComponentVendors =============================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComponentVendorRecord {
    pub id: String,
    pub name: String,
    pub home_polity_id: String,
    pub primary_frontier: TechFrontier,
    pub primary_lineage_id: String,
    pub primary_lineage_zh: String,
    pub secondary_frontier: Option<TechFrontier>,
    pub secondary_lineage_id: Option<String>,
    pub secondary_lineage_zh: Option<String>,
    pub tech_gen: u8,
    pub mil_spec_gen: u8,
    pub rd_progress: Milli,
    #[serde(default = "default_fom_10000")]
    pub figure_of_merit_bp: i64,
    #[serde(default = "default_fom_10000")]
    pub achievable_ceiling_bp: i64,
    /// Post-tax net profit reinvestment rate (`2_500..=4_500 bp` = `25%..=45%`).
    pub rd_reinvest_bp: u16,
    pub base_part_price: Milli,
    pub base_enterprise_valuation: Milli,
    /// Player Corp equity share (`0`, `1_000..=4_900` minority symbiosis, or `10_000` full buyout).
    pub corp_equity_bp: u16,
    pub equity_holder_corp: Option<String>,
    pub embargo_foreign: bool,
    pub exclusive_licensee_corp: Option<String>,
    pub exclusive_until_month: u32,
    pub monthly_revenue_acc: Milli,
    pub monthly_royalty_paid_acc: Milli,
    pub monthly_civilian_orders_acc: u32,
    pub last_month_revenue: Milli,
    pub last_month_net_profit: Milli,
    pub last_month_rd_spend: Milli,
    pub last_month_civilian_orders: u32,
    pub last_month_corp_dividend: Milli,
    pub cumulative_civilian_orders: u64,
    pub cumulative_rd_spend: Milli,
    pub cumulative_corp_dividends: Milli,
}

impl ComponentVendorRecord {
    #[inline]
    pub fn account_key(&self) -> String {
        format!("vendor:{}", self.id)
    }

    #[inline]
    pub fn account_id(&self) -> AccountId {
        AccountId::NpcEco(self.account_key())
    }

    pub fn serves_frontier(&self, frontier: TechFrontier) -> bool {
        self.primary_frontier == frontier || self.secondary_frontier == Some(frontier)
    }

    pub fn lineage_for_frontier(&self, frontier: TechFrontier) -> Option<(&str, &str)> {
        if self.primary_frontier == frontier {
            Some((&self.primary_lineage_id, &self.primary_lineage_zh))
        } else if self.secondary_frontier == Some(frontier) {
            match (
                self.secondary_lineage_id.as_deref(),
                self.secondary_lineage_zh.as_deref(),
            ) {
                (Some(id), Some(zh)) => Some((id, zh)),
                _ => None,
            }
        } else {
            None
        }
    }

    #[inline]
    pub fn is_full_buyout(&self) -> bool {
        self.corp_equity_bp >= 10_000
    }

    #[inline]
    pub fn is_minority_symbiosis(&self) -> bool {
        self.minority_with_data(official())
    }
    fn minority_with_data(&self, data: &CompiledV2Data) -> bool {
        (param(data, "minority_min_bp")..=param(data, "minority_max_bp"))
            .contains(&i64::from(self.corp_equity_bp))
    }
    pub fn volume_learning_mult_bp(&self) -> i64 {
        self.learning_with_data(official())
    }
    fn learning_with_data(&self, data: &CompiledV2Data) -> i64 {
        if self.is_full_buyout() {
            param(data, "full_buyout_volume_learning_mult_bp")
        } else {
            10_000
        }
    }
    pub fn conglomerate_damping_bp(&self) -> i64 {
        self.damping_with_data(official())
    }
    fn damping_with_data(&self, data: &CompiledV2Data) -> i64 {
        if self.is_full_buyout() {
            param(data, "full_buyout_conglomerate_damping_bp")
        } else {
            10_000
        }
    }

    fn quotes(&self, data: &Arc<CompiledV2Data>, corp_id: &str, target: u16, cash: Milli) -> Value {
        let holder = self.equity_holder_corp.as_deref() == Some(corp_id);
        rule(
            data,
            "evaluate_vendor_quotes_pnl_and_antimonopoly",
            json!({
                "mode": "quotes",
                "tech_gen": self.tech_gen,
                "last_month_orders": self.last_month_civilian_orders,
                "base_valuation_milli": self.base_enterprise_valuation.raw(),
                "cash_balance_milli": cash.raw(),
                "corp_equity_bp": self.corp_equity_bp,
                "target_share_bp": target,
                "corp_is_full_owner": holder && self.is_full_buyout(),
                "corp_is_minority_owner": holder && self.minority_with_data(data),
            }),
        )
    }
    pub fn enterprise_valuation(&self, cash_balance: Milli) -> Milli {
        Milli(num(
            &self.quotes(&CompiledV2Data::official_base(), "", 0, cash_balance),
            "enterprise_valuation_milli",
        ))
    }
    pub fn equity_acquisition_cost(&self, target_share_bp: u16, cash_balance: Milli) -> Milli {
        self.equity_cost_with_data(
            &CompiledV2Data::official_base(),
            target_share_bp,
            cash_balance,
        )
    }
    pub(super) fn equity_cost_with_data(
        &self,
        data: &Arc<CompiledV2Data>,
        target_share_bp: u16,
        cash_balance: Milli,
    ) -> Milli {
        Milli(num(
            &self.quotes(data, "", target_share_bp, cash_balance),
            "equity_acquisition_cost_milli",
        ))
    }
    pub fn license_fee_quote(&self, corp_id: &str, mode: VendorLicenseMode) -> (Milli, Milli) {
        self.license_quote_with_data(&CompiledV2Data::official_base(), corp_id, mode)
    }
    pub(super) fn license_quote_with_data(
        &self,
        data: &Arc<CompiledV2Data>,
        corp_id: &str,
        mode: VendorLicenseMode,
    ) -> (Milli, Milli) {
        let q = self.quotes(data, corp_id, 0, Milli::ZERO);
        match mode {
            VendorLicenseMode::SingleHull => {
                (Milli(num(&q, "single_hull_upfront_milli")), Milli::ZERO)
            }
            VendorLicenseMode::PerHull => (
                Milli(num(&q, "per_hull_upfront_milli")),
                Milli(num(&q, "per_hull_royalty_milli")),
            ),
            VendorLicenseMode::Exclusive => {
                (Milli(num(&q, "exclusive_upfront_milli")), Milli::ZERO)
            }
        }
    }
}

// ============================= 3. Bidirectional PatentExchange =============================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PatentListingMode {
    PerHull,
    RegionalExclusive,
    Buyout,
}

impl PatentListingMode {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "per_hull" | "perhull" => Some(Self::PerHull),
            "regional_exclusive" | "regionalexclusive" | "exclusive" => {
                Some(Self::RegionalExclusive)
            }
            "buyout" => Some(Self::Buyout),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::PerHull => "per_hull",
            Self::RegionalExclusive => "regional_exclusive",
            Self::Buyout => "buyout",
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::PerHull => "按船计件许可",
            Self::RegionalExclusive => "区域独占许可",
            Self::Buyout => "专利一次性买断",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VendorLicenseMode {
    SingleHull,
    PerHull,
    Exclusive,
}

impl VendorLicenseMode {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "single_hull" | "singlehull" => Some(Self::SingleHull),
            "per_hull" | "perhull" => Some(Self::PerHull),
            "exclusive" => Some(Self::Exclusive),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::SingleHull => "single_hull",
            Self::PerHull => "per_hull",
            Self::Exclusive => "exclusive",
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::SingleHull => "单船制造许可",
            Self::PerHull => "按船计件长期授权",
            Self::Exclusive => "限时排他独占授权",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublishedPatentListing {
    pub id: String,
    pub owner_corp_id: String,
    #[serde(default)]
    pub owner_house_id: Option<String>,
    #[serde(default)]
    pub owner_display_name: Option<String>,
    pub source_id: String,
    pub title: String,
    pub frontier: TechFrontier,
    pub tech_gen: u8,
    pub mode: PatentListingMode,
    pub upfront_fee: Milli,
    pub per_hull_royalty: Milli,
    pub active: bool,
    pub in_public_pool: bool,
    pub bought_out_by: Option<String>,
    pub regional_polity_id: Option<String>,
    pub licensed_entities: BTreeSet<String>,
    pub hulls_royalty_collected: u64,
    pub last_month_royalties: Milli,
    pub total_upfront_earned: Milli,
    pub total_royalties_earned: Milli,
    pub created_day: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CorpVendorLicense {
    pub id: String,
    pub corp_id: String,
    pub vendor_id: String,
    pub vendor_name: String,
    pub frontiers: Vec<TechFrontier>,
    pub licensed_gen: u8,
    pub mode: VendorLicenseMode,
    pub upfront_paid: Milli,
    pub per_hull_royalty: Milli,
    pub remaining_hulls: Option<u32>,
    pub total_royalties_paid: Milli,
    pub active: bool,
    pub acquired_day: u64,
}

// ============================= 4. CivilianDemandRegistry =============================

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CivilianShipSector {
    Hauling,
    Mining,
    SolarHarvest,
    DeepSurvey,
}

impl CivilianShipSector {
    pub const ALL: [Self; 4] = [
        Self::Hauling,
        Self::Mining,
        Self::SolarHarvest,
        Self::DeepSurvey,
    ];

    fn spec(self, data: &CompiledV2Data) -> &Value {
        &catalog(data)["civilian_sectors"][match self {
            Self::Hauling => "hauling",
            Self::Mining => "mining",
            Self::SolarHarvest => "solar_harvest",
            Self::DeepSurvey => "deep_survey",
        }]
    }
    pub fn label_zh(self) -> &'static str {
        self.spec(official())["label_zh"].as_str().unwrap()
    }
    pub fn required_frontiers(self) -> [TechFrontier; 2] {
        self.required_with_data(official())
    }
    pub(super) fn required_with_data(self, data: &CompiledV2Data) -> [TechFrontier; 2] {
        let req = &self.spec(data)["required_frontiers"];
        [frontier_slug(&req[0]), frontier_slug(&req[1])]
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CivilianInBuildBatch {
    pub sector: CivilianShipSector,
    pub hulls: u32,
    pub months_remaining: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PolityCivilianDemandState {
    pub polity_id: String,
    pub target_hauling_hulls: u32,
    pub target_mining_hulls: u32,
    pub target_solar_hulls: u32,
    pub target_survey_hulls: u32,
    pub active_civilian_hulls: u32,
    pub in_build_batches: Vec<CivilianInBuildBatch>,
    pub attrition_counter: u32,
    pub last_month_net_demand: u32,
    pub last_month_hulls_ordered: u32,
    pub last_month_vendor_sourced_hulls: u32,
    pub last_month_alt_lineage_diverted_hulls: u32,
    pub last_month_domestic_fallback_hulls: u32,
    pub last_month_private_spend: Milli,
    pub cumulative_hulls_built: u64,
    pub cumulative_alt_lineage_hulls: u64,
    pub cumulative_domestic_fallback_hulls: u64,
}

impl PolityCivilianDemandState {
    #[inline]
    pub fn total_target_hulls(&self) -> u32 {
        self.target_hauling_hulls
            + self.target_mining_hulls
            + self.target_solar_hulls
            + self.target_survey_hulls
    }

    #[inline]
    pub fn in_build_hulls(&self) -> u32 {
        self.in_build_batches.iter().map(|b| b.hulls).sum()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CivilianDemandRegistry {
    pub by_polity: BTreeMap<String, PolityCivilianDemandState>,
}

// ============================= 5. Master PatentEcosystemBook =============================

/// Monthly private-capital & social-development innovation climate for one civilized polity.
/// Interlocks imperial taxation, planetary development, basic-science foundation, monopoly-neglected
/// high-margin niches, and agile private component-vendor R&D efficiency (`0` hidden-truth leaks!).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PolityPrivateInnovationClimate {
    pub polity_id: String,
    /// Blended effective tax burden (`bp`, e.g. `800` = 8% low tax .. `4_200` = 42% heavy tax).
    pub effective_tax_bp: u16,
    /// Planetary infrastructure, Imperial Academy & HiTech industrial base (`bp`, `10_000` = baseline).
    pub social_development_bp: u32,
    /// Existing basic/public scientific foundation (`bp`, `0..=10_000`) upon which private R&D builds.
    pub basic_science_foundation_bp: u32,
    /// Active domestic private-capital vitality index (`3_000..=16_500 bp`).
    pub private_capital_index_bp: u32,
    /// Independent private vendor R&D efficiency multiplier (`5_500..=15_500 bp`, beats official monopoly `10_000` when rich!).
    pub private_rd_efficiency_bp: i64,
    /// Scarcity profit margin premium (`bp`, `0..=4_000`) on frontiers neglected by the host MegaCorp.
    pub neglect_margin_bonus_bp: i64,
    /// Frontiers NOT prioritized by the host MegaCorp (high-margin opportunities attracting private capital).
    pub monopoly_neglected_frontiers: Vec<TechFrontier>,
    /// Real SFC-conserving private venture capital injected this month (`DomesticCorpPool/Households -> Vendors`).
    pub last_month_venture_inflow: Milli,
    pub cumulative_venture_inflow: Milli,
    /// True when starved private capital forces the host MegaCorp to stretch in-house R&D across 3–4 domains.
    pub corp_forced_broad_rd: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PatentEcosystemBook {
    pub initialized: bool,
    pub corp_rd_plans: BTreeMap<String, CorpFrontierRdPlan>,
    pub vendors: BTreeMap<String, ComponentVendorRecord>,
    pub listings: BTreeMap<String, PublishedPatentListing>,
    pub corp_vendor_licenses: Vec<CorpVendorLicense>,
    pub civilian_demand: CivilianDemandRegistry,
    pub public_pool_gen: BTreeMap<TechFrontier, u8>,
    pub galactic_frontier_gen: BTreeMap<TechFrontier, u8>,
    pub processed_corp_job_ids: BTreeSet<String>,
    pub last_month_anti_monopoly_levy: Milli,
    pub cumulative_anti_monopoly_levy: Milli,
    pub last_month_patent_royalties_to_corp: Milli,
    pub cumulative_patent_royalties_to_corp: Milli,
    #[serde(default)]
    pub last_month_patent_royalties_by_corp: BTreeMap<String, Milli>,
    #[serde(default)]
    pub cumulative_patent_royalties_by_corp: BTreeMap<String, Milli>,
    pub last_month_vendor_dividends_to_corp: Milli,
    pub cumulative_vendor_dividends_to_corp: Milli,
    pub next_seq: u64,
    #[serde(default)]
    pub months_settled: u32,
    #[serde(default)]
    pub polity_innovation_climate: BTreeMap<String, PolityPrivateInnovationClimate>,
}

impl PatentEcosystemBook {
    fn alloc_id(&mut self, prefix: &str) -> String {
        self.next_seq += 1;
        format!("{prefix}_{}", self.next_seq)
    }

    /// Resolve `(effective_gen, effective_fom_bp, active_route_id, active_route_zh)` for `corp_id` on `frontier`
    /// across own R&D / bench-certified designs, licensed Vendor/Voyager patents, 100%-owned Vendors,
    /// and the galactic public reference pool.
    pub fn effective_corp_frontier_profile(
        &self,
        corp_id: &str,
        frontier: TechFrontier,
        thresholds: &[i64; 5],
    ) -> (u8, i64, String, String) {
        self.profile_with_data(official(), corp_id, frontier, thresholds)
    }
    pub(super) fn profile_with_data(
        &self,
        data: &CompiledV2Data,
        corp_id: &str,
        frontier: TechFrontier,
        thresholds: &[i64; 5],
    ) -> (u8, i64, String, String) {
        let (def_rid, def_rzh) = frontier.default_route_with_data(data, corp_id);
        let (mut best_fom, mut best_gen, mut best_rid, mut best_rzh) = self
            .corp_rd_plans
            .get(corp_id)
            .and_then(|p| p.frontiers.get(&frontier))
            .map(|fp| {
                let fom = fp
                    .figure_of_merit_bp
                    .max(baseline_with_data(data, fp.own_gen, thresholds));
                let g = classify_gen_from_fom_bp(fom, thresholds).max(fp.own_gen);
                let rid = if fp.route_id.is_empty() {
                    def_rid.to_string()
                } else {
                    fp.route_id.clone()
                };
                let rzh = if fp.route_zh.is_empty() {
                    def_rzh.to_string()
                } else {
                    fp.route_zh.clone()
                };
                (fom, g, rid, rzh)
            })
            .unwrap_or_else(|| (10_000, 1, def_rid.to_string(), def_rzh.to_string()));

        let pub_gen = self.public_pool_gen.get(&frontier).copied().unwrap_or(1);
        let pub_fom = baseline_with_data(data, pub_gen, thresholds);
        if pub_fom > best_fom || pub_gen > best_gen {
            best_fom = best_fom.max(pub_fom);
            best_gen = best_gen.max(pub_gen);
        }

        for lic in &self.corp_vendor_licenses {
            if lic.corp_id == corp_id
                && lic.active
                && lic.remaining_hulls.map_or(true, |r| r > 0)
                && lic.frontiers.contains(&frontier)
            {
                let (lic_fom, l_rid, l_rzh) = if let Some(v) = self.vendors.get(&lic.vendor_id) {
                    let vfom = v.figure_of_merit_bp.max(baseline_with_data(
                        data,
                        lic.licensed_gen.max(v.tech_gen),
                        thresholds,
                    ));
                    let (rid, rzh) = v
                        .lineage_for_frontier(frontier)
                        .unwrap_or((def_rid, def_rzh));
                    (vfom, rid.to_string(), rzh.to_string())
                } else {
                    (
                        baseline_with_data(data, lic.licensed_gen, thresholds),
                        def_rid.to_string(),
                        def_rzh.to_string(),
                    )
                };
                let l_gen = classify_gen_from_fom_bp(lic_fom, thresholds).max(lic.licensed_gen);
                if lic_fom > best_fom || (l_gen > best_gen && lic_fom >= best_fom) {
                    best_fom = lic_fom;
                    best_gen = best_gen.max(l_gen);
                    best_rid = l_rid;
                    best_rzh = l_rzh;
                }
            }
        }

        for v in self.vendors.values() {
            if v.is_full_buyout()
                && v.equity_holder_corp.as_deref() == Some(corp_id)
                && v.serves_frontier(frontier)
            {
                let vfom = v
                    .figure_of_merit_bp
                    .max(baseline_with_data(data, v.tech_gen, thresholds));
                let vgen = classify_gen_from_fom_bp(vfom, thresholds).max(v.tech_gen);
                if vfom > best_fom || vgen > best_gen {
                    best_fom = best_fom.max(vfom);
                    best_gen = best_gen.max(vgen);
                    if let Some((rid, rzh)) = v.lineage_for_frontier(frontier) {
                        best_rid = rid.to_string();
                        best_rzh = rzh.to_string();
                    }
                }
            }
        }

        (best_gen.min(MAX_TECH_GEN), best_fom, best_rid, best_rzh)
    }

    pub fn effective_corp_frontier_gen_with_data(
        &self,
        corp_id: &str,
        frontier: TechFrontier,
        data: &sc_v2_data::types::CompiledV2Data,
    ) -> u8 {
        let th = rd_gen_thresholds_from_data(data);
        self.profile_with_data(data, corp_id, frontier, &th).0
    }

    pub fn effective_corp_frontier_gen(&self, corp_id: &str, frontier: TechFrontier) -> u8 {
        let base = sc_v2_data::types::CompiledV2Data::official_base();
        self.effective_corp_frontier_gen_with_data(corp_id, frontier, &base)
    }

    pub fn effective_corp_frontier_fom_bp(
        &self,
        corp_id: &str,
        frontier: TechFrontier,
        thresholds: &[i64; 5],
    ) -> i64 {
        self.effective_corp_frontier_profile(corp_id, frontier, thresholds)
            .1
    }

    /// Keel structural materials unlock strictly when the Corp's achieved physical structural
    /// stiffness/gravity-damping Figure-of-Merit crosses the objective engineering stress lines.
    pub fn unlocked_keel_materials_with_thresholds(
        &self,
        corp_id: &str,
        thresholds: &[i64; 5],
    ) -> Vec<KeelMaterialTier> {
        self.keels(official(), corp_id, thresholds)
    }

    fn keels(
        &self,
        data: &CompiledV2Data,
        corp_id: &str,
        thresholds: &[i64; 5],
    ) -> Vec<KeelMaterialTier> {
        let (_, struct_fom_bp, _, _) = self.profile_with_data(
            data,
            corp_id,
            TechFrontier::KeelGravityMaterials,
            thresholds,
        );
        let mut out = vec![KeelMaterialTier::StandardSteel];
        if struct_fom_bp >= thresholds[0] {
            out.push(KeelMaterialTier::CarbonNanoKeel);
        }
        if struct_fom_bp >= thresholds[1] {
            out.push(KeelMaterialTier::InertialGravityMesh);
        }
        out
    }

    pub fn unlocked_keel_materials_with_data(
        &self,
        corp_id: &str,
        data: &sc_v2_data::types::CompiledV2Data,
    ) -> Vec<KeelMaterialTier> {
        let th = rd_gen_thresholds_from_data(data);
        self.keels(data, corp_id, &th)
    }

    pub fn unlocked_keel_materials(&self, corp_id: &str) -> Vec<KeelMaterialTier> {
        let base = sc_v2_data::types::CompiledV2Data::official_base();
        self.unlocked_keel_materials_with_data(corp_id, &base)
    }
}

fn populate_ecosystem_structures(world: &mut WorldV2) {
    let polity_ids: Vec<String> = world
        .polities
        .keys()
        .filter(|pid| !crate::v2::wild_factions::is_non_civilized_polity(pid.as_str()))
        .cloned()
        .collect();
    let fallback_polity = world.player_polity_id.clone();
    let corp_ids: Vec<String> = world.corps.keys().cloned().collect();
    let thresholds = resolve_world_rd_gen_thresholds_bp(world);
    let spec_cap = world.rules_cfg.rd_specialist_ceiling_bp;

    let data = world.data_arc();
    let baked_init = world
        .try_luts()
        .and_then(|l| l.rule_at("/science_daily/initial_civilian_demand"))
        .cloned();
    let book = &mut world.contracts.patent_ecosystem;
    for cid in corp_ids {
        let plan = book
            .corp_rd_plans
            .entry(cid.clone())
            .or_insert_with(|| CorpFrontierRdPlan::for_corp(&data, &cid));
        for f in TechFrontier::ALL {
            let (rid, rzh) = f.default_route_with_data(&data, &cid);
            let fp = plan
                .frontiers
                .entry(f)
                .or_insert_with(|| CorpFrontierProgress::for_corp(f, &data, &cid));
            if fp.route_id.is_empty() || fp.own_gen <= 1 && fp.empirical_samples == 0 {
                fp.route_id = rid.to_string();
                fp.route_zh = rzh.to_string();
            }
            if fp.figure_of_merit_bp < 10_000 {
                fp.figure_of_merit_bp = baseline_with_data(&data, fp.own_gen, &thresholds);
            }
        }
    }

    if book.vendors.is_empty() {
        for (idx, spec) in catalog(&data)["vendor_seeds"]
            .as_array()
            .unwrap()
            .iter()
            .enumerate()
        {
            let start_gen = num(spec, "start_gen") as u8;
            let home_pid = if polity_ids.is_empty() {
                fallback_polity.clone()
            } else {
                polity_ids[idx % polity_ids.len()].clone()
            };
            let init_fom = if start_gen >= 2 {
                thresholds[0] + param(&data, "vendor_start_gen2_fom_offset_bp")
            } else {
                param(&data, "vendor_start_gen1_fom_bp")
            };
            let v_ceil = if spec["secondary_frontier"].is_null() {
                spec_cap
            } else {
                spec_cap.saturating_sub(param(&data, "vendor_dual_ceiling_sub_bp"))
            };
            book.vendors.insert(
                spec["id"].as_str().unwrap().to_owned(),
                ComponentVendorRecord {
                    id: spec["id"].as_str().unwrap().to_owned(),
                    name: spec["name_zh"].as_str().unwrap().to_owned(),
                    home_polity_id: home_pid,
                    primary_frontier: frontier_slug(&spec["primary_frontier"]),
                    primary_lineage_id: spec["primary_lineage_id"].as_str().unwrap().to_owned(),
                    primary_lineage_zh: spec["primary_lineage_zh"].as_str().unwrap().to_owned(),
                    secondary_frontier: spec["secondary_frontier"]
                        .as_str()
                        .map(|s| TechFrontier::parse(s).unwrap()),
                    secondary_lineage_id: spec["secondary_lineage_id"].as_str().map(str::to_string),
                    secondary_lineage_zh: spec["secondary_lineage_zh"].as_str().map(str::to_string),
                    tech_gen: start_gen,
                    mil_spec_gen: start_gen.saturating_sub(1).max(1),
                    rd_progress: Milli::ZERO,
                    figure_of_merit_bp: init_fom,
                    achievable_ceiling_bp: v_ceil,
                    rd_reinvest_bp: num(spec, "rd_reinvest_bp") as u16,
                    base_part_price: Milli::from_int(num(spec, "base_part_price_cr")),
                    base_enterprise_valuation: Milli::from_int(num(spec, "base_valuation_cr")),
                    corp_equity_bp: 0,
                    equity_holder_corp: None,
                    embargo_foreign: false,
                    exclusive_licensee_corp: None,
                    exclusive_until_month: 0,
                    monthly_revenue_acc: Milli::ZERO,
                    monthly_royalty_paid_acc: Milli::ZERO,
                    monthly_civilian_orders_acc: 0,
                    last_month_revenue: Milli::ZERO,
                    last_month_net_profit: Milli::ZERO,
                    last_month_rd_spend: Milli::ZERO,
                    last_month_civilian_orders: 0,
                    last_month_corp_dividend: Milli::ZERO,
                    cumulative_civilian_orders: 0,
                    cumulative_rd_spend: Milli::ZERO,
                    cumulative_corp_dividends: Milli::ZERO,
                },
            );
        }
    }

    let initial = param(&data, "initial_civilian_hulls") as u32;
    let targets = baked_init.unwrap_or_else(|| {
        let cs = &catalog(&data)["civilian_sectors"];
        let t_haul = cs["hauling"]["base_target"].as_i64().unwrap_or(1)
            + cs["hauling"]["per_planet"].as_i64().unwrap_or(1)
            + (1 / cs["hauling"]["pop_factor_div"].as_i64().unwrap_or(1).max(1));
        let t_mine = cs["mining"]["base_target"].as_i64().unwrap_or(1)
            + cs["mining"]["per_planet"].as_i64().unwrap_or(1)
            + (1 / cs["mining"]["pop_factor_div"].as_i64().unwrap_or(1).max(1));
        let t_solar = cs["solar_harvest"]["base_target"].as_i64().unwrap_or(0)
            + cs["solar_harvest"]["per_planet"].as_i64().unwrap_or(1)
            + (1 / cs["solar_harvest"]["pop_factor_div"].as_i64().unwrap_or(1).max(1));
        let t_surv = cs["deep_survey"]["base_target"].as_i64().unwrap_or(1)
            + ((1 + cs["deep_survey"]["planet_add"].as_i64().unwrap_or(1))
                / cs["deep_survey"]["planet_div"].as_i64().unwrap_or(2).max(1));
        let net_demand = ((t_haul + t_mine + t_solar + t_surv) - i64::from(initial)).max(0);
        json!({
            "target_hauling_hulls": t_haul,
            "target_mining_hulls": t_mine,
            "target_solar_hulls": t_solar,
            "target_survey_hulls": t_surv,
            "net_demand": net_demand,
        })
    });
    for pid in &polity_ids {
        book.civilian_demand
            .by_polity
            .entry(pid.clone())
            .or_insert_with(|| PolityCivilianDemandState {
                polity_id: pid.clone(),
                target_hauling_hulls: num(&targets, "target_hauling_hulls") as u32,
                target_mining_hulls: num(&targets, "target_mining_hulls") as u32,
                target_solar_hulls: num(&targets, "target_solar_hulls") as u32,
                target_survey_hulls: num(&targets, "target_survey_hulls") as u32,
                active_civilian_hulls: initial,
                in_build_batches: Vec::new(),
                attrition_counter: 0,
                last_month_net_demand: num(&targets, "net_demand") as u32,
                last_month_hulls_ordered: 0,
                last_month_vendor_sourced_hulls: 0,
                last_month_alt_lineage_diverted_hulls: 0,
                last_month_domestic_fallback_hulls: 0,
                last_month_private_spend: Milli::ZERO,
                cumulative_hulls_built: 0,
                cumulative_alt_lineage_hulls: 0,
                cumulative_domestic_fallback_hulls: 0,
            });
    }

    book.initialized = true;
    recompute_galactic_frontier_and_public_pool(world);
}

/// Called during `new_world_v2` BEFORE `world.ledger.seal()`: seeds the 10 cross-national
/// `ComponentVendor` accounts via `ExternalTxKind::Genesis`.
pub fn init_patent_ecosystem_genesis(world: &mut WorldV2) -> Result<(), CoreError> {
    populate_ecosystem_structures(world);
    let vendor_accounts: Vec<AccountId> = world
        .contracts
        .patent_ecosystem
        .vendors
        .values()
        .map(ComponentVendorRecord::account_id)
        .collect();
    for acc in vendor_accounts {
        if world.ledger.balance(&acc) == Milli::ZERO {
            world.ledger.transfer(
                AccountId::External,
                acc,
                Milli::from_int(param(world.data(), "vendor_genesis_capital_cr")),
                "genesis_component_vendor_capital",
                Some(ExternalTxKind::Genesis),
            )?;
        }
    }
    Ok(())
}

/// Safe lazy initializer for legacy saves / unit tests constructed post-seal (ZERO `External` flow!).
pub fn ensure_patent_ecosystem_initialized(world: &mut WorldV2) {
    if !world.contracts.patent_ecosystem.initialized
        || world.contracts.patent_ecosystem.vendors.is_empty()
    {
        populate_ecosystem_structures(world);
    }
}

/// Recomputes galactic frontier generations, updates the `>= 2`-gen-behind public reference pool,
/// retires obsolete monopoly patent listings into the public pool, and syncs Corp unlocks.
pub fn recompute_galactic_frontier_and_public_pool(world: &mut WorldV2) -> Vec<String> {
    let mut notes = Vec::new();
    let corp_ids: Vec<String> = world.corps.keys().cloned().collect();
    let data = world.data_arc();
    let lag = param(&data, "public_pool_gen_lag") as u8;
    {
        let book = &mut world.contracts.patent_ecosystem;
        for frontier in TechFrontier::ALL {
            let max_vendor = book
                .vendors
                .values()
                .filter(|v| v.serves_frontier(frontier))
                .map(|v| v.tech_gen)
                .max()
                .unwrap_or(1);
            let max_corp = book
                .corp_rd_plans
                .values()
                .filter_map(|p| p.frontiers.get(&frontier))
                .map(|f| f.own_gen)
                .max()
                .unwrap_or(1);
            let max_listing = book
                .listings
                .values()
                .filter(|l| l.frontier == frontier)
                .map(|l| l.tech_gen)
                .max()
                .unwrap_or(1);
            let gal_gen = max_vendor.max(max_corp).max(max_listing).max(1);
            let pub_gen = gal_gen.saturating_sub(lag).max(1);
            book.galactic_frontier_gen.insert(frontier, gal_gen);
            let prev_pub = book.public_pool_gen.insert(frontier, pub_gen).unwrap_or(1);
            if pub_gen > prev_pub {
                notes.push(format!(
                    "星际公共参照池扩散：「{}」前沿已达 Gen.{}，落后两代及以上的 Gen.{} 技术自动纳入低价公共参照池",
                    frontier.label_with_data(&data),
                    gal_gen,
                    pub_gen
                ));
            }
        }

        for listing in book.listings.values_mut() {
            let pub_gen = book
                .public_pool_gen
                .get(&listing.frontier)
                .copied()
                .unwrap_or(1);
            if listing.tech_gen <= pub_gen && !listing.in_public_pool {
                listing.in_public_pool = true;
                listing.active = false;
                notes.push(format!(
                    "专利进入公共参照池：「{}」(Gen.{}) 已落后银河前沿两代以上，自动转为公共参照技术",
                    listing.title, listing.tech_gen
                ));
            }
        }
    }

    let corp_set: BTreeSet<String> = corp_ids.into_iter().collect();
    sync_corp_frontier_unlocks_batch(
        world,
        &corp_set,
        crate::v2::policy_host::is_in_daily_sim_phase(),
    );
    notes
}

#[derive(Clone)]
struct BakedFrontierUnlockProfile {
    tags: Vec<String>,
    nanocomposite_min_char_bp: u32,
    metamaterial_min_char_bp: u32,
    superconductor_min_char_bp: u32,
    superalloy_min_char_bp: u32,
    magnetoplasma_min_fit_bp: u32,
    sku_intensity_bp: u16,
    sku_tuning_bp: u16,
    clamped_fom_bp: u32,
    target_mature_rel_bp: u32,
    init_teething_rel_bp: u32,
    min_operating_part_months: u64,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct FrontierUnlockCacheKey {
    thresholds: [i64; 5],
    frontier: TechFrontier,
    gen: u8,
    fom_bp: i64,
    own_empirical_samples: u32,
    vendor_or_public_proven: bool,
}

struct ThreadFrontierUnlockCache {
    bundle_hash: String,
    entries: BTreeMap<FrontierUnlockCacheKey, Option<BakedFrontierUnlockProfile>>,
}

impl ThreadFrontierUnlockCache {
    const MAX_ENTRIES: usize = 2048;
    const fn new() -> Self {
        Self {
            bundle_hash: String::new(),
            entries: BTreeMap::new(),
        }
    }
}

thread_local! {
    static FRONTIER_UNLOCK_LUA_CACHE: std::cell::RefCell<ThreadFrontierUnlockCache> =
        const { std::cell::RefCell::new(ThreadFrontierUnlockCache::new()) };
}

fn synthesize_frontier_unlock_profile_lua_cached(
    data: &Arc<CompiledV2Data>,
    thresholds: &[i64; 5],
    frontier: TechFrontier,
    gen: u8,
    fom_bp: i64,
    own_empirical_samples: u32,
    vendor_or_public_proven: bool,
) -> Option<BakedFrontierUnlockProfile> {
    let key = FrontierUnlockCacheKey {
        thresholds: *thresholds,
        frontier,
        gen,
        fom_bp,
        own_empirical_samples,
        vendor_or_public_proven,
    };
    if let Some(hit) = FRONTIER_UNLOCK_LUA_CACHE.with(|c| {
        let guard = c.borrow();
        if guard.bundle_hash == data.bundle_hash {
            guard.entries.get(&key).cloned()
        } else {
            None
        }
    }) {
        return hit;
    }
    let p = rule(
        data,
        "synthesize_frontier_unlock_profile",
        json!({
            "thresholds": thresholds,
            "frontier_slug": frontier.slug(),
            "gen": gen,
            "fom_bp": fom_bp,
            "own_empirical_samples": own_empirical_samples,
            "vendor_or_public_proven": vendor_or_public_proven,
        }),
    );
    let profile = if !flag(&p, "active") {
        None
    } else {
        Some(BakedFrontierUnlockProfile {
            tags: p["tags"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_str().unwrap().to_owned())
                .collect(),
            nanocomposite_min_char_bp: num(&p, "nanocomposite_min_char_bp") as u32,
            metamaterial_min_char_bp: num(&p, "metamaterial_min_char_bp") as u32,
            superconductor_min_char_bp: num(&p, "superconductor_min_char_bp") as u32,
            superalloy_min_char_bp: num(&p, "superalloy_min_char_bp") as u32,
            magnetoplasma_min_fit_bp: num(&p, "magnetoplasma_min_fit_bp") as u32,
            sku_intensity_bp: num(&p, "sku_intensity_bp") as u16,
            sku_tuning_bp: num(&p, "sku_tuning_bp") as u16,
            clamped_fom_bp: num(&p, "clamped_fom_bp") as u32,
            target_mature_rel_bp: num(&p, "target_mature_rel_bp") as u32,
            init_teething_rel_bp: num(&p, "init_teething_rel_bp") as u32,
            min_operating_part_months: num(&p, "min_operating_part_months") as u64,
        })
    };
    FRONTIER_UNLOCK_LUA_CACHE.with(|c| {
        let mut guard = c.borrow_mut();
        if guard.bundle_hash != data.bundle_hash {
            guard.entries.clear();
            guard.bundle_hash.clear();
            guard.bundle_hash.push_str(&data.bundle_hash);
        } else if guard.entries.len() >= ThreadFrontierUnlockCache::MAX_ENTRIES {
            guard.entries.clear();
        }
        guard.entries.insert(key, profile.clone());
    });
    profile
}

#[inline]
fn val_i64(node: Option<&Value>, key: &str, fallback: i64) -> i64 {
    node.and_then(|v| v.get(key))
        .and_then(Value::as_i64)
        .unwrap_or(fallback)
}

#[allow(clippy::too_many_arguments)]
fn synthesize_frontier_unlock_profile_baked(
    data: &CompiledV2Data,
    luts: &sc_v2_data::ops::lut::BakedLutBank,
    thresholds: &[i64; 5],
    slug: &str,
    gen: u8,
    fom_bp: i64,
    own_empirical_samples: u32,
    vendor_or_public_proven: bool,
) -> Option<BakedFrontierUnlockProfile> {
    if fom_bp < thresholds[0] && gen < 2 {
        return None;
    }
    let fu = luts.rule_at("/science_daily/frontier_unlock");
    let gen_i64 = i64::from(gen);
    let mut tags = vec![format!("frontier_{slug}_gen{gen}")];
    let mut nano_min = 0i64;
    let mut meta_min = 0i64;
    let mut supercond_min = 0i64;
    let mut superalloy_min = 0i64;
    let mut mag_law_min = 0i64;

    match slug {
        "keel_gravity_materials" => {
            if fom_bp >= thresholds[0] {
                tags.push("keel_carbon_nano".to_string());
                tags.push("macro_span_2".to_string());
                tags.push("proc_precision_light".to_string());
                nano_min = val_i64(fu, "keel_nano_base_bp", 5_200) + (fom_bp - 10_000).max(0);
            }
            if fom_bp >= thresholds[1] {
                tags.push("keel_inertial_gravity_mesh".to_string());
                tags.push("macro_span_4".to_string());
                meta_min = val_i64(fu, "keel_meta_base_bp", 6_400) + (fom_bp - thresholds[0]).max(0);
            }
        }
        "magnetic_torch_propulsion" => {
            tags.push("thruster_t3".to_string());
            mag_law_min = val_i64(fu, "torch_mag_law_base_bp", 5_200) + (fom_bp - 10_000).max(0);
        }
        "thermal_superconductors" => {
            tags.push("proc_cryo_thermal".to_string());
            supercond_min =
                val_i64(fu, "thermal_supercond_base_bp", 5_800) + (fom_bp - 10_000).max(0);
        }
        "fire_control_supercomputing" => {
            tags.push("automation_t3".to_string());
        }
        "heavy_naval_ordnance" => {
            tags.push("armor_t3".to_string());
            tags.push("proc_mil_spec".to_string());
            superalloy_min =
                val_i64(fu, "ordnance_superalloy_base_bp", 5_400) + (fom_bp - 10_000).max(0);
        }
        "closed_loop_biosphere" => {
            tags.push("biosphere_closed_loop".to_string());
        }
        _ => {}
    }

    let inten_base = val_i64(fu, "sku_inten_base_bp", 4_600);
    let inten_span = val_i64(fu, "sku_inten_fom_span_bp", 3_600);
    let inten_cap = val_i64(fu, "sku_inten_cap_bp", 8_800);
    let sku_inten = (inten_base + (fom_bp - 10_000).clamp(0, inten_span)).min(inten_cap) as u16;
    let sku_tune = val_i64(fu, "sku_tuning_bp", 6_600) as u16;
    let clamped_fom = fom_bp.clamp(
        val_i64(fu, "fom_clamp_min_bp", 10_000),
        val_i64(fu, "fom_clamp_max_bp", 13_500),
    ) as u32;
    let target_mature = (val_i64(fu, "target_mature_base_bp", 9_350)
        + gen_i64 * val_i64(fu, "target_mature_per_gen_bp", 80))
    .min(val_i64(fu, "target_mature_cap_bp", 9_880)) as u32;
    let init_teething = (val_i64(fu, "init_teething_base_bp", 8_200)
        - (gen_i64 - 2).max(0) * val_i64(fu, "init_teething_per_gen_over_2_bp", 120))
    .max(0)
    .clamp(
        val_i64(fu, "init_teething_min_bp", 7_550),
        val_i64(fu, "init_teething_max_bp", 8_250),
    ) as u32;
    let sample_mult = val_i64(fu, "own_sample_part_months_mult", 3).max(0) as u64;
    let mut min_part_months = u64::from(own_empirical_samples).saturating_mul(sample_mult);
    if vendor_or_public_proven {
        let proven_min = luts
            .rule_i64(
                "/science_daily/vendor_proven_min_part_months",
                param(data, "vendor_proven_min_part_months"),
            )
            .max(0) as u64;
        min_part_months = min_part_months.max(proven_min);
    }

    Some(BakedFrontierUnlockProfile {
        tags,
        nanocomposite_min_char_bp: nano_min.max(0) as u32,
        metamaterial_min_char_bp: meta_min.max(0) as u32,
        superconductor_min_char_bp: supercond_min.max(0) as u32,
        superalloy_min_char_bp: superalloy_min.max(0) as u32,
        magnetoplasma_min_fit_bp: mag_law_min.max(0) as u32,
        sku_intensity_bp: sku_inten,
        sku_tuning_bp: sku_tune,
        clamped_fom_bp: clamped_fom,
        target_mature_rel_bp: target_mature,
        init_teething_rel_bp: init_teething,
        min_operating_part_months: min_part_months,
    })
}

/// Zero-Lua-call baked objective physical Figure-of-Merit (`FoM`, `bp`) evaluator matching
/// `scripts/v2/science/component_and_lab.lua::compute_component_physical_fom_bp` (`DailyLuaCalls == 0`).
pub fn compute_component_physical_fom_bp_baked(
    data: &CompiledV2Data,
    luts: &sc_v2_data::ops::lut::BakedLutBank,
    specs: &crate::v2::types::ComponentSpecsV2,
    category: ComponentCategory,
) -> i64 {
    let f = luts
        .rule_at("/science_daily/fom_formulas")
        .or_else(|| data.section("/physics/subtypes_and_fitting/fom_formulas"));
    compute_component_physical_fom_bp_from_section(f, specs, category)
}

/// Physical FoM evaluator delegating to live `component_and_lab.lua::compute_component_physical_fom_bp`
/// outside daily ticks and reading active `data.section("/physics/subtypes_and_fitting/fom_formulas")` inside daily ticks.
pub fn compute_component_physical_fom_bp_from_data(
    data: &CompiledV2Data,
    specs: &crate::v2::types::ComponentSpecsV2,
    category: ComponentCategory,
) -> i64 {
    if !crate::v2::policy_host::is_in_daily_sim_phase() {
        return corp_science::compute_component_physical_fom_bp_with_bundle(
            data, None, specs, category,
        );
    }
    compute_component_physical_fom_bp_from_section(
        data.section("/physics/subtypes_and_fitting/fom_formulas"),
        specs,
        category,
    )
}

fn compute_component_physical_fom_bp_from_section(
    f: Option<&Value>,
    specs: &crate::v2::types::ComponentSpecsV2,
    category: ComponentCategory,
) -> i64 {
    let min_mass = val_i64(f, "min_mass_milli", 1_000);
    let mass_t = i128::from((specs.mass_milli.max(min_mass) / 1_000).max(1));

    let raw_route_bp: i128 = match category {
        ComponentCategory::Thruster => {
            let isp_ref = i128::from(val_i64(f, "thruster_isp_ref", 1).max(1));
            let tpt_ref = i128::from(val_i64(f, "thruster_thrust_per_ton_ref", 1).max(1));
            let w_pri = i128::from(val_i64(f, "thruster_primary_weight_pct", 65));
            let w_sec = i128::from(val_i64(f, "thruster_secondary_weight_pct", 35));
            let isp_idx = (i128::from(specs.isp_milli.max(0)) * 10_000) / isp_ref;
            let thrust_per_ton = i128::from(specs.thrust_milli.max(0)) / mass_t;
            let thrust_idx = (thrust_per_ton * 10_000) / tpt_ref;
            let high_isp = (isp_idx * w_pri + thrust_idx * w_sec) / 100;
            let high_thrust = (thrust_idx * w_pri + isp_idx * w_sec) / 100;
            high_isp.max(high_thrust)
        }
        ComponentCategory::HullShell => {
            let stiff_hp_mult = i128::from(val_i64(f, "hull_stiff_hp_mult", 1));
            let stiff_ref = i128::from(val_i64(f, "hull_stiff_per_ton_ref", 1).max(1));
            let armor_mult = i128::from(val_i64(f, "hull_tough_armor_mult", 1));
            let res_mult = i128::from(val_i64(f, "hull_tough_resist_mult", 1));
            let tough_ref = i128::from(val_i64(f, "hull_tough_ref", 1).max(1));
            let stiff_num = i128::from(specs.struct_cap_bonus_milli.max(0))
                + i128::from(specs.hp_bonus_milli.max(0)) * stiff_hp_mult;
            let stiff_idx = (stiff_num * 10_000) / (mass_t * stiff_ref);
            let max_res = i128::from(specs.kinetic_resist_bp.max(specs.thermal_resist_bp));
            let tough_num = i128::from(specs.armor_milli.max(0)) * armor_mult
                + i128::from(specs.hp_bonus_milli.max(0))
                + max_res * res_mult;
            let tough_idx = (tough_num * 10_000) / tough_ref;
            stiff_idx.max(tough_idx)
        }
        ComponentCategory::Reactor => {
            let min_net = i128::from(val_i64(f, "reactor_min_net_pwr", 1_000));
            let pwr_mult = i128::from(val_i64(f, "reactor_pwr_mult", 2));
            let heat_mult = i128::from(val_i64(f, "reactor_heat_mult", 1));
            let burst_mult = i128::from(val_i64(f, "reactor_burst_mult", 1));
            let per_ton_ref = i128::from(val_i64(f, "reactor_per_ton_ref", 1).max(1));
            let net_pwr = min_net.max(
                i128::from(specs.power_gen_milli.max(0)) * pwr_mult
                    - i128::from(specs.heat_gen_milli.max(0)) * heat_mult
                    + i128::from(specs.burst_capacity_bp) * burst_mult,
            );
            (net_pwr * 10_000) / (mass_t * per_ton_ref)
        }
        ComponentCategory::Radiator => {
            let burst_mult = i128::from(val_i64(f, "radiator_burst_mult", 1));
            let per_ton_ref = i128::from(val_i64(f, "radiator_per_ton_ref", 1).max(1));
            let cool = i128::from(specs.heat_diss_milli.max(0))
                + i128::from(specs.burst_capacity_bp) * burst_mult;
            (cool * 10_000) / (mass_t * per_ton_ref)
        }
        ComponentCategory::Weapon => {
            let kin_ref = i128::from(val_i64(f, "weapon_kin_ref", 1).max(1));
            let pd_mult = i128::from(val_i64(f, "weapon_pd_mult", 2));
            let acc_mult = i128::from(val_i64(f, "weapon_acc_mult", 1));
            let beam_ref = i128::from(val_i64(f, "weapon_beam_pd_ref", 1).max(1));
            let fp = i128::from(specs.firepower_milli.max(0));
            let kin_idx = ((fp + i128::from(specs.penetration_milli.max(0))) * 10_000) / kin_ref;
            let beam_num = fp
                + i128::from(specs.pd_intercept_milli.max(0)) * pd_mult
                + i128::from(specs.accuracy_bonus_bp.max(0)) * acc_mult;
            let beam_idx = (beam_num * 10_000) / beam_ref;
            kin_idx.max(beam_idx)
        }
        ComponentCategory::Control => {
            let crew_mult = i128::from(val_i64(f, "control_auto_crew_mult", 1));
            let acc_mult = i128::from(val_i64(f, "control_auto_acc_mult", 1));
            let auto_floor = i128::from(val_i64(f, "control_auto_floor", 0));
            let gain_num = i128::from(val_i64(f, "control_gain_num", 1));
            let gain_den = i128::from(val_i64(f, "control_gain_den", 1).max(1));
            let ew_mult = i128::from(val_i64(f, "control_ew_mult", 1));
            let ew_floor = i128::from(val_i64(f, "control_ew_floor", 0));
            let auto_excess = (i128::from(specs.crew_reduction_bp) * crew_mult
                + i128::from(specs.accuracy_bonus_bp.max(0)) * acc_mult
                - auto_floor)
                .max(0);
            let auto_idx = 10_000 + (auto_excess * gain_num) / gain_den;
            let ew_excess = (i128::from(specs.ew_power_bp) * ew_mult
                + i128::from(specs.ew_resist_bp) * ew_mult
                - ew_floor)
                .max(0);
            let ew_idx = 10_000 + (ew_excess * gain_num) / gain_den;
            auto_idx.max(ew_idx)
        }
        ComponentCategory::Cabin => {
            let col_pct = i128::from(val_i64(f, "cabin_colony_pct", 100));
            let bio_floor = i128::from(val_i64(f, "cabin_bio_floor", 0));
            let bio_num = i128::from(val_i64(f, "cabin_bio_gain_num", 1));
            let bio_den = i128::from(val_i64(f, "cabin_bio_gain_den", 1).max(1));
            let dc_mult = i128::from(val_i64(f, "cabin_dc_mult", 1));
            let cmd_mult = i128::from(val_i64(f, "cabin_cmd_mult", 1));
            let dc_floor = i128::from(val_i64(f, "cabin_dc_floor", 0));
            let dc_num = i128::from(val_i64(f, "cabin_dc_gain_num", 1));
            let dc_den = i128::from(val_i64(f, "cabin_dc_gain_den", 1).max(1));
            let cargo_ref = i128::from(val_i64(f, "cabin_cargo_ref", 1).max(1));
            let col_equiv = (i128::from(specs.colony_speed_bp) * col_pct) / 100;
            let bio_base = i128::from(specs.supply_save_bp).max(col_equiv);
            let bio_idx = 10_000 + ((bio_base - bio_floor).max(0) * bio_num) / bio_den;
            let dc_excess = (i128::from(specs.damage_control_bp) * dc_mult
                + i128::from(specs.fleet_cmd_bp) * cmd_mult
                - dc_floor)
                .max(0);
            let dc_idx = 10_000 + (dc_excess * dc_num) / dc_den;
            let cargo_idx = (i128::from(specs.cargo_cap_milli.max(0)) * 10_000) / cargo_ref;
            bio_idx.max(dc_idx.max(cargo_idx))
        }
    };

    let rel_ref = val_i64(f, "rel_ref_bp", 8_800);
    let rel_clamped = (i64::from(specs.reliability_bp) - rel_ref).clamp(
        val_i64(f, "rel_delta_min_bp", -1_600),
        val_i64(f, "rel_delta_max_bp", 1_000),
    );
    let rel_adj = i128::from(rel_clamped / val_i64(f, "rel_adj_div", 4).max(1));
    let min_fom = i128::from(val_i64(f, "min_fom_bp", 8_500));
    let combined = min_fom.max(raw_route_bp + rel_adj);
    if combined > 10_000 {
        let excess = combined - 10_000;
        let head = i128::from(val_i64(f, "asymptote_headroom_bp", 4_200));
        let half = i128::from(val_i64(f, "asymptote_half_excess_bp", 2_800).max(1));
        let mapped = 10_000 + (excess * head) / (excess + half);
        mapped.clamp(10_000, i128::from(val_i64(f, "max_fom_bp", 13_450))) as i64
    } else {
        combined as i64
    }
}

#[allow(clippy::too_many_arguments)]
fn evaluate_component_specs_baked(
    data: &CompiledV2Data,
    luts: &sc_v2_data::ops::lut::BakedLutBank,
    science: &crate::v2::types::CorpScienceBook,
    category: ComponentCategory,
    subtype: &str,
    material_family: MaterialFamily,
    process_id: &str,
    intensity_bp: u16,
    tuning_bp: u16,
) -> crate::v2::types::ComponentSpecsV2 {
    use sc_v2_data::ops::math::{clamp_i64, isqrt_i64, mul_div_round};

    let law_dom = category.governing_law();
    let cosmic_dom = corp_science::cosmic_domain_for_category(category);
    let init_law_fit = luts.rule_i64(
        "/science_daily/init_law_fit_precision_bp",
        i64::from(data.u32_at(
            "/physics/subtypes_and_fitting/fees_and_gates/init_law_fit_precision_bp",
            3_000,
        )),
    ) as u32;
    let init_mat_char = luts.rule_i64(
        "/science_daily/init_material_char_bp",
        i64::from(data.u32_at(
            "/physics/subtypes_and_fitting/fees_and_gates/init_material_char_bp",
            3_800,
        )),
    ) as u32;
    let (law_fit_bp, best_sample_opt) = match science.physics_laws.get(&law_dom) {
        Some(l) => (
            l.fit_precision_bp,
            l.samples
                .iter()
                .max_by_key(|s| (s.measured_yield_bp, s.day))
                .map(|s| s.tuning_bp),
        ),
        None => (init_law_fit, None),
    };
    let mat_char_bp = science
        .materials
        .get(&material_family)
        .map_or(init_mat_char, |m| m.characterization_bp);

    let cfg = luts
        .rule_at("/science_daily/law_and_spec_curves")
        .or_else(|| data.section("/physics/subtypes_and_fitting/law_and_spec_curves"));
    let procs = luts
        .rule_at("/science_daily/processes")
        .or_else(|| data.section("/physics/subtypes_and_fitting/processes"));
    let subtypes = luts
        .rule_at("/science_daily/subtypes")
        .or_else(|| data.section("/physics/subtypes_and_fitting/subtypes"));

    let cat_key = corp_science::category_slug(category);
    let cat_tbl = subtypes
        .and_then(|s| s.get(cat_key).or_else(|| s.get("thruster")));
    let def_sub = cat_tbl
        .and_then(|t| t.get("default_subtype"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let req_sub = cat_tbl
        .and_then(|t| t.get("aliases"))
        .and_then(|a| a.get(subtype))
        .and_then(Value::as_str)
        .unwrap_or(if subtype.is_empty() { def_sub } else { subtype });
    let entry = cat_tbl
        .and_then(|t| t.get("entries"))
        .and_then(|e| e.get(req_sub).or_else(|| e.get(def_sub)));

    let proc = procs
        .and_then(|p| p.get(process_id).or_else(|| p.get("proc_standard")));

    let min_inten = val_i64(cfg, "law_yield_min_inten_bp", 1_800);
    let inten = clamp_i64(i64::from(intensity_bp), min_inten, 10_000);
    let tune = clamp_i64(i64::from(tuning_bp), 0, 10_000);
    let mat_fam_slug = corp_science::material_slug(material_family);

    let fitted_pred_opt = science.domain_states.get(cosmic_dom).and_then(|ds| {
        if ds.fitted.n_ok_observations > 0 {
            let fit_cfg = sc_v2_data::ops::fitting::FittingConfig::from_bundle(data, Some(luts));
            let p = ds.fitted.predict_point_with_cfg(
                &ds.pool,
                i64::from(intensity_bp.clamp(1_800, 10_000)),
                i64::from(tuning_bp.min(10_000)),
                10_000,
                material_family.index() as u8,
                0,
                0,
                &fit_cfg,
            );
            Some(p.y_bp)
        } else {
            None
        }
    });

    let yield_min = val_i64(cfg, "law_yield_min_bp", 4_000);
    let yield_max = val_i64(cfg, "law_yield_max_bp", 16_000);
    let yield_bp = if let Some(fy) = fitted_pred_opt {
        clamp_i64(fy, yield_min, yield_max)
    } else {
        let sweet = if let Some(bs) = best_sample_opt {
            clamp_i64(
                i64::from(bs),
                val_i64(cfg, "sweet_spot_min_bp", 2_000),
                val_i64(cfg, "sweet_spot_max_bp", 8_500),
            )
        } else {
            let raw = val_i64(cfg, "sweet_spot_prior_base_bp", 4_200)
                + (law_dom.index() as i64) * val_i64(cfg, "sweet_spot_prior_step_bp", 450);
            clamp_i64(
                raw,
                val_i64(cfg, "sweet_spot_prior_min_bp", 3_500),
                val_i64(cfg, "sweet_spot_max_bp", 8_500),
            )
        };
        let eff_floor = val_i64(cfg, "law_yield_eff_floor_bp", 2_000);
        let eff_inten = inten.max(eff_floor);
        let base_gain = val_i64(cfg, "law_yield_base_gain_bp", 8_000)
            + ((eff_inten - eff_floor) * val_i64(cfg, "law_yield_linear_pct", 40)) / 100
            + isqrt_i64(eff_inten) * val_i64(cfg, "law_yield_sqrt_mult", 18);
        let scaled_gain = mul_div_round(
            base_gain,
            val_i64(cfg, "law_yield_slope_bp", 10_000),
            10_000,
        );
        let diff = (tune - sweet).abs();
        let res_peak = val_i64(cfg, "law_yield_res_peak_bp", 10_000);
        let res_raw = res_peak
            - ((diff * diff) / val_i64(cfg, "law_yield_res_quad_div", 8_000).max(1))
            - (diff / val_i64(cfg, "law_yield_res_lin_div", 10).max(1));
        let res_mult_bp = clamp_i64(
            res_raw,
            val_i64(cfg, "law_yield_res_min_bp", 5_500),
            res_peak,
        );
        let over_knee = (inten - val_i64(cfg, "law_yield_knee_bp", 7_500)).max(0);
        let knee_turb_bp = if over_knee > 0 {
            val_i64(cfg, "law_yield_turb_max_bp", 2_500).min(
                (over_knee * (diff + val_i64(cfg, "law_yield_turb_offset_bp", 400)))
                    / val_i64(cfg, "law_yield_turb_div", 3_000).max(1),
            )
        } else {
            0
        };
        let raw_yield = mul_div_round(scaled_gain, res_mult_bp, 10_000) - knee_turb_bp;
        clamp_i64(raw_yield, yield_min, yield_max)
    };

    let mat_char = clamp_i64(i64::from(mat_char_bp), 0, 10_000);
    let law_fit = clamp_i64(i64::from(law_fit_bp), 0, 10_000);
    let safe_base = val_i64(cfg, "safe_intensity_base_bp", 4_500)
        + (mat_char * val_i64(cfg, "safe_intensity_char_pct", 35)) / 100
        + val_i64(proc, "safe_intensity_bonus_bp", 0);
    let safe_ceil = clamp_i64(
        safe_base,
        val_i64(cfg, "safe_intensity_min_bp", 3_500),
        val_i64(cfg, "safe_intensity_max_bp", 9_200),
    );
    let over_stress = (inten - safe_ceil).max(0);

    let fam_mass_pct = if mat_fam_slug == "nanocomposite" {
        val_i64(cfg, "nanocomposite_mass_bonus_pct", 18)
    } else {
        val_i64(cfg, "other_material_mass_bonus_pct", 8)
    };
    let fam_mass_bonus = (mat_char * fam_mass_pct) / 100;
    let eff_mass_bp = val_i64(cfg, "min_eff_mass_bp", 6_500)
        .max(val_i64(proc, "mass_bp", 10_000) - fam_mass_bonus);
    let scale_val = |base: i64, bp: i64| -> i64 { mul_div_round(base, bp, 10_000) };
    let eff_perf_bp = clamp_i64(
        scale_val(yield_bp, val_i64(proc, "perf_bp", 10_000)),
        val_i64(cfg, "min_eff_perf_bp", 5_000),
        val_i64(cfg, "max_eff_perf_bp", 16_500),
    );

    let stress_heat_mult_bp = 10_000
        + (over_stress * val_i64(cfg, "stress_heat_num", 3))
            / val_i64(cfg, "stress_heat_den", 2).max(1);
    let base_heat_term = val_i64(cfg, "prior_heat_base_bp", 8_500)
        + (inten * val_i64(cfg, "prior_heat_inten_pct", 25)) / 100;
    let eff_heat_bp = scale_val(
        scale_val(base_heat_term, val_i64(proc, "heat_bp", 10_000)),
        stress_heat_mult_bp,
    );

    let base_rel = val_i64(cfg, "base_rel_const_bp", 7_600)
        + (mat_char * val_i64(cfg, "base_rel_mat_pct", 12)) / 100
        + (law_fit * val_i64(cfg, "base_rel_law_pct", 12)) / 100
        + val_i64(proc, "rel_delta_bp", 0);
    let stress_rel_pen = (over_stress * val_i64(cfg, "stress_rel_pen_num", 2))
        / val_i64(cfg, "stress_rel_pen_den", 3).max(1);
    let mut reliability_bp = clamp_i64(
        base_rel - stress_rel_pen,
        val_i64(cfg, "min_component_rel_bp", 4_500),
        val_i64(cfg, "max_component_rel_bp", 9_850),
    );
    if let Some(sub_rel) = entry.and_then(|e| e.get("reliability_sub_bp")).and_then(Value::as_i64) {
        reliability_bp = (reliability_bp - sub_rel).max(0);
    }

    let opt_scaled = |field: &str, perf_bp: i64| -> i64 {
        entry
            .and_then(|e| e.get(field))
            .and_then(Value::as_i64)
            .map(|v| scale_val(v, perf_bp))
            .unwrap_or(0)
    };
    let eval_scaled_field = |scaled_key: &str, flat_key: Option<&str>| -> i64 {
        if let Some(sc) = entry.and_then(|e| e.get(scaled_key)).filter(|v| v.is_object()) {
            let b = sc.get("base").and_then(Value::as_i64).unwrap_or(0);
            let lo = sc.get("min").and_then(Value::as_i64).unwrap_or(0);
            let hi = sc.get("max").and_then(Value::as_i64).unwrap_or(10_000);
            clamp_i64(scale_val(b, eff_perf_bp), lo, hi)
        } else if let Some(fk) = flat_key {
            val_i64(entry, fk, 0)
        } else {
            0
        }
    };

    let mass_milli = scale_val(val_i64(entry, "mass_milli", 10_000), eff_mass_bp);
    let thrust_milli = opt_scaled("thrust_milli", eff_perf_bp);
    let isp_milli = opt_scaled("isp_milli", eff_perf_bp);
    let power_gen_milli = opt_scaled("power_gen_milli", eff_perf_bp);
    let mut power_draw_milli = val_i64(entry, "power_draw_milli", 0);
    let pdiv = val_i64(entry, "power_draw_inten_div", 0);
    if pdiv > 0 {
        let pd_bp = val_i64(entry, "power_draw_inten_base_bp", 8_500) + (inten / pdiv);
        power_draw_milli = scale_val(power_draw_milli, pd_bp);
    }
    let heat_gen_milli = opt_scaled("heat_gen_milli", eff_heat_bp);
    let heat_diss_milli = opt_scaled("heat_diss_milli", eff_perf_bp);
    let armor_milli = opt_scaled("armor_milli", eff_perf_bp);
    let hp_bonus_milli = opt_scaled("hp_bonus_milli", eff_perf_bp);
    let struct_cap_bonus_milli = opt_scaled("struct_cap_bonus_milli", eff_perf_bp);
    let firepower_milli = opt_scaled("firepower_milli", eff_perf_bp);
    let penetration_milli = opt_scaled("penetration_milli", eff_perf_bp);
    let pd_intercept_milli = opt_scaled("pd_intercept_milli", eff_perf_bp);
    let fuel_cap_milli = opt_scaled("fuel_cap_milli", eff_perf_bp);
    let cargo_cap_milli = if entry.and_then(|e| e.get("cargo_cap_milli")).is_some() {
        opt_scaled("cargo_cap_milli", eff_perf_bp)
    } else {
        val_i64(entry, "cargo_cap_fixed_milli", 0)
    };

    let kinetic_resist_bp = eval_scaled_field("kinetic_resist_scaled", Some("kinetic_resist_bp"));
    let thermal_resist_bp = eval_scaled_field("thermal_resist_scaled", Some("thermal_resist_bp"));
    let evasion_bp = eval_scaled_field("evasion_scaled", Some("evasion_bp"));
    let accuracy_bonus_bp = eval_scaled_field("accuracy_scaled", Some("accuracy_bonus_bp"));
    let crew_reduction_bp = eval_scaled_field("crew_reduction_scaled", Some("crew_reduction_bp"));
    let ew_power_bp = eval_scaled_field("ew_power_scaled", Some("ew_power_bp"));
    let ew_resist_bp = val_i64(entry, "ew_resist_bp", 0);
    let screen_bonus_bp = val_i64(entry, "screen_bonus_bp", 0);
    let burst_capacity_bp = val_i64(entry, "burst_capacity_bp", 0);
    let supply_save_bp = eval_scaled_field("supply_save_scaled", None);
    let damage_control_bp = eval_scaled_field("damage_control_scaled", None);
    let fleet_cmd_bp = eval_scaled_field("fleet_cmd_scaled", None);
    let mining_yield_bp = eval_scaled_field("mining_yield_scaled", None);
    let colony_speed_bp = eval_scaled_field("colony_speed_scaled", None);

    let min_bom = val_i64(cfg, "min_unit_bom_milli", 100);
    let proc_bom_bp = val_i64(proc, "bom_bp", 10_000);
    let mut bom = BTreeMap::new();
    if let Some(bom_obj) = entry.and_then(|e| e.get("bom_milli")).and_then(Value::as_object) {
        for (res, base_v) in bom_obj {
            if let Some(base_m) = base_v.as_i64() {
                let q = min_bom.max(scale_val(base_m, proc_bom_bp));
                if q > 0 {
                    *bom.entry(res.clone()).or_insert(Milli::ZERO) += Milli(q);
                }
            }
        }
    }
    if mat_fam_slug == "superconductor" {
        if let Some(extra_m) = entry
            .and_then(|e| e.get("superconductor_extra_bom_milli"))
            .and_then(Value::as_i64)
        {
            let extra_q = min_bom.max(scale_val(extra_m, proc_bom_bp));
            if extra_q > 0 {
                *bom.entry("superconductors".to_string()).or_insert(Milli::ZERO) += Milli(extra_q);
            }
        }
    }

    let unit_labor_hours = val_i64(cfg, "min_unit_labor_hours", 1)
        .max(scale_val(val_i64(entry, "base_labor", 12), val_i64(proc, "labor_bp", 10_000)));
    let mass_bonus_bp = clamp_i64(
        10_000 - eff_mass_bp,
        val_i64(cfg, "inno_mass_bonus_min_bp", -2_000),
        val_i64(cfg, "inno_mass_bonus_max_bp", 2_500),
    );
    let rel_bonus_bp = clamp_i64(
        reliability_bp - val_i64(cfg, "inno_rel_ref_bp", 8_500),
        val_i64(cfg, "inno_rel_bonus_min_bp", -2_000),
        val_i64(cfg, "inno_rel_bonus_max_bp", 1_500),
    );
    let innovation_score_bp = clamp_i64(
        eff_perf_bp + (mass_bonus_bp / 2) + (rel_bonus_bp / 2),
        val_i64(cfg, "min_innovation_score_bp", 6_000),
        val_i64(cfg, "max_innovation_score_bp", 16_500),
    );

    crate::v2::types::ComponentSpecsV2 {
        mass_milli,
        thrust_milli,
        isp_milli,
        power_gen_milli,
        power_draw_milli,
        heat_gen_milli,
        heat_diss_milli,
        armor_milli,
        hp_bonus_milli,
        struct_cap_bonus_milli,
        firepower_milli,
        penetration_milli,
        screen_bonus_bp: screen_bonus_bp.max(0) as u32,
        accuracy_bonus_bp: accuracy_bonus_bp as i32,
        crew_reduction_bp: crew_reduction_bp.max(0) as u32,
        fuel_cap_milli,
        cargo_cap_milli,
        mining_yield_bp: mining_yield_bp.max(0) as u32,
        colony_speed_bp: colony_speed_bp.max(0) as u32,
        reliability_bp: reliability_bp.max(0) as u32,
        innovation_score_bp: innovation_score_bp.max(0) as u32,
        unit_labor_hours: unit_labor_hours.max(1) as u32,
        unit_bom: bom,
        kinetic_resist_bp: kinetic_resist_bp.max(0) as u32,
        thermal_resist_bp: thermal_resist_bp.max(0) as u32,
        evasion_bp: evasion_bp as i32,
        ew_power_bp: ew_power_bp.max(0) as u32,
        ew_resist_bp: ew_resist_bp as i32,
        damage_control_bp: damage_control_bp.max(0) as u32,
        fleet_cmd_bp: fleet_cmd_bp.max(0) as u32,
        supply_save_bp: supply_save_bp.max(0) as u32,
        burst_capacity_bp: burst_capacity_bp.max(0) as u32,
        pd_intercept_milli,
    }
}

#[allow(clippy::too_many_arguments)]
fn compute_probe_observed_fom_baked(
    data: &CompiledV2Data,
    luts: &sc_v2_data::ops::lut::BakedLutBank,
    thresholds: &[i64; 5],
    measured_y_bp: i64,
    measured_instability_bp: i64,
    measured_heat_bp: i64,
    failure_code: u8,
    cur_fom_bp: i64,
    cur_own_gen: u8,
    gen_cap_bp: i64,
    spec_cap_bp: i64,
    is_active: bool,
    active_count: usize,
    achievable_ceiling_bp: i64,
) -> (u32, i64, bool, bool, u8) {
    use sc_v2_data::ops::math::mul_div_round;

    let pc = luts.rule_at("/science_daily/probe_cosmos_fom");
    let instab = measured_instability_bp.clamp(0, 10_000);
    let instab_knee = val_i64(pc, "instab_knee_bp", 1_800);
    let instab_pen = if instab <= instab_knee {
        instab / val_i64(pc, "instab_low_div", 12).max(1)
    } else {
        val_i64(pc, "instab_knee_pen_bp", 150)
            + (instab - instab_knee) / val_i64(pc, "instab_high_div", 2).max(1)
    };
    let heat_hi = val_i64(pc, "heat_high_ref_bp", 12_500);
    let heat_lo = val_i64(pc, "heat_low_ref_bp", 9_500);
    let heat_pen = if measured_heat_bp > heat_hi {
        (measured_heat_bp - heat_hi) / val_i64(pc, "heat_high_div", 5).max(1)
    } else if measured_heat_bp < heat_lo {
        -((heat_lo - measured_heat_bp) / val_i64(pc, "heat_low_div", 10).max(1))
    } else {
        0
    };
    let eff = measured_y_bp - instab_pen - heat_pen;
    let discovered_fom_bp = if eff <= 10_000 {
        eff.clamp(val_i64(pc, "fom_floor_bp", 7_000), 10_000)
    } else {
        let excess = eff - 10_000;
        let raw_fom = 10_000
            + mul_div_round(
                excess,
                val_i64(pc, "excess_num", 92),
                val_i64(pc, "excess_den", 100).max(1),
            );
        let knee = val_i64(pc, "sat_knee_bp", 12_800);
        let headroom = val_i64(pc, "sat_headroom_bp", 650).max(1);
        if raw_fom <= knee {
            raw_fom
        } else {
            let ov = raw_fom - knee;
            let sat = knee + mul_div_round(ov, headroom, ov + headroom);
            sat.clamp(10_000, val_i64(pc, "fom_cap_bp", 13_450))
        }
    };

    let samples_add = if failure_code == 0 { 2u32 } else { 1u32 };
    let mut next_fom = cur_fom_bp;
    let mut fom_improved = false;
    let mut promoted = false;
    let mut new_gen = cur_own_gen;
    let max_gen = luts
        .rule_i64("/science_daily/max_tech_gen", param(data, "max_tech_gen"))
        .clamp(1, 16) as u8;

    if failure_code == 0 && discovered_fom_bp > cur_fom_bp {
        let focus_ceiling = if is_active && active_count <= 2 {
            spec_cap_bp
        } else if is_active {
            gen_cap_bp.max(achievable_ceiling_bp)
        } else {
            gen_cap_bp
        };
        let target_fom = spec_cap_bp.min(discovered_fom_bp.min(focus_ceiling));
        if target_fom > cur_fom_bp {
            let min_step = luts.rule_i64(
                "/science_daily/probe_fom_min_step_bp",
                param(data, "probe_fom_min_step_bp"),
            );
            let step_pct = luts.rule_i64(
                "/science_daily/probe_fom_step_pct",
                param(data, "probe_fom_step_pct"),
            );
            let delta = min_step.max(((target_fom - cur_fom_bp) * step_pct) / 100);
            next_fom = target_fom.min(cur_fom_bp + delta);
            fom_improved = true;
            let cand_gen = classify_gen_from_fom_bp(next_fom, thresholds).min(max_gen);
            if cand_gen > cur_own_gen {
                new_gen = cand_gen;
                promoted = true;
            }
        }
    }

    (samples_add, next_fom, fom_improved, promoted, new_gen)
}

/// Synchronizes a Corp's effective physical subsystem mastery (own R&D + bench-certified route +
/// vendor licenses + 100% vendor ownership + public pool) into `corp.unlocked_tags`,
/// `corp.science.materials`, and route-specific certified `ComponentDesignV2` SKUs so LEGO
/// Macro-Block shipbuilding and the 7 Component Workshops directly install real researched parts!
pub fn sync_corp_frontier_unlocks(world: &mut WorldV2, corp_id: &str) {
    sync_corp_frontier_unlocks_ex(
        world,
        corp_id,
        crate::v2::policy_host::is_in_daily_sim_phase(),
    );
}

fn sync_corp_frontier_unlocks_ex(world: &mut WorldV2, corp_id: &str, force_baked: bool) {
    let thresholds = resolve_world_rd_gen_thresholds_bp(world);
    let data = world.data_arc();
    let luts = world
        .runtime_luts
        .clone()
        .expect("WorldV2.runtime_luts must be bound");
    let now_day = world.clock.day;
    let world_law_epoch = world.law_epoch;
    let eco = &world.contracts.patent_ecosystem;
    if let Some(corp) = world.corps.get_mut(corp_id) {
        sync_single_corp_frontier_unlocks_in_place(
            corp,
            corp_id,
            eco,
            &data,
            &luts,
            &thresholds,
            now_day,
            world_law_epoch,
            force_baked,
        );
    }
}

fn sync_corp_frontier_unlocks_batch(
    world: &mut WorldV2,
    target_corps: &BTreeSet<String>,
    force_baked: bool,
) {
    if target_corps.is_empty() {
        return;
    }
    if target_corps.len() == 1 {
        if let Some(cid) = target_corps.iter().next() {
            sync_corp_frontier_unlocks_ex(world, cid, force_baked);
        }
        return;
    }
    let thresholds = resolve_world_rd_gen_thresholds_bp(world);
    let data = world.data_arc();
    let luts = world
        .runtime_luts
        .clone()
        .expect("WorldV2.runtime_luts must be bound");
    let now_day = world.clock.day;
    let world_law_epoch = world.law_epoch;
    let eco = &world.contracts.patent_ecosystem;
    let corps = &mut world.corps;
    let mut target_entries: Vec<(&str, &mut crate::v2::types::CorpState)> = corps
        .iter_mut()
        .filter(|(cid, _)| target_corps.contains(cid.as_str()))
        .map(|(cid, corp)| (cid.as_str(), corp))
        .collect();
    crate::v2::daily_pool::daily_par_for_each_mut(&mut target_entries, |(cid, corp)| {
        sync_single_corp_frontier_unlocks_in_place(
            *corp,
            *cid,
            eco,
            &data,
            &luts,
            &thresholds,
            now_day,
            world_law_epoch,
            force_baked,
        );
    });
}

#[allow(clippy::too_many_arguments)]
fn sync_single_corp_frontier_unlocks_in_place(
    corp: &mut crate::v2::types::CorpState,
    corp_id: &str,
    eco: &PatentEcosystemBook,
    data: &Arc<CompiledV2Data>,
    luts: &sc_v2_data::ops::lut::BakedLutBank,
    thresholds: &[i64; 5],
    now_day: u64,
    world_law_epoch: u32,
    force_baked: bool,
) {
    let proven_orders = param(data, "vendor_proven_min_orders") as u64;
    let eff_profiles: Vec<(TechFrontier, u8, i64, String, String, u32, bool)> = TechFrontier::ALL
        .into_iter()
        .map(|f| {
            let (g, fom, rid, rzh) = eco.profile_with_data(data, corp_id, f, thresholds);
            let own_empirical_samples = eco
                .corp_rd_plans
                .get(corp_id)
                .and_then(|p| p.frontiers.get(&f))
                .map(|fp| fp.empirical_samples)
                .unwrap_or(0);
            let pub_gen = eco.public_pool_gen.get(&f).copied().unwrap_or(1);
            let from_public_pool = g >= 2 && pub_gen >= g;
            let from_licensed_vendor = g >= 2
                && eco.corp_vendor_licenses.iter().any(|lic| {
                    lic.corp_id == corp_id
                        && lic.active
                        && lic.remaining_hulls.map_or(true, |r| r > 0)
                        && lic.frontiers.contains(&f)
                        && eco.vendors.get(&lic.vendor_id).is_some_and(|v| {
                            let vfom = v.figure_of_merit_bp.max(baseline_with_data(
                                data,
                                lic.licensed_gen.max(v.tech_gen),
                                thresholds,
                            ));
                            let l_gen =
                                classify_gen_from_fom_bp(vfom, thresholds).max(lic.licensed_gen);
                            l_gen >= g && v.cumulative_civilian_orders >= proven_orders
                        })
                });
            let from_owned_vendor = g >= 2
                && eco.vendors.values().any(|v| {
                    v.is_full_buyout()
                        && v.equity_holder_corp.as_deref() == Some(corp_id)
                        && v.serves_frontier(f)
                        && {
                            let vfom = v.figure_of_merit_bp.max(baseline_with_data(
                                data,
                                v.tech_gen,
                                thresholds,
                            ));
                            let vgen = classify_gen_from_fom_bp(vfom, thresholds).max(v.tech_gen);
                            vgen >= g && v.cumulative_civilian_orders >= proven_orders
                        }
                });
            let vendor_or_public_proven =
                from_public_pool || from_licensed_vendor || from_owned_vendor;
            (
                f,
                g,
                fom,
                rid,
                rzh,
                own_empirical_samples,
                vendor_or_public_proven,
            )
        })
        .collect();

    for (
        frontier,
        gen,
        fom_bp,
        route_id,
        route_zh,
        own_empirical_samples,
        vendor_or_public_proven,
    ) in eff_profiles
    {
        let Some(profile) = (if force_baked {
            synthesize_frontier_unlock_profile_baked(
                data,
                luts,
                thresholds,
                frontier.slug(),
                gen,
                fom_bp,
                own_empirical_samples,
                vendor_or_public_proven,
            )
        } else {
            synthesize_frontier_unlock_profile_lua_cached(
                data,
                thresholds,
                frontier,
                gen,
                fom_bp,
                own_empirical_samples,
                vendor_or_public_proven,
            )
        }) else {
            continue;
        };
        corp.unlocked_tags.extend(profile.tags);
        for (family, floor) in [
            (
                MaterialFamily::Nanocomposite,
                profile.nanocomposite_min_char_bp,
            ),
            (
                MaterialFamily::MetamaterialArmor,
                profile.metamaterial_min_char_bp,
            ),
            (
                MaterialFamily::Superconductor,
                profile.superconductor_min_char_bp,
            ),
            (MaterialFamily::Superalloy, profile.superalloy_min_char_bp),
        ] {
            if floor > 0 {
                if let Some(mat) = corp.science.materials.get_mut(&family) {
                    mat.characterization_bp = mat.characterization_bp.max(floor);
                    mat.grade_unlocked = mat.grade_unlocked.max(gen);
                }
            }
        }
        if let Some(law) = corp
            .science
            .physics_laws
            .get_mut(&PhysicsDomain::Magnetoplasma)
        {
            law.fit_precision_bp = law.fit_precision_bp.max(profile.magnetoplasma_min_fit_bp);
        }
        let (canon_rid, _, cat, sub, mat_fam, proc_id) = frontier.route_with_data(data, &route_id);
        let comp_id = format!("comp_frontier_{}_gen{}", frontier.slug(), gen);
        let inten = profile.sku_intensity_bp;
        let tune = profile.sku_tuning_bp;
        let clamped_fom = profile.clamped_fom_bp;
        let target_mature = profile.target_mature_rel_bp;
        let init_teething = profile.init_teething_rel_bp;
        let matured_rel = {
            let tel = corp
                .science
                .reliability_telemetry
                .entry(comp_id.clone())
                .or_insert_with(|| ComponentReliabilityTelemetry {
                    initial_teething_rel_bp: init_teething,
                    target_mature_rel_bp: target_mature,
                    current_matured_rel_bp: init_teething,
                    ..ComponentReliabilityTelemetry::default()
                });
            tel.initial_teething_rel_bp = init_teething;
            tel.target_mature_rel_bp = tel.target_mature_rel_bp.max(target_mature);
            tel.fleet_operating_part_months = tel
                .fleet_operating_part_months
                .max(profile.min_operating_part_months);
            let m = compute_duane_matured_reliability_bp_with_bundle(
                data,
                luts,
                tel.initial_teething_rel_bp,
                tel.target_mature_rel_bp,
                tel.bench_test_cycles,
                tel.sea_trial_cycles,
                tel.combat_stress_cycles,
                tel.fleet_operating_part_months,
            );
            tel.current_matured_rel_bp = m;
            m
        };

        let rev_thresh = param(data, "revision_threshold_bp") as u32;
        let (
            next_rev,
            needs_upsert,
            prev_tests_run,
            prev_patent_id,
            prev_built_units,
            prev_created_day,
        ) = if let Some(c) = corp.science.components.get(&comp_id) {
            let prev_rel = c.predicted_specs.reliability_bp;
            let changed = c.subtype != sub
                || c.predicted_specs
                    .innovation_score_bp
                    .saturating_add(rev_thresh)
                    < clamped_fom
                || matured_rel > prev_rel.saturating_add(rev_thresh);
            let rev = if changed {
                c.revision.saturating_add(1)
            } else {
                c.revision
            };
            (
                rev,
                changed,
                c.tests_run,
                c.patent_id.clone(),
                c.built_units,
                c.created_day,
            )
        } else {
            (1, true, 1, None, 0, now_day)
        };
        if needs_upsert {
            let mut specs = if force_baked {
                evaluate_component_specs_baked(
                    data,
                    luts,
                    &corp.science,
                    cat,
                    sub,
                    mat_fam,
                    proc_id,
                    inten,
                    tune,
                )
            } else {
                corp_science::evaluate_component_specs_with_outcome_and_bundle(
                    data,
                    Some(luts),
                    &corp.science,
                    cat,
                    sub,
                    mat_fam,
                    proc_id,
                    inten,
                    tune,
                    None,
                )
            };
            specs.innovation_score_bp = clamped_fom;
            specs.reliability_bp = matured_rel;
            let cname = format!(
                "{}·{} (Gen.{})",
                frontier.label_with_data(data),
                route_zh,
                gen
            );
            let rev_key = format!("{comp_id}@r{next_rev}");
            corp.science.certified_snapshots.insert(
                rev_key.clone(),
                CertifiedComponentSnapshotV2 {
                    revision_key: rev_key,
                    component_id: comp_id.clone(),
                    name: cname.clone(),
                    category: cat,
                    subtype: sub.to_string(),
                    material_family: mat_fam,
                    process_id: proc_id.to_string(),
                    revision: next_rev,
                    intensity_bp: inten,
                    tuning_bp: tune,
                    certified_day: now_day,
                    specs: specs.clone(),
                    spec_revision: next_rev as u32,
                    law_epoch: world_law_epoch,
                },
            );
            corp.science.components.insert(
                comp_id.clone(),
                ComponentDesignV2 {
                    id: comp_id,
                    name: cname,
                    category: cat,
                    subtype: sub.to_string(),
                    material_family: mat_fam,
                    process_id: proc_id.to_string(),
                    intensity_bp: inten,
                    tuning_bp: tune,
                    is_baseline_gen0: false,
                    stage: ComponentDevStage::Certified,
                    revision: next_rev,
                    tests_run: prev_tests_run,
                    empirical_fit_bp: 10_000,
                    predicted_specs: specs.clone(),
                    measured_specs: Some(specs),
                    last_report: None,
                    patent_id: prev_patent_id,
                    built_units: prev_built_units,
                    created_day: prev_created_day,
                },
            );
        }
        let _ = canon_rid;
    }
}

/// Feed Test-Stand empirical measurements (`RunBenchTest` completion) directly into the unified
/// 6-domain R&D system: adds empirical samples, locks in the player/Corp's chosen technical route,
/// and promotes technological generation immediately if measured physical specs cross a metric threshold!
pub fn on_component_bench_test_measured(
    world: &mut WorldV2,
    corp_id: &str,
    category: ComponentCategory,
    subtype: &str,
    measured_specs: &crate::v2::types::ComponentSpecsV2,
    certified: bool,
) -> Vec<String> {
    ensure_patent_ecosystem_initialized(world);
    let mut notes = Vec::new();
    let frontier = TechFrontier::from_component_category(category);
    let thresholds = resolve_world_rd_gen_thresholds_bp(world);
    let spec_cap = world.rules_cfg.rd_specialist_ceiling_bp;
    let data = world.data_arc();
    let luts = world.luts();
    let max_gen = param(&data, "max_tech_gen").clamp(1, 16) as u8;
    let force_baked = crate::v2::policy_host::is_in_daily_sim_phase();
    let measured_fom = if force_baked {
        compute_component_physical_fom_bp_baked(&data, luts, measured_specs, category)
    } else {
        corp_science::compute_component_physical_fom_bp_with_data(&data, measured_specs, category)
    }
    .min(spec_cap);
    let (canon_rid, canon_rzh, _, _, _, _) = frontier.route_with_data(&data, subtype);

    let mut promoted_to: Option<(u8, i64, String)> = None;
    if let Some(plan) = world
        .contracts
        .patent_ecosystem
        .corp_rd_plans
        .get_mut(corp_id)
    {
        let fp = plan
            .frontiers
            .entry(frontier)
            .or_insert_with(|| CorpFrontierProgress::for_corp(frontier, &data, corp_id));
        fp.empirical_samples = fp.empirical_samples.saturating_add(param(
            &data,
            if certified {
                "bench_certified_samples"
            } else {
                "bench_uncertified_samples"
            },
        ) as u32);
        if certified {
            fp.route_id = canon_rid.to_string();
            fp.route_zh = canon_rzh.to_string();
            if measured_fom > fp.figure_of_merit_bp {
                fp.figure_of_merit_bp = measured_fom;
            }
            let new_gen =
                classify_gen_from_fom_bp(fp.figure_of_merit_bp, &thresholds).min(max_gen);
            if new_gen > fp.own_gen {
                fp.own_gen = new_gen;
                fp.mil_spec_gen = new_gen;
                promoted_to = Some((new_gen, fp.figure_of_merit_bp, fp.route_zh.clone()));
            }
        }
    }

    if let Some((new_gen, fom, rzh)) = promoted_to {
        let corp_ids_all: Vec<String> = world.corps.keys().cloned().collect();
        let lag = param(&data, "public_pool_gen_lag") as u8;
        {
            let book = &mut world.contracts.patent_ecosystem;
            for f_iter in TechFrontier::ALL {
                let max_vendor = book
                    .vendors
                    .values()
                    .filter(|v| v.serves_frontier(f_iter))
                    .map(|v| v.tech_gen)
                    .max()
                    .unwrap_or(1);
                let max_corp = book
                    .corp_rd_plans
                    .values()
                    .filter_map(|p| p.frontiers.get(&f_iter))
                    .map(|f| f.own_gen)
                    .max()
                    .unwrap_or(1);
                let max_listing = book
                    .listings
                    .values()
                    .filter(|l| l.frontier == f_iter)
                    .map(|l| l.tech_gen)
                    .max()
                    .unwrap_or(1);
                let gal_gen = max_vendor.max(max_corp).max(max_listing).max(1);
                let pub_gen = gal_gen.saturating_sub(lag).max(1);
                book.galactic_frontier_gen.insert(f_iter, gal_gen);
                book.public_pool_gen.insert(f_iter, pub_gen);
            }
            for listing in book.listings.values_mut() {
                let pub_gen = book
                    .public_pool_gen
                    .get(&listing.frontier)
                    .copied()
                    .unwrap_or(1);
                if listing.tech_gen <= pub_gen && !listing.in_public_pool {
                    listing.in_public_pool = true;
                    listing.active = false;
                }
            }
        }
        for cid_iter in corp_ids_all {
            sync_corp_frontier_unlocks_ex(world, &cid_iter, force_baked);
        }
        notes.push(format!(
            "工程指标达标定代：「{}」经台架实测（{} · 物理品质因数 {}.{:02}x）跨过客观代际标尺线，正式定代为 Gen.{}！",
            frontier.label_with_data(&data),
            rzh,
            fom / 10_000,
            (fom % 10_000) / 100,
            new_gen
        ));
    } else if certified {
        sync_corp_frontier_unlocks_ex(world, corp_id, force_baked);
    }
    notes
}

/// Feed a paid empirical `ScheduleScienceProbe` measurement (`ObservationOutcome` from transient `TruthHost`)
/// into the unified 6-domain R&D system: adds empirical samples and advances frontier Figure-of-Merit
/// toward the empirically discovered physical peak (bounded by organizational focus ceiling).
pub fn on_science_probe_observed(
    world: &mut WorldV2,
    corp_id: &str,
    domain_id: &str,
    measured_y_bp: i64,
    measured_heat_bp: i64,
    measured_instability_bp: i64,
    failure_code: u8,
) -> Vec<String> {
    ensure_patent_ecosystem_initialized(world);
    let Some(frontier) = crate::v2::corp_science::frontier_for_cosmic_domain(domain_id) else {
        return Vec::new();
    };
    let thresholds = resolve_world_rd_gen_thresholds_bp(world);
    let gen_cap = world.rules_cfg.rd_generalist_ceiling_bp;
    let spec_cap = world.rules_cfg.rd_specialist_ceiling_bp;
    let data = world.data_arc();
    let luts = world
        .runtime_luts
        .clone()
        .expect("WorldV2.runtime_luts must be bound");
    let mut notes = Vec::new();
    let mut promoted_to: Option<(u8, i64)> = None;
    let mut fom_improved = false;
    if let Some(plan) = world
        .contracts
        .patent_ecosystem
        .corp_rd_plans
        .get_mut(corp_id)
    {
        let active_cnt = plan.active_frontiers.len();
        let is_active = plan.active_frontiers.contains(&frontier);
        let fp = plan
            .frontiers
            .entry(frontier)
            .or_insert_with(|| CorpFrontierProgress::for_corp(frontier, &data, corp_id));
        let (samples_add, next_fom, improved, promoted, new_gen) =
            if crate::v2::policy_host::is_in_daily_sim_phase() {
                compute_probe_observed_fom_baked(
                    &data,
                    &luts,
                    &thresholds,
                    measured_y_bp,
                    measured_instability_bp,
                    measured_heat_bp,
                    failure_code,
                    fp.figure_of_merit_bp,
                    fp.own_gen,
                    gen_cap,
                    spec_cap,
                    is_active,
                    active_cnt,
                    fp.achievable_ceiling_bp,
                )
            } else {
                let out = rule(
                    &data,
                    "compute_probe_observed_fom_bp",
                    json!({
                        "thresholds": thresholds,
                        "measured_y_bp": measured_y_bp,
                        "measured_instability_bp": measured_instability_bp,
                        "measured_heat_bp": measured_heat_bp,
                        "failure_code": failure_code,
                        "cur_fom_bp": fp.figure_of_merit_bp,
                        "cur_own_gen": fp.own_gen,
                        "gen_cap_bp": gen_cap,
                        "spec_cap_bp": spec_cap,
                        "is_active": is_active,
                        "active_count": active_cnt,
                        "achievable_ceiling_bp": fp.achievable_ceiling_bp,
                    }),
                );
                (
                    num(&out, "samples_add") as u32,
                    num(&out, "next_fom_bp"),
                    flag(&out, "fom_improved"),
                    flag(&out, "promoted"),
                    num(&out, "new_gen") as u8,
                )
            };
        fp.empirical_samples = fp.empirical_samples.saturating_add(samples_add);
        fp.figure_of_merit_bp = next_fom;
        fom_improved = improved;
        if promoted {
            fp.own_gen = new_gen;
            fp.mil_spec_gen = fp.own_gen;
            promoted_to = Some((fp.own_gen, fp.figure_of_merit_bp));
        }
    }

    if let Some((new_gen, fom)) = promoted_to {
        let _ = recompute_galactic_frontier_and_public_pool(world);
        notes.push(format!(
            "宇宙物理实证突破：「{}」通过付费探针发现高产稳态区（实测 FoM {}.{:02}x），跨过标尺线晋升至 Gen.{}！",
            frontier.label_with_data(&data),
            fom / 10_000,
            (fom % 10_000) / 100,
            new_gen
        ));
    } else if fom_improved {
        sync_corp_frontier_unlocks(world, corp_id);
    }
    notes
}

// ============================= 7. Authoritative Command Handlers =============================

pub fn set_active_rd_frontiers(
    world: &mut WorldV2,
    corp_id: &str,
    frontiers: Vec<String>,
    monthly_budget_per_frontier: Milli,
) -> Result<String, CoreError> {
    ensure_patent_ecosystem_initialized(world);
    if !world.corps.contains_key(corp_id) {
        return Err(CoreError::InvalidAction(format!("找不到企业: {corp_id}")));
    }
    let max_budget_cr = param(world.data(), "max_active_rd_budget_cr");
    if monthly_budget_per_frontier.raw() < 0
        || monthly_budget_per_frontier > Milli::from_int(max_budget_cr)
    {
        return Err(CoreError::InvalidAction(format!(
            "单领域月度科研预算须在 0 ..= {max_budget_cr} 信用币之间"
        )));
    }

    let mut parsed = Vec::new();
    for raw in &frontiers {
        let f = TechFrontier::parse(raw).ok_or_else(|| {
            CoreError::InvalidAction(format!(
                "未知核心工程领域 `{raw}`（可选：KeelGravityMaterials, MagneticTorchPropulsion, ThermalSuperconductors, FireControlSupercomputing, HeavyNavalOrdnance, ClosedLoopBiosphere, SpaceFoldAndComms）"
            ))
        })?;
        if !parsed.contains(&f) {
            parsed.push(f);
        }
    }
    if !parsed.is_empty()
        && monthly_budget_per_frontier
            < Milli::from_int(param(world.data(), "min_active_rd_budget_cr"))
    {
        return Err(CoreError::InvalidAction(
            "启用领域研发时，单领域月经费至少为 20 信用币".into(),
        ));
    }

    let gen_cap = world.rules_cfg.rd_generalist_ceiling_bp;
    let spec_cap = world.rules_cfg.rd_specialist_ceiling_bp;
    let thresholds = resolve_world_rd_gen_thresholds_bp(world);
    let data_arc = world.data_arc();
    let luts_opt = world.runtime_luts.clone();

    let plan = world
        .contracts
        .patent_ecosystem
        .corp_rd_plans
        .entry(corp_id.to_string())
        .or_insert_with(|| CorpFrontierRdPlan::for_corp(&data_arc, corp_id));
    plan.active_frontiers = parsed.clone();
    plan.monthly_budget_per_frontier = monthly_budget_per_frontier;
    plan.domain_budgets.clear();
    for &f in &parsed {
        plan.domain_budgets.insert(f, monthly_budget_per_frontier);
    }
    for f in TechFrontier::ALL {
        let share = plan.focus_share_for_frontier(f);
        let b = plan.budget_for_frontier(f);
        let fp = plan
            .frontiers
            .entry(f)
            .or_insert_with(|| CorpFrontierProgress::for_corp(f, &data_arc, corp_id));
        fp.focus_share_bp = share;
        fp.achievable_ceiling_bp = if b > Milli::ZERO {
            ceiling(
                &data_arc,
                luts_opt.as_deref(),
                share,
                b,
                fp.empirical_samples,
                gen_cap,
                spec_cap,
            )
        } else {
            fp.figure_of_merit_bp.max(10_000)
        };
    }
    let quote = plan.quote_with_data(&data_arc);
    plan.last_month_org_multiplier = quote.org_multiplier;
    plan.last_month_required_cost = quote.total_monthly_required;

    if let Some(corp) = world.corps.get_mut(corp_id) {
        corp.tutorial.science_configured = true;
    }

    if parsed.is_empty() {
        return Ok(format!(
            "已暂停七大工程领域月度研发（高精洁净室维持费 {}/月）",
            fmt_milli(quote.frontier_maintenance_cost)
        ));
    }
    let names: Vec<&str> = parsed
        .iter()
        .map(|f| f.label_with_data(&data_arc))
        .collect();
    let sample_f = parsed[0];
    let focus_pct = (10_000usize / parsed.len().max(1)) / 100;
    let ceil_bp = world.contracts.patent_ecosystem.corp_rd_plans[corp_id].frontiers[&sample_f]
        .achievable_ceiling_bp;
    let ceil_gen = classify_gen_from_fom_bp(ceil_bp, &thresholds);
    Ok(format!(
        "配置研发专注度（{} 项：{} · 单项专注度 ~{}%）· 稳态工程天花板 {}.{:02}x (可达 Gen.{}) · 月度实付科研总预算 {}（0 额外管理罚款）",
        quote.active_count,
        names.join("、"),
        focus_pct,
        ceil_bp / 10_000,
        (ceil_bp % 10_000) / 100,
        ceil_gen,
        fmt_milli(quote.total_monthly_required),
    ))
}

pub fn publish_patent_listing(
    world: &mut WorldV2,
    corp_id: &str,
    frontier_or_patent_id: String,
    license_mode: String,
    upfront_fee: Milli,
    per_hull_royalty: Milli,
) -> Result<String, CoreError> {
    ensure_patent_ecosystem_initialized(world);
    let data = world.data_arc();
    let mode = PatentListingMode::parse(&license_mode).ok_or_else(|| {
        CoreError::InvalidAction(format!(
            "无效专利挂牌模式 `{license_mode}`（可选：per_hull, regional_exclusive, buyout）"
        ))
    })?;
    if upfront_fee.raw() < 0 || per_hull_royalty.raw() < 0 {
        return Err(CoreError::InvalidAction(
            "专利首付许可费与单船版税不得为负数".into(),
        ));
    }
    if upfront_fee.raw() == 0 && per_hull_royalty.raw() == 0 {
        return Err(CoreError::InvalidAction(
            "专利挂牌至少需设定首付许可费或单船计件版税之一".into(),
        ));
    }

    let (frontier, tech_gen, title) = if let Some(f) = TechFrontier::parse(&frontier_or_patent_id) {
        let own_gen = world
            .contracts
            .patent_ecosystem
            .corp_rd_plans
            .get(corp_id)
            .and_then(|p| p.frontiers.get(&f))
            .map(|fp| fp.own_gen)
            .unwrap_or(1);
        if own_gen < 2 {
            return Err(CoreError::InvalidAction(format!(
                "本厂「{}」尚处 Gen.1 基础代，须自研突破至 Gen.2 及以上方可向星际专利交易所挂牌授权",
                f.label_with_data(&data)
            )));
        }
        (
            f,
            own_gen,
            format!("{} Gen.{} 核心专利包", f.label_with_data(&data), own_gen),
        )
    } else {
        let corp = world
            .corps
            .get(corp_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到企业: {corp_id}")))?;
        let pat = corp
            .science
            .patents
            .get(frontier_or_patent_id.trim())
            .ok_or_else(|| {
                CoreError::InvalidAction(format!(
                    "找不到前沿方向或已注册专利 ID: `{frontier_or_patent_id}`"
                ))
            })?;
        let mapped_frontier = if pat.target_kind == "component" {
            corp.science
                .components
                .get(&pat.target_id)
                .map(|c| TechFrontier::from_component_category(c.category))
                .unwrap_or(TechFrontier::KeelGravityMaterials)
        } else if pat.target_id == "proc_cryo_thermal" {
            TechFrontier::ThermalSuperconductors
        } else if pat.target_id == "proc_mil_spec" {
            TechFrontier::HeavyNavalOrdnance
        } else {
            TechFrontier::KeelGravityMaterials
        };
        let derived_gen = if pat.innovation_score_bp
            >= param(world.data(), "patent_derived_gen4_score_bp") as u32
        {
            4
        } else if pat.innovation_score_bp
            >= param(world.data(), "patent_derived_gen3_score_bp") as u32
        {
            3
        } else {
            2
        };
        (mapped_frontier, derived_gen, pat.title.clone())
    };

    let pub_gen = world
        .contracts
        .patent_ecosystem
        .public_pool_gen
        .get(&frontier)
        .copied()
        .unwrap_or(1);
    let gal_gen = world
        .contracts
        .patent_ecosystem
        .galactic_frontier_gen
        .get(&frontier)
        .copied()
        .unwrap_or(1);
    if tech_gen <= pub_gen {
        return Err(CoreError::InvalidAction(format!(
            "反专利敲诈保护：Gen.{} 「{}」已落后银河前沿 (Gen.{}) 两代及以上，属公共参照池技术，不可挂牌收取垄断版税",
            tech_gen,
            frontier.label_with_data(&data),
            gal_gen
        )));
    }

    let max_upfront =
        Milli::from_int((tech_gen as i64) * param(world.data(), "listing_max_upfront_per_gen_cr"));
    let max_royalty =
        Milli::from_int((tech_gen as i64) * param(world.data(), "listing_max_royalty_per_gen_cr"));
    if upfront_fee > max_upfront || per_hull_royalty > max_royalty {
        return Err(CoreError::InvalidAction(format!(
            "挂牌要价超出全银河船厂/部件商承受上限（Gen.{} 合理首付上限 {}，单船版税上限 {}）",
            tech_gen,
            fmt_milli(max_upfront),
            fmt_milli(max_royalty)
        )));
    }

    let effective_royalty = if mode == PatentListingMode::Buyout {
        Milli::ZERO
    } else {
        per_hull_royalty
    };

    // Replace any older active listing by the same corp on the same source/frontier
    for old in world.contracts.patent_ecosystem.listings.values_mut() {
        if old.owner_house_id.is_none()
            && old.owner_corp_id == corp_id
            && old.frontier == frontier
            && old.active
        {
            old.active = false;
        }
    }

    let listing_id = world.contracts.patent_ecosystem.alloc_id("plst");
    let now_day = world.clock.day;
    let corp_disp = world.corps.get(corp_id).map(|c| c.name.clone());
    let mut listing = PublishedPatentListing {
        id: listing_id.clone(),
        owner_corp_id: corp_id.to_string(),
        owner_house_id: None,
        owner_display_name: corp_disp,
        source_id: frontier_or_patent_id.trim().to_string(),
        title: title.clone(),
        frontier,
        tech_gen,
        mode,
        upfront_fee,
        per_hull_royalty: effective_royalty,
        active: true,
        in_public_pool: false,
        bought_out_by: None,
        regional_polity_id: None,
        licensed_entities: BTreeSet::new(),
        hulls_royalty_collected: 0,
        last_month_royalties: Milli::ZERO,
        total_upfront_earned: Milli::ZERO,
        total_royalties_earned: Milli::ZERO,
        created_day: now_day,
    };

    // Check immediate upfront licensee adoption by solvent ComponentVendors in this domain!
    let mut upfront_collected = Milli::ZERO;
    let mut adopter_names = Vec::new();
    let candidate_vendors: Vec<(String, String, AccountId, String, u8)> = world
        .contracts
        .patent_ecosystem
        .vendors
        .values()
        .filter(|v| {
            v.serves_frontier(frontier)
                && (!v.is_full_buyout() || v.equity_holder_corp.as_deref() != Some(corp_id))
                && v.tech_gen <= tech_gen
        })
        .map(|v| {
            (
                v.id.clone(),
                v.name.clone(),
                v.account_id(),
                v.home_polity_id.clone(),
                v.tech_gen,
            )
        })
        .collect();

    for (vid, vname, vacc, v_home_pid, v_gen) in candidate_vendors {
        let v_cash = world.ledger.balance(&vacc);
        let reserve = Milli::from_int(param(world.data(), "vendor_adopter_cash_reserve_cr"));
        if upfront_fee.raw() > 0 && v_cash < upfront_fee + reserve {
            continue;
        }
        // Only adopt if listing is superior or equal-frontier commercial standard
        if v_gen > tech_gen {
            continue;
        }
        if upfront_fee.raw() > 0 {
            world.ledger.transfer(
                vacc,
                AccountId::Corp(corp_id.to_string()),
                upfront_fee,
                format!("patent_listing_upfront:{listing_id}:{vid}"),
                None,
            )?;
            upfront_collected += upfront_fee;
            listing.total_upfront_earned += upfront_fee;
            if let Some(c) = world.corps.get_mut(corp_id) {
                c.monthly_revenue_acc += upfront_fee;
                c.science.royalties_this_month += upfront_fee;
            }
            if let Some(v) = world.contracts.patent_ecosystem.vendors.get_mut(&vid) {
                v.monthly_royalty_paid_acc += upfront_fee;
            }
        }
        listing.licensed_entities.insert(format!("vendor:{vid}"));
        adopter_names.push(vname.clone());

        if mode == PatentListingMode::Buyout {
            listing.bought_out_by = Some(vname);
            listing.active = false;
            if let Some(v) = world.contracts.patent_ecosystem.vendors.get_mut(&vid) {
                v.tech_gen = v.tech_gen.max(tech_gen);
            }
            break;
        } else if mode == PatentListingMode::RegionalExclusive {
            listing.regional_polity_id = Some(v_home_pid);
            break;
        }
    }

    world
        .contracts
        .patent_ecosystem
        .last_month_patent_royalties_to_corp += upfront_collected;
    world
        .contracts
        .patent_ecosystem
        .cumulative_patent_royalties_to_corp += upfront_collected;
    *world
        .contracts
        .patent_ecosystem
        .last_month_patent_royalties_by_corp
        .entry(corp_id.to_string())
        .or_insert(Milli::ZERO) += upfront_collected;
    *world
        .contracts
        .patent_ecosystem
        .cumulative_patent_royalties_by_corp
        .entry(corp_id.to_string())
        .or_insert(Milli::ZERO) += upfront_collected;
    world
        .contracts
        .patent_ecosystem
        .listings
        .insert(listing_id.clone(), listing);

    let adopt_msg = if adopter_names.is_empty() {
        "已挂牌开放全星系民船厂与部件商签约结算".to_string()
    } else {
        format!(
            "首批签约方 [{}] 当场实付首付许可金 {}",
            adopter_names.join("、"),
            fmt_milli(upfront_collected)
        )
    };
    Ok(format!(
        "星际专利挂牌成功 `{listing_id}`：「{title}」[{}] · 首付 {} + 单船版税 {} · {adopt_msg}",
        mode.label_zh(),
        fmt_milli(upfront_fee),
        fmt_milli(effective_royalty),
    ))
}

/// --- [p4a-workshop-voyager] Publish a high-gen Chartered Voyager House's bespoke deep-space patent onto `PatentExchange` ---
pub fn publish_voyager_house_patent_listing(
    world: &mut WorldV2,
    house_id: &str,
    house_name: &str,
    variant_code: &str,
    title: String,
    frontier: TechFrontier,
    tech_gen: u8,
) -> Option<String> {
    ensure_patent_ecosystem_initialized(world);
    let clamped_gen = tech_gen.clamp(2, MAX_TECH_GEN);
    let pub_gen = world
        .contracts
        .patent_ecosystem
        .public_pool_gen
        .get(&frontier)
        .copied()
        .unwrap_or(1);
    if clamped_gen <= pub_gen {
        return None;
    }

    // Deactivate older active listing by the same Voyager House on the same frontier
    for old in world.contracts.patent_ecosystem.listings.values_mut() {
        if old.owner_house_id.as_deref() == Some(house_id) && old.frontier == frontier && old.active
        {
            old.active = false;
        }
    }

    let listing_id = world.contracts.patent_ecosystem.alloc_id("plst");
    let upfront_fee =
        Milli::from_int((clamped_gen as i64) * param(world.data(), "voyager_upfront_per_gen_cr"));
    let per_hull_royalty =
        Milli::from_int((clamped_gen as i64) * param(world.data(), "voyager_royalty_per_gen_cr"));
    let listing = PublishedPatentListing {
        id: listing_id.clone(),
        owner_corp_id: String::new(),
        owner_house_id: Some(house_id.to_string()),
        owner_display_name: Some(format!("特许远洋世家「{house_name}」")),
        source_id: variant_code.to_string(),
        title,
        frontier,
        tech_gen: clamped_gen,
        mode: PatentListingMode::PerHull,
        upfront_fee,
        per_hull_royalty,
        active: true,
        in_public_pool: false,
        bought_out_by: None,
        regional_polity_id: None,
        licensed_entities: BTreeSet::new(),
        hulls_royalty_collected: 0,
        last_month_royalties: Milli::ZERO,
        total_upfront_earned: Milli::ZERO,
        total_royalties_earned: Milli::ZERO,
        created_day: world.clock.day,
    };
    world
        .contracts
        .patent_ecosystem
        .listings
        .insert(listing_id.clone(), listing);
    let cur_gal = world
        .contracts
        .patent_ecosystem
        .galactic_frontier_gen
        .get(&frontier)
        .copied()
        .unwrap_or(1);
    if clamped_gen > cur_gal {
        world
            .contracts
            .patent_ecosystem
            .galactic_frontier_gen
            .insert(frontier, clamped_gen);
    }
    Some(listing_id)
}

/// Deactivate all active `PatentExchange` listings owned by `house_id` upon bankruptcy dissolution
/// so closed `AccountId::NobleHouse(house_id)` accounts stay strictly closed (SFC I4).
pub fn deactivate_voyager_house_patents(world: &mut WorldV2, house_id: &str) {
    for l in world.contracts.patent_ecosystem.listings.values_mut() {
        if l.owner_house_id.as_deref() == Some(house_id) {
            l.active = false;
        }
    }
    let prefix = format!("voyager:{house_id}:");
    for lic in &mut world.contracts.patent_ecosystem.corp_vendor_licenses {
        if lic.vendor_id.starts_with(&prefix) || lic.vendor_id == format!("voyager:{house_id}") {
            lic.per_hull_royalty = Milli::ZERO;
        }
    }
}

pub fn license_vendor_patent(
    world: &mut WorldV2,
    corp_id: &str,
    vendor_id: String,
    license_mode: String,
) -> Result<String, CoreError> {
    ensure_patent_ecosystem_initialized(world);
    let mode = VendorLicenseMode::parse(&license_mode).ok_or_else(|| {
        CoreError::InvalidAction(format!(
            "无效部件商专利引进模式 `{license_mode}`（可选：single_hull, per_hull, exclusive）"
        ))
    })?;

    // --- [p4a-workshop-voyager] Support licensing bespoke deep-space Voyager House patents on `PatentExchange` (`Corp -> NobleHouse`) ---
    let trimmed_target = vendor_id.trim();
    let voyager_listing_opt = if let Some(hid) = trimmed_target.strip_prefix("voyager:") {
        let clean_hid = hid.split(':').next().unwrap_or(hid).trim();
        world
            .contracts
            .patent_ecosystem
            .listings
            .values()
            .filter(|l| {
                l.active && !l.in_public_pool && l.owner_house_id.as_deref() == Some(clean_hid)
            })
            .max_by_key(|l| l.tech_gen)
            .cloned()
    } else {
        world
            .contracts
            .patent_ecosystem
            .listings
            .get(trimmed_target)
            .filter(|l| l.active && !l.in_public_pool && l.owner_house_id.is_some())
            .cloned()
    };

    if let Some(v_listing) = voyager_listing_opt {
        let house_id = v_listing.owner_house_id.clone().unwrap();
        let house_alive = world
            .governance
            .voyager_book
            .charters
            .get(&house_id)
            .is_some_and(|r| {
                !matches!(
                    r.state,
                    crate::v2::voyagers::VoyageCharterStage::Dissolved { .. }
                )
            });
        if !house_alive {
            return Err(CoreError::InvalidAction(
                "该特许远洋行商世家皇状已注销清算，对应专利不再接受新签约".into(),
            ));
        }
        if !world.corps.contains_key(corp_id) {
            return Err(CoreError::InvalidAction(format!("找不到企业: {corp_id}")));
        }
        let (upfront_fee, per_hull_royalty) = match mode {
            VendorLicenseMode::SingleHull => (
                v_listing
                    .upfront_fee
                    .mul_bp(param(world.data(), "voyager_single_hull_upfront_bp"))
                    .max(Milli::from_int(param(
                        world.data(),
                        "voyager_single_hull_min_cr",
                    ))),
                Milli::ZERO,
            ),
            VendorLicenseMode::PerHull => (v_listing.upfront_fee, v_listing.per_hull_royalty),
            VendorLicenseMode::Exclusive => (
                Milli(
                    v_listing
                        .upfront_fee
                        .raw()
                        .saturating_mul(param(world.data(), "voyager_exclusive_upfront_mult")),
                ),
                Milli::ZERO,
            ),
        };
        let corp_acc = AccountId::Corp(corp_id.to_string());
        let house_acc = AccountId::NobleHouse(house_id.clone());
        if upfront_fee.raw() > 0 {
            let have = world.ledger.balance(&corp_acc);
            if have < upfront_fee {
                return Err(CoreError::InvalidAction(format!(
                    "公司现金不足：引进远洋世家专利「{}」需首付 {}，当前现金 {}",
                    v_listing.title,
                    fmt_milli(upfront_fee),
                    fmt_milli(have)
                )));
            }
            world.ledger.transfer(
                corp_acc,
                house_acc,
                upfront_fee,
                format!("license_voyager_patent:{}:{house_id}", v_listing.id),
                None,
            )?;
            if let Some(c) = world.corps.get_mut(corp_id) {
                c.monthly_rd_acc += upfront_fee;
            }
        }
        if let Some(l_mut) = world
            .contracts
            .patent_ecosystem
            .listings
            .get_mut(&v_listing.id)
        {
            l_mut.licensed_entities.insert(format!("corp:{corp_id}"));
            l_mut.total_upfront_earned += upfront_fee;
            if mode == VendorLicenseMode::Exclusive {
                l_mut.bought_out_by = world.corps.get(corp_id).map(|c| c.name.clone());
                l_mut.active = false;
            }
        }
        let v_key = format!("voyager:{house_id}:{}", v_listing.id);
        for old in &mut world.contracts.patent_ecosystem.corp_vendor_licenses {
            if old.corp_id == corp_id && old.vendor_id == v_key {
                old.active = false;
            }
        }
        let lic_id = world.contracts.patent_ecosystem.alloc_id("vlic");
        let remaining_hulls = match mode {
            VendorLicenseMode::SingleHull => Some(1),
            VendorLicenseMode::PerHull | VendorLicenseMode::Exclusive => None,
        };
        let disp_name = v_listing
            .owner_display_name
            .clone()
            .unwrap_or_else(|| format!("远洋世家({house_id})"));
        world
            .contracts
            .patent_ecosystem
            .corp_vendor_licenses
            .push(CorpVendorLicense {
                id: lic_id.clone(),
                corp_id: corp_id.to_string(),
                vendor_id: v_key,
                vendor_name: disp_name.clone(),
                frontiers: vec![v_listing.frontier],
                licensed_gen: v_listing.tech_gen,
                mode,
                upfront_paid: upfront_fee,
                per_hull_royalty,
                remaining_hulls,
                total_royalties_paid: Milli::ZERO,
                active: true,
                acquired_day: world.clock.day,
            });
        sync_corp_frontier_unlocks(world, corp_id);
        return Ok(format!(
            "成功向{}签约引进深空实测专利「{}」(Gen.{} · `{lic_id}` [{}]) · 实付首付版税 {}，单船版税 {}",
            disp_name,
            v_listing.title,
            v_listing.tech_gen,
            mode.label_zh(),
            fmt_milli(upfront_fee),
            fmt_milli(per_hull_royalty),
        ));
    }

    let vid = normalize_vendor_id(&vendor_id);

    let host_polity = world
        .corps
        .get(corp_id)
        .map(|c| c.host_polity_id.clone())
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到企业: {corp_id}")))?;

    let (
        vname,
        vacc,
        v_home_pid,
        v_gen,
        frontiers,
        upfront_fee,
        per_hull_royalty,
        embargoed_by_rival,
        exclusive_blocked,
    ) = {
        let vendor = world
            .contracts
            .patent_ecosystem
            .vendors
            .get(&vid)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到专业部件巨头: `{vid}`")))?;
        let now_month = world.clock.month_index();
        let is_foreign = vendor.home_polity_id != host_polity;
        let at_war = is_foreign
            && matches!(
                world
                    .polities
                    .get(&host_polity)
                    .and_then(|p| p.diplomacy.get(&vendor.home_polity_id)),
                Some(DiplomaticState::War { .. })
            );
        let corp_owns =
            vendor.is_full_buyout() && vendor.equity_holder_corp.as_deref() == Some(corp_id);
        let embargoed = !corp_owns && ((vendor.embargo_foreign && is_foreign) || at_war);
        let excl_blocked = vendor
            .exclusive_licensee_corp
            .as_deref()
            .is_some_and(|holder| holder != corp_id && now_month < vendor.exclusive_until_month);
        let mut fs = vec![vendor.primary_frontier];
        if let Some(sf) = vendor.secondary_frontier {
            fs.push(sf);
        }
        let (upfront, royalty) = vendor.license_quote_with_data(&world.data_arc(), corp_id, mode);
        (
            vendor.name.clone(),
            vendor.account_id(),
            vendor.home_polity_id.clone(),
            vendor.tech_gen,
            fs,
            upfront,
            royalty,
            embargoed,
            excl_blocked,
        )
    };

    if embargoed_by_rival {
        return Err(CoreError::InvalidAction(format!(
            "跨国技术禁运：「{vname}」(母国 {v_home_pid}) 当前对本国实施战时/垄断禁运；请改签同赛道替代物理流派部件商或启用公共参照池/本国保底工艺！"
        )));
    }
    if exclusive_blocked {
        return Err(CoreError::InvalidAction(format!(
            "「{vname}」当前处于排他独占授权期内，请改选同领域另一物理流派部件巨头"
        )));
    }

    let corp_acc = AccountId::Corp(corp_id.to_string());
    if upfront_fee.raw() > 0 {
        let have = world.ledger.balance(&corp_acc);
        if have < upfront_fee {
            return Err(CoreError::InvalidAction(format!(
                "公司现金不足：引进「{vname}」专利需首付 {}，当前现金 {}",
                fmt_milli(upfront_fee),
                fmt_milli(have)
            )));
        }
        world.ledger.transfer(
            corp_acc,
            vacc,
            upfront_fee,
            format!("license_vendor_patent:{vid}:{}", mode.as_str()),
            None,
        )?;
        if let Some(c) = world.corps.get_mut(corp_id) {
            c.monthly_rd_acc += upfront_fee;
        }
    }

    let now_month = world.clock.month_index();
    let now_day = world.clock.day;

    let lic_id = world.contracts.patent_ecosystem.alloc_id("vlic");
    let exclusive_months = param(world.data(), "license_exclusive_months") as u32;
    if let Some(vendor) = world.contracts.patent_ecosystem.vendors.get_mut(&vid) {
        vendor.monthly_revenue_acc += upfront_fee;
        if mode == VendorLicenseMode::Exclusive {
            vendor.exclusive_licensee_corp = Some(corp_id.to_string());
            vendor.exclusive_until_month = now_month + exclusive_months;
        }
    }

    // Deactivate older licenses from the same vendor for this corp
    for old in &mut world.contracts.patent_ecosystem.corp_vendor_licenses {
        if old.corp_id == corp_id && old.vendor_id == vid {
            old.active = false;
        }
    }

    let remaining_hulls = match mode {
        VendorLicenseMode::SingleHull => Some(1),
        VendorLicenseMode::PerHull | VendorLicenseMode::Exclusive => None,
    };
    let labels = world.data_arc();
    let frontier_labels: Vec<&str> = frontiers
        .iter()
        .map(|f| f.label_with_data(&labels))
        .collect();

    world
        .contracts
        .patent_ecosystem
        .corp_vendor_licenses
        .push(CorpVendorLicense {
            id: lic_id.clone(),
            corp_id: corp_id.to_string(),
            vendor_id: vid,
            vendor_name: vname.clone(),
            frontiers,
            licensed_gen: v_gen,
            mode,
            upfront_paid: upfront_fee,
            per_hull_royalty,
            remaining_hulls,
            total_royalties_paid: Milli::ZERO,
            active: true,
            acquired_day: now_day,
        });

    sync_corp_frontier_unlocks(world, corp_id);
    let thresholds = resolve_world_rd_gen_thresholds_bp(world);
    let keel_list: Vec<&str> = world
        .contracts
        .patent_ecosystem
        .keels(world.data(), corp_id, &thresholds)
        .into_iter()
        .map(KeelMaterialTier::label_zh)
        .collect();

    Ok(format!(
        "成功签约引进「{vname}」Gen.{v_gen} 专精专利 `{lic_id}` [{}]（覆盖：{}）· 实付首付 {}，单船版税 {} · 当前可用承力龙骨：[{}]",
        mode.label_zh(),
        frontier_labels.join("、"),
        fmt_milli(upfront_fee),
        fmt_milli(per_hull_royalty),
        keel_list.join(" / "),
    ))
}

pub fn acquire_vendor_equity(
    world: &mut WorldV2,
    corp_id: &str,
    vendor_id: String,
    target_share_bp: u16,
) -> Result<String, CoreError> {
    ensure_patent_ecosystem_initialized(world);
    let vid = normalize_vendor_id(&vendor_id);
    if !world.corps.contains_key(corp_id) {
        return Err(CoreError::InvalidAction(format!("找不到企业: {corp_id}")));
    }
    let data = world.data_arc();
    let valid_band = (param(&data, "minority_min_bp")..=param(&data, "minority_max_bp"))
        .contains(&i64::from(target_share_bp))
        || target_share_bp == 10_000;
    if !valid_band {
        return Err(CoreError::InvalidAction(format!(
            "目标持股比例 {target_share_bp} bp 不符合本局部件商资本章程"
        )));
    }

    let (vname, vacc, v_home_pid, cur_bp, quote) = {
        let vendor = world
            .contracts
            .patent_ecosystem
            .vendors
            .get(&vid)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到专业部件巨头: `{vid}`")))?;
        if let Some(ref existing_holder) = vendor.equity_holder_corp {
            if existing_holder != corp_id {
                return Err(CoreError::InvalidAction(format!(
                    "「{}」已被其他财团参股/控股",
                    vendor.name
                )));
            }
        }
        if target_share_bp <= vendor.corp_equity_bp {
            return Err(CoreError::InvalidAction(format!(
                "当前已持有「{}」{} bp 股权，目标股权须高于现持比例",
                vendor.name, vendor.corp_equity_bp
            )));
        }
        let v_cash = world.ledger.balance(&vendor.account_id());
        let quote = vendor.quotes(&data, corp_id, target_share_bp, v_cash);
        (
            vendor.name.clone(),
            vendor.account_id(),
            vendor.home_polity_id.clone(),
            vendor.corp_equity_bp,
            quote,
        )
    };
    let cost = Milli(num(&quote, "equity_acquisition_cost_milli"));

    let corp_acc = AccountId::Corp(corp_id.to_string());
    let have = world.ledger.balance(&corp_acc);
    if have < cost {
        return Err(CoreError::InvalidAction(format!(
            "公司现金不足：收购「{vname}」股权 ({cur_bp} -> {target_share_bp} bp) 需 {}，当前现金 {}",
            fmt_milli(cost),
            fmt_milli(have)
        )));
    }

    let to_vendor = Milli(num(&quote, "equity_to_vendor_milli"));
    let to_founders = Milli(num(&quote, "equity_to_founders_milli"));
    if to_vendor.raw() > 0 {
        world.ledger.transfer(
            corp_acc.clone(),
            vacc,
            to_vendor,
            format!("vendor_equity_primary_injection:{vid}:{target_share_bp}bp"),
            None,
        )?;
    }
    if to_founders.raw() > 0 {
        world.ledger.transfer(
            corp_acc,
            AccountId::Households(v_home_pid),
            to_founders,
            format!("vendor_equity_founder_buyout:{vid}:{target_share_bp}bp"),
            None,
        )?;
    }

    let v_gen = if let Some(vendor) = world.contracts.patent_ecosystem.vendors.get_mut(&vid) {
        vendor.corp_equity_bp = target_share_bp;
        vendor.equity_holder_corp = Some(corp_id.to_string());
        if target_share_bp >= 10_000 {
            vendor.mil_spec_gen = vendor.mil_spec_gen.max(vendor.tech_gen);
        }
        vendor.tech_gen
    } else {
        1
    };

    sync_corp_frontier_unlocks(world, corp_id);

    if target_share_bp >= 10_000 {
        Ok(format!(
            "全资吞并「{vname}」(100% 控股 · Gen.{v_gen})，实付收购金 {}！已直接解锁该流派全部技术与对外禁运权，但将触发独立民船厂/外国避险转单 (-45% 民用量产喂研发速度)、集团管理阻尼与每月 {} 皇室反垄断税",
            fmt_milli(cost),
            fmt_milli(Milli::from_int(param(&data,"anti_monopoly_levy_per_vendor_cr"))),
        ))
    } else {
        Ok(format!(
            "战略参股「{vname}」({}.{}% 共生股权 · Gen.{v_gen})，实付注资/购股款 {}！享按股比月度现金分红、专利授权 -25% 折扣与优先供货，且 100% 保留全球独立民船订单飞轮",
            target_share_bp / 100,
            (target_share_bp % 100) / 10,
            fmt_milli(cost),
        ))
    }
}

pub fn toggle_vendor_export_embargo(
    world: &mut WorldV2,
    corp_id: &str,
    vendor_id: String,
    embargo_foreign: bool,
) -> Result<String, CoreError> {
    ensure_patent_ecosystem_initialized(world);
    let vid = normalize_vendor_id(&vendor_id);
    let vendor = world
        .contracts
        .patent_ecosystem
        .vendors
        .get_mut(&vid)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到专业部件巨头: `{vid}`")))?;
    if !vendor.is_full_buyout() || vendor.equity_holder_corp.as_deref() != Some(corp_id) {
        return Err(CoreError::InvalidAction(format!(
            "仅 100% 全资控股「{}」后方可强制下达跨国技术禁运令（当前持股 {} bp）",
            vendor.name, vendor.corp_equity_bp
        )));
    }
    vendor.embargo_foreign = embargo_foreign;
    let status = if embargo_foreign {
        "已开启对外国禁运（敌国/外国船厂将被迫转向替代物理流派或本国低效保底工艺）"
    } else {
        "已解除对外国禁运（恢复跨国商业供货）"
    };
    Ok(format!("「{}」跨国出口管制更新：{status}", vendor.name))
}

// ============================= 8. Monthly Macro Settlement Loop =============================

pub fn settle_patent_ecosystem_month(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    ensure_patent_ecosystem_initialized(world);
    let mut notes = Vec::new();
    world.contracts.patent_ecosystem.months_settled = world
        .contracts
        .patent_ecosystem
        .months_settled
        .saturating_add(1);

    world
        .contracts
        .patent_ecosystem
        .last_month_anti_monopoly_levy = Milli::ZERO;
    world
        .contracts
        .patent_ecosystem
        .last_month_patent_royalties_to_corp = Milli::ZERO;
    world
        .contracts
        .patent_ecosystem
        .last_month_patent_royalties_by_corp
        .clear();
    world
        .contracts
        .patent_ecosystem
        .last_month_vendor_dividends_to_corp = Milli::ZERO;
    for listing in world.contracts.patent_ecosystem.listings.values_mut() {
        listing.last_month_royalties = Milli::ZERO;
    }

    // Step 0: Evaluate per-polity Private Capital & Social Development Innovation Climate
    //         (tax burden + planet development + basic science foundation + monopoly-neglected niches)
    //         and inject real SFC-conserving private venture capital into agile independent vendors!
    refresh_polity_private_innovation_climates_and_venture_inflow(world)?;

    // Step 1: Settle Multi-Frontier R&D for each Corp (`Corp -> Households`, empirical physics bounded!)
    notes.extend(settle_corp_multi_frontier_rd_month(world)?);

    // Step 2: Settle Corp per-hull royalties owed on newly started Corp shipyard jobs using licensed vendor tech
    settle_corp_vendor_license_hull_royalties(world)?;

    // Step 3: Settle 3-Tier Supply Flywheel (`CivilianDemandRegistry` -> `ComponentVendors` + `PatentExchange` per-hull royalties)
    notes.extend(settle_civilian_demand_and_patent_royalties_month(world)?);

    // Step 4: Settle ComponentVendor P&L, tax, 25%-45% R&D reinvestment (`isqrt` + civilian sample bonus), and shareholder dividends
    notes.extend(settle_vendors_pnl_rd_and_dividends_month(world)?);

    // Step 5: Settle Imperial Anti-Monopoly Levy on 100%-annexed vendors (`Corp -> Polity`)
    notes.extend(settle_imperial_anti_monopoly_levy_month(world)?);

    // Step 6: Recompute galactic frontier & `>= 2`-gen public reference pool diffusion
    notes.extend(recompute_galactic_frontier_and_public_pool(world));

    Ok(notes)
}

enum CorpMonthlyRdPlanEval {
    MissingCorp,
    Inactive,
    Active {
        host_pid: String,
        quote_total_required: Milli,
        maint_paid: Milli,
        total_paid: Milli,
        funded_amounts: Vec<(TechFrontier, Milli)>,
        stalled: Vec<TechFrontier>,
        computed_advances: Vec<(TechFrontier, Milli, u16, u32, i64, i64, u8)>,
        local_laws: BTreeMap<PhysicsDomain, (u32, u32)>,
        local_mats: BTreeMap<MaterialFamily, (u32, u32)>,
    },
}

fn evaluate_single_corp_rd_month(
    world: &WorldV2,
    data: &Arc<CompiledV2Data>,
    thresholds: &[i64; 5],
    gen_cap: i64,
    spec_cap: i64,
    cid: &str,
) -> CorpMonthlyRdPlanEval {
    let Some(c) = world.corps.get(cid) else {
        return CorpMonthlyRdPlanEval::MissingCorp;
    };
    let active_opex = crate::v2::vic3_economy::fixed_operating_costs_with_data(data, c, false).2;
    let wage_reserve = (Milli(
        active_opex
            .raw()
            .saturating_mul(param(data, "corp_rd_wage_reserve_opex_mult")),
    ) + c.wages_payable)
        .max(Milli::from_int(param(data, "corp_rd_min_wage_reserve_cr")));
    let host_pid = c.host_polity_id.clone();
    let receivership = c.receivership_active;
    let doctrine = c.doctrine;

    let plan = &world.contracts.patent_ecosystem.corp_rd_plans[cid];
    let quote = plan.quote_with_data(data);
    if (quote.active_count == 0 && quote.frontier_maintenance_cost == Milli::ZERO) || receivership {
        return CorpMonthlyRdPlanEval::Inactive;
    }

    let mut external_royalty_hulls: BTreeMap<TechFrontier, u32> = BTreeMap::new();
    let royalty_sample_cap = param(data, "royalty_sample_cap") as u64;
    for l in world.contracts.patent_ecosystem.listings.values() {
        if l.owner_corp_id == cid && l.hulls_royalty_collected > 0 {
            let add = l.hulls_royalty_collected.min(royalty_sample_cap) as u32;
            let cur = external_royalty_hulls.entry(l.frontier).or_insert(0);
            *cur = cur.saturating_add(add);
        }
    }
    let active_built_hulls: u32 = c
        .science
        .maintenance_summary
        .active_maintained_hulls
        .min(param(data, "maintained_hull_cap") as u32);
    if active_built_hulls > 0 {
        let service_samples =
            active_built_hulls.saturating_mul(param(data, "service_samples_per_hull") as u32);
        for f in TechFrontier::ALL {
            let cur = external_royalty_hulls.entry(f).or_insert(0);
            *cur = cur.saturating_add(service_samples);
        }
    }
    let minority_min_bp = param(data, "minority_min_bp") as u16;
    let minority_div = param(data, "minority_order_sample_div") as u64;
    let minority_cap = param(data, "minority_order_sample_cap") as u64;
    let secondary_div = param(data, "secondary_sample_div") as u32;
    for v in world.contracts.patent_ecosystem.vendors.values() {
        if v.equity_holder_corp.as_deref() == Some(cid)
            && v.corp_equity_bp >= minority_min_bp
            && !v.is_full_buyout()
            && v.cumulative_civilian_orders > 0
        {
            let civ_samples = ((v.cumulative_civilian_orders / minority_div).min(minority_cap)) as u32;
            let cur = external_royalty_hulls
                .entry(v.primary_frontier)
                .or_insert(0);
            *cur = cur.saturating_add(civ_samples);
            if let Some(sec) = v.secondary_frontier {
                let cur_sec = external_royalty_hulls.entry(sec).or_insert(0);
                *cur_sec = cur_sec.saturating_add(civ_samples / secondary_div);
            }
        }
    }

    let corp_acc = AccountId::Corp(cid.to_string());
    let mut avail = (world.ledger.balance(&corp_acc) - wage_reserve).max(Milli::ZERO);
    let mut total_paid = Milli::ZERO;

    let maint_paid = quote.frontier_maintenance_cost.min(avail);
    if maint_paid.raw() > 0 {
        avail -= maint_paid;
        total_paid += maint_paid;
    }

    let mut planned_budgets = Vec::new();
    for &f in &plan.active_frontiers {
        let b = plan.budget_for_frontier(f);
        if b > Milli::ZERO {
            planned_budgets.push((f, b));
        }
    }
    for f in TechFrontier::ALL {
        if !plan.active_frontiers.contains(&f) {
            let b = plan.budget_for_frontier(f);
            if b > Milli::ZERO {
                planned_budgets.push((f, b));
            }
        }
    }

    let mut funded_amounts: Vec<(TechFrontier, Milli)> = Vec::new();
    let mut stalled = Vec::new();
    for (frontier, cost_needed) in planned_budgets {
        if cost_needed.raw() > 0 && avail >= cost_needed {
            avail -= cost_needed;
            total_paid += cost_needed;
            funded_amounts.push((frontier, cost_needed));
        } else if cost_needed.raw() > 0 {
            stalled.push(frontier);
        }
    }

    let funded_sum: i128 = funded_amounts.iter().map(|(_, m)| m.raw() as i128).sum();
    let doc_damping_bp: i64 = if doctrine == crate::v2::types::CorpDoctrine::SkunkWorks {
        param(data, "corp_rd_skunkworks_damping_bp")
    } else {
        10_000
    };
    let min_sample_spend = Milli::from_int(param(data, "corp_rd_min_sample_spend_cr"));

    let mut computed_advances: Vec<(TechFrontier, Milli, u16, u32, i64, i64, u8)> =
        Vec::with_capacity(funded_amounts.len());
    for &(frontier, spent) in &funded_amounts {
        let share_bp = if funded_sum > 0 {
            (((spent.raw() as i128) * 10_000) / funded_sum).clamp(1, 10_000) as u16
        } else {
            0
        };
        let ext_samples = external_royalty_hulls.get(&frontier).copied().unwrap_or(0);
        let (prev_emp_samples, prev_own_gen, prev_fom) = plan
            .frontiers
            .get(&frontier)
            .map(|e| (e.empirical_samples, e.own_gen, e.figure_of_merit_bp))
            .unwrap_or((0, 1, 10_000));
        let next_emp_samples = if spent >= min_sample_spend {
            prev_emp_samples.saturating_add(1)
        } else {
            prev_emp_samples
        };
        let total_samples = next_emp_samples.saturating_add(ext_samples);
        let dom_id = corp_science::cosmic_domain_for_frontier(frontier);
        let observed = best_observation(data, std::iter::once(c), dom_id);
        let cur_fom = prev_fom.max(baseline_with_data(data, prev_own_gen, thresholds));
        // Real host-polity research talent pool productivity (10_000 bp = 1.0× when v2 inactive;
        // scales authentically with recruited AcademyResearch cohort purity & series reliability!)
        let host_talent_eff_bp =
            crate::v2::society::institutions::host_polity_research_talent_eff_bp(world, &host_pid);
        let eff_budget_milli =
            ((i128::from(spent.raw()) * i128::from(host_talent_eff_bp)) / 10_000) as i64;
        let out = rule(
            data,
            "compute_achievable_ceiling_and_advance",
            json!({
                "thresholds": thresholds,
                "focus_share_bp": share_bp,
                "monthly_budget_milli": eff_budget_milli,
                "empirical_samples": total_samples,
                "generalist_cap_bp": gen_cap,
                "specialist_cap_bp": spec_cap,
                "has_empirical_probes": observed.is_some(),
                "best_ok_y_bp": observed,
                "cur_fom_bp": cur_fom,
                "focus_lut_bp": focus_lut(world.try_luts(), share_bp),
                "damping_bp": doc_damping_bp,
            }),
        );
        let ceil_bp = num(&out, "effective_ceiling_bp");
        let next_fom = num(&out, "next_fom_bp");
        let new_gen = num(&out, "certified_gen") as u8;
        computed_advances.push((
            frontier,
            spent,
            share_bp,
            next_emp_samples,
            ceil_bp,
            next_fom,
            new_gen,
        ));
    }

    let mut local_laws: BTreeMap<PhysicsDomain, (u32, u32)> = c
        .science
        .physics_laws
        .iter()
        .map(|(&dom, l)| (dom, (l.empirical_test_count, l.fit_precision_bp)))
        .collect();
    let mut local_mats: BTreeMap<MaterialFamily, (u32, u32)> = c
        .science
        .materials
        .iter()
        .map(|(&fam, m)| (fam, (m.empirical_test_count, m.characterization_bp)))
        .collect();
    for &(frontier, spent) in &funded_amounts {
        let (_, _, cat, _, mat_fam, _) =
            frontier.route_with_data(data, frontier.default_route_with_data(data, cid).0);
        let law_dom = cat.governing_law();
        let law_snap = local_laws.get(&law_dom).copied();
        let mat_snap = local_mats.get(&mat_fam).copied();
        let out = rule(
            data,
            "compute_achievable_ceiling_and_advance",
            json!({
                "advance_budget_milli": spent.raw(),
                "law_test_count": law_snap.map(|(cnt, _)| cnt),
                "cur_law_fit_bp": law_snap.map(|(_, fit)| fit),
                "mat_test_count": mat_snap.map(|(cnt, _)| cnt),
                "cur_mat_char_bp": mat_snap.map(|(_, ch)| ch),
            }),
        );
        if let Some(entry) = local_laws.get_mut(&law_dom) {
            entry.1 = num(&out, "next_law_fit_bp") as u32;
        }
        if let Some(entry) = local_mats.get_mut(&mat_fam) {
            entry.1 = num(&out, "next_mat_char_bp") as u32;
        }
    }

    CorpMonthlyRdPlanEval::Active {
        host_pid,
        quote_total_required: quote.total_monthly_required,
        maint_paid,
        total_paid,
        funded_amounts,
        stalled,
        computed_advances,
        local_laws,
        local_mats,
    }
}

fn settle_corp_multi_frontier_rd_month(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    let data = world.data_arc();
    let mut notes = Vec::new();
    let corp_ids: Vec<String> = world.corps.keys().cloned().collect();
    let gen_cap = world.rules_cfg.rd_generalist_ceiling_bp;
    let spec_cap = world.rules_cfg.rd_specialist_ceiling_bp;
    let thresholds = resolve_world_rd_gen_thresholds_bp(world);

    for cid in &corp_ids {
        world
            .contracts
            .patent_ecosystem
            .corp_rd_plans
            .entry(cid.clone())
            .or_insert_with(|| CorpFrontierRdPlan::for_corp(&data, cid));
    }

    let corp_evals: Vec<(String, CorpMonthlyRdPlanEval)> = if corp_ids.len() >= 2 {
        crate::v2::daily_pool::daily_par_map(&corp_ids, |cid| {
            (
                cid.clone(),
                evaluate_single_corp_rd_month(
                    &*world,
                    &data,
                    &thresholds,
                    gen_cap,
                    spec_cap,
                    cid,
                ),
            )
        })
    } else {
        corp_ids
            .iter()
            .map(|cid| {
                (
                    cid.clone(),
                    evaluate_single_corp_rd_month(
                        &*world,
                        &data,
                        &thresholds,
                        gen_cap,
                        spec_cap,
                        cid,
                    ),
                )
            })
            .collect()
    };

    let unfunded_entropy_bp = param(&data, "corp_rd_unfunded_entropy_bp");
    let mut corps_to_sync: BTreeSet<String> = BTreeSet::new();

    for (cid, eval_out) in corp_evals {
        let (
            host_pid,
            quote_total_required,
            maint_paid,
            total_paid,
            funded_amounts,
            stalled,
            computed_advances,
            local_laws,
            local_mats,
        ) = match eval_out {
            CorpMonthlyRdPlanEval::MissingCorp => continue,
            CorpMonthlyRdPlanEval::Inactive => {
                if let Some(plan) = world.contracts.patent_ecosystem.corp_rd_plans.get_mut(&cid) {
                    plan.last_month_org_multiplier = 1;
                    plan.last_month_required_cost = Milli::ZERO;
                    plan.last_month_paid_cost = Milli::ZERO;
                    plan.last_month_maintenance_paid = Milli::ZERO;
                    plan.last_month_funded_frontiers.clear();
                    plan.last_month_stalled_frontiers.clear();
                }
                continue;
            }
            CorpMonthlyRdPlanEval::Active {
                host_pid,
                quote_total_required,
                maint_paid,
                total_paid,
                funded_amounts,
                stalled,
                computed_advances,
                local_laws,
                local_mats,
            } => (
                host_pid,
                quote_total_required,
                maint_paid,
                total_paid,
                funded_amounts,
                stalled,
                computed_advances,
                local_laws,
                local_mats,
            ),
        };

        let corp_acc = AccountId::Corp(cid.clone());
        let hh_acc = AccountId::Households(host_pid);
        if maint_paid.raw() > 0 {
            world.ledger.transfer(
                corp_acc.clone(),
                hh_acc.clone(),
                maint_paid,
                "frontier_lab_maintenance_payroll",
                None,
            )?;
        }
        for &(frontier, cost_needed) in &funded_amounts {
            world.ledger.transfer(
                corp_acc.clone(),
                hh_acc.clone(),
                cost_needed,
                format!("frontier_rd_payroll:{}", frontier.as_str()),
                None,
            )?;
        }

        let funded_set: BTreeSet<TechFrontier> = funded_amounts.iter().map(|(f, _)| *f).collect();
        let mut breakthroughs: Vec<(TechFrontier, u8, i64, String)> = Vec::new();

        if let Some(plan) = world.contracts.patent_ecosystem.corp_rd_plans.get_mut(&cid) {
            for (frontier, spent, share_bp, next_emp_samples, ceil_bp, next_fom, new_gen) in
                computed_advances
            {
                let entry = plan
                    .frontiers
                    .entry(frontier)
                    .or_insert_with(|| CorpFrontierProgress::for_corp(frontier, &data, &cid));
                if entry.route_id.is_empty() {
                    let (rid, rzh) = frontier.default_route_with_data(&data, &cid);
                    entry.route_id = rid.to_string();
                    entry.route_zh = rzh.to_string();
                }
                entry.cumulative_rd_invested += spent;
                entry.focus_share_bp = share_bp;
                entry.empirical_samples = next_emp_samples;
                entry.achievable_ceiling_bp = ceil_bp;
                entry.figure_of_merit_bp = next_fom;

                if new_gen > entry.own_gen {
                    entry.own_gen = new_gen;
                    entry.mil_spec_gen = new_gen;
                    breakthroughs.push((frontier, new_gen, next_fom, entry.route_zh.clone()));
                }

                let cur_floor = if entry.own_gen <= 1 {
                    10_000
                } else {
                    thresholds[(entry.own_gen - 2) as usize]
                };
                entry.progress = Milli((next_fom - cur_floor).max(0) * 1_000);
            }

            for (&f, entry) in &mut plan.frontiers {
                if !funded_set.contains(&f) {
                    entry.focus_share_bp = 0;
                    let ind_floor = thresholds[1];
                    if entry.figure_of_merit_bp > ind_floor {
                        entry.figure_of_merit_bp =
                            (entry.figure_of_merit_bp - unfunded_entropy_bp).max(ind_floor);
                    }
                    entry.achievable_ceiling_bp = entry.figure_of_merit_bp.max(10_000);
                }
            }
        }

        if let Some(c) = world.corps.get_mut(&cid) {
            c.monthly_rd_acc += total_paid;
            for (dom, (_, next_fit)) in local_laws {
                if let Some(l) = c.science.physics_laws.get_mut(&dom) {
                    l.fit_precision_bp = next_fit;
                }
            }
            for (fam, (_, next_char)) in local_mats {
                if let Some(m) = c.science.materials.get_mut(&fam) {
                    m.characterization_bp = next_char;
                }
            }
            corp_science::sync_science_unlocked_tags_with_data(&data, c);
        }

        let funded: Vec<TechFrontier> = funded_amounts.into_iter().map(|(f, _)| f).collect();
        if let Some(plan) = world.contracts.patent_ecosystem.corp_rd_plans.get_mut(&cid) {
            plan.last_month_org_multiplier = 1;
            plan.last_month_required_cost = quote_total_required;
            plan.last_month_paid_cost = total_paid;
            plan.last_month_maintenance_paid = maint_paid;
            plan.last_month_funded_frontiers = funded.clone();
            plan.last_month_stalled_frontiers = stalled.clone();
        }

        if !stalled.is_empty() {
            let stalled_names: Vec<&str> =
                stalled.iter().map(|f| f.label_with_data(&data)).collect();
            notes.push(format!(
                "科研现金流预警：可用营运现金不足以覆盖全部预设预算，[{}] 本月暂停拨款；建议集中经费主攻核心专精领域",
                stalled_names.join("、"),
            ));
        }

        if !funded.is_empty() || !breakthroughs.is_empty() {
            corps_to_sync.insert(cid);
        }
        for (f, new_gen, fom_bp, route_zh) in breakthroughs {
            let extra = if f == TechFrontier::KeelGravityMaterials && new_gen == 2 {
                "（比刚度达标：已解锁「碳纳米复合承力龙骨」与 1×2 宏块跨度！）"
            } else if f == TechFrontier::KeelGravityMaterials && new_gen >= 3 {
                "（抗剪/引力阻尼达标：已解锁「惯性引力平衡承力网」与 2×2 巨构跨度！）"
            } else {
                ""
            };
            notes.push(format!(
                "专精指标达标定代：「{}」（{} · 物理品质因数 {}.{:02}x）跨过客观工程标尺，晋升至 Gen.{}{extra}！",
                f.label_with_data(&data),
                route_zh,
                fom_bp / 10_000,
                (fom_bp % 10_000) / 100,
                new_gen
            ));
        }
    }

    sync_corp_frontier_unlocks_batch(
        world,
        &corps_to_sync,
        crate::v2::policy_host::is_in_daily_sim_phase(),
    );

    Ok(notes)
}
fn best_observation<'a>(
    data: &CompiledV2Data,
    corps: impl Iterator<Item = &'a crate::v2::types::CorpState>,
    domain: &str,
) -> Option<i64> {
    let min = param(data, "min_empirical_probes") as u64;
    corps
        .filter_map(|c| c.science.domain_states.get(domain))
        .filter(|ds| ds.pool.total_inserted as u64 >= min)
        .map(|ds| {
            ds.pool
                .all_observations()
                .into_iter()
                .filter(|o| o.failure_code == 0)
                .map(|o| o.y_bp)
                .max()
                .unwrap_or(10_000)
        })
        .max()
}
fn innovation_plan(
    world: &WorldV2,
    pid: &str,
    prev_cum_venture: Milli,
) -> (
    PolityPrivateInnovationClimate,
    Vec<String>,
    Option<(AccountId, Milli)>,
) {
    let data = world.data_arc();
    let cfg = &catalog(&data)["innovation_climate"];
    let missing_science = num(cfg, "unobserved_science_bp");
    let Some(pol) = world.polities.get(pid) else {
        let fallback = &cfg["unknown_polity"];
        return (
            PolityPrivateInnovationClimate {
                polity_id: pid.to_string(),
                effective_tax_bp: num(fallback, "effective_tax_bp") as u16,
                social_development_bp: 10_000,
                basic_science_foundation_bp: num(fallback, "basic_science_foundation_bp") as u32,
                private_capital_index_bp: 10_000,
                private_rd_efficiency_bp: num(fallback, "private_rd_efficiency_bp"),
                neglect_margin_bonus_bp: num(fallback, "neglect_margin_bonus_bp"),
                monopoly_neglected_frontiers: TechFrontier::ALL.to_vec(),
                last_month_venture_inflow: Milli::ZERO,
                cumulative_venture_inflow: prev_cum_venture,
                corp_forced_broad_rd: false,
            },
            Vec::new(),
            None,
        );
    };

    // 1. Blended effective tax burden: 65% HiTech/HeavyAlloy corporate tax + 35% imperial poll tax rate
    let hitech_tax = pol
        .fiscal
        .sector_tax_bp
        .get(&crate::v2::types::FirmSector::HiTech)
        .copied()
        .unwrap_or(param(&data, "vendor_default_profit_tax_bp") as _) as i64;
    let alloy_tax = pol
        .fiscal
        .sector_tax_bp
        .get(&crate::v2::types::FirmSector::HeavyAlloy)
        .copied()
        .unwrap_or(param(&data, "vendor_default_profit_tax_bp") as _) as i64;
    let poll_idx = match pol.fiscal.poll_tax_tier {
        crate::v2::types::PollTaxTier::VeryLow => 0usize,
        crate::v2::types::PollTaxTier::Low => 1,
        crate::v2::types::PollTaxTier::Medium => 2,
        crate::v2::types::PollTaxTier::High => 3,
        crate::v2::types::PollTaxTier::VeryHigh => 4,
    };
    let poll_tax = world.rules_cfg.poll_tax_rates_bp[poll_idx] as i64;

    // 2. Social development level: operational planets' avg infra_score_bp + ImperialAcademy + HiTech scale
    let mut op_planets = 0i64;
    let mut infra_sum = 0i64;
    let mut academy_levels = 0i64;
    let mut hitech_scale_pts = 0i64;
    for pl in world.galaxy.planets.values() {
        if pl.owner_polity.as_deref() == Some(pid)
            && matches!(pl.stage, ColonizationStage::Operational)
        {
            op_planets += 1;
            infra_sum += pl.infra_score_bp as i64;
            academy_levels += pl
                .dev
                .civic_projects
                .get(&crate::v2::types::ImperialProjectKind::ImperialAcademy)
                .copied()
                .unwrap_or(0) as i64;
            if let Some(hf) = pl.dev.firms.get(&crate::v2::types::FirmSector::HiTech) {
                hitech_scale_pts += (hf.installed_scale.raw() / 1_000).clamp(
                    0,
                    num(
                        &catalog(&data)["innovation_climate"],
                        "hitech_scale_pts_cap",
                    ),
                );
            }
        }
    }

    // 3. Existing basic & public scientific foundation (private R&D builds atop basic science!)
    let host_corp_id = world.host_corp_id_for_polity(pid);
    let (law_avg_bp, mat_avg_bp, active_frontiers) = if let Some(ref cid) = host_corp_id {
        let (l_avg, m_avg) = world
            .corps
            .get(cid)
            .map(|c| {
                let l_cnt = c.science.physics_laws.len().max(1) as i64;
                let l_sum: i64 = c
                    .science
                    .physics_laws
                    .values()
                    .map(|l| l.fit_precision_bp as i64)
                    .sum();
                let m_cnt = c.science.materials.len().max(1) as i64;
                let m_sum: i64 = c
                    .science
                    .materials
                    .values()
                    .map(|m| m.characterization_bp as i64)
                    .sum();
                (l_sum / l_cnt, m_sum / m_cnt)
            })
            .unwrap_or((missing_science, missing_science));
        let act = world
            .contracts
            .patent_ecosystem
            .corp_rd_plans
            .get(cid)
            .map(|p| p.active_frontiers.clone())
            .unwrap_or_default();
        (l_avg, m_avg, act)
    } else {
        (missing_science, missing_science, Vec::new())
    };
    let pub_pool_avg: i64 = TechFrontier::ALL
        .iter()
        .map(|f| {
            world
                .contracts
                .patent_ecosystem
                .public_pool_gen
                .get(f)
                .copied()
                .unwrap_or(1) as i64
        })
        .sum::<i64>();
    let monopoly_neglected_frontiers: Vec<TechFrontier> = TechFrontier::ALL
        .into_iter()
        .filter(|f| !active_frontiers.contains(f))
        .collect();
    let neglected = &monopoly_neglected_frontiers;
    let mut targets: Vec<String> = world
        .contracts
        .patent_ecosystem
        .vendors
        .values()
        .filter(|v| {
            !v.is_full_buyout()
                && v.home_polity_id == pid
                && (neglected.contains(&v.primary_frontier)
                    || v.secondary_frontier
                        .is_some_and(|sf| neglected.contains(&sf)))
        })
        .map(|v| v.id.clone())
        .collect();
    if targets.is_empty() {
        targets = world
            .contracts
            .patent_ecosystem
            .vendors
            .values()
            .filter(|v| {
                !v.is_full_buyout() && !v.embargo_foreign && neglected.contains(&v.primary_frontier)
            })
            .take(num(cfg, "max_foreign_vc_targets") as usize)
            .map(|v| v.id.clone())
            .collect();
    }

    let pool = AccountId::DomesticCorpPool(pid.to_owned());
    let hh = AccountId::Households(pid.to_owned());
    let soc_fx = crate::v2::society::effects::authoritative_polity_effects(world, pid);
    let out = rule(
        &data,
        "evaluate_private_innovation_climate_and_vc",
        json!({
            "hitech_tax_bp": hitech_tax,
            "alloy_tax_bp": alloy_tax,
            "poll_tax_bp": poll_tax,
            "op_planets": op_planets,
            "infra_sum_bp": infra_sum,
            "academy_levels": academy_levels,
            "hitech_scale_pts": hitech_scale_pts,
            "law_avg_bp": law_avg_bp,
            "mat_avg_bp": mat_avg_bp,
            "public_pool_gen_sum": pub_pool_avg,
            "active_frontiers_count": active_frontiers.len(),
            "pool_balance_milli": world.ledger.balance(&pool).raw(),
            "hh_balance_milli": world.ledger.balance(&hh).raw(),
            "neglected_count": neglected.len(),
            "vc_target_count": targets.len(),
            "researcher_bp": soc_fx.hooks.researcher_bp,
            "literate_plus_bp": soc_fx.hooks.literate_plus_bp,
            "edu_openness_bp": soc_fx.hooks.edu_openness_bp,
            "orthodoxy_convergence_bp": soc_fx.hooks.orthodoxy_convergence_bp,
            "savings_bp": soc_fx.hooks.savings_bp,
            "novelty_openness_bp": soc_fx.theta_bp[4],
            "risk_tolerance_bp": soc_fx.theta_bp[5],
            "corp_gov_kpi_bp": soc_fx.corp_gov_kpi_bp,
            "has_property_registry": soc_fx.has_property_registry,
            "research_talent_kpi_bp": soc_fx.research_talent_kpi_bp,
            "asc_noosphere_proclaimed": soc_fx.asc_noosphere_proclaimed,
        }),
    );
    let vc = flag(&out, "vc_eligible").then(|| {
        (
            match out["vc_investor_kind"].as_str() {
                Some("pool") => pool,
                Some("households") => hh,
                _ => panic!("missing VC funding account"),
            },
            Milli(num(&out, "vc_per_vendor_milli")),
        )
    });
    let mut climate = PolityPrivateInnovationClimate {
        polity_id: pid.to_owned(),
        effective_tax_bp: num(&out, "effective_tax_bp") as u16,
        social_development_bp: num(&out, "social_development_bp") as u32,
        basic_science_foundation_bp: num(&out, "basic_science_foundation_bp") as u32,
        private_capital_index_bp: num(&out, "private_capital_index_bp") as u32,
        private_rd_efficiency_bp: num(&out, "private_rd_efficiency_bp"),
        neglect_margin_bonus_bp: num(&out, "neglect_margin_bonus_bp"),
        monopoly_neglected_frontiers,
        last_month_venture_inflow: Milli::ZERO,
        cumulative_venture_inflow: prev_cum_venture,
        corp_forced_broad_rd: flag(&out, "corp_forced_broad_rd"),
    };
    // Maintain the existing ship-pricing mod hook for the private capital constraints.
    let limits = policy_host::eval_data_lua_policy(
        &data,
        "shipbuilding/ship_pricing_and_revision.lua",
        "evaluate_rd_generation_and_climate",
        &json!({"private_capital_index_bp":climate.private_capital_index_bp}),
    )
    .expect("private capital policy");
    climate.corp_forced_broad_rd |= flag(&limits, "corp_forced_broad_rd");
    climate.private_rd_efficiency_bp = climate
        .private_rd_efficiency_bp
        .min(num(&limits, "vendor_rd_agility_mult_bp"));
    (climate, targets, vc)
}

/// Compute a civilized polity's Private Capital & Social Development Innovation Climate strictly
/// from real live tax policies, planetary development, basic-science foundations, domestic savings,
/// and monthly Lua policy evaluation (`shipbuilding/ship_pricing_and_revision.lua::evaluate_rd_generation_and_climate`,
/// 1 call per polity per month, `0` daily calls!).
pub fn compute_polity_private_innovation_climate(
    world: &WorldV2,
    pid: &str,
    prev_cum_venture: Milli,
) -> PolityPrivateInnovationClimate {
    innovation_plan(world, pid, prev_cum_venture).0
}

/// Recompute every civilized polity's private-capital innovation climate and deploy real,
/// 100%-SFC-conserved private venture R&D capital from domestic savings (`DomesticCorpPool`/`Households`)
/// into agile independent component vendors covering monopoly-neglected high-margin niches!
fn refresh_polity_private_innovation_climates_and_venture_inflow(
    world: &mut WorldV2,
) -> Result<(), CoreError> {
    let polity_inputs: Vec<(String, Milli)> = world
        .polities
        .iter()
        .filter(|(pid, p)| !p.defeated && !crate::v2::wild_factions::is_non_civilized_polity(pid))
        .map(|(pid, _)| {
            let prev_cum = world
                .contracts
                .patent_ecosystem
                .polity_innovation_climate
                .get(pid)
                .map(|c| c.cumulative_venture_inflow)
                .unwrap_or(Milli::ZERO);
            (pid.clone(), prev_cum)
        })
        .collect();

    let evaluated: Vec<(
        String,
        (
            PolityPrivateInnovationClimate,
            Vec<String>,
            Option<(AccountId, Milli)>,
        ),
    )> = if polity_inputs.len() >= 2 {
        crate::v2::daily_pool::daily_par_map(&polity_inputs, |(pid, prev_cum)| {
            (pid.clone(), innovation_plan(&*world, pid, *prev_cum))
        })
    } else {
        polity_inputs
            .iter()
            .map(|(pid, prev_cum)| (pid.clone(), innovation_plan(&*world, pid, *prev_cum)))
            .collect()
    };

    for (pid, (mut climate, targets, vc)) in evaluated {
        if let Some((investor_acc, per_vendor)) = vc {
            let mut injected = Milli::ZERO;
            for vid in targets {
                let vacc = AccountId::NpcEco(format!("vendor:{vid}"));
                if world.ledger.balance(&investor_acc) >= per_vendor {
                    world.ledger.transfer(
                        investor_acc.clone(),
                        vacc,
                        per_vendor,
                        format!("private_venture_rd_capital:{pid}:{vid}"),
                        None,
                    )?;
                    if let Some(v) = world.contracts.patent_ecosystem.vendors.get_mut(&vid) {
                        v.monthly_revenue_acc += per_vendor;
                    }
                    injected += per_vendor;
                }
            }
            climate.last_month_venture_inflow = injected;
            climate.cumulative_venture_inflow += injected;
        }

        world
            .contracts
            .patent_ecosystem
            .polity_innovation_climate
            .insert(pid, climate);
    }
    Ok(())
}

/// Settle `SingleHull` decrement & `PerHull` vendor/Voyager patent royalties for one shipyard job,
/// and feed real hull manufacturing experience (`empirical_samples += 1`) back into the Corp's active R&D domains.
/// Idempotent via `processed_corp_job_ids` so it can be called on build completion (catching `<30d`
/// fast hulls) as well as during monthly sweeps without double-charging.
pub fn settle_corp_job_vendor_royalties(
    world: &mut WorldV2,
    cid: &str,
    jid: &str,
) -> Result<(), CoreError> {
    if world
        .contracts
        .patent_ecosystem
        .processed_corp_job_ids
        .contains(jid)
    {
        return Ok(());
    }
    world
        .contracts
        .patent_ecosystem
        .processed_corp_job_ids
        .insert(jid.to_string());

    if let Some(plan) = world.contracts.patent_ecosystem.corp_rd_plans.get_mut(cid) {
        let active_fs = plan.active_frontiers.clone();
        for f in active_fs {
            if let Some(fp) = plan.frontiers.get_mut(&f) {
                fp.empirical_samples = fp.empirical_samples.saturating_add(1);
            }
        }
    }

    let lic_indices: Vec<usize> = world
        .contracts
        .patent_ecosystem
        .corp_vendor_licenses
        .iter()
        .enumerate()
        .filter(|(_, l)| l.corp_id == cid && l.active)
        .map(|(i, _)| i)
        .collect();

    for idx in lic_indices {
        let (vid, mode, royalty, rem) = {
            let l = &world.contracts.patent_ecosystem.corp_vendor_licenses[idx];
            (
                l.vendor_id.clone(),
                l.mode,
                l.per_hull_royalty,
                l.remaining_hulls,
            )
        };
        if mode == VendorLicenseMode::SingleHull {
            if let Some(r) = rem {
                let next_r = r.saturating_sub(1);
                let l = &mut world.contracts.patent_ecosystem.corp_vendor_licenses[idx];
                l.remaining_hulls = Some(next_r);
                if next_r == 0 {
                    l.active = false;
                }
            }
        } else if mode == VendorLicenseMode::PerHull && royalty.raw() > 0 {
            let corp_acc = AccountId::Corp(cid.to_string());
            if let Some(rest) = vid.strip_prefix("voyager:") {
                let mut sp = rest.split(':');
                let hid = sp.next().unwrap_or("");
                let lid = sp.next().unwrap_or("");
                let house_alive = !hid.is_empty()
                    && world
                        .governance
                        .voyager_book
                        .charters
                        .get(hid)
                        .is_some_and(|r| {
                            !matches!(
                                r.state,
                                crate::v2::voyagers::VoyageCharterStage::Dissolved { .. }
                            )
                        });
                if house_alive {
                    let pay = world.ledger.balance(&corp_acc).min(royalty);
                    if pay.raw() > 0 {
                        world.ledger.transfer(
                            corp_acc,
                            AccountId::NobleHouse(hid.to_string()),
                            pay,
                            format!("corp_per_hull_voyager_patent_royalty:{hid}:{lid}"),
                            None,
                        )?;
                        world.contracts.patent_ecosystem.corp_vendor_licenses[idx]
                            .total_royalties_paid += pay;
                        if let Some(l_mut) = world.contracts.patent_ecosystem.listings.get_mut(lid)
                        {
                            l_mut.hulls_royalty_collected += 1;
                            l_mut.last_month_royalties += pay;
                            l_mut.total_royalties_earned += pay;
                        }
                    }
                }
            } else {
                let vacc = AccountId::NpcEco(format!("vendor:{vid}"));
                let pay = world.ledger.balance(&corp_acc).min(royalty);
                if pay.raw() > 0 {
                    world.ledger.transfer(
                        corp_acc,
                        vacc,
                        pay,
                        format!("corp_per_hull_vendor_royalty:{vid}"),
                        None,
                    )?;
                    world.contracts.patent_ecosystem.corp_vendor_licenses[idx]
                        .total_royalties_paid += pay;
                    if let Some(v) = world.contracts.patent_ecosystem.vendors.get_mut(&vid) {
                        v.monthly_revenue_acc += pay;
                    }
                }
            }
        }
    }
    Ok(())
}

fn settle_corp_vendor_license_hull_royalties(world: &mut WorldV2) -> Result<(), CoreError> {
    let corp_ids: Vec<String> = world.corps.keys().cloned().collect();
    for cid in corp_ids {
        let new_job_ids: Vec<String> = world
            .corps
            .get(&cid)
            .map(|c| {
                c.shipyard_jobs
                    .iter()
                    .filter(|j| {
                        !world
                            .contracts
                            .patent_ecosystem
                            .processed_corp_job_ids
                            .contains(&j.id)
                    })
                    .map(|j| j.id.clone())
                    .collect()
            })
            .unwrap_or_default();

        for jid in new_job_ids {
            settle_corp_job_vendor_royalties(world, &cid, &jid)?;
        }
    }
    Ok(())
}

struct PolityCivilianMonthlyEval {
    polity_id: String,
    demand_out: Value,
    slot_choices: Vec<(CivilianShipSector, Vec<(TechFrontier, VendorSelectionOutcome)>)>,
}

fn settle_civilian_demand_and_patent_royalties_month(
    world: &mut WorldV2,
) -> Result<Vec<String>, CoreError> {
    let data = world.data_arc();
    let notes = Vec::new();
    let polity_ids: Vec<String> = world
        .polities
        .iter()
        .filter(|(_, p)| !p.defeated)
        .map(|(id, _)| id.clone())
        .collect();

    let mut op_planets_by_polity: BTreeMap<String, (u32, i64)> = BTreeMap::new();
    for pl in world.galaxy.planets.values() {
        if matches!(pl.stage, ColonizationStage::Operational) {
            if let Some(ref pid) = pl.owner_polity {
                let entry = op_planets_by_polity.entry(pid.clone()).or_insert((0, 0));
                entry.0 += 1;
                entry.1 += pl.population.max(0);
            }
        }
    }

    let mut demand_inputs: Vec<(String, u32, i64, u32, u32, u32)> = Vec::new();
    for pid in polity_ids {
        let Some(&(planet_count, total_pop)) = op_planets_by_polity.get(&pid) else {
            continue;
        };
        if planet_count == 0 {
            continue;
        }
        let st = world
            .contracts
            .patent_ecosystem
            .civilian_demand
            .by_polity
            .entry(pid.clone())
            .or_insert_with(|| PolityCivilianDemandState {
                polity_id: pid.clone(),
                active_civilian_hulls: 4,
                ..Default::default()
            });

        let mut completed_now = 0u32;
        for batch in &mut st.in_build_batches {
            if batch.months_remaining <= 1 {
                completed_now += batch.hulls;
                batch.months_remaining = 0;
            } else {
                batch.months_remaining -= 1;
            }
        }
        st.in_build_batches.retain(|b| b.months_remaining > 0);
        st.active_civilian_hulls = st.active_civilian_hulls.saturating_add(completed_now);
        demand_inputs.push((
            pid,
            planet_count,
            total_pop,
            st.active_civilian_hulls,
            st.attrition_counter,
            st.in_build_hulls(),
        ));
    }

    let month_idx = (world.clock.month_index() as usize)
        .max(world.contracts.patent_ecosystem.months_settled as usize);
    let pool_floor = Milli::from_int(param(&data, "civilian_pool_floor_cr"));
    let hh_floor = Milli::from_int(param(&data, "civilian_hh_floor_cr"));
    let min_surplus = Milli::from_int(param(&data, "civilian_min_surplus_cr"));
    let assembly_wage_cfg = Milli::from_int(param(&data, "civilian_assembly_wage_cr"));
    let build_months_cfg = param(&data, "civilian_build_months") as _;

    let eval_polity = |(
        pid,
        planet_count,
        total_pop,
        active_hulls,
        attrition_counter,
        in_build_hulls,
    ): &(String, u32, i64, u32, u32, u32)|
     -> PolityCivilianMonthlyEval {
        let demand_out = rule(
            &data,
            "evaluate_civilian_demand_and_vendor_choice",
            json!({
                "mode": "demand",
                "operational_planets": *planet_count,
                "total_population": *total_pop,
                "active_civilian_hulls": *active_hulls,
                "attrition_counter": *attrition_counter,
                "in_build_hulls": *in_build_hulls,
            }),
        );
        let to_order = num(&demand_out, "to_order") as usize;
        let mut slot_choices = Vec::new();
        if to_order > 0 {
            let pool_surplus = (world.ledger.balance(&AccountId::DomesticCorpPool(pid.clone()))
                - pool_floor)
                .max(Milli::ZERO);
            let hh_surplus = (world.ledger.balance(&AccountId::Households(pid.clone()))
                - hh_floor)
                .max(Milli::ZERO);
            if pool_surplus >= min_surplus || hh_surplus >= min_surplus {
                slot_choices.reserve(to_order);
                for slot_i in 0..to_order {
                    let sector = CivilianShipSector::ALL[(month_idx + slot_i) % 4];
                    let req_frontiers = sector.required_with_data(&data);
                    let mut choices = Vec::with_capacity(req_frontiers.len());
                    for frontier in req_frontiers {
                        let sel = select_vendor_for_polity_build_with_data(
                            &*world,
                            &data,
                            pid,
                            frontier,
                            month_idx + slot_i,
                        );
                        choices.push((frontier, sel));
                    }
                    slot_choices.push((sector, choices));
                }
            }
        }
        PolityCivilianMonthlyEval {
            polity_id: pid.clone(),
            demand_out,
            slot_choices,
        }
    };

    let evals: Vec<PolityCivilianMonthlyEval> = if demand_inputs.len() >= 2 {
        crate::v2::daily_pool::daily_par_map(&demand_inputs, eval_polity)
    } else {
        demand_inputs.iter().map(eval_polity).collect()
    };

    for eval in evals {
        let pid = eval.polity_id;
        let out = eval.demand_out;
        let net_demand = {
            let st = world
                .contracts
                .patent_ecosystem
                .civilian_demand
                .by_polity
                .get_mut(&pid)
                .expect("polity demand state initialized above");
            st.target_hauling_hulls = num(&out, "target_hauling_hulls") as u32;
            st.target_mining_hulls = num(&out, "target_mining_hulls") as u32;
            st.target_solar_hulls = num(&out, "target_solar_hulls") as u32;
            st.target_survey_hulls = num(&out, "target_survey_hulls") as u32;
            st.active_civilian_hulls = num(&out, "next_active_hulls") as u32;
            st.attrition_counter = num(&out, "next_attrition_counter") as u32;
            st.last_month_net_demand = num(&out, "net_demand") as u32;
            st.last_month_hulls_ordered = 0;
            st.last_month_vendor_sourced_hulls = 0;
            st.last_month_alt_lineage_diverted_hulls = 0;
            st.last_month_domestic_fallback_hulls = 0;
            st.last_month_private_spend = Milli::ZERO;
            num(&out, "to_order") as u32
        };

        if net_demand == 0 || eval.slot_choices.is_empty() {
            continue;
        }

        for (sector, frontier_choices) in eval.slot_choices {
            let pool_acc = AccountId::DomesticCorpPool(pid.clone());
            let hh_acc = AccountId::Households(pid.clone());
            let pool_surplus = (world.ledger.balance(&pool_acc) - pool_floor).max(Milli::ZERO);
            let hh_surplus = (world.ledger.balance(&hh_acc) - hh_floor).max(Milli::ZERO);

            let (buyer_acc, buyer_avail) = if pool_surplus >= min_surplus {
                (pool_acc, pool_surplus)
            } else if hh_surplus >= min_surplus {
                (hh_acc.clone(), hh_surplus)
            } else {
                break;
            };

            let mut hull_spent = Milli::ZERO;
            let mut used_vendor = false;
            let mut diverted_alt = false;
            let mut used_fallback = false;

            for (frontier, selection) in frontier_choices {
                match selection {
                    VendorSelectionOutcome::Selected {
                        vendor_id,
                        part_price,
                        diverted_from_monopoly,
                    } => {
                        let eff_price = part_price;
                        let vacc = AccountId::NpcEco(format!("vendor:{vendor_id}"));
                        let cur_buyer_bal = world.ledger.balance(&buyer_acc);
                        if cur_buyer_bal < eff_price {
                            continue;
                        }
                        world.ledger.transfer(
                            buyer_acc.clone(),
                            vacc.clone(),
                            eff_price,
                            format!(
                                "civilian_ship_component:{}:{vendor_id}",
                                sector.spec(&data)["label_zh"].as_str().unwrap()
                            ),
                            None,
                        )?;
                        hull_spent += eff_price;
                        used_vendor = true;
                        if diverted_from_monopoly {
                            diverted_alt = true;
                        }

                        if let Some(v) =
                            world.contracts.patent_ecosystem.vendors.get_mut(&vendor_id)
                        {
                            v.monthly_revenue_acc += eff_price;
                            v.monthly_civilian_orders_acc += 1;
                        }

                        settle_listing_royalty_on_hull_part(
                            world, &pid, &vendor_id, frontier, &vacc,
                        )?;
                    }
                    VendorSelectionOutcome::DomesticBaselineFallback { fallback_cost } => {
                        let cur_buyer_bal = world.ledger.balance(&buyer_acc);
                        let actual_pay = fallback_cost.min(cur_buyer_bal);
                        if actual_pay.raw() > 0 && buyer_acc != hh_acc {
                            world.ledger.transfer(
                                buyer_acc.clone(),
                                hh_acc.clone(),
                                actual_pay,
                                format!("domestic_baseline_fallback:{}", frontier.as_str()),
                                None,
                            )?;
                            hull_spent += actual_pay;
                        }
                        used_fallback = true;
                    }
                }
            }

            let wage = assembly_wage_cfg.min(buyer_avail.saturating_sub_milli(hull_spent));
            if wage.raw() > 0 && buyer_acc != hh_acc && world.ledger.balance(&buyer_acc) >= wage {
                world.ledger.transfer(
                    buyer_acc,
                    hh_acc,
                    wage,
                    "civilian_shipyard_assembly_wages",
                    None,
                )?;
                hull_spent += wage;
            }

            if used_vendor || used_fallback {
                if let Some(st) = world
                    .contracts
                    .patent_ecosystem
                    .civilian_demand
                    .by_polity
                    .get_mut(&pid)
                {
                    st.in_build_batches.push(CivilianInBuildBatch {
                        sector,
                        hulls: 1,
                        months_remaining: build_months_cfg,
                    });
                    st.last_month_hulls_ordered += 1;
                    st.cumulative_hulls_built += 1;
                    st.last_month_private_spend += hull_spent;
                    if used_vendor {
                        st.last_month_vendor_sourced_hulls += 1;
                    }
                    if diverted_alt {
                        st.last_month_alt_lineage_diverted_hulls += 1;
                        st.cumulative_alt_lineage_hulls += 1;
                    }
                    if used_fallback {
                        st.last_month_domestic_fallback_hulls += 1;
                        st.cumulative_domestic_fallback_hulls += 1;
                    }
                }
            }
        }
    }

    Ok(notes)
}

trait MilliSatSub {
    fn saturating_sub_milli(self, rhs: Milli) -> Milli;
}

impl MilliSatSub for Milli {
    #[inline]
    fn saturating_sub_milli(self, rhs: Milli) -> Milli {
        (self - rhs).max(Milli::ZERO)
    }
}

enum VendorSelectionOutcome {
    Selected {
        vendor_id: String,
        part_price: Milli,
        diverted_from_monopoly: bool,
    },
    DomesticBaselineFallback {
        fallback_cost: Milli,
    },
}

fn select_vendor_for_polity_build_with_data(
    world: &WorldV2,
    data: &Arc<CompiledV2Data>,
    polity_id: &str,
    frontier: TechFrontier,
    slot_salt: usize,
) -> VendorSelectionOutcome {
    let book = &world.contracts.patent_ecosystem;
    let mut candidates = Vec::new();
    for v in book.vendors.values() {
        if !v.serves_frontier(frontier) {
            continue;
        }
        let cur_domain_idx = candidates.len();
        let owner_host_pid = v
            .equity_holder_corp
            .as_ref()
            .and_then(|cid| world.corps.get(cid))
            .map(|c| c.host_polity_id.as_str());
        let is_foreign_to_owner = owner_host_pid.is_some_and(|hp| hp != polity_id);
        let is_foreign_to_vendor = v.home_polity_id != polity_id;
        let at_war = is_foreign_to_vendor
            && matches!(
                world
                    .polities
                    .get(polity_id)
                    .and_then(|p| p.diplomacy.get(&v.home_polity_id)),
                Some(DiplomaticState::War { .. })
            );
        candidates.push(json!({
            "id": v.id,
            "is_full_buyout": v.is_full_buyout(),
            "blocked": (v.embargo_foreign && (is_foreign_to_owner || is_foreign_to_vendor)) || at_war,
            "base_part_price_milli": v.base_part_price.raw(),
            "tech_gen": v.tech_gen,
            "is_primary": v.primary_frontier==frontier,
            "is_foreign_to_owner": is_foreign_to_owner,
            "domain_idx": cur_domain_idx,
        }));
    }
    let margin = book
        .polity_innovation_climate
        .get(polity_id)
        .filter(|cl| cl.monopoly_neglected_frontiers.contains(&frontier))
        .map(|cl| cl.neglect_margin_bonus_bp)
        .unwrap_or(0);
    let out = rule(
        data,
        "evaluate_civilian_demand_and_vendor_choice",
        json!({
            "mode": "choice",
            "vendors": candidates,
            "slot_salt": slot_salt,
            "polity_last_byte": polity_id.as_bytes().last().copied().unwrap_or_default(),
            "neglect_margin_bonus_bp": margin,
        }),
    );
    if flag(&out, "use_fallback") {
        VendorSelectionOutcome::DomesticBaselineFallback {
            fallback_cost: Milli(num(&out, "fallback_cost_milli")),
        }
    } else {
        VendorSelectionOutcome::Selected {
            vendor_id: out["vendor_id"].as_str().unwrap().to_owned(),
            part_price: Milli(num(&out, "eff_price_milli")),
            diverted_from_monopoly: flag(&out, "diverted_from_monopoly"),
        }
    }
}

fn settle_listing_royalty_on_hull_part(
    world: &mut WorldV2,
    polity_id: &str,
    vendor_id: &str,
    frontier: TechFrontier,
    vendor_acc: &AccountId,
) -> Result<(), CoreError> {
    let pub_gen = world
        .contracts
        .patent_ecosystem
        .public_pool_gen
        .get(&frontier)
        .copied()
        .unwrap_or(1);

    let matching_listing_id = world
        .contracts
        .patent_ecosystem
        .listings
        .values()
        .filter(|l| {
            l.active
                && !l.in_public_pool
                && l.frontier == frontier
                && l.tech_gen > pub_gen
                && l.per_hull_royalty.raw() > 0
                && l.regional_polity_id
                    .as_deref()
                    .map_or(true, |rp| rp == polity_id)
        })
        .max_by_key(|l| l.tech_gen)
        .map(|l| l.id.clone());

    let Some(lid) = matching_listing_id else {
        return Ok(());
    };

    let (owner_corp_id, owner_house_opt, royalty) = {
        let l = &world.contracts.patent_ecosystem.listings[&lid];
        (
            l.owner_corp_id.clone(),
            l.owner_house_id.clone(),
            l.per_hull_royalty,
        )
    };

    let v_bal = world.ledger.balance(vendor_acc);
    let pay = royalty.min(
        (v_bal - Milli::from_int(param(world.data(), "vendor_royalty_cash_floor_cr")))
            .max(Milli::ZERO),
    );
    if pay.raw() <= 0 {
        return Ok(());
    }

    if let Some(hid) = owner_house_opt {
        let house_alive = world
            .governance
            .voyager_book
            .charters
            .get(&hid)
            .is_some_and(|r| {
                !matches!(
                    r.state,
                    crate::v2::voyagers::VoyageCharterStage::Dissolved { .. }
                )
            });
        if !house_alive {
            return Ok(());
        }
        world.ledger.transfer(
            vendor_acc.clone(),
            AccountId::NobleHouse(hid),
            pay,
            format!("voyager_patent_per_hull_royalty:{lid}:{vendor_id}"),
            None,
        )?;
        if let Some(l) = world.contracts.patent_ecosystem.listings.get_mut(&lid) {
            l.licensed_entities.insert(format!("vendor:{vendor_id}"));
            l.hulls_royalty_collected += 1;
            l.last_month_royalties += pay;
            l.total_royalties_earned += pay;
        }
        if let Some(v) = world.contracts.patent_ecosystem.vendors.get_mut(vendor_id) {
            v.monthly_royalty_paid_acc += pay;
        }
        return Ok(());
    }

    world.ledger.transfer(
        vendor_acc.clone(),
        AccountId::Corp(owner_corp_id.clone()),
        pay,
        format!("patent_per_hull_royalty:{lid}:{vendor_id}"),
        None,
    )?;

    if let Some(l) = world.contracts.patent_ecosystem.listings.get_mut(&lid) {
        l.licensed_entities.insert(format!("vendor:{vendor_id}"));
        l.hulls_royalty_collected += 1;
        l.last_month_royalties += pay;
        l.total_royalties_earned += pay;
    }
    if let Some(v) = world.contracts.patent_ecosystem.vendors.get_mut(vendor_id) {
        v.monthly_royalty_paid_acc += pay;
    }
    if let Some(c) = world.corps.get_mut(&owner_corp_id) {
        c.monthly_revenue_acc += pay;
        c.science
            .maintenance_summary
            .last_month_passive_other_revenue += pay;
        c.science.royalties_this_month += pay;
    }
    world
        .contracts
        .patent_ecosystem
        .last_month_patent_royalties_to_corp += pay;
    world
        .contracts
        .patent_ecosystem
        .cumulative_patent_royalties_to_corp += pay;
    *world
        .contracts
        .patent_ecosystem
        .last_month_patent_royalties_by_corp
        .entry(owner_corp_id.clone())
        .or_insert(Milli::ZERO) += pay;
    *world
        .contracts
        .patent_ecosystem
        .cumulative_patent_royalties_by_corp
        .entry(owner_corp_id.clone())
        .or_insert(Milli::ZERO) += pay;

    Ok(())
}

fn evaluate_single_vendor_pnl_lua(
    world: &WorldV2,
    data: &Arc<CompiledV2Data>,
    thresholds: &[i64; 5],
    best_obs_by_frontier: &BTreeMap<TechFrontier, Option<i64>>,
    vid: &str,
    home_pid: &str,
) -> Value {
    let v = &world.contracts.patent_ecosystem.vendors[vid];
    let vacc = v.account_id();
    let cl = world
        .contracts
        .patent_ecosystem
        .polity_innovation_climate
        .get(home_pid);
    let observed = best_obs_by_frontier
        .get(&v.primary_frontier)
        .copied()
        .flatten();
    let share = param(
        data,
        if v.is_full_buyout() {
            "vendor_buyout_focus_bp"
        } else if v.secondary_frontier.is_some() {
            "vendor_dual_domain_focus_bp"
        } else {
            "vendor_single_domain_focus_bp"
        },
    ) as u16;
    rule(
        data,
        "evaluate_vendor_quotes_pnl_and_antimonopoly",
        json!({
            "mode": "pnl",
            "thresholds": thresholds,
            "revenue_milli": v.monthly_revenue_acc.raw(),
            "vendor_cash_milli": world.ledger.balance(&vacc).raw(),
            "royalties_paid_milli": v.monthly_royalty_paid_acc.raw(),
            "effective_tax_bp": cl.map(|c| c.effective_tax_bp),
            "corp_equity_bp": v.corp_equity_bp,
            "rd_reinvest_bp": v.rd_reinvest_bp,
            "is_neglected_niche": cl.is_some_and(|c| c.monopoly_neglected_frontiers.contains(&v.primary_frontier)),
            "has_holder_corp": v.equity_holder_corp.is_some(),
            "has_climate": cl.is_some(),
            "climate_private_rd_eff_bp": cl.map(|c| c.private_rd_efficiency_bp),
            "climate_basic_sci_bp": cl.map(|c| c.basic_science_foundation_bp),
            "has_secondary_frontier": v.secondary_frontier.is_some(),
            "next_cumulative_orders": v.cumulative_civilian_orders.saturating_add(u64::from(v.monthly_civilian_orders_acc)),
            "civ_orders": v.monthly_civilian_orders_acc,
            "tech_gen": v.tech_gen,
            "mil_spec_gen": v.mil_spec_gen,
            "cur_fom_bp": v.figure_of_merit_bp,
            "prev_ceiling_bp": v.achievable_ceiling_bp,
            "prev_rd_progress_milli": v.rd_progress.raw(),
            "spec_cap_bp": world.rules_cfg.rd_specialist_ceiling_bp,
            "gen_cap_bp": world.rules_cfg.rd_generalist_ceiling_bp,
            "has_galactic_probes": observed.is_some(),
            "galactic_best_ok_y_bp": observed,
            "focus_lut_bp": focus_lut(world.try_luts(), share),
        }),
    )
}

fn commit_single_vendor_pnl_month(
    world: &mut WorldV2,
    data: &Arc<CompiledV2Data>,
    vid: &str,
    home_pid: &str,
    pnl: &Value,
    notes: &mut Vec<String>,
) -> Result<(), CoreError> {
    let (vname, vacc, rev, civ_orders, equity_bp, holder_corp, primary_f) = {
        let v = &world.contracts.patent_ecosystem.vendors[vid];
        (
            v.name.clone(),
            v.account_id(),
            v.monthly_revenue_acc,
            v.monthly_civilian_orders_acc,
            v.corp_equity_bp,
            v.equity_holder_corp.clone(),
            v.primary_frontier,
        )
    };
    let hh_acc = AccountId::Households(home_pid.to_string());
    let pol_acc = AccountId::Polity(home_pid.to_string());

    let opex_paid = Milli(num(pnl, "opex_paid_milli"));
    if opex_paid.raw() > 0 {
        world.ledger.transfer(
            vacc.clone(),
            hh_acc.clone(),
            opex_paid,
            format!("vendor_manufacturing_payroll:{vid}"),
            None,
        )?;
    }

    let tax_paid = Milli(num(pnl, "tax_paid_milli"));
    if tax_paid.raw() > 0 {
        world.ledger.transfer(
            vacc.clone(),
            pol_acc,
            tax_paid,
            format!("vendor_corporate_tax:{vid}"),
            None,
        )?;
        if let Some(pol) = world.polities.get_mut(home_pid) {
            pol.last_monthly_tax_revenue += tax_paid;
        }
    }

    let net_profit = Milli(num(pnl, "net_profit_milli"));
    let rd_spend = Milli(num(pnl, "rd_spend_milli"));
    if rd_spend.raw() > 0 {
        world.ledger.transfer(
            vacc.clone(),
            hh_acc.clone(),
            rd_spend,
            format!("vendor_specialized_rd_payroll:{vid}"),
            None,
        )?;
    }

    let founder_div = Milli(num(pnl, "founder_div_milli"));
    let want_corp_div = Milli(num(pnl, "corp_div_milli"));
    let div_pool = founder_div + want_corp_div;
    let mut corp_div_paid = Milli::ZERO;
    if div_pool.raw() > 0 {
        if equity_bp > 0 {
            if let Some(ref cid) = holder_corp {
                if want_corp_div.raw() > 0 {
                    world.ledger.transfer(
                        vacc.clone(),
                        AccountId::Corp(cid.clone()),
                        want_corp_div,
                        format!("vendor_equity_dividend:{vid}:{equity_bp}bp"),
                        None,
                    )?;
                    corp_div_paid = want_corp_div;
                    if let Some(c) = world.corps.get_mut(cid) {
                        c.monthly_revenue_acc += want_corp_div;
                        c.science
                            .maintenance_summary
                            .last_month_passive_other_revenue += want_corp_div;
                    }
                    world
                        .contracts
                        .patent_ecosystem
                        .last_month_vendor_dividends_to_corp += want_corp_div;
                    world
                        .contracts
                        .patent_ecosystem
                        .cumulative_vendor_dividends_to_corp += want_corp_div;
                }
            }
        }
        if founder_div.raw() > 0 {
            world.ledger.transfer(
                vacc,
                hh_acc,
                founder_div,
                format!("vendor_private_founder_dividend:{vid}"),
                None,
            )?;
        }
    }

    let mut upgraded_to: Option<(u8, i64)> = None;
    if let Some(v) = world.contracts.patent_ecosystem.vendors.get_mut(vid) {
        v.last_month_revenue = rev;
        v.last_month_net_profit = net_profit;
        v.last_month_rd_spend = rd_spend;
        v.last_month_civilian_orders = civ_orders;
        v.last_month_corp_dividend = corp_div_paid;
        v.cumulative_civilian_orders += civ_orders as u64;
        v.cumulative_rd_spend += rd_spend;
        v.cumulative_corp_dividends += corp_div_paid;
        v.monthly_revenue_acc = Milli::ZERO;
        v.monthly_royalty_paid_acc = Milli::ZERO;
        v.monthly_civilian_orders_acc = 0;

        v.achievable_ceiling_bp = num(pnl, "achievable_ceiling_bp");
        v.figure_of_merit_bp = num(pnl, "next_fom_bp");
        v.tech_gen = num(pnl, "next_gen") as u8;
        v.mil_spec_gen = num(pnl, "next_mil_spec_gen") as u8;
        v.rd_progress = Milli(num(pnl, "rd_progress_milli"));
        if flag(pnl, "upgraded") {
            upgraded_to = Some((v.tech_gen, v.figure_of_merit_bp));
        }
    }

    if let Some((new_gen, fom_bp)) = upgraded_to {
        for lic in &mut world.contracts.patent_ecosystem.corp_vendor_licenses {
            if lic.vendor_id == vid
                && lic.active
                && matches!(
                    lic.mode,
                    VendorLicenseMode::PerHull | VendorLicenseMode::Exclusive
                )
            {
                lic.licensed_gen = lic.licensed_gen.max(new_gen);
            }
        }
        notes.push(format!(
            "专精部件商达标定代：「{vname}」凭高专注迭代与民船实装飞轮将「{}」物理指标推升至 {}.{:02}x，晋升 Gen.{new_gen}！",
            primary_f.label_with_data(data),
            fom_bp / 10_000,
            (fom_bp % 10_000) / 100,
        ));
    }
    Ok(())
}

fn settle_vendors_pnl_rd_and_dividends_month(
    world: &mut WorldV2,
) -> Result<Vec<String>, CoreError> {
    let data = world.data_arc();
    let thresholds = resolve_world_rd_gen_thresholds_bp(world);
    let mut notes = Vec::new();
    let vendor_ids: Vec<String> = world
        .contracts
        .patent_ecosystem
        .vendors
        .keys()
        .cloned()
        .collect();

    let best_obs_by_frontier: BTreeMap<TechFrontier, Option<i64>> = TechFrontier::ALL
        .into_iter()
        .map(|f| {
            (
                f,
                best_observation(
                    &data,
                    world.corps.values(),
                    corp_science::cosmic_domain_for_frontier(f),
                ),
            )
        })
        .collect();

    let all_homes_alive = vendor_ids.iter().all(|vid| {
        let hp = &world.contracts.patent_ecosystem.vendors[vid].home_polity_id;
        world.polities.get(hp).is_some_and(|p| !p.defeated)
    });

    if all_homes_alive && vendor_ids.len() >= 2 {
        let evaluated: Vec<(String, String, Value)> =
            crate::v2::daily_pool::daily_par_map(&vendor_ids, |vid| {
                let home_pid = world.contracts.patent_ecosystem.vendors[vid]
                    .home_polity_id
                    .clone();
                let pnl = evaluate_single_vendor_pnl_lua(
                    &*world,
                    &data,
                    &thresholds,
                    &best_obs_by_frontier,
                    vid,
                    &home_pid,
                );
                (vid.clone(), home_pid, pnl)
            });
        for (vid, home_pid, pnl) in evaluated {
            commit_single_vendor_pnl_month(world, &data, &vid, &home_pid, &pnl, &mut notes)?;
        }
        return Ok(notes);
    }

    for vid in vendor_ids {
        let (home_pid, holder_corp) = {
            let v = &world.contracts.patent_ecosystem.vendors[&vid];
            (v.home_polity_id.clone(), v.equity_holder_corp.clone())
        };
        let home_pid = if world.polities.get(&home_pid).is_some_and(|p| !p.defeated) {
            home_pid
        } else {
            let fallback = holder_corp
                .as_ref()
                .and_then(|cid| world.corps.get(cid))
                .map(|c| c.host_polity_id.clone())
                .filter(|pid| world.polities.get(pid).is_some_and(|p| !p.defeated))
                .or_else(|| {
                    world
                        .polities
                        .values()
                        .filter(|p| {
                            !p.defeated && !crate::v2::wild_factions::is_non_civilized_polity(&p.id)
                        })
                        .min_by(|a, b| {
                            let ba = world
                                .ledger
                                .balance(&AccountId::Households(a.id.clone()))
                                .raw();
                            let bb = world
                                .ledger
                                .balance(&AccountId::Households(b.id.clone()))
                                .raw();
                            ba.cmp(&bb).then_with(|| a.id.cmp(&b.id))
                        })
                        .map(|p| p.id.clone())
                })
                .unwrap_or(home_pid);
            if let Some(v) = world.contracts.patent_ecosystem.vendors.get_mut(&vid) {
                v.home_polity_id = fallback.clone();
            }
            fallback
        };

        let pnl = evaluate_single_vendor_pnl_lua(
            world,
            &data,
            &thresholds,
            &best_obs_by_frontier,
            &vid,
            &home_pid,
        );
        commit_single_vendor_pnl_month(world, &data, &vid, &home_pid, &pnl, &mut notes)?;
    }

    Ok(notes)
}

fn settle_imperial_anti_monopoly_levy_month(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    let data = world.data_arc();
    let mut notes = Vec::new();
    let buyout_corps: Vec<(String, String, i64)> = world
        .corps
        .iter()
        .filter_map(|(cid, c)| {
            let buyout_count = world
                .contracts
                .patent_ecosystem
                .vendors
                .values()
                .filter(|v| {
                    v.is_full_buyout() && v.equity_holder_corp.as_deref() == Some(cid.as_str())
                })
                .count() as i64;
            (buyout_count > 0).then(|| (cid.clone(), c.host_polity_id.clone(), buyout_count))
        })
        .collect();

    if buyout_corps.is_empty() {
        return Ok(notes);
    }

    let evaluated: Vec<(String, String, i64, Milli)> = if buyout_corps.len() >= 2 {
        crate::v2::daily_pool::daily_par_map(&buyout_corps, |(cid, host_pid, buyout_count)| {
            let levy = rule(
                &data,
                "evaluate_vendor_quotes_pnl_and_antimonopoly",
                json!({"mode":"anti_monopoly_levy","buyout_count":*buyout_count}),
            );
            (
                cid.clone(),
                host_pid.clone(),
                *buyout_count,
                Milli(num(&levy, "want_levy_milli")),
            )
        })
    } else {
        buyout_corps
            .into_iter()
            .map(|(cid, host_pid, buyout_count)| {
                let levy = rule(
                    &data,
                    "evaluate_vendor_quotes_pnl_and_antimonopoly",
                    json!({"mode":"anti_monopoly_levy","buyout_count":buyout_count}),
                );
                (cid, host_pid, buyout_count, Milli(num(&levy, "want_levy_milli")))
            })
            .collect()
    };

    for (cid, host_pid, buyout_count, want_levy) in evaluated {
        let corp_acc = AccountId::Corp(cid);
        let paid = want_levy.min(world.ledger.balance(&corp_acc));
        if paid.raw() > 0 {
            world.ledger.transfer(
                corp_acc,
                AccountId::Polity(host_pid.clone()),
                paid,
                format!("imperial_anti_monopoly_levy:{buyout_count}_vendors"),
                None,
            )?;
            if let Some(pol) = world.polities.get_mut(&host_pid) {
                pol.last_monthly_tax_revenue += paid;
                pol.last_player_corp_tax += paid;
            }
            world
                .contracts
                .patent_ecosystem
                .last_month_anti_monopoly_levy += paid;
            world
                .contracts
                .patent_ecosystem
                .cumulative_anti_monopoly_levy += paid;
            notes.push(format!(
                "皇室反垄断特别税：全资吞并 {buyout_count} 家跨国部件商，本月向帝国国库实缴反垄断税 {}",
                fmt_milli(paid)
            ));
        }
    }

    Ok(notes)
}

// ============================= 9. Pure-Rust SeatView Projection =============================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewFrontierStatus {
    pub id: String,
    pub label_zh: String,
    pub active: bool,
    pub corp_own_gen: u8,
    pub corp_effective_gen: u8,
    pub galactic_frontier_gen: u8,
    pub public_pool_gen: u8,
    pub progress: Milli,
    pub work_required: Milli,
    pub progress_pct: u32,
    pub domestic_fallback_name_zh: String,
    pub domestic_fallback_efficiency_bp: u16,
    pub independent_lineage_count: u8,
    pub stalled_last_month: bool,
    #[serde(default = "default_fom_10000")]
    pub figure_of_merit_bp: i64,
    #[serde(default = "default_fom_10000")]
    pub effective_fom_bp: i64,
    #[serde(default = "default_fom_10000")]
    pub achievable_ceiling_bp: i64,
    #[serde(default)]
    pub achievable_ceiling_gen: u8,
    #[serde(default)]
    pub next_gen_threshold_bp: i64,
    #[serde(default)]
    pub focus_share_bp: u16,
    #[serde(default)]
    pub monthly_budget: Milli,
    #[serde(default)]
    pub empirical_samples: u32,
    #[serde(default)]
    pub route_id: String,
    #[serde(default)]
    pub route_zh: String,
    #[serde(default)]
    pub effective_route_zh: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewRdMultiplierTier {
    pub active_count: u8,
    pub org_multiplier: i64,
    pub projected_monthly_org_cost: Milli,
    pub is_golden_zone: bool,
    pub is_current: bool,
    #[serde(default)]
    pub focus_share_bp: u16,
    #[serde(default = "default_fom_10000")]
    pub achievable_ceiling_bp: i64,
    #[serde(default)]
    pub achievable_ceiling_gen: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewComponentVendor {
    pub id: String,
    pub name: String,
    pub home_polity_id: String,
    pub home_polity_name: String,
    pub primary_frontier: String,
    pub primary_frontier_zh: String,
    pub primary_lineage_id: String,
    pub primary_lineage_zh: String,
    pub secondary_frontier: Option<String>,
    pub secondary_frontier_zh: Option<String>,
    pub secondary_lineage_zh: Option<String>,
    pub tech_gen: u8,
    pub mil_spec_gen: u8,
    pub rd_progress_pct: u32,
    #[serde(default = "default_fom_10000")]
    pub figure_of_merit_bp: i64,
    #[serde(default = "default_fom_10000")]
    pub achievable_ceiling_bp: i64,
    pub rd_reinvest_bp: u16,
    pub cash_balance: Milli,
    pub enterprise_valuation: Milli,
    pub corp_equity_bp: u16,
    pub embargo_foreign: bool,
    pub can_license: bool,
    pub blocked_reason: Option<String>,
    pub volume_learning_mult_bp: i64,
    pub conglomerate_damping_bp: i64,
    pub quote_single_hull_fee: Milli,
    pub quote_per_hull_upfront: Milli,
    pub quote_per_hull_royalty: Milli,
    pub quote_exclusive_fee: Milli,
    pub quote_buy_15pct_cost: Milli,
    pub quote_buy_30pct_cost: Milli,
    pub quote_buy_49pct_cost: Milli,
    pub quote_buy_100pct_cost: Milli,
    pub last_month_revenue: Milli,
    pub last_month_net_profit: Milli,
    pub last_month_rd_spend: Milli,
    pub last_month_civilian_orders: u32,
    pub last_month_corp_dividend: Milli,
    pub cumulative_civilian_orders: u64,
    pub cumulative_corp_dividends: Milli,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewPublishedPatentListing {
    pub id: String,
    pub owner_corp_id: String,
    #[serde(default)]
    pub owner_house_id: Option<String>,
    #[serde(default)]
    pub owner_display_name: Option<String>,
    pub source_id: String,
    pub title: String,
    pub frontier: String,
    pub frontier_zh: String,
    pub tech_gen: u8,
    pub mode: String,
    pub mode_zh: String,
    pub upfront_fee: Milli,
    pub per_hull_royalty: Milli,
    pub active: bool,
    pub in_public_pool: bool,
    pub bought_out_by: Option<String>,
    pub licensee_count: u32,
    pub hulls_royalty_collected: u64,
    pub last_month_royalties: Milli,
    pub total_upfront_earned: Milli,
    pub total_royalties_earned: Milli,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewCorpVendorLicense {
    pub id: String,
    pub vendor_id: String,
    pub vendor_name: String,
    pub frontiers_zh: Vec<String>,
    pub licensed_gen: u8,
    pub mode: String,
    pub mode_zh: String,
    pub upfront_paid: Milli,
    pub per_hull_royalty: Milli,
    pub remaining_hulls: Option<u32>,
    pub total_royalties_paid: Milli,
    pub active: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewPolityCivilianDemand {
    pub polity_id: String,
    pub polity_name: String,
    pub target_total_hulls: u32,
    pub target_hauling_hulls: u32,
    pub target_mining_hulls: u32,
    pub target_solar_hulls: u32,
    pub target_survey_hulls: u32,
    pub active_civilian_hulls: u32,
    pub in_build_civilian_hulls: u32,
    pub net_open_demand: u32,
    pub last_month_hulls_ordered: u32,
    pub last_month_vendor_sourced_hulls: u32,
    pub last_month_alt_lineage_diverted_hulls: u32,
    pub last_month_domestic_fallback_hulls: u32,
    pub last_month_private_spend: Milli,
    pub cumulative_hulls_built: u64,
    pub cumulative_alt_lineage_hulls: u64,
    pub cumulative_domestic_fallback_hulls: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ViewPrivateInnovationClimate {
    pub polity_id: String,
    pub effective_tax_bp: u16,
    pub social_development_bp: u32,
    pub basic_science_foundation_bp: u32,
    pub private_capital_index_bp: u32,
    pub private_rd_efficiency_bp: i64,
    pub neglect_margin_bonus_bp: i64,
    pub monopoly_neglected_frontiers_zh: Vec<String>,
    pub last_month_venture_inflow: Milli,
    pub cumulative_venture_inflow: Milli,
    pub corp_forced_broad_rd: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ViewPatentEcosystem {
    pub active_frontiers: Vec<String>,
    pub monthly_budget_per_frontier: Milli,
    pub active_count: u8,
    pub org_cost_multiplier: i64,
    pub base_cost_sum: Milli,
    pub escalated_org_cost: Milli,
    pub frontier_maintenance_cost: Milli,
    pub total_monthly_required_cost: Milli,
    pub last_month_paid_rd_cost: Milli,
    pub stalled_frontiers_zh: Vec<String>,
    pub unlocked_keel_materials: Vec<String>,
    pub unlocked_keel_materials_zh: Vec<String>,
    pub multiplier_ladder: Vec<ViewRdMultiplierTier>,
    pub frontiers: Vec<ViewFrontierStatus>,
    pub vendors: Vec<ViewComponentVendor>,
    pub listings: Vec<ViewPublishedPatentListing>,
    pub corp_vendor_licenses: Vec<ViewCorpVendorLicense>,
    pub civilian_demand: Vec<ViewPolityCivilianDemand>,
    pub anti_monopoly_levy_per_vendor: Milli,
    pub last_month_anti_monopoly_levy: Milli,
    pub cumulative_anti_monopoly_levy: Milli,
    pub last_month_patent_royalties_to_corp: Milli,
    pub cumulative_patent_royalties_to_corp: Milli,
    pub last_month_vendor_dividends_to_corp: Milli,
    pub cumulative_vendor_dividends_to_corp: Milli,
    pub private_innovation_climate: ViewPrivateInnovationClimate,
}

pub fn project_patent_ecosystem(world: &WorldV2, seat: &Seat) -> ViewPatentEcosystem {
    let book = &world.contracts.patent_ecosystem;
    let data = world.data_arc();
    let resolved_thresholds = resolve_world_rd_gen_thresholds_bp(world);
    let thresholds = &resolved_thresholds;
    let gen_cap = world.rules_cfg.rd_generalist_ceiling_bp;
    let spec_cap = world.rules_cfg.rd_specialist_ceiling_bp;
    let resolved_host_corp = match seat {
        Seat::Corp { corp_id } => Some(corp_id.clone()),
        Seat::Lord { polity_id } => world.host_corp_id_for_polity(polity_id),
        Seat::System => Some(world.player_corp_id.clone()),
    };
    let corp_id: &String = resolved_host_corp.as_ref().unwrap_or(&world.player_corp_id);
    let fallback;
    let plan = match book.corp_rd_plans.get(corp_id) {
        Some(plan) => plan,
        None => {
            fallback = CorpFrontierRdPlan::for_corp(&data, corp_id);
            &fallback
        }
    };
    let quote = plan.quote_with_data(&data);

    let host_polity = world
        .corps
        .get(corp_id)
        .map(|c| c.host_polity_id.as_str())
        .unwrap_or(world.player_polity_id.as_str());
    let now_month = world.clock.month_index();

    let keels = book.keels(&data, corp_id, thresholds);
    let unlocked_keel_materials = keels
        .iter()
        .map(|k| match k {
            KeelMaterialTier::StandardSteel => "standard_steel".to_string(),
            KeelMaterialTier::CarbonNanoKeel => "carbon_nano_keel".to_string(),
            KeelMaterialTier::InertialGravityMesh => "inertial_gravity_mesh".to_string(),
        })
        .collect();
    let unlocked_keel_materials_zh = keels.iter().map(|k| k.label_zh().to_string()).collect();

    let ref_b = plan
        .monthly_budget_per_frontier
        .max(Milli::from_int(param(&data, "default_rd_budget_cr")));
    let mut multiplier_ladder = Vec::new();
    for n in 1u8..=(TechFrontier::ALL.len() as u8) {
        let share_bp = (10_000u32 / (n as u32)) as u16;
        let proj_cost = Milli(ref_b.raw().saturating_mul(n as i64));
        let proj_ceil = compute_domain_achievable_ceiling_bp_for_world(
            world,
            share_bp,
            ref_b,
            param(&data, "projection_samples") as u32,
            gen_cap,
            spec_cap,
        );
        let proj_gen = classify_gen_from_fom_bp(proj_ceil, thresholds);
        multiplier_ladder.push(ViewRdMultiplierTier {
            active_count: n,
            org_multiplier: 1,
            projected_monthly_org_cost: proj_cost,
            is_golden_zone: n <= 2,
            is_current: (quote.active_count as u8) == n,
            focus_share_bp: share_bp,
            achievable_ceiling_bp: proj_ceil,
            achievable_ceiling_gen: proj_gen,
        });
    }

    let frontiers = TechFrontier::ALL
        .into_iter()
        .map(|f| {
            let fp = plan
                .frontiers
                .get(&f)
                .cloned()
                .unwrap_or_else(|| CorpFrontierProgress::for_corp(f, &data, corp_id));
            let (def_rid, def_rzh) = f.default_route_with_data(&data, corp_id);
            let route_id = if fp.route_id.is_empty() {
                def_rid.to_string()
            } else {
                fp.route_id.clone()
            };
            let route_zh = if fp.route_zh.is_empty() {
                def_rzh.to_string()
            } else {
                fp.route_zh.clone()
            };
            let cur_fom = fp
                .figure_of_merit_bp
                .max(baseline_with_data(&data, fp.own_gen, thresholds));
            let own_gen = classify_gen_from_fom_bp(cur_fom, thresholds).max(fp.own_gen);
            let (eff_gen, eff_fom, _, eff_route_zh) =
                book.profile_with_data(&data, corp_id, f, thresholds);
            let b = plan.budget_for_frontier(f);
            let share_bp = plan.focus_share_for_frontier(f);
            let ceil_bp = if b > Milli::ZERO {
                compute_domain_achievable_ceiling_bp_for_world(
                    world,
                    share_bp,
                    b,
                    fp.empirical_samples,
                    gen_cap,
                    spec_cap,
                )
            } else {
                cur_fom
            };
            let ceil_gen = classify_gen_from_fom_bp(ceil_bp, thresholds);
            let cur_floor = if own_gen <= 1 {
                10_000
            } else {
                thresholds[(own_gen - 2) as usize]
            };
            let next_th = if own_gen >= MAX_TECH_GEN {
                spec_cap
            } else {
                thresholds[(own_gen - 1) as usize]
            };
            let span = (next_th - cur_floor).max(100);
            let prog_milli = Milli((cur_fom - cur_floor).max(0) * 1_000);
            let req_milli = Milli(span * 1_000);
            let pct = if own_gen >= MAX_TECH_GEN {
                100
            } else {
                (((cur_fom - cur_floor).max(0) * 100) / span).clamp(0, 100) as u32
            };
            let gal = book.galactic_frontier_gen.get(&f).copied().unwrap_or(2);
            let pub_g = book.public_pool_gen.get(&f).copied().unwrap_or(1);
            let lin_cnt = if book.vendors.is_empty() {
                2
            } else {
                book.vendors
                    .values()
                    .filter(|v| v.serves_frontier(f))
                    .count() as u8
            };
            ViewFrontierStatus {
                id: f.as_str().to_string(),
                label_zh: f.label_with_data(&data).to_string(),
                active: b > Milli::ZERO,
                corp_own_gen: own_gen,
                corp_effective_gen: eff_gen,
                galactic_frontier_gen: gal,
                public_pool_gen: pub_g,
                progress: prog_milli,
                work_required: req_milli,
                progress_pct: pct,
                domestic_fallback_name_zh: f.spec(&data)["domestic_fallback_name_zh"]
                    .as_str()
                    .unwrap()
                    .to_string(),
                domestic_fallback_efficiency_bp: param(&data, "domestic_fallback_efficiency_bp")
                    as u16,
                independent_lineage_count: lin_cnt,
                stalled_last_month: plan.last_month_stalled_frontiers.contains(&f),
                figure_of_merit_bp: cur_fom,
                effective_fom_bp: eff_fom,
                achievable_ceiling_bp: ceil_bp,
                achievable_ceiling_gen: ceil_gen,
                next_gen_threshold_bp: next_th,
                focus_share_bp: share_bp,
                monthly_budget: b,
                empirical_samples: fp.empirical_samples,
                route_id,
                route_zh,
                effective_route_zh: eff_route_zh,
            }
        })
        .collect();

    let vendors = book
        .vendors
        .values()
        .map(|v| {
            let cash = world.ledger.balance(&v.account_id());
            let vfom = v
                .figure_of_merit_bp
                .max(baseline_with_data(&data, v.tech_gen, thresholds));
            let cur_floor = if v.tech_gen <= 1 {
                10_000
            } else {
                thresholds[(v.tech_gen - 2) as usize]
            };
            let next_th = if v.tech_gen >= MAX_TECH_GEN {
                spec_cap
            } else {
                thresholds[(v.tech_gen - 1) as usize]
            };
            let span = (next_th - cur_floor).max(100);
            let pct = if v.tech_gen >= MAX_TECH_GEN {
                100
            } else {
                (((vfom - cur_floor).max(0) * 100) / span).clamp(0, 100) as u32
            };
            let home_name = world
                .polities
                .get(&v.home_polity_id)
                .map(|p| p.name.clone())
                .unwrap_or_else(|| v.home_polity_id.clone());
            let is_foreign = v.home_polity_id != host_polity;
            let at_war = is_foreign
                && matches!(
                    world
                        .polities
                        .get(host_polity)
                        .and_then(|p| p.diplomacy.get(&v.home_polity_id)),
                    Some(DiplomaticState::War { .. })
                );
            let corp_owns =
                v.is_full_buyout() && v.equity_holder_corp.as_deref() == Some(corp_id.as_str());
            let excl_blocked = v
                .exclusive_licensee_corp
                .as_deref()
                .is_some_and(|h| h != corp_id && now_month < v.exclusive_until_month);
            let blocked_reason = if !corp_owns && at_war {
                Some("母国交战禁运（可改签替代物理流派或用本国保底工艺）".to_string())
            } else if !corp_owns && v.embargo_foreign && is_foreign {
                Some("控股方出口禁运（可改签替代物理流派）".to_string())
            } else if excl_blocked {
                Some("他方排他独占期内".to_string())
            } else {
                None
            };
            let q = v.quotes(&data, corp_id, 0, cash);
            let q_single = Milli(num(&q, "single_hull_upfront_milli"));
            let q_ph_up = Milli(num(&q, "per_hull_upfront_milli"));
            let q_ph_roy = Milli(num(&q, "per_hull_royalty_milli"));
            let q_excl = Milli(num(&q, "exclusive_upfront_milli"));

            ViewComponentVendor {
                id: v.id.clone(),
                name: v.name.clone(),
                home_polity_id: v.home_polity_id.clone(),
                home_polity_name: home_name,
                primary_frontier: v.primary_frontier.as_str().to_string(),
                primary_frontier_zh: v.primary_frontier.label_with_data(&data).to_string(),
                primary_lineage_id: v.primary_lineage_id.clone(),
                primary_lineage_zh: v.primary_lineage_zh.clone(),
                secondary_frontier: v.secondary_frontier.map(|f| f.as_str().to_string()),
                secondary_frontier_zh: v
                    .secondary_frontier
                    .map(|f| f.label_with_data(&data).to_string()),
                secondary_lineage_zh: v.secondary_lineage_zh.clone(),
                tech_gen: v.tech_gen,
                mil_spec_gen: v.mil_spec_gen,
                rd_progress_pct: pct,
                figure_of_merit_bp: vfom,
                achievable_ceiling_bp: v.achievable_ceiling_bp.max(vfom),
                rd_reinvest_bp: v.rd_reinvest_bp,
                cash_balance: cash,
                enterprise_valuation: Milli(num(&q, "enterprise_valuation_milli")),
                corp_equity_bp: v.corp_equity_bp,
                embargo_foreign: v.embargo_foreign,
                can_license: blocked_reason.is_none(),
                blocked_reason,
                volume_learning_mult_bp: v.learning_with_data(&data),
                conglomerate_damping_bp: v.damping_with_data(&data),
                quote_single_hull_fee: q_single,
                quote_per_hull_upfront: q_ph_up,
                quote_per_hull_royalty: q_ph_roy,
                quote_exclusive_fee: q_excl,
                quote_buy_15pct_cost: v.equity_cost_with_data(&data, 1_500, cash),
                quote_buy_30pct_cost: v.equity_cost_with_data(&data, 3_000, cash),
                quote_buy_49pct_cost: v.equity_cost_with_data(&data, 4_900, cash),
                quote_buy_100pct_cost: v.equity_cost_with_data(&data, 10_000, cash),
                last_month_revenue: v.last_month_revenue,
                last_month_net_profit: v.last_month_net_profit,
                last_month_rd_spend: v.last_month_rd_spend,
                last_month_civilian_orders: v.last_month_civilian_orders,
                last_month_corp_dividend: v.last_month_corp_dividend,
                cumulative_civilian_orders: v.cumulative_civilian_orders,
                cumulative_corp_dividends: v.cumulative_corp_dividends,
            }
        })
        .collect();

    let listings = book
        .listings
        .values()
        .filter(|l| l.owner_corp_id == *corp_id)
        .map(|l| ViewPublishedPatentListing {
            id: l.id.clone(),
            owner_corp_id: l.owner_corp_id.clone(),
            owner_house_id: l.owner_house_id.clone(),
            owner_display_name: l.owner_display_name.clone(),
            source_id: l.source_id.clone(),
            title: l.title.clone(),
            frontier: l.frontier.as_str().to_string(),
            frontier_zh: l.frontier.label_with_data(&data).to_string(),
            tech_gen: l.tech_gen,
            mode: l.mode.as_str().to_string(),
            mode_zh: l.mode.label_zh().to_string(),
            upfront_fee: l.upfront_fee,
            per_hull_royalty: l.per_hull_royalty,
            active: l.active,
            in_public_pool: l.in_public_pool,
            bought_out_by: l.bought_out_by.clone(),
            licensee_count: l.licensed_entities.len() as u32,
            hulls_royalty_collected: l.hulls_royalty_collected,
            last_month_royalties: l.last_month_royalties,
            total_upfront_earned: l.total_upfront_earned,
            total_royalties_earned: l.total_royalties_earned,
        })
        .collect();

    let corp_vendor_licenses = book
        .corp_vendor_licenses
        .iter()
        .filter(|l| &l.corp_id == corp_id)
        .map(|l| ViewCorpVendorLicense {
            id: l.id.clone(),
            vendor_id: l.vendor_id.clone(),
            vendor_name: l.vendor_name.clone(),
            frontiers_zh: l
                .frontiers
                .iter()
                .map(|f| f.label_with_data(&data).to_string())
                .collect(),
            licensed_gen: l.licensed_gen,
            mode: l.mode.as_str().to_string(),
            mode_zh: l.mode.label_zh().to_string(),
            upfront_paid: l.upfront_paid,
            per_hull_royalty: l.per_hull_royalty,
            remaining_hulls: l.remaining_hulls,
            total_royalties_paid: l.total_royalties_paid,
            active: l.active,
        })
        .collect();

    let civilian_demand = book
        .civilian_demand
        .by_polity
        .values()
        .map(|st| {
            let pname = world
                .polities
                .get(&st.polity_id)
                .map(|p| p.name.clone())
                .unwrap_or_else(|| st.polity_id.clone());
            ViewPolityCivilianDemand {
                polity_id: st.polity_id.clone(),
                polity_name: pname,
                target_total_hulls: st.total_target_hulls(),
                target_hauling_hulls: st.target_hauling_hulls,
                target_mining_hulls: st.target_mining_hulls,
                target_solar_hulls: st.target_solar_hulls,
                target_survey_hulls: st.target_survey_hulls,
                active_civilian_hulls: st.active_civilian_hulls,
                in_build_civilian_hulls: st.in_build_hulls(),
                net_open_demand: st.last_month_net_demand,
                last_month_hulls_ordered: st.last_month_hulls_ordered,
                last_month_vendor_sourced_hulls: st.last_month_vendor_sourced_hulls,
                last_month_alt_lineage_diverted_hulls: st.last_month_alt_lineage_diverted_hulls,
                last_month_domestic_fallback_hulls: st.last_month_domestic_fallback_hulls,
                last_month_private_spend: st.last_month_private_spend,
                cumulative_hulls_built: st.cumulative_hulls_built,
                cumulative_alt_lineage_hulls: st.cumulative_alt_lineage_hulls,
                cumulative_domestic_fallback_hulls: st.cumulative_domestic_fallback_hulls,
            }
        })
        .collect();

    let climate_src = book
        .polity_innovation_climate
        .get(host_polity)
        .cloned()
        .unwrap_or_else(|| {
            compute_polity_private_innovation_climate(world, host_polity, Milli::ZERO)
        });
    let private_innovation_climate = ViewPrivateInnovationClimate {
        polity_id: climate_src.polity_id,
        effective_tax_bp: climate_src.effective_tax_bp,
        social_development_bp: climate_src.social_development_bp,
        basic_science_foundation_bp: climate_src.basic_science_foundation_bp,
        private_capital_index_bp: climate_src.private_capital_index_bp,
        private_rd_efficiency_bp: climate_src.private_rd_efficiency_bp,
        neglect_margin_bonus_bp: climate_src.neglect_margin_bonus_bp,
        monopoly_neglected_frontiers_zh: climate_src
            .monopoly_neglected_frontiers
            .iter()
            .map(|f| f.label_with_data(&data).to_string())
            .collect(),
        last_month_venture_inflow: climate_src.last_month_venture_inflow,
        cumulative_venture_inflow: climate_src.cumulative_venture_inflow,
        corp_forced_broad_rd: climate_src.corp_forced_broad_rd,
    };

    ViewPatentEcosystem {
        active_frontiers: plan
            .active_frontiers
            .iter()
            .map(|f| f.as_str().to_string())
            .collect(),
        monthly_budget_per_frontier: plan.monthly_budget_per_frontier,
        active_count: quote.active_count as u8,
        org_cost_multiplier: quote.org_multiplier,
        base_cost_sum: quote.base_cost_sum,
        escalated_org_cost: quote.escalated_org_cost,
        frontier_maintenance_cost: quote.frontier_maintenance_cost,
        total_monthly_required_cost: quote.total_monthly_required,
        last_month_paid_rd_cost: plan.last_month_paid_cost,
        stalled_frontiers_zh: plan
            .last_month_stalled_frontiers
            .iter()
            .map(|f| f.label_with_data(&data).to_string())
            .collect(),
        unlocked_keel_materials,
        unlocked_keel_materials_zh,
        multiplier_ladder,
        frontiers,
        vendors,
        listings,
        corp_vendor_licenses,
        civilian_demand,
        anti_monopoly_levy_per_vendor: Milli::from_int(param(
            &data,
            "anti_monopoly_levy_per_vendor_cr",
        )),
        last_month_anti_monopoly_levy: book.last_month_anti_monopoly_levy,
        cumulative_anti_monopoly_levy: book.cumulative_anti_monopoly_levy,
        last_month_patent_royalties_to_corp: book
            .last_month_patent_royalties_by_corp
            .get(corp_id)
            .copied()
            .unwrap_or(Milli::ZERO),
        cumulative_patent_royalties_to_corp: book
            .cumulative_patent_royalties_by_corp
            .get(corp_id)
            .copied()
            .unwrap_or(Milli::ZERO),
        last_month_vendor_dividends_to_corp: book.last_month_vendor_dividends_to_corp,
        cumulative_vendor_dividends_to_corp: book.cumulative_vendor_dividends_to_corp,
        private_innovation_climate,
    }
}

// ============================= 10. Authoritative Unit Tests =============================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::v2::ai::V2AiWeights;
    use crate::v2::engine::{apply_command, new_world_v2, step_day_v2};
    use crate::v2::types::{
        CommandEnvelope, GalaxySpec, SeatCommand, V2RulesConfig, DAYS_PER_MONTH_V2,
    };

    fn make_test_world() -> WorldV2 {
        let spec = GalaxySpec {
            map_seed: "patent_eco_phase2_seed".into(),
            system_count: 48,
            empire_count: 4,
            use_static_test_map: false,
        };
        new_world_v2(
            "room_patent_eco".into(),
            &spec,
            "星穹皇室".into(),
            "天工总装船厂".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .expect("new_world_v2 should succeed")
    }

    fn exec_corp_cmd(world: &mut WorldV2, seq: u64, cmd: SeatCommand) -> String {
        let env = CommandEnvelope {
            room_id: world.room_id.clone(),
            server_seq: seq,
            seat: Seat::Corp {
                corp_id: world.player_corp_id.clone(),
            },
            nonce: seq,
            target_day: Some(world.clock.day),
            cmd,
        };
        let rec = apply_command(world, &env);
        assert!(rec.ok, "corp command failed: {}", rec.message);
        world
            .ledger
            .verify_invariants()
            .expect("SFC invariants after command");
        rec.message
    }

    #[test]
    fn active_bundle_controls_vendor_catalog_quotes_research_climate_and_cash_flows() {
        use crate::v2::policy_host::{PolicyHost, V2LuaPolicyHost};
        let mut w = make_test_world();
        let cid = w.player_corp_id.clone();
        let pid = w.player_polity_id.clone();
        let vid = "tianshu_lattice";
        let seat = Seat::Corp {
            corp_id: cid.clone(),
        };
        let before = project_patent_ecosystem(&w, &seat);
        let initial = before.vendors.iter().find(|v| v.id == vid).unwrap();
        let external = w.ledger.cumulative_external_flow;
        let mut data = w.data().clone();
        let branch = &mut data.merged_json_root["shipbuilding"]["vendors_and_regional_yards"];
        branch["vendor_seeds"][0]["name_zh"] = json!("实测部件商");
        branch["patent_ecosystem"]["license_per_hull_upfront_per_gen_cr"] = json!(9);
        branch["patent_ecosystem"]["valuation_per_gen_bonus_cr"] = json!(700);
        branch["patent_ecosystem"]["anti_monopoly_levy_per_vendor_cr"] = json!(17);
        branch["patent_ecosystem"]["civilian_max_monthly_orders"] = json!(0);
        branch["patent_ecosystem"]["vendor_opex_bp"] = json!(10_000);
        branch["innovation_climate"]["min_private_capital_bp"] = json!(14_000);
        let script = data
            .lua_sources
            .get_mut("science/vendors_and_regional.lua")
            .unwrap();
        *script = script
            .replace("next_fom_bp = next_fom,", "next_fom_bp = next_fom + 7,")
            .replace("raw_ceiling_bp = ceil_bp,", "raw_ceiling_bp = 12345,")
            .replace("samples_add = samples_add,", "samples_add = 19,")
            .replace("sku_tuning_bp = sku_tune,", "sku_tuning_bp = 6101,");
        data.bundle_hash.push_str("-vendor-override");
        let data = Arc::new(data);
        let host = V2LuaPolicyHost::compile_and_bake(data.clone()).unwrap();
        w.bundle_hash = data.bundle_hash.clone();
        w.bind_runtime(data, host.luts());
        // Recreate only the test catalog against the same funded accounts.
        w.contracts.patent_ecosystem.vendors.clear();
        ensure_patent_ecosystem_initialized(&mut w);
        let after = project_patent_ecosystem(&w, &seat);
        let quote = after.vendors.iter().find(|v| v.id == vid).unwrap();
        assert_eq!(w.contracts.patent_ecosystem.vendors[vid].name, "实测部件商");
        assert_eq!(quote.quote_per_hull_upfront, Milli::from_int(18));
        assert_ne!(quote.quote_buy_15pct_cost, initial.quote_buy_15pct_cost);
        let acc = AccountId::Corp(cid.clone());
        let balance = w.ledger.balance(&acc);
        license_vendor_patent(&mut w, &cid, vid.into(), "per_hull".into()).unwrap();
        assert_eq!(
            balance - w.ledger.balance(&acc),
            quote.quote_per_hull_upfront
        );
        // The upfront payment changes vendor cash and therefore the equity valuation.
        let licensed = project_patent_ecosystem(&w, &seat);
        let equity = licensed
            .vendors
            .iter()
            .find(|v| v.id == vid)
            .unwrap()
            .quote_buy_15pct_cost;
        assert_ne!(equity, quote.quote_buy_15pct_cost);
        let balance = w.ledger.balance(&acc);
        acquire_vendor_equity(&mut w, &cid, vid.into(), 1_500).unwrap();
        assert_eq!(balance - w.ledger.balance(&acc), equity);
        let f = TechFrontier::KeelGravityMaterials;
        assert_eq!(
            w.corps[&cid].science.components["comp_frontier_keel_gravity_materials_gen2"].tuning_bp,
            6101
        );
        set_active_rd_frontiers(&mut w, &cid, vec![f.slug().into()], Milli::from_int(100)).unwrap();
        let fp = &w.contracts.patent_ecosystem.corp_rd_plans[&cid].frontiers[&f];
        assert_eq!(fp.achievable_ceiling_bp, 12345);
        let samples = fp.empirical_samples;
        on_science_probe_observed(
            &mut w,
            &cid,
            corp_science::cosmic_domain_for_frontier(f),
            11000,
            10000,
            0,
            1,
        );
        assert_eq!(
            w.contracts.patent_ecosystem.corp_rd_plans[&cid].frontiers[&f].empirical_samples,
            samples + 19
        );
        settle_patent_ecosystem_month(&mut w).unwrap();
        let book = &w.contracts.patent_ecosystem;
        assert!(book.polity_innovation_climate[&pid].private_capital_index_bp >= 14_000);
        assert_eq!(
            book.civilian_demand.by_polity[&pid].last_month_hulls_ordered,
            0
        );
        assert_eq!(book.vendors[vid].last_month_net_profit, Milli::ZERO);
        assert_eq!(after.anti_monopoly_levy_per_vendor, Milli::from_int(17));
        assert_eq!(w.ledger.cumulative_external_flow, external);
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn outcome_constrained_focus_ceiling_generalist_vs_specialist_and_metric_threshold_generations()
    {
        let mut world = make_test_world();
        let initial_ext = world.ledger.cumulative_external_flow;
        let cid = world.player_corp_id.clone();
        let host_pid = world.player_polity_id.clone();

        // Verify 10 distinct vendors seeded and >= 2 independent lineages per domain across all 6 frontiers
        assert_eq!(world.contracts.patent_ecosystem.vendors.len(), 10);
        for f in TechFrontier::ALL {
            let lineages: BTreeSet<String> = world
                .contracts
                .patent_ecosystem
                .vendors
                .values()
                .filter_map(|v| v.lineage_for_frontier(f).map(|(id, _)| id.to_string()))
                .collect();
            assert!(
                lineages.len() >= 2,
                "frontier {:?} must have >= 2 independent physics lineages, got {:?}",
                f,
                lineages
            );
        }

        // 1) Zero hardcoded count fine: org_multiplier is strictly 1x for all N = 1..=7
        for n in 1..=7 {
            assert_eq!(compute_rd_org_multiplier(n), 1);
        }

        // Fund Corp via internal NpcEco syndication (0 External flow) so multi-year R&D tests pure physical ceiling
        for npc in ["npc_mining_guild", "npc_energy_grid", "npc_shipyard_iron"] {
            let bal = world.ledger.balance(&AccountId::NpcEco(npc.into()));
            let move_amt = (bal - Milli::from_int(300)).max(Milli::ZERO);
            if move_amt.raw() > 0 {
                world
                    .ledger
                    .transfer(
                        AccountId::NpcEco(npc.into()),
                        AccountId::Corp(cid.clone()),
                        move_amt,
                        "test_rd_syndication",
                        None,
                    )
                    .unwrap();
            }
        }
        // Top up from domestic Households if needed so 84 months of 720 Cr/month can run in closed loop
        // (note: R&D payroll flows Corp -> Households(host_pid), so Corp + Households is a closed loop if we recycle consumer orders!)

        // 7-line sprawling generalist conglomerate: 120 Cr × 7 = 840 Cr/month
        exec_corp_cmd(
            &mut world,
            1,
            SeatCommand::SetActiveRdFrontiers {
                frontiers: TechFrontier::ALL
                    .iter()
                    .map(|f| f.as_str().to_string())
                    .collect(),
                monthly_budget_per_frontier: Milli::from_int(120),
            },
        );
        let q6 = world.contracts.patent_ecosystem.corp_rd_plans[&cid].quote();
        assert_eq!(q6.org_multiplier, 1);
        assert_eq!(q6.per_frontier_escalated_cost, Milli::from_int(120));
        assert_eq!(q6.escalated_org_cost, Milli::from_int(840));

        let corp_before = world.ledger.balance(&AccountId::Corp(cid.clone()));
        let hh_before = world
            .ledger
            .balance(&AccountId::Households(host_pid.clone()));
        settle_corp_multi_frontier_rd_month(&mut world).unwrap();
        let paid_m1 = world.contracts.patent_ecosystem.corp_rd_plans[&cid].last_month_paid_cost;
        assert_eq!(paid_m1, q6.total_monthly_required);
        assert_eq!(
            corp_before - world.ledger.balance(&AccountId::Corp(cid.clone())),
            paid_m1
        );
        assert_eq!(
            world
                .ledger
                .balance(&AccountId::Households(host_pid.clone()))
                - hh_before,
            paid_m1
        );

        // Run 108 months (9 years) of 6-line Generalist R&D, recycling civilian revenue Households -> Corp internally
        for _ in 0..108 {
            let hh_bal = world
                .ledger
                .balance(&AccountId::Households(host_pid.clone()));
            if hh_bal > Milli::from_int(2_000) {
                world
                    .ledger
                    .transfer(
                        AccountId::Households(host_pid.clone()),
                        AccountId::Corp(cid.clone()),
                        Milli::from_int(800),
                        "test_commercial_revenue_recycle",
                        None,
                    )
                    .unwrap();
            }
            settle_corp_multi_frontier_rd_month(&mut world).unwrap();
        }
        let gen_cap = world.rules_cfg.rd_generalist_ceiling_bp;
        for f in TechFrontier::ALL {
            let fp = &world.contracts.patent_ecosystem.corp_rd_plans[&cid].frontiers[&f];
            assert!(
                fp.own_gen >= 2 && fp.own_gen <= 3,
                "6-line generalist domain {:?} should reach solid industrial Gen.2-3 and plateau there, got Gen.{} ({} bp)",
                f,
                fp.own_gen,
                fp.figure_of_merit_bp
            );
            assert!(
                fp.figure_of_merit_bp <= gen_cap,
                "6-line generalist FoM ({}) must never breach generalist focus envelope ({})",
                fp.figure_of_merit_bp,
                gen_cap
            );
        }
        assert!(world
            .contracts
            .patent_ecosystem
            .unlocked_keel_materials(&cid)
            .contains(&KeelMaterialTier::CarbonNanoKeel));
        assert!(world
            .contracts
            .patent_ecosystem
            .unlocked_keel_materials(&cid)
            .contains(&KeelMaterialTier::InertialGravityMesh));

        // 2) Compare against a 1-line Focused Specialist (`90 Cr/month` = 1/8th the generalist's 720 Cr total budget,
        //    `focus_share_bp = 10_000 bp` + real hull/bench empirical samples) over the same 108 months!
        let mut spec_world = make_test_world();
        let spec_cid = spec_world.player_corp_id.clone();
        let spec_pid = spec_world.player_polity_id.clone();
        exec_corp_cmd(
            &mut spec_world,
            1,
            SeatCommand::SetActiveRdFrontiers {
                frontiers: vec!["MagneticTorchPropulsion".into()],
                monthly_budget_per_frontier: Milli::from_int(90),
            },
        );
        if let Some(fp) = spec_world
            .contracts
            .patent_ecosystem
            .corp_rd_plans
            .get_mut(&spec_cid)
            .and_then(|p| p.frontiers.get_mut(&TechFrontier::MagneticTorchPropulsion))
        {
            fp.empirical_samples = 48;
        }
        for _ in 0..108 {
            let hh_bal = spec_world
                .ledger
                .balance(&AccountId::Households(spec_pid.clone()));
            if hh_bal > Milli::from_int(1_200) {
                spec_world
                    .ledger
                    .transfer(
                        AccountId::Households(spec_pid.clone()),
                        AccountId::Corp(spec_cid.clone()),
                        Milli::from_int(150),
                        "test_specialist_revenue_recycle",
                        None,
                    )
                    .unwrap();
            }
            settle_corp_multi_frontier_rd_month(&mut spec_world).unwrap();
        }
        let generalist_torch = &world.contracts.patent_ecosystem.corp_rd_plans[&cid].frontiers
            [&TechFrontier::MagneticTorchPropulsion];
        let specialist_torch = &spec_world.contracts.patent_ecosystem.corp_rd_plans[&spec_cid]
            .frontiers[&TechFrontier::MagneticTorchPropulsion];
        assert!(
            specialist_torch.own_gen >= 5 && specialist_torch.figure_of_merit_bp >= 12_600,
            "Focused 90 Cr/month specialist must reach World-Class Gen.5+ (>=12,600 bp), got Gen.{} ({} bp)",
            specialist_torch.own_gen,
            specialist_torch.figure_of_merit_bp
        );
        assert!(
            specialist_torch.figure_of_merit_bp > generalist_torch.figure_of_merit_bp + 1_100,
            "1/8th-budget specialist ({} bp) must decisively surpass sprawling 6-line conglomerate ({} bp)",
            specialist_torch.figure_of_merit_bp,
            generalist_torch.figure_of_merit_bp
        );

        // 3) Multi-route metric-threshold classification (`达标即定代`, US vs Soviet style):
        // Two completely different propulsion designs (`ion_cruiser` high-Isp vs `fusion_torch` high-thrust)
        // both cross Gen.3 metric threshold (>=11,300 bp) on objective physical specs!
        let mut route_a_world = make_test_world();
        let mut route_b_world = make_test_world();
        let r_cid = route_a_world.player_corp_id.clone();
        let mut ion_specs = corp_science::evaluate_component_specs(
            &route_a_world.corps[&r_cid].science,
            ComponentCategory::Thruster,
            "ion_cruiser",
            MaterialFamily::Nanocomposite,
            "proc_precision_light",
            7_800,
            7_000,
            false,
        );
        ion_specs.isp_milli = (ion_specs.isp_milli * 12_400) / 10_000;
        ion_specs.reliability_bp = 9_450;

        let mut torch_specs = corp_science::evaluate_component_specs(
            &route_b_world.corps[&r_cid].science,
            ComponentCategory::Thruster,
            "fusion_torch",
            MaterialFamily::Superalloy,
            "proc_mil_spec",
            7_800,
            7_000,
            false,
        );
        torch_specs.thrust_milli = (torch_specs.thrust_milli * 12_500) / 10_000;
        torch_specs.reliability_bp = 9_450;

        on_component_bench_test_measured(
            &mut route_a_world,
            &r_cid,
            ComponentCategory::Thruster,
            "ion_cruiser",
            &ion_specs,
            true,
        );
        on_component_bench_test_measured(
            &mut route_b_world,
            &r_cid,
            ComponentCategory::Thruster,
            "fusion_torch",
            &torch_specs,
            true,
        );
        let fp_a = &route_a_world.contracts.patent_ecosystem.corp_rd_plans[&r_cid].frontiers
            [&TechFrontier::MagneticTorchPropulsion];
        let fp_b = &route_b_world.contracts.patent_ecosystem.corp_rd_plans[&r_cid].frontiers
            [&TechFrontier::MagneticTorchPropulsion];
        assert_eq!(fp_a.route_id, "helicon_mirror_drive");
        assert_eq!(fp_b.route_id, "z_pinch_torch");
        for sub in [
            "fusion_torch",
            "plasma_pinch",
            "chemical_vector",
            "z_pinch_torch",
        ] {
            assert_eq!(
                TechFrontier::MagneticTorchPropulsion
                    .route_mapping_for_lineage(sub)
                    .0,
                "z_pinch_torch",
                "subtype `{sub}` must map to z_pinch_torch"
            );
        }
        for sub in [
            "ion_cruiser",
            "helicon_mirror_drive",
            "mirror_drive",
            "hall_ion",
        ] {
            assert_eq!(
                TechFrontier::MagneticTorchPropulsion
                    .route_mapping_for_lineage(sub)
                    .0,
                "helicon_mirror_drive",
                "subtype `{sub}` must map to helicon_mirror_drive"
            );
        }
        assert!(
            fp_a.own_gen >= 3 && fp_b.own_gen >= 3,
            "Both distinct physical propulsion architectures must qualify for Gen.3+ via metric threshold: route_a=Gen.{}({}bp), route_b=Gen.{}({}bp)",
            fp_a.own_gen,
            fp_a.figure_of_merit_bp,
            fp_b.own_gen,
            fp_b.figure_of_merit_bp
        );

        // 4) Cash-reserve safety guard: when Corp cash drops near safe operating reserve, excess unfunded frontiers stall cleanly with 0 SFC drift
        let mut cash_tight_world = make_test_world();
        let tight_init_ext = cash_tight_world.ledger.cumulative_external_flow;
        let tight_cid = cash_tight_world.player_corp_id.clone();
        exec_corp_cmd(
            &mut cash_tight_world,
            1,
            SeatCommand::SetActiveRdFrontiers {
                frontiers: vec![
                    "KeelGravityMaterials".into(),
                    "MagneticTorchPropulsion".into(),
                    "ThermalSuperconductors".into(),
                    "FireControlSupercomputing".into(),
                    "HeavyNavalOrdnance".into(),
                ],
                monthly_budget_per_frontier: Milli::from_int(600),
            },
        );
        let mut saw_stall = false;
        for _ in 0..4 {
            let notes = settle_corp_multi_frontier_rd_month(&mut cash_tight_world).unwrap();
            if !cash_tight_world.contracts.patent_ecosystem.corp_rd_plans[&tight_cid]
                .last_month_stalled_frontiers
                .is_empty()
            {
                assert!(notes.iter().any(|n| n.contains("科研现金流预警")));
                saw_stall = true;
                break;
            }
        }
        assert!(
            saw_stall,
            "Excess frontiers must stall safely once Corp cash approaches operating reserve"
        );
        assert_eq!(
            cash_tight_world.ledger.cumulative_external_flow,
            tight_init_ext
        );
        cash_tight_world.ledger.verify_invariants().unwrap();
        assert_eq!(world.ledger.cumulative_external_flow, initial_ext);
        world.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn bidirectional_patent_royalties_vendor_licensing_and_two_gen_public_pool_rule() {
        let mut world = make_test_world();
        let initial_ext = world.ledger.cumulative_external_flow;
        let cid = world.player_corp_id.clone();

        // 1) Corp starts at Gen 1 across all frontiers (only StandardSteel unlocked)
        assert_eq!(
            world
                .contracts
                .patent_ecosystem
                .unlocked_keel_materials(&cid),
            vec![KeelMaterialTier::StandardSteel]
        );

        // License Gen-2 `tianshu_lattice` (`KeelGravityMaterials`) without researching 5 frontiers!
        let corp_cash_before = world.ledger.balance(&AccountId::Corp(cid.clone()));
        let vendor_cash_before = world
            .ledger
            .balance(&AccountId::NpcEco("vendor:tianshu_lattice".into()));
        exec_corp_cmd(
            &mut world,
            1,
            SeatCommand::LicenseVendorPatent {
                vendor_id: "tianshu_lattice".into(),
                license_mode: "per_hull".into(),
            },
        );
        let corp_spent = corp_cash_before - world.ledger.balance(&AccountId::Corp(cid.clone()));
        let vendor_gained = world
            .ledger
            .balance(&AccountId::NpcEco("vendor:tianshu_lattice".into()))
            - vendor_cash_before;
        assert!(corp_spent > Milli::ZERO);
        assert_eq!(corp_spent, vendor_gained);
        assert!(
            world
                .contracts
                .patent_ecosystem
                .unlocked_keel_materials(&cid)
                .contains(&KeelMaterialTier::CarbonNanoKeel),
            "Licensing Gen-2 KeelGravityMaterials vendor must immediately unlock CarbonNanoKeel"
        );

        // 2) Advance Corp's own `MagneticTorchPropulsion` to Gen 3, then publish a `per_hull` patent listing!
        exec_corp_cmd(
            &mut world,
            2,
            SeatCommand::SetActiveRdFrontiers {
                frontiers: vec!["MagneticTorchPropulsion".into()],
                monthly_budget_per_frontier: Milli::from_int(260),
            },
        );
        for _ in 0..8 {
            settle_corp_multi_frontier_rd_month(&mut world).unwrap();
        }
        let own_torch_gen = world.contracts.patent_ecosystem.corp_rd_plans[&cid].frontiers
            [&TechFrontier::MagneticTorchPropulsion]
            .own_gen;
        assert!(
            own_torch_gen >= 3,
            "Expected MagneticTorchPropulsion >= Gen 3, got Gen {own_torch_gen}"
        );

        // Stop active R&D so Corp cash reflects pure incoming royalties
        exec_corp_cmd(
            &mut world,
            3,
            SeatCommand::SetActiveRdFrontiers {
                frontiers: vec![],
                monthly_budget_per_frontier: Milli::from_int(100),
            },
        );

        exec_corp_cmd(
            &mut world,
            4,
            SeatCommand::PublishPatentListing {
                frontier_or_patent_id: "MagneticTorchPropulsion".into(),
                license_mode: "per_hull".into(),
                upfront_fee: Milli::from_int(120),
                per_hull_royalty: Milli::from_int(35),
            },
        );

        // Run monthly ecosystem settlement: CivilianDemandRegistry builds hauling/survey hulls and pays NpcEco -> Corp royalties!
        settle_patent_ecosystem_month(&mut world).unwrap();
        let listing = world
            .contracts
            .patent_ecosystem
            .listings
            .values()
            .next()
            .expect("published listing");
        assert!(
            listing.hulls_royalty_collected > 0 && listing.total_royalties_earned > Milli::ZERO,
            "CivilianDemandRegistry builds must pay real per-hull royalties NpcEco -> Corp"
        );
        assert!(
            world
                .contracts
                .patent_ecosystem
                .cumulative_patent_royalties_to_corp
                >= listing.total_upfront_earned + listing.total_royalties_earned
        );

        // 3) Anti-extortion `>= 2`-gen public reference pool rule:
        // When galactic frontier in `ThermalSuperconductors` reaches Gen 4, Gen 2 (`4 - 2 = 2`) enters the public pool!
        if let Some(v) = world
            .contracts
            .patent_ecosystem
            .vendors
            .get_mut("hanxing_cryo")
        {
            v.tech_gen = 4;
        }
        recompute_galactic_frontier_and_public_pool(&mut world);
        assert_eq!(
            world.contracts.patent_ecosystem.public_pool_gen[&TechFrontier::ThermalSuperconductors],
            2
        );
        assert!(
            world
                .contracts
                .patent_ecosystem
                .effective_corp_frontier_gen(&cid, TechFrontier::ThermalSuperconductors)
                >= 2,
            "Public reference pool (Gen 2) must automatically grant Corp Gen-2 baseline access"
        );

        assert_eq!(world.ledger.cumulative_external_flow, initial_ext);
        world.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn minority_30pct_dividends_vs_100pct_buyout_diversion_levy_and_embargo_fallback_resilience() {
        let mut world = make_test_world();
        let initial_ext = world.ledger.cumulative_external_flow;
        let cid = world.player_corp_id.clone();
        let ai_weights = V2AiWeights::default();

        // Transfer additional domestic commercial revenue from `npc_shipyard_iron` to `Corp` (100% internal transfer, 0 External mint!)
        // so Corp can test both 30% minority acquisition and 100% dual-vendor buyout cleanly.
        for npc in ["npc_mining_guild", "npc_energy_grid", "npc_shipyard_iron"] {
            let bal = world.ledger.balance(&AccountId::NpcEco(npc.into()));
            let move_amt = (bal - Milli::from_int(500)).max(Milli::ZERO);
            if move_amt.raw() > 0 {
                world
                    .ledger
                    .transfer(
                        AccountId::NpcEco(npc.into()),
                        AccountId::Corp(cid.clone()),
                        move_amt,
                        "test_internal_capital_syndication",
                        None,
                    )
                    .unwrap();
            }
        }

        // 1) Acquire 30% (3,000 bp) minority symbiosis stake in `chiyao_torch` (`MagneticTorchPropulsion` Lineage A)
        exec_corp_cmd(
            &mut world,
            1,
            SeatCommand::AcquireVendorEquity {
                vendor_id: "chiyao_torch".into(),
                target_share_bp: 3_000,
            },
        );
        // Minority holder cannot force foreign embargo!
        let bad_env = CommandEnvelope {
            room_id: world.room_id.clone(),
            server_seq: 2,
            seat: Seat::Corp {
                corp_id: cid.clone(),
            },
            nonce: 2,
            target_day: Some(world.clock.day),
            cmd: SeatCommand::ToggleVendorExportEmbargo {
                vendor_id: "chiyao_torch".into(),
                embargo_foreign: true,
            },
        };
        let bad_embargo = apply_command(&mut world, &bad_env);
        assert!(!bad_embargo.ok, "30% minority stake must not allow embargo");

        settle_patent_ecosystem_month(&mut world).unwrap();
        let chiyao_minority = &world.contracts.patent_ecosystem.vendors["chiyao_torch"];
        assert_eq!(chiyao_minority.volume_learning_mult_bp(), 10_000);
        assert!(
            chiyao_minority.last_month_corp_dividend > Milli::ZERO,
            "30% minority symbiosis stake must earn monthly vendor dividends"
        );
        assert_eq!(
            world
                .contracts
                .patent_ecosystem
                .last_month_anti_monopoly_levy,
            Milli::ZERO
        );

        // 2) Full 100% (10,000 bp) buyout of `tianshu_lattice` (`KeelGravityMaterials` Lineage A) + Foreign Embargo!
        exec_corp_cmd(
            &mut world,
            3,
            SeatCommand::AcquireVendorEquity {
                vendor_id: "tianshu_lattice".into(),
                target_share_bp: 10_000,
            },
        );
        exec_corp_cmd(
            &mut world,
            4,
            SeatCommand::ToggleVendorExportEmbargo {
                vendor_id: "tianshu_lattice".into(),
                embargo_foreign: true,
            },
        );

        settle_patent_ecosystem_month(&mut world).unwrap();
        let tianshu = &world.contracts.patent_ecosystem.vendors["tianshu_lattice"];
        let xuantie = &world.contracts.patent_ecosystem.vendors["xuantie_mechanics"];
        assert_eq!(
            tianshu.volume_learning_mult_bp(),
            5_500,
            "100% buyout must incur -45% civilian volume learning speed"
        );
        assert_eq!(tianshu.conglomerate_damping_bp(), 7_500);
        assert!(
            xuantie.last_month_civilian_orders > tianshu.last_month_civilian_orders,
            "Independent rival lineage `xuantie_mechanics` ({}) must capture diverted civilian orders over 100%-annexed embargoed `tianshu_lattice` ({})",
            xuantie.last_month_civilian_orders,
            tianshu.last_month_civilian_orders
        );
        assert!(
            world
                .contracts
                .patent_ecosystem
                .last_month_anti_monopoly_levy
                > Milli::ZERO,
            "100% buyout must pay monthly imperial anti-monopoly levy to Polity"
        );
        let total_diverted: u32 = world
            .contracts
            .patent_ecosystem
            .civilian_demand
            .by_polity
            .values()
            .map(|p| p.last_month_alt_lineage_diverted_hulls)
            .sum();
        assert!(
            total_diverted > 0,
            "Foreign & independent civilian shipyards must divert orders to alternative physics lineage"
        );

        // 3) Even if BOTH vendors in `KeelGravityMaterials` (`tianshu_lattice` + `xuantie_mechanics`) are 100% annexed & embargo foreign polities,
        // embargoed foreign polities STILL build civilian ships via Domestic Baseline Fallback (zero soft-lock)!
        exec_corp_cmd(
            &mut world,
            5,
            SeatCommand::AcquireVendorEquity {
                vendor_id: "xuantie_mechanics".into(),
                target_share_bp: 10_000,
            },
        );
        exec_corp_cmd(
            &mut world,
            6,
            SeatCommand::ToggleVendorExportEmbargo {
                vendor_id: "xuantie_mechanics".into(),
                embargo_foreign: true,
            },
        );

        // Step 2 full simulation months (`civilian_attrition_months = 2`) through `step_day_v2`
        // so organic hull attrition generates fresh replacement demand without relying on unrealistic
        // single-month population leaps, verifying end-to-end domestic baseline fallback!
        for _ in 0..(2 * DAYS_PER_MONTH_V2) {
            step_day_v2(&mut world, &ai_weights).unwrap();
        }
        let foreign_fallback_builds: u32 = world
            .contracts
            .patent_ecosystem
            .civilian_demand
            .by_polity
            .iter()
            .filter(|(pid, _)| *pid != &world.player_polity_id)
            .map(|(_, st)| st.last_month_domestic_fallback_hulls)
            .sum();
        let foreign_total_ordered: u32 = world
            .contracts
            .patent_ecosystem
            .civilian_demand
            .by_polity
            .iter()
            .filter(|(pid, _)| *pid != &world.player_polity_id)
            .map(|(_, st)| st.last_month_hulls_ordered)
            .sum();
        assert!(
            foreign_fallback_builds > 0 && foreign_total_ordered > 0,
            "Embargoed foreign polities must seamlessly fall back to domestic baseline craft without soft-locking shipbuilding"
        );
        println!(
            "[METRIC-EQUITY] chiyao_30pct_div={} | tianshu_100pct_learn={}bpord={} vs xuantie_ord={} | anti_monopoly_levy_m={} | foreign_diverted={} | foreign_fallback={}/{}",
            fmt_milli(world.contracts.patent_ecosystem.vendors["chiyao_torch"].cumulative_corp_dividends),
            world.contracts.patent_ecosystem.vendors["tianshu_lattice"].volume_learning_mult_bp(),
            world.contracts.patent_ecosystem.vendors["tianshu_lattice"].last_month_civilian_orders,
            world.contracts.patent_ecosystem.vendors["xuantie_mechanics"].cumulative_civilian_orders,
            fmt_milli(world.contracts.patent_ecosystem.last_month_anti_monopoly_levy),
            total_diverted,
            foreign_fallback_builds,
            foreign_total_ordered,
        );
        assert_eq!(world.ledger.cumulative_external_flow, initial_ext);
        world.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn multi_month_vendor_rd_flywheel_overcapacity_guard_discount_and_projection_parity() {
        let mut world = make_test_world();
        let initial_ext = world.ledger.cumulative_external_flow;
        let cid = world.player_corp_id.clone();

        // 1) Verify 30% minority stake grants -25% vendor patent license discount
        let quote_before = world.contracts.patent_ecosystem.vendors["cangqiong_drive"]
            .license_fee_quote(&cid, VendorLicenseMode::PerHull)
            .0;
        exec_corp_cmd(
            &mut world,
            1,
            SeatCommand::AcquireVendorEquity {
                vendor_id: "cangqiong_drive".into(),
                target_share_bp: 3_000,
            },
        );
        let quote_after = world.contracts.patent_ecosystem.vendors["cangqiong_drive"]
            .license_fee_quote(&cid, VendorLicenseMode::PerHull)
            .0;
        assert_eq!(
            quote_after,
            quote_before.mul_bp(7_500),
            "30% minority symbiosis must grant exact 25% vendor license fee discount"
        );

        // 2) Run 8 monthly settlements: Gen-1 `cangqiong_drive` & `tianheng_avionics` reinvest 25%-45% post-tax net profit + civilian samples to advance to Gen 2+!
        let cangqiong_gen0 = world.contracts.patent_ecosystem.vendors["cangqiong_drive"].tech_gen;
        for _ in 0..8 {
            settle_patent_ecosystem_month(&mut world).unwrap();
            world.ledger.verify_invariants().unwrap();
        }
        let cangqiong = &world.contracts.patent_ecosystem.vendors["cangqiong_drive"];
        assert!(
            cangqiong.tech_gen > cangqiong_gen0,
            "Vendor reinvesting 36% post-tax profit + civilian production samples must advance tech_gen ({} -> {})",
            cangqiong_gen0,
            cangqiong.tech_gen
        );
        assert!(cangqiong.cumulative_rd_spend > Milli::ZERO);
        assert!(cangqiong.cumulative_corp_dividends > Milli::ZERO);

        // 3) Overcapacity guard: when active + in_build >= target_total_hulls, net_demand clamps to 0!
        let pid0 = world.player_polity_id.clone();
        if let Some(st) = world
            .contracts
            .patent_ecosystem
            .civilian_demand
            .by_polity
            .get_mut(&pid0)
        {
            st.active_civilian_hulls = 200;
            st.attrition_counter = 0;
        }
        settle_patent_ecosystem_month(&mut world).unwrap();
        let st_after = &world.contracts.patent_ecosystem.civilian_demand.by_polity[&pid0];
        assert_eq!(st_after.last_month_net_demand, 0);
        assert_eq!(
            st_after.last_month_hulls_ordered, 0,
            "CivilianDemandRegistry must halt new orders when active + in_build hulls already cover organic demand"
        );

        // 4) SeatView projection parity & determinism
        let view = crate::v2::projection::project_seat_view(
            &world,
            &Seat::Corp {
                corp_id: cid.clone(),
            },
        );
        assert_eq!(view.patent_ecosystem.vendors.len(), 10);
        assert_eq!(view.patent_ecosystem.frontiers.len(), 7);
        assert_eq!(view.patent_ecosystem.multiplier_ladder.len(), 7);
        println!(
            "[METRIC-FLYWHEEL] cangqiong_gen: {} -> {} | rd_spend={} | civ_orders={} | corp_div_30pct={} | license_discount: {} -> {}",
            cangqiong_gen0,
            view.patent_ecosystem
                .vendors
                .iter()
                .find(|v| v.id == "cangqiong_drive")
                .unwrap()
                .tech_gen,
            fmt_milli(
                world.contracts.patent_ecosystem.vendors["cangqiong_drive"].cumulative_rd_spend
            ),
            world.contracts.patent_ecosystem.vendors["cangqiong_drive"].cumulative_civilian_orders,
            fmt_milli(
                world.contracts.patent_ecosystem.vendors["cangqiong_drive"]
                    .cumulative_corp_dividends
            ),
            fmt_milli(quote_before),
            fmt_milli(quote_after),
        );
        assert_eq!(world.ledger.cumulative_external_flow, initial_ext);
        world.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn private_capital_low_tax_and_dev_beats_extractive_tax_and_forces_broad_monopoly_rd() {
        let mut world_rich = make_test_world();
        let mut world_poor = make_test_world();
        let init_ext_rich = world_rich.ledger.cumulative_external_flow;
        let init_ext_poor = world_poor.ledger.cumulative_external_flow;
        let pid = world_rich.player_polity_id.clone();

        // Rich, low-tax, highly developed society -> booming private capital & agile independent vendors!
        if let Some(pol) = world_rich.polities.get_mut(&pid) {
            pol.fiscal.poll_tax_tier = crate::v2::types::PollTaxTier::VeryLow;
            pol.fiscal
                .sector_tax_bp
                .insert(crate::v2::types::FirmSector::HiTech, 600);
            pol.fiscal
                .sector_tax_bp
                .insert(crate::v2::types::FirmSector::HeavyAlloy, 600);
        }
        for pl in world_rich.galaxy.planets.values_mut() {
            if pl.owner_polity.as_deref() == Some(pid.as_str()) {
                pl.infra_score_bp = 14_500;
                pl.dev
                    .civic_projects
                    .insert(crate::v2::types::ImperialProjectKind::ImperialAcademy, 3);
            }
        }

        // High-tax, underdeveloped, capital-drained society -> starved private capital!
        if let Some(pol) = world_poor.polities.get_mut(&pid) {
            pol.fiscal.poll_tax_tier = crate::v2::types::PollTaxTier::VeryHigh;
            pol.fiscal
                .sector_tax_bp
                .insert(crate::v2::types::FirmSector::HiTech, 4_200);
            pol.fiscal
                .sector_tax_bp
                .insert(crate::v2::types::FirmSector::HeavyAlloy, 4_200);
        }
        for pl in world_poor.galaxy.planets.values_mut() {
            if pl.owner_polity.as_deref() == Some(pid.as_str()) {
                pl.infra_score_bp = 7_500;
            }
        }
        // Drain domestic private savings into the sovereign treasury (100% SFC internal transfer!)
        let drain_pool = world_poor
            .ledger
            .balance(&AccountId::DomesticCorpPool(pid.clone()))
            .mul_bp(9_000);
        if drain_pool > Milli::ZERO {
            world_poor
                .ledger
                .transfer(
                    AccountId::DomesticCorpPool(pid.clone()),
                    AccountId::Polity(pid.clone()),
                    drain_pool,
                    "test_extractive_tax_drain_pool",
                    None,
                )
                .unwrap();
        }
        let drain_hh = world_poor
            .ledger
            .balance(&AccountId::Households(pid.clone()))
            .mul_bp(8_500);
        if drain_hh > Milli::ZERO {
            world_poor
                .ledger
                .transfer(
                    AccountId::Households(pid.clone()),
                    AccountId::Polity(pid.clone()),
                    drain_hh,
                    "test_extractive_tax_drain_hh",
                    None,
                )
                .unwrap();
        }

        // Both worlds' MegaCorp focuses narrowly on 1 frontier -> leaves 5 high-margin neglected niches!
        for w in [&mut world_rich, &mut world_poor] {
            let cid = w.player_corp_id.clone();
            let _ = set_active_rd_frontiers(
                w,
                &cid,
                vec!["KeelGravityMaterials".into()],
                Milli::from_int(100),
            );
        }

        for _ in 0..8 {
            settle_patent_ecosystem_month(&mut world_rich).unwrap();
            settle_patent_ecosystem_month(&mut world_poor).unwrap();
        }

        let cl_rich = &world_rich
            .contracts
            .patent_ecosystem
            .polity_innovation_climate[&pid];
        let cl_poor = &world_poor
            .contracts
            .patent_ecosystem
            .polity_innovation_climate[&pid];
        assert!(
            cl_rich.private_capital_index_bp > cl_poor.private_capital_index_bp + 3_000,
            "Low-tax developed society ({}) must have far stronger private capital than extractive state ({})",
            cl_rich.private_capital_index_bp,
            cl_poor.private_capital_index_bp
        );
        assert!(
            cl_rich.private_rd_efficiency_bp > 12_000 && cl_poor.private_rd_efficiency_bp < 9_000,
            "Rich private capital must beat official 1.0x R&D efficiency ({}bp), while starved state stalls ({}bp)",
            cl_rich.private_rd_efficiency_bp,
            cl_poor.private_rd_efficiency_bp
        );
        assert!(
            cl_rich.cumulative_venture_inflow > Milli::ZERO,
            "Monopoly-neglected high-margin niches in rich society must attract real private venture capital!"
        );
        assert!(
            !cl_rich.corp_forced_broad_rd && cl_poor.corp_forced_broad_rd,
            "Starved private capital must force monopoly MegaCorp into broader in-house R&D!"
        );

        let rich_home_fom: i64 = world_rich
            .contracts
            .patent_ecosystem
            .vendors
            .values()
            .filter(|v| v.home_polity_id == pid)
            .map(|v| v.figure_of_merit_bp)
            .sum();
        let poor_home_fom: i64 = world_poor
            .contracts
            .patent_ecosystem
            .vendors
            .values()
            .filter(|v| v.home_polity_id == pid)
            .map(|v| v.figure_of_merit_bp)
            .sum();
        assert!(
            rich_home_fom > poor_home_fom,
            "Home independent vendors must progress faster under abundant private capital ({rich_home_fom}) than heavy-tax starvation ({poor_home_fom})"
        );
        assert_eq!(world_rich.ledger.cumulative_external_flow, init_ext_rich);
        assert_eq!(world_poor.ledger.cumulative_external_flow, init_ext_poor);
        world_rich.ledger.verify_invariants().unwrap();
        world_poor.ledger.verify_invariants().unwrap();
    }

    #[cfg(feature = "lua-runtime")]
    #[test]
    fn patent_fom_thresholds_and_climate_reflect_lua_json_override() {
        use crate::v2::policy_host::{PolicyHost, V2LuaPolicyHost};
        use std::sync::Arc;

        let mut world = make_test_world();
        let init_ext = world.ledger.cumulative_external_flow;
        let cid = world.player_corp_id.clone();
        let pid = world.player_polity_id.clone();

        // Ensure host polity has healthy private capital (`> 7_200 bp` and `< 15_000 bp`)
        if let Some(pol) = world.polities.get_mut(&pid) {
            pol.fiscal.poll_tax_tier = crate::v2::types::PollTaxTier::Low;
            pol.fiscal
                .sector_tax_bp
                .insert(crate::v2::types::FirmSector::HiTech, 900);
            pol.fiscal
                .sector_tax_bp
                .insert(crate::v2::types::FirmSector::HeavyAlloy, 900);
        }

        // Configure focused R&D on `MagneticTorchPropulsion` and seed `figure_of_merit_bp = 11_050`
        // (under official base `[10000, 10600, 11300, 12050, 12750, 13400]`, ~11_150 after 1 month is Gen.2 `< 11300`).
        exec_corp_cmd(
            &mut world,
            1,
            SeatCommand::SetActiveRdFrontiers {
                frontiers: vec!["MagneticTorchPropulsion".into()],
                monthly_budget_per_frontier: Milli::from_int(30),
            },
        );
        if let Some(fp) = world
            .contracts
            .patent_ecosystem
            .corp_rd_plans
            .get_mut(&cid)
            .and_then(|p| p.frontiers.get_mut(&TechFrontier::MagneticTorchPropulsion))
        {
            fp.own_gen = 2;
            fp.mil_spec_gen = 2;
            fp.figure_of_merit_bp = 11_050;
        }

        settle_patent_ecosystem_month(&mut world).unwrap();
        let base_climate = world.contracts.patent_ecosystem.polity_innovation_climate[&pid].clone();
        let base_fp = world.contracts.patent_ecosystem.corp_rd_plans[&cid].frontiers
            [&TechFrontier::MagneticTorchPropulsion]
            .clone();
        assert!(
            base_climate.private_capital_index_bp > 7_200,
            "Expected baseline private_capital_index_bp > 7200, got {}",
            base_climate.private_capital_index_bp
        );
        assert!(
            !base_climate.corp_forced_broad_rd,
            "Official base threshold (7200 bp) must keep corp_forced_broad_rd == false"
        );
        assert_eq!(
            base_fp.own_gen, 2,
            "FoM {} bp must remain Gen.2 under official base Gen.3 threshold 11300 bp",
            base_fp.figure_of_merit_bp
        );

        // Mutate `/shipbuilding/shipbuilding_formulas/rd_specialization/fom_gen_thresholds_bp`
        // and `/private_capital_broad_rd_threshold_bp` in `CompiledV2Data`, re-bake & bind runtime!
        let mut custom = (*sc_v2_data::types::CompiledV2Data::official_base()).clone();
        custom.bundle_hash = format!("{}-patent-rd-override", custom.bundle_hash);
        let new_thrs = vec![10_000, 10_300, 10_650, 10_950, 12_200, 13_000];
        let new_broad_thr = 15_000i64;
        custom
            .shipbuilding_formulas
            .rd_specialization
            .fom_gen_thresholds_bp = new_thrs.clone();
        custom
            .shipbuilding_formulas
            .rd_specialization
            .private_capital_broad_rd_threshold_bp = new_broad_thr;
        *custom
            .merged_json_root
            .pointer_mut(
                "/shipbuilding/shipbuilding_formulas/rd_specialization/fom_gen_thresholds_bp",
            )
            .expect("fom_gen_thresholds_bp pointer must exist") = serde_json::json!(new_thrs);
        *custom
            .merged_json_root
            .pointer_mut(
                "/shipbuilding/shipbuilding_formulas/rd_specialization/private_capital_broad_rd_threshold_bp",
            )
            .expect("private_capital_broad_rd_threshold_bp pointer must exist") =
            serde_json::json!(new_broad_thr);

        let custom_arc = Arc::new(custom);
        let host = V2LuaPolicyHost::compile_and_bake(custom_arc.clone()).unwrap();
        world.bundle_hash = custom_arc.bundle_hash.clone();
        world.bind_runtime(custom_arc, host.luts());

        // Verify direct Lua policy evaluation reflects overridden JSON thresholds immediately.
        let lua_val = crate::v2::policy_host::eval_world_lua_policy(
            &world,
            "shipbuilding/ship_pricing_and_revision.lua",
            "evaluate_rd_generation_and_climate",
            &serde_json::json!({
                "figure_of_merit_bp": base_fp.figure_of_merit_bp,
                "private_capital_index_bp": base_climate.private_capital_index_bp,
            }),
        )
        .unwrap();
        assert_eq!(lua_val["certified_gen"].as_u64(), Some(4));
        assert_eq!(lua_val["corp_forced_broad_rd"].as_bool(), Some(true));

        // Run monthly ecosystem settlement and confirm live state transitions to Gen.4 & corp_forced_broad_rd = true!
        settle_patent_ecosystem_month(&mut world).unwrap();
        let mod_climate = &world.contracts.patent_ecosystem.polity_innovation_climate[&pid];
        let mod_fp = &world.contracts.patent_ecosystem.corp_rd_plans[&cid].frontiers
            [&TechFrontier::MagneticTorchPropulsion];
        assert!(
            mod_climate.corp_forced_broad_rd,
            "Overridden private_capital_broad_rd_threshold_bp=15000 via Lua must flip corp_forced_broad_rd to true"
        );
        assert_eq!(
            mod_fp.own_gen, 4,
            "Overridden fom_gen_thresholds_bp (Gen.4 @ 10950 bp) via Lua must promote Corp frontier to Gen.4, got Gen.{} ({} bp)",
            mod_fp.own_gen, mod_fp.figure_of_merit_bp
        );
        assert_eq!(world.ledger.cumulative_external_flow, init_ext);
        world.ledger.verify_invariants().unwrap();
    }
}
