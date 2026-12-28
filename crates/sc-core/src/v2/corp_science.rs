//! Authentic Procedural-Cosmos Physics Fitting, Materials Science Characterization,
//! Subsystem Prototype Bench-Testing, Paid Empirical Probes, Wreckage Forensics, and Patent Registry.
//!
//! Hard engineering invariants:
//! - 100% pure-integer fixed-point math (`Milli(i64)` / `i64` / `i128` / `bp`), ZERO `f64`.
//! - Deterministic `BTreeMap` / `BTreeSet` iteration only (ZERO `HashMap`).
//! - ZERO hidden-truth reads in ANY public prediction, curve projection, preview, hint, or AI input!
//! - All empirical sampling passes strictly through transient isolated `TruthHost` (`eval.lua`)
//!   returning sanitized `ObservationOutcome` only.
//! - All research budgets, paid science probes, bench-test outlays, patent filing fees, and
//!   licensing royalties settle strictly through `world.ledger` honoring SFC I1–I4.

use std::collections::{BTreeMap, BTreeSet};

use rayon::prelude::*;

use sc_v2_data::ops::fitting::{
    refit_domain_model_with_cfg, FittingConfig, Observation, ObservationPool, RecommendedProbe,
    SliceContext, SliceCurveProjection, FAILURE_OK, SOURCE_BENCH, SOURCE_SEA_TRIAL,
    SOURCE_WRECKAGE,
};
use sc_v2_data::ops::lut::BakedLutBank;
use sc_v2_data::types::CompiledV2Data;
use serde::{Deserialize, Serialize};

use crate::hooks::CoreError;
use crate::milli::Milli;
use crate::v2::patent_ecosystem::TechFrontier;
use crate::v2::policy_host::{
    self, CorpScienceAiCandidate, CorpScienceAiInput, CorpScienceAiPlan, CosmicLawTruth,
    CosmosSampleRequest, ObservationOutcome, PolicyHost,
};
use crate::v2::types::{
    compute_duane_matured_reliability_bp_with_bundle, AccountId, CertifiedComponentSnapshotV2,
    ComponentCategory, ComponentDesignV2, ComponentDevStage, ComponentReliabilityTelemetry,
    ComponentSpecsV2, ComponentTestReport, ControllerKind, CorpDoctrine, CorpScienceBook,
    CorpState, DetRng, DomainObservationState, EmpiricalSamplePoint, HullClass, ItemKey,
    JitProcurementChannel, LocationId, MaterialFamily, MaterialScienceState, OwnerId,
    PatentPolicy, PatentRecordV2, PhysicsDomain, PhysicsLawState, WorldV2,
};
use crate::v2::vic3_economy;

pub const SCIENCE_PROBE_CASH_COST_TRADE: i64 = 35;
pub const CERTIFICATION_NEIGHBORHOOD_RADIUS_BP: i64 = 250;
pub const WRECKAGE_DOMAIN_WEIGHT_CAP_BP: u32 = 15_000;

#[inline]
fn fitting_cfg_for_world(w: &WorldV2) -> FittingConfig {
    FittingConfig::from_bundle(w.data(), w.try_luts())
}

#[inline]
pub(super) fn data_arc_from_ref(data: &CompiledV2Data) -> std::sync::Arc<CompiledV2Data> {
    let base = CompiledV2Data::official_base();
    if data.bundle_hash == base.bundle_hash {
        base
    } else {
        std::sync::Arc::new(data.clone())
    }
}

pub fn category_slug(cat: ComponentCategory) -> &'static str {
    match cat {
        ComponentCategory::Thruster => "thruster",
        ComponentCategory::Reactor => "reactor",
        ComponentCategory::HullShell => "hull_shell",
        ComponentCategory::Cabin => "cabin",
        ComponentCategory::Control => "control",
        ComponentCategory::Radiator => "radiator",
        ComponentCategory::Weapon => "weapon",
    }
}

fn hull_slug(hull: HullClass) -> &'static str {
    match hull {
        HullClass::Corvette => "corvette",
        HullClass::Destroyer => "destroyer",
        HullClass::Cruiser => "cruiser",
        HullClass::Battleship => "battleship",
        HullClass::Mining => "mining",
        HullClass::Freighter => "freighter",
        HullClass::Colony => "colony",
        HullClass::Survey => "survey",
    }
}

#[inline]
fn duane_bounds_from_data(
    data: &CompiledV2Data,
    inten_bp: u16,
) -> (u32, u32, u32, u32, u32) {
    let duane_cfg = &data.maintenance_and_reliability.duane_reliability;
    let hi_cfg = data.u32_at(
        "/physics/subtypes_and_fitting/fees_and_gates/duane_target_hi_bp",
        9_880,
    );
    let lo_cfg = data.u32_at(
        "/physics/subtypes_and_fitting/fees_and_gates/duane_target_lo_bp",
        8_000,
    );
    let ihi_cfg = data.u32_at(
        "/physics/subtypes_and_fitting/fees_and_gates/duane_init_hi_bp",
        8_650,
    );
    let ilo_cfg = data.u32_at(
        "/physics/subtypes_and_fitting/fees_and_gates/duane_init_lo_bp",
        6_800,
    );
    let base_sub = data.u32_at(
        "/physics/subtypes_and_fitting/fees_and_gates/duane_teething_base_sub_bp",
        950,
    );
    let inten_floor = data.u16_at(
        "/physics/subtypes_and_fitting/fees_and_gates/duane_teething_inten_floor_bp",
        4_500,
    );
    let inten_div = data
        .u32_at(
            "/physics/subtypes_and_fitting/fees_and_gates/duane_teething_inten_div",
            5,
        )
        .max(1);
    let target_hi = hi_cfg.min(duane_cfg.max_rel_bp);
    let target_lo = lo_cfg.max(duane_cfg.min_target_bp).min(target_hi);
    let init_hi = ihi_cfg.min(duane_cfg.max_rel_bp);
    let init_lo = ilo_cfg.max(duane_cfg.min_init_bp).min(init_hi);
    let teething_sub = base_sub + u32::from(inten_bp.saturating_sub(inten_floor)) / inten_div;
    (target_lo, target_hi, init_lo, init_hi, teething_sub)
}

/// Fixed topological order of the 6 canonical future physics domains (`data/v2/physics/domains.json`).
pub const CANONICAL_COSMIC_DOMAINS: [&str; 6] = [
    "keel_gravity_materials",
    "thermal_superconductors",
    "magnetic_torch_propulsion",
    "fire_control_supercomputing",
    "heavy_naval_ordnance",
    "closed_loop_biosphere",
];

pub fn cosmic_domain_index(domain_id: &str) -> Option<usize> {
    CANONICAL_COSMIC_DOMAINS
        .iter()
        .position(|&d| d == domain_id)
}

pub fn cosmic_domain_label_zh(domain_id: &str) -> &'static str {
    match domain_id {
        "keel_gravity_materials" => "超巨型引力承力材料",
        "thermal_superconductors" => "极低温超导配电与相变排热",
        "magnetic_torch_propulsion" => "长喷管磁约束聚变火炬",
        "fire_control_supercomputing" => "分布式抗扰火控超算",
        "heavy_naval_ordnance" => "脊柱电磁重炮与近防阵列",
        "closed_loop_biosphere" => "百万人口闭环生态穹顶",
        _ => "未知物理域",
    }
}

pub fn cosmic_domain_for_category(cat: ComponentCategory) -> &'static str {
    match cat {
        ComponentCategory::HullShell => "keel_gravity_materials",
        ComponentCategory::Reactor | ComponentCategory::Radiator => "thermal_superconductors",
        ComponentCategory::Thruster => "magnetic_torch_propulsion",
        ComponentCategory::Control => "fire_control_supercomputing",
        ComponentCategory::Weapon => "heavy_naval_ordnance",
        ComponentCategory::Cabin => "closed_loop_biosphere",
    }
}

pub fn cosmic_domain_for_frontier(f: TechFrontier) -> &'static str {
    match f {
        TechFrontier::KeelGravityMaterials => "keel_gravity_materials",
        TechFrontier::ThermalSuperconductors => "thermal_superconductors",
        TechFrontier::MagneticTorchPropulsion => "magnetic_torch_propulsion",
        TechFrontier::FireControlSupercomputing => "fire_control_supercomputing",
        TechFrontier::HeavyNavalOrdnance => "heavy_naval_ordnance",
        TechFrontier::ClosedLoopBiosphere => "closed_loop_biosphere",
    }
}

pub fn frontier_for_cosmic_domain(domain_id: &str) -> Option<TechFrontier> {
    match domain_id {
        "keel_gravity_materials" => Some(TechFrontier::KeelGravityMaterials),
        "thermal_superconductors" => Some(TechFrontier::ThermalSuperconductors),
        "magnetic_torch_propulsion" => Some(TechFrontier::MagneticTorchPropulsion),
        "fire_control_supercomputing" => Some(TechFrontier::FireControlSupercomputing),
        "heavy_naval_ordnance" => Some(TechFrontier::HeavyNavalOrdnance),
        "closed_loop_biosphere" => Some(TechFrontier::ClosedLoopBiosphere),
        _ => None,
    }
}

pub fn physics_domain_for_cosmic_domain(domain_id: &str) -> PhysicsDomain {
    match domain_id {
        "keel_gravity_materials" => PhysicsDomain::FusionEnergetics,
        "thermal_superconductors" | "closed_loop_biosphere" => PhysicsDomain::RadiativeThermo,
        "magnetic_torch_propulsion" | "heavy_naval_ordnance" => PhysicsDomain::Magnetoplasma,
        "fire_control_supercomputing" => PhysicsDomain::Electrodynamics,
        _ => PhysicsDomain::Magnetoplasma,
    }
}

pub fn primary_cosmic_domain_for_physics(dom: PhysicsDomain) -> &'static str {
    match dom {
        PhysicsDomain::FusionEnergetics => "keel_gravity_materials",
        PhysicsDomain::RadiativeThermo => "thermal_superconductors",
        PhysicsDomain::Magnetoplasma => "magnetic_torch_propulsion",
        PhysicsDomain::Electrodynamics => "fire_control_supercomputing",
    }
}

pub fn material_slug(fam: MaterialFamily) -> &'static str {
    match fam {
        MaterialFamily::Superalloy => "superalloy",
        MaterialFamily::Nanocomposite => "nanocomposite",
        MaterialFamily::Superconductor => "superconductor",
        MaterialFamily::MetamaterialArmor => "metamaterial_armor",
    }
}

pub fn material_from_slug(s: &str) -> Option<MaterialFamily> {
    match s {
        "superalloy" => Some(MaterialFamily::Superalloy),
        "nanocomposite" => Some(MaterialFamily::Nanocomposite),
        "superconductor" => Some(MaterialFamily::Superconductor),
        "metamaterial_armor" => Some(MaterialFamily::MetamaterialArmor),
        _ => None,
    }
}

pub(super) fn category_from_slug(s: &str) -> Option<ComponentCategory> {
    match s {
        "thruster" => Some(ComponentCategory::Thruster),
        "reactor" => Some(ComponentCategory::Reactor),
        "hull_shell" => Some(ComponentCategory::HullShell),
        "cabin" => Some(ComponentCategory::Cabin),
        "control" => Some(ComponentCategory::Control),
        "radiator" => Some(ComponentCategory::Radiator),
        "weapon" => Some(ComponentCategory::Weapon),
        _ => None,
    }
}

pub fn hull_scale_bp_with_data(data: &CompiledV2Data, hull: HullClass) -> i64 {
    let fallback = match hull {
        HullClass::Corvette | HullClass::Survey | HullClass::Mining => 5_000,
        HullClass::Destroyer | HullClass::Freighter | HullClass::Colony => 8_000,
        HullClass::Cruiser => 14_000,
        HullClass::Battleship => 24_000,
    };
    data.i64_at(
        &format!("/physics/subtypes_and_fitting/hull_scales_bp/{}", hull_slug(hull)),
        fallback,
    )
}

pub fn hull_scale_bp(hull: HullClass) -> i64 {
    hull_scale_bp_with_data(CompiledV2Data::official_base_static(), hull)
}

/// Ensure all 6 canonical future physics domain observation states exist on a corporation's science book.
pub fn ensure_corp_domain_states(science: &mut CorpScienceBook) {
    for &dom_id in &CANONICAL_COSMIC_DOMAINS {
        science
            .domain_states
            .entry(dom_id.to_string())
            .or_insert_with(|| DomainObservationState::new(dom_id));
    }
}

/// Lazily materialize `world.cosmic_truth` if absent (e.g., unit-test or migrated legacy save)
/// WITHOUT ever modifying immutable `world.cosmos_genesis_id`.
pub fn ensure_world_cosmic_truth(world: &mut WorldV2) -> Result<CosmicLawTruth, CoreError> {
    if let Some(ref truth) = world.cosmic_truth {
        return Ok(truth.clone());
    }
    let data = world.data();
    let truth = policy_host::generate_cosmic_truth_transient(
        &data,
        &world.cosmos_genesis_id,
        &world.map_seed,
        &world.rng_secret,
    )?;
    world.cosmic_truth = Some(truth.clone());
    Ok(truth)
}

fn hash_sample_seed(corp_id: &str, domain_id: &str, sample_seq: u64) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in corp_id
        .as_bytes()
        .iter()
        .chain([0xffu8].iter())
        .chain(domain_id.as_bytes().iter())
    {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h ^= sample_seq.wrapping_mul(0x9e3779b97f4a7c15);
    h = h.wrapping_mul(0xbf58476d1ce4e5b9);
    h ^ (h >> 31)
}

/// Strictly PUBLIC achieved mastery level (`0..=10_000 bp`) of one domain for a corporation.
/// Used ONLY to compute deterministic topological-predecessor public inputs `(pub_u1, pub_u2)`
/// (ZERO dependence on hidden `truth.couplings`!).
pub fn public_domain_mastery_bp(world: &WorldV2, corp_id: &str, domain_id: &str) -> i64 {
    if let Some(frontier) = frontier_for_cosmic_domain(domain_id) {
        if let Some(plan) = world.contracts.patent_ecosystem.corp_rd_plans.get(corp_id) {
            if let Some(fp) = plan.frontiers.get(&frontier) {
                return ((fp.figure_of_merit_bp - 10_000).max(0) * 3).min(10_000);
            }
        }
    }
    if let Some(corp) = world.corps.get(corp_id) {
        if let Some(ds) = corp.science.domain_states.get(domain_id) {
            if ds.fitted.n_ok_observations > 0 {
                return ((ds.fitted.dominant.y_center_bp - 10_000).max(0) * 2).min(10_000);
            }
        }
    }
    0
}

/// Strictly PUBLIC topological-predecessor upstream coordinates `(u1_bp, u2_bp)` for `Observation`
/// & `SliceContext` (NEVER inspects `world.cosmic_truth.couplings` — 0-bit side-channel proof!).
pub fn public_upstream_slice_coords(world: &WorldV2, corp_id: &str, domain_id: &str) -> (i64, i64) {
    let Some(idx) = cosmic_domain_index(domain_id) else {
        return (0, 0);
    };
    let u1 = if idx >= 1 {
        public_domain_mastery_bp(world, corp_id, CANONICAL_COSMIC_DOMAINS[idx - 1])
    } else {
        0
    };
    let u2 = if idx >= 2 {
        public_domain_mastery_bp(world, corp_id, CANONICAL_COSMIC_DOMAINS[idx - 2])
    } else {
        0
    };
    (u1, u2)
}

/// True incoming DAG upstream coordinates `(truth_u1, truth_u2)` passed ONLY to transient `TruthHost`
/// when evaluating `eval.lua` (NEVER stored on public `Observation` or `SeatView`!).
fn truth_coupling_inputs_for_eval(
    world: &WorldV2,
    truth: &CosmicLawTruth,
    corp_id: &str,
    domain_id: &str,
) -> (i64, i64) {
    let mut u1 = 0i64;
    let mut u2 = 0i64;
    let mut slot = 0u8;
    for edge in &truth.couplings {
        if edge.dst_domain_id == domain_id {
            slot += 1;
            let lvl = public_domain_mastery_bp(world, corp_id, &edge.src_domain_id);
            if slot == 1 {
                u1 = lvl;
            } else if slot == 2 {
                u2 = lvl;
                break;
            }
        }
    }
    (u1, u2)
}

fn failure_code_label_zh(code: u8) -> &'static str {
    match code {
        1 => "热负荷断崖过载 (thermal_cliff)",
        2 => "应力脆断/结构失稳 (stress_fracture)",
        3 => "高频谐振失稳跳闸 (resonance_trip)",
        _ => "正常稳定 (ok)",
    }
}

/// Pure-integer floor square root via binary/Newton iteration (`isqrt(x)` for `x >= 0`).
#[inline]
pub fn isqrt_i64(x: i64) -> i64 {
    if x <= 0 {
        return 0;
    }
    (x as u64).isqrt() as i64
}

fn fmt_milli(m: Milli) -> String {
    let raw = m.raw();
    let sign = if raw < 0 { "-" } else { "" };
    let abs = raw.unsigned_abs();
    let whole = abs / 1000;
    let frac = (abs % 1000) / 10;
    format!("{sign}{whole}.{frac:02}")
}

/// Public curve point projected to UI for scientific regression & confidence-band plotting (zero JS math).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LawCurveSampleView {
    pub intensity_bp: u16,
    pub predicted_yield_bp: i64,
    pub lower_bound_bp: i64,
    pub upper_bound_bp: i64,
}

/// Pure-Rust preview payload for `POST /api/v2/component.preview`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComponentPreviewResponse {
    pub category: ComponentCategory,
    pub subtype: String,
    pub governing_law: PhysicsDomain,
    #[serde(default)]
    pub cosmic_domain_id: String,
    pub material_family: MaterialFamily,
    pub process_id: String,
    pub process_unlocked: bool,
    pub predicted_yield_bp: i64,
    pub uncertainty_band_bp: u32,
    pub estimated_sweet_spot_bp: i64,
    pub estimated_safe_intensity_bp: i64,
    #[serde(default)]
    pub p_fail_est_bp: i64,
    #[serde(default)]
    pub is_extrapolation: bool,
    #[serde(default)]
    pub has_cert_coverage: bool,
    pub predicted_specs: ComponentSpecsV2,
}

/// Check whether a manufacturing process is unlocked by the corporation's Materials Science characterization.
pub fn is_process_unlocked_with_data(
    data: &CompiledV2Data,
    science: &CorpScienceBook,
    unlocked_tags: &std::collections::BTreeSet<String>,
    process_id: &str,
) -> bool {
    let Some(proc_val) = data.section(&format!(
        "/physics/subtypes_and_fitting/processes/{process_id}"
    )) else {
        return false;
    };
    if proc_val["always_unlocked"].as_bool() == Some(true) || unlocked_tags.contains(process_id) {
        return true;
    }
    let req_bp = proc_val["unlock_char_bp"].as_u64().unwrap_or(5_000) as u32;
    proc_val["unlock_materials"]
        .as_array()
        .is_some_and(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().and_then(material_from_slug))
                .any(|fam| {
                    science
                        .materials
                        .get(&fam)
                        .is_some_and(|m| m.characterization_bp >= req_bp)
                })
        })
}

pub fn is_process_unlocked(
    science: &CorpScienceBook,
    unlocked_tags: &std::collections::BTreeSet<String>,
    process_id: &str,
) -> bool {
    is_process_unlocked_with_data(
        CompiledV2Data::official_base_static(),
        science,
        unlocked_tags,
        process_id,
    )
}

/// Initialize the corporation's 6 Cosmic Domain Observation Pools, Legacy Law Views,
/// Material Families, and all 28 Certified Gen-0 Baseline Subsystems from `data/v2/physics/components_gen0.json`
/// (every Gen-0 component anchored strictly inside low-energy `[1800, 3000] bp`).
pub fn init_corp_science(rng_secret: &str) -> CorpScienceBook {
    init_corp_science_with_data(rng_secret, CompiledV2Data::official_base_static())
}

