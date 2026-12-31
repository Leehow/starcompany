//! Victoria 3-style Stratified Fiscal System, Import/Export Tariff Matrix,
//! Dual Domestic/International Markets, 4-Way Planetary Resource Routing,
//! and Corporate Tax / AMT / Profit-Share / War-Bond Settlement.
//!
//! Engineering invariants:
//! - Pure integer fixed-point arithmetic (`Milli(i64)` / `i64` / `i128` / `bp`), ZERO `f32`/`f64`.
//! - Deterministic `BTreeMap` / `BTreeSet` iteration only (ZERO `HashMap`/`HashSet`).
//! - Zero `Uuid::new_v4()`, zero daily Lua calls (`DailyLuaCalls == 0`).
//! - All commodity metadata, smuggling tables, shipping/tariff rules, state extraction parameters,
//!   planet mood coefficients, market-clearing valves, corporate filing rules, and sovereign
//!   insolvency/partition parameters live in `data/v2/economy/macro_and_sectors.json`,
//!   `scripts/v2/formulas/baked_economy.lua`, and `scripts/v2/economy/macro_and_market.lua`.
//! - Every single monetary transfer goes through `world.ledger.transfer` / `commit_batch` enforcing SFC I1–I4.

use std::collections::{BTreeMap, BTreeSet};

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

/// External compatibility export only (`engine` / `rebellion_regime`); all internal market books
/// and commodity checks read dynamically from `CompiledV2Data` (`prm_and_pricing` + `macro_and_sectors.json`).
#[doc(hidden)]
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
    ("machinery", 8_200),
    ("armaments", 6_200),
    ("cultural_media", 2_800),
    ("ai_cores", 11_500),
];

pub fn commodity_ids_with_data(data: &sc_v2_data::types::CompiledV2Data) -> Vec<String> {
    if let Some(arr) = data
        .section("/economy/macro_and_sectors/commodity_order")
        .and_then(serde_json::Value::as_array)
    {
        let out: Vec<String> = arr
            .iter()
            .filter_map(serde_json::Value::as_str)
            .map(str::to_string)
            .collect();
        if !out.is_empty() {
            return out;
        }
    }
    data.prm_and_pricing
        .default_base_prices_milli
        .keys()
        .filter(|k| k.as_str() != "fallback")
        .cloned()
        .collect()
}

pub fn resource_zh_with_data<'a>(
    data: &'a sc_v2_data::types::CompiledV2Data,
    res: &str,
) -> &'a str {
    let ptr = format!("/economy/macro_and_sectors/commodities/{res}/label_zh");
    data.str_at(&ptr, "战略物资")
}

pub fn resource_category_with_data<'a>(
    data: &'a sc_v2_data::types::CompiledV2Data,
    res: &str,
) -> &'a str {
    let ptr = format!("/economy/macro_and_sectors/commodities/{res}/category");
    data.str_at(&ptr, "consumer")
}

pub fn resource_zh(res: &str) -> &'static str {
    resource_zh_with_data(
        sc_v2_data::types::CompiledV2Data::official_base_static(),
        res,
    )
}

pub fn resource_category(res: &str) -> &'static str {
    resource_category_with_data(
        sc_v2_data::types::CompiledV2Data::official_base_static(),
        res,
    )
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

fn is_consumption_tax_allowed(world: &WorldV2, res: &str) -> bool {
    if let Some(arr) = world
        .try_luts()
        .and_then(|l| l.rule_at("/vic3_daily/consumption_tax_goods"))
        .and_then(serde_json::Value::as_array)
    {
        return arr.iter().any(|v| v.as_str() == Some(res));
    }
    let ptr = format!("/economy/macro_and_sectors/commodities/{res}/consumption_tax_allowed");
    world.data().bool_at(&ptr, false)
}

fn fmt_milli(m: Milli) -> String {
    let raw = m.raw();
    let sign = if raw < 0 { "-" } else { "" };
    let abs = raw.unsigned_abs();
    let whole = abs / 1000;
    let frac = (abs % 1000) / 10;
    format!("{sign}{whole}.{frac:02}")
}

fn fmt_signed_pct_from_bp(bp: i32) -> String {
    let sign = if bp >= 0 { "+" } else { "-" };
    let pct = (bp.unsigned_abs() + 50) / 100;
    format!("{sign}{pct}%")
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
    Milli(2_500)
}

pub fn default_base_price(res: &str) -> Milli {
    default_base_price_with_data(
        sc_v2_data::types::CompiledV2Data::official_base_static(),
        res,
    )
}

pub fn is_known_resource_with_data(data: &sc_v2_data::types::CompiledV2Data, res: &str) -> bool {
    if res == "fallback" {
        return false;
    }
    data.prm_and_pricing
        .default_base_prices_milli
        .contains_key(res)
        || data
            .section(&format!("/economy/macro_and_sectors/commodities/{res}"))
            .is_some()
}

