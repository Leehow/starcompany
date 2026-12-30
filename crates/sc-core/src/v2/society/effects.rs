//! Authoritative read-only aggregator translating live 4-Layer Ideology (`behavioral_hooks`),
//! 5-Domain Institutional Engineering telemetry & mounted methods, Composable Royal Council
//! channels, 4-Stratum natural-person skills, Proclaimed Ascensions, and Hidden Civilization
//! Behavioral Profiles (`theta_bp[6]`) into pure-integer signals for downstream economic,
//! political, military, fiscal, innovation, and feudal subsystems.
//!
//! Hard Invariants:
//! - 100% pure integer (`i64` / `i128` / `bp`), ZERO floats, ZERO `HashMap`/`HashSet`.
//! - ZERO daily Lua calls (`DailyLuaCalls == 0`): reads `BakedLutBank` / `CompiledV2Data` directly.
//! - ZERO label/ID special-casing: every trait emerges from modular Layer-1 JSON attributes.
//! - `HiddenSocietyTruth.theta_bp` is strictly confined to authoritative settlement (`authoritative_*`)
//!   and NEVER projected into `SeatView`, `SeatObservation`, `preview_*`, or AI planners!

use std::collections::BTreeMap;
use std::sync::Arc;

use sc_v2_data::ops::lut::BakedLutBank;
use sc_v2_data::types::CompiledV2Data;

use crate::v2::policy_host::DerivedRules;
use crate::v2::society::cohort::OccupationKind;
use crate::v2::society::institutions::{InstitutionDomain, InstitutionLifecycle};
use crate::v2::society::state::{MinisterSource, StratumVector};
use crate::v2::types::{ColonizationStage, PlanetNode, WorldV2};

/// Pre-parsed Layer-1 practice behavioral hooks & society couplings cached per
/// `(Weak<CompiledV2Data>, Weak<BakedLutBank>)` (100% hot-reload instant, ZERO JSON traversal in hot loops!).
struct SocietyEffectsRulesCache {
    /// `base_practice_id -> [savings_bp, luxury_demand_bp, unrest_tolerance_bp, orthodoxy_convergence_bp, edu_openness_bp, edu_demand_bp]`
    practice_hooks: BTreeMap<String, [i64; 6]>,
    couplings: BTreeMap<String, i64>,
    complex_sector_skill_weight_bp: i64,
    proclamation_silicon_mach_bonus_bp: i64,
}

impl SocietyEffectsRulesCache {
    fn from_bundle(data: &CompiledV2Data, luts: Option<&BakedLutBank>) -> Self {
        let mut practice_hooks = BTreeMap::new();
        if let Some(catalog) = data
            .section("/society/practices_and_strata/practices")
            .and_then(serde_json::Value::as_object)
        {
            for (pid, def) in catalog {
                if let Some(hooks) = def
                    .get("behavioral_hooks")
                    .and_then(serde_json::Value::as_object)
                {
                    let arr = [
                        hooks.get("savings_bp").and_then(serde_json::Value::as_i64).unwrap_or(0),
                        hooks.get("luxury_demand_bp").and_then(serde_json::Value::as_i64).unwrap_or(0),
                        hooks.get("unrest_tolerance_bp").and_then(serde_json::Value::as_i64).unwrap_or(0),
                        hooks.get("orthodoxy_convergence_bp").and_then(serde_json::Value::as_i64).unwrap_or(0),
                        hooks.get("edu_openness_bp").and_then(serde_json::Value::as_i64).unwrap_or(0),
                        hooks.get("edu_demand_bp").and_then(serde_json::Value::as_i64).unwrap_or(0),
                    ];
                    practice_hooks.insert(pid.clone(), arr);
                }
            }
        }

        let mut couplings = BTreeMap::new();
        if let Some(sec) = data
            .section("/society/practices_and_strata/society_couplings")
            .and_then(serde_json::Value::as_object)
        {
            for (k, v) in sec {
                if let Some(val) = v.as_i64() {
                    couplings.insert(k.clone(), val);
                }
            }
        }
        if let Some(baked) = luts
            .and_then(|l| l.rule_at("/society_couplings"))
            .and_then(serde_json::Value::as_object)
        {
            for (k, v) in baked {
                if let Some(val) = v.as_i64() {
                    couplings.insert(k.clone(), val);
                }
            }
        }

        let complex_sector_skill_weight_bp = couplings
            .get("complex_sector_skill_weight_bp")
            .copied()
            .unwrap_or(4_500);
        let proclamation_silicon_mach_bonus_bp = data.i64_at(
            "/society/compact_and_ascension/ascension_rules/proclamation_silicon_mach_bonus_bp",
            1_500,
        );

        Self {
            practice_hooks,
            couplings,
            complex_sector_skill_weight_bp,
            proclamation_silicon_mach_bonus_bp,
        }
    }

