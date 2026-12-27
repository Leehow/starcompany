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
use crate::v2::corp_science::evaluate_component_specs;
use crate::v2::ship_blocks::KeelMaterialTier;
use crate::v2::types::{
    compute_duane_matured_reliability_bp, AccountId, CertifiedComponentSnapshotV2,
    ColonizationStage, ComponentCategory, ComponentDesignV2, ComponentDevStage,
    ComponentReliabilityTelemetry, DiplomaticState, ExternalTxKind, MaterialFamily, PhysicsDomain,
    Seat, WorldV2,
};

const VENDOR_GENESIS_CAPITAL_CR: i64 = 1_800;
const FRONTIER_MAINT_PER_GEN_CR: i64 = 18;
const ANTI_MONOPOLY_LEVY_PER_VENDOR_CR: i64 = 95;
const FULL_BUYOUT_VOLUME_LEARNING_MULT_BP: i64 = 5_500; // -45% civilian volume learning speed
const FULL_BUYOUT_CONGLOMERATE_DAMPING_BP: i64 = 7_500; // -25% conglomerate bureaucratic damping
const MINORITY_LICENSE_DISCOUNT_BP: i64 = 7_500; // -25% license fee discount for 10%..=49% stake
const VENDOR_PROFIT_TAX_BP: i64 = 1_500; // 15% corporate income tax to home Polity
const VENDOR_DIVIDEND_PAYOUT_BP: i64 = 5_000; // 50% of post-tax, post-R&D net profit distributed
const MAX_TECH_GEN: u8 = 6;

#[inline]
fn isqrt_i128(x: i128) -> i128 {
    if x <= 0 {
        0
    } else {
        (x as u128).isqrt() as i128
    }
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
}

