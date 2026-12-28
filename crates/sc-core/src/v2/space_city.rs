//! Phase 2 Million-Person Space-City Economy (`ShipboardFirms`) & Real-Money Planetary
//! `PortCall` Resupply (with 30-Day Civilian Subsistence Floor & Starport Berth Throughput Cap).
//!
//! Strict engineering invariants (`AGENTS.md` & Master Spec §5.1, §5.2, §7.1 #3):
//! - 100% pure-integer fixed-point arithmetic (`Milli(i64)` / `i64` / `i128` / `bp`), ZERO floats.
//! - Deterministic `BTreeMap` / `BTreeSet` iteration only, ZERO hash collections.
//! - Zero money creation post-genesis (`AccountId::External` is NEVER touched here):
//!   - Every `PortCall` purchase settles `ShipOwner -> AccountId::DomesticFirm(...)` (or
//!     `DomesticCorpPool` / `Households` fallback when no firm exists) + Port Harbour Dues
//!     `ShipOwner -> LocalAdmin / NobleHouse / Polity`.
//!   - Every onboard `ShipboardFirmEntry` settles through `AccountId::NpcEco("shipfirm:<ship_id>")`:
//!     planetary visitor spend (`Households -> shipfirm`), deck lease rent & shipboard sales tax
//!     (`shipfirm -> ShipOwner`), civilian wages (`shipfirm -> origin Households`), and military
//!     stipend (`ShipOwner -> origin Households`).
//!   - Destroyed/removed ships transfer any remaining `shipfirm:<ship_id>` working cash back to
//!     the owner (or households) before calling `world.ledger.close_account(...)` (SFC I4).
//! - Strict Dual-Hold Separation: `supply_hold` is physically and accounting-wise isolated from
//!   `trade_cargo_hold`; crew and onboard factories NEVER consume commercial cargo unless
//!   `ResupplyPolicy::EmergencyCargoDraw` is explicitly configured.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::hooks::CoreError;
use crate::milli::Milli;
use crate::v2::corporate_market::{
    firm_ask_price_with_cfg, local_ruler_account, MarketBakedConfig,
};
use crate::v2::ledger::Posting;
use crate::v2::planetary::civic_project_level;
use crate::v2::ship_blocks::{self, BlockChassisTier, FitOutKind, MacroBlockLayout};
use crate::v2::ship_cohorts::{self, ShipCohortRole};
use crate::v2::types::{
    AccountId, ColonizationStage, DiplomaticState, FirmSector, ImperialProjectKind, ItemKey,
    LocationId, OwnerId, PlanetBuildingKind, PlanetDistrictKind, PlanetGovernance, PlanetId,
    PlanetNode, PolityId, Seat, ShipId, ShipInstance, SystemId, WorldV2, DAYS_PER_MONTH_V2,
    LABOR_PERSONS_PER_UNIT, PERSONS_PER_POP,
};
use crate::v2::vic3_economy;

// ============================= Data-Driven Pure-Integer Space-City Config =============================

fn sc_rule_val<'a>(
    data: &'a sc_v2_data::types::CompiledV2Data,
    luts: Option<&'a sc_v2_data::ops::lut::BakedLutBank>,
    rel_ptr: &str,
) -> Option<&'a serde_json::Value> {
    let lut_ptr = format!("/space_city_daily{rel_ptr}");
    if let Some(v) = luts.and_then(|l| l.rule_at(&lut_ptr)) {
        return Some(v);
    }
    let data_ptr = format!("/economy/space_city{rel_ptr}");
    data.section(&data_ptr)
}

fn sc_i64(
    data: &sc_v2_data::types::CompiledV2Data,
    luts: Option<&sc_v2_data::ops::lut::BakedLutBank>,
    rel_ptr: &str,
    fallback: i64,
) -> i64 {
    sc_rule_val(data, luts, rel_ptr)
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(fallback)
}

#[derive(Debug, Clone)]
struct SpaceCityDailyParams {
    daily_ship_food_per_1k_persons_milli: i64,
    daily_ship_cg_per_1k_persons_milli: i64,
    food_subsistence_window_per_1k_units_milli: i64,
    cg_subsistence_window_per_1k_units_milli: i64,
    starport_base_daily_cap_milli: i64,
    starport_per_city_ind_district_milli: i64,
    starport_orbital_hub_bonus_per_lv_milli: i64,
    default_promenade_rent_bp: u16,
    max_promenade_rent_bp: u16,
    commissioning_supply_days: i64,
    default_morale_bp: u32,
    target_days_standard: i64,
    target_days_emergency_cargo_draw: i64,
    target_days_expedition_max: i64,
    target_days_minimal: i64,
    target_days_hold_purchase: i64,
    tier_titan_ark_persons: i64,
    tier_capital_city_persons: i64,
    tier_medium_town_persons: i64,
    fallback_habitat_min_civilians: i64,
    prisoner_cg_weight_num: i64,
    prisoner_cg_weight_den: i64,
    min_food_milli: i64,
    min_cg_milli: i64,
    underway_prop_mass_div: i64,
    docked_prop_mass_div: i64,
    prop_per_1k_persons_milli: i64,
    min_prop_milli: i64,
    spares_min_wear_bp: u32,
    spares_mass_wear_div: i64,
    spares_per_1k_persons_milli: i64,
    min_spares_milli: i64,
    ordnance_firepower_div: i64,
    ordnance_per_1k_marines_milli: i64,
    ordnance_min_milli: i64,
    ordnance_max_milli: i64,
    feedstock_per_ind_cell_scale_milli: i64,
    feedstock_cargo_fallback_div: i64,
    feedstock_cargo_fallback_cap_milli: i64,
    fast_docked_min_fuel_bp: u32,
    fast_docked_well_stocked_days: i64,
    fast_docked_food_pad_milli: i64,
    fast_docked_min_prop_milli: i64,
    port_dues_base_bp: u16,
    port_dues_per_hub_lv_bp: u16,
    port_dues_trade_pact_surcharge_bp: u16,
    port_dues_non_pact_surcharge_bp: u16,
    port_dues_neutral_surcharge_bp: u16,
    max_port_dues_bp: u16,
    damaged_hp_spares_divisor: i64,
    damaged_hp_spares_cap_milli: i64,
    expedition_feedstock_mult: i64,
    workshop_ind_hold_per_cell_milli: i64,
    noble_ind_hold_cash_floor_cr: i64,
    default_ind_hold_cash_floor_cr: i64,
    fallback_firm_unit_cost_bp: i64,
    foreign_demand_signal_bp: i64,
    fief_skip_ample_days: i64,
    fief_garrison_cash_floor_cr: i64,
    voyager_cash_floor_cr: i64,
    nomad_cash_floor_cr: i64,
    ai_polity_cash_floor_cr: i64,
    readiness_food_days: i64,
    readiness_prop_days: i64,
    readiness_spares_days: i64,
    readiness_food_weight_pct: i64,
    readiness_spares_weight_pct: i64,
    readiness_prop_weight_pct: i64,
    readiness_cg_weight_pct: i64,
    readiness_floor_bp: i64,
    fuel_sync_min_prop_cov_bp: i64,
    emergency_draw_trigger_days: i64,
    emergency_draw_target_days: i64,
    morale_good_food_bp: i64,
    morale_good_cg_bp: i64,
    morale_daily_gain_bp: u32,
    morale_starve_food_bp: i64,
    morale_starve_loss_bp: u32,
    morale_starve_floor_bp: u32,
    morale_low_cg_bp: i64,
    morale_low_cg_loss_bp: u32,
    morale_low_cg_floor_bp: u32,
    shortage_food_bp: i64,
    shortage_spares_bp: i64,
    shortage_supply_decay_bp: u32,
    abundance_supply_recover_bp: u32,
    underway_low_prop_bp: i64,
    underway_fuel_drain_scale_bp: i64,
    underway_fuel_min_drain_bp: i64,
    alert_min_persons: i64,
    alert_interval_days: u64,
    low_supply_warning_days: u32,
    prom_base_daily_gross_per_cell_scale_milli: i64,
    prom_planet_base_factor_bp: i64,
    prom_planet_per_city_bp: i64,
    prom_planet_per_hub_lv_bp: i64,
    prom_planet_pop_units_divisor: i64,
    prom_planet_factor_min_bp: i64,
    prom_planet_factor_max_bp: i64,
    prom_staff_base_factor_bp: i64,
    prom_staff_persons_divisor: i64,
    prom_staff_max_bonus_bp: i64,
    prom_staff_factor_max_bp: i64,
    prom_rent_elasticity_base_bp: i64,
    prom_rent_elasticity_div: i64,
    prom_rent_elasticity_min_bp: i64,
    prom_rent_elasticity_max_bp: i64,
    prom_daily_household_safe_drain_bp: i64,
    factory_mode_overdrive_bp: i64,
    factory_mode_auto_bp: i64,
    factory_mode_conservation_bp: i64,
    factory_mode_standby_bp: i64,
    refinery_prop_cap_days: i64,
    refinery_max_refine_per_cell_scale_milli: i64,
    refinery_feedstock_draw_bp: i64,
    refinery_corona_base_per_cell_scale_milli: i64,
    refinery_feedstock_yield_bp: i64,
    arms_spares_cap_days: i64,
    arms_spares_min_cap_milli: i64,
    arms_auto_run_threshold_bp: i64,
    arms_conservation_hp_bp: i64,
    arms_conservation_stock_bp: i64,
    arms_batch_per_cell_scale_milli: i64,
    arms_refinery_synergy_yield_bp: i64,
    arms_base_yield_bp: i64,
    arms_spares_split_bp: i64,
    repair_reserve_spares_days: i64,
    repair_rate_per_cell_bp: i64,
    repair_min_daily_hp_milli: i64,
    hp_milli_per_spare_milli: i64,
    fab_supply_ratio_gain_bp: u32,
    fab_fuel_ratio_gain_bp: u32,
    workshop_work_per_component_milli: i64,
    workshop_max_stock_per_kind: u32,
    workshop_max_units_minted_per_day: u32,
    workshop_compromised_cell_damage_bp: u16,
    workshop_min_power_cov_bp: i64,
    workshop_min_daily_fab_milli: i64,
    workshop_canonical_components: Vec<String>,
    workshop_recipes: [[(&'static str, Milli); 4]; 4],
    chassis_mass_scales: [i64; 4],
}

#[inline]
const fn chassis_tier_slot(tier: BlockChassisTier) -> usize {
    match tier {
        BlockChassisTier::Small => 0,
        BlockChassisTier::Medium => 1,
        BlockChassisTier::Capital => 2,
        BlockChassisTier::Titan => 3,
    }
}

impl SpaceCityDailyParams {
    fn from_bundle(
        data: &sc_v2_data::types::CompiledV2Data,
        luts: Option<&sc_v2_data::ops::lut::BakedLutBank>,
    ) -> Self {
        let sc = &data.space_city;
        let prot_days = sc_i64(
            data,
            luts,
            "/planet_subsistence_protection_days",
            sc.planet_subsistence_protection_days,
        );
        let daily_planet_food = data.i64_at(
            "/economy/space_city/daily_planet_food_subsistence_per_1k_persons_milli",
            sc.daily_planet_food_subsistence_per_1k_persons_milli,
        );
        let daily_planet_cg = data.i64_at(
            "/economy/space_city/daily_planet_cg_subsistence_per_1k_persons_milli",
            sc.daily_planet_cg_subsistence_per_1k_persons_milli,
        );
        let food_win = luts
            .and_then(|l| l.rule_at("/space_city_daily/food_subsistence_window_per_1k_units_milli"))
            .and_then(serde_json::Value::as_i64)
            .unwrap_or_else(|| daily_planet_food.saturating_mul(prot_days));
        let cg_win = luts
            .and_then(|l| l.rule_at("/space_city_daily/cg_subsistence_window_per_1k_units_milli"))
            .and_then(serde_json::Value::as_i64)
            .unwrap_or_else(|| daily_planet_cg.saturating_mul(prot_days));

        let td_std = sc
            .resupply_target_days
            .get("standard")
            .copied()
            .unwrap_or(30);
        let td_emg = sc
            .resupply_target_days
            .get("emergency_cargo_draw")
            .copied()
            .unwrap_or(td_std);
        let td_exp = sc
            .resupply_target_days
            .get("expedition_max")
            .copied()
            .unwrap_or(60);
        let td_min = sc
            .resupply_target_days
            .get("minimal")
            .copied()
            .unwrap_or(15);
        let td_hold = sc
            .resupply_target_days
            .get("hold_purchase")
            .copied()
            .unwrap_or(0);

        Self {
            daily_ship_food_per_1k_persons_milli: sc_i64(
                data,
                luts,
                "/daily_ship_food_per_1k_persons_milli",
                sc.daily_ship_food_per_1k_persons_milli,
            ),
            daily_ship_cg_per_1k_persons_milli: sc_i64(
                data,
                luts,
                "/daily_ship_cg_per_1k_persons_milli",
                sc.daily_ship_cg_per_1k_persons_milli,
            ),
            food_subsistence_window_per_1k_units_milli: food_win,
            cg_subsistence_window_per_1k_units_milli: cg_win,
            starport_base_daily_cap_milli: sc_i64(
                data,
                luts,
                "/starport_base_daily_cap_milli",
                sc.starport_base_daily_cap_milli,
            ),
            starport_per_city_ind_district_milli: sc_i64(
                data,
                luts,
                "/starport_per_city_ind_district_milli",
                sc.starport_per_city_ind_district_milli,
            ),
            starport_orbital_hub_bonus_per_lv_milli: sc_i64(
                data,
                luts,
                "/starport_orbital_hub_bonus_per_lv_milli",
                sc.starport_orbital_hub_bonus_per_lv_milli,
            ),
            default_promenade_rent_bp: sc_i64(
                data,
                luts,
                "/default_promenade_rent_bp",
                sc.default_promenade_rent_bp as i64,
            )
            .clamp(0, u16::MAX as i64) as u16,
            max_promenade_rent_bp: sc_i64(
                data,
                luts,
                "/max_promenade_rent_bp",
                sc.max_promenade_rent_bp as i64,
            )
            .clamp(0, u16::MAX as i64) as u16,
            commissioning_supply_days: sc_i64(data, luts, "/commissioning_supply_days", 20),
            default_morale_bp: sc_i64(data, luts, "/default_morale_bp", 9_000).clamp(0, 10_000)
                as u32,
            target_days_standard: sc_i64(data, luts, "/resupply_target_days/standard", td_std),
            target_days_emergency_cargo_draw: sc_i64(
                data,
                luts,
                "/resupply_target_days/emergency_cargo_draw",
                td_emg,
            ),
            target_days_expedition_max: sc_i64(
                data,
                luts,
                "/resupply_target_days/expedition_max",
                td_exp,
            ),
            target_days_minimal: sc_i64(data, luts, "/resupply_target_days/minimal", td_min),
            target_days_hold_purchase: sc_i64(
                data,
                luts,
                "/resupply_target_days/hold_purchase",
                td_hold,
            ),
            tier_titan_ark_persons: sc_i64(
                data,
                luts,
                "/city_tier_person_thresholds/titan_ark",
                1_000_000,
            ),
            tier_capital_city_persons: sc_i64(
                data,
                luts,
                "/city_tier_person_thresholds/capital_city",
                100_000,
            ),
            tier_medium_town_persons: sc_i64(
                data,
                luts,
                "/city_tier_person_thresholds/medium_town",
                5_000,
            ),
            fallback_habitat_min_civilians: sc_i64(
                data,
                luts,
                "/city_tier_person_thresholds/fallback_habitat_min_civilians",
                1_000,
            ),
            prisoner_cg_weight_num: sc_i64(
                data,
                luts,
                "/daily_supply/prisoner_cg_weight_num",
                1,
            ),
            prisoner_cg_weight_den: sc_i64(
                data,
                luts,
                "/daily_supply/prisoner_cg_weight_den",
                4,
            )
            .max(1),
            min_food_milli: sc_i64(data, luts, "/daily_supply/min_food_milli", 2),
            min_cg_milli: sc_i64(data, luts, "/daily_supply/min_cg_milli", 1),
            underway_prop_mass_div: sc_i64(
                data,
                luts,
                "/daily_supply/underway_prop_mass_div",
                2_200,
            )
            .max(1),
            docked_prop_mass_div: sc_i64(data, luts, "/daily_supply/docked_prop_mass_div", 5_500)
                .max(1),
            prop_per_1k_persons_milli: sc_i64(
                data,
                luts,
                "/daily_supply/prop_per_1k_persons_milli",
                12,
            ),
            min_prop_milli: sc_i64(data, luts, "/daily_supply/min_prop_milli", 5),
            spares_min_wear_bp: sc_i64(data, luts, "/daily_supply/spares_min_wear_bp", 250)
                .clamp(0, 10_000) as u32,
            spares_mass_wear_div: sc_i64(
                data,
                luts,
                "/daily_supply/spares_mass_wear_div",
                18_000_000,
            )
            .max(1),
            spares_per_1k_persons_milli: sc_i64(
                data,
                luts,
                "/daily_supply/spares_per_1k_persons_milli",
                6,
            ),
            min_spares_milli: sc_i64(data, luts, "/daily_supply/min_spares_milli", 1),
            ordnance_firepower_div: sc_i64(
                data,
                luts,
                "/daily_supply/ordnance_firepower_div",
                4,
            )
            .max(1),
            ordnance_per_1k_marines_milli: sc_i64(
                data,
                luts,
                "/daily_supply/ordnance_per_1k_marines_milli",
                250,
            ),
            ordnance_min_milli: sc_i64(data, luts, "/daily_supply/ordnance_min_milli", 2_000),
            ordnance_max_milli: sc_i64(
                data,
                luts,
                "/daily_supply/ordnance_max_milli",
                2_500_000,
            ),
            feedstock_per_ind_cell_scale_milli: sc_i64(
                data,
                luts,
                "/daily_supply/feedstock_per_ind_cell_scale_milli",
                2_400,
            ),
            feedstock_cargo_fallback_div: sc_i64(
                data,
                luts,
                "/daily_supply/feedstock_cargo_fallback_div",
                20,
            )
            .max(1),
            feedstock_cargo_fallback_cap_milli: sc_i64(
                data,
                luts,
                "/daily_supply/feedstock_cargo_fallback_cap_milli",
                10_000,
            ),
            fast_docked_min_fuel_bp: sc_i64(
                data,
                luts,
                "/daily_supply/fast_docked_min_fuel_bp",
                8_500,
            )
            .clamp(0, 10_000) as u32,
            fast_docked_well_stocked_days: sc_i64(
                data,
                luts,
                "/daily_supply/fast_docked_well_stocked_days",
                7,
            ),
            fast_docked_food_pad_milli: sc_i64(
                data,
                luts,
                "/daily_supply/fast_docked_food_pad_milli",
                4,
            ),
            fast_docked_min_prop_milli: sc_i64(
                data,
                luts,
                "/daily_supply/fast_docked_min_prop_milli",
                40,
            ),
            port_dues_base_bp: sc_i64(data, luts, "/port_dues/base_bp", 500).clamp(0, 10_000)
                as u16,
            port_dues_per_hub_lv_bp: sc_i64(
                data,
                luts,
                "/port_dues/per_orbital_hub_lv_bp",
                120,
            )
            .clamp(0, 10_000) as u16,
            port_dues_trade_pact_surcharge_bp: sc_i64(
                data,
                luts,
                "/port_dues/trade_pact_foreign_surcharge_bp",
                120,
            )
            .clamp(0, 10_000) as u16,
            port_dues_non_pact_surcharge_bp: sc_i64(
                data,
                luts,
                "/port_dues/non_pact_foreign_surcharge_bp",
                260,
            )
            .clamp(0, 10_000) as u16,
            port_dues_neutral_surcharge_bp: sc_i64(
                data,
                luts,
                "/port_dues/neutral_surcharge_bp",
                180,
            )
            .clamp(0, 10_000) as u16,
            max_port_dues_bp: sc_i64(data, luts, "/port_dues/max_port_dues_bp", 1_500)
                .clamp(0, 10_000) as u16,
            damaged_hp_spares_divisor: sc_i64(
                data,
                luts,
                "/resupply/damaged_hp_spares_divisor",
                120,
            )
            .max(1),
            damaged_hp_spares_cap_milli: sc_i64(
                data,
                luts,
                "/resupply/damaged_hp_spares_cap_milli",
                250_000,
            ),
            expedition_feedstock_mult: sc_i64(
                data,
                luts,
                "/resupply/expedition_feedstock_mult",
                2,
            )
            .max(1),
            workshop_ind_hold_per_cell_milli: sc_i64(
                data,
                luts,
                "/resupply/workshop_ind_hold_per_cell_milli",
                14_000,
            ),
            noble_ind_hold_cash_floor_cr: sc_i64(
                data,
                luts,
                "/resupply/noble_ind_hold_cash_floor_cr",
                3_400,
            ),
            default_ind_hold_cash_floor_cr: sc_i64(
                data,
                luts,
                "/resupply/default_ind_hold_cash_floor_cr",
                400,
            ),
            fallback_firm_unit_cost_bp: sc_i64(
                data,
                luts,
                "/resupply/fallback_firm_unit_cost_bp",
                7_600,
            ),
            foreign_demand_signal_bp: sc_i64(
                data,
                luts,
                "/resupply/foreign_demand_signal_bp",
                1_500,
            ),
            fief_skip_ample_days: sc_i64(data, luts, "/resupply/fief_skip_ample_days", 5),
            fief_garrison_cash_floor_cr: sc_i64(
                data,
                luts,
                "/resupply/fief_garrison_cash_floor_cr",
                520,
            ),
            voyager_cash_floor_cr: sc_i64(data, luts, "/resupply/voyager_cash_floor_cr", 3_800),
            nomad_cash_floor_cr: sc_i64(data, luts, "/resupply/nomad_cash_floor_cr", 8_800),
            ai_polity_cash_floor_cr: sc_i64(data, luts, "/resupply/ai_polity_cash_floor_cr", 800),
            readiness_food_days: sc_i64(
                data,
                luts,
                "/readiness_and_consumption/readiness_food_days",
                7,
            )
            .max(1),
            readiness_prop_days: sc_i64(
                data,
                luts,
                "/readiness_and_consumption/readiness_prop_days",
                7,
            )
            .max(1),
            readiness_spares_days: sc_i64(
                data,
                luts,
                "/readiness_and_consumption/readiness_spares_days",
                5,
            )
            .max(1),
            readiness_food_weight_pct: sc_i64(
                data,
                luts,
                "/readiness_and_consumption/readiness_food_weight_pct",
                55,
            ),
            readiness_spares_weight_pct: sc_i64(
                data,
                luts,
                "/readiness_and_consumption/readiness_spares_weight_pct",
                25,
            ),
            readiness_prop_weight_pct: sc_i64(
                data,
                luts,
                "/readiness_and_consumption/readiness_prop_weight_pct",
                20,
            ),
            readiness_cg_weight_pct: sc_i64(
                data,
                luts,
                "/readiness_and_consumption/readiness_cg_weight_pct",
                20,
            ),
            readiness_floor_bp: sc_i64(
                data,
                luts,
                "/readiness_and_consumption/readiness_floor_bp",
                1_500,
            ),
            fuel_sync_min_prop_cov_bp: sc_i64(
                data,
                luts,
                "/readiness_and_consumption/fuel_sync_min_prop_cov_bp",
                8_000,
            ),
            emergency_draw_trigger_days: sc_i64(
                data,
                luts,
                "/readiness_and_consumption/emergency_draw_trigger_days",
                2,
            ),
            emergency_draw_target_days: sc_i64(
                data,
                luts,
                "/readiness_and_consumption/emergency_draw_target_days",
                5,
            ),
            morale_good_food_bp: sc_i64(
                data,
                luts,
                "/readiness_and_consumption/morale_good_food_bp",
                9_500,
            ),
            morale_good_cg_bp: sc_i64(
                data,
                luts,
                "/readiness_and_consumption/morale_good_cg_bp",
                7_000,
            ),
            morale_daily_gain_bp: sc_i64(
                data,
                luts,
                "/readiness_and_consumption/morale_daily_gain_bp",
                60,
            )
            .max(0) as u32,
            morale_starve_food_bp: sc_i64(
                data,
                luts,
                "/readiness_and_consumption/morale_starve_food_bp",
                5_000,
            ),
            morale_starve_loss_bp: sc_i64(
                data,
                luts,
                "/readiness_and_consumption/morale_starve_loss_bp",
                320,
            )
            .max(0) as u32,
            morale_starve_floor_bp: sc_i64(
                data,
                luts,
                "/readiness_and_consumption/morale_starve_floor_bp",
                1_500,
            )
            .clamp(0, 10_000) as u32,
            morale_low_cg_bp: sc_i64(
                data,
                luts,
                "/readiness_and_consumption/morale_low_cg_bp",
                4_000,
            ),
            morale_low_cg_loss_bp: sc_i64(
                data,
                luts,
                "/readiness_and_consumption/morale_low_cg_loss_bp",
                90,
            )
            .max(0) as u32,
            morale_low_cg_floor_bp: sc_i64(
                data,
                luts,
                "/readiness_and_consumption/morale_low_cg_floor_bp",
                2_500,
            )
            .clamp(0, 10_000) as u32,
            shortage_food_bp: sc_i64(
                data,
                luts,
                "/readiness_and_consumption/shortage_food_bp",
                8_000,
            ),
            shortage_spares_bp: sc_i64(
                data,
                luts,
                "/readiness_and_consumption/shortage_spares_bp",
                6_000,
            ),
            shortage_supply_decay_bp: sc_i64(
                data,
                luts,
                "/readiness_and_consumption/shortage_supply_decay_bp",
                650,
            )
            .max(0) as u32,
            abundance_supply_recover_bp: sc_i64(
                data,
                luts,
                "/readiness_and_consumption/abundance_supply_recover_bp",
                900,
            )
            .max(0) as u32,
            underway_low_prop_bp: sc_i64(
                data,
                luts,
                "/readiness_and_consumption/underway_low_prop_bp",
                8_000,
            ),
            underway_fuel_drain_scale_bp: sc_i64(
                data,
                luts,
                "/readiness_and_consumption/underway_fuel_drain_scale_bp",
                150,
            ),
            underway_fuel_min_drain_bp: sc_i64(
                data,
                luts,
                "/readiness_and_consumption/underway_fuel_min_drain_bp",
                25,
            ),
            alert_min_persons: sc_i64(
                data,
                luts,
                "/readiness_and_consumption/alert_min_persons",
                50_000,
            ),
            alert_interval_days: sc_i64(
                data,
                luts,
                "/readiness_and_consumption/alert_interval_days",
                10,
            )
            .max(1) as u64,
            low_supply_warning_days: sc_i64(
                data,
                luts,
                "/readiness_and_consumption/low_supply_warning_days",
                5,
            )
            .max(0) as u32,
            prom_base_daily_gross_per_cell_scale_milli: sc_i64(
                data,
                luts,
                "/promenade/base_daily_gross_per_cell_scale_milli",
                500,
            ),
            prom_planet_base_factor_bp: sc_i64(
                data,
                luts,
                "/promenade/planet_base_factor_bp",
                6_000,
            ),
            prom_planet_per_city_bp: sc_i64(data, luts, "/promenade/planet_per_city_bp", 1_100),
            prom_planet_per_hub_lv_bp: sc_i64(
                data,
                luts,
                "/promenade/planet_per_hub_lv_bp",
                2_500,
            ),
            prom_planet_pop_units_divisor: sc_i64(
                data,
                luts,
                "/promenade/planet_pop_units_divisor",
                40,
            )
            .max(1),
            prom_planet_factor_min_bp: sc_i64(
                data,
                luts,
                "/promenade/planet_factor_min_bp",
                6_000,
            ),
            prom_planet_factor_max_bp: sc_i64(
                data,
                luts,
                "/promenade/planet_factor_max_bp",
                32_000,
            ),
            prom_staff_base_factor_bp: sc_i64(
                data,
                luts,
                "/promenade/staff_base_factor_bp",
                7_500,
            ),
            prom_staff_persons_divisor: sc_i64(
                data,
                luts,
                "/promenade/staff_persons_divisor",
                500,
            )
            .max(1),
            prom_staff_max_bonus_bp: sc_i64(data, luts, "/promenade/staff_max_bonus_bp", 6_000),
            prom_staff_factor_max_bp: sc_i64(
                data,
                luts,
                "/promenade/staff_factor_max_bp",
                13_500,
            ),
            prom_rent_elasticity_base_bp: sc_i64(
                data,
                luts,
                "/promenade/rent_elasticity_base_bp",
                11_200,
            ),
            prom_rent_elasticity_div: sc_i64(data, luts, "/promenade/rent_elasticity_div", 3)
                .max(1),
            prom_rent_elasticity_min_bp: sc_i64(
                data,
                luts,
                "/promenade/rent_elasticity_min_bp",
                5_500,
            ),
            prom_rent_elasticity_max_bp: sc_i64(
                data,
                luts,
                "/promenade/rent_elasticity_max_bp",
                11_200,
            ),
            prom_daily_household_safe_drain_bp: sc_i64(
                data,
                luts,
                "/promenade/daily_household_safe_drain_bp",
                12,
            ),
            factory_mode_overdrive_bp: sc_i64(
                data,
                luts,
                "/onboard_factories/mode_mult_bp/overdrive",
                16_000,
            ),
            factory_mode_auto_bp: sc_i64(
                data,
                luts,
                "/onboard_factories/mode_mult_bp/auto",
                10_000,
            ),
            factory_mode_conservation_bp: sc_i64(
                data,
                luts,
                "/onboard_factories/mode_mult_bp/conservation",
                5_000,
            ),
            factory_mode_standby_bp: sc_i64(
                data,
                luts,
                "/onboard_factories/mode_mult_bp/standby",
                0,
            ),
            refinery_prop_cap_days: sc_i64(
                data,
                luts,
                "/onboard_factories/refinery_prop_cap_days",
                45,
            ),
            refinery_max_refine_per_cell_scale_milli: sc_i64(
                data,
                luts,
                "/onboard_factories/refinery_max_refine_per_cell_scale_milli",
                220,
            ),
            refinery_feedstock_draw_bp: sc_i64(
                data,
                luts,
                "/onboard_factories/refinery_feedstock_draw_bp",
                6_000,
            ),
            refinery_corona_base_per_cell_scale_milli: sc_i64(
                data,
                luts,
                "/onboard_factories/refinery_corona_base_per_cell_scale_milli",
                80,
            ),
            refinery_feedstock_yield_bp: sc_i64(
                data,
                luts,
                "/onboard_factories/refinery_feedstock_yield_bp",
                15_000,
            ),
            arms_spares_cap_days: sc_i64(
                data,
                luts,
                "/onboard_factories/arms_spares_cap_days",
                45,
            ),
            arms_spares_min_cap_milli: sc_i64(
                data,
                luts,
                "/onboard_factories/arms_spares_min_cap_milli",
                8_000,
            ),
            arms_auto_run_threshold_bp: sc_i64(
                data,
                luts,
                "/onboard_factories/arms_auto_run_threshold_bp",
                9_000,
            ),
            arms_conservation_hp_bp: sc_i64(
                data,
                luts,
                "/onboard_factories/arms_conservation_hp_bp",
                8_000,
            ),
            arms_conservation_stock_bp: sc_i64(
                data,
                luts,
                "/onboard_factories/arms_conservation_stock_bp",
                4_500,
            ),
            arms_batch_per_cell_scale_milli: sc_i64(
                data,
                luts,
                "/onboard_factories/arms_batch_per_cell_scale_milli",
                260,
            ),
            arms_refinery_synergy_yield_bp: sc_i64(
                data,
                luts,
                "/onboard_factories/arms_refinery_synergy_yield_bp",
                12_000,
            ),
            arms_base_yield_bp: sc_i64(
                data,
                luts,
                "/onboard_factories/arms_base_yield_bp",
                10_000,
            ),
            arms_spares_split_bp: sc_i64(
                data,
                luts,
                "/onboard_factories/arms_spares_split_bp",
                6_500,
            ),
            repair_reserve_spares_days: sc_i64(
                data,
                luts,
                "/onboard_factories/repair_reserve_spares_days",
                2,
            ),
            repair_rate_per_cell_bp: sc_i64(
                data,
                luts,
                "/onboard_factories/repair_rate_per_cell_bp",
                220,
            ),
            repair_min_daily_hp_milli: sc_i64(
                data,
                luts,
                "/onboard_factories/repair_min_daily_hp_milli",
                1_000,
            ),
            hp_milli_per_spare_milli: sc_i64(
                data,
                luts,
                "/onboard_factories/hp_milli_per_spare_milli",
                90,
            )
            .max(1),
            fab_supply_ratio_gain_bp: sc_i64(
                data,
                luts,
                "/onboard_factories/fab_supply_ratio_gain_bp",
                750,
            )
            .max(0) as u32,
            fab_fuel_ratio_gain_bp: sc_i64(
                data,
                luts,
                "/onboard_factories/fab_fuel_ratio_gain_bp",
                650,
            )
            .max(0) as u32,
            workshop_work_per_component_milli: sc_i64(
                data,
                luts,
                "/component_workshop/work_per_component_milli",
                1_000,
            )
            .max(1),
            workshop_max_stock_per_kind: sc_i64(
                data,
                luts,
                "/component_workshop/max_stock_per_kind",
                64,
            )
            .max(1) as u32,
            workshop_max_units_minted_per_day: sc_i64(
                data,
                luts,
                "/component_workshop/max_units_minted_per_day",
                4,
            )
            .max(1) as u32,
            workshop_compromised_cell_damage_bp: sc_i64(
                data,
                luts,
                "/component_workshop/compromised_cell_damage_bp",
                7_000,
            )
            .clamp(0, 10_000) as u16,
            workshop_min_power_cov_bp: sc_i64(
                data,
                luts,
                "/component_workshop/min_power_cov_bp",
                2_000,
            ),
            workshop_min_daily_fab_milli: sc_i64(
                data,
                luts,
                "/component_workshop/min_daily_fab_milli",
                25,
            ),
            workshop_canonical_components: build_canonical_workshop_components(data, luts),
            workshop_recipes: [
                build_workshop_family_recipe(data, luts, "propulsion_kit", (2_000, 1_500, 0, 1_000)),
                build_workshop_family_recipe(
                    data,
                    luts,
                    "fire_control_module",
                    (0, 2_000, 1_500, 800),
                ),
                build_workshop_family_recipe(
                    data,
                    luts,
                    "turret_assembly",
                    (2_500, 1_000, 1_500, 0),
                ),
                build_workshop_family_recipe(
                    data,
                    luts,
                    "specialty_hold_rig",
                    (1_800, 0, 2_200, 500),
                ),
            ],
            chassis_mass_scales: [
                BlockChassisTier::Small.mass_scale_with_data(data).clamp(1, 200) as i64,
                BlockChassisTier::Medium.mass_scale_with_data(data).clamp(1, 200) as i64,
                BlockChassisTier::Capital.mass_scale_with_data(data).clamp(1, 200) as i64,
                BlockChassisTier::Titan.mass_scale_with_data(data).clamp(1, 200) as i64,
            ],
        }
    }

    #[inline]
    fn from_world(world: &WorldV2) -> std::sync::Arc<Self> {
        use super::policy_host::DerivedRules;
        thread_local! {
            static LAST: std::cell::RefCell<Option<DerivedRules<SpaceCityDailyParams>>> =
                const { std::cell::RefCell::new(None) };
        }
        LAST.with(|cached| DerivedRules::load(cached, world, Self::from_bundle))
    }

    #[inline]
    fn official_base() -> Self {
        Self::from_bundle(
            sc_v2_data::types::CompiledV2Data::official_base_static(),
            Some(crate::v2::policy_host::official_base_luts().as_ref()),
        )
    }

    #[inline]
    fn factory_mode_mult_bp(&self, mode: OnboardFactoryMode) -> i64 {
        match mode {
            OnboardFactoryMode::Overdrive => self.factory_mode_overdrive_bp,
            OnboardFactoryMode::Auto => self.factory_mode_auto_bp,
            OnboardFactoryMode::Conservation => self.factory_mode_conservation_bp,
            OnboardFactoryMode::Standby => self.factory_mode_standby_bp,
        }
    }
}

fn build_canonical_workshop_components(
    data: &sc_v2_data::types::CompiledV2Data,
    luts: Option<&sc_v2_data::ops::lut::BakedLutBank>,
) -> Vec<String> {
    if let Some(arr) = sc_rule_val(data, luts, "/component_workshop/canonical_components")
        .and_then(serde_json::Value::as_array)
    {
        let v: Vec<String> = arr
            .iter()
            .filter_map(serde_json::Value::as_str)
            .map(str::to_string)
            .collect();
        if !v.is_empty() {
            return v;
        }
    }
    vec![
        "propulsion_kit".to_string(),
        "fire_control_module".to_string(),
        "turret_assembly".to_string(),
        "specialty_hold_rig".to_string(),
    ]
}

fn build_workshop_family_recipe(
    data: &sc_v2_data::types::CompiledV2Data,
    luts: Option<&sc_v2_data::ops::lut::BakedLutBank>,
    family: &str,
    (fb_alloys, fb_sc, fb_comp, fb_gas): (i64, i64, i64, i64),
) -> [(&'static str, Milli); 4] {
    let read_res = |res: &str, fallback: i64| -> Milli {
        let ptr = format!("/component_workshop/recipes_milli/{family}/{res}");
        Milli(sc_i64(data, luts, &ptr, fallback).max(0))
    };
    [
        ("alloys", read_res("alloys", fb_alloys)),
        ("superconductors", read_res("superconductors", fb_sc)),
        ("composites", read_res("composites", fb_comp)),
        ("rare_gas", read_res("rare_gas", fb_gas)),
    ]
}

#[inline]
fn canonical_workshop_components_from_world(world: &WorldV2) -> Vec<String> {
    SpaceCityDailyParams::from_world(world)
        .workshop_canonical_components
        .clone()
}

fn intern_canonical_workshop_family(raw: &str) -> Option<&'static str> {
    match raw {
        "propulsion_kit" => Some("propulsion_kit"),
        "fire_control_module" => Some("fire_control_module"),
        "turret_assembly" => Some("turret_assembly"),
        "specialty_hold_rig" => Some("specialty_hold_rig"),
        _ => None,
    }
}

/// Pure integer floor `a * b / denom` with a 64-bit hardware fast path (single `sdiv` when
/// `a * b` fits in `i64`, falling back to `i128` only on overflow). 100% bit-exact with
/// `corporate_market::mul_div_floor`.
#[inline]
fn mul_div_floor(a: i64, b: i64, denom: i64) -> i64 {
    if denom <= 0 || a <= 0 || b <= 0 {
        return 0;
    }
    if let Some(prod) = a.checked_mul(b) {
        prod / denom
    } else {
        (((a as i128) * (b as i128)) / (denom as i128)).clamp(0, i64::MAX as i128) as i64
    }
}

/// Pure integer ceil `a * b / denom` with a 64-bit hardware fast path (falling back to `i128`
/// only on `i64` overflow). 100% bit-exact with `corporate_market::mul_div_ceil`.
#[inline]
fn mul_div_ceil(a: i64, b: i64, denom: i64) -> i64 {
    if denom <= 0 || a <= 0 || b <= 0 {
        return 0;
    }
    if let Some(prod) = a.checked_mul(b) {
        if let Some(num) = prod.checked_add(denom - 1) {
            return num / denom;
        }
    }
    let num = (a as i128) * (b as i128);
    let d = denom as i128;
    ((num + d - 1) / d).clamp(0, i64::MAX as i128) as i64
}

#[inline]
fn milli_mul_floor(a: Milli, b: Milli) -> Milli {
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

fn fmt_milli(m: Milli) -> String {
    let raw = m.raw();
    let sign = if raw < 0 { "-" } else { "" };
    let abs = raw.unsigned_abs();
    let whole = abs / 1_000;
    let frac = (abs % 1_000) / 10;
    format!("{sign}{whole}.{frac:02}")
}

/// Authoritative SFC account for a ship's onboard commercial & industrial enterprise pool.
/// Uses existing `AccountId::NpcEco("shipfirm:<ship_id>")` (zero new `AccountId` variants).
pub fn shipfirm_account(ship_id: &str) -> AccountId {
    AccountId::NpcEco(format!("shipfirm:{ship_id}"))
}

// ============================= Policies & Enums =============================

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ResupplyPolicy {
    /// Provision up to 30 days of supply hold endurance at open starports.
    #[default]
    Standard,
    /// Provision up to 60 days of deep-space endurance + full onboard factory mineral feedstock.
    ExpeditionMax,
    /// Provision lean 15-day coastal patrol reserve to conserve liquid cash.
    Minimal,
    /// Suspend paid starport purchases and draw down existing `supply_hold` only.
    HoldPurchase,
    /// Standard 30-day port resupply PLUS explicit authorization to emergency-transfer compatible
    /// `trade_cargo_hold` goods into `supply_hold` if survival rations drop below 3 days.
    EmergencyCargoDraw,
}

impl ResupplyPolicy {
    pub fn parse_str(raw: &str) -> Result<Self, CoreError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "standard" => Ok(Self::Standard),
            "expedition_max" => Ok(Self::ExpeditionMax),
            "minimal" => Ok(Self::Minimal),
            "hold_purchase" => Ok(Self::HoldPurchase),
            "emergency_cargo_draw" => Ok(Self::EmergencyCargoDraw),
            other => Err(CoreError::InvalidAction(format!(
                "无效的舰城补给策略 `{other}`（可选: standard | expedition_max | minimal | hold_purchase | emergency_cargo_draw）"
            ))),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::ExpeditionMax => "expedition_max",
            Self::Minimal => "minimal",
            Self::HoldPurchase => "hold_purchase",
            Self::EmergencyCargoDraw => "emergency_cargo_draw",
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::Standard => "标准远航补给 (30日满仓)",
            Self::ExpeditionMax => "深空远征满载 (60日+工坊原矿)",
            Self::Minimal => "近海节流配给 (15日轻载)",
            Self::HoldPurchase => "暂停外购 (仅耗舰内余粮)",
            Self::EmergencyCargoDraw => "战时紧急征调货舱 (破底线可转商货)",
        }
    }

    pub fn target_days(self) -> i64 {
        self.target_days_with_params(&SpaceCityDailyParams::official_base())
    }

    fn target_days_with_params(self, cfg: &SpaceCityDailyParams) -> i64 {
        match self {
            Self::Standard => cfg.target_days_standard,
            Self::EmergencyCargoDraw => cfg.target_days_emergency_cargo_draw,
            Self::ExpeditionMax => cfg.target_days_expedition_max,
            Self::Minimal => cfg.target_days_minimal,
            Self::HoldPurchase => cfg.target_days_hold_purchase,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum OnboardFactoryMode {
    /// Automatically fabricate spares, ordnance & propellant whenever below 90% capacity or hull damaged.
    #[default]
    Auto,
    /// Full-shift deep-space industrial overdrive (`1.6x` fabrication & hull damage repair rate).
    Overdrive,
    /// Low-burn conservation (`0.5x` rate; runs only when spares/ordnance `< 45%` or HP `< 80%`).
    Conservation,
    /// Mothball onboard factories to preserve stocked mineral/alloy feedstock.
    Standby,
}

impl OnboardFactoryMode {
    pub fn parse_str(raw: &str) -> Result<Self, CoreError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "auto" => Ok(Self::Auto),
            "overdrive" => Ok(Self::Overdrive),
            "conservation" => Ok(Self::Conservation),
            "standby" => Ok(Self::Standby),
            other => Err(CoreError::InvalidAction(format!(
                "无效的随舰工坊模式 `{other}`（可选: auto | overdrive | conservation | standby）"
            ))),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Overdrive => "overdrive",
            Self::Conservation => "conservation",
            Self::Standby => "standby",
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::Auto => "智能按需制造",
            Self::Overdrive => "战时满负荷赶工 (1.6x)",
            Self::Conservation => "深空节料保底 (0.5x)",
            Self::Standby => "封炉待命",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShipboardFirmKind {
    StarCommercialPromenade,
    ShipboardArmsFactory,
    ShipboardComponentWorkshop,
    HeavyOreSolarRefinery,
    CivilianHabitatCity,
}

impl ShipboardFirmKind {
    pub fn label_zh(self) -> &'static str {
        match self {
            Self::StarCommercialPromenade => "星冕免税商业天街",
            Self::ShipboardArmsFactory => "随舰军械与损管备件厂",
            Self::ShipboardComponentWorkshop => "随舰精密部件生产车间",
            Self::HeavyOreSolarRefinery => "日冕重矿熔炼精炼厂",
            Self::CivilianHabitatCity => "蜂窝生态市政居住区",
        }
    }
}

// ============================= Dual Holds & Onboard Firm State =============================

/// Dedicated shipboard operational supply hold — strictly isolated from `ShipTradeCargoHold`!
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShipSupplyHold {
    /// Dedicated crew & civilian food ration stock (`food` units in `Milli`).
    pub food_days_milli: Milli,
    /// Dedicated onboard daily-life consumer goods stock (`consumer_goods` units in `Milli`).
    pub consumer_goods_milli: Milli,
    /// Reaction mass & fusion fuel cells (`energy` units in `Milli`).
    pub propellant_milli: Milli,
    /// Hull structural repair spares & damage-control plates (`alloys` units in `Milli`).
    pub repair_spares_milli: Milli,
    /// Naval munitions & boarding ordnance magazines (in `Milli`).
    pub ordnance_milli: Milli,
    /// Raw mineral/alloy industrial feedstock dedicated to onboard `ShipboardArmsFactory` & `HeavyOreSolarRefinery`.
    #[serde(default)]
    pub industrial_feedstock_milli: Milli,
}

/// Strictly isolated commercial trade cargo hold — crew and onboard workshops NEVER eat commercial cargo
/// unless `ResupplyPolicy::EmergencyCargoDraw` is explicitly enacted!
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShipTradeCargoHold {
    pub commodities: BTreeMap<String, Milli>,
    pub capacity_milli: Milli,
}

impl ShipTradeCargoHold {
    pub fn total_loaded(&self) -> Milli {
        self.commodities
            .values()
            .fold(Milli::ZERO, |acc, &q| acc + q.max(Milli::ZERO))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShipboardFirmEntry {
    pub kind: ShipboardFirmKind,
    pub name_zh: String,
    pub fitted_cells: u8,
    pub employed_civilians: i64,
    pub last_monthly_revenue: Milli,
    pub last_monthly_wages_paid: Milli,
    pub last_monthly_rent_and_tax_paid: Milli,
    pub last_monthly_spares_output: Milli,
    pub last_monthly_ordnance_output: Milli,
    pub last_monthly_propellant_output: Milli,
    pub active: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortCallReceipt {
    pub planet_id: PlanetId,
    pub planet_name: String,
    pub day: u64,
    pub food_loaded: Milli,
    pub consumer_goods_loaded: Milli,
    pub propellant_loaded: Milli,
    pub repair_spares_loaded: Milli,
    pub feedstock_loaded: Milli,
    pub total_tonnage_loaded: Milli,
    pub starport_daily_cap: Milli,
    pub planet_food_subsistence_floor: Milli,
    pub planet_cg_subsistence_floor: Milli,
    pub paid_to_firms: Milli,
    pub harbour_dues_paid: Milli,
    pub total_spent: Milli,
    pub port_dues_bp: u16,
    pub subsistence_floor_hit: bool,
    pub starport_bottlenecked: bool,
    pub cash_constrained: bool,
}

fn default_promenade_rent_bp() -> u16 {
    SpaceCityDailyParams::official_base().default_promenade_rent_bp
}

fn default_morale_bp() -> u32 {
    SpaceCityDailyParams::official_base().default_morale_bp
}

fn default_workshop_target() -> String {
    "auto".to_string()
}

fn default_workshop_enabled() -> bool {
    true
}

pub fn workshop_component_label_zh(kind: &str) -> String {
    match kind {
        "auto" => "智能均衡排产 (四类功能件自动补齐)".to_string(),
        "propulsion_kit" => "远洋聚变推进组件包 (propulsion_kit)".to_string(),
        "fire_control_module" => "超算火控与传感模块 (fire_control_module)".to_string(),
        "turret_assembly" => "重型武备与近防总成 (turret_assembly)".to_string(),
        "specialty_hold_rig" => "特种货舱与舰城总成 (specialty_hold_rig)".to_string(),
        other => format!("认证舰船专精组件 ({other})"),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShipSpaceCityState {
    pub ship_id: ShipId,
    pub supply_hold: ShipSupplyHold,
    pub trade_cargo_hold: ShipTradeCargoHold,
    pub firms: BTreeMap<ShipboardFirmKind, ShipboardFirmEntry>,
    // --- [p4a-workshop-voyager] Capital/Titan Onboard Component Workshop State ---
    /// Dedicated industrial feedstock hold (`alloys`, `superconductors`, `composites`, `rare_gas`)
    /// strictly isolated from commercial `trade_cargo_hold`.
    #[serde(default)]
    pub industrial_hold: BTreeMap<String, Milli>,
    /// Fabricated certified Layer-2 ship functional components ready to offset drydock refit/overhaul BOM.
    #[serde(default)]
    pub shipboard_component_stock: BTreeMap<String, u32>,
    #[serde(default)]
    pub workshop_progress_milli: i64,
    #[serde(default = "default_workshop_target")]
    pub workshop_target_component: String,
    #[serde(default = "default_workshop_enabled")]
    pub workshop_enabled: bool,
    #[serde(default)]
    pub cur_month_components_fabricated: u32,
    #[serde(default)]
    pub last_month_components_fabricated: u32,
    #[serde(default)]
    pub cumulative_components_fabricated: u32,
    #[serde(default)]
    pub cumulative_refit_bom_saved: Milli,
    #[serde(default)]
    pub resupply_policy: ResupplyPolicy,
    #[serde(default = "default_promenade_rent_bp")]
    pub promenade_rent_bp: u16,
    #[serde(default)]
    pub onboard_factory_mode: OnboardFactoryMode,
    #[serde(default = "default_morale_bp")]
    pub morale_bp: u32,
    #[serde(default)]
    pub last_seen_system_id: Option<SystemId>,
    #[serde(default)]
    pub last_owner_account: Option<AccountId>,
    // Rolling current-month & last-settled-month telemetry
    #[serde(default)]
    pub cur_month_promenade_gross: Milli,
    #[serde(default)]
    pub cur_month_promenade_owner_income: Milli,
    #[serde(default)]
    pub cur_month_civilian_wages: Milli,
    #[serde(default)]
    pub cur_month_military_stipend: Milli,
    #[serde(default)]
    pub cur_month_spares_output: Milli,
    #[serde(default)]
    pub cur_month_ordnance_output: Milli,
    #[serde(default)]
    pub cur_month_propellant_output: Milli,
    #[serde(default)]
    pub cur_month_hp_repaired_milli: i64,
    #[serde(default)]
    pub last_month_promenade_gross: Milli,
    #[serde(default)]
    pub last_month_promenade_owner_income: Milli,
    #[serde(default)]
    pub last_month_civilian_wages: Milli,
    #[serde(default)]
    pub last_month_military_stipend: Milli,
    #[serde(default)]
    pub last_month_spares_output: Milli,
    #[serde(default)]
    pub last_month_ordnance_output: Milli,
    #[serde(default)]
    pub last_month_propellant_output: Milli,
    #[serde(default)]
    pub last_month_hp_repaired_milli: i64,
    #[serde(default)]
    pub last_port_call: Option<PortCallReceipt>,
}

impl ShipSpaceCityState {
    pub fn new(ship_id: ShipId) -> Self {
        Self::new_with_params(ship_id, &SpaceCityDailyParams::official_base())
    }

    fn new_with_params(ship_id: ShipId, cfg: &SpaceCityDailyParams) -> Self {
        Self {
            ship_id,
            supply_hold: ShipSupplyHold::default(),
            trade_cargo_hold: ShipTradeCargoHold::default(),
            firms: BTreeMap::new(),
            industrial_hold: BTreeMap::new(),
            shipboard_component_stock: BTreeMap::new(),
            workshop_progress_milli: 0,
            workshop_target_component: default_workshop_target(),
            workshop_enabled: true,
            cur_month_components_fabricated: 0,
            last_month_components_fabricated: 0,
            cumulative_components_fabricated: 0,
            cumulative_refit_bom_saved: Milli::ZERO,
            resupply_policy: ResupplyPolicy::Standard,
            promenade_rent_bp: cfg.default_promenade_rent_bp,
            onboard_factory_mode: OnboardFactoryMode::Auto,
            morale_bp: cfg.default_morale_bp,
            last_seen_system_id: None,
            last_owner_account: None,
            cur_month_promenade_gross: Milli::ZERO,
            cur_month_promenade_owner_income: Milli::ZERO,
            cur_month_civilian_wages: Milli::ZERO,
            cur_month_military_stipend: Milli::ZERO,
            cur_month_spares_output: Milli::ZERO,
            cur_month_ordnance_output: Milli::ZERO,
            cur_month_propellant_output: Milli::ZERO,
            cur_month_hp_repaired_milli: 0,
            last_month_promenade_gross: Milli::ZERO,
            last_month_promenade_owner_income: Milli::ZERO,
            last_month_civilian_wages: Milli::ZERO,
            last_month_military_stipend: Milli::ZERO,
            last_month_spares_output: Milli::ZERO,
            last_month_ordnance_output: Milli::ZERO,
            last_month_propellant_output: Milli::ZERO,
            last_month_hp_repaired_milli: 0,
            last_port_call: None,
        }
    }
}

// ============================= Authoritative SeatView Projection Struct =============================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewShipSpaceCity {
    pub ship_id: String,
    pub city_tier_label_zh: String,
    pub total_persons: i64,
    pub role_breakdown: BTreeMap<String, i64>,
    pub supply_days_left: u32,
    pub supply_days_left_milli: i64,
    pub morale_bp: u32,
    pub resupply_policy: String,
    pub resupply_policy_label_zh: String,
    pub promenade_rent_bp: u16,
    pub onboard_factory_mode: String,
    pub onboard_factory_mode_label_zh: String,
    pub supply_hold: ShipSupplyHold,
    pub food_cap_milli: Milli,
    pub consumer_goods_cap_milli: Milli,
    pub propellant_cap_milli: Milli,
    pub repair_spares_cap_milli: Milli,
    pub ordnance_cap_milli: Milli,
    pub feedstock_cap_milli: Milli,
    pub trade_cargo_hold: ShipTradeCargoHold,
    pub trade_cargo_loaded_milli: Milli,
    pub firms: Vec<ShipboardFirmEntry>,
    pub shipfirm_cash: Milli,
    pub promenade_monthly_income: Milli,
    pub promenade_gross_revenue: Milli,
    pub civilian_monthly_wages: Milli,
    pub military_monthly_stipend: Milli,
    pub factory_spares_output: Milli,
    pub factory_ordnance_output: Milli,
    pub refinery_propellant_output: Milli,
    pub deep_space_hp_repaired_milli: i64,
    pub last_port_call_planet: Option<String>,
    pub last_port_call_planet_name: Option<String>,
    pub last_port_call_day: Option<u64>,
    pub last_port_call_spent: Milli,
    pub last_port_call_harbour_dues: Milli,
    pub last_port_call_loaded_milli: Milli,
    pub last_port_call_berth_cap_milli: Milli,
    pub starport_bottlenecked: bool,
    pub subsistence_floor_hit: bool,
    pub cash_constrained: bool,
    pub status_note_zh: String,
    // --- [p4a-workshop-voyager] Capital/Titan Onboard Component Workshop Projection ---
    pub component_workshop_cells: u8,
    pub intact_workshop_cells: u8,
    pub workshop_enabled: bool,
    pub workshop_target_component: String,
    pub workshop_target_component_zh: String,
    pub workshop_progress_milli: i64,
    pub workshop_daily_fab_milli: i64,
    pub industrial_hold: BTreeMap<String, Milli>,
    pub industrial_hold_cap_per_res_milli: Milli,
    pub shipboard_component_stock: BTreeMap<String, u32>,
    pub monthly_components_fabricated: u32,
    pub cumulative_components_fabricated: u32,
    pub cumulative_refit_bom_saved: Milli,
}

// ============================= Helper Calculations (100% Pure Integer) =============================

#[derive(Debug, Clone, Copy, Default)]
pub struct DailySupplyNeeds {
    pub total_persons: i64,
    pub food_milli: Milli,
    pub consumer_goods_milli: Milli,
    pub propellant_milli: Milli,
    pub repair_spares_milli: Milli,
    pub ordnance_cap_milli: Milli,
    pub feedstock_cap_milli: Milli,
}

/// Resolve the real SFC payer/owner `AccountId` for `ship` (accounting for private NobleHouse fleets).
pub fn ship_owner_account(world: &WorldV2, ship: &ShipInstance) -> Option<AccountId> {
    match &ship.owner {
        OwnerId::NobleHouse(hid) => Some(AccountId::NobleHouse(hid.clone())),
        OwnerId::Polity(pid) => {
            if let Some(fid) = ship.fleet_id.as_deref() {
                if let Some(hid) = world
                    .polities
                    .get(pid)
                    .and_then(|p| p.fleets.get(fid))
                    .and_then(|f| f.owner_house.as_ref())
                {
                    return Some(AccountId::NobleHouse(hid.clone()));
                }
            }
            Some(AccountId::Polity(pid.clone()))
        }
        OwnerId::Corp(cid) => Some(AccountId::Corp(cid.clone())),
        OwnerId::NpcEco(nid) => Some(AccountId::NpcEco(nid.clone())),
        OwnerId::Market(_) | OwnerId::InternationalMarket => None,
    }
}

/// Resolve the polity affiliation of a ship (if any) for diplomacy & domestic port checks.
pub fn ship_affiliated_polity(world: &WorldV2, ship: &ShipInstance) -> Option<PolityId> {
    match &ship.owner {
        OwnerId::Polity(pid) => Some(pid.clone()),
        OwnerId::Corp(cid) => world.corps.get(cid).map(|c| c.host_polity_id.clone()),
        OwnerId::NobleHouse(hid) => world
            .governance
            .houses
            .get(hid)
            .map(|h| h.polity_id.clone())
            .or_else(|| Some(world.player_polity_id.clone())),
        OwnerId::NpcEco(_) | OwnerId::Market(_) | OwnerId::InternationalMarket => None,
    }
}

/// Compute role-by-role natural person counts `(naval_crew, marine, civilian, passenger, prisoner)`
/// directly from pre-fetched `&ShipInstance` and `Option<&[ShipOriginCohort]>` references (zero map lookups).
#[inline]
fn ship_role_person_counts_from_refs(
    ship: &ShipInstance,
    cohorts_opt: Option<&[ship_cohorts::ShipOriginCohort]>,
) -> (i64, i64, i64, i64, i64) {
    if let Some(list) = cohorts_opt {
        let mut nav = 0i64;
        let mut mar = 0i64;
        let mut civ = 0i64;
        let mut pax = 0i64;
        let mut pri = 0i64;
        for c in list {
            if c.persons <= 0 {
                continue;
            }
            match c.role {
                ShipCohortRole::NavalCrew => nav += c.persons,
                ShipCohortRole::Marine => mar += c.persons,
                ShipCohortRole::Civilian => civ += c.persons,
                ShipCohortRole::Passenger => pax += c.persons,
                ShipCohortRole::Prisoner => pri += c.persons,
            }
        }
        if nav + mar + civ + pax + pri > 0 {
            return (nav, mar, civ, pax, pri);
        }
    }
    (ship.crew_assigned as i64, 0, 0, 0, 0)
}

/// Return role-by-role natural person counts `(naval_crew, marine, civilian, passenger, prisoner)`
/// from `world.assets.ship_cohorts[ship_id]`, falling back cleanly to `ship.crew_assigned` when unmigrated.
pub fn ship_role_person_counts(world: &WorldV2, ship_id: &str) -> (i64, i64, i64, i64, i64) {
    if let Some(list) = world.assets.ship_cohorts.get(ship_id) {
        let mut nav = 0i64;
        let mut mar = 0i64;
        let mut civ = 0i64;
        let mut pax = 0i64;
        let mut pri = 0i64;
        for c in list {
            if c.persons <= 0 {
                continue;
            }
            match c.role {
                ShipCohortRole::NavalCrew => nav += c.persons,
                ShipCohortRole::Marine => mar += c.persons,
                ShipCohortRole::Civilian => civ += c.persons,
                ShipCohortRole::Passenger => pax += c.persons,
                ShipCohortRole::Prisoner => pri += c.persons,
            }
        }
        if nav + mar + civ + pax + pri > 0 {
            return (nav, mar, civ, pax, pri);
        }
    }
    let fallback_nav = world
        .assets
        .ships
        .get(ship_id)
        .map(|s| s.crew_assigned as i64)
        .unwrap_or(0);
    (fallback_nav, 0, 0, 0, 0)
}

pub fn role_breakdown_map(counts: (i64, i64, i64, i64, i64)) -> BTreeMap<String, i64> {
    let mut m = BTreeMap::new();
    m.insert("naval_crew".to_string(), counts.0);
    m.insert("marine".to_string(), counts.1);
    m.insert("civilian".to_string(), counts.2);
    m.insert("passenger".to_string(), counts.3);
    m.insert("prisoner".to_string(), counts.4);
    m
}

/// Count fitted city macro-block cells `(promenade, arms_factory, comp_workshop, refinery, habitat)`
/// on a single `MacroBlockLayout` with optional per-cell fitout overrides.
fn count_layout_city_cells(
    data: &sc_v2_data::types::CompiledV2Data,
    layout: &MacroBlockLayout,
    overrides: Option<&BTreeMap<u8, FitOutKind>>,
) -> (u8, u8, u8, u8, u8) {
    let mut prom = 0u8;
    let mut arms = 0u8;
    let mut comp_ws = 0u8;
    let mut refi = 0u8;
    let mut hab = 0u8;
    for blk in &layout.blocks {
        let cov_cells = blk.covered_cells_with_data(data, layout.chassis).ok();
        let cells = cov_cells
            .as_ref()
            .map(|v| v.len() as u8)
            .unwrap_or(1)
            .max(1);
        let mut fo = blk
            .fitout
            .unwrap_or_else(|| FitOutKind::default_for_shell_with_data(data, blk.shell));
        if let (Some(ov), Some(cov)) = (overrides, cov_cells.as_ref()) {
            for (&cell_id, &new_fo) in ov {
                if cov.contains(&cell_id) {
                    fo = new_fo;
                }
            }
        }
        match fo {
            FitOutKind::StarCommercialPromenade => prom = prom.saturating_add(cells),
            FitOutKind::ShipboardArmsFactory => arms = arms.saturating_add(cells),
            FitOutKind::ShipboardComponentWorkshop
                if fo.is_chassis_compatible_with_data(data, layout.chassis)
                    && blk.shell == ship_blocks::HullShellKind::OpenMegaBay =>
            {
                comp_ws = comp_ws.saturating_add(cells);
            }
            FitOutKind::HeavyOreSolarRefinery => refi = refi.saturating_add(cells),
            FitOutKind::CivilianHabitatCity => hab = hab.saturating_add(cells),
            _ => {}
        }
    }
    (prom, arms, comp_ws, refi, hab)
}

/// Zero-clone helper counting fitted macro-block cells `(promenade, arms_factory, comp_workshop, refinery, habitat, chassis_mass_scale)`
/// directly by reference without cloning `MacroBlockEvaluation` or recomputing `evaluate_macro_block_layout`.
fn count_fitted_city_blocks_for_ship(
    world: &WorldV2,
    ship_id: &str,
    civ_persons: i64,
) -> (u8, u8, u8, u8, u8, i64) {
    let layout_opt: Option<&MacroBlockLayout> = world
        .assets
        .ship_block_layouts
        .get(ship_id)
        .or_else(|| {
            let ship = world.assets.ships.get(ship_id)?;
            world
                .corps
                .values()
                .find_map(|c| c.blueprints.get(&ship.blueprint_id))
                .and_then(|bp| bp.block_layout.as_ref())
        });
    if let Some(layout) = layout_opt {
        let overrides = if world.assets.ship_block_layouts.contains_key(ship_id) {
            None
        } else {
            world
                .assets
                .ship_fitouts
                .get(ship_id)
                .filter(|m| !m.is_empty())
        };
        let (prom, arms, comp_ws, refi, hab) =
            count_layout_city_cells(world.data(), layout, overrides);
        let scale = layout.chassis.mass_scale_with_data(world.data()).clamp(1, 200) as i64;
        return (prom, arms, comp_ws, refi, hab, scale);
    }
    let min_civ = SpaceCityDailyParams::from_world(world).fallback_habitat_min_civilians;
    let fallback_hab = if civ_persons >= min_civ { 1 } else { 0 };
    (0, 0, 0, 0, fallback_hab, 1)
}

/// Compute daily operational supply needs for `ship_id` proportional to embarked `OriginCohort`
/// persons (`NavalCrew + Marine + Civilian + Passenger + Prisoner`) and hull dry mass.
pub fn compute_ship_daily_supply_needs(
    world: &WorldV2,
    ship_id: &str,
    underway_deep_space: bool,
) -> DailySupplyNeeds {
    let cfg = SpaceCityDailyParams::from_world(world);
    compute_ship_daily_supply_needs_with_params(world, ship_id, underway_deep_space, &cfg)
}

#[inline]
fn ship_chassis_mass_scale_with_params(
    world: &WorldV2,
    ship_id: &str,
    cfg: &SpaceCityDailyParams,
) -> i64 {
    world
        .assets
        .ship_block_layouts
        .get(ship_id)
        .map(|l| l.chassis)
        .or_else(|| {
            let ship = world.assets.ships.get(ship_id)?;
            world
                .corps
                .values()
                .find_map(|c| c.blueprints.get(&ship.blueprint_id))
                .and_then(|bp| bp.block_layout.as_ref())
                .map(|l| l.chassis)
        })
        .map_or(1i64, |ch| cfg.chassis_mass_scales[chassis_tier_slot(ch)])
        .max(1)
}

#[allow(clippy::too_many_arguments)]
#[inline]
fn compute_daily_supply_needs_from_parts(
    counts: (i64, i64, i64, i64, i64),
    dry_mass: i64,
    rel_bp: u32,
    firepower: i64,
    cargo_cap: i64,
    arms_cells: u8,
    comp_ws_cells: u8,
    refi_cells: u8,
    mass_scale: i64,
    underway_deep_space: bool,
    cfg: &SpaceCityDailyParams,
) -> DailySupplyNeeds {
    let total_persons = counts.0 + counts.1 + counts.2 + counts.3 + counts.4;
    let pri_cg_equiv = (counts.4 * cfg.prisoner_cg_weight_num) / cfg.prisoner_cg_weight_den;
    let cg_effective_persons = counts.0 + counts.1 + counts.2 + counts.3 + pri_cg_equiv;

    let food_raw = if total_persons <= 0 {
        0
    } else {
        mul_div_ceil(total_persons, cfg.daily_ship_food_per_1k_persons_milli, 1_000)
            .max(cfg.min_food_milli)
    };
    let cg_raw = if cg_effective_persons <= 0 {
        0
    } else {
        mul_div_ceil(
            cg_effective_persons,
            cfg.daily_ship_cg_per_1k_persons_milli,
            1_000,
        )
        .max(cfg.min_cg_milli)
    };

    let mass_div = if underway_deep_space {
        cfg.underway_prop_mass_div
    } else {
        cfg.docked_prop_mass_div
    };
    let base_prop = (dry_mass / mass_div).saturating_add(mul_div_floor(
        total_persons,
        cfg.prop_per_1k_persons_milli,
        1_000,
    ));
    let prop_raw = base_prop.max(cfg.min_prop_milli);

    let wear_bp = 10_000u32
        .saturating_sub(rel_bp)
        .max(cfg.spares_min_wear_bp) as i64;
    let spares_raw = mul_div_floor(dry_mass, wear_bp, cfg.spares_mass_wear_div)
        .saturating_add(mul_div_floor(
            total_persons,
            cfg.spares_per_1k_persons_milli,
            1_000,
        ))
        .max(cfg.min_spares_milli);

    let ord_cap_raw = (firepower / cfg.ordnance_firepower_div)
        .saturating_add(mul_div_floor(
            counts.1,
            cfg.ordnance_per_1k_marines_milli,
            1_000,
        ))
        .clamp(cfg.ordnance_min_milli, cfg.ordnance_max_milli);
    let ind_cells = (arms_cells as i64) + (comp_ws_cells as i64) + (refi_cells as i64);
    let feed_cap_raw = if ind_cells > 0 {
        ind_cells * mass_scale * cfg.feedstock_per_ind_cell_scale_milli
    } else {
        (cargo_cap / cfg.feedstock_cargo_fallback_div)
            .min(cfg.feedstock_cargo_fallback_cap_milli)
    };

    DailySupplyNeeds {
        total_persons,
        food_milli: Milli(food_raw),
        consumer_goods_milli: Milli(cg_raw),
        propellant_milli: Milli(prop_raw),
        repair_spares_milli: Milli(spares_raw),
        ordnance_cap_milli: Milli(ord_cap_raw),
        feedstock_cap_milli: Milli(feed_cap_raw),
    }
}

#[allow(clippy::too_many_arguments)]
fn compute_ship_daily_supply_needs_for_refs(
    world: &WorldV2,
    ship_id: &str,
    ship: &ShipInstance,
    city: &ShipSpaceCityState,
    cohorts_opt: Option<&[ship_cohorts::ShipOriginCohort]>,
    underway_deep_space: bool,
    cfg: &SpaceCityDailyParams,
) -> DailySupplyNeeds {
    let counts = ship_role_person_counts_from_refs(ship, cohorts_opt);
    let dry_mass = ship.specs.dry_mass_milli.max(20_000);
    let rel_bp = ship.specs.reliability_bp;
    let firepower = ship.specs.firepower_milli.max(0);
    let cargo_cap = ship.specs.cargo_cap_milli.max(0);

    let (arms_cells, comp_ws_cells, refi_cells, mass_scale) = if city.firms.is_empty() {
        (0u8, 0u8, 0u8, 1i64)
    } else {
        let a = city
            .firms
            .get(&ShipboardFirmKind::ShipboardArmsFactory)
            .map_or(0, |f| f.fitted_cells);
        let cw = city
            .firms
            .get(&ShipboardFirmKind::ShipboardComponentWorkshop)
            .map_or(0, |f| f.fitted_cells);
        let r = city
            .firms
            .get(&ShipboardFirmKind::HeavyOreSolarRefinery)
            .map_or(0, |f| f.fitted_cells);
        let ms = if a > 0 || cw > 0 || r > 0 {
            world
                .assets
                .ship_block_layouts
                .get(ship_id)
                .map(|l| l.chassis)
                .or_else(|| {
                    world
                        .corps
                        .values()
                        .find_map(|c| c.blueprints.get(&ship.blueprint_id))
                        .and_then(|bp| bp.block_layout.as_ref())
                        .map(|l| l.chassis)
                })
                .map_or(1i64, |ch| cfg.chassis_mass_scales[chassis_tier_slot(ch)])
        } else {
            1i64
        };
        (a, cw, r, ms)
    };

    compute_daily_supply_needs_from_parts(
        counts,
        dry_mass,
        rel_bp,
        firepower,
        cargo_cap,
        arms_cells,
        comp_ws_cells,
        refi_cells,
        mass_scale,
        underway_deep_space,
        cfg,
    )
}

fn compute_ship_daily_supply_needs_with_params(
    world: &WorldV2,
    ship_id: &str,
    underway_deep_space: bool,
    cfg: &SpaceCityDailyParams,
) -> DailySupplyNeeds {
    let counts = ship_role_person_counts(world, ship_id);
    let (dry_mass, rel_bp, firepower, cargo_cap) = world
        .assets
        .ships
        .get(ship_id)
        .map(|s| {
            (
                s.specs.dry_mass_milli.max(20_000),
                s.specs.reliability_bp,
                s.specs.firepower_milli.max(0),
                s.specs.cargo_cap_milli.max(0),
            )
        })
        .unwrap_or((180_000, 9_200, 10_000, 0));

    // --- [p3-blindbox-century] Zero-JSON-pointer O(1) lookup from reconciled `city.firms` ---
    let (arms_cells, comp_ws_cells, refi_cells, mass_scale) =
        match world.assets.space_cities.get(ship_id) {
            Some(city) if city.firms.is_empty() => (0u8, 0u8, 0u8, 1i64),
            Some(city) => {
                let a = city
                    .firms
                    .get(&ShipboardFirmKind::ShipboardArmsFactory)
                    .map_or(0, |f| f.fitted_cells);
                let cw = city
                    .firms
                    .get(&ShipboardFirmKind::ShipboardComponentWorkshop)
                    .map_or(0, |f| f.fitted_cells);
                let r = city
                    .firms
                    .get(&ShipboardFirmKind::HeavyOreSolarRefinery)
                    .map_or(0, |f| f.fitted_cells);
                let ms = if a > 0 || cw > 0 || r > 0 {
                    world
                        .assets
                        .ship_block_layouts
                        .get(ship_id)
                        .map(|l| l.chassis)
                        .or_else(|| {
                            let ship = world.assets.ships.get(ship_id)?;
                            world
                                .corps
                                .values()
                                .find_map(|c| c.blueprints.get(&ship.blueprint_id))
                                .and_then(|bp| bp.block_layout.as_ref())
                                .map(|l| l.chassis)
                        })
                        .map_or(1i64, |ch| cfg.chassis_mass_scales[chassis_tier_slot(ch)])
                } else {
                    1i64
                };
                (a, cw, r, ms)
            }
            None => {
                let (_, a, cw, r, _, ms) =
                    count_fitted_city_blocks_for_ship(world, ship_id, counts.2);
                (a, cw, r, ms)
            }
        };

    compute_daily_supply_needs_from_parts(
        counts,
        dry_mass,
        rel_bp,
        firepower,
        cargo_cap,
        arms_cells,
        comp_ws_cells,
        refi_cells,
        mass_scale,
        underway_deep_space,
        cfg,
    )
}

/// Guard 1 — 30-day Local Civilian Subsistence Floor (`planet_pop * daily_subsistence * protection_days`).
/// `PortCall` purchases from local `AgriFood` (`food`) and `LightConsumer` (`consumer_goods`) firms
/// can NEVER dip into this protected subsistence floor!
pub fn compute_planet_30d_subsistence_floor(planet_persons: i64, resource_id: &str) -> Milli {
    compute_planet_30d_subsistence_floor_with_params(
        &SpaceCityDailyParams::official_base(),
        planet_persons,
        resource_id,
    )
}

fn compute_planet_30d_subsistence_floor_with_params(
    cfg: &SpaceCityDailyParams,
    planet_persons: i64,
    resource_id: &str,
) -> Milli {
    let p = (planet_persons.max(0) / LABOR_PERSONS_PER_UNIT)
        .max(if planet_persons > 0 { 1 } else { 0 });
    let window_per_1k: i64 = match resource_id {
        "food" => cfg.food_subsistence_window_per_1k_units_milli,
        "consumer_goods" => cfg.cg_subsistence_window_per_1k_units_milli,
        _ => return Milli::ZERO,
    };
    Milli(mul_div_ceil(p, window_per_1k, 1_000))
}

/// Authoritative natural-person headcount living on `planet_id` for subsistence floor protection.
pub fn planet_resident_persons(world: &WorldV2, planet_id: &str) -> i64 {
    let pop_based = world
        .galaxy
        .planets
        .get(planet_id)
        .map(|p| p.population.max(0).saturating_mul(PERSONS_PER_POP))
        .unwrap_or(0);
    let pool_civ = world
        .galaxy
        .planets
        .get(planet_id)
        .and_then(|p| p.owner_polity.as_deref())
        .and_then(|pid| world.polities.get(pid))
        .and_then(|pol| pol.pop_pools.get(planet_id))
        .map(|pool| pool.civilian_persons.max(0))
        .unwrap_or(0);
    pop_based.max(pool_civ)
}

/// Guard 2 — Starport Daily Berth Throughput Cap (`base_capacity + city_and_industrial_districts * per_district + orbital_trade_hub_level * major_hub_bonus`).
pub fn compute_planet_starport_daily_throughput_cap(planet: &PlanetNode) -> Milli {
    compute_planet_starport_daily_throughput_cap_with_params(
        &SpaceCityDailyParams::official_base(),
        planet,
    )
}

fn compute_planet_starport_daily_throughput_cap_with_params(
    cfg: &SpaceCityDailyParams,
    planet: &PlanetNode,
) -> Milli {
    let city_cnt = planet
        .dev
        .districts
        .get(&PlanetDistrictKind::City)
        .copied()
        .unwrap_or(0) as i64;
    let mining_cnt = planet
        .dev
        .districts
        .get(&PlanetDistrictKind::Mining)
        .copied()
        .unwrap_or(0) as i64;
    let ind_bldg_cnt = planet
        .dev
        .buildings
        .iter()
        .filter(|b| {
            matches!(
                b,
                PlanetBuildingKind::AlloyFoundry
                    | PlanetBuildingKind::ConsumerPlant
                    | PlanetBuildingKind::HiTechFab
                    | PlanetBuildingKind::GasHarvester
            )
        })
        .count() as i64;
    let city_and_industrial = city_cnt + mining_cnt + ind_bldg_cnt;
    let hub_lv = civic_project_level(&planet.dev, ImperialProjectKind::OrbitalTradeHub) as i64;

    let cap_raw = cfg.starport_base_daily_cap_milli
        + city_and_industrial * cfg.starport_per_city_ind_district_milli
        + hub_lv * cfg.starport_orbital_hub_bonus_per_lv_milli;
    Milli(cap_raw.max(cfg.starport_base_daily_cap_milli))
}

/// Planet Port Harbour Dues rate in basis points, scaling with `OrbitalTradeHub`
/// level and whether the visiting ship is domestic vs foreign/neutral.
pub fn compute_planet_port_dues_bp(
    world: &WorldV2,
    planet: &PlanetNode,
    ship_polity: Option<&str>,
) -> u16 {
    let cfg = SpaceCityDailyParams::from_world(world);
    compute_planet_port_dues_bp_with_params(world, &cfg, planet, ship_polity)
}

fn compute_planet_port_dues_bp_with_params(
    world: &WorldV2,
    cfg: &SpaceCityDailyParams,
    planet: &PlanetNode,
    ship_polity: Option<&str>,
) -> u16 {
    let hub_lv = civic_project_level(&planet.dev, ImperialProjectKind::OrbitalTradeHub) as u16;
    let base_bp: u16 = cfg
        .port_dues_base_bp
        .saturating_add(hub_lv.saturating_mul(cfg.port_dues_per_hub_lv_bp));
    let planet_pol = planet.owner_polity.as_deref();
    let foreign_surcharge: u16 = match (ship_polity, planet_pol) {
        (Some(sp), Some(pp)) if sp == pp => 0,
        (Some(sp), Some(pp)) => {
            let has_pact = world
                .polities
                .get(sp)
                .and_then(|p| p.diplomacy.get(pp))
                .is_some_and(|d| matches!(d, DiplomaticState::TradePact));
            if has_pact {
                cfg.port_dues_trade_pact_surcharge_bp
            } else {
                cfg.port_dues_non_pact_surcharge_bp
            }
        }
        _ => cfg.port_dues_neutral_surcharge_bp,
    };
    base_bp
        .saturating_add(foreign_surcharge)
        .min(cfg.max_port_dues_bp)
}

// ============================= Initialization & Reconciliation =============================

#[inline]
fn advance_btree_iter_to<'a, V>(
    it: &mut std::iter::Peekable<std::collections::btree_map::Iter<'a, ShipId, V>>,
    target: &str,
) -> Option<&'a V> {
    while let Some(&(k, _)) = it.peek() {
        match k.as_str().cmp(target) {
            std::cmp::Ordering::Less => {
                it.next();
            }
            std::cmp::Ordering::Equal => {
                return it.next().map(|(_, v)| v);
            }
            std::cmp::Ordering::Greater => return None,
        }
    }
    None
}

#[inline]
fn sync_owner_account(
    polities: &BTreeMap<PolityId, crate::v2::types::PolityState>,
    ship: &ShipInstance,
    slot: &mut Option<AccountId>,
) {
    match &ship.owner {
        OwnerId::NobleHouse(hid) => {
            if !matches!(slot, Some(AccountId::NobleHouse(cur)) if cur == hid) {
                *slot = Some(AccountId::NobleHouse(hid.clone()));
            }
        }
        OwnerId::Polity(pid) => {
            let owner_house = ship.fleet_id.as_deref().and_then(|fid| {
                polities
                    .get(pid)
                    .and_then(|p| p.fleets.get(fid))
                    .and_then(|f| f.owner_house.as_ref())
            });
            if let Some(hid) = owner_house {
                if !matches!(slot, Some(AccountId::NobleHouse(cur)) if cur == hid) {
                    *slot = Some(AccountId::NobleHouse(hid.clone()));
                }
            } else if !matches!(slot, Some(AccountId::Polity(cur)) if cur == pid) {
                *slot = Some(AccountId::Polity(pid.clone()));
            }
        }
        OwnerId::Corp(cid) => {
            if !matches!(slot, Some(AccountId::Corp(cur)) if cur == cid) {
                *slot = Some(AccountId::Corp(cid.clone()));
            }
        }
        OwnerId::NpcEco(nid) => {
            if !matches!(slot, Some(AccountId::NpcEco(cur)) if cur == nid) {
                *slot = Some(AccountId::NpcEco(nid.clone()));
            }
        }
        OwnerId::Market(_) | OwnerId::InternationalMarket => {
            if slot.is_some() {
                *slot = None;
            }
        }
    }
}

#[inline]
fn sync_city_firms(
    city: &mut ShipSpaceCityState,
    ship_name: &str,
    civ_persons: i64,
    (prom_cells, arms_cells, comp_ws_cells, refi_cells, hab_cells): (u8, u8, u8, u8, u8),
) {
    if prom_cells == 0
        && arms_cells == 0
        && comp_ws_cells == 0
        && refi_cells == 0
        && hab_cells == 0
    {
        if !city.firms.is_empty() {
            city.firms.clear();
        }
        return;
    }

    let desired = [
        (ShipboardFirmKind::StarCommercialPromenade, prom_cells),
        (ShipboardFirmKind::ShipboardArmsFactory, arms_cells),
        (ShipboardFirmKind::ShipboardComponentWorkshop, comp_ws_cells),
        (ShipboardFirmKind::HeavyOreSolarRefinery, refi_cells),
        (ShipboardFirmKind::CivilianHabitatCity, hab_cells),
    ];
    let total_firm_cells: i64 = desired
        .iter()
        .map(|(_, c)| *c as i64)
        .sum::<i64>()
        .max(1);

    for (kind, cells) in desired {
        if cells > 0 {
            let emp = mul_div_floor(civ_persons.max(0), cells as i64, total_firm_cells);
            let entry = city.firms.entry(kind).or_insert_with(|| ShipboardFirmEntry {
                kind,
                name_zh: format!("{ship_name}·{}", kind.label_zh()),
                fitted_cells: cells,
                employed_civilians: emp,
                last_monthly_revenue: Milli::ZERO,
                last_monthly_wages_paid: Milli::ZERO,
                last_monthly_rent_and_tax_paid: Milli::ZERO,
                last_monthly_spares_output: Milli::ZERO,
                last_monthly_ordnance_output: Milli::ZERO,
                last_monthly_propellant_output: Milli::ZERO,
                active: true,
            });
            entry.fitted_cells = cells;
            entry.employed_civilians = emp;
            entry.active = true;
        } else {
            city.firms.remove(&kind);
        }
    }
}

/// Synchronize onboard `ShipboardFirmEntry` records against the ship's live `MacroBlockLayout`
/// (preserving accumulated monthly telemetry when already active), and clean up destroyed ships
/// with strict SFC I4 zero-balance closure on `AccountId::NpcEco("shipfirm:<ship_id>")`!
pub fn reconcile_space_cities(world: &mut WorldV2) {
    // 1. Single O(N) sorted two-pointer lockstep walk over `space_cities` and `ships`
    //    (both `BTreeMap<ShipId, _>` sorted identically by `ShipId`), collecting ONLY destroyed
    //    orphans and newly commissioned civilized ships — zero heap allocations on clean days!
    let mut orphan_ids: Vec<ShipId> = Vec::new();
    let mut new_ship_ids: Vec<ShipId> = Vec::new();
    {
        let mut city_it = world.assets.space_cities.keys().peekable();
        let mut ship_it = world.assets.ships.iter().peekable();
        while let (Some(&cid), Some(&(sid, sh))) = (city_it.peek(), ship_it.peek()) {
            match cid.cmp(sid) {
                std::cmp::Ordering::Less => {
                    orphan_ids.push(cid.clone());
                    city_it.next();
                }
                std::cmp::Ordering::Equal => {
                    city_it.next();
                    ship_it.next();
                }
                std::cmp::Ordering::Greater => {
                    if !crate::v2::wild_factions::is_non_civilized_owner(&sh.owner) {
                        new_ship_ids.push(sid.clone());
                    }
                    ship_it.next();
                }
            }
        }
        for cid in city_it {
            orphan_ids.push(cid.clone());
        }
        for (sid, sh) in ship_it {
            if !crate::v2::wild_factions::is_non_civilized_owner(&sh.owner) {
                new_ship_ids.push(sid.clone());
            }
        }
    }

    // 2. Clean up orphan `space_cities` for destroyed/removed ships while enforcing SFC I4!
    for sid in orphan_ids {
        let fallback_to = world
            .assets
            .space_cities
            .get(&sid)
            .and_then(|st| st.last_owner_account.clone())
            .filter(|acc| !matches!(acc, AccountId::External))
            .unwrap_or_else(|| AccountId::Households(world.player_polity_id.clone()));
        let firm_acc = shipfirm_account(&sid);
        let rem_bal = world.ledger.balance(&firm_acc);
        if rem_bal > Milli::ZERO && firm_acc != fallback_to {
            let _ = world.ledger.transfer(
                firm_acc.clone(),
                fallback_to,
                rem_bal,
                format!("shipfirm_liquidation_on_hull_loss:{sid}"),
                None,
            );
        }
        if world.ledger.balance(&firm_acc) == Milli::ZERO {
            let _ = world.ledger.close_account(&firm_acc);
        }
        world.assets.space_cities.remove(&sid);
    }

    // --- [p3-blindbox-century] Align periodic full sync with monthly boundary tick so daily ticks only sync new hulls ---
    let full_sync_day = (world.clock.day + 1) % crate::v2::types::DAYS_PER_MONTH_V2 == 0;
    if new_ship_ids.is_empty() && (!full_sync_day || world.assets.space_cities.is_empty()) {
        return;
    }

    // 3. Pre-index blueprint city-block cell counts ONCE across `world.corps` (exact first-corp
    //    precedence matching `world.corps.values().find_map(|c| c.blueprints.get(bp_id))`) so
    //    initializing new ships and monthly full-sync never rescan all corps per hull!
    let cfg = SpaceCityDailyParams::from_world(world);
    let data = world.data_arc();
    let mut bp_layouts: BTreeMap<&str, Option<&MacroBlockLayout>> = BTreeMap::new();
    let mut bp_cell_counts: BTreeMap<&str, Option<(u8, u8, u8, u8, u8)>> = BTreeMap::new();
    for corp in world.corps.values() {
        for (bp_id, bp) in &corp.blueprints {
            bp_layouts.entry(bp_id.as_str()).or_insert_with(|| {
                let layout_opt = bp.block_layout.as_ref();
                let counts_opt = layout_opt.map(|l| count_layout_city_cells(&data, l, None));
                bp_cell_counts.insert(bp_id.as_str(), counts_opt);
                layout_opt
            });
        }
    }

    // 4. Initialize brand-new active civilized hulls using the shared blueprint cache.
    if !new_ship_ids.is_empty() {
        let mut new_entries: Vec<(ShipId, ShipSpaceCityState)> =
            Vec::with_capacity(new_ship_ids.len());
        for sid in &new_ship_ids {
            let Some(ship) = world.assets.ships.get(sid) else {
                continue;
            };
            if crate::v2::wild_factions::is_non_civilized_owner(&ship.owner) {
                continue;
            }
            let owner_acc = ship_owner_account(world, ship);
            let cargo_cap = Milli(ship.specs.cargo_cap_milli.max(0));
            let init_sys_id = match &ship.location {
                LocationId::System(sys_id) | LocationId::Depot(sys_id) => Some(sys_id.clone()),
                _ => None,
            };
            let counts = ship_role_person_counts(world, sid);
            let fallback_hab = if counts.2 >= cfg.fallback_habitat_min_civilians {
                1
            } else {
                0
            };
            let cell_counts = if let Some(layout) = world.assets.ship_block_layouts.get(sid) {
                count_layout_city_cells(&data, layout, None)
            } else if let Some(ov) = world
                .assets
                .ship_fitouts
                .get(sid)
                .filter(|m| !m.is_empty())
            {
                if let Some(layout) = bp_layouts.get(ship.blueprint_id.as_str()).copied().flatten()
                {
                    count_layout_city_cells(&data, layout, Some(ov))
                } else {
                    (0, 0, 0, 0, fallback_hab)
                }
            } else {
                bp_cell_counts
                    .get(ship.blueprint_id.as_str())
                    .copied()
                    .flatten()
                    .unwrap_or((0, 0, 0, 0, fallback_hab))
            };
            let needs = compute_ship_daily_supply_needs_with_params(world, sid, false, &cfg);
            let mut city = ShipSpaceCityState::new_with_params(sid.clone(), &cfg);
            city.last_owner_account = owner_acc;
            city.trade_cargo_hold.capacity_milli = cargo_cap;
            let init_days = cfg.commissioning_supply_days;
            city.supply_hold = ShipSupplyHold {
                food_days_milli: Milli(needs.food_milli.raw().saturating_mul(init_days)),
                consumer_goods_milli: Milli(
                    needs.consumer_goods_milli.raw().saturating_mul(init_days),
                ),
                propellant_milli: Milli(needs.propellant_milli.raw().saturating_mul(init_days)),
                repair_spares_milli: Milli(
                    needs.repair_spares_milli.raw().saturating_mul(init_days),
                ),
                ordnance_milli: needs.ordnance_cap_milli,
                industrial_feedstock_milli: Milli::ZERO,
            };
            if let Some(sys_id) = init_sys_id {
                city.last_seen_system_id = Some(sys_id);
            }
            sync_city_firms(&mut city, &ship.name, counts.2, cell_counts);
            new_entries.push((sid.clone(), city));
        }
        for (sid, city) in new_entries {
            world.assets.space_cities.insert(sid, city);
        }
    }

    // 5. Monthly boundary full sync: in-place lockstep pass over `space_cities` + `ships` +
    //    `ship_cohorts` + `ship_block_layouts` + `ship_fitouts` with zero ShipId clones or BTreeMap::get!
    if full_sync_day {
        let polities = &world.polities;
        let ships = &world.assets.ships;
        let space_cities = &mut world.assets.space_cities;
        let mut cohort_it = world.assets.ship_cohorts.iter().peekable();
        let mut layout_it = world.assets.ship_block_layouts.iter().peekable();
        let mut fitout_it = world.assets.ship_fitouts.iter().peekable();
        let mut city_it = space_cities.iter_mut().peekable();
        let mut ship_it = ships.iter().peekable();
        loop {
            let ord = match (city_it.peek(), ship_it.peek()) {
                (Some((cid, _)), Some(&(sid, _))) => (*cid).cmp(sid),
                _ => break,
            };
            match ord {
                std::cmp::Ordering::Less => {
                    city_it.next();
                }
                std::cmp::Ordering::Greater => {
                    ship_it.next();
                }
                std::cmp::Ordering::Equal => {
                    let (_, city) = city_it.next().unwrap();
                    let (sid, sh) = ship_it.next().unwrap();
                    if crate::v2::wild_factions::is_non_civilized_owner(&sh.owner) {
                        continue;
                    }
                    sync_owner_account(polities, sh, &mut city.last_owner_account);
                    city.trade_cargo_hold.capacity_milli = Milli(sh.specs.cargo_cap_milli.max(0));
                    let civ_persons: i64 = advance_btree_iter_to(&mut cohort_it, sid.as_str())
                        .map(|list| {
                            list.iter()
                                .filter(|c| {
                                    c.persons > 0 && matches!(c.role, ShipCohortRole::Civilian)
                                })
                                .map(|c| c.persons)
                                .sum()
                        })
                        .unwrap_or(0);
                    let ship_layout = advance_btree_iter_to(&mut layout_it, sid.as_str());
                    let ship_fitout = advance_btree_iter_to(&mut fitout_it, sid.as_str())
                        .filter(|m| !m.is_empty());
                    let fallback_hab = if civ_persons >= cfg.fallback_habitat_min_civilians {
                        1
                    } else {
                        0
                    };
                    let cell_counts = if let Some(layout) = ship_layout {
                        count_layout_city_cells(&data, layout, None)
                    } else if let Some(ov) = ship_fitout {
                        if let Some(layout) =
                            bp_layouts.get(sh.blueprint_id.as_str()).copied().flatten()
                        {
                            count_layout_city_cells(&data, layout, Some(ov))
                        } else {
                            (0, 0, 0, 0, fallback_hab)
                        }
                    } else {
                        bp_cell_counts
                            .get(sh.blueprint_id.as_str())
                            .copied()
                            .flatten()
                            .unwrap_or((0, 0, 0, 0, fallback_hab))
                    };
                    sync_city_firms(city, &sh.name, civ_persons, cell_counts);
                }
            }
        }
    }
}

pub fn ensure_ship_space_city_initialized(world: &mut WorldV2, ship_id: &str) {
    let Some((is_non_civ, owner_acc, cargo_cap, init_sys_id, ship_name)) =
        world.assets.ships.get(ship_id).map(|ship| {
            let non_civ = crate::v2::wild_factions::is_non_civilized_owner(&ship.owner);
            let oacc = if non_civ {
                None
            } else {
                ship_owner_account(world, ship)
            };
            let ccap = Milli(ship.specs.cargo_cap_milli.max(0));
            let sys_opt = match &ship.location {
                LocationId::System(sys_id) | LocationId::Depot(sys_id) => Some(sys_id.clone()),
                _ => None,
            };
            (non_civ, oacc, ccap, sys_opt, ship.name.clone())
        })
    else {
        return;
    };
    if is_non_civ {
        return;
    }
    let cfg = SpaceCityDailyParams::from_world(world);
    let counts = ship_role_person_counts(world, ship_id);
    let (prom_cells, arms_cells, comp_ws_cells, refi_cells, hab_cells, _) =
        count_fitted_city_blocks_for_ship(world, ship_id, counts.2);

    let is_new = !world.assets.space_cities.contains_key(ship_id);
    let needs = if is_new {
        compute_ship_daily_supply_needs_with_params(world, ship_id, false, &cfg)
    } else {
        DailySupplyNeeds::default()
    };
    let city = world
        .assets
        .space_cities
        .entry(ship_id.to_string())
        .or_insert_with(|| ShipSpaceCityState::new_with_params(ship_id.to_string(), &cfg));

    city.last_owner_account = owner_acc;
    city.trade_cargo_hold.capacity_milli = cargo_cap;

    if is_new {
        // Initial shipyard commissioning stores (`commissioning_supply_days` for initial crew on delivery;
        // later embarkations of 150k–5M cohorts must procure real supplies via planetary PortCall!).
        let init_days = cfg.commissioning_supply_days;
        city.supply_hold = ShipSupplyHold {
            food_days_milli: Milli(needs.food_milli.raw().saturating_mul(init_days)),
            consumer_goods_milli: Milli(needs.consumer_goods_milli.raw().saturating_mul(init_days)),
            propellant_milli: Milli(needs.propellant_milli.raw().saturating_mul(init_days)),
            repair_spares_milli: Milli(needs.repair_spares_milli.raw().saturating_mul(init_days)),
            ordnance_milli: needs.ordnance_cap_milli,
            industrial_feedstock_milli: Milli::ZERO,
        };
        if let Some(sys_id) = init_sys_id {
            city.last_seen_system_id = Some(sys_id);
        }
    }

    // Sync onboard enterprises (`ShipboardFirmEntry`) from current fitted interior modules!
    sync_city_firms(
        city,
        &ship_name,
        counts.2,
        (prom_cells, arms_cells, comp_ws_cells, refi_cells, hab_cells),
    );
}

// ============================= Real-Money Planetary `PortCall` Resupply =============================

/// Determine if `planet` in `sys_id` is open for peaceful commercial/naval `PortCall` resupply by `ship`.
pub fn is_planet_open_for_port_call(
    world: &WorldV2,
    ship: &ShipInstance,
    sys_id: &str,
    planet: &PlanetNode,
) -> bool {
    if !planet.habitable || planet.stage != ColonizationStage::Operational {
        return false;
    }
    let Some(sys) = world.galaxy.systems.get(sys_id) else {
        return false;
    };
    if sys.blockaded_days > 0 || world.battles.iter().any(|b| b.system_id == sys_id) {
        return false;
    }
    let Some(planet_polity) = planet.owner_polity.as_deref() else {
        return false;
    };
    // Occupied planets under foreign military siege cannot run open civilian port calls.
    if sys.occupied_by.as_deref().is_some_and(|occ| occ != planet_polity) {
        return false;
    }
    // Check revolt hostility vs ship's affiliated polity
    let ship_polity = ship_affiliated_polity(world, ship);
    if let Some(sp) = ship_polity.as_deref() {
        if crate::v2::military::polities_at_war(world, sp, planet_polity) {
            return false;
        }
        if sp == planet_polity {
            let in_revolt = world
                .governance
                .planets
                .get(&planet.id)
                .is_some_and(|g| matches!(g.governance, PlanetGovernance::Revolt { .. }));
            if in_revolt {
                return false;
            }
        }
    }
    true
}

/// Execute a 100% real-account planetary `PortCall` resupply for `ship_id` at `planet_id`.
///
/// Enforces:
/// 1. **Guard 1 — 30-Day Civilian Subsistence Protection**: `food` and `consumer_goods` purchases
///    from local `AgriFood` / `LightConsumer` firms are capped at `max(0, firm_inv - subsistence_floor)`.
/// 2. **Guard 2 — Starport Daily Berth Throughput Cap**: total loaded tonnage across all supplies
///    on `planet_id` today cannot exceed `compute_planet_starport_daily_throughput_cap(planet) - used_today`.
/// 3. **100% Real-Account Settlement**: `ShipOwner -> DomesticFirm` (or `DomesticCorpPool`/`Households`
///    fallback only if no firm exists for that sector) + Port Harbour Dues (`port_dues_bp`)
///    `ShipOwner -> LocalAdmin / NobleHouse / Polity`. Bounded strictly by `ShipOwner`'s cash (`0` money creation!).
pub fn execute_ship_port_call_resupply(
    world: &mut WorldV2,
    ship_id: &str,
    planet_id: &str,
    planet_daily_berth_used: &mut BTreeMap<PlanetId, Milli>,
) -> Result<PortCallReceipt, CoreError> {
    let cfg = SpaceCityDailyParams::from_world(world);
    let mkt_cfg = MarketBakedConfig::from_world(world);
    execute_ship_port_call_resupply_inner(
        world,
        ship_id,
        planet_id,
        planet_daily_berth_used,
        None,
        None,
        &cfg,
        &mkt_cfg,
    )
}

struct PrecheckedPortPlanet<'a> {
    planet_name: &'a str,
    planet_system_id: &'a str,
    owner_polity: &'a str,
    starport_cap: Milli,
    food_floor: Milli,
    cg_floor: Milli,
    owner_acc: Option<&'a AccountId>,
    ship_polity: Option<&'a str>,
}

#[allow(clippy::too_many_arguments)]
fn execute_ship_port_call_resupply_inner(
    world: &mut WorldV2,
    ship_id: &str,
    planet_id: &str,
    planet_daily_berth_used: &mut BTreeMap<PlanetId, Milli>,
    precomputed_needs: Option<DailySupplyNeeds>,
    prechecked_port: Option<PrecheckedPortPlanet<'_>>,
    cfg: &SpaceCityDailyParams,
    mkt_cfg: &MarketBakedConfig,
) -> Result<PortCallReceipt, CoreError> {
    // --- [p3-blindbox-century] Avoid redundant macro-block layout re-eval & PlanetNode deep-clone on every port call ---
    if !world.assets.space_cities.contains_key(ship_id) {
        ensure_ship_space_city_initialized(world, ship_id);
    }

    let (owner_acc, ship_pol, missing_hp, is_non_civ) = if let Some(ref pre) = prechecked_port {
        let ship = world
            .assets
            .ships
            .get(ship_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到舰船: {ship_id}")))?;
        let is_non_civ = crate::v2::wild_factions::is_non_civilized_owner(&ship.owner);
        let missing_hp = (ship.specs.max_hp_milli - ship.hp_milli).max(0);
        (
            pre.owner_acc.cloned(),
            pre.ship_polity.map(str::to_string),
            missing_hp,
            is_non_civ,
        )
    } else {
        let ship = world
            .assets
            .ships
            .get(ship_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到舰船: {ship_id}")))?;
        let is_non_civ = crate::v2::wild_factions::is_non_civilized_owner(&ship.owner);
        let ship_pol = ship_affiliated_polity(world, ship);
        let owner_acc = ship_owner_account(world, ship);
        let missing_hp = (ship.specs.max_hp_milli - ship.hp_milli).max(0);
        (owner_acc, ship_pol, missing_hp, is_non_civ)
    };
    if is_non_civ {
        return Err(CoreError::InvalidAction(
            "虚空虫群生物单位不支持星港补给与空间城结算".into(),
        ));
    }
    let (
        planet_name,
        planet_system_id,
        planet_polity_opt,
        starport_cap,
        port_dues_bp,
        pre_floors,
    ) = if let Some(pre) = prechecked_port {
        let pl = world
            .galaxy
            .planets
            .get(planet_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到星球: {planet_id}")))?;
        (
            pre.planet_name.to_string(),
            pre.planet_system_id.to_string(),
            Some(pre.owner_polity.to_string()),
            pre.starport_cap,
            compute_planet_port_dues_bp_with_params(world, cfg, pl, ship_pol.as_deref()),
            Some((pre.food_floor, pre.cg_floor)),
        )
    } else {
        let ship = world
            .assets
            .ships
            .get(ship_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到舰船: {ship_id}")))?;
        let pl = world
            .galaxy
            .planets
            .get(planet_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到星球: {planet_id}")))?;
        if !is_planet_open_for_port_call(world, ship, &pl.system_id, pl) {
            return Err(CoreError::InvalidAction(format!(
                "星球「{}」当前处于封锁、交战或未建城状态，无法开放星港补给",
                pl.name
            )));
        }
        (
            pl.name.clone(),
            pl.system_id.clone(),
            pl.owner_polity.clone(),
            compute_planet_starport_daily_throughput_cap_with_params(cfg, pl),
            compute_planet_port_dues_bp_with_params(world, cfg, pl, ship_pol.as_deref()),
            None,
        )
    };

    let Some(owner_acc) = owner_acc else {
        return Err(CoreError::InvalidAction("舰船无有效结算账户".into()));
    };
    let Some(planet_polity) = planet_polity_opt else {
        return Err(CoreError::InvalidAction("补给星球无所属政权".into()));
    };

    let policy = world
        .assets
        .space_cities
        .get(ship_id)
        .map(|c| c.resupply_policy)
        .unwrap_or(ResupplyPolicy::Standard);
    let factory_mode = world
        .assets
        .space_cities
        .get(ship_id)
        .map(|c| c.onboard_factory_mode)
        .unwrap_or(OnboardFactoryMode::Auto);

    let (food_floor, cg_floor) = if let Some((ff, cf)) = pre_floors {
        (ff, cf)
    } else {
        let planet_persons = planet_resident_persons(world, planet_id);
        (
            compute_planet_30d_subsistence_floor_with_params(cfg, planet_persons, "food"),
            compute_planet_30d_subsistence_floor_with_params(cfg, planet_persons, "consumer_goods"),
        )
    };
    let already_used = planet_daily_berth_used
        .get(planet_id)
        .copied()
        .unwrap_or(Milli::ZERO);
    let mut rem_berth = (starport_cap - already_used).max(Milli::ZERO);

    let ruler_acc = local_ruler_account(world, &planet_polity, planet_id);

    let mut receipt = PortCallReceipt {
        planet_id: planet_id.to_string(),
        planet_name,
        day: world.clock.day,
        starport_daily_cap: starport_cap,
        planet_food_subsistence_floor: food_floor,
        planet_cg_subsistence_floor: cg_floor,
        port_dues_bp,
        ..Default::default()
    };

    let target_days = policy.target_days_with_params(cfg);
    if target_days <= 0 {
        if let Some(city) = world.assets.space_cities.get_mut(ship_id) {
            city.last_port_call = Some(receipt.clone());
        }
        return Ok(receipt);
    }

    let needs = precomputed_needs.unwrap_or_else(|| {
        compute_ship_daily_supply_needs_with_params(world, ship_id, false, cfg)
    });
    let Some(cur_hold) = world
        .assets
        .space_cities
        .get(ship_id)
        .map(|c| c.supply_hold.clone())
    else {
        return Ok(receipt);
    };

    // Extra repair spares deficit if ship hull is currently damaged!
    let dmg_spares_need = Milli(
        (missing_hp / cfg.damaged_hp_spares_divisor).clamp(0, cfg.damaged_hp_spares_cap_milli),
    );

    let want_food = (Milli(needs.food_milli.raw().saturating_mul(target_days))
        - cur_hold.food_days_milli)
        .max(Milli::ZERO);
    let want_cg = (Milli(needs.consumer_goods_milli.raw().saturating_mul(target_days))
        - cur_hold.consumer_goods_milli)
        .max(Milli::ZERO);
    let want_prop = (Milli(needs.propellant_milli.raw().saturating_mul(target_days))
        - cur_hold.propellant_milli)
        .max(Milli::ZERO);
    let want_spares = (Milli(needs.repair_spares_milli.raw().saturating_mul(target_days))
        + dmg_spares_need
        - cur_hold.repair_spares_milli)
        .max(Milli::ZERO);
    let want_feedstock = if factory_mode != OnboardFactoryMode::Standby
        && needs.feedstock_cap_milli > Milli::ZERO
    {
        let mult = if policy == ResupplyPolicy::ExpeditionMax {
            cfg.expedition_feedstock_mult
        } else {
            1
        };
        (Milli(needs.feedstock_cap_milli.raw().saturating_mul(mult))
            - cur_hold.industrial_feedstock_milli)
            .max(Milli::ZERO)
    } else {
        Milli::ZERO
    };

    let (want_ws_alloys, want_ws_sc, want_ws_comp, want_ws_gas) = {
        let Some(city) = world.assets.space_cities.get(ship_id) else {
            return Ok(receipt);
        };
        let ws_cells = city
            .firms
            .get(&ShipboardFirmKind::ShipboardComponentWorkshop)
            .map(|f| f.fitted_cells)
            .unwrap_or(0);
        let mult = if policy == ResupplyPolicy::ExpeditionMax {
            cfg.expedition_feedstock_mult
        } else {
            1
        };
        let ind_cap_per_res = if ws_cells > 0 {
            Milli((ws_cells as i64) * cfg.workshop_ind_hold_per_cell_milli * mult)
        } else {
            Milli::ZERO
        };
        if ws_cells == 0
            || !city.workshop_enabled
            || factory_mode == OnboardFactoryMode::Standby
            || ind_cap_per_res <= Milli::ZERO
        {
            (Milli::ZERO, Milli::ZERO, Milli::ZERO, Milli::ZERO)
        } else {
            let want_ind_res = |res: &str| -> Milli {
                let have = city
                    .industrial_hold
                    .get(res)
                    .copied()
                    .unwrap_or(Milli::ZERO);
                (ind_cap_per_res - have).max(Milli::ZERO)
            };
            (
                want_ind_res("alloys"),
                want_ind_res("superconductors"),
                want_ind_res("composites"),
                want_ind_res("rare_gas"),
            )
        }
    };

    let total_wanted = want_food
        + want_cg
        + want_prop
        + want_spares
        + want_feedstock
        + want_ws_alloys
        + want_ws_sc
        + want_ws_comp
        + want_ws_gas;
    if total_wanted <= Milli::ZERO {
        if let Some(city) = world.assets.space_cities.get_mut(ship_id) {
            city.last_port_call = Some(receipt.clone());
        }
        return Ok(receipt);
    }

    if rem_berth <= Milli::ZERO {
        receipt.starport_bottlenecked = true;
        if let Some(city) = world.assets.space_cities.get_mut(ship_id) {
            city.last_port_call = Some(receipt.clone());
        }
        return Ok(receipt);
    }

    let mut rem_cash = world.ledger.balance(&owner_acc);
    if rem_cash <= Milli::ZERO {
        receipt.cash_constrained = true;
        if let Some(city) = world.assets.space_cities.get_mut(ship_id) {
            city.last_port_call = Some(receipt.clone());
        }
        return Ok(receipt);
    }

    // Priority order: life-critical Food -> Propellant -> Consumer Goods -> Repair Spares -> Factory Feedstock -> Workshop Industrial Hold.
    let shopping_list: [(&str, FirmSector, Milli, Milli, bool); 9] = [
        ("food", FirmSector::AgriFood, want_food, food_floor, false),
        ("energy", FirmSector::EnergyGrid, want_prop, Milli::ZERO, false),
        (
            "consumer_goods",
            FirmSector::LightConsumer,
            want_cg,
            cg_floor,
            false,
        ),
        (
            "alloys",
            FirmSector::HeavyAlloy,
            want_spares,
            Milli::ZERO,
            false,
        ),
        (
            "minerals",
            FirmSector::Mining,
            want_feedstock,
            Milli::ZERO,
            false,
        ),
        (
            "alloys",
            FirmSector::HeavyAlloy,
            want_ws_alloys,
            Milli::ZERO,
            true,
        ),
        (
            "superconductors",
            FirmSector::HiTech,
            want_ws_sc,
            Milli::ZERO,
            true,
        ),
        (
            "composites",
            FirmSector::HiTech,
            want_ws_comp,
            Milli::ZERO,
            true,
        ),
        (
            "rare_gas",
            FirmSector::RareGas,
            want_ws_gas,
            Milli::ZERO,
            true,
        ),
    ];

    for (res_id, sector, wanted, sub_floor, into_industrial_hold) in shopping_list {
        if wanted <= Milli::ZERO {
            continue;
        }
        if rem_berth <= Milli::ZERO {
            receipt.starport_bottlenecked = true;
            break;
        }
        let ind_cash_floor = match &owner_acc {
            AccountId::NobleHouse(_) => Milli::from_int(cfg.noble_ind_hold_cash_floor_cr),
            _ => Milli::from_int(cfg.default_ind_hold_cash_floor_cr),
        };
        let line_spendable_cash = if into_industrial_hold {
            (rem_cash - ind_cash_floor).max(Milli::ZERO)
        } else {
            rem_cash
        };
        if line_spendable_cash <= Milli::ZERO {
            if !into_industrial_hold {
                receipt.cash_constrained = true;
                break;
            }
            continue;
        }

        let charge_dues = owner_acc != ruler_acc && port_dues_bp > 0;
        let has_local_firm = world
            .galaxy
            .planets
            .get(planet_id)
            .is_some_and(|p| p.dev.firms.contains_key(&sector));

        let mut loaded_this_line = Milli::ZERO;

        if has_local_firm {
            let (firm_id, avail_inv, ask_price, unit_cost) = {
                let pl = &world.galaxy.planets[planet_id];
                let firm = &pl.dev.firms[&sector];
                let avail = firm
                    .output_inventory
                    .get(res_id)
                    .copied()
                    .unwrap_or(Milli::ZERO);
                let ask = firm_ask_price_with_cfg(world, mkt_cfg, firm, res_id, &planet_polity);
                let uc = firm
                    .inventory_unit_cost
                    .get(res_id)
                    .copied()
                    .unwrap_or_else(|| ask.mul_bp_floor(cfg.fallback_firm_unit_cost_bp));
                (firm.id.clone(), avail, ask, uc)
            };

            // Guard 1: strictly protect 30-day local civilian subsistence floor!
            let purchasable_surplus = Milli((avail_inv.raw() - sub_floor.raw()).max(0));
            if purchasable_surplus < wanted && sub_floor > Milli::ZERO {
                receipt.subsistence_floor_hit = true;
            }

            if purchasable_surplus > Milli::ZERO && ask_price > Milli::ZERO {
                let unit_dues = if charge_dues {
                    ask_price.mul_bp_floor(port_dues_bp as i64)
                } else {
                    Milli::ZERO
                };
                let landed_unit_price = ask_price + unit_dues;
                let max_by_berth = wanted.min(purchasable_surplus).min(rem_berth);
                if wanted.min(purchasable_surplus) > rem_berth {
                    receipt.starport_bottlenecked = true;
                }
                let afford_qty = milli_div_floor(line_spendable_cash, landed_unit_price);
                if afford_qty < max_by_berth && !into_industrial_hold {
                    receipt.cash_constrained = true;
                }
                let fill_qty = max_by_berth.min(afford_qty);

                if fill_qty > Milli::ZERO {
                    let firm_pay = milli_mul_ceil(fill_qty, ask_price).min(line_spendable_cash);
                    let dues_pay = if charge_dues {
                        milli_mul_floor(fill_qty, unit_dues).min(line_spendable_cash - firm_pay)
                    } else {
                        Milli::ZERO
                    };
                    let seller_acc = AccountId::DomesticFirm(firm_id.clone());

                    if firm_pay > Milli::ZERO && owner_acc != seller_acc {
                        world.ledger.transfer(
                            owner_acc.clone(),
                            seller_acc.clone(),
                            firm_pay,
                            "port_call_supply",
                            None,
                        )?;
                    }
                    if dues_pay > Milli::ZERO && owner_acc != ruler_acc {
                        world.ledger.transfer(
                            owner_acc.clone(),
                            ruler_acc.clone(),
                            dues_pay,
                            "port_harbour_dues",
                            None,
                        )?;
                        if ruler_acc == AccountId::Polity(planet_polity.clone()) {
                            if let Some(pol) = world.polities.get_mut(&planet_polity) {
                                pol.current_month_tariff_acc += dues_pay;
                            }
                        }
                    }

                    // Deduct real finished inventory & update firm revenue/sales/cash
                    // --- [p3-blindbox-century] Record mid-month PortCall firm sales into `mobilization::pending_sales`
                    // so Day-30 Phase-2 settlement carries realized revenue/COGS into monthly P&L, and weight transient
                    // foreign/nomad port stops at 15% so local utilities never over-build for passing nomad arks! ---
                    let cogs = milli_mul_floor(fill_qty, unit_cost);
                    let new_firm_bal = world.ledger.balance(&seller_acc);
                    if let Some(pl) = world.galaxy.planets.get_mut(planet_id) {
                        if let Some(firm) = pl.dev.firms.get_mut(&sector) {
                            if let Some(slot) = firm.output_inventory.get_mut(res_id) {
                                *slot = Milli((slot.raw() - fill_qty.raw()).max(0));
                            }
                            firm.last_sales_volume += fill_qty;
                            firm.last_revenue += firm_pay;
                            firm.last_input_cost += cogs;
                            firm.cash = new_firm_bal;
                        }
                    }
                    {
                        let sale = world
                            .ledger
                            .mobilization
                            .entry(planet_polity.clone())
                            .or_default()
                            .pending_sales
                            .entry(firm_id.clone())
                            .or_default();
                        sale.0 += fill_qty;
                        sale.1 += firm_pay;
                        sale.2 += cogs;
                    }
                    if let Some(dm) = world.markets.domestic.get_mut(&planet_polity) {
                        let demand_signal = if ship_pol.as_deref() == Some(planet_polity.as_str()) {
                            fill_qty
                        } else {
                            fill_qty.mul_bp_floor(cfg.foreign_demand_signal_bp)
                        };
                        if demand_signal > Milli::ZERO {
                            *dm.monthly_demand
                                .entry(res_id.to_string())
                                .or_insert(Milli::ZERO) += demand_signal;
                        }
                    }

                    rem_cash = world.ledger.balance(&owner_acc);
                    rem_berth = (rem_berth - fill_qty).max(Milli::ZERO);
                    loaded_this_line = fill_qty;
                    receipt.paid_to_firms += firm_pay;
                    receipt.harbour_dues_paid += dues_pay;
                    receipt.total_spent += firm_pay + dues_pay;
                }
            }
        } else {
            // Fallback ONLY when no local DomesticFirm exists on this planet: draw from local system
            // Market physical stock (still strictly enforcing Guard 1 subsistence floor & Guard 2 berth cap!),
            // paying `DomesticCorpPool` (or `Households` if pool unseeded) + harbour dues to `ruler_acc`.
            let mkt_owner = OwnerId::Market(planet_polity.clone());
            let mkt_loc = LocationId::System(planet_system_id.clone());
            let item = ItemKey::resource(res_id);
            let stock = world.assets.stock(&mkt_owner, &mkt_loc, &item, None);
            let purchasable_surplus = Milli((stock.raw() - sub_floor.raw()).max(0));
            if purchasable_surplus < wanted && sub_floor > Milli::ZERO {
                receipt.subsistence_floor_hit = true;
            }
            let ask_price = vic3_economy::domestic_price(world, &planet_polity, res_id);
            if purchasable_surplus > Milli::ZERO && ask_price > Milli::ZERO {
                let unit_dues = if charge_dues {
                    ask_price.mul_bp_floor(port_dues_bp as i64)
                } else {
                    Milli::ZERO
                };
                let landed_unit_price = ask_price + unit_dues;
                let max_by_berth = wanted.min(purchasable_surplus).min(rem_berth);
                if wanted.min(purchasable_surplus) > rem_berth {
                    receipt.starport_bottlenecked = true;
                }
                let afford_qty = milli_div_floor(line_spendable_cash, landed_unit_price);
                if afford_qty < max_by_berth && !into_industrial_hold {
                    receipt.cash_constrained = true;
                }
                let fill_qty = max_by_berth.min(afford_qty);
                if fill_qty > Milli::ZERO {
                    let firm_pay = milli_mul_ceil(fill_qty, ask_price).min(line_spendable_cash);
                    let dues_pay = if charge_dues {
                        milli_mul_floor(fill_qty, unit_dues).min(line_spendable_cash - firm_pay)
                    } else {
                        Milli::ZERO
                    };
                    let pool_acc = AccountId::DomesticCorpPool(planet_polity.clone());
                    let fallback_seller = if world.ledger.balances.contains_key(&pool_acc) {
                        pool_acc
                    } else {
                        AccountId::Households(planet_polity.clone())
                    };
                    if firm_pay > Milli::ZERO && owner_acc != fallback_seller {
                        world.ledger.transfer(
                            owner_acc.clone(),
                            fallback_seller,
                            firm_pay,
                            "port_call_fallback",
                            None,
                        )?;
                    }
                    if dues_pay > Milli::ZERO && owner_acc != ruler_acc {
                        world.ledger.transfer(
                            owner_acc.clone(),
                            ruler_acc.clone(),
                            dues_pay,
                            "port_harbour_dues",
                            None,
                        )?;
                        if ruler_acc == AccountId::Polity(planet_polity.clone()) {
                            if let Some(pol) = world.polities.get_mut(&planet_polity) {
                                pol.current_month_tariff_acc += dues_pay;
                            }
                        }
                    }
                    world
                        .assets
                        .remove_stock(&mkt_owner, &mkt_loc, &item, None, fill_qty)?;
                    rem_cash = world.ledger.balance(&owner_acc);
                    rem_berth = (rem_berth - fill_qty).max(Milli::ZERO);
                    loaded_this_line = fill_qty;
                    receipt.paid_to_firms += firm_pay;
                    receipt.harbour_dues_paid += dues_pay;
                    receipt.total_spent += firm_pay + dues_pay;
                }
            }
        }

        if loaded_this_line > Milli::ZERO {
            if let Some(city) = world.assets.space_cities.get_mut(ship_id) {
                if into_industrial_hold {
                    *city
                        .industrial_hold
                        .entry(res_id.to_string())
                        .or_insert(Milli::ZERO) += loaded_this_line;
                    receipt.feedstock_loaded += loaded_this_line;
                } else {
                    match res_id {
                        "food" => {
                            city.supply_hold.food_days_milli += loaded_this_line;
                            receipt.food_loaded += loaded_this_line;
                        }
                        "consumer_goods" => {
                            city.supply_hold.consumer_goods_milli += loaded_this_line;
                            receipt.consumer_goods_loaded += loaded_this_line;
                        }
                        "energy" => {
                            city.supply_hold.propellant_milli += loaded_this_line;
                            receipt.propellant_loaded += loaded_this_line;
                        }
                        "alloys" => {
                            city.supply_hold.repair_spares_milli += loaded_this_line;
                            receipt.repair_spares_loaded += loaded_this_line;
                        }
                        "minerals" => {
                            city.supply_hold.industrial_feedstock_milli += loaded_this_line;
                            receipt.feedstock_loaded += loaded_this_line;
                        }
                        _ => {}
                    }
                }
            }
            receipt.total_tonnage_loaded += loaded_this_line;
        }
    }

    if receipt.total_tonnage_loaded > Milli::ZERO {
        *planet_daily_berth_used
            .entry(planet_id.to_string())
            .or_insert(Milli::ZERO) += receipt.total_tonnage_loaded;
        if let AccountId::Polity(ref pid) = owner_acc {
            if let Some(pol) = world.polities.get_mut(pid) {
                pol.last_monthly_expense += receipt.total_spent;
            }
        }
    }

    // Update ship fuel/supply readiness ratios from newly stocked supply_hold
    sync_ship_readiness_from_supply_hold(world, ship_id, &needs, cfg);

    if let Some(city) = world.assets.space_cities.get_mut(ship_id) {
        city.last_port_call = Some(receipt.clone());
    }
    Ok(receipt)
}

#[derive(Debug, Clone, Copy)]
struct ShipDayState {
    hp_milli: i64,
    supply_ratio_bp: u32,
    fuel_ratio_bp: u32,
    remaining_dv_milli: i64,
    dirty: bool,
}

impl ShipDayState {
    #[inline]
    fn from_ship(ship: &ShipInstance) -> Self {
        Self {
            hp_milli: ship.hp_milli,
            supply_ratio_bp: ship.supply_ratio_bp,
            fuel_ratio_bp: ship.fuel_ratio_bp,
            remaining_dv_milli: ship.remaining_dv_milli,
            dirty: false,
        }
    }

    #[inline]
    fn apply_to_ship(self, ship: &mut ShipInstance) {
        ship.hp_milli = self.hp_milli;
        ship.supply_ratio_bp = self.supply_ratio_bp;
        ship.fuel_ratio_bp = self.fuel_ratio_bp;
        ship.remaining_dv_milli = self.remaining_dv_milli;
    }
}

fn sync_ship_readiness_on_state(
    hold: &ShipSupplyHold,
    delta_v_milli: i64,
    needs: &DailySupplyNeeds,
    cfg: &SpaceCityDailyParams,
    sh_state: &mut ShipDayState,
) {
    let food_cov_bp = if needs.food_milli.raw() <= 0 {
        10_000
    } else {
        mul_div_floor(
            hold.food_days_milli.raw(),
            10_000,
            needs
                .food_milli
                .raw()
                .saturating_mul(cfg.readiness_food_days)
                .max(1),
        )
        .clamp(0, 10_000)
    };
    let prop_cov_bp = if needs.propellant_milli.raw() <= 0 {
        10_000
    } else {
        mul_div_floor(
            hold.propellant_milli.raw(),
            10_000,
            needs
                .propellant_milli
                .raw()
                .saturating_mul(cfg.readiness_prop_days)
                .max(1),
        )
        .clamp(0, 10_000)
    };
    let spares_cov_bp = if needs.repair_spares_milli.raw() <= 0 {
        10_000
    } else {
        mul_div_floor(
            hold.repair_spares_milli.raw(),
            10_000,
            needs
                .repair_spares_milli
                .raw()
                .saturating_mul(cfg.readiness_spares_days)
                .max(1),
        )
        .clamp(0, 10_000)
    };

    let weight_sum = (cfg.readiness_food_weight_pct
        + cfg.readiness_spares_weight_pct
        + cfg.readiness_prop_weight_pct)
        .max(1);
    let combined_sup_bp = ((food_cov_bp * cfg.readiness_food_weight_pct
        + spares_cov_bp * cfg.readiness_spares_weight_pct
        + prop_cov_bp * cfg.readiness_prop_weight_pct)
        / weight_sum)
        .clamp(cfg.readiness_floor_bp, 10_000) as u32;

    sh_state.supply_ratio_bp = combined_sup_bp;
    if prop_cov_bp >= cfg.fuel_sync_min_prop_cov_bp {
        sh_state.fuel_ratio_bp = sh_state.fuel_ratio_bp.max(prop_cov_bp as u32).min(10_000);
        sh_state.remaining_dv_milli =
            mul_div_floor(delta_v_milli, sh_state.fuel_ratio_bp as i64, 10_000);
    }
    sh_state.dirty = true;
}

fn sync_ship_readiness_from_supply_hold(
    world: &mut WorldV2,
    ship_id: &str,
    needs: &DailySupplyNeeds,
    cfg: &SpaceCityDailyParams,
) {
    let Some(hold) = world
        .assets
        .space_cities
        .get(ship_id)
        .map(|c| c.supply_hold.clone())
    else {
        return;
    };
    if let Some(ship) = world.assets.ships.get_mut(ship_id) {
        let mut sh_state = ShipDayState::from_ship(ship);
        sync_ship_readiness_on_state(&hold, ship.specs.delta_v_milli, needs, cfg, &mut sh_state);
        sh_state.apply_to_ship(ship);
    }
}

// ============================= Daily & Monthly Space-City Simulation Loop =============================

/// Determine whether `ship` is currently docked/transiting at an accessible starport in `Some(sys_id)`,
/// or cruising in deep space between star systems (`None`), without allocating a `String` or
/// re-looking up `space_cities` when the caller already holds `&ShipSpaceCityState`.
fn active_port_system_str_for_ship_with_city<'a>(
    world: &'a WorldV2,
    ship: &'a ShipInstance,
    city: Option<&'a ShipSpaceCityState>,
) -> Option<&'a str> {
    let sys_id = match &ship.location {
        LocationId::System(s) | LocationId::Depot(s) => s.as_str(),
        LocationId::InTransit { .. } | LocationId::TradeGate => return None,
    };

    // Check if ship belongs to a FleetV2 currently mid-hop between systems.
    if let Some(fid) = ship.fleet_id.as_deref() {
        let fleet_state = match &ship.owner {
            OwnerId::Polity(pid) => world
                .polities
                .get(pid)
                .and_then(|p| p.fleets.get(fid))
                .map(|f| (f.travel_days_left, f.route.is_empty())),
            _ => None,
        };
        if let Some((travel_days_left, route_empty)) = fleet_state {
            if travel_days_left > 0 && !route_empty {
                let last_seen = city.and_then(|c| c.last_seen_system_id.as_deref());
                // On the exact day a fleet arrives at / transits a new waypoint system, `last_seen != Some(sys_id)`.
                if last_seen == Some(sys_id) {
                    return None;
                }
            }
        }
    }
    // Check if Corp ship is currently assigned to an in-transit LogisticsConvoyV2.
    if let OwnerId::Corp(cid) = &ship.owner {
        let in_transit_convoy = world.corps.get(cid).is_some_and(|c| {
            c.convoys
                .iter()
                .any(|cv| cv.ship_id.as_deref() == Some(ship.id.as_str()) && cv.days_left > 0)
        });
        if in_transit_convoy {
            return None;
        }
    }
    Some(sys_id)
}

#[allow(dead_code)]
fn active_port_system_str_for_ship<'a>(world: &'a WorldV2, ship: &'a ShipInstance) -> Option<&'a str> {
    active_port_system_str_for_ship_with_city(world, ship, world.assets.space_cities.get(&ship.id))
}

#[allow(dead_code)]
fn active_port_system_for_ship(world: &WorldV2, ship: &ShipInstance) -> Option<SystemId> {
    active_port_system_str_for_ship(world, ship).map(str::to_string)
}

#[derive(Debug, Clone, Copy)]
struct SupplyConsumeScalars {
    food: Milli,
    cg: Milli,
    prop: Milli,
    spares: Milli,
    morale_bp: u32,
}

impl SupplyConsumeScalars {
    #[inline]
    fn from_city(city: &ShipSpaceCityState) -> Self {
        Self {
            food: city.supply_hold.food_days_milli,
            cg: city.supply_hold.consumer_goods_milli,
            prop: city.supply_hold.propellant_milli,
            spares: city.supply_hold.repair_spares_milli,
            morale_bp: city.morale_bp,
        }
    }
}

/// Pure scalar daily `supply_hold` consumption, morale update, readiness propagation, and
/// starvation alert emission shared identically across zero-clone fast paths and full paths.
#[allow(clippy::too_many_arguments)]
fn apply_supply_consumption_scalars(
    day: u64,
    ship_name: &str,
    delta_v_milli: i64,
    underway_deep_space: bool,
    needs: DailySupplyNeeds,
    cfg: &SpaceCityDailyParams,
    scalars: &mut SupplyConsumeScalars,
    sh_state: Option<&mut ShipDayState>,
    notes: &mut Vec<String>,
) {
    let take_ratio = |stock: &mut Milli, need: Milli| -> i64 {
        if need.raw() <= 0 {
            return 10_000;
        }
        let taken = (*stock).min(need);
        *stock = (*stock - taken).max(Milli::ZERO);
        mul_div_floor(taken.raw(), 10_000, need.raw()).clamp(0, 10_000)
    };
    let food_got_bp = take_ratio(&mut scalars.food, needs.food_milli);
    let cg_got_bp = take_ratio(&mut scalars.cg, needs.consumer_goods_milli);
    let prop_got_bp = take_ratio(&mut scalars.prop, needs.propellant_milli);
    let spares_got_bp = take_ratio(&mut scalars.spares, needs.repair_spares_milli);

    // Morale evolution from life-support rations & consumer goods
    if food_got_bp >= cfg.morale_good_food_bp && cg_got_bp >= cfg.morale_good_cg_bp {
        scalars.morale_bp = scalars
            .morale_bp
            .saturating_add(cfg.morale_daily_gain_bp)
            .min(10_000);
    } else if food_got_bp < cfg.morale_starve_food_bp {
        scalars.morale_bp = scalars
            .morale_bp
            .saturating_sub(cfg.morale_starve_loss_bp)
            .max(cfg.morale_starve_floor_bp);
    } else if cg_got_bp < cfg.morale_low_cg_bp {
        scalars.morale_bp = scalars
            .morale_bp
            .saturating_sub(cfg.morale_low_cg_loss_bp)
            .max(cfg.morale_low_cg_floor_bp);
    }

    // Propagate real supply shortage or abundance onto `ShipInstance.supply_ratio_bp` & `fuel_ratio_bp`
    let day_w_sum = (cfg.readiness_food_weight_pct
        + cfg.readiness_spares_weight_pct
        + cfg.readiness_cg_weight_pct)
        .max(1);
    let day_sup_bp = ((food_got_bp * cfg.readiness_food_weight_pct
        + spares_got_bp * cfg.readiness_spares_weight_pct
        + cg_got_bp * cfg.readiness_cg_weight_pct)
        / day_w_sum)
        .clamp(cfg.readiness_floor_bp, 10_000) as u32;
    let floor_u32 = cfg.readiness_floor_bp.clamp(0, 10_000) as u32;
    if let Some(ship) = sh_state {
        if food_got_bp < cfg.shortage_food_bp || spares_got_bp < cfg.shortage_spares_bp {
            ship.supply_ratio_bp = ship
                .supply_ratio_bp
                .saturating_sub(cfg.shortage_supply_decay_bp)
                .max(day_sup_bp)
                .max(floor_u32);
            ship.dirty = true;
        } else if day_sup_bp > ship.supply_ratio_bp {
            ship.supply_ratio_bp = ship
                .supply_ratio_bp
                .saturating_add(cfg.abundance_supply_recover_bp)
                .min(day_sup_bp);
            ship.dirty = true;
        }
        if prop_got_bp < cfg.underway_low_prop_bp && underway_deep_space {
            let drain = (((10_000 - prop_got_bp) * cfg.underway_fuel_drain_scale_bp) / 10_000)
                .max(cfg.underway_fuel_min_drain_bp) as u32;
            ship.fuel_ratio_bp = ship.fuel_ratio_bp.saturating_sub(drain);
            ship.remaining_dv_milli =
                mul_div_floor(delta_v_milli, ship.fuel_ratio_bp as i64, 10_000);
            ship.dirty = true;
        }
    }

    if needs.total_persons >= cfg.alert_min_persons
        && food_got_bp < cfg.morale_starve_food_bp
        && day % cfg.alert_interval_days == 0
    {
        notes.push(format!(
            "【舰城补给告警】巨舰「{}」({} 人) 补给专仓口粮不足，士气与战备下滑！",
            ship_name, needs.total_persons
        ));
    }
}

/// Core pure-state daily `supply_hold` consumption, optional `EmergencyCargoDraw`, morale update,
/// readiness propagation, and starvation alert emission shared identically by both serial and
/// per-polity parallel simulation paths.
#[allow(clippy::too_many_arguments)]
fn apply_ship_daily_supply_consumption_on_state(
    day: u64,
    ship_name: &str,
    delta_v_milli: i64,
    underway_deep_space: bool,
    needs: DailySupplyNeeds,
    cfg: &SpaceCityDailyParams,
    city: &mut ShipSpaceCityState,
    sh_state: Option<&mut ShipDayState>,
    notes: &mut Vec<String>,
) {
    if needs.total_persons <= 0 {
        return;
    }

    // Optional explicit EmergencyCargoDraw ONLY if user set `ResupplyPolicy::EmergencyCargoDraw`
    // and food remaining in `supply_hold` < `emergency_draw_trigger_days`!
    if city.resupply_policy == ResupplyPolicy::EmergencyCargoDraw
        && city.supply_hold.food_days_milli.raw()
            < needs
                .food_milli
                .raw()
                .saturating_mul(cfg.emergency_draw_trigger_days)
    {
        let want = Milli(
            needs
                .food_milli
                .raw()
                .saturating_mul(cfg.emergency_draw_target_days),
        );
        if let Some(cargo_food) = city.trade_cargo_hold.commodities.get_mut("food") {
            let take = (*cargo_food).min(want);
            if take > Milli::ZERO {
                *cargo_food -= take;
                city.supply_hold.food_days_milli += take;
            }
        }
        city.trade_cargo_hold.commodities.retain(|_, q| q.raw() > 0);
    }

    let mut scalars = SupplyConsumeScalars::from_city(city);
    apply_supply_consumption_scalars(
        day,
        ship_name,
        delta_v_milli,
        underway_deep_space,
        needs,
        cfg,
        &mut scalars,
        sh_state,
        notes,
    );
    city.supply_hold.food_days_milli = scalars.food;
    city.supply_hold.consumer_goods_milli = scalars.cg;
    city.supply_hold.propellant_milli = scalars.prop;
    city.supply_hold.repair_spares_milli = scalars.spares;
    city.morale_bp = scalars.morale_bp;
}

/// Apply daily `supply_hold` consumption, optional `EmergencyCargoDraw`, morale update,
/// readiness propagation, and starvation alerts for one ship (Section C of `step_space_city_day`).
fn apply_ship_daily_supply_consumption(
    world: &mut WorldV2,
    sid: &str,
    underway_deep_space: bool,
    needs: DailySupplyNeeds,
    cfg: &SpaceCityDailyParams,
    notes: &mut Vec<String>,
) {
    if needs.total_persons <= 0 {
        return;
    }
    let (ship_name, delta_v_milli, mut sh_state_opt) = match world.assets.ships.get(sid) {
        Some(sh) => (
            sh.name.clone(),
            sh.specs.delta_v_milli,
            Some(ShipDayState::from_ship(sh)),
        ),
        None => (sid.to_string(), 0, None),
    };
    let day = world.clock.day;
    let Some(city) = world.assets.space_cities.get_mut(sid) else {
        return;
    };
    apply_ship_daily_supply_consumption_on_state(
        day,
        &ship_name,
        delta_v_milli,
        underway_deep_space,
        needs,
        cfg,
        city,
        sh_state_opt.as_mut(),
        notes,
    );
    if let (Some(st), Some(ship)) = (sh_state_opt, world.assets.ships.get_mut(sid)) {
        if st.dirty {
            st.apply_to_ship(ship);
        }
    }
}

enum ShipDayClass {
    SkipUnmanned,
    FastDockedWellStocked {
        ship_id: ShipId,
        needs: DailySupplyNeeds,
    },
    UnderwayDeepSpace {
        ship_id: ShipId,
        has_arms_or_refi: bool,
        has_workshop: bool,
        needs: DailySupplyNeeds,
    },
    DockedPortCheck {
        ship_id: ShipId,
        port_sys: SystemId,
        owner_acc: Option<AccountId>,
        ship_polity: Option<PolityId>,
        has_promenade: bool,
        has_arms_or_refi: bool,
        has_workshop: bool,
        needs: DailySupplyNeeds,
    },
}

#[derive(Clone)]
struct PortPlanetCandidate {
    planet_id: PlanetId,
    planet_name: String,
    owner_polity: PolityId,
    in_revolt: bool,
    cap_raw: i64,
    food_floor: Milli,
    cg_floor: Milli,
}

struct PortSystemPrecheck {
    sys_id: SystemId,
    berth_caps: Vec<(PlanetId, i64)>,
    exhausted_planets: Vec<PlanetId>,
    open_candidates: Vec<PortPlanetCandidate>,
}

#[inline]
#[allow(clippy::too_many_arguments)]
fn is_fast_docked_well_stocked_with_cohorts(
    sh: &ShipInstance,
    ct: &ShipSpaceCityState,
    firms_empty: bool,
    cohorts_opt: Option<&[ship_cohorts::ShipOriginCohort]>,
    port_sys_is_some: bool,
    cfg: &SpaceCityDailyParams,
) -> bool {
    if !(firms_empty
        && matches!(&sh.owner, OwnerId::Market(_) | OwnerId::Polity(_))
        && matches!(sh.location, LocationId::System(_) | LocationId::Depot(_))
        && sh.hp_milli >= sh.specs.max_hp_milli
        && sh.fuel_ratio_bp >= cfg.fast_docked_min_fuel_bp
        && port_sys_is_some)
    {
        return false;
    }
    let persons: i64 = if let Some(cohorts) = cohorts_opt.filter(|v| !v.is_empty()) {
        cohorts
            .iter()
            .filter(|c| c.persons > 0)
            .map(|c| c.persons)
            .sum()
    } else {
        sh.crew_assigned as i64
    };
    let approx_daily_food =
        ((persons * cfg.daily_ship_food_per_1k_persons_milli) / 1_000).max(1)
            + cfg.fast_docked_food_pad_milli;
    let approx_daily_prop =
        (sh.specs.supply_per_day_milli / 2).max(cfg.fast_docked_min_prop_milli);
    let stock_days = cfg.fast_docked_well_stocked_days;
    ct.supply_hold.food_days_milli.raw() >= approx_daily_food.saturating_mul(stock_days)
        && ct.supply_hold.propellant_milli.raw() >= approx_daily_prop.saturating_mul(stock_days)
}

fn classify_ship_for_day(
    world: &WorldV2,
    sid: &str,
    cfg: &SpaceCityDailyParams,
) -> ShipDayClass {
    let (Some(sh), Some(ct)) = (
        world.assets.ships.get(sid),
        world.assets.space_cities.get(sid),
    ) else {
        return ShipDayClass::SkipUnmanned;
    };
    if crate::v2::wild_factions::is_non_civilized_owner(&sh.owner) {
        return ShipDayClass::SkipUnmanned;
    }

    let firms_empty = ct.firms.is_empty();
    let cohorts_opt = if firms_empty {
        world.assets.ship_cohorts.get(sid).map(Vec::as_slice)
    } else {
        None
    };
    let has_cohorts = cohorts_opt.is_some_and(|v| !v.is_empty());
    if firms_empty && sh.crew_assigned == 0 && !has_cohorts {
        return ShipDayClass::SkipUnmanned;
    }

    let port_sys_str = active_port_system_str_for_ship_with_city(world, sh, Some(ct));

    if is_fast_docked_well_stocked_with_cohorts(
        sh,
        ct,
        firms_empty,
        cohorts_opt,
        port_sys_str.is_some(),
        cfg,
    ) {
        let needs = compute_ship_daily_supply_needs_with_params(world, sid, false, cfg);
        return ShipDayClass::FastDockedWellStocked {
            ship_id: sid.to_string(),
            needs,
        };
    }

    let has_arms_or_refi = ct.onboard_factory_mode != OnboardFactoryMode::Standby
        && (ct
            .firms
            .get(&ShipboardFirmKind::ShipboardArmsFactory)
            .is_some_and(|f| f.fitted_cells > 0)
            || ct
                .firms
                .get(&ShipboardFirmKind::HeavyOreSolarRefinery)
                .is_some_and(|f| f.fitted_cells > 0));
    let has_workshop = sh.hp_milli > 0
        && sh.specs.hull_class == crate::v2::types::HullClass::Battleship
        && ct.workshop_enabled
        && ct.onboard_factory_mode != OnboardFactoryMode::Standby
        && {
            let (_, intact_cells, daily_fab) =
                inspect_ship_component_workshop_capacity_with_params(world, sid, cfg);
            intact_cells > 0 && daily_fab > 0
        };

    let underway_deep_space = port_sys_str.is_none();
    let needs =
        compute_ship_daily_supply_needs_with_params(world, sid, underway_deep_space, cfg);

    match port_sys_str {
        None => ShipDayClass::UnderwayDeepSpace {
            ship_id: sid.to_string(),
            has_arms_or_refi,
            has_workshop,
            needs,
        },
        Some(sys_str) => {
            let has_promenade = ct
                .firms
                .get(&ShipboardFirmKind::StarCommercialPromenade)
                .is_some_and(|f| f.fitted_cells > 0);
            let owner_acc = ship_owner_account(world, sh);
            let ship_polity = ship_affiliated_polity(world, sh);
            ShipDayClass::DockedPortCheck {
                ship_id: sid.to_string(),
                port_sys: sys_str.to_string(),
                owner_acc,
                ship_polity,
                has_promenade,
                has_arms_or_refi,
                has_workshop,
                needs,
            }
        }
    }
}

fn precheck_port_system(
    world: &WorldV2,
    sys_id: &str,
    cfg: &SpaceCityDailyParams,
) -> PortSystemPrecheck {
    let Some(sys) = world.galaxy.systems.get(sys_id) else {
        return PortSystemPrecheck {
            sys_id: sys_id.to_string(),
            berth_caps: Vec::new(),
            exhausted_planets: Vec::new(),
            open_candidates: Vec::new(),
        };
    };
    let sys_open_base = sys.blockaded_days == 0
        && !world.battles.iter().any(|b| b.system_id == sys_id);
    let mut seen_planets: BTreeSet<&str> = BTreeSet::new();
    let mut berth_caps = Vec::new();
    let mut exhausted_planets = Vec::new();
    let mut scored_candidates: Vec<(i64, PortPlanetCandidate)> = Vec::new();

    for pid in &sys.planet_ids {
        if !seen_planets.insert(pid.as_str()) {
            continue;
        }
        let Some(pl) = world.galaxy.planets.get(pid) else {
            continue;
        };
        if pl.stage != ColonizationStage::Operational {
            continue;
        }
        let cap_raw = compute_planet_starport_daily_throughput_cap_with_params(cfg, pl).raw();
        berth_caps.push((pid.clone(), cap_raw));
        let persons = planet_resident_persons(world, pid);
        let food_fl =
            compute_planet_30d_subsistence_floor_with_params(cfg, persons, "food").raw();
        let cg_fl =
            compute_planet_30d_subsistence_floor_with_params(cfg, persons, "consumer_goods").raw();
        let mut any_surplus = false;
        for (sec, res, fl) in [
            (FirmSector::AgriFood, "food", food_fl),
            (FirmSector::EnergyGrid, "energy", 0),
            (FirmSector::LightConsumer, "consumer_goods", cg_fl),
            (FirmSector::HeavyAlloy, "alloys", 0),
            (FirmSector::Mining, "minerals", 0),
            (FirmSector::HiTech, "superconductors", 0),
            (FirmSector::HiTech, "composites", 0),
            (FirmSector::RareGas, "rare_gas", 0),
        ] {
            if let Some(firm) = pl.dev.firms.get(&sec) {
                let inv = firm.output_inventory.get(res).map_or(0, |m| m.raw());
                if inv > fl {
                    any_surplus = true;
                    break;
                }
            } else if let Some(ref pol) = pl.owner_polity {
                let st = world
                    .assets
                    .stock(
                        &OwnerId::Market(pol.clone()),
                        &LocationId::System(pl.system_id.clone()),
                        &ItemKey::resource(res),
                        None,
                    )
                    .raw();
                if st > fl {
                    any_surplus = true;
                    break;
                }
            }
        }
        if !any_surplus || cap_raw <= 0 {
            exhausted_planets.push(pid.clone());
        }

        if sys_open_base && pl.habitable {
            if let Some(ref planet_polity) = pl.owner_polity {
                let foreign_occupied = sys
                    .occupied_by
                    .as_deref()
                    .is_some_and(|occ| occ != planet_polity.as_str());
                if !foreign_occupied {
                    let in_revolt = world
                        .governance
                        .planets
                        .get(pid)
                        .is_some_and(|g| matches!(g.governance, PlanetGovernance::Revolt { .. }));
                    scored_candidates.push((
                        cap_raw,
                        PortPlanetCandidate {
                            planet_id: pid.clone(),
                            planet_name: pl.name.clone(),
                            owner_polity: planet_polity.clone(),
                            in_revolt,
                            cap_raw,
                            food_floor: Milli(food_fl),
                            cg_floor: Milli(cg_fl),
                        },
                    ));
                }
            }
        }
    }

    // Order candidates by largest starport berth cap DESC, tie-breaking by smallest PlanetId ASC
    scored_candidates.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| a.1.planet_id.cmp(&b.1.planet_id))
    });
    let open_candidates = scored_candidates.into_iter().map(|(_, c)| c).collect();

    PortSystemPrecheck {
        sys_id: sys_id.to_string(),
        berth_caps,
        exhausted_planets,
        open_candidates,
    }
}

#[derive(Debug, Clone)]
struct FirmOverlay {
    firm_id: String,
    inv_overrides: BTreeMap<&'static str, Milli>,
    sales_add: Milli,
    revenue_add: Milli,
    cogs_add: Milli,
}

enum SpaceCityPatch {
    FastSupplyAndMorale {
        food: Milli,
        cg: Milli,
        prop: Milli,
        spares: Milli,
        morale_bp: u32,
    },
    SupplyConsume {
        last_seen_system_id: Option<SystemId>,
        food: Milli,
        cg: Milli,
        prop: Milli,
        spares: Milli,
        morale_bp: u32,
    },
    Full(Box<ShipSpaceCityState>),
}

type ComponentSpaceCityTransfer = (ShipId, u32, AccountId, AccountId, Milli, &'static str);

struct ComponentSpaceCityDelta {
    component_key: ShipId,
    bal_overlay: BTreeMap<AccountId, Milli>,
    transfers: Vec<ComponentSpaceCityTransfer>,
    firm_overlays: BTreeMap<(PlanetId, FirmSector), FirmOverlay>,
    pending_sales: BTreeMap<(PolityId, String), (Milli, Milli, Milli)>,
    monthly_demand_add: BTreeMap<(PolityId, &'static str), Milli>,
    polity_tariff_add: BTreeMap<PolityId, Milli>,
    polity_expense_add: BTreeMap<PolityId, Milli>,
    polity_tax_rev_add: BTreeMap<PolityId, Milli>,
    corp_income_add: BTreeMap<String, Milli>,
    stock_removals: Vec<(OwnerId, LocationId, &'static str, Milli)>,
    space_city_patches: Vec<(usize, SpaceCityPatch)>,
    ship_updates: Vec<(usize, ShipDayState)>,
    notes: Vec<(ShipId, u32, String)>,
}

/// Thread-safe read-only connected-component Space-City daily simulator (`1T == 6T` bit-exact).
/// Runs Phases 1–3 for all ships in one Union-Find connected component (a single polity, a
/// multi-polity TradePact coalition, or a standalone Nomad/Voyager cluster) against `&WorldV2`
/// + local overlays, producing a deterministic `ComponentSpaceCityDelta` committed in sorted
/// `(component_key, PolityId, ShipId, seq)` order.
struct ComponentSpaceCitySim<'a> {
    world: &'a WorldV2,
    cfg: &'a SpaceCityDailyParams,
    mkt_cfg: &'a MarketBakedConfig,
    component_key: ShipId,
    balances: BTreeMap<AccountId, Milli>,
    stock_remaining: BTreeMap<(OwnerId, LocationId, &'static str), Milli>,
    planet_daily_berth_used: BTreeMap<PlanetId, Milli>,
    planet_berth_caps: BTreeMap<PlanetId, i64>,
    planet_exhausted_today: BTreeSet<PlanetId>,
    sys_port_candidates: BTreeMap<SystemId, Vec<PortPlanetCandidate>>,
    transfers: Vec<ComponentSpaceCityTransfer>,
    firm_overlays: BTreeMap<(PlanetId, FirmSector), FirmOverlay>,
    pending_sales: BTreeMap<(PolityId, String), (Milli, Milli, Milli)>,
    monthly_demand_add: BTreeMap<(PolityId, &'static str), Milli>,
    polity_tariff_add: BTreeMap<PolityId, Milli>,
    polity_expense_add: BTreeMap<PolityId, Milli>,
    polity_tax_rev_add: BTreeMap<PolityId, Milli>,
    corp_income_add: BTreeMap<String, Milli>,
    stock_removals: Vec<(OwnerId, LocationId, &'static str, Milli)>,
    space_city_patches: Vec<(usize, SpaceCityPatch)>,
    ship_updates: Vec<(usize, ShipDayState)>,
    notes: Vec<(ShipId, u32, String)>,
}

impl<'a> ComponentSpaceCitySim<'a> {
    fn new(
        world: &'a WorldV2,
        cfg: &'a SpaceCityDailyParams,
        mkt_cfg: &'a MarketBakedConfig,
        component_key: ShipId,
    ) -> Self {
        Self {
            world,
            cfg,
            mkt_cfg,
            component_key,
            balances: BTreeMap::new(),
            stock_remaining: BTreeMap::new(),
            planet_daily_berth_used: BTreeMap::new(),
            planet_berth_caps: BTreeMap::new(),
            planet_exhausted_today: BTreeSet::new(),
            sys_port_candidates: BTreeMap::new(),
            transfers: Vec::new(),
            firm_overlays: BTreeMap::new(),
            pending_sales: BTreeMap::new(),
            monthly_demand_add: BTreeMap::new(),
            polity_tariff_add: BTreeMap::new(),
            polity_expense_add: BTreeMap::new(),
            polity_tax_rev_add: BTreeMap::new(),
            corp_income_add: BTreeMap::new(),
            stock_removals: Vec::new(),
            space_city_patches: Vec::new(),
            ship_updates: Vec::new(),
            notes: Vec::new(),
        }
    }

    #[inline]
    fn balance(&self, acc: &AccountId) -> Milli {
        self.balances
            .get(acc)
            .copied()
            .unwrap_or_else(|| self.world.ledger.balance(acc))
    }

    fn sim_transfer(
        &mut self,
        ship_id: &str,
        seq: &mut u32,
        from: AccountId,
        to: AccountId,
        amount: Milli,
        reason: &'static str,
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
        if matches!(from, AccountId::External) || matches!(to, AccountId::External) {
            return Err(CoreError::InvalidAction(
                "涉及 External 对冲户的交易必须声明白名单 ExternalTxKind".into(),
            ));
        }
        let from_cur = self.balance(&from);
        if from_cur.raw() < amount.raw() {
            return Err(CoreError::InvalidAction(format!(
                "账户余额不足: {:?} 仅有 {}，需 {}",
                from,
                fmt_milli(from_cur),
                fmt_milli(amount)
            )));
        }
        let from_next = (from_cur.raw() as i128)
            .checked_sub(amount.raw() as i128)
            .and_then(|v| i64::try_from(v).ok())
            .ok_or_else(|| CoreError::InvalidAction("账本扣款溢出".into()))?;
        let to_cur = self.balance(&to);
        let to_next = (to_cur.raw() as i128)
            .checked_add(amount.raw() as i128)
            .and_then(|v| i64::try_from(v).ok())
            .ok_or_else(|| CoreError::InvalidAction("账本入账溢出".into()))?;

        self.balances.insert(from.clone(), Milli(from_next));
        self.balances.insert(to.clone(), Milli(to_next));

        let s = *seq;
        *seq = seq.saturating_add(1);
        self.transfers
            .push((ship_id.to_string(), s, from, to, amount, reason));
        Ok(())
    }

    fn stock_avail(&self, owner: &OwnerId, loc: &LocationId, res_id: &'static str) -> Milli {
        let key = (owner.clone(), loc.clone(), res_id);
        if let Some(&rem) = self.stock_remaining.get(&key) {
            return rem;
        }
        self.world
            .assets
            .stock(owner, loc, &ItemKey::resource(res_id), None)
    }

    fn take_stock(
        &mut self,
        owner: &OwnerId,
        loc: &LocationId,
        res_id: &'static str,
        qty: Milli,
    ) -> Result<(), CoreError> {
        if qty.raw() < 0 {
            return Err(CoreError::InvalidAction("库存扣减量不能为负".into()));
        }
        if qty.raw() == 0 {
            return Ok(());
        }
        let key = (owner.clone(), loc.clone(), res_id);
        let cur = self.stock_remaining.get(&key).copied().unwrap_or_else(|| {
            self.world
                .assets
                .stock(owner, loc, &ItemKey::resource(res_id), None)
        });
        if cur.raw() < qty.raw() {
            return Err(CoreError::InvalidAction(format!(
                "库存不足: {} 在 {:?} 仅有 {}，需 {}",
                res_id,
                loc,
                fmt_milli(cur),
                fmt_milli(qty)
            )));
        }
        self.stock_remaining.insert(key, cur - qty);
        self.stock_removals
            .push((owner.clone(), loc.clone(), res_id, qty));
        Ok(())
    }

    fn firm_avail_inv(&self, planet_id: &str, sector: FirmSector, res_id: &'static str) -> Milli {
        if let Some(ov) = self.firm_overlays.get(&(planet_id.to_string(), sector)) {
            if let Some(&v) = ov.inv_overrides.get(res_id) {
                return v;
            }
        }
        self.world
            .galaxy
            .planets
            .get(planet_id)
            .and_then(|p| p.dev.firms.get(&sector))
            .and_then(|f| f.output_inventory.get(res_id).copied())
            .unwrap_or(Milli::ZERO)
    }

    #[allow(clippy::too_many_arguments)]
    fn execute_port_call(
        &mut self,
        ship_id: &str,
        ship: &ShipInstance,
        sh_state: &mut ShipDayState,
        city: &mut ShipSpaceCityState,
        tx_seq: &mut u32,
        planet_id: &str,
        pre: &PrecheckedPortPlanet<'_>,
        needs: DailySupplyNeeds,
    ) -> Result<PortCallReceipt, CoreError> {
        let world = self.world;
        let cfg = self.cfg;
        let mkt_cfg = self.mkt_cfg;

        let Some(owner_acc) = pre.owner_acc else {
            return Err(CoreError::InvalidAction("舰船无有效结算账户".into()));
        };
        let planet_polity = pre.owner_polity;

        let pl = world
            .galaxy
            .planets
            .get(planet_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到星球: {planet_id}")))?;
        let missing_hp = (ship.specs.max_hp_milli - sh_state.hp_milli).max(0);
        let starport_cap = pre.starport_cap;
        let port_dues_bp = compute_planet_port_dues_bp_with_params(world, cfg, pl, pre.ship_polity);
        let policy = city.resupply_policy;
        let factory_mode = city.onboard_factory_mode;
        let food_floor = pre.food_floor;
        let cg_floor = pre.cg_floor;

        let already_used = self
            .planet_daily_berth_used
            .get(planet_id)
            .copied()
            .unwrap_or(Milli::ZERO);
        let mut rem_berth = (starport_cap - already_used).max(Milli::ZERO);
        let ruler_acc = local_ruler_account(world, planet_polity, planet_id);

        let mut receipt = PortCallReceipt {
            planet_id: planet_id.to_string(),
            planet_name: pre.planet_name.to_string(),
            day: world.clock.day,
            starport_daily_cap: starport_cap,
            planet_food_subsistence_floor: food_floor,
            planet_cg_subsistence_floor: cg_floor,
            port_dues_bp,
            ..Default::default()
        };

        let target_days = policy.target_days_with_params(cfg);
        if target_days <= 0 {
            city.last_port_call = Some(receipt.clone());
            return Ok(receipt);
        }

        let dmg_spares_need = Milli(
            (missing_hp / cfg.damaged_hp_spares_divisor).clamp(0, cfg.damaged_hp_spares_cap_milli),
        );

        let want_food = (Milli(needs.food_milli.raw().saturating_mul(target_days))
            - city.supply_hold.food_days_milli)
            .max(Milli::ZERO);
        let want_cg = (Milli(needs.consumer_goods_milli.raw().saturating_mul(target_days))
            - city.supply_hold.consumer_goods_milli)
            .max(Milli::ZERO);
        let want_prop = (Milli(needs.propellant_milli.raw().saturating_mul(target_days))
            - city.supply_hold.propellant_milli)
            .max(Milli::ZERO);
        let want_spares = (Milli(needs.repair_spares_milli.raw().saturating_mul(target_days))
            + dmg_spares_need
            - city.supply_hold.repair_spares_milli)
            .max(Milli::ZERO);
        let want_feedstock = if factory_mode != OnboardFactoryMode::Standby
            && needs.feedstock_cap_milli > Milli::ZERO
        {
            let mult = if policy == ResupplyPolicy::ExpeditionMax {
                cfg.expedition_feedstock_mult
            } else {
                1
            };
            (Milli(needs.feedstock_cap_milli.raw().saturating_mul(mult))
                - city.supply_hold.industrial_feedstock_milli)
                .max(Milli::ZERO)
        } else {
            Milli::ZERO
        };

        let (want_ws_alloys, want_ws_sc, want_ws_comp, want_ws_gas) = {
            let ws_cells = city
                .firms
                .get(&ShipboardFirmKind::ShipboardComponentWorkshop)
                .map(|f| f.fitted_cells)
                .unwrap_or(0);
            let mult = if policy == ResupplyPolicy::ExpeditionMax {
                cfg.expedition_feedstock_mult
            } else {
                1
            };
            let ind_cap_per_res = if ws_cells > 0 {
                Milli((ws_cells as i64) * cfg.workshop_ind_hold_per_cell_milli * mult)
            } else {
                Milli::ZERO
            };
            if ws_cells == 0
                || !city.workshop_enabled
                || factory_mode == OnboardFactoryMode::Standby
                || ind_cap_per_res <= Milli::ZERO
            {
                (Milli::ZERO, Milli::ZERO, Milli::ZERO, Milli::ZERO)
            } else {
                let want_ind_res = |res: &str| -> Milli {
                    let have = city
                        .industrial_hold
                        .get(res)
                        .copied()
                        .unwrap_or(Milli::ZERO);
                    (ind_cap_per_res - have).max(Milli::ZERO)
                };
                (
                    want_ind_res("alloys"),
                    want_ind_res("superconductors"),
                    want_ind_res("composites"),
                    want_ind_res("rare_gas"),
                )
            }
        };

        let total_wanted = want_food
            + want_cg
            + want_prop
            + want_spares
            + want_feedstock
            + want_ws_alloys
            + want_ws_sc
            + want_ws_comp
            + want_ws_gas;
        if total_wanted <= Milli::ZERO {
            city.last_port_call = Some(receipt.clone());
            return Ok(receipt);
        }

        if rem_berth <= Milli::ZERO {
            receipt.starport_bottlenecked = true;
            city.last_port_call = Some(receipt.clone());
            return Ok(receipt);
        }

        let mut rem_cash = self.balance(owner_acc);
        if rem_cash <= Milli::ZERO {
            receipt.cash_constrained = true;
            city.last_port_call = Some(receipt.clone());
            return Ok(receipt);
        }

        let shopping_list: [(&'static str, FirmSector, Milli, Milli, bool); 9] = [
            ("food", FirmSector::AgriFood, want_food, food_floor, false),
            ("energy", FirmSector::EnergyGrid, want_prop, Milli::ZERO, false),
            (
                "consumer_goods",
                FirmSector::LightConsumer,
                want_cg,
                cg_floor,
                false,
            ),
            ("alloys", FirmSector::HeavyAlloy, want_spares, Milli::ZERO, false),
            ("minerals", FirmSector::Mining, want_feedstock, Milli::ZERO, false),
            ("alloys", FirmSector::HeavyAlloy, want_ws_alloys, Milli::ZERO, true),
            (
                "superconductors",
                FirmSector::HiTech,
                want_ws_sc,
                Milli::ZERO,
                true,
            ),
            ("composites", FirmSector::HiTech, want_ws_comp, Milli::ZERO, true),
            ("rare_gas", FirmSector::RareGas, want_ws_gas, Milli::ZERO, true),
        ];

        for (res_id, sector, wanted, sub_floor, into_industrial_hold) in shopping_list {
            if wanted <= Milli::ZERO {
                continue;
            }
            if rem_berth <= Milli::ZERO {
                receipt.starport_bottlenecked = true;
                break;
            }
            let ind_cash_floor = match owner_acc {
                AccountId::NobleHouse(_) => Milli::from_int(cfg.noble_ind_hold_cash_floor_cr),
                _ => Milli::from_int(cfg.default_ind_hold_cash_floor_cr),
            };
            let line_spendable_cash = if into_industrial_hold {
                (rem_cash - ind_cash_floor).max(Milli::ZERO)
            } else {
                rem_cash
            };
            if line_spendable_cash <= Milli::ZERO {
                if !into_industrial_hold {
                    receipt.cash_constrained = true;
                    break;
                }
                continue;
            }

            let charge_dues = *owner_acc != ruler_acc && port_dues_bp > 0;
            let mut loaded_this_line = Milli::ZERO;

            if let Some(firm) = pl.dev.firms.get(&sector) {
                let firm_id = firm.id.clone();
                let avail_inv = self.firm_avail_inv(planet_id, sector, res_id);
                let ask_price = firm_ask_price_with_cfg(world, mkt_cfg, firm, res_id, planet_polity);
                let unit_cost = firm
                    .inventory_unit_cost
                    .get(res_id)
                    .copied()
                    .unwrap_or_else(|| ask_price.mul_bp_floor(cfg.fallback_firm_unit_cost_bp));

                let purchasable_surplus = Milli((avail_inv.raw() - sub_floor.raw()).max(0));
                if purchasable_surplus < wanted && sub_floor > Milli::ZERO {
                    receipt.subsistence_floor_hit = true;
                }

                if purchasable_surplus > Milli::ZERO && ask_price > Milli::ZERO {
                    let unit_dues = if charge_dues {
                        ask_price.mul_bp_floor(port_dues_bp as i64)
                    } else {
                        Milli::ZERO
                    };
                    let landed_unit_price = ask_price + unit_dues;
                    let max_by_berth = wanted.min(purchasable_surplus).min(rem_berth);
                    if wanted.min(purchasable_surplus) > rem_berth {
                        receipt.starport_bottlenecked = true;
                    }
                    let afford_qty = milli_div_floor(line_spendable_cash, landed_unit_price);
                    if afford_qty < max_by_berth && !into_industrial_hold {
                        receipt.cash_constrained = true;
                    }
                    let fill_qty = max_by_berth.min(afford_qty);

                    if fill_qty > Milli::ZERO {
                        let firm_pay =
                            milli_mul_ceil(fill_qty, ask_price).min(line_spendable_cash);
                        let dues_pay = if charge_dues {
                            milli_mul_floor(fill_qty, unit_dues).min(line_spendable_cash - firm_pay)
                        } else {
                            Milli::ZERO
                        };
                        let seller_acc = AccountId::DomesticFirm(firm_id.clone());

                        if firm_pay > Milli::ZERO && *owner_acc != seller_acc {
                            self.sim_transfer(
                                ship_id,
                                tx_seq,
                                owner_acc.clone(),
                                seller_acc,
                                firm_pay,
                                "port_call_supply",
                            )?;
                        }
                        if dues_pay > Milli::ZERO && *owner_acc != ruler_acc {
                            self.sim_transfer(
                                ship_id,
                                tx_seq,
                                owner_acc.clone(),
                                ruler_acc.clone(),
                                dues_pay,
                                "port_harbour_dues",
                            )?;
                            if matches!(&ruler_acc, AccountId::Polity(rp) if rp.as_str() == planet_polity)
                                && world.polities.contains_key(planet_polity)
                            {
                                *self
                                    .polity_tariff_add
                                    .entry(planet_polity.to_string())
                                    .or_insert(Milli::ZERO) += dues_pay;
                            }
                        }

                        let cogs = milli_mul_floor(fill_qty, unit_cost);
                        let next_inv = Milli((avail_inv.raw() - fill_qty.raw()).max(0));
                        let ov = self
                            .firm_overlays
                            .entry((planet_id.to_string(), sector))
                            .or_insert_with(|| FirmOverlay {
                                firm_id: firm_id.clone(),
                                inv_overrides: BTreeMap::new(),
                                sales_add: Milli::ZERO,
                                revenue_add: Milli::ZERO,
                                cogs_add: Milli::ZERO,
                            });
                        ov.inv_overrides.insert(res_id, next_inv);
                        ov.sales_add += fill_qty;
                        ov.revenue_add += firm_pay;
                        ov.cogs_add += cogs;

                        let sale = self
                            .pending_sales
                            .entry((planet_polity.to_string(), firm_id))
                            .or_default();
                        sale.0 += fill_qty;
                        sale.1 += firm_pay;
                        sale.2 += cogs;

                        if world.markets.domestic.contains_key(planet_polity) {
                            let demand_signal = if pre.ship_polity == Some(planet_polity) {
                                fill_qty
                            } else {
                                fill_qty.mul_bp_floor(cfg.foreign_demand_signal_bp)
                            };
                            if demand_signal > Milli::ZERO {
                                *self
                                    .monthly_demand_add
                                    .entry((planet_polity.to_string(), res_id))
                                    .or_insert(Milli::ZERO) += demand_signal;
                            }
                        }

                        rem_cash = self.balance(owner_acc);
                        rem_berth = (rem_berth - fill_qty).max(Milli::ZERO);
                        loaded_this_line = fill_qty;
                        receipt.paid_to_firms += firm_pay;
                        receipt.harbour_dues_paid += dues_pay;
                        receipt.total_spent += firm_pay + dues_pay;
                    }
                }
            } else {
                let mkt_owner = OwnerId::Market(planet_polity.to_string());
                let mkt_loc = LocationId::System(pre.planet_system_id.to_string());
                let stock = self.stock_avail(&mkt_owner, &mkt_loc, res_id);
                let purchasable_surplus = Milli((stock.raw() - sub_floor.raw()).max(0));
                if purchasable_surplus < wanted && sub_floor > Milli::ZERO {
                    receipt.subsistence_floor_hit = true;
                }
                let ask_price = vic3_economy::domestic_price(world, planet_polity, res_id);
                if purchasable_surplus > Milli::ZERO && ask_price > Milli::ZERO {
                    let unit_dues = if charge_dues {
                        ask_price.mul_bp_floor(port_dues_bp as i64)
                    } else {
                        Milli::ZERO
                    };
                    let landed_unit_price = ask_price + unit_dues;
                    let max_by_berth = wanted.min(purchasable_surplus).min(rem_berth);
                    if wanted.min(purchasable_surplus) > rem_berth {
                        receipt.starport_bottlenecked = true;
                    }
                    let afford_qty = milli_div_floor(line_spendable_cash, landed_unit_price);
                    if afford_qty < max_by_berth && !into_industrial_hold {
                        receipt.cash_constrained = true;
                    }
                    let fill_qty = max_by_berth.min(afford_qty);
                    if fill_qty > Milli::ZERO {
                        let firm_pay =
                            milli_mul_ceil(fill_qty, ask_price).min(line_spendable_cash);
                        let dues_pay = if charge_dues {
                            milli_mul_floor(fill_qty, unit_dues).min(line_spendable_cash - firm_pay)
                        } else {
                            Milli::ZERO
                        };
                        let pool_acc = AccountId::DomesticCorpPool(planet_polity.to_string());
                        let fallback_seller = if world.ledger.balances.contains_key(&pool_acc) {
                            pool_acc
                        } else {
                            AccountId::Households(planet_polity.to_string())
                        };
                        if firm_pay > Milli::ZERO && *owner_acc != fallback_seller {
                            self.sim_transfer(
                                ship_id,
                                tx_seq,
                                owner_acc.clone(),
                                fallback_seller,
                                firm_pay,
                                "port_call_fallback",
                            )?;
                        }
                        if dues_pay > Milli::ZERO && *owner_acc != ruler_acc {
                            self.sim_transfer(
                                ship_id,
                                tx_seq,
                                owner_acc.clone(),
                                ruler_acc.clone(),
                                dues_pay,
                                "port_harbour_dues",
                            )?;
                            if matches!(&ruler_acc, AccountId::Polity(rp) if rp.as_str() == planet_polity)
                                && world.polities.contains_key(planet_polity)
                            {
                                *self
                                    .polity_tariff_add
                                    .entry(planet_polity.to_string())
                                    .or_insert(Milli::ZERO) += dues_pay;
                            }
                        }
                        self.take_stock(&mkt_owner, &mkt_loc, res_id, fill_qty)?;
                        rem_cash = self.balance(owner_acc);
                        rem_berth = (rem_berth - fill_qty).max(Milli::ZERO);
                        loaded_this_line = fill_qty;
                        receipt.paid_to_firms += firm_pay;
                        receipt.harbour_dues_paid += dues_pay;
                        receipt.total_spent += firm_pay + dues_pay;
                    }
                }
            }

            if loaded_this_line > Milli::ZERO {
                if into_industrial_hold {
                    *city
                        .industrial_hold
                        .entry(res_id.to_string())
                        .or_insert(Milli::ZERO) += loaded_this_line;
                    receipt.feedstock_loaded += loaded_this_line;
                } else {
                    match res_id {
                        "food" => {
                            city.supply_hold.food_days_milli += loaded_this_line;
                            receipt.food_loaded += loaded_this_line;
                        }
                        "consumer_goods" => {
                            city.supply_hold.consumer_goods_milli += loaded_this_line;
                            receipt.consumer_goods_loaded += loaded_this_line;
                        }
                        "energy" => {
                            city.supply_hold.propellant_milli += loaded_this_line;
                            receipt.propellant_loaded += loaded_this_line;
                        }
                        "alloys" => {
                            city.supply_hold.repair_spares_milli += loaded_this_line;
                            receipt.repair_spares_loaded += loaded_this_line;
                        }
                        "minerals" => {
                            city.supply_hold.industrial_feedstock_milli += loaded_this_line;
                            receipt.feedstock_loaded += loaded_this_line;
                        }
                        _ => {}
                    }
                }
                receipt.total_tonnage_loaded += loaded_this_line;
            }
        }

        if receipt.total_tonnage_loaded > Milli::ZERO {
            *self
                .planet_daily_berth_used
                .entry(planet_id.to_string())
                .or_insert(Milli::ZERO) += receipt.total_tonnage_loaded;
            if let AccountId::Polity(ref pid) = owner_acc {
                if world.polities.contains_key(pid) {
                    *self
                        .polity_expense_add
                        .entry(pid.clone())
                        .or_insert(Milli::ZERO) += receipt.total_spent;
                }
            }
        }

        sync_ship_readiness_on_state(
            &city.supply_hold,
            ship.specs.delta_v_milli,
            &needs,
            cfg,
            sh_state,
        );
        city.last_port_call = Some(receipt.clone());
        Ok(receipt)
    }

    fn settle_promenade(
        &mut self,
        ship_id: &str,
        owner_acc_opt: Option<&AccountId>,
        planet_id: &str,
        city: &mut ShipSpaceCityState,
        tx_seq: &mut u32,
    ) -> Result<(), CoreError> {
        let world = self.world;
        let cfg = self.cfg;

        let prom_cells = city
            .firms
            .get(&ShipboardFirmKind::StarCommercialPromenade)
            .map(|f| f.fitted_cells)
            .unwrap_or(0);
        let rent_bp = city.promenade_rent_bp;
        if prom_cells == 0 {
            return Ok(());
        }
        let Some(owner_acc) = owner_acc_opt else {
            return Ok(());
        };
        let Some(pl) = world.galaxy.planets.get(planet_id) else {
            return Ok(());
        };
        let Some(planet_polity) = pl.owner_polity.as_deref() else {
            return Ok(());
        };

        let mass_scale = ship_chassis_mass_scale_with_params(world, ship_id, cfg);
        let counts = ship_role_person_counts(world, ship_id);

        let planet_persons = planet_resident_persons(world, planet_id);
        let city_cnt = pl
            .dev
            .districts
            .get(&PlanetDistrictKind::City)
            .copied()
            .unwrap_or(0) as i64;
        let hub_lv = civic_project_level(&pl.dev, ImperialProjectKind::OrbitalTradeHub) as i64;
        let pop_div = cfg
            .prom_planet_pop_units_divisor
            .saturating_mul(LABOR_PERSONS_PER_UNIT)
            .max(1);
        let planet_factor_bp = (cfg.prom_planet_base_factor_bp
            + city_cnt * cfg.prom_planet_per_city_bp
            + hub_lv * cfg.prom_planet_per_hub_lv_bp
            + (planet_persons / pop_div))
            .clamp(cfg.prom_planet_factor_min_bp, cfg.prom_planet_factor_max_bp);
        let staff_factor_bp = (cfg.prom_staff_base_factor_bp
            + (counts.2 / cfg.prom_staff_persons_divisor).min(cfg.prom_staff_max_bonus_bp))
        .clamp(cfg.prom_staff_base_factor_bp, cfg.prom_staff_factor_max_bp);
        let rent_elasticity_bp = world
            .try_luts()
            .and_then(|l| l.eval_1d("econ_promenade_rent_elasticity_1d", rent_bp as i64))
            .unwrap_or_else(|| {
                (cfg.prom_rent_elasticity_base_bp
                    - (rent_bp as i64) / cfg.prom_rent_elasticity_div)
                    .clamp(
                        cfg.prom_rent_elasticity_min_bp,
                        cfg.prom_rent_elasticity_max_bp,
                    )
            });

        let base_daily_raw =
            (prom_cells as i64) * mass_scale * cfg.prom_base_daily_gross_per_cell_scale_milli;
        let mut gross = Milli(base_daily_raw)
            .mul_bp_floor(planet_factor_bp)
            .mul_bp_floor(staff_factor_bp)
            .mul_bp_floor(rent_elasticity_bp);

        let hh_acc = AccountId::Households(planet_polity.to_string());
        let hh_safe_cap = self
            .balance(&hh_acc)
            .mul_bp_floor(cfg.prom_daily_household_safe_drain_bp);
        gross = gross.min(hh_safe_cap);
        if gross <= Milli::ZERO {
            return Ok(());
        }

        let firm_acc = shipfirm_account(ship_id);
        if hh_acc != firm_acc {
            self.sim_transfer(
                ship_id,
                tx_seq,
                hh_acc,
                firm_acc.clone(),
                gross,
                "ship_promenade_visitors",
            )?;
        }

        let owner_cut = gross
            .mul_bp_floor(rent_bp as i64)
            .min(self.balance(&firm_acc));
        if owner_cut > Milli::ZERO && firm_acc != *owner_acc {
            self.sim_transfer(
                ship_id,
                tx_seq,
                firm_acc,
                owner_acc.clone(),
                owner_cut,
                "ship_promenade_rent_and_tax",
            )?;
            if let AccountId::Corp(ref cid) = owner_acc {
                if world.corps.contains_key(cid) {
                    *self
                        .corp_income_add
                        .entry(cid.clone())
                        .or_insert(Milli::ZERO) += owner_cut;
                }
            } else if let AccountId::Polity(ref pid) = owner_acc {
                if world.polities.contains_key(pid) {
                    *self
                        .polity_tax_rev_add
                        .entry(pid.clone())
                        .or_insert(Milli::ZERO) += owner_cut;
                }
            }
        }

        city.cur_month_promenade_gross += gross;
        city.cur_month_promenade_owner_income += owner_cut;
        if let Some(entry) = city.firms.get_mut(&ShipboardFirmKind::StarCommercialPromenade) {
            entry.last_monthly_revenue = city.cur_month_promenade_gross;
            entry.last_monthly_rent_and_tax_paid = city.cur_month_promenade_owner_income;
        }
        Ok(())
    }

    fn pull_owner_feedstock(
        &mut self,
        city: &mut ShipSpaceCityState,
        ship_owner: &OwnerId,
        ship_location: &LocationId,
        want: Milli,
    ) -> Milli {
        if want <= Milli::ZERO {
            return Milli::ZERO;
        }
        let mut got = Milli::ZERO;
        let from_hold = city.supply_hold.industrial_feedstock_milli.min(want);
        if from_hold > Milli::ZERO {
            city.supply_hold.industrial_feedstock_milli -= from_hold;
            got += from_hold;
        }
        let rem = want - got;
        if rem > Milli::ZERO {
            for res_name in ["minerals", "alloys"] {
                let still = want - got;
                if still <= Milli::ZERO {
                    break;
                }
                let avail = self.stock_avail(ship_owner, ship_location, res_name);
                let take = avail.min(still);
                if take > Milli::ZERO
                    && self
                        .take_stock(ship_owner, ship_location, res_name, take)
                        .is_ok()
                {
                    got += take;
                }
            }
        }
        got
    }

    fn step_factories_and_repairs(
        &mut self,
        ship_id: &str,
        ship: &ShipInstance,
        sh_state: &mut ShipDayState,
        city: &mut ShipSpaceCityState,
        needs: DailySupplyNeeds,
    ) -> Result<(), CoreError> {
        let world = self.world;
        let cfg = self.cfg;

        let arms_cells = city
            .firms
            .get(&ShipboardFirmKind::ShipboardArmsFactory)
            .map(|f| f.fitted_cells)
            .unwrap_or(0);
        let refi_cells = city
            .firms
            .get(&ShipboardFirmKind::HeavyOreSolarRefinery)
            .map(|f| f.fitted_cells)
            .unwrap_or(0);
        let mode = city.onboard_factory_mode;
        if (arms_cells == 0 && refi_cells == 0) || mode == OnboardFactoryMode::Standby {
            return Ok(());
        }

        let ship_owner = &ship.owner;
        let ship_location = &ship.location;
        let ship_hp_milli = sh_state.hp_milli;
        let ship_max_hp_milli = ship.specs.max_hp_milli;
        let mass_scale = ship_chassis_mass_scale_with_params(world, ship_id, cfg);
        let mode_mult_bp: i64 = cfg.factory_mode_mult_bp(mode);
        if mode_mult_bp <= 0 {
            return Ok(());
        }

        // 1. `HeavyOreSolarRefinery`
        let mut prop_out = Milli::ZERO;
        if refi_cells > 0 {
            let prop_cap = Milli(
                needs
                    .propellant_milli
                    .raw()
                    .saturating_mul(cfg.refinery_prop_cap_days),
            );
            let cur_prop = city.supply_hold.propellant_milli;
            if cur_prop < prop_cap {
                let max_refine = Milli(
                    (refi_cells as i64)
                        * mass_scale
                        * cfg.refinery_max_refine_per_cell_scale_milli,
                )
                .mul_bp_floor(mode_mult_bp);
                let feed_used = self.pull_owner_feedstock(
                    city,
                    ship_owner,
                    ship_location,
                    max_refine.mul_bp_floor(cfg.refinery_feedstock_draw_bp),
                );
                let corona_base = Milli(
                    (refi_cells as i64)
                        * mass_scale
                        * cfg.refinery_corona_base_per_cell_scale_milli,
                )
                .mul_bp_floor(mode_mult_bp);
                prop_out = (corona_base
                    + feed_used.mul_bp_floor(cfg.refinery_feedstock_yield_bp))
                .min(prop_cap - cur_prop);
                if prop_out > Milli::ZERO {
                    city.supply_hold.propellant_milli += prop_out;
                    city.cur_month_propellant_output += prop_out;
                    if let Some(f) = city.firms.get_mut(&ShipboardFirmKind::HeavyOreSolarRefinery) {
                        f.last_monthly_propellant_output = city.cur_month_propellant_output;
                    }
                }
            }
        }

        // 2. `ShipboardArmsFactory`
        let mut spares_out = Milli::ZERO;
        let mut ord_out = Milli::ZERO;
        if arms_cells > 0 {
            let spares_cap = Milli(
                needs
                    .repair_spares_milli
                    .raw()
                    .saturating_mul(cfg.arms_spares_cap_days)
                    .max(cfg.arms_spares_min_cap_milli),
            );
            let ord_cap = needs.ordnance_cap_milli;
            let cur_spares = city.supply_hold.repair_spares_milli;
            let cur_ord = city.supply_hold.ordnance_milli;
            let hp_damaged = ship_hp_milli < ship_max_hp_milli;
            let should_run = match mode {
                OnboardFactoryMode::Overdrive | OnboardFactoryMode::Auto => {
                    hp_damaged
                        || cur_spares < spares_cap.mul_bp_floor(cfg.arms_auto_run_threshold_bp)
                        || cur_ord < ord_cap.mul_bp_floor(cfg.arms_auto_run_threshold_bp)
                }
                OnboardFactoryMode::Conservation => {
                    ship_hp_milli
                        < mul_div_floor(ship_max_hp_milli, cfg.arms_conservation_hp_bp, 10_000)
                        || cur_spares < spares_cap.mul_bp_floor(cfg.arms_conservation_stock_bp)
                        || cur_ord < ord_cap.mul_bp_floor(cfg.arms_conservation_stock_bp)
                }
                OnboardFactoryMode::Standby => false,
            };

            if should_run {
                let batch_cap =
                    Milli((arms_cells as i64) * mass_scale * cfg.arms_batch_per_cell_scale_milli)
                        .mul_bp_floor(mode_mult_bp);
                let feed_got =
                    self.pull_owner_feedstock(city, ship_owner, ship_location, batch_cap);
                if feed_got > Milli::ZERO {
                    let yield_bp = if refi_cells > 0 {
                        cfg.arms_refinery_synergy_yield_bp
                    } else {
                        cfg.arms_base_yield_bp
                    };
                    let total_yield = feed_got.mul_bp_floor(yield_bp);
                    let spares_gap = (spares_cap - cur_spares).max(Milli::ZERO);
                    let ord_gap = (ord_cap - cur_ord).max(Milli::ZERO);
                    spares_out = total_yield
                        .mul_bp_floor(cfg.arms_spares_split_bp)
                        .min(spares_gap);
                    ord_out = (total_yield - spares_out).min(ord_gap);
                    if spares_out + ord_out < total_yield && spares_out < spares_gap {
                        let extra =
                            (total_yield - spares_out - ord_out).min(spares_gap - spares_out);
                        spares_out += extra;
                    }

                    city.supply_hold.repair_spares_milli += spares_out;
                    city.supply_hold.ordnance_milli += ord_out;
                    city.cur_month_spares_output += spares_out;
                    city.cur_month_ordnance_output += ord_out;
                    if let Some(f) = city.firms.get_mut(&ShipboardFirmKind::ShipboardArmsFactory) {
                        f.last_monthly_spares_output = city.cur_month_spares_output;
                        f.last_monthly_ordnance_output = city.cur_month_ordnance_output;
                    }
                }
            }
        }

        // 3. Deep-space hull damage repair
        let in_active_battle = match ship_location {
            LocationId::System(sys_id) | LocationId::Depot(sys_id) => {
                world.battles.iter().any(|b| &b.system_id == sys_id)
            }
            _ => false,
        };
        if !in_active_battle && ship_hp_milli > 0 && ship_hp_milli < ship_max_hp_milli {
            let avail_spares = city.supply_hold.repair_spares_milli;
            let reserve_spares = Milli(
                needs
                    .repair_spares_milli
                    .raw()
                    .saturating_mul(cfg.repair_reserve_spares_days),
            );
            let usable_spares = (avail_spares - reserve_spares).max(Milli::ZERO);
            if usable_spares > Milli::ZERO && arms_cells > 0 {
                let max_daily_hp_repair = mul_div_floor(
                    ship_max_hp_milli,
                    (arms_cells as i64 * cfg.repair_rate_per_cell_bp * mode_mult_bp) / 10_000,
                    10_000,
                )
                .max(cfg.repair_min_daily_hp_milli);
                let missing_hp = ship_max_hp_milli - ship_hp_milli;
                let hp_per_spare = cfg.hp_milli_per_spare_milli;
                let hp_by_spares = usable_spares.raw().saturating_mul(hp_per_spare);
                let actual_hp_gain = missing_hp.min(max_daily_hp_repair).min(hp_by_spares);
                if actual_hp_gain > 0 {
                    let spares_spent =
                        Milli(((actual_hp_gain + hp_per_spare - 1) / hp_per_spare).max(1))
                            .min(usable_spares);
                    city.supply_hold.repair_spares_milli -= spares_spent;
                    city.cur_month_hp_repaired_milli += actual_hp_gain;
                    sh_state.hp_milli = (sh_state.hp_milli + actual_hp_gain).min(ship_max_hp_milli);
                    sh_state.dirty = true;
                }
            }
        }

        if spares_out > Milli::ZERO || ord_out > Milli::ZERO || prop_out > Milli::ZERO {
            if spares_out > Milli::ZERO || ord_out > Milli::ZERO {
                sh_state.supply_ratio_bp = sh_state
                    .supply_ratio_bp
                    .saturating_add(cfg.fab_supply_ratio_gain_bp)
                    .min(10_000);
            }
            if prop_out > Milli::ZERO {
                sh_state.fuel_ratio_bp = sh_state
                    .fuel_ratio_bp
                    .saturating_add(cfg.fab_fuel_ratio_gain_bp)
                    .min(10_000);
                sh_state.remaining_dv_milli =
                    mul_div_floor(ship.specs.delta_v_milli, sh_state.fuel_ratio_bp as i64, 10_000);
            }
            sh_state.dirty = true;
        }

        Ok(())
    }

    fn workshop_inputs_available(
        &self,
        ship_owner: &OwnerId,
        ship_location: &LocationId,
        city: &ShipSpaceCityState,
        recipe: &[(&'static str, Milli); 4],
    ) -> bool {
        for &(res_id, need) in recipe {
            if need <= Milli::ZERO {
                continue;
            }
            let in_hold = city
                .industrial_hold
                .get(res_id)
                .copied()
                .unwrap_or(Milli::ZERO);
            if in_hold >= need {
                continue;
            }
            let rem = need - in_hold;
            let owner_wh = self.stock_avail(ship_owner, ship_location, res_id);
            if owner_wh < rem {
                return false;
            }
        }
        true
    }

    fn consume_workshop_inputs(
        &mut self,
        ship_owner: &OwnerId,
        ship_location: &LocationId,
        city: &mut ShipSpaceCityState,
        recipe: &[(&'static str, Milli); 4],
    ) -> Result<(), CoreError> {
        for &(res_id, need) in recipe {
            if need <= Milli::ZERO {
                continue;
            }
            let from_hold = city
                .industrial_hold
                .get(res_id)
                .copied()
                .unwrap_or(Milli::ZERO)
                .min(need);
            if from_hold > Milli::ZERO {
                if let Some(slot) = city.industrial_hold.get_mut(res_id) {
                    *slot = (*slot - from_hold).max(Milli::ZERO);
                }
                city.industrial_hold.retain(|_, q| q.raw() > 0);
            }
            let rem = need - from_hold;
            if rem > Milli::ZERO {
                self.take_stock(ship_owner, ship_location, res_id, rem)?;
            }
        }
        Ok(())
    }

    fn step_component_workshop(
        &mut self,
        ship_id: &str,
        ship: &ShipInstance,
        sh_state: &ShipDayState,
        city: &mut ShipSpaceCityState,
    ) -> Result<(), CoreError> {
        let world = self.world;
        let cfg = self.cfg;

        if sh_state.hp_milli <= 0
            || ship.specs.hull_class != crate::v2::types::HullClass::Battleship
        {
            return Ok(());
        }
        let (_, intact_cells, daily_fab_milli) =
            inspect_ship_component_workshop_capacity_with_params(world, ship_id, cfg);
        if intact_cells == 0 || daily_fab_milli <= 0 {
            return Ok(());
        }

        let ship_owner = &ship.owner;
        let ship_location = &ship.location;
        let max_stock = cfg.workshop_max_stock_per_kind;
        let work_per_unit = cfg.workshop_work_per_component_milli;
        let configured_target = city.workshop_target_component.clone();

        let chosen_target: Option<String> =
            if configured_target == "auto" || configured_target.is_empty() {
                let mut candidates: Vec<(String, u32)> = cfg
                    .workshop_canonical_components
                    .iter()
                    .map(|k| {
                        let cnt = city.shipboard_component_stock.get(k).copied().unwrap_or(0);
                        (k.clone(), cnt)
                    })
                    .filter(|(_, cnt)| *cnt < max_stock)
                    .collect();
                candidates.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
                candidates
                    .into_iter()
                    .find(|(k, _)| {
                        let rec = workshop_recipe_for_component_with_params(world, cfg, k);
                        self.workshop_inputs_available(ship_owner, ship_location, city, &rec)
                    })
                    .map(|(k, _)| k)
            } else {
                let cur_cnt = city
                    .shipboard_component_stock
                    .get(&configured_target)
                    .copied()
                    .unwrap_or(0);
                let rec = workshop_recipe_for_component_with_params(world, cfg, &configured_target);
                if cur_cnt < max_stock
                    && self.workshop_inputs_available(ship_owner, ship_location, city, &rec)
                {
                    Some(configured_target)
                } else {
                    None
                }
            };

        let Some(target_kind) = chosen_target else {
            return Ok(());
        };
        let recipe = workshop_recipe_for_component_with_params(world, cfg, &target_kind);

        city.workshop_progress_milli = city.workshop_progress_milli.saturating_add(daily_fab_milli);

        let mut units_minted_today = 0u32;
        while units_minted_today < cfg.workshop_max_units_minted_per_day {
            let cur_cnt = city
                .shipboard_component_stock
                .get(&target_kind)
                .copied()
                .unwrap_or(0);
            let can_pay_inputs =
                self.workshop_inputs_available(ship_owner, ship_location, city, &recipe);
            if city.workshop_progress_milli < work_per_unit {
                break;
            }
            if !can_pay_inputs || cur_cnt >= max_stock {
                city.workshop_progress_milli = work_per_unit - 1;
                break;
            }
            self.consume_workshop_inputs(ship_owner, ship_location, city, &recipe)?;
            city.workshop_progress_milli -= work_per_unit;
            *city
                .shipboard_component_stock
                .entry(target_kind.clone())
                .or_insert(0) += 1;
            city.cur_month_components_fabricated =
                city.cur_month_components_fabricated.saturating_add(1);
            city.cumulative_components_fabricated =
                city.cumulative_components_fabricated.saturating_add(1);
            if let Some(f) = city
                .firms
                .get_mut(&ShipboardFirmKind::ShipboardComponentWorkshop)
            {
                f.last_monthly_spares_output =
                    Milli::from_int(city.cur_month_components_fabricated as i64);
            }
            units_minted_today += 1;
        }

        Ok(())
    }

    fn apply_supply_consumption(
        &mut self,
        ship_id: &str,
        ship: &ShipInstance,
        sh_state: &mut ShipDayState,
        city: &mut ShipSpaceCityState,
        underway_deep_space: bool,
        needs: DailySupplyNeeds,
    ) {
        let mut ship_notes = Vec::new();
        apply_ship_daily_supply_consumption_on_state(
            self.world.clock.day,
            &ship.name,
            ship.specs.delta_v_milli,
            underway_deep_space,
            needs,
            self.cfg,
            city,
            Some(sh_state),
            &mut ship_notes,
        );
        for (seq, note) in ship_notes.into_iter().enumerate() {
            self.notes.push((ship_id.to_string(), seq as u32, note));
        }
    }

    fn apply_supply_consumption_scalars_only(
        &mut self,
        ship_id: &str,
        ship: &ShipInstance,
        sh_state: &mut ShipDayState,
        scalars: &mut SupplyConsumeScalars,
        underway_deep_space: bool,
        needs: DailySupplyNeeds,
    ) {
        let mut ship_notes = Vec::new();
        apply_supply_consumption_scalars(
            self.world.clock.day,
            &ship.name,
            ship.specs.delta_v_milli,
            underway_deep_space,
            needs,
            self.cfg,
            scalars,
            Some(sh_state),
            &mut ship_notes,
        );
        for (seq, note) in ship_notes.into_iter().enumerate() {
            self.notes.push((ship_id.to_string(), seq as u32, note));
        }
    }

    fn into_delta(self) -> ComponentSpaceCityDelta {
        ComponentSpaceCityDelta {
            component_key: self.component_key,
            bal_overlay: self.balances,
            transfers: self.transfers,
            firm_overlays: self.firm_overlays,
            pending_sales: self.pending_sales,
            monthly_demand_add: self.monthly_demand_add,
            polity_tariff_add: self.polity_tariff_add,
            polity_expense_add: self.polity_expense_add,
            polity_tax_rev_add: self.polity_tax_rev_add,
            corp_income_add: self.corp_income_add,
            stock_removals: self.stock_removals,
            space_city_patches: self.space_city_patches,
            ship_updates: self.ship_updates,
            notes: self.notes,
        }
    }
}

enum BorrowedShipDayClass<'a> {
    SkipUnmanned,
    FastDockedWellStocked {
        city_ordinal: usize,
        base_city: &'a ShipSpaceCityState,
        needs: DailySupplyNeeds,
    },
    UnderwayDeepSpace {
        entry: BorrowedShipRef<'a>,
        has_arms_or_refi: bool,
        has_workshop: bool,
        needs: DailySupplyNeeds,
    },
    DockedPortCheck {
        entry: BorrowedShipRef<'a>,
        port_sys: &'a str,
        owner_acc: Option<AccountId>,
        ship_polity: Option<&'a str>,
        has_promenade: bool,
        has_arms_or_refi: bool,
        has_workshop: bool,
        needs: DailySupplyNeeds,
    },
}

fn classify_borrowed_ship_for_day<'a>(
    world: &'a WorldV2,
    entry: BorrowedShipRef<'a>,
    cfg: &SpaceCityDailyParams,
) -> BorrowedShipDayClass<'a> {
    let sh = entry.ship;
    let ct = entry.city;
    if crate::v2::wild_factions::is_non_civilized_owner(&sh.owner) {
        return BorrowedShipDayClass::SkipUnmanned;
    }

    let firms_empty = ct.firms.is_empty();
    let has_cohorts = entry.cohorts.is_some_and(|v| !v.is_empty());
    if firms_empty && sh.crew_assigned == 0 && !has_cohorts {
        return BorrowedShipDayClass::SkipUnmanned;
    }

    let port_sys_str = active_port_system_str_for_ship_with_city(world, sh, Some(ct));

    if is_fast_docked_well_stocked_with_cohorts(
        sh,
        ct,
        firms_empty,
        entry.cohorts,
        port_sys_str.is_some(),
        cfg,
    ) {
        let needs = compute_ship_daily_supply_needs_for_refs(
            world,
            entry.ship_id,
            sh,
            ct,
            entry.cohorts,
            false,
            cfg,
        );
        return BorrowedShipDayClass::FastDockedWellStocked {
            city_ordinal: entry.city_ordinal,
            base_city: ct,
            needs,
        };
    }

    let has_arms_or_refi = !firms_empty
        && ct.onboard_factory_mode != OnboardFactoryMode::Standby
        && (ct
            .firms
            .get(&ShipboardFirmKind::ShipboardArmsFactory)
            .is_some_and(|f| f.fitted_cells > 0)
            || ct
                .firms
                .get(&ShipboardFirmKind::HeavyOreSolarRefinery)
                .is_some_and(|f| f.fitted_cells > 0));
    let has_workshop = sh.hp_milli > 0
        && sh.specs.hull_class == crate::v2::types::HullClass::Battleship
        && ct.workshop_enabled
        && ct.onboard_factory_mode != OnboardFactoryMode::Standby
        && {
            let (_, intact_cells, daily_fab) =
                inspect_ship_component_workshop_capacity_with_params(world, entry.ship_id, cfg);
            intact_cells > 0 && daily_fab > 0
        };

    let underway_deep_space = port_sys_str.is_none();
    let needs = compute_ship_daily_supply_needs_for_refs(
        world,
        entry.ship_id,
        sh,
        ct,
        entry.cohorts,
        underway_deep_space,
        cfg,
    );

    match port_sys_str {
        None => BorrowedShipDayClass::UnderwayDeepSpace {
            entry,
            has_arms_or_refi,
            has_workshop,
            needs,
        },
        Some(sys_str) => {
            let has_promenade = !firms_empty
                && ct
                    .firms
                    .get(&ShipboardFirmKind::StarCommercialPromenade)
                    .is_some_and(|f| f.fitted_cells > 0);
            let owner_acc = ship_owner_account(world, sh);
            let ship_polity = ship_affiliated_polity_str(world, sh);
            BorrowedShipDayClass::DockedPortCheck {
                entry,
                port_sys: sys_str,
                owner_acc,
                ship_polity,
                has_promenade,
                has_arms_or_refi,
                has_workshop,
                needs,
            }
        }
    }
}

fn sim_component_space_city_day<'a>(
    world: &'a WorldV2,
    component_key: &str,
    ships: &[BorrowedShipRef<'a>],
    cfg: &SpaceCityDailyParams,
    mkt_cfg: &MarketBakedConfig,
) -> Result<ComponentSpaceCityDelta, CoreError> {
    let classified: Vec<BorrowedShipDayClass<'a>> = ships
        .iter()
        .copied()
        .map(|entry| classify_borrowed_ship_for_day(world, entry, cfg))
        .collect();

    let active_port_systems: BTreeSet<&str> = classified
        .iter()
        .filter_map(|c| match c {
            BorrowedShipDayClass::DockedPortCheck { port_sys, .. } => Some(*port_sys),
            _ => None,
        })
        .collect();

    let mut sim = ComponentSpaceCitySim::new(world, cfg, mkt_cfg, component_key.to_string());
    for sys_id in active_port_systems {
        let pc = precheck_port_system(world, sys_id, cfg);
        for (pid, cap_raw) in pc.berth_caps {
            sim.planet_berth_caps.insert(pid, cap_raw);
        }
        for pid in pc.exhausted_planets {
            sim.planet_exhausted_today.insert(pid);
        }
        sim.sys_port_candidates.insert(pc.sys_id, pc.open_candidates);
    }

    for item in classified {
        match item {
            BorrowedShipDayClass::SkipUnmanned => continue,
            BorrowedShipDayClass::FastDockedWellStocked {
                city_ordinal,
                base_city,
                needs,
            } => {
                if needs.total_persons > 0 {
                    let food = (base_city.supply_hold.food_days_milli - needs.food_milli)
                        .max(Milli::ZERO);
                    let cg = (base_city.supply_hold.consumer_goods_milli
                        - needs.consumer_goods_milli)
                        .max(Milli::ZERO);
                    let prop = (base_city.supply_hold.propellant_milli - needs.propellant_milli)
                        .max(Milli::ZERO);
                    let spares = (base_city.supply_hold.repair_spares_milli
                        - needs.repair_spares_milli)
                        .max(Milli::ZERO);
                    let morale_bp = base_city
                        .morale_bp
                        .saturating_add(cfg.morale_daily_gain_bp)
                        .min(10_000);
                    sim.space_city_patches.push((
                        city_ordinal,
                        SpaceCityPatch::FastSupplyAndMorale {
                            food,
                            cg,
                            prop,
                            spares,
                            morale_bp,
                        },
                    ));
                }
            }
            BorrowedShipDayClass::UnderwayDeepSpace {
                entry,
                has_arms_or_refi,
                has_workshop,
                needs,
            } => {
                let ship_id = entry.ship_id;
                let ship = entry.ship;
                let base_city = entry.city;
                let mut sh_state = ShipDayState::from_ship(ship);
                let needs_emergency_draw = needs.total_persons > 0
                    && base_city.resupply_policy == ResupplyPolicy::EmergencyCargoDraw
                    && base_city.supply_hold.food_days_milli.raw()
                        < needs
                            .food_milli
                            .raw()
                            .saturating_mul(cfg.emergency_draw_trigger_days);
                if !has_arms_or_refi && !has_workshop && !needs_emergency_draw {
                    if needs.total_persons > 0 {
                        let mut scalars = SupplyConsumeScalars::from_city(base_city);
                        sim.apply_supply_consumption_scalars_only(
                            ship_id,
                            ship,
                            &mut sh_state,
                            &mut scalars,
                            true,
                            needs,
                        );
                        if sh_state.dirty {
                            sim.ship_updates.push((entry.ship_ordinal, sh_state));
                        }
                        sim.space_city_patches.push((
                            entry.city_ordinal,
                            SpaceCityPatch::SupplyConsume {
                                last_seen_system_id: None,
                                food: scalars.food,
                                cg: scalars.cg,
                                prop: scalars.prop,
                                spares: scalars.spares,
                                morale_bp: scalars.morale_bp,
                            },
                        ));
                    }
                } else {
                    let mut city = base_city.clone();
                    if has_arms_or_refi {
                        sim.step_factories_and_repairs(
                            ship_id,
                            ship,
                            &mut sh_state,
                            &mut city,
                            needs,
                        )?;
                    }
                    if has_workshop {
                        sim.step_component_workshop(ship_id, ship, &sh_state, &mut city)?;
                    }
                    sim.apply_supply_consumption(
                        ship_id,
                        ship,
                        &mut sh_state,
                        &mut city,
                        true,
                        needs,
                    );
                    if sh_state.dirty {
                        sim.ship_updates.push((entry.ship_ordinal, sh_state));
                    }
                    sim.space_city_patches
                        .push((entry.city_ordinal, SpaceCityPatch::Full(Box::new(city))));
                }
            }
            BorrowedShipDayClass::DockedPortCheck {
                entry,
                port_sys,
                owner_acc,
                ship_polity,
                has_promenade,
                has_arms_or_refi,
                has_workshop,
                needs,
            } => {
                let ship_id = entry.ship_id;
                let ship = entry.ship;
                let base_city = entry.city;
                let mut sh_state = ShipDayState::from_ship(ship);

                let best_cand_ref: Option<&PortPlanetCandidate> =
                    sim.sys_port_candidates.get(port_sys).and_then(|cands| {
                        cands.iter().find(|cand| {
                            if let Some(sp) = ship_polity {
                                if crate::v2::military::polities_at_war(
                                    world,
                                    sp,
                                    &cand.owner_polity,
                                ) {
                                    return false;
                                }
                                if sp == cand.owner_polity && cand.in_revolt {
                                    return false;
                                }
                            }
                            true
                        })
                    });

                let should_skip_for_fief_reserve = if let Some(best_cand) = best_cand_ref {
                    let best_planet_id = best_cand.planet_id.as_str();
                    if sim.planet_exhausted_today.contains(best_planet_id) {
                        true
                    } else {
                        let cur_food = base_city.supply_hold.food_days_milli;
                        let ample_days = cur_food.raw()
                            >= needs
                                .food_milli
                                .raw()
                                .saturating_mul(cfg.fief_skip_ample_days);
                        match owner_acc.as_ref() {
                            Some(acc @ AccountId::NobleHouse(hid)) => {
                                let bal = sim.balance(acc);
                                let is_fief_garrison = world.governance.houses.contains_key(hid);
                                let is_voyager =
                                    world.governance.voyager_book.charters.contains_key(hid);
                                (is_fief_garrison
                                    && ample_days
                                    && bal <= Milli::from_int(cfg.fief_garrison_cash_floor_cr))
                                    || (is_voyager
                                        && ample_days
                                        && bal <= Milli::from_int(cfg.voyager_cash_floor_cr))
                            }
                            Some(acc @ AccountId::NpcEco(nid)) if nid.starts_with("nomad:") => {
                                ample_days
                                    && sim.balance(acc) <= Milli::from_int(cfg.nomad_cash_floor_cr)
                            }
                            Some(acc @ AccountId::Polity(pid)) => {
                                let is_ai = world.polities.get(pid).is_some_and(|p| {
                                    matches!(
                                        p.controller,
                                        crate::v2::types::ControllerKind::Ai { .. }
                                    )
                                });
                                is_ai
                                    && ample_days
                                    && sim.balance(acc)
                                        <= Milli::from_int(cfg.ai_polity_cash_floor_cr)
                            }
                            None => true,
                            _ => false,
                        }
                    }
                } else {
                    true
                };

                let will_run_port_call = best_cand_ref.is_some() && !should_skip_for_fief_reserve;
                let will_run_promenade = best_cand_ref.is_some() && has_promenade;
                let needs_emergency_draw = needs.total_persons > 0
                    && base_city.resupply_policy == ResupplyPolicy::EmergencyCargoDraw
                    && base_city.supply_hold.food_days_milli.raw()
                        < needs
                            .food_milli
                            .raw()
                            .saturating_mul(cfg.emergency_draw_trigger_days);

                if !will_run_port_call
                    && !will_run_promenade
                    && !has_arms_or_refi
                    && !has_workshop
                    && !needs_emergency_draw
                {
                    let last_seen_update = if base_city.last_seen_system_id.as_deref() != Some(port_sys)
                    {
                        Some(port_sys.to_string())
                    } else {
                        None
                    };
                    if needs.total_persons > 0 {
                        let mut scalars = SupplyConsumeScalars::from_city(base_city);
                        sim.apply_supply_consumption_scalars_only(
                            ship_id,
                            ship,
                            &mut sh_state,
                            &mut scalars,
                            false,
                            needs,
                        );
                        if sh_state.dirty {
                            sim.ship_updates.push((entry.ship_ordinal, sh_state));
                        }
                        sim.space_city_patches.push((
                            entry.city_ordinal,
                            SpaceCityPatch::SupplyConsume {
                                last_seen_system_id: last_seen_update,
                                food: scalars.food,
                                cg: scalars.cg,
                                prop: scalars.prop,
                                spares: scalars.spares,
                                morale_bp: scalars.morale_bp,
                            },
                        ));
                    } else if let Some(new_sys) = last_seen_update {
                        sim.space_city_patches.push((
                            entry.city_ordinal,
                            SpaceCityPatch::SupplyConsume {
                                last_seen_system_id: Some(new_sys),
                                food: base_city.supply_hold.food_days_milli,
                                cg: base_city.supply_hold.consumer_goods_milli,
                                prop: base_city.supply_hold.propellant_milli,
                                spares: base_city.supply_hold.repair_spares_milli,
                                morale_bp: base_city.morale_bp,
                            },
                        ));
                    }
                } else {
                    let best_cand_owned = best_cand_ref.cloned();
                    let mut city = base_city.clone();
                    let mut tx_seq = 0u32;

                    if city.last_seen_system_id.as_deref() != Some(port_sys) {
                        city.last_seen_system_id = Some(port_sys.to_string());
                    }

                    if let Some(best_cand) = best_cand_owned {
                        let best_planet_id = best_cand.planet_id.as_str();
                        if will_run_port_call {
                            let best_cap = sim
                                .planet_berth_caps
                                .get(best_planet_id)
                                .copied()
                                .unwrap_or(cfg.starport_base_daily_cap_milli);
                            let rec = sim.execute_port_call(
                                ship_id,
                                ship,
                                &mut sh_state,
                                &mut city,
                                &mut tx_seq,
                                best_planet_id,
                                &PrecheckedPortPlanet {
                                    planet_name: &best_cand.planet_name,
                                    planet_system_id: port_sys,
                                    owner_polity: &best_cand.owner_polity,
                                    starport_cap: Milli(best_cand.cap_raw),
                                    food_floor: best_cand.food_floor,
                                    cg_floor: best_cand.cg_floor,
                                    owner_acc: owner_acc.as_ref(),
                                    ship_polity,
                                },
                                needs,
                            )?;
                            let used_now = sim
                                .planet_daily_berth_used
                                .get(best_planet_id)
                                .map_or(0, |m| m.raw());
                            if used_now >= best_cap || rec.starport_bottlenecked {
                                sim.planet_exhausted_today
                                    .insert(best_cand.planet_id.clone());
                            }
                        }

                        if will_run_promenade {
                            sim.settle_promenade(
                                ship_id,
                                owner_acc.as_ref(),
                                best_planet_id,
                                &mut city,
                                &mut tx_seq,
                            )?;
                        }
                    }

                    if has_arms_or_refi {
                        sim.step_factories_and_repairs(
                            ship_id,
                            ship,
                            &mut sh_state,
                            &mut city,
                            needs,
                        )?;
                    }
                    if has_workshop {
                        sim.step_component_workshop(ship_id, ship, &sh_state, &mut city)?;
                    }

                    sim.apply_supply_consumption(
                        ship_id,
                        ship,
                        &mut sh_state,
                        &mut city,
                        false,
                        needs,
                    );
                    if sh_state.dirty {
                        sim.ship_updates.push((entry.ship_ordinal, sh_state));
                    }
                    sim.space_city_patches
                        .push((entry.city_ordinal, SpaceCityPatch::Full(Box::new(city))));
                }
            }
        }
    }

    Ok(sim.into_delta())
}

fn run_serial_ship_batch(
    world: &mut WorldV2,
    ship_ids: &[ShipId],
    cfg: &SpaceCityDailyParams,
    mkt_cfg: &MarketBakedConfig,
    out_notes: &mut Vec<(ShipId, u32, String)>,
    mut capture_postings: Option<&mut Vec<(ShipId, u32, Posting)>>,
) -> Result<(), CoreError> {
    if ship_ids.is_empty() {
        return Ok(());
    }

    let classified: Vec<ShipDayClass> = ship_ids
        .iter()
        .map(|sid| classify_ship_for_day(world, sid.as_str(), cfg))
        .collect();

    let mut planet_berth_caps: BTreeMap<PlanetId, i64> = BTreeMap::new();
    let mut planet_exhausted_today: BTreeSet<PlanetId> = BTreeSet::new();
    let mut sys_port_candidates: BTreeMap<SystemId, Vec<PortPlanetCandidate>> = BTreeMap::new();

    let active_port_systems: BTreeSet<&str> = classified
        .iter()
        .filter_map(|c| match c {
            ShipDayClass::DockedPortCheck { port_sys, .. } => Some(port_sys.as_str()),
            _ => None,
        })
        .collect();
    for sys_id in active_port_systems {
        let pc = precheck_port_system(world, sys_id, cfg);
        for (pid, cap_raw) in pc.berth_caps {
            planet_berth_caps.insert(pid, cap_raw);
        }
        for pid in pc.exhausted_planets {
            planet_exhausted_today.insert(pid);
        }
        sys_port_candidates.insert(pc.sys_id, pc.open_candidates);
    }

    let mut planet_daily_berth_used: BTreeMap<PlanetId, Milli> = BTreeMap::new();
    let mut ship_notes: Vec<String> = Vec::new();

    for item in classified {
        match item {
            ShipDayClass::SkipUnmanned => continue,
            ShipDayClass::FastDockedWellStocked { ship_id, needs } => {
                if needs.total_persons > 0 {
                    if let Some(city) = world.assets.space_cities.get_mut(&ship_id) {
                        city.supply_hold.food_days_milli =
                            (city.supply_hold.food_days_milli - needs.food_milli).max(Milli::ZERO);
                        city.supply_hold.consumer_goods_milli =
                            (city.supply_hold.consumer_goods_milli - needs.consumer_goods_milli)
                                .max(Milli::ZERO);
                        city.supply_hold.propellant_milli = (city.supply_hold.propellant_milli
                            - needs.propellant_milli)
                            .max(Milli::ZERO);
                        city.supply_hold.repair_spares_milli = (city.supply_hold.repair_spares_milli
                            - needs.repair_spares_milli)
                            .max(Milli::ZERO);
                        city.morale_bp = city
                            .morale_bp
                            .saturating_add(cfg.morale_daily_gain_bp)
                            .min(10_000);
                    }
                }
            }
            ShipDayClass::UnderwayDeepSpace {
                ship_id,
                has_arms_or_refi,
                has_workshop,
                needs,
            } => {
                if has_arms_or_refi {
                    step_onboard_factories_and_repairs_day(world, &ship_id, true, Some(needs), cfg)?;
                }
                if has_workshop {
                    step_onboard_component_workshop_day_with_params(world, &ship_id, cfg)?;
                }
                ship_notes.clear();
                apply_ship_daily_supply_consumption(
                    world,
                    &ship_id,
                    true,
                    needs,
                    cfg,
                    &mut ship_notes,
                );
                for (seq, note) in ship_notes.drain(..).enumerate() {
                    out_notes.push((ship_id.clone(), seq as u32, note));
                }
            }
            ShipDayClass::DockedPortCheck {
                ship_id,
                port_sys,
                owner_acc,
                ship_polity,
                has_promenade,
                has_arms_or_refi,
                has_workshop,
                needs,
            } => {
                let tx_before = world.ledger.tx_count;

                if let Some(city) = world.assets.space_cities.get_mut(&ship_id) {
                    if city.last_seen_system_id.as_deref() != Some(port_sys.as_str()) {
                        city.last_seen_system_id = Some(port_sys.clone());
                    }
                }

                // A. Port-Visit Resupply (`PortCall`) & Promenade Visitor Revenue
                let best_cand_opt: Option<&PortPlanetCandidate> =
                    sys_port_candidates.get(&port_sys).and_then(|cands| {
                        cands.iter().find(|cand| {
                            if let Some(sp) = ship_polity.as_deref() {
                                if crate::v2::military::polities_at_war(
                                    world,
                                    sp,
                                    &cand.owner_polity,
                                ) {
                                    return false;
                                }
                                if sp == cand.owner_polity && cand.in_revolt {
                                    return false;
                                }
                            }
                            true
                        })
                    });

                if let Some(best_cand) = best_cand_opt {
                    let best_planet_id = best_cand.planet_id.clone();
                    let best_cap = planet_berth_caps
                        .get(&best_planet_id)
                        .copied()
                        .unwrap_or(cfg.starport_base_daily_cap_milli);
                    let should_skip_for_fief_reserve =
                        if planet_exhausted_today.contains(&best_planet_id) {
                            true
                        } else {
                            let cur_food = world
                                .assets
                                .space_cities
                                .get(&ship_id)
                                .map(|c| c.supply_hold.food_days_milli)
                                .unwrap_or(Milli::ZERO);
                            let ample_days = cur_food.raw()
                                >= needs
                                    .food_milli
                                    .raw()
                                    .saturating_mul(cfg.fief_skip_ample_days);
                            match owner_acc.as_ref() {
                                Some(acc @ AccountId::NobleHouse(hid)) => {
                                    let bal = world.ledger.balance(acc);
                                    let is_fief_garrison =
                                        world.governance.houses.contains_key(hid);
                                    let is_voyager =
                                        world.governance.voyager_book.charters.contains_key(hid);
                                    (is_fief_garrison
                                        && ample_days
                                        && bal <= Milli::from_int(cfg.fief_garrison_cash_floor_cr))
                                        || (is_voyager
                                            && ample_days
                                            && bal <= Milli::from_int(cfg.voyager_cash_floor_cr))
                                }
                                Some(acc @ AccountId::NpcEco(nid)) if nid.starts_with("nomad:") => {
                                    ample_days
                                        && world.ledger.balance(acc)
                                            <= Milli::from_int(cfg.nomad_cash_floor_cr)
                                }
                                Some(acc @ AccountId::Polity(pid)) => {
                                    let is_ai = world.polities.get(pid).is_some_and(|p| {
                                        matches!(
                                            p.controller,
                                            crate::v2::types::ControllerKind::Ai { .. }
                                        )
                                    });
                                    is_ai
                                        && ample_days
                                        && world.ledger.balance(acc)
                                            <= Milli::from_int(cfg.ai_polity_cash_floor_cr)
                                }
                                // --- [p3-blindbox-century] Unsold market hulls hold no payer account and skip port-call billing ---
                                None => true,
                                _ => false,
                            }
                        };

                    if !should_skip_for_fief_reserve {
                        let rec = execute_ship_port_call_resupply_inner(
                            world,
                            &ship_id,
                            &best_planet_id,
                            &mut planet_daily_berth_used,
                            Some(needs),
                            Some(PrecheckedPortPlanet {
                                planet_name: &best_cand.planet_name,
                                planet_system_id: &port_sys,
                                owner_polity: &best_cand.owner_polity,
                                starport_cap: Milli(best_cand.cap_raw),
                                food_floor: best_cand.food_floor,
                                cg_floor: best_cand.cg_floor,
                                owner_acc: owner_acc.as_ref(),
                                ship_polity: ship_polity.as_deref(),
                            }),
                            cfg,
                            mkt_cfg,
                        )?;
                        let used_now = planet_daily_berth_used
                            .get(&best_planet_id)
                            .map_or(0, |m| m.raw());
                        if used_now >= best_cap || rec.starport_bottlenecked {
                            planet_exhausted_today.insert(best_planet_id.clone());
                        }
                    }

                    // Docked `StarCommercialPromenade` visitor revenue (`Households -> shipfirm -> ShipOwner` rent!)
                    if has_promenade {
                        settle_docked_promenade_day(world, &ship_id, &best_planet_id, cfg)?;
                    }
                }

                // B. Onboard `ShipboardArmsFactory`, `HeavyOreSolarRefinery`, and
                //    Capital/Titan `ShipboardComponentWorkshop` Fabrication & Repairs
                if has_arms_or_refi {
                    step_onboard_factories_and_repairs_day(
                        world,
                        &ship_id,
                        false,
                        Some(needs),
                        cfg,
                    )?;
                }
                if has_workshop {
                    step_onboard_component_workshop_day_with_params(world, &ship_id, cfg)?;
                }

                // C. Daily `supply_hold` Consumption (Strictly Isolated from `trade_cargo_hold`!)
                ship_notes.clear();
                apply_ship_daily_supply_consumption(
                    world,
                    &ship_id,
                    false,
                    needs,
                    cfg,
                    &mut ship_notes,
                );
                for (seq, note) in ship_notes.drain(..).enumerate() {
                    out_notes.push((ship_id.clone(), seq as u32, note));
                }

                if let Some(postings_out) = capture_postings.as_deref_mut() {
                    let added = world.ledger.tx_count.saturating_sub(tx_before) as usize;
                    if added > 0 {
                        let start = world.ledger.recent_postings.len().saturating_sub(added);
                        for (seq, p) in world.ledger.recent_postings.iter().skip(start).enumerate()
                        {
                            postings_out.push((ship_id.clone(), seq as u32, p.clone()));
                        }
                    }
                }
            }
        }
    }

    Ok(())
}

/// Pure-Rust daily tick for all `ShipSpaceCityState`s (`0` Lua crossings, `0` floats, `100%` SFC conserved):
/// 1. Reconciles active ships & liquidates/closes destroyed `shipfirm:<ship_id>` accounts (SFC I4).
/// 2. Fast sequential grouping pass (`O(active space-city ships)`) that:
///    - extracts zero-account pure-local ships (`FastDocked`, pure-supply `UnderwayDeepSpace`,
///      and pure-supply `DockedNoPortSupplyOnly`) directly into `independent_ships`, and
///    - runs a deterministic Union-Find over touched polities / external accounts so both
///      isolated single polities AND cross-polity TradePact coalitions become disjoint
///      connected components (`component_groups`), leaving `serial_ships` empty in normal play.
/// 3. Packs `[Components (heaviest first)..., IndependentChunks (<= 6 evenly sized chunks)...]`
///    into ONE SINGLE `work_units.par_iter().with_max_len(1)` (or runs directly when `< 2` units),
///    followed by deterministic sorted `(component_key, PolityId, ShipId, seq)` commit &
///    posting/note merge (`1T == 6T` bit-exact).
pub fn step_space_city_day(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    step_space_city_day_inner(world, true)
}

#[derive(Clone, Copy)]
struct BorrowedShipRef<'a> {
    ship_id: &'a str,
    ship_ordinal: usize,
    city_ordinal: usize,
    ship: &'a ShipInstance,
    city: &'a ShipSpaceCityState,
    cohorts: Option<&'a [ship_cohorts::ShipOriginCohort]>,
}

enum BorrowedIndependentTask<'a> {
    FastDocked(BorrowedShipRef<'a>),
    UnderwaySupplyOnly(BorrowedShipRef<'a>),
    DockedNoPortSupplyOnly {
        entry: BorrowedShipRef<'a>,
        port_sys: &'a str,
    },
}

#[cfg(test)]
#[allow(dead_code)]
#[derive(Debug, Clone)]
enum IndependentShipTask {
    FastDocked(ShipId),
    UnderwaySupplyOnly(ShipId),
    DockedNoPortSupplyOnly {
        ship_id: ShipId,
        port_sys: SystemId,
    },
}

struct IndependentChunkDelta {
    chunk_idx: usize,
    space_city_patches: Vec<(usize, SpaceCityPatch)>,
    ship_updates: Vec<(usize, ShipDayState)>,
    notes: Vec<(ShipId, u32, String)>,
}

enum SpaceCityWorkUnit<'a> {
    Component {
        key: &'a str,
        ships: Vec<BorrowedShipRef<'a>>,
    },
    IndependentChunk {
        chunk_idx: usize,
        tasks: Vec<BorrowedIndependentTask<'a>>,
    },
}

enum SpaceCityWorkDelta {
    Component(ComponentSpaceCityDelta),
    Independent(IndependentChunkDelta),
}

fn run_independent_chunk<'a>(
    world: &'a WorldV2,
    chunk_idx: usize,
    tasks: &[BorrowedIndependentTask<'a>],
    cfg: &SpaceCityDailyParams,
) -> IndependentChunkDelta {
    let mut space_city_patches = Vec::with_capacity(tasks.len());
    let mut ship_updates = Vec::new();
    let mut notes = Vec::new();
    let mut ship_notes = Vec::new();

    for task in tasks {
        match task {
            BorrowedIndependentTask::FastDocked(entry) => {
                let needs = compute_ship_daily_supply_needs_for_refs(
                    world,
                    entry.ship_id,
                    entry.ship,
                    entry.city,
                    entry.cohorts,
                    false,
                    cfg,
                );
                if needs.total_persons > 0 {
                    let base_city = entry.city;
                    let food = (base_city.supply_hold.food_days_milli - needs.food_milli)
                        .max(Milli::ZERO);
                    let cg = (base_city.supply_hold.consumer_goods_milli
                        - needs.consumer_goods_milli)
                        .max(Milli::ZERO);
                    let prop = (base_city.supply_hold.propellant_milli - needs.propellant_milli)
                        .max(Milli::ZERO);
                    let spares = (base_city.supply_hold.repair_spares_milli
                        - needs.repair_spares_milli)
                        .max(Milli::ZERO);
                    let morale_bp = base_city
                        .morale_bp
                        .saturating_add(cfg.morale_daily_gain_bp)
                        .min(10_000);
                    space_city_patches.push((
                        entry.city_ordinal,
                        SpaceCityPatch::FastSupplyAndMorale {
                            food,
                            cg,
                            prop,
                            spares,
                            morale_bp,
                        },
                    ));
                }
            }
            BorrowedIndependentTask::UnderwaySupplyOnly(entry) => {
                let ship = entry.ship;
                let base_city = entry.city;
                let needs = compute_ship_daily_supply_needs_for_refs(
                    world,
                    entry.ship_id,
                    ship,
                    base_city,
                    entry.cohorts,
                    true,
                    cfg,
                );
                if needs.total_persons <= 0 {
                    continue;
                }
                let mut sh_state = ShipDayState::from_ship(ship);
                let needs_emergency_draw = base_city.resupply_policy
                    == ResupplyPolicy::EmergencyCargoDraw
                    && base_city.supply_hold.food_days_milli.raw()
                        < needs
                            .food_milli
                            .raw()
                            .saturating_mul(cfg.emergency_draw_trigger_days);
                ship_notes.clear();
                if !needs_emergency_draw {
                    let mut scalars = SupplyConsumeScalars::from_city(base_city);
                    apply_supply_consumption_scalars(
                        world.clock.day,
                        &ship.name,
                        ship.specs.delta_v_milli,
                        true,
                        needs,
                        cfg,
                        &mut scalars,
                        Some(&mut sh_state),
                        &mut ship_notes,
                    );
                    space_city_patches.push((
                        entry.city_ordinal,
                        SpaceCityPatch::SupplyConsume {
                            last_seen_system_id: None,
                            food: scalars.food,
                            cg: scalars.cg,
                            prop: scalars.prop,
                            spares: scalars.spares,
                            morale_bp: scalars.morale_bp,
                        },
                    ));
                } else {
                    let mut city = base_city.clone();
                    apply_ship_daily_supply_consumption_on_state(
                        world.clock.day,
                        &ship.name,
                        ship.specs.delta_v_milli,
                        true,
                        needs,
                        cfg,
                        &mut city,
                        Some(&mut sh_state),
                        &mut ship_notes,
                    );
                    space_city_patches
                        .push((entry.city_ordinal, SpaceCityPatch::Full(Box::new(city))));
                }
                if sh_state.dirty {
                    ship_updates.push((entry.ship_ordinal, sh_state));
                }
                for (seq, note) in ship_notes.drain(..).enumerate() {
                    notes.push((entry.ship_id.to_string(), seq as u32, note));
                }
            }
            BorrowedIndependentTask::DockedNoPortSupplyOnly { entry, port_sys } => {
                let ship = entry.ship;
                let base_city = entry.city;
                let needs = compute_ship_daily_supply_needs_for_refs(
                    world,
                    entry.ship_id,
                    ship,
                    base_city,
                    entry.cohorts,
                    false,
                    cfg,
                );
                let last_seen_update = if base_city.last_seen_system_id.as_deref() != Some(*port_sys)
                {
                    Some((*port_sys).to_string())
                } else {
                    None
                };
                let needs_emergency_draw = needs.total_persons > 0
                    && base_city.resupply_policy == ResupplyPolicy::EmergencyCargoDraw
                    && base_city.supply_hold.food_days_milli.raw()
                        < needs
                            .food_milli
                            .raw()
                            .saturating_mul(cfg.emergency_draw_trigger_days);
                if !needs_emergency_draw {
                    if needs.total_persons > 0 {
                        let mut sh_state = ShipDayState::from_ship(ship);
                        let mut scalars = SupplyConsumeScalars::from_city(base_city);
                        ship_notes.clear();
                        apply_supply_consumption_scalars(
                            world.clock.day,
                            &ship.name,
                            ship.specs.delta_v_milli,
                            false,
                            needs,
                            cfg,
                            &mut scalars,
                            Some(&mut sh_state),
                            &mut ship_notes,
                        );
                        if sh_state.dirty {
                            ship_updates.push((entry.ship_ordinal, sh_state));
                        }
                        for (seq, note) in ship_notes.drain(..).enumerate() {
                            notes.push((entry.ship_id.to_string(), seq as u32, note));
                        }
                        space_city_patches.push((
                            entry.city_ordinal,
                            SpaceCityPatch::SupplyConsume {
                                last_seen_system_id: last_seen_update,
                                food: scalars.food,
                                cg: scalars.cg,
                                prop: scalars.prop,
                                spares: scalars.spares,
                                morale_bp: scalars.morale_bp,
                            },
                        ));
                    } else if let Some(new_sys) = last_seen_update {
                        space_city_patches.push((
                            entry.city_ordinal,
                            SpaceCityPatch::SupplyConsume {
                                last_seen_system_id: Some(new_sys),
                                food: base_city.supply_hold.food_days_milli,
                                cg: base_city.supply_hold.consumer_goods_milli,
                                prop: base_city.supply_hold.propellant_milli,
                                spares: base_city.supply_hold.repair_spares_milli,
                                morale_bp: base_city.morale_bp,
                            },
                        ));
                    }
                } else {
                    let mut sh_state = ShipDayState::from_ship(ship);
                    let mut city = base_city.clone();
                    if let Some(new_sys) = last_seen_update {
                        city.last_seen_system_id = Some(new_sys);
                    }
                    ship_notes.clear();
                    apply_ship_daily_supply_consumption_on_state(
                        world.clock.day,
                        &ship.name,
                        ship.specs.delta_v_milli,
                        false,
                        needs,
                        cfg,
                        &mut city,
                        Some(&mut sh_state),
                        &mut ship_notes,
                    );
                    if sh_state.dirty {
                        ship_updates.push((entry.ship_ordinal, sh_state));
                    }
                    for (seq, note) in ship_notes.drain(..).enumerate() {
                        notes.push((entry.ship_id.to_string(), seq as u32, note));
                    }
                    space_city_patches
                        .push((entry.city_ordinal, SpaceCityPatch::Full(Box::new(city))));
                }
            }
        }
    }

    IndependentChunkDelta {
        chunk_idx,
        space_city_patches,
        ship_updates,
        notes,
    }
}

fn run_space_city_work_unit<'a>(
    world: &'a WorldV2,
    unit: &SpaceCityWorkUnit<'a>,
    cfg: &SpaceCityDailyParams,
    mkt_cfg: &MarketBakedConfig,
) -> Result<SpaceCityWorkDelta, CoreError> {
    match unit {
        SpaceCityWorkUnit::Component { key, ships } => {
            let delta = sim_component_space_city_day(world, key, ships, cfg, mkt_cfg)?;
            Ok(SpaceCityWorkDelta::Component(delta))
        }
        SpaceCityWorkUnit::IndependentChunk { chunk_idx, tasks } => Ok(
            SpaceCityWorkDelta::Independent(run_independent_chunk(world, *chunk_idx, tasks, cfg)),
        ),
    }
}

#[inline]
fn apply_space_city_patch_in_place(city: &mut ShipSpaceCityState, patch: SpaceCityPatch) {
    match patch {
        SpaceCityPatch::FastSupplyAndMorale {
            food,
            cg,
            prop,
            spares,
            morale_bp,
        } => {
            city.supply_hold.food_days_milli = food;
            city.supply_hold.consumer_goods_milli = cg;
            city.supply_hold.propellant_milli = prop;
            city.supply_hold.repair_spares_milli = spares;
            city.morale_bp = morale_bp;
        }
        SpaceCityPatch::SupplyConsume {
            last_seen_system_id,
            food,
            cg,
            prop,
            spares,
            morale_bp,
        } => {
            if let Some(sys_id) = last_seen_system_id {
                city.last_seen_system_id = Some(sys_id);
            }
            city.supply_hold.food_days_milli = food;
            city.supply_hold.consumer_goods_milli = cg;
            city.supply_hold.propellant_milli = prop;
            city.supply_hold.repair_spares_milli = spares;
            city.morale_bp = morale_bp;
        }
        SpaceCityPatch::Full(new_city) => {
            *city = *new_city;
        }
    }
}

struct SmallUnionFind {
    parent: Vec<usize>,
}

impl SmallUnionFind {
    fn new() -> Self {
        Self { parent: Vec::new() }
    }

    fn make_set(&mut self) -> usize {
        let id = self.parent.len();
        self.parent.push(id);
        id
    }

    fn find(&mut self, mut x: usize) -> usize {
        let mut root = x;
        while self.parent[root] != root {
            root = self.parent[root];
        }
        while self.parent[x] != root {
            let next = self.parent[x];
            self.parent[x] = root;
            x = next;
        }
        root
    }

    fn union(&mut self, a: usize, b: usize) -> usize {
        let ra = self.find(a);
        let rb = self.find(b);
        if ra == rb {
            return ra;
        }
        if ra < rb {
            self.parent[rb] = ra;
            ra
        } else {
            self.parent[ra] = rb;
            rb
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum UfNode<'a> {
    Polity(&'a str),
    ExtNobleHouse(&'a str),
    ExtCorp(&'a str),
    ExtNpcEco(&'a str),
}

struct OpenPortPlanetRef<'a> {
    planet_id: &'a str,
    owner_polity: &'a str,
    in_revolt: bool,
    cap_raw: i64,
    fief_house_id: Option<&'a str>,
}

struct BorrowedComponentGroup<'a> {
    key: &'a str,
    #[cfg(test)]
    polities: BTreeSet<PolityId>,
    ships: Vec<BorrowedShipRef<'a>>,
}

struct BorrowedSpaceCityDayGrouping<'a> {
    component_groups: Vec<BorrowedComponentGroup<'a>>,
    independent_ships: Vec<BorrowedIndependentTask<'a>>,
    serial_ships: Vec<ShipId>,
}

#[cfg(test)]
struct SpaceCityComponentGroup {
    #[allow(dead_code)]
    key: ShipId,
    polities: BTreeSet<PolityId>,
    ship_ids: Vec<ShipId>,
}

#[cfg(test)]
struct SpaceCityDayGrouping {
    component_groups: Vec<SpaceCityComponentGroup>,
    independent_ships: Vec<IndependentShipTask>,
    serial_ships: Vec<ShipId>,
}

#[inline]
fn ship_affiliated_polity_str<'a>(world: &'a WorldV2, ship: &'a ShipInstance) -> Option<&'a str> {
    match &ship.owner {
        OwnerId::Polity(pid) => Some(pid.as_str()),
        OwnerId::Corp(cid) => world.corps.get(cid).map(|c| c.host_polity_id.as_str()),
        OwnerId::NobleHouse(hid) => world
            .governance
            .houses
            .get(hid)
            .map(|h| h.polity_id.as_str())
            .or(Some(world.player_polity_id.as_str())),
        OwnerId::NpcEco(_) | OwnerId::Market(_) | OwnerId::InternationalMarket => None,
    }
}

fn lookup_firm_polity<'a>(
    world: &'a WorldV2,
    cache: &mut Option<BTreeMap<&'a str, &'a str>>,
    id: &str,
) -> Option<&'a str> {
    let map = cache.get_or_insert_with(|| {
        let mut m = BTreeMap::new();
        for pl in world.galaxy.planets.values() {
            if pl.stage == ColonizationStage::Operational {
                if let Some(pp) = pl.owner_polity.as_deref() {
                    for firm in pl.dev.firms.values() {
                        m.insert(firm.id.as_str(), pp);
                    }
                }
            }
        }
        m
    });
    map.get(id).copied()
}

#[inline]
fn house_uf_node<'a>(world: &'a WorldV2, hid: &'a str) -> UfNode<'a> {
    match world.governance.houses.get(hid) {
        Some(h) => UfNode::Polity(h.polity_id.as_str()),
        None => UfNode::ExtNobleHouse(hid),
    }
}

#[inline]
fn corp_uf_node<'a>(world: &'a WorldV2, cid: &'a str) -> UfNode<'a> {
    match world.corps.get(cid) {
        Some(c) => UfNode::Polity(c.host_polity_id.as_str()),
        None => UfNode::ExtCorp(cid),
    }
}

#[inline]
fn npc_eco_uf_node<'a>(
    world: &'a WorldV2,
    firm_to_polity: &mut Option<BTreeMap<&'a str, &'a str>>,
    nid: &'a str,
) -> Option<UfNode<'a>> {
    if nid.starts_with("shipfirm:") {
        return None;
    }
    if let Some(pid) = nid.strip_prefix("carrier:") {
        if world.polities.contains_key(pid) {
            return Some(UfNode::Polity(pid));
        }
        return Some(UfNode::ExtNpcEco(nid));
    }
    if nid.starts_with("nomad:") {
        return Some(UfNode::ExtNpcEco(nid));
    }
    if let Some(pp) = lookup_firm_polity(world, firm_to_polity, nid) {
        return Some(UfNode::Polity(pp));
    }
    Some(UfNode::ExtNpcEco(nid))
}

#[inline]
fn intern_uf_node<'a>(
    node_to_id: &mut BTreeMap<UfNode<'a>, usize>,
    uf: &mut SmallUnionFind,
    node: UfNode<'a>,
) -> usize {
    if let Some(&id) = node_to_id.get(&node) {
        id
    } else {
        let id = uf.make_set();
        node_to_id.insert(node, id);
        id
    }
}

/// Precompute open habitable operational port candidates for `sys_id` ONCE per docked system,
/// ordered identically to `precheck_port_system` (`cap_raw DESC, planet_id ASC`).
fn collect_open_port_planets_for_system<'a>(
    world: &'a WorldV2,
    sys_id: &str,
    active_battle_systems: &BTreeSet<&str>,
    cfg: &SpaceCityDailyParams,
) -> Vec<OpenPortPlanetRef<'a>> {
    let Some(sys) = world.galaxy.systems.get(sys_id) else {
        return Vec::new();
    };
    if sys.blockaded_days > 0 || active_battle_systems.contains(sys_id) {
        return Vec::new();
    }
    let mut seen_planets: BTreeSet<&str> = BTreeSet::new();
    let mut cands: Vec<OpenPortPlanetRef<'a>> = Vec::new();
    for pid in &sys.planet_ids {
        if !seen_planets.insert(pid.as_str()) {
            continue;
        }
        let Some(pl) = world.galaxy.planets.get(pid) else {
            continue;
        };
        if !pl.habitable || pl.stage != ColonizationStage::Operational {
            continue;
        }
        let Some(owner_polity) = pl.owner_polity.as_deref() else {
            continue;
        };
        if sys
            .occupied_by
            .as_deref()
            .is_some_and(|occ| occ != owner_polity)
        {
            continue;
        }
        let cap_raw = compute_planet_starport_daily_throughput_cap_with_params(cfg, pl).raw();
        let (in_revolt, fief_house_id) =
            match world.governance.planets.get(pid).map(|g| &g.governance) {
                Some(PlanetGovernance::Revolt { house_id, .. }) => (true, Some(house_id.as_str())),
                Some(PlanetGovernance::FeudalFief { house_id, .. }) => {
                    (false, Some(house_id.as_str()))
                }
                _ => (false, None),
            };
        cands.push(OpenPortPlanetRef {
            planet_id: pl.id.as_str(),
            owner_polity,
            in_revolt,
            cap_raw,
            fief_house_id,
        });
    }
    cands.sort_by(|a, b| {
        b.cap_raw
            .cmp(&a.cap_raw)
            .then_with(|| a.planet_id.cmp(b.planet_id))
    });
    cands
}

/// Fast zero-clone borrowed sequential grouping pass (`O(active space-city ships + docked systems)`):
/// 1. Pre-indexes in-transit fleets, house-owned fleets, in-transit corp convoys, and active war pairs
///    ONCE so the per-ship lockstep loop performs ZERO `world.polities`/`fleets`/`corps` B-tree lookups.
/// 2. Optionally verifies clean reconciliation (`abort_on_reconcile_mismatch == true`) in the exact
///    same single lockstep walk over `ships` + `space_cities` + `ship_cohorts` (cutting clean-day
///    full-fleet scans in half!).
/// 3. Extracts zero-account pure-local ships (`FastDocked`, pure-supply `UnderwayDeepSpace`,
///    and pure-supply `DockedNoPortSupplyOnly`) directly into `independent_ships` carrying direct
///    `(&ShipInstance, &ShipSpaceCityState, Option<&[ShipOriginCohort]>, ship_ordinal, city_ordinal)`.
/// 4. Runs a tiny deterministic Union-Find over touched polities/external accounts for the remaining
///    account/port/factory/workshop ships so isolated polities, TradePact coalitions, and Nomad
///    clusters form disjoint parallel connected components (`component_groups`), routing only exotic
///    unsupported edge cases into `serial_ships`.
fn try_group_space_city_ships_for_day_borrowed<'a>(
    world: &'a WorldV2,
    cfg: &SpaceCityDailyParams,
    abort_on_reconcile_mismatch: bool,
) -> Result<BorrowedSpaceCityDayGrouping<'a>, ()> {
    let mut firm_to_polity: Option<BTreeMap<&'a str, &'a str>> = None;
    let active_battle_systems: BTreeSet<&'a str> = if world.battles.is_empty() {
        BTreeSet::new()
    } else {
        world
            .battles
            .iter()
            .map(|b| b.system_id.as_str())
            .collect()
    };

    // Pre-index in-transit fleets, private house fleets, and active wars ONCE in sorted order.
    let mut in_transit_fleets: Vec<(&'a str, &'a str)> = Vec::new();
    let mut house_fleets: Vec<((&'a str, &'a str), &'a str)> = Vec::new();
    let mut polity_war_pairs: Vec<(&'a str, &'a str)> = Vec::new();
    for (pid, pol) in &world.polities {
        let p = pid.as_str();
        for (fid, flt) in &pol.fleets {
            let f = fid.as_str();
            if flt.travel_days_left > 0 && !flt.route.is_empty() {
                in_transit_fleets.push((p, f));
            }
            if let Some(hid) = flt.owner_house.as_deref() {
                house_fleets.push(((p, f), hid));
            }
        }
        for (other, dip) in &pol.diplomacy {
            if matches!(dip, DiplomaticState::War { .. }) {
                let o = other.as_str();
                if p != o {
                    polity_war_pairs.push((p, o));
                    polity_war_pairs.push((o, p));
                }
            }
        }
    }
    if !polity_war_pairs.is_empty() {
        polity_war_pairs.sort_unstable();
        polity_war_pairs.dedup();
    }

    let mut in_transit_convoy_ships: Vec<(&'a str, &'a str)> = Vec::new();
    for (cid, corp) in &world.corps {
        let c = cid.as_str();
        for cv in &corp.convoys {
            if cv.days_left > 0 {
                if let Some(sid) = cv.ship_id.as_deref() {
                    in_transit_convoy_ships.push((c, sid));
                }
            }
        }
    }
    if !in_transit_convoy_ships.is_empty() {
        in_transit_convoy_ships.sort_unstable();
    }

    let mut sys_open_planets: BTreeMap<&'a str, Vec<OpenPortPlanetRef<'a>>> = BTreeMap::new();
    let mut uf = SmallUnionFind::new();
    let mut node_to_id: BTreeMap<UfNode<'a>, usize> = BTreeMap::new();
    let mut component_ship_entries: Vec<(BorrowedShipRef<'a>, usize)> = Vec::new();
    let mut force_serial_ids: Vec<usize> = Vec::new();
    let mut direct_serial_ships: Vec<ShipId> = Vec::new();
    let mut independent_ships: Vec<BorrowedIndependentTask<'a>> = Vec::new();

    // Lockstep three-pointer walk over sorted `ships`, `space_cities`, and `ship_cohorts`
    // (zero per-ship `BTreeMap::get` lookups for `space_cities` or `ship_cohorts`!).
    let mut ship_it = world.assets.ships.iter().peekable();
    let mut city_it = world.assets.space_cities.iter().peekable();
    let mut cohort_it = world.assets.ship_cohorts.iter().peekable();
    let mut ship_ordinal: usize = 0;
    let mut city_ordinal: usize = 0;

    while let (Some(&(sid, sh)), Some(&(csid, ct))) = (ship_it.peek(), city_it.peek()) {
        match sid.cmp(csid) {
            std::cmp::Ordering::Less => {
                if abort_on_reconcile_mismatch
                    && !crate::v2::wild_factions::is_non_civilized_owner(&sh.owner)
                {
                    return Err(());
                }
                ship_it.next();
                ship_ordinal += 1;
                continue;
            }
            std::cmp::Ordering::Greater => {
                if abort_on_reconcile_mismatch {
                    return Err(());
                }
                city_it.next();
                city_ordinal += 1;
                continue;
            }
            std::cmp::Ordering::Equal => {
                let cur_ship_ord = ship_ordinal;
                let cur_city_ord = city_ordinal;
                ship_it.next();
                city_it.next();
                ship_ordinal += 1;
                city_ordinal += 1;

                if crate::v2::wild_factions::is_non_civilized_owner(&sh.owner) {
                    continue;
                }
                let firms_empty = ct.firms.is_empty();
                let cohorts_opt =
                    advance_btree_iter_to(&mut cohort_it, sid.as_str()).map(Vec::as_slice);
                let has_cohorts = cohorts_opt.is_some_and(|v| !v.is_empty());
                if firms_empty && sh.crew_assigned == 0 && !has_cohorts {
                    continue;
                }

                let entry = BorrowedShipRef {
                    ship_id: sid.as_str(),
                    ship_ordinal: cur_ship_ord,
                    city_ordinal: cur_city_ord,
                    ship: sh,
                    city: ct,
                    cohorts: cohorts_opt,
                };

                // Fast pre-indexed `active_port_system` equivalent (zero `polities`/`fleets`/`corps` lookups).
                let port_sys_opt: Option<&'a str> = match &sh.location {
                    LocationId::System(s) | LocationId::Depot(s) => {
                        let sys_s = s.as_str();
                        let fleet_mid_hop = match (&sh.owner, sh.fleet_id.as_deref()) {
                            (OwnerId::Polity(pid), Some(fid))
                                if !in_transit_fleets.is_empty()
                                    && ct.last_seen_system_id.as_deref() == Some(sys_s) =>
                            {
                                in_transit_fleets
                                    .binary_search(&(pid.as_str(), fid))
                                    .is_ok()
                            }
                            _ => false,
                        };
                        if fleet_mid_hop {
                            None
                        } else {
                            let convoy_mid_hop = match &sh.owner {
                                OwnerId::Corp(cid) if !in_transit_convoy_ships.is_empty() => {
                                    in_transit_convoy_ships
                                        .binary_search(&(cid.as_str(), sid.as_str()))
                                        .is_ok()
                                }
                                _ => false,
                            };
                            if convoy_mid_hop {
                                None
                            } else {
                                Some(sys_s)
                            }
                        }
                    }
                    LocationId::InTransit { .. } | LocationId::TradeGate => None,
                };

                if is_fast_docked_well_stocked_with_cohorts(
                    sh,
                    ct,
                    firms_empty,
                    cohorts_opt,
                    port_sys_opt.is_some(),
                    cfg,
                ) {
                    independent_ships.push(BorrowedIndependentTask::FastDocked(entry));
                    continue;
                }

                let has_arms_or_refi = !firms_empty
                    && ct.onboard_factory_mode != OnboardFactoryMode::Standby
                    && (ct
                        .firms
                        .get(&ShipboardFirmKind::ShipboardArmsFactory)
                        .is_some_and(|f| f.fitted_cells > 0)
                        || ct
                            .firms
                            .get(&ShipboardFirmKind::HeavyOreSolarRefinery)
                            .is_some_and(|f| f.fitted_cells > 0));
                let has_workshop = sh.hp_milli > 0
                    && sh.specs.hull_class == crate::v2::types::HullClass::Battleship
                    && ct.workshop_enabled
                    && ct.onboard_factory_mode != OnboardFactoryMode::Standby
                    && {
                        let (_, intact_cells, daily_fab) =
                            inspect_ship_component_workshop_capacity_with_params(
                                world,
                                sid.as_str(),
                                cfg,
                            );
                        intact_cells > 0 && daily_fab > 0
                    };

                if port_sys_opt.is_none() && !has_arms_or_refi && !has_workshop {
                    independent_ships.push(BorrowedIndependentTask::UnderwaySupplyOnly(entry));
                    continue;
                }

                // Resolve owner polity & primary UF node ONCE per docked/component ship.
                let mut cached_corp_host: Option<Option<&'a str>> = None;
                let mut cached_house_pol: Option<Option<&'a str>> = None;
                let ship_pol: Option<&'a str> = match &sh.owner {
                    OwnerId::Polity(pid) => Some(pid.as_str()),
                    OwnerId::Corp(cid) => {
                        let h = world.corps.get(cid).map(|c| c.host_polity_id.as_str());
                        cached_corp_host = Some(h);
                        h
                    }
                    OwnerId::NobleHouse(hid) => {
                        let p = world
                            .governance
                            .houses
                            .get(hid)
                            .map(|h| h.polity_id.as_str());
                        cached_house_pol = Some(p);
                        p.or(Some(world.player_polity_id.as_str()))
                    }
                    OwnerId::NpcEco(_) | OwnerId::Market(_) | OwnerId::InternationalMarket => None,
                };

                let mut best_port_polity: Option<&'a str> = None;
                let mut best_port_fief_house: Option<&'a str> = None;

                if let Some(port_sys) = port_sys_opt {
                    let open_cands = sys_open_planets.entry(port_sys).or_insert_with(|| {
                        collect_open_port_planets_for_system(
                            world,
                            port_sys,
                            &active_battle_systems,
                            cfg,
                        )
                    });
                    let best_cand = open_cands.iter().find(|cand| {
                        if let Some(sp) = ship_pol {
                            if sp == cand.owner_polity {
                                if cand.in_revolt {
                                    return false;
                                }
                            } else if !polity_war_pairs.is_empty()
                                && polity_war_pairs
                                    .binary_search(&(sp, cand.owner_polity))
                                    .is_ok()
                            {
                                return false;
                            }
                        }
                        true
                    });

                    let owner_acc_is_none = matches!(
                        &sh.owner,
                        OwnerId::Market(_) | OwnerId::InternationalMarket
                    );
                    if !has_arms_or_refi
                        && !has_workshop
                        && (best_cand.is_none() || owner_acc_is_none)
                    {
                        independent_ships.push(
                            BorrowedIndependentTask::DockedNoPortSupplyOnly {
                                entry,
                                port_sys,
                            },
                        );
                        continue;
                    }

                    if let Some(cand) = best_cand {
                        if !owner_acc_is_none {
                            best_port_polity = Some(cand.owner_polity);
                            best_port_fief_house = cand.fief_house_id;
                        }
                    }
                }

                // Union all shared resource domains touched by this component ship:
                // owning stock/account domain, fleet private house (if any), and docked port polity/fief.
                let mut touched: [Option<UfNode<'a>>; 4] = [None, None, None, None];
                let mut touched_len: usize = 0;
                let mut is_exotic = false;

                match &sh.owner {
                    OwnerId::Polity(pid) => {
                        touched[touched_len] = Some(UfNode::Polity(pid.as_str()));
                        touched_len += 1;
                        if let Some(fid) = sh.fleet_id.as_deref() {
                            if !house_fleets.is_empty() {
                                if let Ok(pos) = house_fleets
                                    .binary_search_by_key(&(pid.as_str(), fid), |&(k, _)| k)
                                {
                                    let hid = house_fleets[pos].1;
                                    let h_node = house_uf_node(world, hid);
                                    if touched[0].as_ref() != Some(&h_node) {
                                        touched[touched_len] = Some(h_node);
                                        touched_len += 1;
                                    }
                                }
                            }
                        }
                    }
                    OwnerId::NobleHouse(hid) => {
                        let node = match cached_house_pol {
                            Some(Some(pp)) => UfNode::Polity(pp),
                            Some(None) => UfNode::ExtNobleHouse(hid.as_str()),
                            None => house_uf_node(world, hid.as_str()),
                        };
                        touched[touched_len] = Some(node);
                        touched_len += 1;
                    }
                    OwnerId::Corp(cid) => {
                        let node = match cached_corp_host {
                            Some(Some(hp)) => UfNode::Polity(hp),
                            Some(None) => UfNode::ExtCorp(cid.as_str()),
                            None => corp_uf_node(world, cid.as_str()),
                        };
                        touched[touched_len] = Some(node);
                        touched_len += 1;
                    }
                    OwnerId::NpcEco(nid) => {
                        if let Some(n) = npc_eco_uf_node(world, &mut firm_to_polity, nid.as_str()) {
                            touched[touched_len] = Some(n);
                            touched_len += 1;
                        } else {
                            is_exotic = true;
                        }
                    }
                    OwnerId::Market(pid) => {
                        touched[touched_len] = Some(UfNode::Polity(pid.as_str()));
                        touched_len += 1;
                    }
                    OwnerId::InternationalMarket => {
                        is_exotic = true;
                    }
                }

                if let Some(pp) = best_port_polity {
                    touched[touched_len] = Some(UfNode::Polity(pp));
                    touched_len += 1;
                }
                if let Some(fhid) = best_port_fief_house {
                    touched[touched_len] = Some(house_uf_node(world, fhid));
                    touched_len += 1;
                }

                if touched_len == 0 {
                    direct_serial_ships.push(sid.clone());
                    continue;
                }

                let mut primary_id =
                    intern_uf_node(&mut node_to_id, &mut uf, touched[0].take().unwrap());
                for slot in touched.iter_mut().take(touched_len).skip(1) {
                    if let Some(node) = slot.take() {
                        let other_id = intern_uf_node(&mut node_to_id, &mut uf, node);
                        primary_id = uf.union(primary_id, other_id);
                    }
                }
                if is_exotic {
                    force_serial_ids.push(primary_id);
                }
                component_ship_entries.push((entry, primary_id));
            }
        }
    }

    if abort_on_reconcile_mismatch {
        if city_it.peek().is_some() {
            return Err(());
        }
        for (_, sh) in ship_it {
            if !crate::v2::wild_factions::is_non_civilized_owner(&sh.owner) {
                return Err(());
            }
        }
    }

    let mut force_serial_roots: BTreeSet<usize> = BTreeSet::new();
    for id in force_serial_ids {
        force_serial_roots.insert(uf.find(id));
    }

    let mut root_to_ships: BTreeMap<usize, Vec<BorrowedShipRef<'a>>> = BTreeMap::new();
    let mut serial_ships: Vec<ShipId> = direct_serial_ships;
    let had_direct_serial = !serial_ships.is_empty();
    let mut added_component_serial = false;

    for (entry, node_id) in component_ship_entries {
        let root = uf.find(node_id);
        if force_serial_roots.contains(&root) {
            serial_ships.push(entry.ship_id.to_string());
            added_component_serial = true;
        } else {
            root_to_ships.entry(root).or_default().push(entry);
        }
    }
    if had_direct_serial && added_component_serial {
        serial_ships.sort();
    }

    #[cfg(test)]
    let mut root_to_polities: BTreeMap<usize, BTreeSet<PolityId>> = {
        let mut m: BTreeMap<usize, BTreeSet<PolityId>> = BTreeMap::new();
        for (node, id) in node_to_id {
            if let UfNode::Polity(pid) = node {
                let root = uf.find(id);
                if root_to_ships.contains_key(&root) {
                    m.entry(root).or_default().insert(pid.to_string());
                }
            }
        }
        m
    };

    let mut component_groups: Vec<BorrowedComponentGroup<'a>> = root_to_ships
        .into_iter()
        .map(|(_root, ships)| {
            let key = ships[0].ship_id;
            #[cfg(test)]
            let polities = root_to_polities.remove(&_root).unwrap_or_default();
            BorrowedComponentGroup {
                key,
                #[cfg(test)]
                polities,
                ships,
            }
        })
        .collect();
    component_groups.sort_by(|a, b| a.key.cmp(b.key));

    Ok(BorrowedSpaceCityDayGrouping {
        component_groups,
        independent_ships,
        serial_ships,
    })
}

#[cfg(test)]
fn group_space_city_ships_for_day(
    world: &WorldV2,
    cfg: &SpaceCityDailyParams,
) -> SpaceCityDayGrouping {
    let borrowed = try_group_space_city_ships_for_day_borrowed(world, cfg, false)
        .expect("non-aborting grouping cannot fail");
    let component_groups = borrowed
        .component_groups
        .into_iter()
        .map(|g| SpaceCityComponentGroup {
            key: g.key.to_string(),
            polities: g.polities,
            ship_ids: g.ships.into_iter().map(|s| s.ship_id.to_string()).collect(),
        })
        .collect();
    let independent_ships = borrowed
        .independent_ships
        .into_iter()
        .map(|t| match t {
            BorrowedIndependentTask::FastDocked(e) => {
                IndependentShipTask::FastDocked(e.ship_id.to_string())
            }
            BorrowedIndependentTask::UnderwaySupplyOnly(e) => {
                IndependentShipTask::UnderwaySupplyOnly(e.ship_id.to_string())
            }
            BorrowedIndependentTask::DockedNoPortSupplyOnly { entry, port_sys } => {
                IndependentShipTask::DockedNoPortSupplyOnly {
                    ship_id: entry.ship_id.to_string(),
                    port_sys: port_sys.to_string(),
                }
            }
        })
        .collect();
    SpaceCityDayGrouping {
        component_groups,
        independent_ships,
        serial_ships: borrowed.serial_ships,
    }
}

fn execute_space_city_grouping<'a>(
    world_ref: &'a WorldV2,
    grouping: BorrowedSpaceCityDayGrouping<'a>,
    cfg: &SpaceCityDailyParams,
    mkt_cfg: &MarketBakedConfig,
) -> Result<(Vec<SpaceCityWorkDelta>, Vec<ShipId>), CoreError> {
    if grouping.component_groups.is_empty() && grouping.independent_ships.is_empty() {
        return Ok((Vec::new(), grouping.serial_ships));
    }

    // -------------------------------------------------------------------------
    // Single Unified Parallel Execution (`daily_pool::daily_par_try_map`)
    // Pack `[Components (heaviest first)..., IndependentChunks (evenly sized)...]`
    // so both TradePact coalitions and all pure-local ships saturate P-cores with ZERO `swtch_pri`!
    // -------------------------------------------------------------------------
    let mut component_groups = grouping.component_groups;
    component_groups.sort_by(|a, b| {
        b.ships
            .len()
            .cmp(&a.ships.len())
            .then_with(|| a.key.cmp(b.key))
    });
    let serial_ships = grouping.serial_ships;

    let n_threads = crate::v2::daily_pool::current_num_threads().max(1);
    let mut work_units: Vec<SpaceCityWorkUnit<'a>> =
        Vec::with_capacity(component_groups.len() + n_threads);
    for comp in component_groups {
        work_units.push(SpaceCityWorkUnit::Component {
            key: comp.key,
            ships: comp.ships,
        });
    }
    if !grouping.independent_ships.is_empty() {
        let chunk_size =
            ((grouping.independent_ships.len() + n_threads - 1) / n_threads).max(16);
        let mut ind_iter = grouping.independent_ships.into_iter();
        let mut chunk_idx = 0usize;
        loop {
            let tasks: Vec<BorrowedIndependentTask<'a>> =
                ind_iter.by_ref().take(chunk_size).collect();
            if tasks.is_empty() {
                break;
            }
            work_units.push(SpaceCityWorkUnit::IndependentChunk { chunk_idx, tasks });
            chunk_idx += 1;
        }
    }

    let raw_deltas: Vec<SpaceCityWorkDelta> = if work_units.len() >= 2 {
        crate::v2::daily_pool::daily_par_try_map(&work_units, |unit| {
            run_space_city_work_unit(world_ref, unit, cfg, mkt_cfg)
        })?
    } else {
        work_units
            .iter()
            .map(|unit| run_space_city_work_unit(world_ref, unit, cfg, mkt_cfg))
            .collect::<Result<Vec<_>, CoreError>>()?
    };

    Ok((raw_deltas, serial_ships))
}

fn step_space_city_day_inner(
    world: &mut WorldV2,
    allow_parallel: bool,
) -> Result<Vec<String>, CoreError> {
    let full_sync_day = (world.clock.day + 1) % DAYS_PER_MONTH_V2 == 0;
    if !allow_parallel || full_sync_day {
        reconcile_space_cities(world);
    }

    let cfg = SpaceCityDailyParams::from_world(world);
    let mkt_cfg = MarketBakedConfig::from_world(world);

    if !allow_parallel {
        let all_ships: Vec<ShipId> = world
            .assets
            .ships
            .iter()
            .filter(|(sid, sh)| {
                !crate::v2::wild_factions::is_non_civilized_owner(&sh.owner)
                    && world.assets.space_cities.contains_key(*sid)
            })
            .map(|(sid, _)| sid.clone())
            .collect();
        let mut tagged_notes = Vec::new();
        run_serial_ship_batch(world, &all_ships, &cfg, &mkt_cfg, &mut tagged_notes, None)?;
        return Ok(tagged_notes.into_iter().map(|(_, _, s)| s).collect());
    }

    let (raw_deltas, serial_ships) = {
        let maybe_fast = if !full_sync_day {
            let world_ref: &WorldV2 = &*world;
            match try_group_space_city_ships_for_day_borrowed(world_ref, &cfg, true) {
                Ok(grouping) => Some(execute_space_city_grouping(
                    world_ref, grouping, &cfg, &mkt_cfg,
                )?),
                Err(()) => None,
            }
        } else {
            None
        };
        if let Some(res) = maybe_fast {
            res
        } else {
            if !full_sync_day {
                reconcile_space_cities(world);
            }
            let world_ref: &WorldV2 = &*world;
            let grouping = try_group_space_city_ships_for_day_borrowed(world_ref, &cfg, false)
                .expect("non-aborting grouping cannot fail");
            execute_space_city_grouping(world_ref, grouping, &cfg, &mkt_cfg)?
        }
    };

    if raw_deltas.is_empty() {
        if serial_ships.is_empty() {
            return Ok(Vec::new());
        }
        let mut tagged_notes = Vec::new();
        run_serial_ship_batch(
            world,
            &serial_ships,
            &cfg,
            &mkt_cfg,
            &mut tagged_notes,
            None,
        )?;
        return Ok(tagged_notes.into_iter().map(|(_, _, s)| s).collect());
    }

    let mut component_deltas: Vec<ComponentSpaceCityDelta> = Vec::new();
    let mut independent_deltas: Vec<IndependentChunkDelta> = Vec::new();
    for d in raw_deltas {
        match d {
            SpaceCityWorkDelta::Component(cd) => component_deltas.push(cd),
            SpaceCityWorkDelta::Independent(id) => independent_deltas.push(id),
        }
    }
    component_deltas.sort_by(|a, b| a.component_key.cmp(&b.component_key));
    independent_deltas.sort_by_key(|d| d.chunk_idx);

    // -------------------------------------------------------------------------
    // Deterministic Bit-Exact Commit (sorted `(component_key, PolityId, ShipId, seq)`)
    // -------------------------------------------------------------------------
    let transfer_components = component_deltas
        .iter()
        .filter(|d| !d.transfers.is_empty())
        .count();
    let has_parallel_transfers = transfer_components > 0;
    let need_posting_merge = has_parallel_transfers && !serial_ships.is_empty();

    let mut par_transfers: Vec<ComponentSpaceCityTransfer> = Vec::new();
    let mut all_notes: Vec<(ShipId, u32, String)> = Vec::new();

    if has_parallel_transfers {
        // Seed `merged_bal_overlay` from the largest component map to minimize BTreeMap insertions.
        let largest_idx = component_deltas
            .iter()
            .enumerate()
            .max_by_key(|(_, d)| d.bal_overlay.len())
            .map(|(i, _)| i)
            .unwrap_or(0);
        let mut merged_bal_overlay: BTreeMap<AccountId, Milli> =
            std::mem::take(&mut component_deltas[largest_idx].bal_overlay);
        for d in &mut component_deltas {
            for (acc, bal) in std::mem::take(&mut d.bal_overlay) {
                let prev = merged_bal_overlay.insert(acc, bal);
                debug_assert!(
                    prev.is_none(),
                    "parallel component space-city bal_overlays must touch disjoint accounts"
                );
            }
            par_transfers.append(&mut d.transfers);
        }
        if transfer_components > 1 {
            par_transfers.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        }

        if !need_posting_merge {
            let par_postings: Vec<(AccountId, AccountId, Milli, &'static str)> =
                std::mem::take(&mut par_transfers)
                    .into_iter()
                    .map(|(_, _, from, to, amount, reason)| (from, to, amount, reason))
                    .collect();
            world
                .ledger
                .apply_prevalidated_overlay_and_postings(merged_bal_overlay, par_postings)?;
        } else {
            // Apply disjoint parallel balance overlay upfront (leaving `tx_count` and `recent_postings`
            // untouched) so `firm_overlays` reads updated firm balances and `serial_ships` runs
            // cleanly before final `(ShipId, seq)` ring-buffer merge.
            world
                .ledger
                .apply_prevalidated_overlay_and_postings(merged_bal_overlay, Vec::new())?;
        }
    }

    let total_city_patches: usize = component_deltas
        .iter()
        .map(|d| d.space_city_patches.len())
        .sum::<usize>()
        + independent_deltas
            .iter()
            .map(|d| d.space_city_patches.len())
            .sum::<usize>();
    let total_ship_updates: usize = component_deltas
        .iter()
        .map(|d| d.ship_updates.len())
        .sum::<usize>()
        + independent_deltas
            .iter()
            .map(|d| d.ship_updates.len())
            .sum::<usize>();
    let mut all_city_patches: Vec<(usize, SpaceCityPatch)> = Vec::with_capacity(total_city_patches);
    let mut all_ship_updates: Vec<(usize, ShipDayState)> = Vec::with_capacity(total_ship_updates);

    for delta in component_deltas {
        for (owner, loc, res_id, take) in delta.stock_removals {
            world
                .assets
                .remove_stock(&owner, &loc, &ItemKey::resource(res_id), None, take)?;
        }

        for ((pl_id, sector), ov) in delta.firm_overlays {
            let new_firm_bal = world.ledger.balance(&AccountId::DomesticFirm(ov.firm_id));
            if let Some(pl) = world.galaxy.planets.get_mut(&pl_id) {
                if let Some(firm) = pl.dev.firms.get_mut(&sector) {
                    for (res_id, next_qty) in ov.inv_overrides {
                        if let Some(slot) = firm.output_inventory.get_mut(res_id) {
                            *slot = next_qty;
                        }
                    }
                    firm.last_sales_volume += ov.sales_add;
                    firm.last_revenue += ov.revenue_add;
                    firm.last_input_cost += ov.cogs_add;
                    firm.cash = new_firm_bal;
                }
            }
        }

        for ((pol_id, firm_id), (qty, rev, cogs)) in delta.pending_sales {
            let sale = world
                .ledger
                .mobilization
                .entry(pol_id)
                .or_default()
                .pending_sales
                .entry(firm_id)
                .or_default();
            sale.0 += qty;
            sale.1 += rev;
            sale.2 += cogs;
        }

        for ((pol_id, res_id), amt) in delta.monthly_demand_add {
            if let Some(dm) = world.markets.domestic.get_mut(&pol_id) {
                *dm.monthly_demand
                    .entry(res_id.to_string())
                    .or_insert(Milli::ZERO) += amt;
            }
        }

        for (pol_id, amt) in delta.polity_tariff_add {
            if amt != Milli::ZERO {
                if let Some(pol) = world.polities.get_mut(&pol_id) {
                    pol.current_month_tariff_acc += amt;
                }
            }
        }

        for (pol_id, amt) in delta.polity_expense_add {
            if amt != Milli::ZERO {
                if let Some(pol) = world.polities.get_mut(&pol_id) {
                    pol.last_monthly_expense += amt;
                }
            }
        }

        for (pol_id, amt) in delta.polity_tax_rev_add {
            if amt != Milli::ZERO {
                if let Some(pol) = world.polities.get_mut(&pol_id) {
                    pol.last_monthly_tax_revenue += amt;
                }
            }
        }

        for (cid, cut) in delta.corp_income_add {
            if let Some(c) = world.corps.get_mut(&cid) {
                c.monthly_revenue_acc += cut;
                c.science.maintenance_summary.last_month_passive_other_revenue += cut;
            }
        }

        all_city_patches.extend(delta.space_city_patches);
        all_ship_updates.extend(delta.ship_updates);
        all_notes.extend(delta.notes);
    }

    for chunk in independent_deltas {
        all_city_patches.extend(chunk.space_city_patches);
        all_ship_updates.extend(chunk.ship_updates);
        all_notes.extend(chunk.notes);
    }

    // Commit ALL space-city patches in ONE zero-`memcmp` integer-sorted B-tree leaf walk!
    if !all_city_patches.is_empty() {
        all_city_patches.sort_unstable_by_key(|(ord, _)| *ord);
        let mut cursor = 0usize;
        let total = all_city_patches.len();
        let mut patch_it = all_city_patches.into_iter().peekable();
        for (idx, city) in world.assets.space_cities.values_mut().enumerate() {
            if let Some(&(target_idx, _)) = patch_it.peek() {
                if idx == target_idx {
                    let (_, patch) = patch_it.next().unwrap();
                    apply_space_city_patch_in_place(city, patch);
                    cursor += 1;
                    if cursor == total {
                        break;
                    }
                }
            } else {
                break;
            }
        }
        debug_assert_eq!(
            cursor, total,
            "every space_city_patch ordinal must hit an existing space_cities entry"
        );
    }

    // Commit ALL dirty ship updates in ONE zero-`memcmp` integer-sorted B-tree leaf walk!
    if !all_ship_updates.is_empty() {
        all_ship_updates.sort_unstable_by_key(|(ord, _)| *ord);
        let mut cursor = 0usize;
        let total = all_ship_updates.len();
        let mut upd_it = all_ship_updates.into_iter().peekable();
        for (idx, sh) in world.assets.ships.values_mut().enumerate() {
            if let Some(&(target_idx, _)) = upd_it.peek() {
                if idx == target_idx {
                    let (_, st) = upd_it.next().unwrap();
                    st.apply_to_ship(sh);
                    cursor += 1;
                    if cursor == total {
                        break;
                    }
                }
            } else {
                break;
            }
        }
        debug_assert_eq!(
            cursor, total,
            "every ship_update ordinal must hit an existing ships entry"
        );
    }

    if !serial_ships.is_empty() {
        let tx_before_serial = world.ledger.tx_count;
        let mut serial_postings: Vec<(ShipId, u32, Posting)> = Vec::new();
        {
            let capture = if need_posting_merge {
                Some(&mut serial_postings)
            } else {
                None
            };
            run_serial_ship_batch(
                world,
                &serial_ships,
                &cfg,
                &mkt_cfg,
                &mut all_notes,
                capture,
            )?;
        }

        if need_posting_merge {
            let serial_added = world.ledger.tx_count.saturating_sub(tx_before_serial) as usize;
            if serial_added == 0 {
                let par_postings: Vec<(AccountId, AccountId, Milli, &'static str)> = par_transfers
                    .into_iter()
                    .map(|(_, _, from, to, amount, reason)| (from, to, amount, reason))
                    .collect();
                world
                    .ledger
                    .apply_prevalidated_overlay_and_postings(BTreeMap::new(), par_postings)?;
            } else {
                debug_assert_eq!(serial_postings.len(), serial_added);
                // Rewind the `serial_added` serial postings off the tail of `recent_postings`.
                // Because `total = par + serial >= serial`, every pre-day entry that survives
                // the 200-entry ring cap is still present in the retained prefix!
                let keep_base = world
                    .ledger
                    .recent_postings
                    .len()
                    .saturating_sub(serial_added);
                world.ledger.recent_postings.truncate(keep_base);

                enum MergePosting {
                    Static(AccountId, AccountId, Milli, &'static str),
                    Owned(Posting),
                }
                impl MergePosting {
                    fn into_posting(self) -> Posting {
                        match self {
                            Self::Static(from, to, amount, reason) => Posting {
                                from,
                                to,
                                amount,
                                reason: String::from(reason),
                                external_kind: None,
                            },
                            Self::Owned(p) => p,
                        }
                    }
                }

                let mut merged: Vec<(ShipId, u32, MergePosting)> =
                    Vec::with_capacity(par_transfers.len() + serial_postings.len());
                for (sid, seq, from, to, amount, reason) in par_transfers {
                    merged.push((sid, seq, MergePosting::Static(from, to, amount, reason)));
                }
                for (sid, seq, p) in serial_postings {
                    merged.push((sid, seq, MergePosting::Owned(p)));
                }
                merged.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));

                const RECENT_POSTINGS_CAP: usize = 200;
                let n = merged.len();
                world.ledger.tx_count = tx_before_serial.saturating_add(n as u64);
                if n >= RECENT_POSTINGS_CAP {
                    world.ledger.recent_postings.clear();
                    for (_, _, mp) in merged.into_iter().skip(n - RECENT_POSTINGS_CAP) {
                        world.ledger.recent_postings.push_back(mp.into_posting());
                    }
                } else {
                    while world.ledger.recent_postings.len() + n > RECENT_POSTINGS_CAP {
                        world.ledger.recent_postings.pop_front();
                    }
                    for (_, _, mp) in merged {
                        world.ledger.recent_postings.push_back(mp.into_posting());
                    }
                }
            }
        }
    }

    all_notes.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    Ok(all_notes.into_iter().map(|(_, _, s)| s).collect())
}

/// Settle one day of docked `StarCommercialPromenade` visitor commerce:
/// 1. Local planetary `Households` spend duty-free retail & entertainment Credits into `shipfirm:<ship_id>`.
/// 2. `shipfirm:<ship_id>` immediately remits `promenade_rent_bp` (deck lease rent + shipboard sales tax)
///    to `ship_owner_acc`!
fn settle_docked_promenade_day(
    world: &mut WorldV2,
    ship_id: &str,
    planet_id: &str,
    cfg: &SpaceCityDailyParams,
) -> Result<(), CoreError> {
    let (prom_cells, rent_bp) = {
        let Some(city) = world.assets.space_cities.get(ship_id) else {
            return Ok(());
        };
        let cells = city
            .firms
            .get(&ShipboardFirmKind::StarCommercialPromenade)
            .map(|f| f.fitted_cells)
            .unwrap_or(0);
        (cells, city.promenade_rent_bp)
    };
    if prom_cells == 0 {
        return Ok(());
    }

    let Some(owner_acc) = world
        .assets
        .ships
        .get(ship_id)
        .and_then(|s| ship_owner_account(world, s))
    else {
        return Ok(());
    };
    let Some(pl) = world.galaxy.planets.get(planet_id) else {
        return Ok(());
    };
    let Some(planet_polity) = pl.owner_polity.clone() else {
        return Ok(());
    };

    let mass_scale = ship_chassis_mass_scale_with_params(world, ship_id, cfg);
    let counts = ship_role_person_counts(world, ship_id);

    // Planet visitor spending power scales with local population, City districts & OrbitalTradeHub,
    // dampened via pre-baked `econ_promenade_rent_elasticity_1d` LUT when `promenade_rent_bp` is elevated.
    let planet_persons = planet_resident_persons(world, planet_id);
    let city_cnt = pl
        .dev
        .districts
        .get(&PlanetDistrictKind::City)
        .copied()
        .unwrap_or(0) as i64;
    let hub_lv = civic_project_level(&pl.dev, ImperialProjectKind::OrbitalTradeHub) as i64;
    let pop_div = cfg
        .prom_planet_pop_units_divisor
        .saturating_mul(LABOR_PERSONS_PER_UNIT)
        .max(1);
    let planet_factor_bp = (cfg.prom_planet_base_factor_bp
        + city_cnt * cfg.prom_planet_per_city_bp
        + hub_lv * cfg.prom_planet_per_hub_lv_bp
        + (planet_persons / pop_div))
        .clamp(cfg.prom_planet_factor_min_bp, cfg.prom_planet_factor_max_bp);
    let staff_factor_bp = (cfg.prom_staff_base_factor_bp
        + (counts.2 / cfg.prom_staff_persons_divisor).min(cfg.prom_staff_max_bonus_bp))
    .clamp(cfg.prom_staff_base_factor_bp, cfg.prom_staff_factor_max_bp);
    let rent_elasticity_bp = world
        .try_luts()
        .and_then(|l| l.eval_1d("econ_promenade_rent_elasticity_1d", rent_bp as i64))
        .unwrap_or_else(|| {
            (cfg.prom_rent_elasticity_base_bp - (rent_bp as i64) / cfg.prom_rent_elasticity_div)
                .clamp(
                    cfg.prom_rent_elasticity_min_bp,
                    cfg.prom_rent_elasticity_max_bp,
                )
        });

    let base_daily_raw =
        (prom_cells as i64) * mass_scale * cfg.prom_base_daily_gross_per_cell_scale_milli;
    let mut gross = Milli(base_daily_raw)
        .mul_bp_floor(planet_factor_bp)
        .mul_bp_floor(staff_factor_bp)
        .mul_bp_floor(rent_elasticity_bp);

    let hh_acc = AccountId::Households(planet_polity);
    let hh_safe_cap = world
        .ledger
        .balance(&hh_acc)
        .mul_bp_floor(cfg.prom_daily_household_safe_drain_bp);
    gross = gross.min(hh_safe_cap);
    if gross <= Milli::ZERO {
        return Ok(());
    }

    let firm_acc = shipfirm_account(ship_id);
    if hh_acc != firm_acc {
        world.ledger.transfer(
            hh_acc,
            firm_acc.clone(),
            gross,
            "ship_promenade_visitors",
            None,
        )?;
    }

    let owner_cut = gross
        .mul_bp_floor(rent_bp as i64)
        .min(world.ledger.balance(&firm_acc));
    if owner_cut > Milli::ZERO && firm_acc != owner_acc {
        world.ledger.transfer(
            firm_acc,
            owner_acc.clone(),
            owner_cut,
            "ship_promenade_rent_and_tax",
            None,
        )?;
        if let AccountId::Corp(ref cid) = owner_acc {
            if let Some(c) = world.corps.get_mut(cid) {
                c.monthly_revenue_acc += owner_cut;
                c.science.maintenance_summary.last_month_passive_other_revenue += owner_cut;
            }
        } else if let AccountId::Polity(ref pid) = owner_acc {
            if let Some(pol) = world.polities.get_mut(pid) {
                pol.last_monthly_tax_revenue += owner_cut;
            }
        }
    }

    if let Some(city) = world.assets.space_cities.get_mut(ship_id) {
        city.cur_month_promenade_gross += gross;
        city.cur_month_promenade_owner_income += owner_cut;
        if let Some(entry) = city.firms.get_mut(&ShipboardFirmKind::StarCommercialPromenade) {
            entry.last_monthly_revenue = city.cur_month_promenade_gross;
            entry.last_monthly_rent_and_tax_paid = city.cur_month_promenade_owner_income;
        }
    }
    Ok(())
}

/// Daily onboard `HeavyOreSolarRefinery` & `ShipboardArmsFactory` deep-space fabrication + hull repair.
fn step_onboard_factories_and_repairs_day(
    world: &mut WorldV2,
    ship_id: &str,
    underway_deep_space: bool,
    precomputed_needs: Option<DailySupplyNeeds>,
    cfg: &SpaceCityDailyParams,
) -> Result<(), CoreError> {
    let (arms_cells, refi_cells, mode) = {
        let Some(city) = world.assets.space_cities.get(ship_id) else {
            return Ok(());
        };
        let a = city
            .firms
            .get(&ShipboardFirmKind::ShipboardArmsFactory)
            .map(|f| f.fitted_cells)
            .unwrap_or(0);
        let r = city
            .firms
            .get(&ShipboardFirmKind::HeavyOreSolarRefinery)
            .map(|f| f.fitted_cells)
            .unwrap_or(0);
        (a, r, city.onboard_factory_mode)
    };
    if (arms_cells == 0 && refi_cells == 0) || mode == OnboardFactoryMode::Standby {
        return Ok(());
    }

    let Some((ship_owner, ship_location, ship_hp_milli, ship_max_hp_milli)) =
        world.assets.ships.get(ship_id).map(|s| {
            (
                s.owner.clone(),
                s.location.clone(),
                s.hp_milli,
                s.specs.max_hp_milli,
            )
        })
    else {
        return Ok(());
    };
    let mass_scale = ship_chassis_mass_scale_with_params(world, ship_id, cfg);
    let needs = precomputed_needs.unwrap_or_else(|| {
        compute_ship_daily_supply_needs_with_params(world, ship_id, underway_deep_space, cfg)
    });

    let mode_mult_bp: i64 = cfg.factory_mode_mult_bp(mode);
    if mode_mult_bp <= 0 {
        return Ok(());
    }

    // Helper: draw raw mineral/alloy feedstock from `supply_hold.industrial_feedstock_milli` first,
    // or from the ship owner's unencumbered physical `minerals` / `alloys` stock at `ship.location`
    // (NEVER touching `trade_cargo_hold`!).
    let pull_owner_feedstock = |world: &mut WorldV2, want: Milli| -> Milli {
        if want <= Milli::ZERO {
            return Milli::ZERO;
        }
        let mut got = Milli::ZERO;
        if let Some(city) = world.assets.space_cities.get_mut(ship_id) {
            let from_hold = city.supply_hold.industrial_feedstock_milli.min(want);
            if from_hold > Milli::ZERO {
                city.supply_hold.industrial_feedstock_milli -= from_hold;
                got += from_hold;
            }
        }
        let rem = want - got;
        if rem > Milli::ZERO {
            for res_name in ["minerals", "alloys"] {
                let still = want - got;
                if still <= Milli::ZERO {
                    break;
                }
                let item = ItemKey::resource(res_name);
                let avail = world
                    .assets
                    .stock(&ship_owner, &ship_location, &item, None);
                let take = avail.min(still);
                if take > Milli::ZERO
                    && world
                        .assets
                        .remove_stock(&ship_owner, &ship_location, &item, None, take)
                        .is_ok()
                {
                    got += take;
                }
            }
        }
        got
    };

    // 1. `HeavyOreSolarRefinery`: refines mineral feedstock into alloy repair feedstock + solar/corona propellant!
    let mut prop_out = Milli::ZERO;
    if refi_cells > 0 {
        let prop_cap = Milli(
            needs
                .propellant_milli
                .raw()
                .saturating_mul(cfg.refinery_prop_cap_days),
        );
        let cur_prop = world
            .assets
            .space_cities
            .get(ship_id)
            .map(|c| c.supply_hold.propellant_milli)
            .unwrap_or(Milli::ZERO);
        if cur_prop < prop_cap {
            let max_refine = Milli(
                (refi_cells as i64) * mass_scale * cfg.refinery_max_refine_per_cell_scale_milli,
            )
            .mul_bp_floor(mode_mult_bp);
            let feed_used =
                pull_owner_feedstock(world, max_refine.mul_bp_floor(cfg.refinery_feedstock_draw_bp));
            let corona_base = Milli(
                (refi_cells as i64) * mass_scale * cfg.refinery_corona_base_per_cell_scale_milli,
            )
            .mul_bp_floor(mode_mult_bp);
            prop_out = (corona_base + feed_used.mul_bp_floor(cfg.refinery_feedstock_yield_bp))
                .min(prop_cap - cur_prop);
            if prop_out > Milli::ZERO {
                if let Some(city) = world.assets.space_cities.get_mut(ship_id) {
                    city.supply_hold.propellant_milli += prop_out;
                    city.cur_month_propellant_output += prop_out;
                    if let Some(f) = city.firms.get_mut(&ShipboardFirmKind::HeavyOreSolarRefinery) {
                        f.last_monthly_propellant_output = city.cur_month_propellant_output;
                    }
                }
            }
        }
    }

    // 2. `ShipboardArmsFactory`: consumes stocked raw feedstock to fabricate `repair_spares_milli` & `ordnance_milli`!
    let mut spares_out = Milli::ZERO;
    let mut ord_out = Milli::ZERO;
    if arms_cells > 0 {
        let spares_cap = Milli(
            needs
                .repair_spares_milli
                .raw()
                .saturating_mul(cfg.arms_spares_cap_days)
                .max(cfg.arms_spares_min_cap_milli),
        );
        let ord_cap = needs.ordnance_cap_milli;
        let (cur_spares, cur_ord) = world
            .assets
            .space_cities
            .get(ship_id)
            .map(|c| (c.supply_hold.repair_spares_milli, c.supply_hold.ordnance_milli))
            .unwrap_or((Milli::ZERO, Milli::ZERO));
        let hp_damaged = ship_hp_milli < ship_max_hp_milli;
        let should_run = match mode {
            OnboardFactoryMode::Overdrive | OnboardFactoryMode::Auto => {
                hp_damaged
                    || cur_spares < spares_cap.mul_bp_floor(cfg.arms_auto_run_threshold_bp)
                    || cur_ord < ord_cap.mul_bp_floor(cfg.arms_auto_run_threshold_bp)
            }
            OnboardFactoryMode::Conservation => {
                ship_hp_milli
                    < mul_div_floor(
                        ship_max_hp_milli,
                        cfg.arms_conservation_hp_bp,
                        10_000,
                    )
                    || cur_spares < spares_cap.mul_bp_floor(cfg.arms_conservation_stock_bp)
                    || cur_ord < ord_cap.mul_bp_floor(cfg.arms_conservation_stock_bp)
            }
            OnboardFactoryMode::Standby => false,
        };

        if should_run {
            let batch_cap =
                Milli((arms_cells as i64) * mass_scale * cfg.arms_batch_per_cell_scale_milli)
                    .mul_bp_floor(mode_mult_bp);
            let feed_got = pull_owner_feedstock(world, batch_cap);
            if feed_got > Milli::ZERO {
                let yield_bp = if refi_cells > 0 {
                    cfg.arms_refinery_synergy_yield_bp
                } else {
                    cfg.arms_base_yield_bp
                };
                let total_yield = feed_got.mul_bp_floor(yield_bp);
                let spares_gap = (spares_cap - cur_spares).max(Milli::ZERO);
                let ord_gap = (ord_cap - cur_ord).max(Milli::ZERO);
                spares_out = total_yield
                    .mul_bp_floor(cfg.arms_spares_split_bp)
                    .min(spares_gap);
                ord_out = (total_yield - spares_out).min(ord_gap);
                if spares_out + ord_out < total_yield && spares_out < spares_gap {
                    let extra = (total_yield - spares_out - ord_out).min(spares_gap - spares_out);
                    spares_out += extra;
                }

                if let Some(city) = world.assets.space_cities.get_mut(ship_id) {
                    city.supply_hold.repair_spares_milli += spares_out;
                    city.supply_hold.ordnance_milli += ord_out;
                    city.cur_month_spares_output += spares_out;
                    city.cur_month_ordnance_output += ord_out;
                    if let Some(f) = city.firms.get_mut(&ShipboardFirmKind::ShipboardArmsFactory) {
                        f.last_monthly_spares_output = city.cur_month_spares_output;
                        f.last_monthly_ordnance_output = city.cur_month_ordnance_output;
                    }
                }
            }
        }
    }

    // 3. Deep-space hull damage repair & readiness recovery using fabricated `repair_spares_milli`!
    let in_active_battle = match &ship_location {
        LocationId::System(sys_id) | LocationId::Depot(sys_id) => {
            world.battles.iter().any(|b| &b.system_id == sys_id)
        }
        _ => false,
    };
    if !in_active_battle && ship_hp_milli > 0 && ship_hp_milli < ship_max_hp_milli
    {
        let avail_spares = world
            .assets
            .space_cities
            .get(ship_id)
            .map(|c| c.supply_hold.repair_spares_milli)
            .unwrap_or(Milli::ZERO);
        let reserve_spares = Milli(
            needs
                .repair_spares_milli
                .raw()
                .saturating_mul(cfg.repair_reserve_spares_days),
        );
        let usable_spares = (avail_spares - reserve_spares).max(Milli::ZERO);
        if usable_spares > Milli::ZERO && arms_cells > 0 {
            let max_daily_hp_repair = mul_div_floor(
                ship_max_hp_milli,
                (arms_cells as i64 * cfg.repair_rate_per_cell_bp * mode_mult_bp) / 10_000,
                10_000,
            )
            .max(cfg.repair_min_daily_hp_milli);
            let missing_hp = ship_max_hp_milli - ship_hp_milli;
            let hp_per_spare = cfg.hp_milli_per_spare_milli;
            let hp_by_spares = usable_spares.raw().saturating_mul(hp_per_spare);
            let actual_hp_gain = missing_hp.min(max_daily_hp_repair).min(hp_by_spares);
            if actual_hp_gain > 0 {
                let spares_spent =
                    Milli(((actual_hp_gain + hp_per_spare - 1) / hp_per_spare).max(1))
                        .min(usable_spares);
                if let Some(city) = world.assets.space_cities.get_mut(ship_id) {
                    city.supply_hold.repair_spares_milli -= spares_spent;
                    city.cur_month_hp_repaired_milli += actual_hp_gain;
                }
                if let Some(ship) = world.assets.ships.get_mut(ship_id) {
                    ship.hp_milli = (ship.hp_milli + actual_hp_gain).min(ship.specs.max_hp_milli);
                }
            }
        }
    }

    if spares_out > Milli::ZERO || ord_out > Milli::ZERO || prop_out > Milli::ZERO {
        if let Some(ship) = world.assets.ships.get_mut(ship_id) {
            if spares_out > Milli::ZERO || ord_out > Milli::ZERO {
                ship.supply_ratio_bp = ship
                    .supply_ratio_bp
                    .saturating_add(cfg.fab_supply_ratio_gain_bp)
                    .min(10_000);
            }
            if prop_out > Milli::ZERO {
                ship.fuel_ratio_bp = ship
                    .fuel_ratio_bp
                    .saturating_add(cfg.fab_fuel_ratio_gain_bp)
                    .min(10_000);
                ship.remaining_dv_milli =
                    mul_div_floor(ship.specs.delta_v_milli, ship.fuel_ratio_bp as i64, 10_000);
            }
        }
    }

    Ok(())
}

/// Monthly Space-City economic settlement (called on `day % DAYS_PER_MONTH_V2 == 0`),
/// delegating stipend, workshop technician retainer, civilian payroll, and excess retail
/// working-cash dividend sweep rules to `scripts/v2/economy/space_city_rules.lua::settle_space_city_ships_batch`!
pub fn settle_space_city_month(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    reconcile_space_cities(world);
    let mut notes = Vec::new();

    struct ShipMonthEntry {
        ship_id: ShipId,
        ship_name: String,
        owner_acc: AccountId,
        owner_key: String,
        firm_acc: AccountId,
        firm_bal_milli: i64,
        default_polity: PolityId,
        ind_cells: i64,
        morale_bp: u32,
        mil_by_polity: BTreeMap<PolityId, i64>,
        civ_by_polity: BTreeMap<PolityId, i64>,
    }

    // 1. Read-only parallel per-ship preparation (`>= 2` ships) without cloning `ShipInstance`.
    const PAR_MONTH_SHIP_THRESHOLD: usize = 2;
    const BATCH_SIZE: usize = 32;
    let prepared: Vec<ShipMonthEntry> = {
        let ship_ids: Vec<&str> = world
            .assets
            .ships
            .iter()
            .filter(|(sid, sh)| {
                !crate::v2::wild_factions::is_non_civilized_owner(&sh.owner)
                    && world.assets.space_cities.contains_key(*sid)
            })
            .map(|(sid, _)| sid.as_str())
            .collect();

        if ship_ids.is_empty() {
            let _ = DAYS_PER_MONTH_V2;
            return Ok(notes);
        }

        // Pre-index `origin_planet -> PolityId` once with identical precedence to `find_polity_for_origin_pool`.
        let mut origin_pool_polity: BTreeMap<&str, &str> = BTreeMap::new();
        for (pid, pol) in &world.polities {
            for pl_id in pol.pop_pools.keys() {
                origin_pool_polity
                    .entry(pl_id.as_str())
                    .or_insert(pid.as_str());
            }
        }
        for (pl_id, pl) in &world.galaxy.planets {
            if let Some(owner_pid) = pl.owner_polity.as_deref() {
                if world
                    .polities
                    .get(owner_pid)
                    .is_some_and(|pol| pol.pop_pools.contains_key(pl_id))
                {
                    origin_pool_polity.insert(pl_id.as_str(), owner_pid);
                }
            }
        }

        let default_morale_bp = SpaceCityDailyParams::from_world(world).default_morale_bp;
        let prep_one = |&sid: &&str| -> Option<ShipMonthEntry> {
            let ship = world.assets.ships.get(sid)?;
            if crate::v2::wild_factions::is_non_civilized_owner(&ship.owner)
                || !world.assets.space_cities.contains_key(sid)
            {
                return None;
            }
            let owner_acc = ship_owner_account(world, ship)?;
            let default_polity = ship_affiliated_polity(world, ship)
                .unwrap_or_else(|| world.player_polity_id.clone());

            let mut mil_by_polity: BTreeMap<PolityId, i64> = BTreeMap::new();
            let mut civ_by_polity: BTreeMap<PolityId, i64> = BTreeMap::new();

            if let Some(cohorts) = world.assets.ship_cohorts.get(sid) {
                for c in cohorts {
                    if c.persons <= 0 {
                        continue;
                    }
                    let orig_pol_str = origin_pool_polity
                        .get(c.origin_planet.as_str())
                        .copied()
                        .unwrap_or(default_polity.as_str());
                    let bucket = match c.role {
                        ShipCohortRole::NavalCrew | ShipCohortRole::Marine => &mut mil_by_polity,
                        ShipCohortRole::Civilian => &mut civ_by_polity,
                        ShipCohortRole::Passenger | ShipCohortRole::Prisoner => continue,
                    };
                    if let Some(slot) = bucket.get_mut(orig_pol_str) {
                        *slot += c.persons;
                    } else {
                        bucket.insert(orig_pol_str.to_string(), c.persons);
                    }
                }
            } else if ship.crew_assigned > 0 {
                mil_by_polity.insert(default_polity.clone(), ship.crew_assigned as i64);
            }

            let (ind_cells, morale_bp) = world
                .assets
                .space_cities
                .get(sid)
                .map(|ct| {
                    let a = ct
                        .firms
                        .get(&ShipboardFirmKind::ShipboardArmsFactory)
                        .map(|f| f.fitted_cells as i64)
                        .unwrap_or(0);
                    let cw = ct
                        .firms
                        .get(&ShipboardFirmKind::ShipboardComponentWorkshop)
                        .map(|f| f.fitted_cells as i64)
                        .unwrap_or(0);
                    let r = ct
                        .firms
                        .get(&ShipboardFirmKind::HeavyOreSolarRefinery)
                        .map(|f| f.fitted_cells as i64)
                        .unwrap_or(0);
                    (a + cw + r, ct.morale_bp)
                })
                .unwrap_or((0, default_morale_bp));

            let owner_key = serde_json::to_string(&owner_acc).unwrap_or_default();
            let firm_acc = shipfirm_account(sid);
            let firm_bal_milli = world.ledger.balance(&firm_acc).raw();
            Some(ShipMonthEntry {
                ship_id: sid.to_string(),
                ship_name: ship.name.clone(),
                owner_acc,
                owner_key,
                firm_acc,
                firm_bal_milli,
                default_polity,
                ind_cells,
                morale_bp,
                mil_by_polity,
                civ_by_polity,
            })
        };

        let raw: Vec<Option<ShipMonthEntry>> = if ship_ids.len() >= PAR_MONTH_SHIP_THRESHOLD {
            crate::v2::daily_pool::daily_par_map(&ship_ids, prep_one)
        } else {
            ship_ids.iter().map(prep_one).collect()
        };
        raw.into_iter().flatten().collect()
    };

    if prepared.is_empty() {
        let _ = DAYS_PER_MONTH_V2;
        return Ok(notes);
    }

    let build_ship_json = |ent: &ShipMonthEntry, owner_bal: i64| -> serde_json::Value {
        let mil_rows: Vec<serde_json::Value> = ent
            .mil_by_polity
            .iter()
            .map(|(pol_id, &persons)| {
                let hh_acc = AccountId::Households(pol_id.clone());
                serde_json::json!({
                    "polity_id": pol_id,
                    "persons": persons,
                    "owner_equals_hh": ent.owner_acc == hh_acc,
                })
            })
            .collect();
        let civ_rows: Vec<serde_json::Value> = ent
            .civ_by_polity
            .iter()
            .map(|(pol_id, &persons)| {
                let hh_acc = AccountId::Households(pol_id.clone());
                serde_json::json!({
                    "polity_id": pol_id,
                    "persons": persons,
                    "firm_equals_hh": ent.firm_acc == hh_acc,
                })
            })
            .collect();
        let default_hh = AccountId::Households(ent.default_polity.clone());

        serde_json::json!({
            "ship_id": ent.ship_id,
            "owner_key": ent.owner_key,
            "owner_balance_milli": owner_bal,
            "shipfirm_balance_milli": ent.firm_bal_milli,
            "owner_equals_shipfirm": ent.owner_acc == ent.firm_acc,
            "ind_cells": ent.ind_cells,
            "mil_by_polity": mil_rows,
            "civ_by_polity": civ_rows,
            "firm_equals_default_hh": ent.firm_acc == default_hh,
            "morale_bp": ent.morale_bp,
        })
    };

    // 2. Group ships by disjoint `owner_key` (retaining each ship's sorted `ShipId` index in `prepared`)
    //    so thread-local `eval_data_lua_policy` calls execute concurrently across P-cores (`>= 2` owners)
    //    while tracking exact within-owner balance deductions across 32-ship VM gas chunks!
    let mut owner_map: BTreeMap<String, (i64, Vec<usize>)> = BTreeMap::new();
    let mut all_owners_isolated = true;
    for (idx, ent) in prepared.iter().enumerate() {
        if ent.owner_key.is_empty()
            || matches!(&ent.owner_acc, AccountId::Households(_))
            || matches!(&ent.owner_acc, AccountId::NpcEco(s) if s.starts_with("shipfirm:"))
        {
            all_owners_isolated = false;
        }
        if let Some(group) = owner_map.get_mut(&ent.owner_key) {
            group.1.push(idx);
        } else {
            let init_bal = world.ledger.balance(&ent.owner_acc).raw();
            if init_bal < 0 {
                all_owners_isolated = false;
            }
            owner_map.insert(ent.owner_key.clone(), (init_bal, vec![idx]));
        }
    }

    let commit_one_ship = |world: &mut WorldV2,
                           notes: &mut Vec<String>,
                           ent: &ShipMonthEntry,
                           res: &serde_json::Value|
     -> Result<(), CoreError> {
        let sid = &ent.ship_id;

        // 1. Commit Military Stipend transfers
        let mut total_mil_paid = Milli::ZERO;
        if let Some(mil_arr) = res.get("mil_payments").and_then(serde_json::Value::as_array) {
            for row in mil_arr {
                let Some(orig_pol) = row.get("polity_id").and_then(serde_json::Value::as_str) else {
                    continue;
                };
                let amt = Milli(
                    row.get("amount_milli")
                        .and_then(serde_json::Value::as_i64)
                        .unwrap_or(0),
                )
                .min(world.ledger.balance(&ent.owner_acc));
                let hh_acc = AccountId::Households(orig_pol.to_string());
                if amt > Milli::ZERO && ent.owner_acc != hh_acc {
                    world.ledger.transfer(
                        ent.owner_acc.clone(),
                        hh_acc,
                        amt,
                        format!("ship_military_stipend:{sid}:{orig_pol}"),
                        None,
                    )?;
                    total_mil_paid += amt;
                }
            }
        }
        if total_mil_paid > Milli::ZERO {
            if let AccountId::Polity(ref pid) = ent.owner_acc {
                if let Some(pol) = world.polities.get_mut(pid) {
                    pol.last_monthly_expense += total_mil_paid;
                }
            } else if let AccountId::Corp(ref cid) = ent.owner_acc {
                if let Some(c) = world.corps.get_mut(cid) {
                    c.monthly_cogs_acc += total_mil_paid;
                }
            }
        }

        // 2. Commit Workshop Technician Retainer Top-up & Civilian Wages
        let topup = Milli(
            res.get("retainer_topup_milli")
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(0),
        )
        .min(world.ledger.balance(&ent.owner_acc));
        if topup > Milli::ZERO && ent.owner_acc != ent.firm_acc {
            world.ledger.transfer(
                ent.owner_acc.clone(),
                ent.firm_acc.clone(),
                topup,
                format!("shipboard_factory_retainer:{sid}"),
                None,
            )?;
        }

        let mut total_civ_wages_paid = Milli::ZERO;
        if let Some(civ_arr) = res.get("civ_payments").and_then(serde_json::Value::as_array) {
            for row in civ_arr {
                let Some(orig_pol) = row.get("polity_id").and_then(serde_json::Value::as_str) else {
                    continue;
                };
                let share = Milli(
                    row.get("amount_milli")
                        .and_then(serde_json::Value::as_i64)
                        .unwrap_or(0),
                )
                .min(world.ledger.balance(&ent.firm_acc));
                let hh_acc = AccountId::Households(orig_pol.to_string());
                if share > Milli::ZERO && ent.firm_acc != hh_acc {
                    world.ledger.transfer(
                        ent.firm_acc.clone(),
                        hh_acc,
                        share,
                        format!("shipfirm_civilian_wages:{sid}:{orig_pol}"),
                        None,
                    )?;
                    total_civ_wages_paid += share;
                }
            }
        }

        // 3. Commit Excess Retail Surplus Dividend Sweep back to Households
        let dividend = Milli(
            res.get("retail_dividend_milli")
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(0),
        )
        .min(world.ledger.balance(&ent.firm_acc));
        if dividend > Milli::ZERO {
            let hh_acc = AccountId::Households(ent.default_polity.clone());
            if ent.firm_acc != hh_acc {
                world.ledger.transfer(
                    ent.firm_acc.clone(),
                    hh_acc,
                    dividend,
                    format!("shipfirm_retail_dividend:{sid}:{}", ent.default_polity),
                    None,
                )?;
            }
        }

        let next_morale = res
            .get("next_morale_bp")
            .and_then(serde_json::Value::as_i64)
            .map(|v| v.clamp(0, 10_000) as u32)
            .unwrap_or(ent.morale_bp);
        let emit_note = res
            .get("emit_summary_note")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);

        // 4. Roll monthly accumulators & update firm entries
        if let Some(city) = world.assets.space_cities.get_mut(sid) {
            city.morale_bp = next_morale;
            city.cur_month_military_stipend += total_mil_paid;
            city.cur_month_civilian_wages += total_civ_wages_paid;

            city.last_month_promenade_gross = city.cur_month_promenade_gross;
            city.last_month_promenade_owner_income = city.cur_month_promenade_owner_income;
            city.last_month_civilian_wages = city.cur_month_civilian_wages;
            city.last_month_military_stipend = city.cur_month_military_stipend;
            city.last_month_spares_output = city.cur_month_spares_output;
            city.last_month_ordnance_output = city.cur_month_ordnance_output;
            city.last_month_propellant_output = city.cur_month_propellant_output;
            city.last_month_hp_repaired_milli = city.cur_month_hp_repaired_milli;
            city.last_month_components_fabricated = city.cur_month_components_fabricated;

            let firm_count = city.firms.len().max(1) as i64;
            for f in city.firms.values_mut() {
                f.last_monthly_wages_paid =
                    Milli(city.last_month_civilian_wages.raw() / firm_count);
                match f.kind {
                    ShipboardFirmKind::StarCommercialPromenade => {
                        f.last_monthly_revenue = city.last_month_promenade_gross;
                        f.last_monthly_rent_and_tax_paid = city.last_month_promenade_owner_income;
                    }
                    ShipboardFirmKind::ShipboardArmsFactory => {
                        f.last_monthly_spares_output = city.last_month_spares_output;
                        f.last_monthly_ordnance_output = city.last_month_ordnance_output;
                    }
                    ShipboardFirmKind::ShipboardComponentWorkshop => {
                        f.last_monthly_spares_output =
                            Milli::from_int(city.last_month_components_fabricated as i64);
                    }
                    ShipboardFirmKind::HeavyOreSolarRefinery => {
                        f.last_monthly_propellant_output = city.last_month_propellant_output;
                    }
                    ShipboardFirmKind::CivilianHabitatCity => {}
                }
            }

            if (city.last_month_promenade_owner_income.raw() > 0
                || city.last_month_spares_output.raw() > 0)
                && emit_note
            {
                notes.push(format!(
                    "【太空舰城月结】「{}」商业天街上缴租税 {} Cr · 随舰平民薪资 {} Cr · 深空自产备件 {} 吨",
                    ent.ship_name,
                    fmt_milli(city.last_month_promenade_owner_income),
                    fmt_milli(city.last_month_civilian_wages),
                    fmt_milli(city.last_month_spares_output),
                ));
            }

            city.cur_month_promenade_gross = Milli::ZERO;
            city.cur_month_promenade_owner_income = Milli::ZERO;
            city.cur_month_civilian_wages = Milli::ZERO;
            city.cur_month_military_stipend = Milli::ZERO;
            city.cur_month_spares_output = Milli::ZERO;
            city.cur_month_ordnance_output = Milli::ZERO;
            city.cur_month_propellant_output = Milli::ZERO;
            city.cur_month_hp_repaired_milli = 0;
            city.cur_month_components_fabricated = 0;
        }
        Ok(())
    };

    if all_owners_isolated && owner_map.len() >= 2 {
        let rules_data = world.data_arc();
        let owner_groups: Vec<(String, i64, Vec<usize>)> = owner_map
            .into_iter()
            .map(|(k, (bal, idxs))| (k, bal, idxs))
            .collect();

        let eval_owner_group = |(okey, init_bal, idxs): &(String, i64, Vec<usize>)| -> Result<Vec<(usize, serde_json::Value)>, CoreError> {
            let mut cur_bal = *init_bal;
            let mut group_out = Vec::with_capacity(idxs.len());
            for chunk_idxs in idxs.chunks(BATCH_SIZE) {
                let mut owner_balances = serde_json::Map::new();
                owner_balances.insert(okey.clone(), serde_json::json!(cur_bal));
                let batch_ships: Vec<serde_json::Value> = chunk_idxs
                    .iter()
                    .map(|&i| build_ship_json(&prepared[i], cur_bal))
                    .collect();
                let batch_ctx = serde_json::json!({
                    "owner_balances": owner_balances,
                    "ships": batch_ships,
                });
                let lua_out = crate::v2::policy_host::eval_data_lua_policy(
                    &rules_data,
                    "economy/space_city_rules.lua",
                    "settle_space_city_ships_batch",
                    &batch_ctx,
                )?;
                let results = lua_out
                    .get("results")
                    .and_then(serde_json::Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                for (pos, &ship_idx) in chunk_idxs.iter().enumerate() {
                    if let Some(res) = results.get(pos) {
                        if let Some(next_bal) = res
                            .get("next_owner_balance_milli")
                            .and_then(serde_json::Value::as_i64)
                        {
                            cur_bal = next_bal;
                        }
                        group_out.push((ship_idx, res.clone()));
                    }
                }
            }
            Ok(group_out)
        };

        let group_results =
            crate::v2::daily_pool::daily_par_try_map(&owner_groups, eval_owner_group)?;

        let mut all_results: Vec<Option<serde_json::Value>> = vec![None; prepared.len()];
        for grp in group_results {
            for (ship_idx, val) in grp {
                all_results[ship_idx] = Some(val);
            }
        }

        // Deterministic sorted `ShipId` commit (`0..prepared.len()`):
        for (ent, res_opt) in prepared.iter().zip(all_results.iter()) {
            if let Some(res) = res_opt {
                commit_one_ship(world, &mut notes, ent, res)?;
            }
        }
    } else {
        // Sequential fallback when < 2 distinct owners exist (or non-standard synthetic owner account).
        for chunk in prepared.chunks(BATCH_SIZE) {
            let mut owner_balances = serde_json::Map::new();
            let mut batch_ships = Vec::with_capacity(chunk.len());
            for ent in chunk {
                let owner_bal = world.ledger.balance(&ent.owner_acc).raw();
                owner_balances
                    .entry(ent.owner_key.clone())
                    .or_insert_with(|| serde_json::json!(owner_bal));
                batch_ships.push(build_ship_json(ent, owner_bal));
            }
            let batch_ctx = serde_json::json!({
                "owner_balances": owner_balances,
                "ships": batch_ships,
            });
            let lua_out = crate::v2::policy_host::eval_world_lua_policy(
                world,
                "economy/space_city_rules.lua",
                "settle_space_city_ships_batch",
                &batch_ctx,
            )?;
            let results = lua_out
                .get("results")
                .and_then(serde_json::Value::as_array)
                .cloned()
                .unwrap_or_default();

            for (idx, ent) in chunk.iter().enumerate() {
                if let Some(res) = results.get(idx) {
                    commit_one_ship(world, &mut notes, ent, res)?;
                }
            }
        }
    }

    let _ = DAYS_PER_MONTH_V2;
    Ok(notes)
}

// ============================= [p4a-workshop-voyager] Capital/Titan Onboard Component Workshop & BOM Offset =============================

/// Return `(total_workshop_cells, intact_workshop_cells, daily_fab_milli)` for `ship_id`.
/// Only valid `OpenMegaBay` `ShipboardComponentWorkshop` cells on `Capital` (12) / `Titan` (16)
/// hulls that are not breached/depressurized/severely damaged count as intact!
pub fn inspect_ship_component_workshop_capacity(
    world: &WorldV2,
    ship_id: &str,
) -> (u8, u8, i64) {
    let cfg = SpaceCityDailyParams::from_world(world);
    inspect_ship_component_workshop_capacity_with_params(world, ship_id, &cfg)
}

/// Cache-only ship macro layout & evaluation resolver for daily hot paths (`DailyLuaCalls == 0`, `B10`).
/// Reads `world.assets.ship_block_layouts` / `ship_block_evals` or frozen blueprint `block_layout` / `block_eval`
/// without ever invoking live `evaluate_macro_block_layout_with_data`.
fn resolve_cached_ship_macro_state(
    world: &WorldV2,
    ship_id: &str,
) -> Option<(ship_blocks::MacroBlockLayout, ship_blocks::MacroBlockEvaluation)> {
    if let (Some(l), Some(ev)) = (
        world.assets.ship_block_layouts.get(ship_id),
        world.assets.ship_block_evals.get(ship_id),
    ) {
        return Some((l.clone(), ev.clone()));
    }
    let ship = world.assets.ships.get(ship_id)?;
    let bp = world
        .corps
        .values()
        .find_map(|c| c.blueprints.get(&ship.blueprint_id))?;
    let mut layout = world
        .assets
        .ship_block_layouts
        .get(ship_id)
        .cloned()
        .or_else(|| bp.block_layout.clone())?;
    if !world.assets.ship_block_layouts.contains_key(ship_id) {
        if let Some(overrides) = world.assets.ship_fitouts.get(ship_id) {
            if !overrides.is_empty() {
                let data = world.data();
                for (&cell_id, &new_fo) in overrides {
                    for blk in &mut layout.blocks {
                        if blk
                            .covered_cells_with_data(data, layout.chassis)
                            .is_ok_and(|cov| cov.contains(&cell_id))
                        {
                            blk.fitout = Some(new_fo);
                        }
                    }
                }
            }
        }
    }
    let eval = world
        .assets
        .ship_block_evals
        .get(ship_id)
        .cloned()
        .or_else(|| bp.block_eval.clone())?;
    Some((layout, eval))
}

fn inspect_ship_component_workshop_capacity_with_params(
    world: &WorldV2,
    ship_id: &str,
    cfg: &SpaceCityDailyParams,
) -> (u8, u8, i64) {
    let Some(ship) = world.assets.ships.get(ship_id) else {
        return (0, 0, 0);
    };
    if ship.hp_milli <= 0 || ship.specs.hull_class != crate::v2::types::HullClass::Battleship {
        return (0, 0, 0);
    }
    // Fast zero-clone reject for ordinary Battleships without any `ShipboardComponentWorkshop` block or fitout override!
    {
        let base_layout_opt = world
            .assets
            .ship_block_layouts
            .get(ship_id)
            .or_else(|| {
                world
                    .corps
                    .values()
                    .find_map(|c| c.blueprints.get(&ship.blueprint_id))
                    .and_then(|bp| bp.block_layout.as_ref())
            });
        let Some(base_layout) = base_layout_opt else {
            return (0, 0, 0);
        };
        let has_open_megabay = base_layout
            .blocks
            .iter()
            .any(|b| b.shell == ship_blocks::HullShellKind::OpenMegaBay);
        if !has_open_megabay {
            return (0, 0, 0);
        }
        let has_base_ws = base_layout.blocks.iter().any(|b| {
            b.shell == ship_blocks::HullShellKind::OpenMegaBay
                && b.fitout == Some(FitOutKind::ShipboardComponentWorkshop)
        });
        let has_override_ws = !world.assets.ship_block_layouts.contains_key(ship_id)
            && world
                .assets
                .ship_fitouts
                .get(ship_id)
                .is_some_and(|ov| ov.values().any(|&fo| fo == FitOutKind::ShipboardComponentWorkshop));
        if !has_base_ws && !has_override_ws {
            return (0, 0, 0);
        }
    }
    let Some((layout, eval)) = resolve_cached_ship_macro_state(world, ship_id) else {
        return (0, 0, 0);
    };
    if !FitOutKind::ShipboardComponentWorkshop.is_chassis_compatible_with_data(world.data(), layout.chassis) {
        return (0, 0, 0);
    }

    let dmg_opt = world.assets.ship_damage_profiles.get(ship_id);
    let mut total_cells: u8 = 0;
    let mut intact_cells: u8 = 0;

    for blk in &layout.blocks {
        if blk.fitout == Some(FitOutKind::ShipboardComponentWorkshop)
            && blk.shell == ship_blocks::HullShellKind::OpenMegaBay
        {
            if let Ok(covered) = blk.covered_cells_with_data(world.data(), layout.chassis) {
                for cid in covered {
                    total_cells = total_cells.saturating_add(1);
                    let cell_compromised = dmg_opt.is_some_and(|d| {
                        d.breached_cells.contains(&cid)
                            || d.depressurized_cells.contains(&cid)
                            || d.cell_damage_bp.get(&cid).copied().unwrap_or(0)
                                >= cfg.workshop_compromised_cell_damage_bp
                    });
                    if !cell_compromised {
                        intact_cells = intact_cells.saturating_add(1);
                    }
                }
            }
        }
    }

    if total_cells == 0 || intact_cells == 0 {
        return (total_cells, 0, 0);
    }

    let city_opt = world.assets.space_cities.get(ship_id);
    let enabled = city_opt.map(|c| c.workshop_enabled).unwrap_or(true);
    let mode = city_opt
        .map(|c| c.onboard_factory_mode)
        .unwrap_or(OnboardFactoryMode::Auto);
    let mode_mult_bp: i64 = cfg.factory_mode_mult_bp(mode);
    if !enabled || mode == OnboardFactoryMode::Standby || mode_mult_bp <= 0 {
        return (total_cells, intact_cells, 0);
    }

    // Scale base layout fabrication rating by intact cell fraction, factory mode, and reactor power coverage!
    let base_eval_fab = eval.daily_component_fab_rating_milli.max(0);
    let intact_scaled = mul_div_floor(base_eval_fab, intact_cells as i64, total_cells as i64);
    let power_cov_bp = if eval.power_gen_milli >= eval.base_power_draw_milli {
        10_000
    } else {
        mul_div_floor(
            eval.power_gen_milli.max(0),
            10_000,
            eval.base_power_draw_milli.max(1),
        )
        .clamp(cfg.workshop_min_power_cov_bp, 10_000)
    };
    let daily_fab = mul_div_floor(
        mul_div_floor(intact_scaled, mode_mult_bp, 10_000),
        power_cov_bp,
        10_000,
    )
    .max(cfg.workshop_min_daily_fab_milli);

    (total_cells, intact_cells, daily_fab)
}

/// Map a Layer-2 `FitOutKind` to its canonical onboard functional component category.
pub fn canonical_workshop_component_for_fitout(fo: FitOutKind) -> &'static str {
    match fo {
        FitOutKind::MagneticTorchEngine
        | FitOutKind::FusionReactorCore
        | FitOutKind::ThermalRadiatorWing => "propulsion_kit",

        FitOutKind::FireControlSupercomputer
        | FitOutKind::ArmoredCommandBridge
        | FitOutKind::FieldHospitalBioLab => "fire_control_module",

        FitOutKind::HeavyTurretOrSpinalMount
        | FitOutKind::PointDefenseArray
        | FitOutKind::AssaultShuttleHangar
        | FitOutKind::HeavyMarineBarracks => "turret_assembly",

        FitOutKind::BulkCargoRacks
        | FitOutKind::StarCommercialPromenade
        | FitOutKind::CivilianHabitatCity
        | FitOutKind::ShipboardArmsFactory
        | FitOutKind::ShipboardComponentWorkshop
        | FitOutKind::HeavyOreSolarRefinery => "specialty_hold_rig",
    }
}

/// Infer canonical functional family for a certified `component_id` (e.g. `comp_gen0_thruster` or custom `comp_*`).
pub fn canonical_family_for_component_id(world: &WorldV2, comp_id: &str) -> Option<&'static str> {
    let cfg = SpaceCityDailyParams::from_world(world);
    canonical_family_for_component_id_with_params(world, &cfg, comp_id)
}

fn canonical_family_for_component_id_with_params(
    world: &WorldV2,
    cfg: &SpaceCityDailyParams,
    comp_id: &str,
) -> Option<&'static str> {
    if cfg.workshop_canonical_components.iter().any(|k| k == comp_id) {
        if let Some(interned) = intern_canonical_workshop_family(comp_id) {
            return Some(interned);
        }
    }
    for corp in world.corps.values() {
        if let Some(design) = corp.science.components.get(comp_id) {
            if design.stage != crate::v2::types::ComponentDevStage::Certified && !design.is_baseline_gen0 {
                return None;
            }
            return Some(match design.category {
                crate::v2::types::ComponentCategory::Thruster
                | crate::v2::types::ComponentCategory::Reactor
                | crate::v2::types::ComponentCategory::Radiator => "propulsion_kit",
                crate::v2::types::ComponentCategory::Control => "fire_control_module",
                crate::v2::types::ComponentCategory::Weapon
                | crate::v2::types::ComponentCategory::HullShell => "turret_assembly",
                crate::v2::types::ComponentCategory::Cabin => "specialty_hold_rig",
            });
        }
    }
    let lc = comp_id.to_ascii_lowercase();
    if !lc.starts_with("comp_") {
        return None;
    }
    if lc.contains("thruster") || lc.contains("reactor") || lc.contains("radiator") || lc.contains("torch") {
        Some("propulsion_kit")
    } else if lc.contains("avionics") || lc.contains("control") || lc.contains("fire") || lc.contains("cic") {
        Some("fire_control_module")
    } else if lc.contains("railgun")
        || lc.contains("turret")
        || lc.contains("pd")
        || lc.contains("weapon")
        || lc.contains("ordnance")
        || lc.contains("shell")
    {
        Some("turret_assembly")
    } else if lc.contains("cargo") || lc.contains("hab") || lc.contains("cabin") || lc.contains("biosphere") {
        Some("specialty_hold_rig")
    } else {
        None
    }
}

/// Pure-integer `industrial_hold` material recipe (`alloys`, `superconductors`, `composites`, `rare_gas`)
/// consumed per `1` fabricated certified Layer-2 ship functional component, loaded from `space_city.json` / `baked_economy.lua`.
pub fn workshop_recipe_for_component(
    world: &WorldV2,
    component_kind: &str,
) -> [(&'static str, Milli); 4] {
    let cfg = SpaceCityDailyParams::from_world(world);
    workshop_recipe_for_component_with_params(world, &cfg, component_kind)
}

#[inline]
fn workshop_recipe_for_component_with_params(
    world: &WorldV2,
    cfg: &SpaceCityDailyParams,
    component_kind: &str,
) -> [(&'static str, Milli); 4] {
    let family = canonical_family_for_component_id_with_params(world, cfg, component_kind)
        .unwrap_or("propulsion_kit");
    let slot = match family {
        "propulsion_kit" => 0,
        "fire_control_module" => 1,
        "turret_assembly" => 2,
        _ => 3,
    };
    cfg.workshop_recipes[slot]
}

fn workshop_inputs_available_for_one_unit(
    world: &WorldV2,
    ship_owner: &OwnerId,
    ship_location: &LocationId,
    city: &ShipSpaceCityState,
    recipe: &[(&'static str, Milli); 4],
) -> bool {
    for &(res_id, need) in recipe {
        if need <= Milli::ZERO {
            continue;
        }
        let in_hold = city.industrial_hold.get(res_id).copied().unwrap_or(Milli::ZERO);
        if in_hold >= need {
            continue;
        }
        let rem = need - in_hold;
        let owner_wh = world
            .assets
            .stock(ship_owner, ship_location, &ItemKey::resource(res_id), None);
        if owner_wh < rem {
            return false;
        }
    }
    true
}

fn consume_workshop_inputs_for_one_unit(
    world: &mut WorldV2,
    ship_id: &str,
    ship_owner: &OwnerId,
    ship_location: &LocationId,
    recipe: &[(&'static str, Milli); 4],
) -> Result<(), CoreError> {
    for &(res_id, need) in recipe {
        if need <= Milli::ZERO {
            continue;
        }
        let from_hold = world
            .assets
            .space_cities
            .get(ship_id)
            .and_then(|c| c.industrial_hold.get(res_id).copied())
            .unwrap_or(Milli::ZERO)
            .min(need);
        if from_hold > Milli::ZERO {
            if let Some(city) = world.assets.space_cities.get_mut(ship_id) {
                if let Some(slot) = city.industrial_hold.get_mut(res_id) {
                    *slot = (*slot - from_hold).max(Milli::ZERO);
                }
                city.industrial_hold.retain(|_, q| q.raw() > 0);
            }
        }
        let rem = need - from_hold;
        if rem > Milli::ZERO {
            world.assets.remove_stock(
                ship_owner,
                ship_location,
                &ItemKey::resource(res_id),
                None,
                rem,
            )?;
        }
    }
    Ok(())
}

/// Daily onboard component fabrication loop for Capital/Titan ships equipped with intact `ShipboardComponentWorkshop` cells.
/// Consumes `industrial_hold` inputs (`alloys`, `superconductors`, `composites`, `rare_gas`) to manufacture
/// real certified Layer-2 ship functional components into `shipboard_component_stock`.
pub fn step_onboard_component_workshop_day(
    world: &mut WorldV2,
    ship_id: &str,
) -> Result<(), CoreError> {
    let cfg = SpaceCityDailyParams::from_world(world);
    step_onboard_component_workshop_day_with_params(world, ship_id, &cfg)
}

fn step_onboard_component_workshop_day_with_params(
    world: &mut WorldV2,
    ship_id: &str,
    cfg: &SpaceCityDailyParams,
) -> Result<(), CoreError> {
    if world
        .assets
        .ships
        .get(ship_id)
        .is_none_or(|s| s.hp_milli <= 0 || s.specs.hull_class != crate::v2::types::HullClass::Battleship)
    {
        return Ok(());
    }
    let (_, intact_cells, daily_fab_milli) =
        inspect_ship_component_workshop_capacity_with_params(world, ship_id, cfg);
    if intact_cells == 0 || daily_fab_milli <= 0 {
        return Ok(());
    }
    let Some((ship_owner, ship_location)) = world
        .assets
        .ships
        .get(ship_id)
        .map(|s| (s.owner.clone(), s.location.clone()))
    else {
        return Ok(());
    };

    let max_stock = cfg.workshop_max_stock_per_kind;
    let work_per_unit = cfg.workshop_work_per_component_milli;

    // Resolve target component kind (`"auto"` picks the lowest-stocked canonical component whose inputs are available)
    let configured_target = world
        .assets
        .space_cities
        .get(ship_id)
        .map(|c| c.workshop_target_component.clone())
        .unwrap_or_else(default_workshop_target);

    let chosen_target: Option<String> = if configured_target == "auto" || configured_target.is_empty() {
        let Some(city) = world.assets.space_cities.get(ship_id) else {
            return Ok(());
        };
        let mut candidates: Vec<(String, u32)> = cfg
            .workshop_canonical_components
            .iter()
            .map(|k| {
                let cnt = city.shipboard_component_stock.get(k).copied().unwrap_or(0);
                (k.clone(), cnt)
            })
            .filter(|(_, cnt)| *cnt < max_stock)
            .collect();
        candidates.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
        candidates
            .into_iter()
            .find(|(k, _)| {
                let rec = workshop_recipe_for_component_with_params(world, cfg, k);
                workshop_inputs_available_for_one_unit(world, &ship_owner, &ship_location, city, &rec)
            })
            .map(|(k, _)| k)
    } else {
        let Some(city) = world.assets.space_cities.get(ship_id) else {
            return Ok(());
        };
        let cur_cnt = city
            .shipboard_component_stock
            .get(&configured_target)
            .copied()
            .unwrap_or(0);
        let rec = workshop_recipe_for_component_with_params(world, cfg, &configured_target);
        if cur_cnt < max_stock
            && workshop_inputs_available_for_one_unit(
                world,
                &ship_owner,
                &ship_location,
                city,
                &rec,
            )
        {
            Some(configured_target)
        } else {
            None
        }
    };

    let Some(target_kind) = chosen_target else {
        return Ok(());
    };
    let recipe = workshop_recipe_for_component_with_params(world, cfg, &target_kind);

    if let Some(city) = world.assets.space_cities.get_mut(ship_id) {
        city.workshop_progress_milli = city.workshop_progress_milli.saturating_add(daily_fab_milli);
    }

    let mut units_minted_today = 0u32;
    while units_minted_today < cfg.workshop_max_units_minted_per_day {
        let (prog, cur_cnt, can_pay_inputs) = {
            let Some(city) = world.assets.space_cities.get(ship_id) else {
                break;
            };
            let cnt = city
                .shipboard_component_stock
                .get(&target_kind)
                .copied()
                .unwrap_or(0);
            (
                city.workshop_progress_milli,
                cnt,
                workshop_inputs_available_for_one_unit(
                    world,
                    &ship_owner,
                    &ship_location,
                    city,
                    &recipe,
                ),
            )
        };
        if prog < work_per_unit {
            break;
        }
        if !can_pay_inputs || cur_cnt >= max_stock {
            if let Some(city) = world.assets.space_cities.get_mut(ship_id) {
                city.workshop_progress_milli = work_per_unit - 1;
            }
            break;
        }
        consume_workshop_inputs_for_one_unit(world, ship_id, &ship_owner, &ship_location, &recipe)?;
        if let Some(city) = world.assets.space_cities.get_mut(ship_id) {
            city.workshop_progress_milli -= work_per_unit;
            *city
                .shipboard_component_stock
                .entry(target_kind.clone())
                .or_insert(0) += 1;
            city.cur_month_components_fabricated =
                city.cur_month_components_fabricated.saturating_add(1);
            city.cumulative_components_fabricated =
                city.cumulative_components_fabricated.saturating_add(1);
            if let Some(f) = city.firms.get_mut(&ShipboardFirmKind::ShipboardComponentWorkshop) {
                f.last_monthly_spares_output =
                    Milli::from_int(city.cur_month_components_fabricated as i64);
            }
        }
        units_minted_today += 1;
    }

    Ok(())
}

/// Consume matching onboard `shipboard_component_stock` during `RefitShipInteriorFitOut` to offset
/// external material BOM demands (down to `0` when all changed cells are covered by onboard components!).
pub fn consume_shipboard_components_for_fitout_refit(
    world: &mut WorldV2,
    ship_id: &str,
    target_fitouts: &[FitOutKind],
    refit_demands: &mut BTreeMap<String, Milli>,
) -> u32 {
    if target_fitouts.is_empty() || refit_demands.is_empty() {
        return 0;
    }
    let Some(stock_snap) = world
        .assets
        .space_cities
        .get(ship_id)
        .map(|c| c.shipboard_component_stock.clone())
    else {
        return 0;
    };
    if stock_snap.values().all(|&v| v == 0) {
        return 0;
    }

    // Pre-map all stocked keys to their canonical family before mutating `world`
    let mut key_families: BTreeMap<String, &'static str> = BTreeMap::new();
    for k in stock_snap.keys() {
        if let Some(fam) = canonical_family_for_component_id(world, k) {
            key_families.insert(k.clone(), fam);
        }
    }

    let mut used = 0u32;
    if let Some(city) = world.assets.space_cities.get_mut(ship_id) {
        for &fo in target_fitouts {
            let want_family = canonical_workshop_component_for_fitout(fo);
            // 1. Exact canonical match first
            let picked_key = if city
                .shipboard_component_stock
                .get(want_family)
                .copied()
                .unwrap_or(0)
                > 0
            {
                Some(want_family.to_string())
            } else {
                // 2. Certified `comp_*` stock belonging to the same functional family
                city.shipboard_component_stock
                    .iter()
                    .find(|(k, &cnt)| {
                        cnt > 0 && key_families.get(k.as_str()).copied() == Some(want_family)
                    })
                    .map(|(k, _)| k.clone())
            };

            if let Some(k) = picked_key {
                if let Some(cnt) = city.shipboard_component_stock.get_mut(&k) {
                    *cnt = cnt.saturating_sub(1);
                    used += 1;
                }
            }
        }
        city.shipboard_component_stock.retain(|_, &mut cnt| cnt > 0);
    }

    let total_changed = target_fitouts.len() as u32;
    if used >= total_changed {
        refit_demands.clear();
    } else if used > 0 {
        let rem_num = (total_changed - used) as i64;
        let den = total_changed as i64;
        for qty in refit_demands.values_mut() {
            *qty = Milli(mul_div_ceil(qty.raw(), rem_num, den));
        }
        refit_demands.retain(|_, q| q.raw() > 0);
    }
    used
}

/// Consume onboard `shipboard_component_stock` during `ServiceNavalOverhaul` to offset hull/weapon/propulsion
/// overhaul `alloys` and `armor_plate` BOM demands via `scripts/v2/economy/space_city_rules.lua::plan_overhaul_component_consumption`!
pub fn consume_shipboard_components_for_naval_overhaul(
    world: &mut WorldV2,
    ship_id: &str,
    alloys_need: &mut Milli,
    armor_need: &mut Milli,
) -> u32 {
    let Some(stock_snap) = world
        .assets
        .space_cities
        .get(ship_id)
        .map(|c| c.shipboard_component_stock.clone())
    else {
        return 0;
    };
    if stock_snap.is_empty()
        || stock_snap.values().all(|&v| v == 0)
        || (alloys_need.raw() <= 0 && armor_need.raw() <= 0)
    {
        return 0;
    }

    let mut stock_json = serde_json::Map::new();
    for (k, cnt) in &stock_snap {
        if *cnt > 0 {
            stock_json.insert(k.clone(), serde_json::json!(*cnt as i64));
        }
    }
    let ctx = serde_json::json!({
        "stock": stock_json,
        "alloys_need_milli": alloys_need.raw(),
        "armor_need_milli": armor_need.raw(),
    });
    let Ok(plan) = crate::v2::policy_host::eval_world_lua_policy(
        world,
        "economy/space_city_rules.lua",
        "plan_overhaul_component_consumption",
        &ctx,
    ) else {
        return 0;
    };

    let used = plan
        .get("total_used")
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(0)
        .max(0) as u32;
    if used == 0 {
        return 0;
    }
    *alloys_need = Milli(
        plan.get("alloys_need_after_milli")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or_else(|| alloys_need.raw())
            .max(0),
    );
    *armor_need = Milli(
        plan.get("armor_need_after_milli")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or_else(|| armor_need.raw())
            .max(0),
    );

    if let Some(city) = world.assets.space_cities.get_mut(ship_id) {
        if let Some(consumed_arr) = plan.get("consumed").and_then(serde_json::Value::as_array) {
            for item in consumed_arr {
                let Some(key) = item.get("key").and_then(serde_json::Value::as_str) else {
                    continue;
                };
                let cnt_used = item
                    .get("used")
                    .and_then(serde_json::Value::as_i64)
                    .unwrap_or(0)
                    .max(0) as u32;
                if cnt_used > 0 {
                    if let Some(slot) = city.shipboard_component_stock.get_mut(key) {
                        *slot = slot.saturating_sub(cnt_used);
                    }
                }
            }
        }
        city.shipboard_component_stock.retain(|_, &mut cnt| cnt > 0);
    }
    used
}

/// Authoritative handler for `SeatCommand::ConfigureShipboardWorkshop`.
pub fn configure_shipboard_workshop(
    world: &mut WorldV2,
    seat: &Seat,
    ship_id: &str,
    target_component_kind: &str,
    enabled: bool,
) -> Result<String, CoreError> {
    let rules_data = world.data_arc();
    let clean_target = target_component_kind.trim();
    let canonical_components = canonical_workshop_components_from_world(world);
    let is_valid_target = clean_target == "auto"
        || canonical_components.iter().any(|k| k == clean_target)
        || canonical_family_for_component_id(world, clean_target).is_some();
    if !is_valid_target {
        return Err(CoreError::InvalidAction(format!(
            "无效的随舰车间目标部件 `{clean_target}`（可选: auto | propulsion_kit | fire_control_module | turret_assembly | specialty_hold_rig 或已认证的 comp_* 部件编号）"
        )));
    }

    let ship = world
        .assets
        .ships
        .get(ship_id)
        .cloned()
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到舰船: {ship_id}")))?;

    match seat {
        Seat::Lord { polity_id } => {
            if ship.owner != OwnerId::Polity(polity_id.clone()) {
                return Err(CoreError::InvalidAction(
                    "领主席位仅可配置本国皇家舰队直属巨舰的随舰精密部件车间".into(),
                ));
            }
            if let Some(fid) = ship.fleet_id.as_deref() {
                let is_private_house = world
                    .polities
                    .get(polity_id)
                    .and_then(|p| p.fleets.get(fid))
                    .is_some_and(|f| f.owner_house.is_some());
                if is_private_house {
                    return Err(CoreError::InvalidAction(
                        "贵族私军舰船由封臣世家自主统辖，中央不可直接干预其随舰部件车间排产".into(),
                    ));
                }
            }
        }
        Seat::Corp { corp_id } => {
            if ship.owner != OwnerId::Corp(corp_id.clone()) {
                return Err(CoreError::InvalidAction(
                    "造船公司席位仅可配置本公司自营巨舰的随舰精密部件车间".into(),
                ));
            }
        }
        Seat::System => {}
    }

    let macro_st = ship_blocks::resolve_ship_macro_state(world, ship_id);
    let (has_cap_titan, ws_cells) = match macro_st.as_ref() {
        Some((lay, _)) => {
            let ok_chassis =
                FitOutKind::ShipboardComponentWorkshop.is_chassis_compatible_with_data(&rules_data, lay.chassis);
            let cnt = lay
                .blocks
                .iter()
                .filter(|b| {
                    b.fitout == Some(FitOutKind::ShipboardComponentWorkshop)
                        && b.shell == ship_blocks::HullShellKind::OpenMegaBay
                })
                .count();
            (ok_chassis, cnt)
        }
        None => (false, 0),
    };
    if !has_cap_titan || ws_cells == 0 {
        return Err(CoreError::InvalidAction(format!(
            "舰船「{}」未在大型主力舰 (Capital) 或泰坦巨舰 (Titan) 的通高巨舱安装「随舰精密部件生产车间」",
            ship.name
        )));
    }

    ensure_ship_space_city_initialized(world, ship_id);
    if let Some(city) = world.assets.space_cities.get_mut(ship_id) {
        city.workshop_target_component = clean_target.to_string();
        city.workshop_enabled = enabled;
    }

    let state_lbl = if enabled { "已启用排产" } else { "已停炉封存" };
    Ok(format!(
        "已更新巨舰「{}」随舰精密部件生产车间 ({ws_cells} 舱格)：{} · 目标组件【{}】",
        ship.name,
        state_lbl,
        workshop_component_label_zh(clean_target)
    ))
}

// ============================= SeatCommand Handler =============================

/// Authoritative handler for `SeatCommand::ConfigureShipSpaceCity`.
/// Allowed for `Seat::Lord` on own polity ships and `Seat::Corp` on own corp ships.
pub fn configure_ship_space_city(
    world: &mut WorldV2,
    seat: &Seat,
    ship_id: &str,
    resupply_policy: &str,
    promenade_rent_bp: u16,
    onboard_factory_mode: &str,
) -> Result<String, CoreError> {
    let cfg = SpaceCityDailyParams::from_world(world);
    if promenade_rent_bp > cfg.max_promenade_rent_bp {
        return Err(CoreError::InvalidAction(format!(
            "商业街舱位租金与消费税率不可超过 {} bp ({}.{}%)",
            cfg.max_promenade_rent_bp,
            cfg.max_promenade_rent_bp / 100,
            (cfg.max_promenade_rent_bp % 100) / 10
        )));
    }
    let parsed_policy = ResupplyPolicy::parse_str(resupply_policy)?;
    let parsed_factory = OnboardFactoryMode::parse_str(onboard_factory_mode)?;

    let ship = world
        .assets
        .ships
        .get(ship_id)
        .cloned()
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到舰船: {ship_id}")))?;

    match seat {
        Seat::Lord { polity_id } => {
            if ship.owner != OwnerId::Polity(polity_id.clone()) {
                return Err(CoreError::InvalidAction(
                    "领主席位仅可配置本国皇家舰队直属舰船的太空舰城策略".into(),
                ));
            }
            if let Some(fid) = ship.fleet_id.as_deref() {
                let is_private_house = world
                    .polities
                    .get(polity_id)
                    .and_then(|p| p.fleets.get(fid))
                    .is_some_and(|f| f.owner_house.is_some());
                if is_private_house {
                    return Err(CoreError::InvalidAction(
                        "贵族私军舰船由封臣世家自主统辖，中央不可直接改设其舰内税租策略".into(),
                    ));
                }
            }
        }
        Seat::Corp { corp_id } => {
            if ship.owner != OwnerId::Corp(corp_id.clone()) {
                return Err(CoreError::InvalidAction(
                    "造船公司席位仅可配置本公司自营舰船的太空舰城策略".into(),
                ));
            }
        }
        Seat::System => {}
    }

    ensure_ship_space_city_initialized(world, ship_id);
    if let Some(city) = world.assets.space_cities.get_mut(ship_id) {
        city.resupply_policy = parsed_policy;
        city.promenade_rent_bp = promenade_rent_bp;
        city.onboard_factory_mode = parsed_factory;
    }

    Ok(format!(
        "已更新「{}」太空舰城运行宪章：补给【{}】· 商业街租税 {}.{}% · 随舰工坊【{}】",
        ship.name,
        parsed_policy.label_zh(),
        promenade_rent_bp / 100,
        (promenade_rent_bp % 100) / 10,
        parsed_factory.label_zh()
    ))
}

// ============================= SeatView Projection =============================

pub fn project_ship_space_city_for_seat(
    world: &WorldV2,
    seat: &Seat,
    ship_id: &str,
) -> Option<ViewShipSpaceCity> {
    let ship = world.assets.ships.get(ship_id)?;
    let visible = match seat {
        Seat::System => true,
        Seat::Lord { polity_id } => ship.owner == OwnerId::Polity(polity_id.clone()),
        Seat::Corp { corp_id } => {
            let host_pol = world
                .corps
                .get(corp_id)
                .map(|c| c.host_polity_id.as_str())
                .unwrap_or(world.player_polity_id.as_str());
            ship.owner == OwnerId::Corp(corp_id.clone())
                || (ship.owner == OwnerId::Polity(host_pol.to_string())
                    && world.charter.audit_right)
        }
    };
    if !visible {
        return None;
    }
    Some(project_ship_space_city(world, ship_id))
}

pub fn project_ship_space_city(world: &WorldV2, ship_id: &str) -> ViewShipSpaceCity {
    let cfg = SpaceCityDailyParams::from_world(world);
    let counts = ship_role_person_counts(world, ship_id);
    let total_persons = counts.0 + counts.1 + counts.2 + counts.3 + counts.4;
    let role_breakdown = role_breakdown_map(counts);

    let macro_st = ship_blocks::resolve_ship_macro_state(world, ship_id);
    let chassis = macro_st.as_ref().map(|(l, _)| l.chassis);
    let city_tier_label_zh = match chassis {
        Some(BlockChassisTier::Titan) => "星海移动都会 · 泰坦巨舰城".to_string(),
        Some(BlockChassisTier::Capital) => "太空移动城市 · 主力巨舰".to_string(),
        Some(BlockChassisTier::Medium) => "远洋舰载城镇 · 中型舰".to_string(),
        Some(BlockChassisTier::Small) => "战术勤务舰组 · 小型艇".to_string(),
        None => {
            if total_persons >= cfg.tier_titan_ark_persons {
                "星海移动都会 · 百万级方舟".to_string()
            } else if total_persons >= cfg.tier_capital_city_persons {
                "太空移动城市 · 主力舰城".to_string()
            } else if total_persons >= cfg.tier_medium_town_persons {
                "远洋舰载城镇 · 巡航舰".to_string()
            } else {
                "标准执勤舰组".to_string()
            }
        }
    };

    let needs = compute_ship_daily_supply_needs_with_params(world, ship_id, false, &cfg);
    let city_opt = world.assets.space_cities.get(ship_id);

    let policy = city_opt
        .map(|c| c.resupply_policy)
        .unwrap_or(ResupplyPolicy::Standard);
    let cap_days = policy
        .target_days_with_params(&cfg)
        .max(cfg.target_days_standard);
    let food_cap = Milli(needs.food_milli.raw().saturating_mul(cap_days).max(1_000));
    let cg_cap = Milli(
        needs
            .consumer_goods_milli
            .raw()
            .saturating_mul(cap_days)
            .max(1_000),
    );
    let prop_cap = Milli(
        needs
            .propellant_milli
            .raw()
            .saturating_mul(cap_days)
            .max(1_000),
    );
    let spares_cap = Milli(
        needs
            .repair_spares_milli
            .raw()
            .saturating_mul(cap_days)
            .max(1_000),
    );

    let init_days = cfg.commissioning_supply_days;
    let hold = city_opt
        .map(|c| c.supply_hold.clone())
        .unwrap_or_else(|| ShipSupplyHold {
            food_days_milli: Milli(needs.food_milli.raw().saturating_mul(init_days)),
            consumer_goods_milli: Milli(needs.consumer_goods_milli.raw().saturating_mul(init_days)),
            propellant_milli: Milli(needs.propellant_milli.raw().saturating_mul(init_days)),
            repair_spares_milli: Milli(needs.repair_spares_milli.raw().saturating_mul(init_days)),
            ordnance_milli: needs.ordnance_cap_milli,
            industrial_feedstock_milli: Milli::ZERO,
        });

    let cargo_cap = world
        .assets
        .ships
        .get(ship_id)
        .map(|s| Milli(s.specs.cargo_cap_milli.max(0)))
        .unwrap_or(Milli::ZERO);
    let trade_hold = city_opt
        .map(|c| c.trade_cargo_hold.clone())
        .unwrap_or(ShipTradeCargoHold {
            commodities: BTreeMap::new(),
            capacity_milli: cargo_cap,
        });
    let trade_loaded = trade_hold.total_loaded();

    let supply_days_left_milli = if needs.food_milli.raw() <= 0 {
        cfg.target_days_standard.saturating_mul(1_000)
    } else {
        mul_div_floor(hold.food_days_milli.raw(), 1_000, needs.food_milli.raw())
    };
    let supply_days_left = (supply_days_left_milli / 1_000).clamp(0, 999) as u32;

    let morale_bp = city_opt
        .map(|c| c.morale_bp)
        .unwrap_or(cfg.default_morale_bp);
    let rent_bp = city_opt
        .map(|c| c.promenade_rent_bp)
        .unwrap_or(cfg.default_promenade_rent_bp);
    let factory_mode = city_opt
        .map(|c| c.onboard_factory_mode)
        .unwrap_or(OnboardFactoryMode::Auto);

    let firms: Vec<ShipboardFirmEntry> = city_opt
        .map(|c| c.firms.values().cloned().collect())
        .unwrap_or_default();
    let shipfirm_cash = world.ledger.balance(&shipfirm_account(ship_id));

    let pick_metric = |cur: Milli, last: Milli| -> Milli {
        if cur > Milli::ZERO {
            cur
        } else {
            last
        }
    };
    let promenade_monthly_income = city_opt
        .map(|c| pick_metric(c.cur_month_promenade_owner_income, c.last_month_promenade_owner_income))
        .unwrap_or(Milli::ZERO);
    let promenade_gross_revenue = city_opt
        .map(|c| pick_metric(c.cur_month_promenade_gross, c.last_month_promenade_gross))
        .unwrap_or(Milli::ZERO);
    let civilian_monthly_wages = city_opt
        .map(|c| pick_metric(c.cur_month_civilian_wages, c.last_month_civilian_wages))
        .unwrap_or(Milli::ZERO);
    let military_monthly_stipend = city_opt
        .map(|c| pick_metric(c.cur_month_military_stipend, c.last_month_military_stipend))
        .unwrap_or(Milli::ZERO);
    let factory_spares_output = city_opt
        .map(|c| pick_metric(c.cur_month_spares_output, c.last_month_spares_output))
        .unwrap_or(Milli::ZERO);
    let factory_ordnance_output = city_opt
        .map(|c| pick_metric(c.cur_month_ordnance_output, c.last_month_ordnance_output))
        .unwrap_or(Milli::ZERO);
    let refinery_propellant_output = city_opt
        .map(|c| pick_metric(c.cur_month_propellant_output, c.last_month_propellant_output))
        .unwrap_or(Milli::ZERO);
    let deep_space_hp_repaired_milli = city_opt
        .map(|c| {
            if c.cur_month_hp_repaired_milli > 0 {
                c.cur_month_hp_repaired_milli
            } else {
                c.last_month_hp_repaired_milli
            }
        })
        .unwrap_or(0);

    let pc = city_opt.and_then(|c| c.last_port_call.as_ref());
    let starport_bottlenecked = pc.is_some_and(|r| r.starport_bottlenecked);
    let subsistence_floor_hit = pc.is_some_and(|r| r.subsistence_floor_hit);
    let cash_constrained = pc.is_some_and(|r| r.cash_constrained);

    let status_note_zh = if cash_constrained {
        "船东账户余额不足，过境星港无法足额采购补给".to_string()
    } else if starport_bottlenecked && subsistence_floor_hit {
        "受限于殖民星 30 日民生保底口粮红线与星港装卸吞吐上限，建议转靠大型星港物流枢纽".to_string()
    } else if subsistence_floor_hit {
        "停靠星已触发 30 日民生保底口粮保护，禁止继续买穿当地平民余粮".to_string()
    } else if starport_bottlenecked {
        "停靠星港泊位日装卸吞吐达到上限，巨舰正按泊位上限分日补给".to_string()
    } else if supply_days_left < cfg.low_supply_warning_days {
        format!(
            "舰用补给专仓余量低于 {} 日，请尽快靠泊开放星港补充",
            cfg.low_supply_warning_days
        )
    } else {
        "舰用补给专仓与贸易货仓严格隔离，舰城生态运转正常".to_string()
    };

    let (ws_total_cells, ws_intact_cells, ws_daily_fab_milli) =
        inspect_ship_component_workshop_capacity_with_params(world, ship_id, &cfg);
    let ws_enabled = city_opt.map(|c| c.workshop_enabled).unwrap_or(true);
    let ws_target = city_opt
        .map(|c| c.workshop_target_component.clone())
        .unwrap_or_else(default_workshop_target);
    let ws_target_zh = workshop_component_label_zh(&ws_target);
    let ws_prog = city_opt.map(|c| c.workshop_progress_milli).unwrap_or(0);
    let ind_hold = city_opt
        .map(|c| c.industrial_hold.clone())
        .unwrap_or_default();
    let ind_cap_mult = if policy == ResupplyPolicy::ExpeditionMax {
        cfg.expedition_feedstock_mult
    } else {
        1
    };
    let ind_cap_per_res = Milli(
        (ws_total_cells as i64) * cfg.workshop_ind_hold_per_cell_milli * ind_cap_mult,
    );
    let comp_stock = city_opt
        .map(|c| c.shipboard_component_stock.clone())
        .unwrap_or_default();
    let monthly_comp_fab = city_opt
        .map(|c| {
            if c.cur_month_components_fabricated > 0 {
                c.cur_month_components_fabricated
            } else {
                c.last_month_components_fabricated
            }
        })
        .unwrap_or(0);
    let cum_comp_fab = city_opt
        .map(|c| c.cumulative_components_fabricated)
        .unwrap_or(0);
    let cum_refit_saved = city_opt
        .map(|c| c.cumulative_refit_bom_saved)
        .unwrap_or(Milli::ZERO);

    ViewShipSpaceCity {
        ship_id: ship_id.to_string(),
        city_tier_label_zh,
        total_persons,
        role_breakdown,
        supply_days_left,
        supply_days_left_milli,
        morale_bp,
        resupply_policy: policy.as_str().to_string(),
        resupply_policy_label_zh: policy.label_zh().to_string(),
        promenade_rent_bp: rent_bp,
        onboard_factory_mode: factory_mode.as_str().to_string(),
        onboard_factory_mode_label_zh: factory_mode.label_zh().to_string(),
        supply_hold: hold,
        food_cap_milli: food_cap,
        consumer_goods_cap_milli: cg_cap,
        propellant_cap_milli: prop_cap,
        repair_spares_cap_milli: spares_cap,
        ordnance_cap_milli: needs.ordnance_cap_milli,
        feedstock_cap_milli: needs.feedstock_cap_milli.max(Milli::from_int(1)),
        trade_cargo_hold: trade_hold,
        trade_cargo_loaded_milli: trade_loaded,
        firms,
        shipfirm_cash,
        promenade_monthly_income,
        promenade_gross_revenue,
        civilian_monthly_wages,
        military_monthly_stipend,
        factory_spares_output,
        factory_ordnance_output,
        refinery_propellant_output,
        deep_space_hp_repaired_milli,
        last_port_call_planet: pc.map(|r| r.planet_id.clone()),
        last_port_call_planet_name: pc.map(|r| r.planet_name.clone()),
        last_port_call_day: pc.map(|r| r.day),
        last_port_call_spent: pc.map(|r| r.total_spent).unwrap_or(Milli::ZERO),
        last_port_call_harbour_dues: pc.map(|r| r.harbour_dues_paid).unwrap_or(Milli::ZERO),
        last_port_call_loaded_milli: pc.map(|r| r.total_tonnage_loaded).unwrap_or(Milli::ZERO),
        last_port_call_berth_cap_milli: pc.map(|r| r.starport_daily_cap).unwrap_or(Milli::ZERO),
        starport_bottlenecked,
        subsistence_floor_hit,
        cash_constrained,
        status_note_zh,
        component_workshop_cells: ws_total_cells,
        intact_workshop_cells: ws_intact_cells,
        workshop_enabled: ws_enabled,
        workshop_target_component: ws_target,
        workshop_target_component_zh: ws_target_zh,
        workshop_progress_milli: ws_prog,
        workshop_daily_fab_milli: ws_daily_fab_milli,
        industrial_hold: ind_hold,
        industrial_hold_cap_per_res_milli: ind_cap_per_res,
        shipboard_component_stock: comp_stock,
        monthly_components_fabricated: monthly_comp_fab,
        cumulative_components_fabricated: cum_comp_fab,
        cumulative_refit_bom_saved: cum_refit_saved,
    }
}

// ============================= Unit Tests =============================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::v2::ai::V2AiWeights;
    use crate::v2::corporate_market;
    use crate::v2::engine::{apply_command, new_world_v2, step_day_v2};
    use crate::v2::planetary::init_new_colony_development;
    use crate::v2::projection::project_both_seats;
    use crate::v2::ship_blocks::{
        evaluate_macro_block_layout, synthesize_preset_layout, HullShellKind, MacroBlockPlacement,
    };
    use crate::v2::ship_cohorts::{embark_persons_to_ship, verify_all_ship_cohorts_conserved};
    use crate::v2::types::{
        CommandEnvelope, GalaxySpec, HouseStance, NobleHouse, PlanetGovRecord, PlanetPopPool,
        V2RulesConfig,
    };

    fn make_space_city_test_world() -> WorldV2 {
        let spec = GalaxySpec {
            map_seed: "phase2_space_city_seed".into(),
            system_count: 24,
            empire_count: 2,
            use_static_test_map: false,
        };
        new_world_v2(
            "room_space_city".into(),
            &spec,
            "星穹皇室".into(),
            "星港垄断重工".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap()
    }

    /// Build a custom Capital (`12` cells) or Titan (`16` cells) Space-City layout with
    /// `StarCommercialPromenade`, `ShipboardArmsFactory`, `HeavyOreSolarRefinery`, and `CivilianHabitatCity`
    /// and register + embark exact conserved `OriginCohort` persons from `origin_planet`!
    fn spawn_populated_space_city_ship(
        world: &mut WorldV2,
        polity_id: &str,
        origin_planet: &str,
        owner: OwnerId,
        location: LocationId,
        chassis: BlockChassisTier,
        naval_crew: i64,
        marines: i64,
        civilians: i64,
        passengers: i64,
    ) -> ShipId {
        let mut layout = synthesize_preset_layout(chassis, "armed_merchantman");
        // Ensure all 4 space-city interior packages are fitted cleanly on compatible shells:
        // OpenMegaBay -> StarCommercialPromenade, ShipboardArmsFactory, HeavyOreSolarRefinery
        // HoneycombCellDeck -> CivilianHabitatCity
        let mut open_assigned = 0usize;
        for blk in &mut layout.blocks {
            match blk.shell {
                HullShellKind::OpenMegaBay => {
                    blk.fitout = Some(match open_assigned {
                        0 => FitOutKind::StarCommercialPromenade,
                        1 => FitOutKind::ShipboardArmsFactory,
                        2 => FitOutKind::HeavyOreSolarRefinery,
                        _ => FitOutKind::BulkCargoRacks,
                    });
                    open_assigned += 1;
                }
                HullShellKind::HoneycombCellDeck => {
                    blk.fitout = Some(FitOutKind::CivilianHabitatCity);
                }
                _ => {}
            }
        }
        // Guarantee at least 1 cell each of Promenade, ArmsFactory, Refinery, HabitatCity
        if open_assigned < 3 {
            layout.blocks.push(MacroBlockPlacement {
                anchor_cell: 3,
                span_rows: 1,
                span_cols: 1,
                shell: HullShellKind::OpenMegaBay,
                fitout: Some(FitOutKind::HeavyOreSolarRefinery),
            });
        }
        let eval = evaluate_macro_block_layout(world.corps.get(&world.player_corp_id), &layout);
        let mut specs = eval.synthesized_specs.clone();
        specs.crew_nominal = u32::try_from(naval_crew.max(100)).unwrap_or(u32::MAX);
        specs.crew_min = (specs.crew_nominal + 1) / 2;

        // Expand `origin_planet` pool cleanly (demographic setup before embarkation so conservation holds 100%)
        {
            let add_mil = naval_crew + marines;
            let add_civ = civilians + passengers;
            let pol = world.polities.get_mut(polity_id).unwrap();
            let pool = pol
                .pop_pools
                .entry(origin_planet.to_string())
                .or_insert_with(PlanetPopPool::default);
            pool.naval_reserve_persons += add_mil;
            pool.civilian_persons += add_civ;
            if let Some(pl) = world.galaxy.planets.get_mut(origin_planet) {
                pl.population += (add_mil + add_civ) / PERSONS_PER_POP;
            }
        }

        let ship_id = world.ids.alloc("shp_city");
        world
            .assets
            .register_ship(ShipInstance {
                id: ship_id.clone(),
                name: if chassis == BlockChassisTier::Titan {
                    "天穹皇冠号泰坦移动都会".into()
                } else {
                    "远航执政官号主力舰城".into()
                },
                owner,
                blueprint_id: "bp_battleship_mk1".into(),
                hp_milli: specs.max_hp_milli,
                remaining_dv_milli: specs.delta_v_milli,
                specs,
                crew_assigned: 0,
                training_bp: 10_000,
                fuel_ratio_bp: 10_000,
                supply_ratio_bp: 10_000,
                location,
                fleet_id: None,
                damage_remainder: 0,
                age_months: 0,
                origin: None,
            })
            .unwrap();
        world
            .assets
            .ship_block_layouts
            .insert(ship_id.clone(), layout);
        world.assets.ship_block_evals.insert(ship_id.clone(), eval);

        if naval_crew > 0 {
            embark_persons_to_ship(
                world,
                polity_id,
                origin_planet,
                &ship_id,
                ShipCohortRole::NavalCrew,
                naval_crew,
            )
            .unwrap();
        }
        if marines > 0 {
            embark_persons_to_ship(
                world,
                polity_id,
                origin_planet,
                &ship_id,
                ShipCohortRole::Marine,
                marines,
            )
            .unwrap();
        }
        if civilians > 0 {
            embark_persons_to_ship(
                world,
                polity_id,
                origin_planet,
                &ship_id,
                ShipCohortRole::Civilian,
                civilians,
            )
            .unwrap();
        }
        if passengers > 0 {
            embark_persons_to_ship(
                world,
                polity_id,
                origin_planet,
                &ship_id,
                ShipCohortRole::Passenger,
                passengers,
            )
            .unwrap();
        }

        ensure_ship_space_city_initialized(world, &ship_id);
        verify_all_ship_cohorts_conserved(world).unwrap();
        ship_id
    }

    #[test]
    fn capital_250k_and_titan_2m_port_call_frontier_subsistence_and_berth_cap_vs_12_district_orbital_hub() {
        let mut world = make_space_city_test_world();
        let pid = world.player_polity_id.clone();
        let cap_planet_id = world.polities[&pid].capital_planet_id.clone();
        let init_ext_flow = world.ledger.cumulative_external_flow;

        // Transfer plenty of real Credits from DomesticCorpPool + Households to player Corp so Corp
        // owns both ships and pays real money (zero External minting!).
        let corp_id = world.player_corp_id.clone();
        let corp_acc = AccountId::Corp(corp_id.clone());
        let hh_transfer = Milli::from_int(11_000);
        world
            .ledger
            .transfer(
                AccountId::Households(pid.clone()),
                corp_acc.clone(),
                hh_transfer,
                "test_seed_corp_fleet_budget",
                None,
            )
            .unwrap();

        // Pick two distinct habitable planets to configure as:
        // (A) 4-district frontier colony (`8,000` residents, 0 OrbitalTradeHub)
        // (B) 12-district developed OrbitalTradeHub Lv.3 fief (`120,000` residents, ruled by NobleHouse `house_port`)
        let candidate_planets: Vec<PlanetId> = world
            .galaxy
            .planets
            .values()
            .filter(|p| p.id != cap_planet_id && p.habitable)
            .take(2)
            .map(|p| p.id.clone())
            .collect();
        assert_eq!(candidate_planets.len(), 2);
        let frontier_pid = candidate_planets[0].clone();
        let hub_pid = candidate_planets[1].clone();

        // Configure (A) Small 4-district Frontier Colony (8,000 persons = 800 pop)
        let frontier_sys = {
            let pl = world.galaxy.planets.get_mut(&frontier_pid).unwrap();
            pl.owner_polity = Some(pid.clone());
            pl.stage = ColonizationStage::Operational;
            pl.population = 800; // 8,000 natural persons
            pl.dev.districts.clear();
            pl.dev.buildings.clear();
            pl.dev.civic_projects.clear();
            init_new_colony_development(pl); // 1 City + 1 Mining + 1 Energy + 1 Agri = 4 districts
            pl.system_id.clone()
        };
        if let Some(s) = world.galaxy.systems.get_mut(&frontier_sys) {
            s.owner_polity = Some(pid.clone());
            s.occupied_by = None;
            s.blockaded_days = 0;
        }
        world
            .polities
            .get_mut(&pid)
            .unwrap()
            .pop_pools
            .insert(
                frontier_pid.clone(),
                PlanetPopPool {
                    civilian_persons: 8_000,
                    ..Default::default()
                },
            );
        corporate_market::ensure_planet_firms_funded(&mut world, &pid, &frontier_pid, false, false)
            .unwrap();
        // Give frontier AgriFood 24.0 food (30-day floor for 8,000 civilians is 16.32 food -> only 7.68 surplus!)
        // and plenty of energy/alloys so total demand ALSO hits the 4-district starport daily berth cap (26.0 tons/day)!
        {
            let pl = world.galaxy.planets.get_mut(&frontier_pid).unwrap();
            pl.dev
                .firms
                .get_mut(&FirmSector::AgriFood)
                .unwrap()
                .output_inventory
                .insert("food".into(), Milli::from_int(24));
            pl.dev
                .firms
                .get_mut(&FirmSector::LightConsumer)
                .unwrap()
                .output_inventory
                .insert("consumer_goods".into(), Milli::from_int(15)); // floor = 12.0 -> only 3.0 surplus!
            pl.dev
                .firms
                .get_mut(&FirmSector::EnergyGrid)
                .unwrap()
                .output_inventory
                .insert("energy".into(), Milli::from_int(200));
            pl.dev
                .firms
                .get_mut(&FirmSector::HeavyAlloy)
                .unwrap()
                .output_inventory
                .insert("alloys".into(), Milli::from_int(200));
        }

        // Configure (B) Developed 12-district Planet with `OrbitalTradeHub` Lv.3 ruled by `NobleHouse("house_port")`
        let hub_sys = {
            let pl = world.galaxy.planets.get_mut(&hub_pid).unwrap();
            pl.owner_polity = Some(pid.clone());
            pl.stage = ColonizationStage::Operational;
            pl.population = 12_000; // 120,000 natural persons
            pl.dev.max_districts = 16;
            pl.dev.districts.clear();
            pl.dev.districts.insert(PlanetDistrictKind::City, 6);
            pl.dev.districts.insert(PlanetDistrictKind::Mining, 3);
            pl.dev.districts.insert(PlanetDistrictKind::Energy, 1);
            pl.dev.districts.insert(PlanetDistrictKind::Agri, 2); // 6+3+1+2 = 12 districts!
            pl.dev.buildings = vec![
                PlanetBuildingKind::AlloyFoundry,
                PlanetBuildingKind::ConsumerPlant,
                PlanetBuildingKind::HiTechFab,
            ];
            pl.dev
                .civic_projects
                .insert(ImperialProjectKind::OrbitalTradeHub, 3);
            pl.system_id.clone()
        };
        if let Some(s) = world.galaxy.systems.get_mut(&hub_sys) {
            s.owner_polity = Some(pid.clone());
            s.occupied_by = None;
            s.blockaded_days = 0;
        }
        world.polities.get_mut(&pid).unwrap().pop_pools.insert(
            hub_pid.clone(),
            PlanetPopPool {
                civilian_persons: 120_000,
                ..Default::default()
            },
        );
        world.governance.houses.insert(
            "house_port".into(),
            NobleHouse {
                id: "house_port".into(),
                polity_id: pid.clone(),
                name: "星港大公家族".into(),
                crest_color: "#f59e0b".into(),
                planet_id: hub_pid.clone(),
                head_name: "奥古斯都一世".into(),
                generation: 1,
                handovers_completed: 0,
                next_handover_month: 60,
                loyalty_bp: 8_500,
                stance: HouseStance::Loyal,
                defiant_months: 0,
                appease_count: 0,
                honors_bp: 0,
                tax_arrears: Milli::ZERO,
                last_monthly_retention: Milli::ZERO,
                fleet_id: None,
            },
        );
        world.governance.planets.insert(
            hub_pid.clone(),
            PlanetGovRecord {
                planet_id: hub_pid.clone(),
                governance: PlanetGovernance::FeudalFief {
                    house_id: "house_port".into(),
                    due_bp: 3_000,
                },
                cached_hops: 1,
                effective_hops: 1,
                blockade_hysteresis_months: 0,
                turnover_penalty_months: 0,
                kickback_refused_months: 0,
                last_tax_gross: Milli::ZERO,
                last_tax_remitted: Milli::ZERO,
                last_admin_cost: Milli::ZERO,
            },
        );
        corporate_market::ensure_planet_firms_funded(&mut world, &pid, &hub_pid, false, false)
            .unwrap();
        {
            let pl = world.galaxy.planets.get_mut(&hub_pid).unwrap();
            pl.dev
                .firms
                .get_mut(&FirmSector::AgriFood)
                .unwrap()
                .output_inventory
                .insert("food".into(), Milli::from_int(8_000));
            pl.dev
                .firms
                .get_mut(&FirmSector::LightConsumer)
                .unwrap()
                .output_inventory
                .insert("consumer_goods".into(), Milli::from_int(4_000));
            pl.dev
                .firms
                .get_mut(&FirmSector::EnergyGrid)
                .unwrap()
                .output_inventory
                .insert("energy".into(), Milli::from_int(4_000));
            pl.dev
                .firms
                .get_mut(&FirmSector::HeavyAlloy)
                .unwrap()
                .output_inventory
                .insert("alloys".into(), Milli::from_int(2_000));
            pl.dev
                .firms
                .get_mut(&FirmSector::Mining)
                .unwrap()
                .output_inventory
                .insert("minerals".into(), Milli::from_int(2_000));
        }

        // Spawn a 250,000-person Capital ship AND a 2,000,000-person Titan owned by player Corp!
        let cap_ship_id = spawn_populated_space_city_ship(
            &mut world,
            &pid,
            &cap_planet_id,
            OwnerId::Corp(corp_id.clone()),
            LocationId::System(frontier_sys.clone()),
            BlockChassisTier::Capital,
            2_000,
            18_000,
            210_000,
            20_000, // = 250,000 persons!
        );
        let titan_ship_id = spawn_populated_space_city_ship(
            &mut world,
            &pid,
            &cap_planet_id,
            OwnerId::Corp(corp_id.clone()),
            LocationId::System(frontier_sys.clone()),
            BlockChassisTier::Titan,
            6_000,
            144_000,
            1_700_000,
            150_000, // = 2,000,000 persons!
        );
        assert_eq!(
            ship_cohorts::total_shipboard_persons(&world, &cap_ship_id),
            250_000
        );
        assert_eq!(
            ship_cohorts::total_shipboard_persons(&world, &titan_ship_id),
            2_000_000
        );

        // Drain both ships' `supply_hold` to near-empty (2 days left) while placing commercial
        // food in `trade_cargo_hold` to verify strict dual-hold isolation!
        for sid in [&cap_ship_id, &titan_ship_id] {
            let city = world.assets.space_cities.get_mut(sid).unwrap();
            city.supply_hold = ShipSupplyHold::default();
            city.trade_cargo_hold
                .commodities
                .insert("food".into(), Milli::from_int(300));
        }

        // --- STEP 1: PortCall at Small 4-District Frontier Colony ---
        let mut frontier_berth_used = BTreeMap::new();
        let rec_cap_frontier = execute_ship_port_call_resupply(
            &mut world,
            &cap_ship_id,
            &frontier_pid,
            &mut frontier_berth_used,
        )
        .unwrap();
        let rec_titan_frontier = execute_ship_port_call_resupply(
            &mut world,
            &titan_ship_id,
            &frontier_pid,
            &mut frontier_berth_used,
        )
        .unwrap();

        // Verify Guard 1 (30-day Civilian Subsistence Floor):
        let frontier_food_after = world.galaxy.planets[&frontier_pid].dev.firms
            [&FirmSector::AgriFood]
            .output_inventory["food"];
        let frontier_cg_after = world.galaxy.planets[&frontier_pid].dev.firms
            [&FirmSector::LightConsumer]
            .output_inventory["consumer_goods"];
        assert!(
            rec_cap_frontier.subsistence_floor_hit,
            "250k Capital ship must hit 4-district colony's 30-day civilian subsistence floor"
        );
        assert_eq!(
            frontier_food_after,
            rec_cap_frontier.planet_food_subsistence_floor,
            "Colony food stock ({}) must stop exactly at 30-day subsistence floor ({}) — ZERO local starvation!",
            frontier_food_after.raw(),
            rec_cap_frontier.planet_food_subsistence_floor.raw()
        );
        assert!(
            frontier_cg_after >= rec_cap_frontier.planet_cg_subsistence_floor,
            "Colony consumer_goods stock must never drop below 30-day civilian subsistence floor"
        );

        // Verify Guard 2 (Starport Daily Berth Throughput Cap = 26.0 tons across the entire planet today!):
        assert!(
            rec_cap_frontier.starport_bottlenecked && rec_titan_frontier.starport_bottlenecked,
            "Both 250k Capital ship and 2M Titan must be bottlenecked by the 4-district starport berth cap"
        );
        assert_eq!(
            rec_cap_frontier.total_tonnage_loaded + rec_titan_frontier.total_tonnage_loaded,
            rec_cap_frontier.starport_daily_cap,
            "Combined daily loaded tonnage at 4-district colony cannot exceed starport_daily_cap (26.0 tons)"
        );
        assert_eq!(
            rec_titan_frontier.total_tonnage_loaded,
            Milli::ZERO,
            "Once Capital ship saturated the 26t frontier berth for the day, 2M Titan gets 0t more at that tiny port today"
        );

        // --- STEP 2: Move both ships to the 12-District `OrbitalTradeHub Lv.3` Fief & Execute PortCall ---
        world
            .assets
            .ships
            .get_mut(&cap_ship_id)
            .unwrap()
            .location = LocationId::System(hub_sys.clone());
        world
            .assets
            .ships
            .get_mut(&titan_ship_id)
            .unwrap()
            .location = LocationId::System(hub_sys.clone());

        let corp_cash_before_hub = world.ledger.balance(&corp_acc);
        let house_cash_before_hub =
            world.ledger.balance(&AccountId::NobleHouse("house_port".into()));
        let agri_fid = corporate_market::firm_id_for(&hub_pid, FirmSector::AgriFood);
        let agri_cash_before = world
            .ledger
            .balance(&AccountId::DomesticFirm(agri_fid.clone()));

        let mut hub_berth_used = BTreeMap::new();
        let rec_cap_hub = execute_ship_port_call_resupply(
            &mut world,
            &cap_ship_id,
            &hub_pid,
            &mut hub_berth_used,
        )
        .unwrap();

        // 12-district OrbitalTradeHub Lv.3 cap = 10 + 12*8 + 3*240 = 826.0 tons/day!
        // Wait: 6 City + 3 Mining + 3 industrial buildings = 12 -> 10 + 96 + 720 = 826.0 tons/day!
        assert!(
            rec_cap_hub.starport_daily_cap >= Milli::from_int(800),
            "12-district OrbitalTradeHub Lv.3 must have >= 800t/day berth capacity, got {}",
            fmt_milli(rec_cap_hub.starport_daily_cap)
        );
        assert!(
            rec_cap_hub.total_tonnage_loaded.raw() > rec_cap_frontier.total_tonnage_loaded.raw() * 15,
            "Major 12-district OrbitalTradeHub must load >15x faster than 4-district frontier colony ({} vs {})",
            fmt_milli(rec_cap_hub.total_tonnage_loaded),
            fmt_milli(rec_cap_frontier.total_tonnage_loaded)
        );
        assert!(
            !rec_cap_hub.subsistence_floor_hit,
            "Abundant 12-district hub should not hit subsistence floor"
        );

        // Also run a fresh-day PortCall for the 2,000,000-person Titan at the 12-district hub!
        let mut titan_day_berth = BTreeMap::new();
        let rec_titan_hub = execute_ship_port_call_resupply(
            &mut world,
            &titan_ship_id,
            &hub_pid,
            &mut titan_day_berth,
        )
        .unwrap();
        assert!(
            rec_titan_hub.total_tonnage_loaded >= Milli::from_int(800),
            "2,000,000-person Titan must load >= 800 tons in a single day at the 12-district OrbitalTradeHub, got {}",
            fmt_milli(rec_titan_hub.total_tonnage_loaded)
        );

        // Verify 100% Real-Account Cash Settlement (`Corp -> DomesticFirm` + harbour dues `Corp -> NobleHouse`)!
        let corp_cash_after_hub = world.ledger.balance(&corp_acc);
        let house_cash_after_hub =
            world.ledger.balance(&AccountId::NobleHouse("house_port".into()));
        let agri_cash_after = world.ledger.balance(&AccountId::DomesticFirm(agri_fid));
        let total_spent_both = rec_cap_hub.total_spent + rec_titan_hub.total_spent;
        let total_dues_both = rec_cap_hub.harbour_dues_paid + rec_titan_hub.harbour_dues_paid;

        assert_eq!(corp_cash_before_hub - corp_cash_after_hub, total_spent_both);
        assert_eq!(house_cash_after_hub - house_cash_before_hub, total_dues_both);
        assert!(total_dues_both > Milli::from_int(100));
        assert!(agri_cash_after > agri_cash_before);

        // Verify strict Dual-Hold Isolation (`trade_cargo_hold` untouched!) & SFC + Population Invariants!
        assert_eq!(
            world.assets.space_cities[&cap_ship_id].trade_cargo_hold.commodities["food"],
            Milli::from_int(300)
        );
        println!(
            "[METRICS-PORTCALL] 4d_colony: food_floor={}t, berth_cap={}t, cap250k_loaded={}t, titan2m_loaded={}t | 12d_hub(OrbitalTradeHub Lv3): berth_cap={}t, cap250k_loaded={}t (spent={} Cr, dues={} Cr), titan2m_loaded={}t (spent={} Cr, dues={} Cr)",
            fmt_milli(rec_cap_frontier.planet_food_subsistence_floor),
            fmt_milli(rec_cap_frontier.starport_daily_cap),
            fmt_milli(rec_cap_frontier.total_tonnage_loaded),
            fmt_milli(rec_titan_frontier.total_tonnage_loaded),
            fmt_milli(rec_cap_hub.starport_daily_cap),
            fmt_milli(rec_cap_hub.total_tonnage_loaded),
            fmt_milli(rec_cap_hub.total_spent),
            fmt_milli(rec_cap_hub.harbour_dues_paid),
            fmt_milli(rec_titan_hub.total_tonnage_loaded),
            fmt_milli(rec_titan_hub.total_spent),
            fmt_milli(rec_titan_hub.harbour_dues_paid),
        );
        assert_eq!(world.ledger.cumulative_external_flow, init_ext_flow);
        world.ledger.verify_invariants().unwrap();
        verify_all_ship_cohorts_conserved(&world).unwrap();
    }

    #[test]
    fn onboard_promenade_and_arms_factory_pay_civilian_wages_deck_rent_and_fabricate_deep_space_spares() {
        let mut world = make_space_city_test_world();
        let pid = world.player_polity_id.clone();
        let cap_planet_id = world.polities[&pid].capital_planet_id.clone();
        let cap_sys_id = world.polities[&pid].capital_system_id.clone();
        let corp_id = world.player_corp_id.clone();
        let corp_acc = AccountId::Corp(corp_id.clone());
        let init_ext_flow = world.ledger.cumulative_external_flow;

        let ship_id = spawn_populated_space_city_ship(
            &mut world,
            &pid,
            &cap_planet_id,
            OwnerId::Corp(corp_id.clone()),
            LocationId::System(cap_sys_id.clone()),
            BlockChassisTier::Capital,
            1_500,
            18_500,
            200_000,
            30_000, // 250,000 persons
        );

        // Configure Space-City via authoritative `SeatCommand::ConfigureShipSpaceCity`
        let room_id = world.room_id.clone();
        let rec_cfg = apply_command(
            &mut world,
            &CommandEnvelope {
                room_id: room_id.clone(),
                server_seq: 1,
                seat: Seat::Corp {
                    corp_id: corp_id.clone(),
                },
                nonce: 1,
                target_day: None,
                cmd: crate::v2::types::SeatCommand::ConfigureShipSpaceCity {
                    ship_id: ship_id.clone(),
                    resupply_policy: "hold_purchase".into(),
                    promenade_rent_bp: 2_200, // 22.0% deck rent & sales tax
                    onboard_factory_mode: "overdrive".into(),
                },
            },
        );
        assert!(rec_cfg.ok, "{}", rec_cfg.message);

        // Cross-role security check: Lord must NOT be allowed to configure Corp's private ship!
        let rec_cross = apply_command(
            &mut world,
            &CommandEnvelope {
                room_id,
                server_seq: 2,
                seat: Seat::Lord {
                    polity_id: pid.clone(),
                },
                nonce: 2,
                target_day: None,
                cmd: crate::v2::types::SeatCommand::ConfigureShipSpaceCity {
                    ship_id: ship_id.clone(),
                    resupply_policy: "standard".into(),
                    promenade_rent_bp: 1_000,
                    onboard_factory_mode: "auto".into(),
                },
            },
        );
        assert!(!rec_cross.ok);

        // 1. Run 6 days docked at populous capital system -> Promenade earns visitor revenue & pays deck rent to Corp!
        let corp_before_prom = world.ledger.balance(&corp_acc);
        for _ in 0..6 {
            step_space_city_day(&mut world).unwrap();
        }
        let corp_after_prom = world.ledger.balance(&corp_acc);
        let firm_acc = shipfirm_account(&ship_id);
        let firm_cash_docked = world.ledger.balance(&firm_acc);
        let rent_earned = world.assets.space_cities[&ship_id].cur_month_promenade_owner_income;
        assert!(
            rent_earned > Milli::ZERO && corp_after_prom > corp_before_prom,
            "Onboard StarCommercialPromenade must pay real deck rent & sales tax to ship owner"
        );
        assert!(
            firm_cash_docked > Milli::ZERO,
            "shipfirm:<ship_id> must accumulate real net retail working cash from planetary visitors"
        );

        // 2. Put damaged ship (`65%` HP, low spares/ordnance, `supply_ratio_bp = 6_000`) into Deep Space (`InTransit`)
        //    with stocked `industrial_feedstock_milli` AND sealed commercial cargo in `trade_cargo_hold`!
        let hp_damaged_start = {
            let sh = world.assets.ships.get_mut(&ship_id).unwrap();
            sh.location = LocationId::InTransit {
                from: cap_sys_id.clone(),
                to: "sys_deep_void".into(),
            };
            sh.hp_milli = (sh.specs.max_hp_milli * 65) / 100;
            sh.supply_ratio_bp = 6_000;
            sh.hp_milli
        };
        {
            let city = world.assets.space_cities.get_mut(&ship_id).unwrap();
            city.supply_hold.food_days_milli = Milli::from_int(600);
            city.supply_hold.consumer_goods_milli = Milli::from_int(300);
            city.supply_hold.propellant_milli = Milli::from_int(150);
            city.supply_hold.repair_spares_milli = Milli::from_int(20);
            city.supply_hold.ordnance_milli = Milli::from_int(5);
            city.supply_hold.industrial_feedstock_milli = Milli::from_int(120);
            city.trade_cargo_hold
                .commodities
                .insert("minerals".into(), Milli::from_int(500));
            city.trade_cargo_hold
                .commodities
                .insert("food".into(), Milli::from_int(400));
        }

        for _ in 0..8 {
            step_space_city_day(&mut world).unwrap();
        }

        let hp_after_deep_space = world.assets.ships[&ship_id].hp_milli;
        let sup_ratio_after = world.assets.ships[&ship_id].supply_ratio_bp;
        let city_snap = world.assets.space_cities[&ship_id].clone();
        assert!(
            city_snap.cur_month_spares_output > Milli::ZERO
                && city_snap.cur_month_ordnance_output > Milli::ZERO
                && city_snap.cur_month_propellant_output > Milli::ZERO,
            "Onboard ArmsFactory & HeavyOreSolarRefinery must fabricate spares, ordnance & propellant in deep space"
        );
        assert!(
            city_snap.supply_hold.industrial_feedstock_milli < Milli::from_int(120),
            "Deep-space fabrication must consume real stocked industrial_feedstock_milli"
        );
        assert!(
            hp_after_deep_space > hp_damaged_start && sup_ratio_after > 6_000,
            "Fabricated spares must repair damaged ship HP ({} -> {}) and restore supply_ratio_bp (6000 -> {}) in deep space",
            hp_damaged_start,
            hp_after_deep_space,
            sup_ratio_after
        );
        // Commercial cargo hold must remain 100% UNTOUCHED!
        assert_eq!(
            city_snap.trade_cargo_hold.commodities["minerals"],
            Milli::from_int(500)
        );
        assert_eq!(
            city_snap.trade_cargo_hold.commodities["food"],
            Milli::from_int(400)
        );

        // 3. Settle Monthly Space-City Payroll (Military Stipend + Civilian Wages -> origin Households!)
        let hh_before_month = world.ledger.balance(&AccountId::Households(pid.clone()));
        settle_space_city_month(&mut world).unwrap();
        let hh_after_month = world.ledger.balance(&AccountId::Households(pid.clone()));
        let view_city = project_ship_space_city(&world, &ship_id);
        assert!(view_city.civilian_monthly_wages > Milli::ZERO);
        assert!(view_city.military_monthly_stipend > Milli::ZERO);
        assert!(hh_after_month > hh_before_month);
        println!(
            "[METRICS-SPACECITY] 250k_capital: prom_gross={} Cr, owner_rent_tax={} Cr, civ_wages={} Cr, mil_stipend={} Cr, deep_space_spares={}t, deep_space_ordnance={}t, deep_space_propellant={}t, hp_repaired={} -> {}",
            fmt_milli(view_city.promenade_gross_revenue),
            fmt_milli(view_city.promenade_monthly_income),
            fmt_milli(view_city.civilian_monthly_wages),
            fmt_milli(view_city.military_monthly_stipend),
            fmt_milli(view_city.factory_spares_output),
            fmt_milli(view_city.factory_ordnance_output),
            fmt_milli(view_city.refinery_propellant_output),
            hp_damaged_start / 1_000,
            hp_after_deep_space / 1_000,
        );
        assert_eq!(world.ledger.cumulative_external_flow, init_ext_flow);
        world.ledger.verify_invariants().unwrap();
        verify_all_ship_cohorts_conserved(&world).unwrap();
    }

    #[test]
    fn zero_cash_owner_cannot_conjure_free_supplies_and_orphan_shipfirm_closes_cleanly() {
        let mut world = make_space_city_test_world();
        let pid = world.player_polity_id.clone();
        let cap_planet_id = world.polities[&pid].capital_planet_id.clone();
        let cap_sys_id = world.polities[&pid].capital_system_id.clone();
        let corp_id = world.player_corp_id.clone();
        let corp_acc = AccountId::Corp(corp_id.clone());
        let init_ext_flow = world.ledger.cumulative_external_flow;

        let ship_id = spawn_populated_space_city_ship(
            &mut world,
            &pid,
            &cap_planet_id,
            OwnerId::Corp(corp_id.clone()),
            LocationId::System(cap_sys_id.clone()),
            BlockChassisTier::Capital,
            2_000,
            18_000,
            230_000,
            0,
        );

        // Drain Corp cash to strictly 0 Cr (transferring to Households so total money stays conserved)
        let all_corp_cash = world.ledger.balance(&corp_acc);
        world
            .ledger
            .transfer(
                corp_acc.clone(),
                AccountId::Households(pid.clone()),
                all_corp_cash,
                "drain_owner_cash_for_broke_test",
                None,
            )
            .unwrap();
        assert_eq!(world.ledger.balance(&corp_acc), Milli::ZERO);

        // Empty `supply_hold` while leaving 250 units of commercial food in `trade_cargo_hold`
        {
            let city = world.assets.space_cities.get_mut(&ship_id).unwrap();
            city.supply_hold = ShipSupplyHold::default();
            // Disable promenade rent inflows so owner stays strictly at 0 Cr across multi-day starvation check
            city.promenade_rent_bp = 0;
            city.trade_cargo_hold
                .commodities
                .insert("food".into(), Milli::from_int(250));
        }

        let agri_before = world.galaxy.planets[&cap_planet_id].dev.firms[&FirmSector::AgriFood]
            .output_inventory["food"];

        let mut berth_used = BTreeMap::new();
        let rec = execute_ship_port_call_resupply(
            &mut world,
            &ship_id,
            &cap_planet_id,
            &mut berth_used,
        )
        .unwrap();

        assert!(rec.cash_constrained);
        assert_eq!(rec.total_tonnage_loaded, Milli::ZERO);
        assert_eq!(rec.total_spent, Milli::ZERO);
        assert_eq!(
            world.galaxy.planets[&cap_planet_id].dev.firms[&FirmSector::AgriFood]
                .output_inventory["food"],
            agri_before,
            "Zero-cash ship owner must acquire ZERO supplies from local firms"
        );

        // Step 5 days with zero cash & empty supply hold -> readiness & morale must degrade,
        // commercial cargo must stay 100% untouched, and External flow must stay strictly unchanged!
        let weights = V2AiWeights::default();
        for _ in 0..5 {
            // Keep Corp at 0 Cr in case AI subsidies/events fire, and step space city directly
            step_space_city_day(&mut world).unwrap();
        }
        let _ = step_day_v2;
        let _ = weights;
        assert!(world.assets.ships[&ship_id].supply_ratio_bp < 10_000);
        assert!(world.assets.space_cities[&ship_id].morale_bp < 9_000);
        assert_eq!(
            world.assets.space_cities[&ship_id].trade_cargo_hold.commodities["food"],
            Milli::from_int(250)
        );
        assert_eq!(world.ledger.cumulative_external_flow, init_ext_flow);
        world.ledger.verify_invariants().unwrap();

        // Finally verify SFC I4 account closure when ship is destroyed while `shipfirm:<ship_id>` holds cash!
        let firm_acc = shipfirm_account(&ship_id);
        assert!(
            world.ledger.balance(&firm_acc) > Milli::ZERO,
            "Docked promenade should have put positive visitor cash in shipfirm:<ship_id>"
        );
        crate::v2::ship_cohorts::apply_all_cohorts_destroyed(&mut world, &ship_id).unwrap();
        world.assets.ships.remove(&ship_id);
        reconcile_space_cities(&mut world);

        assert!(!world.assets.space_cities.contains_key(&ship_id));
        assert_eq!(world.ledger.balance(&firm_acc), Milli::ZERO);
        assert!(!world.ledger.balances.contains_key(&firm_acc));
        assert_eq!(world.ledger.cumulative_external_flow, init_ext_flow);
        world.ledger.verify_invariants().unwrap();
        verify_all_ship_cohorts_conserved(&world).unwrap();
    }

    #[test]
    fn end_to_end_step_day_v2_monthly_cycle_local_admin_harbour_dues_and_emergency_cargo_draw() {
        let mut world = make_space_city_test_world();
        let pid = world.player_polity_id.clone();
        let corp_id = world.player_corp_id.clone();
        let cap_planet_id = world.polities[&pid].capital_planet_id.clone();

        // Set up an AppointedGov planet so PortCall harbour dues flow into `AccountId::LocalAdmin(gov_pid)`!
        let gov_pid = world
            .galaxy
            .planets
            .values()
            .find(|p| p.id != cap_planet_id && p.habitable)
            .unwrap()
            .id
            .clone();
        let gov_sys = {
            let pl = world.galaxy.planets.get_mut(&gov_pid).unwrap();
            pl.owner_polity = Some(pid.clone());
            pl.stage = ColonizationStage::Operational;
            pl.population = 3_000;
            init_new_colony_development(pl);
            pl.dev
                .civic_projects
                .insert(ImperialProjectKind::OrbitalTradeHub, 1);
            pl.system_id.clone()
        };
        if let Some(s) = world.galaxy.systems.get_mut(&gov_sys) {
            s.owner_polity = Some(pid.clone());
            s.occupied_by = None;
        }
        world.polities.get_mut(&pid).unwrap().pop_pools.insert(
            gov_pid.clone(),
            PlanetPopPool {
                civilian_persons: 30_000,
                ..Default::default()
            },
        );
        world.governance.planets.insert(
            gov_pid.clone(),
            PlanetGovRecord {
                planet_id: gov_pid.clone(),
                governance: PlanetGovernance::AppointedGov {
                    gov_id: "gov_port_1".into(),
                    salary: Milli::from_int(20),
                    local_retention_bp: 4_000,
                },
                cached_hops: 1,
                effective_hops: 1,
                blockade_hysteresis_months: 0,
                turnover_penalty_months: 0,
                kickback_refused_months: 0,
                last_tax_gross: Milli::ZERO,
                last_tax_remitted: Milli::ZERO,
                last_admin_cost: Milli::ZERO,
            },
        );
        corporate_market::ensure_planet_firms_funded(&mut world, &pid, &gov_pid, false, false)
            .unwrap();
        {
            let pl = world.galaxy.planets.get_mut(&gov_pid).unwrap();
            pl.dev
                .firms
                .get_mut(&FirmSector::AgriFood)
                .unwrap()
                .output_inventory
                .insert("food".into(), Milli::from_int(500));
        }

        // Spawn a 30,000-person Medium Polity ship at `gov_sys` -> Lord configures `emergency_cargo_draw`
        let med_ship_id = spawn_populated_space_city_ship(
            &mut world,
            &pid,
            &cap_planet_id,
            OwnerId::Polity(pid.clone()),
            LocationId::System(gov_sys),
            BlockChassisTier::Medium,
            400,
            2_600,
            25_000,
            2_000,
        );
        world.assets.space_cities.get_mut(&med_ship_id).unwrap().supply_hold =
            ShipSupplyHold::default();

        let local_admin_before = world.ledger.balance(&AccountId::LocalAdmin(gov_pid.clone()));
        let mut berth_used = BTreeMap::new();
        let rec_gov = execute_ship_port_call_resupply(
            &mut world,
            &med_ship_id,
            &gov_pid,
            &mut berth_used,
        )
        .unwrap();
        let local_admin_after = world.ledger.balance(&AccountId::LocalAdmin(gov_pid.clone()));
        assert!(rec_gov.harbour_dues_paid > Milli::ZERO);
        assert_eq!(
            local_admin_after - local_admin_before,
            rec_gov.harbour_dues_paid,
            "Harbour dues on AppointedGov worlds must flow into public AccountId::LocalAdmin"
        );

        // Lord seat configures `emergency_cargo_draw` on Royal Navy ship and puts ship in deep space
        let room_id = world.room_id.clone();
        let lord_seat = Seat::Lord {
            polity_id: pid.clone(),
        };
        let corp_seat = Seat::Corp {
            corp_id: corp_id.clone(),
        };
        let rec_cmd = apply_command(
            &mut world,
            &CommandEnvelope {
                room_id,
                server_seq: 10,
                seat: lord_seat.clone(),
                nonce: 10,
                target_day: None,
                cmd: crate::v2::types::SeatCommand::ConfigureShipSpaceCity {
                    ship_id: med_ship_id.clone(),
                    resupply_policy: "emergency_cargo_draw".into(),
                    promenade_rent_bp: 1_500,
                    onboard_factory_mode: "auto".into(),
                },
            },
        );
        assert!(rec_cmd.ok, "{}", rec_cmd.message);

        world.assets.ships.get_mut(&med_ship_id).unwrap().location = LocationId::InTransit {
            from: "sys_0".into(),
            to: "sys_1".into(),
        };
        {
            let city = world.assets.space_cities.get_mut(&med_ship_id).unwrap();
            city.supply_hold.food_days_milli = Milli::ZERO;
            city.trade_cargo_hold
                .commodities
                .insert("food".into(), Milli::from_int(100));
        }

        // Run full `step_day_v2` across a 32-day monthly boundary and verify projection & invariants!
        let weights = V2AiWeights::default();
        for _ in 0..32 {
            step_day_v2(&mut world, &weights).unwrap();
            world.ledger.verify_invariants().unwrap();
            verify_all_ship_cohorts_conserved(&world).unwrap();
        }
        assert!(
            world.assets.space_cities[&med_ship_id]
                .trade_cargo_hold
                .commodities
                .get("food")
                .copied()
                .unwrap_or(Milli::ZERO)
                < Milli::from_int(100),
            "Explicit EmergencyCargoDraw policy must draw emergency rations from trade_cargo_hold when supply_hold hits <2 days"
        );

        let (v_lord, v_corp) = project_both_seats(&world, &lord_seat, &corp_seat);
        let projected_med = v_lord
            .military
            .ships
            .iter()
            .find(|s| s.id == med_ship_id)
            .and_then(|s| s.space_city.as_ref())
            .expect("Lord SeatView must project ViewShipSpaceCity on own polity ship");
        assert_eq!(projected_med.total_persons, 30_000);
        assert!(!serde_json::to_string(&v_lord).unwrap().contains(&world.rng_secret));
        assert!(!serde_json::to_string(&v_corp).unwrap().contains(&world.rng_secret));
    }

    #[test]
    fn onboard_component_workshop_consumes_industrial_hold_and_halts_when_breached() {
        let mut world = make_space_city_test_world();
        let pid = world.player_polity_id.clone();
        let cap_planet_id = world.polities[&pid].capital_planet_id.clone();
        let cap_sys_id = world.polities[&pid].capital_system_id.clone();
        let corp_id = world.player_corp_id.clone();
        let init_ext_flow = world.ledger.cumulative_external_flow;

        let ship_id = spawn_populated_space_city_ship(
            &mut world,
            &pid,
            &cap_planet_id,
            OwnerId::Corp(corp_id.clone()),
            LocationId::InTransit {
                from: cap_sys_id.clone(),
                to: "sys_1".into(),
            },
            BlockChassisTier::Capital,
            1_800,
            12_000,
            180_000,
            10_000,
        );

        // Fit 2 intact `ShipboardComponentWorkshop` cells on `OpenMegaBay` anchors of this Capital ship
        let mut ws_cells = Vec::new();
        {
            let mut layout = world.assets.ship_block_layouts[&ship_id].clone();
            for blk in &mut layout.blocks {
                if blk.shell == HullShellKind::OpenMegaBay && ws_cells.len() < 2 {
                    blk.fitout = Some(FitOutKind::ShipboardComponentWorkshop);
                    ws_cells.push(blk.anchor_cell);
                }
            }
            assert!(!ws_cells.is_empty(), "Capital ship must have OpenMegaBay cells for workshop");
            let eval = evaluate_macro_block_layout(world.corps.get(&corp_id), &layout);
            assert!(eval.synthesized_specs.valid);
            let mut fit_map = BTreeMap::new();
            for blk in &layout.blocks {
                if let Some(fo) = blk.fitout {
                    fit_map.insert(blk.anchor_cell, fo);
                }
            }
            world.assets.ship_fitouts.insert(ship_id.clone(), fit_map);
            world.assets.ship_block_layouts.insert(ship_id.clone(), layout);
            world.assets.ship_block_evals.insert(ship_id.clone(), eval);
        }
        ensure_ship_space_city_initialized(&mut world, &ship_id);

        // Stock `industrial_hold` AND `trade_cargo_hold` to prove strict hold isolation
        {
            let city = world.assets.space_cities.get_mut(&ship_id).unwrap();
            city.industrial_hold.insert("alloys".into(), Milli::from_int(30));
            city.industrial_hold
                .insert("superconductors".into(), Milli::from_int(30));
            city.industrial_hold
                .insert("composites".into(), Milli::from_int(30));
            city.industrial_hold
                .insert("rare_gas".into(), Milli::from_int(30));
            city.trade_cargo_hold
                .commodities
                .insert("alloys".into(), Milli::from_int(250));
            city.trade_cargo_hold
                .commodities
                .insert("rare_gas".into(), Milli::from_int(120));
        }

        // Cross-role check: Lord cannot configure Corp's private shipboard workshop
        let room_id = world.room_id.clone();
        let bad_role = apply_command(
            &mut world,
            &CommandEnvelope {
                room_id: room_id.clone(),
                server_seq: 1,
                seat: Seat::Lord {
                    polity_id: pid.clone(),
                },
                nonce: 1,
                target_day: None,
                cmd: crate::v2::types::SeatCommand::ConfigureShipboardWorkshop {
                    ship_id: ship_id.clone(),
                    target_component_kind: "propulsion_kit".into(),
                    enabled: true,
                },
            },
        );
        assert!(!bad_role.ok, "Lord must not configure Corp's private onboard workshop");

        // Authoritative Corp configuration command
        let ok_cfg = apply_command(
            &mut world,
            &CommandEnvelope {
                room_id,
                server_seq: 2,
                seat: Seat::Corp {
                    corp_id: corp_id.clone(),
                },
                nonce: 2,
                target_day: None,
                cmd: crate::v2::types::SeatCommand::ConfigureShipboardWorkshop {
                    ship_id: ship_id.clone(),
                    target_component_kind: "propulsion_kit".into(),
                    enabled: true,
                },
            },
        );
        assert!(ok_cfg.ok, "ConfigureShipboardWorkshop failed: {}", ok_cfg.message);

        // Step 12 days in deep space -> manufactures real `propulsion_kit` units from `industrial_hold`!
        for _ in 0..12 {
            step_space_city_day(&mut world).unwrap();
        }

        let fabricated = world.assets.space_cities[&ship_id]
            .shipboard_component_stock
            .get("propulsion_kit")
            .copied()
            .unwrap_or(0);
        assert!(
            fabricated >= 2,
            "Onboard workshop must fabricate >= 2 propulsion_kit units in 12 days, got {fabricated}"
        );
        let city_after = &world.assets.space_cities[&ship_id];
        assert!(
            city_after.industrial_hold["alloys"] < Milli::from_int(30)
                && city_after.industrial_hold["superconductors"] < Milli::from_int(30)
                && city_after.industrial_hold["rare_gas"] < Milli::from_int(30),
            "Workshop must consume real alloys, superconductors & rare_gas from industrial_hold"
        );
        // Commercial trade cargo hold must remain 100% untouched!
        assert_eq!(
            city_after.trade_cargo_hold.commodities["alloys"],
            Milli::from_int(250)
        );
        assert_eq!(
            city_after.trade_cargo_hold.commodities["rare_gas"],
            Milli::from_int(120)
        );

        let proj = project_ship_space_city(&world, &ship_id);
        assert_eq!(proj.component_workshop_cells as usize, ws_cells.len());
        assert_eq!(proj.intact_workshop_cells as usize, ws_cells.len());
        assert!(proj.workshop_daily_fab_milli > 0);
        assert_eq!(
            proj.shipboard_component_stock
                .get("propulsion_kit")
                .copied()
                .unwrap_or(0),
            fabricated
        );

        // Breach/depressurize all workshop cells -> intact_workshop_cells drops to 0 and fabrication halts!
        {
            let prof = world
                .assets
                .ship_damage_profiles
                .entry(ship_id.clone())
                .or_default();
            for &cid in &ws_cells {
                prof.breached_cells.insert(cid);
                prof.depressurized_cells.insert(cid);
                prof.cell_damage_bp.insert(cid, 10_000);
            }
        }
        let prog_before_breach = world.assets.space_cities[&ship_id].workshop_progress_milli;
        for _ in 0..10 {
            step_space_city_day(&mut world).unwrap();
        }
        let proj_breached = project_ship_space_city(&world, &ship_id);
        assert_eq!(proj_breached.intact_workshop_cells, 0);
        assert_eq!(
            world.assets.space_cities[&ship_id]
                .shipboard_component_stock
                .get("propulsion_kit")
                .copied()
                .unwrap_or(0),
            fabricated,
            "Breached/depressurized workshop cells must halt component fabrication completely"
        );
        assert_eq!(
            world.assets.space_cities[&ship_id].workshop_progress_milli,
            prog_before_breach
        );

        assert_eq!(world.ledger.cumulative_external_flow, init_ext_flow);
        world.ledger.verify_invariants().unwrap();
        verify_all_ship_cohorts_conserved(&world).unwrap();
    }

    #[test]
    fn onboard_fabricated_components_offset_fitout_refit_and_naval_overhaul_bom_costs() {
        let mut world = make_space_city_test_world();
        let pid = world.player_polity_id.clone();
        let cap_planet_id = world.polities[&pid].capital_planet_id.clone();
        let cap_sys_id = world.polities[&pid].capital_system_id.clone();
        let corp_id = world.player_corp_id.clone();
        let corp_acc = AccountId::Corp(corp_id.clone());
        let pol_acc = AccountId::Polity(pid.clone());
        let init_ext_flow = world.ledger.cumulative_external_flow;

        // Seed domestic market stocks and Corp working cash from Households (conserved internal transfer)
        world
            .ledger
            .transfer(
                AccountId::Households(pid.clone()),
                corp_acc.clone(),
                Milli::from_int(8_000),
                "test_seed_refit_working_cash",
                None,
            )
            .unwrap();
        for res in [
            "minerals",
            "energy",
            "alloys",
            "composites",
            "superconductors",
            "armor_plate",
            "rare_gas",
        ] {
            world
                .assets
                .add_stock(
                    OwnerId::Market(pid.clone()),
                    LocationId::System(cap_sys_id.clone()),
                    ItemKey::resource(res),
                    None,
                    Milli::from_int(3_000),
                )
                .unwrap();
        }

        // ==================== PART A: Quantitative A/B on `RefitShipInteriorFitOut` ====================
        let ship_no_parts = spawn_populated_space_city_ship(
            &mut world,
            &pid,
            &cap_planet_id,
            OwnerId::Corp(corp_id.clone()),
            LocationId::System(cap_sys_id.clone()),
            BlockChassisTier::Capital,
            1_200,
            6_000,
            120_000,
            0,
        );
        let ship_with_parts = spawn_populated_space_city_ship(
            &mut world,
            &pid,
            &cap_planet_id,
            OwnerId::Corp(corp_id.clone()),
            LocationId::System(cap_sys_id.clone()),
            BlockChassisTier::Capital,
            1_200,
            6_000,
            120_000,
            0,
        );
        // Stock onboard-fabricated `specialty_hold_rig` on `ship_with_parts`
        world
            .assets
            .space_cities
            .get_mut(&ship_with_parts)
            .unwrap()
            .shipboard_component_stock
            .insert("specialty_hold_rig".into(), 2);

        // Pick an OpenMegaBay cell not yet set to ShipboardComponentWorkshop and refit it on both ships
        let open_cell = world.assets.ship_block_layouts[&ship_no_parts]
            .blocks
            .iter()
            .find(|b| {
                b.shell == HullShellKind::OpenMegaBay
                    && b.fitout != Some(FitOutKind::ShipboardComponentWorkshop)
            })
            .map(|b| b.anchor_cell)
            .unwrap();
        let mut refit_map = BTreeMap::new();
        refit_map.insert(open_cell, FitOutKind::ShipboardComponentWorkshop);

        let cash_a0 = world.ledger.balance(&corp_acc);
        crate::v2::ship_blocks::refit_ship_interior_fitout(
            &mut world,
            &corp_id,
            &ship_no_parts,
            &refit_map,
        )
        .unwrap();
        let cash_a1 = world.ledger.balance(&corp_acc);
        let cost_without_onboard_parts = cash_a0 - cash_a1;

        crate::v2::ship_blocks::refit_ship_interior_fitout(
            &mut world,
            &corp_id,
            &ship_with_parts,
            &refit_map,
        )
        .unwrap();
        let cash_a2 = world.ledger.balance(&corp_acc);
        let cost_with_onboard_parts = cash_a1 - cash_a2;

        assert!(
            cost_with_onboard_parts < cost_without_onboard_parts,
            "Onboard component stock must strictly reduce RefitShipInteriorFitOut cash outlay ({:?} < {:?})",
            cost_with_onboard_parts,
            cost_without_onboard_parts
        );
        assert_eq!(
            world.assets.space_cities[&ship_with_parts]
                .shipboard_component_stock
                .get("specialty_hold_rig")
                .copied()
                .unwrap_or(0),
            1,
            "Exactly 1 changed cell must consume 1 matching onboard component"
        );
        assert!(
            world.assets.space_cities[&ship_with_parts].cumulative_refit_bom_saved > Milli::ZERO,
            "cumulative_refit_bom_saved must record positive Credit savings"
        );

        // ==================== PART B: Quantitative A/B on `ServiceNavalOverhaul` ====================
        let nav_no_parts = spawn_populated_space_city_ship(
            &mut world,
            &pid,
            &cap_planet_id,
            OwnerId::Polity(pid.clone()),
            LocationId::System(cap_sys_id.clone()),
            BlockChassisTier::Capital,
            1_500,
            8_000,
            80_000,
            0,
        );
        let nav_with_parts = spawn_populated_space_city_ship(
            &mut world,
            &pid,
            &cap_planet_id,
            OwnerId::Polity(pid.clone()),
            LocationId::System(cap_sys_id.clone()),
            BlockChassisTier::Capital,
            1_500,
            8_000,
            80_000,
            0,
        );
        // Damage both Royal Navy Capital ships to 50% HP
        for sid in [&nav_no_parts, &nav_with_parts] {
            let sh = world.assets.ships.get_mut(sid).unwrap();
            sh.hp_milli = sh.specs.max_hp_milli / 2;
        }
        world
            .assets
            .space_cities
            .get_mut(&nav_with_parts)
            .unwrap()
            .shipboard_component_stock
            .insert("turret_assembly".into(), 6);

        let pol_b0 = world.ledger.balance(&pol_acc);
        crate::v2::corp_logistics::service_naval_overhaul(&mut world, &corp_id, &nav_no_parts)
            .unwrap();
        let pol_b1 = world.ledger.balance(&pol_acc);
        let overhaul_fee_no_parts = pol_b0 - pol_b1;

        crate::v2::corp_logistics::service_naval_overhaul(&mut world, &corp_id, &nav_with_parts)
            .unwrap();
        let pol_b2 = world.ledger.balance(&pol_acc);
        let overhaul_fee_with_parts = pol_b1 - pol_b2;

        assert!(
            overhaul_fee_with_parts < overhaul_fee_no_parts,
            "Onboard component stock must strictly reduce Naval Overhaul fee ({:?} < {:?})",
            overhaul_fee_with_parts,
            overhaul_fee_no_parts
        );
        assert_eq!(
            world.assets.ships[&nav_with_parts].hp_milli,
            world.assets.ships[&nav_with_parts].specs.max_hp_milli
        );
        assert!(
            world.assets.space_cities[&nav_with_parts].cumulative_refit_bom_saved > Milli::ZERO
        );

        assert_eq!(world.ledger.cumulative_external_flow, init_ext_flow);
        world.ledger.verify_invariants().unwrap();
        verify_all_ship_cohorts_conserved(&world).unwrap();
    }

    #[test]
    fn parallel_space_city_day_across_many_ships_and_ports_is_bit_exact_and_conserved() {
        let build_scene = || {
            let mut world = make_space_city_test_world();
            let pid = world.player_polity_id.clone();
            let cap_planet_id = world.polities[&pid].capital_planet_id.clone();
            let corp_id = world.player_corp_id.clone();

            // Activate 4 operational habitable port systems so Phase 2 triggers `par_iter()` (>= 4 ports).
            let mut port_systems: Vec<(SystemId, PlanetId)> = Vec::new();
            let mut seen_sys: BTreeSet<SystemId> = BTreeSet::new();
            let cap_sys = world.polities[&pid].capital_system_id.clone();
            seen_sys.insert(cap_sys.clone());
            port_systems.push((cap_sys, cap_planet_id.clone()));

            let extra_planets: Vec<(SystemId, PlanetId)> = world
                .galaxy
                .planets
                .values()
                .filter(|p| {
                    p.habitable
                        && p.owner_polity.is_none()
                        && !seen_sys.contains(&p.system_id)
                })
                .map(|p| (p.system_id.clone(), p.id.clone()))
                .collect();
            for (sys_id, pl_id) in extra_planets {
                if port_systems.len() >= 4 {
                    break;
                }
                if !seen_sys.insert(sys_id.clone()) {
                    continue;
                }
                if let Some(pl) = world.galaxy.planets.get_mut(&pl_id) {
                    pl.owner_polity = Some(pid.clone());
                    pl.stage = ColonizationStage::Operational;
                    pl.population = 1_200;
                    init_new_colony_development(pl);
                }
                if let Some(sys) = world.galaxy.systems.get_mut(&sys_id) {
                    sys.owner_polity = Some(pid.clone());
                    sys.occupied_by = None;
                    sys.blockaded_days = 0;
                }
                world.polities.get_mut(&pid).unwrap().pop_pools.insert(
                    pl_id.clone(),
                    PlanetPopPool {
                        civilian_persons: 12_000,
                        ..Default::default()
                    },
                );
                corporate_market::ensure_planet_firms_funded(&mut world, &pid, &pl_id, false, false)
                    .unwrap();
                port_systems.push((sys_id, pl_id));
            }
            assert!(
                port_systems.len() >= 4,
                "test galaxy must provide at least 4 distinct port systems"
            );

            // Seed Corp working cash from Households (100% conserved internal transfer).
            world
                .ledger
                .transfer(
                    AccountId::Households(pid.clone()),
                    AccountId::Corp(corp_id.clone()),
                    Milli::from_int(8_000),
                    "test_parallel_space_city_cash",
                    None,
                )
                .unwrap();

            // Spawn >= 20 ships spanning all 4 ShipDayClass paths (triggers Phase 1 `>= 16` par_iter):
            // 1) 8 DockedPortCheck Space-City Capitals across the 4 port systems
            for idx in 0..8 {
                let (ref sys_id, _) = port_systems[idx % port_systems.len()];
                let sid = spawn_populated_space_city_ship(
                    &mut world,
                    &pid,
                    &cap_planet_id,
                    OwnerId::Corp(corp_id.clone()),
                    LocationId::System(sys_id.clone()),
                    BlockChassisTier::Capital,
                    1_000,
                    2_000,
                    40_000,
                    0,
                );
                if let Some(ct) = world.assets.space_cities.get_mut(&sid) {
                    ct.supply_hold.food_days_milli = Milli::from_int(5);
                }
            }
            // 2) 4 UnderwayDeepSpace Space-City hulls in transit
            for idx in 0..4 {
                let (ref from_sys, _) = port_systems[idx % port_systems.len()];
                let (ref to_sys, _) = port_systems[(idx + 1) % port_systems.len()];
                let _ = spawn_populated_space_city_ship(
                    &mut world,
                    &pid,
                    &cap_planet_id,
                    OwnerId::Corp(corp_id.clone()),
                    LocationId::InTransit {
                        from: from_sys.clone(),
                        to: to_sys.clone(),
                    },
                    BlockChassisTier::Capital,
                    800,
                    1_200,
                    15_000,
                    0,
                );
            }
            // 3) 4 FastDockedWellStocked non-city Polity hulls & 4 SkipUnmanned non-city yard hulls
            let corv_specs = crate::v2::military::compute_frozen_blueprint_specs(
                crate::v2::types::HullClass::Corvette,
                1,
                1,
                1,
                0,
                "proc_standard",
            );
            for idx in 0..8 {
                let (ref sys_id, _) = port_systems[idx % port_systems.len()];
                let is_unmanned = idx >= 4;
                let sid = world.ids.alloc("shp_fast");
                world
                    .assets
                    .register_ship(ShipInstance {
                        id: sid.clone(),
                        name: format!("FastHull-{idx}"),
                        owner: OwnerId::Polity(pid.clone()),
                        blueprint_id: "bp_corv_fast".into(),
                        hp_milli: corv_specs.max_hp_milli,
                        remaining_dv_milli: corv_specs.delta_v_milli,
                        specs: corv_specs.clone(),
                        crew_assigned: 0,
                        training_bp: 10_000,
                        fuel_ratio_bp: 10_000,
                        supply_ratio_bp: 10_000,
                        location: LocationId::System(sys_id.clone()),
                        fleet_id: None,
                        damage_remainder: 0,
                        age_months: 0,
                        origin: None,
                    })
                    .unwrap();
                if !is_unmanned {
                    let pool = world
                        .polities
                        .get_mut(&pid)
                        .unwrap()
                        .pop_pools
                        .entry(cap_planet_id.clone())
                        .or_insert_with(PlanetPopPool::default);
                    pool.naval_reserve_persons += 2_000;
                    embark_persons_to_ship(
                        &mut world,
                        &pid,
                        &cap_planet_id,
                        &sid,
                        ShipCohortRole::NavalCrew,
                        2_000,
                    )
                    .unwrap();
                }
                ensure_ship_space_city_initialized(&mut world, &sid);
            }
            world
        };

        let mut w1 = build_scene();
        let mut w2 = build_scene();
        assert!(
            w1.assets.space_cities.len() >= 20,
            "scene must exceed parallel ship threshold (>= 16)"
        );
        let init_ext = w1.ledger.cumulative_external_flow;

        for _ in 0..5 {
            w1.clock.day += 1;
            w2.clock.day += 1;
            let n1 = step_space_city_day(&mut w1).unwrap();
            let n2 = step_space_city_day(&mut w2).unwrap();
            assert_eq!(n1, n2);
        }
        assert_eq!(
            serde_json::to_string(&w1).unwrap(),
            serde_json::to_string(&w2).unwrap(),
            "multi-core parallel step_space_city_day must be 100% bit-exact"
        );
        assert_eq!(w1.ledger.cumulative_external_flow, init_ext);
        w1.ledger.verify_invariants().unwrap();
        verify_all_ship_cohorts_conserved(&w1).unwrap();
    }

    #[test]
    fn space_city_hot_reload_json_and_lua_overrides_subsistence_promenade_workshop_and_monthly_stipend() {
        use crate::v2::policy_host::{PolicyHost, V2LuaPolicyHost};
        use std::sync::Arc;

        let mut world = make_space_city_test_world();
        let pid = world.player_polity_id.clone();
        let cap_planet_id = world.polities[&pid].capital_planet_id.clone();
        let cap_sys_id = world.galaxy.planets[&cap_planet_id].system_id.clone();
        let ship_id = spawn_populated_space_city_ship(
            &mut world,
            &pid,
            &cap_planet_id,
            OwnerId::Polity(pid.clone()),
            LocationId::System(cap_sys_id),
            BlockChassisTier::Capital,
            2_000,
            1_000,
            10_000,
            0,
        );

        // Baseline workshop recipe & overhaul BOM discount
        let base_rec = workshop_recipe_for_component(&world, "propulsion_kit");
        assert_eq!(base_rec[0], ("alloys", Milli(2_000)));

        // Hot-reload custom bundle overriding:
        // 1) `space_city.json` + `baked_economy.lua`: workshop propulsion_kit alloys recipe (2000 -> 3750),
        //    overhaul alloys discount (8000 -> 15000), and monthly military stipend (500 -> 1500 Milli/1k)!
        // 2) `curves_economy.lua`: boost promenade rent elasticity curve!
        let mut custom = (*sc_v2_data::types::CompiledV2Data::official_base()).clone();
        custom.bundle_hash = format!("{}-space-city-hot-reload", custom.bundle_hash);
        *custom
            .merged_json_root
            .pointer_mut(
                "/economy/space_city/component_workshop/recipes_milli/propulsion_kit/alloys",
            )
            .unwrap() = serde_json::json!(3_750);
        *custom
            .merged_json_root
            .pointer_mut(
                "/economy/space_city/component_workshop/overhaul_alloys_discount_per_unit_milli",
            )
            .unwrap() = serde_json::json!(15_000);
        *custom
            .merged_json_root
            .pointer_mut("/economy/space_city/monthly_military_stipend_per_1k_persons_milli")
            .unwrap() = serde_json::json!(1_500);
        *custom
            .merged_json_root
            .pointer_mut("/economy/space_city/promenade/rent_elasticity_base_bp")
            .unwrap() = serde_json::json!(11_200);
        *custom
            .merged_json_root
            .pointer_mut("/economy/space_city/promenade/rent_elasticity_div")
            .unwrap() = serde_json::json!(10);

        let custom_arc = Arc::new(custom);
        let host = V2LuaPolicyHost::compile_and_bake(custom_arc.clone()).unwrap();
        world.bundle_hash = custom_arc.bundle_hash.clone();
        world.bind_runtime(custom_arc, host.luts());

        // 1) Workshop recipe immediately reflects hot-reloaded JSON + `baked_economy.lua`!
        let mod_rec = workshop_recipe_for_component(&world, "propulsion_kit");
        assert_eq!(mod_rec[0], ("alloys", Milli(3_750)));

        // 2) `econ_promenade_rent_elasticity_1d` LUT reflects hot-reloaded `curves_economy.lua`!
        assert!(
            world
                .luts()
                .eval_1d("econ_promenade_rent_elasticity_1d", 3_000)
                .unwrap()
                >= 10_850,
            "Overridden promenade rent elasticity LUT (div=10) must yield ~10900 bp at 3000 bp rent"
        );

        // 3) Overhaul component consumption via `space_city_rules.lua` applies 15.000 alloys discount!
        world
            .assets
            .space_cities
            .get_mut(&ship_id)
            .unwrap()
            .shipboard_component_stock
            .insert("turret_assembly".into(), 2);
        let mut alloys_need = Milli(14_000);
        let mut armor_need = Milli(4_000);
        let used = consume_shipboard_components_for_naval_overhaul(
            &mut world,
            &ship_id,
            &mut alloys_need,
            &mut armor_need,
        );
        assert_eq!(used, 1, "Single component must cover 14.0 alloys under 15.0 hot-reloaded discount");
        assert_eq!(alloys_need, Milli::ZERO);
        assert_eq!(armor_need, Milli::ZERO);

        // 4) Monthly military stipend settlement via `space_city_rules.lua` pays 3x (`1500 Milli/1k`) for 3,000 military persons (`4.5 Cr` = `4500 Milli`)!
        let hh_before = world.ledger.balance(&AccountId::Households(pid.clone()));
        settle_space_city_month(&mut world).unwrap();
        let city = &world.assets.space_cities[&ship_id];
        assert_eq!(city.last_month_military_stipend, Milli(4_500));
        assert!(world.ledger.balance(&AccountId::Households(pid)) > hh_before);
        world.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn multi_polity_parallel_space_city_day_is_bit_exact_against_serial_with_mixed_nomads_and_fallback_stock() {
        let build_scene = || {
            let spec = GalaxySpec {
                map_seed: "w2_1_multicore_space_city_parity".into(),
                system_count: 60,
                empire_count: 5,
                use_static_test_map: false,
            };
            let mut world = new_world_v2(
                "room_sc_par_parity".into(),
                &spec,
                "星穹皇室".into(),
                "星港重工".into(),
                false,
                false,
                V2RulesConfig::default(),
            )
            .unwrap();

            let pol_ids: Vec<PolityId> = world.polities.keys().cloned().collect();
            assert!(
                pol_ids.len() >= 4,
                "need >= 4 polities (1 conflicted + >= 3 parallel)"
            );

            // Seed 195 dummy recent postings to exercise the 200-entry ring-buffer wrap during merge!
            {
                let p0 = &pol_ids[0];
                let from = AccountId::Households(p0.clone());
                let to = AccountId::Polity(p0.clone());
                for _ in 0..195 {
                    world
                        .ledger
                        .transfer(from.clone(), to.clone(), Milli(1), "ring_seed", None)
                        .unwrap();
                }
            }

            // Pick a fallback-stock planet for a non-player polity (no local firms, stocked via
            // `add_costed_stock` so moving-average `stock_costs` rounding is tested in parallel!).
            let player_pid = world.player_polity_id.clone();
            let fallback_pol = pol_ids
                .iter()
                .find(|p| *p != &player_pid)
                .cloned()
                .unwrap();
            let fallback_pl_opt: Option<(PlanetId, SystemId)> = world
                .galaxy
                .planets
                .values()
                .find(|p| {
                    p.habitable
                        && p.owner_polity.is_none()
                        && world
                            .galaxy
                            .systems
                            .get(&p.system_id)
                            .is_some_and(|s| s.owner_polity.is_none())
                })
                .map(|p| (p.id.clone(), p.system_id.clone()));
            let (fallback_pl_id, fallback_sys_id) =
                fallback_pl_opt.expect("need an unowned habitable planet for fallback stock test");
            {
                let pl = world.galaxy.planets.get_mut(&fallback_pl_id).unwrap();
                pl.owner_polity = Some(fallback_pol.clone());
                pl.stage = ColonizationStage::Operational;
                pl.population = 500;
                pl.dev.districts.clear();
                pl.dev.buildings.clear();
                pl.dev.firms.clear(); // Deliberately empty firms -> forces fallback Market stock path!
                init_new_colony_development(pl);
            }
            if let Some(sys) = world.galaxy.systems.get_mut(&fallback_sys_id) {
                sys.owner_polity = Some(fallback_pol.clone());
                sys.occupied_by = None;
                sys.blockaded_days = 0;
            }
            world
                .polities
                .get_mut(&fallback_pol)
                .unwrap()
                .pop_pools
                .insert(
                    fallback_pl_id.clone(),
                    PlanetPopPool {
                        civilian_persons: 5_000,
                        ..Default::default()
                    },
                );
            for (res, qty, cost) in [
                ("food", 400, 333),
                ("energy", 400, 277),
                ("consumer_goods", 300, 419),
                ("alloys", 300, 521),
                ("minerals", 300, 197),
            ] {
                world
                    .assets
                    .add_costed_stock(
                        OwnerId::Market(fallback_pol.clone()),
                        LocationId::System(fallback_sys_id.clone()),
                        ItemKey::resource(res),
                        None,
                        Milli::from_int(qty),
                        Milli::from_int(cost),
                    )
                    .unwrap();
            }

            // Spawn diverse interleaved ships across ALL 4 polities + Nomad Arks (so ShipIds interleave
            // across parallel polities and serial conflict/nomad ships!).
            let nomad_dock_pol = pol_ids
                .iter()
                .rev()
                .find(|p| *p != &player_pid && *p != &fallback_pol)
                .cloned()
                .unwrap();
            let nomad_dock_sys = world.polities[&nomad_dock_pol].capital_system_id.clone();
            let nomad_dock_pl = world.polities[&nomad_dock_pol].capital_planet_id.clone();

            // Fund Nomad Ark accounts from `nomad_dock_pol`'s Households (100% conserved internal transfer).
            let nomad_dock_acc = AccountId::NpcEco("nomad:ark_docked".into());
            let nomad_deep_acc = AccountId::NpcEco("nomad:ark_deep".into());
            let nomad_hh_bal = world
                .ledger
                .balance(&AccountId::Households(nomad_dock_pol.clone()));
            let nomad_dock_fund = Milli(nomad_hh_bal.raw() / 3).max(Milli::from_int(1_000));
            let nomad_deep_fund = Milli(nomad_hh_bal.raw() / 6).max(Milli::from_int(500));
            world
                .ledger
                .transfer(
                    AccountId::Households(nomad_dock_pol.clone()),
                    nomad_dock_acc,
                    nomad_dock_fund,
                    "seed_nomad_docked",
                    None,
                )
                .unwrap();
            world
                .ledger
                .transfer(
                    AccountId::Households(nomad_dock_pol.clone()),
                    nomad_deep_acc,
                    nomad_deep_fund,
                    "seed_nomad_deep",
                    None,
                )
                .unwrap();

            let mut carrier_ships: Vec<(PolityId, ShipId)> = Vec::new();
            let mut firm_ships: Vec<(PolityId, ShipId)> = Vec::new();

            for (idx, pid) in pol_ids.iter().enumerate() {
                let cap_pl = world.polities[pid].capital_planet_id.clone();
                let cap_sys = world.polities[pid].capital_system_id.clone();

                // Ensure ample cash for polity and any host corp, plus ample capital firm inventory
                let hh_acc = AccountId::Households(pid.clone());
                let pol_acc = AccountId::Polity(pid.clone());
                let hh_bal = world.ledger.balance(&hh_acc);
                let pol_topup = Milli(hh_bal.raw() / 4).min(Milli::from_int(4_000));
                if pol_topup > Milli::ZERO {
                    world
                        .ledger
                        .transfer(hh_acc.clone(), pol_acc, pol_topup, "test_pol_cash", None)
                        .unwrap();
                }
                corporate_market::ensure_planet_firms_funded(&mut world, pid, &cap_pl, false, false)
                    .unwrap();
                if let Some(pl) = world.galaxy.planets.get_mut(&cap_pl) {
                    for (sec, res, qty) in [
                        (FirmSector::AgriFood, "food", 2_000),
                        (FirmSector::EnergyGrid, "energy", 2_000),
                        (FirmSector::LightConsumer, "consumer_goods", 1_500),
                        (FirmSector::HeavyAlloy, "alloys", 1_500),
                        (FirmSector::Mining, "minerals", 1_500),
                        (FirmSector::HiTech, "superconductors", 800),
                        (FirmSector::HiTech, "composites", 800),
                        (FirmSector::RareGas, "rare_gas", 800),
                    ] {
                        if let Some(f) = pl.dev.firms.get_mut(&sec) {
                            *f.output_inventory
                                .entry(res.to_string())
                                .or_insert(Milli::ZERO) += Milli::from_int(qty);
                        }
                    }
                }

                // 1) Docked Space-City Capital with Promenade + ArmsFactory + Refinery + damaged hull
                let ship_owner = if pid == &player_pid {
                    let cid = world.player_corp_id.clone();
                    let hh_now = world.ledger.balance(&hh_acc);
                    let corp_topup = Milli(hh_now.raw() / 3).min(Milli::from_int(4_000));
                    if corp_topup > Milli::ZERO {
                        world
                            .ledger
                            .transfer(
                                hh_acc.clone(),
                                AccountId::Corp(cid.clone()),
                                corp_topup,
                                "test_corp_cash",
                                None,
                            )
                            .unwrap();
                    }
                    OwnerId::Corp(cid)
                } else {
                    OwnerId::Polity(pid.clone())
                };
                let dock_loc = if pid == &fallback_pol {
                    LocationId::System(fallback_sys_id.clone())
                } else {
                    LocationId::System(cap_sys.clone())
                };
                let s_dock = spawn_populated_space_city_ship(
                    &mut world,
                    pid,
                    &cap_pl,
                    ship_owner.clone(),
                    dock_loc.clone(),
                    BlockChassisTier::Capital,
                    1_500,
                    3_500,
                    55_000,
                    0,
                );
                if let Some(sh) = world.assets.ships.get_mut(&s_dock) {
                    sh.hp_milli = (sh.specs.max_hp_milli * 70) / 100;
                }
                if let Some(ct) = world.assets.space_cities.get_mut(&s_dock) {
                    ct.supply_hold = ShipSupplyHold::default();
                    ct.promenade_rent_bp = 2_000;
                    ct.onboard_factory_mode = OnboardFactoryMode::Overdrive;
                    ct.supply_hold.industrial_feedstock_milli = Milli::from_int(30);
                }

                // 2) Second docked Space-City Capital hitting the SAME planet (tests within-polity shared firm/stock/berth!)
                let s_dock2 = spawn_populated_space_city_ship(
                    &mut world,
                    pid,
                    &cap_pl,
                    OwnerId::Polity(pid.clone()),
                    dock_loc,
                    BlockChassisTier::Capital,
                    1_200,
                    2_000,
                    40_000,
                    0,
                );
                if let Some(ct) = world.assets.space_cities.get_mut(&s_dock2) {
                    ct.supply_hold.food_days_milli = Milli::from_int(2);
                    ct.supply_hold.propellant_milli = Milli::from_int(2);
                }

                // 3) Underway Deep-Space Capital with Component Workshop + Starvation Alert (empty food, >= 50k persons!)
                let s_deep = spawn_populated_space_city_ship(
                    &mut world,
                    pid,
                    &cap_pl,
                    ship_owner.clone(),
                    LocationId::InTransit {
                        from: cap_sys.clone(),
                        to: fallback_sys_id.clone(),
                    },
                    BlockChassisTier::Capital,
                    1_500,
                    5_000,
                    50_000,
                    0,
                );
                // Fit an OpenMegaBay `ShipboardComponentWorkshop` cell on `s_deep`
                {
                    let mut layout = world.assets.ship_block_layouts[&s_deep].clone();
                    for blk in &mut layout.blocks {
                        if blk.shell == HullShellKind::OpenMegaBay {
                            blk.fitout = Some(FitOutKind::ShipboardComponentWorkshop);
                            break;
                        }
                    }
                    let eval = evaluate_macro_block_layout(
                        world.corps.get(&world.player_corp_id),
                        &layout,
                    );
                    world.assets.ship_block_layouts.insert(s_deep.clone(), layout);
                    world.assets.ship_block_evals.insert(s_deep.clone(), eval);
                }
                ensure_ship_space_city_initialized(&mut world, &s_deep);
                if let Some(ct) = world.assets.space_cities.get_mut(&s_deep) {
                    ct.supply_hold.food_days_milli = Milli::ZERO;
                    ct.industrial_hold.insert("alloys".into(), Milli::from_int(15));
                    ct.industrial_hold
                        .insert("superconductors".into(), Milli::from_int(15));
                    ct.industrial_hold
                        .insert("composites".into(), Milli::from_int(15));
                    ct.industrial_hold
                        .insert("rare_gas".into(), Milli::from_int(15));
                }
                // Also add costed owner stock at `s_deep` location so factory/workshop stock withdrawals test `stock_costs`
                world
                    .assets
                    .add_costed_stock(
                        ship_owner,
                        LocationId::InTransit {
                            from: cap_sys.clone(),
                            to: fallback_sys_id.clone(),
                        },
                        ItemKey::resource("minerals"),
                        None,
                        Milli::from_int(80),
                        Milli::from_int(61),
                    )
                    .unwrap();

                // 4) Unsold `OwnerId::Market(pid)` manned hull docked in `pid`'s own system (must NOT cause false conflict!)
                let corv_specs = crate::v2::military::compute_frozen_blueprint_specs(
                    crate::v2::types::HullClass::Corvette,
                    1,
                    1,
                    1,
                    0,
                    "proc_standard",
                );
                let s_mkt = world.ids.alloc("shp_mkt");
                world
                    .assets
                    .register_ship(ShipInstance {
                        id: s_mkt.clone(),
                        name: format!("MarketHull-{idx}"),
                        owner: OwnerId::Market(pid.clone()),
                        blueprint_id: "bp_corv_mkt".into(),
                        hp_milli: corv_specs.max_hp_milli,
                        remaining_dv_milli: corv_specs.delta_v_milli,
                        specs: corv_specs,
                        crew_assigned: 100,
                        training_bp: 10_000,
                        fuel_ratio_bp: 10_000,
                        supply_ratio_bp: 10_000,
                        location: LocationId::System(cap_sys.clone()),
                        fleet_id: None,
                        damage_remainder: 0,
                        age_months: 0,
                        origin: None,
                    })
                    .unwrap();
                ensure_ship_space_city_initialized(&mut world, &s_mkt);

                // 5) Domestic cargo carrier (`OwnerId::NpcEco("carrier:<pid>")`) docked at `cap_sys`
                //    (must stay inside `pid`'s parallel group, NOT trigger false cross-polity conflict!)
                let carrier_key = format!("carrier:{pid}");
                let carrier_acc = AccountId::NpcEco(carrier_key.clone());
                let hh_now_c = world.ledger.balance(&hh_acc);
                let carrier_fund = Milli(hh_now_c.raw() / 8).min(Milli::from_int(1_500));
                if carrier_fund > Milli::ZERO {
                    world
                        .ledger
                        .transfer(
                            hh_acc.clone(),
                            carrier_acc,
                            carrier_fund,
                            "test_carrier_cash",
                            None,
                        )
                        .unwrap();
                }
                let s_carrier = spawn_populated_space_city_ship(
                    &mut world,
                    pid,
                    &cap_pl,
                    OwnerId::NpcEco(carrier_key),
                    LocationId::System(cap_sys.clone()),
                    BlockChassisTier::Capital,
                    600,
                    400,
                    12_000,
                    0,
                );
                if let Some(ct) = world.assets.space_cities.get_mut(&s_carrier) {
                    ct.supply_hold.food_days_milli = Milli::from_int(1);
                    ct.supply_hold.propellant_milli = Milli::from_int(1);
                    ct.promenade_rent_bp = 1_500;
                }
                carrier_ships.push((pid.clone(), s_carrier));

                // 6) Domestic firm escort/miner (`OwnerId::NpcEco("<firm_id>")`) docked at `cap_sys`
                //    (must stay inside `pid`'s parallel group, NOT trigger false cross-polity conflict!)
                let cap_firm_id = world.galaxy.planets[&cap_pl]
                    .dev
                    .firms
                    .values()
                    .next()
                    .expect("capital planet must have operational domestic firms")
                    .id
                    .clone();
                let firm_ship_acc = AccountId::NpcEco(cap_firm_id.clone());
                let hh_now_f = world.ledger.balance(&hh_acc);
                let firm_ship_fund = Milli(hh_now_f.raw() / 8).min(Milli::from_int(1_500));
                if firm_ship_fund > Milli::ZERO {
                    world
                        .ledger
                        .transfer(
                            hh_acc.clone(),
                            firm_ship_acc,
                            firm_ship_fund,
                            "test_firm_ship_cash",
                            None,
                        )
                        .unwrap();
                }
                let s_firm = spawn_populated_space_city_ship(
                    &mut world,
                    pid,
                    &cap_pl,
                    OwnerId::NpcEco(cap_firm_id),
                    LocationId::System(cap_sys.clone()),
                    BlockChassisTier::Capital,
                    500,
                    300,
                    8_000,
                    0,
                );
                if let Some(ct) = world.assets.space_cities.get_mut(&s_firm) {
                    ct.supply_hold.food_days_milli = Milli::from_int(1);
                    ct.supply_hold.propellant_milli = Milli::from_int(1);
                    ct.promenade_rent_bp = 1_500;
                }
                firm_ships.push((pid.clone(), s_firm));

                // Interleave a dual-polity Nomad Guild (`nomad:ark_dual` simultaneously docked in
                // two polities -> genuine cross-polity conflict exercising serial posting merge!)
                // AND a deep-space Nomad Ark, while single-polity genesis Nomad Arks (`nomad:0..3`)
                // run inside their host polities' parallel groups!
                if idx == 1 {
                    let conflict_pol_b = pol_ids[0].clone();
                    let conflict_sys_b = world.polities[&conflict_pol_b].capital_system_id.clone();
                    let conflict_pl_b = world.polities[&conflict_pol_b].capital_planet_id.clone();
                    let s_nomad_dock = spawn_populated_space_city_ship(
                        &mut world,
                        &nomad_dock_pol,
                        &nomad_dock_pl,
                        OwnerId::NpcEco("nomad:ark_docked".into()),
                        LocationId::System(nomad_dock_sys.clone()),
                        BlockChassisTier::Capital,
                        1_000,
                        4_000,
                        55_000,
                        0,
                    );
                    if let Some(ct) = world.assets.space_cities.get_mut(&s_nomad_dock) {
                        ct.supply_hold = ShipSupplyHold::default();
                        ct.promenade_rent_bp = 1_800;
                    }
                    let s_nomad_dock_b = spawn_populated_space_city_ship(
                        &mut world,
                        &conflict_pol_b,
                        &conflict_pl_b,
                        OwnerId::NpcEco("nomad:ark_docked".into()),
                        LocationId::System(conflict_sys_b),
                        BlockChassisTier::Capital,
                        1_000,
                        2_000,
                        40_000,
                        0,
                    );
                    if let Some(ct) = world.assets.space_cities.get_mut(&s_nomad_dock_b) {
                        ct.supply_hold = ShipSupplyHold::default();
                        ct.promenade_rent_bp = 1_500;
                    }
                    let s_nomad_deep = spawn_populated_space_city_ship(
                        &mut world,
                        &nomad_dock_pol,
                        &nomad_dock_pl,
                        OwnerId::NpcEco("nomad:ark_deep".into()),
                        LocationId::InTransit {
                            from: nomad_dock_sys.clone(),
                            to: cap_sys,
                        },
                        BlockChassisTier::Capital,
                        1_000,
                        2_000,
                        52_000,
                        0,
                    );
                    if let Some(ct) = world.assets.space_cities.get_mut(&s_nomad_deep) {
                        ct.supply_hold.food_days_milli = Milli::ZERO;
                    }
                }
            }

            // 7) `FastDockedWellStocked` Polity ship docked in another isolated polity's system
            //    (must skip planet conflict check and stay inside its owner polity's parallel group!)
            let conflict_pol_b = pol_ids[0].clone();
            let parallel_pols: Vec<PolityId> = pol_ids
                .iter()
                .filter(|p| *p != &nomad_dock_pol && *p != &conflict_pol_b)
                .cloned()
                .collect();
            assert!(
                parallel_pols.len() >= 3,
                "need >= 3 non-conflicted parallel polities"
            );
            let fast_owner_pol = parallel_pols[0].clone();
            let fast_owner_pl = world.polities[&fast_owner_pol].capital_planet_id.clone();
            let fast_host_pol = parallel_pols[1].clone();
            let fast_host_sys = world.polities[&fast_host_pol].capital_system_id.clone();
            let fast_corv_specs = crate::v2::military::compute_frozen_blueprint_specs(
                crate::v2::types::HullClass::Corvette,
                1,
                1,
                1,
                0,
                "proc_standard",
            );
            let s_fast_foreign = world.ids.alloc("shp_fast_foreign");
            world
                .assets
                .register_ship(ShipInstance {
                    id: s_fast_foreign.clone(),
                    name: "AlliedPatrolFastDocked".into(),
                    owner: OwnerId::Polity(fast_owner_pol.clone()),
                    blueprint_id: "bp_corv_fast_foreign".into(),
                    hp_milli: fast_corv_specs.max_hp_milli,
                    remaining_dv_milli: fast_corv_specs.delta_v_milli,
                    specs: fast_corv_specs,
                    crew_assigned: 0,
                    training_bp: 10_000,
                    fuel_ratio_bp: 10_000,
                    supply_ratio_bp: 10_000,
                    location: LocationId::System(fast_host_sys),
                    fleet_id: None,
                    damage_remainder: 0,
                    age_months: 0,
                    origin: None,
                })
                .unwrap();
            embark_persons_to_ship(
                &mut world,
                &fast_owner_pol,
                &fast_owner_pl,
                &s_fast_foreign,
                ShipCohortRole::NavalCrew,
                100,
            )
            .unwrap();
            ensure_ship_space_city_initialized(&mut world, &s_fast_foreign);
            if let Some(ct) = world.assets.space_cities.get_mut(&s_fast_foreign) {
                ct.supply_hold.food_days_milli = Milli::from_int(500);
                ct.supply_hold.propellant_milli = Milli::from_int(500);
            }

            // Start on day 8 so stepping 4 days hits day 10 (`day % 10 == 0` starvation alert notes!)
            world.clock.day = 8;
            (
                world,
                nomad_dock_pol,
                carrier_ships,
                firm_ships,
                (fast_owner_pol, fast_host_pol, s_fast_foreign),
            )
        };

        let (
            mut w_serial,
            nomad_dock_pol,
            carrier_ships,
            firm_ships,
            (fast_owner_pol, fast_host_pol, s_fast_foreign),
        ) = build_scene();
        let (mut w_par, _, _, _, _) = build_scene();

        // Verify the Union-Find grouping pass produces >= 4 disjoint parallel connected components
        // (merging the dual-polity `nomad:ark_docked` cluster cleanly into ONE multi-polity component
        // rather than falling back to serial!), isolates foreign-docked `FastDockedWellStocked` ships
        // into `independent_ships` without merging their owner & host polities, and leaves `serial_ships` empty!
        {
            let cfg = SpaceCityDailyParams::from_world(&w_par);
            let grouping = group_space_city_ships_for_day(&w_par, &cfg);
            assert!(
                grouping.component_groups.len() >= 4,
                "expected >= 4 disjoint parallel connected components (got {})",
                grouping.component_groups.len()
            );
            assert!(
                grouping.serial_ships.is_empty(),
                "normal cross-polity nomad & empire ships must not fall back to serial_ships (got {:?})",
                grouping.serial_ships
            );
            assert!(
                grouping
                    .component_groups
                    .iter()
                    .any(|g| g.polities.contains(&nomad_dock_pol) && g.polities.len() >= 2),
                "dual-polity Nomad Ark must merge its two docked polities into one multi-polity component"
            );
            assert!(
                !grouping
                    .component_groups
                    .iter()
                    .any(|g| g.polities.contains(&fast_owner_pol) && g.polities.contains(&fast_host_pol)),
                "FastDockedWellStocked ship must not falsely merge owner and host polities"
            );
            assert!(
                grouping
                    .independent_ships
                    .iter()
                    .any(|t| matches!(t, IndependentShipTask::FastDocked(s) if s == &s_fast_foreign)),
                "FastDockedWellStocked ship must be isolated into independent_ships"
            );
            for (_pid, sid) in carrier_ships.iter().chain(firm_ships.iter()) {
                assert!(
                    grouping
                        .component_groups
                        .iter()
                        .any(|g| g.ship_ids.contains(sid)),
                    "domestic NpcEco ship {sid} must run inside a parallel connected component"
                );
            }
        }

        // Verify fast 64-bit hardware `mul_div_floor` / `mul_div_ceil` match i128 reference across
        // normal, zero, negative, and overflow-fallback edge cases!
        for &(a, b, d) in &[
            (0i64, 100, 10),
            (-5, 100, 10),
            (100, 0, 10),
            (100, 100, 0),
            (100, 100, -1),
            (1, 1, 1_000),
            (999, 1, 1_000),
            (1_000, 1, 1_000),
            (1_001, 1, 1_000),
            (55_000, 180_000, 18_000_000),
            (i64::MAX, 1, 2),
            (i64::MAX / 2, 10_000, 10_000),
            (i64::MAX, i64::MAX, i64::MAX),
            (i64::MAX, 1_000_000, 1_000_000_000),
        ] {
            assert_eq!(
                mul_div_floor(a, b, d),
                corporate_market::mul_div_floor(a, b, d),
                "mul_div_floor mismatch on ({a}, {b}, {d})"
            );
            assert_eq!(
                mul_div_ceil(a, b, d),
                corporate_market::mul_div_ceil(a, b, d),
                "mul_div_ceil mismatch on ({a}, {b}, {d})"
            );
        }

        let tx_start = w_serial.ledger.tx_count;
        let init_ext = w_serial.ledger.cumulative_external_flow;

        let mut total_notes = 0usize;
        for _ in 0..4 {
            w_serial.clock.day += 1;
            w_par.clock.day += 1;
            let notes_serial = step_space_city_day_inner(&mut w_serial, false).unwrap();
            let notes_par = step_space_city_day_inner(&mut w_par, true).unwrap();
            assert_eq!(
                notes_serial, notes_par,
                "returned notes must be 100% bit-exact between serial and multi-polity parallel paths"
            );
            total_notes += notes_par.len();
        }

        assert!(
            w_par.ledger.tx_count > tx_start + 20,
            "scenario must execute substantial PortCall & Promenade ledger transfers"
        );
        assert_eq!(
            w_par.ledger.recent_postings.len(),
            200,
            "recent_postings must wrap cleanly at the 200-entry cap"
        );
        assert!(
            total_notes >= 4,
            "scenario must trigger starvation alert notes across both parallel polities and serial nomads, got {total_notes}"
        );
        assert_eq!(
            serde_json::to_vec(&w_serial).unwrap(),
            serde_json::to_vec(&w_par).unwrap(),
            "WorldV2 must be 100% bit-exact across EVERY field between serial and multi-polity parallel step_space_city_day"
        );
        assert_eq!(w_par.ledger.cumulative_external_flow, init_ext);
        w_par.ledger.verify_invariants().unwrap();
        verify_all_ship_cohorts_conserved(&w_par).unwrap();
    }

    #[test]
    fn cross_polity_tradepact_coalition_parallel_space_city_day_is_bit_exact() {
        let build_scene = || {
            let spec = GalaxySpec {
                map_seed: "w6_1_tradepact_coalition_parallel_parity".into(),
                system_count: 60,
                empire_count: 5,
                use_static_test_map: false,
            };
            let mut world = new_world_v2(
                "room_sc_coalition_parity".into(),
                &spec,
                "星穹皇室".into(),
                "星港重工".into(),
                false,
                false,
                V2RulesConfig::default(),
            )
            .unwrap();

            let pol_ids: Vec<PolityId> = world.polities.keys().cloned().collect();
            assert!(pol_ids.len() >= 5, "need 5 polities for 2 coalitions + 1 neutral");
            let e0 = pol_ids[0].clone();
            let e1 = pol_ids[1].clone();
            let e2 = pol_ids[2].clone();
            let e3 = pol_ids[3].clone();
            let e4 = pol_ids[4].clone();

            // Establish two disjoint TradePact coalitions: {e0, e1} and {e2, e3}, with {e4} isolated.
            world
                .polities
                .get_mut(&e0)
                .unwrap()
                .diplomacy
                .insert(e1.clone(), DiplomaticState::TradePact);
            world
                .polities
                .get_mut(&e1)
                .unwrap()
                .diplomacy
                .insert(e0.clone(), DiplomaticState::TradePact);
            world
                .polities
                .get_mut(&e2)
                .unwrap()
                .diplomacy
                .insert(e3.clone(), DiplomaticState::TradePact);
            world
                .polities
                .get_mut(&e3)
                .unwrap()
                .diplomacy
                .insert(e2.clone(), DiplomaticState::TradePact);

            // Fund all 5 polities and ensure abundant capital starport firm inventory + DirectRule.
            for pid in &pol_ids {
                let cap_pl = world.polities[pid].capital_planet_id.clone();
                let hh_acc = AccountId::Households(pid.clone());
                let pol_acc = AccountId::Polity(pid.clone());
                let hh_bal = world.ledger.balance(&hh_acc);
                let topup = Milli(hh_bal.raw() / 3).min(Milli::from_int(6_000));
                if topup > Milli::ZERO {
                    world
                        .ledger
                        .transfer(hh_acc, pol_acc, topup, "test_coalition_pol_fund", None)
                        .unwrap();
                }
                corporate_market::ensure_planet_firms_funded(&mut world, pid, &cap_pl, false, false)
                    .unwrap();
                if let Some(pl) = world.galaxy.planets.get_mut(&cap_pl) {
                    for (sec, res, qty) in [
                        (FirmSector::AgriFood, "food", 3_000),
                        (FirmSector::EnergyGrid, "energy", 3_000),
                        (FirmSector::LightConsumer, "consumer_goods", 2_000),
                        (FirmSector::HeavyAlloy, "alloys", 2_000),
                        (FirmSector::Mining, "minerals", 2_000),
                        (FirmSector::HiTech, "superconductors", 1_000),
                        (FirmSector::HiTech, "composites", 1_000),
                        (FirmSector::RareGas, "rare_gas", 1_000),
                    ] {
                        if let Some(f) = pl.dev.firms.get_mut(&sec) {
                            *f.output_inventory
                                .entry(res.to_string())
                                .or_insert(Milli::ZERO) += Milli::from_int(qty);
                        }
                    }
                }
            }

            let cap_sys: Vec<SystemId> = pol_ids
                .iter()
                .map(|p| world.polities[p].capital_system_id.clone())
                .collect();
            let cap_pl: Vec<PlanetId> = pol_ids
                .iter()
                .map(|p| world.polities[p].capital_planet_id.clone())
                .collect();

            // Guarantee DirectRule on coalition host capitals so harbour dues settle directly to Polity(e1/e3).
            for host_pl in [&cap_pl[1], &cap_pl[3]] {
                if let Some(rec) = world.governance.planets.get_mut(host_pl) {
                    rec.governance = PlanetGovernance::DirectRule;
                }
            }

            // Coalition A ({e0, e1}): e0 warship docked at e1's TradePact starport needing resupply + Promenade,
            // plus e1 home capital contending on the same starport!
            let s_e0_at_e1 = spawn_populated_space_city_ship(
                &mut world,
                &e0,
                &cap_pl[0],
                OwnerId::Polity(e0.clone()),
                LocationId::System(cap_sys[1].clone()),
                BlockChassisTier::Capital,
                2_000,
                3_000,
                40_000,
                0,
            );
            if let Some(ct) = world.assets.space_cities.get_mut(&s_e0_at_e1) {
                ct.supply_hold = ShipSupplyHold::default();
                ct.promenade_rent_bp = 2_000;
                ct.onboard_factory_mode = OnboardFactoryMode::Overdrive;
                ct.supply_hold.industrial_feedstock_milli = Milli::from_int(25);
            }
            let s_e1_home = spawn_populated_space_city_ship(
                &mut world,
                &e1,
                &cap_pl[1],
                OwnerId::Polity(e1.clone()),
                LocationId::System(cap_sys[1].clone()),
                BlockChassisTier::Capital,
                1_500,
                2_000,
                30_000,
                0,
            );
            if let Some(ct) = world.assets.space_cities.get_mut(&s_e1_home) {
                ct.supply_hold = ShipSupplyHold::default();
                ct.promenade_rent_bp = 1_500;
            }

            // Coalition B ({e2, e3}): e2 warship docked at e3's TradePact starport needing resupply + Promenade,
            // plus e3 home capital contending on the same starport!
            let s_e2_at_e3 = spawn_populated_space_city_ship(
                &mut world,
                &e2,
                &cap_pl[2],
                OwnerId::Polity(e2.clone()),
                LocationId::System(cap_sys[3].clone()),
                BlockChassisTier::Capital,
                2_000,
                3_000,
                40_000,
                0,
            );
            if let Some(ct) = world.assets.space_cities.get_mut(&s_e2_at_e3) {
                ct.supply_hold = ShipSupplyHold::default();
                ct.promenade_rent_bp = 2_200;
                ct.onboard_factory_mode = OnboardFactoryMode::Auto;
            }
            let s_e3_home = spawn_populated_space_city_ship(
                &mut world,
                &e3,
                &cap_pl[3],
                OwnerId::Polity(e3.clone()),
                LocationId::System(cap_sys[3].clone()),
                BlockChassisTier::Capital,
                1_500,
                2_000,
                30_000,
                0,
            );
            if let Some(ct) = world.assets.space_cities.get_mut(&s_e3_home) {
                ct.supply_hold = ShipSupplyHold::default();
                ct.promenade_rent_bp = 1_600;
            }

            // Isolated Empire C ({e4}): two home ships docking at e4's capital starport.
            for _ in 0..2 {
                let s_e4 = spawn_populated_space_city_ship(
                    &mut world,
                    &e4,
                    &cap_pl[4],
                    OwnerId::Polity(e4.clone()),
                    LocationId::System(cap_sys[4].clone()),
                    BlockChassisTier::Capital,
                    1_500,
                    2_000,
                    35_000,
                    0,
                );
                if let Some(ct) = world.assets.space_cities.get_mut(&s_e4) {
                    ct.supply_hold = ShipSupplyHold::default();
                    ct.promenade_rent_bp = 1_800;
                }
            }

            // Find an uninhabited system for `DockedNoPortSupplyOnly` coverage.
            let unhab_sys_id = world
                .galaxy
                .systems
                .values()
                .find(|s| {
                    s.planet_ids.iter().all(|pid| {
                        world.galaxy.planets.get(pid).is_none_or(|p| {
                            !p.habitable || p.stage != ColonizationStage::Operational
                        })
                    })
                })
                .map(|s| s.id.clone())
                .expect("60-system galaxy must contain an uninhabited system");

            // Spawn multiple `FastDockedWellStocked`, pure-supply `UnderwayDeepSpace` (including
            // EmergencyCargoDraw + starvation alert), and `DockedNoPortSupplyOnly` ships across ALL 5 empires!
            let corv_specs = crate::v2::military::compute_frozen_blueprint_specs(
                crate::v2::types::HullClass::Corvette,
                1,
                1,
                1,
                0,
                "proc_standard",
            );
            for (idx, pid) in pol_ids.iter().enumerate() {
                // 2 FastDockedWellStocked corvettes (one parked in a DIFFERENT coalition's system
                // to prove pure-local FastDocked ships NEVER merge unrelated polities!)
                for j in 0..2 {
                    let host_sys = cap_sys[(idx + j * 2) % 5].clone();
                    let sid = world.ids.alloc("shp_fast_coalition");
                    world
                        .assets
                        .register_ship(ShipInstance {
                            id: sid.clone(),
                            name: format!("FastPatrol-{idx}-{j}"),
                            owner: OwnerId::Polity(pid.clone()),
                            blueprint_id: "bp_corv_fast".into(),
                            hp_milli: corv_specs.max_hp_milli,
                            remaining_dv_milli: corv_specs.delta_v_milli,
                            specs: corv_specs.clone(),
                            crew_assigned: 0,
                            training_bp: 10_000,
                            fuel_ratio_bp: 10_000,
                            supply_ratio_bp: 10_000,
                            location: LocationId::System(host_sys),
                            fleet_id: None,
                            damage_remainder: 0,
                            age_months: 0,
                            origin: None,
                        })
                        .unwrap();
                    world
                        .polities
                        .get_mut(pid)
                        .unwrap()
                        .pop_pools
                        .entry(cap_pl[idx].clone())
                        .or_default()
                        .naval_reserve_persons += 120;
                    embark_persons_to_ship(
                        &mut world,
                        pid,
                        &cap_pl[idx],
                        &sid,
                        ShipCohortRole::NavalCrew,
                        120,
                    )
                    .unwrap();
                    ensure_ship_space_city_initialized(&mut world, &sid);
                    if let Some(ct) = world.assets.space_cities.get_mut(&sid) {
                        ct.supply_hold.food_days_milli = Milli::from_int(500);
                        ct.supply_hold.propellant_milli = Milli::from_int(500);
                    }
                }

                // 2 pure-supply UnderwayDeepSpace ships (one standard/starving, one EmergencyCargoDraw!)
                for j in 0..2 {
                    let sid = world.ids.alloc("shp_underway_coalition");
                    world
                        .assets
                        .register_ship(ShipInstance {
                            id: sid.clone(),
                            name: format!("DeepPatrol-{idx}-{j}"),
                            owner: OwnerId::Polity(pid.clone()),
                            blueprint_id: "bp_corv_deep".into(),
                            hp_milli: corv_specs.max_hp_milli,
                            remaining_dv_milli: corv_specs.delta_v_milli,
                            specs: corv_specs.clone(),
                            crew_assigned: 0,
                            training_bp: 10_000,
                            fuel_ratio_bp: 9_000,
                            supply_ratio_bp: 9_000,
                            location: LocationId::InTransit {
                                from: cap_sys[idx].clone(),
                                to: unhab_sys_id.clone(),
                            },
                            fleet_id: None,
                            damage_remainder: 0,
                            age_months: 0,
                            origin: None,
                        })
                        .unwrap();
                    if j == 0 {
                        // Large embarked crew (`>= 50k`) with empty food triggers starvation alert notes on day % 10 == 0!
                        let pol = world.polities.get_mut(pid).unwrap();
                        pol.pop_pools
                            .entry(cap_pl[idx].clone())
                            .or_default()
                            .naval_reserve_persons += 52_000;
                        embark_persons_to_ship(
                            &mut world,
                            pid,
                            &cap_pl[idx],
                            &sid,
                            ShipCohortRole::NavalCrew,
                            52_000,
                        )
                        .unwrap();
                        ensure_ship_space_city_initialized(&mut world, &sid);
                        if let Some(ct) = world.assets.space_cities.get_mut(&sid) {
                            ct.supply_hold.food_days_milli = Milli::ZERO;
                            ct.supply_hold.propellant_milli = Milli::ZERO;
                        }
                    } else {
                        let pol = world.polities.get_mut(pid).unwrap();
                        pol.pop_pools
                            .entry(cap_pl[idx].clone())
                            .or_default()
                            .naval_reserve_persons += 2_000;
                        embark_persons_to_ship(
                            &mut world,
                            pid,
                            &cap_pl[idx],
                            &sid,
                            ShipCohortRole::NavalCrew,
                            2_000,
                        )
                        .unwrap();
                        ensure_ship_space_city_initialized(&mut world, &sid);
                        if let Some(ct) = world.assets.space_cities.get_mut(&sid) {
                            ct.resupply_policy = ResupplyPolicy::EmergencyCargoDraw;
                            ct.supply_hold.food_days_milli = Milli::ZERO;
                            ct.trade_cargo_hold
                                .commodities
                                .insert("food".into(), Milli::from_int(50));
                        }
                    }
                }

                // 1 DockedNoPortSupplyOnly ship in the uninhabited frontier system
                let sid_unhab = world.ids.alloc("shp_unhab_coalition");
                world
                    .assets
                    .register_ship(ShipInstance {
                        id: sid_unhab.clone(),
                        name: format!("FrontierScout-{idx}"),
                        owner: OwnerId::Polity(pid.clone()),
                        blueprint_id: "bp_corv_scout".into(),
                        hp_milli: corv_specs.max_hp_milli,
                        remaining_dv_milli: corv_specs.delta_v_milli,
                        specs: corv_specs.clone(),
                        crew_assigned: 0,
                        training_bp: 10_000,
                        fuel_ratio_bp: 7_500,
                        supply_ratio_bp: 8_000,
                        location: LocationId::System(unhab_sys_id.clone()),
                        fleet_id: None,
                        damage_remainder: 0,
                        age_months: 0,
                        origin: None,
                    })
                    .unwrap();
                world
                    .polities
                    .get_mut(pid)
                    .unwrap()
                    .pop_pools
                    .entry(cap_pl[idx].clone())
                    .or_default()
                    .naval_reserve_persons += 150;
                embark_persons_to_ship(
                    &mut world,
                    pid,
                    &cap_pl[idx],
                    &sid_unhab,
                    ShipCohortRole::NavalCrew,
                    150,
                )
                .unwrap();
                ensure_ship_space_city_initialized(&mut world, &sid_unhab);
                if let Some(ct) = world.assets.space_cities.get_mut(&sid_unhab) {
                    ct.last_seen_system_id = None;
                    ct.supply_hold.food_days_milli = Milli::from_int(1);
                }
            }

            // Start on day 27 so stepping 4 days covers day 28, day 29 (`full_sync_day` in
            // `reconcile_space_cities`), day 30 (`alert_interval_days % 10 == 0`), and day 31!
            world.clock.day = 27;
            (world, e0, e1, e2, e3, e4)
        };

        let (mut w_ser, e0, e1, e2, e3, e4) = build_scene();
        let (mut w_par, _, _, _, _, _) = build_scene();

        // 1. Verify connected-component grouping runs >= 3 parallel components ({e0,e1}, {e2,e3}, {e4})
        //    plus >= 20 pure-local `independent_ships` across all 5 empires, with 0 `serial_ships`!
        {
            let cfg = SpaceCityDailyParams::from_world(&w_par);
            let grouping = group_space_city_ships_for_day(&w_par, &cfg);
            assert!(
                grouping.component_groups.len() >= 3,
                "expected >= 3 disjoint parallel components ({{e0,e1}}, {{e2,e3}}, {{e4}}), got {}",
                grouping.component_groups.len()
            );
            assert!(
                grouping.serial_ships.is_empty(),
                "TradePact coalitions must run in parallel connected components, not serial_ships (got {:?})",
                grouping.serial_ships
            );
            assert!(
                grouping.component_groups.iter().any(|g| {
                    g.polities.contains(&e0)
                        && g.polities.contains(&e1)
                        && !g.polities.contains(&e2)
                        && !g.polities.contains(&e3)
                        && !g.polities.contains(&e4)
                }),
                "Coalition A ({{e0, e1}}) must form one disjoint multi-polity component"
            );
            assert!(
                grouping.component_groups.iter().any(|g| {
                    g.polities.contains(&e2)
                        && g.polities.contains(&e3)
                        && !g.polities.contains(&e0)
                        && !g.polities.contains(&e1)
                        && !g.polities.contains(&e4)
                }),
                "Coalition B ({{e2, e3}}) must form a second disjoint multi-polity component"
            );
            assert!(
                grouping.component_groups.iter().any(|g| {
                    g.polities.contains(&e4)
                        && !g.polities.contains(&e0)
                        && !g.polities.contains(&e1)
                        && !g.polities.contains(&e2)
                        && !g.polities.contains(&e3)
                }),
                "Neutral Empire C ({{e4}}) must remain an isolated parallel component"
            );
            assert!(
                grouping.independent_ships.len() >= 25,
                "expected >= 25 independent pure-local ships (FastDocked + UnderwaySupplyOnly + DockedNoPortSupplyOnly), got {}",
                grouping.independent_ships.len()
            );
            assert!(grouping
                .independent_ships
                .iter()
                .any(|t| matches!(t, IndependentShipTask::FastDocked(_))));
            assert!(grouping
                .independent_ships
                .iter()
                .any(|t| matches!(t, IndependentShipTask::UnderwaySupplyOnly(_))));
            assert!(grouping
                .independent_ships
                .iter()
                .any(|t| matches!(t, IndependentShipTask::DockedNoPortSupplyOnly { .. })));
        }

        let e0_exp_before = w_par.polities[&e0].last_monthly_expense;
        let e0_tax_before = w_par.polities[&e0].last_monthly_tax_revenue;
        let e1_tar_before = w_par.polities[&e1].current_month_tariff_acc;
        let e2_exp_before = w_par.polities[&e2].last_monthly_expense;
        let e2_tax_before = w_par.polities[&e2].last_monthly_tax_revenue;
        let e3_tar_before = w_par.polities[&e3].current_month_tariff_acc;
        let init_ext = w_par.ledger.cumulative_external_flow;

        // 2. Step 4 days (covering `full_sync_day` on day 29 and starvation alerts on day 30)
        //    and assert 100% bit-exact parity on every single day!
        let mut total_notes = 0usize;
        for _ in 0..4 {
            w_ser.clock.day += 1;
            w_par.clock.day += 1;
            let notes_ser = step_space_city_day_inner(&mut w_ser, false).unwrap();
            let notes_par = step_space_city_day_inner(&mut w_par, true).unwrap();
            assert_eq!(
                notes_ser, notes_par,
                "notes must be 100% bit-exact between serial and multi-polity component parallel paths"
            );
            total_notes += notes_par.len();
        }

        // 3. Verify real cross-polity accounting actually occurred on BOTH coalitions:
        //    buyer polity charged expense & received promenade rent, host polity collected harbour dues!
        assert!(
            w_par.polities[&e0].last_monthly_expense > e0_exp_before,
            "e0 warship resupply at e1 TradePact port must debit e0 last_monthly_expense"
        );
        assert!(
            w_par.polities[&e0].last_monthly_tax_revenue > e0_tax_before,
            "e0 warship promenade at e1 TradePact port must credit e0 last_monthly_tax_revenue"
        );
        assert!(
            w_par.polities[&e1].current_month_tariff_acc > e1_tar_before,
            "e1 TradePact port must accrue harbour dues from e0 warship"
        );
        assert!(
            w_par.polities[&e2].last_monthly_expense > e2_exp_before,
            "e2 warship resupply at e3 TradePact port must debit e2 last_monthly_expense"
        );
        assert!(
            w_par.polities[&e2].last_monthly_tax_revenue > e2_tax_before,
            "e2 warship promenade at e3 TradePact port must credit e2 last_monthly_tax_revenue"
        );
        assert!(
            w_par.polities[&e3].current_month_tariff_acc > e3_tar_before,
            "e3 TradePact port must accrue harbour dues from e2 warship"
        );
        assert!(
            total_notes >= 5,
            "expected starvation alerts from independent underway ships on day 30, got {total_notes}"
        );

        // 4. Verify 100% bit-exact equality across balances, postings, tx_count, space_cities,
        //    ships, planets, polities, and the entire serialized WorldV2!
        assert_eq!(w_ser.ledger.balances, w_par.ledger.balances);
        assert_eq!(w_ser.ledger.tx_count, w_par.ledger.tx_count);
        assert_eq!(
            serde_json::to_vec(&w_ser.ledger.recent_postings).unwrap(),
            serde_json::to_vec(&w_par.ledger.recent_postings).unwrap()
        );
        assert_eq!(w_ser.assets.space_cities, w_par.assets.space_cities);
        assert_eq!(
            serde_json::to_vec(&w_ser.assets.ships).unwrap(),
            serde_json::to_vec(&w_par.assets.ships).unwrap()
        );
        assert_eq!(
            serde_json::to_vec(&w_ser.galaxy.planets).unwrap(),
            serde_json::to_vec(&w_par.galaxy.planets).unwrap()
        );
        assert_eq!(
            serde_json::to_vec(&w_ser.polities).unwrap(),
            serde_json::to_vec(&w_par.polities).unwrap()
        );
        assert_eq!(
            serde_json::to_vec(&w_ser).unwrap(),
            serde_json::to_vec(&w_par).unwrap(),
            "WorldV2 must be 100% bit-exact across EVERY field under cross-polity TradePact parallel components"
        );
        assert_eq!(w_par.ledger.cumulative_external_flow, init_ext);
        w_par.ledger.verify_invariants().unwrap();
        verify_all_ship_cohorts_conserved(&w_par).unwrap();
    }
}