    #[inline]
    fn load(world: &WorldV2) -> Arc<Self> {
        thread_local! {
            static LAST: std::cell::RefCell<Option<DerivedRules<SocietyEffectsRulesCache>>> =
                const { std::cell::RefCell::new(None) };
        }
        LAST.with(|cached| DerivedRules::load(cached, world, Self::from_bundle))
    }
}

/// Fast zero-allocation read of a Layer-1 coupling weight (`data/v2/society/practices_and_strata.json -> society_couplings`)
/// via cached `DerivedRules` (daily 0-Lua safe & hot-reload instant!).
#[inline]
pub fn coupling_i64(world: &WorldV2, key: &str, fallback: i64) -> i64 {
    SocietyEffectsRulesCache::load(world)
        .couplings
        .get(key)
        .copied()
        .unwrap_or(fallback)
}

#[inline]
pub fn bp_delta(delta: i64, weight_bp: i64) -> i64 {
    (i128::from(delta) * i128::from(weight_bp) / 10_000) as i64
}

/// Planet-scoped adoption-weighted behavioral hooks & skill shares.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PlanetSocietyEffects {
    pub savings_bp: i64,
    pub luxury_demand_bp: i64,
    pub unrest_tolerance_bp: i64,
    pub orthodoxy_convergence_bp: i64,
    pub edu_openness_bp: i64,
    pub edu_demand_bp: i64,
    pub literate_plus_bp: i64,
    pub skilled_plus_bp: i64,
    pub researcher_bp: i64,
}

/// Polity-scoped authoritative society, institutional, council, ascension, and civilization-profile signals.
/// NEVER pass `theta_bp` to `SeatView`, `SeatObservation`, `preview_*`, or AI planners!
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PolitySocietyEffects {
    pub hooks: PlanetSocietyEffects,
    /// `[family_edu, authority_deference, stranger_trust, status_sensitivity, novelty_openness, risk_tolerance]` (`0..=10_000 bp`).
    pub theta_bp: [i64; 6],
    // Domain 1: Research & Talent
    pub research_talent_kpi_bp: i64,
    pub research_talent_rel_bp: i64,
    pub has_peer_review_autonomy: bool,
    // Domain 3: Fiscal & Administration
    pub fiscal_admin_kpi_bp: i64,
    pub fiscal_admin_rel_bp: i64,
    pub has_fiscal_independent_audit: bool,
    pub has_fiscal_cross_audit: bool,
    pub has_fiscal_escrow: bool,
    // Domain 4: Corporate Governance
    pub corp_gov_kpi_bp: i64,
    pub corp_gov_rel_bp: i64,
    pub has_property_registry: bool,
    pub has_corp_cross_audit: bool,
    pub has_limited_liability: bool,
    // Domain 5: Military Organization
    pub mil_org_kpi_bp: i64,
    pub mil_org_rel_bp: i64,
    pub mil_reserve_persons: i64,
    pub has_task_command: bool,
    pub has_mil_honor_citation: bool,
    pub is_centralized_mil: bool,
    // Council & Ceremonial Wings
    pub silicon_coprocessor_online: bool,
    pub total_exec_channels: i64,
    pub has_assembly: bool,
    pub has_hereditary_council: bool,
    pub living_deity_proclaimed: bool,
    pub cult_zeal_bp: i64,
    pub satire_spark_bp: i64,
    // Proclaimed Ascensions
    pub asc_silicon_proclaimed: bool,
    pub asc_bio_proclaimed: bool,
    pub asc_noosphere_proclaimed: bool,
    pub asc_cosmopolitan_proclaimed: bool,
}

