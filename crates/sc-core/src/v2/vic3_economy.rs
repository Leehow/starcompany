//! Victoria 3-style Stratified Fiscal System, Import/Export Tariff Matrix,
//! Dual Domestic/International Markets, 4-Way Planetary Resource Routing,
//! and Corporate Tax / AMT / Profit-Share / War-Bond Settlement.
//!
//! Engineering invariants:
//! - Pure integer fixed-point arithmetic (`Milli(i64)` / `i64` / `i128` / `bp`), zero `f64` in ledger/economy math.
//! - Deterministic `BTreeMap` / `BTreeSet` iteration only (zero `HashMap`).
//! - Zero `Uuid::new_v4()`, zero daily Lua calls (monthly capital siege policy evaluates `combat/combat_rules.lua`).
//! - Every single monetary transfer goes through `world.ledger.transfer` / `commit_batch` enforcing SFC I1–I4.

use std::collections::{BTreeMap, BTreeSet};

use rayon::prelude::*;

use crate::hooks::CoreError;
use crate::milli::Milli;
use crate::v2::ledger::Posting;
use crate::v2::types::{
    AccountId, ColonizationStage, ControllerKind, CorpMonthlyFiling, DiplomaticState,
    DualMarketState, ItemKey, JitProcurementChannel, LocationId, MarketBook,
    MaterialQuoteLineV2, OwnerId, PlanetGovernance, PlanetaryResourceRouting, PollTaxTier,
    ProductionLineMode, ResourceTariffConfig, SmugglingLevel, TariffPolicy, V2RulesConfig,
    WorldV2, BASELINE_COLONY_POP,
};

/// Canonical 10 full-chain commodities (Raw / Industrial / Consumer-Luxury) and base prices in `Milli`.
pub const CORE_RESOURCES: &[(&str, i64)] = &[
    ("minerals", 2_000),
    ("energy", 1_800),
    ("food", 1_500),
    ("rare_gas", 4_200),
    ("alloys", 5_500),
    ("consumer_goods", 3_800),
    ("luxury_goods", 6_800),
    ("composites", 6_000),
    ("superconductors", 9_500),
    ("armor_plate", 7_500),
];

pub fn resource_zh(res: &str) -> &'static str {
    match res {
        "minerals" => "基础矿物",
        "energy" => "能源电池",
        "food" => "战略粮食",
        "rare_gas" => "稀有星云气",
        "alloys" => "星舰合金",
        "consumer_goods" => "民用消费品",
        "luxury_goods" => "贵族奢侈品",
        "composites" => "复合材料",
        "superconductors" => "超导元件",
        "armor_plate" => "舰用装甲板",
        _ => "战略物资",
    }
}

pub fn resource_category(res: &str) -> &'static str {
    match res {
        "minerals" | "energy" | "food" | "rare_gas" => "raw",
        "alloys" | "composites" | "superconductors" | "armor_plate" => "industrial",
        _ => "consumer",
    }
}

pub fn poll_tax_zh(tier: PollTaxTier) -> &'static str {
    match tier {
        PollTaxTier::VeryLow => "极低税率",
        PollTaxTier::Low => "低税率",
        PollTaxTier::Medium => "均衡税率",
        PollTaxTier::High => "高税率",
        PollTaxTier::VeryHigh => "苛税",
    }
}

/// Permitted Vic3 consumption-tax commodities.
const CONSUMPTION_TAX_GOODS: &[&str] = &["consumer_goods", "food", "luxury_goods"];

fn fmt_milli(m: Milli) -> String {
    let raw = m.raw();
    let sign = if raw < 0 { "-" } else { "" };
    let abs = raw.unsigned_abs();
    let whole = abs / 1000;
    let frac = (abs % 1000) / 10;
    format!("{sign}{whole}.{frac:02}")
}

/// Pure-integer multiplication of two `Milli` values (`qty * price / 1000`, round half away from zero).
pub fn mul_milli(a: Milli, b: Milli) -> Milli {
    let prod = (a.raw() as i128) * (b.raw() as i128);
    let rounded = if prod >= 0 {
        (prod + 500) / 1_000
    } else {
        (prod - 500) / 1_000
    };
    Milli(rounded.clamp(i64::MIN as i128, i64::MAX as i128) as i64)
}

pub fn default_base_price_with_data(
    data: &sc_v2_data::types::CompiledV2Data,
    res: &str,
) -> Milli {
    let prices = &data.prm_and_pricing.default_base_prices_milli;
    if let Some(&p) = prices.get(res) {
        return Milli(p);
    }
    if let Some(&fallback) = prices.get("fallback") {
        return Milli(fallback);
    }
    Milli(3_000)
}

pub fn default_base_price(res: &str) -> Milli {
    default_base_price_with_data(
        sc_v2_data::types::CompiledV2Data::official_base_static(),
        res,
    )
}

pub fn is_known_resource(res: &str) -> bool {
    CORE_RESOURCES.iter().any(|&(k, _)| k == res)
}

pub fn poll_tax_index(tier: PollTaxTier) -> usize {
    match tier {
        PollTaxTier::VeryLow => 0,
        PollTaxTier::Low => 1,
        PollTaxTier::Medium => 2,
        PollTaxTier::High => 3,
        PollTaxTier::VeryHigh => 4,
    }
}

pub fn poll_tax_rate_bp(cfg: &V2RulesConfig, tier: PollTaxTier) -> u16 {
    cfg.poll_tax_rates_bp[poll_tax_index(tier)]
}

fn make_market_book() -> MarketBook {
    let mut prices = BTreeMap::new();
    let mut base_prices = BTreeMap::new();
    let mut monthly_supply = BTreeMap::new();
    let mut monthly_demand = BTreeMap::new();
    let mut last_monthly_supply = BTreeMap::new();
    let mut last_monthly_demand = BTreeMap::new();
    let mut price_history = BTreeMap::new();
    for &(res, base_raw) in CORE_RESOURCES {
        let key = res.to_string();
        prices.insert(key.clone(), Milli(base_raw));
        base_prices.insert(key.clone(), Milli(base_raw));
        monthly_supply.insert(key.clone(), Milli::ZERO);
        monthly_demand.insert(key.clone(), Milli::ZERO);
        last_monthly_supply.insert(key.clone(), Milli::ZERO);
        last_monthly_demand.insert(key.clone(), Milli::ZERO);
        price_history.insert(key, vec![Milli(base_raw)]);
    }
    MarketBook {
        prices,
        base_prices,
        monthly_supply,
        monthly_demand,
        last_monthly_supply,
        last_monthly_demand,
        price_history,
    }
}

/// Initialize the international sector market and each polity's domestic market book.
pub fn init_markets(polity_ids: &[String]) -> DualMarketState {
    let mut domestic = BTreeMap::new();
    for pid in polity_ids {
        domestic.insert(pid.clone(), make_market_book());
    }
    DualMarketState {
        domestic,
        international: make_market_book(),
        price_history_index_bp: vec![10_000],
        trade_gate_interventions: 0,
    }
}

/// Map a `TariffPolicy` tier to its signed basis-point rate from `V2RulesConfig`.
pub fn tariff_bp_for_policy(cfg: &V2RulesConfig, policy: TariffPolicy, is_import: bool) -> i32 {
    let idx = match policy {
        TariffPolicy::Encourage => 0,
        TariffPolicy::Balanced => 1,
        TariffPolicy::Protect => 2,
    };
    if is_import {
        cfg.tariff_import_bp[idx]
    } else {
        cfg.tariff_export_bp[idx]
    }
}

/// Return deterministic sorted list of civilizations that currently have an active
/// mutual Open-Market treaty (`DiplomaticState::TradePact`) with `polity_id`.
/// Empty at game start (`2200.01.01`) — interstellar trade stays locked until First Contact + Treaty!
pub fn trade_hops(w:&WorldV2, home:&str, partner:&str)->Option<u32>{
    let from=&w.polities.get(home)?.capital_system_id;
    let to=&w.polities.get(partner)?.capital_system_id;
    super::corporate_market::system_hop_distance(w,home,from,to).map(|h|h.max(1))
}
pub fn open_market_partners(world: &WorldV2, polity_id: &str) -> Vec<String> {
    let Some(pol) = world.polities.get(polity_id) else {
        return Vec::new();
    };
    pol.diplomacy
        .iter()
        .filter_map(|(other, state)| {
            if matches!(state, DiplomaticState::TradePact)
                && world.polities.get(other).is_some_and(|p| !p.defeated)
                && trade_hops(world,polity_id,other).is_some()
            {
                Some(other.clone())
            } else {
                None
            }
        })
        .collect()
}

/// Compute pure-integer interstellar shipping cost per unit for `polity_id`
/// (discounted -15%/lv by Capital `OrbitalTradeHub` civic infrastructure).
fn intl_shipping_cost(world: &WorldV2, polity_id: &str) -> Milli {
    let hops = open_market_partners(world,polity_id).iter()
        .filter_map(|id|trade_hops(world,polity_id,id)).min().unwrap_or(2);
    route_cost(world,polity_id,hops)
}
pub(in crate::v2) fn route_cost(world:&WorldV2, polity_id:&str, hops:u32)->Milli {
    let per_hop = world.rules_cfg.shipping_cost_per_hop_milli.max(0);
    let Some(polity) = world.polities.get(polity_id) else {
        return Milli(per_hop * 2);
    };
    let hub_lv = world
        .galaxy
        .planets
        .get(&polity.capital_planet_id)
        .map(|p| {
            crate::v2::planetary::civic_project_level(
                &p.dev,
                crate::v2::types::ImperialProjectKind::OrbitalTradeHub,
            ) as i64
        })
        .unwrap_or(0);
    let discount_bp = (10_000 - hub_lv * 1_500).clamp(5_500, 10_000);
    let hops=hops as i64;
    Milli(per_hop * hops).mul_bp(discount_bp)
}

pub fn domestic_price(world: &WorldV2, polity_id: &str, res: &str) -> Milli {
    world
        .markets
        .domestic
        .get(polity_id)
        .and_then(|b| b.prices.get(res).copied())
        .or_else(|| world.markets.international.prices.get(res).copied())
        .unwrap_or_else(|| default_base_price_with_data(world.data(), res))
}

pub fn international_price(world: &WorldV2, res: &str) -> Milli {
    world
        .markets
        .international
        .prices
        .get(res)
        .copied()
        .unwrap_or_else(|| default_base_price_with_data(world.data(), res))
}

/// Bilateral landed unit import price from a specific open-market partner civilization.
pub fn partner_import_quote(
    world: &WorldV2,
    host_pid: &str,
    partner_pid: &str,
    res: &str,
) -> (Milli, Milli, Milli) {
    let p_partner = domestic_price(world, partner_pid, res);
    let import_bp = world
        .polities
        .get(host_pid)
        .and_then(|p| p.fiscal.tariffs.get(res))
        .map(|t| t.import_bp)
        .unwrap_or(world.rules_cfg.tariff_import_bp[1]);
    let tariff_signed = p_partner.mul_bp(import_bp as i64);
    let shipping = route_cost(world, host_pid, trade_hops(world,host_pid,partner_pid).unwrap_or(2));
    let total = (p_partner + tariff_signed + shipping).max(Milli(100));
    (total, tariff_signed, shipping)
}

/// Bilateral net unit export proceeds to a specific open-market partner civilization.
pub fn partner_export_quote(
    world: &WorldV2,
    host_pid: &str,
    partner_pid: &str,
    res: &str,
) -> (Milli, Milli, Milli) {
    let p_partner = domestic_price(world, partner_pid, res);
    let export_bp = world
        .polities
        .get(host_pid)
        .and_then(|p| p.fiscal.tariffs.get(res))
        .map(|t| t.export_bp)
        .unwrap_or(world.rules_cfg.tariff_export_bp[1]);
    let tariff_signed = p_partner.mul_bp(export_bp as i64);
    let shipping = route_cost(world, host_pid, trade_hops(world,host_pid,partner_pid).unwrap_or(2));
    let net = (p_partner - tariff_signed - shipping).max(Milli(100));
    (net, tariff_signed, shipping)
}

/// Landed unit price when importing `res` via best open-market partner (or reference quote when closed):
/// returns `(total_landed, tariff_signed, shipping)`.
pub fn effective_import_quote(world: &WorldV2, polity_id: &str, res: &str) -> (Milli, Milli, Milli) {
    let partners = open_market_partners(world, polity_id);
    if let Some(best) = partners
        .iter()
        .map(|p| partner_import_quote(world, polity_id, p, res))
        .min_by_key(|q| q.0.raw())
    {
        return best;
    }
    let p_intl = international_price(world, res);
    let import_bp = world
        .polities
        .get(polity_id)
        .and_then(|p| p.fiscal.tariffs.get(res))
        .map(|t| t.import_bp)
        .unwrap_or(world.rules_cfg.tariff_import_bp[1]);
    let tariff_signed = p_intl.mul_bp(import_bp as i64);
    let shipping = intl_shipping_cost(world, polity_id);
    let total = (p_intl + tariff_signed + shipping).max(Milli(100));
    (total, tariff_signed, shipping)
}

/// Net unit proceeds when exporting `res` via best open-market partner (or reference quote when closed):
/// returns `(net_proceeds, tariff_signed, shipping)`.
pub fn effective_export_quote(world: &WorldV2, polity_id: &str, res: &str) -> (Milli, Milli, Milli) {
    let partners = open_market_partners(world, polity_id);
    if let Some(best) = partners
        .iter()
        .map(|p| partner_export_quote(world, polity_id, p, res))
        .max_by_key(|q| q.0.raw())
    {
        return best;
    }
    let p_intl = international_price(world, res);
    let export_bp = world
        .polities
        .get(polity_id)
        .and_then(|p| p.fiscal.tariffs.get(res))
        .map(|t| t.export_bp)
        .unwrap_or(world.rules_cfg.tariff_export_bp[1]);
    let tariff_signed = p_intl.mul_bp(export_bp as i64);
    let shipping = intl_shipping_cost(world, polity_id);
    let net = (p_intl - tariff_signed - shipping).max(Milli(100));
    (net, tariff_signed, shipping)
}

/// Idempotently recompute per-planet happiness, crime, and stability for `polity_id`
/// using each planet's own independent tax policy, local buildings, over-domain strain, and shortages!
pub fn refresh_polity_planet_mood(world: &mut WorldV2, polity_id: &str) {
    let Some(polity) = world.polities.get(polity_id) else {
        return;
    };
    let at_war = polity
        .diplomacy
        .values()
        .any(|d| matches!(d, DiplomaticState::War { .. }));
    let war_delta = if at_war { -400 } else { 0 };
    let domain_stats = crate::v2::planetary::compute_polity_domain_stats(world, polity_id);

    let planet_ids: Vec<String> = world
        .galaxy
        .planets
        .values()
        .filter(|p| {
            p.owner_polity.as_deref() == Some(polity_id)
                && p.stage == ColonizationStage::Operational
        })
        .map(|p| p.id.clone())
        .collect();

    for pid in planet_ids {
        let Some(pl_snap) = world.galaxy.planets.get(&pid).cloned() else {
            continue;
        };
        let (eff_tier, _, ind_tax_bp, cons_goods) =
            crate::v2::planetary::effective_planet_tax(world, polity_id, &pl_snap);
        let city_tax_bp =
            crate::v2::planetary::effective_city_consumption_tax_bp(world, polity_id, &pl_snap)
                as i32;
        let tier_idx = poll_tax_index(eff_tier);
        let tax_happy_delta = world.rules_cfg.poll_tax_happiness_bp[tier_idx]
            - ((city_tax_bp - 1_000) / 2);
        let ind_happy_delta = -(((ind_tax_bp as i32) - 1_500) / 4);
        let ctax_happy_delta = -250 * (cons_goods.len() as i32);
        let palace_bonus = if crate::v2::planetary::has_completed_wonder(
            world,
            polity_id,
            crate::v2::types::EmpireWonderKind::ImperialPalace,
        ) {
            800
        } else {
            0
        };

        let blockaded = world
            .galaxy
            .systems
            .get(&pl_snap.system_id)
            .map(|s| s.blockaded_days > 0)
            .unwrap_or(false);
        let blockade_delta = if blockaded { -1_000 } else { 0 };

        let is_direct = world
            .governance
            .planets
            .get(&pid)
            .map(|r| matches!(r.governance, PlanetGovernance::DirectRule))
            .unwrap_or(true);
        let is_capital = world
            .polities
            .get(polity_id)
            .map(|p| p.capital_planet_id == pid)
            .unwrap_or(false);
        let over_domain_crime = if is_direct && !is_capital {
            (domain_stats.over_domain as i32) * 450
        } else {
            0
        };

        let spires = crate::v2::planetary::civic_project_level(
            &pl_snap.dev,
            crate::v2::types::ImperialProjectKind::AdminSpire,
        ) as i32;
        let forts = crate::v2::planetary::civic_project_level(
            &pl_snap.dev,
            crate::v2::types::ImperialProjectKind::PlanetaryFortress,
        ) as i32;
        let shortage_pen = if pl_snap
            .dev
            .economy
            .shortage_tags
            .iter()
            .any(|t| t.contains("粮") || t.contains("消费"))
        {
            -550
        } else {
            0
        };

        if let Some(pl) = world.galaxy.planets.get_mut(&pid) {
            let infra_bonus = (((pl.infra_score_bp as i32) - 10_000) / 5).clamp(-500, 1_200);
            let happy = (7_200
                + tax_happy_delta
                + ind_happy_delta
                + ctax_happy_delta
                + war_delta
                + blockade_delta
                + infra_bonus
                + palace_bonus / 2
                + shortage_pen)
                .clamp(1_500, 9_800);
            let crime = ((7_500 - happy).max(0) / 3 + 350 + over_domain_crime
                - spires * 400
                - forts * 600)
                .clamp(50, 5_500);
            let stability =
                (happy - crime / 2 + 600 + palace_bonus + spires * 500 + forts * 300)
                    .clamp(1_800, 9_800);
            pl.happiness_bp = happy;
            pl.crime_bp = crime;
            pl.stability_bp = stability;
        }
    }
}

