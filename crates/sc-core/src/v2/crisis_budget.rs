//! Half-Slot Multi-Crisis Director (`06_final_design.md §3.4 D2`).
//!
//! Coordinates the Void Bio-Swarm and all Four Wild Deep-Space Factions across 100 years:
//! - Uses integer half-slots (`max_crisis_half_slots = 4` default):
//!   - `VoidSwarm` (`BroodInvasion`) = `2` half-slots (reserved proactively from Year 43+!)
//!   - Major Wild Crusade (`Ironfang` SporeCrusade / `Inversewake` RiftIncursion / `Silicant` RelicCrusade) = `2` half-slots
//!   - `Starweave` Surgical ProphecyStrike = `1` half-slot
//! - Supports Lua-configurable `CrisisMode` (`Staggered | Concurrent | Sandbox`).
//! - Enforces atomic **commit-time Y045 last-colony survival guard** so concurrent invasions can NEVER
//!   wipe out any of the 7 human civilizations before Year 45 (`day < 16_200`).

use serde::{Deserialize, Serialize};

use crate::v2::types::{ColonizationStage, PolityId, WorldV2};
use crate::v2::void_swarm::VoidSwarmStage;
use crate::v2::wild_factions::{is_non_civilized_polity, WildFactionKind};

pub const Y45_LAST_COLONY_GUARD_DAY: u64 = 16_200; // 45 years * 360 days
pub const SWARM_RESERVE_START_MONTH: u32 = 43 * 12; // Year 43 proactive 2 half-slot reserve

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CrisisMode {
    #[default]
    Staggered,
    Concurrent,
    Sandbox,
}

impl CrisisMode {
    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "concurrent" => Self::Concurrent,
            "sandbox" => Self::Sandbox,
            _ => Self::Staggered,
        }
    }

    pub fn max_half_slots(self, configured_cap: u8) -> u8 {
        match self {
            Self::Staggered => configured_cap.clamp(2, 6),
            Self::Concurrent => configured_cap.saturating_add(2).clamp(4, 8),
            Self::Sandbox => 12,
        }
    }
}

/// Half-slot cost of a Wild Faction entering active crusade/strike phase.
#[inline]
pub fn wild_faction_half_slot_cost(kind: WildFactionKind) -> u8 {
    match kind {
        WildFactionKind::StarweaveCourt => 1,
        WildFactionKind::IronfangHolds
        | WildFactionKind::InversewakeCovenant
        | WildFactionKind::SilicantConcord => 2,
    }
}

/// Count currently consumed crisis half-slots across Void Swarm + all 4 Wild Factions.
pub fn current_used_crisis_half_slots(world: &WorldV2) -> u8 {
    let mut used: u8 = 0;
    let swarm_active = world.governance.void_swarm.enabled
        && matches!(
            world.governance.void_swarm.stage,
            VoidSwarmStage::SubspaceTremors | VoidSwarmStage::BroodInvasion
        );
    if swarm_active {
        used = used.saturating_add(2);
    } else if world.governance.void_swarm.enabled
        && world.governance.void_swarm.stage == VoidSwarmStage::Dormant
        && world.clock.month_index() >= SWARM_RESERVE_START_MONTH
        && world.clock.month_index() <= world.governance.void_swarm.trigger_month + 24
    {
        // Proactively reserve 2 half-slots for the approaching Year-45 Void Bio-Swarm!
        used = used.saturating_add(2);
    }

    for f in world.governance.wild_factions.factions.values() {
        if !f.purged && f.is_active_invasion() {
            used = used.saturating_add(wild_faction_half_slot_cost(f.kind));
        }
    }
    used
}

/// Check whether `kind` has available half-slot budget to launch a new active crusade/strike.
pub fn can_open_wild_crisis_front(world: &WorldV2, kind: WildFactionKind) -> bool {
    let mode = CrisisMode::parse(&world.rules_cfg.crisis_mode);
    let max_slots = mode.max_half_slots(world.rules_cfg.max_crisis_half_slots);
    let used = current_used_crisis_half_slots(world);
    let cost = wild_faction_half_slot_cost(kind);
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

/// Atomic **commit-time** Y045 last-colony survival guard (closes Codex M6!):
/// Before Year 45 (`day < 16_200`), a Wild Faction may NOT seize a human empire's final remaining
/// un-occupied operational colony (preventing concurrent two-invader early extinction!).
pub fn wild_may_seize_planet_at_commit(world: &WorldV2, planet_id: &str) -> bool {
    if world.clock.day >= Y45_LAST_COLONY_GUARD_DAY {
        return true;
    }
    let Some(owner_pid) = world
        .galaxy
        .planets
        .get(planet_id)
        .and_then(|pl| pl.owner_polity.as_deref())
    else {
        return true;
    };
    if is_non_civilized_polity(owner_pid) {
        return true;
    }
    count_unoccupied_operational_planets(world, owner_pid) > 1
}

/// Check whether a human polity is eligible as a Wild Faction target before Y045 (must have `>= 2` colonies).
pub fn polity_has_spare_colonies_for_wild_target(world: &WorldV2, polity_id: &PolityId) -> bool {
    if world.clock.day >= Y45_LAST_COLONY_GUARD_DAY {
        return true;
    }
    count_unoccupied_operational_planets(world, polity_id) > 1
}
