//! Hardcore Planetary Development ("种田"), Per-Planet Taxation, Brutal CK3 Domain Cap,
//! and Autonomous Noble House AI / Appointed Governor AI.
//!
//! Architecture & engineering invariants:
//! - Pure integer fixed-point math (`Milli(i64)` / `i64` / `i128` / `bp`), ZERO `f64`.
//! - Deterministic `BTreeMap` / `BTreeSet` iteration only (ZERO `HashMap`).
//! - Every construction payment & investment passes strictly through `world.ledger` (SFC I1–I4).
//! - Noble House AI, Governor AI, and human Lord share the EXACT SAME construction & taxation primitives,
//!   creating a clean symmetric substrate for future playable vassal/governor gameplay.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{Arc, Mutex, OnceLock};

use sc_v2_data::types::CompiledV2Data;

use crate::hooks::CoreError;
use crate::milli::Milli;
use crate::v2::policy_host::{eval_data_lua_policy, eval_world_lua_policy};
use crate::v2::types::{
    AccountId, ColonizationStage, DomesticFirm, EmpireWonderKind, FirmSector, HouseStance,
    ImperialBuildJob, ImperialProjectKind, PlanetBuildJob, PlanetBuildTarget, PlanetBuildingKind,
    PlanetDevFocus, PlanetDevelopment, PlanetDistrictKind, PlanetGovernance, PlanetNode,
    PollTaxTier, V2RulesConfig, WonderProgress, WorldV2, BASELINE_COLONY_POP,
};
use crate::v2::vic3_economy;

fn intern_static_str(s: &str) -> &'static str {
    match s {
        "" => "",
        "minerals" => "minerals",
        "energy" => "energy",
        "food" => "food",
        "rare_gas" => "rare_gas",
        "alloys" => "alloys",
        "armor_plate" => "armor_plate",
        "composites" => "composites",
        "superconductors" => "superconductors",
        "consumer_goods" => "consumer_goods",
        "luxury_goods" => "luxury_goods",
        "crystal" => "crystal",
        _ => {
            static INTERNED: OnceLock<Mutex<BTreeSet<&'static str>>> = OnceLock::new();
            let set = INTERNED.get_or_init(|| Mutex::new(BTreeSet::new()));
            let mut guard = set.lock().expect("intern_static_str mutex");
            if let Some(&existing) = guard.get(s) {
                existing
            } else {
                let leaked: &'static str = Box::leak(s.to_string().into_boxed_str());
                guard.insert(leaked);
                leaked
            }
        }
    }
}

fn parse_res_pairs_json(val: Option<&serde_json::Value>) -> Vec<(&'static str, i64)> {
    let Some(arr) = val.and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|pair| {
            let items = pair.as_array()?;
            if items.len() < 2 {
                return None;
            }
            let r = intern_static_str(items[0].as_str()?);
            let q = items[1].as_i64()?;
            Some((r, q))
        })
        .collect()
}

#[inline]
fn district_idx(kind: PlanetDistrictKind) -> usize {
    match kind {
        PlanetDistrictKind::City => 0,
        PlanetDistrictKind::Mining => 1,
        PlanetDistrictKind::Energy => 2,
        PlanetDistrictKind::Agri => 3,
    }
}

#[inline]
fn building_idx(kind: PlanetBuildingKind) -> usize {
    match kind {
        PlanetBuildingKind::AlloyFoundry => 0,
        PlanetBuildingKind::ConsumerPlant => 1,
        PlanetBuildingKind::LuxuryAtelier => 2,
        PlanetBuildingKind::HiTechFab => 3,
        PlanetBuildingKind::GasHarvester => 4,
        PlanetBuildingKind::AdminSpire => 5,
        PlanetBuildingKind::ResearchAcademy => 6,
        PlanetBuildingKind::PlanetaryFortress => 7,
    }
}

#[inline]
fn firm_sector_idx(sector: FirmSector) -> usize {
    match sector {
        FirmSector::Mining => 0,
        FirmSector::EnergyGrid => 1,
        FirmSector::AgriFood => 2,
        FirmSector::RareGas => 3,
        FirmSector::HeavyAlloy => 4,
        FirmSector::HiTech => 5,
        FirmSector::LightConsumer => 6,
        FirmSector::LuxuryAtelier => 7,
        FirmSector::MachineWorks => 8,
        FirmSector::OrdnanceWorks => 9,
        FirmSector::AiCompute => 10,
    }
}

#[inline]
fn civic_project_idx(kind: ImperialProjectKind) -> usize {
    match kind {
        ImperialProjectKind::OrbitalTradeHub => 0,
        ImperialProjectKind::PlanetaryLogisticsGrid => 1,
        ImperialProjectKind::AdminSpire => 2,
        ImperialProjectKind::ImperialAcademy => 3,
        ImperialProjectKind::PlanetaryFortress => 4,
        ImperialProjectKind::SubspaceRelay => 5,
    }
}

#[inline]
fn empire_wonder_idx(kind: EmpireWonderKind) -> usize {
    match kind {
        EmpireWonderKind::ImperialPalace => 0,
        EmpireWonderKind::GrandExchange => 1,
        EmpireWonderKind::AstralBeacon => 2,
        EmpireWonderKind::VictoryMonument => 3,
    }
}

struct PlanetaryCatalogCache {
    slot_rules: BTreeMap<String, i64>,
    districts: [DistrictSpec; 4],
    buildings: [BuildingSpec; 8],
    firm_sectors: [FirmSectorSpec; FirmSector::COUNT],
    civic_projects: [ImperialProjectSpec; 6],
    civic_level_cost_steps: [i64; 6],
    empire_wonders: [EmpireWonderSpec; 4],
}

impl PlanetaryCatalogCache {
    fn from_data(data: &CompiledV2Data) -> Self {
        let catalogs = data
            .merged_json_root
            .get("governance")
            .and_then(|v| v.get("planetary_catalogs"));

        let mut slot_rules = BTreeMap::new();
        if let Some(map) = catalogs
            .and_then(|c| c.get("slot_rules"))
            .and_then(|v| v.as_object())
        {
            for (k, v) in map {
                if let Some(n) = v.as_i64() {
                    slot_rules.insert(k.clone(), n);
                }
            }
        }

        let districts_obj = catalogs.and_then(|c| c.get("districts"));
        let parse_district = |kind: PlanetDistrictKind| -> DistrictSpec {
            let obj = districts_obj.and_then(|m| m.get(district_key(kind)));
            let i64_f = |k: &str, d: i64| -> i64 {
                obj.and_then(|o| o.get(k))
                    .and_then(|v| v.as_i64())
                    .unwrap_or(d)
            };
            let primary_output_res = obj
                .and_then(|o| o.get("primary_output_res"))
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .map(intern_static_str);
            DistrictSpec {
                kind,
                cost_trade: i64_f("cost_trade", 180),
                build_months: i64_f("build_months", 2).max(1) as u8,
                jobs_persons: i64_f("jobs_persons", 200),
                housing_persons: i64_f("housing_persons", 15_000_000),
                energy_upkeep: i64_f("energy_upkeep", 1),
                primary_output_res,
                primary_output_units: i64_f("primary_output_units", 0),
            }
        };
        let districts = [
            parse_district(PlanetDistrictKind::City),
            parse_district(PlanetDistrictKind::Mining),
            parse_district(PlanetDistrictKind::Energy),
            parse_district(PlanetDistrictKind::Agri),
        ];

        let buildings_obj = catalogs.and_then(|c| c.get("buildings"));
        let parse_building = |kind: PlanetBuildingKind| -> BuildingSpec {
            let obj = buildings_obj.and_then(|m| m.get(building_key(kind)));
            let i64_f = |k: &str, d: i64| -> i64 {
                obj.and_then(|o| o.get(k))
                    .and_then(|v| v.as_i64())
                    .unwrap_or(d)
            };
            BuildingSpec {
                kind,
                cost_trade: i64_f("cost_trade", 320),
                build_months: i64_f("build_months", 3).max(1) as u8,
                jobs_persons: i64_f("jobs_persons", 200),
                inputs: parse_res_pairs_json(obj.and_then(|o| o.get("inputs"))),
                outputs: parse_res_pairs_json(obj.and_then(|o| o.get("outputs"))),
            }
        };
        let buildings = [
            parse_building(PlanetBuildingKind::AlloyFoundry),
            parse_building(PlanetBuildingKind::ConsumerPlant),
            parse_building(PlanetBuildingKind::LuxuryAtelier),
            parse_building(PlanetBuildingKind::HiTechFab),
            parse_building(PlanetBuildingKind::GasHarvester),
            parse_building(PlanetBuildingKind::AdminSpire),
            parse_building(PlanetBuildingKind::ResearchAcademy),
            parse_building(PlanetBuildingKind::PlanetaryFortress),
        ];

        let firms_obj = catalogs.and_then(|c| c.get("firm_sectors"));
        let parse_firm = |sector: FirmSector| -> FirmSectorSpec {
            let obj = firms_obj.and_then(|m| m.get(firm_sector_key(sector)));
            let i64_f = |k: &str, d: i64| -> i64 {
                obj.and_then(|o| o.get(k))
                    .and_then(|v| v.as_i64())
                    .unwrap_or(d)
            };
            FirmSectorSpec {
                sector,
                jobs_per_level: i64_f("jobs_per_level", 180),
                wage_per_level: i64_f("wage_per_level", 18),
                expand_cost_credits: i64_f("expand_cost_credits", 240),
                inputs: parse_res_pairs_json(obj.and_then(|o| o.get("inputs"))),
                outputs: parse_res_pairs_json(obj.and_then(|o| o.get("outputs"))),
                expand_materials: parse_res_pairs_json(
                    obj.and_then(|o| o.get("expand_materials")),
                ),
            }
        };
        let firm_sectors = [
            parse_firm(FirmSector::Mining),
            parse_firm(FirmSector::EnergyGrid),
            parse_firm(FirmSector::AgriFood),
            parse_firm(FirmSector::RareGas),
            parse_firm(FirmSector::HeavyAlloy),
            parse_firm(FirmSector::HiTech),
            parse_firm(FirmSector::LightConsumer),
            parse_firm(FirmSector::LuxuryAtelier),
            parse_firm(FirmSector::MachineWorks),
            parse_firm(FirmSector::OrdnanceWorks),
            parse_firm(FirmSector::AiCompute),
        ];

        let civic_obj = catalogs.and_then(|c| c.get("civic_projects"));
        let parse_civic = |kind: ImperialProjectKind| -> (ImperialProjectSpec, i64) {
            let obj = civic_obj.and_then(|m| m.get(civic_project_key(kind)));
            let i64_f = |k: &str, d: i64| -> i64 {
                obj.and_then(|o| o.get(k))
                    .and_then(|v| v.as_i64())
                    .unwrap_or(d)
            };
            let summary = obj
                .and_then(|o| o.get("summary"))
                .and_then(|v| v.as_str())
                .map(intern_static_str)
                .unwrap_or("");
            let spec = ImperialProjectSpec {
                kind,
                cost_trade: i64_f("cost_trade", 320),
                build_months: i64_f("build_months", 2).max(1) as u8,
                max_level: i64_f("max_level", 3).max(1) as u8,
                summary,
                contractor_materials: parse_res_pairs_json(
                    obj.and_then(|o| o.get("contractor_materials")),
                ),
            };
            let step_bp = i64_f("level_cost_step_bp", 3_500);
            (spec, step_bp)
        };
        let (c0, s0) = parse_civic(ImperialProjectKind::OrbitalTradeHub);
        let (c1, s1) = parse_civic(ImperialProjectKind::PlanetaryLogisticsGrid);
        let (c2, s2) = parse_civic(ImperialProjectKind::AdminSpire);
        let (c3, s3) = parse_civic(ImperialProjectKind::ImperialAcademy);
        let (c4, s4) = parse_civic(ImperialProjectKind::PlanetaryFortress);
        let (c5, s5) = parse_civic(ImperialProjectKind::SubspaceRelay);
        let civic_projects = [c0, c1, c2, c3, c4, c5];
        let civic_level_cost_steps = [s0, s1, s2, s3, s4, s5];

        let wonders_obj = catalogs.and_then(|c| c.get("empire_wonders"));
        let parse_wonder = |kind: EmpireWonderKind| -> EmpireWonderSpec {
            let obj = wonders_obj.and_then(|m| m.get(empire_wonder_key(kind)));
            let i64_f = |k: &str, d: i64| -> i64 {
                obj.and_then(|o| o.get(k))
                    .and_then(|v| v.as_i64())
                    .unwrap_or(d)
            };
            let summary = obj
                .and_then(|o| o.get("summary"))
                .and_then(|v| v.as_str())
                .map(intern_static_str)
                .unwrap_or("");
            EmpireWonderSpec {
                kind,
                cost_trade: i64_f("cost_trade", 1_200),
                build_months: i64_f("build_months", 6).max(1) as u8,
                summary,
                contractor_materials: parse_res_pairs_json(
                    obj.and_then(|o| o.get("contractor_materials")),
                ),
            }
        };
        let empire_wonders = [
            parse_wonder(EmpireWonderKind::ImperialPalace),
            parse_wonder(EmpireWonderKind::GrandExchange),
            parse_wonder(EmpireWonderKind::AstralBeacon),
            parse_wonder(EmpireWonderKind::VictoryMonument),
        ];

        Self {
            slot_rules,
            districts,
            buildings,
            firm_sectors,
            civic_projects,
            civic_level_cost_steps,
            empire_wonders,
        }
    }
}

thread_local! {
    static PLANETARY_CATALOG_CACHE: std::cell::RefCell<Option<(String, Arc<PlanetaryCatalogCache>)>> =
        const { std::cell::RefCell::new(None) };
}

#[inline]
fn with_planetary_catalog<R>(
    data: &CompiledV2Data,
    f: impl FnOnce(&PlanetaryCatalogCache) -> R,
) -> R {
    PLANETARY_CATALOG_CACHE.with(|cell| {
        {
            let borrow = cell.borrow();
            if let Some((ref hash, ref cached)) = *borrow {
                if hash == &data.bundle_hash {
                    return f(cached);
                }
            }
        }
        let built = Arc::new(PlanetaryCatalogCache::from_data(data));
        let out = f(&built);
        cell.replace(Some((data.bundle_hash.clone(), built)));
        out
    })
}

fn slot_rule_i64(data: &CompiledV2Data, key: &str, fallback: i64) -> i64 {
    with_planetary_catalog(data, |c| {
        c.slot_rules.get(key).copied().unwrap_or(fallback)
    })
}

fn firm_sector_key(sector: FirmSector) -> &'static str {
    match sector {
        FirmSector::Mining => "mining",
        FirmSector::EnergyGrid => "energy_grid",
        FirmSector::AgriFood => "agri_food",
        FirmSector::RareGas => "rare_gas",
        FirmSector::HeavyAlloy => "heavy_alloy",
        FirmSector::HiTech => "hi_tech",
        FirmSector::LightConsumer => "light_consumer",
        FirmSector::LuxuryAtelier => "luxury_atelier",
        FirmSector::MachineWorks => "machine_works",
        FirmSector::OrdnanceWorks => "ordnance_works",
        FirmSector::AiCompute => "ai_compute",
    }
}

fn district_key(kind: PlanetDistrictKind) -> &'static str {
    match kind {
        PlanetDistrictKind::City => "city",
        PlanetDistrictKind::Mining => "mining",
        PlanetDistrictKind::Energy => "energy",
        PlanetDistrictKind::Agri => "agri",
    }
}

fn district_from_key(key: &str) -> PlanetDistrictKind {
    match key {
        "mining" => PlanetDistrictKind::Mining,
        "energy" => PlanetDistrictKind::Energy,
        "agri" => PlanetDistrictKind::Agri,
        _ => PlanetDistrictKind::City,
    }
}

fn building_key(kind: PlanetBuildingKind) -> &'static str {
    match kind {
        PlanetBuildingKind::AlloyFoundry => "alloy_foundry",
        PlanetBuildingKind::ConsumerPlant => "consumer_plant",
        PlanetBuildingKind::LuxuryAtelier => "luxury_atelier",
        PlanetBuildingKind::HiTechFab => "hi_tech_fab",
        PlanetBuildingKind::GasHarvester => "gas_harvester",
        PlanetBuildingKind::AdminSpire => "admin_spire",
        PlanetBuildingKind::ResearchAcademy => "research_academy",
        PlanetBuildingKind::PlanetaryFortress => "planetary_fortress",
    }
}

fn building_from_key(key: &str) -> Option<PlanetBuildingKind> {
    match key {
        "alloy_foundry" => Some(PlanetBuildingKind::AlloyFoundry),
        "consumer_plant" => Some(PlanetBuildingKind::ConsumerPlant),
        "luxury_atelier" => Some(PlanetBuildingKind::LuxuryAtelier),
        "hi_tech_fab" => Some(PlanetBuildingKind::HiTechFab),
        "gas_harvester" => Some(PlanetBuildingKind::GasHarvester),
        "admin_spire" => Some(PlanetBuildingKind::AdminSpire),
        "research_academy" => Some(PlanetBuildingKind::ResearchAcademy),
        "planetary_fortress" => Some(PlanetBuildingKind::PlanetaryFortress),
        _ => None,
    }
}

fn civic_project_key(kind: ImperialProjectKind) -> &'static str {
    match kind {
        ImperialProjectKind::OrbitalTradeHub => "orbital_trade_hub",
        ImperialProjectKind::PlanetaryLogisticsGrid => "planetary_logistics_grid",
        ImperialProjectKind::AdminSpire => "admin_spire",
        ImperialProjectKind::ImperialAcademy => "imperial_academy",
        ImperialProjectKind::PlanetaryFortress => "planetary_fortress",
        ImperialProjectKind::SubspaceRelay => "subspace_relay",
    }
}

fn civic_project_from_key(key: &str) -> Option<ImperialProjectKind> {
    match key {
        "orbital_trade_hub" => Some(ImperialProjectKind::OrbitalTradeHub),
        "planetary_logistics_grid" => Some(ImperialProjectKind::PlanetaryLogisticsGrid),
        "admin_spire" => Some(ImperialProjectKind::AdminSpire),
        "imperial_academy" => Some(ImperialProjectKind::ImperialAcademy),
        "planetary_fortress" => Some(ImperialProjectKind::PlanetaryFortress),
        "subspace_relay" => Some(ImperialProjectKind::SubspaceRelay),
        _ => None,
    }
}

fn empire_wonder_key(kind: EmpireWonderKind) -> &'static str {
    match kind {
        EmpireWonderKind::ImperialPalace => "imperial_palace",
        EmpireWonderKind::GrandExchange => "grand_exchange",
        EmpireWonderKind::AstralBeacon => "astral_beacon",
        EmpireWonderKind::VictoryMonument => "victory_monument",
    }
}

fn focus_key(focus: PlanetDevFocus) -> &'static str {
    match focus {
        PlanetDevFocus::Balanced => "balanced",
        PlanetDevFocus::Extraction => "extraction",
        PlanetDevFocus::Industry => "industry",
        PlanetDevFocus::Civic => "civic",
        PlanetDevFocus::Fortress => "fortress",
    }
}

