//! Compiled pure-integer V2 data truth, semantic integer validators, dense ID tables,
//! official embedded base loader (`include_str!`), mod directory compiler, and schema export.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::hash::Sha256;
use crate::json_gate::parse_strict_integer_json;
use crate::merge::{LayeredDataMerger, ModManifest};
use crate::DataCompileError;

/// Stack-allocated 16-byte `Copy` bitset supporting up to 128 unit/entity archetypes (0 heap allocs!).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize)]
pub struct UnitBitSet(pub [u64; 2]);

impl UnitBitSet {
    pub const EMPTY: Self = Self([0, 0]);
    pub const MAX_UNITS: usize = 128;

    #[inline]
    pub fn insert(&mut self, idx: usize) {
        if idx < 64 {
            self.0[0] |= 1u64 << idx;
        } else if idx < 128 {
            self.0[1] |= 1u64 << (idx - 64);
        }
    }

    #[inline]
    pub fn contains(&self, idx: usize) -> bool {
        if idx < 64 {
            (self.0[0] & (1u64 << idx)) != 0
        } else if idx < 128 {
            (self.0[1] & (1u64 << (idx - 64))) != 0
        } else {
            false
        }
    }

    #[inline]
    pub fn count(&self) -> u32 {
        self.0[0].count_ones() + self.0[1].count_ones()
    }
}

/// Semantic integer validator helpers (`06_final_design.md §3.1`).
pub fn check_share_bp(file: &str, ptr: &str, val: i64) -> Result<(), DataCompileError> {
    if !(0..=10_000).contains(&val) {
        return Err(DataCompileError::Validation {
            file: file.to_string(),
            pointer: ptr.to_string(),
            message: format!("ShareBp value {val} out of allowed range 0..=10000"),
        });
    }
    Ok(())
}

pub fn check_ratio_bp(file: &str, ptr: &str, val: i64) -> Result<(), DataCompileError> {
    if !(0..=100_000).contains(&val) {
        return Err(DataCompileError::Validation {
            file: file.to_string(),
            pointer: ptr.to_string(),
            message: format!("RatioBp value {val} out of allowed range 0..=100000"),
        });
    }
    Ok(())
}

pub fn check_signed_rate_bp(file: &str, ptr: &str, val: i64) -> Result<(), DataCompileError> {
    if !(-5_000..=10_000).contains(&val) {
        return Err(DataCompileError::Validation {
            file: file.to_string(),
            pointer: ptr.to_string(),
            message: format!("SignedRateBp value {val} out of allowed range -5000..=10000"),
        });
    }
    Ok(())
}

pub fn check_strictly_increasing(file: &str, ptr: &str, vals: &[i64]) -> Result<(), DataCompileError> {
    for w in vals.windows(2) {
        if w[1] <= w[0] {
            return Err(DataCompileError::Validation {
                file: file.to_string(),
                pointer: ptr.to_string(),
                message: format!("array must be strictly increasing, found {} then {}", w[0], w[1]),
            });
        }
    }
    Ok(())
}

/// Canonical rules configuration loaded 100% from `data/v2/rules/core_rules.json` (zero Rust fallbacks!).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RulesData {
    pub procurement_horizon_days: u32,
    pub merchant_capacity: i64,
    pub yard_pay_share_bp: i64,
    pub bond_months: u32,
    pub bond_coupon_bp: i64,
    pub poll_tax_rates_bp: [u16; 5],
    pub poll_tax_happiness_bp: [i32; 5],
    pub tariff_import_bp: [i32; 3],
    pub tariff_export_bp: [i32; 3],
    pub rd_deduction_cap_bp: u16,
    pub amt_state_rev_bp: u16,
    pub noble_handover_min_months: u32,
    pub noble_handover_max_months: u32,
    pub noble_loyalty_decay_bp: u16,
    pub gov_term_months: u32,
    pub gov_olson_h0: i64,
    pub gov_purge_recovery_bp: u16,
    pub direct_domain_base_limit: u16,
    pub over_domain_tax_pen_bp: i32,
    pub over_domain_admin_mult_bp: i32,
    pub max_monthly_draft_bp: u16,
    pub trade_gate_floor_bp: u32,
    pub trade_gate_ceil_bp: u32,
    pub shipping_cost_per_hop_milli: i64,
    pub policy_fatigue_pp_weight_bp: i64,
    pub policy_fatigue_shortage_bp: i64,
    pub policy_fatigue_casualty_weight_bp: i64,
    pub policy_fatigue_war_amp_bp: i64,
    pub policy_fatigue_recovery_bp: i64,
    pub policy_unrest_threshold_bp: i64,
    pub policy_unrest_cooldown_months: u32,
    pub policy_birth_workforce_lag_months: u32,
    pub policy_fatigue_birth_penalty_bp: i64,
    pub war_support_daily_gain_cap_bp: i64,
    pub war_support_daily_decay_cap_bp: i64,
    pub war_support_casualty_drag_bp: i64,
    pub war_goal_switch_annex_shock_bp: i64,
    pub war_goal_switch_vassalize_shock_bp: i64,
    pub regional_yard_max_boost_bp: i64,
    pub pact_join_grievance_bp: u16,
    pub void_swarm_wave_cooldown_days: u32,
    pub void_swarm_scale_cap_bp: u32,
    pub rolling_milestone_capital_enabled: bool,
    pub rd_generalist_ceiling_bp: i64,
    pub rd_specialist_ceiling_bp: i64,
    pub rd_gen_metric_thresholds_bp: [i64; 5],
    pub ship_build_time_scale_bp: u32,
    pub require_ground_invasion_for_operational_planets: bool,
    pub crisis_mode: String,
    pub max_crisis_half_slots: u8,
    pub wild_expedition_start_month: u32,
}

impl RulesData {
    pub fn validate(&self, file: &str) -> Result<(), DataCompileError> {
        check_share_bp(file, "/rules/core_rules/yard_pay_share_bp", self.yard_pay_share_bp)?;
        check_share_bp(file, "/rules/core_rules/bond_coupon_bp", self.bond_coupon_bp)?;
        check_share_bp(file, "/rules/core_rules/rd_deduction_cap_bp", self.rd_deduction_cap_bp as i64)?;
        check_share_bp(file, "/rules/core_rules/amt_state_rev_bp", self.amt_state_rev_bp as i64)?;
        check_share_bp(file, "/rules/core_rules/noble_loyalty_decay_bp", self.noble_loyalty_decay_bp as i64)?;
        check_share_bp(file, "/rules/core_rules/gov_purge_recovery_bp", self.gov_purge_recovery_bp as i64)?;
        check_share_bp(file, "/rules/core_rules/max_monthly_draft_bp", self.max_monthly_draft_bp as i64)?;
        check_share_bp(file, "/rules/core_rules/pact_join_grievance_bp", self.pact_join_grievance_bp as i64)?;
        if self.gov_olson_h0 < 1 {
            return Err(DataCompileError::Validation {
                file: file.to_string(),
                pointer: "/rules/core_rules/gov_olson_h0".to_string(),
                message: "divisor gov_olson_h0 must be >= 1".to_string(),
            });
        }
        if self.noble_handover_min_months == 0 || self.noble_handover_max_months < self.noble_handover_min_months {
            return Err(DataCompileError::Validation {
                file: file.to_string(),
                pointer: "/rules/core_rules/noble_handover_max_months".to_string(),
                message: "noble_handover_max_months must be >= noble_handover_min_months >= 1".to_string(),
            });
        }
        for (i, &r) in self.poll_tax_rates_bp.iter().enumerate() {
            if r > 6_000 {
                return Err(DataCompileError::Validation {
                    file: file.to_string(),
                    pointer: format!("/rules/core_rules/poll_tax_rates_bp/{i}"),
                    message: format!("poll_tax_rates_bp[{i}]={r} exceeds 6000"),
                });
            }
        }
        for (i, &h) in self.poll_tax_happiness_bp.iter().enumerate() {
            check_signed_rate_bp(file, &format!("/rules/core_rules/poll_tax_happiness_bp/{i}"), h as i64)?;
        }
        for (i, &t) in self.tariff_import_bp.iter().enumerate() {
            check_signed_rate_bp(file, &format!("/rules/core_rules/tariff_import_bp/{i}"), t as i64)?;
        }
        for (i, &t) in self.tariff_export_bp.iter().enumerate() {
            check_signed_rate_bp(file, &format!("/rules/core_rules/tariff_export_bp/{i}"), t as i64)?;
        }
        check_strictly_increasing(
            file,
            "/rules/core_rules/rd_gen_metric_thresholds_bp",
            &self.rd_gen_metric_thresholds_bp,
        )?;
        check_ratio_bp(file, "/rules/core_rules/regional_yard_max_boost_bp", self.regional_yard_max_boost_bp)?;
        check_ratio_bp(file, "/rules/core_rules/ship_build_time_scale_bp", self.ship_build_time_scale_bp as i64)?;
        if self.trade_gate_ceil_bp <= self.trade_gate_floor_bp {
            return Err(DataCompileError::Validation {
                file: file.to_string(),
                pointer: "/rules/core_rules/trade_gate_ceil_bp".to_string(),
                message: "trade_gate_ceil_bp must exceed trade_gate_floor_bp".to_string(),
            });
        }
        match self.crisis_mode.as_str() {
            "staggered" | "concurrent" | "sandbox" => {}
            other => {
                return Err(DataCompileError::Validation {
                    file: file.to_string(),
                    pointer: "/rules/core_rules/crisis_mode".to_string(),
                    message: format!("unknown crisis_mode `{other}`"),
                });
            }
        }
        Ok(())
    }
}

/// Canonical AI weights loaded 100% from `data/v2/ai/weights.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiWeightsData {
    pub corp_rfq_markup_bp: u32,
    pub corp_restock_cash_bp: u32,
    pub corp_expand_cash_milli: i64,
    pub lord_ships_per_system_bp: u32,
    pub lord_treasury_floor_milli: i64,
    pub lord_enfeoff_min_hops: u32,
    pub lord_gov_min_hops: u32,
    pub lord_aggression_bp: u32,
    pub war_strength_ratio_bp: u32,
    pub rival_aggression_bp: u32,
    pub rival_expansion_bp: u32,
    pub tariff_protect_ratio_bp: u32,
    pub ai_draft_utilization_bp: u32,
    pub corp_rd_pause_cash_milli: i64,
    pub corp_rd_full_cash_milli: i64,
    pub gov_vs_fief_bias_bp: i64,
}

impl AiWeightsData {
    pub fn validate(&self, file: &str) -> Result<(), DataCompileError> {
        check_ratio_bp(file, "/ai/weights/corp_rfq_markup_bp", self.corp_rfq_markup_bp as i64)?;
        check_share_bp(file, "/ai/weights/corp_restock_cash_bp", self.corp_restock_cash_bp as i64)?;
        check_ratio_bp(file, "/ai/weights/lord_ships_per_system_bp", self.lord_ships_per_system_bp as i64)?;
        check_ratio_bp(file, "/ai/weights/lord_aggression_bp", self.lord_aggression_bp as i64)?;
        check_ratio_bp(file, "/ai/weights/war_strength_ratio_bp", self.war_strength_ratio_bp as i64)?;
        check_ratio_bp(file, "/ai/weights/rival_aggression_bp", self.rival_aggression_bp as i64)?;
        check_ratio_bp(file, "/ai/weights/rival_expansion_bp", self.rival_expansion_bp as i64)?;
        check_ratio_bp(file, "/ai/weights/tariff_protect_ratio_bp", self.tariff_protect_ratio_bp as i64)?;
        check_share_bp(file, "/ai/weights/ai_draft_utilization_bp", self.ai_draft_utilization_bp as i64)?;
        Ok(())
    }
}

/// Static dual-perspective monthly narrative event record from `data/v2/events/narrative_events.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NarrativeEventDef {
    pub id: String,
    pub title: String,
    pub category: String,
    pub min_month: u32,
    pub roll_min: u32,
    pub roll_max: u32,
    #[serde(default)]
    pub min_operational_planets: u32,
    #[serde(default)]
    pub min_governor_count: u32,
    #[serde(default)]
    pub min_system_count: u32,
    #[serde(default)]
    pub min_noble_house_count: u32,
    #[serde(default)]
    pub min_corp_shipyard_bays: u32,
    pub lord_brief: String,
    pub corp_brief: String,
    pub effect_tag: String,
    pub market_resource: String,
    pub supply_bonus_bp: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lut1DSpec {
    pub x_min: i64,
    pub x_max: i64,
    pub y_min: i32,
    pub y_max: i32,
    pub max_residual_bp: i32,
    pub max_breakpoints: usize,
    #[serde(default)]
    pub params: BTreeMap<String, i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LutRegistrySpec {
    #[serde(default)]
    pub luts_1d: BTreeMap<String, Lut1DSpec>,
}

/// Pure-integer unit counter rule embedded inside `data/v2/units/ground_units.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnitCounterRule {
    pub target_id: String,
    /// `"any"` | `"open_or_urban"` | `"open_or_urban_strict"` | `"close_or_cave"` | `"open_plains_arid"` | `"ship_corridor_zero_g"`
    pub scope: String,
    pub mult_bp: i64,
}

