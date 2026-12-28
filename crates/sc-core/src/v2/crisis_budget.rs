//! Half-Slot Multi-Crisis Director & Unified Galactic Composite Power Index (`06_final_design.md §3.4 D2`).
//!
//! Coordinates the Recurring Void Bio-Swarm (50–100y Major Crises) and all Four Wild Deep-Space
//! Factions (Rotating Minor Crises) across 400+ years:
//! - Unified pure-integer `GalacticCompositePowerSnapshot` (active civilized warships + industrial/
//!   shipyard capacity baseline × average MegaCorp frontier tech FoM + 70% historical peak ratchet)
//!   feeds BOTH `scripts/v2/directors/swarm_director.lua` and `scripts/v2/directors/wild_director.lua`.
//! - Uses integer half-slots (`max_crisis_half_slots = 4` default):
//!   - `VoidSwarm` (`BroodInvasion` / `SubspaceTremors` / 24m pre-breach reserve) = `2` half-slots
//!   - Major Wild Crusade (`Ironfang` / `Inversewake` / `Silicant`) = `2` half-slots
//!   - `Starweave` Surgical ProphecyStrike = `1` half-slot

use serde::{Deserialize, Serialize};

use crate::v2::military;
use crate::v2::types::{ColonizationStage, FrozenShipSpecs, OwnerId, PolityId, WorldV2};
use crate::v2::void_swarm::VoidSwarmStage;
use crate::v2::wild_factions::{is_non_civilized_polity, WildFactionKind};

pub const Y45_LAST_COLONY_GUARD_DAY: u64 = 16_200; // 45 years * 360 days
pub const SWARM_PRE_BREACH_RESERVE_MONTHS: u32 = 24;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CrisisMode {
    #[default]
    Staggered,
    Concurrent,
    Sandbox,
}

impl CrisisMode {
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "concurrent" => Self::Concurrent,
            "sandbox" => Self::Sandbox,
            _ => Self::Staggered,
        }
    }

    pub fn max_half_slots(self, configured: u8) -> u8 {
        let data = sc_v2_data::types::CompiledV2Data::official_base_static();
        self.max_half_slots_with_data(data, configured)
    }

    pub fn max_half_slots_with_data(
        self,
        data: &sc_v2_data::types::CompiledV2Data,
        configured: u8,
    ) -> u8 {
        let stag_min = data
            .i64_at("/combat/intel_and_mobilization/crisis_budget/staggered_min_slots", 2)
            .clamp(1, 255) as u8;
        let stag_max = data
            .i64_at("/combat/intel_and_mobilization/crisis_budget/staggered_max_slots", 12)
            .clamp(stag_min as i64, 255) as u8;
        let conc_floor = data
            .i64_at("/combat/intel_and_mobilization/crisis_budget/concurrent_min_floor", 6)
            .clamp(1, 255) as u8;
        let conc_max = data
            .i64_at("/combat/intel_and_mobilization/crisis_budget/concurrent_max_slots", 16)
            .clamp(4, 255) as u8;
        let sandbox = data
            .i64_at("/combat/intel_and_mobilization/crisis_budget/sandbox_slots", 255)
            .clamp(1, 255) as u8;
        match self {
            Self::Staggered => configured.clamp(stag_min, stag_max),
            Self::Concurrent => configured.max(conc_floor).clamp(4, conc_max),
            Self::Sandbox => sandbox,
        }
    }
}

/// Pure-integer snapshot of current civilized galaxy composite power shared by Minor Wild Crises
/// and Recurring Major Void Bio-Swarm Crises (ZERO floats, deterministic `BTreeMap` iteration).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GalacticCompositePowerSnapshot {
    pub active_warship_power: i64,
    pub industrial_baseline_power: i64,
    pub avg_tech_fom_bp: i64,
    /// Peak-ratcheted composite power (`>= peak_ratchet_pct%` of historical peak, preventing post-war paper-tiger dips).
    pub composite_power: i64,
}

#[inline]
fn hull_composite_power_i64(specs: &FrozenShipSpecs, armor_div: i64, hp_div: i64) -> i64 {
    specs
        .firepower_milli
        .saturating_add(specs.armor_milli / armor_div.max(1))
        .saturating_add(specs.max_hp_milli / hp_div.max(1))
        .max(1)
}

