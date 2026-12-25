//! Authentic Physics-Law Fitting, Materials Science Characterization,
//! Subsystem Prototype Bench-Testing, Iterative Engineering Refinement, and Patent Registry.
//!
//! Hard engineering invariants:
//! - 100% pure-integer fixed-point math (`Milli(i64)` / `i64` / `i128` / `bp`), ZERO `f64`.
//! - Deterministic `BTreeMap` / `BTreeSet` iteration only (ZERO `HashMap`).
//! - Hidden `true_*` physical/material constants derive from `world.rng_secret` and NEVER leak to `SeatView`.
//! - All research budgets, bench-test outlays, patent filing fees, and NPC licensing royalties
//!   settle strictly through `world.ledger` honoring SFC I1–I4.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::hooks::CoreError;
use crate::milli::Milli;
use crate::v2::types::{
    compute_duane_matured_reliability_bp, AccountId, CertifiedComponentSnapshotV2,
    ComponentCategory, ComponentDesignV2, ComponentDevStage, ComponentReliabilityTelemetry,
    ComponentSpecsV2, ComponentTestReport, CorpDoctrine, CorpScienceBook, CorpState, DetRng,
    EmpiricalSamplePoint, ItemKey, JitProcurementChannel, LocationId, MaterialFamily,
    MaterialScienceState, OwnerId, PatentPolicy, PatentRecordV2, PhysicsDomain, PhysicsLawState,
    WorldV2,
};
use crate::v2::vic3_economy;

const PATENT_FILING_FEE_TRADE: i64 = 120;
const BENCH_TEST_CASH_COST_TRADE: i64 = 55;