impl Default for PolitySocietyEffects {
    fn default() -> Self {
        Self {
            hooks: PlanetSocietyEffects::default(),
            theta_bp: [5_000; 6],
            research_talent_kpi_bp: 10_000,
            research_talent_rel_bp: 0,
            has_peer_review_autonomy: false,
            fiscal_admin_kpi_bp: 10_000,
            fiscal_admin_rel_bp: 0,
            has_fiscal_independent_audit: false,
            has_fiscal_cross_audit: false,
            has_fiscal_escrow: false,
            corp_gov_kpi_bp: 10_000,
            corp_gov_rel_bp: 0,
            has_property_registry: false,
            has_corp_cross_audit: false,
            has_limited_liability: false,
            mil_org_kpi_bp: 10_000,
            mil_org_rel_bp: 0,
            mil_reserve_persons: 0,
            has_task_command: false,
            has_mil_honor_citation: false,
            is_centralized_mil: false,
            silicon_coprocessor_online: false,
            total_exec_channels: 2,
            has_assembly: false,
            has_hereditary_council: false,
            living_deity_proclaimed: false,
            cult_zeal_bp: 0,
            satire_spark_bp: 0,
            asc_silicon_proclaimed: false,
            asc_bio_proclaimed: false,
            asc_noosphere_proclaimed: false,
            asc_cosmopolitan_proclaimed: false,
        }
    }
}

/// Aggregate adoption-weighted `behavioral_hooks` and skill shares on a single planet
/// using a pre-loaded `SocietyEffectsRulesCache` (ZERO JSON pointer / `serde_json::Value` lookups!).
fn planet_society_effects_with_cache(
    world: &WorldV2,
    polity_id: &str,
    planet_id: &str,
    cache: &SocietyEffectsRulesCache,
) -> PlanetSocietyEffects {
    let mut out = PlanetSocietyEffects::default();

    let sv = world
        .society
        .strata
        .planet_civilians
        .get(planet_id)
        .copied()
        .unwrap_or_default();
    let tot = sv.total();
    if tot > 0 {
        out.literate_plus_bp = i64::from(sv.literate_plus_bp());
        out.skilled_plus_bp = i64::from(sv.skilled_plus_bp());
        out.researcher_bp = ((i128::from(sv.researcher) * 10_000) / i128::from(tot))
            .clamp(0, 10_000) as i64;
    }

    let Some(ps) = world.society.polities.get(polity_id) else {
        return out;
    };
    let Some(adoptions) = ps.planet_adoptions.get(planet_id) else {
        return out;
    };
    if cache.practice_hooks.is_empty() {
        return out;
    }

    let mut w_sum = 0i128;
    let mut sav = 0i128;
    let mut lux = 0i128;
    let mut unr = 0i128;
    let mut ort = 0i128;
    let mut opn = 0i128;
    let mut edu = 0i128;

    for (vid, entry) in adoptions {
        let w = i128::from(entry.x_bp);
        if w <= 0 {
            continue;
        }
        let base_id = ps
            .practice_versions
            .get(vid)
            .map(|v| v.base_practice_id.as_str())
            .unwrap_or(vid.as_str());
        let Some(hooks) = cache.practice_hooks.get(base_id) else {
            continue;
        };
        w_sum += w;
        sav += w * i128::from(hooks[0]);
        lux += w * i128::from(hooks[1]);
        unr += w * i128::from(hooks[2]);
        ort += w * i128::from(hooks[3]);
        opn += w * i128::from(hooks[4]);
        edu += w * i128::from(hooks[5]);
    }

    if w_sum > 0 {
        let denom = w_sum.max(10_000);
        out.savings_bp = (sav / denom).clamp(-3_500, 3_500) as i64;
        out.luxury_demand_bp = (lux / denom).clamp(-3_500, 3_500) as i64;
        out.unrest_tolerance_bp = (unr / denom).clamp(-3_500, 3_500) as i64;
        out.orthodoxy_convergence_bp = (ort / denom).clamp(-3_500, 3_500) as i64;
        out.edu_openness_bp = (opn / denom).clamp(-3_500, 3_500) as i64;
        out.edu_demand_bp = (edu / denom).clamp(-3_500, 3_500) as i64;
    }

    out
}

