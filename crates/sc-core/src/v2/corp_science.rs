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

use sc_v2_data::ops::fitting::{
    refit_domain_model_with_cfg, FittedDomainModel, FittingConfig, Observation, ObservationPool,
    RecommendedProbe, SliceContext, SliceCurveProjection, FAILURE_OK, SOURCE_BENCH,
    SOURCE_SEA_TRIAL, SOURCE_WRECKAGE,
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
    PatentPolicy, PatentRecordV2, PendingDailyScienceObsV2, PendingObsKindV2, PhysicsDomain,
    PhysicsLawState, StagedBenchOutcomeV2, WorldV2,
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

/// Fixed topological order of the 7 canonical future physics domains (`data/v2/physics/domains.json`).
pub const CANONICAL_COSMIC_DOMAINS: [&str; 7] = [
    "keel_gravity_materials",
    "thermal_superconductors",
    "magnetic_torch_propulsion",
    "fire_control_supercomputing",
    "heavy_naval_ordnance",
    "closed_loop_biosphere",
    "spacetime_fold_and_comms",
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
        "spacetime_fold_and_comms" => "空间折越与亚空间通讯",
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
        TechFrontier::SpaceFoldAndComms => "spacetime_fold_and_comms",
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
        "spacetime_fold_and_comms" => Some(TechFrontier::SpaceFoldAndComms),
        _ => None,
    }
}

pub fn physics_domain_for_cosmic_domain(domain_id: &str) -> PhysicsDomain {
    match domain_id {
        "keel_gravity_materials" => PhysicsDomain::FusionEnergetics,
        "thermal_superconductors" | "closed_loop_biosphere" => PhysicsDomain::RadiativeThermo,
        "magnetic_torch_propulsion" | "heavy_naval_ordnance" => PhysicsDomain::Magnetoplasma,
        "fire_control_supercomputing" | "spacetime_fold_and_comms" => PhysicsDomain::Electrodynamics,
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
        staged_bench_outcomes: BTreeMap::new(),
        pending_daily_observations: Vec::new(),
        active_probes: Vec::new(),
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

#[inline]
fn sci_val<'a>(
    data: &'a CompiledV2Data,
    luts: Option<&'a BakedLutBank>,
    lut_suffix: &str,
    data_suffix: &str,
) -> Option<&'a serde_json::Value> {
    let lut_ptr = format!("/science_daily{lut_suffix}");
    let data_ptr = format!("/physics/subtypes_and_fitting{data_suffix}");
    luts.and_then(|l| l.rule_at(&lut_ptr))
        .or_else(|| data.section(&data_ptr))
}

#[inline]
fn sci_i64(
    data: &CompiledV2Data,
    luts: Option<&BakedLutBank>,
    suffix: &str,
    fallback: i64,
) -> i64 {
    sci_val(data, luts, suffix, suffix)
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(fallback)
}

#[inline]
fn opt_luts_for_data(data: &CompiledV2Data) -> Option<std::sync::Arc<BakedLutBank>> {
    if data.bundle_hash == CompiledV2Data::official_base_static().bundle_hash {
        Some(policy_host::official_base_luts())
    } else {
        None
    }
}

#[inline]
fn trunc_div_i64(a: i64, b: i64) -> i64 {
    if b == 0 {
        0
    } else {
        a / b
    }
}

#[derive(Debug, Clone)]
struct LawPriorEval {
    estimated_sweet_spot_bp: i64,
    uncertainty_band_bp: u32,
    estimated_safe_intensity_bp: i64,
    law_yield_bp: i64,
    curve_points: Vec<LawCurveSampleView>,
}

fn lookup_process_val<'a>(
    data: &'a CompiledV2Data,
    luts: Option<&'a BakedLutBank>,
    process_id: &str,
) -> Option<&'a serde_json::Value> {
    if !process_id.is_empty() {
        let p = format!("/processes/{process_id}");
        if let Some(v) = sci_val(data, luts, &p, &p) {
            return Some(v);
        }
    }
    sci_val(data, luts, "/processes/proc_standard", "/processes/proc_standard")
}

fn compute_sweet_spot_bp_baked(
    data: &CompiledV2Data,
    luts: Option<&BakedLutBank>,
    domain_index: i64,
    best_sample_tuning_bp: Option<u16>,
) -> i64 {
    let min_bp = sci_i64(data, luts, "/law_and_spec_curves/sweet_spot_min_bp", 1_500);
    let max_bp = sci_i64(data, luts, "/law_and_spec_curves/sweet_spot_max_bp", 9_200);
    if let Some(best) = best_sample_tuning_bp {
        return i64::from(best).clamp(min_bp, max_bp);
    }
    let base_bp = sci_i64(data, luts, "/law_and_spec_curves/sweet_spot_prior_base_bp", 5_200);
    let step_bp = sci_i64(data, luts, "/law_and_spec_curves/sweet_spot_prior_step_bp", 350);
    let prior_min = sci_i64(data, luts, "/law_and_spec_curves/sweet_spot_prior_min_bp", 2_000);
    (base_bp + domain_index * step_bp).clamp(prior_min, max_bp)
}

fn compute_safe_intensity_bp_baked(
    data: &CompiledV2Data,
    luts: Option<&BakedLutBank>,
    mat_char_bp: u32,
    process_id: &str,
) -> i64 {
    let proc_bonus = lookup_process_val(data, luts, process_id)
        .and_then(|v| v.get("safe_intensity_bonus_bp"))
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(0);
    let char_bp = i64::from(mat_char_bp).clamp(0, 10_000);
    let base = sci_i64(data, luts, "/law_and_spec_curves/safe_intensity_base_bp", 5_200);
    let pct = sci_i64(data, luts, "/law_and_spec_curves/safe_intensity_char_pct", 35);
    let min_bp = sci_i64(data, luts, "/law_and_spec_curves/safe_intensity_min_bp", 4_500);
    let max_bp = sci_i64(data, luts, "/law_and_spec_curves/safe_intensity_max_bp", 9_800);
    (base + (char_bp * pct).div_euclid(100) + proc_bonus).clamp(min_bp, max_bp)
}

fn compute_prior_law_yield_bp_baked(
    data: &CompiledV2Data,
    luts: Option<&BakedLutBank>,
    sweet_bp: i64,
    intensity_bp: i64,
    tuning_bp: i64,
) -> i64 {
    use sc_v2_data::ops::math as v2math;

    let min_inten = sci_i64(data, luts, "/law_and_spec_curves/law_yield_min_inten_bp", 1_800);
    let inten = intensity_bp.clamp(min_inten, 10_000);
    let tune = tuning_bp.clamp(0, 10_000);

    let eff_floor = sci_i64(data, luts, "/law_and_spec_curves/law_yield_eff_floor_bp", 2_000);
    let eff_inten = eff_floor.max(inten);
    let base_gain_c = sci_i64(data, luts, "/law_and_spec_curves/law_yield_base_gain_bp", 9_200);
    let lin_pct = sci_i64(data, luts, "/law_and_spec_curves/law_yield_linear_pct", 22);
    let sqrt_mult = sci_i64(data, luts, "/law_and_spec_curves/law_yield_sqrt_mult", 16);
    let slope_bp = sci_i64(data, luts, "/law_and_spec_curves/law_yield_slope_bp", 10_000);

    let base_gain = base_gain_c
        + ((eff_inten - eff_floor) * lin_pct).div_euclid(100)
        + v2math::isqrt_i64(eff_inten) * sqrt_mult;
    let scaled_gain = v2math::mul_div_round(base_gain, slope_bp, 10_000);

    let diff = (tune - sweet_bp).abs();
    let res_peak = sci_i64(data, luts, "/law_and_spec_curves/law_yield_res_peak_bp", 10_200);
    let quad_div = sci_i64(data, luts, "/law_and_spec_curves/law_yield_res_quad_div", 14_000).max(1);
    let lin_div = sci_i64(data, luts, "/law_and_spec_curves/law_yield_res_lin_div", 16).max(1);
    let res_min = sci_i64(data, luts, "/law_and_spec_curves/law_yield_res_min_bp", 6_800);
    let res_raw = res_peak - ((diff * diff).div_euclid(quad_div)) - (diff.div_euclid(lin_div));
    let res_mult_bp = res_raw.clamp(res_min, res_peak);

    let knee = sci_i64(data, luts, "/law_and_spec_curves/law_yield_knee_bp", 7_200);
    let over_knee = (inten - knee).max(0);
    let knee_turb_bp = if over_knee > 0 {
        let turb_max = sci_i64(data, luts, "/law_and_spec_curves/law_yield_turb_max_bp", 2_800);
        let turb_off = sci_i64(data, luts, "/law_and_spec_curves/law_yield_turb_offset_bp", 400);
        let turb_div = sci_i64(data, luts, "/law_and_spec_curves/law_yield_turb_div", 2_400).max(1);
        turb_max.min((over_knee * (diff + turb_off)).div_euclid(turb_div))
    } else {
        0
    };

    let raw_yield = v2math::mul_div_round(scaled_gain, res_mult_bp, 10_000) - knee_turb_bp;
    let y_min = sci_i64(data, luts, "/law_and_spec_curves/law_yield_min_bp", 3_000);
    let y_max = sci_i64(data, luts, "/law_and_spec_curves/law_yield_max_bp", 16_800);
    raw_yield.clamp(y_min, y_max)
}

#[allow(clippy::too_many_arguments)]
fn eval_law_prior_baked(
    data: &CompiledV2Data,
    luts: Option<&BakedLutBank>,
    law: Option<&PhysicsLawState>,
    mat_char_bp: u32,
    process_id: &str,
    intensity_bp: u16,
    tuning_bp: u16,
    include_curve: bool,
) -> LawPriorEval {
    use sc_v2_data::ops::math as v2math;

    let (dom_idx, fit_bp, best_opt) = match law {
        Some(l) => (
            l.domain.index() as i64,
            l.fit_precision_bp,
            l.samples
                .iter()
                .max_by_key(|s| (s.measured_yield_bp, s.day))
                .map(|s| s.tuning_bp),
        ),
        None => (0, 3_000, None),
    };
    let sweet = compute_sweet_spot_bp_baked(data, luts, dom_idx, best_opt);
    let fit_clamped = i64::from(fit_bp).clamp(0, 10_000);
    let band_min = sci_i64(data, luts, "/law_and_spec_curves/uncertainty_band_min_bp", 50);
    let band_pct = sci_i64(data, luts, "/law_and_spec_curves/uncertainty_band_pct", 26);
    let band = band_min.max(((10_000 - fit_clamped) * band_pct).div_euclid(100));
    let safe_inten = compute_safe_intensity_bp_baked(data, luts, mat_char_bp, process_id);
    let y_bp = compute_prior_law_yield_bp_baked(
        data,
        luts,
        sweet,
        i64::from(intensity_bp),
        i64::from(tuning_bp),
    );

    let mut pts = Vec::new();
    if include_curve {
        let x_start = sci_i64(data, luts, "/law_and_spec_curves/curve_view_x_start_bp", 2_000);
        let x_end = sci_i64(data, luts, "/law_and_spec_curves/curve_view_x_end_bp", 10_000);
        let x_step = sci_i64(data, luts, "/law_and_spec_curves/curve_view_x_step_bp", 500).max(1);
        let reg_base = sci_i64(data, luts, "/law_and_spec_curves/curve_view_regime_base_bp", 7_000);
        let reg_pct = sci_i64(data, luts, "/law_and_spec_curves/curve_view_regime_x_pct", 60);
        let min_lo = sci_i64(data, luts, "/law_and_spec_curves/curve_view_min_lower_bp", 3_000);
        let mut x = x_start;
        while x <= x_end {
            let pred = compute_prior_law_yield_bp_baked(data, luts, sweet, x, sweet);
            let regime_scale_bp = reg_base + (x * reg_pct).div_euclid(100);
            let local_err = v2math::mul_div_round(band, regime_scale_bp, 10_000);
            pts.push(LawCurveSampleView {
                intensity_bp: x.clamp(0, u16::MAX as i64) as u16,
                predicted_yield_bp: pred,
                lower_bound_bp: min_lo.max(pred - local_err),
                upper_bound_bp: pred + local_err,
            });
            x += x_step;
        }
    }

    LawPriorEval {
        estimated_sweet_spot_bp: sweet,
        uncertainty_band_bp: band.max(0) as u32,
        estimated_safe_intensity_bp: safe_inten,
        law_yield_bp: y_bp,
        curve_points: pts,
    }
}

#[allow(clippy::too_many_arguments)]
fn eval_law_prior_with_bundle(
    data: &std::sync::Arc<CompiledV2Data>,
    luts: Option<&BakedLutBank>,
    law: Option<&PhysicsLawState>,
    mat_char_bp: u32,
    process_id: &str,
    intensity_bp: u16,
    tuning_bp: u16,
    include_curve: bool,
) -> LawPriorEval {
    if !policy_host::is_in_daily_sim_phase() {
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
        if let Ok(out) = policy_host::eval_data_lua_policy(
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
        ) {
            let mut pts = Vec::new();
            if include_curve {
                if let Some(arr) = out["curve_points"].as_array() {
                    for item in arr {
                        pts.push(LawCurveSampleView {
                            intensity_bp: item["intensity_bp"].as_u64().unwrap_or(2_000) as u16,
                            predicted_yield_bp: item["predicted_yield_bp"]
                                .as_i64()
                                .unwrap_or(10_000),
                            lower_bound_bp: item["lower_bound_bp"].as_i64().unwrap_or(3_000),
                            upper_bound_bp: item["upper_bound_bp"].as_i64().unwrap_or(13_000),
                        });
                    }
                }
            }
            return LawPriorEval {
                estimated_sweet_spot_bp: out["estimated_sweet_spot_bp"].as_i64().unwrap_or(5_200),
                uncertainty_band_bp: out["uncertainty_band_bp"].as_u64().unwrap_or(50) as u32,
                estimated_safe_intensity_bp: out["estimated_safe_intensity_bp"]
                    .as_i64()
                    .unwrap_or(6_500),
                law_yield_bp: out["law_yield_bp"].as_i64().unwrap_or(10_000),
                curve_points: pts,
            };
        }
    }
    eval_law_prior_baked(
        data,
        luts,
        law,
        mat_char_bp,
        process_id,
        intensity_bp,
        tuning_bp,
        include_curve,
    )
}

#[derive(Debug, Clone, Copy)]
struct BakedScienceGains {
    law_gain_bp: u32,
    mat_gain_bp: u32,
    next_law_fit_bp: u32,
    next_mat_char_bp: u32,
    next_mat_grade: u8,
    next_emp_fit_bp: u32,
}

fn evaluate_bench_or_probe_gains_baked(
    data: &CompiledV2Data,
    luts: Option<&BakedLutBank>,
    event_kind: &str,
    is_skunkworks: bool,
    law_fit_bp: u32,
    mat_char_bp: u32,
    prev_emp_fit_bp: u32,
) -> BakedScienceGains {
    let lr_i64 = |field: &str, fb: i64| -> i64 {
        sci_i64(data, luts, &format!("/lab_and_royalties/{field}"), fb)
    };
    let law_fit = i64::from(law_fit_bp).clamp(0, 10_000);
    let mat_char = i64::from(mat_char_bp).clamp(0, 10_000);
    let law_rem = 10_000 - law_fit;
    let mat_rem = 10_000 - mat_char;

    let (law_gain, mat_gain) = if event_kind == "bench" {
        let skunk_pct = if is_skunkworks {
            lr_i64("bench_skunkworks_gain_pct", 125)
        } else {
            100
        };
        let lg = law_rem.min(
            ((lr_i64("bench_law_base_gain_bp", 420)
                + law_rem.div_euclid(lr_i64("bench_law_rem_div", 8).max(1)))
                * skunk_pct)
                .div_euclid(100),
        );
        let mg = mat_rem.min(
            ((lr_i64("bench_mat_base_gain_bp", 380)
                + mat_rem.div_euclid(lr_i64("bench_mat_rem_div", 9).max(1)))
                * skunk_pct)
                .div_euclid(100),
        );
        (lg, mg)
    } else if event_kind == "probe" {
        let lg = law_rem.min(
            lr_i64("probe_law_base_gain_bp", 280)
                + law_rem.div_euclid(lr_i64("probe_law_rem_div", 12).max(1)),
        );
        let mg = mat_rem.min(
            lr_i64("probe_mat_base_gain_bp", 240)
                + mat_rem.div_euclid(lr_i64("probe_mat_rem_div", 14).max(1)),
        );
        (lg, mg)
    } else {
        let lg = law_rem.min(
            lr_i64("sea_trial_law_base_gain_bp", 360)
                + law_rem.div_euclid(lr_i64("sea_trial_law_rem_div", 10).max(1)),
        );
        (lg, 0)
    };

    let next_law = (law_fit + law_gain).clamp(0, 10_000) as u32;
    let next_mat = (mat_char + mat_gain).clamp(0, 10_000) as u32;
    let emp_boost = lr_i64("bench_emp_boost_base_bp", 2_600)
        + i64::from(next_law).div_euclid(lr_i64("bench_emp_boost_law_div", 3).max(1))
        + i64::from(next_mat).div_euclid(lr_i64("bench_emp_boost_mat_div", 4).max(1));
    let next_emp_fit = (i64::from(prev_emp_fit_bp) + emp_boost).clamp(0, 10_000) as u32;
    let next_grade = material_grade_for_bp_with_data(data, next_mat);

    BakedScienceGains {
        law_gain_bp: law_gain.max(0) as u32,
        mat_gain_bp: mat_gain.max(0) as u32,
        next_law_fit_bp: next_law,
        next_mat_char_bp: next_mat,
        next_mat_grade: next_grade,
        next_emp_fit_bp: next_emp_fit,
    }
}