#[inline]
fn round_div_i128(num: i128, den: i128) -> i128 {
    if den <= 0 {
        return 0;
    }
    if num >= 0 {
        (num + den / 2) / den
    } else {
        (num - den / 2) / den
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
    pub material_family: MaterialFamily,
    pub process_id: String,
    pub process_unlocked: bool,
    pub predicted_yield_bp: i64,
    pub uncertainty_band_bp: u32,
    pub estimated_sweet_spot_bp: i64,
    pub estimated_safe_intensity_bp: i64,
    pub predicted_specs: ComponentSpecsV2,
}

/// Check whether a manufacturing process is unlocked by the corporation's Materials Science characterization.
pub fn is_process_unlocked(science: &CorpScienceBook, unlocked_tags: &std::collections::BTreeSet<String>, process_id: &str) -> bool {
    match process_id {
        "proc_standard" | "proc_budget_cast" => true,
        "proc_precision_light" => {
            unlocked_tags.contains("proc_precision_light")
                || science
                    .materials
                    .get(&MaterialFamily::Nanocomposite)
                    .is_some_and(|m| m.characterization_bp >= 5_000)
        }
        "proc_mil_spec" => {
            unlocked_tags.contains("proc_mil_spec")
                || science
                    .materials
                    .get(&MaterialFamily::Superalloy)
                    .is_some_and(|m| m.characterization_bp >= 5_000)
                || science
                    .materials
                    .get(&MaterialFamily::MetamaterialArmor)
                    .is_some_and(|m| m.characterization_bp >= 5_000)
        }
        "proc_cryo_thermal" => {
            unlocked_tags.contains("proc_cryo_thermal")
                || science
                    .materials
                    .get(&MaterialFamily::Superconductor)
                    .is_some_and(|m| m.characterization_bp >= 5_600)
        }
        _ => false,
    }
}

/// Initialize the corporation's Physics Laws, Material Families, and 15 Certified Gen-0 Baseline Subsystems.
pub fn init_corp_science(rng_secret: &str) -> CorpScienceBook {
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
                fit_precision_bp: 3_000,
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
                characterization_bp: 3_800,
                grade_unlocked: 1,
                allocated_weight_bp: 2_500,
                empirical_test_count: 0,
                samples: Vec::new(),
            },
        );
    }

    let mut book = CorpScienceBook {
        royalties_this_month: Milli::ZERO,
        basic_monthly_budget: Milli::from_int(60),
        materials_monthly_budget: Milli::from_int(60),
        physics_laws,
        materials,
        components: BTreeMap::new(),
        patents: BTreeMap::new(),
        npc_tech_diffusion_bp: 0,
        certified_snapshots: BTreeMap::new(),
        sea_trialed_signatures: std::collections::BTreeSet::new(),
        reliability_telemetry: BTreeMap::new(),
        maintenance_summary: crate::v2::types::CorpMaintenanceSummary::default(),
    };

    // Seed Certified Gen-0 Baseline Off-the-Shelf Components across ALL 7 Categories with orthogonal mission trade-offs!
    let gen0_defs: &[(&str, &str, ComponentCategory, &str, MaterialFamily, u16, u16)] = &[
        // 1. Thruster (propulsion_shop)
        (
            "comp_gen0_thruster",
            "电热矢量推进器 Mk.0",
            ComponentCategory::Thruster,
            "plasma_pinch",
            MaterialFamily::Superalloy,
            4_200,
            5_000,
        ),
        (
            "comp_gen0_chem_thruster",
            "高压化学矢量引擎 Mk.0",
            ComponentCategory::Thruster,
            "chemical_vector",
            MaterialFamily::Superalloy,
            4_200,
            5_000,
        ),
        (
            "comp_gen0_ion_thruster",
            "远航霍尔离子引擎 Mk.0",
            ComponentCategory::Thruster,
            "ion_cruiser",
            MaterialFamily::Nanocomposite,
            4_200,
            5_000,
        ),
        // 2. Reactor (power_shop)
        (
            "comp_gen0_reactor",
            "重水模块化裂变堆 Mk.0",
            ComponentCategory::Reactor,
            "fission_pile",
            MaterialFamily::Superalloy,
            4_200,
            5_000,
        ),
        (
            "comp_gen0_fusion_reactor",
            "紧凑型托卡马克聚变堆 Mk.0",
            ComponentCategory::Reactor,
            "compact_fusion",
            MaterialFamily::Superconductor,
            4_200,
            5_000,
        ),
        (
            "comp_gen0_pulse_reactor",
            "轻质脉冲电容爆发堆 Mk.0",
            ComponentCategory::Reactor,
            "capacitor_pulse",
            MaterialFamily::Superconductor,
            4_200,
            5_000,
        ),
        // 3. HullShell (structures_shop) — Mandatory 1 hull_shell slot on every ship!
        (
            "comp_gen0_shell_ceramic",
            "复合陶钢重装船壳 Mk.0",
            ComponentCategory::HullShell,
            "composite_ceramic",
            MaterialFamily::MetamaterialArmor,
            4_200,
            5_000,
        ),
        (
            "comp_gen0_shell_mirror",
            "烧蚀镜面抗激光船壳 Mk.0",
            ComponentCategory::HullShell,
            "ablative_mirror",
            MaterialFamily::Nanocomposite,
            4_200,
            5_000,
        ),
        (
            "comp_gen0_shell_nanoweave",
            "碳纳米轻量化龙骨船壳 Mk.0",
            ComponentCategory::HullShell,
            "nanoweave_frame",
            MaterialFamily::Nanocomposite,
            4_200,
            5_000,
        ),
        (
            "comp_gen0_shell_stealth",
            "低特征吸波隐身船壳 Mk.0",
            ComponentCategory::HullShell,
            "stealth_ram",
            MaterialFamily::MetamaterialArmor,
            4_200,
            5_000,
        ),
        (
            "comp_gen0_armor",
            "均质复合外挂装甲 Mk.0",
            ComponentCategory::HullShell,
            "reactive_armor",
            MaterialFamily::MetamaterialArmor,
            4_200,
            5_000,
        ),
        // 4. Cabin (habitat_shop)
        (
            "comp_gen0_crew_hab",
            "远征维生居住舱 Mk.0",
            ComponentCategory::Cabin,
            "crew_habitat",
            MaterialFamily::Nanocomposite,
            4_000,
            5_000,
        ),
        (
            "comp_gen0_dmg_ctrl",
            "自动化损管抢修舱 Mk.0",
            ComponentCategory::Cabin,
            "damage_control",
            MaterialFamily::Superalloy,
            4_200,
            5_000,
        ),
        (
            "comp_gen0_flag_cmd",
            "舰队旗舰战术指挥舱 Mk.0",
            ComponentCategory::Cabin,
            "flag_command",
            MaterialFamily::Superconductor,
            4_200,
            5_000,
        ),
        (
            "comp_gen0_brace",
            "龙骨承力加强舱 Mk.0",
            ComponentCategory::Cabin,
            "keel_brace",
            MaterialFamily::Superalloy,
            4_200,
            5_000,
        ),
        (
            "comp_gen0_fuel",
            "高压推进剂增程燃料舱 Mk.0",
            ComponentCategory::Cabin,
            "fuel_bunker",
            MaterialFamily::Nanocomposite,
            4_200,
            5_000,
        ),
        (
            "comp_gen0_mining",
            "深空激光选矿阵列舱 Mk.0",
            ComponentCategory::Cabin,
            "mining_rig",
            MaterialFamily::Superalloy,
            4_200,
            5_000,
        ),
        (
            "comp_gen0_cargo",
            "标准重载集装箱货舱 Mk.0",
            ComponentCategory::Cabin,
            "cargo_bay",
            MaterialFamily::Nanocomposite,
            4_200,
            5_000,
        ),
        (
            "comp_gen0_colony",
            "边疆生态建城休眠舱 Mk.0",
            ComponentCategory::Cabin,
            "colony_pod",
            MaterialFamily::Nanocomposite,
            4_200,
            5_000,
        ),
        // 5. Control (electronics_shop)
        (
            "comp_gen0_avionics",
            "人工冗余战术指挥桥 Mk.0",
            ComponentCategory::Control,
            "manual_cic",
            MaterialFamily::Superalloy,
            3_800,
            5_000,
        ),
        (
            "comp_gen0_auto_cic",
            "神经自动减员舰桥 Mk.0",
            ComponentCategory::Control,
            "neural_auto_bridge",
            MaterialFamily::Superconductor,
            4_400,
            5_200,
        ),
        (
            "comp_gen0_ew_control",
            "相控阵电子战火控核心 Mk.0",
            ComponentCategory::Control,
            "ew_firecontrol",
            MaterialFamily::Superconductor,
            4_300,
            5_000,
        ),
        // 6. Radiator (thermal_shop)
        (
            "comp_gen0_radiator",
            "外壁液态金属散热翼 Mk.0",
            ComponentCategory::Radiator,
            "droplet_fin",
            MaterialFamily::Nanocomposite,
            4_400,
            5_000,
        ),
        (
            "comp_gen0_heatsink",
            "封闭相变隐身吸热罐 Mk.0",
            ComponentCategory::Radiator,
            "heatsink_bank",
            MaterialFamily::Nanocomposite,
            4_200,
            5_000,
        ),
        // 7. Weapon (ordnance_shop)
        (
            "comp_gen0_railgun",
            "通用电磁轨道炮 Mk.0",
            ComponentCategory::Weapon,
            "railgun",
            MaterialFamily::Superalloy,
            4_200,
            5_000,
        ),
        (
            "comp_gen0_missile",
            "多联装饱和导弹架 Mk.0",
            ComponentCategory::Weapon,
            "missile",
            MaterialFamily::Nanocomposite,
            4_200,
            5_000,
        ),
        (
            "comp_gen0_laser",
            "高能脉冲追踪激光阵 Mk.0",
            ComponentCategory::Weapon,
            "laser",
            MaterialFamily::Superconductor,
            4_200,
            5_000,
        ),
        (
            "comp_gen0_pd",
            "近防电磁反导速射阵 Mk.0",
            ComponentCategory::Weapon,
            "point_defense",
            MaterialFamily::Superalloy,
            4_000,
            5_000,
        ),
    ];

    for &(cid, cname, cat, sub, mat_fam, inten, tune) in gen0_defs {
        let mut specs = evaluate_component_specs(
            &book,
            cat,
            sub,
            mat_fam,
            "proc_standard",
            inten,
            tune,
            false,
        );
        specs.innovation_score_bp = 10_000;
        specs.reliability_bp = specs.reliability_bp.max(9_100);
        book.reliability_telemetry.insert(
            cid.to_string(),
            ComponentReliabilityTelemetry {
                initial_teething_rel_bp: specs.reliability_bp,
                target_mature_rel_bp: specs.reliability_bp,
                current_matured_rel_bp: specs.reliability_bp,
                bench_test_cycles: 0,
                sea_trial_cycles: 0,
                combat_stress_cycles: 0,
                fleet_operating_part_months: 400,
            },
        );
        let rev_key = format!("{cid}@r1");
        book.certified_snapshots.insert(
            rev_key.clone(),
            CertifiedComponentSnapshotV2 {
                revision_key: rev_key,
                component_id: cid.to_string(),
                name: cname.to_string(),
                category: cat,
                subtype: sub.to_string(),
                material_family: mat_fam,
                process_id: "proc_standard".to_string(),
                revision: 1,
                intensity_bp: inten,
                tuning_bp: tune,
                certified_day: 0,
                specs: specs.clone(),
            },
        );
        book.components.insert(
            cid.to_string(),
            ComponentDesignV2 {
                id: cid.to_string(),
                name: cname.to_string(),
                category: cat,
                subtype: sub.to_string(),
                material_family: mat_fam,
                process_id: "proc_standard".to_string(),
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

/// Public estimated sweet-spot tuning parameter (converges smoothly to `true_sweet_spot_bp` as `fit_precision_bp -> 10_000`,
/// WITHOUT leaking `true_sweet_spot_bp` when `fit_precision_bp` is low!).
pub fn estimated_law_sweet_spot_bp(law: &PhysicsLawState) -> i64 {
    let p = (law.fit_precision_bp.min(10_000)) as i128;
    // Below 4000 bp, model mostly sees the classical 5200 prior; above 4000 bp it locks onto the true physical peak!
    let lock_weight = ((p - 2_500).max(0) * 10_000) / 7_500;
    let prior: i128 = 5_200 + (law.domain.index() as i128) * 250;
    let est = round_div_i128(
        prior * (10_000 - lock_weight) + (law.true_sweet_spot_bp as i128) * lock_weight,
        10_000,
    );
    est.clamp(3_500, 9_200) as i64
}

pub fn law_uncertainty_band_bp(law: &PhysicsLawState) -> u32 {
    let rem = 10_000u32.saturating_sub(law.fit_precision_bp.min(10_000));
    ((rem * 42) / 100).max(50)
}

/// Safe operating intensity ceiling governed by Materials Science characterization & process.
pub fn estimated_safe_intensity_bp(mat: &MaterialScienceState, process_id: &str, use_true: bool) -> i64 {
    let proc_bonus: i64 = match process_id {
        "proc_budget_cast" => -550,
        "proc_precision_light" => 200,
        "proc_mil_spec" => 550,
        "proc_cryo_thermal" => 450,
        _ => 0,
    };
    let char_bp = mat.characterization_bp.min(10_000) as i64;
    let base_ceiling = 3_600 + (char_bp * 58) / 100 + proc_bonus;
    if use_true {
        (round_div_i128(
            base_ceiling as i128 * mat.true_stress_ceiling_bp as i128,
            10_000,
        ) as i64)
            .clamp(3_200, 9_900)
    } else {
        base_ceiling.clamp(3_200, 9_800)
    }
}

/// Compute governing physical law response yield in bp (`10_000 == 1.00x Gen-0 reference`).
/// When `use_true == false`, uses the corporation's current fitted model (`estimated_law_sweet_spot_bp`);
/// when `use_true == true` (inside test-stand firing!), uses the universe's true governing constants!
pub fn compute_law_yield_bp(
    law: &PhysicsLawState,
    intensity_bp: u16,
    tuning_bp: u16,
    use_true: bool,
) -> i64 {
    let inten = (intensity_bp.clamp(2_000, 10_000)) as i64;
    let tune = (tuning_bp.min(10_000)) as i64;

    let sweet = if use_true {
        law.true_sweet_spot_bp
    } else {
        estimated_law_sweet_spot_bp(law)
    };
    let slope_bp = if use_true {
        law.true_gain_slope_bp
    } else {
        let p = law.fit_precision_bp.min(10_000) as i64;
        (10_000 * (10_000 - p) + law.true_gain_slope_bp * p) / 10_000
    };
    let knee = if use_true {
        law.true_instability_knee_bp
    } else {
        7_800
    };

    // Base intensity scaling: 4200 bp intensity -> ~9100 bp (~10000 bp near sweet spot); 8500 bp -> ~15600 bp; 10000 bp -> ~17500 bp.
    let base_gain = 4_000 + (inten * 95) / 100 + isqrt_i64(inten) * 14;
    let scaled_gain = round_div_i128(base_gain as i128 * slope_bp as i128, 10_000) as i64;

    // Harmonic / Geometry Resonance alignment around sweet spot:
    let diff = (tune - sweet).abs();
    let res_mult_bp = (11_700 - (diff * diff) / 9_000 - diff / 5).clamp(6_400, 11_700);

    // High-energy nonlinear knee turbulence penalty if tuning is misaligned above knee:
    let over_knee = (inten - knee).max(0);
    let knee_turbulence_bp = if over_knee > 0 {
        ((over_knee * (diff + 300)) / 9_500).min(2_800)
    } else {
        0
    };

    let raw_yield =
        round_div_i128(scaled_gain as i128 * res_mult_bp as i128, 10_000) as i64 - knee_turbulence_bp;
    raw_yield.clamp(5_500, 23_500)
}

/// Precompute 10 curve points across `intensity = 2000..=10000` at optimal estimated tuning for UI plotting.
pub fn sample_law_curve_for_view(law: &PhysicsLawState) -> Vec<LawCurveSampleView> {
    let est_tune = estimated_law_sweet_spot_bp(law) as u16;
    let band = law_uncertainty_band_bp(law) as i64;
    let mut pts = Vec::with_capacity(9);
    let mut x = 2_000u16;
    while x <= 10_000 {
        let pred = compute_law_yield_bp(law, x, est_tune, false);
        // Uncertainty widens in high-energy regimes (> 5000 bp)
        let regime_scale_bp = 7_500 + (x as i64 * 55) / 100;
        let local_err = round_div_i128(band as i128 * regime_scale_bp as i128, 10_000) as i64;
        pts.push(LawCurveSampleView {
            intensity_bp: x,
            predicted_yield_bp: pred,
            lower_bound_bp: (pred - local_err).max(3_000),
            upper_bound_bp: pred + local_err,
        });
        x += 1_000;
    }
    pts
}

/// Evaluate complete pure-integer subsystem specifications (`ComponentSpecsV2`) either from the
/// player's current fitted theoretical model (`use_true = false`) or true test-stand physics (`use_true = true`).
pub fn evaluate_component_specs(
    science: &CorpScienceBook,
    category: ComponentCategory,
    subtype: &str,
    material_family: MaterialFamily,
    process_id: &str,
    intensity_bp: u16,
    tuning_bp: u16,
    use_true: bool,
) -> ComponentSpecsV2 {
    let law_dom = category.governing_law();
    let default_law = PhysicsLawState {
        domain: law_dom,
        true_sweet_spot_bp: 6_800,
        true_gain_slope_bp: 10_000,
        true_instability_knee_bp: 7_800,
        fit_precision_bp: 3_000,
        allocated_weight_bp: 2_500,
        empirical_test_count: 0,
        samples: Vec::new(),
    };
    let default_mat = MaterialScienceState {
        family: material_family,
        true_stress_ceiling_bp: 10_000,
        true_mass_saving_bp: 10_000,
        characterization_bp: 3_800,
        grade_unlocked: 1,
        allocated_weight_bp: 2_500,
        empirical_test_count: 0,
        samples: Vec::new(),
    };
    let law = science.physics_laws.get(&law_dom).unwrap_or(&default_law);
    let mat = science.materials.get(&material_family).unwrap_or(&default_mat);

    let yield_bp = compute_law_yield_bp(law, intensity_bp, tuning_bp, use_true);
    let safe_ceil = estimated_safe_intensity_bp(mat, process_id, use_true);
    let inten = intensity_bp.clamp(2_000, 10_000) as i64;
    let over_stress = (inten - safe_ceil).max(0);

    // Process modifiers: (mass_bp, perf_bp, heat_bp, cost_bp, labor_bp, rel_delta_bp)
    let (proc_mass_bp, proc_perf_bp, proc_heat_bp, proc_bom_bp, proc_labor_bp, proc_rel_delta): (
        i64,
        i64,
        i64,
        i64,
        i64,
        i64,
    ) = match process_id {
        "proc_budget_cast" => (11_200, 9_400, 10_800, 8_400, 8_400, -450),
        "proc_precision_light" => (8_300, 11_000, 9_300, 11_600, 11_500, 450),
        "proc_mil_spec" => (10_500, 11_600, 10_300, 12_500, 12_200, 750),
        "proc_cryo_thermal" => (9_200, 11_200, 7_800, 12_000, 11_800, 550),
        _ => (10_000, 10_000, 10_000, 10_000, 10_000, 0),
    };

    // Material mass efficiency improves as characterization rises (up to -16% dry mass for Nanocomposite!)
    let mat_char = mat.characterization_bp.min(10_000) as i64;
    let fam_mass_bonus = if material_family == MaterialFamily::Nanocomposite {
        (mat_char * 16) / 100
    } else {
        (mat_char * 7) / 100
    };
    let true_mass_adj = if use_true {
        20_000 - mat.true_mass_saving_bp
    } else {
        10_000
    };
    let eff_mass_bp = round_div_i128(
        (proc_mass_bp - fam_mass_bonus).max(6_800) as i128 * true_mass_adj as i128,
        10_000,
    ) as i64;

    let eff_perf_bp =
        round_div_i128(yield_bp as i128 * proc_perf_bp as i128, 10_000).clamp(5_500, 26_000) as i64;

    // Waste heat rises with operating intensity and spikes if over-stressed beyond material ceiling:
    let stress_heat_mult_bp = 10_000 + (over_stress * 35) / 10;
    let eff_heat_bp = round_div_i128(
        round_div_i128((7_500 + inten * 62 / 100) as i128 * proc_heat_bp as i128, 10_000)
            * stress_heat_mult_bp as i128,
        10_000,
    ) as i64;

    // Reliability: starts from material characterization + law fit + process bonus, minus over-stress penalty!
    let base_rel = 8_350 + (mat_char * 7) / 100 + (law.fit_precision_bp as i64 * 5) / 100 + proc_rel_delta;
    let stress_rel_penalty = (over_stress * 28) / 10; // -280 bp per 100 bp over-stress!
    let reliability_bp = (base_rel - stress_rel_penalty).clamp(5_000, 9_950) as u32;

    let scale_val = |base: i64, bp: i64| -> i64 {
        round_div_i128(base as i128 * bp as i128, 10_000) as i64
    };

    let mut specs = ComponentSpecsV2 {
        reliability_bp,
        ..ComponentSpecsV2::default()
    };
    let mut bom = BTreeMap::new();
    let add_bom = |map: &mut BTreeMap<String, Milli>, res: &str, base_milli: i64| {
        let q = round_div_i128(base_milli as i128 * proc_bom_bp as i128, 10_000).max(500) as i64;
        *map.entry(res.to_string()).or_insert(Milli::ZERO) += Milli(q);
    };

    let base_labor: u32;
    match category {
        ComponentCategory::Thruster => match subtype {
            "chemical_vector" => {
                // High instantaneous thrust & agility (+evasion), low Isp (short Δv), cheap!
                specs.mass_milli = scale_val(22_000, eff_mass_bp);
                specs.thrust_milli = scale_val(2_650_000, eff_perf_bp);
                specs.isp_milli = scale_val(10_800, eff_perf_bp);
                specs.evasion_bp = 750;
                specs.power_draw_milli = scale_val(7_500, 8_500 + inten / 4);
                specs.heat_gen_milli = scale_val(15_000, eff_heat_bp);
                base_labor = 14;
                add_bom(&mut bom, "alloys", 4_500);
                add_bom(&mut bom, "composites", 2_000);
            }
            "ion_cruiser" => {
                // Very high Isp (long expedition Δv), low thrust (-evasion), frugal!
                specs.mass_milli = scale_val(21_000, eff_mass_bp);
                specs.thrust_milli = scale_val(1_320_000, eff_perf_bp);
                specs.isp_milli = scale_val(23_500, eff_perf_bp);
                specs.evasion_bp = -350;
                specs.power_draw_milli = scale_val(15_000, 8_500 + inten / 3);
                specs.heat_gen_milli = scale_val(11_500, eff_heat_bp);
                base_labor = 18;
                add_bom(&mut bom, "alloys", 3_800);
                add_bom(&mut bom, "composites", 3_000);
                add_bom(&mut bom, "superconductors", 2_000);
            }
            "fusion_torch" => {
                // Highest thrust & high Isp, heavy mass, massive power/heat/superconductor bill!
                specs.mass_milli = scale_val(36_000, eff_mass_bp);
                specs.thrust_milli = scale_val(2_850_000, eff_perf_bp);
                specs.isp_milli = scale_val(20_500, eff_perf_bp);
                specs.evasion_bp = 200;
                specs.power_draw_milli = scale_val(22_000, 8_500 + inten / 3);
                specs.heat_gen_milli = scale_val(27_000, eff_heat_bp);
                base_labor = 26;
                add_bom(&mut bom, "alloys", 5_500);
                add_bom(&mut bom, "composites", 2_800);
                add_bom(&mut bom, "superconductors", 4_200);
            }
            _ => {
                // "plasma_pinch" balanced
                specs.mass_milli = scale_val(25_000, eff_mass_bp);
                specs.thrust_milli = scale_val(1_950_000, eff_perf_bp);
                specs.isp_milli = scale_val(15_200, eff_perf_bp);
                specs.power_draw_milli = scale_val(12_000, 8_500 + inten / 3);
                specs.heat_gen_milli = scale_val(16_000, eff_heat_bp);
                base_labor = 16;
                add_bom(&mut bom, "alloys", 5_000);
                add_bom(&mut bom, "composites", 2_500);
                if material_family == MaterialFamily::Superconductor {
                    add_bom(&mut bom, "superconductors", 2_500);
                }
            }
        },
        ComponentCategory::Reactor => match subtype {
            "compact_fusion" => {
                specs.mass_milli = scale_val(44_000, eff_mass_bp);
                specs.power_gen_milli = scale_val(108_000, eff_perf_bp);
                specs.heat_gen_milli = scale_val(31_000, eff_heat_bp);
                base_labor = 26;
                add_bom(&mut bom, "alloys", 5_500);
                add_bom(&mut bom, "superconductors", 4_800);
                add_bom(&mut bom, "energy", 3_500);
            }
            "capacitor_pulse" => {
                // Lightweight burst reactor: high 2-round burst support, lower sustained output!
                specs.mass_milli = scale_val(24_000, eff_mass_bp);
                specs.power_gen_milli = scale_val(62_000, eff_perf_bp);
                specs.heat_gen_milli = scale_val(17_500, eff_heat_bp);
                specs.burst_capacity_bp = 10_000;
                specs.reliability_bp = specs.reliability_bp.saturating_sub(250);
                base_labor = 20;
                add_bom(&mut bom, "alloys", 3_500);
                add_bom(&mut bom, "composites", 2_500);
                add_bom(&mut bom, "superconductors", 4_000);
            }
            _ => {
                // "fission_pile" cheap, rugged, low heat/superconductor
                specs.mass_milli = scale_val(34_000, eff_mass_bp);
                specs.power_gen_milli = scale_val(74_000, eff_perf_bp);
                specs.heat_gen_milli = scale_val(20_000, eff_heat_bp);
                base_labor = 18;
                add_bom(&mut bom, "alloys", 5_500);
                add_bom(&mut bom, "superconductors", 2_000);
                add_bom(&mut bom, "energy", 2_800);
            }
        },
        ComponentCategory::HullShell => match subtype {
            "ablative_mirror" => {
                // Laser/Thermal counter (+3500bp thermal resist), weaker against heavy kinetic railguns!
                specs.mass_milli = scale_val(28_000, eff_mass_bp);
                specs.armor_milli = scale_val(16_000, eff_perf_bp);
                specs.hp_bonus_milli = scale_val(75_000, eff_perf_bp);
                specs.kinetic_resist_bp = 600;
                specs.thermal_resist_bp = (scale_val(3_500, eff_perf_bp) as u32).clamp(2_400, 5_000);
                base_labor = 16;
                add_bom(&mut bom, "composites", 5_500);
                add_bom(&mut bom, "armor_plate", 2_500);
            }
            "nanoweave_frame" => {
                // Lightweight high-maneuver frame: extra structural cap & evasion, thinner armor!
                specs.mass_milli = scale_val(16_000, eff_mass_bp);
                specs.armor_milli = scale_val(11_000, eff_perf_bp);
                specs.hp_bonus_milli = scale_val(55_000, eff_perf_bp);
                specs.struct_cap_bonus_milli = scale_val(260_000, eff_perf_bp);
                specs.evasion_bp = 950;
                base_labor = 15;
                add_bom(&mut bom, "composites", 5_000);
                add_bom(&mut bom, "alloys", 3_000);
            }
            "stealth_ram" => {
                // Low-signature radar-absorbent hull (+1800bp evasion), thinner raw HP, costly!
                specs.mass_milli = scale_val(22_000, eff_mass_bp);
                specs.armor_milli = scale_val(12_000, eff_perf_bp);
                specs.hp_bonus_milli = scale_val(45_000, eff_perf_bp);
                specs.evasion_bp = (scale_val(1_800, eff_perf_bp) as i32).clamp(1_100, 2_800);
                specs.ew_resist_bp = 600;
                base_labor = 20;
                add_bom(&mut bom, "composites", 5_500);
                add_bom(&mut bom, "superconductors", 2_500);
                add_bom(&mut bom, "armor_plate", 2_000);
            }
            "reactive_armor" => {
                // Exterior add-on reactive armor plating
                specs.mass_milli = scale_val(34_000, eff_mass_bp);
                specs.armor_milli = scale_val(28_000, eff_perf_bp);
                specs.hp_bonus_milli = scale_val(95_000, eff_perf_bp);
                specs.kinetic_resist_bp = (scale_val(1_800, eff_perf_bp) as u32).clamp(1_000, 3_000);
                specs.evasion_bp = -350;
                base_labor = 14;
                add_bom(&mut bom, "armor_plate", 5_500);
                add_bom(&mut bom, "alloys", 2_500);
            }
            _ => {
                // "composite_ceramic" heavy kinetic battleship/cruiser hull shell
                specs.mass_milli = scale_val(38_000, eff_mass_bp);
                specs.armor_milli = scale_val(32_000, eff_perf_bp);
                specs.hp_bonus_milli = scale_val(120_000, eff_perf_bp);
                specs.kinetic_resist_bp = (scale_val(2_800, eff_perf_bp) as u32).clamp(1_800, 4_200);
                specs.thermal_resist_bp = 600;
                specs.evasion_bp = -550;
                base_labor = 16;
                add_bom(&mut bom, "armor_plate", 6_000);
                add_bom(&mut bom, "alloys", 3_500);
            }
        },
        ComponentCategory::Radiator => match subtype {
            "cryo_microchannel" => {
                specs.mass_milli = scale_val(17_000, eff_mass_bp);
                specs.heat_diss_milli = scale_val(116_000, eff_perf_bp);
                specs.power_draw_milli = 4_500;
                specs.evasion_bp = -250;
                base_labor = 16;
                add_bom(&mut bom, "composites", 3_500);
                add_bom(&mut bom, "alloys", 2_000);
                add_bom(&mut bom, "superconductors", 3_000);
            }
            "heatsink_bank" => {
                // Closed internal thermal sink: zero open IR plume (+1000bp evasion!), 2-round burst, lower steady cooling!
                specs.mass_milli = scale_val(22_000, eff_mass_bp);
                specs.heat_diss_milli = scale_val(44_000, eff_perf_bp);
                specs.burst_capacity_bp = 10_000;
                specs.evasion_bp = 1_000;
                specs.power_draw_milli = 1_500;
                base_labor = 14;
                add_bom(&mut bom, "alloys", 4_000);
                add_bom(&mut bom, "composites", 3_000);
            }
            _ => {
                // "droplet_fin" / legacy "liquid_metal_fin"
                specs.mass_milli = scale_val(14_000, eff_mass_bp);
                specs.heat_diss_milli = scale_val(88_000, eff_perf_bp);
                specs.power_draw_milli = 2_000;
                specs.evasion_bp = -200;
                base_labor = 11;
                add_bom(&mut bom, "composites", 3_500);
                add_bom(&mut bom, "alloys", 2_000);
            }
        },
        ComponentCategory::Weapon => match subtype {
            "missile" => {
                specs.mass_milli = scale_val(24_000, eff_mass_bp);
                specs.firepower_milli = scale_val(62_000, eff_perf_bp);
                specs.penetration_milli = scale_val(44_000, eff_perf_bp);
                specs.screen_bonus_bp = 600;
                specs.power_draw_milli = 7_000;
                specs.heat_gen_milli = scale_val(9_500, eff_heat_bp);
                base_labor = 18;
                add_bom(&mut bom, "alloys", 4_500);
                add_bom(&mut bom, "composites", 3_500);
            }
            "laser" => {
                specs.mass_milli = scale_val(25_000, eff_mass_bp);
                specs.firepower_milli = scale_val(54_000, eff_perf_bp);
                specs.penetration_milli = scale_val(50_000, eff_perf_bp);
                specs.accuracy_bonus_bp = 1_400;
                specs.power_draw_milli = scale_val(19_500, 8_500 + inten / 4);
                specs.heat_gen_milli = scale_val(22_000, eff_heat_bp);
                base_labor = 20;
                add_bom(&mut bom, "alloys", 4_000);
                add_bom(&mut bom, "superconductors", 4_200);
            }
            "point_defense" => {
                specs.mass_milli = scale_val(16_000, eff_mass_bp);
                specs.firepower_milli = scale_val(24_000, eff_perf_bp);
                specs.penetration_milli = scale_val(22_000, eff_perf_bp);
                specs.screen_bonus_bp = 2_400;
                specs.pd_intercept_milli = scale_val(42_000, eff_perf_bp);
                specs.accuracy_bonus_bp = 1_500;
                specs.power_draw_milli = 8_000;
                specs.heat_gen_milli = scale_val(9_500, eff_heat_bp);
                base_labor = 14;
                add_bom(&mut bom, "alloys", 3_500);
                add_bom(&mut bom, "superconductors", 2_000);
            }
            _ => {
                // "railgun" default high-penetration kinetic weapon (crushes heavy armor, slower tracking vs nimble hulls)
                specs.mass_milli = scale_val(28_000, eff_mass_bp);
                specs.firepower_milli = scale_val(58_000, eff_perf_bp);
                specs.penetration_milli = scale_val(76_000, eff_perf_bp);
                specs.accuracy_bonus_bp = -400;
                specs.power_draw_milli = scale_val(15_000, 8_500 + inten / 4);
                specs.heat_gen_milli = scale_val(15_500, eff_heat_bp);
                base_labor = 18;
                add_bom(&mut bom, "alloys", 5_500);
                add_bom(&mut bom, "superconductors", 3_000);
            }
        },
        ComponentCategory::Control => match subtype {
            "neural_auto_bridge" => {
                // Cuts crew -35%..-50% (massive Lord manpower savings), costly superconductors & vulnerable to EW!
                specs.mass_milli = scale_val(13_000, eff_mass_bp);
                specs.power_draw_milli = scale_val(12_000, 8_500 + inten / 3);
                specs.heat_gen_milli = scale_val(9_500, eff_heat_bp);
                specs.accuracy_bonus_bp = (scale_val(700, eff_perf_bp)).clamp(300, 2_000) as i32;
                specs.crew_reduction_bp = (scale_val(3_800, eff_perf_bp) as u32).clamp(2_400, 5_200);
                specs.ew_resist_bp = -1_200;
                base_labor = 20;
                add_bom(&mut bom, "superconductors", 5_200);
                add_bom(&mut bom, "composites", 2_000);
            }
            "ew_firecontrol" => {
                // Active EW jammer & precision fire control: shreds enemy automated bridges!
                specs.mass_milli = scale_val(16_000, eff_mass_bp);
                specs.power_draw_milli = scale_val(16_500, 8_500 + inten / 3);
                specs.heat_gen_milli = scale_val(13_000, eff_heat_bp);
                specs.accuracy_bonus_bp = (scale_val(1_100, eff_perf_bp)).clamp(600, 2_400) as i32;
                specs.ew_power_bp = (scale_val(1_800, eff_perf_bp) as u32).clamp(1_000, 2_800);
                specs.ew_resist_bp = 1_400;
                base_labor = 22;
                add_bom(&mut bom, "superconductors", 5_000);
                add_bom(&mut bom, "composites", 2_500);
            }
            _ => {
                // "manual_cic": rugged low-power zero-superconductor, highest EW resistance (+2000 bp)
                specs.mass_milli = scale_val(10_000, eff_mass_bp);
                specs.power_draw_milli = 5_000;
                specs.heat_gen_milli = scale_val(4_500, eff_heat_bp);
                specs.accuracy_bonus_bp = (scale_val(550, eff_perf_bp)).clamp(200, 1_800) as i32;
                specs.ew_resist_bp = 2_000;
                base_labor = 12;
                add_bom(&mut bom, "alloys", 2_500);
                add_bom(&mut bom, "composites", 2_000);
            }
        },
        ComponentCategory::Cabin => match subtype {
            "crew_habitat" => {
                specs.mass_milli = scale_val(16_000, eff_mass_bp);
                specs.supply_save_bp = (scale_val(3_200, eff_perf_bp) as u32).clamp(1_800, 4_500);
                specs.power_draw_milli = 2_500;
                specs.heat_gen_milli = scale_val(2_500, eff_heat_bp);
                base_labor = 12;
                add_bom(&mut bom, "composites", 3_500);
                add_bom(&mut bom, "consumer_goods", 2_500);
            }
            "damage_control" => {
                specs.mass_milli = scale_val(20_000, eff_mass_bp);
                specs.damage_control_bp = (scale_val(1_600, eff_perf_bp) as u32).clamp(1_000, 2_500);
                specs.hp_bonus_milli = scale_val(60_000, eff_perf_bp);
                specs.power_draw_milli = 4_000;
                specs.heat_gen_milli = scale_val(3_500, eff_heat_bp);
                base_labor = 15;
                add_bom(&mut bom, "alloys", 4_000);
                add_bom(&mut bom, "composites", 3_000);
            }
            "flag_command" => {
                specs.mass_milli = scale_val(22_000, eff_mass_bp);
                specs.fleet_cmd_bp = (scale_val(700, eff_perf_bp) as u32).clamp(400, 1_200);
                specs.ew_resist_bp = 600;
                specs.power_draw_milli = 8_000;
                specs.heat_gen_milli = scale_val(6_500, eff_heat_bp);
                base_labor = 18;
                add_bom(&mut bom, "composites", 3_500);
                add_bom(&mut bom, "superconductors", 3_000);
            }
            "keel_brace" => {
                specs.mass_milli = scale_val(18_000, eff_mass_bp);
                specs.struct_cap_bonus_milli = scale_val(240_000, eff_perf_bp);
                specs.armor_milli = scale_val(8_000, eff_perf_bp);
                specs.hp_bonus_milli = scale_val(55_000, eff_perf_bp);
                base_labor = 12;
                add_bom(&mut bom, "alloys", 4_500);
                add_bom(&mut bom, "composites", 2_500);
            }
            "fuel_tank" | "fuel_bunker" => {
                specs.mass_milli = scale_val(12_000, eff_mass_bp);
                specs.fuel_cap_milli = scale_val(90_000, eff_perf_bp);
                specs.power_draw_milli = 1_000;
                base_labor = 10;
                add_bom(&mut bom, "composites", 3_500);
                add_bom(&mut bom, "alloys", 2_000);
            }
            "mining_rig" => {
                specs.mass_milli = scale_val(26_000, eff_mass_bp);
                specs.mining_yield_bp = (scale_val(1_800, eff_perf_bp) as u32).clamp(1_000, 4_500);
                specs.cargo_cap_milli = 45_000;
                specs.power_draw_milli = 11_000;
                specs.heat_gen_milli = scale_val(12_000, eff_heat_bp);
                base_labor = 16;
                add_bom(&mut bom, "alloys", 4_500);
                add_bom(&mut bom, "superconductors", 2_500);
            }
            "colony_pod" => {
                specs.mass_milli = scale_val(48_000, eff_mass_bp);
                specs.colony_speed_bp = (scale_val(4_500, eff_perf_bp) as u32).clamp(2_500, 6_500);
                specs.power_draw_milli = 9_500;
                specs.heat_gen_milli = scale_val(8_500, eff_heat_bp);
                base_labor = 22;
                add_bom(&mut bom, "composites", 5_500);
                add_bom(&mut bom, "consumer_goods", 4_500);
                add_bom(&mut bom, "alloys", 3_500);
            }
            _ => {
                // "cargo_bay"
                specs.mass_milli = scale_val(16_000, eff_mass_bp);
                specs.cargo_cap_milli = scale_val(140_000, eff_perf_bp);
                specs.power_draw_milli = 1_500;
                base_labor = 11;
                add_bom(&mut bom, "composites", 4_500);
                add_bom(&mut bom, "alloys", 2_000);
            }
        },
    }

    specs.unit_labor_hours =
        (round_div_i128(base_labor as i128 * proc_labor_bp as i128, 10_000) as u32).max(6);
    specs.unit_bom = bom;

    // Composite innovation score vs Gen-0 industry baseline (10_000 = 1.00x):
    // rewards high physical yield, light mass, and high reliability!
    let mass_bonus_bp = (10_000 - eff_mass_bp).clamp(-1_500, 2_500);
    let rel_bonus_bp = (specs.reliability_bp as i64 - 9_000).clamp(-2_000, 1_000);
    specs.innovation_score_bp = (eff_perf_bp + mass_bonus_bp / 2 + rel_bonus_bp / 2)
        .clamp(6_000, 25_000) as u32;

    specs
}

/// Compute the objective physical Figure-of-Merit (`FoM`, in `bp` where `10_000 = 1.00x` Mk.0 baseline,
/// asymptotically bounded to `8_500..=13_450 bp`) directly from a component's measured/synthesized
/// physical parameters (`ComponentSpecsV2`).
///
/// Different technical routes (e.g. high-Isp mirror drive vs high-thrust pinch torch; ultra-light
/// carbon lattice vs heavy prestressed citadel; kinetic spinal railgun vs coherent FEL beam/PD)
/// each qualify on their own physical axis — crossing a generation metric threshold (`rd_gen_metric_thresholds_bp`)
/// defines technological generation purely by achieved engineering performance.
pub fn compute_component_physical_fom_bp(
    specs: &ComponentSpecsV2,
    category: ComponentCategory,
) -> i64 {
    let mass_t = (specs.mass_milli.max(2_000) as i128) / 1_000;
    let raw_route_bp: i128 = match category {
        ComponentCategory::Thruster => {
            // Route A: High specific impulse (long expedition Δv / fuel efficiency)
            let isp_idx = (specs.isp_milli.max(0) as i128 * 10_000) / 22_500;
            // Route B: High thrust-to-dry-mass acceleration
            let thrust_per_ton = (specs.thrust_milli.max(0) as i128) / mass_t.max(1);
            let thrust_idx = (thrust_per_ton * 10_000) / 78_000;
            let high_isp_route = (isp_idx * 72 + thrust_idx * 28) / 100;
            let high_thrust_route = (thrust_idx * 72 + isp_idx * 28) / 100;
            high_isp_route.max(high_thrust_route)
        }
        ComponentCategory::HullShell => {
            // Route A: Specific structural stiffness-to-mass & lightweight maneuver frame
            let stiff_idx = ((specs.struct_cap_bonus_milli.max(0) as i128
                + (specs.hp_bonus_milli.max(0) as i128) * 2)
                * 10_000)
                / (mass_t.max(1) * 23_000);
            // Route B: Heavy kinetic/thermal protection & hull toughness
            let max_res = specs.kinetic_resist_bp.max(specs.thermal_resist_bp) as i128;
            let tough_idx = (((specs.armor_milli.max(0) as i128) * 3
                + (specs.hp_bonus_milli.max(0) as i128)
                + max_res * 18)
                * 10_000)
                / 258_000;
            stiff_idx.max(tough_idx)
        }
        ComponentCategory::Reactor => {
            // Specific electrical generation density penalized by unmitigated waste heat
            let net_pwr = ((specs.power_gen_milli.max(0) as i128) * 13
                - (specs.heat_gen_milli.max(0) as i128) * 3
                + (specs.burst_capacity_bp as i128) * 25)
                .max(10_000);
            (net_pwr * 10_000) / (mass_t.max(1) * 28_500)
        }
        ComponentCategory::Radiator => {
            // Specific heat-rejection density per ton or closed heatsink burst capacity
            let cooling_eff = (specs.heat_diss_milli.max(0) as i128)
                + (specs.burst_capacity_bp as i128) * 6;
            (cooling_eff * 10_000) / (mass_t.max(1) * 6_250)
        }
        ComponentCategory::Weapon => {
            // Route A: High-penetration spinal kinetic / long-range missile lethality
            let kin_idx = (((specs.firepower_milli.max(0) as i128)
                + (specs.penetration_milli.max(0) as i128))
                * 10_000)
                / 131_000;
            // Route B: Coherent thermal beam precision / high-density PD swarm intercept
            let beam_pd_idx = (((specs.firepower_milli.max(0) as i128)
                + (specs.pd_intercept_milli.max(0) as i128) * 2
                + (specs.accuracy_bonus_bp.max(0) as i128) * 22)
                * 10_000)
                / 132_000;
            kin_idx.max(beam_pd_idx)
        }
        ComponentCategory::Control => {
            // Route A: Photonic automation crew-cut & tracking accuracy
            let auto_idx = 10_000
                + (((specs.crew_reduction_bp as i128) * 2
                    + (specs.accuracy_bonus_bp.max(0) as i128) * 3
                    - 8_200)
                    .max(0)
                    * 11)
                    / 10;
            // Route B: Hardened EW dominance & counter-jamming resilience
            let ew_idx = 10_000
                + (((specs.ew_power_bp as i128) * 2
                    + (specs.ew_resist_bp.max(0) as i128) * 2
                    - 4_200)
                    .max(0)
                    * 11)
                    / 10;
            auto_idx.max(ew_idx)
        }
        ComponentCategory::Cabin => {
            // Route A: Closed-loop life-support supply recycling & expeditionary colony endurance
            let bio_base = (specs.supply_save_bp as i128)
                .max(((specs.colony_speed_bp as i128) * 72) / 100);
            let bio_idx = 10_000 + ((bio_base - 3_100).max(0) * 28) / 10;
            // Route B: Combat damage-control repair, flagship C2, or heavy bulk logistics
            let dc_idx = 10_000
                + (((specs.damage_control_bp as i128) * 2
                    + (specs.fleet_cmd_bp as i128) * 3
                    - 3_000)
                    .max(0)
                    * 19)
                    / 10;
            let cargo_idx = ((specs.cargo_cap_milli.max(0) as i128) * 10_000) / 140_000;
            bio_idx.max(dc_idx).max(cargo_idx)
        }
    };

    let rel_adj = ((specs.reliability_bp as i128) - 8_800).clamp(-1_200, 450) / 3;
    let combined = (raw_route_bp + rel_adj).max(8_500);
    if combined <= 10_000 {
        combined as i64
    } else {
        // Concave physical asymptote mapping raw lab yield onto 10_000..=13_450 bp
        let excess = combined - 10_000;
        let mapped = 10_000 + (excess * 3_550) / (excess + 3_900);
        mapped.clamp(10_000, 13_450) as i64
    }
}

/// Pure-Rust preview helper for UI Component Workbench (`POST /api/v2/component.preview`).
pub fn preview_component_design(
    corp: Option<&CorpState>,
    category: ComponentCategory,
    subtype: &str,
    material_family: MaterialFamily,
    process_id: &str,
    intensity_bp: u16,
    tuning_bp: u16,
) -> ComponentPreviewResponse {
    let fallback = init_corp_science("preview_default");
    let science = corp.map(|c| &c.science).unwrap_or(&fallback);
    let empty_tags = std::collections::BTreeSet::new();
    let tags = corp.map(|c| &c.unlocked_tags).unwrap_or(&empty_tags);
    let law_dom = category.governing_law();
    let law = science
        .physics_laws
        .get(&law_dom)
        .unwrap_or_else(|| &fallback.physics_laws[&law_dom]);
    let mat = science
        .materials
        .get(&material_family)
        .unwrap_or_else(|| &fallback.materials[&material_family]);

    let predicted_specs = evaluate_component_specs(
        science,
        category,
        subtype,
        material_family,
        process_id,
        intensity_bp,
        tuning_bp,
        false,
    );
    ComponentPreviewResponse {
        category,
        subtype: subtype.to_string(),
        governing_law: law_dom,
        material_family,
        process_id: process_id.to_string(),
        process_unlocked: is_process_unlocked(science, tags, process_id),
        predicted_yield_bp: compute_law_yield_bp(law, intensity_bp, tuning_bp, false),
        uncertainty_band_bp: law_uncertainty_band_bp(law),
        estimated_sweet_spot_bp: estimated_law_sweet_spot_bp(law),
        estimated_safe_intensity_bp: estimated_safe_intensity_bp(mat, process_id, false),
        predicted_specs,
    }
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
    if basic_monthly_budget > Milli::from_int(5_000)
        || materials_monthly_budget > Milli::from_int(5_000)
    {
        return Err(CoreError::InvalidAction("单项科学月经费上限为 5000 贸易额".into()));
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

    let corp = world
        .corps
        .get_mut(corp_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到公司: {corp_id}")))?;
    if corp.science.physics_laws.is_empty() {
        corp.science = init_corp_science(&world.rng_secret);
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

    let corp = world
        .corps
        .get_mut(corp_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到公司: {corp_id}")))?;
    if corp.science.physics_laws.is_empty() {
        corp.science = init_corp_science(&rng_secret);
    }
    if !is_process_unlocked(&corp.science, &corp.unlocked_tags, &process_id) {
        return Err(CoreError::InvalidAction(format!(
            "制造工艺 `{process_id}` 尚未完成材料科学表征解锁（请先提高对应材料系表征度至 ≥50%）"
        )));
    }

    let mut predicted = evaluate_component_specs(
        &corp.science,
        category,
        &subtype,
        material_family,
        &process_id,
        inten,
        tune,
        false,
    );
    let target_mature_rel_bp = predicted.reliability_bp.clamp(8_000, 9_880);
    let initial_teething_rel_bp = predicted
        .reliability_bp
        .saturating_sub(950 + (inten.saturating_sub(4_500) as u32) / 5)
        .clamp(6_800, 8_650)
        .min(target_mature_rel_bp);
    let matured = {
        let tel = corp
            .science
            .reliability_telemetry
            .entry(cid.clone())
            .or_default();
        tel.initial_teething_rel_bp = initial_teething_rel_bp;
        tel.target_mature_rel_bp = target_mature_rel_bp;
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

    // Build 50% test-article sample BOM & pre-check total cash (fee + JIT material cost) before mutating anything!
    let mut sample_bom = BTreeMap::new();
    for (res, &qty) in &unit_bom {
        let sample = qty.mul_bp_floor(5_000).max(Milli(500));
        sample_bom.insert(res.clone(), sample);
    }
    let cash_fee = Milli::from_int(BENCH_TEST_CASH_COST_TRADE);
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
        6u32
    } else {
        8u32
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
    if !is_process_unlocked(&corp.science, &corp.unlocked_tags, &next_proc) {
        return Err(CoreError::InvalidAction(format!(
            "制造工艺 `{next_proc}` 尚未通过材料科学表征解锁"
        )));
    }

    let mut new_pred = evaluate_component_specs(
        &corp.science,
        cat,
        &sub,
        next_mat,
        &next_proc,
        inten,
        tune,
        false,
    );
    let target_mature_rel_bp = new_pred.reliability_bp.clamp(8_000, 9_880);
    let initial_teething_rel_bp = new_pred
        .reliability_bp
        .saturating_sub(950 + (inten.saturating_sub(4_500) as u32) / 5)
        .clamp(6_800, 8_650)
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
    new_pred.reliability_bp = matured;
    let d = corp.science.components.get_mut(design_id).unwrap();
    d.intensity_bp = inten;
    d.tuning_bp = tune;
    d.material_family = next_mat;
    d.process_id = next_proc;
    d.revision = d.revision.saturating_add(1);
    // Preserve 70% of accumulated lineage empirical knowledge across iterative tweaks!
    d.empirical_fit_bp = ((d.empirical_fit_bp as u64 * 7_000) / 10_000) as u32;
    d.predicted_specs = new_pred;
    d.stage = ComponentDevStage::Draft;

    Ok(format!(
        "部件「{}」已迭代至 Rev.{}（强度 {} bp · 调谐 {} bp），可再次上台架点火验证",
        d.name, d.revision, inten, tune
    ))
}

/// Pure-Rust daily tick advancing active component bench-test campaigns (STRICTLY 0 Lua calls!).
pub fn step_science_bench_tests_day(world: &mut WorldV2) -> Vec<String> {
    let mut notes = Vec::new();
    let now_day = world.clock.day;
    let corp_ids: Vec<String> = world.corps.keys().cloned().collect();
    let mut bench_feedback: Vec<(String, ComponentCategory, String, ComponentSpecsV2, bool)> =
        Vec::new();

    for cid in corp_ids {
        let Some(corp) = world.corps.get_mut(&cid) else {
            continue;
        };
        let completed_ids: Vec<String> = corp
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

        for comp_id in completed_ids {
            let Some(snapshot) = corp.science.components.get(&comp_id).cloned() else {
                continue;
            };
            let law_dom = snapshot.category.governing_law();
            let mat_fam = snapshot.material_family;

            // 1. Measure TRUE physical response vs predicted model BEFORE updating law fit!
            let (pred_yield, true_yield, sweet_true) = {
                let Some(law) = corp.science.physics_laws.get(&law_dom) else {
                    continue;
                };
                (
                    compute_law_yield_bp(law, snapshot.intensity_bp, snapshot.tuning_bp, false),
                    compute_law_yield_bp(law, snapshot.intensity_bp, snapshot.tuning_bp, true),
                    law.true_sweet_spot_bp,
                )
            };
            let safe_true = corp
                .science
                .materials
                .get(&mat_fam)
                .map(|m| estimated_safe_intensity_bp(m, &snapshot.process_id, true))
                .unwrap_or(6_500);
            let stress_margin_bp = safe_true - (snapshot.intensity_bp as i64);

            // 2. Empirical feedback directly raises Physics Law fit & Material characterization!
            let skunk_mult: u32 = if corp.doctrine == CorpDoctrine::SkunkWorks {
                125
            } else {
                100
            };
            let mut law_fit_gain = 0u32;
            if let Some(law) = corp.science.physics_laws.get_mut(&law_dom) {
                let rem = 10_000u32.saturating_sub(law.fit_precision_bp);
                let gain = (((280 + rem / 16) * skunk_mult) / 100).min(rem);
                law.fit_precision_bp += gain;
                law.empirical_test_count += 1;
                law.samples.push(EmpiricalSamplePoint {
                    intensity_bp: snapshot.intensity_bp,
                    tuning_bp: snapshot.tuning_bp,
                    measured_yield_bp: true_yield,
                    day: now_day,
                });
                if law.samples.len() > 24 {
                    law.samples.remove(0);
                }
                law_fit_gain = gain;
            }

            let mut mat_fit_gain = 0u32;
            if let Some(mat) = corp.science.materials.get_mut(&mat_fam) {
                let rem = 10_000u32.saturating_sub(mat.characterization_bp);
                let gain = (((250 + rem / 18) * skunk_mult) / 100).min(rem);
                mat.characterization_bp += gain;
                mat.empirical_test_count += 1;
                mat.grade_unlocked = material_grade_for_bp(mat.characterization_bp);
                mat.samples.push(EmpiricalSamplePoint {
                    intensity_bp: snapshot.intensity_bp,
                    tuning_bp: snapshot.tuning_bp,
                    measured_yield_bp: safe_true,
                    day: now_day,
                });
                if mat.samples.len() > 24 {
                    mat.samples.remove(0);
                }
                mat_fit_gain = gain;
            }
            sync_science_unlocked_tags(corp);

            // 3. Compute true measured subsystem specs & diagnostic guidance!
            let mut measured = evaluate_component_specs(
                &corp.science,
                snapshot.category,
                &snapshot.subtype,
                snapshot.material_family,
                &snapshot.process_id,
                snapshot.intensity_bp,
                snapshot.tuning_bp,
                true,
            );
            let measured_raw_true_ceiling = measured.reliability_bp;
            let law_fit_now = corp
                .science
                .physics_laws
                .get(&law_dom)
                .map(|l| l.fit_precision_bp)
                .unwrap_or(3_500);
            let mat_fit_now = corp
                .science
                .materials
                .get(&mat_fam)
                .map(|m| m.characterization_bp)
                .unwrap_or(3_800);

            let emp_boost = 4_700 + law_fit_now / 3 + mat_fit_now / 4;
            let next_emp_fit = (snapshot.empirical_fit_bp + emp_boost).min(10_000);

            let tune_diff = sweet_true - (snapshot.tuning_bp as i64);
            let tuning_hint = if tune_diff.abs() <= 350 {
                "✓ 几何/谐振调谐已精准锁定物理定律最佳甜点区！".to_string()
            } else if tune_diff > 0 {
                let step = ((tune_diff * 7) / 10).max(250);
                format!(
                    "实测场耦合欠调谐：建议下一版将「几何/谐振调谐」上调约 +{} bp 以逼近峰值效率",
                    step
                )
            } else {
                let step = (((-tune_diff) * 7) / 10).max(250);
                format!(
                    "实测场耦合过调谐振荡：建议下一版将「几何/谐振调谐」下调约 -{} bp 以消除损耗",
                    step
                )
            };

            let failure_mode = if stress_margin_bp < -350 {
                Some(format!(
                    "材料本构超限 ({} bp)：满负荷试车出现热蠕变/微裂纹，可靠度跌至 {}.{}%！请将运行强度降至 ~{} bp 以下或提升{}表征",
                    stress_margin_bp,
                    measured.reliability_bp / 100,
                    (measured.reliability_bp % 100) / 10,
                    safe_true,
                    mat_fam.label_zh()
                ))
            } else if measured.reliability_bp < 8_100 {
                Some(format!(
                    "连续工况可靠度 {}.{}% 未达量产定型红线 (81.0%)，建议迭代优化调谐或升级精密工艺",
                    measured.reliability_bp / 100,
                    (measured.reliability_bp % 100) / 10
                ))
            } else if next_emp_fit < 7_600 {
                Some(format!(
                    "定律实测拟合度 {}.{}% 尚未越过定型阈值 (76.0%)，再完成一轮改进试车即可定型投产",
                    next_emp_fit / 100,
                    (next_emp_fit % 100) / 10
                ))
            } else {
                None
            };

            let certified = failure_mode.is_none();
            let mut refreshed_pred = evaluate_component_specs(
                &corp.science,
                snapshot.category,
                &snapshot.subtype,
                snapshot.material_family,
                &snapshot.process_id,
                snapshot.intensity_bp,
                snapshot.tuning_bp,
                false,
            );

            // 4. Advance Duane / Crow-AMSAA reliability growth curve from bench-test cycles!
            let fallback_target = refreshed_pred.reliability_bp.clamp(8_000, 9_880);
            let fallback_init = refreshed_pred
                .reliability_bp
                .saturating_sub(950 + (snapshot.intensity_bp.saturating_sub(4_500) as u32) / 5)
                .clamp(6_800, 8_650)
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
                if stress_margin_bp >= 0 {
                    tel.target_mature_rel_bp = tel
                        .target_mature_rel_bp
                        .max(refreshed_pred.reliability_bp.clamp(8_000, 9_880))
                        .max(measured_raw_true_ceiling.clamp(8_000, 9_880));
                }
                tel.bench_test_cycles = tel
                    .bench_test_cycles
                    .saturating_add(if certified { 2 } else { 1 });
                let m = compute_duane_matured_reliability_bp(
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
            if failure_mode.is_none() || measured_raw_true_ceiling >= init_rel {
                if stress_margin_bp < 0 {
                    measured.reliability_bp = matured.min(measured_raw_true_ceiling);
                    refreshed_pred.reliability_bp =
                        matured.min(refreshed_pred.reliability_bp.min(measured_raw_true_ceiling));
                } else {
                    let ceil = measured_raw_true_ceiling.max(target_rel);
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
                measured_yield_bp: true_yield,
                predicted_yield_bp: pred_yield,
                model_residual_bp: true_yield - pred_yield,
                stress_margin_bp,
                law_fit_gain_bp: law_fit_gain,
                material_fit_gain_bp: mat_fit_gain,
                tuning_hint,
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
            // M1: Freeze immutable CertifiedComponentSnapshotV2 archive keyed by "{comp_id}@r{rev}"!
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
/// operating part-months against a component's Duane reliability growth curve.
pub fn record_component_operating_telemetry(
    science: &mut CorpScienceBook,
    component_id: &str,
    add_sea_trials: u32,
    add_combat_cycles: u32,
    add_service_part_months: u64,
) -> Option<u32> {
    if !science.components.contains_key(component_id) {
        return None;
    }
    if !science.reliability_telemetry.contains_key(component_id) {
        let comp = &science.components[component_id];
        let cur_rel = comp
            .measured_specs
            .as_ref()
            .unwrap_or(&comp.predicted_specs)
            .reliability_bp;
        let tel_seed = if comp.is_baseline_gen0 {
            ComponentReliabilityTelemetry {
                initial_teething_rel_bp: cur_rel,
                target_mature_rel_bp: cur_rel,
                current_matured_rel_bp: cur_rel,
                bench_test_cycles: comp.tests_run as u32,
                sea_trial_cycles: 0,
                combat_stress_cycles: 0,
                fleet_operating_part_months: 400,
            }
        } else {
            let theo = evaluate_component_specs(
                science,
                comp.category,
                &comp.subtype,
                comp.material_family,
                &comp.process_id,
                comp.intensity_bp,
                comp.tuning_bp,
                false,
            );
            let target = theo
                .reliability_bp
                .clamp(8_000, 9_880)
                .max(cur_rel.clamp(8_000, 9_880));
            let init = cur_rel.min(target);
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

fn material_grade_for_bp(bp: u32) -> u8 {
    if bp >= 8_800 {
        4
    } else if bp >= 7_000 {
        3
    } else if bp >= 5_000 {
        2
    } else {
        1
    }
}

/// Synchronize backward-compatible `unlocked_tags` whenever science laws/materials/components advance.
pub fn sync_science_unlocked_tags(corp: &mut CorpState) {
    if corp
        .science
        .materials
        .get(&MaterialFamily::Nanocomposite)
        .is_some_and(|m| m.characterization_bp >= 5_000)
    {
        corp.unlocked_tags.insert("proc_precision_light".into());
    }
    if corp
        .science
        .materials
        .get(&MaterialFamily::Superalloy)
        .is_some_and(|m| m.characterization_bp >= 5_000)
        || corp
            .science
            .materials
            .get(&MaterialFamily::MetamaterialArmor)
            .is_some_and(|m| m.characterization_bp >= 5_000)
    {
        corp.unlocked_tags.insert("proc_mil_spec".into());
    }
    if corp
        .science
        .materials
        .get(&MaterialFamily::Superconductor)
        .is_some_and(|m| m.characterization_bp >= 5_600)
    {
        corp.unlocked_tags.insert("proc_cryo_thermal".into());
    }
    if corp
        .science
        .physics_laws
        .get(&PhysicsDomain::Magnetoplasma)
        .is_some_and(|l| l.fit_precision_bp >= 5_800)
    {
        corp.unlocked_tags.insert("thruster_t3".into());
    }
    if corp
        .science
        .materials
        .get(&MaterialFamily::MetamaterialArmor)
        .is_some_and(|m| m.characterization_bp >= 5_800)
    {
        corp.unlocked_tags.insert("armor_t3".into());
    }
    if corp
        .science
        .physics_laws
        .get(&PhysicsDomain::Electrodynamics)
        .is_some_and(|l| l.fit_precision_bp >= 5_800)
    {
        corp.unlocked_tags.insert("automation_t3".into());
    }
}

/// File a corporate Patent on a Certified Component (`innovation_score_bp >= 10800`), unlocked Tier-2 Process,
/// or flight-tested Ship Blueprint Platform, paying registration fee to the host Polity Patent Office.
pub fn register_patent(
    world: &mut WorldV2,
    corp_id: &str,
    target_kind: &str,
    target_id: &str,
    policy: PatentPolicy,
) -> Result<String, CoreError> {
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
                if specs.innovation_score_bp < 10_600 {
                    return Err(CoreError::InvalidAction(format!(
                        "部件创新度 ({} bp) 未超行业基准 10600 bp，不符合专利授权门槛",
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
                if !matches!(
                    target_id,
                    "proc_precision_light" | "proc_mil_spec" | "proc_cryo_thermal"
                ) {
                    return Err(CoreError::InvalidAction(
                        "仅材料科学解锁的高阶特种制造工艺可申请工艺专利".into(),
                    ));
                }
                if !is_process_unlocked(&corp.science, &corp.unlocked_tags, target_id) {
                    return Err(CoreError::InvalidAction("该特种工艺尚未完成材料表征解锁".into()));
                }
                let label = match target_id {
                    "proc_precision_light" => "微晶纳米复合轻量化精锻工艺",
                    "proc_mil_spec" => "单晶超合金军规硬化冗余工艺",
                    "proc_cryo_thermal" => "强场超导微通道相变热蚀工艺",
                    _ => target_id,
                };
                (corp.host_polity_id.clone(), label.to_string(), 12_800)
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
                let score = 11_600 + (bp.maturity_bp / 5).min(2_400);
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

    let fee = Milli::from_int(PATENT_FILING_FEE_TRADE);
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
    let est_roy = estimate_patent_monthly_royalty(innovation_bp, policy, CorpDoctrine::VerticalTitan);

    let corp = world.corps.get_mut(corp_id).unwrap();
    let est_roy_doc = estimate_patent_monthly_royalty(innovation_bp, policy, corp.doctrine);
    let _ = est_roy;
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
    pat.monthly_royalty_est =
        estimate_patent_monthly_royalty(pat.innovation_score_bp, policy, doctrine);
    Ok(format!(
        "专利「{}」授权策略切换为 {:?}（预计月版税 {}）",
        pat.title,
        policy,
        fmt_milli(pat.monthly_royalty_est)
    ))
}

pub fn estimate_patent_monthly_royalty(
    innovation_score_bp: u32,
    policy: PatentPolicy,
    doctrine: CorpDoctrine,
) -> Milli {
    if policy == PatentPolicy::ProprietaryMonopoly {
        return Milli::ZERO;
    }
    let excess_bp = innovation_score_bp.saturating_sub(10_000) as i64;
    let base_trade_milli = 22_000 + excess_bp * 16; // e.g. 12500 bp -> 62.0 trade/month
    let doc_bp = if doctrine == CorpDoctrine::PatentSyndicate {
        13_000
    } else {
        10_000
    };
    Milli(round_div_i128(base_trade_milli as i128 * doc_bp as i128, 10_000) as i64)
}

/// Feed whole-ship prototype Stage-4 Sea-Trial coupling residuals back into governing Physics Laws!
/// B6 & M6 Hardening:
/// - Deduplicates by `(hull_class, sorted_certified_component_revs)` so renaming/cloning identical hulls NEVER farms free science!
/// - Records ONLY public operating coordinates `(intensity_bp, tuning_bp)` from actual installed components — NEVER touches `law.true_sweet_spot_bp`!
pub fn record_whole_ship_sea_trial_feedback(
    corp: &mut CorpState,
    bp: &crate::v2::types::BlueprintV2,
    day: u64,
) -> u32 {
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
            let rem = 10_000u32.saturating_sub(law.fit_precision_bp);
            let gain = (160 + rem / 25).min(rem);
            law.fit_precision_bp += gain;
            law.empirical_test_count += 1;
            // Strictly evaluate true yield at the ACTUAL installed public component coordinates (zero secret leak!).
            let y = compute_law_yield_bp(law, obs_inten, obs_tune, true);
            law.samples.push(EmpiricalSamplePoint {
                intensity_bp: obs_inten,
                tuning_bp: obs_tune,
                measured_yield_bp: y,
                day,
            });
            if law.samples.len() > 24 {
                law.samples.remove(0);
            }
            total_gain += gain;
        }
    }
    sync_science_unlocked_tags(corp);
    total_gain
}

/// Monthly settlement of Basic Science law fitting, Materials Science constitutive fitting,
/// and Open-License Patent Royalties (`NpcEco -> Corp`, strictly SFC zero-sum!).
pub fn settle_science_and_patents_month(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    let mut notes = Vec::new();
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
                c.science = init_corp_science(&world.rng_secret);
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
            // Unified R&D Trunk: when 6-domain R&D (`active_frontiers`) is configured, domain R&D
            // payroll directly drives law & material characterization with ZERO duplicate billing!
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
                let active_opex = crate::v2::vic3_economy::fixed_operating_costs(c, false).2;
                (Milli(active_opex.raw().saturating_mul(4)) + c.wages_payable)
                    .max(Milli::from_int(250))
            })
            .unwrap_or_else(|| Milli::from_int(250));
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

        // Optional physical lab catalyst samples (+20% fitting velocity when HQ stock has surplus!)
        let mut energy_catalyst = false;
        if paid_basic.raw() > 0
            && world.assets.total_owner_stock(&corp_owner, "energy") >= Milli::from_int(20)
        {
            if world
                .assets
                .consume_any_location(&corp_owner, &hq_loc, &ItemKey::resource("energy"), Milli::from_int(2))
                .is_ok()
            {
                energy_catalyst = true;
            }
        }

        let mut mat_catalysts = [false; 4];
        if paid_mat.raw() > 0 {
            for fam in MaterialFamily::ALL {
                let feed = fam.feed_resource();
                if world.assets.total_owner_stock(&corp_owner, feed) >= Milli::from_int(15)
                    && world
                        .assets
                        .consume_any_location(
                            &corp_owner,
                            &hq_loc,
                            &ItemKey::resource(feed),
                            Milli::from_int(1),
                        )
                        .is_ok()
                {
                    mat_catalysts[fam.index()] = true;
                }
            }
        }

        let doc_sci_mult: i64 = if doctrine == CorpDoctrine::SkunkWorks {
            12_000
        } else {
            10_000
        };

        // Advance Basic Science Physics Law Fitting & Materials Science Characterization!
        if let Some(corp) = world.corps.get_mut(&cid) {
            corp.monthly_rd_acc += total_sci_paid;

            if paid_basic.raw() > 0 {
                let cat_bp: i64 = if energy_catalyst { 12_000 } else { 10_000 };
                for dom in PhysicsDomain::ALL {
                    if let Some(law) = corp.science.physics_laws.get_mut(&dom) {
                        let domain_spend_milli =
                            (paid_basic.raw() * (law.allocated_weight_bp as i64)) / 10_000;
                        if domain_spend_milli <= 0 {
                            continue;
                        }
                        // Concave sqrt funding velocity: 30 trade -> ~173 bp/month; 120 trade -> ~346 bp/month
                        let raw_vel = isqrt_i64(domain_spend_milli) * 1;
                        let vel = round_div_i128(
                            round_div_i128(raw_vel as i128 * doc_sci_mult as i128, 10_000)
                                * cat_bp as i128,
                            10_000,
                        ) as u32;
                        // Armchair theory ceiling: 7300 bp without empirical prototype tests; rises +600 bp per test up to 10000!
                        let theory_cap =
                            (7_300 + law.empirical_test_count.saturating_mul(600)).min(10_000);
                        if law.fit_precision_bp < theory_cap {
                            law.fit_precision_bp = (law.fit_precision_bp + vel).min(theory_cap);
                        } else if law.fit_precision_bp < 10_000 {
                            // Slow residual theoretical crawl above plateau without experiment
                            law.fit_precision_bp = (law.fit_precision_bp + (vel / 6).max(8)).min(10_000);
                        }
                    }
                }
            }

            if paid_mat.raw() > 0 {
                for fam in MaterialFamily::ALL {
                    if let Some(mat) = corp.science.materials.get_mut(&fam) {
                        let fam_spend_milli =
                            (paid_mat.raw() * (mat.allocated_weight_bp as i64)) / 10_000;
                        if fam_spend_milli <= 0 {
                            continue;
                        }
                        let cat_bp: i64 = if mat_catalysts[fam.index()] {
                            12_500
                        } else {
                            10_000
                        };
                        let raw_vel = isqrt_i64(fam_spend_milli);
                        let vel = round_div_i128(
                            round_div_i128(raw_vel as i128 * doc_sci_mult as i128, 10_000)
                                * cat_bp as i128,
                            10_000,
                        ) as u32;
                        let prev_grade = mat.grade_unlocked;
                        let theory_cap =
                            (7_500 + mat.empirical_test_count.saturating_mul(550)).min(10_000);
                        if mat.characterization_bp < theory_cap {
                            mat.characterization_bp =
                                (mat.characterization_bp + vel).min(theory_cap);
                        } else if mat.characterization_bp < 10_000 {
                            mat.characterization_bp =
                                (mat.characterization_bp + (vel / 5).max(10)).min(10_000);
                        }
                        mat.grade_unlocked = material_grade_for_bp(mat.characterization_bp);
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

            sync_science_unlocked_tags(corp);

            // Refresh predicted specs on all un-certified drafts as law/material models sharpen!
            let sci_clone = corp.science.clone();
            for d in corp.science.components.values_mut() {
                if !d.is_baseline_gen0 && d.stage != ComponentDevStage::Certified {
                    let mut refreshed = evaluate_component_specs(
                        &sci_clone,
                        d.category,
                        &d.subtype,
                        d.material_family,
                        &d.process_id,
                        d.intensity_bp,
                        d.tuning_bp,
                        false,
                    );
                    let target_mature = refreshed.reliability_bp.clamp(8_000, 9_880);
                    let teething_init = refreshed
                        .reliability_bp
                        .saturating_sub(950 + (d.intensity_bp.saturating_sub(4_500) as u32) / 5)
                        .clamp(6_800, 8_650)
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
                    let matured = compute_duane_matured_reliability_bp(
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
        let pact_mult_bp = 10_000 + (trade_pacts * 1_500).min(4_500);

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

        let npc_payers = [
            "npc_shipyard_iron",
            "npc_mining_guild",
            "npc_energy_grid",
        ];
        let mut total_royalties = Milli::ZERO;
        let mut open_mature_count = 0u32;

        for (idx, (pat_id, _title, inno_bp, policy, months_lic)) in
            patent_snapshots.into_iter().enumerate()
        {
            if policy != PatentPolicy::OpenLicense {
                continue;
            }
            let est = estimate_patent_monthly_royalty(inno_bp, policy, doctrine)
                .mul_bp(pact_mult_bp);
            let payer_id = npc_payers[idx % npc_payers.len()];
            let payer_acc = AccountId::NpcEco(payer_id.to_string());
            let pay = est.min(world.ledger.balance(&payer_acc).mul_bp_floor(1_500));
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
            if months_lic >= 6 {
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

        if let Some(c) = world.corps.get_mut(&cid) {
            if total_royalties.raw() > 0 {
                c.monthly_revenue_acc += total_royalties;
                c.science.royalties_this_month += total_royalties;
                notes.push(format!(
                    "专利组合月度授权版税到账 {} 贸易额（开放授权 {} 项）",
                    fmt_milli(total_royalties),
                    c.science
                        .patents
                        .values()
                        .filter(|p| p.policy == PatentPolicy::OpenLicense)
                        .count()
                ));
            }
            c.science.npc_tech_diffusion_bp = (open_mature_count * 250).min(1_500);
        }
    }

    Ok(notes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::v2::engine::new_world_v2;
    use crate::v2::types::{reliability_upkeep_mult_bp, GalaxySpec, V2RulesConfig};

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
        let upkeep_draft = reliability_upkeep_mult_bp(rel_draft, 0);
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
            let sci = &mut world.corps.get_mut(&cid).unwrap().science;
            record_component_operating_telemetry(sci, &comp_id, 0, 0, 240)
                .expect("component exists")
        };
        let upkeep_mature = reliability_upkeep_mult_bp(rel_after_service, 0);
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
}

