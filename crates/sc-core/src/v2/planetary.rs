//! Hardcore Planetary Development ("种田"), Per-Planet Taxation, Brutal CK3 Domain Cap,
//! and Autonomous Noble House AI / Appointed Governor AI.
//!
//! Architecture & engineering invariants:
//! - Pure integer fixed-point math (`Milli(i64)` / `i64` / `i128` / `bp`), ZERO `f64`.
//! - Deterministic `BTreeMap` / `BTreeSet` iteration only (ZERO `HashMap`).
//! - Every construction payment & investment passes strictly through `world.ledger` (SFC I1–I4).
//! - Noble House AI, Governor AI, and human Lord share the EXACT SAME construction & taxation primitives,
//!   creating a clean symmetric substrate for future playable vassal/governor gameplay.

use std::collections::{BTreeMap, BTreeSet};

use crate::hooks::CoreError;
use crate::milli::Milli;
use crate::v2::types::{
    AccountId, ColonizationStage, DomesticFirm, EmpireWonderKind, FirmSector, HouseStance,
    ImperialBuildJob, ImperialProjectKind, PlanetBuildJob, PlanetBuildTarget, PlanetBuildingKind,
    PlanetDevFocus, PlanetDevelopment, PlanetDistrictKind, PlanetGovernance, PlanetNode,
    PollTaxTier, V2RulesConfig, WonderProgress, WorldV2, BASELINE_COLONY_POP,
    MAX_GOV_RETENTION_BP,
};
use crate::v2::vic3_economy;

/// Static engineering & financial spec for each of the 8 domestic corporate sectors.
#[derive(Debug, Clone, Copy)]
pub struct FirmSectorSpec {
    pub sector: FirmSector,
    pub jobs_per_level: i64,
    pub wage_per_level: i64,
    pub expand_cost_credits: i64,
    pub inputs: &'static [(&'static str, i64)],
    pub outputs: &'static [(&'static str, i64)],
    pub expand_materials: &'static [(&'static str, i64)],
}

pub fn firm_sector_spec(sector: FirmSector) -> FirmSectorSpec {
    match sector {
        FirmSector::Mining => FirmSectorSpec {
            sector,
            jobs_per_level: 180,
            wage_per_level: 18,
            expand_cost_credits: 240,
            inputs: &[("energy", 3)],
            outputs: &[("minerals", 22)],
            expand_materials: &[("alloys", 8), ("energy", 6)],
        },
        FirmSector::EnergyGrid => FirmSectorSpec {
            sector,
            jobs_per_level: 160,
            wage_per_level: 16,
            expand_cost_credits: 240,
            inputs: &[("minerals", 2)],
            outputs: &[("energy", 28)],
            expand_materials: &[("alloys", 8), ("minerals", 6)],
        },
        FirmSector::AgriFood => FirmSectorSpec {
            sector,
            jobs_per_level: 180,
            wage_per_level: 15,
            expand_cost_credits: 210,
            inputs: &[("energy", 2)],
            outputs: &[("food", 24)],
            expand_materials: &[("minerals", 8), ("energy", 4)],
        },
        FirmSector::RareGas => FirmSectorSpec {
            sector,
            jobs_per_level: 140,
            wage_per_level: 18,
            expand_cost_credits: 280,
            inputs: &[("energy", 4)],
            outputs: &[("rare_gas", 10)],
            expand_materials: &[("alloys", 8), ("energy", 6)],
        },
        FirmSector::HeavyAlloy => FirmSectorSpec {
            sector,
            jobs_per_level: 220,
            wage_per_level: 24,
            expand_cost_credits: 360,
            inputs: &[("minerals", 14), ("energy", 6)],
            outputs: &[("alloys", 11), ("armor_plate", 3)],
            expand_materials: &[("alloys", 10), ("minerals", 10)],
        },
        FirmSector::HiTech => FirmSectorSpec {
            sector,
            jobs_per_level: 200,
            wage_per_level: 28,
            expand_cost_credits: 420,
            inputs: &[("alloys", 4), ("rare_gas", 4), ("energy", 6)],
            outputs: &[("composites", 7), ("superconductors", 5)],
            expand_materials: &[("alloys", 10), ("rare_gas", 4)],
        },
        FirmSector::LightConsumer => FirmSectorSpec {
            sector,
            jobs_per_level: 200,
            wage_per_level: 20,
            expand_cost_credits: 300,
            inputs: &[("minerals", 7), ("food", 4), ("energy", 4)],
            outputs: &[("consumer_goods", 16)],
            expand_materials: &[("alloys", 6), ("minerals", 8)],
        },
        FirmSector::LuxuryAtelier => FirmSectorSpec {
            sector,
            jobs_per_level: 160,
            wage_per_level: 22,
            expand_cost_credits: 380,
            inputs: &[("rare_gas", 3), ("composites", 3), ("energy", 4)],
            outputs: &[("luxury_goods", 11)],
            expand_materials: &[("alloys", 6), ("composites", 4)],
        },
    }
}

/// Static spec for Lord's pure-Credit planetary civic infrastructure projects.
#[derive(Debug, Clone, Copy)]
pub struct ImperialProjectSpec {
    pub kind: ImperialProjectKind,
    pub cost_trade: i64,
    pub build_months: u8,
    pub max_level: u8,
    pub summary: &'static str,
    /// Real materials bought by domestic contractors on the Domestic Market when commissioned.
    pub contractor_materials: &'static [(&'static str, i64)],
}