pub fn init_corp_science_with_data(rng_secret: &str, data: &CompiledV2Data) -> CorpScienceBook {
    let data_arc = data_arc_from_ref(data);
    let init_law_fit = data.u32_at(
        "/physics/subtypes_and_fitting/fees_and_gates/init_law_fit_precision_bp",
        3_000,
    );
    let init_mat_char = data.u32_at(
        "/physics/subtypes_and_fitting/fees_and_gates/init_material_char_bp",
        3_800,
    );
    let def_basic_cr = data.i64_at(
        "/physics/subtypes_and_fitting/fees_and_gates/default_basic_monthly_budget_cr",
        60,
    );
    let def_mat_cr = data.i64_at(
        "/physics/subtypes_and_fitting/fees_and_gates/default_materials_monthly_budget_cr",
        60,
    );
    let gen0_min_rel = data.u32_at(
        "/physics/subtypes_and_fitting/fees_and_gates/gen0_min_reliability_bp",
        9_100,
    );
    let gen0_init_months = data.i64_at(
        "/physics/subtypes_and_fitting/fees_and_gates/gen0_init_operating_part_months",
        400,
    )
    .max(0) as u64;

    let mut physics_laws = BTreeMap::new();
    for domain in PhysicsDomain::ALL {
        let mut rng = DetRng::from_parts(rng_secret, "v2_physics_law", domain.index() as u64 + 1);
        let true_sweet_spot_bp = rng.range_i64(5_800, 8_200);
        let true_gain_slope_bp = rng.range_i64(9_300, 11_300);
        let true_instability_knee_bp = rng.range_i64(7_100, 8_700);
        physics_laws.insert(
            domain,
            PhysicsLawState {
                domain,
                true_sweet_spot_bp,
                true_gain_slope_bp,
                true_instability_knee_bp,
                fit_precision_bp: init_law_fit,
                allocated_weight_bp: 2_500,
                empirical_test_count: 0,
                samples: Vec::new(),
            },
        );
    }

    let mut materials = BTreeMap::new();
    for family in MaterialFamily::ALL {
        let mut rng =
            DetRng::from_parts(rng_secret, "v2_material_science", family.index() as u64 + 101);
        let true_stress_ceiling_bp = rng.range_i64(9_000, 11_000);
        let true_mass_saving_bp = rng.range_i64(9_200, 11_000);
        materials.insert(
            family,
            MaterialScienceState {
                family,
                true_stress_ceiling_bp,
                true_mass_saving_bp,
                characterization_bp: init_mat_char,
                grade_unlocked: 1,
                allocated_weight_bp: 2_500,
                empirical_test_count: 0,
                samples: Vec::new(),
            },
        );
    }

    let mut domain_states = BTreeMap::new();
    for &dom_id in &CANONICAL_COSMIC_DOMAINS {
        domain_states.insert(dom_id.to_string(), DomainObservationState::new(dom_id));
    }

    let mut book = CorpScienceBook {
        royalties_this_month: Milli::ZERO,
        basic_monthly_budget: Milli::from_int(def_basic_cr),
        materials_monthly_budget: Milli::from_int(def_mat_cr),
        physics_laws,
        materials,
        components: BTreeMap::new(),
        patents: BTreeMap::new(),
        npc_tech_diffusion_bp: 0,
        certified_snapshots: BTreeMap::new(),
        sea_trialed_signatures: BTreeSet::new(),
        reliability_telemetry: BTreeMap::new(),
        maintenance_summary: crate::v2::types::CorpMaintenanceSummary::default(),
        domain_states,
        probe_idempotency_keys: BTreeSet::new(),
        wreckage_domain_weight_bp: BTreeMap::new(),
    };

    for def in data.gen0_components.components.values() {
        let Some(cat) = category_from_slug(&def.category) else {
            continue;
        };
        let mat_fam = material_from_slug(&def.material_family).unwrap_or(MaterialFamily::Superalloy);
        let inten = (def.intensity_bp.clamp(1_800, 3_000)) as u16;
        let tune = (def.tuning_bp.clamp(0, 10_000)) as u16;
        let mut specs = evaluate_component_specs_with_outcome_and_bundle(
            &data_arc,
            None,
            &book,
            cat,
            &def.subtype,
            mat_fam,
            &def.process_id,
            inten,
            tune,
            None,
        );
        specs.innovation_score_bp = 10_000;
        specs.reliability_bp = specs.reliability_bp.max(gen0_min_rel);
        book.reliability_telemetry.insert(
            def.id.clone(),
            ComponentReliabilityTelemetry {
                initial_teething_rel_bp: specs.reliability_bp,
                target_mature_rel_bp: specs.reliability_bp,
                current_matured_rel_bp: specs.reliability_bp,
                bench_test_cycles: 0,
                sea_trial_cycles: 0,
                combat_stress_cycles: 0,
                fleet_operating_part_months: gen0_init_months,
            },
        );
        let rev_key = format!("{}@r1", def.id);
        book.certified_snapshots.insert(
            rev_key.clone(),
            CertifiedComponentSnapshotV2 {
                revision_key: rev_key,
                component_id: def.id.clone(),
                name: def.name.clone(),
                category: cat,
                subtype: def.subtype.clone(),
                material_family: mat_fam,
                process_id: def.process_id.clone(),
                revision: 1,
                intensity_bp: inten,
                tuning_bp: tune,
                certified_day: 0,
                specs: specs.clone(),
                spec_revision: 1,
                law_epoch: 1,
            },
        );
        book.components.insert(
            def.id.clone(),
            ComponentDesignV2 {
                id: def.id.clone(),
                name: def.name.clone(),
                category: cat,
                subtype: def.subtype.clone(),
                material_family: mat_fam,
                process_id: def.process_id.clone(),
                intensity_bp: inten,
                tuning_bp: tune,
                is_baseline_gen0: true,
                stage: ComponentDevStage::Certified,
                revision: 1,
                tests_run: 1,
                empirical_fit_bp: 10_000,
                predicted_specs: specs.clone(),
                measured_specs: Some(specs),
                last_report: None,
                patent_id: None,
                built_units: 0,
                created_day: 0,
            },
        );
    }

    book
}

fn eval_law_prior_lua(
    data: &std::sync::Arc<CompiledV2Data>,
    law: Option<&PhysicsLawState>,
    mat_char_bp: u32,
    process_id: &str,
    intensity_bp: u16,
    tuning_bp: u16,
    include_curve: bool,
) -> serde_json::Value {
    let (dom_idx, fit_bp, best_opt) = match law {
        Some(l) => (
            l.domain.index(),
            l.fit_precision_bp,
            l.samples
                .iter()
                .max_by_key(|s| (s.measured_yield_bp, s.day))
                .map(|s| s.tuning_bp),
        ),
        None => (0, 3_000, None),
    };
    policy_host::eval_data_lua_policy(
        data,
        "science/component_and_lab.lua",
        "evaluate_law_prior_and_curve",
        &serde_json::json!({
            "domain_index": dom_idx,
            "has_best_sample": best_opt.is_some(),
            "best_sample_tuning_bp": best_opt.unwrap_or(5_200),
            "fit_precision_bp": fit_bp,
            "mat_characterization_bp": mat_char_bp,
            "process_id": process_id,
            "intensity_bp": intensity_bp,
            "tuning_bp": tuning_bp,
            "include_curve": include_curve,
        }),
    )
    .expect("component_and_lab.lua:evaluate_law_prior_and_curve must evaluate cleanly")
}

/// Strictly empirical or classical-prior estimated sweet-spot tuning coordinate (`0..=10_000 bp`).
/// ZERO reads of hidden `law.true_sweet_spot_bp`!
pub fn estimated_law_sweet_spot_bp_with_data(
    data: &std::sync::Arc<CompiledV2Data>,
    law: &PhysicsLawState,
) -> i64 {
    let out = eval_law_prior_lua(data, Some(law), 3_800, "proc_standard", 2_400, 5_000, false);
    out["estimated_sweet_spot_bp"].as_i64().unwrap_or(5_200)
}

pub fn estimated_law_sweet_spot_bp(law: &PhysicsLawState) -> i64 {
    let base = CompiledV2Data::official_base();
    estimated_law_sweet_spot_bp_with_data(&base, law)
}

pub fn estimated_domain_sweet_spot_bp_with_bundle(
    data: &std::sync::Arc<CompiledV2Data>,
    luts: Option<&BakedLutBank>,
    science: &CorpScienceBook,
    domain_id: &str,
    material_family: MaterialFamily,
) -> i64 {
    if let Some(ds) = science.domain_states.get(domain_id) {
        if ds.fitted.n_ok_observations > 0 {
            let fit_cfg = FittingConfig::from_bundle(data, luts);
            let (_, best_x2, _) = ds.fitted.estimated_best_operating_point_with_cfg(
                &ds.pool,
                ds.last_slice_scale_bp as i64,
                material_family.index() as u8,
                0,
                0,
                &fit_cfg,
            );
            let lo = data.i64_at(
                "/physics/subtypes_and_fitting/law_and_spec_curves/sweet_spot_min_bp",
                1_500,
            );
            let hi = data.i64_at(
                "/physics/subtypes_and_fitting/law_and_spec_curves/sweet_spot_max_bp",
                9_200,
            );
            return best_x2.clamp(lo, hi);
        }
    }
    let dom = physics_domain_for_cosmic_domain(domain_id);
    science
        .physics_laws
        .get(&dom)
        .map(|l| estimated_law_sweet_spot_bp_with_data(data, l))
        .unwrap_or(5_200)
}

/// Strictly empirical estimated sweet-spot tuning coordinate for one of the 6 cosmic domains.
pub fn estimated_domain_sweet_spot_bp(
    science: &CorpScienceBook,
    domain_id: &str,
    material_family: MaterialFamily,
) -> i64 {
    let base = CompiledV2Data::official_base();
    let luts = policy_host::official_base_luts();
    estimated_domain_sweet_spot_bp_with_bundle(&base, Some(&luts), science, domain_id, material_family)
}

pub fn law_uncertainty_band_bp_with_data(
    data: &std::sync::Arc<CompiledV2Data>,
    law: &PhysicsLawState,
) -> u32 {
    let out = eval_law_prior_lua(data, Some(law), 3_800, "proc_standard", 2_400, 5_000, false);
    out["uncertainty_band_bp"].as_u64().unwrap_or(50) as u32
}

pub fn law_uncertainty_band_bp(law: &PhysicsLawState) -> u32 {
    let base = CompiledV2Data::official_base();
    law_uncertainty_band_bp_with_data(&base, law)
}

/// Safe operating intensity ceiling governed strictly by PUBLIC Materials Science characterization & process.
/// ZERO reads of hidden `mat.true_stress_ceiling_bp`!
pub fn estimated_safe_intensity_bp_with_data(
    data: &std::sync::Arc<CompiledV2Data>,
    mat: &MaterialScienceState,
    process_id: &str,
) -> i64 {
    let out = eval_law_prior_lua(
        data,
        None,
        mat.characterization_bp,
        process_id,
        2_400,
        5_000,
        false,
    );
    out["estimated_safe_intensity_bp"].as_i64().unwrap_or(6_500)
}

pub fn estimated_safe_intensity_bp(
    mat: &MaterialScienceState,
    process_id: &str,
    _use_true: bool,
) -> i64 {
    let base = CompiledV2Data::official_base();
    estimated_safe_intensity_bp_with_data(&base, mat, process_id)
}

/// Pure-prior / empirical law response yield in `bp` (`10_000 == 1.00x Gen-0 reference`).
/// ZERO reads of hidden `true_sweet_spot_bp`, `true_gain_slope_bp`, or `true_instability_knee_bp`!
pub fn compute_law_yield_bp_with_data(
    data: &std::sync::Arc<CompiledV2Data>,
    law: &PhysicsLawState,
    intensity_bp: u16,
    tuning_bp: u16,
) -> i64 {
    let out = eval_law_prior_lua(
        data,
        Some(law),
        3_800,
        "proc_standard",
        intensity_bp,
        tuning_bp,
        false,
    );
    out["law_yield_bp"].as_i64().unwrap_or(10_000)
}

pub fn compute_law_yield_bp(
    law: &PhysicsLawState,
    intensity_bp: u16,
    tuning_bp: u16,
    _use_true: bool,
) -> i64 {
    let base = CompiledV2Data::official_base();
    compute_law_yield_bp_with_data(&base, law, intensity_bp, tuning_bp)
}

/// Precompute curve points across `intensity = 2000..=10000` at optimal estimated tuning for UI plotting.
pub fn sample_law_curve_for_view_with_data(
    data: &std::sync::Arc<CompiledV2Data>,
    law: &PhysicsLawState,
) -> Vec<LawCurveSampleView> {
    let out = eval_law_prior_lua(data, Some(law), 3_800, "proc_standard", 2_400, 5_000, true);
    let mut pts = Vec::new();
    if let Some(arr) = out["curve_points"].as_array() {
        for item in arr {
            pts.push(LawCurveSampleView {
                intensity_bp: item["intensity_bp"].as_u64().unwrap_or(2_000) as u16,
                predicted_yield_bp: item["predicted_yield_bp"].as_i64().unwrap_or(10_000),
                lower_bound_bp: item["lower_bound_bp"].as_i64().unwrap_or(3_000),
                upper_bound_bp: item["upper_bound_bp"].as_i64().unwrap_or(13_000),
            });
        }
    }
    pts
}

pub fn sample_law_curve_for_view(law: &PhysicsLawState) -> Vec<LawCurveSampleView> {
    let base = CompiledV2Data::official_base();
    sample_law_curve_for_view_with_data(&base, law)
}

/// Evaluate complete pure-integer subsystem specifications (`ComponentSpecsV2`) strictly from
/// the corporation's empirical `FittedDomainModel` (when observations exist) or pure public prior.
/// NEVER reads hidden truth fields!
pub fn evaluate_component_specs(
    science: &CorpScienceBook,
    category: ComponentCategory,
    subtype: &str,
    material_family: MaterialFamily,
    process_id: &str,
    intensity_bp: u16,
    tuning_bp: u16,
    _use_true: bool,
) -> ComponentSpecsV2 {
    let base = CompiledV2Data::official_base();
    let luts = policy_host::official_base_luts();
    evaluate_component_specs_with_outcome_and_bundle(
        &base,
        Some(&luts),
        science,
        category,
        subtype,
        material_family,
        process_id,
        intensity_bp,
        tuning_bp,
        None,
    )
}

pub fn evaluate_component_specs_with_outcome(
    science: &CorpScienceBook,
    category: ComponentCategory,
    subtype: &str,
    material_family: MaterialFamily,
    process_id: &str,
    intensity_bp: u16,
    tuning_bp: u16,
    outcome: Option<&ObservationOutcome>,
) -> ComponentSpecsV2 {
    let base = CompiledV2Data::official_base();
    let luts = policy_host::official_base_luts();
    evaluate_component_specs_with_outcome_and_bundle(
        &base,
        Some(&luts),
        science,
        category,
        subtype,
        material_family,
        process_id,
        intensity_bp,
        tuning_bp,
        outcome,
    )
}