impl TechFrontier {
    pub const ALL: [Self; 6] = [
        Self::KeelGravityMaterials,
        Self::MagneticTorchPropulsion,
        Self::ThermalSuperconductors,
        Self::FireControlSupercomputing,
        Self::HeavyNavalOrdnance,
        Self::ClosedLoopBiosphere,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::KeelGravityMaterials => "KeelGravityMaterials",
            Self::MagneticTorchPropulsion => "MagneticTorchPropulsion",
            Self::ThermalSuperconductors => "ThermalSuperconductors",
            Self::FireControlSupercomputing => "FireControlSupercomputing",
            Self::HeavyNavalOrdnance => "HeavyNavalOrdnance",
            Self::ClosedLoopBiosphere => "ClosedLoopBiosphere",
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
            _ => None,
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::KeelGravityMaterials => "超巨型引力承力材料",
            Self::MagneticTorchPropulsion => "长喷管磁约束聚变火炬",
            Self::ThermalSuperconductors => "极低温超导配电与相变排热",
            Self::FireControlSupercomputing => "分布式抗扰火控超算",
            Self::HeavyNavalOrdnance => "脊柱电磁重炮与近防阵列",
            Self::ClosedLoopBiosphere => "百万人口闭环生态穹顶",
        }
    }

    pub fn domestic_fallback_name_zh(self) -> &'static str {
        match self {
            Self::KeelGravityMaterials => "本国高强舰用钢铆焊保底工艺",
            Self::MagneticTorchPropulsion => "本国高压电弧工质推进保底工艺",
            Self::ThermalSuperconductors => "本国相变铜铝热管排热保底工艺",
            Self::FireControlSupercomputing => "本国冗余模拟解算火控保底工艺",
            Self::HeavyNavalOrdnance => "本国常规装药重炮保底工艺",
            Self::ClosedLoopBiosphere => "本国开环机械再生维生保底工艺",
        }
    }

    pub fn domestic_fallback_efficiency_bp(self) -> u16 {
        7_800
    }

    pub fn component_mapping(self) -> (ComponentCategory, &'static str, MaterialFamily, &'static str) {
        match self {
            Self::KeelGravityMaterials => (
                ComponentCategory::HullShell,
                "nanoweave_frame",
                MaterialFamily::Nanocomposite,
                "proc_precision_light",
            ),
            Self::MagneticTorchPropulsion => (
                ComponentCategory::Thruster,
                "plasma_pinch",
                MaterialFamily::Superalloy,
                "proc_standard",
            ),
            Self::ThermalSuperconductors => (
                ComponentCategory::Radiator,
                "droplet_radiator",
                MaterialFamily::Superconductor,
                "proc_cryo_thermal",
            ),
            Self::FireControlSupercomputing => (
                ComponentCategory::Control,
                "quantum_ai_cic",
                MaterialFamily::Superconductor,
                "proc_standard",
            ),
            Self::HeavyNavalOrdnance => (
                ComponentCategory::Weapon,
                "railgun_turret",
                MaterialFamily::MetamaterialArmor,
                "proc_mil_spec",
            ),
            Self::ClosedLoopBiosphere => (
                ComponentCategory::Cabin,
                "crew_habitat",
                MaterialFamily::Nanocomposite,
                "proc_standard",
            ),
        }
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
        let key = normalize_token(lineage_or_subtype);
        match self {
            Self::KeelGravityMaterials => {
                if key.contains("prestress")
                    || key.contains("ceramic")
                    || key.contains("reactive")
                    || key.contains("mirror")
                {
                    (
                        "gravimetric_prestress",
                        "引力预应力重装堡垒路线",
                        ComponentCategory::HullShell,
                        "composite_ceramic",
                        MaterialFamily::MetamaterialArmor,
                        "proc_mil_spec",
                    )
                } else {
                    (
                        "carbon_lattice",
                        "碳晶超轻比刚度路线",
                        ComponentCategory::HullShell,
                        "nanoweave_frame",
                        MaterialFamily::Nanocomposite,
                        "proc_precision_light",
                    )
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
                    (
                        "helicon_mirror_drive",
                        "磁镜高比冲远航路线",
                        ComponentCategory::Thruster,
                        "ion_cruiser",
                        MaterialFamily::Nanocomposite,
                        "proc_precision_light",
                    )
                } else {
                    (
                        "z_pinch_torch",
                        "轴向磁箍缩大推重比路线",
                        ComponentCategory::Thruster,
                        "fusion_torch",
                        MaterialFamily::Superalloy,
                        "proc_mil_spec",
                    )
                }
            }
            Self::ThermalSuperconductors => {
                if key.contains("droplet")
                    || key.contains("microchannel")
                    || key.contains("heatsink")
                    || key.ends_with("fin")
                    || key.contains("radiator")
                {
                    (
                        "liquid_metal_droplet",
                        "液态金属微滴强排热路线",
                        ComponentCategory::Radiator,
                        "cryo_microchannel",
                        MaterialFamily::Superconductor,
                        "proc_cryo_thermal",
                    )
                } else {
                    (
                        "cryo_flux_bus",
                        "超导磁通高功重比路线",
                        ComponentCategory::Reactor,
                        "compact_fusion",
                        MaterialFamily::Superconductor,
                        "proc_cryo_thermal",
                    )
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
                    (
                        "neuromorphic_radar",
                        "相控阵强抗扰电战路线",
                        ComponentCategory::Control,
                        "ew_firecontrol",
                        MaterialFamily::Superconductor,
                        "proc_mil_spec",
                    )
                } else {
                    (
                        "photonic_matrix",
                        "光子超算全自动减员路线",
                        ComponentCategory::Control,
                        "neural_auto_bridge",
                        MaterialFamily::Superconductor,
                        "proc_standard",
                    )
                }
            }
            Self::HeavyNavalOrdnance => {
                if key.contains("fel")
                    || key.contains("lance")
                    || key.contains("laser")
                    || key.contains("pointdefense")
                    || key.contains("pd")
                {
                    (
                        "thermal_fel_lance",
                        "自由电子束与高密近防路线",
                        ComponentCategory::Weapon,
                        "laser",
                        MaterialFamily::Superconductor,
                        "proc_cryo_thermal",
                    )
                } else {
                    (
                        "coilgun_spinal",
                        "多级磁阻高穿甲重炮路线",
                        ComponentCategory::Weapon,
                        "railgun",
                        MaterialFamily::MetamaterialArmor,
                        "proc_mil_spec",
                    )
                }
            }
            Self::ClosedLoopBiosphere => {
                if key.contains("synthetic")
                    || key.contains("damage")
                    || key.contains("flag")
                {
                    (
                        "synthetic_cycle_dome",
                        "合成循环重型战地损管路线",
                        ComponentCategory::Cabin,
                        "damage_control",
                        MaterialFamily::Superalloy,
                        "proc_mil_spec",
                    )
                } else {
                    (
                        "algae_bioreactor",
                        "微藻光生物零补给生态路线",
                        ComponentCategory::Cabin,
                        "crew_habitat",
                        MaterialFamily::Nanocomposite,
                        "proc_standard",
                    )
                }
            }
        }
    }

    /// Deterministically assign a Corp's indigenous engineering school/route (`0` vs `1`)
    /// so different MegaCorps across the galaxy pursue distinct US-vs-Soviet style design philosophies.
    pub fn default_route_for_corp(self, corp_id: &str) -> (&'static str, &'static str) {
        let mut seed_buf = String::with_capacity(corp_id.len() + 32);
        seed_buf.push_str(corp_id);
        seed_buf.push(':');
        seed_buf.push_str(self.slug());
        let branch = crate::v2::types::fnv1a64(seed_buf.as_bytes()) % 2;
        let probe = match (self, branch) {
            (Self::KeelGravityMaterials, 0) => "carbon_lattice",
            (Self::KeelGravityMaterials, _) => "gravimetric_prestress",
            (Self::MagneticTorchPropulsion, 0) => "helicon_mirror_drive",
            (Self::MagneticTorchPropulsion, _) => "z_pinch_torch",
            (Self::ThermalSuperconductors, 0) => "cryo_flux_bus",
            (Self::ThermalSuperconductors, _) => "liquid_metal_droplet",
            (Self::FireControlSupercomputing, 0) => "photonic_matrix",
            (Self::FireControlSupercomputing, _) => "neuromorphic_radar",
            (Self::HeavyNavalOrdnance, 0) => "coilgun_spinal",
            (Self::HeavyNavalOrdnance, _) => "thermal_fel_lance",
            (Self::ClosedLoopBiosphere, 0) => "algae_bioreactor",
            (Self::ClosedLoopBiosphere, _) => "synthetic_cycle_dome",
        };
        let (rid, rzh, _, _, _, _) = self.route_mapping_for_lineage(probe);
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
pub fn rd_gen_thresholds_from_spec(
    spec: &sc_v2_data::types::RdSpecializationData,
) -> [i64; 5] {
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
/// prioritizes `world.data().shipbuilding_formulas.rd_specialization.fom_gen_thresholds_bp`
/// (preserving support for direct `world.rules_cfg.rd_gen_metric_thresholds_bp` overrides in tests).
#[inline]
pub fn resolve_world_rd_gen_thresholds_bp(world: &WorldV2) -> [i64; 5] {
    let spec = &world.data().shipbuilding_formulas.rd_specialization;
    let base = sc_v2_data::types::CompiledV2Data::official_base();
    if spec.fom_gen_thresholds_bp
        != base
            .shipbuilding_formulas
            .rd_specialization
            .fom_gen_thresholds_bp
    {
        return rd_gen_thresholds_from_spec(spec);
    }
    if world.rules_cfg.rd_gen_metric_thresholds_bp != base.rules.rd_gen_metric_thresholds_bp {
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
    classify_gen_from_fom_bp(fom_bp, &th)
}

#[inline]
pub fn baseline_fom_for_gen(gen: u8, thresholds: &[i64; 5]) -> i64 {
    match gen {
        0 | 1 => 10_000,
        g => {
            let idx = (g.min(MAX_TECH_GEN) - 2) as usize;
            thresholds[idx] + 60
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
    let gen1_floor = spec.fom_gen_thresholds_bp.first().copied().unwrap_or(10_000);
    let th = rd_gen_thresholds_from_spec(spec);
    let span_bp = match current_gen {
        0 | 1 => th[0] - gen1_floor,
        2 => th[1] - th[0],
        3 => th[2] - th[1],
        4 => th[3] - th[2],
        _ => th[4] - th[3],
    };
    Milli(span_bp.max(200) * 1_000)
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

/// Evaluate `shipbuilding/ship_pricing_and_revision.lua::evaluate_rd_generation_and_climate`
/// on the monthly boundary (`0` daily calls!), falling back cleanly to Layer-1 `RdSpecializationData`
/// when `lua-runtime` is disabled.
/// Returns `(certified_gen, corp_forced_broad_rd, vendor_rd_agility_mult_bp)`.
fn eval_monthly_rd_generation_and_climate(
    world: &WorldV2,
    figure_of_merit_bp: i64,
    private_capital_index_bp: i64,
    fallback_thresholds: &[i64; 5],
) -> (u8, bool, i64) {
    let rcfg = &world.data().shipbuilding_formulas.rd_specialization;
    let fallback_gen = classify_gen_from_fom_bp(figure_of_merit_bp, fallback_thresholds);
    let fallback_forced = private_capital_index_bp < rcfg.private_capital_broad_rd_threshold_bp;
    let fallback_vendor_mult = (8_500 + (private_capital_index_bp * 4_500) / 10_000)
        .clamp(7_000, rcfg.vendor_agility_max_mult_bp.max(7_000));

    let ctx = serde_json::json!({
        "figure_of_merit_bp": figure_of_merit_bp,
        "private_capital_index_bp": private_capital_index_bp,
    });
    if let Ok(val) = crate::v2::policy_host::eval_world_lua_policy(
        world,
        "shipbuilding/ship_pricing_and_revision.lua",
        "evaluate_rd_generation_and_climate",
        &ctx,
    ) {
        let certified_gen = val
            .get("certified_gen")
            .and_then(|v| v.as_u64())
            .map(|g| (g.clamp(1, u64::from(MAX_TECH_GEN))) as u8)
            .unwrap_or(fallback_gen);
        let corp_forced_broad_rd = val
            .get("corp_forced_broad_rd")
            .and_then(|v| v.as_bool())
            .unwrap_or(fallback_forced);
        let vendor_rd_agility_mult_bp = val
            .get("vendor_rd_agility_mult_bp")
            .and_then(|v| v.as_i64())
            .map(|m| m.clamp(5_500, 30_000))
            .unwrap_or(fallback_vendor_mult);
        return (
            certified_gen,
            corp_forced_broad_rd,
            vendor_rd_agility_mult_bp,
        );
    }

    (fallback_gen, fallback_forced, fallback_vendor_mult)
}

/// Outcome-constrained physical mastery ceiling (`10_000 ..= specialist_cap_bp`), evaluating
/// the Lua-baked `rd_focus_ceiling_bonus_1d` LUT (`0..=4_000 bp`) with `0` runtime Lua VM calls!
pub fn compute_domain_achievable_ceiling_bp_with_bundle(
    data: &sc_v2_data::types::CompiledV2Data,
    luts: Option<&sc_v2_data::ops::lut::BakedLutBank>,
    focus_share_bp: u16,
    monthly_budget: Milli,
    empirical_samples: u32,
    generalist_cap_bp: i64,
    specialist_cap_bp: i64,
) -> i64 {
    if monthly_budget <= Milli::ZERO || focus_share_bp == 0 {
        return 10_000;
    }
    let gen_cap = generalist_cap_bp.clamp(10_800, 12_800);
    let spec_cap = specialist_cap_bp.max(gen_cap + 500).min(14_800);

    let budget_cr = (monthly_budget.raw() / 1_000).clamp(1, 3_000) as i128;
    let invest_bp = ((isqrt_i128(budget_cr * 100) * 72) / 10).min(1_050) as i64;

    let s_clamped = i64::from(focus_share_bp.min(10_000));
    let s = s_clamped as i128;
    let focus_bp = luts
        .and_then(|l| l.eval_1d("rd_focus_ceiling_bonus_1d", s_clamped))
        .unwrap_or_else(|| {
            let rcfg = &data.shipbuilding_formulas.rd_specialization;
            let lin = (s * (rcfg.focus_linear_gain_bp as i128) + 5_000) / 10_000;
            let s2 = (s * s + 5_000) / 10_000;
            let quad = (s2 * (rcfg.focus_quad_gain_bp as i128) + 5_000) / 10_000;
            ((lin + quad) as i64).clamp(0, 4_000)
        });

    let sample_bp = ((isqrt_i128((empirical_samples as i128) * 100) * 65) / 10).min(680) as i64;

    // Organizational focus envelope:
    // - 6-way generalist (`s <= 1_750 bp` ~ 16.7%) strictly asymptotes at `gen_cap` (`11_450 bp`, Gen.3);
    // - Smoothly opens to `spec_cap` (`13_400 bp`, Gen.6) as focus concentration approaches 85%-100%!
    let focus_envelope_bp = if s <= 1_750 {
        gen_cap
    } else {
        let span_s = (s - 1_750).min(8_250);
        gen_cap + (((spec_cap - gen_cap) as i128 * span_s) / 8_250) as i64
    };

    let raw_ceil = 10_000 + invest_bp + focus_bp + sample_bp;
    raw_ceil.min(focus_envelope_bp).clamp(10_000, spec_cap)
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
    compute_domain_achievable_ceiling_bp_with_bundle(
        world.data(),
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
    let cur = cur_fom_bp.max(10_000);
    if monthly_budget <= Milli::ZERO || cur >= ceiling_bp {
        return cur;
    }
    let gap = (ceiling_bp - cur) as i128;
    let b_scaled = (monthly_budget.raw().max(0) as i128) / 10;
    let s = (focus_share_bp.min(10_000)) as i128;
    let vel_base = (isqrt_i128(b_scaled) * 31 * (7_200 + (s * 4_800) / 10_000)) / 100_000;
    let gap_pull = (vel_base * (gap + 380)) / (gap + 860);

    // High-altitude precision resistance: 1.0x at 10,000 bp, ~6x at Gen.3, ~12x at Gen.4, ~20x at Gen.5+
    let h = (cur - 10_000).max(0) as i128;
    let alt_drag_milli = 1_000 + (h * h) / 380;
    let damped = (((gap_pull * 1_000) / alt_drag_milli) * (damping_bp.clamp(2_000, 17_500) as i128))
        / 10_000;
    let step = (damped as i64).max(4).min(ceiling_bp - cur);
    cur + step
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
        let (rid, rzh) = frontier.default_route_for_corp("corp_0");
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
        let mut frontiers = BTreeMap::new();
        for f in TechFrontier::ALL {
            frontiers.insert(f, CorpFrontierProgress::new(f));
        }
        Self {
            active_frontiers: Vec::new(),
            monthly_budget_per_frontier: Milli::from_int(100),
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
}

impl CorpFrontierRdPlan {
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
        let active_count = TechFrontier::ALL
            .into_iter()
            .filter(|&f| self.budget_for_frontier(f) > Milli::ZERO)
            .count();
        let org_multiplier = 1i64;
        let b = self.monthly_budget_per_frontier.max(Milli::ZERO);
        let base_cost_sum = self.total_active_budget();
        let mut maint_cr: i64 = 0;
        for p in self.frontiers.values() {
            // High-precision cleanroom maintenance applies only above industrial Gen.3 (`>= Gen.4`),
            // reflecting the real cost of holding sub-micron pinnacle tolerances!
            if p.own_gen > 3 {
                maint_cr = maint_cr.saturating_add(
                    ((p.own_gen - 3) as i64).saturating_mul(FRONTIER_MAINT_PER_GEN_CR),
                );
            }
        }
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
        (1_000..=4_900).contains(&self.corp_equity_bp)
    }

    #[inline]
    pub fn volume_learning_mult_bp(&self) -> i64 {
        if self.is_full_buyout() {
            FULL_BUYOUT_VOLUME_LEARNING_MULT_BP
        } else {
            10_000
        }
    }

    #[inline]
    pub fn conglomerate_damping_bp(&self) -> i64 {
        if self.is_full_buyout() {
            FULL_BUYOUT_CONGLOMERATE_DAMPING_BP
        } else {
            10_000
        }
    }

    pub fn enterprise_valuation(&self, cash_balance: Milli) -> Milli {
        let gen_bonus = Milli::from_int((self.tech_gen.saturating_sub(1) as i64) * 650);
        let order_bonus = Milli::from_int((self.last_month_civilian_orders.min(20) as i64) * 35);
        self.base_enterprise_valuation + gen_bonus + order_bonus + cash_balance.mul_bp(5_000)
    }

    /// Cost to increase stake from `self.corp_equity_bp` to `target_share_bp`.
    /// Full buyout (`10_000 bp`) includes a `25%` control acquisition premium.
    pub fn equity_acquisition_cost(&self, target_share_bp: u16, cash_balance: Milli) -> Milli {
        if target_share_bp <= self.corp_equity_bp {
            return Milli::ZERO;
        }
        let delta_bp = (target_share_bp - self.corp_equity_bp) as i64;
        let ev = self.enterprise_valuation(cash_balance);
        let raw_slice = ev.mul_bp(delta_bp);
        if target_share_bp >= 10_000 {
            raw_slice.mul_bp(12_500)
        } else {
            raw_slice
        }
    }

    /// Precomputed vendor patent license fee quotes `(upfront_fee, per_hull_royalty)` for a Corp.
    pub fn license_fee_quote(&self, corp_id: &str, mode: VendorLicenseMode) -> (Milli, Milli) {
        if self.is_full_buyout() && self.equity_holder_corp.as_deref() == Some(corp_id) {
            return (Milli::ZERO, Milli::ZERO);
        }
        let g = (self.tech_gen.max(1)) as i64;
        let (base_upfront, base_royalty) = match mode {
            VendorLicenseMode::SingleHull => (Milli::from_int(130 * g), Milli::ZERO),
            VendorLicenseMode::PerHull => (Milli::from_int(220 * g), Milli::from_int(55 * g)),
            VendorLicenseMode::Exclusive => (Milli::from_int(620 * g), Milli::ZERO),
        };
        if self.is_minority_symbiosis() && self.equity_holder_corp.as_deref() == Some(corp_id) {
            (
                base_upfront.mul_bp(MINORITY_LICENSE_DISCOUNT_BP),
                base_royalty.mul_bp(MINORITY_LICENSE_DISCOUNT_BP),
            )
        } else {
            (base_upfront, base_royalty)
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

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::Hauling => "城际货运驳船",
            Self::Mining => "小行星采矿船",
            Self::SolarHarvest => "日冕采能传输艇",
            Self::DeepSurvey => "商业深空勘探艇",
        }
    }

    pub fn required_frontiers(self) -> [TechFrontier; 2] {
        match self {
            Self::Hauling => [
                TechFrontier::MagneticTorchPropulsion,
                TechFrontier::KeelGravityMaterials,
            ],
            Self::Mining => [
                TechFrontier::HeavyNavalOrdnance,
                TechFrontier::KeelGravityMaterials,
            ],
            Self::SolarHarvest => [
                TechFrontier::ThermalSuperconductors,
                TechFrontier::ClosedLoopBiosphere,
            ],
            Self::DeepSurvey => [
                TechFrontier::FireControlSupercomputing,
                TechFrontier::MagneticTorchPropulsion,
            ],
        }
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
        let (def_rid, def_rzh) = frontier.default_route_for_corp(corp_id);
        let (mut best_fom, mut best_gen, mut best_rid, mut best_rzh) = self
            .corp_rd_plans
            .get(corp_id)
            .and_then(|p| p.frontiers.get(&frontier))
            .map(|fp| {
                let fom = fp
                    .figure_of_merit_bp
                    .max(baseline_fom_for_gen(fp.own_gen, thresholds));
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
        let pub_fom = baseline_fom_for_gen(pub_gen, thresholds);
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
                    let vfom = v
                        .figure_of_merit_bp
                        .max(baseline_fom_for_gen(lic.licensed_gen.max(v.tech_gen), thresholds));
                    let (rid, rzh) = v
                        .lineage_for_frontier(frontier)
                        .unwrap_or((def_rid, def_rzh));
                    (vfom, rid.to_string(), rzh.to_string())
                } else {
                    (
                        baseline_fom_for_gen(lic.licensed_gen, thresholds),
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
                    .max(baseline_fom_for_gen(v.tech_gen, thresholds));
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
        self.effective_corp_frontier_profile(corp_id, frontier, &th)
            .0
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
        let (_, struct_fom_bp, _, _) =
            self.effective_corp_frontier_profile(corp_id, TechFrontier::KeelGravityMaterials, thresholds);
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
        self.unlocked_keel_materials_with_thresholds(corp_id, &th)
    }

    pub fn unlocked_keel_materials(&self, corp_id: &str) -> Vec<KeelMaterialTier> {
        let base = sc_v2_data::types::CompiledV2Data::official_base();
        self.unlocked_keel_materials_with_data(corp_id, &base)
    }
}

// ============================= 6. Genesis & Lazy Seeding =============================

struct VendorSeedSpec {
    id: &'static str,
    name: &'static str,
    primary_frontier: TechFrontier,
    primary_lineage_id: &'static str,
    primary_lineage_zh: &'static str,
    secondary_frontier: Option<TechFrontier>,
    secondary_lineage_id: Option<&'static str>,
    secondary_lineage_zh: Option<&'static str>,
    start_gen: u8,
    rd_reinvest_bp: u16,
    base_part_price_cr: i64,
    base_valuation_cr: i64,
}

const VENDOR_SEEDS: [VendorSeedSpec; 10] = [
    VendorSeedSpec {
        id: "tianshu_lattice",
        name: "天枢碳晶架构局",
        primary_frontier: TechFrontier::KeelGravityMaterials,
        primary_lineage_id: "carbon_lattice",
        primary_lineage_zh: "碳纳米晶格编织流派",
        secondary_frontier: None,
        secondary_lineage_id: None,
        secondary_lineage_zh: None,
        start_gen: 2,
        rd_reinvest_bp: 3_800,
        base_part_price_cr: 95,
        base_valuation_cr: 2_600,
    },
    VendorSeedSpec {
        id: "xuantie_mechanics",
        name: "玄铁重工力学所",
        primary_frontier: TechFrontier::KeelGravityMaterials,
        primary_lineage_id: "gravimetric_prestress",
        primary_lineage_zh: "引力预应力张拉流派",
        secondary_frontier: None,
        secondary_lineage_id: None,
        secondary_lineage_zh: None,
        start_gen: 2,
        rd_reinvest_bp: 3_400,
        base_part_price_cr: 88,
        base_valuation_cr: 2_400,
    },
    VendorSeedSpec {
        id: "chiyao_torch",
        name: "赤曜磁火炬动力公司",
        primary_frontier: TechFrontier::MagneticTorchPropulsion,
        primary_lineage_id: "z_pinch_torch",
        primary_lineage_zh: "轴向磁箍缩火炬流派",
        secondary_frontier: None,
        secondary_lineage_id: None,
        secondary_lineage_zh: None,
        start_gen: 2,
        rd_reinvest_bp: 4_200,
        base_part_price_cr: 105,
        base_valuation_cr: 2_800,
    },
    VendorSeedSpec {
        id: "cangqiong_drive",
        name: "苍穹远航推进联合体",
        primary_frontier: TechFrontier::MagneticTorchPropulsion,
        primary_lineage_id: "helicon_mirror_drive",
        primary_lineage_zh: "螺旋波磁镜等离子流派",
        secondary_frontier: None,
        secondary_lineage_id: None,
        secondary_lineage_zh: None,
        start_gen: 1,
        rd_reinvest_bp: 3_600,
        base_part_price_cr: 82,
        base_valuation_cr: 2_100,
    },
    VendorSeedSpec {
        id: "hanxing_cryo",
        name: "寒星超导热控院",
        primary_frontier: TechFrontier::ThermalSuperconductors,
        primary_lineage_id: "cryo_flux_bus",
        primary_lineage_zh: "液氦超导磁通母线流派",
        secondary_frontier: None,
        secondary_lineage_id: None,
        secondary_lineage_zh: None,
        start_gen: 2,
        rd_reinvest_bp: 4_000,
        base_part_price_cr: 92,
        base_valuation_cr: 2_500,
    },
    VendorSeedSpec {
        id: "liujin_thermal",
        name: "流金热力学技术社",
        primary_frontier: TechFrontier::ThermalSuperconductors,
        primary_lineage_id: "liquid_metal_droplet",
        primary_lineage_zh: "液态金属微滴排热流派",
        secondary_frontier: Some(TechFrontier::HeavyNavalOrdnance),
        secondary_lineage_id: Some("thermal_fel_lance"),
        secondary_lineage_zh: Some("热泵自由电子高能束流派"),
        start_gen: 2,
        rd_reinvest_bp: 3_500,
        base_part_price_cr: 90,
        base_valuation_cr: 2_550,
    },
    VendorSeedSpec {
        id: "lingmou_photonics",
        name: "灵眸光子火控集团",
        primary_frontier: TechFrontier::FireControlSupercomputing,
        primary_lineage_id: "photonic_matrix",
        primary_lineage_zh: "光子阵列弹道超算流派",
        secondary_frontier: None,
        secondary_lineage_id: None,
        secondary_lineage_zh: None,
        start_gen: 2,
        rd_reinvest_bp: 4_400,
        base_part_price_cr: 98,
        base_valuation_cr: 2_700,
    },
    VendorSeedSpec {
        id: "tianheng_avionics",
        name: "天衡星舰电子研究院",
        primary_frontier: TechFrontier::FireControlSupercomputing,
        primary_lineage_id: "neuromorphic_radar",
        primary_lineage_zh: "脉冲抗扰相控阵流派",
        secondary_frontier: Some(TechFrontier::ClosedLoopBiosphere),
        secondary_lineage_id: Some("synthetic_cycle_dome"),
        secondary_lineage_zh: Some("合成碳氮闭环维生流派"),
        start_gen: 1,
        rd_reinvest_bp: 3_200,
        base_part_price_cr: 84,
        base_valuation_cr: 2_200,
    },
    VendorSeedSpec {
        id: "leiting_ordnance",
        name: "雷霆重装军械制造局",
        primary_frontier: TechFrontier::HeavyNavalOrdnance,
        primary_lineage_id: "coilgun_spinal",
        primary_lineage_zh: "多级磁阻脊柱电磁炮流派",
        secondary_frontier: None,
        secondary_lineage_id: None,
        secondary_lineage_zh: None,
        start_gen: 2,
        rd_reinvest_bp: 3_900,
        base_part_price_cr: 102,
        base_valuation_cr: 2_650,
    },
    VendorSeedSpec {
        id: "qingnang_biosphere",
        name: "青囊深空生态科技",
        primary_frontier: TechFrontier::ClosedLoopBiosphere,
        primary_lineage_id: "algae_bioreactor",
        primary_lineage_zh: "微藻光生物反应穹顶流派",
        secondary_frontier: None,
        secondary_lineage_id: None,
        secondary_lineage_zh: None,
        start_gen: 2,
        rd_reinvest_bp: 2_900,
        base_part_price_cr: 86,
        base_valuation_cr: 2_300,
    },
];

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

    let book = &mut world.contracts.patent_ecosystem;
    for cid in corp_ids {
        let plan = book.corp_rd_plans.entry(cid.clone()).or_default();
        for f in TechFrontier::ALL {
            let (rid, rzh) = f.default_route_for_corp(&cid);
            let fp = plan
                .frontiers
                .entry(f)
                .or_insert_with(|| CorpFrontierProgress::new(f));
            if fp.route_id.is_empty() || cid != "corp_0" && fp.own_gen <= 1 && fp.empirical_samples == 0 {
                fp.route_id = rid.to_string();
                fp.route_zh = rzh.to_string();
            }
            if fp.figure_of_merit_bp < 10_000 {
                fp.figure_of_merit_bp = baseline_fom_for_gen(fp.own_gen, &thresholds);
            }
        }
    }

    if book.vendors.is_empty() {
        for (idx, spec) in VENDOR_SEEDS.iter().enumerate() {
            let home_pid = if polity_ids.is_empty() {
                fallback_polity.clone()
            } else {
                polity_ids[idx % polity_ids.len()].clone()
            };
            let init_fom = if spec.start_gen >= 2 {
                thresholds[0] + 110
            } else {
                10_180
            };
            let v_ceil = if spec.secondary_frontier.is_none() {
                spec_cap
            } else {
                spec_cap.saturating_sub(420)
            };
            book.vendors.insert(
                spec.id.to_string(),
                ComponentVendorRecord {
                    id: spec.id.to_string(),
                    name: spec.name.to_string(),
                    home_polity_id: home_pid,
                    primary_frontier: spec.primary_frontier,
                    primary_lineage_id: spec.primary_lineage_id.to_string(),
                    primary_lineage_zh: spec.primary_lineage_zh.to_string(),
                    secondary_frontier: spec.secondary_frontier,
                    secondary_lineage_id: spec.secondary_lineage_id.map(str::to_string),
                    secondary_lineage_zh: spec.secondary_lineage_zh.map(str::to_string),
                    tech_gen: spec.start_gen,
                    mil_spec_gen: spec.start_gen.saturating_sub(1).max(1),
                    rd_progress: Milli::ZERO,
                    figure_of_merit_bp: init_fom,
                    achievable_ceiling_bp: v_ceil,
                    rd_reinvest_bp: spec.rd_reinvest_bp,
                    base_part_price: Milli::from_int(spec.base_part_price_cr),
                    base_enterprise_valuation: Milli::from_int(spec.base_valuation_cr),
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

    for pid in &polity_ids {
        book.civilian_demand
            .by_polity
            .entry(pid.clone())
            .or_insert_with(|| PolityCivilianDemandState {
                polity_id: pid.clone(),
                target_hauling_hulls: 4,
                target_mining_hulls: 3,
                target_solar_hulls: 2,
                target_survey_hulls: 2,
                active_civilian_hulls: 5,
                in_build_batches: Vec::new(),
                attrition_counter: 0,
                last_month_net_demand: 6,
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
                Milli::from_int(VENDOR_GENESIS_CAPITAL_CR),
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
            let pub_gen = gal_gen.saturating_sub(2).max(1);
            book.galactic_frontier_gen.insert(frontier, gal_gen);
            let prev_pub = book.public_pool_gen.insert(frontier, pub_gen).unwrap_or(1);
            if pub_gen > prev_pub {
                notes.push(format!(
                    "星际公共参照池扩散：「{}」前沿已达 Gen.{}，落后两代及以上的 Gen.{} 技术自动纳入低价公共参照池",
                    frontier.label_zh(),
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

    for cid in corp_ids {
        sync_corp_frontier_unlocks(world, &cid);
    }
    notes
}

/// Synchronizes a Corp's effective physical subsystem mastery (own R&D + bench-certified route +
/// vendor licenses + 100% vendor ownership + public pool) into `corp.unlocked_tags`,
/// `corp.science.materials`, and route-specific certified `ComponentDesignV2` SKUs so LEGO
/// Macro-Block shipbuilding and the 7 Component Workshops directly install real researched parts!
pub fn sync_corp_frontier_unlocks(world: &mut WorldV2, corp_id: &str) {
    let thresholds = resolve_world_rd_gen_thresholds_bp(world);
    let eff_profiles: Vec<(TechFrontier, u8, i64, String, String, u32, bool)> = TechFrontier::ALL
        .into_iter()
        .map(|f| {
            let eco = &world.contracts.patent_ecosystem;
            let (g, fom, rid, rzh) = eco.effective_corp_frontier_profile(corp_id, f, &thresholds);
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
                            let vfom = v.figure_of_merit_bp.max(baseline_fom_for_gen(
                                lic.licensed_gen.max(v.tech_gen),
                                &thresholds,
                            ));
                            let l_gen =
                                classify_gen_from_fom_bp(vfom, &thresholds).max(lic.licensed_gen);
                            l_gen >= g && v.cumulative_civilian_orders >= 12
                        })
                });
            let from_owned_vendor = g >= 2
                && eco.vendors.values().any(|v| {
                    v.is_full_buyout()
                        && v.equity_holder_corp.as_deref() == Some(corp_id)
                        && v.serves_frontier(f)
                        && {
                            let vfom = v
                                .figure_of_merit_bp
                                .max(baseline_fom_for_gen(v.tech_gen, &thresholds));
                            let vgen = classify_gen_from_fom_bp(vfom, &thresholds).max(v.tech_gen);
                            vgen >= g && v.cumulative_civilian_orders >= 12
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
    let now_day = world.clock.day;
    let world_law_epoch = world.law_epoch;

    let Some(corp) = world.corps.get_mut(corp_id) else {
        return;
    };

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
        if fom_bp < thresholds[0] && gen < 2 {
            continue;
        }
        corp.unlocked_tags
            .insert(format!("frontier_{}_gen{}", frontier.slug(), gen));
        match frontier {
            TechFrontier::KeelGravityMaterials => {
                if fom_bp >= thresholds[0] {
                    corp.unlocked_tags.insert("keel_carbon_nano".into());
                    corp.unlocked_tags.insert("macro_span_2".into());
                    corp.unlocked_tags.insert("proc_precision_light".into());
                    if let Some(mat) = corp.science.materials.get_mut(&MaterialFamily::Nanocomposite)
                    {
                        mat.characterization_bp =
                            mat.characterization_bp.max(5_200 + ((fom_bp - 10_000).max(0) as u32));
                        mat.grade_unlocked = mat.grade_unlocked.max(gen);
                    }
                }
                if fom_bp >= thresholds[1] {
                    corp.unlocked_tags
                        .insert("keel_inertial_gravity_mesh".into());
                    corp.unlocked_tags.insert("macro_span_4".into());
                    if let Some(mat) = corp
                        .science
                        .materials
                        .get_mut(&MaterialFamily::MetamaterialArmor)
                    {
                        mat.characterization_bp = mat
                            .characterization_bp
                            .max(6_400 + ((fom_bp - thresholds[0]).max(0) as u32));
                        mat.grade_unlocked = mat.grade_unlocked.max(gen);
                    }
                }
            }
            TechFrontier::MagneticTorchPropulsion => {
                corp.unlocked_tags.insert("thruster_t3".into());
                if let Some(law) = corp
                    .science
                    .physics_laws
                    .get_mut(&PhysicsDomain::Magnetoplasma)
                {
                    law.fit_precision_bp =
                        law.fit_precision_bp.max(5_200 + ((fom_bp - 10_000).max(0) as u32));
                }
            }
            TechFrontier::ThermalSuperconductors => {
                corp.unlocked_tags.insert("proc_cryo_thermal".into());
                if let Some(mat) = corp
                    .science
                    .materials
                    .get_mut(&MaterialFamily::Superconductor)
                {
                    mat.characterization_bp =
                        mat.characterization_bp.max(5_800 + ((fom_bp - 10_000).max(0) as u32));
                    mat.grade_unlocked = mat.grade_unlocked.max(gen);
                }
            }
            TechFrontier::FireControlSupercomputing => {
                corp.unlocked_tags.insert("automation_t3".into());
            }
            TechFrontier::HeavyNavalOrdnance => {
                corp.unlocked_tags.insert("armor_t3".into());
                corp.unlocked_tags.insert("proc_mil_spec".into());
                if let Some(mat) = corp.science.materials.get_mut(&MaterialFamily::Superalloy) {
                    mat.characterization_bp =
                        mat.characterization_bp.max(5_400 + ((fom_bp - 10_000).max(0) as u32));
                    mat.grade_unlocked = mat.grade_unlocked.max(gen);
                }
            }
            TechFrontier::ClosedLoopBiosphere => {
                corp.unlocked_tags.insert("biosphere_closed_loop".into());
            }
        }

        // Materialize or refresh the route-specific certified component SKU whose physical vectors
        // reflect BOTH the exact engineering school (`route_id`, e.g. high-Isp vs high-thrust)
        // AND the continuous physical `fom_bp` (`10_650..=13_400 bp`)!
        let (canon_rid, _, cat, sub, mat_fam, proc_id) =
            frontier.route_mapping_for_lineage(&route_id);
        let comp_id = format!("comp_frontier_{}_gen{}", frontier.slug(), gen);
        let inten = (4_600 + ((fom_bp - 10_000).clamp(0, 3_600) as u16)).min(8_800);
        let tune = 6_600u16;
        let mut specs = evaluate_component_specs(
            &corp.science,
            cat,
            sub,
            mat_fam,
            proc_id,
            inten,
            tune,
            false,
        );
        // Align innovation_score_bp directly with achieved physical Figure-of-Merit (`10_650..=13_450 bp`)
        let clamped_fom = fom_bp.clamp(10_000, 13_500) as u32;
        specs.innovation_score_bp = clamped_fom;

        let target_mature = (9_350 + (gen as u32) * 80).min(9_880);
        let init_teething =
            (8_200u32.saturating_sub((gen.saturating_sub(2) as u32) * 120)).clamp(7_550, 8_250);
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
            if vendor_or_public_proven {
                tel.fleet_operating_part_months = tel.fleet_operating_part_months.max(140);
            }
            tel.fleet_operating_part_months = tel
                .fleet_operating_part_months
                .max((own_empirical_samples as u64) * 3);
            let m = compute_duane_matured_reliability_bp(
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
        specs.reliability_bp = matured_rel;

        let cname = format!("{}·{} (Gen.{})", frontier.label_zh(), route_zh, gen);
        let (next_rev, needs_upsert, prev_tests_run, prev_patent_id, prev_built_units, prev_created_day) =
            if let Some(c) = corp.science.components.get(&comp_id) {
                let prev_rel = c.predicted_specs.reliability_bp;
                let changed = c.subtype != sub
                    || c.predicted_specs.innovation_score_bp.saturating_add(40) < clamped_fom
                    || specs.reliability_bp > prev_rel.saturating_add(40);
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
    measured_specs: & crate::v2::types::ComponentSpecsV2,
    certified: bool,
) -> Vec<String> {
    ensure_patent_ecosystem_initialized(world);
    let mut notes = Vec::new();
    let frontier = TechFrontier::from_component_category(category);
    let thresholds = resolve_world_rd_gen_thresholds_bp(world);
    let spec_cap = world.rules_cfg.rd_specialist_ceiling_bp;
    let measured_fom =
        crate::v2::corp_science::compute_component_physical_fom_bp(measured_specs, category)
            .min(spec_cap);
    let (canon_rid, canon_rzh, _, _, _, _) = frontier.route_mapping_for_lineage(subtype);

    let mut promoted_to: Option<(u8, i64, String)> = None;
    if let Some(plan) = world.contracts.patent_ecosystem.corp_rd_plans.get_mut(corp_id) {
        let fp = plan
            .frontiers
            .entry(frontier)
            .or_insert_with(|| CorpFrontierProgress::new(frontier));
        fp.empirical_samples = fp
            .empirical_samples
            .saturating_add(if certified { 4 } else { 2 });
        if certified {
            fp.route_id = canon_rid.to_string();
            fp.route_zh = canon_rzh.to_string();
            if measured_fom > fp.figure_of_merit_bp {
                fp.figure_of_merit_bp = measured_fom;
            }
            let new_gen = classify_gen_from_fom_bp(fp.figure_of_merit_bp, &thresholds);
            if new_gen > fp.own_gen {
                fp.own_gen = new_gen;
                fp.mil_spec_gen = new_gen;
                promoted_to = Some((new_gen, fp.figure_of_merit_bp, fp.route_zh.clone()));
            }
        }
    }

    if let Some((new_gen, fom, rzh)) = promoted_to {
        let _ = recompute_galactic_frontier_and_public_pool(world);
        notes.push(format!(
            "工程指标达标定代：「{}」经台架实测（{} · 物理品质因数 {}.{:02}x）跨过客观代际标尺线，正式定代为 Gen.{}！",
            frontier.label_zh(),
            rzh,
            fom / 10_000,
            (fom % 10_000) / 100,
            new_gen
        ));
    } else if certified {
        sync_corp_frontier_unlocks(world, corp_id);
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

    // Pure-integer empirical FoM matching `scripts/v2/cosmos/eval.lua::compute_fom_bp`.
    let instab = measured_instability_bp.clamp(0, 10_000);
    let instab_pen = if instab <= 1_800 {
        instab / 12
    } else {
        150 + (instab - 1_800) / 2
    };
    let heat_pen = if measured_heat_bp > 12_500 {
        (measured_heat_bp - 12_500) / 5
    } else if measured_heat_bp < 9_500 {
        -((9_500 - measured_heat_bp) / 10)
    } else {
        0
    };
    let eff = measured_y_bp - instab_pen - heat_pen;
    let discovered_fom_bp = if eff <= 10_000 {
        eff.clamp(7_000, 10_000)
    } else {
        let excess = eff - 10_000;
        let raw_fom = 10_000 + ((excess * 92 + 50) / 100);
        let knee = 12_800;
        let headroom = 650;
        if raw_fom <= knee {
            raw_fom
        } else {
            let ov = raw_fom - knee;
            (knee + (ov * headroom + (ov + headroom) / 2) / (ov + headroom)).clamp(10_000, 13_450)
        }
    };

    let mut notes = Vec::new();
    let mut promoted_to: Option<(u8, i64)> = None;
    let mut fom_improved = false;
    if let Some(plan) = world.contracts.patent_ecosystem.corp_rd_plans.get_mut(corp_id) {
        let active_cnt = plan.active_frontiers.len();
        let is_active = plan.active_frontiers.contains(&frontier);
        let fp = plan
            .frontiers
            .entry(frontier)
            .or_insert_with(|| CorpFrontierProgress::new(frontier));
        fp.empirical_samples = fp
            .empirical_samples
            .saturating_add(if failure_code == 0 { 2 } else { 1 });

        if failure_code == 0 && discovered_fom_bp > fp.figure_of_merit_bp {
            // Focused domains can ride empirical discoveries all the way to the specialist ceiling;
            // unfocused or sprawling domains cap at generalist / active achievable ceiling.
            let focus_ceiling = if is_active && active_cnt <= 2 {
                spec_cap
            } else if is_active {
                fp.achievable_ceiling_bp.max(gen_cap)
            } else {
                gen_cap
            };
            let target_fom = discovered_fom_bp.min(focus_ceiling).min(spec_cap);
            if target_fom > fp.figure_of_merit_bp {
                let delta = ((target_fom - fp.figure_of_merit_bp) * 45 / 100).max(120);
                fp.figure_of_merit_bp = (fp.figure_of_merit_bp + delta).min(target_fom);
                fom_improved = true;
                let new_gen = classify_gen_from_fom_bp(fp.figure_of_merit_bp, &thresholds);
                if new_gen > fp.own_gen {
                    fp.own_gen = new_gen;
                    fp.mil_spec_gen = new_gen;
                    promoted_to = Some((new_gen, fp.figure_of_merit_bp));
                }
            }
        }
    }

    if let Some((new_gen, fom)) = promoted_to {
        let _ = recompute_galactic_frontier_and_public_pool(world);
        notes.push(format!(
            "宇宙物理实证突破：「{}」通过付费探针发现高产稳态区（实测 FoM {}.{:02}x），跨过标尺线晋升至 Gen.{}！",
            frontier.label_zh(),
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
    if monthly_budget_per_frontier.raw() < 0
        || monthly_budget_per_frontier > Milli::from_int(5_000)
    {
        return Err(CoreError::InvalidAction(
            "单领域月度科研预算须在 0 ..= 5000 信用币之间".into(),
        ));
    }

    let mut parsed = Vec::new();
    for raw in &frontiers {
        let f = TechFrontier::parse(raw).ok_or_else(|| {
            CoreError::InvalidAction(format!(
                "未知核心工程领域 `{raw}`（可选：KeelGravityMaterials, MagneticTorchPropulsion, ThermalSuperconductors, FireControlSupercomputing, HeavyNavalOrdnance, ClosedLoopBiosphere）"
            ))
        })?;
        if !parsed.contains(&f) {
            parsed.push(f);
        }
    }
    if !parsed.is_empty() && monthly_budget_per_frontier < Milli::from_int(20) {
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
        .or_default();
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
            .or_insert_with(|| CorpFrontierProgress::new(f));
        fp.focus_share_bp = share;
        fp.achievable_ceiling_bp = if b > Milli::ZERO {
            compute_domain_achievable_ceiling_bp_with_bundle(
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
    let quote = plan.quote();
    plan.last_month_org_multiplier = quote.org_multiplier;
    plan.last_month_required_cost = quote.total_monthly_required;

    if let Some(corp) = world.corps.get_mut(corp_id) {
        corp.tutorial.science_configured = true;
    }

    if parsed.is_empty() {
        return Ok(format!(
            "已暂停六大工程领域月度研发（高精洁净室维持费 {}/月）",
            fmt_milli(quote.frontier_maintenance_cost)
        ));
    }
    let names: Vec<&str> = parsed.iter().map(|f| f.label_zh()).collect();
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

    let (frontier, tech_gen, title) = if let Some(f) = TechFrontier::parse(&frontier_or_patent_id)
    {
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
                f.label_zh()
            )));
        }
        (
            f,
            own_gen,
            format!("{} Gen.{} 核心专利包", f.label_zh(), own_gen),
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
        let derived_gen = if pat.innovation_score_bp >= 13_000 {
            4
        } else if pat.innovation_score_bp >= 11_800 {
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
            frontier.label_zh(),
            gal_gen
        )));
    }

    let max_upfront = Milli::from_int((tech_gen as i64) * 900);
    let max_royalty = Milli::from_int((tech_gen as i64) * 160);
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
        let reserve = Milli::from_int(300);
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
    let upfront_fee = Milli::from_int((clamped_gen as i64) * 140);
    let per_hull_royalty = Milli::from_int((clamped_gen as i64) * 38);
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
            .filter(|l| l.active && !l.in_public_pool && l.owner_house_id.as_deref() == Some(clean_hid))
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
            .is_some_and(|r| !matches!(r.state, crate::v2::voyagers::VoyageCharterStage::Dissolved { .. }));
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
                v_listing.upfront_fee.mul_bp(7_000).max(Milli::from_int(60)),
                Milli::ZERO,
            ),
            VendorLicenseMode::PerHull => (v_listing.upfront_fee, v_listing.per_hull_royalty),
            VendorLicenseMode::Exclusive => (
                Milli(v_listing.upfront_fee.raw().saturating_mul(3)),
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
        let (upfront, royalty) = vendor.license_fee_quote(corp_id, mode);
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
    if let Some(vendor) = world.contracts.patent_ecosystem.vendors.get_mut(&vid) {
        vendor.monthly_revenue_acc += upfront_fee;
        if mode == VendorLicenseMode::Exclusive {
            vendor.exclusive_licensee_corp = Some(corp_id.to_string());
            vendor.exclusive_until_month = now_month + 24;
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
    let frontier_labels: Vec<&str> = frontiers.iter().map(|f| f.label_zh()).collect();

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
        .unlocked_keel_materials_with_thresholds(corp_id, &thresholds)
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
    let valid_band = (1_000..=4_900).contains(&target_share_bp) || target_share_bp == 10_000;
    if !valid_band {
        return Err(CoreError::InvalidAction(format!(
            "目标持股比例 `{target_share_bp} bp` 不符合星际部件商资本章程：仅允许「参股共生 (1000..=4900 bp = 10%–49%)」或「全资控股吞并 (10000 bp = 100%)」"
        )));
    }

    let (vname, vacc, v_home_pid, cur_bp, holder, cost) = {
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
        let cost = vendor.equity_acquisition_cost(target_share_bp, v_cash);
        (
            vendor.name.clone(),
            vendor.account_id(),
            vendor.home_polity_id.clone(),
            vendor.corp_equity_bp,
            vendor.equity_holder_corp.clone(),
            cost,
        )
    };
    let _ = holder;

    let corp_acc = AccountId::Corp(corp_id.to_string());
    let have = world.ledger.balance(&corp_acc);
    if have < cost {
        return Err(CoreError::InvalidAction(format!(
            "公司现金不足：收购「{vname}」股权 ({cur_bp} -> {target_share_bp} bp) 需 {}，当前现金 {}",
            fmt_milli(cost),
            fmt_milli(have)
        )));
    }

    // 50% primary capital injection into Vendor NpcEco, 50% secondary buyout paid to private founder Households!
    let to_vendor = cost.mul_bp(5_000);
    let to_founders = cost - to_vendor;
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
            fmt_milli(Milli::from_int(ANTI_MONOPOLY_LEVY_PER_VENDOR_CR)),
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

fn settle_corp_multi_frontier_rd_month(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    let mut notes = Vec::new();
    let corp_ids: Vec<String> = world.corps.keys().cloned().collect();
    let gen_cap = world.rules_cfg.rd_generalist_ceiling_bp;
    let spec_cap = world.rules_cfg.rd_specialist_ceiling_bp;
    let thresholds = resolve_world_rd_gen_thresholds_bp(world);

    for cid in corp_ids {
        let (host_pid, wage_reserve, receivership, doctrine) = {
            let Some(c) = world.corps.get(&cid) else {
                continue;
            };
            let active_opex = crate::v2::vic3_economy::fixed_operating_costs(c, false).2;
            let reserve = (Milli(active_opex.raw().saturating_mul(2)) + c.wages_payable)
                .max(Milli::from_int(200));
            (
                c.host_polity_id.clone(),
                reserve,
                c.receivership_active,
                c.doctrine,
            )
        };

        let quote = world
            .contracts
            .patent_ecosystem
            .corp_rd_plans
            .entry(cid.clone())
            .or_default()
            .quote();

        if (quote.active_count == 0 && quote.frontier_maintenance_cost == Milli::ZERO)
            || receivership
        {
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

        // Count galactic royalty hulls collected by this Corp's published patent listings per frontier,
        // plus empirical field-service feedback from active hulls built by this Corp and civilian orders
        // from symbiotic minority-equity ComponentVendors (15%..=45% partnership flywheel).
        let mut external_royalty_hulls: BTreeMap<TechFrontier, u32> = BTreeMap::new();
        for l in world.contracts.patent_ecosystem.listings.values() {
            if l.owner_corp_id == cid && l.hulls_royalty_collected > 0 {
                let add = l.hulls_royalty_collected.min(50_000) as u32;
                let cur = external_royalty_hulls.entry(l.frontier).or_insert(0);
                *cur = cur.saturating_add(add);
            }
        }
        let active_built_hulls: u32 = world
            .corps
            .get(&cid)
            .map(|c| c.science.maintenance_summary.active_maintained_hulls.min(500))
            .unwrap_or(0);
        if active_built_hulls > 0 {
            let service_samples = active_built_hulls.saturating_mul(2);
            for f in TechFrontier::ALL {
                let cur = external_royalty_hulls.entry(f).or_insert(0);
                *cur = cur.saturating_add(service_samples);
            }
        }
        for v in world.contracts.patent_ecosystem.vendors.values() {
            if v.equity_holder_corp.as_deref() == Some(cid.as_str())
                && v.corp_equity_bp >= 1_000
                && !v.is_full_buyout()
                && v.cumulative_civilian_orders > 0
            {
                let civ_samples = ((v.cumulative_civilian_orders / 6).min(10_000)) as u32;
                let cur = external_royalty_hulls.entry(v.primary_frontier).or_insert(0);
                *cur = cur.saturating_add(civ_samples);
                if let Some(sec) = v.secondary_frontier {
                    let cur_sec = external_royalty_hulls.entry(sec).or_insert(0);
                    *cur_sec = cur_sec.saturating_add(civ_samples / 2);
                }
            }
        }

        let corp_acc = AccountId::Corp(cid.clone());
        let hh_acc = AccountId::Households(host_pid.clone());
        let host_priv_cap_bp = world
            .contracts
            .patent_ecosystem
            .polity_innovation_climate
            .get(&host_pid)
            .map(|c| i64::from(c.private_capital_index_bp))
            .unwrap_or(10_000);
        let mut avail = (world.ledger.balance(&corp_acc) - wage_reserve).max(Milli::ZERO);
        let mut total_paid = Milli::ZERO;

        // 1) Pay high-frontier cleanroom maintenance first (`>= Gen.4`, bounded by avail cash)
        let maint_paid = quote.frontier_maintenance_cost.min(avail);
        if maint_paid.raw() > 0 {
            world.ledger.transfer(
                corp_acc.clone(),
                hh_acc.clone(),
                maint_paid,
                "frontier_lab_maintenance_payroll",
                None,
            )?;
            avail -= maint_paid;
            total_paid += maint_paid;
        }

        // 2) Fund active engineering domains at 1x real budget (zero artificial org-count fine!);
        //    actual paid share determines continuous organizational focus concentration `s_i`.
        let planned_budgets: Vec<(TechFrontier, Milli)> = {
            let plan = &world.contracts.patent_ecosystem.corp_rd_plans[&cid];
            let mut list = Vec::new();
            for &f in &plan.active_frontiers {
                let b = plan.budget_for_frontier(f);
                if b > Milli::ZERO {
                    list.push((f, b));
                }
            }
            for f in TechFrontier::ALL {
                if !plan.active_frontiers.contains(&f) {
                    let b = plan.budget_for_frontier(f);
                    if b > Milli::ZERO {
                        list.push((f, b));
                    }
                }
            }
            list
        };

        let mut funded_amounts: Vec<(TechFrontier, Milli)> = Vec::new();
        let mut stalled = Vec::new();

        for (frontier, cost_needed) in planned_budgets {
            if cost_needed.raw() > 0 && avail >= cost_needed {
                world.ledger.transfer(
                    corp_acc.clone(),
                    hh_acc.clone(),
                    cost_needed,
                    format!("frontier_rd_payroll:{}", frontier.as_str()),
                    None,
                )?;
                avail -= cost_needed;
                total_paid += cost_needed;
                funded_amounts.push((frontier, cost_needed));
            } else if cost_needed.raw() > 0 {
                stalled.push(frontier);
            }
        }

        let funded_sum: i128 = funded_amounts.iter().map(|(_, m)| m.raw() as i128).sum();
        let funded_set: BTreeSet<TechFrontier> = funded_amounts.iter().map(|(f, _)| *f).collect();
        let doc_damping_bp: i64 = if doctrine == crate::v2::types::CorpDoctrine::SkunkWorks {
            11_200
        } else {
            10_000
        };

        let mut breakthroughs: Vec<(TechFrontier, u8, i64, String)> = Vec::new();
        let mut law_mat_advances: Vec<(TechFrontier, Milli)> = Vec::new();

        // Pre-compute funded frontier ceilings, next FoM, and monthly Lua generation certification
        // over read-only `&*world` (~1-2 calls per Corp per month, 0 daily calls!).
        let mut computed_advances: Vec<(TechFrontier, Milli, u16, u32, i64, i64, u8)> =
            Vec::with_capacity(funded_amounts.len());
        for &(frontier, spent) in &funded_amounts {
            let share_bp = if funded_sum > 0 {
                (((spent.raw() as i128) * 10_000) / funded_sum).clamp(1, 10_000) as u16
            } else {
                0
            };
            let ext_samples = external_royalty_hulls.get(&frontier).copied().unwrap_or(0);
            let (prev_emp_samples, prev_own_gen, prev_fom) = world
                .contracts
                .patent_ecosystem
                .corp_rd_plans
                .get(&cid)
                .and_then(|p| p.frontiers.get(&frontier))
                .map(|e| (e.empirical_samples, e.own_gen, e.figure_of_merit_bp))
                .unwrap_or((0, 1, 10_000));
            let next_emp_samples = if spent >= Milli::from_int(30) {
                prev_emp_samples.saturating_add(1)
            } else {
                prev_emp_samples
            };
            let total_samples = next_emp_samples.saturating_add(ext_samples);
            let org_ceil_bp = compute_domain_achievable_ceiling_bp_for_world(
                world,
                share_bp,
                spent,
                total_samples,
                gen_cap,
                spec_cap,
            );
            // Empirical Cosmos-Physics Ceiling (ZERO `cosmic_truth` read!):
            // Once a Corp has real experimental observations in this domain (`>= 2`), pushing beyond
            // conventional Gen.3 (`thresholds[1] + 250`) requires empirically discovered high-yield physics in THIS cosmos!
            let dom_id = crate::v2::corp_science::cosmic_domain_for_frontier(frontier);
            let empirical_phys_cap_bp = corp_empirical_domain_fom_cap_bp(
                world.corps.get(&cid),
                dom_id,
                thresholds[1] + 250,
                spec_cap,
            );
            let ceil_bp = org_ceil_bp.min(empirical_phys_cap_bp);
            let cur_fom = prev_fom.max(baseline_fom_for_gen(prev_own_gen, &thresholds));
            let next_fom = advance_fom_toward_ceiling_bp(
                cur_fom,
                ceil_bp,
                spent,
                share_bp,
                doc_damping_bp,
            );
            let (new_gen, _, _) = eval_monthly_rd_generation_and_climate(
                world,
                next_fom,
                host_priv_cap_bp,
                &thresholds,
            );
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

        if let Some(plan) = world.contracts.patent_ecosystem.corp_rd_plans.get_mut(&cid) {
            for (frontier, spent, share_bp, next_emp_samples, ceil_bp, next_fom, new_gen) in
                computed_advances
            {
                let entry = plan
                    .frontiers
                    .entry(frontier)
                    .or_insert_with(|| CorpFrontierProgress::new(frontier));
                if entry.route_id.is_empty() {
                    let (rid, rzh) = frontier.default_route_for_corp(&cid);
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

                // Keep `progress` synchronized to metric-distance toward next generation line for UI/CLI bars
                let cur_floor = if entry.own_gen <= 1 {
                    10_000
                } else {
                    thresholds[(entry.own_gen - 2) as usize]
                };
                entry.progress = Milli((next_fom - cur_floor).max(0) * 1_000);
                law_mat_advances.push((frontier, spent));
            }

            // Gentle high-frontier precision entropy (`-10 bp/month` above industrial Gen.3 `thresholds[1]`)
            // when a pinnacle lab is completely unfunded (`focus_share == 0`), reflecting tacit-craft erosion.
            for (&f, entry) in &mut plan.frontiers {
                if !funded_set.contains(&f) {
                    entry.focus_share_bp = 0;
                    let ind_floor = thresholds[1];
                    if entry.figure_of_merit_bp > ind_floor {
                        entry.figure_of_merit_bp = (entry.figure_of_merit_bp - 10).max(ind_floor);
                    }
                    entry.achievable_ceiling_bp = entry.figure_of_merit_bp.max(10_000);
                }
            }
        }

        // Unified R&D Trunk: domain R&D payroll simultaneously sharpens underlying Physics Laws
        // and Materials Characterization for the Component Test Stand (zero duplicate budgets!).
        if let Some(c) = world.corps.get_mut(&cid) {
            c.monthly_rd_acc += total_paid;
            for (frontier, spent) in law_mat_advances {
                let (_, _, cat, _, mat_fam, _) =
                    frontier.route_mapping_for_lineage(&frontier.default_route_for_corp(&cid).0);
                let law_dom = cat.governing_law();
                let vel = (crate::v2::corp_science::isqrt_i64(spent.raw()) as u32)
                    .clamp(15, 420);
                if let Some(law) = c.science.physics_laws.get_mut(&law_dom) {
                    let cap = (7_600 + law.empirical_test_count.saturating_mul(550)).min(10_000);
                    if law.fit_precision_bp < cap {
                        law.fit_precision_bp = (law.fit_precision_bp + vel).min(cap);
                    } else if law.fit_precision_bp < 10_000 {
                        law.fit_precision_bp = (law.fit_precision_bp + (vel / 5).max(8)).min(10_000);
                    }
                }
                if let Some(mat) = c.science.materials.get_mut(&mat_fam) {
                    let cap = (7_800 + mat.empirical_test_count.saturating_mul(550)).min(10_000);
                    if mat.characterization_bp < cap {
                        mat.characterization_bp = (mat.characterization_bp + vel).min(cap);
                    } else if mat.characterization_bp < 10_000 {
                        mat.characterization_bp =
                            (mat.characterization_bp + (vel / 5).max(8)).min(10_000);
                    }
                }
            }
            crate::v2::corp_science::sync_science_unlocked_tags(c);
        }

        let funded: Vec<TechFrontier> = funded_amounts.into_iter().map(|(f, _)| f).collect();
        if let Some(plan) = world.contracts.patent_ecosystem.corp_rd_plans.get_mut(&cid) {
            plan.last_month_org_multiplier = 1;
            plan.last_month_required_cost = quote.total_monthly_required;
            plan.last_month_paid_cost = total_paid;
            plan.last_month_maintenance_paid = maint_paid;
            plan.last_month_funded_frontiers = funded.clone();
            plan.last_month_stalled_frontiers = stalled.clone();
        }

        if !stalled.is_empty() {
            let stalled_names: Vec<&str> = stalled.iter().map(|f| f.label_zh()).collect();
            notes.push(format!(
                "科研现金流预警：可用营运现金不足以覆盖全部预设预算，[{}] 本月暂停拨款；建议集中经费主攻核心专精领域",
                stalled_names.join("、"),
            ));
        }

        if !funded.is_empty() || !breakthroughs.is_empty() {
            sync_corp_frontier_unlocks(world, &cid);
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
                f.label_zh(),
                route_zh,
                fom_bp / 10_000,
                (fom_bp % 10_000) / 100,
                new_gen
            ));
        }
    }

    Ok(notes)
}

/// Pure-empirical physical FoM ceiling (`10_000..=spec_cap`) derived strictly from `corp`'s OWN
/// recorded observations (`domain_states[dom_id].pool`, ZERO `cosmic_truth` read!).
/// - Before a corp runs empirical probes (`total_inserted < 2`), conventional engineering works up to `spec_cap`
///   only in sandbox tests or reaches Gen.3 baseline; once `>= 2` empirical observations exist in a match,
///   surpassing industrial Gen.3 (`conventional_floor_bp`) requires empirically proven high-yield discoveries!
fn corp_empirical_domain_fom_cap_bp(
    corp_opt: Option<&crate::v2::types::CorpState>,
    dom_id: &str,
    conventional_floor_bp: i64,
    spec_cap: i64,
) -> i64 {
    let Some(corp) = corp_opt else {
        return spec_cap;
    };
    let Some(ds) = corp.science.domain_states.get(dom_id) else {
        return spec_cap;
    };
    if ds.pool.total_inserted < 2 {
        return spec_cap;
    }
    let best_ok_y = ds
        .pool
        .all_observations()
        .into_iter()
        .filter(|o| o.failure_code == 0)
        .map(|o| o.y_bp)
        .max()
        .unwrap_or(10_000);
    let emp_fom = 10_000 + (((best_ok_y - 10_000).max(0) * 86) / 100);
    emp_fom.max(conventional_floor_bp).clamp(10_000, spec_cap)
}

/// Galactic empirical FoM ceiling for independent component vendors serving `dom_id` (ZERO hidden-truth leak!):
/// reflects the highest empirically discovered yield across galactic labs when probes have been run,
/// floored at industrial Gen.3 (`conventional_floor_bp`).
fn galactic_empirical_domain_fom_cap_bp(
    world: &WorldV2,
    dom_id: &str,
    conventional_floor_bp: i64,
    spec_cap: i64,
) -> i64 {
    let mut any_probed = false;
    let mut best_ok_y = 10_000i64;
    for c in world.corps.values() {
        if let Some(ds) = c.science.domain_states.get(dom_id) {
            if ds.pool.total_inserted >= 2 {
                any_probed = true;
                for o in ds.pool.all_observations() {
                    if o.failure_code == 0 && o.y_bp > best_ok_y {
                        best_ok_y = o.y_bp;
                    }
                }
            }
        }
    }
    if !any_probed {
        return spec_cap;
    }
    let emp_fom = 10_000 + (((best_ok_y - 10_000).max(0) * 86) / 100);
    emp_fom.max(conventional_floor_bp).clamp(10_000, spec_cap)
}

/// Pure-integer baseline evaluator for a civilized polity's Private Capital & Social Development
/// Innovation Climate (`0` Lua VM calls — safe inside read-only `SeatView` fallback projection).
fn compute_polity_private_innovation_climate_pure(
    world: &WorldV2,
    pid: &str,
    prev_cum_venture: Milli,
) -> PolityPrivateInnovationClimate {
    let Some(pol) = world.polities.get(pid) else {
        return PolityPrivateInnovationClimate {
            polity_id: pid.to_string(),
            effective_tax_bp: 1_500,
            social_development_bp: 10_000,
            basic_science_foundation_bp: 5_000,
            private_capital_index_bp: 10_000,
            private_rd_efficiency_bp: 11_500,
            neglect_margin_bonus_bp: 2_500,
            monopoly_neglected_frontiers: TechFrontier::ALL.to_vec(),
            last_month_venture_inflow: Milli::ZERO,
            cumulative_venture_inflow: prev_cum_venture,
            corp_forced_broad_rd: false,
        };
    };

    // 1. Blended effective tax burden: 65% HiTech/HeavyAlloy corporate tax + 35% imperial poll tax rate
    let hitech_tax = pol
        .fiscal
        .sector_tax_bp
        .get(&crate::v2::types::FirmSector::HiTech)
        .copied()
        .unwrap_or(1_500) as i64;
    let alloy_tax = pol
        .fiscal
        .sector_tax_bp
        .get(&crate::v2::types::FirmSector::HeavyAlloy)
        .copied()
        .unwrap_or(1_500) as i64;
    let poll_idx = match pol.fiscal.poll_tax_tier {
        crate::v2::types::PollTaxTier::VeryLow => 0usize,
        crate::v2::types::PollTaxTier::Low => 1,
        crate::v2::types::PollTaxTier::Medium => 2,
        crate::v2::types::PollTaxTier::High => 3,
        crate::v2::types::PollTaxTier::VeryHigh => 4,
    };
    let poll_tax = world.rules_cfg.poll_tax_rates_bp[poll_idx] as i64;
    let corp_tax_avg = (hitech_tax + alloy_tax) / 2;
    let effective_tax_bp = ((corp_tax_avg * 65 + poll_tax * 35) / 100).clamp(400, 4_800) as u16;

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
                hitech_scale_pts += (hf.installed_scale.raw() / 1_000).clamp(0, 600);
            }
        }
    }
    let avg_infra = if op_planets > 0 {
        infra_sum / op_planets
    } else {
        10_000
    };
    let dev_bonus = (academy_levels * 480).min(2_400) + (hitech_scale_pts * 8).min(2_200);
    let social_development_bp = (avg_infra + dev_bonus).clamp(6_500, 18_000) as u32;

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
            .unwrap_or((4_000, 4_000));
        let act = world
            .contracts
            .patent_ecosystem
            .corp_rd_plans
            .get(cid)
            .map(|p| p.active_frontiers.clone())
            .unwrap_or_default();
        (l_avg, m_avg, act)
    } else {
        (4_000, 4_000, Vec::new())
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
        .sum::<i64>()
        * 250;
    let basic_science_foundation_bp =
        ((law_avg_bp * 45 + mat_avg_bp * 35) / 100 + (academy_levels * 320).min(1_600) + pub_pool_avg)
            .clamp(2_000, 10_000) as u32;

    // 4. Private capital vitality index: domestic private savings per planet × low-tax retention × social dev
    let pool_cr = (world
        .ledger
        .balance(&AccountId::DomesticCorpPool(pid.to_string()))
        .raw()
        / 1_000)
        .max(0);
    let hh_cr = (world
        .ledger
        .balance(&AccountId::Households(pid.to_string()))
        .raw()
        / 1_000)
        .max(0);
    let savings_per_planet = (pool_cr * 2 + hh_cr) / op_planets.max(1);
    let liquidity_bp = (5_500 + (savings_per_planet / 4)).clamp(4_500, 13_500);
    // Low tax (`<= 12%`) boosts private capital retention up to 1.25x; heavy tax (`>= 28%`) drains down to 0.55x!
    let tax_retention_bp = (12_600 - (effective_tax_bp as i64 * 17) / 10).clamp(5_200, 12_500);
    let dev_mult_bp = (7_500 + ((social_development_bp as i64 - 8_000) * 45) / 100).clamp(7_000, 13_000);
    let private_capital_index_bp = ((((liquidity_bp as i128 * tax_retention_bp as i128) / 10_000)
        * dev_mult_bp as i128)
        / 10_000)
        .clamp(3_000, 16_500) as u32;

    // 5. Private independent R&D efficiency vs official/monopoly baseline (`10_000 bp`):
    //    Prosperous low-tax society (`priv_cap >= 11_000`) -> `1.30x..1.55x` faster per credit than monopoly!
    //    Extractive high-tax / underdeveloped society (`priv_cap <= 6_500`) -> `0.55x..0.80x` stalled!
    let rcfg = &world.data().shipbuilding_formulas.rd_specialization;
    let vendor_agility_cap_bp = (8_500 + (private_capital_index_bp as i64 * 4_500) / 10_000)
        .clamp(7_000, rcfg.vendor_agility_max_mult_bp.max(7_000));
    let private_rd_efficiency_bp = (5_200 + ((private_capital_index_bp as i64 - 3_000) * 76) / 100)
        .clamp(5_500, vendor_agility_cap_bp);

    // 6. Monopoly-neglected niches & scarcity margin premium (`+20%..+40%`)
    let monopoly_neglected_frontiers: Vec<TechFrontier> = TechFrontier::ALL
        .into_iter()
        .filter(|f| !active_frontiers.contains(f))
        .collect();
    let neglect_margin_bonus_bp = if active_frontiers.is_empty() {
        1_800
    } else if active_frontiers.len() <= 2 {
        (2_200 + ((private_capital_index_bp as i64).saturating_sub(8_000) / 5)).clamp(2_000, 4_000)
    } else {
        1_200
    };

    // 7. When private capital is starved (`< rcfg.private_capital_broad_rd_threshold_bp`), independent vendors
    //    can't carry the neglected niches -> host monopoly MegaCorp is forced to broaden in-house R&D across 3–4 directions!
    let corp_forced_broad_rd =
        (private_capital_index_bp as i64) < rcfg.private_capital_broad_rd_threshold_bp;

    PolityPrivateInnovationClimate {
        polity_id: pid.to_string(),
        effective_tax_bp,
        social_development_bp,
        basic_science_foundation_bp,
        private_capital_index_bp,
        private_rd_efficiency_bp,
        neglect_margin_bonus_bp,
        monopoly_neglected_frontiers,
        last_month_venture_inflow: Milli::ZERO,
        cumulative_venture_inflow: prev_cum_venture,
        corp_forced_broad_rd,
    }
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
    let mut climate = compute_polity_private_innovation_climate_pure(world, pid, prev_cum_venture);
    if world.polities.contains_key(pid) {
        let thresholds = resolve_world_rd_gen_thresholds_bp(world);
        let (_, lua_forced_broad, lua_vendor_agility_mult_bp) =
            eval_monthly_rd_generation_and_climate(
                world,
                10_000,
                i64::from(climate.private_capital_index_bp),
                &thresholds,
            );
        climate.corp_forced_broad_rd = lua_forced_broad;
        climate.private_rd_efficiency_bp = climate
            .private_rd_efficiency_bp
            .min(lua_vendor_agility_mult_bp)
            .max(5_500);
    }
    climate
}

/// Recompute every civilized polity's private-capital innovation climate and deploy real,
/// 100%-SFC-conserved private venture R&D capital from domestic savings (`DomesticCorpPool`/`Households`)
/// into agile independent component vendors covering monopoly-neglected high-margin niches!
fn refresh_polity_private_innovation_climates_and_venture_inflow(
    world: &mut WorldV2,
) -> Result<(), CoreError> {
    let polity_ids: Vec<String> = world
        .polities
        .iter()
        .filter(|(pid, p)| !p.defeated && !crate::v2::wild_factions::is_non_civilized_polity(pid))
        .map(|(pid, _)| pid.clone())
        .collect();

    for pid in polity_ids {
        let prev_cum = world
            .contracts
            .patent_ecosystem
            .polity_innovation_climate
            .get(&pid)
            .map(|c| c.cumulative_venture_inflow)
            .unwrap_or(Milli::ZERO);
        let mut climate = compute_polity_private_innovation_climate(world, &pid, prev_cum);

        // Private venture capital inflow into agile independent vendors serving monopoly-neglected niches!
        // Triggered whenever domestic private capital is healthy (`>= 8_500 bp`) & society has surplus savings.
        if climate.private_capital_index_bp >= 8_500
            && !climate.monopoly_neglected_frontiers.is_empty()
        {
            let pool_acc = AccountId::DomesticCorpPool(pid.clone());
            let hh_acc = AccountId::Households(pid.clone());
            let pool_surplus =
                (world.ledger.balance(&pool_acc) - Milli::from_int(1_800)).max(Milli::ZERO);
            let hh_surplus =
                (world.ledger.balance(&hh_acc) - Milli::from_int(8_000)).max(Milli::ZERO);
            let (investor_acc, avail_cap) = if pool_surplus >= Milli::from_int(80) {
                (pool_acc, pool_surplus)
            } else if hh_surplus >= Milli::from_int(80) {
                (hh_acc, hh_surplus)
            } else {
                (pool_acc, Milli::ZERO)
            };

            if avail_cap >= Milli::from_int(60) {
                // Target independent (non-buyout!) domestic vendors — or friendly trade-partner vendors
                // if home polity has no local vendor covering a neglected niche!
                let neglected = &climate.monopoly_neglected_frontiers;
                let mut targets: Vec<String> = world
                    .contracts
                    .patent_ecosystem
                    .vendors
                    .values()
                    .filter(|v| {
                        !v.is_full_buyout()
                            && v.home_polity_id == pid
                            && (neglected.contains(&v.primary_frontier)
                                || v.secondary_frontier.is_some_and(|sf| neglected.contains(&sf)))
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
                            !v.is_full_buyout()
                                && !v.embargo_foreign
                                && neglected.contains(&v.primary_frontier)
                        })
                        .take(2)
                        .map(|v| v.id.clone())
                        .collect();
                }

                if !targets.is_empty() {
                    let intensity = ((climate.private_capital_index_bp - 8_000) as i64)
                        .clamp(500, 8_500);
                    let sci_mult = (7_500 + (climate.basic_science_foundation_bp as i64) / 2)
                        .clamp(8_000, 12_500);
                    let raw_venture_cr = ((intensity * sci_mult) / 500_000).clamp(25, 220);
                    let total_budget = Milli::from_int(raw_venture_cr).min(avail_cap.mul_bp(1_200));
                    let per_vendor = Milli(total_budget.raw() / (targets.len() as i64));
                    if per_vendor >= Milli::from_int(15) {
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
                                if let Some(v) =
                                    world.contracts.patent_ecosystem.vendors.get_mut(&vid)
                                {
                                    v.monthly_revenue_acc += per_vendor;
                                }
                                injected += per_vendor;
                            }
                        }
                        climate.last_month_venture_inflow = injected;
                        climate.cumulative_venture_inflow += injected;
                    }
                }
            }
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
                        if let Some(l_mut) =
                            world.contracts.patent_ecosystem.listings.get_mut(lid)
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

fn settle_civilian_demand_and_patent_royalties_month(
    world: &mut WorldV2,
) -> Result<Vec<String>, CoreError> {
    let notes = Vec::new();
    let polity_ids: Vec<String> = world
        .polities
        .iter()
        .filter(|(_, p)| !p.defeated)
        .map(|(id, _)| id.clone())
        .collect();

    for pid in polity_ids {
        // Compute organic civilian hull targets from operational planets & population
        let (planet_count, total_pop) = world
            .galaxy
            .planets
            .values()
            .filter(|pl| {
                pl.owner_polity.as_deref() == Some(pid.as_str())
                    && matches!(pl.stage, ColonizationStage::Operational)
            })
            .fold((0u32, 0i64), |(cnt, pop), pl| {
                (cnt + 1, pop + pl.population.max(0))
            });
        if planet_count == 0 {
            continue;
        }

        let pop_factor = (total_pop / 600).clamp(1, 30) as u32;
        let target_hauling = 2 + planet_count * 2 + pop_factor / 2;
        let target_mining = 2 + planet_count + pop_factor / 3;
        let target_solar = 1 + planet_count + pop_factor / 4;
        let target_survey = 1 + (planet_count + 1) / 2;

        // Advance in-build civilian batches & natural hull retirement
        let net_demand = {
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
            st.target_hauling_hulls = target_hauling;
            st.target_mining_hulls = target_mining;
            st.target_solar_hulls = target_solar;
            st.target_survey_hulls = target_survey;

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

            // Natural civilian hull wear & replacement cycle (~1 hull retired every 2 months once fleet >= 4)
            st.attrition_counter += 1;
            if st.active_civilian_hulls >= 4 && st.attrition_counter >= 2 {
                st.attrition_counter = 0;
                let retire = (st.active_civilian_hulls / 6).max(1);
                st.active_civilian_hulls = st.active_civilian_hulls.saturating_sub(retire);
            }

            let target_total = st.total_target_hulls();
            let covered = st.active_civilian_hulls.saturating_add(st.in_build_hulls());
            let net = target_total.saturating_sub(covered);
            st.last_month_net_demand = net;
            st.last_month_hulls_ordered = 0;
            st.last_month_vendor_sourced_hulls = 0;
            st.last_month_alt_lineage_diverted_hulls = 0;
            st.last_month_domestic_fallback_hulls = 0;
            st.last_month_private_spend = Milli::ZERO;
            net
        };

        if net_demand == 0 {
            continue;
        }

        // Order up to 4 small civilian hulls per polity per month (funded strictly by local private sector!)
        let to_order = net_demand.min(4);
        let month_idx = (world.clock.month_index() as usize)
            .max(world.contracts.patent_ecosystem.months_settled as usize);

        for slot_i in 0..(to_order as usize) {
            let sector = CivilianShipSector::ALL[(month_idx + slot_i) % 4];
            let req_frontiers = sector.required_frontiers();

            // Private buyer account: DomesticCorpPool (above 1,600 Cr floor) or Households (above 7,500 Cr floor)
            let pool_acc = AccountId::DomesticCorpPool(pid.clone());
            let hh_acc = AccountId::Households(pid.clone());
            let pool_surplus =
                (world.ledger.balance(&pool_acc) - Milli::from_int(1_600)).max(Milli::ZERO);
            let hh_surplus =
                (world.ledger.balance(&hh_acc) - Milli::from_int(7_500)).max(Milli::ZERO);

            let (buyer_acc, buyer_avail) = if pool_surplus >= Milli::from_int(220) {
                (pool_acc, pool_surplus)
            } else if hh_surplus >= Milli::from_int(220) {
                (hh_acc.clone(), hh_surplus)
            } else {
                break;
            };

            let mut hull_spent = Milli::ZERO;
            let mut used_vendor = false;
            let mut diverted_alt = false;
            let mut used_fallback = false;

            for frontier in req_frontiers {
                // Select best available vendor in `frontier` for polity `pid`
                let selection =
                    select_vendor_for_polity_build(world, &pid, frontier, month_idx + slot_i);

                match selection {
                    VendorSelectionOutcome::Selected {
                        vendor_id,
                        part_price,
                        diverted_from_monopoly,
                    } => {
                        // Monopoly-neglect scarcity margin: when the polity's monopoly MegaCorp ignores `frontier`,
                        // independent component makers earn real scarcity pricing premium (`+20%..+40%`), pulling
                        // private capital & faster innovation into the neglected niche!
                        let margin_bp = world
                            .contracts
                            .patent_ecosystem
                            .polity_innovation_climate
                            .get(&pid)
                            .filter(|cl| cl.monopoly_neglected_frontiers.contains(&frontier))
                            .map(|cl| cl.neglect_margin_bonus_bp)
                            .unwrap_or(0);
                        let is_indep = world
                            .contracts
                            .patent_ecosystem
                            .vendors
                            .get(&vendor_id)
                            .is_some_and(|v| !v.is_full_buyout());
                        let eff_price = if is_indep && margin_bp > 0 {
                            part_price.mul_bp(10_000 + margin_bp)
                        } else {
                            part_price
                        };
                        let vacc = AccountId::NpcEco(format!("vendor:{vendor_id}"));
                        let cur_buyer_bal = world.ledger.balance(&buyer_acc);
                        if cur_buyer_bal < eff_price {
                            continue;
                        }
                        world.ledger.transfer(
                            buyer_acc.clone(),
                            vacc.clone(),
                            eff_price,
                            format!("civilian_ship_component:{}:{vendor_id}", sector.label_zh()),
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

                        // Settle per-hull patent royalty if an active superior PublishedPatentListing applies!
                        settle_listing_royalty_on_hull_part(
                            world,
                            &pid,
                            &vendor_id,
                            frontier,
                            &vacc,
                        )?;
                    }
                    VendorSelectionOutcome::DomesticBaselineFallback { fallback_cost } => {
                        // Domestic baseline fallback: local shipyard fabricates heavy baseline parts internally (`buyer -> Households`)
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

            // Local civilian drydock assembly wages (`45 Cr`, `buyer -> Households(pid)`)
            let wage = Milli::from_int(45).min(buyer_avail.saturating_sub_milli(hull_spent));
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
                        months_remaining: 2,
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

fn select_vendor_for_polity_build(
    world: &WorldV2,
    polity_id: &str,
    frontier: TechFrontier,
    slot_salt: usize,
) -> VendorSelectionOutcome {
    let book = &world.contracts.patent_ecosystem;
    let mut had_monopoly_or_embargo_in_domain = false;
    let mut candidates: Vec<(String, i64, Milli, bool)> = Vec::new();

    let mut domain_idx: usize = 0;
    for v in book.vendors.values() {
        if !v.serves_frontier(frontier) {
            continue;
        }
        let cur_domain_idx = domain_idx;
        domain_idx += 1;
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

        if v.is_full_buyout() {
            had_monopoly_or_embargo_in_domain = true;
        }
        if (v.embargo_foreign && (is_foreign_to_owner || is_foreign_to_vendor)) || at_war {
            had_monopoly_or_embargo_in_domain = true;
            continue;
        }

        // Price-value + dual-sourcing scoring: small civilian yards balance tech_gen against unit part cost
        // and dual-source across independent physics lineages; 100%-annexed conglomerate vendors suffer
        // strong order diversion from rival polities and risk-averse civilian shipbuilders!
        let price_cr = (v.base_part_price.raw() / 1_000).clamp(50, 140);
        let mut score = (v.tech_gen as i64) * 650 + (140 - price_cr) * 28;
        if v.primary_frontier == frontier {
            score += 120;
        }
        if v.is_full_buyout() {
            if is_foreign_to_owner {
                score -= 2_400; // Foreign yards strongly divert to independent lineage!
            } else {
                score -= 1_100; // Domestic independent civilian yards also diversify away!
            }
        }
        let pid_byte = polity_id.as_bytes().last().copied().unwrap_or(0) as usize;
        if (slot_salt + pid_byte + cur_domain_idx) % 2 == 0 {
            score += 360;
        }
        candidates.push((v.id.clone(), score, v.base_part_price, v.is_full_buyout()));
    }

    candidates.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    if let Some((best_id, _, price, best_is_buyout)) = candidates.first() {
        VendorSelectionOutcome::Selected {
            vendor_id: best_id.clone(),
            part_price: *price,
            diverted_from_monopoly: had_monopoly_or_embargo_in_domain && !*best_is_buyout,
        }
    } else {
        // Every cross-national vendor in this domain is embargoed/at war -> Domestic Baseline Fallback!
        VendorSelectionOutcome::DomesticBaselineFallback {
            fallback_cost: Milli::from_int(112), // +18% cost/mass low-efficiency domestic baseline, ZERO soft-lock!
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
    let pay = royalty.min((v_bal - Milli::from_int(120)).max(Milli::ZERO));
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

    Ok(())
}

fn settle_vendors_pnl_rd_and_dividends_month(
    world: &mut WorldV2,
) -> Result<Vec<String>, CoreError> {
    let mut notes = Vec::new();
    let vendor_ids: Vec<String> = world
        .contracts
        .patent_ecosystem
        .vendors
        .keys()
        .cloned()
        .collect();

    for vid in vendor_ids {
        let (
            vname,
            vacc,
            home_pid,
            rev,
            royalties_paid,
            civ_orders,
            reinvest_bp,
            equity_bp,
            holder_corp,
            vol_mult_bp,
            damp_bp,
            primary_f,
        ) = {
            let v = &world.contracts.patent_ecosystem.vendors[&vid];
            (
                v.name.clone(),
                v.account_id(),
                v.home_polity_id.clone(),
                v.monthly_revenue_acc,
                v.monthly_royalty_paid_acc,
                v.monthly_civilian_orders_acc,
                v.rd_reinvest_bp,
                v.corp_equity_bp,
                v.equity_holder_corp.clone(),
                v.volume_learning_mult_bp(),
                v.conglomerate_damping_bp(),
                v.primary_frontier,
            )
        };

        let home_pid = if world
            .polities
            .get(&home_pid)
            .is_some_and(|p| !p.defeated)
        {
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

        let hh_acc = AccountId::Households(home_pid.clone());
        let pol_acc = AccountId::Polity(home_pid.clone());

        // 1) Operating manufacturing payroll (`28%` of revenue -> `Households(home_polity)`)
        let want_opex = rev.mul_bp(2_800);
        let opex_paid = want_opex.min(world.ledger.balance(&vacc));
        if opex_paid.raw() > 0 {
            world.ledger.transfer(
                vacc.clone(),
                hh_acc.clone(),
                opex_paid,
                format!("vendor_manufacturing_payroll:{vid}"),
                None,
            )?;
        }

        let gross_profit = (rev - opex_paid - royalties_paid).max(Milli::ZERO);

        // 2) Corporate income tax driven by home polity's REAL tax policy (low-tax societies let
        //    private innovators retain far more profit for R&D; high-tax extractive states choke them!)
        let home_climate = world
            .contracts
            .patent_ecosystem
            .polity_innovation_climate
            .get(&home_pid)
            .cloned();
        let vendor_tax_bp = home_climate
            .as_ref()
            .map(|c| c.effective_tax_bp as i64)
            .unwrap_or(VENDOR_PROFIT_TAX_BP)
            .clamp(500, 4_500);
        let want_tax = gross_profit.mul_bp(vendor_tax_bp);
        let tax_paid = want_tax.min(world.ledger.balance(&vacc));
        if tax_paid.raw() > 0 {
            world.ledger.transfer(
                vacc.clone(),
                pol_acc,
                tax_paid,
                format!("vendor_corporate_tax:{vid}"),
                None,
            )?;
            if let Some(pol) = world.polities.get_mut(&home_pid) {
                pol.last_monthly_tax_revenue += tax_paid;
            }
        }

        let net_profit = (gross_profit - tax_paid).max(Milli::ZERO);

        // 3) Specialized R&D reinvestment (`25%..=45%` of post-tax net profit + higher reinvestment when
        //    private capital & neglect margins are booming -> `Households(home_polity)`)
        let working_reserve = Milli::from_int(350);
        let free_cash = (world.ledger.balance(&vacc) - working_reserve).max(Milli::ZERO);
        let is_neglected_niche = home_climate
            .as_ref()
            .is_some_and(|cl| cl.monopoly_neglected_frontiers.contains(&primary_f));
        let eff_reinvest_bp = if is_neglected_niche && equity_bp < 10_000 {
            (reinvest_bp as i64 + 1_200).min(6_000)
        } else {
            reinvest_bp as i64
        };
        let rd_spend = net_profit.mul_bp(eff_reinvest_bp).min(free_cash);
        if rd_spend.raw() > 0 {
            world.ledger.transfer(
                vacc.clone(),
                hh_acc.clone(),
                rd_spend,
                format!("vendor_specialized_rd_payroll:{vid}"),
                None,
            )?;
        }

        // 4) Shareholder dividends from post-R&D net profit (`NpcEco -> Corp` proportional to equity_bp + `NpcEco -> Households`)
        // --- [p3-blindbox-century] Sweep excess retained cash above 2,400 Cr capex cushion so vendors never hoard galaxy liquidity over a century ---
        let free_after_rd = (world.ledger.balance(&vacc) - working_reserve).max(Milli::ZERO);
        let excess_retained = (world.ledger.balance(&vacc) - Milli::from_int(2_400)).max(Milli::ZERO);
        let div_pool = ((net_profit - rd_spend)
            .max(Milli::ZERO)
            .mul_bp(VENDOR_DIVIDEND_PAYOUT_BP)
            + excess_retained)
            .min(free_after_rd);
        let mut corp_div_paid = Milli::ZERO;
        if div_pool.raw() > 0 {
            if equity_bp > 0 {
                if let Some(ref cid) = holder_corp {
                    let want_corp_div = div_pool.mul_bp(equity_bp as i64);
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
                            c.science.maintenance_summary.last_month_passive_other_revenue +=
                                want_corp_div;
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
            let founder_div = (div_pool - corp_div_paid).max(Milli::ZERO);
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

        // 5) Advance Vendor specialized physical Figure-of-Merit driven by:
        //    - Private capital agility (`private_rd_efficiency_bp`: `1.35x..1.55x` vs monopoly `1.0x` in low-tax
        //      developed societies; drops to `0.55x..0.75x` in high-tax capital-starved societies!);
        //    - Existing basic-science foundation (`basic_science_foundation_bp`);
        //    - Galactic/home empirical physics discovery ceiling (ZERO hidden-truth leak!);
        //    - 100% buyout conglomerate subsidiaries lose independent agility & civilian volume learning!
        let gen_cap = world.rules_cfg.rd_generalist_ceiling_bp;
        let spec_cap = world.rules_cfg.rd_specialist_ceiling_bp;
        let thresholds = resolve_world_rd_gen_thresholds_bp(world);
        let dom_id = crate::v2::corp_science::cosmic_domain_for_frontier(primary_f);
        let galactic_emp_cap =
            galactic_empirical_domain_fom_cap_bp(world, dom_id, thresholds[1] + 350, spec_cap);
        let data_arc = world.data_arc();
        let luts_opt = world.runtime_luts.clone();
        let private_eff_bp: i64 = if equity_bp >= 10_000 {
            damp_bp // 100% monopoly buyout -> bureaucratic drag (`75%`)
        } else {
            let base_eff = home_climate
                .as_ref()
                .map(|c| c.private_rd_efficiency_bp)
                .unwrap_or(11_500);
            let basic_sci_boost = home_climate
                .as_ref()
                .map(|c| (c.basic_science_foundation_bp as i64 * 1_600) / 10_000)
                .unwrap_or(400);
            let niche_hustle = if is_neglected_niche { 1_100 } else { 0 };
            (base_eff + basic_sci_boost + niche_hustle).clamp(5_500, 16_500)
        };
        let mut upgraded_to: Option<(u8, i64)> = None;
        if let Some(v) = world.contracts.patent_ecosystem.vendors.get_mut(&vid) {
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

            let v_focus_bp: u16 = if v.is_full_buyout() {
                3_200 // Absorbed into sprawling conglomerate bureaucracy -> loses boutique pinnacle focus!
            } else if v.secondary_frontier.is_none() {
                10_000 // 100% single-domain specialist
            } else {
                7_200 // Dual-lineage specialist
            };
            let eff_samples = ((v.cumulative_civilian_orders.min(80_000) as i128 * vol_mult_bp as i128)
                / 10_000) as u32;
            let sample_equiv_budget =
                Milli::from_int(((civ_orders as i64) * vol_mult_bp) / 1_600);
            let eff_budget = rd_spend + sample_equiv_budget;

            if eff_budget.raw() > 0 {
                let raw_ceil = compute_domain_achievable_ceiling_bp_with_bundle(
                    &data_arc,
                    luts_opt.as_deref(),
                    v_focus_bp,
                    eff_budget.max(Milli::from_int(35)),
                    eff_samples,
                    gen_cap,
                    spec_cap,
                );
                let ceil_bp = raw_ceil.min(galactic_emp_cap);
                v.achievable_ceiling_bp = ceil_bp;
                let cur_fom = v
                    .figure_of_merit_bp
                    .max(baseline_fom_for_gen(v.tech_gen, &thresholds));
                let next_fom = advance_fom_toward_ceiling_bp(
                    cur_fom,
                    ceil_bp,
                    eff_budget,
                    v_focus_bp,
                    private_eff_bp,
                );
                v.figure_of_merit_bp = next_fom;
                let new_gen = classify_gen_from_fom_bp(next_fom, &thresholds);
                if new_gen > v.tech_gen {
                    v.tech_gen = new_gen;
                    if v.corp_equity_bp >= 1_000 {
                        v.mil_spec_gen = v.tech_gen;
                    } else {
                        v.mil_spec_gen = v.tech_gen.saturating_sub(1).max(1);
                    }
                    upgraded_to = Some((v.tech_gen, next_fom));
                }
                let cur_floor = if v.tech_gen <= 1 {
                    10_000
                } else {
                    thresholds[(v.tech_gen - 2) as usize]
                };
                v.rd_progress = Milli((next_fom - cur_floor).max(0) * 1_000);
            }
        }

        if let Some((new_gen, fom_bp)) = upgraded_to {
            // Propagate upgrade to active `per_hull` / `exclusive` Corp licenses on this vendor!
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
                primary_f.label_zh(),
                fom_bp / 10_000,
                (fom_bp % 10_000) / 100,
            ));
        }
    }

    Ok(notes)
}

fn settle_imperial_anti_monopoly_levy_month(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    let mut notes = Vec::new();
    let corp_ids: Vec<String> = world.corps.keys().cloned().collect();

    for cid in corp_ids {
        let buyout_count = world
            .contracts
            .patent_ecosystem
            .vendors
            .values()
            .filter(|v| v.is_full_buyout() && v.equity_holder_corp.as_deref() == Some(cid.as_str()))
            .count() as i64;
        if buyout_count == 0 {
            continue;
        }

        let Some(host_pid) = world.corps.get(&cid).map(|c| c.host_polity_id.clone()) else {
            continue;
        };
        // Escalating anti-monopoly levy: `95 Cr * count * (1 + (count - 1) / 2)`
        let base_levy = Milli::from_int(ANTI_MONOPOLY_LEVY_PER_VENDOR_CR * buyout_count);
        let mult_bp = 10_000 + (buyout_count.saturating_sub(1)) * 2_500;
        let want_levy = base_levy.mul_bp(mult_bp);

        let corp_acc = AccountId::Corp(cid.clone());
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
    let resolved_thresholds = resolve_world_rd_gen_thresholds_bp(world);
    let thresholds = &resolved_thresholds;
    let gen_cap = world.rules_cfg.rd_generalist_ceiling_bp;
    let spec_cap = world.rules_cfg.rd_specialist_ceiling_bp;
    let resolved_host_corp = match seat {
        Seat::Corp { corp_id } => Some(corp_id.clone()),
        Seat::Lord { polity_id } => world.host_corp_id_for_polity(polity_id),
        Seat::System => Some(world.player_corp_id.clone()),
    };
    let corp_id: &String = resolved_host_corp
        .as_ref()
        .unwrap_or(&world.player_corp_id);
    let default_plan = CorpFrontierRdPlan::default();
    let plan = book.corp_rd_plans.get(corp_id).unwrap_or(&default_plan);
    let quote = plan.quote();

    let host_polity = world
        .corps
        .get(corp_id)
        .map(|c| c.host_polity_id.as_str())
        .unwrap_or(world.player_polity_id.as_str());
    let now_month = world.clock.month_index();

    let keels = book.unlocked_keel_materials_with_thresholds(corp_id, thresholds);
    let unlocked_keel_materials = keels
        .iter()
        .map(|k| match k {
            KeelMaterialTier::StandardSteel => "standard_steel".to_string(),
            KeelMaterialTier::CarbonNanoKeel => "carbon_nano_keel".to_string(),
            KeelMaterialTier::InertialGravityMesh => "inertial_gravity_mesh".to_string(),
        })
        .collect();
    let unlocked_keel_materials_zh = keels
        .iter()
        .map(|k| k.label_zh().to_string())
        .collect();

    let ref_b = plan
        .monthly_budget_per_frontier
        .max(Milli::from_int(100));
    let mut multiplier_ladder = Vec::new();
    for n in 1u8..=6u8 {
        let share_bp = (10_000u32 / (n as u32)) as u16;
        let proj_cost = Milli(ref_b.raw().saturating_mul(n as i64));
        let proj_ceil = compute_domain_achievable_ceiling_bp_for_world(
            world,
            share_bp,
            ref_b,
            25,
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
                .unwrap_or_else(|| CorpFrontierProgress::new(f));
            let (def_rid, def_rzh) = f.default_route_for_corp(corp_id);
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
                .max(baseline_fom_for_gen(fp.own_gen, thresholds));
            let own_gen = classify_gen_from_fom_bp(cur_fom, thresholds).max(fp.own_gen);
            let (eff_gen, eff_fom, _, eff_route_zh) =
                book.effective_corp_frontier_profile(corp_id, f, thresholds);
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
                label_zh: f.label_zh().to_string(),
                active: b > Milli::ZERO,
                corp_own_gen: own_gen,
                corp_effective_gen: eff_gen,
                galactic_frontier_gen: gal,
                public_pool_gen: pub_g,
                progress: prog_milli,
                work_required: req_milli,
                progress_pct: pct,
                domestic_fallback_name_zh: f.domestic_fallback_name_zh().to_string(),
                domestic_fallback_efficiency_bp: f.domestic_fallback_efficiency_bp(),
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
                .max(baseline_fom_for_gen(v.tech_gen, thresholds));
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
            let (q_single, _) = v.license_fee_quote(corp_id, VendorLicenseMode::SingleHull);
            let (q_ph_up, q_ph_roy) = v.license_fee_quote(corp_id, VendorLicenseMode::PerHull);
            let (q_excl, _) = v.license_fee_quote(corp_id, VendorLicenseMode::Exclusive);

            ViewComponentVendor {
                id: v.id.clone(),
                name: v.name.clone(),
                home_polity_id: v.home_polity_id.clone(),
                home_polity_name: home_name,
                primary_frontier: v.primary_frontier.as_str().to_string(),
                primary_frontier_zh: v.primary_frontier.label_zh().to_string(),
                primary_lineage_id: v.primary_lineage_id.clone(),
                primary_lineage_zh: v.primary_lineage_zh.clone(),
                secondary_frontier: v.secondary_frontier.map(|f| f.as_str().to_string()),
                secondary_frontier_zh: v.secondary_frontier.map(|f| f.label_zh().to_string()),
                secondary_lineage_zh: v.secondary_lineage_zh.clone(),
                tech_gen: v.tech_gen,
                mil_spec_gen: v.mil_spec_gen,
                rd_progress_pct: pct,
                figure_of_merit_bp: vfom,
                achievable_ceiling_bp: v.achievable_ceiling_bp.max(vfom),
                rd_reinvest_bp: v.rd_reinvest_bp,
                cash_balance: cash,
                enterprise_valuation: v.enterprise_valuation(cash),
                corp_equity_bp: v.corp_equity_bp,
                embargo_foreign: v.embargo_foreign,
                can_license: blocked_reason.is_none(),
                blocked_reason,
                volume_learning_mult_bp: v.volume_learning_mult_bp(),
                conglomerate_damping_bp: v.conglomerate_damping_bp(),
                quote_single_hull_fee: q_single,
                quote_per_hull_upfront: q_ph_up,
                quote_per_hull_royalty: q_ph_roy,
                quote_exclusive_fee: q_excl,
                quote_buy_15pct_cost: v.equity_acquisition_cost(1_500, cash),
                quote_buy_30pct_cost: v.equity_acquisition_cost(3_000, cash),
                quote_buy_49pct_cost: v.equity_acquisition_cost(4_900, cash),
                quote_buy_100pct_cost: v.equity_acquisition_cost(10_000, cash),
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
        .map(|l| ViewPublishedPatentListing {
            id: l.id.clone(),
            owner_corp_id: l.owner_corp_id.clone(),
            owner_house_id: l.owner_house_id.clone(),
            owner_display_name: l.owner_display_name.clone(),
            source_id: l.source_id.clone(),
            title: l.title.clone(),
            frontier: l.frontier.as_str().to_string(),
            frontier_zh: l.frontier.label_zh().to_string(),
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
                .map(|f| f.label_zh().to_string())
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
            compute_polity_private_innovation_climate_pure(world, host_polity, Milli::ZERO)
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
            .map(|f| f.label_zh().to_string())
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
            .map(|f| f.label_zh().to_string())
            .collect(),
        unlocked_keel_materials,
        unlocked_keel_materials_zh,
        multiplier_ladder,
        frontiers,
        vendors,
        listings,
        corp_vendor_licenses,
        civilian_demand,
        anti_monopoly_levy_per_vendor: Milli::from_int(ANTI_MONOPOLY_LEVY_PER_VENDOR_CR),
        last_month_anti_monopoly_levy: book.last_month_anti_monopoly_levy,
        cumulative_anti_monopoly_levy: book.cumulative_anti_monopoly_levy,
        last_month_patent_royalties_to_corp: book.last_month_patent_royalties_to_corp,
        cumulative_patent_royalties_to_corp: book.cumulative_patent_royalties_to_corp,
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

        // 1) Zero hardcoded count fine: org_multiplier is strictly 1x for all N = 1..=6
        for n in 1..=6 {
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

        // 6-line sprawling generalist conglomerate: 120 Cr × 6 = 720 Cr/month (`focus_share_bp ≈ 1_666 bp` = 16.7%)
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
        assert_eq!(q6.escalated_org_cost, Milli::from_int(720));

        let corp_before = world.ledger.balance(&AccountId::Corp(cid.clone()));
        let hh_before = world.ledger.balance(&AccountId::Households(host_pid.clone()));
        settle_corp_multi_frontier_rd_month(&mut world).unwrap();
        let paid_m1 = world.contracts.patent_ecosystem.corp_rd_plans[&cid].last_month_paid_cost;
        assert_eq!(paid_m1, q6.total_monthly_required);
        assert_eq!(
            corp_before - world.ledger.balance(&AccountId::Corp(cid.clone())),
            paid_m1
        );
        assert_eq!(
            world.ledger.balance(&AccountId::Households(host_pid.clone())) - hh_before,
            paid_m1
        );

        // Run 108 months (9 years) of 6-line Generalist R&D, recycling civilian revenue Households -> Corp internally
        for _ in 0..108 {
            let hh_bal = world.ledger.balance(&AccountId::Households(host_pid.clone()));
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
        assert!(
            world
                .contracts
                .patent_ecosystem
                .unlocked_keel_materials(&cid)
                .contains(&KeelMaterialTier::CarbonNanoKeel)
        );
        assert!(
            world
                .contracts
                .patent_ecosystem
                .unlocked_keel_materials(&cid)
                .contains(&KeelMaterialTier::InertialGravityMesh)
        );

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
        let generalist_torch =
            &world.contracts.patent_ecosystem.corp_rd_plans[&cid].frontiers
                [&TechFrontier::MagneticTorchPropulsion];
        let specialist_torch =
            &spec_world.contracts.patent_ecosystem.corp_rd_plans[&spec_cid].frontiers
                [&TechFrontier::MagneticTorchPropulsion];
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
        let mut ion_specs = evaluate_component_specs(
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

        let mut torch_specs = evaluate_component_specs(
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
        for sub in ["fusion_torch", "plasma_pinch", "chemical_vector", "z_pinch_torch"] {
            assert_eq!(
                TechFrontier::MagneticTorchPropulsion
                    .route_mapping_for_lineage(sub)
                    .0,
                "z_pinch_torch",
                "subtype `{sub}` must map to z_pinch_torch"
            );
        }
        for sub in ["ion_cruiser", "helicon_mirror_drive", "mirror_drive", "hall_ion"] {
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
        assert_eq!(cash_tight_world.ledger.cumulative_external_flow, tight_init_ext);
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
        let vendor_cash_before =
            world.ledger.balance(&AccountId::NpcEco("vendor:tianshu_lattice".into()));
        exec_corp_cmd(
            &mut world,
            1,
            SeatCommand::LicenseVendorPatent {
                vendor_id: "tianshu_lattice".into(),
                license_mode: "per_hull".into(),
            },
        );
        let corp_spent = corp_cash_before - world.ledger.balance(&AccountId::Corp(cid.clone()));
        let vendor_gained =
            world.ledger.balance(&AccountId::NpcEco("vendor:tianshu_lattice".into()))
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

        // Step a full 30-day simulation month through `step_day_v2` to verify end-to-end engine integration!
        for _ in 0..DAYS_PER_MONTH_V2 {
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
        assert_eq!(view.patent_ecosystem.frontiers.len(), 6);
        assert_eq!(view.patent_ecosystem.multiplier_ladder.len(), 6);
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

        let cl_rich = &world_rich.contracts.patent_ecosystem.polity_innovation_climate[&pid];
        let cl_poor = &world_poor.contracts.patent_ecosystem.polity_innovation_climate[&pid];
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
        use std::sync::Arc;
        use crate::v2::policy_host::{PolicyHost, V2LuaPolicyHost};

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