/// Pure-integer ground/boarding unit definition from `data/v2/units/ground_units.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroundUnitDef {
    pub id: String,
    pub label_zh: String,
    pub faction_tag: String,
    pub is_human_recruitable: bool,
    pub attack_per_100: i64,
    pub defense_per_100: i64,
    pub control_per_100: i64,
    pub frontage_per_100: i64,
    pub train_days: u32,
    pub recruit_cost_mcr: i64,
    pub monthly_upkeep_mcr_per_100: i64,
    pub vacuum_sealed: bool,
    pub entropy_immune: bool,
    pub inflicts_entropy_dread: bool,
    pub corridor_deployable: bool,
    #[serde(default)]
    pub batch_bom: BTreeMap<String, i64>,
    #[serde(default)]
    pub theater_adaptability_bp: BTreeMap<String, i64>,
    #[serde(default)]
    pub counter_rules: Vec<UnitCounterRule>,
    pub role_summary_zh: String,
}

impl GroundUnitDef {
    pub fn adaptability_bp(&self, theater_key: &str) -> i128 {
        if let Some(&v) = self.theater_adaptability_bp.get(theater_key) {
            return i128::from(v.max(0));
        }
        if theater_key == "ship_corridor_zero_g" && !self.corridor_deployable {
            0
        } else {
            10_000
        }
    }

    pub fn counter_mult_bp(&self, target_id: &str, theater_key: &str) -> i128 {
        let open_or_urban = matches!(
            theater_key,
            "open_plains_arid" | "urban_metropolis" | "extreme_heat_volcanic" | "extreme_cold"
        );
        let open_or_urban_strict =
            matches!(theater_key, "open_plains_arid" | "urban_metropolis");
        let close_or_cave = matches!(
            theater_key,
            "ship_corridor_zero_g" | "subterranean_cavern" | "urban_metropolis"
        );
        for r in &self.counter_rules {
            if r.target_id != target_id {
                continue;
            }
            let scope_match = match r.scope.as_str() {
                "any" => true,
                "open_or_urban" => open_or_urban,
                "open_or_urban_strict" => open_or_urban_strict,
                "close_or_cave" => close_or_cave,
                exact => exact == theater_key,
            };
            if scope_match {
                return i128::from(r.mult_bp.clamp(2_000, 40_000));
            }
        }
        10_000
    }
}