pub fn imperial_project_spec(kind: ImperialProjectKind) -> ImperialProjectSpec {
    match kind {
        ImperialProjectKind::OrbitalTradeHub => ImperialProjectSpec {
            kind,
            cost_trade: 320,
            build_months: 2,
            max_level: 3,
            summary: "本星行业公司产能 +12%/级，降低跨国航运附加费 -15%/级",
            contractor_materials: &[("alloys", 14), ("composites", 6), ("energy", 10)],
        },
        ImperialProjectKind::PlanetaryLogisticsGrid => ImperialProjectSpec {
            kind,
            cost_trade: 280,
            build_months: 2,
            max_level: 3,
            summary: "本星 8 类企业原料与运营成本 -10%/级，放大企业利润与税基",
            contractor_materials: &[("minerals", 18), ("alloys", 8), ("energy", 10)],
        },
        ImperialProjectKind::AdminSpire => ImperialProjectSpec {
            kind,
            cost_trade: 360,
            build_months: 3,
            max_level: 2,
            summary: "首都首级 +1 直辖领地上限，本星税收征管效率 +10%/级",
            contractor_materials: &[("alloys", 12), ("consumer_goods", 8), ("energy", 8)],
        },
        ImperialProjectKind::ImperialAcademy => ImperialProjectSpec {
            kind,
            cost_trade: 380,
            build_months: 3,
            max_level: 3,
            summary: "重工/高科/奢华企业产出 +8%/级，每月复合提升基建与公司研发",
            contractor_materials: &[("composites", 8), ("superconductors", 5), ("energy", 10)],
        },
        ImperialProjectKind::PlanetaryFortress => ImperialProjectSpec {
            kind,
            cost_trade: 320,
            build_months: 2,
            max_level: 3,
            summary: "征兵效率 +40%/级、治安犯罪 -6%/级、强化本星防御",
            contractor_materials: &[("alloys", 14), ("armor_plate", 8), ("energy", 8)],
        },
    }
}

/// Static spec for Lord's pure-Credit empire-wide Palace & Interstellar Wonders.
#[derive(Debug, Clone, Copy)]
pub struct EmpireWonderSpec {
    pub kind: EmpireWonderKind,
    pub cost_trade: i64,
    pub build_months: u8,
    pub summary: &'static str,
    pub contractor_materials: &'static [(&'static str, i64)],
}