/// Aggregate adoption-weighted `behavioral_hooks` and skill shares on a single planet.
pub fn planet_society_effects(
    world: &WorldV2,
    polity_id: &str,
    planet_id: &str,
) -> PlanetSocietyEffects {
    let cache = SocietyEffectsRulesCache::load(world);
    planet_society_effects_with_cache(world, polity_id, planet_id, &cache)
}

/// O(1) polity-scoped structural society, institutional, council, ascension, and hidden-profile aggregator.
/// Does NOT scan galaxy planets (`hooks` and `mil_reserve_persons` stay default `0`).
/// Ideal for callers that only need `theta_bp`, institutional KPIs/methods, council channels, wings, or ascensions!
pub fn polity_structural_effects(world: &WorldV2, polity_id: &str) -> PolitySocietyEffects {
    let mut out = PolitySocietyEffects::default();

    if let Some(ht) = world.society.hidden_truth.get(polity_id) {
        for i in 0..6 {
            out.theta_bp[i] = i64::from(ht.theta_bp[i]);
        }
    }

    let Some(ps) = world.society.polities.get(polity_id) else {
        return out;
    };

    // Council & Ceremonial Wings
    out.silicon_coprocessor_online = ps.runtime.silicon_coprocessor_online;
    out.total_exec_channels =
        i64::from(ps.runtime.crown_channels_total) + i64::from(ps.runtime.minister_channels_total);
    out.has_assembly = !ps.charter.chambers.is_empty();
    out.has_hereditary_council = ps
        .charter
        .minister_seats
        .iter()
        .any(|s| s.source == MinisterSource::Hereditary && s.holder_id.is_some())
        || ps.charter.chambers.iter().any(|c| {
            matches!(
                c.franchise,
                crate::v2::society::state::ChamberFranchise::NobleHouses
                    | crate::v2::society::state::ChamberFranchise::EstatesTripartite
            )
        });
    out.living_deity_proclaimed = ps.wings.living_deity_proclaimed;
    out.cult_zeal_bp = i64::from(ps.wings.last_cult_zeal_bp);
    out.satire_spark_bp = i64::from(ps.wings.last_satire_spark_bp);

    // Proclaimed Ascensions
    out.asc_silicon_proclaimed = ps
        .ascension_routes
        .get("silicon_forge")
        .is_some_and(|r| r.proclaimed);
    out.asc_bio_proclaimed = ps
        .ascension_routes
        .get("bio_evolution")
        .is_some_and(|r| r.proclaimed);
    out.asc_noosphere_proclaimed = ps
        .ascension_routes
        .get("noosphere_resonance")
        .is_some_and(|r| r.proclaimed);
    out.asc_cosmopolitan_proclaimed = ps
        .ascension_routes
        .get("cosmopolitan_ark")
        .is_some_and(|r| r.proclaimed);

    // Domain 1: Research & Talent
    if ps.research_talent_telemetry.active_version_id.is_some() {
        out.research_talent_kpi_bp =
            i64::from(ps.research_talent_telemetry.realized_research_talent_eff_bp).max(6_500);
        out.research_talent_rel_bp = i64::from(ps.research_talent_telemetry.series_reliability_bp);
    }
    if let Some(rt_id) = ps.enacted_by_domain.get(&InstitutionDomain::ResearchAndTalent) {
        if let Some(rt) = ps.institution_runtimes.get(rt_id) {
            if rt.lifecycle == InstitutionLifecycle::Enacted {
                if let Some(bp) = ps.institution_blueprints.get(&rt.version_id) {
                    out.has_peer_review_autonomy = bp.method_dag.has_method("peer_review_autonomy");
                }
            }
        }
    }

    // Domain 3: Fiscal & Administration
    if ps.fiscal_administration_telemetry.active_version_id.is_some() {
        out.fiscal_admin_kpi_bp =
            i64::from(ps.fiscal_administration_telemetry.primary_kpi_bp).max(6_500);
        out.fiscal_admin_rel_bp = i64::from(ps.fiscal_administration_telemetry.series_reliability_bp);
    }
    if let Some(rt_id) = ps.enacted_by_domain.get(&InstitutionDomain::FiscalAndAdministration) {
        if let Some(rt) = ps.institution_runtimes.get(rt_id) {
            if rt.lifecycle == InstitutionLifecycle::Enacted {
                if let Some(bp) = ps.institution_blueprints.get(&rt.version_id) {
                    out.has_fiscal_independent_audit =
                        bp.axes.information_flow.primary == "independent_audit"
                            || bp.axes.information_flow.primary == "open_public";
                    out.has_fiscal_cross_audit = bp.method_dag.has_method("cross_audit");
                    out.has_fiscal_escrow = bp.method_dag.has_method("escrow_milestone");
                }
            }
        }
    }

    // Domain 4: Corporate Governance
    if ps.corporate_governance_telemetry.active_version_id.is_some() {
        out.corp_gov_kpi_bp =
            i64::from(ps.corporate_governance_telemetry.primary_kpi_bp).max(6_500);
        out.corp_gov_rel_bp = i64::from(ps.corporate_governance_telemetry.series_reliability_bp);
    }
    if let Some(rt_id) = ps.enacted_by_domain.get(&InstitutionDomain::CorporateGovernance) {
        if let Some(rt) = ps.institution_runtimes.get(rt_id) {
            if rt.lifecycle == InstitutionLifecycle::Enacted {
                if let Some(bp) = ps.institution_blueprints.get(&rt.version_id) {
                    out.has_property_registry = bp.method_dag.has_method("property_registry");
                    out.has_corp_cross_audit = bp.method_dag.has_method("cross_audit");
                    out.has_limited_liability = bp.axes.liability.primary == "limited_liability";
                }
            }
        }
    }

    // Domain 5: Military Organization
    if ps.military_organization_telemetry.active_version_id.is_some() {
        out.mil_org_kpi_bp =
            i64::from(ps.military_organization_telemetry.primary_kpi_bp).max(6_500);
        out.mil_org_rel_bp = i64::from(ps.military_organization_telemetry.series_reliability_bp);
    }
    if let Some(rt_id) = ps.enacted_by_domain.get(&InstitutionDomain::MilitaryOrganization) {
        if let Some(rt) = ps.institution_runtimes.get(rt_id) {
            if rt.lifecycle == InstitutionLifecycle::Enacted {
                if let Some(bp) = ps.institution_blueprints.get(&rt.version_id) {
                    out.has_task_command = bp.method_dag.has_method("task_command_delegation");
                    out.has_mil_honor_citation = bp.method_dag.has_method("honor_citation");
                    out.is_centralized_mil = bp.axes.org_structure.primary == "centralized"
                        || bp.axes.decision_making.primary == "autocratic";
                }
            }
        }
    }

    out
}