/// Governance & vassal/governor parameters loaded from `data/v2/governance/vassal_governor.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VassalGovernorData {
    pub default_new_fief_due_bp: u16,
    pub feudal_charter_base_cr: i64,
    pub feudal_charter_due_ceiling_bp: i64,
    pub feudal_charter_due_divisor_bp: i64,
    pub operational_fief_base_cr: i64,
    pub operational_fief_per_district_cr: i64,
    pub operational_fief_due_ceiling_bp: i64,
    pub operational_fief_due_divisor_bp: i64,
    pub direct_rule_distance_decay_per_hop_bp: i64,
    pub governor_retention_max_bp: u16,
    pub governor_base_dev_reinvest_bp: i64,
    pub vassal_base_dev_reinvest_bp: i64,
    pub vassal_min_cash_reserve_cr: i64,
    pub governor_min_cash_reserve_cr: i64,
    pub vassal_academy_priority_pop: i64,
    pub vassal_hitech_priority_infra_bp: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PitchPolicyData {
    pub default_corp_credibility_bp: i64,
    pub min_corp_credibility_bp: i64,
    pub max_corp_credibility_bp: i64,
    pub default_family_uncertainty_bp: i64,
    pub min_family_uncertainty_bp: i64,
    pub max_negotiation_rounds: u8,
    pub peacetime_generational_gain_threshold_bp: i64,
    pub peacetime_naval_revenue_share_bp: i64,
    pub wartime_naval_revenue_share_bp: i64,
    pub treasury_surplus_floor_cr: i64,
    pub treasury_amortize_months: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeacetimeModeDef {
    pub label_zh: String,
    pub mobilization_days: u16,
    pub compatible_with_rolling_refit: bool,
    pub combat_ready_now: bool,
    pub upkeep_offset_bp: i64,
    pub rent_mult_bp: i64,
    pub training_delta_bp: i64,
    pub extra_rel_months: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeacetimeAndPitchData {
    pub pitch: PitchPolicyData,
    pub peacetime_modes: BTreeMap<String, PeacetimeModeDef>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoyagersData {
    pub min_voyage_due_bp: u16,
    pub max_voyage_due_bp: u16,
    pub default_voyage_due_bp: u16,
    pub nomad_guild_count: usize,
    pub nomad_commission_threshold_cr: i64,
    pub nomad_working_reserve_cr: i64,
    pub voyager_monthly_opex_base_cr: i64,
    pub voyager_seed_and_6m_reserve_cr: i64,
    pub voyager_post_ark_min_reserve_cr: i64,
    pub voyager_distressed_dissolve_months: u8,
    pub voyager_titan_commission_threshold_cr: i64,
    pub voyager_titan_working_reserve_cr: i64,
    pub rd_thresholds_by_gen: [u32; 4],
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlindBoxData {
    pub void_salvage_pool_genesis_cr: i64,
    pub min_remoteness_bp: u32,
    pub vessel_cooldown_days: u64,
    pub anomaly_decision_window_days: u64,
    pub max_resolved_history: usize,
    pub safe_passage_base_weight: i64,
    pub pirate_base_weight: i64,
    pub leviathan_base_weight: i64,
    pub derelict_base_weight: i64,
    pub storm_base_weight: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RebellionParliamentData {
    pub feudal_imperial_yard_preference_bp: u16,
    pub republic_imperial_yard_preference_bp: u16,
    pub pact_join_grievance_threshold_bp: u16,
    pub peace_petition_low_support_bp: i64,
    pub peace_petition_high_fatigue_bp: i64,
    pub rebellion_launch_grievance_bp: i64,
    pub rebellion_min_members: usize,
    pub parliament_bill_expiry_days: u64,
    pub republic_reform_gov_share_bp: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorldSystemsData {
    pub voyagers: VoyagersData,
    pub blind_box: BlindBoxData,
    pub rebellion_parliament: RebellionParliamentData,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BioCasteBaseDef {
    pub armor_milli: i64,
    pub firepower_milli: i64,
    pub kinetic_firepower_milli: i64,
    pub thermal_firepower_milli: i64,
    pub missile_firepower_milli: i64,
    pub pd_intercept_milli: i64,
    pub penetration_milli: i64,
    pub max_hp_milli: i64,
    pub accel_milli: i64,
    pub evasion_bp: u32,
    pub kinetic_resist_bp: u32,
    pub thermal_resist_bp: u32,
    pub doctrine: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoidSwarmData {
    pub recurring_enabled: bool,
    pub recurrence_min_months: u32,
    pub recurrence_max_months: u32,
    pub tremor_lead_months: u32,
    pub pre_breach_reserve_months: u32,
    pub archived_gene_baseline_bp: u32,
    pub devoured_planet_recovery_months: u32,
    pub brood_wave_biomass_cost: i64,
    pub max_active_ships: usize,
    pub max_waves_per_cycle: u32,
    pub per_cycle_intensity_bump_bp: u32,
    pub max_intensity_bp: u32,
    pub scale_floor_bp: i64,
    pub scale_cap_bp: i64,
    pub power_target_ratio_bp: i64,
    pub castes: BTreeMap<String, BioCasteBaseDef>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SwarmStrainDef {
    pub id: String,
    pub label_zh: String,
    pub armor_bp: i64,
    pub hp_bp: i64,
    pub kinetic_fp_bp: i64,
    pub thermal_fp_bp: i64,
    pub missile_fp_bp: i64,
    pub kinetic_resist_delta_bp: i32,
    pub thermal_resist_delta_bp: i32,
    pub evasion_bp: i64,
    pub ew_delta_bp: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WildFactionTuningDef {
    pub half_slot_cost: u8,
    pub cooldown_months: u32,
    pub min_launch_ships: usize,
    pub corvette_cost: i64,
    pub cruiser_cost: i64,
    pub battleship_scale_bp: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WildFactionsData {
    pub rotation_order: Vec<String>,
    pub resurgence_enabled: bool,
    pub resurgence_min_months: u32,
    pub resurgence_max_months: u32,
    pub baseline_composite_power: i64,
    pub scale_floor_bp: i64,
    pub scale_cap_bp: i64,
    pub tech_era_weight_bp: i64,
    pub starweave_sister_ark_souls: i64,
    pub factions: BTreeMap<String, WildFactionTuningDef>,
}

/// Static definition of one of the 6 future physics domains from `data/v2/physics/domains.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhysicsDomainDef {
    pub legacy_domain: String,
    pub frontier: String,
    pub label_zh: String,
    pub primary_feedstock: String,
    pub alt_feedstock: String,
    pub import_free_feedstock: String,
    pub base_low_yield_bp: i64,
    pub base_mid_peak_bp: i64,
}

/// Procedural physics universe generator priors & 6-domain registry from `data/v2/physics/domains.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhysicsDomainsData {
    pub low_energy_anchor_min_bp: i64,
    pub low_energy_anchor_max_bp: i64,
    pub mid_energy_max_bp: i64,
    pub gen6_fom_target_bp: i64,
    pub min_gen6_domains: usize,
    pub synergy_min_bp: i64,
    pub synergy_max_bp: i64,
    pub antagonism_min_bp: i64,
    pub antagonism_max_bp: i64,
    pub max_incoming_couplings: usize,
    pub max_reroll_attempts: usize,
    pub surface_families: Vec<String>,
    pub domain_order: Vec<String>,
    pub domains: BTreeMap<String, PhysicsDomainDef>,
}

impl PhysicsDomainsData {
    pub fn validate(&self, file: &str) -> Result<(), DataCompileError> {
        if self.low_energy_anchor_min_bp < 1
            || self.low_energy_anchor_min_bp >= self.low_energy_anchor_max_bp
            || self.low_energy_anchor_max_bp >= self.mid_energy_max_bp
            || self.mid_energy_max_bp >= 10_000
        {
            return Err(DataCompileError::Validation {
                file: file.to_string(),
                pointer: "/physics/domains/low_energy_anchor_min_bp".to_string(),
                message: "invalid energy regime boundaries (require 0 < low_min < low_max < mid_max < 10000)".to_string(),
            });
        }
        check_ratio_bp(file, "/physics/domains/gen6_fom_target_bp", self.gen6_fom_target_bp)?;
        if self.gen6_fom_target_bp < 10_000 {
            return Err(DataCompileError::Validation {
                file: file.to_string(),
                pointer: "/physics/domains/gen6_fom_target_bp".to_string(),
                message: "gen6_fom_target_bp must be >= 10000".to_string(),
            });
        }
        if self.synergy_min_bp <= 0 || self.synergy_max_bp < self.synergy_min_bp || self.synergy_max_bp > 10_000 {
            return Err(DataCompileError::Validation {
                file: file.to_string(),
                pointer: "/physics/domains/synergy_max_bp".to_string(),
                message: "invalid synergy range (require 0 < synergy_min_bp <= synergy_max_bp <= 10000)".to_string(),
            });
        }
        if self.antagonism_max_bp >= 0
            || self.antagonism_min_bp > self.antagonism_max_bp
            || self.antagonism_min_bp < -10_000
        {
            return Err(DataCompileError::Validation {
                file: file.to_string(),
                pointer: "/physics/domains/antagonism_min_bp".to_string(),
                message: "invalid antagonism range (require -10000 <= antagonism_min_bp <= antagonism_max_bp < 0)".to_string(),
            });
        }
        if self.max_incoming_couplings == 0 || self.max_incoming_couplings > 4 || self.max_reroll_attempts == 0 {
            return Err(DataCompileError::Validation {
                file: file.to_string(),
                pointer: "/physics/domains/max_incoming_couplings".to_string(),
                message: "invalid max_incoming_couplings or max_reroll_attempts".to_string(),
            });
        }
        if self.surface_families.is_empty() {
            return Err(DataCompileError::Validation {
                file: file.to_string(),
                pointer: "/physics/domains/surface_families".to_string(),
                message: "surface_families must not be empty".to_string(),
            });
        }
        let fam_set: BTreeSet<&str> = self.surface_families.iter().map(String::as_str).collect();
        if fam_set.len() != self.surface_families.len() {
            return Err(DataCompileError::Validation {
                file: file.to_string(),
                pointer: "/physics/domains/surface_families".to_string(),
                message: "surface_families contains duplicates".to_string(),
            });
        }
        if self.domain_order.len() != 6 || self.domains.len() != 6 {
            return Err(DataCompileError::Validation {
                file: file.to_string(),
                pointer: "/physics/domains/domain_order".to_string(),
                message: format!(
                    "expected 6 physics domains in domain_order ({}) and domains ({})",
                    self.domain_order.len(),
                    self.domains.len()
                ),
            });
        }
        let order_set: BTreeSet<&str> = self.domain_order.iter().map(String::as_str).collect();
        let key_set: BTreeSet<&str> = self.domains.keys().map(String::as_str).collect();
        if order_set.len() != self.domain_order.len() || order_set != key_set {
            return Err(DataCompileError::Validation {
                file: file.to_string(),
                pointer: "/physics/domains/domain_order".to_string(),
                message: "domain_order must be a duplicate-free permutation of domains keys".to_string(),
            });
        }
        if self.min_gen6_domains == 0 || self.min_gen6_domains > self.domain_order.len() {
            return Err(DataCompileError::Validation {
                file: file.to_string(),
                pointer: "/physics/domains/min_gen6_domains".to_string(),
                message: "min_gen6_domains out of bounds".to_string(),
            });
        }
        for (slug, def) in &self.domains {
            if def.legacy_domain.is_empty() || def.frontier.is_empty() || def.label_zh.is_empty() {
                return Err(DataCompileError::Validation {
                    file: file.to_string(),
                    pointer: format!("/physics/domains/domains/{slug}"),
                    message: "domain metadata fields must be non-empty".to_string(),
                });
            }
            for (field, res) in [
                ("primary_feedstock", def.primary_feedstock.as_str()),
                ("alt_feedstock", def.alt_feedstock.as_str()),
                ("import_free_feedstock", def.import_free_feedstock.as_str()),
            ] {
                if !matches!(
                    res,
                    "minerals"
                        | "energy"
                        | "food"
                        | "rare_gas"
                        | "alloys"
                        | "composites"
                        | "superconductors"
                        | "armor_plate"
                ) {
                    return Err(DataCompileError::Validation {
                        file: file.to_string(),
                        pointer: format!("/physics/domains/domains/{slug}/{field}"),
                        message: format!("unknown feedstock resource `{res}`"),
                    });
                }
            }
            if matches!(
                def.import_free_feedstock.as_str(),
                "rare_gas" | "superconductors" | "composites"
            ) {
                return Err(DataCompileError::Validation {
                    file: file.to_string(),
                    pointer: format!("/physics/domains/domains/{slug}/import_free_feedstock"),
                    message: format!(
                        "import_free_feedstock `{}` depends on scarce rare_gas",
                        def.import_free_feedstock
                    ),
                });
            }
            check_ratio_bp(
                file,
                &format!("/physics/domains/domains/{slug}/base_low_yield_bp"),
                def.base_low_yield_bp,
            )?;
            check_ratio_bp(
                file,
                &format!("/physics/domains/domains/{slug}/base_mid_peak_bp"),
                def.base_mid_peak_bp,
            )?;
            if def.base_mid_peak_bp <= def.base_low_yield_bp {
                return Err(DataCompileError::Validation {
                    file: file.to_string(),
                    pointer: format!("/physics/domains/domains/{slug}/base_mid_peak_bp"),
                    message: "base_mid_peak_bp must exceed base_low_yield_bp".to_string(),
                });
            }
        }
        Ok(())
    }
}

/// Static definition of one material family from `data/v2/physics/materials.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhysicsMaterialDef {
    pub id: String,
    pub enum_name: String,
    pub label_zh: String,
    pub feed_resource: String,
    pub import_free: bool,
    pub base_stress_ceiling_bp: i64,
    pub base_mass_saving_bp: i64,
    pub grade_thresholds_bp: [i64; 4],
}

/// Map of canonical material families loaded from `data/v2/physics/materials.json`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PhysicsMaterialsData {
    pub families: BTreeMap<String, PhysicsMaterialDef>,
}

impl PhysicsMaterialsData {
    pub fn validate(&self, file: &str) -> Result<(), DataCompileError> {
        if self.families.len() < 4 {
            return Err(DataCompileError::Validation {
                file: file.to_string(),
                pointer: "/physics/materials".to_string(),
                message: format!("expected at least 4 material families, found {}", self.families.len()),
            });
        }
        for (k, m) in &self.families {
            if &m.id != k {
                return Err(DataCompileError::Validation {
                    file: file.to_string(),
                    pointer: format!("/physics/materials/{k}/id"),
                    message: format!("material key `{k}` does not match id `{}`", m.id),
                });
            }
            if m.enum_name.is_empty() || m.label_zh.is_empty() || m.feed_resource.is_empty() {
                return Err(DataCompileError::Validation {
                    file: file.to_string(),
                    pointer: format!("/physics/materials/{k}"),
                    message: "material metadata fields must be non-empty".to_string(),
                });
            }
            check_ratio_bp(
                file,
                &format!("/physics/materials/{k}/base_stress_ceiling_bp"),
                m.base_stress_ceiling_bp,
            )?;
            check_ratio_bp(
                file,
                &format!("/physics/materials/{k}/base_mass_saving_bp"),
                m.base_mass_saving_bp,
            )?;
            check_strictly_increasing(
                file,
                &format!("/physics/materials/{k}/grade_thresholds_bp"),
                &m.grade_thresholds_bp,
            )?;
            for (idx, &thr) in m.grade_thresholds_bp.iter().enumerate() {
                check_share_bp(
                    file,
                    &format!("/physics/materials/{k}/grade_thresholds_bp/{idx}"),
                    thr,
                )?;
            }
        }
        Ok(())
    }
}

fn default_proc_standard() -> String {
    "proc_standard".to_string()
}

/// Static Gen-0 baseline component anchored inside `[1800, 3000] bp` from `data/v2/physics/components_gen0.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Gen0ComponentDef {
    pub id: String,
    pub name: String,
    pub category: String,
    pub subtype: String,
    pub material_family: String,
    pub domain_id: String,
    #[serde(default = "default_proc_standard")]
    pub process_id: String,
    pub intensity_bp: u16,
    pub tuning_bp: u16,
}

/// Complete catalog of Gen-0 baseline components loaded from `data/v2/physics/components_gen0.json`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Gen0ComponentCatalogData {
    pub components: BTreeMap<String, Gen0ComponentDef>,
}

impl Gen0ComponentCatalogData {
    pub fn validate(
        &self,
        domains: &PhysicsDomainsData,
        materials: &PhysicsMaterialsData,
        file: &str,
    ) -> Result<(), DataCompileError> {
        if self.components.len() < 28 {
            return Err(DataCompileError::Validation {
                file: file.to_string(),
                pointer: "/physics/components_gen0".to_string(),
                message: format!(
                    "expected at least 28 Gen-0 baseline components, found {}",
                    self.components.len()
                ),
            });
        }
        for (k, c) in &self.components {
            if &c.id != k {
                return Err(DataCompileError::Validation {
                    file: file.to_string(),
                    pointer: format!("/physics/components_gen0/{k}/id"),
                    message: format!("component key `{k}` does not match id `{}`", c.id),
                });
            }
            if !matches!(
                c.category.as_str(),
                "thruster" | "reactor" | "hull_shell" | "cabin" | "control" | "radiator" | "weapon"
            ) {
                return Err(DataCompileError::Validation {
                    file: file.to_string(),
                    pointer: format!("/physics/components_gen0/{k}/category"),
                    message: format!("unknown component category `{}`", c.category),
                });
            }
            if !domains.domains.contains_key(&c.domain_id) {
                return Err(DataCompileError::Validation {
                    file: file.to_string(),
                    pointer: format!("/physics/components_gen0/{k}/domain_id"),
                    message: format!("unknown domain_id `{}`", c.domain_id),
                });
            }
            if !materials.families.contains_key(&c.material_family) {
                return Err(DataCompileError::Validation {
                    file: file.to_string(),
                    pointer: format!("/physics/components_gen0/{k}/material_family"),
                    message: format!("unknown material_family `{}`", c.material_family),
                });
            }
            let inten = c.intensity_bp as i64;
            if inten < domains.low_energy_anchor_min_bp || inten > domains.low_energy_anchor_max_bp {
                return Err(DataCompileError::Validation {
                    file: file.to_string(),
                    pointer: format!("/physics/components_gen0/{k}/intensity_bp"),
                    message: format!(
                        "Gen-0 intensity_bp {inten} outside low-energy anchor window [{}..={}]",
                        domains.low_energy_anchor_min_bp, domains.low_energy_anchor_max_bp
                    ),
                });
            }
            let tune = c.tuning_bp as i64;
            if !(4_800..=5_200).contains(&tune) {
                return Err(DataCompileError::Validation {
                    file: file.to_string(),
                    pointer: format!("/physics/components_gen0/{k}/tuning_bp"),
                    message: format!("Gen-0 tuning_bp {tune} outside anchor band [4800..=5200]"),
                });
            }
        }
        Ok(())
    }
}

/// Canonical string-ID -> dense-index catalog tables locked during live hot-reload
/// (`old_data.dense_id_tables == staged_data.dense_id_tables`, closing `C-B5` / `C-M5`!).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct CatalogDenseIdTables {
    pub narrative_event_ids: Vec<String>,
    pub lut_1d_ids: Vec<String>,
    pub ground_unit_ids: Vec<String>,
    #[serde(default)]
    pub physics_domain_ids: Vec<String>,
    #[serde(default)]
    pub physics_material_ids: Vec<String>,
    #[serde(default)]
    pub gen0_component_ids: Vec<String>,
}

/// Serializable archive blob stored deduplicated by `bundle_hash` in SQLite `v2_bundle_blobs`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct V2BundleArchiveBlob {
    pub bundle_hash: String,
    pub data_hash: String,
    pub script_hash: String,
    pub mod_stack: Vec<String>,
    pub merged_json_root: Value,
    pub lua_sources: BTreeMap<String, String>,
}

/// Layer-1 Combat, Swarm Autopsy, Human Wreckage Intel, Bio-Excision & Starbase Siege data (`data/v2/combat/combat_formulas.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CombatFormulasData {
    pub heavy_armor_deflect: HeavyArmorDeflectData,
    pub swarm_autopsy_curve: SwarmAutopsyCurveData,
    pub human_wreckage_intel: HumanWreckageIntelData,
    pub bio_excision: BioExcisionData,
    pub starbase_and_siege: StarbaseAndSiegeData,
    #[serde(default)]
    pub regional_damage_and_malfunction: RegionalDamageAndMalfunctionData,
    #[serde(default)]
    pub boarding_tactics: BoardingTacticsData,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegionalDamageAndMalfunctionData {
    pub evasion_min_hit_bp: i64,
    pub malfunction_rel_threshold_bp: i64,
    pub malfunction_slope_num: i64,
    pub malfunction_slope_den: i64,
    pub malfunction_max_prob_bp: i64,
    pub destroyed_weapon_firepower_cap_bp: u32,
    pub destroyed_pd_cap_bp: u32,
    pub destroyed_thruster_accel_cap_bp: u32,
    pub destroyed_thermal_duty_floor_bp: u32,
    pub non_civ_min_firepower_scale_bp: u32,
    pub non_civ_min_accel_scale_bp: u32,
}

impl Default for RegionalDamageAndMalfunctionData {
    fn default() -> Self {
        Self {
            evasion_min_hit_bp: 1_500,
            malfunction_rel_threshold_bp: 9_650,
            malfunction_slope_num: 38,
            malfunction_slope_den: 100,
            malfunction_max_prob_bp: 1_650,
            destroyed_weapon_firepower_cap_bp: 1_200,
            destroyed_pd_cap_bp: 800,
            destroyed_thruster_accel_cap_bp: 1_200,
            destroyed_thermal_duty_floor_bp: 4_200,
            non_civ_min_firepower_scale_bp: 4_500,
            non_civ_min_accel_scale_bp: 5_000,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoardingTacticsData {
    pub magazine_detonation_max_hp_loss_bp: i64,
    pub capture_min_cmd_size: u32,
    pub sabotage_accel_threshold_milli: i64,
    pub destroy_magazine_fp_ratio_bp: i64,
}

impl Default for BoardingTacticsData {
    fn default() -> Self {
        Self {
            magazine_detonation_max_hp_loss_bp: 3_500,
            capture_min_cmd_size: 4,
            sabotage_accel_threshold_milli: 2_800,
            destroy_magazine_fp_ratio_bp: 13_500,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeavyArmorDeflectData {
    pub threshold_ratio_bp: i64,
    pub floor_bp: i64,
    pub full_bp: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SwarmAutopsyCurveData {
    pub kinetic_base_bp: i64,
    pub kinetic_span_bp: i64,
    pub kinetic_min_bp: i64,
    pub kinetic_max_bp: i64,
    pub missile_base_bp: i64,
    pub missile_span_bp: i64,
    pub missile_min_bp: i64,
    pub missile_max_bp: i64,
    pub thermal_knee_intel_bp: i64,
    pub thermal_low_base_bp: i64,
    pub thermal_low_span_bp: i64,
    pub thermal_high_base_bp: i64,
    pub thermal_high_span_bp: i64,
    pub thermal_min_bp: i64,
    pub thermal_max_bp: i64,
    pub incoming_mitigation_span_bp: i64,
    pub incoming_mitigation_min_bp: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HumanWreckageIntelData {
    pub min_active_depth_bp: u32,
    pub classify_min_depth_bp: u32,
    pub smooth_old_weight_pct: u32,
    pub smooth_new_weight_pct: u32,
    pub resist_asymmetry_threshold_bp: u32,
    pub asymmetry_primary_bonus_bp: i64,
    pub asymmetry_missile_bonus_bp: i64,
    pub balanced_calibration_bonus_bp: i64,
    pub thin_pd_threshold_bp: u32,
    pub thin_pd_missile_bonus_bp: i64,
    pub incoming_mitigation_span_bp: i64,
    pub incoming_mitigation_min_bp: i64,
    pub max_volley_mult_bp: i64,
    pub swarm_round_base_depth_gain: u32,
    pub swarm_round_kill_depth_gain: u32,
    pub swarm_round_loss_depth_gain: u32,
    pub swarm_round_depth_cap: u32,
    pub swarm_global_share_pct: u32,
    pub swarm_global_min_gain: u32,
    pub human_round_base_depth_gain: u32,
    pub human_round_kill_depth_gain: u32,
    pub human_round_loss_depth_gain: u32,
    pub human_round_depth_cap: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BioExcisionData {
    pub battleship_raw_bp: u32,
    pub other_hull_raw_bp: u32,
    pub polity_crisis_cap_bp: u32,
    pub galaxy_crisis_cap_bp: u32,
    pub act1_threshold_bp: u32,
    pub act1_ceiling_bp: u32,
    pub act2_threshold_bp: u32,
    pub act2_ceiling_bp: u32,
    pub global_propagation_pct: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StarbaseAndSiegeData {
    pub peacetime_starbase_monthly_repair_pct: i64,
    pub peacetime_starbase_min_repair_hp: i64,
    pub swarm_purge_starbase_restore_pct: i64,
    pub swarm_purge_starbase_min_hp: i64,
    pub human_capital_fall_months: u32,
    pub swarm_capital_fall_months: u32,
    pub swarm_unmanned_occ_decay_months: u32,
    pub relocation_stability_penalty_bp: u32,
    pub relocation_stability_floor_bp: u32,
}

/// Layer-1 Two-Tier Maintenance, Convex Rationing (MEL) & Duane Reliability data (`data/v2/shipbuilding/maintenance_and_reliability.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MaintenanceAndReliabilityData {
    pub category_criticality_weights: BTreeMap<String, i64>,
    pub convex_rationing: ConvexRationingData,
    pub duane_reliability: DuaneReliabilityData,
    pub reliability_upkeep: ReliabilityUpkeepData,
    pub condition_upkeep_mult_bp: BTreeMap<String, i64>,
    pub base_hull_monthly_sla_milli: BTreeMap<String, i64>,
    pub base_part_unit_monthly_upkeep_milli: BTreeMap<String, i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConvexRationingData {
    pub step_bp: u32,
    pub convex_overtake_divisor: i64,
    pub perf_linear_bp: i64,
    pub perf_quad_bp: i64,
    pub perf_floor_bp: u32,
    pub corp_part_budget_share_of_sla_bp: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DuaneReliabilityData {
    pub min_init_bp: u32,
    pub min_target_bp: u32,
    pub max_rel_bp: u32,
    pub bench_cycle_weight: u64,
    pub sea_trial_cycle_weight: u64,
    pub combat_cycle_weight: u64,
    pub service_part_month_weight: u64,
    pub max_service_part_months: u64,
    pub maturity_isqrt_scale: i64,
    pub maturity_isqrt_div: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReliabilityUpkeepData {
    pub eff_rel_min_bp: i64,
    pub eff_rel_max_bp: i64,
    pub wear_penalty_div: i64,
    pub base_mult_bp: i64,
    pub linear_num: i64,
    pub linear_den: i64,
    pub quad_div: i64,
    pub min_mult_bp: i64,
    pub max_mult_bp: i64,
}

/// Layer-1 Shipbuilding, Standing Testbed, Bare-Hull Outfitting, Targeted Revision & Component-Diff Refit data (`data/v2/shipbuilding/shipbuilding_formulas.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShipbuildingFormulasData {
    pub testbed: TestbedData,
    pub bare_hull_outfitting: BareHullOutfittingData,
    pub targeted_revisions: BTreeMap<String, TargetedRevisionDef>,
    pub component_diff_refit: ComponentDiffRefitData,
    #[serde(default)]
    pub sea_trial_calibration: SeaTrialCalibrationData,
    #[serde(default)]
    pub rd_specialization: RdSpecializationData,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeaTrialCalibrationData {
    pub uncertainty_halving_div: i64,
    pub exceed_bonus_threshold_bp: i64,
    pub cred_delta_exceeded_high_bp: i64,
    pub cred_delta_on_target_bp: i64,
    pub cred_delta_minor_shortfall_bp: i64,
    pub cred_delta_redline_failed_bp: i64,
    pub minor_shortfall_price_offset_bp: i64,
    pub minor_shortfall_price_min_bp: i64,
    pub minor_shortfall_price_max_bp: i64,
    pub redline_failed_price_bp: i64,
    pub minor_rect_cost_bp: i64,
    pub minor_rect_min_milli: i64,
    pub redline_rect_cost_bp: i64,
    pub redline_rect_min_milli: i64,
}

impl Default for SeaTrialCalibrationData {
    fn default() -> Self {
        Self {
            uncertainty_halving_div: 2,
            exceed_bonus_threshold_bp: 250,
            cred_delta_exceeded_high_bp: 450,
            cred_delta_on_target_bp: 300,
            cred_delta_minor_shortfall_bp: -450,
            cred_delta_redline_failed_bp: -1_100,
            minor_shortfall_price_offset_bp: -150,
            minor_shortfall_price_min_bp: 7_200,
            minor_shortfall_price_max_bp: 9_600,
            redline_failed_price_bp: 6_000,
            minor_rect_cost_bp: 1_500,
            minor_rect_min_milli: 120_000,
            redline_rect_cost_bp: 2_600,
            redline_rect_min_milli: 220_000,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RdSpecializationData {
    pub fom_gen_thresholds_bp: Vec<i64>,
    pub focus_linear_gain_bp: i64,
    pub focus_quad_gain_bp: i64,
    pub private_capital_broad_rd_threshold_bp: i64,
    pub vendor_agility_max_mult_bp: i64,
}

impl Default for RdSpecializationData {
    fn default() -> Self {
        Self {
            fom_gen_thresholds_bp: vec![10_000, 10_600, 11_300, 12_050, 12_750, 13_400],
            focus_linear_gain_bp: 1_100,
            focus_quad_gain_bp: 1_650,
            private_capital_broad_rd_threshold_bp: 7_200,
            vendor_agility_max_mult_bp: 15_500,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestbedData {
    pub secondhand_purchase_discount_bp: i64,
    pub retrofit_cost_share_bp: i64,
    pub retrofit_min_cost_milli: i64,
    pub monthly_duane_part_months_bonus: u64,
    pub monthly_rel_ceiling_bp: u32,
    pub auto_select_rel_threshold_bp: u32,
    pub pitch_uncertainty_reduction_per_testbed_bp: i64,
    pub pitch_uncertainty_reduction_cap_bp: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BareHullOutfittingData {
    pub prototype_bare_hull_labor_pct: u64,
    pub standard_outfitting_labor_pct: u64,
    pub revised_outfitting_labor_pct: u64,
    pub lead_ship_test_wiring_mass_pct: i64,
    pub truncate_series_discount_bp: i64,
    pub voyager_liquidation_price_bp: i64,
    pub voyager_liquidation_min_price_milli: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TargetedRevisionDef {
    pub label_zh: String,
    pub cost_mult_bp: i64,
    pub min_cost_milli: i64,
    pub price_scale_bp: i64,
    pub armor_mult_bp: i64,
    pub armor_min_add_milli: i64,
    pub max_hp_mult_bp: i64,
    pub dv_mult_bp: i64,
    pub accel_mult_bp: i64,
    pub pd_mult_bp: i64,
    pub pd_min_firepower_pct: i64,
    pub pd_min_add_milli: i64,
    pub firepower_mult_bp: i64,
    pub penetration_mult_bp: i64,
    pub ew_power_delta_bp: i64,
    pub reliability_delta_bp: i64,
    pub reliability_cap_bp: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComponentDiffRefitData {
    pub non_keel_material_share_bp: u32,
    pub part_diff_min_share_bp: u32,
    pub part_diff_max_share_bp: u32,
    pub axis_thruster_share_bp: u32,
    pub axis_weapon_share_bp: u32,
    pub axis_armor_share_bp: u32,
    pub axis_automation_share_bp: u32,
    pub axis_process_share_bp: u32,
    pub axis_min_share_bp: u32,
    pub axis_max_share_bp: u32,
    pub salvage_base_rate_bp: i64,
    pub salvage_min_rate_bp: i64,
    pub salvage_max_rate_bp: i64,
    pub non_keel_labor_pct: i64,
    pub strip_and_install_pct: i64,
    pub min_refit_labor_hours: u32,
    pub max_refit_labor_hours: u32,
    pub min_refit_days: u32,
    pub conversion_overhead_bp: i64,
    pub conversion_per_part_milli: i64,
    pub rd_amort_base_bp: i64,
    pub rd_amort_tech_num: i64,
    pub rd_amort_tech_den: i64,
    pub rd_amort_per_frontier_bp: i64,
    pub rd_amort_min_bp: i64,
    pub rd_amort_max_bp: i64,
    pub profit_margin_min_bp: i64,
    pub profit_margin_max_bp: i64,
    pub min_profit_milli: i64,
    pub min_direct_cost_milli: i64,
    pub rolling_zone_max_share_bp: u32,
    pub rolling_zone_labor_pct: u64,
}

/// Layer-1 PRM+ 5x8 Doctrine Payoff Matrix, Default Resource Prices, Corp Safety Floor & RFQ Pricing (`data/v2/ai/prm_and_pricing.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrmAndPricingData {
    pub prm_payoff_matrix: BTreeMap<String, BTreeMap<String, i64>>,
    pub default_base_prices_milli: BTreeMap<String, i64>,
    #[serde(default)]
    pub firm_base_prices_milli: BTreeMap<String, i64>,
    #[serde(default)]
    pub market_vwap_damping: MarketVwapDampingData,
    pub corp_safety_floor: CorpSafetyFloorData,
    pub rfq_pricing: RfqPricingData,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarketVwapDampingData {
    pub old_price_weight: i64,
    pub vwap_weight: i64,
    pub pressure_divisor: i64,
    pub min_volume_floor_milli: i64,
    pub step_lo_bp: i64,
    pub step_hi_bp: i64,
    pub abs_lo_bp: i64,
    pub abs_hi_bp: i64,
}

impl Default for MarketVwapDampingData {
    fn default() -> Self {
        Self {
            old_price_weight: 3,
            vwap_weight: 1,
            pressure_divisor: 10,
            min_volume_floor_milli: 1_000,
            step_lo_bp: 9_000,
            step_hi_bp: 11_000,
            abs_lo_bp: 3_500,
            abs_hi_bp: 35_000,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CorpSafetyFloorData {
    pub fixed_cost_months: i64,
    pub min_rd_reserve_milli: i64,
    pub min_keel_material_buffer_milli: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RfqPricingData {
    pub base_margin_bp: i64,
    pub monopoly_bonus_bp: i64,
    pub wartime_bonus_bp: i64,
    pub low_cash_discount_bp: i64,
    pub min_margin_bp: i64,
    pub max_margin_bp: i64,
}

/// Fully compiled, validated, content-addressed V2 data + script bundle (`Arc<CompiledV2Data>`).
#[derive(Debug, Clone)]
pub struct CompiledV2Data {
    pub bundle_hash: String,
    pub data_hash: String,
    pub script_hash: String,
    pub mod_stack: Vec<String>,
    pub rules: RulesData,
    pub ai_weights: AiWeightsData,
    pub narrative_events: BTreeMap<String, NarrativeEventDef>,
    pub lut_registry: LutRegistrySpec,
    pub ground_units: BTreeMap<String, GroundUnitDef>,
    pub void_swarm: VoidSwarmData,
    pub swarm_strains: BTreeMap<String, SwarmStrainDef>,
    pub wild_factions: WildFactionsData,
    pub physics_domains: PhysicsDomainsData,
    pub physics_materials: PhysicsMaterialsData,
    pub gen0_components: Gen0ComponentCatalogData,
    pub vassal_governor: VassalGovernorData,
    pub peacetime_and_pitch: PeacetimeAndPitchData,
    pub world_systems: WorldSystemsData,
    pub combat_formulas: CombatFormulasData,
    pub maintenance_and_reliability: MaintenanceAndReliabilityData,
    pub shipbuilding_formulas: ShipbuildingFormulasData,
    pub prm_and_pricing: PrmAndPricingData,
    pub dense_id_tables: CatalogDenseIdTables,
    pub merged_json_root: Value,
    pub lua_sources: BTreeMap<String, String>,
}

const EMBED_CORE_RULES: &str = include_str!("../../../data/v2/rules/core_rules.json");
const EMBED_AI_WEIGHTS: &str = include_str!("../../../data/v2/ai/weights.json");
const EMBED_NARRATIVE_EVENTS: &str = include_str!("../../../data/v2/events/narrative_events.json");
const EMBED_LUTS: &str = include_str!("../../../data/v2/formulas/luts.json");
const EMBED_GROUND_UNITS: &str = include_str!("../../../data/v2/units/ground_units.json");
const EMBED_VOID_SWARM: &str = include_str!("../../../data/v2/crises/void_swarm.json");
const EMBED_SWARM_STRAINS: &str = include_str!("../../../data/v2/crises/swarm_strains.json");
const EMBED_WILD_FACTIONS: &str = include_str!("../../../data/v2/crises/wild_factions.json");
const EMBED_PHYSICS_DOMAINS: &str = include_str!("../../../data/v2/physics/domains.json");
const EMBED_PHYSICS_MATERIALS: &str = include_str!("../../../data/v2/physics/materials.json");
const EMBED_COMPONENTS_GEN0: &str = include_str!("../../../data/v2/physics/components_gen0.json");
const EMBED_VASSAL_GOVERNOR: &str = include_str!("../../../data/v2/governance/vassal_governor.json");
const EMBED_PEACETIME_PITCH: &str = include_str!("../../../data/v2/economy/peacetime_and_pitch.json");
const EMBED_WORLD_SYSTEMS: &str = include_str!("../../../data/v2/world/voyagers_blindbox_rebellion.json");
const EMBED_COMBAT_FORMULAS: &str = include_str!("../../../data/v2/combat/combat_formulas.json");
const EMBED_MAINT_RELIABILITY: &str =
    include_str!("../../../data/v2/shipbuilding/maintenance_and_reliability.json");
const EMBED_SHIPBUILDING_FORMULAS: &str =
    include_str!("../../../data/v2/shipbuilding/shipbuilding_formulas.json");
const EMBED_PRM_AND_PRICING: &str = include_str!("../../../data/v2/ai/prm_and_pricing.json");

const EMBED_LUA_DAILY_CURVES: &str = include_str!("../../../scripts/v2/formulas/daily_curves.lua");
const EMBED_LUA_EVENTS: &str = include_str!("../../../scripts/v2/narrative/events.lua");
const EMBED_LUA_SWARM_DIRECTOR: &str = include_str!("../../../scripts/v2/directors/swarm_director.lua");
const EMBED_LUA_WILD_DIRECTOR: &str = include_str!("../../../scripts/v2/directors/wild_director.lua");
const EMBED_LUA_COSMOS_GENERATE: &str = include_str!("../../../scripts/v2/cosmos/generate.lua");
const EMBED_LUA_COSMOS_EVAL: &str = include_str!("../../../scripts/v2/cosmos/eval.lua");
const EMBED_LUA_CORP_SCIENCE_AI: &str = include_str!("../../../scripts/v2/ai/corp_science_ai.lua");
const EMBED_LUA_VASSAL_GOVERNOR: &str = include_str!("../../../scripts/v2/governance/vassal_governor.lua");
const EMBED_LUA_PEACETIME_POLICY: &str = include_str!("../../../scripts/v2/economy/peacetime_policy.lua");
const EMBED_LUA_PARLIAMENT_REBELLION: &str = include_str!("../../../scripts/v2/world/parliament_rebellion.lua");
const EMBED_LUA_BLINDBOX_VOYAGERS: &str = include_str!("../../../scripts/v2/world/blind_box_and_voyagers.lua");
const EMBED_LUA_SOVEREIGN_CORP_AI: &str = include_str!("../../../scripts/v2/ai/sovereign_and_corp_ai.lua");
const EMBED_LUA_COMBAT_RULES: &str = include_str!("../../../scripts/v2/combat/combat_rules.lua");
const EMBED_LUA_MAINT_TRIALS: &str =
    include_str!("../../../scripts/v2/shipbuilding/maintenance_and_trials.lua");
const EMBED_LUA_SHIP_PRICING_REVISION: &str =
    include_str!("../../../scripts/v2/shipbuilding/ship_pricing_and_revision.lua");

static OFFICIAL_BASE_CACHE: OnceLock<Arc<CompiledV2Data>> = OnceLock::new();

impl CompiledV2Data {
    /// Static reference to the compile-time embedded official base (zero leak, zero deadlock).
    pub fn official_base_static() -> &'static Self {
        let _ = Self::official_base();
        OFFICIAL_BASE_CACHE
            .get()
            .expect("OFFICIAL_BASE_CACHE initialized")
            .as_ref()
    }

    /// Returns the compile-time embedded official base data+script bundle (cached in `OnceLock`).
    /// Eliminates ALL duplicated hardcoded Rust defaults!
    pub fn official_base() -> Arc<Self> {
        OFFICIAL_BASE_CACHE
            .get_or_init(|| {
                let mut merger = LayeredDataMerger::new();
                merger
                    .mount_base(
                        &["rules", "core_rules"],
                        "data/v2/rules/core_rules.json",
                        parse_strict_integer_json("data/v2/rules/core_rules.json", EMBED_CORE_RULES)
                            .expect("embedded core_rules.json must pass strict integer gate"),
                    )
                    .expect("mount core_rules");
                merger
                    .mount_base(
                        &["ai", "weights"],
                        "data/v2/ai/weights.json",
                        parse_strict_integer_json("data/v2/ai/weights.json", EMBED_AI_WEIGHTS)
                            .expect("embedded weights.json must pass strict integer gate"),
                    )
                    .expect("mount weights");
                merger
                    .mount_base(
                        &["events", "narrative_events"],
                        "data/v2/events/narrative_events.json",
                        parse_strict_integer_json(
                            "data/v2/events/narrative_events.json",
                            EMBED_NARRATIVE_EVENTS,
                        )
                        .expect("embedded narrative_events.json must pass strict integer gate"),
                    )
                    .expect("mount narrative_events");
                merger
                    .mount_base(
                        &["formulas"],
                        "data/v2/formulas/luts.json",
                        parse_strict_integer_json("data/v2/formulas/luts.json", EMBED_LUTS)
                            .expect("embedded luts.json must pass strict integer gate"),
                    )
                    .expect("mount luts");
                merger
                    .mount_base(
                        &["units", "ground_units"],
                        "data/v2/units/ground_units.json",
                        parse_strict_integer_json("data/v2/units/ground_units.json", EMBED_GROUND_UNITS)
                            .expect("embedded ground_units.json must pass strict integer gate"),
                    )
                    .expect("mount ground_units");
                merger
                    .mount_base(
                        &["crises", "void_swarm"],
                        "data/v2/crises/void_swarm.json",
                        parse_strict_integer_json("data/v2/crises/void_swarm.json", EMBED_VOID_SWARM)
                            .expect("embedded void_swarm.json must pass strict integer gate"),
                    )
                    .expect("mount void_swarm");
                merger
                    .mount_base(
                        &["crises", "swarm_strains"],
                        "data/v2/crises/swarm_strains.json",
                        parse_strict_integer_json("data/v2/crises/swarm_strains.json", EMBED_SWARM_STRAINS)
                            .expect("embedded swarm_strains.json must pass strict integer gate"),
                    )
                    .expect("mount swarm_strains");
                merger
                    .mount_base(
                        &["crises", "wild_factions"],
                        "data/v2/crises/wild_factions.json",
                        parse_strict_integer_json("data/v2/crises/wild_factions.json", EMBED_WILD_FACTIONS)
                            .expect("embedded wild_factions.json must pass strict integer gate"),
                    )
                    .expect("mount wild_factions");
                merger
                    .mount_base(
                        &["physics", "domains"],
                        "data/v2/physics/domains.json",
                        parse_strict_integer_json("data/v2/physics/domains.json", EMBED_PHYSICS_DOMAINS)
                            .expect("embedded physics/domains.json must pass strict integer gate"),
                    )
                    .expect("mount physics/domains");
                merger
                    .mount_base(
                        &["physics", "materials"],
                        "data/v2/physics/materials.json",
                        parse_strict_integer_json("data/v2/physics/materials.json", EMBED_PHYSICS_MATERIALS)
                            .expect("embedded physics/materials.json must pass strict integer gate"),
                    )
                    .expect("mount physics/materials");
                merger
                    .mount_base(
                        &["physics", "components_gen0"],
                        "data/v2/physics/components_gen0.json",
                        parse_strict_integer_json(
                            "data/v2/physics/components_gen0.json",
                            EMBED_COMPONENTS_GEN0,
                        )
                        .expect("embedded physics/components_gen0.json must pass strict integer gate"),
                    )
                    .expect("mount physics/components_gen0");
                merger
                    .mount_base(
                        &["governance", "vassal_governor"],
                        "data/v2/governance/vassal_governor.json",
                        parse_strict_integer_json(
                            "data/v2/governance/vassal_governor.json",
                            EMBED_VASSAL_GOVERNOR,
                        )
                        .expect("embedded governance/vassal_governor.json must pass strict integer gate"),
                    )
                    .expect("mount governance/vassal_governor");
                merger
                    .mount_base(
                        &["economy", "peacetime_and_pitch"],
                        "data/v2/economy/peacetime_and_pitch.json",
                        parse_strict_integer_json(
                            "data/v2/economy/peacetime_and_pitch.json",
                            EMBED_PEACETIME_PITCH,
                        )
                        .expect("embedded economy/peacetime_and_pitch.json must pass strict integer gate"),
                    )
                    .expect("mount economy/peacetime_and_pitch");
                merger
                    .mount_base(
                        &["world", "voyagers_blindbox_rebellion"],
                        "data/v2/world/voyagers_blindbox_rebellion.json",
                        parse_strict_integer_json(
                            "data/v2/world/voyagers_blindbox_rebellion.json",
                            EMBED_WORLD_SYSTEMS,
                        )
                        .expect("embedded world/voyagers_blindbox_rebellion.json must pass strict integer gate"),
                    )
                    .expect("mount world/voyagers_blindbox_rebellion");
                merger
                    .mount_base(
                        &["combat", "combat_formulas"],
                        "data/v2/combat/combat_formulas.json",
                        parse_strict_integer_json(
                            "data/v2/combat/combat_formulas.json",
                            EMBED_COMBAT_FORMULAS,
                        )
                        .expect("embedded combat/combat_formulas.json must pass strict integer gate"),
                    )
                    .expect("mount combat/combat_formulas");
                merger
                    .mount_base(
                        &["shipbuilding", "maintenance_and_reliability"],
                        "data/v2/shipbuilding/maintenance_and_reliability.json",
                        parse_strict_integer_json(
                            "data/v2/shipbuilding/maintenance_and_reliability.json",
                            EMBED_MAINT_RELIABILITY,
                        )
                        .expect("embedded shipbuilding/maintenance_and_reliability.json must pass strict integer gate"),
                    )
                    .expect("mount shipbuilding/maintenance_and_reliability");
                merger
                    .mount_base(
                        &["shipbuilding", "shipbuilding_formulas"],
                        "data/v2/shipbuilding/shipbuilding_formulas.json",
                        parse_strict_integer_json(
                            "data/v2/shipbuilding/shipbuilding_formulas.json",
                            EMBED_SHIPBUILDING_FORMULAS,
                        )
                        .expect("embedded shipbuilding/shipbuilding_formulas.json must pass strict integer gate"),
                    )
                    .expect("mount shipbuilding/shipbuilding_formulas");
                merger
                    .mount_base(
                        &["ai", "prm_and_pricing"],
                        "data/v2/ai/prm_and_pricing.json",
                        parse_strict_integer_json(
                            "data/v2/ai/prm_and_pricing.json",
                            EMBED_PRM_AND_PRICING,
                        )
                        .expect("embedded ai/prm_and_pricing.json must pass strict integer gate"),
                    )
                    .expect("mount ai/prm_and_pricing");

                let mut lua_sources = BTreeMap::new();
                lua_sources.insert(
                    "formulas/daily_curves.lua".to_string(),
                    EMBED_LUA_DAILY_CURVES.to_string(),
                );
                lua_sources.insert(
                    "narrative/events.lua".to_string(),
                    EMBED_LUA_EVENTS.to_string(),
                );
                lua_sources.insert(
                    "directors/swarm_director.lua".to_string(),
                    EMBED_LUA_SWARM_DIRECTOR.to_string(),
                );
                lua_sources.insert(
                    "directors/wild_director.lua".to_string(),
                    EMBED_LUA_WILD_DIRECTOR.to_string(),
                );
                lua_sources.insert(
                    "cosmos/generate.lua".to_string(),
                    EMBED_LUA_COSMOS_GENERATE.to_string(),
                );
                lua_sources.insert(
                    "cosmos/eval.lua".to_string(),
                    EMBED_LUA_COSMOS_EVAL.to_string(),
                );
                lua_sources.insert(
                    "ai/corp_science_ai.lua".to_string(),
                    EMBED_LUA_CORP_SCIENCE_AI.to_string(),
                );
                lua_sources.insert(
                    "governance/vassal_governor.lua".to_string(),
                    EMBED_LUA_VASSAL_GOVERNOR.to_string(),
                );
                lua_sources.insert(
                    "economy/peacetime_policy.lua".to_string(),
                    EMBED_LUA_PEACETIME_POLICY.to_string(),
                );
                lua_sources.insert(
                    "world/parliament_rebellion.lua".to_string(),
                    EMBED_LUA_PARLIAMENT_REBELLION.to_string(),
                );
                lua_sources.insert(
                    "world/blind_box_and_voyagers.lua".to_string(),
                    EMBED_LUA_BLINDBOX_VOYAGERS.to_string(),
                );
                lua_sources.insert(
                    "ai/sovereign_and_corp_ai.lua".to_string(),
                    EMBED_LUA_SOVEREIGN_CORP_AI.to_string(),
                );
                lua_sources.insert(
                    "combat/combat_rules.lua".to_string(),
                    EMBED_LUA_COMBAT_RULES.to_string(),
                );
                lua_sources.insert(
                    "shipbuilding/maintenance_and_trials.lua".to_string(),
                    EMBED_LUA_MAINT_TRIALS.to_string(),
                );
                lua_sources.insert(
                    "shipbuilding/ship_pricing_and_revision.lua".to_string(),
                    EMBED_LUA_SHIP_PRICING_REVISION.to_string(),
                );

                Arc::new(
                    Self::finalize_compiled(merger.root, lua_sources, vec!["base".to_string()])
                        .expect("embedded official_base must validate"),
                )
            })
            .clone()
    }

    /// Compile data + scripts from disk (`data/v2`, `scripts/v2`) plus optional mod directories.
    /// Falls back cleanly to embedded base files ONLY for missing base paths when `data_dir` does not exist.
    pub fn load_from_dirs(
        data_dir: &Path,
        scripts_dir: &Path,
        mod_dirs: &[PathBuf],
    ) -> Result<Arc<Self>, DataCompileError> {
        let mut merger = LayeredDataMerger::new();

        // Load base JSON files (prefer disk `data/v2/`, fallback to embedded official_base when running from temp cwd).
        let load_base_json = |rel: &str, embedded: &str| -> Result<Value, DataCompileError> {
            let p = data_dir.join(rel);
            if p.exists() {
                let raw = fs::read_to_string(&p).map_err(|e| DataCompileError::Io {
                    path: p.display().to_string(),
                    message: e.to_string(),
                })?;
                parse_strict_integer_json(&p.display().to_string(), &raw)
            } else {
                parse_strict_integer_json(rel, embedded)
            }
        };

        merger.mount_base(
            &["rules", "core_rules"],
            "rules/core_rules.json",
            load_base_json("rules/core_rules.json", EMBED_CORE_RULES)?,
        )?;
        merger.mount_base(
            &["ai", "weights"],
            "ai/weights.json",
            load_base_json("ai/weights.json", EMBED_AI_WEIGHTS)?,
        )?;
        merger.mount_base(
            &["events", "narrative_events"],
            "events/narrative_events.json",
            load_base_json("events/narrative_events.json", EMBED_NARRATIVE_EVENTS)?,
        )?;
        merger.mount_base(
            &["formulas"],
            "formulas/luts.json",
            load_base_json("formulas/luts.json", EMBED_LUTS)?,
        )?;
        merger.mount_base(
            &["units", "ground_units"],
            "units/ground_units.json",
            load_base_json("units/ground_units.json", EMBED_GROUND_UNITS)?,
        )?;
        merger.mount_base(
            &["crises", "void_swarm"],
            "crises/void_swarm.json",
            load_base_json("crises/void_swarm.json", EMBED_VOID_SWARM)?,
        )?;
        merger.mount_base(
            &["crises", "swarm_strains"],
            "crises/swarm_strains.json",
            load_base_json("crises/swarm_strains.json", EMBED_SWARM_STRAINS)?,
        )?;
        merger.mount_base(
            &["crises", "wild_factions"],
            "crises/wild_factions.json",
            load_base_json("crises/wild_factions.json", EMBED_WILD_FACTIONS)?,
        )?;
        merger.mount_base(
            &["physics", "domains"],
            "physics/domains.json",
            load_base_json("physics/domains.json", EMBED_PHYSICS_DOMAINS)?,
        )?;
        merger.mount_base(
            &["physics", "materials"],
            "physics/materials.json",
            load_base_json("physics/materials.json", EMBED_PHYSICS_MATERIALS)?,
        )?;
        merger.mount_base(
            &["physics", "components_gen0"],
            "physics/components_gen0.json",
            load_base_json("physics/components_gen0.json", EMBED_COMPONENTS_GEN0)?,
        )?;
        merger.mount_base(
            &["governance", "vassal_governor"],
            "governance/vassal_governor.json",
            load_base_json("governance/vassal_governor.json", EMBED_VASSAL_GOVERNOR)?,
        )?;
        merger.mount_base(
            &["economy", "peacetime_and_pitch"],
            "economy/peacetime_and_pitch.json",
            load_base_json("economy/peacetime_and_pitch.json", EMBED_PEACETIME_PITCH)?,
        )?;
        merger.mount_base(
            &["world", "voyagers_blindbox_rebellion"],
            "world/voyagers_blindbox_rebellion.json",
            load_base_json("world/voyagers_blindbox_rebellion.json", EMBED_WORLD_SYSTEMS)?,
        )?;
        merger.mount_base(
            &["combat", "combat_formulas"],
            "combat/combat_formulas.json",
            load_base_json("combat/combat_formulas.json", EMBED_COMBAT_FORMULAS)?,
        )?;
        merger.mount_base(
            &["shipbuilding", "maintenance_and_reliability"],
            "shipbuilding/maintenance_and_reliability.json",
            load_base_json(
                "shipbuilding/maintenance_and_reliability.json",
                EMBED_MAINT_RELIABILITY,
            )?,
        )?;
        merger.mount_base(
            &["shipbuilding", "shipbuilding_formulas"],
            "shipbuilding/shipbuilding_formulas.json",
            load_base_json(
                "shipbuilding/shipbuilding_formulas.json",
                EMBED_SHIPBUILDING_FORMULAS,
            )?,
        )?;
        merger.mount_base(
            &["ai", "prm_and_pricing"],
            "ai/prm_and_pricing.json",
            load_base_json("ai/prm_and_pricing.json", EMBED_PRM_AND_PRICING)?,
        )?;

        // Load base Lua scripts.
        let mut lua_sources = BTreeMap::new();
        for (rel, embedded) in [
            ("formulas/daily_curves.lua", EMBED_LUA_DAILY_CURVES),
            ("narrative/events.lua", EMBED_LUA_EVENTS),
            ("directors/swarm_director.lua", EMBED_LUA_SWARM_DIRECTOR),
            ("directors/wild_director.lua", EMBED_LUA_WILD_DIRECTOR),
            ("cosmos/generate.lua", EMBED_LUA_COSMOS_GENERATE),
            ("cosmos/eval.lua", EMBED_LUA_COSMOS_EVAL),
            ("ai/corp_science_ai.lua", EMBED_LUA_CORP_SCIENCE_AI),
            ("governance/vassal_governor.lua", EMBED_LUA_VASSAL_GOVERNOR),
            ("economy/peacetime_policy.lua", EMBED_LUA_PEACETIME_POLICY),
            ("world/parliament_rebellion.lua", EMBED_LUA_PARLIAMENT_REBELLION),
            ("world/blind_box_and_voyagers.lua", EMBED_LUA_BLINDBOX_VOYAGERS),
            ("ai/sovereign_and_corp_ai.lua", EMBED_LUA_SOVEREIGN_CORP_AI),
            ("combat/combat_rules.lua", EMBED_LUA_COMBAT_RULES),
            ("shipbuilding/maintenance_and_trials.lua", EMBED_LUA_MAINT_TRIALS),
            (
                "shipbuilding/ship_pricing_and_revision.lua",
                EMBED_LUA_SHIP_PRICING_REVISION,
            ),
        ] {
            let p = scripts_dir.join(rel);
            let src = if p.exists() {
                fs::read_to_string(&p).map_err(|e| DataCompileError::Io {
                    path: p.display().to_string(),
                    message: e.to_string(),
                })?
            } else {
                embedded.to_string()
            };
            lua_sources.insert(rel.to_string(), src);
        }

        // Load and sort mods deterministically by (load_order, id).
        let mut parsed_mods: Vec<(ModManifest, PathBuf)> = Vec::new();
        for dir in mod_dirs {
            let mf_path = dir.join("manifest.json");
            let raw = fs::read_to_string(&mf_path).map_err(|e| DataCompileError::Io {
                path: mf_path.display().to_string(),
                message: e.to_string(),
            })?;
            let val = parse_strict_integer_json(&mf_path.display().to_string(), &raw)?;
            let manifest: ModManifest =
                serde_json::from_value(val).map_err(|e| DataCompileError::Validation {
                    file: mf_path.display().to_string(),
                    pointer: "/".to_string(),
                    message: format!("invalid manifest.json: {e}"),
                })?;
            parsed_mods.push((manifest, dir.clone()));
        }
        parsed_mods.sort_by(|a, b| a.0.load_order.cmp(&b.0.load_order).then_with(|| a.0.id.cmp(&b.0.id)));

        let mut mod_stack = vec!["base".to_string()];
        let mut loaded_ids: BTreeSet<String> = ["base".to_string()].into_iter().collect();

        for (mf, dir) in parsed_mods {
            for dep in &mf.dependencies {
                if !loaded_ids.contains(dep) {
                    return Err(DataCompileError::Validation {
                        file: dir.join("manifest.json").display().to_string(),
                        pointer: "/dependencies".to_string(),
                        message: format!("mod `{}` requires missing or later-loaded dependency `{dep}`", mf.id),
                    });
                }
            }
            let overrides: BTreeSet<String> = mf.overrides.iter().cloned().collect();

            // Apply `definitions/` (insert-only).
            let defs_dir = dir.join("definitions");
            if defs_dir.is_dir() {
                for (rel_path, full_path) in collect_sorted_files(&defs_dir, "json")? {
                    let raw = fs::read_to_string(&full_path).map_err(|e| DataCompileError::Io {
                        path: full_path.display().to_string(),
                        message: e.to_string(),
                    })?;
                    let doc = parse_strict_integer_json(&full_path.display().to_string(), &raw)?;
                    let stem_path = rel_path.trim_end_matches(".json");
                    let mount: Vec<&str> = stem_path.split('/').collect();
                    merger.apply_definition(&mf.id, &overrides, &mount, &full_path.display().to_string(), doc)?;
                }
            }

            // Apply `patches/` (`target` + `set`/`replace`/`remove`).
            let patches_dir = dir.join("patches");
            if patches_dir.is_dir() {
                for (_rel_path, full_path) in collect_sorted_files(&patches_dir, "json")? {
                    let raw = fs::read_to_string(&full_path).map_err(|e| DataCompileError::Io {
                        path: full_path.display().to_string(),
                        message: e.to_string(),
                    })?;
                    let doc = parse_strict_integer_json(&full_path.display().to_string(), &raw)?;
                    merger.apply_patch(&mf.id, &overrides, &full_path.display().to_string(), doc)?;
                }
            }

            // Overlay `scripts/` Lua sources.
            let mod_scripts = dir.join("scripts");
            if mod_scripts.is_dir() {
                for (rel_path, full_path) in collect_sorted_files(&mod_scripts, "lua")? {
                    let src = fs::read_to_string(&full_path).map_err(|e| DataCompileError::Io {
                        path: full_path.display().to_string(),
                        message: e.to_string(),
                    })?;
                    lua_sources.insert(rel_path, src);
                }
            }

            loaded_ids.insert(mf.id.clone());
            mod_stack.push(format!("{}@{}", mf.id, mf.version));
        }

        Ok(Arc::new(Self::finalize_compiled(
            merger.root,
            lua_sources,
            mod_stack,
        )?))
    }

    /// Reconstruct a `CompiledV2Data` deterministically from a persisted `V2BundleArchiveBlob`
    /// (for exact historical epoch replay in SQLite!).
    pub fn from_archive_blob(blob: &V2BundleArchiveBlob) -> Result<Arc<Self>, DataCompileError> {
        let compiled = Self::finalize_compiled(
            blob.merged_json_root.clone(),
            blob.lua_sources.clone(),
            blob.mod_stack.clone(),
        )?;
        if compiled.bundle_hash != blob.bundle_hash {
            return Err(DataCompileError::Validation {
                file: "v2_bundle_blobs".to_string(),
                pointer: "/bundle_hash".to_string(),
                message: format!(
                    "archived bundle hash mismatch: expected {}, computed {}",
                    blob.bundle_hash, compiled.bundle_hash
                ),
            });
        }
        Ok(Arc::new(compiled))
    }

    pub fn to_archive_blob(&self) -> V2BundleArchiveBlob {
        V2BundleArchiveBlob {
            bundle_hash: self.bundle_hash.clone(),
            data_hash: self.data_hash.clone(),
            script_hash: self.script_hash.clone(),
            mod_stack: self.mod_stack.clone(),
            merged_json_root: self.merged_json_root.clone(),
            lua_sources: self.lua_sources.clone(),
        }
    }

    /// Resolve dense bitset index (`0..128`) for any canonical unit ID (`base` or `mod`).
    pub fn ground_unit_dense_index(&self, unit_id: &str) -> Option<usize> {
        self.dense_id_tables
            .ground_unit_ids
            .binary_search_by(|s| s.as_str().cmp(unit_id))
            .ok()
    }

    /// Live hot-reload structural compatibility gate (`06_final_design.md §3.1`):
    /// Adding/removing/reordering catalog dense IDs requires a fresh room — NEVER silently shifts IDs!
    pub fn check_hot_reload_compatible(&self, staged: &Self) -> Result<(), DataCompileError> {
        if self.dense_id_tables != staged.dense_id_tables {
            return Err(DataCompileError::HotReloadIncompatible {
                message: "dense_id_tables changed (added/removed/reordered catalog IDs); live hot-reload refused — start a new room for structural mod changes".to_string(),
            });
        }
        Ok(())
    }

    fn finalize_compiled(
        merged_json_root: Value,
        lua_sources: BTreeMap<String, String>,
        mod_stack: Vec<String>,
    ) -> Result<Self, DataCompileError> {
        let rules: RulesData = serde_json::from_value(
            merged_json_root
                .pointer("/rules/core_rules")
                .cloned()
                .ok_or_else(|| DataCompileError::Validation {
                    file: "core_rules.json".to_string(),
                    pointer: "/rules/core_rules".to_string(),
                    message: "missing /rules/core_rules".to_string(),
                })?,
        )
        .map_err(|e| DataCompileError::Validation {
            file: "core_rules.json".to_string(),
            pointer: "/rules/core_rules".to_string(),
            message: format!("invalid RulesData: {e}"),
        })?;
        rules.validate("core_rules.json")?;

        let ai_weights: AiWeightsData = serde_json::from_value(
            merged_json_root
                .pointer("/ai/weights")
                .cloned()
                .ok_or_else(|| DataCompileError::Validation {
                    file: "weights.json".to_string(),
                    pointer: "/ai/weights".to_string(),
                    message: "missing /ai/weights".to_string(),
                })?,
        )
        .map_err(|e| DataCompileError::Validation {
            file: "weights.json".to_string(),
            pointer: "/ai/weights".to_string(),
            message: format!("invalid AiWeightsData: {e}"),
        })?;
        ai_weights.validate("weights.json")?;

        let narrative_events: BTreeMap<String, NarrativeEventDef> = serde_json::from_value(
            merged_json_root
                .pointer("/events/narrative_events")
                .cloned()
                .ok_or_else(|| DataCompileError::Validation {
                    file: "narrative_events.json".to_string(),
                    pointer: "/events/narrative_events".to_string(),
                    message: "missing /events/narrative_events".to_string(),
                })?,
        )
        .map_err(|e| DataCompileError::Validation {
            file: "narrative_events.json".to_string(),
            pointer: "/events/narrative_events".to_string(),
            message: format!("invalid NarrativeEventDef map: {e}"),
        })?;
        for (k, ev) in &narrative_events {
            if &ev.id != k {
                return Err(DataCompileError::Validation {
                    file: "narrative_events.json".to_string(),
                    pointer: format!("/events/narrative_events/{k}/id"),
                    message: format!("event key `{k}` does not match id `{}`", ev.id),
                });
            }
            if ev.roll_max < ev.roll_min || ev.roll_max > 9_999 {
                return Err(DataCompileError::Validation {
                    file: "narrative_events.json".to_string(),
                    pointer: format!("/events/narrative_events/{k}/roll_max"),
                    message: format!("invalid roll window {}..={}", ev.roll_min, ev.roll_max),
                });
            }
        }

        let lut_registry: LutRegistrySpec = serde_json::from_value(
            merged_json_root
                .pointer("/formulas")
                .cloned()
                .ok_or_else(|| DataCompileError::Validation {
                    file: "luts.json".to_string(),
                    pointer: "/formulas".to_string(),
                    message: "missing /formulas".to_string(),
                })?,
        )
        .map_err(|e| DataCompileError::Validation {
            file: "luts.json".to_string(),
            pointer: "/formulas".to_string(),
            message: format!("invalid LutRegistrySpec: {e}"),
        })?;
        for (name, spec) in &lut_registry.luts_1d {
            if spec.x_max <= spec.x_min || spec.y_max < spec.y_min || spec.max_residual_bp < 0 {
                return Err(DataCompileError::Validation {
                    file: "luts.json".to_string(),
                    pointer: format!("/formulas/luts_1d/{name}"),
                    message: "invalid LUT 1D domain/envelope".to_string(),
                });
            }
        }

        let ground_units: BTreeMap<String, GroundUnitDef> = serde_json::from_value(
            merged_json_root
                .pointer("/units/ground_units")
                .cloned()
                .ok_or_else(|| DataCompileError::Validation {
                    file: "ground_units.json".to_string(),
                    pointer: "/units/ground_units".to_string(),
                    message: "missing /units/ground_units".to_string(),
                })?,
        )
        .map_err(|e| DataCompileError::Validation {
            file: "ground_units.json".to_string(),
            pointer: "/units/ground_units".to_string(),
            message: format!("invalid GroundUnitDef map: {e}"),
        })?;
        if ground_units.len() > UnitBitSet::MAX_UNITS {
            return Err(DataCompileError::Validation {
                file: "ground_units.json".to_string(),
                pointer: "/units/ground_units".to_string(),
                message: format!(
                    "ground_units count {} exceeds UnitBitSet max {}",
                    ground_units.len(),
                    UnitBitSet::MAX_UNITS
                ),
            });
        }
        for (k, u) in &ground_units {
            if &u.id != k || u.attack_per_100 < 1 || u.defense_per_100 < 1 || u.frontage_per_100 < 1 {
                return Err(DataCompileError::Validation {
                    file: "ground_units.json".to_string(),
                    pointer: format!("/units/ground_units/{k}"),
                    message: "unit id mismatch or non-positive attack/defense/frontage".to_string(),
                });
            }
        }

        let void_swarm: VoidSwarmData = serde_json::from_value(
            merged_json_root
                .pointer("/crises/void_swarm")
                .cloned()
                .ok_or_else(|| DataCompileError::Validation {
                    file: "void_swarm.json".to_string(),
                    pointer: "/crises/void_swarm".to_string(),
                    message: "missing /crises/void_swarm".to_string(),
                })?,
        )
        .map_err(|e| DataCompileError::Validation {
            file: "void_swarm.json".to_string(),
            pointer: "/crises/void_swarm".to_string(),
            message: format!("invalid VoidSwarmData: {e}"),
        })?;
        if void_swarm.recurrence_max_months < void_swarm.recurrence_min_months
            || void_swarm.scale_cap_bp < void_swarm.scale_floor_bp
            || void_swarm.scale_cap_bp > 15_000
        {
            return Err(DataCompileError::Validation {
                file: "void_swarm.json".to_string(),
                pointer: "/crises/void_swarm".to_string(),
                message: "invalid void_swarm recurrence or scale bounds".to_string(),
            });
        }
        check_share_bp(
            "void_swarm.json",
            "/crises/void_swarm/archived_gene_baseline_bp",
            i64::from(void_swarm.archived_gene_baseline_bp),
        )?;

        let swarm_strains: BTreeMap<String, SwarmStrainDef> = serde_json::from_value(
            merged_json_root
                .pointer("/crises/swarm_strains")
                .cloned()
                .ok_or_else(|| DataCompileError::Validation {
                    file: "swarm_strains.json".to_string(),
                    pointer: "/crises/swarm_strains".to_string(),
                    message: "missing /crises/swarm_strains".to_string(),
                })?,
        )
        .map_err(|e| DataCompileError::Validation {
            file: "swarm_strains.json".to_string(),
            pointer: "/crises/swarm_strains".to_string(),
            message: format!("invalid SwarmStrainDef map: {e}"),
        })?;
        if swarm_strains.is_empty() {
            return Err(DataCompileError::Validation {
                file: "swarm_strains.json".to_string(),
                pointer: "/crises/swarm_strains".to_string(),
                message: "swarm_strains must define at least 1 strain".to_string(),
            });
        }
        for (k, st) in &swarm_strains {
            check_ratio_bp("swarm_strains.json", &format!("/crises/swarm_strains/{k}/armor_bp"), st.armor_bp)?;
            check_ratio_bp("swarm_strains.json", &format!("/crises/swarm_strains/{k}/hp_bp"), st.hp_bp)?;
        }

        let wild_factions: WildFactionsData = serde_json::from_value(
            merged_json_root
                .pointer("/crises/wild_factions")
                .cloned()
                .ok_or_else(|| DataCompileError::Validation {
                    file: "wild_factions.json".to_string(),
                    pointer: "/crises/wild_factions".to_string(),
                    message: "missing /crises/wild_factions".to_string(),
                })?,
        )
        .map_err(|e| DataCompileError::Validation {
            file: "wild_factions.json".to_string(),
            pointer: "/crises/wild_factions".to_string(),
            message: format!("invalid WildFactionsData: {e}"),
        })?;
        if wild_factions.resurgence_max_months < wild_factions.resurgence_min_months
            || wild_factions.baseline_composite_power < 1
            || wild_factions.scale_cap_bp < wild_factions.scale_floor_bp
            || wild_factions.scale_cap_bp > 50_000
        {
            return Err(DataCompileError::Validation {
                file: "wild_factions.json".to_string(),
                pointer: "/crises/wild_factions".to_string(),
                message: "invalid wild_factions resurgence or power scaling envelope".to_string(),
            });
        }

        let physics_domains: PhysicsDomainsData = serde_json::from_value(
            merged_json_root
                .pointer("/physics/domains")
                .cloned()
                .ok_or_else(|| DataCompileError::Validation {
                    file: "physics/domains.json".to_string(),
                    pointer: "/physics/domains".to_string(),
                    message: "missing /physics/domains".to_string(),
                })?,
        )
        .map_err(|e| DataCompileError::Validation {
            file: "physics/domains.json".to_string(),
            pointer: "/physics/domains".to_string(),
            message: format!("invalid PhysicsDomainsData: {e}"),
        })?;
        physics_domains.validate("physics/domains.json")?;

        let physics_materials: PhysicsMaterialsData = serde_json::from_value(
            merged_json_root
                .pointer("/physics/materials")
                .cloned()
                .ok_or_else(|| DataCompileError::Validation {
                    file: "physics/materials.json".to_string(),
                    pointer: "/physics/materials".to_string(),
                    message: "missing /physics/materials".to_string(),
                })?,
        )
        .map_err(|e| DataCompileError::Validation {
            file: "physics/materials.json".to_string(),
            pointer: "/physics/materials".to_string(),
            message: format!("invalid PhysicsMaterialsData: {e}"),
        })?;
        physics_materials.validate("physics/materials.json")?;

        let gen0_components: Gen0ComponentCatalogData = serde_json::from_value(
            merged_json_root
                .pointer("/physics/components_gen0")
                .cloned()
                .ok_or_else(|| DataCompileError::Validation {
                    file: "physics/components_gen0.json".to_string(),
                    pointer: "/physics/components_gen0".to_string(),
                    message: "missing /physics/components_gen0".to_string(),
                })?,
        )
        .map_err(|e| DataCompileError::Validation {
            file: "physics/components_gen0.json".to_string(),
            pointer: "/physics/components_gen0".to_string(),
            message: format!("invalid Gen0ComponentCatalogData: {e}"),
        })?;
        gen0_components.validate(
            &physics_domains,
            &physics_materials,
            "physics/components_gen0.json",
        )?;

        let vassal_governor: VassalGovernorData = serde_json::from_value(
            merged_json_root
                .pointer("/governance/vassal_governor")
                .cloned()
                .ok_or_else(|| DataCompileError::Validation {
                    file: "governance/vassal_governor.json".to_string(),
                    pointer: "/governance/vassal_governor".to_string(),
                    message: "missing /governance/vassal_governor".to_string(),
                })?,
        )
        .map_err(|e| DataCompileError::Validation {
            file: "governance/vassal_governor.json".to_string(),
            pointer: "/governance/vassal_governor".to_string(),
            message: format!("invalid VassalGovernorData: {e}"),
        })?;
        if vassal_governor.feudal_charter_due_divisor_bp < 1
            || vassal_governor.operational_fief_due_divisor_bp < 1
        {
            return Err(DataCompileError::Validation {
                file: "governance/vassal_governor.json".to_string(),
                pointer: "/governance/vassal_governor".to_string(),
                message: "charter due divisors must be >= 1".to_string(),
            });
        }

        let peacetime_and_pitch: PeacetimeAndPitchData = serde_json::from_value(
            merged_json_root
                .pointer("/economy/peacetime_and_pitch")
                .cloned()
                .ok_or_else(|| DataCompileError::Validation {
                    file: "economy/peacetime_and_pitch.json".to_string(),
                    pointer: "/economy/peacetime_and_pitch".to_string(),
                    message: "missing /economy/peacetime_and_pitch".to_string(),
                })?,
        )
        .map_err(|e| DataCompileError::Validation {
            file: "economy/peacetime_and_pitch.json".to_string(),
            pointer: "/economy/peacetime_and_pitch".to_string(),
            message: format!("invalid PeacetimeAndPitchData: {e}"),
        })?;
        if peacetime_and_pitch.pitch.treasury_amortize_months < 1
            || peacetime_and_pitch.peacetime_modes.is_empty()
        {
            return Err(DataCompileError::Validation {
                file: "economy/peacetime_and_pitch.json".to_string(),
                pointer: "/economy/peacetime_and_pitch".to_string(),
                message: "invalid peacetime_and_pitch configuration".to_string(),
            });
        }

        let world_systems: WorldSystemsData = serde_json::from_value(
            merged_json_root
                .pointer("/world/voyagers_blindbox_rebellion")
                .cloned()
                .ok_or_else(|| DataCompileError::Validation {
                    file: "world/voyagers_blindbox_rebellion.json".to_string(),
                    pointer: "/world/voyagers_blindbox_rebellion".to_string(),
                    message: "missing /world/voyagers_blindbox_rebellion".to_string(),
                })?,
        )
        .map_err(|e| DataCompileError::Validation {
            file: "world/voyagers_blindbox_rebellion.json".to_string(),
            pointer: "/world/voyagers_blindbox_rebellion".to_string(),
            message: format!("invalid WorldSystemsData: {e}"),
        })?;
        if world_systems.voyagers.max_voyage_due_bp < world_systems.voyagers.min_voyage_due_bp
            || world_systems.blind_box.min_remoteness_bp >= 10_000
        {
            return Err(DataCompileError::Validation {
                file: "world/voyagers_blindbox_rebellion.json".to_string(),
                pointer: "/world/voyagers_blindbox_rebellion".to_string(),
                message: "invalid voyagers or blind_box bounds".to_string(),
            });
        }

        let combat_formulas: CombatFormulasData = serde_json::from_value(
            merged_json_root
                .pointer("/combat/combat_formulas")
                .cloned()
                .ok_or_else(|| DataCompileError::Validation {
                    file: "combat/combat_formulas.json".to_string(),
                    pointer: "/combat/combat_formulas".to_string(),
                    message: "missing /combat/combat_formulas".to_string(),
                })?,
        )
        .map_err(|e| DataCompileError::Validation {
            file: "combat/combat_formulas.json".to_string(),
            pointer: "/combat/combat_formulas".to_string(),
            message: format!("invalid CombatFormulasData: {e}"),
        })?;
        if combat_formulas.starbase_and_siege.human_capital_fall_months < 1
            || combat_formulas.starbase_and_siege.swarm_capital_fall_months < 1
            || combat_formulas.swarm_autopsy_curve.thermal_knee_intel_bp < 1
            || combat_formulas.swarm_autopsy_curve.thermal_knee_intel_bp >= 10_000
        {
            return Err(DataCompileError::Validation {
                file: "combat/combat_formulas.json".to_string(),
                pointer: "/combat/combat_formulas".to_string(),
                message: "invalid combat_formulas bounds".to_string(),
            });
        }

        let maintenance_and_reliability: MaintenanceAndReliabilityData = serde_json::from_value(
            merged_json_root
                .pointer("/shipbuilding/maintenance_and_reliability")
                .cloned()
                .ok_or_else(|| DataCompileError::Validation {
                    file: "shipbuilding/maintenance_and_reliability.json".to_string(),
                    pointer: "/shipbuilding/maintenance_and_reliability".to_string(),
                    message: "missing /shipbuilding/maintenance_and_reliability".to_string(),
                })?,
        )
        .map_err(|e| DataCompileError::Validation {
            file: "shipbuilding/maintenance_and_reliability.json".to_string(),
            pointer: "/shipbuilding/maintenance_and_reliability".to_string(),
            message: format!("invalid MaintenanceAndReliabilityData: {e}"),
        })?;
        if maintenance_and_reliability.convex_rationing.convex_overtake_divisor < 1
            || maintenance_and_reliability.convex_rationing.step_bp < 50
            || maintenance_and_reliability.duane_reliability.maturity_isqrt_div < 1
            || maintenance_and_reliability.reliability_upkeep.linear_den < 1
            || maintenance_and_reliability.reliability_upkeep.quad_div < 1
        {
            return Err(DataCompileError::Validation {
                file: "shipbuilding/maintenance_and_reliability.json".to_string(),
                pointer: "/shipbuilding/maintenance_and_reliability".to_string(),
                message: "invalid maintenance_and_reliability divisors".to_string(),
            });
        }

        let shipbuilding_formulas: ShipbuildingFormulasData = serde_json::from_value(
            merged_json_root
                .pointer("/shipbuilding/shipbuilding_formulas")
                .cloned()
                .ok_or_else(|| DataCompileError::Validation {
                    file: "shipbuilding/shipbuilding_formulas.json".to_string(),
                    pointer: "/shipbuilding/shipbuilding_formulas".to_string(),
                    message: "missing /shipbuilding/shipbuilding_formulas".to_string(),
                })?,
        )
        .map_err(|e| DataCompileError::Validation {
            file: "shipbuilding/shipbuilding_formulas.json".to_string(),
            pointer: "/shipbuilding/shipbuilding_formulas".to_string(),
            message: format!("invalid ShipbuildingFormulasData: {e}"),
        })?;
        if shipbuilding_formulas.targeted_revisions.is_empty()
            || shipbuilding_formulas.component_diff_refit.rd_amort_tech_den < 1
        {
            return Err(DataCompileError::Validation {
                file: "shipbuilding/shipbuilding_formulas.json".to_string(),
                pointer: "/shipbuilding/shipbuilding_formulas".to_string(),
                message: "invalid shipbuilding_formulas configuration".to_string(),
            });
        }

        let prm_and_pricing: PrmAndPricingData = serde_json::from_value(
            merged_json_root
                .pointer("/ai/prm_and_pricing")
                .cloned()
                .ok_or_else(|| DataCompileError::Validation {
                    file: "ai/prm_and_pricing.json".to_string(),
                    pointer: "/ai/prm_and_pricing".to_string(),
                    message: "missing /ai/prm_and_pricing".to_string(),
                })?,
        )
        .map_err(|e| DataCompileError::Validation {
            file: "ai/prm_and_pricing.json".to_string(),
            pointer: "/ai/prm_and_pricing".to_string(),
            message: format!("invalid PrmAndPricingData: {e}"),
        })?;
        if prm_and_pricing.prm_payoff_matrix.len() < 5
            || prm_and_pricing.default_base_prices_milli.is_empty()
        {
            return Err(DataCompileError::Validation {
                file: "ai/prm_and_pricing.json".to_string(),
                pointer: "/ai/prm_and_pricing".to_string(),
                message: "invalid prm_and_pricing matrix or base prices".to_string(),
            });
        }

        let dense_id_tables = CatalogDenseIdTables {
            narrative_event_ids: narrative_events.keys().cloned().collect(),
            lut_1d_ids: lut_registry.luts_1d.keys().cloned().collect(),
            ground_unit_ids: ground_units.keys().cloned().collect(),
            physics_domain_ids: physics_domains.domain_order.clone(),
            physics_material_ids: physics_materials.families.keys().cloned().collect(),
            gen0_component_ids: gen0_components.components.keys().cloned().collect(),
        };

        // Deterministic canonical hashes (serde_json::Map defaults to BTreeMap -> canonical key order!).
        let canonical_json_bytes = serde_json::to_vec(&merged_json_root).map_err(|e| {
            DataCompileError::Validation {
                file: "<merged>".to_string(),
                pointer: "/".to_string(),
                message: e.to_string(),
            }
        })?;
        let data_hash = crate::hash::sha256_hex(&canonical_json_bytes);

        let mut script_hasher = Sha256::new();
        for (k, v) in &lua_sources {
            script_hasher.update(k.as_bytes());
            script_hasher.update(b"\0");
            script_hasher.update(v.as_bytes());
            script_hasher.update(b"\0");
        }
        let script_hash = bytes_to_hex(&script_hasher.finalize());

        let mut bundle_hasher = Sha256::new();
        bundle_hasher.update(data_hash.as_bytes());
        bundle_hasher.update(b":");
        bundle_hasher.update(script_hash.as_bytes());
        let bundle_hash = bytes_to_hex(&bundle_hasher.finalize());

        Ok(Self {
            bundle_hash,
            data_hash,
            script_hash,
            mod_stack,
            rules,
            ai_weights,
            narrative_events,
            lut_registry,
            ground_units,
            void_swarm,
            swarm_strains,
            wild_factions,
            physics_domains,
            physics_materials,
            gen0_components,
            vassal_governor,
            peacetime_and_pitch,
            world_systems,
            combat_formulas,
            maintenance_and_reliability,
            shipbuilding_formulas,
            prm_and_pricing,
            dense_id_tables,
            merged_json_root,
            lua_sources,
        })
    }

    /// Export lightweight JSON catalog/schema metadata for `/api/v2/catalog` and `sc-cli catalog`.
    pub fn catalog_summary_json(&self) -> Value {
        json!({
            "bundle_hash": self.bundle_hash,
            "data_hash": self.data_hash,
            "script_hash": self.script_hash,
            "mod_stack": self.mod_stack,
            "dense_id_tables": self.dense_id_tables,
            "lua_scripts": self.lua_sources.keys().collect::<Vec<_>>(),
            "rules": self.rules,
            "ai_weights": self.ai_weights,
            "narrative_events_count": self.narrative_events.len(),
            "luts_1d_count": self.lut_registry.luts_1d.len(),
            "ground_units_count": self.ground_units.len(),
            "swarm_strains_count": self.swarm_strains.len(),
            "physics_domains_count": self.physics_domains.domains.len(),
            "physics_materials_count": self.physics_materials.families.len(),
            "gen0_components_count": self.gen0_components.components.len(),
        })
    }
}

fn bytes_to_hex(bytes: &[u8; 32]) -> String {
    let mut s = String::with_capacity(64);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut s, "{b:02x}");
    }
    s
}

fn collect_sorted_files(root: &Path, ext: &str) -> Result<Vec<(String, PathBuf)>, DataCompileError> {
    let mut out = Vec::new();
    walk_dir(root, root, ext, &mut out)?;
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

fn walk_dir(
    root: &Path,
    dir: &Path,
    ext: &str,
    out: &mut Vec<(String, PathBuf)>,
) -> Result<(), DataCompileError> {
    let entries = fs::read_dir(dir).map_err(|e| DataCompileError::Io {
        path: dir.display().to_string(),
        message: e.to_string(),
    })?;
    for entry in entries {
        let entry = entry.map_err(|e| DataCompileError::Io {
            path: dir.display().to_string(),
            message: e.to_string(),
        })?;
        let path = entry.path();
        if path.is_dir() {
            walk_dir(root, &path, ext, out)?;
        } else if path.extension().and_then(|s| s.to_str()) == Some(ext) {
            let rel = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            out.push((rel, path));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn official_base_compiles_deterministically_with_nonempty_hashes() {
        let a = CompiledV2Data::official_base();
        let b = CompiledV2Data::official_base();
        assert_eq!(a.bundle_hash, b.bundle_hash);
        assert_eq!(a.bundle_hash.len(), 64);
        assert_eq!(a.rules.procurement_horizon_days, 360);
        assert_eq!(a.ai_weights.corp_rfq_markup_bp, 12_200);
        assert_eq!(a.narrative_events.len(), 5);
        assert_eq!(a.lut_registry.luts_1d.len(), 13);
        assert_eq!(a.combat_formulas.starbase_and_siege.swarm_capital_fall_months, 18);
        assert_eq!(a.maintenance_and_reliability.convex_rationing.step_bp, 500);
        assert_eq!(a.shipbuilding_formulas.targeted_revisions.len(), 4);
        assert_eq!(a.prm_and_pricing.prm_payoff_matrix.len(), 5);
        assert_eq!(a.physics_domains.domains.len(), 6);
        assert_eq!(a.physics_domains.domain_order.len(), 6);
        assert_eq!(a.physics_materials.families.len(), 4);
        assert_eq!(a.gen0_components.components.len(), 28);
        for (id, comp) in &a.gen0_components.components {
            assert_eq!(id, &comp.id);
            assert!(
                (1_800..=3_000).contains(&comp.intensity_bp),
                "Gen-0 {} intensity {} outside [1800, 3000]",
                id,
                comp.intensity_bp
            );
            assert!(
                (4_800..=5_200).contains(&comp.tuning_bp),
                "Gen-0 {} tuning {} outside [4800, 5200]",
                id,
                comp.tuning_bp
            );
            assert!(a.physics_domains.domains.contains_key(&comp.domain_id));
            assert!(a.physics_materials.families.contains_key(&comp.material_family));
        }
        // Roundtrip archive blob preserves exact bundle_hash.
        let blob = a.to_archive_blob();
        let restored = CompiledV2Data::from_archive_blob(&blob).unwrap();
        assert_eq!(restored.bundle_hash, a.bundle_hash);
    }

    #[test]
    fn unit_bitset_handles_128_units_stack_copy() {
        let mut bs = UnitBitSet::EMPTY;
        bs.insert(0);
        bs.insert(63);
        bs.insert(64);
        bs.insert(127);
        assert_eq!(bs.count(), 4);
        assert!(bs.contains(0));
        assert!(bs.contains(63));
        assert!(bs.contains(64));
        assert!(bs.contains(127));
        assert!(!bs.contains(1));
        assert_eq!(std::mem::size_of::<UnitBitSet>(), 16);
    }
}