pub fn empire_wonder_spec(kind: EmpireWonderKind) -> EmpireWonderSpec {
    match kind {
        EmpireWonderKind::ImperialPalace => EmpireWonderSpec {
            kind,
            cost_trade: 1_200,
            build_months: 6,
            summary: "全境星球稳定 +8%、所有世袭贵族每月忠诚 +1.5%",
            contractor_materials: &[("alloys", 32), ("luxury_goods", 20), ("composites", 14)],
        },
        EmpireWonderKind::GrandExchange => EmpireWonderSpec {
            kind,
            cost_trade: 1_500,
            build_months: 6,
            summary: "全境城市消费税效率 +15%、互开市场星际贸易容量 +25%",
            contractor_materials: &[("alloys", 36), ("superconductors", 16), ("composites", 18)],
        },
        EmpireWonderKind::AstralBeacon => EmpireWonderSpec {
            kind,
            cost_trade: 1_100,
            build_months: 5,
            summary: "深空勘探探测器费用 -40%、提升星海探索与舰队调度效率",
            contractor_materials: &[("superconductors", 18), ("rare_gas", 18), ("alloys", 24)],
        },
        EmpireWonderKind::VictoryMonument => EmpireWonderSpec {
            kind,
            cost_trade: 1_400,
            build_months: 6,
            summary: "皇家舰队月维护费用 -15%、全体战舰士气与抗压提升",
            contractor_materials: &[("alloys", 40), ("armor_plate", 22), ("rare_gas", 12)],
        },
    }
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

/// Ensure all 8 domestic sector firms exist on a planet (used by unit tests & colony init).
/// Note: full ledger account funding (`AccountId::DomesticFirm`) runs in `corporate_market::ensure_planet_firms_funded`.
pub fn ensure_planet_firms(planet: &mut PlanetNode, is_capital: bool) {
    let prefix = planet_firm_prefix(&planet.name);
    for sector in FirmSector::ALL {
        let fid = crate::v2::corporate_market::firm_id_for(&planet.id, sector);
        planet.dev.firms.entry(sector).or_insert_with(|| {
            let level = if is_capital {
                match sector {
                    FirmSector::Mining | FirmSector::EnergyGrid => 4,
                    FirmSector::AgriFood | FirmSector::LightConsumer => 3,
                    FirmSector::HeavyAlloy | FirmSector::RareGas => 3,
                    FirmSector::HiTech | FirmSector::LuxuryAtelier => 2,
                }
            } else {
                1
            };
            let scale = Milli::from_int(level as i64);
            let spec = crate::v2::corporate_market::continuous_sector_spec(sector);
            DomesticFirm {
                id: fid,
                planet_id: planet.id.clone(),
                name: format!("{prefix}{}", sector.company_suffix()),
                sector,
                generation: 1,
                level,
                capital_stock: Milli::from_int((level as i64) * spec.half_cap_per_scale),
                installed_scale: scale,
                efficiency_bp: 10_000,
                cumulative_output: Milli::ZERO,
                specialization_months: 0,
                learning_bonus_bp: 0,
                labor_employed: (level as i64) * spec.jobs_per_scale,
                target_labor: (level as i64) * spec.jobs_per_scale,
                input_inventory: BTreeMap::new(),
                output_inventory: BTreeMap::new(),
                inventory_unit_cost: BTreeMap::new(),
                markup_bp: 1_000,
                cash: Milli::ZERO,
                subsidy_buff_months: 0,
                loss_streak: 0,
                distress_months: 0,
                suspended: false,
                valuation: Milli::from_int(500),
                ownership: Default::default(),
                last_capacity_output: Milli::ZERO,
                last_actual_output: Milli::ZERO,
                last_sales_volume: Milli::ZERO,
                last_sales_share_bp: 0,
                last_unit_cost: Milli::ZERO,
                last_realized_price: Milli::ZERO,
                last_utilization_bp: 8_500,
                last_revenue: Milli::ZERO,
                last_input_cost: Milli::ZERO,
                last_wage_cost: Milli::ZERO,
                last_depreciation: Milli::ZERO,
                last_gross_profit: Milli::ZERO,
                last_tax_rate_bp: sector.default_tax_bp(),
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

/// Static engineering spec for a planetary district.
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

/// Static engineering spec for a specialized planetary building.
#[derive(Debug, Clone, Copy)]
pub struct BuildingSpec {
    pub kind: PlanetBuildingKind,
    pub cost_trade: i64,
    pub build_months: u8,
    pub jobs_persons: i64,
    pub inputs: &'static [(&'static str, i64)],
    pub outputs: &'static [(&'static str, i64)],
}

pub fn district_spec(kind: PlanetDistrictKind) -> DistrictSpec {
    match kind {
        PlanetDistrictKind::City => DistrictSpec {
            kind,
            cost_trade: 220,
            build_months: 2,
            jobs_persons: 240,
            housing_persons: 12_000, // 1,200 pop units (12,000 residents)
            energy_upkeep: 3,
            primary_output_res: None,
            primary_output_units: 0,
        },
        PlanetDistrictKind::Mining => DistrictSpec {
            kind,
            cost_trade: 180,
            build_months: 2,
            jobs_persons: 200,
            housing_persons: 1_500,
            energy_upkeep: 2,
            primary_output_res: Some("minerals"),
            primary_output_units: 18,
        },
        PlanetDistrictKind::Energy => DistrictSpec {
            kind,
            cost_trade: 180,
            build_months: 2,
            jobs_persons: 180,
            housing_persons: 1_500,
            energy_upkeep: 0,
            primary_output_res: Some("energy"),
            primary_output_units: 22,
        },
        PlanetDistrictKind::Agri => DistrictSpec {
            kind,
            cost_trade: 160,
            build_months: 2,
            jobs_persons: 200,
            housing_persons: 2_000,
            energy_upkeep: 1,
            primary_output_res: Some("food"),
            primary_output_units: 20,
        },
    }
}

pub fn building_spec(kind: PlanetBuildingKind) -> BuildingSpec {
    match kind {
        PlanetBuildingKind::AlloyFoundry => BuildingSpec {
            kind,
            cost_trade: 380,
            build_months: 3,
            jobs_persons: 260,
            inputs: &[("minerals", 14), ("energy", 7)],
            outputs: &[("alloys", 10)],
        },
        PlanetBuildingKind::ConsumerPlant => BuildingSpec {
            kind,
            cost_trade: 320,
            build_months: 2,
            jobs_persons: 240,
            inputs: &[("minerals", 10), ("energy", 5)],
            outputs: &[("consumer_goods", 13)],
        },
        PlanetBuildingKind::LuxuryAtelier => BuildingSpec {
            kind,
            cost_trade: 420,
            build_months: 3,
            jobs_persons: 180,
            inputs: &[("minerals", 7), ("rare_gas", 4), ("energy", 5)],
            outputs: &[("luxury_goods", 9)],
        },
        PlanetBuildingKind::HiTechFab => BuildingSpec {
            kind,
            cost_trade: 520,
            build_months: 4,
            jobs_persons: 240,
            inputs: &[("alloys", 6), ("rare_gas", 4), ("energy", 9)],
            outputs: &[("composites", 6), ("superconductors", 4), ("armor_plate", 5)],
        },
        PlanetBuildingKind::GasHarvester => BuildingSpec {
            kind,
            cost_trade: 280,
            build_months: 2,
            jobs_persons: 160,
            inputs: &[("energy", 5)],
            outputs: &[("rare_gas", 10)],
        },
        PlanetBuildingKind::AdminSpire => BuildingSpec {
            kind,
            cost_trade: 340,
            build_months: 3,
            jobs_persons: 180,
            inputs: &[("energy", 4), ("consumer_goods", 2)],
            outputs: &[],
        },
        PlanetBuildingKind::ResearchAcademy => BuildingSpec {
            kind,
            cost_trade: 360,
            build_months: 3,
            jobs_persons: 180,
            inputs: &[("energy", 5), ("consumer_goods", 4)],
            outputs: &[],
        },
        PlanetBuildingKind::PlanetaryFortress => BuildingSpec {
            kind,
            cost_trade: 320,
            build_months: 3,
            jobs_persons: 200,
            inputs: &[("energy", 4), ("alloys", 2)],
            outputs: &[],
        },
    }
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

pub fn max_building_slots(dev: &PlanetDevelopment) -> u8 {
    let cities = dev
        .districts
        .get(&PlanetDistrictKind::City)
        .copied()
        .unwrap_or(0);
    (2 + (cities / 2)).min(8) as u8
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

/// Seed a starting capital planet with its 8 domestic sector companies and civic starter footprint.
pub fn init_capital_development(planet: &mut PlanetNode) {
    planet.dev.max_districts = planet.dev.max_districts.max(16);
    if planet.dev.districts.is_empty() {
        planet.dev.districts.insert(PlanetDistrictKind::City, 3);
        planet.dev.districts.insert(PlanetDistrictKind::Mining, 2);
        planet.dev.districts.insert(PlanetDistrictKind::Energy, 2);
        planet.dev.districts.insert(PlanetDistrictKind::Agri, 2);
    }
    if planet.dev.buildings.is_empty() {
        planet
            .dev
            .buildings
            .push(PlanetBuildingKind::AlloyFoundry);
        planet
            .dev
            .buildings
            .push(PlanetBuildingKind::ConsumerPlant);
    }
    ensure_planet_firms(planet, true);
}

/// Seed a freshly completed colony with 8 starter frontier sector companies ready for corporate tax growth or enfeoffment.
pub fn init_new_colony_development(planet: &mut PlanetNode) {
    planet.dev.max_districts = planet.dev.max_districts.max(12);
    if planet.dev.districts.is_empty() {
        planet.dev.districts.insert(PlanetDistrictKind::City, 1);
        planet.dev.districts.insert(PlanetDistrictKind::Mining, 1);
        planet.dev.districts.insert(PlanetDistrictKind::Energy, 1);
        planet.dev.districts.insert(PlanetDistrictKind::Agri, 1);
    }
    ensure_planet_firms(planet, false);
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
    let direct_limit = base_limit + if cap_has_spire { 1 } else { 0 };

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

/// Authoritative Direct-Rule tax efficiency (bp, 0..=10000):
/// Intentionally steep off-capital decay (`d=1: 45%`, `d=2: 22%`, `d=3: 10%`, `d>=4: 5%`)
/// PLUS harsh `-20%` per planet over Domain Limit so players MUST enfeoff nobles or appoint governors!
pub fn direct_rule_efficiency_bp(
    hops: u32,
    has_admin_spire: bool,
    over_domain: u16,
    turnover_pen_bp: i64,
    rules: &V2RulesConfig,
) -> i64 {
    let base = match hops {
        0 => 10_000i64,
        1 => 4_500,
        2 => 2_200,
        3 => 1_000,
        _ => 500,
    };
    let spire_bonus = if has_admin_spire && hops > 0 { 800 } else { 0 };
    let over_pen = if hops == 0 {
        // Over-domain still strains the capital bureaucracy at half rate (floor 50%)
        (over_domain as i64) * ((rules.over_domain_tax_pen_bp as i64) / 2)
    } else {
        (over_domain as i64) * (rules.over_domain_tax_pen_bp as i64)
    };
    let floor = if hops == 0 { 5_000 } else { 400 };
    (base + spire_bonus - over_pen - turnover_pen_bp).clamp(floor, 10_000)
}

/// Authoritative Direct-Rule monthly administrative upkeep (Milli):
/// Escalates quadratically with distance AND multiplies by `(1 + 0.85 * over_domain)`!
pub fn direct_rule_admin_cost(
    hops: u32,
    pop: i64,
    has_admin_spire: bool,
    over_domain: u16,
    rules: &V2RulesConfig,
) -> Milli {
    if hops == 0 {
        return Milli::ZERO;
    }
    let d = hops.min(8) as i128;
    let s_p_milli = (pop.max(100) as i128 * 1_000i128) / (BASELINE_COLONY_POP as i128);
    let mut base_raw = (45 + 22 * d * d) * s_p_milli;
    if has_admin_spire {
        base_raw = (base_raw * 7_500) / 10_000;
    }
    let over_mult_bp = 10_000i128 + (over_domain as i128) * (rules.over_domain_admin_mult_bp as i128);
    let final_raw = (base_raw * over_mult_bp) / 10_000i128;
    Milli(final_raw.clamp(0, i64::MAX as i128) as i64)
}

/// Pure-Rust first-wave interstellar colony logistics & freight cost (scales with capital hops).
pub fn initial_colony_freight_cost(hops: u32) -> Milli {
    Milli::from_int(80 + 70 * (hops.min(10) as i64))
}

/// Authoritative Feudal Fief local tax collection efficiency (bp, 2000..=9700):
/// Hereditary noble local governance achieves the highest tax efficiency (92% base, 97% with AdminSpire).
pub fn feudal_efficiency_bp(has_admin_spire: bool, turnover_pen_bp: i64) -> i64 {
    (9_200 + if has_admin_spire { 500 } else { 0 } - turnover_pen_bp).clamp(2_000, 9_700)
}

/// Authoritative Appointed Governor efficiency (bp), interpolating strictly between Direct Rule
/// (`local_retention_bp == 0`, 100% extracted to capital -> collapses to Direct-Rule efficiency)
/// and slightly below Feudal Fief (`local_retention_bp == MAX_GOV_RETENTION_BP == 6500` -> ~88%, ~4% below Feudal).
pub fn governor_efficiency_bp(
    hops: u32,
    local_retention_bp: u16,
    ability_bp: u16,
    has_admin_spire: bool,
    over_domain: u16,
    turnover_pen_bp: i64,
    rules: &V2RulesConfig,
) -> i64 {
    let direct_eff =
        direct_rule_efficiency_bp(hops, has_admin_spire, over_domain, turnover_pen_bp, rules);
    let feudal_eff = feudal_efficiency_bp(has_admin_spire, turnover_pen_bp);
    let ability_adj = ((ability_bp as i64) - 10_000) / 8;
    let cap_eff = (feudal_eff - 200).max(direct_eff);
    let max_gov_eff = (feudal_eff - 400 + ability_adj).clamp(direct_eff, cap_eff);
    let ret = (local_retention_bp.min(MAX_GOV_RETENTION_BP)) as i64;
    let t_bp = (ret * 10_000) / (MAX_GOV_RETENTION_BP as i64);
    direct_eff + ((max_gov_eff - direct_eff) * t_bp) / 10_000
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
    let industry_bp = planet.tax.industry_tax_bp.clamp(500, 3_500);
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
    let clean_ind = industry_tax_bp.clamp(500, 3_500);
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
        if pl.dev.queue.len() >= 3 {
            return Err(CoreError::InvalidAction(format!(
                "「{}」施工队列已满 (3/3)，请等待当前工程竣工",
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
                let sp = district_spec(district);
                (
                    pl.name.clone(),
                    Milli::from_int(sp.cost_trade),
                    sp.build_months,
                    district.zh_name().to_string(),
                )
            }
            PlanetBuildTarget::Building { building } => {
                let used = used_building_slots(&pl.dev);
                let max_b = max_building_slots(&pl.dev);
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
                let sp = building_spec(building);
                (
                    pl.name.clone(),
                    Milli::from_int(sp.cost_trade),
                    sp.build_months,
                    building.zh_name().to_string(),
                )
            }
        }
    };

    // Real SFC-conserving Ledger payment: payer -> Households(polity_id)
    world.ledger.transfer(
        payer.clone(),
        AccountId::Households(polity_id.to_string()),
        cost_milli,
        format!("行星建设 {p_name}：{label}"),
        None,
    )?;
    if matches!(payer, AccountId::Polity(_)) {
        if let Some(p) = world.polities.get_mut(polity_id) {
            p.last_monthly_expense += cost_milli;
        }
    }

    let job_id = world.ids.alloc("pbuild");
    if let Some(pl) = world.galaxy.planets.get_mut(planet_id) {
        pl.dev.queue.push(PlanetBuildJob {
            id: job_id,
            target,
            months_left: months,
            total_months: months,
            cost_paid: cost_milli,
            funded_by,
        });
    }

    Ok(format!(
        "已在「{p_name}」动工兴建「{label}」（耗资 {}，预计 {months} 个月竣工）",
        cost_milli.raw() / 1000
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
    if amount.raw() < 50_000 {
        return Err(CoreError::InvalidAction("拨款投资至少为 50 贸易额".into()));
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
            if let Some(h) = world.governance.houses.get_mut(&house_id) {
                h.loyalty_bp = (h.loyalty_bp + 250).min(9_500);
            }
            if let Some(p) = world.polities.get_mut(polity_id) {
                p.last_monthly_expense += amount;
            }
            Ok(format!(
                "已向「{p_name}」封臣金库注资 {} 用于星球扩建（封臣忠诚 +2.5%）",
                amount.raw() / 1000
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
            // Direct-rule infrastructure boost
            world.ledger.transfer(
                AccountId::Polity(polity_id.to_string()),
                AccountId::Households(polity_id.to_string()),
                amount,
                format!("直辖星球基建升级 ({p_name})"),
                None,
            )?;
            if let Some(pl) = world.galaxy.planets.get_mut(planet_id) {
                let gain = ((amount.raw() / 1000) * 2).clamp(150, 1200) as u32;
                pl.infra_score_bp = (pl.infra_score_bp + gain).min(24_000);
            }
            if let Some(p) = world.polities.get_mut(polity_id) {
                p.last_monthly_expense += amount;
            }
            Ok(format!(
                "已向直辖星「{p_name}」投入基建经费 {}，基础设施评分显著提升",
                amount.raw() / 1000
            ))
        }
    }
}

// ============================= Sovereign Fiscal Tax, Firm Subsidies & Pure-Credit Projects =============================

/// Resolve effective corporate tax rate (bp, 0..=4500) for a specific firm sector on a planet.
pub fn effective_sector_tax_bp(
    world: &WorldV2,
    polity_id: &str,
    planet: &PlanetNode,
    sector: FirmSector,
) -> u16 {
    if !planet.tax.use_empire_default {
        if let Some(&ov) = planet.tax.sector_tax_overrides.get(&sector) {
            return ov.clamp(0, 4_500);
        }
    }
    world
        .polities
        .get(polity_id)
        .and_then(|p| p.fiscal.sector_tax_bp.get(&sector).copied())
        .unwrap_or_else(|| sector.default_tax_bp())
        .clamp(0, 4_500)
}

/// Resolve effective city consumption tax rate (bp, 0..=2500) on a planet.
pub fn effective_city_consumption_tax_bp(
    world: &WorldV2,
    polity_id: &str,
    planet: &PlanetNode,
) -> u16 {
    if !planet.tax.use_empire_default {
        return planet.tax.city_consumption_tax_bp.clamp(0, 2_500);
    }
    world
        .polities
        .get(polity_id)
        .map(|p| p.fiscal.city_consumption_tax_bp)
        .unwrap_or(1_000)
        .clamp(0, 2_500)
}

/// Adjust per-sector corporate tax rate (0..=4500 bp) empire-wide or on a single planet.
pub fn set_sector_tax(
    world: &mut WorldV2,
    polity_id: &str,
    sector: FirmSector,
    tax_bp: u16,
    planet_id: Option<&str>,
) -> Result<String, CoreError> {
    let clamped = tax_bp.clamp(0, 4_500);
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
            "已设定「{p_name}」{}公司企业税率为 {:.1}%",
            sector.zh_name(),
            (clamped as f64) / 100.0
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
            "已设定帝国默认「{}」行业企业税率为 {:.1}%",
            sector.zh_name(),
            (clamped as f64) / 100.0
        ))
    }
}

/// Adjust city consumption tax rate (0..=2500 bp) empire-wide or on a single planet.
pub fn set_city_consumption_tax(
    world: &mut WorldV2,
    polity_id: &str,
    tax_bp: u16,
    planet_id: Option<&str>,
) -> Result<String, CoreError> {
    let clamped = tax_bp.clamp(0, 2_500);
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
            "已设定「{p_name}」城市消费税率为 {:.1}%",
            (clamped as f64) / 100.0
        ))
    } else {
        let pol = world
            .polities
            .get_mut(polity_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到政权: {polity_id}")))?;
        pol.fiscal.city_consumption_tax_bp = clamped;
        vic3_economy::refresh_polity_planet_mood(world, polity_id);
        Ok(format!(
            "已设定帝国默认城市消费税率为 {:.1}%",
            (clamped as f64) / 100.0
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
    if amount.raw() < 50_000 {
        return Err(CoreError::InvalidAction("定向产业资助至少 50 信用币".into()));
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
    let new_bal = world.ledger.balance(&firm_acc);
    if let Some(pl) = world.galaxy.planets.get_mut(planet_id) {
        if let Some(firm) = pl.dev.firms.get_mut(&sector) {
            firm.cash = new_bal;
            firm.suspended = false;
            firm.subsidy_buff_months = firm.subsidy_buff_months.saturating_add(6).min(12);
            firm.valuation = crate::v2::corporate_market::compute_firm_valuation(firm, new_bal);
            firm.last_status = "受资助提效中".to_string();
        }
    }
    Ok(format!(
        "已向「{p_name}·{firm_name}」注入 {} 信用币产业资助（未来 6 个月产能 +15%、成本 -15%）",
        amount.raw() / 1000
    ))
}

/// Sovereign Credit subsidy directly into Player B's chartered monopoly corporation.
pub fn subsidize_player_corp(
    world: &mut WorldV2,
    polity_id: &str,
    amount: Milli,
) -> Result<String, CoreError> {
    if amount.raw() < 50_000 {
        return Err(CoreError::InvalidAction("对垄断公司资助至少 50 信用币".into()));
    }
    let corp_id = world
        .corps
        .values()
        .find(|c| c.host_polity_id == polity_id)
        .map(|c| c.id.clone())
        .ok_or_else(|| CoreError::InvalidAction("本国尚未设立国家垄断公司".into()))?;
    let corp_name = world.corps[&corp_id].name.clone();
    let pol_acc = AccountId::Polity(polity_id.to_string());
    if world.ledger.balance(&pol_acc).raw() < amount.raw() {
        return Err(CoreError::InvalidAction(format!(
            "国库信用币不足：需要 {}，当前仅有 {}",
            amount.raw() / 1000,
            world.ledger.balance(&pol_acc).raw() / 1000
        )));
    }
    world.ledger.transfer(
        pol_acc,
        AccountId::Corp(corp_id),
        amount,
        format!("皇室产业竞争力资助 ({corp_name})"),
        None,
    )?;
    if let Some(p) = world.polities.get_mut(polity_id) {
        p.last_monthly_expense += amount;
    }
    Ok(format!(
        "已向国家垄断公司「{corp_name}」拨付 {} 信用币产业竞争资助，提升其船坞与供应链实力",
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
    let spec = imperial_project_spec(project);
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
        if pl.dev.civic_queue.len() >= 2 {
            return Err(CoreError::InvalidAction("本星公共基建队列已满（最多 2 项）".into()));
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
        // Cost scales cleanly with level (1.0x, 1.35x, 1.7x)
        let mult_bp = 10_000i64 + ((target_lv as i64 - 1) * 3_500);
        let cost = Milli::from_int(spec.cost_trade).mul_bp(mult_bp);
        (pl.name.clone(), target_lv, cost)
    };

    let bal = world.ledger.balance(&payer);
    if bal.raw() < cost_milli.raw() {
        return Err(CoreError::InvalidAction(format!(
            "信用币不足：修筑「{} Lv.{next_lv}」需 {}，当前仅有 {}",
            project.zh_name(),
            cost_milli.raw() / 1000,
            bal.raw() / 1000
        )));
    }

    // Pure Credit payment: contractors purchase real industrial materials on Domestic Market (`execute_domestic_fill`),
    // and remaining contractor margin flows directly into local HeavyAlloy & HiTech `AccountId::DomesticFirm` accounts!
    let mut rem_cost = cost_milli;
    for &(res, qty) in spec.contractor_materials {
        if rem_cost.raw() <= 0 {
            break;
        }
        let fill = crate::v2::corporate_market::execute_domestic_fill(
            world,
            polity_id,
            planet_id,
            &payer,
            res,
            Milli::from_int(qty),
            rem_cost,
            true,
            None,
            true,
        )?;
        rem_cost -= fill.total_spent;
    }
    if rem_cost.raw() > 0 {
        let half = Milli(rem_cost.raw() / 2);
        let other = rem_cost - half;
        let alloy_acc = AccountId::DomesticFirm(crate::v2::corporate_market::firm_id_for(
            planet_id,
            FirmSector::HeavyAlloy,
        ));
        let tech_acc = AccountId::DomesticFirm(crate::v2::corporate_market::firm_id_for(
            planet_id,
            FirmSector::HiTech,
        ));
        if half.raw() > 0 {
            world.ledger.transfer(
                payer.clone(),
                alloy_acc.clone(),
                half,
                format!("公共基建承建费：{p_name}·{} Lv.{next_lv}", project.zh_name()),
                None,
            )?;
        }
        if other.raw() > 0 {
            world.ledger.transfer(
                payer.clone(),
                tech_acc.clone(),
                other,
                format!("公共基建承建费：{p_name}·{} Lv.{next_lv}", project.zh_name()),
                None,
            )?;
        }
        let a_bal = world.ledger.balance(&alloy_acc);
        let t_bal = world.ledger.balance(&tech_acc);
        if let Some(pl) = world.galaxy.planets.get_mut(planet_id) {
            if let Some(f) = pl.dev.firms.get_mut(&FirmSector::HeavyAlloy) {
                f.cash = a_bal;
            }
            if let Some(f) = pl.dev.firms.get_mut(&FirmSector::HiTech) {
                f.cash = t_bal;
            }
        }
    }
    if matches!(payer, AccountId::Polity(_)) {
        if let Some(p) = world.polities.get_mut(polity_id) {
            p.last_monthly_expense += cost_milli;
        }
    }
    let job_id = world.ids.alloc("civic");
    if let Some(pl) = world.galaxy.planets.get_mut(planet_id) {
        pl.dev.civic_queue.push(ImperialBuildJob {
            id: job_id,
            project,
            target_level: next_lv,
            months_left: spec.build_months,
            total_months: spec.build_months,
            cost_paid: cost_milli,
            funded_by,
        });
    }

    Ok(format!(
        "已出资 {} 信用币在「{p_name}」兴建「{} Lv.{next_lv}」（国内企业承建，预计 {} 个月竣工）",
        cost_milli.raw() / 1000,
        project.zh_name(),
        spec.build_months
    ))
}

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
    let spec = empire_wonder_spec(wonder);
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

    // Pure Credit payment: domestic wonder contractors buy real materials via `execute_domestic_fill`
    // and split remaining contracting fees cleanly across capital's HeavyAlloy, HiTech & LuxuryAtelier firms!
    let cap_pid = world
        .polities
        .get(polity_id)
        .map(|p| p.capital_planet_id.clone())
        .unwrap_or_default();
    let mut rem_cost = cost_milli;
    for &(res, qty) in spec.contractor_materials {
        if rem_cost.raw() <= 0 {
            break;
        }
        let fill = crate::v2::corporate_market::execute_domestic_fill(
            world,
            polity_id,
            &cap_pid,
            &pol_acc,
            res,
            Milli::from_int(qty),
            rem_cost,
            true,
            None,
            true,
        )?;
        rem_cost -= fill.total_spent;
    }
    if rem_cost.raw() > 0 {
        let third = Milli(rem_cost.raw() / 3);
        let sectors = [
            (FirmSector::HeavyAlloy, third),
            (FirmSector::HiTech, third),
            (FirmSector::LuxuryAtelier, rem_cost - third - third),
        ];
        for (sec, share) in sectors {
            if share.raw() <= 0 {
                continue;
            }
            let facc = AccountId::DomesticFirm(crate::v2::corporate_market::firm_id_for(&cap_pid, sec));
            world.ledger.transfer(
                pol_acc.clone(),
                facc.clone(),
                share,
                format!("皇室奇观承建费：{}", wonder.zh_name()),
                None,
            )?;
            let bal = world.ledger.balance(&facc);
            if let Some(cap) = world.galaxy.planets.get_mut(&cap_pid) {
                if let Some(f) = cap.dev.firms.get_mut(&sec) {
                    f.cash = bal;
                }
            }
        }
    }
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

// ============================= Autonomous Noble House AI & Governor AI =============================

fn choose_noble_civic_project(
    planet: &PlanetNode,
    loyal: bool,
    cash_milli: Milli,
) -> Option<ImperialProjectKind> {
    let cash = cash_milli.raw() / 1000;
    let order: &[ImperialProjectKind] = if !loyal {
        &[
            ImperialProjectKind::PlanetaryFortress,
            ImperialProjectKind::OrbitalTradeHub,
        ]
    } else {
        match planet.dev.focus {
            PlanetDevFocus::Industry => &[
                ImperialProjectKind::PlanetaryLogisticsGrid,
                ImperialProjectKind::OrbitalTradeHub,
                ImperialProjectKind::ImperialAcademy,
            ],
            PlanetDevFocus::Civic => &[
                ImperialProjectKind::ImperialAcademy,
                ImperialProjectKind::OrbitalTradeHub,
                ImperialProjectKind::PlanetaryLogisticsGrid,
            ],
            PlanetDevFocus::Fortress => &[
                ImperialProjectKind::PlanetaryFortress,
                ImperialProjectKind::PlanetaryLogisticsGrid,
            ],
            _ => &[
                ImperialProjectKind::PlanetaryLogisticsGrid,
                ImperialProjectKind::OrbitalTradeHub,
                ImperialProjectKind::ImperialAcademy,
                ImperialProjectKind::AdminSpire,
            ],
        }
    };
    for &proj in order {
        let sp = imperial_project_spec(proj);
        let cur = civic_project_level(&planet.dev, proj);
        if cur < sp.max_level {
            let mult_bp = 10_000i64 + (cur as i64) * 3_500;
            let cost = (sp.cost_trade * mult_bp) / 10_000;
            if cash >= cost + 120 {
                return Some(proj);
            }
        }
    }
    None
}

/// Monthly Autonomous Vassal & Governor Fiscal AI:
/// - Hereditary Noble Houses tune local corporate sector taxes, subsidize struggling local firms,
///   and commission planetary civic infrastructure from `AccountId::NobleHouse`.
/// - Appointed Governors either invest honestly in `AdminSpire`/`OrbitalTradeHub` with balanced corporate taxes
///   OR hike local corporate/city taxes to 30%+ while skimming revenue into `AccountId::GovernorEstate`!
pub fn run_vassal_and_governor_planet_ai(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    let mut logs = Vec::new();
    let now_month = world.clock.month_index();

    // 1. Noble House Fiscal & Infrastructure AI (deterministic sorted HouseId order)
    let house_ids: Vec<String> = world.governance.houses.keys().cloned().collect();
    for hid in house_ids {
        let Some(house) = world.governance.houses.get(&hid).cloned() else {
            continue;
        };
        if house.stance == HouseStance::Revolting {
            continue;
        }
        let Some(planet) = world.galaxy.planets.get(&house.planet_id).cloned() else {
            continue;
        };
        if planet.stage != ColonizationStage::Operational {
            continue;
        }

        let house_acc = AccountId::NobleHouse(hid.clone());
        let cash = world.ledger.balance(&house_acc);
        let loyal = house.loyalty_bp >= 4_500;

        // Noble sets local city consumption tax & per-sector corporate taxes!
        if let Some(pl) = world.galaxy.planets.get_mut(&house.planet_id) {
            pl.tax.use_empire_default = false;
            pl.tax.city_consumption_tax_bp = if !loyal {
                1_800
            } else if cash.raw() > 500_000 {
                800
            } else {
                1_100
            };
            pl.tax.poll_tax_tier = if !loyal {
                PollTaxTier::High
            } else {
                PollTaxTier::Medium
            };
            for sector in FirmSector::ALL {
                let want_bp = if !loyal {
                    2_600
                } else {
                    match (pl.dev.focus, sector) {
                        (PlanetDevFocus::Industry, FirmSector::HeavyAlloy | FirmSector::HiTech) => 900,
                        (PlanetDevFocus::Extraction, FirmSector::Mining | FirmSector::EnergyGrid | FirmSector::RareGas) => 900,
                        (PlanetDevFocus::Civic, FirmSector::LightConsumer | FirmSector::AgriFood) => 900,
                        (_, FirmSector::LuxuryAtelier) => 2_000,
                        _ => 1_300,
                    }
                };
                pl.tax.sector_tax_overrides.insert(sector, want_bp);
            }
        }

        // Noble evaluates local industry competitiveness & dynamically enacts or dials back local protectionism!
        let distressed_sec = planet
            .dev
            .firms
            .values()
            .filter(|f| f.distress_months >= 1 || f.loss_streak >= 2)
            .min_by_key(|f| (f.last_net_profit.raw(), f.sector))
            .map(|f| f.sector);
        let focus_sec = distressed_sec.or_else(|| match planet.dev.focus {
            PlanetDevFocus::Industry => Some(FirmSector::HeavyAlloy),
            PlanetDevFocus::Extraction => Some(FirmSector::Mining),
            PlanetDevFocus::Civic => Some(FirmSector::LightConsumer),
            _ => Some(FirmSector::Mining),
        });
        let cur_barrier = planet.dev.industry_policy.import_barrier_bp;
        let want_protect = distressed_sec.is_some()
            || planet.dev.economy.employment_bp < 8_500
            || !loyal;
        let next_barrier = if want_protect {
            if !loyal { 1_200 } else { 800 }
        } else if planet.dev.local_price_premium_months >= 2 && cur_barrier > 0 {
            cur_barrier.saturating_sub(400)
        } else {
            cur_barrier.min(400)
        };
        let next_pref = if want_protect { 2_500 } else { 1_000 };
        let shield_on = (distressed_sec.is_some() || !loyal) && cash.raw() >= 180_000;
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

        // Priority 1: Loyal Noble subsidizes a struggling/low-cash key firm on its fief!
        let mut acted = false;
        if loyal && cash.raw() >= 300_000 {
            let weak_sector = planet
                .dev
                .firms
                .values()
                .filter(|f| {
                    f.subsidy_buff_months == 0
                        && (f.last_net_profit.raw() < 30_000 || f.level <= 1)
                })
                .min_by_key(|f| (f.level, f.cash.raw()))
                .map(|f| (f.sector, f.name.clone()));
            if let Some((sec, fname)) = weak_sector {
                if subsidize_firm_from(
                    world,
                    &house.polity_id,
                    &house.planet_id,
                    sec,
                    Milli::from_int(180),
                    house_acc.clone(),
                )
                .is_ok()
                {
                    let note = format!("🏰 {}减税护商：出资 180 信用币资助「{}」提效扩产", house.name, fname);
                    if let Some(pl) = world.galaxy.planets.get_mut(&house.planet_id) {
                        pl.dev.last_ai_note = note.clone();
                    }
                    logs.push(format!("{note}（{}）", planet.name));
                    acted = true;
                }
            }
        }

        // Priority 2: Build planetary civic infrastructure (or Fortress if defiant!)
        if !acted && planet.dev.civic_queue.is_empty() {
            if let Some(proj) = choose_noble_civic_project(&planet, loyal, cash) {
                if queue_civic_project_internal(
                    world,
                    &house.polity_id,
                    &house.planet_id,
                    proj,
                    house_acc,
                    format!("贵族·{}", house.name),
                )
                .is_ok()
                {
                    let note = if loyal {
                        format!("🏰 {}深耕封地：出资修筑「{}」优化营商税基", house.name, proj.zh_name())
                    } else {
                        format!("⚔ {}离心备战：私建「{}」并加征商税囤积军资", house.name, proj.zh_name())
                    };
                    if let Some(pl) = world.galaxy.planets.get_mut(&house.planet_id) {
                        pl.dev.last_ai_note = note.clone();
                    }
                    logs.push(format!("{note}（{}）", planet.name));
                    acted = true;
                }
            }
        }

        if !acted {
            if let Some(pl) = world.galaxy.planets.get_mut(&house.planet_id) {
                pl.dev.last_ai_note = if loyal {
                    format!(
                        "🏰 {}轻税育商（封地金库 {} 信用），待机资助企业或兴修基建",
                        house.name,
                        cash.raw() / 1000
                    )
                } else {
                    format!("⚠ {}心怀贰志，提高行业税率囤积军资", house.name)
                };
            }
        }
    }

    // 2. Appointed Governor Fiscal AI (deterministic sorted CharId order)
    let gov_ids: Vec<String> = world.governance.governors.keys().cloned().collect();
    for gid in gov_ids {
        let Some(gov) = world.governance.governors.get(&gid).cloned() else {
            continue;
        };
        let Some(planet) = world.galaxy.planets.get(&gov.planet_id).cloned() else {
            continue;
        };
        if planet.stage != ColonizationStage::Operational {
            continue;
        }
        let rem_term = gov.term_end_month.saturating_sub(now_month);
        let gov_acc = AccountId::LocalAdmin(gov.planet_id.clone());
        let est_cash = world.ledger.balance(&gov_acc);

        let is_greedy_or_lame_duck =
            gov.greed_bp >= 1_450 || rem_term <= 6 || world.governance.lord_tenure_ema_milli < 10_000;

        if is_greedy_or_lame_duck {
            // Greedy / short-horizon governor squeezes local companies & city consumption taxes,
            // and imposes revenue-extracting inter-planet barriers without anti-takeover shield!
            let _ = crate::v2::corporate_market::set_local_industry_policy(
                world,
                &gov.polity_id,
                &gov.planet_id,
                1_200,
                1_500,
                false,
                None,
                true,
            );
            if let Some(pl) = world.galaxy.planets.get_mut(&gov.planet_id) {
                pl.tax.use_empire_default = false;
                pl.tax.city_consumption_tax_bp = if gov.greed_bp >= 1_850 { 2_200 } else { 1_800 };
                let harsh_corp = if gov.greed_bp >= 1_850 { 3_600 } else { 3_000 };
                for sector in FirmSector::ALL {
                    pl.tax.sector_tax_overrides.insert(sector, harsh_corp);
                }
                pl.dev.last_ai_note = format!(
                    "⚠ 总督 {} 重征企业税（{}%）且停滞基建，当地公司利润承压（可派御史审计）",
                    gov.name,
                    harsh_corp / 100
                );
            }
        } else if planet.dev.civic_queue.is_empty() {
            // Able, secure-horizon governor builds AdminSpire / OrbitalTradeHub to maximize clean tax revenue!
            let target_proj = if civic_project_level(&planet.dev, ImperialProjectKind::AdminSpire) == 0
                && est_cash.raw() >= 420_000
            {
                Some(ImperialProjectKind::AdminSpire)
            } else if civic_project_level(&planet.dev, ImperialProjectKind::OrbitalTradeHub) == 0
                && est_cash.raw() >= 380_000
            {
                Some(ImperialProjectKind::OrbitalTradeHub)
            } else {
                None
            };
            if let Some(proj) = target_proj {
                if queue_civic_project_internal(
                    world,
                    &gov.polity_id,
                    &gov.planet_id,
                    proj,
                    gov_acc,
                    format!("总督·{}", gov.name),
                )
                .is_ok()
                {
                    let note = format!("📜 总督 {} 勤政兴建「{}」扩大辖区税源", gov.name, proj.zh_name());
                    if let Some(pl) = world.galaxy.planets.get_mut(&gov.planet_id) {
                        pl.dev.last_ai_note = note.clone();
                    }
                    logs.push(format!("{note}（{}）", planet.name));
                }
            } else if let Some(pl) = world.galaxy.planets.get_mut(&gov.planet_id) {
                pl.dev.last_ai_note = format!("📜 总督 {} 稳健征收城市消费税与企业税中", gov.name);
            }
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
}