/// Population-weighted hooks & strata aggregation over a pre-filtered slice of planets owned by `polity_id`.
pub fn authoritative_polity_hooks_for_planets(
    world: &WorldV2,
    polity_id: &str,
    planets: &[&PlanetNode],
) -> PlanetSocietyEffects {
    let cache = SocietyEffectsRulesCache::load(world);
    let mut hooks = PlanetSocietyEffects::default();
    let mut pop_w = 0i128;
    let mut sav = 0i128;
    let mut lux = 0i128;
    let mut unr = 0i128;
    let mut ort = 0i128;
    let mut opn = 0i128;
    let mut edu = 0i128;
    let mut total_sv = StratumVector::default();

    for &pl in planets {
        if pl.owner_polity.as_deref() != Some(polity_id)
            || pl.stage != ColonizationStage::Operational
        {
            continue;
        }
        let pw = i128::from(pl.population.max(1));
        let pe = planet_society_effects_with_cache(world, polity_id, &pl.id, &cache);
        pop_w += pw;
        sav += pw * i128::from(pe.savings_bp);
        lux += pw * i128::from(pe.luxury_demand_bp);
        unr += pw * i128::from(pe.unrest_tolerance_bp);
        ort += pw * i128::from(pe.orthodoxy_convergence_bp);
        opn += pw * i128::from(pe.edu_openness_bp);
        edu += pw * i128::from(pe.edu_demand_bp);

        if let Some(sv) = world.society.strata.planet_civilians.get(&pl.id) {
            total_sv.add_assign(*sv);
        }
    }

    if pop_w > 0 {
        hooks.savings_bp = (sav / pop_w) as i64;
        hooks.luxury_demand_bp = (lux / pop_w) as i64;
        hooks.unrest_tolerance_bp = (unr / pop_w) as i64;
        hooks.orthodoxy_convergence_bp = (ort / pop_w) as i64;
        hooks.edu_openness_bp = (opn / pop_w) as i64;
        hooks.edu_demand_bp = (edu / pop_w) as i64;
    }
    let tot_civ = total_sv.total();
    if tot_civ > 0 {
        hooks.literate_plus_bp = i64::from(total_sv.literate_plus_bp());
        hooks.skilled_plus_bp = i64::from(total_sv.skilled_plus_bp());
        hooks.researcher_bp = ((i128::from(total_sv.researcher) * 10_000) / i128::from(tot_civ))
            .clamp(0, 10_000) as i64;
    }
    hooks
}

