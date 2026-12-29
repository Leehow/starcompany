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

use crate::v2::society::state::{
    ActivePilot, AdoptionEntry, AscensionCrisisStage, AscensionRouteState, CapitalCompactRecord,
    CeremonialSeatState, ContingencyRule, CouncilCharter, ExecutionChannelTask, NotableArchetype,
    NotableCharacter, PilotReport, PlanetTelemetryReport, PracticeVersion, StandingShortageCase,
    SteerOrder, StrategicDirective, StratumVector, SurveyRecord,
};
use crate::v2::types::{ColonizationStage, FirmSector, PlanetId, Seat, WorldV2};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ViewPracticeCatalogItem {
    pub id: String,
    pub layer: String,
    pub label_zh: String,
    pub exclusive_group: String,
    pub eligibility: String,
    pub payer: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ViewAmendmentCatalogItem {
    pub id: String,
    pub label_zh: String,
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
pub struct ViewCeremonialWingsSummary {
    pub sanctum_unlocked: bool,
    pub laureate_hall_unlocked: bool,
    pub ecclesiastical_seat: CeremonialSeatState,
    pub living_deity_proclaimed: bool,
    pub laureate_seats: BTreeMap<String, CeremonialSeatState>,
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
    pub practice_catalog: Vec<ViewPracticeCatalogItem>,
    pub amendment_catalog: Vec<ViewAmendmentCatalogItem>,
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
                "首都特许契约生效中（{} 个专营行业，{} 封地签约，优先池上限 {} bp）",
                c.monopoly_sectors.len(),
                c.signatory_planets.len(),
                c.preferred_pool_cap_bp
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

    let wings = ViewCeremonialWingsSummary {
        sanctum_unlocked: ps.wings.sanctum_unlocked,
        laureate_hall_unlocked: ps.wings.laureate_hall_unlocked,
        ecclesiastical_seat: ps.wings.ecclesiastical_seat.clone(),
        living_deity_proclaimed: ps.wings.living_deity_proclaimed,
        laureate_seats,
        self_held_title_count: ps.wings.self_held_title_count(),
        last_self_crown_mode: ps.wings.last_self_crown_mode.clone(),
        cumulative_brain_drain_persons: ps.wings.cumulative_brain_drain_persons,
        notable_pool: ps.wings.notable_pool.clone(),
        sovereign_grand_title_zh: sovereign_grand_title_zh.clone(),
    };

    let council = ViewCouncilSummary {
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
            practice_catalog.push(ViewPracticeCatalogItem {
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
        ascension_routes: ps.ascension_routes.clone(),
        practice_catalog,
        amendment_catalog,
    }
}
