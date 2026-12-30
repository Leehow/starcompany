//! Seat-Isolated Authoritative Projection for Lord Social Science, Living 4-Layer Ideology,
//! Social Academy, Versailles Capital Compact, Composable Royal Council Chamber,
//! Ceremonial Wings (*The Great Dictator* Self-Crowning), and Ascension Signals.
//!
//! Strict Invariant: ZERO hidden truth (`rng_secret`, `cosmic_truth`, governor `greed_bp`,
//! `death_month`, undetected `UndergroundPact`) may EVER enter `ViewSociety`.
//! Both `Seat::Lord` and `Seat::Corp` receive the public `sovereign_grand_title_zh` and
//! public host-polity regime/monopoly header; only `Seat::Lord` receives private surveys,
//! pilots, steering orders, telemetry risk board, and court appointment controls.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::v2::society::behavior::{effective_uncertainty_bp, BakedBehaviorParams, SocialObservationRecord};
use crate::v2::society::cohort::{AgeBand, BakedCohortParams, OccupationKind};
use crate::v2::society::institutions::{
    compile_institution_from_obs, DomainFlowLinkView, DomainInstitutionalTelemetry,
    InstitutionDomain, InstitutionRuntimeRecord, InstitutionVersion, MethodDag,
    ResearchTalentTelemetry, ResourceConsortiumTelemetry, SocialDiscipline,
    TypedInstitutionAxes9,
};
use crate::v2::society::studies::{ActiveCompetingStudy, CompletedCompetingStudy};
use crate::v2::society::state::{
    ActivePilot, AdoptionEntry, AscensionCrisisStage, AscensionRouteState, CapitalCompactRecord,
    CeremonialSeatState, ContingencyRule, CouncilChannelRules, CouncilCharter, ExecutionChannelTask, NotableArchetype,
    NotableCharacter, PilotReport, PlanetTelemetryReport, PracticeVersion, StandingShortageCase,
    SteerOrder, StrategicDirective, StratumVector, SurveyRecord,
};
use crate::v2::types::{ColonizationStage, FirmSector, PlanetId, Seat, WorldV2};