/// Population-weighted hooks & strata aggregation for one polity (skips `planet_cohorts` scan).
pub fn authoritative_polity_hooks(world: &WorldV2, polity_id: &str) -> PlanetSocietyEffects {
    let cache = SocietyEffectsRulesCache::load(world);
    let mut hooks = PlanetSocietyEffects::default();
    let mut pop_w = 0i128;
    let mut sav = 0i128;
    let mut lux = 0i128;
    let mut unr = 0i128;
    let mut ort = 0i128;
    let mut opn = 0i128;
    let mut edu = 0i128;
    let mut total_sv = StratumVector::default();

    for pl in world.galaxy.planets.values() {
        if pl.owner_polity.as_deref() != Some(polity_id)
            || pl.stage != ColonizationStage::Operational
        {
            continue;
        }
        let pw = i128::from(pl.population.max(1));
        let pe = planet_society_effects_with_cache(world, polity_id, &pl.id, &cache);
        pop_w += pw;
        sav += pw * i128::from(pe.savings_bp);
        lux += pw * i128::from(pe.luxury_demand_bp);
        unr += pw * i128::from(pe.unrest_tolerance_bp);
        ort += pw * i128::from(pe.orthodoxy_convergence_bp);
        opn += pw * i128::from(pe.edu_openness_bp);
        edu += pw * i128::from(pe.edu_demand_bp);

        if let Some(sv) = world.society.strata.planet_civilians.get(&pl.id) {
            total_sv.add_assign(*sv);
        }
    }

    if pop_w > 0 {
        hooks.savings_bp = (sav / pop_w) as i64;
        hooks.luxury_demand_bp = (lux / pop_w) as i64;
        hooks.unrest_tolerance_bp = (unr / pop_w) as i64;
        hooks.orthodoxy_convergence_bp = (ort / pop_w) as i64;
        hooks.edu_openness_bp = (opn / pop_w) as i64;
        hooks.edu_demand_bp = (edu / pop_w) as i64;
    }
    let tot_civ = total_sv.total();
    if tot_civ > 0 {
        hooks.literate_plus_bp = i64::from(total_sv.literate_plus_bp());
        hooks.skilled_plus_bp = i64::from(total_sv.skilled_plus_bp());
        hooks.researcher_bp = ((i128::from(total_sv.researcher) * 10_000) / i128::from(tot_civ))
            .clamp(0, 10_000) as i64;
    }
    hooks
}