pub fn is_known_resource(res: &str) -> bool {
    is_known_resource_with_data(
        sc_v2_data::types::CompiledV2Data::official_base_static(),
        res,
    )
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

pub fn make_market_book_with_data(data: &sc_v2_data::types::CompiledV2Data) -> MarketBook {
    let mut prices = BTreeMap::new();
    let mut base_prices = BTreeMap::new();
    let mut monthly_supply = BTreeMap::new();
    let mut monthly_demand = BTreeMap::new();
    let mut last_monthly_supply = BTreeMap::new();
    let mut last_monthly_demand = BTreeMap::new();
    let mut price_history = BTreeMap::new();

    for key in commodity_ids_with_data(data) {
        let base = default_base_price_with_data(data, &key);
        prices.insert(key.clone(), base);
        base_prices.insert(key.clone(), base);
        monthly_supply.insert(key.clone(), Milli::ZERO);
        monthly_demand.insert(key.clone(), Milli::ZERO);
        last_monthly_supply.insert(key.clone(), Milli::ZERO);
        last_monthly_demand.insert(key.clone(), Milli::ZERO);
        price_history.insert(key, vec![base]);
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

/// Initialize the international sector market and each polity's domestic market book from `data`.
pub fn init_markets_with_data(
    data: &sc_v2_data::types::CompiledV2Data,
    polity_ids: &[String],
) -> DualMarketState {
    let mut domestic = BTreeMap::new();
    for pid in polity_ids {
        domestic.insert(pid.clone(), make_market_book_with_data(data));
    }
    DualMarketState {
        history: Default::default(),
        domestic,
        international: make_market_book_with_data(data),
        price_history_index_bp: vec![10_000],
        trade_gate_interventions: 0,
    }
}

/// Initialize the international sector market and each polity's domestic market book.
pub fn init_markets(polity_ids: &[String]) -> DualMarketState {
    init_markets_with_data(
        sc_v2_data::types::CompiledV2Data::official_base_static(),
        polity_ids,
    )
}

#[inline]
fn vic3_rule_i64(world: &WorldV2, baked_ptr: &str, data_ptr: &str, fallback: i64) -> i64 {
    if let Some(v) = world
        .try_luts()
        .and_then(|l| l.rule_at(baked_ptr))
        .and_then(serde_json::Value::as_i64)
    {
        return v;
    }
    world.data().i64_at(data_ptr, fallback)
}

/// Unified smuggling tariff-retention & heat-gain lookup from `macro_and_sectors.json` + `baked_economy.lua`,
/// modulated by the host polity's enacted `FiscalAndAdministration` & `silicon_coprocessor_online`.
/// Returns `(tariff_keep_bp, heat_gain_bp, max_heat_bp)`.
fn smuggling_posture_params(
    world: &WorldV2,
    polity_id: &str,
    level: SmugglingLevel,
) -> (i64, u32, u32) {
    let key = match level {
        SmugglingLevel::None => "none",
        SmugglingLevel::Discreet => "discreet",
        SmugglingLevel::Aggressive => "aggressive",
    };
    let keep_baked = format!("/vic3_daily/smuggling_postures/{key}/tariff_keep_bp");
    let keep_data = format!("/economy/macro_and_sectors/smuggling_postures/{key}/tariff_keep_bp");
    let heat_baked = format!("/vic3_daily/smuggling_postures/{key}/heat_gain_bp");
    let heat_data = format!("/economy/macro_and_sectors/smuggling_postures/{key}/heat_gain_bp");

    let mut keep_bp = vic3_rule_i64(world, &keep_baked, &keep_data, 10_000).clamp(0, 10_000);
    let mut heat_bp = vic3_rule_i64(world, &heat_baked, &heat_data, 0).clamp(0, 10_000);
    if level != SmugglingLevel::None {
        let fx = crate::v2::society::effects::polity_structural_effects(world, polity_id);
        let heat_w = crate::v2::society::effects::coupling_i64(
            world,
            "fiscal_admin_smuggle_heat_bp",
            4_000,
        );
        let customs_signal = (fx.fiscal_admin_kpi_bp - 10_000)
            + if fx.has_fiscal_independent_audit { 1_200 } else { 0 }
            + if fx.has_fiscal_cross_audit { 1_200 } else { 0 }
            + if fx.silicon_coprocessor_online { 1_500 } else { 0 };
        let heat_mult_bp = (10_000
            + crate::v2::society::effects::bp_delta(customs_signal, heat_w))
        .clamp(7_000, 17_500);
        heat_bp = ((heat_bp * heat_mult_bp) / 10_000).clamp(0, 10_000);
        // Stronger customs administration also narrows tariff evasion leakage (pulls `keep_bp` toward 10_000).
        if customs_signal > 0 && keep_bp < 10_000 {
            let gap = 10_000 - keep_bp;
            let tighten_bp =
                crate::v2::society::effects::bp_delta(customs_signal, heat_w / 2).clamp(0, 4_000);
            keep_bp = (keep_bp + (gap * tighten_bp) / 10_000).clamp(0, 10_000);
        }
    }
    let max_heat = vic3_rule_i64(
        world,
        "/vic3_daily/smuggling_postures/max_heat_bp",
        "/economy/macro_and_sectors/smuggling_postures/max_heat_bp",
        10_000,
    )
    .clamp(1_000, 100_000) as u32;
    (keep_bp, heat_bp as u32, max_heat)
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
pub fn trade_hops(w: &WorldV2, home: &str, partner: &str) -> Option<u32> {
    let from = &w.polities.get(home)?.capital_system_id;
    let to = &w.polities.get(partner)?.capital_system_id;
    super::corporate_market::system_hop_distance(w, home, from, to).map(|h| h.max(1))
}

/// Collect all non-defeated civilized polities that `polity_id` has met (symmetric first contact):
/// - Any non-default diplomatic relation (`TradePact`, `Truce`, `War`), OR
/// - Either side owns/occupies/surveyed a system owned/occupied/bordered by the other, OR
/// - Either side has a fleet stationed in a system owned/occupied by or sharing space with the other.
/// Runs in a single O(S + F) deterministic scan with zero persistent schema changes.
pub fn met_polities_for<'a>(world: &'a WorldV2, polity_id: &str) -> BTreeSet<&'a str> {
    let mut met: BTreeSet<&'a str> = BTreeSet::new();
    let Some(pol) = world.polities.get(polity_id) else {
        return met;
    };
    if pol.defeated || super::wild_factions::is_non_civilized_polity(polity_id) {
        return met;
    }

    let is_valid_other = |other: &str| -> bool {
        other != polity_id
            && !super::wild_factions::is_non_civilized_polity(other)
            && world.polities.get(other).is_some_and(|p| !p.defeated)
    };

    for (other, state) in &pol.diplomacy {
        if !matches!(state, DiplomaticState::Peace) && is_valid_other(other) {
            met.insert(other.as_str());
        }
    }
    for (other_id, other_pol) in &world.polities {
        if other_id != polity_id
            && !other_pol.defeated
            && !super::wild_factions::is_non_civilized_polity(other_id)
            && other_pol
                .diplomacy
                .get(polity_id)
                .is_some_and(|st| !matches!(st, DiplomaticState::Peace))
        {
            met.insert(other_id.as_str());
        }
    }

    for sys in world.galaxy.systems.values() {
        let own_is_me = sys.owner_polity.as_deref() == Some(polity_id);
        let occ_is_me = sys.occupied_by.as_deref() == Some(polity_id);
        let i_surveyed = sys.surveyed_by.contains(polity_id);

        if own_is_me || occ_is_me {
            for surveyor in &sys.surveyed_by {
                if is_valid_other(surveyor) {
                    met.insert(surveyor.as_str());
                }
            }
            if let Some(ref own) = sys.owner_polity {
                if is_valid_other(own) {
                    met.insert(own.as_str());
                }
            }
            if let Some(ref occ) = sys.occupied_by {
                if is_valid_other(occ) {
                    met.insert(occ.as_str());
                }
            }
            for nbr_id in &sys.neighbors {
                if let Some(nbr) = world.galaxy.systems.get(nbr_id) {
                    if let Some(ref own) = nbr.owner_polity {
                        if is_valid_other(own) {
                            met.insert(own.as_str());
                        }
                    }
                    if let Some(ref occ) = nbr.occupied_by {
                        if is_valid_other(occ) {
                            met.insert(occ.as_str());
                        }
                    }
                    for surveyor in &nbr.surveyed_by {
                        if is_valid_other(surveyor) {
                            met.insert(surveyor.as_str());
                        }
                    }
                }
            }
        } else if i_surveyed {
            if let Some(ref own) = sys.owner_polity {
                if is_valid_other(own) {
                    met.insert(own.as_str());
                }
            }
            if let Some(ref occ) = sys.occupied_by {
                if is_valid_other(occ) {
                    met.insert(occ.as_str());
                }
            }
            for nbr_id in &sys.neighbors {
                if let Some(nbr) = world.galaxy.systems.get(nbr_id) {
                    if let Some(ref own) = nbr.owner_polity {
                        if is_valid_other(own) {
                            met.insert(own.as_str());
                        }
                    }
                    if let Some(ref occ) = nbr.occupied_by {
                        if is_valid_other(occ) {
                            met.insert(occ.as_str());
                        }
                    }
                }
            }
        }
    }

    // Active fleet contact (fleet in other polity's territory or sharing a star system).
    let mut my_fleet_systems: BTreeSet<&str> = BTreeSet::new();
    for flt in pol.fleets.values() {
        if flt.ship_ids.is_empty() {
            continue;
        }
        my_fleet_systems.insert(flt.system_id.as_str());
        if let Some(sys) = world.galaxy.systems.get(&flt.system_id) {
            if let Some(ref own) = sys.owner_polity {
                if is_valid_other(own) {
                    met.insert(own.as_str());
                }
            }
            if let Some(ref occ) = sys.occupied_by {
                if is_valid_other(occ) {
                    met.insert(occ.as_str());
                }
            }
        }
    }
    for (other_id, other_pol) in &world.polities {
        if !is_valid_other(other_id) || met.contains(other_id.as_str()) {
            continue;
        }
        for flt in other_pol.fleets.values() {
            if flt.ship_ids.is_empty() {
                continue;
            }
            if my_fleet_systems.contains(flt.system_id.as_str())
                || world.galaxy.systems.get(&flt.system_id).is_some_and(|s| {
                    s.owner_polity.as_deref() == Some(polity_id)
                        || s.occupied_by.as_deref() == Some(polity_id)
                })
            {
                met.insert(other_id.as_str());
                break;
            }
        }
    }

    met
}

/// Symmetric check: have civilized non-defeated polities `a` and `b` established first contact?
pub fn polities_have_met(world: &WorldV2, a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    met_polities_for(world, a).contains(b)
}

/// Return deterministic sorted list of civilizations that have met `polity_id` and are currently
/// non-hostile (`Peace`, `Truce`, or `TradePact`) with an unblocked hyperlane route, paired with
/// their unblocked hop count (`>= 1`), using at most ONE multi-target BFS from `polity_id`'s capital.
pub(in crate::v2) fn open_market_partners_with_hops_using_enemies(
    world: &WorldV2,
    polity_id: &str,
    enemies: Option<&BTreeSet<String>>,
) -> Vec<(String, u32)> {
    let Some(pol) = world.polities.get(polity_id) else {
        return Vec::new();
    };
    if pol.defeated || super::wild_factions::is_non_civilized_polity(polity_id) {
        return Vec::new();
    }
    let met = met_polities_for(world, polity_id);
    if met.is_empty() {
        return Vec::new();
    }
    let mut candidates: Vec<(&str, &str)> = Vec::new();
    for &other in &met {
        let Some(other_pol) = world.polities.get(other) else {
            continue;
        };
        if other_pol.defeated || super::wild_factions::is_non_civilized_polity(other) {
            continue;
        }
        let at_war = matches!(pol.diplomacy.get(other), Some(DiplomaticState::War { .. }))
            || matches!(
                other_pol.diplomacy.get(polity_id),
                Some(DiplomaticState::War { .. })
            );
        if !at_war {
            candidates.push((other, other_pol.capital_system_id.as_str()));
        }
    }
    if candidates.is_empty() {
        return Vec::new();
    }
    let from_sys = pol.capital_system_id.as_str();
    if candidates.len() == 1 {
        let (other, to_sys) = candidates[0];
        let dist = match enemies {
            Some(en) => super::corporate_market::system_hop_distance_with_enemies_and_met(
                world,
                polity_id,
                from_sys,
                to_sys,
                en,
                Some(&met),
            ),
            None => {
                let owned_en =
                    super::corporate_market::compute_hostile_systems_for_polity(world, polity_id);
                super::corporate_market::system_hop_distance_with_enemies_and_met(
                    world,
                    polity_id,
                    from_sys,
                    to_sys,
                    &owned_en,
                    Some(&met),
                )
            }
        };
        return dist
            .map(|h| vec![(other.to_string(), h.max(1))])
            .unwrap_or_default();
    }
    let owned_enemies;
    let enemies_ref = match enemies {
        Some(en) => en,
        None => {
            owned_enemies =
                super::corporate_market::compute_hostile_systems_for_polity(world, polity_id);
            &owned_enemies
        }
    };
    let targets: Vec<&str> = candidates.iter().map(|(_, sys)| *sys).collect();
    let dists = super::corporate_market::system_hop_distances_multi_target_with_met(
        world,
        polity_id,
        from_sys,
        &targets,
        enemies_ref,
        Some(&met),
    );
    candidates
        .into_iter()
        .filter_map(|(other, to_sys)| {
            dists
                .get(to_sys)
                .copied()
                .map(|h| (other.to_string(), h.max(1)))
        })
        .collect()
}

pub(in crate::v2) fn open_market_partners_with_hops(
    world: &WorldV2,
    polity_id: &str,
) -> Vec<(String, u32)> {
    open_market_partners_with_hops_using_enemies(world, polity_id, None)
}

pub fn open_market_partners(world: &WorldV2, polity_id: &str) -> Vec<String> {
    open_market_partners_with_hops(world, polity_id)
        .into_iter()
        .map(|(id, _)| id)
        .collect()
}

#[inline]
fn default_unknown_hops(world: &WorldV2) -> u32 {
    vic3_rule_i64(
        world,
        "/vic3_daily/shipping_and_tariffs/default_unknown_hops",
        "/economy/macro_and_sectors/shipping_and_tariffs/default_unknown_hops",
        2,
    )
    .max(1) as u32
}

#[inline]
fn freight_days_per_hop(world: &WorldV2) -> u64 {
    vic3_rule_i64(
        world,
        "/vic3_daily/shipping_and_tariffs/freight_days_per_hop",
        "/economy/macro_and_sectors/shipping_and_tariffs/freight_days_per_hop",
        8,
    )
    .max(1) as u64
}

#[inline]
pub(in crate::v2) fn min_landed_price(world: &WorldV2) -> Milli {
    Milli(
        vic3_rule_i64(
            world,
            "/vic3_daily/shipping_and_tariffs/min_landed_price_milli",
            "/economy/macro_and_sectors/shipping_and_tariffs/min_landed_price_milli",
            100,
        )
        .max(1),
    )
}

/// Compute pure-integer interstellar shipping cost per unit for `polity_id`
/// using `macro_and_sectors.json` + `baked_economy.lua`.
#[allow(dead_code)]
fn intl_shipping_cost(world: &WorldV2, polity_id: &str) -> Milli {
    let fallback_hops = default_unknown_hops(world);
    let hops = open_market_partners_with_hops(world, polity_id)
        .into_iter()
        .map(|(_, h)| h)
        .min()
        .unwrap_or(fallback_hops);
    route_cost(world, polity_id, hops)
}

pub(in crate::v2) fn route_cost(world: &WorldV2, polity_id: &str, hops: u32) -> Milli {
    let per_hop = world.rules_cfg.shipping_cost_per_hop_milli.max(0);
    let fallback_hops = i64::from(default_unknown_hops(world));
    let Some(polity) = world.polities.get(polity_id) else {
        return Milli(per_hop * fallback_hops);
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
    let per_lv_disc = vic3_rule_i64(
        world,
        "/vic3_daily/shipping_and_tariffs/orbital_hub_discount_per_lv_bp",
        "/economy/macro_and_sectors/shipping_and_tariffs/orbital_hub_discount_per_lv_bp",
        1_500,
    );
    let min_mult = vic3_rule_i64(
        world,
        "/vic3_daily/shipping_and_tariffs/min_shipping_mult_bp",
        "/economy/macro_and_sectors/shipping_and_tariffs/min_shipping_mult_bp",
        5_500,
    );
    let discount_bp = (10_000 - hub_lv * per_lv_disc).clamp(min_mult, 10_000);
    Milli(per_hop * i64::from(hops)).mul_bp(discount_bp)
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

/// Non-treaty border customs surcharge (bp) applied to met non-`TradePact` partners;
/// `0` when both sides have signed a formal `TradePact` (free-trade tariff regime).
#[inline]
pub(in crate::v2) fn non_pact_tariff_surcharge_bp(
    world: &WorldV2,
    host_pid: &str,
    partner_pid: &str,
) -> i32 {
    let is_pact = world
        .polities
        .get(host_pid)
        .and_then(|p| p.diplomacy.get(partner_pid))
        .is_some_and(|d| matches!(d, DiplomaticState::TradePact));
    if is_pact {
        return 0;
    }
    vic3_rule_i64(
        world,
        "/vic3_daily/shipping_and_tariffs/non_pact_tariff_surcharge_bp",
        "/economy/macro_and_sectors/shipping_and_tariffs/non_pact_tariff_surcharge_bp",
        800,
    )
    .clamp(0, 5_000) as i32
}

/// Bilateral landed unit import price from a specific open-market partner civilization,
/// using precomputed `shipping` and `min_landed` to avoid repeated BFS and rule lookups.
#[inline]
pub(in crate::v2) fn partner_import_quote_with_shipping(
    world: &WorldV2,
    host_pid: &str,
    partner_pid: &str,
    res: &str,
    shipping: Milli,
    min_landed: Milli,
) -> (Milli, Milli, Milli) {
    let p_partner = domestic_price(world, partner_pid, res);
    let base_import_bp = world
        .polities
        .get(host_pid)
        .and_then(|p| p.fiscal.tariffs.get(res))
        .map(|t| t.import_bp)
        .unwrap_or(world.rules_cfg.tariff_import_bp[1]);
    let import_bp = base_import_bp + non_pact_tariff_surcharge_bp(world, host_pid, partner_pid);
    let tariff_signed = p_partner.mul_bp(import_bp as i64);
    let total = (p_partner + tariff_signed + shipping).max(min_landed);
    (total, tariff_signed, shipping)
}

/// Bilateral landed unit import price from a specific open-market partner civilization,
/// reusing an optional precomputed `trade_hops(world, host_pid, partner_pid)` result
/// (`None` = uncached, `Some(opt_hops)` = cached result of `trade_hops`).
pub(in crate::v2) fn partner_import_quote_with_cached_hops(
    world: &WorldV2,
    host_pid: &str,
    partner_pid: &str,
    res: &str,
    cached_hops: Option<Option<u32>>,
) -> (Milli, Milli, Milli) {
    let hops = match cached_hops {
        Some(Some(h)) => h,
        Some(None) => default_unknown_hops(world),
        None => trade_hops(world, host_pid, partner_pid)
            .unwrap_or_else(|| default_unknown_hops(world)),
    };
    let shipping = route_cost(world, host_pid, hops);
    partner_import_quote_with_shipping(
        world,
        host_pid,
        partner_pid,
        res,
        shipping,
        min_landed_price(world),
    )
}

/// Bilateral landed unit import price from a specific open-market partner civilization.
pub fn partner_import_quote(
    world: &WorldV2,
    host_pid: &str,
    partner_pid: &str,
    res: &str,
) -> (Milli, Milli, Milli) {
    partner_import_quote_with_cached_hops(world, host_pid, partner_pid, res, None)
}

/// Bilateral net unit export proceeds to a specific open-market partner civilization,
/// reusing an optional precomputed `trade_hops(world, host_pid, partner_pid)` result.
pub(in crate::v2) fn partner_export_quote_with_cached_hops(
    world: &WorldV2,
    host_pid: &str,
    partner_pid: &str,
    res: &str,
    cached_hops: Option<Option<u32>>,
) -> (Milli, Milli, Milli) {
    let p_partner = domestic_price(world, partner_pid, res);
    let base_export_bp = world
        .polities
        .get(host_pid)
        .and_then(|p| p.fiscal.tariffs.get(res))
        .map(|t| t.export_bp)
        .unwrap_or(world.rules_cfg.tariff_export_bp[1]);
    let export_bp = base_export_bp + non_pact_tariff_surcharge_bp(world, host_pid, partner_pid);
    let tariff_signed = p_partner.mul_bp(export_bp as i64);
    let hops = match cached_hops {
        Some(Some(h)) => h,
        Some(None) => default_unknown_hops(world),
        None => trade_hops(world, host_pid, partner_pid)
            .unwrap_or_else(|| default_unknown_hops(world)),
    };
    let shipping = route_cost(world, host_pid, hops);
    let net = (p_partner - tariff_signed - shipping).max(min_landed_price(world));
    (net, tariff_signed, shipping)
}

/// Bilateral net unit export proceeds to a specific open-market partner civilization.
pub fn partner_export_quote(
    world: &WorldV2,
    host_pid: &str,
    partner_pid: &str,
    res: &str,
) -> (Milli, Milli, Milli) {
    partner_export_quote_with_cached_hops(world, host_pid, partner_pid, res, None)
}

fn effective_import_quote_with_partners(
    world: &WorldV2,
    polity_id: &str,
    res: &str,
    partners: &[(String, u32)],
) -> (Milli, Milli, Milli) {
    if let Some(best) = partners
        .iter()
        .map(|(p, h)| {
            partner_import_quote_with_cached_hops(world, polity_id, p, res, Some(Some(*h)))
        })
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
    let shipping = route_cost(world, polity_id, default_unknown_hops(world));
    let total = (p_intl + tariff_signed + shipping).max(min_landed_price(world));
    (total, tariff_signed, shipping)
}

/// Landed unit price when importing `res` via best open-market partner (or reference quote when closed):
/// returns `(total_landed, tariff_signed, shipping)`.
pub fn effective_import_quote(world: &WorldV2, polity_id: &str, res: &str) -> (Milli, Milli, Milli) {
    let partners = open_market_partners_with_hops(world, polity_id);
    effective_import_quote_with_partners(world, polity_id, res, &partners)
}

/// Net unit proceeds when exporting `res` via best open-market partner (or reference quote when closed):
/// returns `(net_proceeds, tariff_signed, shipping)`.
pub fn effective_export_quote(world: &WorldV2, polity_id: &str, res: &str) -> (Milli, Milli, Milli) {
    let partners = open_market_partners_with_hops(world, polity_id);
    if let Some(best) = partners
        .iter()
        .map(|(p, h)| {
            partner_export_quote_with_cached_hops(world, polity_id, p, res, Some(Some(*h)))
        })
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
    let shipping = route_cost(world, polity_id, default_unknown_hops(world));
    let net = (p_intl - tariff_signed - shipping).max(min_landed_price(world));
    (net, tariff_signed, shipping)
}

fn build_polity_planet_mood_ctx(world: &WorldV2, polity_id: &str) -> Option<serde_json::Value> {
    let polity = world.polities.get(polity_id)?;
    let at_war = polity
        .diplomacy
        .values()
        .any(|d| matches!(d, DiplomaticState::War { .. }));
    let domain_stats = crate::v2::planetary::compute_polity_domain_stats(world, polity_id);
    let has_palace = crate::v2::planetary::has_completed_wonder(
        world,
        polity_id,
        crate::v2::types::EmpireWonderKind::ImperialPalace,
    );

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
    if planet_ids.is_empty() {
        return None;
    }

    let mut planets_ctx = Vec::with_capacity(planet_ids.len());
    for pid in &planet_ids {
        let Some(pl_snap) = world.galaxy.planets.get(pid) else {
            continue;
        };
        let (eff_tier, _, ind_tax_bp, cons_goods) =
            crate::v2::planetary::effective_planet_tax(world, polity_id, pl_snap);
        let city_tax_bp =
            crate::v2::planetary::effective_city_consumption_tax_bp(world, polity_id, pl_snap)
                as i64;
        let tier_idx = poll_tax_index(eff_tier) as i64;
        let blockaded = world
            .galaxy
            .systems
            .get(&pl_snap.system_id)
            .map(|s| s.blockaded_days > 0)
            .unwrap_or(false);
        let is_direct = world
            .governance
            .planets
            .get(pid)
            .map(|r| matches!(r.governance, PlanetGovernance::DirectRule))
            .unwrap_or(true);
        let is_capital = world
            .polities
            .get(polity_id)
            .map(|p| p.capital_planet_id == *pid)
            .unwrap_or(false);
        let spires = crate::v2::planetary::civic_project_level(
            &pl_snap.dev,
            crate::v2::types::ImperialProjectKind::AdminSpire,
        ) as i64;
        let forts = crate::v2::planetary::civic_project_level(
            &pl_snap.dev,
            crate::v2::types::ImperialProjectKind::PlanetaryFortress,
        ) as i64;
        let has_shortage = pl_snap
            .dev
            .economy
            .shortage_tags
            .iter()
            .any(|t| t.contains("粮") || t.contains("消费"));

        let pe = crate::v2::society::effects::planet_society_effects(world, polity_id, pid);
        let pfx = crate::v2::society::effects::polity_structural_effects(world, polity_id);
        planets_ctx.push(serde_json::json!({
            "planet_id": pid,
            "tier_index": tier_idx,
            "city_tax_bp": city_tax_bp,
            "ind_tax_bp": i64::from(ind_tax_bp),
            "ctax_goods_count": cons_goods.len() as i64,
            "has_palace": has_palace,
            "blockaded": blockaded,
            "apply_over_domain": is_direct && !is_capital,
            "over_domain": i64::from(domain_stats.over_domain),
            "spires": spires,
            "forts": forts,
            "has_food_or_cg_shortage": has_shortage,
            "infra_score_bp": i64::from(pl_snap.infra_score_bp),
            "unrest_tolerance_bp": pe.unrest_tolerance_bp,
            "edu_openness_bp": pe.edu_openness_bp,
            "literate_plus_bp": pe.literate_plus_bp,
            "deference_bp": pfx.theta_bp[1],
            "satire_spark_bp": pfx.satire_spark_bp,
        }));
    }

    Some(serde_json::json!({
        "at_war": at_war,
        "poll_tax_happiness_bp": world.rules_cfg.poll_tax_happiness_bp,
        "planets": planets_ctx,
    }))
}

fn apply_polity_planet_mood_val(world: &mut WorldV2, val: &serde_json::Value) {
    if let Some(arr) = val.get("planets").and_then(serde_json::Value::as_array) {
        for item in arr {
            let Some(pid) = item.get("planet_id").and_then(serde_json::Value::as_str) else {
                continue;
            };
            if let Some(pl) = world.galaxy.planets.get_mut(pid) {
                if let Some(h) = item.get("happiness_bp").and_then(serde_json::Value::as_i64) {
                    pl.happiness_bp = h as i32;
                }
                if let Some(c) = item.get("crime_bp").and_then(serde_json::Value::as_i64) {
                    pl.crime_bp = c as i32;
                }
                if let Some(s) = item.get("stability_bp").and_then(serde_json::Value::as_i64) {
                    pl.stability_bp = s as i32;
                }
            }
        }
    }
}

/// Idempotently recompute per-planet happiness, crime, and stability for `polity_id`
/// via authoritative `scripts/v2/economy/macro_and_market.lua::compute_polity_planets_mood`.
pub fn refresh_polity_planet_mood(world: &mut WorldV2, polity_id: &str) {
    let Some(ctx) = build_polity_planet_mood_ctx(world, polity_id) else {
        return;
    };
    if let Ok(val) = crate::v2::policy_host::eval_world_lua_policy(
        world,
        "economy/macro_and_market.lua",
        "compute_polity_planets_mood",
        &ctx,
    ) {
        apply_polity_planet_mood_val(world, &val);
    }
}

/// Recompute per-planet mood across multiple polities in parallel over `&WorldV2` and
/// apply updates deterministically in `polity_ids` order (`1T == 8T` bit-exact).
pub(crate) fn refresh_polities_planet_mood_parallel(world: &mut WorldV2, polity_ids: &[String]) {
    let data_arc = world.data_arc();
    let jobs: Vec<serde_json::Value> = polity_ids
        .iter()
        .filter_map(|pid| build_polity_planet_mood_ctx(world, pid))
        .collect();
    if jobs.is_empty() {
        return;
    }
    let eval_one = |ctx: &serde_json::Value| {
        crate::v2::policy_host::eval_data_lua_policy(
            &data_arc,
            "economy/macro_and_market.lua",
            "compute_polity_planets_mood",
            ctx,
        )
    };
    let results: Vec<Result<serde_json::Value, CoreError>> = if jobs.len() >= 2 {
        crate::v2::daily_pool::daily_par_map(&jobs, eval_one)
    } else {
        jobs.iter().map(eval_one).collect()
    };
    for res in results {
        if let Ok(val) = res {
            apply_polity_planet_mood_val(world, &val);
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

/// Enable or disable a Vic3 targeted consumption tax on permitted consumer commodities.
pub fn toggle_consumption_tax(
    world: &mut WorldV2,
    polity_id: &str,
    res: &str,
    enabled: bool,
) -> Result<String, CoreError> {
    if !is_consumption_tax_allowed(world, res) {
        return Err(CoreError::InvalidAction(format!(
            "不支持对「{}」征收消费税（仅支持民用消费品 / 战略粮食 / 贵族奢侈品）",
            resource_zh_with_data(world.data(), res)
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
    let rate_pct = world
        .data()
        .i64_at(
            "/economy/macro_and_sectors/civilian_baseline_demand/consumption_tax_rate_bp",
            1_000,
        )
        / 100;
    Ok(format!(
        "已{}对「{}」加征 {}% 精准消费税",
        if enabled { "开启" } else { "取消" },
        resource_zh_with_data(world.data(), res),
        rate_pct
    ))
}

fn classify_tariff_bucket(world: &WorldV2, bp: i32) -> TariffPolicy {
    let enc_max = vic3_rule_i64(
        world,
        "/vic3_daily/shipping_and_tariffs/bucket_encourage_max_bp",
        "/economy/macro_and_sectors/shipping_and_tariffs/bucket_encourage_max_bp",
        0,
    ) as i32;
    let prot_min = vic3_rule_i64(
        world,
        "/vic3_daily/shipping_and_tariffs/bucket_protect_min_bp",
        "/economy/macro_and_sectors/shipping_and_tariffs/bucket_protect_min_bp",
        2_200,
    ) as i32;
    if bp <= enc_max {
        TariffPolicy::Encourage
    } else if bp >= prot_min {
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
    if !is_known_resource_with_data(world.data(), res)
        && !world.markets.international.base_prices.contains_key(res)
    {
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
        "已更新「{}」关税：进口 {} / 出口 {}",
        resource_zh_with_data(world.data(), res),
        fmt_signed_pct_from_bp(import_bp),
        fmt_signed_pct_from_bp(export_bp)
    ))
}

/// Fine-grained per-commodity tariff & embargo control.
pub fn set_commodity_tariff_fine(
    world: &mut WorldV2,
    polity_id: &str,
    res: &str,
    import_bp: i32,
    export_bp: i32,
    import_embargo: bool,
    export_embargo: bool,
) -> Result<String, CoreError> {
    if !is_known_resource_with_data(world.data(), res)
        && !world.markets.international.base_prices.contains_key(res)
    {
        return Err(CoreError::InvalidAction(format!("未知关税商品: {res}")));
    }
    let imp_min = vic3_rule_i64(
        world,
        "/vic3_daily/shipping_and_tariffs/fine_import_min_bp",
        "/economy/macro_and_sectors/shipping_and_tariffs/fine_import_min_bp",
        -2_000,
    ) as i32;
    let imp_max = vic3_rule_i64(
        world,
        "/vic3_daily/shipping_and_tariffs/fine_import_max_bp",
        "/economy/macro_and_sectors/shipping_and_tariffs/fine_import_max_bp",
        5_000,
    ) as i32;
    let exp_min = vic3_rule_i64(
        world,
        "/vic3_daily/shipping_and_tariffs/fine_export_min_bp",
        "/economy/macro_and_sectors/shipping_and_tariffs/fine_export_min_bp",
        -1_500,
    ) as i32;
    let exp_max = vic3_rule_i64(
        world,
        "/vic3_daily/shipping_and_tariffs/fine_export_max_bp",
        "/economy/macro_and_sectors/shipping_and_tariffs/fine_export_max_bp",
        5_000,
    ) as i32;

    let imp = import_bp.clamp(imp_min, imp_max);
    let exp = export_bp.clamp(exp_min, exp_max);
    let imp_bucket = classify_tariff_bucket(world, imp);
    let exp_bucket = classify_tariff_bucket(world, exp);
    let polity = world
        .polities
        .get_mut(polity_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到政权: {polity_id}")))?;
    polity.fiscal.tariffs.insert(
        res.to_string(),
        ResourceTariffConfig {
            import_policy: imp_bucket,
            export_policy: exp_bucket,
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
        resource_zh_with_data(world.data(), res),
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
pub fn jit_quote_material_line_with_budget(
    world: &WorldV2,
    corp_id: &str,
    res: &str,
    need: Milli,
    channel_pref: JitProcurementChannel,
    lien_contract_id: Option<&str>,
    remaining_subsidy_budget: &mut Milli,
) -> MaterialQuoteLineV2 {
    jit_quote_material_line_inner(
        world,
        corp_id,
        res,
        need,
        channel_pref,
        lien_contract_id,
        remaining_subsidy_budget,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
fn jit_quote_material_line_inner(
    world: &WorldV2,
    corp_id: &str,
    res: &str,
    need: Milli,
    channel_pref: JitProcurementChannel,
    lien_contract_id: Option<&str>,
    remaining_subsidy_budget: &mut Milli,
    cached_partners: Option<&[(String, u32)]>,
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

    // Fast path: DomesticOnly NEVER queries foreign partners, tariffs, or import quotes (100% bit-exact)!
    if channel_pref == JitProcurementChannel::DomesticOnly {
        return MaterialQuoteLineV2 {
            resource_id: res.to_string(),
            required_qty: need,
            concession_credit_qty: credit,
            order_qty,
            channel: "domestic".to_string(),
            unit_price: p_dom,
            tariff_or_subsidy_total: Milli::ZERO,
            subtotal: dom_total,
            embargo_blocked: false,
            note: "国内 0 税即时订货".to_string(),
        };
    }

    let tariff_cfg = world
        .polities
        .get(&host_pid)
        .and_then(|p| p.fiscal.tariffs.get(res))
        .cloned()
        .unwrap_or_default();
    let owned_partners;
    let partners: &[(String, u32)] = match cached_partners {
        Some(ps) => ps,
        None => {
            owned_partners = open_market_partners_with_hops(world, &host_pid);
            &owned_partners
        }
    };
    let disconnected = partners.is_empty();
    let intl_embargoed = tariff_cfg.import_embargo || disconnected;

    let (landed, raw_tariff_unit, ship_unit) =
        effective_import_quote_with_partners(world, &host_pid, res, partners);
    let p_intl = (landed - ship_unit - raw_tariff_unit).max(Milli(1));
    let (smug_keep_bp, _, _) = smuggling_posture_params(world, &host_pid, smug_lvl);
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
            note: if disconnected && !tariff_cfg.import_embargo {
                "无可通航的贸易伙伴".into()
            } else {
                format!(
                    "帝国海关已对{}实施硬进口禁运（不可绕过）",
                    resource_zh_with_data(world.data(), res)
                )
            },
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
    jit_quote_materials_batch_with_plan_ctx(
        world,
        corp_id,
        demands,
        channel_pref,
        lien_contract_id,
        None,
    )
}

pub(in crate::v2) fn jit_quote_materials_batch_with_plan_ctx(
    world: &WorldV2,
    corp_id: &str,
    demands: &BTreeMap<String, Milli>,
    channel_pref: JitProcurementChannel,
    lien_contract_id: Option<&str>,
    pre_plan_ctx: Option<&super::mobilization::OwnedDomesticPlanCtx>,
) -> Result<(Vec<MaterialQuoteLineV2>, Milli, Milli), CoreError> {
    let host_pid = world
        .corps
        .get(corp_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到公司: {corp_id}")))?
        .host_polity_id
        .clone();
    let mut space = match pre_plan_ctx {
        Some(ctx) => ctx.free_space,
        None => super::mobilization::free(world, &host_pid),
    };
    let mut remaining_subsidy_budget = world.ledger.balance(&AccountId::Polity(host_pid.clone()));
    let mut lines = Vec::new();
    let mut total_cash_due = Milli::ZERO;
    let mut net_tariff_total = Milli::ZERO;
    if demands.values().all(|q| q.raw() <= 0) {
        return Ok((lines, total_cash_due, net_tariff_total));
    }
    let owned_partners;
    let partners_with_hops: &[(String, u32)] = if channel_pref == JitProcurementChannel::DomesticOnly
    {
        &[]
    } else if let Some(ctx) = pre_plan_ctx {
        &ctx.open_partners_with_hops
    } else {
        owned_partners = open_market_partners_with_hops(world, &host_pid);
        &owned_partners
    };
    let hq_sys = world.corps[corp_id].hq_system_id.as_str();
    let mut plan_ctx: Option<super::mobilization::DomesticPlanCtx<'_>> =
        pre_plan_ctx.map(|owned| super::mobilization::DomesticPlanCtx::from_owned(world, owned));
    for (res, &need) in demands {
        if need.raw() <= 0 {
            continue;
        }
        let subsidy_before = remaining_subsidy_budget;
        let mut line = jit_quote_material_line_inner(
            world,
            corp_id,
            res,
            need,
            channel_pref,
            lien_contract_id,
            &mut remaining_subsidy_budget,
            Some(partners_with_hops),
        );
        let ctx_ref = if line.order_qty.raw() > 0 && line.channel != "blocked" {
            Some(plan_ctx.get_or_insert_with(|| {
                super::mobilization::DomesticPlanCtx::build(world, &host_pid, hq_sys)
            }) as &super::mobilization::DomesticPlanCtx<'_>)
        } else {
            None
        };
        let mut next = space;
        match super::mobilization::plan_with_ctx(world, &host_pid, hq_sys, &line, &mut next, ctx_ref)
        {
            Ok(_) => space = next,
            Err(note) => {
                if channel_pref == JitProcurementChannel::AutoCheapest
                    && line.channel == "international"
                {
                    let mut dom_budget = subsidy_before;
                    let dom_line = jit_quote_material_line_inner(
                        world,
                        corp_id,
                        res,
                        need,
                        JitProcurementChannel::DomesticOnly,
                        lien_contract_id,
                        &mut dom_budget,
                        Some(partners_with_hops),
                    );
                    let dom_ctx_ref =
                        if dom_line.order_qty.raw() > 0 && dom_line.channel != "blocked" {
                            Some(plan_ctx.get_or_insert_with(|| {
                                super::mobilization::DomesticPlanCtx::build(
                                    world, &host_pid, hq_sys,
                                )
                            }) as &super::mobilization::DomesticPlanCtx<'_>)
                        } else {
                            None
                        };
                    let mut dom_next = space;
                    if super::mobilization::plan_with_ctx(
                        world,
                        &host_pid,
                        hq_sys,
                        &dom_line,
                        &mut dom_next,
                        dom_ctx_ref,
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

/// Pre-validate that every quoted JIT material line is unblocked and passes mobilization freight capacity
/// BEFORE any caller collects repair/refit service fees (`B3` atomicity guard).
pub fn ensure_jit_quote_lines_executable(
    world: &WorldV2,
    corp_id: &str,
    lines: &[MaterialQuoteLineV2],
) -> Result<(), CoreError> {
    let rules_data = world.data_arc();
    let corp = world
        .corps
        .get(corp_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到公司: {corp_id}")))?;
    for line in lines {
        if line.channel == "blocked" {
            return Err(CoreError::InvalidAction(format!(
                "即时订货受阻（{}）：{}",
                resource_zh_with_data(&rules_data, &line.resource_id),
                line.note
            )));
        }
    }
    let mut space = super::mobilization::free(world, &corp.host_polity_id);
    let mut plan_ctx: Option<super::mobilization::DomesticPlanCtx<'_>> = None;
    for l in lines {
        let ctx_ref = if l.order_qty.raw() > 0 && l.channel != "blocked" {
            Some(plan_ctx.get_or_insert_with(|| {
                super::mobilization::DomesticPlanCtx::build(
                    world,
                    &corp.host_polity_id,
                    &corp.hq_system_id,
                )
            }) as &super::mobilization::DomesticPlanCtx<'_>)
        } else {
            None
        };
        super::mobilization::plan_with_ctx(
            world,
            &corp.host_polity_id,
            &corp.hq_system_id,
            l,
            &mut space,
            ctx_ref,
        )
            .map_err(CoreError::InvalidAction)?;
    }
    Ok(())
}

/// Atomically execute Just-In-Time (JIT) material procurement at live market prices upon build/test confirmation.
pub fn jit_procure_materials(
    world: &mut WorldV2,
    corp_id: &str,
    demands: &BTreeMap<String, Milli>,
    channel_pref: JitProcurementChannel,
    lien_contract_id: Option<&str>,
    reason_prefix: &str,
) -> Result<(Milli, Milli, Vec<MaterialQuoteLineV2>), CoreError> {
    let (paid, tariff, lines, _) = settle_jit(
        world,
        corp_id,
        demands,
        channel_pref,
        lien_contract_id,
        reason_prefix,
        JitUse::Consume,
    )?;
    Ok((paid, tariff, lines))
}

#[path = "reserved_inputs.rs"]
mod reserved_inputs;
pub(super) use reserved_inputs::{commit_inputs, reserve_inputs, return_inputs, ReservedInputs};

pub(super) enum JitUse {
    Reserve(String),
    Consume,
    #[allow(dead_code)]
    Stage,
}

pub(super) fn settle_jit(
    world: &mut WorldV2,
    corp_id: &str,
    demands: &BTreeMap<String, Milli>,
    channel_pref: JitProcurementChannel,
    lien_contract_id: Option<&str>,
    reason_prefix: &str,
    usage: JitUse,
) -> Result<(Milli, Milli, Vec<MaterialQuoteLineV2>, Milli), CoreError> {
    let rules_data = world.data_arc();
    let rules_luts = world.runtime_luts.clone();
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

    for line in &lines {
        if line.channel == "blocked" {
            return Err(CoreError::InvalidAction(format!(
                "即时订货受阻（{}）：{}",
                resource_zh_with_data(&rules_data, &line.resource_id),
                line.note
            )));
        }
    }

    let mut space = super::mobilization::free(world, &host_pid);
    let mut manifests = BTreeMap::new();
    for l in &lines {
        manifests.insert(
            l.resource_id.clone(),
            super::mobilization::plan(world, &host_pid, &hq_sys, l, &mut space)
                .map_err(CoreError::InvalidAction)?,
        );
    }

    let owner = OwnerId::Corp(corp_id.to_string());
    let hq_loc = LocationId::System(hq_sys.clone());
    let mut stock_removals: Vec<(String, Option<String>, Milli)> = Vec::new();
    for line in &lines {
        if line.concession_credit_qty.raw() > 0 {
            let mut rem = line.concession_credit_qty;
            if let Some(cid) = lien_contract_id {
                let cid_owned = cid.to_string();
                let lhave = world.assets.stock(
                    &owner,
                    &hq_loc,
                    &ItemKey::resource(&line.resource_id),
                    Some(&cid_owned),
                );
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
                        resource_zh_with_data(&rules_data, &line.resource_id)
                    )));
                }
                stock_removals.push((line.resource_id.clone(), None, rem));
            }
        }
    }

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

    let (_, smug_heat_per_leg, max_smug_heat) = smuggling_posture_params(world, &host_pid, smug_lvl);
    let hop_days = freight_days_per_hop(world);
    let mut postings: Vec<Posting> = Vec::new();
    let mut net_tariff_total = Milli::ZERO;
    let mut total_paid = Milli::ZERO;
    let mut heat_gain: u32 = 0;

    for line in &lines {
        if line.order_qty.raw() <= 0 {
            continue;
        }
        if line.channel == "domestic" {
            let loads = &manifests[&line.resource_id];
            let mut allocated = Milli::ZERO;
            for (i, load) in loads.iter().enumerate() {
                let value = if i + 1 == loads.len() {
                    line.subtotal - allocated
                } else {
                    Milli(
                        (line.subtotal.raw() as i128 * load.qty.raw() as i128
                            / line.order_qty.raw() as i128) as i64,
                    )
                };
                allocated += value;
                let freight = mul_milli(
                    load.qty,
                    route_cost(world, &host_pid, (load.days / hop_days) as u32),
                )
                .min(value);
                let value = value - freight;
                if freight > Milli::ZERO {
                    postings.push(Posting {
                        from: corp_acc.clone(),
                        to: super::haulers::account(&host_pid),
                        amount: freight,
                        reason: format!("国内订货运费 {}", line.resource_id),
                        external_kind: None,
                    });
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
                (
                    corp_acc.clone(),
                    super::haulers::account(&host_pid),
                    freight,
                    "运费",
                ),
                (corp_acc.clone(), pol_acc.clone(), tariff, "进口关税"),
            ] {
                if value > Milli::ZERO {
                    postings.push(Posting {
                        from,
                        to,
                        amount: value,
                        reason: format!("{reason_prefix}·{reason} {}", line.resource_id),
                        external_kind: None,
                    });
                }
            }
            net_tariff_total += line.tariff_or_subsidy_total;
            total_paid += line.subtotal;
            if tariff.raw() > 0 && smug_heat_per_leg > 0 {
                heat_gain = heat_gain.saturating_add(smug_heat_per_leg);
            }
        }
    }

    let mut reserved = if let JitUse::Reserve(id) = &usage {
        Some(ReservedInputs::lock(world,id,corp_id,&host_pid,total_paid,postings)?)
    } else {
        world.ledger.commit_batch(postings)?;
        None
    };
    let mut used_cost = Milli::ZERO;
    match &usage {
        JitUse::Consume | JitUse::Reserve(_) => {
            for (res_id, lien_opt, qty) in stock_removals {
                let basis = world.assets.take_costed_stock(
                    &owner,&hq_loc,&ItemKey::resource(&res_id),lien_opt.as_ref(),qty)?;
                used_cost += basis;
                if let Some(r)=&mut reserved {r.own.push((res_id,qty,basis));}
            }
        }
        JitUse::Stage => {
            for line in &lines {
                if line.order_qty > Milli::ZERO {
                    world.assets.add_costed_stock(
                        owner.clone(),
                        hq_loc.clone(),
                        ItemKey::resource(&line.resource_id),
                        lien_contract_id.map(str::to_owned),
                        line.order_qty,
                        line.subtotal,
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
            if let Some(r)=&mut reserved {
                r.demand.push((line.channel=="domestic",line.resource_id.clone(),line.order_qty));
                for load in &manifests[&line.resource_id] {
                    if load.days>0 {r.trips.push((world.clock.day+load.days,load.qty));}
                }
            }
            if line.channel == "domestic" {
                if let Some(dm) = world.markets.domestic.get_mut(&host_pid) {
                    *dm.monthly_demand
                        .entry(line.resource_id.clone())
                        .or_insert(Milli::ZERO) += line.order_qty;
                }
                let loads = &manifests[&line.resource_id];
                let mut allocated = Milli::ZERO;
                for (i, load) in loads.iter().enumerate() {
                    super::mobilization::reserve(world, &host_pid, load.qty, load.days);
                    let value = if i + 1 == loads.len() {
                        line.subtotal - allocated
                    } else {
                        Milli(
                            (line.subtotal.raw() as i128 * load.qty.raw() as i128
                                / line.order_qty.raw() as i128) as i64,
                        )
                    };
                    allocated += value;
                    let freight = mul_milli(
                        load.qty,
                        route_cost(world, &host_pid, (load.days / hop_days) as u32),
                    )
                    .min(value);
                    let value = value - freight;
                    if let Some(pid) = &load.planet {
                        let sec =
                            crate::v2::corporate_market::sector_for_commodity_with_bundle(&rules_data, rules_luts.as_deref(), &line.resource_id).unwrap();
                        let f = world
                            .galaxy
                            .planets
                            .get_mut(pid)
                            .unwrap()
                            .dev
                            .firms
                            .get_mut(&sec)
                            .unwrap();
                        *f.output_inventory.get_mut(&line.resource_id).unwrap() -= load.qty;
                        let cogs = mul_milli(
                            load.qty,
                            f.inventory_unit_cost
                                .get(&line.resource_id)
                                .copied()
                                .unwrap_or_default(),
                        );
                        if let Some(r)=&mut reserved {
                            r.firms.push((pid.clone(),sec,line.resource_id.clone(),load.qty,value,cogs));
                        }
                        let sale = world
                            .ledger
                            .mobilization
                            .entry(host_pid.clone())
                            .or_default()
                            .pending_sales
                            .entry(f.id.clone())
                            .or_default();
                        sale.0 += load.qty;
                        sale.1 += value;
                        sale.2 += cogs;
                        f.cash = world.ledger.balance(&load.seller);
                    } else {
                        if let Some(r)=&mut reserved {
                            r.markets.push((host_pid.clone(),cap_sys.clone(),line.resource_id.clone(),load.qty));
                        }
                        world.assets.remove_stock(
                            &mkt_owner,
                            &LocationId::System(cap_sys.clone()),
                            &ItemKey::resource(&line.resource_id),
                            None,
                            load.qty,
                        )?;
                    }
                }
            } else if line.channel == "international" {
                for load in &manifests[&line.resource_id] {
                    if let AccountId::DomesticCorpPool(partner) = &load.seller {
                        if let Some(r)=&mut reserved {
                            r.markets.push((partner.clone(),world.polities[partner].capital_system_id.clone(),line.resource_id.clone(),load.qty));
                        }
                        world.assets.remove_stock(
                            &OwnerId::Market(partner.clone()),
                            &LocationId::System(world.polities[partner].capital_system_id.clone()),
                            &ItemKey::resource(&line.resource_id),
                            None,
                            load.qty,
                        )?;
                    }
                    super::mobilization::reserve(world, &host_pid, load.qty, load.days);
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
            let before=corp.smuggling_heat_bp;
            corp.smuggling_heat_bp = corp.smuggling_heat_bp.saturating_add(heat_gain).min(max_smug_heat);
            if let Some(r)=&mut reserved {r.heat=corp.smuggling_heat_bp.saturating_sub(before);}
        }
    }

    if let (JitUse::Reserve(id),Some(mut r))=(usage,reserved){
        r.tariff=net_tariff_total;
        world.ledger.reserved_inputs.insert(id,r);
    }
    Ok((total_paid, net_tariff_total, lines, used_cost))
}

fn import_gap(w: &WorldV2, id: &str, res: &str) -> Milli {
    let Some(book) = w.markets.domestic.get(id) else {
        return Milli::ZERO;
    };
    let demand = book.last_monthly_demand.get(res).copied().unwrap_or_default();
    let stock = w.assets.stock(
        &OwnerId::Market(id.into()),
        &LocationId::System(w.polities[id].capital_system_id.clone()),
        &ItemKey::resource(res),
        None,
    );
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
    let explicit_partner = market_norm.strip_prefix("partner:").map(str::to_string);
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
    if !is_known_resource_with_data(world.data(), res)
        && !world.markets.international.base_prices.contains_key(res)
    {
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
    let data_arc = world.data_arc();

    if market_norm == "domestic" {
        let price = domestic_price(world, &host_pid, res);
        let gross = mul_milli(qty, price).max(Milli(1));

        if side == "buy" {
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
                    resource_zh_with_data(&data_arc, res)
                )));
            }
            world.assets.add_costed_stock(
                corp_owner,
                hq_loc,
                item,
                None,
                fill.qty_filled,
                fill.total_spent,
            )?;
            let book = world
                .markets
                .domestic
                .entry(host_pid.clone())
                .or_insert_with(|| make_market_book_with_data(&data_arc));
            *book
                .monthly_demand
                .entry(res.to_string())
                .or_insert(Milli::ZERO) += fill.qty_filled;
            if let Some(corp) = world.corps.get_mut(corp_id) {
                corp.monthly_cogs_acc += fill.total_spent;
            }
            return Ok(format!(
                "国内市场向各星实体企业买入「{}」{} 单位（零关税），支付 {} 信用币",
                resource_zh_with_data(&data_arc, res),
                fmt_milli(fill.qty_filled),
                fmt_milli(fill.total_spent)
            ));
        } else {
            let have = world.assets.total_owner_stock(&corp_owner, res);
            if have.raw() < qty.raw() {
                return Err(CoreError::InvalidAction(format!(
                    "公司库存不足：{} 仅有 {}，欲售 {}",
                    resource_zh_with_data(&data_arc, res),
                    fmt_milli(have),
                    fmt_milli(qty)
                )));
            }
            let pool_bal = world.ledger.balance(&corp_pool_acc);
            let from_pool = gross.min(pool_bal);
            let rem = gross - from_pool;
            let res_label = resource_zh_with_data(&data_arc, res);
            let mut postings = Vec::new();
            if from_pool.raw() > 0 {
                postings.push(Posting {
                    from: corp_pool_acc,
                    to: corp_acc.clone(),
                    amount: from_pool,
                    reason: format!("国内产业市场出售 {res_label} x{}", fmt_milli(qty)),
                    external_kind: None,
                });
            }
            if rem.raw() > 0 {
                postings.push(Posting {
                    from: hh_acc,
                    to: corp_acc.clone(),
                    amount: rem,
                    reason: format!("国内市场居民承接 {res_label} x{}", fmt_milli(qty)),
                    external_kind: None,
                });
            }
            world.ledger.commit_batch(postings)?;
            world
                .assets
                .consume_any_location(&corp_owner, &hq_loc, &item, qty)?;
            world.assets.add_stock(mkt_owner, cap_loc, item, None, qty)?;
            let book = world
                .markets
                .domestic
                .entry(host_pid.clone())
                .or_insert_with(|| make_market_book_with_data(&data_arc));
            *book
                .monthly_supply
                .entry(res.to_string())
                .or_insert(Milli::ZERO) += qty;
            if let Some(corp) = world.corps.get_mut(corp_id) {
                corp.monthly_revenue_acc += gross;
            }
            return Ok(format!(
                "国内市场售出「{res_label}」{} 单位（零关税），实收 {} 信用币",
                fmt_milli(qty),
                fmt_milli(gross)
            ));
        }
    }

    let partners = open_market_partners_with_hops(world, &host_pid);
    if partners.is_empty() {
        return Err(CoreError::InvalidAction(
            "星际市场尚未开启：请先在星图探明并接触其他非交战文明且保持超空间航道畅通后即可进行跨星际贸易！".into(),
        ));
    }
    let (partner_pid, hops) = if let Some(req_p) = explicit_partner {
        partners
            .iter()
            .find(|(p, _)| p.as_str() == req_p.as_str())
            .cloned()
            .ok_or_else(|| {
                CoreError::InvalidAction(format!(
                    "尚未与文明 {req_p} 相遇建交或当前处于交战/航道受阻状态，暂无法跨国交易"
                ))
            })?
    } else if side == "buy" {
        partners
            .iter()
            .filter(|(p, _)| {
                world.assets.stock(
                    &OwnerId::Market(p.clone()),
                    &LocationId::System(world.polities[p].capital_system_id.clone()),
                    &item,
                    None,
                ) >= qty
            })
            .min_by_key(|(p, h)| {
                partner_import_quote_with_cached_hops(world, &host_pid, p, res, Some(Some(*h)))
                    .0
                    .raw()
            })
            .cloned()
            .ok_or_else(|| CoreError::InvalidAction("贸易伙伴实际库存不足".into()))?
    } else {
        partners
            .iter()
            .filter(|(p, _)| {
                import_gap(world, p, res) >= qty
                    && world
                        .ledger
                        .balance(&AccountId::DomesticCorpPool(p.clone()))
                        >= mul_milli(qty, domestic_price(world, p, res))
            })
            .max_by_key(|(p, h)| {
                partner_export_quote_with_cached_hops(world, &host_pid, p, res, Some(Some(*h)))
                    .0
                    .raw()
            })
            .cloned()
            .ok_or_else(|| CoreError::InvalidAction("没有足额出资且缺货的进口商".into()))?
    };
    if qty > super::mobilization::free(world, &host_pid) {
        return Err(CoreError::InvalidAction("国际运输舱位不足".into()));
    }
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
    let res_label = resource_zh_with_data(&data_arc, res);
    if side == "buy" && tariff_cfg.import_embargo {
        return Err(CoreError::InvalidAction(format!(
            "帝国海关已对「{res_label}」实施硬进口禁运，不可绕过（请转向国内市场）",
        )));
    }
    if side == "sell" && tariff_cfg.export_embargo {
        return Err(CoreError::InvalidAction(format!(
            "帝国海关已对「{res_label}」实施硬出口禁令，仅限国内市场流通",
        )));
    }

    let p_partner = domestic_price(world, &partner_pid, res);
    let (smug_keep_bp, smug_heat_add, max_smug_heat) = smuggling_posture_params(world, &host_pid, smug_lvl);
    let hop_days = freight_days_per_hop(world);

    if side == "buy" {
        let (_total_unit, tariff_unit_signed, shipping_unit) =
            partner_import_quote_with_cached_hops(world, &host_pid, &partner_pid, res, Some(Some(hops)));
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
                    reason: format!("进口补贴 {res_label} x{}", fmt_milli(qty)),
                    external_kind: None,
                });
                net_tariff_polity = -sub_actual;
            }
            postings.push(Posting {
                from: corp_acc.clone(),
                to: partner_pool_acc,
                amount: partner_leg - ship_total,
                reason: format!("从「{partner_name}」星际进口 {res_label} x{}", fmt_milli(qty)),
                external_kind: None,
            });
        } else {
            postings.push(Posting {
                from: corp_acc.clone(),
                to: partner_pool_acc,
                amount: partner_leg - ship_total,
                reason: format!("从「{partner_name}」星际进口 {res_label} x{}", fmt_milli(qty)),
                external_kind: None,
            });
            if tariff_total.raw() > 0 {
                postings.push(Posting {
                    from: corp_acc.clone(),
                    to: polity_acc,
                    amount: tariff_total,
                    reason: format!("星际进口关税 {res_label} x{}", fmt_milli(qty)),
                    external_kind: None,
                });
                net_tariff_polity = tariff_total;
            }
        }
        postings.push(Posting {
            from: corp_acc,
            to: super::haulers::account(&host_pid),
            amount: ship_total,
            reason: format!("进口运费 {res}"),
            external_kind: None,
        });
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
                corp.smuggling_heat_bp = corp
                    .smuggling_heat_bp
                    .saturating_add(smug_heat_add)
                    .min(max_smug_heat);
            }
        }
        if let Some(polity) = world.polities.get_mut(&host_pid) {
            polity.current_month_tariff_acc += net_tariff_polity;
            polity.last_monthly_tariff_revenue = polity.current_month_tariff_acc;
            if net_tariff_polity.raw() < 0 {
                polity.last_monthly_expense += Milli(-net_tariff_polity.raw());
            }
        }
        super::mobilization::reserve(world, &host_pid, qty, u64::from(hops) * hop_days);
        Ok(format!(
            "从「{partner_name}」星际进口「{res_label}」{} 单位：货款+运费 {}，关税/补贴 {}，净支出 {}",
            fmt_milli(qty),
            fmt_milli(partner_leg),
            fmt_milli(net_tariff_polity),
            fmt_milli(net_corp_cost)
        ))
    } else {
        let have = world.assets.total_owner_stock(&corp_owner, res);
        if have.raw() < qty.raw() {
            return Err(CoreError::InvalidAction(format!(
                "公司库存不足：{res_label} 仅有 {}，欲出口 {}",
                fmt_milli(have),
                fmt_milli(qty)
            )));
        }
        let (_net_unit, tariff_unit_signed, shipping_unit) =
            partner_export_quote_with_cached_hops(world, &host_pid, &partner_pid, res, Some(Some(hops)));
        let gross_partner = mul_milli(qty, p_partner);
        let ship_total = mul_milli(qty, shipping_unit);
        if gross_partner <= ship_total || import_gap(world, &partner_pid, res) < qty {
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
            Posting {
                from: partner_pool_acc.clone(),
                to: corp_acc.clone(),
                amount: partner_proceeds,
                reason: format!("向「{partner_name}」出口 {res}"),
                external_kind: None,
            },
            Posting {
                from: partner_pool_acc,
                to: super::haulers::account(&host_pid),
                amount: ship_total,
                reason: format!("出口运费 {res}"),
                external_kind: None,
            },
        ];
        let mut net_tariff_polity = Milli::ZERO;
        if tariff_total.raw() > 0 {
            let tax = tariff_total.min(partner_proceeds);
            if tax.raw() > 0 {
                postings.push(Posting {
                    from: corp_acc,
                    to: polity_acc,
                    amount: tax,
                    reason: format!("星际出口关税 {res_label} x{}", fmt_milli(qty)),
                    external_kind: None,
                });
                net_tariff_polity = tax;
            }
        } else if tariff_total.raw() < 0 {
            let rebate_want = Milli(-tariff_total.raw());
            let rebate_actual = rebate_want.min(world.ledger.balance(&polity_acc));
            if rebate_actual.raw() > 0 {
                postings.push(Posting {
                    from: polity_acc,
                    to: corp_acc,
                    amount: rebate_actual,
                    reason: format!("星际出口退税补贴 {res_label} x{}", fmt_milli(qty)),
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
                corp.smuggling_heat_bp = corp
                    .smuggling_heat_bp
                    .saturating_add(smug_heat_add)
                    .min(max_smug_heat);
            }
        }
        if let Some(polity) = world.polities.get_mut(&host_pid) {
            polity.current_month_tariff_acc += net_tariff_polity;
            polity.last_monthly_tariff_revenue = polity.current_month_tariff_acc;
            if net_tariff_polity.raw() < 0 {
                polity.last_monthly_expense += Milli(-net_tariff_polity.raw());
            }
        }
        super::mobilization::reserve(world, &host_pid, qty, u64::from(hops) * hop_days);
        Ok(format!(
            "向「{partner_name}」星际出口「{res_label}」{} 单位：毛外汇 {}，关税/退税 {}，净入账 {}",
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
    domestic_hops: Option<u32>,
    depot_hops: Option<u32>,
    deposits: Vec<DepositRoutingPlan>,
}

/// Monthly settlement of state-operated planetary deposits and 3-way routing.
pub fn settle_planetary_routing_and_production(
    world: &mut WorldV2,
) -> Result<Vec<String>, CoreError> {
    let mut active_polity_set: BTreeSet<String> = BTreeSet::new();
    let planet_ids: Vec<String> = world
        .galaxy
        .planets
        .iter()
        .filter_map(|(pid, p)| {
            if p.stage == ColonizationStage::Operational {
                if let Some(ref own) = p.owner_polity {
                    active_polity_set.insert(own.clone());
                    return Some(pid.clone());
                }
            }
            None
        })
        .collect();
    let active_polities: Vec<String> = active_polity_set.into_iter().collect();
    let polity_route_entries: Vec<(String, BTreeSet<String>, Vec<(String, u32, Milli)>)> = {
        let world_ref: &WorldV2 = &*world;
        let build_pol = |pid: &String| {
            let enemies = super::corporate_market::compute_hostile_systems_for_polity(world_ref, pid);
            let partners: Vec<(String, u32, Milli)> =
                open_market_partners_with_hops_using_enemies(world_ref, pid, Some(&enemies))
                    .into_iter()
                    .map(|(p, h)| {
                        let ship = route_cost(world_ref, pid, h);
                        (p, h, ship)
                    })
                    .collect();
            (pid.clone(), enemies, partners)
        };
        if active_polities.len() >= 2 {
            crate::v2::daily_pool::daily_par_map(&active_polities, build_pol)
        } else {
            active_polities.iter().map(build_pol).collect()
        }
    };
    let mut hostile_by_polity: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut open_partners_by_polity: BTreeMap<String, Vec<(String, u32, Milli)>> = BTreeMap::new();
    for (pid, enemies, partners) in polity_route_entries {
        hostile_by_polity.insert(pid.clone(), enemies);
        open_partners_by_polity.insert(pid, partners);
    }
    let state_eff_bp = i128::from(vic3_rule_i64(
        world,
        "/vic3_daily/state_extraction/state_extraction_eff_bp",
        "/economy/macro_and_sectors/state_extraction/state_extraction_eff_bp",
        7_800,
    ));
    let stab_min_bp = vic3_rule_i64(
        world,
        "/vic3_daily/state_extraction/stability_min_bp",
        "/economy/macro_and_sectors/state_extraction/stability_min_bp",
        1_000,
    ) as i32;
    let stab_max_bp = vic3_rule_i64(
        world,
        "/vic3_daily/state_extraction/stability_max_bp",
        "/economy/macro_and_sectors/state_extraction/stability_max_bp",
        10_000,
    ) as i32;
    let infra_min_bp = vic3_rule_i64(
        world,
        "/vic3_daily/state_extraction/infra_min_bp",
        "/economy/macro_and_sectors/state_extraction/infra_min_bp",
        5_000,
    ) as u32;
    let infra_max_bp = vic3_rule_i64(
        world,
        "/vic3_daily/state_extraction/infra_max_bp",
        "/economy/macro_and_sectors/state_extraction/infra_max_bp",
        25_000,
    ) as u32;
    let blockaded_mult_bp = i128::from(vic3_rule_i64(
        world,
        "/vic3_daily/state_extraction/blockaded_extraction_mult_bp",
        "/economy/macro_and_sectors/state_extraction/blockaded_extraction_mult_bp",
        5_000,
    ));
    let hop_days = freight_days_per_hop(world);

    const PAR_PLANET_THRESHOLD: usize = 4;
    let plan_planet = |planet_id: &String| {
        let planet = world.galaxy.planets.get(planet_id)?;
        if planet.stage != ColonizationStage::Operational {
            return None;
        }
        let pid = planet.owner_polity.as_ref()?;
        let polity = world.polities.get(pid)?;
        let cap_sys_id = polity.capital_system_id.clone();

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
                .map(|s| s.owner_polity.as_deref() == Some(pid.as_str()) && s.occupied_by.is_none())
                .unwrap_or(false);
        if !depot_valid {
            routing.depot_system_id = cap_sys_id.clone();
        }

        let mut eff_store_bp = routing.store_depot_bp as i64;
        let eff_dom_bp = routing.sell_domestic_bp as i64;
        let mut eff_intl_bp = routing.export_intl_bp as i64;
        if blockaded {
            eff_store_bp += eff_intl_bp;
            eff_intl_bp = 0;
        }

        let stability_bp = planet.stability_bp.clamp(stab_min_bp, stab_max_bp) as i128;
        let infra_score_bp = planet.infra_score_bp.clamp(infra_min_bp, infra_max_bp) as i128;
        let blockade_bp: i128 = if blockaded { blockaded_mult_bp } else { 10_000 };

        let has_open_intl = open_partners_by_polity
            .get(pid)
            .is_some_and(|ps| !ps.is_empty());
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
            let state_cap_raw = ((dep.base_capacity.raw() as i128)
                * (dep.infra_level.max(1) as i128)
                * state_eff_bp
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
            let exp_embargo = polity
                .fiscal
                .tariffs
                .get(&dep.resource_id)
                .map(|t| t.export_embargo)
                .unwrap_or(false);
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

        let (domestic_hops, depot_hops) = if dep_plans.is_empty() {
            (None, None)
        } else {
            let domestic = match hostile_by_polity.get(pid) {
                Some(enemies) => super::corporate_market::system_hop_distance_with_enemies(
                    world,
                    pid,
                    &planet.system_id,
                    &cap_sys_id,
                    enemies,
                ),
                None => super::corporate_market::system_hop_distance(
                    world,
                    pid,
                    &planet.system_id,
                    &cap_sys_id,
                ),
            };
            let depot = if routing.depot_system_id == cap_sys_id {
                domestic
            } else {
                match hostile_by_polity.get(pid) {
                    Some(enemies) => super::corporate_market::system_hop_distance_with_enemies(
                        world,
                        pid,
                        &planet.system_id,
                        &routing.depot_system_id,
                        enemies,
                    ),
                    None => super::corporate_market::system_hop_distance(
                        world,
                        pid,
                        &planet.system_id,
                        &routing.depot_system_id,
                    ),
                }
            };
            (domestic, depot)
        };

        Some(PlanetRoutingPlan {
            planet_id: planet.id.clone(),
            polity_id: pid.clone(),
            cap_sys_id,
            depot_system_id: routing.depot_system_id,
            domestic_hops,
            depot_hops,
            deposits: dep_plans,
        })
    };
    let mut plans: Vec<PlanetRoutingPlan> = if planet_ids.len() >= PAR_PLANET_THRESHOLD {
        crate::v2::daily_pool::daily_par_filter_map(&planet_ids, plan_planet)
    } else {
        planet_ids.iter().filter_map(plan_planet).collect()
    };

    plans.sort_by(|a, b| a.planet_id.cmp(&b.planet_id));

    let data_arc = world.data_arc();
    let logs = Vec::new();
    for plan in plans {
        let domestic = plan.domestic_hops;
        let depot = plan.depot_hops;
        let partners_slice = open_partners_by_polity
            .get(&plan.polity_id)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        for mut dp in plan.deposits {
            let id = &plan.polity_id;
            let buyer = partners_slice
                .iter()
                .filter_map(|(p, hops, shipping)| {
                    let price = domestic_price(world, p, &dp.resource_id);
                    let funds = world.ledger.balance(&AccountId::DomesticCorpPool(p.clone()));
                    if price <= *shipping {
                        return None;
                    }
                    let affordable =
                        Milli(super::corporate_market::mul_div_floor(funds.raw(), 1000, price.raw()))
                            .min(import_gap(world, p, &dp.resource_id));
                    (price > *shipping && affordable > Milli::ZERO)
                        .then_some((p.clone(), *hops, price, *shipping, affordable))
                })
                .max_by_key(|(_, _, price, shipping, _)| *price - *shipping);
            let foreign = buyer.as_ref().map(|(_, hops, _, _, affordable)| {
                dp.q_intl = dp.q_intl.min(*affordable);
                *hops
            });
            for (q, route) in [
                (&mut dp.q_dom, domestic),
                (&mut dp.q_store, depot),
                (&mut dp.q_intl, domestic.zip(foreign).map(|(a, b)| a + b)),
            ] {
                match route {
                    None => *q = Milli::ZERO,
                    Some(0) => (),
                    Some(h) => {
                        *q = (*q).min(super::mobilization::free(world, id));
                        super::mobilization::reserve(world, id, *q, u64::from(h) * hop_days);
                    }
                }
            }
            dp.q = dp.q_dom + dp.q_store + dp.q_intl;
            if let Some(dep) = world.galaxy.deposits.get_mut(&dp.deposit_id) {
                dep.remaining_reserve = (dep.remaining_reserve - dp.q).max(Milli::ZERO);
            }
            let item = ItemKey::resource(&dp.resource_id);

            if dp.q_store.raw() > 0 {
                world.assets.add_stock(
                    OwnerId::Polity(plan.polity_id.clone()),
                    LocationId::Depot(plan.depot_system_id.clone()),
                    item.clone(),
                    None,
                    dp.q_store,
                )?;
            }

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
                    .or_insert_with(|| make_market_book_with_data(&data_arc));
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

            if let Some((partner, _, price, shipping, _)) = buyer.filter(|_| dp.q_intl > Milli::ZERO)
            {
                let gross = mul_milli(dp.q_intl, price);
                let freight = mul_milli(dp.q_intl, shipping);
                let payer = AccountId::DomesticCorpPool(partner.clone());
                world.ledger.commit_batch(vec![
                    Posting {
                        from: payer.clone(),
                        to: AccountId::Polity(id.clone()),
                        amount: gross - freight,
                        reason: format!("官营出口 {}", dp.resource_id),
                        external_kind: None,
                    },
                    Posting {
                        from: payer,
                        to: super::haulers::account(id),
                        amount: freight,
                        reason: format!("官营出口运费 {}", dp.resource_id),
                        external_kind: None,
                    },
                ])?;
                world.assets.add_stock(
                    OwnerId::Market(partner.clone()),
                    LocationId::System(world.polities[&partner].capital_system_id.clone()),
                    ItemKey::resource(&dp.resource_id),
                    None,
                    dp.q_intl,
                )?;
                *world
                    .markets
                    .international
                    .monthly_supply
                    .entry(dp.resource_id.clone())
                    .or_default() += dp.q_intl;
            }
        }
    }

    Ok(logs)
}

/// Clear a single `MarketBook` via `scripts/v2/economy/macro_and_market.lua::clear_market_book`
/// paired with the Lua-baked `market_price_target_1d` LUT, returning `interventions_add`.
fn clear_market_book_counted(
    book: &mut MarketBook,
    floor_bp: u32,
    ceil_bp: u32,
    market_target_lut: &sc_v2_data::ops::lut::BakedLut1D,
    data: &std::sync::Arc<sc_v2_data::types::CompiledV2Data>,
) -> Result<u32, CoreError> {
    let keys: Vec<String> = book.base_prices.keys().cloned().collect();
    let depth = data.i64_at(
        "/economy/macro_and_sectors/market_book_clearing/market_depth_milli",
        40_000,
    ) as i128;
    let hist_cap = data
        .i64_at(
            "/economy/macro_and_sectors/market_book_clearing/price_history_len",
            12,
        )
        .max(2) as usize;

    let mut items_ctx = Vec::with_capacity(keys.len());
    for res in &keys {
        let base = book
            .base_prices
            .get(res)
            .copied()
            .unwrap_or_else(|| default_base_price_with_data(data, res));
        if base.raw() <= 0 {
            continue;
        }
        let cur = book.prices.get(res).copied().unwrap_or(base);
        let raw_sup = book.monthly_supply.get(res).copied().unwrap_or(Milli::ZERO);
        let raw_dem = book.monthly_demand.get(res).copied().unwrap_or(Milli::ZERO);
        let sup = (raw_sup.raw() as i128) + depth;
        let dem = (raw_dem.raw() as i128) + depth;
        let raw_ratio_bp = ((dem * 10_000) / sup.max(1)).clamp(0, 40_000) as i64;
        let lut_ratio_bp = i64::from(market_target_lut.eval(raw_ratio_bp));

        items_ctx.push(serde_json::json!({
            "resource": res,
            "base_price_milli": base.raw(),
            "cur_price_milli": cur.raw(),
            "supply_milli": raw_sup.raw(),
            "demand_milli": raw_dem.raw(),
            "lut_ratio_bp": lut_ratio_bp,
        }));
    }

    let ctx = serde_json::json!({
        "floor_bp": floor_bp,
        "ceil_bp": ceil_bp,
        "items": items_ctx,
    });
    let val = crate::v2::policy_host::eval_data_lua_policy(
        data,
        "economy/macro_and_market.lua",
        "clear_market_book",
        &ctx,
    )?;

    let add_int = val
        .get("interventions_add")
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(0)
        .max(0) as u32;

    if let Some(arr) = val.get("items").and_then(serde_json::Value::as_array) {
        for item in arr {
            let Some(res) = item.get("resource").and_then(serde_json::Value::as_str) else {
                continue;
            };
            let Some(next_raw) = item
                .get("next_price_milli")
                .and_then(serde_json::Value::as_i64)
            else {
                continue;
            };
            let next = Milli(next_raw.max(1));
            let base = book
                .base_prices
                .get(res)
                .copied()
                .unwrap_or_else(|| default_base_price_with_data(data, res));
            let cur = book.prices.get(res).copied().unwrap_or(base);
            let raw_sup = book.monthly_supply.get(res).copied().unwrap_or(Milli::ZERO);
            let raw_dem = book.monthly_demand.get(res).copied().unwrap_or(Milli::ZERO);

            book.prices.insert(res.to_string(), next);
            book.last_monthly_supply.insert(res.to_string(), raw_sup);
            book.last_monthly_demand.insert(res.to_string(), raw_dem);
            let hist = book.price_history.entry(res.to_string()).or_default();
            if hist.is_empty() {
                hist.push(cur);
            }
            hist.push(next);
            if hist.len() > hist_cap {
                let drop_n = hist.len() - hist_cap;
                hist.drain(0..drop_n);
            }
            book.monthly_supply.insert(res.to_string(), Milli::ZERO);
            book.monthly_demand.insert(res.to_string(), Milli::ZERO);
        }
    }
    Ok(add_int)
}

#[allow(dead_code)]
fn clear_market_book(
    book: &mut MarketBook,
    floor_bp: u32,
    ceil_bp: u32,
    interventions: &mut u32,
    market_target_lut: &sc_v2_data::ops::lut::BakedLut1D,
    data: &std::sync::Arc<sc_v2_data::types::CompiledV2Data>,
) -> Result<(), CoreError> {
    let add_int = clear_market_book_counted(book, floor_bp, ceil_bp, market_target_lut, data)?;
    *interventions = interventions.saturating_add(add_int);
    Ok(())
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

/// Evaluate authoritative capital siege & relocation thresholds directly via
/// `scripts/v2/combat/combat_rules.lua::evaluate_starbase_and_siege_policy` (zero duplicate Rust fallback).
fn evaluate_capital_siege_policy(
    world: &WorldV2,
    cap_swarm_occ: bool,
    swarm_present: bool,
    cap_devoured: bool,
    cap_occupied_any: bool,
    cur_months: u32,
) -> Result<CapitalSiegeDecision, CoreError> {
    let cfg = &world.data().combat_formulas.starbase_and_siege;
    let ctx = serde_json::json!({
        "cap_swarm_occ": cap_swarm_occ,
        "swarm_present": swarm_present,
        "cap_devoured": cap_devoured,
        "cap_occupied_any": cap_occupied_any,
        "capital_occupied_months": cur_months,
    });
    let val = crate::v2::policy_host::eval_world_lua_policy(
        world,
        "combat/combat_rules.lua",
        "evaluate_starbase_and_siege_policy",
        &ctx,
    )?;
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
    Ok(CapitalSiegeDecision {
        next_capital_occupied_months: next_months,
        fall_threshold_months: fall_months,
        capital_falls_now: falls_now,
        allow_unmanned_swarm_relocation: allow_unmanned,
        relocation_stability_penalty_bp: stab_pen,
        relocation_stability_floor_bp: stab_floor,
    })
}

#[derive(Clone, Copy)]
struct CorpFixedOpexCfg {
    fallback_bay_cr: i64,
    oem_base: i64,
    oem_extra: i64,
    flex_base: i64,
    flex_extra: i64,
    flow_base: i64,
    flow_extra: i64,
    standby_bp: i64,
    rd_team_cr: i64,
    hq_base_cr: i64,
    overtime_bp: i64,
    yard_opex_per_berth: [i64; 3],
}

impl CorpFixedOpexCfg {
    fn from_bundle(
        data: &sc_v2_data::types::CompiledV2Data,
        luts: Option<&sc_v2_data::ops::lut::BakedLutBank>,
    ) -> Self {
        let opex_i64 = |field: &str, fb: i64| -> i64 {
            let lp = format!("/vic3_daily/corp_fixed_opex/{field}");
            let dp = format!("/economy/macro_and_sectors/corp_monthly_filing/{field}");
            luts.and_then(|l| l.rule_at(&lp))
                .and_then(serde_json::Value::as_i64)
                .unwrap_or_else(|| data.i64_at(&dp, fb))
        };
        let berth_opex = |scale: super::types::YardScale, scale_key: &str| -> i64 {
            luts.and_then(|l| {
                l.rule_at(&format!(
                    "/vic3_daily/yard_scale_monthly_opex_per_berth_cr/{scale_key}"
                ))
            })
            .and_then(serde_json::Value::as_i64)
            .unwrap_or_else(|| scale.monthly_opex_per_berth_with_data(data))
        };
        Self {
            fallback_bay_cr: opex_i64("fallback_bay_opex_cr", 110),
            oem_base: opex_i64("oem_outsource_base_cr", 6),
            oem_extra: opex_i64("oem_outsource_per_extra_lv_cr", 0),
            flex_base: opex_i64("flexible_base_cr", 12),
            flex_extra: opex_i64("flexible_per_extra_lv_cr", 24),
            flow_base: opex_i64("flow_line_base_cr", 16),
            flow_extra: opex_i64("flow_line_per_extra_lv_cr", 28),
            standby_bp: opex_i64("standby_plant_mult_bp", 1_000),
            rd_team_cr: opex_i64("rd_team_monthly_opex_cr", 60),
            hq_base_cr: opex_i64("hq_base_opex_cr", 35),
            overtime_bp: opex_i64("overtime_mult_bp", 14_500),
            yard_opex_per_berth: [
                berth_opex(super::types::YardScale::Small, "small"),
                berth_opex(super::types::YardScale::Medium, "medium"),
                berth_opex(super::types::YardScale::Capital, "capital"),
            ],
        }
    }

    #[inline]
    fn load(
        data: &sc_v2_data::types::CompiledV2Data,
        luts: Option<&sc_v2_data::ops::lut::BakedLutBank>,
    ) -> Self {
        let luts_ptr = luts.map(|l| l as *const _ as usize).unwrap_or(0);
        thread_local! {
            static CACHE: std::cell::RefCell<Option<(String, usize, CorpFixedOpexCfg)>> =
                const { std::cell::RefCell::new(None) };
        }
        CACHE.with(|slot| {
            if let Some((ref bh, lp, cfg)) = *slot.borrow() {
                if lp == luts_ptr && bh == &data.bundle_hash {
                    return cfg;
                }
            }
            let cfg = Self::from_bundle(data, luts);
            *slot.borrow_mut() = Some((data.bundle_hash.clone(), luts_ptr, cfg));
            cfg
        })
    }
}

pub(crate) fn fixed_operating_costs_with_bundle(
    data: &sc_v2_data::types::CompiledV2Data,
    luts: Option<&sc_v2_data::ops::lut::BakedLutBank>,
    c: &super::types::CorpState,
    standby: bool,
) -> (Milli, Milli, Milli) {
    use sc_v2_data::ops::math as v2math;

    let cfg = CorpFixedOpexCfg::load(data, luts);

    let rd_teams = c.rd_projects.iter().map(|p| p.assigned_teams).sum::<u32>();
    let y_opex: i64 = if c.assembly_yards.is_empty() {
        (c.shipyard_bays.max(1) as i64) * cfg.fallback_bay_cr
    } else {
        c.assembly_yards
            .values()
            .map(|y| {
                let per_berth = match y.scale {
                    super::types::YardScale::Small => cfg.yard_opex_per_berth[0],
                    super::types::YardScale::Medium => cfg.yard_opex_per_berth[1],
                    super::types::YardScale::Capital => cfg.yard_opex_per_berth[2],
                };
                (y.berths as i64) * per_berth
            })
            .sum()
    };
    let w_opex: i64 = c
        .workshops
        .values()
        .map(|w| {
            let extra = (w.level.saturating_sub(1)) as i64;
            match w.line_mode {
                ProductionLineMode::OemOutsource => cfg.oem_base + extra * cfg.oem_extra,
                ProductionLineMode::FlexibleJobShop => cfg.flex_base + extra * cfg.flex_extra,
                ProductionLineMode::DedicatedFlowLine => cfg.flow_base + extra * cfg.flow_extra,
            }
        })
        .sum();
    let mut plant_milli = (y_opex + w_opex) * 1_000;
    if standby {
        plant_milli = v2math::mul_bp(plant_milli, cfg.standby_bp);
    }
    let base_opex_milli =
        plant_milli + ((rd_teams as i64) * cfg.rd_team_cr + cfg.hq_base_cr) * 1_000;
    let monthly_fixed_opex_milli = if c.overtime_shift {
        v2math::mul_bp(base_opex_milli, cfg.overtime_bp)
    } else {
        base_opex_milli
    };

    (
        Milli(plant_milli),
        Milli(base_opex_milli),
        Milli(monthly_fixed_opex_milli),
    )
}

pub(crate) fn fixed_operating_costs_for_world(
    world: &WorldV2,
    c: &super::types::CorpState,
    standby: bool,
) -> (Milli, Milli, Milli) {
    fixed_operating_costs_with_bundle(world.data(), world.try_luts(), c, standby)
}

pub(super) fn fixed_operating_costs_with_data(
    data: &sc_v2_data::types::CompiledV2Data,
    c: &super::types::CorpState,
    standby: bool,
) -> (Milli, Milli, Milli) {
    let base = sc_v2_data::types::CompiledV2Data::official_base_static();
    if data.bundle_hash == base.bundle_hash {
        let luts = crate::v2::policy_host::official_base_luts();
        fixed_operating_costs_with_bundle(data, Some(&luts), c, standby)
    } else {
        fixed_operating_costs_with_bundle(data, None, c, standby)
    }
}

/// Shared by working-capital check before buying inputs.

/// Monthly settlement of Imperial Charter changes, R&D subsidies, Vic3 consumption taxes,
/// Domestic & International market clearing, Corporate tax/AMT/profit-share/wages/receivership,
/// War Bond interest service, and shared defeat condition checks.
pub fn settle_monthly_markets_and_charter(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    let rules_data = world.data_arc();
    let mut logs = Vec::new();
    let now_day = world.clock.day;
    let now_month = world.clock.month_index();

    // 1. Apply pending charter tax rate change once notice matures.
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

    // 3. Domestic population baseline demand, mood refresh & Vic3 targeted consumption taxes
    //    via `scripts/v2/economy/macro_and_market.lua::compute_civilian_demand_and_ctax`.
    let data_arc = world.data_arc();
    let polity_ids: Vec<String> = world.polities.keys().cloned().collect();
    let civ_polity_ids: Vec<String> = polity_ids
        .iter()
        .filter(|pid| !crate::v2::wild_factions::is_non_civilized_polity(pid))
        .cloned()
        .collect();
    refresh_polities_planet_mood_parallel(world, &civ_polity_ids);

    let mut op_pop_by_polity: BTreeMap<String, i64> = BTreeMap::new();
    for pl in world.galaxy.planets.values() {
        if pl.stage == ColonizationStage::Operational {
            if let Some(ref pid) = pl.owner_polity {
                *op_pop_by_polity.entry(pid.clone()).or_insert(0) += pl.population.max(0);
            }
        }
    }
    let commodity_list = commodity_ids_with_data(&data_arc);
    let mut ctax_jobs: Vec<(String, serde_json::Value)> = Vec::with_capacity(civ_polity_ids.len());
    for pid in &civ_polity_ids {
        let pop_total = op_pop_by_polity.get(pid).copied().unwrap_or(0);
        if pop_total > 0 {
            let ctax_goods = world
                .polities
                .get(pid)
                .map(|p| p.fiscal.consumption_tax_goods.clone())
                .unwrap_or_default();
            let mut dom_prices = serde_json::Map::new();
            for res in &commodity_list {
                dom_prices.insert(
                    res.clone(),
                    serde_json::json!(domestic_price(world, pid, res).raw()),
                );
            }
            let mut ctax_enabled = serde_json::Map::new();
            for g in &ctax_goods {
                ctax_enabled.insert(g.clone(), serde_json::Value::Bool(true));
            }
            let fx = crate::v2::society::effects::authoritative_polity_effects(world, pid);
            ctax_jobs.push((
                pid.clone(),
                serde_json::json!({
                    "pop_total": pop_total,
                    "baseline_colony_pop": BASELINE_COLONY_POP,
                    "domestic_prices_milli": dom_prices,
                    "ctax_enabled": ctax_enabled,
                    "savings_bp": fx.hooks.savings_bp,
                    "luxury_demand_bp": fx.hooks.luxury_demand_bp,
                    "status_sensitivity_bp": fx.theta_bp[3],
                }),
            ));
        }
    }
    let eval_ctax = |(_, ctax_ctx): &(String, serde_json::Value)| {
        crate::v2::policy_host::eval_data_lua_policy(
            &data_arc,
            "economy/macro_and_market.lua",
            "compute_civilian_demand_and_ctax",
            ctax_ctx,
        )
    };
    let ctax_results: Vec<serde_json::Value> = if ctax_jobs.len() >= 2 {
        crate::v2::daily_pool::daily_par_try_map(&ctax_jobs, eval_ctax)?
    } else {
        ctax_jobs
            .iter()
            .map(eval_ctax)
            .collect::<Result<Vec<_>, _>>()?
    };

    for ((pid, _), ctax_val) in ctax_jobs.into_iter().zip(ctax_results) {
        if let Some(arr) = ctax_val.get("demands").and_then(serde_json::Value::as_array) {
            let book = world
                .markets
                .domestic
                .entry(pid.clone())
                .or_insert_with(|| make_market_book_with_data(&data_arc));
            for row in arr {
                if let (Some(res), Some(qty_raw)) = (
                    row.get("resource").and_then(serde_json::Value::as_str),
                    row.get("qty_milli").and_then(serde_json::Value::as_i64),
                ) {
                    if qty_raw > 0 {
                        *book
                            .monthly_demand
                            .entry(res.to_string())
                            .or_insert(Milli::ZERO) += Milli(qty_raw);
                    }
                }
            }
        }

        let total_ctax = Milli(
            ctax_val
                .get("total_ctax_milli")
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(0)
                .max(0),
        );
        if total_ctax.raw() > 0 {
            let hh_acc = AccountId::Households(pid.clone());
            let pay = total_ctax.min(world.ledger.balance(&hh_acc));
            if pay.raw() > 0 {
                world.ledger.transfer(
                    hh_acc,
                    AccountId::Polity(pid.clone()),
                    pay,
                    "精准消费税",
                    None,
                )?;
                if let Some(p) = world.polities.get_mut(&pid) {
                    p.last_monthly_tax_revenue += pay;
                }
            }
        }
    }

    // 4. Clear Domestic and International market books smoothly with Trade Gate valves (parallel across books).
    let floor_bp = world.rules_cfg.trade_gate_floor_bp;
    let ceil_bp = world.rules_cfg.trade_gate_ceil_bp;
    let mut interventions = world.markets.trade_gate_interventions;

    let intl_seed = Milli(
        data_arc
            .i64_at(
                "/economy/macro_and_sectors/market_book_clearing/intl_external_seed_milli",
                80_000,
            )
            .max(0),
    );
    let intl_keys: Vec<String> = world.markets.international.base_prices.keys().cloned().collect();
    for res in intl_keys {
        *world
            .markets
            .international
            .monthly_supply
            .entry(res.clone())
            .or_insert(Milli::ZERO) += intl_seed;
        *world
            .markets
            .international
            .monthly_demand
            .entry(res)
            .or_insert(Milli::ZERO) += intl_seed;
    }

    let market_luts = world.luts().market_price_target_1d.clone();
    let hist_cap = data_arc
        .i64_at(
            "/economy/macro_and_sectors/market_book_clearing/price_history_len",
            12,
        )
        .max(2) as usize;
    {
        // Clear International Trade Gate book normally; for Domestic books, preserve real firm-orderbook
        // scarcity VWAP prices discovered by `corporate_market` (never squashing them back into 0.65x..1.85x
        // with phantom 40,000 depth!) while still recording price history and resetting monthly ledgers.
        let intl_int = clear_market_book_counted(
            &mut world.markets.international,
            floor_bp,
            ceil_bp,
            &market_luts,
            &data_arc,
        )?;
        interventions = interventions.saturating_add(intl_int);

        for dom_book in world.markets.domestic.values_mut() {
            let keys: Vec<String> = dom_book.base_prices.keys().cloned().collect();
            for res in keys {
                let base = dom_book
                    .base_prices
                    .get(&res)
                    .copied()
                    .unwrap_or_else(|| default_base_price_with_data(&data_arc, &res));
                let cur = dom_book.prices.get(&res).copied().unwrap_or(base);
                let raw_sup = dom_book
                    .monthly_supply
                    .get(&res)
                    .copied()
                    .unwrap_or(Milli::ZERO);
                let raw_dem = dom_book
                    .monthly_demand
                    .get(&res)
                    .copied()
                    .unwrap_or(Milli::ZERO);
                dom_book.last_monthly_supply.insert(res.clone(), raw_sup);
                dom_book.last_monthly_demand.insert(res.clone(), raw_dem);
                // Active goods preserve real corporate_market scarcity VWAP; dormant goods relax gently toward base
                let next = if raw_sup.raw() > 0 || raw_dem.raw() > 0 {
                    cur
                } else {
                    Milli(((i128::from(cur.raw()) * 7 + i128::from(base.raw())) / 8).max(1) as i64)
                };
                dom_book.prices.insert(res.clone(), next);
                let hist = dom_book.price_history.entry(res).or_default();
                if hist.is_empty() {
                    hist.push(cur);
                }
                hist.push(next);
                if hist.len() > hist_cap {
                    let drop_n = hist.len() - hist_cap;
                    hist.drain(0..drop_n);
                }
            }
            dom_book.monthly_supply.clear();
            dom_book.monthly_demand.clear();
        }
    }
    world.markets.trade_gate_interventions = interventions;

    let idx_min = data_arc.i64_at(
        "/economy/macro_and_sectors/market_book_clearing/index_min_bp",
        1_000,
    ) as i128;
    let idx_max = data_arc.i64_at(
        "/economy/macro_and_sectors/market_book_clearing/index_max_bp",
        50_000,
    ) as i128;
    let idx_hist_cap = data_arc
        .i64_at(
            "/economy/macro_and_sectors/market_book_clearing/index_history_len",
            120,
        )
        .max(2) as usize;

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
        (ratio_sum / ratio_cnt).clamp(idx_min, idx_max.max(idx_min)) as u32
    } else {
        10_000
    };
    world.markets.price_history_index_bp.push(idx_bp);
    if world.markets.price_history_index_bp.len() > idx_hist_cap {
        let drop = world.markets.price_history_index_bp.len() - idx_hist_cap;
        world.markets.price_history_index_bp.drain(0..drop);
    }

    // 5. Settle Corporate Monthly Filings via `scripts/v2/economy/macro_and_market.lua::compute_corp_monthly_filing`.
    let rd_cap_bp = world.rules_cfg.rd_deduction_cap_bp as i64;
    let amt_bp = world.rules_cfg.amt_state_rev_bp as i64;
    let charter_tax_bp = world.charter.corp_tax_bp as i64;
    let profit_share_bp = world.charter.profit_share_bp as i64;
    let queued_fallback_bp = data_arc.i64_at(
        "/economy/macro_and_sectors/corp_monthly_filing/queued_lot_fallback_cost_bp",
        7_500,
    );

    struct PreparedCorpFiling {
        cid: String,
        host_pid: String,
        revenue: Milli,
        cogs: Milli,
        rd_cur: Milli,
        prev_wages_payable: Milli,
        filing_ctx: serde_json::Value,
    }

    let mut prepared_filings: Vec<PreparedCorpFiling> = Vec::with_capacity(corp_ids.len());
    for cid in &corp_ids {
        let (host_pid, revenue, state_rev, cogs, rd_cur, prev_wages_payable, overtime) = {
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

        let c = &world.corps[cid];
        let maintenance = &c.science.maintenance_summary;
        let passive_revenue = c.science.royalties_this_month
            + maintenance.last_month_sla_revenue
            + maintenance.last_month_passive_other_revenue;
        let passive_expenses = maintenance.last_month_vendor_part_upkeep
            + maintenance.last_month_inhouse_service_cost
            + maintenance.bond_interest_this_month;
        let receivership = c.receivership_active;
        let waiting = |j: &super::types::ShipyardJobV2| {
            !j.materials_due.is_empty() && j.completed_labor == 0
        };
        let yard_idle = !c.assembly_yards.is_empty()
            && c.factory_jobs.is_empty()
            && c.shipyard_jobs.iter().all(waiting)
            && c.workshop_tasks.iter().all(|t| {
                c.shipyard_jobs
                    .iter()
                    .any(|j| j.id == t.ship_job_id && waiting(j))
            });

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

        let (
            dep_this_month,
            rd_carry_before,
            assembly_yards_opex_cr,
            shipyard_bays,
            workshops_ctx,
            rd_teams,
            sci_budget,
            min_keel_bom,
        ) = {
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

            let ay_opex = if c.assembly_yards.is_empty() {
                None
            } else {
                Some(
                    c.assembly_yards
                        .values()
                        .map(|y| {
                            (y.berths as i64)
                                * y.scale.monthly_opex_per_berth_with_data(&rules_data)
                        })
                        .sum::<i64>(),
                )
            };
            let ws_arr: Vec<serde_json::Value> = c
                .workshops
                .values()
                .map(|w| {
                    let mode_s = match w.line_mode {
                        ProductionLineMode::OemOutsource => "oem_outsource",
                        ProductionLineMode::FlexibleJobShop => "flexible",
                        ProductionLineMode::DedicatedFlowLine => "flow_line",
                    };
                    serde_json::json!({
                        "level": i64::from(w.level),
                        "mode": mode_s,
                    })
                })
                .collect();
            let teams = c.rd_projects.iter().map(|p| p.assigned_teams).sum::<u32>() as i64;
            let sci_b = c.science.basic_monthly_budget + c.science.materials_monthly_budget;
            let min_keel = c
                .blueprints
                .values()
                .filter(|bp| bp.specs.valid && bp.specs.estimated_cost > Milli::ZERO)
                .map(|bp| bp.specs.estimated_cost)
                .min()
                .unwrap_or(Milli::ZERO);
            (
                dep,
                c.rd_carryforward,
                ay_opex,
                i64::from(c.shipyard_bays),
                ws_arr,
                teams,
                sci_b,
                min_keel,
            )
        };

        let frontier_rd_monthly = world
            .contracts
            .patent_ecosystem
            .corp_rd_plans
            .get(cid)
            .map(|p| p.quote_with_data(&data_arc).total_monthly_required)
            .unwrap_or(Milli::ZERO);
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
                            .map(|l| l.unit_price.mul_bp_floor(queued_fallback_bp))
                            .unwrap_or(Milli::ZERO)
                    });
                acc + Milli(unit_est.raw().saturating_mul(queued_lots))
            });
        let prev_loss = world
            .ledger
            .corp_loss_carryforward
            .get(cid)
            .copied()
            .unwrap_or(Milli::ZERO);

        let filing_ctx = serde_json::json!({
            "assembly_yards_opex_cr": assembly_yards_opex_cr,
            "shipyard_bays": shipyard_bays,
            "workshops": workshops_ctx,
            "rd_teams": rd_teams,
            "yard_idle": yard_idle,
            "passive_revenue_milli": passive_revenue.raw(),
            "passive_expenses_milli": passive_expenses.raw(),
            "overtime_shift": overtime,
            "receivership": receivership,
            "prev_wages_payable_milli": prev_wages_payable.raw(),
            "revenue_milli": revenue.raw(),
            "state_rev_milli": state_rev.raw(),
            "cogs_milli": cogs.raw(),
            "depreciation_milli": dep_this_month.raw(),
            "rd_cur_milli": rd_cur.raw(),
            "rd_carryforward_milli": rd_carry_before.raw(),
            "prev_loss_carryforward_milli": prev_loss.raw(),
            "rd_deduction_cap_bp": rd_cap_bp,
            "amt_state_rev_bp": amt_bp,
            "charter_tax_bp": charter_tax_bp,
            "state_tax_bp": state_tax_bp,
            "profit_share_bp": profit_share_bp,
            "sci_budget_milli": sci_budget.raw(),
            "frontier_rd_monthly_milli": frontier_rd_monthly.raw(),
            "min_keel_bom_milli": min_keel_bom.raw(),
            "queued_prepaid_bom_milli": queued_prepaid_bom.raw(),
        });
        prepared_filings.push(PreparedCorpFiling {
            cid: cid.clone(),
            host_pid,
            revenue,
            cogs,
            rd_cur,
            prev_wages_payable,
            filing_ctx,
        });
    }

    let eval_filing = |prep: &PreparedCorpFiling| {
        crate::v2::policy_host::eval_data_lua_policy(
            &data_arc,
            "economy/macro_and_market.lua",
            "compute_corp_monthly_filing",
            &prep.filing_ctx,
        )
    };
    let filing_results: Vec<serde_json::Value> = if prepared_filings.len() >= 2 {
        crate::v2::daily_pool::daily_par_try_map(&prepared_filings, eval_filing)?
    } else {
        prepared_filings
            .iter()
            .map(eval_filing)
            .collect::<Result<Vec<_>, _>>()?
    };

    for (prep, f_val) in prepared_filings.into_iter().zip(filing_results) {
        let cid = &prep.cid;
        let host_pid = prep.host_pid;
        let revenue = prep.revenue;
        let cogs = prep.cogs;
        let rd_cur = prep.rd_cur;
        let prev_wages_payable = prep.prev_wages_payable;
        let corp_acc = AccountId::Corp(cid.clone());
        let hh_acc = AccountId::Households(host_pid.clone());
        let pol_acc = AccountId::Polity(host_pid.clone());

        let plant = Milli(f_val["plant_milli"].as_i64().unwrap_or(0));
        let base_opex = Milli(f_val["base_opex_milli"].as_i64().unwrap_or(0));
        let monthly_fixed_opex = Milli(f_val["monthly_fixed_opex_milli"].as_i64().unwrap_or(0));
        let gross_profit = Milli(f_val["gross_profit_milli"].as_i64().unwrap_or(0));
        let next_rd_carry = Milli(f_val["next_rd_carry_milli"].as_i64().unwrap_or(0));
        let next_loss_carry = Milli(f_val["next_loss_carry_milli"].as_i64().unwrap_or(0));
        let tax_due = Milli(f_val["tax_due_milli"].as_i64().unwrap_or(0).max(0));
        let net_profit = Milli(f_val["net_profit_milli"].as_i64().unwrap_or(0).max(0));
        let div_this_month = Milli(f_val["div_this_month_milli"].as_i64().unwrap_or(0).max(0));
        let c_safe = Milli(f_val["c_safe_milli"].as_i64().unwrap_or(0).max(0));
        let recv_distress_months = f_val["receivership_distress_months"]
            .as_i64()
            .unwrap_or(3)
            .max(1) as u32;
        let recovery_cash_floor = Milli(f_val["recovery_cash_floor_milli"].as_i64().unwrap_or(0));
        let filing_hist_len = f_val["filing_history_len"]
            .as_i64()
            .unwrap_or(60)
            .max(2) as usize;

        // 5a. Wages paid to Households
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
            + (base_opex - plant)
            + (monthly_fixed_opex - base_opex);
        let book = world.ledger.mobilization.entry(host_pid.clone()).or_default();
        let taxable = payroll + book.unpaid.remove(cid).unwrap_or_default().min(prev_wages_payable);
        if taxable > wages_paid {
            book.unpaid.insert(cid.clone(), taxable - wages_paid);
        }
        super::mobilization::withhold(world, &host_pid, taxable.min(wages_paid))?;

        if next_loss_carry > Milli::ZERO {
            world
                .ledger
                .corp_loss_carryforward
                .insert(cid.clone(), next_loss_carry);
        } else {
            world.ledger.corp_loss_carryforward.remove(cid);
        }

        // 5b. Income tax / AMT payment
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

        // 5c. State profit share guarded by `C_safe`
        let prev_div_payable = world
            .corps
            .get(cid)
            .map(|c| c.dividend_payable)
            .unwrap_or(Milli::ZERO);
        let total_div_due = div_this_month + prev_div_payable;
        let cash_after_tax = world.ledger.balance(&corp_acc);
        let div_room = (cash_after_tax - c_safe).max(Milli::ZERO);
        let div_paid = total_div_due.min(div_room);
        if div_paid.raw() > 0 {
            world
                .ledger
                .transfer(corp_acc.clone(), pol_acc, div_paid, "帝国宪章国有利润分成", None)?;
            if let Some(p) = world.polities.get_mut(&host_pid) {
                p.last_player_corp_tax += div_paid;
                p.last_monthly_tax_revenue += div_paid;
            }
        }
        let next_div_payable = total_div_due - div_paid;
        super::exchange::distribute(
            world,
            cid,
            gross_profit - rd_cur - tax_due - div_this_month,
            c_safe + wage_shortfall + next_div_payable,
        )?;
        // 5d. Automatically apply available cash toward overdue bank arrears when in distress/receivership
        //     so earned prepaid shipbuilding revenue organically cures loan defaults and lifts receivership!
        let corp_seat = crate::v2::types::Seat::Corp {
            corp_id: cid.clone(),
        };
        let mut bank_overdue =
            super::banking::view(world, &corp_seat).map_or(Milli::ZERO, |v| v.overdue);
        if bank_overdue.raw() > 0 && wage_shortfall == Milli::ZERO {
            let cash_now = world.ledger.balance(&corp_acc);
            let in_recv = world
                .corps
                .get(cid)
                .is_some_and(|c| c.receivership_active);
            let repayable = if in_recv {
                cash_now
            } else {
                (cash_now - c_safe).max(Milli::ZERO)
            };
            if repayable.raw() > 0 {
                let pay_amt = repayable.min(bank_overdue);
                let _ = super::banking::operate(world, &corp_seat, "repay", pay_amt, 0);
                bank_overdue =
                    super::banking::view(world, &corp_seat).map_or(Milli::ZERO, |v| v.overdue);
            }
        }
        let cash_closing = world.ledger.balance(&corp_acc);

        if let Some(c) = world.corps.get_mut(cid) {
            c.rd_carryforward = next_rd_carry;
            c.wages_payable = wage_shortfall;
            c.dividend_payable = next_div_payable;
            c.cumulative_profit += net_profit;
            if wage_shortfall.raw() > 0 {
                c.distress_months += 1;
                if c.distress_months >= recv_distress_months && !c.receivership_active {
                    c.receivership_active = true;
                    logs.push(format!(
                        "警告：公司 {} 连续 {} 个月欠薪，触发破产托管重整 (Receivership)！",
                        c.name, c.distress_months
                    ));
                }
            } else {
                c.distress_months = 0;
                if c.receivership_active
                    && bank_overdue == Milli::ZERO
                    && cash_closing >= recovery_cash_floor
                {
                    c.receivership_active = false;
                    logs.push(format!(
                        "公司 {} 已全额清偿历史欠薪与逾期债务并恢复现金安全垫，自动解除破产托管重整！",
                        c.name
                    ));
                }
            }
            c.filings.push(CorpMonthlyFiling {
                safety: f_val["c_safe_milli"].as_i64().map(|_| super::projection::SafetyReserve {
                    threshold: c_safe.raw(),
                    fixed: f_val["fixed_reserve_milli"].as_i64(),
                    research: f_val["rd_reserve_milli"].as_i64(),
                    keel: prep.filing_ctx["min_keel_bom_milli"].as_i64(),
                    prepaid: prep.filing_ctx["queued_prepaid_bom_milli"].as_i64(),
                }),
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
            if c.filings.len() > filing_hist_len {
                let drop = c.filings.len() - filing_hist_len;
                c.filings.drain(0..drop);
            }
            c.monthly_revenue_acc = Milli::ZERO;
            c.science.royalties_this_month = Milli::ZERO;
            c.science.maintenance_summary.last_month_passive_other_revenue = Milli::ZERO;
            c.science.maintenance_summary.bond_interest_this_month = Milli::ZERO;
            c.monthly_state_rev_acc = Milli::ZERO;
            c.monthly_cogs_acc = Milli::ZERO;
            c.monthly_rd_acc = Milli::ZERO;
        }
    }

    // 5b. Monthly peacetime starbase reconstruction on uncontested, unblockaded, unoccupied civilized systems.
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
            let repair = (sys.starbase_max_hp.saturating_mul(peacetime_repair_pct) / 100)
                .max(peacetime_min_repair_hp);
            sys.starbase_hp = sys.starbase_hp.saturating_add(repair).min(sys.starbase_max_hp);
        }
    }

    // 6. Service household-held debt, capital siege/relocation, sovereign insolvency & defeated-polity partition.
    let succ_default_sell_dom_bp = data_arc.u16_at(
        "/economy/macro_and_sectors/sovereign_and_partition/successor_default_routing_sell_dom_bp",
        10_000,
    );

    let active_hauler_pids: Vec<String> = polity_ids
        .iter()
        .filter(|pid| {
            !crate::v2::wild_factions::is_non_civilized_polity(pid)
                && world.polities.get(*pid).is_some_and(|p| !p.defeated)
        })
        .cloned()
        .collect();
    let precomputed_haulers =
        super::haulers::precompute_hauler_month_inputs(world, &active_hauler_pids);
    let _hauler_pre_guard =
        super::haulers::install_precomputed_hauler_month_inputs(precomputed_haulers);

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
            )?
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

        let reloc_candidates: Vec<serde_json::Value> = if siege_decision.capital_falls_now {
            world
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
                .map(|pl| {
                    serde_json::json!({
                        "planet_id": pl.id,
                        "population": pl.population,
                    })
                })
                .collect()
        } else {
            Vec::new()
        };

        let (
            cur_insolvent,
            at_bond_cap,
            orderly_amortizing,
            fiscal_deficit,
            is_human_player,
        ) = {
            let p = &world.polities[pid];
            let at_cap = p.war_bonds_issued.raw() >= p.war_bond_cap.raw();
            let orderly = !unpaid_interest
                && p.war_bonds_issued < bonds_before
                && p.last_monthly_tax_revenue.raw() > p.last_monthly_expense.raw();
            let deficit = p.last_monthly_expense.raw() > p.last_monthly_tax_revenue.raw();
            let is_human = pid == &world.player_polity_id
                && matches!(p.controller, ControllerKind::Human { .. });
            (p.insolvent_months, at_cap, orderly, deficit, is_human)
        };
        let has_operational_world = world.galaxy.planets.values().any(|pl| {
            pl.owner_polity.as_deref() == Some(pid.as_str())
                && pl.stage == ColonizationStage::Operational
        });

        let sov_ctx = serde_json::json!({
            "insolvent_months": cur_insolvent,
            "treasury_after_milli": treas_after.raw(),
            "at_bond_cap": at_bond_cap,
            "orderly_amortizing": orderly_amortizing,
            "bond_default": bond_default,
            "fiscal_deficit": fiscal_deficit,
            "capital_falls_now": siege_decision.capital_falls_now,
            "relocation_candidates": reloc_candidates,
            "is_human_player": is_human_player,
            "has_operational_world": has_operational_world,
        });
        let sov_val = crate::v2::policy_host::eval_world_lua_policy(
            world,
            "economy/macro_and_market.lua",
            "evaluate_sovereign_month",
            &sov_ctx,
        )?;
        let next_insolvent = sov_val["next_insolvent_months"]
            .as_i64()
            .unwrap_or(0)
            .max(0) as u32;
        let chosen_reloc_pid = sov_val["relocation_planet_id"]
            .as_str()
            .unwrap_or("")
            .to_string();
        let trigger_bankruptcy = sov_val["trigger_bankruptcy_defeat"]
            .as_bool()
            .unwrap_or(false);
        let trigger_ai_restructure = sov_val["trigger_ai_debt_restructure"]
            .as_bool()
            .unwrap_or(false);
        let restructure_stab_pen = sov_val["restructure_stability_penalty_bp"]
            .as_i64()
            .unwrap_or(1_200) as i32;
        let restructure_stab_floor = sov_val["restructure_stability_floor_bp"]
            .as_i64()
            .unwrap_or(2_000) as i32;

        let chosen_reloc_info = if !chosen_reloc_pid.is_empty() {
            world
                .galaxy
                .planets
                .get(&chosen_reloc_pid)
                .map(|pl| (pl.system_id.clone(), pl.id.clone(), pl.name.clone()))
        } else {
            None
        };

        let mut defeat_msg: Option<String> = None;
        let mut relocated_cap: Option<(String, String, String, String)> = None;
        let mut restructure_debt_polity: Option<String> = None;
        if let Some(p) = world.polities.get_mut(pid) {
            if p.defeated {
                continue;
            }
            p.capital_occupied_months = siege_decision.next_capital_occupied_months;
            p.insolvent_months = next_insolvent;

            if siege_decision.capital_falls_now {
                if let Some((new_sys, new_pl, new_pl_name)) = chosen_reloc_info {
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
            } else if trigger_bankruptcy {
                let defeat_m = data_arc.i64_at(
                    "/economy/macro_and_sectors/sovereign_and_partition/insolvency_defeat_months",
                    6,
                );
                p.defeated = true;
                defeat_msg = Some(format!(
                    "政权 {} 触发主权债务破产（国库枯竭且战债触顶满 {} 个月）",
                    p.name, defeat_m
                ));
            } else if trigger_ai_restructure {
                p.insolvent_months = 0;
                restructure_debt_polity = Some(p.name.clone());
            }
        }
        if let Some(pname) = restructure_debt_polity {
            let haircut = super::mobilization::restructure_overdue_domestic_bonds(world, pid);
            for pl in world.galaxy.planets.values_mut() {
                if pl.owner_polity.as_deref() == Some(pid.as_str())
                    && pl.stage == ColonizationStage::Operational
                {
                    pl.stability_bp = pl
                        .stability_bp
                        .saturating_sub(restructure_stab_pen)
                        .max(restructure_stab_floor);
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
            super::haulers::invalidate_precomputed_hauler_month_inputs();
            logs.push(msg.clone());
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
                for yard in world.contracts.regional_shipyards.yards.values_mut() {
                    if &yard.polity_id == pid || moved_planets.contains(&yard.planet_id) {
                        yard.polity_id = new_host.clone();
                    }
                }
                for vendor in world.contracts.patent_ecosystem.vendors.values_mut() {
                    if &vendor.home_polity_id == pid {
                        vendor.home_polity_id = new_host.clone();
                    }
                }
                let moved_sids: Vec<String> = world
                    .assets
                    .ships
                    .values()
                    .filter(|s| s.owner == OwnerId::Polity(pid.clone()))
                    .map(|s| s.id.clone())
                    .collect();
                let new_pol_owner = OwnerId::Polity(new_host.clone());
                for sid in moved_sids {
                    let _ = world
                        .assets
                        .transfer_ship_owner(&sid, new_pol_owner.clone());
                    crate::v2::ship_cohorts::normalize_ship_cohorts_on_owner_change(
                        world,
                        &sid,
                        &new_pol_owner,
                    );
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
                                store_depot_bp: 10_000u16.saturating_sub(succ_default_sell_dom_bp),
                                sell_domestic_bp: succ_default_sell_dom_bp,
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
                        let mut living_list: Vec<(String, i64)> = world
                            .polities
                            .values()
                            .filter(|op| {
                                op.id != *pid
                                    && !op.defeated
                                    && !crate::v2::wild_factions::is_non_civilized_polity(&op.id)
                            })
                            .map(|op| {
                                let cnt = world
                                    .galaxy
                                    .planets
                                    .values()
                                    .filter(|pl| {
                                        pl.owner_polity.as_deref() == Some(op.id.as_str())
                                            && pl.stage == ColonizationStage::Operational
                                    })
                                    .count() as i64;
                                (op.id.clone(), cnt)
                            })
                            .collect();
                        living_list.sort_by(|a, b| a.0.cmp(&b.0));
                        let living_json: Vec<serde_json::Value> = living_list
                            .iter()
                            .map(|(lp_id, cnt)| {
                                serde_json::json!({
                                    "polity_id": lp_id,
                                    "operational_planets": cnt,
                                })
                            })
                            .collect();
                        let part_ctx = serde_json::json!({
                            "hh_balance_milli": hh_bal.raw(),
                            "living_polities": living_json,
                        });
                        let part_val = crate::v2::policy_host::eval_world_lua_policy(
                            world,
                            "economy/macro_and_market.lua",
                            "compute_defeated_polity_partition",
                            &part_ctx,
                        )?;
                        if let Some(shares) =
                            part_val.get("shares").and_then(serde_json::Value::as_array)
                        {
                            for row in shares {
                                if let (Some(lp_id), Some(pay_raw)) = (
                                    row.get("polity_id").and_then(serde_json::Value::as_str),
                                    row.get("amount_milli").and_then(serde_json::Value::as_i64),
                                ) {
                                    if pay_raw > 0 {
                                        world.ledger.transfer(
                                            hh_src.clone(),
                                            AccountId::Households(lp_id.to_string()),
                                            Milli(pay_raw),
                                            "危机难民储蓄按星域比例疏散并入",
                                            None,
                                        )?;
                                    }
                                }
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
            if (human_lord_defeated || all_civilizations_extinct)
                && world.game_over_reason.is_none()
            {
                world.game_over_reason = Some(msg);
            }
        }
    }
    drop(_hauler_pre_guard);

    // 7. Zero-zombie-money sweep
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
                let la = world
                    .ledger
                    .balance(&AccountId::Households(a.id.clone()))
                    .raw()
                    + world.ledger.balance(&AccountId::Polity(a.id.clone())).raw();
                let lb = world
                    .ledger
                    .balance(&AccountId::Households(b.id.clone()))
                    .raw()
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

/// Post-recovery receivership check run immediately AFTER `banking::recover_month(world)`.
pub fn lift_solvent_receivership_post_recovery(world: &mut WorldV2) -> Vec<String> {
    let mut notes = Vec::new();
    let fallback_opex = Milli(world.data().i64_at(
        "/economy/macro_and_sectors/corp_monthly_filing/post_recovery_fallback_opex_milli",
        250_000,
    ));
    let recovery_mult = world
        .data()
        .i64_at(
            "/economy/macro_and_sectors/corp_monthly_filing/receivership_recovery_opex_mult",
            2,
        )
        .max(1);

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
            .unwrap_or(fallback_opex);
        if cash_now >= Milli(last_opex.raw().saturating_mul(recovery_mult)) {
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
        ContractBook, ControllerKind, CorpState, ExternalTxKind, GalaxySpec, GovernanceBook,
        IdAllocator, ImperialCharter, PolityState, SimClock, Vic3FiscalPolicy, V2_SCHEMA_VERSION,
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
                infra_build_queue: Vec::new(),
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

        let data = sc_v2_data::types::CompiledV2Data::official_base();
        let markets = init_markets_with_data(&data, &[pid.clone()]);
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
            society: Default::default(),
            runtime_data: Some(data),
            runtime_luts: Some(crate::v2::policy_host::official_base_luts()),
        }
    }

    #[test]
    fn tariffs_subsidies_and_dual_market_preserve_sfc_invariants() {
        let mut w = make_test_world();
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
        let data = w.data_arc();
        w.markets
            .domestic
            .insert(p1.clone(), make_market_book_with_data(&data));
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
            w.assets
                .add_stock(
                    OwnerId::Market(p1.clone()),
                    LocationId::System(w.polities[&p1].capital_system_id.clone()),
                    ItemKey::resource(res),
                    None,
                    Milli::from_int(100),
                )
                .unwrap();
        }
        assert_eq!(open_market_partners(&w, "empire_0"), vec!["empire_1".to_string()]);

        let (imp_min, tar_min, _ship) =
            partner_import_quote(&w, "empire_0", "empire_1", "minerals");
        assert_eq!(tar_min, Milli(600));
        assert!(imp_min.raw() > 2_600);

        let (_imp_al, tar_al, _) = partner_import_quote(&w, "empire_0", "empire_1", "alloys");
        assert_eq!(tar_al, Milli(-550));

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
        assert_eq!(pol_after_tax - pol_before, Milli::from_int(60));

        let posted = w.ledger.tx_count;
        assert!(execute_corp_market_trade(
            &mut w,
            "corp_0",
            "international",
            "buy",
            "alloys",
            Milli::from_int(100)
        )
        .is_err());
        assert_eq!(w.ledger.tx_count, posted);
        w.clock.day = super::super::mobilization::report(&w, "empire_0")
            .freight_return_day
            .unwrap();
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

        w.clock.day = super::super::mobilization::report(&w, "empire_0")
            .freight_return_day
            .unwrap();
        w.ledger.seal();
        let pool = AccountId::DomesticCorpPool(p1.clone());
        let payer = AccountId::Households(p1.clone());
        let funds = w.ledger.balance(&pool);
        w.ledger
            .transfer(pool.clone(), payer.clone(), funds, "fixture", None)
            .unwrap();
        w.markets
            .domestic
            .get_mut(&p1)
            .unwrap()
            .last_monthly_demand
            .insert("minerals".into(), Milli::from_int(10));
        let sell = |w: &mut WorldV2| {
            execute_corp_market_trade(w, "corp_0", "international", "sell", "minerals", Milli::from_int(10))
        };
        let before = w.ledger.tx_count;
        assert!(sell(&mut w).is_err());
        assert_eq!(w.ledger.tx_count, before);
        assert_eq!(import_gap(&w, &p1, "minerals"), Milli::from_int(10));
        w.ledger
            .transfer(payer, pool.clone(), funds, "fixture", None)
            .unwrap();
        sell(&mut w).unwrap();
        assert_eq!(funds - w.ledger.balance(&pool), Milli::from_int(20));
        assert_eq!(import_gap(&w, &p1, "minerals"), Milli::ZERO);
        assert!(sell(&mut w).is_err());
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
        assert!(
            set_planet_routing(&mut w, "empire_0", &cap_pl, cap_sys.clone(), 5000, 4000, 500)
                .is_err()
        );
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

    #[cfg(feature = "lua-runtime")]
    #[test]
    fn bond_coupon_is_expensed_without_restarting_idle_assembly_yards() {
        use crate::v2::policy_host::{PolicyHost, V2LuaPolicyHost};
        use crate::v2::{corp_logistics, engine};
        use std::sync::Arc;

        let base = engine::new_world_v2(
            "idle_assembly".into(),
            &GalaxySpec {
                map_seed: "idle_assembly".into(),
                system_count: 32,
                empire_count: 2,
                use_static_test_map: false,
            },
            "领主".into(),
            "船厂".into(),
            false,
            false,
            Default::default(),
        )
        .unwrap();
        let cid = base.player_corp_id.clone();
        let settle = |mut w: WorldV2, borrow: bool| {
            if borrow {
                corp_logistics::issue_corp_bond(&mut w, &cid, Milli::from_int(100)).unwrap();
            }
            corp_logistics::settle_corp_logistics_and_finance_month(&mut w).unwrap();
            let coupon = w.corps[&cid]
                .science
                .maintenance_summary
                .bond_interest_this_month;
            assert_eq!(coupon > Milli::ZERO, borrow);
            settle_monthly_markets_and_charter(&mut w).unwrap();
            let c = &w.corps[&cid];
            assert_eq!(
                c.science.maintenance_summary.bond_interest_this_month,
                Milli::ZERO
            );
            w.ledger.verify_invariants().unwrap();
            let f = c.filings.last().unwrap();
            (f.wages_and_opex, f.cogs, coupon)
        };
        let (standby, costs, _) = settle(base.clone(), false);
        let (charged, bond_costs, coupon) = settle(base.clone(), true);
        assert_eq!(standby, charged);
        assert_eq!(bond_costs - costs, coupon);

        let mut data = base.data().clone();
        data.bundle_hash.push_str("-active-coupon");
        let rule = data
            .lua_sources
            .get_mut("economy/macro_and_market.lua")
            .unwrap();
        *rule = rule.replace("ctx.passive_expenses_milli or 0", "0");
        let data = Arc::new(data);
        let host = V2LuaPolicyHost::compile_and_bake(data.clone()).unwrap();
        let mut changed = base;
        changed.bundle_hash = data.bundle_hash.clone();
        changed.bind_runtime(data, host.luts());
        assert!(settle(changed, true).0 > standby);
    }

    #[test]
    fn corp_rd_cap_amt_csafe_dividend_payable_and_receivership() {
        let mut w = make_test_world();
        {
            let c = w.corps.get_mut("corp_0").unwrap();
            c.monthly_revenue_acc = Milli::from_int(5_000);
            c.monthly_state_rev_acc = Milli::from_int(4_000);
            c.monthly_cogs_acc = Milli::from_int(1_000);
            c.monthly_rd_acc = Milli::from_int(5_000);
        }
        settle_monthly_markets_and_charter(&mut w).unwrap();
        let c = &w.corps["corp_0"];
        assert!(c.rd_carryforward.raw() > 0);
        let filing = c.filings.last().unwrap();
        assert!(filing.tax_paid.raw() >= Milli::from_int(80).raw());
        assert!(filing.profit_share_paid.raw() > 0);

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

        if let Some(s) = w.galaxy.systems.get_mut(&cap_sys) {
            s.occupied_by = Some(crate::v2::void_swarm::VOID_SWARM_POLITY_ID.to_string());
        }
        if let Some(pl) = w.galaxy.planets.get_mut(&cap_pl) {
            pl.population = 0;
        }
        w.polities.get_mut("empire_0").unwrap().capital_occupied_months = 3;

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

    #[test]
    fn met_peace_polities_trade_with_hot_reloadable_non_pact_surcharge() {
        use crate::v2::policy_host::{PolicyHost, V2LuaPolicyHost};
        use std::sync::Arc;

        let mut w = make_test_world();
        let cap0 = w.polities["empire_0"].capital_system_id.clone();
        // Add a second isolated star system + polity empire_1 connected via neutral hop (unmet at start)
        let mid_sys = "sys_neutral_mid".to_string();
        let cap1 = "sys_emp1_cap".to_string();
        w.galaxy.systems.insert(
            mid_sys.clone(),
            crate::v2::types::SystemNode {
                id: mid_sys.clone(),
                name: "中继星".into(),
                x: 50,
                y: 0,
                star_class: "G".into(),
                neighbors: vec![cap0.clone(), cap1.clone()],
                owner_polity: None,
                occupied_by: None,
                orbital_control_by: None,
                starbase_hp: 0,
                starbase_max_hp: 0,
                is_chokepoint: false,
                is_contested_frontier: false,
                engagement_width: 20,
                blockaded_days: 0,
                planet_ids: vec![],
                surveyed_by: BTreeSet::new(),
                partial_survey_stage_by: BTreeMap::new(),
            },
        );
        w.galaxy.systems.insert(
            cap1.clone(),
            crate::v2::types::SystemNode {
                id: cap1.clone(),
                name: "邻邦母星系".into(),
                x: 100,
                y: 0,
                star_class: "G".into(),
                neighbors: vec![mid_sys.clone()],
                owner_polity: Some("empire_1".into()),
                occupied_by: None,
                orbital_control_by: None,
                starbase_hp: 100_000,
                starbase_max_hp: 100_000,
                is_chokepoint: false,
                is_contested_frontier: false,
                engagement_width: 20,
                blockaded_days: 0,
                planet_ids: vec![],
                surveyed_by: BTreeSet::from(["empire_1".to_string()]),
                partial_survey_stage_by: BTreeMap::new(),
            },
        );
        w.galaxy.systems.get_mut(&cap0).unwrap().neighbors.push(mid_sys);

        let mut pol1 = w.polities["empire_0"].clone();
        pol1.id = "empire_1".into();
        pol1.name = "和平邻邦".into();
        pol1.is_player_lord = false;
        pol1.capital_system_id = cap1.clone();
        pol1.fleets.clear();
        pol1.diplomacy.insert("empire_0".into(), DiplomaticState::Peace);
        w.polities.insert("empire_1".into(), pol1);
        w.polities
            .get_mut("empire_0")
            .unwrap()
            .diplomacy
            .insert("empire_1".into(), DiplomaticState::Peace);
        let data = w.data_arc();
        w.markets
            .domestic
            .insert("empire_1".into(), make_market_book_with_data(&data));
        w.ledger
            .transfer(
                AccountId::External,
                AccountId::DomesticCorpPool("empire_1".into()),
                Milli::from_int(5_000),
                "genesis_emp1_pool",
                Some(ExternalTxKind::Genesis),
            )
            .unwrap();
        w.assets
            .add_stock(
                OwnerId::Market("empire_1".into()),
                LocationId::System(cap1.clone()),
                ItemKey::resource("minerals"),
                None,
                Milli::from_int(100),
            )
            .unwrap();

        // 1. Before first contact -> cannot trade yet
        assert!(!polities_have_met(&w, "empire_0", "empire_1"));
        assert!(open_market_partners(&w, "empire_0").is_empty());

        // 2. Establish first contact via exploration (NO TradePact required!) -> immediately tradable under Peace!
        w.galaxy
            .systems
            .get_mut(&cap1)
            .unwrap()
            .surveyed_by
            .insert("empire_0".into());
        assert!(polities_have_met(&w, "empire_0", "empire_1"));
        assert_eq!(open_market_partners(&w, "empire_0"), vec!["empire_1".to_string()]);

        set_resource_tariff(
            &mut w,
            "empire_0",
            "minerals",
            TariffPolicy::Balanced,
            TariffPolicy::Balanced,
        )
        .unwrap();
        let (_, tar_peace_default, _) =
            partner_import_quote(&w, "empire_0", "empire_1", "minerals");

        // 3. Hot-reload override proof: raising `non_pact_tariff_surcharge_bp` to 2000 bp changes Peace tariff live!
        let mut custom = (*sc_v2_data::types::CompiledV2Data::official_base()).clone();
        custom.bundle_hash = format!("{}-nonpact-2000", custom.bundle_hash);
        *custom
            .merged_json_root
            .pointer_mut("/economy/macro_and_sectors/shipping_and_tariffs/non_pact_tariff_surcharge_bp")
            .unwrap() = serde_json::json!(2000);
        let custom_arc = Arc::new(custom);
        let host = V2LuaPolicyHost::compile_and_bake(custom_arc.clone()).unwrap();
        w.bundle_hash = custom_arc.bundle_hash.clone();
        w.bind_runtime(custom_arc, host.luts());

        let (_, tar_peace_hot, _) = partner_import_quote(&w, "empire_0", "empire_1", "minerals");
        assert!(
            tar_peace_hot > tar_peace_default,
            "Hot-reloading non_pact_tariff_surcharge_bp must immediately raise Peace import tariff ({tar_peace_hot:?} vs {tar_peace_default:?})"
        );

        // 4. Signing TradePact eliminates the non-pact surcharge while keeping real goods trade conserved!
        w.polities
            .get_mut("empire_0")
            .unwrap()
            .diplomacy
            .insert("empire_1".into(), DiplomaticState::TradePact);
        w.polities
            .get_mut("empire_1")
            .unwrap()
            .diplomacy
            .insert("empire_0".into(), DiplomaticState::TradePact);
        let (_, tar_pact, _) = partner_import_quote(&w, "empire_0", "empire_1", "minerals");
        assert!(
            tar_pact < tar_peace_default,
            "TradePact must remove non-pact customs surcharge ({tar_pact:?} < {tar_peace_default:?})"
        );

        execute_corp_market_trade(
            &mut w,
            "corp_0",
            "international",
            "buy",
            "minerals",
            Milli::from_int(10),
        )
        .unwrap();
        w.ledger.verify_invariants().unwrap();
    }
}