/// Change a polity's default Vic3 stratified poll/land tax tier (applies to planets inheriting empire defaults).
pub fn set_poll_tax_tier(
    world: &mut WorldV2,
    polity_id: &str,
    tier: PollTaxTier,
) -> Result<String, CoreError> {
    let polity = world
        .polities
        .get_mut(polity_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到政权: {polity_id}")))?;
    polity.fiscal.poll_tax_tier = tier;
    let rate_bp = poll_tax_rate_bp(&world.rules_cfg, tier);
    refresh_polity_planet_mood(world, polity_id);
    Ok(format!(
        "已调整帝国默认人头/土地税至 {}（税率 {}.{}%）",
        poll_tax_zh(tier),
        rate_bp / 100,
        (rate_bp % 100) / 10
    ))
}

/// Enable or disable a 10% Vic3 targeted consumption tax on `consumer_goods`, `food`, or `luxury_goods`.
pub fn toggle_consumption_tax(
    world: &mut WorldV2,
    polity_id: &str,
    res: &str,
    enabled: bool,
) -> Result<String, CoreError> {
    if !CONSUMPTION_TAX_GOODS.contains(&res) {
        return Err(CoreError::InvalidAction(format!(
            "不支持对「{}」征收消费税（仅支持民用消费品 / 战略粮食 / 贵族奢侈品）",
            resource_zh(res)
        )));
    }
    let polity = world
        .polities
        .get_mut(polity_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到政权: {polity_id}")))?;
    if enabled {
        polity.fiscal.consumption_tax_goods.insert(res.to_string());
    } else {
        polity.fiscal.consumption_tax_goods.remove(res);
    }
    refresh_polity_planet_mood(world, polity_id);
    Ok(format!(
        "已{}对「{}」加征 10% 精准消费税",
        if enabled { "开启" } else { "取消" },
        resource_zh(res)
    ))
}

fn classify_tariff_bucket(bp: i32) -> TariffPolicy {
    if bp <= 0 {
        TariffPolicy::Encourage
    } else if bp >= 2_200 {
        TariffPolicy::Protect
    } else {
        TariffPolicy::Balanced
    }
}

/// Set coarse 3-tier import/export tariff policies for a specific commodity (backwards-compatible).
pub fn set_resource_tariff(
    world: &mut WorldV2,
    polity_id: &str,
    res: &str,
    import_policy: TariffPolicy,
    export_policy: TariffPolicy,
) -> Result<String, CoreError> {
    if !is_known_resource(res) && !world.markets.international.base_prices.contains_key(res) {
        return Err(CoreError::InvalidAction(format!("未知关税商品: {res}")));
    }
    let import_bp = tariff_bp_for_policy(&world.rules_cfg, import_policy, true);
    let export_bp = tariff_bp_for_policy(&world.rules_cfg, export_policy, false);
    let polity = world
        .polities
        .get_mut(polity_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到政权: {polity_id}")))?;
    let prev = polity.fiscal.tariffs.get(res).cloned().unwrap_or_default();
    polity.fiscal.tariffs.insert(
        res.to_string(),
        ResourceTariffConfig {
            import_policy,
            export_policy,
            import_bp,
            export_bp,
            import_embargo: prev.import_embargo,
            export_embargo: prev.export_embargo,
        },
    );
    Ok(format!(
        "已更新「{}」关税：进口 {:+.0}% / 出口 {:+.0}%",
        resource_zh(res),
        (import_bp as f64) / 100.0,
        (export_bp as f64) / 100.0
    ))
}

/// Fine-grained per-commodity tariff & embargo control (`-20%..+50%` import, `-15%..+50%` export + embargo).
pub fn set_commodity_tariff_fine(
    world: &mut WorldV2,
    polity_id: &str,
    res: &str,
    import_bp: i32,
    export_bp: i32,
    import_embargo: bool,
    export_embargo: bool,
) -> Result<String, CoreError> {
    if !is_known_resource(res) && !world.markets.international.base_prices.contains_key(res) {
        return Err(CoreError::InvalidAction(format!("未知关税商品: {res}")));
    }
    let imp = import_bp.clamp(-2_000, 5_000);
    let exp = export_bp.clamp(-1_500, 5_000);
    let polity = world
        .polities
        .get_mut(polity_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到政权: {polity_id}")))?;
    polity.fiscal.tariffs.insert(
        res.to_string(),
        ResourceTariffConfig {
            import_policy: classify_tariff_bucket(imp),
            export_policy: classify_tariff_bucket(exp),
            import_bp: imp,
            export_bp: exp,
            import_embargo,
            export_embargo,
        },
    );
    let imp_str = if import_embargo {
        "禁运".to_string()
    } else {
        format!("{:+}%", imp / 100)
    };
    let exp_str = if export_embargo {
        "禁出口".to_string()
    } else {
        format!("{:+}%", exp / 100)
    };
    Ok(format!(
        "已细调「{}」海关税则：进口 {} / 出口 {}",
        resource_zh(res),
        imp_str,
        exp_str
    ))
}

/// Configure the 3 state-operated output routing ratios for a planet (must sum to `10000 bp`,
/// and `depot_system_id` must belong to `polity_id`).
pub fn set_planet_routing(
    world: &mut WorldV2,
    polity_id: &str,
    planet_id: &str,
    depot_system_id: String,
    store_bp: u16,
    sell_dom_bp: u16,
    export_intl_bp: u16,
) -> Result<String, CoreError> {
    let total_bp = (store_bp as u32) + (sell_dom_bp as u32) + (export_intl_bp as u32);
    if total_bp != 10_000 {
        return Err(CoreError::InvalidAction(format!(
            "星球资源流向三路配比之和必须等于 10000 bp，当前为 {total_bp} bp"
        )));
    }
    crate::v2::planetary::assert_lord_may_manage_planet(world, polity_id, planet_id)?;
    let planet = world
        .galaxy
        .planets
        .get(planet_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到星球: {planet_id}")))?;
    if planet.owner_polity.as_deref() != Some(polity_id) {
        return Err(CoreError::InvalidAction(format!(
            "星球 {planet_id} 不属于政权 {polity_id}"
        )));
    }
    if planet.stage != ColonizationStage::Operational {
        return Err(CoreError::InvalidAction(format!(
            "星球 {planet_id} 尚未建成运营，无法配置资源流向"
        )));
    }
    let depot_sys = world
        .galaxy
        .systems
        .get(&depot_system_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到仓库星系: {depot_system_id}")))?;
    if depot_sys.owner_polity.as_deref() != Some(polity_id) || depot_sys.occupied_by.is_some() {
        return Err(CoreError::InvalidAction(format!(
            "目标储运星系 {depot_system_id} 不属于本国或正被敌占"
        )));
    }
    let polity = world
        .polities
        .get_mut(polity_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到政权: {polity_id}")))?;
    polity.fiscal.planet_routing.insert(
        planet_id.to_string(),
        PlanetaryResourceRouting {
            depot_system_id: depot_system_id.clone(),
            store_depot_bp: store_bp,
            sell_domestic_bp: sell_dom_bp,
            export_intl_bp,
        },
    );
    Ok(format!(
        "已设置星球 {planet_id} 资源流向：储运({depot_system_id}) {}% / 内销 {}% / 出口 {}%",
        store_bp / 100,
        sell_dom_bp / 100,
        export_intl_bp / 100
    ))
}

/// Pure-Rust Just-In-Time (JIT) live price quote for a single required material line,
/// sharing a deterministic decreasing `remaining_subsidy_budget` across lines in the same order!
/// - B3: caps negative-tariff import subsidies against actual remaining Polity treasury balance
///   and compares channels using the ACTUAL affordable subsidy (100% Quote-vs-Execution parity!).
/// - B4/A3: hard `import_embargo = true` is ABSOLUTELY non-bypassable (even under `Aggressive` smuggling!).
/// - Credits self-mined concession ore (or contract-liened reserve) in HQ at 0 cash cost.
pub fn jit_quote_material_line_with_budget(
    world: &WorldV2,
    corp_id: &str,
    res: &str,
    need: Milli,
    channel_pref: JitProcurementChannel,
    lien_contract_id: Option<&str>,
    remaining_subsidy_budget: &mut Milli,
) -> MaterialQuoteLineV2 {
    let (host_pid, hq_sys, smug_lvl) = match world.corps.get(corp_id) {
        Some(c) => (c.host_polity_id.clone(), c.hq_system_id.clone(), c.smuggling_level),
        None => {
            return MaterialQuoteLineV2 {
                resource_id: res.to_string(),
                required_qty: need,
                concession_credit_qty: Milli::ZERO,
                order_qty: need,
                channel: "blocked".to_string(),
                unit_price: Milli::ZERO,
                tariff_or_subsidy_total: Milli::ZERO,
                subtotal: Milli::ZERO,
                embargo_blocked: true,
                note: "未知公司".to_string(),
            };
        }
    };

    let owner = OwnerId::Corp(corp_id.to_string());
    let hq_loc = LocationId::System(hq_sys.clone());
    let hq_blockaded = world
        .galaxy
        .systems
        .get(&hq_sys)
        .is_some_and(|s| s.blockaded_days > 0 || s.occupied_by.is_some());

    // Self-mined ore / concession-refined reserve (or contract-liened reserve) at HQ credits 1:1 at 0 cash cost!
    let mut credit = Milli::ZERO;
    if let Some(cid) = lien_contract_id {
        let cid_owned = cid.to_string();
        let lien_have = world
            .assets
            .stock(&owner, &hq_loc, &ItemKey::resource(res), Some(&cid_owned));
        credit += lien_have.min(need);
    }
    let rem_after_lien = (need - credit).max(Milli::ZERO);
    let free_hq = world
        .assets
        .stock(&owner, &hq_loc, &ItemKey::resource(res), None);
    let self_credit = free_hq.min(rem_after_lien);
    credit += self_credit;
    let order_qty = (need - credit).max(Milli::ZERO);

    if order_qty.raw() <= 0 {
        return MaterialQuoteLineV2 {
            resource_id: res.to_string(),
            required_qty: need,
            concession_credit_qty: credit,
            order_qty: Milli::ZERO,
            channel: "concession_self".to_string(),
            unit_price: Milli::ZERO,
            tariff_or_subsidy_total: Milli::ZERO,
            subtotal: Milli::ZERO,
            embargo_blocked: false,
            note: "矿权自产/总部直供全额抵扣".to_string(),
        };
    }

    if hq_blockaded {
        return MaterialQuoteLineV2 {
            resource_id: res.to_string(),
            required_qty: need,
            concession_credit_qty: credit,
            order_qty,
            channel: "blocked".to_string(),
            unit_price: domestic_price(world, &host_pid, res),
            tariff_or_subsidy_total: Milli::ZERO,
            subtotal: Milli::ZERO,
            embargo_blocked: true,
            note: "总部星系遭封锁，无法即时订货".to_string(),
        };
    }

    let p_dom = domestic_price(world, &host_pid, res);
    let dom_total = mul_milli(order_qty, p_dom).max(Milli(1));

    let tariff_cfg = world
        .polities
        .get(&host_pid)
        .and_then(|p| p.fiscal.tariffs.get(res))
        .cloned()
        .unwrap_or_default();
    // B4 / A3: Hard import embargo is ABSOLUTELY non-bypassable even under Aggressive smuggling!
    let disconnected = open_market_partners(world,&host_pid).is_empty();
    let intl_embargoed = tariff_cfg.import_embargo || disconnected;

    let (landed, raw_tariff_unit, ship_unit) = effective_import_quote(world, &host_pid, res);
    let p_intl = (landed - ship_unit - raw_tariff_unit).max(Milli(1));
    let smug_keep_bp: i64 = match smug_lvl {
        SmugglingLevel::None => 10_000,
        SmugglingLevel::Discreet => 6_000,
        SmugglingLevel::Aggressive => 2_500,
    };
    let intl_ext_total =
        (mul_milli(order_qty, p_intl) + mul_milli(order_qty, ship_unit)).max(Milli(1));
    let raw_tariff_total = mul_milli(order_qty, raw_tariff_unit);
    let (intl_tariff_total, subsidy_used) = if raw_tariff_total.raw() > 0 {
        (raw_tariff_total.mul_bp_floor(smug_keep_bp), Milli::ZERO)
    } else if raw_tariff_total.raw() < 0 {
        let sub_want = Milli(-raw_tariff_total.raw());
        let actual_sub = sub_want.min((*remaining_subsidy_budget).max(Milli::ZERO));
        (Milli(-actual_sub.raw()), actual_sub)
    } else {
        (Milli::ZERO, Milli::ZERO)
    };
    let intl_total = (intl_ext_total + intl_tariff_total).max(Milli(1));
    let eff_intl_unit = if order_qty.raw() > 0 {
        Milli(
            (((intl_total.raw() as i128) * 1_000) / (order_qty.raw() as i128))
                .clamp(1, i64::MAX as i128) as i64,
        )
    } else {
        p_intl
    };

    let choose_intl = match channel_pref {
        JitProcurementChannel::DomesticOnly => false,
        JitProcurementChannel::InternationalOnly => !intl_embargoed,
        JitProcurementChannel::AutoCheapest => !intl_embargoed && intl_total.raw() < dom_total.raw(),
    };

    if channel_pref == JitProcurementChannel::InternationalOnly && intl_embargoed {
        return MaterialQuoteLineV2 {
            resource_id: res.to_string(),
            required_qty: need,
            concession_credit_qty: credit,
            order_qty,
            channel: "blocked".to_string(),
            unit_price: eff_intl_unit,
            tariff_or_subsidy_total: Milli::ZERO,
            subtotal: intl_total,
            embargo_blocked: true,
            note: if disconnected && !tariff_cfg.import_embargo { "无可通航的贸易伙伴".into() } else {format!("帝国海关已对{}实施硬进口禁运（不可绕过）", resource_zh(res))},
        };
    }

    if choose_intl {
        if subsidy_used.raw() > 0 {
            *remaining_subsidy_budget = (*remaining_subsidy_budget - subsidy_used).max(Milli::ZERO);
        }
        let note = match channel_pref {
            JitProcurementChannel::InternationalOnly => {
                if intl_tariff_total.raw() < 0 {
                    "国际含实额补贴即时订货"
                } else if smug_lvl != SmugglingLevel::None && intl_tariff_total.raw() > 0 {
                    "国际走私避税即时订货"
                } else {
                    "国际含税即时订货"
                }
            }
            _ => {
                if intl_tariff_total.raw() < 0 {
                    "自动比价·国际补贴更低"
                } else if smug_lvl != SmugglingLevel::None && intl_tariff_total.raw() > 0 {
                    "自动比价·国际避税更低"
                } else {
                    "自动比价·国际含税更低"
                }
            }
        };
        MaterialQuoteLineV2 {
            resource_id: res.to_string(),
            required_qty: need,
            concession_credit_qty: credit,
            order_qty,
            channel: "international".to_string(),
            unit_price: eff_intl_unit,
            tariff_or_subsidy_total: intl_tariff_total,
            subtotal: intl_total,
            embargo_blocked: false,
            note: note.to_string(),
        }
    } else {
        let note = match channel_pref {
            JitProcurementChannel::DomesticOnly => "国内 0 税即时订货",
            _ if intl_embargoed => "国际硬禁运·自动转国内 0 税订货",
            _ => "自动比价·国内 0 税更低",
        };
        MaterialQuoteLineV2 {
            resource_id: res.to_string(),
            required_qty: need,
            concession_credit_qty: credit,
            order_qty,
            channel: "domestic".to_string(),
            unit_price: p_dom,
            tariff_or_subsidy_total: Milli::ZERO,
            subtotal: dom_total,
            embargo_blocked: false,
            note: note.to_string(),
        }
    }
}

/// Single-line wrapper using current Polity treasury balance.
pub fn jit_quote_material_line(
    world: &WorldV2,
    corp_id: &str,
    res: &str,
    need: Milli,
    channel_pref: JitProcurementChannel,
    lien_contract_id: Option<&str>,
) -> MaterialQuoteLineV2 {
    let mut budget = world
        .corps
        .get(corp_id)
        .map(|c| world.ledger.balance(&AccountId::Polity(c.host_polity_id.clone())))
        .unwrap_or(Milli::ZERO);
    jit_quote_material_line_with_budget(
        world,
        corp_id,
        res,
        need,
        channel_pref,
        lien_contract_id,
        &mut budget,
    )
}

/// Deterministic sorted batch JIT material quote sharing one decreasing Polity subsidy budget (B3).
/// Returns `(lines, total_cash_due, net_tariff_total)`.
pub fn jit_quote_materials_batch(
    world: &WorldV2,
    corp_id: &str,
    demands: &BTreeMap<String, Milli>,
    channel_pref: JitProcurementChannel,
    lien_contract_id: Option<&str>,
) -> Result<(Vec<MaterialQuoteLineV2>, Milli, Milli), CoreError> {
    let host_pid = world
        .corps
        .get(corp_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到公司: {corp_id}")))?
        .host_polity_id
        .clone();
    let mut space=super::mobilization::free(world,&host_pid);
    let mut remaining_subsidy_budget = world.ledger.balance(&AccountId::Polity(host_pid.clone()));
    let mut lines = Vec::new();
    let mut total_cash_due = Milli::ZERO;
    let mut net_tariff_total = Milli::ZERO;
    for (res, &need) in demands {
        if need.raw() <= 0 {
            continue;
        }
        let subsidy_before = remaining_subsidy_budget;
        let mut line = jit_quote_material_line_with_budget(
            world,
            corp_id,
            res,
            need,
            channel_pref,
            lien_contract_id,
            &mut remaining_subsidy_budget,
        );
        let mut next = space;
        match super::mobilization::plan(
            world,
            &host_pid,
            &world.corps[corp_id].hq_system_id,
            &line,
            &mut next,
        ) {
            Ok(_) => space = next,
            Err(note) => {
                // If AutoCheapest picked an international route whose merchant capacity / partner stock
                // is currently constrained, cleanly fall back to DomesticOnly before marking blocked!
                if channel_pref == JitProcurementChannel::AutoCheapest
                    && line.channel == "international"
                {
                    let mut dom_budget = subsidy_before;
                    let dom_line = jit_quote_material_line_with_budget(
                        world,
                        corp_id,
                        res,
                        need,
                        JitProcurementChannel::DomesticOnly,
                        lien_contract_id,
                        &mut dom_budget,
                    );
                    let mut dom_next = space;
                    if super::mobilization::plan(
                        world,
                        &host_pid,
                        &world.corps[corp_id].hq_system_id,
                        &dom_line,
                        &mut dom_next,
                    )
                    .is_ok()
                    {
                        line = dom_line;
                        remaining_subsidy_budget = dom_budget;
                        space = dom_next;
                    } else {
                        line.channel = "blocked".into();
                        line.note = note;
                    }
                } else {
                    line.channel = "blocked".into();
                    line.note = note;
                }
            }
        }
        total_cash_due += line.subtotal;
        net_tariff_total += line.tariff_or_subsidy_total;
        lines.push(line);
    }
    Ok((lines, total_cash_due, net_tariff_total))
}

/// Atomically execute Just-In-Time (JIT) material procurement at live market prices upon build/test confirmation.
/// - B2: Pre-validates ALL blocked channels, cash balances, and concession stock quantities BEFORE any state mutation (ZERO partial failure!).
/// - B3: Uses `jit_quote_materials_batch` with shared decreasing subsidy budget so actual settlement matches quote to the exact milli!
/// - Deposits ZERO hoarded stock into warehouses; settles every domestic/international/tariff/subsidy leg via `Ledger`.
/// Returns `(total_cash_paid, net_tariff_to_polity, settled_lines)`.
pub fn jit_procure_materials(
    world: &mut WorldV2,
    corp_id: &str,
    demands: &BTreeMap<String, Milli>,
    channel_pref: JitProcurementChannel,
    lien_contract_id: Option<&str>,
    reason_prefix: &str,
) -> Result<(Milli, Milli, Vec<MaterialQuoteLineV2>), CoreError> {
    let (paid, tariff, lines, _) = settle_jit(
        world, corp_id, demands, channel_pref, lien_contract_id, reason_prefix, JitUse::Consume,
    )?;
    Ok((paid, tariff, lines))
}

pub(super) enum JitUse {
    Consume,
    #[allow(dead_code)]
    Stage,
}

/// The fourth result is historical cost released from existing HQ inventory.
/// It is a valuation only and is never paid or charged to monthly COGS twice.
pub(super) fn settle_jit(
    world: &mut WorldV2,
    corp_id: &str,
    demands: &BTreeMap<String, Milli>,
    channel_pref: JitProcurementChannel,
    lien_contract_id: Option<&str>,
    reason_prefix: &str,
    usage: JitUse,
) -> Result<(Milli, Milli, Vec<MaterialQuoteLineV2>, Milli), CoreError> {
    let (host_pid, hq_sys, smug_lvl) = {
        let corp = world
            .corps
            .get(corp_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到公司: {corp_id}")))?;
        (
            corp.host_polity_id.clone(),
            corp.hq_system_id.clone(),
            corp.smuggling_level,
        )
    };

    let (lines, total_cash_due, _) =
        jit_quote_materials_batch(world, corp_id, demands, channel_pref, lien_contract_id)?;

    // 1. Pre-validate zero blocked lines
    for line in &lines {
        if line.channel == "blocked" {
            return Err(CoreError::InvalidAction(format!(
                "即时订货受阻（{}）：{}",
                resource_zh(&line.resource_id),
                line.note
            )));
        }
    }

    let mut space=super::mobilization::free(world,&host_pid);
    let mut manifests=BTreeMap::new();
    for l in &lines {
        manifests.insert(l.resource_id.clone(),super::mobilization::plan(world,&host_pid,&hq_sys,l,&mut space).map_err(CoreError::InvalidAction)?);
    }
    // 2. Pre-validate exact HQ concession/lien stock deductions BEFORE touching Ledger (B2)
    let owner = OwnerId::Corp(corp_id.to_string());
    let hq_loc = LocationId::System(hq_sys.clone());
    let mut stock_removals: Vec<(String, Option<String>, Milli)> = Vec::new();
    for line in &lines {
        if line.concession_credit_qty.raw() > 0 {
            let mut rem = line.concession_credit_qty;
            if let Some(cid) = lien_contract_id {
                let cid_owned = cid.to_string();
                let lhave = world
                    .assets
                    .stock(&owner, &hq_loc, &ItemKey::resource(&line.resource_id), Some(&cid_owned));
                let take_l = lhave.min(rem);
                if take_l.raw() > 0 {
                    stock_removals.push((line.resource_id.clone(), Some(cid_owned), take_l));
                    rem -= take_l;
                }
            }
            if rem.raw() > 0 {
                let fhave = world
                    .assets
                    .stock(&owner, &hq_loc, &ItemKey::resource(&line.resource_id), None);
                if fhave < rem {
                    return Err(CoreError::InvalidAction(format!(
                        "即时抵扣预检失败：{} 自产矿余额不足",
                        resource_zh(&line.resource_id)
                    )));
                }
                stock_removals.push((line.resource_id.clone(), None, rem));
            }
        }
    }

    // 3. The contract key reserves physical inventory only. The yard pays in cash.
    let corp_acc = AccountId::Corp(corp_id.to_string());
    let pol_acc = AccountId::Polity(host_pid.clone());
    let corp_bal = world.ledger.balance(&corp_acc);
    if corp_bal < total_cash_due {
        return Err(CoreError::InvalidAction(format!(
            "即时订货资金不足：本次需实时支付 {}，账面可用 {}",
            fmt_milli(total_cash_due),
            fmt_milli(corp_bal)
        )));
    }

    // 4. Build full atomic Ledger SettlementPlan
    let mut postings: Vec<Posting> = Vec::new();
    let mut net_tariff_total = Milli::ZERO;
    let mut total_paid = Milli::ZERO;
    let mut heat_gain: u32 = 0;

    for line in &lines {
        if line.order_qty.raw() <= 0 {
            continue;
        }
        if line.channel == "domestic" {
            let loads=&manifests[&line.resource_id];
            let mut allocated=Milli::ZERO;
            for (i,load) in loads.iter().enumerate(){
                let value=if i+1==loads.len(){line.subtotal-allocated}else{
                    Milli((line.subtotal.raw() as i128*load.qty.raw() as i128/line.order_qty.raw() as i128) as i64)
                };
                allocated+=value;
                // Freight is included in the quoted delivered price. Never charge twice.
                let freight = mul_milli(load.qty, route_cost(world, &host_pid, (load.days / 8) as u32)).min(value);
                let value = value - freight;
                if freight > Milli::ZERO {
                    postings.push(Posting { from: corp_acc.clone(), to: super::haulers::account(&host_pid),
                        amount: freight, reason: format!("国内订货运费 {}",line.resource_id), external_kind: None });
                }
                if value > Milli::ZERO {
                    postings.push(Posting {
                        from: corp_acc.clone(),
                        to: load.seller.clone(),
                        amount: value,
                        reason: format!("{reason_prefix}·国内即时订货 {}", line.resource_id),
                        external_kind: None,
                    });
                }
            }
            total_paid += line.subtotal;
        } else if line.channel == "international" {
            let seller = manifests[&line.resource_id][0].seller.clone();
            let AccountId::DomesticCorpPool(ref partner) = seller else {
                return Err(CoreError::InvalidAction("未找到供货商".into()));
            };
            let freight_unit = partner_import_quote(world, &host_pid, partner, &line.resource_id).2;
            let amount = line.subtotal - line.tariff_or_subsidy_total;
            let freight = mul_milli(line.order_qty, freight_unit).min(amount);
            let tariff = line.tariff_or_subsidy_total;
            for (from, to, value, reason) in [
                (pol_acc.clone(), corp_acc.clone(), Milli(-tariff.raw()), "进口补贴"),
                (corp_acc.clone(), seller, amount - freight, "进口货款"),
                (corp_acc.clone(), super::haulers::account(&host_pid), freight, "运费"),
                (corp_acc.clone(), pol_acc.clone(), tariff, "进口关税"),
            ] {
                if value > Milli::ZERO {
                    postings.push(Posting {from, to, amount: value,
                        reason: format!("{reason_prefix}·{reason} {}",line.resource_id),
                        external_kind: None});
                }
            }
            net_tariff_total += line.tariff_or_subsidy_total;
            total_paid += line.subtotal;
            if smug_lvl != SmugglingLevel::None {
                let add = match smug_lvl {
                    SmugglingLevel::None => 0,
                    SmugglingLevel::Discreet => 450,
                    SmugglingLevel::Aggressive => 1_100,
                };
                heat_gain = heat_gain.saturating_add(add);
            }
        }
    }

    // 5. Commit Ledger atomically FIRST (all inputs already pre-verified!)
    if !postings.is_empty() {
        world.ledger.commit_batch(postings)?;
    }

    // 6. Commit pre-verified concession stock removals & domestic/international demand telemetry
    let mut used_cost = Milli::ZERO;
    match usage {
        JitUse::Consume => {
            for (res_id, lien_opt, qty) in stock_removals {
                used_cost += world.assets.take_costed_stock(
                    &owner, &hq_loc, &ItemKey::resource(&res_id), lien_opt.as_ref(), qty,
                )?;
            }
        }
        JitUse::Stage => {
            // Existing credits stay untouched. Only actual new deliveries enter stock.
            for line in &lines {
                if line.order_qty > Milli::ZERO {
                    world.assets.add_costed_stock(
                        owner.clone(), hq_loc.clone(), ItemKey::resource(&line.resource_id),
                        lien_contract_id.map(str::to_owned), line.order_qty, line.subtotal,
                    )?;
                }
            }
        }
    }

    let mkt_owner = OwnerId::Market(host_pid.clone());
    let cap_sys = world
        .polities
        .get(&host_pid)
        .map(|p| p.capital_system_id.clone())
        .unwrap_or_else(|| hq_sys.clone());

    for line in &lines {
        if line.order_qty.raw() > 0 {
            if line.channel == "domestic" {
                if let Some(dm) = world.markets.domestic.get_mut(&host_pid) {
                    *dm.monthly_demand.entry(line.resource_id.clone()).or_insert(Milli::ZERO) +=
                        line.order_qty;
                }
                let loads=&manifests[&line.resource_id];
                let mut allocated=Milli::ZERO;
                for (i,load) in loads.iter().enumerate(){
                    super::mobilization::reserve(world,&host_pid,load.qty,load.days);
                    let value=if i+1==loads.len(){line.subtotal-allocated}else{
                        Milli((line.subtotal.raw() as i128*load.qty.raw() as i128/line.order_qty.raw() as i128) as i64)
                    };
                    allocated+=value;
                    let freight = mul_milli(load.qty, route_cost(world, &host_pid, (load.days / 8) as u32)).min(value);
                    let value = value - freight;
                    if let Some(pid)=&load.planet {
                        let sec=super::corporate_market::sector_for_commodity(&line.resource_id).unwrap();
                        let f=world.galaxy.planets.get_mut(pid).unwrap().dev.firms.get_mut(&sec).unwrap();
                        *f.output_inventory.get_mut(&line.resource_id).unwrap()-=load.qty;
                        let cogs = mul_milli(load.qty, f.inventory_unit_cost.get(&line.resource_id).copied().unwrap_or_default());
                        let sale = world.ledger.mobilization.entry(host_pid.clone()).or_default()
                            .pending_sales.entry(f.id.clone()).or_default();
                        sale.0 += load.qty;
                        sale.1 += value;
                        sale.2 += cogs;
                        f.cash=world.ledger.balance(&load.seller);
                    } else {
                        world.assets.remove_stock(&mkt_owner,&LocationId::System(cap_sys.clone()),&ItemKey::resource(&line.resource_id),None,load.qty)?;
                    }
                }
            } else if line.channel == "international" {
                for load in &manifests[&line.resource_id] {
                    if let AccountId::DomesticCorpPool(partner) = &load.seller {
                        world.assets.remove_stock(&OwnerId::Market(partner.clone()),
                            &LocationId::System(world.polities[partner].capital_system_id.clone()),
                            &ItemKey::resource(&line.resource_id), None, load.qty)?;
                    }
                    super::mobilization::reserve(world,&host_pid,load.qty,load.days);
                }
                *world
                    .markets
                    .international
                    .monthly_demand
                    .entry(line.resource_id.clone())
                    .or_insert(Milli::ZERO) += line.order_qty;
            }
        }
    }

    if let Some(polity) = world.polities.get_mut(&host_pid) {
        polity.current_month_tariff_acc += net_tariff_total;
        polity.last_monthly_tariff_revenue = polity.current_month_tariff_acc;
        if net_tariff_total.raw() < 0 {
            polity.last_monthly_expense += Milli(-net_tariff_total.raw());
        }
    }
    if let Some(corp) = world.corps.get_mut(corp_id) {
        if heat_gain > 0 {
            corp.smuggling_heat_bp = (corp.smuggling_heat_bp + heat_gain).min(10_000);
        }
    }

    Ok((total_paid, net_tariff_total, lines, used_cost))
}

// The importing wholesale market replenishes one resolved month of orders.
// Delivery raises stock immediately, so repeated sales cannot reuse the gap.
fn import_gap(w: &WorldV2, id: &str, res: &str) -> Milli {
    let Some(book) = w.markets.domestic.get(id) else {return Milli::ZERO};
    // A customer's purchase from this port also appears in current
    // turnover and must not give them an immediate buy-back guarantee.
    let demand = book.last_monthly_demand.get(res).copied().unwrap_or_default();
    let stock = w.assets.stock(&OwnerId::Market(id.into()),
        &LocationId::System(w.polities[id].capital_system_id.clone()), &ItemKey::resource(res), None);
    (demand - stock).max(Milli::ZERO)
}

/// Execute a corporation commodity buy/sell trade on either `"domestic"` (0 tariff)
/// or `"international"` (TradeGate + atomic `Corp <-> Polity` tariff/subsidy settlement).
pub fn execute_corp_market_trade(
    world: &mut WorldV2,
    corp_id: &str,
    market: &str,
    side: &str,
    res: &str,
    qty: Milli,
) -> Result<String, CoreError> {
    if qty.raw() <= 0 {
        return Err(CoreError::InvalidAction("交易数量必须大于 0".into()));
    }
    let market_norm = market.trim().to_ascii_lowercase();
    let explicit_partner = market_norm
        .strip_prefix("partner:")
        .map(str::to_string);
    if market_norm != "domestic" && market_norm != "international" && explicit_partner.is_none() {
        return Err(CoreError::InvalidAction(format!(
            "无效市场类型: `{market}`（应为 domestic、international 或 partner:<polity_id>）"
        )));
    }
    if side != "buy" && side != "sell" {
        return Err(CoreError::InvalidAction(format!(
            "无效交易方向: `{side}`（应为 buy 或 sell）"
        )));
    }
    if !is_known_resource(res) && !world.markets.international.base_prices.contains_key(res) {
        return Err(CoreError::InvalidAction(format!("未知商品: {res}")));
    }

    let (host_pid, hq_sys_id) = {
        let corp = world
            .corps
            .get(corp_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到公司: {corp_id}")))?;
        (corp.host_polity_id.clone(), corp.hq_system_id.clone())
    };
    let cap_sys_id = world
        .polities
        .get(&host_pid)
        .map(|p| p.capital_system_id.clone())
        .unwrap_or_else(|| hq_sys_id.clone());

    let corp_acc = AccountId::Corp(corp_id.to_string());
    let polity_acc = AccountId::Polity(host_pid.clone());
    let hh_acc = AccountId::Households(host_pid.clone());
    let corp_pool_acc = AccountId::DomesticCorpPool(host_pid.clone());
    let corp_owner = OwnerId::Corp(corp_id.to_string());
    let mkt_owner = OwnerId::Market(host_pid.clone());
    let hq_loc = LocationId::System(hq_sys_id);
    let cap_loc = LocationId::System(cap_sys_id);
    let item = ItemKey::resource(res);

    if market_norm == "domestic" {
        let price = domestic_price(world, &host_pid, res);
        let gross = mul_milli(qty, price).max(Milli(1));

        if side == "buy" {
            // Player B buys physical goods strictly from real domestic planetary firms' `output_inventory`
            // (or buffered `OwnerId::Market` stock) via the single unified `execute_domestic_fill` primitive!
            // ZERO phantom commodities; real revenue flows directly into each selling `AccountId::DomesticFirm`!
            let cap_pid = world
                .polities
                .get(&host_pid)
                .map(|p| p.capital_planet_id.clone())
                .unwrap_or_default();
            let corp_cash = world.ledger.balance(&corp_acc);
            if corp_cash.raw() <= 0 {
                return Err(CoreError::InvalidAction("公司账户现金不足".into()));
            }
            let fill = crate::v2::corporate_market::execute_domestic_fill(
                world,
                &host_pid,
                &cap_pid,
                &corp_acc,
                res,
                qty,
                corp_cash,
                false,
                None,
                true,
            )?;
            if fill.qty_filled.raw() <= 0 {
                return Err(CoreError::InvalidAction(format!(
                    "国内市场当前「{}」可售企业现货库存不足或余额不够（请等待国内企业月结产货或扩产/签署互开市场进口）",
                    resource_zh(res)
                )));
            }
            world
                .assets
                .add_costed_stock(corp_owner, hq_loc, item, None, fill.qty_filled, fill.total_spent)?;
            let book = world
                .markets
                .domestic
                .entry(host_pid.clone())
                .or_insert_with(make_market_book);
            *book
                .monthly_demand
                .entry(res.to_string())
                .or_insert(Milli::ZERO) += fill.qty_filled;
            if let Some(corp) = world.corps.get_mut(corp_id) {
                corp.monthly_cogs_acc += fill.total_spent;
            }
            return Ok(format!(
                "国内市场向各星实体企业买入「{}」{} 单位（零关税），支付 {} 信用币",
                resource_zh(res),
                fmt_milli(fill.qty_filled),
                fmt_milli(fill.total_spent)
            ));
        } else {
            // Sell to domestic market (paid from DomesticCorpPool, falling back to Households if tight)
            let have = world.assets.total_owner_stock(&corp_owner, res);
            if have.raw() < qty.raw() {
                return Err(CoreError::InvalidAction(format!(
                    "公司库存不足：{} 仅有 {}，欲售 {}",
                    resource_zh(res),
                    fmt_milli(have),
                    fmt_milli(qty)
                )));
            }
            let pool_bal = world.ledger.balance(&corp_pool_acc);
            let from_pool = gross.min(pool_bal);
            let rem = gross - from_pool;
            let mut postings = Vec::new();
            if from_pool.raw() > 0 {
                postings.push(Posting {
                    from: corp_pool_acc.clone(),
                    to: corp_acc.clone(),
                    amount: from_pool,
                    reason: format!("国内产业市场出售 {} x{}", resource_zh(res), fmt_milli(qty)),
                    external_kind: None,
                });
            }
            if rem.raw() > 0 {
                postings.push(Posting {
                    from: hh_acc.clone(),
                    to: corp_acc.clone(),
                    amount: rem,
                    reason: format!("国内市场居民承接 {} x{}", resource_zh(res), fmt_milli(qty)),
                    external_kind: None,
                });
            }
            world.ledger.commit_batch(postings)?;
            world
                .assets
                .consume_any_location(&corp_owner, &hq_loc, &item, qty)?;
            world
                .assets
                .add_stock(mkt_owner, cap_loc, item, None, qty)?;
            let book = world
                .markets
                .domestic
                .entry(host_pid.clone())
                .or_insert_with(make_market_book);
            *book
                .monthly_supply
                .entry(res.to_string())
                .or_insert(Milli::ZERO) += qty;
            if let Some(corp) = world.corps.get_mut(corp_id) {
                corp.monthly_revenue_acc += gross;
            }
            return Ok(format!(
                "国内市场售出「{}」{} 单位（零关税），实收 {} 信用币",
                resource_zh(res),
                fmt_milli(qty),
                fmt_milli(gross)
            ));
        }
    }

    // Diplomatic Open-Market Gate: interstellar trading is CLOSED until First Contact + Mutual Open-Market Treaty!
    let partners = open_market_partners(world, &host_pid);
    if partners.is_empty() {
        return Err(CoreError::InvalidAction(
            "星际市场尚未开启：请先在星图探明其他文明并在「列强外交」签署『互开市场条约』后方可进行跨星际贸易！".into(),
        ));
    }
    let partner_pid = if let Some(req_p) = explicit_partner {
        if !partners.contains(&req_p) {
            return Err(CoreError::InvalidAction(format!(
                "尚未与文明 {req_p} 签署互开市场条约，禁止跨国交易"
            )));
        }
        req_p
    } else if side == "buy" {
        partners
            .iter()
            .filter(|p| world.assets.stock(&OwnerId::Market((*p).clone()),
                &LocationId::System(world.polities[*p].capital_system_id.clone()), &item, None) >= qty)
            .min_by_key(|p| partner_import_quote(world, &host_pid, p, res).0.raw())
            .cloned()
            .ok_or_else(|| CoreError::InvalidAction("贸易伙伴实际库存不足".into()))?
    } else {
        partners
            .iter()
            .filter(|p| import_gap(world,p,res) >= qty
                && world.ledger.balance(&AccountId::DomesticCorpPool((*p).clone())) >= mul_milli(qty,domestic_price(world,p,res)))
            .max_by_key(|p| partner_export_quote(world, &host_pid, p, res).0.raw())
            .cloned()
            .ok_or_else(|| CoreError::InvalidAction("没有足额出资且缺货的进口商".into()))?
    };
    let hops = trade_hops(world,&host_pid,&partner_pid).ok_or_else(||CoreError::InvalidAction("跨国航道中断".into()))?;
    if qty > super::mobilization::free(world,&host_pid) {return Err(CoreError::InvalidAction("国际运输舱位不足".into()));}
    let partner_name = world
        .polities
        .get(&partner_pid)
        .map(|p| p.name.clone())
        .unwrap_or_else(|| partner_pid.clone());
    let partner_pool_acc = AccountId::DomesticCorpPool(partner_pid.clone());
    let seller = OwnerId::Market(partner_pid.clone());
    let port = LocationId::System(world.polities[&partner_pid].capital_system_id.clone());
    if side == "buy" && world.assets.stock(&seller, &port, &item, None) < qty {
        return Err(CoreError::InvalidAction("贸易伙伴实际库存不足".into()));
    }

    // Bilateral Interstellar Trade + Atomic Tariff/Subsidy Settlement + Hard Embargo Check & Smuggling Posture
    let smug_lvl = world
        .corps
        .get(corp_id)
        .map(|c| c.smuggling_level)
        .unwrap_or_default();
    let tariff_cfg = world
        .polities
        .get(&host_pid)
        .and_then(|p| p.fiscal.tariffs.get(res))
        .cloned()
        .unwrap_or_default();
    if side == "buy" && tariff_cfg.import_embargo {
        return Err(CoreError::InvalidAction(format!(
            "帝国海关已对「{}」实施硬进口禁运，不可绕过（请转向国内市场）",
            resource_zh(res)
        )));
    }
    if side == "sell" && tariff_cfg.export_embargo {
        return Err(CoreError::InvalidAction(format!(
            "帝国海关已对「{}」实施硬出口禁令，仅限国内市场流通",
            resource_zh(res)
        )));
    }
    let p_partner = domestic_price(world, &partner_pid, res);
    let (smug_keep_bp, smug_heat_add): (i64, u32) = match smug_lvl {
        crate::v2::types::SmugglingLevel::None => (10_000, 0),
        crate::v2::types::SmugglingLevel::Discreet => (6_000, 800),
        crate::v2::types::SmugglingLevel::Aggressive => (2_500, 1_800),
    };
    if side == "buy" {
        let (_total_unit, tariff_unit_signed, shipping_unit) =
            partner_import_quote(world, &host_pid, &partner_pid, res);
        let base_total = mul_milli(qty, p_partner);
        let ship_total = mul_milli(qty, shipping_unit);
        let partner_leg = (base_total + ship_total).max(Milli(1));
        let raw_tariff_total = mul_milli(qty, tariff_unit_signed);
        let tariff_total = if raw_tariff_total.raw() > 0 {
            raw_tariff_total.mul_bp_floor(smug_keep_bp)
        } else {
            raw_tariff_total
        };

        let mut postings = Vec::new();
        let mut net_tariff_polity = Milli::ZERO;
        if tariff_total.raw() < 0 {
            let sub_want = Milli(-tariff_total.raw());
            let sub_actual = sub_want.min(world.ledger.balance(&polity_acc));
            if sub_actual.raw() > 0 {
                postings.push(Posting {
                    from: polity_acc.clone(),
                    to: corp_acc.clone(),
                    amount: sub_actual,
                    reason: format!("进口补贴 {} x{}", resource_zh(res), fmt_milli(qty)),
                    external_kind: None,
                });
                net_tariff_polity = -sub_actual;
            }
            postings.push(Posting {
                from: corp_acc.clone(),
                to: partner_pool_acc.clone(),
                amount: partner_leg - ship_total,
                reason: format!("从「{partner_name}」星际进口 {} x{}", resource_zh(res), fmt_milli(qty)),
                external_kind: None,
            });
        } else {
            postings.push(Posting {
                from: corp_acc.clone(),
                to: partner_pool_acc.clone(),
                amount: partner_leg - ship_total,
                reason: format!("从「{partner_name}」星际进口 {} x{}", resource_zh(res), fmt_milli(qty)),
                external_kind: None,
            });
            if tariff_total.raw() > 0 {
                postings.push(Posting {
                    from: corp_acc.clone(),
                    to: polity_acc.clone(),
                    amount: tariff_total,
                    reason: format!("星际进口关税 {} x{}", resource_zh(res), fmt_milli(qty)),
                    external_kind: None,
                });
                net_tariff_polity = tariff_total;
            }
        }
        postings.push(Posting {from: corp_acc.clone(), to: super::haulers::account(&host_pid),
            amount: ship_total, reason: format!("进口运费 {res}"), external_kind: None});
        world.ledger.commit_batch(postings)?;
        world.assets.remove_stock(&seller, &port, &item, None, qty)?;
        let net_corp_cost = (partner_leg + net_tariff_polity).max(Milli::ZERO);
        world
            .assets
            .add_costed_stock(corp_owner, hq_loc, item, None, qty, net_corp_cost)?;
        if let Some(p_book) = world.markets.domestic.get_mut(&partner_pid) {
            *p_book
                .monthly_demand
                .entry(res.to_string())
                .or_insert(Milli::ZERO) += qty;
        }
        *world
            .markets
            .international
            .monthly_demand
            .entry(res.to_string())
            .or_insert(Milli::ZERO) += qty;
        if let Some(corp) = world.corps.get_mut(corp_id) {
            corp.monthly_cogs_acc += net_corp_cost;
            corp.tutorial.workshop_or_trade_done = true;
            if raw_tariff_total.raw() > 0 && smug_heat_add > 0 {
                corp.smuggling_heat_bp = (corp.smuggling_heat_bp + smug_heat_add).min(10_000);
            }
        }
        if let Some(polity) = world.polities.get_mut(&host_pid) {
            polity.current_month_tariff_acc += net_tariff_polity;
            polity.last_monthly_tariff_revenue = polity.current_month_tariff_acc;
            if net_tariff_polity.raw() < 0 {
                polity.last_monthly_expense += Milli(-net_tariff_polity.raw());
            }
        }
        super::mobilization::reserve(world,&host_pid,qty,hops as u64*8);
        Ok(format!(
            "从「{partner_name}」星际进口「{}」{} 单位：货款+运费 {}，关税/补贴 {}，净支出 {}",
            resource_zh(res),
            fmt_milli(qty),
            fmt_milli(partner_leg),
            fmt_milli(net_tariff_polity),
            fmt_milli(net_corp_cost)
        ))
    } else {
        // Export to Open-Market Partner Civilization
        let have = world.assets.total_owner_stock(&corp_owner, res);
        if have.raw() < qty.raw() {
            return Err(CoreError::InvalidAction(format!(
                "公司库存不足：{} 仅有 {}，欲出口 {}",
                resource_zh(res),
                fmt_milli(have),
                fmt_milli(qty)
            )));
        }
        let (_net_unit, tariff_unit_signed, shipping_unit) =
            partner_export_quote(world, &host_pid, &partner_pid, res);
        let gross_partner = mul_milli(qty, p_partner);
        let ship_total = mul_milli(qty, shipping_unit);
        if gross_partner <= ship_total || import_gap(world,&partner_pid,res) < qty {
            return Err(CoreError::InvalidAction("买方缺口不足或货值不抵运费".into()));
        }
        let partner_proceeds = gross_partner - ship_total;
        let raw_tariff_total = mul_milli(qty, tariff_unit_signed);
        let tariff_total = if raw_tariff_total.raw() > 0 {
            raw_tariff_total.mul_bp_floor(smug_keep_bp)
        } else {
            raw_tariff_total
        };

        if partner_proceeds + ship_total > world.ledger.balance(&partner_pool_acc) {
            return Err(CoreError::InvalidAction("进口商无法支付货款及运费".into()));
        }
        let mut postings = vec![
            Posting { from: partner_pool_acc.clone(), to: corp_acc.clone(),
                amount: partner_proceeds, reason: format!("向「{partner_name}」出口 {res}"), external_kind: None },
            Posting { from: partner_pool_acc, to: super::haulers::account(&host_pid),
                amount: ship_total, reason: format!("出口运费 {res}"), external_kind: None },
        ];
        let mut net_tariff_polity = Milli::ZERO;
        if tariff_total.raw() > 0 {
            let tax = tariff_total.min(partner_proceeds);
            if tax.raw() > 0 {
                postings.push(Posting {
                    from: corp_acc.clone(),
                    to: polity_acc.clone(),
                    amount: tax,
                    reason: format!("星际出口关税 {} x{}", resource_zh(res), fmt_milli(qty)),
                    external_kind: None,
                });
                net_tariff_polity = tax;
            }
        } else if tariff_total.raw() < 0 {
            let rebate_want = Milli(-tariff_total.raw());
            let rebate_actual = rebate_want.min(world.ledger.balance(&polity_acc));
            if rebate_actual.raw() > 0 {
                postings.push(Posting {
                    from: polity_acc.clone(),
                    to: corp_acc.clone(),
                    amount: rebate_actual,
                    reason: format!("星际出口退税补贴 {} x{}", resource_zh(res), fmt_milli(qty)),
                    external_kind: None,
                });
                net_tariff_polity = -rebate_actual;
            }
        }
        world.ledger.commit_batch(postings)?;
        world
            .assets
            .consume_any_location(&corp_owner, &hq_loc, &item, qty)?;
        world.assets.add_stock(seller, port, item, None, qty)?;
        if let Some(p_book) = world.markets.domestic.get_mut(&partner_pid) {
            *p_book
                .monthly_supply
                .entry(res.to_string())
                .or_insert(Milli::ZERO) += qty;
        }
        *world
            .markets
            .international
            .monthly_supply
            .entry(res.to_string())
            .or_insert(Milli::ZERO) += qty;
        let net_corp_rev = (partner_proceeds - net_tariff_polity).max(Milli::ZERO);
        if let Some(corp) = world.corps.get_mut(corp_id) {
            corp.monthly_revenue_acc += net_corp_rev;
            corp.tutorial.workshop_or_trade_done = true;
            if raw_tariff_total.raw() > 0 && smug_heat_add > 0 {
                corp.smuggling_heat_bp = (corp.smuggling_heat_bp + smug_heat_add).min(10_000);
            }
        }
        if let Some(polity) = world.polities.get_mut(&host_pid) {
            polity.current_month_tariff_acc += net_tariff_polity;
            polity.last_monthly_tariff_revenue = polity.current_month_tariff_acc;
            if net_tariff_polity.raw() < 0 {
                polity.last_monthly_expense += Milli(-net_tariff_polity.raw());
            }
        }
        super::mobilization::reserve(world,&host_pid,qty,hops as u64*8);
        Ok(format!(
            "向「{partner_name}」星际出口「{}」{} 单位：毛外汇 {}，关税/退税 {}，净入账 {}",
            resource_zh(res),
            fmt_milli(qty),
            fmt_milli(partner_proceeds),
            fmt_milli(net_tariff_polity),
            fmt_milli(net_corp_rev)
        ))
    }
}

#[derive(Debug, Clone)]
struct DepositRoutingPlan {
    deposit_id: String,
    resource_id: String,
    q: Milli,
    q_store: Milli,
    q_dom: Milli,
    q_intl: Milli,
}

#[derive(Debug, Clone)]
struct PlanetRoutingPlan {
    planet_id: String,
    polity_id: String,
    cap_sys_id: String,
    depot_system_id: String,
    deposits: Vec<DepositRoutingPlan>,
}

/// Monthly settlement of state-operated planetary deposits and 3-way routing
/// (Depot storage, Domestic market sale, International TradeGate export).
///
/// Parallelism: per-planet extraction & 3-way routing ratios are computed in parallel across
/// CPU cores via `rayon::par_iter()` over an immutable snapshot of `world`, then all mutations
/// (`remaining_reserve`, `AssetRegistry`, `DualMarketState`, `Ledger`) are committed strictly
/// in deterministic sorted `(PlanetId, DepositId)` order to preserve bit-exact determinism & I1-I4.
pub fn settle_planetary_routing_and_production(
    world: &mut WorldV2,
) -> Result<Vec<String>, CoreError> {
    let planet_ids: Vec<String> = world.galaxy.planets.keys().cloned().collect();

    // Phase 1 (Adaptive Parallel Map, read-only): sequential for small planet sets to avoid
    // Rayon barrier overhead; parallel across cores when planet count >= 96.
    const PAR_PLANET_THRESHOLD: usize = 96;
    let plan_planet = |planet_id: &String| {
            let planet = world.galaxy.planets.get(planet_id)?;
            if planet.stage != ColonizationStage::Operational {
                return None;
            }
            let pid = planet.owner_polity.as_ref()?;
            let polity = world.polities.get(pid)?;
            let cap_sys_id = polity.capital_system_id.clone();

            // Skip enemy-occupied or actively revolting planets for state extraction.
            let (occupied, blockaded) = world
                .galaxy
                .systems
                .get(&planet.system_id)
                .map(|s| (s.occupied_by.is_some(), s.blockaded_days > 0))
                .unwrap_or((false, false));
            if occupied {
                return None;
            }
            let in_revolt = world
                .governance
                .planets
                .get(planet_id)
                .map(|g| matches!(g.governance, PlanetGovernance::Revolt { .. }))
                .unwrap_or(false);
            if in_revolt {
                return None;
            }

            let mut routing = polity
                .fiscal
                .planet_routing
                .get(planet_id)
                .cloned()
                .unwrap_or_else(|| PlanetaryResourceRouting {
                    depot_system_id: cap_sys_id.clone(),
                    ..PlanetaryResourceRouting::default()
                });
            let depot_valid = !routing.depot_system_id.is_empty()
                && world
                    .galaxy
                    .systems
                    .get(&routing.depot_system_id)
                    .map(|s| {
                        s.owner_polity.as_deref() == Some(pid.as_str()) && s.occupied_by.is_none()
                    })
                    .unwrap_or(false);
            if !depot_valid {
                routing.depot_system_id = cap_sys_id.clone();
            }

            let mut eff_store_bp = routing.store_depot_bp as i64;
            let eff_dom_bp = routing.sell_domestic_bp as i64;
            let mut eff_intl_bp = routing.export_intl_bp as i64;
            if blockaded {
                // Blockaded planet cannot ship through the international Trade Gate; divert to depot.
                eff_store_bp += eff_intl_bp;
                eff_intl_bp = 0;
            }

            let stability_bp = planet.stability_bp.clamp(1_000, 10_000) as i128;
            let infra_score_bp = planet.infra_score_bp.clamp(5_000, 25_000) as i128;
            let blockade_bp: i128 = if blockaded { 5_000 } else { 10_000 };

            let mut dep_ids = planet.deposits.clone();
            dep_ids.sort();
            let mut dep_plans = Vec::with_capacity(dep_ids.len());
            for dep_id in dep_ids {
                let Some(dep) = world.galaxy.deposits.get(&dep_id) else {
                    continue;
                };
                if dep.concession_id.is_some() || dep.remaining_reserve.raw() <= 0 {
                    continue;
                }
                // Q = min(remaining_reserve, base_capacity * infra_level * 7800/10000 * infra_score/10000 * stability/10000 * blockade/10000)
                let state_cap_raw = ((dep.base_capacity.raw() as i128)
                    * (dep.infra_level.max(1) as i128)
                    * 7_800i128
                    * infra_score_bp)
                    / (10_000i128 * 10_000i128);
                let eff_cap_raw =
                    (state_cap_raw.max(0) * stability_bp * blockade_bp) / (10_000i128 * 10_000i128);
                let q_raw = (dep.remaining_reserve.raw() as i128).min(eff_cap_raw);
                let q = Milli(q_raw.clamp(0, dep.remaining_reserve.raw() as i128) as i64);
                if q.raw() <= 0 {
                    continue;
                }
                let q_store = q.mul_bp_floor(eff_store_bp);
                let mut q_dom = q.mul_bp_floor(eff_dom_bp);
                let mut q_intl = if eff_intl_bp > 0 {
                    (q - q_store - q_dom).max(Milli::ZERO)
                } else {
                    Milli::ZERO
                };
                // Honor diplomatic open-market gate & per-commodity export embargo:
                // if no open-market partner exists or commodity is embargoed, keep 100% inside Domestic Market!
                let exp_embargo = polity
                    .fiscal
                    .tariffs
                    .get(&dep.resource_id)
                    .map(|t| t.export_embargo)
                    .unwrap_or(false);
                let has_open_intl = !open_market_partners(world, &pid).is_empty();
                if (!has_open_intl || exp_embargo) && q_intl.raw() > 0 {
                    q_dom += q_intl;
                    q_intl = Milli::ZERO;
                }
                let q_store_final = q - q_dom - q_intl;
                dep_plans.push(DepositRoutingPlan {
                    deposit_id: dep_id,
                    resource_id: dep.resource_id.clone(),
                    q,
                    q_store: q_store_final,
                    q_dom,
                    q_intl,
                });
            }

            Some(PlanetRoutingPlan {
                planet_id: planet.id.clone(),
                polity_id: pid.clone(),
                cap_sys_id,
                depot_system_id: routing.depot_system_id,
                deposits: dep_plans,
            })
    };
    let mut plans: Vec<PlanetRoutingPlan> = if planet_ids.len() >= PAR_PLANET_THRESHOLD {
        planet_ids.par_iter().filter_map(plan_planet).collect()
    } else {
        planet_ids.iter().filter_map(plan_planet).collect()
    };

    // Enforce deterministic sorted PlanetId order explicitly before sequential commit.
    plans.sort_by(|a, b| a.planet_id.cmp(&b.planet_id));

    // Phase 2 (Deterministic Sequential Commit): apply reserve deductions, AssetRegistry & Ledger transfers.
    let logs = Vec::new();
    for plan in plans {
        for mut dp in plan.deposits {
            let id=&plan.polity_id;
            let source=&world.galaxy.planets[&plan.planet_id].system_id.clone();
            let domestic=super::corporate_market::system_hop_distance(world,id,source,&plan.cap_sys_id);
            let depot=super::corporate_market::system_hop_distance(world,id,source,&plan.depot_system_id);
            // Match exports to a funded partner before extracting or reserving cargo.
            let buyer = open_market_partners(world, id).into_iter().filter_map(|p| {
                let hops = trade_hops(world, id, &p)?;
                let price = domestic_price(world, &p, &dp.resource_id);
                let shipping = route_cost(world, id, hops);
                let funds = world.ledger.balance(&AccountId::DomesticCorpPool(p.clone()));
                if price <= shipping {return None;}
                let affordable = Milli(super::corporate_market::mul_div_floor(funds.raw(), 1000, price.raw()))
                    .min(import_gap(world,&p,&dp.resource_id));
                (price > shipping && affordable > Milli::ZERO).then_some((p, hops, price, shipping, affordable))
            }).max_by_key(|(_, _, price, shipping, _)| *price - *shipping);
            let foreign = buyer.as_ref().map(|(_, hops, _, _, affordable)| {
                dp.q_intl = dp.q_intl.min(*affordable);
                *hops
            });
            for (q,route) in [(&mut dp.q_dom,domestic),(&mut dp.q_store,depot),
                (&mut dp.q_intl,domestic.zip(foreign).map(|(a,b)|a+b))] {
                match route {
                    None=> *q=Milli::ZERO,
                    Some(0)=>(),
                    Some(h)=>{*q=(*q).min(super::mobilization::free(world,id));
                        super::mobilization::reserve(world,id,*q,h as u64*8);}
                }
            }
            dp.q=dp.q_dom+dp.q_store+dp.q_intl;
            if let Some(dep) = world.galaxy.deposits.get_mut(&dp.deposit_id) {
                dep.remaining_reserve = (dep.remaining_reserve - dp.q).max(Milli::ZERO);
            }
            let item = ItemKey::resource(&dp.resource_id);

            // 1. Store at strategic Depot
            if dp.q_store.raw() > 0 {
                world.assets.add_stock(
                    OwnerId::Polity(plan.polity_id.clone()),
                    LocationId::Depot(plan.depot_system_id.clone()),
                    item.clone(),
                    None,
                    dp.q_store,
                )?;
            }

            // 2. Sell into Domestic Market (Households -> Polity, clamped to Households balance)
            if dp.q_dom.raw() > 0 {
                world.assets.add_stock(
                    OwnerId::Market(plan.polity_id.clone()),
                    LocationId::System(plan.cap_sys_id.clone()),
                    item,
                    None,
                    dp.q_dom,
                )?;
                let p_dom = domestic_price(world, &plan.polity_id, &dp.resource_id);
                let book = world
                    .markets
                    .domestic
                    .entry(plan.polity_id.clone())
                    .or_insert_with(make_market_book);
                *book
                    .monthly_supply
                    .entry(dp.resource_id.clone())
                    .or_insert(Milli::ZERO) += dp.q_dom;

                let val_dom = mul_milli(dp.q_dom, p_dom);
                let hh_acc = AccountId::Households(plan.polity_id.clone());
                let pay = val_dom.min(world.ledger.balance(&hh_acc));
                if pay.raw() > 0 {
                    world.ledger.transfer(
                        hh_acc,
                        AccountId::Polity(plan.polity_id.clone()),
                        pay,
                        format!("官营矿产国内销售 {}", dp.resource_id),
                        None,
                    )?;
                }
            }

            if let Some((partner, _, price, shipping, _)) = buyer.filter(|_| dp.q_intl > Milli::ZERO) {
                let gross = mul_milli(dp.q_intl, price);
                let freight = mul_milli(dp.q_intl, shipping);
                let payer = AccountId::DomesticCorpPool(partner.clone());
                world.ledger.commit_batch(vec![
                    Posting {from: payer.clone(), to: AccountId::Polity(id.clone()),
                        amount: gross - freight, reason: format!("官营出口 {}",dp.resource_id), external_kind: None},
                    Posting {from: payer, to: super::haulers::account(id),
                        amount: freight, reason: format!("官营出口运费 {}",dp.resource_id), external_kind: None},
                ])?;
                world.assets.add_stock(OwnerId::Market(partner.clone()),
                    LocationId::System(world.polities[&partner].capital_system_id.clone()),
                    ItemKey::resource(&dp.resource_id), None, dp.q_intl)?;
                *world.markets.international.monthly_supply.entry(dp.resource_id.clone()).or_default() += dp.q_intl;
            }
        }
    }

    Ok(logs)
}

/// Clear a single `MarketBook` smoothly using supply/demand imbalance, applying Trade Gate
/// floor/ceiling relief valves and outer bounds `[0.65x, 1.85x]` of base prices.
fn clear_market_book(
    book: &mut MarketBook,
    floor_bp: u32,
    ceil_bp: u32,
    interventions: &mut u32,
    market_target_lut: &sc_v2_data::ops::lut::BakedLut1D,
    data: &sc_v2_data::types::CompiledV2Data,
) {
    let keys: Vec<String> = book.base_prices.keys().cloned().collect();
    let depth = Milli::from_int(40).raw() as i128;

    for res in keys {
        let base = book
            .base_prices
            .get(&res)
            .copied()
            .unwrap_or_else(|| default_base_price_with_data(data, &res));
        if base.raw() <= 0 {
            continue;
        }
        let cur = book.prices.get(&res).copied().unwrap_or(base);
        let raw_sup = book
            .monthly_supply
            .get(&res)
            .copied()
            .unwrap_or(Milli::ZERO);
        let raw_dem = book
            .monthly_demand
            .get(&res)
            .copied()
            .unwrap_or(Milli::ZERO);
        let sup = (raw_sup.raw() as i128) + depth;
        let dem = (raw_dem.raw() as i128) + depth;

        // Contract 2 (`BakedFunction`): Market demand/supply target price elasticity curve
        // baked from `scripts/v2/formulas/daily_curves.lua` into `BakedLut1D` (`< 3 ns`).
        let raw_ratio_bp = ((dem * 10_000) / sup.max(1)).clamp(0, 40_000) as i64;
        let ratio_bp = market_target_lut.eval(raw_ratio_bp) as i64;
        let target = base.mul_bp(ratio_bp);
        // Smooth 25% step toward target (75% inertia)
        let mut next = cur.mul_bp(7_500) + target.mul_bp(2_500);

        let floor_price = base.mul_bp(floor_bp as i64);
        let ceil_price = base.mul_bp(ceil_bp as i64);
        if next < floor_price {
            *interventions = interventions.saturating_add(1);
            next = Milli((next.raw() + floor_price.raw()) / 2);
        } else if next > ceil_price {
            *interventions = interventions.saturating_add(1);
            next = Milli((next.raw() + ceil_price.raw()) / 2);
        }

        let hard_min = base.mul_bp(6_500);
        let hard_max = base.mul_bp(18_500);
        next = next.max(hard_min).min(hard_max);

        book.prices.insert(res.clone(), next);
        book.last_monthly_supply.insert(res.clone(), raw_sup);
        book.last_monthly_demand.insert(res.clone(), raw_dem);
        let hist = book.price_history.entry(res.clone()).or_default();
        if hist.is_empty() {
            hist.push(cur);
        }
        hist.push(next);
        if hist.len() > 12 {
            let drop_n = hist.len() - 12;
            hist.drain(0..drop_n);
        }
        book.monthly_supply.insert(res.clone(), Milli::ZERO);
        book.monthly_demand.insert(res, Milli::ZERO);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct CapitalSiegeDecision {
    next_capital_occupied_months: u32,
    fall_threshold_months: u32,
    capital_falls_now: bool,
    allow_unmanned_swarm_relocation: bool,
    relocation_stability_penalty_bp: i32,
    relocation_stability_floor_bp: i32,
}

fn evaluate_capital_siege_policy(
    world: &WorldV2,
    cap_swarm_occ: bool,
    swarm_present: bool,
    cap_devoured: bool,
    cap_occupied_any: bool,
    cur_months: u32,
) -> CapitalSiegeDecision {
    let cfg = &world.data().combat_formulas.starbase_and_siege;
    let ctx = serde_json::json!({
        "cap_swarm_occ": cap_swarm_occ,
        "swarm_present": swarm_present,
        "cap_devoured": cap_devoured,
        "cap_occupied_any": cap_occupied_any,
        "capital_occupied_months": cur_months,
    });
    if let Ok(val) = crate::v2::policy_host::eval_world_lua_policy(
        world,
        "combat/combat_rules.lua",
        "evaluate_starbase_and_siege_policy",
        &ctx,
    ) {
        let fallback_fall = if cap_swarm_occ {
            cfg.swarm_capital_fall_months
        } else {
            cfg.human_capital_fall_months
        };
        let next_months = val
            .get("next_capital_occupied_months")
            .and_then(|v| v.as_u64())
            .unwrap_or(0) as u32;
        let fall_months = val
            .get("fall_threshold_months")
            .and_then(|v| v.as_u64())
            .map(|v| v as u32)
            .unwrap_or(fallback_fall)
            .max(1);
        let falls_now = val
            .get("capital_falls_now")
            .and_then(|v| v.as_bool())
            .unwrap_or(next_months >= fall_months);
        let allow_unmanned = val
            .get("allow_unmanned_swarm_relocation")
            .and_then(|v| v.as_bool())
            .unwrap_or(cap_swarm_occ);
        let stab_pen = val
            .get("relocation_stability_penalty_bp")
            .and_then(|v| v.as_i64())
            .unwrap_or(cfg.relocation_stability_penalty_bp as i64)
            .clamp(0, 10_000) as i32;
        let stab_floor = val
            .get("relocation_stability_floor_bp")
            .and_then(|v| v.as_i64())
            .unwrap_or(cfg.relocation_stability_floor_bp as i64)
            .clamp(0, 10_000) as i32;
        return CapitalSiegeDecision {
            next_capital_occupied_months: next_months,
            fall_threshold_months: fall_months,
            capital_falls_now: falls_now,
            allow_unmanned_swarm_relocation: allow_unmanned,
            relocation_stability_penalty_bp: stab_pen,
            relocation_stability_floor_bp: stab_floor,
        };
    }
    let active_siege = if cap_swarm_occ {
        swarm_present || cap_devoured
    } else {
        cap_occupied_any
    };
    let next_months = if active_siege {
        cur_months.saturating_add(1)
    } else if cap_swarm_occ {
        cur_months.saturating_sub(cfg.swarm_unmanned_occ_decay_months)
    } else {
        0
    };
    let fall_months = if cap_swarm_occ {
        cfg.swarm_capital_fall_months
    } else {
        cfg.human_capital_fall_months
    }
    .max(1);
    CapitalSiegeDecision {
        next_capital_occupied_months: next_months,
        fall_threshold_months: fall_months,
        capital_falls_now: next_months >= fall_months,
        allow_unmanned_swarm_relocation: cap_swarm_occ,
        relocation_stability_penalty_bp: cfg.relocation_stability_penalty_bp.min(10_000) as i32,
        relocation_stability_floor_bp: cfg.relocation_stability_floor_bp.min(10_000) as i32,
    }
}

/// Shared by monthly settlement and the working-capital check before buying inputs.
pub(super) fn fixed_operating_costs(c: &super::types::CorpState, standby: bool) -> (Milli, Milli, Milli) {
    let rd_teams = c.rd_projects.iter().map(|p| p.assigned_teams).sum::<u32>();
    let y_opex: i64 = if c.assembly_yards.is_empty() {
        (c.shipyard_bays.max(1) as i64) * 110
    } else {
        c.assembly_yards
            .values()
            .map(|y| (y.berths as i64) * y.scale.monthly_opex_per_berth())
            .sum()
    };
    let w_opex: i64 = c
        .workshops
        .values()
        .map(|w| {
            let extra = (w.level.saturating_sub(1)) as i64;
            match w.line_mode {
                ProductionLineMode::OemOutsource => 6,
                ProductionLineMode::FlexibleJobShop => 12 + extra * 24,
                ProductionLineMode::DedicatedFlowLine => 16 + extra * 28,
            }
        })
        .sum();
    let plant = Milli::from_int(y_opex + w_opex);
    let plant = if standby { plant.mul_bp(1_000) } else { plant };
    let base_opex = plant + Milli::from_int((rd_teams as i64) * 60 + 35);
    let monthly_fixed_opex = if c.overtime_shift {
        base_opex.mul_bp(14_500)
    } else {
        base_opex
    };

    (plant, base_opex, monthly_fixed_opex)
}

/// Monthly settlement of Imperial Charter changes, R&D subsidies, Vic3 consumption taxes,
/// Domestic & International market clearing, Corporate tax/AMT/profit-share/wages/receivership,
/// War Bond interest service, and shared defeat condition checks.
pub fn settle_monthly_markets_and_charter(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    let mut logs = Vec::new();
    let now_day = world.clock.day;
    let now_month = world.clock.month_index();

    // 1. Apply pending charter tax rate change once 60-day notice matures.
    if let Some((new_bp, eff_day)) = world.charter.pending_tax_bp {
        if now_day >= eff_day {
            world.charter.corp_tax_bp = new_bp;
            world.charter.pending_tax_bp = None;
            logs.push(format!(
                "帝国宪章企业税率公示期满，正式调整为 {}.{}%",
                new_bp / 100,
                (new_bp % 100) / 10
            ));
        }
    }

    // 2. Pay monthly R&D subsidy (Polity -> Corp, clamped to treasury).
    let corp_ids: Vec<String> = world.corps.keys().cloned().collect();
    for cid in &corp_ids {
        let Some(host_pid) = world.corps.get(cid).map(|c| c.host_polity_id.clone()) else {
            continue;
        };
        let subsidy_want = world
            .polities
            .get(&host_pid)
            .map(|p| p.fiscal.rd_monthly_subsidy)
            .unwrap_or(Milli::ZERO);
        if subsidy_want.raw() > 0 {
            let pol_acc = AccountId::Polity(host_pid.clone());
            let pay = subsidy_want.min(world.ledger.balance(&pol_acc));
            if pay.raw() > 0 {
                world.ledger.transfer(
                    pol_acc,
                    AccountId::Corp(cid.clone()),
                    pay,
                    "月度国家科研补贴",
                    None,
                )?;
                if let Some(p) = world.polities.get_mut(&host_pid) {
                    p.last_monthly_expense += pay;
                }
                if host_pid == world.player_polity_id {
                    let pol_name = world
                        .polities
                        .get(&host_pid)
                        .map(|p| p.name.as_str())
                        .unwrap_or(host_pid.as_str());
                    let corp_name = world
                        .corps
                        .get(cid.as_str())
                        .map(|c| c.name.as_str())
                        .unwrap_or(cid.as_str());
                    logs.push(format!(
                        "{pol_name} 向 {corp_name} 拨付月度研发补贴 {}",
                        fmt_milli(pay)
                    ));
                }
            }
        }
    }

    // 3. Domestic population baseline demand, mood refresh & Vic3 targeted consumption taxes.
    let polity_ids: Vec<String> = world.polities.keys().cloned().collect();
    for pid in &polity_ids {
        if crate::v2::wild_factions::is_non_civilized_polity(pid) {
            continue;
        }
        refresh_polity_planet_mood(world, pid);
        let pop_total: i64 = world
            .galaxy
            .planets
            .values()
            .filter(|p| {
                p.owner_polity.as_deref() == Some(pid.as_str())
                    && p.stage == ColonizationStage::Operational
            })
            .map(|p| p.population.max(0))
            .sum();

        if pop_total > 0 {
            // Baseline civilian consumption per BASELINE_COLONY_POP (2000 pop)
            let demand_schedule: &[(&str, i64)] = &[
                ("food", 18),
                ("energy", 15),
                ("consumer_goods", 12),
                ("minerals", 10),
            ];
            let ctax_goods = world
                .polities
                .get(pid)
                .map(|p| p.fiscal.consumption_tax_goods.clone())
                .unwrap_or_default();

            let mut total_ctax = Milli::ZERO;
            for &(res, base_per_p0) in demand_schedule {
                let qty = Milli(((pop_total as i128 * base_per_p0 as i128 * 1_000)
                    / (BASELINE_COLONY_POP as i128)) as i64);
                let price = domestic_price(world, pid, res);
                let book = world
                    .markets
                    .domestic
                    .entry(pid.clone())
                    .or_insert_with(make_market_book);
                *book
                    .monthly_demand
                    .entry(res.to_string())
                    .or_insert(Milli::ZERO) += qty;
                if ctax_goods.contains(res) {
                    let cons_val = mul_milli(qty, price);
                    total_ctax += cons_val.mul_bp_floor(1_000); // 10% consumption tax
                }
            }
            if ctax_goods.contains("luxury_goods") {
                let lux_qty = Milli(((pop_total as i128 * 6_000) / (BASELINE_COLONY_POP as i128)) as i64);
                let lux_price = domestic_price(world, pid, "consumer_goods").mul_bp(15_000);
                let cons_val = mul_milli(lux_qty, lux_price);
                total_ctax += cons_val.mul_bp_floor(1_000);
            }
            if total_ctax.raw() > 0 {
                let hh_acc = AccountId::Households(pid.clone());
                let pay = total_ctax.min(world.ledger.balance(&hh_acc));
                if pay.raw() > 0 {
                    world.ledger.transfer(
                        hh_acc,
                        AccountId::Polity(pid.clone()),
                        pay,
                        "精准消费税(10%)",
                        None,
                    )?;
                    if let Some(p) = world.polities.get_mut(pid) {
                        p.last_monthly_tax_revenue += pay;
                    }
                }
            }
        }
    }

    // 4. Clear Domestic and International market books smoothly with Trade Gate valves.
    let floor_bp = world.rules_cfg.trade_gate_floor_bp;
    let ceil_bp = world.rules_cfg.trade_gate_ceil_bp;
    let mut interventions = world.markets.trade_gate_interventions;

    // Seed balanced external sector activity into international book so thin months stay stable.
    let intl_keys: Vec<String> = world.markets.international.base_prices.keys().cloned().collect();
    for res in intl_keys {
        *world
            .markets
            .international
            .monthly_supply
            .entry(res.clone())
            .or_insert(Milli::ZERO) += Milli::from_int(80);
        *world
            .markets
            .international
            .monthly_demand
            .entry(res)
            .or_insert(Milli::ZERO) += Milli::from_int(80);
    }

    let data_arc = world.data_arc();
    let market_luts = world.luts().market_price_target_1d.clone();
    clear_market_book(
        &mut world.markets.international,
        floor_bp,
        ceil_bp,
        &mut interventions,
        &market_luts,
        &data_arc,
    );
    let dom_keys: Vec<String> = world.markets.domestic.keys().cloned().collect();
    for pid in dom_keys {
        if let Some(book) = world.markets.domestic.get_mut(&pid) {
            clear_market_book(
                book,
                floor_bp,
                ceil_bp,
                &mut interventions,
                &market_luts,
                &data_arc,
            );
        }
    }
    world.markets.trade_gate_interventions = interventions;

    // Record composite international price index in bp (10000 = 1.00x).
    let mut ratio_sum: i128 = 0;
    let mut ratio_cnt: i128 = 0;
    for (res, &base) in &world.markets.international.base_prices {
        if base.raw() > 0 {
            let cur = world
                .markets
                .international
                .prices
                .get(res)
                .copied()
                .unwrap_or(base);
            ratio_sum += (cur.raw() as i128 * 10_000) / (base.raw() as i128);
            ratio_cnt += 1;
        }
    }
    let idx_bp = if ratio_cnt > 0 {
        (ratio_sum / ratio_cnt).clamp(1_000, 50_000) as u32
    } else {
        10_000
    };
    world.markets.price_history_index_bp.push(idx_bp);
    if world.markets.price_history_index_bp.len() > 120 {
        let drop = world.markets.price_history_index_bp.len() - 120;
        world.markets.price_history_index_bp.drain(0..drop);
    }

    // 5. Settle Corporate Monthly Filings (Wages, 24m Capex Depreciation, 30% R&D Cap, AMT, Profit Share + C_safe).
    let rd_cap_bp = world.rules_cfg.rd_deduction_cap_bp as i64;
    let amt_bp = world.rules_cfg.amt_state_rev_bp as i64;
    let charter_tax_bp = world.charter.corp_tax_bp as i64;
    let profit_share_bp = world.charter.profit_share_bp as i64;

    for cid in &corp_ids {
        let (
            host_pid,
            revenue,
            state_rev,
            cogs,
            rd_cur,
            prev_wages_payable,
            overtime,
        ) = {
            let Some(c) = world.corps.get(cid) else {
                continue;
            };
            (
                c.host_polity_id.clone(),
                c.monthly_revenue_acc,
                c.monthly_state_rev_acc,
                c.monthly_cogs_acc,
                c.monthly_rd_acc,
                c.wages_payable,
                c.overtime_shift,
            )
        };

        let corp_acc = AccountId::Corp(cid.clone());
        let hh_acc = AccountId::Households(host_pid.clone());
        let pol_acc = AccountId::Polity(host_pid.clone());

        // A1 / M7: Re-anchored fixed monthly payroll across 3 Scaled Assembly Yards + 7 Mode-Aware Workshops.
        // Day-0 (2S+1M yards = 155, 7xLv1 Flexible = 84, HQ = 35 -> 274/m; switching to OemOutsource cuts opex!).
        // Only a whole quiet month qualifies for standby. HQ and research stay funded.
        // Passive income (patent royalties, Fleet SLA aftermarket service fees, vendor/firm equity dividends,
        // promenade rent) and aftermarket part-SLA pass-through COGS do NOT restart idle assembly drydocks.
        let standby = !overtime
            && world.corps.get(cid).is_some_and(|c| {
                let passive_rev = c.science.royalties_this_month
                    + c.science.maintenance_summary.last_month_sla_revenue
                    + c.science.maintenance_summary.last_month_passive_other_revenue;
                let aftermarket_cogs = c.science.maintenance_summary.last_month_vendor_part_upkeep
                    + c.science.maintenance_summary.last_month_inhouse_service_cost;
                revenue <= passive_rev
                    && cogs <= aftermarket_cogs
                    && !c.assembly_yards.is_empty()
                    && c.factory_jobs.is_empty()
                    && c.shipyard_jobs
                        .iter()
                        .all(|j| !j.materials_due.is_empty() && j.completed_labor == 0)
                    && c.workshop_tasks.iter().all(|t| {
                        c.shipyard_jobs
                            .iter()
                            .any(|j| j.id == t.ship_job_id && !j.materials_due.is_empty() && j.completed_labor == 0)
                    })
            });
        let (plant, base_opex, raw_monthly_fixed_opex) = fixed_operating_costs(&world.corps[cid], standby);
        let in_idle_receivership = world
            .corps
            .get(cid)
            .is_some_and(|c| c.receivership_active)
            && standby;
        // Court-administered receivership furlough: an idle bankrupt yard does not compound
        // infinite unpaid back-wages for decades (caps unpaid arrears at 6x active fixed opex).
        let active_fixed_cap = Milli(
            fixed_operating_costs(&world.corps[cid], false)
                .2
                .raw()
                .saturating_mul(6),
        );
        let monthly_fixed_opex = if in_idle_receivership && prev_wages_payable >= active_fixed_cap {
            Milli::ZERO
        } else {
            raw_monthly_fixed_opex
        };

        // 5a. Wages paid to Households (shortfall accrues to wages_payable, triggers receivership at distress >= 3)
        let total_wages_due = monthly_fixed_opex + prev_wages_payable;
        let cash_before_wages = world.ledger.balance(&corp_acc);
        let wages_paid = total_wages_due.min(cash_before_wages);
        if wages_paid.raw() > 0 {
            world.ledger.transfer(
                corp_acc.clone(),
                hh_acc,
                wages_paid,
                "公司月度薪资与船坞固定运维",
                None,
            )?;
        }
        let wage_shortfall = total_wages_due - wages_paid;
        let payroll = plant.mul_bp_floor(world.rules_cfg.yard_pay_share_bp)
            + (base_opex - plant) + (monthly_fixed_opex - base_opex);
        let book = world.ledger.mobilization.entry(host_pid.clone()).or_default();
        let taxable = payroll + book.unpaid.remove(cid).unwrap_or_default().min(prev_wages_payable);
        if taxable > wages_paid { book.unpaid.insert(cid.clone(), taxable - wages_paid); }
        super::mobilization::withhold(world, &host_pid, taxable.min(wages_paid))?;

        // 5b. Compute 24-month capex depreciation & effective tax rate (respecting tax_bp_at_award for state contracts)
        let mut award_tax_sum: i128 = 0;
        let mut award_tax_cnt: i128 = 0;
        for pc in world.contracts.procurements.values() {
            if pc.seller_is_player_corp && pc.seller_id == *cid {
                award_tax_sum += pc.tax_bp_at_award as i128;
                award_tax_cnt += 1;
            }
        }
        let state_tax_bp = if award_tax_cnt > 0 {
            (award_tax_sum / award_tax_cnt) as i64
        } else {
            charter_tax_bp
        };

        let (dep_this_month, rd_pool) = {
            let c = world.corps.get_mut(cid).unwrap();
            let mut dep = Milli::ZERO;
            let mut next_caps = Vec::with_capacity(c.capex_depreciation.len());
            for (rem, monthly_amt) in c.capex_depreciation.drain(..) {
                if rem > 0 {
                    dep += monthly_amt;
                    if rem > 1 {
                        next_caps.push((rem - 1, monthly_amt));
                    }
                }
            }
            c.capex_depreciation = next_caps;
            let pool = rd_cur + c.rd_carryforward;
            (dep, pool)
        };

        let gross_profit = revenue - cogs - monthly_fixed_opex - dep_this_month;
        let prev_loss = world
            .ledger
            .corp_loss_carryforward
            .get(cid)
            .copied()
            .unwrap_or(Milli::ZERO);
        let (rd_deducted, next_rd_carry, taxable_profit, next_loss_carry) = if gross_profit.raw() > 0 {
            let cap = gross_profit.mul_bp_floor(rd_cap_bp);
            let ded = rd_pool.min(cap);
            let after_rd = (gross_profit - ded).max(Milli::ZERO);
            let nol_used = prev_loss.min(after_rd);
            (
                ded,
                rd_pool - ded,
                (after_rd - nol_used).max(Milli::ZERO),
                prev_loss - nol_used,
            )
        } else {
            (
                Milli::ZERO,
                rd_pool,
                Milli::ZERO,
                prev_loss + Milli(-gross_profit.raw()),
            )
        };
        if next_loss_carry > Milli::ZERO {
            world
                .ledger
                .corp_loss_carryforward
                .insert(cid.clone(), next_loss_carry);
        } else {
            world.ledger.corp_loss_carryforward.remove(cid);
        }
        let _ = rd_deducted;

        // Effective weighted tax rate across state-contract revenue (tax_bp_at_award) and non-state revenue (charter.corp_tax_bp)
        let eff_tax_bp = if revenue.raw() > 0 && state_rev.raw() > 0 {
            let state_share_bp =
                (((state_rev.raw() as i128) * 10_000) / (revenue.raw() as i128)).clamp(0, 10_000)
                    as i64;
            (state_tax_bp * state_share_bp + charter_tax_bp * (10_000 - state_share_bp)) / 10_000
        } else {
            charter_tax_bp
        };

        let income_tax = taxable_profit.mul_bp_floor(eff_tax_bp);
        let amt_floor = state_rev.mul_bp_floor(amt_bp);
        let tax_due = income_tax.max(amt_floor);

        let cash_after_wages = world.ledger.balance(&corp_acc);
        let tax_paid = tax_due.min(cash_after_wages);
        if tax_paid.raw() > 0 {
            world.ledger.transfer(
                corp_acc.clone(),
                pol_acc.clone(),
                tax_paid,
                "公司月度所得税/AMT",
                None,
            )?;
            if let Some(p) = world.polities.get_mut(&host_pid) {
                p.last_player_corp_tax += tax_paid;
                p.last_monthly_tax_revenue += tax_paid;
            }
        }

        // 5c. State profit share with working-capital floor `C_safe`:
        // - Always anchor to FULL active fixed operating cost (never shrink to standby `118.6`!)
        //   plus 2 months of R&D budget so normal lulls between contracts never starve payroll.
        // - Also reserve unearned BOM liability for any prepaid-but-unstarted `Queued` contract lots
        //   so customer prepayments are never prematurely swept out as dividends before buying steel!
        let net_profit = (taxable_profit - tax_due).max(Milli::ZERO);
        let div_this_month = net_profit.mul_bp_floor(profit_share_bp);
        let prev_div_payable = world.corps.get(cid).map(|c| c.dividend_payable).unwrap_or(Milli::ZERO);
        let total_div_due = div_this_month + prev_div_payable;

        let active_fixed = fixed_operating_costs(&world.corps[cid], false).2;
        let sci_budget = world.corps[cid].science.basic_monthly_budget
            + world.corps[cid].science.materials_monthly_budget;
        let frontier_rd_monthly = world
            .contracts
            .patent_ecosystem
            .corp_rd_plans
            .get(cid)
            .map(|p| p.quote().total_monthly_required)
            .unwrap_or(Milli::ZERO)
            .min(Milli::from_int(420));
        let queued_prepaid_bom: Milli = world
            .contracts
            .procurements
            .values()
            .filter(|pc| {
                pc.seller_is_player_corp
                    && pc.seller_id == *cid
                    && pc.status == crate::v2::types::ProcurementStatus::Active
                    && pc.settlement_mode != crate::v2::types::SettlementMode::RollingMilestone
            })
            .fold(Milli::ZERO, |acc, pc| {
                let queued_lots = pc
                    .lots
                    .iter()
                    .filter(|l| {
                        l.status == crate::v2::types::DeliveryLotStatus::Queued
                            && l.advance_released
                            && l.build_job_id.is_none()
                            && l.delivered_ship_id.is_none()
                    })
                    .count() as i64;
                if queued_lots == 0 {
                    return acc;
                }
                let unit_est = pc
                    .blueprint_id
                    .as_ref()
                    .and_then(|bid| world.corps[cid].blueprints.get(bid))
                    .map(|bp| bp.specs.estimated_cost)
                    .unwrap_or_else(|| {
                        pc.lots
                            .first()
                            .map(|l| l.unit_price.mul_bp_floor(7_500))
                            .unwrap_or(Milli::ZERO)
                    });
                acc + Milli(unit_est.raw().saturating_mul(queued_lots))
            });
        let min_keel_bom = world.corps[cid]
            .blueprints
            .values()
            .filter(|bp| bp.specs.valid && bp.specs.estimated_cost > Milli::ZERO)
            .map(|bp| bp.specs.estimated_cost)
            .min()
            .unwrap_or(Milli::ZERO);
        let safety_cfg = &world.data().prm_and_pricing.corp_safety_floor;
        let fixed_cost_months = safety_cfg.fixed_cost_months.max(0);
        let min_rd_reserve = Milli(safety_cfg.min_rd_reserve_milli.max(0));
        let rd_reserve = (Milli(sci_budget.raw().saturating_mul(4))
            + Milli(frontier_rd_monthly.raw().saturating_mul(4)))
        .max(min_rd_reserve);
        let c_safe = Milli(active_fixed.raw().saturating_mul(fixed_cost_months))
            + rd_reserve
            + min_keel_bom
            + queued_prepaid_bom;
        let cash_after_tax = world.ledger.balance(&corp_acc);
        let div_room = (cash_after_tax - c_safe).max(Milli::ZERO);
        let div_paid = total_div_due.min(div_room);
        if div_paid.raw() > 0 {
            world.ledger.transfer(
                corp_acc.clone(),
                pol_acc,
                div_paid,
                "帝国宪章国有利润分成",
                None,
            )?;
            if let Some(p) = world.polities.get_mut(&host_pid) {
                p.last_player_corp_tax += div_paid;
                p.last_monthly_tax_revenue += div_paid;
            }
        }
        let next_div_payable = total_div_due - div_paid;
        super::exchange::distribute(world,cid,gross_profit-rd_cur-tax_due-div_this_month,c_safe+wage_shortfall+next_div_payable)?;
        let cash_closing = world.ledger.balance(&corp_acc);

        let bank_overdue = super::banking::view(
            world,
            &crate::v2::types::Seat::Corp {
                corp_id: cid.clone(),
            },
        )
        .map_or(Milli::ZERO, |v| v.overdue);

        if let Some(c) = world.corps.get_mut(cid) {
            c.rd_carryforward = next_rd_carry;
            c.wages_payable = wage_shortfall;
            c.dividend_payable = next_div_payable;
            c.cumulative_profit += net_profit;
            if wage_shortfall.raw() > 0 {
                c.distress_months += 1;
                if c.distress_months >= 3 && !c.receivership_active {
                    c.receivership_active = true;
                    logs.push(format!(
                        "警告：公司 {} 连续 {} 个月欠薪，触发破产托管重整 (Receivership)！",
                        c.name, c.distress_months
                    ));
                }
            } else {
                c.distress_months = 0;
                // Self-healed solvent recovery: once all back wages & overdue loans are zeroed and
                // cash covers >= 2 months of active fixed opex, cleanly lift receivership!
                if c.receivership_active
                    && bank_overdue == Milli::ZERO
                    && cash_closing >= Milli(active_fixed.raw().saturating_mul(2))
                {
                    c.receivership_active = false;
                    logs.push(format!(
                        "公司 {} 已全额清偿历史欠薪与逾期债务并恢复现金安全垫，自动解除破产托管重整！",
                        c.name
                    ));
                }
            }
            c.filings.push(CorpMonthlyFiling {
                month: now_month,
                revenue,
                cogs,
                wages_and_opex: monthly_fixed_opex,
                rd_expense: rd_cur,
                gross_profit,
                tax_paid,
                profit_share_paid: div_paid,
                dividend_payable: next_div_payable,
                cash_closing,
            });
            if c.filings.len() > 60 {
                let drop = c.filings.len() - 60;
                c.filings.drain(0..drop);
            }
            c.monthly_revenue_acc = Milli::ZERO;
            c.science.royalties_this_month = Milli::ZERO;
            c.science.maintenance_summary.last_month_passive_other_revenue = Milli::ZERO;
            c.monthly_state_rev_acc = Milli::ZERO;
            c.monthly_cogs_acc = Milli::ZERO;
            c.monthly_rd_acc = Milli::ZERO;
        }
    }

    // 5b. Monthly peacetime starbase reconstruction on uncontested, unblockaded, unoccupied civilized systems
    // (10% max HP/month so orbital defenses destroyed in earlier wars/crises actually rebuild during peace!).
    let active_battle_sys: BTreeSet<String> =
        world.battles.iter().map(|b| b.system_id.clone()).collect();
    let mut swarm_present_sys: BTreeSet<String> = BTreeSet::new();
    let mut non_civ_present_sys: BTreeSet<String> = BTreeSet::new();
    for (opid, pol) in &world.polities {
        if !crate::v2::wild_factions::is_non_civilized_polity(opid) {
            continue;
        }
        let is_swarm = opid == crate::v2::void_swarm::VOID_SWARM_POLITY_ID;
        for f in pol.fleets.values() {
            if f.travel_days_left == 0
                && f.ship_ids
                    .iter()
                    .any(|sid| world.assets.ships.get(sid).is_some_and(|s| s.hp_milli > 0))
            {
                non_civ_present_sys.insert(f.system_id.clone());
                if is_swarm {
                    swarm_present_sys.insert(f.system_id.clone());
                }
            }
        }
    }
    let siege_cfg = world.data().combat_formulas.starbase_and_siege.clone();
    let peacetime_repair_pct = siege_cfg.peacetime_starbase_monthly_repair_pct.clamp(0, 100);
    let peacetime_min_repair_hp = siege_cfg.peacetime_starbase_min_repair_hp.max(0);
    let purge_restore_pct = siege_cfg.swarm_purge_starbase_restore_pct.clamp(0, 100);
    let purge_restore_min_hp = siege_cfg.swarm_purge_starbase_min_hp.max(0);
    for sys in world.galaxy.systems.values_mut() {
        let owned_by_civ = sys
            .owner_polity
            .as_deref()
            .is_some_and(|o| !crate::v2::wild_factions::is_non_civilized_polity(o));
        if owned_by_civ
            && sys.occupied_by.is_none()
            && sys.orbital_control_by.is_none()
            && sys.blockaded_days == 0
            && sys.starbase_hp < sys.starbase_max_hp
            && !active_battle_sys.contains(&sys.id)
            && !non_civ_present_sys.contains(&sys.id)
        {
            let repair = (sys
                .starbase_max_hp
                .saturating_mul(peacetime_repair_pct)
                / 100)
                .max(peacetime_min_repair_hp);
            sys.starbase_hp = sys.starbase_hp.saturating_add(repair).min(sys.starbase_max_hp);
        }
    }

    // 6. Service household-held debt before new subscriptions.
    for pid in &polity_ids {
        if crate::v2::wild_factions::is_non_civilized_polity(pid) {
            continue;
        }
        let Some((already_defeated, cap_sys_id, cap_pl_id, bonds_before, cur_cap_occ_months)) =
            world.polities.get(pid).map(|p| {
                (
                    p.defeated,
                    p.capital_system_id.clone(),
                    p.capital_planet_id.clone(),
                    p.war_bonds_issued,
                    p.capital_occupied_months,
                )
            })
        else {
            continue;
        };
        if already_defeated {
            continue;
        }
        let pol_acc = AccountId::Polity(pid.clone());
        let bond_default = super::mobilization::close_month(world, pid)?;
        let unpaid_interest = super::mobilization::has_unpaid_interest(world, pid);

        let cap_occ_by = world
            .galaxy
            .systems
            .get(&cap_sys_id)
            .and_then(|s| s.occupied_by.clone());
        let cap_swarm_occ =
            cap_occ_by.as_deref() == Some(crate::v2::void_swarm::VOID_SWARM_POLITY_ID);
        let cap_planet_devoured = world
            .galaxy
            .planets
            .get(&cap_pl_id)
            .is_some_and(|pl| pl.population <= 0);
        let swarm_present = swarm_present_sys.contains(&cap_sys_id);
        let cap_occupied_any = cap_occ_by.is_some();
        let siege_decision = if cap_occupied_any || cur_cap_occ_months > 0 {
            evaluate_capital_siege_policy(
                world,
                cap_swarm_occ,
                swarm_present,
                cap_planet_devoured,
                cap_occupied_any,
                cur_cap_occ_months,
            )
        } else {
            CapitalSiegeDecision {
                next_capital_occupied_months: 0,
                fall_threshold_months: siege_cfg.human_capital_fall_months.max(1),
                capital_falls_now: false,
                allow_unmanned_swarm_relocation: false,
                relocation_stability_penalty_bp: siege_cfg
                    .relocation_stability_penalty_bp
                    .min(10_000) as i32,
                relocation_stability_floor_bp: siege_cfg.relocation_stability_floor_bp.min(10_000)
                    as i32,
            }
        };
        let occ_fall_months = siege_decision.fall_threshold_months;
        let treas_after = world.ledger.balance(&pol_acc);

        let mut defeat_msg: Option<String> = None;
        let mut relocated_cap: Option<(String, String, String, String)> = None;
        let mut restructure_debt_polity: Option<String> = None;
        if let Some(p) = world.polities.get_mut(pid) {
            if p.defeated {
                continue;
            }
            p.capital_occupied_months = siege_decision.next_capital_occupied_months;

            let at_bond_cap = p.war_bonds_issued.raw() >= p.war_bond_cap.raw();
            let orderly_amortizing = !unpaid_interest
                && p.war_bonds_issued < bonds_before
                && p.last_monthly_tax_revenue.raw() > p.last_monthly_expense.raw();
            if treas_after.raw() == 0
                && at_bond_cap
                && !orderly_amortizing
                && (bond_default || p.last_monthly_expense.raw() > p.last_monthly_tax_revenue.raw())
            {
                p.insolvent_months += 1;
            } else if treas_after.raw() > 0 || !at_bond_cap || orderly_amortizing {
                p.insolvent_months = 0;
            }

            if siege_decision.capital_falls_now {
                // Emergency wartime capital relocation: a multi-system empire with surviving unoccupied
                // operational worlds relocates its court instead of instantaneously vanishing!
                let fallback_planet = world
                    .galaxy
                    .planets
                    .values()
                    .filter(|pl| {
                        pl.owner_polity.as_deref() == Some(pid.as_str())
                            && pl.stage == ColonizationStage::Operational
                            && pl.population > 0
                            && pl.system_id != cap_sys_id
                            && world.galaxy.systems.get(&pl.system_id).is_some_and(|s| {
                                if siege_decision.allow_unmanned_swarm_relocation {
                                    (s.occupied_by.is_none()
                                        || s.occupied_by.as_deref()
                                            == Some(crate::v2::void_swarm::VOID_SWARM_POLITY_ID))
                                        && !swarm_present_sys.contains(&s.id)
                                        && !active_battle_sys.contains(&s.id)
                                } else {
                                    s.occupied_by.is_none()
                                }
                            })
                            && world
                                .governance
                                .ground_warfare
                                .planet_forces
                                .get(&pl.id)
                                .and_then(|pf| pf.surface_controller.as_ref())
                                .is_none()
                    })
                    .max_by(|a, b| a.population.cmp(&b.population).then_with(|| b.id.cmp(&a.id)))
                    .map(|pl| (pl.system_id.clone(), pl.id.clone(), pl.name.clone()));
                if let Some((new_sys, new_pl, new_pl_name)) = fallback_planet {
                    let pname = p.name.clone();
                    p.capital_system_id = new_sys.clone();
                    p.capital_planet_id = new_pl.clone();
                    p.capital_occupied_months = 0;
                    relocated_cap = Some((pname, new_sys, new_pl, new_pl_name));
                } else {
                    p.defeated = true;
                    defeat_msg = Some(format!(
                        "政权 {} 首都沦陷满 {} 个月，国家覆灭",
                        p.name, occ_fall_months
                    ));
                }
            } else if p.insolvent_months >= 6 {
                let is_human_player = pid == &world.player_polity_id
                    && matches!(p.controller, ControllerKind::Human { .. });
                let has_operational_world = world.galaxy.planets.values().any(|pl| {
                    pl.owner_polity.as_deref() == Some(pid.as_str())
                        && pl.stage == ColonizationStage::Operational
                });
                if is_human_player || !has_operational_world {
                    p.defeated = true;
                    defeat_msg = Some(format!(
                        "政权 {} 触发主权债务破产（国库枯竭且战债触顶满 6 个月）",
                        p.name
                    ));
                } else {
                    // AI sovereigns with living operational worlds restructure domestic war bonds
                    // (stability shock + internal IOU haircut) instead of dissolving into thin air.
                    p.insolvent_months = 0;
                    restructure_debt_polity = Some(p.name.clone());
                }
            }
        }
        if let Some(pname) = restructure_debt_polity {
            let haircut = super::mobilization::restructure_overdue_domestic_bonds(world, pid);
            for pl in world.galaxy.planets.values_mut() {
                if pl.owner_polity.as_deref() == Some(pid.as_str())
                    && pl.stage == ColonizationStage::Operational
                {
                    pl.stability_bp = pl.stability_bp.saturating_sub(1_200).max(2_000);
                }
            }
            logs.push(format!(
                "【主权债重整】政权 {pname} 实施国内战债违约重整（核减逾期国内债权 {}），全境稳定度受损并恢复财政运转",
                fmt_milli(haircut)
            ));
        }
        if let Some((pname, new_sys, new_pl, new_pl_name)) = relocated_cap {
            if !swarm_present_sys.contains(&new_sys) {
                if let Some(s) = world.galaxy.systems.get_mut(&new_sys) {
                    if s.occupied_by.as_deref() == Some(crate::v2::void_swarm::VOID_SWARM_POLITY_ID)
                    {
                        s.occupied_by = None;
                        s.orbital_control_by = None;
                        s.starbase_hp = s.starbase_hp.max(
                            (s.starbase_max_hp.saturating_mul(purge_restore_pct) / 100)
                                .max(purge_restore_min_hp),
                        );
                    }
                }
                world.governance.void_swarm.hive_system_ids.remove(&new_sys);
            }
            if let Some(pl) = world.galaxy.planets.get_mut(&new_pl) {
                pl.stability_bp = pl
                    .stability_bp
                    .saturating_sub(siege_decision.relocation_stability_penalty_bp)
                    .max(siege_decision.relocation_stability_floor_bp);
            }
            logs.push(format!(
                "【战时紧急迁都】政权 {pname} 原首都星系沦陷满 {occ_fall_months} 个月，残余星庭迁都至 {new_pl_name}({new_sys}) 继续抵抗！"
            ));
        }

        if let Some(msg) = defeat_msg {
            logs.push(msg.clone());
            // Clear active human wars against the fallen polity and pick a living civilized successor
            // (actual civilized conqueror if capital was occupied by one, otherwise the smallest living
            // civilized polity to preserve multi-polar balance and eliminate 400-year zombie dead zones).
            let civilized_conqueror = world
                .galaxy
                .systems
                .get(&cap_sys_id)
                .and_then(|s| s.occupied_by.clone())
                .filter(|occ| {
                    occ != pid
                        && !crate::v2::wild_factions::is_non_civilized_polity(occ)
                        && world.polities.get(occ).is_some_and(|op| !op.defeated)
                });
            let conqueror_opt = civilized_conqueror.clone().or_else(|| {
                    world
                        .polities
                        .values()
                        .filter(|op| {
                            op.id != *pid
                                && !crate::v2::wild_factions::is_non_civilized_polity(&op.id)
                                && !op.defeated
                        })
                        .min_by(|a, b| {
                            let ca = world
                                .galaxy
                                .systems
                                .values()
                                .filter(|s| s.owner_polity.as_deref() == Some(a.id.as_str()))
                                .count();
                            let cb = world
                                .galaxy
                                .systems
                                .values()
                                .filter(|s| s.owner_polity.as_deref() == Some(b.id.as_str()))
                                .count();
                            ca.cmp(&cb).then_with(|| a.id.cmp(&b.id))
                        })
                        .map(|op| op.id.clone())
                });
            for (oid, op) in world.polities.iter_mut() {
                if oid == pid {
                    op.diplomacy
                        .retain(|k, _| k == crate::v2::void_swarm::VOID_SWARM_POLITY_ID);
                } else if !crate::v2::wild_factions::is_non_civilized_polity(oid)
                    && matches!(op.diplomacy.get(pid), Some(DiplomaticState::War { .. }))
                {
                    op.diplomacy.insert(pid.clone(), DiplomaticState::Peace);
                }
            }
            if let Some(ref new_host) = conqueror_opt {
                for corp in world.corps.values_mut() {
                    if &corp.host_polity_id == pid {
                        corp.host_polity_id = new_host.clone();
                    }
                }
                // Transfer remaining territory, pop_pools, houses, governors, surviving ships/fleets
                // and treasury balance with strict 0 mCr & 0 persons conservation so fallen empires
                // never leave permanent dead-zone zombie systems across 400-year multi-crisis arcs!
                let succ_cap_sys = world
                    .polities
                    .get(new_host)
                    .map(|p| p.capital_system_id.clone())
                    .unwrap_or_default();
                for sys in world.galaxy.systems.values_mut() {
                    if sys.owner_polity.as_deref() == Some(pid.as_str()) {
                        sys.owner_polity = Some(new_host.clone());
                    }
                    if sys.occupied_by.as_deref() == Some(pid.as_str()) {
                        sys.occupied_by = None;
                    }
                }
                let mut moved_planets = Vec::new();
                for pl in world.galaxy.planets.values_mut() {
                    if pl.owner_polity.as_deref() == Some(pid.as_str()) {
                        pl.owner_polity = Some(new_host.clone());
                        moved_planets.push(pl.id.clone());
                    }
                }
                for house in world.governance.houses.values_mut() {
                    if &house.polity_id == pid {
                        house.polity_id = new_host.clone();
                    }
                }
                for gov in world.governance.governors.values_mut() {
                    if &gov.polity_id == pid {
                        gov.polity_id = new_host.clone();
                    }
                }
                let moved_sids: Vec<String> = world
                    .assets
                    .ships
                    .values()
                    .filter(|s| s.owner == OwnerId::Polity(pid.clone()))
                    .map(|s| s.id.clone())
                    .collect();
                for sid in moved_sids {
                    let _ = world
                        .assets
                        .transfer_ship_owner(&sid, OwnerId::Polity(new_host.clone()));
                }
                let (moved_pools, moved_fleets) = if let Some(fallen) = world.polities.get_mut(pid) {
                    (
                        std::mem::take(&mut fallen.pop_pools),
                        std::mem::take(&mut fallen.fleets),
                    )
                } else {
                    (BTreeMap::new(), BTreeMap::new())
                };
                if let Some(succ) = world.polities.get_mut(new_host) {
                    for (pl_id, pool) in moved_pools {
                        crate::v2::ship_cohorts::merge_planet_pop_pool(
                            &mut succ.pop_pools,
                            pl_id,
                            pool,
                        );
                    }
                    for pl_id in moved_planets {
                        succ.fiscal.planet_routing.entry(pl_id).or_insert_with(|| {
                            crate::v2::types::PlanetaryResourceRouting {
                                depot_system_id: succ_cap_sys.clone(),
                                store_depot_bp: 0,
                                sell_domestic_bp: 10_000,
                                export_intl_bp: 0,
                            }
                        });
                    }
                    for (fid, mut flt) in moved_fleets {
                        flt.owner_polity = new_host.clone();
                        flt.route.clear();
                        flt.travel_days_left = 0;
                        succ.fleets.insert(fid, flt);
                    }
                }
                for yard in world.contracts.regional_shipyards.yards.values_mut() {
                    if &yard.polity_id == pid {
                        yard.polity_id = new_host.clone();
                    }
                }
                if let Some(fallen) = world.polities.get_mut(pid) {
                    fallen.war_bonds_issued = Milli::ZERO;
                }
                world.ledger.mobilization.remove(pid);
                // Crisis-defeat refugee savings scatter proportionally by operational planet count across
                // ALL living civilized polities (preventing single-polity M0 hoarding while neighbors starve!);
                // civilized conquest transfers households cleanly to the conqueror.
                let hh_src = AccountId::Households(pid.clone());
                let hh_bal = world.ledger.balance(&hh_src);
                if hh_bal.raw() > 0 {
                    if civilized_conqueror.is_some() {
                        world.ledger.transfer(
                            hh_src,
                            AccountId::Households(new_host.clone()),
                            hh_bal,
                            "覆灭政权居民储蓄并入征服国",
                            None,
                        )?;
                    } else {
                        let mut living_weights: Vec<(String, i64)> = world
                            .polities
                            .values()
                            .filter(|op| {
                                op.id != *pid
                                    && !op.defeated
                                    && !crate::v2::wild_factions::is_non_civilized_polity(&op.id)
                            })
                            .map(|op| {
                                let w = world
                                    .galaxy
                                    .planets
                                    .values()
                                    .filter(|pl| {
                                        pl.owner_polity.as_deref() == Some(op.id.as_str())
                                            && pl.stage == ColonizationStage::Operational
                                    })
                                    .count()
                                    .max(1) as i64;
                                (op.id.clone(), w)
                            })
                            .collect();
                        living_weights.sort_by(|a, b| a.0.cmp(&b.0));
                        let total_w: i64 = living_weights.iter().map(|(_, w)| *w).sum::<i64>().max(1);
                        let mut rem_hh = hh_bal.raw();
                        for (idx, (lp_id, w)) in living_weights.iter().enumerate() {
                            let share = if idx + 1 == living_weights.len() {
                                rem_hh
                            } else {
                                (((hh_bal.raw() as i128) * (*w as i128)) / (total_w as i128)) as i64
                            };
                            let pay = share.min(rem_hh);
                            if pay > 0 {
                                rem_hh -= pay;
                                world.ledger.transfer(
                                    hh_src.clone(),
                                    AccountId::Households(lp_id.clone()),
                                    Milli(pay),
                                    "危机难民储蓄按星域比例疏散并入",
                                    None,
                                )?;
                            }
                        }
                    }
                }
                for (src_acc, dst_acc, reason) in [
                    (
                        AccountId::Polity(pid.clone()),
                        AccountId::Polity(new_host.clone()),
                        "覆灭政权残余国库承继",
                    ),
                    (
                        AccountId::DomesticCorpPool(pid.clone()),
                        AccountId::DomesticCorpPool(new_host.clone()),
                        "覆灭政权实业资本池并入继承国",
                    ),
                    (
                        AccountId::SurveyAgency(pid.clone()),
                        AccountId::SurveyAgency(new_host.clone()),
                        "覆灭政权勘探局账户并入继承国",
                    ),
                    (
                        AccountId::Bank(pid.clone()),
                        AccountId::Bank(new_host.clone()),
                        "覆灭政权国家银行资产并入继承国",
                    ),
                ] {
                    let rem_bal = world.ledger.balance(&src_acc);
                    if rem_bal.raw() > 0 {
                        world
                            .ledger
                            .transfer(src_acc, dst_acc, rem_bal, reason, None)?;
                    }
                }
                super::banking::merge_defeated_bank(world, pid, new_host);
            }

            let human_lord_defeated = pid == &world.player_polity_id
                && world
                    .polities
                    .get(pid)
                    .is_some_and(|p| matches!(p.controller, ControllerKind::Human { .. }));
            let all_civilizations_extinct = !world.polities.values().any(|p| {
                !crate::v2::wild_factions::is_non_civilized_polity(&p.id) && !p.defeated
            });
            if (human_lord_defeated || all_civilizations_extinct) && world.game_over_reason.is_none()
            {
                world.game_over_reason = Some(msg);
            }
        }
    }

    // 7. Zero-zombie-money sweep: route any residual cash that landed in already-defeated polities'
    //    accounts (e.g., late royalties/refunds) cleanly into the most liquidity-constrained living polity
    //    (100% SFC conserved, 0 External drift).
    let dead_pids: Vec<String> = world
        .polities
        .values()
        .filter(|p| p.defeated && !crate::v2::wild_factions::is_non_civilized_polity(&p.id))
        .map(|p| p.id.clone())
        .collect();
    if !dead_pids.is_empty() {
        let poorest_living = world
            .polities
            .values()
            .filter(|p| !p.defeated && !crate::v2::wild_factions::is_non_civilized_polity(&p.id))
            .min_by(|a, b| {
                let la = world.ledger.balance(&AccountId::Households(a.id.clone())).raw()
                    + world.ledger.balance(&AccountId::Polity(a.id.clone())).raw();
                let lb = world.ledger.balance(&AccountId::Households(b.id.clone())).raw()
                    + world.ledger.balance(&AccountId::Polity(b.id.clone())).raw();
                la.cmp(&lb).then_with(|| a.id.cmp(&b.id))
            })
            .map(|p| p.id.clone());
        if let Some(ref succ) = poorest_living {
            for dpid in dead_pids {
                for (src_acc, dst_acc, reason) in [
                    (
                        AccountId::Polity(dpid.clone()),
                        AccountId::Polity(succ.clone()),
                        "亡国残余国库入账清扫",
                    ),
                    (
                        AccountId::Households(dpid.clone()),
                        AccountId::Households(succ.clone()),
                        "亡国残余居民储蓄疏散",
                    ),
                    (
                        AccountId::DomesticCorpPool(dpid.clone()),
                        AccountId::DomesticCorpPool(succ.clone()),
                        "亡国残余实业池并入",
                    ),
                    (
                        AccountId::SurveyAgency(dpid.clone()),
                        AccountId::SurveyAgency(succ.clone()),
                        "亡国残余勘探经费并入",
                    ),
                    (
                        AccountId::Bank(dpid.clone()),
                        AccountId::Bank(succ.clone()),
                        "亡国残余银行现金并入",
                    ),
                ] {
                    let bal = world.ledger.balance(&src_acc);
                    if bal.raw() > 0 {
                        world.ledger.transfer(src_acc, dst_acc, bal, reason, None)?;
                    }
                }
                super::banking::merge_defeated_bank(world, &dpid, succ);
            }
        }
    }

    Ok(logs)
}

/// Post-recovery receivership check run immediately AFTER `banking::recover_month(world)` clears
/// any overdue bank loans using month-end surplus cash (fixes ordering race without relaxing solvency policy).
pub fn lift_solvent_receivership_post_recovery(world: &mut WorldV2) -> Vec<String> {
    let mut notes = Vec::new();
    let corp_ids: Vec<String> = world.corps.keys().cloned().collect();
    for cid in corp_ids {
        let is_recv = world
            .corps
            .get(&cid)
            .is_some_and(|c| c.receivership_active && c.wages_payable == Milli::ZERO);
        if !is_recv {
            continue;
        }
        let bank_overdue = super::banking::view(
            world,
            &crate::v2::types::Seat::Corp {
                corp_id: cid.clone(),
            },
        )
        .map_or(Milli::ZERO, |v| v.overdue);
        if bank_overdue != Milli::ZERO {
            continue;
        }
        let cash_now = world.ledger.balance(&AccountId::Corp(cid.clone()));
        let last_opex = world
            .corps
            .get(&cid)
            .and_then(|c| c.filings.last())
            .map(|f| f.wages_and_opex)
            .unwrap_or(Milli::from_int(250));
        if cash_now >= Milli(last_opex.raw().saturating_mul(2)) {
            if let Some(c) = world.corps.get_mut(&cid) {
                c.receivership_active = false;
                notes.push(format!(
                    "公司 {} 月末清偿银行逾期债务并恢复现金安全垫，自动解除破产托管重整！",
                    c.name
                ));
            }
        }
    }
    notes
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::v2::galaxy_gen::generate_galaxy;
    use crate::v2::ledger::{AssetRegistry, Ledger};
    use crate::v2::types::{
        ContractBook, ControllerKind, CorpState, GalaxySpec, GovernanceBook, IdAllocator, ExternalTxKind,
        ImperialCharter, PolityState, SimClock, Vic3FiscalPolicy, V2_SCHEMA_VERSION,
    };
    use std::collections::BTreeSet;

    fn make_test_world() -> WorldV2 {
        let mut ids = IdAllocator::new();
        let spec = GalaxySpec {
            map_seed: "vic3_unit_test".into(),
            system_count: 30,
            empire_count: 2,
            use_static_test_map: false,
        };
        let (mut galaxy, caps) = generate_galaxy(&spec, &mut ids).unwrap();
        let pid = "empire_0".to_string();
        let cid = "corp_0".to_string();
        let cap_sys = caps[0].clone();
        let cap_planet = galaxy.systems[&cap_sys].planet_ids[0].clone();

        if let Some(s) = galaxy.systems.get_mut(&cap_sys) {
            s.owner_polity = Some(pid.clone());
        }
        if let Some(p) = galaxy.planets.get_mut(&cap_planet) {
            p.owner_polity = Some(pid.clone());
            p.stage = ColonizationStage::Operational;
            p.population = 2_000;
        }

        let mut ledger = Ledger::new();
        for (acc, amt) in [
            (AccountId::Polity(pid.clone()), 50_000),
            (AccountId::Corp(cid.clone()), 20_000),
            (AccountId::Households(pid.clone()), 80_000),
        ] {
            ledger
                .transfer(
                    AccountId::External,
                    acc,
                    Milli::from_int(amt),
                    "genesis",
                    Some(ExternalTxKind::Genesis),
                )
                .unwrap();
        }

        let mut polities = BTreeMap::new();
        polities.insert(
            pid.clone(),
            PolityState {
                id: pid.clone(),
                name: "天穹帝国".into(),
                color: "#d4a84f".into(),
                is_player_lord: true,
                controller: ControllerKind::Human { session_id: None },
                capital_system_id: cap_sys.clone(),
                capital_planet_id: cap_planet,
                war_bonds_issued: Milli::ZERO,
                war_bond_cap: Milli::from_int(10_000),
                fiscal: Vic3FiscalPolicy::default(),
                diplomacy: BTreeMap::new(),
                pop_pools: BTreeMap::new(),
                fleets: BTreeMap::new(),
                last_monthly_tax_revenue: Milli::from_int(1_000),
                last_city_consumption_tax: Milli::ZERO,
                last_domestic_corp_tax: Milli::ZERO,
                last_player_corp_tax: Milli::ZERO,
                last_monthly_tariff_revenue: Milli::ZERO,
                current_month_tariff_acc: Milli::ZERO,
                last_monthly_expense: Milli::ZERO,
                wonders: BTreeMap::new(),
                capital_occupied_months: 0,
                insolvent_months: 0,
                defeated: false,
            },
        );

        let mut corps = BTreeMap::new();
        corps.insert(
            cid.clone(),
            CorpState {
                id: cid.clone(),
                name: "星铸重工".into(),
                host_polity_id: pid.clone(),
                hq_system_id: cap_sys,
                controller: ControllerKind::Human { session_id: None },
                shipyard_bays: 2,
                labor_per_day_per_bay: 10,
                rd_team_capacity: 2,
                rd_projects: vec![],
                unlocked_tags: BTreeSet::new(),
                blueprints: BTreeMap::new(),
                factory_jobs: vec![],
                shipyard_jobs: vec![],
                monthly_revenue_acc: Milli::ZERO,
                monthly_state_rev_acc: Milli::ZERO,
                monthly_cogs_acc: Milli::ZERO,
                monthly_rd_acc: Milli::ZERO,
                rd_carryforward: Milli::ZERO,
                capex_depreciation: vec![],
                dividend_payable: Milli::ZERO,
                wages_payable: Milli::ZERO,
                distress_months: 0,
                receivership_active: false,
                matching_suspended_until_month: 0,
                filings: vec![],
                total_deliveries: 0,
                cumulative_profit: Milli::ZERO,
                science: Default::default(),
                workshops: crate::v2::corp_industry::init_corp_workshops(),
                workshop_tasks: Vec::new(),
                assembly_yards: crate::v2::corp_industry::init_assembly_yards(),
                unlocked_tooling: BTreeSet::new(),
                overtime_shift: false,
                doctrine: Default::default(),
                branches: vec![],
                convoys: vec![],
                auto_haul_concessions: true,
                mining_assignments: BTreeMap::new(),
                smuggling_level: Default::default(),
                smuggling_heat_bp: 0,
                corp_bonds_issued: Milli::ZERO,
                last_workforce_eff_bp: 10_000,
                tutorial: Default::default(),
            },
        );

        let markets = init_markets(&[pid.clone()]);
        WorldV2 {
            schema_version: V2_SCHEMA_VERSION,
            room_id: "test_room".into(),
            map_seed: "vic3_unit_test".into(),
            rng_secret: "secret_seed".into(),
            ids,
            clock: SimClock {
                day: 30,
                start_year: 2200,
            },
            player_polity_id: pid,
            player_corp_id: cid,
            galaxy,
            ledger,
            assets: AssetRegistry::default(),
            polities,
            corps,
            charter: ImperialCharter::default(),
            governance: GovernanceBook::default(),
            contracts: ContractBook::default(),
            survey_agencies: BTreeMap::new(),
            markets,
            battles: vec![],
            battle_reports: vec![],
            logs: vec![],
            rules_cfg: V2RulesConfig::default(),
            last_applied_seq: 0,
            internal_sim_seq: 0,
            cosmos_genesis_id: "test_vic3".into(),
            cosmic_truth: None,
            law_epoch: 1,
            bundle_hash: String::new(),
            script_epoch: 1,
            last_monthly_event_id: None,
            pending_monthly_narrative_briefs: Vec::new(),
            game_over_reason: None,
            daily_lua_calls: 0,
            total_months_settled: 0,
            lord_tutorial: Default::default(),
            runtime_data: Some(sc_v2_data::types::CompiledV2Data::official_base()),
            runtime_luts: Some(crate::v2::policy_host::official_base_luts()),
        }
    }

    #[test]
    fn tariffs_subsidies_and_dual_market_preserve_sfc_invariants() {
        let mut w = make_test_world();
        // Protect minerals import (+30%), encourage alloys import (-10% subsidy)
        set_resource_tariff(
            &mut w,
            "empire_0",
            "minerals",
            TariffPolicy::Protect,
            TariffPolicy::Balanced,
        )
        .unwrap();
        set_resource_tariff(
            &mut w,
            "empire_0",
            "alloys",
            TariffPolicy::Encourage,
            TariffPolicy::Encourage,
        )
        .unwrap();

        // Day-0 Interstellar Market MUST be strictly locked before signing an Open Market treaty!
        assert!(open_market_partners(&w, "empire_0").is_empty());
        assert!(execute_corp_market_trade(
            &mut w,
            "corp_0",
            "international",
            "buy",
            "minerals",
            Milli::from_int(10),
        )
        .is_err());

        // Add a second discovered civilization `empire_1` and sign bilateral `open_market` treaty!
        let p1 = "empire_1".to_string();
        let mut pol1 = w.polities["empire_0"].clone();
        pol1.id = p1.clone();
        pol1.name = "邻邦星盟".into();
        pol1.is_player_lord = false;
        pol1.diplomacy.insert("empire_0".into(), DiplomaticState::TradePact);
        w.polities.insert(p1.clone(), pol1);
        w.polities
            .get_mut("empire_0")
            .unwrap()
            .diplomacy
            .insert(p1.clone(), DiplomaticState::TradePact);
        w.markets
            .domestic
            .insert(p1.clone(), make_market_book());
        w.ledger
            .transfer(
                AccountId::External,
                AccountId::DomesticCorpPool(p1.clone()),
                Milli::from_int(8_000),
                "genesis_partner_pool",
                Some(ExternalTxKind::Genesis),
            )
            .unwrap();
        for res in ["minerals", "alloys"] {
            w.assets.add_stock(OwnerId::Market(p1.clone()),
                LocationId::System(w.polities[&p1].capital_system_id.clone()),
                ItemKey::resource(res), None, Milli::from_int(100)).unwrap();
        }
        assert_eq!(open_market_partners(&w, "empire_0"), vec!["empire_1".to_string()]);

        let (imp_min, tar_min, _ship) =
            partner_import_quote(&w, "empire_0", "empire_1", "minerals");
        assert_eq!(tar_min, Milli(600)); // 30% of 2.000
        assert!(imp_min.raw() > 2_600);

        let (_imp_al, tar_al, _) = partner_import_quote(&w, "empire_0", "empire_1", "alloys");
        assert_eq!(tar_al, Milli(-550)); // -10% of 5.500

        let pol_before = w.ledger.balance(&AccountId::Polity("empire_0".into()));
        execute_corp_market_trade(
            &mut w,
            "corp_0",
            "international",
            "buy",
            "minerals",
            Milli::from_int(100),
        )
        .unwrap();
        let pol_after_tax = w.ledger.balance(&AccountId::Polity("empire_0".into()));
        assert_eq!(pol_after_tax - pol_before, Milli::from_int(60)); // 100 * 0.60 tariff

        // The first shipment leaves only 20 free units. No debit before return.
        let posted=w.ledger.tx_count;
        assert!(execute_corp_market_trade(&mut w,"corp_0","international","buy","alloys",Milli::from_int(100)).is_err());
        assert_eq!(w.ledger.tx_count,posted);
        w.clock.day=super::super::mobilization::report(&w,"empire_0").freight_return_day.unwrap();
        // Import subsidized alloys: Polity pays Corp 55 trade subsidy atomically!
        execute_corp_market_trade(
            &mut w,
            "corp_0",
            "international",
            "buy",
            "alloys",
            Milli::from_int(100),
        )
        .unwrap();
        let pol_after_sub = w.ledger.balance(&AccountId::Polity("empire_0".into()));
        assert_eq!(pol_after_tax - pol_after_sub, Milli::from_int(55));

        w.clock.day=super::super::mobilization::report(&w,"empire_0").freight_return_day.unwrap();
        w.ledger.seal();
        let pool=AccountId::DomesticCorpPool(p1.clone());
        let payer=AccountId::Households(p1.clone());
        let funds=w.ledger.balance(&pool);
        w.ledger.transfer(pool.clone(),payer.clone(),funds,"fixture",None).unwrap();
        w.markets.domestic.get_mut(&p1).unwrap().last_monthly_demand.insert("minerals".into(),Milli::from_int(10));
        let sell=|w:&mut WorldV2| execute_corp_market_trade(w,"corp_0","international","sell","minerals",Milli::from_int(10));
        let before=w.ledger.tx_count;
        assert!(sell(&mut w).is_err());
        assert_eq!(w.ledger.tx_count,before);
        assert_eq!(import_gap(&w,&p1,"minerals"),Milli::from_int(10));
        w.ledger.transfer(payer,pool.clone(),funds,"fixture",None).unwrap();
        sell(&mut w).unwrap();
        assert_eq!(funds-w.ledger.balance(&pool),Milli::from_int(20));
        assert_eq!(import_gap(&w,&p1,"minerals"),Milli::ZERO);
        assert!(sell(&mut w).is_err());
        // Domestic sell has 0 tariff
        execute_corp_market_trade(
            &mut w,
            "corp_0",
            "domestic",
            "sell",
            "minerals",
            Milli::from_int(50),
        )
        .unwrap();
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn planetary_routing_validation_and_settlement_works() {
        let mut w = make_test_world();
        let cap_sys = w.polities["empire_0"].capital_system_id.clone();
        let cap_pl = w.polities["empire_0"].capital_planet_id.clone();
        assert!(set_planet_routing(&mut w, "empire_0", &cap_pl, cap_sys.clone(), 5000, 4000, 500).is_err());
        set_planet_routing(&mut w, "empire_0", &cap_pl, cap_sys.clone(), 3000, 5000, 2000).unwrap();

        settle_planetary_routing_and_production(&mut w).unwrap();
        let depot_min = w.assets.stock(
            &OwnerId::Polity("empire_0".into()),
            &LocationId::Depot(cap_sys),
            &ItemKey::resource("minerals"),
            None,
        );
        assert!(depot_min.raw() > 0);
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn corp_rd_cap_amt_csafe_dividend_payable_and_receivership() {
        let mut w = make_test_world();
        // Huge R&D expense should NOT zero out taxes (capped at 30% + AMT 2% on state rev)
        {
            let c = w.corps.get_mut("corp_0").unwrap();
            c.monthly_revenue_acc = Milli::from_int(5_000);
            c.monthly_state_rev_acc = Milli::from_int(4_000);
            c.monthly_cogs_acc = Milli::from_int(1_000);
            c.monthly_rd_acc = Milli::from_int(5_000); // > 30% of gross profit
        }
        settle_monthly_markets_and_charter(&mut w).unwrap();
        let c = &w.corps["corp_0"];
        assert!(c.rd_carryforward.raw() > 0);
        let filing = c.filings.last().unwrap();
        assert!(filing.tax_paid.raw() >= Milli::from_int(80).raw()); // >= 2% AMT on 4000
        assert!(filing.profit_share_paid.raw() > 0);

        // Drain corp cash to 0 -> 3 months distress triggers receivership!
        let rem = w.ledger.balance(&AccountId::Corp("corp_0".into()));
        w.ledger
            .transfer(
                AccountId::Corp("corp_0".into()),
                AccountId::Households("empire_0".into()),
                rem,
                "drain for distress test",
                None,
            )
            .unwrap();
        for _ in 0..3 {
            settle_monthly_markets_and_charter(&mut w).unwrap();
        }
        assert!(w.corps["corp_0"].receivership_active);
        assert!(w.corps["corp_0"].wages_payable.raw() > 0);
        w.ledger.verify_invariants().unwrap();
    }

    #[cfg(feature = "lua-runtime")]
    #[test]
    fn siege_policy_lua_and_json_override_changes_capital_fall_threshold() {
        use crate::v2::policy_host::{PolicyHost, V2LuaPolicyHost};
        use std::sync::Arc;

        let mut w = make_test_world();
        let cap_sys = w.polities["empire_0"].capital_system_id.clone();
        let cap_pl = w.polities["empire_0"].capital_planet_id.clone();

        // Mark capital occupied by Void Swarm with devoured capital planet (active siege) at 3 months.
        if let Some(s) = w.galaxy.systems.get_mut(&cap_sys) {
            s.occupied_by = Some(crate::v2::void_swarm::VOID_SWARM_POLITY_ID.to_string());
        }
        if let Some(pl) = w.galaxy.planets.get_mut(&cap_pl) {
            pl.population = 0;
        }
        w.polities.get_mut("empire_0").unwrap().capital_occupied_months = 3;

        // 1. Official base (`swarm_capital_fall_months = 18`): Lua reports threshold 18 and does NOT fall at month 4.
        let ctx_before = serde_json::json!({
            "cap_swarm_occ": true,
            "swarm_present": false,
            "cap_devoured": true,
            "cap_occupied_any": true,
            "capital_occupied_months": 3,
        });
        let base_val = crate::v2::policy_host::eval_world_lua_policy(
            &w,
            "combat/combat_rules.lua",
            "evaluate_starbase_and_siege_policy",
            &ctx_before,
        )
        .unwrap();
        assert_eq!(base_val["next_capital_occupied_months"].as_u64(), Some(4));
        assert_eq!(base_val["fall_threshold_months"].as_u64(), Some(18));
        assert_eq!(base_val["capital_falls_now"].as_bool(), Some(false));

        settle_monthly_markets_and_charter(&mut w).unwrap();
        assert_eq!(w.polities["empire_0"].capital_occupied_months, 4);
        assert!(!w.polities["empire_0"].defeated);

        // 2. Override `swarm_capital_fall_months` from 18 -> 5 in custom `CompiledV2Data`, bind to WorldV2,
        //    and confirm Lua `evaluate_starbase_and_siege_policy` + monthly Section 6 trigger fall at month 5!
        let mut custom = (*sc_v2_data::types::CompiledV2Data::official_base()).clone();
        custom.bundle_hash = format!("{}-siege-override", custom.bundle_hash);
        custom.combat_formulas.starbase_and_siege.swarm_capital_fall_months = 5;
        *custom
            .merged_json_root
            .pointer_mut("/combat/combat_formulas/starbase_and_siege/swarm_capital_fall_months")
            .expect("swarm_capital_fall_months pointer must exist") = serde_json::json!(5);

        let custom_arc = Arc::new(custom);
        let host = V2LuaPolicyHost::compile_and_bake(custom_arc.clone()).unwrap();
        w.bundle_hash = custom_arc.bundle_hash.clone();
        w.bind_runtime(custom_arc, host.luts());

        let ctx_after = serde_json::json!({
            "cap_swarm_occ": true,
            "swarm_present": false,
            "cap_devoured": true,
            "cap_occupied_any": true,
            "capital_occupied_months": 4,
        });
        let mod_val = crate::v2::policy_host::eval_world_lua_policy(
            &w,
            "combat/combat_rules.lua",
            "evaluate_starbase_and_siege_policy",
            &ctx_after,
        )
        .unwrap();
        assert_eq!(mod_val["next_capital_occupied_months"].as_u64(), Some(5));
        assert_eq!(mod_val["fall_threshold_months"].as_u64(), Some(5));
        assert_eq!(mod_val["capital_falls_now"].as_bool(), Some(true));

        let logs = settle_monthly_markets_and_charter(&mut w).unwrap();
        assert!(
            w.polities["empire_0"].defeated,
            "Overridden swarm_capital_fall_months=5 via Lua must trigger capital fall on month 5"
        );
        assert!(
            logs.iter().any(|m| m.contains("首都沦陷满 5 个月")),
            "Expected fall log referencing overridden 5-month threshold, got: {logs:?}"
        );
        w.ledger.verify_invariants().unwrap();
    }
}