/// Pure-integer sanitized cosmic observation evaluator matching `scripts/v2/cosmos/eval.lua::evaluate_sample`
/// bit-for-bit (`0` Lua VM calls, preserving 0-bit low-energy `x1_bp <= 6_000` side-channel isolation).
fn sample_cosmic_observation_from_truth_baked(
    data: &CompiledV2Data,
    luts: Option<&BakedLutBank>,
    truth: &CosmicLawTruth,
    req: &CosmosSampleRequest,
) -> ObservationOutcome {
    use sc_v2_data::ops::math as v2math;

    let tier = req.noise_tier.min(3);
    let default_sigma = match tier {
        0 => 60,
        1 => 160,
        2 => 340,
        _ => 520,
    };
    let sigma = luts
        .and_then(|l| l.rule_at(&format!("/science_daily/noise_sigma_by_tier/{tier}")))
        .and_then(serde_json::Value::as_i64)
        .or_else(|| {
            data.section(&format!("/physics/noise_tiers/{tier}"))
                .and_then(serde_json::Value::as_i64)
        })
        .unwrap_or(default_sigma);

    let (y_true, h_true, i_true, failure_code) =
        if let Some(dom) = truth.domains.get(&req.domain_id) {
            let x1 = req.x1_bp.clamp(0, 10_000);
            let x2 = req.x2_bp.clamp(0, 10_000);
            let mat_id = if req.material_id.is_empty() {
                "superalloy"
            } else {
                req.material_id.as_str()
            };

            let mut y_bp = 10_000 + v2math::mul_div_round(x1 - 2_400, dom.low_slope_bp, 36_000);
            let mut heat_bp = dom.base_heat_bp;
            let mut instab_bp = 120i64;
            let mut fail_code = 0u8;

            if x1 > 3_500 {
                let dm = x1 - 3_500;
                let dm2 = dm * dm;
                let m_ramp = v2math::mul_div_round(dm2, 10_000, dm2 + 360_000);
                let mid_rise = v2math::mul_div_round(dm2, 550, dm2 + 2_000_000);
                let mid_lor = v2math::lorentzian_2d_bp(
                    x1,
                    dom.mid_peak_x1_bp,
                    dom.mid_width_x1_bp,
                    x2,
                    dom.mid_peak_x2_bp,
                    dom.mid_width_x2_bp,
                );
                let mid_peak = v2math::mul_bp(v2math::mul_bp(dom.mid_gain_bp, mid_lor), m_ramp);
                y_bp += mid_rise + mid_peak;
                heat_bp += v2math::mul_div_round(dm.clamp(0, 2_500), 850, 2_500);
                instab_bp += v2math::mul_div_round(dm.clamp(0, 2_500), 300, 2_500);
            }

            if x1 > 6_000 {
                let dx = x1 - 6_000;
                let dx2 = dx * dx;
                let ramp_bp = v2math::mul_div_round(dx2, 10_000, dx2 + 360_000);

                let scale_bp = req.scale_bp.clamp(2_000, 35_000);
                let pol = dom.scale_polarity;
                let scale_shift = (pol * (scale_bp - 10_000)).div_euclid(25);
                let scale_amp_bp =
                    (10_000 + (pol * (scale_bp - 10_000)).div_euclid(12)).clamp(8_200, 12_200);
                let amp = v2math::mul_bp(dom.high_amp_bp, scale_amp_bp);

                let (delta_x1, delta_x2, therm_lim) = dom
                    .material_offsets
                    .get(mat_id)
                    .map(|m| (m.delta_x1_bp, m.delta_x2_bp, m.thermal_limit_bp))
                    .unwrap_or((0, 0, 9_000));
                let eff_x1 = x1 + delta_x1;
                let eff_x2 = x2 + delta_x2;

                let (mut delta_y, mut delta_heat, mut delta_instab) =
                    match dom.surface_family.as_str() {
                        "monotone_saturation" => {
                            let x_sat = v2math::sigmoid_alg_bp(
                                eff_x1,
                                dom.high_x1_bp + scale_shift,
                                900,
                            );
                            let x2_aln = 6_000
                                + v2math::mul_bp(
                                    4_000,
                                    v2math::lorentzian_1d_bp(
                                        eff_x2,
                                        dom.high_x2_bp,
                                        dom.high_width_x2_bp,
                                    ),
                                );
                            (
                                v2math::mul_bp(
                                    v2math::mul_bp(amp, v2math::mul_bp(x_sat, x2_aln)),
                                    ramp_bp,
                                ),
                                v2math::mul_bp(v2math::mul_div_round(dx, 1_400, 4_000), ramp_bp),
                                v2math::mul_bp(v2math::mul_div_round(dx, 750, 4_000), ramp_bp),
                            )
                        }
                        "power_cliff" => {
                            let eff_cliff = dom.cliff_x1_bp + scale_shift;
                            let x2_aln = 5_500
                                + v2math::mul_bp(
                                    4_500,
                                    v2math::lorentzian_1d_bp(
                                        eff_x2,
                                        dom.high_x2_bp,
                                        dom.high_width_x2_bp,
                                    ),
                                );
                            if eff_x1 <= eff_cliff {
                                let span = (eff_cliff - 6_000).max(600);
                                let prog_bp = v2math::mul_div_round(eff_x1 - 6_000, 10_000, span)
                                    .clamp(0, 10_000);
                                let pow_rise = v2math::pow_bp(10_000 + prog_bp, 13_000) - 10_000;
                                let shape_x1 = v2math::mul_div_round(pow_rise, 10_000, 14_623)
                                    .clamp(0, 10_000);
                                (
                                    v2math::mul_bp(
                                        v2math::mul_bp(amp, v2math::mul_bp(shape_x1, x2_aln)),
                                        ramp_bp,
                                    ),
                                    v2math::mul_bp(
                                        v2math::mul_div_round(prog_bp, 1_650, 10_000),
                                        ramp_bp,
                                    ),
                                    v2math::mul_bp(
                                        v2math::mul_div_round(
                                            v2math::mul_bp(prog_bp, prog_bp),
                                            900,
                                            10_000,
                                        ),
                                        ramp_bp,
                                    ),
                                )
                            } else {
                                let over = eff_x1 - eff_cliff;
                                let cliff_drop =
                                    v2math::mul_div_round(over, dom.cliff_severity_bp, 450);
                                if over > 200 {
                                    fail_code = 2;
                                }
                                (
                                    v2math::mul_bp(v2math::mul_bp(amp, x2_aln) - cliff_drop, ramp_bp),
                                    v2math::mul_bp(2_400 + over * 4, ramp_bp),
                                    v2math::mul_bp(3_400 + over * 5, ramp_bp),
                                )
                            }
                        }
                        "phase_step" => {
                            let eff_phase = dom.phase_x1_bp + scale_shift;
                            let step_x1 = v2math::sigmoid_alg_bp(eff_x1, eff_phase, 180);
                            let win_x2 = v2math::lorentzian_1d_bp(
                                eff_x2,
                                dom.phase_x2_bp,
                                dom.phase_width_x2_bp,
                            );
                            let phase_lock = v2math::mul_bp(step_x1, win_x2);
                            let pre_rise = v2math::mul_div_round(dx, 650, 4_000);
                            let off_win = v2math::mul_bp(step_x1, 10_000 - win_x2);
                            (
                                v2math::mul_bp(pre_rise + v2math::mul_bp(amp, phase_lock), ramp_bp),
                                v2math::mul_bp(
                                    v2math::mul_div_round(dx, 1_850, 4_000)
                                        - v2math::mul_bp(dom.phase_heat_drop_bp, phase_lock),
                                    ramp_bp,
                                ),
                                v2math::mul_bp(
                                    420 + v2math::mul_div_round(off_win, 2_600, 10_000),
                                    ramp_bp,
                                ),
                            )
                        }
                        _ => {
                            let eff_p2 = dom.high_x1_bp + scale_shift;
                            let valley_c1 = (eff_p2 - 1_250).clamp(6_400, 8_000);
                            let valley = v2math::lorentzian_1d_bp(eff_x1, valley_c1, 520);
                            let peak2 = v2math::lorentzian_2d_bp(
                                eff_x1,
                                eff_p2,
                                dom.high_width_x1_bp,
                                eff_x2,
                                dom.high_x2_bp,
                                dom.high_width_x2_bp,
                            );
                            let raw_twin = v2math::mul_bp(amp, peak2)
                                - v2math::mul_bp(v2math::mul_bp(amp, 2_200), valley);
                            (
                                v2math::mul_bp(raw_twin, ramp_bp),
                                v2math::mul_bp(
                                    v2math::mul_div_round(dx, 1_500, 4_000)
                                        + v2math::mul_bp(850, valley),
                                    ramp_bp,
                                ),
                                v2math::mul_bp(
                                    480 + v2math::mul_bp(1_600, valley)
                                        + v2math::mul_div_round(10_000 - peak2, 850, 10_000),
                                    ramp_bp,
                                ),
                            )
                        }
                    };

                let mut in_slot = 0u8;
                for edge in &truth.couplings {
                    if edge.dst_domain_id == req.domain_id {
                        in_slot += 1;
                        let u_val = match in_slot {
                            1 => req.u1_bp.clamp(0, 10_000),
                            2 => req.u2_bp.clamp(0, 10_000),
                            _ => 0,
                        };
                        let w = edge.weight_bp;
                        if w > 0 {
                            delta_y += v2math::mul_bp(
                                v2math::mul_bp(v2math::mul_div_round(w, u_val, 10_000), 3_200),
                                ramp_bp,
                            );
                            delta_heat -= v2math::mul_bp(
                                v2math::mul_div_round(w, u_val, 35_000),
                                ramp_bp,
                            );
                        } else if w < 0 {
                            let neg_w = -w;
                            delta_y -= v2math::mul_bp(
                                v2math::mul_div_round(neg_w, u_val, 35_000),
                                ramp_bp,
                            );
                            delta_heat += v2math::mul_bp(
                                v2math::mul_div_round(neg_w, u_val, 30_000),
                                ramp_bp,
                            );
                            delta_instab += v2math::mul_bp(
                                v2math::mul_div_round(neg_w, u_val, 40_000),
                                ramp_bp,
                            );
                        }
                    }
                }

                if x1 > therm_lim {
                    let over_t = x1 - therm_lim;
                    delta_heat += over_t * 3;
                    delta_instab += over_t * 4;
                    if over_t > 600 && fail_code == 0 {
                        fail_code = 1;
                    }
                }

                y_bp += delta_y;
                heat_bp += delta_heat;
                instab_bp += delta_instab;
            }

            if y_bp > 15_800 {
                let ov = y_bp - 15_800;
                y_bp = 15_800 + v2math::mul_div_round(ov, 1_000, ov + 1_000);
            }
            y_bp = y_bp.clamp(3_000, 16_800);
            heat_bp = heat_bp.clamp(5_000, 28_000);
            instab_bp = instab_bp.clamp(0, 10_000);

            if instab_bp >= 6_500 && fail_code == 0 {
                fail_code = 3;
            } else if heat_bp >= 16_500 && fail_code == 0 {
                fail_code = 1;
            }
            (y_bp, heat_bp, instab_bp, fail_code)
        } else {
            (10_000, 10_000, 0, 0)
        };

    let roll = req.noise_roll_bp.clamp(-10_000, 10_000);
    let y_noise = v2math::mul_bp(sigma, roll);
    let h_noise = y_noise.div_euclid(2);
    let i_noise = y_noise.div_euclid(3);

    ObservationOutcome {
        measured_y_bp: (y_true + y_noise).clamp(2_500, 17_500),
        measured_heat_bp: (h_true + h_noise).clamp(4_500, 29_000),
        measured_instability_bp: (i_true + i_noise).clamp(0, 10_000),
        noise_tier: tier,
        failure_code,
    }
}

/// Pre-compute and persist deterministic `ObservationOutcome` inside `corp.science.staged_bench_outcomes`
/// for all active `BenchTesting` components in `world` against `world.data().bundle_hash` (`B2`, `M1`).
pub fn refresh_pending_bench_outcomes_for_world(world: &mut WorldV2) {
    if policy_host::is_in_daily_sim_phase() {
        return;
    }
    let Ok(truth) = ensure_world_cosmic_truth(world) else {
        return;
    };
    let data = world.data_arc();
    let luts = world.runtime_luts.clone();
    let rng_secret = world.rng_secret.clone();
    let cosmos_genesis_id = world.cosmos_genesis_id.clone();
    let corp_ids: Vec<String> = world.corps.keys().cloned().collect();

    struct PendingJobMeta {
        corp_id: String,
        design_id: String,
        reserved_sample_seq: u64,
        revision: u16,
        intensity_bp: u16,
        tuning_bp: u16,
        material_idx: u8,
        process_id: String,
        truth_u1: i64,
        truth_u2: i64,
        noise_roll_bp: i64,
    }

    let mut pending: Vec<(PendingJobMeta, CosmosSampleRequest)> = Vec::new();
    for cid in &corp_ids {
        let active_jobs: Vec<(ComponentDesignV2, u64)> = {
            let Some(corp) = world.corps.get_mut(cid) else {
                continue;
            };
            ensure_corp_domain_states(&mut corp.science);
            corp.science.staged_bench_outcomes.retain(|comp_id, _| {
                corp.science
                    .components
                    .get(comp_id)
                    .is_some_and(|d| matches!(d.stage, ComponentDevStage::BenchTesting { .. }))
            });
            let active_comps: Vec<ComponentDesignV2> = corp
                .science
                .components
                .values()
                .filter(|d| matches!(d.stage, ComponentDevStage::BenchTesting { .. }))
                .cloned()
                .collect();
            let mut jobs = Vec::with_capacity(active_comps.len());
            for snap in active_comps {
                let cosmic_dom = cosmic_domain_for_category(snap.category);
                let existing_seq = corp
                    .science
                    .staged_bench_outcomes
                    .get(&snap.id)
                    .filter(|st| st.revision == snap.revision && st.reserved_sample_seq > 0)
                    .map(|st| st.reserved_sample_seq);
                let reserved_seq = if let Some(seq) = existing_seq {
                    if let Some(ds) = corp.science.domain_states.get_mut(cosmic_dom) {
                        ds.sample_seq = ds.sample_seq.max(seq);
                    }
                    seq
                } else {
                    let ds = corp.science.domain_states.get_mut(cosmic_dom).unwrap();
                    ds.sample_seq = ds.sample_seq.saturating_add(1);
                    ds.sample_seq
                };
                jobs.push((snap, reserved_seq));
            }
            jobs
        };

        for (snap, reserved_seq) in active_jobs {
            let cosmic_dom = cosmic_domain_for_category(snap.category);
            let mut rng = DetRng::from_parts(
                &rng_secret,
                "v2_sci_sample",
                hash_sample_seed(cid, cosmic_dom, reserved_seq),
            );
            let noise_roll_bp = rng.range_i64(-10_000, 10_000);
            let (truth_u1, truth_u2) =
                truth_coupling_inputs_for_eval(world, &truth, cid, cosmic_dom);
            let req = CosmosSampleRequest {
                domain_id: cosmic_dom.to_string(),
                x1_bp: snap.intensity_bp as i64,
                x2_bp: snap.tuning_bp as i64,
                scale_bp: 10_000,
                material_id: material_slug(snap.material_family).to_string(),
                u1_bp: truth_u1,
                u2_bp: truth_u2,
                noise_roll_bp,
                noise_tier: 1,
            };
            let meta = PendingJobMeta {
                corp_id: cid.clone(),
                design_id: snap.id,
                reserved_sample_seq: reserved_seq,
                revision: snap.revision,
                intensity_bp: snap.intensity_bp,
                tuning_bp: snap.tuning_bp,
                material_idx: snap.material_family.index() as u8,
                process_id: snap.process_id,
                truth_u1,
                truth_u2,
                noise_roll_bp,
            };
            pending.push((meta, req));
        }
    }

    if pending.is_empty() {
        return;
    }

    let reqs: Vec<CosmosSampleRequest> = pending.iter().map(|(_, r)| r.clone()).collect();
    let outcomes = policy_host::sample_cosmic_observations_batch_transient(&data, &truth, &reqs)
        .unwrap_or_else(|_| {
            reqs.iter()
                .map(|r| {
                    sample_cosmic_observation_from_truth_baked(&data, luts.as_deref(), &truth, r)
                })
                .collect()
        });

    for ((meta, _), outcome) in pending.into_iter().zip(outcomes.into_iter()) {
        if let Some(corp) = world.corps.get_mut(&meta.corp_id) {
            corp.science.staged_bench_outcomes.insert(
                meta.design_id,
                StagedBenchOutcomeV2 {
                    bundle_hash: data.bundle_hash.clone(),
                    cosmos_genesis_id: cosmos_genesis_id.clone(),
                    reserved_sample_seq: meta.reserved_sample_seq,
                    revision: meta.revision,
                    intensity_bp: meta.intensity_bp,
                    tuning_bp: meta.tuning_bp,
                    material_idx: meta.material_idx,
                    process_id: meta.process_id,
                    truth_u1: meta.truth_u1,
                    truth_u2: meta.truth_u2,
                    noise_roll_bp: meta.noise_roll_bp,
                    outcome,
                },
            );
        }
    }
}