/// Engineering & financial spec for each of the 8 domestic corporate sectors (loaded from `planetary_catalogs.json`).
#[derive(Debug, Clone)]
pub struct FirmSectorSpec {
    pub sector: FirmSector,
    pub jobs_per_level: i64,
    pub wage_per_level: i64,
    pub expand_cost_credits: i64,
    pub inputs: Vec<(&'static str, i64)>,
    pub outputs: Vec<(&'static str, i64)>,
    pub expand_materials: Vec<(&'static str, i64)>,
}

pub fn firm_sector_spec_with_data(sector: FirmSector, data: &CompiledV2Data) -> FirmSectorSpec {
    with_planetary_catalog(data, |c| c.firm_sectors[firm_sector_idx(sector)].clone())
}

pub fn firm_sector_spec(sector: FirmSector) -> FirmSectorSpec {
    firm_sector_spec_with_data(sector, CompiledV2Data::official_base_static())
}

/// Spec for Lord's pure-Credit planetary civic infrastructure projects (loaded from `planetary_catalogs.json`).
#[derive(Debug, Clone)]
pub struct ImperialProjectSpec {
    pub kind: ImperialProjectKind,
    pub cost_trade: i64,
    pub build_months: u8,
    pub max_level: u8,
    pub summary: &'static str,
    /// Real materials bought by domestic contractors on the Domestic Market when commissioned.
    pub contractor_materials: Vec<(&'static str, i64)>,
}

pub fn imperial_project_spec_with_data(
    kind: ImperialProjectKind,
    data: &CompiledV2Data,
) -> ImperialProjectSpec {
    with_planetary_catalog(data, |c| c.civic_projects[civic_project_idx(kind)].clone())
}

pub fn imperial_project_spec(kind: ImperialProjectKind) -> ImperialProjectSpec {
    imperial_project_spec_with_data(kind, CompiledV2Data::official_base_static())
}

fn civic_level_cost_step_bp(kind: ImperialProjectKind, data: &CompiledV2Data) -> i64 {
    with_planetary_catalog(data, |c| c.civic_level_cost_steps[civic_project_idx(kind)])
}

/// Spec for Lord's pure-Credit empire-wide Palace & Interstellar Wonders (loaded from `planetary_catalogs.json`).
#[derive(Debug, Clone)]
pub struct EmpireWonderSpec {
    pub kind: EmpireWonderKind,
    pub cost_trade: i64,
    pub build_months: u8,
    pub summary: &'static str,
    pub contractor_materials: Vec<(&'static str, i64)>,
}

pub fn empire_wonder_spec_with_data(
    kind: EmpireWonderKind,
    data: &CompiledV2Data,
) -> EmpireWonderSpec {
    with_planetary_catalog(data, |c| c.empire_wonders[empire_wonder_idx(kind)].clone())
}

pub fn empire_wonder_spec(kind: EmpireWonderKind) -> EmpireWonderSpec {
    empire_wonder_spec_with_data(kind, CompiledV2Data::official_base_static())
}

pub fn civic_project_level(dev: &PlanetDevelopment, kind: ImperialProjectKind) -> u8 {
    let base = dev.civic_projects.get(&kind).copied().unwrap_or(0);
    // Backward compatibility with legacy buildings if any exist
    let legacy = match kind {
        ImperialProjectKind::AdminSpire => count_building(dev, PlanetBuildingKind::AdminSpire) as u8,
        ImperialProjectKind::ImperialAcademy => {
            count_building(dev, PlanetBuildingKind::ResearchAcademy) as u8
        }
        ImperialProjectKind::PlanetaryFortress => {
            count_building(dev, PlanetBuildingKind::PlanetaryFortress) as u8
        }
        _ => 0,
    };
    base.max(legacy)
}

pub fn has_completed_wonder(world: &WorldV2, polity_id: &str, kind: EmpireWonderKind) -> bool {
    world
        .polities
        .get(polity_id)
        .and_then(|p| p.wonders.get(&kind))
        .is_some_and(|w| w.completed)
}

fn planet_firm_prefix(name: &str) -> String {
    let clean: String = name
        .chars()
        .take_while(|&c| c != '主' && c != '星' && c != '宜' && c != '行' && c != '·' && c != ' ')
        .take(3)
        .collect();
    if clean.chars().count() >= 2 {
        clean
    } else {
        name.chars().take(2).collect()
    }
}

pub fn ensure_planet_firms_with_data(
    planet: &mut PlanetNode,
    is_capital: bool,
    data: &CompiledV2Data,
) {
    let prefix = planet_firm_prefix(&planet.name);
    for sector in FirmSector::ALL {
        let level_key = if is_capital {
            "capital_starter_level"
        } else {
            "colony_starter_level"
        };
        let level = data
            .merged_json_root
            .get("governance")
            .and_then(|v| v.get("planetary_catalogs"))
            .and_then(|v| v.get("firm_sectors"))
            .and_then(|v| v.get(firm_sector_key(sector)))
            .and_then(|v| v.get(level_key))
            .and_then(|v| v.as_u64())
            .unwrap_or(if is_capital { 1 } else { 0 }) as u16;
        if level == 0 {
            continue;
        }
        let fid = crate::v2::corporate_market::firm_id_for(&planet.id, sector);
        planet.dev.firms.entry(sector).or_insert_with(|| {
            let scale = Milli::from_int(level as i64);
            let spec = &data.merged_json_root["economy"]["macro_and_sectors"]["sectors"][sector.key()];
            let jobs = spec["jobs_per_scale"].as_i64().expect("sector jobs per scale");
            let capital = spec["half_cap_per_scale"].as_i64().expect("sector capital per scale");
            let initial = &data.merged_json_root["governance"]["planetary_catalogs"]["initial_firm"];
            DomesticFirm {
                id: fid,
                planet_id: planet.id.clone(),
                name: format!("{prefix}{}", sector.company_suffix()),
                sector,
                generation: 1,
                level,
                capital_stock: Milli::from_int((level as i64) * capital),
                installed_scale: scale,
                efficiency_bp: 10_000,
                cumulative_output: Milli::ZERO,
                specialization_months: 0,
                learning_bonus_bp: 0,
                labor_employed: (level as i64) * jobs,
                target_labor: (level as i64) * jobs,
                input_inventory: BTreeMap::new(),
                output_inventory: BTreeMap::new(),
                inventory_unit_cost: BTreeMap::new(),
                markup_bp: initial["markup_bp"].as_u64().unwrap() as _,
                cash: Milli::ZERO,
                subsidy_buff_months: 0,
                loss_streak: 0,
                distress_months: 0,
                suspended: false,
                valuation: Milli::from_int(initial["valuation_cr"].as_i64().unwrap()),
                ownership: Default::default(),
                last_capacity_output: Milli::ZERO,
                last_actual_output: Milli::ZERO,
                last_sales_volume: Milli::ZERO,
                last_sales_share_bp: 0,
                last_unit_cost: Milli::ZERO,
                last_realized_price: Milli::ZERO,
                last_utilization_bp: initial["utilization_bp"].as_u64().unwrap() as _,
                last_revenue: Milli::ZERO,
                last_input_cost: Milli::ZERO,
                last_wage_cost: Milli::ZERO,
                last_depreciation: Milli::ZERO,
                last_gross_profit: Milli::ZERO,
                last_tax_rate_bp: sector.default_tax_bp_with_data(data),
                last_tax_paid: Milli::ZERO,
                last_net_profit: Milli::ZERO,
                last_dividend_paid: Milli::ZERO,
                last_capex_invested: Milli::ZERO,
                last_status: "稳健运营".to_string(),
                last_ma_note: String::new(),
            }
        });
    }
}

/// Ensure all 8 domestic sector firms exist on a planet (used by unit tests & colony init).
/// Note: full ledger account funding (`AccountId::DomesticFirm`) runs in `corporate_market::ensure_planet_firms_funded`.
pub fn ensure_planet_firms(planet: &mut PlanetNode, is_capital: bool) {
    ensure_planet_firms_with_data(planet, is_capital, CompiledV2Data::official_base_static());
}

/// Engineering spec for a planetary district (loaded from `planetary_catalogs.json`).
#[derive(Debug, Clone, Copy)]
pub struct DistrictSpec {
    pub kind: PlanetDistrictKind,
    pub cost_trade: i64,
    pub build_months: u8,
    pub jobs_persons: i64,
    pub housing_persons: i64,
    pub energy_upkeep: i64,
    pub primary_output_res: Option<&'static str>,
    pub primary_output_units: i64,
}

/// Engineering spec for a specialized planetary building (loaded from `planetary_catalogs.json`).
#[derive(Debug, Clone)]
pub struct BuildingSpec {
    pub kind: PlanetBuildingKind,
    pub cost_trade: i64,
    pub build_months: u8,
    pub jobs_persons: i64,
    pub inputs: Vec<(&'static str, i64)>,
    pub outputs: Vec<(&'static str, i64)>,
}

pub fn district_spec_with_data(kind: PlanetDistrictKind, data: &CompiledV2Data) -> DistrictSpec {
    with_planetary_catalog(data, |c| c.districts[district_idx(kind)])
}

pub fn district_spec(kind: PlanetDistrictKind) -> DistrictSpec {
    district_spec_with_data(kind, CompiledV2Data::official_base_static())
}

pub fn building_spec_with_data(kind: PlanetBuildingKind, data: &CompiledV2Data) -> BuildingSpec {
    with_planetary_catalog(data, |c| c.buildings[building_idx(kind)].clone())
}

pub fn building_spec(kind: PlanetBuildingKind) -> BuildingSpec {
    building_spec_with_data(kind, CompiledV2Data::official_base_static())
}

pub fn used_districts(dev: &PlanetDevelopment) -> u16 {
    let built: u16 = dev.districts.values().copied().sum();
    let queued: u16 = dev
        .queue
        .iter()
        .filter(|j| matches!(j.target, PlanetBuildTarget::District { .. }))
        .count() as u16;
    built.saturating_add(queued)
}

pub fn max_building_slots_with_data(dev: &PlanetDevelopment, data: &CompiledV2Data) -> u8 {
    let cities = dev
        .districts
        .get(&PlanetDistrictKind::City)
        .copied()
        .unwrap_or(0) as i64;
    let base = slot_rule_i64(data, "base_building_slots", 2).max(0);
    let div = slot_rule_i64(data, "cities_per_building_slot", 2).max(1);
    let cap = slot_rule_i64(data, "max_building_slots", 8).max(base);
    (base + (cities / div)).min(cap) as u8
}

pub fn max_building_slots(dev: &PlanetDevelopment) -> u8 {
    max_building_slots_with_data(dev, CompiledV2Data::official_base_static())
}

pub fn used_building_slots(dev: &PlanetDevelopment) -> u8 {
    let built = dev.buildings.len() as u8;
    let queued = dev
        .queue
        .iter()
        .filter(|j| matches!(j.target, PlanetBuildTarget::Building { .. }))
        .count() as u8;
    built.saturating_add(queued)
}

pub fn count_building(dev: &PlanetDevelopment, kind: PlanetBuildingKind) -> u32 {
    dev.buildings.iter().filter(|&&b| b == kind).count() as u32
}

pub fn init_capital_development_with_data(planet: &mut PlanetNode, data: &CompiledV2Data) {
    let min_cap = slot_rule_i64(data, "capital_min_max_districts", 16).max(4) as u16;
    planet.dev.max_districts = planet.dev.max_districts.max(min_cap);
    let catalogs = data
        .merged_json_root
        .get("governance")
        .and_then(|v| v.get("planetary_catalogs"));
    if planet.dev.districts.is_empty() {
        let districts_root = catalogs.and_then(|v| v.get("districts"));
        for dk in PlanetDistrictKind::ALL {
            let cnt = districts_root
                .and_then(|v| v.get(district_key(dk)))
                .and_then(|v| v.get("capital_starter_count"))
                .and_then(|v| v.as_u64())
                .unwrap_or(2) as u16;
            if cnt > 0 {
                planet.dev.districts.insert(dk, cnt);
            }
        }
    }
    if planet.dev.buildings.is_empty() {
        if let Some(arr) = catalogs
            .and_then(|v| v.get("capital_starter_buildings"))
            .and_then(|v| v.as_array())
        {
            for item in arr {
                if let Some(bk) = item.as_str().and_then(building_from_key) {
                    planet.dev.buildings.push(bk);
                }
            }
        } else {
            planet.dev.buildings.push(PlanetBuildingKind::AlloyFoundry);
            planet.dev.buildings.push(PlanetBuildingKind::ConsumerPlant);
        }
    }
    ensure_planet_firms_with_data(planet, true, data);
}

/// Seed a starting capital planet with its 8 domestic sector companies and civic starter footprint.
pub fn init_capital_development(planet: &mut PlanetNode) {
    init_capital_development_with_data(planet, CompiledV2Data::official_base_static());
}

pub fn init_new_colony_development_with_data(planet: &mut PlanetNode, data: &CompiledV2Data) {
    let min_col = slot_rule_i64(data, "colony_min_max_districts", 12).max(4) as u16;
    planet.dev.max_districts = planet.dev.max_districts.max(min_col);
    if planet.dev.districts.is_empty() {
        let districts_root = data
            .merged_json_root
            .get("governance")
            .and_then(|v| v.get("planetary_catalogs"))
            .and_then(|v| v.get("districts"));
        for dk in PlanetDistrictKind::ALL {
            let cnt = districts_root
                .and_then(|v| v.get(district_key(dk)))
                .and_then(|v| v.get("colony_starter_count"))
                .and_then(|v| v.as_u64())
                .unwrap_or(1) as u16;
            if cnt > 0 {
                planet.dev.districts.insert(dk, cnt);
            }
        }
    }
    ensure_planet_firms_with_data(planet, false, data);
}

/// Seed a freshly completed colony with 8 starter frontier sector companies ready for corporate tax growth or enfeoffment.
pub fn init_new_colony_development(planet: &mut PlanetNode) {
    init_new_colony_development_with_data(planet, CompiledV2Data::official_base_static());
}

// ============================= Brutal CK3 Direct-Rule Domain Limit =============================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PolityDomainStats {
    pub direct_used: u16,
    pub direct_limit: u16,
    pub over_domain: u16,
}

/// Single authoritative Domain Limit computation for any polity:
/// Base limit = `rules.direct_domain_base_limit` (default `1`, i.e., Capital only)
/// + `1` if the Capital has built an `AdminSpire` (capped at +1).
pub fn compute_polity_domain_stats(world: &WorldV2, polity_id: &str) -> PolityDomainStats {
    let base_limit = world.rules_cfg.direct_domain_base_limit.max(1);
    let cap_pid = world
        .polities
        .get(polity_id)
        .map(|p| p.capital_planet_id.as_str())
        .unwrap_or("");
    let cap_has_spire = world
        .galaxy
        .planets
        .get(cap_pid)
        .map(|p| civic_project_level(&p.dev, ImperialProjectKind::AdminSpire) > 0)
        .unwrap_or(false);
    // Emergent bureaucratic capacity: additional real Council execution channels, Silicon Coprocessor,
    // and mature enacted FiscalAndAdministration organically expand sustainable direct-rule reach.
    let soc_fx = crate::v2::society::effects::polity_structural_effects(world, polity_id);
    let ch_div = crate::v2::society::effects::coupling_i64(world, "channel_per_extra_domain", 4)
        .max(1);
    let extra_ch_bonus = ((soc_fx.total_exec_channels - 2).max(0) / ch_div).min(2) as u16;
    let silicon_bonus = if soc_fx.silicon_coprocessor_online { 1 } else { 0 };
    let fiscal_bonus = if soc_fx.fiscal_admin_kpi_bp >= 11_000 { 1 } else { 0 };
    let direct_limit =
        base_limit + if cap_has_spire { 1 } else { 0 } + extra_ch_bonus + silicon_bonus + fiscal_bonus;

    let mut direct_used = 0u16;
    for planet in world.galaxy.planets.values() {
        if planet.owner_polity.as_deref() != Some(polity_id)
            || planet.stage != ColonizationStage::Operational
        {
            continue;
        }
        let is_direct = world
            .governance
            .planets
            .get(&planet.id)
            .map(|r| matches!(r.governance, PlanetGovernance::DirectRule))
            .unwrap_or(true);
        if is_direct {
            direct_used = direct_used.saturating_add(1);
        }
    }
    let over_domain = direct_used.saturating_sub(direct_limit);
    PolityDomainStats {
        direct_used,
        direct_limit,
        over_domain,
    }
}

pub fn direct_rule_efficiency_bp_with_data(
    data: &Arc<CompiledV2Data>,
    hops: u32,
    has_admin_spire: bool,
    over_domain: u16,
    turnover_pen_bp: i64,
    rules: &V2RulesConfig,
) -> i64 {
    let ctx = serde_json::json!({
        "mode": "direct_eff",
        "hops": hops,
        "has_admin_spire": has_admin_spire,
        "over_domain": over_domain,
        "turnover_pen_bp": turnover_pen_bp,
        "over_domain_tax_pen_bp": rules.over_domain_tax_pen_bp,
    });
    eval_data_lua_policy(
        data,
        "governance/vassal_governor.lua",
        "evaluate_planetary_efficiency",
        &ctx,
    )
    .ok()
    .and_then(|v| v.get("efficiency_bp").and_then(|x| x.as_i64()))
    .unwrap_or(500)
}

/// Authoritative Direct-Rule tax efficiency (bp, 0..=10000) via `governance/vassal_governor.lua`.
pub fn direct_rule_efficiency_bp(
    hops: u32,
    has_admin_spire: bool,
    over_domain: u16,
    turnover_pen_bp: i64,
    rules: &V2RulesConfig,
) -> i64 {
    direct_rule_efficiency_bp_with_data(
        &CompiledV2Data::official_base(),
        hops,
        has_admin_spire,
        over_domain,
        turnover_pen_bp,
        rules,
    )
}

pub fn direct_rule_admin_cost_with_data(
    data: &Arc<CompiledV2Data>,
    hops: u32,
    pop: i64,
    has_admin_spire: bool,
    over_domain: u16,
    rules: &V2RulesConfig,
) -> Milli {
    if hops == 0 {
        return Milli::ZERO;
    }
    let ctx = serde_json::json!({
        "mode": "admin_cost",
        "hops": hops,
        "pop": pop,
        "baseline_colony_pop": BASELINE_COLONY_POP,
        "has_admin_spire": has_admin_spire,
        "over_domain": over_domain,
        "over_domain_admin_mult_bp": rules.over_domain_admin_mult_bp,
    });
    let raw = eval_data_lua_policy(
        data,
        "governance/vassal_governor.lua",
        "evaluate_planetary_efficiency",
        &ctx,
    )
    .ok()
    .and_then(|v| v.get("admin_cost_milli").and_then(|x| x.as_i64()))
    .unwrap_or(0);
    Milli(raw.max(0))
}

/// Authoritative Direct-Rule monthly administrative upkeep (Milli) via `governance/vassal_governor.lua`.
pub fn direct_rule_admin_cost(
    hops: u32,
    pop: i64,
    has_admin_spire: bool,
    over_domain: u16,
    rules: &V2RulesConfig,
) -> Milli {
    direct_rule_admin_cost_with_data(
        &CompiledV2Data::official_base(),
        hops,
        pop,
        has_admin_spire,
        over_domain,
        rules,
    )
}

pub fn direct_rule_dev_efficiency_bp_with_data(
    data: &Arc<CompiledV2Data>,
    hops: u32,
    over_domain: u32,
    domain_limit: u32,
) -> i64 {
    let ctx = serde_json::json!({
        "mode": "dev_eff",
        "hops": hops,
        "over_domain": over_domain,
        "domain_limit": domain_limit.max(1),
    });
    eval_data_lua_policy(
        data,
        "governance/vassal_governor.lua",
        "evaluate_planetary_efficiency",
        &ctx,
    )
    .ok()
    .and_then(|v| v.get("dev_efficiency_bp").and_then(|x| x.as_i64()))
    .unwrap_or(10_000)
}

/// Authoritative Direct-Rule development & administrative efficiency `E_bp` (`100..=10_000`).
pub fn direct_rule_dev_efficiency_bp(hops: u32, over_domain: u32, domain_limit: u32) -> i64 {
    direct_rule_dev_efficiency_bp_with_data(
        &CompiledV2Data::official_base(),
        hops,
        over_domain,
        domain_limit,
    )
}

pub fn direct_rule_build_freight_bp_with_data(data: &Arc<CompiledV2Data>, hops: u32) -> i64 {
    if hops == 0 {
        return 0;
    }
    let ctx = serde_json::json!({
        "mode": "freight_and_lag",
        "hops": hops,
    });
    eval_data_lua_policy(
        data,
        "governance/vassal_governor.lua",
        "evaluate_planetary_efficiency",
        &ctx,
    )
    .ok()
    .and_then(|v| v.get("freight_bp").and_then(|x| x.as_i64()))
    .unwrap_or(0)
}

/// Cross-hop central construction freight rate in basis points charged on `DirectRule` builds when `d > 0`.
pub fn direct_rule_build_freight_bp(hops: u32) -> i64 {
    direct_rule_build_freight_bp_with_data(&CompiledV2Data::official_base(), hops)
}

pub fn direct_rule_remote_approval_lag_months_with_data(
    data: &Arc<CompiledV2Data>,
    hops: u32,
    over_domain: u32,
    domain_limit: u32,
) -> u8 {
    if hops == 0 {
        return 0;
    }
    let ctx = serde_json::json!({
        "mode": "freight_and_lag",
        "hops": hops,
        "over_domain": over_domain,
        "domain_limit": domain_limit.max(1),
    });
    eval_data_lua_policy(
        data,
        "governance/vassal_governor.lua",
        "evaluate_planetary_efficiency",
        &ctx,
    )
    .ok()
    .and_then(|v| v.get("lag_months").and_then(|x| x.as_u64()))
    .unwrap_or(0) as u8
}

/// Remote bureaucratic approval lag in months added to central `DirectRule` construction (`d > 0`).
pub fn direct_rule_remote_approval_lag_months(
    hops: u32,
    over_domain: u32,
    domain_limit: u32,
) -> u8 {
    direct_rule_remote_approval_lag_months_with_data(
        &CompiledV2Data::official_base(),
        hops,
        over_domain,
        domain_limit,
    )
}

/// Effective hop distance from `polity_id`'s capital for `planet_id` (`0` for the capital planet).
pub fn planet_effective_hops_from_capital(
    world: &WorldV2,
    polity_id: &str,
    planet_id: &str,
) -> u32 {
    let Some(pol) = world.polities.get(polity_id) else {
        return 0;
    };
    if pol.capital_planet_id == planet_id {
        return 0;
    }
    if let Some(rec) = world.governance.planets.get(planet_id) {
        return rec.effective_hops;
    }
    let Some(pl) = world.galaxy.planets.get(planet_id) else {
        return 0;
    };
    if pl.system_id == pol.capital_system_id {
        0
    } else {
        crate::v2::military::find_system_route(world, &pol.capital_system_id, &pl.system_id, None)
            .map(|p| p.len().saturating_sub(1) as u32)
            .unwrap_or(1)
    }
}

/// Propensity multiplier (`2_500..=10_000 bp`) scaling local `DomesticFirm` expansion
/// and civilian migration pull on `DirectRule` (and unstaffed `Vacancy`) worlds.
pub fn planet_governance_dev_scale_bp(
    world: &WorldV2,
    polity_id: &str,
    planet_id: &str,
) -> i64 {
    let is_delegated = world.governance.planets.get(planet_id).is_some_and(|r| {
        matches!(
            r.governance,
            PlanetGovernance::FeudalFief { .. } | PlanetGovernance::AppointedGov { .. }
        )
    });
    if is_delegated {
        return 10_000;
    }
    let hops = planet_effective_hops_from_capital(world, polity_id, planet_id);
    let dom = compute_polity_domain_stats(world, polity_id);
    if hops == 0 && dom.over_domain == 0 {
        return 10_000;
    }
    let ctx = serde_json::json!({
        "mode": "dev_eff",
        "hops": hops,
        "over_domain": dom.over_domain,
        "domain_limit": dom.direct_limit.max(1),
    });
    eval_world_lua_policy(
        world,
        "governance/vassal_governor.lua",
        "evaluate_planetary_efficiency",
        &ctx,
    )
    .ok()
    .and_then(|v| v.get("dev_scale_bp").and_then(|x| x.as_i64()))
    .unwrap_or(10_000)
}

pub fn initial_colony_freight_cost_with_data(data: &Arc<CompiledV2Data>, hops: u32) -> Milli {
    let ctx = serde_json::json!({
        "mode": "freight_and_lag",
        "hops": hops,
    });
    let cr = eval_data_lua_policy(
        data,
        "governance/vassal_governor.lua",
        "evaluate_planetary_efficiency",
        &ctx,
    )
    .ok()
    .and_then(|v| v.get("initial_colony_freight_cr").and_then(|x| x.as_i64()))
    .unwrap_or(80);
    Milli::from_int(cr)
}

/// First-wave interstellar colony logistics & freight cost (scales with capital hops).
pub fn initial_colony_freight_cost(hops: u32) -> Milli {
    initial_colony_freight_cost_with_data(&CompiledV2Data::official_base(), hops)
}

pub fn feudal_efficiency_bp_with_data(
    data: &Arc<CompiledV2Data>,
    has_admin_spire: bool,
    turnover_pen_bp: i64,
) -> i64 {
    let ctx = serde_json::json!({
        "mode": "feudal_eff",
        "has_admin_spire": has_admin_spire,
        "turnover_pen_bp": turnover_pen_bp,
    });
    eval_data_lua_policy(
        data,
        "governance/vassal_governor.lua",
        "evaluate_planetary_efficiency",
        &ctx,
    )
    .ok()
    .and_then(|v| v.get("efficiency_bp").and_then(|x| x.as_i64()))
    .unwrap_or(9_200)
}

/// Authoritative Feudal Fief local tax collection efficiency (bp, 2000..=9700).
pub fn feudal_efficiency_bp(has_admin_spire: bool, turnover_pen_bp: i64) -> i64 {
    feudal_efficiency_bp_with_data(
        &CompiledV2Data::official_base(),
        has_admin_spire,
        turnover_pen_bp,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn governor_efficiency_bp_with_data(
    data: &Arc<CompiledV2Data>,
    hops: u32,
    local_retention_bp: u16,
    ability_bp: u16,
    has_admin_spire: bool,
    over_domain: u16,
    turnover_pen_bp: i64,
    rules: &V2RulesConfig,
) -> i64 {
    let ctx = serde_json::json!({
        "mode": "governor_eff",
        "hops": hops,
        "local_retention_bp": local_retention_bp,
        "ability_bp": ability_bp,
        "has_admin_spire": has_admin_spire,
        "over_domain": over_domain,
        "turnover_pen_bp": turnover_pen_bp,
        "over_domain_tax_pen_bp": rules.over_domain_tax_pen_bp,
    });
    eval_data_lua_policy(
        data,
        "governance/vassal_governor.lua",
        "evaluate_planetary_efficiency",
        &ctx,
    )
    .ok()
    .and_then(|v| v.get("efficiency_bp").and_then(|x| x.as_i64()))
    .unwrap_or(5_000)
}

/// Authoritative Appointed Governor efficiency (bp), interpolating strictly between Direct Rule
/// and Feudal Fief via `governance/vassal_governor.lua`.
pub fn governor_efficiency_bp(
    hops: u32,
    local_retention_bp: u16,
    ability_bp: u16,
    has_admin_spire: bool,
    over_domain: u16,
    turnover_pen_bp: i64,
    rules: &V2RulesConfig,
) -> i64 {
    governor_efficiency_bp_with_data(
        &CompiledV2Data::official_base(),
        hops,
        local_retention_bp,
        ability_bp,
        has_admin_spire,
        over_domain,
        turnover_pen_bp,
        rules,
    )
}

/// Enforce sovereign non-interference on hereditary Feudal Fiefs & revolting worlds:
/// Once enfeoffed to a Noble House, the Crown cannot interfere in local industry, taxes, civic projects,
/// or conscription; only military reconquest returns the planet to Direct Rule.
pub fn assert_lord_may_manage_planet(
    world: &WorldV2,
    polity_id: &str,
    planet_id: &str,
) -> Result<(), CoreError> {
    let pl = world
        .galaxy
        .planets
        .get(planet_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到星球: {planet_id}")))?;
    if pl.owner_polity.as_deref() != Some(polity_id) {
        return Err(CoreError::InvalidAction("只能管理本国所属星球".into()));
    }
    if let Some(rec) = world.governance.planets.get(planet_id) {
        if matches!(
            rec.governance,
            PlanetGovernance::AppointedGov { .. } | PlanetGovernance::FeudalFief { .. } | PlanetGovernance::Revolt { .. }
        ) {
            return Err(CoreError::InvalidAction(
                "当地经营权已交由地方管理，恢复直辖后才能直接调整产业和税政"
                    .into(),
            ));
        }
    }
    Ok(())
}

// ============================= Per-Planet Independent Taxation =============================

/// Resolve effective tax rates for a specific planet (inheriting empire defaults if enabled).
pub fn effective_planet_tax(
    world: &WorldV2,
    polity_id: &str,
    planet: &PlanetNode,
) -> (PollTaxTier, u16, u16, BTreeSet<String>) {
    let polity_fiscal = world.polities.get(polity_id).map(|p| &p.fiscal);
    let tier = if planet.tax.use_empire_default {
        polity_fiscal
            .map(|f| f.poll_tax_tier)
            .unwrap_or(PollTaxTier::Medium)
    } else {
        planet.tax.poll_tax_tier
    };
    let poll_bp = vic3_economy::poll_tax_rate_bp(&world.rules_cfg, tier);
    let ind_min = slot_rule_i64(world.data(), "industry_tax_min_bp", 500) as u16;
    let ind_max = slot_rule_i64(world.data(), "industry_tax_max_bp", 3_500) as u16;
    let industry_bp = planet.tax.industry_tax_bp.clamp(ind_min, ind_max);
    let cons_goods = if planet.tax.use_empire_default {
        polity_fiscal
            .map(|f| f.consumption_tax_goods.clone())
            .unwrap_or_default()
    } else {
        planet.tax.consumption_tax_goods.clone()
    };
    (tier, poll_bp, industry_bp, cons_goods)
}

/// Set independent tax policy on a specific planet (Lord command).
pub fn set_planet_tax(
    world: &mut WorldV2,
    polity_id: &str,
    planet_id: &str,
    use_empire_default: bool,
    poll_tax_tier: PollTaxTier,
    industry_tax_bp: u16,
    consumption_tax_goods: BTreeSet<String>,
) -> Result<String, CoreError> {
    let allowed_cons = ["consumer_goods", "food", "luxury_goods"];
    for g in &consumption_tax_goods {
        if !allowed_cons.contains(&g.as_str()) {
            return Err(CoreError::InvalidAction(format!(
                "星球消费税仅支持民用消费品 / 战略粮食 / 贵族奢侈品，不支持 `{g}`"
            )));
        }
    }
    assert_lord_may_manage_planet(world, polity_id, planet_id)?;
    let p_name = {
        let pl = world
            .galaxy
            .planets
            .get(planet_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到星球: {planet_id}")))?;
        if pl.stage != ColonizationStage::Operational {
            return Err(CoreError::InvalidAction("殖民尚未建成，暂不可单独设税".into()));
        }
        pl.name.clone()
    };
    let ind_min = slot_rule_i64(world.data(), "industry_tax_min_bp", 500) as u16;
    let ind_max = slot_rule_i64(world.data(), "industry_tax_max_bp", 3_500) as u16;
    let clean_ind = industry_tax_bp.clamp(ind_min, ind_max);
    if let Some(pl) = world.galaxy.planets.get_mut(planet_id) {
        pl.tax.use_empire_default = use_empire_default;
        pl.tax.poll_tax_tier = poll_tax_tier;
        pl.tax.industry_tax_bp = clean_ind;
        pl.tax.consumption_tax_goods = consumption_tax_goods;
    }
    vic3_economy::refresh_polity_planet_mood(world, polity_id);
    if use_empire_default {
        Ok(format!(
            "「{p_name}」已切换为沿用帝国默认税率（本地工业税 {}.{}%）",
            clean_ind / 100,
            (clean_ind % 100) / 10
        ))
    } else {
        Ok(format!(
            "已设定「{p_name}」独立税制：人头税 {} / 工业税 {}.{}%",
            vic3_economy::poll_tax_zh(poll_tax_tier),
            clean_ind / 100,
            (clean_ind % 100) / 10
        ))
    }
}

// ============================= Shared Planetary Construction Primitives =============================

fn queue_build_internal(
    world: &mut WorldV2,
    polity_id: &str,
    planet_id: &str,
    target: PlanetBuildTarget,
    payer: AccountId,
    funded_by: String,
) -> Result<String, CoreError> {
    let (p_name, cost_milli, months, label) = {
        let pl = world
            .galaxy
            .planets
            .get(planet_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到星球: {planet_id}")))?;
        if pl.owner_polity.as_deref() != Some(polity_id) {
            return Err(CoreError::InvalidAction("只能建设本国星球".into()));
        }
        if pl.stage != ColonizationStage::Operational {
            return Err(CoreError::InvalidAction("星球尚未建城投产，无法扩建区划或建筑".into()));
        }
        let max_q = slot_rule_i64(world.data(), "max_district_queue", 3).max(1) as usize;
        if pl.dev.queue.len() >= max_q {
            return Err(CoreError::InvalidAction(format!(
                "「{}」施工队列已满 ({max_q}/{max_q})，请等待当前工程竣工",
                pl.name
            )));
        }
        match target {
            PlanetBuildTarget::District { district } => {
                let used = used_districts(&pl.dev);
                if used >= pl.dev.max_districts {
                    return Err(CoreError::InvalidAction(format!(
                        "「{}」区划地块已满 ({}/{})",
                        pl.name, used, pl.dev.max_districts
                    )));
                }
                let sp = district_spec_with_data(district, world.data());
                (
                    pl.name.clone(),
                    Milli::from_int(sp.cost_trade),
                    sp.build_months,
                    district.zh_name().to_string(),
                )
            }
            PlanetBuildTarget::Building { building } => {
                let used = used_building_slots(&pl.dev);
                let max_b = max_building_slots_with_data(&pl.dev, world.data());
                if used >= max_b {
                    return Err(CoreError::InvalidAction(format!(
                        "「{}」建筑槽位已满 ({}/{})，请先扩建「城市穹顶」解锁更多槽位",
                        pl.name, used, max_b
                    )));
                }
                if building == PlanetBuildingKind::AdminSpire
                    && (count_building(&pl.dev, PlanetBuildingKind::AdminSpire) > 0
                        || pl.dev.queue.iter().any(|j| {
                            j.target
                                == PlanetBuildTarget::Building {
                                    building: PlanetBuildingKind::AdminSpire,
                                }
                        }))
                {
                    return Err(CoreError::InvalidAction(
                        "每颗星球最多兴建 1 座「帝国行政官邸」".into(),
                    ));
                }
                let sp = building_spec_with_data(building, world.data());
                (
                    pl.name.clone(),
                    Milli::from_int(sp.cost_trade),
                    sp.build_months,
                    building.zh_name().to_string(),
                )
            }
        }
    };

    let (freight_cost, lag_months, _hops_used) = if matches!(payer, AccountId::Polity(_)) {
        let hops = planet_effective_hops_from_capital(world, polity_id, planet_id);
        if hops > 0 {
            let dom = compute_polity_domain_stats(world, polity_id);
            let data_arc = world.data_arc();
            let f_cost = cost_milli
                .mul_bp_floor(direct_rule_build_freight_bp_with_data(&data_arc, hops));
            let pl_sys = world
                .galaxy
                .planets
                .get(planet_id)
                .map(|p| p.system_id.as_str())
                .unwrap_or("");
            let lag = crate::v2::spacetime::direct_rule_approval_lag_months(
                world,
                polity_id,
                pl_sys,
                dom.over_domain as u32,
                dom.direct_limit as u32,
            )
            .min(u32::from(u8::MAX)) as u8;
            (f_cost, lag, hops)
        } else {
            (Milli::ZERO, 0, 0)
        }
    } else {
        (Milli::ZERO, 0, 0)
    };
    let total_cost = cost_milli + freight_cost;
    let total_months = months.saturating_add(lag_months);

    let bal = world.ledger.balance(&payer);
    if bal < total_cost {
        return Err(CoreError::InvalidAction(format!(
            "信用币余额不足：兴建「{label}」需 {}（含跨跳运费 {}），当前仅有 {}",
            total_cost.raw() / 1000,
            freight_cost.raw() / 1000,
            bal.raw() / 1000
        )));
    }

    let job_id = world.ids.alloc("pbuild");
    super::work_orders::hold(world, &job_id, payer.clone(), AccountId::Households(polity_id.into()),
        total_cost, total_months.into(), format!("行星建设 {p_name}：{label}"))?;
    world.ledger.work_funds.get_mut(&job_id).unwrap().freight = freight_cost;
    if matches!(payer, AccountId::Polity(_)) {
        if let Some(p) = world.polities.get_mut(polity_id) {
            p.last_monthly_expense += total_cost;
        }
    }

    if let Some(pl) = world.galaxy.planets.get_mut(planet_id) {
        pl.dev.queue.push(PlanetBuildJob {
            id: job_id,
            target,
            months_left: total_months,
            total_months,
            cost_paid: total_cost,
            funded_by,
        });
    }

    let lag_note = if lag_months > 0 || freight_cost.raw() > 0 {
        format!(
            "，含跨跳运费 {}、远程审批延迟 +{} 月",
            freight_cost.raw() / 1000,
            lag_months
        )
    } else {
        String::new()
    };
    Ok(format!(
        "已在「{p_name}」动工兴建「{label}」（耗资 {}{lag_note}，预计 {total_months} 个月竣工）",
        total_cost.raw() / 1000
    ))
}

/// Lord direct construction of a district on a direct-ruled (or vacancy) planet.
pub fn lord_build_district(
    world: &mut WorldV2,
    polity_id: &str,
    planet_id: &str,
    district: PlanetDistrictKind,
) -> Result<String, CoreError> {
    assert_lord_may_manage_planet(world, polity_id, planet_id)?;
    queue_build_internal(
        world,
        polity_id,
        planet_id,
        PlanetBuildTarget::District { district },
        AccountId::Polity(polity_id.to_string()),
        "crown".into(),
    )
}

/// Lord direct construction of a specialized building.
pub fn lord_build_building(
    world: &mut WorldV2,
    polity_id: &str,
    planet_id: &str,
    building: PlanetBuildingKind,
) -> Result<String, CoreError> {
    assert_lord_may_manage_planet(world, polity_id, planet_id)?;
    queue_build_internal(
        world,
        polity_id,
        planet_id,
        PlanetBuildTarget::Building { building },
        AccountId::Polity(polity_id.to_string()),
        "crown".into(),
    )
}

/// Demolish a district or building on a direct-ruled planet (frees slot & upkeep).
pub fn lord_demolish_structure(
    world: &mut WorldV2,
    polity_id: &str,
    planet_id: &str,
    target: PlanetBuildTarget,
) -> Result<String, CoreError> {
    assert_lord_may_manage_planet(world, polity_id, planet_id)?;
    let pl = world
        .galaxy
        .planets
        .get_mut(planet_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到星球: {planet_id}")))?;
    if pl.owner_polity.as_deref() != Some(polity_id) {
        return Err(CoreError::InvalidAction("只能拆除本国设施".into()));
    }
    match target {
        PlanetBuildTarget::District { district } => {
            let entry = pl.dev.districts.entry(district).or_insert(0);
            if *entry == 0 {
                return Err(CoreError::InvalidAction(format!(
                    "「{}」没有可拆除的「{}」",
                    pl.name,
                    district.zh_name()
                )));
            }
            *entry -= 1;
            Ok(format!("已拆除「{}」的 1 座「{}」", pl.name, district.zh_name()))
        }
        PlanetBuildTarget::Building { building } => {
            let pos = pl
                .dev
                .buildings
                .iter()
                .position(|&b| b == building)
                .ok_or_else(|| {
                    CoreError::InvalidAction(format!(
                        "「{}」未建成「{}」",
                        pl.name,
                        building.zh_name()
                    ))
                })?;
            pl.dev.buildings.remove(pos);
            Ok(format!("已拆除「{}」的「{}」", pl.name, building.zh_name()))
        }
    }
}

/// Set planetary development focus guiding Governor AI priorities (blocked on autonomous Feudal Fiefs).
pub fn set_planet_dev_focus(
    world: &mut WorldV2,
    polity_id: &str,
    planet_id: &str,
    focus: PlanetDevFocus,
) -> Result<String, CoreError> {
    assert_lord_may_manage_planet(world, polity_id, planet_id)?;
    let pl = world
        .galaxy
        .planets
        .get_mut(planet_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到星球: {planet_id}")))?;
    pl.dev.focus = focus;
    let label = match focus {
        PlanetDevFocus::Balanced => "均衡发展",
        PlanetDevFocus::Extraction => "矿能采掘优先",
        PlanetDevFocus::Industry => "军工铸造优先",
        PlanetDevFocus::Civic => "民生科研优先",
        PlanetDevFocus::Fortress => "要塞备战优先",
    };
    Ok(format!("已向「{}」下达发展诏令：{}", pl.name, label))
}

/// Crown capital investment into a direct-rule or governor planet's development treasury.
pub fn invest_planet(
    world: &mut WorldV2,
    polity_id: &str,
    planet_id: &str,
    amount: Milli,
) -> Result<String, CoreError> {
    let min_inv = slot_rule_i64(world.data(), "invest_min_milli", 50_000);
    if amount.raw() < min_inv {
        return Err(CoreError::InvalidAction(format!(
            "拨款投资至少为 {} 贸易额",
            min_inv / 1_000
        )));
    }
    if !world.governance.planets.get(planet_id).is_some_and(|r| matches!(r.governance,PlanetGovernance::AppointedGov{..})
        && world.galaxy.planets.get(planet_id).is_some_and(|pl|pl.owner_polity.as_deref()==Some(polity_id))) {
        assert_lord_may_manage_planet(world, polity_id, planet_id)?;
    }
    let p_name = world
        .galaxy
        .planets
        .get(planet_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到星球: {planet_id}")))?
        .name
        .clone();
    let gov = world
        .governance
        .planets
        .get(planet_id)
        .map(|r| r.governance.clone())
        .unwrap_or(PlanetGovernance::DirectRule);

    match gov {
        PlanetGovernance::FeudalFief { house_id, .. } => {
            world.ledger.transfer(
                AccountId::Polity(polity_id.to_string()),
                AccountId::NobleHouse(house_id.clone()),
                amount,
                format!("皇室拨款资助封地建设 ({p_name})"),
                None,
            )?;
            let loy_add = slot_rule_i64(world.data(), "invest_fief_loyalty_add_bp", 250) as i32;
            let loy_cap = slot_rule_i64(world.data(), "invest_fief_loyalty_cap_bp", 9_500) as i32;
            if let Some(h) = world.governance.houses.get_mut(&house_id) {
                h.loyalty_bp = (h.loyalty_bp + loy_add).min(loy_cap);
            }
            if let Some(p) = world.polities.get_mut(polity_id) {
                p.last_monthly_expense += amount;
            }
            Ok(format!(
                "已向「{p_name}」封臣金库注资 {} 用于星球扩建（封臣忠诚 +{}.{}%）",
                amount.raw() / 1000,
                loy_add / 100,
                (loy_add % 100) / 10
            ))
        }
        PlanetGovernance::AppointedGov { .. } => {
            world.ledger.transfer(
                AccountId::Polity(polity_id.to_string()),
                AccountId::LocalAdmin(planet_id.to_string()),
                amount,
                format!("皇室拨付总督建城经费 ({p_name})"),
                None,
            )?;
            if let Some(p) = world.polities.get_mut(polity_id) {
                p.last_monthly_expense += amount;
            }
            Ok(format!(
                "已向「{p_name}」总督划拨建城经费 {}（已存入辖区公账）",
                amount.raw() / 1000
            ))
        }
        _ => {
            let hops = planet_effective_hops_from_capital(world, polity_id, planet_id);
            let dom = compute_polity_domain_stats(world, polity_id);
            let e_bp = direct_rule_dev_efficiency_bp_with_data(
                &world.data_arc(),
                hops,
                dom.over_domain as u32,
                dom.direct_limit as u32,
            );
            world.ledger.transfer(
                AccountId::Polity(polity_id.to_string()),
                AccountId::Households(polity_id.to_string()),
                amount,
                format!("直辖星球基建升级 ({p_name})"),
                None,
            )?;
            let g_per_cr = slot_rule_i64(world.data(), "invest_direct_gain_per_cr", 2);
            let r_min = slot_rule_i64(world.data(), "invest_direct_raw_min_bp", 150);
            let r_max = slot_rule_i64(world.data(), "invest_direct_raw_max_bp", 1_200);
            let min_g = slot_rule_i64(world.data(), "invest_direct_min_gain_bp", 25);
            let infra_cap = slot_rule_i64(world.data(), "invest_direct_infra_cap_bp", 24_000) as u32;
            if let Some(pl) = world.galaxy.planets.get_mut(planet_id) {
                let raw_gain = ((amount.raw() / 1000) * g_per_cr).clamp(r_min, r_max);
                let gain = ((raw_gain * e_bp) / 10_000).max(min_g) as u32;
                pl.infra_score_bp = (pl.infra_score_bp + gain).min(infra_cap);
            }
            if let Some(p) = world.polities.get_mut(polity_id) {
                p.last_monthly_expense += amount;
            }
            Ok(format!(
                "已向直辖星「{p_name}」投入基建经费 {}（直辖行政效率 {}.{}%），基础设施评分提升",
                amount.raw() / 1000,
                e_bp / 100,
                (e_bp % 100) / 10
            ))
        }
    }
}

// ============================= Sovereign Fiscal Tax, Firm Subsidies & Pure-Credit Projects =============================

/// Resolve effective corporate tax rate (bp) for a specific firm sector on a planet.
pub fn effective_sector_tax_bp(
    world: &WorldV2,
    polity_id: &str,
    planet: &PlanetNode,
    sector: FirmSector,
) -> u16 {
    let cap = slot_rule_i64(world.data(), "sector_tax_max_bp", 4_500) as u16;
    if !planet.tax.use_empire_default {
        if let Some(&ov) = planet.tax.sector_tax_overrides.get(&sector) {
            return ov.clamp(0, cap);
        }
    }
    world
        .polities
        .get(polity_id)
        .and_then(|p| p.fiscal.sector_tax_bp.get(&sector).copied())
        .unwrap_or_else(|| sector.default_tax_bp_with_data(world.data()))
        .clamp(0, cap)
}

/// Resolve effective city consumption tax rate (bp) on a planet.
pub fn effective_city_consumption_tax_bp(
    world: &WorldV2,
    polity_id: &str,
    planet: &PlanetNode,
) -> u16 {
    let cap = slot_rule_i64(world.data(), "city_consumption_tax_max_bp", 2_500) as u16;
    let def = slot_rule_i64(world.data(), "city_consumption_tax_default_bp", 1_000) as u16;
    if !planet.tax.use_empire_default {
        return planet.tax.city_consumption_tax_bp.clamp(0, cap);
    }
    world
        .polities
        .get(polity_id)
        .map(|p| p.fiscal.city_consumption_tax_bp)
        .unwrap_or(def)
        .clamp(0, cap)
}

/// Adjust per-sector corporate tax rate empire-wide or on a single planet (pure integer formatting, zero `f64`).
pub fn set_sector_tax(
    world: &mut WorldV2,
    polity_id: &str,
    sector: FirmSector,
    tax_bp: u16,
    planet_id: Option<&str>,
) -> Result<String, CoreError> {
    let cap = slot_rule_i64(world.data(), "sector_tax_max_bp", 4_500) as u16;
    let clamped = tax_bp.clamp(0, cap);
    if let Some(pid) = planet_id {
        assert_lord_may_manage_planet(world, polity_id, pid)?;
        let pl = world
            .galaxy
            .planets
            .get_mut(pid)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到星球: {pid}")))?;
        pl.tax.use_empire_default = false;
        pl.tax.sector_tax_overrides.insert(sector, clamped);
        if let Some(firm) = pl.dev.firms.get_mut(&sector) {
            firm.last_tax_rate_bp = clamped;
        }
        let p_name = pl.name.clone();
        vic3_economy::refresh_polity_planet_mood(world, polity_id);
        Ok(format!(
            "已设定「{p_name}」{}公司企业税率为 {}.{}%",
            sector.zh_name(),
            clamped / 100,
            (clamped % 100) / 10
        ))
    } else {
        let pol = world
            .polities
            .get_mut(polity_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到政权: {polity_id}")))?;
        pol.fiscal.sector_tax_bp.insert(sector, clamped);
        for pl in world.galaxy.planets.values_mut() {
            if pl.owner_polity.as_deref() == Some(polity_id) && pl.tax.use_empire_default {
                if let Some(firm) = pl.dev.firms.get_mut(&sector) {
                    firm.last_tax_rate_bp = clamped;
                }
            }
        }
        vic3_economy::refresh_polity_planet_mood(world, polity_id);
        Ok(format!(
            "已设定帝国默认「{}」行业企业税率为 {}.{}%",
            sector.zh_name(),
            clamped / 100,
            (clamped % 100) / 10
        ))
    }
}

/// Adjust city consumption tax rate empire-wide or on a single planet (pure integer formatting, zero `f64`).
pub fn set_city_consumption_tax(
    world: &mut WorldV2,
    polity_id: &str,
    tax_bp: u16,
    planet_id: Option<&str>,
) -> Result<String, CoreError> {
    let cap = slot_rule_i64(world.data(), "city_consumption_tax_max_bp", 2_500) as u16;
    let clamped = tax_bp.clamp(0, cap);
    if let Some(pid) = planet_id {
        assert_lord_may_manage_planet(world, polity_id, pid)?;
        let pl = world
            .galaxy
            .planets
            .get_mut(pid)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到星球: {pid}")))?;
        pl.tax.use_empire_default = false;
        pl.tax.city_consumption_tax_bp = clamped;
        let p_name = pl.name.clone();
        vic3_economy::refresh_polity_planet_mood(world, polity_id);
        Ok(format!(
            "已设定「{p_name}」城市消费税率为 {}.{}%",
            clamped / 100,
            (clamped % 100) / 10
        ))
    } else {
        let pol = world
            .polities
            .get_mut(polity_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到政权: {polity_id}")))?;
        pol.fiscal.city_consumption_tax_bp = clamped;
        vic3_economy::refresh_polity_planet_mood(world, polity_id);
        Ok(format!(
            "已设定帝国默认城市消费税率为 {}.{}%",
            clamped / 100,
            (clamped % 100) / 10
        ))
    }
}

/// Sovereign Credit subsidy directly into a domestic sector company on a planet.
/// Boosts firm cash reserve (accelerating market-funded expansion) and grants 6 months of competitiveness buff.
pub fn subsidize_firm(
    world: &mut WorldV2,
    polity_id: &str,
    planet_id: &str,
    sector: FirmSector,
    amount: Milli,
) -> Result<String, CoreError> {
    assert_lord_may_manage_planet(world, polity_id, planet_id)?;
    subsidize_firm_from(
        world,
        polity_id,
        planet_id,
        sector,
        amount,
        AccountId::Polity(polity_id.to_string()),
    )
}

fn subsidize_firm_from(
    world: &mut WorldV2,
    polity_id: &str,
    planet_id: &str,
    sector: FirmSector,
    amount: Milli,
    payer: AccountId,
) -> Result<String, CoreError> {
    let min_sub = slot_rule_i64(world.data(), "subsidy_min_milli", 50_000);
    if amount.raw() < min_sub {
        return Err(CoreError::InvalidAction(format!(
            "定向产业资助至少 {} 信用币",
            min_sub / 1_000
        )));
    }
    let is_cap = world
        .polities
        .get(polity_id)
        .is_some_and(|p| p.capital_planet_id == planet_id);
    crate::v2::corporate_market::ensure_planet_firms_funded(
        world, polity_id, planet_id, is_cap, false,
    )?;
    let (p_name, firm_name, fid) = {
        let pl = world
            .galaxy
            .planets
            .get(planet_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到星球: {planet_id}")))?;
        if pl.owner_polity.as_deref() != Some(polity_id) {
            return Err(CoreError::InvalidAction("只能资助本国星球企业".into()));
        }
        if pl.stage != ColonizationStage::Operational {
            return Err(CoreError::InvalidAction("星球尚未建成运营".into()));
        }
        let f = pl
            .dev
            .firms
            .get(&sector)
            .ok_or_else(|| CoreError::InvalidAction("未找到对应行业企业".into()))?;
        (pl.name.clone(), f.name.clone(), f.id.clone())
    };

    let bal = world.ledger.balance(&payer);
    if bal.raw() < amount.raw() {
        return Err(CoreError::InvalidAction(format!(
            "信用币余额不足：需要 {}，当前仅有 {}",
            amount.raw() / 1000,
            bal.raw() / 1000
        )));
    }

    // Real SFC transfer straight into the firm's own `AccountId::DomesticFirm(fid)`!
    let firm_acc = AccountId::DomesticFirm(fid.clone());
    world.ledger.transfer(
        payer.clone(),
        firm_acc.clone(),
        amount,
        format!("定向资助 {p_name}·{firm_name}"),
        None,
    )?;
    if matches!(payer, AccountId::Polity(_)) {
        if let Some(p) = world.polities.get_mut(polity_id) {
            p.last_monthly_expense += amount;
        }
    }
    let buff_add = slot_rule_i64(world.data(), "subsidy_buff_add_months", 6).max(1) as u8;
    let buff_max = slot_rule_i64(world.data(), "subsidy_buff_max_months", 12).max(buff_add as i64) as u8;
    let new_bal = world.ledger.balance(&firm_acc);
    let market = crate::v2::corporate_market::MarketBakedConfig::from_world(world);
    if let Some(pl) = world.galaxy.planets.get_mut(planet_id) {
        if let Some(firm) = pl.dev.firms.get_mut(&sector) {
            firm.cash = new_bal;
            firm.suspended = false;
            firm.subsidy_buff_months = firm.subsidy_buff_months.saturating_add(buff_add).min(buff_max);
            firm.valuation = market.eval_firm_valuation(firm, new_bal);
            firm.last_status = "受资助提效中".to_string();
        }
    }
    Ok(format!(
        "已向「{p_name}·{firm_name}」注入 {} 信用币产业资助（未来 6 个月产能 +15%、成本 -15%）",
        amount.raw() / 1000
    ))
}

/// Estimate the pure-integer working-capital recovery cash floor needed for `corp` to exit
/// receivership cleanly, derived from Layer-1 JSON (`corp_monthly_filing` + `yard_scale_specs`).
pub(in crate::v2) fn estimate_corp_recovery_cash_floor(
    world: &WorldV2,
    corp: &crate::v2::types::CorpState,
) -> Milli {
    let data = world.data();
    let fallback_bay_cr = data
        .i64_at("/economy/macro_and_sectors/corp_monthly_filing/fallback_bay_opex_cr", 110)
        .max(1);
    let rd_opex_cr = data
        .i64_at("/economy/macro_and_sectors/corp_monthly_filing/rd_team_monthly_opex_cr", 60)
        .max(0);
    let hq_opex_cr = data
        .i64_at("/economy/macro_and_sectors/corp_monthly_filing/hq_base_opex_cr", 35)
        .max(0);
    let mult = data
        .i64_at(
            "/economy/macro_and_sectors/corp_monthly_filing/receivership_recovery_opex_mult",
            2,
        )
        .max(1);
    let fallback_opex_milli = data
        .i64_at(
            "/economy/macro_and_sectors/corp_monthly_filing/post_recovery_fallback_opex_milli",
            250_000,
        )
        .max(50_000);

    let bay_opex_cr: i64 = if corp.assembly_yards.is_empty() {
        i64::from(corp.shipyard_bays.max(1)) * fallback_bay_cr
    } else {
        corp.assembly_yards
            .iter()
            .map(|(scale, yard)| {
                let key = match scale {
                    crate::v2::types::YardScale::Small => "small",
                    crate::v2::types::YardScale::Medium => "medium",
                    crate::v2::types::YardScale::Capital => "capital",
                };
                let per_berth = data
                    .i64_at(
                        &format!("/shipbuilding/workshops_and_yards/yard_scale_specs/{key}/monthly_opex_per_berth_cr"),
                        fallback_bay_cr,
                    )
                    .max(1);
                i64::from(yard.berths) * per_berth
            })
            .sum::<i64>()
            .max(fallback_bay_cr)
    };
    let est_monthly_milli = (bay_opex_cr + i64::from(corp.rd_team_capacity) * rd_opex_cr + hq_opex_cr)
        .saturating_mul(1_000)
        .max(fallback_opex_milli);
    Milli(est_monthly_milli.saturating_mul(mult))
}

/// Sovereign Credit subsidy / rescue injection directly into the polity's chartered MegaCorp.
/// Immediately pays down overdue wages & bank arrears from the injected working capital and lifts
/// receivership once arrears are zero and cash meets the working-capital recovery floor.
pub fn subsidize_player_corp(
    world: &mut WorldV2,
    polity_id: &str,
    amount: Milli,
) -> Result<String, CoreError> {
    let minimum = Milli(slot_rule_i64(world.data(), "subsidy_min_milli", 0));
    if amount < minimum {
        return Err(CoreError::InvalidAction(format!("对垄断公司资助至少 {} 信用币", crate::v2::ledger::fmt_amount(minimum, 3))));
    }
    let corp_id = world
        .corps
        .values()
        .find(|c| c.host_polity_id == polity_id)
        .map(|c| c.id.clone())
        .ok_or_else(|| CoreError::InvalidAction("本国尚未设立国家垄断公司".into()))?;
    let corp_name = world.corps[&corp_id].name.clone();
    let pol_acc = AccountId::Polity(polity_id.to_string());
    let corp_acc = AccountId::Corp(corp_id.clone());
    if world.ledger.balance(&pol_acc).raw() < amount.raw() {
        return Err(CoreError::InvalidAction(format!(
            "国库信用币不足：需要 {}，当前仅有 {}",
            amount.raw() / 1000,
            world.ledger.balance(&pol_acc).raw() / 1000
        )));
    }
    world.ledger.transfer(
        pol_acc,
        corp_acc.clone(),
        amount,
        format!("皇室产业竞争力与纾困注资 ({corp_name})"),
        None,
    )?;
    if let Some(p) = world.polities.get_mut(polity_id) {
        p.last_monthly_expense += amount;
    }

    // Immediately settle unpaid wages and overdue bank debt out of corporate cash (100% SFC-conserved).
    let wages_due = world.corps[&corp_id].wages_payable;
    let mut wages_paid = Milli::ZERO;
    if wages_due.raw() > 0 {
        let pay = wages_due.min(world.ledger.balance(&corp_acc));
        if pay.raw() > 0 {
            world.ledger.transfer(
                corp_acc.clone(),
                AccountId::Households(polity_id.to_string()),
                pay,
                format!("皇室纾困注资清偿历史欠薪 ({corp_name})"),
                None,
            )?;
            wages_paid = pay;
            if let Some(c) = world.corps.get_mut(&corp_id) {
                c.wages_payable = (c.wages_payable - pay).max(Milli::ZERO);
            }
        }
    }

    let corp_seat = crate::v2::types::Seat::Corp {
        corp_id: corp_id.clone(),
    };
    let overdue_before =
        super::banking::view(world, &corp_seat).map_or(Milli::ZERO, |v| v.overdue);
    if overdue_before.raw() > 0 && world.ledger.balance(&corp_acc).raw() > 0 {
        let _ = super::banking::operate(world, &corp_seat, "repay", Milli::ZERO, 0);
    }
    let overdue_after =
        super::banking::view(world, &corp_seat).map_or(Milli::ZERO, |v| v.overdue);

    let recovery_floor = estimate_corp_recovery_cash_floor(world, &world.corps[&corp_id]);
    let cash_after = world.ledger.balance(&corp_acc);
    let mut lifted_receivership = false;
    if let Some(c) = world.corps.get_mut(&corp_id) {
        if c.wages_payable == Milli::ZERO {
            c.distress_months = 0;
        }
        if c.receivership_active
            && c.wages_payable == Milli::ZERO
            && overdue_after == Milli::ZERO
            && cash_after >= recovery_floor
        {
            c.receivership_active = false;
            c.distress_months = 0;
            lifted_receivership = true;
        }
    }

    let mut suffix = String::new();
    if wages_paid.raw() > 0 {
        suffix.push_str(&format!(
            "，即时清偿欠薪 {} 信用币",
            wages_paid.raw() / 1000
        ));
    }
    if lifted_receivership {
        suffix.push_str("，已全额清欠并达复工安全垫，即时解除破产托管！");
    }
    Ok(format!(
        "已向国家垄断公司「{corp_name}」拨付 {} 信用币纾困与产业资助{suffix}",
        amount.raw() / 1000
    ))
}

fn queue_civic_project_internal(
    world: &mut WorldV2,
    polity_id: &str,
    planet_id: &str,
    project: ImperialProjectKind,
    payer: AccountId,
    funded_by: String,
) -> Result<String, CoreError> {
    let spec = imperial_project_spec_with_data(project, world.data());
    let max_civic_q = slot_rule_i64(world.data(), "max_civic_queue", 2).max(1) as usize;
    let step_bp = civic_level_cost_step_bp(project, world.data());
    let (p_name, next_lv, cost_milli) = {
        let pl = world
            .galaxy
            .planets
            .get(planet_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到星球: {planet_id}")))?;
        if pl.owner_polity.as_deref() != Some(polity_id) {
            return Err(CoreError::InvalidAction("只能在本国星球修筑基础设施".into()));
        }
        if pl.stage != ColonizationStage::Operational {
            return Err(CoreError::InvalidAction("殖民尚未完工，无法修筑公共设施".into()));
        }
        if pl.dev.civic_queue.len() >= max_civic_q {
            return Err(CoreError::InvalidAction(format!(
                "本星公共基建队列已满（最多 {max_civic_q} 项）"
            )));
        }
        let cur_lv = civic_project_level(&pl.dev, project);
        let queued_same = pl
            .dev
            .civic_queue
            .iter()
            .filter(|j| j.project == project)
            .count() as u8;
        let target_lv = cur_lv.saturating_add(queued_same).saturating_add(1);
        if target_lv > spec.max_level {
            return Err(CoreError::InvalidAction(format!(
                "「{}」的「{}」已达最高等级 Lv.{}",
                pl.name,
                project.zh_name(),
                spec.max_level
            )));
        }
        let mult_bp = 10_000i64 + ((target_lv as i64 - 1) * step_bp);
        let cost = Milli::from_int(spec.cost_trade).mul_bp(mult_bp);
        (pl.name.clone(), target_lv, cost)
    };

    let (freight_cost, lag_months, _hops_used) = if matches!(payer, AccountId::Polity(_)) {
        let hops = planet_effective_hops_from_capital(world, polity_id, planet_id);
        if hops > 0 {
            let dom = compute_polity_domain_stats(world, polity_id);
            let data_arc = world.data_arc();
            let f_cost = cost_milli
                .mul_bp_floor(direct_rule_build_freight_bp_with_data(&data_arc, hops));
            let pl_sys = world
                .galaxy
                .planets
                .get(planet_id)
                .map(|p| p.system_id.as_str())
                .unwrap_or("");
            let lag = crate::v2::spacetime::direct_rule_approval_lag_months(
                world,
                polity_id,
                pl_sys,
                dom.over_domain as u32,
                dom.direct_limit as u32,
            )
            .min(u32::from(u8::MAX)) as u8;
            (f_cost, lag, hops)
        } else {
            (Milli::ZERO, 0, 0)
        }
    } else {
        (Milli::ZERO, 0, 0)
    };
    let total_cost = cost_milli + freight_cost;
    let total_months = spec.build_months.saturating_add(lag_months);

    let bal = world.ledger.balance(&payer);
    if bal.raw() < total_cost.raw() {
        return Err(CoreError::InvalidAction(format!(
            "信用币不足：修筑「{} Lv.{next_lv}」需 {}（含跨跳运费 {}），当前仅有 {}",
            project.zh_name(),
            total_cost.raw() / 1000,
            freight_cost.raw() / 1000,
            bal.raw() / 1000
        )));
    }

    let job_id = world.ids.alloc("civic");
    super::work_orders::hold(world, &job_id, payer.clone(), AccountId::Households(polity_id.into()),
        total_cost, total_months.into(), format!("公共基建 {p_name}"))?;
    world.ledger.work_funds.get_mut(&job_id).unwrap().freight = freight_cost;
    if matches!(payer, AccountId::Polity(_)) {
        if let Some(p) = world.polities.get_mut(polity_id) {
            p.last_monthly_expense += total_cost;
        }
    }
    if let Some(pl) = world.galaxy.planets.get_mut(planet_id) {
        pl.dev.civic_queue.push(ImperialBuildJob {
            id: job_id,
            project,
            target_level: next_lv,
            months_left: total_months,
            total_months,
            cost_paid: total_cost,
            funded_by,
        });
    }

    let lag_note = if lag_months > 0 || freight_cost.raw() > 0 {
        format!(
            "，含跨跳运费 {}、远程审批延迟 +{} 月",
            freight_cost.raw() / 1000,
            lag_months
        )
    } else {
        String::new()
    };
    Ok(format!(
        "已出资 {} 信用币在「{p_name}」兴建「{} Lv.{next_lv}」（国内企业承建{lag_note}，预计 {total_months} 个月竣工）",
        total_cost.raw() / 1000,
        project.zh_name(),
    ))
}

#[path = "construction.rs"]
mod construction;
pub(super) use construction::{cancel_construction, cancel_wonder, settle_construction, wonder_order};

/// Lord pure-Credit commission of planetary civic infrastructure.
pub fn build_imperial_project(
    world: &mut WorldV2,
    polity_id: &str,
    planet_id: &str,
    project: ImperialProjectKind,
) -> Result<String, CoreError> {
    assert_lord_may_manage_planet(world, polity_id, planet_id)?;
    queue_civic_project_internal(
        world,
        polity_id,
        planet_id,
        project,
        AccountId::Polity(polity_id.to_string()),
        "皇室".to_string(),
    )
}

/// Lord pure-Credit commission of an empire-wide Royal Palace or Interstellar Wonder.
pub fn start_empire_wonder(
    world: &mut WorldV2,
    polity_id: &str,
    wonder: EmpireWonderKind,
) -> Result<String, CoreError> {
    let spec = empire_wonder_spec_with_data(wonder, world.data());
    let cost_milli = Milli::from_int(spec.cost_trade);
    {
        let pol = world
            .polities
            .get(polity_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到政权: {polity_id}")))?;
        if let Some(existing) = pol.wonders.get(&wonder) {
            if existing.completed {
                return Err(CoreError::InvalidAction(format!(
                    "「{}」已建成竣工，无需重复修建",
                    wonder.zh_name()
                )));
            }
            return Err(CoreError::InvalidAction(format!(
                "「{}」正在施工中（剩余 {} 个月）",
                wonder.zh_name(),
                existing.months_left
            )));
        }
    }
    let pol_acc = AccountId::Polity(polity_id.to_string());
    let bal = world.ledger.balance(&pol_acc);
    if bal.raw() < cost_milli.raw() {
        return Err(CoreError::InvalidAction(format!(
            "国库信用币不足：兴建「{}」需 {}，当前仅有 {}",
            wonder.zh_name(),
            spec.cost_trade,
            bal.raw() / 1000
        )));
    }

    let id = wonder_order(polity_id, wonder);
    super::work_orders::hold(world, &id, pol_acc, AccountId::Households(polity_id.into()),
        cost_milli, spec.build_months.into(), format!("奇观施工 {}",wonder.zh_name()))?;
    if let Some(pol) = world.polities.get_mut(polity_id) {
        pol.last_monthly_expense += cost_milli;
        pol.wonders.insert(
            wonder,
            WonderProgress {
                kind: wonder,
                completed: false,
                months_left: spec.build_months,
                total_months: spec.build_months,
                cost_paid: cost_milli,
            },
        );
    }

    Ok(format!(
        "已出资 {} 信用币敕建皇室工程「{}」（国内企业联合承建，预计 {} 个月竣工）",
        spec.cost_trade,
        wonder.zh_name(),
        spec.build_months
    ))
}

// ============================= Monthly Domestic 8-Sector Corporate & Fiscal Economy =============================

/// Monthly Pure-Credit Fiscal & 8-Sector Competitive Corporate Economy Engine:
/// Delegates to the zero-cycle continuous-endowment competitive market engine (`corporate_market.rs`),
/// followed by authoritative single-source tax collection in `governance.rs` and post-tax
/// dividends / material-funded CapEx / cross-planet M&A in `corporate_market::settle_post_tax_dividends_capex_and_ma`.
pub fn settle_planetary_economy_month(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    crate::v2::corporate_market::settle_competitive_corporate_month(world)
}

// ============================= Unified Local Autonomous DevelopmentPlanner =============================

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LocalPlannerOutcome {
    pub maintenance_spent: Milli,
    pub districts_queued: u32,
    pub buildings_queued: u32,
    pub civic_queued: u32,
    pub firms_subsidized: u32,
    pub governor_kickback_skimmed: Milli,
    pub total_productive_spent: Milli,
    pub action_logs: Vec<String>,
}

fn count_planned_or_built_district(dev: &PlanetDevelopment, kind: PlanetDistrictKind) -> i64 {
    let built = dev.districts.get(&kind).copied().unwrap_or(0) as i64;
    let queued = dev
        .queue
        .iter()
        .filter(|j| j.target == PlanetBuildTarget::District { district: kind })
        .count() as i64;
    built + queued
}

fn has_planned_or_built_building(dev: &PlanetDevelopment, kind: PlanetBuildingKind) -> bool {
    count_building(dev, kind) > 0
        || dev
            .queue
            .iter()
            .any(|j| j.target == PlanetBuildTarget::Building { building: kind })
}

#[derive(Debug, Clone, Copy)]
struct LocalDevPolicyHint {
    is_feudal: bool,
    invest_budget_bp: i64,
    prefer_academy: bool,
    prefer_fortress: bool,
    prefer_hitech: bool,
    recommended_focus: Option<PlanetDevFocus>,
}

fn parse_lua_dev_focus(raw: &str) -> (PlanetDevFocus, bool) {
    match raw.trim() {
        "agriculture" | "trade_hub" | "civic" => (PlanetDevFocus::Civic, false),
        "high_tech" => (PlanetDevFocus::Industry, true),
        "heavy_industry" | "industry" => (PlanetDevFocus::Industry, false),
        "extraction" => (PlanetDevFocus::Extraction, false),
        "fortress" => (PlanetDevFocus::Fortress, false),
        _ => (PlanetDevFocus::Balanced, false),
    }
}

/// Evaluate `governance/vassal_governor.lua::evaluate_planet_plan` directly (zero duplicate Rust fallback!).
#[allow(clippy::too_many_arguments)]
fn build_local_dev_policy_hint_ctx(
    world: &WorldV2,
    polity_id: &str,
    planet: &PlanetNode,
    is_feudal: bool,
    retention_bp: i64,
    cash: Milli,
    loyal: bool,
) -> serde_json::Value {
    let academy_level = civic_project_level(&planet.dev, ImperialProjectKind::ImperialAcademy);
    let at_war = world.polities.get(polity_id).is_some_and(|p| {
        p.diplomacy
            .values()
            .any(|d| matches!(d, crate::v2::types::DiplomaticState::War { .. }))
    });
    let has_unrest = !loyal
        || planet.dev.economy.employment_bp < 8_000
        || world.governance.planets.get(&planet.id).is_some_and(|r| {
            r.blockade_hysteresis_months > 0 || r.turnover_penalty_months > 0
        });
    let min_prod = planet
        .dev
        .economy
        .production
        .get("minerals")
        .copied()
        .unwrap_or(Milli::ZERO)
        .raw();
    let min_cons = planet
        .dev
        .economy
        .consumption
        .get("minerals")
        .copied()
        .unwrap_or(Milli::ZERO)
        .raw();
    let mineral_shortage_bp: i64 = if min_cons > min_prod && min_cons > 0 {
        (((min_cons - min_prod) * 10_000) / min_cons).clamp(0, 10_000)
    } else if planet
        .dev
        .economy
        .shortage_tags
        .iter()
        .any(|t| t.contains("矿"))
    {
        3_000
    } else {
        0
    };
    let food_prod = planet
        .dev
        .economy
        .production
        .get("food")
        .copied()
        .unwrap_or(Milli::ZERO)
        .raw();
    let food_cons = planet
        .dev
        .economy
        .consumption
        .get("food")
        .copied()
        .unwrap_or(Milli::ZERO)
        .raw();
    let food_shortage_bp: i64 = if planet.dev.economy.net_food.raw() < 0 && food_cons > 0 {
        (((-planet.dev.economy.net_food.raw()) * 10_000) / food_cons).clamp(0, 10_000)
    } else if food_cons > food_prod && food_cons > 0 {
        (((food_cons - food_prod) * 10_000) / food_cons).clamp(0, 10_000)
    } else if planet
        .dev
        .economy
        .shortage_tags
        .iter()
        .any(|t| t.contains("粮"))
    {
        3_000
    } else {
        0
    };

    let soc_fx = crate::v2::society::effects::authoritative_polity_effects(world, polity_id);
    serde_json::json!({
        "is_feudal": is_feudal,
        "retention_bp": retention_bp.clamp(0, 10_000),
        "cash_milli": cash.raw(),
        "population": planet.population,
        "infra_score_bp": planet.infra_score_bp as i64,
        "academy_level": academy_level as i64,
        "at_war": at_war,
        "has_unrest": has_unrest,
        "mineral_shortage_bp": mineral_shortage_bp,
        "food_shortage_bp": food_shortage_bp,
        "savings_bp": soc_fx.hooks.savings_bp,
        "risk_tolerance_bp": soc_fx.theta_bp[5],
    })
}

fn parse_local_dev_policy_hint(is_feudal: bool, val: &serde_json::Value) -> LocalDevPolicyHint {
    let (rec_focus, lua_hitech_focus) = val
        .get("recommended_focus")
        .and_then(|v| v.as_str())
        .map(parse_lua_dev_focus)
        .map(|(f, ht)| (Some(f), ht))
        .unwrap_or((None, false));
    let invest_budget_bp = val
        .get("invest_budget_bp")
        .and_then(|v| v.as_i64())
        .unwrap_or(5_500)
        .clamp(1_500, 8_500);
    let prefer_academy = val
        .get("prefer_academy")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let prefer_fortress = val
        .get("prefer_fortress")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let prefer_hitech = lua_hitech_focus
        || val
            .get("prefer_hitech")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);

    LocalDevPolicyHint {
        is_feudal,
        invest_budget_bp,
        prefer_academy,
        prefer_fortress,
        prefer_hitech,
        recommended_focus: rec_focus,
    }
}

#[allow(clippy::too_many_arguments)]
fn build_local_dev_policy_hint_with_data(
    world: &WorldV2,
    data: &Arc<CompiledV2Data>,
    polity_id: &str,
    planet: &PlanetNode,
    is_feudal: bool,
    retention_bp: i64,
    cash: Milli,
    loyal: bool,
) -> Result<LocalDevPolicyHint, CoreError> {
    let ctx = build_local_dev_policy_hint_ctx(
        world,
        polity_id,
        planet,
        is_feudal,
        retention_bp,
        cash,
        loyal,
    );
    let val = eval_data_lua_policy(
        data,
        "governance/vassal_governor.lua",
        "evaluate_planet_plan",
        &ctx,
    )?;
    Ok(parse_local_dev_policy_hint(is_feudal, &val))
}

#[allow(clippy::too_many_arguments)]
fn build_local_dev_policy_hint(
    world: &WorldV2,
    polity_id: &str,
    planet: &PlanetNode,
    is_feudal: bool,
    retention_bp: i64,
    cash: Milli,
    loyal: bool,
    host: Option<&mut dyn crate::v2::policy_host::PolicyHost>,
) -> Result<LocalDevPolicyHint, CoreError> {
    let ctx = build_local_dev_policy_hint_ctx(
        world,
        polity_id,
        planet,
        is_feudal,
        retention_bp,
        cash,
        loyal,
    );
    let val = if let Some(policy_host) = host {
        match policy_host.eval_json_policy(
            "governance/vassal_governor.lua",
            "evaluate_planet_plan",
            &ctx,
        )? {
            Some(v) => v,
            None => eval_world_lua_policy(
                world,
                "governance/vassal_governor.lua",
                "evaluate_planet_plan",
                &ctx,
            )?,
        }
    } else {
        eval_world_lua_policy(
            world,
            "governance/vassal_governor.lua",
            "evaluate_planet_plan",
            &ctx,
        )?
    };
    Ok(parse_local_dev_policy_hint(is_feudal, &val))
}

#[derive(Clone, Debug)]
struct AutonomousDevChoice {
    working_reserve: Milli,
    maint_min: Milli,
    maint_max: Milli,
    maint_milli_per_bp: i64,
    maint_min_gain_bp: u32,
    chosen_district: PlanetDistrictKind,
    chosen_building: Option<PlanetBuildingKind>,
    want_building: bool,
    chosen_civic: Option<(ImperialProjectKind, Milli)>,
    civic_dist_buffer: Milli,
    firm_subsidy: Milli,
    subsidy_dist_buffer_growing: Milli,
    subsidy_dist_buffer_full: Milli,
}

fn evaluate_autonomous_dev_lua(
    world: &WorldV2,
    polity_id: &str,
    planet: &PlanetNode,
    policy: LocalDevPolicyHint,
    loyal: bool,
    shield_on: bool,
) -> Result<AutonomousDevChoice, CoreError> {
    evaluate_autonomous_dev_lua_with_data(
        world,
        &world.data_arc(),
        polity_id,
        planet,
        policy,
        loyal,
        shield_on,
    )
}

fn evaluate_autonomous_dev_lua_with_data(
    world: &WorldV2,
    data: &Arc<CompiledV2Data>,
    polity_id: &str,
    planet: &PlanetNode,
    policy: LocalDevPolicyHint,
    loyal: bool,
    shield_on: bool,
) -> Result<AutonomousDevChoice, CoreError> {
    let built_housing: i64 = PlanetDistrictKind::ALL
        .iter()
        .map(|&dk| {
            count_planned_or_built_district(&planet.dev, dk)
                * district_spec_with_data(dk, data).housing_persons
        })
        .sum();
    let pop_persons = planet.population.max(0) * crate::v2::types::PERSONS_PER_POP;
    let city_cnt = count_planned_or_built_district(&planet.dev, PlanetDistrictKind::City);
    let mining_cnt = count_planned_or_built_district(&planet.dev, PlanetDistrictKind::Mining);
    let energy_cnt = count_planned_or_built_district(&planet.dev, PlanetDistrictKind::Energy);
    let agri_cnt = count_planned_or_built_district(&planet.dev, PlanetDistrictKind::Agri);
    let total_used = used_districts(&planet.dev);
    let used_bldg = used_building_slots(&planet.dev);
    let max_bldg = max_building_slots_with_data(&planet.dev, data);

    let mut min_deps = 0i64;
    let mut en_deps = 0i64;
    let mut food_deps = 0i64;
    let mut has_gas_dep = false;
    for did in &planet.deposits {
        if let Some(dep) = world.galaxy.deposits.get(did) {
            match dep.resource_id.as_str() {
                "minerals" => min_deps += 1,
                "energy" => en_deps += 1,
                "food" => food_deps += 1,
                "rare_gas" => has_gas_dep = true,
                _ => {}
            }
        }
    }
    let price_prem = |res: &str| -> i64 {
        let cur = vic3_economy::domestic_price(world, polity_id, res).raw();
        let base = vic3_economy::default_base_price_with_data(data, res).raw().max(1);
        (((cur - base) * 10_000) / base) / 2
    };

    let mut civic_next_levels = serde_json::Map::new();
    for pk in ImperialProjectKind::ALL {
        let cur = civic_project_level(&planet.dev, pk);
        let queued = planet
            .dev
            .civic_queue
            .iter()
            .filter(|j| j.project == pk)
            .count() as u8;
        let next_lv = cur.saturating_add(queued).saturating_add(1);
        civic_next_levels.insert(
            civic_project_key(pk).to_string(),
            serde_json::json!(next_lv),
        );
    }

    let ctx = serde_json::json!({
        "is_feudal": policy.is_feudal,
        "loyal": loyal,
        "shield_on": shield_on,
        "pop_persons": pop_persons,
        "built_housing": built_housing,
        "city_cnt": city_cnt,
        "mining_cnt": mining_cnt,
        "energy_cnt": energy_cnt,
        "agri_cnt": agri_cnt,
        "used_districts": total_used,
        "max_districts": planet.dev.max_districts,
        "used_building_slots": used_bldg,
        "max_building_slots": max_bldg,
        "built_buildings_len": planet.dev.buildings.len(),
        "focus": focus_key(planet.dev.focus),
        "net_energy_milli": planet.dev.economy.net_energy.raw(),
        "net_food_milli": planet.dev.economy.net_food.raw(),
        "has_energy_shortage": planet.dev.economy.shortage_tags.iter().any(|t| t.contains("电")),
        "has_food_shortage": planet.dev.economy.shortage_tags.iter().any(|t| t.contains("粮")),
        "mineral_grade_bp": planet.endowment.mineral_grade_bp,
        "energy_grade_bp": planet.endowment.energy_grade_bp,
        "agri_grade_bp": planet.endowment.agri_grade_bp,
        "rare_gas_grade_bp": planet.endowment.rare_gas_grade_bp,
        "min_deps": min_deps,
        "en_deps": en_deps,
        "food_deps": food_deps,
        "has_gas_dep": has_gas_dep,
        "price_prem_minerals": price_prem("minerals"),
        "price_prem_energy": price_prem("energy"),
        "price_prem_food": price_prem("food"),
        "infra_score_bp": planet.infra_score_bp,
        "prefer_hitech": policy.prefer_hitech,
        "prefer_academy": policy.prefer_academy,
        "prefer_fortress": policy.prefer_fortress,
        "has_gas_harvester": has_planned_or_built_building(&planet.dev, PlanetBuildingKind::GasHarvester),
        "has_alloy_foundry": has_planned_or_built_building(&planet.dev, PlanetBuildingKind::AlloyFoundry),
        "has_hi_tech_fab": has_planned_or_built_building(&planet.dev, PlanetBuildingKind::HiTechFab),
        "has_consumer_plant": has_planned_or_built_building(&planet.dev, PlanetBuildingKind::ConsumerPlant),
        "has_luxury_atelier": has_planned_or_built_building(&planet.dev, PlanetBuildingKind::LuxuryAtelier),
        "civic_next_levels": civic_next_levels,
    });

    let val = eval_data_lua_policy(
        data,
        "governance/vassal_governor.lua",
        "choose_autonomous_development",
        &ctx,
    )?;

    let chosen_district = val
        .get("chosen_district")
        .and_then(|v| v.as_str())
        .map(district_from_key)
        .unwrap_or(PlanetDistrictKind::City);
    let chosen_building = val
        .get("chosen_building")
        .and_then(|v| v.as_str())
        .and_then(building_from_key);
    let want_building = val
        .get("want_building")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let civic_cost = Milli(
        val.get("civic_cost_milli")
            .and_then(|v| v.as_i64())
            .unwrap_or(0),
    );
    let chosen_civic = val
        .get("chosen_civic_project")
        .and_then(|v| v.as_str())
        .and_then(civic_project_from_key)
        .map(|pk| (pk, civic_cost));

    Ok(AutonomousDevChoice {
        working_reserve: Milli(
            val.get("working_reserve_milli")
                .and_then(|v| v.as_i64())
                .unwrap_or(180_000),
        ),
        maint_min: Milli(
            val.get("maint_min_milli")
                .and_then(|v| v.as_i64())
                .unwrap_or(25_000),
        ),
        maint_max: Milli(
            val.get("maint_max_milli")
                .and_then(|v| v.as_i64())
                .unwrap_or(40_000),
        ),
        maint_milli_per_bp: val
            .get("maint_milli_per_bp")
            .and_then(|v| v.as_i64())
            .unwrap_or(500)
            .max(1),
        maint_min_gain_bp: val
            .get("maint_min_gain_bp")
            .and_then(|v| v.as_u64())
            .unwrap_or(20) as u32,
        chosen_district,
        chosen_building,
        want_building,
        chosen_civic,
        civic_dist_buffer: Milli(
            val.get("civic_dist_buffer_milli")
                .and_then(|v| v.as_i64())
                .unwrap_or(90_000),
        ),
        firm_subsidy: Milli(
            val.get("firm_subsidy_milli")
                .and_then(|v| v.as_i64())
                .unwrap_or(140_000),
        ),
        subsidy_dist_buffer_growing: Milli(
            val.get("subsidy_dist_buffer_growing_milli")
                .and_then(|v| v.as_i64())
                .unwrap_or(180_000),
        ),
        subsidy_dist_buffer_full: Milli(
            val.get("subsidy_dist_buffer_full_milli")
                .and_then(|v| v.as_i64())
                .unwrap_or(60_000),
        ),
    })
}

/// Shared monthly autonomous `DevelopmentPlanner` used identically by BOTH `FeudalFief`
/// (`AccountId::NobleHouse(hid)`) and `AppointedGov` (`AccountId::LocalAdmin(pid)`):
/// 1. Keep working maintenance reserve & fund public infra repair if below baseline;
/// 2. Autonomously expand planetary `districts` (`4/12` -> `max_districts`) + unlocked industrial buildings;
/// 3. Queue civic / starport infrastructure (`OrbitalTradeHub`, `PlanetaryLogisticsGrid`, `AdminSpire`, etc.);
/// 4. Subsidize bottleneck `DomesticFirm` expansion.
///
/// Zero double-multiplication by `local_retention_bp`: `local_retention_bp` naturally governs
/// `LocalAdmin` cash inflow, while greedy governors skim an auditable procurement kickback into
/// `AccountId::GovernorEstate(gov_id)` rather than freezing construction.
pub fn run_local_development_planner(
    world: &mut WorldV2,
    polity_id: &str,
    planet_id: &str,
    fund_account: AccountId,
    ruler_label: &str,
    loyal: bool,
    kickback_gov: Option<(&str, i64)>,
) -> Result<LocalPlannerOutcome, CoreError> {
    let Some(pl0) = world.galaxy.planets.get(planet_id).cloned() else {
        return Ok(LocalPlannerOutcome::default());
    };
    let is_feudal = matches!(fund_account, AccountId::NobleHouse(_));
    let retention_bp = world
        .governance
        .planets
        .get(planet_id)
        .map(|r| match r.governance {
            PlanetGovernance::FeudalFief { due_bp, .. } => 10_000i64 - i64::from(due_bp),
            PlanetGovernance::AppointedGov {
                local_retention_bp, ..
            } => i64::from(local_retention_bp),
            _ => {
                if is_feudal {
                    10_000i64 - i64::from(world.data().vassal_governor.default_new_fief_due_bp)
                } else {
                    3_500
                }
            }
        })
        .unwrap_or(if is_feudal {
            10_000i64 - i64::from(world.data().vassal_governor.default_new_fief_due_bp)
        } else {
            3_500
        });
    let cash = world.ledger.balance(&fund_account);
    let policy = build_local_dev_policy_hint(
        world,
        polity_id,
        &pl0,
        is_feudal,
        retention_bp,
        cash,
        loyal,
        None,
    )?;
    run_local_development_planner_with_policy(
        world,
        polity_id,
        planet_id,
        fund_account,
        ruler_label,
        loyal,
        kickback_gov,
        policy,
    )
}

#[derive(Clone, Debug)]
struct PrecomputedChoiceEntry {
    infra_score_bp: u32,
    queue_targets: Vec<PlanetBuildTarget>,
    civic_projects: Vec<ImperialProjectKind>,
    shield_on: bool,
    choice: AutonomousDevChoice,
}

impl PrecomputedChoiceEntry {
    fn capture(pl: &PlanetNode, shield_on: bool, choice: AutonomousDevChoice) -> Self {
        Self {
            infra_score_bp: pl.infra_score_bp,
            queue_targets: pl.dev.queue.iter().map(|j| j.target).collect(),
            civic_projects: pl.dev.civic_queue.iter().map(|j| j.project).collect(),
            shield_on,
            choice,
        }
    }

    fn matches(&self, pl: &PlanetNode, shield_on: bool) -> bool {
        self.infra_score_bp == pl.infra_score_bp
            && self.shield_on == shield_on
            && self.queue_targets.len() == pl.dev.queue.len()
            && self.civic_projects.len() == pl.dev.civic_queue.len()
            && self
                .queue_targets
                .iter()
                .zip(pl.dev.queue.iter())
                .all(|(t, j)| *t == j.target)
            && self
                .civic_projects
                .iter()
                .zip(pl.dev.civic_queue.iter())
                .all(|(p, j)| *p == j.project)
    }
}

#[allow(clippy::too_many_arguments)]
fn precompute_planner_choices_parallel(
    world: &WorldV2,
    data: &Arc<CompiledV2Data>,
    polity_id: &str,
    pl_sim: &mut PlanetNode,
    initial_cash: Milli,
    policy: LocalDevPolicyHint,
    loyal: bool,
    shield_on: bool,
    kickback_bp: i64,
) -> Result<VecDeque<PrecomputedChoiceEntry>, CoreError> {
    let mut choices = VecDeque::new();
    let init_choice = evaluate_autonomous_dev_lua_with_data(
        world, data, polity_id, pl_sim, policy, loyal, shield_on,
    )?;
    choices.push_back(PrecomputedChoiceEntry::capture(
        pl_sim,
        shield_on,
        init_choice.clone(),
    ));
    let mut cur_choice = init_choice;
    let mut choice_dirty = false;
    let working_reserve = cur_choice.working_reserve;
    let monthly_invest_budget = initial_cash
        .mul_bp(policy.invest_budget_bp.clamp(1_500, 10_000))
        .min((initial_cash - working_reserve).max(Milli::ZERO));
    let mut sim_cash = initial_cash;
    let mut sim_spent = Milli::ZERO;
    let rem_budget = |spent: Milli| -> Milli { (monthly_invest_budget - spent).max(Milli::ZERO) };
    let kickback_for = |cost: Milli| -> (Milli, Milli) {
        if kickback_bp > 0 {
            let kb = cost.mul_bp_floor(kickback_bp);
            (cost + kb, kb)
        } else {
            (cost, Milli::ZERO)
        }
    };

    if pl_sim.infra_score_bp < 10_000 {
        let avail = (sim_cash - working_reserve)
            .max(Milli::ZERO)
            .min(rem_budget(sim_spent));
        if avail >= cur_choice.maint_min {
            let maint = avail.min(cur_choice.maint_max);
            sim_cash -= maint;
            sim_spent += maint;
            let gain = ((maint.raw() / cur_choice.maint_milli_per_bp) as u32)
                .max(cur_choice.maint_min_gain_bp);
            pl_sim.infra_score_bp = (pl_sim.infra_score_bp + gain).min(10_000);
            choice_dirty = true;
        }
    }

    let max_q = slot_rule_i64(data, "max_district_queue", 3).max(1) as usize;
    loop {
        if pl_sim.dev.queue.len() >= 2 {
            break;
        }
        if choice_dirty {
            cur_choice = evaluate_autonomous_dev_lua_with_data(
                world, data, polity_id, pl_sim, policy, loyal, shield_on,
            )?;
            choices.push_back(PrecomputedChoiceEntry::capture(
                pl_sim,
                shield_on,
                cur_choice.clone(),
            ));
            choice_dirty = false;
        }
        let u_dist = used_districts(&pl_sim.dev);
        if cur_choice.want_building {
            let Some(bkind) = cur_choice.chosen_building else {
                break;
            };
            let bcost = Milli::from_int(building_spec_with_data(bkind, data).cost_trade);
            let (need_tot, kb) = kickback_for(bcost);
            let avail = (sim_cash - working_reserve)
                .max(Milli::ZERO)
                .min(rem_budget(sim_spent));
            if avail < need_tot {
                break;
            }
            let can_queue = pl_sim.dev.queue.len() < max_q
                && used_building_slots(&pl_sim.dev)
                    < max_building_slots_with_data(&pl_sim.dev, data)
                && !(bkind == PlanetBuildingKind::AdminSpire
                    && (count_building(&pl_sim.dev, PlanetBuildingKind::AdminSpire) > 0
                        || pl_sim.dev.queue.iter().any(|j| {
                            j.target
                                == PlanetBuildTarget::Building {
                                    building: PlanetBuildingKind::AdminSpire,
                                }
                        })))
                && sim_cash >= bcost;
            if can_queue {
                sim_cash -= bcost;
                let actual_kb = if kb.raw() > 0 {
                    kb.min(sim_cash)
                } else {
                    Milli::ZERO
                };
                sim_cash -= actual_kb;
                sim_spent += bcost + actual_kb;
                pl_sim.dev.queue.push(PlanetBuildJob {
                    id: String::new(),
                    target: PlanetBuildTarget::Building { building: bkind },
                    months_left: 1,
                    total_months: 1,
                    cost_paid: bcost,
                    funded_by: String::new(),
                });
                choice_dirty = true;
                continue;
            }
            break;
        }
        if u_dist < pl_sim.dev.max_districts {
            let dkind = cur_choice.chosen_district;
            let dcost = Milli::from_int(district_spec_with_data(dkind, data).cost_trade);
            let (need_tot, kb) = kickback_for(dcost);
            let avail = (sim_cash - working_reserve)
                .max(Milli::ZERO)
                .min(rem_budget(sim_spent));
            if avail < need_tot {
                break;
            }
            let can_queue = pl_sim.dev.queue.len() < max_q && sim_cash >= dcost;
            if can_queue {
                sim_cash -= dcost;
                let actual_kb = if kb.raw() > 0 {
                    kb.min(sim_cash)
                } else {
                    Milli::ZERO
                };
                sim_cash -= actual_kb;
                sim_spent += dcost + actual_kb;
                pl_sim.dev.queue.push(PlanetBuildJob {
                    id: String::new(),
                    target: PlanetBuildTarget::District { district: dkind },
                    months_left: 1,
                    total_months: 1,
                    cost_paid: dcost,
                    funded_by: String::new(),
                });
                choice_dirty = true;
                continue;
            }
        }
        break;
    }

    if used_districts(&pl_sim.dev) < pl_sim.dev.max_districts && pl_sim.dev.queue.is_empty() {
        return Ok(choices);
    }

    if pl_sim.dev.civic_queue.is_empty() {
        if choice_dirty {
            cur_choice = evaluate_autonomous_dev_lua_with_data(
                world, data, polity_id, pl_sim, policy, loyal, shield_on,
            )?;
            choices.push_back(PrecomputedChoiceEntry::capture(
                pl_sim,
                shield_on,
                cur_choice.clone(),
            ));
            choice_dirty = false;
        }
        if let Some((proj, ccost)) = cur_choice.chosen_civic {
            let (need_tot, _) = kickback_for(ccost);
            let next_dist_buf = if used_districts(&pl_sim.dev) < pl_sim.dev.max_districts {
                cur_choice.civic_dist_buffer
            } else {
                Milli::ZERO
            };
            let avail = (sim_cash - working_reserve - next_dist_buf)
                .max(Milli::ZERO)
                .min(rem_budget(sim_spent));
            if avail >= need_tot {
                let spec = imperial_project_spec_with_data(proj, data);
                let max_civic_q = slot_rule_i64(data, "max_civic_queue", 2).max(1) as usize;
                let step_bp = civic_level_cost_step_bp(proj, data);
                let cur_lv = civic_project_level(&pl_sim.dev, proj);
                let queued_same = pl_sim
                    .dev
                    .civic_queue
                    .iter()
                    .filter(|j| j.project == proj)
                    .count() as u8;
                let target_lv = cur_lv.saturating_add(queued_same).saturating_add(1);
                let mult_bp = 10_000i64 + ((target_lv as i64 - 1) * step_bp);
                let real_cost = Milli::from_int(spec.cost_trade).mul_bp(mult_bp);
                if pl_sim.dev.civic_queue.len() < max_civic_q
                    && target_lv <= spec.max_level
                    && sim_cash.raw() >= real_cost.raw()
                {
                    pl_sim.dev.civic_queue.push(ImperialBuildJob {
                        id: String::new(),
                        project: proj,
                        target_level: target_lv,
                        months_left: 1,
                        total_months: 1,
                        cost_paid: real_cost,
                        funded_by: String::new(),
                    });
                    choice_dirty = true;
                }
            }
        }
    }

    if loyal && choice_dirty {
        let after_choice = evaluate_autonomous_dev_lua_with_data(
            world, data, polity_id, pl_sim, policy, loyal, shield_on,
        )?;
        choices.push_back(PrecomputedChoiceEntry::capture(
            pl_sim,
            shield_on,
            after_choice,
        ));
    }

    Ok(choices)
}

#[allow(clippy::too_many_arguments)]
fn run_local_development_planner_with_policy(
    world: &mut WorldV2,
    polity_id: &str,
    planet_id: &str,
    fund_account: AccountId,
    ruler_label: &str,
    loyal: bool,
    kickback_gov: Option<(&str, i64)>,
    policy: LocalDevPolicyHint,
) -> Result<LocalPlannerOutcome, CoreError> {
    run_local_development_planner_with_policy_and_init(
        world,
        polity_id,
        planet_id,
        fund_account,
        ruler_label,
        loyal,
        kickback_gov,
        policy,
        VecDeque::new(),
    )
}

#[allow(clippy::too_many_arguments)]
fn take_or_eval_autonomous_dev_choice(
    world: &WorldV2,
    polity_id: &str,
    planet: &PlanetNode,
    policy: LocalDevPolicyHint,
    loyal: bool,
    shield_on: bool,
    pre_choices: &mut VecDeque<PrecomputedChoiceEntry>,
) -> Result<AutonomousDevChoice, CoreError> {
    if pre_choices
        .front()
        .is_some_and(|entry| entry.matches(planet, shield_on))
    {
        return Ok(pre_choices.pop_front().expect("checked front").choice);
    }
    pre_choices.clear();
    evaluate_autonomous_dev_lua(world, polity_id, planet, policy, loyal, shield_on)
}

#[allow(clippy::too_many_arguments)]
fn run_local_development_planner_with_policy_and_init(
    world: &mut WorldV2,
    polity_id: &str,
    planet_id: &str,
    fund_account: AccountId,
    ruler_label: &str,
    loyal: bool,
    kickback_gov: Option<(&str, i64)>,
    policy: LocalDevPolicyHint,
    mut pre_choices: VecDeque<PrecomputedChoiceEntry>,
) -> Result<LocalPlannerOutcome, CoreError> {
    let mut out = LocalPlannerOutcome::default();
    let (pl0_name, pl0_infra_bp, pl0_shield_until) = {
        let Some(pl0) = world.galaxy.planets.get(planet_id) else {
            return Ok(out);
        };
        if pl0.stage != ColonizationStage::Operational
            || pl0.owner_polity.as_deref() != Some(polity_id)
        {
            return Ok(out);
        }
        (
            pl0.name.clone(),
            pl0.infra_score_bp,
            pl0.dev.industry_policy.anti_takeover_until_month,
        )
    };
    let is_cap = world
        .polities
        .get(polity_id)
        .is_some_and(|p| p.capital_planet_id == planet_id);
    crate::v2::corporate_market::ensure_planet_firms_funded(
        world, polity_id, planet_id, is_cap, false,
    )?;

    let now_month = world.clock.month_index() as u64;
    let shield_on = pl0_shield_until > now_month;
    let mut cur_choice = {
        let Some(pl_ready) = world.galaxy.planets.get(planet_id) else {
            return Ok(out);
        };
        take_or_eval_autonomous_dev_choice(
            world,
            polity_id,
            pl_ready,
            policy,
            loyal,
            shield_on,
            &mut pre_choices,
        )?
    };
    let mut choice_dirty = false;
    let working_reserve = cur_choice.working_reserve;
    let initial_cash = world.ledger.balance(&fund_account);
    let monthly_invest_budget = initial_cash
        .mul_bp(policy.invest_budget_bp.clamp(1_500, 10_000))
        .min((initial_cash - working_reserve).max(Milli::ZERO));
    let rem_budget = |o: &LocalPlannerOutcome| -> Milli {
        (monthly_invest_budget - (o.total_productive_spent + o.governor_kickback_skimmed))
            .max(Milli::ZERO)
    };

    let kickback_for = |cost: Milli| -> (Milli, Milli) {
        if let Some((_, kb_bp)) = kickback_gov {
            if kb_bp > 0 {
                let kb = cost.mul_bp_floor(kb_bp);
                return (cost + kb, kb);
            }
        }
        (cost, Milli::ZERO)
    };
    let settle_kickback =
        |w: &mut WorldV2, acct: &AccountId, kb: Milli, out_ref: &mut LocalPlannerOutcome| -> Result<(), CoreError> {
            if kb.raw() > 0 {
                if let Some((gid, _)) = kickback_gov {
                    let actual_kb = kb.min(w.ledger.balance(acct));
                    if actual_kb.raw() > 0 {
                        w.ledger.transfer(
                            acct.clone(),
                            AccountId::GovernorEstate(gid.to_string()),
                            actual_kb,
                            format!("总督工程发包暗扣 ({planet_id})"),
                            None,
                        )?;
                        if let Some(g) = w.governance.governors.get_mut(gid) {
                            g.last_month_skim += actual_kb;
                            g.cumulative_skim += actual_kb;
                        }
                        out_ref.governor_kickback_skimmed += actual_kb;
                    }
                }
            }
            Ok(())
        };

    // Priority ①: Keep working maintenance reserve & fund public infra repair when below baseline (10_000 bp)
    if pl0_infra_bp < 10_000 {
        let avail = (world.ledger.balance(&fund_account) - working_reserve)
            .max(Milli::ZERO)
            .min(rem_budget(&out));
        if avail >= cur_choice.maint_min {
            let maint = avail.min(cur_choice.maint_max);
            world.ledger.transfer(
                fund_account.clone(),
                AccountId::Households(polity_id.to_string()),
                maint,
                format!("地方公共设施维护 ({pl0_name})"),
                None,
            )?;
            if let Some(pl) = world.galaxy.planets.get_mut(planet_id) {
                let gain = ((maint.raw() / cur_choice.maint_milli_per_bp) as u32)
                    .max(cur_choice.maint_min_gain_bp);
                pl.infra_score_bp = (pl.infra_score_bp + gain).min(10_000);
            }
            choice_dirty = true;
            out.maintenance_spent += maint;
            out.total_productive_spent += maint;
        }
    }

    // Priority ②: Autonomously expand planetary `districts` (`4/12` -> `max_districts`) + industrial buildings via Lua
    loop {
        let (u_dist, max_districts) = {
            let Some(pl_cur) = world.galaxy.planets.get(planet_id) else {
                break;
            };
            if pl_cur.dev.queue.len() >= 2 {
                break;
            }
            if choice_dirty {
                cur_choice = take_or_eval_autonomous_dev_choice(
                    world,
                    polity_id,
                    pl_cur,
                    policy,
                    loyal,
                    shield_on,
                    &mut pre_choices,
                )?;
                choice_dirty = false;
            }
            (used_districts(&pl_cur.dev), pl_cur.dev.max_districts)
        };

        if cur_choice.want_building {
            let Some(bkind) = cur_choice.chosen_building else {
                break;
            };
            let bcost = Milli::from_int(building_spec_with_data(bkind, world.data()).cost_trade);
            let (need_tot, kb) = kickback_for(bcost);
            let avail = (world.ledger.balance(&fund_account) - working_reserve)
                .max(Milli::ZERO)
                .min(rem_budget(&out));
            if avail < need_tot {
                break;
            }
            if queue_build_internal(
                world,
                polity_id,
                planet_id,
                PlanetBuildTarget::Building { building: bkind },
                fund_account.clone(),
                ruler_label.to_string(),
            )
            .is_ok()
            {
                choice_dirty = true;
                settle_kickback(world, &fund_account, kb, &mut out)?;
                out.buildings_queued += 1;
                out.total_productive_spent += bcost;
                out.action_logs.push(format!(
                    "🏗 {ruler_label}自主扩建「{}」（{pl0_name}）",
                    bkind.zh_name(),
                ));
                continue;
            }
            break;
        }

        if u_dist < max_districts {
            let dkind = cur_choice.chosen_district;
            let dcost = Milli::from_int(district_spec_with_data(dkind, world.data()).cost_trade);
            let (need_tot, kb) = kickback_for(dcost);
            let avail = (world.ledger.balance(&fund_account) - working_reserve)
                .max(Milli::ZERO)
                .min(rem_budget(&out));
            if avail < need_tot {
                break;
            }
            if queue_build_internal(
                world,
                polity_id,
                planet_id,
                PlanetBuildTarget::District { district: dkind },
                fund_account.clone(),
                ruler_label.to_string(),
            )
            .is_ok()
            {
                choice_dirty = true;
                settle_kickback(world, &fund_account, kb, &mut out)?;
                out.districts_queued += 1;
                out.total_productive_spent += dcost;
                out.action_logs.push(format!(
                    "🏙 {ruler_label}自主扩建城区「{}」({}/{} · {pl0_name})",
                    dkind.zh_name(),
                    u_dist + 1,
                    max_districts,
                ));
                continue;
            }
        }
        break;
    }

    let (mid_used_districts, mid_max_districts, mid_civic_empty) = {
        let Some(pl_mid) = world.galaxy.planets.get(planet_id) else {
            return Ok(out);
        };
        let u_d = used_districts(&pl_mid.dev);
        if u_d < pl_mid.dev.max_districts && pl_mid.dev.queue.is_empty() {
            return Ok(out);
        }
        (u_d, pl_mid.dev.max_districts, pl_mid.dev.civic_queue.is_empty())
    };

    // Priority ③: Queue civic / starport infrastructure via Lua
    if mid_civic_empty {
        if choice_dirty {
            let Some(pl_mid) = world.galaxy.planets.get(planet_id) else {
                return Ok(out);
            };
            cur_choice = take_or_eval_autonomous_dev_choice(
                world,
                polity_id,
                pl_mid,
                policy,
                loyal,
                shield_on,
                &mut pre_choices,
            )?;
            choice_dirty = false;
        }
        if let Some((proj, ccost)) = cur_choice.chosen_civic {
            let (need_tot, kb) = kickback_for(ccost);
            let next_dist_buf = if mid_used_districts < mid_max_districts {
                cur_choice.civic_dist_buffer
            } else {
                Milli::ZERO
            };
            let avail = (world.ledger.balance(&fund_account) - working_reserve - next_dist_buf)
                .max(Milli::ZERO)
                .min(rem_budget(&out));
            if avail >= need_tot
                && queue_civic_project_internal(
                    world,
                    polity_id,
                    planet_id,
                    proj,
                    fund_account.clone(),
                    ruler_label.to_string(),
                )
                .is_ok()
            {
                choice_dirty = true;
                settle_kickback(world, &fund_account, kb, &mut out)?;
                out.civic_queued += 1;
                out.total_productive_spent += ccost;
                out.action_logs.push(format!(
                    "⚓ {ruler_label}出资兴建「{}」（{pl0_name}）",
                    proj.zh_name(),
                ));
            }
        }
    }

    // Priority ④: Subsidize bottleneck / struggling local `DomesticFirm` expansion via Lua
    if loyal {
        let (after_civic_empty, after_used_districts, after_max_districts) = {
            let Some(pl_after) = world.galaxy.planets.get(planet_id) else {
                return Ok(out);
            };
            if choice_dirty {
                cur_choice = take_or_eval_autonomous_dev_choice(
                    world,
                    polity_id,
                    pl_after,
                    policy,
                    loyal,
                    shield_on,
                    &mut pre_choices,
                )?;
            }
            (
                pl_after.dev.civic_queue.is_empty(),
                used_districts(&pl_after.dev),
                pl_after.dev.max_districts,
            )
        };
        let pending_civic_reserve = if after_civic_empty {
            cur_choice
                .chosen_civic
                .map(|(_, ccost)| kickback_for(ccost).0)
                .unwrap_or(Milli::ZERO)
        } else {
            Milli::ZERO
        };
        let sub_amt = cur_choice.firm_subsidy;
        let (need_tot, kb) = kickback_for(sub_amt);
        let next_dist_buf = if after_used_districts < after_max_districts {
            cur_choice.subsidy_dist_buffer_growing
        } else {
            cur_choice.subsidy_dist_buffer_full
        };
        let avail = (world.ledger.balance(&fund_account)
            - working_reserve
            - next_dist_buf
            - pending_civic_reserve)
            .max(Milli::ZERO)
            .min(rem_budget(&out));
        if avail >= need_tot {
            let limits = &world.data().merged_json_root["governance"]["planetary_catalogs"]["slot_rules"];
            let utilization = limits["bottleneck_utilization_bp"].as_u64().unwrap() as u32;
            let profit = limits["bottleneck_profit_milli"].as_i64().unwrap();
            let bottleneck = world
                .galaxy
                .planets
                .get(planet_id)
                .and_then(|pl_after| {
                    pl_after
                        .dev
                        .firms
                        .values()
                        .filter(|f| {
                            f.subsidy_buff_months == 0
                                && (f.distress_months >= 1
                                    || f.last_utilization_bp >= utilization
                                    || f.last_net_profit.raw() < profit
                                    || f.level <= 1)
                        })
                        .min_by_key(|f| {
                            let prio = if f.distress_months >= 1 {
                                0
                            } else if f.last_utilization_bp >= utilization {
                                1
                            } else {
                                2
                            };
                            (prio, f.installed_scale.raw(), f.cash.raw())
                        })
                        .map(|f| (f.sector, f.name.clone()))
                });
            if let Some((sec, fname)) = bottleneck {
                if subsidize_firm_from(
                    world,
                    polity_id,
                    planet_id,
                    sec,
                    sub_amt,
                    fund_account.clone(),
                )
                .is_ok()
                {
                    settle_kickback(world, &fund_account, kb, &mut out)?;
                    out.firms_subsidized += 1;
                    out.total_productive_spent += sub_amt;
                    out.action_logs.push(format!(
                        "🏭 {ruler_label}扶持瓶颈企业：注资 {} 信用币助「{fname}」扩产（{pl0_name}）",
                        sub_amt.raw() / 1_000,
                    ));
                }
            }
        }
    }

    Ok(out)
}

/// Monthly Autonomous Vassal & Governor Fiscal & Construction AI (pure-Rust policy defaults
/// driven by `world.data().vassal_governor`; preserves existing callers & unit tests).
pub fn run_vassal_and_governor_planet_ai(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    run_vassal_and_governor_planet_ai_inner(world, None)
}

/// Monthly Autonomous Vassal & Governor Fiscal & Construction AI routed through `PolicyHost`:
/// queries `governance/vassal_governor.lua` (`evaluate_planet_plan`) for each operational vassal
/// or governor planet's focus, reinvestment budget, academy priority, and fortress priority, then
/// executes real Rust SFC-conserving local construction and taxation primitives.
pub fn run_vassal_and_governor_planet_ai_with_host(
    world: &mut WorldV2,
    host: &mut dyn crate::v2::policy_host::PolicyHost,
) -> Result<Vec<String>, CoreError> {
    run_vassal_and_governor_planet_ai_inner(world, Some(host))
}

struct PrecomputedHouseAiPlan {
    loyal: bool,
    policy: LocalDevPolicyHint,
    eff_focus: PlanetDevFocus,
    distressed_sec: Option<FirmSector>,
    fiscal: serde_json::Value,
    pre_choices: VecDeque<PrecomputedChoiceEntry>,
}

struct PrecomputedGovAiPlan {
    retention_bp: u16,
    policy: LocalDevPolicyHint,
    distressed_sec: Option<FirmSector>,
    fiscal: serde_json::Value,
    pre_choices: VecDeque<PrecomputedChoiceEntry>,
}

fn run_vassal_and_governor_planet_ai_inner(
    world: &mut WorldV2,
    mut host: Option<&mut dyn crate::v2::policy_host::PolicyHost>,
) -> Result<Vec<String>, CoreError> {
    let mut logs = Vec::new();
    let now_month = world.clock.month_index();
    let data_arc = world.data_arc();
    let default_fief_due_bp = data_arc.vassal_governor.default_new_fief_due_bp;
    let shield_months_cfg = world
        .luts()
        .rule_i64(
            "/ma_and_antitrust/anti_takeover_shield_months",
            data_arc.i64_at(
                "/economy/macro_and_sectors/ma_and_antitrust/anti_takeover_shield_months",
                6,
            ),
        )
        .max(0) as u64;
    let can_parallel_host = match host.as_ref() {
        None => true,
        Some(h) => h.data().bundle_hash == data_arc.bundle_hash,
    };

    // 1. Noble House Fiscal & Autonomous DevelopmentPlanner AI (deterministic sorted HouseId order)
    let house_ids: Vec<String> = world.governance.houses.keys().cloned().collect();
    let mut pre_houses: BTreeMap<String, Result<PrecomputedHouseAiPlan, CoreError>> =
        BTreeMap::new();
    if can_parallel_host {
        let mut claimed_planets: BTreeSet<String> = BTreeSet::new();
        let mut par_house_ids: Vec<String> = Vec::new();
        for hid in &house_ids {
            let Some(house) = world.governance.houses.get(hid) else {
                continue;
            };
            if house.stance == HouseStance::Revolting {
                continue;
            }
            let Some(planet) = world.galaxy.planets.get(&house.planet_id) else {
                continue;
            };
            if planet.stage != ColonizationStage::Operational {
                continue;
            }
            if claimed_planets.insert(house.planet_id.clone()) {
                par_house_ids.push(hid.clone());
            }
        }
        if par_house_ids.len() >= 2 {
            let world_ref: &WorldV2 = &*world;
            let eval_house = |hid: &String| -> (String, Result<PrecomputedHouseAiPlan, CoreError>) {
                let res = (|| -> Result<PrecomputedHouseAiPlan, CoreError> {
                    let house = &world_ref.governance.houses[hid];
                    let planet = &world_ref.galaxy.planets[&house.planet_id];
                    let house_acc = AccountId::NobleHouse(hid.clone());
                    let cash = world_ref.ledger.balance(&house_acc);
                    let due_bp = world_ref
                        .governance
                        .planets
                        .get(&house.planet_id)
                        .and_then(|r| match r.governance {
                            PlanetGovernance::FeudalFief { due_bp, .. } => Some(due_bp),
                            _ => None,
                        })
                        .unwrap_or(default_fief_due_bp);
                    let fief_retention_bp = 10_000i64 - i64::from(due_bp);
                    let distressed_sec = planet
                        .dev
                        .firms
                        .values()
                        .filter(|f| f.distress_months >= 1 || f.loss_streak >= 2)
                        .min_by_key(|f| (f.last_net_profit.raw(), f.sector))
                        .map(|f| f.sector);
                    let truly_distressed =
                        planet.dev.firms.values().any(|f| f.distress_months >= 2);

                    let loy_probe = eval_data_lua_policy(
                        &data_arc,
                        "governance/vassal_governor.lua",
                        "evaluate_vassal_or_governor_fiscal",
                        &serde_json::json!({
                            "is_feudal": true,
                            "loyalty_bp": house.loyalty_bp,
                            "cash_milli": cash.raw(),
                            "focus": focus_key(planet.dev.focus),
                            "has_distressed_sector": distressed_sec.is_some(),
                            "truly_distressed": truly_distressed,
                            "employment_bp": planet.dev.economy.employment_bp,
                            "cur_barrier_bp": planet.dev.industry_policy.import_barrier_bp,
                            "local_price_premium_months": planet.dev.local_price_premium_months,
                        }),
                    )?;
                    let loyal = loy_probe
                        .get("loyal")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(house.loyalty_bp >= 4_500);
                    let policy = build_local_dev_policy_hint_with_data(
                        world_ref,
                        &data_arc,
                        &house.polity_id,
                        planet,
                        true,
                        fief_retention_bp,
                        cash,
                        loyal,
                    )?;
                    let eff_focus = policy.recommended_focus.unwrap_or(planet.dev.focus);
                    let fiscal = if eff_focus == planet.dev.focus {
                        loy_probe
                    } else {
                        eval_data_lua_policy(
                            &data_arc,
                            "governance/vassal_governor.lua",
                            "evaluate_vassal_or_governor_fiscal",
                            &serde_json::json!({
                                "is_feudal": true,
                                "loyalty_bp": house.loyalty_bp,
                                "cash_milli": cash.raw(),
                                "focus": focus_key(eff_focus),
                                "has_distressed_sector": distressed_sec.is_some(),
                                "truly_distressed": truly_distressed,
                                "employment_bp": planet.dev.economy.employment_bp,
                                "cur_barrier_bp": planet.dev.industry_policy.import_barrier_bp,
                                "local_price_premium_months": planet.dev.local_price_premium_months,
                            }),
                        )?
                    };
                    let shield_req = fiscal
                        .get("shield_on")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    let pre_choices = if planet.owner_polity.as_deref()
                        == Some(house.polity_id.as_str())
                        && planet.dev.firms.len() >= 8
                        && planet.endowment != crate::v2::types::PlanetResourceEndowment::default()
                    {
                        let mut pl_sim = planet.clone();
                        if let Some(rec_focus) = policy.recommended_focus {
                            pl_sim.dev.focus = rec_focus;
                        }
                        let eff_shield_on = shield_req && shield_months_cfg > 0;
                        precompute_planner_choices_parallel(
                            world_ref,
                            &data_arc,
                            &house.polity_id,
                            &mut pl_sim,
                            cash,
                            policy,
                            loyal,
                            eff_shield_on,
                            0,
                        )?
                    } else {
                        VecDeque::new()
                    };
                    Ok(PrecomputedHouseAiPlan {
                        loyal,
                        policy,
                        eff_focus,
                        distressed_sec,
                        fiscal,
                        pre_choices,
                    })
                })();
                (hid.clone(), res)
            };
            pre_houses = crate::v2::daily_pool::daily_par_map(&par_house_ids, eval_house)
                .into_iter()
                .collect();
        }
    }

    for hid in house_ids {
        let Some(house) = world.governance.houses.get(&hid).cloned() else {
            continue;
        };
        if house.stance == HouseStance::Revolting {
            continue;
        }
        if !world
            .galaxy
            .planets
            .get(&house.planet_id)
            .is_some_and(|p| p.stage == ColonizationStage::Operational)
        {
            continue;
        }

        let house_acc = AccountId::NobleHouse(hid.clone());
        let (loyal, policy, eff_focus, distressed_sec, fiscal, pre_choices) =
            if let Some(pre_res) = pre_houses.remove(&hid) {
                let p = pre_res?;
                (
                    p.loyal,
                    p.policy,
                    p.eff_focus,
                    p.distressed_sec,
                    p.fiscal,
                    p.pre_choices,
                )
            } else {
                let Some(planet) = world.galaxy.planets.get(&house.planet_id).cloned() else {
                    continue;
                };
                let cash = world.ledger.balance(&house_acc);
                let due_bp = world
                    .governance
                    .planets
                    .get(&house.planet_id)
                    .and_then(|r| match r.governance {
                        PlanetGovernance::FeudalFief { due_bp, .. } => Some(due_bp),
                        _ => None,
                    })
                    .unwrap_or(default_fief_due_bp);
                let fief_retention_bp = 10_000i64 - i64::from(due_bp);
                let distressed_sec = planet
                    .dev
                    .firms
                    .values()
                    .filter(|f| f.distress_months >= 1 || f.loss_streak >= 2)
                    .min_by_key(|f| (f.last_net_profit.raw(), f.sector))
                    .map(|f| f.sector);
                let truly_distressed = planet.dev.firms.values().any(|f| f.distress_months >= 2);

                let loy_probe = eval_data_lua_policy(
                    &data_arc,
                    "governance/vassal_governor.lua",
                    "evaluate_vassal_or_governor_fiscal",
                    &serde_json::json!({
                        "is_feudal": true,
                        "loyalty_bp": house.loyalty_bp,
                        "cash_milli": cash.raw(),
                        "focus": focus_key(planet.dev.focus),
                        "has_distressed_sector": distressed_sec.is_some(),
                        "truly_distressed": truly_distressed,
                        "employment_bp": planet.dev.economy.employment_bp,
                        "cur_barrier_bp": planet.dev.industry_policy.import_barrier_bp,
                        "local_price_premium_months": planet.dev.local_price_premium_months,
                    }),
                )?;
                let loyal = loy_probe
                    .get("loyal")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(house.loyalty_bp >= 4_500);

                let policy = build_local_dev_policy_hint(
                    world,
                    &house.polity_id,
                    &planet,
                    true,
                    fief_retention_bp,
                    cash,
                    loyal,
                    match host.as_mut() {
                        Some(h) => Some(&mut **h),
                        None => None,
                    },
                )?;
                let eff_focus = policy.recommended_focus.unwrap_or(planet.dev.focus);
                let fiscal = if eff_focus == planet.dev.focus {
                    loy_probe
                } else {
                    eval_data_lua_policy(
                        &data_arc,
                        "governance/vassal_governor.lua",
                        "evaluate_vassal_or_governor_fiscal",
                        &serde_json::json!({
                            "is_feudal": true,
                            "loyalty_bp": house.loyalty_bp,
                            "cash_milli": cash.raw(),
                            "focus": focus_key(eff_focus),
                            "has_distressed_sector": distressed_sec.is_some(),
                            "truly_distressed": truly_distressed,
                            "employment_bp": planet.dev.economy.employment_bp,
                            "cur_barrier_bp": planet.dev.industry_policy.import_barrier_bp,
                            "local_price_premium_months": planet.dev.local_price_premium_months,
                        }),
                    )?
                };
                (
                    loyal,
                    policy,
                    eff_focus,
                    distressed_sec,
                    fiscal,
                    VecDeque::new(),
                )
            };

        if let Some(pl) = world.galaxy.planets.get_mut(&house.planet_id) {
            if let Some(rec_focus) = policy.recommended_focus {
                pl.dev.focus = rec_focus;
            }
            pl.tax.use_empire_default = false;
            pl.tax.city_consumption_tax_bp = fiscal
                .get("city_consumption_tax_bp")
                .and_then(|v| v.as_u64())
                .unwrap_or(1_050) as u16;
            pl.tax.poll_tax_tier = match fiscal
                .get("poll_tax_tier")
                .and_then(|v| v.as_str())
                .unwrap_or("medium")
            {
                "high" => PollTaxTier::High,
                "low" => PollTaxTier::Low,
                _ => PollTaxTier::Medium,
            };
            if let Some(st_map) = fiscal.get("sector_taxes") {
                for sector in FirmSector::ALL {
                    if let Some(bp) = st_map
                        .get(firm_sector_key(sector))
                        .and_then(|v| v.as_u64())
                    {
                        pl.tax.sector_tax_overrides.insert(sector, bp as u16);
                    }
                }
            }
        }

        let focus_sec = distressed_sec.or_else(|| match eff_focus {
            PlanetDevFocus::Industry => Some(FirmSector::HeavyAlloy),
            PlanetDevFocus::Extraction => Some(FirmSector::Mining),
            PlanetDevFocus::Civic => Some(FirmSector::LightConsumer),
            _ => Some(FirmSector::Mining),
        });
        let next_barrier = fiscal
            .get("next_barrier_bp")
            .and_then(|v| v.as_u64())
            .unwrap_or(0) as u16;
        let next_pref = fiscal
            .get("next_pref_bp")
            .and_then(|v| v.as_u64())
            .unwrap_or(1_000) as u16;
        let shield_on = fiscal
            .get("shield_on")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let _ = crate::v2::corporate_market::set_local_industry_policy(
            world,
            &house.polity_id,
            &house.planet_id,
            next_barrier,
            next_pref,
            shield_on,
            focus_sec,
            true,
        );

        let planner_res = run_local_development_planner_with_policy_and_init(
            world,
            &house.polity_id,
            &house.planet_id,
            house_acc.clone(),
            &format!("贵族·{}", house.name),
            loyal,
            None,
            policy,
            pre_choices,
        )?;
        let rem_cash = world.ledger.balance(&house_acc);
        if let Some(first_log) = planner_res.action_logs.first().cloned() {
            if let Some(pl) = world.galaxy.planets.get_mut(&house.planet_id) {
                pl.dev.last_ai_note = first_log;
            }
            logs.extend(planner_res.action_logs);
        } else if let Some(pl) = world.galaxy.planets.get_mut(&house.planet_id) {
            let u_d = used_districts(&pl.dev);
            pl.dev.last_ai_note = if loyal {
                format!(
                    "🏰 {}深耕封地（城区 {}/{} · 金库 {} 信用），积蓄税租持续扩建中",
                    house.name,
                    u_d,
                    pl.dev.max_districts,
                    rem_cash.raw() / 1000
                )
            } else {
                format!("⚠ {}心怀贰志，提高行业税率囤积军资", house.name)
            };
        }
    }

    // 2. Appointed Governor Fiscal & Autonomous DevelopmentPlanner AI (deterministic sorted CharId order)
    let gov_ids: Vec<String> = world.governance.governors.keys().cloned().collect();
    let mut pre_govs: BTreeMap<String, Result<PrecomputedGovAiPlan, CoreError>> = BTreeMap::new();
    if can_parallel_host {
        let mut claimed_planets: BTreeSet<String> = BTreeSet::new();
        let mut par_gov_ids: Vec<String> = Vec::new();
        for gid in &gov_ids {
            let Some(gov) = world.governance.governors.get(gid) else {
                continue;
            };
            let Some(planet) = world.galaxy.planets.get(&gov.planet_id) else {
                continue;
            };
            if planet.stage != ColonizationStage::Operational {
                continue;
            }
            if claimed_planets.insert(gov.planet_id.clone()) {
                par_gov_ids.push(gid.clone());
            }
        }
        if par_gov_ids.len() >= 2 {
            let world_ref: &WorldV2 = &*world;
            let eval_gov = |gid: &String| -> (String, Result<PrecomputedGovAiPlan, CoreError>) {
                let res = (|| -> Result<PrecomputedGovAiPlan, CoreError> {
                    let gov = &world_ref.governance.governors[gid];
                    let planet = &world_ref.galaxy.planets[&gov.planet_id];
                    let rem_term = gov.term_end_month.saturating_sub(now_month);
                    let gov_acc = AccountId::LocalAdmin(gov.planet_id.clone());
                    let retention_bp = world_ref
                        .governance
                        .planets
                        .get(&gov.planet_id)
                        .and_then(|r| match r.governance {
                            PlanetGovernance::AppointedGov {
                                local_retention_bp, ..
                            } => Some(local_retention_bp),
                            _ => None,
                        })
                        .unwrap_or(3_500);
                    let gov_cash = world_ref.ledger.balance(&gov_acc);
                    let policy = build_local_dev_policy_hint_with_data(
                        world_ref,
                        &data_arc,
                        &gov.polity_id,
                        planet,
                        false,
                        i64::from(retention_bp),
                        gov_cash,
                        true,
                    )?;
                    let eff_focus = policy.recommended_focus.unwrap_or(planet.dev.focus);
                    let distressed_sec = planet
                        .dev
                        .firms
                        .values()
                        .filter(|f| f.distress_months >= 1 || f.loss_streak >= 2)
                        .min_by_key(|f| (f.last_net_profit.raw(), f.sector))
                        .map(|f| f.sector);
                    let eff_hops = world_ref
                        .governance
                        .planets
                        .get(&gov.planet_id)
                        .map(|r| r.effective_hops)
                        .unwrap_or(2);
                    let h0 = world_ref.rules_cfg.gov_olson_h0.max(1);
                    let eff_skim_bp = crate::v2::governance::compute_governor_skim_bp_for_world(
                        world_ref,
                        gov,
                        eff_hops,
                        now_month,
                        world_ref.governance.lord_tenure_ema_milli,
                        h0,
                    );
                    let fiscal = eval_data_lua_policy(
                        &data_arc,
                        "governance/vassal_governor.lua",
                        "evaluate_vassal_or_governor_fiscal",
                        &serde_json::json!({
                            "is_feudal": false,
                            "retention_bp": retention_bp,
                            "greed_bp": gov.greed_bp,
                            "effective_skim_bp": eff_skim_bp,
                            "rem_term_months": rem_term,
                            "lord_tenure_ema_milli": world_ref.governance.lord_tenure_ema_milli,
                            "focus": focus_key(eff_focus),
                            "has_distressed_sector": distressed_sec.is_some(),
                        }),
                    )?;
                    let kickback_bp = fiscal
                        .get("kickback_bp")
                        .and_then(|v| v.as_i64())
                        .unwrap_or(0);
                    let pre_choices = if planet.owner_polity.as_deref()
                        == Some(gov.polity_id.as_str())
                        && planet.dev.firms.len() >= 8
                        && planet.endowment != crate::v2::types::PlanetResourceEndowment::default()
                    {
                        let mut pl_sim = planet.clone();
                        if let Some(rec_focus) = policy.recommended_focus {
                            pl_sim.dev.focus = rec_focus;
                        }
                        precompute_planner_choices_parallel(
                            world_ref,
                            &data_arc,
                            &gov.polity_id,
                            &mut pl_sim,
                            gov_cash,
                            policy,
                            true,
                            false,
                            kickback_bp,
                        )?
                    } else {
                        VecDeque::new()
                    };
                    Ok(PrecomputedGovAiPlan {
                        retention_bp,
                        policy,
                        distressed_sec,
                        fiscal,
                        pre_choices,
                    })
                })();
                (gid.clone(), res)
            };
            pre_govs = crate::v2::daily_pool::daily_par_map(&par_gov_ids, eval_gov)
                .into_iter()
                .collect();
        }
    }

    for gid in gov_ids {
        let Some(gov) = world.governance.governors.get(&gid).cloned() else {
            continue;
        };
        if !world
            .galaxy
            .planets
            .get(&gov.planet_id)
            .is_some_and(|p| p.stage == ColonizationStage::Operational)
        {
            continue;
        }
        let gov_acc = AccountId::LocalAdmin(gov.planet_id.clone());
        let (retention_bp, policy, distressed_sec, fiscal, pre_choices) =
            if let Some(pre_res) = pre_govs.remove(&gid) {
                let p = pre_res?;
                (
                    p.retention_bp,
                    p.policy,
                    p.distressed_sec,
                    p.fiscal,
                    p.pre_choices,
                )
            } else {
                let Some(planet) = world.galaxy.planets.get(&gov.planet_id).cloned() else {
                    continue;
                };
                let rem_term = gov.term_end_month.saturating_sub(now_month);
                let retention_bp = world
                    .governance
                    .planets
                    .get(&gov.planet_id)
                    .and_then(|r| match r.governance {
                        PlanetGovernance::AppointedGov {
                            local_retention_bp, ..
                        } => Some(local_retention_bp),
                        _ => None,
                    })
                    .unwrap_or(3_500);
                let gov_cash = world.ledger.balance(&gov_acc);
                let policy = build_local_dev_policy_hint(
                    world,
                    &gov.polity_id,
                    &planet,
                    false,
                    i64::from(retention_bp),
                    gov_cash,
                    true,
                    match host.as_mut() {
                        Some(h) => Some(&mut **h),
                        None => None,
                    },
                )?;
                let eff_focus = policy.recommended_focus.unwrap_or(planet.dev.focus);
                let distressed_sec = planet
                    .dev
                    .firms
                    .values()
                    .filter(|f| f.distress_months >= 1 || f.loss_streak >= 2)
                    .min_by_key(|f| (f.last_net_profit.raw(), f.sector))
                    .map(|f| f.sector);

                let eff_hops = world
                    .governance
                    .planets
                    .get(&gov.planet_id)
                    .map(|r| r.effective_hops)
                    .unwrap_or(2);
                let h0 = world.rules_cfg.gov_olson_h0.max(1);
                let eff_skim_bp = crate::v2::governance::compute_governor_skim_bp_for_world(
                    world,
                    &gov,
                    eff_hops,
                    now_month,
                    world.governance.lord_tenure_ema_milli,
                    h0,
                );
                let fiscal = eval_data_lua_policy(
                    &data_arc,
                    "governance/vassal_governor.lua",
                    "evaluate_vassal_or_governor_fiscal",
                    &serde_json::json!({
                        "is_feudal": false,
                        "retention_bp": retention_bp,
                        "greed_bp": gov.greed_bp,
                        "effective_skim_bp": eff_skim_bp,
                        "rem_term_months": rem_term,
                        "lord_tenure_ema_milli": world.governance.lord_tenure_ema_milli,
                        "focus": focus_key(eff_focus),
                        "has_distressed_sector": distressed_sec.is_some(),
                    }),
                )?;
                (
                    retention_bp,
                    policy,
                    distressed_sec,
                    fiscal,
                    VecDeque::new(),
                )
            };

        let is_greedy_or_lame_duck = fiscal
            .get("is_greedy_or_lame_duck")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let kickback_bp = fiscal
            .get("kickback_bp")
            .and_then(|v| v.as_i64())
            .unwrap_or(0);
        let next_barrier = fiscal
            .get("next_barrier_bp")
            .and_then(|v| v.as_u64())
            .unwrap_or(0) as u16;
        let next_pref = fiscal
            .get("next_pref_bp")
            .and_then(|v| v.as_u64())
            .unwrap_or(1_000) as u16;
        let _ = crate::v2::corporate_market::set_local_industry_policy(
            world,
            &gov.polity_id,
            &gov.planet_id,
            next_barrier,
            next_pref,
            false,
            if is_greedy_or_lame_duck {
                None
            } else {
                distressed_sec
            },
            true,
        );

        if let Some(pl) = world.galaxy.planets.get_mut(&gov.planet_id) {
            if let Some(rec_focus) = policy.recommended_focus {
                pl.dev.focus = rec_focus;
            }
            pl.tax.use_empire_default = false;
            pl.tax.city_consumption_tax_bp = fiscal
                .get("city_consumption_tax_bp")
                .and_then(|v| v.as_u64())
                .unwrap_or(1_050) as u16;
            match fiscal
                .get("poll_tax_tier")
                .and_then(|v| v.as_str())
                .unwrap_or("keep")
            {
                "high" => pl.tax.poll_tax_tier = PollTaxTier::High,
                "medium" => pl.tax.poll_tax_tier = PollTaxTier::Medium,
                "low" => pl.tax.poll_tax_tier = PollTaxTier::Low,
                _ => {}
            }
            if let Some(st_map) = fiscal.get("sector_taxes") {
                for sector in FirmSector::ALL {
                    if let Some(bp) = st_map
                        .get(firm_sector_key(sector))
                        .and_then(|v| v.as_u64())
                    {
                        pl.tax.sector_tax_overrides.insert(sector, bp as u16);
                    }
                }
            }
        }

        let kb_arg = if kickback_bp > 0 {
            Some((gid.as_str(), kickback_bp))
        } else {
            None
        };
        let planner_res = run_local_development_planner_with_policy_and_init(
            world,
            &gov.polity_id,
            &gov.planet_id,
            gov_acc.clone(),
            &format!("总督·{}", gov.name),
            true,
            kb_arg,
            policy,
            pre_choices,
        )?;
        let rem_cash = world.ledger.balance(&gov_acc);
        if let Some(first_log) = planner_res.action_logs.first().cloned() {
            if let Some(pl) = world.galaxy.planets.get_mut(&gov.planet_id) {
                pl.dev.last_ai_note = if kickback_bp > 0 {
                    format!("{first_log}（⚠ 暗含工程发包回扣，可派御史审计）")
                } else {
                    first_log
                };
            }
            logs.extend(planner_res.action_logs);
        } else if let Some(pl) = world.galaxy.planets.get_mut(&gov.planet_id) {
            let u_d = used_districts(&pl.dev);
            pl.dev.last_ai_note = if is_greedy_or_lame_duck {
                format!(
                    "⚠ 总督 {} 重税敛财（留存 {}% · 公账 {} 信用 · 城区 {}/{}，可派御史审计）",
                    gov.name,
                    retention_bp / 100,
                    rem_cash.raw() / 1000,
                    u_d,
                    pl.dev.max_districts
                )
            } else {
                format!(
                    "📜 总督 {} 勤政理政（留存 {}% · 公账 {} 信用 · 城区 {}/{}）",
                    gov.name,
                    retention_bp / 100,
                    rem_cash.raw() / 1000,
                    u_d,
                    pl.dev.max_districts
                )
            };
        }
    }

    Ok(logs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::v2::ai::V2AiWeights;
    use crate::v2::engine::{apply_command, new_world_v2, step_day_v2};
    use crate::v2::types::{CommandEnvelope, GalaxySpec, Seat, SeatCommand};

    #[test]
    fn planetary_farming_domain_limit_per_planet_tax_ai_and_fine_tariffs() {
        let spec = GalaxySpec {
            map_seed: "planetary_deep_econ_01".into(),
            system_count: 30,
            empire_count: 3,
            use_static_test_map: false,
        };
        let mut world = new_world_v2(
            "room_farming".into(),
            &spec,
            "天枢帝国".into(),
            "圣铸巨企".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .expect("new world");

        let lord = Seat::Lord {
            polity_id: world.player_polity_id.clone(),
        };
        let corp = Seat::Corp {
            corp_id: world.player_corp_id.clone(),
        };
        let cap_pid = world.polities[&world.player_polity_id]
            .capital_planet_id
            .clone();

        // 1. Capital starts with starter farming districts, AlloyFoundry + ConsumerPlant, and real Day-0 GDP!
        let cap0 = &world.galaxy.planets[&cap_pid];
        assert!(used_districts(&cap0.dev) >= 9);
        assert!(cap0.dev.economy.monthly_gdp.raw() > 0);
        assert!(cap0.dev.economy.jobs_total > 0);

        // 2. Domain Limit starts at 1/1; brutal off-capital direct-rule collapse check:
        let d_stats0 = compute_polity_domain_stats(&world, &world.player_polity_id);
        assert_eq!(d_stats0.direct_limit, 1);
        assert_eq!(d_stats0.direct_used, 1);
        assert_eq!(d_stats0.over_domain, 0);
        assert_eq!(
            direct_rule_efficiency_bp(1, false, 0, 0, &world.rules_cfg),
            4_500
        );
        assert_eq!(
            direct_rule_efficiency_bp(1, false, 1, 0, &world.rules_cfg),
            2_500,
            "over-domain penalty must crush direct-rule off-capital efficiency to force enfeoffment"
        );

        // 3. Player builds a Mining District & GasHarvester on Capital + sets Per-Planet Tax!
        let mut seq = 1u64;
        let mut send = |w: &mut WorldV2, seat: &Seat, cmd: SeatCommand| {
            let rec = apply_command(
                w,
                &CommandEnvelope {
                    room_id: "room_farming".into(),
                    server_seq: seq,
                    seat: seat.clone(),
                    nonce: seq,
                    target_day: None,
                    cmd,
                },
            );
            seq += 1;
            rec
        };

        assert!(send(
            &mut world,
            &lord,
            SeatCommand::BuildPlanetDistrict {
                planet_id: cap_pid.clone(),
                district: PlanetDistrictKind::Mining,
            }
        )
        .ok);
        assert!(send(
            &mut world,
            &lord,
            SeatCommand::BuildPlanetBuilding {
                planet_id: cap_pid.clone(),
                building: PlanetBuildingKind::GasHarvester,
            }
        )
        .ok);
        assert!(send(
            &mut world,
            &lord,
            SeatCommand::SetPlanetTax {
                planet_id: cap_pid.clone(),
                use_empire_default: false,
                poll_tax_tier: PollTaxTier::Low,
                industry_tax_bp: 2_000,
                consumption_tax_goods: ["luxury_goods".to_string()].into_iter().collect(),
            }
        )
        .ok);

        // 4. Fine-grained per-commodity tariff + embargo enforcement on MegaCorp!
        assert!(send(
            &mut world,
            &lord,
            SeatCommand::SetCommodityTariffFine {
                resource_id: "rare_gas".into(),
                import_bp: 3_500,
                export_bp: 4_000,
                import_embargo: true,
                export_embargo: true,
            }
        )
        .ok);
        let blocked_buy = send(
            &mut world,
            &corp,
            SeatCommand::MarketTrade {
                market: "international".into(),
                side: "buy".into(),
                resource_id: "rare_gas".into(),
                quantity: Milli::from_int(5),
            },
        );
        assert!(!blocked_buy.ok, "import embargo must block corp international buy");

        // 5. Step 4 months -> capital builds finish -> real mining & rare_gas output materialize!
        let weights = V2AiWeights::default();
        for _ in 0..120 {
            step_day_v2(&mut world, &weights).expect("step day");
        }
        let cap_after = &world.galaxy.planets[&cap_pid];
        assert!(
            *cap_after.dev.districts.get(&PlanetDistrictKind::Mining).unwrap_or(&0) >= 3,
            "capital Mining district should complete"
        );
        assert!(
            cap_after.dev.buildings.contains(&PlanetBuildingKind::GasHarvester),
            "capital GasHarvester should complete"
        );
        assert!(
            cap_after
                .dev
                .economy
                .production
                .get("rare_gas")
                .copied()
                .unwrap_or(Milli::ZERO)
                .raw()
                > 0,
            "GasHarvester must produce rare_gas"
        );

        // 6. Enfeoff a second operational planet and confirm Noble House AI builds autonomously!
        let second_pid = world
            .galaxy
            .planets
            .values()
            .find(|p| p.id != cap_pid && p.habitable)
            .map(|p| p.id.clone())
            .expect("second habitable planet");
        let second_sid = world.galaxy.planets[&second_pid].system_id.clone();
        world
            .galaxy
            .systems
            .get_mut(&second_sid)
            .unwrap()
            .owner_polity = Some(world.player_polity_id.clone());
        {
            let pl = world.galaxy.planets.get_mut(&second_pid).unwrap();
            pl.owner_polity = Some(world.player_polity_id.clone());
            pl.stage = ColonizationStage::Operational;
            pl.population = 900;
            init_new_colony_development(pl);
        }
        crate::v2::governance::refresh_capital_distances(&mut world);
        // Before enfeoffing: over_domain == 1!
        assert_eq!(
            compute_polity_domain_stats(&world, &world.player_polity_id).over_domain,
            1
        );
        assert!(send(
            &mut world,
            &lord,
            SeatCommand::EnfeoffNoble {
                planet_id: second_pid.clone(),
                house_name: "星河伯爵氏族".into(),
                due_bp: 3_500,
                seed_grant: Milli::from_int(800),
            }
        )
        .ok);
        // After enfeoffing: over_domain drops right back to 0!
        assert_eq!(
            compute_polity_domain_stats(&world, &world.player_polity_id).over_domain,
            0
        );
        // Run 4 months -> Noble House AI autonomously enacts local industrial protection,
        // subsidizes struggling local firms, or commissions civic infrastructure!
        for _ in 0..120 {
            step_day_v2(&mut world, &weights).expect("step day for noble AI");
        }
        let fief = &world.galaxy.planets[&second_pid];
        let noble_acted = !fief.dev.civic_projects.is_empty()
            || !fief.dev.civic_queue.is_empty()
            || fief.dev.industry_policy.import_barrier_bp > 0
            || fief.dev.industry_policy.local_preference_bp > 0
            || fief
                .dev
                .firms
                .values()
                .any(|f| f.subsidy_buff_months > 0);
        assert!(
            noble_acted,
            "Noble House AI should autonomously develop/protect/subsidize its fief planet!"
        );
        assert!(!fief.dev.last_ai_note.is_empty());
        world.ledger.verify_invariants().expect("100% SFC accounting clean");
    }

    #[test]
    fn direct_rule_4hop_efficiency_freight_and_remote_approval_lag() {
        // 1. Exact pure-integer formula checks (`d = 4, u = 0 => 3424 bp`)
        assert_eq!(direct_rule_dev_efficiency_bp(0, 0, 1), 10_000);
        assert_eq!(direct_rule_dev_efficiency_bp(4, 0, 1), 3_424);
        assert_eq!(direct_rule_remote_approval_lag_months(0, 0, 1), 0);
        assert_eq!(direct_rule_remote_approval_lag_months(4, 0, 1), 2);
        assert_eq!(direct_rule_remote_approval_lag_months(4, 1, 1), 5);
        assert_eq!(direct_rule_build_freight_bp(4), 1_600);

        let spec = GalaxySpec {
            map_seed: "direct_rule_4hop_drag".into(),
            system_count: 32,
            empire_count: 2,
            use_static_test_map: false,
        };
        let mut world = new_world_v2(
            "room_dr_drag".into(),
            &spec,
            "天枢帝国".into(),
            "圣铸巨企".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap();
        let pid = world.player_polity_id.clone();
        let cap_pid = world.polities[&pid].capital_planet_id.clone();
        let ext0 = world.ledger.balance(&AccountId::External);

        // Give Capital an AdminSpire so direct_limit == 2 and adding 1 frontier DirectRule planet keeps over_domain == 0!
        world
            .galaxy
            .planets
            .get_mut(&cap_pid)
            .unwrap()
            .dev
            .civic_projects
            .insert(ImperialProjectKind::AdminSpire, 1);

        let far_pid = world
            .galaxy
            .planets
            .values()
            .find(|p| p.id != cap_pid && p.habitable && p.owner_polity.is_none())
            .unwrap()
            .id
            .clone();
        let far_sid = world.galaxy.planets[&far_pid].system_id.clone();
        world.galaxy.systems.get_mut(&far_sid).unwrap().owner_polity = Some(pid.clone());
        {
            let pl = world.galaxy.planets.get_mut(&far_pid).unwrap();
            pl.owner_polity = Some(pid.clone());
            pl.stage = ColonizationStage::Operational;
            pl.population = 1_000;
            init_new_colony_development(pl);
        }
        crate::v2::corporate_market::ensure_planet_firms_funded(&mut world, &pid, &far_pid, false, false)
            .unwrap();
        world.governance.planets.insert(
            far_pid.clone(),
            crate::v2::types::PlanetGovRecord {
                planet_id: far_pid.clone(),
                governance: PlanetGovernance::DirectRule,
                cached_hops: 4,
                effective_hops: 4,
                blockade_hysteresis_months: 0,
                turnover_penalty_months: 0,
                kickback_refused_months: 0,
                last_tax_gross: Milli::ZERO,
                last_tax_remitted: Milli::ZERO,
                last_admin_cost: Milli::ZERO,
            },
        );
        assert_eq!(compute_polity_domain_stats(&world, &pid).over_domain, 0);
        assert_eq!(
            planet_governance_dev_scale_bp(&world, &pid, &far_pid),
            2_500 + (7_500 * 3_424) / 10_000
        );

        // Build Mining District (base 180 Cr, 2m) + OrbitalTradeHub Lv.1 (base 320 Cr, 2m) on 4-hop DirectRule planet:
        // Must charge +16% cross-hop freight (`28.8 Cr` + `51.2 Cr` = `80.0 Cr` -> carrier) and +2m approval lag (`4m` total)!
        let pol_before = world.ledger.balance(&AccountId::Polity(pid.clone()));
        let carrier_acc = crate::v2::haulers::account(&pid);
        let carrier_before = world.ledger.balance(&carrier_acc);

        // 1) District build: 180 Cr base + 16% (28.8 Cr) cross-hop central freight = 208.8 Cr exact!
        lord_build_district(&mut world, &pid, &far_pid, PlanetDistrictKind::Mining).unwrap();
        assert_eq!(world.ledger.balance(&carrier_acc),carrier_before);
        let district_id=&world.galaxy.planets[&far_pid].dev.queue[0].id;
        assert_eq!(world.ledger.work_funds[district_id].freight,Milli(28_800));
        assert_eq!(
            pol_before - world.ledger.balance(&AccountId::Polity(pid.clone())),
            Milli(208_800)
        );

        // 2) Civic project build: 320 Cr base + 16% (51.2 Cr) cross-hop central freight = 371.2 Cr exact
        //    (plus contractor's domestic material shipping freight also credited to carrier_acc)!
        let carrier_mid = world.ledger.balance(&carrier_acc);
        build_imperial_project(&mut world, &pid, &far_pid, ImperialProjectKind::OrbitalTradeHub)
            .unwrap();

        let pol_spent = pol_before - world.ledger.balance(&AccountId::Polity(pid.clone()));
        assert_eq!(pol_spent, Milli::from_int(580));
        assert_eq!(world.ledger.balance(&carrier_acc),carrier_mid);
        let d_job = &world.galaxy.planets[&far_pid].dev.queue[0];
        let c_job = &world.galaxy.planets[&far_pid].dev.civic_queue[0];
        let expected_lag = crate::v2::spacetime::direct_rule_approval_lag_months(
            &world, &pid, &far_sid, 0, 1,
        ) as u8;
        let expected_months = 2 + expected_lag;
        assert!(expected_lag >= 1, "Remote system must incur genuine physical comm approval lag");
        assert_eq!(d_job.total_months, expected_months, "2m base + physical comm approval lag");
        assert_eq!(c_job.total_months, expected_months, "2m base + physical comm approval lag");
        assert_eq!(world.ledger.work_funds[&c_job.id].freight, Milli(51_200));
        let (d,c)=(d_job.id.clone(),c_job.id.clone());
        for _ in 0..expected_months {
            world.clock.day+=crate::v2::types::DAYS_PER_MONTH_V2;
            crate::v2::corporate_market::settle_competitive_corporate_month(&mut world).unwrap();
        }
        assert!(!world.ledger.work_funds.contains_key(&d) && !world.ledger.work_funds.contains_key(&c));
        assert!(world.ledger.balance(&carrier_acc)-carrier_before >= Milli(80_000));
        assert_eq!(world.ledger.balance(&AccountId::External), ext0);
        world.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn comparative_120_month_feudal_vs_65pct_clean_gov_vs_5pct_gov_vs_4hop_direct_rule() {
        // Construct a canonical peaceful base world with a 4-hop operational frontier colony starting at 4/14 districts.
        let spec = GalaxySpec {
            map_seed: "continuum_120m_bench".into(),
            system_count: 24,
            empire_count: 2,
            use_static_test_map: false,
        };
        let mut base_world = new_world_v2(
            "room_continuum".into(),
            &spec,
            "天枢皇室".into(),
            "轨道重工".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap();
        // Disable rival AI war declarations during this controlled 120m internal governance comparison!
        for pol in base_world.polities.values_mut() {
            pol.controller = crate::v2::types::ControllerKind::Human { session_id: None };
        }
        let pid = base_world.player_polity_id.clone();
        let cap_pid = base_world.polities[&pid].capital_planet_id.clone();
        let cap_sid = base_world.polities[&pid].capital_system_id.clone();

        // Pick a habitable planet at >= 4 BFS hops from capital (or enforce >= 4 hops by severing shortcuts).
        let bfs = {
            let mut dist = BTreeMap::new();
            let mut q = std::collections::VecDeque::new();
            dist.insert(cap_sid.clone(), 0u32);
            q.push_back(cap_sid.clone());
            while let Some(u) = q.pop_front() {
                let d = dist[&u];
                for nb in base_world.galaxy.systems[&u].neighbors.clone() {
                    if !dist.contains_key(&nb) {
                        dist.insert(nb.clone(), d + 1);
                        q.push_back(nb);
                    }
                }
            }
            dist
        };
        let target_pid = base_world
            .galaxy
            .planets
            .values()
            .filter(|p| p.id != cap_pid && p.habitable && p.owner_polity.is_none())
            .max_by_key(|p| bfs.get(&p.system_id).copied().unwrap_or(0))
            .unwrap()
            .id
            .clone();
        let target_sid = base_world.galaxy.planets[&target_pid].system_id.clone();
        assert!(
            bfs.get(&target_sid).copied().unwrap_or(0) >= 4,
            "expected >=4-hop frontier planet in 36-star galaxy"
        );

        base_world
            .galaxy
            .systems
            .get_mut(&target_sid)
            .unwrap()
            .owner_polity = Some(pid.clone());
        {
            let pl = base_world.galaxy.planets.get_mut(&target_pid).unwrap();
            pl.owner_polity = Some(pid.clone());
            pl.stage = ColonizationStage::Operational;
            pl.population = 1_100;
            init_new_colony_development(pl);
            pl.dev.max_districts = 14;
        }
        base_world.polities.get_mut(&pid).unwrap().pop_pools.insert(
            target_pid.clone(),
            crate::v2::types::PlanetPopPool {
                civilian_persons: 1_100 * crate::v2::types::PERSONS_PER_POP,
                ..Default::default()
            },
        );
        crate::v2::corporate_market::ensure_planet_firms_funded(
            &mut base_world,
            &pid,
            &target_pid,
            false,
            false,
        )
        .unwrap();
        crate::v2::governance::refresh_capital_distances(&mut base_world);
        assert_eq!(used_districts(&base_world.galaxy.planets[&target_pid].dev), 4);
        assert!(base_world.governance.planets[&target_pid].effective_hops >= 4);

        // Helper to insert a clean, capable governor (`greed_bp = 700, ability_bp = 11_200`) whenever needed.
        let ensure_governor = |w: &mut WorldV2, retention_bp: u16, greedy: bool| {
            if w.galaxy.planets[&target_pid].owner_polity.as_deref() != Some(pid.as_str()) {
                return;
            }
            let need_appoint = !matches!(
                w.governance.planets[&target_pid].governance,
                PlanetGovernance::AppointedGov { .. }
            );
            if need_appoint {
                w.governance.candidates.insert(
                    0,
                    crate::v2::types::GovCandidate {
                        id: format!("cand_clean_{}_{}", retention_bp, w.clock.month_index()),
                        name: if greedy {
                            "贪墨巡抚".into()
                        } else {
                            "清廉良臣".into()
                        },
                        ability_bp: 11_200,
                        greed_bp: if greedy { 1_950 } else { 700 },
                        trait_hint: if greedy {
                            "野心勃勃".into()
                        } else {
                            "清廉守礼".into()
                        },
                        expected_salary: Milli::from_int(75),
                    },
                );
                let cid = w.governance.candidates[0].id.clone();
                if let Err(e) =
                    crate::v2::governance::appoint_governor(w, &pid, &target_pid, &cid, Some(retention_bp))
                {
                    let pl = &w.galaxy.planets[&target_pid];
                    panic!(
                        "appoint_governor failed at m={} retention_bp={} greedy={}: {:?} (owner={:?}, stage={:?})",
                        w.clock.month_index(),
                        retention_bp,
                        greedy,
                        e,
                        pl.owner_polity,
                        pl.stage
                    );
                }
            }
        };

        // Branch 1: 4-hop DirectRule
        let mut w_direct = base_world.clone();
        // Branch 2: 5%-retention AppointedGov (starved autonomy)
        let mut w_gov_5 = base_world.clone();
        ensure_governor(&mut w_gov_5, 500, false);
        // Branch 2b: 30%-retention AppointedGov (medium autonomy)
        let mut w_gov_30 = base_world.clone();
        ensure_governor(&mut w_gov_30, 3_000, false);
        // Branch 3: 65%-retention clean, capable AppointedGov (high autonomy)
        let mut w_gov_65 = base_world.clone();
        ensure_governor(&mut w_gov_65, 6_500, false);
        // Branch 4: FeudalFief (`due_bp = 3000`, migrating starter capital noble family paying real charter_fee + freight,
        // investing remaining family principal + 70% retained taxes; court honors `honors_bp = 1200` keeps 4th-gen heir non-revolting!)
        let mut w_feudal = base_world.clone();
        let starter_fam_name = w_feudal
            .ledger
            .exchange
            .families
            .values()
            .next()
            .cloned()
            .unwrap();
        crate::v2::governance::enfeoff_noble(
            &mut w_feudal,
            &pid,
            &target_pid,
            starter_fam_name,
            3_000,
            Milli::ZERO,
        )
        .unwrap();
        for h in w_feudal.governance.houses.values_mut() {
            h.honors_bp = 1_200;
        }
        // Branch 5: 65%-retention greedy AppointedGov (verifies construction does NOT halt + auditable kickbacks!)
        let mut w_gov_greedy = base_world.clone();
        ensure_governor(&mut w_gov_greedy, 6_500, true);

        let weights = V2AiWeights::default();
        let mut greedy_total_skim = Milli::ZERO;
        for m in 0..120 {
            for _ in 0..crate::v2::types::DAYS_PER_MONTH_V2 {
                step_day_v2(&mut w_direct, &weights).unwrap();
                step_day_v2(&mut w_gov_5, &weights).unwrap();
                step_day_v2(&mut w_gov_30, &weights).unwrap();
                step_day_v2(&mut w_gov_65, &weights).unwrap();
                step_day_v2(&mut w_feudal, &weights).unwrap();
                step_day_v2(&mut w_gov_greedy, &weights).unwrap();
            }
            // Re-appoint successor governor promptly when a sitting governor's term expires or dies
            ensure_governor(&mut w_gov_5, 500, false);
            ensure_governor(&mut w_gov_30, 3_000, false);
            ensure_governor(&mut w_gov_65, 6_500, false);
            if let PlanetGovernance::AppointedGov { ref gov_id, .. } =
                w_gov_greedy.governance.planets[&target_pid].governance
            {
                if let Some(g) = w_gov_greedy.governance.governors.get(gov_id) {
                    greedy_total_skim = greedy_total_skim.max(g.cumulative_skim);
                }
            }
            ensure_governor(&mut w_gov_greedy, 6_500, true);
            if m % 24 == 23 {
                w_direct.ledger.verify_invariants().unwrap();
                w_gov_5.ledger.verify_invariants().unwrap();
                w_gov_30.ledger.verify_invariants().unwrap();
                w_gov_65.ledger.verify_invariants().unwrap();
                w_feudal.ledger.verify_invariants().unwrap();
                w_gov_greedy.ledger.verify_invariants().unwrap();
            }
        }

        let dev_score = |w: &WorldV2| -> (u16, u32, u32, u32, i64) {
            let pl = &w.galaxy.planets[&target_pid];
            let built_d: u16 = pl.dev.districts.values().copied().sum();
            let bldgs = pl.dev.buildings.len() as u32;
            let civics: u32 = pl.dev.civic_projects.values().map(|&v| u32::from(v)).sum();
            let total_units = u32::from(built_d) + bldgs + civics;
            (built_d, bldgs, civics, total_units, pl.dev.economy.monthly_gdp.raw())
        };

        let (d_direct, b_direct, c_direct, tot_direct, gdp_direct) = dev_score(&w_direct);
        let (d_gov5, b_gov5, c_gov5, tot_gov5, gdp_gov5) = dev_score(&w_gov_5);
        let (d_gov30, b_gov30, c_gov30, tot_gov30, gdp_gov30) = dev_score(&w_gov_30);
        let (d_gov65, b_gov65, c_gov65, tot_gov65, gdp_gov65) = dev_score(&w_gov_65);
        let (d_feudal, b_feudal, c_feudal, tot_feudal, gdp_feudal) = dev_score(&w_feudal);
        let (d_greedy, _b_greedy, _c_greedy, tot_greedy, _gdp_greedy) = dev_score(&w_gov_greedy);

        eprintln!(
            "[120m Governance Continuum] Direct4Hop: dist={d_direct}/14 bldg={b_direct} civic={c_direct} tot={tot_direct} gdp={} | Gov5%: dist={d_gov5}/14 bldg={b_gov5} civic={c_gov5} tot={tot_gov5} gdp={} | Gov30%: dist={d_gov30}/14 bldg={b_gov30} civic={c_gov30} tot={tot_gov30} gdp={} | Gov65%(Clean): dist={d_gov65}/14 bldg={b_gov65} civic={c_gov65} tot={tot_gov65} gdp={} | Feudal(70%): dist={d_feudal}/14 bldg={b_feudal} civic={c_feudal} tot={tot_feudal} gdp={} | Gov65%(Greedy): dist={d_greedy}/14 tot={tot_greedy} max_skim={}",
            gdp_direct / 1000,
            gdp_gov5 / 1000,
            gdp_gov30 / 1000,
            gdp_gov65 / 1000,
            gdp_feudal / 1000,
            greedy_total_skim.raw() / 1000,
        );

        // 1. Both FeudalFief and 65%-retention clean AppointedGov expand districts well beyond 4/14!
        assert!(
            d_feudal >= 11,
            "FeudalFief must autonomously expand districts well beyond 4 (got {d_feudal})"
        );
        assert!(
            d_gov65 >= 10,
            "65%-retention clean AppointedGov must autonomously expand districts well beyond 4 (got {d_gov65})"
        );
        // 2. Smooth Governance Continuum: Direct4Hop/Gov5% < Gov30% < Gov65%(Clean) (~80%-100% of FeudalFief)!
        assert!(
            d_gov5 < d_gov30 && d_gov30 <= d_gov65,
            "Governor development must scale monotonically with local_retention_bp: 5%({d_gov5}) < 30%({d_gov30}) <= 65%({d_gov65})"
        );
        assert!(
            u32::from(d_gov65) * 100 >= u32::from(d_feudal) * 80,
            "65% clean governor districts ({d_gov65}) must reach >= 80% of FeudalFief districts ({d_feudal})"
        );
        assert!(
            tot_gov65 * 100 >= tot_feudal * 80,
            "65% clean governor total structures ({tot_gov65}) must reach >= 80% of FeudalFief ({tot_feudal})"
        );
        // 3. 5%-retention AppointedGov & 4-hop DirectRule lag far behind!
        assert!(
            d_gov5 + 4 <= d_gov65 && d_direct + 4 <= d_gov65,
            "5%-retention governor ({d_gov5}) and 4-hop DirectRule ({d_direct}) must lag behind 65% governor ({d_gov65})"
        );
        // 4. Greedy 65% governor still builds (does not freeze construction!) while accruing auditable skim!
        assert!(
            d_greedy > 4,
            "Greedy high-retention governor must still construct districts rather than halting completely (got {d_greedy})"
        );
        assert!(
            greedy_total_skim > Milli::ZERO,
            "Greedy governor must accrue auditable skim discoverable by Censorate audit"
        );

        w_direct.ledger.verify_invariants().unwrap();
        w_gov_5.ledger.verify_invariants().unwrap();
        w_gov_30.ledger.verify_invariants().unwrap();
        w_gov_65.ledger.verify_invariants().unwrap();
        w_feudal.ledger.verify_invariants().unwrap();
        w_gov_greedy.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn planetary_hot_reload_override_updates_catalogs_governor_eff_and_planner() {
        use crate::v2::policy_host::{PolicyHost, V2LuaPolicyHost};

        let rules = V2RulesConfig::default();
        let base_gov_eff = governor_efficiency_bp(3, 4_000, 10_000, false, 0, 0, &rules);

        let mut custom = (*CompiledV2Data::official_base()).clone();
        custom.bundle_hash = "test_planetary_hot_reload_override".to_string();
        custom.vassal_governor.governor_retention_max_bp = 4_000;
        if let Some(vg) = custom
            .merged_json_root
            .pointer_mut("/governance/vassal_governor")
            .and_then(|v| v.as_object_mut())
        {
            vg.insert("governor_retention_max_bp".to_string(), serde_json::json!(4000));
            vg.insert(
                "governor_base_dev_reinvest_bp".to_string(),
                serde_json::json!(7800),
            );
        }
        if let Some(city) = custom
            .merged_json_root
            .pointer_mut("/governance/planetary_catalogs/districts/city")
            .and_then(|v| v.as_object_mut())
        {
            city.insert("cost_trade".to_string(), serde_json::json!(150));
        }
        let custom_arc = Arc::new(custom);
        assert_eq!(
            district_spec_with_data(PlanetDistrictKind::City, &custom_arc).cost_trade,
            150
        );
        // Lowering governor_retention_max_bp from 6500 -> 4000 means 4000 retention now hits full max_gov_eff!
        let modded_gov_eff =
            governor_efficiency_bp_with_data(&custom_arc, 3, 4_000, 10_000, false, 0, 0, &rules);
        assert!(modded_gov_eff > base_gov_eff);

        let mut w = new_world_v2(
            "room_plan_hot".into(),
            &GalaxySpec {
                map_seed: "plan_hot_seed".into(),
                system_count: 24,
                empire_count: 2,
                use_static_test_map: false,
            },
            "帝国".into(),
            "船厂".into(),
            false,
            false,
            rules,
        )
        .unwrap();
        let host = V2LuaPolicyHost::compile_and_bake(custom_arc.clone()).unwrap();
        w.bundle_hash = custom_arc.bundle_hash.clone();
        w.bind_runtime(custom_arc, host.luts());

        let cap_pid = w.polities[&w.player_polity_id].capital_planet_id.clone();
        let hint = build_local_dev_policy_hint(
            &w,
            &w.player_polity_id,
            &w.galaxy.planets[&cap_pid],
            false,
            3_000,
            Milli::from_int(1_000),
            true,
            None,
        )
        .unwrap();
        assert_eq!(hint.invest_budget_bp, 7_800);
    }
}