/// Compute unified civilized galactic composite power (standing fleets + planetary/shipyard industrial
/// capacity × average MegaCorp frontier tech FoM + peak ratchet) from `baked_combat.lua` (`0` daily Lua calls!).
pub fn evaluate_galactic_composite_power(world: &WorldV2) -> GalacticCompositePowerSnapshot {
    let luts = world.try_luts();
    let rule = |ptr: &str, dptr: &str, fb: i64| -> i64 {
        luts.map(|l| l.rule_i64(ptr, fb))
            .unwrap_or_else(|| world.data().i64_at(dptr, fb))
    };
    let armor_div = rule(
        "/crisis_power/hull_power_armor_div",
        "/combat/intel_and_mobilization/crisis_budget/hull_power_armor_div",
        2,
    )
    .max(1);
    let hp_div = rule(
        "/crisis_power/hull_power_hp_div",
        "/combat/intel_and_mobilization/crisis_budget/hull_power_hp_div",
        10,
    )
    .max(1);
    let ship_cap = rule(
        "/crisis_power/single_ship_power_cap",
        "/combat/intel_and_mobilization/crisis_budget/single_ship_power_cap",
        24_000_000,
    )
    .max(1);
    let planet_w = rule(
        "/crisis_power/planet_ind_weight",
        "/combat/intel_and_mobilization/crisis_budget/planet_ind_weight",
        360_000,
    ) as i128;
    let pop_w = rule(
        "/crisis_power/pop_100_ind_weight",
        "/combat/intel_and_mobilization/crisis_budget/pop_100_ind_weight",
        12_000,
    ) as i128;
    let berth_w = rule(
        "/crisis_power/berth_ind_weight",
        "/combat/intel_and_mobilization/crisis_budget/berth_ind_weight",
        420_000,
    ) as i128;
    let fom_min = rule(
        "/crisis_power/fom_min_bp",
        "/combat/intel_and_mobilization/crisis_budget/fom_min_bp",
        10_000,
    ) as i128;
    let fom_max = rule(
        "/crisis_power/fom_max_bp",
        "/combat/intel_and_mobilization/crisis_budget/fom_max_bp",
        18_000,
    )
    .max(fom_min as i64) as i128;
    let ind_div = rule(
        "/crisis_power/ind_composite_div",
        "/combat/intel_and_mobilization/crisis_budget/ind_composite_div",
        2,
    )
    .max(1) as i128;
    let comp_floor = rule(
        "/crisis_power/composite_floor",
        "/combat/intel_and_mobilization/crisis_budget/composite_floor",
        2_400_000,
    ) as i128;
    let ratchet_pct = rule(
        "/crisis_power/peak_ratchet_pct",
        "/combat/intel_and_mobilization/crisis_budget/peak_ratchet_pct",
        70,
    )
    .clamp(0, 100) as i128;

    let mut active_warship_power: i128 = 0;
    for sh in world.assets.ships.values() {
        if sh.hp_milli <= 0 || !military::is_warship(sh.specs.hull_class) {
            continue;
        }
        let is_civ = match &sh.owner {
            OwnerId::Polity(pid) => {
                !is_non_civilized_polity(pid)
                    && world.polities.get(pid).is_some_and(|p| !p.defeated)
            }
            OwnerId::NobleHouse(hid) => world
                .governance
                .houses
                .get(hid)
                .and_then(|h| world.polities.get(&h.polity_id))
                .is_some_and(|p| !p.defeated),
            _ => false,
        };
        if is_civ {
            active_warship_power = active_warship_power.saturating_add(
                hull_composite_power_i64(&sh.specs, armor_div, hp_div).min(ship_cap) as i128,
            );
        }
    }

    // Industrial/shipyard capacity baseline across living civilized planets and MegaCorp yards.
    let mut op_planets: i128 = 0;
    let mut pop_k_sum: i128 = 0;
    for pl in world.galaxy.planets.values() {
        if matches!(pl.stage, ColonizationStage::Operational)
            && pl.owner_polity.as_deref().is_some_and(|pid| {
                !is_non_civilized_polity(pid)
                    && world.polities.get(pid).is_some_and(|p| !p.defeated)
            })
        {
            op_planets += 1;
            pop_k_sum = pop_k_sum.saturating_add((pl.population / 100).max(1) as i128);
        }
    }
    let mut total_berths: i128 = 0;
    for c in world.corps.values() {
        let b: i128 = if c.assembly_yards.is_empty() {
            c.shipyard_bays as i128
        } else {
            c.assembly_yards.values().map(|y| y.berths as i128).sum()
        };
        total_berths = total_berths.saturating_add(b.max(1));
    }

    let mut fom_sum: i128 = 0;
    let mut fom_cnt: i128 = 0;
    for plan in world.contracts.patent_ecosystem.corp_rd_plans.values() {
        for fp in plan.frontiers.values() {
            let v = (fp.figure_of_merit_bp as i128).max(fom_min);
            fom_sum += v;
            fom_cnt += 1;
        }
    }
    let avg_tech_fom_bp: i128 = if fom_cnt > 0 {
        (fom_sum / fom_cnt).clamp(fom_min, fom_max)
    } else {
        fom_min
    };

    let raw_ind = op_planets * planet_w + pop_k_sum * pop_w + total_berths * berth_w;
    let industrial_baseline_power: i128 = (raw_ind * avg_tech_fom_bp) / 10_000;
    let current_composite = active_warship_power
        .saturating_add(industrial_baseline_power / ind_div)
        .max(comp_floor);

    let peak_floor =
        (world.governance.wild_factions.peak_galactic_composite_power as i128 * ratchet_pct) / 100;
    let composite_power = current_composite.max(peak_floor);

    GalacticCompositePowerSnapshot {
        active_warship_power: active_warship_power.min(i64::MAX as i128) as i64,
        industrial_baseline_power: industrial_baseline_power.min(i64::MAX as i128) as i64,
        avg_tech_fom_bp: avg_tech_fom_bp as i64,
        composite_power: composite_power.min(i64::MAX as i128) as i64,
    }
}