/// Core pure-integer subsystem specification synthesizer delegating all 28 subtype engineering
/// formulas and BOM tables to `scripts/v2/science/component_and_lab.lua` + `subtypes_and_fitting.json`.
#[allow(clippy::too_many_arguments)]
pub fn evaluate_component_specs_with_outcome_and_bundle(
    data: &std::sync::Arc<CompiledV2Data>,
    luts: Option<&BakedLutBank>,
    science: &CorpScienceBook,
    category: ComponentCategory,
    subtype: &str,
    material_family: MaterialFamily,
    process_id: &str,
    intensity_bp: u16,
    tuning_bp: u16,
    outcome: Option<&ObservationOutcome>,
) -> ComponentSpecsV2 {
    let law_dom = category.governing_law();
    let cosmic_dom = cosmic_domain_for_category(category);
    let init_law_fit = data.u32_at(
        "/physics/subtypes_and_fitting/fees_and_gates/init_law_fit_precision_bp",
        3_000,
    );
    let init_mat_char = data.u32_at(
        "/physics/subtypes_and_fitting/fees_and_gates/init_material_char_bp",
        3_800,
    );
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

    let inten = i64::from(intensity_bp.clamp(1_800, 10_000));
    let tune = i64::from(tuning_bp.min(10_000));

    let fitted_pred_opt = if outcome.is_none() {
        science.domain_states.get(cosmic_dom).and_then(|ds| {
            if ds.fitted.n_ok_observations > 0 {
                let fit_cfg = FittingConfig::from_bundle(data, luts);
                let p = ds.fitted.predict_point_with_cfg(
                    &ds.pool,
                    inten,
                    tune,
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
        })
    } else {
        None
    };

    let lua_out = policy_host::eval_data_lua_policy(
        data,
        "science/component_and_lab.lua",
        "evaluate_component_specs",
        &serde_json::json!({
            "category": category_slug(category),
            "subtype": subtype,
            "material_family": material_slug(material_family),
            "process_id": process_id,
            "intensity_bp": intensity_bp,
            "tuning_bp": tuning_bp,
            "law_domain_index": law_dom.index(),
            "law_fit_precision_bp": law_fit_bp,
            "has_best_sample": best_sample_opt.is_some(),
            "best_sample_tuning_bp": best_sample_opt.unwrap_or(5_200),
            "mat_characterization_bp": mat_char_bp,
            "has_fitted_pred": fitted_pred_opt.is_some(),
            "fitted_y_bp": fitted_pred_opt.unwrap_or(10_000),
            "has_outcome": outcome.is_some(),
            "measured_y_bp": outcome.map_or(10_000, |o| o.measured_y_bp),
            "measured_heat_bp": outcome.map_or(10_000, |o| o.measured_heat_bp),
            "measured_instability_bp": outcome.map_or(0, |o| o.measured_instability_bp),
            "failure_code": outcome.map_or(0, |o| o.failure_code),
        }),
    )
    .expect("component_and_lab.lua:evaluate_component_specs must evaluate cleanly");

    let mut bom = BTreeMap::new();
    if let Some(arr) = lua_out["bom_lines"].as_array() {
        for item in arr {
            let res = item["resource_id"].as_str().unwrap_or_default().to_string();
            let qty = Milli(item["qty_milli"].as_i64().unwrap_or(0));
            if !res.is_empty() && qty.raw() > 0 {
                bom.insert(res, qty);
            }
        }
    }

    ComponentSpecsV2 {
        mass_milli: lua_out["mass_milli"].as_i64().unwrap_or(10_000),
        thrust_milli: lua_out["thrust_milli"].as_i64().unwrap_or(0),
        isp_milli: lua_out["isp_milli"].as_i64().unwrap_or(0),
        power_gen_milli: lua_out["power_gen_milli"].as_i64().unwrap_or(0),
        power_draw_milli: lua_out["power_draw_milli"].as_i64().unwrap_or(0),
        heat_gen_milli: lua_out["heat_gen_milli"].as_i64().unwrap_or(0),
        heat_diss_milli: lua_out["heat_diss_milli"].as_i64().unwrap_or(0),
        armor_milli: lua_out["armor_milli"].as_i64().unwrap_or(0),
        hp_bonus_milli: lua_out["hp_bonus_milli"].as_i64().unwrap_or(0),
        struct_cap_bonus_milli: lua_out["struct_cap_bonus_milli"].as_i64().unwrap_or(0),
        firepower_milli: lua_out["firepower_milli"].as_i64().unwrap_or(0),
        penetration_milli: lua_out["penetration_milli"].as_i64().unwrap_or(0),
        screen_bonus_bp: lua_out["screen_bonus_bp"].as_u64().unwrap_or(0) as u32,
        accuracy_bonus_bp: lua_out["accuracy_bonus_bp"].as_i64().unwrap_or(0) as i32,
        crew_reduction_bp: lua_out["crew_reduction_bp"].as_u64().unwrap_or(0) as u32,
        fuel_cap_milli: lua_out["fuel_cap_milli"].as_i64().unwrap_or(0),
        cargo_cap_milli: lua_out["cargo_cap_milli"].as_i64().unwrap_or(0),
        mining_yield_bp: lua_out["mining_yield_bp"].as_u64().unwrap_or(0) as u32,
        colony_speed_bp: lua_out["colony_speed_bp"].as_u64().unwrap_or(0) as u32,
        reliability_bp: lua_out["reliability_bp"].as_u64().unwrap_or(8_800) as u32,
        innovation_score_bp: lua_out["innovation_score_bp"].as_u64().unwrap_or(10_000) as u32,
        unit_labor_hours: lua_out["unit_labor_hours"].as_u64().unwrap_or(12) as u32,
        unit_bom: bom,
        kinetic_resist_bp: lua_out["kinetic_resist_bp"].as_u64().unwrap_or(0) as u32,
        thermal_resist_bp: lua_out["thermal_resist_bp"].as_u64().unwrap_or(0) as u32,
        evasion_bp: lua_out["evasion_bp"].as_i64().unwrap_or(0) as i32,
        ew_power_bp: lua_out["ew_power_bp"].as_u64().unwrap_or(0) as u32,
        ew_resist_bp: lua_out["ew_resist_bp"].as_i64().unwrap_or(0) as i32,
        damage_control_bp: lua_out["damage_control_bp"].as_u64().unwrap_or(0) as u32,
        fleet_cmd_bp: lua_out["fleet_cmd_bp"].as_u64().unwrap_or(0) as u32,
        supply_save_bp: lua_out["supply_save_bp"].as_u64().unwrap_or(0) as u32,
        burst_capacity_bp: lua_out["burst_capacity_bp"].as_u64().unwrap_or(0) as u32,
        pd_intercept_milli: lua_out["pd_intercept_milli"].as_i64().unwrap_or(0),
    }
}

/// Compute the objective physical Figure-of-Merit (`FoM`, in `bp` where `10_000 = 1.00x` Mk.0 baseline,
/// asymptotically bounded to `8_500..=13_450 bp`) via `component_and_lab.lua`.
pub fn compute_component_physical_fom_bp_with_data(
    data: &std::sync::Arc<CompiledV2Data>,
    specs: &ComponentSpecsV2,
    category: ComponentCategory,
) -> i64 {
    let lua_out = policy_host::eval_data_lua_policy(
        data,
        "science/component_and_lab.lua",
        "compute_component_physical_fom_bp",
        &serde_json::json!({
            "category": category_slug(category),
            "mass_milli": specs.mass_milli,
            "isp_milli": specs.isp_milli,
            "thrust_milli": specs.thrust_milli,
            "struct_cap_bonus_milli": specs.struct_cap_bonus_milli,
            "hp_bonus_milli": specs.hp_bonus_milli,
            "armor_milli": specs.armor_milli,
            "kinetic_resist_bp": specs.kinetic_resist_bp,
            "thermal_resist_bp": specs.thermal_resist_bp,
            "power_gen_milli": specs.power_gen_milli,
            "heat_gen_milli": specs.heat_gen_milli,
            "heat_diss_milli": specs.heat_diss_milli,
            "burst_capacity_bp": specs.burst_capacity_bp,
            "firepower_milli": specs.firepower_milli,
            "penetration_milli": specs.penetration_milli,
            "pd_intercept_milli": specs.pd_intercept_milli,
            "accuracy_bonus_bp": specs.accuracy_bonus_bp,
            "crew_reduction_bp": specs.crew_reduction_bp,
            "ew_power_bp": specs.ew_power_bp,
            "ew_resist_bp": specs.ew_resist_bp,
            "colony_speed_bp": specs.colony_speed_bp,
            "supply_save_bp": specs.supply_save_bp,
            "damage_control_bp": specs.damage_control_bp,
            "fleet_cmd_bp": specs.fleet_cmd_bp,
            "cargo_cap_milli": specs.cargo_cap_milli,
            "reliability_bp": specs.reliability_bp,
        }),
    )
    .expect("component_and_lab.lua:compute_component_physical_fom_bp must evaluate cleanly");
    lua_out["fom_bp"].as_i64().unwrap_or(10_000)
}

pub fn compute_component_physical_fom_bp(
    specs: &ComponentSpecsV2,
    category: ComponentCategory,
) -> i64 {
    let base = CompiledV2Data::official_base();
    compute_component_physical_fom_bp_with_data(&base, specs, category)
}

/// Pure-Rust preview helper for UI Component Workbench (`POST /api/v2/component.preview`).
/// Strictly ZERO hidden-truth reads (`SeatView`/preview zero-leakage invariant)!
pub fn preview_component_design_with_bundle(
    data: &std::sync::Arc<CompiledV2Data>,
    luts: Option<&BakedLutBank>,
    corp: Option<&CorpState>,
    category: ComponentCategory,
    subtype: &str,
    material_family: MaterialFamily,
    process_id: &str,
    intensity_bp: u16,
    tuning_bp: u16,
) -> ComponentPreviewResponse {
    let fallback = std::cell::LazyCell::new(|| init_corp_science_with_data("preview_default", data));
    let science = corp.map(|c| &c.science).unwrap_or_else(|| &*fallback);
    let empty_tags = BTreeSet::new();
    let tags = corp.map(|c| &c.unlocked_tags).unwrap_or(&empty_tags);
    let law_dom = category.governing_law();
    let cosmic_dom = cosmic_domain_for_category(category);
    let law = science
        .physics_laws
        .get(&law_dom)
        .unwrap_or_else(|| &fallback.physics_laws[&law_dom]);
    let mat = science
        .materials
        .get(&material_family)
        .unwrap_or_else(|| &fallback.materials[&material_family]);

    let predicted_specs = evaluate_component_specs_with_outcome_and_bundle(
        data,
        luts,
        science,
        category,
        subtype,
        material_family,
        process_id,
        intensity_bp,
        tuning_bp,
        None,
    );
    let cert_radius = data.i64_at(
        "/physics/subtypes_and_fitting/fees_and_gates/certification_neighborhood_radius_bp",
        CERTIFICATION_NEIGHBORHOOD_RADIUS_BP,
    );
    let fit_cfg = FittingConfig::from_bundle(data, luts);
    let (pred_y, unc_bp, p_fail, is_extrap, has_cov) =
        if let Some(ds) = science.domain_states.get(cosmic_dom) {
            let cov = ds.pool.has_ok_neighborhood_coverage(
                intensity_bp as i64,
                tuning_bp as i64,
                cert_radius,
            );
            if ds.fitted.n_ok_observations > 0 {
                let p = ds.fitted.predict_point_with_cfg(
                    &ds.pool,
                    intensity_bp as i64,
                    tuning_bp as i64,
                    10_000,
                    material_family.index() as u8,
                    0,
                    0,
                    &fit_cfg,
                );
                (
                    p.y_bp,
                    p.uncertainty_bp.clamp(50, fit_cfg.max_uncertainty_bp) as u32,
                    p.p_fail_est_bp,
                    p.is_extrapolation,
                    cov,
                )
            } else {
                (
                    compute_law_yield_bp_with_data(data, law, intensity_bp, tuning_bp),
                    law_uncertainty_band_bp_with_data(data, law),
                    fit_cfg.failure_prior_f_bp,
                    true,
                    cov,
                )
            }
        } else {
            (
                compute_law_yield_bp_with_data(data, law, intensity_bp, tuning_bp),
                law_uncertainty_band_bp_with_data(data, law),
                fit_cfg.failure_prior_f_bp,
                true,
                false,
            )
        };
    ComponentPreviewResponse {
        category,
        subtype: subtype.to_string(),
        governing_law: law_dom,
        cosmic_domain_id: cosmic_dom.to_string(),
        material_family,
        process_id: process_id.to_string(),
        process_unlocked: is_process_unlocked_with_data(data, science, tags, process_id),
        predicted_yield_bp: pred_y,
        uncertainty_band_bp: unc_bp,
        estimated_sweet_spot_bp: estimated_domain_sweet_spot_bp_with_bundle(
            data,
            luts,
            science,
            cosmic_dom,
            material_family,
        ),
        estimated_safe_intensity_bp: estimated_safe_intensity_bp_with_data(data, mat, process_id),
        p_fail_est_bp: p_fail,
        is_extrapolation: is_extrap,
        has_cert_coverage: has_cov,
        predicted_specs,
    }
}

pub fn preview_component_design(
    corp: Option<&CorpState>,
    category: ComponentCategory,
    subtype: &str,
    material_family: MaterialFamily,
    process_id: &str,
    intensity_bp: u16,
    tuning_bp: u16,
) -> ComponentPreviewResponse {
    let base = CompiledV2Data::official_base();
    let luts = policy_host::official_base_luts();
    preview_component_design_with_bundle(
        &base,
        Some(&luts),
        corp,
        category,
        subtype,
        material_family,
        process_id,
        intensity_bp,
        tuning_bp,
    )
}

/// Configure monthly Basic Science & Materials Science funding and 4-way domain weight allocations.
pub fn configure_science_budgets(
    world: &mut WorldV2,
    corp_id: &str,
    basic_monthly_budget: Milli,
    materials_monthly_budget: Milli,
    physics_weights_bp: [u16; 4],
    materials_weights_bp: [u16; 4],
) -> Result<String, CoreError> {
    if basic_monthly_budget.raw() < 0 || materials_monthly_budget.raw() < 0 {
        return Err(CoreError::InvalidAction("基础科学与材料科学月经费不能为负".into()));
    }
    let max_budget_cr = world.data().i64_at(
        "/physics/subtypes_and_fitting/fees_and_gates/max_science_budget_cr",
        5_000,
    );
    if basic_monthly_budget > Milli::from_int(max_budget_cr)
        || materials_monthly_budget > Milli::from_int(max_budget_cr)
    {
        return Err(CoreError::InvalidAction(format!(
            "单项科学月经费上限为 {max_budget_cr} 贸易额"
        )));
    }

    let normalize_4 = |w: [u16; 4]| -> [u16; 4] {
        let sum: u32 = w.iter().map(|&v| v as u32).sum();
        if sum == 0 {
            return [2_500, 2_500, 2_500, 2_500];
        }
        let mut out = [0u16; 4];
        let mut acc = 0u16;
        for i in 0..3 {
            let v = (((w[i] as u64) * 10_000) / (sum as u64)) as u16;
            out[i] = v;
            acc = acc.saturating_add(v);
        }
        out[3] = 10_000u16.saturating_sub(acc);
        out
    };

    let pw = normalize_4(physics_weights_bp);
    let mw = normalize_4(materials_weights_bp);

    let data = world.data_arc();
    let corp = world
        .corps
        .get_mut(corp_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到公司: {corp_id}")))?;
    if corp.science.physics_laws.is_empty() {
        corp.science = init_corp_science_with_data(&world.rng_secret, &data);
    }

    corp.science.basic_monthly_budget = basic_monthly_budget;
    corp.science.materials_monthly_budget = materials_monthly_budget;
    for dom in PhysicsDomain::ALL {
        if let Some(law) = corp.science.physics_laws.get_mut(&dom) {
            law.allocated_weight_bp = pw[dom.index()];
        }
    }
    for fam in MaterialFamily::ALL {
        if let Some(mat) = corp.science.materials.get_mut(&fam) {
            mat.allocated_weight_bp = mw[fam.index()];
        }
    }
    corp.tutorial.science_configured = true;

    Ok(format!(
        "科学预算已更新：基础科学 {}/月 · 材料科学 {}/月（将在每月 1 日拟合定律本构曲线）",
        fmt_milli(basic_monthly_budget),
        fmt_milli(materials_monthly_budget)
    ))
}

/// Draft a new Subsystem Component Prototype (`Draft` stage) using current theoretical predictions.
pub fn design_component_prototype(
    world: &mut WorldV2,
    corp_id: &str,
    name: String,
    category: ComponentCategory,
    subtype: String,
    material_family: MaterialFamily,
    process_id: String,
    intensity_bp: u16,
    tuning_bp: u16,
) -> Result<String, CoreError> {
    let clean_name = name.trim();
    if clean_name.is_empty() {
        return Err(CoreError::InvalidAction("部件原型名称不能为空".into()));
    }
    let inten = intensity_bp.clamp(2_000, 10_000);
    let tune = tuning_bp.min(10_000);
    let cid = world.ids.alloc("comp");
    let now_day = world.clock.day;
    let rng_secret = world.rng_secret.clone();
    let data = world.data_arc();
    let luts = world
        .runtime_luts
        .as_ref()
        .cloned()
        .expect("bound science LUTs");

    let corp = world
        .corps
        .get_mut(corp_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到公司: {corp_id}")))?;
    if corp.science.physics_laws.is_empty() {
        corp.science = init_corp_science_with_data(&rng_secret, &data);
    }
    if !is_process_unlocked_with_data(&data, &corp.science, &corp.unlocked_tags, &process_id) {
        return Err(CoreError::InvalidAction(format!(
            "制造工艺 `{process_id}` 尚未完成材料科学表征解锁（请先提高对应材料系表征度至 ≥50%）"
        )));
    }

    let mut predicted = evaluate_component_specs_with_outcome_and_bundle(
        &data,
        Some(&luts),
        &corp.science,
        category,
        &subtype,
        material_family,
        &process_id,
        inten,
        tune,
        None,
    );
    let (target_lo, target_hi, init_lo, init_hi, teething_sub) =
        duane_bounds_from_data(&data, inten);
    let target_mature_rel_bp = predicted.reliability_bp.clamp(target_lo, target_hi);
    let initial_teething_rel_bp = predicted
        .reliability_bp
        .saturating_sub(teething_sub)
        .clamp(init_lo, init_hi)
        .min(target_mature_rel_bp);
    let matured = {
        let tel = corp
            .science
            .reliability_telemetry
            .entry(cid.clone())
            .or_default();
        tel.initial_teething_rel_bp = initial_teething_rel_bp;
        tel.target_mature_rel_bp = target_mature_rel_bp;
        let m = compute_duane_matured_reliability_bp_with_bundle(
            &data,
            &luts,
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
    predicted.reliability_bp = matured;
    let design = ComponentDesignV2 {
        id: cid.clone(),
        name: clean_name.chars().take(36).collect(),
        category,
        subtype,
        material_family,
        process_id,
        intensity_bp: inten,
        tuning_bp: tune,
        is_baseline_gen0: false,
        stage: ComponentDevStage::Draft,
        revision: 1,
        tests_run: 0,
        empirical_fit_bp: 0,
        predicted_specs: predicted,
        measured_specs: None,
        last_report: None,
        patent_id: None,
        built_units: 0,
        created_day: now_day,
    };
    corp.science.components.insert(cid.clone(), design);

    Ok(format!(
        "已立项部件原型机「{clean_name}」({cid} · Rev.1)，请送入台架试车场点火实测拟合"
    ))
}

/// Start a physical Test-Stand Firing Campaign (`BenchTesting`) for a component prototype.
/// Purchases the 50% test-article materials JIT at live market prices (ZERO warehouse hoarding required!)
/// + pays test-stand technician wages via `Ledger`.
pub fn run_component_bench_test(
    world: &mut WorldV2,
    corp_id: &str,
    design_id: &str,
) -> Result<String, CoreError> {
    let (host_polity, doctrine, stage, unit_bom, d_name, rev) = {
        let corp = world
            .corps
            .get(corp_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到公司: {corp_id}")))?;
        let d = corp
            .science
            .components
            .get(design_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到部件原型: {design_id}")))?;
        if d.is_baseline_gen0 {
            return Err(CoreError::InvalidAction("初代标准货架件无需重复台架试车".into()));
        }
        (
            corp.host_polity_id.clone(),
            corp.doctrine,
            d.stage,
            d.predicted_specs.unit_bom.clone(),
            d.name.clone(),
            d.revision,
        )
    };

    if matches!(stage, ComponentDevStage::BenchTesting { .. }) {
        return Err(CoreError::InvalidAction("该原型机正在台架试车中".into()));
    }

    let sample_bom_bp = world.data().i64_at(
        "/physics/subtypes_and_fitting/fees_and_gates/bench_sample_bom_bp",
        5_000,
    );
    let sample_min_milli = world.data().i64_at(
        "/physics/subtypes_and_fitting/fees_and_gates/bench_sample_min_milli",
        500,
    );
    let mut sample_bom = BTreeMap::new();
    for (res, &qty) in &unit_bom {
        let sample = qty.mul_bp_floor(sample_bom_bp).max(Milli(sample_min_milli));
        sample_bom.insert(res.clone(), sample);
    }
    let cash_fee = Milli::from_int(world.data().i64_at(
        "/physics/subtypes_and_fitting/fees_and_gates/bench_test_cash_cost_cr",
        55,
    ));
    let (_, est_mat_total, _) = vic3_economy::jit_quote_materials_batch(
        world,
        corp_id,
        &sample_bom,
        JitProcurementChannel::AutoCheapest,
        None,
    )?;
    let corp_bal = world.ledger.balance(&AccountId::Corp(corp_id.to_string()));
    if corp_bal < cash_fee + est_mat_total {
        return Err(CoreError::InvalidAction(format!(
            "台架试车资金不足：试车费 {} + 样机即时料款 {}，当前余额 {}",
            fmt_milli(cash_fee),
            fmt_milli(est_mat_total),
            fmt_milli(corp_bal)
        )));
    }

    // 1. JIT procure test-article materials atomically (zero hoarding)
    let (mat_paid, _, _) = vic3_economy::jit_procure_materials(
        world,
        corp_id,
        &sample_bom,
        JitProcurementChannel::AutoCheapest,
        None,
        &format!("原型试车样件 {design_id}"),
    )?;

    // 2. Pay test-stand instrumentation & technician fee via Ledger (Corp -> Households).
    world.ledger.transfer(
        AccountId::Corp(corp_id.to_string()),
        AccountId::Households(host_polity),
        cash_fee,
        format!("部件原型 {design_id} Rev.{rev} 台架试车费"),
        None,
    )?;

    let test_days = if doctrine == CorpDoctrine::SkunkWorks {
        world.data()
            .u32_at(
                "/physics/subtypes_and_fitting/fees_and_gates/bench_days_skunkworks",
                6,
            )
            .max(1)
    } else {
        world.data()
            .u32_at(
                "/physics/subtypes_and_fitting/fees_and_gates/bench_days_standard",
                8,
            )
            .max(1)
    };
    if let Some(corp) = world.corps.get_mut(corp_id) {
        corp.monthly_rd_acc += cash_fee + mat_paid;
        corp.tutorial.prototype_tested = true;
        if let Some(d) = corp.science.components.get_mut(design_id) {
            d.stage = ComponentDevStage::BenchTesting {
                days_left: test_days,
                total_days: test_days,
            };
        }
    }

    Ok(format!(
        "原型机「{d_name}」(Rev.{rev}) 已按实时料价 {} 订购样件并装上试车台（含试车费 {}），预计 {test_days} 日出实测报告",
        fmt_milli(mat_paid),
        fmt_milli(cash_fee)
    ))
}

/// Modify operating intensity, harmonic tuning, material family, or process for the next prototype revision.
pub fn iterate_component_prototype(
    world: &mut WorldV2,
    corp_id: &str,
    design_id: &str,
    intensity_bp: u16,
    tuning_bp: u16,
    material_family: Option<MaterialFamily>,
    process_id: Option<String>,
) -> Result<String, CoreError> {
    let inten = intensity_bp.clamp(2_000, 10_000);
    let tune = tuning_bp.min(10_000);
    let data = world.data_arc();
    let luts = world
        .runtime_luts
        .as_ref()
        .cloned()
        .expect("bound science LUTs");
    let corp = world
        .corps
        .get_mut(corp_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到公司: {corp_id}")))?;

    let (cat, sub, cur_mat, cur_proc, is_gen0, stage) = {
        let d = corp
            .science
            .components
            .get(design_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到部件原型: {design_id}")))?;
        (
            d.category,
            d.subtype.clone(),
            d.material_family,
            d.process_id.clone(),
            d.is_baseline_gen0,
            d.stage,
        )
    };
    if is_gen0 {
        return Err(CoreError::InvalidAction(
            "初代标准件不可直接改型，请新建自定义部件原型机".into(),
        ));
    }
    if matches!(stage, ComponentDevStage::BenchTesting { .. }) {
        return Err(CoreError::InvalidAction("台架试车进行中，请待本轮实测结束后迭代".into()));
    }

    let next_mat = material_family.unwrap_or(cur_mat);
    let next_proc = process_id.unwrap_or(cur_proc);
    if !is_process_unlocked_with_data(&data, &corp.science, &corp.unlocked_tags, &next_proc) {
        return Err(CoreError::InvalidAction(format!(
            "制造工艺 `{next_proc}` 尚未通过材料科学表征解锁"
        )));
    }

    let mut new_pred = evaluate_component_specs_with_outcome_and_bundle(
        &data,
        Some(&luts),
        &corp.science,
        cat,
        &sub,
        next_mat,
        &next_proc,
        inten,
        tune,
        None,
    );
    let (target_lo, target_hi, init_lo, init_hi, teething_sub) =
        duane_bounds_from_data(&data, inten);
    let target_mature_rel_bp = new_pred.reliability_bp.clamp(target_lo, target_hi);
    let initial_teething_rel_bp = new_pred
        .reliability_bp
        .saturating_sub(teething_sub)
        .clamp(init_lo, init_hi)
        .min(target_mature_rel_bp);
    let matured = {
        let tel = corp
            .science
            .reliability_telemetry
            .entry(design_id.to_string())
            .or_default();
        tel.bench_test_cycles /= 2;
        tel.initial_teething_rel_bp = initial_teething_rel_bp;
        tel.target_mature_rel_bp = target_mature_rel_bp;
        let m = compute_duane_matured_reliability_bp_with_bundle(
            &data,
            &luts,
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
    new_pred.reliability_bp = matured;
    let keep_bp = data.u32_at(
        "/physics/subtypes_and_fitting/fees_and_gates/iterate_lineage_keep_bp",
        7_000,
    ) as u64;
    let d = corp.science.components.get_mut(design_id).unwrap();
    d.intensity_bp = inten;
    d.tuning_bp = tune;
    d.material_family = next_mat;
    d.process_id = next_proc;
    d.revision = d.revision.saturating_add(1);
    d.empirical_fit_bp = ((d.empirical_fit_bp as u64 * keep_bp) / 10_000) as u32;
    d.predicted_specs = new_pred;
    d.stage = ComponentDevStage::Draft;

    Ok(format!(
        "部件「{}」已迭代至 Rev.{}（强度 {} bp · 调谐 {} bp），可再次上台架点火验证",
        d.name, d.revision, inten, tune
    ))
}

/// Pure-Rust daily tick advancing active component bench-test campaigns.
/// On ordinary days with zero completing bench tests, executes 0 Lua calls and 0 allocations.
/// When one or more paid bench tests complete, instantiates ONE transient isolated `TruthHost`
/// batch (`eval.lua`) to sample sanitized `ObservationOutcome`s, refits the `Q30 LDLᵀ` model,
/// and produces strictly empirical diagnostics (ZERO hidden-truth hints!).
pub fn step_science_bench_tests_day(world: &mut WorldV2) -> Vec<String> {
    let mut notes = Vec::new();
    let now_day = world.clock.day;
    let world_law_epoch = world.law_epoch;
    let corp_ids: Vec<String> = world.corps.keys().cloned().collect();

    // Pass 1: decrement timers and collect all completing bench tests across all corporations.
    let mut completed: Vec<(String, ComponentDesignV2)> = Vec::new();
    for cid in &corp_ids {
        let Some(corp) = world.corps.get_mut(cid) else {
            continue;
        };
        let done_ids: Vec<String> = corp
            .science
            .components
            .iter_mut()
            .filter_map(|(id, d)| {
                if let ComponentDevStage::BenchTesting {
                    days_left,
                    total_days,
                } = d.stage
                {
                    if days_left <= 1 {
                        Some(id.clone())
                    } else {
                        d.stage = ComponentDevStage::BenchTesting {
                            days_left: days_left - 1,
                            total_days,
                        };
                        None
                    }
                } else {
                    None
                }
            })
            .collect();
        for comp_id in done_ids {
            if let Some(snap) = corp.science.components.get(&comp_id).cloned() {
                completed.push((cid.clone(), snap));
            }
        }
    }

    if completed.is_empty() {
        return notes;
    }

    let data = world.data_arc();
    let luts = world
        .runtime_luts
        .as_ref()
        .cloned()
        .expect("bound science LUTs");
    let fit_cfg = FittingConfig::from_bundle(&data, Some(&luts));
    let cert_radius = data.i64_at(
        "/physics/subtypes_and_fitting/fees_and_gates/certification_neighborhood_radius_bp",
        CERTIFICATION_NEIGHBORHOOD_RADIUS_BP,
    );
    let cert_min_rel = data.u32_at(
        "/physics/subtypes_and_fitting/fees_and_gates/certification_min_reliability_bp",
        8_100,
    );
    let cert_min_emp = data.u32_at(
        "/physics/subtypes_and_fitting/fees_and_gates/certification_min_empirical_fit_bp",
        7_600,
    );
    let bench_obs_w = data.u32_at(
        "/physics/subtypes_and_fitting/fees_and_gates/bench_obs_weight_bp",
        10_000,
    );
    let landmark_min_y = data.i64_at(
        "/physics/subtypes_and_fitting/fees_and_gates/landmark_min_yield_bp",
        13_200,
    );
    let sample_cap = data
        .u32_at(
            "/physics/subtypes_and_fitting/fees_and_gates/legacy_sample_history_cap",
            24,
        )
        .max(4) as usize;

    // Pass 2: lazily ensure world.cosmic_truth and prepare ONE transient TruthHost batch.
    let truth = match ensure_world_cosmic_truth(world) {
        Ok(t) => t,
        Err(_) => return notes,
    };
    let rng_secret = world.rng_secret.clone();

    let mut reqs: Vec<CosmosSampleRequest> = Vec::with_capacity(completed.len());
    let mut pub_coords: Vec<(i64, i64)> = Vec::with_capacity(completed.len());
    for (cid, snapshot) in &completed {
        let cosmic_dom = cosmic_domain_for_category(snapshot.category);
        let sample_seq = {
            let corp = world.corps.get_mut(cid).unwrap();
            ensure_corp_domain_states(&mut corp.science);
            let ds = corp.science.domain_states.get_mut(cosmic_dom).unwrap();
            ds.sample_seq = ds.sample_seq.saturating_add(1);
            ds.sample_seq
        };
        let mut rng = DetRng::from_parts(
            &rng_secret,
            "v2_sci_sample",
            hash_sample_seed(cid, cosmic_dom, sample_seq),
        );
        let noise_roll_bp = rng.range_i64(-10_000, 10_000);
        let (truth_u1, truth_u2) = truth_coupling_inputs_for_eval(world, &truth, cid, cosmic_dom);
        let (pub_u1, pub_u2) = public_upstream_slice_coords(world, cid, cosmic_dom);
        pub_coords.push((pub_u1, pub_u2));
        reqs.push(CosmosSampleRequest {
            domain_id: cosmic_dom.to_string(),
            x1_bp: snapshot.intensity_bp as i64,
            x2_bp: snapshot.tuning_bp as i64,
            scale_bp: 10_000,
            material_id: material_slug(snapshot.material_family).to_string(),
            u1_bp: truth_u1,
            u2_bp: truth_u2,
            noise_roll_bp,
            noise_tier: 1,
        });
    }

    let outcomes =
        match policy_host::sample_cosmic_observations_batch_transient(&data, &truth, &reqs)
        {
        Ok(v) if v.len() == completed.len() => v,
        _ => return notes,
    };

    let mut bench_feedback: Vec<(String, ComponentCategory, String, ComponentSpecsV2, bool)> =
        Vec::new();

    for (((cid, snapshot), outcome), (pub_u1, pub_u2)) in completed
        .into_iter()
        .zip(outcomes.into_iter())
        .zip(pub_coords.into_iter())
    {
        let Some(corp) = world.corps.get_mut(&cid) else {
            continue;
        };
        ensure_corp_domain_states(&mut corp.science);
        let comp_id = snapshot.id.clone();
        let law_dom = snapshot.category.governing_law();
        let cosmic_dom = cosmic_domain_for_category(snapshot.category);
        let mat_fam = snapshot.material_family;

        // 1. Pre-observation empirical/prior forecast (ZERO hidden truth!)
        let pred_yield = {
            if let Some(ds) = corp.science.domain_states.get(cosmic_dom) {
                if ds.fitted.n_ok_observations > 0 {
                    ds.fitted
                        .predict_point_with_cfg(
                            &ds.pool,
                            snapshot.intensity_bp as i64,
                            snapshot.tuning_bp as i64,
                            10_000,
                            mat_fam.index() as u8,
                            pub_u1,
                            pub_u2,
                            &fit_cfg,
                        )
                        .y_bp
                } else {
                    corp.science
                        .physics_laws
                        .get(&law_dom)
                        .map(|l| {
                            compute_law_yield_bp_with_data(
                                &data,
                                l,
                                snapshot.intensity_bp,
                                snapshot.tuning_bp,
                            )
                        })
                        .unwrap_or(10_000)
                }
            } else {
                10_000
            }
        };
        let measured_yield = outcome.measured_y_bp;
        let est_safe = corp
            .science
            .materials
            .get(&mat_fam)
            .map(|m| estimated_safe_intensity_bp_with_data(&data, m, &snapshot.process_id))
            .unwrap_or(6_500);
        let stress_margin_bp = if outcome.failure_code != FAILURE_OK {
            (est_safe - snapshot.intensity_bp as i64).min(-400)
        } else {
            est_safe - snapshot.intensity_bp as i64
        };

        // 2. Record immutable raw empirical observation in `domain_states[cosmic_dom].pool` & refit `Q30 LDLᵀ`!
        let (has_cov_ok, fitted_hint) = {
            let ds = corp.science.domain_states.get_mut(cosmic_dom).unwrap();
            let obs = Observation {
                x1_bp: snapshot.intensity_bp as i64,
                x2_bp: snapshot.tuning_bp as i64,
                scale_bp: 10_000,
                material_idx: mat_fam.index() as u8,
                u1_bp: pub_u1,
                u2_bp: pub_u2,
                y_bp: outcome.measured_y_bp,
                heat_bp: outcome.measured_heat_bp,
                instability_bp: outcome.measured_instability_bp,
                failure_code: outcome.failure_code,
                noise_tier: outcome.noise_tier,
                weight_bp: bench_obs_w,
                source_kind: SOURCE_BENCH,
                day: now_day,
            };
            let is_lm =
                outcome.failure_code != FAILURE_OK || outcome.measured_y_bp >= landmark_min_y;
            ds.pool.insert_with_cfg(obs, is_lm, &fit_cfg);
            ds.fitted = refit_domain_model_with_cfg(&ds.pool, Some(&ds.fitted), &fit_cfg);
            ds.last_slice_x2_bp = snapshot.tuning_bp;
            ds.last_slice_material = mat_fam;
            ds.last_slice_scale_bp = 10_000;
            if outcome.failure_code != FAILURE_OK {
                ds.monthly_failures = ds.monthly_failures.saturating_add(1);
            }
            let cov = ds.pool.has_ok_neighborhood_coverage(
                snapshot.intensity_bp as i64,
                snapshot.tuning_bp as i64,
                cert_radius,
            );
            // Strictly empirical tuning advice from fitted model only (ZERO hidden truth!).
            let hint = if let Some(ref pend) = ds.fitted.pending_candidate {
                format!(
                    "拟合引擎检测到待确认高阶模态 ({:?})：建议在 (强度 {} bp · 调谐 {} bp) 追加 1 次付费探针验证",
                    pend.params.tier, pend.confirmation_target.0, pend.confirmation_target.1
                )
            } else if let Some(cl) = ds.fitted.anomaly_clusters.first() {
                format!(
                    "实测残差簇出现在 (强度 {} bp · 调谐 {} bp，峰值残差 {:+} bp)，可安排复测探针查明新模态",
                    cl.center_x1_bp, cl.center_x2_bp, cl.peak_residual_bp
                )
            } else {
                let (bx1, bx2, _) = ds.fitted.estimated_best_operating_point_with_cfg(
                    &ds.pool,
                    10_000,
                    mat_fam.index() as u8,
                    pub_u1,
                    pub_u2,
                    &fit_cfg,
                );
                let tune_delta = bx2 - snapshot.tuning_bp as i64;
                if tune_delta.abs() <= 350 && outcome.failure_code == FAILURE_OK {
                    format!(
                        "✓ 当前台架实测与经验拟合模型一致（模型等级 {:?}，有效样本 {} 点）",
                        ds.fitted.dominant.tier, ds.fitted.n_ok_observations
                    )
                } else {
                    format!(
                        "依据已观测样本拟合（{:?} · {} 点）：当前经验最稳工作点约在强度 {} bp / 调谐 {} bp",
                        ds.fitted.dominant.tier, ds.fitted.n_ok_observations, bx1, bx2
                    )
                }
            };
            (cov, hint)
        };

        // 3. Sync legacy PhysicsLawState & MaterialScienceState strictly via Lua rule!
        let cur_law_fit = corp
            .science
            .physics_laws
            .get(&law_dom)
            .map_or(3_000, |l| l.fit_precision_bp);
        let cur_mat_char = corp
            .science
            .materials
            .get(&mat_fam)
            .map_or(3_800, |m| m.characterization_bp);
        let gain_out = policy_host::eval_data_lua_policy(
            &data,
            "science/component_and_lab.lua",
            "evaluate_lab_monthly_and_royalties",
            &serde_json::json!({
                "mode": "bench_or_probe_gains",
                "event_kind": "bench",
                "is_skunkworks": corp.doctrine == CorpDoctrine::SkunkWorks,
                "law_fit_bp": cur_law_fit,
                "mat_char_bp": cur_mat_char,
                "prev_emp_fit_bp": snapshot.empirical_fit_bp,
            }),
        )
        .expect("component_and_lab.lua:bench_or_probe_gains must evaluate cleanly");

        let law_fit_gain = gain_out["law_gain_bp"].as_u64().unwrap_or(0) as u32;
        let mat_fit_gain = gain_out["mat_gain_bp"].as_u64().unwrap_or(0) as u32;
        let next_emp_fit = gain_out["next_emp_fit_bp"].as_u64().unwrap_or(10_000) as u32;

        if let Some(law) = corp.science.physics_laws.get_mut(&law_dom) {
            law.fit_precision_bp =
                gain_out["next_law_fit_bp"].as_u64().unwrap_or(u64::from(law.fit_precision_bp))
                    as u32;
            law.empirical_test_count += 1;
            law.samples.push(EmpiricalSamplePoint {
                intensity_bp: snapshot.intensity_bp,
                tuning_bp: snapshot.tuning_bp,
                measured_yield_bp: measured_yield,
                day: now_day,
            });
            if law.samples.len() > sample_cap {
                law.samples.remove(0);
            }
        }

        if let Some(mat) = corp.science.materials.get_mut(&mat_fam) {
            mat.characterization_bp = gain_out["next_mat_char_bp"]
                .as_u64()
                .unwrap_or(u64::from(mat.characterization_bp))
                as u32;
            mat.empirical_test_count += 1;
            mat.grade_unlocked = gain_out["next_mat_grade"].as_u64().unwrap_or(1) as u8;
            mat.samples.push(EmpiricalSamplePoint {
                intensity_bp: snapshot.intensity_bp,
                tuning_bp: snapshot.tuning_bp,
                measured_yield_bp: outcome.measured_heat_bp,
                day: now_day,
            });
            if mat.samples.len() > sample_cap {
                mat.samples.remove(0);
            }
        }
        sync_science_unlocked_tags_with_data(&data, corp);

        // 4. Compute measured subsystem specs strictly from TruthHost `ObservationOutcome`!
        let mut measured = evaluate_component_specs_with_outcome_and_bundle(
            &data,
            Some(&luts),
            &corp.science,
            snapshot.category,
            &snapshot.subtype,
            snapshot.material_family,
            &snapshot.process_id,
            snapshot.intensity_bp,
            snapshot.tuning_bp,
            Some(&outcome),
        );
        let measured_raw_ceiling = measured.reliability_bp;

        // Strictly empirical failure diagnostics & mandatory paid coverage gate!
        let failure_mode = if outcome.failure_code != FAILURE_OK {
            Some(format!(
                "台架点火触发物理失稳故障 [{}]：热负荷 {} bp · 失稳度 {} bp，可靠度跌至 {}.{}%，请调整工作点或更换材料",
                failure_code_label_zh(outcome.failure_code),
                outcome.measured_heat_bp,
                outcome.measured_instability_bp,
                measured.reliability_bp / 100,
                (measured.reliability_bp % 100) / 10
            ))
        } else if !has_cov_ok {
            Some(format!(
                "缺少半径 ≤{} bp 内的稳定付费实测覆盖，暂不允许认证定型（请先安排科研探针或台架复测）",
                cert_radius
            ))
        } else if measured.reliability_bp < cert_min_rel {
            Some(format!(
                "连续工况可靠度 {}.{}% 未达量产定型红线 ({}.{}%)，建议调整工作强度或升级工艺",
                measured.reliability_bp / 100,
                (measured.reliability_bp % 100) / 10,
                cert_min_rel / 100,
                (cert_min_rel % 100) / 10
            ))
        } else if next_emp_fit < cert_min_emp {
            Some(format!(
                "定律实测拟合度 {}.{}% 尚未越过定型阈值 ({}.{}%)，再完成一轮改进试车即可定型投产",
                next_emp_fit / 100,
                (next_emp_fit % 100) / 10,
                cert_min_emp / 100,
                (cert_min_emp % 100) / 10
            ))
        } else {
            None
        };

        let certified = failure_mode.is_none();
        let mut refreshed_pred = evaluate_component_specs_with_outcome_and_bundle(
            &data,
            Some(&luts),
            &corp.science,
            snapshot.category,
            &snapshot.subtype,
            snapshot.material_family,
            &snapshot.process_id,
            snapshot.intensity_bp,
            snapshot.tuning_bp,
            None,
        );

        // 5. Advance Duane / Crow-AMSAA reliability growth curve from bench-test cycles
        let (target_lo, target_hi, init_lo, init_hi, teething_sub) =
            duane_bounds_from_data(&data, snapshot.intensity_bp);
        let fallback_target = refreshed_pred.reliability_bp.clamp(target_lo, target_hi);
        let fallback_init = refreshed_pred
            .reliability_bp
            .saturating_sub(teething_sub)
            .clamp(init_lo, init_hi)
            .min(fallback_target);
        let (init_rel, target_rel, matured) = {
            let tel = corp
                .science
                .reliability_telemetry
                .entry(comp_id.clone())
                .or_insert_with(|| ComponentReliabilityTelemetry {
                    initial_teething_rel_bp: fallback_init,
                    target_mature_rel_bp: fallback_target,
                    current_matured_rel_bp: fallback_init,
                    ..ComponentReliabilityTelemetry::default()
                });
            if outcome.failure_code == FAILURE_OK && stress_margin_bp >= 0 {
                tel.target_mature_rel_bp = tel
                    .target_mature_rel_bp
                    .max(refreshed_pred.reliability_bp.clamp(target_lo, target_hi))
                    .max(measured_raw_ceiling.clamp(target_lo, target_hi));
            }
            tel.bench_test_cycles = tel
                .bench_test_cycles
                .saturating_add(if certified { 2 } else { 1 });
            let m = compute_duane_matured_reliability_bp_with_bundle(
                &data,
                &luts,
                tel.initial_teething_rel_bp,
                tel.target_mature_rel_bp,
                tel.bench_test_cycles,
                tel.sea_trial_cycles,
                tel.combat_stress_cycles,
                tel.fleet_operating_part_months,
            );
            tel.current_matured_rel_bp = m;
            (tel.initial_teething_rel_bp, tel.target_mature_rel_bp, m)
        };
        if failure_mode.is_none() || measured_raw_ceiling >= init_rel {
            if outcome.failure_code != FAILURE_OK || stress_margin_bp < 0 {
                measured.reliability_bp = matured.min(measured_raw_ceiling);
                refreshed_pred.reliability_bp =
                    matured.min(refreshed_pred.reliability_bp.min(measured_raw_ceiling));
            } else {
                let ceil = measured_raw_ceiling.max(target_rel);
                let applied = matured.min(ceil);
                measured.reliability_bp = applied;
                refreshed_pred.reliability_bp = applied;
            }
        } else {
            refreshed_pred.reliability_bp = refreshed_pred.reliability_bp.min(matured);
        }

        let report = ComponentTestReport {
            revision_tested: snapshot.revision,
            day: now_day,
            measured_yield_bp: measured_yield,
            predicted_yield_bp: pred_yield,
            model_residual_bp: measured_yield - pred_yield,
            stress_margin_bp,
            law_fit_gain_bp: law_fit_gain,
            material_fit_gain_bp: mat_fit_gain,
            tuning_hint: fitted_hint,
            failure_mode: failure_mode.clone(),
            certified,
        };

        if let Some(d) = corp.science.components.get_mut(&comp_id) {
            d.tests_run = d.tests_run.saturating_add(1);
            d.empirical_fit_bp = next_emp_fit;
            d.predicted_specs = refreshed_pred;
            d.measured_specs = Some(measured.clone());
            d.last_report = Some(report);
            d.stage = if certified {
                ComponentDevStage::Certified
            } else {
                ComponentDevStage::NeedsIteration
            };
        }
        // Freeze immutable CertifiedComponentSnapshotV2 archive keyed by "{comp_id}@r{rev}" with `(spec_revision, law_epoch)`!
        if certified {
            let rev_key = format!("{}@r{}", snapshot.id, snapshot.revision);
            corp.science.certified_snapshots.insert(
                rev_key.clone(),
                CertifiedComponentSnapshotV2 {
                    revision_key: rev_key,
                    component_id: snapshot.id.clone(),
                    name: snapshot.name.clone(),
                    category: snapshot.category,
                    subtype: snapshot.subtype.clone(),
                    material_family: snapshot.material_family,
                    process_id: snapshot.process_id.clone(),
                    revision: snapshot.revision,
                    intensity_bp: snapshot.intensity_bp,
                    tuning_bp: snapshot.tuning_bp,
                    certified_day: now_day,
                    specs: measured.clone(),
                    spec_revision: snapshot.revision as u32,
                    law_epoch: world_law_epoch,
                },
            );
        }

        bench_feedback.push((
            cid.clone(),
            snapshot.category,
            snapshot.subtype.clone(),
            measured.clone(),
            certified,
        ));

        if certified {
            notes.push(format!(
                "原型机定型成功！「{}」(Rev.{}) 台架试车达标（创新指数 {}.{:02}x · 可靠度 {}.{}%），可批量投产、装舰与申请专利！",
                snapshot.name,
                snapshot.revision,
                measured.innovation_score_bp / 10_000,
                (measured.innovation_score_bp % 10_000) / 100,
                measured.reliability_bp / 100,
                (measured.reliability_bp % 100) / 10
            ));
        } else if let Some(err) = failure_mode {
            notes.push(format!(
                "台架试车反馈「{}」(Rev.{}): {}（定律拟合 +{} bp）",
                snapshot.name, snapshot.revision, err, law_fit_gain
            ));
        }
    }

    for (cid, category, subtype, measured, certified) in bench_feedback {
        notes.extend(
            crate::v2::patent_ecosystem::on_component_bench_test_measured(
                world, &cid, category, &subtype, &measured, certified,
            ),
        );
    }

    notes
}

/// Record field sea-trial qualification cycles, combat stress telemetry, and active fleet
/// operating part-months against a component's Duane reliability growth curve, reading all
/// Duane weights & bounds from `data.maintenance_and_reliability.duane_reliability` and
/// evaluating `luts.eval_1d("duane_maturity_progress_1d", e)` (0 Lua VM calls!).
pub fn record_component_operating_telemetry_with_bundle(
    science: &mut CorpScienceBook,
    data: &CompiledV2Data,
    luts: &BakedLutBank,
    component_id: &str,
    add_sea_trials: u32,
    add_combat_cycles: u32,
    add_service_part_months: u64,
) -> Option<u32> {
    if !science.components.contains_key(component_id) {
        return None;
    }
    let duane_cfg = &data.maintenance_and_reliability.duane_reliability;
    if !science.reliability_telemetry.contains_key(component_id) {
        let comp = &science.components[component_id];
        let cur_rel = comp
            .measured_specs
            .as_ref()
            .unwrap_or(&comp.predicted_specs)
            .reliability_bp;
        let tel_seed = if comp.is_baseline_gen0 {
            let gen0_months = data
                .i64_at(
                    "/physics/subtypes_and_fitting/fees_and_gates/gen0_init_operating_part_months",
                    400,
                )
                .max(0) as u64;
            ComponentReliabilityTelemetry {
                initial_teething_rel_bp: cur_rel,
                target_mature_rel_bp: cur_rel,
                current_matured_rel_bp: cur_rel,
                bench_test_cycles: comp.tests_run as u32,
                sea_trial_cycles: 0,
                combat_stress_cycles: 0,
                fleet_operating_part_months: gen0_months,
            }
        } else {
            let data_arc = data_arc_from_ref(data);
            let theo = evaluate_component_specs_with_outcome_and_bundle(
                &data_arc,
                Some(luts),
                science,
                comp.category,
                &comp.subtype,
                comp.material_family,
                &comp.process_id,
                comp.intensity_bp,
                comp.tuning_bp,
                None,
            );
            let (target_lo, target_hi, _, _, _) = duane_bounds_from_data(data, comp.intensity_bp);
            let target = theo
                .reliability_bp
                .clamp(target_lo, target_hi)
                .max(cur_rel.clamp(target_lo, target_hi));
            let init_lo_bound = duane_cfg.min_init_bp.min(duane_cfg.max_rel_bp);
            let init = cur_rel
                .clamp(init_lo_bound, duane_cfg.max_rel_bp)
                .min(target);
            ComponentReliabilityTelemetry {
                initial_teething_rel_bp: init,
                target_mature_rel_bp: target,
                current_matured_rel_bp: cur_rel,
                bench_test_cycles: comp.tests_run as u32,
                sea_trial_cycles: 0,
                combat_stress_cycles: 0,
                fleet_operating_part_months: 0,
            }
        };
        science
            .reliability_telemetry
            .insert(component_id.to_string(), tel_seed);
    }

    let matured = {
        let tel = science
            .reliability_telemetry
            .get_mut(component_id)
            .expect("telemetry initialized above");
        tel.sea_trial_cycles = tel.sea_trial_cycles.saturating_add(add_sea_trials);
        tel.combat_stress_cycles = tel.combat_stress_cycles.saturating_add(add_combat_cycles);
        tel.fleet_operating_part_months = tel
            .fleet_operating_part_months
            .saturating_add(add_service_part_months);
        let init = tel
            .initial_teething_rel_bp
            .clamp(duane_cfg.min_init_bp, duane_cfg.max_rel_bp) as i128;
        let target = tel
            .target_mature_rel_bp
            .max(tel.initial_teething_rel_bp)
            .clamp(duane_cfg.min_target_bp, duane_cfg.max_rel_bp) as i128;
        let m = if target <= init {
            init as u32
        } else {
            let e: u128 = (tel.bench_test_cycles as u128) * (duane_cfg.bench_cycle_weight as u128)
                + (tel.sea_trial_cycles as u128) * (duane_cfg.sea_trial_cycle_weight as u128)
                + (tel.combat_stress_cycles as u128) * (duane_cfg.combat_cycle_weight as u128)
                + (tel.fleet_operating_part_months.min(duane_cfg.max_service_part_months) as u128)
                    * (duane_cfg.service_part_month_weight as u128);
            let e_clamped = e.min(360) as i64;
            let maturity_bp = luts
                .eval_1d("duane_maturity_progress_1d", e_clamped)
                .map(|v| v as i128)
                .unwrap_or_else(|| {
                    ((((e * 100).isqrt() as i128) * (duane_cfg.maturity_isqrt_scale as i128))
                        / (duane_cfg.maturity_isqrt_div.max(1) as i128))
                        .clamp(0, 10_000)
                });
            (init + ((target - init) * maturity_bp) / 10_000) as u32
        };
        tel.current_matured_rel_bp = m;
        m
    };

    let (out_rel, rev_key) = {
        let comp = science
            .components
            .get_mut(component_id)
            .expect("component verified above");
        comp.predicted_specs.reliability_bp = comp.predicted_specs.reliability_bp.max(matured);
        if let Some(ref mut ms) = comp.measured_specs {
            ms.reliability_bp = ms.reliability_bp.max(matured);
        }
        let rel = comp
            .measured_specs
            .as_ref()
            .unwrap_or(&comp.predicted_specs)
            .reliability_bp;
        (rel, format!("{}@r{}", comp.id, comp.revision))
    };
    if let Some(snap) = science.certified_snapshots.get_mut(&rev_key) {
        snap.specs.reliability_bp = snap.specs.reliability_bp.max(matured);
    }
    Some(out_rel)
}

/// Record field sea-trial qualification cycles, combat stress telemetry, and active fleet
/// operating part-months against a component's Duane reliability growth curve
/// (delegating to `CompiledV2Data::official_base_static()` + `official_base_luts()`).
pub fn record_component_operating_telemetry(
    science: &mut CorpScienceBook,
    component_id: &str,
    add_sea_trials: u32,
    add_combat_cycles: u32,
    add_service_part_months: u64,
) -> Option<u32> {
    let data = CompiledV2Data::official_base_static();
    let luts = policy_host::official_base_luts();
    record_component_operating_telemetry_with_bundle(
        science,
        data,
        &luts,
        component_id,
        add_sea_trials,
        add_combat_cycles,
        add_service_part_months,
    )
}

fn material_grade_for_bp_with_data(data: &CompiledV2Data, bp: u32) -> u8 {
    let g4 = data.u32_at(
        "/physics/subtypes_and_fitting/material_grades/grade4_bp",
        8_800,
    );
    let g3 = data.u32_at(
        "/physics/subtypes_and_fitting/material_grades/grade3_bp",
        7_000,
    );
    let g2 = data.u32_at(
        "/physics/subtypes_and_fitting/material_grades/grade2_bp",
        5_000,
    );
    if bp >= g4 {
        4
    } else if bp >= g3 {
        3
    } else if bp >= g2 {
        2
    } else {
        1
    }
}

/// Synchronize backward-compatible `unlocked_tags` whenever science laws/materials/components advance.
pub fn sync_science_unlocked_tags_with_data(data: &CompiledV2Data, corp: &mut CorpState) {
    if let Some(procs) = data
        .section("/physics/subtypes_and_fitting/processes")
        .and_then(serde_json::Value::as_object)
    {
        for (proc_id, proc_val) in procs {
            if proc_val["always_unlocked"].as_bool() == Some(true) {
                continue;
            }
            let req_bp = proc_val["unlock_char_bp"].as_u64().unwrap_or(5_000) as u32;
            let unlocked = proc_val["unlock_materials"]
                .as_array()
                .is_some_and(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().and_then(material_from_slug))
                        .any(|fam| {
                            corp.science
                                .materials
                                .get(&fam)
                                .is_some_and(|m| m.characterization_bp >= req_bp)
                        })
                });
            if unlocked {
                corp.unlocked_tags.insert(proc_id.clone());
            }
        }
    }

    let thr_t3 = data.u32_at(
        "/physics/subtypes_and_fitting/material_grades/thruster_t3_law_bp",
        5_800,
    );
    let arm_t3 = data.u32_at(
        "/physics/subtypes_and_fitting/material_grades/armor_t3_mat_bp",
        5_800,
    );
    let auto_t3 = data.u32_at(
        "/physics/subtypes_and_fitting/material_grades/automation_t3_law_bp",
        5_800,
    );
    if corp
        .science
        .physics_laws
        .get(&PhysicsDomain::Magnetoplasma)
        .is_some_and(|l| l.fit_precision_bp >= thr_t3)
    {
        corp.unlocked_tags.insert("thruster_t3".into());
    }
    if corp
        .science
        .materials
        .get(&MaterialFamily::MetamaterialArmor)
        .is_some_and(|m| m.characterization_bp >= arm_t3)
    {
        corp.unlocked_tags.insert("armor_t3".into());
    }
    if corp
        .science
        .physics_laws
        .get(&PhysicsDomain::Electrodynamics)
        .is_some_and(|l| l.fit_precision_bp >= auto_t3)
    {
        corp.unlocked_tags.insert("automation_t3".into());
    }
}

pub fn sync_science_unlocked_tags(corp: &mut CorpState) {
    sync_science_unlocked_tags_with_data(CompiledV2Data::official_base_static(), corp);
}

/// File a corporate Patent on a Certified Component, unlocked Tier-2 Process,
/// or flight-tested Ship Blueprint Platform, paying registration fee to the host Polity Patent Office.
pub fn register_patent(
    world: &mut WorldV2,
    corp_id: &str,
    target_kind: &str,
    target_id: &str,
    policy: PatentPolicy,
) -> Result<String, CoreError> {
    let data = world.data_arc();
    let min_comp_inno = data.u32_at(
        "/physics/subtypes_and_fitting/fees_and_gates/patent_min_component_innovation_bp",
        10_600,
    );
    let proc_inno = data.u32_at(
        "/physics/subtypes_and_fitting/fees_and_gates/process_patent_innovation_bp",
        12_800,
    );
    let ship_base_inno = data.u32_at(
        "/physics/subtypes_and_fitting/fees_and_gates/ship_platform_base_innovation_bp",
        11_600,
    );
    let ship_mat_div = data
        .u32_at(
            "/physics/subtypes_and_fitting/fees_and_gates/ship_platform_maturity_div",
            5,
        )
        .max(1);
    let ship_max_bonus = data.u32_at(
        "/physics/subtypes_and_fitting/fees_and_gates/ship_platform_max_maturity_bonus_bp",
        2_400,
    );

    let (host_polity, title, innovation_bp) = {
        let corp = world
            .corps
            .get(corp_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到公司: {corp_id}")))?;
        if corp
            .science
            .patents
            .values()
            .any(|p| p.target_kind == target_kind && p.target_id == target_id)
        {
            return Err(CoreError::InvalidAction("该技术标的已注册专利，无需重复申请".into()));
        }

        match target_kind {
            "component" => {
                let comp = corp
                    .science
                    .components
                    .get(target_id)
                    .ok_or_else(|| CoreError::InvalidAction(format!("找不到部件: {target_id}")))?;
                if comp.is_baseline_gen0 {
                    return Err(CoreError::InvalidAction(
                        "公有领域初代标准件不具备专利新颖性，请申请自研定型部件专利".into(),
                    ));
                }
                if comp.stage != ComponentDevStage::Certified {
                    return Err(CoreError::InvalidAction(
                        "部件须先通过台架试车完成定型 (Certified) 后方可申请专利".into(),
                    ));
                }
                let specs = comp.measured_specs.as_ref().unwrap_or(&comp.predicted_specs);
                if specs.innovation_score_bp < min_comp_inno {
                    return Err(CoreError::InvalidAction(format!(
                        "部件创新度 ({} bp) 未超行业基准 {min_comp_inno} bp，不符合专利授权门槛",
                        specs.innovation_score_bp
                    )));
                }
                (
                    corp.host_polity_id.clone(),
                    format!("{} (Rev.{})", comp.name, comp.revision),
                    specs.innovation_score_bp,
                )
            }
            "process" => {
                let proc_val = data
                    .section(&format!(
                        "/physics/subtypes_and_fitting/processes/{target_id}"
                    ))
                    .filter(|v| v["patent_eligible"].as_bool() == Some(true))
                    .ok_or_else(|| {
                        CoreError::InvalidAction(
                            "仅材料科学解锁的高阶特种制造工艺可申请工艺专利".into(),
                        )
                    })?;
                if !is_process_unlocked_with_data(&data, &corp.science, &corp.unlocked_tags, target_id)
                {
                    return Err(CoreError::InvalidAction("该特种工艺尚未完成材料表征解锁".into()));
                }
                let label = proc_val["patent_label_zh"].as_str().unwrap_or(target_id);
                (corp.host_polity_id.clone(), label.to_string(), proc_inno)
            }
            "ship_platform" => {
                let bp = corp
                    .blueprints
                    .get(target_id)
                    .ok_or_else(|| CoreError::InvalidAction(format!("找不到舰船蓝图: {target_id}")))?;
                if !bp.prototype_tested && bp.built_count == 0 {
                    return Err(CoreError::InvalidAction(
                        "整舰平台专利须至少完成首艘原型舰下水试航验证后方可申请".into(),
                    ));
                }
                let score = ship_base_inno + (bp.maturity_bp / ship_mat_div).min(ship_max_bonus);
                (
                    corp.host_polity_id.clone(),
                    format!("{} 整舰总体平台", bp.name),
                    score,
                )
            }
            _ => {
                return Err(CoreError::InvalidAction(format!(
                    "不支持的专利标的类型: {target_kind}"
                )))
            }
        }
    };

    let fee = Milli::from_int(data.i64_at(
        "/physics/subtypes_and_fitting/fees_and_gates/patent_filing_fee_cr",
        120,
    ));
    world.ledger.transfer(
        AccountId::Corp(corp_id.to_string()),
        AccountId::Polity(host_polity.clone()),
        fee,
        format!("帝国专利局技术专利审查登记费 ({title})"),
        None,
    )?;
    if let Some(p) = world.polities.get_mut(&host_polity) {
        p.last_monthly_tax_revenue += fee;
    }

    let pat_id = world.ids.alloc("pat");
    let now_day = world.clock.day;

    let corp = world.corps.get_mut(corp_id).unwrap();
    let est_roy_doc =
        estimate_patent_monthly_royalty_with_data(&data, innovation_bp, policy, corp.doctrine);
    corp.monthly_rd_acc += fee;
    corp.tutorial.patent_or_concession_done = true;

    if target_kind == "component" {
        if let Some(c) = corp.science.components.get_mut(target_id) {
            c.patent_id = Some(pat_id.clone());
        }
    } else if target_kind == "ship_platform" {
        if let Some(b) = corp.blueprints.get_mut(target_id) {
            b.patent_id = Some(pat_id.clone());
        }
    }

    corp.science.patents.insert(
        pat_id.clone(),
        PatentRecordV2 {
            id: pat_id.clone(),
            target_kind: target_kind.to_string(),
            target_id: target_id.to_string(),
            title: title.clone(),
            innovation_score_bp: innovation_bp,
            policy,
            monthly_royalty_est: est_roy_doc,
            total_royalties_earned: Milli::ZERO,
            months_licensed: 0,
            filed_day: now_day,
        },
    );

    Ok(format!(
        "帝国专利授权证 ({pat_id})：「{title}」已获批（策略：{:?}，预计月版税 {}）",
        policy,
        fmt_milli(est_roy_doc)
    ))
}

pub fn set_patent_policy(
    world: &mut WorldV2,
    corp_id: &str,
    patent_id: &str,
    policy: PatentPolicy,
) -> Result<String, CoreError> {
    let data = world.data_arc();
    let corp = world
        .corps
        .get_mut(corp_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到公司: {corp_id}")))?;
    let doctrine = corp.doctrine;
    let pat = corp
        .science
        .patents
        .get_mut(patent_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到专利: {patent_id}")))?;
    pat.policy = policy;
    pat.monthly_royalty_est = estimate_patent_monthly_royalty_with_data(
        &data,
        pat.innovation_score_bp,
        policy,
        doctrine,
    );
    Ok(format!(
        "专利「{}」授权策略切换为 {:?}（预计月版税 {}）",
        pat.title,
        policy,
        fmt_milli(pat.monthly_royalty_est)
    ))
}

pub fn estimate_patent_monthly_royalty_with_data(
    data: &std::sync::Arc<CompiledV2Data>,
    innovation_score_bp: u32,
    policy: PatentPolicy,
    doctrine: CorpDoctrine,
) -> Milli {
    let lua_out = policy_host::eval_data_lua_policy(
        data,
        "science/component_and_lab.lua",
        "evaluate_lab_monthly_and_royalties",
        &serde_json::json!({
            "mode": "estimate_royalty",
            "is_open_license": policy != PatentPolicy::ProprietaryMonopoly,
            "innovation_score_bp": innovation_score_bp,
            "is_patent_syndicate": doctrine == CorpDoctrine::PatentSyndicate,
            "trade_pacts": 0,
        }),
    )
    .expect("component_and_lab.lua:estimate_royalty must evaluate cleanly");
    Milli(lua_out["base_royalty_milli"].as_i64().unwrap_or(0))
}

pub fn estimate_patent_monthly_royalty(
    innovation_score_bp: u32,
    policy: PatentPolicy,
    doctrine: CorpDoctrine,
) -> Milli {
    let base = CompiledV2Data::official_base();
    estimate_patent_monthly_royalty_with_data(&base, innovation_score_bp, policy, doctrine)
}

/// Feed whole-ship prototype Stage-4 Sea-Trial coupling residuals back into governing Physics Laws!
/// Deduplicates by `(hull_class, sorted_certified_component_revs)` and NEVER touches `true_sweet_spot_bp`!
pub fn record_whole_ship_sea_trial_feedback(
    corp: &mut CorpState,
    bp: &crate::v2::types::BlueprintV2,
    day: u64,
) -> u32 {
    let base = CompiledV2Data::official_base();
    let sample_cap = base
        .u32_at(
            "/physics/subtypes_and_fitting/fees_and_gates/legacy_sample_history_cap",
            24,
        )
        .max(4) as usize;
    let mut rev_parts: Vec<String> = Vec::new();
    let mut domain_obs: BTreeMap<PhysicsDomain, (u16, u16)> = BTreeMap::new();
    for inst in &bp.slots {
        if let Some(comp) = corp.science.components.get(&inst.component_id) {
            rev_parts.push(format!("{}@r{}", comp.id, comp.revision));
            let dom = comp.category.governing_law();
            domain_obs.entry(dom).or_insert((comp.intensity_bp, comp.tuning_bp));
        }
    }
    rev_parts.sort();
    let sig = format!("{:?}|{}", bp.hull_class, rev_parts.join(","));
    if !corp.science.sea_trialed_signatures.insert(sig) {
        return 0;
    }

    let mut total_gain = 0u32;
    for dom in PhysicsDomain::ALL {
        let Some(&(obs_inten, obs_tune)) = domain_obs.get(&dom) else {
            continue;
        };
        if let Some(law) = corp.science.physics_laws.get_mut(&dom) {
            let gain_out = policy_host::eval_data_lua_policy(
                &base,
                "science/component_and_lab.lua",
                "evaluate_lab_monthly_and_royalties",
                &serde_json::json!({
                    "mode": "bench_or_probe_gains",
                    "event_kind": "sea_trial",
                    "law_fit_bp": law.fit_precision_bp,
                }),
            )
            .expect("component_and_lab.lua:sea_trial must evaluate cleanly");
            let gain = gain_out["law_gain_bp"].as_u64().unwrap_or(0) as u32;
            law.fit_precision_bp =
                gain_out["next_law_fit_bp"].as_u64().unwrap_or(u64::from(law.fit_precision_bp))
                    as u32;
            law.empirical_test_count += 1;
            let y = compute_law_yield_bp_with_data(&base, law, obs_inten, obs_tune);
            law.samples.push(EmpiricalSamplePoint {
                intensity_bp: obs_inten,
                tuning_bp: obs_tune,
                measured_yield_bp: y,
                day,
            });
            if law.samples.len() > sample_cap {
                law.samples.remove(0);
            }
            total_gain += gain;
        }
    }
    sync_science_unlocked_tags_with_data(&base, corp);
    total_gain
}

/// World-level whole-ship sea-trial feedback: records multi-scale (`hull_scale_bp`) `SOURCE_SEA_TRIAL`
/// landmark observations sampled from transient `TruthHost`, unlocking `M4` scale/coupling identification!
pub fn record_whole_ship_sea_trial_feedback_world(
    world: &mut WorldV2,
    corp_id: &str,
    bp: &crate::v2::types::BlueprintV2,
) -> u32 {
    let day = world.clock.day;
    let data = world.data_arc();
    let scale_bp = hull_scale_bp_with_data(&data, bp.hull_class);
    let mut rev_parts: Vec<String> = Vec::new();
    let mut domain_entries: BTreeMap<&'static str, (u16, u16, MaterialFamily)> = BTreeMap::new();
    {
        let Some(corp) = world.corps.get(corp_id) else {
            return 0;
        };
        for inst in &bp.slots {
            if let Some(comp) = corp.science.components.get(&inst.component_id) {
                rev_parts.push(format!("{}@r{}", comp.id, comp.revision));
                let dom_id = cosmic_domain_for_category(comp.category);
                domain_entries
                    .entry(dom_id)
                    .or_insert((comp.intensity_bp, comp.tuning_bp, comp.material_family));
            }
        }
        if domain_entries.is_empty() {
            // Macro-block ships without legacy slots still produce real sea-trial multi-scale data!
            domain_entries.insert("magnetic_torch_propulsion", (5_600, 5_000, MaterialFamily::Superalloy));
            domain_entries.insert("keel_gravity_materials", (5_400, 5_000, MaterialFamily::Nanocomposite));
            rev_parts.push(format!("macro_bp:{}", bp.id));
        }
    }
    rev_parts.sort();
    let sig = format!("{:?}|{}", bp.hull_class, rev_parts.join(","));
    {
        let Some(corp) = world.corps.get_mut(corp_id) else {
            return 0;
        };
        if !corp.science.sea_trialed_signatures.insert(sig) {
            return 0;
        }
        ensure_corp_domain_states(&mut corp.science);
    }

    let Ok(truth) = ensure_world_cosmic_truth(world) else {
        return 0;
    };
    let rng_secret = world.rng_secret.clone();

    let mut reqs = Vec::with_capacity(domain_entries.len());
    let mut meta = Vec::with_capacity(domain_entries.len());
    for (&dom_id, &(inten, tune, mat_fam)) in &domain_entries {
        let seq = {
            let ds = world
                .corps
                .get_mut(corp_id)
                .unwrap()
                .science
                .domain_states
                .get_mut(dom_id)
                .unwrap();
            ds.sample_seq = ds.sample_seq.saturating_add(1);
            ds.sample_seq
        };
        let mut rng = DetRng::from_parts(
            &rng_secret,
            "v2_sci_sample",
            hash_sample_seed(corp_id, dom_id, seq),
        );
        let noise_roll_bp = rng.range_i64(-10_000, 10_000);
        let (truth_u1, truth_u2) = truth_coupling_inputs_for_eval(world, &truth, corp_id, dom_id);
        let (pub_u1, pub_u2) = public_upstream_slice_coords(world, corp_id, dom_id);
        reqs.push(CosmosSampleRequest {
            domain_id: dom_id.to_string(),
            x1_bp: inten as i64,
            x2_bp: tune as i64,
            scale_bp,
            material_id: material_slug(mat_fam).to_string(),
            u1_bp: truth_u1,
            u2_bp: truth_u2,
            noise_roll_bp,
            noise_tier: 0,
        });
        meta.push((dom_id, inten, tune, mat_fam, pub_u1, pub_u2));
    }

    let Ok(outcomes) =
        policy_host::sample_cosmic_observations_batch_transient(&data, &truth, &reqs)
    else {
        return 0;
    };

    let fit_cfg = fitting_cfg_for_world(world);
    let sea_w = data.u32_at(
        "/physics/subtypes_and_fitting/fees_and_gates/sea_trial_obs_weight_bp",
        12_000,
    );
    let sample_cap = data
        .u32_at(
            "/physics/subtypes_and_fitting/fees_and_gates/legacy_sample_history_cap",
            24,
        )
        .max(4) as usize;

    let mut total_gain = 0u32;
    if let Some(corp) = world.corps.get_mut(corp_id) {
        for ((dom_id, inten, tune, mat_fam, pub_u1, pub_u2), outcome) in
            meta.into_iter().zip(outcomes.into_iter())
        {
            if let Some(ds) = corp.science.domain_states.get_mut(dom_id) {
                let obs = Observation {
                    x1_bp: inten as i64,
                    x2_bp: tune as i64,
                    scale_bp,
                    material_idx: mat_fam.index() as u8,
                    u1_bp: pub_u1,
                    u2_bp: pub_u2,
                    y_bp: outcome.measured_y_bp,
                    heat_bp: outcome.measured_heat_bp,
                    instability_bp: outcome.measured_instability_bp,
                    failure_code: outcome.failure_code,
                    noise_tier: outcome.noise_tier,
                    weight_bp: sea_w,
                    source_kind: SOURCE_SEA_TRIAL,
                    day,
                };
                ds.pool.insert_with_cfg(obs, true, &fit_cfg);
                ds.fitted = refit_domain_model_with_cfg(&ds.pool, Some(&ds.fitted), &fit_cfg);
                ds.last_slice_scale_bp = scale_bp as u32;
            }
            let pdom = physics_domain_for_cosmic_domain(dom_id);
            if let Some(law) = corp.science.physics_laws.get_mut(&pdom) {
                let gain_out = policy_host::eval_data_lua_policy(
                    &data,
                    "science/component_and_lab.lua",
                    "evaluate_lab_monthly_and_royalties",
                    &serde_json::json!({
                        "mode": "bench_or_probe_gains",
                        "event_kind": "sea_trial",
                        "law_fit_bp": law.fit_precision_bp,
                    }),
                )
                .expect("component_and_lab.lua:sea_trial must evaluate cleanly");
                let gain = gain_out["law_gain_bp"].as_u64().unwrap_or(0) as u32;
                law.fit_precision_bp = gain_out["next_law_fit_bp"]
                    .as_u64()
                    .unwrap_or(u64::from(law.fit_precision_bp))
                    as u32;
                law.empirical_test_count += 1;
                law.samples.push(EmpiricalSamplePoint {
                    intensity_bp: inten,
                    tuning_bp: tune,
                    measured_yield_bp: outcome.measured_y_bp,
                    day,
                });
                if law.samples.len() > sample_cap {
                    law.samples.remove(0);
                }
                total_gain += gain;
            }
        }
        sync_science_unlocked_tags_with_data(&data, corp);
    }
    total_gain
}

/// Authoritative handler for `SeatCommand::ScheduleScienceProbe` (single paid empirical probe).
/// Enforces atomic idempotency, real SFC cash transfer (`Corp -> Households`), transient `TruthHost`
/// sanitized sampling, 112-slot raw pool insertion, `Q30 LDLᵀ` refit, and unified frontier sync.
pub fn schedule_science_probe(
    world: &mut WorldV2,
    corp_id: &str,
    domain_id: &str,
    intensity_bp: u16,
    tuning_bp: u16,
    material_family: MaterialFamily,
    scale_bp: u32,
    idempotency_key: &str,
) -> Result<String, CoreError> {
    if cosmic_domain_index(domain_id).is_none() {
        return Err(CoreError::InvalidAction(format!(
            "未知的物理科研域: {domain_id}"
        )));
    }
    let inten = intensity_bp.clamp(1_000, 10_000);
    let tune = tuning_bp.min(10_000);
    let scale = scale_bp.clamp(2_000, 35_000);
    let clean_key = idempotency_key.trim();

    let (host_polity, sample_seq) = {
        let corp = world
            .corps
            .get_mut(corp_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到公司: {corp_id}")))?;
        ensure_corp_domain_states(&mut corp.science);
        if !clean_key.is_empty() && corp.science.probe_idempotency_keys.contains(clean_key) {
            return Err(CoreError::InvalidAction(format!(
                "科研探针幂等键 `{clean_key}` 已执行，已拦截重复扣费"
            )));
        }
        let ds = corp.science.domain_states.get_mut(domain_id).unwrap();
        let next_seq = ds.sample_seq.saturating_add(1);
        (corp.host_polity_id.clone(), next_seq)
    };

    let cost = Milli::from_int(world.data().i64_at(
        "/physics/subtypes_and_fitting/fees_and_gates/science_probe_cash_cost_cr",
        SCIENCE_PROBE_CASH_COST_TRADE,
    ));
    let corp_acc = AccountId::Corp(corp_id.to_string());
    let bal = world.ledger.balance(&corp_acc);
    if bal < cost {
        return Err(CoreError::InvalidAction(format!(
            "科研探针实验经费不足：需 {} Cr，当前余额 {} Cr",
            fmt_milli(cost),
            fmt_milli(bal)
        )));
    }

    let truth = ensure_world_cosmic_truth(world)?;
    let data = world.data();
    let (truth_u1, truth_u2) = truth_coupling_inputs_for_eval(world, &truth, corp_id, domain_id);
    let (pub_u1, pub_u2) = public_upstream_slice_coords(world, corp_id, domain_id);
    let mut rng = DetRng::from_parts(
        &world.rng_secret,
        "v2_sci_sample",
        hash_sample_seed(corp_id, domain_id, sample_seq),
    );
    let noise_roll_bp = rng.range_i64(-10_000, 10_000);

    let req = CosmosSampleRequest {
        domain_id: domain_id.to_string(),
        x1_bp: inten as i64,
        x2_bp: tune as i64,
        scale_bp: scale as i64,
        material_id: material_slug(material_family).to_string(),
        u1_bp: truth_u1,
        u2_bp: truth_u2,
        noise_roll_bp,
        noise_tier: 1,
    };
    let outcome = policy_host::sample_cosmic_observation_transient(&data, &truth, &req)?;

    // Commit atomic ledger transfer strictly AFTER sampling succeeds (zero partial state on error).
    world.ledger.transfer(
        corp_acc,
        AccountId::Households(host_polity),
        cost,
        format!("科研实证探针 {domain_id} ({inten}/{tune}bp)"),
        None,
    )?;

    let summary = apply_science_probe_outcome(
        world,
        corp_id,
        domain_id,
        inten,
        tune,
        material_family,
        scale,
        sample_seq,
        pub_u1,
        pub_u2,
        cost,
        clean_key,
        &outcome,
    );
    Ok(summary)
}

#[allow(clippy::too_many_arguments)]
fn apply_science_probe_outcome(
    world: &mut WorldV2,
    corp_id: &str,
    domain_id: &str,
    inten: u16,
    tune: u16,
    material_family: MaterialFamily,
    scale: u32,
    sample_seq: u64,
    pub_u1: i64,
    pub_u2: i64,
    cost_paid: Milli,
    idempotency_key: &str,
    outcome: &ObservationOutcome,
) -> String {
    let now_day = world.clock.day;
    let pdom = physics_domain_for_cosmic_domain(domain_id);
    let data = world.data_arc();
    let fit_cfg = fitting_cfg_for_world(world);
    let bench_obs_w = data.u32_at(
        "/physics/subtypes_and_fitting/fees_and_gates/bench_obs_weight_bp",
        10_000,
    );
    let landmark_min_y = data.i64_at(
        "/physics/subtypes_and_fitting/fees_and_gates/landmark_min_yield_bp",
        13_200,
    );
    let landmark_min_scale = data.u32_at(
        "/physics/subtypes_and_fitting/fees_and_gates/landmark_min_scale_bp",
        18_000,
    );
    let idem_cap = data
        .u32_at(
            "/physics/subtypes_and_fitting/fees_and_gates/probe_idempotency_ring_cap",
            512,
        )
        .max(16) as usize;
    let sample_cap = data
        .u32_at(
            "/physics/subtypes_and_fitting/fees_and_gates/legacy_sample_history_cap",
            24,
        )
        .max(4) as usize;

    let (active_tier_label, n_ok) = {
        let corp = world.corps.get_mut(corp_id).unwrap();
        ensure_corp_domain_states(&mut corp.science);
        corp.monthly_rd_acc += cost_paid;
        corp.tutorial.science_configured = true;
        if !idempotency_key.is_empty() {
            if corp.science.probe_idempotency_keys.len() >= idem_cap {
                if let Some(first) = corp.science.probe_idempotency_keys.iter().next().cloned() {
                    corp.science.probe_idempotency_keys.remove(&first);
                }
            }
            corp.science
                .probe_idempotency_keys
                .insert(idempotency_key.to_string());
        }

        let (tier_str, n_ok_obs) = {
            let ds = corp.science.domain_states.get_mut(domain_id).unwrap();
            ds.sample_seq = ds.sample_seq.max(sample_seq);
            let obs = Observation {
                x1_bp: inten as i64,
                x2_bp: tune as i64,
                scale_bp: scale as i64,
                material_idx: material_family.index() as u8,
                u1_bp: pub_u1,
                u2_bp: pub_u2,
                y_bp: outcome.measured_y_bp,
                heat_bp: outcome.measured_heat_bp,
                instability_bp: outcome.measured_instability_bp,
                failure_code: outcome.failure_code,
                noise_tier: outcome.noise_tier,
                weight_bp: bench_obs_w,
                source_kind: SOURCE_BENCH,
                day: now_day,
            };
            let is_lm = outcome.failure_code != FAILURE_OK
                || scale >= landmark_min_scale
                || outcome.measured_y_bp >= landmark_min_y;
            ds.pool.insert_with_cfg(obs, is_lm, &fit_cfg);
            ds.fitted = refit_domain_model_with_cfg(&ds.pool, Some(&ds.fitted), &fit_cfg);
            ds.last_slice_x2_bp = tune;
            ds.last_slice_material = material_family;
            ds.last_slice_scale_bp = scale;
            if outcome.failure_code != FAILURE_OK {
                ds.monthly_failures = ds.monthly_failures.saturating_add(1);
            }
            (
                format!("{:?}", ds.fitted.dominant.tier),
                ds.fitted.n_ok_observations,
            )
        };

        let cur_law_fit = corp
            .science
            .physics_laws
            .get(&pdom)
            .map_or(3_000, |l| l.fit_precision_bp);
        let cur_mat_char = corp
            .science
            .materials
            .get(&material_family)
            .map_or(3_800, |m| m.characterization_bp);
        let gain_out = policy_host::eval_data_lua_policy(
            &data,
            "science/component_and_lab.lua",
            "evaluate_lab_monthly_and_royalties",
            &serde_json::json!({
                "mode": "bench_or_probe_gains",
                "event_kind": "probe",
                "law_fit_bp": cur_law_fit,
                "mat_char_bp": cur_mat_char,
            }),
        )
        .expect("component_and_lab.lua:probe_gains must evaluate cleanly");

        if let Some(law) = corp.science.physics_laws.get_mut(&pdom) {
            law.fit_precision_bp =
                gain_out["next_law_fit_bp"].as_u64().unwrap_or(u64::from(law.fit_precision_bp))
                    as u32;
            law.empirical_test_count = law.empirical_test_count.saturating_add(1);
            law.samples.push(EmpiricalSamplePoint {
                intensity_bp: inten,
                tuning_bp: tune,
                measured_yield_bp: outcome.measured_y_bp,
                day: now_day,
            });
            if law.samples.len() > sample_cap {
                law.samples.remove(0);
            }
        }
        if let Some(mat) = corp.science.materials.get_mut(&material_family) {
            mat.characterization_bp = gain_out["next_mat_char_bp"]
                .as_u64()
                .unwrap_or(u64::from(mat.characterization_bp))
                as u32;
            mat.empirical_test_count = mat.empirical_test_count.saturating_add(1);
            mat.grade_unlocked = gain_out["next_mat_grade"].as_u64().unwrap_or(1) as u8;
        }
        sync_science_unlocked_tags_with_data(&data, corp);
        (tier_str, n_ok_obs)
    };

    let _ = crate::v2::patent_ecosystem::on_science_probe_observed(
        world,
        corp_id,
        domain_id,
        outcome.measured_y_bp,
        outcome.measured_heat_bp,
        outcome.measured_instability_bp,
        outcome.failure_code,
    );

    format!(
        "科研探针完成「{}」({inten}/{tune}bp · {} · 尺度 {scale}bp)：实测产出 {} bp · 热负荷 {} bp · 失稳 {} bp · 状态 {}（拟合 {} · 有效点 {}）",
        cosmic_domain_label_zh(domain_id),
        material_family.label_zh(),
        outcome.measured_y_bp,
        outcome.measured_heat_bp,
        outcome.measured_instability_bp,
        failure_code_label_zh(outcome.failure_code),
        active_tier_label,
        n_ok,
    )
}

/// Record a noisy salvaged-wreckage physics observation (`noise_tier = 3`, weight `2_500 bp`,
/// cumulative weight capped at `15_000 bp` per `"{enemy_blueprint_tech_hash}:{domain_id}"`).
pub fn record_wreckage_science_observation(
    world: &mut WorldV2,
    corp_id: &str,
    enemy_bp_hash: &str,
    domain_id: &str,
    x1_bp: i64,
    x2_bp: i64,
    material_family: MaterialFamily,
    scale_bp: i64,
) -> bool {
    if cosmic_domain_index(domain_id).is_none() || !world.corps.contains_key(corp_id) {
        return false;
    }
    let wreck_cap = world.data().u32_at(
        "/physics/subtypes_and_fitting/fees_and_gates/wreckage_domain_weight_cap_bp",
        WRECKAGE_DOMAIN_WEIGHT_CAP_BP,
    );
    let wreck_single = world.data().u32_at(
        "/physics/subtypes_and_fitting/fees_and_gates/wreckage_single_obs_weight_bp",
        2_500,
    );
    let cap_key = format!("{enemy_bp_hash}:{domain_id}");
    let (grant_w, sample_seq) = {
        let corp = world.corps.get_mut(corp_id).unwrap();
        ensure_corp_domain_states(&mut corp.science);
        let cur = corp
            .science
            .wreckage_domain_weight_bp
            .get(&cap_key)
            .copied()
            .unwrap_or(0);
        if cur >= wreck_cap {
            return false;
        }
        let grant = wreck_single.min(wreck_cap - cur);
        corp.science
            .wreckage_domain_weight_bp
            .insert(cap_key.clone(), cur + grant);
        let ds = corp.science.domain_states.get_mut(domain_id).unwrap();
        ds.sample_seq = ds.sample_seq.saturating_add(1);
        (grant, ds.sample_seq)
    };

    let Ok(truth) = ensure_world_cosmic_truth(world) else {
        return false;
    };
    let data = world.data();
    let mut rng = DetRng::from_parts(
        &world.rng_secret,
        "v2_sci_sample",
        hash_sample_seed(corp_id, domain_id, sample_seq),
    );
    let noise_roll_bp = rng.range_i64(-10_000, 10_000);
    let req = CosmosSampleRequest {
        domain_id: domain_id.to_string(),
        x1_bp: x1_bp.clamp(1_800, 10_000),
        x2_bp: x2_bp.clamp(0, 10_000),
        scale_bp: scale_bp.clamp(2_000, 35_000),
        material_id: material_slug(material_family).to_string(),
        // Unknown enemy coupling state: conservatively pass 0 to avoid leaking enemy tech coupling.
        u1_bp: 0,
        u2_bp: 0,
        noise_roll_bp,
        noise_tier: 3,
    };
    let Ok(outcome) = policy_host::sample_cosmic_observation_transient(&data, &truth, &req) else {
        return false;
    };

    let day = world.clock.day;
    let fit_cfg = fitting_cfg_for_world(world);
    if let Some(corp) = world.corps.get_mut(corp_id) {
        if let Some(ds) = corp.science.domain_states.get_mut(domain_id) {
            let obs = Observation {
                x1_bp: req.x1_bp,
                x2_bp: req.x2_bp,
                scale_bp: req.scale_bp,
                material_idx: material_family.index() as u8,
                u1_bp: 0,
                u2_bp: 0,
                y_bp: outcome.measured_y_bp,
                heat_bp: outcome.measured_heat_bp,
                instability_bp: outcome.measured_instability_bp,
                failure_code: outcome.failure_code,
                noise_tier: 3,
                weight_bp: grant_w,
                source_kind: SOURCE_WRECKAGE,
                day,
            };
            ds.pool.insert_with_cfg(obs, false, &fit_cfg);
            ds.fitted = refit_domain_model_with_cfg(&ds.pool, Some(&ds.fitted), &fit_cfg);
        }
    }
    true
}

/// Project an explicit slice curve (`17` points `2000..=10000` step `500` + `3` recommended probes)
/// strictly from the corporation's own empirical `ObservationPool` and `FittedDomainModel` (ZERO hidden truth!).
pub fn project_cosmic_domain_slice(
    world: &WorldV2,
    corp_id: &str,
    domain_id: &str,
) -> Option<SliceCurveProjection> {
    let corp = world.corps.get(corp_id)?;
    let ds = corp.science.domain_states.get(domain_id)?;
    let fit_cfg = fitting_cfg_for_world(world);
    let (pub_u1, pub_u2) = public_upstream_slice_coords(world, corp_id, domain_id);
    let slice = SliceContext {
        x2_bp: ds.last_slice_x2_bp as i64,
        scale_bp: ds.last_slice_scale_bp.clamp(2_000, 35_000) as i64,
        material_idx: ds.last_slice_material.index() as u8,
        u1_bp: pub_u1,
        u2_bp: pub_u2,
    };
    let mut proj = ds.fitted.project_slice_curve_with_cfg(&ds.pool, slice, &fit_cfg);

    // Evaluate 3-tier UI probe recommendation scoring heuristic via `component_and_lab.lua`!
    let mut cand_coords: Vec<(i64, i64)> = Vec::new();
    let mut gx1 = fit_cfg.probe_grid_x1_start_bp;
    let step1 = fit_cfg.probe_grid_x1_step_bp.max(100);
    let step2 = fit_cfg.probe_grid_x2_step_bp.max(100);
    while gx1 <= fit_cfg.probe_grid_x1_end_bp {
        let mut gx2 = fit_cfg.probe_grid_x2_start_bp;
        while gx2 <= fit_cfg.probe_grid_x2_end_bp {
            cand_coords.push((gx1, gx2));
            gx2 += step2;
        }
        gx1 += step1;
    }
    if let Some(ref pend) = ds.fitted.pending_candidate {
        cand_coords.push(pend.confirmation_target);
    }
    for cl in &ds.fitted.anomaly_clusters {
        cand_coords.push((
            cl.center_x1_bp
                .clamp(fit_cfg.probe_grid_x1_start_bp, fit_cfg.probe_grid_x1_end_bp),
            cl.center_x2_bp.clamp(1_000, 9_000),
        ));
    }

    let eval_pt = |cx1: i64, cx2: i64| {
        ds.fitted.predict_point_with_cfg(
            &ds.pool,
            cx1,
            cx2,
            slice.scale_bp,
            slice.material_idx,
            slice.u1_bp,
            slice.u2_bp,
            &fit_cfg,
        )
    };
    let cands_json: Vec<serde_json::Value> = cand_coords
        .into_iter()
        .map(|(cx1, cx2)| {
            let p = eval_pt(cx1, cx2);
            let has_cov =
                ds.pool
                    .has_neighborhood_coverage(cx1, cx2, fit_cfg.frontier_novel_radius_bp);
            serde_json::json!({
                "x1_bp": cx1,
                "x2_bp": cx2,
                "y_bp": p.y_bp,
                "uncertainty_bp": p.uncertainty_bp,
                "p_fail_est_bp": p.p_fail_est_bp,
                "p_fail_lower_bp": p.p_fail_lower_bp,
                "has_novel_cov": has_cov,
            })
        })
        .collect();

    let cons_def = eval_pt(fit_cfg.conservative_default_x1_bp, slice.x2_bp);
    let bal_def = eval_pt(fit_cfg.balanced_default_x1_bp, slice.x2_bp);
    let front_def = eval_pt(fit_cfg.frontier_default_x1_bp, slice.x2_bp);
    let pend_info = ds.fitted.pending_candidate.as_ref().map(|pend| {
        let (tx1, tx2) = pend.confirmation_target;
        (tx1, tx2, eval_pt(tx1, tx2))
    });

    if let Ok(lua_out) = policy_host::eval_world_lua_policy(
        world,
        "science/component_and_lab.lua",
        "recommend_three_tier_probes",
        &serde_json::json!({
            "slice_x2_bp": slice.x2_bp,
            "candidates": cands_json,
            "cons_def_pred": {
                "y_bp": cons_def.y_bp,
                "uncertainty_bp": cons_def.uncertainty_bp,
                "p_fail_est_bp": cons_def.p_fail_est_bp,
            },
            "bal_def_pred": {
                "y_bp": bal_def.y_bp,
                "uncertainty_bp": bal_def.uncertainty_bp,
                "p_fail_est_bp": bal_def.p_fail_est_bp,
            },
            "front_def_pred": {
                "y_bp": front_def.y_bp,
                "uncertainty_bp": front_def.uncertainty_bp,
                "p_fail_est_bp": front_def.p_fail_est_bp,
            },
            "has_pending": pend_info.is_some(),
            "pending_x1_bp": pend_info.map_or(0, |t| t.0),
            "pending_x2_bp": pend_info.map_or(0, |t| t.1),
            "pending_y_bp": pend_info.map_or(0, |t| t.2.y_bp),
            "pending_unc_bp": pend_info.map_or(0, |t| t.2.uncertainty_bp),
            "pending_fail_est_bp": pend_info.map_or(0, |t| t.2.p_fail_est_bp),
            "pending_fail_lower_bp": pend_info.map_or(10_000, |t| t.2.p_fail_lower_bp),
        }),
    ) {
        if let Some(arr) = lua_out["probes"].as_array() {
            let parsed: Vec<RecommendedProbe> = arr
                .iter()
                .map(|p| RecommendedProbe {
                    tier: p["tier"].as_str().unwrap_or("balanced").to_string(),
                    x1_bp: p["x1_bp"].as_i64().unwrap_or(slice.x2_bp),
                    x2_bp: p["x2_bp"].as_i64().unwrap_or(slice.x2_bp),
                    expected_yield_bp: p["expected_yield_bp"].as_i64().unwrap_or(10_000),
                    uncertainty_bp: p["uncertainty_bp"].as_i64().unwrap_or(1_200),
                    p_fail_est_bp: p["p_fail_est_bp"].as_i64().unwrap_or(500),
                    rationale: p["rationale"].as_str().unwrap_or_default().to_string(),
                })
                .collect();
            if parsed.len() == 3 {
                proj.recommended_probes = parsed;
            }
        }
    }

    Some(proj)
}

fn corp_numeric_id(corp_id: &str) -> u32 {
    corp_id
        .rsplit('_')
        .next()
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or_else(|| {
            let mut h = 0u32;
            for b in corp_id.bytes() {
                h = h.wrapping_mul(31).wrapping_add(b as u32);
            }
            h
        })
}

fn build_corp_science_ai_input(
    world: &WorldV2,
    corp: &CorpState,
    month: u32,
) -> CorpScienceAiInput {
    let corp_acc = AccountId::Corp(corp.id.clone());
    let cash_milli = world.ledger.balance(&corp_acc).raw();
    let active_opex = crate::v2::vic3_economy::fixed_operating_costs_with_data(world.data(), corp, false).2.raw();
    let cash_floor_milli = (active_opex.saturating_mul(5) + corp.wages_payable.raw()).max(320_000);
    let probe_cost_milli = Milli::from_int(world.data().i64_at(
        "/physics/subtypes_and_fitting/fees_and_gates/science_probe_cash_cost_cr",
        SCIENCE_PROBE_CASH_COST_TRADE,
    ))
    .raw();
    let fit_cfg = fitting_cfg_for_world(world);

    let focus_domains: Vec<String> = world
        .contracts
        .patent_ecosystem
        .corp_rd_plans
        .get(&corp.id)
        .map(|p| {
            p.active_frontiers
                .iter()
                .map(|&f| cosmic_domain_for_frontier(f).to_string())
                .collect()
        })
        .unwrap_or_default();

    // Identify locally cheap feedstocks in the host polity's domestic market (strictly public market telemetry!).
    let mut feedstock_cheap_domains = Vec::new();
    let data = world.data();
    let host_book = world.markets.domestic.get(&corp.host_polity_id);
    for &dom_id in &CANONICAL_COSMIC_DOMAINS {
        if let Some(def) = data.physics_domains.domains.get(dom_id) {
            let cur_p = host_book
                .and_then(|m| m.prices.get(&def.primary_feedstock))
                .map(|v| v.raw())
                .unwrap_or(10_000);
            let base_p = host_book
                .and_then(|m| m.base_prices.get(&def.primary_feedstock))
                .map(|v| v.raw())
                .unwrap_or(10_000)
                .max(1);
            if cur_p * 100 <= base_p * 98 {
                feedstock_cheap_domains.push(dom_id.to_string());
            }
        }
    }

    // Public patent crowding per domain across galactic active patent listings.
    let mut patent_crowding_bp_by_domain: BTreeMap<String, i64> = BTreeMap::new();
    for &dom_id in &CANONICAL_COSMIC_DOMAINS {
        let Some(frontier) = frontier_for_cosmic_domain(dom_id) else {
            continue;
        };
        let rival_leaders = world
            .contracts
            .patent_ecosystem
            .listings
            .values()
            .filter(|l| l.active && l.frontier == frontier && l.owner_corp_id != corp.id)
            .count() as i64;
        patent_crowding_bp_by_domain.insert(dom_id.to_string(), (rival_leaders * 2_200).min(10_000));
    }

    let spec_cap = world.rules_cfg.rd_specialist_ceiling_bp;
    let gen_cap = world.rules_cfg.rd_generalist_ceiling_bp;
    let corp_num = corp_numeric_id(&corp.id);
    let mut monthly_losses_used = 0u32;
    let mut candidate_probes: Vec<CorpScienceAiCandidate> = Vec::new();
    let default_pool = ObservationPool::new();
    let default_fitted = sc_v2_data::ops::fitting::FittedDomainModel::default();

    for (d_idx, &dom_id) in CANONICAL_COSMIC_DOMAINS.iter().enumerate() {
        let ds_opt = corp.science.domain_states.get(dom_id);
        if let Some(ds) = ds_opt {
            monthly_losses_used = monthly_losses_used.saturating_add(ds.monthly_failures);
        }
        let pool = ds_opt.map_or(&default_pool, |d| &d.pool);
        let fitted = ds_opt.map_or(&default_fitted, |d| &d.fitted);
        let (pub_u1, pub_u2) = public_upstream_slice_coords(world, &corp.id, dom_id);

        let (cur_fom, ceiling) = frontier_for_cosmic_domain(dom_id)
            .and_then(|f| {
                world
                    .contracts
                    .patent_ecosystem
                    .corp_rd_plans
                    .get(&corp.id)
                    .and_then(|p| p.frontiers.get(&f).map(|fp| (fp.figure_of_merit_bp, fp.achievable_ceiling_bp)))
            })
            .unwrap_or((10_000, gen_cap));
        let eff_ceiling = ceiling.max(if focus_domains.iter().any(|s| s == dom_id) {
            spec_cap
        } else {
            gen_cap
        });

        // Pick deterministic corp/month-diversified material & scale slice so different corps naturally explore orthogonal regimes!
        let mat_order = [
            MaterialFamily::Superalloy,
            MaterialFamily::Nanocomposite,
            MaterialFamily::Superconductor,
            MaterialFamily::MetamaterialArmor,
        ];
        let mat = mat_order[((corp_num as usize) + d_idx + (month as usize / 6)) % 4];
        let scales = [6_000i64, 10_000, 16_000, 22_000];
        let scale_bp = scales[((corp_num as usize) + (month as usize / 9) + d_idx) % 4];
        let base_x2 = ds_opt.map_or(5_000i64, |d| d.last_slice_x2_bp as i64);

        // 1. Pending 1-shot confirmation target (if any!)
        if let Some(ref pend) = fitted.pending_candidate {
            let (tx1, tx2) = pend.confirmation_target;
            let p = fitted.predict_point_with_cfg(
                pool,
                tx1,
                tx2,
                scale_bp,
                mat.index() as u8,
                pub_u1,
                pub_u2,
                &fit_cfg,
            );
            candidate_probes.push(CorpScienceAiCandidate {
                id: format!("confirm_{dom_id}_{tx1}_{tx2}"),
                domain_id: dom_id.to_string(),
                x1_bp: tx1,
                x2_bp: tx2,
                material_id: material_slug(mat).to_string(),
                scale_bp,
                pred_y_bp: p.y_bp,
                uncertainty_bp: p.uncertainty_bp,
                p_fail_est_bp: p.p_fail_est_bp,
                p_fail_lower_bp: p.p_fail_lower_bp,
                is_confirmation: true,
                is_anomaly_followup: false,
                current_fom_bp: cur_fom,
                ceiling_bp: eff_ceiling,
            });
        }

        // 2. Unconfirmed anomaly cluster follow-up
        if let Some(cl) = fitted.anomaly_clusters.iter().find(|c| !c.confirmed) {
            let ax1 = cl.center_x1_bp.clamp(2_000, 9_500);
            let ax2 = cl.center_x2_bp.clamp(1_000, 9_000);
            let p = fitted.predict_point_with_cfg(
                pool,
                ax1,
                ax2,
                scale_bp,
                mat.index() as u8,
                pub_u1,
                pub_u2,
                &fit_cfg,
            );
            candidate_probes.push(CorpScienceAiCandidate {
                id: format!("anom_{dom_id}_{ax1}_{ax2}"),
                domain_id: dom_id.to_string(),
                x1_bp: ax1,
                x2_bp: ax2,
                material_id: material_slug(mat).to_string(),
                scale_bp,
                pred_y_bp: p.y_bp,
                uncertainty_bp: p.uncertainty_bp,
                p_fail_est_bp: p.p_fail_est_bp,
                p_fail_lower_bp: p.p_fail_lower_bp,
                is_confirmation: false,
                is_anomaly_followup: true,
                current_fom_bp: cur_fom,
                ceiling_bp: eff_ceiling,
            });
        }

        // 3. Slice-projected balanced & frontier probes (fast targeted grid instead of exhaustive scan)
        let probe_x1s = if (fitted.n_ok_observations as usize) < fit_cfg.cold_start_min_ok {
            // Early cold-start mapping spans mid + lower-high energy
            [
                3_500 + ((corp_num as i64 * 450 + month as i64 * 250) % 2_500),
                6_400 + ((corp_num as i64 * 350 + d_idx as i64 * 300) % 1_800),
            ]
        } else {
            let (bx1, _, _) = fitted.estimated_best_operating_point_with_cfg(
                pool,
                scale_bp,
                mat.index() as u8,
                pub_u1,
                pub_u2,
                &fit_cfg,
            );
            let step = 650 + (((corp_num as i64 + month as i64) % 4) * 350);
            [
                (bx1 + step).clamp(5_500, 9_400),
                (6_800 + ((month as i64 * 521 + corp_num as i64 * 733 + d_idx as i64 * 419) % 2_600))
                    .clamp(6_200, 9_500),
            ]
        };

        for (k, &cx1) in probe_x1s.iter().enumerate() {
            let cx2 = if k == 0 {
                (base_x2 + (((corp_num as i64 + month as i64) % 5) - 2) * 650).clamp(1_500, 8_500)
            } else {
                (2_200 + ((month as i64 * 613 + corp_num as i64 * 887 + d_idx as i64 * 503) % 5_800))
                    .clamp(1_500, 8_500)
            };
            let p = fitted.predict_point_with_cfg(
                pool,
                cx1,
                cx2,
                scale_bp,
                mat.index() as u8,
                pub_u1,
                pub_u2,
                &fit_cfg,
            );
            candidate_probes.push(CorpScienceAiCandidate {
                id: format!("explore_{dom_id}_{k}_{cx1}_{cx2}"),
                domain_id: dom_id.to_string(),
                x1_bp: cx1,
                x2_bp: cx2,
                material_id: material_slug(mat).to_string(),
                scale_bp,
                pred_y_bp: p.y_bp,
                uncertainty_bp: p.uncertainty_bp,
                p_fail_est_bp: p.p_fail_est_bp,
                p_fail_lower_bp: p.p_fail_lower_bp,
                is_confirmation: false,
                is_anomaly_followup: false,
                current_fom_bp: cur_fom,
                ceiling_bp: eff_ceiling,
            });
        }
    }

    CorpScienceAiInput {
        corp_id: corp_num,
        cash_milli,
        cash_floor_milli,
        probe_cost_milli,
        month,
        monthly_loss_budget: 2,
        monthly_losses_used,
        focus_domains,
        feedstock_cheap_domains,
        patent_crowding_bp_by_domain,
        candidate_probes,
    }
}

/// Monthly cognitive AI science probe execution across all AI MegaCorps (`scripts/v2/ai/corp_science_ai.lua`).
/// Executes ALL chosen probes in ONE transient `TruthHost` batch per month (zero shared state with `SeatHost`).
pub fn run_corp_science_ai_month(
    world: &mut WorldV2,
    host: &mut dyn PolicyHost,
) -> Result<Vec<String>, CoreError> {
    let mut notes = Vec::new();
    let month = world.clock.month_index();
    let corp_ids: Vec<String> = world.corps.keys().cloned().collect();

    // Reset monthly failure counters & ensure domain_states exist for all corps.
    for cid in &corp_ids {
        if let Some(c) = world.corps.get_mut(cid) {
            ensure_corp_domain_states(&mut c.science);
            for ds in c.science.domain_states.values_mut() {
                ds.monthly_failures = 0;
            }
        }
    }

    // Collect eligible AI-controlled MegaCorps and compute their pure-math fitting/grid-search
    // `CorpScienceAiInput` concurrently across CPU cores (`rayon::par_iter()` over immutable `&WorldV2`),
    // preserving strict sorted `corp_ids` order before sequential Lua `PolicyHost` evaluation!
    let eligible_cids: Vec<String> = corp_ids
        .iter()
        .filter(|cid| {
            let Some(corp) = world.corps.get(*cid) else {
                return false;
            };
            if matches!(corp.controller, ControllerKind::Human { .. }) || corp.receivership_active {
                return false;
            }
            let total_obs: u64 = corp
                .science
                .domain_states
                .values()
                .map(|d| d.pool.total_inserted)
                .sum();
            !((total_obs >= 72 && month % 4 != 0) || (total_obs >= 112 && month % 8 != 0))
        })
        .cloned()
        .collect();

    let built_inputs: Vec<(String, CorpScienceAiInput)> = if eligible_cids.len() >= 2 {
        eligible_cids
            .par_iter()
            .filter_map(|cid| {
                let corp = world.corps.get(cid)?;
                let input = build_corp_science_ai_input(world, corp, month);
                if input.cash_milli - input.probe_cost_milli < input.cash_floor_milli
                    || input.candidate_probes.is_empty()
                {
                    None
                } else {
                    Some((cid.clone(), input))
                }
            })
            .collect()
    } else {
        eligible_cids
            .iter()
            .filter_map(|cid| {
                let corp = world.corps.get(cid)?;
                let input = build_corp_science_ai_input(world, corp, month);
                if input.cash_milli - input.probe_cost_milli < input.cash_floor_milli
                    || input.candidate_probes.is_empty()
                {
                    None
                } else {
                    Some((cid.clone(), input))
                }
            })
            .collect()
    };

    let mut chosen_all: Vec<(String, policy_host::ChosenScienceProbe)> = Vec::new();
    let mut focus_recs: Vec<(String, Vec<String>)> = Vec::new();

    for (cid, input) in built_inputs {
        let plan: CorpScienceAiPlan = host.evaluate_corp_science_ai(&input)?;
        if !plan.recommended_focus_frontiers.is_empty() {
            focus_recs.push((cid.clone(), plan.recommended_focus_frontiers));
        }
        for p in plan.probes.into_iter().take(2) {
            if cosmic_domain_index(&p.domain_id).is_some() {
                chosen_all.push((cid.clone(), p));
            }
        }
    }

    if !chosen_all.is_empty() {
        let truth = ensure_world_cosmic_truth(world)?;
        let rng_secret = world.rng_secret.clone();
        let probe_cost = Milli::from_int(world.data().i64_at(
            "/physics/subtypes_and_fitting/fees_and_gates/science_probe_cash_cost_cr",
            SCIENCE_PROBE_CASH_COST_TRADE,
        ));

        // Pre-validate affordability and build ONE transient TruthHost batch!
        let mut executable = Vec::with_capacity(chosen_all.len());
        let mut reqs = Vec::with_capacity(chosen_all.len());
        let mut reserved_by_corp: BTreeMap<String, Milli> = BTreeMap::new();

        for (cid, probe) in chosen_all {
            let bal = world.ledger.balance(&AccountId::Corp(cid.clone()));
            let spent = reserved_by_corp.get(&cid).copied().unwrap_or(Milli::ZERO);
            if bal - spent < probe_cost {
                continue;
            }
            let mat = material_from_slug(&probe.material_id).unwrap_or(MaterialFamily::Superalloy);
            let inten = probe.x1_bp.clamp(1_000, 10_000) as u16;
            let tune = probe.x2_bp.clamp(0, 10_000) as u16;
            let scale = probe.scale_bp.clamp(2_000, 35_000) as u32;
            let sample_seq = {
                let ds = world
                    .corps
                    .get_mut(&cid)
                    .unwrap()
                    .science
                    .domain_states
                    .get_mut(&probe.domain_id)
                    .unwrap();
                ds.sample_seq = ds.sample_seq.saturating_add(1);
                ds.sample_seq
            };
            let mut rng = DetRng::from_parts(
                &rng_secret,
                "v2_sci_sample",
                hash_sample_seed(&cid, &probe.domain_id, sample_seq),
            );
            let noise_roll_bp = rng.range_i64(-10_000, 10_000);
            let (truth_u1, truth_u2) =
                truth_coupling_inputs_for_eval(world, &truth, &cid, &probe.domain_id);
            let (pub_u1, pub_u2) = public_upstream_slice_coords(world, &cid, &probe.domain_id);

            reqs.push(CosmosSampleRequest {
                domain_id: probe.domain_id.clone(),
                x1_bp: inten as i64,
                x2_bp: tune as i64,
                scale_bp: scale as i64,
                material_id: material_slug(mat).to_string(),
                u1_bp: truth_u1,
                u2_bp: truth_u2,
                noise_roll_bp,
                noise_tier: 1,
            });
            *reserved_by_corp.entry(cid.clone()).or_insert(Milli::ZERO) += probe_cost;
            executable.push((
                cid,
                probe.domain_id,
                inten,
                tune,
                mat,
                scale,
                sample_seq,
                pub_u1,
                pub_u2,
            ));
        }

        if !reqs.is_empty() {
            let outcomes =
                policy_host::sample_cosmic_observations_batch_transient(world.data(), &truth, &reqs)?;
            for (
                (cid, dom_id, inten, tune, mat, scale, seq, pub_u1, pub_u2),
                outcome,
            ) in executable.into_iter().zip(outcomes.into_iter())
            {
                let host_polity = world.corps[&cid].host_polity_id.clone();
                world.ledger.transfer(
                    AccountId::Corp(cid.clone()),
                    AccountId::Households(host_polity),
                    probe_cost,
                    format!("AI科研探针 {dom_id} ({inten}/{tune}bp)"),
                    None,
                )?;
                let _ = apply_science_probe_outcome(
                    world, &cid, &dom_id, inten, tune, mat, scale, seq, pub_u1, pub_u2, probe_cost,
                    "", &outcome,
                );
            }
        }
    }

    // Periodically align AI corp frontier focus toward empirical high-yield discoveries from `corp_science_ai.lua`.
    if month >= 4 && month % 6 == 0 {
        for (cid, recs) in focus_recs {
            let parsed_slugs: Vec<String> = recs
                .iter()
                .filter_map(|d| frontier_for_cosmic_domain(d).map(|f| f.slug().to_string()))
                .take(2)
                .collect();
            if parsed_slugs.len() >= 2 {
                let budget = world
                    .contracts
                    .patent_ecosystem
                    .corp_rd_plans
                    .get(&cid)
                    .map(|p| p.monthly_budget_per_frontier)
                    .unwrap_or_else(|| Milli::from_int(140))
                    .max(Milli::from_int(80));
                if let Ok(msg) = crate::v2::patent_ecosystem::set_active_rd_frontiers(
                    world,
                    &cid,
                    parsed_slugs,
                    budget,
                ) {
                    if cid == world.player_corp_id {
                        notes.push(msg);
                    }
                }
            }
        }
    }

    Ok(notes)
}

/// Monthly settlement of Basic Science law fitting, Materials Science constitutive fitting,
/// and Open-License Patent Royalties (`NpcEco -> Corp`, strictly SFC zero-sum!).
pub fn settle_science_and_patents_month(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    let rules_data = world.data_arc();
    let mut notes = Vec::new();
    let data = world.data_arc();
    let luts = world
        .runtime_luts
        .as_ref()
        .cloned()
        .expect("bound science LUTs");
    let wage_opex_mult = data.i64_at(
        "/physics/subtypes_and_fitting/lab_and_royalties/wage_reserve_opex_mult",
        4,
    );
    let min_wage_res_cr = data.i64_at(
        "/physics/subtypes_and_fitting/lab_and_royalties/min_wage_reserve_cr",
        250,
    );
    let e_cat_min_cr = data.i64_at(
        "/physics/subtypes_and_fitting/lab_and_royalties/energy_catalyst_min_stock_cr",
        20,
    );
    let e_cat_use_cr = data.i64_at(
        "/physics/subtypes_and_fitting/lab_and_royalties/energy_catalyst_consume_cr",
        2,
    );
    let m_cat_min_cr = data.i64_at(
        "/physics/subtypes_and_fitting/lab_and_royalties/material_catalyst_min_stock_cr",
        15,
    );
    let m_cat_use_cr = data.i64_at(
        "/physics/subtypes_and_fitting/lab_and_royalties/material_catalyst_consume_cr",
        1,
    );
    let npc_payer_cap_bp = data.i64_at(
        "/physics/subtypes_and_fitting/lab_and_royalties/royalty_npc_payer_cap_bp",
        1_500,
    );
    let mature_months = data.u32_at(
        "/physics/subtypes_and_fitting/lab_and_royalties/royalty_mature_months",
        6,
    );
    let npc_payers: Vec<String> = data
        .section("/physics/subtypes_and_fitting/lab_and_royalties/npc_royalty_payers")
        .and_then(serde_json::Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(serde_json::Value::as_str)
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| {
            vec![
                "npc_shipyard_iron".to_string(),
                "npc_mining_guild".to_string(),
                "npc_energy_grid".to_string(),
            ]
        });

    let corp_ids: Vec<String> = world.corps.keys().cloned().collect();

    for cid in corp_ids {
        let unified_frontiers_active = world
            .contracts
            .patent_ecosystem
            .corp_rd_plans
            .get(&cid)
            .is_some_and(|p| !p.active_frontiers.is_empty());

        let (host_pid, hq_sys, doctrine, receivership, want_basic, want_mat) = {
            let Some(c) = world.corps.get_mut(&cid) else {
                continue;
            };
            if c.science.physics_laws.is_empty() {
                c.science = init_corp_science_with_data(&world.rng_secret, &data);
            }
            let basic_done = !c.science.physics_laws.is_empty()
                && c.science
                    .physics_laws
                    .values()
                    .all(|l| l.fit_precision_bp >= 10_000);
            let mat_done = !c.science.materials.is_empty()
                && c.science
                    .materials
                    .values()
                    .all(|m| m.characterization_bp >= 10_000);
            (
                c.host_polity_id.clone(),
                c.hq_system_id.clone(),
                c.doctrine,
                c.receivership_active,
                if basic_done || unified_frontiers_active {
                    Milli::ZERO
                } else {
                    c.science.basic_monthly_budget
                },
                if mat_done || unified_frontiers_active {
                    Milli::ZERO
                } else {
                    c.science.materials_monthly_budget
                },
            )
        };

        let corp_acc = AccountId::Corp(cid.clone());
        let hh_acc = AccountId::Households(host_pid.clone());
        let corp_owner = OwnerId::Corp(cid.clone());
        let hq_loc = LocationId::System(hq_sys);

        let wage_reserve = world
            .corps
            .get(&cid)
            .map(|c| {
                let active_opex = crate::v2::vic3_economy::fixed_operating_costs_with_data(&rules_data, c, false).2;
                (Milli(active_opex.raw().saturating_mul(wage_opex_mult)) + c.wages_payable)
                    .max(Milli::from_int(min_wage_res_cr))
            })
            .unwrap_or_else(|| Milli::from_int(min_wage_res_cr));
        let avail_for_sci = if receivership {
            Milli::ZERO
        } else {
            (world.ledger.balance(&corp_acc) - wage_reserve).max(Milli::ZERO)
        };
        let total_want = want_basic + want_mat;
        let (paid_basic, paid_mat) = if total_want.raw() <= 0 || avail_for_sci.raw() <= 0 {
            (Milli::ZERO, Milli::ZERO)
        } else if avail_for_sci >= total_want {
            (want_basic, want_mat)
        } else {
            let pb = Milli(
                ((avail_for_sci.raw() as i128 * want_basic.raw() as i128)
                    / (total_want.raw() as i128)) as i64,
            );
            (pb, avail_for_sci - pb)
        };

        let total_sci_paid = paid_basic + paid_mat;
        if total_sci_paid.raw() > 0 {
            world.ledger.transfer(
                corp_acc.clone(),
                hh_acc,
                total_sci_paid,
                "基础科学与材料科学实验室月度经费",
                None,
            )?;
        }

        // Optional physical lab catalyst samples (+20%..+25% fitting velocity when HQ stock has surplus!)
        let mut energy_catalyst = false;
        if paid_basic.raw() > 0
            && world.assets.total_owner_stock(&corp_owner, "energy")
                >= Milli::from_int(e_cat_min_cr)
        {
            if world
                .assets
                .consume_any_location(
                    &corp_owner,
                    &hq_loc,
                    &ItemKey::resource("energy"),
                    Milli::from_int(e_cat_use_cr),
                )
                .is_ok()
            {
                energy_catalyst = true;
            }
        }

        let mut mat_catalysts = [false; 4];
        if paid_mat.raw() > 0 {
            for fam in MaterialFamily::ALL {
                let feed = fam.feed_resource();
                if world.assets.total_owner_stock(&corp_owner, feed) >= Milli::from_int(m_cat_min_cr)
                    && world
                        .assets
                        .consume_any_location(
                            &corp_owner,
                            &hq_loc,
                            &ItemKey::resource(feed),
                            Milli::from_int(m_cat_use_cr),
                        )
                        .is_ok()
                {
                    mat_catalysts[fam.index()] = true;
                }
            }
        }

        // Settle Open-License Patent Royalties from NPC sector manufacturers (strictly closed Ledger!).
        let trade_pacts = world
            .polities
            .get(&host_pid)
            .map(|p| {
                p.diplomacy
                    .values()
                    .filter(|d| matches!(d, crate::v2::types::DiplomaticState::TradePact))
                    .count()
            })
            .unwrap_or(0) as i64;

        let patent_snapshots: Vec<(String, String, u32, PatentPolicy, u32)> = world
            .corps
            .get(&cid)
            .map(|c| {
                c.science
                    .patents
                    .values()
                    .map(|p| {
                        (
                            p.id.clone(),
                            p.title.clone(),
                            p.innovation_score_bp,
                            p.policy,
                            p.months_licensed,
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();

        let mut total_royalties = Milli::ZERO;
        let mut open_mature_count = 0u32;

        for (idx, (pat_id, _title, inno_bp, policy, months_lic)) in
            patent_snapshots.into_iter().enumerate()
        {
            if policy != PatentPolicy::OpenLicense {
                continue;
            }
            let roy_out = policy_host::eval_data_lua_policy(
                &data,
                "science/component_and_lab.lua",
                "evaluate_lab_monthly_and_royalties",
                &serde_json::json!({
                    "mode": "estimate_royalty",
                    "is_open_license": true,
                    "innovation_score_bp": inno_bp,
                    "is_patent_syndicate": doctrine == CorpDoctrine::PatentSyndicate,
                    "trade_pacts": trade_pacts,
                }),
            )?;
            let est = Milli(roy_out["eff_royalty_milli"].as_i64().unwrap_or(0));
            let payer_id = &npc_payers[idx % npc_payers.len()];
            let payer_acc = AccountId::NpcEco(payer_id.clone());
            let pay = est.min(world.ledger.balance(&payer_acc).mul_bp_floor(npc_payer_cap_bp));
            if pay.raw() > 0 {
                world.ledger.transfer(
                    payer_acc,
                    corp_acc.clone(),
                    pay,
                    format!("专利授权版税 ({pat_id})"),
                    None,
                )?;
                total_royalties += pay;
            }
            if months_lic >= mature_months {
                open_mature_count += 1;
            }
            if let Some(c) = world.corps.get_mut(&cid) {
                if let Some(pat) = c.science.patents.get_mut(&pat_id) {
                    pat.monthly_royalty_est = est;
                    pat.total_royalties_earned += pay;
                    pat.months_licensed += 1;
                }
            }
        }

        // Advance Basic Science Physics Law Fitting, Materials Science Characterization & Diffusion via Lua!
        if let Some(corp) = world.corps.get_mut(&cid) {
            corp.monthly_rd_acc += total_sci_paid;

            let laws_json: Vec<serde_json::Value> = PhysicsDomain::ALL
                .iter()
                .map(|dom| {
                    let l = corp.science.physics_laws.get(dom);
                    serde_json::json!({
                        "fit_bp": l.map_or(3_000, |x| x.fit_precision_bp),
                        "weight_bp": l.map_or(2_500, |x| x.allocated_weight_bp),
                        "emp_tests": l.map_or(0, |x| x.empirical_test_count),
                    })
                })
                .collect();
            let mats_json: Vec<serde_json::Value> = MaterialFamily::ALL
                .iter()
                .map(|fam| {
                    let m = corp.science.materials.get(fam);
                    serde_json::json!({
                        "char_bp": m.map_or(3_800, |x| x.characterization_bp),
                        "weight_bp": m.map_or(2_500, |x| x.allocated_weight_bp),
                        "emp_tests": m.map_or(0, |x| x.empirical_test_count),
                        "has_catalyst": mat_catalysts[fam.index()],
                    })
                })
                .collect();

            let lab_out = policy_host::eval_data_lua_policy(
                &data,
                "science/component_and_lab.lua",
                "evaluate_lab_monthly_and_royalties",
                &serde_json::json!({
                    "mode": "monthly_lab",
                    "is_skunkworks": doctrine == CorpDoctrine::SkunkWorks,
                    "paid_basic_milli": paid_basic.raw(),
                    "energy_catalyst": energy_catalyst,
                    "laws": laws_json,
                    "paid_mat_milli": paid_mat.raw(),
                    "materials": mats_json,
                    "open_mature_count": open_mature_count,
                }),
            )?;

            if let Some(law_arr) = lab_out["laws"].as_array() {
                for (i, dom) in PhysicsDomain::ALL.iter().enumerate() {
                    if let (Some(item), Some(law)) =
                        (law_arr.get(i), corp.science.physics_laws.get_mut(dom))
                    {
                        law.fit_precision_bp = item["next_fit_bp"]
                            .as_u64()
                            .unwrap_or(u64::from(law.fit_precision_bp))
                            as u32;
                    }
                }
            }
            if let Some(mat_arr) = lab_out["materials"].as_array() {
                for (i, fam) in MaterialFamily::ALL.iter().enumerate() {
                    if let (Some(item), Some(mat)) =
                        (mat_arr.get(i), corp.science.materials.get_mut(fam))
                    {
                        let prev_grade = mat.grade_unlocked;
                        mat.characterization_bp = item["next_char_bp"]
                            .as_u64()
                            .unwrap_or(u64::from(mat.characterization_bp))
                            as u32;
                        mat.grade_unlocked = item["next_grade"]
                            .as_u64()
                            .map(|g| g as u8)
                            .unwrap_or_else(|| {
                                material_grade_for_bp_with_data(&data, mat.characterization_bp)
                            });
                        if mat.grade_unlocked > prev_grade {
                            notes.push(format!(
                                "材料科学突破：「{}」本构表征晋升至 Mk.{} 级（解锁更高极限工况与精密工艺）",
                                fam.label_zh(),
                                mat.grade_unlocked
                            ));
                        }
                    }
                }
            }

            sync_science_unlocked_tags_with_data(&data, corp);

            // Refresh predicted specs on all un-certified drafts as law/material models sharpen!
            let sci_clone = corp.science.clone();
            for d in corp.science.components.values_mut() {
                if !d.is_baseline_gen0 && d.stage != ComponentDevStage::Certified {
                    let mut refreshed = evaluate_component_specs_with_outcome_and_bundle(
                        &data,
                        Some(&luts),
                        &sci_clone,
                        d.category,
                        &d.subtype,
                        d.material_family,
                        &d.process_id,
                        d.intensity_bp,
                        d.tuning_bp,
                        None,
                    );
                    let (target_lo, target_hi, init_lo, init_hi, teething_sub) =
                        duane_bounds_from_data(&data, d.intensity_bp);
                    let target_mature = refreshed.reliability_bp.clamp(target_lo, target_hi);
                    let teething_init = refreshed
                        .reliability_bp
                        .saturating_sub(teething_sub)
                        .clamp(init_lo, init_hi)
                        .min(target_mature);
                    let tel = corp
                        .science
                        .reliability_telemetry
                        .entry(d.id.clone())
                        .or_insert_with(|| ComponentReliabilityTelemetry {
                            initial_teething_rel_bp: teething_init,
                            target_mature_rel_bp: target_mature,
                            current_matured_rel_bp: teething_init,
                            ..ComponentReliabilityTelemetry::default()
                        });
                    tel.target_mature_rel_bp = tel.target_mature_rel_bp.max(target_mature);
                    let matured = compute_duane_matured_reliability_bp_with_bundle(
                        &data,
                        &luts,
                        tel.initial_teething_rel_bp,
                        tel.target_mature_rel_bp,
                        tel.bench_test_cycles,
                        tel.sea_trial_cycles,
                        tel.combat_stress_cycles,
                        tel.fleet_operating_part_months,
                    );
                    tel.current_matured_rel_bp = matured;
                    refreshed.reliability_bp = matured;
                    d.predicted_specs = refreshed;
                }
            }

            if total_royalties.raw() > 0 {
                corp.monthly_revenue_acc += total_royalties;
                corp.science.royalties_this_month += total_royalties;
                notes.push(format!(
                    "专利组合月度授权版税到账 {} 贸易额（开放授权 {} 项）",
                    fmt_milli(total_royalties),
                    corp.science
                        .patents
                        .values()
                        .filter(|p| p.policy == PatentPolicy::OpenLicense)
                        .count()
                ));
            }
            corp.science.npc_tech_diffusion_bp = lab_out["npc_tech_diffusion_bp"]
                .as_u64()
                .unwrap_or(0) as u32;
        }
    }

    Ok(notes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::v2::engine::new_world_v2;
    use crate::v2::types::{reliability_upkeep_mult_bp_with_bundle, GalaxySpec, V2RulesConfig};

    #[test]
    fn prototype_teething_reliability_matures_via_bench_sea_trial_and_fleet_service_cutting_upkeep() {
        let spec = GalaxySpec {
            map_seed: "duane_reliability_growth_seed".into(),
            system_count: 24,
            empire_count: 3,
            use_static_test_map: false,
        };
        let mut world = new_world_v2(
            "room_duane_rel".into(),
            &spec,
            "星穹皇室".into(),
            "天工实验动力厂".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .expect("new_world_v2 should succeed");
        let initial_ext = world.ledger.cumulative_external_flow;
        let cid = world.player_corp_id.clone();

        // Baseline Gen-0 off-the-shelf components start field-matured (`fleet_operating_part_months == 400`).
        let gen0_tel = &world.corps[&cid].science.reliability_telemetry["comp_gen0_thruster"];
        assert_eq!(gen0_tel.fleet_operating_part_months, 400);
        assert!(gen0_tel.current_matured_rel_bp >= 9_100);

        // Unlock mil-spec Superalloy process so the prototype's mature physical asymptote is >= 9,700 bp.
        if let Some(corp) = world.corps.get_mut(&cid) {
            if let Some(mat) = corp.science.materials.get_mut(&MaterialFamily::Superalloy) {
                mat.characterization_bp = 6_600;
                mat.grade_unlocked = 2;
            }
            if let Some(law) = corp
                .science
                .physics_laws
                .get_mut(&PhysicsDomain::Magnetoplasma)
            {
                law.fit_precision_bp = 6_200;
            }
            sync_science_unlocked_tags(corp);
        }

        design_component_prototype(
            &mut world,
            &cid,
            "青鸾-II 磁等离子体原型机".into(),
            ComponentCategory::Thruster,
            "plasma_pinch".into(),
            MaterialFamily::Superalloy,
            "proc_mil_spec".into(),
            6_000,
            6_400,
        )
        .expect("design_component_prototype should succeed");

        let comp_id = world.corps[&cid]
            .science
            .components
            .values()
            .find(|c| !c.is_baseline_gen0)
            .expect("custom prototype present")
            .id
            .clone();

        // (a) Newly drafted prototype has teething reliability (< 8,700 bp) and high maintenance mult (> 12,000 bp)
        let rel_draft = world.corps[&cid].science.components[&comp_id]
            .predicted_specs
            .reliability_bp;
        let upkeep_draft =
            reliability_upkeep_mult_bp_with_bundle(world.data(), world.luts(), rel_draft, 0);
        assert!(
            rel_draft < 8_700,
            "newly drafted teething prototype reliability should be < 8,700 bp, got {rel_draft}"
        );
        assert!(
            upkeep_draft > 12_000,
            "teething prototype maintenance multiplier should be > 12,000 bp, got {upkeep_draft}"
        );

        // (b) Bench test campaign -> sea-trial qualification -> fleet service part-months monotonically raise reliability
        run_component_bench_test(&mut world, &cid, &comp_id)
            .expect("first bench test should start");
        for _ in 0..8 {
            world.clock.day += 1;
            let _ = step_science_bench_tests_day(&mut world);
        }
        let rel_after_bench = world.corps[&cid].science.components[&comp_id]
            .measured_specs
            .as_ref()
            .expect("measured specs recorded")
            .reliability_bp;
        assert!(
            rel_after_bench > rel_draft,
            "bench test must raise reliability monotonically: {rel_draft} -> {rel_after_bench}"
        );

        let rel_after_sea_trial = {
            let sci = &mut world.corps.get_mut(&cid).unwrap().science;
            record_component_operating_telemetry(sci, &comp_id, 3, 2, 0)
                .expect("component exists")
        };
        assert!(
            rel_after_sea_trial > rel_after_bench,
            "sea trials + combat stress telemetry must raise reliability: {rel_after_bench} -> {rel_after_sea_trial}"
        );

        let rel_after_service = {
            let data = world.data_arc();
            let luts = world.runtime_luts.as_ref().unwrap().clone();
            let sci = &mut world.corps.get_mut(&cid).unwrap().science;
            record_component_operating_telemetry_with_bundle(sci, &data, &luts, &comp_id, 0, 0, 240)
                .expect("component exists")
        };
        let upkeep_mature = reliability_upkeep_mult_bp_with_bundle(
            world.data(),
            world.luts(),
            rel_after_service,
            0,
        );
        assert!(
            rel_after_service > rel_after_sea_trial && rel_after_service >= 9_300,
            "fleet operating part-months must mature reliability >= 9,300 bp: {rel_after_sea_trial} -> {rel_after_service}"
        );
        assert!(
            upkeep_mature < 10_200 && upkeep_mature < upkeep_draft,
            "matured reliability must cut maintenance multiplier < 10,200 bp: {upkeep_draft} -> {upkeep_mature}"
        );

        assert_eq!(world.ledger.cumulative_external_flow, initial_ext);
        world.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn p2_parallel_world_zero_leakage_byte_equality_seat_view_and_preview() {
        let spec = GalaxySpec {
            map_seed: "p2_zero_leak_byte_eq_seed".into(),
            system_count: 24,
            empire_count: 3,
            use_static_test_map: false,
        };
        let mut world_a = new_world_v2(
            "room_p2_leak_audit".into(),
            &spec,
            "星穹皇室".into(),
            "天工实验动力厂".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .expect("new_world_v2 should succeed");
        let cid = world_a.player_corp_id.clone();
        let pid = world_a.player_polity_id.clone();
        assert!(world_a.cosmic_truth.is_some(), "new_world_v2 must synthesize cosmic_truth");

        let mut world_b = world_a.clone();
        // Violently mutate ALL high-energy (`x1 > 6_000`) truth fields, scale_polarity, surface_family,
        // couplings, AND all legacy `true_*` hidden constants in World B!
        if let Some(ref mut truth) = world_b.cosmic_truth {
            for (idx, dom) in truth.domains.values_mut().enumerate() {
                dom.high_amp_bp = 5_900;
                dom.high_x1_bp = 7_333 + (idx as i64) * 137;
                dom.high_x2_bp = 2_444 + (idx as i64) * 289;
                dom.cliff_x1_bp = 6_666;
                dom.phase_x1_bp = 6_444;
                dom.scale_polarity = match dom.scale_polarity {
                    -1 => 1,
                    0 => -1,
                    _ => 0,
                };
                dom.surface_family = match dom.surface_family.as_str() {
                    "monotone_saturation" => "power_cliff".into(),
                    "power_cliff" => "phase_step".into(),
                    "phase_step" => "twin_resonance".into(),
                    _ => "monotone_saturation".into(),
                };
            }
            for edge in &mut truth.couplings {
                edge.weight_bp = -edge.weight_bp;
            }
        }
        if let Some(corp_b) = world_b.corps.get_mut(&cid) {
            for law in corp_b.science.physics_laws.values_mut() {
                law.true_sweet_spot_bp = 9_199;
                law.true_gain_slope_bp = 12_999;
                law.true_instability_knee_bp = 5_001;
            }
            for mat in corp_b.science.materials.values_mut() {
                mat.true_stress_ceiling_bp = 13_999;
                mat.true_mass_saving_bp = 13_999;
            }
        }

        // Execute 8 identical paid `ScheduleScienceProbe` observations strictly inside `x1 <= 6_000` on BOTH worlds!
        let low_probes: &[(&str, u16, u16, MaterialFamily, u32)] = &[
            ("keel_gravity_materials", 2_400, 4_800, MaterialFamily::Superalloy, 10_000),
            ("keel_gravity_materials", 4_600, 5_300, MaterialFamily::Nanocomposite, 16_000),
            ("keel_gravity_materials", 5_800, 4_200, MaterialFamily::Superalloy, 10_000),
            ("keel_gravity_materials", 6_000, 5_500, MaterialFamily::MetamaterialArmor, 20_000),
            ("magnetic_torch_propulsion", 2_500, 5_000, MaterialFamily::Superalloy, 10_000),
            ("magnetic_torch_propulsion", 5_200, 5_600, MaterialFamily::Superconductor, 14_000),
            ("heavy_naval_ordnance", 4_900, 4_400, MaterialFamily::Superalloy, 10_000),
            ("thermal_superconductors", 5_900, 5_100, MaterialFamily::Superconductor, 12_000),
        ];
        for (idx, &(dom_id, x1, x2, mat, scale)) in low_probes.iter().enumerate() {
            let key = format!("zero_leak_probe_{idx}");
            schedule_science_probe(&mut world_a, &cid, dom_id, x1, x2, mat, scale, &key).unwrap();
            schedule_science_probe(&mut world_b, &cid, dom_id, x1, x2, mat, scale, &key).unwrap();
        }

        // 1. Assert 100% BYTE-FOR-BYTE equality of serialized SeatView for BOTH Corp and Lord seats!
        let corp_seat = crate::v2::types::Seat::Corp { corp_id: cid.clone() };
        let lord_seat = crate::v2::types::Seat::Lord { polity_id: pid.clone() };
        let corp_view_a = serde_json::to_vec(&crate::v2::projection::project_seat_view(&world_a, &corp_seat)).unwrap();
        let corp_view_b = serde_json::to_vec(&crate::v2::projection::project_seat_view(&world_b, &corp_seat)).unwrap();
        assert_eq!(
            corp_view_a, corp_view_b,
            "ZERO-LEAK VIOLATION: Corp SeatView bytes diverged between parallel high-energy-mutated worlds!"
        );
        let lord_view_a = serde_json::to_vec(&crate::v2::projection::project_seat_view(&world_a, &lord_seat)).unwrap();
        let lord_view_b = serde_json::to_vec(&crate::v2::projection::project_seat_view(&world_b, &lord_seat)).unwrap();
        assert_eq!(
            lord_view_a, lord_view_b,
            "ZERO-LEAK VIOLATION: Lord SeatView bytes diverged between parallel high-energy-mutated worlds!"
        );

        // 2. Assert 100% BYTE-FOR-BYTE equality of `preview_component_design` across all 7 categories (even queried at x1 = 8_500)!
        let preview_cases = [
            (ComponentCategory::Thruster, "plasma_pinch", MaterialFamily::Superalloy, 8_500, 5_400),
            (ComponentCategory::Reactor, "compact_fusion", MaterialFamily::Superconductor, 8_200, 4_900),
            (ComponentCategory::HullShell, "composite_ceramic", MaterialFamily::MetamaterialArmor, 7_800, 5_100),
            (ComponentCategory::Radiator, "droplet_fin", MaterialFamily::Nanocomposite, 8_400, 5_000),
            (ComponentCategory::Control, "ew_firecontrol", MaterialFamily::Superconductor, 7_900, 5_200),
            (ComponentCategory::Weapon, "railgun", MaterialFamily::Superalloy, 8_600, 4_700),
            (ComponentCategory::Cabin, "crew_habitat", MaterialFamily::Nanocomposite, 7_500, 5_000),
        ];
        for (cat, sub, mat, x1, x2) in preview_cases {
            let pa = serde_json::to_vec(&preview_component_design(
                world_a.corps.get(&cid),
                cat,
                sub,
                mat,
                "proc_standard",
                x1,
                x2,
            ))
            .unwrap();
            let pb = serde_json::to_vec(&preview_component_design(
                world_b.corps.get(&cid),
                cat,
                sub,
                mat,
                "proc_standard",
                x1,
                x2,
            ))
            .unwrap();
            assert_eq!(
                pa, pb,
                "ZERO-LEAK VIOLATION: component.preview diverged for {cat:?} at high-energy query!"
            );
        }

        // 3. Sanity check: a real high-energy probe at x1 = 8_600 MUST diverge between World A and World B!
        let mut diverged = false;
        for (idx, &dom_id) in CANONICAL_COSMIC_DOMAINS.iter().enumerate() {
            let key = format!("hi_sanity_{idx}");
            schedule_science_probe(&mut world_a, &cid, dom_id, 8_600, 5_000, MaterialFamily::Superalloy, 20_000, &key).unwrap();
            schedule_science_probe(&mut world_b, &cid, dom_id, 8_600, 5_000, MaterialFamily::Superalloy, 20_000, &key).unwrap();
            let la = world_a.corps[&cid].science.domain_states[dom_id].pool.all_observations().into_iter().last().cloned();
            let lb = world_b.corps[&cid].science.domain_states[dom_id].pool.all_observations().into_iter().last().cloned();
            if la != lb {
                diverged = true;
            }
        }
        assert!(diverged, "High-energy mutations must cause observable divergence at x1 = 8_600!");
    }

    #[test]
    fn p2_hot_reload_preserves_cosmos_genesis_and_frozen_asset_epochs() {
        let spec = GalaxySpec {
            map_seed: "p2_hot_reload_epoch_seed".into(),
            system_count: 24,
            empire_count: 3,
            use_static_test_map: false,
        };
        let mut world = new_world_v2(
            "room_p2_reload".into(),
            &spec,
            "星穹皇室".into(),
            "天工动力".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap();
        let cid = world.player_corp_id.clone();
        let orig_genesis = world.cosmos_genesis_id.clone();
        let orig_truth = world.cosmic_truth.clone();
        assert_eq!(world.law_epoch, 1);

        let snap_before = world.corps[&cid]
            .science
            .certified_snapshots
            .get("comp_gen0_thruster@r1")
            .cloned()
            .expect("gen0 snapshot present");
        assert_eq!(snap_before.law_epoch, 1);
        assert_eq!(snap_before.spec_revision, 1);

        // Simulate hot-reload where `cosmos/eval.lua` source changes (comment appended) -> `law_epoch` bumps 1 -> 2,
        // while `cosmos_genesis_id`, `cosmic_truth`, and ALL frozen assets remain 100% untouched!
        let mut modified_data = (*CompiledV2Data::official_base()).clone();
        if let Some(src) = modified_data.lua_sources.get_mut("cosmos/eval.lua") {
            src.push_str("\n-- hot_reload_epoch_bump_test\n");
        }
        let rules_clone = world.rules_cfg.clone();
        crate::v2::engine::update_runtime_bundle_v2(
            &mut world,
            std::sync::Arc::new(modified_data),
            crate::v2::policy_host::official_base_luts(),
            rules_clone,
        );

        assert_eq!(world.cosmos_genesis_id, orig_genesis, "lua-reload must NEVER change cosmos_genesis_id");
        assert_eq!(world.cosmic_truth, orig_truth, "lua-reload must NEVER reshuffle cosmic_truth mid-game");
        assert_eq!(world.law_epoch, 2, "modifying cosmos/eval.lua must bump law_epoch 1 -> 2");
        let snap_after = world.corps[&cid]
            .science
            .certified_snapshots
            .get("comp_gen0_thruster@r1")
            .cloned()
            .unwrap();
        assert_eq!(snap_after, snap_before, "Frozen certified snapshot must remain byte-for-byte immutable across hot-reload!");
    }

    #[test]
    fn p2_schedule_probe_idempotency_wreckage_cap_and_coverage_gate() {
        let spec = GalaxySpec {
            map_seed: "p2_probe_idem_wreck_seed".into(),
            system_count: 24,
            empire_count: 3,
            use_static_test_map: false,
        };
        let mut world = new_world_v2(
            "room_p2_idem".into(),
            &spec,
            "星穹皇室".into(),
            "天工动力".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap();
        let cid = world.player_corp_id.clone();
        let init_ext = world.ledger.cumulative_external_flow;

        // 1. Before probing `(5600, 5100)`, preview reports `has_cert_coverage == false`
        let p_before = preview_component_design(
            world.corps.get(&cid),
            ComponentCategory::Thruster,
            "plasma_pinch",
            MaterialFamily::Superalloy,
            "proc_standard",
            5_600,
            5_100,
        );
        assert!(!p_before.has_cert_coverage);

        // 2. Paid `ScheduleScienceProbe` charges exactly 35 Cr once and rejects duplicate idempotency_key!
        let bal0 = world.ledger.balance(&AccountId::Corp(cid.clone()));
        schedule_science_probe(
            &mut world,
            &cid,
            "magnetic_torch_propulsion",
            5_600,
            5_100,
            MaterialFamily::Superalloy,
            10_000,
            "idem_probe_001",
        )
        .unwrap();
        let bal1 = world.ledger.balance(&AccountId::Corp(cid.clone()));
        assert_eq!(bal0 - bal1, Milli::from_int(SCIENCE_PROBE_CASH_COST_TRADE));

        let dup_err = schedule_science_probe(
            &mut world,
            &cid,
            "magnetic_torch_propulsion",
            5_600,
            5_100,
            MaterialFamily::Superalloy,
            10_000,
            "idem_probe_001",
        );
        assert!(dup_err.is_err(), "duplicate idempotency_key must be rejected");
        assert_eq!(
            world.ledger.balance(&AccountId::Corp(cid.clone())),
            bal1,
            "duplicate probe must NOT double-charge cash!"
        );

        // 3. Within `<= 250 bp` of `(5600, 5100)` now has paid coverage!
        let p_after = preview_component_design(
            world.corps.get(&cid),
            ComponentCategory::Thruster,
            "plasma_pinch",
            MaterialFamily::Superalloy,
            "proc_standard",
            5_750,
            5_200,
        );
        assert!(p_after.has_cert_coverage, "point within <= 250 bp of paid ok probe must satisfy coverage");

        // 4. Wreckage observation weight strictly caps at 15_000 bp (6 * 2_500 bp -> 7th returns false!)
        for k in 0..6 {
            assert!(
                record_wreckage_science_observation(
                    &mut world,
                    &cid,
                    "enemy_bp_hash_x",
                    "heavy_naval_ordnance",
                    6_200 + k * 50,
                    5_000,
                    MaterialFamily::Superalloy,
                    12_000,
                ),
                "wreckage sample #{k} below 15_000 bp cap should succeed"
            );
        }
        assert!(
            !record_wreckage_science_observation(
                &mut world,
                &cid,
                "enemy_bp_hash_x",
                "heavy_naval_ordnance",
                6_600,
                5_000,
                MaterialFamily::Superalloy,
                12_000,
            ),
            "7th wreckage sample exceeding 15_000 bp cap MUST be rejected!"
        );

        assert_eq!(world.ledger.cumulative_external_flow, init_ext);
        world.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn duane_telemetry_with_bundle_honors_json_weight_override() {
        let base_data = CompiledV2Data::official_base();
        let base_luts = policy_host::official_base_luts();
        let mut book_base = init_corp_science_with_data("duane_override_seed", &base_data);
        let mut book_mod = book_base.clone();

        let comp_id = "comp_custom_duane_test".to_string();
        let mut template = book_base.components["comp_gen0_thruster"].clone();
        template.id = comp_id.clone();
        template.is_baseline_gen0 = false;
        template.predicted_specs.reliability_bp = 7_500;
        template.measured_specs = None;
        book_base.components.insert(comp_id.clone(), template.clone());
        book_mod.components.insert(comp_id.clone(), template);

        let tel = ComponentReliabilityTelemetry {
            initial_teething_rel_bp: 7_500,
            target_mature_rel_bp: 9_600,
            current_matured_rel_bp: 7_500,
            bench_test_cycles: 0,
            sea_trial_cycles: 0,
            combat_stress_cycles: 0,
            fleet_operating_part_months: 0,
        };
        book_base.reliability_telemetry.insert(comp_id.clone(), tel.clone());
        book_mod.reliability_telemetry.insert(comp_id.clone(), tel);

        // Increase `sea_trial_cycle_weight` from 28 -> 240 in a modified Layer-1 data bundle.
        let mut mod_data = (*base_data).clone();
        mod_data.maintenance_and_reliability.duane_reliability.sea_trial_cycle_weight = 240;

        let rel_base = record_component_operating_telemetry_with_bundle(
            &mut book_base,
            &base_data,
            &base_luts,
            &comp_id,
            1,
            0,
            0,
        )
        .unwrap();
        let rel_mod = record_component_operating_telemetry_with_bundle(
            &mut book_mod,
            &mod_data,
            &base_luts,
            &comp_id,
            1,
            0,
            0,
        )
        .unwrap();
        assert!(
            rel_mod > rel_base + 500,
            "Overriding duane_reliability.sea_trial_cycle_weight (28 -> 240) must significantly raise matured reliability: base={rel_base} vs mod={rel_mod}"
        );
    }
}