/// Strictly empirical or classical-prior estimated sweet-spot tuning coordinate (`0..=10_000 bp`).
/// ZERO reads of hidden `law.true_sweet_spot_bp`!
pub fn estimated_law_sweet_spot_bp_with_data(
    data: &std::sync::Arc<CompiledV2Data>,
    law: &PhysicsLawState,
) -> i64 {
    let luts = opt_luts_for_data(data);
    eval_law_prior_with_bundle(
        data,
        luts.as_deref(),
        Some(law),
        3_800,
        "proc_standard",
        2_400,
        5_000,
        false,
    )
    .estimated_sweet_spot_bp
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
            let lo = sci_i64(data, luts, "/law_and_spec_curves/sweet_spot_min_bp", 1_500);
            let hi = sci_i64(data, luts, "/law_and_spec_curves/sweet_spot_max_bp", 9_200);
            return best_x2.clamp(lo, hi);
        }
    }
    let dom = physics_domain_for_cosmic_domain(domain_id);
    science
        .physics_laws
        .get(&dom)
        .map(|l| {
            eval_law_prior_with_bundle(
                data,
                luts,
                Some(l),
                3_800,
                "proc_standard",
                2_400,
                5_000,
                false,
            )
            .estimated_sweet_spot_bp
        })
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
    let luts = opt_luts_for_data(data);
    eval_law_prior_with_bundle(
        data,
        luts.as_deref(),
        Some(law),
        3_800,
        "proc_standard",
        2_400,
        5_000,
        false,
    )
    .uncertainty_band_bp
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
    let luts = opt_luts_for_data(data);
    eval_law_prior_with_bundle(
        data,
        luts.as_deref(),
        None,
        mat.characterization_bp,
        process_id,
        2_400,
        5_000,
        false,
    )
    .estimated_safe_intensity_bp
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
    let luts = opt_luts_for_data(data);
    eval_law_prior_with_bundle(
        data,
        luts.as_deref(),
        Some(law),
        3_800,
        "proc_standard",
        intensity_bp,
        tuning_bp,
        false,
    )
    .law_yield_bp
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
    let luts = opt_luts_for_data(data);
    eval_law_prior_with_bundle(
        data,
        luts.as_deref(),
        Some(law),
        3_800,
        "proc_standard",
        2_400,
        5_000,
        true,
    )
    .curve_points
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

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct EvalSpecsCacheKey {
    category: ComponentCategory,
    subtype: String,
    material_family: MaterialFamily,
    process_id: String,
    intensity_bp: u16,
    tuning_bp: u16,
    law_fit_bp: u32,
    best_sample_opt: Option<u16>,
    mat_char_bp: u32,
    fitted_pred_opt: Option<i64>,
    outcome: Option<(i64, i64, i64, u8)>,
}

struct ThreadEvalSpecsCache {
    bundle_hash: String,
    entries: BTreeMap<EvalSpecsCacheKey, ComponentSpecsV2>,
}

impl ThreadEvalSpecsCache {
    const MAX_ENTRIES: usize = 1024;
    const fn new() -> Self {
        Self {
            bundle_hash: String::new(),
            entries: BTreeMap::new(),
        }
    }
}

thread_local! {
    static EVAL_SPECS_LUA_CACHE: std::cell::RefCell<ThreadEvalSpecsCache> =
        const { std::cell::RefCell::new(ThreadEvalSpecsCache::new()) };
}

/// Core pure-integer subsystem specification synthesizer consuming Lua-baked `science_daily`
/// engineering formulas & BOM tables (`0` daily Lua VM calls, 100% bit-exact parity with `component_and_lab.lua`).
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
    evaluate_component_specs_from_parts(
        data,
        luts,
        &science.physics_laws,
        &science.materials,
        &science.domain_states,
        category,
        subtype,
        material_family,
        process_id,
        intensity_bp,
        tuning_bp,
        outcome,
    )
}