/// Update the ratcheting historical galactic composite power memory.
pub fn refresh_galactic_power_ratchet(world: &mut WorldV2) -> GalacticCompositePowerSnapshot {
    let snap = evaluate_galactic_composite_power(world);
    if snap.composite_power > world.governance.wild_factions.peak_galactic_composite_power {
        world.governance.wild_factions.peak_galactic_composite_power = snap.composite_power;
    }
    snap
}

/// Half-slot cost of a Wild Faction entering active crusade/strike phase (reads Layer-1 JSON truth!).
#[inline]
pub fn wild_faction_half_slot_cost(kind: WildFactionKind) -> u8 {
    sc_v2_data::types::CompiledV2Data::official_base_static()
        .wild_factions
        .factions
        .get(kind.polity_id())
        .map(|f| f.half_slot_cost)
        .unwrap_or(match kind {
            WildFactionKind::StarweaveCourt => 1,
            _ => 2,
        })
}

/// Half-slot cost reading from a live room's `CompiledV2Data` (supports live mods!).
#[inline]
pub fn wild_faction_half_slot_cost_world(world: &WorldV2, kind: WildFactionKind) -> u8 {
    world
        .data()
        .wild_factions
        .factions
        .get(kind.polity_id())
        .map(|f| f.half_slot_cost)
        .expect("validated wild faction definition")
}

/// Whether the Void Bio-Swarm is currently active OR inside its 24-month pre-breach reservation window
/// (supports BOTH Cycle 1 `Dormant` and Cycle 2+ recurring `Purged -> next_trigger_month`!).
pub fn is_void_swarm_reserving_or_active(world: &WorldV2) -> bool {
    let sw = &world.governance.void_swarm;
    if !sw.enabled {
        return false;
    }
    let reserve_lead = world.data().void_swarm.pre_breach_reserve_months;
    match sw.stage {
        VoidSwarmStage::SubspaceTremors | VoidSwarmStage::BroodInvasion => true,
        VoidSwarmStage::Dormant => {
            let now_m = world.clock.month_index();
            let reserve_start = sw.trigger_month.saturating_sub(reserve_lead);
            now_m >= reserve_start && now_m <= sw.trigger_month.saturating_add(24)
        }
        VoidSwarmStage::Purged => {
            if !world.data().void_swarm.recurring_enabled {
                return false;
            }
            let Some(next_m) = sw.next_trigger_month else {
                return false;
            };
            let now_m = world.clock.month_index();
            let reserve_start = next_m.saturating_sub(reserve_lead);
            now_m >= reserve_start && now_m <= next_m.saturating_add(24)
        }
    }
}

/// Count currently consumed crisis half-slots across Void Swarm + all 4 Wild Factions.
pub fn current_used_crisis_half_slots(world: &WorldV2) -> u8 {
    let swarm_cost = world
        .try_luts()
        .map(|l| l.rule_i64("/crisis_power/swarm_half_slot_cost", 2))
        .unwrap_or_else(|| {
            world.data().i64_at(
                "/combat/intel_and_mobilization/crisis_budget/swarm_half_slot_cost",
                2,
            )
        })
        .clamp(0, 255) as u8;
    let mut used: u8 = 0;
    if is_void_swarm_reserving_or_active(world) {
        used = used.saturating_add(swarm_cost);
    }

    for f in world.governance.wild_factions.factions.values() {
        if f.is_active_invasion() {
            used = used.saturating_add(wild_faction_half_slot_cost_world(world, f.kind));
        }
    }
    used
}