/// Single-pass O(P) galaxy scan computing full `PolitySocietyEffects` for ALL polities simultaneously!
pub fn authoritative_polity_effects_all(world: &WorldV2) -> BTreeMap<String, PolitySocietyEffects> {
    let cache = SocietyEffectsRulesCache::load(world);
    #[derive(Default)]
    struct Acc {
        pop_w: i128,
        sav: i128,
        lux: i128,
        unr: i128,
        ort: i128,
        opn: i128,
        edu: i128,
        total_sv: StratumVector,
        mil_res: i64,
    }
    let mut accs: BTreeMap<&str, Acc> = BTreeMap::new();
    for pl in world.galaxy.planets.values() {
        if pl.stage != ColonizationStage::Operational {
            continue;
        }
        let Some(pid) = pl.owner_polity.as_deref() else {
            continue;
        };
        let pw = i128::from(pl.population.max(1));
        let pe = planet_society_effects_with_cache(world, pid, &pl.id, &cache);
        let a = accs.entry(pid).or_default();
        a.pop_w += pw;
        a.sav += pw * i128::from(pe.savings_bp);
        a.lux += pw * i128::from(pe.luxury_demand_bp);
        a.unr += pw * i128::from(pe.unrest_tolerance_bp);
        a.ort += pw * i128::from(pe.orthodoxy_convergence_bp);
        a.opn += pw * i128::from(pe.edu_openness_bp);
        a.edu += pw * i128::from(pe.edu_demand_bp);
        if let Some(sv) = world.society.strata.planet_civilians.get(&pl.id) {
            a.total_sv.add_assign(*sv);
        }
        if let Some(coh) = world.society.planet_cohorts.get(&pl.id) {
            for (k, &v) in &coh.partitions {
                if k.occupation == OccupationKind::MilitaryReserve && v > 0 {
                    a.mil_res = a.mil_res.saturating_add(v);
                }
            }
        }
    }

    let mut out = BTreeMap::new();
    for pid in world.polities.keys() {
        let mut fx = polity_structural_effects(world, pid);
        if let Some(a) = accs.get(pid.as_str()) {
            fx.mil_reserve_persons = a.mil_res;
            if a.pop_w > 0 {
                fx.hooks.savings_bp = (a.sav / a.pop_w) as i64;
                fx.hooks.luxury_demand_bp = (a.lux / a.pop_w) as i64;
                fx.hooks.unrest_tolerance_bp = (a.unr / a.pop_w) as i64;
                fx.hooks.orthodoxy_convergence_bp = (a.ort / a.pop_w) as i64;
                fx.hooks.edu_openness_bp = (a.opn / a.pop_w) as i64;
                fx.hooks.edu_demand_bp = (a.edu / a.pop_w) as i64;
            }
            let tot_civ = a.total_sv.total();
            if tot_civ > 0 {
                fx.hooks.literate_plus_bp = i64::from(a.total_sv.literate_plus_bp());
                fx.hooks.skilled_plus_bp = i64::from(a.total_sv.skilled_plus_bp());
                fx.hooks.researcher_bp = ((i128::from(a.total_sv.researcher) * 10_000)
                    / i128::from(tot_civ))
                .clamp(0, 10_000) as i64;
            }
        }
        out.insert(pid.clone(), fx);
    }
    out
}