// ============================= Phase 1 Observable-Only Engineering Views (ZERO Hidden Truth!) =============================

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ViewBehaviorRadarAxis {
    pub axis_id: String,
    pub label_zh: String,
    pub ideal_bp: u16,
    pub measured_bp: Option<u16>,
    pub uncertainty_bp: u16,
    pub tested: bool,
    pub stale: bool,
    pub condition_summary_zh: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ViewSystemicGapCard {
    pub gap_id: String,
    pub title_zh: String,
    pub detail_zh: String,
    pub severity: String,
    pub recommended_topic_id: String,
    pub recommended_domain: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ViewAgeBandFlowRow {
    pub band_id: String,
    pub label_zh: String,
    pub plasticity_pct: u16,
    pub total_persons: i64,
    pub general_civilian: i64,
    pub academy_research: i64,
    pub domestic_industry: i64,
    pub bureaucracy: i64,
    pub military_reserve: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ViewDisciplineRow {
    pub id: String,
    pub label_zh: String,
    pub focus_zh: String,
    pub monthly_budget_cr: i64,
    pub max_monthly_budget_cr: i64,
    pub xp: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ViewMethodCatalogRow {
    pub id: String,
    pub label_zh: String,
    pub short_zh: String,
    pub disciplines_zh: Vec<String>,
    pub unlock_xp: i64,
    pub current_xp: i64,
    pub unlocked: bool,
    pub quality_bp: u16,
    pub monthly_upkeep_cr: i64,
    pub effect_zh: String,
    pub is_active_focus: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ViewStudySchoolRow {
    pub school_id: String,
    pub label_zh: String,
    pub hypothesis_zh: String,
    pub cost_tier_zh: String,
    pub recommended_axes: BTreeMap<String, String>,
    pub recommended_methods: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ViewStudyTopicRow {
    pub topic_id: String,
    pub label_zh: String,
    pub domain: String,
    pub estimand_kind: String,
    pub default_months: u8,
    pub min_budget_cr: i64,
    pub default_budget_cr: i64,
    pub quantity_label_zh: String,
    pub quality_label_zh: String,
    pub schools: Vec<ViewStudySchoolRow>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ViewAxisOptionRow {
    pub id: String,
    pub label_zh: String,
    pub unbounded_exposure: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ViewAxisCatalogRow {
    pub axis_id: String,
    pub label_zh: String,
    pub options: Vec<ViewAxisOptionRow>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ViewDomainCatalogRow {
    pub domain: String,
    pub label_zh: String,
    pub short_zh: String,
    pub phase: u8,
    pub summary_zh: String,
    pub primary_axes: Vec<String>,
    pub default_axes: TypedInstitutionAxes9,
    pub active_runtime_id: Option<String>,
    pub series_reliability_bp: u16,
    pub bottleneck_reason_zh: String,
    pub flow_links: Vec<DomainFlowLinkView>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ViewSocietyEngineering {
    pub rules_rev: u32,
    pub cultural_vision_bp: BTreeMap<String, u16>,
    pub observable_behavior_radar: Vec<ViewBehaviorRadarAxis>,
    pub top_systemic_gaps: Vec<ViewSystemicGapCard>,
    pub age_career_flow: Vec<ViewAgeBandFlowRow>,
    pub disciplines: Vec<ViewDisciplineRow>,
    pub active_method_focus: Option<String>,
    pub methods_catalog: Vec<ViewMethodCatalogRow>,
    pub study_topics: Vec<ViewStudyTopicRow>,
    pub active_studies: Vec<ActiveCompetingStudy>,
    pub completed_studies: Vec<CompletedCompetingStudy>,
    pub epistemic_archive: Vec<SocialObservationRecord>,
    pub domains_catalog: Vec<ViewDomainCatalogRow>,
    pub axes_catalog: Vec<ViewAxisCatalogRow>,
    pub blueprints: Vec<InstitutionVersion>,
    pub runtimes: Vec<InstitutionRuntimeRecord>,
    pub research_talent_telemetry: ResearchTalentTelemetry,
    pub resource_consortium_telemetry: ResourceConsortiumTelemetry,
    pub corporate_governance_telemetry: DomainInstitutionalTelemetry,
    pub military_organization_telemetry: DomainInstitutionalTelemetry,
    pub fiscal_administration_telemetry: DomainInstitutionalTelemetry,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ViewPracticeCatalogItem {
    pub id: String,
    pub layer: String,
    pub label_zh: String,
    pub exclusive_group: String,
    pub eligibility: String,
    pub payer: String,
    pub ascension_tags: Vec<String>,
    pub demand_goods: Vec<String>,
    pub effect_chips_zh: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ViewAmendmentCatalogItem {
    pub id: String,
    pub label_zh: String,
    pub summary_zh: String,
    pub payer_override: String,
    pub eligibility_override: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ViewPlanetSocietyRow {
    pub planet_id: PlanetId,
    pub planet_name: String,
    pub is_capital: bool,
    pub strata: StratumVector,
    pub cultural_media_share_bp: u16,
    pub adoptions: BTreeMap<String, AdoptionEntry>,
    pub telemetry: Option<PlanetTelemetryReport>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ViewImperialChampionSeat {
    pub status: String, // "vacant" | "awakening" | "appointed" | "monarch_self" | "fallen"
    pub champion_id: String,
    pub champion_name: String,
    pub title_zh: String,
    pub route_kind: String,
    pub is_monarch_self: bool,
    pub monarch_away_direct_rule_locked: bool,
    pub monarch_away_reason_zh: String,
    pub eligible: bool,
    pub gate_hint_zh: String,
    pub days_left: u32,
    pub xp_battles: u32,
    pub kills_total: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ViewCeremonialWingsSummary {
    pub sanctum_unlocked: bool,
    pub laureate_hall_unlocked: bool,
    pub ecclesiastical_seat: CeremonialSeatState,
    pub living_deity_proclaimed: bool,
    pub laureate_seats: BTreeMap<String, CeremonialSeatState>,
    pub champion_seat: ViewImperialChampionSeat,
    pub self_held_title_count: u32,
    pub last_self_crown_mode: String,
    pub cumulative_brain_drain_persons: i64,
    pub notable_pool: Vec<NotableCharacter>,
    pub sovereign_grand_title_zh: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ViewCouncilSummary {
    pub emergent_regime_zh: String,
    pub charter: CouncilCharter,
    pub presets: Vec<ViewCharterPreset>,
    pub total_channels: u8,
    pub credited_seats: Vec<usize>,
    pub free_contingency_index: Option<u8>,
    pub crown_channels_total: u8,
    pub minister_channels_total: u8,
    pub silicon_coprocessor_online: bool,
    pub puppet_monarch_active: bool,
    pub regent_house_name: Option<String>,
    pub turmoil_stage: String,
    pub turmoil_coup_count: u16,
    pub purged_houses_count: u16,
    pub strongman_consolidations: u16,
    pub active_tasks: Vec<ExecutionChannelTask>,
    pub standing_cases: Vec<StandingShortageCase>,
    pub contingency_rules: Vec<ContingencyRule>,
    pub committee_enacted_this_month: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ViewEquitySummary {
    pub total_books: usize,
    pub active_compact_claims: usize,
    pub total_compact_residual_bp: u64,
    pub max_preferred_pool_bp: u16,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ViewSociety {
    /// True when viewing as `Seat::Lord` with full social-academy & chamber controls.
    pub is_lord_view: bool,
    pub polity_id: String,
    /// Publicly visible across BOTH Lord & Corp headers (displays *The Great Dictator* full title!).
    pub sovereign_grand_title_zh: String,
    /// Emergent regime name derived purely from `CouncilCharter` + Living Deity + Silicon Coprocessor.
    pub emergent_regime_zh: String,
    pub living_deity_proclaimed: bool,
    pub has_parliament: bool,
    pub capital_monopoly_sectors: Vec<FirmSector>,
    pub active_compact_summary_zh: String,

    // --- Lord-Only Actionable State (empty / default for Corp seat) ---
    pub council: Option<ViewCouncilSummary>,
    pub wings: Option<ViewCeremonialWingsSummary>,
    pub directive: Option<StrategicDirective>,
    pub practice_versions: BTreeMap<String, PracticeVersion>,
    pub steer_orders: BTreeMap<String, SteerOrder>,
    pub planets: Vec<ViewPlanetSocietyRow>,
    pub surveys: Vec<SurveyRecord>,
    pub active_pilots: Vec<ActivePilot>,
    pub pilot_reports: Vec<PilotReport>,
    pub active_compact: Option<CapitalCompactRecord>,
    pub equity_summary: ViewEquitySummary,
    pub ascension_routes: BTreeMap<String, AscensionRouteState>,
    pub ascension_targets: BTreeMap<String, [u64; 3]>,
    pub leading_route_zh: Option<String>,
    pub practice_catalog: Vec<ViewPracticeCatalogItem>,
    pub amendment_catalog: Vec<ViewAmendmentCatalogItem>,
    /// Observable-only Phase 1 Social Science & Institutional Engineering view (Lord-only, ZERO hidden truth!).
    pub engineering: Option<ViewSocietyEngineering>,
}

fn effect_chips(p: &serde_json::Value, goods: &[String]) -> Vec<String> {
    let mut chips = Vec::new();
    let hooks = &p["behavioral_hooks"];
    for (field, up, down) in [
        ("edu_demand_bp", "求学↑", "求学↓"),
        ("edu_openness_bp", "思想开放", "思想收紧"),
        ("unrest_tolerance_bp", "稳定↑", "稳定↓"),
        ("orthodoxy_convergence_bp", "正统收束", "正统松动"),
        ("savings_bp", "储蓄↑", "储蓄↓"),
        ("luxury_demand_bp", "奢需↑", "奢需↓"),
    ] {
        let n = hooks[field].as_i64().unwrap_or_default();
        if n != 0 { chips.push(if n > 0 { up } else { down }.to_owned()); }
    }
    for axis in p["ideology_axes"].as_array().into_iter().flatten() {
        let label = match axis.as_str().unwrap_or_default() {
            "empiricism" => "实证", "technocracy" => "技术治国", "martial" => "尚武",
            "pluralism" => "多元", "enlightenment" => "启蒙", "faith" => "信仰",
            "silicon" => "硅基", "noosphere" => "灵觉", "bio" => "生物",
            "hierarchy" => "尊卑", "commune" => "公社", "ascetic" => "苦修",
            "mercantile" => "重商", _ => continue,
        };
        chips.push(label.to_owned());
    }
    for good in goods {
        let cost = match good.as_str() {
            "food" => "耗粮食", "energy" => "耗能源", "cultural_media" => "耗典籍",
            "armaments" => "耗武备", "machinery" => "耗机械", "consumer_goods" => "耗民品",
            "rare_gas" => "耗稀气", "superconductors" => "耗超导", "luxury_goods" => "耗奢品",
            _ => "耗物资",
        };
        chips.push(cost.to_owned());
    }
    let payer = match p["payer"].as_str().unwrap_or_default() {
        "crown_treasury" => "国库出资", "households" => "住户出资",
        "worker_wage_loss" => "劳工减薪", "private_capital" => "民资出资",
        "ecclesiastical_tithe" => "教会出资", "civic_assemblies" => "议会出资",
        "local_garrison_armaments" => "驻军出资", "local_firms_taxed" => "地方商税",
        "state_and_firms" => "官商共担", "households_and_state" => "官民共担",
        "noble_and_rich_households" => "权贵出资", "capital_syndicate" => "财团出资",
        "patronage_and_media" => "赞助出资", "households_and_firms" | "firms_and_workers" => "劳资共担",
        _ => return chips,
    };
    chips.push(payer.to_owned());
    chips
}

fn amendment_summary(a: &serde_json::Value) -> String {
    let mut notes = Vec::new();
    for field in ["payer_override", "eligibility_override"] {
        let label = match a[field].as_str().unwrap_or_default() {
            "employer_stipend" => "雇主补薪", "crown_treasury" => "国库出资",
            "guild_dues" => "行会出资", "employed_workers" => "在职劳工",
            "capital_only" => "仅限首都", "non_fief_or_burgher" => "封地仅市民",
            "literate_and_above" => "限识字者", "urban_artisans" => "限城镇工匠",
            _ => continue,
        };
        notes.push(label.to_owned());
    }
    for (field, label) in [("media_mult_bp", "典籍"), ("capacity_mult_bp", "容量")] {
        if let Some(n) = a[field].as_i64().filter(|n| *n != 10000) {
            notes.push(format!("{label}×{}%", n / 100));
        }
    }
    if let Some(n) = a["wage_loss_bp"].as_i64() {
        notes.push(if n == 0 { "免减薪".to_owned() } else { format!("减薪{}%", n / 100) });
    }
    notes.join(" · ")
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewCharterPreset {
    pub charter: CouncilCharter,
    pub channels: u8,
    pub active: bool,
}

fn charter_presets(world: &WorldV2, polity_id: &str, current: &CouncilCharter, rules: CouncilChannelRules)
    -> Vec<ViewCharterPreset> {
    use super::state::{domain_bits as bits, AuthorityActor, ChamberFranchise, ChamberSpec,
        ExecutiveSource, MinisterSeat, MinisterSource, SpeakerRole};
    let crown = CouncilCharter::feudal_autocracy_default();
    let mut noble = crown.clone();
    noble.executive_source = ExecutiveSource::Cabinet;
    let mut houses = world.governance.houses.values().filter(|h| h.polity_id == polity_id);
    for (key, title, mask) in [
        ("chancellor", "帝国宰相", bits::LOCAL_CIVIC | bits::FEUDAL_FIEFS),
        ("treasurer", "财政大臣", bits::TAX_BUDGET),
        ("marshal", "兵部元帅", bits::WAR_PEACE | bits::SHIPYARD_REGULATION),
    ] {
        let house = houses.next();
        noble.minister_seats.push(MinisterSeat {
            seat_id: key.into(), title_zh: title.into(), domain_mask: mask,
            source: MinisterSource::Hereditary, has_discretion: true,
            holder_id: house.map(|h| format!("noble_house:{}", h.id)),
            holder_name_zh: house.map(|h| format!("{}·{}", h.name, h.head_name)),
        });
    }
    for rule in &mut noble.authority_rules {
        if rule.domain_bit != bits::CHARTER_AMEND {
            rule.propose = AuthorityActor::Cabinet;
            rule.execute = AuthorityActor::Cabinet;
            rule.veto = AuthorityActor::Crown;
            rule.veto_timeout_months = 1;
        }
    }
    let republic = CouncilCharter::parliamentary_republic_default();
    let mut dual = republic.clone();
    dual.executive_source = ExecutiveSource::Cabinet;
    dual.speaker_role = SpeakerRole::Procedural;
    dual.open_procurement_mandate = false;
    dual.chambers[1] = ChamberSpec {
        chamber_id: "upper_nobles".into(), name_zh: "贵族上院".into(),
        franchise: ChamberFranchise::NobleHouses, domain_mask: bits::ALL_DOMAINS,
    };
    for rule in &mut dual.authority_rules { rule.veto = AuthorityActor::Crown; }
    [crown, noble, dual, republic].into_iter().map(|charter| {
        // Appointments and revision do not change a constitution's structure.
        let mut actual = current.clone();
        actual.revision = charter.revision;
        for (a, b) in actual.minister_seats.iter_mut().zip(&charter.minister_seats) {
            a.holder_id.clone_from(&b.holder_id);
            a.holder_name_zh.clone_from(&b.holder_name_zh);
        }
        ViewCharterPreset {
            active: actual == charter,
            channels: rules.crown + super::council::minister_channels(&charter, rules, |_| {}),
            charter,
        }
    }).collect()
}

pub fn project_society_view(world: &WorldV2, seat: &Seat) -> ViewSociety {
    let (is_lord, polity_id) = match seat {
        Seat::Lord { polity_id } => (true, polity_id.clone()),
        Seat::Corp { corp_id } => {
            let pid = world
                .corps
                .get(corp_id)
                .map(|c| c.host_polity_id.clone())
                .unwrap_or_else(|| world.player_polity_id.clone());
            (false, pid)
        }
        Seat::System => (false, world.player_polity_id.clone()),
    };

    let base_title = world
        .polities
        .get(&polity_id)
        .map(|p| format!("{}至高领主", p.name))
        .unwrap_or_else(|| "帝国至高领主".into());

    let Some(ps) = world.society.polities.get(&polity_id) else {
        return ViewSociety {
            is_lord_view: is_lord,
            polity_id,
            sovereign_grand_title_zh: base_title,
            emergent_regime_zh: "星际封建君主专制".into(),
            ..Default::default()
        };
    };

    let reg_st = world.governance.regime_book.polities.get(&polity_id);
    let puppet_active = reg_st.is_some_and(|r| r.puppet_monarch_active);
    let regent_house_name = reg_st.and_then(|r| r.regent_house_name.clone());
    let turmoil_stage = reg_st
        .map(|r| {
            if r.turmoil_stage.is_empty() {
                "stable".to_string()
            } else {
                r.turmoil_stage.clone()
            }
        })
        .unwrap_or_else(|| "stable".to_string());
    let turmoil_coup_count = reg_st.map(|r| r.turmoil_coup_count).unwrap_or(0);
    let purged_houses_count = reg_st.map(|r| r.purged_houses_count).unwrap_or(0);
    let strongman_consolidations = reg_st.map(|r| r.strongman_consolidations).unwrap_or(0);

    let emergent_regime_zh = if puppet_active {
        if turmoil_stage == "regent_terror" {
            "权臣恐怖摄政制".to_string()
        } else {
            "权臣傀儡摄政制".to_string()
        }
    } else {
        ps.charter.emergent_title_zh(
            ps.wings.living_deity_proclaimed,
            ps.runtime.silicon_coprocessor_online,
        )
    };
    let sovereign_grand_title_zh = ps.wings.sovereign_grand_title_zh(&base_title);

    let (capital_monopoly_sectors, active_compact_summary_zh) = match &ps.active_compact {
        Some(c) if c.active => (
            c.monopoly_sectors.clone(),
            format!(
                "首都特许契约生效中（{} 个专营行业，{} 封地签约，分红上限 {}%）",
                c.monopoly_sectors.len(),
                c.signatory_planets.len(),
                c.preferred_pool_cap_bp / 100
            ),
        ),
        _ => (Vec::new(), "当前无首都特许契约".into()),
    };

    // Corp seat receives strictly public sovereign identity & market-visible regime/compact header.
    if !is_lord {
        let mut public_ascension = BTreeMap::new();
        for (k, v) in &ps.ascension_routes {
            if v.eligible || v.crisis_stage != AscensionCrisisStage::Dormant {
                public_ascension.insert(k.clone(), v.clone());
            }
        }
        return ViewSociety {
            is_lord_view: false,
            polity_id,
            sovereign_grand_title_zh,
            emergent_regime_zh,
            living_deity_proclaimed: ps.wings.living_deity_proclaimed,
            has_parliament: !ps.charter.chambers.is_empty(),
            capital_monopoly_sectors,
            active_compact_summary_zh,
            ascension_routes: public_ascension,
            ..Default::default()
        };
    }

    let cap_id = world
        .polities
        .get(&polity_id)
        .map(|p| p.capital_planet_id.clone())
        .unwrap_or_default();

    let mut planets = Vec::new();
    for pl in world.galaxy.planets.values() {
        if pl.stage == ColonizationStage::Operational
            && pl.owner_polity.as_deref() == Some(polity_id.as_str())
        {
            let strata = world
                .society
                .strata
                .planet_civilians
                .get(&pl.id)
                .copied()
                .unwrap_or_default();
            let adoptions = ps
                .planet_adoptions
                .get(&pl.id)
                .cloned()
                .unwrap_or_default();
            let telemetry = ps.runtime.telemetry_by_planet.get(&pl.id).cloned();
            let cultural_media_share_bp = ps
                .planet_media_share_bp
                .get(&pl.id)
                .copied()
                .unwrap_or(0);
            planets.push(ViewPlanetSocietyRow {
                planet_id: pl.id.clone(),
                planet_name: pl.name.clone(),
                is_capital: pl.id == cap_id,
                strata,
                cultural_media_share_bp,
                adoptions,
                telemetry,
            });
        }
    }

    let mut laureate_seats = BTreeMap::new();
    for arch in NotableArchetype::LAUREATES {
        let key = match arch {
            NotableArchetype::GrandPhilosopher => "grand_philosopher",
            NotableArchetype::LaureateOfLetters => "laureate_of_letters",
            NotableArchetype::ChiefSavant => "chief_savant",
            NotableArchetype::MasterArtisan => "master_artisan",
            NotableArchetype::EcclesiasticalHead => "ecclesiastical_head",
        };
        laureate_seats.insert(
            key.to_string(),
            ps.wings
                .laureate_seats
                .get(&arch)
                .cloned()
                .unwrap_or_default(),
        );
    }

    let (vg_active_route, vg_gates) = crate::v2::vanguard::evaluate_vanguard_route_gates(world, &polity_id);
    let vg_active_gate = vg_gates
        .iter()
        .find(|g| g.route_key == vg_active_route.as_str())
        .cloned()
        .unwrap_or_default();
    let vg_monarch_lock = crate::v2::vanguard::is_monarch_away_direct_rule_locked(world, &polity_id);
    let champion_seat = {
        let vs_opt = world.governance.vanguard.polities.get(&polity_id);
        if let Some(apex) = vs_opt.and_then(|v| v.apex.as_ref()).filter(|a| {
            !matches!(a.location, crate::v2::vanguard::VanguardLocation::HallOfHeroes { .. })
        }) {
            let is_fallen = matches!(apex.location, crate::v2::vanguard::VanguardLocation::Fallen { .. });
            ViewImperialChampionSeat {
                status: if is_fallen {
                    "fallen"
                } else if apex.is_monarch_self {
                    "monarch_self"
                } else {
                    "appointed"
                }
                .to_string(),
                champion_id: apex.id.clone(),
                champion_name: apex.name.clone(),
                title_zh: apex.title_zh.clone(),
                route_kind: apex.route_kind.as_str().to_string(),
                is_monarch_self: apex.is_monarch_self,
                monarch_away_direct_rule_locked: vg_monarch_lock.is_some(),
                monarch_away_reason_zh: vg_monarch_lock.clone().unwrap_or_default(),
                eligible: vg_active_gate.apex_unlocked,
                gate_hint_zh: vg_active_gate.apex_gate_hint_zh.clone(),
                days_left: 0,
                xp_battles: apex.xp_battles,
                kills_total: apex.kills_total,
            }
        } else if let Some(job) = vs_opt.and_then(|v| v.recruit_queue.iter().find(|j| j.is_apex)) {
            ViewImperialChampionSeat {
                status: "awakening".to_string(),
                champion_id: job.job_id.clone(),
                champion_name: job.custom_name.clone(),
                title_zh: job.route_kind.apex_title_zh().to_string(),
                route_kind: job.route_kind.as_str().to_string(),
                is_monarch_self: job.is_monarch_self,
                monarch_away_direct_rule_locked: false,
                monarch_away_reason_zh: String::new(),
                eligible: vg_active_gate.apex_unlocked,
                gate_hint_zh: vg_active_gate.apex_gate_hint_zh.clone(),
                days_left: job.days_left,
                xp_battles: 0,
                kills_total: 0,
            }
        } else {
            ViewImperialChampionSeat {
                status: "vacant".to_string(),
                champion_id: String::new(),
                champion_name: String::new(),
                title_zh: vg_active_route.apex_title_zh().to_string(),
                route_kind: vg_active_route.as_str().to_string(),
                is_monarch_self: false,
                monarch_away_direct_rule_locked: false,
                monarch_away_reason_zh: String::new(),
                eligible: vg_active_gate.apex_unlocked,
                gate_hint_zh: vg_active_gate.apex_gate_hint_zh.clone(),
                days_left: 0,
                xp_battles: 0,
                kills_total: 0,
            }
        }
    };

    let wings = ViewCeremonialWingsSummary {
        sanctum_unlocked: ps.wings.sanctum_unlocked,
        laureate_hall_unlocked: ps.wings.laureate_hall_unlocked,
        ecclesiastical_seat: ps.wings.ecclesiastical_seat.clone(),
        living_deity_proclaimed: ps.wings.living_deity_proclaimed,
        laureate_seats,
        champion_seat,
        self_held_title_count: ps.wings.self_held_title_count(),
        last_self_crown_mode: ps.wings.last_self_crown_mode.clone(),
        cumulative_brain_drain_persons: ps.wings.cumulative_brain_drain_persons,
        notable_pool: ps.wings.notable_pool.clone(),
        sovereign_grand_title_zh: sovereign_grand_title_zh.clone(),
    };

    let rules = super::council::channel_rules(world, &polity_id);
    let mut credited_seats = Vec::new();
    super::council::minister_channels(&ps.charter, rules, |i| credited_seats.push(i));
    let max_rules = world.try_luts()
        .and_then(|l| l.rule_at("/society_daily/max_standing_contingency_rules"))
        .and_then(serde_json::Value::as_u64).unwrap_or(3) as u8;
    let council = ViewCouncilSummary {
        presets: charter_presets(world, &polity_id, &ps.charter, rules),
        total_channels: ps.runtime.crown_channels_total.saturating_add(ps.runtime.minister_channels_total),
        credited_seats,
        free_contingency_index: (0..max_rules).find(|i| !ps.runtime.contingency_rules.iter()
            .any(|rule| rule.enabled && rule.rule_index == *i)),
        emergent_regime_zh: emergent_regime_zh.clone(),
        charter: ps.charter.clone(),
        crown_channels_total: ps.runtime.crown_channels_total,
        minister_channels_total: ps.runtime.minister_channels_total,
        silicon_coprocessor_online: ps.runtime.silicon_coprocessor_online,
        puppet_monarch_active: puppet_active,
        regent_house_name,
        turmoil_stage,
        turmoil_coup_count,
        purged_houses_count,
        strongman_consolidations,
        active_tasks: ps.runtime.active_tasks.clone(),
        standing_cases: ps.runtime.standing_cases.clone(),
        contingency_rules: ps.runtime.contingency_rules.clone(),
        committee_enacted_this_month: ps.runtime.committee_enacted_this_month.clone(),
    };

    let own_planets: std::collections::BTreeSet<&str> =
        planets.iter().map(|p| p.planet_id.as_str()).collect();
    let mut total_books = 0usize;
    let mut active_compact_claims = 0usize;
    let mut total_compact_residual_bp = 0u64;
    for book in world.society.equity_books.values() {
        if own_planets.contains(book.planet_id.as_str()) {
            total_books += 1;
            for claim in &book.compact_claims {
                if !claim.forfeited {
                    active_compact_claims += 1;
                    total_compact_residual_bp += u64::from(claim.residual_bp);
                }
            }
        }
    }
    let equity_summary = ViewEquitySummary {
        total_books,
        active_compact_claims,
        total_compact_residual_bp,
        max_preferred_pool_bp: crate::v2::society::equity_registry::max_preferred_pool_bp(world),
    };

    let mut practice_catalog = Vec::new();
    if let Some(obj) = world
        .data()
        .section("/society/practices_and_strata/practices")
        .and_then(serde_json::Value::as_object)
    {
        for (id, p) in obj {
            let demand_goods = p["demand_goods"].as_array().into_iter().flatten()
                .filter_map(|row| row[0].as_str().map(str::to_owned)).collect::<Vec<_>>();
            practice_catalog.push(ViewPracticeCatalogItem {
                ascension_tags: p["ascension_tags"].as_array().into_iter().flatten()
                    .filter_map(|v| v.as_str().map(str::to_owned)).collect(),
                effect_chips_zh: effect_chips(p, &demand_goods),
                demand_goods,
                id: p["id"].as_str().unwrap_or(id).to_string(),
                layer: p["layer"].as_str().unwrap_or_default().to_string(),
                label_zh: p["label_zh"].as_str().unwrap_or(id).to_string(),
                exclusive_group: p["exclusive_group"].as_str().unwrap_or_default().to_string(),
                eligibility: p["eligibility"].as_str().unwrap_or_default().to_string(),
                payer: p["payer"].as_str().unwrap_or_default().to_string(),
            });
        }
    }
    let mut amendment_catalog = Vec::new();
    if let Some(obj) = world
        .data()
        .section("/society/practices_and_strata/amendment_catalog")
        .and_then(serde_json::Value::as_object)
    {
        for (id, a) in obj {
            amendment_catalog.push(ViewAmendmentCatalogItem {
                summary_zh: amendment_summary(a),
                id: id.clone(),
                label_zh: a["label_zh"].as_str().unwrap_or(id).to_string(),
                payer_override: a["payer_override"].as_str().unwrap_or_default().to_string(),
                eligibility_override: a["eligibility_override"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            });
        }
    }

    let mut ascension_routes = ps.ascension_routes.clone();
    let mut ascension_targets = BTreeMap::new();
    if let Some(routes) = world.data().section("/society/compact_and_ascension/ascension_routes")
        .and_then(serde_json::Value::as_object)
    {
        for (id, def) in routes {
            ascension_targets.insert(id.clone(), [
                def["min_tag_coverage_bp"].as_u64().unwrap_or(16000),
                def["min_material_intensity_bp"].as_u64().unwrap_or(4000),
                def["sustained_months_required"].as_u64().unwrap_or(12),
            ]);
            ascension_routes.entry(id.clone()).or_insert_with(|| AscensionRouteState {
                route_id: id.clone(),
                label_zh: def["label_zh"].as_str().unwrap_or("未知星途").to_owned(),
                blockers_zh: vec!["等待首次月报".into()],
                ..Default::default()
            });
        }
    }
    let leading_route_zh = ascension_routes.values()
        .filter(|r| r.tag_coverage_bp > 0)
        .max_by_key(|r| (r.tag_coverage_bp, r.material_coverage_bp, r.sustained_months))
        .map(|r| r.label_zh.clone());

    let engineering = Some(build_society_engineering_view(world, &polity_id, ps, &planets));

    ViewSociety {
        is_lord_view: true,
        polity_id,
        sovereign_grand_title_zh,
        emergent_regime_zh,
        living_deity_proclaimed: ps.wings.living_deity_proclaimed,
        has_parliament: !ps.charter.chambers.is_empty(),
        capital_monopoly_sectors,
        active_compact_summary_zh,
        council: Some(council),
        wings: Some(wings),
        directive: Some(ps.directive.clone()),
        practice_versions: ps.practice_versions.clone(),
        steer_orders: ps.steer_orders.clone(),
        planets,
        surveys: ps.surveys.clone(),
        active_pilots: ps.active_pilots.clone(),
        pilot_reports: ps.pilot_reports.clone(),
        active_compact: ps.active_compact.clone(),
        equity_summary,
        ascension_routes,
        ascension_targets,
        leading_route_zh,
        practice_catalog,
        amendment_catalog,
        engineering,
    }
}

/// Strictly observable-only engineering view projection (NEVER reads `world.society.hidden_truth`!).
fn build_society_engineering_view(
    world: &WorldV2,
    polity_id: &str,
    ps: &crate::v2::society::state::PolitySocietyState,
    planets: &[ViewPlanetSocietyRow],
) -> ViewSocietyEngineering {
    let data = world.data_arc();
    let bparams = BakedBehaviorParams::from_world(world);
    let cparams = BakedCohortParams::from_world(world);
    let cur_month = world.clock.month_index();
    let book = world.society.epistemic_books.get(polity_id);

    // 1. Observable-Only Behavior Radar (ONLY empirically tested conditional predictions; untested -> Fog Zone!)
    let radar_defs = [
        ("novelty_openness", "探索开放响应", "research_talent_pipeline::school_d_autonomy", 7_000u16),
        ("status_sensitivity", "荣誉声望拉动", "research_talent_pipeline::school_b_honor", 6_000u16),
        ("merit_mobility", "盲审选拔转化", "research_talent_pipeline::school_c_open_screen", 6_500u16),
        ("material_elasticity", "薪酬激励弹性", "research_talent_pipeline::school_a_salary", 5_500u16),
        ("consortium_trust", "跨星联合持股信任", "noble_ore_supply_compact::ore_b_joint_equity", 6_000u16),
        ("honor_loyalty", "贵族荣誉履约度", "noble_ore_supply_compact::ore_a_honor", 5_500u16),
    ];
    let mut observable_behavior_radar = Vec::with_capacity(radar_defs.len());
    for (axis_id, label_zh, model_key, def_ideal) in radar_defs {
        let ideal_bp = ps.cultural_vision_bp.get(axis_id).copied().unwrap_or(def_ideal);
        if let Some(est) = book.and_then(|b| b.conditional_models.get(model_key)) {
            let eff_unc = effective_uncertainty_bp(est, cur_month, &bparams);
            let stale = cur_month.saturating_sub(est.last_observed_month) > bparams.era_staleness_start_months;
            let mapped_bp = (5_000 + est.predicted_bp).clamp(500, 9_500) as u16;
            let cond_zh = format!(
                "{} · {} · {}",
                if est.condition.food_ample { "粮草充裕期" } else { "粮草紧缺期" },
                match est.condition.literacy_tier { 0 => "低识字期", 1 => "中识字期", _ => "高识字期" },
                if est.condition.at_war { "战时" } else { "和平期" },
            );
            observable_behavior_radar.push(ViewBehaviorRadarAxis {
                axis_id: axis_id.to_string(),
                label_zh: label_zh.to_string(),
                ideal_bp,
                measured_bp: Some(mapped_bp),
                uncertainty_bp: eff_unc,
                tested: true,
                stale,
                condition_summary_zh: cond_zh,
            });
        } else {
            observable_behavior_radar.push(ViewBehaviorRadarAxis {
                axis_id: axis_id.to_string(),
                label_zh: label_zh.to_string(),
                ideal_bp,
                measured_bp: None,
                uncertainty_bp: 5_000,
                tested: false,
                stale: false,
                condition_summary_zh: "尚未开展实证对照（未知迷雾）".to_string(),
            });
        }
    }

    // 2. Top 2-3 Observable Systemic Gaps with 1-Click Research Topics
    let mut top_systemic_gaps = Vec::new();
    let rt_tel = &ps.research_talent_telemetry;
    if rt_tel.active_version_id.is_none() {
        top_systemic_gaps.push(ViewSystemicGapCard {
            gap_id: "research_pipeline_unstructured".into(),
            title_zh: "科研人才选拔尚未制度化".into(),
            detail_zh: "尚未建立可验证的科研选拔与创新制度，建议先在社会科研院开展多学派对照实验。".into(),
            severity: "high".into(),
            recommended_topic_id: "research_talent_pipeline".into(),
            recommended_domain: "research_and_talent".into(),
        });
    } else if let Some(ref fail) = rt_tel.active_failure_zh {
        top_systemic_gaps.push(ViewSystemicGapCard {
            gap_id: rt_tel.active_failure_mode_id.clone().unwrap_or_else(|| "research_failure".into()),
            title_zh: "科研体系暴露运行失灵".into(),
            detail_zh: fail.clone(),
            severity: "high".into(),
            recommended_topic_id: "research_talent_pipeline".into(),
            recommended_domain: "research_and_talent".into(),
        });
    }
    let has_resource_consortium = ps
        .enacted_by_domain
        .contains_key(&crate::v2::society::institutions::InstitutionDomain::ResourceConsortium);
    if planets.len() > 1 && ps.active_compact.is_none() && !has_resource_consortium {
        top_systemic_gaps.push(ViewSystemicGapCard {
            gap_id: "periphery_ore_coordination".into(),
            title_zh: "外围封地资源协作薄弱".into(),
            detail_zh: "外围行星与首都高精产业缺乏长期共赢契约，可研究跨星联合持股或荣誉激励方案。".into(),
            severity: "medium".into(),
            recommended_topic_id: "noble_ore_supply_compact".into(),
            recommended_domain: "resource_consortium".into(),
        });
    }
    if top_systemic_gaps.len() < 2 {
        let total_disc_b: i64 = ps.research_plan.discipline_budgets_cr.values().copied().sum();
        let all_methods_unlocked = ps.research_plan.unlocked_methods.len() >= 8;
        if total_disc_b == 0 && !all_methods_unlocked {
            top_systemic_gaps.push(ViewSystemicGapCard {
                gap_id: "disciplines_unfunded".into(),
                title_zh: "社会科学五大学科尚未拨款".into(),
                detail_zh: "持续投入心理、社会、经济、教育与政治学经费，可发明盲审、独立审计与同行自治等关键方法。".into(),
                severity: "medium".into(),
                recommended_topic_id: "research_talent_pipeline".into(),
                recommended_domain: "research_and_talent".into(),
            });
        }
    }

    // 3. Five-Age-Band × Five-Occupation Intergenerational Flow from `PlanetCohortLedger`
    let band_meta = [
        (AgeBand::Child, "child", "幼年 (0–11岁)"),
        (AgeBand::Youth, "youth", "少年 (12–19岁)"),
        (AgeBand::YoungAdult, "young_adult", "青年 (20–34岁)"),
        (AgeBand::MidAdult, "mid_adult", "中年 (35–54岁)"),
        (AgeBand::Elder, "elder", "老年 (55岁+)"),
    ];
    let mut occ_by_band = [[0i64; 5]; 5];
    for prow in planets {
        if let Some(led) = world.society.planet_cohorts.get(&prow.planet_id) {
            for (k, &v) in &led.partitions {
                let bi = k.age.idx();
                let oi = k.occupation as usize;
                if bi < 5 && oi < 5 {
                    occ_by_band[bi][oi] += v;
                }
            }
        }
    }
    let mut age_career_flow = Vec::with_capacity(5);
    for (band, bid, lbl) in band_meta {
        let bi = band.idx();
        let row = occ_by_band[bi];
        let tot: i64 = row.iter().sum();
        age_career_flow.push(ViewAgeBandFlowRow {
            band_id: bid.to_string(),
            label_zh: lbl.to_string(),
            plasticity_pct: (cparams.plasticity_bp[bi] / 100).clamp(0, 100) as u16,
            total_persons: tot,
            general_civilian: row[OccupationKind::GeneralCivilian as usize],
            academy_research: row[OccupationKind::AcademyResearch as usize],
            domestic_industry: row[OccupationKind::DomesticIndustry as usize],
            bureaucracy: row[OccupationKind::Bureaucracy as usize],
            military_reserve: row[OccupationKind::MilitaryReserve as usize],
        });
    }

    // 4. Five Social Science Disciplines & MethodSpec Catalog
    let mut disciplines = Vec::with_capacity(5);
    for d in SocialDiscipline::ALL {
        let sec = data.section(&format!("/society/institutional_engineering/disciplines/{}", d.key()));
        disciplines.push(ViewDisciplineRow {
            id: d.key().to_string(),
            label_zh: sec.and_then(|s| s.get("label_zh")).and_then(serde_json::Value::as_str).unwrap_or(d.label_zh()).to_string(),
            focus_zh: sec.and_then(|s| s.get("focus_zh")).and_then(serde_json::Value::as_str).unwrap_or("").to_string(),
            monthly_budget_cr: ps.research_plan.discipline_budgets_cr.get(&d).copied().unwrap_or(0),
            max_monthly_budget_cr: sec.and_then(|s| s.get("max_monthly_budget_cr")).and_then(serde_json::Value::as_i64).unwrap_or(200),
            xp: ps.research_plan.discipline_xp.get(&d).copied().unwrap_or(0),
        });
    }

    let mut methods_catalog = Vec::new();
    if let Some(m_obj) = data.section("/society/institutional_engineering/methods").and_then(serde_json::Value::as_object) {
        for (mid, mv) in m_obj {
            let discs: Vec<SocialDiscipline> = mv.get("disciplines")
                .and_then(serde_json::Value::as_array)
                .map(|a| a.iter().filter_map(|x| x.as_str().and_then(SocialDiscipline::parse)).collect())
                .unwrap_or_default();
            let cur_xp: i64 = discs.iter().map(|d| ps.research_plan.discipline_xp.get(d).copied().unwrap_or(0)).sum();
            let quality_bp = ps.research_plan.unlocked_methods.get(mid).copied().unwrap_or(0);
            methods_catalog.push(ViewMethodCatalogRow {
                id: mid.clone(),
                label_zh: mv.get("label_zh").and_then(serde_json::Value::as_str).unwrap_or(mid).to_string(),
                short_zh: mv.get("short_zh").and_then(serde_json::Value::as_str).unwrap_or(mid).to_string(),
                disciplines_zh: discs.iter().map(|d| d.label_zh().to_string()).collect(),
                unlock_xp: mv.get("unlock_xp").and_then(serde_json::Value::as_i64).unwrap_or(100),
                current_xp: cur_xp,
                unlocked: ps.research_plan.unlocked_methods.contains_key(mid),
                quality_bp,
                monthly_upkeep_cr: mv.get("monthly_upkeep_cr").and_then(serde_json::Value::as_i64).unwrap_or(6),
                effect_zh: mv.get("effect_zh").and_then(serde_json::Value::as_str).unwrap_or("").to_string(),
                is_active_focus: ps.research_plan.active_method_id.as_deref() == Some(mid.as_str()),
            });
        }
    }

    // 5. Study Topics Catalog
    let mut study_topics = Vec::new();
    if let Some(t_obj) = data.section("/society/institutional_engineering/study_topics").and_then(serde_json::Value::as_object) {
        for (tid, tv) in t_obj {
            let schools = tv.get("schools").and_then(serde_json::Value::as_array).map(|arr| {
                arr.iter().map(|sv| {
                    let rec_axes = sv.get("recommended_axes").and_then(serde_json::Value::as_object)
                        .map(|o| o.iter().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string()))).collect())
                        .unwrap_or_default();
                    let rec_methods = sv.get("recommended_methods").and_then(serde_json::Value::as_array)
                        .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
                        .unwrap_or_default();
                    ViewStudySchoolRow {
                        school_id: sv.get("school_id").and_then(serde_json::Value::as_str).unwrap_or("").to_string(),
                        label_zh: sv.get("label_zh").and_then(serde_json::Value::as_str).unwrap_or("").to_string(),
                        hypothesis_zh: sv.get("hypothesis_zh").and_then(serde_json::Value::as_str).unwrap_or("").to_string(),
                        cost_tier_zh: sv.get("cost_tier_zh").and_then(serde_json::Value::as_str).unwrap_or("中").to_string(),
                        recommended_axes: rec_axes,
                        recommended_methods: rec_methods,
                    }
                }).collect()
            }).unwrap_or_default();
            study_topics.push(ViewStudyTopicRow {
                topic_id: tid.clone(),
                label_zh: tv.get("label_zh").and_then(serde_json::Value::as_str).unwrap_or(tid).to_string(),
                domain: tv.get("domain").and_then(serde_json::Value::as_str).unwrap_or("research_and_talent").to_string(),
                estimand_kind: tv.get("estimand_kind").and_then(serde_json::Value::as_str).unwrap_or("within_planet_stratified").to_string(),
                default_months: tv.get("default_months").and_then(serde_json::Value::as_u64).unwrap_or(24) as u8,
                min_budget_cr: tv.get("min_budget_cr").and_then(serde_json::Value::as_i64).unwrap_or(60),
                default_budget_cr: tv.get("default_budget_cr").and_then(serde_json::Value::as_i64).unwrap_or(160),
                quantity_label_zh: tv.get("quantity_label_zh").and_then(serde_json::Value::as_str).unwrap_or("规模增长").to_string(),
                quality_label_zh: tv.get("quality_label_zh").and_then(serde_json::Value::as_str).unwrap_or("有效质量增长").to_string(),
                schools,
            });
        }
    }

    // 6. Nine-Axis Catalog & Five-Domain Flow Graph Catalog (strictly compiled via `SeatObservation`!)
    let mut axes_catalog = Vec::new();
    let axis_order = [
        "talent_selection", "incentives", "org_structure", "information_flow",
        "ownership", "distribution", "decision_making", "risk_bearing", "liability",
    ];
    if let Some(a_obj) = data.section("/society/institutional_engineering/axes_catalog").and_then(serde_json::Value::as_object) {
        for ak in axis_order {
            if let Some(av) = a_obj.get(ak) {
                let options = av.get("options").and_then(serde_json::Value::as_array).map(|arr| {
                    arr.iter().map(|o| ViewAxisOptionRow {
                        id: o.get("id").and_then(serde_json::Value::as_str).unwrap_or("").to_string(),
                        label_zh: o.get("label_zh").and_then(serde_json::Value::as_str).unwrap_or("").to_string(),
                        unbounded_exposure: o.get("unbounded_exposure").and_then(serde_json::Value::as_i64).unwrap_or(0) > 0,
                    }).collect()
                }).unwrap_or_default();
                axes_catalog.push(ViewAxisCatalogRow {
                    axis_id: ak.to_string(),
                    label_zh: av.get("label_zh").and_then(serde_json::Value::as_str).unwrap_or(ak).to_string(),
                    options,
                });
            }
        }
    }

    let obs = crate::v2::society::academy::build_seat_observation(world, polity_id);
    let mut domains_catalog = Vec::with_capacity(5);
    for dom in InstitutionDomain::ALL {
        let d_sec = data.section(&format!("/society/institutional_engineering/domains/{}", dom.key()));
        let default_axes = TypedInstitutionAxes9::default_for_domain(&data, dom);
        let active_rt_id = ps.enacted_by_domain.get(&dom).cloned();
        let (eval_axes, eval_dag, eval_exp) = active_rt_id
            .as_deref()
            .and_then(|rid| ps.institution_runtimes.get(rid))
            .and_then(|rt| ps.institution_blueprints.get(&rt.version_id).map(|bp| (bp.axes.clone(), bp.method_dag.clone(), ps.version_link_exposures.get(&bp.version_id))))
            .unwrap_or_else(|| (default_axes.clone(), MethodDag::default(), None));
        let compiled = compile_institution_from_obs(
            &data,
            world.try_luts(),
            &obs,
            dom,
            &eval_axes,
            &eval_dag,
            &ps.research_plan.unlocked_methods,
            eval_exp,
        )
        .unwrap_or_default();
        let primary_axes = d_sec
            .and_then(|s| s.get("primary_axes"))
            .and_then(serde_json::Value::as_array)
            .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
            .unwrap_or_default();
        domains_catalog.push(ViewDomainCatalogRow {
            domain: dom.key().to_string(),
            label_zh: d_sec.and_then(|s| s.get("label_zh")).and_then(serde_json::Value::as_str).unwrap_or(dom.label_zh()).to_string(),
            short_zh: d_sec.and_then(|s| s.get("short_zh")).and_then(serde_json::Value::as_str).unwrap_or(dom.label_zh()).to_string(),
            phase: d_sec.and_then(|s| s.get("phase")).and_then(serde_json::Value::as_u64).unwrap_or(1) as u8,
            summary_zh: d_sec.and_then(|s| s.get("summary_zh")).and_then(serde_json::Value::as_str).unwrap_or("").to_string(),
            primary_axes,
            default_axes,
            active_runtime_id: active_rt_id,
            series_reliability_bp: compiled.series_reliability_bp,
            bottleneck_reason_zh: compiled.bottleneck_reason_zh,
            flow_links: compiled.links,
        });
    }

    ViewSocietyEngineering {
        rules_rev: world.rules_cfg.lua_revision as u32,
        cultural_vision_bp: ps.cultural_vision_bp.clone(),
        observable_behavior_radar,
        top_systemic_gaps,
        age_career_flow,
        disciplines,
        active_method_focus: ps.research_plan.active_method_id.clone(),
        methods_catalog,
        study_topics,
        active_studies: ps.active_studies.clone(),
        completed_studies: ps.completed_studies.clone(),
        epistemic_archive: book.map(|b| b.observations.clone()).unwrap_or_default(),
        domains_catalog,
        axes_catalog,
        blueprints: ps.institution_blueprints.values().cloned().collect(),
        runtimes: ps.institution_runtimes.values().cloned().collect(),
        research_talent_telemetry: ps.research_talent_telemetry.clone(),
        resource_consortium_telemetry: ps.resource_consortium_telemetry.clone(),
        corporate_governance_telemetry: ps.corporate_governance_telemetry.clone(),
        military_organization_telemetry: ps.military_organization_telemetry.clone(),
        fiscal_administration_telemetry: ps.fiscal_administration_telemetry.clone(),
    }
}
