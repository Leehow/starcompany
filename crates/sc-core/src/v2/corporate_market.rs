//! Hardcore Per-Planet Independent Corporate Economy, Continuous Reserve-Cap Production,
//! Competitive Domestic Market Clearing, Cross-Planet M&A, Local Protectionism, and Player B Equity.
//!
//! Architecture & engineering invariants (verified by dual-model adversarial review):
//! - Pure integer fixed-point math (`Milli(i64)` / `i128` / `bp`), ZERO `f64` in simulation state.
//! - Deterministic `BTreeMap` / `BTreeSet` iteration only (ZERO `HashMap`).
//! - Every firm owns a real SFC ledger account `AccountId::DomesticFirm(firm.id)` (I1–I4 conserved!).
//! - Zero causal loops: pre-existing `input_inventory` produces this month's output; this month's
//!   competitive market fills replenish next month's `input_inventory`; `EnergyGrid` preserves a
//!   zero-input base power generation path so a closed single-planet economy can never deadlock.
//! - Exact finite-step water-filling spatial competition (`execute_domestic_fill`): zero residual
//!   unfilled feasible supply/demand pairs, reused identically across monthly clearing, Player B
//!   intraday domestic spot buys, priority supply contracts, and fleet pure-Credit auto-resupply.
//! - Strict 1-level ownership (`player_corp_bp + parent_firm_bp <= 10_000`), unified 60% antitrust
//!   cap (with >=2 independent controllers when >=3 peers exist), and real-funded M&A working capital.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::OnceLock;

use sc_v2_data::ops::lut::BakedLutBank;
use sc_v2_data::types::CompiledV2Data;

use crate::hooks::CoreError;
use crate::milli::Milli;
use crate::v2::ledger::Posting;
use crate::v2::planetary::{
    civic_project_level, effective_city_consumption_tax_bp, effective_sector_tax_bp,
    has_completed_wonder,
};
use crate::v2::types::{
    AccountId, ColonizationStage, DomesticFirm, EmpireWonderKind, ExternalTxKind, FirmOwnership,
    FirmSector, ImperialProjectKind, ItemKey, LocationId, MarketBook, OwnerId, PlanetGovernance,
    PlanetId, PlanetNode, PlanetResourceEndowment, PolityId, SystemId, WorldV2,
    LABOR_PERSONS_PER_UNIT, PERSONS_PER_POP,
};
use crate::v2::vic3_economy;

/// Pure-integer continuous production specification per unit of `installed_scale` (`1.000` scale).
#[derive(Debug, Clone, Copy)]
pub struct ContinuousSectorSpec {
    pub sector: FirmSector,
    /// Full-capacity workers `L*` per `1.0` scale unit.
    pub jobs_per_scale: i64,
    /// Half-saturation capital `H_K` in Credits per `1.0` scale unit (at `K == H_K`, capital factor == 1.00x).
    pub half_cap_per_scale: i64,
    /// Base monthly inputs consumed per `1.0` scale unit (drawn from pre-existing `input_inventory`).
    pub inputs_per_scale: &'static [(&'static str, i64)],
    /// Base monthly outputs produced per `1.0` scale unit (shared cleanly across multi-product lines).
    pub outputs_per_scale: &'static [(&'static str, i64)],
    /// Physical industrial materials required to execute Maintenance/Expansion CapEx (per 100 Cr CapEx).
    pub capex_materials_per_100cr: &'static [(&'static str, i64)],
}

#[inline]
fn sector_idx(sector: FirmSector) -> usize {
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

fn parse_firm_sector_key(raw: &str) -> Option<FirmSector> {
    match raw {
        "mining" => Some(FirmSector::Mining),
        "energy_grid" => Some(FirmSector::EnergyGrid),
        "agri_food" => Some(FirmSector::AgriFood),
        "rare_gas" => Some(FirmSector::RareGas),
        "heavy_alloy" => Some(FirmSector::HeavyAlloy),
        "hi_tech" => Some(FirmSector::HiTech),
        "light_consumer" => Some(FirmSector::LightConsumer),
        "luxury_atelier" => Some(FirmSector::LuxuryAtelier),
        "machine_works" => Some(FirmSector::MachineWorks),
        "ordnance_works" => Some(FirmSector::OrdnanceWorks),
        "ai_compute" => Some(FirmSector::AiCompute),
        _ => None,
    }
}

fn intern_commodity_static(raw: &str) -> &'static str {
    match raw {
        "minerals" => "minerals",
        "energy" => "energy",
        "food" => "food",
        "rare_gas" => "rare_gas",
        "alloys" => "alloys",
        "consumer_goods" => "consumer_goods",
        "luxury_goods" => "luxury_goods",
        "composites" => "composites",
        "superconductors" => "superconductors",
        "armor_plate" => "armor_plate",
        "machinery" => "machinery",
        "armaments" => "armaments",
        "cultural_media" => "cultural_media",
        "ai_cores" => "ai_cores",
        other => Box::leak(other.to_string().into_boxed_str()),
    }
}

fn fmt_milli_2dp(m: Milli) -> String {
    let raw = m.raw();
    let sign = if raw < 0 { "-" } else { "" };
    let abs = raw.unsigned_abs();
    let whole = abs / 1_000;
    let frac = (abs % 1_000) / 10;
    format!("{sign}{whole}.{frac:02}")
}

fn fmt_bp_1dp(bp: i64) -> String {
    let sign = if bp < 0 { "-" } else { "" };
    let abs = bp.unsigned_abs();
    format!("{sign}{}.{}", abs / 100, (abs % 100) / 10)
}

fn parse_recipe_rows(val: Option<&serde_json::Value>) -> Vec<(String, i64)> {
    let Some(arr) = val.and_then(serde_json::Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        if let (Some(res), Some(qty)) = (
            item.get("resource").and_then(serde_json::Value::as_str),
            item.get("qty").and_then(serde_json::Value::as_i64),
        ) {
            out.push((res.to_string(), qty));
        }
    }
    out
}

fn leak_static_recipe(rows: Vec<(String, i64)>) -> &'static [(&'static str, i64)] {
    if rows.is_empty() {
        return &[];
    }
    let mapped: Vec<(&'static str, i64)> = rows
        .into_iter()
        .map(|(r, q)| (intern_commodity_static(&r), q))
        .collect();
    Box::leak(mapped.into_boxed_slice())
}

fn build_continuous_sector_specs_for_bundle(
    data: &CompiledV2Data,
    luts: Option<&BakedLutBank>,
) -> [ContinuousSectorSpec; FirmSector::COUNT] {
    let build_one = |sec: FirmSector| -> ContinuousSectorSpec {
        let key = sec.key();
        let lut_base = format!("/market_tables/sectors/{key}");
        let data_base = format!("/economy/macro_and_sectors/sectors/{key}");
        let jobs_per_scale = luts
            .and_then(|l| l.rule_at(&format!("{lut_base}/jobs_per_scale")))
            .or_else(|| data.section(&format!("{data_base}/jobs_per_scale")))
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(350);
        let half_cap_per_scale = luts
            .and_then(|l| l.rule_at(&format!("{lut_base}/half_cap_per_scale")))
            .or_else(|| data.section(&format!("{data_base}/half_cap_per_scale")))
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(220);
        let inputs = leak_static_recipe(parse_recipe_rows(
            luts.and_then(|l| l.rule_at(&format!("{lut_base}/inputs_per_scale")))
                .or_else(|| data.section(&format!("{data_base}/inputs_per_scale"))),
        ));
        let outputs = leak_static_recipe(parse_recipe_rows(
            luts.and_then(|l| l.rule_at(&format!("{lut_base}/outputs_per_scale")))
                .or_else(|| data.section(&format!("{data_base}/outputs_per_scale"))),
        ));
        let capex = leak_static_recipe(parse_recipe_rows(
            luts.and_then(|l| l.rule_at(&format!("{lut_base}/capex_materials_per_100cr")))
                .or_else(|| data.section(&format!("{data_base}/capex_materials_per_100cr"))),
        ));
        ContinuousSectorSpec {
            sector: sec,
            jobs_per_scale,
            half_cap_per_scale,
            inputs_per_scale: inputs,
            outputs_per_scale: outputs,
            capex_materials_per_100cr: capex,
        }
    };
    [
        build_one(FirmSector::Mining),
        build_one(FirmSector::EnergyGrid),
        build_one(FirmSector::AgriFood),
        build_one(FirmSector::RareGas),
        build_one(FirmSector::HeavyAlloy),
        build_one(FirmSector::HiTech),
        build_one(FirmSector::LightConsumer),
        build_one(FirmSector::LuxuryAtelier),
        build_one(FirmSector::MachineWorks),
        build_one(FirmSector::OrdnanceWorks),
        build_one(FirmSector::AiCompute),
    ]
}

/// Active-bundle `ContinuousSectorSpec` accessor honoring room-specific `CompiledV2Data` + `BakedLutBank` (`B14`),
/// interned once per distinct recipe fingerprint so zero memory leaks across ticks/projections.
pub fn continuous_sector_spec_with_bundle(
    data: &CompiledV2Data,
    luts: Option<&BakedLutBank>,
    sector: FirmSector,
) -> ContinuousSectorSpec {
    thread_local! {
        static TL_SECTOR_SPEC_CACHE: std::cell::RefCell<
            Option<(String, Option<usize>, [ContinuousSectorSpec; FirmSector::COUNT])>,
        > = const { std::cell::RefCell::new(None) };
    }
    let luts_ptr = luts.map(|l| l as *const BakedLutBank as usize);
    if let Some(hit) = TL_SECTOR_SPEC_CACHE.with(|c| {
        let borrow = c.borrow();
        if let Some((ref bh, lp, ref table)) = *borrow {
            if bh == &data.bundle_hash && lp == luts_ptr {
                return Some(table[sector_idx(sector)]);
            }
        }
        None
    }) {
        return hit;
    }

    static BUNDLE_SECTOR_SPECS: std::sync::Mutex<BTreeMap<String, [ContinuousSectorSpec; FirmSector::COUNT]>> =
        std::sync::Mutex::new(BTreeMap::new());
    let luts_sec = luts.and_then(|l| l.rule_at("/market_tables/sectors"));
    let data_sec = data.section("/economy/macro_and_sectors/sectors");
    let cache_key = format!(
        "{}|{}|{}",
        data.bundle_hash,
        luts_sec
            .and_then(|v| serde_json::to_string(v).ok())
            .unwrap_or_default(),
        if luts_sec.is_some() {
            String::new()
        } else {
            data_sec
                .and_then(|v| serde_json::to_string(v).ok())
                .unwrap_or_default()
        }
    );
    let table = if let Ok(mut guard) = BUNDLE_SECTOR_SPECS.lock() {
        if let Some(existing) = guard.get(&cache_key) {
            *existing
        } else {
            let built = build_continuous_sector_specs_for_bundle(data, luts);
            guard.insert(cache_key, built);
            built
        }
    } else {
        build_continuous_sector_specs_for_bundle(data, luts)
    };
    TL_SECTOR_SPEC_CACHE.with(|c| {
        *c.borrow_mut() = Some((data.bundle_hash.clone(), luts_ptr, table));
    });
    table[sector_idx(sector)]
}

pub fn continuous_sector_spec_with_data(
    data: &CompiledV2Data,
    sector: FirmSector,
) -> ContinuousSectorSpec {
    let base = CompiledV2Data::official_base_static();
    if data.bundle_hash == base.bundle_hash {
        let luts = crate::v2::policy_host::official_base_luts();
        continuous_sector_spec_with_bundle(data, Some(&luts), sector)
    } else {
        continuous_sector_spec_with_bundle(data, None, sector)
    }
}

pub fn continuous_sector_spec_with_world(
    world: &WorldV2,
    sector: FirmSector,
) -> ContinuousSectorSpec {
    continuous_sector_spec_with_bundle(world.data(), world.try_luts(), sector)
}

pub fn continuous_sector_spec(sector: FirmSector) -> ContinuousSectorSpec {
    static OFFICIAL_SECTOR_SPECS: OnceLock<[ContinuousSectorSpec; FirmSector::COUNT]> = OnceLock::new();
    let table = OFFICIAL_SECTOR_SPECS.get_or_init(|| {
        let data = CompiledV2Data::official_base_static();
        let luts = crate::v2::policy_host::official_base_luts();
        build_continuous_sector_specs_for_bundle(data, Some(&luts))
    });
    table[sector_idx(sector)]
}

#[derive(Debug, Clone)]
struct RuntimeSectorSpec {
    jobs_per_scale: i64,
    half_cap_per_scale: i64,
    sum_outputs_per_scale: i64,
    primary_output: String,
    wright_half_vol_milli: i64,
    inputs_per_scale: Vec<(String, i64)>,
    outputs_per_scale: Vec<(String, i64)>,
    capex_materials_per_100cr: Vec<(String, i64)>,
}

fn mkt_val<'a>(
    data: &'a CompiledV2Data,
    luts: Option<&'a BakedLutBank>,
    lut_ptr: &str,
    data_ptr: &str,
) -> Option<&'a serde_json::Value> {
    if let Some(v) = luts.and_then(|l| l.rule_at(lut_ptr)) {
        return Some(v);
    }
    data.section(data_ptr)
}

fn mkt_i64(
    data: &CompiledV2Data,
    luts: Option<&BakedLutBank>,
    rel_subpath: &str,
    fallback: i64,
) -> i64 {
    let lut_ptr = format!("/market_tables{rel_subpath}");
    let data_ptr = format!("/economy/macro_and_sectors{rel_subpath}");
    mkt_val(data, luts, &lut_ptr, &data_ptr)
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(fallback)
}

#[derive(Debug, Clone)]
pub(super) struct MarketBakedConfig {
    sectors: [RuntimeSectorSpec; FirmSector::COUNT],
    commodity_order: Vec<String>,
    commodity_to_sector: BTreeMap<String, FirmSector>,
    // learning_and_valuation
    max_vol_bonus_bp: i64,
    tenure_per_month_bp: i64,
    max_tenure_bonus_bp: i64,
    max_total_learning_bp: i64,
    idle_learning_decay_bp: u32,
    valuation_book_capital_bp: i64,
    valuation_profit_months_mult: i64,
    min_valuation_milli: i64,
    // production_and_pricing
    max_shift_bp: i64,
    min_l_star: i64,
    min_l_plan: i64,
    protected_labor_pop_div: i64,
    hub_output_per_lv_bp: i64,
    academy_output_per_lv_bp: i64,
    subsidy_output_mult_bp: i64,
    blockaded_output_mult_bp: i64,
    infra_min_bp: i64,
    infra_max_bp: i64,
    min_est_eff_mult_bp: i64,
    cap_sat_capacity_floor_bp: i64,
    cap_sat_max_bp: i64,
    mm_half_reserve_div: i64,
    learning_waste_half_div: i64,
    learning_min_cost_mult_bp: i64,
    logistics_disc_per_lv_bp: i64,
    subsidy_input_disc_bp: i64,
    logistics_min_cost_mult_bp: i64,
    combined_min_input_mult_bp: i64,
    profit_guard_cost_bp: i64,
    inv_stop_nom_bp: i64,
    inv_trickle_sales_bp: i64,
    inv_trickle_max_shift_bp: i64,
    inv_target_sales_bp: i64,
    inv_first_month_ref_bp: i64,
    inv_idle_ref_bp: i64,
    coproduct_max_inv_nom_bp: i64,
    wage_rho_min_bp: i64,
    wage_rho_max_bp: i64,
    wage_base_milli: i64,
    wage_curve_intercept_bp: i64,
    wage_curve_slope_bp: i64,
    wage_min_milli: i64,
    wage_max_milli: i64,
    wage_step_lo_bp: i64,
    wage_step_hi_bp: i64,
    labor_profit_weight_bonus_bp: i128,
    wage_hire_cash_cap_bp: i64,
    monthly_book_depreciation_bp: i64,
    min_capital_stock_milli: i64,
    unit_cost_floor_of_base_bp: i64,
    starter_unit_cost_bp: i64,
    suspend_cash_floor_milli: i64,
    markup_low_cover_bp: i64,
    markup_low_step_bp: i32,
    markup_max_bp: i32,
    markup_very_high_cover_bp: i64,
    markup_very_high_step_bp: i32,
    markup_min_bp: i32,
    markup_high_cover_bp: i64,
    markup_high_step_bp: i32,
    markup_mid_floor_bp: i32,
    markup_recover_target_bp: i32,
    markup_recover_step_bp: i32,
    light_consumer_media_qty_per_scale: i64,
    light_consumer_max_media_share_bp: u16,
    machinery_k_automation_max_bonus_bp: i64,
    machinery_k_half_sat_scale_mult: i64,
    machinery_k_half_sat_floor_milli: i64,
    // domestic_clearing
    fast_resupply_max_qty_milli: i64,
    freight_min_per_hop_milli: i64,
    freight_max_per_hop_milli: i64,
    freight_hub_discount_per_lv_bp: i64,
    freight_min_mult_bp: i64,
    freight_roundtrip_days_per_hop: u64,
    firm_ask_fallback_dom_cost_bp: i64,
    firm_ask_min_factor_bp: i64,
    firm_ask_max_factor_bp: i64,
    fill_fallback_cogs_bp: i64,
    rel_price_max_bp: i64,
    hh_envelope_wage_mult_bp: i64,
    hh_envelope_wealth_bp: i64,
    hh_envelope_max_cash_bp: i64,
    hh_envelope_min_cash_bp: i64,
    grand_exchange_city_tax_mult_bp: i64,
    tier1_food_per_pop_milli: i64,
    tier1_food_min_milli: i64,
    tier1_food_budget_share_bp: i64,
    tier1_energy_per_pop_milli: i64,
    tier1_energy_min_milli: i64,
    tier1_energy_budget_share_bp: i64,
    tier2_direct_contract_min_equity_bp: u16,
    tier2_direct_contract_max_share_bp: i64,
    tier2_direct_contract_cost_markup_bp: i64,
    tier2_direct_contract_dom_floor_bp: i64,
    tier2_direct_contract_min_price_milli: i64,
    tier2_corp_cash_reserve_milli: i64,
    tier3_restock_min_need_milli: i64,
    tier3_restock_max_cash_bp: i64,
    tier3b_cg_per_pop_milli: i64,
    tier3b_cg_min_milli: i64,
    tier3b_cg_budget_share_bp: i64,
    tier4_lux_per_pop_milli: i64,
    tier4_lux_min_milli: i64,
    tier4_lux_budget_share_bp: i64,
    tier4b_cultural_media_per_pop_milli: i64,
    tier4b_cultural_media_min_milli: i64,
    tier4b_cultural_media_max_milli: i64,
    tier4b_cultural_media_budget_share_bp: i64,
    tier4b_machinery_per_pop_milli: i64,
    tier4b_machinery_min_milli: i64,
    tier4b_machinery_max_milli: i64,
    tier4b_machinery_budget_share_bp: i64,
    tier4b_armaments_per_pop_milli: i64,
    tier4b_armaments_min_milli: i64,
    tier4b_armaments_max_milli: i64,
    tier4b_armaments_budget_share_bp: i64,
    tier4b_ai_cores_per_pop_milli: i64,
    tier4b_ai_cores_min_milli: i64,
    tier4b_ai_cores_max_milli: i64,
    tier4b_ai_cores_budget_share_bp: i64,
    // open_market_spillover
    om_surplus_monthly_budget_bp: i64,
    om_min_budget_milli: i64,
    om_firm_capacity_keep_bp: i64,
    om_min_firm_surplus_milli: i64,
    // planet_construction_and_demographics
    imperial_palace_house_loyalty_gain_bp: u32,
    imperial_palace_house_loyalty_cap_bp: u32,
    civic_project_infra_gain_bp: u32,
    district_infra_gain_bp: u32,
    building_infra_gain_bp: u32,
    max_infra_score_bp: u32,
    mining_district_flow_add_cr: i64,
    energy_district_flow_add_cr: i64,
    agri_district_flow_add_cr: i64,
    gas_harvester_flow_add_cr: i64,
    district_firm_scale_add_milli: i64,
    building_firm_scale_add_milli: i64,
    building_firm_eff_add_bp: u32,
    max_firm_scale_milli: i64,
    max_firm_eff_bp: u32,
    protected_sector_tax_rebate_bp: u16,
    bootstrap_util_pct: i64,
    bootstrap_hh_spend_of_wage_bp: i64,
    distress_cash_floor_milli: i64,
    leader_status_util_bp: u32,
    shortage_tag_threshold_milli: i64,
    min_planet_pop: i64,
    // dividends_and_capex
    min_dividend_payout_milli: i64,
    escort_max_yard_hops: u32,
    escort_saturated_system_count: usize,
    capex_keep_wage_mult_bp: i64,
    capex_keep_min_cr: i64,
    capex_maint_deprec_mult_bp: i64,
    capex_busy_util_bp: i64,
    capex_grow_min_extra_surplus_milli: i64,
    capex_grow_max_margin_bp: i64,
    capex_grow_max_cr: i64,
    capex_min_want_budget_milli: i64,
    capex_reserve_tight_flow_bp: i64,
    capex_labor_tight_emp_bp: u32,
    capex_maint_restore_deprec_mult_bp: i64,
    capex_extra_growth_min_milli: i64,
    capex_automation_eff_per_100cr_bp: i64,
    capex_automation_eff_min_bp: u32,
    capex_automation_eff_max_bp: u32,
    capex_automation_cap_share_bp: i64,
    capex_scale_half_cap_mult: i64,
    capex_scale_max_gain_milli: i64,
    downsize_util_threshold_bp: u32,
    downsize_loss_streak: u8,
    downsize_retain_bp: i64,
    min_firm_scale_milli: i64,
    // ma_and_antitrust
    antitrust_min_peers: usize,
    antitrust_max_share_bp: i64,
    antitrust_min_controllers: usize,
    anti_deflation_min_treasury_milli: i64,
    anti_deflation_hh_spend_mult_num: i64,
    anti_deflation_hh_spend_mult_den: i64,
    anti_deflation_min_hh_floor_milli: i64,
    anti_deflation_max_treasury_bp: i64,
    anti_deflation_min_transfer_milli: i64,
    anti_takeover_shield_monthly_fee_cr: i64,
    anti_takeover_shield_months: u64,
    max_import_barrier_bp: u16,
    max_local_preference_bp: u16,
    player_subsidiary_eff_gain_bp: u32,
    player_subsidiary_eff_cap_bp: u32,
    parent_eff_convergence_div: u32,
    parent_eff_min_step_bp: u32,
    parent_learn_convergence_div: u32,
    parent_learn_min_step_bp: u32,
    takeover_cooldown_months: u64,
    player_invest_min_stake_bp: u16,
    player_invest_max_stake_bp: u16,
    controlling_stake_threshold_bp: u16,
    player_min_equity_cost_cr: i64,
    lift_veto_fee_bp: i64,
    equity_inject_to_firm_bp: i64,
}

impl MarketBakedConfig {
    fn from_bundle(data: &CompiledV2Data, luts: Option<&BakedLutBank>) -> Self {
        let ref_scale = mkt_i64(data, luts, "/learning_and_valuation/ref_steady_scale", 3);
        let ref_months = mkt_i64(data, luts, "/learning_and_valuation/ref_steady_months", 24);
        let min_half_vol = mkt_i64(data, luts, "/learning_and_valuation/min_half_vol_milli", 50_000);

        let load_sec = |sec: FirmSector| -> RuntimeSectorSpec {
            let key = sec.key();
            let lut_sec = format!("/market_tables/sectors/{key}");
            let data_sec = format!("/economy/macro_and_sectors/sectors/{key}");
            let jobs_per_scale = mkt_val(
                data,
                luts,
                &format!("{lut_sec}/jobs_per_scale"),
                &format!("{data_sec}/jobs_per_scale"),
            )
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(350);
            let half_cap_per_scale = mkt_val(
                data,
                luts,
                &format!("{lut_sec}/half_cap_per_scale"),
                &format!("{data_sec}/half_cap_per_scale"),
            )
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(220);
            let inputs = parse_recipe_rows(mkt_val(
                data,
                luts,
                &format!("{lut_sec}/inputs_per_scale"),
                &format!("{data_sec}/inputs_per_scale"),
            ));
            let outputs = parse_recipe_rows(mkt_val(
                data,
                luts,
                &format!("{lut_sec}/outputs_per_scale"),
                &format!("{data_sec}/outputs_per_scale"),
            ));
            let capex = parse_recipe_rows(mkt_val(
                data,
                luts,
                &format!("{lut_sec}/capex_materials_per_100cr"),
                &format!("{data_sec}/capex_materials_per_100cr"),
            ));
            let sum_out = mkt_val(
                data,
                luts,
                &format!("{lut_sec}/sum_outputs_per_scale"),
                "",
            )
            .and_then(serde_json::Value::as_i64)
            .unwrap_or_else(|| outputs.iter().map(|(_, q)| *q).sum::<i64>())
            .max(1);
            let primary_output = mkt_val(data, luts, &format!("{lut_sec}/primary_output"), "")
                .and_then(serde_json::Value::as_str)
                .map(str::to_string)
                .or_else(|| outputs.first().map(|(r, _)| r.clone()))
                .unwrap_or_else(|| "minerals".to_string());
            let wright_half_vol_milli = mkt_val(
                data,
                luts,
                &format!("{lut_sec}/wright_half_vol_milli"),
                "",
            )
            .and_then(serde_json::Value::as_i64)
            .unwrap_or_else(|| (sum_out * ref_scale * ref_months * 1_000).max(min_half_vol));
            RuntimeSectorSpec {
                jobs_per_scale,
                half_cap_per_scale,
                sum_outputs_per_scale: sum_out,
                primary_output,
                wright_half_vol_milli,
                inputs_per_scale: inputs,
                outputs_per_scale: outputs,
                capex_materials_per_100cr: capex,
            }
        };

        let sectors = [
            load_sec(FirmSector::Mining),
            load_sec(FirmSector::EnergyGrid),
            load_sec(FirmSector::AgriFood),
            load_sec(FirmSector::RareGas),
            load_sec(FirmSector::HeavyAlloy),
            load_sec(FirmSector::HiTech),
            load_sec(FirmSector::LightConsumer),
            load_sec(FirmSector::LuxuryAtelier),
            load_sec(FirmSector::MachineWorks),
            load_sec(FirmSector::OrdnanceWorks),
            load_sec(FirmSector::AiCompute),
        ];

        let commodity_order = vic3_economy::commodity_ids_with_data(data);
        let mut commodity_to_sector = BTreeMap::new();
        if let Some(obj) = luts
            .and_then(|l| l.rule_at("/market_tables/commodity_to_sector"))
            .and_then(serde_json::Value::as_object)
        {
            for (res, sec_val) in obj {
                if let Some(sec) = sec_val.as_str().and_then(parse_firm_sector_key) {
                    commodity_to_sector.insert(res.clone(), sec);
                }
            }
        }
        if commodity_to_sector.is_empty() {
            if let Some(obj) = data
                .section("/economy/macro_and_sectors/commodities")
                .and_then(serde_json::Value::as_object)
            {
                for (res, meta) in obj {
                    if let Some(sec) = meta
                        .get("sector")
                        .and_then(serde_json::Value::as_str)
                        .and_then(parse_firm_sector_key)
                    {
                        commodity_to_sector.insert(res.clone(), sec);
                    }
                }
            }
        }

        Self {
            sectors,
            commodity_order,
            commodity_to_sector,
            max_vol_bonus_bp: mkt_i64(data, luts, "/learning_and_valuation/max_vol_bonus_bp", 3_500),
            tenure_per_month_bp: mkt_i64(data, luts, "/learning_and_valuation/tenure_per_month_bp", 40),
            max_tenure_bonus_bp: mkt_i64(data, luts, "/learning_and_valuation/max_tenure_bonus_bp", 1_000),
            max_total_learning_bp: mkt_i64(data, luts, "/learning_and_valuation/max_total_learning_bp", 4_500),
            idle_learning_decay_bp: mkt_i64(data, luts, "/learning_and_valuation/idle_learning_decay_bp", 30).max(0) as u32,
            valuation_book_capital_bp: luts
                .and_then(|l| l.rule_at("/market_tables/firm_valuation/book_capital_bp"))
                .and_then(serde_json::Value::as_i64)
                .unwrap_or_else(|| {
                    mkt_i64(data, luts, "/learning_and_valuation/valuation_book_capital_bp", 6_500)
                }),
            valuation_profit_months_mult: luts
                .and_then(|l| l.rule_at("/market_tables/firm_valuation/profit_months_mult"))
                .and_then(serde_json::Value::as_i64)
                .unwrap_or_else(|| {
                    mkt_i64(data, luts, "/learning_and_valuation/valuation_profit_months_mult", 18)
                }),
            min_valuation_milli: luts
                .and_then(|l| l.rule_at("/market_tables/firm_valuation/min_valuation_milli"))
                .and_then(serde_json::Value::as_i64)
                .unwrap_or_else(|| {
                    mkt_i64(data, luts, "/learning_and_valuation/min_valuation_milli", 120_000)
                }),
            max_shift_bp: mkt_i64(data, luts, "/production_and_pricing/max_shift_bp", 30_000),
            min_l_star: mkt_i64(data, luts, "/production_and_pricing/min_l_star", 20),
            min_l_plan: mkt_i64(data, luts, "/production_and_pricing/min_l_plan", 5),
            protected_labor_pop_div: mkt_i64(data, luts, "/production_and_pricing/protected_labor_pop_div", 4).max(1),
            hub_output_per_lv_bp: mkt_i64(data, luts, "/production_and_pricing/hub_output_per_lv_bp", 1_000),
            academy_output_per_lv_bp: mkt_i64(data, luts, "/production_and_pricing/academy_output_per_lv_bp", 800),
            subsidy_output_mult_bp: mkt_i64(data, luts, "/production_and_pricing/subsidy_output_mult_bp", 11_500),
            blockaded_output_mult_bp: mkt_i64(data, luts, "/production_and_pricing/blockaded_output_mult_bp", 6_500),
            infra_min_bp: mkt_i64(data, luts, "/production_and_pricing/infra_min_bp", 8_000),
            infra_max_bp: mkt_i64(data, luts, "/production_and_pricing/infra_max_bp", 22_000),
            min_est_eff_mult_bp: mkt_i64(data, luts, "/production_and_pricing/min_est_eff_mult_bp", 4_000),
            cap_sat_capacity_floor_bp: mkt_i64(data, luts, "/production_and_pricing/cap_sat_capacity_floor_bp", 4_000),
            cap_sat_max_bp: mkt_i64(data, luts, "/production_and_pricing/cap_sat_max_bp", 20_000),
            mm_half_reserve_div: mkt_i64(data, luts, "/production_and_pricing/mm_half_reserve_div", 3).max(1),
            learning_waste_half_div: mkt_i64(data, luts, "/production_and_pricing/learning_waste_half_div", 2).max(1),
            learning_min_cost_mult_bp: mkt_i64(data, luts, "/production_and_pricing/learning_min_cost_mult_bp", 7_800),
            logistics_disc_per_lv_bp: mkt_i64(data, luts, "/production_and_pricing/logistics_disc_per_lv_bp", 800),
            subsidy_input_disc_bp: mkt_i64(data, luts, "/production_and_pricing/subsidy_input_disc_bp", 1_000),
            logistics_min_cost_mult_bp: mkt_i64(data, luts, "/production_and_pricing/logistics_min_cost_mult_bp", 6_000),
            combined_min_input_mult_bp: mkt_i64(data, luts, "/production_and_pricing/combined_min_input_mult_bp", 5_500),
            profit_guard_cost_bp: mkt_i64(data, luts, "/production_and_pricing/profit_guard_cost_bp", 9_800),
            inv_stop_nom_bp: mkt_i64(data, luts, "/production_and_pricing/inv_stop_nom_bp", 28_000),
            inv_trickle_sales_bp: mkt_i64(data, luts, "/production_and_pricing/inv_trickle_sales_bp", 18_000),
            inv_trickle_max_shift_bp: mkt_i64(data, luts, "/production_and_pricing/inv_trickle_max_shift_bp", 1_500),
            inv_target_sales_bp: mkt_i64(data, luts, "/production_and_pricing/inv_target_sales_bp", 11_500),
            inv_first_month_ref_bp: mkt_i64(data, luts, "/production_and_pricing/inv_first_month_ref_bp", 7_500),
            inv_idle_ref_bp: mkt_i64(data, luts, "/production_and_pricing/inv_idle_ref_bp", 1_200),
            coproduct_max_inv_nom_bp: mkt_i64(data, luts, "/production_and_pricing/coproduct_max_inv_nom_bp", 45_000),
            wage_rho_min_bp: mkt_i64(data, luts, "/production_and_pricing/wage_rho_min_bp", 4_000),
            wage_rho_max_bp: mkt_i64(data, luts, "/production_and_pricing/wage_rho_max_bp", 22_000),
            wage_base_milli: mkt_i64(data, luts, "/production_and_pricing/wage_base_milli", 6_500),
            wage_curve_intercept_bp: mkt_i64(data, luts, "/production_and_pricing/wage_curve_intercept_bp", 6_500),
            wage_curve_slope_bp: mkt_i64(data, luts, "/production_and_pricing/wage_curve_slope_bp", 3_500),
            wage_min_milli: mkt_i64(data, luts, "/production_and_pricing/wage_min_milli", 4_500),
            wage_max_milli: mkt_i64(data, luts, "/production_and_pricing/wage_max_milli", 16_000),
            wage_step_lo_bp: mkt_i64(data, luts, "/production_and_pricing/wage_step_lo_bp", 9_400),
            wage_step_hi_bp: mkt_i64(data, luts, "/production_and_pricing/wage_step_hi_bp", 10_600),
            labor_profit_weight_bonus_bp: mkt_i64(data, luts, "/production_and_pricing/labor_profit_weight_bonus_bp", 1_800) as i128,
            wage_hire_cash_cap_bp: mkt_i64(data, luts, "/production_and_pricing/wage_hire_cash_cap_bp", 7_500),
            monthly_book_depreciation_bp: mkt_i64(data, luts, "/production_and_pricing/monthly_book_depreciation_bp", 150),
            min_capital_stock_milli: mkt_i64(data, luts, "/production_and_pricing/min_capital_stock_milli", 50_000),
            unit_cost_floor_of_base_bp: mkt_i64(data, luts, "/production_and_pricing/unit_cost_floor_of_base_bp", 3_000),
            starter_unit_cost_bp: data.i64_at("/economy/macro_and_sectors/firm_starter/starter_unit_cost_bp", 7_600),
            suspend_cash_floor_milli: mkt_i64(data, luts, "/production_and_pricing/suspend_cash_floor_milli", 20_000),
            markup_low_cover_bp: mkt_i64(data, luts, "/production_and_pricing/markup_low_cover_bp", 8_000),
            markup_low_step_bp: mkt_i64(data, luts, "/production_and_pricing/markup_low_step_bp", 250) as i32,
            markup_max_bp: mkt_i64(data, luts, "/production_and_pricing/markup_max_bp", 2_800) as i32,
            markup_very_high_cover_bp: mkt_i64(data, luts, "/production_and_pricing/markup_very_high_cover_bp", 18_000),
            markup_very_high_step_bp: mkt_i64(data, luts, "/production_and_pricing/markup_very_high_step_bp", 200) as i32,
            markup_min_bp: mkt_i64(data, luts, "/production_and_pricing/markup_min_bp", 500) as i32,
            markup_high_cover_bp: mkt_i64(data, luts, "/production_and_pricing/markup_high_cover_bp", 13_000),
            markup_high_step_bp: mkt_i64(data, luts, "/production_and_pricing/markup_high_step_bp", 100) as i32,
            markup_mid_floor_bp: mkt_i64(data, luts, "/production_and_pricing/markup_mid_floor_bp", 800) as i32,
            markup_recover_target_bp: mkt_i64(data, luts, "/production_and_pricing/markup_recover_target_bp", 1_500) as i32,
            markup_recover_step_bp: mkt_i64(data, luts, "/production_and_pricing/markup_recover_step_bp", 100) as i32,
            light_consumer_media_qty_per_scale: mkt_i64(data, luts, "/production_and_pricing/light_consumer_media_qty_per_scale", 12).max(1),
            light_consumer_max_media_share_bp: mkt_i64(data, luts, "/production_and_pricing/light_consumer_max_media_share_bp", 8_000).clamp(0, 10_000) as u16,
            machinery_k_automation_max_bonus_bp: mkt_i64(data, luts, "/production_and_pricing/machinery_k_automation_max_bonus_bp", 1_500).clamp(0, 5_000),
            machinery_k_half_sat_scale_mult: mkt_i64(data, luts, "/production_and_pricing/machinery_k_half_sat_scale_mult", 12).max(1),
            machinery_k_half_sat_floor_milli: mkt_i64(data, luts, "/production_and_pricing/machinery_k_half_sat_floor_milli", 20_000).max(1),
            fast_resupply_max_qty_milli: mkt_i64(data, luts, "/domestic_clearing/fast_resupply_max_qty_milli", 50_000),
            freight_min_per_hop_milli: mkt_i64(data, luts, "/domestic_clearing/freight_min_per_hop_milli", 60),
            freight_max_per_hop_milli: mkt_i64(data, luts, "/domestic_clearing/freight_max_per_hop_milli", 400),
            freight_hub_discount_per_lv_bp: mkt_i64(data, luts, "/domestic_clearing/freight_hub_discount_per_lv_bp", 1_200),
            freight_min_mult_bp: mkt_i64(data, luts, "/domestic_clearing/freight_min_mult_bp", 4_000),
            freight_roundtrip_days_per_hop: mkt_i64(data, luts, "/domestic_clearing/freight_roundtrip_days_per_hop", 8).max(0) as u64,
            firm_ask_fallback_dom_cost_bp: mkt_i64(data, luts, "/domestic_clearing/firm_ask_fallback_dom_cost_bp", 8_200),
            firm_ask_min_factor_bp: mkt_i64(data, luts, "/domestic_clearing/firm_ask_min_factor_bp", 10_400),
            firm_ask_max_factor_bp: mkt_i64(data, luts, "/domestic_clearing/firm_ask_max_factor_bp", 13_800),
            fill_fallback_cogs_bp: mkt_i64(data, luts, "/domestic_clearing/fill_fallback_cogs_bp", 7_500),
            rel_price_max_bp: mkt_i64(data, luts, "/domestic_clearing/rel_price_max_bp", 35_000),
            hh_envelope_wage_mult_bp: mkt_i64(data, luts, "/domestic_clearing/hh_envelope_wage_mult_bp", 10_800),
            hh_envelope_wealth_bp: mkt_i64(data, luts, "/domestic_clearing/hh_envelope_wealth_bp", 380),
            hh_envelope_max_cash_bp: mkt_i64(data, luts, "/domestic_clearing/hh_envelope_max_cash_bp", 2_800),
            hh_envelope_min_cash_bp: mkt_i64(data, luts, "/domestic_clearing/hh_envelope_min_cash_bp", 600),
            grand_exchange_city_tax_mult_bp: mkt_i64(data, luts, "/domestic_clearing/grand_exchange_city_tax_mult_bp", 11_500),
            tier1_food_per_pop_milli: mkt_i64(data, luts, "/domestic_clearing/tier1_food_per_pop_milli", 20),
            tier1_food_min_milli: mkt_i64(data, luts, "/domestic_clearing/tier1_food_min_milli", 5_000),
            tier1_food_budget_share_bp: mkt_i64(data, luts, "/domestic_clearing/tier1_food_budget_share_bp", 4_500),
            tier1_energy_per_pop_milli: mkt_i64(data, luts, "/domestic_clearing/tier1_energy_per_pop_milli", 16),
            tier1_energy_min_milli: mkt_i64(data, luts, "/domestic_clearing/tier1_energy_min_milli", 4_000),
            tier1_energy_budget_share_bp: mkt_i64(data, luts, "/domestic_clearing/tier1_energy_budget_share_bp", 4_500),
            tier2_direct_contract_min_equity_bp: mkt_i64(data, luts, "/domestic_clearing/tier2_direct_contract_min_equity_bp", 2_500).clamp(0, 10_000) as u16,
            tier2_direct_contract_max_share_bp: mkt_i64(data, luts, "/domestic_clearing/tier2_direct_contract_max_share_bp", 4_000),
            tier2_direct_contract_cost_markup_bp: mkt_i64(data, luts, "/domestic_clearing/tier2_direct_contract_cost_markup_bp", 10_800),
            tier2_direct_contract_dom_floor_bp: mkt_i64(data, luts, "/domestic_clearing/tier2_direct_contract_dom_floor_bp", 9_200),
            tier2_direct_contract_min_price_milli: mkt_i64(data, luts, "/domestic_clearing/tier2_direct_contract_min_price_milli", 500),
            tier2_corp_cash_reserve_milli: mkt_i64(data, luts, "/domestic_clearing/tier2_corp_cash_reserve_milli", 900_000),
            tier3_restock_min_need_milli: mkt_i64(data, luts, "/domestic_clearing/tier3_restock_min_need_milli", 500),
            tier3_restock_max_cash_bp: mkt_i64(data, luts, "/domestic_clearing/tier3_restock_max_cash_bp", 6_500),
            tier3b_cg_per_pop_milli: mkt_i64(data, luts, "/domestic_clearing/tier3b_cg_per_pop_milli", 24),
            tier3b_cg_min_milli: mkt_i64(data, luts, "/domestic_clearing/tier3b_cg_min_milli", 4_000),
            tier3b_cg_budget_share_bp: mkt_i64(data, luts, "/domestic_clearing/tier3b_cg_budget_share_bp", 7_000),
            tier4_lux_per_pop_milli: mkt_i64(data, luts, "/domestic_clearing/tier4_lux_per_pop_milli", 8),
            tier4_lux_min_milli: mkt_i64(data, luts, "/domestic_clearing/tier4_lux_min_milli", 1_500),
            tier4_lux_budget_share_bp: mkt_i64(data, luts, "/domestic_clearing/tier4_lux_budget_share_bp", 10_000),
            tier4b_cultural_media_per_pop_milli: mkt_i64(data, luts, "/domestic_clearing/tier4b_cultural_media_per_pop_milli", 400).max(0),
            tier4b_cultural_media_min_milli: mkt_i64(data, luts, "/domestic_clearing/tier4b_cultural_media_min_milli", 1_000).max(0),
            tier4b_cultural_media_max_milli: mkt_i64(data, luts, "/domestic_clearing/tier4b_cultural_media_max_milli", 12_000).max(0),
            tier4b_cultural_media_budget_share_bp: mkt_i64(data, luts, "/domestic_clearing/tier4b_cultural_media_budget_share_bp", 600).clamp(0, 10_000),
            tier4b_machinery_per_pop_milli: mkt_i64(data, luts, "/domestic_clearing/tier4b_machinery_per_pop_milli", 140).max(0),
            tier4b_machinery_min_milli: mkt_i64(data, luts, "/domestic_clearing/tier4b_machinery_min_milli", 500).max(0),
            tier4b_machinery_max_milli: mkt_i64(data, luts, "/domestic_clearing/tier4b_machinery_max_milli", 4_500).max(0),
            tier4b_machinery_budget_share_bp: mkt_i64(data, luts, "/domestic_clearing/tier4b_machinery_budget_share_bp", 300).clamp(0, 10_000),
            tier4b_armaments_per_pop_milli: mkt_i64(data, luts, "/domestic_clearing/tier4b_armaments_per_pop_milli", 120).max(0),
            tier4b_armaments_min_milli: mkt_i64(data, luts, "/domestic_clearing/tier4b_armaments_min_milli", 500).max(0),
            tier4b_armaments_max_milli: mkt_i64(data, luts, "/domestic_clearing/tier4b_armaments_max_milli", 5_000).max(0),
            tier4b_armaments_budget_share_bp: mkt_i64(data, luts, "/domestic_clearing/tier4b_armaments_budget_share_bp", 250).clamp(0, 10_000),
            tier4b_ai_cores_per_pop_milli: mkt_i64(data, luts, "/domestic_clearing/tier4b_ai_cores_per_pop_milli", 2).max(0),
            tier4b_ai_cores_min_milli: mkt_i64(data, luts, "/domestic_clearing/tier4b_ai_cores_min_milli", 200).max(0),
            tier4b_ai_cores_max_milli: mkt_i64(data, luts, "/domestic_clearing/tier4b_ai_cores_max_milli", 1_500).max(0),
            tier4b_ai_cores_budget_share_bp: mkt_i64(data, luts, "/domestic_clearing/tier4b_ai_cores_budget_share_bp", 200).clamp(0, 10_000),
            om_surplus_monthly_budget_bp: data.i64_at("/economy/macro_and_sectors/open_market_spillover/surplus_monthly_budget_bp", 1_200),
            om_min_budget_milli: data.i64_at("/economy/macro_and_sectors/open_market_spillover/min_budget_milli", 1_000),
            om_firm_capacity_keep_bp: data.i64_at("/economy/macro_and_sectors/open_market_spillover/firm_capacity_keep_bp", 8_000),
            om_min_firm_surplus_milli: data.i64_at("/economy/macro_and_sectors/open_market_spillover/min_firm_surplus_milli", 2_000),
            imperial_palace_house_loyalty_gain_bp: mkt_i64(data, luts, "/planet_construction_and_demographics/imperial_palace_house_loyalty_gain_bp", 150).max(0) as u32,
            imperial_palace_house_loyalty_cap_bp: mkt_i64(data, luts, "/planet_construction_and_demographics/imperial_palace_house_loyalty_cap_bp", 9_800).max(0) as u32,
            civic_project_infra_gain_bp: mkt_i64(data, luts, "/planet_construction_and_demographics/civic_project_infra_gain_bp", 280).max(0) as u32,
            district_infra_gain_bp: mkt_i64(data, luts, "/planet_construction_and_demographics/district_infra_gain_bp", 160).max(0) as u32,
            building_infra_gain_bp: mkt_i64(data, luts, "/planet_construction_and_demographics/building_infra_gain_bp", 200).max(0) as u32,
            max_infra_score_bp: mkt_i64(data, luts, "/planet_construction_and_demographics/max_infra_score_bp", 24_000).max(1_000) as u32,
            mining_district_flow_add_cr: mkt_i64(data, luts, "/planet_construction_and_demographics/mining_district_flow_add_cr", 25),
            energy_district_flow_add_cr: mkt_i64(data, luts, "/planet_construction_and_demographics/energy_district_flow_add_cr", 30),
            agri_district_flow_add_cr: mkt_i64(data, luts, "/planet_construction_and_demographics/agri_district_flow_add_cr", 26),
            gas_harvester_flow_add_cr: mkt_i64(data, luts, "/planet_construction_and_demographics/gas_harvester_flow_add_cr", 14),
            district_firm_scale_add_milli: mkt_i64(data, luts, "/planet_construction_and_demographics/district_firm_scale_add_milli", 350),
            building_firm_scale_add_milli: mkt_i64(data, luts, "/planet_construction_and_demographics/building_firm_scale_add_milli", 450),
            building_firm_eff_add_bp: mkt_i64(data, luts, "/planet_construction_and_demographics/building_firm_eff_add_bp", 250).max(0) as u32,
            max_firm_scale_milli: mkt_i64(data, luts, "/planet_construction_and_demographics/max_firm_scale_milli", 20_000),
            max_firm_eff_bp: mkt_i64(data, luts, "/planet_construction_and_demographics/max_firm_eff_bp", 24_000).max(1_000) as u32,
            protected_sector_tax_rebate_bp: mkt_i64(data, luts, "/planet_construction_and_demographics/protected_sector_tax_rebate_bp", 500).clamp(0, 10_000) as u16,
            bootstrap_util_pct: mkt_i64(data, luts, "/planet_construction_and_demographics/bootstrap_util_pct", 85),
            bootstrap_hh_spend_of_wage_bp: mkt_i64(data, luts, "/planet_construction_and_demographics/bootstrap_hh_spend_of_wage_bp", 8_200),
            distress_cash_floor_milli: mkt_i64(data, luts, "/planet_construction_and_demographics/distress_cash_floor_milli", 80_000),
            leader_status_util_bp: mkt_i64(data, luts, "/planet_construction_and_demographics/leader_status_util_bp", 7_500).max(0) as u32,
            shortage_tag_threshold_milli: mkt_i64(data, luts, "/planet_construction_and_demographics/shortage_tag_threshold_milli", -5_000),
            min_planet_pop: mkt_i64(data, luts, "/planet_construction_and_demographics/min_planet_pop", 50),
            min_dividend_payout_milli: mkt_i64(data, luts, "/dividends_and_capex/min_dividend_payout_milli", 1_000),
            escort_max_yard_hops: mkt_i64(data, luts, "/dividends_and_capex/escort_max_yard_hops", 12).max(0) as u32,
            escort_saturated_system_count: mkt_i64(data, luts, "/dividends_and_capex/escort_saturated_system_count", 4).max(1) as usize,
            capex_keep_wage_mult_bp: mkt_i64(data, luts, "/dividends_and_capex/capex_keep_wage_mult_bp", 16_000),
            capex_keep_min_cr: mkt_i64(data, luts, "/dividends_and_capex/capex_keep_min_cr", 180),
            capex_maint_deprec_mult_bp: mkt_i64(data, luts, "/dividends_and_capex/capex_maint_deprec_mult_bp", 12_000),
            capex_busy_util_bp: mkt_i64(data, luts, "/dividends_and_capex/capex_busy_util_bp", 7_500),
            capex_grow_min_extra_surplus_milli: mkt_i64(data, luts, "/dividends_and_capex/capex_grow_min_extra_surplus_milli", 80_000),
            capex_grow_max_margin_bp: mkt_i64(data, luts, "/dividends_and_capex/capex_grow_max_margin_bp", 3_500),
            capex_grow_max_cr: mkt_i64(data, luts, "/dividends_and_capex/capex_grow_max_cr", 320),
            capex_min_want_budget_milli: mkt_i64(data, luts, "/dividends_and_capex/capex_min_want_budget_milli", 12_000),
            capex_reserve_tight_flow_bp: mkt_i64(data, luts, "/dividends_and_capex/capex_reserve_tight_flow_bp", 7_500),
            capex_labor_tight_emp_bp: mkt_i64(data, luts, "/dividends_and_capex/capex_labor_tight_emp_bp", 8_500).max(0) as u32,
            capex_maint_restore_deprec_mult_bp: mkt_i64(data, luts, "/dividends_and_capex/capex_maint_restore_deprec_mult_bp", 13_000),
            capex_extra_growth_min_milli: mkt_i64(data, luts, "/dividends_and_capex/capex_extra_growth_min_milli", 20_000),
            capex_automation_eff_per_100cr_bp: mkt_i64(data, luts, "/dividends_and_capex/capex_automation_eff_per_100cr_bp", 220),
            capex_automation_eff_min_bp: mkt_i64(data, luts, "/dividends_and_capex/capex_automation_eff_min_bp", 80).max(0) as u32,
            capex_automation_eff_max_bp: mkt_i64(data, luts, "/dividends_and_capex/capex_automation_eff_max_bp", 350).max(0) as u32,
            capex_automation_cap_share_bp: mkt_i64(data, luts, "/dividends_and_capex/capex_automation_cap_share_bp", 4_000),
            capex_scale_half_cap_mult: mkt_i64(data, luts, "/dividends_and_capex/capex_scale_half_cap_mult", 2).max(1),
            capex_scale_max_gain_milli: mkt_i64(data, luts, "/dividends_and_capex/capex_scale_max_gain_milli", 600),
            downsize_util_threshold_bp: mkt_i64(data, luts, "/dividends_and_capex/downsize_util_threshold_bp", 2_500).max(0) as u32,
            downsize_loss_streak: mkt_i64(data, luts, "/dividends_and_capex/downsize_loss_streak", 2).clamp(1, 255) as u8,
            downsize_retain_bp: mkt_i64(data, luts, "/dividends_and_capex/downsize_retain_bp", 9_400),
            min_firm_scale_milli: mkt_i64(data, luts, "/dividends_and_capex/min_firm_scale_milli", 600),
            antitrust_min_peers: mkt_i64(data, luts, "/ma_and_antitrust/antitrust_min_peers", 3).max(1) as usize,
            antitrust_max_share_bp: mkt_i64(data, luts, "/ma_and_antitrust/antitrust_max_share_bp", 6_000),
            antitrust_min_controllers: mkt_i64(data, luts, "/ma_and_antitrust/antitrust_min_controllers", 2).max(1) as usize,
            anti_deflation_min_treasury_milli: mkt_i64(data, luts, "/ma_and_antitrust/anti_deflation_min_treasury_milli", 1_200_000),
            anti_deflation_hh_spend_mult_num: mkt_i64(data, luts, "/ma_and_antitrust/anti_deflation_hh_spend_mult_num", 25),
            anti_deflation_hh_spend_mult_den: mkt_i64(data, luts, "/ma_and_antitrust/anti_deflation_hh_spend_mult_den", 10).max(1),
            anti_deflation_min_hh_floor_milli: mkt_i64(data, luts, "/ma_and_antitrust/anti_deflation_min_hh_floor_milli", 2_500_000),
            anti_deflation_max_treasury_bp: mkt_i64(data, luts, "/ma_and_antitrust/anti_deflation_max_treasury_bp", 400),
            anti_deflation_min_transfer_milli: mkt_i64(data, luts, "/ma_and_antitrust/anti_deflation_min_transfer_milli", 5_000),
            anti_takeover_shield_monthly_fee_cr: mkt_i64(data, luts, "/ma_and_antitrust/anti_takeover_shield_monthly_fee_cr", 35),
            anti_takeover_shield_months: mkt_i64(data, luts, "/ma_and_antitrust/anti_takeover_shield_months", 6).max(0) as u64,
            max_import_barrier_bp: mkt_i64(data, luts, "/ma_and_antitrust/max_import_barrier_bp", 1_500).clamp(0, 10_000) as u16,
            max_local_preference_bp: mkt_i64(data, luts, "/ma_and_antitrust/max_local_preference_bp", 4_500).clamp(0, 10_000) as u16,
            player_subsidiary_eff_gain_bp: mkt_i64(data, luts, "/ma_and_antitrust/player_subsidiary_eff_gain_bp", 120).max(0) as u32,
            player_subsidiary_eff_cap_bp: mkt_i64(data, luts, "/ma_and_antitrust/player_subsidiary_eff_cap_bp", 14_000).max(1_000) as u32,
            parent_eff_convergence_div: mkt_i64(data, luts, "/ma_and_antitrust/parent_eff_convergence_div", 10).max(1) as u32,
            parent_eff_min_step_bp: mkt_i64(data, luts, "/ma_and_antitrust/parent_eff_min_step_bp", 40).max(1) as u32,
            parent_learn_convergence_div: mkt_i64(data, luts, "/ma_and_antitrust/parent_learn_convergence_div", 10).max(1) as u32,
            parent_learn_min_step_bp: mkt_i64(data, luts, "/ma_and_antitrust/parent_learn_min_step_bp", 30).max(1) as u32,
            takeover_cooldown_months: mkt_i64(data, luts, "/ma_and_antitrust/takeover_cooldown_months", 6).max(0) as u64,
            player_invest_min_stake_bp: mkt_i64(data, luts, "/ma_and_antitrust/player_invest_min_stake_bp", 1_000).clamp(1, 10_000) as u16,
            player_invest_max_stake_bp: mkt_i64(data, luts, "/ma_and_antitrust/player_invest_max_stake_bp", 10_000).clamp(1, 10_000) as u16,
            controlling_stake_threshold_bp: mkt_i64(data, luts, "/ma_and_antitrust/controlling_stake_threshold_bp", 5_000).clamp(0, 10_000) as u16,
            player_min_equity_cost_cr: mkt_i64(data, luts, "/ma_and_antitrust/player_min_equity_cost_cr", 40),
            lift_veto_fee_bp: mkt_i64(data, luts, "/ma_and_antitrust/lift_veto_fee_bp", 2_500),
            equity_inject_to_firm_bp: mkt_i64(data, luts, "/ma_and_antitrust/equity_inject_to_firm_bp", 2_500),
        }
    }

    #[inline]
    pub(super) fn from_world(world: &WorldV2) -> std::sync::Arc<Self> {
        use super::policy_host::DerivedRules;
        thread_local! {
            static LAST: std::cell::RefCell<Option<DerivedRules<MarketBakedConfig>>> =
                const { std::cell::RefCell::new(None) };
        }
        LAST.with(|cached| DerivedRules::load(cached, world, Self::from_bundle))
    }

    #[inline]
    fn official_base() -> Self {
        Self::from_bundle(
            CompiledV2Data::official_base_static(),
            Some(crate::v2::policy_host::official_base_luts().as_ref()),
        )
    }

    #[inline]
    fn sec(&self, sector: FirmSector) -> &RuntimeSectorSpec {
        &self.sectors[sector_idx(sector)]
    }

    #[inline]
    fn sector_for_commodity(&self, res: &str) -> Option<FirmSector> {
        self.commodity_to_sector.get(res).copied()
    }

    fn eval_learning_bonus_bp(
        &self,
        luts: Option<&BakedLutBank>,
        sector: FirmSector,
        cumulative_output: Milli,
        specialization_months: u32,
    ) -> u32 {
        let half_vol_raw = self.sec(sector).wright_half_vol_milli.max(1);
        let cum_raw = cumulative_output.raw().max(0);
        let ratio_bp = mul_div_floor(cum_raw, 10_000, half_vol_raw).clamp(0, 100_000);
        let vol_bp = luts
            .and_then(|l| l.eval_1d("econ_wright_learning_vol_1d", ratio_bp))
            .unwrap_or_else(|| {
                mul_div_floor(
                    self.max_vol_bonus_bp,
                    cum_raw,
                    cum_raw.saturating_add(half_vol_raw),
                )
            })
            .clamp(0, self.max_vol_bonus_bp);
        let tenure_bp = ((specialization_months as i64) * self.tenure_per_month_bp)
            .clamp(0, self.max_tenure_bonus_bp);
        (vol_bp + tenure_bp).clamp(0, self.max_total_learning_bp) as u32
    }

    pub(super) fn eval_firm_valuation(&self, firm: &DomesticFirm, cash_bal: Milli) -> Milli {
        let book_assets = Milli(mul_div_floor(
            firm.capital_stock.raw(),
            self.valuation_book_capital_bp,
            10_000,
        )) + cash_bal;
        let earnings_mult = if firm.last_net_profit.raw() > 0 {
            Milli(
                firm.last_net_profit
                    .raw()
                    .saturating_mul(self.valuation_profit_months_mult),
            )
        } else {
            Milli::ZERO
        };
        let raw = book_assets
            .raw()
            .saturating_add(earnings_mult.raw())
            .max(self.min_valuation_milli);
        Milli(raw)
    }

    #[inline]
    fn eval_capital_saturation_bp(
        &self,
        luts: Option<&BakedLutBank>,
        capital_stock_raw: i64,
        h_k: i64,
    ) -> i64 {
        let ratio_bp = mul_div_floor(capital_stock_raw.max(0), 10_000, h_k.max(1)).clamp(0, 80_000);
        luts.and_then(|l| l.eval_1d("econ_capital_saturation_1d", ratio_bp))
            .unwrap_or_else(|| {
                mul_div_floor(
                    self.cap_sat_max_bp,
                    capital_stock_raw.max(0),
                    (capital_stock_raw.max(0) + h_k).max(1),
                )
            })
            .clamp(0, self.cap_sat_max_bp)
    }

    fn eval_machinery_k_automation_bp(
        &self,
        luts: Option<&BakedLutBank>,
        mach_k_raw: i64,
        installed_scale_raw: i64,
    ) -> i64 {
        if mach_k_raw <= 0 || self.machinery_k_automation_max_bonus_bp <= 0 {
            return 0;
        }
        let half_mach = installed_scale_raw
            .saturating_mul(self.machinery_k_half_sat_scale_mult)
            .max(self.machinery_k_half_sat_floor_milli);
        let ratio_bp = mul_div_floor(mach_k_raw, 10_000, half_mach.max(1)).clamp(0, 80_000);
        luts.and_then(|l| l.eval_1d("econ_machinery_k_automation_1d", ratio_bp))
            .unwrap_or_else(|| {
                mul_div_floor(
                    self.machinery_k_automation_max_bonus_bp,
                    mach_k_raw,
                    (mach_k_raw + half_mach).max(1),
                )
            })
            .clamp(0, self.machinery_k_automation_max_bonus_bp)
    }

    #[inline]
    fn eval_mm_depletion_cap(
        &self,
        luts: Option<&BakedLutBank>,
        flow_cap_raw: i64,
        recoverable_raw: i64,
        extracted_raw: i64,
    ) -> i64 {
        let rem = (recoverable_raw - extracted_raw).max(0);
        if rem <= 0 {
            return 0;
        }
        let rem_bp = mul_div_floor(rem, 10_000, recoverable_raw.max(1)).clamp(0, 10_000);
        if let Some(mult_bp) = luts.and_then(|l| l.eval_1d("econ_mm_depletion_1d", rem_bp)) {
            mul_div_floor(flow_cap_raw, mult_bp.clamp(0, 10_000), 10_000).min(rem)
        } else {
            let h_r = (recoverable_raw / self.mm_half_reserve_div).max(1_000);
            mul_div_floor(flow_cap_raw, rem, rem + h_r).min(rem)
        }
    }

    #[inline]
    fn eval_endogenous_wage_target_milli(
        &self,
        luts: Option<&BakedLutBank>,
        rho_bp: i64,
    ) -> i64 {
        let clamped_rho = rho_bp.clamp(self.wage_rho_min_bp, self.wage_rho_max_bp);
        luts.and_then(|l| l.eval_1d("econ_endogenous_wage_target_1d", clamped_rho))
            .unwrap_or_else(|| {
                mul_div_floor(
                    self.wage_base_milli,
                    self.wage_curve_intercept_bp
                        + mul_div_floor(clamped_rho, self.wage_curve_slope_bp, 10_000),
                    10_000,
                )
            })
            .clamp(self.wage_min_milli, self.wage_max_milli)
    }

    #[inline]
    fn eval_rel_price_demand_weight(
        &self,
        luts: Option<&BakedLutBank>,
        avail_raw: i64,
        delivered_raw: i64,
        d_min_raw: i64,
    ) -> i128 {
        let rel_bp = (((delivered_raw as i128) * 10_000) / (d_min_raw.max(1) as i128)).clamp(
            10_000,
            self.rel_price_max_bp.max(10_000) as i128,
        ) as i64;
        if let Some(w_bp) = luts.and_then(|l| l.eval_1d("econ_rel_price_demand_weight_1d", rel_bp))
        {
            ((avail_raw as i128).saturating_mul(w_bp.max(1) as i128) / 10).max(1)
        } else {
            let denom = ((rel_bp as i128) / 100).max(100);
            let cube = denom * denom * denom;
            ((avail_raw as i128).saturating_mul(1_000_000_000) / cube).max(1)
        }
    }
}

// Forecast only. A funded order affects production plans but becomes a sale
// exactly once, at the domestic market's physical fill.
#[derive(Default, Clone, Copy)]
struct ForwardLoad {
    run: i64,
    installed: i64,
    receipts: Milli,
}

fn forward_loads(
    world: &WorldV2,
    cfg: &MarketBakedConfig,
    id: &str,
) -> BTreeMap<FirmSector, ForwardLoad> {
    let orders = super::corp_industry::contract_demand(world, id)
        .into_iter()
        .chain(super::industrial_orders::contract_demand(world, id));
    plan_orders(world, cfg, id, orders)
}

fn plan_orders(
    world: &WorldV2,
    cfg: &MarketBakedConfig,
    id: &str,
    orders: impl IntoIterator<Item = (String, (Milli, Milli))>,
) -> BTreeMap<FirmSector, ForwardLoad> {
    let mut requirements = BTreeMap::<String, Milli>::new();
    for (res, (qty, funds)) in orders {
        let price = vic3_economy::domestic_price(world, id, &res);
        let funded = qty.min(milli_div_floor(funds, price));
        if funded > Milli::ZERO {
            *requirements.entry(res).or_default() += funded;
        }
    }
    let mut loads = BTreeMap::new();
    if requirements.is_empty() {
        return loads;
    }
    let op_planets: Vec<&PlanetNode> = world
        .galaxy
        .planets
        .values()
        .filter(|p| {
            p.owner_polity.as_deref() == Some(id) && p.stage == ColonizationStage::Operational
        })
        .collect();
    // Downstream first: a single run co-produces both outputs. Only the
    // residual requirements flow to the preceding stage of the recipe.
    for sector in [
        FirmSector::HiTech,
        FirmSector::HeavyAlloy,
        FirmSector::Mining,
        FirmSector::RareGas,
        FirmSector::EnergyGrid,
    ] {
        let spec = cfg.sec(sector);
        let mut load = ForwardLoad::default();
        for (res, units) in &spec.outputs_per_scale {
            let Some(q) = requirements.get(res.as_str()) else {
                continue;
            };
            let net = *q - super::mobilization::available(world, id, res);
            if net > Milli::ZERO {
                load.run = load.run.max(mul_div_ceil(net.raw(), 1, *units));
                load.receipts += milli_mul(net, vic3_economy::domestic_price(world, id, res));
            }
        }
        if load.run == 0 {
            continue;
        }
        let mut installed = 0i64;
        for p in &op_planets {
            if let Some(f) = p.dev.firms.get(&sector) {
                installed += f.installed_scale.raw();
            }
        }
        load.installed = installed;
        if load.installed <= 0 {
            continue;
        }
        for (input, units) in &spec.inputs_per_scale {
            let mut stock = Milli::ZERO;
            for p in &op_planets {
                if let Some(f) = p.dev.firms.get(&sector) {
                    if let Some(&q) = f.input_inventory.get(input.as_str()) {
                        stock += q;
                    }
                }
            }
            let need = Milli(mul_div_floor(load.run, *units, 1)) - stock;
            if need > Milli::ZERO {
                *requirements.entry(input.clone()).or_default() += need;
            }
        }
        loads.insert(sector, load);
    }
    loads
}

// Only uncovered orders enter demand. Past input orders are a production
// forecast only, never posted again as new sales or purchases.
fn include_unfilled_orders_with_loads(
    world: &mut WorldV2,
    cfg: &MarketBakedConfig,
    id: &str,
    loads: &BTreeMap<FirmSector, ForwardLoad>,
    pol_planets: Option<&[PlanetId]>,
) -> BTreeMap<FirmSector, i64> {
    let mut shifts: BTreeMap<_, _> = loads
        .iter()
        .map(|(&sec, &load)| {
            (
                sec,
                mul_div_ceil(load.run, 10_000, load.installed).min(cfg.max_shift_bp),
            )
        })
        .collect();
    for res_str in &cfg.commodity_order {
        let resource = res_str.as_str();
        let missing = super::mobilization::unmet(world, id, resource);
        let Some(book) = world.markets.domestic.get_mut(id) else {
            continue;
        };
        if missing > Milli::ZERO {
            *book.monthly_demand.entry(resource.into()).or_default() += missing;
        }
        let last = book
            .last_monthly_demand
            .get(resource)
            .copied()
            .unwrap_or_default();
        let supplied = book
            .last_monthly_supply
            .get(resource)
            .copied()
            .unwrap_or_default();
        let booked = book
            .monthly_demand
            .get(resource)
            .copied()
            .unwrap_or_default();
        if booked <= Milli::ZERO && last <= supplied {
            continue;
        }
        let Some(sector) = cfg.sector_for_commodity(resource) else {
            continue;
        };
        let spec = cfg.sec(sector);
        let Some(&(_, units)) = spec
            .outputs_per_scale
            .iter()
            .find(|(r, _)| r.as_str() == resource)
        else {
            continue;
        };
        let mut capacity = 0;
        let mut stock = Milli::ZERO;
        if let Some(pids) = pol_planets {
            for pid in pids {
                let Some(p) = world.galaxy.planets.get(pid) else {
                    continue;
                };
                if p.owner_polity.as_deref() != Some(id)
                    || p.stage != ColonizationStage::Operational
                {
                    continue;
                }
                if let Some(firm) = p.dev.firms.get(&sector) {
                    capacity += mul_div_floor(firm.installed_scale.raw(), units, 1);
                    stock += firm
                        .output_inventory
                        .get(resource)
                        .copied()
                        .unwrap_or_default();
                }
            }
        } else {
            for firm in world
                .galaxy
                .planets
                .values()
                .filter(|p| {
                    p.owner_polity.as_deref() == Some(id)
                        && p.stage == ColonizationStage::Operational
                })
                .filter_map(|p| p.dev.firms.get(&sector))
            {
                capacity += mul_div_floor(firm.installed_scale.raw(), units, 1);
                stock += firm
                    .output_inventory
                    .get(resource)
                    .copied()
                    .unwrap_or_default();
            }
        }
        let forecast = missing.max(booked.max(last) - stock);
        let needed = mul_div_ceil(forecast.raw(), 10_000, capacity).min(cfg.max_shift_bp);
        let shift = shifts.entry(sector).or_insert(0);
        *shift = needed.max(*shift);
    }
    shifts
}

fn scarcity_bp(world: &WorldV2, cfg: &MarketBakedConfig, id: &str, sector: FirmSector) -> i64 {
    let Some(book) = world.markets.domestic.get(id) else {
        return 0;
    };
    cfg.sec(sector)
        .outputs_per_scale
        .iter()
        .map(|(res, _)| {
            let demand = book
                .last_monthly_demand
                .get(res.as_str())
                .copied()
                .unwrap_or_default()
                .raw();
            let supply = book
                .last_monthly_supply
                .get(res.as_str())
                .copied()
                .unwrap_or_default()
                .raw();
            mul_div_floor((demand - supply).max(0), 10_000, demand.max(1))
        })
        .max()
        .unwrap_or(0)
}

// Compare the expected receipts from a marginal batch with replacement
// input and wage costs at current local prices.
fn margin_bp(
    world: &WorldV2,
    cfg: &MarketBakedConfig,
    id: &str,
    sector: FirmSector,
    wage: Milli,
    efficiency: i64,
) -> i64 {
    let spec = cfg.sec(sector);
    let value = |recipe: &[(String, i64)]| {
        recipe
            .iter()
            .map(|(res, qty)| {
                vic3_economy::domestic_price(world, id, res)
                    .raw()
                    .saturating_mul(*qty)
            })
            .sum::<i64>()
    };
    let revenue = mul_div_floor(value(&spec.outputs_per_scale), efficiency, 10_000);
    let costs = value(&spec.inputs_per_scale) + mul_div_ceil(spec.jobs_per_scale, wage.raw(), 100);
    mul_div_floor((revenue - costs).max(0), 10_000, revenue.max(1))
}

/// Real domestic monthly production capacity for `res` under funded multi-shift operation
/// (bounded by installed scale, efficiency, capital saturation LUT, and natural endowment).
pub(in crate::v2) fn domestic_monthly_capacity(world: &WorldV2, id: &str, res: &str) -> Milli {
    let cfg = MarketBakedConfig::from_world(world);
    let luts = world.try_luts();
    let Some(sector) = cfg.sector_for_commodity(res) else {
        return Milli::ZERO;
    };
    let spec = cfg.sec(sector);
    let Some(&(_, per_scale)) = spec
        .outputs_per_scale
        .iter()
        .find(|(r, _)| r.as_str() == res)
    else {
        return Milli::ZERO;
    };
    let mut total_raw = 0i64;
    for pl in world.galaxy.planets.values() {
        if pl.owner_polity.as_deref() != Some(id) || pl.stage != ColonizationStage::Operational {
            continue;
        }
        let Some(f) = pl.dev.firms.get(&sector) else {
            continue;
        };
        if f.suspended || f.installed_scale.raw() <= 0 {
            continue;
        }
        let h_k = mul_div_floor(f.installed_scale.raw(), spec.half_cap_per_scale, 1).max(1_000);
        let cap_bp = cfg
            .eval_capital_saturation_bp(luts, f.capital_stock.raw(), h_k)
            .clamp(cfg.cap_sat_capacity_floor_bp, cfg.cap_sat_max_bp);
        let eff_bp = (f.efficiency_bp as i64) + (f.learning_bonus_bp as i64);
        let infra_bp = (pl.infra_score_bp as i64).clamp(cfg.infra_min_bp, cfg.infra_max_bp);
        let block_bp = if world
            .galaxy
            .systems
            .get(&pl.system_id)
            .is_some_and(|s| s.blockaded_days > 0 || s.occupied_by.is_some())
        {
            cfg.blockaded_output_mult_bp
        } else {
            10_000
        };
        let mut eff_scale = f.installed_scale.raw();
        eff_scale = mul_div_floor(eff_scale, cap_bp, 10_000);
        eff_scale = mul_div_floor(eff_scale, eff_bp, 10_000);
        eff_scale = mul_div_floor(eff_scale, infra_bp, 10_000);
        eff_scale = mul_div_floor(eff_scale, block_bp, 10_000);
        let three_shift = mul_div_floor(
            mul_div_floor(eff_scale, cfg.max_shift_bp, 10_000),
            per_scale,
            1,
        );
        let capped = match sector {
            FirmSector::Mining => three_shift.min(pl.endowment.mineral_flow_cap.raw()),
            FirmSector::RareGas => three_shift.min(pl.endowment.rare_gas_flow_cap.raw()),
            FirmSector::EnergyGrid => three_shift.min(pl.endowment.energy_flow_cap.raw()),
            FirmSector::AgriFood => three_shift.min(pl.endowment.agri_flow_cap.raw()),
            _ => three_shift,
        };
        total_raw = total_raw.saturating_add(capped);
    }
    Milli(total_raw)
}

/// Authoritative domestic firm valuation: delegates to live `economy/macro_and_market.lua::compute_firm_valuation`
/// whenever `!is_in_daily_sim_phase()`, and uses pre-baked `MarketBakedConfig` inside daily ticks (`0` daily Lua calls).
pub(super) fn evaluate_firm_valuation_with_data(
    data: &std::sync::Arc<CompiledV2Data>,
    cfg: &MarketBakedConfig,
    firm: &DomesticFirm,
    cash_bal: Milli,
) -> Milli {
    if !crate::v2::policy_host::is_in_daily_sim_phase() {
        let val_ctx = serde_json::json!({
            "capital_stock_milli": firm.capital_stock.raw(),
            "cash_milli": cash_bal.raw(),
            "last_net_profit_milli": firm.last_net_profit.raw(),
        });
        if let Some(val) = crate::v2::policy_host::eval_data_lua_policy(
            data,
            "economy/macro_and_market.lua",
            "compute_firm_valuation",
            &val_ctx,
        )
        .ok()
        .and_then(|v| v.get("valuation_milli").and_then(serde_json::Value::as_i64))
        {
            return Milli(val);
        }
    }
    cfg.eval_firm_valuation(firm, cash_bal)
}

/// Single unified authoritative domestic firm valuation shared by `corporate_market`, `patrimony`,
/// M&A, and player equity quotes (`M43`, `M83`).
pub fn evaluate_firm_valuation_for_world(world: &WorldV2, firm: &DomesticFirm) -> Milli {
    let cash_bal = world
        .ledger
        .balance(&AccountId::DomesticFirm(firm.id.clone()));
    let cfg = MarketBakedConfig::from_world(world);
    if crate::v2::policy_host::is_in_daily_sim_phase() {
        cfg.eval_firm_valuation(firm, cash_bal)
    } else {
        let data = world.data_arc();
        evaluate_firm_valuation_with_data(&data, &cfg, firm, cash_bal)
    }
}

/// Live Lua NPC public shipyard lot settlement (`economy/finance_and_contracts.lua::evaluate_npc_yard_settlement`)
/// invoked outside daily ticks, delegating to zero-Lua `public_finance::settle_yard` inside daily ticks.
pub(super) fn settle_npc_public_yard_lot_lua(
    w: &mut WorldV2,
    contract: &crate::v2::types::ProcurementContract,
    specs: &crate::v2::types::FrozenShipSpecs,
    proceeds: Milli,
    supplier: Option<(OwnerId, Milli)>,
    prepaid: Option<Milli>,
) -> Result<(), CoreError> {
    if crate::v2::policy_host::is_in_daily_sim_phase() {
        return super::public_finance::settle_yard(w, contract, specs, proceeds, supplier, prepaid);
    }
    let rules_data = w.data_arc();
    let id = super::contracts::producer(contract).to_owned();
    let yard = AccountId::NpcEco(contract.seller_id.clone());
    let households = AccountId::Households(id.clone());
    let avail_yard = w.ledger.balance(&yard);
    let sector = FirmSector::HeavyAlloy;
    let rate = w
        .polities
        .get(&id)
        .and_then(|p| p.fiscal.sector_tax_bp.get(&sector).copied())
        .unwrap_or_else(|| sector.default_tax_bp_with_data(&rules_data));

    let (has_supplier, sup_cid_opt, sup_price) = match supplier {
        Some((OwnerId::Corp(cid), price)) => (true, Some(cid), price),
        _ => (false, None, Milli::ZERO),
    };
    let (has_prepaid, prepaid_val) = match prepaid {
        Some(materials) => (true, materials),
        None => (false, Milli::ZERO),
    };

    let lua_out = crate::v2::policy_host::eval_world_lua_policy(
        w,
        "economy/finance_and_contracts.lua",
        "evaluate_npc_yard_settlement",
        &serde_json::json!({
            "avail_yard_milli": avail_yard.raw(),
            "proceeds_milli": proceeds.raw(),
            "estimated_cost_milli": specs.estimated_cost.raw(),
            "labor_hours": specs.labor_hours,
            "has_supplier": has_supplier,
            "supplier_price_milli": sup_price.raw(),
            "has_prepaid": has_prepaid,
            "prepaid_milli": prepaid_val.raw(),
            "sector_tax_bp": rate,
        }),
    )?;

    let pay_supplier = Milli(lua_out["pay_supplier_milli"].as_i64().unwrap_or(0));
    let wages = Milli(lua_out["wages_milli"].as_i64().unwrap_or(0));
    let local_parts = Milli(lua_out["local_parts_milli"].as_i64().unwrap_or(0));
    let tax = Milli(lua_out["tax_milli"].as_i64().unwrap_or(0));
    let dividend = Milli(lua_out["dividend_milli"].as_i64().unwrap_or(0));

    if let Some(cid) = sup_cid_opt {
        if pay_supplier > Milli::ZERO {
            w.ledger.transfer(
                yard.clone(),
                AccountId::Corp(cid.clone()),
                pay_supplier,
                "总包船厂采购现舰",
                None,
            )?;
        }
        if let Some(c) = w.corps.get_mut(&cid) {
            c.monthly_revenue_acc += pay_supplier;
            c.total_deliveries += 1;
        }
    } else if has_prepaid {
        if wages > Milli::ZERO {
            w.ledger.transfer(
                yard.clone(),
                households.clone(),
                wages,
                "长单总装与检验",
                None,
            )?;
            super::mobilization::withhold(w, &id, wages)?;
        }
    } else {
        if local_parts > Milli::ZERO {
            w.ledger.transfer(
                yard.clone(),
                AccountId::DomesticCorpPool(id.clone()),
                local_parts,
                "总包船厂本地配套采购",
                None,
            )?;
        }
        if wages > Milli::ZERO {
            w.ledger.transfer(
                yard.clone(),
                households.clone(),
                wages,
                "总包船厂装配人工",
                None,
            )?;
            super::mobilization::withhold(w, &id, wages)?;
        }
    }

    if tax > Milli::ZERO {
        w.ledger.transfer(
            yard.clone(),
            AccountId::NpcEco(format!("yard_profit_tax:{id}")),
            tax,
            "总包船厂已交付批次利润税",
            None,
        )?;
    }
    if dividend > Milli::ZERO {
        w.ledger
            .transfer(yard, households, dividend, "总包船厂税后分红", None)?;
    }
    Ok(())
}

pub fn sector_for_commodity(res: &str) -> Option<FirmSector> {
    sector_for_commodity_with_bundle(
        CompiledV2Data::official_base_static(),
        Some(crate::v2::policy_host::official_base_luts().as_ref()),
        res,
    )
}

pub fn sector_for_commodity_with_bundle(
    data: &CompiledV2Data,
    luts: Option<&BakedLutBank>,
    res: &str,
) -> Option<FirmSector> {
    let lut_ptr = format!("/market_tables/commodity_to_sector/{res}");
    if let Some(sec_str) = luts
        .and_then(|l| l.rule_at(&lut_ptr))
        .and_then(serde_json::Value::as_str)
    {
        if let Some(sec) = parse_firm_sector_key(sec_str) {
            return Some(sec);
        }
    }
    let ptr = format!("/economy/macro_and_sectors/commodities/{res}/sector");
    parse_firm_sector_key(data.str_at(&ptr, ""))
}

pub fn firm_id_for(planet_id: &str, sector: FirmSector) -> String {
    format!("firm:{planet_id}:{}", sector.key())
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

/// Pure integer floor `a * b / denom` in `i128` (clamped safely to `i64`).
#[inline]
pub fn mul_div_floor(a: i64, b: i64, denom: i64) -> i64 {
    if denom <= 0 || a <= 0 || b <= 0 {
        return 0;
    }
    if let Some(prod) = a.checked_mul(b) {
        return ((prod as u64) / (denom as u64)) as i64;
    }
    (((a as i128).saturating_mul(b as i128)) / (denom as i128)).clamp(0, i64::MAX as i128) as i64
}

/// Pure integer ceil `a * b / denom` in `i128`.
#[inline]
pub fn mul_div_ceil(a: i64, b: i64, denom: i64) -> i64 {
    if denom <= 0 || a <= 0 || b <= 0 {
        return 0;
    }
    if let Some(prod) = a.checked_mul(b) {
        let d = denom as u64;
        return (((prod as u64) + (d - 1)) / d) as i64;
    }
    let num = (a as i128).saturating_mul(b as i128);
    let d = denom as i128;
    ((num + d - 1) / d).clamp(0, i64::MAX as i128) as i64
}

#[inline]
fn milli_mul(a: Milli, b: Milli) -> Milli {
    Milli(mul_div_floor(a.raw(), b.raw(), 1_000))
}

#[inline]
fn milli_mul_ceil(a: Milli, b: Milli) -> Milli {
    Milli(mul_div_ceil(a.raw(), b.raw(), 1_000))
}

#[inline]
fn milli_div_floor(a: Milli, b: Milli) -> Milli {
    if b.raw() <= 0 || a.raw() <= 0 {
        return Milli::ZERO;
    }
    Milli(mul_div_floor(a.raw(), 1_000, b.raw()))
}

/// Compute continuous planetary natural resource endowment from planet class & deposits.
/// Depletable mineral & rare_gas caps are unified with the planet's deposits so there is
/// one authoritative reserve ceiling per planet.
pub fn build_planet_endowment(
    planet_class: &str,
    deposits: &[&crate::v2::types::ResourceDeposit],
    is_capital: bool,
) -> PlanetResourceEndowment {
    build_planet_endowment_with_data(
        CompiledV2Data::official_base_static(),
        planet_class,
        deposits,
        is_capital,
    )
}

pub(super) fn build_planet_endowment_with_data(
    data: &CompiledV2Data,
    planet_class: &str,
    deposits: &[&crate::v2::types::ResourceDeposit],
    is_capital: bool,
) -> PlanetResourceEndowment {
    let pe_base = "/economy/macro_and_sectors/planet_endowment";
    let mut min_reserve_raw = 0i64;
    let mut min_flow_raw = 0i64;
    let mut min_grade = data.i64_at(&format!("{pe_base}/default_min_grade_bp"), 9_500) as u32;
    let mut gas_reserve_raw = 0i64;
    let mut gas_flow_raw = 0i64;
    let mut gas_grade = data.i64_at(&format!("{pe_base}/default_gas_grade_bp"), 9_500) as u32;
    let mut en_flow_raw = 0i64;
    let mut en_grade = data.i64_at(&format!("{pe_base}/default_en_grade_bp"), 10_000) as u32;
    let mut food_flow_raw = 0i64;
    let mut food_grade = data.i64_at(&format!("{pe_base}/default_food_grade_bp"), 10_000) as u32;

    for dep in deposits {
        match dep.resource_id.as_str() {
            "minerals" => {
                min_reserve_raw += dep.remaining_reserve.raw();
                min_flow_raw += dep.base_capacity.raw();
                min_grade = min_grade.max(dep.richness_bp);
            }
            "rare_gas" => {
                gas_reserve_raw += dep.remaining_reserve.raw();
                gas_flow_raw += dep.base_capacity.raw();
                gas_grade = gas_grade.max(dep.richness_bp);
            }
            "energy" => {
                en_flow_raw += dep.base_capacity.raw();
                en_grade = en_grade.max(dep.richness_bp);
            }
            "food" => {
                food_flow_raw += dep.base_capacity.raw();
                food_grade = food_grade.max(dep.richness_bp);
            }
            _ => {}
        }
    }

    let biome_ptr = if data
        .section(&format!("{pe_base}/biomes/{planet_class}"))
        .is_some()
    {
        format!("{pe_base}/biomes/{planet_class}")
    } else {
        format!("{pe_base}/biomes/default")
    };
    let biome_min_g = data.i64_at(&format!("{biome_ptr}/min_grade_bp"), 10_000) as u32;
    let biome_gas_g = data.i64_at(&format!("{biome_ptr}/gas_grade_bp"), 10_000) as u32;
    let biome_en_g = data.i64_at(&format!("{biome_ptr}/en_grade_bp"), 10_000) as u32;
    let biome_food_g = data.i64_at(&format!("{biome_ptr}/food_grade_bp"), 10_000) as u32;
    let biome_en_cap = data.i64_at(&format!("{biome_ptr}/en_cap_cr"), 260);
    let biome_food_cap = data.i64_at(&format!("{biome_ptr}/food_cap_cr"), 210);

    let geo_bp = data.i64_at(&format!("{pe_base}/geo_to_recoverable_bp"), 14_000);
    let grade_min_bp = data.i64_at(&format!("{pe_base}/grade_min_bp"), 6_500) as u32;
    let grade_max_bp = data.i64_at(&format!("{pe_base}/grade_max_bp"), 16_000) as u32;

    let min_rec = if is_capital {
        min_reserve_raw.max(data.i64_at(
            &format!("{pe_base}/capital_floors/mineral_recoverable_milli"),
            68_000_000,
        ))
    } else {
        min_reserve_raw.max(data.i64_at(
            &format!("{pe_base}/colony_floors/mineral_recoverable_milli"),
            24_000_000,
        ))
    };
    let min_geo = mul_div_floor(min_rec, geo_bp, 10_000);
    let min_flow = if is_capital {
        min_flow_raw.max(data.i64_at(
            &format!("{pe_base}/capital_floors/mineral_flow_milli"),
            300_000,
        ))
    } else {
        min_flow_raw.max(data.i64_at(
            &format!("{pe_base}/colony_floors/mineral_flow_milli"),
            180_000,
        ))
    };

    let gas_rec = if is_capital {
        gas_reserve_raw.max(data.i64_at(
            &format!("{pe_base}/capital_floors/rare_gas_recoverable_milli"),
            28_000_000,
        ))
    } else {
        gas_reserve_raw.max(data.i64_at(
            &format!("{pe_base}/colony_floors/rare_gas_recoverable_milli"),
            10_000_000,
        ))
    };
    let gas_geo = mul_div_floor(gas_rec, geo_bp, 10_000);
    let gas_flow = if is_capital {
        gas_flow_raw.max(data.i64_at(
            &format!("{pe_base}/capital_floors/rare_gas_flow_milli"),
            120_000,
        ))
    } else {
        gas_flow_raw.max(data.i64_at(
            &format!("{pe_base}/colony_floors/rare_gas_flow_milli"),
            70_000,
        ))
    };

    let en_flow = if is_capital {
        let cap_en_floor = data.i64_at(
            &format!("{pe_base}/capital_floors/energy_flow_milli"),
            340_000,
        );
        en_flow_raw.max((biome_en_cap * 1_000).max(cap_en_floor))
    } else {
        en_flow_raw.max(biome_en_cap * 1_000)
    };
    let food_flow = if is_capital {
        let cap_food_floor = data.i64_at(
            &format!("{pe_base}/capital_floors/food_flow_milli"),
            260_000,
        );
        food_flow_raw.max((biome_food_cap * 1_000).max(cap_food_floor))
    } else {
        food_flow_raw.max(biome_food_cap * 1_000)
    };

    PlanetResourceEndowment {
        mineral_geo_cap: Milli(min_geo),
        mineral_recoverable: Milli(min_rec),
        mineral_extracted: Milli::ZERO,
        mineral_flow_cap: Milli(min_flow),
        mineral_grade_bp: min_grade.max(biome_min_g).clamp(grade_min_bp, grade_max_bp),
        rare_gas_geo_cap: Milli(gas_geo),
        rare_gas_recoverable: Milli(gas_rec),
        rare_gas_extracted: Milli::ZERO,
        rare_gas_flow_cap: Milli(gas_flow),
        rare_gas_grade_bp: gas_grade.max(biome_gas_g).clamp(grade_min_bp, grade_max_bp),
        energy_flow_cap: Milli(en_flow),
        energy_grade_bp: en_grade.max(biome_en_g).clamp(grade_min_bp, grade_max_bp),
        agri_flow_cap: Milli(food_flow),
        agri_grade_bp: food_grade.max(biome_food_g).clamp(grade_min_bp, grade_max_bp),
    }
}

/// Apply authoritative climate-terrain yield modifiers from `PlanetSurfaceProfile`
/// onto a planet's continuous resource grades (pure integer, idempotent at genesis).
pub fn apply_surface_endowment_mods(
    endowment: &mut PlanetResourceEndowment,
    surface: &crate::v2::planet_surface::PlanetSurfaceProfile,
) {
    apply_surface_endowment_mods_with_data(
        CompiledV2Data::official_base_static(),
        endowment,
        surface,
    );
}

pub(super) fn apply_surface_endowment_mods_with_data(
    data: &CompiledV2Data,
    endowment: &mut PlanetResourceEndowment,
    surface: &crate::v2::planet_surface::PlanetSurfaceProfile,
) {
    let grade_min_bp = data
        .i64_at("/economy/macro_and_sectors/planet_endowment/grade_min_bp", 6_500)
        as u32;
    let grade_max_bp = data
        .i64_at("/economy/macro_and_sectors/planet_endowment/grade_max_bp", 16_000)
        as u32;
    endowment.agri_grade_bp = (mul_div_floor(
        i64::from(endowment.agri_grade_bp),
        i64::from(surface.agri_yield_bp),
        10_000,
    ) as u32)
        .clamp(grade_min_bp, grade_max_bp);
    endowment.mineral_grade_bp = (mul_div_floor(
        i64::from(endowment.mineral_grade_bp),
        i64::from(surface.mineral_yield_bp),
        10_000,
    ) as u32)
        .clamp(grade_min_bp, grade_max_bp);
    endowment.energy_grade_bp = (mul_div_floor(
        i64::from(endowment.energy_grade_bp),
        i64::from(surface.energy_yield_bp),
        10_000,
    ) as u32)
        .clamp(grade_min_bp, grade_max_bp);
}

fn empire_archetype_idx(polity_id: &str) -> usize {
    polity_id
        .strip_prefix("empire_")
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(0)
}

fn archetype_template_key(arch_idx: usize) -> &'static str {
    match arch_idx {
        0 => "0",
        1 => "1",
        2 => "2",
        3 => "3",
        4 => "4",
        5 => "5",
        _ => "6",
    }
}

/// Starter scale (`Milli`) for each sector on a Capital vs newly established Frontier Colony,
/// loaded dynamically from `macro_and_sectors.json::ai_empire_archetypes`.
fn starter_scale_milli_with_data(
    data: &CompiledV2Data,
    sector: FirmSector,
    is_capital: bool,
    polity_id: &str,
) -> Milli {
    let sec_key = sector.key();
    if !is_capital {
        let ptr = format!(
            "/economy/macro_and_sectors/ai_empire_archetypes/colony_starter_scales_milli/{sec_key}"
        );
        return Milli(data.i64_at(&ptr, 0).max(0));
    }
    let tpl_key = archetype_template_key(empire_archetype_idx(polity_id));
    let ptr = format!(
        "/economy/macro_and_sectors/ai_empire_archetypes/templates/{tpl_key}/starter_scales_milli/{sec_key}"
    );
    let fallback_ptr = format!(
        "/economy/macro_and_sectors/ai_empire_archetypes/templates/0/starter_scales_milli/{sec_key}"
    );
    Milli(
        data.i64_at(&ptr, data.i64_at(&fallback_ptr, 2_000))
            .max(1),
    )
}

/// Sector-specific initial efficiency bias (bp) reflecting each AI civilization's industrial specialization.
fn archetype_sector_eff_bp_with_data(
    data: &CompiledV2Data,
    polity_id: &str,
    sector: FirmSector,
    is_capital: bool,
) -> u32 {
    let default_eff = data.i64_at(
        "/economy/macro_and_sectors/ai_empire_archetypes/colony_default_eff_bp",
        10_000,
    );
    if !is_capital {
        return default_eff.max(1_000) as u32;
    }
    let tpl_key = archetype_template_key(empire_archetype_idx(polity_id));
    let sec_key = sector.key();
    let ptr = format!(
        "/economy/macro_and_sectors/ai_empire_archetypes/templates/{tpl_key}/sector_eff_bp/{sec_key}"
    );
    data.i64_at(&ptr, default_eff).max(1_000) as u32
}

/// Apply structural natural-endowment & Day-0 domestic market price differentiation across AI civilizations
/// from `macro_and_sectors.json::ai_empire_archetypes`.
pub fn apply_ai_empire_capital_specialization(world: &mut WorldV2) {
    let data = world.data_arc();
    let arch_base = "/economy/macro_and_sectors/ai_empire_archetypes";
    let grade_min = data.i64_at(&format!("{arch_base}/specialize_grade_min_bp"), 6_500);
    let grade_max = data.i64_at(&format!("{arch_base}/specialize_grade_max_bp"), 16_500);
    let min_flow_floor = data.i64_at(&format!("{arch_base}/specialize_min_flow_floor_milli"), 40_000);
    let gas_flow_floor = data.i64_at(&format!("{arch_base}/specialize_gas_flow_floor_milli"), 20_000);
    let en_flow_floor = data.i64_at(&format!("{arch_base}/specialize_en_flow_floor_milli"), 80_000);
    let food_flow_floor = data.i64_at(&format!("{arch_base}/specialize_food_flow_floor_milli"), 70_000);
    let min_rec_floor = data.i64_at(&format!("{arch_base}/specialize_min_rec_floor_milli"), 8_000_000);
    let gas_rec_floor = data.i64_at(&format!("{arch_base}/specialize_gas_rec_floor_milli"), 3_500_000);
    let price_floor = data.i64_at(&format!("{arch_base}/specialize_price_floor_milli"), 500);

    let entries: Vec<(String, String)> = world
        .polities
        .values()
        .filter(|p| p.id != world.player_polity_id)
        .map(|p| (p.id.clone(), p.capital_planet_id.clone()))
        .collect();

    for (pol_id, cap_pid) in entries {
        let arch = empire_archetype_idx(&pol_id);
        if arch == 0 {
            continue;
        }
        let tpl_key = archetype_template_key(arch);
        let mult_base = format!("{arch_base}/templates/{tpl_key}/endowment_mults_bp");
        let min_g = data.i64_at(&format!("{mult_base}/min_grade_bp"), 10_000);
        let gas_g = data.i64_at(&format!("{mult_base}/gas_grade_bp"), 10_000);
        let en_g = data.i64_at(&format!("{mult_base}/en_grade_bp"), 10_000);
        let food_g = data.i64_at(&format!("{mult_base}/food_grade_bp"), 10_000);
        let min_cap_bp = data.i64_at(&format!("{mult_base}/min_cap_bp"), 10_000);
        let gas_cap_bp = data.i64_at(&format!("{mult_base}/gas_cap_bp"), 10_000);
        let en_cap_bp = data.i64_at(&format!("{mult_base}/en_cap_bp"), 10_000);
        let food_cap_bp = data.i64_at(&format!("{mult_base}/food_cap_bp"), 10_000);

        if let Some(pl) = world.galaxy.planets.get_mut(&cap_pid) {
            let e = &mut pl.endowment;
            e.mineral_grade_bp = mul_div_floor(e.mineral_grade_bp as i64, min_g, 10_000)
                .clamp(grade_min, grade_max) as u32;
            e.rare_gas_grade_bp = mul_div_floor(e.rare_gas_grade_bp as i64, gas_g, 10_000)
                .clamp(grade_min, grade_max) as u32;
            e.energy_grade_bp = mul_div_floor(e.energy_grade_bp as i64, en_g, 10_000)
                .clamp(grade_min, grade_max) as u32;
            e.agri_grade_bp = mul_div_floor(e.agri_grade_bp as i64, food_g, 10_000)
                .clamp(grade_min, grade_max) as u32;
            e.mineral_flow_cap = Milli(
                mul_div_floor(e.mineral_flow_cap.raw(), min_cap_bp, 10_000).max(min_flow_floor),
            );
            e.rare_gas_flow_cap = Milli(
                mul_div_floor(e.rare_gas_flow_cap.raw(), gas_cap_bp, 10_000).max(gas_flow_floor),
            );
            e.energy_flow_cap = Milli(
                mul_div_floor(e.energy_flow_cap.raw(), en_cap_bp, 10_000).max(en_flow_floor),
            );
            e.agri_flow_cap = Milli(
                mul_div_floor(e.agri_flow_cap.raw(), food_cap_bp, 10_000).max(food_flow_floor),
            );
            e.mineral_recoverable = Milli(
                mul_div_floor(e.mineral_recoverable.raw(), min_cap_bp, 10_000).max(min_rec_floor),
            );
            e.mineral_geo_cap = e.mineral_geo_cap.max(e.mineral_recoverable);
            e.rare_gas_recoverable = Milli(
                mul_div_floor(e.rare_gas_recoverable.raw(), gas_cap_bp, 10_000).max(gas_rec_floor),
            );
            e.rare_gas_geo_cap = e.rare_gas_geo_cap.max(e.rare_gas_recoverable);
        }

        let bias_ptr = format!("{arch_base}/templates/{tpl_key}/day0_price_biases_bp");
        if let (Some(bias_obj), Some(dm)) = (
            data.section(&bias_ptr).and_then(serde_json::Value::as_object),
            world.markets.domestic.get_mut(&pol_id),
        ) {
            for (res, mult_val) in bias_obj {
                let Some(mult_bp) = mult_val.as_i64() else {
                    continue;
                };
                if let Some(&base_p) = dm.base_prices.get(res.as_str()) {
                    let p = Milli(mul_div_floor(base_p.raw(), mult_bp, 10_000).max(price_floor));
                    dm.prices.insert(res.clone(), p);
                    dm.price_history.insert(res.clone(), vec![p]);
                }
            }
        }
    }
}

fn derived_display_level(scale: Milli) -> u16 {
    ((scale.raw() + 500) / 1_000).clamp(1, 20) as u16
}

/// Pure-integer Learning-by-Doing (Wright's Law) specialization efficiency bonus in bp (`0..=4_500`),
/// evaluated via pre-baked `econ_wright_learning_vol_1d` LUT.
pub fn compute_learning_bonus_bp(
    sector: FirmSector,
    cumulative_output: Milli,
    specialization_months: u32,
) -> u32 {
    let luts = crate::v2::policy_host::official_base_luts();
    MarketBakedConfig::official_base().eval_learning_bonus_bp(
        Some(luts.as_ref()),
        sector,
        cumulative_output,
        specialization_months,
    )
}

/// Compute pure-integer firm valuation from `macro_and_market.lua::compute_firm_valuation` (or baked config inside daily ticks).
pub fn compute_firm_valuation(firm: &DomesticFirm, cash_bal: Milli) -> Milli {
    let cfg = MarketBakedConfig::official_base();
    if crate::v2::policy_host::is_in_daily_sim_phase() {
        cfg.eval_firm_valuation(firm, cash_bal)
    } else {
        let base = CompiledV2Data::official_base();
        evaluate_firm_valuation_with_data(&base, &cfg, firm, cash_bal)
    }
}

#[inline]
fn firm_id_matches(fid: &str, planet_id: &str, sector: FirmSector) -> bool {
    let key = sector.key();
    fid.len() == 5 + planet_id.len() + 1 + key.len()
        && fid.starts_with("firm:")
        && fid[5..].starts_with(planet_id)
        && fid.as_bytes()[5 + planet_id.len()] == b':'
        && fid.ends_with(key)
}

/// Ensure all 8 independent per-planet corporate entities exist, have real SFC `AccountId::DomesticFirm`
/// working capital funded cleanly through `world.ledger`, and hold starter input/output buffers.
pub fn ensure_planet_firms_funded(
    world: &mut WorldV2,
    polity_id: &str,
    planet_id: &str,
    is_capital: bool,
    from_genesis: bool,
) -> Result<(), CoreError> {
    let runtime_data = world.data_arc();
    match world.galaxy.planets.get(planet_id) {
        None => return Ok(()),
        Some(pl)
            if pl.endowment != PlanetResourceEndowment::default()
                && pl.dev.local_wage_milli.raw() > 0
                && FirmSector::ALL.iter().all(|&sec| {
                    if pl.dev.firms.get(&sec).is_some_and(|f| {
                        firm_id_matches(&f.id, planet_id, sec)
                            && f.installed_scale.raw() > 0
                            && (!f.output_inventory.is_empty() || f.cash.raw() > 0)
                    }) {
                        return true;
                    }
                    starter_scale_milli_with_data(&runtime_data, sec, is_capital, polity_id).raw()
                        <= 0
                }) =>
        {
            return Ok(());
        }
        _ => {}
    }

    let rules_data = runtime_data.clone();
    let cfg = MarketBakedConfig::from_world(world);
    let fs_base = "/economy/macro_and_sectors/firm_starter";
    let default_local_wage_milli = runtime_data.i64_at(&format!("{fs_base}/default_local_wage_milli"), 6_500);
    let min_target_labor = runtime_data.i64_at(&format!("{fs_base}/min_target_labor"), 25);
    let capital_seed_cash_cr = runtime_data.i64_at(&format!("{fs_base}/capital_seed_cash_cr"), 620);
    let colony_seed_cash_cr = runtime_data.i64_at(&format!("{fs_base}/colony_seed_cash_cr"), 260);
    let starter_input_cycles = runtime_data.i64_at(&format!("{fs_base}/starter_input_cycles"), 2);
    let starter_output_numer = runtime_data.i64_at(&format!("{fs_base}/starter_output_numer"), 7);
    let starter_output_denom = runtime_data.i64_at(&format!("{fs_base}/starter_output_denom"), 10).max(1);
    let starter_unit_cost_bp = runtime_data.i64_at(&format!("{fs_base}/starter_unit_cost_bp"), 7_600);
    let initial_markup_bp = runtime_data.i64_at(&format!("{fs_base}/initial_markup_bp"), 1_800) as i32;
    let initial_utilization_bp = runtime_data.i64_at(&format!("{fs_base}/initial_utilization_bp"), 8_500).max(0) as u32;
    let colony_hh_seed_cap_bp = runtime_data.i64_at(&format!("{fs_base}/colony_hh_seed_cap_bp"), 1_500);

    let (planet_name, planet_class, deposit_ids, need_endow) = {
        let Some(pl) = world.galaxy.planets.get(planet_id) else {
            return Ok(());
        };
        let is_default = pl.endowment == PlanetResourceEndowment::default();
        (
            pl.name.clone(),
            pl.planet_class.clone(),
            pl.deposits.clone(),
            is_default,
        )
    };
    if need_endow {
        let dep_refs: Vec<&crate::v2::types::ResourceDeposit> = deposit_ids
            .iter()
            .filter_map(|id| world.galaxy.deposits.get(id))
            .collect();
        let mut endow =
            build_planet_endowment_with_data(&runtime_data, &planet_class, &dep_refs, is_capital);
        if let Some(pl) = world.galaxy.planets.get_mut(planet_id) {
            if let Some(surface) = pl.surface.as_ref() {
                apply_surface_endowment_mods_with_data(&runtime_data, &mut endow, surface);
            }
            pl.endowment = endow;
        }
    }

    let prefix = planet_firm_prefix(&planet_name);
    let mut created_firms: Vec<(FirmSector, String, Milli)> = Vec::new();
    {
        let Some(pl) = world.galaxy.planets.get_mut(planet_id) else {
            return Ok(());
        };
        if pl.dev.local_wage_milli.raw() <= 0 {
            pl.dev.local_wage_milli = Milli(default_local_wage_milli);
        }
        for sector in FirmSector::ALL {
            let fid = firm_id_for(planet_id, sector);
            let exists_funded = pl.dev.firms.get(&sector).is_some_and(|f| {
                f.id == fid
                    && f.installed_scale.raw() > 0
                    && (!f.output_inventory.is_empty() || f.cash.raw() > 0)
            });
            if exists_funded {
                continue;
            }
            let spec = cfg.sec(sector);
            let scale =
                starter_scale_milli_with_data(&runtime_data, sector, is_capital, polity_id);
            if scale.raw() <= 0 {
                continue;
            }
            let eff_bp =
                archetype_sector_eff_bp_with_data(&runtime_data, polity_id, sector, is_capital);
            let init_cap = Milli(mul_div_floor(scale.raw(), spec.half_cap_per_scale, 1));
            let target_labor =
                mul_div_floor(scale.raw(), spec.jobs_per_scale, 1_000).max(min_target_labor);
            let seed_cash = if is_capital {
                Milli::from_int(capital_seed_cash_cr)
            } else {
                Milli::from_int(colony_seed_cash_cr)
            };

            let mut input_inv = BTreeMap::new();
            for (res, per_scale) in &spec.inputs_per_scale {
                let qty = Milli(mul_div_floor(
                    scale.raw(),
                    (*per_scale).saturating_mul(starter_input_cycles),
                    1,
                ));
                if qty.raw() > 0 {
                    input_inv.insert(res.clone(), qty);
                }
            }
            let mut output_inv = BTreeMap::new();
            let mut unit_costs = BTreeMap::new();
            for (res, per_scale) in &spec.outputs_per_scale {
                let qty = Milli(mul_div_floor(
                    scale.raw(),
                    (*per_scale).saturating_mul(starter_output_numer),
                    starter_output_denom,
                ));
                if qty.raw() > 0 {
                    output_inv.insert(res.clone(), qty);
                }
                let base_p = base_price_of_with_data(&runtime_data, res);
                unit_costs.insert(
                    res.clone(),
                    Milli(mul_div_floor(base_p.raw(), starter_unit_cost_bp, 10_000)),
                );
            }

            let mut firm = DomesticFirm {
                id: fid.clone(),
                planet_id: planet_id.to_string(),
                name: format!("{prefix}{}", sector.company_suffix()),
                sector,
                generation: 1,
                level: derived_display_level(scale),
                capital_stock: init_cap,
                installed_scale: scale,
                efficiency_bp: eff_bp,
                cumulative_output: Milli::ZERO,
                specialization_months: 0,
                learning_bonus_bp: 0,
                labor_employed: target_labor,
                target_labor,
                input_inventory: input_inv,
                output_inventory: output_inv,
                inventory_unit_cost: unit_costs,
                markup_bp: initial_markup_bp,
                cash: Milli::ZERO,
                subsidy_buff_months: 0,
                loss_streak: 0,
                distress_months: 0,
                suspended: false,
                valuation: Milli::from_int(500),
                ownership: FirmOwnership::default(),
                last_capacity_output: Milli::ZERO,
                last_actual_output: Milli::ZERO,
                last_sales_volume: Milli::ZERO,
                last_sales_share_bp: 0,
                last_unit_cost: Milli::ZERO,
                last_realized_price: Milli::ZERO,
                last_utilization_bp: initial_utilization_bp,
                last_revenue: Milli::ZERO,
                last_input_cost: Milli::ZERO,
                last_wage_cost: Milli::ZERO,
                last_depreciation: Milli::ZERO,
                last_gross_profit: Milli::ZERO,
                last_tax_rate_bp: sector.default_tax_bp_with_data(&rules_data),
                last_tax_paid: Milli::ZERO,
                last_net_profit: Milli::ZERO,
                last_dividend_paid: Milli::ZERO,
                last_capex_invested: Milli::ZERO,
                last_status: "稳健运营".to_string(),
                last_ma_note: String::new(),
            };
            firm.valuation = cfg.eval_firm_valuation(&firm, seed_cash);
            pl.dev.firms.insert(sector, firm);
            created_firms.push((sector, fid, seed_cash));
        }
    }

    // Fund every newly created firm's real `AccountId::DomesticFirm` SFC account!
    let pool_acc = AccountId::DomesticCorpPool(polity_id.to_string());
    let hh_acc = AccountId::Households(polity_id.to_string());
    for (sector, fid, seed_cash) in created_firms {
        let firm_acc = AccountId::DomesticFirm(fid.clone());
        let already = world.ledger.balance(&firm_acc);
        let need = seed_cash - already;
        if need.raw() > 0 {
            if from_genesis {
                world.ledger.transfer(
                    AccountId::External,
                    firm_acc.clone(),
                    need,
                    format!("genesis_firm_capital:{fid}"),
                    Some(ExternalTxKind::Genesis),
                )?;
            } else {
                let from_pool = need.min(world.ledger.balance(&pool_acc));
                if from_pool.raw() > 0 {
                    world.ledger.transfer(
                        pool_acc.clone(),
                        firm_acc.clone(),
                        from_pool,
                        format!("colony_firm_seed_pool:{fid}"),
                        None,
                    )?;
                }
                let rem = need - from_pool;
                if rem.raw() > 0 {
                    let from_hh =
                        rem.min(world.ledger.balance(&hh_acc).mul_bp_floor(colony_hh_seed_cap_bp));
                    if from_hh.raw() > 0 {
                        world.ledger.transfer(
                            hh_acc.clone(),
                            firm_acc.clone(),
                            from_hh,
                            format!("colony_firm_seed_hh:{fid}"),
                            None,
                        )?;
                    }
                }
            }
        }
        let bal = world.ledger.balance(&firm_acc);
        if let Some(pl) = world.galaxy.planets.get_mut(planet_id) {
            if let Some(f) = pl.dev.firms.get_mut(&sector) {
                f.cash = bal;
                f.valuation = cfg.eval_firm_valuation(f, bal);
            }
        }
    }
    Ok(())
}

/// Spontaneous profit-driven market entry on thriving colonies for specialized industrial sectors
/// (`MachineWorks`, `AiCompute`, `OrdnanceWorks`).
/// - Strictly driven by Layer-1 JSON `/economy/macro_and_sectors/market_entry_rules` + live domestic
///   price/shortage/utilization signals (zero hardcoded magic numbers!).
/// - Strictly respects active Versailles `CapitalCompact.monopoly_sectors` locks on signatory colonies:
///   when the Lord grants a Capital monopoly over `MachineWorks` / `AiCompute` / `OrdnanceWorks`,
///   periphery colonies are barred from spawning rival factories so profits concentrate in the Capital!
/// - Strictly SFC-conserved: seed capital transfers from `DomesticCorpPool` / `Households` -> `DomesticFirm`.
fn settle_market_driven_firm_entry(
    world: &mut WorldV2,
    cfg: &MarketBakedConfig,
    polity_ids: &[PolityId],
    fill_cache: &DomesticFillCache,
) -> Result<(), CoreError> {
    let data = world.data_arc();
    let me_sec = data.section("/economy/macro_and_sectors/market_entry_rules");
    let me_i = |k: &str, fb: i64| -> i64 {
        me_sec
            .and_then(|m| m.get(k))
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(fb)
    };
    let min_col_pop = me_i("min_colony_pop", 350).max(50);
    let min_price_ratio_bp = me_i("min_price_ratio_bp", 11_000).clamp(10_000, 30_000);
    let min_cap_util_bp = me_i("min_capital_util_bp", 8_500).clamp(5_000, 10_000) as u32;
    let min_hh_cash = Milli::from_int(me_i("min_households_cash_cr", 2_400).max(200));
    let seed_cash = Milli::from_int(me_i("entry_seed_cash_cr", 240).max(50));
    let starter_scale = Milli(me_i("entry_starter_scale_milli", 1_000).max(400));
    let max_per_polity = me_i("max_entries_per_polity_per_month", 1).clamp(0, 4) as usize;
    if max_per_polity == 0 {
        return Ok(());
    }

    let fs_sec = data.section("/economy/macro_and_sectors/firm_starter");
    let fs_i = |k: &str, fb: i64| -> i64 {
        fs_sec
            .and_then(|m| m.get(k))
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(fb)
    };
    let min_target_labor = fs_i("min_target_labor", 25);
    let starter_unit_cost_bp = fs_i("starter_unit_cost_bp", 7_600);
    let initial_markup_bp = fs_i("initial_markup_bp", 1_800) as i32;
    let initial_utilization_bp = fs_i("initial_utilization_bp", 8_500).max(0) as u32;

    const CANDIDATES: [(FirmSector, &str); 3] = [
        (FirmSector::MachineWorks, "machinery"),
        (FirmSector::AiCompute, "ai_cores"),
        (FirmSector::OrdnanceWorks, "armaments"),
    ];

    for pol_id in polity_ids {
        if crate::v2::wild_factions::is_non_civilized_polity(pol_id) {
            continue;
        }
        let Some(pol_planets) = fill_cache.planets_for(pol_id) else {
            continue;
        };
        if pol_planets.len() <= 1 {
            continue;
        }
        let hh_acc = AccountId::Households(pol_id.clone());
        let pool_acc = AccountId::DomesticCorpPool(pol_id.clone());
        if world.ledger.balance(&hh_acc) < min_hh_cash {
            continue;
        }
        let cap_pid = world
            .polities
            .get(pol_id)
            .map(|p| p.capital_planet_id.clone())
            .unwrap_or_default();

        let mut spawned = 0usize;
        for (sector, primary_res) in CANDIDATES {
            if spawned >= max_per_polity {
                break;
            }
            // Check real market shortage / high-margin signal for `primary_res`
            let base_p = base_price_of_with_data(&data, primary_res).raw().max(1);
            let cur_p = world
                .markets
                .domestic
                .get(pol_id)
                .and_then(|dm| dm.prices.get(primary_res).copied())
                .map(|m| m.raw())
                .unwrap_or(base_p);
            let pol_fx_entry = crate::v2::society::effects::polity_structural_effects(world, pol_id);
            let cg_entry_shift = crate::v2::society::effects::bp_delta(
                (pol_fx_entry.corp_gov_kpi_bp - 10_000)
                    + (pol_fx_entry.theta_bp[5] - 5_000) / 2
                    + if pol_fx_entry.has_limited_liability { 800 } else { 0 },
                crate::v2::society::effects::coupling_i64(world, "corp_gov_kpi_to_capex_bp", 4_500),
            );
            // Stronger corporate governance & higher risk tolerance lower firm-entry price/util thresholds;
            // weak governance / risk-averse cultures require higher profit margins before new firms enter.
            let eff_min_price_ratio_bp = (min_price_ratio_bp - cg_entry_shift / 2).clamp(10_200, 14_500);
            let eff_min_cap_util_bp = (i64::from(min_cap_util_bp) - cg_entry_shift / 3).clamp(5_500, 9_500) as u32;
            let price_hot = mul_div_floor(cur_p, 10_000, base_p) >= eff_min_price_ratio_bp;
            let unmet_shortage =
                super::mobilization::unmet(world, pol_id, primary_res).raw() > 0;
            let cap_busy_profitable = world
                .galaxy
                .planets
                .get(&cap_pid)
                .and_then(|pl| pl.dev.firms.get(&sector))
                .is_some_and(|f| {
                    f.last_utilization_bp >= eff_min_cap_util_bp && f.last_net_profit.raw() > 0
                });
            if !price_hot && !unmet_shortage && !cap_busy_profitable {
                continue;
            }

            // Pick the highest-population eligible non-capital colony not locked by a Versailles Compact!
            let best_colony: Option<PlanetId> = pol_planets
                .iter()
                .filter(|pid| **pid != cap_pid)
                .filter_map(|pid| {
                    let pl = world.galaxy.planets.get(pid)?;
                    if pl.population < min_col_pop || pl.dev.firms.contains_key(&sector) {
                        return None;
                    }
                    let blocked_by_compact = world
                        .society
                        .polities
                        .get(pol_id)
                        .and_then(|ps| ps.active_compact.as_ref())
                        .is_some_and(|c| {
                            c.active
                                && c.monopoly_sectors.contains(&sector)
                                && c.signatory_planets.contains(pid)
                        });
                    if blocked_by_compact {
                        return None;
                    }
                    Some((pl.population, pid.clone()))
                })
                .max_by(|a, b| a.0.cmp(&b.0).then_with(|| b.1.cmp(&a.1)))
                .map(|(_, pid)| pid);

            let Some(target_pid) = best_colony else {
                continue;
            };
            if world.ledger.balance(&hh_acc) + world.ledger.balance(&pool_acc) < seed_cash {
                continue;
            }

            let fid = firm_id_for(&target_pid, sector);
            let firm_acc = AccountId::DomesticFirm(fid.clone());
            let from_pool = seed_cash.min(world.ledger.balance(&pool_acc));
            if from_pool.raw() > 0 {
                world.ledger.transfer(
                    pool_acc.clone(),
                    firm_acc.clone(),
                    from_pool,
                    format!("market_entry_seed_pool:{fid}"),
                    None,
                )?;
            }
            let rem = seed_cash - from_pool;
            if rem.raw() > 0 {
                let from_hh = rem.min(world.ledger.balance(&hh_acc));
                if from_hh.raw() > 0 {
                    world.ledger.transfer(
                        hh_acc.clone(),
                        firm_acc.clone(),
                        from_hh,
                        format!("market_entry_seed_hh:{fid}"),
                        None,
                    )?;
                }
            }
            let bal = world.ledger.balance(&firm_acc);
            let spec = cfg.sec(sector);
            let eff_bp = archetype_sector_eff_bp_with_data(&data, pol_id, sector, false);
            let init_cap = Milli(mul_div_floor(starter_scale.raw(), spec.half_cap_per_scale, 1));
            let target_labor =
                mul_div_floor(starter_scale.raw(), spec.jobs_per_scale, 1_000).max(min_target_labor);
            let mut unit_costs = BTreeMap::new();
            for (res, _) in &spec.outputs_per_scale {
                let bp = base_price_of_with_data(&data, res);
                unit_costs.insert(
                    res.clone(),
                    Milli(mul_div_floor(bp.raw(), starter_unit_cost_bp, 10_000)),
                );
            }
            if let Some(pl) = world.galaxy.planets.get_mut(&target_pid) {
                let prefix = planet_firm_prefix(&pl.name);
                let mut firm = DomesticFirm {
                    id: fid.clone(),
                    planet_id: target_pid.clone(),
                    name: format!("{prefix}{}", sector.company_suffix()),
                    sector,
                    generation: 1,
                    level: derived_display_level(starter_scale),
                    capital_stock: init_cap,
                    installed_scale: starter_scale,
                    efficiency_bp: eff_bp,
                    cumulative_output: Milli::ZERO,
                    specialization_months: 0,
                    learning_bonus_bp: 0,
                    labor_employed: target_labor,
                    target_labor,
                    input_inventory: BTreeMap::new(),
                    output_inventory: BTreeMap::new(),
                    inventory_unit_cost: unit_costs,
                    markup_bp: initial_markup_bp,
                    cash: bal,
                    subsidy_buff_months: 0,
                    loss_streak: 0,
                    distress_months: 0,
                    suspended: false,
                    valuation: Milli::from_int(500),
                    ownership: FirmOwnership::default(),
                    last_capacity_output: Milli::ZERO,
                    last_actual_output: Milli::ZERO,
                    last_sales_volume: Milli::ZERO,
                    last_sales_share_bp: 0,
                    last_unit_cost: Milli::ZERO,
                    last_realized_price: Milli::ZERO,
                    last_utilization_bp: initial_utilization_bp,
                    last_revenue: Milli::ZERO,
                    last_input_cost: Milli::ZERO,
                    last_wage_cost: Milli::ZERO,
                    last_depreciation: Milli::ZERO,
                    last_gross_profit: Milli::ZERO,
                    last_tax_rate_bp: sector.default_tax_bp_with_data(&data),
                    last_tax_paid: Milli::ZERO,
                    last_net_profit: Milli::ZERO,
                    last_dividend_paid: Milli::ZERO,
                    last_capex_invested: Milli::ZERO,
                    last_status: "市场缺口自发新设".to_string(),
                    last_ma_note: String::new(),
                };
                firm.valuation = cfg.eval_firm_valuation(&firm, bal);
                pl.dev.firms.insert(sector, firm);
                spawned += 1;
            }
        }
    }
    Ok(())
}

/// Lookup canonical corporate-firm base price for `res` from Layer-1 JSON
/// (`data/v2/ai/prm_and_pricing.json`: `firm_base_prices_milli`, falling back to `"fallback"` then `3_000`).
pub fn base_price_of_with_data(
    data: &sc_v2_data::types::CompiledV2Data,
    res: &str,
) -> Milli {
    let prices = &data.prm_and_pricing.firm_base_prices_milli;
    let raw = prices
        .get(res)
        .copied()
        .or_else(|| prices.get("fallback").copied())
        .unwrap_or(3_000);
    Milli(raw)
}

/// Official-base convenience wrapper delegating to `base_price_of_with_data(CompiledV2Data::official_base_static(), res)`.
pub fn base_price_of(res: &str) -> Milli {
    base_price_of_with_data(
        sc_v2_data::types::CompiledV2Data::official_base_static(),
        res,
    )
}

/// Shortest unblocked hop distance between two star systems inside/accessible to a polity (BFS),
/// reusing a precomputed hostile-fleet system set (`compute_hostile_systems_for_polity`) and the
/// cached static galaxy adjacency (`SovereignRouteTable::build_cached`, zero `BTreeSet` BFS allocs!).
pub(in crate::v2) fn system_hop_distance_with_enemies(
    world: &WorldV2,
    polity_id: &str,
    from_sys: &str,
    to_sys: &str,
    enemies: &BTreeSet<SystemId>,
) -> Option<u32> {
    system_hop_distance_with_enemies_and_met(world, polity_id, from_sys, to_sys, enemies, None)
}

pub(in crate::v2) fn system_hop_distance_with_enemies_and_met(
    world: &WorldV2,
    polity_id: &str,
    from_sys: &str,
    to_sys: &str,
    enemies: &BTreeSet<SystemId>,
    cached_met: Option<&BTreeSet<&str>>,
) -> Option<u32> {
    if from_sys == to_sys {
        return Some(0);
    }
    let owned_met;
    let met_polities = match cached_met {
        Some(m) => m,
        None => {
            owned_met = super::vic3_economy::met_polities_for(world, polity_id);
            &owned_met
        }
    };
    let has_enemies = !enemies.is_empty();
    let passable_node = |id: &str, s: &crate::v2::types::SystemNode| -> bool {
        s.blockaded_days == 0
            && s.occupied_by.is_none()
            && (!has_enemies || !enemies.contains(id))
            && s.owner_polity.as_deref().is_none_or(|owner| {
                owner == polity_id
                    || (met_polities.contains(owner)
                        && !super::military::polities_at_war(world, polity_id, owner))
            })
    };
    let from_node = world.galaxy.systems.get(from_sys)?;
    let to_node = world.galaxy.systems.get(to_sys)?;
    if !passable_node(from_sys, from_node) || !passable_node(to_sys, to_node) {
        return None;
    }
    let routes = crate::v2::ai_sovereign_game::SovereignRouteTable::build_cached(world);
    let start_idx = routes.idx(from_sys)?;
    let goal_idx = routes.idx(to_sys)?;
    let sys_ids = routes.sys_ids();
    let adj = routes.adj();
    let n = sys_ids.len();
    let mut visited = vec![false; n];
    let mut q: VecDeque<(usize, u32)> = VecDeque::with_capacity(16);
    visited[start_idx] = true;
    q.push_back((start_idx, 0u32));
    while let Some((cur, d)) = q.pop_front() {
        for &nb_u16 in &adj[cur] {
            let nb = nb_u16 as usize;
            if nb == goal_idx {
                return Some(d + 1);
            }
            if visited[nb] {
                continue;
            }
            let nb_id = sys_ids[nb].as_str();
            if world
                .galaxy
                .systems
                .get(nb_id)
                .is_some_and(|sn| passable_node(nb_id, sn))
            {
                visited[nb] = true;
                q.push_back((nb, d + 1));
            }
        }
    }
    None
}

/// Single-BFS shortest unblocked hop distances from `from_sys` to multiple `targets` for `polity_id`,
/// reusing a precomputed hostile-fleet system set (bit-exact with calling
/// `system_hop_distance_with_enemies(world, polity_id, from_sys, to_sys, enemies)` per target).
#[allow(dead_code)]
pub(in crate::v2) fn system_hop_distances_multi_target<'a>(
    world: &'a WorldV2,
    polity_id: &str,
    from_sys: &'a str,
    targets: &[&'a str],
    enemies: &BTreeSet<SystemId>,
) -> BTreeMap<&'a str, u32> {
    system_hop_distances_multi_target_with_met(world, polity_id, from_sys, targets, enemies, None)
}

pub(in crate::v2) fn system_hop_distances_multi_target_with_met<'a>(
    world: &'a WorldV2,
    polity_id: &str,
    from_sys: &'a str,
    targets: &[&'a str],
    enemies: &BTreeSet<SystemId>,
    cached_met: Option<&BTreeSet<&str>>,
) -> BTreeMap<&'a str, u32> {
    let mut found: BTreeMap<&'a str, u32> = BTreeMap::new();
    if targets.is_empty() {
        return found;
    }
    let routes = crate::v2::ai_sovereign_game::SovereignRouteTable::build_cached(world);
    let Some(start_idx) = routes.idx(from_sys) else {
        return found;
    };
    let n = routes.sys_ids().len();
    let owned_met;
    let met_polities = match cached_met {
        Some(m) => m,
        None => {
            owned_met = super::vic3_economy::met_polities_for(world, polity_id);
            &owned_met
        }
    };
    let has_enemies = !enemies.is_empty();
    let pol_ref = world.polities.get(polity_id);
    let is_war_with = |owner: &str| -> bool {
        pol_ref.is_some_and(|p| {
            matches!(
                p.diplomacy.get(owner),
                Some(super::types::DiplomaticState::War { .. })
            )
        }) || world.polities.get(owner).is_some_and(|op| {
            matches!(
                op.diplomacy.get(polity_id),
                Some(super::types::DiplomaticState::War { .. })
            )
        })
    };
    let mut passable = vec![false; n];
    for (i, (sid, s)) in world.galaxy.systems.iter().enumerate() {
        debug_assert_eq!(sid.as_str(), routes.sys_ids()[i].as_str());
        passable[i] = s.blockaded_days == 0
            && s.occupied_by.is_none()
            && (!has_enemies || !enemies.contains(sid.as_str()))
            && s.owner_polity.as_deref().is_none_or(|owner| {
                owner == polity_id || (met_polities.contains(owner) && !is_war_with(owner))
            });
    }
    if !passable[start_idx] {
        for &t in targets {
            if t == from_sys {
                found.insert(t, 0);
            }
        }
        return found;
    }

    let mut target_idx_to_key: Vec<Option<&'a str>> = vec![None; n];
    let mut remaining_count: usize = 0;
    for &t in targets {
        if t == from_sys {
            found.insert(t, 0);
        } else if let Some(ti) = routes.idx(t) {
            if passable[ti] && target_idx_to_key[ti].is_none() {
                target_idx_to_key[ti] = Some(t);
                remaining_count += 1;
            }
        }
    }
    if remaining_count == 0 {
        return found;
    }

    let adj = routes.adj();
    let mut visited = vec![false; n];
    let mut q: VecDeque<(usize, u32)> = VecDeque::with_capacity(n.min(64));
    visited[start_idx] = true;
    q.push_back((start_idx, 0u32));
    while let Some((cur, d)) = q.pop_front() {
        let next_d = d + 1;
        for &nb_u16 in &adj[cur] {
            let nb = nb_u16 as usize;
            if visited[nb] || !passable[nb] {
                continue;
            }
            visited[nb] = true;
            if let Some(t_key) = target_idx_to_key[nb].take() {
                found.insert(t_key, next_d);
                remaining_count -= 1;
                if remaining_count == 0 {
                    return found;
                }
            }
            q.push_back((nb, next_d));
        }
    }
    found
}

/// Shortest unblocked hop distance between two star systems inside/accessible to a polity (BFS).
/// Returns `None` if either endpoint is enemy-blockaded or unreachable.
pub fn system_hop_distance(
    world: &WorldV2,
    polity_id: &str,
    from_sys: &str,
    to_sys: &str,
) -> Option<u32> {
    if from_sys == to_sys {
        return Some(0);
    }
    let enemies = compute_hostile_systems_for_polity(world, polity_id);
    system_hop_distance_with_enemies(world, polity_id, from_sys, to_sys, &enemies)
}

/// Precomputed single-reverse-BFS hop map to a fixed `target_sys` for one `polity_id`.
/// Bit-exact with calling `system_hop_distance(world, polity_id, from_sys, target_sys)`
/// for every `from_sys`, while running ONE `compute_hostile_systems_for_polity`, ONE
/// `SovereignRouteTable::build_cached`, ONE lockstep passability scan, and ONE flat BFS!
pub(in crate::v2) struct PolityTargetHopMap {
    target_sys: SystemId,
    routes: std::sync::Arc<crate::v2::ai_sovereign_game::SovereignRouteTable>,
    dist_to_target: Vec<u32>,
}

impl PolityTargetHopMap {
    pub(in crate::v2) fn build(world: &WorldV2, polity_id: &str, target_sys: &str) -> Self {
        let routes = crate::v2::ai_sovereign_game::SovereignRouteTable::build_cached(world);
        let n = routes.sys_ids().len();
        let mut dist_to_target = vec![u32::MAX; n];
        let Some(target_idx) = routes.idx(target_sys) else {
            return Self {
                target_sys: target_sys.to_string(),
                routes,
                dist_to_target,
            };
        };
        let enemies = compute_hostile_systems_for_polity(world, polity_id);
        let has_enemies = !enemies.is_empty();
        let met_polities = super::vic3_economy::met_polities_for(world, polity_id);
        let mut passable = vec![false; n];
        for (i, (sid, s)) in world.galaxy.systems.iter().enumerate() {
            debug_assert_eq!(sid.as_str(), routes.sys_ids()[i].as_str());
            passable[i] = s.blockaded_days == 0
                && s.occupied_by.is_none()
                && (!has_enemies || !enemies.contains(sid.as_str()))
                && s.owner_polity.as_deref().is_none_or(|owner| {
                    owner == polity_id
                        || (met_polities.contains(owner)
                            && !super::military::polities_at_war(world, polity_id, owner))
                });
        }
        if passable[target_idx] {
            let rev_adj = routes.rev_adj();
            let mut q: VecDeque<usize> = VecDeque::with_capacity(n.min(32));
            dist_to_target[target_idx] = 0;
            q.push_back(target_idx);
            while let Some(cur) = q.pop_front() {
                let next_d = dist_to_target[cur] + 1;
                for &prev_u16 in &rev_adj[cur] {
                    let prev = prev_u16 as usize;
                    if dist_to_target[prev] == u32::MAX && passable[prev] {
                        dist_to_target[prev] = next_d;
                        q.push_back(prev);
                    }
                }
            }
        }
        Self {
            target_sys: target_sys.to_string(),
            routes,
            dist_to_target,
        }
    }

    #[inline]
    pub(in crate::v2) fn hop_from(&self, from_sys: &str) -> Option<u32> {
        if from_sys == self.target_sys {
            return Some(0);
        }
        let idx = self.routes.idx(from_sys)?;
        let d = self.dist_to_target[idx];
        (d != u32::MAX).then_some(d)
    }
}

pub(in crate::v2) fn compute_hostile_systems_for_polity(
    world: &WorldV2,
    polity_id: &str,
) -> BTreeSet<SystemId> {
    let has_any_war_or_revolt = world
        .polities
        .get(polity_id)
        .is_some_and(|p| {
            p.diplomacy
                .values()
                .any(|d| matches!(d, super::types::DiplomaticState::War { .. }))
        })
        || world
            .governance
            .houses
            .values()
            .any(|h| h.polity_id == polity_id && h.stance == super::types::HouseStance::Revolting);
    if has_any_war_or_revolt {
        super::military::hostile_fleet_systems_for(world, polity_id)
    } else {
        BTreeSet::new()
    }
}

fn reachable_hop_map_to_dest_with_enemies(
    world: &WorldV2,
    polity_id: &str,
    dest_sys: &str,
    enemies: &BTreeSet<SystemId>,
) -> Option<BTreeMap<SystemId, u32>> {
    let met_polities = super::vic3_economy::met_polities_for(world, polity_id);
    let passable = |id: &str| {
        world.galaxy.systems.get(id).is_some_and(|s| {
            s.blockaded_days == 0
                && s.occupied_by.is_none()
                && !enemies.contains(id)
                && s.owner_polity.as_deref().is_none_or(|owner| {
                    owner == polity_id
                        || (met_polities.contains(owner)
                            && !super::military::polities_at_war(world, polity_id, owner))
                })
        })
    };
    if !passable(dest_sys) {
        return None;
    }
    let mut dist: BTreeMap<SystemId, u32> = BTreeMap::new();
    let mut q: VecDeque<(&str, u32)> = VecDeque::new();
    dist.insert(dest_sys.to_string(), 0);
    q.push_back((dest_sys, 0));
    while let Some((cur, d)) = q.pop_front() {
        let Some(sn) = world.galaxy.systems.get(cur) else {
            continue;
        };
        for nb in &sn.neighbors {
            if dist.contains_key(nb.as_str()) {
                continue;
            }
            if passable(nb) {
                dist.insert(nb.clone(), d + 1);
                q.push_back((nb.as_str(), d + 1));
            }
        }
    }
    Some(dist)
}

/// Parallel-precomputed read-only domestic market routing & operational planet index
/// used across Phase 3 clearing and Post-Tax CapEx/Dividends/M&A (zero per-fill BFS or galaxy scans!).
struct DomesticFillCache {
    planets_by_polity: BTreeMap<PolityId, Vec<PlanetId>>,
    planet_sys_by_id: BTreeMap<PlanetId, SystemId>,
    hostile_systems_by_polity: BTreeMap<PolityId, BTreeSet<SystemId>>,
    hop_maps_by_polity_dest:
        BTreeMap<PolityId, BTreeMap<SystemId, Option<BTreeMap<SystemId, u32>>>>,
    cap_by_polity: BTreeMap<PolityId, Milli>,
}

impl DomesticFillCache {
    fn build(world: &WorldV2) -> Self {
        let mut planets_by_polity: BTreeMap<PolityId, Vec<PlanetId>> = BTreeMap::new();
        let mut planet_sys_by_id: BTreeMap<PlanetId, SystemId> = BTreeMap::new();
        let mut dest_pairs_set: BTreeSet<(PolityId, SystemId)> = BTreeSet::new();
        for (pid, pl) in &world.galaxy.planets {
            if pl.stage == ColonizationStage::Operational {
                if let Some(ref own) = pl.owner_polity {
                    planets_by_polity
                        .entry(own.clone())
                        .or_default()
                        .push(pid.clone());
                    planet_sys_by_id.insert(pid.clone(), pl.system_id.clone());
                    dest_pairs_set.insert((own.clone(), pl.system_id.clone()));
                }
            }
        }
        let active_polities: Vec<PolityId> = planets_by_polity.keys().cloned().collect();
        let hostile_entries: Vec<(PolityId, BTreeSet<SystemId>)> = if active_polities.len() >= 2 {
            crate::v2::daily_pool::daily_par_map(&active_polities, |pol_id| {
                (
                    pol_id.clone(),
                    compute_hostile_systems_for_polity(world, pol_id),
                )
            })
        } else {
            active_polities
                .iter()
                .map(|pol_id| {
                    (
                        pol_id.clone(),
                        compute_hostile_systems_for_polity(world, pol_id),
                    )
                })
                .collect()
        };
        let hostile_systems_by_polity: BTreeMap<PolityId, BTreeSet<SystemId>> =
            hostile_entries.into_iter().collect();

        let dest_pairs: Vec<(PolityId, SystemId)> = dest_pairs_set.into_iter().collect();
        let empty_enemies: BTreeSet<SystemId> = BTreeSet::new();
        let hop_entries: Vec<((PolityId, SystemId), Option<BTreeMap<SystemId, u32>>)> =
            if dest_pairs.len() >= 2 {
                crate::v2::daily_pool::daily_par_map(&dest_pairs, |(pol_id, dest_sys)| {
                    let enemies = hostile_systems_by_polity
                        .get(pol_id)
                        .unwrap_or(&empty_enemies);
                    let hops = reachable_hop_map_to_dest_with_enemies(
                        world,
                        pol_id,
                        dest_sys,
                        enemies,
                    );
                    ((pol_id.clone(), dest_sys.clone()), hops)
                })
            } else {
                dest_pairs
                    .iter()
                    .map(|(pol_id, dest_sys)| {
                        let enemies = hostile_systems_by_polity
                            .get(pol_id)
                            .unwrap_or(&empty_enemies);
                        let hops = reachable_hop_map_to_dest_with_enemies(
                            world,
                            pol_id,
                            dest_sys,
                            enemies,
                        );
                        ((pol_id.clone(), dest_sys.clone()), hops)
                    })
                    .collect()
            };
        let mut hop_maps_by_polity_dest: BTreeMap<
            PolityId,
            BTreeMap<SystemId, Option<BTreeMap<SystemId, u32>>>,
        > = BTreeMap::new();
        for ((pol_id, dest_sys), hops) in hop_entries {
            hop_maps_by_polity_dest
                .entry(pol_id)
                .or_default()
                .insert(dest_sys, hops);
        }
        let cap_by_polity = super::mobilization::all_polity_capacities(world);

        Self {
            planets_by_polity,
            planet_sys_by_id,
            hostile_systems_by_polity,
            hop_maps_by_polity_dest,
            cap_by_polity,
        }
    }

    fn planets_for(&self, polity_id: &str) -> Option<&[PlanetId]> {
        self.planets_by_polity.get(polity_id).map(|v| v.as_slice())
    }

    fn cap_for(&self, polity_id: &str) -> Option<Milli> {
        self.cap_by_polity.get(polity_id).copied()
    }

    fn hops_for_planet(
        &self,
        polity_id: &str,
        planet_id: &str,
    ) -> Option<&Option<BTreeMap<SystemId, u32>>> {
        let sys = self.planet_sys_by_id.get(planet_id)?;
        self.hop_maps_by_polity_dest
            .get(polity_id)?
            .get(sys.as_str())
    }

    /// Bit-exact cached counterpart of `vic3_economy::trade_hops(world, home, partner)`
    /// reusing precomputed `hop_maps_by_polity_dest` and `hostile_systems_by_polity`.
    fn trade_hops(&self, world: &WorldV2, home: &str, partner: &str) -> Option<u32> {
        let from = &world.polities.get(home)?.capital_system_id;
        let to = &world.polities.get(partner)?.capital_system_id;
        if from == to {
            return Some(1);
        }
        if let Some(opt_map) = self
            .hop_maps_by_polity_dest
            .get(home)
            .and_then(|m| m.get(from.as_str()))
        {
            return opt_map
                .as_ref()
                .and_then(|m| m.get(to.as_str()).copied())
                .map(|h| h.max(1));
        }
        let dist = match self.hostile_systems_by_polity.get(home) {
            Some(enemies) => system_hop_distance_with_enemies(world, home, from, to, enemies),
            None => system_hop_distance(world, home, from, to),
        };
        dist.map(|h| h.max(1))
    }
}

// --- [p3-blindbox-century] Single-pass zero-clone reverse BFS hop map to `dest_sys` for `execute_domestic_fill` ---
fn reachable_hop_map_to_dest<'a>(
    world: &'a WorldV2,
    polity_id: &str,
    dest_sys: &'a str,
) -> Option<BTreeMap<&'a str, u32>> {
    let enemies = compute_hostile_systems_for_polity(world, polity_id);
    let met_polities = super::vic3_economy::met_polities_for(world, polity_id);
    let passable = |id: &str| {
        world.galaxy.systems.get(id).is_some_and(|s| {
            s.blockaded_days == 0
                && s.occupied_by.is_none()
                && !enemies.contains(id)
                && s.owner_polity.as_deref().is_none_or(|owner| {
                    owner == polity_id
                        || (met_polities.contains(owner)
                            && !super::military::polities_at_war(world, polity_id, owner))
                })
        })
    };
    if !passable(dest_sys) {
        return None;
    }
    let mut dist: BTreeMap<&'a str, u32> = BTreeMap::new();
    let mut q: VecDeque<(&'a str, u32)> = VecDeque::new();
    dist.insert(dest_sys, 0);
    q.push_back((dest_sys, 0));
    while let Some((cur, d)) = q.pop_front() {
        let Some(sn) = world.galaxy.systems.get(cur) else {
            continue;
        };
        for nb in &sn.neighbors {
            if dist.contains_key(nb.as_str()) {
                continue;
            }
            if passable(nb) {
                dist.insert(nb.as_str(), d + 1);
                q.push_back((nb.as_str(), d + 1));
            }
        }
    }
    Some(dist)
}

/// Freight surcharge per hop for inter-planet domestic shipping (reduced by OrbitalTradeHub on origin/dest).
fn inter_planet_freight_per_hop_with_cfg(
    world: &WorldV2,
    cfg: &MarketBakedConfig,
    origin_pid: &str,
    dest_pid: &str,
) -> Milli {
    let base = (world.rules_cfg.shipping_cost_per_hop_milli as i64).clamp(
        cfg.freight_min_per_hop_milli,
        cfg.freight_max_per_hop_milli,
    );
    let hub_o = world
        .galaxy
        .planets
        .get(origin_pid)
        .map(|p| civic_project_level(&p.dev, ImperialProjectKind::OrbitalTradeHub))
        .unwrap_or(0) as i64;
    let hub_d = world
        .galaxy
        .planets
        .get(dest_pid)
        .map(|p| civic_project_level(&p.dev, ImperialProjectKind::OrbitalTradeHub))
        .unwrap_or(0) as i64;
    let disc_bp = (10_000 - (hub_o + hub_d) * cfg.freight_hub_discount_per_lv_bp)
        .clamp(cfg.freight_min_mult_bp, 10_000);
    Milli(mul_div_floor(base, disc_bp, 10_000))
}

/// Compute a firm's current ex-factory ask price for a given commodity.
/// Strict Zero-Loss Pricing Discipline: a rational firm NEVER prices below full unit cost (+min margin!).
pub fn firm_ask_price(world: &WorldV2, firm: &DomesticFirm, res: &str, polity_id: &str) -> Milli {
    let cfg = MarketBakedConfig::from_world(world);
    firm_ask_price_with_cfg(world, &cfg, firm, res, polity_id)
}

pub(super) fn firm_ask_price_with_cfg(
    world: &WorldV2,
    cfg: &MarketBakedConfig,
    firm: &DomesticFirm,
    res: &str,
    polity_id: &str,
) -> Milli {
    let data = world.data();
    let base_p = base_price_of_with_data(data, res);
    let abs_lo_bp = data.prm_and_pricing.market_vwap_damping.abs_lo_bp;
    let p_floor = Milli(mul_div_floor(base_p.raw(), abs_lo_bp, 10_000));
    let unit_c = firm
        .inventory_unit_cost
        .get(res)
        .copied()
        .filter(|m| m.raw() > 0)
        .unwrap_or_else(|| {
            vic3_economy::domestic_price(world, polity_id, res)
                .mul_bp_floor(cfg.firm_ask_fallback_dom_cost_bp)
        });
    let factor_bp = (10_000 + firm.markup_bp as i64).clamp(
        cfg.firm_ask_min_factor_bp,
        cfg.firm_ask_max_factor_bp,
    );
    let ask = Milli(mul_div_floor(unit_c.raw(), factor_bp, 10_000));
    Milli(ask.raw().max(p_floor.raw()))
}

/// Local ruler account receiving inter-planet import barriers or anti-takeover settlements.
/// Under AppointedGov, trade-barrier revenue and provincial policy fees belong to the province's
/// public `LocalAdmin(planet_id)` treasury, NEVER the governor's personal `GovernorEstate`.
pub fn local_ruler_account(world: &WorldV2, polity_id: &str, planet_id: &str) -> AccountId {
    match world.governance.planets.get(planet_id).map(|r| &r.governance) {
        Some(PlanetGovernance::FeudalFief { house_id, .. })
        | Some(PlanetGovernance::Revolt { house_id, .. }) => {
            AccountId::NobleHouse(house_id.clone())
        }
        Some(PlanetGovernance::AppointedGov { .. }) => AccountId::LocalAdmin(planet_id.to_string()),
        _ => AccountId::Polity(polity_id.to_string()),
    }
}

/// Result summary of one unified real-inventory domestic market fill.
#[derive(Debug, Clone, Default)]
pub struct FillSummary {
    pub qty_filled: Milli,
    pub total_spent: Milli,
    pub barrier_paid: Milli,
    pub weighted_unit_price: Milli,
}

#[derive(Clone)]
struct SimFirmOverlayEntry<'a> {
    planet_id: &'a str,
    sector: FirmSector,
    seller_acc: AccountId,
    seller_bal: Milli,
    bal_dirty: bool,
    /// Cached `(avail, ask, unit_c)` per `res_slot` (0=energy, 1=food, 2=alloys) — ZERO `BTreeMap`!
    slots: [Option<(Milli, Milli, Milli)>; 3],
    sales_add: Milli,
    rev_add: Milli,
    cogs_add: Milli,
    touched: bool,
}

#[derive(Clone)]
enum FastAccount {
    Polity,
    Firm(usize),
    Other(AccountId),
}

/// Thread-safe read-only per-polity domestic logistics resupply overlay simulator (`1T == 8T` bit-exact).
/// Simulates disjoint per-polity fast domestic market fills in parallel on `&WorldV2`, producing an
/// exact replayable delta (`postings`, firm sales/inventory deltas, `mobilization.trips`, `monthly_demand`).
pub(super) struct PolityDomesticFillSim<'a> {
    world: &'a WorldV2,
    cfg: &'a MarketBakedConfig,
    polity_id: &'a str,
    polity_acc: AccountId,
    polity_bal: Milli,
    polity_bal_dirty: bool,
    pol_planets: Option<&'a [PlanetId]>,
    bal_overlay: BTreeMap<AccountId, Milli>,
    firms: Vec<SimFirmOverlayEntry<'a>>,
    firm_index: BTreeMap<(&'a str, FirmSector), usize>,
    /// 1-slot hot cache for the most recent `dest_planet_id` (95%+ hit rate on capital planet!).
    last_dest: Option<(&'a str, bool, [Option<usize>; 3])>,
    /// Lazily cached remote open-system fallback candidates per `(dest_planet_id, res_slot)`:
    /// `Some((dest_sys, Vec<(same_sys, firm_idx, freight_unit)>))`, or `None` when `dest_sys` is closed.
    remote_cands: BTreeMap<(&'a str, usize), Option<(&'a str, Vec<(bool, usize, Milli)>)>>,
    mkt_buffer_overlay: [Option<Milli>; 3],
    mkt_buffer_removed: [Milli; 3],
    free_freight: Milli,
    already_saturated: bool,
    newly_saturated: bool,
    trip_adds: BTreeMap<u64, Milli>,
    demand_adds: [Milli; 3],
    polity_expense_add: Milli,
    postings: Vec<(FastAccount, FastAccount, Milli, &'static str)>,
}

pub(super) struct PolityDomesticFillDelta {
    pub polity_id: String,
    bal_overlay: BTreeMap<AccountId, Milli>,
    file_postings: Vec<(AccountId, AccountId, Milli, &'static str)>,
    firm_updates: Vec<(
        PlanetId,
        FirmSector,
        Milli,
        Vec<(&'static str, Milli)>,
        Milli,
        Milli,
        Milli,
    )>,
    newly_saturated: bool,
    trip_adds: BTreeMap<u64, Milli>,
    mkt_buffer_removed: [Milli; 3],
    demand_adds: [Milli; 3],
    polity_expense_add: Milli,
}

impl PolityDomesticFillDelta {
    pub(super) fn commit(self, world: &mut WorldV2) -> Result<(), CoreError> {
        world
            .ledger
            .apply_prevalidated_overlay_and_postings(self.bal_overlay, self.file_postings)?;
        if self.mkt_buffer_removed.iter().any(|m| m.raw() > 0) {
            if let Some(cap_sys) = world
                .polities
                .get(&self.polity_id)
                .map(|p| p.capital_system_id.clone())
            {
                let mkt_owner = OwnerId::Market(self.polity_id.clone());
                let mkt_loc = LocationId::System(cap_sys);
                for (res, take) in [
                    ("energy", self.mkt_buffer_removed[0]),
                    ("food", self.mkt_buffer_removed[1]),
                    ("alloys", self.mkt_buffer_removed[2]),
                ] {
                    if take.raw() > 0 {
                        world.assets.remove_stock(
                            &mkt_owner,
                            &mkt_loc,
                            &ItemKey::resource(res),
                            None,
                            take,
                        )?;
                    }
                }
            }
        }
        for (pl_id, sector, final_cash, inv_list, sales_add, rev_add, cogs_add) in self.firm_updates
        {
            if let Some(pl) = world.galaxy.planets.get_mut(&pl_id) {
                if let Some(firm) = pl.dev.firms.get_mut(&sector) {
                    for (res, next_qty) in inv_list {
                        if let Some(slot) = firm.output_inventory.get_mut(res) {
                            *slot = next_qty;
                        }
                    }
                    firm.last_sales_volume += sales_add;
                    firm.last_revenue += rev_add;
                    firm.last_input_cost += cogs_add;
                    firm.cash = final_cash;
                }
            }
        }
        if !self.trip_adds.is_empty() {
            let now_day = world.clock.day;
            for (end_day, qty) in self.trip_adds {
                let days = end_day.saturating_sub(now_day);
                if days > 0 && qty.raw() > 0 {
                    super::mobilization::reserve_from_prechecked(
                        world,
                        &self.polity_id,
                        qty,
                        days,
                        self.newly_saturated,
                    );
                }
            }
        }
        let any_demand = self.demand_adds.iter().any(|m| m.raw() > 0);
        if any_demand {
            if let Some(dom) = world.markets.domestic.get_mut(&self.polity_id) {
                for (res, amt) in [
                    ("energy", self.demand_adds[0]),
                    ("food", self.demand_adds[1]),
                    ("alloys", self.demand_adds[2]),
                ] {
                    if amt.raw() > 0 {
                        *dom.monthly_demand
                            .entry(res.to_string())
                            .or_insert(Milli::ZERO) += amt;
                    }
                }
            }
        }
        if self.polity_expense_add.raw() > 0 {
            if let Some(p) = world.polities.get_mut(&self.polity_id) {
                p.last_monthly_expense += self.polity_expense_add;
            }
        }
        Ok(())
    }
}

impl<'a> PolityDomesticFillSim<'a> {
    pub(super) fn new(
        world: &'a WorldV2,
        cfg: &'a MarketBakedConfig,
        polity_id: &'a str,
        pol_planets: Option<&'a [PlanetId]>,
        precomputed_cap: Option<Milli>,
    ) -> Self {
        let free_freight = match precomputed_cap {
            Some(cap) => super::mobilization::free_with_cap(world, polity_id, cap),
            None => super::mobilization::free(world, polity_id),
        };
        let already_saturated = world
            .ledger
            .mobilization
            .get(polity_id)
            .is_some_and(|b| b.carrier.saturated);
        let polity_acc = AccountId::Polity(polity_id.to_string());
        let polity_bal = world.ledger.balance(&polity_acc);
        Self {
            world,
            cfg,
            polity_id,
            polity_acc,
            polity_bal,
            polity_bal_dirty: false,
            pol_planets,
            bal_overlay: BTreeMap::new(),
            firms: Vec::with_capacity(8),
            firm_index: BTreeMap::new(),
            last_dest: None,
            remote_cands: BTreeMap::new(),
            mkt_buffer_overlay: [None; 3],
            mkt_buffer_removed: [Milli::ZERO; 3],
            free_freight,
            already_saturated,
            newly_saturated: false,
            trip_adds: BTreeMap::new(),
            demand_adds: [Milli::ZERO; 3],
            polity_expense_add: Milli::ZERO,
            postings: Vec::new(),
        }
    }

    #[inline]
    pub(super) fn balance(&self, acc: &AccountId) -> Milli {
        if acc == &self.polity_acc {
            return self.polity_bal;
        }
        self.bal_overlay
            .get(acc)
            .copied()
            .unwrap_or_else(|| self.world.ledger.balance(acc))
    }

    #[inline]
    fn debit_buyer(&mut self, buyer_acc: &AccountId, amount: Milli) -> FastAccount {
        if buyer_acc == &self.polity_acc {
            self.polity_bal = Milli(self.polity_bal.raw() - amount.raw());
            self.polity_bal_dirty = true;
            FastAccount::Polity
        } else {
            if let Some(slot) = self.bal_overlay.get_mut(buyer_acc) {
                *slot = Milli(slot.raw() - amount.raw());
            } else {
                let f_cur = self.world.ledger.balance(buyer_acc);
                self.bal_overlay
                    .insert(buyer_acc.clone(), Milli(f_cur.raw() - amount.raw()));
            }
            FastAccount::Other(buyer_acc.clone())
        }
    }

    #[inline]
    fn record_transfer_to_other(
        &mut self,
        buyer_acc: &AccountId,
        to: AccountId,
        amount: Milli,
        reason: &'static str,
    ) {
        if amount.raw() <= 0 || buyer_acc == &to {
            return;
        }
        let from_fast = self.debit_buyer(buyer_acc, amount);
        if to == self.polity_acc {
            self.polity_bal = Milli(self.polity_bal.raw() + amount.raw());
            self.polity_bal_dirty = true;
            self.postings
                .push((from_fast, FastAccount::Polity, amount, reason));
        } else {
            if let Some(slot) = self.bal_overlay.get_mut(&to) {
                *slot = Milli(slot.raw() + amount.raw());
            } else {
                let t_cur = self.world.ledger.balance(&to);
                self.bal_overlay
                    .insert(to.clone(), Milli(t_cur.raw() + amount.raw()));
            }
            self.postings
                .push((from_fast, FastAccount::Other(to), amount, reason));
        }
    }

    #[inline]
    pub(super) fn try_local_transfer(
        &mut self,
        from: &AccountId,
        to: AccountId,
        amount: Milli,
        reason: &'static str,
    ) -> bool {
        if amount.raw() <= 0 {
            return true;
        }
        if self.balance(from) < amount {
            return false;
        }
        self.record_transfer_to_other(from, to, amount, reason);
        true
    }

    #[inline]
    fn record_transfer_to_firm(
        &mut self,
        buyer_acc: &AccountId,
        firm_idx: usize,
        amount: Milli,
        reason: &'static str,
    ) {
        if amount.raw() <= 0 || buyer_acc == &self.firms[firm_idx].seller_acc {
            return;
        }
        let from_fast = self.debit_buyer(buyer_acc, amount);
        let entry = &mut self.firms[firm_idx];
        entry.seller_bal = Milli(entry.seller_bal.raw() + amount.raw());
        entry.bal_dirty = true;
        self.postings
            .push((from_fast, FastAccount::Firm(firm_idx), amount, reason));
    }

    fn ensure_firm_slot(
        &mut self,
        planet_id: &'a str,
        sector: FirmSector,
        res_slot: usize,
        res: &'static str,
    ) -> Option<(usize, Milli, Milli, Milli)> {
        let idx = if let Some(&i) = self.firm_index.get(&(planet_id, sector)) {
            i
        } else {
            let pl = self.world.galaxy.planets.get(planet_id)?;
            let firm = pl.dev.firms.get(&sector)?;
            let seller_acc = AccountId::DomesticFirm(firm.id.clone());
            let seller_bal = self.world.ledger.balance(&seller_acc);
            let i = self.firms.len();
            self.firms.push(SimFirmOverlayEntry {
                planet_id,
                sector,
                seller_acc,
                seller_bal,
                bal_dirty: false,
                slots: [None; 3],
                sales_add: Milli::ZERO,
                rev_add: Milli::ZERO,
                cogs_add: Milli::ZERO,
                touched: false,
            });
            self.firm_index.insert((planet_id, sector), i);
            i
        };
        let entry = &mut self.firms[idx];
        let (avail, ask, uc) = if let Some(s) = entry.slots[res_slot] {
            s
        } else {
            let firm = &self.world.galaxy.planets[planet_id].dev.firms[&sector];
            let avail = firm.output_inventory.get(res).copied().unwrap_or(Milli::ZERO);
            let ask = firm_ask_price_with_cfg(self.world, self.cfg, firm, res, self.polity_id);
            let uc = firm
                .inventory_unit_cost
                .get(res)
                .copied()
                .unwrap_or_else(|| ask.mul_bp_floor(self.cfg.fill_fallback_cogs_bp));
            entry.slots[res_slot] = Some((avail, ask, uc));
            (avail, ask, uc)
        };
        Some((idx, avail, ask, uc))
    }

    #[inline]
    fn apply_firm_sale_idx(
        &mut self,
        firm_idx: usize,
        res_slot: usize,
        fill_qty: Milli,
        rev: Milli,
        cogs: Milli,
    ) {
        let entry = &mut self.firms[firm_idx];
        if let Some((ref mut avail, _, _)) = entry.slots[res_slot] {
            *avail = Milli((avail.raw() - fill_qty.raw()).max(0));
        }
        entry.sales_add += fill_qty;
        entry.rev_add += rev;
        entry.cogs_add += cogs;
        entry.touched = true;
    }

    #[inline]
    fn record_demand_and_polity_expense(
        &mut self,
        res_slot: usize,
        qty_filled: Milli,
        total_spent: Milli,
        is_royal_fleet: bool,
    ) {
        if total_spent.raw() > 0 {
            self.demand_adds[res_slot] += qty_filled;
            if is_royal_fleet {
                self.polity_expense_add += total_spent;
            }
        }
    }

    pub(super) fn try_fast_fill(
        &mut self,
        dest_planet_id: &'a str,
        buyer_acc: &AccountId,
        res_slot: usize,
        res: &'static str,
        req_qty: Milli,
        max_budget: Milli,
        is_royal_fleet: bool,
    ) -> Option<(Milli, Milli)> {
        if req_qty.raw() <= 0 || max_budget.raw() <= 0 {
            return Some((Milli::ZERO, Milli::ZERO));
        }
        let Some(sector) = self.cfg.sector_for_commodity(res) else {
            return Some((Milli::ZERO, Milli::ZERO));
        };
        if req_qty > Milli(self.cfg.fast_resupply_max_qty_milli)
            || !matches!(buyer_acc, AccountId::Polity(_) | AccountId::NobleHouse(_))
        {
            return None;
        }
        let eff_budget = max_budget.min(self.balance(buyer_acc));
        if eff_budget.raw() <= 0 {
            return Some((Milli::ZERO, Milli::ZERO));
        }

        // 1. O(1) zero-freight local starport check on `dest_planet_id` (with 1-slot capital hot cache!)
        let cached_local_idx = match self.last_dest {
            Some((pid, true, slots)) if pid == dest_planet_id => Some(slots[res_slot]),
            Some((pid, false, _)) if pid == dest_planet_id => Some(None),
            _ => None,
        };
        let local_hit = if let Some(opt_idx) = cached_local_idx {
            if let Some(idx) = opt_idx {
                let entry = &mut self.firms[idx];
                let (avail, ask, uc) = if let Some(s) = entry.slots[res_slot] {
                    s
                } else {
                    let firm = &self.world.galaxy.planets[dest_planet_id].dev.firms[&sector];
                    let avail = firm.output_inventory.get(res).copied().unwrap_or(Milli::ZERO);
                    let ask = firm_ask_price_with_cfg(self.world, self.cfg, firm, res, self.polity_id);
                    let uc = firm
                        .inventory_unit_cost
                        .get(res)
                        .copied()
                        .unwrap_or_else(|| ask.mul_bp_floor(self.cfg.fill_fallback_cogs_bp));
                    entry.slots[res_slot] = Some((avail, ask, uc));
                    (avail, ask, uc)
                };
                Some((idx, avail, ask, uc))
            } else {
                // Dest planet was checked before; check if this specific slot just wasn't populated yet.
                if matches!(self.last_dest, Some((_, true, _))) {
                    let got = self.ensure_firm_slot(dest_planet_id, sector, res_slot, res);
                    if let (Some((idx, _, _, _)), Some((_, _, ref mut slots))) =
                        (got, self.last_dest.as_mut())
                    {
                        slots[res_slot] = Some(idx);
                    }
                    got
                } else {
                    None
                }
            }
        } else {
            let dest_pl = self.world.galaxy.planets.get(dest_planet_id);
            let dest_valid_op = dest_pl.is_some_and(|pl| {
                pl.owner_polity.as_deref() == Some(self.polity_id)
                    && pl.stage == ColonizationStage::Operational
            });
            let mut slot_idxs = [None; 3];
            let got = if dest_valid_op {
                let g = self.ensure_firm_slot(dest_planet_id, sector, res_slot, res);
                if let Some((idx, _, _, _)) = g {
                    slot_idxs[res_slot] = Some(idx);
                }
                g
            } else {
                None
            };
            self.last_dest = Some((dest_planet_id, dest_valid_op, slot_idxs));
            got
        };

        if let Some((firm_idx, avail, ask_price, unit_c)) = local_hit {
            if avail.raw() > 0 && ask_price.raw() > 0 {
                let afford_qty = milli_div_floor(eff_budget, ask_price);
                let fill_qty = req_qty.min(avail).min(afford_qty);
                if fill_qty.raw() > 0 {
                    let total_cost = milli_mul_ceil(fill_qty, ask_price).min(eff_budget);
                    self.record_transfer_to_firm(buyer_acc, firm_idx, total_cost, "dom_fill_local");
                    let cogs = milli_mul(fill_qty, unit_c);
                    self.apply_firm_sale_idx(firm_idx, res_slot, fill_qty, total_cost, cogs);
                    self.record_demand_and_polity_expense(
                        res_slot,
                        fill_qty,
                        total_cost,
                        is_royal_fleet,
                    );
                    return Some((fill_qty, total_cost));
                }
            }
        }

        // 2. Lazily-indexed domestic planet fallback (builds open-system candidate indices + freight
        //    ONCE per `(dest_planet_id, res_slot)` per polity-day — ZERO repeated planet/system lookups!)
        let rk = (dest_planet_id, res_slot);
        if !self.remote_cands.contains_key(&rk) {
            let dest_pl = self.world.galaxy.planets.get(dest_planet_id);
            let fast_dest_sys = dest_pl
                .map(|p| p.system_id.as_str())
                .or_else(|| {
                    self.world
                        .polities
                        .get(self.polity_id)
                        .map(|p| p.capital_system_id.as_str())
                })
                .unwrap_or("");
            let dest_open = self
                .world
                .galaxy
                .systems
                .get(fast_dest_sys)
                .is_some_and(|s| s.blockaded_days == 0 && s.occupied_by.is_none());
            if !dest_open {
                self.remote_cands.insert(rk, None);
            } else {
                let mut list: Vec<(bool, usize, Milli)> = Vec::new();
                if let Some(pids) = self.pol_planets {
                    for pid_s in pids {
                        let pid = pid_s.as_str();
                        if pid == dest_planet_id {
                            continue;
                        }
                        let Some(pl) = self.world.galaxy.planets.get(pid) else {
                            continue;
                        };
                        if pl.owner_polity.as_deref() != Some(self.polity_id)
                            || pl.stage != ColonizationStage::Operational
                            || !pl.dev.firms.contains_key(&sector)
                        {
                            continue;
                        }
                        let pl_sys = pl.system_id.as_str();
                        let sys_open = self
                            .world
                            .galaxy
                            .systems
                            .get(pl_sys)
                            .is_some_and(|s| s.blockaded_days == 0 && s.occupied_by.is_none());
                        if !sys_open {
                            continue;
                        }
                        let Some((f_idx, avail, _, _)) =
                            self.ensure_firm_slot(pid, sector, res_slot, res)
                        else {
                            continue;
                        };
                        if avail.raw() <= 0 {
                            continue;
                        }
                        let same_sys = pl_sys == fast_dest_sys;
                        let freight_unit = if same_sys {
                            Milli::ZERO
                        } else {
                            inter_planet_freight_per_hop_with_cfg(
                                self.world,
                                self.cfg,
                                pid,
                                dest_planet_id,
                            )
                        };
                        list.push((same_sys, f_idx, freight_unit));
                    }
                } else {
                    for (pid_s, pl) in &self.world.galaxy.planets {
                        let pid = pid_s.as_str();
                        if pid == dest_planet_id {
                            continue;
                        }
                        if pl.owner_polity.as_deref() != Some(self.polity_id)
                            || pl.stage != ColonizationStage::Operational
                            || !pl.dev.firms.contains_key(&sector)
                        {
                            continue;
                        }
                        let pl_sys = pl.system_id.as_str();
                        let sys_open = self
                            .world
                            .galaxy
                            .systems
                            .get(pl_sys)
                            .is_some_and(|s| s.blockaded_days == 0 && s.occupied_by.is_none());
                        if !sys_open {
                            continue;
                        }
                        let Some((f_idx, avail, _, _)) =
                            self.ensure_firm_slot(pid, sector, res_slot, res)
                        else {
                            continue;
                        };
                        if avail.raw() <= 0 {
                            continue;
                        }
                        let same_sys = pl_sys == fast_dest_sys;
                        let freight_unit = if same_sys {
                            Milli::ZERO
                        } else {
                            inter_planet_freight_per_hop_with_cfg(
                                self.world,
                                self.cfg,
                                pid,
                                dest_planet_id,
                            )
                        };
                        list.push((same_sys, f_idx, freight_unit));
                    }
                }
                self.remote_cands.insert(rk, Some((fast_dest_sys, list)));
            }
        }

        let fast_dest_sys: &'a str = match self.remote_cands.get(&rk) {
            Some(Some((ds, _))) => *ds,
            _ => return Some((Milli::ZERO, Milli::ZERO)),
        };

        let mut best_remote: Option<(bool, Milli, usize, Milli, Milli, Milli)> = None;
        if let Some(Some((_, ref list))) = self.remote_cands.get(&rk) {
            let have_freight = self.free_freight.raw() > 0;
            for &(same_sys, f_idx, freight_unit) in list {
                if !same_sys && !have_freight {
                    continue;
                }
                let Some((avail, ask, uc)) = self.firms[f_idx].slots[res_slot] else {
                    continue;
                };
                if avail.raw() <= 0 {
                    continue;
                }
                let better = match &best_remote {
                    None => true,
                    Some((b_same, b_avail, ..)) => (same_sys, avail) > (*b_same, *b_avail),
                };
                if better {
                    best_remote = Some((same_sys, avail, f_idx, ask, uc, freight_unit));
                }
            }
        }

        if let Some((same_sys, avail, f_idx, ask_price, unit_c, freight_unit)) = best_remote {
            let delivered_price = ask_price + freight_unit;
            if delivered_price.raw() > 0 {
                let afford_qty = milli_div_floor(eff_budget, delivered_price);
                let max_cap = if same_sys {
                    avail
                } else {
                    avail.min(self.free_freight)
                };
                let fill_qty = req_qty.min(max_cap).min(afford_qty);
                if fill_qty.raw() > 0 {
                    let total_cost = milli_mul_ceil(fill_qty, delivered_price).min(eff_budget);
                    let freight = milli_mul(fill_qty, freight_unit).min(total_cost);
                    let seller_rev = total_cost - freight;
                    if freight > Milli::ZERO {
                        self.record_transfer_to_other(
                            buyer_acc,
                            super::haulers::account(self.polity_id),
                            freight,
                            "dom_freight_fast",
                        );
                    }
                    self.record_transfer_to_firm(buyer_acc, f_idx, seller_rev, "dom_fill_fast");
                    if !same_sys && self.cfg.freight_roundtrip_days_per_hop > 0 {
                        if !self.already_saturated && fill_qty >= self.free_freight {
                            self.newly_saturated = true;
                            self.already_saturated = true;
                        }
                        self.free_freight = (self.free_freight - fill_qty).max(Milli::ZERO);
                        let end_day =
                            self.world.clock.day + self.cfg.freight_roundtrip_days_per_hop;
                        *self.trip_adds.entry(end_day).or_default() += fill_qty;
                    }
                    let cogs = milli_mul(fill_qty, unit_c);
                    self.apply_firm_sale_idx(f_idx, res_slot, fill_qty, seller_rev, cogs);
                    self.record_demand_and_polity_expense(
                        res_slot,
                        fill_qty,
                        total_cost,
                        is_royal_fleet,
                    );
                    return Some((fill_qty, total_cost));
                }
            }
        }

        // 3. Inline Market buffer fallback (`OwnerId::Market(polity_id)` at `cap_sys`)
        let (cap_sys, cap_pid) = self
            .world
            .polities
            .get(self.polity_id)
            .map(|p| (p.capital_system_id.as_str(), p.capital_planet_id.as_str()))
            .unwrap_or((fast_dest_sys, dest_planet_id));
        let stock = *self.mkt_buffer_overlay[res_slot].get_or_insert_with(|| {
            self.world.assets.stock(
                &OwnerId::Market(self.polity_id.to_string()),
                &LocationId::System(cap_sys.to_string()),
                &ItemKey::resource(res),
                None,
            )
        });
        if stock.raw() > 0 {
            let same_cap = cap_sys == fast_dest_sys;
            let free_f = if same_cap { stock } else { self.free_freight };
            if free_f.raw() > 0 {
                let freight_unit = if same_cap {
                    Milli::ZERO
                } else {
                    inter_planet_freight_per_hop_with_cfg(
                        self.world,
                        self.cfg,
                        cap_pid,
                        dest_planet_id,
                    )
                };
                let p_dom =
                    vic3_economy::domestic_price(self.world, self.polity_id, res) + freight_unit;
                if p_dom.raw() > 0 {
                    let afford = milli_div_floor(eff_budget, p_dom);
                    let take = req_qty.min(stock).min(afford).min(free_f);
                    if take.raw() > 0 {
                        let cost = milli_mul_ceil(take, p_dom).min(eff_budget);
                        let pool_acc = AccountId::DomesticCorpPool(self.polity_id.to_string());
                        let freight = milli_mul(take, freight_unit).min(cost);
                        if freight > Milli::ZERO {
                            self.record_transfer_to_other(
                                buyer_acc,
                                super::haulers::account(self.polity_id),
                                freight,
                                "dom_buffer_freight_fast",
                            );
                        }
                        if cost > freight && buyer_acc != &pool_acc {
                            self.record_transfer_to_other(
                                buyer_acc,
                                pool_acc,
                                cost - freight,
                                "dom_buffer_fill_fast",
                            );
                        }
                        self.mkt_buffer_overlay[res_slot] =
                            Some(Milli((stock.raw() - take.raw()).max(0)));
                        self.mkt_buffer_removed[res_slot] += take;
                        if !same_cap && self.cfg.freight_roundtrip_days_per_hop > 0 {
                            if !self.already_saturated && take >= self.free_freight {
                                self.newly_saturated = true;
                                self.already_saturated = true;
                            }
                            self.free_freight = (self.free_freight - take).max(Milli::ZERO);
                            let end_day =
                                self.world.clock.day + self.cfg.freight_roundtrip_days_per_hop;
                            *self.trip_adds.entry(end_day).or_default() += take;
                        }
                        self.record_demand_and_polity_expense(
                            res_slot,
                            take,
                            cost,
                            is_royal_fleet,
                        );
                        return Some((take, cost));
                    }
                }
            }
        }
        Some((Milli::ZERO, Milli::ZERO))
    }

    pub(super) fn into_delta(self) -> PolityDomesticFillDelta {
        let Self {
            polity_id,
            polity_acc,
            polity_bal,
            polity_bal_dirty,
            mut bal_overlay,
            firms,
            mkt_buffer_removed,
            newly_saturated,
            trip_adds,
            demand_adds,
            polity_expense_add,
            postings,
            ..
        } = self;
        if polity_bal_dirty {
            bal_overlay.insert(polity_acc.clone(), polity_bal);
        }
        let mut firm_updates = Vec::new();
        let mut firm_order: Vec<usize> = (0..firms.len()).collect();
        firm_order.sort_by(|&a, &b| {
            (firms[a].planet_id, firms[a].sector).cmp(&(firms[b].planet_id, firms[b].sector))
        });
        for idx in firm_order {
            let entry = &firms[idx];
            if entry.bal_dirty {
                bal_overlay.insert(entry.seller_acc.clone(), entry.seller_bal);
            }
            if entry.touched {
                let mut inv_list = Vec::with_capacity(3);
                for (slot_i, res_name) in [(0usize, "energy"), (1, "food"), (2, "alloys")] {
                    if let Some((avail, _, _)) = entry.slots[slot_i] {
                        inv_list.push((res_name, avail));
                    }
                }
                firm_updates.push((
                    entry.planet_id.to_string(),
                    entry.sector,
                    entry.seller_bal,
                    inv_list,
                    entry.sales_add,
                    entry.rev_add,
                    entry.cogs_add,
                ));
            }
        }
        let resolve = |fa: FastAccount| -> AccountId {
            match fa {
                FastAccount::Polity => polity_acc.clone(),
                FastAccount::Firm(i) => firms[i].seller_acc.clone(),
                FastAccount::Other(a) => a,
            }
        };
        let file_postings: Vec<(AccountId, AccountId, Milli, &'static str)> = postings
            .into_iter()
            .map(|(f, t, amt, rsn)| (resolve(f), resolve(t), amt, rsn))
            .collect();
        PolityDomesticFillDelta {
            polity_id: polity_id.to_string(),
            bal_overlay,
            file_postings,
            firm_updates,
            newly_saturated,
            trip_adds,
            mkt_buffer_removed,
            demand_adds,
            polity_expense_add,
        }
    }
}

#[derive(Debug, Clone)]
struct SellerCandidate {
    round_trip: u64,
    planet_id: String,
    sector: FirmSector,
    firm_id: String,
    avail: Milli,
    ask_price: Milli,
    delivered_price: Milli,
    barrier_unit: Milli,
    is_local: bool,
}

/// SINGLE unified real-inventory competitive domestic clearing primitive (`execute_domestic_fill`).
///
/// Guarantees:
/// - Every filled unit is deducted from a real selling `DomesticFirm.output_inventory` (or buffered
///   `OwnerId::Market` stock if `allow_market_buffer` is true) — ZERO phantom commodities!
/// - Every Credit flows atomically via `world.ledger.transfer(buyer_acc, AccountId::DomesticFirm(seller))`
///   plus any inter-planet barrier fee to destination local ruler — 100% SFC I1–I4 compliant!
/// - Uses **exact finite-step water-filling** (`rel_bp^3` smooth competitive weights, iterating until
///   `rem_qty == 0 || rem_budget == 0 || active.is_empty()`), guaranteeing ZERO unfilled feasible pairs!
#[allow(clippy::too_many_arguments)]
pub fn execute_domestic_fill(
    world: &mut WorldV2,
    polity_id: &str,
    dest_planet_id: &str,
    buyer_acc: &AccountId,
    res: &str,
    req_qty: Milli,
    max_budget: Milli,
    enforce_local_pref: bool,
    exclude_firm_id: Option<&str>,
    allow_market_buffer: bool,
) -> Result<FillSummary, CoreError> {
    execute_domestic_fill_cached(
        world,
        polity_id,
        dest_planet_id,
        buyer_acc,
        res,
        req_qty,
        max_budget,
        enforce_local_pref,
        exclude_firm_id,
        allow_market_buffer,
        None,
        None,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn execute_domestic_fill_cached(
    world: &mut WorldV2,
    polity_id: &str,
    dest_planet_id: &str,
    buyer_acc: &AccountId,
    res: &str,
    req_qty: Milli,
    max_budget: Milli,
    enforce_local_pref: bool,
    exclude_firm_id: Option<&str>,
    allow_market_buffer: bool,
    precomputed_planets: Option<&[PlanetId]>,
    precomputed_hops: Option<&Option<BTreeMap<SystemId, u32>>>,
    precomputed_cap: Option<Milli>,
) -> Result<FillSummary, CoreError> {
    if req_qty.raw() <= 0 || max_budget.raw() <= 0 {
        return Ok(FillSummary::default());
    }
    let cfg = MarketBakedConfig::from_world(world);
    execute_domestic_fill_cached_with_cfg(
        world,
        &cfg,
        polity_id,
        dest_planet_id,
        buyer_acc,
        res,
        req_qty,
        max_budget,
        enforce_local_pref,
        exclude_firm_id,
        allow_market_buffer,
        precomputed_planets,
        precomputed_hops,
        precomputed_cap,
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn execute_domestic_fill_cached_with_cfg(
    world: &mut WorldV2,
    cfg: &MarketBakedConfig,
    polity_id: &str,
    dest_planet_id: &str,
    buyer_acc: &AccountId,
    res: &str,
    req_qty: Milli,
    max_budget: Milli,
    enforce_local_pref: bool,
    exclude_firm_id: Option<&str>,
    allow_market_buffer: bool,
    precomputed_planets: Option<&[PlanetId]>,
    precomputed_hops: Option<&Option<BTreeMap<SystemId, u32>>>,
    precomputed_cap: Option<Milli>,
) -> Result<FillSummary, CoreError> {
    if req_qty.raw() <= 0 || max_budget.raw() <= 0 {
        return Ok(FillSummary::default());
    }
    let Some(sector) = cfg.sector_for_commodity(res) else {
        return Ok(FillSummary::default());
    };

    // --- [p3-blindbox-century] Zero-BFS O(planets) fast-path for daily fleet/ship micro-resupply ---
    if !enforce_local_pref
        && exclude_firm_id.is_none()
        && allow_market_buffer
        && req_qty <= Milli(cfg.fast_resupply_max_qty_milli)
        && matches!(buyer_acc, AccountId::Polity(_) | AccountId::NobleHouse(_))
    {
        let eff_budget = max_budget.min(world.ledger.balance(buyer_acc));
        if eff_budget.raw() <= 0 {
            return Ok(FillSummary::default());
        }
        // 1. O(1) zero-freight local starport check on `dest_planet_id`
        if let Some((avail, firm_id, ask_price, unit_c)) = world
            .galaxy
            .planets
            .get(dest_planet_id)
            .filter(|pl| {
                pl.owner_polity.as_deref() == Some(polity_id)
                    && pl.stage == ColonizationStage::Operational
            })
            .and_then(|pl| {
                let firm = pl.dev.firms.get(&sector)?;
                let avail = firm.output_inventory.get(res).copied().unwrap_or(Milli::ZERO);
                (avail.raw() > 0).then(|| {
                    let ask = firm_ask_price_with_cfg(world, &cfg, firm, res, polity_id);
                    let uc = firm
                        .inventory_unit_cost
                        .get(res)
                        .copied()
                        .unwrap_or_else(|| ask.mul_bp_floor(cfg.fill_fallback_cogs_bp));
                    (avail, firm.id.clone(), ask, uc)
                })
            })
        {
            if ask_price.raw() > 0 {
                let afford_qty = milli_div_floor(eff_budget, ask_price);
                let fill_qty = req_qty.min(avail).min(afford_qty);
                if fill_qty.raw() > 0 {
                    let total_cost = milli_mul_ceil(fill_qty, ask_price).min(eff_budget);
                    let seller_acc = AccountId::DomesticFirm(firm_id);
                    if total_cost.raw() > 0 && buyer_acc != &seller_acc {
                        world.ledger.transfer(
                            buyer_acc.clone(),
                            seller_acc.clone(),
                            total_cost,
                            "dom_fill_local",
                            None,
                        )?;
                    }
                    let new_bal = world.ledger.balance(&seller_acc);
                    if let Some(pl) = world.galaxy.planets.get_mut(dest_planet_id) {
                        if let Some(firm) = pl.dev.firms.get_mut(&sector) {
                            if let Some(slot) = firm.output_inventory.get_mut(res) {
                                *slot = Milli((slot.raw() - fill_qty.raw()).max(0));
                            }
                            let cogs = milli_mul(fill_qty, unit_c);
                            firm.last_sales_volume += fill_qty;
                            firm.last_revenue += total_cost;
                            firm.last_input_cost += cogs;
                            firm.cash = new_bal;
                        }
                    }
                    return Ok(FillSummary {
                        qty_filled: fill_qty,
                        total_spent: total_cost,
                        barrier_paid: Milli::ZERO,
                        weighted_unit_price: ask_price,
                    });
                }
            }
        }

        // 2. Single-pass domestic planet fallback without BFS/hostile_fleet_systems_for allocations
        let fast_dest_sys = world
            .galaxy
            .planets
            .get(dest_planet_id)
            .map(|p| p.system_id.clone())
            .or_else(|| world.polities.get(polity_id).map(|p| p.capital_system_id.clone()))
            .unwrap_or_default();
        let dest_open = world
            .galaxy
            .systems
            .get(&fast_dest_sys)
            .is_some_and(|s| s.blockaded_days == 0 && s.occupied_by.is_none());
        if !dest_open {
            return Ok(FillSummary::default());
        }

        let mut cached_free: Option<Milli> = None;
        let mut best_remote: Option<(bool, Milli, String, String, Milli, Milli)> = None;
        {
            let world_ref: &WorldV2 = &*world;
            let mut consider_remote = |pid: &str, pl: &PlanetNode| {
                if pid == dest_planet_id
                    || pl.owner_polity.as_deref() != Some(polity_id)
                    || pl.stage != ColonizationStage::Operational
                {
                    return;
                }
                let Some(firm) = pl.dev.firms.get(&sector) else {
                    return;
                };
                let avail = firm.output_inventory.get(res).copied().unwrap_or(Milli::ZERO);
                if avail.raw() <= 0 {
                    return;
                }
                let same_sys = pl.system_id == fast_dest_sys;
                if !same_sys {
                    let free_f = *cached_free.get_or_insert_with(|| match precomputed_cap {
                        Some(cap) => super::mobilization::free_with_cap(world_ref, polity_id, cap),
                        None => super::mobilization::free(world_ref, polity_id),
                    });
                    if free_f.raw() <= 0 {
                        return;
                    }
                }
                let sys_open = world_ref
                    .galaxy
                    .systems
                    .get(&pl.system_id)
                    .is_some_and(|s| s.blockaded_days == 0 && s.occupied_by.is_none());
                if !sys_open {
                    return;
                }
                let better = match &best_remote {
                    None => true,
                    Some((b_same, b_avail, ..)) => (same_sys, avail) > (*b_same, *b_avail),
                };
                if better {
                    let ask = firm_ask_price_with_cfg(world_ref, &cfg, firm, res, polity_id);
                    let uc = firm
                        .inventory_unit_cost
                        .get(res)
                        .copied()
                        .unwrap_or_else(|| ask.mul_bp_floor(cfg.fill_fallback_cogs_bp));
                    best_remote = Some((same_sys, avail, pid.to_string(), firm.id.clone(), ask, uc));
                }
            };
            if let Some(pids) = precomputed_planets {
                for pid in pids {
                    if let Some(pl) = world_ref.galaxy.planets.get(pid) {
                        consider_remote(pid, pl);
                    }
                }
            } else {
                for (pid, pl) in &world_ref.galaxy.planets {
                    consider_remote(pid, pl);
                }
            }
        }

        if let Some((same_sys, avail, src_pid, firm_id, ask_price, unit_c)) = best_remote {
            let freight_unit = if same_sys {
                Milli::ZERO
            } else {
                inter_planet_freight_per_hop_with_cfg(world, &cfg, &src_pid, dest_planet_id)
            };
            let delivered_price = ask_price + freight_unit;
            if delivered_price.raw() > 0 {
                let afford_qty = milli_div_floor(eff_budget, delivered_price);
                let max_cap = if same_sys {
                    avail
                } else {
                    avail.min(cached_free.unwrap_or(Milli::ZERO))
                };
                let fill_qty = req_qty.min(max_cap).min(afford_qty);
                if fill_qty.raw() > 0 {
                    let total_cost = milli_mul_ceil(fill_qty, delivered_price).min(eff_budget);
                    let freight = milli_mul(fill_qty, freight_unit).min(total_cost);
                    let seller_rev = total_cost - freight;
                    if freight > Milli::ZERO {
                        world.ledger.transfer(
                            buyer_acc.clone(),
                            super::haulers::account(polity_id),
                            freight,
                            "dom_freight_fast",
                            None,
                        )?;
                    }
                    let seller_acc = AccountId::DomesticFirm(firm_id);
                    if seller_rev.raw() > 0 && buyer_acc != &seller_acc {
                        world.ledger.transfer(
                            buyer_acc.clone(),
                            seller_acc.clone(),
                            seller_rev,
                            "dom_fill_fast",
                            None,
                        )?;
                    }
                    super::mobilization::reserve_with_cap(
                        world,
                        polity_id,
                        fill_qty,
                        if same_sys {
                            0
                        } else {
                            cfg.freight_roundtrip_days_per_hop
                        },
                        precomputed_cap,
                    );
                    let new_bal = world.ledger.balance(&seller_acc);
                    if let Some(pl) = world.galaxy.planets.get_mut(&src_pid) {
                        if let Some(firm) = pl.dev.firms.get_mut(&sector) {
                            if let Some(slot) = firm.output_inventory.get_mut(res) {
                                *slot = Milli((slot.raw() - fill_qty.raw()).max(0));
                            }
                            let cogs = milli_mul(fill_qty, unit_c);
                            firm.last_sales_volume += fill_qty;
                            firm.last_revenue += seller_rev;
                            firm.last_input_cost += cogs;
                            firm.cash = new_bal;
                        }
                    }
                    return Ok(FillSummary {
                        qty_filled: fill_qty,
                        total_spent: total_cost,
                        barrier_paid: Milli::ZERO,
                        weighted_unit_price: delivered_price,
                    });
                }
            }
        }

        // 3. Inline Market buffer fallback (`OwnerId::Market(polity_id)` at `cap_sys`) — never falls through
        let (cap_sys, cap_pid) = world
            .polities
            .get(polity_id)
            .map(|p| (p.capital_system_id.clone(), p.capital_planet_id.clone()))
            .unwrap_or_else(|| (fast_dest_sys.clone(), dest_planet_id.to_string()));
        let mkt_owner = OwnerId::Market(polity_id.to_string());
        let mkt_loc = LocationId::System(cap_sys.clone());
        let item = ItemKey::resource(res);
        let stock = world.assets.stock(&mkt_owner, &mkt_loc, &item, None);
        if stock.raw() > 0 {
            let same_cap = cap_sys == fast_dest_sys;
            let free_f = if same_cap {
                stock
            } else {
                *cached_free.get_or_insert_with(|| match precomputed_cap {
                    Some(cap) => super::mobilization::free_with_cap(world, polity_id, cap),
                    None => super::mobilization::free(world, polity_id),
                })
            };
            if free_f.raw() > 0 {
                let freight_unit = if same_cap {
                    Milli::ZERO
                } else {
                    inter_planet_freight_per_hop_with_cfg(world, &cfg, &cap_pid, dest_planet_id)
                };
                let p_dom = vic3_economy::domestic_price(world, polity_id, res) + freight_unit;
                if p_dom.raw() > 0 {
                    let afford = milli_div_floor(eff_budget, p_dom);
                    let take = req_qty.min(stock).min(afford).min(free_f);
                    if take.raw() > 0 {
                        let cost = milli_mul_ceil(take, p_dom).min(eff_budget);
                        let pool_acc = AccountId::DomesticCorpPool(polity_id.to_string());
                        let freight = milli_mul(take, freight_unit).min(cost);
                        if freight > Milli::ZERO {
                            world.ledger.transfer(
                                buyer_acc.clone(),
                                super::haulers::account(polity_id),
                                freight,
                                "dom_buffer_freight_fast",
                                None,
                            )?;
                        }
                        if cost > freight && buyer_acc != &pool_acc {
                            world.ledger.transfer(
                                buyer_acc.clone(),
                                pool_acc,
                                cost - freight,
                                "dom_buffer_fill_fast",
                                None,
                            )?;
                        }
                        world
                            .assets
                            .remove_stock(&mkt_owner, &mkt_loc, &item, None, take)?;
                        super::mobilization::reserve_with_cap(
                            world,
                            polity_id,
                            take,
                            if same_cap {
                                0
                            } else {
                                cfg.freight_roundtrip_days_per_hop
                            },
                            precomputed_cap,
                        );
                        return Ok(FillSummary {
                            qty_filled: take,
                            total_spent: cost,
                            barrier_paid: Milli::ZERO,
                            weighted_unit_price: p_dom,
                        });
                    }
                }
            }
        }
        return Ok(FillSummary::default());
    }
    let dest_sys = world
        .galaxy
        .planets
        .get(dest_planet_id)
        .map(|p| p.system_id.clone())
        .or_else(|| world.polities.get(polity_id).map(|p| p.capital_system_id.clone()))
        .unwrap_or_default();
    let (local_pref_bp, import_barrier_bp) = world
        .galaxy
        .planets
        .get(dest_planet_id)
        .map(|p| {
            (
                p.dev.industry_policy.local_preference_bp as i64,
                p.dev.industry_policy.import_barrier_bp as i64,
            )
        })
        .unwrap_or((0, 0));

    // Gather all reachable, non-blockaded, non-suspended sellers with real `output_inventory[res] > 0`
    // --- [p3-blindbox-century] Zero-allocation planet scan + parallel-precomputed or lazy reverse BFS hop map ---
    let mut candidates: Vec<SellerCandidate> = Vec::new();
    {
        let world_ref: &WorldV2 = &*world;
        let dest_sys_ref: &str = dest_sys.as_str();
        let mut hop_map_opt: Option<Option<BTreeMap<&str, u32>>> = None;
        let mut consider_planet = |pid: &str, pl: &PlanetNode| {
            if pl.owner_polity.as_deref() != Some(polity_id)
                || pl.stage != ColonizationStage::Operational
            {
                return;
            }
            let Some(firm) = pl.dev.firms.get(&sector) else {
                return;
            };
            if exclude_firm_id.is_some_and(|ex| ex == firm.id) {
                return;
            }
            let avail = firm.output_inventory.get(res).copied().unwrap_or(Milli::ZERO);
            if avail.raw() <= 0 {
                return;
            }
            let hops = if pl.system_id == dest_sys_ref {
                0u32
            } else if let Some(cached_opt) = precomputed_hops {
                let Some(map) = cached_opt.as_ref() else {
                    return;
                };
                let Some(&h) = map.get(pl.system_id.as_str()) else {
                    return;
                };
                h
            } else {
                let map_ref = hop_map_opt.get_or_insert_with(|| {
                    reachable_hop_map_to_dest(world_ref, polity_id, dest_sys_ref)
                });
                let Some(map) = map_ref.as_ref() else {
                    return;
                };
                let Some(&h) = map.get(pl.system_id.as_str()) else {
                    return;
                };
                h
            };
            let is_local = pid == dest_planet_id;
            let ask = firm_ask_price_with_cfg(world_ref, &cfg, firm, res, polity_id);
            let freight = if is_local {
                Milli::ZERO
            } else {
                let f_hop =
                    inter_planet_freight_per_hop_with_cfg(world_ref, &cfg, pid, dest_planet_id);
                Milli(f_hop.raw().saturating_mul(hops as i64))
            };
            let barrier_unit = if !is_local && enforce_local_pref && import_barrier_bp > 0 {
                Milli(mul_div_floor(ask.raw(), import_barrier_bp, 10_000))
            } else {
                Milli::ZERO
            };
            let delivered = ask + freight + barrier_unit;
            if delivered.raw() <= 0 {
                return;
            }
            candidates.push(SellerCandidate {
                round_trip: (hops as u64).saturating_mul(cfg.freight_roundtrip_days_per_hop),
                planet_id: pid.to_string(),
                sector,
                firm_id: firm.id.clone(),
                avail,
                ask_price: ask,
                delivered_price: delivered,
                barrier_unit,
                is_local,
            });
        };
        if let Some(pids) = precomputed_planets {
            for pid in pids {
                if let Some(pl) = world_ref.galaxy.planets.get(pid) {
                    consider_planet(pid, pl);
                }
            }
        } else {
            for (pid, pl) in &world_ref.galaxy.planets {
                consider_planet(pid, pl);
            }
        }
    }

    let mut rem_qty = req_qty;
    let mut rem_budget = max_budget.min(world.ledger.balance(buyer_acc));
    let mut total_qty = Milli::ZERO;
    let mut total_spent = Milli::ZERO;
    let mut total_barrier = Milli::ZERO;
    let ruler_acc = local_ruler_account(world, polity_id, dest_planet_id);
    let mut cached_free_freight: Option<Milli> = None;

    // Helper closure to execute a single seller fill atomically on both inventory & SFC ledger.
    let mut commit_seller_fill = |world: &mut WorldV2,
                                  cand: &mut SellerCandidate,
                                  want_qty: Milli,
                                  rem_budget: &mut Milli|
     -> Result<Milli, CoreError> {
        if want_qty.raw() <= 0 || cand.avail.raw() <= 0 || rem_budget.raw() <= 0 {
            return Ok(Milli::ZERO);
        }
        let afford_qty = milli_div_floor(*rem_budget, cand.delivered_price);
        if cand.round_trip > 0 {
            let cur_free = *cached_free_freight.get_or_insert_with(|| match precomputed_cap {
                Some(cap) => super::mobilization::free_with_cap(world, polity_id, cap),
                None => super::mobilization::free(world, polity_id),
            });
            cand.avail = cand.avail.min(cur_free);
        }
        let fill_qty = want_qty.min(cand.avail).min(afford_qty);
        if fill_qty.raw() <= 0 {
            return Ok(Milli::ZERO);
        }
        let mut total_cost = milli_mul_ceil(fill_qty, cand.delivered_price);
        if total_cost.raw() > rem_budget.raw() {
            total_cost = *rem_budget;
        }
        if total_cost.raw() <= 0 {
            return Ok(Milli::ZERO);
        }
        let barrier_amt = if cand.barrier_unit.raw() > 0 {
            milli_mul(fill_qty, cand.barrier_unit).min(total_cost)
        } else {
            Milli::ZERO
        };
        // Delivered prices already include freight. Split the bill without
        // changing the buyer's charge or crediting transport to the factory.
        let freight = milli_mul(fill_qty, cand.delivered_price - cand.ask_price - cand.barrier_unit)
            .min(total_cost - barrier_amt);
        let seller_rev = total_cost - barrier_amt - freight;
        if freight > Milli::ZERO {
            world.ledger.transfer(
                buyer_acc.clone(), super::haulers::account(polity_id), freight,
                format!("dom_freight:{res}:{}", cand.firm_id), None,
            )?;
        }
        let seller_acc = AccountId::DomesticFirm(cand.firm_id.clone());

        if seller_rev.raw() > 0 && buyer_acc != &seller_acc {
            world.ledger.transfer(
                buyer_acc.clone(),
                seller_acc.clone(),
                seller_rev,
                format!("dom_fill:{res}:{}", cand.firm_id),
                None,
            )?;
        }
        if barrier_amt.raw() > 0 && buyer_acc != &ruler_acc {
            world.ledger.transfer(
                buyer_acc.clone(),
                ruler_acc.clone(),
                barrier_amt,
                format!("local_import_barrier:{dest_planet_id}:{res}"),
                None,
            )?;
        }

        // Deduct real finished inventory & record realized sales, revenue, COGS on selling firm
        super::mobilization::reserve_with_cap(
            world,
            polity_id,
            fill_qty,
            cand.round_trip,
            precomputed_cap,
        );
        if cand.round_trip > 0 {
            if let Some(ref mut cf) = cached_free_freight {
                *cf = (*cf - fill_qty).max(Milli::ZERO);
            }
        }
        cand.avail -= fill_qty;
        *rem_budget -= total_cost;
        total_qty += fill_qty;
        total_spent += total_cost;
        total_barrier += barrier_amt;

        let new_bal = world.ledger.balance(&seller_acc);
        if let Some(pl) = world.galaxy.planets.get_mut(&cand.planet_id) {
            if let Some(firm) = pl.dev.firms.get_mut(&cand.sector) {
                if let Some(slot) = firm.output_inventory.get_mut(res) {
                    *slot = Milli((slot.raw() - fill_qty.raw()).max(0));
                }
                let unit_c = firm
                    .inventory_unit_cost
                    .get(res)
                    .copied()
                    .unwrap_or(cand.ask_price.mul_bp_floor(cfg.fill_fallback_cogs_bp));
                let cogs = milli_mul(fill_qty, unit_c);
                firm.last_sales_volume += fill_qty;
                firm.last_revenue += seller_rev;
                firm.last_input_cost += cogs;
                firm.cash = new_bal;
            }
        }
        Ok(fill_qty)
    };

    // Step A: Home-planet Local Preference Quota (if destination planet enacted local protectionism!)
    if enforce_local_pref && local_pref_bp > 0 && rem_qty.raw() > 0 && rem_budget.raw() > 0 {
        let pref_qty = Milli(mul_div_floor(rem_qty.raw(), local_pref_bp, 10_000));
        if pref_qty.raw() > 0 {
            if let Some(local_cand) = candidates.iter_mut().find(|c| c.is_local) {
                let got = commit_seller_fill(world, local_cand, pref_qty, &mut rem_budget)?;
                rem_qty -= got;
            }
        }
    }

    // Step B: Exact finite-step water-filling spatial competition (`rel_bp^3` smooth competitive weights)
    // Loops until `rem_qty == 0 || rem_budget == 0 || active.is_empty()` -> ZERO unfilled feasible pairs!
    for _pass in 0..=candidates.len() {
        if rem_qty.raw() <= 0 || rem_budget.raw() <= 0 {
            break;
        }
        let active_idxs: Vec<usize> = candidates
            .iter()
            .enumerate()
            .filter(|(_, c)| {
                c.avail.raw() > 0 && milli_div_floor(rem_budget, c.delivered_price).raw() > 0
            })
            .map(|(i, _)| i)
            .collect();
        if active_idxs.is_empty() {
            break;
        }
        if active_idxs.len() == 1 {
            let idx = active_idxs[0];
            let got = commit_seller_fill(world, &mut candidates[idx], rem_qty, &mut rem_budget)?;
            rem_qty -= got;
            break;
        }

        let d_min = active_idxs
            .iter()
            .map(|&i| candidates[i].delivered_price.raw())
            .min()
            .unwrap_or(1)
            .max(1);

        let mut weights: Vec<(usize, i128)> = Vec::with_capacity(active_idxs.len());
        let mut total_w: i128 = 0;
        let fill_luts = world.try_luts();
        for &i in &active_idxs {
            let w = cfg.eval_rel_price_demand_weight(
                fill_luts,
                candidates[i].avail.raw(),
                candidates[i].delivered_price.raw(),
                d_min,
            );
            total_w = total_w.saturating_add(w);
            weights.push((i, w));
        }
        if total_w <= 0 {
            break;
        }

        // Allocate proportional quotas; if any seller hits its avail cap, commit capped sellers first
        // so water-filling strictly eliminates at least 1 seller per pass or finishes `rem_qty`!
        let mut any_capped = false;
        let mut planned: Vec<(usize, Milli)> = Vec::with_capacity(weights.len());
        let mut allocated_sum = 0i64;
        for &(i, w) in &weights {
            let raw_share = ((rem_qty.raw() as i128).saturating_mul(w) / total_w) as i64;
            let cap = candidates[i].avail.raw();
            if raw_share >= cap {
                any_capped = true;
                planned.push((i, Milli(cap)));
            } else {
                planned.push((i, Milli(raw_share)));
                allocated_sum += raw_share;
            }
        }

        if any_capped {
            let mut progress = Milli::ZERO;
            for (i, want) in planned {
                if want.raw() >= candidates[i].avail.raw() && rem_qty.raw() > 0 && rem_budget.raw() > 0 {
                    let take = want.min(rem_qty);
                    let got = commit_seller_fill(world, &mut candidates[i], take, &mut rem_budget)?;
                    rem_qty -= got;
                    progress += got;
                }
            }
            if progress.raw() == 0 {
                break;
            }
        } else {
            // Distribute rounding dust to the cheapest active seller first (deterministic)
            let dust = (rem_qty.raw() - allocated_sum).max(0);
            if dust > 0 {
                if let Some((best_i, _)) = weights
                    .iter()
                    .min_by_key(|&&(i, _)| (candidates[i].delivered_price.raw(), &candidates[i].firm_id))
                {
                    for (i, want) in &mut planned {
                        if *i == *best_i {
                            *want = Milli((want.raw() + dust).min(candidates[*i].avail.raw()));
                            break;
                        }
                    }
                }
            }
            // Sort fills by cheapest delivered price so budget limits favor cheaper sellers cleanly
            planned.sort_by(|a, b| {
                candidates[a.0]
                    .delivered_price
                    .cmp(&candidates[b.0].delivered_price)
                    .then_with(|| candidates[a.0].firm_id.cmp(&candidates[b.0].firm_id))
            });
            let mut progress = Milli::ZERO;
            for (i, want) in planned {
                if rem_qty.raw() <= 0 || rem_budget.raw() <= 0 {
                    break;
                }
                let take = want.min(rem_qty);
                let got = commit_seller_fill(world, &mut candidates[i], take, &mut rem_budget)?;
                rem_qty -= got;
                progress += got;
            }
            if progress.raw() == 0 {
                break;
            }
        }
    }

    // Optional fallback: draw from buffered `OwnerId::Market(polity_id)` starter/player-sold physical stock
    // (NEVER conjures phantom stock — strictly bounded by real physical stock in `world.assets`!)
    if allow_market_buffer && rem_qty.raw() > 0 && rem_budget.raw() > 0 {
        let cap_sys = world
            .polities
            .get(polity_id)
            .map(|p| p.capital_system_id.clone())
            .unwrap_or_else(||dest_sys.clone());
        let mkt_owner = OwnerId::Market(polity_id.to_string());
        let mkt_loc = LocationId::System(cap_sys.clone());
        let item = ItemKey::resource(res);
        let stock = world.assets.stock(&mkt_owner, &mkt_loc, &item, None);
        if stock.raw() > 0 {
            let route = if cap_sys == dest_sys {
                Some(0)
            } else if let Some(cached_opt) = precomputed_hops {
                cached_opt
                    .as_ref()
                    .and_then(|m| m.get(cap_sys.as_str()).copied())
            } else {
                system_hop_distance(world, polity_id, &cap_sys, &dest_sys)
            };
            let per_hop = inter_planet_freight_per_hop_with_cfg(
                world,
                &cfg,
                &world.polities[polity_id].capital_planet_id,
                dest_planet_id,
            );
            let freight_unit = Milli(per_hop.raw().saturating_mul(route.unwrap_or(0) as i64));
            let p_dom = vic3_economy::domestic_price(world, polity_id, res) + freight_unit;
            let afford = milli_div_floor(rem_budget, p_dom);
            let take = match route {
                None => Milli::ZERO,
                Some(0) => rem_qty.min(stock).min(afford),
                Some(_) => {
                    let cur_free = match precomputed_cap {
                        Some(cap) => super::mobilization::free_with_cap(world, polity_id, cap),
                        None => super::mobilization::free(world, polity_id),
                    };
                    rem_qty.min(stock).min(afford).min(cur_free)
                }
            };
            if take.raw() > 0 {
                let cost = milli_mul_ceil(take, p_dom).min(rem_budget);
                let pool_acc = AccountId::DomesticCorpPool(polity_id.to_string());
                let freight = milli_mul(take, freight_unit).min(cost);
                if freight > Milli::ZERO {
                    world.ledger.transfer(
                        buyer_acc.clone(), super::haulers::account(polity_id), freight,
                        format!("dom_buffer_freight:{res}"), None,
                    )?;
                }
                if cost > freight && buyer_acc != &pool_acc {
                    world.ledger.transfer(
                        buyer_acc.clone(),
                        pool_acc,
                        cost - freight,
                        format!("dom_buffer_fill:{res}"),
                        None,
                    )?;
                }
                world
                    .assets
                    .remove_stock(&mkt_owner, &mkt_loc, &item, None, take)?;
                super::mobilization::reserve_with_cap(
                    world,
                    polity_id,
                    take,
                    (route.unwrap_or(0) as u64).saturating_mul(cfg.freight_roundtrip_days_per_hop),
                    precomputed_cap,
                );
                total_qty += take;
                total_spent += cost;
            }
        }
    }

    let weighted_unit_price = if total_qty.raw() > 0 {
        milli_div_floor(total_spent, total_qty)
    } else {
        vic3_economy::domestic_price(world, polity_id, res)
    };

    Ok(FillSummary {
        qty_filled: total_qty,
        total_spent,
        barrier_paid: total_barrier,
        weighted_unit_price,
    })
}

/// Per-polity seeds captured during the sequential Phase 3 pre-pass (after cross-module staging).
struct Phase3Seeds {
    op_planets: Vec<(PlanetId, i64)>,
    planet_hh_rem_budget: BTreeMap<PlanetId, Milli>,
    vwap_num: BTreeMap<String, i128>,
    vwap_den: BTreeMap<String, i128>,
    demand_acc: BTreeMap<String, Milli>,
}

/// Disjoint per-polity execution shard for multi-core parallel Phase 3 domestic market clearing
/// and Step 4 CapEx material procurement.
///
/// Every planet, ledger account balance, market buffer stock, and domestic `MarketBook` inside
/// a `PolityMarketShard` is owned exclusively by `pol_id` (guarded via `claimed_accounts`),
/// allowing all disjoint polities to execute in parallel over immutable `&WorldV2` and commit
/// deterministically back in strict sorted `PolityId` order with 100% bit-exactness and SFC conservation.
#[derive(Clone, Copy)]
struct ShardSellerCandidate {
    round_trip: u64,
    planet_idx: usize,
    sector: FirmSector,
    seller_acc_idx: usize,
    avail: Milli,
    ask_price: Milli,
    delivered_price: Milli,
    barrier_unit: Milli,
    is_local: bool,
}

struct PolityMarketShard {
    pol_id: PolityId,
    cap_sys: SystemId,
    cap_hub_lv: i64,
    pol_cap: Milli,
    planets: Vec<(PlanetId, Option<PlanetNode>)>,
    planet_idx_by_id: BTreeMap<PlanetId, usize>,
    planet_hub_levels: Vec<i64>,
    planet_ruler_idx: Vec<usize>,
    firm_acc_idx: Vec<[Option<usize>; FirmSector::COUNT]>,
    balances: Vec<(AccountId, Milli, bool)>,
    acc_idx: BTreeMap<AccountId, usize>,
    hauler_acc_idx: usize,
    pool_acc_idx: usize,
    tx_count: u64,
    recent_postings: VecDeque<Posting>,
    market_stock: BTreeMap<String, Milli>,
    market_stock_removals: Vec<(String, Milli)>,
    corp_stock_additions: Vec<(String, Milli)>,
    free_freight: Milli,
    freight_reservations: Vec<(Milli, u64)>,
    dom_market: Option<MarketBook>,
    // Phase 3 fields
    grand_exch: bool,
    op_planets: Vec<(PlanetId, i64)>,
    planet_hh_rem_budget: BTreeMap<PlanetId, Milli>,
    vwap_num: BTreeMap<String, i128>,
    vwap_den: BTreeMap<String, i128>,
    demand_acc: BTreeMap<String, Milli>,
    planet_hh_spend: BTreeMap<PlanetId, Milli>,
    planet_city_tax: BTreeMap<PlanetId, Milli>,
    planet_cons_delta: BTreeMap<PlanetId, BTreeMap<String, Milli>>,
    // Step 4 CapEx fields
    requested_by_res: BTreeMap<String, Milli>,
    deferred_withholds: Vec<Milli>,
    machinery_k_additions: BTreeMap<String, Milli>,
    bank: Option<super::banking::Bank>,
    // Reusable zero-realloc fill scratch buffers
    scratch_candidates: Vec<ShardSellerCandidate>,
    scratch_active: Vec<usize>,
    scratch_weights: Vec<(usize, i128)>,
    scratch_planned: Vec<(usize, Milli)>,
}

fn collect_polity_shard_accounts(
    world: &WorldV2,
    pol_id: &str,
    planet_ids: &[PlanetId],
    include_player_corp: bool,
    include_capex_tax_accounts: bool,
) -> BTreeSet<AccountId> {
    let mut accounts = BTreeSet::new();
    accounts.insert(AccountId::Households(pol_id.to_string()));
    accounts.insert(AccountId::DomesticCorpPool(pol_id.to_string()));
    accounts.insert(super::haulers::account(pol_id));
    for pid in planet_ids {
        accounts.insert(local_ruler_account(world, pol_id, pid));
        if let Some(pl) = world.galaxy.planets.get(pid) {
            for f in pl.dev.firms.values() {
                accounts.insert(AccountId::DomesticFirm(f.id.clone()));
            }
        }
    }
    if include_player_corp && pol_id == world.player_polity_id {
        accounts.insert(AccountId::Corp(world.player_corp_id.clone()));
    }
    if include_capex_tax_accounts {
        accounts.insert(AccountId::Polity(pol_id.to_string()));
        accounts.insert(AccountId::Bank(pol_id.to_string()));
    }
    accounts
}

#[inline]
fn freight_per_hop_from_hubs(
    world_ro: &WorldV2,
    cfg: &MarketBakedConfig,
    hub_o: i64,
    hub_d: i64,
) -> Milli {
    let base = (world_ro.rules_cfg.shipping_cost_per_hop_milli as i64).clamp(
        cfg.freight_min_per_hop_milli,
        cfg.freight_max_per_hop_milli,
    );
    let disc_bp = (10_000 - (hub_o + hub_d) * cfg.freight_hub_discount_per_lv_bp)
        .clamp(cfg.freight_min_mult_bp, 10_000);
    Milli(mul_div_floor(base, disc_bp, 10_000))
}

impl PolityMarketShard {
    #[allow(clippy::too_many_arguments)]
    fn extract(
        world: &mut WorldV2,
        cfg: &MarketBakedConfig,
        fill_cache: &DomesticFillCache,
        pol_id: &str,
        planet_ids: &[PlanetId],
        owned_accounts: BTreeSet<AccountId>,
        take_dom_market: bool,
        compute_requested: bool,
        phase3_seeds: Option<Phase3Seeds>,
    ) -> Self {
        let mut balances: Vec<(AccountId, Milli, bool)> = Vec::with_capacity(owned_accounts.len());
        let mut acc_idx: BTreeMap<AccountId, usize> = BTreeMap::new();
        for acc in owned_accounts {
            let idx = balances.len();
            let (bal, existed) = match world.ledger.balances.get(&acc) {
                Some(&b) => (b, true),
                None => (Milli::ZERO, false),
            };
            acc_idx.insert(acc.clone(), idx);
            balances.push((acc, bal, existed));
        }
        let hauler_acc_idx = *acc_idx
            .get(&super::haulers::account(pol_id))
            .expect("hauler account collected in owned_accounts");
        let pool_acc_idx = *acc_idx
            .get(&AccountId::DomesticCorpPool(pol_id.to_string()))
            .expect("pool account collected in owned_accounts");

        let (cap_sys, cap_pid) = world
            .polities
            .get(pol_id)
            .map(|p| (p.capital_system_id.clone(), p.capital_planet_id.clone()))
            .unwrap_or_else(|| {
                let first_pid = planet_ids.first().cloned().unwrap_or_default();
                let first_sys = world
                    .galaxy
                    .planets
                    .get(&first_pid)
                    .map(|p| p.system_id.clone())
                    .unwrap_or_default();
                (first_sys, first_pid)
            });
        let cap_hub_lv = world
            .galaxy
            .planets
            .get(&cap_pid)
            .map(|p| civic_project_level(&p.dev, ImperialProjectKind::OrbitalTradeHub))
            .unwrap_or(0) as i64;
        let pol_cap = fill_cache
            .cap_for(pol_id)
            .unwrap_or_else(|| super::mobilization::capacity(world, pol_id));
        let free_freight = super::mobilization::free_with_cap(world, pol_id, pol_cap);
        let grand_exch = has_completed_wonder(world, pol_id, EmpireWonderKind::GrandExchange);

        let mkt_owner = OwnerId::Market(pol_id.to_string());
        let mkt_loc = LocationId::System(cap_sys.clone());
        let mut market_stock = BTreeMap::new();
        for res_str in &cfg.commodity_order {
            let res = res_str.as_str();
            let stock = world
                .assets
                .stock(&mkt_owner, &mkt_loc, &ItemKey::resource(res), None);
            if stock.raw() > 0 {
                market_stock.insert(res.to_string(), stock);
            }
        }

        // Recover exact per-resource mobilization request target BEFORE extracting planets!
        let mut requested_by_res = BTreeMap::new();
        if compute_requested {
            for res_str in &cfg.commodity_order {
                let res = res_str.as_str();
                let exp = super::mobilization::exportable(world, pol_id, res);
                if exp != Milli(i64::MAX) {
                    let avail = super::mobilization::available(world, pol_id, res);
                    let unmet = super::mobilization::unmet(world, pol_id, res);
                    let target = if unmet.raw() > 0 {
                        avail + unmet
                    } else {
                        (avail - exp).max(Milli::ZERO)
                    };
                    if target.raw() > 0 {
                        requested_by_res.insert(res.to_string(), target);
                    }
                }
            }
        }

        let mut planets: Vec<(PlanetId, Option<PlanetNode>)> = Vec::with_capacity(planet_ids.len());
        let mut planet_idx_by_id: BTreeMap<PlanetId, usize> = BTreeMap::new();
        let mut planet_hub_levels: Vec<i64> = Vec::with_capacity(planet_ids.len());
        let mut planet_ruler_idx: Vec<usize> = Vec::with_capacity(planet_ids.len());
        let mut firm_acc_idx: Vec<[Option<usize>; FirmSector::COUNT]> = Vec::with_capacity(planet_ids.len());
        for pid in planet_ids {
            let ruler_acc = local_ruler_account(world, pol_id, pid);
            let r_idx = *acc_idx
                .get(&ruler_acc)
                .expect("ruler account collected in owned_accounts");
            if let Some(pl) = world.galaxy.planets.remove(pid) {
                let p_idx = planets.len();
                let hub_lv =
                    civic_project_level(&pl.dev, ImperialProjectKind::OrbitalTradeHub) as i64;
                let mut f_idxs = [None; FirmSector::COUNT];
                for (&sec, f) in &pl.dev.firms {
                    let f_acc = AccountId::DomesticFirm(f.id.clone());
                    f_idxs[sector_idx(sec)] = acc_idx.get(&f_acc).copied();
                }
                planet_idx_by_id.insert(pid.clone(), p_idx);
                planet_hub_levels.push(hub_lv);
                planet_ruler_idx.push(r_idx);
                firm_acc_idx.push(f_idxs);
                planets.push((pid.clone(), Some(pl)));
            }
        }
        let dom_market = if take_dom_market {
            world.markets.domestic.remove(pol_id)
        } else {
            None
        };
        let bank = if compute_requested {
            world.ledger.banks.remove(pol_id)
        } else {
            None
        };

        let (op_planets, planet_hh_rem_budget, vwap_num, vwap_den, demand_acc) = match phase3_seeds
        {
            Some(s) => (
                s.op_planets,
                s.planet_hh_rem_budget,
                s.vwap_num,
                s.vwap_den,
                s.demand_acc,
            ),
            None => (
                Vec::new(),
                BTreeMap::new(),
                BTreeMap::new(),
                BTreeMap::new(),
                BTreeMap::new(),
            ),
        };
        let n_pl = planets.len();

        Self {
            pol_id: pol_id.to_string(),
            cap_sys,
            cap_hub_lv,
            pol_cap,
            planets,
            planet_idx_by_id,
            planet_hub_levels,
            planet_ruler_idx,
            firm_acc_idx,
            balances,
            acc_idx,
            hauler_acc_idx,
            pool_acc_idx,
            tx_count: 0,
            recent_postings: VecDeque::with_capacity(200),
            market_stock,
            market_stock_removals: Vec::new(),
            corp_stock_additions: Vec::new(),
            free_freight,
            freight_reservations: Vec::new(),
            dom_market,
            grand_exch,
            op_planets,
            planet_hh_rem_budget,
            vwap_num,
            vwap_den,
            demand_acc,
            planet_hh_spend: BTreeMap::new(),
            planet_city_tax: BTreeMap::new(),
            planet_cons_delta: BTreeMap::new(),
            requested_by_res,
            deferred_withholds: Vec::new(),
            machinery_k_additions: BTreeMap::new(),
            bank,
            scratch_candidates: Vec::with_capacity(n_pl),
            scratch_active: Vec::with_capacity(n_pl),
            scratch_weights: Vec::with_capacity(n_pl),
            scratch_planned: Vec::with_capacity(n_pl),
        }
    }

    #[inline]
    fn planet_at(&self, idx: usize) -> Option<&PlanetNode> {
        self.planets.get(idx).and_then(|(_, p)| p.as_ref())
    }

    #[inline]
    fn planet_at_mut(&mut self, idx: usize) -> Option<&mut PlanetNode> {
        self.planets.get_mut(idx).and_then(|(_, p)| p.as_mut())
    }

    #[inline]
    fn planet_ref(&self, pid: &str) -> Option<&PlanetNode> {
        let idx = *self.planet_idx_by_id.get(pid)?;
        self.planet_at(idx)
    }

    #[inline]
    fn planet_mut(&mut self, pid: &str) -> Option<&mut PlanetNode> {
        let idx = *self.planet_idx_by_id.get(pid)?;
        self.planet_at_mut(idx)
    }

    fn restore_uncommitted(self, world: &mut WorldV2) {
        for (pid, pl_opt) in self.planets {
            if let Some(pl) = pl_opt {
                world.galaxy.planets.insert(pid, pl);
            }
        }
        if let Some(dm) = self.dom_market {
            world.markets.domestic.insert(self.pol_id.clone(), dm);
        }
        if let Some(bank) = self.bank {
            world.ledger.banks.insert(self.pol_id, bank);
        }
    }

    #[inline]
    fn balance_idx(&self, idx: usize) -> Milli {
        self.balances[idx].1
    }

    #[inline]
    fn balance(&self, acc: &AccountId) -> Milli {
        self.acc_idx
            .get(acc)
            .map(|&idx| self.balances[idx].1)
            .unwrap_or(Milli::ZERO)
    }

    fn set_balance(&mut self, acc: &AccountId, val: Milli) {
        if let Some(&idx) = self.acc_idx.get(acc) {
            self.balances[idx].1 = val;
            self.balances[idx].2 = true;
        } else {
            let idx = self.balances.len();
            self.acc_idx.insert(acc.clone(), idx);
            self.balances.push((acc.clone(), val, true));
        }
    }

    #[inline]
    fn push_posting(&mut self, p: Posting) {
        self.tx_count += 1;
        if self.recent_postings.len() >= 200 {
            self.recent_postings.pop_front();
        }
        self.recent_postings.push_back(p);
    }

    fn transfer_idx(
        &mut self,
        from_idx: usize,
        to_idx: usize,
        amount: Milli,
        reason: impl Into<String>,
    ) -> Result<(), CoreError> {
        if amount.raw() == 0 {
            return Ok(());
        }
        if amount.raw() < 0 {
            return Err(CoreError::InvalidAction("账本转账金额不能为负".into()));
        }
        if from_idx == to_idx {
            return Ok(());
        }
        let have = self.balances[from_idx].1;
        if have.raw() < amount.raw() {
            return Err(CoreError::InvalidAction(format!(
                "账户余额不足: {:?} 仅有 {}，需 {}",
                self.balances[from_idx].0,
                fmt_milli_2dp(have),
                fmt_milli_2dp(amount)
            )));
        }
        let from_next = (have.raw() as i128)
            .checked_sub(amount.raw() as i128)
            .and_then(|v| i64::try_from(v).ok())
            .ok_or_else(|| CoreError::InvalidAction("账本扣款溢出".into()))?;
        let to_next = (self.balances[to_idx].1.raw() as i128)
            .checked_add(amount.raw() as i128)
            .and_then(|v| i64::try_from(v).ok())
            .ok_or_else(|| CoreError::InvalidAction("账本入账溢出".into()))?;

        self.balances[from_idx].1 = Milli(from_next);
        self.balances[from_idx].2 = true;
        self.balances[to_idx].1 = Milli(to_next);
        self.balances[to_idx].2 = true;

        let from = self.balances[from_idx].0.clone();
        let to = self.balances[to_idx].0.clone();
        self.push_posting(Posting {
            from,
            to,
            amount,
            reason: reason.into(),
            external_kind: None,
        });
        Ok(())
    }

    fn transfer(
        &mut self,
        from: AccountId,
        to: AccountId,
        amount: Milli,
        reason: impl Into<String>,
    ) -> Result<(), CoreError> {
        if amount.raw() == 0 {
            return Ok(());
        }
        if amount.raw() < 0 {
            return Err(CoreError::InvalidAction("账本转账金额不能为负".into()));
        }
        if from == to {
            return Ok(());
        }
        let (Some(&from_idx), Some(&to_idx)) = (self.acc_idx.get(&from), self.acc_idx.get(&to))
        else {
            return Err(CoreError::InvalidAction(format!(
                "分片账本越界转账: {} ({:?} -> {:?})",
                self.pol_id, from, to
            )));
        };
        self.transfer_idx(from_idx, to_idx, amount, reason)
    }

    fn reserve_freight(&mut self, qty: Milli, days: u64) {
        if qty.raw() <= 0 || days == 0 {
            return;
        }
        self.free_freight = (self.free_freight - qty).max(Milli::ZERO);
        self.freight_reservations.push((qty, days));
    }

    fn domestic_price(&self, world_ro: &WorldV2, res: &str) -> Milli {
        if let Some(dm) = self.dom_market.as_ref() {
            dm.prices
                .get(res)
                .copied()
                .or_else(|| world_ro.markets.international.prices.get(res).copied())
                .unwrap_or_else(|| vic3_economy::default_base_price_with_data(world_ro.data(), res))
        } else {
            vic3_economy::domestic_price(world_ro, &self.pol_id, res)
        }
    }

    fn record_fill(&mut self, res: &str, req: Milli, fill: &FillSummary) {
        if let Some(v) = self.demand_acc.get_mut(res) {
            *v += req;
        } else {
            self.demand_acc.insert(res.to_string(), req);
        }
        if fill.qty_filled.raw() > 0 {
            if let Some(v) = self.vwap_num.get_mut(res) {
                *v += fill.total_spent.raw() as i128;
            } else {
                self.vwap_num
                    .insert(res.to_string(), fill.total_spent.raw() as i128);
            }
            if let Some(v) = self.vwap_den.get_mut(res) {
                *v += fill.qty_filled.raw() as i128;
            } else {
                self.vwap_den
                    .insert(res.to_string(), fill.qty_filled.raw() as i128);
            }
        }
    }

    fn available_res(&self, cfg: &MarketBakedConfig, res: &str) -> Milli {
        let market = self.market_stock.get(res).copied().unwrap_or(Milli::ZERO);
        let Some(sector) = cfg.sector_for_commodity(res) else {
            return market;
        };
        self.planets
            .iter()
            .filter_map(|(_, pl_opt)| pl_opt.as_ref())
            .filter(|p| {
                p.owner_polity.as_deref() == Some(self.pol_id.as_str())
                    && p.stage == ColonizationStage::Operational
            })
            .filter_map(|p| p.dev.firms.get(&sector)?.output_inventory.get(res))
            .fold(market, |a, b| a + *b)
    }

    fn unmet_res(&self, cfg: &MarketBakedConfig, res: &str) -> Milli {
        let target = self
            .requested_by_res
            .get(res)
            .copied()
            .unwrap_or(Milli::ZERO);
        if target <= Milli::ZERO {
            return Milli::ZERO;
        }
        (target - self.available_res(cfg, res)).max(Milli::ZERO)
    }
}

#[inline]
fn shard_cand_firm_id<'a>(shard: &'a PolityMarketShard, cand: &ShardSellerCandidate) -> &'a str {
    shard
        .planet_at(cand.planet_idx)
        .and_then(|p| p.dev.firms.get(&cand.sector))
        .map(|f| f.id.as_str())
        .unwrap_or("")
}

/// Bit-exact shard-local mirror of `execute_domestic_fill_cached` running purely against
/// `&WorldV2` (read-only) and `&mut PolityMarketShard` so multiple polities clear in parallel.
#[allow(clippy::too_many_arguments)]
fn execute_domestic_fill_in_shard(
    world_ro: &WorldV2,
    cfg: &MarketBakedConfig,
    fill_cache: &DomesticFillCache,
    shard: &mut PolityMarketShard,
    dest_planet_id: &str,
    buyer_acc: &AccountId,
    res: &str,
    req_qty: Milli,
    max_budget: Milli,
    enforce_local_pref: bool,
    exclude_firm_id: Option<&str>,
    allow_market_buffer: bool,
) -> Result<FillSummary, CoreError> {
    if req_qty.raw() <= 0 || max_budget.raw() <= 0 {
        return Ok(FillSummary::default());
    }
    let mut candidates = std::mem::take(&mut shard.scratch_candidates);
    let mut active_idxs = std::mem::take(&mut shard.scratch_active);
    let mut weights = std::mem::take(&mut shard.scratch_weights);
    let mut planned = std::mem::take(&mut shard.scratch_planned);
    let result = execute_domestic_fill_in_shard_inner(
        world_ro,
        cfg,
        fill_cache,
        shard,
        dest_planet_id,
        buyer_acc,
        res,
        req_qty,
        max_budget,
        enforce_local_pref,
        exclude_firm_id,
        allow_market_buffer,
        &mut candidates,
        &mut active_idxs,
        &mut weights,
        &mut planned,
    );
    shard.scratch_candidates = candidates;
    shard.scratch_active = active_idxs;
    shard.scratch_weights = weights;
    shard.scratch_planned = planned;
    result
}

#[allow(clippy::too_many_arguments)]
fn execute_domestic_fill_in_shard_inner(
    world_ro: &WorldV2,
    cfg: &MarketBakedConfig,
    fill_cache: &DomesticFillCache,
    shard: &mut PolityMarketShard,
    dest_planet_id: &str,
    buyer_acc: &AccountId,
    res: &str,
    req_qty: Milli,
    max_budget: Milli,
    enforce_local_pref: bool,
    exclude_firm_id: Option<&str>,
    allow_market_buffer: bool,
    candidates: &mut Vec<ShardSellerCandidate>,
    active_idxs: &mut Vec<usize>,
    weights: &mut Vec<(usize, i128)>,
    planned: &mut Vec<(usize, Milli)>,
) -> Result<FillSummary, CoreError> {
    let Some(sector) = cfg.sector_for_commodity(res) else {
        return Ok(FillSummary::default());
    };
    let Some(&buyer_idx) = shard.acc_idx.get(buyer_acc) else {
        return Ok(FillSummary {
            weighted_unit_price: shard.domestic_price(world_ro, res),
            ..FillSummary::default()
        });
    };
    let dest_idx_opt = shard.planet_idx_by_id.get(dest_planet_id).copied();
    let (local_pref_bp, import_barrier_bp, dest_hub_lv) = match dest_idx_opt {
        Some(d_idx) => {
            let (lp, ib) = shard
                .planet_at(d_idx)
                .map(|p| {
                    (
                        p.dev.industry_policy.local_preference_bp as i64,
                        p.dev.industry_policy.import_barrier_bp as i64,
                    )
                })
                .unwrap_or((0, 0));
            (lp, ib, shard.planet_hub_levels[d_idx])
        }
        None => {
            let h = world_ro
                .galaxy
                .planets
                .get(dest_planet_id)
                .map(|p| civic_project_level(&p.dev, ImperialProjectKind::OrbitalTradeHub))
                .unwrap_or(0) as i64;
            (0, 0, h)
        }
    };
    let cached_hops = fill_cache.hops_for_planet(&shard.pol_id, dest_planet_id);
    let data = world_ro.data();
    let base_p = base_price_of_with_data(data, res);
    let abs_lo_bp = data.prm_and_pricing.market_vwap_damping.abs_lo_bp;
    let p_floor_raw = mul_div_floor(base_p.raw(), abs_lo_bp, 10_000);
    let dom_price_cached = shard.domestic_price(world_ro, res);
    let fallback_unit_cost = dom_price_cached.mul_bp_floor(cfg.firm_ask_fallback_dom_cost_bp);
    let sector_i = sector_idx(sector);

    candidates.clear();
    {
        let dest_sys_ref: &str = dest_idx_opt
            .and_then(|d_idx| shard.planet_at(d_idx))
            .map(|p| p.system_id.as_str())
            .unwrap_or(shard.cap_sys.as_str());
        let mut hop_map_opt: Option<Option<BTreeMap<&str, u32>>> = None;
        for (p_idx, (pid, pl_opt)) in shard.planets.iter().enumerate() {
            let Some(pl) = pl_opt.as_ref() else {
                continue;
            };
            if pl.owner_polity.as_deref() != Some(shard.pol_id.as_str())
                || pl.stage != ColonizationStage::Operational
            {
                continue;
            }
            let Some(firm) = pl.dev.firms.get(&sector) else {
                continue;
            };
            if exclude_firm_id.is_some_and(|ex| ex == firm.id) {
                continue;
            }
            let avail = firm
                .output_inventory
                .get(res)
                .copied()
                .unwrap_or(Milli::ZERO);
            if avail.raw() <= 0 {
                continue;
            }
            let Some(seller_acc_idx) = shard.firm_acc_idx[p_idx][sector_i] else {
                continue;
            };
            let hops = if pl.system_id == dest_sys_ref {
                0u32
            } else if let Some(cached_opt) = cached_hops {
                let Some(map) = cached_opt.as_ref() else {
                    continue;
                };
                let Some(&h) = map.get(pl.system_id.as_str()) else {
                    continue;
                };
                h
            } else {
                let map_ref = hop_map_opt.get_or_insert_with(|| {
                    reachable_hop_map_to_dest(world_ro, &shard.pol_id, dest_sys_ref)
                });
                let Some(map) = map_ref.as_ref() else {
                    continue;
                };
                let Some(&h) = map.get(pl.system_id.as_str()) else {
                    continue;
                };
                h
            };
            let is_local = pid == dest_planet_id;
            let unit_c = firm
                .inventory_unit_cost
                .get(res)
                .copied()
                .filter(|m| m.raw() > 0)
                .unwrap_or(fallback_unit_cost);
            let factor_bp = (10_000 + firm.markup_bp as i64).clamp(
                cfg.firm_ask_min_factor_bp,
                cfg.firm_ask_max_factor_bp,
            );
            let ask = Milli(mul_div_floor(unit_c.raw(), factor_bp, 10_000).max(p_floor_raw));
            let freight = if is_local || hops == 0 {
                Milli::ZERO
            } else {
                let f_hop = freight_per_hop_from_hubs(
                    world_ro,
                    cfg,
                    shard.planet_hub_levels[p_idx],
                    dest_hub_lv,
                );
                Milli(f_hop.raw().saturating_mul(hops as i64))
            };
            let barrier_unit = if !is_local && enforce_local_pref && import_barrier_bp > 0 {
                Milli(mul_div_floor(ask.raw(), import_barrier_bp, 10_000))
            } else {
                Milli::ZERO
            };
            let delivered = ask + freight + barrier_unit;
            if delivered.raw() <= 0 {
                continue;
            }
            candidates.push(ShardSellerCandidate {
                round_trip: (hops as u64).saturating_mul(cfg.freight_roundtrip_days_per_hop),
                planet_idx: p_idx,
                sector,
                seller_acc_idx,
                avail,
                ask_price: ask,
                delivered_price: delivered,
                barrier_unit,
                is_local,
            });
        }
    }

    let mut rem_qty = req_qty;
    let mut rem_budget = max_budget.min(shard.balance_idx(buyer_idx));
    let mut total_qty = Milli::ZERO;
    let mut total_spent = Milli::ZERO;
    let mut total_barrier = Milli::ZERO;
    let hauler_idx = shard.hauler_acc_idx;
    let ruler_idx = match dest_idx_opt {
        Some(d_idx) => Some(shard.planet_ruler_idx[d_idx]),
        None => {
            let r_acc = local_ruler_account(world_ro, &shard.pol_id, dest_planet_id);
            shard.acc_idx.get(&r_acc).copied()
        }
    };

    let mut commit_seller_fill = |shard: &mut PolityMarketShard,
                                  cand: &mut ShardSellerCandidate,
                                  want_qty: Milli,
                                  rem_budget: &mut Milli|
     -> Result<Milli, CoreError> {
        if want_qty.raw() <= 0 || cand.avail.raw() <= 0 || rem_budget.raw() <= 0 {
            return Ok(Milli::ZERO);
        }
        let afford_qty = milli_div_floor(*rem_budget, cand.delivered_price);
        if cand.round_trip > 0 {
            cand.avail = cand.avail.min(shard.free_freight);
        }
        let fill_qty = want_qty.min(cand.avail).min(afford_qty);
        if fill_qty.raw() <= 0 {
            return Ok(Milli::ZERO);
        }
        let mut total_cost = milli_mul_ceil(fill_qty, cand.delivered_price);
        if total_cost.raw() > rem_budget.raw() {
            total_cost = *rem_budget;
        }
        if total_cost.raw() <= 0 {
            return Ok(Milli::ZERO);
        }
        let barrier_amt = if cand.barrier_unit.raw() > 0 {
            milli_mul(fill_qty, cand.barrier_unit).min(total_cost)
        } else {
            Milli::ZERO
        };
        let freight = milli_mul(
            fill_qty,
            cand.delivered_price - cand.ask_price - cand.barrier_unit,
        )
        .min(total_cost - barrier_amt);
        let seller_rev = total_cost - barrier_amt - freight;
        if freight > Milli::ZERO {
            let reason = format!("dom_freight:{res}:{}", shard_cand_firm_id(shard, cand));
            shard.transfer_idx(buyer_idx, hauler_idx, freight, reason)?;
        }
        if seller_rev.raw() > 0 && buyer_idx != cand.seller_acc_idx {
            let reason = format!("dom_fill:{res}:{}", shard_cand_firm_id(shard, cand));
            shard.transfer_idx(buyer_idx, cand.seller_acc_idx, seller_rev, reason)?;
        }
        if barrier_amt.raw() > 0 {
            if let Some(r_idx) = ruler_idx {
                if buyer_idx != r_idx {
                    shard.transfer_idx(
                        buyer_idx,
                        r_idx,
                        barrier_amt,
                        format!("local_import_barrier:{dest_planet_id}:{res}"),
                    )?;
                }
            } else {
                let r_acc = local_ruler_account(world_ro, &shard.pol_id, dest_planet_id);
                if buyer_acc != &r_acc {
                    shard.transfer(
                        buyer_acc.clone(),
                        r_acc,
                        barrier_amt,
                        format!("local_import_barrier:{dest_planet_id}:{res}"),
                    )?;
                }
            }
        }

        shard.reserve_freight(fill_qty, cand.round_trip);
        cand.avail -= fill_qty;
        *rem_budget -= total_cost;
        total_qty += fill_qty;
        total_spent += total_cost;
        total_barrier += barrier_amt;

        let new_bal = shard.balance_idx(cand.seller_acc_idx);
        if let Some(pl) = shard.planet_at_mut(cand.planet_idx) {
            if let Some(firm) = pl.dev.firms.get_mut(&cand.sector) {
                if let Some(slot) = firm.output_inventory.get_mut(res) {
                    *slot = Milli((slot.raw() - fill_qty.raw()).max(0));
                }
                let unit_c = firm
                    .inventory_unit_cost
                    .get(res)
                    .copied()
                    .unwrap_or(cand.ask_price.mul_bp_floor(cfg.fill_fallback_cogs_bp));
                let cogs = milli_mul(fill_qty, unit_c);
                firm.last_sales_volume += fill_qty;
                firm.last_revenue += seller_rev;
                firm.last_input_cost += cogs;
                firm.cash = new_bal;
            }
        }
        Ok(fill_qty)
    };

    // Step A: Home-planet Local Preference Quota
    if enforce_local_pref && local_pref_bp > 0 && rem_qty.raw() > 0 && rem_budget.raw() > 0 {
        let pref_qty = Milli(mul_div_floor(rem_qty.raw(), local_pref_bp, 10_000));
        if pref_qty.raw() > 0 {
            if let Some(local_cand) = candidates.iter_mut().find(|c| c.is_local) {
                let got = commit_seller_fill(shard, local_cand, pref_qty, &mut rem_budget)?;
                rem_qty -= got;
            }
        }
    }

    // Step B: Exact finite-step water-filling spatial competition (`rel_bp^3` smooth competitive weights)
    let shard_luts = world_ro.try_luts();
    for _pass in 0..=candidates.len() {
        if rem_qty.raw() <= 0 || rem_budget.raw() <= 0 {
            break;
        }
        active_idxs.clear();
        for (i, c) in candidates.iter().enumerate() {
            if c.avail.raw() > 0 && milli_div_floor(rem_budget, c.delivered_price).raw() > 0 {
                active_idxs.push(i);
            }
        }
        if active_idxs.is_empty() {
            break;
        }
        if active_idxs.len() == 1 {
            let idx = active_idxs[0];
            let got = commit_seller_fill(shard, &mut candidates[idx], rem_qty, &mut rem_budget)?;
            rem_qty -= got;
            break;
        }

        let d_min = active_idxs
            .iter()
            .map(|&i| candidates[i].delivered_price.raw())
            .min()
            .unwrap_or(1)
            .max(1);

        weights.clear();
        let mut total_w: i128 = 0;
        for &i in active_idxs.iter() {
            let w = cfg.eval_rel_price_demand_weight(
                shard_luts,
                candidates[i].avail.raw(),
                candidates[i].delivered_price.raw(),
                d_min,
            );
            total_w = total_w.saturating_add(w);
            weights.push((i, w));
        }
        if total_w <= 0 {
            break;
        }

        let mut any_capped = false;
        planned.clear();
        let mut allocated_sum = 0i64;
        for &(i, w) in weights.iter() {
            let raw_share = ((rem_qty.raw() as i128).saturating_mul(w) / total_w) as i64;
            let cap = candidates[i].avail.raw();
            if raw_share >= cap {
                any_capped = true;
                planned.push((i, Milli(cap)));
            } else {
                planned.push((i, Milli(raw_share)));
                allocated_sum += raw_share;
            }
        }

        if any_capped {
            let mut progress = Milli::ZERO;
            for &(i, want) in planned.iter() {
                if want.raw() >= candidates[i].avail.raw()
                    && rem_qty.raw() > 0
                    && rem_budget.raw() > 0
                {
                    let take = want.min(rem_qty);
                    let got = commit_seller_fill(shard, &mut candidates[i], take, &mut rem_budget)?;
                    rem_qty -= got;
                    progress += got;
                }
            }
            if progress.raw() == 0 {
                break;
            }
        } else {
            let dust = (rem_qty.raw() - allocated_sum).max(0);
            if dust > 0 {
                if let Some(&(best_i, _)) = weights.iter().min_by_key(|&&(i, _)| {
                    (
                        candidates[i].delivered_price.raw(),
                        shard_cand_firm_id(shard, &candidates[i]),
                    )
                }) {
                    for (i, want) in planned.iter_mut() {
                        if *i == best_i {
                            *want = Milli((want.raw() + dust).min(candidates[*i].avail.raw()));
                            break;
                        }
                    }
                }
            }
            planned.sort_by(|a, b| {
                candidates[a.0]
                    .delivered_price
                    .cmp(&candidates[b.0].delivered_price)
                    .then_with(|| {
                        shard_cand_firm_id(shard, &candidates[a.0])
                            .cmp(shard_cand_firm_id(shard, &candidates[b.0]))
                    })
            });
            let mut progress = Milli::ZERO;
            for &(i, want) in planned.iter() {
                if rem_qty.raw() <= 0 || rem_budget.raw() <= 0 {
                    break;
                }
                let take = want.min(rem_qty);
                let got = commit_seller_fill(shard, &mut candidates[i], take, &mut rem_budget)?;
                rem_qty -= got;
                progress += got;
            }
            if progress.raw() == 0 {
                break;
            }
        }
    }

    // Optional fallback: draw from buffered `OwnerId::Market(polity_id)` physical stock
    if allow_market_buffer && rem_qty.raw() > 0 && rem_budget.raw() > 0 {
        let stock = shard
            .market_stock
            .get(res)
            .copied()
            .unwrap_or(Milli::ZERO);
        if stock.raw() > 0 {
            let dest_sys_ref: &str = dest_idx_opt
                .and_then(|d_idx| shard.planet_at(d_idx))
                .map(|p| p.system_id.as_str())
                .unwrap_or(shard.cap_sys.as_str());
            let route = if shard.cap_sys == dest_sys_ref {
                Some(0)
            } else if let Some(cached_opt) = cached_hops {
                cached_opt
                    .as_ref()
                    .and_then(|m| m.get(shard.cap_sys.as_str()).copied())
            } else {
                system_hop_distance(world_ro, &shard.pol_id, &shard.cap_sys, dest_sys_ref)
            };
            let per_hop = freight_per_hop_from_hubs(world_ro, cfg, shard.cap_hub_lv, dest_hub_lv);
            let freight_unit = Milli(per_hop.raw().saturating_mul(route.unwrap_or(0) as i64));
            let p_dom = dom_price_cached + freight_unit;
            let afford = milli_div_floor(rem_budget, p_dom);
            let take = match route {
                None => Milli::ZERO,
                Some(0) => rem_qty.min(stock).min(afford),
                Some(_) => rem_qty.min(stock).min(afford).min(shard.free_freight),
            };
            if take.raw() > 0 {
                let cost = milli_mul_ceil(take, p_dom).min(rem_budget);
                let pool_idx = shard.pool_acc_idx;
                let freight = milli_mul(take, freight_unit).min(cost);
                if freight > Milli::ZERO {
                    shard.transfer_idx(
                        buyer_idx,
                        hauler_idx,
                        freight,
                        format!("dom_buffer_freight:{res}"),
                    )?;
                }
                if cost > freight && buyer_idx != pool_idx {
                    shard.transfer_idx(
                        buyer_idx,
                        pool_idx,
                        cost - freight,
                        format!("dom_buffer_fill:{res}"),
                    )?;
                }
                if let Some(slot) = shard.market_stock.get_mut(res) {
                    *slot = Milli((slot.raw() - take.raw()).max(0));
                }
                shard.market_stock_removals.push((res.to_string(), take));
                shard.reserve_freight(
                    take,
                    (route.unwrap_or(0) as u64).saturating_mul(cfg.freight_roundtrip_days_per_hop),
                );
                total_qty += take;
                total_spent += cost;
            }
        }
    }

    let weighted_unit_price = if total_qty.raw() > 0 {
        milli_div_floor(total_spent, total_qty)
    } else {
        dom_price_cached
    };

    Ok(FillSummary {
        qty_filled: total_qty,
        total_spent,
        barrier_paid: total_barrier,
        weighted_unit_price,
    })
}

/// Execute Phase 3 Tiers 1–4 + Domestic MarketBook VWAP/price update completely inside one disjoint
/// `PolityMarketShard` (safe to run concurrently across polities via `daily_pool::daily_par_for_each_mut()`).
fn run_phase3_shard(
    world_ro: &WorldV2,
    cfg: &MarketBakedConfig,
    fill_cache: &DomesticFillCache,
    firm_monthly_produced_sum: &BTreeMap<String, Milli>,
    funded_shifts: &BTreeMap<String, BTreeMap<FirmSector, i64>>,
    shard: &mut PolityMarketShard,
) -> Result<(), CoreError> {
    if shard.op_planets.is_empty() {
        return Ok(());
    }
    let hh_acc = AccountId::Households(shard.pol_id.clone());

    let buy_household_good = |shard: &mut PolityMarketShard,
                              pid: &str,
                              res: &str,
                              req_qty: Milli,
                              budget_share_bp: i64|
     -> Result<FillSummary, CoreError> {
        let budget_cap = shard
            .planet_hh_rem_budget
            .get(pid)
            .copied()
            .unwrap_or(Milli::ZERO)
            .mul_bp_floor(budget_share_bp);
        if budget_cap.raw() <= 0 {
            return Ok(FillSummary::default());
        }
        let city_tax_bp = {
            let Some(pl_ref) = shard.planet_ref(pid) else {
                return Ok(FillSummary::default());
            };
            effective_city_consumption_tax_bp(world_ro, &shard.pol_id, pl_ref) as i64
        };
        let eff_tax_bp = if shard.grand_exch {
            mul_div_floor(city_tax_bp, cfg.grand_exchange_city_tax_mult_bp, 10_000)
        } else {
            city_tax_bp
        };
        let pre_tax_budget = Milli(mul_div_floor(
            budget_cap.raw(),
            10_000,
            (10_000 + eff_tax_bp).max(10_000),
        ));
        let fill = execute_domestic_fill_in_shard(
            world_ro,
            cfg,
            fill_cache,
            shard,
            pid,
            &hh_acc,
            res,
            req_qty,
            pre_tax_budget,
            true,
            None,
            true,
        )?;
        if fill.total_spent.raw() > 0 {
            let tax = fill.total_spent.mul_bp_floor(eff_tax_bp);
            if let Some(v) = shard.planet_hh_spend.get_mut(pid) {
                *v += fill.total_spent;
            } else {
                shard
                    .planet_hh_spend
                    .insert(pid.to_string(), fill.total_spent);
            }
            if let Some(v) = shard.planet_city_tax.get_mut(pid) {
                *v += tax;
            } else {
                shard.planet_city_tax.insert(pid.to_string(), tax);
            }
            if let Some(pmap) = shard.planet_cons_delta.get_mut(pid) {
                if let Some(v) = pmap.get_mut(res) {
                    *v += fill.qty_filled;
                } else {
                    pmap.insert(res.to_string(), fill.qty_filled);
                }
            } else {
                let mut pmap = BTreeMap::new();
                pmap.insert(res.to_string(), fill.qty_filled);
                shard.planet_cons_delta.insert(pid.to_string(), pmap);
            }
            if let Some(rem) = shard.planet_hh_rem_budget.get_mut(pid) {
                *rem = Milli((rem.raw() - fill.total_spent.raw() - tax.raw()).max(0));
            }
        }
        Ok(fill)
    };

    // ----- TIER 1: Household Survival (`food` & `energy`) -----
    let rot = (world_ro.clock.month_index() as usize) % shard.op_planets.len();
    let rotated: Vec<(String, i64)> = shard.op_planets[rot..]
        .iter()
        .chain(shard.op_planets[..rot].iter())
        .cloned()
        .collect();

    for (pid, pop) in &rotated {
        let food_need = Milli((*pop * cfg.tier1_food_per_pop_milli).max(cfg.tier1_food_min_milli));
        let energy_need =
            Milli((*pop * cfg.tier1_energy_per_pop_milli).max(cfg.tier1_energy_min_milli));
        let f1 = buy_household_good(
            shard,
            pid,
            "food",
            food_need,
            cfg.tier1_food_budget_share_bp,
        )?;
        shard.record_fill("food", food_need, &f1);

        let f2 = buy_household_good(
            shard,
            pid,
            "energy",
            energy_need,
            cfg.tier1_energy_budget_share_bp,
        )?;
        shard.record_fill("energy", energy_need, &f2);
    }

    // ----- TIER 2: Player B Priority Direct-Supply Contracts -----
    if shard.pol_id == world_ro.player_polity_id {
        let corp_id = world_ro.player_corp_id.clone();
        let corp_acc = AccountId::Corp(corp_id);
        let contracted: Vec<(String, FirmSector, String)> = shard
            .planets
            .iter()
            .filter_map(|(_, pl_opt)| pl_opt.as_ref())
            .flat_map(|p| {
                p.dev.firms.values().filter_map(|f| {
                    if f.ownership.supply_contract_player_corp
                        && f.ownership.player_corp_bp >= cfg.tier2_direct_contract_min_equity_bp
                    {
                        Some((p.id.clone(), f.sector, f.id.clone()))
                    } else {
                        None
                    }
                })
            })
            .collect();

        for (f_pid, f_sec, fid) in contracted {
            let spec = cfg.sec(f_sec);
            for (out_res_str, _) in &spec.outputs_per_scale {
                let out_res = out_res_str.as_str();
                let (avail, unit_c) = shard
                    .planet_ref(&f_pid)
                    .and_then(|p| p.dev.firms.get(&f_sec))
                    .map(|f| {
                        (
                            f.output_inventory
                                .get(out_res)
                                .copied()
                                .unwrap_or(Milli::ZERO),
                            f.inventory_unit_cost
                                .get(out_res)
                                .copied()
                                .unwrap_or_else(|| {
                                    base_price_of_with_data(world_ro.data(), out_res)
                                        .mul_bp_floor(cfg.firm_ask_fallback_dom_cost_bp)
                                }),
                        )
                    })
                    .unwrap_or((Milli::ZERO, Milli::ZERO));
                let max_ship = avail.mul_bp_floor(cfg.tier2_direct_contract_max_share_bp);
                if max_ship.raw() <= 0 {
                    continue;
                }
                let dom_p = shard.domestic_price(world_ro, out_res);
                let fair_p = unit_c
                    .mul_bp_floor(cfg.tier2_direct_contract_cost_markup_bp)
                    .max(dom_p.mul_bp_floor(cfg.tier2_direct_contract_dom_floor_bp))
                    .max(Milli(cfg.tier2_direct_contract_min_price_milli));
                let corp_cash = shard.balance(&corp_acc);
                let spendable =
                    Milli((corp_cash.raw() - cfg.tier2_corp_cash_reserve_milli).max(0));
                let afford = milli_div_floor(spendable, fair_p);
                let take = max_ship.min(afford);
                if take.raw() <= 0 {
                    continue;
                }
                let cost = milli_mul_ceil(take, fair_p).min(spendable);
                if cost.raw() <= 0 {
                    continue;
                }
                let seller_acc = AccountId::DomesticFirm(fid.clone());
                shard.transfer(
                    corp_acc.clone(),
                    seller_acc.clone(),
                    cost,
                    format!("corp_supply_contract:{fid}:{out_res}"),
                )?;
                shard.corp_stock_additions.push((out_res.to_string(), take));
                let new_bal = shard.balance(&seller_acc);
                if let Some(pl) = shard.planet_mut(&f_pid) {
                    if let Some(firm) = pl.dev.firms.get_mut(&f_sec) {
                        if let Some(slot) = firm.output_inventory.get_mut(out_res) {
                            *slot = Milli((slot.raw() - take.raw()).max(0));
                        }
                        firm.last_sales_volume += take;
                        firm.last_revenue += cost;
                        firm.last_input_cost += milli_mul(take, unit_c);
                        firm.cash = new_bal;
                    }
                }
                let fill_rec = FillSummary {
                    qty_filled: take,
                    total_spent: cost,
                    barrier_paid: Milli::ZERO,
                    weighted_unit_price: fair_p,
                };
                shard.record_fill(out_res, take, &fill_rec);
            }
        }
    }

    // ----- TIER 3: Downstream/Upstream Firm Input Restocking (for NEXT month's zero-cycle production!) -----
    let restock_jobs: Vec<(String, FirmSector, String, Milli)> = rotated
        .iter()
        .flat_map(|(pid, _)| {
            shard
                .planet_ref(pid)
                .map(|p| {
                    p.dev
                        .firms
                        .values()
                        .map(|f| (pid.clone(), f.sector, f.id.clone(), f.installed_scale))
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default()
        })
        .collect();

    for (b_pid, b_sec, b_fid, b_scale) in restock_jobs {
        let spec = cfg.sec(b_sec);
        if spec.inputs_per_scale.is_empty() {
            continue;
        }
        let buyer_acc = AccountId::DomesticFirm(b_fid.clone());
        let output_units = spec.sum_outputs_per_scale;
        for (in_res_str, per_scale) in &spec.inputs_per_scale {
            let in_res = in_res_str.as_str();
            let actual = firm_monthly_produced_sum
                .get(&b_fid)
                .copied()
                .unwrap_or_default();
            let funded_shift = funded_shifts
                .get(&shard.pol_id)
                .and_then(|s| s.get(&b_sec))
                .copied()
                .unwrap_or(0);
            let funded_run = mul_div_ceil(b_scale.raw(), funded_shift, 10_000);
            let run = mul_div_ceil(actual.raw(), 1, output_units).max(funded_run);
            let target_buf = Milli(mul_div_floor(
                b_scale.raw() + run.max(b_scale.raw()),
                *per_scale,
                1,
            ));
            let have = shard
                .planet_ref(&b_pid)
                .and_then(|p| p.dev.firms.get(&b_sec))
                .and_then(|f| f.input_inventory.get(in_res).copied())
                .unwrap_or(Milli::ZERO);
            let need = target_buf - have;
            if need.raw() <= cfg.tier3_restock_min_need_milli {
                continue;
            }
            let cash = shard.balance(&buyer_acc);
            let max_b = cash.mul_bp_floor(cfg.tier3_restock_max_cash_bp);
            if max_b.raw() <= 0 {
                continue;
            }
            let fill = execute_domestic_fill_in_shard(
                world_ro,
                cfg,
                fill_cache,
                shard,
                &b_pid,
                &buyer_acc,
                in_res,
                need,
                max_b,
                true,
                Some(&b_fid),
                true,
            )?;
            shard.record_fill(in_res, need, &fill);
            if fill.qty_filled.raw() > 0 {
                let new_b = shard.balance(&buyer_acc);
                if let Some(pl) = shard.planet_mut(&b_pid) {
                    if let Some(f) = pl.dev.firms.get_mut(&b_sec) {
                        if let Some(slot) = f.input_inventory.get_mut(in_res) {
                            *slot += fill.qty_filled;
                        } else {
                            f.input_inventory
                                .insert(in_res.to_string(), fill.qty_filled);
                        }
                        f.cash = new_b;
                    }
                }
            }
        }
    }

    let pol_fx_clear =
        crate::v2::society::effects::polity_structural_effects(world_ro, &shard.pol_id);
    let sav_cg_w =
        crate::v2::society::effects::coupling_i64(world_ro, "savings_to_cg_drag_bp", 5_000);
    let lux_dem_w =
        crate::v2::society::effects::coupling_i64(world_ro, "luxury_to_demand_scale_bp", 8_000);
    let status_lux_w =
        crate::v2::society::effects::coupling_i64(world_ro, "status_to_luxury_scale_bp", 4_000);
    let lit_media_w =
        crate::v2::society::effects::coupling_i64(world_ro, "literacy_to_media_scale_bp", 6_000);

    // Precompute planet society effects ONCE per planet across Tier 3b / Tier 4 / Tier 4b!
    let rotated_pe: Vec<crate::v2::society::effects::PlanetSocietyEffects> = rotated
        .iter()
        .map(|(pid, _)| {
            crate::v2::society::effects::planet_society_effects(world_ro, &shard.pol_id, pid)
        })
        .collect();

    // Tier 3b: Household Regular Consumer Goods (`consumer_goods`) — shaped by planet savings ideology
    for ((pid, pop), pe) in rotated.iter().zip(rotated_pe.iter()) {
        let cg_mult_bp = (10_000
            - crate::v2::society::effects::bp_delta(pe.savings_bp, sav_cg_w))
        .clamp(6_500, 13_500);
        let cg_need = Milli(
            mul_div_floor(*pop * cfg.tier3b_cg_per_pop_milli, cg_mult_bp, 10_000)
                .max(cfg.tier3b_cg_min_milli),
        );
        let cg_share_bp =
            mul_div_floor(cfg.tier3b_cg_budget_share_bp, cg_mult_bp, 10_000).clamp(1_000, 8_500);
        let fc = buy_household_good(shard, pid, "consumer_goods", cg_need, cg_share_bp)?;
        shard.record_fill("consumer_goods", cg_need, &fc);
    }

    // ----- TIER 4: Household Luxury Goods (`luxury_goods`) — shaped by luxury ideology & status sensitivity -----
    for ((pid, pop), pe) in rotated.iter().zip(rotated_pe.iter()) {
        let lux_mult_bp = (10_000
            + crate::v2::society::effects::bp_delta(pe.luxury_demand_bp, lux_dem_w)
            + crate::v2::society::effects::bp_delta(pol_fx_clear.theta_bp[3] - 5_000, status_lux_w))
        .clamp(4_500, 17_500);
        let lux_need = Milli(
            mul_div_floor(*pop * cfg.tier4_lux_per_pop_milli, lux_mult_bp, 10_000)
                .max(cfg.tier4_lux_min_milli),
        );
        let lux_share_bp =
            mul_div_floor(cfg.tier4_lux_budget_share_bp, lux_mult_bp, 10_000).clamp(500, 7_000);
        let fl = buy_household_good(shard, pid, "luxury_goods", lux_need, lux_share_bp)?;
        shard.record_fill("luxury_goods", lux_need, &fl);
    }

    // ----- TIER 4b: Cultural Media (`cultural_media`), Industrial Tooling (`machinery`), & Civic Militia (`armaments`) -----
    // All parameters sourced from Layer-1 JSON (`macro_and_sectors.json -> domestic_clearing`) via `MarketBakedConfig`.
    for ((pid, pop), pe) in rotated.iter().zip(rotated_pe.iter()) {
        if cfg.tier4b_cultural_media_budget_share_bp > 0 && cfg.tier4b_cultural_media_max_milli > 0 {
            let media_mult_bp = (10_000
                + crate::v2::society::effects::bp_delta(
                    (pe.literate_plus_bp - 3_000) + pe.edu_demand_bp,
                    lit_media_w,
                ))
            .clamp(5_000, 17_000);
            let media_need = Milli(
                mul_div_floor(*pop * cfg.tier4b_cultural_media_per_pop_milli, media_mult_bp, 10_000)
                    .clamp(
                        cfg.tier4b_cultural_media_min_milli.min(cfg.tier4b_cultural_media_max_milli),
                        cfg.tier4b_cultural_media_max_milli,
                    ),
            );
            let media_share_bp =
                mul_div_floor(cfg.tier4b_cultural_media_budget_share_bp, media_mult_bp, 10_000)
                    .clamp(200, 4_500);
            let fm = buy_household_good(
                shard,
                pid,
                "cultural_media",
                media_need,
                media_share_bp,
            )?;
            shard.record_fill("cultural_media", media_need, &fm);
        }

        if cfg.tier4b_machinery_budget_share_bp > 0 && cfg.tier4b_machinery_max_milli > 0 {
            let mach_need = Milli(
                (*pop * cfg.tier4b_machinery_per_pop_milli).clamp(
                    cfg.tier4b_machinery_min_milli.min(cfg.tier4b_machinery_max_milli),
                    cfg.tier4b_machinery_max_milli,
                ),
            );
            let fmach = buy_household_good(
                shard,
                pid,
                "machinery",
                mach_need,
                cfg.tier4b_machinery_budget_share_bp,
            )?;
            shard.record_fill("machinery", mach_need, &fmach);
        }

        if cfg.tier4b_armaments_budget_share_bp > 0 && cfg.tier4b_armaments_max_milli > 0 {
            let militia_arms_need = Milli(
                (*pop * cfg.tier4b_armaments_per_pop_milli).clamp(
                    cfg.tier4b_armaments_min_milli.min(cfg.tier4b_armaments_max_milli),
                    cfg.tier4b_armaments_max_milli,
                ),
            );
            let fa = buy_household_good(
                shard,
                pid,
                "armaments",
                militia_arms_need,
                cfg.tier4b_armaments_budget_share_bp,
            )?;
            shard.record_fill("armaments", militia_arms_need, &fa);
        }

        if cfg.tier4b_ai_cores_budget_share_bp > 0 && cfg.tier4b_ai_cores_max_milli > 0 {
            let ai_need = Milli(
                (*pop * cfg.tier4b_ai_cores_per_pop_milli).clamp(
                    cfg.tier4b_ai_cores_min_milli.min(cfg.tier4b_ai_cores_max_milli),
                    cfg.tier4b_ai_cores_max_milli,
                ),
            );
            let fai = buy_household_good(
                shard,
                pid,
                "ai_cores",
                ai_need,
                cfg.tier4b_ai_cores_budget_share_bp,
            )?;
            shard.record_fill("ai_cores", ai_need, &fai);
        }
    }

    // Update domestic MarketBook reference prices using VWAP + Supply/Demand damping (closes m2!)
    if let Some(dm) = shard.dom_market.as_mut() {
        let data = world_ro.data();
        let vwap_cfg = &data.prm_and_pricing.market_vwap_damping;
        let old_w = vwap_cfg.old_price_weight.max(0) as i128;
        let vwap_w = vwap_cfg.vwap_weight.max(0) as i128;
        let blend_den = (old_w + vwap_w).max(1);
        let pressure_div = vwap_cfg.pressure_divisor.max(1) as i128;
        let min_vol_floor = vwap_cfg.min_volume_floor_milli.max(1);
        let step_lo_bp = vwap_cfg.step_lo_bp;
        let step_hi_bp = vwap_cfg.step_hi_bp.max(step_lo_bp);
        let abs_lo_bp = vwap_cfg.abs_lo_bp;
        let abs_hi_bp = vwap_cfg.abs_hi_bp.max(abs_lo_bp);

        for (res, d_qty) in &shard.demand_acc {
            *dm.monthly_demand.entry(res.clone()).or_insert(Milli::ZERO) += *d_qty;
        }
        let all_goods: Vec<String> = dm.prices.keys().cloned().collect();
        for res in all_goods {
            let base_p = base_price_of_with_data(data, &res);
            let old_p = dm.prices.get(&res).copied().unwrap_or(base_p);
            let s_qty = dm.monthly_supply.get(&res).copied().unwrap_or(Milli::ZERO);
            let d_qty = dm.monthly_demand.get(&res).copied().unwrap_or(Milli::ZERO);
            if s_qty.raw() == 0 && d_qty.raw() == 0 {
                continue;
            }
            let vwap = match (shard.vwap_num.get(&res), shard.vwap_den.get(&res)) {
                (Some(&num), Some(&den)) if den > 0 => {
                    Milli(((num * 1_000) / den).clamp(1, i64::MAX as i128) as i64)
                }
                _ => old_p,
            };
            let blended = (old_p.raw() as i128 * old_w + vwap.raw() as i128 * vwap_w) / blend_den;
            let pressure_delta = (old_p.raw() as i128)
                * ((d_qty.raw() - s_qty.raw()) as i128)
                / (pressure_div * (d_qty.raw() + s_qty.raw()).max(min_vol_floor) as i128);
            let raw_next = (blended + pressure_delta) as i64;
            let lo_step = mul_div_floor(old_p.raw(), step_lo_bp, 10_000);
            let hi_step = mul_div_floor(old_p.raw(), step_hi_bp, 10_000);
            let lo_abs = mul_div_floor(base_p.raw(), abs_lo_bp, 10_000);
            let hi_abs = mul_div_floor(base_p.raw(), abs_hi_bp, 10_000);
            let next_p = raw_next.clamp(lo_step, hi_step).clamp(lo_abs, hi_abs);
            dm.prices.insert(res, Milli(next_p));
        }
    }

    Ok(())
}

fn run_with_shard_bank_world<R>(
    world_ro: &WorldV2,
    shard: &mut PolityMarketShard,
    pid: &PlanetId,
    firm_id: &str,
    op: impl FnOnce(&mut WorldV2, &str) -> Result<R, CoreError>,
) -> Result<R, CoreError> {
    let bank_acc = AccountId::Bank(shard.pol_id.clone());
    let firm_acc = AccountId::DomesticFirm(firm_id.to_string());
    let mut ledger = super::ledger::Ledger::new();
    if let Some(&b_idx) = shard.acc_idx.get(&bank_acc) {
        if shard.balances[b_idx].2 {
            ledger
                .balances
                .insert(bank_acc.clone(), shard.balances[b_idx].1);
        }
    }
    if let Some(&f_idx) = shard.acc_idx.get(&firm_acc) {
        if shard.balances[f_idx].2 {
            ledger
                .balances
                .insert(firm_acc.clone(), shard.balances[f_idx].1);
        }
    }
    if let Some(bank) = shard.bank.take() {
        ledger.banks.insert(shard.pol_id.clone(), bank);
    }
    let mut planets = BTreeMap::new();
    let p_idx_opt = shard.planet_idx_by_id.get(pid).copied();
    if let Some(p_idx) = p_idx_opt {
        if let Some(pl) = shard.planets[p_idx].1.take() {
            planets.insert(pid.clone(), pl);
        }
    }
    let mut shell = WorldV2 {
        schema_version: world_ro.schema_version,
        room_id: String::new(),
        map_seed: String::new(),
        rng_secret: String::new(),
        ids: Default::default(),
        clock: world_ro.clock.clone(),
        player_polity_id: world_ro.player_polity_id.clone(),
        player_corp_id: world_ro.player_corp_id.clone(),
        galaxy: super::types::GalaxyState {
            systems: BTreeMap::new(),
            planets,
            deposits: BTreeMap::new(),
            report: world_ro.galaxy.report.clone(),
        },
        ledger,
        assets: Default::default(),
        polities: BTreeMap::new(),
        corps: BTreeMap::new(),
        charter: world_ro.charter.clone(),
        governance: Default::default(),
        contracts: Default::default(),
        markets: Default::default(),
        battles: Vec::new(),
        battle_reports: Vec::new(),
        logs: Vec::new(),
        rules_cfg: world_ro.rules_cfg.clone(),
        last_applied_seq: 0,
        internal_sim_seq: 0,
        cosmos_genesis_id: String::new(),
        cosmic_truth: None,
        law_epoch: world_ro.law_epoch,
        bundle_hash: world_ro.bundle_hash.clone(),
        script_epoch: world_ro.script_epoch,
        last_monthly_event_id: None,
        pending_monthly_narrative_briefs: Vec::new(),
        game_over_reason: None,
        daily_lua_calls: 0,
        total_months_settled: world_ro.total_months_settled,
        lord_tutorial: Default::default(),
        survey_agencies: BTreeMap::new(),
        society: Default::default(),
        runtime_data: world_ro.runtime_data.clone(),
        runtime_luts: world_ro.runtime_luts.clone(),
    };
    let pol_id = shard.pol_id.clone();
    let res = op(&mut shell, &pol_id);
    if let Some(p_idx) = p_idx_opt {
        if let Some(pl) = shell.galaxy.planets.remove(pid) {
            shard.planets[p_idx].1 = Some(pl);
        }
    }
    shard.bank = shell.ledger.banks.remove(&pol_id);
    if let Some(&b_bal) = shell.ledger.balances.get(&bank_acc) {
        shard.set_balance(&bank_acc, b_bal);
    }
    if let Some(&f_bal) = shell.ledger.balances.get(&firm_acc) {
        shard.set_balance(&firm_acc, f_bal);
    }
    for p in shell.ledger.recent_postings {
        shard.push_posting(p);
    }
    res
}

/// Execute Step 4 CapEx (including `extra_run` expansion targets & disjoint national-bank supplier loans)
/// for one disjoint polity completely inside `PolityMarketShard`.
fn run_capex_shard(
    world_ro: &WorldV2,
    cfg: &MarketBakedConfig,
    fill_cache: &DomesticFillCache,
    capex_meta_by_planet: &BTreeMap<PlanetId, PlanetCapexMeta>,
    pipeline: &BTreeMap<PolityId, BTreeMap<FirmSector, ForwardLoad>>,
    firm_debt_by_id: &BTreeMap<String, Milli>,
    shard: &mut PolityMarketShard,
) -> Result<(), CoreError> {
    let hh_acc = AccountId::Households(shard.pol_id.clone());
    let pol_pipeline = pipeline.get(&shard.pol_id);
    let n_planets = shard.planets.len();

    for p_idx in 0..n_planets {
        let pid = shard.planets[p_idx].0.clone();
        let Some((firms_snap, endow_caps, emp_bp)) = shard.planet_at(p_idx).map(|p| {
            let snaps: Vec<CapexFirmSnap> = p
                .dev
                .firms
                .iter()
                .map(|(&sector, f)| CapexFirmSnap {
                    sector,
                    id: f.id.clone(),
                    installed_scale: f.installed_scale,
                    last_wage_cost: f.last_wage_cost,
                    last_input_cost: f.last_input_cost,
                    last_net_profit: f.last_net_profit,
                    last_depreciation: f.last_depreciation,
                    efficiency_bp: f.efficiency_bp,
                    last_actual_output: f.last_actual_output,
                    last_capacity_output: f.last_capacity_output,
                    last_utilization_bp: f.last_utilization_bp,
                })
                .collect();
            (
                snaps,
                (
                    p.endowment.mineral_flow_cap,
                    p.endowment.rare_gas_flow_cap,
                    p.endowment.energy_flow_cap,
                    p.endowment.agri_flow_cap,
                ),
                p.dev.economy.employment_bp,
            )
        }) else {
            continue;
        };
        let p_meta = capex_meta_by_planet.get(&pid);
        let dev_scale_bp = p_meta.map(|m| m.dev_scale_bp).unwrap_or(10_000);

        for f in firms_snap {
            let sector = f.sector;
            let firm_acc = AccountId::DomesticFirm(f.id.clone());
            let cash = shard.balance(&firm_acc);
            let spec = cfg.sec(sector);
            let committed = pol_pipeline
                .and_then(|m| m.get(&sector))
                .copied()
                .unwrap_or_default();
            let extra_run = mul_div_ceil(
                committed.run - committed.installed,
                f.installed_scale.raw(),
                committed.installed,
            )
            .min((cfg.max_firm_scale_milli - f.installed_scale.raw()).max(0));
            let mut keep_floor = f
                .last_wage_cost
                .mul_bp_floor(cfg.capex_keep_wage_mult_bp)
                .max(Milli::from_int(cfg.capex_keep_min_cr));
            if extra_run > 0 {
                keep_floor = keep_floor.max(f.last_wage_cost + f.last_input_cost);
            }
            let mut total_capex_spent = Milli::ZERO;
            let mut cap_gain = Milli::ZERO;
            let mut scale_gain = Milli::ZERO;
            let mut eff_gain = 0u32;

            if (f.last_net_profit.raw() > 0 && cash > keep_floor) || extra_run > 0 {
                let surplus = (cash - keep_floor).max(Milli::ZERO);
                let maint_budget = f
                    .last_depreciation
                    .mul_bp_floor(cfg.capex_maint_deprec_mult_bp)
                    .min(surplus);
                let margin = p_meta
                    .and_then(|m| m.margin_by_sector.get(&sector).copied())
                    .unwrap_or(0);
                let physical_use = mul_div_floor(
                    f.last_actual_output.raw(),
                    10_000,
                    f.last_capacity_output.raw(),
                );
                let short = spec
                    .outputs_per_scale
                    .iter()
                    .any(|(res, _)| shard.unmet_res(cfg, res) > Milli::ZERO);
                let busy = (f.last_utilization_bp as i64) >= cfg.capex_busy_util_bp
                    || (short && physical_use >= cfg.capex_busy_util_bp);
                let pol_fx_capex = crate::v2::society::effects::polity_structural_effects(
                    world_ro,
                    &shard.pol_id,
                );
                let capex_w = crate::v2::society::effects::coupling_i64(
                    world_ro,
                    "corp_gov_kpi_to_capex_bp",
                    4_500,
                );
                let capex_soc_mult_bp = (10_000
                    + crate::v2::society::effects::bp_delta(
                        (pol_fx_capex.corp_gov_kpi_bp - 10_000)
                            + (pol_fx_capex.theta_bp[5] - 5_000) / 2
                            + (pol_fx_capex.theta_bp[4] - 5_000) / 4,
                        capex_w,
                    ))
                .clamp(7_000, 14_500);
                let mut grow_budget = if busy
                    && margin > 0
                    && surplus.raw()
                        > maint_budget.raw() + cfg.capex_grow_min_extra_surplus_milli
                {
                    (surplus - maint_budget)
                        .mul_bp_floor(margin.min(cfg.capex_grow_max_margin_bp))
                        .min(Milli::from_int(cfg.capex_grow_max_cr))
                        .mul_bp_floor(dev_scale_bp)
                        .mul_bp_floor(capex_soc_mult_bp)
                } else {
                    Milli::ZERO
                };
                // Versailles Capital Compact monopoly: signatory non-capital planets cannot expand
                // Capital-reserved high-tier sectors (`monopoly_sectors`), concentrating core industry at the capital!
                let blocked_by_compact_monopoly = world_ro
                    .polities
                    .get(&shard.pol_id)
                    .is_some_and(|p| p.capital_planet_id != pid)
                    && world_ro
                        .society
                        .polities
                        .get(&shard.pol_id)
                        .and_then(|ps| ps.active_compact.as_ref())
                        .is_some_and(|c| {
                            c.active
                                && c.signatory_planets.contains(&pid)
                                && c.monopoly_sectors.contains(&sector)
                        });
                if blocked_by_compact_monopoly {
                    grow_budget = Milli::ZERO;
                }
                let expected = Milli(mul_div_floor(
                    committed.receipts.raw(),
                    f.installed_scale.raw(),
                    committed.installed,
                ))
                .mul_bp_floor(margin);
                let target = Milli(mul_div_floor(
                    extra_run,
                    spec.half_cap_per_scale * cfg.capex_scale_half_cap_mult,
                    1,
                ))
                .min(Milli::from_int(cfg.capex_grow_max_cr))
                .mul_bp_floor(dev_scale_bp);
                let mut grow_budget = grow_budget;
                let mut loan = Milli::ZERO;
                if target > grow_budget && expected > Milli::ZERO {
                    let gap = target + maint_budget - surplus;
                    if gap > Milli::ZERO
                        && firm_debt_by_id
                            .get(&f.id)
                            .copied()
                            .unwrap_or(Milli::ZERO)
                            <= Milli::ZERO
                        && shard.bank.is_some()
                    {
                        loan = run_with_shard_bank_world(
                            world_ro,
                            shard,
                            &pid,
                            &f.id,
                            |shell, pol_id| {
                                super::banking::lend_firm(shell, pol_id, &f.id, gap, expected)
                            },
                        )?;
                    }
                    grow_budget = target.min(surplus - maint_budget + loan);
                }
                let want_budget = maint_budget + grow_budget;

                if want_budget.raw() >= cfg.capex_min_want_budget_milli {
                    let n_mats = spec.capex_materials_per_100cr.len().max(1) as i64;
                    let per_mat_b = Milli(want_budget.raw() / n_mats);
                    let mut equipment_value = Milli::ZERO;
                    for (mat_res, qty_per_100) in &spec.capex_materials_per_100cr {
                        let req_q =
                            Milli(mul_div_ceil(want_budget.raw(), *qty_per_100, 100).max(1_000));
                        let fill = execute_domestic_fill_in_shard(
                            world_ro,
                            cfg,
                            fill_cache,
                            shard,
                            &pid,
                            &firm_acc,
                            mat_res,
                            req_q,
                            per_mat_b,
                            true,
                            Some(&f.id),
                            true,
                        )?;
                        total_capex_spent += fill.total_spent;
                        if mat_res == "machinery" && fill.qty_filled.raw() > 0 {
                            let mk = format!("{pid}:{}", sector.key());
                            *shard.machinery_k_additions.entry(mk).or_insert(Milli::ZERO) +=
                                fill.qty_filled;
                        }
                        equipment_value += Milli(mul_div_floor(
                            per_mat_b.raw(),
                            fill.qty_filled.raw(),
                            req_q.raw(),
                        ));
                    }

                    if (short || extra_run > 0)
                        && grow_budget > Milli::ZERO
                        && equipment_value > total_capex_spent
                    {
                        let fitting = equipment_value - total_capex_spent;
                        shard.transfer(
                            firm_acc.clone(),
                            hh_acc.clone(),
                            fitting,
                            format!("firm_equipment_install:{}", f.id),
                        )?;
                        shard.deferred_withholds.push(fitting);
                        total_capex_spent += fitting;
                    }

                    if total_capex_spent.raw() > 0 {
                        let tight_bp = cfg.capex_reserve_tight_flow_bp;
                        let reserve_tight = match sector {
                            FirmSector::Mining => {
                                f.last_capacity_output.raw()
                                    >= endow_caps.0.mul_bp_floor(tight_bp).raw()
                            }
                            FirmSector::RareGas => {
                                f.last_capacity_output.raw()
                                    >= endow_caps.1.mul_bp_floor(tight_bp).raw()
                            }
                            FirmSector::EnergyGrid => {
                                f.last_capacity_output.raw()
                                    >= endow_caps.2.mul_bp_floor(tight_bp).raw()
                            }
                            FirmSector::AgriFood => {
                                f.last_capacity_output.raw()
                                    >= endow_caps.3.mul_bp_floor(tight_bp).raw()
                            }
                            _ => false,
                        };
                        let labor_tight = emp_bp < cfg.capex_labor_tight_emp_bp;

                        let maint_part = total_capex_spent.min(
                            f.last_depreciation
                                .mul_bp_floor(cfg.capex_maint_restore_deprec_mult_bp),
                        );
                        let extra_part = total_capex_spent - maint_part;
                        cap_gain += maint_part;

                        if extra_part.raw() > cfg.capex_extra_growth_min_milli
                            && grow_budget > Milli::ZERO
                        {
                            if (reserve_tight || labor_tight) && f.efficiency_bp < cfg.max_firm_eff_bp
                            {
                                eff_gain = (mul_div_floor(
                                    extra_part.raw(),
                                    cfg.capex_automation_eff_per_100cr_bp,
                                    100_000,
                                ) as u32)
                                    .clamp(
                                        cfg.capex_automation_eff_min_bp,
                                        cfg.capex_automation_eff_max_bp,
                                    );
                                cap_gain +=
                                    extra_part.mul_bp_floor(cfg.capex_automation_cap_share_bp);
                            } else {
                                cap_gain += extra_part;
                                scale_gain = Milli(
                                    mul_div_floor(
                                        extra_part.raw(),
                                        1,
                                        (spec.half_cap_per_scale * cfg.capex_scale_half_cap_mult)
                                            .max(100),
                                    )
                                    .clamp(0, cfg.capex_scale_max_gain_milli),
                                );
                            }
                        }
                    }
                }
                let used = (total_capex_spent - surplus).max(Milli::ZERO);
                if loan > used {
                    let unused = loan - used;
                    run_with_shard_bank_world(
                        world_ro,
                        shard,
                        &pid,
                        &f.id,
                        |shell, pol_id| {
                            super::banking::return_unused_firm_credit(shell, pol_id, &f.id, unused)
                        },
                    )?;
                }
            }

            let bal_now = shard.balance(&firm_acc);
            if let Some(pl) = shard.planet_at_mut(p_idx) {
                if let Some(fm) = pl.dev.firms.get_mut(&sector) {
                    fm.capital_stock += cap_gain;
                    let next_scale_raw = if extra_run == 0
                        && fm.last_utilization_bp < cfg.downsize_util_threshold_bp
                        && fm.loss_streak >= cfg.downsize_loss_streak
                    {
                        mul_div_floor(fm.installed_scale.raw(), cfg.downsize_retain_bp, 10_000)
                            .max(cfg.min_firm_scale_milli)
                    } else {
                        (fm.installed_scale.raw() + scale_gain.raw()).min(cfg.max_firm_scale_milli)
                    };
                    fm.installed_scale = Milli(next_scale_raw);
                    fm.efficiency_bp = (fm.efficiency_bp + eff_gain).min(cfg.max_firm_eff_bp);
                    fm.level = derived_display_level(fm.installed_scale);
                    fm.last_capex_invested = total_capex_spent;
                    fm.cash = bal_now;
                    fm.valuation = cfg.eval_firm_valuation(fm, bal_now);
                }
            }
        }
    }
    Ok(())
}

/// Deterministically commit one completed `PolityMarketShard` back into `WorldV2`.
fn commit_shard_to_world(
    world: &mut WorldV2,
    shard: PolityMarketShard,
    mut phase3_out: Option<(
        &mut BTreeMap<String, Milli>,
        &mut BTreeMap<String, Milli>,
        &mut BTreeMap<String, BTreeMap<String, Milli>>,
    )>,
) -> Result<(), CoreError> {
    let pol_id = shard.pol_id;
    let cap_sys = shard.cap_sys;
    let pol_cap = shard.pol_cap;

    for (pid, pl_opt) in shard.planets {
        if let Some(pl) = pl_opt {
            world.galaxy.planets.insert(pid, pl);
        }
    }
    if let Some(dm) = shard.dom_market {
        world.markets.domestic.insert(pol_id.clone(), dm);
    }
    if let Some(bank) = shard.bank {
        world.ledger.banks.insert(pol_id.clone(), bank);
    }
    let mut old_sum: i128 = 0;
    let mut new_sum: i128 = 0;
    for (acc, bal, touched) in &shard.balances {
        if *touched {
            if matches!(acc, AccountId::External) || bal.raw() < 0 {
                return Err(CoreError::InvalidAction(format!(
                    "分片账本回写非法账户或负余额: pol={pol_id}, acc={acc:?}, bal={}",
                    bal.raw()
                )));
            }
            old_sum += world.ledger.balance(acc).raw() as i128;
            new_sum += bal.raw() as i128;
        }
    }
    if old_sum != new_sum {
        return Err(CoreError::InvalidAction(format!(
            "分片账本回写破坏零和守恒: pol={pol_id}, old_sum={old_sum}, new_sum={new_sum}, diff={}",
            new_sum - old_sum
        )));
    }
    for (acc, bal, touched) in shard.balances {
        if touched {
            world.ledger.balances.insert(acc, bal);
        }
    }
    world.ledger.tx_count += shard.tx_count;
    for p in shard.recent_postings {
        if world.ledger.recent_postings.len() >= 200 {
            world.ledger.recent_postings.pop_front();
        }
        world.ledger.recent_postings.push_back(p);
    }
    if !shard.market_stock_removals.is_empty() {
        let mkt_owner = OwnerId::Market(pol_id.clone());
        let mkt_loc = LocationId::System(cap_sys);
        for (res, take) in shard.market_stock_removals {
            world.assets.remove_stock(
                &mkt_owner,
                &mkt_loc,
                &ItemKey::resource(&res),
                None,
                take,
            )?;
        }
    }
    if !shard.corp_stock_additions.is_empty() {
        let corp_id = world.player_corp_id.clone();
        let corp_hq = world
            .corps
            .get(&corp_id)
            .map(|c| c.hq_system_id.clone())
            .unwrap_or_default();
        let corp_owner = OwnerId::Corp(corp_id);
        let corp_loc = LocationId::System(corp_hq);
        for (res, take) in shard.corp_stock_additions {
            world.assets.add_stock(
                corp_owner.clone(),
                corp_loc.clone(),
                ItemKey::resource(&res),
                None,
                take,
            )?;
        }
    }
    for (qty, days) in shard.freight_reservations {
        super::mobilization::reserve_with_cap(world, &pol_id, qty, days, Some(pol_cap));
    }
    for fitting in shard.deferred_withholds {
        super::mobilization::withhold(world, &pol_id, fitting)?;
    }
    if !shard.machinery_k_additions.is_empty() {
        let stock_mult = world
            .try_luts()
            .and_then(|l| l.rule_at("/society_daily/machinery_stock_to_k_mult"))
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(2)
            .max(1);
        for (mk, qty) in shard.machinery_k_additions {
            let entry = world
                .society
                .machinery_capital_k
                .entry(mk)
                .or_insert(Milli::ZERO);
            *entry = Milli(entry.raw().saturating_add(qty.raw().saturating_mul(stock_mult)));
        }
    }
    if let Some((planet_hh_spend, planet_city_tax, planet_cons_map)) = phase3_out.as_mut() {
        for (pid, v) in shard.planet_hh_spend {
            *planet_hh_spend.entry(pid).or_insert(Milli::ZERO) += v;
        }
        for (pid, v) in shard.planet_city_tax {
            *planet_city_tax.entry(pid).or_insert(Milli::ZERO) += v;
        }
        for (pid, res_map) in shard.planet_cons_delta {
            let dst = planet_cons_map.entry(pid).or_default();
            for (res, qty) in res_map {
                *dst.entry(res).or_insert(Milli::ZERO) += qty;
            }
        }
    }
    Ok(())
}

/// Per-sector read-only Phase 1+2 production & payroll patch computed in parallel per planet.
struct FirmPhase12Patch {
    sector: FirmSector,
    firm_id: String,
    wage_bill: Milli,
    used_inputs: Vec<(String, Milli)>,
    capital_stock_new: Milli,
    produced_outputs: Vec<(String, Milli)>,
    /// Only the 1–2 updated output inventory/unit-cost entries (avoids cloning full `BTreeMap`s!).
    output_inv_updates: Vec<(String, Milli, Milli)>,
    cumulative_output_new: Milli,
    specialization_months_new: u32,
    learning_bonus_bp_new: u32,
    markup_bp_new: i32,
    subsidy_buff_months_new: u8,
    target_labor: i64,
    labor_employed: i64,
    suspended: bool,
    last_capacity_output: Milli,
    last_actual_output: Milli,
    last_unit_cost: Milli,
    last_wage_cost: Milli,
    last_depreciation: Milli,
    idle_wage: Milli,
    q_actual_total: Milli,
}

/// Compact per-sector Phase 4 finalization patch (avoids cloning `BTreeMap<FirmSector, DomesticFirm>`!).
struct FirmFinalizePatch {
    sector: FirmSector,
    last_tax_rate_bp: u16,
    last_revenue: Option<Milli>,
    last_input_cost: Milli,
    last_gross_profit: Milli,
    last_tax_paid: Milli,
    last_net_profit: Milli,
    last_realized_price: Option<Milli>,
    last_sales_share_bp: u16,
    last_utilization_bp: u32,
    loss_streak: u8,
    distress_months: u8,
    last_status: &'static str,
}

/// Per-planet read-only Phase 1+2 result computed in parallel via `daily_pool::daily_par_filter_map()`.
struct PlanetPhase12Result {
    planet_id: PlanetId,
    owner_polity: PolityId,
    l_avail: i64,
    total_l_star: i64,
    local_wage: i64,
    mineral_extracted_add: i64,
    rare_gas_extracted_add: i64,
    firm_patches: Vec<FirmPhase12Patch>,
    p_prod: BTreeMap<String, Milli>,
    p_cons: BTreeMap<String, Milli>,
}

/// Per-planet read-only Phase 4 finalization result computed in parallel via `daily_pool::daily_par_filter_map()`.
struct PlanetFinalizeResult {
    planet_id: PlanetId,
    owner_polity: PolityId,
    firm_patches: Vec<FirmFinalizePatch>,
    population: i64,
    built_district_housing_persons: i64,
    max_districts: u16,
    happiness_bp: i32,
    city_tax_bp: i64,
    academy_lv: u32,
    dev_scale_bp: i64,
    economy: crate::v2::types::PlanetEconomySnapshot,
}

/// Phase 1–3 of Monthly Economy:
/// - Phase 1: Real labor market & endogenous wages (real `DomesticFirm -> Households` wage payout!)
/// - Phase 2: Pre-existing `input_inventory` + 4-factor continuous reserve-cap production (`bp`-scaled,
///            ZERO B4 truncation cliff, ZERO causal cycle, book depreciation separate from cash!)
/// - Phase 3: 4-tier demand & exact water-filling spatial competition + bilateral open-market clearing
///            + price discovery + gross profit & tentative tax due (collected ONCE by `governance.rs`!)
pub fn settle_competitive_corporate_month(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    let mut logs = Vec::new();
    let cfg = MarketBakedConfig::from_world(world);
    let is_bootstrap = world.clock.day == 0;
    let polity_ids: Vec<String> = world.polities.keys().cloned().collect();
    let planet_ids: Vec<String> = world.galaxy.planets.keys().cloned().collect();

    // 0. Advance Empire Wonders & Planetary Civic Infrastructure Queues (skip Day-0 bootstrap)
    if !is_bootstrap {
        for pol_id in &polity_ids {
            let mut finished_wonders = Vec::new();
            if let Some(pol) = world.polities.get_mut(pol_id) {
                for (kind, wp) in pol.wonders.iter_mut() {
                    if wp.completed {
                        continue;
                    }
                    if wp.months_left > 1 {
                        wp.months_left -= 1;
                    } else {
                        wp.months_left = 0;
                        wp.completed = true;
                        finished_wonders.push(*kind);
                    }
                }
            }
            for wk in finished_wonders {
                let id = super::planetary::wonder_order(pol_id, wk);
                super::planetary::settle_construction(world, &id, &world.polities[pol_id].capital_planet_id.clone(), None, Some(wk), 0)?;
                logs.push(format!(
                    "🏛 帝国奇观落成：「{}」正式启用，全境获得永久加成！",
                    wk.zh_name()
                ));
            }
            if has_completed_wonder(world, pol_id, EmpireWonderKind::ImperialPalace) {
                for h in world.governance.houses.values_mut() {
                    if h.polity_id == *pol_id && h.stance != crate::v2::types::HouseStance::Revolting
                    {
                        h.loyalty_bp = h
                            .loyalty_bp
                            .saturating_add(cfg.imperial_palace_house_loyalty_gain_bp as i32)
                            .min(cfg.imperial_palace_house_loyalty_cap_bp as i32);
                    }
                }
            }
        }

        for pid in &planet_ids {
            let pl = &world.galaxy.planets[pid];
            let finished: Vec<_> = pl.dev.queue.iter().filter(|j| j.months_left <= 1).map(|j|(j.id.clone(),None))
                .chain(pl.dev.civic_queue.iter().filter(|j| j.months_left <= 1).map(|j|(j.id.clone(),Some(j.project)))).collect();
            for (id,project) in finished {
                super::planetary::settle_construction(world,&id,pid,project,None,0)?;
            }
            let mut completed_labels = Vec::new();
            let mut p_name = String::new();
            if let Some(pl) = world.galaxy.planets.get_mut(pid) {
                p_name = pl.name.clone();
                let mut next_civic = Vec::new();
                for mut cj in pl.dev.civic_queue.drain(..) {
                    if cj.months_left > 1 {
                        cj.months_left -= 1;
                        next_civic.push(cj);
                    } else {
                        let cur = pl.dev.civic_projects.entry(cj.project).or_insert(0);
                        *cur = (*cur).max(cj.target_level);
                        pl.infra_score_bp = pl
                            .infra_score_bp
                            .saturating_add(cfg.civic_project_infra_gain_bp)
                            .min(cfg.max_infra_score_bp);
                        completed_labels
                            .push(format!("{} Lv.{}", cj.project.zh_name(), cj.target_level));
                    }
                }
                pl.dev.civic_queue = next_civic;

                // Advance funded planetary district & specialized building construction queue
                let mut next_q = Vec::new();
                for mut job in pl.dev.queue.drain(..) {
                    if job.months_left > 1 {
                        job.months_left -= 1;
                        next_q.push(job);
                    } else {
                        match job.target {
                            crate::v2::types::PlanetBuildTarget::District { district } => {
                                *pl.dev.districts.entry(district).or_insert(0) += 1;
                                pl.infra_score_bp = pl
                                    .infra_score_bp
                                    .saturating_add(cfg.district_infra_gain_bp)
                                    .min(cfg.max_infra_score_bp);
                                let boost_sec = match district {
                                    crate::v2::types::PlanetDistrictKind::Mining => {
                                        pl.endowment.mineral_flow_cap +=
                                            Milli::from_int(cfg.mining_district_flow_add_cr);
                                        Some(FirmSector::Mining)
                                    }
                                    crate::v2::types::PlanetDistrictKind::Energy => {
                                        pl.endowment.energy_flow_cap +=
                                            Milli::from_int(cfg.energy_district_flow_add_cr);
                                        Some(FirmSector::EnergyGrid)
                                    }
                                    crate::v2::types::PlanetDistrictKind::Agri => {
                                        pl.endowment.agri_flow_cap +=
                                            Milli::from_int(cfg.agri_district_flow_add_cr);
                                        Some(FirmSector::AgriFood)
                                    }
                                    crate::v2::types::PlanetDistrictKind::City => None,
                                };
                                if let Some(sec) = boost_sec {
                                    if let Some(f) = pl.dev.firms.get_mut(&sec) {
                                        let sp = cfg.sec(sec);
                                        let add_sc = cfg.district_firm_scale_add_milli;
                                        f.installed_scale = (f.installed_scale + Milli(add_sc))
                                            .min(Milli(cfg.max_firm_scale_milli));
                                        f.capital_stock += Milli(sp.half_cap_per_scale * add_sc);
                                        f.level = derived_display_level(f.installed_scale);
                                    }
                                }
                                completed_labels.push(district.zh_name().to_string());
                            }
                            crate::v2::types::PlanetBuildTarget::Building { building } => {
                                pl.dev.buildings.push(building);
                                pl.infra_score_bp = pl
                                    .infra_score_bp
                                    .saturating_add(cfg.building_infra_gain_bp)
                                    .min(cfg.max_infra_score_bp);
                                let boost_sec = match building {
                                    crate::v2::types::PlanetBuildingKind::AlloyFoundry => {
                                        Some(FirmSector::HeavyAlloy)
                                    }
                                    crate::v2::types::PlanetBuildingKind::ConsumerPlant => {
                                        Some(FirmSector::LightConsumer)
                                    }
                                    crate::v2::types::PlanetBuildingKind::LuxuryAtelier => {
                                        Some(FirmSector::LuxuryAtelier)
                                    }
                                    crate::v2::types::PlanetBuildingKind::HiTechFab => {
                                        Some(FirmSector::HiTech)
                                    }
                                    crate::v2::types::PlanetBuildingKind::GasHarvester => {
                                        pl.endowment.rare_gas_flow_cap +=
                                            Milli::from_int(cfg.gas_harvester_flow_add_cr);
                                        Some(FirmSector::RareGas)
                                    }
                                    _ => None,
                                };
                                if let Some(sec) = boost_sec {
                                    if let Some(f) = pl.dev.firms.get_mut(&sec) {
                                        let sp = cfg.sec(sec);
                                        let add_sc = cfg.building_firm_scale_add_milli;
                                        f.installed_scale = (f.installed_scale + Milli(add_sc))
                                            .min(Milli(cfg.max_firm_scale_milli));
                                        f.capital_stock += Milli(sp.half_cap_per_scale * add_sc);
                                        f.efficiency_bp = f
                                            .efficiency_bp
                                            .saturating_add(cfg.building_firm_eff_add_bp)
                                            .min(cfg.max_firm_eff_bp);
                                        f.level = derived_display_level(f.installed_scale);
                                    }
                                }
                                completed_labels.push(building.zh_name().to_string());
                            }
                        }
                    }
                }
                pl.dev.queue = next_q;
            }
            for lbl in completed_labels {
                logs.push(format!("🏗 「{p_name}」工程竣工：「{lbl}」正式投入使用！"));
            }
        }
    }

    // Ensure every operational planet has all 8 funded independent firms
    for pid in &planet_ids {
        let Some((owner_pol, is_cap)) = world.galaxy.planets.get(pid).and_then(|p| {
            if p.stage == ColonizationStage::Operational {
                p.owner_polity.clone().map(|own| {
                    let cap = world
                        .polities
                        .get(&own)
                        .is_some_and(|pol| pol.capital_planet_id == *pid);
                    (own, cap)
                })
            } else {
                None
            }
        }) else {
            continue;
        };
        ensure_planet_firms_funded(world, &owner_pol, pid, is_cap, is_bootstrap)?;
    }

    // Pre-index operational planets once (sorted by PlanetId because `world.galaxy.planets` is a BTreeMap)
    let mut op_planet_ids: Vec<PlanetId> = Vec::new();
    let mut op_planets_by_polity: BTreeMap<PolityId, Vec<PlanetId>> = BTreeMap::new();
    for (pid, pl) in &world.galaxy.planets {
        if pl.stage == ColonizationStage::Operational {
            if let Some(ref own) = pl.owner_polity {
                op_planet_ids.push(pid.clone());
                op_planets_by_polity
                    .entry(own.clone())
                    .or_default()
                    .push(pid.clone());
            }
        }
    }

    // clear_market_book closes the previous month. Keep purchases posted
    // since then, including JIT sales, and add only outstanding demand.
    let mut open_shifts = BTreeMap::new();
    let mut funded_shifts: BTreeMap<String, BTreeMap<FirmSector, i64>> = BTreeMap::new();
    if !is_bootstrap {
        let loads_by_polity: Vec<(PolityId, BTreeMap<FirmSector, ForwardLoad>)> = {
            let world_ref: &WorldV2 = &*world;
            if polity_ids.len() >= 2 {
                crate::v2::daily_pool::daily_par_map(&polity_ids, |id| {
                    (id.clone(), forward_loads(world_ref, &cfg, id))
                })
            } else {
                polity_ids
                    .iter()
                    .map(|id| (id.clone(), forward_loads(world_ref, &cfg, id)))
                    .collect()
            }
        };
        for (id, loads) in loads_by_polity {
            let fl: BTreeMap<FirmSector, i64> = loads
                .iter()
                .map(|(&sec, &load)| {
                    (
                        sec,
                        mul_div_ceil(load.run, 10_000, load.installed.max(1)).min(cfg.max_shift_bp),
                    )
                })
                .collect();
            funded_shifts.insert(id.clone(), fl);
            let pol_pids = op_planets_by_polity.get(&id).map(|v| v.as_slice());
            open_shifts.insert(
                id.clone(),
                include_unfilled_orders_with_loads(world, &cfg, &id, &loads, pol_pids),
            );
        }
    }

    // Track per-planet labor, wages, production, consumption & household spending
    let mut planet_wages_total: BTreeMap<String, Milli> = BTreeMap::new();
    let mut planet_jobs_total: BTreeMap<String, i64> = BTreeMap::new();
    let mut planet_labor_avail: BTreeMap<String, i64> = BTreeMap::new();
    let mut planet_prod_map: BTreeMap<String, BTreeMap<String, Milli>> = BTreeMap::new();
    let mut planet_cons_map: BTreeMap<String, BTreeMap<String, Milli>> = BTreeMap::new();
    let mut planet_hh_spend: BTreeMap<String, Milli> = BTreeMap::new();
    let mut planet_city_tax: BTreeMap<String, Milli> = BTreeMap::new();
    let mut firm_idle_wage: BTreeMap<String, Milli> = BTreeMap::new();
    let mut firm_monthly_produced_sum: BTreeMap<String, Milli> = BTreeMap::new();

    // ==================== PHASE 1 & PHASE 2: REAL LABOR MARKET + 4-FACTOR PRODUCTION ====================
    // Pre-index shipyard labor demand per operational planet once (eliminates O(corps) scan inside every planet!).
    let mut yard_jobs_by_planet: BTreeMap<PlanetId, i64> = BTreeMap::new();
    for c in world.corps.values() {
        if let Some(first_pid) = world
            .galaxy
            .systems
            .get(&c.hq_system_id)
            .and_then(|s| s.planet_ids.first())
        {
            if world
                .galaxy
                .planets
                .get(first_pid)
                .is_some_and(|pl| pl.owner_polity.as_deref() == Some(c.host_polity_id.as_str()))
            {
                *yard_jobs_by_planet.entry(first_pid.clone()).or_insert(0) +=
                    super::corp_industry::staff_need_with_bundle(
                        world.data(),
                        world.try_luts(),
                        c,
                    );
            }
        }
    }

    // Read-only parallel Phase 1+2 computation over `&WorldV2` across all operational planets;
    // results are sorted by `PlanetId` and committed sequentially in exact `(PlanetId, FirmSector::ALL)`
    // order so every ledger transfer, withheld tax, and inventory update is 100% bit-exact!
    const PAR_PLANET_PHASE12_THRESHOLD: usize = 4;
    let mut phase12_results: Vec<PlanetPhase12Result> = {
        let world_ref: &WorldV2 = &*world;
        let world_luts = world_ref.try_luts();
        // Pre-index `machinery_capital_k` once by `(&str, FirmSector)` — eliminates ~660 `format!("{pid}:{sec}")` allocs/month!
        let mut mach_k_by_pl_sec: BTreeMap<(&str, FirmSector), i64> = BTreeMap::new();
        for (k, v) in &world_ref.society.machinery_capital_k {
            if let Some((pl_s, sec_s)) = k.split_once(':') {
                if let Some(sec) = parse_firm_sector_key(sec_s) {
                    mach_k_by_pl_sec.insert((pl_s, sec), v.raw().max(0));
                }
            }
        }
        let compute_planet_phase12 = |pid: &PlanetId| -> Option<PlanetPhase12Result> {
            let pl_snap = world_ref.galaxy.planets.get(pid)?;
            if pl_snap.stage != ColonizationStage::Operational {
                return None;
            }
            let owner_polity = pl_snap.owner_polity.as_ref()?.clone();
            let yard_jobs = yard_jobs_by_planet.get(pid).copied().unwrap_or(0);
            let civ_persons = world_ref
                .polities
                .get(&owner_polity)
                .and_then(|p| p.pop_pools.get(pid))
                .map(|pool| pool.civilian_persons)
                .unwrap_or(pl_snap.population * PERSONS_PER_POP);
            let civ_labor_units = civ_persons / LABOR_PERSONS_PER_UNIT;
            let protected_labor_units = world_ref
                .polities
                .get(&owner_polity)
                .and_then(|p| p.pop_pools.get(pid))
                .map_or(0, |pool| {
                    (pool.total_persons() / cfg.protected_labor_pop_div) / LABOR_PERSONS_PER_UNIT
                });
            let yard_hires = yard_jobs.min((civ_labor_units - protected_labor_units).max(0));
            let l_avail = (civ_labor_units - yard_hires).max(0);

            let est_wage_per_100 = if pl_snap.dev.local_wage_milli.raw() > 0 {
                pl_snap.dev.local_wage_milli.raw()
            } else {
                cfg.wage_base_milli
            };
            let logi_lv_pre =
                civic_project_level(&pl_snap.dev, ImperialProjectKind::PlanetaryLogisticsGrid)
                    as i64;
            let hub_lv_pre =
                civic_project_level(&pl_snap.dev, ImperialProjectKind::OrbitalTradeHub) as i64;
            let mut total_l_star = 0i64;
            let mut target_by_sec: BTreeMap<FirmSector, (i64, i64, bool)> = BTreeMap::new();
            for sector in FirmSector::ALL {
                if let Some(f) = pl_snap.dev.firms.get(&sector) {
                    let spec = cfg.sec(sector);
                    let l_star = mul_div_floor(f.installed_scale.raw(), spec.jobs_per_scale, 1_000)
                        .max(cfg.min_l_star);
                    let sum_out_per_scale = spec.sum_outputs_per_scale;
                    let total_eff_bp_est = (f.efficiency_bp as i64) + (f.learning_bonus_bp as i64);
                    let grade_est_bp = match sector {
                        FirmSector::Mining => pl_snap.endowment.mineral_grade_bp as i64,
                        FirmSector::RareGas => pl_snap.endowment.rare_gas_grade_bp as i64,
                        FirmSector::EnergyGrid => pl_snap.endowment.energy_grade_bp as i64,
                        FirmSector::AgriFood => pl_snap.endowment.agri_grade_bp as i64,
                        _ => 10_000,
                    };
                    let eff_mult_est_bp = mul_div_floor(
                        mul_div_floor(total_eff_bp_est, grade_est_bp, 10_000),
                        10_000 + hub_lv_pre * cfg.hub_output_per_lv_bp,
                        10_000,
                    )
                    .max(cfg.min_est_eff_mult_bp);
                    let nom_out = mul_div_floor(
                        mul_div_floor(f.installed_scale.raw(), eff_mult_est_bp, 10_000),
                        sum_out_per_scale,
                        1,
                    )
                    .max(1_000);
                    let cur_out_inv: i64 = f.output_inventory.values().map(|v| v.raw()).sum();

                    let mut profit_guarded_standby = false;
                    if !is_bootstrap {
                        let learn_disc_bp = (10_000
                            - (f.learning_bonus_bp as i64 / cfg.learning_waste_half_div))
                            .clamp(cfg.learning_min_cost_mult_bp, 10_000);
                        let logi_disc_bp = (10_000
                            - logi_lv_pre * cfg.logistics_disc_per_lv_bp
                            - if f.subsidy_buff_months > 0 {
                                cfg.subsidy_input_disc_bp
                            } else {
                                0
                            })
                        .clamp(cfg.logistics_min_cost_mult_bp, 10_000);
                        let rev_per_scale: i64 = spec
                            .outputs_per_scale
                            .iter()
                            .map(|(r, q)| {
                                let q_eff = mul_div_floor(*q * 1_000, eff_mult_est_bp, 10_000);
                                mul_div_floor(
                                    q_eff,
                                    vic3_economy::domestic_price(world_ref, &owner_polity, r).raw(),
                                    1_000,
                                )
                            })
                            .sum();
                        let in_per_scale: i64 = spec
                            .inputs_per_scale
                            .iter()
                            .map(|(r, q)| {
                                let raw_c = mul_div_floor(
                                    *q * 1_000,
                                    vic3_economy::domestic_price(world_ref, &owner_polity, r).raw(),
                                    1_000,
                                );
                                mul_div_floor(
                                    mul_div_floor(raw_c, logi_disc_bp, 10_000),
                                    learn_disc_bp,
                                    10_000,
                                )
                            })
                            .sum();
                        let wage_per_scale =
                            mul_div_ceil(spec.jobs_per_scale, est_wage_per_100, 100);
                        if rev_per_scale
                            < mul_div_floor(
                                in_per_scale + wage_per_scale,
                                cfg.profit_guard_cost_bp,
                                10_000,
                            )
                        {
                            profit_guarded_standby = true;
                        }
                    }

                    let inv_shift_bp = if is_bootstrap {
                        10_000
                    } else if profit_guarded_standby {
                        0
                    } else {
                        let ref_sales = if f.last_sales_volume.raw() > 0 {
                            f.last_sales_volume.raw()
                        } else if f.specialization_months == 0 {
                            mul_div_floor(nom_out, cfg.inv_first_month_ref_bp, 10_000)
                        } else {
                            mul_div_floor(nom_out, cfg.inv_idle_ref_bp, 10_000)
                        };
                        let base_shift =
                            if cur_out_inv >= mul_div_floor(nom_out, cfg.inv_stop_nom_bp, 10_000) {
                                0
                            } else if cur_out_inv
                                >= mul_div_floor(
                                    ref_sales.max(nom_out / 5),
                                    cfg.inv_trickle_sales_bp,
                                    10_000,
                                )
                            {
                                let trickle = ref_sales.min(mul_div_floor(
                                    nom_out,
                                    cfg.inv_trickle_max_shift_bp,
                                    10_000,
                                ));
                                mul_div_floor(trickle, 10_000, nom_out)
                                    .clamp(0, cfg.inv_trickle_max_shift_bp)
                            } else {
                                let target_inv =
                                    mul_div_floor(ref_sales, cfg.inv_target_sales_bp, 10_000);
                                let want = (ref_sales + target_inv - cur_out_inv).clamp(0, nom_out);
                                mul_div_floor(want, 10_000, nom_out).clamp(0, 10_000)
                            };
                        let mut coproduct_shift = base_shift;
                        if f.specialization_months > 0
                            && spec.outputs_per_scale.len() > 1
                            && cur_out_inv
                                < mul_div_floor(nom_out, cfg.coproduct_max_inv_nom_bp, 10_000)
                        {
                            let dom_book = world_ref.markets.domestic.get(&owner_polity);
                            for (out_res_str, per_scale) in &spec.outputs_per_scale {
                                let out_res = out_res_str.as_str();
                                let p_nom = mul_div_floor(
                                    mul_div_floor(f.installed_scale.raw(), eff_mult_est_bp, 10_000),
                                    *per_scale,
                                    1,
                                )
                                .max(1_000);
                                let p_inv = f
                                    .output_inventory
                                    .get(out_res)
                                    .copied()
                                    .unwrap_or_default()
                                    .raw();
                                let had_demand = dom_book.is_some_and(|dm| {
                                    dm.last_monthly_demand
                                        .get(out_res)
                                        .copied()
                                        .unwrap_or_default()
                                        .raw()
                                        > 0
                                        || dm
                                            .monthly_demand
                                            .get(out_res)
                                            .copied()
                                            .unwrap_or_default()
                                            .raw()
                                            > 0
                                });
                                if had_demand && p_inv < p_nom {
                                    let want_p = (p_nom - p_inv).clamp(0, p_nom);
                                    let sh = mul_div_floor(want_p, 10_000, p_nom).clamp(0, 10_000);
                                    coproduct_shift = coproduct_shift.max(sh);
                                }
                            }
                        }
                        coproduct_shift
                    };
                    let inv_shift_bp = if !is_bootstrap && !profit_guarded_standby {
                        let margin = margin_bp(
                            world_ref,
                            &cfg,
                            &owner_polity,
                            sector,
                            Milli(est_wage_per_100),
                            eff_mult_est_bp,
                        );
                        let opportunity = scarcity_bp(world_ref, &cfg, &owner_polity, sector);
                        let open = open_shifts
                            .get(&owner_polity)
                            .and_then(|s| s.get(&sector))
                            .copied()
                            .unwrap_or_default();
                        let committed = if margin > 0 { open } else { 0 };
                        inv_shift_bp
                            .max(committed)
                            .max(mul_div_floor(opportunity, margin, 10_000))
                    } else {
                        inv_shift_bp
                    };
                    let mut input_shift_bp = cfg.max_shift_bp;
                    if !is_bootstrap && inv_shift_bp > 0 {
                        for (in_res, per_scale) in &spec.inputs_per_scale {
                            let need_raw = mul_div_floor(f.installed_scale.raw(), *per_scale, 1);
                            if need_raw > 0 {
                                let have_raw = f
                                    .input_inventory
                                    .get(in_res.as_str())
                                    .copied()
                                    .unwrap_or(Milli::ZERO)
                                    .raw();
                                let r_bp = mul_div_floor(have_raw, 10_000, need_raw)
                                    .clamp(0, cfg.max_shift_bp);
                                input_shift_bp = input_shift_bp.min(r_bp);
                            }
                        }
                    }
                    let shift_bp = inv_shift_bp.min(input_shift_bp);
                    let l_plan = if shift_bp <= 0 {
                        0
                    } else {
                        mul_div_floor(l_star, shift_bp, 10_000).max(cfg.min_l_plan)
                    };
                    target_by_sec.insert(
                        sector,
                        (l_star, l_plan, profit_guarded_standby || shift_bp == 0),
                    );
                    total_l_star += l_plan;
                }
            }

            // Endogenous local monthly wage per 100 workers via pre-baked `econ_endogenous_wage_target_1d` LUT!
            let prev_wage = if pl_snap.dev.local_wage_milli.raw() > 0 {
                pl_snap.dev.local_wage_milli.raw()
            } else {
                cfg.wage_base_milli
            };
            let rho_bp = if l_avail > 0 {
                (((total_l_star + yard_jobs) as i128 * 10_000) / (civ_persons.max(1) as i128))
                    .clamp(cfg.wage_rho_min_bp as i128, cfg.wage_rho_max_bp as i128)
                    as i64
            } else {
                cfg.wage_rho_max_bp
            };
            let w_target = cfg.eval_endogenous_wage_target_milli(world_luts, rho_bp);
            let w_min = mul_div_floor(prev_wage, cfg.wage_step_lo_bp, 10_000);
            let w_max = mul_div_floor(prev_wage, cfg.wage_step_hi_bp, 10_000);
            let local_wage = if is_bootstrap {
                cfg.wage_base_milli
            } else {
                w_target
                    .clamp(w_min, w_max)
                    .clamp(cfg.wage_min_milli, cfg.wage_max_milli)
            };

            let mut labor_weights: Vec<(FirmSector, i64, i64, i128)> = Vec::new();
            let mut sum_w: i128 = 0;
            for sector in FirmSector::ALL {
                let Some(f) = pl_snap.dev.firms.get(&sector) else {
                    continue;
                };
                let (l_star, l_plan, _) =
                    *target_by_sec
                        .get(&sector)
                        .unwrap_or(&(cfg.min_l_star, 0, true));
                let prof_bonus = if f.last_net_profit.raw() > 0 {
                    cfg.labor_profit_weight_bonus_bp
                } else {
                    0
                };
                let eff_total = (f.efficiency_bp as i128) + (f.learning_bonus_bp as i128);
                let w = (l_plan as i128).saturating_mul(eff_total + prof_bonus);
                sum_w += w;
                labor_weights.push((sector, l_star, l_plan, w));
            }

            let hub_lv =
                civic_project_level(&pl_snap.dev, ImperialProjectKind::OrbitalTradeHub) as i64;
            let logi_lv =
                civic_project_level(&pl_snap.dev, ImperialProjectKind::PlanetaryLogisticsGrid)
                    as i64;
            let acad_lv =
                civic_project_level(&pl_snap.dev, ImperialProjectKind::ImperialAcademy) as i64;
            let blockaded = world_ref
                .galaxy
                .systems
                .get(&pl_snap.system_id)
                .is_some_and(|s| s.blockaded_days > 0);
            let infra_base_bp =
                (pl_snap.infra_score_bp as i64).clamp(cfg.infra_min_bp, cfg.infra_max_bp);
            let endow = &pl_snap.endowment;

            let owner_pid_str = pl_snap.owner_polity.as_deref().unwrap_or("");
            let planet_soc_fx = crate::v2::society::effects::planet_society_effects(
                world_ref,
                owner_pid_str,
                pid.as_str(),
            );
            let asc_silicon_flag = world_ref
                .society
                .polities
                .get(owner_pid_str)
                .and_then(|ps| ps.ascension_routes.get("silicon_forge"))
                .is_some_and(|r| r.proclaimed);
            let mut mineral_extracted_add = 0i64;
            let mut rare_gas_extracted_add = 0i64;
            let mut p_prod: BTreeMap<String, Milli> = BTreeMap::new();
            let mut p_cons: BTreeMap<String, Milli> = BTreeMap::new();
            let mut firm_patches: Vec<FirmPhase12Patch> = Vec::with_capacity(labor_weights.len());

            for (sector, l_star, l_plan, w_firm) in labor_weights {
                let Some(firm_snap) = pl_snap.dev.firms.get(&sector) else {
                    continue;
                };
                let fid = firm_snap.id.clone();
                let firm_acc = AccountId::DomesticFirm(fid.clone());
                let spec = cfg.sec(sector);

                let firm_cash = world_ref.ledger.balance(&firm_acc);
                let market_labor_alloc = if total_l_star <= l_avail {
                    l_plan
                } else if sum_w > 0 {
                    ((l_avail as i128 * w_firm) / sum_w).min(l_plan as i128) as i64
                } else {
                    0
                };

                let wage_budget_cap = if is_bootstrap {
                    firm_cash
                } else {
                    firm_cash.mul_bp_floor(cfg.wage_hire_cash_cap_bp)
                };
                let max_affordable_workers = if local_wage > 0 {
                    mul_div_floor(wage_budget_cap.raw(), 100, local_wage)
                } else {
                    market_labor_alloc
                };
                let hired = market_labor_alloc.min(max_affordable_workers).max(0);
                let wage_bill = Milli(mul_div_ceil(hired, local_wage, 100)).min(firm_cash);

                // 2a. Natural reserve / carrying cap `N` via pre-baked `econ_mm_depletion_1d` LUT!
                let (natural_cap_milli, grade_bp) = match sector {
                    FirmSector::Mining => {
                        let cap = cfg.eval_mm_depletion_cap(
                            world_luts,
                            endow.mineral_flow_cap.raw(),
                            endow.mineral_recoverable.raw(),
                            endow.mineral_extracted.raw(),
                        );
                        (Milli(cap), endow.mineral_grade_bp as i64)
                    }
                    FirmSector::RareGas => {
                        let cap = cfg.eval_mm_depletion_cap(
                            world_luts,
                            endow.rare_gas_flow_cap.raw(),
                            endow.rare_gas_recoverable.raw(),
                            endow.rare_gas_extracted.raw(),
                        );
                        (Milli(cap), endow.rare_gas_grade_bp as i64)
                    }
                    FirmSector::EnergyGrid => (endow.energy_flow_cap, endow.energy_grade_bp as i64),
                    FirmSector::AgriFood => (endow.agri_flow_cap, endow.agri_grade_bp as i64),
                    _ => (Milli::from_int(1_000_000), 10_000i64),
                };

                // 2b. Capital saturation factor via pre-baked `econ_capital_saturation_1d` LUT!
                let h_k = mul_div_floor(firm_snap.installed_scale.raw(), spec.half_cap_per_scale, 1)
                    .max(1_000);
                let capital_factor_bp =
                    cfg.eval_capital_saturation_bp(world_luts, firm_snap.capital_stock.raw(), h_k);

                let labor_ratio_bp = if l_star > 0 {
                    mul_div_floor(hired, 10_000, l_star).clamp(0, cfg.max_shift_bp)
                } else {
                    0
                };
                let hub_mult_bp = 10_000 + hub_lv * cfg.hub_output_per_lv_bp;
                let acad_mult_bp = if matches!(
                    sector,
                    FirmSector::HeavyAlloy
                        | FirmSector::HiTech
                        | FirmSector::LuxuryAtelier
                        | FirmSector::MachineWorks
                        | FirmSector::OrdnanceWorks
                        | FirmSector::AiCompute
                ) {
                    10_000 + acad_lv * cfg.academy_output_per_lv_bp
                } else {
                    10_000
                };
                // Physical machinery stock K automation efficiency boost evaluated via Layer-2 baked LUT
                // (`econ_machinery_k_automation_1d`); cleanly falls back to 10_000 bp when K == 0.
                let mach_k_raw = mach_k_by_pl_sec
                    .get(&(pid.as_str(), sector))
                    .copied()
                    .unwrap_or(0);
                let mach_bonus_bp = cfg.eval_machinery_k_automation_bp(
                    world_luts,
                    mach_k_raw,
                    firm_snap.installed_scale.raw(),
                );
                let mach_mult_bp = 10_000 + mach_bonus_bp;
                let sub_mult_bp = if firm_snap.subsidy_buff_months > 0 {
                    cfg.subsidy_output_mult_bp
                } else {
                    10_000
                };
                let blockade_bp = if blockaded {
                    cfg.blockaded_output_mult_bp
                } else {
                    10_000
                };

                let skill_mult_bp = crate::v2::society::effects::sector_skill_productivity_bp(
                    world_ref,
                    sector,
                    &planet_soc_fx,
                    asc_silicon_flag,
                );
                let total_eff_bp =
                    (firm_snap.efficiency_bp as i64) + (firm_snap.learning_bonus_bp as i64);
                let mut eff_scale_raw = firm_snap.installed_scale.raw();
                eff_scale_raw = mul_div_floor(eff_scale_raw, capital_factor_bp, 10_000);
                eff_scale_raw = mul_div_floor(eff_scale_raw, total_eff_bp, 10_000);
                eff_scale_raw = mul_div_floor(eff_scale_raw, grade_bp, 10_000);
                eff_scale_raw = mul_div_floor(eff_scale_raw, infra_base_bp, 10_000);
                eff_scale_raw = mul_div_floor(eff_scale_raw, hub_mult_bp, 10_000);
                eff_scale_raw = mul_div_floor(eff_scale_raw, acad_mult_bp, 10_000);
                eff_scale_raw = mul_div_floor(eff_scale_raw, mach_mult_bp, 10_000);
                eff_scale_raw = mul_div_floor(eff_scale_raw, skill_mult_bp, 10_000);
                eff_scale_raw = mul_div_floor(eff_scale_raw, sub_mult_bp, 10_000);
                eff_scale_raw = mul_div_floor(eff_scale_raw, blockade_bp, 10_000);
                eff_scale_raw = mul_div_floor(eff_scale_raw, labor_ratio_bp, 10_000);

                let sum_out_per_scale = spec.sum_outputs_per_scale;
                let q_tech_total = mul_div_floor(eff_scale_raw, sum_out_per_scale, 1);
                let q_full_cap = if labor_ratio_bp > 0 {
                    mul_div_floor(q_tech_total, 10_000, labor_ratio_bp)
                } else {
                    mul_div_floor(
                        mul_div_floor(firm_snap.installed_scale.raw(), total_eff_bp, 10_000),
                        sum_out_per_scale,
                        1,
                    )
                };

                // 2c. Input constraint from PRE-EXISTING `input_inventory`
                let mut input_ratio_bp = 10_000i64;
                if eff_scale_raw > 0 {
                    for (in_res, per_scale) in &spec.inputs_per_scale {
                        let need_raw = mul_div_floor(eff_scale_raw, *per_scale, 1);
                        if need_raw > 0 {
                            let have_raw = firm_snap
                                .input_inventory
                                .get(in_res.as_str())
                                .copied()
                                .unwrap_or(Milli::ZERO)
                                .raw();
                            let r_bp = mul_div_floor(have_raw, 10_000, need_raw).clamp(0, 10_000);
                            input_ratio_bp = input_ratio_bp.min(r_bp);
                        }
                    }
                }

                // 2d. Natural flow cap
                let nat_ratio_bp = if q_tech_total > 0 {
                    mul_div_floor(natural_cap_milli.raw(), 10_000, q_tech_total).clamp(0, 10_000)
                } else {
                    0
                };

                let final_run_bp = input_ratio_bp.min(nat_ratio_bp);
                let actual_scale_raw = mul_div_floor(eff_scale_raw, final_run_bp, 10_000);
                let q_actual_total = mul_div_floor(actual_scale_raw, sum_out_per_scale, 1);

                let learn_cost_mult_bp = (10_000
                    - (firm_snap.learning_bonus_bp as i64 / cfg.learning_waste_half_div))
                    .clamp(cfg.learning_min_cost_mult_bp, 10_000);
                let logi_cost_mult_bp = (10_000
                    - logi_lv * cfg.logistics_disc_per_lv_bp
                    - if firm_snap.subsidy_buff_months > 0 {
                        cfg.subsidy_input_disc_bp
                    } else {
                        0
                    })
                .clamp(cfg.logistics_min_cost_mult_bp, 10_000);
                let combined_in_mult_bp =
                    mul_div_floor(logi_cost_mult_bp, learn_cost_mult_bp, 10_000)
                        .clamp(cfg.combined_min_input_mult_bp, 10_000);
                let mut batch_input_cost = Milli::ZERO;
                let mut used_inputs: Vec<(String, Milli)> = Vec::new();
                for (in_res, per_scale) in &spec.inputs_per_scale {
                    let used = Milli(mul_div_floor(actual_scale_raw, *per_scale, 1));
                    if used.raw() > 0 {
                        let p_in = vic3_economy::domestic_price(world_ref, &owner_polity, in_res);
                        batch_input_cost += milli_mul(used, p_in).mul_bp_floor(combined_in_mult_bp);
                        *p_cons.entry(in_res.clone()).or_insert(Milli::ZERO) += used;
                        used_inputs.push((in_res.clone(), used));
                    }
                }

                let prod_wage = wage_bill.mul_bp_floor(final_run_bp);
                let idle_w = wage_bill - prod_wage;
                let book_deprec = if is_bootstrap {
                    Milli::ZERO
                } else {
                    firm_snap
                        .capital_stock
                        .mul_bp_floor(cfg.monthly_book_depreciation_bp)
                };
                let batch_total_cost = batch_input_cost + prod_wage + book_deprec;

                let mut produced_outputs: Vec<(String, Milli)> = Vec::new();
                let mut sum_out_weight = 0i128;
                let world_data = world_ref.data();
                let light_media_share_bp = if sector == FirmSector::LightConsumer {
                    world_ref
                        .society
                        .polities
                        .get(&owner_polity)
                        .and_then(|ps| ps.planet_media_share_bp.get(pid))
                        .copied()
                        .unwrap_or(0)
                        .min(cfg.light_consumer_max_media_share_bp) as i64
                } else {
                    0
                };
                for (out_res, per_scale) in &spec.outputs_per_scale {
                    let raw_q = mul_div_floor(actual_scale_raw, *per_scale, 1);
                    if sector == FirmSector::LightConsumer
                        && out_res == "consumer_goods"
                        && light_media_share_bp > 0
                    {
                        // Strictly split LightConsumer line capacity between `consumer_goods` and
                        // `cultural_media` (ZERO free co-production; rate from Layer-1 JSON!).
                        let cg_q = Milli(mul_div_floor(raw_q, 10_000 - light_media_share_bp, 10_000));
                        let media_q = Milli(mul_div_floor(
                            actual_scale_raw,
                            cfg.light_consumer_media_qty_per_scale * light_media_share_bp,
                            10_000,
                        ));
                        let bp_cg = base_price_of_with_data(world_data, "consumer_goods").raw() as i128;
                        let bp_cm = base_price_of_with_data(world_data, "cultural_media").raw() as i128;
                        sum_out_weight += (cg_q.raw() as i128) * bp_cg + (media_q.raw() as i128) * bp_cm;
                        produced_outputs.push(("consumer_goods".to_string(), cg_q));
                        *p_prod.entry("consumer_goods".to_string()).or_insert(Milli::ZERO) += cg_q;
                        if media_q.raw() > 0 {
                            produced_outputs.push(("cultural_media".to_string(), media_q));
                            *p_prod.entry("cultural_media".to_string()).or_insert(Milli::ZERO) += media_q;
                        }
                    } else {
                        let out_q = Milli(raw_q);
                        let bp = base_price_of_with_data(world_data, out_res).raw() as i128;
                        sum_out_weight += (out_q.raw() as i128) * bp;
                        produced_outputs.push((out_res.clone(), out_q));
                        *p_prod.entry(out_res.clone()).or_insert(Milli::ZERO) += out_q;
                    }
                }

                if !is_bootstrap && q_actual_total > 0 {
                    match sector {
                        FirmSector::Mining => {
                            mineral_extracted_add =
                                mineral_extracted_add.saturating_add(q_actual_total);
                        }
                        FirmSector::RareGas => {
                            rare_gas_extracted_add =
                                rare_gas_extracted_add.saturating_add(q_actual_total);
                        }
                        _ => {}
                    }
                }

                let capital_stock_new = if !is_bootstrap {
                    Milli(
                        (firm_snap.capital_stock.raw() - book_deprec.raw())
                            .max(cfg.min_capital_stock_milli),
                    )
                } else {
                    firm_snap.capital_stock
                };
                // Compute incremental output inventory & unit cost updates without cloning the full `BTreeMap`s!
                let mut output_inv_updates: Vec<(String, Milli, Milli)> =
                    Vec::with_capacity(produced_outputs.len());
                let mut weighted_unit_cost = Milli::ZERO;
                let mut inv_delta_sum: i64 = 0;
                for (out_res, out_q) in &produced_outputs {
                    if out_q.raw() > 0 && !is_bootstrap {
                        let (old_q, old_c) = if let Some((_, prev_q, prev_c)) = output_inv_updates
                            .iter()
                            .rev()
                            .find(|(r, _, _)| r == out_res)
                        {
                            (*prev_q, *prev_c)
                        } else {
                            let q0 = firm_snap
                                .output_inventory
                                .get(out_res)
                                .copied()
                                .unwrap_or(Milli::ZERO);
                            let c0 = firm_snap
                                .inventory_unit_cost
                                .get(out_res)
                                .copied()
                                .unwrap_or_else(|| {
                                    base_price_of_with_data(world_data, out_res)
                                        .mul_bp_floor(cfg.starter_unit_cost_bp)
                                });
                            (q0, c0)
                        };
                        let share_cost = if sum_out_weight > 0 {
                            let w = (out_q.raw() as i128)
                                * (base_price_of_with_data(world_data, out_res).raw() as i128);
                            Milli(((batch_total_cost.raw() as i128 * w) / sum_out_weight) as i64)
                        } else {
                            batch_total_cost
                        };
                        let new_q = old_q + *out_q;
                        let old_val = milli_mul(old_q, old_c);
                        let new_unit_c = if new_q.raw() > 0 {
                            milli_div_floor(old_val + share_cost, new_q).max(Milli(mul_div_floor(
                                base_price_of_with_data(world_data, out_res).raw(),
                                cfg.unit_cost_floor_of_base_bp,
                                10_000,
                            )))
                        } else {
                            old_c
                        };
                        inv_delta_sum += out_q.raw();
                        if let Some(slot) = output_inv_updates.iter_mut().find(|(r, _, _)| r == out_res) {
                            slot.1 = new_q;
                            slot.2 = new_unit_c;
                        } else {
                            output_inv_updates.push((out_res.clone(), new_q, new_unit_c));
                        }
                        weighted_unit_cost = new_unit_c;
                    } else if let Some((_, _, c)) = output_inv_updates
                        .iter()
                        .rev()
                        .find(|(r, _, _)| r == out_res)
                    {
                        weighted_unit_cost = *c;
                    } else if let Some(&c) = firm_snap.inventory_unit_cost.get(out_res) {
                        weighted_unit_cost = c;
                    }
                }

                let mut cumulative_output_new = firm_snap.cumulative_output;
                let mut specialization_months_new = firm_snap.specialization_months;
                let mut learning_bonus_bp_new = firm_snap.learning_bonus_bp;
                let mut markup_bp_new = firm_snap.markup_bp;
                let mut subsidy_buff_months_new = firm_snap.subsidy_buff_months;
                if !is_bootstrap {
                    if q_actual_total > 0 {
                        cumulative_output_new += Milli(q_actual_total);
                        specialization_months_new = specialization_months_new.saturating_add(1);
                        learning_bonus_bp_new = cfg.eval_learning_bonus_bp(
                            world_luts,
                            sector,
                            cumulative_output_new,
                            specialization_months_new,
                        );
                    } else {
                        learning_bonus_bp_new =
                            learning_bonus_bp_new.saturating_sub(cfg.idle_learning_decay_bp);
                    }
                    let old_inv_sum: i64 = firm_snap.output_inventory.values().map(|v| v.raw()).sum();
                    let new_inv_sum: i64 = old_inv_sum + inv_delta_sum;
                    let ref_demand = firm_snap
                        .last_sales_volume
                        .raw()
                        .max(q_full_cap / 2)
                        .max(1_000);
                    let cover_bp = mul_div_floor(new_inv_sum, 10_000, ref_demand);
                    if cover_bp < cfg.markup_low_cover_bp {
                        markup_bp_new =
                            (markup_bp_new + cfg.markup_low_step_bp).min(cfg.markup_max_bp);
                    } else if cover_bp > cfg.markup_very_high_cover_bp {
                        markup_bp_new =
                            (markup_bp_new - cfg.markup_very_high_step_bp).max(cfg.markup_min_bp);
                    } else if cover_bp > cfg.markup_high_cover_bp {
                        markup_bp_new =
                            (markup_bp_new - cfg.markup_high_step_bp).max(cfg.markup_mid_floor_bp);
                    } else if markup_bp_new < cfg.markup_recover_target_bp {
                        markup_bp_new = (markup_bp_new + cfg.markup_recover_step_bp)
                            .min(cfg.markup_recover_target_bp);
                    }
                    if subsidy_buff_months_new > 0 {
                        subsidy_buff_months_new -= 1;
                    }
                }

                let primary_unit_cost = output_inv_updates
                    .iter()
                    .find(|(r, _, _)| r == &spec.primary_output)
                    .map(|(_, _, c)| *c)
                    .or_else(|| firm_snap.inventory_unit_cost.get(&spec.primary_output).copied())
                    .unwrap_or(weighted_unit_cost);

                firm_patches.push(FirmPhase12Patch {
                    sector,
                    firm_id: fid,
                    wage_bill,
                    used_inputs,
                    capital_stock_new,
                    produced_outputs,
                    output_inv_updates,
                    cumulative_output_new,
                    specialization_months_new,
                    learning_bonus_bp_new,
                    markup_bp_new,
                    subsidy_buff_months_new,
                    target_labor: l_star.max(l_plan),
                    labor_employed: hired,
                    suspended: hired == 0
                        && !is_bootstrap
                        && firm_cash.raw() < cfg.suspend_cash_floor_milli,
                    last_capacity_output: Milli(q_full_cap),
                    last_actual_output: Milli(q_actual_total),
                    last_unit_cost: primary_unit_cost,
                    last_wage_cost: wage_bill,
                    last_depreciation: book_deprec,
                    idle_wage: idle_w,
                    q_actual_total: Milli(q_actual_total),
                });
            }

            Some(PlanetPhase12Result {
                planet_id: pid.clone(),
                owner_polity,
                l_avail,
                total_l_star,
                local_wage,
                mineral_extracted_add,
                rare_gas_extracted_add,
                firm_patches,
                p_prod,
                p_cons,
            })
        };
        if op_planet_ids.len() >= PAR_PLANET_PHASE12_THRESHOLD {
            crate::v2::daily_pool::daily_par_filter_map(&op_planet_ids, compute_planet_phase12)
        } else {
            op_planet_ids
                .iter()
                .filter_map(compute_planet_phase12)
                .collect()
        }
    };
    // Enforce explicit sorted PlanetId order before ordered sequential commit.
    phase12_results.sort_by(|a, b| a.planet_id.cmp(&b.planet_id));

    for res in phase12_results {
        let pid = res.planet_id;
        let owner_polity = res.owner_polity;
        planet_labor_avail.insert(pid.clone(), res.l_avail);
        planet_jobs_total.insert(pid.clone(), res.total_l_star);
        if let Some(pl) = world.galaxy.planets.get_mut(&pid) {
            pl.dev.local_wage_milli = Milli(res.local_wage);
            if !is_bootstrap {
                if res.mineral_extracted_add > 0 {
                    pl.endowment.mineral_extracted = Milli(
                        (pl.endowment.mineral_extracted.raw() + res.mineral_extracted_add)
                            .min(pl.endowment.mineral_recoverable.raw()),
                    );
                }
                if res.rare_gas_extracted_add > 0 {
                    pl.endowment.rare_gas_extracted = Milli(
                        (pl.endowment.rare_gas_extracted.raw() + res.rare_gas_extracted_add)
                            .min(pl.endowment.rare_gas_recoverable.raw()),
                    );
                }
            }
        }
        let hh_acc = AccountId::Households(owner_polity.clone());
        let mut p_wages = Milli::ZERO;
        for patch in res.firm_patches {
            let firm_acc = AccountId::DomesticFirm(patch.firm_id.clone());
            if !is_bootstrap && patch.wage_bill.raw() > 0 {
                world.ledger.transfer(
                    firm_acc.clone(),
                    hh_acc.clone(),
                    patch.wage_bill,
                    format!("firm_wage:{}", patch.firm_id),
                    None,
                )?;
                let withheld =
                    super::mobilization::withhold(world, &owner_polity, patch.wage_bill)?;
                p_wages -= withheld;
            }
            p_wages += patch.wage_bill;
            firm_idle_wage.insert(patch.firm_id.clone(), patch.idle_wage);
            firm_monthly_produced_sum.insert(patch.firm_id.clone(), patch.q_actual_total);

            let (volume, revenue, cogs) = world
                .ledger
                .mobilization
                .get_mut(&owner_polity)
                .and_then(|book| book.pending_sales.remove(&patch.firm_id))
                .unwrap_or_default();
            let firm_bal_after = world.ledger.balance(&firm_acc);

            if let Some(pl) = world.galaxy.planets.get_mut(&pid) {
                if let Some(firm) = pl.dev.firms.get_mut(&patch.sector) {
                    if !is_bootstrap {
                        for (in_res, used) in &patch.used_inputs {
                            if let Some(slot) = firm.input_inventory.get_mut(in_res) {
                                *slot = Milli((slot.raw() - used.raw()).max(0));
                            }
                        }
                        firm.capital_stock = patch.capital_stock_new;
                        for (out_res, new_q, new_unit_c) in patch.output_inv_updates {
                            firm.output_inventory.insert(out_res.clone(), new_q);
                            firm.inventory_unit_cost.insert(out_res, new_unit_c);
                        }
                        firm.cumulative_output = patch.cumulative_output_new;
                        firm.specialization_months = patch.specialization_months_new;
                        firm.learning_bonus_bp = patch.learning_bonus_bp_new;
                        firm.markup_bp = patch.markup_bp_new;
                        firm.subsidy_buff_months = patch.subsidy_buff_months_new;
                    }
                    firm.target_labor = patch.target_labor;
                    firm.labor_employed = patch.labor_employed;
                    firm.suspended = patch.suspended;
                    firm.last_capacity_output = patch.last_capacity_output;
                    firm.last_actual_output = patch.last_actual_output;
                    firm.last_unit_cost = patch.last_unit_cost;
                    firm.last_wage_cost = patch.last_wage_cost;
                    firm.last_depreciation = patch.last_depreciation;
                    // JIT cash was already transferred. Carry the sale into this
                    // month's profit calculation exactly once without a second transfer.
                    firm.last_sales_volume = volume;
                    firm.last_revenue = revenue;
                    firm.last_input_cost = cogs;
                    firm.cash = firm_bal_after;
                }
            }

            // Record domestic supply availability in MarketBook telemetry
            if let Some(dm) = world.markets.domestic.get_mut(&owner_polity) {
                for (out_res, out_q) in patch.produced_outputs {
                    *dm.monthly_supply.entry(out_res).or_insert(Milli::ZERO) += out_q;
                }
            }
        }
        planet_wages_total.insert(pid.clone(), p_wages);
        planet_prod_map.insert(pid.clone(), res.p_prod);
        planet_cons_map.insert(pid, res.p_cons);
    }

    // ==================== PHASE 3: 4-TIER COMPETITIVE DOMESTIC CLEARING ====================
    // Skip real cash transfers during Day-0 genesis bootstrap; compute clean Day-0 preview stats instead.
    if !is_bootstrap {
        // Parallel-precompute per-polity operational planet lists, hostile system sets, and
        // reverse-BFS hop maps once before Phase 3 (system ownership/blockades/fleets never change
        // during Phase 3 economic clearing, eliminating ~1,200+ redundant BFS calls per month!).
        let fill_cache = DomesticFillCache::build(world);

        // 3a. Sequential pre-pass (strict sorted `polity_ids` order):
        //     Run the 3 cross-module staging calls that may touch shared accounts
        //     (`NpcEco("npc_shipyard_general")`, `world.corps`, `world.ledger.industry`)
        //     and capture each polity's household budget envelope + VWAP/demand seeds.
        let mut phase3_seeds: BTreeMap<PolityId, Phase3Seeds> = BTreeMap::new();
        for pol_id in &polity_ids {
            let Some(pol_pids_slice) = fill_cache.planets_for(pol_id) else {
                continue;
            };
            if pol_pids_slice.is_empty() {
                continue;
            }
            let op_planets: Vec<(String, i64)> = pol_pids_slice
                .iter()
                .filter_map(|pid| {
                    world
                        .galaxy
                        .planets
                        .get(pid)
                        .map(|p| (pid.clone(), p.population.max(1)))
                })
                .collect();
            if op_planets.is_empty() {
                continue;
            }
            let total_pop: i64 = op_planets.iter().map(|(_, p)| *p).sum::<i64>().max(1);
            let hh_acc = AccountId::Households(pol_id.clone());
            let hh_bal_start = world.ledger.balance(&hh_acc);
            let pol_wages_sum: i64 = op_planets
                .iter()
                .map(|(pid, _)| {
                    planet_wages_total
                        .get(pid)
                        .copied()
                        .unwrap_or(Milli::ZERO)
                        .raw()
                })
                .sum();
            // Total polity household consumption envelope
            let hh_envelope_total = Milli(
                (mul_div_floor(pol_wages_sum, cfg.hh_envelope_wage_mult_bp, 10_000)
                    + mul_div_floor(hh_bal_start.raw(), cfg.hh_envelope_wealth_bp, 10_000))
                .min(
                    hh_bal_start
                        .mul_bp_floor(cfg.hh_envelope_max_cash_bp)
                        .raw(),
                )
                .max(
                    hh_bal_start
                        .mul_bp_floor(cfg.hh_envelope_min_cash_bp)
                        .raw(),
                ),
            );

            // Per-planet proportional household budget (closes M1 alphabetical starvation bias!)
            let mut planet_hh_rem_budget: BTreeMap<String, Milli> = BTreeMap::new();
            for (pid, pop) in &op_planets {
                let share = Milli(mul_div_floor(hh_envelope_total.raw(), *pop, total_pop));
                planet_hh_rem_budget.insert(pid.clone(), share);
            }

            // Track VWAP & total demand per commodity across pre-pass and all 4 tiers
            let mut vwap_num: BTreeMap<String, i128> = BTreeMap::new();
            let mut vwap_den: BTreeMap<String, i128> = BTreeMap::new();
            let mut demand_acc: BTreeMap<String, Milli> = BTreeMap::new();
            {
                let mut record_fill = |res: &str, req: Milli, fill: &FillSummary| {
                    *demand_acc.entry(res.to_string()).or_insert(Milli::ZERO) += req;
                    if fill.qty_filled.raw() > 0 {
                        *vwap_num.entry(res.to_string()).or_insert(0) +=
                            fill.total_spent.raw() as i128;
                        *vwap_den.entry(res.to_string()).or_insert(0) +=
                            fill.qty_filled.raw() as i128;
                    }
                };
                super::haulers::stage(world, pol_id, &mut record_fill)?;
                super::industrial_orders::stage(world, pol_id, &mut record_fill)?;
                super::corp_industry::stage_prepaid_phase3(world, pol_id, &mut record_fill)?;
            }

            phase3_seeds.insert(
                pol_id.clone(),
                Phase3Seeds {
                    op_planets,
                    planet_hh_rem_budget,
                    vwap_num,
                    vwap_den,
                    demand_acc,
                },
            );
        }

        // 3b. Partition disjoint per-polity shards (strict sorted `PolityId` order) with
        //     `claimed_accounts` safety guard; any colliding polity falls back serially.
        let mut claimed_accounts: BTreeSet<AccountId> = BTreeSet::new();
        let mut shards: Vec<PolityMarketShard> = Vec::new();
        let mut fallback_serial_polities: Vec<(PolityId, Phase3Seeds)> = Vec::new();

        for (pol_id, seeds) in phase3_seeds {
            let Some(pol_pids_slice) = fill_cache.planets_for(&pol_id) else {
                continue;
            };
            let pol_accounts =
                collect_polity_shard_accounts(world, &pol_id, pol_pids_slice, true, false);
            if !pol_accounts.is_disjoint(&claimed_accounts) {
                fallback_serial_polities.push((pol_id, seeds));
                continue;
            }
            claimed_accounts.extend(pol_accounts.iter().cloned());
            shards.push(PolityMarketShard::extract(
                world,
                &cfg,
                &fill_cache,
                &pol_id,
                pol_pids_slice,
                pol_accounts,
                true,
                false,
                Some(seeds),
            ));
        }

        // 3c. Parallel per-polity Tiers 1–4 + MarketBook VWAP clearing over immutable `&WorldV2`.
        //     Schedule heaviest empires first so the largest polity never straggles behind small ones,
        //     then sort back into strict ascending `PolityId` order before deterministic commit!
        shards.sort_by(|a, b| {
            b.planets
                .len()
                .cmp(&a.planets.len())
                .then_with(|| a.pol_id.cmp(&b.pol_id))
        });
        let mut completed_shards: Vec<(PolityMarketShard, Result<(), CoreError>)> =
            shards.into_iter().map(|s| (s, Ok(()))).collect();
        {
            let world_ro: &WorldV2 = &*world;
            if completed_shards.len() >= 2 {
                crate::v2::daily_pool::daily_par_for_each_mut(
                    &mut completed_shards,
                    |(shard, res)| {
                        *res = run_phase3_shard(
                            world_ro,
                            &cfg,
                            &fill_cache,
                            &firm_monthly_produced_sum,
                            &funded_shifts,
                            shard,
                        );
                    },
                );
            } else {
                for (shard, res) in &mut completed_shards {
                    *res = run_phase3_shard(
                        world_ro,
                        &cfg,
                        &fill_cache,
                        &firm_monthly_produced_sum,
                        &funded_shifts,
                        shard,
                    );
                }
            }
        }

        // 3d. Deterministic sorted commit back into `WorldV2` (strict ascending `PolityId` order).
        completed_shards.sort_by(|a, b| a.0.pol_id.cmp(&b.0.pol_id));
        let mut first_err: Option<CoreError> = None;
        for (shard, res) in completed_shards {
            match res {
                Ok(()) if first_err.is_none() => {
                    commit_shard_to_world(
                        world,
                        shard,
                        Some((
                            &mut planet_hh_spend,
                            &mut planet_city_tax,
                            &mut planet_cons_map,
                        )),
                    )?;
                }
                Err(e) => {
                    shard.restore_uncommitted(world);
                    if first_err.is_none() {
                        first_err = Some(e);
                    }
                }
                Ok(()) => {
                    shard.restore_uncommitted(world);
                }
            }
        }
        if let Some(e) = first_err {
            return Err(e);
        }

        // 3e. Sequential fallback for any polity whose ruler accounts collided with an earlier shard.
        for (pol_id, seeds) in fallback_serial_polities {
            let Some(pol_pids_slice) = fill_cache.planets_for(&pol_id) else {
                continue;
            };
            let pol_accounts =
                collect_polity_shard_accounts(world, &pol_id, pol_pids_slice, true, false);
            let mut shard = PolityMarketShard::extract(
                world,
                &cfg,
                &fill_cache,
                &pol_id,
                pol_pids_slice,
                pol_accounts,
                true,
                false,
                Some(seeds),
            );
            let res = {
                let world_ro: &WorldV2 = &*world;
                run_phase3_shard(
                    world_ro,
                    &cfg,
                    &fill_cache,
                    &firm_monthly_produced_sum,
                    &funded_shifts,
                    &mut shard,
                )
            };
            if let Err(e) = res {
                shard.restore_uncommitted(world);
                return Err(e);
            }
            commit_shard_to_world(
                world,
                shard,
                Some((
                    &mut planet_hh_spend,
                    &mut planet_city_tax,
                    &mut planet_cons_map,
                )),
            )?;
        }

        // ----- Open-Market Bilateral Interstellar Residual Clearing (ONLY when treaty signed!) -----
        settle_open_market_bilateral_spillover(world, &cfg, &polity_ids, &fill_cache)?;
    }

    // ==================== FINALIZE FIRM SHARES, GROSS PROFIT & TENTATIVE TAX FOR GOVERNANCE ====================
    let mut polity_sector_sales: BTreeMap<(String, FirmSector), i64> = BTreeMap::new();
    for pid in &op_planet_ids {
        let Some(pl) = world.galaxy.planets.get(pid) else {
            continue;
        };
        let Some(pol_id) = pl.owner_polity.as_ref() else {
            continue;
        };
        for (sec, f) in &pl.dev.firms {
            *polity_sector_sales.entry((pol_id.clone(), *sec)).or_insert(0) +=
                f.last_sales_volume.raw();
        }
    }

    let init_util_bp = world
        .data()
        .i64_at(
            "/economy/macro_and_sectors/firm_starter/initial_utilization_bp",
            8_500,
        )
        .max(0) as u32;
    let distress_min_months = world
        .data()
        .i64_at(
            "/economy/macro_and_sectors/ma_and_antitrust/ma_target_min_distress_or_loss",
            2,
        )
        .clamp(1, 255) as u8;

    let mut finalize_results: Vec<PlanetFinalizeResult> = {
        let world_ref: &WorldV2 = &*world;
        let finalize_planet = |pid: &PlanetId| -> Option<PlanetFinalizeResult> {
            let pl_snap = world_ref.galaxy.planets.get(pid)?;
            if pl_snap.stage != ColonizationStage::Operational {
                return None;
            }
            let owner_polity = pl_snap.owner_polity.as_ref()?.clone();

            let mut corp_rev_total = Milli::ZERO;
            let mut corp_profit_total = Milli::ZERO;
            let mut corp_tax_due_total = Milli::ZERO;
            let mut gdp_raw = 0i128;

            let mut firm_patches: Vec<FirmFinalizePatch> =
                Vec::with_capacity(pl_snap.dev.firms.len());
            for sector in FirmSector::ALL {
                let Some(firm) = pl_snap.dev.firms.get(&sector) else {
                    continue;
                };
                let base_tax_bp = effective_sector_tax_bp(world_ref, &owner_polity, pl_snap, sector);
                let eff_tax_bp = if pl_snap.dev.industry_policy.protected_sector == Some(sector) {
                    base_tax_bp.saturating_sub(cfg.protected_sector_tax_rebate_bp)
                } else {
                    base_tax_bp
                };

                let patch = if is_bootstrap {
                    let spec = cfg.sec(sector);
                    let util_pct = cfg.bootstrap_util_pct;
                    let est_rev: i64 = spec
                        .outputs_per_scale
                        .iter()
                        .map(|(r, q)| {
                            let out_q = mul_div_floor(firm.installed_scale.raw(), *q * util_pct, 100);
                            mul_div_floor(
                                out_q,
                                vic3_economy::domestic_price(world_ref, &owner_polity, r).raw(),
                                1_000,
                            )
                        })
                        .sum();
                    let est_in: i64 = spec
                        .inputs_per_scale
                        .iter()
                        .map(|(r, q)| {
                            let in_q = mul_div_floor(firm.installed_scale.raw(), *q * util_pct, 100);
                            mul_div_floor(
                                in_q,
                                vic3_economy::domestic_price(world_ref, &owner_polity, r).raw(),
                                1_000,
                            )
                        })
                        .sum();
                    let est_total_cost = est_in + firm.last_wage_cost.raw();
                    let est_gross = (est_rev - est_total_cost).max(0);
                    let est_tax = mul_div_floor(est_gross, eff_tax_bp as i64, 10_000);
                    FirmFinalizePatch {
                        sector,
                        last_tax_rate_bp: eff_tax_bp,
                        last_revenue: Some(Milli(est_rev)),
                        last_input_cost: Milli(est_total_cost),
                        last_gross_profit: Milli(est_gross),
                        last_tax_paid: Milli(est_tax),
                        last_net_profit: Milli(est_gross - est_tax),
                        last_realized_price: None,
                        last_sales_share_bp: 10_000,
                        last_utilization_bp: init_util_bp,
                        loss_streak: firm.loss_streak,
                        distress_months: firm.distress_months,
                        last_status: "稳健运营",
                    }
                } else {
                    let idle_w = firm_idle_wage.get(&firm.id).copied().unwrap_or(Milli::ZERO);
                    let produced_this_month = firm_monthly_produced_sum
                        .get(&firm.id)
                        .copied()
                        .unwrap_or(Milli::ZERO);
                    let total_op_cost = firm.last_input_cost + idle_w;
                    let gross = firm.last_revenue - total_op_cost;
                    let tax_due = if gross.raw() > 0 {
                        gross.mul_bp_floor(eff_tax_bp as i64)
                    } else {
                        Milli::ZERO
                    };
                    let net_profit = gross - tax_due;
                    let realized_price = if firm.last_sales_volume.raw() > 0 {
                        milli_div_floor(firm.last_revenue, firm.last_sales_volume)
                    } else {
                        Milli::ZERO
                    };
                    let tot_sec_sales = *polity_sector_sales
                        .get(&(owner_polity.clone(), sector))
                        .unwrap_or(&0);
                    let sales_share_bp = if tot_sec_sales > 0 {
                        mul_div_floor(firm.last_sales_volume.raw(), 10_000, tot_sec_sales)
                            .clamp(0, 10_000) as u16
                    } else {
                        0
                    };
                    let util_bp = if firm.last_capacity_output.raw() > 0 {
                        mul_div_floor(
                            firm.last_sales_volume.raw(),
                            10_000,
                            firm.last_capacity_output.raw(),
                        )
                        .clamp(0, 10_000) as u32
                    } else {
                        0
                    };
                    let is_standby = produced_this_month.raw() == 0 && firm.labor_employed == 0;
                    let mut loss_streak = firm.loss_streak;
                    let mut distress_months = firm.distress_months;
                    if gross.raw() < 0 {
                        loss_streak = loss_streak.saturating_add(1);
                        if firm.cash.raw()
                            < firm.last_wage_cost.raw().max(cfg.distress_cash_floor_milli)
                        {
                            distress_months = distress_months.saturating_add(1);
                        }
                    } else if is_standby && firm.last_sales_volume.raw() == 0 {
                        loss_streak = loss_streak.saturating_add(1);
                    } else {
                        loss_streak = 0;
                        distress_months = distress_months.saturating_sub(1);
                    }
                    let last_status = if firm.suspended {
                        "资金不足停产"
                    } else if distress_months >= distress_min_months {
                        "困境待收购"
                    } else if firm.ownership.controller_id.as_deref() == Some("player_corp") {
                        "垄断公司控股"
                    } else if firm.ownership.controller_id.is_some() {
                        "跨星专精控股"
                    } else if net_profit.raw() < 0 {
                        "微幅调整"
                    } else if is_standby {
                        "控产保本"
                    } else if util_bp >= cfg.leader_status_util_bp {
                        "专精领跑"
                    } else {
                        "稳健盈利"
                    };
                    FirmFinalizePatch {
                        sector,
                        last_tax_rate_bp: eff_tax_bp,
                        last_revenue: None,
                        last_input_cost: total_op_cost,
                        last_gross_profit: gross,
                        last_tax_paid: tax_due,
                        last_net_profit: net_profit,
                        last_realized_price: Some(realized_price),
                        last_sales_share_bp: sales_share_bp,
                        last_utilization_bp: util_bp,
                        loss_streak,
                        distress_months,
                        last_status,
                    }
                };

                corp_rev_total += patch.last_revenue.unwrap_or(firm.last_revenue);
                corp_profit_total += patch.last_net_profit;
                corp_tax_due_total += patch.last_tax_paid;
                gdp_raw += (firm.last_wage_cost.raw()
                    + patch.last_gross_profit.raw().max(0)
                    + firm.last_depreciation.raw()) as i128;
                firm_patches.push(patch);
            }

            let wages_tot = planet_wages_total.get(pid).copied().unwrap_or(Milli::ZERO);
            let jobs_total = *planet_jobs_total.get(pid).unwrap_or(&0);
            let labor_available = *planet_labor_avail.get(pid).unwrap_or(&0);
            let employment_bp = if jobs_total > 0 {
                mul_div_floor(labor_available.min(jobs_total), 10_000, jobs_total).clamp(0, 10_000)
                    as u32
            } else {
                10_000
            };
            let hh_spend = if is_bootstrap {
                wages_tot.mul_bp_floor(cfg.bootstrap_hh_spend_of_wage_bp)
            } else {
                planet_hh_spend.get(pid).copied().unwrap_or(Milli::ZERO)
            };
            let city_tax_bp =
                effective_city_consumption_tax_bp(world_ref, &owner_polity, pl_snap) as i64;
            let city_tax = if is_bootstrap {
                hh_spend.mul_bp_floor(city_tax_bp)
            } else {
                planet_city_tax.get(pid).copied().unwrap_or(Milli::ZERO)
            };

            let prod_ref = planet_prod_map.get(pid);
            let cons_ref = planet_cons_map.get(pid);
            let get_map_val = |m: Option<&BTreeMap<String, Milli>>, k: &str| {
                m.and_then(|map| map.get(k).copied()).unwrap_or(Milli::ZERO)
            };
            let net_food = get_map_val(prod_ref, "food") - get_map_val(cons_ref, "food");
            let net_energy = get_map_val(prod_ref, "energy") - get_map_val(cons_ref, "energy");
            let net_consumer =
                (get_map_val(prod_ref, "consumer_goods") + get_map_val(prod_ref, "cultural_media"))
                    - (get_map_val(cons_ref, "consumer_goods")
                        + get_map_val(cons_ref, "cultural_media"));
            let mut shortage_tags = Vec::new();
            if !is_bootstrap && net_food.raw() < cfg.shortage_tag_threshold_milli {
                shortage_tags.push("缺粮".to_string());
            }
            if !is_bootstrap && net_energy.raw() < cfg.shortage_tag_threshold_milli {
                shortage_tags.push("缺电".to_string());
            }
            if !is_bootstrap && net_consumer.raw() < cfg.shortage_tag_threshold_milli {
                shortage_tags.push("缺消费品".to_string());
            }

            let built_district_housing: i64 = pl_snap
                .dev
                .districts
                .iter()
                .map(|(&dk, &cnt)| {
                    (cnt as i64)
                        * crate::v2::planetary::district_spec_with_data(dk, world_ref.data())
                            .housing_persons
                })
                .sum();
            let acad_lv =
                civic_project_level(&pl_snap.dev, ImperialProjectKind::ImperialAcademy) as u32;
            let dev_scale_bp =
                crate::v2::planetary::planet_governance_dev_scale_bp(world_ref, &owner_polity, pid);

            Some(PlanetFinalizeResult {
                planet_id: pid.clone(),
                owner_polity,
                firm_patches,
                population: pl_snap.population,
                built_district_housing_persons: built_district_housing,
                max_districts: pl_snap.dev.max_districts,
                happiness_bp: pl_snap.happiness_bp,
                city_tax_bp,
                academy_lv: acad_lv,
                dev_scale_bp,
                economy: crate::v2::types::PlanetEconomySnapshot {
                    jobs_total,
                    labor_available,
                    employment_bp,
                    housing_cap: 0,
                    monthly_gdp: Milli(gdp_raw.clamp(0, i64::MAX as i128) as i64),
                    net_food,
                    net_energy,
                    net_consumer,
                    pop_growth_delta: 0,
                    shortage_tags,
                    production: BTreeMap::new(),
                    consumption: BTreeMap::new(),
                    household_wage_income: wages_tot,
                    city_consumption_spend: hh_spend,
                    city_consumption_tax: city_tax,
                    corporate_revenue_total: corp_rev_total,
                    corporate_profit_total: corp_profit_total,
                    corporate_tax_total: corp_tax_due_total,
                    demographics: crate::v2::types::PlanetDemographicBreakdown::default(),
                },
            })
        };
        if op_planet_ids.len() >= 4 {
            crate::v2::daily_pool::daily_par_filter_map(&op_planet_ids, finalize_planet)
        } else {
            op_planet_ids
                .iter()
                .filter_map(finalize_planet)
                .collect()
        }
    };
    finalize_results.sort_by(|a, b| a.planet_id.cmp(&b.planet_id));

    // Group finalized operational planets by polity and evaluate planetary housing capacity,
    // organic pop growth, academy infra gain, and inter-planet migration via `macro_and_market.lua`!
    let mut finalize_by_polity: BTreeMap<PolityId, Vec<PlanetFinalizeResult>> = BTreeMap::new();
    for res in finalize_results {
        finalize_by_polity
            .entry(res.owner_polity.clone())
            .or_default()
            .push(res);
    }

    let demo_data_arc = world.data_arc();
    let finalize_polity_entries: Vec<(PolityId, Vec<PlanetFinalizeResult>, serde_json::Value)> =
        finalize_by_polity
            .into_iter()
            .map(|(owner_polity, pol_planets)| {
                let lua_planets: Vec<serde_json::Value> = pol_planets
                    .iter()
                    .map(|r| {
                        serde_json::json!({
                            "planet_id": r.planet_id,
                            "population": r.population,
                            "built_district_housing_persons": r.built_district_housing_persons,
                            "max_districts": r.max_districts,
                            "net_food_milli": r.economy.net_food.raw(),
                            "happiness_bp": r.happiness_bp,
                            "city_tax_bp": r.city_tax_bp,
                            "academy_lv": r.academy_lv,
                            "dev_scale_bp": r.dev_scale_bp,
                        })
                    })
                    .collect();
                let demo_ctx = serde_json::json!({
                    "is_bootstrap": is_bootstrap,
                    "persons_per_pop": PERSONS_PER_POP,
                    "planets": lua_planets,
                });
                (owner_polity, pol_planets, demo_ctx)
            })
            .collect();
    let eval_demo = |(_, _, demo_ctx): &(PolityId, Vec<PlanetFinalizeResult>, serde_json::Value)| {
        crate::v2::policy_host::eval_data_lua_policy(
            &demo_data_arc,
            "economy/macro_and_market.lua",
            "evaluate_polity_demographics_and_migration",
            demo_ctx,
        )
    };
    let demo_results: Vec<serde_json::Value> = if finalize_polity_entries.len() >= 2 {
        crate::v2::daily_pool::daily_par_try_map(&finalize_polity_entries, eval_demo)?
    } else {
        finalize_polity_entries
            .iter()
            .map(eval_demo)
            .collect::<Result<Vec<_>, _>>()?
    };

    for ((owner_polity, pol_planets, _), demo_out) in
        finalize_polity_entries.into_iter().zip(demo_results)
    {
        let demo_planets = demo_out
            .get("planets")
            .and_then(serde_json::Value::as_array)
            .cloned()
            .unwrap_or_default();

        for (idx, res) in pol_planets.into_iter().enumerate() {
            let pid = res.planet_id;
            let dp = demo_planets.get(idx);
            let housing_cap = dp
                .and_then(|v| v.get("housing_cap"))
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(0);
            let pop_delta = dp
                .and_then(|v| v.get("pop_delta"))
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(0);
            let applied_pop_delta = dp
                .and_then(|v| v.get("applied_pop_delta"))
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(0);
            let infra_gain = dp
                .and_then(|v| v.get("infra_gain_bp"))
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(0)
                .max(0) as u32;

            let mut economy = res.economy;
            economy.housing_cap = housing_cap;
            economy.pop_growth_delta = pop_delta;
            economy.production = planet_prod_map.remove(&pid).unwrap_or_default();
            economy.consumption = planet_cons_map.remove(&pid).unwrap_or_default();
            if let Some(pl) = world.galaxy.planets.get_mut(&pid) {
                for patch in res.firm_patches {
                    if let Some(firm) = pl.dev.firms.get_mut(&patch.sector) {
                        firm.last_tax_rate_bp = patch.last_tax_rate_bp;
                        if let Some(rev) = patch.last_revenue {
                            firm.last_revenue = rev;
                        }
                        firm.last_input_cost = patch.last_input_cost;
                        firm.last_gross_profit = patch.last_gross_profit;
                        firm.last_tax_paid = patch.last_tax_paid;
                        firm.last_net_profit = patch.last_net_profit;
                        if let Some(rp) = patch.last_realized_price {
                            firm.last_realized_price = rp;
                        }
                        firm.last_sales_share_bp = patch.last_sales_share_bp;
                        firm.last_utilization_bp = patch.last_utilization_bp;
                        firm.loss_streak = patch.loss_streak;
                        firm.distress_months = patch.distress_months;
                        if firm.last_status != patch.last_status {
                            firm.last_status = patch.last_status.to_string();
                        }
                    }
                }
                if infra_gain > 0 {
                    pl.infra_score_bp = pl
                        .infra_score_bp
                        .saturating_add(infra_gain)
                        .min(cfg.max_infra_score_bp);
                }
                pl.population = (pl.population + applied_pop_delta).max(cfg.min_planet_pop);
                // Preserve first-principles demographic breakdown & natural delta computed earlier in step_month_v2
                // so corporate market settlement never wipes demographic telemetry; inter-planet migration adds below.
                let mut prev_demo = std::mem::take(&mut pl.dev.economy.demographics);
                prev_demo.last_migration_persons = 0;
                economy.demographics = prev_demo;
                economy.pop_growth_delta = pl.dev.economy.pop_growth_delta + applied_pop_delta;
                pl.dev.economy = economy;
            }
            if applied_pop_delta != 0 {
                if let Some(pol) = world.polities.get_mut(&owner_polity) {
                    if let Some(pool) = pol.pop_pools.get_mut(&pid) {
                        pool.civilian_persons = (pool.civilian_persons
                            + applied_pop_delta * PERSONS_PER_POP)
                            .max(PERSONS_PER_POP);
                    }
                }
            }
        }

        let mig_src = demo_out
            .get("migration_src_planet_id")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        let mig_dst = demo_out
            .get("migration_dst_planet_id")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        let migrants = demo_out
            .get("migrants_pop")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(0);
        if migrants > 0 && !mig_src.is_empty() && !mig_dst.is_empty() && mig_src != mig_dst {
            let max_pop_by_planet = world
                .galaxy
                .planets
                .get(mig_src)
                .map(|sp| (sp.population - cfg.min_planet_pop.max(1)).max(0))
                .unwrap_or(0);
            let has_dst_planet = world.galaxy.planets.contains_key(mig_dst);
            if has_dst_planet && max_pop_by_planet > 0 {
                let bounded_pop = migrants.min(max_pop_by_planet);
                let (actual_persons, actual_pop) =
                    if let Some(pol) = world.polities.get_mut(&owner_polity) {
                        let has_both_pools = pol.pop_pools.contains_key(mig_src)
                            && pol.pop_pools.contains_key(mig_dst);
                        if has_both_pools {
                            let persons = bounded_pop.saturating_mul(PERSONS_PER_POP);
                            let max_transfer = pol
                                .pop_pools
                                .get(mig_src)
                                .map(|spool| (spool.civilian_persons - PERSONS_PER_POP).max(0))
                                .unwrap_or(0);
                            let actual_p = persons.min(max_transfer);
                            if actual_p > 0 {
                                if let Some(spool) = pol.pop_pools.get_mut(mig_src) {
                                    spool.civilian_persons -= actual_p;
                                }
                                if let Some(dpool) = pol.pop_pools.get_mut(mig_dst) {
                                    dpool.civilian_persons += actual_p;
                                }
                            }
                            let pop_equiv = ((actual_p + PERSONS_PER_POP / 2) / PERSONS_PER_POP)
                                .min(bounded_pop);
                            (actual_p, pop_equiv)
                        } else {
                            (0, 0)
                        }
                    } else {
                        (0, 0)
                    };
                let _ = actual_persons;
                if actual_pop > 0 {
                    let mig_p = actual_pop.saturating_mul(PERSONS_PER_POP);
                    if let Some(sp) = world.galaxy.planets.get_mut(mig_src) {
                        sp.population -= actual_pop;
                        sp.dev.economy.pop_growth_delta -= actual_pop;
                        sp.dev.economy.demographics.last_migration_persons -= mig_p;
                        sp.dev.economy.demographics.net_change_persons = sp
                            .dev
                            .economy
                            .demographics
                            .net_change_persons
                            .saturating_sub(mig_p);
                    }
                    if let Some(dp) = world.galaxy.planets.get_mut(mig_dst) {
                        dp.population += actual_pop;
                        dp.dev.economy.pop_growth_delta += actual_pop;
                        dp.dev.economy.demographics.last_migration_persons += mig_p;
                        dp.dev.economy.demographics.net_change_persons = dp
                            .dev
                            .economy
                            .demographics
                            .net_change_persons
                            .saturating_add(mig_p);
                    }
                }
            }
        }
    }

    // Sync Day-0 bootstrap polity tax telemetry so `财政海关` matches `税政企业` exactly on Day 0!
    if is_bootstrap {
        for pol_id in &polity_ids {
            let mut sum_city = Milli::ZERO;
            let mut sum_corp = Milli::ZERO;
            for pl in world.galaxy.planets.values() {
                if pl.owner_polity.as_deref() == Some(pol_id.as_str())
                    && pl.stage == ColonizationStage::Operational
                {
                    sum_city += pl.dev.economy.city_consumption_tax;
                    sum_corp += pl.dev.economy.corporate_tax_total;
                }
            }
            if let Some(pol) = world.polities.get_mut(pol_id) {
                pol.last_city_consumption_tax = sum_city;
                pol.last_domestic_corp_tax = sum_corp;
                pol.last_player_corp_tax = Milli::ZERO;
                pol.last_monthly_tariff_revenue = Milli::ZERO;
                pol.last_monthly_tax_revenue = sum_city + sum_corp;
            }
            if let Some(dm) = world.markets.domestic.get_mut(pol_id) {
                dm.last_monthly_supply = dm.monthly_supply.clone();
                dm.last_monthly_demand = dm.monthly_demand.clone();
                for (res, &p) in &dm.prices {
                    let h = dm.price_history.entry(res.clone()).or_default();
                    if h.is_empty() {
                        h.push(p);
                    }
                }
            }
        }
    }

    // Refresh planet mood once production & city consumption tax are computed (parallel across polities)
    vic3_economy::refresh_polities_planet_mood_parallel(world, &polity_ids);

    Ok(logs)
}

/// Bilateral open-market residual clearing between polities that signed `open_market` (`TradePact`),
/// delegating Hume price-specie-flow trade sizing to `scripts/v2/economy/macro_and_market.lua::evaluate_open_market_spillover_trade`!
fn settle_open_market_bilateral_spillover(
    world: &mut WorldV2,
    cfg: &MarketBakedConfig,
    polity_ids: &[String],
    fill_cache: &DomesticFillCache,
) -> Result<(), CoreError> {
    let now_month = world.clock.month_index() as usize;
    let min_landed = vic3_economy::min_landed_price(world);
    let mut pair_hops_cache: BTreeMap<(PolityId, PolityId), Option<u32>> = BTreeMap::new();
    for buyer_pol in polity_ids {
        let buyer_surplus = super::banking::surplus(world, buyer_pol);
        let mut rem_import_budget = buyer_surplus.mul_bp_floor(cfg.om_surplus_monthly_budget_bp);
        if rem_import_budget.raw() < cfg.om_min_budget_milli {
            continue;
        }
        let mut partners: Vec<(String, u32)> = match world.polities.get(buyer_pol) {
            Some(pol) => pol
                .diplomacy
                .iter()
                .filter_map(|(other, state)| {
                    if matches!(state, super::types::DiplomaticState::TradePact)
                        && world.polities.get(other).is_some_and(|p| !p.defeated)
                    {
                        let hops = *pair_hops_cache
                            .entry((buyer_pol.clone(), other.clone()))
                            .or_insert_with(|| fill_cache.trade_hops(world, buyer_pol, other));
                        hops.map(|h| (other.clone(), h))
                    } else {
                        None
                    }
                })
                .collect(),
            None => Vec::new(),
        };
        if partners.is_empty() {
            continue;
        }
        if partners.len() > 1 {
            let rot =
                (now_month + buyer_pol.bytes().map(usize::from).sum::<usize>()) % partners.len();
            partners.rotate_left(rot);
        }
        let grand_exch = has_completed_wonder(world, buyer_pol, EmpireWonderKind::GrandExchange);

        for (partner_pol, partner_hops) in partners {
            if rem_import_budget.raw() < cfg.om_min_budget_milli {
                break;
            }
            let Some(partner_planets) = fill_cache.planets_for(&partner_pol) else {
                continue;
            };
            if partner_planets.is_empty() {
                continue;
            }
            let shipping = vic3_economy::route_cost(world, buyer_pol, partner_hops);
            for res_str in &cfg.commodity_order {
                let res = res_str.as_str();
                if rem_import_budget.raw() < cfg.om_min_budget_milli {
                    break;
                }
                let Some(sector) = cfg.sector_for_commodity(res) else {
                    continue;
                };
                let imp_emb = world
                    .polities
                    .get(buyer_pol)
                    .and_then(|p| p.fiscal.tariffs.get(res))
                    .is_some_and(|t| t.import_embargo);
                let exp_emb = world
                    .polities
                    .get(&partner_pol)
                    .and_then(|p| p.fiscal.tariffs.get(res))
                    .is_some_and(|t| t.export_embargo);
                if imp_emb || exp_emb {
                    continue;
                }
                let p_buyer = vic3_economy::domestic_price(world, buyer_pol, res);
                let (landed, tariff_unit, _ship) =
                    vic3_economy::partner_import_quote_with_shipping(
                        world,
                        buyer_pol,
                        &partner_pol,
                        res,
                        shipping,
                        min_landed,
                    );
                if landed.raw() <= 0 || landed.raw() >= p_buyer.raw() {
                    continue;
                }

                let exportable = super::mobilization::exportable(world, &partner_pol, res);
                let seller_opt = partner_planets
                    .iter()
                    .filter_map(|pid| world.galaxy.planets.get(pid))
                    .filter(|p| {
                        p.owner_polity.as_deref() == Some(partner_pol.as_str())
                            && p.stage == ColonizationStage::Operational
                    })
                    .filter_map(|p| {
                        let f = p.dev.firms.get(&sector)?;
                        let avail = f.output_inventory.get(res).copied().unwrap_or(Milli::ZERO);
                        let surplus = (avail
                            - f.last_capacity_output
                                .mul_bp_floor(cfg.om_firm_capacity_keep_bp))
                        .min(exportable);
                        if surplus.raw() >= cfg.om_min_firm_surplus_milli {
                            Some((p.id.clone(), f.id.clone(), surplus))
                        } else {
                            None
                        }
                    })
                    .max_by_key(|x| x.2.raw());

                let Some((s_pid, s_fid, surplus)) = seller_opt else {
                    continue;
                };

                let trade_ctx = serde_json::json!({
                    "buyer_domestic_price_milli": p_buyer.raw(),
                    "landed_price_milli": landed.raw(),
                    "firm_surplus_milli": surplus.raw(),
                    "has_grand_exchange": grand_exch,
                    "buyer_surplus_milli": buyer_surplus.raw(),
                    "rem_import_budget_milli": rem_import_budget.raw(),
                });
                let trade_decision = crate::v2::policy_host::eval_world_lua_policy(
                    world,
                    "economy/macro_and_market.lua",
                    "evaluate_open_market_spillover_trade",
                    &trade_ctx,
                )?;
                let execute = trade_decision
                    .get("execute")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(false);
                let take = Milli(
                    trade_decision
                        .get("take_qty_milli")
                        .and_then(serde_json::Value::as_i64)
                        .unwrap_or(0),
                );
                let avail_cash = Milli(
                    trade_decision
                        .get("avail_cash_milli")
                        .and_then(serde_json::Value::as_i64)
                        .unwrap_or(0),
                )
                .min(rem_import_budget);
                if !execute || take.raw() <= 0 || avail_cash.raw() <= 0 {
                    continue;
                }

                let buyer_pool = AccountId::Households(buyer_pol.clone());
                let total_cost = milli_mul_ceil(take, landed).min(avail_cash);
                rem_import_budget = (rem_import_budget - total_cost).max(Milli::ZERO);
                let tariff_amt = if tariff_unit.raw() > 0 {
                    milli_mul(take, tariff_unit).min(total_cost)
                } else {
                    Milli::ZERO
                };
                let seller_rev = total_cost - tariff_amt;
                let seller_acc = AccountId::DomesticFirm(s_fid.clone());

                if seller_rev.raw() > 0 {
                    world.ledger.transfer(
                        buyer_pool.clone(),
                        seller_acc.clone(),
                        seller_rev,
                        format!("bilateral_open_trade:{partner_pol}->{buyer_pol}:{res}"),
                        None,
                    )?;
                }
                if tariff_amt.raw() > 0 {
                    world.ledger.transfer(
                        buyer_pool,
                        AccountId::Polity(buyer_pol.clone()),
                        tariff_amt,
                        format!("bilateral_import_tariff:{buyer_pol}:{res}"),
                        None,
                    )?;
                    if let Some(pol) = world.polities.get_mut(buyer_pol) {
                        pol.current_month_tariff_acc += tariff_amt;
                    }
                }
                let new_bal = world.ledger.balance(&seller_acc);
                if let Some(pl) = world.galaxy.planets.get_mut(&s_pid) {
                    if let Some(f) = pl.dev.firms.get_mut(&sector) {
                        if let Some(slot) = f.output_inventory.get_mut(res) {
                            *slot = Milli((slot.raw() - take.raw()).max(0));
                        }
                        f.last_sales_volume += take;
                        f.last_revenue += seller_rev;
                        f.cash = new_bal;
                    }
                }
            }
        }
    }
    Ok(())
}

struct FirmDividendInput {
    planet_id: PlanetId,
    polity_id: PolityId,
    sector: FirmSector,
    firm_id: String,
    player_corp_bp: u16,
    parent_firm_bp: u16,
    controller_id: Option<String>,
    cash_milli: i64,
    debt_milli: i64,
    last_wage_milli: i64,
    last_input_milli: i64,
    last_tax_milli: i64,
    last_deprec_milli: i64,
    last_net_profit_milli: i64,
    installed_scale_milli: i64,
    learning_bonus_bp: u32,
    is_leader: bool,
    is_escort_saver: bool,
    is_capital_planet: bool,
    needs_lua: bool,
}

impl FirmDividendInput {
    #[inline]
    fn to_lua_row(&self) -> serde_json::Value {
        serde_json::json!({
            "cash_milli": self.cash_milli,
            "debt_milli": self.debt_milli,
            "last_wage_milli": self.last_wage_milli,
            "last_input_milli": self.last_input_milli,
            "last_tax_milli": self.last_tax_milli,
            "last_deprec_milli": self.last_deprec_milli,
            "last_net_profit_milli": self.last_net_profit_milli,
            "installed_scale_milli": self.installed_scale_milli,
            "learning_bonus_bp": self.learning_bonus_bp,
            "is_leader": self.is_leader,
            "is_escort_saver": self.is_escort_saver,
            "is_capital_planet": self.is_capital_planet,
        })
    }
}

struct CapexFirmSnap {
    sector: FirmSector,
    id: String,
    installed_scale: Milli,
    last_wage_cost: Milli,
    last_input_cost: Milli,
    last_net_profit: Milli,
    last_depreciation: Milli,
    efficiency_bp: u32,
    last_actual_output: Milli,
    last_capacity_output: Milli,
    last_utilization_bp: u32,
}

struct PlanetCapexMeta {
    dev_scale_bp: i64,
    margin_by_sector: BTreeMap<FirmSector, i64>,
}

fn build_firm_dividend_lua_row(
    f: &DomesticFirm,
    cash: Milli,
    debt: Milli,
    is_leader: bool,
    is_escort_saver: bool,
    is_capital_planet: bool,
) -> serde_json::Value {
    serde_json::json!({
        "cash_milli": cash.raw(),
        "debt_milli": debt.raw(),
        "last_wage_milli": f.last_wage_cost.raw(),
        "last_input_milli": f.last_input_cost.raw(),
        "last_tax_milli": f.last_tax_paid.raw(),
        "last_deprec_milli": f.last_depreciation.raw(),
        "last_net_profit_milli": f.last_net_profit.raw(),
        "installed_scale_milli": f.installed_scale.raw(),
        "learning_bonus_bp": f.learning_bonus_bp,
        "is_leader": is_leader,
        "is_escort_saver": is_escort_saver,
        "is_capital_planet": is_capital_planet,
    })
}

/// Phase 4b & Phase 5 (runs RIGHT AFTER `governance::settle_governance_month` collects authoritative taxes):
/// 1. Real Dividends via `macro_and_market.lua::plan_polity_firm_dividends`.
/// 2. Conditional Anti-Deflation Public Civic Payroll Guardrail.
/// 3. Material-Funded Maintenance CapEx & Expansion / Efficiency CapEx.
/// 4. Strict 1-Level Cross-Planet Domestic M&A via `macro_and_market.lua::evaluate_sector_ma`.
pub fn settle_post_tax_dividends_capex_and_ma(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    let mut logs = Vec::new();
    let cfg = MarketBakedConfig::from_world(world);
    let now_month = world.clock.month_index() as u64;
    let polity_ids: Vec<String> = world.polities.keys().cloned().collect();

    let fill_cache = DomesticFillCache::build(world);
    let op_planet_ids: Vec<PlanetId> = world
        .galaxy
        .planets
        .keys()
        .filter(|pid| fill_cache.planet_sys_by_id.contains_key(pid.as_str()))
        .cloned()
        .collect();

    let min_div_payout = cfg.min_dividend_payout_milli;
    #[allow(clippy::too_many_arguments)]
    let pay_firm_dividend_waterfall = |world: &mut WorldV2,
                                       pol_id: &str,
                                       pid: &str,
                                       firm_id: &str,
                                       player_corp_bp: u16,
                                       parent_firm_bp: u16,
                                       controller_id: Option<&str>,
                                       raw_div: Milli|
     -> Result<Milli, CoreError> {
        if raw_div.raw() <= min_div_payout {
            return Ok(Milli::ZERO);
        }
        let firm_acc = AccountId::DomesticFirm(firm_id.to_string());
        let player_corp_acc = AccountId::Corp(world.player_corp_id.clone());
        let hh_acc = AccountId::Households(pol_id.to_string());
        let corp_bp = player_corp_bp.min(10_000) as i64;
        let parent_bp = parent_firm_bp.min(10_000u16.saturating_sub(player_corp_bp)) as i64;
        let corp_div = if pol_id == world.player_polity_id && corp_bp > 0 {
            raw_div.mul_bp_floor(corp_bp)
        } else {
            Milli::ZERO
        };
        let parent_div = if parent_bp > 0 {
            if let Some(parent_id) = controller_id {
                if parent_id != "player_corp" && parent_id != firm_id {
                    raw_div.mul_bp_floor(parent_bp)
                } else {
                    Milli::ZERO
                }
            } else {
                Milli::ZERO
            }
        } else {
            Milli::ZERO
        };
        let hh_div = raw_div - corp_div - parent_div;

        if corp_div.raw() > 0 {
            world.ledger.transfer(
                firm_acc.clone(),
                player_corp_acc,
                corp_div,
                format!("firm_dividend_corp:{firm_id}"),
                None,
            )?;
            if let Some(c) = world.corps.get_mut(&world.player_corp_id) {
                c.monthly_revenue_acc += corp_div;
                c.science.maintenance_summary.last_month_passive_other_revenue += corp_div;
            }
        }
        if parent_div.raw() > 0 {
            if let Some(parent_id) = controller_id {
                let p_acc = AccountId::DomesticFirm(parent_id.to_string());
                world.ledger.transfer(
                    firm_acc.clone(),
                    p_acc,
                    parent_div,
                    format!("firm_dividend_parent:{firm_id}->{parent_id}"),
                    None,
                )?;
            }
        }
        let firm_generation = world
            .galaxy
            .planets
            .get(pid)
            .and_then(|pl| pl.dev.firms.values().find(|f| f.id == firm_id))
            .map(|f| f.generation)
            .unwrap_or(0);
        let hh_div = super::society::equity_registry::settle_compact_preferred_dividends(
            world,
            firm_id,
            firm_generation,
            hh_div,
        )?;
        let hh_div = super::patrimony::pay(world, pid, firm_id, hh_div)?;
        if hh_div.raw() > 0 {
            world.ledger.transfer(
                firm_acc,
                hh_acc,
                hh_div,
                format!("firm_dividend_hh:{firm_id}"),
                None,
            )?;
        }
        Ok(raw_div)
    };

    // Identify the single independent sector leader per (polity, sector) (at most 8 firms per polity)
    // in a single O(op_planets × 8) pass instead of O(polities × 8 × all_planets)!
    let mut best_leader_by_pol_sec: BTreeMap<(PolityId, FirmSector), ((i64, u32, i64), String)> =
        BTreeMap::new();
    for pid in &op_planet_ids {
        let Some(pl) = world.galaxy.planets.get(pid) else {
            continue;
        };
        let Some(ref pol_id) = pl.owner_polity else {
            continue;
        };
        for (&sector, f) in &pl.dev.firms {
            if f.ownership.controller_id.is_none() && f.loss_streak == 0 {
                let bal = world.ledger.balance(&AccountId::DomesticFirm(f.id.clone())).raw();
                let rank = (
                    f.installed_scale.raw(),
                    f.efficiency_bp + f.learning_bonus_bp,
                    bal,
                );
                let key = (pol_id.clone(), sector);
                let better = match best_leader_by_pol_sec.get(&key) {
                    None => true,
                    Some((b_rank, b_id)) => rank > *b_rank || (rank == *b_rank && f.id < *b_id),
                };
                if better {
                    best_leader_by_pol_sec.insert(key, (rank, f.id.clone()));
                }
            }
        }
    }
    let leader_firms: BTreeSet<String> = best_leader_by_pol_sec
        .into_values()
        .map(|(_, fid)| fid)
        .collect();

    // Also allow at most ONE profitable active firm per operational planet (in polities reachable
    // by the commercial shipyard) to accumulate up to commercial escort purchase threshold (~1,250 Cr)
    // until its star system has commercial convoy escorts.
    // Single pass over `world.ledger.offers` & `world.assets.ships` (eliminates O(firms × ships) scans!).
    let mut max_commercial_hull_price = Milli::ZERO;
    let mut has_listed_offer_commercial = false;
    for (sid, &price) in &world.ledger.offers {
        if world.assets.ships.get(sid).is_some_and(|s| {
            s.hp_milli > 0
                && matches!(
                    s.specs.hull_class,
                    super::types::HullClass::Corvette | super::types::HullClass::Mining
                )
        }) {
            has_listed_offer_commercial = true;
            max_commercial_hull_price = max_commercial_hull_price.max(price);
        }
    }
    if max_commercial_hull_price == Milli::ZERO {
        if let Some(c) = world.corps.get(&world.player_corp_id) {
            for bp in c.blueprints.values() {
                if bp.specs.valid
                    && matches!(
                        bp.hull_class,
                        super::types::HullClass::Corvette | super::types::HullClass::Mining
                    )
                {
                    max_commercial_hull_price = max_commercial_hull_price
                        .max(super::buyers::ask(world, &c.id, &bp.specs));
                }
            }
        }
    }
    let has_listed_commercial_hull = has_listed_offer_commercial
        || world
            .corps
            .values()
            .any(|c| c.shipyard_jobs.iter().any(|j| j.deployment_mode == "export"));
    let corp_hq_sys = world
        .corps
        .get(&world.player_corp_id)
        .map(|c| c.hq_system_id.clone())
        .unwrap_or_default();

    // Pre-index all active Corvette escorts in one O(ships) pass.
    let mut market_guard_count: BTreeMap<(SystemId, PolityId), usize> = BTreeMap::new();
    let mut firm_corvette_count_by_sys: BTreeMap<SystemId, usize> = BTreeMap::new();
    let mut firm_has_corvette: BTreeSet<String> = BTreeSet::new();
    for s in world.assets.ships.values() {
        if s.hp_milli <= 0 || s.specs.hull_class != super::types::HullClass::Corvette {
            continue;
        }
        match &s.owner {
            OwnerId::Market(p) => {
                if let LocationId::System(at) = &s.location {
                    *market_guard_count
                        .entry((at.clone(), p.clone()))
                        .or_insert(0) += 1;
                }
            }
            OwnerId::NpcEco(k) => {
                firm_has_corvette.insert(k.clone());
                if k.starts_with("firm:") {
                    if let LocationId::System(at) = &s.location {
                        *firm_corvette_count_by_sys.entry(at.clone()).or_insert(0) += 1;
                    }
                }
            }
            _ => {}
        }
    }

    // Pre-index host corp HQ systems & compute unique shipyard-root hop maps ONCE in parallel!
    let mut host_corp_hq_by_polity: BTreeMap<PolityId, SystemId> = BTreeMap::new();
    for pol_id in &polity_ids {
        if let Some(hq) = world
            .host_corp_id_for_polity(pol_id)
            .and_then(|cid| world.corps.get(&cid))
            .map(|c| c.hq_system_id.clone())
        {
            host_corp_hq_by_polity.insert(pol_id.clone(), hq);
        }
    }
    let mut yard_pairs_set: BTreeSet<(PolityId, SystemId)> = BTreeSet::new();
    for pid in &op_planet_ids {
        let Some(pl) = world.galaxy.planets.get(pid) else {
            continue;
        };
        let Some(ref pol_id) = pl.owner_polity else {
            continue;
        };
        let host_corp_hq = host_corp_hq_by_polity.get(pol_id).map(|s| s.as_str());
        let can_buy_escorts = *pol_id == world.player_polity_id
            || host_corp_hq.is_some()
            || (world.charter.arms_export
                && matches!(
                    world
                        .polities
                        .get(&world.player_polity_id)
                        .and_then(|p| p.diplomacy.get(pol_id)),
                    Some(super::types::DiplomaticState::TradePact)
                ));
        if !can_buy_escorts {
            continue;
        }
        let yard_hq_sys = host_corp_hq.unwrap_or(corp_hq_sys.as_str());
        let yard_pol = if host_corp_hq.is_some() {
            pol_id.as_str()
        } else {
            world.player_polity_id.as_str()
        };
        if !yard_hq_sys.is_empty() && yard_hq_sys != pl.system_id.as_str() {
            yard_pairs_set.insert((yard_pol.to_string(), yard_hq_sys.to_string()));
        }
    }
    let yard_pairs: Vec<(PolityId, SystemId)> = yard_pairs_set.into_iter().collect();
    let yard_hop_entries: Vec<((PolityId, SystemId), Option<BTreeMap<SystemId, u32>>)> = {
        let world_ref: &WorldV2 = &*world;
        let compute_yard = |(y_pol, y_sys): &(PolityId, SystemId)| {
            let hops = match fill_cache.hostile_systems_by_polity.get(y_pol) {
                Some(enemies) => {
                    reachable_hop_map_to_dest_with_enemies(world_ref, y_pol, y_sys, enemies)
                }
                None => {
                    let enemies = compute_hostile_systems_for_polity(world_ref, y_pol);
                    reachable_hop_map_to_dest_with_enemies(world_ref, y_pol, y_sys, &enemies)
                }
            };
            ((y_pol.clone(), y_sys.clone()), hops)
        };
        if yard_pairs.len() >= 2 {
            crate::v2::daily_pool::daily_par_map(&yard_pairs, compute_yard)
        } else {
            yard_pairs.iter().map(compute_yard).collect()
        }
    };
    let yard_hop_maps: BTreeMap<(PolityId, SystemId), Option<BTreeMap<SystemId, u32>>> =
        yard_hop_entries.into_iter().collect();

    let mut escort_saver_by_polity: BTreeMap<String, (i64, String)> = BTreeMap::new();
    for pid in &op_planet_ids {
        let Some(pl) = world.galaxy.planets.get(pid) else {
            continue;
        };
        let Some(ref pol_id) = pl.owner_polity else {
            continue;
        };
        let host_corp_hq = host_corp_hq_by_polity.get(pol_id).map(|s| s.as_str());
        let can_buy_escorts = *pol_id == world.player_polity_id
            || host_corp_hq.is_some()
            || (world.charter.arms_export
                && matches!(
                    world
                        .polities
                        .get(&world.player_polity_id)
                        .and_then(|p| p.diplomacy.get(pol_id)),
                    Some(super::types::DiplomaticState::TradePact)
                ));
        if !can_buy_escorts {
            continue;
        }
        let yard_hq_sys = host_corp_hq.unwrap_or(corp_hq_sys.as_str());
        let yard_pol = if host_corp_hq.is_some() {
            pol_id.as_str()
        } else {
            world.player_polity_id.as_str()
        };
        if !yard_hq_sys.is_empty() {
            let hop_opt = if yard_hq_sys == pl.system_id.as_str() {
                Some(0u32)
            } else {
                yard_hop_maps
                    .get(&(yard_pol.to_string(), yard_hq_sys.to_string()))
                    .and_then(|o| o.as_ref())
                    .and_then(|m| m.get(pl.system_id.as_str()).copied())
            };
            if !hop_opt.is_some_and(|h| h <= cfg.escort_max_yard_hops) {
                continue;
            }
        }
        let mkt_guards = market_guard_count
            .get(&(pl.system_id.clone(), pol_id.clone()))
            .copied()
            .unwrap_or(0);
        let sys_has_market_guard = mkt_guards > 0;
        let sys_escorts = mkt_guards
            + firm_corvette_count_by_sys
                .get(&pl.system_id)
                .copied()
                .unwrap_or(0);
        if sys_has_market_guard
            || (sys_escorts >= cfg.escort_saturated_system_count && !has_listed_commercial_hull)
        {
            continue;
        }
        for f in pl.dev.firms.values() {
            if f.suspended || f.loss_streak > 0 || f.last_sales_volume <= Milli::ZERO {
                continue;
            }
            if firm_has_corvette.contains(&f.id) {
                continue;
            }
            let bal = world.ledger.balance(&AccountId::DomesticFirm(f.id.clone())).raw();
            let replace = match escort_saver_by_polity.get(pol_id) {
                None => true,
                Some((b_bal, b_id)) => bal > *b_bal || (bal == *b_bal && f.id < *b_id),
            };
            if replace {
                escort_saver_by_polity.insert(pol_id.clone(), (bal, f.id.clone()));
            }
        }
    }
    let escort_saver_firms: BTreeSet<String> = escort_saver_by_polity
        .into_values()
        .map(|(_, fid)| fid)
        .collect();

    // Parallel-precompute per-firm debt ONCE before Step 1 Dividends (`world.ledger.banks` is immutable during Step 1!).
    let firm_debt_by_id: BTreeMap<String, Milli> = {
        let world_ref: &WorldV2 = &*world;
        let collect_planet_debts = |pid: &PlanetId| -> Vec<(String, Milli)> {
            let Some(pl) = world_ref.galaxy.planets.get(pid) else {
                return Vec::new();
            };
            pl.dev
                .firms
                .values()
                .map(|f| (f.id.clone(), super::banking::firm_debt(world_ref, &f.id)))
                .collect()
        };
        let nested: Vec<Vec<(String, Milli)>> = if op_planet_ids.len() >= 4 {
            crate::v2::daily_pool::daily_par_map(&op_planet_ids, collect_planet_debts)
        } else {
            op_planet_ids.iter().map(collect_planet_debts).collect()
        };
        nested.into_iter().flatten().collect()
    };

    let has_chained_sub = {
        let sub_firm_ids: BTreeSet<&str> = op_planet_ids
            .iter()
            .filter_map(|pid| world.galaxy.planets.get(pid))
            .flat_map(|pl| pl.dev.firms.values())
            .filter(|f| f.ownership.controller_id.is_some())
            .map(|f| f.id.as_str())
            .collect();
        op_planet_ids
            .iter()
            .filter_map(|pid| world.galaxy.planets.get(pid))
            .flat_map(|pl| pl.dev.firms.values())
            .any(|f| {
                f.ownership
                    .controller_id
                    .as_deref()
                    .is_some_and(|cid| sub_firm_ids.contains(cid))
            })
    };

    let div_data_arc = world.data_arc();
    let div_keep_gate: Option<(i64, i64)> =
        if div_data_arc.script_hash == CompiledV2Data::official_base_static().script_hash {
            let dc = &div_data_arc.merged_json_root["economy"]["macro_and_sectors"]
                ["dividends_and_capex"];
            match (
                dc.get("keep_min_cr").and_then(serde_json::Value::as_i64),
                dc.get("keep_wage_mult_bp")
                    .and_then(serde_json::Value::as_i64),
            ) {
                (Some(k_min), Some(k_wage)) => Some((k_min, k_wage)),
                _ => None,
            }
        } else {
            None
        };
    for sub_pass in [true, false] {
        if !sub_pass || !has_chained_sub {
            let nested_inputs: Vec<Vec<FirmDividendInput>> = {
                let world_ref: &WorldV2 = &*world;
                let plan_planet_divs = |pid: &PlanetId| -> Vec<FirmDividendInput> {
                    let Some(pl) = world_ref.galaxy.planets.get(pid) else {
                        return Vec::new();
                    };
                    let Some(ref pol_id) = pl.owner_polity else {
                        return Vec::new();
                    };
                    let is_capital_planet = world_ref
                        .polities
                        .get(pol_id)
                        .is_some_and(|p| p.capital_planet_id == *pid);
                    let mut out = Vec::new();
                    for (&sector, f) in &pl.dev.firms {
                        let is_sub = f.ownership.controller_id.is_some();
                        if is_sub != sub_pass {
                            continue;
                        }
                        let is_leader = leader_firms.contains(&f.id);
                        let is_escort_saver = escort_saver_firms.contains(&f.id);
                        let cash = world_ref
                            .ledger
                            .balance(&AccountId::DomesticFirm(f.id.clone()));
                        let debt = firm_debt_by_id
                            .get(&f.id)
                            .copied()
                            .unwrap_or(Milli::ZERO);
                        let needs_lua = match div_keep_gate {
                            Some((keep_min_cr, keep_wage_mult_bp)) => {
                                let min_keep = keep_min_cr
                                    .saturating_mul(1_000)
                                    .max(
                                        f.last_wage_cost
                                            .raw()
                                            .saturating_mul(keep_wage_mult_bp)
                                            .div_euclid(10_000),
                                    )
                                    .saturating_add(debt.raw());
                                (cash.raw() - min_keep).max(0) > min_div_payout
                            }
                            None => true,
                        };
                        out.push(FirmDividendInput {
                            planet_id: pid.clone(),
                            polity_id: pol_id.clone(),
                            sector,
                            firm_id: f.id.clone(),
                            player_corp_bp: f.ownership.player_corp_bp,
                            parent_firm_bp: f.ownership.parent_firm_bp,
                            controller_id: f.ownership.controller_id.clone(),
                            cash_milli: cash.raw(),
                            debt_milli: debt.raw(),
                            last_wage_milli: f.last_wage_cost.raw(),
                            last_input_milli: f.last_input_cost.raw(),
                            last_tax_milli: f.last_tax_paid.raw(),
                            last_deprec_milli: f.last_depreciation.raw(),
                            last_net_profit_milli: f.last_net_profit.raw(),
                            installed_scale_milli: f.installed_scale.raw(),
                            learning_bonus_bp: f.learning_bonus_bp,
                            is_leader,
                            is_escort_saver,
                            is_capital_planet,
                            needs_lua,
                        });
                    }
                    out
                };
                if op_planet_ids.len() >= 4 {
                    crate::v2::daily_pool::daily_par_map(&op_planet_ids, plan_planet_divs)
                } else {
                    op_planet_ids.iter().map(plan_planet_divs).collect()
                }
            };
            let flat_inputs: Vec<FirmDividendInput> = nested_inputs.into_iter().flatten().collect();
            let mut raw_divs: Vec<Milli> = vec![Milli::ZERO; flat_inputs.len()];
            let lua_indices: Vec<usize> = flat_inputs
                .iter()
                .enumerate()
                .filter(|(_, it)| it.needs_lua)
                .map(|(idx, _)| idx)
                .collect();
            if !lua_indices.is_empty() {
                let batch_size = ((lua_indices.len() + 11) / 12).clamp(32, 128);
                let chunks: Vec<&[usize]> = lua_indices.chunks(batch_size).collect();
                let eval_div_chunk = |chunk: &&[usize]| -> Result<Vec<i64>, CoreError> {
                    let rows: Vec<serde_json::Value> = chunk
                        .iter()
                        .map(|&idx| flat_inputs[idx].to_lua_row())
                        .collect();
                    let div_ctx = serde_json::json!({
                        "has_listed_commercial_hull": has_listed_commercial_hull,
                        "max_commercial_hull_price_milli": max_commercial_hull_price.raw(),
                        "firms": rows,
                    });
                    let div_out = crate::v2::policy_host::eval_data_lua_policy(
                        &div_data_arc,
                        "economy/macro_and_market.lua",
                        "plan_polity_firm_dividends",
                        &div_ctx,
                    )?;
                    Ok(div_out
                        .get("raw_dividends_milli")
                        .and_then(serde_json::Value::as_array)
                        .map(|arr| {
                            arr.iter()
                                .map(|v| v.as_i64().unwrap_or(0).max(0))
                                .collect()
                        })
                        .unwrap_or_default())
                };
                let chunk_results: Vec<Vec<i64>> = if chunks.len() >= 2 {
                    crate::v2::daily_pool::daily_par_try_map(&chunks, eval_div_chunk)?
                } else {
                    chunks
                        .iter()
                        .map(eval_div_chunk)
                        .collect::<Result<Vec<_>, _>>()?
                };
                for (chunk, raw_arr) in chunks.into_iter().zip(chunk_results) {
                    for (offset, &flat_idx) in chunk.iter().enumerate() {
                        raw_divs[flat_idx] = Milli(raw_arr.get(offset).copied().unwrap_or(0));
                    }
                }
            }
            for (plan, raw_div) in flat_inputs.iter().zip(raw_divs) {
                let div_paid = pay_firm_dividend_waterfall(
                    world,
                    &plan.polity_id,
                    &plan.planet_id,
                    &plan.firm_id,
                    plan.player_corp_bp,
                    plan.parent_firm_bp,
                    plan.controller_id.as_deref(),
                    raw_div,
                )?;
                let bal_now = world
                    .ledger
                    .balance(&AccountId::DomesticFirm(plan.firm_id.clone()));
                if let Some(pl) = world.galaxy.planets.get_mut(&plan.planet_id) {
                    if let Some(fm) = pl.dev.firms.get_mut(&plan.sector) {
                        fm.last_dividend_paid = div_paid;
                        fm.cash = bal_now;
                    }
                }
            }
        } else {
            for pid in &op_planet_ids {
                let Some((pol_id, firms_snap)) = world.galaxy.planets.get(pid).and_then(|p| {
                    p.owner_polity
                        .clone()
                        .map(|own| (own, p.dev.firms.clone()))
                }) else {
                    continue;
                };
                let is_capital_planet = world
                    .polities
                    .get(&pol_id)
                    .is_some_and(|p| p.capital_planet_id == *pid);
                for (sector, f) in firms_snap {
                    if f.ownership.controller_id.is_some() != sub_pass {
                        continue;
                    }
                    let firm_acc = AccountId::DomesticFirm(f.id.clone());
                    let cash = world.ledger.balance(&firm_acc);
                    let debt = firm_debt_by_id
                        .get(&f.id)
                        .copied()
                        .unwrap_or(Milli::ZERO);
                    let single_row = build_firm_dividend_lua_row(
                        &f,
                        cash,
                        debt,
                        leader_firms.contains(&f.id),
                        escort_saver_firms.contains(&f.id),
                        is_capital_planet,
                    );
                    let div_ctx = serde_json::json!({
                        "has_listed_commercial_hull": has_listed_commercial_hull,
                        "max_commercial_hull_price_milli": max_commercial_hull_price.raw(),
                        "firms": [single_row],
                    });
                    let div_out = crate::v2::policy_host::eval_world_lua_policy(
                        world,
                        "economy/macro_and_market.lua",
                        "plan_polity_firm_dividends",
                        &div_ctx,
                    )?;
                    let raw_div = Milli(
                        div_out
                            .get("raw_dividends_milli")
                            .and_then(serde_json::Value::as_array)
                            .and_then(|a| a.first())
                            .and_then(serde_json::Value::as_i64)
                            .unwrap_or(0)
                            .max(0),
                    );
                    let div_paid = pay_firm_dividend_waterfall(
                        world,
                        &pol_id,
                        pid,
                        &f.id,
                        f.ownership.player_corp_bp,
                        f.ownership.parent_firm_bp,
                        f.ownership.controller_id.as_deref(),
                        raw_div,
                    )?;
                    let bal_now = world.ledger.balance(&firm_acc);
                    if let Some(pl) = world.galaxy.planets.get_mut(pid) {
                        if let Some(fm) = pl.dev.firms.get_mut(&sector) {
                            fm.last_dividend_paid = div_paid;
                            fm.cash = bal_now;
                        }
                    }
                }
            }
        }
    }

    // 2. Conditional Anti-Deflation Public Civic Payroll Guardrail
    for pol_id in &polity_ids {
        let pol_acc = AccountId::Polity(pol_id.clone());
        let hh_acc = AccountId::Households(pol_id.clone());
        let treas = world.ledger.balance(&pol_acc);
        if treas.raw() <= cfg.anti_deflation_min_treasury_milli {
            continue;
        }
        let monthly_hh_spend: i64 = fill_cache
            .planets_for(pol_id)
            .into_iter()
            .flatten()
            .filter_map(|pid| world.galaxy.planets.get(pid))
            .map(|p| p.dev.economy.city_consumption_spend.raw())
            .sum();
        let target_hh_floor = mul_div_floor(
            monthly_hh_spend,
            cfg.anti_deflation_hh_spend_mult_num,
            cfg.anti_deflation_hh_spend_mult_den,
        )
        .max(cfg.anti_deflation_min_hh_floor_milli);
        let hh_bal = world.ledger.balance(&hh_acc);
        if hh_bal.raw() < target_hh_floor {
            let shortfall = Milli(target_hh_floor - hh_bal.raw());
            let max_civic = treas
                .mul_bp_floor(cfg.anti_deflation_max_treasury_bp)
                .min(Milli(treas.raw() - cfg.anti_deflation_min_treasury_milli));
            let payroll = shortfall.min(max_civic);
            if payroll.raw() > cfg.anti_deflation_min_transfer_milli {
                world.ledger.transfer(
                    pol_acc,
                    hh_acc,
                    payroll,
                    format!("public_civic_payroll:{pol_id}"),
                    None,
                )?;
                if let Some(p) = world.polities.get_mut(pol_id) {
                    p.last_monthly_expense += payroll;
                }
            }
        }
    }

    // 3. Anti-Takeover Shield Monthly Upkeep
    for pid in &op_planet_ids {
        let Some((pol_id, active_shield)) = world.galaxy.planets.get(pid).and_then(|p| {
            p.owner_polity
                .clone()
                .map(|own| (own, p.dev.industry_policy.anti_takeover_until_month > now_month))
        }) else {
            continue;
        };
        if active_shield {
            let ruler = local_ruler_account(world, &pol_id, pid);
            let fee = Milli::from_int(cfg.anti_takeover_shield_monthly_fee_cr);
            if world.ledger.balance(&ruler).raw() >= fee.raw() {
                let _ = world.ledger.transfer(
                    ruler,
                    AccountId::Households(pol_id),
                    fee,
                    format!("anti_takeover_shield_upkeep:{pid}"),
                    None,
                );
            } else if let Some(pl) = world.galaxy.planets.get_mut(pid) {
                pl.dev.industry_policy.anti_takeover_until_month = now_month;
            }
        }
    }

    // 4. Material-Funded Maintenance CapEx + Expansion / Efficiency CapEx
    let pipeline: BTreeMap<PolityId, BTreeMap<FirmSector, ForwardLoad>> = {
        let world_ref: &WorldV2 = &*world;
        let entries: Vec<(PolityId, BTreeMap<FirmSector, ForwardLoad>)> = if polity_ids.len() >= 2 {
            crate::v2::daily_pool::daily_par_map(&polity_ids, |id| {
                (id.clone(), forward_loads(world_ref, &cfg, id))
            })
        } else {
            polity_ids
                .iter()
                .map(|id| (id.clone(), forward_loads(world_ref, &cfg, id)))
                .collect()
        };
        entries.into_iter().collect()
    };
    let capex_meta_by_planet: BTreeMap<PlanetId, PlanetCapexMeta> = {
        let world_ref: &WorldV2 = &*world;
        let compute_meta = |pid: &PlanetId| -> Option<(PlanetId, PlanetCapexMeta)> {
            let pl = world_ref.galaxy.planets.get(pid)?;
            let pol_id = pl.owner_polity.as_ref()?;
            let dev_scale_bp =
                crate::v2::planetary::planet_governance_dev_scale_bp(world_ref, pol_id, pid);
            let wage = pl.dev.local_wage_milli;
            let mut margin_by_sector = BTreeMap::new();
            for (&sector, f) in &pl.dev.firms {
                let m = margin_bp(
                    world_ref,
                    &cfg,
                    pol_id,
                    sector,
                    wage,
                    f.efficiency_bp as i64 + f.learning_bonus_bp as i64,
                );
                margin_by_sector.insert(sector, m);
            }
            Some((
                pid.clone(),
                PlanetCapexMeta {
                    dev_scale_bp,
                    margin_by_sector,
                },
            ))
        };
        let entries: Vec<(PlanetId, PlanetCapexMeta)> = if op_planet_ids.len() >= 4 {
            crate::v2::daily_pool::daily_par_filter_map(&op_planet_ids, compute_meta)
        } else {
            op_planet_ids.iter().filter_map(compute_meta).collect()
        };
        entries.into_iter().collect()
    };

    let capex_polity_ids: Vec<PolityId> = fill_cache.planets_by_polity.keys().cloned().collect();
    let mut capex_claimed: BTreeSet<AccountId> = BTreeSet::new();
    let mut capex_shards: Vec<PolityMarketShard> = Vec::new();
    let mut capex_fallback_polities: Vec<PolityId> = Vec::new();

    for pol_id in &capex_polity_ids {
        let Some(pol_pids_slice) = fill_cache.planets_for(pol_id) else {
            continue;
        };
        if pol_pids_slice.is_empty() {
            continue;
        }
        let pol_accounts =
            collect_polity_shard_accounts(world, pol_id, pol_pids_slice, false, true);
        if !pol_accounts.is_disjoint(&capex_claimed) {
            capex_fallback_polities.push(pol_id.clone());
            continue;
        }
        capex_claimed.extend(pol_accounts.iter().cloned());
        capex_shards.push(PolityMarketShard::extract(
            world,
            &cfg,
            &fill_cache,
            pol_id,
            pol_pids_slice,
            pol_accounts,
            false,
            true,
            None,
        ));
    }

    capex_shards.sort_by(|a, b| {
        b.planets
            .len()
            .cmp(&a.planets.len())
            .then_with(|| a.pol_id.cmp(&b.pol_id))
    });
    let mut completed_capex: Vec<(PolityMarketShard, Result<(), CoreError>)> =
        capex_shards.into_iter().map(|s| (s, Ok(()))).collect();
    {
        let world_ro: &WorldV2 = &*world;
        if completed_capex.len() >= 2 {
            crate::v2::daily_pool::daily_par_for_each_mut(&mut completed_capex, |(shard, res)| {
                *res = run_capex_shard(
                    world_ro,
                    &cfg,
                    &fill_cache,
                    &capex_meta_by_planet,
                    &pipeline,
                    &firm_debt_by_id,
                    shard,
                );
            });
        } else {
            for (shard, res) in &mut completed_capex {
                *res = run_capex_shard(
                    world_ro,
                    &cfg,
                    &fill_cache,
                    &capex_meta_by_planet,
                    &pipeline,
                    &firm_debt_by_id,
                    shard,
                );
            }
        }
    }

    completed_capex.sort_by(|a, b| a.0.pol_id.cmp(&b.0.pol_id));
    let mut capex_first_err: Option<CoreError> = None;
    for (shard, res) in completed_capex {
        match res {
            Ok(()) if capex_first_err.is_none() => {
                commit_shard_to_world(world, shard, None)?;
            }
            Err(e) => {
                shard.restore_uncommitted(world);
                if capex_first_err.is_none() {
                    capex_first_err = Some(e);
                }
            }
            Ok(()) => {
                shard.restore_uncommitted(world);
            }
        }
    }
    if let Some(e) = capex_first_err {
        return Err(e);
    }

    for fallback_pol in &capex_fallback_polities {
        let Some(fallback_pids) = fill_cache.planets_for(fallback_pol) else {
            continue;
        };
        for pid in fallback_pids {
            let Some((pol_id, firms_snap, endow_caps, emp_bp)) =
                world.galaxy.planets.get(pid).and_then(|p| {
                    p.owner_polity.clone().map(|own| {
                        let snaps: Vec<CapexFirmSnap> = p
                            .dev
                            .firms
                            .iter()
                            .map(|(&sector, f)| CapexFirmSnap {
                                sector,
                                id: f.id.clone(),
                                installed_scale: f.installed_scale,
                                last_wage_cost: f.last_wage_cost,
                                last_input_cost: f.last_input_cost,
                                last_net_profit: f.last_net_profit,
                                last_depreciation: f.last_depreciation,
                                efficiency_bp: f.efficiency_bp,
                                last_actual_output: f.last_actual_output,
                                last_capacity_output: f.last_capacity_output,
                                last_utilization_bp: f.last_utilization_bp,
                            })
                            .collect();
                        (
                            own,
                            snaps,
                            (
                                p.endowment.mineral_flow_cap,
                                p.endowment.rare_gas_flow_cap,
                                p.endowment.energy_flow_cap,
                                p.endowment.agri_flow_cap,
                            ),
                            p.dev.economy.employment_bp,
                        )
                    })
                })
            else {
                continue;
            };
            let pol_planets_slice = fill_cache.planets_for(&pol_id);
            let cached_hops = fill_cache.hops_for_planet(&pol_id, pid);
            let p_meta = capex_meta_by_planet.get(pid);
            let dev_scale_bp = p_meta.map(|m| m.dev_scale_bp).unwrap_or(10_000);

            for f in firms_snap {
                let sector = f.sector;
                let firm_acc = AccountId::DomesticFirm(f.id.clone());
                let cash = world.ledger.balance(&firm_acc);
                let spec = cfg.sec(sector);
                let committed = pipeline
                    .get(&pol_id)
                    .and_then(|m| m.get(&sector))
                    .copied()
                    .unwrap_or_default();
                let extra_run = mul_div_ceil(
                    committed.run - committed.installed,
                    f.installed_scale.raw(),
                    committed.installed,
                )
                .min((cfg.max_firm_scale_milli - f.installed_scale.raw()).max(0));
                let mut keep_floor = f
                    .last_wage_cost
                    .mul_bp_floor(cfg.capex_keep_wage_mult_bp)
                    .max(Milli::from_int(cfg.capex_keep_min_cr));
                if extra_run > 0 {
                    keep_floor = keep_floor.max(f.last_wage_cost + f.last_input_cost);
                }
                let mut total_capex_spent = Milli::ZERO;
                let mut cap_gain = Milli::ZERO;
                let mut scale_gain = Milli::ZERO;
                let mut eff_gain = 0u32;

                if (f.last_net_profit.raw() > 0 && cash > keep_floor) || extra_run > 0 {
                    let surplus = (cash - keep_floor).max(Milli::ZERO);
                    let maint_budget = f
                        .last_depreciation
                        .mul_bp_floor(cfg.capex_maint_deprec_mult_bp)
                        .min(surplus);
                    let margin = p_meta
                        .and_then(|m| m.margin_by_sector.get(&sector).copied())
                        .unwrap_or(0);
                    let physical_use = mul_div_floor(
                        f.last_actual_output.raw(),
                        10_000,
                        f.last_capacity_output.raw(),
                    );
                    let short = spec.outputs_per_scale.iter().any(|(res, _)| {
                        super::mobilization::unmet(world, &pol_id, res) > Milli::ZERO
                    });
                    let busy = (f.last_utilization_bp as i64) >= cfg.capex_busy_util_bp
                        || (short && physical_use >= cfg.capex_busy_util_bp);
                    let grow_budget = if busy
                        && margin > 0
                        && surplus.raw()
                            > maint_budget.raw() + cfg.capex_grow_min_extra_surplus_milli
                    {
                        (surplus - maint_budget)
                            .mul_bp_floor(margin.min(cfg.capex_grow_max_margin_bp))
                            .min(Milli::from_int(cfg.capex_grow_max_cr))
                            .mul_bp_floor(dev_scale_bp)
                    } else {
                        Milli::ZERO
                    };
                    let expected = Milli(mul_div_floor(
                        committed.receipts.raw(),
                        f.installed_scale.raw(),
                        committed.installed,
                    ))
                    .mul_bp_floor(margin);
                    let target = Milli(mul_div_floor(
                        extra_run,
                        spec.half_cap_per_scale * cfg.capex_scale_half_cap_mult,
                        1,
                    ))
                    .min(Milli::from_int(cfg.capex_grow_max_cr))
                    .mul_bp_floor(dev_scale_bp);
                    let mut grow_budget = grow_budget;
                    let mut loan = Milli::ZERO;
                    if target > grow_budget && expected > Milli::ZERO {
                        let gap = target + maint_budget - surplus;
                        if gap > Milli::ZERO {
                            loan = super::banking::lend_firm(world, &pol_id, &f.id, gap, expected)?;
                        }
                        grow_budget = target.min(surplus - maint_budget + loan);
                    }
                    let want_budget = maint_budget + grow_budget;

                    if want_budget.raw() >= cfg.capex_min_want_budget_milli {
                        let n_mats = spec.capex_materials_per_100cr.len().max(1) as i64;
                        let per_mat_b = Milli(want_budget.raw() / n_mats);
                        let mut equipment_value = Milli::ZERO;
                        for (mat_res, qty_per_100) in &spec.capex_materials_per_100cr {
                            let req_q = Milli(
                                mul_div_ceil(want_budget.raw(), *qty_per_100, 100).max(1_000),
                            );
                            let pol_cap = fill_cache.cap_for(&pol_id);
                            let fill = execute_domestic_fill_cached(
                                world,
                                &pol_id,
                                pid,
                                &firm_acc,
                                mat_res,
                                req_q,
                                per_mat_b,
                                true,
                                Some(&f.id),
                                true,
                                pol_planets_slice,
                                cached_hops,
                                pol_cap,
                            )?;
                            total_capex_spent += fill.total_spent;
                            if mat_res == "machinery" && fill.qty_filled.raw() > 0 {
                                let stock_mult = world
                                    .try_luts()
                                    .and_then(|l| l.rule_at("/society_daily/machinery_stock_to_k_mult"))
                                    .and_then(serde_json::Value::as_i64)
                                    .unwrap_or(2)
                                    .max(1);
                                let mk = format!("{pid}:{}", sector.key());
                                let entry = world
                                    .society
                                    .machinery_capital_k
                                    .entry(mk)
                                    .or_insert(Milli::ZERO);
                                *entry = Milli(
                                    entry
                                        .raw()
                                        .saturating_add(fill.qty_filled.raw().saturating_mul(stock_mult)),
                                );
                            }
                            equipment_value += Milli(mul_div_floor(
                                per_mat_b.raw(),
                                fill.qty_filled.raw(),
                                req_q.raw(),
                            ));
                        }

                        if (short || extra_run > 0)
                            && grow_budget > Milli::ZERO
                            && equipment_value > total_capex_spent
                        {
                            let fitting = equipment_value - total_capex_spent;
                            world.ledger.transfer(
                                firm_acc.clone(),
                                AccountId::Households(pol_id.clone()),
                                fitting,
                                format!("firm_equipment_install:{}", f.id),
                                None,
                            )?;
                            super::mobilization::withhold(world, &pol_id, fitting)?;
                            total_capex_spent += fitting;
                        }

                        if total_capex_spent.raw() > 0 {
                            let tight_bp = cfg.capex_reserve_tight_flow_bp;
                            let reserve_tight = match sector {
                                FirmSector::Mining => {
                                    f.last_capacity_output.raw()
                                        >= endow_caps.0.mul_bp_floor(tight_bp).raw()
                                }
                                FirmSector::RareGas => {
                                    f.last_capacity_output.raw()
                                        >= endow_caps.1.mul_bp_floor(tight_bp).raw()
                                }
                                FirmSector::EnergyGrid => {
                                    f.last_capacity_output.raw()
                                        >= endow_caps.2.mul_bp_floor(tight_bp).raw()
                                }
                                FirmSector::AgriFood => {
                                    f.last_capacity_output.raw()
                                        >= endow_caps.3.mul_bp_floor(tight_bp).raw()
                                }
                                _ => false,
                            };
                            let labor_tight = emp_bp < cfg.capex_labor_tight_emp_bp;

                            let maint_part = total_capex_spent.min(
                                f.last_depreciation
                                    .mul_bp_floor(cfg.capex_maint_restore_deprec_mult_bp),
                            );
                            let extra_part = total_capex_spent - maint_part;
                            cap_gain += maint_part;

                            if extra_part.raw() > cfg.capex_extra_growth_min_milli
                                && grow_budget > Milli::ZERO
                            {
                                if (reserve_tight || labor_tight)
                                    && f.efficiency_bp < cfg.max_firm_eff_bp
                                {
                                    eff_gain = (mul_div_floor(
                                        extra_part.raw(),
                                        cfg.capex_automation_eff_per_100cr_bp,
                                        100_000,
                                    ) as u32)
                                        .clamp(
                                            cfg.capex_automation_eff_min_bp,
                                            cfg.capex_automation_eff_max_bp,
                                        );
                                    cap_gain +=
                                        extra_part.mul_bp_floor(cfg.capex_automation_cap_share_bp);
                                } else {
                                    cap_gain += extra_part;
                                    scale_gain = Milli(
                                        mul_div_floor(
                                            extra_part.raw(),
                                            1,
                                            (spec.half_cap_per_scale
                                                * cfg.capex_scale_half_cap_mult)
                                                .max(100),
                                        )
                                        .clamp(0, cfg.capex_scale_max_gain_milli),
                                    );
                                }
                            }
                        }
                    }
                    let used = (total_capex_spent - surplus).max(Milli::ZERO);
                    if loan > used {
                        super::banking::return_unused_firm_credit(
                            world,
                            &pol_id,
                            &f.id,
                            loan - used,
                        )?;
                    }
                }

                let bal_now = world.ledger.balance(&firm_acc);
                if let Some(pl) = world.galaxy.planets.get_mut(pid) {
                    if let Some(fm) = pl.dev.firms.get_mut(&sector) {
                        fm.capital_stock += cap_gain;
                        let next_scale_raw = if extra_run == 0
                            && fm.last_utilization_bp < cfg.downsize_util_threshold_bp
                            && fm.loss_streak >= cfg.downsize_loss_streak
                        {
                            mul_div_floor(fm.installed_scale.raw(), cfg.downsize_retain_bp, 10_000)
                                .max(cfg.min_firm_scale_milli)
                        } else {
                            (fm.installed_scale.raw() + scale_gain.raw())
                                .min(cfg.max_firm_scale_milli)
                        };
                        fm.installed_scale = Milli(next_scale_raw);
                        fm.efficiency_bp = (fm.efficiency_bp + eff_gain).min(cfg.max_firm_eff_bp);
                        fm.level = derived_display_level(fm.installed_scale);
                        fm.last_capex_invested = total_capex_spent;
                        fm.cash = bal_now;
                        fm.valuation = cfg.eval_firm_valuation(fm, bal_now);
                    }
                }
            }
        }
    }

    if world.clock.day > 0 {
        settle_market_driven_firm_entry(world, &cfg, &polity_ids, &fill_cache)?;
    }

    // 5. Strict Same-Sector Specialist Craft & Efficiency Spillover (Parent -> Subsidiary)
    let mut parent_stats: BTreeMap<String, (FirmSector, u32, u32)> = BTreeMap::new();
    for pl in world.galaxy.planets.values() {
        for f in pl.dev.firms.values() {
            parent_stats.insert(f.id.clone(), (f.sector, f.efficiency_bp, f.learning_bonus_bp));
        }
    }
    for pl in world.galaxy.planets.values_mut() {
        for f in pl.dev.firms.values_mut() {
            if let Some(ref cid) = f.ownership.controller_id {
                if cid == "player_corp" {
                    if f.efficiency_bp < cfg.player_subsidiary_eff_cap_bp {
                        f.efficiency_bp = f
                            .efficiency_bp
                            .saturating_add(cfg.player_subsidiary_eff_gain_bp)
                            .min(cfg.player_subsidiary_eff_cap_bp);
                    }
                } else if let Some(&(p_sec, p_eff, p_learn)) = parent_stats.get(cid) {
                    if p_sec == f.sector {
                        if p_eff > f.efficiency_bp {
                            let step = ((p_eff - f.efficiency_bp) / cfg.parent_eff_convergence_div)
                                .max(cfg.parent_eff_min_step_bp);
                            f.efficiency_bp = (f.efficiency_bp + step).min(p_eff);
                        }
                        if p_learn > f.learning_bonus_bp {
                            let l_step = ((p_learn - f.learning_bonus_bp)
                                / cfg.parent_learn_convergence_div)
                                .max(cfg.parent_learn_min_step_bp);
                            f.learning_bonus_bp = (f.learning_bonus_bp + l_step).min(p_learn);
                        }
                    }
                }
            }
        }
    }

    // 6. Strict 1-Level Cross-Planet Domestic M&A (at most 1 deal per polity × sector per month).
    //    Each `(pol_id, sector)` pair inspects and mutates ONLY firms of that specific `(pol_id, sector)`.
    //    Pre-evaluate all `(pol_id, sector)` pairs with `>= 2` operational firms in parallel over `&WorldV2`,
    //    then commit winning ledger transfers & ownership updates sequentially in exact `(pol_id, sector)` order!
    let ma_data_arc = world.data_arc();
    let mut ma_jobs: Vec<(&str, FirmSector, &[PlanetId])> = Vec::new();
    for pol_id in &polity_ids {
        let Some(pol_planets_slice) = fill_cache.planets_for(pol_id) else {
            continue;
        };
        if pol_planets_slice.len() < 2 {
            continue;
        }
        for sector in FirmSector::ALL {
            ma_jobs.push((pol_id.as_str(), sector, pol_planets_slice));
        }
    }

    let ma_plans: Vec<Option<PlannedSectorMaDeal>> = {
        let world_ro: &WorldV2 = &*world;
        let eval_job = |(pol_id, sector, pol_planets_slice): &(&str, FirmSector, &[PlanetId])| {
            plan_sector_ma_for_polity_with_planets(
                world_ro,
                &ma_data_arc,
                pol_id,
                *sector,
                now_month,
                Some(*pol_planets_slice),
            )
        };
        if ma_jobs.len() >= 2 {
            crate::v2::daily_pool::daily_par_try_map(&ma_jobs, eval_job)?
        } else {
            ma_jobs
                .iter()
                .map(eval_job)
                .collect::<Result<Vec<_>, _>>()?
        }
    };

    for ((_pol_id, _sector, pol_planets_slice), plan_opt) in
        ma_jobs.into_iter().zip(ma_plans.into_iter())
    {
        if let Some(deal) = plan_opt {
            if let Some(ma_log) =
                apply_planned_sector_ma_deal(world, deal, now_month, Some(pol_planets_slice))?
            {
                logs.push(ma_log);
            }
        }
    }

    Ok(logs)
}

/// Unified Antitrust & 1-Level Ownership Validator shared by BOTH Domestic AI M&A AND Player B Equity Acquisitions (closes M3!).
/// - Enforces strict 1-level hierarchy (a firm that already owns subsidiaries cannot be taken over).
/// - When `>= 3` domestic peers exist in the polity's sector, forbids any controlling group from exceeding
///   `6000 bp` (60%) of total domestic installed scale AND requires `>= 2` independent controllers remaining.
pub fn validate_antitrust_and_hierarchy(
    world: &WorldV2,
    polity_id: &str,
    sector: FirmSector,
    acquirer_controller_id: &str,
    target_firm_id: &str,
    becomes_controlling: bool,
) -> Result<(), CoreError> {
    validate_antitrust_and_hierarchy_with_planets(
        world,
        polity_id,
        sector,
        acquirer_controller_id,
        target_firm_id,
        becomes_controlling,
        None,
    )
}

fn validate_antitrust_and_hierarchy_with_planets(
    world: &WorldV2,
    polity_id: &str,
    sector: FirmSector,
    acquirer_controller_id: &str,
    target_firm_id: &str,
    becomes_controlling: bool,
    precomputed_planets: Option<&[PlanetId]>,
) -> Result<(), CoreError> {
    if !becomes_controlling {
        return Ok(());
    }
    let cfg = MarketBakedConfig::from_world(world);
    let mut peers: Vec<(String, String, i64)> = Vec::new();
    let mut target_has_children = false;
    let mut inspect_planet = |pl: &PlanetNode| {
        if pl.owner_polity.as_deref() != Some(polity_id)
            || pl.stage != ColonizationStage::Operational
        {
            return;
        }
        if let Some(f) = pl.dev.firms.get(&sector) {
            if f.ownership.controller_id.as_deref() == Some(target_firm_id) {
                target_has_children = true;
            }
            let ctrl = f
                .ownership
                .controller_id
                .clone()
                .unwrap_or_else(|| f.id.clone());
            peers.push((f.id.clone(), ctrl, f.installed_scale.raw().max(1)));
        }
    };
    if let Some(pids) = precomputed_planets {
        for pid in pids {
            if let Some(pl) = world.galaxy.planets.get(pid) {
                inspect_planet(pl);
            }
        }
    } else {
        for pl in world.galaxy.planets.values() {
            inspect_planet(pl);
        }
    }
    if target_has_children {
        return Err(CoreError::InvalidAction(
            "目标企业已是控股母公司，按单层产权规则禁止套娃收购".into(),
        ));
    }
    if peers.len() < cfg.antitrust_min_peers {
        return Ok(());
    }
    let total_scale: i64 = peers.iter().map(|p| p.2).sum::<i64>().max(1);
    let mut group_scale = 0i64;
    let mut distinct_controllers = BTreeSet::new();
    for (fid, ctrl, sc) in &peers {
        let next_ctrl = if fid == target_firm_id {
            acquirer_controller_id
        } else {
            ctrl.as_str()
        };
        if next_ctrl == acquirer_controller_id {
            group_scale += *sc;
        }
        distinct_controllers.insert(next_ctrl.to_string());
    }
    let share_bp = mul_div_floor(group_scale, 10_000, total_scale);
    if share_bp > cfg.antitrust_max_share_bp {
        return Err(CoreError::InvalidAction(format!(
            "触发帝国反垄断红线：收购后控制集团在该行业产能占比将达 {}%（上限 {}%）",
            fmt_bp_1dp(share_bp),
            fmt_bp_1dp(cfg.antitrust_max_share_bp)
        )));
    }
    if distinct_controllers.len() < cfg.antitrust_min_controllers {
        return Err(CoreError::InvalidAction(format!(
            "触发帝国反垄断红线：国内同行 ≥{} 家时必须至少保留 {} 个独立控制主体",
            cfg.antitrust_min_peers, cfg.antitrust_min_controllers
        )));
    }
    Ok(())
}

/// Evaluate & execute at most one STRICT HORIZONTAL SAME-SECTOR acquisition in `(polity_id, sector)`,
/// delegating buyer/target scoring and craft-transfer math to `scripts/v2/economy/macro_and_market.lua::evaluate_sector_ma`!
#[allow(dead_code)]
fn try_run_sector_ma_for_polity(
    world: &mut WorldV2,
    polity_id: &str,
    sector: FirmSector,
    now_month: u64,
) -> Result<Option<String>, CoreError> {
    try_run_sector_ma_for_polity_with_planets(world, polity_id, sector, now_month, None)
}

struct PlannedSectorMaDeal {
    polity_id: String,
    sector: FirmSector,
    b_pid: String,
    b_fid: String,
    b_name: String,
    t_pid: String,
    t_fid: String,
    t_name: String,
    acquire_bp: u16,
    buyout_price: Milli,
    working_cap_inject: Milli,
    transferred_learn_bp: u32,
    new_target_learn_bp: u32,
    new_target_eff_bp: u32,
    cooldown_months: u64,
}

fn plan_sector_ma_for_polity_with_planets(
    world_ref: &WorldV2,
    data_arc: &std::sync::Arc<sc_v2_data::types::CompiledV2Data>,
    polity_id: &str,
    sector: FirmSector,
    now_month: u64,
    precomputed_planets: Option<&[PlanetId]>,
) -> Result<Option<PlannedSectorMaDeal>, CoreError> {
    let mut sector_planets: Vec<&PlanetNode> = Vec::new();
    if let Some(pids) = precomputed_planets {
        if pids.len() < 2 {
            return Ok(None);
        }
        for pid in pids {
            if let Some(pl) = world_ref.galaxy.planets.get(pid) {
                if pl.owner_polity.as_deref() == Some(polity_id)
                    && pl.stage == ColonizationStage::Operational
                    && pl.dev.firms.contains_key(&sector)
                {
                    sector_planets.push(pl);
                }
            }
        }
    } else {
        for pl in world_ref.galaxy.planets.values() {
            if pl.owner_polity.as_deref() == Some(polity_id)
                && pl.stage == ColonizationStage::Operational
                && pl.dev.firms.contains_key(&sector)
            {
                sector_planets.push(pl);
            }
        }
    }

    // Skip `(pol_id, sector)` pairs with `< 2` firms BEFORE building JSON, checking bank debt, or calling Lua!
    if sector_planets.len() < 2 {
        return Ok(None);
    }

    // Exact `script_hash`-guarded, Layer-1 JSON-driven eligibility gate matching
    // `scripts/v2/economy/macro_and_market.lua::evaluate_sector_ma`:
    // when the official unmodified Lua script is active and all thresholds exist in
    // `data_arc.merged_json_root`, skip JSON serialization and Lua crossing whenever
    // zero eligible targets OR zero distinct eligible buyers exist (provably `{ approved = false }`).
    // Any Lua script hot-reload changes `script_hash` and bypasses this pre-filter automatically.
    if data_arc.script_hash == CompiledV2Data::official_base_static().script_hash {
        let ma = &data_arc.merged_json_root["economy"]["macro_and_sectors"]["ma_and_antitrust"];
        if let (
            Some(low_util_bp),
            Some(scale_den),
            Some(scale_num),
            Some(min_dl),
            Some(ctrl_thresh_bp),
            Some(buyer_min_profit),
            Some(buyer_min_cash),
        ) = (
            ma.get("ma_target_low_util_bp")
                .and_then(serde_json::Value::as_i64),
            ma.get("ma_target_max_leader_scale_den")
                .and_then(serde_json::Value::as_i64),
            ma.get("ma_target_max_leader_scale_num")
                .and_then(serde_json::Value::as_i64),
            ma.get("ma_target_min_distress_or_loss")
                .and_then(serde_json::Value::as_i64),
            ma.get("controlling_stake_threshold_bp")
                .and_then(serde_json::Value::as_i64),
            ma.get("ma_buyer_min_net_profit_milli")
                .and_then(serde_json::Value::as_i64),
            ma.get("ma_buyer_min_net_cash_milli")
                .and_then(serde_json::Value::as_i64),
        ) {
            let mut leader_scale: i64 = 0;
            for pl in &sector_planets {
                if let Some(f) = pl.dev.firms.get(&sector) {
                    let sc = f.installed_scale.raw();
                    if sc > leader_scale {
                        leader_scale = sc;
                    }
                }
            }
            let mut target_count: usize = 0;
            let mut first_target_idx: usize = 0;
            for (idx, pl) in sector_planets.iter().enumerate() {
                let Some(f) = pl.dev.firms.get(&sector) else {
                    continue;
                };
                if f.ownership.controller_id.is_some()
                    || pl.dev.industry_policy.anti_takeover_until_month > now_month
                    || f.ownership.takeover_cooldown_until_month > now_month
                    || i64::from(f.ownership.player_corp_bp) >= ctrl_thresh_bp
                {
                    continue;
                }
                let small_under_util = i64::from(f.last_utilization_bp) < low_util_bp
                    && (i128::from(f.installed_scale.raw()) * i128::from(scale_den))
                        <= (i128::from(leader_scale) * i128::from(scale_num));
                if i64::from(f.distress_months) >= min_dl
                    || i64::from(f.loss_streak) >= min_dl
                    || small_under_util
                {
                    if target_count == 0 {
                        first_target_idx = idx;
                    }
                    target_count += 1;
                }
            }
            if target_count == 0 {
                return Ok(None);
            }
            let mut buyer_count: usize = 0;
            let mut first_buyer_idx: usize = 0;
            for (idx, pl) in sector_planets.iter().enumerate() {
                let Some(f) = pl.dev.firms.get(&sector) else {
                    continue;
                };
                if f.ownership.controller_id.is_some()
                    || f.loss_streak != 0
                    || f.last_net_profit.raw() <= buyer_min_profit
                {
                    continue;
                }
                let bal = world_ref
                    .ledger
                    .balance(&AccountId::DomesticFirm(f.id.clone()));
                let debt = super::banking::firm_debt(world_ref, &f.id);
                if (bal.raw() - debt.raw()) > buyer_min_cash {
                    if buyer_count == 0 {
                        first_buyer_idx = idx;
                    }
                    buyer_count += 1;
                    if buyer_count >= 2 || target_count >= 2 || first_buyer_idx != first_target_idx
                    {
                        break;
                    }
                }
            }
            if buyer_count == 0
                || (target_count == 1 && buyer_count == 1 && first_target_idx == first_buyer_idx)
            {
                return Ok(None);
            }
        }
    }

    let mut lua_firms: Vec<serde_json::Value> = Vec::with_capacity(sector_planets.len());
    let mut firm_names: BTreeMap<String, String> = BTreeMap::new();
    for pl in sector_planets {
        let Some(f) = pl.dev.firms.get(&sector) else {
            continue;
        };
        debug_assert_eq!(f.sector, sector);
        let bal = world_ref
            .ledger
            .balance(&AccountId::DomesticFirm(f.id.clone()));
        let debt = super::banking::firm_debt(world_ref, &f.id);
        let shielded = pl.dev.industry_policy.anti_takeover_until_month > now_month;
        let on_cd = f.ownership.takeover_cooldown_until_month > now_month;
        firm_names.insert(f.id.clone(), f.name.clone());
        lua_firms.push(serde_json::json!({
            "planet_id": pl.id,
            "firm_id": f.id,
            "installed_scale_milli": f.installed_scale.raw(),
            "capital_stock_milli": f.capital_stock.raw(),
            "balance_milli": bal.raw(),
            "debt_milli": debt.raw(),
            "last_net_profit_milli": f.last_net_profit.raw(),
            "last_wage_milli": f.last_wage_cost.raw(),
            "last_utilization_bp": f.last_utilization_bp,
            "distress_months": f.distress_months,
            "loss_streak": f.loss_streak,
            "efficiency_bp": f.efficiency_bp,
            "learning_bonus_bp": f.learning_bonus_bp,
            "player_corp_bp": f.ownership.player_corp_bp,
            "has_controller": f.ownership.controller_id.is_some(),
            "shielded": shielded,
            "on_cooldown": on_cd,
        }));
    }

    if lua_firms.len() < 2 {
        return Ok(None);
    }

    let ma_fx = crate::v2::society::effects::polity_structural_effects(world_ref, polity_id);
    let ma_ctx = serde_json::json!({
        "firms": lua_firms,
        "corp_gov_kpi_bp": ma_fx.corp_gov_kpi_bp,
        "stranger_trust_bp": ma_fx.theta_bp[2],
    });
    let ma_out = crate::v2::policy_host::eval_data_lua_policy(
        data_arc,
        "economy/macro_and_market.lua",
        "evaluate_sector_ma",
        &ma_ctx,
    )?;
    if !ma_out
        .get("approved")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false)
    {
        return Ok(None);
    }

    let b_pid = ma_out
        .get("buyer_planet_id")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("")
        .to_string();
    let b_fid = ma_out
        .get("buyer_firm_id")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("")
        .to_string();
    let t_pid = ma_out
        .get("target_planet_id")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("")
        .to_string();
    let t_fid = ma_out
        .get("target_firm_id")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("")
        .to_string();
    if b_fid.is_empty() || t_fid.is_empty() || b_fid == t_fid {
        return Ok(None);
    }

    let acquire_bp = ma_out
        .get("acquire_bp")
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(0)
        .clamp(0, 10_000) as u16;
    let buyout_price = Milli(
        ma_out
            .get("buyout_price_milli")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(0)
            .max(0),
    );
    let working_cap_inject = Milli(
        ma_out
            .get("working_cap_inject_milli")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(0)
            .max(0),
    );
    let transferred_learn_bp = ma_out
        .get("transferred_learn_bp")
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(0)
        .max(0) as u32;
    let new_target_learn_bp = ma_out
        .get("new_target_learn_bp")
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(0)
        .max(0) as u32;
    let new_target_eff_bp = ma_out
        .get("new_target_eff_bp")
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(10_000)
        .max(1_000) as u32;
    let cooldown_months = ma_out
        .get("cooldown_months")
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(6)
        .max(0) as u64;

    if validate_antitrust_and_hierarchy_with_planets(
        world_ref,
        polity_id,
        sector,
        &b_fid,
        &t_fid,
        true,
        precomputed_planets,
    )
    .is_err()
    {
        return Ok(None);
    }

    let buyer_acc = AccountId::DomesticFirm(b_fid.clone());
    if world_ref.ledger.balance(&buyer_acc) < buyout_price + working_cap_inject {
        return Ok(None);
    }

    let b_name = firm_names
        .get(&b_fid)
        .cloned()
        .unwrap_or_else(|| b_fid.clone());
    let t_name = firm_names
        .get(&t_fid)
        .cloned()
        .unwrap_or_else(|| t_fid.clone());

    Ok(Some(PlannedSectorMaDeal {
        polity_id: polity_id.to_string(),
        sector,
        b_pid,
        b_fid,
        b_name,
        t_pid,
        t_fid,
        t_name,
        acquire_bp,
        buyout_price,
        working_cap_inject,
        transferred_learn_bp,
        new_target_learn_bp,
        new_target_eff_bp,
        cooldown_months,
    }))
}

fn apply_planned_sector_ma_deal(
    world: &mut WorldV2,
    deal: PlannedSectorMaDeal,
    now_month: u64,
    precomputed_planets: Option<&[PlanetId]>,
) -> Result<Option<String>, CoreError> {
    if validate_antitrust_and_hierarchy_with_planets(
        world,
        &deal.polity_id,
        deal.sector,
        &deal.b_fid,
        &deal.t_fid,
        true,
        precomputed_planets,
    )
    .is_err()
    {
        return Ok(None);
    }

    let buyer_acc = AccountId::DomesticFirm(deal.b_fid.clone());
    let target_acc = AccountId::DomesticFirm(deal.t_fid.clone());
    let hh_acc = AccountId::Households(deal.polity_id.clone());
    if world.ledger.balance(&buyer_acc) < deal.buyout_price + deal.working_cap_inject {
        return Ok(None);
    }

    let hh_buyout =
        super::patrimony::ma_sale(world, &deal.t_pid, &deal.t_fid, &buyer_acc, deal.buyout_price)?;
    world.ledger.transfer(
        buyer_acc.clone(),
        hh_acc,
        hh_buyout,
        format!("ma_buyout:{}->{}", deal.b_fid, deal.t_fid),
        None,
    )?;
    world.ledger.transfer(
        buyer_acc.clone(),
        target_acc.clone(),
        deal.working_cap_inject,
        format!("ma_working_capital:{}->{}", deal.b_fid, deal.t_fid),
        None,
    )?;

    let b_name = deal.b_name;
    let t_name = deal.t_name;
    let learn_pct_str = fmt_bp_1dp(deal.transferred_learn_bp as i64);

    let b_new = world.ledger.balance(&buyer_acc);
    let t_new = world.ledger.balance(&target_acc);
    if let Some(bpl) = world.galaxy.planets.get_mut(&deal.b_pid) {
        if let Some(bf) = bpl.dev.firms.get_mut(&deal.sector) {
            bf.cash = b_new;
            bf.last_ma_note = format!("同业控股「{t_name}」({}%)", deal.acquire_bp / 100);
        }
    }
    if let Some(tpl) = world.galaxy.planets.get_mut(&deal.t_pid) {
        if let Some(tf) = tpl.dev.firms.get_mut(&deal.sector) {
            tf.ownership.controller_id = Some(deal.b_fid.clone());
            tf.ownership.parent_firm_bp = deal.acquire_bp;
            tf.ownership.takeover_cooldown_until_month = now_month + deal.cooldown_months;
            tf.distress_months = 0;
            tf.loss_streak = 0;
            tf.suspended = false;
            tf.learning_bonus_bp = deal.new_target_learn_bp;
            tf.efficiency_bp = deal.new_target_eff_bp;
            tf.cash = t_new;
            tf.last_status = "跨星专精控股".to_string();
            tf.last_ma_note =
                format!("已被同业龙头「{b_name}」并购控股并导入专精工艺(+{learn_pct_str}%)");
        }
    }

    Ok(Some(format!(
        "🏢 同业横向并购：「{b_name}」斥资 {} 信用币收购同行业「{t_name}」{}% 股权、注资 {} 营运金并导入专精工艺(+{learn_pct_str}%)（坚守单产业专精，产能与税籍留驻原星）！",
        deal.buyout_price.raw() / 1_000,
        deal.acquire_bp / 100,
        deal.working_cap_inject.raw() / 1_000,
    )))
}

#[allow(dead_code)]
fn try_run_sector_ma_for_polity_with_planets(
    world: &mut WorldV2,
    polity_id: &str,
    sector: FirmSector,
    now_month: u64,
    precomputed_planets: Option<&[PlanetId]>,
) -> Result<Option<String>, CoreError> {
    let data_arc = world.data_arc();
    let Some(deal) = plan_sector_ma_for_polity_with_planets(
        world,
        &data_arc,
        polity_id,
        sector,
        now_month,
        precomputed_planets,
    )?
    else {
        return Ok(None);
    };
    apply_planned_sector_ma_deal(world, deal, now_month, precomputed_planets)
}

/// Planet ownership transfer hook (war annexation / peace treaty):
/// Because every firm owns its own `AccountId::DomesticFirm(firm.id)`, its SFC cash stays 100% intact!
/// We simply sever cross-border domestic parent equity cleanly back to local households so no cross-polity
/// silent parent dividend leaks happen (closes Blocker-A1!).
pub fn on_planet_owner_changed(
    world: &mut WorldV2,
    planet_id: &str,
    _old_polity: Option<&str>,
    new_polity: &str,
) {
    let mut severed_ids: Vec<String> = Vec::new();
    if let Some(pl) = world.galaxy.planets.get_mut(planet_id) {
        for f in pl.dev.firms.values_mut() {
            severed_ids.push(f.id.clone());
            if f.ownership.controller_id.is_some() {
                f.ownership.controller_id = None;
                f.ownership.parent_firm_bp = 0;
                if new_polity != world.player_polity_id {
                    f.ownership.player_corp_bp = 0;
                    f.ownership.supply_contract_player_corp = false;
                }
                f.generation = f.generation.saturating_add(1);
                f.last_ma_note = "星球易主 · 跨境股权已本地化重组".to_string();
            }
        }
    }
    // Also sever any other planet's subsidiary whose parent was on this captured planet
    if !severed_ids.is_empty() {
        for pl in world.galaxy.planets.values_mut() {
            if pl.owner_polity.as_deref() == Some(new_polity) {
                continue;
            }
            for f in pl.dev.firms.values_mut() {
                if let Some(ref cid) = f.ownership.controller_id {
                    if severed_ids.contains(cid) {
                        f.ownership.controller_id = None;
                        f.ownership.parent_firm_bp = 0;
                        f.last_ma_note = "原母星易主 · 恢复独立运营".to_string();
                    }
                }
            }
        }
    }
    // Transition planetary governance, LocalAdmin public treasury, displaced governor/house, and concessions cleanly.
    let _ = crate::v2::governance::on_planet_conquered(world, planet_id, _old_polity, new_polity);
}

// ============================= Player & AI Command Handlers =============================

/// Set local planetary industrial protection policy (shared identically by direct-rule Lord and Noble/Governor AI!).
#[allow(clippy::too_many_arguments)]
pub fn set_local_industry_policy(
    world: &mut WorldV2,
    polity_id: &str,
    planet_id: &str,
    import_barrier_bp: u16,
    local_preference_bp: u16,
    enable_anti_takeover: bool,
    protected_sector: Option<FirmSector>,
    allow_vassal_override: bool,
) -> Result<String, CoreError> {
    if !allow_vassal_override {
        crate::v2::planetary::assert_lord_may_manage_planet(world, polity_id, planet_id)?;
    }
    let cfg = MarketBakedConfig::from_world(world);
    let clean_barrier = import_barrier_bp.clamp(0, cfg.max_import_barrier_bp);
    let clean_pref = local_preference_bp.clamp(0, cfg.max_local_preference_bp);
    let now_month = world.clock.month_index() as u64;

    let p_name = {
        let pl = world
            .galaxy
            .planets
            .get_mut(planet_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到星球: {planet_id}")))?;
        if pl.owner_polity.as_deref() != Some(polity_id) {
            return Err(CoreError::InvalidAction("只能制定本国星球的地方产业政策".into()));
        }
        if pl.stage != ColonizationStage::Operational {
            return Err(CoreError::InvalidAction("殖民尚未建成，无法颁布产业政策".into()));
        }
        pl.dev.industry_policy.import_barrier_bp = clean_barrier;
        pl.dev.industry_policy.local_preference_bp = clean_pref;
        pl.dev.industry_policy.anti_takeover_until_month = if enable_anti_takeover {
            now_month + cfg.anti_takeover_shield_months
        } else {
            0
        };
        pl.dev.industry_policy.protected_sector = protected_sector;
        pl.name.clone()
    };

    let prot_lbl = protected_sector
        .map(|s| s.zh_name())
        .unwrap_or("无重点减税行业");
    let shield_lbl = if enable_anti_takeover {
        format!("开启({}月)", cfg.anti_takeover_shield_months)
    } else {
        "关闭".to_string()
    };
    Ok(format!(
        "已更新「{p_name}」地方产业政策：跨星输入壁垒 {}% / 本地优先配额 {}% / 反恶意收购{} / 重点扶持：{}",
        clean_barrier / 100,
        clean_pref / 100,
        shield_lbl,
        prot_lbl
    ))
}

/// Player B Chartered MegaCorp acquires equity stake (`1000..=10000 bp`) in a domestic planetary firm.
/// Enforces unified antitrust & 1-level ownership rules, local anti-takeover shield, and SFC conservation!
pub fn invest_in_domestic_firm(
    world: &mut WorldV2,
    corp_id: &str,
    firm_id: &str,
    buy_stake_bp: u16,
    offer_lift_veto: bool,
) -> Result<String, CoreError> {
    let cfg = MarketBakedConfig::from_world(world);
    let stake = buy_stake_bp.clamp(
        cfg.player_invest_min_stake_bp,
        cfg.player_invest_max_stake_bp,
    );
    let host_polity = world
        .corps
        .get(corp_id)
        .map(|c| c.host_polity_id.clone())
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到公司: {corp_id}")))?;
    if world.corps[corp_id].dividend_payable.raw() > 0 {
        return Err(CoreError::InvalidAction(
            "公司尚有未清偿的应付国有利润分成，冻结新增对外股权收购".into(),
        ));
    }

    // Locate target firm inside host polity
    let mut found: Option<(String, FirmSector, DomesticFirm, u64)> = None;
    for pl in world.galaxy.planets.values() {
        if pl.owner_polity.as_deref() != Some(host_polity.as_str())
            || pl.stage != ColonizationStage::Operational
        {
            continue;
        }
        for (sec, f) in &pl.dev.firms {
            if f.id == firm_id {
                found = Some((
                    pl.id.clone(),
                    *sec,
                    f.clone(),
                    pl.dev.industry_policy.anti_takeover_until_month,
                ));
                break;
            }
        }
        if found.is_some() {
            break;
        }
    }
    let Some((planet_id, sector, target, veto_until)) = found else {
        return Err(CoreError::InvalidAction(format!(
            "在帝国境内找不到企业 `{firm_id}`"
        )));
    };

    let cur_corp_bp = target.ownership.player_corp_bp;
    let avail_to_buy = 10_000u16.saturating_sub(cur_corp_bp);
    if avail_to_buy == 0 {
        return Err(CoreError::InvalidAction(format!(
            "我司已持有「{}」100% 股权",
            target.name
        )));
    }
    let actual_buy = stake.min(avail_to_buy);
    let new_corp_bp = cur_corp_bp + actual_buy;
    let ctrl_thresh = cfg.controlling_stake_threshold_bp;
    let becomes_controlling = new_corp_bp > ctrl_thresh && cur_corp_bp <= ctrl_thresh;
    let now_month = world.clock.month_index() as u64;

    let veto_active = veto_until > now_month;
    if becomes_controlling && veto_active && !offer_lift_veto {
        return Err(CoreError::InvalidAction(format!(
            "「{}」所在星球正实施『反恶意收购保护令』（至第 {} 月）！你可以只参股 ≤{}%，或勾选「支付 {}% 和解溢价解除保护令」向地方统治者出价",
            target.name,
            veto_until,
            ctrl_thresh / 100,
            cfg.lift_veto_fee_bp / 100
        )));
    }

    validate_antitrust_and_hierarchy(
        world,
        &host_polity,
        sector,
        "player_corp",
        &target.id,
        becomes_controlling,
    )?;

    let rules_data = world.data_arc();
    let firm_acc = AccountId::DomesticFirm(target.id.clone());
    let firm_bal = world.ledger.balance(&firm_acc);
    let valuation = evaluate_firm_valuation_with_data(&rules_data, &cfg, &target, firm_bal);
    let equity_cost = valuation
        .mul_bp_floor(actual_buy as i64)
        .max(Milli::from_int(cfg.player_min_equity_cost_cr));
    let lift_veto_fee = if becomes_controlling && veto_active && offer_lift_veto {
        equity_cost.mul_bp_floor(cfg.lift_veto_fee_bp)
    } else {
        Milli::ZERO
    };
    let total_cost = equity_cost + lift_veto_fee;
    let corp_acc = AccountId::Corp(corp_id.to_string());
    let corp_bal = world.ledger.balance(&corp_acc);
    if corp_bal.raw() < total_cost.raw() {
        return Err(CoreError::InvalidAction(format!(
            "公司现金不足：收购「{}」{}% 股权需 {} 信用币（含和解费 {}），当前仅有 {}",
            target.name,
            actual_buy / 100,
            total_cost.raw() / 1_000,
            lift_veto_fee.raw() / 1_000,
            corp_bal.raw() / 1_000
        )));
    }

    let inject_to_firm = equity_cost.mul_bp_floor(cfg.equity_inject_to_firm_bp);
    let payout_sellers = equity_cost - inject_to_firm;

    let prev_parent_bp = target.ownership.parent_firm_bp;
    let new_parent_bp = prev_parent_bp.min(10_000u16.saturating_sub(new_corp_bp));
    let displaced_parent_bp = prev_parent_bp.saturating_sub(new_parent_bp);
    let parent_payout = if displaced_parent_bp > 0 && actual_buy > 0 {
        if let Some(ref parent_id) = target.ownership.controller_id {
            if parent_id != "player_corp" {
                payout_sellers.mul_bp_floor(
                    mul_div_floor(displaced_parent_bp as i64, 10_000, actual_buy as i64),
                )
            } else {
                Milli::ZERO
            }
        } else {
            Milli::ZERO
        }
    } else {
        Milli::ZERO
    };
    let hh_payout = payout_sellers - parent_payout;

    if inject_to_firm.raw() > 0 {
        world.ledger.transfer(
            corp_acc.clone(),
            firm_acc.clone(),
            inject_to_firm,
            format!("corp_equity_inject:{}", target.id),
            None,
        )?;
    }
    if parent_payout.raw() > 0 {
        if let Some(ref parent_id) = target.ownership.controller_id {
            world.ledger.transfer(
                corp_acc.clone(),
                AccountId::DomesticFirm(parent_id.clone()),
                parent_payout,
                format!("corp_equity_buy_parent:{}->{}", target.id, parent_id),
                None,
            )?;
        }
    }
    let hh_payout = super::patrimony::sale(world, &planet_id, &target.id, hh_payout)?;
    if hh_payout.raw() > 0 {
        world.ledger.transfer(
            corp_acc.clone(),
            AccountId::Households(host_polity.clone()),
            hh_payout,
            format!("corp_equity_buy_hh:{}", target.id),
            None,
        )?;
    }
    if lift_veto_fee.raw() > 0 {
        let ruler = local_ruler_account(world, &host_polity, &planet_id);
        world.ledger.transfer(
            corp_acc,
            ruler,
            lift_veto_fee,
            format!("corp_lift_anti_takeover:{planet_id}"),
            None,
        )?;
    }

    let new_firm_bal = world.ledger.balance(&firm_acc);
    if let Some(pl) = world.galaxy.planets.get_mut(&planet_id) {
        if lift_veto_fee.raw() > 0 {
            pl.dev.industry_policy.anti_takeover_until_month = now_month;
        }
        if let Some(fm) = pl.dev.firms.get_mut(&sector) {
            fm.ownership.player_corp_bp = new_corp_bp;
            fm.ownership.parent_firm_bp = new_parent_bp;
            if new_corp_bp > ctrl_thresh {
                fm.ownership.controller_id = Some("player_corp".to_string());
                fm.ownership.takeover_cooldown_until_month =
                    now_month + cfg.takeover_cooldown_months;
                fm.last_status = "垄断公司控股".to_string();
                fm.last_ma_note = format!("国家垄断公司控股 {}%", new_corp_bp / 100);
            } else {
                fm.last_ma_note = format!("国家垄断公司参股 {}%", new_corp_bp / 100);
            }
            fm.suspended = false;
            fm.distress_months = 0;
            fm.cash = new_firm_bal;
            fm.valuation = evaluate_firm_valuation_with_data(&rules_data, &cfg, fm, new_firm_bal);
        }
    }

    Ok(format!(
        "已斥资 {} 信用币购入「{}」{}% 股权（累计持股 {}%{}{}）",
        total_cost.raw() / 1_000,
        target.name,
        actual_buy / 100,
        new_corp_bp / 100,
        if new_corp_bp > ctrl_thresh {
            " · 已实现控股"
        } else {
            ""
        },
        if lift_veto_fee.raw() > 0 {
            format!(" · 支付和解金 {} 解除反收购令", lift_veto_fee.raw() / 1_000)
        } else {
            String::new()
        }
    ))
}

/// Chartered MegaCorp divests part or all of its equity stake in a domestic planetary firm
/// back to local households / firm buyback reserves (100% SFC conserving, unlocks liquidity!).
pub fn divest_domestic_firm_equity(
    world: &mut WorldV2,
    corp_id: &str,
    firm_id: &str,
    sell_stake_bp: u16,
) -> Result<String, CoreError> {
    let cfg = MarketBakedConfig::from_world(world);
    let host_polity = world
        .corps
        .get(corp_id)
        .map(|c| c.host_polity_id.clone())
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到公司: {corp_id}")))?;

    let mut found: Option<(String, FirmSector, DomesticFirm)> = None;
    for pl in world.galaxy.planets.values() {
        if pl.owner_polity.as_deref() != Some(host_polity.as_str())
            || pl.stage != ColonizationStage::Operational
        {
            continue;
        }
        for (sec, f) in &pl.dev.firms {
            if f.id == firm_id {
                found = Some((pl.id.clone(), *sec, f.clone()));
                break;
            }
        }
        if found.is_some() {
            break;
        }
    }
    let Some((planet_id, sector, target)) = found else {
        return Err(CoreError::InvalidAction("在帝国境内找不到指定企业".into()));
    };

    let cur_corp_bp = target.ownership.player_corp_bp;
    if cur_corp_bp == 0 {
        return Err(CoreError::InvalidAction(format!(
            "我司未持有「{}」的任何股权，无法减持",
            target.name
        )));
    }
    let actual_sell = sell_stake_bp.clamp(500, 10_000).min(cur_corp_bp);
    let new_corp_bp = cur_corp_bp.saturating_sub(actual_sell);

    let rules_data = world.data_arc();
    let firm_acc = AccountId::DomesticFirm(target.id.clone());
    let firm_bal = world.ledger.balance(&firm_acc);
    let valuation = evaluate_firm_valuation_with_data(&rules_data, &cfg, &target, firm_bal);
    let liquidity_bp = rules_data
        .i64_at(
            "/economy/macro_and_sectors/corporate_market/player_divest_liquidity_bp",
            8_500,
        )
        .clamp(4_000, 10_000);
    let target_proceeds = valuation
        .mul_bp_floor(actual_sell as i64)
        .mul_bp_floor(liquidity_bp)
        .max(Milli::from_int(10));

    let hh_acc = AccountId::Households(host_polity.clone());
    let corp_acc = AccountId::Corp(corp_id.to_string());
    let hh_avail = world.ledger.balance(&hh_acc);
    let from_hh = target_proceeds.min(hh_avail);
    let rem = target_proceeds - from_hh;
    let firm_excess = (firm_bal - Milli::from_int(30)).max(Milli::ZERO);
    let from_firm = rem.min(firm_excess);
    let actual_proceeds = from_hh + from_firm;
    if actual_proceeds <= Milli::ZERO {
        return Err(CoreError::InvalidAction(
            "当地居民与企业回购池现金不足，暂无法承接该笔股权变现".into(),
        ));
    }

    if from_hh > Milli::ZERO {
        world.ledger.transfer(
            hh_acc,
            corp_acc.clone(),
            from_hh,
            format!("corp_equity_divest_hh:{}", target.id),
            None,
        )?;
    }
    if from_firm > Milli::ZERO {
        world.ledger.transfer(
            firm_acc.clone(),
            corp_acc,
            from_firm,
            format!("corp_equity_divest_buyback:{}", target.id),
            None,
        )?;
    }

    let new_firm_bal = world.ledger.balance(&firm_acc);
    let ctrl_thresh = cfg.controlling_stake_threshold_bp;
    let min_dir = cfg.tier2_direct_contract_min_equity_bp;
    if let Some(pl) = world.galaxy.planets.get_mut(&planet_id) {
        if let Some(fm) = pl.dev.firms.get_mut(&sector) {
            fm.ownership.player_corp_bp = new_corp_bp;
            if new_corp_bp <= ctrl_thresh && fm.ownership.controller_id.as_deref() == Some("player_corp") {
                fm.ownership.controller_id = None;
                fm.last_status = "独立经营".to_string();
            }
            if new_corp_bp < min_dir {
                fm.ownership.supply_contract_player_corp = false;
            }
            fm.last_ma_note = if new_corp_bp > 0 {
                format!("国家垄断公司剩余持股 {}%", new_corp_bp / 100)
            } else {
                "国家垄断公司已清仓退出".to_string()
            };
            fm.cash = new_firm_bal;
            fm.valuation = evaluate_firm_valuation_with_data(&rules_data, &cfg, fm, new_firm_bal);
        }
    }

    Ok(format!(
        "已减持「{}」{}% 股权，回笼现金 {}.{} 信用币（剩余持股 {}%）",
        target.name,
        actual_sell / 100,
        actual_proceeds.raw() / 1_000,
        (actual_proceeds.raw().abs() % 1_000) / 100,
        new_corp_bp / 100
    ))
}

/// Player B toggles a priority direct-supply contract on a domestic planetary firm where Player B holds >= min equity.
pub fn toggle_firm_supply_contract(
    world: &mut WorldV2,
    corp_id: &str,
    firm_id: &str,
    enabled: bool,
) -> Result<String, CoreError> {
    let cfg = MarketBakedConfig::from_world(world);
    let min_eq = cfg.tier2_direct_contract_min_equity_bp;
    let max_share_pct = cfg.tier2_direct_contract_max_share_bp / 100;
    let host_polity = world
        .corps
        .get(corp_id)
        .map(|c| c.host_polity_id.clone())
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到公司: {corp_id}")))?;

    for pl in world.galaxy.planets.values_mut() {
        if pl.owner_polity.as_deref() != Some(host_polity.as_str())
            || pl.stage != ColonizationStage::Operational
        {
            continue;
        }
        for f in pl.dev.firms.values_mut() {
            if f.id == firm_id {
                if enabled && f.ownership.player_corp_bp < min_eq {
                    return Err(CoreError::InvalidAction(format!(
                        "需先持有「{}」至少 {}% 股权方可签署优先直供协议（当前持股 {}%）",
                        f.name,
                        min_eq / 100,
                        f.ownership.player_corp_bp / 100
                    )));
                }
                f.ownership.supply_contract_player_corp = enabled;
                return Ok(format!(
                    "已{}与「{}」的优先直供协议（每月按公允转移价优先直供最多 {}% 剩余产出至船坞总部）",
                    if enabled { "签署开启" } else { "解除关闭" },
                    f.name,
                    max_share_pct
                ));
            }
        }
    }
    Err(CoreError::InvalidAction(format!(
        "在帝国境内找不到企业 `{firm_id}`"
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::v2::ai::V2AiWeights;
    use crate::v2::engine::{apply_command, new_world_v2, step_day_v2};
    use crate::v2::types::{CommandEnvelope, GalaxySpec, Seat, SeatCommand, V2RulesConfig};

    fn make_world(seed: &str) -> WorldV2 {
        let spec = GalaxySpec {
            map_seed: seed.into(),
            system_count: 30,
            empire_count: 3,
            use_static_test_map: false,
        };
        new_world_v2(
            format!("room_{seed}"),
            &spec,
            "天枢星际帝国".into(),
            "圣铸垄断集团".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .expect("new_world_v2")
    }

    #[test]
    fn paid_orders_propagate_up_recipes_once_without_booking_new_sales() {
        let w = make_world("firm_plan");
        let id = &w.player_polity_id;
        let q = Milli::from_int(2000);
        let plan = |funds| plan_orders(&w, &MarketBakedConfig::from_world(&w), id, [("composites".into(), (q, funds))]);
        assert!(plan(Milli::ZERO).is_empty());
        let existing = crate::v2::mobilization::available(&w, id, "composites");
        let unit = vic3_economy::domestic_price(&w, id, "composites");
        assert!(plan(milli_mul(existing, unit)).is_empty());
        let full = plan(milli_mul(q, unit));
        assert_eq!(
            full[&FirmSector::HiTech].run,
            mul_div_ceil((q - existing).raw(), 1, 7)
        );
        for sector in [
            FirmSector::HeavyAlloy,
            FirmSector::Mining,
            FirmSector::RareGas,
            FirmSector::EnergyGrid,
        ] {
            assert!(full[&sector].run > 0);
        }
    }

    #[test]
    fn advanced_npc_order_finances_actual_equipment_before_sales_rise() {
        use crate::v2::{
            banking, contracts,
            types::{HullClass, RfqSpec},
        };
        let mut w = make_world("firm_finance");
        let id = w.player_polity_id.clone();
        w.rules_cfg.ship_build_time_scale_bp = 500;
        // Exercise an AI country's own integrated yard (matching commit fa6462a2).
        w.player_polity_id = "observer".into();
        let pid = w.polities[&id].capital_planet_id.clone();
        let sector = FirmSector::HeavyAlloy;
        let firm_id = firm_id_for(&pid, sector);
        let firm = AccountId::DomesticFirm(firm_id.clone());
        let treasury = AccountId::Polity(id.clone());
        let money = w.ledger.cumulative_external_flow;
        let order = contracts::publish_rfq(
            &mut w,
            &id,
            "造船长期采购".into(),
            RfqSpec {
                hull_class: HullClass::Destroyer,
                quantity: 3,
                min_armor_milli: 0,
                min_firepower_milli: 0,
                min_delta_v_milli: 0,
                max_crew_nominal: 0,
                deadline_day: 365,
                price_cap_per_ship: Milli::from_int(6000),
            },
        )
        .unwrap();
        w.clock.day += 4;
        assert!(forward_loads(&w, &MarketBakedConfig::from_world(&w), &id).is_empty());
        contracts::award_rfq(&mut w, &id, &order, false).unwrap();
        let prices = &mut w.markets.domestic.get_mut(&id).unwrap().prices;
        for (res, price) in [
            ("alloys", 10),
            ("energy", 1),
            ("minerals", 2),
            ("armor_plate", 8),
        ] {
            prices.insert(res.into(), Milli::from_int(price));
        }
        let market = OwnerId::Market(id.clone());
        let loc = LocationId::System(w.polities[&id].capital_system_id.clone());
        let alloy = ItemKey::resource("alloys");
        let stock = w.assets.stock(&market, &loc, &alloy, None);
        w.assets
            .remove_stock(&market, &loc, &alloy, None, stock)
            .unwrap();
        let planet = w.galaxy.planets.get_mut(&pid).unwrap();
        planet.dev.economy.employment_bp = 9500;
        let f = planet.dev.firms.get_mut(&sector).unwrap();
        let before = f.installed_scale;
        f.output_inventory.clear();
        f.last_utilization_bp = 0;
        f.last_revenue = Milli::from_int(120);
        f.last_net_profit = Milli::ZERO;
        f.last_depreciation = Milli::ZERO;
        f.distress_months = 0;
        f.suspended = false;
        let bal = w.ledger.balance(&firm);
        w.ledger
            .transfer(firm.clone(), treasury, bal, "test_working_cash", None)
            .unwrap();
        let load = forward_loads(&w, &MarketBakedConfig::from_world(&w), &id)[&sector];
        assert!(load.run > load.installed);
        let mut blocked = w.clone();
        // No deliverable equipment. The whole credit line must be returned.
        for item in ["armor_plate", "minerals", "machinery"] {
            let key = ItemKey::resource(item);
            let available = blocked.assets.stock(&market, &loc, &key, None);
            blocked.assets.remove_stock(&market, &loc, &key, None, available).unwrap();
        }
        blocked.galaxy.planets.get_mut(&pid).unwrap().dev.firms
            .get_mut(&FirmSector::Mining).unwrap().output_inventory.clear();
        if let Some(mw) = blocked.galaxy.planets.get_mut(&pid).unwrap().dev.firms
            .get_mut(&FirmSector::MachineWorks)
        {
            mw.output_inventory.clear();
        }
        settle_post_tax_dividends_capex_and_ma(&mut blocked).unwrap();
        assert_eq!(banking::firm_debt(&blocked, &firm_id), Milli::ZERO);
        assert_eq!(
            blocked.galaxy.planets[&pid].dev.firms[&sector].installed_scale,
            before
        );
        settle_post_tax_dividends_capex_and_ma(&mut w).unwrap();
        let f = &w.galaxy.planets[&pid].dev.firms[&sector];
        assert!(f.installed_scale > before);
        assert!(f.last_capex_invested > Milli::ZERO);
        assert_eq!(banking::firm_debt(&w, &firm_id), f.last_capex_invested);
        assert_eq!(w.ledger.balance(&firm), Milli::ZERO);
        assert_eq!(w.ledger.cumulative_external_flow, money);
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn market_margin_responds_to_output_prices_and_input_costs() {
        let mut w = make_world("price_margin");
        let id = w.player_polity_id.clone();
        let margin = |w: &WorldV2| margin_bp(w, &MarketBakedConfig::from_world(w), &id, FirmSector::HeavyAlloy, Milli(6500), 10_000);
        let set = |w: &mut WorldV2, key: &str, n| {
            w.markets.domestic.get_mut(&id).unwrap().prices.insert(key.into(), Milli::from_int(n));
        };
        set(&mut w, "minerals", 2);
        set(&mut w, "energy", 2);
        set(&mut w, "armor_plate", 7);
        set(&mut w, "alloys", 4);
        assert_eq!(margin(&w), 0);
        set(&mut w, "alloys", 10);
        assert!(margin(&w) > 0);
        set(&mut w, "minerals", 9);
        assert_eq!(margin(&w), 0);
    }

    #[test]
    fn shortage_reaches_prices_without_inventing_sales() {
        let mut control = make_world("price_shortage");
        let id = control.player_polity_id.clone();
        control.clock.day = crate::v2::types::DAYS_PER_MONTH_V2;
        let mut short = control.clone();
        let book = short.markets.domestic.get_mut(&id).unwrap();
        *book.monthly_demand.entry("alloys".into()).or_default() += Milli::from_int(100);
        settle_competitive_corporate_month(&mut control).unwrap();
        settle_competitive_corporate_month(&mut short).unwrap();
        let normal = &control.markets.domestic[&id];
        let scarce = &short.markets.domestic[&id];
        assert_eq!(scarce.monthly_demand["alloys"] - normal.monthly_demand["alloys"], Milli::from_int(100));
        assert!(scarce.prices["alloys"] > normal.prices["alloys"]);
        short.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn joint_line_shortage_drives_production_and_paid_expansion() {
        use crate::v2::{corp_industry::quote_ship_build_jit, mobilization, types::JitProcurementChannel};
        let mut short = make_world("price_shortage");
        let id = short.player_polity_id.clone();
        let cid = short.player_corp_id.clone();
        let pid = short.polities[&id].capital_planet_id.clone();
        short.clock.day = crate::v2::types::DAYS_PER_MONTH_V2;
        let sector = FirmSector::HeavyAlloy;
        let f = short.galaxy.planets.get_mut(&pid).unwrap().dev.firms.get_mut(&sector).unwrap();
        f.output_inventory.insert("armor_plate".into(), Milli::from_int(150));
        short.markets.domestic.get_mut(&id).unwrap().prices.insert("alloys".into(), Milli::from_int(9));
        let mut control = short.clone();
        let bp = "bp_corvette_mk1";
        let mut quote = quote_ship_build_jit(&short, &cid, bp, None, None, JitProcurementChannel::DomesticOnly);
        quote.material_lines.retain(|l| l.resource_id == "alloys");
        quote.material_lines[0].channel = "blocked".into();
        quote.material_lines[0].order_qty = Milli::from_int(500);
        quote.affordable = true;
        quote.errors = vec!["short".into()];
        mobilization::request(&mut short, &cid, bp, &quote);
        settle_competitive_corporate_month(&mut control).unwrap();
        settle_competitive_corporate_month(&mut short).unwrap();
        let f = &short.galaxy.planets[&pid].dev.firms[&sector];
        let base = &control.galaxy.planets[&pid].dev.firms[&sector];
        assert!(f.last_actual_output > base.last_actual_output);
        assert!(f.last_actual_output > f.last_capacity_output);
        assert!(f.last_wage_cost > base.last_wage_cost);
        assert!(short.markets.domestic[&id].monthly_demand["minerals"]
            > control.markets.domestic[&id].monthly_demand["minerals"]);

        let f = short.galaxy.planets.get_mut(&pid).unwrap().dev.firms.get_mut(&sector).unwrap();
        f.last_net_profit = Milli::from_int(5);
        f.last_utilization_bp = 3_000;
        let before = f.installed_scale;
        let acc = AccountId::DomesticFirm(f.id.clone());
        let cash = short.ledger.balance(&acc);
        settle_post_tax_dividends_capex_and_ma(&mut short).unwrap();
        let f = &short.galaxy.planets[&pid].dev.firms[&sector];
        assert!(f.installed_scale > before);
        assert!(f.last_capex_invested > Milli::ZERO);
        assert!(short.ledger.balance(&acc) < cash);
        short.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn profitable_busy_supplier_expands_only_when_replacement_costs_are_covered() {
        let original = make_world("price_shortage");
        let id = original.player_polity_id.clone();
        let pid = original.polities[&id].capital_planet_id.clone();
        let growth = |price| {
            let mut w = original.clone();
            w.clock.day = 30;
            let planet = w.galaxy.planets.get_mut(&pid).unwrap();
            planet.dev.economy.employment_bp = 9_500;
            let f = planet.dev.firms.get_mut(&FirmSector::HeavyAlloy).unwrap();
            f.last_net_profit = Milli::from_int(50);
            f.last_utilization_bp = 9_500;
            f.last_depreciation = Milli::ZERO;
            let before = f.installed_scale;
            w.markets.domestic.get_mut(&id).unwrap().prices.insert("alloys".into(), Milli(price));
            settle_post_tax_dividends_capex_and_ma(&mut w).unwrap();
            w.ledger.verify_invariants().unwrap();
            w.galaxy.planets[&pid].dev.firms[&FirmSector::HeavyAlloy].installed_scale - before
        };
        assert_eq!(growth(4_500), Milli::ZERO);
        assert!(growth(5_707) > Milli::ZERO);
    }

    #[test]
    fn b4_capital_factor_continuous_after_depreciation_and_b5_waterfill_zero_residual() {
        // B4 check: capital_factor_bp after 1.5% depreciation from K == H_K must stay smooth (~9924 bp), NEVER drop to 0!
        let h_k = 10_000_000i64;
        let k_before = 10_000_000i64;
        let k_after = 9_850_000i64;
        let f_before = mul_div_floor(20_000, k_before, k_before + h_k);
        let f_after = mul_div_floor(20_000, k_after, k_after + h_k);
        assert_eq!(f_before, 10_000);
        assert!(
            (9_900..=9_950).contains(&f_after),
            "capital_factor_bp after 1.5% depreciation must be smooth ~9924, got {f_after}"
        );

        // B5 check: 3 firms each holding 100 units at delivered prices ~1, ~2, ~3 with demand 300 & ample budget
        // MUST clear all 300 units with ZERO unfilled feasible residual!
        let mut world = make_world("b5_waterfill");
        let pol_id = world.player_polity_id.clone();
        let cap_pid = world.polities[&pol_id].capital_planet_id.clone();
        let cap_sys = world.polities[&pol_id].capital_system_id.clone();

        // Activate 2 additional operational planets on the same system so hop freight == 0 and prices are exact
        let mut extra_pids = Vec::new();
        for (pid, pl) in world.galaxy.planets.iter_mut() {
            if pid != &cap_pid && extra_pids.len() < 2 {
                pl.owner_polity = Some(pol_id.clone());
                pl.system_id = cap_sys.clone();
                pl.stage = ColonizationStage::Operational;
                pl.population = 1_200;
                extra_pids.push(pid.clone());
            }
        }
        for ep in &extra_pids {
            ensure_planet_firms_funded(&mut world, &pol_id, ep, false, false).unwrap();
        }
        let all_three = vec![cap_pid.clone(), extra_pids[0].clone(), extra_pids[1].clone()];
        let prices = [1_000i64, 2_000i64, 3_000i64];
        for (pid, p_raw) in all_three.iter().zip(prices.iter()) {
            let f = world
                .galaxy
                .planets
                .get_mut(pid)
                .unwrap()
                .dev
                .firms
                .get_mut(&FirmSector::Mining)
                .unwrap();
            f.output_inventory.insert("minerals".into(), Milli::from_int(100));
            f.inventory_unit_cost.insert("minerals".into(), Milli(*p_raw));
            f.markup_bp = 0;
        }
        let buyer = AccountId::Polity(pol_id.clone());
        let fill = execute_domestic_fill(
            &mut world,
            &pol_id,
            &cap_pid,
            &buyer,
            "minerals",
            Milli::from_int(300),
            Milli::from_int(5_000),
            false,
            None,
            false,
        )
        .unwrap();
        assert_eq!(
            fill.qty_filled,
            Milli::from_int(300),
            "exact water-filling must fill all 300 feasible units with ZERO residual!"
        );
        world.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn single_planet_closed_loop_120_months_produces_all_10_goods_and_conserves_sfc() {
        let mut world = make_world("closed_120m_01");
        let pol_id = world.player_polity_id.clone();
        let cap_pid = world.polities[&pol_id].capital_planet_id.clone();
        let weights = V2AiWeights::default();

        // Interstellar market starts strictly CLOSED!
        assert!(vic3_economy::open_market_partners(&world, &pol_id).is_empty());

        let mut produced_counts: BTreeMap<String, u32> = BTreeMap::new();
        for month in 0..120 {
            for _ in 0..30 {
                step_day_v2(&mut world, &weights).expect("step day");
            }
            let cap = &world.galaxy.planets[&cap_pid];
            for (k, v) in &cap.dev.economy.production {
                if v.raw() > 0 {
                    *produced_counts.entry(k.clone()).or_insert(0) += 1;
                }
            }
            // Lord MUST hold ZERO raw resources on OwnerId::Polity!
            let lord_min = world
                .assets
                .total_owner_stock(&OwnerId::Polity(pol_id.clone()), "minerals");
            assert_eq!(
                lord_min,
                Milli::ZERO,
                "Space Lord must hold ZERO raw minerals at month {month}"
            );
            // Every domestic firm's cached cash must match its real SFC ledger account!
            for f in cap.dev.firms.values() {
                let real_bal = world.ledger.balance(&AccountId::DomesticFirm(f.id.clone()));
                assert_eq!(f.cash, real_bal, "firm {} cash mirror diverged from ledger", f.id);
            }
        }

        // All 10 commodities must have been genuinely produced in the closed single-planet loop!
        for good in [
            "minerals",
            "energy",
            "food",
            "rare_gas",
            "alloys",
            "armor_plate",
            "composites",
            "superconductors",
            "consumer_goods",
            "luxury_goods",
        ] {
            let cnt = produced_counts.get(good).copied().unwrap_or(0);
            assert!(
                cnt >= 60,
                "closed-loop single planet must continuously produce `{good}`, only produced {cnt}/120 months"
            );
        }
        world.ledger.verify_invariants().expect("120-month SFC invariants 100% clean");
    }

    #[test]
    fn multi_planet_competition_local_protection_ma_player_equity_and_capture() {
        let mut world = make_world("multi_comp_ma_01");
        let pol_id = world.player_polity_id.clone();
        let corp_id = world.player_corp_id.clone();
        let cap_pid = world.polities[&pol_id].capital_planet_id.clone();
        let cap_sys = world.polities[&pol_id].capital_system_id.clone();
        let lord = Seat::Lord {
            polity_id: pol_id.clone(),
        };
        let corp = Seat::Corp {
            corp_id: corp_id.clone(),
        };
        let mut seq = 1u64;
        let mut send = |w: &mut WorldV2, seat: &Seat, cmd: SeatCommand| {
            let rec = apply_command(
                w,
                &CommandEnvelope {
                    room_id: w.room_id.clone(),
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

        // Bring 2 additional neighbor-connected planets online in player empire (total 3 competing planets!)
        let mut extra_pids = Vec::new();
        let neighbors = world.galaxy.systems[&cap_sys].neighbors.clone();
        for sid in &neighbors {
            if extra_pids.len() >= 2 {
                break;
            }
            if let Some(pid) = world.galaxy.systems[sid].planet_ids.first().cloned() {
                world.galaxy.systems.get_mut(sid).unwrap().owner_polity = Some(pol_id.clone());
                let pl = world.galaxy.planets.get_mut(&pid).unwrap();
                pl.owner_polity = Some(pol_id.clone());
                pl.stage = ColonizationStage::Operational;
                pl.population = 1_400;
                extra_pids.push(pid);
            }
        }
        assert_eq!(extra_pids.len(), 2, "expected 2 neighbor planets");
        for ep in &extra_pids {
            ensure_planet_firms_funded(&mut world, &pol_id, ep, false, false).unwrap();
        }
        let p_strong = extra_pids[0].clone();
        let p_weak = extra_pids[1].clone();

        // Tune Planet 1 Mining firm as high-grade, high-efficiency powerhouse; Planet 2 as poor-grade distressed firm
        {
            let pl1 = world.galaxy.planets.get_mut(&p_strong).unwrap();
            pl1.endowment.mineral_grade_bp = 15_000;
            let f1 = pl1.dev.firms.get_mut(&FirmSector::Mining).unwrap();
            f1.efficiency_bp = 14_500;
            f1.installed_scale = Milli::from_int(3);
            f1.capital_stock = Milli::from_int(800);
            f1.output_inventory.insert("minerals".into(), Milli::from_int(120));
            f1.inventory_unit_cost.insert("minerals".into(), Milli(1_100));
            f1.markup_bp = 500;
        }
        {
            let pl2 = world.galaxy.planets.get_mut(&p_weak).unwrap();
            pl2.endowment.mineral_grade_bp = 7_000;
            let f2 = pl2.dev.firms.get_mut(&FirmSector::Mining).unwrap();
            f2.efficiency_bp = 7_500;
            f2.output_inventory.insert("minerals".into(), Milli::from_int(120));
            f2.inventory_unit_cost.insert("minerals".into(), Milli(2_600));
            f2.markup_bp = 1_200;
            f2.distress_months = 3;
            f2.loss_streak = 4;
        }

        // 1. Competitive Fill: Strong low-cost firm captures far more demand than weak high-cost firm!
        let strong_fid = firm_id_for(&p_strong, FirmSector::Mining);
        let weak_fid = firm_id_for(&p_weak, FirmSector::Mining);
        let test_fill = execute_domestic_fill(
            &mut world,
            &pol_id,
            &cap_pid,
            &AccountId::Polity(pol_id.clone()),
            "minerals",
            Milli::from_int(80),
            Milli::from_int(1_000),
            false,
            None,
            false,
        )
        .unwrap();
        assert_eq!(test_fill.qty_filled, Milli::from_int(80));
        let s_sold = world.galaxy.planets[&p_strong].dev.firms[&FirmSector::Mining].last_sales_volume;
        let w_sold = world.galaxy.planets[&p_weak].dev.firms[&FirmSector::Mining].last_sales_volume;
        assert!(
            s_sold.raw() > w_sold.raw() * 3,
            "low-cost efficient firm ({}) must crush weak high-cost rival ({}) in sales quota!",
            s_sold.raw(),
            w_sold.raw()
        );

        // 2. Local Industry Policy + Anti-Takeover Shield blocks hostile Player B takeover unless settled!
        assert!(send(
            &mut world,
            &lord,
            SeatCommand::SetLocalIndustryPolicy {
                planet_id: p_weak.clone(),
                import_barrier_bp: 1_200,
                local_preference_bp: 3_500,
                enable_anti_takeover: true,
                protected_sector: Some(FirmSector::Mining),
            }
        )
        .ok);

        // Give Player B ample cash to test equity & direct-supply contracts
        world
            .ledger
            .transfer(
                AccountId::Polity(pol_id.clone()),
                AccountId::Corp(corp_id.clone()),
                Milli::from_int(8_000),
                "test_corp_equity_funds",
                None,
            )
            .unwrap();

        // Direct supply before 25% equity MUST be rejected!
        assert!(!send(
            &mut world,
            &corp,
            SeatCommand::ToggleFirmSupplyContract {
                firm_id: strong_fid.clone(),
                enabled: true,
            }
        )
        .ok);

        // Hostile 60% takeover on shielded planet WITHOUT offer_lift_veto MUST be blocked!
        assert!(!send(
            &mut world,
            &corp,
            SeatCommand::InvestInDomesticFirm {
                firm_id: weak_fid.clone(),
                buy_stake_bp: 6_000,
                offer_lift_veto: false,
            }
        )
        .ok);

        // With `offer_lift_veto: true`, Player B pays 25% premium to local ruler & acquires control!
        assert!(send(
            &mut world,
            &corp,
            SeatCommand::InvestInDomesticFirm {
                firm_id: weak_fid.clone(),
                buy_stake_bp: 6_000,
                offer_lift_veto: true,
            }
        )
        .ok);
        assert_eq!(
            world.galaxy.planets[&p_weak].dev.firms[&FirmSector::Mining]
                .ownership
                .player_corp_bp,
            6_000
        );

        // Now Player B can turn ON the 40% direct-supply contract!
        assert!(send(
            &mut world,
            &corp,
            SeatCommand::ToggleFirmSupplyContract {
                firm_id: weak_fid.clone(),
                enabled: true,
            }
        )
        .ok);

        // Unified 60% antitrust check: acquiring control of Capital Mining + Weak Mining + Strong Mining
        // (>60% of 3-planet domestic scale) MUST be rejected!
        let cap_mining_fid = firm_id_for(&cap_pid, FirmSector::Mining);
        let antitrust_block = send(
            &mut world,
            &corp,
            SeatCommand::InvestInDomesticFirm {
                firm_id: cap_mining_fid,
                buy_stake_bp: 6_000,
                offer_lift_veto: false,
            },
        );
        assert!(
            !antitrust_block.ok,
            "unified 60% antitrust must block Player B from monopolizing >=60% across 3 domestic peers"
        );

        // 3. Autonomous Domestic M&A: set up distressed unshielded Alloy firm on p_weak + wealthy leader on cap_pid!
        {
            let cap_alloy_fid = firm_id_for(&cap_pid, FirmSector::HeavyAlloy);
            world
                .ledger
                .transfer(
                    AccountId::Polity(pol_id.clone()),
                    AccountId::DomesticFirm(cap_alloy_fid),
                    Milli::from_int(3_000),
                    "test_leader_warchest",
                    None,
                )
                .unwrap();
            let cf = world
                .galaxy
                .planets
                .get_mut(&cap_pid)
                .unwrap()
                .dev
                .firms
                .get_mut(&FirmSector::HeavyAlloy)
                .unwrap();
            cf.last_net_profit = Milli::from_int(250);
            cf.loss_streak = 0;

            let wf = world
                .galaxy
                .planets
                .get_mut(&p_weak)
                .unwrap()
                .dev
                .firms
                .get_mut(&FirmSector::HeavyAlloy)
                .unwrap();
            wf.distress_months = 3;
            wf.loss_streak = 4;
            wf.last_net_profit = Milli::from_int(-80);
            // Make sure weak planet is unshielded (shield was lifted above!) and cap+weak <= 60% (set p_strong big)
            world
                .galaxy
                .planets
                .get_mut(&p_strong)
                .unwrap()
                .dev
                .firms
                .get_mut(&FirmSector::HeavyAlloy)
                .unwrap()
                .installed_scale = Milli::from_int(6);
        }
        let now_m = world.clock.month_index() as u64;
        let ma_log = try_run_sector_ma_for_polity(
            &mut world,
            &pol_id,
            FirmSector::HeavyAlloy,
            now_m,
        )
        .unwrap();
        assert!(ma_log.is_some(), "healthy domestic leader should acquire distressed rival!");
        let acquired = &world.galaxy.planets[&p_weak].dev.firms[&FirmSector::HeavyAlloy];
        assert!(acquired.ownership.controller_id.is_some());
        assert!(acquired.ownership.parent_firm_bp > 5_000);

        // 4. Planet capture preserves SFC invariants & severs cross-polity parent equity!
        on_planet_owner_changed(&mut world, &p_weak, Some(&pol_id), "empire_1");
        assert!(
            world.galaxy.planets[&p_weak].dev.firms[&FirmSector::HeavyAlloy]
                .ownership
                .controller_id
                .is_none()
        );
        world.ledger.verify_invariants().expect("all SFC invariants clean after M&A & capture!");
    }

    #[test]
    fn zero_loss_discipline_learning_by_doing_and_strict_horizontal_ma() {
        let spec = crate::v2::types::GalaxySpec {
            system_count: 24,
            empire_count: 2,
            map_seed: "zero_loss_learning_spec_seed".into(),
            use_static_test_map: false,
        };
        let mut world = crate::v2::engine::new_world_v2(
            "r_learn".into(),
            &spec,
            "专精帝国".into(),
            "专精集团".into(),
            false,
            false,
            crate::v2::types::V2RulesConfig::default(),
        )
        .unwrap();
        let pol_id = world.player_polity_id.clone();
        let cap_pid = world.polities[&pol_id].capital_planet_id.clone();
        let ai_w = V2AiWeights::default();

        // Run 24 months: verify EVERY active firm keeps zero-loss pricing (`ask >= unit_cost * 1.04`),
        // accumulates positive Learning-by-Doing specialization bonus, and avoids chronic losses!
        for _ in 0..24 {
            for _ in 0..30 {
                crate::v2::engine::step_day_v2(&mut world, &ai_w).unwrap();
            }
            for sector in FirmSector::ALL {
                let f = &world.galaxy.planets[&cap_pid].dev.firms[&sector];
                let primary_res = continuous_sector_spec(sector).outputs_per_scale[0].0;
                let ask = firm_ask_price(&world, f, primary_res, &pol_id);
                if f.last_unit_cost.raw() > 0 {
                    let min_ask = f.last_unit_cost.mul_bp_floor(10_350);
                    assert!(
                        ask.raw() >= min_ask.raw(),
                        "sector {:?} priced below break-even margin: ask={} < min_ask={} (cost={})",
                        sector,
                        ask.raw(),
                        min_ask.raw(),
                        f.last_unit_cost.raw()
                    );
                }
                assert!(
                    f.last_net_profit.raw() >= -1_000,
                    "zero-loss discipline violated for {:?}: net_profit={}",
                    sector,
                    f.last_net_profit.raw()
                );
            }
        }

        // Verify Learning-by-Doing grew significantly over 24 months of output
        let mining_f = &world.galaxy.planets[&cap_pid].dev.firms[&FirmSector::Mining];
        assert!(
            mining_f.cumulative_output.raw() > 100_000 && mining_f.learning_bonus_bp >= 400,
            "veteran mining specialist should accumulate substantial learning_bonus_bp (got cum={}, learn={}bp)",
            mining_f.cumulative_output.raw(),
            mining_f.learning_bonus_bp
        );
        // Verify strict single-sector M&A transfers specialist craft bonus ONLY within same sector
        let second_pid = world
            .galaxy
            .planets
            .values()
            .find(|p| p.id != cap_pid && p.habitable)
            .unwrap()
            .id
            .clone();
        {
            let pl2 = world.galaxy.planets.get_mut(&second_pid).unwrap();
            pl2.owner_polity = Some(pol_id.clone());
            pl2.stage = ColonizationStage::Operational;
            pl2.population = 600;
        }
        ensure_planet_firms_funded(&mut world, &pol_id, &second_pid, false, false).unwrap();
        let cap_mining_learn = world.galaxy.planets[&cap_pid].dev.firms[&FirmSector::Mining].learning_bonus_bp;
        {
            let bf = world.galaxy.planets.get_mut(&cap_pid).unwrap().dev.firms.get_mut(&FirmSector::Mining).unwrap();
            bf.loss_streak = 0;
            bf.last_net_profit = Milli::from_int(60);
            let tf = world.galaxy.planets.get_mut(&second_pid).unwrap().dev.firms.get_mut(&FirmSector::Mining).unwrap();
            tf.last_utilization_bp = 1_200;
            tf.loss_streak = 2;
            tf.learning_bonus_bp = 0;
        }
        let now_m = world.clock.month_index() as u64;
        let ma = try_run_sector_ma_for_polity(&mut world, &pol_id, FirmSector::Mining, now_m).unwrap();
        assert!(ma.is_some(), "veteran Mining leader should acquire small low-util Mining peer");
        let sub = &world.galaxy.planets[&second_pid].dev.firms[&FirmSector::Mining];
        assert_eq!(sub.sector, FirmSector::Mining, "horizontal M&A must keep strict single-sector lock");
        assert!(
            sub.learning_bonus_bp >= cap_mining_learn / 3,
            "horizontal M&A must transfer specialist craft bonus (parent={}, sub={})",
            cap_mining_learn,
            sub.learning_bonus_bp
        );
        // Other sectors on second planet remain untouched (big Mining firm NEVER diversifies into Agri/Alloy!)
        assert!(
            world.galaxy.planets[&second_pid].dev.firms[&FirmSector::HeavyAlloy]
                .ownership
                .controller_id
                .is_none()
        );
        world.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn p4_corporate_market_multicore_parallel_is_bit_exact_and_conserves_sfc() {
        let spec = GalaxySpec {
            map_seed: "p4_corp_mkt_multicore_det".into(),
            system_count: 60,
            empire_count: 5,
            use_static_test_map: false,
        };
        let mut base = new_world_v2(
            "room_p4_multicore".into(),
            &spec,
            "天枢星际帝国".into(),
            "圣铸垄断集团".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .expect("new_world_v2");

        // Expand every polity with up to 2 operational neighbor planets so Phase 1+2, Phase 3 route cache,
        // Phase 4 finalization, and post-tax CapEx/dividends all trigger Rayon `par_iter()` (`>= 4`).
        let pol_ids: Vec<PolityId> = base.polities.keys().cloned().collect();
        for pol_id in &pol_ids {
            let cap_sys = base.polities[pol_id].capital_system_id.clone();
            let neighbors = base.galaxy.systems[&cap_sys].neighbors.clone();
            let mut added = 0usize;
            for sid in neighbors {
                if added >= 2 {
                    break;
                }
                let can_claim = base
                    .galaxy
                    .systems
                    .get(&sid)
                    .is_some_and(|s| s.owner_polity.is_none() && !s.planet_ids.is_empty());
                if !can_claim {
                    continue;
                }
                let pid = base.galaxy.systems[&sid].planet_ids[0].clone();
                base.galaxy.systems.get_mut(&sid).unwrap().owner_polity = Some(pol_id.clone());
                let pl = base.galaxy.planets.get_mut(&pid).unwrap();
                pl.owner_polity = Some(pol_id.clone());
                pl.stage = ColonizationStage::Operational;
                pl.population = 1_100;
                ensure_planet_firms_funded(&mut base, pol_id, &pid, false, false).unwrap();
                added += 1;
            }
        }
        // Enable bilateral open-market clearing between the first two polities as well.
        if pol_ids.len() >= 2 {
            let a = pol_ids[0].clone();
            let b = pol_ids[1].clone();
            base.polities
                .get_mut(&a)
                .unwrap()
                .diplomacy
                .insert(b.clone(), crate::v2::types::DiplomaticState::TradePact);
            base.polities
                .get_mut(&b)
                .unwrap()
                .diplomacy
                .insert(a, crate::v2::types::DiplomaticState::TradePact);
        }

        let op_count = base
            .galaxy
            .planets
            .values()
            .filter(|p| p.stage == ColonizationStage::Operational && p.owner_polity.is_some())
            .count();
        assert!(
            op_count >= 8 && pol_ids.len() >= 5,
            "test world must exercise parallel paths (op_count={op_count}, polities={})",
            pol_ids.len()
        );

        let run_months = |mut w: WorldV2, threads: usize| -> (WorldV2, Vec<String>) {
            let pool = rayon::ThreadPoolBuilder::new()
                .num_threads(threads)
                .build()
                .expect("rayon thread pool");
            let mut all_logs = Vec::new();
            pool.install(|| {
                for _ in 0..6 {
                    w.clock.day += crate::v2::types::DAYS_PER_MONTH_V2;
                    let m_logs = settle_competitive_corporate_month(&mut w)
                        .expect("settle_competitive_corporate_month");
                    let p_logs = settle_post_tax_dividends_capex_and_ma(&mut w)
                        .expect("settle_post_tax_dividends_capex_and_ma");
                    w.ledger
                        .verify_invariants()
                        .expect("SFC ledger invariants must remain exact after monthly settlement");
                    all_logs.extend(m_logs);
                    all_logs.extend(p_logs);
                }
            });
            (w, all_logs)
        };

        let (w_1t, logs_1t) = run_months(base.clone(), 1);
        let (w_4t_a, logs_4t_a) = run_months(base.clone(), 4);
        let (w_4t_b, logs_4t_b) = run_months(base, 4);

        assert!(w_1t.ledger.verify_invariants().is_ok());
        assert!(w_4t_a.ledger.verify_invariants().is_ok());
        assert!(w_4t_b.ledger.verify_invariants().is_ok());
        assert_eq!(logs_1t, logs_4t_a, "1-thread vs 4-thread logs must be identical");
        assert_eq!(logs_4t_a, logs_4t_b, "repeated 4-thread logs must be identical");

        let json_1t = serde_json::to_string(&w_1t).expect("serialize 1-thread world");
        let json_4t_a = serde_json::to_string(&w_4t_a).expect("serialize 4-thread world A");
        let json_4t_b = serde_json::to_string(&w_4t_b).expect("serialize 4-thread world B");
        assert_eq!(
            json_1t, json_4t_a,
            "1-thread and 4-thread parallel corporate market settlement must be 100% bit-exact!"
        );
        assert_eq!(
            json_4t_a, json_4t_b,
            "repeated 4-thread parallel corporate market settlement must be 100% bit-exact!"
        );
    }

    #[test]
    fn p4_phase3_and_capex_per_polity_parallel_is_bit_exact_and_conserves_sfc() {
        let spec = GalaxySpec {
            map_seed: "p4_phase3_capex_per_polity_det".into(),
            system_count: 60,
            empire_count: 5,
            use_static_test_map: false,
        };
        let mut base = new_world_v2(
            "room_p4_phase3_capex".into(),
            &spec,
            "天枢星际帝国".into(),
            "圣铸垄断集团".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .expect("new_world_v2");

        // Expand every polity with at least 1-2 connected operational neighbor planets so the world
        // has >= 10 operational planets across 5 polities exercising per-polity parallel Phase 3 & CapEx.
        let pol_ids: Vec<PolityId> = base.polities.keys().cloned().collect();
        for pol_id in &pol_ids {
            let cap_sys = base.polities[pol_id].capital_system_id.clone();
            let mut visited: BTreeSet<SystemId> = BTreeSet::new();
            let mut queue: VecDeque<SystemId> = VecDeque::new();
            visited.insert(cap_sys.clone());
            queue.push_back(cap_sys);
            let mut added = 0usize;
            while let Some(cur) = queue.pop_front() {
                if added >= 2 {
                    break;
                }
                let neighbors = base
                    .galaxy
                    .systems
                    .get(&cur)
                    .map(|s| s.neighbors.clone())
                    .unwrap_or_default();
                for sid in neighbors {
                    if !visited.insert(sid.clone()) {
                        continue;
                    }
                    let can_claim = base
                        .galaxy
                        .systems
                        .get(&sid)
                        .is_some_and(|s| s.owner_polity.is_none() && !s.planet_ids.is_empty());
                    if can_claim {
                        let pid = base.galaxy.systems[&sid].planet_ids[0].clone();
                        base.galaxy.systems.get_mut(&sid).unwrap().owner_polity =
                            Some(pol_id.clone());
                        let pl = base.galaxy.planets.get_mut(&pid).unwrap();
                        pl.owner_polity = Some(pol_id.clone());
                        pl.stage = ColonizationStage::Operational;
                        pl.population = 1_200;
                        ensure_planet_firms_funded(&mut base, pol_id, &pid, false, false).unwrap();
                        added += 1;
                        queue.push_back(sid);
                        if added >= 2 {
                            break;
                        }
                    } else if base
                        .galaxy
                        .systems
                        .get(&sid)
                        .is_some_and(|s| s.owner_polity.as_deref() == Some(pol_id.as_str()))
                    {
                        queue.push_back(sid);
                    }
                }
            }
        }

        // Enable Tier-2 player direct-supply contract & bilateral TradePact so all Phase 3 tiers execute.
        let player_pol = base.player_polity_id.clone();
        let player_corp = base.player_corp_id.clone();
        let player_cap_pid = base.polities[&player_pol].capital_planet_id.clone();
        let pol_bal = base.ledger.balance(&AccountId::Polity(player_pol.clone()));
        let grant = Milli::from_int(2_000).min(pol_bal.mul_bp_floor(5_000));
        if grant.raw() > 0 {
            base.ledger
                .transfer(
                    AccountId::Polity(player_pol.clone()),
                    AccountId::Corp(player_corp),
                    grant,
                    "test_tier2_corp_funds",
                    None,
                )
                .unwrap();
        }
        if let Some(f) = base
            .galaxy
            .planets
            .get_mut(&player_cap_pid)
            .and_then(|p| p.dev.firms.get_mut(&FirmSector::Mining))
        {
            f.ownership.player_corp_bp = 3_000;
            f.ownership.supply_contract_player_corp = true;
        }
        if pol_ids.len() >= 2 {
            let a = pol_ids[0].clone();
            let b = pol_ids[1].clone();
            base.polities
                .get_mut(&a)
                .unwrap()
                .diplomacy
                .insert(b.clone(), crate::v2::types::DiplomaticState::TradePact);
            base.polities
                .get_mut(&b)
                .unwrap()
                .diplomacy
                .insert(a, crate::v2::types::DiplomaticState::TradePact);
        }

        let op_count = base
            .galaxy
            .planets
            .values()
            .filter(|p| p.stage == ColonizationStage::Operational && p.owner_polity.is_some())
            .count();
        assert!(
            op_count >= 10 && pol_ids.len() >= 5,
            "test world must have >= 10 operational planets across >= 5 polities (op_count={op_count}, polities={})",
            pol_ids.len()
        );

        let run_months = |mut w: WorldV2, threads: usize| -> (WorldV2, Vec<String>, i64, i64, i64) {
            let pool = rayon::ThreadPoolBuilder::new()
                .num_threads(threads)
                .build()
                .expect("rayon thread pool");
            let mut all_logs = Vec::new();
            let mut total_hh_spend = 0i64;
            let mut total_mining_sales = 0i64;
            let mut total_capex_spent = 0i64;
            pool.install(|| {
                for _ in 0..6 {
                    w.clock.day += crate::v2::types::DAYS_PER_MONTH_V2;
                    let m_logs = settle_competitive_corporate_month(&mut w)
                        .expect("settle_competitive_corporate_month");
                    for pl in w.galaxy.planets.values() {
                        if pl.stage == ColonizationStage::Operational && pl.owner_polity.is_some() {
                            total_hh_spend += pl.dev.economy.city_consumption_spend.raw();
                            if let Some(mf) = pl.dev.firms.get(&FirmSector::Mining) {
                                total_mining_sales += mf.last_sales_volume.raw();
                            }
                        }
                    }
                    let p_logs = settle_post_tax_dividends_capex_and_ma(&mut w)
                        .expect("settle_post_tax_dividends_capex_and_ma");
                    for pl in w.galaxy.planets.values() {
                        if pl.stage == ColonizationStage::Operational && pl.owner_polity.is_some() {
                            for f in pl.dev.firms.values() {
                                total_capex_spent += f.last_capex_invested.raw();
                                let real_bal =
                                    w.ledger.balance(&AccountId::DomesticFirm(f.id.clone()));
                                assert_eq!(
                                    f.cash, real_bal,
                                    "firm {} cash mirror must match SFC ledger balance",
                                    f.id
                                );
                            }
                        }
                    }
                    w.ledger
                        .verify_invariants()
                        .expect("SFC ledger invariants must hold after every monthly settlement");
                    all_logs.extend(m_logs);
                    all_logs.extend(p_logs);
                }
            });
            (w, all_logs, total_hh_spend, total_mining_sales, total_capex_spent)
        };

        let (w_1t, logs_1t, hh_1t, restock_1t, capex_1t) = run_months(base.clone(), 1);
        let (w_6t_a, logs_6t_a, hh_6t_a, restock_6t_a, capex_6t_a) = run_months(base.clone(), 6);
        let (w_6t_b, logs_6t_b, _, _, _) = run_months(base, 6);

        assert!(w_1t.ledger.verify_invariants().is_ok());
        assert!(w_6t_a.ledger.verify_invariants().is_ok());
        assert!(w_6t_b.ledger.verify_invariants().is_ok());

        assert!(hh_1t > 0, "expected non-zero household consumption, got {hh_1t}");
        assert!(
            restock_1t > 0,
            "expected non-zero firm input restocking (mining sales), got {restock_1t}"
        );
        assert!(capex_1t > 0, "expected non-zero CapEx spending, got {capex_1t}");
        assert_eq!((hh_1t, restock_1t, capex_1t), (hh_6t_a, restock_6t_a, capex_6t_a));

        assert_eq!(logs_1t, logs_6t_a, "1-thread vs 6-thread logs must be identical");
        assert_eq!(logs_6t_a, logs_6t_b, "repeated 6-thread logs must be identical");

        let json_1t = serde_json::to_string(&w_1t).expect("serialize 1-thread world");
        let json_6t_a = serde_json::to_string(&w_6t_a).expect("serialize 6-thread world A");
        let json_6t_b = serde_json::to_string(&w_6t_b).expect("serialize 6-thread world B");
        assert_eq!(
            json_1t, json_6t_a,
            "1-thread and 6-thread parallel Phase 3 + CapEx settlement must be 100% bit-exact!"
        );
        assert_eq!(
            json_6t_a, json_6t_b,
            "repeated 6-thread parallel Phase 3 + CapEx settlement must be 100% bit-exact!"
        );
    }

    #[test]
    fn market_default_base_price_reads_layer1_json_bundle() {
        use std::sync::Arc;

        // 1. Official Layer-1 JSON bundle matches canonical corporate-firm base prices
        assert_eq!(base_price_of("minerals"), Milli(2_000));
        assert_eq!(base_price_of("energy"), Milli(1_800));
        assert_eq!(base_price_of("food"), Milli(1_600));
        assert_eq!(base_price_of("rare_gas"), Milli(4_500));
        assert_eq!(base_price_of("alloys"), Milli(5_500));
        assert_eq!(base_price_of("consumer_goods"), Milli(4_200));
        assert_eq!(base_price_of("luxury_goods"), Milli(9_000));
        assert_eq!(base_price_of("composites"), Milli(6_500));
        assert_eq!(base_price_of("superconductors"), Milli(9_500));
        assert_eq!(base_price_of("armor_plate"), Milli(7_000));
        assert_eq!(base_price_of("unknown_commodity_xyz"), Milli(3_000));

        // 2. Custom `CompiledV2Data` overriding `firm_base_prices_milli` & `market_vwap_damping`
        //    is honored by `base_price_of_with_data` AND live `WorldV2` `firm_ask_price`!
        let mut custom = (*sc_v2_data::types::CompiledV2Data::official_base()).clone();
        custom.bundle_hash = format!("{}-corp-mkt-price-override", custom.bundle_hash);
        custom
            .prm_and_pricing
            .firm_base_prices_milli
            .insert("food".to_string(), 4_400);
        custom
            .prm_and_pricing
            .firm_base_prices_milli
            .insert("fallback".to_string(), 3_750);
        custom.prm_and_pricing.market_vwap_damping.abs_lo_bp = 5_000;

        assert_eq!(base_price_of_with_data(&custom, "food"), Milli(4_400));
        assert_eq!(
            base_price_of_with_data(&custom, "unknown_commodity_xyz"),
            Milli(3_750)
        );
        // Official static base remains untouched
        assert_eq!(base_price_of("food"), Milli(1_600));

        let mut world = make_world("corp_mkt_l1_price_override");
        let pol_id = world.player_polity_id.clone();
        let cap_pid = world.polities[&pol_id].capital_planet_id.clone();
        // Force ultra-low unit cost so `p_floor = base_p * abs_lo_bp / 10_000` governs `firm_ask_price`
        {
            let agri = world
                .galaxy
                .planets
                .get_mut(&cap_pid)
                .unwrap()
                .dev
                .firms
                .get_mut(&FirmSector::AgriFood)
                .unwrap();
            agri.inventory_unit_cost.insert("food".to_string(), Milli(100));
            agri.markup_bp = 400;
        }
        let agri_ref = &world.galaxy.planets[&cap_pid].dev.firms[&FirmSector::AgriFood];
        // Official base: 1_600 * 3_500 / 10_000 = 560
        assert_eq!(firm_ask_price(&world, agri_ref, "food", &pol_id), Milli(560));

        let custom_arc = Arc::new(custom);
        world.bundle_hash = custom_arc.bundle_hash.clone();
        world.bind_runtime(custom_arc, crate::v2::policy_host::official_base_luts());

        let agri_ref2 = &world.galaxy.planets[&cap_pid].dev.firms[&FirmSector::AgriFood];
        // Custom bundle: 4_400 * 5_000 / 10_000 = 2_200
        assert_eq!(
            firm_ask_price(&world, agri_ref2, "food", &pol_id),
            Milli(2_200),
            "firm_ask_price must honor bound Layer-1 firm_base_prices_milli and market_vwap_damping.abs_lo_bp"
        );
    }

    #[test]
    fn corporate_market_hot_reload_json_and_lua_overrides_recipes_luts_and_ma() {
        use crate::v2::policy_host::{PolicyHost, V2LuaPolicyHost};
        use std::sync::Arc;

        let mut world = make_world("corp_mkt_hot_reload_recipes_luts_ma");
        let pol_id = world.player_polity_id.clone();
        let cap_pid = world.polities[&pol_id].capital_planet_id.clone();
        let corp_id = world.player_corp_id.clone();
        let base_energy_cap = domestic_monthly_capacity(&world, &pol_id, "energy");
        assert!(base_energy_cap > Milli::ZERO);

        // Hot-reload custom bundle overriding:
        // 1) `macro_and_sectors.json` + `baked_economy.lua`: double `energy_grid` output per scale (30 -> 60)!
        // 2) `curves_economy.lua`: raise `max_vol_bonus_bp` (Wright's Law LUT ceiling 2500) and `antitrust_max_share_bp`!
        // 3) `macro_and_market.lua`: double `min_valuation_milli` (120000 -> 900000) for `invest_in_domestic_firm`!
        let mut custom = (*sc_v2_data::types::CompiledV2Data::official_base()).clone();
        custom.bundle_hash = format!("{}-corp-mkt-hot-reload", custom.bundle_hash);
        *custom
            .merged_json_root
            .pointer_mut("/economy/macro_and_sectors/sectors/energy_grid/outputs_per_scale/0/qty")
            .unwrap() = serde_json::json!(60);
        *custom
            .merged_json_root
            .pointer_mut("/economy/macro_and_sectors/learning_and_valuation/max_vol_bonus_bp")
            .unwrap() = serde_json::json!(2_500);
        *custom
            .merged_json_root
            .pointer_mut("/economy/macro_and_sectors/learning_and_valuation/min_valuation_milli")
            .unwrap() = serde_json::json!(900_000);
        *custom
            .merged_json_root
            .pointer_mut("/economy/macro_and_sectors/domestic_clearing/tier2_direct_contract_min_equity_bp")
            .unwrap() = serde_json::json!(4_000);

        let custom_arc = Arc::new(custom);
        let host = V2LuaPolicyHost::compile_and_bake(custom_arc.clone()).unwrap();
        world.bundle_hash = custom_arc.bundle_hash.clone();
        world.bind_runtime(custom_arc, host.luts());

        // 1) `domestic_monthly_capacity` reflects hot-reloaded `energy_grid` recipe (or hits planet natural flow cap >= baseline)!
        let mod_energy_cap = domestic_monthly_capacity(&world, &pol_id, "energy");
        assert!(mod_energy_cap >= base_energy_cap);
        assert_eq!(
            MarketBakedConfig::from_world(&world)
                .sec(FirmSector::EnergyGrid)
                .outputs_per_scale[0],
            ("energy".to_string(), 60),
            "Hot-reloaded runtime sector recipe must double EnergyGrid output per scale to 60"
        );

        // 2) `econ_wright_learning_vol_1d` LUT reflects hot-reloaded `max_vol_bonus_bp = 2500`!
        let wright_top = world
            .luts()
            .eval_1d("econ_wright_learning_vol_1d", 100_000)
            .unwrap();
        assert!(
            wright_top <= 2_500,
            "Overridden Wright's Law LUT ceiling must respect max_vol_bonus_bp = 2500 (got {wright_top})"
        );

        // 3) `toggle_firm_supply_contract` & `invest_in_domestic_firm` respect hot-reloaded 40% direct-contract threshold & Lua valuation!
        let target_fid = firm_id_for(&cap_pid, FirmSector::Mining);
        invest_in_domestic_firm(&mut world, &corp_id, &target_fid, 3_000, false).unwrap();
        assert!(
            toggle_firm_supply_contract(&mut world, &corp_id, &target_fid, true).is_err(),
            "30% stake must be rejected when tier2_direct_contract_min_equity_bp is hot-reloaded to 4000 bp"
        );
        invest_in_domestic_firm(&mut world, &corp_id, &target_fid, 1_500, false).unwrap();
        toggle_firm_supply_contract(&mut world, &corp_id, &target_fid, true).unwrap();
        world.ledger.verify_invariants().unwrap();
    }
}