/// Authoritative polity-wide society, institutional, council, ascension, and hidden-profile aggregator.
/// STRICTLY for authoritative simulation settlement — NEVER project `theta_bp` to UI or AI planners!
pub fn authoritative_polity_effects(world: &WorldV2, polity_id: &str) -> PolitySocietyEffects {
    let cache = SocietyEffectsRulesCache::load(world);
    let mut out = polity_structural_effects(world, polity_id);

    // Aggregate population-weighted hooks, strata, and MilitaryReserve cohorts across operational planets
    let mut pop_w = 0i128;
    let mut sav = 0i128;
    let mut lux = 0i128;
    let mut unr = 0i128;
    let mut ort = 0i128;
    let mut opn = 0i128;
    let mut edu = 0i128;
    let mut total_sv = StratumVector::default();
    let mut mil_res = 0i64;

    for pl in world.galaxy.planets.values() {
        if pl.owner_polity.as_deref() != Some(polity_id)
            || pl.stage != ColonizationStage::Operational
        {
            continue;
        }
        let pw = i128::from(pl.population.max(1));
        let pe = planet_society_effects_with_cache(world, polity_id, &pl.id, &cache);
        pop_w += pw;
        sav += pw * i128::from(pe.savings_bp);
        lux += pw * i128::from(pe.luxury_demand_bp);
        unr += pw * i128::from(pe.unrest_tolerance_bp);
        ort += pw * i128::from(pe.orthodoxy_convergence_bp);
        opn += pw * i128::from(pe.edu_openness_bp);
        edu += pw * i128::from(pe.edu_demand_bp);

        if let Some(sv) = world.society.strata.planet_civilians.get(&pl.id) {
            total_sv.add_assign(*sv);
        }
        if let Some(coh) = world.society.planet_cohorts.get(&pl.id) {
            for (k, &v) in &coh.partitions {
                if k.occupation == OccupationKind::MilitaryReserve && v > 0 {
                    mil_res = mil_res.saturating_add(v);
                }
            }
        }
    }
    out.mil_reserve_persons = mil_res;

    if pop_w > 0 {
        out.hooks.savings_bp = (sav / pop_w) as i64;
        out.hooks.luxury_demand_bp = (lux / pop_w) as i64;
        out.hooks.unrest_tolerance_bp = (unr / pop_w) as i64;
        out.hooks.orthodoxy_convergence_bp = (ort / pop_w) as i64;
        out.hooks.edu_openness_bp = (opn / pop_w) as i64;
        out.hooks.edu_demand_bp = (edu / pop_w) as i64;
    }
    let tot_civ = total_sv.total();
    if tot_civ > 0 {
        out.hooks.literate_plus_bp = i64::from(total_sv.literate_plus_bp());
        out.hooks.skilled_plus_bp = i64::from(total_sv.skilled_plus_bp());
        out.hooks.researcher_bp = ((i128::from(total_sv.researcher) * 10_000) / i128::from(tot_civ))
            .clamp(0, 10_000) as i64;
    }

    out
}

/// Pure-integer helper computing complex-sector workforce skill productivity multiplier (`bp`, `8_000..=12_500`).
/// Basic extraction (`Mining`, `AgriFood`) stays unaffected by academic credentials (`10_000 bp`),
/// while high-complexity sectors (`HiTech`, `AiCompute`, `MachineWorks`, `OrdnanceWorks`, `HeavyAlloy`)
/// respond strongly to `skilled_plus_bp` and `literate_plus_bp`!
pub fn sector_skill_productivity_bp(
    world: &WorldV2,
    sector: crate::v2::types::FirmSector,
    pe: &PlanetSocietyEffects,
    asc_silicon: bool,
) -> i64 {
    use crate::v2::types::FirmSector;
    // Sector complexity sensitivity (`0` = pure extraction, `10_000` = frontier high-tech / AI compute)
    let sens_bp: i64 = match sector {
        FirmSector::Mining | FirmSector::RareGas | FirmSector::AgriFood => 0,
        FirmSector::EnergyGrid | FirmSector::LightConsumer => 2_500,
        FirmSector::HeavyAlloy | FirmSector::LuxuryAtelier => 5_500,
        FirmSector::MachineWorks | FirmSector::OrdnanceWorks => 8_000,
        FirmSector::HiTech | FirmSector::AiCompute => 10_000,
    };
    if sens_bp == 0 {
        return 10_000;
    }
    let cache = SocietyEffectsRulesCache::load(world);
    let skill_weight = cache.complex_sector_skill_weight_bp;
    // Baseline reference workforce skill (`2_000 bp` skilled+ and `4_000 bp` literate+);
    // planets above baseline earn productivity premiums, below baseline face skill drag.
    let skill_index_bp = (pe.skilled_plus_bp * 7 + pe.literate_plus_bp * 3) / 10;
    let raw_delta = skill_index_bp - 2_600;
    let scaled = (i128::from(raw_delta) * i128::from(skill_weight) * i128::from(sens_bp)
        / 100_000_000) as i64;
    let asc_bonus = if asc_silicon
        && matches!(
            sector,
            FirmSector::HiTech | FirmSector::AiCompute | FirmSector::MachineWorks
        )
    {
        cache.proclamation_silicon_mach_bonus_bp / 2
    } else {
        0
    };
    (10_000 + scaled + asc_bonus).clamp(8_000, 12_800)
}