#[allow(clippy::too_many_arguments)]
fn evaluate_component_specs_from_parts(
    data: &std::sync::Arc<CompiledV2Data>,
    luts: Option<&BakedLutBank>,
    physics_laws: &BTreeMap<PhysicsDomain, PhysicsLawState>,
    materials: &BTreeMap<MaterialFamily, MaterialScienceState>,
    domain_states: &BTreeMap<String, DomainObservationState>,
    category: ComponentCategory,
    subtype: &str,
    material_family: MaterialFamily,
    process_id: &str,
    intensity_bp: u16,
    tuning_bp: u16,
    outcome: Option<&ObservationOutcome>,
) -> ComponentSpecsV2 {
    use sc_v2_data::ops::math as v2math;

    let fallback_luts = if luts.is_none() {
        opt_luts_for_data(data)
    } else {
        None
    };
    let eff_luts = luts.or(fallback_luts.as_deref());

    let law_dom = category.governing_law();
    let cosmic_dom = cosmic_domain_for_category(category);
    let init_law_fit = sci_i64(
        data,
        eff_luts,
        "/fees_and_gates/init_law_fit_precision_bp",
        3_000,
    ) as u32;
    let init_mat_char = sci_i64(
        data,
        eff_luts,
        "/fees_and_gates/init_material_char_bp",
        3_800,
    ) as u32;
    let (law_fit_bp, best_sample_opt) = match physics_laws.get(&law_dom) {
        Some(l) => (
            l.fit_precision_bp,
            l.samples
                .iter()
                .max_by_key(|s| (s.measured_yield_bp, s.day))
                .map(|s| s.tuning_bp),
        ),
        None => (init_law_fit, None),
    };
    let mat_char_bp = materials
        .get(&material_family)
        .map_or(init_mat_char, |m| m.characterization_bp);

    let min_inten = sci_i64(data, eff_luts, "/law_and_spec_curves/law_yield_min_inten_bp", 1_800);
    let inten = i64::from(intensity_bp).clamp(min_inten, 10_000);
    let tune = i64::from(tuning_bp).clamp(0, 10_000);

    let fitted_pred_opt = if outcome.is_none() {
        domain_states.get(cosmic_dom).and_then(|ds| {
            if ds.fitted.n_ok_observations > 0 {
                let fit_cfg = FittingConfig::from_bundle(data, eff_luts);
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

    if !policy_host::is_in_daily_sim_phase() {
        let cache_key = EvalSpecsCacheKey {
            category,
            subtype: subtype.to_owned(),
            material_family,
            process_id: process_id.to_owned(),
            intensity_bp,
            tuning_bp,
            law_fit_bp,
            best_sample_opt,
            mat_char_bp,
            fitted_pred_opt,
            outcome: outcome.map(|o| {
                (
                    o.measured_y_bp,
                    o.measured_heat_bp,
                    o.measured_instability_bp,
                    o.failure_code,
                )
            }),
        };
        if let Some(cached) = EVAL_SPECS_LUA_CACHE.with(|c| {
            let guard = c.borrow();
            if guard.bundle_hash == data.bundle_hash {
                guard.entries.get(&cache_key).cloned()
            } else {
                None
            }
        }) {
            return cached;
        }
        if let Ok(lua_out) = policy_host::eval_data_lua_policy(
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
        ) {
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
            let result = ComponentSpecsV2 {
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
                innovation_score_bp: lua_out["innovation_score_bp"].as_u64().unwrap_or(10_000)
                    as u32,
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
            };
            EVAL_SPECS_LUA_CACHE.with(|c| {
                let mut guard = c.borrow_mut();
                if guard.bundle_hash != data.bundle_hash {
                    guard.entries.clear();
                    guard.bundle_hash.clear();
                    guard.bundle_hash.push_str(&data.bundle_hash);
                } else if guard.entries.len() >= ThreadEvalSpecsCache::MAX_ENTRIES {
                    guard.entries.clear();
                }
                guard.entries.insert(cache_key, result.clone());
            });
            return result;
        }
    }

    let y_min = sci_i64(data, eff_luts, "/law_and_spec_curves/law_yield_min_bp", 3_000);
    let y_max = sci_i64(data, eff_luts, "/law_and_spec_curves/law_yield_max_bp", 16_800);
    let yield_bp = if let Some(out) = outcome {
        out.measured_y_bp.clamp(y_min, y_max)
    } else if let Some(fy) = fitted_pred_opt {
        fy.clamp(y_min, y_max)
    } else {
        let sweet =
            compute_sweet_spot_bp_baked(data, eff_luts, law_dom.index() as i64, best_sample_opt);
        compute_prior_law_yield_bp_baked(data, eff_luts, sweet, inten, tune)
    };

    let cat_key = category_slug(category);
    let cat_path = format!("/subtypes/{cat_key}");
    let cat_tbl = sci_val(data, eff_luts, &cat_path, &cat_path)
        .or_else(|| sci_val(data, eff_luts, "/subtypes/thruster", "/subtypes/thruster"));
    let def_sub = cat_tbl
        .and_then(|t| t.get("default_subtype"))
        .and_then(serde_json::Value::as_str)
        .unwrap_or("ion_hall");
    let req_sub_raw = if subtype.is_empty() { def_sub } else { subtype };
    let resolved_sub = cat_tbl
        .and_then(|t| t.get("aliases"))
        .and_then(|a| a.get(req_sub_raw))
        .and_then(serde_json::Value::as_str)
        .unwrap_or(req_sub_raw);
    let entry = cat_tbl
        .and_then(|t| t.get("entries"))
        .and_then(|e| e.get(resolved_sub).or_else(|| e.get(def_sub)));

    let proc_val = lookup_process_val(data, eff_luts, process_id);
    let proc_i64 = |field: &str, fb: i64| -> i64 {
        proc_val
            .and_then(|v| v.get(field))
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(fb)
    };

    let mat_char = i64::from(mat_char_bp).clamp(0, 10_000);
    let law_fit = i64::from(law_fit_bp).clamp(0, 10_000);
    let safe_ceil = compute_safe_intensity_bp_baked(data, eff_luts, mat_char_bp, process_id);
    let over_stress = (inten - safe_ceil).max(0);

    let fam_mass_pct = if material_family == MaterialFamily::Nanocomposite {
        sci_i64(data, eff_luts, "/law_and_spec_curves/nanocomposite_mass_bonus_pct", 18)
    } else {
        sci_i64(data, eff_luts, "/law_and_spec_curves/other_material_mass_bonus_pct", 10)
    };
    let fam_mass_bonus = (mat_char * fam_mass_pct).div_euclid(100);
    let min_eff_mass = sci_i64(data, eff_luts, "/law_and_spec_curves/min_eff_mass_bp", 6_200);
    let eff_mass_bp = min_eff_mass.max(proc_i64("mass_bp", 10_000) - fam_mass_bonus);

    let min_eff_perf = sci_i64(data, eff_luts, "/law_and_spec_curves/min_eff_perf_bp", 4_000);
    let max_eff_perf = sci_i64(data, eff_luts, "/law_and_spec_curves/max_eff_perf_bp", 18_500);
    let scale_val = |base: i64, bp: i64| -> i64 { v2math::mul_div_round(base, bp, 10_000) };
    let eff_perf_bp =
        scale_val(yield_bp, proc_i64("perf_bp", 10_000)).clamp(min_eff_perf, max_eff_perf);

    let sh_num = sci_i64(data, eff_luts, "/law_and_spec_curves/stress_heat_num", 3);
    let sh_den = sci_i64(data, eff_luts, "/law_and_spec_curves/stress_heat_den", 2).max(1);
    let stress_heat_mult_bp = 10_000 + (over_stress * sh_num).div_euclid(sh_den);
    let base_heat_term = if let Some(out) = outcome {
        let h_min = sci_i64(data, eff_luts, "/law_and_spec_curves/obs_heat_min_bp", 5_000);
        let h_max = sci_i64(data, eff_luts, "/law_and_spec_curves/obs_heat_max_bp", 28_000);
        out.measured_heat_bp.clamp(h_min, h_max)
    } else {
        let ph_base = sci_i64(data, eff_luts, "/law_and_spec_curves/prior_heat_base_bp", 8_200);
        let ph_pct = sci_i64(data, eff_luts, "/law_and_spec_curves/prior_heat_inten_pct", 36);
        ph_base + (inten * ph_pct).div_euclid(100)
    };
    let eff_heat_bp = scale_val(
        scale_val(base_heat_term, proc_i64("heat_bp", 10_000)),
        stress_heat_mult_bp,
    );

    let base_rel = sci_i64(data, eff_luts, "/law_and_spec_curves/base_rel_const_bp", 7_900)
        + (mat_char * sci_i64(data, eff_luts, "/law_and_spec_curves/base_rel_mat_pct", 11))
            .div_euclid(100)
        + (law_fit * sci_i64(data, eff_luts, "/law_and_spec_curves/base_rel_law_pct", 8))
            .div_euclid(100)
        + proc_i64("rel_delta_bp", 0);
    let sr_num = sci_i64(data, eff_luts, "/law_and_spec_curves/stress_rel_pen_num", 4);
    let sr_den = sci_i64(data, eff_luts, "/law_and_spec_curves/stress_rel_pen_den", 5).max(1);
    let stress_rel_pen = (over_stress * sr_num).div_euclid(sr_den);
    let obs_instab_pen = if let Some(out) = outcome {
        let inst_floor =
            sci_i64(data, eff_luts, "/law_and_spec_curves/obs_instab_rel_floor_bp", 1_200);
        let inst_num = sci_i64(data, eff_luts, "/law_and_spec_curves/obs_instab_rel_num", 2);
        let inst_den = sci_i64(data, eff_luts, "/law_and_spec_curves/obs_instab_rel_den", 5).max(1);
        let instab = (out.measured_instability_bp - inst_floor).max(0);
        let inst_pen = (instab * inst_num).div_euclid(inst_den);
        let fail_pen = if out.failure_code != 0 {
            sci_i64(data, eff_luts, "/law_and_spec_curves/obs_failure_rel_pen_bp", 1_800)
        } else {
            0
        };
        inst_pen + fail_pen
    } else {
        0
    };
    let min_rel = sci_i64(data, eff_luts, "/law_and_spec_curves/min_component_rel_bp", 4_500);
    let max_rel = sci_i64(data, eff_luts, "/law_and_spec_curves/max_component_rel_bp", 9_920);
    let mut reliability_bp = (base_rel - stress_rel_pen - obs_instab_pen).clamp(min_rel, max_rel);

    let entry_opt_i64 = |field: &str| -> Option<i64> {
        entry
            .and_then(|e| e.get(field))
            .and_then(serde_json::Value::as_i64)
    };
    if let Some(sub_rel) = entry_opt_i64("reliability_sub_bp") {
        reliability_bp = (reliability_bp - sub_rel).max(0);
    }

    let eval_scaled_entry = |scaled_field: &str| -> Option<i64> {
        let sc = entry.and_then(|e| e.get(scaled_field))?;
        let b = sc.get("base")?.as_i64()?;
        let lo = sc.get("min")?.as_i64()?;
        let hi = sc.get("max")?.as_i64()?;
        Some(scale_val(b, eff_perf_bp).clamp(lo, hi))
    };

    let mass_milli = scale_val(entry_opt_i64("mass_milli").unwrap_or(10_000), eff_mass_bp);
    let thrust_milli = entry_opt_i64("thrust_milli").map_or(0, |v| scale_val(v, eff_perf_bp));
    let isp_milli = entry_opt_i64("isp_milli").map_or(0, |v| scale_val(v, eff_perf_bp));
    let power_gen_milli = entry_opt_i64("power_gen_milli").map_or(0, |v| scale_val(v, eff_perf_bp));
    let mut power_draw_milli = entry_opt_i64("power_draw_milli").unwrap_or(0);
    if let Some(div) = entry_opt_i64("power_draw_inten_div").filter(|&d| d > 0) {
        let pd_bp =
            entry_opt_i64("power_draw_inten_base_bp").unwrap_or(8_500) + trunc_div_i64(inten, div);
        power_draw_milli = scale_val(power_draw_milli, pd_bp);
    }
    let heat_gen_milli = entry_opt_i64("heat_gen_milli").map_or(0, |v| scale_val(v, eff_heat_bp));
    let heat_diss_milli = entry_opt_i64("heat_diss_milli").map_or(0, |v| scale_val(v, eff_perf_bp));
    let armor_milli = entry_opt_i64("armor_milli").map_or(0, |v| scale_val(v, eff_perf_bp));
    let hp_bonus_milli = entry_opt_i64("hp_bonus_milli").map_or(0, |v| scale_val(v, eff_perf_bp));
    let struct_cap_bonus_milli =
        entry_opt_i64("struct_cap_bonus_milli").map_or(0, |v| scale_val(v, eff_perf_bp));
    let firepower_milli = entry_opt_i64("firepower_milli").map_or(0, |v| scale_val(v, eff_perf_bp));
    let penetration_milli =
        entry_opt_i64("penetration_milli").map_or(0, |v| scale_val(v, eff_perf_bp));
    let pd_intercept_milli =
        entry_opt_i64("pd_intercept_milli").map_or(0, |v| scale_val(v, eff_perf_bp));
    let fuel_cap_milli = entry_opt_i64("fuel_cap_milli").map_or(0, |v| scale_val(v, eff_perf_bp));
    let cargo_cap_milli = if let Some(v) = entry_opt_i64("cargo_cap_milli") {
        scale_val(v, eff_perf_bp)
    } else {
        entry_opt_i64("cargo_cap_fixed_milli").unwrap_or(0)
    };

    let kinetic_resist_bp = eval_scaled_entry("kinetic_resist_scaled")
        .or_else(|| entry_opt_i64("kinetic_resist_bp"))
        .unwrap_or(0)
        .max(0) as u32;
    let thermal_resist_bp = eval_scaled_entry("thermal_resist_scaled")
        .or_else(|| entry_opt_i64("thermal_resist_bp"))
        .unwrap_or(0)
        .max(0) as u32;
    let evasion_bp = eval_scaled_entry("evasion_scaled")
        .or_else(|| entry_opt_i64("evasion_bp"))
        .unwrap_or(0) as i32;
    let accuracy_bonus_bp = eval_scaled_entry("accuracy_scaled")
        .or_else(|| entry_opt_i64("accuracy_bonus_bp"))
        .unwrap_or(0) as i32;
    let crew_reduction_bp = eval_scaled_entry("crew_reduction_scaled")
        .or_else(|| entry_opt_i64("crew_reduction_bp"))
        .unwrap_or(0)
        .max(0) as u32;
    let ew_power_bp = eval_scaled_entry("ew_power_scaled")
        .or_else(|| entry_opt_i64("ew_power_bp"))
        .unwrap_or(0)
        .max(0) as u32;
    let ew_resist_bp = entry_opt_i64("ew_resist_bp").unwrap_or(0) as i32;
    let screen_bonus_bp = entry_opt_i64("screen_bonus_bp").unwrap_or(0).max(0) as u32;
    let burst_capacity_bp = entry_opt_i64("burst_capacity_bp").unwrap_or(0).max(0) as u32;
    let supply_save_bp = eval_scaled_entry("supply_save_scaled").unwrap_or(0).max(0) as u32;
    let damage_control_bp =
        eval_scaled_entry("damage_control_scaled").unwrap_or(0).max(0) as u32;
    let fleet_cmd_bp = eval_scaled_entry("fleet_cmd_scaled").unwrap_or(0).max(0) as u32;
    let mining_yield_bp = eval_scaled_entry("mining_yield_scaled").unwrap_or(0).max(0) as u32;
    let colony_speed_bp = eval_scaled_entry("colony_speed_scaled").unwrap_or(0).max(0) as u32;

    let min_bom = sci_i64(data, eff_luts, "/law_and_spec_curves/min_unit_bom_milli", 100);
    let proc_bom_bp = proc_i64("bom_bp", 10_000);
    let mut bom = BTreeMap::new();
    if let Some(bom_obj) = entry
        .and_then(|e| e.get("bom_milli"))
        .and_then(serde_json::Value::as_object)
    {
        for (res, base_val) in bom_obj {
            if let Some(base_m) = base_val.as_i64() {
                let q = min_bom.max(scale_val(base_m, proc_bom_bp));
                if q > 0 {
                    *bom.entry(res.clone()).or_insert(Milli::ZERO) += Milli(q);
                }
            }
        }
    }
    if material_family == MaterialFamily::Superconductor {
        if let Some(extra_sc) = entry_opt_i64("superconductor_extra_bom_milli") {
            let extra_q = min_bom.max(scale_val(extra_sc, proc_bom_bp));
            if extra_q > 0 {
                *bom.entry("superconductors".to_string())
                    .or_insert(Milli::ZERO) += Milli(extra_q);
            }
        }
    }

    let min_labor = sci_i64(data, eff_luts, "/law_and_spec_curves/min_unit_labor_hours", 4);
    let unit_labor_hours = min_labor
        .max(scale_val(
            entry_opt_i64("base_labor").unwrap_or(12),
            proc_i64("labor_bp", 10_000),
        ))
        .max(1) as u32;

    let mass_bonus_bp = (10_000 - eff_mass_bp).clamp(
        sci_i64(data, eff_luts, "/law_and_spec_curves/inno_mass_bonus_min_bp", -2_000),
        sci_i64(data, eff_luts, "/law_and_spec_curves/inno_mass_bonus_max_bp", 2_500),
    );
    let rel_ref = sci_i64(data, eff_luts, "/law_and_spec_curves/inno_rel_ref_bp", 8_800);
    let rel_bonus_bp = (reliability_bp - rel_ref).clamp(
        sci_i64(data, eff_luts, "/law_and_spec_curves/inno_rel_bonus_min_bp", -2_500),
        sci_i64(data, eff_luts, "/law_and_spec_curves/inno_rel_bonus_max_bp", 1_200),
    );
    let innovation_score_bp = (eff_perf_bp
        + trunc_div_i64(mass_bonus_bp, 2)
        + trunc_div_i64(rel_bonus_bp, 2))
    .clamp(
        sci_i64(data, eff_luts, "/law_and_spec_curves/min_innovation_score_bp", 5_000),
        sci_i64(data, eff_luts, "/law_and_spec_curves/max_innovation_score_bp", 19_500),
    )
    .max(0) as u32;

    ComponentSpecsV2 {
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
        screen_bonus_bp,
        accuracy_bonus_bp,
        crew_reduction_bp,
        fuel_cap_milli,
        cargo_cap_milli,
        mining_yield_bp,
        colony_speed_bp,
        reliability_bp: reliability_bp.max(0) as u32,
        innovation_score_bp,
        unit_labor_hours,
        unit_bom: bom,
        kinetic_resist_bp,
        thermal_resist_bp,
        evasion_bp,
        ew_power_bp,
        ew_resist_bp,
        damage_control_bp,
        fleet_cmd_bp,
        supply_save_bp,
        burst_capacity_bp,
        pd_intercept_milli,
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct FomCacheKey {
    category: ComponentCategory,
    mass_milli: i64,
    isp_milli: i64,
    thrust_milli: i64,
    struct_cap_bonus_milli: i64,
    hp_bonus_milli: i64,
    armor_milli: i64,
    kinetic_resist_bp: u32,
    thermal_resist_bp: u32,
    power_gen_milli: i64,
    heat_gen_milli: i64,
    heat_diss_milli: i64,
    burst_capacity_bp: u32,
    firepower_milli: i64,
    penetration_milli: i64,
    pd_intercept_milli: i64,
    accuracy_bonus_bp: i32,
    crew_reduction_bp: u32,
    ew_power_bp: u32,
    ew_resist_bp: i32,
    colony_speed_bp: u32,
    supply_save_bp: u32,
    damage_control_bp: u32,
    fleet_cmd_bp: u32,
    cargo_cap_milli: i64,
    reliability_bp: u32,
}

impl FomCacheKey {
    #[inline]
    fn from_specs(specs: &ComponentSpecsV2, category: ComponentCategory) -> Self {
        Self {
            category,
            mass_milli: specs.mass_milli,
            isp_milli: specs.isp_milli,
            thrust_milli: specs.thrust_milli,
            struct_cap_bonus_milli: specs.struct_cap_bonus_milli,
            hp_bonus_milli: specs.hp_bonus_milli,
            armor_milli: specs.armor_milli,
            kinetic_resist_bp: specs.kinetic_resist_bp,
            thermal_resist_bp: specs.thermal_resist_bp,
            power_gen_milli: specs.power_gen_milli,
            heat_gen_milli: specs.heat_gen_milli,
            heat_diss_milli: specs.heat_diss_milli,
            burst_capacity_bp: specs.burst_capacity_bp,
            firepower_milli: specs.firepower_milli,
            penetration_milli: specs.penetration_milli,
            pd_intercept_milli: specs.pd_intercept_milli,
            accuracy_bonus_bp: specs.accuracy_bonus_bp,
            crew_reduction_bp: specs.crew_reduction_bp,
            ew_power_bp: specs.ew_power_bp,
            ew_resist_bp: specs.ew_resist_bp,
            colony_speed_bp: specs.colony_speed_bp,
            supply_save_bp: specs.supply_save_bp,
            damage_control_bp: specs.damage_control_bp,
            fleet_cmd_bp: specs.fleet_cmd_bp,
            cargo_cap_milli: specs.cargo_cap_milli,
            reliability_bp: specs.reliability_bp,
        }
    }
}

struct ThreadFomCache {
    bundle_hash: String,
    entries: BTreeMap<FomCacheKey, i64>,
}

impl ThreadFomCache {
    const MAX_ENTRIES: usize = 2048;
    const fn new() -> Self {
        Self {
            bundle_hash: String::new(),
            entries: BTreeMap::new(),
        }
    }
}

thread_local! {
    static FOM_LUA_CACHE: std::cell::RefCell<ThreadFomCache> =
        const { std::cell::RefCell::new(ThreadFomCache::new()) };
}

#[inline]
fn lookup_fom_lua_cache(bundle_hash: &str, key: &FomCacheKey) -> Option<i64> {
    FOM_LUA_CACHE.with(|c| {
        let guard = c.borrow();
        if guard.bundle_hash == bundle_hash {
            guard.entries.get(key).copied()
        } else {
            None
        }
    })
}

#[inline]
fn store_fom_lua_cache(bundle_hash: &str, key: FomCacheKey, fom: i64) {
    FOM_LUA_CACHE.with(|c| {
        let mut guard = c.borrow_mut();
        if guard.bundle_hash != bundle_hash {
            guard.entries.clear();
            guard.bundle_hash.clear();
            guard.bundle_hash.push_str(bundle_hash);
        } else if guard.entries.len() >= ThreadFomCache::MAX_ENTRIES {
            guard.entries.clear();
        }
        guard.entries.insert(key, fom);
    });
}

fn eval_component_physical_fom_bp_lua(
    data: &std::sync::Arc<CompiledV2Data>,
    specs: &ComponentSpecsV2,
    category: ComponentCategory,
) -> Option<i64> {
    let key = FomCacheKey::from_specs(specs, category);
    if let Some(cached) = lookup_fom_lua_cache(&data.bundle_hash, &key) {
        return Some(cached);
    }
    let fom = policy_host::eval_data_lua_policy(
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
    .ok()
    .and_then(|v| v["fom_bp"].as_i64())?;
    store_fom_lua_cache(&data.bundle_hash, key, fom);
    Some(fom)
}

fn compute_component_physical_fom_bp_baked_inner(
    data: &CompiledV2Data,
    luts: Option<&BakedLutBank>,
    specs: &ComponentSpecsV2,
    category: ComponentCategory,
) -> i64 {
    let f_i64 = |field: &str, fb: i64| -> i64 {
        sci_i64(data, luts, &format!("/fom_formulas/{field}"), fb)
    };
    let min_mass = f_i64("min_mass_milli", 1_000);
    let mass_t = 1.max(min_mass.max(specs.mass_milli).div_euclid(1_000));

    let raw_route_bp = match category {
        ComponentCategory::Thruster => {
            let isp_ref = f_i64("thruster_isp_ref", 4_200).max(1);
            let tpt_ref = f_i64("thruster_thrust_per_ton_ref", 2_000).max(1);
            let pw = f_i64("thruster_primary_weight_pct", 70);
            let sw = f_i64("thruster_secondary_weight_pct", 30);
            let isp_idx = (specs.isp_milli.max(0) * 10_000).div_euclid(isp_ref);
            let thrust_per_ton = specs.thrust_milli.max(0).div_euclid(mass_t);
            let thrust_idx = (thrust_per_ton * 10_000).div_euclid(tpt_ref);
            let high_isp = (isp_idx * pw + thrust_idx * sw).div_euclid(100);
            let high_thrust = (thrust_idx * pw + isp_idx * sw).div_euclid(100);
            high_isp.max(high_thrust)
        }
        ComponentCategory::HullShell => {
            let stiff_num = specs.struct_cap_bonus_milli.max(0)
                + specs.hp_bonus_milli.max(0) * f_i64("hull_stiff_hp_mult", 2);
            let stiff_ref = (mass_t * f_i64("hull_stiff_per_ton_ref", 22_000)).max(1);
            let stiff_idx = (stiff_num * 10_000).div_euclid(stiff_ref);
            let max_res =
                i64::from(specs.kinetic_resist_bp.max(specs.thermal_resist_bp));
            let tough_num = specs.armor_milli.max(0) * f_i64("hull_tough_armor_mult", 3)
                + specs.hp_bonus_milli.max(0)
                + max_res * f_i64("hull_tough_resist_mult", 18);
            let tough_idx =
                (tough_num * 10_000).div_euclid(f_i64("hull_tough_ref", 210_000).max(1));
            stiff_idx.max(tough_idx)
        }
        ComponentCategory::Reactor => {
            let net_pwr = f_i64("reactor_min_net_pwr", 1_000).max(
                specs.power_gen_milli.max(0) * f_i64("reactor_pwr_mult", 2)
                    - specs.heat_gen_milli.max(0) * f_i64("reactor_heat_mult", 1)
                    + i64::from(specs.burst_capacity_bp) * f_i64("reactor_burst_mult", 8),
            );
            let denom = (mass_t * f_i64("reactor_per_ton_ref", 4_200)).max(1);
            (net_pwr * 10_000).div_euclid(denom)
        }
        ComponentCategory::Radiator => {
            let cool = specs.heat_diss_milli.max(0)
                + i64::from(specs.burst_capacity_bp) * f_i64("radiator_burst_mult", 6);
            let denom = (mass_t * f_i64("radiator_per_ton_ref", 4_500)).max(1);
            (cool * 10_000).div_euclid(denom)
        }
        ComponentCategory::Weapon => {
            let fp = specs.firepower_milli.max(0);
            let kin_idx = ((fp + specs.penetration_milli.max(0)) * 10_000)
                .div_euclid(f_i64("weapon_kin_ref", 82_000).max(1));
            let beam_num = fp
                + specs.pd_intercept_milli.max(0) * f_i64("weapon_pd_mult", 2)
                + i64::from(specs.accuracy_bonus_bp).max(0) * f_i64("weapon_acc_mult", 12);
            let beam_idx =
                (beam_num * 10_000).div_euclid(f_i64("weapon_beam_pd_ref", 72_000).max(1));
            kin_idx.max(beam_idx)
        }
        ComponentCategory::Control => {
            let gain_num = f_i64("control_gain_num", 3);
            let gain_den = f_i64("control_gain_den", 2).max(1);
            let auto_excess = (i64::from(specs.crew_reduction_bp)
                * f_i64("control_auto_crew_mult", 2)
                + i64::from(specs.accuracy_bonus_bp).max(0) * f_i64("control_auto_acc_mult", 1)
                - f_i64("control_auto_floor", 3_200))
            .max(0);
            let auto_idx = 10_000 + (auto_excess * gain_num).div_euclid(gain_den);
            let ew_mult = f_i64("control_ew_mult", 1);
            let ew_excess = (i64::from(specs.ew_power_bp) * ew_mult
                + i64::from(specs.ew_resist_bp) * ew_mult
                - f_i64("control_ew_floor", 2_400))
            .max(0);
            let ew_idx = 10_000 + (ew_excess * gain_num).div_euclid(gain_den);
            auto_idx.max(ew_idx)
        }
        ComponentCategory::Cabin => {
            let col_equiv = (i64::from(specs.colony_speed_bp) * f_i64("cabin_colony_pct", 100))
                .div_euclid(100);
            let bio_base = i64::from(specs.supply_save_bp).max(col_equiv);
            let bio_idx = 10_000
                + ((bio_base - f_i64("cabin_bio_floor", 1_500)).max(0)
                    * f_i64("cabin_bio_gain_num", 2))
                .div_euclid(f_i64("cabin_bio_gain_den", 1).max(1));
            let dc_excess = (i64::from(specs.damage_control_bp) * f_i64("cabin_dc_mult", 1)
                + i64::from(specs.fleet_cmd_bp) * f_i64("cabin_cmd_mult", 1)
                - f_i64("cabin_dc_floor", 2_000))
            .max(0);
            let dc_idx = 10_000
                + (dc_excess * f_i64("cabin_dc_gain_num", 3))
                    .div_euclid(f_i64("cabin_dc_gain_den", 2).max(1));
            let cargo_idx = (specs.cargo_cap_milli.max(0) * 10_000)
                .div_euclid(f_i64("cabin_cargo_ref", 180_000).max(1));
            bio_idx.max(dc_idx.max(cargo_idx))
        }
    };

    let rel_ref = f_i64("rel_ref_bp", 8_800);
    let rel_clamped = (i64::from(specs.reliability_bp) - rel_ref).clamp(
        f_i64("rel_delta_min_bp", -2_000),
        f_i64("rel_delta_max_bp", 1_200),
    );
    let rel_adj = trunc_div_i64(rel_clamped, f_i64("rel_adj_div", 3).max(1));
    let combined = f_i64("min_fom_bp", 8_500).max(raw_route_bp + rel_adj);
    if combined > 10_000 {
        let excess = combined - 10_000;
        let headroom = f_i64("asymptote_headroom_bp", 3_800);
        let half_ex = f_i64("asymptote_half_excess_bp", 4_200).max(1);
        let mapped = 10_000 + (excess * headroom).div_euclid(excess + half_ex);
        mapped.clamp(10_000, f_i64("max_fom_bp", 13_450))
    } else {
        combined
    }
}

/// Compute objective physical Figure-of-Merit (`FoM`, `8_500..=13_450 bp`) via live
/// `component_and_lab.lua::compute_component_physical_fom_bp` outside daily ticks and baked
/// `science_daily.fom_formulas` inside daily ticks (`0` daily Lua VM calls).
pub fn compute_component_physical_fom_bp_with_bundle(
    data: &CompiledV2Data,
    luts: Option<&BakedLutBank>,
    specs: &ComponentSpecsV2,
    category: ComponentCategory,
) -> i64 {
    if !policy_host::is_in_daily_sim_phase() {
        let key = FomCacheKey::from_specs(specs, category);
        if let Some(fom) = lookup_fom_lua_cache(&data.bundle_hash, &key) {
            return fom;
        }
        let arc = data_arc_from_ref(data);
        if let Some(fom) = eval_component_physical_fom_bp_lua(&arc, specs, category) {
            return fom;
        }
    }
    compute_component_physical_fom_bp_baked_inner(data, luts, specs, category)
}

/// Compute the objective physical Figure-of-Merit (`FoM`, in `bp` where `10_000 = 1.00x` Mk.0 baseline,
/// asymptotically bounded to `8_500..=13_450 bp`, `0` daily Lua VM calls).
pub fn compute_component_physical_fom_bp_with_data(
    data: &std::sync::Arc<CompiledV2Data>,
    specs: &ComponentSpecsV2,
    category: ComponentCategory,
) -> i64 {
    if !policy_host::is_in_daily_sim_phase() {
        if let Some(fom) = eval_component_physical_fom_bp_lua(data, specs, category) {
            return fom;
        }
    }
    let luts = opt_luts_for_data(data);
    compute_component_physical_fom_bp_baked_inner(data, luts.as_deref(), specs, category)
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
    let id = bench_id(corp_id, design_id);
    super::work_orders::hold(
        world,
        &id,
        AccountId::Corp(corp_id.into()),
        AccountId::Households(host_polity),
        cash_fee,
        test_days.into(),
        format!("部件原型 {design_id} Rev.{rev} 台架试车费"),
    )?;
    let mat_paid = match vic3_economy::reserve_inputs(
        world,
        corp_id,
        &id,
        &sample_bom,
        JitProcurementChannel::AutoCheapest,
    ) {
        Ok((paid, _)) => paid,
        Err(err) => {
            super::work_orders::settle(&mut world.ledger, &id, test_days.into())?;
            return Err(err);
        }
    };
    let f = world.ledger.work_funds.get_mut(&id).unwrap();
    f.previous_stage = Some(stage);
    f.inputs = sample_bom;
    let rng_secret = world.rng_secret.clone();
    let cosmos_genesis_id = world.cosmos_genesis_id.clone();
    if let Some(corp) = world.corps.get_mut(corp_id) {
        ensure_corp_domain_states(&mut corp.science);
        corp.monthly_rd_acc += cash_fee + mat_paid;
        corp.tutorial.prototype_tested = true;
        let reserved_info = if let Some(d) = corp.science.components.get_mut(design_id) {
            d.stage = ComponentDevStage::BenchTesting {
                days_left: test_days,
                total_days: test_days,
            };
            Some((
                cosmic_domain_for_category(d.category),
                d.revision,
                d.intensity_bp,
                d.tuning_bp,
                d.material_family.index() as u8,
                d.process_id.clone(),
            ))
        } else {
            None
        };
        if let Some((cosmic_dom, d_rev, d_inten, d_tune, d_mat_idx, d_proc)) = reserved_info {
            let ds = corp.science.domain_states.get_mut(cosmic_dom).unwrap();
            ds.sample_seq = ds.sample_seq.saturating_add(1);
            let reserved_seq = ds.sample_seq;
            let mut rng = DetRng::from_parts(
                &rng_secret,
                "v2_sci_sample",
                hash_sample_seed(corp_id, cosmic_dom, reserved_seq),
            );
            let noise_roll_bp = rng.range_i64(-10_000, 10_000);
            corp.science.staged_bench_outcomes.insert(
                design_id.to_string(),
                StagedBenchOutcomeV2 {
                    bundle_hash: String::new(),
                    cosmos_genesis_id,
                    reserved_sample_seq: reserved_seq,
                    revision: d_rev,
                    intensity_bp: d_inten,
                    tuning_bp: d_tune,
                    material_idx: d_mat_idx,
                    process_id: d_proc,
                    truth_u1: 0,
                    truth_u2: 0,
                    noise_roll_bp,
                    outcome: ObservationOutcome {
                        measured_y_bp: 10_000,
                        measured_heat_bp: 10_000,
                        measured_instability_bp: 120,
                        noise_tier: 1,
                        failure_code: 0,
                    },
                },
            );
        }
    }
    refresh_pending_bench_outcomes_for_world(world);

    Ok(format!(
        "原型机「{d_name}」(Rev.{rev}) 已按实时料价 {} 订购样件并装上试车台（含试车费 {}），预计 {test_days} 日出实测报告",
        fmt_milli(mat_paid),
        fmt_milli(cash_fee)
    ))
}

fn bench_id(cid: &str, id: &str) -> String {
    format!("bench/{cid}/{id}")
}

pub(super) fn cancel_bench(
    w: &mut WorldV2,
    cid: &str,
    component: &str,
) -> Result<String, CoreError> {
    let id = bench_id(cid, component);
    let Some(ComponentDevStage::BenchTesting { days_left, .. }) = w
        .corps
        .get(cid)
        .and_then(|c| c.science.components.get(component))
        .map(|d| d.stage)
    else {
        return Err(CoreError::InvalidAction("该部件未在试车".into()));
    };
    let previous = w
        .ledger
        .work_funds
        .get(&id)
        .and_then(|f| f.previous_stage)
        .ok_or_else(|| CoreError::InvalidAction("试车无托管记录".into()))?;
    let refund = vic3_economy::return_inputs(w, cid, &id, &BTreeMap::new())?
        + super::work_orders::settle(&mut w.ledger, &id, days_left.into())?;
    let c = w.corps.get_mut(cid).unwrap();
    c.science.staged_bench_outcomes.remove(component);
    c.science.components.get_mut(component).unwrap().stage = previous;
    c.monthly_rd_acc -= refund;
    Ok(format!("试车已取消，退回 {} Cr", fmt_milli(refund)))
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
    corp.science.staged_bench_outcomes.remove(design_id);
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

/// Pure-Rust daily tick advancing active 3-stage iterative physical science probes AND component bench-test campaigns.
/// Executes `DailyLuaCalls == 0` for all active probes by committing pre-sampled sealed checkpoints!
pub fn step_science_bench_tests_day(world: &mut WorldV2) -> Vec<String> {
    let mut notes = step_active_science_probes_day(world);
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
                    if days_left==total_days {
                        vic3_economy::commit_inputs(&mut world.ledger,&bench_id(cid,id)).expect("reserved bench inputs");
                    }
                    if days_left <= 1 {
                        super::work_orders::settle(&mut world.ledger,&bench_id(cid,id),0).expect("funded bench");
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

    // Pass 2: resolve pre-staged outcomes (keyed by `data.bundle_hash`) or evaluate from
    // `world.cosmic_truth` + `world.luts()` with STRICTLY ZERO daily Lua VM calls (`B01`).
    let truth_opt = if let Some(ref t) = world.cosmic_truth {
        Some(t.clone())
    } else if !policy_host::is_in_daily_sim_phase() {
        ensure_world_cosmic_truth(world).ok()
    } else {
        None
    };
    let rng_secret = world.rng_secret.clone();
    let cosmos_genesis_id = world.cosmos_genesis_id.clone();

    let mut outcomes: Vec<ObservationOutcome> = Vec::with_capacity(completed.len());
    let mut pub_coords: Vec<(i64, i64)> = Vec::with_capacity(completed.len());
    for (cid, snapshot) in &completed {
        let cosmic_dom = cosmic_domain_for_category(snapshot.category);
        let (pub_u1, pub_u2) = public_upstream_slice_coords(world, cid, cosmic_dom);
        pub_coords.push((pub_u1, pub_u2));

        let staged_opt = world.corps.get_mut(cid).and_then(|corp| {
            ensure_corp_domain_states(&mut corp.science);
            corp.science.staged_bench_outcomes.remove(&snapshot.id)
        });

        let eval_fallback =
            |world: &mut WorldV2, reserved_seq_opt: Option<u64>| -> ObservationOutcome {
                let sample_seq = if let Some(seq) = reserved_seq_opt {
                    let corp = world.corps.get_mut(cid).unwrap();
                    let ds = corp.science.domain_states.get_mut(cosmic_dom).unwrap();
                    ds.sample_seq = ds.sample_seq.max(seq);
                    seq
                } else {
                    let corp = world.corps.get_mut(cid).unwrap();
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
                let (truth_u1, truth_u2) = truth_opt
                    .as_ref()
                    .map(|t| truth_coupling_inputs_for_eval(world, t, cid, cosmic_dom))
                    .unwrap_or((0, 0));
                if let Some(ref truth) = truth_opt {
                    let req = CosmosSampleRequest {
                        domain_id: cosmic_dom.to_string(),
                        x1_bp: snapshot.intensity_bp as i64,
                        x2_bp: snapshot.tuning_bp as i64,
                        scale_bp: 10_000,
                        material_id: material_slug(snapshot.material_family).to_string(),
                        u1_bp: truth_u1,
                        u2_bp: truth_u2,
                        noise_roll_bp,
                        noise_tier: 1,
                    };
                    if !policy_host::is_in_daily_sim_phase() {
                        policy_host::sample_cosmic_observation_transient(&data, truth, &req)
                            .unwrap_or_else(|_| {
                                sample_cosmic_observation_from_truth_baked(
                                    &data,
                                    Some(&luts),
                                    truth,
                                    &req,
                                )
                            })
                    } else {
                        sample_cosmic_observation_from_truth_baked(&data, Some(&luts), truth, &req)
                    }
                } else {
                    ObservationOutcome {
                        measured_y_bp: 10_000,
                        measured_heat_bp: 10_000,
                        measured_instability_bp: 120,
                        noise_tier: 1,
                        failure_code: 0,
                    }
                }
            };

        let outcome = if let Some(st) = staged_opt {
            if let Some(corp) = world.corps.get_mut(cid) {
                if let Some(ds) = corp.science.domain_states.get_mut(cosmic_dom) {
                    ds.sample_seq = ds.sample_seq.max(st.reserved_sample_seq);
                }
            }
            let matches_active = st.reserved_sample_seq > 0
                && st.bundle_hash == data.bundle_hash
                && st.cosmos_genesis_id == cosmos_genesis_id
                && st.revision == snapshot.revision
                && st.intensity_bp == snapshot.intensity_bp
                && st.tuning_bp == snapshot.tuning_bp
                && st.material_idx == snapshot.material_family.index() as u8
                && st.process_id == snapshot.process_id;
            if matches_active {
                st.outcome
            } else {
                let reuse_seq = (st.revision == snapshot.revision && st.reserved_sample_seq > 0)
                    .then_some(st.reserved_sample_seq);
                eval_fallback(world, reuse_seq)
            }
        } else {
            eval_fallback(world, None)
        };
        outcomes.push(outcome);
    }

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

        // 3. Sync legacy PhysicsLawState & MaterialScienceState via baked `science_daily` rule (`0` daily Lua calls)!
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
        let gains = evaluate_bench_or_probe_gains_baked(
            &data,
            Some(&luts),
            "bench",
            corp.doctrine == CorpDoctrine::SkunkWorks,
            cur_law_fit,
            cur_mat_char,
            snapshot.empirical_fit_bp,
        );

        let law_fit_gain = gains.law_gain_bp;
        let mat_fit_gain = gains.mat_gain_bp;
        let next_emp_fit = gains.next_emp_fit_bp;

        if let Some(law) = corp.science.physics_laws.get_mut(&law_dom) {
            law.fit_precision_bp = gains.next_law_fit_bp;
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
            mat.characterization_bp = gains.next_mat_char_bp;
            mat.empirical_test_count += 1;
            mat.grade_unlocked = gains.next_mat_grade;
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

        if cid == world.player_corp_id {
            if certified {
                notes.push(format!(
                    "[CORP_ONLY] 原型机定型成功！「{}」(Rev.{}) 台架试车达标（创新指数 {}.{:02}x · 可靠度 {}.{}%），可批量投产、装舰与申请专利！",
                    snapshot.name,
                    snapshot.revision,
                    measured.innovation_score_bp / 10_000,
                    (measured.innovation_score_bp % 10_000) / 100,
                    measured.reliability_bp / 100,
                    (measured.reliability_bp % 100) / 10
                ));
            } else if let Some(err) = failure_mode {
                notes.push(format!(
                    "[CORP_ONLY] 台架试车反馈「{}」(Rev.{}): {}（定律拟合 +{} bp）",
                    snapshot.name, snapshot.revision, err, law_fit_gain
                ));
            }
        }
    }

    let player_cid = world.player_corp_id.clone();
    for (cid, category, subtype, measured, certified) in bench_feedback {
        let pe_notes = crate::v2::patent_ecosystem::on_component_bench_test_measured(
            world, &cid, category, &subtype, &measured, certified,
        );
        if cid == player_cid {
            for n in pe_notes {
                notes.push(format!("[CORP_ONLY] {n}"));
            }
        }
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
        let m = if !policy_host::is_in_daily_sim_phase() {
            let data_arc = data_arc_from_ref(data);
            policy_host::eval_data_lua_policy(
                &data_arc,
                "shipbuilding/maintenance_and_trials.lua",
                "compute_duane_reliability",
                &serde_json::json!({
                    "initial_rel_bp": i64::from(tel.initial_teething_rel_bp),
                    "target_mature_rel_bp": i64::from(tel.target_mature_rel_bp),
                    "bench_cycles": i64::from(tel.bench_test_cycles),
                    "sea_trial_cycles": i64::from(tel.sea_trial_cycles),
                    "combat_cycles": i64::from(tel.combat_stress_cycles),
                    "service_part_months": tel.fleet_operating_part_months.min(i64::MAX as u64) as i64,
                }),
            )
            .ok()
            .and_then(|v| v.get("matured_rel_bp").and_then(serde_json::Value::as_i64))
            .map(|v| v.clamp(0, duane_cfg.max_rel_bp as i64) as u32)
            .unwrap_or_else(|| {
                compute_duane_matured_reliability_bp_with_bundle(
                    data,
                    luts,
                    tel.initial_teething_rel_bp,
                    tel.target_mature_rel_bp,
                    tel.bench_test_cycles,
                    tel.sea_trial_cycles,
                    tel.combat_stress_cycles,
                    tel.fleet_operating_part_months,
                )
            })
        } else {
            compute_duane_matured_reliability_bp_with_bundle(
                data,
                luts,
                tel.initial_teething_rel_bp,
                tel.target_mature_rel_bp,
                tel.bench_test_cycles,
                tel.sea_trial_cycles,
                tel.combat_stress_cycles,
                tel.fleet_operating_part_months,
            )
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

    let policy_zh = match policy {
        PatentPolicy::OpenLicense => "开放授权",
        PatentPolicy::ProprietaryMonopoly => "独家垄断",
    };
    Ok(format!(
        "帝国专利授权证：「{title}」已获批（策略：{policy_zh}，预计月版税 {}）",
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
            let base_luts = policy_host::official_base_luts();
            let gains = evaluate_bench_or_probe_gains_baked(
                &base,
                Some(&base_luts),
                "sea_trial",
                corp.doctrine == CorpDoctrine::SkunkWorks,
                law.fit_precision_bp,
                3_800,
                0,
            );
            let gain = gains.law_gain_bp;
            law.fit_precision_bp = gains.next_law_fit_bp;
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

    let luts_opt = world.runtime_luts.clone();
    let rng_secret = world.rng_secret.clone();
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

    if policy_host::is_in_daily_sim_phase() {
        let truth_opt = world.cosmic_truth.clone();
        let mut staged_daily = Vec::with_capacity(domain_entries.len());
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
            let (truth_u1, truth_u2) = truth_opt
                .as_ref()
                .map(|t| truth_coupling_inputs_for_eval(world, t, corp_id, dom_id))
                .unwrap_or((0, 0));
            let (pub_u1, pub_u2) = public_upstream_slice_coords(world, corp_id, dom_id);
            staged_daily.push((
                dom_id,
                PendingDailyScienceObsV2 {
                    domain_id: dom_id.to_string(),
                    x1_bp: inten as i64,
                    x2_bp: tune as i64,
                    scale_bp,
                    material_family: mat_fam,
                    noise_roll_bp,
                    noise_tier: 0,
                    grant_w: sea_w,
                    day,
                    kind: PendingObsKindV2::SeaTrial {
                        pub_u1,
                        pub_u2,
                        truth_u1,
                        truth_u2,
                    },
                },
            ));
        }

        let mut total_gain = 0u32;
        if let Some(corp) = world.corps.get_mut(corp_id) {
            let is_skunk = corp.doctrine == CorpDoctrine::SkunkWorks;
            for (dom_id, pending_obs) in staged_daily {
                corp.science.pending_daily_observations.push(pending_obs);
                let pdom = physics_domain_for_cosmic_domain(dom_id);
                if let Some(law) = corp.science.physics_laws.get_mut(&pdom) {
                    let gains = evaluate_bench_or_probe_gains_baked(
                        &data,
                        luts_opt.as_deref(),
                        "sea_trial",
                        is_skunk,
                        law.fit_precision_bp,
                        3_800,
                        0,
                    );
                    law.fit_precision_bp = gains.next_law_fit_bp;
                    law.empirical_test_count += 1;
                    total_gain += gains.law_gain_bp;
                }
            }
            sync_science_unlocked_tags_with_data(&data, corp);
        }
        return total_gain;
    }

    let Ok(truth) = ensure_world_cosmic_truth(world) else {
        return 0;
    };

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
    let mut total_gain = 0u32;
    if let Some(corp) = world.corps.get_mut(corp_id) {
        let is_skunk = corp.doctrine == CorpDoctrine::SkunkWorks;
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
                let gains = evaluate_bench_or_probe_gains_baked(
                    &data,
                    luts_opt.as_deref(),
                    "sea_trial",
                    is_skunk,
                    law.fit_precision_bp,
                    3_800,
                    0,
                );
                let gain = gains.law_gain_bp;
                law.fit_precision_bp = gains.next_law_fit_bp;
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

/// Authoritative handler for `SeatCommand::ScheduleScienceProbe` (timed 3-stage iterative empirical probe).
/// Pre-samples 3 sealed `ObservationOutcome` checkpoints at submission via transient `TruthHost`,
/// holds real SFC escrow via `work_orders::hold` (`Corp -> Households`), and returns immediately with
/// live countdown progress so daily ticks commit checkpoints 1/2/3 with `DailyLuaCalls == 0`!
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

    let max_concurrent = world
        .data()
        .u32_at(
            "/world/timed_operations/iterative_science_probe/max_concurrent_probes_per_corp",
            4,
        )
        .max(1) as usize;
    let base_days = world
        .data()
        .u32_at(
            "/world/timed_operations/iterative_science_probe/base_days",
            18,
        )
        .max(3);
    let skunk_days = world
        .data()
        .u32_at(
            "/world/timed_operations/iterative_science_probe/skunkworks_days",
            14,
        )
        .max(3);

    let (host_polity, sample_seq, total_days) = {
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
        if corp.science.active_probes.len() >= max_concurrent {
            return Err(CoreError::InvalidAction(format!(
                "实验台并行槽位已满（最多同时运行 {max_concurrent} 组物理探针，请等待完成或取消其中一组）"
            )));
        }
        let ds = corp.science.domain_states.get_mut(domain_id).unwrap();
        let next_seq = ds.sample_seq.saturating_add(1);
        let dur = if corp.doctrine == crate::v2::types::CorpDoctrine::SkunkWorks {
            skunk_days
        } else {
            base_days
        };
        (corp.host_polity_id.clone(), next_seq, dur)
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
    let data = world.data_arc();
    let bench_obs_w = data.u32_at(
        "/physics/subtypes_and_fitting/fees_and_gates/bench_obs_weight_bp",
        10_000,
    );
    let (truth_u1, truth_u2) = truth_coupling_inputs_for_eval(world, &truth, corp_id, domain_id);
    let (pub_u1, pub_u2) = public_upstream_slice_coords(world, corp_id, domain_id);

    // Pre-sample 3 progressive sealed checkpoints via transient `TruthHost` at submission time:
    // Stage 1 (coarse warm-up, noise_tier=3), Stage 2 (mid-run sweep, noise_tier=2),
    // Stage 3 (full-precision target reading, noise_tier=1) so daily commits require ZERO Lua!
    let mut sealed_checkpoints = Vec::with_capacity(3);
    for (stage_idx, noise_tier, weight_bp, seed_salt) in [
        (1u8, 3u8, 2_500u32, 0x101u64),
        (2u8, 2u8, 3_500u32, 0x202u64),
        (3u8, 1u8, bench_obs_w, 0u64),
    ] {
        let mut rng = DetRng::from_parts(
            &world.rng_secret,
            "v2_sci_sample",
            hash_sample_seed(corp_id, domain_id, sample_seq) ^ seed_salt,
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
            noise_tier,
        };
        let outcome = policy_host::sample_cosmic_observation_transient(&data, &truth, &req)?;
        sealed_checkpoints.push(crate::v2::types::ProbeCheckpointSample {
            stage_idx,
            noise_tier,
            weight_bp,
            outcome,
        });
    }

    let probe_id = world.ids.alloc("prb");
    super::work_orders::hold(
        world,
        &probe_id,
        corp_acc,
        AccountId::Households(host_polity),
        cost,
        u64::from(total_days),
        format!("分阶段物理科研探针 {domain_id} ({inten}/{tune}bp)"),
    )?;

    let idem_cap = data
        .u32_at(
            "/physics/subtypes_and_fitting/fees_and_gates/probe_idempotency_ring_cap",
            512,
        )
        .max(16) as usize;
    if let Some(corp) = world.corps.get_mut(corp_id) {
        corp.tutorial.science_configured = true;
        if let Some(ds) = corp.science.domain_states.get_mut(domain_id) {
            ds.sample_seq = ds.sample_seq.max(sample_seq);
        }
        if !clean_key.is_empty() {
            if corp.science.probe_idempotency_keys.len() >= idem_cap {
                if let Some(first) = corp.science.probe_idempotency_keys.iter().next().cloned() {
                    corp.science.probe_idempotency_keys.remove(&first);
                }
            }
            corp.science
                .probe_idempotency_keys
                .insert(clean_key.to_string());
        }
        corp.science.active_probes.push(crate::v2::types::ActiveScienceProbe {
            probe_id: probe_id.clone(),
            domain_id: domain_id.to_string(),
            intensity_bp: inten,
            tuning_bp: tune,
            material_family,
            scale_bp: scale,
            sample_seq,
            pub_u1,
            pub_u2,
            cost_escrowed: cost,
            idempotency_key: clean_key.to_string(),
            total_days,
            days_left: total_days,
            stage_completed: 0,
            sealed_checkpoints,
        });
    }

    Ok(format!(
        "🔬 已启动分阶段物理探针「{}」({probe_id} · {inten}/{tune}bp · {} · 工期 {total_days} 日，分 3 阶段回传实测数据，托管 {} Cr，可随时中止并保留已回传阶段数据)",
        cosmic_domain_label_zh(domain_id),
        material_family.label_zh(),
        fmt_milli(cost)
    ))
}

/// Fair regret cancellation for an active iterative science probe: retains all already-logged
/// interim checkpoints and refunds pro-rata unspent escrow (`0` SFC drift).
pub fn cancel_science_probe(
    world: &mut WorldV2,
    corp_id: &str,
    probe_id: &str,
) -> Result<String, CoreError> {
    let pr = {
        let corp = world
            .corps
            .get_mut(corp_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到公司: {corp_id}")))?;
        let idx = corp
            .science
            .active_probes
            .iter()
            .position(|p| p.probe_id == probe_id)
            .ok_or_else(|| CoreError::InvalidAction("未找到对应运行中的物理探针工单".into()))?;
        corp.science.active_probes.remove(idx)
    };
    let refund =
        super::work_orders::settle(&mut world.ledger, &pr.probe_id, u64::from(pr.days_left))?;
    Ok(format!(
        "已中止物理探针 `{}`（已保留阶段 {}/3 实测数据），退回未耗经费 {} Cr",
        pr.probe_id,
        pr.stage_completed,
        fmt_milli(refund)
    ))
}

/// Pure-Rust daily progression of timed 3-stage iterative physical science probes (`DailyLuaCalls == 0`).
fn step_active_science_probes_day(world: &mut WorldV2) -> Vec<String> {
    let mut notes = Vec::new();
    let now_day = world.clock.day;
    let corp_ids: Vec<String> = world.corps.keys().cloned().collect();
    let has_any = corp_ids.iter().any(|cid| {
        world
            .corps
            .get(cid)
            .is_some_and(|c| !c.science.active_probes.is_empty())
    });
    if !has_any {
        return notes;
    }

    let data = world.data_arc();
    let fit_cfg = fitting_cfg_for_world(world);
    let landmark_min_y = data.i64_at(
        "/physics/subtypes_and_fitting/fees_and_gates/landmark_min_yield_bp",
        13_200,
    );
    let landmark_min_scale = data.u32_at(
        "/physics/subtypes_and_fitting/fees_and_gates/landmark_min_scale_bp",
        18_000,
    );
    let sample_cap = data
        .u32_at(
            "/physics/subtypes_and_fitting/fees_and_gates/legacy_sample_history_cap",
            24,
        )
        .max(4) as usize;
    let player_cid = world.player_corp_id.clone();

    let mut post_obs_hooks: Vec<(String, String, i64, i64, i64, u8)> = Vec::new();

    for cid in corp_ids {
        let mut completed_ids: Vec<String> = Vec::new();
        {
            let Some(corp) = world.corps.get_mut(&cid) else {
                continue;
            };
            ensure_corp_domain_states(&mut corp.science);
            let mut active = std::mem::take(&mut corp.science.active_probes);
            let mut remaining = Vec::with_capacity(active.len());

            for mut pr in active.drain(..) {
                pr.days_left = pr.days_left.saturating_sub(1);
                let total_d = pr.total_days.max(1);
                let elapsed = total_d.saturating_sub(pr.days_left);
                let pct_bp = ((u64::from(elapsed) * 10_000) / u64::from(total_d)) as u32;
                let target_stage = if pr.days_left == 0 {
                    3u8
                } else if pct_bp >= 6_666 {
                    2u8
                } else if pct_bp >= 3_333 {
                    1u8
                } else {
                    0u8
                };

                while pr.stage_completed < target_stage {
                    let next_s = pr.stage_completed + 1;
                    pr.stage_completed = next_s;
                    if let Some(cp) = pr
                        .sealed_checkpoints
                        .iter()
                        .find(|c| c.stage_idx == next_s)
                        .cloned()
                    {
                        let pdom = physics_domain_for_cosmic_domain(&pr.domain_id);
                        let (tier_str, n_ok) = if let Some(ds) =
                            corp.science.domain_states.get_mut(&pr.domain_id)
                        {
                            ds.sample_seq = ds.sample_seq.max(pr.sample_seq);
                            let obs = Observation {
                                x1_bp: pr.intensity_bp as i64,
                                x2_bp: pr.tuning_bp as i64,
                                scale_bp: pr.scale_bp as i64,
                                material_idx: pr.material_family.index() as u8,
                                u1_bp: pr.pub_u1,
                                u2_bp: pr.pub_u2,
                                y_bp: cp.outcome.measured_y_bp,
                                heat_bp: cp.outcome.measured_heat_bp,
                                instability_bp: cp.outcome.measured_instability_bp,
                                failure_code: cp.outcome.failure_code,
                                noise_tier: cp.noise_tier,
                                weight_bp: cp.weight_bp,
                                source_kind: SOURCE_BENCH,
                                day: now_day,
                            };
                            let is_lm = next_s == 3
                                && (cp.outcome.failure_code != FAILURE_OK
                                    || pr.scale_bp >= landmark_min_scale
                                    || cp.outcome.measured_y_bp >= landmark_min_y);
                            ds.pool.insert_with_cfg(obs, is_lm, &fit_cfg);
                            ds.fitted = refit_domain_model_with_cfg(
                                &ds.pool,
                                Some(&ds.fitted),
                                &fit_cfg,
                            );
                            ds.last_slice_x2_bp = pr.tuning_bp;
                            ds.last_slice_material = pr.material_family;
                            ds.last_slice_scale_bp = pr.scale_bp;
                            if next_s == 3 && cp.outcome.failure_code != FAILURE_OK {
                                ds.monthly_failures = ds.monthly_failures.saturating_add(1);
                            }
                            (
                                format!("{:?}", ds.fitted.dominant.tier),
                                ds.fitted.n_ok_observations,
                            )
                        } else {
                            ("Init".to_string(), 0)
                        };

                        if next_s == 3 {
                            corp.monthly_rd_acc += pr.cost_escrowed;
                            if let Some(law) = corp.science.physics_laws.get_mut(&pdom) {
                                law.fit_precision_bp =
                                    (law.fit_precision_bp + 240).min(9_800);
                                law.empirical_test_count =
                                    law.empirical_test_count.saturating_add(1);
                                law.samples.push(EmpiricalSamplePoint {
                                    intensity_bp: pr.intensity_bp,
                                    tuning_bp: pr.tuning_bp,
                                    measured_yield_bp: cp.outcome.measured_y_bp,
                                    day: now_day,
                                });
                                if law.samples.len() > sample_cap {
                                    law.samples.remove(0);
                                }
                            }
                            if let Some(mat) = corp.science.materials.get_mut(&pr.material_family) {
                                mat.characterization_bp =
                                    (mat.characterization_bp + 260).min(9_800);
                                mat.empirical_test_count =
                                    mat.empirical_test_count.saturating_add(1);
                                mat.grade_unlocked =
                                    (1 + (mat.characterization_bp / 2_400)).clamp(1, 5) as u8;
                            }
                            sync_science_unlocked_tags_with_data(&data, corp);
                            post_obs_hooks.push((
                                cid.clone(),
                                pr.domain_id.clone(),
                                cp.outcome.measured_y_bp,
                                cp.outcome.measured_heat_bp,
                                cp.outcome.measured_instability_bp,
                                cp.outcome.failure_code,
                            ));
                            if cid == player_cid {
                                notes.push(format!(
                                    "[CORP_ONLY] 🔬 物理探针结项「{}」({}/{}bp · {})：终测产出 {} bp · 热负荷 {} bp · 失稳 {} bp · 状态 {}（拟合 {} · 有效点 {}）",
                                    cosmic_domain_label_zh(&pr.domain_id),
                                    pr.intensity_bp,
                                    pr.tuning_bp,
                                    pr.material_family.label_zh(),
                                    cp.outcome.measured_y_bp,
                                    cp.outcome.measured_heat_bp,
                                    cp.outcome.measured_instability_bp,
                                    failure_code_label_zh(cp.outcome.failure_code),
                                    tier_str,
                                    n_ok
                                ));
                            }
                        } else if cid == player_cid {
                            notes.push(format!(
                                "[CORP_ONLY] 📡 探针阶段 {next_s}/3 回传「{}」({}/{}bp)：初测产出 {} bp · 热 {} bp · 失稳 {} bp",
                                cosmic_domain_label_zh(&pr.domain_id),
                                pr.intensity_bp,
                                pr.tuning_bp,
                                cp.outcome.measured_y_bp,
                                cp.outcome.measured_heat_bp,
                                cp.outcome.measured_instability_bp
                            ));
                        }
                    }
                }

                if pr.days_left == 0 {
                    completed_ids.push(pr.probe_id);
                } else {
                    remaining.push(pr);
                }
            }
            corp.science.active_probes = remaining;
        }
        for pid_done in completed_ids {
            if world.ledger.work_funds.contains_key(&pid_done) {
                let _ = super::work_orders::settle(&mut world.ledger, &pid_done, 0);
            }
        }
    }

    for (cid, dom_id, y, h, inst, fc) in post_obs_hooks {
        let _ = crate::v2::patent_ecosystem::on_science_probe_observed(
            world, &cid, &dom_id, y, h, inst, fc,
        );
    }

    notes
}

#[allow(dead_code)]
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

    let mut rng = DetRng::from_parts(
        &world.rng_secret,
        "v2_sci_sample",
        hash_sample_seed(corp_id, domain_id, sample_seq),
    );
    let noise_roll_bp = rng.range_i64(-10_000, 10_000);
    let clamped_x1 = x1_bp.clamp(1_800, 10_000);
    let clamped_x2 = x2_bp.clamp(0, 10_000);
    let clamped_scale = scale_bp.clamp(2_000, 35_000);
    let day = world.clock.day;

    // Inside daily combat (`DailyLuaCalls == 0`), persist wreckage observation directly inside
    // `corp.science.pending_daily_observations` and flush in batch during `settle_science_and_patents_month` (`B2`)!
    if policy_host::is_in_daily_sim_phase() {
        if let Some(corp) = world.corps.get_mut(corp_id) {
            corp.science
                .pending_daily_observations
                .push(PendingDailyScienceObsV2 {
                    domain_id: domain_id.to_string(),
                    x1_bp: clamped_x1,
                    x2_bp: clamped_x2,
                    scale_bp: clamped_scale,
                    material_family,
                    noise_roll_bp,
                    noise_tier: 3,
                    grant_w,
                    day,
                    kind: PendingObsKindV2::Wreckage,
                });
        }
        return true;
    }

    let req = CosmosSampleRequest {
        domain_id: domain_id.to_string(),
        x1_bp: clamped_x1,
        x2_bp: clamped_x2,
        scale_bp: clamped_scale,
        material_id: material_slug(material_family).to_string(),
        // Unknown enemy coupling state: conservatively pass 0 to avoid leaking enemy tech coupling.
        u1_bp: 0,
        u2_bp: 0,
        noise_roll_bp,
        noise_tier: 3,
    };

    let Ok(truth) = ensure_world_cosmic_truth(world) else {
        return false;
    };
    let data = world.data();
    let Ok(outcome) = policy_host::sample_cosmic_observation_transient(&data, &truth, &req) else {
        return false;
    };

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
            let mut parsed: Vec<RecommendedProbe> = arr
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
                // Guarantee distinct exploration coordinates between conservative, balanced, and frontier tiers
                // even on Day 0 flat priors before any probe points exist.
                if parsed[1].x1_bp == parsed[0].x1_bp && parsed[1].x2_bp == parsed[0].x2_bp {
                    parsed[1].x1_bp = (parsed[0].x1_bp + 2_500).clamp(1_000, 9_000);
                    parsed[1].x2_bp = (parsed[0].x2_bp + 2_000).clamp(1_000, 9_000);
                }
                if (parsed[2].x1_bp == parsed[1].x1_bp && parsed[2].x2_bp == parsed[1].x2_bp)
                    || (parsed[2].x1_bp == parsed[0].x1_bp && parsed[2].x2_bp == parsed[0].x2_bp)
                {
                    parsed[2].x1_bp = (parsed[1].x1_bp + 2_500).clamp(2_000, 9_800);
                    parsed[2].x2_bp = (parsed[1].x2_bp + 2_500).clamp(2_000, 9_800);
                }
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
    let active_opex =
        crate::v2::vic3_economy::fixed_operating_costs_for_world(world, corp, false)
            .2
            .raw();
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
    // `CorpScienceAiInput` concurrently across CPU cores (`daily_pool::daily_par_filter_map` over immutable `&WorldV2`),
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
        crate::v2::daily_pool::daily_par_filter_map(&eligible_cids, |cid| {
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
/// queued combat wreckage observations, and Open-License Patent Royalties (`NpcEco -> Corp`, strictly SFC zero-sum!).
pub fn settle_science_and_patents_month(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    refresh_pending_bench_outcomes_for_world(world);
    let flush_corp_ids: Vec<String> = world.corps.keys().cloned().collect();
    let mut queued_daily_obs: Vec<(String, PendingDailyScienceObsV2)> = Vec::new();
    for cid in &flush_corp_ids {
        if let Some(corp) = world.corps.get(cid) {
            for item in &corp.science.pending_daily_observations {
                queued_daily_obs.push((cid.clone(), item.clone()));
            }
        }
    }
    if !queued_daily_obs.is_empty() {
        let truth = ensure_world_cosmic_truth(world)?;
        let reqs: Vec<CosmosSampleRequest> = queued_daily_obs
            .iter()
            .map(|(_, q)| {
                let (u1_bp, u2_bp) = match q.kind {
                    PendingObsKindV2::Wreckage => (0, 0),
                    PendingObsKindV2::SeaTrial {
                        truth_u1, truth_u2, ..
                    } => (truth_u1, truth_u2),
                };
                CosmosSampleRequest {
                    domain_id: q.domain_id.clone(),
                    x1_bp: q.x1_bp,
                    x2_bp: q.x2_bp,
                    scale_bp: q.scale_bp,
                    material_id: material_slug(q.material_family).to_string(),
                    u1_bp,
                    u2_bp,
                    noise_roll_bp: q.noise_roll_bp,
                    noise_tier: q.noise_tier,
                }
            })
            .collect();
        let outcomes =
            policy_host::sample_cosmic_observations_batch_transient(world.data(), &truth, &reqs)?;
        let fit_cfg = fitting_cfg_for_world(world);
        let sample_cap = world
            .data()
            .u32_at(
                "/physics/subtypes_and_fitting/fees_and_gates/legacy_sample_history_cap",
                24,
            )
            .max(4) as usize;
        // 1. Ensure domain states exist, record SeaTrial legacy samples in exact original order
        //    (multiple cosmic domains can share one PhysicsDomain), and group (pool insert + refit)
        //    by independent `(cid, domain_id)` preserving exact intra-group observation order!
        type RefitItem = (Observation, bool, Option<u32>);
        let mut grouped: BTreeMap<(String, String), Vec<RefitItem>> = BTreeMap::new();
        for ((cid, q), outcome) in queued_daily_obs.into_iter().zip(outcomes.into_iter()) {
            let Some(corp) = world.corps.get_mut(&cid) else {
                continue;
            };
            ensure_corp_domain_states(&mut corp.science);
            match q.kind {
                PendingObsKindV2::Wreckage => {
                    if corp.science.domain_states.contains_key(&q.domain_id) {
                        let obs = Observation {
                            x1_bp: q.x1_bp,
                            x2_bp: q.x2_bp,
                            scale_bp: q.scale_bp,
                            material_idx: q.material_family.index() as u8,
                            u1_bp: 0,
                            u2_bp: 0,
                            y_bp: outcome.measured_y_bp,
                            heat_bp: outcome.measured_heat_bp,
                            instability_bp: outcome.measured_instability_bp,
                            failure_code: outcome.failure_code,
                            noise_tier: outcome.noise_tier,
                            weight_bp: q.grant_w,
                            source_kind: SOURCE_WRECKAGE,
                            day: q.day,
                        };
                        grouped
                            .entry((cid, q.domain_id))
                            .or_default()
                            .push((obs, false, None));
                    }
                }
                PendingObsKindV2::SeaTrial { pub_u1, pub_u2, .. } => {
                    if corp.science.domain_states.contains_key(&q.domain_id) {
                        let obs = Observation {
                            x1_bp: q.x1_bp,
                            x2_bp: q.x2_bp,
                            scale_bp: q.scale_bp,
                            material_idx: q.material_family.index() as u8,
                            u1_bp: pub_u1,
                            u2_bp: pub_u2,
                            y_bp: outcome.measured_y_bp,
                            heat_bp: outcome.measured_heat_bp,
                            instability_bp: outcome.measured_instability_bp,
                            failure_code: outcome.failure_code,
                            noise_tier: outcome.noise_tier,
                            weight_bp: q.grant_w,
                            source_kind: SOURCE_SEA_TRIAL,
                            day: q.day,
                        };
                        grouped
                            .entry((cid, q.domain_id.clone()))
                            .or_default()
                            .push((obs, true, Some(q.scale_bp.max(0) as u32)));
                    }
                    let pdom = physics_domain_for_cosmic_domain(&q.domain_id);
                    if let Some(law) = corp.science.physics_laws.get_mut(&pdom) {
                        law.samples.push(EmpiricalSamplePoint {
                            intensity_bp: q.x1_bp.clamp(0, u16::MAX as i64) as u16,
                            tuning_bp: q.x2_bp.clamp(0, u16::MAX as i64) as u16,
                            measured_yield_bp: outcome.measured_y_bp,
                            day: q.day,
                        });
                        if law.samples.len() > sample_cap {
                            law.samples.remove(0);
                        }
                    }
                }
            }
        }
        // 2. Execute pool insertions & empirical model refits in parallel across independent `(cid, domain_id)` groups.
        let mut refit_tasks: Vec<(
            String,
            String,
            ObservationPool,
            FittedDomainModel,
            u32,
            Vec<RefitItem>,
        )> = Vec::with_capacity(grouped.len());
        for ((cid, dom_id), items) in grouped {
            if let Some(ds) = world
                .corps
                .get_mut(&cid)
                .and_then(|c| c.science.domain_states.get_mut(&dom_id))
            {
                let pool = std::mem::take(&mut ds.pool);
                let fitted = std::mem::take(&mut ds.fitted);
                let last_scale = ds.last_slice_scale_bp;
                refit_tasks.push((cid, dom_id, pool, fitted, last_scale, items));
            }
        }
        let run_refit_group = |(_cid, _dom_id, pool, fitted, last_scale, items): &mut (
            String,
            String,
            ObservationPool,
            FittedDomainModel,
            u32,
            Vec<RefitItem>,
        )| {
            for (obs, is_landmark, opt_scale) in items.drain(..) {
                pool.insert_with_cfg(obs, is_landmark, &fit_cfg);
                *fitted = refit_domain_model_with_cfg(&*pool, Some(&*fitted), &fit_cfg);
                if let Some(sc) = opt_scale {
                    *last_scale = sc;
                }
            }
        };
        if refit_tasks.len() >= 2 {
            crate::v2::daily_pool::daily_par_for_each_mut(&mut refit_tasks, run_refit_group);
        } else {
            for task in &mut refit_tasks {
                run_refit_group(task);
            }
        }
        for (cid, dom_id, pool, fitted, last_scale, _) in refit_tasks {
            if let Some(ds) = world
                .corps
                .get_mut(&cid)
                .and_then(|c| c.science.domain_states.get_mut(&dom_id))
            {
                ds.pool = pool;
                ds.fitted = fitted;
                ds.last_slice_scale_bp = last_scale;
            }
        }
        // Only clear persisted daily observation queues AFTER TruthHost evaluation and pool commit succeed!
        for cid in &flush_corp_ids {
            if let Some(corp) = world.corps.get_mut(cid) {
                corp.science.pending_daily_observations.clear();
            }
        }
    }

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
    for cid in &corp_ids {
        if let Some(c) = world.corps.get_mut(cid) {
            if c.science.physics_laws.is_empty() {
                c.science = init_corp_science_with_data(&world.rng_secret, &data);
            }
        }
    }

    // Pre-evaluate all Open-License Patent Royalty Lua estimates in parallel across corps.
    let mut royalty_jobs: Vec<(String, usize, u32, bool, i64)> = Vec::new();
    for cid in &corp_ids {
        let Some(c) = world.corps.get(cid) else {
            continue;
        };
        let is_syndicate = c.doctrine == CorpDoctrine::PatentSyndicate;
        let trade_pacts = world
            .polities
            .get(&c.host_polity_id)
            .map(|p| {
                p.diplomacy
                    .values()
                    .filter(|d| matches!(d, crate::v2::types::DiplomaticState::TradePact))
                    .count()
            })
            .unwrap_or(0) as i64;
        for (idx, pat) in c.science.patents.values().enumerate() {
            if pat.policy == PatentPolicy::OpenLicense {
                royalty_jobs.push((
                    cid.clone(),
                    idx,
                    pat.innovation_score_bp,
                    is_syndicate,
                    trade_pacts,
                ));
            }
        }
    }

    let eval_royalty_job = |(cid, idx, inno_bp, is_syndicate, trade_pacts): &(
        String,
        usize,
        u32,
        bool,
        i64,
    )| -> Result<((String, usize), Milli), CoreError> {
        let roy_out = policy_host::eval_data_lua_policy(
            &data,
            "science/component_and_lab.lua",
            "evaluate_lab_monthly_and_royalties",
            &serde_json::json!({
                "mode": "estimate_royalty",
                "is_open_license": true,
                "innovation_score_bp": *inno_bp,
                "is_patent_syndicate": *is_syndicate,
                "trade_pacts": *trade_pacts,
            }),
        )?;
        let est = Milli(roy_out["eff_royalty_milli"].as_i64().unwrap_or(0));
        Ok(((cid.clone(), *idx), est))
    };

    let royalty_results: Vec<((String, usize), Milli)> = if royalty_jobs.len() >= 2 {
        crate::v2::daily_pool::daily_par_try_map(&royalty_jobs, eval_royalty_job)?
    } else {
        royalty_jobs
            .iter()
            .map(eval_royalty_job)
            .collect::<Result<Vec<_>, _>>()?
    };
    let mut royalty_est_map: BTreeMap<(String, usize), Milli> = BTreeMap::new();
    for (k, v) in royalty_results {
        royalty_est_map.insert(k, v);
    }

    // Pass 1 (Sequential in exact sorted `cid` order): cash transfers, physical lab catalysts,
    // and Open-License Patent Royalty ledger transfers from shared NPC payers.
    struct CorpScienceMonthPass1 {
        paid_basic: Milli,
        paid_mat: Milli,
        total_sci_paid: Milli,
        energy_catalyst: bool,
        mat_catalysts: [bool; 4],
        open_mature_count: u32,
        total_royalties: Milli,
        novelty_openness_bp: i64,
        edu_openness_bp: i64,
        orthodoxy_convergence_bp: i64,
        researcher_bp: i64,
        research_talent_kpi_bp: i64,
        has_peer_review_autonomy: bool,
        has_property_registry: bool,
        has_corp_cross_audit: bool,
    }

    let mut pass1_by_corp: BTreeMap<String, CorpScienceMonthPass1> = BTreeMap::new();
    for cid in &corp_ids {
        let unified_frontiers_active = world
            .contracts
            .patent_ecosystem
            .corp_rd_plans
            .get(cid)
            .is_some_and(|p| !p.active_frontiers.is_empty());

        let (host_pid, hq_sys, receivership, want_basic, want_mat) = {
            let Some(c) = world.corps.get(cid) else {
                continue;
            };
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
            .get(cid)
            .map(|c| {
                let active_opex =
                    crate::v2::vic3_economy::fixed_operating_costs_for_world(world, c, false).2;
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
        let patent_snapshots: Vec<(String, PatentPolicy, u32)> = world
            .corps
            .get(cid)
            .map(|c| {
                c.science
                    .patents
                    .values()
                    .map(|p| (p.id.clone(), p.policy, p.months_licensed))
                    .collect()
            })
            .unwrap_or_default();

        let mut total_royalties = Milli::ZERO;
        let mut open_mature_count = 0u32;

        for (idx, (pat_id, policy, months_lic)) in patent_snapshots.into_iter().enumerate() {
            if policy != PatentPolicy::OpenLicense {
                continue;
            }
            let est = royalty_est_map
                .get(&(cid.clone(), idx))
                .copied()
                .unwrap_or(Milli::ZERO);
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
            if let Some(c) = world.corps.get_mut(cid) {
                if let Some(pat) = c.science.patents.get_mut(&pat_id) {
                    pat.monthly_royalty_est = est;
                    pat.total_royalties_earned += pay;
                    pat.months_licensed += 1;
                }
            }
        }

        let host_soc = crate::v2::society::effects::authoritative_polity_effects(world, &host_pid);
        pass1_by_corp.insert(
            cid.clone(),
            CorpScienceMonthPass1 {
                paid_basic,
                paid_mat,
                total_sci_paid,
                energy_catalyst,
                mat_catalysts,
                open_mature_count,
                total_royalties,
                novelty_openness_bp: host_soc.theta_bp[4],
                edu_openness_bp: host_soc.hooks.edu_openness_bp,
                orthodoxy_convergence_bp: host_soc.hooks.orthodoxy_convergence_bp,
                researcher_bp: host_soc.hooks.researcher_bp,
                research_talent_kpi_bp: host_soc.research_talent_kpi_bp,
                has_peer_review_autonomy: host_soc.has_peer_review_autonomy,
                has_property_registry: host_soc.has_property_registry,
                has_corp_cross_audit: host_soc.has_corp_cross_audit,
            },
        );
    }

    // Pass 2 (Parallel across independent corporations in exact sorted `cid` order):
    // Basic Science Physics Law Fitting, Materials Science Characterization, unlocked tags,
    // un-certified draft spec refresh, and per-corp note collection.
    let player_corp_id = world.player_corp_id.clone();
    let mut corp_muts: Vec<(&String, &mut CorpState, Vec<String>)> = world
        .corps
        .iter_mut()
        .map(|(cid, corp)| (cid, corp, Vec::new()))
        .collect();
    let eval_corp_lab = |(cid, corp, out_notes): &mut (&String, &mut CorpState, Vec<String>)| -> Result<(), CoreError> {
        let cid: &String = *cid;
        let corp: &mut CorpState = *corp;
        let Some(p1) = pass1_by_corp.get(cid) else {
            return Ok(());
        };
        let mut local_notes = Vec::new();
            corp.monthly_rd_acc += p1.total_sci_paid;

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
                        "has_catalyst": p1.mat_catalysts[fam.index()],
                    })
                })
                .collect();

            let lab_out = policy_host::eval_data_lua_policy(
                &data,
                "science/component_and_lab.lua",
                "evaluate_lab_monthly_and_royalties",
                &serde_json::json!({
                    "mode": "monthly_lab",
                    "is_skunkworks": corp.doctrine == CorpDoctrine::SkunkWorks,
                    "paid_basic_milli": p1.paid_basic.raw(),
                    "energy_catalyst": p1.energy_catalyst,
                    "laws": laws_json,
                    "paid_mat_milli": p1.paid_mat.raw(),
                    "materials": mats_json,
                    "open_mature_count": p1.open_mature_count,
                    "novelty_openness_bp": p1.novelty_openness_bp,
                    "edu_openness_bp": p1.edu_openness_bp,
                    "orthodoxy_convergence_bp": p1.orthodoxy_convergence_bp,
                    "researcher_bp": p1.researcher_bp,
                    "research_talent_kpi_bp": p1.research_talent_kpi_bp,
                    "has_peer_review_autonomy": p1.has_peer_review_autonomy,
                    "has_property_registry": p1.has_property_registry,
                    "has_corp_cross_audit": p1.has_corp_cross_audit,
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
                            local_notes.push(format!(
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
            let has_uncertified = corp
                .science
                .components
                .values()
                .any(|d| !d.is_baseline_gen0 && d.stage != ComponentDevStage::Certified);
            if has_uncertified {
                let sci = &mut corp.science;
                let physics_laws = &sci.physics_laws;
                let materials = &sci.materials;
                let domain_states = &sci.domain_states;
                let components = &mut sci.components;
                let reliability_telemetry = &mut sci.reliability_telemetry;
                for d in components.values_mut() {
                    if !d.is_baseline_gen0 && d.stage != ComponentDevStage::Certified {
                        let mut refreshed = evaluate_component_specs_from_parts(
                            &data,
                            Some(&luts),
                            physics_laws,
                            materials,
                            domain_states,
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
                        let tel = reliability_telemetry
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
            }

            if p1.total_royalties.raw() > 0 {
                corp.monthly_revenue_acc += p1.total_royalties;
                corp.science.royalties_this_month += p1.total_royalties;
                if cid == &player_corp_id {
                    local_notes.push(format!(
                        "[CORP_ONLY] 专利组合月度授权版税到账 {} 贸易额（开放授权 {} 项）",
                        fmt_milli(p1.total_royalties),
                        corp.science
                            .patents
                            .values()
                            .filter(|p| p.policy == PatentPolicy::OpenLicense)
                            .count()
                    ));
                }
            }
            corp.science.npc_tech_diffusion_bp = lab_out["npc_tech_diffusion_bp"]
                .as_u64()
                .unwrap_or(0) as u32;

        *out_notes = local_notes;
        Ok(())
    };

    if corp_muts.len() >= 2 {
        crate::v2::daily_pool::daily_par_try_for_each_mut(&mut corp_muts, eval_corp_lab)?;
    } else {
        for item in &mut corp_muts {
            eval_corp_lab(item)?;
        }
    }
    for (_, _, local_notes) in corp_muts {
        notes.extend(local_notes);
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
            for _ in 0..20 {
                let _ = step_science_bench_tests_day(&mut world_a);
                let _ = step_science_bench_tests_day(&mut world_b);
            }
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
            for _ in 0..20 {
                let _ = step_science_bench_tests_day(&mut world_a);
                let _ = step_science_bench_tests_day(&mut world_b);
            }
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

        // 3. Advance the timed 3-stage iterative probe to completion (18 days) -> within `<= 250 bp` now has paid coverage!
        for _ in 0..20 {
            let _ = step_science_bench_tests_day(&mut world);
        }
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
    fn timed_iterative_probe_reveals_three_stages_and_fair_cancel_conserves_money() {
        let spec = GalaxySpec {
            map_seed: "p2_timed_probe_cancel_seed".into(),
            system_count: 24,
            empire_count: 3,
            use_static_test_map: false,
        };
        let mut world = new_world_v2(
            "room_timed_probe".into(),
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
        let bal0 = world.ledger.balance(&AccountId::Corp(cid.clone()));
        let dom = "magnetic_torch_propulsion";
        let obs_before = world.corps[&cid].science.domain_states[dom]
            .pool
            .all_observations()
            .len();

        schedule_science_probe(
            &mut world,
            &cid,
            dom,
            6_200,
            5_100,
            MaterialFamily::Superalloy,
            12_000,
            "timed_probe_cancel_1",
        )
        .unwrap();
        assert_eq!(world.corps[&cid].science.active_probes.len(), 1);
        let probe_id = world.corps[&cid].science.active_probes[0].probe_id.clone();
        assert_eq!(world.corps[&cid].science.active_probes[0].stage_completed, 0);

        // Advance 12 days -> stages 1 and 2 must be recorded progressively!
        for _ in 0..12 {
            let _ = step_science_bench_tests_day(&mut world);
        }
        assert_eq!(world.corps[&cid].science.active_probes[0].stage_completed, 2);
        let obs_mid = world.corps[&cid].science.domain_states[dom]
            .pool
            .all_observations()
            .len();
        assert!(obs_mid >= obs_before + 2, "Stages 1 & 2 must progressively log interim readings");

        // Cancel early -> pro-rata refund returned AND interim observations retained!
        let bal_before_cancel = world.ledger.balance(&AccountId::Corp(cid.clone()));
        let msg = cancel_science_probe(&mut world, &cid, &probe_id).unwrap();
        assert!(msg.contains("阶段 2/3"));
        assert!(world.corps[&cid].science.active_probes.is_empty());
        let bal_after_cancel = world.ledger.balance(&AccountId::Corp(cid.clone()));
        assert!(bal_after_cancel > bal_before_cancel && bal_after_cancel < bal0);
        assert_eq!(
            world.corps[&cid].science.domain_states[dom]
                .pool
                .all_observations()
                .len(),
            obs_mid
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

        // Increase `sea_trial_cycle_weight` from 28 -> 240 in a modified Layer-1 data bundle
        // (updating both `merged_json_root` for live Lua `DATA` and typed struct + `bundle_hash`).
        let mut mod_data = (*base_data).clone();
        mod_data.bundle_hash = format!("{}-duane-weight-240", mod_data.bundle_hash);
        mod_data.maintenance_and_reliability.duane_reliability.sea_trial_cycle_weight = 240;
        *mod_data
            .merged_json_root
            .pointer_mut(
                "/shipbuilding/maintenance_and_reliability/duane_reliability/sea_trial_cycle_weight",
            )
            .expect("duane sea_trial_cycle_weight pointer must exist") = serde_json::json!(240);
        let mod_luts = policy_host::V2LuaPolicyHost::compile_and_bake(std::sync::Arc::new(
            mod_data.clone(),
        ))
        .unwrap()
        .luts();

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
            &mod_luts,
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

    #[test]
    fn b2_m1_concurrent_bench_tests_and_daily_observations_persist_across_serde_and_lua_reload() {
        let spec = GalaxySpec {
            map_seed: "b2_m1_persisted_bench_and_daily_obs_seed".into(),
            system_count: 24,
            empire_count: 3,
            use_static_test_map: false,
        };
        let mut world = new_world_v2(
            "room_b2_m1_persist".into(),
            &spec,
            "星穹皇室".into(),
            "天工实验动力厂".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .expect("new_world_v2 should succeed");
        let cid = world.player_corp_id.clone();

        // Design two distinct prototypes in the SAME physics domain (`magnetic_torch_propulsion`).
        design_component_prototype(
            &mut world,
            &cid,
            "青鸾-A 磁炬试车件".into(),
            ComponentCategory::Thruster,
            "plasma_pinch".into(),
            MaterialFamily::Superalloy,
            "proc_standard".into(),
            6_200,
            5_400,
        )
        .unwrap();
        design_component_prototype(
            &mut world,
            &cid,
            "青鸾-B 磁炬试车件".into(),
            ComponentCategory::Thruster,
            "plasma_pinch".into(),
            MaterialFamily::Superalloy,
            "proc_standard".into(),
            6_600,
            5_800,
        )
        .unwrap();

        let comp_a_id = world.corps[&cid]
            .science
            .components
            .values()
            .find(|c| c.name == "青鸾-A 磁炬试车件")
            .unwrap()
            .id
            .clone();
        let comp_b_id = world.corps[&cid]
            .science
            .components
            .values()
            .find(|c| c.name == "青鸾-B 磁炬试车件")
            .unwrap()
            .id
            .clone();

    let mut cancelled = world.clone();
    let acc = AccountId::Corp(cid.clone());
    let before = cancelled.ledger.balance(&acc);
    run_component_bench_test(&mut cancelled, &cid, &comp_a_id).unwrap();
    let mut mid = cancelled.clone();
    cancel_bench(&mut cancelled, &cid, &comp_a_id).unwrap();
    assert_eq!(cancelled.ledger.balance(&acc), before);
    assert_eq!(
        cancelled.corps[&cid].science.components[&comp_a_id].stage,
        ComponentDevStage::Draft
    );
    assert!(cancelled.corps[&cid]
        .science
        .staged_bench_outcomes
        .is_empty());
    cancelled.ledger.verify_invariants().unwrap();
    step_science_bench_tests_day(&mut mid);
    let f = &mid.ledger.work_funds[&bench_id(&cid, &comp_a_id)];
    let expected =
        mid.ledger.balance(&acc) + Milli(f.amount.raw() * (f.total as i64 - 1) / f.total as i64);
    cancel_bench(&mut mid, &cid, &comp_a_id).unwrap();
    assert_eq!(mid.ledger.balance(&acc), expected);
    mid.ledger.verify_invariants().unwrap();

        // Start BOTH bench tests concurrently in the same week & same domain.
        run_component_bench_test(&mut world, &cid, &comp_a_id).unwrap();
        run_component_bench_test(&mut world, &cid, &comp_b_id).unwrap();

        let st_a_before = world.corps[&cid].science.staged_bench_outcomes[&comp_a_id].clone();
        let st_b_before = world.corps[&cid].science.staged_bench_outcomes[&comp_b_id].clone();
        assert_eq!(st_a_before.reserved_sample_seq, 1);
        assert_eq!(st_b_before.reserved_sample_seq, 2);
        assert_ne!(
            st_a_before.reserved_sample_seq,
            st_b_before.reserved_sample_seq
        );
        assert_ne!(st_a_before.outcome.measured_y_bp, 14_777);
        assert_ne!(st_b_before.outcome.measured_y_bp, 14_777);
        assert_eq!(
            world.corps[&cid].science.domain_states["magnetic_torch_propulsion"].sample_seq,
            2
        );

        // Record daily wreckage & daily sea-trial observations inside daily sim phase (`0` Lua calls!).
        let (wreck_ok, wreck_lua_calls) = policy_host::run_in_daily_sim_phase(|| {
            record_wreckage_science_observation(
                &mut world,
                &cid,
                "enemy_bp_b2_persist",
                "heavy_naval_ordnance",
                6_400,
                5_100,
                MaterialFamily::Superalloy,
                12_000,
            )
        });
        assert!(wreck_ok);
        assert_eq!(wreck_lua_calls, 0);

        let sample_bp = world.corps[&cid]
            .blueprints
            .values()
            .next()
            .expect("starter blueprint present")
            .clone();
        let (sea_gain, sea_lua_calls) = policy_host::run_in_daily_sim_phase(|| {
            record_whole_ship_sea_trial_feedback_world(&mut world, &cid, &sample_bp)
        });
        assert!(sea_gain > 0);
        assert_eq!(sea_lua_calls, 0);
        let pending_count_before = world.corps[&cid].science.pending_daily_observations.len();
        assert!(pending_count_before >= 2);

        // Advance 3 ordinary days mid-test with 0 daily Lua calls.
        for _ in 0..3 {
            world.clock.day += 1;
            let (notes, daily_lua) = policy_host::run_in_daily_sim_phase(|| {
                step_science_bench_tests_day(&mut world)
            });
            assert!(notes.is_empty());
            assert_eq!(daily_lua, 0);
        }

        // Full `serde_json` save/reload round-trip mid-test (proving zero reliance on process-global statics!).
        let saved_json = serde_json::to_string(&world).expect("WorldV2 serialize");
        let mut reloaded: WorldV2 = serde_json::from_str(&saved_json).expect("WorldV2 deserialize");
        reloaded.bind_official_base();

        assert_eq!(
            reloaded.corps[&cid].science.staged_bench_outcomes[&comp_a_id].reserved_sample_seq,
            1
        );
        assert_eq!(
            reloaded.corps[&cid].science.staged_bench_outcomes[&comp_b_id].reserved_sample_seq,
            2
        );
        assert_eq!(
            reloaded.corps[&cid].science.pending_daily_observations.len(),
            pending_count_before
        );

        // Hot-reload a custom `cosmos/eval.lua` override mid-test (`update_runtime_bundle_v2` -> `refresh_pending_bench_outcomes_for_world`).
        let mut mod_data = (*CompiledV2Data::official_base()).clone();
        mod_data.bundle_hash.push_str("-b2-m1-custom-eval");
        let eval_src = mod_data
            .lua_sources
            .get_mut("cosmos/eval.lua")
            .expect("cosmos/eval.lua present");
        *eval_src = eval_src.replace(
            "measured_y_bp = CTX.clamp(y_true + y_noise, 2500, 17500),",
            "measured_y_bp = 14777,",
        );
        let rules_clone = reloaded.rules_cfg.clone();
        crate::v2::engine::update_runtime_bundle_v2(
            &mut reloaded,
            std::sync::Arc::new(mod_data),
            policy_host::official_base_luts(),
            rules_clone,
        );

        // Reserved sequence numbers must be reused without inflation, and outcomes updated to custom `eval.lua`!
        assert_eq!(
            reloaded.corps[&cid].science.staged_bench_outcomes[&comp_a_id].reserved_sample_seq,
            1
        );
        assert_eq!(
            reloaded.corps[&cid].science.staged_bench_outcomes[&comp_b_id].reserved_sample_seq,
            2
        );
        assert_eq!(
            reloaded.corps[&cid].science.staged_bench_outcomes[&comp_a_id]
                .outcome
                .measured_y_bp,
            14_777
        );
        assert_eq!(
            reloaded.corps[&cid].science.staged_bench_outcomes[&comp_b_id]
                .outcome
                .measured_y_bp,
            14_777
        );

        // Complete the remaining 5 bench-test days strictly inside daily sim phase (`0` daily Lua calls!).
        let mut completed_notes = Vec::new();
        for _ in 0..5 {
            reloaded.clock.day += 1;
            let (notes, daily_lua) = policy_host::run_in_daily_sim_phase(|| {
                step_science_bench_tests_day(&mut reloaded)
            });
            assert_eq!(
                daily_lua, 0,
                "bench test completion day must execute strictly 0 daily Lua VM calls"
            );
            completed_notes.extend(notes);
        }
        assert!(!completed_notes.is_empty());
        assert!(reloaded.corps[&cid].science.staged_bench_outcomes.is_empty());
        assert_eq!(
            reloaded.corps[&cid].science.components[&comp_a_id]
                .last_report
                .as_ref()
                .expect("comp_a report")
                .measured_yield_bp,
            14_777
        );
        assert_eq!(
            reloaded.corps[&cid].science.components[&comp_b_id]
                .last_report
                .as_ref()
                .expect("comp_b report")
                .measured_yield_bp,
            14_777
        );

        // Flush persisted daily wreckage & sea-trial observations at month-end through custom `cosmos/eval.lua`!
        settle_science_and_patents_month(&mut reloaded).unwrap();
        assert!(
            reloaded.corps[&cid]
                .science
                .pending_daily_observations
                .is_empty()
        );
        let wreck_obs = reloaded.corps[&cid].science.domain_states["heavy_naval_ordnance"]
            .pool
            .all_observations();
        assert!(
            wreck_obs
                .iter()
                .any(|o| o.source_kind == SOURCE_WRECKAGE && o.y_bp == 14_777),
            "persisted daily wreckage observation must flush via month-end TruthHost custom eval.lua"
        );
        let has_sea_trial_flushed = reloaded.corps[&cid]
            .science
            .domain_states
            .values()
            .flat_map(|ds| ds.pool.all_observations())
            .any(|o| o.source_kind == SOURCE_SEA_TRIAL && o.y_bp == 14_777);
        assert!(
            has_sea_trial_flushed,
            "persisted daily sea-trial observation must flush via month-end TruthHost custom eval.lua"
        );
        reloaded.ledger.verify_invariants().unwrap();
    }
}