/// Check whether `kind` has available half-slot budget to launch a new active crusade/strike.
pub fn can_open_wild_crisis_front(world: &WorldV2, kind: WildFactionKind) -> bool {
    let mode = CrisisMode::parse(&world.rules_cfg.crisis_mode);
    // In default Staggered mode, pause opening brand-new Wild fronts while a Major Swarm crisis is active
    // or in final pre-breach tremors (existing wild wars are NEVER force-peaced!).
    if mode == CrisisMode::Staggered
        && world.governance.void_swarm.enabled
        && matches!(
            world.governance.void_swarm.stage,
            VoidSwarmStage::SubspaceTremors | VoidSwarmStage::BroodInvasion
        )
    {
        return false;
    }
    let max_slots = mode.max_half_slots_with_data(world.data(), world.rules_cfg.max_crisis_half_slots);
    let used = current_used_crisis_half_slots(world);
    let cost = wild_faction_half_slot_cost_world(world, kind);
    used.saturating_add(cost) <= max_slots
}

/// Count un-occupied operational planets currently held by a human polity (`legal_owner == pid` AND
/// `surface_controller.is_none()`).
pub fn count_unoccupied_operational_planets(world: &WorldV2, polity_id: &str) -> usize {
    world
        .galaxy
        .planets
        .values()
        .filter(|pl| {
            matches!(pl.stage, ColonizationStage::Operational)
                && pl.owner_polity.as_deref() == Some(polity_id)
                && world
                    .governance
                    .ground_warfare
                    .planet_forces
                    .get(&pl.id)
                    .and_then(|pf| pf.surface_controller.as_ref())
                    .is_none()
        })
        .count()
}

#[inline]
fn y45_guard_day(world: &WorldV2) -> u64 {
    world
        .try_luts()
        .map(|l| l.rule_i64("/crisis_power/y45_last_colony_guard_day", Y45_LAST_COLONY_GUARD_DAY as i64))
        .unwrap_or_else(|| {
            world.data().i64_at(
                "/combat/intel_and_mobilization/crisis_budget/y45_last_colony_guard_day",
                Y45_LAST_COLONY_GUARD_DAY as i64,
            )
        })
        .max(0) as u64
}

/// Anti-extinction Y045 guard checked strictly AT COMMIT TIME right before a Wild Faction seizes
/// a human planet (`06_final_design.md §3.2` — closes PA-B2 / Carbon B3!).
pub fn wild_may_seize_planet_at_commit(world: &WorldV2, planet_id: &str) -> bool {
    if world.clock.day >= y45_guard_day(world) {
        return true;
    }
    let Some(pl) = world.galaxy.planets.get(planet_id) else {
        return true;
    };
    let Some(ref owner_pid) = pl.owner_polity else {
        return true;
    };
    if is_non_civilized_polity(owner_pid) {
        return true;
    }
    count_unoccupied_operational_planets(world, owner_pid) > 1
}

/// Whether `polity_id` has spare colonies beyond the Y45 last-colony guard for wild target selection.
pub fn polity_has_spare_colonies_for_wild_target(world: &WorldV2, polity_id: &PolityId) -> bool {
    if world.clock.day >= y45_guard_day(world) {
        return count_unoccupied_operational_planets(world, polity_id) >= 1;
    }
    count_unoccupied_operational_planets(world, polity_id) > 1
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::v2::engine::new_world_v2;
    use crate::v2::policy_host::{PolicyHost, V2LuaPolicyHost};
    use crate::v2::types::{GalaxySpec, V2RulesConfig};
    use std::sync::Arc;

    #[test]
    fn crisis_budget_composite_power_respects_baked_lua_weight_override() {
        let mut w = new_world_v2(
            "cb_override".into(),
            &GalaxySpec {
                map_seed: "cb_seed".into(),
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
        let base = evaluate_galactic_composite_power(&w);

        let mut custom = (*sc_v2_data::types::CompiledV2Data::official_base()).clone();
        custom.bundle_hash = format!("{}-cb-override", custom.bundle_hash);
        *custom
            .merged_json_root
            .pointer_mut("/combat/intel_and_mobilization/crisis_budget/planet_ind_weight")
            .unwrap() = serde_json::json!(1_000_000);
        let custom_arc = Arc::new(custom);
        let host = V2LuaPolicyHost::compile_and_bake(custom_arc.clone()).unwrap();
        w.bundle_hash = custom_arc.bundle_hash.clone();
        w.bind_runtime(custom_arc, host.luts());

        let updated = evaluate_galactic_composite_power(&w);
        assert!(updated.industrial_baseline_power > base.industrial_baseline_power);
        assert!(updated.composite_power > base.composite_power);
    }
}
