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
    AccountId, ColonizationStage, HouseStance, ItemKey, LocationId, OwnerId, PlanetBuildJob,
    PlanetBuildTarget, PlanetBuildingKind, PlanetDevFocus, PlanetDevelopment, PlanetDistrictKind,
    PlanetEconomySnapshot, PlanetGovernance, PlanetNode, PlanetTaxPolicy, PollTaxTier,
    V2RulesConfig, WorldV2, BASELINE_COLONY_POP, PERSONS_PER_POP,
};
use crate::v2::vic3_economy;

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

/// Seed a starting capital planet with a rich, operational starter industrial & civic footprint.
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
}

/// Seed a freshly completed colony with minimal frontier infrastructure ready for farming/enfeoffment.
pub fn init_new_colony_development(planet: &mut PlanetNode) {
    planet.dev.max_districts = planet.dev.max_districts.max(12);
    if planet.dev.districts.is_empty() {
        planet.dev.districts.insert(PlanetDistrictKind::City, 1);
        planet.dev.districts.insert(PlanetDistrictKind::Mining, 1);
        planet.dev.districts.insert(PlanetDistrictKind::Energy, 1);
        planet.dev.districts.insert(PlanetDistrictKind::Agri, 1);
    }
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
        .map(|p| count_building(&p.dev, PlanetBuildingKind::AdminSpire) > 0)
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
    let (p_name, is_noble_fief) = {
        let pl = world
            .galaxy
            .planets
            .get(planet_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到星球: {planet_id}")))?;
        if pl.owner_polity.as_deref() != Some(polity_id) {
            return Err(CoreError::InvalidAction("只能调整本国星球的税率".into()));
        }
        if pl.stage != ColonizationStage::Operational {
            return Err(CoreError::InvalidAction("殖民尚未建成，暂不可单独设税".into()));
        }
        let is_fief = world
            .governance
            .planets
            .get(planet_id)
            .map(|r| matches!(r.governance, PlanetGovernance::FeudalFief { .. }))
            .unwrap_or(false);
        (pl.name.clone(), is_fief)
    };
    if is_noble_fief {
        return Err(CoreError::InvalidAction(format!(
            "「{p_name}」为世袭贵族封地，领内民税由封臣自主制定（领主仅征收上贡比例）"
        )));
    }
    let clean_ind = industry_tax_bp.clamp(500, 3_500);
    if let Some(pl) = world.galaxy.planets.get_mut(planet_id) {
        pl.tax = PlanetTaxPolicy {
            use_empire_default,
            poll_tax_tier,
            industry_tax_bp: clean_ind,
            consumption_tax_goods,
        };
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
    if let Some(rec) = world.governance.planets.get(planet_id) {
        if matches!(rec.governance, PlanetGovernance::FeudalFief { .. }) {
            return Err(CoreError::InvalidAction(
                "该星为世袭贵族封地，由贵族自主兴建；领主可通过「拨款投资」与「设定发展导向」引导其种田".into(),
            ));
        }
    }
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
    if let Some(rec) = world.governance.planets.get(planet_id) {
        if matches!(rec.governance, PlanetGovernance::FeudalFief { .. }) {
            return Err(CoreError::InvalidAction(
                "该星为世袭贵族封地，由贵族自主兴建；领主可通过「拨款投资」与「设定发展导向」引导其种田".into(),
            ));
        }
    }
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
    if let Some(rec) = world.governance.planets.get(planet_id) {
        if matches!(rec.governance, PlanetGovernance::FeudalFief { .. }) {
            return Err(CoreError::InvalidAction("无权直接拆除贵族封地设施".into()));
        }
    }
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

/// Set planetary development focus guiding Noble AI / Governor AI priorities.
pub fn set_planet_dev_focus(
    world: &mut WorldV2,
    polity_id: &str,
    planet_id: &str,
    focus: PlanetDevFocus,
) -> Result<String, CoreError> {
    let pl = world
        .galaxy
        .planets
        .get_mut(planet_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到星球: {planet_id}")))?;
    if pl.owner_polity.as_deref() != Some(polity_id) {
        return Err(CoreError::InvalidAction("只能设置本国星球的发展导向".into()));
    }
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

/// Crown capital investment into a vassal or governor planet's development treasury (`Polity -> NobleHouse / GovernorEstate`).
pub fn invest_planet(
    world: &mut WorldV2,
    polity_id: &str,
    planet_id: &str,
    amount: Milli,
) -> Result<String, CoreError> {
    if amount.raw() < 50_000 {
        return Err(CoreError::InvalidAction("拨款投资至少为 50 贸易额".into()));
    }
    let p_name = {
        let pl = world
            .galaxy
            .planets
            .get(planet_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到星球: {planet_id}")))?;
        if pl.owner_polity.as_deref() != Some(polity_id) {
            return Err(CoreError::InvalidAction("只能向本国星球拨款投资".into()));
        }
        pl.name.clone()
    };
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
        PlanetGovernance::AppointedGov { gov_id, .. } => {
            world.ledger.transfer(
                AccountId::Polity(polity_id.to_string()),
                AccountId::GovernorEstate(gov_id),
                amount,
                format!("皇室拨付总督建城经费 ({p_name})"),
                None,
            )?;
            if let Some(p) = world.polities.get_mut(polity_id) {
                p.last_monthly_expense += amount;
            }
            Ok(format!(
                "已向「{p_name}」总督划拨建城经费 {}（清廉总督将用于扩建，贪腐总督可能中饱私囊！）",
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

// ============================= Monthly Planetary Farming & Production Simulation =============================

fn deposit_richness_bonus_bp(world: &WorldV2, planet: &PlanetNode, res_id: &str) -> i64 {
    let mut best = 10_000i64;
    for dep_id in &planet.deposits {
        if let Some(dep) = world.galaxy.deposits.get(dep_id) {
            if dep.resource_id == res_id {
                best = best.max(dep.richness_bp as i64);
            }
        }
    }
    best
}

/// Monthly Hardcore Planetary Farming Engine:
/// 1. Advances construction queues & finishes districts/buildings.
/// 2. Computes Pop Strata Employment (`jobs_total`, `employment_bp`, `housing_cap`).
/// 3. Simulates 2-stage Input -> Output industrial manufacturing chains & Pop living needs.
/// 4. Computes real Planetary GDP, updates organic Pop Growth & Tax-Driven Migration,
///    and feeds net real Supply & Demand into each empire's Domestic Market!
pub fn settle_planetary_economy_month(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    let mut logs = Vec::new();
    let planet_ids: Vec<String> = world.galaxy.planets.keys().cloned().collect();

    // 1. Advance construction queues on all operational planets
    for pid in &planet_ids {
        let mut completed_labels = Vec::new();
        let mut p_name = String::new();
        if let Some(pl) = world.galaxy.planets.get_mut(pid) {
            if pl.stage != ColonizationStage::Operational {
                continue;
            }
            p_name = pl.name.clone();
            if let Some(job) = pl.dev.queue.first_mut() {
                if job.months_left > 1 {
                    job.months_left -= 1;
                } else {
                    let done = pl.dev.queue.remove(0);
                    match done.target {
                        PlanetBuildTarget::District { district } => {
                            *pl.dev.districts.entry(district).or_insert(0) += 1;
                            completed_labels.push((district.zh_name().to_string(), done.funded_by));
                        }
                        PlanetBuildTarget::Building { building } => {
                            pl.dev.buildings.push(building);
                            if building == PlanetBuildingKind::PlanetaryFortress {
                                // Fortresses also fortify system starbase ceiling slightly
                                pl.stability_bp = (pl.stability_bp + 400).min(9_800);
                            }
                            completed_labels.push((building.zh_name().to_string(), done.funded_by));
                        }
                    }
                }
            }
        }
        for (lbl, funder) in completed_labels {
            let actor = if funder == "crown" {
                "皇室"
            } else {
                funder.as_str()
            };
            logs.push(format!("🏗 「{p_name}」工程竣工：{lbl}（出资方：{actor}）"));
        }
    }

    // 2. Per-planet Real Production, Industrial Input->Output Chains, Pop Needs & GDP
    let mut polity_migration_pulls: BTreeMap<String, Vec<(String, i64)>> = BTreeMap::new();

    for pid in &planet_ids {
        let Some(pl_snap) = world.galaxy.planets.get(pid).cloned() else {
            continue;
        };
        if pl_snap.stage != ColonizationStage::Operational {
            continue;
        }
        let Some(owner_polity) = pl_snap.owner_polity.clone() else {
            continue;
        };
        let sys_snap = world.galaxy.systems.get(&pl_snap.system_id);
        let occupied = sys_snap.and_then(|s| s.occupied_by.as_ref()).is_some();
        let blockaded = sys_snap.map(|s| s.blockaded_days > 0).unwrap_or(false);
        if occupied {
            continue;
        }

        let pop_persons = (pl_snap.population.max(50)) * PERSONS_PER_POP;
        let labor_available = world
            .polities
            .get(&owner_polity)
            .and_then(|pol| pol.pop_pools.get(pid))
            .map(|pool| pool.civilian_persons.max(100))
            .unwrap_or(pop_persons);

        let mut jobs_total = 0i64;
        let mut housing_cap = 4_000i64; // base colony dome housing (400 pop)
        for (&dk, &cnt) in &pl_snap.dev.districts {
            let sp = district_spec(dk);
            jobs_total += sp.jobs_persons * (cnt as i64);
            housing_cap += sp.housing_persons * (cnt as i64);
        }
        for &bk in &pl_snap.dev.buildings {
            let sp = building_spec(bk);
            jobs_total += sp.jobs_persons;
        }
        let employment_bp = if jobs_total <= 0 {
            10_000u32
        } else {
            ((labor_available as i128 * 10_000) / (jobs_total as i128)).clamp(2_500, 10_000) as u32
        };

        let stab_bp = pl_snap.stability_bp.clamp(2_000, 10_000) as i128;
        let infra_bp = pl_snap.infra_score_bp.clamp(6_000, 25_000) as i128;
        let prod_mult_bp = ((employment_bp as i128) * stab_bp / 10_000) * infra_bp / 10_000;

        let mut production: BTreeMap<String, Milli> = BTreeMap::new();
        let mut consumption: BTreeMap<String, Milli> = BTreeMap::new();
        let mut shortage_tags: Vec<String> = Vec::new();

        // Phase A: Primary Extraction Districts + Gas Harvesters
        for (&dk, &cnt) in &pl_snap.dev.districts {
            if cnt == 0 {
                continue;
            }
            let sp = district_spec(dk);
            if sp.energy_upkeep > 0 {
                *consumption.entry("energy".into()).or_insert(Milli::ZERO) +=
                    Milli::from_int(sp.energy_upkeep * cnt as i64);
            }
            if let Some(res) = sp.primary_output_res {
                let rich_bp = deposit_richness_bonus_bp(world, &pl_snap, res) as i128;
                let out_raw = (Milli::from_int(sp.primary_output_units * cnt as i64).raw() as i128
                    * prod_mult_bp
                    / 10_000)
                    * rich_bp
                    / 10_000;
                *production.entry(res.into()).or_insert(Milli::ZERO) += Milli(out_raw.max(0) as i64);
            }
        }

        // Gas Harvester buildings run in Phase A so downstream Luxury/HiTech factories can use rare_gas!
        let gas_cnt = count_building(&pl_snap.dev, PlanetBuildingKind::GasHarvester) as i64;
        if gas_cnt > 0 {
            let sp = building_spec(PlanetBuildingKind::GasHarvester);
            let rich_bp = deposit_richness_bonus_bp(world, &pl_snap, "rare_gas") as i128;
            let out_raw = (Milli::from_int(10 * gas_cnt).raw() as i128 * prod_mult_bp / 10_000)
                * rich_bp
                / 10_000;
            *production.entry("rare_gas".into()).or_insert(Milli::ZERO) +=
                Milli(out_raw.max(0) as i64);
            for &(inp, qty) in sp.inputs {
                *consumption.entry(inp.into()).or_insert(Milli::ZERO) +=
                    Milli::from_int(qty * gas_cnt);
            }
        }

        // Phase B: Specialized Processing & Civic Buildings (true Input -> Output throughput)
        let (_, _, ind_tax_bp, _) = effective_planet_tax(world, &owner_polity, &pl_snap);
        // High industrial tax mildly dampens factory expansion/throughput (15% baseline = 100%)
        let ind_eff_bp = (10_000i128 - ((ind_tax_bp as i128) - 1_500) / 2).clamp(8_200, 10_800);

        for &bk in &pl_snap.dev.buildings {
            if bk == PlanetBuildingKind::GasHarvester {
                continue;
            }
            let sp = building_spec(bk);
            let mut input_ok_bp = 10_000i128;
            for &(inp_res, inp_qty) in sp.inputs {
                let need = Milli::from_int(inp_qty);
                *consumption.entry(inp_res.into()).or_insert(Milli::ZERO) += need;
                let local_prod = production.get(inp_res).copied().unwrap_or(Milli::ZERO);
                let mkt_stock = world
                    .assets
                    .total_owner_stock(&OwnerId::Market(owner_polity.clone()), inp_res);
                let avail = local_prod + mkt_stock;
                if avail.raw() < need.raw() && !sp.outputs.is_empty() {
                    let ratio = ((avail.raw() as i128 * 10_000) / (need.raw().max(1) as i128))
                        .clamp(4_500, 10_000);
                    input_ok_bp = input_ok_bp.min(ratio);
                    let tag = format!("缺{}", vic3_economy::resource_zh(inp_res));
                    if !shortage_tags.contains(&tag) {
                        shortage_tags.push(tag);
                    }
                }
            }
            let b_mult = (prod_mult_bp * input_ok_bp / 10_000) * ind_eff_bp / 10_000;
            for &(out_res, out_qty) in sp.outputs {
                let out_raw = (Milli::from_int(out_qty).raw() as i128 * b_mult) / 10_000;
                *production.entry(out_res.into()).or_insert(Milli::ZERO) +=
                    Milli(out_raw.max(0) as i64);
            }
        }

        // Phase C: Citizen Pop Living Consumption (food, consumer_goods, luxury_goods)
        // Scales smoothly with population (`1000` pop units => 10 food, 6 consumer_goods, 1.5 luxury_goods)
        let pop_k = pl_snap.population.max(50) as i128;
        let food_need = Milli(((pop_k * 10_000) / 1_000) as i64);
        let cg_need = Milli(((pop_k * 6_000) / 1_000) as i64);
        let is_fief = world
            .governance
            .planets
            .get(pid)
            .map(|r| matches!(r.governance, PlanetGovernance::FeudalFief { .. }))
            .unwrap_or(false);
        let lux_coeff = if is_fief { 2_500 } else { 1_200 };
        let lux_need = Milli(((pop_k * lux_coeff) / 1_000) as i64);

        *consumption.entry("food".into()).or_insert(Milli::ZERO) += food_need;
        *consumption.entry("consumer_goods".into()).or_insert(Milli::ZERO) += cg_need;
        *consumption.entry("luxury_goods".into()).or_insert(Milli::ZERO) += lux_need;

        // Compute net balances & real Planetary GDP (valued at domestic market prices!)
        let mut gdp_raw = 0i128;
        let mut all_res: BTreeSet<String> = BTreeSet::new();
        for k in production.keys() {
            all_res.insert(k.clone());
        }
        for k in consumption.keys() {
            all_res.insert(k.clone());
        }

        let cap_sys = world
            .polities
            .get(&owner_polity)
            .map(|p| p.capital_system_id.clone())
            .unwrap_or_else(|| pl_snap.system_id.clone());

        for res in all_res {
            let p_qty = production.get(&res).copied().unwrap_or(Milli::ZERO);
            let c_qty = consumption.get(&res).copied().unwrap_or(Milli::ZERO);
            let price = vic3_economy::domestic_price(world, &owner_polity, &res);

            // Real value added (gross output + service value, minus half intermediate input overlap)
            let p_val = vic3_economy::mul_milli(p_qty, price).raw() as i128;
            gdp_raw += p_val;

            // Feed real Supply & Demand into the Empire's Domestic Market!
            if let Some(dm) = world.markets.domestic.get_mut(&owner_polity) {
                if p_qty.raw() > 0 {
                    *dm.monthly_supply.entry(res.clone()).or_insert(Milli::ZERO) += p_qty;
                }
                if c_qty.raw() > 0 {
                    *dm.monthly_demand.entry(res.clone()).or_insert(Milli::ZERO) += c_qty;
                }
            }
            // Net physical surplus enters Domestic Market inventory so MegaCorp can genuinely buy alloys/composites/minerals!
            let net = p_qty - c_qty;
            if net.raw() > 0 && !blockaded {
                let _ = world.assets.add_stock(
                    OwnerId::Market(owner_polity.clone()),
                    LocationId::System(cap_sys.clone()),
                    ItemKey::resource(res.clone()),
                    None,
                    net,
                );
            }
        }

        // City service/commerce GDP contribution
        let city_cnt = pl_snap
            .dev
            .districts
            .get(&PlanetDistrictKind::City)
            .copied()
            .unwrap_or(0) as i128;
        gdp_raw += city_cnt * 120_000 * prod_mult_bp / 10_000;
        let monthly_gdp = Milli(gdp_raw.clamp(0, i64::MAX as i128) as i64);

        let net_food = production.get("food").copied().unwrap_or(Milli::ZERO)
            - consumption.get("food").copied().unwrap_or(Milli::ZERO);
        let net_energy = production.get("energy").copied().unwrap_or(Milli::ZERO)
            - consumption.get("energy").copied().unwrap_or(Milli::ZERO);
        let net_consumer = production
            .get("consumer_goods")
            .copied()
            .unwrap_or(Milli::ZERO)
            - consumption
                .get("consumer_goods")
                .copied()
                .unwrap_or(Milli::ZERO);

        if net_food.raw() < -5_000 && !shortage_tags.iter().any(|s| s.contains("粮")) {
            shortage_tags.push("缺粮".into());
        }
        if net_energy.raw() < -5_000 && !shortage_tags.iter().any(|s| s.contains("能")) {
            shortage_tags.push("缺电".into());
        }
        if net_consumer.raw() < -4_000 && !shortage_tags.iter().any(|s| s.contains("消费")) {
            shortage_tags.push("缺消费品".into());
        }

        // Research Academy compounds planet infra_score_bp organically (skip Day-0 bootstrap)!
        let is_bootstrap = world.clock.day == 0;
        let academies = count_building(&pl_snap.dev, PlanetBuildingKind::ResearchAcademy);
        let infra_gain = if is_bootstrap { 0 } else { academies * 120 };

        // Organic Population Growth (depends on housing room, food, happiness & local tax!)
        let (eff_tier, _, _, _) = effective_planet_tax(world, &owner_polity, &pl_snap);
        let housing_headroom = (housing_cap - pop_persons).max(0);
        let mut growth_bp = 45i64; // +0.45% base monthly growth
        if net_food.raw() >= 0 {
            growth_bp += 20;
        } else {
            growth_bp -= 55;
        }
        if pl_snap.happiness_bp >= 7_000 {
            growth_bp += 20;
        } else if pl_snap.happiness_bp < 4_500 {
            growth_bp -= 35;
        }
        match eff_tier {
            PollTaxTier::VeryLow => growth_bp += 25,
            PollTaxTier::Low => growth_bp += 12,
            PollTaxTier::High => growth_bp -= 15,
            PollTaxTier::VeryHigh => growth_bp -= 35,
            PollTaxTier::Medium => {}
        }
        if housing_headroom < 1_000 {
            growth_bp = growth_bp.min(5);
        }
        let mut pop_delta = ((pl_snap.population as i128 * growth_bp as i128) / 10_000) as i64;
        if growth_bp > 0 && pop_delta == 0 && housing_headroom >= 500 {
            pop_delta = 1;
        }
        let applied_pop_delta = if is_bootstrap { 0 } else { pop_delta };

        // Migration attractiveness score (low tax + high happiness + open housing pulls settlers!)
        let pull_score = (pl_snap.happiness_bp as i64)
            + (housing_headroom / 20).clamp(0, 1_500)
            - (vic3_economy::poll_tax_rate_bp(&world.rules_cfg, eff_tier) as i64) * 2;
        if !is_bootstrap {
            polity_migration_pulls
                .entry(owner_polity.clone())
                .or_default()
                .push((pid.clone(), pull_score));
        }

        if let Some(pl) = world.galaxy.planets.get_mut(pid) {
            if infra_gain > 0 {
                pl.infra_score_bp = (pl.infra_score_bp + infra_gain).min(24_000);
            }
            pl.population = (pl.population + applied_pop_delta).max(50);
            pl.dev.economy = PlanetEconomySnapshot {
                jobs_total,
                labor_available,
                employment_bp,
                housing_cap,
                monthly_gdp,
                net_food,
                net_energy,
                net_consumer,
                pop_growth_delta: pop_delta,
                shortage_tags,
                production,
                consumption,
            };
        }
        // Keep military civilian pop pool strictly synced with organic pop growth!
        if applied_pop_delta != 0 {
            if let Some(pol) = world.polities.get_mut(&owner_polity) {
                if let Some(pool) = pol.pop_pools.get_mut(pid) {
                    pool.civilian_persons =
                        (pool.civilian_persons + applied_pop_delta * PERSONS_PER_POP).max(100);
                }
            }
        }
    }

    // 3. Inter-planet Domestic Migration (citizens move from high-tax/crowded worlds to low-tax booming colonies!)
    for (polity_id, mut list) in polity_migration_pulls {
        if list.len() < 2 {
            continue;
        }
        list.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        let (dest_id, best_pull) = &list[0];
        let (src_id, worst_pull) = &list[list.len() - 1];
        if best_pull - worst_pull >= 1_200 && dest_id != src_id {
            let src_pop = world
                .galaxy
                .planets
                .get(src_id)
                .map(|p| p.population)
                .unwrap_or(0);
            if src_pop > 400 {
                let migrants = (src_pop / 160).clamp(2, 18);
                if let Some(sp) = world.galaxy.planets.get_mut(src_id) {
                    sp.population -= migrants;
                    sp.dev.economy.pop_growth_delta -= migrants;
                }
                if let Some(dp) = world.galaxy.planets.get_mut(dest_id) {
                    dp.population += migrants;
                    dp.dev.economy.pop_growth_delta += migrants;
                }
                if let Some(pol) = world.polities.get_mut(&polity_id) {
                    let persons = migrants * PERSONS_PER_POP;
                    if let Some(spool) = pol.pop_pools.get_mut(src_id) {
                        spool.civilian_persons = (spool.civilian_persons - persons).max(100);
                    }
                    if let Some(dpool) = pol.pop_pools.get_mut(dest_id) {
                        dpool.civilian_persons += persons;
                    }
                }
            }
        }
    }

    // Refresh per-planet happiness/crime/stability after production & shortages
    let polity_ids: Vec<String> = world.polities.keys().cloned().collect();
    for pol_id in polity_ids {
        vic3_economy::refresh_polity_planet_mood(world, &pol_id);
    }

    Ok(logs)
}

// ============================= Autonomous Noble House AI & Governor AI =============================

fn choose_noble_build_target(
    planet: &PlanetNode,
    house_loyal: bool,
    cash_milli: Milli,
) -> Option<PlanetBuildTarget> {
    let used_d = used_districts(&planet.dev);
    let can_dist = used_d < planet.dev.max_districts;
    let used_b = used_building_slots(&planet.dev);
    let can_bld = used_b < max_building_slots(&planet.dev);
    let cash = cash_milli.raw() / 1000;

    // 1. Disloyal / Defiant nobles prioritize Planetary Fortresses & alloy war chests!
    if !house_loyal {
        if can_bld
            && count_building(&planet.dev, PlanetBuildingKind::PlanetaryFortress) < 2
            && cash >= building_spec(PlanetBuildingKind::PlanetaryFortress).cost_trade + 120
        {
            return Some(PlanetBuildTarget::Building {
                building: PlanetBuildingKind::PlanetaryFortress,
            });
        }
        if can_bld
            && count_building(&planet.dev, PlanetBuildingKind::AlloyFoundry) < 2
            && cash >= building_spec(PlanetBuildingKind::AlloyFoundry).cost_trade + 120
        {
            return Some(PlanetBuildTarget::Building {
                building: PlanetBuildingKind::AlloyFoundry,
            });
        }
        return None;
    }

    // 2. Survival bottlenecks first (food, energy, housing)
    if can_dist && planet.dev.economy.net_food.raw() < 2_000 && cash >= 260 {
        return Some(PlanetBuildTarget::District {
            district: PlanetDistrictKind::Agri,
        });
    }
    if can_dist && planet.dev.economy.net_energy.raw() < 3_000 && cash >= 280 {
        return Some(PlanetBuildTarget::District {
            district: PlanetDistrictKind::Energy,
        });
    }
    let pop_persons = planet.population * PERSONS_PER_POP;
    if can_dist && pop_persons * 100 >= planet.dev.economy.housing_cap.max(1) * 82 && cash >= 320 {
        return Some(PlanetBuildTarget::District {
            district: PlanetDistrictKind::City,
        });
    }

    // 3. Long-term compounding investments tailored to Lord's Development Focus
    let b_order: &[PlanetBuildingKind] = match planet.dev.focus {
        PlanetDevFocus::Industry => &[
            PlanetBuildingKind::AlloyFoundry,
            PlanetBuildingKind::ConsumerPlant,
            PlanetBuildingKind::HiTechFab,
            PlanetBuildingKind::GasHarvester,
        ],
        PlanetDevFocus::Civic => &[
            PlanetBuildingKind::ResearchAcademy,
            PlanetBuildingKind::ConsumerPlant,
            PlanetBuildingKind::LuxuryAtelier,
            PlanetBuildingKind::AdminSpire,
        ],
        PlanetDevFocus::Fortress => &[
            PlanetBuildingKind::PlanetaryFortress,
            PlanetBuildingKind::AlloyFoundry,
            PlanetBuildingKind::AdminSpire,
        ],
        PlanetDevFocus::Extraction => &[
            PlanetBuildingKind::GasHarvester,
            PlanetBuildingKind::AlloyFoundry,
            PlanetBuildingKind::ConsumerPlant,
        ],
        PlanetDevFocus::Balanced => &[
            PlanetBuildingKind::ConsumerPlant,
            PlanetBuildingKind::AlloyFoundry,
            PlanetBuildingKind::ResearchAcademy,
            PlanetBuildingKind::LuxuryAtelier,
            PlanetBuildingKind::GasHarvester,
        ],
    };

    if can_bld {
        for &bk in b_order {
            let cap = if bk == PlanetBuildingKind::AdminSpire { 1 } else { 2 };
            if count_building(&planet.dev, bk) < cap
                && cash >= building_spec(bk).cost_trade + 140
            {
                return Some(PlanetBuildTarget::Building { building: bk });
            }
        }
    }

    // 4. Expand productive districts for long-term snowballing
    if can_dist && cash >= 280 {
        let m_cnt = planet.dev.districts.get(&PlanetDistrictKind::Mining).copied().unwrap_or(0);
        let e_cnt = planet.dev.districts.get(&PlanetDistrictKind::Energy).copied().unwrap_or(0);
        let c_cnt = planet.dev.districts.get(&PlanetDistrictKind::City).copied().unwrap_or(0);
        let next_d = if planet.dev.focus == PlanetDevFocus::Civic || c_cnt < 2 {
            PlanetDistrictKind::City
        } else if m_cnt <= e_cnt {
            PlanetDistrictKind::Mining
        } else {
            PlanetDistrictKind::Energy
        };
        if cash >= district_spec(next_d).cost_trade + 120 {
            return Some(PlanetBuildTarget::District { district: next_d });
        }
    }
    None
}

fn choose_governor_build_target(planet: &PlanetNode, cash_milli: Milli) -> Option<PlanetBuildTarget> {
    let used_d = used_districts(&planet.dev);
    let can_dist = used_d < planet.dev.max_districts;
    let used_b = used_building_slots(&planet.dev);
    let can_bld = used_b < max_building_slots(&planet.dev);
    let cash = cash_milli.raw() / 1000;

    // Able governors chase quick fiscal ROI: AdminSpire (boosts tax remittance), Mining, Energy, AlloyFoundry!
    if can_bld
        && count_building(&planet.dev, PlanetBuildingKind::AdminSpire) == 0
        && cash >= building_spec(PlanetBuildingKind::AdminSpire).cost_trade + 80
    {
        return Some(PlanetBuildTarget::Building {
            building: PlanetBuildingKind::AdminSpire,
        });
    }
    if can_dist && planet.dev.economy.net_energy.raw() < 2_000 && cash >= 240 {
        return Some(PlanetBuildTarget::District {
            district: PlanetDistrictKind::Energy,
        });
    }
    if can_dist && cash >= 240 {
        return Some(PlanetBuildTarget::District {
            district: PlanetDistrictKind::Mining,
        });
    }
    if can_bld
        && count_building(&planet.dev, PlanetBuildingKind::AlloyFoundry) == 0
        && cash >= building_spec(PlanetBuildingKind::AlloyFoundry).cost_trade + 80
    {
        return Some(PlanetBuildTarget::Building {
            building: PlanetBuildingKind::AlloyFoundry,
        });
    }
    None
}

/// Monthly Autonomous Vassal & Governor AI:
/// - Hereditary Noble Houses manage their own fief tax & compound-invest from `AccountId::NobleHouse`.
/// - Appointed Governors either reinvest honestly into fast-ROI mines/admin (low greed & secure tenure)
///   OR hike local tax, neglect construction, and pocket cash into `AccountId::GovernorEstate` (high greed / lame duck)!
pub fn run_vassal_and_governor_planet_ai(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    let mut logs = Vec::new();
    let now_month = world.clock.month_index();

    // 1. Noble House AI (deterministic sorted HouseId order)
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

        // Noble autonomously manages fief citizen tax: gentle when loyal & flush, high when rebellious or broke!
        let want_tier = if !loyal || cash.raw() < 120_000 {
            PollTaxTier::High
        } else if cash.raw() > 550_000 && planet.happiness_bp < 8_000 {
            PollTaxTier::Low
        } else {
            PollTaxTier::Medium
        };
        if let Some(pl) = world.galaxy.planets.get_mut(&house.planet_id) {
            pl.tax.use_empire_default = false;
            pl.tax.poll_tax_tier = want_tier;
            pl.tax.industry_tax_bp = if loyal { 1_400 } else { 2_200 };
        }

        if planet.dev.queue.is_empty() {
            if let Some(target) = choose_noble_build_target(&planet, loyal, cash) {
                let lbl = match target {
                    PlanetBuildTarget::District { district } => district.zh_name(),
                    PlanetBuildTarget::Building { building } => building.zh_name(),
                };
                if queue_build_internal(
                    world,
                    &house.polity_id,
                    &house.planet_id,
                    target,
                    house_acc,
                    format!("贵族·{}", house.name),
                )
                .is_ok()
                {
                    let note = if loyal {
                        format!("🏰 {}深耕封地：出资扩建「{}」", house.name, lbl)
                    } else {
                        format!("⚔ {}离心备战：私建「{}」囤积军力", house.name, lbl)
                    };
                    if let Some(pl) = world.galaxy.planets.get_mut(&house.planet_id) {
                        pl.dev.last_ai_note = note.clone();
                    }
                    logs.push(format!("{}（{}）", note, planet.name));
                }
            } else if let Some(pl) = world.galaxy.planets.get_mut(&house.planet_id) {
                pl.dev.last_ai_note = if loyal {
                    format!("🏰 {}蓄积封地资本（现存 {}），待机扩建", house.name, cash.raw() / 1000)
                } else {
                    format!("⚠ {}心怀贰志，暗中囤积军资并搜寻军火渠道", house.name)
                };
            }
        }
    }

    // 2. Appointed Governor AI (deterministic sorted CharId order)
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
        let gov_acc = AccountId::GovernorEstate(gid.clone());
        let est_cash = world.ledger.balance(&gov_acc);

        let is_greedy_or_lame_duck =
            gov.greed_bp >= 1_450 || rem_term <= 6 || world.governance.lord_tenure_ema_milli < 10_000;

        if is_greedy_or_lame_duck {
            // Greedy / short-horizon governor squeezes local taxes & neglects development!
            if let Some(pl) = world.galaxy.planets.get_mut(&gov.planet_id) {
                if pl.tax.use_empire_default {
                    pl.tax.use_empire_default = false;
                    pl.tax.poll_tax_tier = if gov.greed_bp >= 1_850 {
                        PollTaxTier::VeryHigh
                    } else {
                        PollTaxTier::High
                    };
                    pl.tax.industry_tax_bp = 2_400;
                }
                pl.dev.last_ai_note = format!(
                    "⚠ 总督 {} 任内税负偏重且基建迟缓（可派御史台审计）",
                    gov.name
                );
            }
        } else if planet.dev.queue.is_empty() {
            // Able, secure-horizon governor reinvests retained administrative funds into quick-ROI mines/admin!
            if let Some(target) = choose_governor_build_target(&planet, est_cash) {
                let lbl = match target {
                    PlanetBuildTarget::District { district } => district.zh_name(),
                    PlanetBuildTarget::Building { building } => building.zh_name(),
                };
                if queue_build_internal(
                    world,
                    &gov.polity_id,
                    &gov.planet_id,
                    target,
                    gov_acc,
                    format!("总督·{}", gov.name),
                )
                .is_ok()
                {
                    let note = format!("📜 总督 {} 勤政营建：扩建「{}」提振税源", gov.name, lbl);
                    if let Some(pl) = world.galaxy.planets.get_mut(&gov.planet_id) {
                        pl.dev.last_ai_note = note.clone();
                    }
                    logs.push(format!("{}（{}）", note, planet.name));
                }
            } else if let Some(pl) = world.galaxy.planets.get_mut(&gov.planet_id) {
                pl.dev.last_ai_note = format!("📜 总督 {} 稳态征税与维稳中", gov.name);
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
        // Run 4 months -> Noble House AI autonomously spends its house treasury to build districts/buildings!
        for _ in 0..120 {
            step_day_v2(&mut world, &weights).expect("step day for noble AI");
        }
        let fief = &world.galaxy.planets[&second_pid];
        assert!(
            used_districts(&fief.dev) > 4 || !fief.dev.buildings.is_empty() || !fief.dev.queue.is_empty(),
            "Noble House AI should autonomously develop its fief planet!"
        );
        assert!(!fief.dev.last_ai_note.is_empty());
        world.ledger.verify_invariants().expect("100% SFC accounting clean");
    }
}
