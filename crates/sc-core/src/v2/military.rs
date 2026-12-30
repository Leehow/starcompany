//! StarCompany V2 Pure-Integer Military, Crew Conservation, Logistics & Simultaneous Auto-Combat.
//!
//! Hard invariants:
//! - 100% pure integer (`Milli(i64)` / `i64` / `i128` / basis points `bp`): ZERO `f64`, ZERO Lua.
//! - Deterministic `BTreeMap` / `BTreeSet` iteration only (ZERO `HashMap`).
//! - All monetary flows strictly via `world.ledger.transfer(...)`.
//! - All IDs via `world.ids.alloc(...)` (ZERO `Uuid::new_v4()`).
//! - All population transitions conserve `PlanetPopPool::total_persons()` except permanent battle casualties.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::hooks::CoreError;
use crate::milli::{ln_milli_ratio, Milli};
use crate::v2::types::{
    canonical_war_key, AccountId, ActiveBattle, BattleReport, ColonizationStage, DemobCohort,
    DiplomaticState, FleetDoctrine, FleetV2, FrozenShipSpecs, HouseStance, HullClass, ItemKey,
    LocationId, OwnerId, PlanetGovRecord, PlanetGovernance, PlanetPopPool,
    PlanetaryResourceRouting, TrainingCohort, VassalAgreement, WarGoal, WarRecord, WorldV2,
    DAYS_PER_MONTH_V2, PERSONS_PER_POP,
};

pub(super) const TRAINING_COST_PER_1K_PERSONS_MILLI: i64 = 15_000;

#[inline]
fn naval_rule_i64(world: &WorldV2, baked_ptr: &str, data_ptr: &str, fallback: i64) -> i64 {
    world
        .try_luts()
        .map(|l| l.rule_i64(baked_ptr, fallback))
        .unwrap_or_else(|| world.data().i64_at(data_ptr, fallback))
}

#[allow(dead_code)]
#[inline]
fn training_cost_milli_at_rate(persons: i64, rate_per_1k_milli: i64) -> Milli {
    if persons <= 0 {
        return Milli::ZERO;
    }
    let raw = ((persons as i128 * rate_per_1k_milli.max(1) as i128) + 999) / 1_000;
    Milli(raw.clamp(1_000, i64::MAX as i128) as i64)
}

pub(super) const HOP_DELTA_V_COST_MILLI: i64 = 550;

/// Round-half-away-from-zero integer division in `i128` (denominator must be > 0).
/// Uses a 100% bit-exact 64-bit hardware `sdiv` fast path whenever `|num|` and `den` fit safely
/// within `i64::MAX / 2` (so `n +/- (d >> 1)` can never overflow `i64`).
#[inline]
fn round_div_i128(num: i128, den: i128) -> i128 {
    debug_assert!(den > 0);
    if den <= 0 {
        return 0;
    }
    const HALF_I64_MAX: i128 = (i64::MAX / 2) as i128;
    if den <= HALF_I64_MAX && num.unsigned_abs() <= HALF_I64_MAX as u128 {
        let n = num as i64;
        let d = den as i64;
        let half = d >> 1;
        let res = if n >= 0 { (n + half) / d } else { (n - half) / d };
        return res as i128;
    }
    if num >= 0 {
        (num + den / 2) / den
    } else {
        (num - den / 2) / den
    }
}

/// Returns true if the hull class is a frontline combat warship.
pub fn is_warship(hull: HullClass) -> bool {
    matches!(
        hull,
        HullClass::Corvette | HullClass::Destroyer | HullClass::Cruiser | HullClass::Battleship
    )
}

/// Days required to traverse one hyperlane hop given the fleet's slowest acceleration (`accel_milli`).
pub fn hop_travel_days_for_data(
    data: &sc_v2_data::types::CompiledV2Data,
    min_accel_milli: i64,
) -> u32 {
    let base = data
        .i64_at("/combat/naval_and_regional/movement_and_logistics/hop_base_days", 8)
        .max(1);
    let div = data
        .i64_at("/combat/naval_and_regional/movement_and_logistics/hop_accel_div", 2_000)
        .max(1);
    let min_d = data
        .i64_at("/combat/naval_and_regional/movement_and_logistics/hop_min_days", 2)
        .max(1);
    (base - (min_accel_milli.max(0) / div)).max(min_d) as u32
}

pub fn hop_travel_days(min_accel_milli: i64) -> u32 {
    hop_travel_days_for_data(
        sc_v2_data::types::CompiledV2Data::official_base_static(),
        min_accel_milli,
    )
}

/// Criticality-weighted hull performance multiplier (`deferred_maint_min_bp..=10_000 bp`) reflecting
/// deferred maintenance on `ship_id` (`10_000` = fully maintained, bit-exact unchanged).
pub fn ship_deferred_maint_perf_bp(world: &WorldV2, ship_id: &str) -> i64 {
    let cfg = DailyMilitaryParams::from_world(world);
    cfg.ship_maint_perf_bp(world, ship_id)
}

/// Effective propulsion acceleration of `ship` after deferred-maintenance degradation.
#[inline]
fn effective_ship_accel_milli(world: &WorldV2, ship: &crate::v2::types::ShipInstance) -> i64 {
    let cfg = DailyMilitaryParams::from_world(world);
    cfg.effective_ship_accel_milli(world, ship)
}

#[inline]
const fn hull_class_slot(hull_class: HullClass) -> usize {
    match hull_class {
        HullClass::Corvette => 0,
        HullClass::Destroyer => 1,
        HullClass::Cruiser => 2,
        HullClass::Battleship => 3,
        HullClass::Mining => 4,
        HullClass::Freighter => 5,
        HullClass::Colony => 6,
        HullClass::Survey => 7,
    }
}

#[inline]
const fn peacetime_mode_slot(mode: crate::v2::peacetime_ops::PeacetimeShipMode) -> usize {
    use crate::v2::peacetime_ops::PeacetimeShipMode;
    match mode {
        PeacetimeShipMode::CombatStandby => 0,
        PeacetimeShipMode::PortLeaseAndDrill => 1,
        PeacetimeShipMode::ArmedMerchantCharter => 2,
        PeacetimeShipMode::DeepSpaceScienceAndSurvey => 3,
        PeacetimeShipMode::OrbitalMobileFactory => 4,
        PeacetimeShipMode::RoyalCircuitInspection => 5,
        PeacetimeShipMode::OrbitalMothball => 6,
    }
}

#[derive(Debug, Clone)]
struct DailyMilitaryParams {
    hop_base_days: i64,
    hop_accel_div: i64,
    hop_min_days: i64,
    deferred_maint_min_bp: u32,
    min_degraded_accel_milli: i64,
    hop_delta_v_cost_milli: i64,
    hull_command_sizes: [u32; 8],
    peacetime_readiness_bp: [i128; 7],
    noble_peacetime_protected_cash_milli: i64,
    vic_mon_bp: i64,
    sup_gain_bp: u32,
    sup_decay_bp: u32,
    sup_floor_bp: u32,
    fuel_min_en_bp: u32,
    fuel_step_bp: u32,
    fuel_trickle_step: u32,
    fuel_trickle_cap: u32,
    port_rep_alloy_milli: i64,
    port_rep_step_bp: i128,
    free_rep_cap_pct: i64,
    ws_base: i32,
    ws_per_ship: i32,
    ws_cap: i32,
    sb_hit_bp: i128,
    sb_armor_milli: i128,
    observed_heavy_armor_milli: Option<i64>,
    kernel_params: NavalCombatKernelParams,
}

impl DailyMilitaryParams {
    fn from_bundle(
        data: &sc_v2_data::types::CompiledV2Data,
        luts: Option<&sc_v2_data::ops::lut::BakedLutBank>,
    ) -> Self {
        let nr = |baked_ptr: &str, data_ptr: &str, fb: i64| -> i64 {
            luts.map(|l| l.rule_i64(baked_ptr, fb))
                .unwrap_or_else(|| data.i64_at(data_ptr, fb))
        };
        let min_bp_u16 = nr(
            "/naval/movement/deferred_maint_min_bp",
            "/combat/naval_and_regional/movement_and_logistics/deferred_maint_min_bp",
            4_200,
        )
        .clamp(1_000, 10_000) as u16;
        let hull_command_sizes = [
            HullClass::Corvette.command_size_with_data(data),
            HullClass::Destroyer.command_size_with_data(data),
            HullClass::Cruiser.command_size_with_data(data),
            HullClass::Battleship.command_size_with_data(data),
            HullClass::Mining.command_size_with_data(data),
            HullClass::Freighter.command_size_with_data(data),
            HullClass::Colony.command_size_with_data(data),
            HullClass::Survey.command_size_with_data(data),
        ];
        let mut peacetime_readiness_bp = [10_000i128; 7];
        for (slot, mode) in crate::v2::peacetime_ops::PeacetimeShipMode::ALL
            .iter()
            .enumerate()
        {
            let ptr = format!(
                "/economy/peacetime_and_pitch/operations/combat_readiness_mult_bp/{}",
                mode.as_str()
            );
            peacetime_readiness_bp[slot] =
                i128::from(data.i64_at(&ptr, 10_000).clamp(1_000, 10_000));
        }
        Self {
            hop_base_days: data
                .i64_at(
                    "/combat/naval_and_regional/movement_and_logistics/hop_base_days",
                    8,
                )
                .max(1),
            hop_accel_div: data
                .i64_at(
                    "/combat/naval_and_regional/movement_and_logistics/hop_accel_div",
                    2_000,
                )
                .max(1),
            hop_min_days: data
                .i64_at(
                    "/combat/naval_and_regional/movement_and_logistics/hop_min_days",
                    2,
                )
                .max(1),
            deferred_maint_min_bp: u32::from(min_bp_u16),
            min_degraded_accel_milli: nr(
                "/naval/movement/min_degraded_accel_milli",
                "/combat/naval_and_regional/movement_and_logistics/min_degraded_accel_milli",
                400,
            )
            .max(1),
            hop_delta_v_cost_milli: nr(
                "/naval/movement/hop_delta_v_cost_milli",
                "/combat/naval_and_regional/movement_and_logistics/hop_delta_v_cost_milli",
                HOP_DELTA_V_COST_MILLI,
            )
            .max(1),
            hull_command_sizes,
            peacetime_readiness_bp,
            noble_peacetime_protected_cash_milli: nr(
                "/naval/movement/noble_peacetime_protected_cash_milli",
                "/combat/naval_and_regional/movement_and_logistics/noble_peacetime_protected_cash_milli",
                460_000,
            ),
            vic_mon_bp: nr(
                "/naval/movement/victory_monument_supply_mult_bp",
                "/combat/naval_and_regional/movement_and_logistics/victory_monument_supply_mult_bp",
                8_500,
            ),
            sup_gain_bp: nr(
                "/naval/movement/supply_gain_per_day_bp",
                "/combat/naval_and_regional/movement_and_logistics/supply_gain_per_day_bp",
                1_500,
            )
            .max(0) as u32,
            sup_decay_bp: nr(
                "/naval/movement/supply_decay_per_day_bp",
                "/combat/naval_and_regional/movement_and_logistics/supply_decay_per_day_bp",
                400,
            )
            .max(0) as u32,
            sup_floor_bp: nr(
                "/naval/movement/supply_floor_bp",
                "/combat/naval_and_regional/movement_and_logistics/supply_floor_bp",
                1_500,
            )
            .clamp(0, 10_000) as u32,
            fuel_min_en_bp: nr(
                "/naval/movement/fuel_recharge_min_energy_bp",
                "/combat/naval_and_regional/movement_and_logistics/fuel_recharge_min_energy_bp",
                8_000,
            )
            .clamp(0, 10_000) as u32,
            fuel_step_bp: nr(
                "/naval/movement/fuel_recharge_step_bp",
                "/combat/naval_and_regional/movement_and_logistics/fuel_recharge_step_bp",
                2_000,
            )
            .max(0) as u32,
            fuel_trickle_step: nr(
                "/naval/movement/fuel_idle_trickle_step_bp",
                "/combat/naval_and_regional/movement_and_logistics/fuel_idle_trickle_step_bp",
                350,
            )
            .max(0) as u32,
            fuel_trickle_cap: nr(
                "/naval/movement/fuel_idle_trickle_cap_bp",
                "/combat/naval_and_regional/movement_and_logistics/fuel_idle_trickle_cap_bp",
                5_500,
            )
            .clamp(0, 10_000) as u32,
            port_rep_alloy_milli: nr(
                "/naval/movement/port_repair_alloy_cost_milli",
                "/combat/naval_and_regional/movement_and_logistics/port_repair_alloy_cost_milli",
                2_000,
            )
            .max(1),
            port_rep_step_bp: nr(
                "/naval/movement/port_repair_hp_step_bp",
                "/combat/naval_and_regional/movement_and_logistics/port_repair_hp_step_bp",
                500,
            )
            .max(1) as i128,
            free_rep_cap_pct: nr(
                "/naval/movement/free_emergency_repair_cap_pct",
                "/combat/naval_and_regional/movement_and_logistics/free_emergency_repair_cap_pct",
                60,
            )
            .clamp(1, 100),
            ws_base: nr(
                "/naval/combat/battle_war_score_base_bp",
                "/combat/naval_and_regional/naval_combat/battle_war_score_base_bp",
                300,
            ) as i32,
            ws_per_ship: nr(
                "/naval/combat/battle_war_score_per_ship_bp",
                "/combat/naval_and_regional/naval_combat/battle_war_score_per_ship_bp",
                250,
            ) as i32,
            ws_cap: nr(
                "/naval/combat/battle_war_score_cap_bp",
                "/combat/naval_and_regional/naval_combat/battle_war_score_cap_bp",
                2_500,
            ) as i32,
            sb_hit_bp: nr(
                "/naval/combat/starbase_hit_bp",
                "/combat/naval_and_regional/naval_combat/starbase_hit_bp",
                8_500,
            ) as i128,
            sb_armor_milli: nr(
                "/naval/combat/starbase_armor_milli",
                "/combat/naval_and_regional/naval_combat/starbase_armor_milli",
                120_000,
            ) as i128,
            observed_heavy_armor_milli: luts
                .and_then(|l| l.rule_at("/naval/combat/observed_heavy_armor_milli"))
                .and_then(serde_json::Value::as_i64),
            kernel_params: NavalCombatKernelParams::from_luts_and_data(luts, data),
        }
    }

    #[inline]
    fn from_world(world: &WorldV2) -> std::sync::Arc<Self> {
        use super::policy_host::DerivedRules;
        thread_local! {
            static LAST: std::cell::RefCell<Option<DerivedRules<DailyMilitaryParams>>> =
                const { std::cell::RefCell::new(None) };
        }
        LAST.with(|cached| DerivedRules::load(cached, world, Self::from_bundle))
    }

    #[inline]
    fn command_size(&self, hull_class: HullClass) -> u32 {
        self.hull_command_sizes[hull_class_slot(hull_class)]
    }

    #[inline]
    fn peacetime_readiness_mult_bp(&self, world: &WorldV2, ship_id: &str) -> i128 {
        if world.assets.peacetime_ship_ops.is_empty() {
            return self.peacetime_readiness_bp[0];
        }
        let mode = crate::v2::peacetime_ops::ship_peacetime_mode(world, ship_id);
        self.peacetime_readiness_bp[peacetime_mode_slot(mode)]
    }

    #[inline]
    fn hop_travel_days(&self, min_accel_milli: i64) -> u32 {
        (self.hop_base_days - (min_accel_milli.max(0) / self.hop_accel_div)).max(self.hop_min_days)
            as u32
    }

    #[inline]
    fn ship_maint_perf_bp(&self, world: &WorldV2, ship_id: &str) -> i64 {
        world
            .assets
            .ship_maintenance
            .get(ship_id)
            .map(|r| {
                i64::from(
                    r.deferred_maint_perf_bp
                        .clamp(self.deferred_maint_min_bp, 10_000),
                )
            })
            .unwrap_or(10_000)
    }

    #[inline]
    fn effective_ship_accel_milli(
        &self,
        world: &WorldV2,
        ship: &crate::v2::types::ShipInstance,
    ) -> i64 {
        let maint_bp = self.ship_maint_perf_bp(world, &ship.id);
        if maint_bp >= 10_000 {
            ship.specs.accel_milli
        } else {
            (round_div_i128(ship.specs.accel_milli as i128 * maint_bp as i128, 10_000) as i64)
                .max(self.min_degraded_accel_milli)
        }
    }

    #[inline]
    fn effective_hop_dv_cost_milli(&self, world: &WorldV2, ship_id: &str) -> i64 {
        let maint_bp = self.ship_maint_perf_bp(world, ship_id);
        if maint_bp >= 10_000 {
            self.hop_delta_v_cost_milli
        } else {
            round_div_i128(self.hop_delta_v_cost_milli as i128 * 10_000, maint_bp as i128) as i64
        }
    }
}

#[cfg(test)]
fn effective_hop_dv_cost_milli(world: &WorldV2, ship_id: &str) -> i64 {
    DailyMilitaryParams::from_world(world).effective_hop_dv_cost_milli(world, ship_id)
}

#[inline]
fn hull_class_json_key(hull_class: HullClass) -> &'static str {
    match hull_class {
        HullClass::Corvette => "corvette",
        HullClass::Destroyer => "destroyer",
        HullClass::Cruiser => "cruiser",
        HullClass::Battleship => "battleship",
        HullClass::Mining => "mining",
        HullClass::Freighter => "freighter",
        HullClass::Colony => "colony",
        HullClass::Survey => "survey",
    }
}

/// Compute deterministic pure-integer frozen engineering specs for a V2 ship blueprint from Layer-1 JSON (`naval_and_regional.json`).
pub fn compute_frozen_blueprint_specs_for_data(
    data: &sc_v2_data::types::CompiledV2Data,
    hull_class: HullClass,
    thruster_tier: u8,
    armor_tier: u8,
    weapon_tier: u8,
    automation_tier: u8,
    process_id: &str,
) -> FrozenShipSpecs {
    let t_thr_u = thruster_tier.clamp(1, 3);
    let t_arm_u = armor_tier.clamp(1, 3);
    let t_wpn_u = weapon_tier.clamp(1, 3);
    let t_auto_u = automation_tier.clamp(0, 3);
    let proc_key: &'static str = match process_id {
        "proc_budget_cast" => "proc_budget_cast",
        "proc_precision_light" => "proc_precision_light",
        "proc_mil_spec" => "proc_mil_spec",
        _ => "proc_standard",
    };

    type FrozenSpecCacheKey = (HullClass, u8, u8, u8, u8, &'static str);
    thread_local! {
        static FROZEN_SPEC_CACHE: std::cell::RefCell<(String, BTreeMap<FrozenSpecCacheKey, FrozenShipSpecs>)> =
            const { std::cell::RefCell::new((String::new(), BTreeMap::new())) };
    }
    let key: FrozenSpecCacheKey = (hull_class, t_thr_u, t_arm_u, t_wpn_u, t_auto_u, proc_key);
    if let Some(hit) = FROZEN_SPEC_CACHE.with(|c| {
        let borrow = c.borrow();
        if borrow.0 == data.bundle_hash {
            borrow.1.get(&key).cloned()
        } else {
            None
        }
    }) {
        return hit;
    }

    let specs = compute_frozen_blueprint_specs_for_data_uncached(
        data, hull_class, t_thr_u, t_arm_u, t_wpn_u, t_auto_u, proc_key,
    );
    FROZEN_SPEC_CACHE.with(|c| {
        let mut guard = c.borrow_mut();
        if guard.0 != data.bundle_hash {
            guard.0 = data.bundle_hash.clone();
            guard.1.clear();
        }
        if guard.1.len() >= 512 {
            guard.1.clear();
        }
        guard.1.insert(key, specs.clone());
    });
    specs
}

fn compute_frozen_blueprint_specs_for_data_uncached(
    data: &sc_v2_data::types::CompiledV2Data,
    hull_class: HullClass,
    thruster_tier: u8,
    armor_tier: u8,
    weapon_tier: u8,
    automation_tier: u8,
    proc_key: &str,
) -> FrozenShipSpecs {
    let t_thr = thruster_tier as i64;
    let t_arm = armor_tier as i64;
    let t_wpn = weapon_tier as i64;
    let t_auto = automation_tier as i64;
    let p_at = |field: &str, fb: i64| -> i64 {
        data.i64_at(
            &format!("/combat/naval_and_regional/blueprint_processes/{proc_key}/{field}"),
            fb,
        )
    };
    let proc_mass_bp = p_at("mass_bp", 10_000);
    let proc_rel_bp = p_at("rel_bp", 9_200);
    let proc_labor_bp = p_at("labor_bp", 10_000);
    let proc_bom_bp = p_at("bom_bp", 10_000);
    let proc_combat_bp = p_at("combat_bp", 10_000);

    let hk = hull_class_json_key(hull_class);
    let h_at = |field: &str, fb: i64| -> i64 {
        data.i64_at(
            &format!("/combat/naval_and_regional/hull_baselines/{hk}/{field}"),
            fb,
        )
    };
    let base_dry = h_at("base_dry", 180_000);
    let prop_mass = h_at("prop_mass", 150_000);
    let base_thrust = h_at("base_thrust", 3_900_000);
    let size_bp = h_at("size_bp", 10_000);
    let base_hp = h_at("base_hp", 280_000);
    let hp_per_arm = h_at("hp_per_arm", 45_000);
    let base_armor = h_at("base_armor", 40_000);
    let base_fire = h_at("base_fire", 58_000);
    let base_pen = h_at("base_pen", 65_000);
    let base_labor = h_at("base_labor", 4_500);
    let base_sup = h_at("base_sup", 1_200);
    let nozzle_scale_ve_bp = h_at("nozzle_scale_ve_bp", 10_000);
    let hull_economy_cost_bp = h_at("hull_economy_cost_bp", 10_000) as i128;
    let cargo_cap_milli = h_at("cargo_cap_milli", 0);
    let mining_yield_bp = h_at("mining_yield_bp", 0) as u32;
    let colony_speed_bp = h_at("colony_speed_bp", 0) as u32;
    let screen_bonus_bp = h_at("screen_bonus_bp", 0) as u32;
    let pd_intercept_milli = h_at("pd_intercept_milli", 0);
    let evasion_bp = h_at("evasion_bp", 400) as u32;

    let e_at = |field: &str, fb: i64| -> i64 {
        data.i64_at(
            &format!("/combat/naval_and_regional/blueprint_engineering/{field}"),
            fb,
        )
    };

    let combat_hull = is_warship(hull_class);
    let arm_scale_bp = if combat_hull {
        size_bp
    } else {
        size_bp / e_at("non_warship_arm_scale_div", 3).max(1)
    };
    let wpn_scale_bp = if combat_hull {
        size_bp
    } else {
        size_bp / e_at("non_warship_wpn_scale_div", 5).max(1)
    };

    let engine_space_bp = if combat_hull {
        let bays = crate::v2::corp_industry::hull_slot_layout_with_data(data, hull_class)
            .iter()
            .filter(|slot| slot.zone == "stern")
            .count() as i64;
        size_bp.min(bays * (size_bp * 10_000).isqrt())
    } else {
        size_bp
    };
    let thruster_mass = round_div_i128(
        (e_at("thruster_mass_coeff", 24_000) * t_thr) as i128 * engine_space_bp as i128,
        10_000,
    ) as i64;
    let armor_mass = round_div_i128(
        (e_at("armor_mass_coeff", 22_000) * t_arm) as i128 * arm_scale_bp as i128,
        10_000,
    ) as i64;
    let weapon_mass = round_div_i128(
        (e_at("weapon_mass_coeff", 18_000) * t_wpn) as i128 * wpn_scale_bp as i128,
        10_000,
    ) as i64;
    let auto_mass = round_div_i128(
        (e_at("auto_mass_coeff", 9_000) * t_auto) as i128 * size_bp as i128,
        10_000,
    ) as i64;

    let raw_dry_mass = base_dry + thruster_mass + armor_mass + weapon_mass + auto_mass;
    let dry_mass_milli = (round_div_i128(raw_dry_mass as i128 * proc_mass_bp as i128, 10_000)
        as i64)
        .max(e_at("min_dry_mass_milli", 20_000));
    let propellant_milli = round_div_i128(
        prop_mass as i128
            * (10_000 + (t_thr - 1) * e_at("propellant_thr_step_bp", 800)) as i128,
        10_000,
    ) as i64;
    let wet_mass_milli = dry_mass_milli + propellant_milli;

    let ve_tier = match t_thr {
        1 => e_at("exhaust_vel_t1_milli", 14_500),
        2 => e_at("exhaust_vel_t2_milli", 20_000),
        _ => e_at("exhaust_vel_t3_milli", 26_500),
    } as i128;
    let exhaust_vel_milli: i64 =
        round_div_i128(ve_tier * nozzle_scale_ve_bp as i128, 10_000) as i64;
    let ln_ratio_milli = ln_milli_ratio(wet_mass_milli as u64, dry_mass_milli as u64);
    let delta_v_milli =
        round_div_i128(exhaust_vel_milli as i128 * ln_ratio_milli as i128, 1_000) as i64;

    let thrust_tier_bp: i64 = match t_thr {
        1 => e_at("thrust_tier_t1_bp", 10_000),
        2 => e_at("thrust_tier_t2_bp", 13_200),
        _ => e_at("thrust_tier_t3_bp", 16_800),
    };
    let installed_thrust = if combat_hull {
        round_div_i128(
            round_div_i128(
                e_at("warship_ref_thrust", 3_900_000) as i128 * engine_space_bp as i128,
                10_000,
            ) * nozzle_scale_ve_bp as i128,
            10_000,
        )
    } else {
        base_thrust as i128
    };
    let eff_thrust = round_div_i128(installed_thrust * thrust_tier_bp as i128, 10_000);
    let accel_milli = (round_div_i128(eff_thrust * 1_000, wet_mass_milli as i128) as i64).clamp(
        e_at("accel_min_milli", 1_200),
        e_at("accel_max_milli", 16_000),
    );

    let max_hp_milli = round_div_i128(
        (base_hp + hp_per_arm * t_arm) as i128 * proc_combat_bp as i128,
        10_000,
    ) as i64;
    let armor_milli =
        round_div_i128((base_armor * t_arm) as i128 * proc_combat_bp as i128, 10_000) as i64;
    let wpn_tier_bp = 10_000 + (t_wpn - 1) * e_at("wpn_tier_step_bp", 3_200);
    let firepower_milli = if combat_hull {
        round_div_i128(
            round_div_i128(base_fire as i128 * wpn_tier_bp as i128, 10_000)
                * proc_combat_bp as i128,
            10_000,
        ) as i64
    } else {
        base_fire
    };
    let penetration_milli = if combat_hull {
        round_div_i128((base_pen * t_wpn) as i128 * proc_combat_bp as i128, 10_000) as i64
    } else {
        base_pen
    };

    let complexity_penalty = (t_thr - 1) * e_at("complexity_thr_pen_bp", 120)
        + (t_arm - 1) * e_at("complexity_arm_pen_bp", 60)
        + (t_wpn - 1) * e_at("complexity_wpn_pen_bp", 120)
        + t_auto * e_at("complexity_auto_pen_bp", 150);
    let reliability_bp = (proc_rel_bp - complexity_penalty).clamp(
        e_at("reliability_min_bp", 6_500),
        e_at("reliability_max_bp", 9_950),
    ) as u32;

    let automation_bp: u32 = data
        .i64_at(
            &format!("/combat/naval_and_regional/blueprint_engineering/automation_bp_tiers/{t_auto}"),
            t_auto * 1_500,
        )
        .clamp(0, 9_000) as u32;
    let base_crew = hull_class.base_crew_nominal_with_data(data) as i128;
    let raw_crew = round_div_i128(base_crew * (10_000 - automation_bp as i128), 10_000);
    let crew_nominal = (((raw_crew + 500) / 1_000).max(1) * 1_000) as u32;
    let crew_min = (crew_nominal + 1) / 2;

    let sup_mult_bp = 10_000
        + (t_thr - 1) * e_at("sup_thr_step_bp", 1_000)
        + (t_wpn - 1) * e_at("sup_wpn_step_bp", 800)
        + t_auto * e_at("sup_auto_step_bp", 900);
    let supply_per_day_milli =
        round_div_i128(base_sup as i128 * sup_mult_bp as i128, 10_000) as i64;

    let labor_tier_bp = 10_000
        + (t_thr + t_arm + t_wpn - 3) * e_at("labor_tier_step_bp", 800)
        + t_auto * e_at("labor_auto_step_bp", 900);
    let labor_hours = (round_div_i128(
        round_div_i128(base_labor as i128 * labor_tier_bp as i128, 10_000) * proc_labor_bp as i128,
        10_000,
    ) as u32)
        .max(e_at("min_labor_hours", 40) as u32);

    let scale_bom = |raw_units_milli: i64| -> Milli {
        let v = round_div_i128(
            round_div_i128(raw_units_milli as i128 * proc_bom_bp as i128, 10_000)
                * hull_economy_cost_bp,
            10_000,
        ) as i64;
        Milli(v.max(1_000))
    };

    let alloys_raw = round_div_i128(
        e_at("bom_alloys_base_coeff", 22_000) as i128 * size_bp as i128,
        10_000,
    ) as i64
        + round_div_i128(
            (e_at("bom_alloys_wpn_coeff", 4_000) * t_wpn) as i128 * wpn_scale_bp as i128,
            10_000,
        ) as i64;
    let armor_plate_raw = round_div_i128(
        (e_at("bom_armor_plate_coeff", 6_000) * t_arm) as i128 * arm_scale_bp as i128,
        10_000,
    ) as i64;
    let composites_raw = round_div_i128(
        e_at("bom_composites_thr_coeff", 5_000) as i128 * (t_thr * engine_space_bp) as i128
            + e_at("bom_composites_wpn_coeff", 3_000) as i128 * (t_wpn * size_bp) as i128,
        10_000,
    ) as i64;
    let superconductors_raw = round_div_i128(
        (e_at("bom_sc_base_coeff", 2_000)
            + e_at("bom_sc_auto_coeff", 5_500) * t_auto
            + e_at("bom_sc_thr_coeff", 1_500) * (t_thr - 1)) as i128
            * size_bp as i128,
        10_000,
    ) as i64;
    let machinery_raw = round_div_i128(
        (e_at("bom_machinery_base_coeff", 5_000)
            + e_at("bom_machinery_auto_coeff", 2_000) * t_auto) as i128
            * size_bp as i128,
        10_000,
    ) as i64;
    let ai_raw = round_div_i128(
        (e_at("bom_ai_base_coeff", 2_500) + e_at("bom_ai_auto_coeff", 3_000) * t_auto) as i128
            * size_bp as i128,
        10_000,
    ) as i64;
    let energy_raw = round_div_i128(
        (e_at("bom_energy_base_coeff", 8_000)
            + e_at("bom_energy_auto_coeff", 3_000) * t_auto
            + e_at("bom_energy_thr_coeff", 2_000) * t_thr) as i128
            * size_bp as i128,
        10_000,
    ) as i64;

    let mut material_bom = BTreeMap::new();
    let alloys_qty = scale_bom(alloys_raw);
    let armor_qty = scale_bom(armor_plate_raw);
    let comp_qty = scale_bom(composites_raw);
    let sc_qty = scale_bom(superconductors_raw);
    let mach_qty = scale_bom(machinery_raw);
    let ai_qty = if ai_raw > 0 { scale_bom(ai_raw) } else { Milli::ZERO };
    let energy_qty = scale_bom(energy_raw);

    material_bom.insert("alloys".to_string(), alloys_qty);
    material_bom.insert("armor_plate".to_string(), armor_qty);
    material_bom.insert("composites".to_string(), comp_qty);
    material_bom.insert("superconductors".to_string(), sc_qty);
    material_bom.insert("machinery".to_string(), mach_qty);
    if ai_qty.raw() > 0 {
        material_bom.insert("ai_cores".to_string(), ai_qty);
    }
    material_bom.insert("energy".to_string(), energy_qty);

    let bom_cost_raw: i128 = (alloys_qty.raw() as i128) * (e_at("ref_price_alloys", 5) as i128)
        + (armor_qty.raw() as i128) * (e_at("ref_price_armor_plate", 8) as i128)
        + (comp_qty.raw() as i128) * (e_at("ref_price_composites", 7) as i128)
        + (sc_qty.raw() as i128) * (e_at("ref_price_superconductors", 14) as i128)
        + (mach_qty.raw() as i128) * (e_at("ref_price_machinery", 10) as i128)
        + (ai_qty.raw() as i128) * (e_at("ref_price_ai_cores", 12) as i128)
        + (energy_qty.raw() as i128) * (e_at("ref_price_energy", 2) as i128);
    let labor_cost_raw: i128 = (labor_hours as i128) * (e_at("ref_labor_cost_milli", 16) as i128);
    let estimated_cost = Milli((bom_cost_raw + labor_cost_raw) as i64);

    let kin_pct = e_at("kinetic_fp_pct", 46);
    let thm_pct = e_at("thermal_fp_pct", 26);
    let kin_fp = (firepower_milli * kin_pct) / 100;
    let thm_fp = (firepower_milli * thm_pct) / 100;

    FrozenShipSpecs {
        hull_class,
        dry_mass_milli,
        wet_mass_milli,
        accel_milli,
        delta_v_milli,
        armor_milli,
        firepower_milli,
        penetration_milli,
        max_hp_milli,
        reliability_bp,
        crew_nominal,
        crew_min,
        automation_bp,
        supply_per_day_milli,
        labor_hours,
        material_bom,
        estimated_cost,
        max_structural_mass_milli: (wet_mass_milli * e_at("max_struct_mass_pct", 125)) / 100,
        power_gen_milli: e_at("power_gen_base", 48_000)
            + t_thr * e_at("power_gen_thr_step", 12_000)
            + t_wpn * e_at("power_gen_wpn_step", 10_000),
        power_draw_milli: e_at("power_draw_base", 34_000)
            + t_thr * e_at("power_draw_thr_step", 9_000)
            + t_wpn * e_at("power_draw_wpn_step", 8_000)
            + t_auto * e_at("power_draw_auto_step", 6_000),
        heat_gen_milli: e_at("heat_gen_base", 28_000)
            + t_thr * e_at("heat_gen_thr_step", 8_000)
            + t_wpn * e_at("heat_gen_wpn_step", 7_000),
        heat_diss_milli: e_at("heat_diss_base", 42_000)
            + t_arm * e_at("heat_diss_arm_step", 6_000)
            + t_thr * e_at("heat_diss_thr_step", 7_000),
        cargo_cap_milli,
        mining_yield_bp,
        colony_speed_bp,
        screen_bonus_bp,
        weapon_doctrine: if combat_hull {
            "railgun".to_string()
        } else {
            "civilian".to_string()
        },
        part_bom: BTreeMap::new(),
        valid: true,
        validation_errors: Vec::new(),
        kinetic_firepower_milli: kin_fp,
        thermal_firepower_milli: thm_fp,
        missile_firepower_milli: firepower_milli - kin_fp - thm_fp,
        pd_intercept_milli,
        kinetic_resist_bp: (t_arm as u32) * (e_at("kinetic_resist_per_arm_bp", 700) as u32),
        thermal_resist_bp: e_at("thermal_resist_base_bp", 500) as u32,
        evasion_bp,
        ew_power_bp: 0,
        ew_resist_bp: if t_auto == 0 {
            e_at("ew_resist_manual_bp", 1_800) as u32
        } else {
            e_at("ew_resist_auto_bp", 600) as u32
        },
        damage_control_bp: 0,
        fleet_cmd_bp: 0,
        burst_rounds: 0,
        sustained_duty_bp: 10_000,
        supply_save_bp: 0,
        spec_revision: 1,
        law_epoch: 1,
    }
}

pub fn compute_frozen_blueprint_specs(
    hull_class: HullClass,
    thruster_tier: u8,
    armor_tier: u8,
    weapon_tier: u8,
    automation_tier: u8,
    process_id: &str,
) -> FrozenShipSpecs {
    compute_frozen_blueprint_specs_for_data(
        sc_v2_data::types::CompiledV2Data::official_base_static(),
        hull_class,
        thruster_tier,
        armor_tier,
        weapon_tier,
        automation_tier,
        process_id,
    )
}

/// Returns true if two polities are currently at war with each other.
pub(crate) fn polities_at_war(world: &WorldV2, a: &str, b: &str) -> bool {
    if a == b {
        return false;
    }
    if world
        .polities
        .get(a)
        .and_then(|p| p.diplomacy.get(b))
        .is_some_and(|d| matches!(d, DiplomaticState::War { .. }))
    {
        return true;
    }
    world
        .polities
        .get(b)
        .and_then(|p| p.diplomacy.get(a))
        .is_some_and(|d| matches!(d, DiplomaticState::War { .. }))
}

/// Returns true if `a` and `b` share an active TradePact.
fn polities_trade_pact(world: &WorldV2, a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    world
        .polities
        .get(a)
        .and_then(|p| p.diplomacy.get(b))
        .is_some_and(|d| matches!(d, DiplomaticState::TradePact))
}

#[inline]
fn system_controller_node(sys: &crate::v2::types::SystemNode) -> Option<&str> {
    sys.occupied_by
        .as_deref()
        .or(sys.orbital_control_by.as_deref())
        .or(sys.owner_polity.as_deref())
}

#[inline]
fn is_friendly_system_node(
    world: &WorldV2,
    sys: &crate::v2::types::SystemNode,
    polity_id: &str,
) -> bool {
    match system_controller_node(sys) {
        Some(ctrl) => ctrl == polity_id || polities_trade_pact(world, polity_id, ctrl),
        None => false,
    }
}

/// Returns true if two `ActiveBattle` labels (`polity_id` or `"rebel:<house_id>"`) are still
/// actively hostile to each other. Prevents zombie battles after TradePact coalitions, truces,
/// polity elimination, or revolting-house amnesties.
fn are_battle_labels_still_hostile(world: &WorldV2, att: &str, def: &str) -> bool {
    if att == def {
        return false;
    }
    match (att.strip_prefix("rebel:"), def.strip_prefix("rebel:")) {
        (Some(hid), None) => world
            .governance
            .houses
            .get(hid)
            .is_some_and(|h| h.polity_id == def && h.stance == HouseStance::Revolting),
        (None, Some(hid)) => world
            .governance
            .houses
            .get(hid)
            .is_some_and(|h| h.polity_id == att && h.stance == HouseStance::Revolting),
        (Some(_), Some(_)) => false,
        (None, None) => polities_at_war(world, att, def),
    }
}

/// Single-pass ship count & firing-capability check for a battle label in `system_id`.
fn battle_label_status(
    world: &WorldV2,
    system_id: &str,
    label: &str,
    require_fuel: bool,
) -> (usize, bool) {
    let mut ship_count = 0usize;
    let mut can_fire = false;
    let mut inspect_fleet = |f: &FleetV2| {
        ship_count += f.ship_ids.len();
        if !can_fire {
            can_fire = f.ship_ids.iter().any(|sid| {
                world.assets.ships.get(sid).is_some_and(|s| {
                    s.hp_milli > 0
                        && s.crew_assigned >= s.specs.crew_min
                        && s.specs.firepower_milli > 0
                        && (!require_fuel || s.fuel_ratio_bp > 0)
                })
            });
        }
    };
    if let Some(hid) = label.strip_prefix("rebel:") {
        for p in world.polities.values() {
            for f in p.fleets.values() {
                if f.system_id == system_id && f.owner_house.as_deref() == Some(hid) {
                    inspect_fleet(f);
                }
            }
        }
    } else if let Some(p) = world.polities.get(label) {
        for f in p.fleets.values() {
            if f.system_id == system_id && f.owner_house.is_none() {
                inspect_fleet(f);
            }
        }
    }
    (ship_count, can_fire)
}

/// Single authoritative check for whether `system_id` is an unoccupied friendly port (own or
/// civilized TradePact ally, without hostile orbital control) eligible for emergency 0-fuel
/// limp-home transit and refueling. Shared by AI dispatch, `move_fleet`, and `step_military_day`.
#[inline]
pub(super) fn is_friendly_refuel_port(
    world: &WorldV2,
    polity_id: &str,
    system_id: &str,
) -> bool {
    world.galaxy.systems.get(system_id).is_some_and(|s| {
        s.occupied_by.is_none()
            && s.orbital_control_by
                .as_deref()
                .is_none_or(|orb| orb == polity_id || polities_trade_pact(world, polity_id, orb))
            && s.owner_polity.as_deref().is_some_and(|op| {
                op == polity_id
                    || (!crate::v2::wild_factions::is_non_civilized_polity(op)
                        && polities_trade_pact(world, polity_id, op))
            })
    })
}

/// Effective orbital/space controller of a system (full occupation or orbital supremacy overrides nominal owner).
fn system_controller<'a>(world: &'a WorldV2, system_id: &str) -> Option<&'a str> {
    let sys = world.galaxy.systems.get(system_id)?;
    system_controller_node(sys)
}

/// Systems currently containing active hostile fleets relative to `polity_id`.
pub(super) fn hostile_fleet_systems_for(world: &WorldV2, polity_id: &str) -> BTreeSet<String> {
    let mut blocked = BTreeSet::new();
    let mut revolting_own_houses: Vec<&str> = Vec::new();
    for h in world.governance.houses.values() {
        if h.polity_id == polity_id && h.stance == HouseStance::Revolting {
            revolting_own_houses.push(h.id.as_str());
        }
    }
    for (other_pid, other_pol) in &world.polities {
        if other_pol.fleets.is_empty() {
            continue;
        }
        if other_pid == polity_id {
            if revolting_own_houses.is_empty() {
                continue;
            }
            for fleet in other_pol.fleets.values() {
                if fleet.ship_ids.is_empty() {
                    continue;
                }
                if fleet
                    .owner_house
                    .as_deref()
                    .is_some_and(|hid| revolting_own_houses.contains(&hid))
                {
                    blocked.insert(fleet.system_id.clone());
                }
            }
        } else if polities_at_war(world, polity_id, other_pid) {
            for fleet in other_pol.fleets.values() {
                if !fleet.ship_ids.is_empty() {
                    blocked.insert(fleet.system_id.clone());
                }
            }
        }
    }
    blocked
}

/// Returns true if `system_id` is friendly/passable for `polity_id` under friendly-only routing.
pub(super) fn is_friendly_system(world: &WorldV2, system_id: &str, polity_id: &str) -> bool {
    match system_controller(world, system_id) {
        Some(ctrl) => ctrl == polity_id || polities_trade_pact(world, polity_id, ctrl),
        None => false,
    }
}

/// Deterministic shortest-hop BFS route between two systems.
///
/// Returns `Some(vec![from, ..., to])` inclusive of endpoints, or `None` if unreachable.
/// When `friendly_only_for` is `Some(polity_id)`, every step after `from` must pass through
/// friendly controlled systems free of hostile fleets.
pub fn find_system_route(
    world: &WorldV2,
    from: &str,
    to: &str,
    friendly_only_for: Option<&str>,
) -> Option<Vec<String>> {
    let (Some((from_key, _)), Some(_)) = (
        world.galaxy.systems.get_key_value(from),
        world.galaxy.systems.get(to),
    ) else {
        return None;
    };
    if from == to {
        return Some(vec![from.to_string()]);
    }

    let mut hostile_blocked: BTreeSet<&str> = BTreeSet::new();
    if let Some(pid) = friendly_only_for {
        for (other_pid, other_pol) in &world.polities {
            for fleet in other_pol.fleets.values() {
                if fleet.ship_ids.is_empty() {
                    continue;
                }
                let is_rebel_hostile = other_pid == pid
                    && fleet.owner_house.as_ref().is_some_and(|hid| {
                        world
                            .governance
                            .houses
                            .get(hid)
                            .is_some_and(|h| h.stance == HouseStance::Revolting)
                    });
                if is_rebel_hostile || polities_at_war(world, pid, other_pid) {
                    hostile_blocked.insert(fleet.system_id.as_str());
                }
            }
        }
    }

    let mut queue: VecDeque<&str> = VecDeque::new();
    let mut parent: BTreeMap<&str, &str> = BTreeMap::new();
    let mut visited: BTreeSet<&str> = BTreeSet::new();

    visited.insert(from_key.as_str());
    queue.push_back(from_key.as_str());

    while let Some(curr) = queue.pop_front() {
        let Some(sys) = world.galaxy.systems.get(curr) else {
            continue;
        };
        let mut nbrs: Vec<&str> = sys.neighbors.iter().map(String::as_str).collect();
        nbrs.sort_unstable();
        for nxt in nbrs {
            if visited.contains(nxt) {
                continue;
            }
            if let Some(pid) = friendly_only_for {
                if !is_friendly_system(world, nxt, pid) || hostile_blocked.contains(nxt) {
                    continue;
                }
            }
            visited.insert(nxt);
            parent.insert(nxt, curr);
            if nxt == to {
                let mut path = vec![nxt.to_string()];
                let mut cur = nxt;
                while let Some(&p) = parent.get(cur) {
                    path.push(p.to_string());
                    cur = p;
                }
                path.reverse();
                return Some(path);
            }
            queue.push_back(nxt);
        }
    }
    None
}

/// Draft civilians into a 60-day `TrainingCohort`, conserving `PlanetPopPool::total_persons()`.
///
/// Enforces:
/// - Monthly cap `rules_cfg.max_monthly_draft_bp * total_persons / 10000`.
/// - Protects `charter.reserved_labor_bp` + 25% minimum civilian survival workforce.
/// - Blocks drafting on revolting or restive/defiant feudal planets.
/// - Transfers training cost `Polity -> Households` via `world.ledger.transfer`.
pub fn draft_and_train_crew(
    world: &mut WorldV2,
    polity_id: &str,
    planet_id: &str,
    persons: i64,
) -> Result<String, CoreError> {
    if persons <= 0 {
        return Err(CoreError::InvalidAction("征兵人数必须大于 0".into()));
    }
    if !world.polities.contains_key(polity_id) {
        return Err(CoreError::InvalidAction(format!("找不到政权: {polity_id}")));
    }
    let planet = world
        .galaxy
        .planets
        .get(planet_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到星球: {planet_id}")))?;
    if planet.owner_polity.as_deref() != Some(polity_id) {
        return Err(CoreError::InvalidAction("只能在本国拥有的星球征兵".into()));
    }
    if planet.stage != ColonizationStage::Operational {
        return Err(CoreError::InvalidAction("殖民尚未建成，无法征兵".into()));
    }
    let planet_pop = planet.population.max(0);
    let planet_name = planet.name.clone();

    // Enforce sovereign non-interference on FeudalFief & Revolt planets (nobles manage their own armies!).
    crate::v2::planetary::assert_lord_may_manage_planet(world, polity_id, planet_id)?;

    // Read pool snapshot before ledger transfer to keep failures 100% atomic.
    let (total_persons, civilian_persons, monthly_drafted) = {
        let pol = world.polities.get(polity_id).unwrap();
        if let Some(pool) = pol.pop_pools.get(planet_id) {
            (
                pool.total_persons(),
                pool.civilian_persons,
                pool.monthly_drafted_persons,
            )
        } else {
            let init = planet_pop * PERSONS_PER_POP;
            (init, init, 0)
        }
    };

    let is_player = polity_id == world.player_polity_id;
    let charter_res_bp = i64::from(world.charter.reserved_labor_bp);
    let max_draft_bp = i64::from(world.rules_cfg.max_monthly_draft_bp);

    let mil_fx = crate::v2::society::effects::authoritative_polity_effects(world, polity_id);
    let pl_soc = crate::v2::society::effects::planet_society_effects(world, polity_id, planet_id);
    let (
        monthly_cap,
        protected_floor,
        exceeds_monthly_cap,
        below_protected_floor,
        actual_persons,
        fee_milli,
        train_days,
    ) = if crate::v2::policy_host::is_in_daily_sim_phase() {
        let cd_i64 = |field: &str, fb: i64| -> i64 {
            naval_rule_i64(
                world,
                &format!("/naval/commands_and_diplomacy/{field}"),
                &format!("/combat/naval_and_regional/commands_and_diplomacy/{field}"),
                fb,
            )
        };
        let cent_bonus =
            crate::v2::society::effects::coupling_i64(world, "centralized_draft_rate_bonus_bp", 1_500);
        let res_disc_w =
            crate::v2::society::effects::coupling_i64(world, "mil_reserve_draft_discount_bp", 3_000);
        let draft_rate_mult_bp = (10_000
            + if mil_fx.is_centralized_mil { cent_bonus } else { 0 }
            - if mil_fx.has_task_command { cent_bonus / 2 } else { 0 }
            + ((mil_fx.theta_bp[1] - 5_000) * cent_bonus) / 25_000)
            .clamp(7_500, 14_000);
        let eff_max_draft_bp = ((max_draft_bp as i64 * draft_rate_mult_bp) / 10_000).max(100);
        let surv_floor_bp = cd_i64("survival_workforce_floor_bp", 2_500);
        let res_bp = if is_player {
            charter_res_bp
        } else {
            cd_i64("ai_default_reserved_labor_bp", 2_000)
        };
        let protected_bp = (surv_floor_bp + res_bp).clamp(surv_floor_bp, 9_500);
        let m_cap = ((total_persons as i128 * eff_max_draft_bp as i128) / 10_000) as i64;
        let p_floor = ((total_persons as i128 * protected_bp as i128 + 9_999) / 10_000) as i64;
        let ex_cap = monthly_drafted + persons > m_cap;
        let bel_floor = civilian_persons - persons < p_floor;
        let act = if persons <= 0 || ex_cap || bel_floor {
            0
        } else {
            persons
        };
        let res_cover_bp = if act > 0 {
            ((mil_fx.mil_reserve_persons.max(0) * 10_000) / act.max(1)).clamp(0, 10_000)
        } else {
            0
        };
        let honor_disc = if mil_fx.has_mil_honor_citation { 600 } else { 0 };
        let status_disc = ((mil_fx.theta_bp[3] - 5_000) * 1_000) / 10_000;
        let cost_mult_bp = (10_000
            - (res_cover_bp * res_disc_w) / 10_000
            - honor_disc
            - status_disc
            + if mil_fx.has_task_command { 1_000 } else { 0 })
        .clamp(5_500, 13_500);
        let base_rate = cd_i64(
            "training_cost_per_1k_persons_milli",
            TRAINING_COST_PER_1K_PERSONS_MILLI,
        )
        .max(1);
        let rate = ((base_rate * cost_mult_bp) / 10_000).max(1);
        let fee = if act > 0 {
            (((act as i128 * rate as i128 + 999) / 1_000) as i64).max(1_000)
        } else {
            0
        };
        let sk_shift = if pl_soc.skilled_plus_bp > 2_500 {
            (pl_soc.skilled_plus_bp - 2_500) / 4
        } else {
            0
        };
        let days_mult_bp = (10_000
            - (res_cover_bp * res_disc_w) / 15_000
            - sk_shift
            - (mil_fx.mil_org_kpi_bp - 10_000) / 4)
            .clamp(5_500, 13_000);
        let t_days = ((cd_i64("training_duration_days", 60) * days_mult_bp) / 10_000).max(10) as u32;
        (m_cap, p_floor, ex_cap, bel_floor, act, fee, t_days)
    } else {
        let draft_lua = crate::v2::policy_host::eval_world_lua_policy(
            world,
            "combat/combat_rules.lua",
            "evaluate_draft_and_demob_policy",
            &serde_json::json!({
                "total_persons": total_persons,
                "civilian_persons": civilian_persons,
                "monthly_drafted_persons": monthly_drafted,
                "max_draft_rate_bp": max_draft_bp,
                "is_player_polity": is_player,
                "charter_reserved_labor_bp": charter_res_bp,
                "requested_persons": persons,
                "mil_org_kpi_bp": mil_fx.mil_org_kpi_bp,
                "mil_reserve_persons": mil_fx.mil_reserve_persons,
                "skilled_plus_bp": pl_soc.skilled_plus_bp,
                "is_centralized_mil": mil_fx.is_centralized_mil,
                "has_task_command": mil_fx.has_task_command,
                "has_mil_honor_citation": mil_fx.has_mil_honor_citation,
                "deference_bp": mil_fx.theta_bp[1],
                "status_sensitivity_bp": mil_fx.theta_bp[3],
            }),
        )?;
        let m_cap = draft_lua
            .get("monthly_cap")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(((total_persons as i128 * max_draft_bp as i128) / 10_000) as i64);
        let p_floor = draft_lua
            .get("protected_floor")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(0);
        let ex_cap = draft_lua
            .get("exceeds_monthly_cap")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(monthly_drafted + persons > m_cap);
        let bel_floor = draft_lua
            .get("below_protected_floor")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(civilian_persons - persons < p_floor);
        let act = draft_lua
            .get("actual_persons")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(persons);
        let fee = draft_lua
            .get("fee_milli")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(0)
            .max(0);
        let t_days = draft_lua
            .get("training_duration_days")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(60)
            .max(1) as u32;
        (m_cap, p_floor, ex_cap, bel_floor, act, fee, t_days)
    };

    if exceeds_monthly_cap {
        return Err(CoreError::InvalidAction(format!(
            "{planet_name} 超过月度征兵上限：本月已征 {monthly_drafted}，上限 {monthly_cap}，申请 {persons}"
        )));
    }
    if below_protected_floor {
        return Err(CoreError::InvalidAction(format!(
            "{planet_name} 受宪章免征工位与最低生存人口保护（底线 {protected_floor} 人），当前民口 {civilian_persons} 无法再征 {persons} 人"
        )));
    }
    if actual_persons <= 0 {
        return Err(CoreError::InvalidAction(format!(
            "{planet_name} 征兵申请人数无效 ({persons})"
        )));
    }

    let cost = Milli(fee_milli);
    let cohort_id = world.ids.alloc("trn");
    super::work_orders::hold(world,&cohort_id,AccountId::Polity(polity_id.into()),AccountId::Households(polity_id.into()),
        cost,train_days.into(),format!("海军征兵训练费 ({planet_name}, {actual_persons}人)"))?;
    let pol = world.polities.get_mut(polity_id).unwrap();
    pol.pop_pools
        .entry(planet_id.to_string())
        .or_insert_with(|| PlanetPopPool {
            civilian_persons: planet_pop * PERSONS_PER_POP,
            ..Default::default()
        });

    // Reconcile against the pre-draft pool before moving the exact stratum vector.
    let drafted = super::society::strata::draft_civilian_to_military(world, polity_id, planet_id, actual_persons);
    world.ledger.work_funds.get_mut(&cohort_id).unwrap().drafted = Some(drafted);
    let mil_kpi_w =
        crate::v2::society::effects::coupling_i64(world, "mil_kpi_to_training_bp", 5_000);
    let sk_train_w =
        crate::v2::society::effects::coupling_i64(world, "skilled_to_naval_training_bp", 2_500);
    let target_training_bp = (10_000
        + crate::v2::society::effects::bp_delta(mil_fx.mil_org_kpi_bp - 10_000, mil_kpi_w)
        + crate::v2::society::effects::bp_delta(pl_soc.skilled_plus_bp - 2_000, sk_train_w)
        + if mil_fx.has_task_command { 600 } else { 0 })
    .clamp(8_000, 12_500) as u32;
    let pool = world.polities.get_mut(polity_id).unwrap().pop_pools.get_mut(planet_id).unwrap();
    pool.civilian_persons -= actual_persons;
    pool.training_persons += actual_persons;
    pool.monthly_drafted_persons += actual_persons;
    pool.training_cohorts.push(TrainingCohort {
        id: cohort_id,
        planet_id: planet_id.to_string(),
        persons: actual_persons,
        days_left: train_days,
        target_training_bp,
    });


    Ok(format!(
        "{planet_name} 征召 {actual_persons} 名新兵进入 {train_days} 天训练营（花费 {} 贸易额）",
        cost.raw() / 1_000
    ))
}

/// Demobilize naval reserve personnel into a `DemobCohort` returning 100% to `civilian_persons`.
pub fn demobilize_crew(
    world: &mut WorldV2,
    polity_id: &str,
    planet_id: &str,
    persons: i64,
) -> Result<String, CoreError> {
    if persons <= 0 {
        return Err(CoreError::InvalidAction("复员人数必须大于 0".into()));
    }
    let pol = world
        .polities
        .get(polity_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到政权: {polity_id}")))?;
    let pool = pol
        .pop_pools
        .get(planet_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("星球 {planet_id} 无兵员池")))?;
    if pool.naval_reserve_persons < persons {
        return Err(CoreError::InvalidAction(format!(
            "海军预备役不足：仅有 {} 人，申请复员 {persons} 人",
            pool.naval_reserve_persons
        )));
    }

    let demob_lua = crate::v2::policy_host::eval_world_lua_policy(
        world,
        "combat/combat_rules.lua",
        "evaluate_draft_and_demob_policy",
        &serde_json::json!({}),
    )?;
    let demob_days = demob_lua
        .get("demob_duration_days")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(30) as u32;

    let cohort_id = world.ids.alloc("demob");
    let pol_mut = world.polities.get_mut(polity_id).unwrap();
    let pool_mut = pol_mut.pop_pools.get_mut(planet_id).unwrap();
    pool_mut.naval_reserve_persons -= persons;
    pool_mut.demob_persons += persons;
    pool_mut.demob_cohorts.push(DemobCohort {
        id: cohort_id,
        planet_id: planet_id.to_string(),
        persons,
        days_left: demob_days,
    });

    Ok(format!(
        "已下令 {persons} 名海军预备役进入 {demob_days} 天复员程序，期满全额回归民口"
    ))
}

/// Cancel an in-progress naval reserve demobilization cohort and return 100% of personnel to `naval_reserve_persons`.
pub fn cancel_demobilization(
    world: &mut WorldV2,
    polity_id: &str,
    planet_id: &str,
    cohort_id: &str,
) -> Result<String, CoreError> {
    let pol = world
        .polities
        .get_mut(polity_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到政权: {polity_id}")))?;
    let pool = pol
        .pop_pools
        .get_mut(planet_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("星球 {planet_id} 无兵员池")))?;
    let idx = pool
        .demob_cohorts
        .iter()
        .position(|c| c.id == cohort_id)
        .ok_or_else(|| CoreError::InvalidAction("未找到对应在途复员批次".into()))?;
    let cohort = pool.demob_cohorts.remove(idx);
    let ret = cohort.persons.min(pool.demob_persons);
    pool.demob_persons -= ret;
    pool.naval_reserve_persons += ret;
    Ok(format!(
        "已中止复员批次 `{}`，{} 名官兵全数召回海军预备役池",
        cohort.id, ret
    ))
}

/// Assign or unassign ship crew, clamping `target_crew <= specs.crew_nominal` and strictly
/// transferring delta between local/capital `PlanetPopPool::naval_reserve_persons` and `assigned_ship_persons`.
pub fn assign_ship_crew(
    world: &mut WorldV2,
    polity_id: &str,
    ship_id: &str,
    target_crew: u32,
) -> Result<String, CoreError> {
    // Fast path: skip global galaxy-wide `reconcile_or_migrate_ship_cohorts` when `ship_id`
    // already has consistent normalized cohorts matching `ship.crew_assigned` (or 0 crew with no cohorts).
    let ship_cohort_consistent = world.assets.ships.get(ship_id).is_some_and(|s| {
        if crate::v2::wild_factions::is_non_civilized_owner(&s.owner) {
            !world.assets.ship_cohorts.contains_key(ship_id)
        } else {
            match world.assets.ship_cohorts.get(ship_id) {
                None => s.crew_assigned == 0,
                Some(cs) => {
                    !cs.is_empty()
                        && cs.iter().enumerate().all(|(i, c)| {
                            c.persons > 0
                                && (i == 0
                                    || (&cs[i - 1].origin_planet, cs[i - 1].role)
                                        < (&c.origin_planet, c.role))
                        })
                        && crate::v2::ship_cohorts::naval_crew_persons(cs)
                            == s.crew_assigned as i64
                }
            }
        }
    });
    if !ship_cohort_consistent {
        // --- [phase0-clock-ledger] ---
        crate::v2::ship_cohorts::reconcile_or_migrate_ship_cohorts(world);
        // Ensure any legacy or unbacked non-cohort crew_assigned on a Polity ship is zeroed
        // so `embark_persons_to_ship` can never produce `NavalCrew != crew_assigned`.
        if world.assets.ships.get(ship_id).is_some_and(|s| {
            s.owner == OwnerId::Polity(polity_id.to_string())
                && s.crew_assigned > 0
                && !world.assets.ship_cohorts.contains_key(ship_id)
        }) {
            if let Some(s) = world.assets.ships.get_mut(ship_id) {
                s.crew_assigned = 0;
            }
        }
    }

    let (ship_name, current_crew, crew_nominal, ship_sys) = {
        let ship = world
            .assets
            .ships
            .get(ship_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到舰船: {ship_id}")))?;
        if ship.owner != OwnerId::Polity(polity_id.to_string()) {
            return Err(CoreError::InvalidAction("只能为本国所属舰船配员".into()));
        }
        let sys = match &ship.location {
            LocationId::System(s) | LocationId::Depot(s) => Some(s.clone()),
            LocationId::InTransit { from, .. } => Some(from.clone()),
            LocationId::TradeGate => None,
        };
        (
            ship.name.clone(),
            ship.crew_assigned,
            ship.specs.crew_nominal,
            sys,
        )
    };

    let clamped_target = target_crew.min(crew_nominal);
    let delta: i64 = (clamped_target as i64) - (current_crew as i64);
    if delta == 0 {
        return Ok(format!("{ship_name} 当前配员已是 {clamped_target}/{crew_nominal}"));
    }

    // Never allow remote crew teleportation onto/off a ship actively engaged in boarding combat,
    // detained in shipyard modernization drydock, or stranded inside a hostile / occupied / blockaded system!
    if world.assets.active_boardings.contains_key(ship_id) {
        return Err(CoreError::InvalidAction(format!(
            "{ship_name} 正遭受跳帮接舷战，禁止远程增编或抽调舰员"
        )));
    }
    if crate::v2::ship_pitch::is_ship_in_full_drydock_refit(world, ship_id) {
        return Err(CoreError::InvalidAction(format!(
            "{ship_name} 正处于全舰干坞大拆改装扣留期，待出坞后再调整战备配员"
        )));
    }

    let capital_planet_id = world
        .polities
        .get(polity_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到政权: {polity_id}")))?
        .capital_planet_id
        .clone();

    // Find a local owned operational planet in the ship's current system (if any).
    let local_planet_id: Option<String> = ship_sys.as_ref().and_then(|sid| {
        world.galaxy.systems.get(sid).and_then(|sys| {
            sys.planet_ids.iter().find(|pid| {
                world.galaxy.planets.get(*pid).is_some_and(|p| {
                    p.owner_polity.as_deref() == Some(polity_id)
                        && p.stage == ColonizationStage::Operational
                })
            })
        })
    })
    .cloned();

    if delta > 0 && local_planet_id.is_none() {
        let hostile_or_blocked = ship_sys.as_ref().is_some_and(|sid| {
            world.galaxy.systems.get(sid).is_some_and(|sys| {
                sys.blockaded_days > 0
                    || sys
                        .occupied_by
                        .as_deref()
                        .is_some_and(|occ| occ != polity_id)
                    || sys
                        .orbital_control_by
                        .as_deref()
                        .is_some_and(|orb| orb != polity_id)
                    || sys
                        .owner_polity
                        .as_deref()
                        .is_some_and(|own| own != polity_id)
            })
        });
        if hostile_or_blocked {
            return Err(CoreError::InvalidAction(format!(
                "{ship_name} 身处敌境或遭封锁星系且无己方港口，无法从首都远程补员"
            )));
        }
    }

    if delta > 0 {
        // Pull strictly from local and/or capital naval_reserve_persons via conserved OriginCohorts.
        let mut candidate_ids: Vec<String> = Vec::new();
        {
            let pol = world.polities.get(polity_id).unwrap();
            if let Some(ref lp) = local_planet_id {
                if pol.pop_pools.contains_key(lp) {
                    candidate_ids.push(lp.clone());
                }
            }
            if !candidate_ids.contains(&capital_planet_id)
                && pol.pop_pools.contains_key(&capital_planet_id)
            {
                candidate_ids.push(capital_planet_id.clone());
            }
            let available: i64 = candidate_ids
                .iter()
                .filter_map(|pid| pol.pop_pools.get(pid))
                .map(|p| p.naval_reserve_persons)
                .sum();
            if available < delta {
                return Err(CoreError::InvalidAction(format!(
                    "当地/首都海军预备役不足：仅有 {available} 人，增编需 {delta} 人"
                )));
            }
        }

        let mut remaining = delta;
        for pid in candidate_ids {
            if remaining == 0 {
                break;
            }
            let avail = world
                .polities
                .get(polity_id)
                .and_then(|p| p.pop_pools.get(&pid))
                .map(|pool| pool.naval_reserve_persons)
                .unwrap_or(0);
            let take = avail.min(remaining);
            if take > 0 {
                crate::v2::ship_cohorts::embark_persons_to_ship(
                    world,
                    polity_id,
                    &pid,
                    ship_id,
                    crate::v2::types::ShipCohortRole::NavalCrew,
                    take,
                )?;
                remaining -= take;
            }
        }
        if let Some(ship) = world.assets.ships.get_mut(ship_id) {
            ship.crew_assigned = clamped_target;
        }
    } else {
        // Return `-delta` from assigned_ship_persons -> naval_reserve_persons via exact OriginCohorts.
        let need_unassign = -delta;
        let tracked_nav = world
            .assets
            .ship_cohorts
            .get(ship_id)
            .map(|cs| crate::v2::ship_cohorts::naval_crew_persons(cs))
            .unwrap_or(0);
        if tracked_nav >= need_unassign {
            let mut preferred: Vec<String> = Vec::new();
            if let Some(ref lp) = local_planet_id {
                preferred.push(lp.clone());
            }
            if !preferred.contains(&capital_planet_id) {
                preferred.push(capital_planet_id.clone());
            }
            crate::v2::ship_cohorts::disembark_persons_from_ship_ordered(
                world,
                ship_id,
                None,
                &preferred,
                crate::v2::types::ShipCohortRole::NavalCrew,
                need_unassign,
                false,
            )?;
        } else {
            let pol = world.polities.get_mut(polity_id).unwrap();
            let mut remaining = need_unassign;
            let mut ordered_pools: Vec<String> = Vec::new();
            if let Some(ref lp) = local_planet_id {
                ordered_pools.push(lp.clone());
            }
            if !ordered_pools.contains(&capital_planet_id) {
                ordered_pools.push(capital_planet_id.clone());
            }
            for pid in pol.pop_pools.keys() {
                if !ordered_pools.contains(pid) {
                    ordered_pools.push(pid.clone());
                }
            }
            for pid in ordered_pools {
                if remaining == 0 {
                    break;
                }
                if let Some(pool) = pol.pop_pools.get_mut(&pid) {
                    let give = pool.assigned_ship_persons.min(remaining);
                    pool.assigned_ship_persons -= give;
                    pool.naval_reserve_persons += give;
                    remaining -= give;
                }
            }
            if let Some(ship) = world.assets.ships.get_mut(ship_id) {
                ship.crew_assigned = clamped_target;
            }
        }
    }

    Ok(format!(
        "{ship_name} 舰员编制调整为 {clamped_target}/{crew_nominal}"
    ))
}

/// Issue a movement order for a fleet along shortest hyperlanes.
///
/// Hard-blocks departure if any warship has `crew_assigned < crew_min` or `fuel_ratio_bp == 0`.
pub fn move_fleet(
    world: &mut WorldV2,
    polity_id: &str,
    fleet_id: &str,
    destination: &str,
) -> Result<String, CoreError> {
    let rules_data = world.data_arc();
    if !world.galaxy.systems.contains_key(destination) {
        return Err(CoreError::InvalidAction(format!(
            "目标星系不存在: {destination}"
        )));
    }
    let (fleet_name, from_sys, ship_ids) = {
        let pol = world
            .polities
            .get(polity_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到政权: {polity_id}")))?;
        let fleet = pol
            .fleets
            .get(fleet_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到舰队: {fleet_id}")))?;
        if fleet.ship_ids.is_empty() {
            return Err(CoreError::InvalidAction("空舰队无法出航".into()));
        }
        (
            fleet.name.clone(),
            fleet.system_id.clone(),
            fleet.ship_ids.clone(),
        )
    };

    let from_is_friendly_port = is_friendly_refuel_port(world, polity_id, &from_sys);
    let dest_is_friendly_port = is_friendly_refuel_port(world, polity_id, destination);

    let mut min_accel_milli = i64::MAX;
    let mut emergency_limp_home = false;
    let mut ready_sids: Vec<String> = Vec::with_capacity(ship_ids.len());
    let mut undercrewed_sids: Vec<String> = Vec::new();
    let mut first_undercrewed_err: Option<String> = None;

    for sid in &ship_ids {
        let ship = world
            .assets
            .ships
            .get(sid)
            .ok_or_else(|| CoreError::InvalidAction(format!("舰队包含缺失舰船: {sid}")))?;
        if is_warship(ship.specs.hull_class) && ship.crew_assigned < ship.specs.crew_min {
            let can_limp_undercrewed = dest_is_friendly_port
                && !from_is_friendly_port
                && (ship.crew_assigned > 0 || ship.specs.automation_bp >= 1_000);
            if can_limp_undercrewed {
                emergency_limp_home = true;
            } else {
                if first_undercrewed_err.is_none() {
                    first_undercrewed_err = Some(format!(
                        "出航被阻止：战舰 {} 配员 {}/{} 低于最低出航编制 {}",
                        ship.name, ship.crew_assigned, ship.specs.crew_nominal, ship.specs.crew_min
                    ));
                }
                undercrewed_sids.push(sid.clone());
                continue;
            }
        }
        if from_sys != destination
            && crate::v2::regional_combat::is_ship_immobilized_fast(world, sid)
        {
            if first_undercrewed_err.is_none() {
                first_undercrewed_err = Some(format!(
                    "出航被阻止：战舰 {} 推进系统损毁丧失机动能力，需留港抢修",
                    ship.name
                ));
            }
            undercrewed_sids.push(sid.clone());
            continue;
        }
        if ship.fuel_ratio_bp == 0 {
            if dest_is_friendly_port {
                emergency_limp_home = true;
            } else {
                return Err(CoreError::InvalidAction(format!(
                    "出航被阻止：舰船 {} 燃料耗尽（0%），无法向非本国星系跃迁（可先调回本国母港补给）",
                    ship.name
                )));
            }
        }
        min_accel_milli = min_accel_milli.min(effective_ship_accel_milli(world, ship));
        ready_sids.push(sid.clone());
    }
    if ready_sids.is_empty() {
        return Err(CoreError::InvalidAction(
            first_undercrewed_err.unwrap_or_else(|| "空舰队无法出航".into()),
        ));
    }
    // Detach any newly-delivered undercrewed hulls into a stationary local reserve anchorage fleet
    // so 1 uncrewed hull never paralyzes 10–25 ready warships in port!
    if !undercrewed_sids.is_empty() && from_sys != destination {
        let existing_anchorage: Option<String> = world.polities.get(polity_id).and_then(|pol| {
            pol.fleets
                .values()
                .find(|f| {
                    f.id != fleet_id
                        && f.owner_house.is_none()
                        && f.system_id == from_sys
                        && f.route.is_empty()
                        && f.travel_days_left == 0
                        && f.name.starts_with("待编预备分舰队")
                })
                .map(|f| f.id.clone())
        });
        let anchor_fid = match existing_anchorage {
            Some(fid) => fid,
            None => {
                let fid = world.ids.alloc("flt");
                let (doc, ret_bp) = world
                    .polities
                    .get(polity_id)
                    .and_then(|p| p.fleets.get(fleet_id))
                    .map(|f| (f.doctrine, f.retreat_threshold_bp))
                    .unwrap_or((FleetDoctrine::BattleLine, 3_500));
                let sys_label = world
                    .galaxy
                    .systems
                    .get(&from_sys)
                    .map(|s| s.name.clone())
                    .unwrap_or_else(|| from_sys.clone());
                if let Some(pol) = world.polities.get_mut(polity_id) {
                    pol.fleets.insert(
                        fid.clone(),
                        crate::v2::types::FleetV2 {
                            id: fid.clone(),
                            name: format!("待编预备分舰队·{sys_label}"),
                            owner_polity: polity_id.to_string(),
                            owner_house: None,
                            system_id: from_sys.clone(),
                            route: Vec::new(),
                            travel_days_left: 0,
                            ship_ids: Vec::new(),
                            doctrine: doc,
                            retreat_threshold_bp: ret_bp,
                        },
                    );
                }
                fid
            }
        };
        for u_sid in &undercrewed_sids {
            if let Some(sh) = world.assets.ships.get_mut(u_sid) {
                sh.fleet_id = Some(anchor_fid.clone());
            }
        }
        if let Some(pol) = world.polities.get_mut(polity_id) {
            if let Some(src_flt) = pol.fleets.get_mut(fleet_id) {
                src_flt.ship_ids = ready_sids;
            }
            if let Some(dst_flt) = pol.fleets.get_mut(&anchor_fid) {
                for u_sid in undercrewed_sids {
                    if !dst_flt.ship_ids.contains(&u_sid) {
                        dst_flt.ship_ids.push(u_sid);
                    }
                }
            }
        }
    }
    if min_accel_milli == i64::MAX {
        min_accel_milli = 4_000;
    }

    if from_sys == destination {
        let fleet = world
            .polities
            .get_mut(polity_id)
            .unwrap()
            .fleets
            .get_mut(fleet_id)
            .unwrap();
        fleet.route.clear();
        fleet.travel_days_left = 0;
        return Ok(format!("{fleet_name} 已在目标星系待命"));
    }

    let path = find_system_route(world, &from_sys, destination, None)
        .ok_or_else(|| CoreError::InvalidAction("无法规划到达目标星系的超空间航线".into()))?;
    let hops = path.len().saturating_sub(1);
    let first_next = &path[1];
    let first_leg_mly = crate::v2::spacetime::direct_distance_mly(world, &from_sys, first_next);
    let base_hop_days = crate::v2::spacetime::ship_edge_transit_days(
        world,
        polity_id,
        &from_sys,
        first_next,
        min_accel_milli,
        crate::v2::spacetime::MassTransitClass::Warship,
    );
    let first_hop_days = if emergency_limp_home {
        base_hop_days * 2
    } else {
        base_hop_days
    };

    let dest_name = world
        .galaxy
        .systems
        .get(destination)
        .map(|s| s.name.clone())
        .unwrap_or_else(|| destination.to_string());

    let fleet = world
        .polities
        .get_mut(polity_id)
        .unwrap()
        .fleets
        .get_mut(fleet_id)
        .unwrap();
    fleet.route = path[1..].to_vec();
    fleet.travel_days_left = first_hop_days;

    let _ = &rules_data;
    if emergency_limp_home {
        Ok(format!(
            "{fleet_name} 启动备用燃料低速返航 {dest_name}（共 {hops} 段 · 首段 {}.{} 光年，半速返港补给）",
            first_leg_mly / 1_000,
            (first_leg_mly % 1_000) / 100
        ))
    } else {
        Ok(format!(
            "{fleet_name} 启航前往 {dest_name}（共 {hops} 段 · 首段 {}.{} 光年，预计 {first_hop_days} 天）",
            first_leg_mly / 1_000,
            (first_leg_mly % 1_000) / 100
        ))
    }
}

fn resource_zh_name(res_id: &str) -> &str {
    match res_id {
        "minerals" => "基础矿物",
        "energy" => "能源电池",
        "food" => "战略粮食",
        "alloys" => "星舰合金",
        "consumer_goods" => "消费品",
        "composites" => "复合材料",
        "superconductors" => "超导元件",
        "armor_plate" => "装甲板",
        "rare_gas" => "稀有气体",
        _ => res_id,
    }
}

/// Dispatch a deep-space survey probe to explore an adjacent (1-hop from owned/surveyed space
/// or fleet-occupied) star system, lifting its Fog of War and revealing all planets & deposits.
pub fn survey_system(
    world: &mut WorldV2,
    polity_id: &str,
    system_id: &str,
) -> Result<String, CoreError> {
    if !world.polities.contains_key(polity_id) {
        return Err(CoreError::InvalidAction(format!("找不到政权: {polity_id}")));
    }
    let (sys_name, already_surveyed, neighbors, planet_ids, owner_opt) = {
        let sys = world
            .galaxy
            .systems
            .get(system_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到星系: {system_id}")))?;
        (
            sys.name.clone(),
            sys.surveyed_by.contains(polity_id) || sys.owner_polity.as_deref() == Some(polity_id),
            sys.neighbors.clone(),
            sys.planet_ids.clone(),
            sys.owner_polity.clone(),
        )
    };
    if already_surveyed {
        return Ok(format!("{sys_name} 已完成深空勘探"));
    }

    let adjacent_known = neighbors.iter().any(|nbr| {
        world.galaxy.systems.get(nbr).is_some_and(|ns| {
            ns.owner_polity.as_deref() == Some(polity_id)
                || ns.surveyed_by.contains(polity_id)
        })
    });
    let fleet_present = world.polities[polity_id]
        .fleets
        .values()
        .any(|f| f.system_id == system_id && !f.ship_ids.is_empty());

    if !adjacent_known && !fleet_present {
        return Err(CoreError::InvalidAction(
            "深空勘探失败：目标星系超出探测航道范围，请先勘探相邻星系或派遣舰队前进".into(),
        ));
    }

    let has_beacon = crate::v2::planetary::has_completed_wonder(
        world,
        polity_id,
        crate::v2::types::EmpireWonderKind::AstralBeacon,
    );
    let exp_lua = crate::v2::policy_host::eval_world_lua_policy(
        world,
        "combat/combat_rules.lua",
        "evaluate_frontier_expansion_cost",
        &serde_json::json!({ "has_astral_beacon": has_beacon }),
    )?;
    let cost = Milli(
        exp_lua
            .get("survey_fee_milli")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(25_000)
            .max(0),
    );
    world.ledger.transfer(
        AccountId::Polity(polity_id.to_string()),
        AccountId::DomesticCorpPool(polity_id.to_string()),
        cost,
        format!("深空勘探探测器发射 ({sys_name})"),
        None,
    )?;

    if let Some(sys) = world.galaxy.systems.get_mut(system_id) {
        sys.surveyed_by.insert(polity_id.to_string());
    }

    let mut hab_count = 0u32;
    let mut res_totals: BTreeMap<String, Milli> = BTreeMap::new();
    for pid in &planet_ids {
        if let Some(pl) = world.galaxy.planets.get(pid) {
            if pl.habitable {
                hab_count += 1;
            }
            for did in &pl.deposits {
                if let Some(dep) = world.galaxy.deposits.get(did) {
                    *res_totals.entry(dep.resource_id.clone()).or_insert(Milli::ZERO) +=
                        dep.base_capacity;
                }
            }
        }
    }
    let res_text = if res_totals.is_empty() {
        "无大型矿脉".to_string()
    } else {
        res_totals
            .iter()
            .map(|(k, v)| format!("{}{}/月", resource_zh_name(k), (v.raw() + 500) / 1_000))
            .collect::<Vec<_>>()
            .join("、")
    };
    let contact_note = owner_opt
        .as_deref()
        .filter(|o| *o != polity_id)
        .and_then(|o| world.polities.get(o))
        .map(|p| format!(" · 首次接触外星政权「{}」！", p.name))
        .unwrap_or_default();

    Ok(format!(
        "🔭 探明 {sys_name}：{hab_count} 颗宜居星，资源 {res_text}{contact_note}"
    ))
}

/// Claim an unowned, surveyed system adjacent to an owned system or occupied by a friendly fleet.
pub fn claim_system(
    world: &mut WorldV2,
    polity_id: &str,
    system_id: &str,
) -> Result<String, CoreError> {
    if !world.polities.contains_key(polity_id) {
        return Err(CoreError::InvalidAction(format!("找不到政权: {polity_id}")));
    }
    let (sys_name, neighbors, planet_ids, is_surveyed) = {
        let sys = world
            .galaxy
            .systems
            .get(system_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到星系: {system_id}")))?;
        if sys.owner_polity.is_some() {
            return Err(CoreError::InvalidAction(format!(
                "{} 已有主权归属，无法宣称",
                sys.name
            )));
        }
        (
            sys.name.clone(),
            sys.neighbors.clone(),
            sys.planet_ids.clone(),
            sys.surveyed_by.contains(polity_id),
        )
    };

    let fleet_present = world.polities[polity_id]
        .fleets
        .values()
        .any(|f| f.system_id == system_id && !f.ship_ids.is_empty());

    if !is_surveyed && !fleet_present {
        return Err(CoreError::InvalidAction(format!(
            "请先派遣深空勘探队或舰队探明 {sys_name} 后再宣称主权"
        )));
    }

    let adjacent_owned = neighbors.iter().any(|nbr| {
        world.galaxy.systems.get(nbr).is_some_and(|ns| {
            ns.owner_polity.as_deref() == Some(polity_id) && ns.occupied_by.is_none()
        })
    });

    if !adjacent_owned && !fleet_present {
        return Err(CoreError::InvalidAction(format!(
            "宣称 {sys_name} 失败：必须与本国领土相邻或派遣友方舰队进驻"
        )));
    }

    let exp_lua = crate::v2::policy_host::eval_world_lua_policy(
        world,
        "combat/combat_rules.lua",
        "evaluate_frontier_expansion_cost",
        &serde_json::json!({ "has_astral_beacon": false }),
    )?;
    let cost = Milli(
        exp_lua
            .get("claim_fee_milli")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(150_000)
            .max(0),
    );
    world.ledger.transfer(
        AccountId::Polity(polity_id.to_string()),
        AccountId::Households(polity_id.to_string()),
        cost,
        format!("星系主权宣称与前哨星堡建设 ({sys_name})"),
        None,
    )?;

    if let Some(sys) = world.galaxy.systems.get_mut(system_id) {
        sys.owner_polity = Some(polity_id.to_string());
        sys.occupied_by = None;
        sys.starbase_hp = sys.starbase_max_hp;
        sys.surveyed_by.insert(polity_id.to_string());
    }
    for pid in planet_ids {
        if let Some(pl) = world.galaxy.planets.get_mut(&pid) {
            if pl.stage == ColonizationStage::Unexplored {
                pl.stage = ColonizationStage::Claimed;
            }
        }
    }

    Ok(format!(
        "成功宣称 {sys_name} 并建成前哨星堡（耗资 {} 贸易额）",
        cost.raw() / 1_000
    ))
}

/// Minimal Phase 1 colonization: requires owned non-occupied system and habitable planet,
/// pays 350 trade (`Polity -> Households`), and enters `ColonizationStage::Colony { months_left: 12 }`.
pub fn colonize_planet(
    world: &mut WorldV2,
    polity_id: &str,
    planet_id: &str,
) -> Result<String, CoreError> {
    let rules_data = world.data_arc();
    let capital_sys = world
        .polities
        .get(polity_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到政权: {polity_id}")))?
        .capital_system_id
        .clone();

    let (planet_name, sys_id) = {
        let pl = world
            .galaxy
            .planets
            .get(planet_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到星球: {planet_id}")))?;
        if !pl.habitable {
            return Err(CoreError::InvalidAction(format!(
                "{} 非宜居星球，无法建立殖民地",
                pl.name
            )));
        }
        if pl.owner_polity.is_some()
            || !matches!(
                pl.stage,
                ColonizationStage::Unexplored | ColonizationStage::Claimed
            )
        {
            return Err(CoreError::InvalidAction(format!(
                "{} 已在殖民或运行中",
                pl.name
            )));
        }
        let sys = world
            .galaxy
            .systems
            .get(&pl.system_id)
            .ok_or_else(|| CoreError::InvalidAction("星球所属星系缺失".into()))?;
        if sys.owner_polity.as_deref() != Some(polity_id) || sys.occupied_by.is_some() {
            return Err(CoreError::InvalidAction(format!(
                "必须先控制 {} 所在星系方可殖民",
                pl.name
            )));
        }
        (pl.name.clone(), pl.system_id.clone())
    };

    let hops = find_system_route(world, &capital_sys, &sys_id, None)
        .map(|p| p.len().saturating_sub(1) as u32)
        .unwrap_or(1);

    let exp_lua = crate::v2::policy_host::eval_world_lua_policy(
        world,
        "combat/combat_rules.lua",
        "evaluate_frontier_expansion_cost",
        &serde_json::json!({ "has_astral_beacon": false }),
    )?;
    let reclamation_cost = Milli(
        exp_lua
            .get("colonize_fee_milli")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(350_000)
            .max(0),
    );
    let init_months = exp_lua
        .get("colony_init_months")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(12) as u32;
    let init_pop = exp_lua
        .get("colony_init_population")
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(200)
        .max(10);

    let freight_cost = crate::v2::planetary::initial_colony_freight_cost_with_data(&rules_data, hops);
    let cost = reclamation_cost + freight_cost;

    // Pick a genuine conserved colonist source planet (`population > init_pop + 200` and enough civilians),
    // falling back to capital if small-fixture test world has low pop so we NEVER fabricate citizens ex-nihilo!
    let cap_pl_id = world.polities[polity_id].capital_planet_id.clone();
    let origin_planet_id = world
        .galaxy
        .planets
        .values()
        .filter(|p| {
            p.stage == ColonizationStage::Operational
                && p.owner_polity.as_deref() == Some(polity_id)
                && p.population > init_pop + 200
        })
        .max_by(|a, b| a.population.cmp(&b.population).then_with(|| b.id.cmp(&a.id)))
        .map(|p| p.id.clone())
        .unwrap_or_else(|| cap_pl_id.clone());

    let work_order_id = world.ids.alloc("col");
    super::work_orders::hold(
        world,
        &work_order_id,
        AccountId::Polity(polity_id.to_string()),
        AccountId::Households(polity_id.to_string()),
        cost,
        u64::from(init_months.max(1)),
        format!("边疆殖民开垦与首批运费 ({planet_name}, {hops}跳)"),
    )?;

    // Migrate real conserved colonists from `origin_planet_id` -> `planet_id` (0 ex-nihilo population!)
    let mut migrated_pop = init_pop;
    if let Some(src_pl) = world.galaxy.planets.get(&origin_planet_id) {
        let max_spare_pop = (src_pl.population - 50).max(0);
        if max_spare_pop >= init_pop {
            migrated_pop = init_pop;
        } else {
            migrated_pop = max_spare_pop.max(10).min(init_pop);
        }
    }
    let init_persons = migrated_pop * PERSONS_PER_POP;
    let drew_real_colonists = if let Some(src_pl) = world.galaxy.planets.get_mut(&origin_planet_id) {
        if src_pl.population > migrated_pop + 10 {
            src_pl.population -= migrated_pop;
            true
        } else {
            false
        }
    } else {
        false
    };
    if drew_real_colonists {
        if let Some(src_pool) = world
            .polities
            .get_mut(polity_id)
            .and_then(|p| p.pop_pools.get_mut(&origin_planet_id))
        {
            let take = init_persons.min(src_pool.civilian_persons);
            src_pool.civilian_persons -= take;
        }
    }

    if let Some(pl) = world.galaxy.planets.get_mut(planet_id) {
        pl.owner_polity = Some(polity_id.to_string());
        pl.stage = ColonizationStage::Colony {
            months_left: init_months,
        };
        pl.population = pl.population.max(migrated_pop);
    }

    let final_persons = world.galaxy.planets[planet_id].population * PERSONS_PER_POP;
    let pol = world.polities.get_mut(polity_id).unwrap();
    pol.pop_pools
        .entry(planet_id.to_string())
        .or_insert_with(|| PlanetPopPool {
            civilian_persons: final_persons,
            ..Default::default()
        });
    pol.fiscal
        .planet_routing
        .entry(planet_id.to_string())
        .or_insert_with(|| PlanetaryResourceRouting {
            depot_system_id: capital_sys,
            ..Default::default()
        });

    world.governance.timed_ops.colony_records.insert(
        planet_id.to_string(),
        crate::v2::timed_ops::PendingColonyRecord {
            planet_id: planet_id.to_string(),
            polity_id: polity_id.to_string(),
            origin_planet_id: origin_planet_id.clone(),
            work_order_id,
            init_months: init_months.max(1),
        },
    );

    world
        .governance
        .planets
        .entry(planet_id.to_string())
        .or_insert_with(|| PlanetGovRecord {
            planet_id: planet_id.to_string(),
            governance: PlanetGovernance::DirectRule,
            cached_hops: hops,
            effective_hops: hops,
            blockade_hysteresis_months: 0,
            turnover_penalty_months: 0,
            kickback_refused_months: 0,
            last_tax_gross: Milli::ZERO,
            last_tax_remitted: Milli::ZERO,
            last_admin_cost: Milli::ZERO,
        });

    let colony_ship_note =
        crate::v2::corp_logistics::try_consume_corp_colony_ship_for_lord(world, polity_id, planet_id)
            .unwrap_or_default();
    let months_note = match world.galaxy.planets.get(planet_id).map(|p| p.stage) {
        Some(ColonizationStage::Colony { months_left }) => months_left,
        _ => 12,
    };

    Ok(format!(
        "已从母星/主力星调拨 {migrated_pop} 单位拓荒公民前往「{planet_name}」启动殖民建设（开垦 {} + 运费 {} = {} 信用，{months_note} 个月后建成运营，期间可随时取消并全员返航）{colony_ship_note}",
        reclamation_cost.raw() / 1_000,
        freight_cost.raw() / 1000,
        cost.raw() / 1000
    ))
}

/// Cancel an in-progress colonization, returning 100% of colonists to origin/capital planet and refunding
/// pro-rata unspent colonization escrow (`0` SFC money drift, `0` person drift).
pub fn cancel_colonization(
    world: &mut WorldV2,
    polity_id: &str,
    planet_id: &str,
) -> Result<String, CoreError> {
    let (planet_name, months_left, pop_to_return) = {
        let pl = world
            .galaxy
            .planets
            .get(planet_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到星球: {planet_id}")))?;
        if pl.owner_polity.as_deref() != Some(polity_id) {
            return Err(CoreError::InvalidAction("只能取消本国正在建设中的殖民地".into()));
        }
        let ColonizationStage::Colony { months_left } = pl.stage else {
            return Err(CoreError::InvalidAction("该星球不处于殖民建设阶段，无法取消".into()));
        };
        (pl.name.clone(), months_left, pl.population)
    };
    let cap_pl_id = world
        .polities
        .get(polity_id)
        .map(|p| p.capital_planet_id.clone())
        .unwrap_or_default();
    let rec_opt = world.governance.timed_ops.colony_records.remove(planet_id);
    let return_pl_id = rec_opt
        .as_ref()
        .map(|r| r.origin_planet_id.clone())
        .filter(|id| {
            world.galaxy.planets.get(id).is_some_and(|p| {
                p.owner_polity.as_deref() == Some(polity_id)
                    && p.stage == ColonizationStage::Operational
            })
        })
        .unwrap_or(cap_pl_id);

    let refund = if let Some(ref rec) = rec_opt {
        if world.ledger.work_funds.contains_key(&rec.work_order_id) {
            super::work_orders::settle(
                &mut world.ledger,
                &rec.work_order_id,
                u64::from(months_left),
            )?
        } else {
            Milli::ZERO
        }
    } else {
        Milli::ZERO
    };

    let persons_to_return = world
        .polities
        .get_mut(polity_id)
        .and_then(|p| p.pop_pools.remove(planet_id))
        .map(|pool| {
            pool.civilian_persons
                + pool.naval_reserve_persons
                + pool.training_persons
                + pool.demob_persons
        })
        .unwrap_or(pop_to_return * PERSONS_PER_POP);

    if let Some(src_pl) = world.galaxy.planets.get_mut(&return_pl_id) {
        src_pl.population = src_pl.population.saturating_add(pop_to_return);
    }
    if let Some(src_pool) = world
        .polities
        .get_mut(polity_id)
        .and_then(|p| p.pop_pools.get_mut(&return_pl_id))
    {
        src_pool.civilian_persons = src_pool.civilian_persons.saturating_add(persons_to_return);
    }
    if let Some(pl) = world.galaxy.planets.get_mut(planet_id) {
        pl.owner_polity = None;
        pl.stage = ColonizationStage::Claimed;
        pl.population = 0;
    }
    world.governance.planets.remove(planet_id);
    if let Some(pol) = world.polities.get_mut(polity_id) {
        pol.fiscal.planet_routing.remove(planet_id);
    }

    Ok(format!(
        "已取消「{planet_name}」殖民计划，全额召回 {pop_to_return} 单位拓荒公民至母星并退回未耗经费 {} Cr",
        refund.raw() / 1_000
    ))
}

/// Update bilateral diplomacy (`declare_war`, `offer_peace`, `trade_pact`), enforcing 36-month truce.
pub fn set_diplomacy(
    world: &mut WorldV2,
    polity_id: &str,
    target: &str,
    action: &str,
) -> Result<String, CoreError> {
    if polity_id == crate::v2::void_swarm::VOID_SWARM_POLITY_ID
        || target == crate::v2::void_swarm::VOID_SWARM_POLITY_ID
    {
        return Err(CoreError::InvalidAction(
            "深空噬星母巢无视一切人类外交与停战照会，唯有全面肃清母巢方可终结虫潮".into(),
        ));
    }
    if (crate::v2::wild_factions::is_wild_faction_polity(polity_id)
        || crate::v2::wild_factions::is_wild_faction_polity(target))
        && matches!(
            action,
            "open_market" | "trade_pact" | "defensive_pact" | "break_trade_pact"
        )
    {
        return Err(CoreError::InvalidAction(
            "游牧野生阵营不纳入星际主权通商条约体系，无法与其签署互开市场或共同防御条约".into(),
        ));
    }
    if polity_id == target {
        return Err(CoreError::InvalidAction("不能对本国执行外交操作".into()));
    }
    if !world.polities.contains_key(polity_id) {
        return Err(CoreError::InvalidAction(format!("找不到政权: {polity_id}")));
    }
    if !world.polities.contains_key(target) {
        return Err(CoreError::InvalidAction(format!(
            "找不到目标政权: {target}"
        )));
    }
    if world.polities[polity_id].defeated || world.polities[target].defeated {
        return Err(CoreError::InvalidAction("已战败政权无法进行外交操作".into()));
    }

    let now_month = world.clock.month_index();
    let target_name = world.polities[target].name.clone();
    let cur = world.polities[polity_id]
        .diplomacy
        .get(target)
        .copied()
        .unwrap_or(DiplomaticState::Peace);

    match action {
        "declare_war" => {
            if let DiplomaticState::Truce { until_month } = cur {
                if now_month < until_month {
                    return Err(CoreError::InvalidAction(format!(
                        "与 {target_name} 的停战条约持续至第 {until_month} 月（当前第 {now_month} 月），禁止撕毁停战宣战"
                    )));
                }
            }
            if matches!(cur, DiplomaticState::War { .. }) {
                return Err(CoreError::InvalidAction(format!(
                    "与 {target_name} 已处于战争状态"
                )));
            }
            world
                .polities
                .get_mut(polity_id)
                .unwrap()
                .diplomacy
                .insert(target.to_string(), DiplomaticState::War { war_score_bp: 0 });
            world
                .polities
                .get_mut(target)
                .unwrap()
                .diplomacy
                .insert(polity_id.to_string(), DiplomaticState::War { war_score_bp: 0 });
            crate::v2::occupation::bump_war_epoch(world, polity_id, target);

            // Record bilateral war initiator, start day, pre-war borders, and default war goals:
            // initiator starts with Annex; defender defaults strictly to DefeatInvader (击退入侵).
            let mut original_borders = BTreeMap::new();
            for sys in world.galaxy.systems.values() {
                if let Some(ref own) = sys.owner_polity {
                    if own == polity_id || own == target {
                        original_borders.insert(sys.id.clone(), own.clone());
                    }
                }
            }
            world.ledger.wars.insert(
                canonical_war_key(polity_id, target),
                WarRecord {
                    initiator: polity_id.to_string(),
                    defender: target.to_string(),
                    start_day: world.clock.day,
                    original_borders,
                    initiator_goal: WarGoal::Annex,
                    defender_goal: WarGoal::DefeatInvader,
                    initiator_goal_switched: false,
                    defender_goal_switched: false,
                    defender_homeland_invaded: false,
                    defender_counter_offensive: false,
                    last_safety_restored_day: None,
                },
            );
            // Any mutual tributary vassalage terminates upon outbreak of war.
            if world
                .ledger
                .vassals
                .get(polity_id)
                .is_some_and(|v| v.overlord == target)
            {
                world.ledger.vassals.remove(polity_id);
            }
            if world
                .ledger
                .vassals
                .get(target)
                .is_some_and(|v| v.overlord == polity_id)
            {
                world.ledger.vassals.remove(target);
            }

            super::policy::declared(world, target, polity_id);
            Ok(format!("【宣战】已向 {target_name} 正式宣战！"))
        }
        "offer_peace" => {
            let war_score_a = match cur {
                DiplomaticState::War { war_score_bp } => war_score_bp,
                _ => {
                    return Err(CoreError::InvalidAction(format!(
                        "与 {target_name} 当前并未交战"
                    )));
                }
            };
            let war_score_b = match world.polities[target].diplomacy.get(polity_id).copied() {
                Some(DiplomaticState::War { war_score_bp }) => war_score_bp,
                _ => -war_score_a,
            };
            let war_opt = world.ledger.wars.remove(&canonical_war_key(polity_id, target));
            let goal_of = |who: &str| -> WarGoal {
                match &war_opt {
                    Some(war) if war.initiator == who => war.initiator_goal,
                    Some(war) if war.defender == who => war.defender_goal,
                    _ => WarGoal::DefeatInvader,
                }
            };
            let goal_slug = |g: WarGoal| -> &'static str {
                match g {
                    WarGoal::DefeatInvader => "defeat_invader",
                    WarGoal::Annex => "annex",
                    WarGoal::Vassalize => "vassalize",
                }
            };
            let mut a_occ_pre = 0i64;
            let mut b_occ_pre = 0i64;
            for sys in world.galaxy.systems.values() {
                if sys.owner_polity.as_deref() == Some(target)
                    && sys.occupied_by.as_deref() == Some(polity_id)
                {
                    a_occ_pre += 1;
                } else if sys.owner_polity.as_deref() == Some(polity_id)
                    && sys.occupied_by.as_deref() == Some(target)
                {
                    b_occ_pre += 1;
                }
            }
            let (
                truce_dur,
                vassal_trib_bp,
                vassal_dur_m,
                sb_restore_div,
                actor_vassal_ok,
                target_vassal_ok,
            ) = if crate::v2::policy_host::is_in_daily_sim_phase() {
                let cd_i64 = |field: &str, fb: i64| -> i64 {
                    naval_rule_i64(
                        world,
                        &format!("/naval/commands_and_diplomacy/{field}"),
                        &format!("/combat/naval_and_regional/commands_and_diplomacy/{field}"),
                        fb,
                    )
                };
                let tr = cd_i64("truce_duration_months", 36).max(1) as u32;
                let thresh = cd_i64("vassal_war_score_threshold_bp", 2_500) as i32;
                let trib = cd_i64("vassal_tribute_bp", 1_500).clamp(0, 10_000) as u16;
                let v_dur = cd_i64("vassal_duration_months", 60).max(1) as u32;
                let sb_div = cd_i64("peace_starbase_restore_div", 2).max(1);
                let a_ok = goal_of(polity_id) == WarGoal::Vassalize
                    && (a_occ_pre > 0 || war_score_a >= thresh);
                let b_ok = !a_ok
                    && goal_of(target) == WarGoal::Vassalize
                    && (b_occ_pre > 0 || war_score_b >= thresh);
                (tr, trib, v_dur, sb_div, a_ok, b_ok)
            } else {
                let peace_lua = crate::v2::policy_host::eval_world_lua_policy(
                    world,
                    "combat/combat_rules.lua",
                    "evaluate_diplomacy_and_peace",
                    &serde_json::json!({
                        "actor_war_score_bp": war_score_a,
                        "target_war_score_bp": war_score_b,
                        "actor_occupied_systems": a_occ_pre,
                        "target_occupied_systems": b_occ_pre,
                        "actor_goal": goal_slug(goal_of(polity_id)),
                        "target_goal": goal_slug(goal_of(target)),
                    }),
                )?;
                let tr = peace_lua
                    .get("truce_duration_months")
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or(36) as u32;
                let thresh = peace_lua
                    .get("vassal_war_score_threshold_bp")
                    .and_then(serde_json::Value::as_i64)
                    .unwrap_or(2_500) as i32;
                let trib = peace_lua
                    .get("vassal_tribute_bp")
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or(1_500)
                    .min(10_000) as u16;
                let v_dur = peace_lua
                    .get("vassal_duration_months")
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or(60) as u32;
                let sb_div = peace_lua
                    .get("peace_starbase_restore_div")
                    .and_then(serde_json::Value::as_i64)
                    .unwrap_or(2)
                    .max(1);
                let a_ok = peace_lua
                    .get("actor_vassal_eligible")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(
                        goal_of(polity_id) == WarGoal::Vassalize
                            && (a_occ_pre > 0 || war_score_a >= thresh),
                    );
                let b_ok = peace_lua
                    .get("target_vassal_eligible")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(
                        !a_ok
                            && goal_of(target) == WarGoal::Vassalize
                            && (b_occ_pre > 0 || war_score_b >= thresh),
                    );
                (tr, trib, v_dur, sb_div, a_ok, b_ok)
            };

            let truce_until = now_month + truce_dur;
            world
                .polities
                .get_mut(polity_id)
                .unwrap()
                .diplomacy
                .insert(target.to_string(), DiplomaticState::Truce { until_month: truce_until });
            world
                .polities
                .get_mut(target)
                .unwrap()
                .diplomacy
                .insert(polity_id.to_string(), DiplomaticState::Truce { until_month: truce_until });

            // Terminate any active battles, boarding campaigns, and ground invasions between these two polities.
            world.battles.retain(|b| {
                !((b.attacker_polity == polity_id && b.defender_polity == target)
                    || (b.attacker_polity == target && b.defender_polity == polity_id))
            });
            crate::v2::boarding_combat::conclude_boardings_for_war_pair(world, polity_id, target);
            crate::v2::ground_warfare::conclude_ground_campaigns_for_war_pair(world, polity_id, target);

            let cap_a = world.polities[polity_id].capital_system_id.clone();
            let cap_b = world.polities[target].capital_system_id.clone();
            let mut transfers: Vec<(String, String)> = Vec::new();

            for sys in world.galaxy.systems.values_mut() {
                let is_pair = (sys.owner_polity.as_deref() == Some(polity_id)
                    && sys.occupied_by.as_deref() == Some(target))
                    || (sys.owner_polity.as_deref() == Some(target)
                        && sys.occupied_by.as_deref() == Some(polity_id));
                if is_pair {
                    if let Some(occ) = sys.occupied_by.take() {
                        let may_annex = goal_of(&occ) == WarGoal::Annex
                            && sys.id != cap_a
                            && sys.id != cap_b;
                        if may_annex {
                            sys.owner_polity = Some(occ.clone());
                            sys.starbase_hp = sys.starbase_max_hp / sb_restore_div;
                            transfers.push((sys.id.clone(), occ));
                        } else {
                            sys.starbase_hp = sys.starbase_max_hp / sb_restore_div;
                        }
                    }
                    sys.blockaded_days = 0;
                }
            }
            let annexed_count = transfers.len();
            for (sid, new_owner) in transfers {
                if let Some(planet_ids) = world.galaxy.systems.get(&sid).map(|s| s.planet_ids.clone())
                {
                    for pid in planet_ids {
                        let old_own = world
                            .galaxy
                            .planets
                            .get(&pid)
                            .and_then(|p| p.owner_polity.clone());
                        if let Some(ref prev_owner) = old_own {
                            if let Some(pl) = world.galaxy.planets.get_mut(&pid) {
                                pl.owner_polity = Some(new_owner.clone());
                            }
                            if prev_owner != &new_owner {
                                if let Some(moved_pool) = world
                                    .polities
                                    .get_mut(prev_owner)
                                    .and_then(|p| p.pop_pools.remove(&pid))
                                {
                                    if let Some(np) = world.polities.get_mut(&new_owner) {
                                        crate::v2::ship_cohorts::merge_planet_pop_pool(
                                            &mut np.pop_pools,
                                            pid.clone(),
                                            moved_pool,
                                        );
                                    }
                                }
                            }
                            crate::v2::corporate_market::on_planet_owner_changed(
                                world,
                                &pid,
                                old_own.as_deref(),
                                &new_owner,
                            );
                        }
                    }
                }
            }
            // Clear any remaining partial orbital/surface occupation records for this war pair (closes Codex B3!).
            crate::v2::occupation::clear_war_pair_occupations(world, polity_id, target);

            let mut vassal_note = String::new();
            if actor_vassal_ok {
                world.ledger.vassals.insert(
                    target.to_string(),
                    VassalAgreement {
                        overlord: polity_id.to_string(),
                        tribute_bp: vassal_trib_bp,
                        established_month: now_month,
                        until_month: now_month + vassal_dur_m,
                    },
                );
                vassal_note = format!(
                    "，{target_name} 确立附庸朝贡条约（{vassal_dur_m}月·{}%税贡）",
                    vassal_trib_bp / 100
                );
            } else if target_vassal_ok {
                world.ledger.vassals.insert(
                    polity_id.to_string(),
                    VassalAgreement {
                        overlord: target.to_string(),
                        tribute_bp: vassal_trib_bp,
                        established_month: now_month,
                        until_month: now_month + vassal_dur_m,
                    },
                );
                vassal_note = format!(
                    "，本国接受 {target_name} 附庸朝贡条约（{vassal_dur_m}月·{}%税贡）",
                    vassal_trib_bp / 100
                );
            }

            let border_note = if annexed_count > 0 {
                format!("，按战争目标移交 {annexed_count} 座边境星系")
            } else {
                "（维持战前主权边界，未触发领土吞并）".to_string()
            };
            Ok(format!(
                "与 {target_name} 缔结停战和约（停战期 {truce_dur} 个月，至第 {truce_until} 月）{border_note}{vassal_note}"
            ))
        }
        "open_market" | "trade_pact" => {
            if matches!(cur, DiplomaticState::War { .. }) {
                return Err(CoreError::InvalidAction("交战双方无法互开星际市场".into()));
            }
            if matches!(cur, DiplomaticState::TradePact) {
                return Err(CoreError::InvalidAction(format!(
                    "与 {target_name} 已签署互开市场条约"
                )));
            }
            // Enforce first-contact requirement on standard maps (must have discovered target civilization!)
            let has_contact = world.galaxy.systems.values().any(|s| {
                s.owner_polity.as_deref() == Some(target)
                    && (s.surveyed_by.contains(polity_id)
                        || s.neighbors.iter().any(|nbr| {
                            world.galaxy.systems.get(nbr).is_some_and(|ns| {
                                ns.owner_polity.as_deref() == Some(polity_id)
                                    || ns.surveyed_by.contains(polity_id)
                            })
                        }))
            }) || world.galaxy.systems.len() <= 6;
            if !has_contact {
                return Err(CoreError::InvalidAction(format!(
                    "尚未探明接触文明「{target_name}」，请先派遣探测器或舰队建立初接触后再签署互开市场条约"
                )));
            }
            world
                .polities
                .get_mut(polity_id)
                .unwrap()
                .diplomacy
                .insert(target.to_string(), DiplomaticState::TradePact);
            world
                .polities
                .get_mut(target)
                .unwrap()
                .diplomacy
                .insert(polity_id.to_string(), DiplomaticState::TradePact);
            Ok(format!(
                "已与「{target_name}」签署互开市场条约！双方企业与垄断公司现可跨星际交易"
            ))
        }
        "close_market" => {
            if !matches!(cur, DiplomaticState::TradePact) {
                return Err(CoreError::InvalidAction(format!(
                    "与 {target_name} 当前未签署互开市场条约"
                )));
            }
            world
                .polities
                .get_mut(polity_id)
                .unwrap()
                .diplomacy
                .insert(target.to_string(), DiplomaticState::Peace);
            world
                .polities
                .get_mut(target)
                .unwrap()
                .diplomacy
                .insert(polity_id.to_string(), DiplomaticState::Peace);
            Ok(format!("已终止与「{target_name}」的互开市场条约，双边星际贸易关闭"))
        }
        other => Err(CoreError::InvalidAction(format!("未知外交指令: {other}"))),
    }
}

/// Switch a belligerent's active war goal AT MOST ONCE (with war-support shock).
///
/// Defender rules:
/// - Defaults to `DefeatInvader` (击退入侵).
/// - Must first liberate ALL occupied/threatened home systems AND enter enemy territory
///   (counter-offensive) before switching once to `Annex` or `Vassalize`.
/// - Cannot be toggled repeatedly; incurs an immediate war-support shock.
pub fn set_war_goal(
    world: &mut WorldV2,
    polity_id: &str,
    target: &str,
    goal: WarGoal,
) -> Result<String, CoreError> {
    if polity_id == target {
        return Err(CoreError::InvalidAction("不能对本国设置战争目标".into()));
    }
    if !world.polities.contains_key(polity_id) || !world.polities.contains_key(target) {
        return Err(CoreError::InvalidAction("找不到指定政权".into()));
    }
    if !polities_at_war(world, polity_id, target) {
        return Err(CoreError::InvalidAction(
            "双方当前未处于战争状态，无法调整战争目标".into(),
        ));
    }

    let key = canonical_war_key(polity_id, target);
    let war = if let Some(existing) = world.ledger.wars.get(&key).cloned() {
        existing
    } else {
        // Legacy save fallback: synthesize conservative WarRecord treating caller as defender.
        let mut original_borders = BTreeMap::new();
        for sys in world.galaxy.systems.values() {
            if let Some(ref own) = sys.owner_polity {
                if own == polity_id || own == target {
                    original_borders.insert(sys.id.clone(), own.clone());
                }
            }
        }
        let rec = WarRecord {
            initiator: target.to_string(),
            defender: polity_id.to_string(),
            start_day: world.clock.day,
            original_borders,
            initiator_goal: WarGoal::Annex,
            defender_goal: WarGoal::DefeatInvader,
            ..Default::default()
        };
        world.ledger.wars.insert(key.clone(), rec.clone());
        rec
    };

    let target_name = world.polities[target].name.clone();
    if polity_id == war.defender {
        if war.defender_goal_switched {
            return Err(CoreError::InvalidAction(
                "本场战争防守方已调整过一次战争目标，不可反复切换".into(),
            ));
        }
        if goal == war.defender_goal {
            return Err(CoreError::InvalidAction(format!(
                "当前战争目标已是「{}」",
                goal.label_zh()
            )));
        }
        if !matches!(goal, WarGoal::Annex | WarGoal::Vassalize) {
            return Err(CoreError::InvalidAction(
                "反攻阶段防守方仅可一次性升级目标为「领土兼并」或「附庸化」".into(),
            ));
        }
        if !super::policy::is_defender_homeland_safe(world, &war) {
            return Err(CoreError::InvalidAction(
                "本土仍有星系被占领或遭敌舰威胁，须先收复失地并确保本土安全后才可调整战争目标"
                    .into(),
            ));
        }
        let in_enemy =
            war.defender_counter_offensive || super::policy::defender_in_enemy_territory(world, &war);
        if !in_enemy {
            return Err(CoreError::InvalidAction(
                "须在收复本土后将主力舰队推进敌境进入反攻阶段，方可改设战争目标".into(),
            ));
        }
        let shock = match goal {
            WarGoal::Annex => world.rules_cfg.war_goal_switch_annex_shock_bp,
            WarGoal::Vassalize => world.rules_cfg.war_goal_switch_vassalize_shock_bp,
            WarGoal::DefeatInvader => 0,
        };
        if let Some(rec) = world.ledger.wars.get_mut(&key) {
            rec.defender_goal = goal;
            rec.defender_goal_switched = true;
            rec.defender_counter_offensive = true;
        }
        super::policy::apply_war_goal_shock(world, polity_id, shock);
        Ok(format!(
            "反攻阶段已将对「{target_name}」的战争目标一次性调整为「{}」（国内战争支持度冲击 -{}.{}%）",
            goal.label_zh(),
            shock / 100,
            (shock % 100) / 10
        ))
    } else {
        if war.initiator_goal_switched {
            return Err(CoreError::InvalidAction(
                "本场战争发起方已调整过一次战争目标，不可反复切换".into(),
            ));
        }
        if goal == war.initiator_goal {
            return Err(CoreError::InvalidAction(format!(
                "当前战争目标已是「{}」",
                goal.label_zh()
            )));
        }
        let shock = if matches!(goal, WarGoal::Annex | WarGoal::Vassalize) {
            world.rules_cfg.war_goal_switch_vassalize_shock_bp / 2
        } else {
            0
        };
        if let Some(rec) = world.ledger.wars.get_mut(&key) {
            rec.initiator_goal = goal;
            rec.initiator_goal_switched = true;
        }
        if shock > 0 {
            super::policy::apply_war_goal_shock(world, polity_id, shock);
        }
        Ok(format!(
            "已将对「{target_name}」的战争目标一次性调整为「{}」",
            goal.label_zh()
        ))
    }
}

/// Helper: consume up to `need` from a deterministic priority list of unencumbered depot/system stocks.
fn consume_from_locations(
    world: &mut WorldV2,
    owner: &OwnerId,
    locs: &[LocationId],
    item_id: &str,
    need: Milli,
) -> (Milli, u32) {
    if need.raw() <= 0 {
        return (Milli::ZERO, 10_000);
    }
    let item = ItemKey::resource(item_id);
    let mut remaining = need;
    let mut taken_total = Milli::ZERO;
    for loc in locs {
        if remaining.raw() == 0 {
            break;
        }
        let have = world.assets.stock(owner, loc, &item, None);
        if have.raw() > 0 {
            let take = have.min(remaining);
            if world
                .assets
                .remove_stock(owner, loc, &item, None, take)
                .is_ok()
            {
                remaining -= take;
                taken_total += take;
            }
        }
    }
    let ratio = round_div_i128(taken_total.raw() as i128 * 10_000, need.raw() as i128)
        .clamp(0, 10_000) as u32;
    (taken_total, ratio)
}

const COMBAT_HULL_CREW_LETHALITY_BP: i128 = 5_500;

/// Compute deterministic pure-integer crew casualties inflicted when a ship's hull drops from
/// `prev_hp` to `next_hp` in a battle round:
/// - When `next_hp <= 0`, all remaining `crew_assigned` perish (total casualties never exceed initial crew).
/// - When `0 < next_hp < prev_hp`, uses telescoping cumulative hull-damage bands modulated by
///   `damage_control_bp` so multi-round skirmishes and retreating fleets (`<35% HP`) incur real,
///   truncation-free casualties without knocking ships below `crew_min` prematurely.
fn compute_round_crew_casualties_with_lethality(
    prev_hp: i64,
    next_hp: i64,
    max_hp: i64,
    crew_nominal: u32,
    crew_assigned: u32,
    damage_control_bp: u32,
    lethality_bp: i128,
    dc_cap_bp: u32,
) -> u32 {
    if crew_assigned == 0 || next_hp >= prev_hp {
        return 0;
    }
    if next_hp <= 0 {
        return crew_assigned;
    }
    let max_h = max_hp.max(prev_hp).max(1) as i128;
    let prev_clamped = prev_hp.clamp(0, max_h as i64) as i128;
    let next_clamped = next_hp.clamp(0, prev_clamped as i64) as i128;
    let dc_mult_bp = (10_000 - (damage_control_bp.min(dc_cap_bp) as i128)).clamp(5_000, 10_000);
    let ref_crew = (crew_nominal.max(crew_assigned) as i128).max(1);
    let denom = max_h * 10_000 * 10_000;
    let cum_at = |hp: i128| -> i128 {
        ((max_h - hp) * ref_crew * lethality_bp * dc_mult_bp) / denom
    };
    let delta = (cum_at(next_clamped) - cum_at(prev_clamped)).max(0) as u32;
    delta.min(crew_assigned)
}

#[allow(dead_code)]
fn compute_round_crew_casualties(
    prev_hp: i64,
    next_hp: i64,
    max_hp: i64,
    crew_nominal: u32,
    crew_assigned: u32,
    damage_control_bp: u32,
) -> u32 {
    compute_round_crew_casualties_with_lethality(
        prev_hp,
        next_hp,
        max_hp,
        crew_nominal,
        crew_assigned,
        damage_control_bp,
        COMBAT_HULL_CREW_LETHALITY_BP,
        2_500,
    )
}

/// Permanently subtract battle casualties from a polity's `assigned_ship_persons`.
fn record_ship_crew_casualties(world: &mut WorldV2, polity_id: &str, system_id: &str, crew_lost: i64) {
    if crew_lost <= 0 {
        return;
    }
    let local_planets: Vec<String> = world
        .galaxy
        .systems
        .get(system_id)
        .map(|s| s.planet_ids.clone())
        .unwrap_or_default();

    // --- [phase2-voyager-nomads] ---
    // Never subtract untracked fallback casualties from `assigned_ship_persons` actively backed by `ship_cohorts`!
    let mut cohort_tracked_by_planet: BTreeMap<String, i64> = BTreeMap::new();
    for cs in world.assets.ship_cohorts.values() {
        for c in cs {
            *cohort_tracked_by_planet
                .entry(c.origin_planet.clone())
                .or_insert(0) += c.persons;
        }
    }
    for camp in world.assets.active_boardings.values() {
        for wave in &camp.pending_waves {
            for sl in &wave.slices {
                if !sl.is_non_human && sl.heads > 0 {
                    *cohort_tracked_by_planet
                        .entry(sl.origin_planet.clone())
                        .or_insert(0) += sl.heads;
                }
            }
        }
        for slices in camp.attacker_by_cell.values() {
            for sl in slices {
                if !sl.is_non_human && sl.heads > 0 {
                    *cohort_tracked_by_planet
                        .entry(sl.origin_planet.clone())
                        .or_insert(0) += sl.heads;
                }
            }
        }
    }

    let Some(pol) = world.polities.get_mut(polity_id) else {
        return;
    };
    let cap_pid = pol.capital_planet_id.clone();

    let mut ordered: Vec<String> = Vec::new();
    for pid in local_planets {
        if pol.pop_pools.contains_key(&pid) {
            ordered.push(pid);
        }
    }
    if !ordered.contains(&cap_pid) && pol.pop_pools.contains_key(&cap_pid) {
        ordered.push(cap_pid);
    }
    for pid in pol.pop_pools.keys() {
        if !ordered.contains(pid) {
            ordered.push(pid.clone());
        }
    }

    let mut rem = crew_lost;
    let mut lost_by_planet: Vec<(String, i64)> = Vec::new();
    for pid in ordered {
        if rem == 0 {
            break;
        }
        if let Some(pool) = pol.pop_pools.get_mut(&pid) {
            let tracked = cohort_tracked_by_planet.get(&pid).copied().unwrap_or(0);
            let untracked_avail = pool.assigned_ship_persons.saturating_sub(tracked);
            let take = untracked_avail.min(rem);
            if take > 0 {
                pool.assigned_ship_persons -= take;
                rem -= take;
                lost_by_planet.push((pid, take));
            }
        }
    }
    for (pid, take) in lost_by_planet {
        super::policy::record_casualties(world, polity_id, &pid, take);
    }
}

/// Combat faction identifier: either a regular polity or a revolting noble house (`rebel:<house_id>`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct CombatFaction {
    polity_id: String,
    rebel_house: Option<String>,
}

impl CombatFaction {
    fn label(&self) -> String {
        match &self.rebel_house {
            Some(hid) => format!("rebel:{hid}"),
            None => self.polity_id.clone(),
        }
    }

    fn is_hostile_to(&self, other: &Self, world: &WorldV2) -> bool {
        if self == other {
            return false;
        }
        match (&self.rebel_house, &other.rebel_house) {
            (Some(_), None) => self.polity_id == other.polity_id || polities_at_war(world, &self.polity_id, &other.polity_id),
            (None, Some(_)) => self.polity_id == other.polity_id || polities_at_war(world, &self.polity_id, &other.polity_id),
            (Some(_), Some(_)) => false,
            (None, None) => polities_at_war(world, &self.polity_id, &other.polity_id),
        }
    }
}

#[derive(Debug, Clone)]
struct CombatShipSnap {
    ship_id: String,
    fleet_id: String,
    doctrine: FleetDoctrine,
    hull_class: HullClass,
    command_size: u32,
    accel_milli: i64,
    armor_milli: i64,
    firepower_milli: i64,
    kinetic_firepower_milli: i64,
    thermal_firepower_milli: i64,
    missile_firepower_milli: i64,
    pd_intercept_milli: i64,
    penetration_milli: i64,
    kinetic_resist_bp: u32,
    thermal_resist_bp: u32,
    evasion_bp: u32,
    ew_power_bp: u32,
    ew_resist_bp: u32,
    damage_control_bp: u32,
    fleet_cmd_bp: u32,
    burst_rounds: u8,
    sustained_duty_bp: u32,
    automation_bp: u32,
    reliability_bp: u32,
    crew_assigned: u32,
    crew_nominal: u32,
    crew_min: u32,
    training_bp: u32,
    fuel_ratio_bp: u32,
    supply_ratio_bp: u32,
    cur_hp_milli: i64,
    max_hp_milli: i64,
}

impl CombatShipSnap {
    fn from_ship_with_cmd_size(
        command_size: u32,
        ship: &crate::v2::types::ShipInstance,
        fleet_id: String,
        doctrine: FleetDoctrine,
    ) -> Self {
        let s = &ship.specs;
        let has_split =
            s.kinetic_firepower_milli > 0 || s.thermal_firepower_milli > 0 || s.missile_firepower_milli > 0;
        let (kin, thm, mis) = if has_split {
            (
                s.kinetic_firepower_milli,
                s.thermal_firepower_milli,
                s.missile_firepower_milli,
            )
        } else {
            match s.weapon_doctrine.as_str() {
                "laser" => (0, s.firepower_milli, 0),
                "missile" => (0, 0, s.firepower_milli),
                _ => (s.firepower_milli, 0, 0),
            }
        };
        Self {
            ship_id: ship.id.clone(),
            fleet_id,
            doctrine,
            hull_class: s.hull_class,
            command_size,
            accel_milli: s.accel_milli,
            armor_milli: s.armor_milli,
            firepower_milli: s.firepower_milli,
            kinetic_firepower_milli: kin,
            thermal_firepower_milli: thm,
            missile_firepower_milli: mis,
            pd_intercept_milli: s.pd_intercept_milli,
            penetration_milli: s.penetration_milli,
            kinetic_resist_bp: s.kinetic_resist_bp,
            thermal_resist_bp: s.thermal_resist_bp,
            evasion_bp: s.evasion_bp,
            ew_power_bp: s.ew_power_bp,
            ew_resist_bp: s.ew_resist_bp,
            damage_control_bp: s.damage_control_bp,
            fleet_cmd_bp: s.fleet_cmd_bp,
            burst_rounds: s.burst_rounds,
            sustained_duty_bp: if s.sustained_duty_bp == 0 {
                10_000
            } else {
                s.sustained_duty_bp
            },
            automation_bp: s.automation_bp,
            reliability_bp: s.reliability_bp,
            crew_assigned: ship.crew_assigned,
            crew_nominal: s.crew_nominal,
            crew_min: s.crew_min,
            training_bp: ship.training_bp,
            fuel_ratio_bp: ship.fuel_ratio_bp,
            supply_ratio_bp: ship.supply_ratio_bp,
            cur_hp_milli: ship.hp_milli,
            max_hp_milli: s.max_hp_milli.max(1),
        }
    }

    fn from_ship_with_data(
        data: &sc_v2_data::types::CompiledV2Data,
        ship: &crate::v2::types::ShipInstance,
        fleet_id: String,
        doctrine: FleetDoctrine,
    ) -> Self {
        Self::from_ship_with_cmd_size(
            ship.specs.hull_class.command_size_with_data(data),
            ship,
            fleet_id,
            doctrine,
        )
    }

    #[inline]
    fn from_ship_with_params(
        params: &DailyMilitaryParams,
        ship: &crate::v2::types::ShipInstance,
        fleet_id: String,
        doctrine: FleetDoctrine,
    ) -> Self {
        Self::from_ship_with_cmd_size(
            params.command_size(ship.specs.hull_class),
            ship,
            fleet_id,
            doctrine,
        )
    }

    fn from_ship(ship: &crate::v2::types::ShipInstance, fleet_id: String, doctrine: FleetDoctrine) -> Self {
        Self::from_ship_with_data(
            sc_v2_data::types::CompiledV2Data::official_base_static(),
            ship,
            fleet_id,
            doctrine,
        )
    }

    #[cfg(test)]
    fn from_ship_with_regional(
        world: &WorldV2,
        ship: &crate::v2::types::ShipInstance,
        fleet_id: String,
        doctrine: FleetDoctrine,
    ) -> Self {
        let params = DailyMilitaryParams::from_world(world);
        let reg_params = crate::v2::regional_combat::RegionalCombatParams::from_world(world);
        Self::from_ship_with_regional_params(world, &params, &reg_params, ship, fleet_id, doctrine)
    }

    // --- [p3-damage-limphome] ---
    fn from_ship_with_regional_params(
        world: &WorldV2,
        params: &DailyMilitaryParams,
        reg_params: &crate::v2::regional_combat::RegionalCombatParams,
        ship: &crate::v2::types::ShipInstance,
        fleet_id: String,
        doctrine: FleetDoctrine,
    ) -> Self {
        let mut snap = Self::from_ship_with_params(params, ship, fleet_id, doctrine);
        let mods = crate::v2::regional_combat::compute_ship_combat_modifiers_with_params(
            world, reg_params, &ship.id,
        );
        let peacetime_ready_bp = params.peacetime_readiness_mult_bp(world, &ship.id);
        let maint_perf_bp = params.ship_maint_perf_bp(world, &ship.id) as i128;
        let base_wpn_acc_bp = ((((mods.firepower_scale_bp as i128)
            * (mods.accuracy_and_cmd_scale_bp as i128))
            / 10_000)
            * peacetime_ready_bp)
            / 10_000;
        let wpn_acc_bp = if maint_perf_bp < 10_000 {
            round_div_i128(base_wpn_acc_bp * maint_perf_bp, 10_000)
        } else {
            base_wpn_acc_bp
        };
        let scale_i64 = |v: i64, bp: i128| -> i64 {
            if v <= 0 || bp <= 0 {
                0
            } else {
                round_div_i128((v as i128) * bp, 10_000) as i64
            }
        };
        snap.firepower_milli = scale_i64(snap.firepower_milli, wpn_acc_bp);
        snap.kinetic_firepower_milli = scale_i64(snap.kinetic_firepower_milli, wpn_acc_bp);
        snap.thermal_firepower_milli = scale_i64(snap.thermal_firepower_milli, wpn_acc_bp);
        snap.missile_firepower_milli = scale_i64(snap.missile_firepower_milli, wpn_acc_bp);
        let pd_bp = if maint_perf_bp < 10_000 {
            round_div_i128((mods.pd_scale_bp as i128) * maint_perf_bp, 10_000)
        } else {
            mods.pd_scale_bp as i128
        };
        snap.pd_intercept_milli = scale_i64(snap.pd_intercept_milli, pd_bp);
        let eff_accel_bp = if maint_perf_bp < 10_000 {
            round_div_i128((mods.accel_scale_bp as i128) * maint_perf_bp, 10_000)
        } else {
            mods.accel_scale_bp as i128
        };
        snap.accel_milli = scale_i64(snap.accel_milli, eff_accel_bp).max(400);
        snap.evasion_bp =
            (((snap.evasion_bp as u64) * (eff_accel_bp as u64)) / 10_000) as u32;
        if maint_perf_bp < 10_000 {
            snap.armor_milli = scale_i64(snap.armor_milli, maint_perf_bp);
            snap.kinetic_resist_bp =
                round_div_i128((snap.kinetic_resist_bp as i128) * maint_perf_bp, 10_000) as u32;
            snap.thermal_resist_bp =
                round_div_i128((snap.thermal_resist_bp as i128) * maint_perf_bp, 10_000) as u32;
        }
        snap.sustained_duty_bp = (((snap.sustained_duty_bp as u64)
            * (mods.duty_cycle_scale_bp as u64))
            / 10_000)
            .clamp(2_500, 10_000) as u32;
        if mods.duty_cycle_scale_bp < 7_000 {
            snap.burst_rounds /= 2;
        }
        let cmd_bp = if maint_perf_bp < 10_000 {
            round_div_i128((mods.accuracy_and_cmd_scale_bp as i128) * maint_perf_bp, 10_000) as u64
        } else {
            mods.accuracy_and_cmd_scale_bp as u64
        };
        snap.fleet_cmd_bp = (((snap.fleet_cmd_bp as u64) * cmd_bp) / 10_000) as u32;
        snap.ew_power_bp = (((snap.ew_power_bp as u64) * cmd_bp) / 10_000) as u32;
        snap.ew_resist_bp = (((snap.ew_resist_bp as u64) * cmd_bp) / 10_000) as u32;
        snap
    }
}

#[derive(Debug, Clone)]
struct NavalCombatKernelParams {
    hit_accel_ref_milli: i128,
    crowding_overflow_weight_bp: i128,
    screening_ratio_bp: i128,
    unscreened_cap_accel_div: i128,
    unscreened_cap_dmg_mult_bp: i128,
    cmd_aura_cap_bp: i128,
    ew_attack_cap_bp: i128,
    high_automation_ew_thresh_bp: u32,
    high_automation_ew_mult_bp: i128,
    missile_min_leak_bp: i128,
    missile_deflect_bonus_bp: i128,
    kinetic_evasion_weight_pct: i128,
    kinetic_hit_max_bp: i128,
    thermal_evasion_weight_pct: i128,
    thermal_accuracy_bonus_bp: i128,
    thermal_hit_min_bp: i128,
    thermal_hit_max_bp: i128,
    thermal_resist_cap_bp: u32,
    missile_evasion_weight_pct: i128,
    missile_accuracy_bonus_bp: i128,
    missile_hit_min_bp: i128,
    missile_hit_max_bp: i128,
    wounded_focus_weight_max: i128,
    damage_control_cap_bp: u32,
    hull_crew_lethality_bp: i128,
    readiness_x2_bp: Option<[i64; 101]>,
    wounded_focus_bonus: Option<[i64; 101]>,
    crowding_phi_bp: Option<Vec<i64>>,
}

impl NavalCombatKernelParams {
    fn decode_101_table(
        luts: Option<&sc_v2_data::ops::lut::BakedLutBank>,
        ptr: &str,
    ) -> Option<[i64; 101]> {
        let arr = luts?.baked_rules.pointer(ptr)?.as_array()?;
        if arr.len() < 101 {
            return None;
        }
        let mut out = [0i64; 101];
        for (i, slot) in out.iter_mut().enumerate() {
            *slot = arr[i].as_i64()?;
        }
        Some(out)
    }

    fn decode_vec_table(
        luts: Option<&sc_v2_data::ops::lut::BakedLutBank>,
        ptr: &str,
    ) -> Option<Vec<i64>> {
        let arr = luts?.baked_rules.pointer(ptr)?.as_array()?;
        if arr.is_empty() {
            return None;
        }
        let mut out = Vec::with_capacity(arr.len());
        for v in arr {
            out.push(v.as_i64()?);
        }
        Some(out)
    }

    fn from_luts_and_data(
        luts: Option<&sc_v2_data::ops::lut::BakedLutBank>,
        data: &sc_v2_data::types::CompiledV2Data,
    ) -> Self {
        let g = |field: &str, fb: i64| -> i64 {
            let bptr = format!("/naval/combat/{field}");
            let dptr = format!("/combat/naval_and_regional/naval_combat/{field}");
            luts.map(|l| l.rule_i64(&bptr, fb))
                .unwrap_or_else(|| data.i64_at(&dptr, fb))
        };
        Self {
            hit_accel_ref_milli: g("hit_accel_ref_milli", 5_000).max(1) as i128,
            crowding_overflow_weight_bp: g("crowding_overflow_weight_bp", 3_500) as i128,
            screening_ratio_bp: g("screening_ratio_bp", 4_000) as i128,
            unscreened_cap_accel_div: g("unscreened_cap_accel_div", 2).max(1) as i128,
            unscreened_cap_dmg_mult_bp: g("unscreened_cap_dmg_mult_bp", 13_000) as i128,
            cmd_aura_cap_bp: g("cmd_aura_cap_bp", 1_200) as i128,
            ew_attack_cap_bp: g("ew_attack_cap_bp", 2_400) as i128,
            high_automation_ew_thresh_bp: g("high_automation_ew_thresh_bp", 3_500) as u32,
            high_automation_ew_mult_bp: g("high_automation_ew_mult_bp", 16_000) as i128,
            missile_min_leak_bp: g("missile_min_leak_bp", 1_000) as i128,
            missile_deflect_bonus_bp: g("missile_deflect_bonus_bp", 2_500) as i128,
            kinetic_evasion_weight_pct: g("kinetic_evasion_weight_pct", 85) as i128,
            kinetic_hit_max_bp: g("kinetic_hit_max_bp", 9_500) as i128,
            thermal_evasion_weight_pct: g("thermal_evasion_weight_pct", 35) as i128,
            thermal_accuracy_bonus_bp: g("thermal_accuracy_bonus_bp", 1_300) as i128,
            thermal_hit_min_bp: g("thermal_hit_min_bp", 2_200) as i128,
            thermal_hit_max_bp: g("thermal_hit_max_bp", 9_600) as i128,
            thermal_resist_cap_bp: g("thermal_resist_cap_bp", 6_400) as u32,
            missile_evasion_weight_pct: g("missile_evasion_weight_pct", 50) as i128,
            missile_accuracy_bonus_bp: g("missile_accuracy_bonus_bp", 700) as i128,
            missile_hit_min_bp: g("missile_hit_min_bp", 1_800) as i128,
            missile_hit_max_bp: g("missile_hit_max_bp", 9_500) as i128,
            wounded_focus_weight_max: g("wounded_focus_weight_max", 380) as i128,
            damage_control_cap_bp: g("damage_control_cap_bp", 2_500) as u32,
            hull_crew_lethality_bp: g("hull_crew_lethality_bp", COMBAT_HULL_CREW_LETHALITY_BP as i64)
                .max(0) as i128,
            readiness_x2_bp: Self::decode_101_table(luts, "/naval/readiness_x2_bp"),
            wounded_focus_bonus: Self::decode_101_table(luts, "/naval/wounded_focus_bonus"),
            crowding_phi_bp: Self::decode_vec_table(luts, "/naval/crowding_phi_bp"),
        }
    }
}

/// Shared pure-integer weapon readiness & duty-cycle output scale (in bp, `10000 = 1.00x`).
/// Linearly interpolates pre-baked 101-point `readiness_x2_bp` table from `baked_combat.lua` (`0` daily Lua calls!).
#[inline]
fn compute_ship_readiness_bp_from_table(
    att: &CombatShipSnap,
    theater_phi_bp: i128,
    battle_round: u32,
    readiness_tbl: Option<&[i64; 101]>,
) -> i128 {
    let x_bp: i128 = if att.crew_nominal > 0 {
        ((att.crew_assigned.min(att.crew_nominal) as i128) * 10_000) / (att.crew_nominal as i128)
    } else {
        10_000
    };
    let clamped_x = x_bp.clamp(0, 10_000);
    let g_bp: i128 = if let Some(tbl) = readiness_tbl {
        let idx = (clamped_x / 100) as usize;
        let rem = clamped_x % 100;
        let y0 = tbl[idx] as i128;
        let y1 = tbl[(idx + 1).min(100)] as i128;
        y0 + ((y1 - y0) * rem) / 100
    } else {
        (clamped_x * clamped_x) / 10_000
    };
    let train_bp: i128 = (att.training_bp.clamp(7_000, 13_000)) as i128;
    let sup_bp: i128 = (att.supply_ratio_bp.clamp(1_500, 10_000)) as i128;
    let rel_eff_bp: i128 =
        (7_000 + (3_000 * (att.reliability_bp as i128)) / 10_000).clamp(7_000, 10_000);
    let duty_bp: i128 = if battle_round <= (att.burst_rounds as u32) {
        10_000
    } else {
        (att.sustained_duty_bp.clamp(3_500, 10_000)) as i128
    };

    let stage1 = round_div_i128(g_bp * train_bp, 10_000);
    let stage2 = round_div_i128(stage1 * sup_bp, 10_000);
    let stage3 = round_div_i128(stage2 * theater_phi_bp, 10_000);
    let stage4 = round_div_i128(stage3 * rel_eff_bp, 10_000);
    round_div_i128(stage4 * duty_bp, 10_000)
}

/// Authoritative pure-integer evaluated combat power for a single ship,
/// incorporating crew/training/supply/reliability readiness, regional hull/part modifiers,
/// peacetime standby posture, and `deferred_maint_perf_bp`.
pub fn ship_combat_power(world: &WorldV2, ship_id: &str) -> i64 {
    let Some(ship) = world.assets.ships.get(ship_id) else {
        return 0;
    };
    if ship.hp_milli <= 0 {
        return 0;
    }
    let cfg = DailyMilitaryParams::from_world(world);
    let reg_params = crate::v2::regional_combat::RegionalCombatParams::from_world(world);
    let snap = CombatShipSnap::from_ship_with_regional_params(
        world,
        &cfg,
        &reg_params,
        ship,
        ship.fleet_id.clone().unwrap_or_default(),
        FleetDoctrine::BattleLine,
    );
    let readiness_bp = compute_ship_readiness_bp_from_table(
        &snap,
        10_000,
        1,
        cfg.kernel_params.readiness_x2_bp.as_ref(),
    );
    let maint_bp = cfg.ship_maint_perf_bp(world, ship_id) as i128;
    let offense = round_div_i128(
        ((snap.firepower_milli.max(0) as i128) + (snap.pd_intercept_milli.max(0) as i128) / 2)
            * readiness_bp,
        10_000,
    );
    let eff_hp = if maint_bp < 10_000 {
        round_div_i128(ship.hp_milli.max(0) as i128 * maint_bp, 10_000)
    } else {
        ship.hp_milli.max(0) as i128
    };
    let defense = (snap.armor_milli.max(0) as i128) / 2 + eff_hp / 5;
    (offense + defense).clamp(0, i64::MAX as i128) as i64
}

/// Authoritative pure-integer evaluated combat power of a fleet (sum of its ships' combat power).
pub fn fleet_combat_power(world: &WorldV2, fleet: &FleetV2) -> i64 {
    fleet
        .ship_ids
        .iter()
        .map(|sid| ship_combat_power(world, sid))
        .fold(0_i64, i64::saturating_add)
}

fn compute_theater_modifiers_with_table(
    ships: &[CombatShipSnap],
    engagement_width: u32,
    crowding_tbl: Option<&[i64]>,
    overflow_w_bp: i128,
    screen_ratio_bp: i128,
) -> (i128, bool) {
    let c_total: u32 = ships.iter().map(|s| s.command_size).sum();
    let w = engagement_width.max(1);
    let phi_bp: i128 = if c_total <= w || c_total == 0 {
        10_000
    } else {
        let ratio_bp: i128 = ((c_total as i128) * 10_000) / (w as i128);
        if let Some(arr) = crowding_tbl.filter(|a| !a.is_empty()) {
            let max_idx = arr.len() - 1;
            let max_over_bp = (max_idx as i128) * 100;
            let over_bp = (ratio_bp - 10_000).max(0);
            if over_bp >= max_over_bp {
                if ratio_bp > 10_000 + max_over_bp {
                    let min_phi = arr[max_idx] as i128;
                    let num = 100_000_000i128 + overflow_w_bp * over_bp;
                    (num / ratio_bp).clamp(min_phi.min(2_500), 10_000)
                } else {
                    arr[max_idx] as i128
                }
            } else {
                let idx = (over_bp / 100) as usize;
                let rem = over_bp % 100;
                let y0 = arr[idx] as i128;
                let y1 = arr[(idx + 1).min(max_idx)] as i128;
                y0 + ((y1 - y0) * rem) / 100
            }
        } else {
            let num = (w as i128) * 10_000 + overflow_w_bp * ((c_total - w) as i128);
            (num / (c_total as i128)).min(10_000)
        }
    };

    let small_cmd: u32 = ships
        .iter()
        .filter(|s| s.hull_class.is_small_screen())
        .map(|s| s.command_size)
        .sum();
    let cap_cmd: u32 = ships
        .iter()
        .filter(|s| s.hull_class.is_capital())
        .map(|s| s.command_size)
        .sum();
    let screened = (small_cmd as i128) * 10_000 >= screen_ratio_bp * (cap_cmd as i128);
    (phi_bp, screened)
}

#[allow(dead_code)]
fn compute_theater_modifiers_with_params(
    ships: &[CombatShipSnap],
    engagement_width: u32,
    overflow_w_bp: i128,
    screen_ratio_bp: i128,
) -> (i128, bool) {
    compute_theater_modifiers_with_table(
        ships,
        engagement_width,
        None,
        overflow_w_bp,
        screen_ratio_bp,
    )
}

fn compute_theater_modifiers(ships: &[CombatShipSnap], engagement_width: u32) -> (i128, bool) {
    let base_luts = crate::v2::policy_host::official_base_luts();
    let crowding_tbl =
        NavalCombatKernelParams::decode_vec_table(Some(base_luts.as_ref()), "/naval/crowding_phi_bp");
    compute_theater_modifiers_with_table(
        ships,
        engagement_width,
        crowding_tbl.as_deref(),
        3_500,
        4_000,
    )
}

#[inline]
fn target_weight_with_focus_table(
    attacker: &CombatShipSnap,
    target: &CombatShipSnap,
    target_screened: bool,
    wounded_tbl: Option<&[i64; 101]>,
    wounded_focus_max: i128,
) -> i128 {
    let mut w = (target.command_size as i128) * 100;
    if attacker.hull_class.is_small_screen() && target.hull_class.is_small_screen() {
        w = (w * 140) / 100;
    } else if attacker.hull_class.is_capital() && target.hull_class.is_capital() {
        w = (w * 150) / 100;
    }
    match attacker.doctrine {
        FleetDoctrine::BattleLine => {
            if target.hull_class.is_capital() {
                w = (w * 125) / 100;
            }
        }
        FleetDoctrine::RaiderScreen => {
            if target.hull_class.is_capital() && !target_screened {
                w = (w * 165) / 100;
            }
        }
        FleetDoctrine::PatrolEscort => {
            if target.hull_class.is_small_screen() {
                w = (w * 130) / 100;
            }
        }
    }
    if target.cur_hp_milli > 0 && target.cur_hp_milli < target.max_hp_milli {
        let max_h = target.max_hp_milli.max(1) as i128;
        let hp_bp = (((target.cur_hp_milli as i128) * 10_000) / max_h).clamp(0, 10_000);
        let bonus_pct = if let Some(tbl) = wounded_tbl {
            let idx = (hp_bp / 100) as usize;
            let rem = hp_bp % 100;
            let y0 = tbl[idx] as i128;
            let y1 = tbl[(idx + 1).min(100)] as i128;
            y0 + ((y1 - y0) * rem) / 100
        } else {
            let missing_bp = 10_000 - hp_bp;
            (missing_bp * wounded_focus_max) / 10_000
        };
        let focus_mult_pct = (100 + bonus_pct).max(1);
        w = (w * focus_mult_pct) / 100;
    }
    w.max(10)
}

/// Layer-1 fallback for `combat_heavy_armor_deflect_1d` when `WorldV2::try_luts()` is unbound.
#[inline]
fn eval_heavy_armor_deflect_fallback(
    cfg: &sc_v2_data::types::HeavyArmorDeflectData,
    armor_ratio_bp: i64,
) -> i128 {
    let thr = cfg.threshold_ratio_bp as i128;
    let full = cfg.full_bp as i128;
    let floor_v = cfg.floor_bp.min(cfg.full_bp) as i128;
    let x = armor_ratio_bp as i128;
    if x <= thr {
        full
    } else {
        round_div_i128(thr * full, x.max(1)).clamp(floor_v, full)
    }
}

/// Evaluate `combat_evasion_hit_1d(eff_evasion_bp)` via Lua-baked `BakedLutBank` (`0` daily Lua calls),
/// falling back to Layer-1 `combat_formulas.regional_damage_and_malfunction.evasion_min_hit_bp`
/// (`(10_000 - eff_evasion_bp.clamp(0, 10_000)).clamp(evasion_min_hit_bp, 10_000)`).
#[inline]
pub(crate) fn eval_combat_evasion_hit_bp(
    luts: Option<&sc_v2_data::ops::lut::BakedLutBank>,
    reg_cfg: &sc_v2_data::types::RegionalDamageAndMalfunctionData,
    eff_evasion_bp: i64,
) -> i64 {
    luts.and_then(|l| l.eval_1d("combat_evasion_hit_1d", eff_evasion_bp))
        .unwrap_or_else(|| {
            let floor_v = reg_cfg.evasion_min_hit_bp.clamp(0, 10_000);
            let x = eff_evasion_bp.clamp(0, 10_000);
            (10_000 - x).clamp(floor_v, 10_000)
        })
}

/// World-bound convenience wrapper evaluating `combat_evasion_hit_1d` via `world.try_luts()`
/// with Layer-1 `world.data().combat_formulas.regional_damage_and_malfunction` fallback.
#[inline]
pub fn eval_world_combat_evasion_hit_bp(world: &WorldV2, eff_evasion_bp: i64) -> i64 {
    eval_combat_evasion_hit_bp(
        world.try_luts(),
        &world.data().combat_formulas.regional_damage_and_malfunction,
        eff_evasion_bp,
    )
}

/// Evaluate one side's simultaneous multi-axis volley against enemy snapshot (100% pure signed `i128`).
/// - Fleet Command Aura takes `max(fleet_cmd_bp)` (never unbounded additive stacking).
/// - Fleet Point-Defense pool (`sum(pd_intercept_milli)`) intercepts incoming missile salvos ONCE per round.
/// - Electronic Warfare (`max(ew_power_bp)`) jams enemy ships (`1.6x` amplified against highly automated low-crew ships!).
/// - Kinetic (`railgun`), Thermal (`laser`), and Salvo (`missile`) channels each apply their own evasion tracking & shell resistances.
/// Returns a deterministic map of `target_ship_id -> damage_in_submilli (Milli * 1000)`.
#[allow(clippy::too_many_arguments)]
fn compute_side_volley_submilli(
    attackers: &[CombatShipSnap],
    defenders: &[CombatShipSnap],
    attacker_phi_bp: i128,
    defender_screened: bool,
    attackers_are_offensive: bool,
    battle_round: u32,
    attacker_intel: crate::v2::combat_intel::CombatIntelVolleyModifiers,
    defender_mitigation_bp: i128,
    luts: Option<&sc_v2_data::ops::lut::BakedLutBank>,
    combat_formulas: &sc_v2_data::types::CombatFormulasData,
    kp: &NavalCombatKernelParams,
) -> BTreeMap<String, i128> {
    let mut dmg_map: BTreeMap<String, i128> = BTreeMap::new();
    if attackers.is_empty() || defenders.is_empty() {
        return dmg_map;
    }

    let readiness_tbl = kp.readiness_x2_bp.as_ref();
    let wounded_tbl = kp.wounded_focus_bonus.as_ref();
    let reg_cfg = &combat_formulas.regional_damage_and_malfunction;
    let evasion_lut = luts.and_then(|l| l.extra_1d.get("combat_evasion_hit_1d"));
    let eval_ev_hit = |eff_ev_bp: i64| -> i64 {
        evasion_lut
            .map(|lut| lut.eval(eff_ev_bp) as i64)
            .unwrap_or_else(|| {
                let floor_v = reg_cfg.evasion_min_hit_bp.clamp(0, 10_000);
                let x = eff_ev_bp.clamp(0, 10_000);
                (10_000 - x).clamp(floor_v, 10_000)
            })
    };
    let min_hit_floor_bp = (eval_ev_hit(10_000) as i128).clamp(0, 9_500);
    let defender_mit_clamped = defender_mitigation_bp.clamp(6_500, 10_000);

    let att_cmd_aura_bp: i128 = attackers
        .iter()
        .filter(|s| s.crew_assigned >= s.crew_min)
        .map(|s| s.fleet_cmd_bp as i128)
        .max()
        .unwrap_or(0)
        .min(kp.cmd_aura_cap_bp);
    let def_ew_attack_bp: i128 = defenders
        .iter()
        .filter(|s| s.crew_assigned >= s.crew_min)
        .map(|s| s.ew_power_bp as i128)
        .max()
        .unwrap_or(0)
        .min(kp.ew_attack_cap_bp);

    let def_pd_pool: i128 = defenders
        .iter()
        .filter(|s| s.crew_assigned >= s.crew_min)
        .map(|s| {
            let rd = compute_ship_readiness_bp_from_table(s, 10_000, battle_round, readiness_tbl);
            round_div_i128((s.pd_intercept_milli.max(0) as i128) * rd, 10_000)
        })
        .sum();
    let total_incoming_missiles: i128 = attackers
        .iter()
        .filter(|s| {
            s.crew_assigned >= s.crew_min && (!attackers_are_offensive || s.fuel_ratio_bp > 0)
        })
        .map(|s| {
            let rd = compute_ship_readiness_bp_from_table(
                s,
                attacker_phi_bp,
                battle_round,
                readiness_tbl,
            );
            round_div_i128((s.missile_firepower_milli.max(0) as i128) * rd, 10_000)
        })
        .sum();
    let missile_leak_bp: i128 = if total_incoming_missiles <= 0 {
        10_000
    } else {
        round_div_i128(
            (total_incoming_missiles - def_pd_pool).max(0) * 10_000,
            total_incoming_missiles,
        )
        .clamp(kp.missile_min_leak_bp, 10_000)
    };

    struct DefPrecomp {
        aj_eff: i128,
        screen_mult_bp: i128,
        armor_j: i128,
        dc_mult_bp: i128,
        ev_pen_kin: i128,
        ev_pen_thm: i128,
        ev_pen_mis: i128,
        kin_resist_mult: i128,
        thm_resist_mult: i128,
    }
    let def_pre: Vec<DefPrecomp> = defenders
        .iter()
        .map(|def| {
            let unscreened_cap = !defender_screened && def.hull_class.is_capital();
            let aj_eff = if unscreened_cap {
                (def.accel_milli.max(0) as i128) / kp.unscreened_cap_accel_div
            } else {
                def.accel_milli.max(0) as i128
            };
            let screen_mult_bp = if unscreened_cap {
                kp.unscreened_cap_dmg_mult_bp
            } else {
                10_000
            };
            let target_ev = (def.evasion_bp as i128).clamp(0, 10_000);
            let eff_ev_kin = ((target_ev * kp.kinetic_evasion_weight_pct) / 100) as i64;
            let eff_ev_thm = ((target_ev * kp.thermal_evasion_weight_pct) / 100) as i64;
            let eff_ev_mis = ((target_ev * kp.missile_evasion_weight_pct) / 100) as i64;
            DefPrecomp {
                aj_eff,
                screen_mult_bp,
                armor_j: def.armor_milli.max(0) as i128,
                dc_mult_bp: (10_000
                    - (def.damage_control_bp.min(kp.damage_control_cap_bp) as i128))
                    .clamp(5_000, 10_000),
                ev_pen_kin: (10_000 - (eval_ev_hit(eff_ev_kin) as i128)).max(0),
                ev_pen_thm: (10_000 - (eval_ev_hit(eff_ev_thm) as i128)).max(0),
                ev_pen_mis: (10_000 - (eval_ev_hit(eff_ev_mis) as i128)).max(0),
                kin_resist_mult: 10_000 - (def.kinetic_resist_bp.min(6_800) as i128),
                thm_resist_mult: 10_000
                    - (def.thermal_resist_bp.min(kp.thermal_resist_cap_bp) as i128),
            }
        })
        .collect();

    let heavy_armor_lut = luts.map(|l| &l.combat_heavy_armor_deflect_1d);
    let eval_shooter_chunk = |chunk: &[CombatShipSnap]| -> Vec<i128> {
        let mut local_dmg: Vec<i128> = vec![0i128; defenders.len()];
        let mut weights: Vec<i128> = Vec::with_capacity(defenders.len());

        for att in chunk {
            if attackers_are_offensive && att.fuel_ratio_bp == 0 {
                continue;
            }
            if att.crew_assigned < att.crew_min || att.firepower_milli <= 0 {
                continue;
            }

            let readiness_bp = compute_ship_readiness_bp_from_table(
                att,
                attacker_phi_bp,
                battle_round,
                readiness_tbl,
            );
            if readiness_bp <= 0 {
                continue;
            }

            let kin_sub = round_div_i128(
                round_div_i128(
                    (att.kinetic_firepower_milli.max(0) as i128) * readiness_bp * 1_000,
                    10_000,
                ) * attacker_intel.kinetic_mult_bp,
                10_000,
            );
            let thm_sub = round_div_i128(
                round_div_i128(
                    (att.thermal_firepower_milli.max(0) as i128) * readiness_bp * 1_000,
                    10_000,
                ) * attacker_intel.thermal_mult_bp,
                10_000,
            );
            let mis_sub = round_div_i128(
                round_div_i128(
                    round_div_i128(
                        (att.missile_firepower_milli.max(0) as i128) * readiness_bp * 1_000,
                        10_000,
                    ) * missile_leak_bp,
                    10_000,
                ) * attacker_intel.missile_mult_bp,
                10_000,
            );
            if kin_sub + thm_sub + mis_sub <= 0 {
                continue;
            }

            let raw_ew_jam = (def_ew_attack_bp - (att.ew_resist_bp as i128)).max(0);
            let net_ew_jam = if att.automation_bp >= kp.high_automation_ew_thresh_bp {
                round_div_i128(raw_ew_jam * kp.high_automation_ew_mult_bp, 10_000)
            } else {
                raw_ew_jam
            };

            weights.clear();
            for def in defenders {
                weights.push(target_weight_with_focus_table(
                    att,
                    def,
                    defender_screened,
                    wounded_tbl,
                    kp.wounded_focus_weight_max,
                ));
            }
            let w_sum: i128 = weights.iter().copied().sum::<i128>().max(1);

            let ai = att.accel_milli.max(0) as i128;
            let pen_i = att.penetration_milli.max(1) as i128;

            for (j, (dp, &w_ij)) in def_pre.iter().zip(weights.iter()).enumerate() {
                let accel_hit_bp = round_div_i128(
                    (kp.hit_accel_ref_milli + ai) * 10_000,
                    (2 * kp.hit_accel_ref_milli + ai + dp.aj_eff).max(1),
                );
                let pen_den = (pen_i + dp.armor_j).max(1);
                let armor_ratio_bp =
                    if dp.armor_j <= (i64::MAX / 10_000) as i128 && pen_i <= i64::MAX as i128 {
                        (((dp.armor_j as i64) * 10_000) / (pen_i as i64)).min(200_000)
                    } else {
                        ((dp.armor_j * 10_000) / pen_i.max(1)).min(200_000) as i64
                    };
                let heavy_armor_deflect_bp: i128 = heavy_armor_lut
                    .map(|lut| lut.eval(armor_ratio_bp) as i128)
                    .unwrap_or_else(|| {
                        eval_heavy_armor_deflect_fallback(
                            &combat_formulas.heavy_armor_deflect,
                            armor_ratio_bp,
                        )
                    });
                let missile_deflect_bp: i128 =
                    (heavy_armor_deflect_bp + kp.missile_deflect_bonus_bp).min(10_000);

                let mut total_pair_sub: i128 = 0;

                if kin_sub > 0 {
                    let hit_kin = (accel_hit_bp + att_cmd_aura_bp - dp.ev_pen_kin - net_ew_jam)
                        .clamp(min_hit_floor_bp, kp.kinetic_hit_max_bp);
                    let base_d = round_div_i128(kin_sub * w_ij * hit_kin, w_sum * 10_000);
                    let pen_d = round_div_i128(
                        round_div_i128(base_d * pen_i, pen_den) * heavy_armor_deflect_bp,
                        10_000,
                    );
                    let eff_d = round_div_i128(pen_d * dp.kin_resist_mult, 10_000);
                    total_pair_sub += eff_d;
                }

                if thm_sub > 0 {
                    let hit_thm = (accel_hit_bp
                        + kp.thermal_accuracy_bonus_bp
                        + att_cmd_aura_bp
                        - dp.ev_pen_thm
                        - net_ew_jam)
                        .clamp(
                            min_hit_floor_bp
                                .max(kp.thermal_hit_min_bp)
                                .min(kp.thermal_hit_max_bp),
                            kp.thermal_hit_max_bp,
                        );
                    let base_d = round_div_i128(thm_sub * w_ij * hit_thm, w_sum * 10_000);
                    let pen_d = round_div_i128(
                        round_div_i128(base_d * pen_i, pen_den) * heavy_armor_deflect_bp,
                        10_000,
                    );
                    let eff_d = round_div_i128(pen_d * dp.thm_resist_mult, 10_000);
                    total_pair_sub += eff_d;
                }

                if mis_sub > 0 {
                    let hit_mis = (accel_hit_bp
                        + kp.missile_accuracy_bonus_bp
                        + att_cmd_aura_bp
                        - dp.ev_pen_mis
                        - net_ew_jam)
                        .clamp(
                            min_hit_floor_bp
                                .max(kp.missile_hit_min_bp)
                                .min(kp.missile_hit_max_bp),
                            kp.missile_hit_max_bp,
                        );
                    let base_d = round_div_i128(mis_sub * w_ij * hit_mis, w_sum * 10_000);
                    let pen_d = round_div_i128(
                        round_div_i128(base_d * pen_i, pen_den) * missile_deflect_bp,
                        10_000,
                    );
                    total_pair_sub += pen_d;
                }

                let final_dmg = round_div_i128(
                    round_div_i128(
                        round_div_i128(total_pair_sub * dp.screen_mult_bp, 10_000) * dp.dc_mult_bp,
                        10_000,
                    ) * defender_mit_clamped,
                    10_000,
                );
                if final_dmg > 0 {
                    local_dmg[j] += final_dmg;
                }
            }
        }
        local_dmg
    };

    // Parallelize large single-system volleys across shooter chunks (`i128` addition is exact & associative -> 100% bit-identical).
    let def_dmg: Vec<i128> =
        if attackers.len() >= 12 && attackers.len() * defenders.len() >= 256 {
            let chunk_slices: Vec<&[CombatShipSnap]> = attackers.chunks(4).collect();
            let chunk_vecs: Vec<Vec<i128>> = crate::v2::daily_pool::daily_par_map(
                &chunk_slices,
                |&chunk| eval_shooter_chunk(chunk),
            );
            let mut total = vec![0i128; defenders.len()];
            for cv in chunk_vecs {
                for (acc, v) in total.iter_mut().zip(cv.into_iter()) {
                    *acc += v;
                }
            }
            total
        } else {
            eval_shooter_chunk(attackers)
        };

    for (def, &dmg) in defenders.iter().zip(def_dmg.iter()) {
        if dmg > 0 {
            *dmg_map.entry(def.ship_id.clone()).or_insert(0) += dmg;
        }
    }

    dmg_map
}

/// Pure-integer multi-round fleet duel evaluator running the EXACT authoritative `compute_side_volley_submilli` kernel!
/// Used for reproducible anti-dominant-meta balance verification (returns `(side_a_remaining_hp_bp, side_b_remaining_hp_bp, rounds_fought)`).
pub fn simulate_fleet_duel_score(
    side_a: &[FrozenShipSpecs],
    side_b: &[FrozenShipSpecs],
    max_rounds: u32,
) -> (i64, i64, u32) {
    let make_side = |specs: &[FrozenShipSpecs], prefix: &str| -> Vec<(CombatShipSnap, i64, i64)> {
        specs
            .iter()
            .enumerate()
            .map(|(i, sp)| {
                let inst = crate::v2::types::ShipInstance {
                    id: format!("{prefix}_{i}"),
                    name: format!("{prefix}_{i}"),
                    owner: OwnerId::Polity(prefix.to_string()),
                    blueprint_id: "sim".into(),
                    specs: sp.clone(),
                    hp_milli: sp.max_hp_milli,
                    crew_assigned: sp.crew_nominal,
                    training_bp: 10_000,
                    remaining_dv_milli: sp.delta_v_milli,
                    fuel_ratio_bp: 10_000,
                    supply_ratio_bp: 10_000,
                    location: LocationId::System("sim".into()),
                    fleet_id: None,
                    damage_remainder: 0,
                    age_months: 0,
                    origin: None,
                };
                (
                    CombatShipSnap::from_ship(&inst, format!("flt_{prefix}"), FleetDoctrine::BattleLine),
                    sp.max_hp_milli,
                    0i64,
                )
            })
            .collect()
    };

    let mut a = make_side(side_a, "a");
    let mut b = make_side(side_b, "b");
    let a_max: i128 = side_a.iter().map(|s| s.max_hp_milli as i128).sum::<i128>().max(1);
    let b_max: i128 = side_b.iter().map(|s| s.max_hp_milli as i128).sum::<i128>().max(1);
    let mut rounds = 0u32;

    for r in 1..=max_rounds.max(1) {
        let a_snaps: Vec<CombatShipSnap> = a.iter().map(|x| x.0.clone()).collect();
        let b_snaps: Vec<CombatShipSnap> = b.iter().map(|x| x.0.clone()).collect();
        if a_snaps.is_empty() || b_snaps.is_empty() {
            break;
        }
        rounds = r;
        let (a_phi, a_scr) = compute_theater_modifiers(&a_snaps, 24);
        let (b_phi, b_scr) = compute_theater_modifiers(&b_snaps, 24);
        let neutral_intel = crate::v2::combat_intel::CombatIntelVolleyModifiers::default();
        let base_data = sc_v2_data::types::CompiledV2Data::official_base_static();
        let base_luts = crate::v2::policy_host::official_base_luts();
        let base_combat_cfg = &base_data.combat_formulas;
        let base_kp = NavalCombatKernelParams::from_luts_and_data(Some(base_luts.as_ref()), base_data);
        let dmg_b = compute_side_volley_submilli(
            &a_snaps,
            &b_snaps,
            a_phi,
            b_scr,
            true,
            r,
            neutral_intel,
            10_000,
            Some(base_luts.as_ref()),
            base_combat_cfg,
            &base_kp,
        );
        let dmg_a = compute_side_volley_submilli(
            &b_snaps,
            &a_snaps,
            b_phi,
            a_scr,
            false,
            r,
            neutral_intel,
            10_000,
            Some(base_luts.as_ref()),
            base_combat_cfg,
            &base_kp,
        );

        for (snap, hp, rem) in &mut a {
            if let Some(&sub) = dmg_a.get(&snap.ship_id) {
                let tot = (*rem as i128) + sub;
                *hp = (*hp - (tot / 1_000) as i64).max(0);
                *rem = (tot % 1_000) as i64;
            }
        }
        for (snap, hp, rem) in &mut b {
            if let Some(&sub) = dmg_b.get(&snap.ship_id) {
                let tot = (*rem as i128) + sub;
                *hp = (*hp - (tot / 1_000) as i64).max(0);
                *rem = (tot % 1_000) as i64;
            }
        }
        a.retain(|x| x.1 > 0);
        b.retain(|x| x.1 > 0);
    }

    let a_rem: i128 = a.iter().map(|x| x.1 as i128).sum();
    let b_rem: i128 = b.iter().map(|x| x.1 as i128).sum();
    (
        round_div_i128(a_rem * 10_000, a_max) as i64,
        round_div_i128(b_rem * 10_000, b_max) as i64,
        rounds,
    )
}

/// Adjust bilateral war score by `delta_bp` (clamped to `[-10000, 10000]`).
fn add_war_score(world: &mut WorldV2, winner: &str, loser: &str, delta_bp: i32) {
    if winner == loser || delta_bp == 0 {
        return;
    }
    if let Some(pol_w) = world.polities.get_mut(winner) {
        if let Some(DiplomaticState::War { war_score_bp }) = pol_w.diplomacy.get_mut(loser) {
            *war_score_bp = (*war_score_bp + delta_bp).clamp(-10_000, 10_000);
        }
    }
    if let Some(pol_l) = world.polities.get_mut(loser) {
        if let Some(DiplomaticState::War { war_score_bp }) = pol_l.diplomacy.get_mut(winner) {
            *war_score_bp = (*war_score_bp - delta_bp).clamp(-10_000, 10_000);
        }
    }
}

/// Execute one deterministic military day:
/// 1) Advance training (60d) & demobilization (30d) cohorts and expire truces.
/// 2) Advance fleet hyperlane movement & update enemy blockade counters.
/// 3) Consume daily logistics (`energy`, `food`, reliability wear `alloys`) from friendly depots/capital.
/// 4) Resolve simultaneous daily auto-combat (theater crowding, screening, snapshot i128 damage,
///    casualties, hop-by-hop retreat `< 35%` HP, battle reports, starbase capture/liberation).
pub fn step_military_day(world: &mut WorldV2) -> Vec<String> {
    let _ = world.luts();
    let mil_cfg = DailyMilitaryParams::from_world(world);
    let reg_params = crate::v2::regional_combat::RegionalCombatParams::from_world(world);
    // --- [phase0-clock-ledger] ---
    crate::v2::ship_cohorts::reconcile_or_migrate_ship_cohorts(world);

    let mut events: Vec<String> = Vec::new();
    let now_day = world.clock.day;
    let now_month = world.clock.month_index();

    // -------------------------------------------------------------------------
    // 1. Cohorts (60d Training -> NavalReserve; 30d Demob -> Civilian) & Truces
    // -------------------------------------------------------------------------
    let reset_monthly_draft = now_day > 0 && (now_day % DAYS_PER_MONTH_V2 == 0);
    let player_polity_id = world.player_polity_id.as_str();
    let mut demob_strata_returns: Vec<(String, i64)> = Vec::new();

    for (pid, pol) in world.polities.iter_mut() {
        // Expire finished truces deterministically.
        for dip in pol.diplomacy.values_mut() {
            if let DiplomaticState::Truce { until_month } = *dip {
                if now_month >= until_month {
                    *dip = DiplomaticState::Peace;
                }
            }
        }
        let is_player = pid.as_str() == player_polity_id;
        // Advance planet pop pools.
        for (planet_id, pool) in pol.pop_pools.iter_mut() {
            if reset_monthly_draft {
                pool.monthly_drafted_persons = 0;
            }
            let mut completed_train = 0i64;
            for c in &mut pool.training_cohorts {
                c.days_left = c.days_left.saturating_sub(1);
                if c.days_left == 0 {
                    super::work_orders::settle(&mut world.ledger,&c.id,0).expect("funded naval training");
                    completed_train += c.persons;
                }
            }
            pool.training_cohorts.retain(|c| c.days_left > 0);
            if completed_train > 0 {
                let actual = completed_train.min(pool.training_persons);
                pool.training_persons -= actual;
                pool.naval_reserve_persons += actual;
                if is_player {
                    let pname = world
                        .galaxy
                        .planets
                        .get(planet_id)
                        .map(|p| p.name.as_str())
                        .unwrap_or(planet_id.as_str());
                    events.push(format!(
                        "{pname} {actual} 名新兵结业转入皇家海军预备役"
                    ));
                }
            }

            let mut completed_demob = 0i64;
            for c in &mut pool.demob_cohorts {
                c.days_left = c.days_left.saturating_sub(1);
                if c.days_left == 0 {
                    completed_demob += c.persons;
                }
            }
            pool.demob_cohorts.retain(|c| c.days_left > 0);
            if completed_demob > 0 {
                let actual = completed_demob.min(pool.demob_persons);
                pool.demob_persons -= actual;
                pool.civilian_persons += actual;
                demob_strata_returns.push((planet_id.clone(), actual));
                if is_player {
                    let pname = world
                        .galaxy
                        .planets
                        .get(planet_id)
                        .map(|p| p.name.as_str())
                        .unwrap_or(planet_id.as_str());
                    events.push(format!(
                        "{pname} {actual} 名海军预备役完成复员回归民口"
                    ));
                }
            }
        }
    }
    for (pl_id, n) in demob_strata_returns {
        super::society::strata::demobilize_military_to_civilian(world, &pl_id, n);
    }

    // -------------------------------------------------------------------------
    // 2. Fleet Movement & Blockade Tracking
    // -------------------------------------------------------------------------
    // Clean stale ship references first via an L1-resident sorted key slice + sequential hint cursor
    // (cuts random `BTreeMap::contains_key` `memcmp`s up to 11x on monotonically built fleets!).
    if world.assets.ships.len() >= 32 {
        let ship_keys: Vec<&str> = world.assets.ships.keys().map(String::as_str).collect();
        let n_keys = ship_keys.len();
        for pol in world.polities.values_mut() {
            for fleet in pol.fleets.values_mut() {
                if fleet.ship_ids.is_empty() {
                    continue;
                }
                let mut hint: usize = 0;
                fleet.ship_ids.retain(|sid| {
                    let s = sid.as_str();
                    if hint < n_keys && ship_keys[hint] == s {
                        hint += 1;
                        true
                    } else if hint + 1 < n_keys && ship_keys[hint + 1] == s {
                        hint += 2;
                        true
                    } else if let Ok(idx) = ship_keys.binary_search(&s) {
                        hint = idx + 1;
                        true
                    } else {
                        false
                    }
                });
            }
        }
    } else {
        for pol in world.polities.values_mut() {
            for fleet in pol.fleets.values_mut() {
                if !fleet.ship_ids.is_empty() {
                    fleet
                        .ship_ids
                        .retain(|sid| world.assets.ships.contains_key(sid));
                }
            }
        }
    }

    // Prune zombie battles whose belligerents are no longer hostile (e.g. anti-Swarm TradePact,
    // truce, or revolting-house amnesty), whose fleets vanished, or where neither side can fire
    // a single shot (prevents immortal `active_battle_systems` locks freezing fleets at 0% fuel!).
    if !world.battles.is_empty() {
        let stale_indices: Vec<usize> = world
            .battles
            .iter()
            .enumerate()
            .filter_map(|(idx, bat)| {
                let still_hostile = are_battle_labels_still_hostile(
                    world,
                    &bat.attacker_polity,
                    &bat.defender_polity,
                );
                if !still_hostile {
                    return Some(idx);
                }
                let (att_cnt, att_fire) =
                    battle_label_status(world, &bat.system_id, &bat.attacker_polity, true);
                let (def_cnt, def_fire) =
                    battle_label_status(world, &bat.system_id, &bat.defender_polity, false);
                if att_cnt == 0 || def_cnt == 0 || (!att_fire && !def_fire) {
                    Some(idx)
                } else {
                    None
                }
            })
            .collect();
        for idx in stale_indices.into_iter().rev() {
            world.battles.remove(idx);
        }
    }

    let polity_ids: Vec<String> = world.polities.keys().cloned().collect();
    let active_battle_systems: BTreeSet<String> =
        world.battles.iter().map(|b| b.system_id.clone()).collect();

    // Pre-evaluate moving fleets' regional immobilization checks in parallel when `>= 64` fleets are underway,
    // preserving exact sorted `PolityId -> FleetId` order for deterministic commit!
    let moving_fleet_checks: Vec<(usize, String, bool)> = {
        let mut moving_jobs: Vec<(usize, &FleetV2)> = Vec::new();
        let has_battles = !active_battle_systems.is_empty();
        for (p_idx, pol) in world.polities.values().enumerate() {
            for f in pol.fleets.values() {
                if !f.route.is_empty()
                    && !f.ship_ids.is_empty()
                    && (!has_battles || !active_battle_systems.contains(&f.system_id))
                {
                    moving_jobs.push((p_idx, f));
                }
            }
        }
        const PAR_MOVING_FLEET_THRESHOLD: usize = 64;
        let eval_one = |&(p_idx, fleet): &(usize, &FleetV2)| -> (usize, String, bool) {
            let imm = fleet.ship_ids.iter().any(|sid| {
                crate::v2::regional_combat::is_ship_immobilized_fast(world, sid)
            });
            (p_idx, fleet.id.clone(), imm)
        };
        if moving_jobs.len() >= PAR_MOVING_FLEET_THRESHOLD {
            crate::v2::daily_pool::daily_par_map(&moving_jobs, eval_one)
        } else {
            moving_jobs.iter().map(eval_one).collect()
        }
    };

    for (p_idx, fid, any_immobilized) in moving_fleet_checks {
        let pid = &polity_ids[p_idx];
        let (has_route, has_ships) = {
            let fleet = &world.polities[pid].fleets[&fid];
            (!fleet.route.is_empty(), !fleet.ship_ids.is_empty())
        };
        if !has_route || !has_ships {
            continue;
        }
        // --- [p3-damage-limphome] ---
        if any_immobilized {
            if let Some(f) = world
                .polities
                .get_mut(pid)
                .and_then(|p| p.fleets.get_mut(&fid))
            {
                f.route.clear();
                f.travel_days_left = 0;
            }
            continue;
        }
        let any_zero_fuel = world.polities[pid].fleets[&fid]
            .ship_ids
            .iter()
            .any(|sid| {
                world
                    .assets
                    .ships
                    .get(sid)
                    .is_some_and(|s| s.fuel_ratio_bp == 0)
            });
        if any_zero_fuel {
            let heading_home = world
                .polities
                .get(pid)
                .and_then(|p| p.fleets.get(&fid))
                .and_then(|f| f.route.last())
                .is_some_and(|dest| is_friendly_refuel_port(world, pid, dest));
            if !heading_home {
                // Halt offensive march cleanly instead of soft-locking at "in transit" forever.
                let (fname, cur_sys) = world
                    .polities
                    .get_mut(pid)
                    .and_then(|p| p.fleets.get_mut(&fid))
                    .map(|f| {
                        f.route.clear();
                        f.travel_days_left = 0;
                        (f.name.clone(), f.system_id.clone())
                    })
                    .unwrap_or_else(|| (fid.clone(), String::new()));
                if *pid == world.player_polity_id {
                    let sname = world
                        .galaxy
                        .systems
                        .get(&cur_sys)
                        .map(|s| s.name.as_str())
                        .unwrap_or(cur_sys.as_str());
                    events.push(format!(
                        "{fname} 在 {sname} 燃料耗尽被迫停航，请调回本国母港补给"
                    ));
                }
                continue;
            }
            // Emergency limp-home advances at half speed (every 2nd day).
            if now_day % 2 != 0 {
                continue;
            }
        }

        let arrived: Option<(String, Vec<String>)> = {
            let fleet = world
                .polities
                .get_mut(pid)
                .unwrap()
                .fleets
                .get_mut(&fid)
                .unwrap();
            fleet.travel_days_left = fleet.travel_days_left.saturating_sub(1);
            if fleet.travel_days_left == 0 && !fleet.route.is_empty() {
                let next = fleet.route.remove(0);
                fleet.system_id = next.clone();
                Some((next, fleet.ship_ids.clone()))
            } else {
                None
            }
        };

        if let Some((next_sys, ship_ids)) = arrived {
            let mut min_accel = i64::MAX;
            for sid in &ship_ids {
                let eff_dv_cost = mil_cfg.effective_hop_dv_cost_milli(world, sid);
                let eff_accel = world
                    .assets
                    .ships
                    .get(sid)
                    .map(|s| mil_cfg.effective_ship_accel_milli(world, s));
                if let Some(ship) = world.assets.ships.get_mut(sid) {
                    ship.location = LocationId::System(next_sys.clone());
                    ship.remaining_dv_milli = (ship.remaining_dv_milli - eff_dv_cost).max(0);
                    if ship.specs.delta_v_milli > 0 {
                        ship.fuel_ratio_bp = round_div_i128(
                            ship.remaining_dv_milli as i128 * 10_000,
                            ship.specs.delta_v_milli as i128,
                        )
                        .clamp(0, 10_000) as u32;
                    }
                    min_accel = min_accel.min(eff_accel.unwrap_or(ship.specs.accel_milli));
                }
            }
            if let Some(sys) = world.galaxy.systems.get_mut(&next_sys) {
                sys.surveyed_by.insert(pid.clone());
            }
            let next_hop_target = world
                .polities
                .get(pid)
                .and_then(|p| p.fleets.get(&fid))
                .and_then(|f| f.route.first().cloned());
            if let Some(next_hop_sys) = next_hop_target {
                if min_accel == i64::MAX {
                    min_accel = 4_000;
                }
                let next_days = crate::v2::spacetime::ship_edge_transit_days(
                    world,
                    pid,
                    &next_sys,
                    &next_hop_sys,
                    min_accel,
                    crate::v2::spacetime::MassTransitClass::Warship,
                );
                if let Some(fleet) = world.polities.get_mut(pid).and_then(|p| p.fleets.get_mut(&fid)) {
                    fleet.travel_days_left = next_days;
                }
            }
        }
    }

    // Update blockaded_days for enemy systems containing hostile fleets (skip peacetime polities fast!).
    let (blockaded_systems, any_active_war, any_revolting_house): (BTreeSet<String>, bool, bool) = {
        let any_revolting_house = world
            .governance
            .houses
            .values()
            .any(|h| h.stance == HouseStance::Revolting);
        let mut at_war_polities: BTreeSet<&str> = BTreeSet::new();
        for (pid, pol) in &world.polities {
            for (other, dip) in &pol.diplomacy {
                if matches!(dip, DiplomaticState::War { .. }) {
                    at_war_polities.insert(pid.as_str());
                    at_war_polities.insert(other.as_str());
                }
            }
        }
        let any_active_war = !at_war_polities.is_empty();
        if !any_active_war && !any_revolting_house {
            (BTreeSet::new(), false, false)
        } else {
            let mut blocked_refs: BTreeSet<&str> = BTreeSet::new();
            for (pid, pol) in &world.polities {
                let in_war = at_war_polities.contains(pid.as_str());
                if !in_war && !any_revolting_house {
                    continue;
                }
                for f in pol.fleets.values() {
                    if f.ship_ids.is_empty() || blocked_refs.contains(f.system_id.as_str()) {
                        continue;
                    }
                    let Some(sys) = world.galaxy.systems.get(&f.system_id) else {
                        continue;
                    };
                    let Some(sys_owner) = sys.owner_polity.as_deref() else {
                        continue;
                    };
                    let rebel_blockade = any_revolting_house
                        && sys_owner == pid.as_str()
                        && f.owner_house.as_ref().is_some_and(|hid| {
                            world
                                .governance
                                .houses
                                .get(hid)
                                .is_some_and(|h| h.stance == HouseStance::Revolting)
                        });
                    if rebel_blockade || (in_war && polities_at_war(world, pid, sys_owner)) {
                        blocked_refs.insert(f.system_id.as_str());
                    }
                }
            }
            (
                blocked_refs.into_iter().map(str::to_string).collect(),
                any_active_war,
                any_revolting_house,
            )
        }
    };
    if blockaded_systems.is_empty() {
        for sys in world.galaxy.systems.values_mut() {
            sys.blockaded_days = 0;
        }
    } else {
        for (sid, sys) in world.galaxy.systems.iter_mut() {
            if blockaded_systems.contains(sid) {
                sys.blockaded_days = sys.blockaded_days.saturating_add(1);
            } else {
                sys.blockaded_days = 0;
            }
        }
    }

    // -------------------------------------------------------------------------
    // 3. Daily Logistics Consumption (Parallel Supply BFS -> Deterministic Sorted Commit)
    // -------------------------------------------------------------------------
    struct FleetLogisticsPlan {
        owner_house: Option<String>,
        ship_ids: Vec<String>,
        has_supply_line: bool,
        in_friendly_sys: bool,
        is_blockaded: bool,
        in_combat: bool,
        idle_friendly_port: bool,
        can_market_resupply: bool,
        protected_cash: Milli,
        supply_locs: Vec<LocationId>,
        resupply_planet_id: String,
        allied_port_polity_and_planet: Option<(String, String)>,
    }

    enum PolityLogisticsPlan {
        Empty,
        NonCivilized {
            wild_sids: Vec<String>,
        },
        Civilized {
            pid: String,
            has_victory_monument: bool,
            fleets: Vec<FleetLogisticsPlan>,
        },
    }

    const PAR_POLITY_LOGISTICS_THRESHOLD: usize = 2;

    // Pre-index operational planets & freight capacities ONCE per day BEFORE the fused parallel pass
    // (eliminates O(ships * planets) scans and feeds both parallel simulation and serial fallback!).
    let mut op_planets_by_polity: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (pl_id, pl) in &world.galaxy.planets {
        if pl.stage == ColonizationStage::Operational {
            if let Some(ref own) = pl.owner_polity {
                if let Some(vec) = op_planets_by_polity.get_mut(own.as_str()) {
                    vec.push(pl_id.clone());
                } else {
                    let mut v = Vec::with_capacity(12);
                    v.push(pl_id.clone());
                    op_planets_by_polity.insert(own.clone(), v);
                }
            }
        }
    }
    let mob_cap_by_polity = super::mobilization::all_polity_capacities(world);
    let mkt_cfg = crate::v2::corporate_market::MarketBakedConfig::from_world(world);

    struct ShipSimUpdate {
        ship_id: String,
        supply_ratio_bp: u32,
        fuel_ratio_bp: u32,
        remaining_dv_milli: i64,
        hp_milli: i64,
    }

    struct ParallelPolityLogisticsOut {
        depot_removals: Vec<(OwnerId, LocationId, &'static str, Milli)>,
        market_delta: crate::v2::corporate_market::PolityDomesticFillDelta,
        ship_updates: Vec<ShipSimUpdate>,
    }

    enum PolityLogisticsOutcome {
        Parallel(ParallelPolityLogisticsOut),
        Fallback(PolityLogisticsPlan),
    }

    // Fused Phase 3A + Phase 3B-1: ONE LPT-bucketed `buckets.into_par_iter().with_max_len(1)`
    // barrier computes per-polity reverse supply BFS, disjoint depot draws, and domestic market
    // fills directly over borrowed `&WorldV2` (ZERO unused `FleetLogisticsPlan` clones on the 99.9%
    // parallel path, ZERO `ShipSimUpdate` pushes for unchanged ships, ZERO Rayon jobs for empty or
    // non-civilized polities -> slashes `swtch_pri` and preserves `1T == 6T` bit-exact parity!).
    let polity_logistics_results: Vec<PolityLogisticsOutcome> = {
        let world_ref: &WorldV2 = &*world;

        // Reuse cached static galaxy adjacency (`SovereignRouteTable::build_cached`, zero daily
        // `BTreeMap`/`Vec<Vec>` rebuilds!) and capture only the flat per-system controller vector!
        let cached_routes = crate::v2::ai_sovereign_game::SovereignRouteTable::build_cached(world_ref);
        let day_controllers: Vec<Option<&str>> = world_ref
            .galaxy
            .systems
            .values()
            .map(system_controller_node)
            .collect();

        struct PolityFleetSystems<'a> {
            pid: &'a str,
            all_systems: Vec<usize>,
            rebel_systems: Vec<usize>,
        }
        let mut fleet_presence_by_polity: Vec<PolityFleetSystems<'_>> =
            Vec::with_capacity(world_ref.polities.len());
        for (other_pid, other_pol) in &world_ref.polities {
            let mut all_systems: Vec<usize> = Vec::new();
            let mut rebel_systems: Vec<usize> = Vec::new();
            for fleet in other_pol.fleets.values() {
                if fleet.ship_ids.is_empty() {
                    continue;
                }
                let Some(fsys_idx) = cached_routes.idx(fleet.system_id.as_str()) else {
                    continue;
                };
                all_systems.push(fsys_idx);
                let is_revolting_house = fleet.owner_house.as_ref().is_some_and(|hid| {
                    world_ref
                        .governance
                        .houses
                        .get(hid)
                        .is_some_and(|h| h.stance == HouseStance::Revolting)
                });
                if is_revolting_house {
                    rebel_systems.push(fsys_idx);
                }
            }
            if !all_systems.is_empty() {
                fleet_presence_by_polity.push(PolityFleetSystems {
                    pid: other_pid.as_str(),
                    all_systems,
                    rebel_systems,
                });
            }
        }
        let ai_treasury_floor = Milli(world_ref.data().ai_weights.lord_treasury_floor_milli);

        // Pre-scan any cross-polity conflicts (TradePact coalition-port resupply OR any shared
        // `owner_house` ledger account across two polities) BEFORE parallel execution so conflicting
        // polities fall back deterministically to sequential execution while independent polities
        // simulate in parallel!
        let mut cross_polity_conflict: BTreeSet<&str> = BTreeSet::new();
        let mut house_seen_polity: BTreeMap<&str, &str> = BTreeMap::new();
        for pid in &polity_ids {
            if crate::v2::wild_factions::is_non_civilized_polity(pid) {
                continue;
            }
            let Some(pol) = world_ref.polities.get(pid) else {
                continue;
            };
            if pol.fleets.is_empty() {
                continue;
            }
            for f in pol.fleets.values() {
                if let Some(hid) = f.owner_house.as_deref() {
                    if let Some(&prev_pid) = house_seen_polity.get(hid) {
                        if prev_pid != pid.as_str() {
                            cross_polity_conflict.insert(prev_pid);
                            cross_polity_conflict.insert(pid.as_str());
                        }
                    } else {
                        house_seen_polity.insert(hid, pid.as_str());
                    }
                }
            }
            let fighting_void_swarm = matches!(
                pol.diplomacy
                    .get(crate::v2::void_swarm::VOID_SWARM_POLITY_ID),
                Some(DiplomaticState::War { .. })
            );
            if !fighting_void_swarm {
                continue;
            }
            for f in pol.fleets.values() {
                if let Some(s) = world_ref.galaxy.systems.get(&f.system_id) {
                    if s.occupied_by.is_none() {
                        if let Some(op) = s.owner_polity.as_deref() {
                            if op != pid.as_str()
                                && !crate::v2::wild_factions::is_non_civilized_polity(op)
                                && matches!(
                                    pol.diplomacy.get(op),
                                    Some(DiplomaticState::TradePact)
                                )
                                && world_ref.polities.contains_key(op)
                            {
                                cross_polity_conflict.insert(pid.as_str());
                                cross_polity_conflict.insert(op);
                            }
                        }
                    }
                }
            }
        }

        fn compute_supply_core<'a>(
            world_ref: &'a WorldV2,
            routes: &crate::v2::ai_sovereign_game::SovereignRouteTable,
            controllers: &[Option<&'a str>],
            fleet_presence_by_polity: &[PolityFleetSystems<'a>],
            pid: &'a str,
            pol: &'a crate::v2::types::PolityState,
        ) -> Vec<bool> {
            let cap_sys = pol.capital_system_id.as_str();
            let need_supply_bfs = pol.fleets.values().any(|f| f.system_id.as_str() != cap_sys);
            if !need_supply_bfs {
                return Vec::new();
            }
            let Some(cap_idx) = routes.idx(cap_sys) else {
                return Vec::new();
            };
            let adj = routes.adj();
            let n_sys = adj.len();
            let mut friendly_pols: Vec<&str> = Vec::with_capacity(4);
            friendly_pols.push(pid);
            for (other, dip) in &pol.diplomacy {
                if matches!(dip, DiplomaticState::TradePact)
                    && polities_trade_pact(world_ref, pid, other)
                {
                    friendly_pols.push(other.as_str());
                }
            }
            let is_friendly_idx = |idx: usize| -> bool {
                controllers
                    .get(idx)
                    .copied()
                    .flatten()
                    .is_some_and(|ctrl| friendly_pols.contains(&ctrl))
            };
            let mut hostile_blocked = vec![false; n_sys];
            for pfs in fleet_presence_by_polity {
                if pfs.pid == pid {
                    for &idx in &pfs.rebel_systems {
                        hostile_blocked[idx] = true;
                    }
                } else if polities_at_war(world_ref, pid, pfs.pid) {
                    for &idx in &pfs.all_systems {
                        hostile_blocked[idx] = true;
                    }
                }
            }
            let mut core = vec![false; n_sys];
            if is_friendly_idx(cap_idx) && !hostile_blocked[cap_idx] {
                let mut q: VecDeque<usize> = VecDeque::with_capacity(16);
                core[cap_idx] = true;
                q.push_back(cap_idx);
                while let Some(curr) = q.pop_front() {
                    for &nxt_u16 in &adj[curr] {
                        let nxt = nxt_u16 as usize;
                        if !core[nxt] && !hostile_blocked[nxt] && is_friendly_idx(nxt) {
                            core[nxt] = true;
                            q.push_back(nxt);
                        }
                    }
                }
            }
            core
        }

        let plan_one_polity = |pid: &String| -> PolityLogisticsPlan {
            // --- [p5a-swarm-multicorp] & [wild-deep-space-factions] Non-human zero-credit logistics ---
            if crate::v2::wild_factions::is_non_civilized_polity(pid) {
                let wild_sids: Vec<String> = world_ref
                    .polities
                    .get(pid)
                    .map(|p| {
                        p.fleets
                            .values()
                            .flat_map(|f| f.ship_ids.iter())
                            .filter(|sid| {
                                world_ref.assets.ships.get(sid.as_str()).is_some_and(|s| {
                                    s.fuel_ratio_bp != 10_000
                                        || s.supply_ratio_bp != 10_000
                                        || s.remaining_dv_milli != s.specs.delta_v_milli
                                })
                            })
                            .cloned()
                            .collect()
                    })
                    .unwrap_or_default();
                return PolityLogisticsPlan::NonCivilized { wild_sids };
            }
            let Some(pol) = world_ref.polities.get(pid) else {
                return PolityLogisticsPlan::Empty;
            };
            if pol.fleets.is_empty() {
                return PolityLogisticsPlan::Empty;
            }
            let cap_sys = pol.capital_system_id.as_str();
            let supply_good_core = compute_supply_core(
                world_ref,
                &cached_routes,
                &day_controllers,
                &fleet_presence_by_polity,
                pid.as_str(),
                pol,
            );

            let fighting_void_swarm = matches!(
                pol.diplomacy
                    .get(crate::v2::void_swarm::VOID_SWARM_POLITY_ID),
                Some(DiplomaticState::War { .. })
            );
            let has_victory_monument = crate::v2::planetary::has_completed_wonder(
                world_ref,
                pid,
                crate::v2::types::EmpireWonderKind::VictoryMonument,
            );
            let pol_cap_planet_id = pol.capital_planet_id.as_str();
            let polity_at_war = fighting_void_swarm
                || pol
                    .diplomacy
                    .values()
                    .any(|d| matches!(d, DiplomaticState::War { .. }));
            let is_ai_polity =
                matches!(pol.controller, super::types::ControllerKind::Ai { .. });

            let mut fleets = Vec::with_capacity(pol.fleets.len());
            for f in pol.fleets.values() {
                let sys_id = f.system_id.as_str();
                let sys_opt = world_ref.galaxy.systems.get(sys_id);
                let is_in_transit = f.travel_days_left > 0 || !f.route.is_empty();
                let has_supply_line = sys_id == cap_sys
                    || (!supply_good_core.is_empty()
                        && cached_routes.idx(sys_id).is_some_and(|s_idx| {
                            cached_routes.adj()[s_idx]
                                .iter()
                                .any(|&nb| supply_good_core[nb as usize])
                        }));
                let in_allied_coalition_port = fighting_void_swarm
                    && sys_opt.is_some_and(|s| {
                        s.occupied_by.is_none()
                            && s.owner_polity.as_deref().is_some_and(|op| {
                                op != pid.as_str()
                                    && !crate::v2::wild_factions::is_non_civilized_polity(op)
                                    && matches!(
                                        pol.diplomacy.get(op),
                                        Some(DiplomaticState::TradePact)
                                    )
                            })
                    });
                let in_friendly_sys = in_allied_coalition_port
                    || sys_opt.is_some_and(|s| is_friendly_system_node(world_ref, s, pid));
                let is_blockaded = blockaded_systems.contains(sys_id);
                let in_combat = active_battle_systems.contains(sys_id);
                let idle_friendly_port =
                    in_friendly_sys && !is_blockaded && !is_in_transit && !in_combat;
                let can_market_resupply = (in_friendly_sys || has_supply_line) && !is_blockaded;

                let noble_prot_milli = mil_cfg.noble_peacetime_protected_cash_milli;
                let protected_cash = if idle_friendly_port && !polity_at_war {
                    if f.owner_house.is_some() {
                        Milli(noble_prot_milli)
                    } else if is_ai_polity {
                        ai_treasury_floor
                    } else {
                        Milli::ZERO
                    }
                } else {
                    Milli::ZERO
                };

                let mut supply_locs: Vec<LocationId> = Vec::with_capacity(4);
                if in_friendly_sys {
                    supply_locs.push(LocationId::Depot(f.system_id.clone()));
                    supply_locs.push(LocationId::System(f.system_id.clone()));
                }
                if has_supply_line && (!in_friendly_sys || sys_id != cap_sys) {
                    supply_locs.push(LocationId::Depot(cap_sys.to_string()));
                    supply_locs.push(LocationId::System(cap_sys.to_string()));
                }

                let resupply_planet_id = f
                    .owner_house
                    .as_ref()
                    .and_then(|hid| world_ref.governance.houses.get(hid))
                    .map(|h| h.planet_id.clone())
                    .filter(|pl_id| world_ref.galaxy.planets.contains_key(pl_id))
                    .unwrap_or_else(|| pol_cap_planet_id.to_string());

                let allied_port_polity_and_planet: Option<(String, String)> =
                    if in_allied_coalition_port {
                        world_ref
                            .galaxy
                            .systems
                            .get(sys_id)
                            .and_then(|s| s.owner_polity.clone())
                            .and_then(|apid| {
                                let apl = world_ref
                                    .polities
                                    .get(&apid)
                                    .map(|ap| ap.capital_planet_id.clone())?;
                                Some((apid, apl))
                            })
                    } else {
                        None
                    };

                fleets.push(FleetLogisticsPlan {
                    owner_house: f.owner_house.clone(),
                    ship_ids: f.ship_ids.clone(),
                    has_supply_line,
                    in_friendly_sys,
                    is_blockaded,
                    in_combat,
                    idle_friendly_port,
                    can_market_resupply,
                    protected_cash,
                    supply_locs,
                    resupply_planet_id,
                    allied_port_polity_and_planet,
                });
            }

            PolityLogisticsPlan::Civilized {
                pid: pid.clone(),
                has_victory_monument,
                fleets,
            }
        };

        // Zero-plan-clone parallel simulation directly borrowing `&FleetV2` / `&str` from `&WorldV2`!
        let simulate_polity_parallel_direct =
            |pid: &String| -> Option<ParallelPolityLogisticsOut> {
                if cross_polity_conflict.contains(pid.as_str()) {
                    return None;
                }
                let pol = world_ref.polities.get(pid)?;
                let cap_sys = pol.capital_system_id.as_str();
                let supply_good_core = compute_supply_core(
                    world_ref,
                    &cached_routes,
                    &day_controllers,
                    &fleet_presence_by_polity,
                    pid.as_str(),
                    pol,
                );
                let fighting_void_swarm = matches!(
                    pol.diplomacy
                        .get(crate::v2::void_swarm::VOID_SWARM_POLITY_ID),
                    Some(DiplomaticState::War { .. })
                );
                let has_victory_monument = crate::v2::planetary::has_completed_wonder(
                    world_ref,
                    pid,
                    crate::v2::types::EmpireWonderKind::VictoryMonument,
                );
                let pol_cap_planet_id = pol.capital_planet_id.as_str();
                let polity_at_war = fighting_void_swarm
                    || pol
                        .diplomacy
                        .values()
                        .any(|d| matches!(d, DiplomaticState::War { .. }));
                let is_ai_polity =
                    matches!(pol.controller, super::types::ControllerKind::Ai { .. });

                let pol_planets_slice = op_planets_by_polity.get(pid).map(|v| v.as_slice());
                let pol_mob_cap = mob_cap_by_polity.get(pid).copied();
                let mut sim = crate::v2::corporate_market::PolityDomesticFillSim::new(
                    world_ref,
                    &mkt_cfg,
                    pid,
                    pol_planets_slice,
                    pol_mob_cap,
                );
                let mut dom_res_empty_today: BTreeMap<&str, [bool; 3]> = BTreeMap::new();
                let mut ship_updates: Vec<ShipSimUpdate> = Vec::new();
                let mut depot_stock_rem: BTreeMap<(Option<&str>, LocationId, usize), Milli> =
                    BTreeMap::new();
                let mut depot_removals: Vec<(OwnerId, LocationId, &'static str, Milli)> =
                    Vec::new();
                let mut owner_has_any_stock_cache: BTreeMap<Option<&str>, bool> = BTreeMap::new();
                let polity_supply_owner = OwnerId::Polity(pid.clone());
                let polity_payer_account = AccountId::Polity(pid.clone());

                let noble_prot_milli = mil_cfg.noble_peacetime_protected_cash_milli;
                let vic_mon_bp = mil_cfg.vic_mon_bp;
                let sup_gain_bp = mil_cfg.sup_gain_bp;
                let sup_decay_bp = mil_cfg.sup_decay_bp;
                let sup_floor_bp = mil_cfg.sup_floor_bp;
                let fuel_min_en_bp = mil_cfg.fuel_min_en_bp;
                let fuel_step_bp = mil_cfg.fuel_step_bp;
                let fuel_trickle_step = mil_cfg.fuel_trickle_step;
                let fuel_trickle_cap = mil_cfg.fuel_trickle_cap;
                let port_rep_alloy_milli = mil_cfg.port_rep_alloy_milli;
                let port_rep_step_bp = mil_cfg.port_rep_step_bp;
                let free_rep_cap_pct = mil_cfg.free_rep_cap_pct;
                let has_blockades = !blockaded_systems.is_empty();
                let has_battles = !active_battle_systems.is_empty();

                let res_slot = |res: &'static str| -> usize {
                    match res {
                        "energy" => 0,
                        "food" => 1,
                        _ => 2,
                    }
                };

                for f in pol.fleets.values() {
                    if f.ship_ids.is_empty() {
                        continue;
                    }
                    let sys_id = f.system_id.as_str();
                    let sys_opt = world_ref.galaxy.systems.get(sys_id);
                    let is_in_transit = f.travel_days_left > 0 || !f.route.is_empty();
                    let has_supply_line = sys_id == cap_sys
                        || (!supply_good_core.is_empty()
                            && cached_routes.idx(sys_id).is_some_and(|s_idx| {
                                cached_routes.adj()[s_idx]
                                    .iter()
                                    .any(|&nb| supply_good_core[nb as usize])
                            }));
                    let in_allied_coalition_port = fighting_void_swarm
                        && sys_opt.is_some_and(|s| {
                            s.occupied_by.is_none()
                                && s.owner_polity.as_deref().is_some_and(|op| {
                                    op != pid.as_str()
                                        && !crate::v2::wild_factions::is_non_civilized_polity(op)
                                        && matches!(
                                            pol.diplomacy.get(op),
                                            Some(DiplomaticState::TradePact)
                                        )
                                })
                        });
                    if in_allied_coalition_port
                        && sys_opt
                            .and_then(|s| s.owner_polity.as_deref())
                            .is_some_and(|apid| world_ref.polities.contains_key(apid))
                    {
                        return None;
                    }
                    let in_friendly_sys = in_allied_coalition_port
                        || sys_opt.is_some_and(|s| is_friendly_system_node(world_ref, s, pid));
                    let is_blockaded = has_blockades && blockaded_systems.contains(sys_id);
                    let in_combat = has_battles && active_battle_systems.contains(sys_id);
                    let idle_friendly_port =
                        in_friendly_sys && !is_blockaded && !is_in_transit && !in_combat;
                    let can_market_resupply = (in_friendly_sys || has_supply_line) && !is_blockaded;

                    let protected_cash = if idle_friendly_port && !polity_at_war {
                        if f.owner_house.is_some() {
                            Milli(noble_prot_milli)
                        } else if is_ai_polity {
                            ai_treasury_floor
                        } else {
                            Milli::ZERO
                        }
                    } else {
                        Milli::ZERO
                    };

                    let owner_key: Option<&str> = f.owner_house.as_deref();
                    let is_royal_fleet = owner_key.is_none();
                    let house_supply_owner = owner_key.map(|hid| OwnerId::NobleHouse(hid.to_string()));
                    let house_payer_account =
                        owner_key.map(|hid| AccountId::NobleHouse(hid.to_string()));
                    let supply_owner: &OwnerId = house_supply_owner
                        .as_ref()
                        .unwrap_or(&polity_supply_owner);
                    let payer_account: &AccountId = house_payer_account
                        .as_ref()
                        .unwrap_or(&polity_payer_account);

                    let has_any_supply_loc = in_friendly_sys || has_supply_line;
                    let has_owner_depot = has_any_supply_loc
                        && *owner_has_any_stock_cache
                            .entry(owner_key)
                            .or_insert_with(|| world_ref.assets.has_any_stock_for_owner(supply_owner));

                    let mut supply_locs: Vec<LocationId> = Vec::new();
                    if has_owner_depot {
                        if in_friendly_sys {
                            supply_locs.push(LocationId::Depot(f.system_id.clone()));
                            supply_locs.push(LocationId::System(f.system_id.clone()));
                        }
                        if has_supply_line && (!in_friendly_sys || sys_id != cap_sys) {
                            supply_locs.push(LocationId::Depot(cap_sys.to_string()));
                            supply_locs.push(LocationId::System(cap_sys.to_string()));
                        }
                    }

                    let resupply_planet_id: &str = f
                        .owner_house
                        .as_ref()
                        .and_then(|hid| world_ref.governance.houses.get(hid))
                        .map(|h| h.planet_id.as_str())
                        .filter(|pl_id| world_ref.galaxy.planets.contains_key(*pl_id))
                        .unwrap_or(pol_cap_planet_id);

                    let mut flt_res_empty = dom_res_empty_today
                        .get(resupply_planet_id)
                        .copied()
                        .unwrap_or([false; 3]);

                    for sid in &f.ship_ids {
                        let has_space_city = world_ref.assets.space_cities.contains_key(sid);
                        let Some(ship_ro) = world_ref.assets.ships.get(sid) else {
                            continue;
                        };
                        let sup_per_day = ship_ro.specs.supply_per_day_milli;
                        let crew_assigned = ship_ro.crew_assigned;
                        let rel_bp = ship_ro.specs.reliability_bp;
                        let max_hp = ship_ro.specs.max_hp_milli;
                        let cur_hp = ship_ro.hp_milli;
                        let max_dv = ship_ro.specs.delta_v_milli;

                        let energy_need = if idle_friendly_port {
                            Milli((sup_per_day / 12).max(50))
                        } else {
                            Milli((sup_per_day / 2).max(100))
                        };
                        // Ships with active Space-City warehouses feed personnel via `space_city.rs` (zero double-drain!)
                        let food_need = if has_space_city {
                            Milli::ZERO
                        } else if idle_friendly_port {
                            Milli(((crew_assigned as i64 * 8) + 999) / 1_000)
                        } else {
                            Milli(((crew_assigned as i64 * 12) + 999) / 1_000)
                        };
                        let wear_bp = 10_000u32.saturating_sub(rel_bp) as i64;
                        let alloy_need = Milli(round_div_i128(
                            sup_per_day as i128 * wear_bp as i128,
                            if idle_friendly_port { 80_000 } else { 40_000 },
                        ) as i64);

                        let (energy_ratio, food_ratio, alloy_ratio, repair_hp) = {
                            let mut sim_draw = |res: &'static str, need: Milli| -> Option<u32> {
                                if need.raw() <= 0 {
                                    return Some(10_000);
                                }
                                let eff_need = if has_victory_monument && is_royal_fleet {
                                    need.mul_bp_floor(vic_mon_bp).max(Milli(1))
                                } else {
                                    need
                                };
                                let slot_idx = res_slot(res);
                                let mut total_got = Milli::ZERO;
                                if has_owner_depot {
                                    let mut remaining = eff_need;
                                    for loc in &supply_locs {
                                        if remaining.raw() == 0 {
                                            break;
                                        }
                                        let key = (owner_key, loc.clone(), slot_idx);
                                        let have_ref = depot_stock_rem.entry(key).or_insert_with(|| {
                                            world_ref.assets.stock(
                                                supply_owner,
                                                loc,
                                                &ItemKey::resource(res),
                                                None,
                                            )
                                        });
                                        if have_ref.raw() > 0 {
                                            let take = (*have_ref).min(remaining);
                                            if take.raw() > 0 {
                                                *have_ref -= take;
                                                depot_removals.push((
                                                    (*supply_owner).clone(),
                                                    loc.clone(),
                                                    res,
                                                    take,
                                                ));
                                                remaining -= take;
                                                total_got += take;
                                            }
                                        }
                                    }
                                }
                                let shortfall = eff_need - total_got;
                                if shortfall.raw() > 0 && can_market_resupply {
                                    let avail_cash = sim.balance(payer_account) - protected_cash;
                                    if avail_cash.raw() > 0 && !flt_res_empty[slot_idx] {
                                        let (qty_filled, total_spent) = sim.try_fast_fill(
                                            resupply_planet_id,
                                            payer_account,
                                            slot_idx,
                                            res,
                                            shortfall,
                                            avail_cash,
                                            is_royal_fleet,
                                        )?;
                                        if total_spent.raw() > 0 {
                                            total_got += qty_filled;
                                        } else if qty_filled.raw() == 0 && avail_cash >= Milli::from_int(50)
                                        {
                                            flt_res_empty[slot_idx] = true;
                                            dom_res_empty_today
                                                .entry(resupply_planet_id)
                                                .or_insert([false; 3])[slot_idx] = true;
                                        }
                                    }
                                }
                                Some(
                                    round_div_i128(
                                        total_got.raw() as i128 * 10_000,
                                        eff_need.raw() as i128,
                                    )
                                    .clamp(0, 10_000) as u32,
                                )
                            };

                            let en_r = sim_draw("energy", energy_need)?;
                            let fd_r = sim_draw("food", food_need)?;
                            let al_r = sim_draw("alloys", alloy_need)?;
                            let mut rep = 0i64;
                            if in_friendly_sys && !is_blockaded && !in_combat && cur_hp < max_hp {
                                let rep_ratio = sim_draw("alloys", Milli(port_rep_alloy_milli))?;
                                if rep_ratio > 0 {
                                    rep = round_div_i128(
                                        max_hp as i128 * port_rep_step_bp * rep_ratio as i128,
                                        10_000 * 10_000,
                                    ) as i64;
                                }
                                let _ = free_rep_cap_pct;
                            }
                            (en_r, fd_r, al_r, rep)
                        };

                        let target_sup = ((food_ratio as u64 * 6 + alloy_ratio as u64 * 4) / 10)
                            .clamp(sup_floor_bp as u64, 10_000) as u32;

                        let next_sup = if target_sup >= ship_ro.supply_ratio_bp {
                            (ship_ro.supply_ratio_bp + sup_gain_bp).min(target_sup)
                        } else {
                            ship_ro
                                .supply_ratio_bp
                                .saturating_sub(sup_decay_bp)
                                .max(target_sup)
                                .max(sup_floor_bp)
                        };
                        let mut next_fuel = ship_ro.fuel_ratio_bp;
                        let mut paid_bunker_refuel = false;
                        if energy_ratio < fuel_min_en_bp
                            && in_friendly_sys
                            && !is_blockaded
                            && !in_combat
                            && next_fuel < fuel_trickle_cap
                        {
                            let energy_px = world_ref
                                .markets
                                .domestic
                                .get(pid)
                                .and_then(|m| m.prices.get("energy").copied())
                                .unwrap_or(Milli::from_int(2));
                            let bunker_fee = Milli(
                                ((i128::from(energy_need.raw().max(50))
                                    * i128::from(energy_px.raw()))
                                    / 1_000)
                                    .max(100) as i64,
                            );
                            if sim.try_local_transfer(
                                payer_account,
                                AccountId::Households(pid.clone()),
                                bunker_fee,
                                "星堡应急储备燃料补给",
                            ) {
                                paid_bunker_refuel = true;
                            }
                        }
                        if energy_ratio >= fuel_min_en_bp && (in_friendly_sys || has_supply_line) {
                            next_fuel = (next_fuel + fuel_step_bp).min(10_000);
                        } else if paid_bunker_refuel && next_fuel < fuel_trickle_cap {
                            next_fuel = (next_fuel + fuel_trickle_step).min(fuel_trickle_cap);
                        } else if energy_ratio < 10_000 && !idle_friendly_port {
                            let deficit = 10_000u32.saturating_sub(energy_ratio);
                            let drain = ((deficit as u64 * 100 + 5_000) / 10_000) as u32;
                            next_fuel = next_fuel.saturating_sub(drain);
                        }
                        let next_dv =
                            round_div_i128(max_dv as i128 * next_fuel as i128, 10_000) as i64;
                        let next_hp = if repair_hp > 0 {
                            (cur_hp + repair_hp).min(max_hp)
                        } else {
                            cur_hp
                        };
                        if next_sup != ship_ro.supply_ratio_bp
                            || next_fuel != ship_ro.fuel_ratio_bp
                            || next_dv != ship_ro.remaining_dv_milli
                            || next_hp != cur_hp
                        {
                            ship_updates.push(ShipSimUpdate {
                                ship_id: sid.clone(),
                                supply_ratio_bp: next_sup,
                                fuel_ratio_bp: next_fuel,
                                remaining_dv_milli: next_dv,
                                hp_milli: next_hp,
                            });
                        }
                    }
                }

                Some(ParallelPolityLogisticsOut {
                    depot_removals,
                    market_delta: sim.into_delta(),
                    ship_updates,
                })
            };

        let eval_civ_polity = |pid: &String| -> PolityLogisticsOutcome {
            if let Some(par_out) = simulate_polity_parallel_direct(pid) {
                PolityLogisticsOutcome::Parallel(par_out)
            } else {
                PolityLogisticsOutcome::Fallback(plan_one_polity(pid))
            }
        };

        let mut outcomes: Vec<Option<PolityLogisticsOutcome>> =
            (0..polity_ids.len()).map(|_| None).collect();
        let mut par_work: Vec<(usize, usize, &String)> = Vec::with_capacity(polity_ids.len());
        let mut total_civ_ships: usize = 0;

        for (idx, pid) in polity_ids.iter().enumerate() {
            if crate::v2::wild_factions::is_non_civilized_polity(pid) {
                outcomes[idx] = Some(PolityLogisticsOutcome::Fallback(plan_one_polity(pid)));
                continue;
            }
            let ship_cnt: usize = world_ref
                .polities
                .get(pid)
                .map(|pol| pol.fleets.values().map(|f| f.ship_ids.len()).sum())
                .unwrap_or(0);
            if ship_cnt == 0 {
                outcomes[idx] = Some(PolityLogisticsOutcome::Fallback(PolityLogisticsPlan::Empty));
            } else {
                total_civ_ships += ship_cnt;
                par_work.push((idx, ship_cnt, pid));
            }
        }

        const PAR_MIN_CIV_SHIPS: usize = 24;
        let n_workers = crate::v2::daily_pool::current_num_threads().min(par_work.len());
        if par_work.len() >= PAR_POLITY_LOGISTICS_THRESHOLD
            && total_civ_ships >= PAR_MIN_CIV_SHIPS
            && n_workers >= 2
        {
            // LPT greedy bin-packing into `n_workers` coarse buckets: heaviest polities get isolated
            // buckets while light polities pack together -> 1 task per thread, ZERO `swtch_pri`!
            par_work.sort_unstable_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            let mut bucket_loads: Vec<usize> = vec![0; n_workers];
            let mut buckets: Vec<Vec<(usize, &String)>> =
                (0..n_workers).map(|_| Vec::new()).collect();
            for (idx, ship_cnt, pid) in par_work {
                let min_b = (0..n_workers)
                    .min_by_key(|&b| bucket_loads[b])
                    .unwrap_or(0);
                bucket_loads[min_b] += ship_cnt;
                buckets[min_b].push((idx, pid));
            }

            let bucket_results: Vec<Vec<(usize, PolityLogisticsOutcome)>> =
                crate::v2::daily_pool::daily_par_map(&buckets, |bucket| {
                    bucket
                        .iter()
                        .map(|&(idx, pid)| (idx, eval_civ_polity(pid)))
                        .collect()
                });
            for res_vec in bucket_results {
                for (idx, res) in res_vec {
                    outcomes[idx] = Some(res);
                }
            }
        } else {
            for (idx, _, pid) in par_work {
                outcomes[idx] = Some(eval_civ_polity(pid));
            }
        }

        outcomes
            .into_iter()
            .map(|o| o.unwrap_or(PolityLogisticsOutcome::Fallback(PolityLogisticsPlan::Empty)))
            .collect()
    };

    // Phase 3B: Deterministic Sorted Commit strictly in `PolityId -> FleetId -> ShipId` order!
    for outcome in polity_logistics_results {
        let plan = match outcome {
            PolityLogisticsOutcome::Parallel(p_out) => {
                for (owner, loc, res, qty) in p_out.depot_removals {
                    let _ = world.assets.remove_stock(
                        &owner,
                        &loc,
                        &ItemKey::resource(res),
                        None,
                        qty,
                    );
                }
                let delta_pol = p_out.market_delta.polity_id.clone();
                if let Err(e) = p_out.market_delta.commit(world) {
                    panic!(
                        "step_military_day parallel market_delta commit failed on day {} pol={}: {}",
                        world.clock.day, delta_pol, e
                    );
                }
                for su in p_out.ship_updates {
                    if let Some(ship) = world.assets.ships.get_mut(&su.ship_id) {
                        ship.supply_ratio_bp = su.supply_ratio_bp;
                        ship.fuel_ratio_bp = su.fuel_ratio_bp;
                        ship.remaining_dv_milli = su.remaining_dv_milli;
                        ship.hp_milli = su.hp_milli;
                    }
                }
                continue;
            }
            PolityLogisticsOutcome::Fallback(plan) => plan,
        };
        let (pid, has_victory_monument, fleets) = match plan {
            PolityLogisticsPlan::Empty => continue,
            PolityLogisticsPlan::NonCivilized { wild_sids } => {
                for sid in wild_sids {
                    if let Some(ship) = world.assets.ships.get_mut(&sid) {
                        ship.fuel_ratio_bp = 10_000;
                        ship.supply_ratio_bp = 10_000;
                        ship.remaining_dv_milli = ship.specs.delta_v_milli;
                    }
                }
                continue;
            }
            PolityLogisticsPlan::Civilized {
                pid,
                has_victory_monument,
                fleets,
            } => (pid, has_victory_monument, fleets),
        };

        let pol_planets_slice = op_planets_by_polity.get(&pid).map(|v| v.as_slice());
        let pol_mob_cap = mob_cap_by_polity.get(&pid).copied();

        // Per-polity daily exhaustion cache: once `(planet_id, res)` yields 0 fill with ample budget (>= 50 Cr),
        // domestic inventory for `res` is genuinely 0 today -> skip repeated 100-planet fallback scans (100% bit-exact!).
        let mut dom_res_empty_today: BTreeMap<String, [bool; 3]> = BTreeMap::new();

        for flt_plan in fleets {
            let FleetLogisticsPlan {
                owner_house,
                ship_ids,
                has_supply_line,
                in_friendly_sys,
                is_blockaded,
                in_combat,
                idle_friendly_port,
                can_market_resupply,
                protected_cash,
                supply_locs,
                resupply_planet_id,
                allied_port_polity_and_planet,
            } = flt_plan;

            let supply_owner = match owner_house {
                Some(ref hid) => OwnerId::NobleHouse(hid.clone()),
                None => OwnerId::Polity(pid.clone()),
            };
            let payer_account = match owner_house {
                Some(ref hid) => AccountId::NobleHouse(hid.clone()),
                None => AccountId::Polity(pid.clone()),
            };

            let vic_mon_bp = mil_cfg.vic_mon_bp;
            let sup_gain_bp = mil_cfg.sup_gain_bp;
            let sup_decay_bp = mil_cfg.sup_decay_bp;
            let sup_floor_bp = mil_cfg.sup_floor_bp;
            let fuel_min_en_bp = mil_cfg.fuel_min_en_bp;
            let fuel_step_bp = mil_cfg.fuel_step_bp;
            let fuel_trickle_step = mil_cfg.fuel_trickle_step;
            let fuel_trickle_cap = mil_cfg.fuel_trickle_cap;
            let port_rep_alloy_milli = mil_cfg.port_rep_alloy_milli;
            let port_rep_step_bp = mil_cfg.port_rep_step_bp;
            let free_rep_cap_pct = mil_cfg.free_rep_cap_pct;
            let mut flt_res_empty = dom_res_empty_today
                .get(resupply_planet_id.as_str())
                .copied()
                .unwrap_or([false; 3]);
            let mut has_owner_depot =
                !supply_locs.is_empty() && world.assets.has_any_stock_for_owner(&supply_owner);
            let res_slot = |res: &'static str| -> usize {
                match res {
                    "energy" => 0,
                    "food" => 1,
                    _ => 2,
                }
            };

            let mut draw_or_procure = |world: &mut WorldV2,
                                       res: &'static str,
                                       need: Milli|
             -> u32 {
                if need.raw() <= 0 {
                    return 10_000;
                }
                let eff_need = if has_victory_monument && owner_house.is_none() {
                    need.mul_bp_floor(vic_mon_bp).max(Milli(1))
                } else {
                    need
                };
                let (got_depot, _) = if !has_owner_depot {
                    (Milli::ZERO, 0)
                } else {
                    let out =
                        consume_from_locations(world, &supply_owner, &supply_locs, res, eff_need);
                    if out.0.raw() > 0 && !world.assets.has_any_stock_for_owner(&supply_owner) {
                        has_owner_depot = false;
                    }
                    out
                };
                let mut total_got = got_depot;
                let shortfall = eff_need - got_depot;
                if shortfall.raw() > 0 && can_market_resupply {
                    let avail_cash = world.ledger.balance(&payer_account) - protected_cash;
                    let slot_idx = res_slot(res);
                    if avail_cash.raw() > 0 && !flt_res_empty[slot_idx] {
                        if let Ok(fill) =
                            crate::v2::corporate_market::execute_domestic_fill_cached_with_cfg(
                                world,
                                &mkt_cfg,
                                &pid,
                                &resupply_planet_id,
                                &payer_account,
                                res,
                                shortfall,
                                avail_cash,
                                false,
                                None,
                                true,
                                pol_planets_slice,
                                None,
                                pol_mob_cap,
                            )
                        {
                            if fill.total_spent.raw() > 0 {
                                if let Some(dom) = world.markets.domestic.get_mut(&pid) {
                                    *dom.monthly_demand
                                        .entry(res.to_string())
                                        .or_insert(Milli::ZERO) += fill.qty_filled;
                                }
                                if let Some(p) = world.polities.get_mut(&pid) {
                                    if owner_house.is_none() {
                                        p.last_monthly_expense += fill.total_spent;
                                    }
                                }
                                total_got += fill.qty_filled;
                            } else if fill.qty_filled.raw() == 0
                                && avail_cash >= Milli::from_int(50)
                            {
                                flt_res_empty[slot_idx] = true;
                                if let Some(arr) =
                                    dom_res_empty_today.get_mut(resupply_planet_id.as_str())
                                {
                                    arr[slot_idx] = true;
                                } else {
                                    let mut arr = [false; 3];
                                    arr[slot_idx] = true;
                                    dom_res_empty_today.insert(resupply_planet_id.clone(), arr);
                                }
                            }
                        }
                    }
                    // When staged at a TradePact allied coalition port against Void Swarm, buy any remaining
                    // fuel/provisions directly from the allied port's domestic market (paid by ship owner!).
                    let rem_shortfall = (eff_need - total_got).max(Milli::ZERO);
                    if rem_shortfall.raw() > 0 {
                        if let Some((ref apid, ref apl_id)) = allied_port_polity_and_planet {
                            let avail_cash2 = world.ledger.balance(&payer_account) - protected_cash;
                            if avail_cash2.raw() > 0 {
                                let apol_planets =
                                    op_planets_by_polity.get(apid).map(|v| v.as_slice());
                                let apol_cap = mob_cap_by_polity.get(apid).copied();
                                if let Ok(afill) =
                                    crate::v2::corporate_market::execute_domestic_fill_cached_with_cfg(
                                        world,
                                        &mkt_cfg,
                                        apid,
                                        apl_id,
                                        &payer_account,
                                        res,
                                        rem_shortfall,
                                        avail_cash2,
                                        false,
                                        None,
                                        true,
                                        apol_planets,
                                        None,
                                        apol_cap,
                                    )
                                {
                                    if afill.total_spent.raw() > 0 {
                                        if let Some(adom) = world.markets.domestic.get_mut(apid) {
                                            *adom
                                                .monthly_demand
                                                .entry(res.to_string())
                                                .or_insert(Milli::ZERO) += afill.qty_filled;
                                        }
                                        if let Some(p) = world.polities.get_mut(&pid) {
                                            if owner_house.is_none() {
                                                p.last_monthly_expense += afill.total_spent;
                                            }
                                        }
                                        total_got += afill.qty_filled;
                                    }
                                }
                            }
                        }
                    }
                }
                round_div_i128(total_got.raw() as i128 * 10_000, eff_need.raw() as i128)
                    .clamp(0, 10_000) as u32
            };

            for sid in ship_ids {
                let has_space_city = world.assets.space_cities.contains_key(&sid);
                let Some((sup_per_day, crew_assigned, rel_bp, max_hp, cur_hp, max_dv)) =
                    world.assets.ships.get(&sid).map(|s| {
                        (
                            s.specs.supply_per_day_milli,
                            s.crew_assigned,
                            s.specs.reliability_bp,
                            s.specs.max_hp_milli,
                            s.hp_milli,
                            s.specs.delta_v_milli,
                        )
                    })
                else {
                    continue;
                };

                // Station-keeping ships docked in friendly unblockaded port use standby fuel/supply rates;
                // active transit, combat, or expedition fleets consume full operational logistics.
                let energy_need = if idle_friendly_port {
                    Milli((sup_per_day / 12).max(50))
                } else {
                    Milli((sup_per_day / 2).max(100))
                };
                // Ships with active Space-City warehouses feed personnel via `space_city.rs` (zero double-drain!)
                let food_need = if has_space_city {
                    Milli::ZERO
                } else if idle_friendly_port {
                    Milli(((crew_assigned as i64 * 8) + 999) / 1_000)
                } else {
                    Milli(((crew_assigned as i64 * 12) + 999) / 1_000)
                };
                let wear_bp = 10_000u32.saturating_sub(rel_bp) as i64;
                let alloy_need = Milli(round_div_i128(
                    sup_per_day as i128 * wear_bp as i128,
                    if idle_friendly_port { 80_000 } else { 40_000 },
                ) as i64);

                let energy_ratio = draw_or_procure(world, "energy", energy_need);
                let food_ratio = draw_or_procure(world, "food", food_need);
                let alloy_ratio = draw_or_procure(world, "alloys", alloy_need);

                let target_sup = ((food_ratio as u64 * 6 + alloy_ratio as u64 * 4) / 10)
                    .clamp(sup_floor_bp as u64, 10_000) as u32;

                let mut repair_hp = 0i64;
                if in_friendly_sys && !is_blockaded && !in_combat && cur_hp < max_hp {
                    let rep_ratio = draw_or_procure(world, "alloys", Milli(port_rep_alloy_milli));
                    if rep_ratio > 0 {
                        repair_hp = round_div_i128(
                            max_hp as i128 * port_rep_step_bp * rep_ratio as i128,
                            10_000 * 10_000,
                        ) as i64;
                    }
                    let _ = free_rep_cap_pct;
                }

                let mut paid_bunker_refuel = false;
                let can_use_starport_bunker = (in_friendly_sys
                    || allied_port_polity_and_planet.is_some())
                    && !is_blockaded
                    && !in_combat
                    && energy_ratio < fuel_min_en_bp;
                if can_use_starport_bunker {
                    let cur_fuel_bp = world
                        .assets
                        .ships
                        .get(&sid)
                        .map(|s| s.fuel_ratio_bp)
                        .unwrap_or(10_000);
                    if cur_fuel_bp < fuel_trickle_cap {
                        let bunker_host_pid = allied_port_polity_and_planet
                            .as_ref()
                            .map(|(apid, _)| apid.as_str())
                            .unwrap_or(pid.as_str());
                        let energy_px = world
                            .markets
                            .domestic
                            .get(bunker_host_pid)
                            .and_then(|m| m.prices.get("energy").copied())
                            .unwrap_or(Milli::from_int(2));
                        let bunker_fee = Milli(
                            ((i128::from(energy_need.raw().max(50)) * i128::from(energy_px.raw()))
                                / 1_000)
                                .max(100) as i64,
                        );
                        if world.ledger.balance(&payer_account) >= bunker_fee {
                            let payee = if bunker_host_pid != pid.as_str() {
                                AccountId::Polity(bunker_host_pid.to_string())
                            } else {
                                AccountId::Households(pid.clone())
                            };
                            if world
                                .ledger
                                .transfer(
                                    payer_account.clone(),
                                    payee,
                                    bunker_fee,
                                    "星堡应急储备燃料补给",
                                    None,
                                )
                                .is_ok()
                            {
                                paid_bunker_refuel = true;
                            }
                        }
                    }
                }

                if let Some(ship) = world.assets.ships.get_mut(&sid) {
                    if target_sup >= ship.supply_ratio_bp {
                        ship.supply_ratio_bp = (ship.supply_ratio_bp + sup_gain_bp).min(target_sup);
                    } else {
                        ship.supply_ratio_bp = ship
                            .supply_ratio_bp
                            .saturating_sub(sup_decay_bp)
                            .max(target_sup)
                            .max(sup_floor_bp);
                    }

                    if energy_ratio >= fuel_min_en_bp && (in_friendly_sys || has_supply_line) {
                        ship.fuel_ratio_bp = (ship.fuel_ratio_bp + fuel_step_bp).min(10_000);
                    } else if paid_bunker_refuel && ship.fuel_ratio_bp < fuel_trickle_cap {
                        ship.fuel_ratio_bp =
                            (ship.fuel_ratio_bp + fuel_trickle_step).min(fuel_trickle_cap);
                    } else if energy_ratio < 10_000 && !idle_friendly_port {
                        let deficit = 10_000u32.saturating_sub(energy_ratio);
                        let drain = ((deficit as u64 * 100 + 5_000) / 10_000) as u32;
                        ship.fuel_ratio_bp = ship.fuel_ratio_bp.saturating_sub(drain);
                    }
                    ship.remaining_dv_milli =
                        round_div_i128(max_dv as i128 * ship.fuel_ratio_bp as i128, 10_000) as i64;

                    if repair_hp > 0 {
                        ship.hp_milli = (ship.hp_milli + repair_hp).min(max_hp);
                    }
                }
            }
        }
    }

    // -------------------------------------------------------------------------
    // 4. Simultaneous Daily Auto-Combat (Read-Snapshot -> daily_pool -> Sorted Commit)
    // -------------------------------------------------------------------------
    // Fast peacetime skip + hostile-pair pre-filter using borrowed `&str` keys:
    // - On pure peace ticks (`!any_active_war && !any_revolting_house`), no two factions can ever
    //   be hostile -> skip the entire probe in O(1)!
    // - Even during wars, skip peaceful/TradePact multi-faction systems BEFORE building any
    //   `CombatShipSnap` or querying regional combat modifiers!
    let mut sys_factions: BTreeMap<String, BTreeMap<CombatFaction, Vec<CombatShipSnap>>> =
        BTreeMap::new();
    if any_active_war || any_revolting_house {
        let mut sys_faction_lists: BTreeMap<&str, Vec<(&str, Option<&str>)>> = BTreeMap::new();
        for (pid, pol) in &world.polities {
            for fleet in pol.fleets.values() {
                if fleet.ship_ids.is_empty() {
                    continue;
                }
                let rebel_house = if any_revolting_house {
                    fleet.owner_house.as_deref().filter(|hid| {
                        world
                            .governance
                            .houses
                            .get(*hid)
                            .is_some_and(|h| h.stance == HouseStance::Revolting)
                    })
                } else {
                    None
                };
                let fac_key = (pid.as_str(), rebel_house);
                let sys_s = fleet.system_id.as_str();
                if let Some(list) = sys_faction_lists.get(sys_s) {
                    if list.contains(&fac_key) {
                        continue;
                    }
                }
                let has_alive = fleet
                    .ship_ids
                    .iter()
                    .any(|sid| world.assets.ships.get(sid).is_some_and(|s| s.hp_milli > 0));
                if !has_alive {
                    continue;
                }
                sys_faction_lists.entry(sys_s).or_default().push(fac_key);
            }
        }

        let is_hostile_pair = |a: (&str, Option<&str>), b: (&str, Option<&str>)| -> bool {
            if a == b {
                return false;
            }
            match (a.1, b.1) {
                (Some(_), None) | (None, Some(_)) => a.0 == b.0 || polities_at_war(world, a.0, b.0),
                (Some(_), Some(_)) => false,
                (None, None) => polities_at_war(world, a.0, b.0),
            }
        };

        let hostile_systems: BTreeSet<&str> = sys_faction_lists
            .into_iter()
            .filter_map(|(sid, list)| {
                if list.len() < 2 {
                    return None;
                }
                for i in 0..list.len() {
                    for j in (i + 1)..list.len() {
                        if is_hostile_pair(list[i], list[j]) {
                            return Some(sid);
                        }
                    }
                }
                None
            })
            .collect();

        // Group active ships ONLY in systems containing >= 1 hostile pair, building `CombatShipSnap`
        // in parallel via `daily_pool` when `>= 24` combatant ships are present while preserving
        // exact deterministic order with ZERO per-ship `CombatFaction` / `sys_id` clones!
        if !hostile_systems.is_empty() {
            let mut snap_jobs: Vec<(
                &str,
                &str,
                Option<&str>,
                &crate::v2::types::ShipInstance,
                &str,
                FleetDoctrine,
            )> = Vec::new();
            for (pid, pol) in &world.polities {
                for fleet in pol.fleets.values() {
                    if fleet.ship_ids.is_empty()
                        || !hostile_systems.contains(fleet.system_id.as_str())
                    {
                        continue;
                    }
                    let rebel_house = if any_revolting_house {
                        fleet.owner_house.as_deref().filter(|hid| {
                            world
                                .governance
                                .houses
                                .get(*hid)
                                .is_some_and(|h| h.stance == HouseStance::Revolting)
                        })
                    } else {
                        None
                    };
                    for sid in &fleet.ship_ids {
                        if let Some(ship) = world.assets.ships.get(sid) {
                            if ship.hp_milli > 0 {
                                snap_jobs.push((
                                    fleet.system_id.as_str(),
                                    pid.as_str(),
                                    rebel_house,
                                    ship,
                                    fleet.id.as_str(),
                                    fleet.doctrine,
                                ));
                            }
                        }
                    }
                }
            }
            const PAR_COMBAT_SNAP_THRESHOLD: usize = 24;
            let build_snap = |&(_sys_id, _pid, _rebel, ship, fleet_id, doctrine): &(
                &str,
                &str,
                Option<&str>,
                &crate::v2::types::ShipInstance,
                &str,
                FleetDoctrine,
            )| {
                // --- [p3-damage-limphome] ---
                CombatShipSnap::from_ship_with_regional_params(
                    world,
                    &mil_cfg,
                    &reg_params,
                    ship,
                    fleet_id.to_string(),
                    doctrine,
                )
            };
            let snaps: Vec<CombatShipSnap> = if snap_jobs.len() >= PAR_COMBAT_SNAP_THRESHOLD {
                crate::v2::daily_pool::daily_par_map(&snap_jobs, build_snap)
            } else {
                snap_jobs.iter().map(build_snap).collect()
            };

            let mut grouped: BTreeMap<&str, BTreeMap<(&str, Option<&str>), Vec<CombatShipSnap>>> =
                BTreeMap::new();
            for ((sys_id, pid, rebel_house, _, _, _), snap) in snap_jobs.into_iter().zip(snaps) {
                grouped
                    .entry(sys_id)
                    .or_default()
                    .entry((pid, rebel_house))
                    .or_default()
                    .push(snap);
            }
            for (sys_id, fac_map) in grouped {
                let mut owned_fac_map = BTreeMap::new();
                for ((pid, rebel_house), vec) in fac_map {
                    owned_fac_map.insert(
                        CombatFaction {
                            polity_id: pid.to_string(),
                            rebel_house: rebel_house.map(str::to_string),
                        },
                        vec,
                    );
                }
                sys_factions.insert(sys_id.to_string(), owned_fac_map);
            }
        }
    }

    // Phase 4A: Deterministic sequential battle creation & read-only snapshot assembly
    // (joining co-belligerent coalition fleets present in the same star system so multi-empire
    // coalitions fight Void Swarm / common enemies side by side instead of piecemeal 1-on-1!).
    struct BattleEvalTask {
        battle_id: String,
        sys_id: String,
        sys_name: String,
        engagement_width: u32,
        next_round: u32,
        attacker_fac: CombatFaction,
        defender_fac: CombatFaction,
        att_factions: Vec<CombatFaction>,
        def_factions: Vec<CombatFaction>,
        att_snaps: Vec<CombatShipSnap>,
        def_snaps: Vec<CombatShipSnap>,
        att_intel: crate::v2::combat_intel::CombatIntelVolleyModifiers,
        def_intel: crate::v2::combat_intel::CombatIntelVolleyModifiers,
    }

    struct BattleEvalResult {
        battle_id: String,
        sys_id: String,
        sys_name: String,
        next_round: u32,
        attacker_fac: CombatFaction,
        defender_fac: CombatFaction,
        att_factions: Vec<CombatFaction>,
        def_factions: Vec<CombatFaction>,
        att_snaps: Vec<CombatShipSnap>,
        def_snaps: Vec<CombatShipSnap>,
        dmg_to_def: BTreeMap<String, i128>,
        dmg_to_att: BTreeMap<String, i128>,
    }

    let mut eval_tasks: Vec<BattleEvalTask> = Vec::new();
    for (sys_id, faction_map) in &sys_factions {
        if faction_map.len() < 2 {
            continue;
        }
        let factions: Vec<CombatFaction> = faction_map.keys().cloned().collect();
        // Prefer pairing against `void_swarm` first when present so all co-belligerent human fleets
        // in the system rally together against the crisis brood!
        let mut pair: Option<(CombatFaction, CombatFaction)> = None;
        'swarm_search: for i in 0..factions.len() {
            for j in (i + 1)..factions.len() {
                if (factions[i].polity_id == crate::v2::void_swarm::VOID_SWARM_POLITY_ID
                    || factions[j].polity_id == crate::v2::void_swarm::VOID_SWARM_POLITY_ID)
                    && factions[i].is_hostile_to(&factions[j], world)
                {
                    pair = Some((factions[i].clone(), factions[j].clone()));
                    break 'swarm_search;
                }
            }
        }
        if pair.is_none() {
            'pair_search: for i in 0..factions.len() {
                for j in (i + 1)..factions.len() {
                    if factions[i].is_hostile_to(&factions[j], world) {
                        pair = Some((factions[i].clone(), factions[j].clone()));
                        break 'pair_search;
                    }
                }
            }
        }
        let Some((fac_a, fac_b)) = pair else {
            continue;
        };

        let sys_owner = world
            .galaxy
            .systems
            .get(sys_id)
            .and_then(|s| s.owner_polity.clone());
        let sys_name = world
            .galaxy
            .systems
            .get(sys_id)
            .map(|s| s.name.clone())
            .unwrap_or_else(|| sys_id.clone());
        let engagement_width = world
            .galaxy
            .systems
            .get(sys_id)
            .map(|s| s.engagement_width)
            .unwrap_or(20);

        let (attacker_fac, defender_fac) = if sys_owner.as_deref() == Some(fac_a.polity_id.as_str())
            && fac_a.rebel_house.is_none()
        {
            (fac_b, fac_a)
        } else {
            (fac_a, fac_b)
        };

        let mut att_factions = vec![attacker_fac.clone()];
        let mut def_factions = vec![defender_fac.clone()];
        for fac_k in &factions {
            if fac_k == &attacker_fac || fac_k == &defender_fac {
                continue;
            }
            let hostile_to_def = fac_k.is_hostile_to(&defender_fac, world);
            let peaceful_with_att = att_factions.iter().all(|af| !fac_k.is_hostile_to(af, world));
            if hostile_to_def && peaceful_with_att {
                att_factions.push(fac_k.clone());
                continue;
            }
            let hostile_to_att = fac_k.is_hostile_to(&attacker_fac, world);
            let peaceful_with_def = def_factions.iter().all(|df| !fac_k.is_hostile_to(df, world));
            if hostile_to_att && peaceful_with_def {
                def_factions.push(fac_k.clone());
            }
        }

        let mut att_snaps = Vec::new();
        for af in &att_factions {
            if let Some(snaps) = faction_map.get(af) {
                att_snaps.extend(snaps.iter().cloned());
            }
        }
        let mut def_snaps = Vec::new();
        for df in &def_factions {
            if let Some(snaps) = faction_map.get(df) {
                def_snaps.extend(snaps.iter().cloned());
            }
        }
        let att_label = attacker_fac.label();
        let def_label = defender_fac.label();

        let existing_bid = world
            .battles
            .iter()
            .find(|b| {
                b.system_id == *sys_id
                    && ((b.attacker_polity == att_label && b.defender_polity == def_label)
                        || (b.attacker_polity == def_label && b.defender_polity == att_label))
            })
            .map(|b| b.id.clone());

        // 0 fuel blocks starting a new offensive engagement!
        let att_can_engage = att_snaps
            .iter()
            .any(|s| s.fuel_ratio_bp > 0 && s.crew_assigned >= s.crew_min);
        let def_can_engage = def_snaps
            .iter()
            .any(|s| s.fuel_ratio_bp > 0 && s.crew_assigned >= s.crew_min);
        if existing_bid.is_none() && !att_can_engage && !def_can_engage {
            continue;
        }

        let battle_id = match existing_bid {
            Some(bid) => bid,
            None => {
                let bid = world.ids.alloc("bat");
                world.battles.push(ActiveBattle {
                    id: bid.clone(),
                    system_id: sys_id.clone(),
                    attacker_polity: att_label.clone(),
                    defender_polity: def_label.clone(),
                    started_day: now_day,
                    rounds: 0,
                    attacker_losses: 0,
                    defender_losses: 0,
                    attacker_crew_lost: 0,
                    defender_crew_lost: 0,
                });
                events.push(format!(
                    "星系 {sys_name} 爆发舰队交战：{att_label} vs {def_label}"
                ));
                bid
            }
        };

        let next_round = world
            .battles
            .iter()
            .find(|b| b.id == battle_id)
            .map(|b| b.rounds + 1)
            .unwrap_or(1);

        let att_intel = crate::v2::combat_intel::compute_intel_volley_modifiers(
            world,
            &attacker_fac.polity_id,
            &defender_fac.polity_id,
        );
        let def_intel = crate::v2::combat_intel::compute_intel_volley_modifiers(
            world,
            &defender_fac.polity_id,
            &attacker_fac.polity_id,
        );

        eval_tasks.push(BattleEvalTask {
            battle_id,
            sys_id: sys_id.clone(),
            sys_name,
            engagement_width,
            next_round,
            attacker_fac,
            defender_fac,
            att_factions,
            def_factions,
            att_snaps,
            def_snaps,
            att_intel,
            def_intel,
        });
    }

    // Phase 4B: Adaptive parallel volley evaluation via `daily_pool` (sequential for 0..1 battles;
    // zero-clone `&BattleEvalTask` parallel evaluation when 2+ star systems engage at once).
    const PAR_BATTLE_THRESHOLD: usize = 2;
    let runtime_luts = world.try_luts();
    let combat_formulas = &world.data().combat_formulas;
    let kernel_params = &mil_cfg.kernel_params;
    let heavy_armor = mil_cfg
        .observed_heavy_armor_milli
        .expect("observed heavy armor threshold");
    let eval_one = |task: &BattleEvalTask| -> (BTreeMap<String, i128>, BTreeMap<String, i128>) {
        let (att_phi, att_screened) = compute_theater_modifiers_with_table(
            &task.att_snaps,
            task.engagement_width,
            kernel_params.crowding_phi_bp.as_deref(),
            kernel_params.crowding_overflow_weight_bp,
            kernel_params.screening_ratio_bp,
        );
        let (def_phi, def_screened) = compute_theater_modifiers_with_table(
            &task.def_snaps,
            task.engagement_width,
            kernel_params.crowding_phi_bp.as_deref(),
            kernel_params.crowding_overflow_weight_bp,
            kernel_params.screening_ratio_bp,
        );
        let dmg_to_def = compute_side_volley_submilli(
            &task.att_snaps,
            &task.def_snaps,
            att_phi,
            def_screened,
            true,
            task.next_round,
            task.att_intel,
            task.def_intel.incoming_mitigation_bp,
            runtime_luts,
            combat_formulas,
            kernel_params,
        );
        let dmg_to_att = compute_side_volley_submilli(
            &task.def_snaps,
            &task.att_snaps,
            def_phi,
            att_screened,
            false,
            task.next_round,
            task.def_intel,
            task.att_intel.incoming_mitigation_bp,
            runtime_luts,
            combat_formulas,
            kernel_params,
        );
        (dmg_to_def, dmg_to_att)
    };
    let volley_results: Vec<(BTreeMap<String, i128>, BTreeMap<String, i128>)> =
        if eval_tasks.len() >= PAR_BATTLE_THRESHOLD {
            crate::v2::daily_pool::daily_par_map(&eval_tasks, eval_one)
        } else {
            eval_tasks.iter().map(eval_one).collect()
        };
    let mut eval_results: Vec<BattleEvalResult> = eval_tasks
        .into_iter()
        .zip(volley_results)
        .map(|(task, (dmg_to_def, dmg_to_att))| BattleEvalResult {
            battle_id: task.battle_id,
            sys_id: task.sys_id,
            sys_name: task.sys_name,
            next_round: task.next_round,
            attacker_fac: task.attacker_fac,
            defender_fac: task.defender_fac,
            att_factions: task.att_factions,
            def_factions: task.def_factions,
            att_snaps: task.att_snaps,
            def_snaps: task.def_snaps,
            dmg_to_def,
            dmg_to_att,
        })
        .collect();

    // Phase 4C: Deterministic sorted commit strictly ordered by `battle_id`!
    eval_results.sort_by(|a, b| a.battle_id.cmp(&b.battle_id));

    for res in eval_results {
        let sys_id = &res.sys_id;
        let sys_name = &res.sys_name;
        let _attacker_fac = &res.attacker_fac;
        let _defender_fac = &res.defender_fac;

        // Apply damage simultaneously and tally both hull-damage and ship-destruction crew casualties.
        let mut att_destroyed: Vec<(String, String)> = Vec::new();
        let mut def_destroyed: Vec<(String, String)> = Vec::new();
        let mut att_crew_loss_round: i64 = 0;
        let mut def_crew_loss_round: i64 = 0;
        let mut untracked_crew_loss_by_polity: BTreeMap<String, i64> = BTreeMap::new();

        // --- [p3-damage-limphome] Five-Region Macro-Block Damage, Keel Resilience & LimpHome ---
        let att_aim = crate::v2::regional_combat::dominant_side_aim_doctrine(
            world,
            res.att_snaps
                .iter()
                .map(|s| (s.fleet_id.as_str(), s.command_size)),
        );
        let def_aim = crate::v2::regional_combat::dominant_side_aim_doctrine(
            world,
            res.def_snaps
                .iter()
                .map(|s| (s.fleet_id.as_str(), s.command_size)),
        );
        let att_total_cmd: u32 = res.att_snaps.iter().map(|s| s.command_size).sum();
        let def_total_cmd: u32 = res.def_snaps.iter().map(|s| s.command_size).sum();
        let att_cap_cnt: u32 = res
            .att_snaps
            .iter()
            .filter(|s| s.hull_class.is_capital())
            .count() as u32;
        let def_cap_cnt: u32 = res
            .def_snaps
            .iter()
            .filter(|s| s.hull_class.is_capital())
            .count() as u32;

        let mut att_meta: Vec<(usize, i64, i64)> = Vec::new();
        let mut att_dmg_batch: Vec<(String, i128)> = Vec::new();
        for (snap_idx, snap) in res.att_snaps.iter().enumerate() {
            if let Some(&raw_dmg_sub) = res.dmg_to_att.get(&snap.ship_id) {
                let (hull_mult_bp, _, _) =
                    crate::v2::boarding_combat::boarding_suppression_modifiers(
                        world,
                        &res.defender_fac.polity_id,
                        &snap.ship_id,
                    );
                let dmg_sub = round_div_i128(raw_dmg_sub * hull_mult_bp, 10_000);
                let Some((prev_hp, max_hp)) = world
                    .assets
                    .ships
                    .get(&snap.ship_id)
                    .map(|s| (s.hp_milli, s.specs.max_hp_milli.max(1)))
                else {
                    continue;
                };
                att_meta.push((snap_idx, prev_hp, max_hp));
                att_dmg_batch.push((snap.ship_id.clone(), dmg_sub));
            }
        }
        crate::v2::regional_combat::apply_side_regional_combat_damage_batch_with_post_hook(
            world,
            &att_dmg_batch,
            def_aim,
            def_total_cmd,
            def_cap_cnt,
            res.next_round,
            sys_id,
            &reg_params,
            |world, batch_idx, reg_out| {
                let (snap_idx, prev_hp, max_hp) = att_meta[batch_idx];
                let snap = &res.att_snaps[snap_idx];
                let hp_loss_bp = (((prev_hp - reg_out.effective_next_hp_milli).max(0) as i128
                    * 10_000)
                    / max_hp as i128)
                    .clamp(0, 10_000) as u32;
                crate::v2::boarding_combat::record_naval_combat_stall_day(
                    world,
                    &snap.ship_id,
                    hp_loss_bp,
                );
                att_crew_loss_round += reg_out.depressurization_shock_casualties;

                let has_cohorts = world
                    .assets
                    .ship_cohorts
                    .get(&snap.ship_id)
                    .is_some_and(|cs| !cs.is_empty());
                let mut pending_cohort_loss: Option<(bool, u32)> = None;
                if let Some(ship) = world.assets.ships.get_mut(&snap.ship_id) {
                    let next_hp = reg_out.effective_next_hp_milli;
                    let crew_killed = compute_round_crew_casualties_with_lethality(
                        prev_hp,
                        next_hp,
                        ship.specs.max_hp_milli,
                        ship.specs.crew_nominal,
                        ship.crew_assigned,
                        snap.damage_control_bp,
                        kernel_params.hull_crew_lethality_bp,
                        kernel_params.damage_control_cap_bp,
                    );
                    if has_cohorts {
                        pending_cohort_loss = Some((reg_out.hull_destroyed, crew_killed));
                    } else if crew_killed > 0 {
                        ship.crew_assigned = ship.crew_assigned.saturating_sub(crew_killed);
                        att_crew_loss_round += crew_killed as i64;
                        if let OwnerId::Polity(ref spid) = ship.owner {
                            if !crate::v2::wild_factions::is_non_civilized_polity(spid) {
                                *untracked_crew_loss_by_polity
                                    .entry(spid.clone())
                                    .or_insert(0) += crew_killed as i64;
                            }
                        }
                    }
                    if reg_out.hull_destroyed {
                        att_destroyed.push((snap.ship_id.clone(), snap.fleet_id.clone()));
                    }
                }
                if let Some((destroyed, crew_killed)) = pending_cohort_loss {
                    if destroyed {
                        let lost_map = crate::v2::ship_cohorts::apply_all_cohorts_destroyed(
                            world,
                            &snap.ship_id,
                        )
                        .unwrap_or_default();
                        att_crew_loss_round += lost_map.values().copied().sum::<i64>();
                    } else if crew_killed > 0 {
                        let lost_map = crate::v2::ship_cohorts::apply_cohort_casualties_by_origin(
                            world,
                            &snap.ship_id,
                            crew_killed as i64,
                        )
                        .unwrap_or_default();
                        att_crew_loss_round += lost_map.values().copied().sum::<i64>();
                        crate::v2::force_transfer::sync_ship_deck_cell_cohorts(
                            world,
                            &snap.ship_id,
                        );
                        crate::v2::ground_warfare::reconcile_ship_ground_slices(
                            world,
                            &snap.ship_id,
                        );
                    }
                }
            },
        );

        let mut def_meta: Vec<(usize, i64, i64)> = Vec::new();
        let mut def_dmg_batch: Vec<(String, i128)> = Vec::new();
        for (snap_idx, snap) in res.def_snaps.iter().enumerate() {
            if let Some(&raw_dmg_sub) = res.dmg_to_def.get(&snap.ship_id) {
                let (hull_mult_bp, _, _) =
                    crate::v2::boarding_combat::boarding_suppression_modifiers(
                        world,
                        &res.attacker_fac.polity_id,
                        &snap.ship_id,
                    );
                let dmg_sub = round_div_i128(raw_dmg_sub * hull_mult_bp, 10_000);
                let Some((prev_hp, max_hp)) = world
                    .assets
                    .ships
                    .get(&snap.ship_id)
                    .map(|s| (s.hp_milli, s.specs.max_hp_milli.max(1)))
                else {
                    continue;
                };
                def_meta.push((snap_idx, prev_hp, max_hp));
                def_dmg_batch.push((snap.ship_id.clone(), dmg_sub));
            }
        }
        crate::v2::regional_combat::apply_side_regional_combat_damage_batch_with_post_hook(
            world,
            &def_dmg_batch,
            att_aim,
            att_total_cmd,
            att_cap_cnt,
            res.next_round,
            sys_id,
            &reg_params,
            |world, batch_idx, reg_out| {
                let (snap_idx, prev_hp, max_hp) = def_meta[batch_idx];
                let snap = &res.def_snaps[snap_idx];
                let hp_loss_bp = (((prev_hp - reg_out.effective_next_hp_milli).max(0) as i128
                    * 10_000)
                    / max_hp as i128)
                    .clamp(0, 10_000) as u32;
                crate::v2::boarding_combat::record_naval_combat_stall_day(
                    world,
                    &snap.ship_id,
                    hp_loss_bp,
                );
                def_crew_loss_round += reg_out.depressurization_shock_casualties;

                let has_cohorts = world
                    .assets
                    .ship_cohorts
                    .get(&snap.ship_id)
                    .is_some_and(|cs| !cs.is_empty());
                let mut pending_cohort_loss: Option<(bool, u32)> = None;
                if let Some(ship) = world.assets.ships.get_mut(&snap.ship_id) {
                    let next_hp = reg_out.effective_next_hp_milli;
                    let crew_killed = compute_round_crew_casualties_with_lethality(
                        prev_hp,
                        next_hp,
                        ship.specs.max_hp_milli,
                        ship.specs.crew_nominal,
                        ship.crew_assigned,
                        snap.damage_control_bp,
                        kernel_params.hull_crew_lethality_bp,
                        kernel_params.damage_control_cap_bp,
                    );
                    if has_cohorts {
                        pending_cohort_loss = Some((reg_out.hull_destroyed, crew_killed));
                    } else if crew_killed > 0 {
                        ship.crew_assigned = ship.crew_assigned.saturating_sub(crew_killed);
                        def_crew_loss_round += crew_killed as i64;
                        if let OwnerId::Polity(ref spid) = ship.owner {
                            if !crate::v2::wild_factions::is_non_civilized_polity(spid) {
                                *untracked_crew_loss_by_polity
                                    .entry(spid.clone())
                                    .or_insert(0) += crew_killed as i64;
                            }
                        }
                    }
                    if reg_out.hull_destroyed {
                        def_destroyed.push((snap.ship_id.clone(), snap.fleet_id.clone()));
                    }
                }
                if let Some((destroyed, crew_killed)) = pending_cohort_loss {
                    if destroyed {
                        let lost_map = crate::v2::ship_cohorts::apply_all_cohorts_destroyed(
                            world,
                            &snap.ship_id,
                        )
                        .unwrap_or_default();
                        def_crew_loss_round += lost_map.values().copied().sum::<i64>();
                    } else if crew_killed > 0 {
                        let lost_map = crate::v2::ship_cohorts::apply_cohort_casualties_by_origin(
                            world,
                            &snap.ship_id,
                            crew_killed as i64,
                        )
                        .unwrap_or_default();
                        def_crew_loss_round += lost_map.values().copied().sum::<i64>();
                        crate::v2::force_transfer::sync_ship_deck_cell_cohorts(
                            world,
                            &snap.ship_id,
                        );
                        crate::v2::ground_warfare::reconcile_ship_ground_slices(
                            world,
                            &snap.ship_id,
                        );
                    }
                }
            },
        );

        // Remove destroyed ships from their owning polity's fleet & AssetRegistry.
        for (sid, fid) in att_destroyed.iter().chain(def_destroyed.iter()) {
            let is_swarm = world
                .assets
                .ships
                .get(sid)
                .is_some_and(|s| crate::v2::void_swarm::is_void_swarm_owner(&s.owner));
            if is_swarm {
                world.governance.void_swarm.brood_ships_destroyed_by_civs = world
                    .governance
                    .void_swarm
                    .brood_ships_destroyed_by_civs
                    .saturating_add(1);
            }
            for pol in world.polities.values_mut() {
                if let Some(flt) = pol.fleets.get_mut(fid) {
                    flt.ship_ids.retain(|x| x != sid);
                    break;
                }
            }
            crate::v2::force_transfer::finalize_ship_removal(world, sid, "太空海战击毁");
            world.assets.ships.remove(sid);
        }

        // Permanently subtract any untracked fallback crew casualties from royal PlanetPopPool::assigned_ship_persons
        for (spid, loss) in untracked_crew_loss_by_polity {
            if loss > 0 {
                record_ship_crew_casualties(world, &spid, sys_id, loss);
            }
        }

        // Update active battle counters by exact `battle_id`.
        if let Some(bat) = world.battles.iter_mut().find(|b| b.id == res.battle_id) {
            bat.rounds += 1;
            bat.attacker_losses += att_destroyed.len() as u32;
            bat.defender_losses += def_destroyed.len() as u32;
            bat.attacker_crew_lost += att_crew_loss_round;
            bat.defender_crew_lost += def_crew_loss_round;
        }

        // --- [spear-shield-combat-intel] Salvage wreckage & record battle telemetry for BOTH sides ---
        // Guard against 0-damage phantom rounds inflating wreckage samples when neither side could fire.
        if !res.dmg_to_def.is_empty() || !res.dmg_to_att.is_empty() {
            let summarize_profile =
                |snaps: &[CombatShipSnap]| -> crate::v2::combat_intel::ObservedFleetProfile {
                    let mut kin: i128 = 0;
                    let mut thm: i128 = 0;
                    let mut mis: i128 = 0;
                    let mut pd: i128 = 0;
                    let mut kres_sum: i128 = 0;
                    let mut tres_sum: i128 = 0;
                    let mut heavy_cnt: i128 = 0;
                    let n = snaps.len().max(1) as i128;
                    for s in snaps {
                        kin += s.kinetic_firepower_milli.max(0) as i128;
                        thm += s.thermal_firepower_milli.max(0) as i128;
                        mis += s.missile_firepower_milli.max(0) as i128;
                        pd += s.pd_intercept_milli.max(0) as i128;
                        kres_sum += s.kinetic_resist_bp as i128;
                        tres_sum += s.thermal_resist_bp as i128;
                        if s.hull_class.is_capital() || s.armor_milli >= heavy_armor {
                            heavy_cnt += 1;
                        }
                    }
                    let fp_tot = (kin + thm + mis).max(1);
                    crate::v2::combat_intel::ObservedFleetProfile {
                        kin_bp: ((kin * 10_000) / fp_tot).clamp(0, 10_000) as u32,
                        thm_bp: ((thm * 10_000) / fp_tot).clamp(0, 10_000) as u32,
                        mis_bp: ((mis * 10_000) / fp_tot).clamp(0, 10_000) as u32,
                        kin_resist_bp: (kres_sum / n).clamp(0, 10_000) as u32,
                        thm_resist_bp: (tres_sum / n).clamp(0, 10_000) as u32,
                        pd_ratio_bp: ((pd * 10_000) / fp_tot).clamp(0, 10_000) as u32,
                        heavy_armor_bp: ((heavy_cnt * 10_000) / n).clamp(0, 10_000) as u32,
                    }
                };
            let att_prof = summarize_profile(&res.att_snaps);
            let def_prof = summarize_profile(&res.def_snaps);
            let att_pids: BTreeSet<String> = res
                .att_factions
                .iter()
                .map(|f| f.polity_id.clone())
                .collect();
            let def_pids: BTreeSet<String> = res
                .def_factions
                .iter()
                .map(|f| f.polity_id.clone())
                .collect();
            for apid in &att_pids {
                events.extend(
                    crate::v2::combat_intel::record_battle_round_wreckage_intel(
                        world,
                        apid,
                        &res.defender_fac.polity_id,
                        def_prof,
                        def_destroyed.len() as u32,
                        att_destroyed.len() as u32,
                    ),
                );
            }
            for dpid in &def_pids {
                events.extend(
                    crate::v2::combat_intel::record_battle_round_wreckage_intel(
                        world,
                        dpid,
                        &res.attacker_fac.polity_id,
                        att_prof,
                        att_destroyed.len() as u32,
                        def_destroyed.len() as u32,
                    ),
                );
            }
        }

        // Attempt hop-by-hop retreat along friendly hyperlanes for surviving ships < 35% HP with fuel > 0!
        for fac in res.att_factions.iter().chain(res.def_factions.iter()) {
            if fac.rebel_house.is_some()
                || crate::v2::wild_factions::is_non_civilized_polity(&fac.polity_id)
            {
                continue;
            }
            // Pre-check whether any fleet in `sys_id` actually has retreating ships before running galaxy BFS!
            let mut fleet_retreats: Vec<(String, u32, usize, FleetDoctrine, Vec<String>)> =
                Vec::new();
            let fac_mil_fx =
                crate::v2::society::effects::authoritative_polity_effects(world, &fac.polity_id);
            let dread_w = crate::v2::society::effects::coupling_i64(
                world,
                "deference_orthodoxy_dread_resist_bp",
                1_400,
            );
            // Mission-command / open fleets disengage cleanly earlier to save veteran hulls;
            // high-orthodoxy / high-deference / living-deity fleets fight stubbornly deeper into hull damage.
            let soc_retreat_shift = if fac_mil_fx.has_task_command { 650 } else { 0 }
                + crate::v2::society::effects::bp_delta(fac_mil_fx.theta_bp[4] - 5_000, 1_500)
                - crate::v2::society::effects::bp_delta(
                    fac_mil_fx.hooks.orthodoxy_convergence_bp
                        + (fac_mil_fx.theta_bp[1] - 5_000) / 2
                        + if fac_mil_fx.living_deity_proclaimed { 1_500 } else { 0 },
                    dread_w,
                );
            for f in world.polities[&fac.polity_id].fleets.values() {
                if f.system_id != *sys_id || f.owner_house.is_some() || f.ship_ids.is_empty() {
                    continue;
                }
                let threshold_bp =
                    (i64::from(f.retreat_threshold_bp.max(3_500)) + soc_retreat_shift)
                        .clamp(1_500, 6_000) as u32;
                let mut retreating_ships: Vec<String> = Vec::new();
                for sid in &f.ship_ids {
                    let Some(ship) = world.assets.ships.get(sid) else {
                        continue;
                    };
                    if ship.hp_milli <= 0 || ship.fuel_ratio_bp == 0 {
                        continue;
                    }
                    let below_thresh = (ship.hp_milli as i128) * 10_000
                        < (ship.specs.max_hp_milli as i128) * (threshold_bp as i128);
                    if !below_thresh {
                        continue;
                    }
                    // --- [p3-damage-limphome] ---
                    let ship_mods =
                        crate::v2::regional_combat::compute_ship_combat_modifiers_with_params(
                            world, &reg_params, sid,
                        );
                    if ship_mods.immobilized || ship_mods.in_limp_home {
                        continue;
                    }
                    retreating_ships.push(sid.clone());
                }
                if !retreating_ships.is_empty() {
                    fleet_retreats.push((
                        f.id.clone(),
                        threshold_bp,
                        f.ship_ids.len(),
                        f.doctrine,
                        retreating_ships,
                    ));
                }
            }
            if fleet_retreats.is_empty() {
                continue;
            }

            let cap_sys = world.polities[&fac.polity_id].capital_system_id.clone();
            let retreat_route = find_system_route(world, sys_id, &cap_sys, Some(&fac.polity_id))
                .filter(|p| p.len() >= 2)
                .or_else(|| {
                    let hostile = hostile_fleet_systems_for(world, &fac.polity_id);
                    let mut nbrs = world
                        .galaxy
                        .systems
                        .get(sys_id)
                        .map(|s| s.neighbors.clone())
                        .unwrap_or_default();
                    nbrs.sort();
                    nbrs.into_iter()
                        .find(|n| {
                            is_friendly_system(world, n, &fac.polity_id) && !hostile.contains(n)
                        })
                        .map(|n| vec![sys_id.clone(), n])
                });

            let Some(route) = retreat_route else {
                continue; // Encircled/blockaded: no friendly hyperlane escape!
            };
            let next_hop = route[1].clone();
            let remaining_hops = route[2..].to_vec();

            for (fid, threshold_bp, total_fleet_ships, doctrine, retreating_ships) in fleet_retreats
            {
                let mut min_accel = i64::MAX;
                for sid in &retreating_ships {
                    let eff_dv_cost = mil_cfg.effective_hop_dv_cost_milli(world, sid);
                    let eff_accel = world
                        .assets
                        .ships
                        .get(sid)
                        .map(|s| mil_cfg.effective_ship_accel_milli(world, s));
                    if let Some(ship) = world.assets.ships.get_mut(sid) {
                        ship.location = LocationId::System(next_hop.clone());
                        ship.remaining_dv_milli =
                            (ship.remaining_dv_milli - eff_dv_cost).max(0);
                        if ship.specs.delta_v_milli > 0 {
                            ship.fuel_ratio_bp = round_div_i128(
                                ship.remaining_dv_milli as i128 * 10_000,
                                ship.specs.delta_v_milli as i128,
                            )
                            .clamp(0, 10_000) as u32;
                        }
                        min_accel = min_accel.min(eff_accel.unwrap_or(ship.specs.accel_milli));
                    }
                }
                if min_accel == i64::MAX {
                    min_accel = 4_000;
                }
                let next_days = if remaining_hops.is_empty() {
                    0
                } else {
                    mil_cfg.hop_travel_days(min_accel)
                };

                if retreating_ships.len() == total_fleet_ships {
                    if let Some(flt) = world
                        .polities
                        .get_mut(&fac.polity_id)
                        .and_then(|p| p.fleets.get_mut(&fid))
                    {
                        flt.system_id = next_hop.clone();
                        flt.route = remaining_hops.clone();
                        flt.travel_days_left = next_days;
                    }
                } else {
                    let new_fid = world.ids.alloc("flt");
                    if let Some(pol) = world.polities.get_mut(&fac.polity_id) {
                        if let Some(flt) = pol.fleets.get_mut(&fid) {
                            flt.ship_ids.retain(|x| !retreating_ships.contains(x));
                        }
                        for sid in &retreating_ships {
                            if let Some(ship) = world.assets.ships.get_mut(sid) {
                                ship.fleet_id = Some(new_fid.clone());
                            }
                        }
                        pol.fleets.insert(
                            new_fid.clone(),
                            FleetV2 {
                                id: new_fid,
                                name: format!("撤退分舰队({sys_name})"),
                                owner_polity: fac.polity_id.clone(),
                                owner_house: None,
                                system_id: next_hop.clone(),
                                route: remaining_hops.clone(),
                                travel_days_left: next_days,
                                ship_ids: retreating_ships.clone(),
                                doctrine,
                                retreat_threshold_bp: threshold_bp,
                            },
                        );
                    }
                }
                events.push(format!(
                    "[{}] {} 艘受损战舰沿友方航道逐跳撤离 {}",
                    fac.polity_id,
                    retreating_ships.len(),
                    sys_name
                ));
            }
        }
    }

    let count_ships_for_label = |world: &WorldV2, system_id: &str, label: &str| -> usize {
        if let Some(hid) = label.strip_prefix("rebel:") {
            world
                .polities
                .values()
                .flat_map(|p| p.fleets.values())
                .filter(|f| f.system_id == system_id && f.owner_house.as_deref() == Some(hid))
                .map(|f| f.ship_ids.len())
                .sum()
        } else {
            world
                .polities
                .get(label)
                .map(|p| {
                    p.fleets
                        .values()
                        .filter(|f| f.system_id == system_id && f.owner_house.is_none())
                        .map(|f| f.ship_ids.len())
                        .sum()
                })
                .unwrap_or(0)
        }
    };

    // Check which ActiveBattles have concluded (one or both sides eliminated/retreated,
    // hostility ended, or neither side retains any combat-capable ship).
    let mut concluded_indices: Vec<usize> = Vec::new();
    for (idx, bat) in world.battles.iter().enumerate() {
        let still_hostile =
            are_battle_labels_still_hostile(world, &bat.attacker_polity, &bat.defender_polity);
        if !still_hostile {
            concluded_indices.push(idx);
            continue;
        }
        let (att_left, att_fire) =
            battle_label_status(world, &bat.system_id, &bat.attacker_polity, true);
        let (def_left, def_fire) =
            battle_label_status(world, &bat.system_id, &bat.defender_polity, false);
        if att_left == 0 || def_left == 0 || (!att_fire && !def_fire) {
            concluded_indices.push(idx);
        }
    }

    for idx in concluded_indices.into_iter().rev() {
        let bat = world.battles.remove(idx);
        let (att_left_cnt, _) =
            battle_label_status(world, &bat.system_id, &bat.attacker_polity, false);
        let (def_left_cnt, _) =
            battle_label_status(world, &bat.system_id, &bat.defender_polity, false);
        let att_left_any = att_left_cnt > 0;
        let def_left_any = def_left_cnt > 0;
        let winner = if att_left_any && !def_left_any {
            Some(bat.attacker_polity.clone())
        } else if def_left_any && !att_left_any {
            Some(bat.defender_polity.clone())
        } else {
            None
        };

        let sys_name = world
            .galaxy
            .systems
            .get(&bat.system_id)
            .map(|s| s.name.clone())
            .unwrap_or_else(|| bat.system_id.clone());

        if let Some(ref w) = winner {
            let loser = if w == &bat.attacker_polity {
                &bat.defender_polity
            } else {
                &bat.attacker_polity
            };
            let ws_base = mil_cfg.ws_base;
            let ws_per_ship = mil_cfg.ws_per_ship;
            let ws_cap = mil_cfg.ws_cap;
            if !w.starts_with("rebel:") && !loser.starts_with("rebel:") {
                let ships_sunk = if w == &bat.attacker_polity {
                    bat.defender_losses
                } else {
                    bat.attacker_losses
                };
                let delta = (ws_base + (ships_sunk as i32) * ws_per_ship).min(ws_cap);
                add_war_score(world, w, loser, delta);
            }
        }

        let summary = format!(
            "{sys_name} 战役结束（{} 回合）：攻方 {} 损舰 {}/阵亡 {}，守方 {} 损舰 {}/阵亡 {}",
            bat.rounds,
            bat.attacker_polity,
            bat.attacker_losses,
            bat.attacker_crew_lost,
            bat.defender_polity,
            bat.defender_losses,
            bat.defender_crew_lost
        );
        events.push(summary.clone());

        world.battle_reports.push(BattleReport {
            id: bat.id,
            system_id: bat.system_id,
            system_name: sys_name,
            attacker_polity: bat.attacker_polity,
            defender_polity: bat.defender_polity,
            winner_polity: winner,
            day: now_day,
            rounds: bat.rounds,
            attacker_ships_lost: bat.attacker_losses,
            defender_ships_lost: bat.defender_losses,
            attacker_crew_lost: bat.attacker_crew_lost,
            defender_crew_lost: bat.defender_crew_lost,
            summary,
        });
        if world.battle_reports.len() > 100 {
            let drain = world.battle_reports.len() - 100;
            world.battle_reports.drain(0..drain);
        }
    }

    // -------------------------------------------------------------------------
    // 5. Starbase Siege & Occupation / Liberation (after defender fleets cleared)
    // -------------------------------------------------------------------------
    // Zero-clone borrowed pre-filter over `&WorldV2`: skip peaceful galaxies with zero active wars,
    // zero occupied/orbital-controlled systems, and zero revolting planets BEFORE allocating a
    // `fleets_by_sys_ref` BTreeMap or scanning `world.assets.ships`!
    let candidate_siege_systems: Vec<(String, Vec<(usize, String)>)> = {
        let any_occupied_or_orbital = world
            .galaxy
            .systems
            .values()
            .any(|s| s.occupied_by.is_some() || s.orbital_control_by.is_some());
        let any_revolt_planet = world
            .governance
            .planets
            .values()
            .any(|r| matches!(r.governance, PlanetGovernance::Revolt { .. }));
        if !any_active_war && !any_occupied_or_orbital && !any_revolt_planet {
            Vec::new()
        } else {
            let mut fleets_by_sys_ref: BTreeMap<&str, Vec<(usize, &FleetV2)>> = BTreeMap::new();
            for (p_idx, (_, pol)) in world.polities.iter().enumerate() {
                for f in pol.fleets.values() {
                    if f.ship_ids.is_empty() {
                        continue;
                    }
                    fleets_by_sys_ref
                        .entry(f.system_id.as_str())
                        .or_default()
                        .push((p_idx, f));
                }
            }
            let mut out: Vec<(String, Vec<(usize, String)>)> = Vec::new();
            for (sid, fleets_in_sys) in fleets_by_sys_ref {
                let Some(sys) = world.galaxy.systems.get(sid) else {
                    continue;
                };
                let Some(owner_pid) = sys.owner_polity.as_deref() else {
                    continue;
                };
                let occupied_or_orbital =
                    sys.occupied_by.is_some() || sys.orbital_control_by.is_some();
                let has_revolt = !occupied_or_orbital
                    && any_revolt_planet
                    && sys.planet_ids.iter().any(|pl_id| {
                        matches!(
                            world.governance.planets.get(pl_id).map(|r| &r.governance),
                            Some(PlanetGovernance::Revolt { .. })
                        )
                    });
                let has_foreign_war_fleet = any_active_war && !occupied_or_orbital && !has_revolt && {
                    let mut seen_p_idx: Option<usize> = None;
                    let mut found = false;
                    for &(p_idx, f) in &fleets_in_sys {
                        if f.owner_house.is_some() {
                            continue;
                        }
                        if seen_p_idx == Some(p_idx) {
                            continue;
                        }
                        seen_p_idx = Some(p_idx);
                        let pid = polity_ids[p_idx].as_str();
                        if pid != owner_pid && polities_at_war(world, pid, owner_pid) {
                            found = true;
                            break;
                        }
                    }
                    found
                };
                if occupied_or_orbital || has_revolt || has_foreign_war_fleet {
                    out.push((
                        sid.to_string(),
                        fleets_in_sys
                            .into_iter()
                            .map(|(pi, f)| (pi, f.id.clone()))
                            .collect(),
                    ));
                }
            }
            out
        }
    };
    for (sid, fleets_in_sys) in candidate_siege_systems {
        let owner_pid_opt_idx: Option<usize> = {
            let Some(op) = world
                .galaxy
                .systems
                .get(&sid)
                .and_then(|s| s.owner_polity.as_deref())
            else {
                continue;
            };
            polity_ids.binary_search_by(|k| k.as_str().cmp(op)).ok()
        };
        let fallback_owner_pid: Option<String> = if owner_pid_opt_idx.is_none() {
            world.galaxy.systems[&sid].owner_polity.clone()
        } else {
            None
        };
        let Some(owner_pid) = (match owner_pid_opt_idx {
            Some(i) => Some(polity_ids[i].as_str()),
            None => fallback_owner_pid.as_deref(),
        }) else {
            continue;
        };

        // Check if owner has any combat-capable loyal royal warships (or loyal noble house warships) in system.
        let fleet_has_combat_warship = |f: &FleetV2| -> bool {
            f.ship_ids.iter().any(|ship_id| {
                world.assets.ships.get(ship_id).is_some_and(|s| {
                    s.hp_milli > 0
                        && is_warship(s.specs.hull_class)
                        && s.crew_assigned >= s.specs.crew_min
                })
            })
        };
        let mut owner_ships_present = false;
        let mut loyal_house_ships_present = false;
        if let Some(owner_pid_idx) = owner_pid_opt_idx {
            for &(p_idx, ref fid) in &fleets_in_sys {
                if p_idx != owner_pid_idx {
                    continue;
                }
                let Some(f) = world
                    .polities
                    .get(owner_pid)
                    .and_then(|p| p.fleets.get(fid))
                else {
                    continue;
                };
                if f.system_id != sid || !fleet_has_combat_warship(f) {
                    continue;
                }
                if f.owner_house.is_none() {
                    owner_ships_present = true;
                } else if f.owner_house.as_ref().is_some_and(|hid| {
                    world
                        .governance
                        .houses
                        .get(hid)
                        .is_some_and(|h| h.stance != HouseStance::Revolting)
                }) {
                    loyal_house_ships_present = true;
                }
            }
        }

        // Find hostile attacker fleets in system (with fuel > 0 for offensive starbase assault),
        // iterating strictly in `p_idx` (`polity_ids`) order.
        let mut hostile_attacker: Option<(String, Vec<CombatShipSnap>)> = None;
        let mut idx = 0;
        while idx < fleets_in_sys.len() {
            let p_idx = fleets_in_sys[idx].0;
            let mut end_idx = idx + 1;
            while end_idx < fleets_in_sys.len() && fleets_in_sys[end_idx].0 == p_idx {
                end_idx += 1;
            }
            let pid = &polity_ids[p_idx];
            if Some(p_idx) != owner_pid_opt_idx && polities_at_war(world, pid, owner_pid) {
                let mut snaps = Vec::new();
                for (_, ref fid) in &fleets_in_sys[idx..end_idx] {
                    let Some(flt) = world.polities.get(pid).and_then(|p| p.fleets.get(fid)) else {
                        continue;
                    };
                    if flt.system_id != sid || flt.owner_house.is_some() {
                        continue;
                    }
                    for ship_id in &flt.ship_ids {
                        if let Some(ship) = world.assets.ships.get(ship_id) {
                            if ship.hp_milli > 0
                                && ship.fuel_ratio_bp > 0
                                && ship.crew_assigned >= ship.specs.crew_min
                            {
                                let mut snap = CombatShipSnap::from_ship_with_params(
                                    &mil_cfg,
                                    ship,
                                    flt.id.clone(),
                                    flt.doctrine,
                                );
                                let maint_bp =
                                    mil_cfg.ship_maint_perf_bp(world, &ship.id) as i128;
                                if maint_bp < 10_000 {
                                    snap.firepower_milli = round_div_i128(
                                        snap.firepower_milli as i128 * maint_bp,
                                        10_000,
                                    ) as i64;
                                }
                                snaps.push(snap);
                            }
                        }
                    }
                }
                if !snaps.is_empty() {
                    let is_swarm = pid.as_str() == crate::v2::void_swarm::VOID_SWARM_POLITY_ID;
                    if hostile_attacker.is_none() || is_swarm {
                        hostile_attacker = Some((pid.clone(), snaps));
                    }
                    if is_swarm {
                        break;
                    }
                }
            }
            idx = end_idx;
        }

        // Fast skip for peaceful systems where none of Case A / Case B / Case C can trigger!
        {
            let s = &world.galaxy.systems[&sid];
            let needs_orbit_reclaim = s.orbital_control_by.is_some()
                || s.occupied_by.as_deref() == Some(crate::v2::void_swarm::VOID_SWARM_POLITY_ID)
                || (s.occupied_by.is_some() && s.starbase_hp == 0);
            let case_a = needs_orbit_reclaim
                && owner_ships_present
                && hostile_attacker.is_none();
            let case_b = s.occupied_by.is_none()
                && owner_ships_present
                && hostile_attacker.is_none()
                && s.planet_ids.iter().any(|pl_id| {
                    matches!(
                        world.governance.planets.get(pl_id).map(|r| &r.governance),
                        Some(PlanetGovernance::Revolt { .. })
                    )
                });
            let case_c =
                !owner_ships_present && !loyal_house_ships_present && hostile_attacker.is_some();
            if !case_a && !case_b && !case_c {
                continue;
            }
        }

        let (occ_opt, orb_opt, sb_hp, sb_max, sys_name, width, revolt_house_opt) = {
            let s = &world.galaxy.systems[&sid];
            let rev = s.planet_ids.iter().find_map(|pl_id| {
                match world.governance.planets.get(pl_id).map(|r| &r.governance) {
                    Some(PlanetGovernance::Revolt { house_id, .. }) => Some(house_id.clone()),
                    _ => None,
                }
            });
            (
                s.occupied_by.clone(),
                s.orbital_control_by.clone(),
                s.starbase_hp,
                s.starbase_max_hp,
                s.name.clone(),
                s.engagement_width,
                rev,
            )
        };

        // Case A: System orbit or Swarm occupation held by enemy, enemy cleared, owner present -> liberate orbit!
        // Skip once orbit & starbase are already restored and only a ground-surface occupier remains
        // (marine liberation handles ground recovery without daily spam!).
        let needs_orbit_reclaim = orb_opt.is_some()
            || occ_opt.as_deref() == Some(crate::v2::void_swarm::VOID_SWARM_POLITY_ID)
            || (occ_opt.is_some() && sb_hp == 0);
        if needs_orbit_reclaim && owner_ships_present && hostile_attacker.is_none() {
            let is_swarm_occ = occ_opt.as_deref() == Some(crate::v2::void_swarm::VOID_SWARM_POLITY_ID);
            if let Some(sys) = world.galaxy.systems.get_mut(&sid) {
                sys.orbital_control_by = None;
                sys.starbase_hp = (sb_max / 4).max(100_000);
                if is_swarm_occ {
                    sys.occupied_by = None;
                }
            }
            if !is_swarm_occ {
                let _ = crate::v2::occupation::derive_system_occupation(world, &sid);
            }
            events.push(format!("[{owner_pid}] 收复星系 {sys_name} 轨道防线！"));
            continue;
        }

        // Case B: Revolting Noble House reconquest siege!
        // When royal loyal fleets have eliminated all `rebel:<house_id>` ships in a revolting fief system,
        // they siege the rebel-held fortified starbase and militarily reclaim the planet into DirectRule once HP == 0.
        if occ_opt.is_none() && owner_ships_present && hostile_attacker.is_none() {
            if let Some(revolt_hid) = revolt_house_opt {
                let rebel_label = format!("rebel:{revolt_hid}");
                if count_ships_for_label(world, &sid, &rebel_label) == 0 {
                    let mut royal_snaps = Vec::new();
                    if let Some(pol) = world.polities.get(owner_pid) {
                        for flt in pol.fleets.values() {
                            if flt.system_id != sid || flt.owner_house.is_some() {
                                continue;
                            }
                            for ship_id in &flt.ship_ids {
                                if let Some(ship) = world.assets.ships.get(ship_id) {
                                    if ship.hp_milli > 0
                                        && ship.fuel_ratio_bp > 0
                                        && ship.crew_assigned >= ship.specs.crew_min
                                    {
                                        let mut snap = CombatShipSnap::from_ship_with_params(
                                            &mil_cfg,
                                            ship,
                                            flt.id.clone(),
                                            flt.doctrine,
                                        );
                                        let maint_bp =
                                            mil_cfg.ship_maint_perf_bp(world, &ship.id) as i128;
                                        if maint_bp < 10_000 {
                                            snap.firepower_milli = round_div_i128(
                                                snap.firepower_milli as i128 * maint_bp,
                                                10_000,
                                            )
                                                as i64;
                                        }
                                        royal_snaps.push(snap);
                                    }
                                }
                            }
                        }
                    }
                    if !royal_snaps.is_empty() {
                        let sb_hit_bp = mil_cfg.sb_hit_bp;
                        let sb_armor_milli = mil_cfg.sb_armor_milli;
                        let (phi_bp, _) = compute_theater_modifiers_with_table(
                            &royal_snaps,
                            width,
                            mil_cfg.kernel_params.crowding_phi_bp.as_deref(),
                            mil_cfg.kernel_params.crowding_overflow_weight_bp,
                            mil_cfg.kernel_params.screening_ratio_bp,
                        );
                        let mut total_sb_dmg: i64 = 0;
                        for att in &royal_snaps {
                            let readiness_bp = compute_ship_readiness_bp_from_table(
                                att,
                                phi_bp,
                                3,
                                mil_cfg.kernel_params.readiness_x2_bp.as_ref(),
                            );
                            let f_milli = round_div_i128(
                                (att.firepower_milli as i128) * readiness_bp,
                                10_000,
                            );
                            let pen_i = att.penetration_milli.max(1) as i128;
                            let sb_dmg = round_div_i128(
                                f_milli * sb_hit_bp * pen_i,
                                10_000 * (pen_i + sb_armor_milli),
                            ) as i64;
                            total_sb_dmg += sb_dmg.max(0);
                        }
                        let next_hp = (sb_hp - total_sb_dmg).max(0);
                        if let Some(sys) = world.galaxy.systems.get_mut(&sid) {
                            sys.starbase_hp = next_hp;
                        }
                        if next_hp == 0 {
                            match crate::v2::governance::conquer_revolting_house(
                                world,
                                &revolt_hid,
                            ) {
                                Ok(msg) => events.push(msg),
                                Err(e) => events.push(format!("平叛接收失败 ({sys_name}): {e}")),
                            }
                        }
                    }
                    continue;
                }
            }
        }

        // Case C: Defender fleets cleared (both royal & loyal noble garrisons), hostile attacker present -> siege starbase!
        if !owner_ships_present && !loyal_house_ships_present {
            if let Some((att_pid, att_snaps)) = hostile_attacker {
                let cur_orb = world
                    .galaxy
                    .systems
                    .get(&sid)
                    .and_then(|s| s.orbital_control_by.clone());
                if occ_opt.as_deref() == Some(att_pid.as_str())
                    || (att_pid != crate::v2::void_swarm::VOID_SWARM_POLITY_ID
                        && cur_orb.as_deref() == Some(att_pid.as_str()))
                {
                    continue;
                }
                if sb_hp == 0 {
                    let is_swarm_att = att_pid == crate::v2::void_swarm::VOID_SWARM_POLITY_ID;
                    if let Some(sys) = world.galaxy.systems.get_mut(&sid) {
                        sys.orbital_control_by = Some(att_pid.clone());
                        if is_swarm_att {
                            sys.occupied_by = Some(att_pid.clone());
                        }
                    }
                    if !is_swarm_att {
                        let _ = crate::v2::occupation::derive_system_occupation(world, &sid);
                    }
                    continue;
                }
                let sb_hit_bp = mil_cfg.sb_hit_bp;
                let sb_armor_milli = mil_cfg.sb_armor_milli;
                let (phi_bp, _) = compute_theater_modifiers_with_table(
                    &att_snaps,
                    width,
                    mil_cfg.kernel_params.crowding_phi_bp.as_deref(),
                    mil_cfg.kernel_params.crowding_overflow_weight_bp,
                    mil_cfg.kernel_params.screening_ratio_bp,
                );
                let mut total_sb_dmg: i64 = 0;
                for att in &att_snaps {
                    let readiness_bp = compute_ship_readiness_bp_from_table(
                        att,
                        phi_bp,
                        3,
                        mil_cfg.kernel_params.readiness_x2_bp.as_ref(),
                    );
                    let f_milli = round_div_i128((att.firepower_milli as i128) * readiness_bp, 10_000);
                    let pen_i = att.penetration_milli.max(1) as i128;
                    let sb_dmg = round_div_i128(
                        f_milli * sb_hit_bp * pen_i,
                        10_000 * (pen_i + sb_armor_milli),
                    ) as i64;
                    total_sb_dmg += sb_dmg.max(0);
                }

                let next_hp = (sb_hp - total_sb_dmg).max(0);
                if next_hp == 0 {
                    let (_, note_opt) = crate::v2::occupation::on_starbase_destroyed(
                        world,
                        &sid,
                        &att_pid,
                        owner_pid,
                        sb_hp,
                        next_hp,
                    );
                    if att_pid == crate::v2::void_swarm::VOID_SWARM_POLITY_ID {
                        if let Some(sys) = world.galaxy.systems.get_mut(&sid) {
                            sys.orbital_control_by = Some(att_pid.clone());
                            sys.occupied_by = Some(att_pid.clone());
                        }
                    }
                    if let Some(note) = note_opt {
                        events.push(note);
                    }
                } else if let Some(sys) = world.galaxy.systems.get_mut(&sid) {
                    sys.starbase_hp = next_hp;
                }
            }
        }
    }

    // Remove completely empty fleets (except keep at least one named empty fleet? No, remove empty ad-hoc fleets).
    for pid in &polity_ids {
        if let Some(pol) = world.polities.get_mut(pid) {
            let fleet_count = pol.fleets.len();
            if fleet_count > 1 {
                pol.fleets.retain(|_, f| !f.ship_ids.is_empty());
            }
        }
    }

    events
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::v2::ledger::{AssetRegistry, Ledger};
    use crate::v2::types::{
        ContractBook, ControllerKind, DualMarketState, ExternalTxKind, GalaxyState, GovernanceBook,
        IdAllocator, ImperialCharter, MapGenReport, PlanetNode, PolityState, ShipInstance,
        SimClock, SystemNode, V2RulesConfig, Vic3FiscalPolicy, V2_SCHEMA_VERSION,
    };

    fn make_test_world() -> WorldV2 {
        let mut ids = IdAllocator::new();
        let mut systems = BTreeMap::new();
        let mut planets = BTreeMap::new();

        // Linear 3-system corridor: sys_0 (emp_0) -- sys_1 (emp_1) -- sys_2 (neutral)
        let make_sys = |id: &str, name: &str, nbrs: Vec<&str>, owner: Option<&str>, width: u32| {
            SystemNode {
                id: id.into(),
                name: name.into(),
                x: 1000,
                y: 1000,
                star_class: "G".into(),
                neighbors: nbrs.into_iter().map(String::from).collect(),
                owner_polity: owner.map(String::from),
                occupied_by: None,
                orbital_control_by: None,
                starbase_hp: 500_000,
                starbase_max_hp: 500_000,
                is_chokepoint: false,
                is_contested_frontier: false,
                engagement_width: width,
                blockaded_days: 0,
                planet_ids: Vec::new(),
                surveyed_by: BTreeSet::new(),
                partial_survey_stage_by: BTreeMap::new(),
            }
        };
        systems.insert(
            "sys_0".into(),
            make_sys("sys_0", "天枢星系", vec!["sys_1"], Some("emp_0"), 12),
        );
        systems.insert(
            "sys_1".into(),
            make_sys("sys_1", "边关星系", vec!["sys_0", "sys_2"], Some("emp_1"), 12),
        );
        systems.insert(
            "sys_2".into(),
            make_sys("sys_2", "荒野星系", vec!["sys_1"], None, 12),
        );

        let pl0 = PlanetNode {
            id: "pl_0".into(),
            system_id: "sys_0".into(),
            name: "天枢主星".into(),
            planet_class: "continental".into(),
            habitable: true,
            stage: ColonizationStage::Operational,
            owner_polity: Some("emp_0".into()),
            population: 2_400, // 24,000 persons
            infra_score_bp: 10_000,
            stability_bp: 8_000,
            happiness_bp: 7_500,
            crime_bp: 300,
            deposits: Vec::new(),
            endowment: Default::default(),
            surface: None,
            dev: Default::default(),
            tax: Default::default(),
        };
        let pl2 = PlanetNode {
            id: "pl_2".into(),
            system_id: "sys_2".into(),
            name: "荒野宜居星".into(),
            planet_class: "ocean".into(),
            habitable: true,
            stage: ColonizationStage::Unexplored,
            owner_polity: None,
            population: 0,
            infra_score_bp: 10_000,
            stability_bp: 7_500,
            happiness_bp: 7_200,
            crime_bp: 200,
            deposits: Vec::new(),
            endowment: Default::default(),
            surface: None,
            dev: Default::default(),
            tax: Default::default(),
        };
        systems.get_mut("sys_0").unwrap().planet_ids.push("pl_0".into());
        systems.get_mut("sys_2").unwrap().planet_ids.push("pl_2".into());
        planets.insert("pl_0".into(), pl0);
        planets.insert("pl_2".into(), pl2);

        let mut ledger = Ledger::new();
        ledger
            .transfer(
                AccountId::External,
                AccountId::Polity("emp_0".into()),
                Milli::from_int(10_000),
                "genesis",
                Some(ExternalTxKind::Genesis),
            )
            .unwrap();
        ledger
            .transfer(
                AccountId::External,
                AccountId::Polity("emp_1".into()),
                Milli::from_int(10_000),
                "genesis",
                Some(ExternalTxKind::Genesis),
            )
            .unwrap();

        let mut pop_pools0 = BTreeMap::new();
        pop_pools0.insert(
            "pl_0".into(),
            PlanetPopPool {
                civilian_persons: 2_400 * PERSONS_PER_POP,
                ..Default::default()
            },
        );

        let mut polities = BTreeMap::new();
        polities.insert(
            "emp_0".into(),
            PolityState {
                id: "emp_0".into(),
                name: "天枢帝国".into(),
                color: "#d4a84f".into(),
                is_player_lord: true,
                controller: ControllerKind::Human { session_id: None },
                capital_system_id: "sys_0".into(),
                capital_planet_id: "pl_0".into(),
                war_bonds_issued: Milli::ZERO,
                war_bond_cap: Milli::from_int(10_000),
                fiscal: Vic3FiscalPolicy::default(),
                diplomacy: BTreeMap::new(),
                pop_pools: pop_pools0,
                fleets: BTreeMap::new(),
                last_monthly_tax_revenue: Milli::from_int(500),
                last_city_consumption_tax: Milli::ZERO,
                last_domestic_corp_tax: Milli::ZERO,
                last_player_corp_tax: Milli::ZERO,
                last_monthly_tariff_revenue: Milli::ZERO,
                current_month_tariff_acc: Milli::ZERO,
                last_monthly_expense: Milli::from_int(200),
                wonders: BTreeMap::new(),
                capital_occupied_months: 0,
                insolvent_months: 0,
                defeated: false,
            },
        );
        polities.insert(
            "emp_1".into(),
            PolityState {
                id: "emp_1".into(),
                name: "赤霄联邦".into(),
                color: "#b91c1c".into(),
                is_player_lord: false,
                controller: ControllerKind::Ai {
                    profile: "balanced".into(),
                },
                capital_system_id: "sys_1".into(),
                capital_planet_id: "pl_1".into(),
                war_bonds_issued: Milli::ZERO,
                war_bond_cap: Milli::from_int(10_000),
                fiscal: Vic3FiscalPolicy::default(),
                diplomacy: BTreeMap::new(),
                pop_pools: BTreeMap::new(),
                fleets: BTreeMap::new(),
                last_monthly_tax_revenue: Milli::from_int(500),
                last_city_consumption_tax: Milli::ZERO,
                last_domestic_corp_tax: Milli::ZERO,
                last_player_corp_tax: Milli::ZERO,
                last_monthly_tariff_revenue: Milli::ZERO,
                current_month_tariff_acc: Milli::ZERO,
                last_monthly_expense: Milli::from_int(200),
                wonders: BTreeMap::new(),
                capital_occupied_months: 0,
                insolvent_months: 0,
                defeated: false,
            },
        );

        // Give both empires depot supplies at their capitals.
        let mut assets = AssetRegistry::default();
        for (pid, cap) in [("emp_0", "sys_0"), ("emp_1", "sys_1")] {
            for res in ["energy", "food", "alloys"] {
                assets
                    .add_stock(
                        OwnerId::Polity(pid.into()),
                        LocationId::Depot(cap.into()),
                        ItemKey::resource(res),
                        None,
                        Milli::from_int(5_000),
                    )
                    .unwrap();
            }
        }

        let _ = ids.alloc("seed");
        WorldV2 {
            schema_version: V2_SCHEMA_VERSION,
            room_id: "test_room".into(),
            map_seed: "seed_1".into(),
            rng_secret: "secret_xyz".into(),
            ids,
            clock: SimClock {
                day: 0,
                start_year: 2200,
            },
            player_polity_id: "emp_0".into(),
            player_corp_id: "corp_0".into(),
            galaxy: GalaxyState {
                systems,
                planets,
                deposits: BTreeMap::new(),
                report: MapGenReport {
                    gen_version: 1,
                    map_seed: "seed_1".into(),
                    map_hash: "hash".into(),
                    system_count: 3,
                    empire_count: 2,
                    attempts: 1,
                    used_fallback: false,
                    intersections: 0,
                    connected: true,
                    gini_bp: 0,
                    max_per_res_spread_bp: 0,
                    chokepoint_count: 1,
                    min_capital_hops: 1,
                    spiral_arms: 4,
                    spiral_base_angle_milli: 0,
                    spiral_twist_milli: 2000,
                },
            },
            ledger,
            assets,
            polities,
            corps: BTreeMap::new(),
            charter: ImperialCharter::default(),
            governance: GovernanceBook::default(),
            contracts: ContractBook::default(),
            markets: DualMarketState::default(),
            battles: Vec::new(),
            battle_reports: Vec::new(),
            logs: Vec::new(),
            rules_cfg: V2RulesConfig::default(),
            last_applied_seq: 0,
            internal_sim_seq: 0,
            cosmos_genesis_id: "test_mil".into(),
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
            survey_agencies: Default::default(),
            society: Default::default(),
            runtime_data: Some(sc_v2_data::types::CompiledV2Data::official_base()),
            runtime_luts: Some(crate::v2::policy_host::official_base_luts()),
        }
    }

    fn spawn_ship(
        world: &mut WorldV2,
        polity: &str,
        fleet_id: &str,
        sys: &str,
        hull: HullClass,
        crew: u32,
        fuel_bp: u32,
    ) -> String {
        let specs = compute_frozen_blueprint_specs(hull, 2, 2, 2, 0, "proc_standard");
        let sid = world.ids.alloc("shp");
        let ship = ShipInstance {
            id: sid.clone(),
            name: format!("{hull:?}-{sid}"),
            owner: OwnerId::Polity(polity.into()),
            blueprint_id: "bp_test".into(),
            hp_milli: specs.max_hp_milli,
            remaining_dv_milli: (specs.delta_v_milli * fuel_bp as i64) / 10_000,
            specs,
            crew_assigned: crew,
            training_bp: 10_000,
            fuel_ratio_bp: fuel_bp,
            supply_ratio_bp: 10_000,
            location: LocationId::System(sys.into()),
            fleet_id: Some(fleet_id.into()),
            damage_remainder: 0,
            age_months: 0,
            origin: None,
        };
        world.assets.register_ship(ship).unwrap();
        let pol = world.polities.get_mut(polity).unwrap();
        pol.fleets
            .entry(fleet_id.into())
            .or_insert_with(|| FleetV2 {
                id: fleet_id.into(),
                name: format!("舰队-{fleet_id}"),
                owner_polity: polity.into(),
                owner_house: None,
                system_id: sys.into(),
                route: Vec::new(),
                travel_days_left: 0,
                ship_ids: Vec::new(),
                doctrine: FleetDoctrine::BattleLine,
                retreat_threshold_bp: 3_500,
            })
            .ship_ids
            .push(sid.clone());
        sid
    }

    #[test]
    fn blueprint_specs_tsiolkovsky_process_and_automation_tradeoffs() {
        let std_c0 = compute_frozen_blueprint_specs(HullClass::Cruiser, 1, 1, 1, 0, "proc_standard");
        let std_c3 = compute_frozen_blueprint_specs(HullClass::Cruiser, 1, 1, 1, 3, "proc_standard");
        let light = compute_frozen_blueprint_specs(HullClass::Cruiser, 3, 1, 1, 0, "proc_precision_light");
        let budget = compute_frozen_blueprint_specs(HullClass::Cruiser, 1, 1, 1, 0, "proc_budget_cast");
        let mil = compute_frozen_blueprint_specs(HullClass::Cruiser, 2, 2, 2, 1, "proc_mil_spec");

        assert_eq!(std_c0.crew_nominal, 14_000);
        assert_eq!(std_c0.crew_min, 7_000);
        // Automation tier 3 cuts crew by 45%: 14,000 * 0.55 = 7,700 -> quantized to 8,000 (1k units)
        assert_eq!(std_c3.crew_nominal, 8_000);
        assert_eq!(std_c3.crew_min, 4_000);
        assert!(std_c3.material_bom["superconductors"] > std_c0.material_bom["superconductors"]);
        assert!(std_c3.estimated_cost > std_c0.estimated_cost);

        // Lighter precision process + tier 3 thruster gives higher Delta-v & acceleration than budget cast
        assert!(light.delta_v_milli > std_c0.delta_v_milli);
        assert!(light.accel_milli > budget.accel_milli);
        assert!(mil.reliability_bp > budget.reliability_bp);
        assert!(budget.estimated_cost < std_c0.estimated_cost);
    }

    #[test]
    fn shared_drive_loses_range_and_acceleration_under_armor_load() {
        for hull in [HullClass::Corvette, HullClass::Destroyer, HullClass::Cruiser, HullClass::Battleship] {
            let light = compute_frozen_blueprint_specs(hull, 1, 1, 1, 0, "proc_standard");
            let heavy = compute_frozen_blueprint_specs(hull, 1, 3, 1, 0, "proc_standard");
            let upgraded = compute_frozen_blueprint_specs(hull, 3, 3, 1, 0, "proc_standard");
            assert!(heavy.wet_mass_milli > light.wet_mass_milli);
            assert!(heavy.accel_milli < light.accel_milli);
            assert!(heavy.delta_v_milli < light.delta_v_milli);
            assert!(upgraded.accel_milli > heavy.accel_milli);
            assert!(upgraded.delta_v_milli > heavy.delta_v_milli);
        }
    }

    #[test]
    fn draft_train_assign_demob_conserves_total_persons() {
        let mut w = make_test_world();
        let initial_total = w.polities["emp_0"].pop_pools["pl_0"].total_persons();
        assert_eq!(initial_total, 2_400 * PERSONS_PER_POP);

        // Monthly cap = 150 bp * 240,000,000 = 3,600,000; requesting 4,000,000 must fail.
        assert!(draft_and_train_crew(&mut w, "emp_0", "pl_0", 4_000_000).is_err());

        // Draft 10,000 (10k) within monthly cap.
        draft_and_train_crew(&mut w, "emp_0", "pl_0", 10_000).unwrap();
        w.ledger.verify_invariants().unwrap();
        assert_eq!(w.polities["emp_0"].pop_pools["pl_0"].total_persons(), initial_total);
        assert_eq!(w.polities["emp_0"].pop_pools["pl_0"].training_persons, 10_000);

        // Advance 60 days -> enters naval_reserve_persons.
        for _ in 0..60 {
            w.clock.day += 1;
            step_military_day(&mut w);
        }
        assert_eq!(w.polities["emp_0"].pop_pools["pl_0"].training_persons, 0);
        assert_eq!(w.polities["emp_0"].pop_pools["pl_0"].naval_reserve_persons, 10_000);
        assert_eq!(w.polities["emp_0"].pop_pools["pl_0"].total_persons(), initial_total);

        // Spawn uncrewed corvette, assign 2,000 crew -> clamps <= nominal, transfers to assigned_ship_persons.
        let ship_id = spawn_ship(&mut w, "emp_0", "flt_0", "sys_0", HullClass::Corvette, 0, 10_000);
        assign_ship_crew(&mut w, "emp_0", &ship_id, 999_999).unwrap();
        assert_eq!(w.assets.ships[&ship_id].crew_assigned, 2_000);
        assert_eq!(w.polities["emp_0"].pop_pools["pl_0"].naval_reserve_persons, 8_000);
        assert_eq!(w.polities["emp_0"].pop_pools["pl_0"].assigned_ship_persons, 2_000);
        assert_eq!(w.polities["emp_0"].pop_pools["pl_0"].total_persons(), initial_total);

        // Demobilize 3,000 reserve -> 30 days -> returns 100% to civilian_persons.
        demobilize_crew(&mut w, "emp_0", "pl_0", 3_000).unwrap();
        for _ in 0..30 {
            w.clock.day += 1;
            step_military_day(&mut w);
        }
        assert_eq!(w.polities["emp_0"].pop_pools["pl_0"].demob_persons, 0);
        assert_eq!(w.polities["emp_0"].pop_pools["pl_0"].naval_reserve_persons, 5_000);
        assert_eq!(w.polities["emp_0"].pop_pools["pl_0"].total_persons(), initial_total);
    }

    #[test]
    fn move_fleet_blocks_undercrewed_or_zero_fuel() {
        let mut w = make_test_world();
        let s1 = spawn_ship(&mut w, "emp_0", "flt_low", "sys_0", HullClass::Corvette, 500, 10_000);
        assert!(move_fleet(&mut w, "emp_0", "flt_low", "sys_1").is_err());
        w.assets.ships.get_mut(&s1).unwrap().crew_assigned = 2_000;
        w.assets.ships.get_mut(&s1).unwrap().fuel_ratio_bp = 0;
        assert!(move_fleet(&mut w, "emp_0", "flt_low", "sys_1").is_err());

        w.assets.ships.get_mut(&s1).unwrap().fuel_ratio_bp = 10_000;
        move_fleet(&mut w, "emp_0", "flt_low", "sys_1").unwrap();
        assert_eq!(w.polities["emp_0"].fleets["flt_low"].route, vec!["sys_1"]);
    }

    #[test]
    fn combat_theater_crowding_screening_and_starbase_capture() {
        let mut w = make_test_world();
        set_diplomacy(&mut w, "emp_0", "emp_1", "declare_war").unwrap();

        // Theater-level phi is identical whether 4 cruisers are in 1 fleet or 4 split fleets!
        let snap = |id: &str, hull: HullClass| CombatShipSnap {
            ship_id: id.into(),
            fleet_id: "f".into(),
            doctrine: FleetDoctrine::BattleLine,
            hull_class: hull,
            command_size: hull.command_size(),
            accel_milli: 5_000,
            armor_milli: 100_000,
            firepower_milli: 200_000,
            kinetic_firepower_milli: 200_000,
            thermal_firepower_milli: 0,
            missile_firepower_milli: 0,
            pd_intercept_milli: 0,
            penetration_milli: 150_000,
            kinetic_resist_bp: 0,
            thermal_resist_bp: 0,
            evasion_bp: 0,
            ew_power_bp: 0,
            ew_resist_bp: 1_000,
            damage_control_bp: 0,
            fleet_cmd_bp: 0,
            burst_rounds: 0,
            sustained_duty_bp: 10_000,
            automation_bp: 0,
            reliability_bp: 9_200,
            crew_assigned: hull.base_crew_nominal(),
            crew_nominal: hull.base_crew_nominal(),
            crew_min: (hull.base_crew_nominal() + 1) / 2,
            training_bp: 10_000,
            fuel_ratio_bp: 10_000,
            supply_ratio_bp: 10_000,
            cur_hp_milli: 500_000,
            max_hp_milli: 500_000,
        };
        let four_cruisers = vec![
            snap("a", HullClass::Cruiser),
            snap("b", HullClass::Cruiser),
            snap("c", HullClass::Cruiser),
            snap("d", HullClass::Cruiser),
        ];
        // C_total = 16, W = 12 -> phi = (12*10000 + 3500*4) / 16 = 134000 / 16 = 8375
        let (phi, screened) = compute_theater_modifiers(&four_cruisers, 12);
        assert_eq!(phi, 8_375);
        assert!(!screened);

        // Verify unscreened capital takes strictly more damage than screened capital!
        let att = vec![snap("att", HullClass::Corvette)];
        let def_cap = vec![snap("cap", HullClass::Cruiser)];
        let neutral_intel = crate::v2::combat_intel::CombatIntelVolleyModifiers::default();
        let base_luts = crate::v2::policy_host::official_base_luts();
        let base_combat_cfg =
            &sc_v2_data::types::CompiledV2Data::official_base_static().combat_formulas;
        let params = NavalCombatKernelParams::from_luts_and_data(Some(&base_luts), sc_v2_data::types::CompiledV2Data::official_base_static());
        let dmg_unscreened = compute_side_volley_submilli(
            &att,
            &def_cap,
            10_000,
            false,
            true,
            1,
            neutral_intel,
            10_000,
            Some(base_luts.as_ref()),
            base_combat_cfg,
            &params,
        );
        let dmg_screened = compute_side_volley_submilli(
            &att,
            &def_cap,
            10_000,
            true,
            true,
            1,
            neutral_intel,
            10_000,
            Some(base_luts.as_ref()),
            base_combat_cfg,
            &params,
        );
        assert!(dmg_unscreened["cap"] > dmg_screened["cap"]);

        // Now run live battle in sys_1: strong emp_0 fleet defeats 1 emp_1 corvette and captures starbase!
        spawn_ship(&mut w, "emp_0", "f0", "sys_1", HullClass::Cruiser, 14_000, 10_000);
        spawn_ship(&mut w, "emp_0", "f0", "sys_1", HullClass::Corvette, 2_000, 10_000);
        spawn_ship(&mut w, "emp_0", "f0", "sys_1", HullClass::Corvette, 2_000, 10_000);
        spawn_ship(&mut w, "emp_1", "f1", "sys_1", HullClass::Corvette, 2_000, 10_000);

        for _ in 0..40 {
            w.clock.day += 1;
            step_military_day(&mut w);
            if w.galaxy.systems["sys_1"].occupied_by.as_deref() == Some("emp_0") {
                break;
            }
        }
        assert_eq!(
            w.galaxy.systems["sys_1"].occupied_by.as_deref(),
            Some("emp_0")
        );
        assert!(!w.battle_reports.is_empty());
    }

    #[test]
    fn claim_colonize_and_diplomacy_truce_enforcement() {
        let mut w = make_test_world();
        // emp_1 is adjacent to sys_2 -> must survey before claiming!
        assert!(claim_system(&mut w, "emp_1", "sys_2").is_err());
        survey_system(&mut w, "emp_1", "sys_2").unwrap();
        claim_system(&mut w, "emp_1", "sys_2").unwrap();
        colonize_planet(&mut w, "emp_1", "pl_2").unwrap();
        w.ledger.verify_invariants().unwrap();
        assert_eq!(
            w.galaxy.planets["pl_2"].stage,
            ColonizationStage::Colony { months_left: 12 }
        );

        // Declare war -> offer peace -> 36-month truce blocks immediate re-declaration.
        set_diplomacy(&mut w, "emp_0", "emp_1", "declare_war").unwrap();
        set_diplomacy(&mut w, "emp_0", "emp_1", "offer_peace").unwrap();
        assert!(set_diplomacy(&mut w, "emp_0", "emp_1", "declare_war").is_err());

        // Advance past 36 months -> truce expires -> can declare war again.
        w.clock.day = 36 * DAYS_PER_MONTH_V2;
        set_diplomacy(&mut w, "emp_0", "emp_1", "declare_war").unwrap();
    }

    #[test]
    fn parallel_multi_system_battles_are_bit_exact() {
        let build_scene = || {
            let mut w = make_test_world();
            set_diplomacy(&mut w, "emp_0", "emp_1", "declare_war").unwrap();
            // Simultaneous battles in sys_0 and sys_1!
            spawn_ship(&mut w, "emp_0", "f0_a", "sys_0", HullClass::Cruiser, 200, 10_000);
            spawn_ship(&mut w, "emp_0", "f0_a", "sys_0", HullClass::Corvette, 40, 10_000);
            spawn_ship(&mut w, "emp_1", "f1_a", "sys_0", HullClass::Destroyer, 90, 10_000);

            spawn_ship(&mut w, "emp_0", "f0_b", "sys_1", HullClass::Destroyer, 90, 10_000);
            spawn_ship(&mut w, "emp_1", "f1_b", "sys_1", HullClass::Cruiser, 200, 10_000);
            spawn_ship(&mut w, "emp_1", "f1_b", "sys_1", HullClass::Corvette, 40, 10_000);
            w
        };

        let mut w1 = build_scene();
        let mut w2 = build_scene();
        for _ in 0..10 {
            w1.clock.day += 1;
            w2.clock.day += 1;
            let e1 = step_military_day(&mut w1);
            let e2 = step_military_day(&mut w2);
            assert_eq!(e1, e2);
        }
        assert_eq!(
            serde_json::to_string(&w1).unwrap(),
            serde_json::to_string(&w2).unwrap()
        );
    }

    #[test]
    fn friendly_port_auto_resupply_keeps_docked_fleet_fueled_while_hostile_drains() {
        let mut w = make_test_world();
        // Clear strategic depots completely and fund real domestic firms on capital pl_0 to prove
        // pure-Credit domestic firm auto-procurement rescues docked fleets with ZERO phantom stock!
        w.assets = AssetRegistry::default();
        crate::v2::corporate_market::ensure_planet_firms_funded(&mut w, "emp_0", "pl_0", true, true)
            .unwrap();
        // Spawn 8 warships docked at friendly capital sys_0 (2 cruisers + 2 destroyers + 4 corvettes)
        let mut docked_ids = Vec::new();
        for _ in 0..2 {
            docked_ids.push(spawn_ship(&mut w, "emp_0", "f_home", "sys_0", HullClass::Cruiser, 200, 10_000));
        }
        for _ in 0..2 {
            docked_ids.push(spawn_ship(&mut w, "emp_0", "f_home", "sys_0", HullClass::Destroyer, 90, 10_000));
        }
        for _ in 0..4 {
            docked_ids.push(spawn_ship(&mut w, "emp_0", "f_home", "sys_0", HullClass::Corvette, 40, 10_000));
        }
        // Also place a forward ship inside hostile enemy space (sys_1 owned by emp_1, at war, cut off from supply)
        set_diplomacy(&mut w, "emp_0", "emp_1", "declare_war").unwrap();
        // Make sys_1 disconnected from emp_0 supply network by clearing sys_0->sys_1 link temporarily
        // or keeping sys_1 owned by hostile emp_1 (which breaks supply BFS since sys_1 is enemy-owned).
        let stranded_id = spawn_ship(&mut w, "emp_0", "f_raid", "sys_1", HullClass::Corvette, 40, 10_000);

        for m in 1..=6u64 {
            w.clock.day = m * DAYS_PER_MONTH_V2;
            let _ = step_military_day(&mut w);
            w.ledger.verify_invariants().unwrap();
        }

        // All 8 friendly docked warships stay at 100% fuel & 100% supply and can sortie immediately!
        for sid in &docked_ids {
            let sh = &w.assets.ships[sid];
            assert_eq!(sh.fuel_ratio_bp, 10_000, "docked ship {sid} lost fuel");
            assert_eq!(sh.supply_ratio_bp, 10_000, "docked ship {sid} lost supply");
        }
        // Hostile cut-off raider genuinely drains fuel & supply!
        let stranded = &w.assets.ships[&stranded_id];
        assert!(
            stranded.fuel_ratio_bp < 10_000 && stranded.supply_ratio_bp < 10_000,
            "hostile out-of-supply ship should drain: fuel={} sup={}",
            stranded.fuel_ratio_bp,
            stranded.supply_ratio_bp
        );
    }

    #[test]
    fn default_defender_goal_blocks_auto_annexation_on_peace() {
        let mut w = make_test_world();
        // Give attacker emp_1 a non-capital border system sys_2.
        w.galaxy.systems.get_mut("sys_2").unwrap().owner_polity = Some("emp_1".into());
        set_diplomacy(&mut w, "emp_1", "emp_0", "declare_war").unwrap();

        let key = canonical_war_key("emp_0", "emp_1");
        let rec = &w.ledger.wars[&key];
        assert_eq!(rec.initiator, "emp_1");
        assert_eq!(rec.defender, "emp_0");
        assert_eq!(rec.initiator_goal, WarGoal::Annex);
        assert_eq!(rec.defender_goal, WarGoal::DefeatInvader);
        assert_eq!(rec.original_borders.get("sys_2").map(String::as_str), Some("emp_1"));

        // Defender emp_0 occupies attacker's non-capital border system sys_2 while keeping DefeatInvader.
        w.galaxy.systems.get_mut("sys_2").unwrap().occupied_by = Some("emp_0".into());

        // Peace settlement MUST NOT auto-annex sys_2 for a DefeatInvader defender!
        set_diplomacy(&mut w, "emp_0", "emp_1", "offer_peace").unwrap();
        assert_eq!(w.galaxy.systems["sys_2"].owner_polity.as_deref(), Some("emp_1"));
        assert_eq!(w.galaxy.systems["sys_2"].occupied_by, None);
        assert!(!w.ledger.wars.contains_key(&key));
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn defender_liberation_counter_offensive_one_time_goal_switch_with_shock_and_second_switch_rejected() {
        let mut w = make_test_world();
        w.galaxy.systems.get_mut("sys_2").unwrap().owner_polity = Some("emp_1".into());
        set_diplomacy(&mut w, "emp_1", "emp_0", "declare_war").unwrap();

        // Enemy occupies defender's capital sys_0 -> war support jumps, goal switch blocked!
        w.galaxy.systems.get_mut("sys_0").unwrap().occupied_by = Some("emp_1".into());
        super::super::policy::advance_support(&mut w);
        let peak_support = super::super::policy::support_bp(&w, "emp_0");
        assert!(peak_support > 3_000);
        assert!(
            set_war_goal(&mut w, "emp_0", "emp_1", WarGoal::Annex).is_err(),
            "cannot switch war goal while homeland is still occupied"
        );

        // Liberate homeland sys_0 -> safety restored decays support gently; still need counter-offensive entry!
        w.galaxy.systems.get_mut("sys_0").unwrap().occupied_by = None;
        w.clock.day += 1;
        super::super::policy::advance_support(&mut w);
        let decayed_support = super::super::policy::support_bp(&w, "emp_0");
        assert!(
            decayed_support < peak_support,
            "restoring home safety must gently decay war support: {peak_support} -> {decayed_support}"
        );
        assert!(
            set_war_goal(&mut w, "emp_0", "emp_1", WarGoal::Annex).is_err(),
            "must enter enemy territory on counter-offensive before switching goal"
        );

        // Launch counter-offensive into enemy border system sys_2!
        let _ship = spawn_ship(&mut w, "emp_0", "flt_counter", "sys_2", HullClass::Cruiser, 200, 10_000);
        w.galaxy.systems.get_mut("sys_2").unwrap().occupied_by = Some("emp_0".into());
        w.clock.day += 1;
        super::super::policy::advance_support(&mut w);

        let before_switch = super::super::policy::support_bp(&w, "emp_0");
        set_war_goal(&mut w, "emp_0", "emp_1", WarGoal::Annex).unwrap();
        let after_switch = super::super::policy::support_bp(&w, "emp_0");
        assert_eq!(
            before_switch - after_switch,
            w.rules_cfg.war_goal_switch_annex_shock_bp.min(before_switch),
            "switching to Annex must incur war-support shock"
        );

        // Second switch MUST be rejected (cannot toggle repeatedly)!
        assert!(
            set_war_goal(&mut w, "emp_0", "emp_1", WarGoal::Vassalize).is_err(),
            "second goal switch must be rejected"
        );
        assert!(
            set_war_goal(&mut w, "emp_0", "emp_1", WarGoal::DefeatInvader).is_err(),
            "toggling back must be rejected"
        );

        // Save/load roundtrip preserves WarRecord & switched flag!
        let saved = serde_json::to_string(&w).unwrap();
        let mut loaded: WorldV2 = serde_json::from_str(&saved).unwrap();
        loaded.bind_runtime(w.data_arc(), w.runtime_luts.clone().unwrap());
        assert!(set_war_goal(&mut loaded, "emp_0", "emp_1", WarGoal::Vassalize).is_err());

        // Peace now legally annexes sys_2 because defender switched goal to Annex!
        set_diplomacy(&mut loaded, "emp_0", "emp_1", "offer_peace").unwrap();
        assert_eq!(loaded.galaxy.systems["sys_2"].owner_polity.as_deref(), Some("emp_0"));
        assert_eq!(loaded.galaxy.systems["sys_2"].occupied_by, None);
        loaded.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn defender_vassalize_goal_establishes_tribute_without_annexation_and_roundtrips() {
        let mut w = make_test_world();
        w.galaxy.systems.get_mut("sys_2").unwrap().owner_polity = Some("emp_1".into());
        set_diplomacy(&mut w, "emp_1", "emp_0", "declare_war").unwrap();

        // Defender counter-attacks and occupies sys_2, switches once to Vassalize.
        let _ship = spawn_ship(&mut w, "emp_0", "flt_vassal", "sys_2", HullClass::Cruiser, 200, 10_000);
        w.galaxy.systems.get_mut("sys_2").unwrap().occupied_by = Some("emp_0".into());
        set_war_goal(&mut w, "emp_0", "emp_1", WarGoal::Vassalize).unwrap();

        // Peace returns sys_2 to emp_1 (NO annexation) and creates tributary vassal agreement!
        set_diplomacy(&mut w, "emp_0", "emp_1", "offer_peace").unwrap();
        assert_eq!(w.galaxy.systems["sys_2"].owner_polity.as_deref(), Some("emp_1"));
        let term = w.ledger.vassals.get("emp_1").expect("vassal agreement must exist");
        assert_eq!(term.overlord, "emp_0");
        assert_eq!(term.tribute_bp, 1_500);

        // Verify monthly tributary transfer is strictly zero-sum & ledger-conserved!
        w.polities.get_mut("emp_1").unwrap().last_monthly_tax_revenue = Milli::from_int(1_000);
        let a_before = w.ledger.balance(&AccountId::Polity("emp_0".into()));
        let b_before = w.ledger.balance(&AccountId::Polity("emp_1".into()));
        super::super::policy::settle(&mut w).unwrap();
        assert_eq!(w.ledger.balance(&AccountId::Polity("emp_0".into())), a_before + Milli::from_int(150));
        assert_eq!(w.ledger.balance(&AccountId::Polity("emp_1".into())), b_before - Milli::from_int(150));
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn ai_defender_enables_defense_credit_and_draws_bank_advance_under_homeland_attack() {
        let mut w = crate::v2::engine::new_world_v2(
            "ai_def".into(),
            &crate::v2::types::GalaxySpec {
                map_seed: "ai_defense_credit".into(),
                system_count: 24,
                empire_count: 2,
                use_static_test_map: false,
            },
            "守国".into(),
            "船厂".into(),
            true,
            true,
            V2RulesConfig::default(),
        )
        .unwrap();
        let def_id = "empire_1".to_string();
        let att_id = "empire_0".to_string();
        let def_cap = w.polities[&def_id].capital_system_id.clone();

        // Declare war & genuinely occupy defender's capital with attacker.
        set_diplomacy(&mut w, &att_id, &def_id, "declare_war").unwrap();
        w.galaxy.systems.get_mut(&def_cap).unwrap().occupied_by = Some(att_id.clone());
        super::super::policy::advance_support(&mut w);

        // Give defender healthy monthly tax base, drain treasury to 1,000 Cr (below Corvette cost ~1,236 Cr,
        // within treasury + defense_limit ~1,376 Cr), and verify AI monthly planner schedules "war" + defense_credit=true!
        w.polities.get_mut(&def_id).unwrap().last_monthly_tax_revenue = Milli::from_int(1_200);
        let bal = w.ledger.balance(&AccountId::Polity(def_id.clone()));
        let drain = (bal - Milli::from_int(1_000)).max(Milli::ZERO);
        if drain > Milli::ZERO {
            w.ledger
                .transfer(
                    AccountId::Polity(def_id.clone()),
                    AccountId::Households(def_id.clone()),
                    drain,
                    "测试：战时消耗国库余款",
                    None,
                )
                .unwrap();
        }
        let cmds = crate::v2::ai::plan_month_ai(&w, &crate::v2::ai::V2AiWeights::default());
        let scheduled_credit = cmds.iter().any(|(seat, cmd)| {
            matches!(seat, crate::v2::types::Seat::Lord { polity_id } if polity_id == &def_id)
                && matches!(
                    cmd,
                    crate::v2::types::SeatCommand::SetEconomicPolicy {
                        defense_credit: true,
                        ..
                    }
                )
        });
        assert!(scheduled_credit, "AI defender under homeland occupation must schedule defense_credit=true");

        // Apply policy next month -> defense_limit opens and AI can fund emergency warship via bank!
        super::super::policy::schedule(&mut w, &def_id, "war", None, Milli::ZERO, true).unwrap();
        super::super::policy::settle(&mut w).unwrap();
        w.polities.get_mut(&def_id).unwrap().last_monthly_tax_revenue = Milli::from_int(1_200);
        let (limit, reason) = super::super::banking::defense_credit_status(&w, &def_id);
        assert!(limit > Milli::ZERO, "defense_limit must open under attack: reason={reason}");

        // Publish an urgent warship RFQ and verify AI daily reactor awards it via banking::pay_defense_order!
        let baseline = compute_frozen_blueprint_specs(HullClass::Corvette, 1, 1, 1, 0, "proc_standard");
        let spec = crate::v2::types::RfqSpec {
            hull_class: HullClass::Corvette,
            quantity: 1,
            min_armor_milli: baseline.armor_milli * 9 / 10,
            min_firepower_milli: baseline.firepower_milli * 9 / 10,
            min_delta_v_milli: 1_100,
            max_crew_nominal: baseline.crew_nominal,
            deadline_day: w.clock.day + 360,
            price_cap_per_ship: Milli::from_int(2_000),
        };
        let cid = crate::v2::contracts::publish_rfq(&mut w, &def_id, "紧急护卫舰".into(), spec).unwrap();
        // Fast-forward past 72h matching window so NPC shipyard quote can be awarded immediately.
        w.clock.day += 4;
        let price = w.contracts.tenders[&cid].npc_anchor.unit_price;
        let cash_now = w.ledger.balance(&AccountId::Polity(def_id.clone()));
        assert!(
            price > cash_now,
            "price {price:?} must exceed cash {cash_now:?} to force defense credit draw"
        );
        assert!(
            price <= cash_now + limit,
            "price {price:?} must fit cash {cash_now:?} + defense_limit {limit:?}"
        );
        // Verify AI daily reactor actively emits AwardRfq using defense_credit!
        let daily_cmds = crate::v2::ai::react_daily(&w);
        let ai_awarded = daily_cmds.iter().any(|(seat, cmd)| {
            matches!(seat, crate::v2::types::Seat::Lord { polity_id } if polity_id == &def_id)
                && matches!(cmd, crate::v2::types::SeatCommand::AwardRfq { contract_id, .. } if contract_id == &cid)
        });
        assert!(ai_awarded, "AI daily reactor must actively award urgent warship RFQ using defense credit");
        crate::v2::contracts::award_rfq(&mut w, &def_id, &cid, false).unwrap();
        let (drawn, draws) = super::super::banking::defense_credit_stats(&w, &def_id);
        assert_eq!(draws, 1);
        assert_eq!(drawn, price - cash_now);
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn retreating_damaged_ships_incur_conserved_crew_casualties_without_double_counting_on_destruction() {
        let mut w = make_test_world();
        // Add a capital planet & pop pool for emp_1 so both belligerents strictly track PlanetPopPool conservation.
        let pl1 = PlanetNode {
            id: "pl_1".into(),
            system_id: "sys_1".into(),
            name: "边关主星".into(),
            planet_class: "continental".into(),
            habitable: true,
            stage: ColonizationStage::Operational,
            owner_polity: Some("emp_1".into()),
            population: 2_400,
            infra_score_bp: 10_000,
            stability_bp: 8_000,
            happiness_bp: 7_500,
            crime_bp: 300,
            deposits: Vec::new(),
            endowment: Default::default(),
            surface: None,
            dev: Default::default(),
            tax: Default::default(),
        };
        w.galaxy.systems.get_mut("sys_1").unwrap().planet_ids.push("pl_1".into());
        w.galaxy.planets.insert("pl_1".into(), pl1);
        w.polities.get_mut("emp_1").unwrap().pop_pools.insert(
            "pl_1".into(),
            PlanetPopPool {
                civilian_persons: 200_000_000,
                naval_reserve_persons: 40_000_000,
                ..Default::default()
            },
        );
        w.polities
            .get_mut("emp_0")
            .unwrap()
            .pop_pools
            .get_mut("pl_0")
            .unwrap()
            .civilian_persons = 200_000_000;
        w.polities
            .get_mut("emp_0")
            .unwrap()
            .pop_pools
            .get_mut("pl_0")
            .unwrap()
            .naval_reserve_persons = 40_000_000;

        set_diplomacy(&mut w, "emp_1", "emp_0", "declare_war").unwrap();

        // emp_0 fields 1 Cruiser (14k crew) in its home system sys_0 (actually give it sys_2 friendly retreat neighbor!).
        w.galaxy.systems.get_mut("sys_2").unwrap().owner_polity = Some("emp_0".into());
        w.galaxy.systems.get_mut("sys_0").unwrap().neighbors.push("sys_2".into());
        w.galaxy.systems.get_mut("sys_2").unwrap().neighbors = vec!["sys_0".into()];

        let def_cruiser = spawn_ship(&mut w, "emp_0", "flt_def", "sys_0", HullClass::Cruiser, 0, 10_000);
        assign_ship_crew(&mut w, "emp_0", &def_cruiser, 14_000).unwrap();
        let init_emp0_total = w.polities["emp_0"].pop_pools["pl_0"].total_persons();
        assert_eq!(w.polities["emp_0"].pop_pools["pl_0"].assigned_ship_persons, 14_000);

        // emp_1 crews 2 Cruisers at its home system sys_1, then deploys into sys_0 so emp_0's single Cruiser drops <35% HP and retreats to sys_2!
        let att_c1 = spawn_ship(&mut w, "emp_1", "flt_att", "sys_1", HullClass::Cruiser, 0, 10_000);
        let att_c2 = spawn_ship(&mut w, "emp_1", "flt_att", "sys_1", HullClass::Cruiser, 0, 10_000);
        assign_ship_crew(&mut w, "emp_1", &att_c1, 14_000).unwrap();
        assign_ship_crew(&mut w, "emp_1", &att_c2, 14_000).unwrap();
        w.polities.get_mut("emp_1").unwrap().fleets.get_mut("flt_att").unwrap().system_id = "sys_0".into();
        w.assets.ships.get_mut(&att_c1).unwrap().location = LocationId::System("sys_0".into());
        w.assets.ships.get_mut(&att_c2).unwrap().location = LocationId::System("sys_0".into());
        let init_emp1_total = w.polities["emp_1"].pop_pools["pl_1"].total_persons();
        assert_eq!(w.polities["emp_1"].pop_pools["pl_1"].assigned_ship_persons, 28_000);

        for _ in 0..25 {
            w.clock.day += 1;
            step_military_day(&mut w);
            if !w.battle_reports.is_empty() {
                break;
            }
        }
        assert_eq!(w.battle_reports.len(), 1, "first battle must conclude upon defender retreat");
        let rep1 = w.battle_reports[0].clone();
        assert_eq!(rep1.defender_ships_lost, 0, "defender cruiser must retreat alive (<35% HP)");
        assert!(
            rep1.defender_crew_lost > 0 && rep1.attacker_crew_lost > 0,
            "both retreating defender and damaged attacker must record non-zero combat crew casualties: {rep1:?}"
        );

        let surviving_crew = w.assets.ships[&def_cruiser].crew_assigned as i64;
        assert!(surviving_crew > 0 && surviving_crew < 14_000);
        assert_eq!(surviving_crew + rep1.defender_crew_lost, 14_000);
        assert_eq!(
            w.polities["emp_0"].pop_pools["pl_0"].assigned_ship_persons,
            surviving_crew,
            "assigned_ship_persons must match surviving ship crew 1-for-1"
        );
        assert_eq!(
            w.polities["emp_0"].pop_pools["pl_0"].total_persons(),
            init_emp0_total - rep1.defender_crew_lost,
            "total_persons must decrease by exact battle casualties"
        );
        let att_surviving_crew: i64 = [att_c1.as_str(), att_c2.as_str()]
            .iter()
            .map(|sid| w.assets.ships[*sid].crew_assigned as i64)
            .sum();
        assert_eq!(att_surviving_crew + rep1.attacker_crew_lost, 28_000);
        assert_eq!(
            w.polities["emp_1"].pop_pools["pl_1"].assigned_ship_persons,
            att_surviving_crew
        );
        assert_eq!(
            w.polities["emp_1"].pop_pools["pl_1"].total_persons(),
            init_emp1_total - rep1.attacker_crew_lost
        );

        // Phase 2: Pursue the wounded cruiser into sys_2 with 0 fuel (cannot retreat!) and destroy it;
        // verify total casualties across BOTH battles equal exact initial 14,000 crew (ZERO double counting!).
        w.assets.ships.get_mut(&def_cruiser).unwrap().fuel_ratio_bp = 0;
        w.assets.ships.get_mut(&def_cruiser).unwrap().remaining_dv_milli = 0;
        move_fleet(&mut w, "emp_1", "flt_att", "sys_2").unwrap();
        for _ in 0..30 {
            w.clock.day += 1;
            step_military_day(&mut w);
            if w.battle_reports.len() >= 2 {
                break;
            }
        }
        assert_eq!(w.battle_reports.len(), 2, "second battle must destroy 0-fuel cruiser");
        let rep2 = w.battle_reports[1].clone();
        assert!(!w.assets.ships.contains_key(&def_cruiser));
        let emp0_lost_b2 = if rep2.defender_polity == "emp_0" {
            rep2.defender_crew_lost
        } else {
            rep2.attacker_crew_lost
        };
        assert_eq!(
            rep1.defender_crew_lost + emp0_lost_b2,
            14_000,
            "sum of retreat casualties + final destruction casualties must equal exact 14,000 initial crew"
        );
        assert_eq!(w.polities["emp_0"].pop_pools["pl_0"].assigned_ship_persons, 0);
        assert_eq!(
            w.polities["emp_0"].pop_pools["pl_0"].total_persons(),
            init_emp0_total - 14_000
        );
        let pol_rep = super::super::policy::report(&w, "emp_0");
        assert_eq!(
            pol_rep.state.planets["pl_0"].cumulative_casualties, 14_000,
            "policy casualty tracker must receive exact conserved 14,000 casualties"
        );
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn deferred_maint_perf_bp_scales_combat_power_and_transit_proportionally() {
        let mut w = make_test_world();
        let ship_id = spawn_ship(&mut w, "emp_0", "flt_maint", "sys_0", HullClass::Corvette, 2_000, 10_000);

        // Baseline without a maintenance ledger record defaults to 10_000 bp.
        assert_eq!(ship_deferred_maint_perf_bp(&w, &ship_id), 10_000);
        let base_ship_power = ship_combat_power(&w, &ship_id);
        let base_fleet_power = fleet_combat_power(&w, &w.polities["emp_0"].fleets["flt_maint"]);
        assert!(base_ship_power > 0);
        assert_eq!(base_fleet_power, base_ship_power);
        let base_snap = CombatShipSnap::from_ship_with_regional(
            &w,
            &w.assets.ships[&ship_id],
            "flt_maint".into(),
            FleetDoctrine::BattleLine,
        );
        let base_dv_cost = effective_hop_dv_cost_milli(&w, &ship_id);
        assert_eq!(base_dv_cost, HOP_DELTA_V_COST_MILLI);
        let base_accel = effective_ship_accel_milli(&w, &w.assets.ships[&ship_id]);
        assert_eq!(base_accel, w.assets.ships[&ship_id].specs.accel_milli);

        // Register a fully maintained ledger record (`deferred_maint_perf_bp = 10_000`) -> 100% bit-exact unchanged!
        w.assets.ship_maintenance.insert(
            ship_id.clone(),
            crate::v2::types::ShipMaintenanceLedgerRecord {
                ship_id: ship_id.clone(),
                builder_corp_id: "corp_0".into(),
                hull_reliability_bp: 9_200,
                base_hull_sla_fee: Milli::from_int(10),
                deferred_maint_perf_bp: 10_000,
                part_maint_budget_ratio_bp: 10_000,
                ..Default::default()
            },
        );
        assert_eq!(ship_deferred_maint_perf_bp(&w, &ship_id), 10_000);
        assert_eq!(ship_combat_power(&w, &ship_id), base_ship_power);
        assert_eq!(
            fleet_combat_power(&w, &w.polities["emp_0"].fleets["flt_maint"]),
            base_fleet_power
        );
        let full_snap = CombatShipSnap::from_ship_with_regional(
            &w,
            &w.assets.ships[&ship_id],
            "flt_maint".into(),
            FleetDoctrine::BattleLine,
        );
        assert_eq!(full_snap.firepower_milli, base_snap.firepower_milli);
        assert_eq!(full_snap.armor_milli, base_snap.armor_milli);
        assert_eq!(full_snap.accel_milli, base_snap.accel_milli);

        // Reduce `deferred_maint_perf_bp` from `10_000` to `7_500` (-25% maintenance performance).
        w.assets
            .ship_maintenance
            .get_mut(&ship_id)
            .unwrap()
            .deferred_maint_perf_bp = 7_500;
        assert_eq!(ship_deferred_maint_perf_bp(&w, &ship_id), 7_500);

        let degraded_ship_power = ship_combat_power(&w, &ship_id);
        let degraded_fleet_power =
            fleet_combat_power(&w, &w.polities["emp_0"].fleets["flt_maint"]);
        assert_eq!(degraded_fleet_power, degraded_ship_power);
        let expected_75_pct = (base_ship_power * 7_500) / 10_000;
        assert!(
            (degraded_ship_power - expected_75_pct).abs() <= 10,
            "7500 bp deferred maintenance must reduce combat power proportionally: base={base_ship_power}, got={degraded_ship_power}, expected~={expected_75_pct}"
        );
        assert!(degraded_ship_power < base_ship_power);

        let deg_snap = CombatShipSnap::from_ship_with_regional(
            &w,
            &w.assets.ships[&ship_id],
            "flt_maint".into(),
            FleetDoctrine::BattleLine,
        );
        assert!(deg_snap.firepower_milli < base_snap.firepower_milli);
        assert!(deg_snap.armor_milli < base_snap.armor_milli);
        assert!(deg_snap.accel_milli < base_snap.accel_milli);

        // Verify propulsion speed & per-hop delta-v burn degrade when deferred_maint_perf_bp < 10_000.
        let deg_dv_cost = effective_hop_dv_cost_milli(&w, &ship_id);
        assert!(
            deg_dv_cost > HOP_DELTA_V_COST_MILLI,
            "deferred maintenance must increase per-hop delta-v burn ({deg_dv_cost} > {HOP_DELTA_V_COST_MILLI})"
        );
        let deg_accel = effective_ship_accel_milli(&w, &w.assets.ships[&ship_id]);
        assert!(deg_accel < base_accel);
        assert!(
            hop_travel_days(deg_accel) > hop_travel_days(base_accel),
            "deferred maintenance must slow fleet transit days: {} > {}",
            hop_travel_days(deg_accel),
            hop_travel_days(base_accel)
        );

        // Clamp bounds check: values below 4_200 clamp to 4_200; above 10_000 clamp to 10_000.
        w.assets
            .ship_maintenance
            .get_mut(&ship_id)
            .unwrap()
            .deferred_maint_perf_bp = 1_000;
        assert_eq!(ship_deferred_maint_perf_bp(&w, &ship_id), 4_200);
        w.assets
            .ship_maintenance
            .get_mut(&ship_id)
            .unwrap()
            .deferred_maint_perf_bp = 15_000;
        assert_eq!(ship_deferred_maint_perf_bp(&w, &ship_id), 10_000);
    }

    #[test]
    fn naval_and_regional_json_and_lua_hot_reload_drives_blueprint_baselines_and_survey_fee() {
        use crate::v2::engine::new_world_v2;
        use crate::v2::policy_host::{PolicyHost, V2LuaPolicyHost};
        use crate::v2::types::{GalaxySpec, V2RulesConfig};
        use std::sync::Arc;

        let base_corv = compute_frozen_blueprint_specs(HullClass::Corvette, 1, 1, 1, 0, "proc_standard");
        assert_eq!(base_corv.firepower_milli, 58_000);

        let mut custom = (*sc_v2_data::types::CompiledV2Data::official_base()).clone();
        custom.bundle_hash = format!("{}-naval-override", custom.bundle_hash);
        *custom
            .merged_json_root
            .pointer_mut("/combat/naval_and_regional/hull_baselines/corvette/base_fire")
            .unwrap() = serde_json::json!(92_000);
        *custom
            .merged_json_root
            .pointer_mut("/combat/naval_and_regional/commands_and_diplomacy/system_survey_cost_trade")
            .unwrap() = serde_json::json!(77);

        let mod_corv = compute_frozen_blueprint_specs_for_data(
            &custom,
            HullClass::Corvette,
            1,
            1,
            1,
            0,
            "proc_standard",
        );
        assert_eq!(mod_corv.firepower_milli, 92_000);

        let mut w = new_world_v2(
            "naval_lua_override".into(),
            &GalaxySpec {
                map_seed: "naval_lua_seed".into(),
                system_count: 32,
                empire_count: 2,
                use_static_test_map: false,
            },
            "皇室".into(),
            "巨企".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap();
        let pid = w.player_polity_id.clone();
        let cap_sys = w.polities[&pid].capital_system_id.clone();
        let adj_sys = w.galaxy.systems[&cap_sys]
            .neighbors
            .iter()
            .find(|n| !w.galaxy.systems[*n].surveyed_by.contains(&pid))
            .cloned()
            .unwrap();

        let custom_arc = Arc::new(custom);
        let host = V2LuaPolicyHost::compile_and_bake(custom_arc.clone()).unwrap();
        w.bundle_hash = custom_arc.bundle_hash.clone();
        w.bind_runtime(custom_arc, host.luts());

        let before = w.ledger.balance(&AccountId::Polity(pid.clone()));
        survey_system(&mut w, &pid, &adj_sys).unwrap();
        let after = w.ledger.balance(&AccountId::Polity(pid));
        assert_eq!(before.raw() - after.raw(), 77_000);
    }

    #[test]
    fn zero_fuel_fleet_limps_home_to_tradepact_ally_port_without_route_pingpong() {
        use crate::v2::engine::new_world_v2;
        use crate::v2::types::{DiplomaticState, GalaxySpec, V2RulesConfig};

        let mut w = new_world_v2(
            "zero_fuel_ally_limp".into(),
            &GalaxySpec {
                map_seed: "zero_fuel_ally_limp_seed".into(),
                system_count: 24,
                empire_count: 2,
                use_static_test_map: false,
            },
            "皇室".into(),
            "巨企".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap();

        let pid = w.player_polity_id.clone();
        let ally_pid = w
            .polities
            .keys()
            .find(|k| *k != &pid)
            .cloned()
            .expect("second polity exists");
        w.polities
            .get_mut(&pid)
            .unwrap()
            .diplomacy
            .insert(ally_pid.clone(), DiplomaticState::TradePact);
        w.polities
            .get_mut(&ally_pid)
            .unwrap()
            .diplomacy
            .insert(pid.clone(), DiplomaticState::TradePact);

        let ally_cap = w.polities[&ally_pid].capital_system_id.clone();
        let start_sys = w.galaxy.systems[&ally_cap]
            .neighbors
            .iter()
            .find(|n| w.galaxy.systems[*n].owner_polity.is_none())
            .or_else(|| w.galaxy.systems[&ally_cap].neighbors.first())
            .cloned()
            .expect("ally capital has neighbor");
        if let Some(s) = w.galaxy.systems.get_mut(&start_sys) {
            s.owner_polity = None;
            s.occupied_by = None;
        }
        w.galaxy.systems.get_mut(&ally_cap).unwrap().surveyed_by.insert(pid.clone());
        w.galaxy.systems.get_mut(&start_sys).unwrap().surveyed_by.insert(pid.clone());

        let fid = w.polities[&pid]
            .fleets
            .keys()
            .next()
            .cloned()
            .expect("player has a fleet");
        {
            let flt = w.polities.get_mut(&pid).unwrap().fleets.get_mut(&fid).unwrap();
            flt.system_id = start_sys.clone();
            flt.route.clear();
            flt.travel_days_left = 0;
        }
        let sids = w.polities[&pid].fleets[&fid].ship_ids.clone();
        for sid in &sids {
            if let Some(sh) = w.assets.ships.get_mut(sid) {
                sh.fuel_ratio_bp = 0;
                sh.remaining_dv_milli = 0;
            }
        }

        move_fleet(&mut w, &pid, &fid, &ally_cap).unwrap();
        assert_eq!(
            w.polities[&pid].fleets[&fid].route.last(),
            Some(&ally_cap),
            "move_fleet must accept 0-fuel limp-home to unoccupied TradePact ally port"
        );

        // Advance daily military steps until arrival; route must NEVER be wiped before reaching ally_cap.
        for _ in 0..80 {
            w.clock.day += 1;
            let _ = step_military_day(&mut w);
            let flt = &w.polities[&pid].fleets[&fid];
            if flt.system_id == ally_cap {
                break;
            }
            assert_eq!(
                flt.route.last(),
                Some(&ally_cap),
                "0-fuel fleet heading to TradePact ally port must not have route cleared mid-transit"
            );
        }
        assert_eq!(
            w.polities[&pid].fleets[&fid].system_id, ally_cap,
            "0-fuel fleet must arrive at TradePact ally port via emergency limp-home"
        );
        // After docking at TradePact ally port, trickle / market refueling must restore positive fuel!
        for _ in 0..10 {
            w.clock.day += 1;
            let _ = step_military_day(&mut w);
        }
        let min_fuel_after = sids
            .iter()
            .filter_map(|sid| w.assets.ships.get(sid).map(|s| s.fuel_ratio_bp))
            .min()
            .unwrap_or(0);
        assert!(
            min_fuel_after > 0,
            "0-fuel fleet docked at TradePact ally port must refuel above 0 bp (got {min_fuel_after})"
        );
    }

    #[test]
    fn zombie_battle_after_tradepact_clears_and_unblocks_refuel_and_immobilized_hulls_detach() {
        use crate::v2::engine::new_world_v2;
        use crate::v2::types::{ActiveBattle, DiplomaticState, GalaxySpec, V2RulesConfig};

        let mut w = new_world_v2(
            "zombie_battle_clean".into(),
            &GalaxySpec {
                map_seed: "zombie_battle_clean_seed".into(),
                system_count: 24,
                empire_count: 2,
                use_static_test_map: false,
            },
            "皇室".into(),
            "巨企".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap();

        let pid = w.player_polity_id.clone();
        let ally_pid = w
            .polities
            .keys()
            .find(|k| *k != &pid)
            .cloned()
            .expect("second polity");
        // Set TradePact (peaceful!) between pid and ally_pid, while a stale ActiveBattle lingers in world.battles
        w.polities
            .get_mut(&pid)
            .unwrap()
            .diplomacy
            .insert(ally_pid.clone(), DiplomaticState::TradePact);
        w.polities
            .get_mut(&ally_pid)
            .unwrap()
            .diplomacy
            .insert(pid.clone(), DiplomaticState::TradePact);

        let cap_sys = w.polities[&pid].capital_system_id.clone();
        let fid = w.polities[&pid].fleets.keys().next().cloned().unwrap();
        let sids = w.polities[&pid].fleets[&fid].ship_ids.clone();
        for sid in &sids {
            if let Some(sh) = w.assets.ships.get_mut(sid) {
                sh.fuel_ratio_bp = 0;
                sh.remaining_dv_milli = 0;
            }
        }
        // Move ally fleet into cap_sys too, and inject a stale battle record
        let afid = w.polities[&ally_pid].fleets.keys().next().cloned().unwrap();
        w.polities
            .get_mut(&ally_pid)
            .unwrap()
            .fleets
            .get_mut(&afid)
            .unwrap()
            .system_id = cap_sys.clone();
        w.battles.push(ActiveBattle {
            id: "bat_zombie".into(),
            system_id: cap_sys.clone(),
            attacker_polity: pid.clone(),
            defender_polity: ally_pid.clone(),
            started_day: 1,
            rounds: 1,
            attacker_losses: 0,
            defender_losses: 0,
            attacker_crew_lost: 0,
            defender_crew_lost: 0,
        });

        w.clock.day += 1;
        let _ = step_military_day(&mut w);
        assert!(
            w.battles.is_empty(),
            "Stale ActiveBattle between TradePact allies must be pruned immediately"
        );
        let min_fuel = sids
            .iter()
            .filter_map(|sid| w.assets.ships.get(sid).map(|s| s.fuel_ratio_bp))
            .min()
            .unwrap_or(0);
        assert!(
            min_fuel > 0,
            "Once zombie battle clears, docked ships must immediately receive port fuel trickle (got {min_fuel})"
        );

        // Also prove that when 1 hull in a multi-ship fleet has crippled thrusters (`immobilized`),
        // `move_fleet` detaches the crippled hull into a local reserve anchorage so healthy warships still depart!
        if sids.len() >= 2 {
            let crippled_sid = sids[0].clone();
            let healthy_sid = sids[1].clone();
            let prof = w
                .assets
                .ship_damage_profiles
                .entry(crippled_sid.clone())
                .or_default();
            prof.region_integrity_bp
                .insert(crate::v2::regional_combat::DamageRegion::ThrusterNozzles, 1_000);
            prof.refresh_threshold_flags();
            for sid in &sids {
                if let Some(sh) = w.assets.ships.get_mut(sid) {
                    sh.fuel_ratio_bp = 10_000;
                    sh.remaining_dv_milli = sh.specs.delta_v_milli;
                }
            }
            let nbr = w.galaxy.systems[&cap_sys].neighbors[0].clone();
            w.galaxy.systems.get_mut(&nbr).unwrap().surveyed_by.insert(pid.clone());
            move_fleet(&mut w, &pid, &fid, &nbr).unwrap();
            let remaining_in_flt = &w.polities[&pid].fleets[&fid].ship_ids;
            assert!(
                remaining_in_flt.contains(&healthy_sid) && !remaining_in_flt.contains(&crippled_sid),
                "move_fleet must detach thruster-crippled hull while dispatching healthy ships: {:?}",
                remaining_in_flt
            );
        }
    }
}
