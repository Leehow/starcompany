//! Zero-Mirror Atomic Force Transfer & Unified Ship-Removal Conservation Gate (`06_final_design.md §3.2`).
//!
//! Strict Invariants:
//! - NO mirror `ForceLot` table: seated troops live strictly in existing `PlanetPopPool` + `ship_cohorts`
//!   + `ship_ground_slices` + `ship_deck_states.cell_cohorts` + `planet_forces`.
//! - Detached slices live strictly on active `PlanetaryGroundCampaign::attacker_slices` (counted under
//!   `PlanetPopPool::ground_garrison_persons`) and `ShipBoardingCampaign::{pending_waves, attacker_by_cell}`
//!   (counted under `PlanetPopPool::assigned_ship_persons`).
//! - Every transfer follows single-commit two-phase discipline (`0 persons` Human `OriginCohort` drift).
//! - `finalize_ship_removal` is the SINGLE authoritative cleanup gate before removing any ship from
//!   `world.assets.ships` (combat kill, scuttle, enclave purge, decommission).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::v2::ground_warfare::{GroundUnitKind, GroundUnitSlice};
use crate::v2::ship::damage::distribute_cohorts_to_cells;
use crate::v2::ship_cohorts::{
    find_polity_for_origin_pool, normalize_cohorts, ShipCohortRole, ShipOriginCohort,
};
use crate::v2::types::{LocationId, OwnerId, PlanetId, PolityId, ShipId, WorldV2, PERSONS_PER_POP};

/// Tracked owner-tagged slice for detached boarding / landing troops (preserves allied troop ownership!).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnedGroundSlice {
    pub owner_polity: PolityId,
    pub origin_planet: PlanetId,
    pub unit_kind: GroundUnitKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_unit_id: Option<String>,
    pub heads: i64,
    /// True if drawn from non-human wild faction reserves (`uses_human_population == false`).
    #[serde(default)]
    pub is_non_human: bool,
    /// True if this exact slice physically carries an extracted `VisceralSample` / `RelicVault` specimen!
    /// NEVER merged with `carrying_sample == false` slices during normalization (closes Codex B5!).
    #[serde(default)]
    pub carrying_sample: bool,
}

impl OwnedGroundSlice {
    #[inline]
    pub fn canonical_unit_id(&self) -> &str {
        self.custom_unit_id
            .as_deref()
            .unwrap_or_else(|| self.unit_kind.as_str())
    }

    #[inline]
    pub fn is_builtin(&self, kind: GroundUnitKind) -> bool {
        self.custom_unit_id.is_none() && self.unit_kind == kind
    }
}

pub fn normalize_owned_slices(slices: &mut Vec<OwnedGroundSlice>) {
    slices.retain(|s| s.heads > 0);
    for s in slices.iter_mut() {
        if let Some(ref cid) = s.custom_unit_id {
            if let Ok(k) = GroundUnitKind::parse_str(cid) {
                s.unit_kind = k;
                s.custom_unit_id = None;
            }
        }
    }
    slices.sort_by(|a, b| {
        a.owner_polity
            .cmp(&b.owner_polity)
            .then_with(|| a.origin_planet.cmp(&b.origin_planet))
            .then_with(|| a.unit_kind.cmp(&b.unit_kind))
            .then_with(|| a.custom_unit_id.cmp(&b.custom_unit_id))
            .then_with(|| a.is_non_human.cmp(&b.is_non_human))
            .then_with(|| a.carrying_sample.cmp(&b.carrying_sample))
    });
    let mut merged: Vec<OwnedGroundSlice> = Vec::with_capacity(slices.len());
    for s in slices.drain(..) {
        if let Some(last) = merged.last_mut() {
            if last.owner_polity == s.owner_polity
                && last.origin_planet == s.origin_planet
                && last.unit_kind == s.unit_kind
                && last.custom_unit_id == s.custom_unit_id
                && last.is_non_human == s.is_non_human
                && last.carrying_sample == s.carrying_sample
            {
                last.heads = last.heads.saturating_add(s.heads);
                continue;
            }
        }
        merged.push(s);
    }
    *slices = merged;
}

pub fn normalize_ground_slices(slices: &mut Vec<GroundUnitSlice>) {
    slices.retain(|s| s.heads > 0);
    for s in slices.iter_mut() {
        if let Some(ref cid) = s.custom_unit_id {
            if let Ok(k) = GroundUnitKind::parse_str(cid) {
                s.unit_kind = k;
                s.custom_unit_id = None;
            }
        }
    }
    slices.sort_by(|a, b| {
        a.origin_planet
            .cmp(&b.origin_planet)
            .then_with(|| a.unit_kind.cmp(&b.unit_kind))
            .then_with(|| a.custom_unit_id.cmp(&b.custom_unit_id))
    });
    let mut merged: Vec<GroundUnitSlice> = Vec::with_capacity(slices.len());
    for s in slices.drain(..) {
        if let Some(last) = merged.last_mut() {
            if last.origin_planet == s.origin_planet
                && last.unit_kind == s.unit_kind
                && last.custom_unit_id == s.custom_unit_id
            {
                last.heads = last.heads.saturating_add(s.heads);
                continue;
            }
        }
        merged.push(s);
    }
    *slices = merged;
}

/// Synchronize `ship_deck_states[ship_id].cell_cohorts` with authoritative `world.assets.ship_cohorts[ship_id]`.
pub fn sync_ship_deck_cell_cohorts(world: &mut WorldV2, ship_id: &str) {
    let rules_data = world.data_arc();
    let cohorts = world
        .assets
        .ship_cohorts
        .get(ship_id)
        .cloned()
        .unwrap_or_default();
    if let Some(rt) = world.assets.ship_deck_states.get_mut(ship_id) {
        let geo = crate::v2::ship::build_deck_geometry_with_data(&rules_data, rt.layout.chassis);
        rt.cell_cohorts = distribute_cohorts_to_cells(&geo, &rt.layout, &cohorts);
    }
}

/// Deduct real deaths from an `origin_planet`'s `PlanetPopPool` (`assigned_ship_persons` or `ground_garrison_persons`)
/// and telescope `PlanetNode::population` cleanly (`0` drift).
pub fn deduct_origin_pool_casualties(
    world: &mut WorldV2,
    origin_planet: &str,
    dead: i64,
    from_ground_bucket: bool,
) {
    if dead <= 0 {
        return;
    }
    let Some(pid) = find_polity_for_origin_pool(world, origin_planet) else {
        return;
    };
    let mut delta_pop: i64 = 0;
    if let Some(pol) = world.polities.get_mut(&pid) {
        if let Some(pool) = pol.pop_pools.get_mut(origin_planet) {
            let prev_tot = pool.total_persons();
            if from_ground_bucket {
                // Ground casualties NEVER spill into `assigned_ship_persons` (strict 1:1 ship_cohorts mirror!).
                let take_g = pool.ground_garrison_persons.min(dead);
                pool.ground_garrison_persons -= take_g;
                let rem = dead - take_g;
                if rem > 0 {
                    let take_r = pool.naval_reserve_persons.min(rem);
                    pool.naval_reserve_persons -= take_r;
                    let rem2 = rem - take_r;
                    if rem2 > 0 {
                        let take_c = pool.civilian_persons.min(rem2);
                        pool.civilian_persons -= take_c;
                    }
                }
            } else {
                // Ship casualties deduct strictly from `assigned_ship_persons` (fallback reserve/civilian, never ground!).
                let take_s = pool.assigned_ship_persons.min(dead);
                pool.assigned_ship_persons -= take_s;
                let rem = dead - take_s;
                if rem > 0 {
                    let take_r = pool.naval_reserve_persons.min(rem);
                    pool.naval_reserve_persons -= take_r;
                    let rem2 = rem - take_r;
                    if rem2 > 0 {
                        let take_c = pool.civilian_persons.min(rem2);
                        pool.civilian_persons -= take_c;
                    }
                }
            }
            let next_tot = pool.total_persons();
            delta_pop = prev_tot.div_euclid(PERSONS_PER_POP) - next_tot.div_euclid(PERSONS_PER_POP);
        }
    }
    if delta_pop > 0 {
        if let Some(pl) = world.galaxy.planets.get_mut(origin_planet) {
            pl.population = (pl.population - delta_pop).max(0);
        }
    }
}

/// Atomically shift `heads` between `assigned_ship_persons` and `ground_garrison_persons` on `origin_planet`
/// (`total_persons()` is invariant -> `0 persons` drift!).
pub fn shift_origin_pool_bucket(
    world: &mut WorldV2,
    origin_planet: &str,
    heads: i64,
    ship_to_ground: bool,
) {
    if heads <= 0 {
        return;
    }
    let Some(pid) = find_polity_for_origin_pool(world, origin_planet) else {
        return;
    };
    if let Some(pol) = world.polities.get_mut(&pid) {
        if let Some(pool) = pol.pop_pools.get_mut(origin_planet) {
            if ship_to_ground {
                let mv = pool.assigned_ship_persons.min(heads);
                pool.assigned_ship_persons -= mv;
                pool.ground_garrison_persons += mv;
            } else {
                let mv = pool.ground_garrison_persons.min(heads);
                pool.ground_garrison_persons -= mv;
                pool.assigned_ship_persons += mv;
                let shortfall = heads - mv;
                if shortfall > 0 {
                    let take_r = pool.naval_reserve_persons.min(shortfall);
                    pool.naval_reserve_persons -= take_r;
                    pool.assigned_ship_persons += take_r;
                    let rem2 = shortfall - take_r;
                    if rem2 > 0 {
                        let take_c = pool.civilian_persons.min(rem2);
                        pool.civilian_persons -= take_c;
                        pool.assigned_ship_persons += take_c;
                    }
                }
            }
        }
    }
}

/// Atomically detach embarked `ship_ground_slices` (and matching `ShipCohortRole::Marine` in `ship_cohorts`)
/// from a fleet's ships for a `PlanetaryGroundCampaign`, shifting `assigned_ship_persons -> ground_garrison_persons`.
/// Eliminates Codex B2 (same fleet invading 2 planets simultaneously with duplicated troops!).
pub fn detach_fleet_slices_for_landing(
    world: &mut WorldV2,
    owner_polity: &str,
    ship_ids: &[ShipId],
    max_heads: Option<i64>,
) -> Vec<OwnedGroundSlice> {
    let mut remaining_budget = max_heads.unwrap_or(i64::MAX).max(0);
    let mut detached: Vec<OwnedGroundSlice> = Vec::new();
    let mut touched_ships: Vec<ShipId> = Vec::new();

    for sid in ship_ids {
        if remaining_budget <= 0 {
            break;
        }
        crate::v2::ground_warfare::reconcile_ship_ground_slices(world, sid);
        let mut per_origin_taken: Vec<(PlanetId, i64)> = Vec::new();
        if let Some(slices) = world
            .governance
            .ground_warfare
            .ship_ground_slices
            .get_mut(sid)
        {
            for sl in slices.iter_mut() {
                if remaining_budget <= 0 {
                    break;
                }
                if sl.heads > 0 {
                    let take = sl.heads.min(remaining_budget);
                    sl.heads -= take;
                    remaining_budget -= take;
                    detached.push(OwnedGroundSlice {
                        owner_polity: owner_polity.to_string(),
                        origin_planet: sl.origin_planet.clone(),
                        unit_kind: sl.unit_kind,
                        custom_unit_id: sl.custom_unit_id.clone(),
                        heads: take,
                        is_non_human: false,
                        carrying_sample: false,
                    });
                    per_origin_taken.push((sl.origin_planet.clone(), take));
                }
            }
            normalize_ground_slices(slices);
            if slices.is_empty() {
                world
                    .governance
                    .ground_warfare
                    .ship_ground_slices
                    .remove(sid);
            }
        }
        if !per_origin_taken.is_empty() {
            touched_ships.push(sid.clone());
            for (orig_pl, take) in per_origin_taken {
                let mut actually_removed = 0i64;
                if let Some(cohorts) = world.assets.ship_cohorts.get_mut(sid) {
                    let mut rem = take;
                    for c in cohorts.iter_mut() {
                        if rem <= 0 {
                            break;
                        }
                        if c.origin_planet == orig_pl
                            && c.role == ShipCohortRole::Marine
                            && c.persons > 0
                        {
                            let d = c.persons.min(rem);
                            c.persons -= d;
                            rem -= d;
                            actually_removed += d;
                        }
                    }
                    normalize_cohorts(cohorts);
                }
                if actually_removed > 0 {
                    shift_origin_pool_bucket(world, &orig_pl, actually_removed, true);
                }
            }
        }
    }

    for sid in touched_ships {
        sync_ship_deck_cell_cohorts(world, &sid);
    }
    normalize_owned_slices(&mut detached);
    detached
}

/// Atomically detach embarked `Marine` slices (and optionally surplus `NavalCrew` above `crew_min` if
/// `allow_surplus_crew` is true) from specific ship(s) for a boarding wave (`assigned_ship_persons` stays unchanged!).
pub fn detach_ship_slices_for_boarding(
    world: &mut WorldV2,
    owner_polity: &str,
    ship_ids: &[ShipId],
    preferred_unit_kind: Option<GroundUnitKind>,
    requested_heads: i64,
    allow_surplus_crew: bool,
) -> Vec<OwnedGroundSlice> {
    detach_ship_slices_for_boarding_by_id(
        world,
        owner_polity,
        ship_ids,
        preferred_unit_kind.map(GroundUnitKind::as_str),
        requested_heads,
        allow_surplus_crew,
    )
}

/// Open canonical-ID version of `detach_ship_slices_for_boarding` supporting all 128 base & modded units.
/// Resolves `corridor_deployable` directly from `world.data().ground_units`.
pub fn detach_ship_slices_for_boarding_by_id(
    world: &mut WorldV2,
    owner_polity: &str,
    ship_ids: &[ShipId],
    preferred_unit_id: Option<&str>,
    requested_heads: i64,
    allow_surplus_crew: bool,
) -> Vec<OwnedGroundSlice> {
    if requested_heads <= 0 {
        return Vec::new();
    }
    let data = crate::v2::ground_warfare::world_data_arc(world);
    let mut rem = requested_heads;
    let mut detached: Vec<OwnedGroundSlice> = Vec::new();
    let mut touched_ships: Vec<ShipId> = Vec::new();

    // Pass 1: Detach dedicated embarked `ship_ground_slices` (corridor-deployable branches only!)
    for pass_match_pref in [true, false] {
        if pass_match_pref && preferred_unit_id.is_none() {
            continue;
        }
        for sid in ship_ids {
            if rem <= 0 {
                break;
            }
            crate::v2::ground_warfare::reconcile_ship_ground_slices(world, sid);
            let mut per_origin_taken: Vec<(PlanetId, i64)> = Vec::new();
            if let Some(slices) = world
                .governance
                .ground_warfare
                .ship_ground_slices
                .get_mut(sid)
            {
                for sl in slices.iter_mut() {
                    if rem <= 0 {
                        break;
                    }
                    let corridor_ok = crate::v2::ground_warfare::lookup_ground_unit_def(
                        &data,
                        sl.canonical_unit_id(),
                    )
                    .is_some_and(|d| d.corridor_deployable);
                    if !corridor_ok || sl.heads <= 0 {
                        continue;
                    }
                    if pass_match_pref && Some(sl.canonical_unit_id()) != preferred_unit_id {
                        continue;
                    }
                    let take = sl.heads.min(rem);
                    sl.heads -= take;
                    rem -= take;
                    detached.push(OwnedGroundSlice {
                        owner_polity: owner_polity.to_string(),
                        origin_planet: sl.origin_planet.clone(),
                        unit_kind: sl.unit_kind,
                        custom_unit_id: sl.custom_unit_id.clone(),
                        heads: take,
                        is_non_human: false,
                        carrying_sample: false,
                    });
                    per_origin_taken.push((sl.origin_planet.clone(), take));
                }
                normalize_ground_slices(slices);
                if slices.is_empty() {
                    world
                        .governance
                        .ground_warfare
                        .ship_ground_slices
                        .remove(sid);
                }
            }
            if !per_origin_taken.is_empty() {
                touched_ships.push(sid.clone());
                for (orig_pl, take) in per_origin_taken {
                    if let Some(cohorts) = world.assets.ship_cohorts.get_mut(sid) {
                        let mut c_rem = take;
                        for c in cohorts.iter_mut() {
                            if c_rem <= 0 {
                                break;
                            }
                            if c.origin_planet == orig_pl
                                && c.role == ShipCohortRole::Marine
                                && c.persons > 0
                            {
                                let d = c.persons.min(c_rem);
                                c.persons -= d;
                                c_rem -= d;
                            }
                        }
                        normalize_cohorts(cohorts);
                    }
                }
            }
        }
    }

    // Pass 2: If still short and `allow_surplus_crew`, detach surplus `NavalCrew` above `crew_min` as armed naval boarding parties!
    if rem > 0 && allow_surplus_crew {
        for sid in ship_ids {
            if rem <= 0 {
                break;
            }
            let surplus = world
                .assets
                .ships
                .get(sid)
                .map(|s| (s.crew_assigned as i64 - s.specs.crew_min as i64).max(0))
                .unwrap_or(0);
            if surplus <= 0 {
                continue;
            }
            let take_cap = surplus.min(rem);
            let mut actually_taken: i64 = 0;
            if let Some(cohorts) = world.assets.ship_cohorts.get_mut(sid) {
                let mut left = take_cap;
                for c in cohorts.iter_mut() {
                    if left <= 0 {
                        break;
                    }
                    if c.role == ShipCohortRole::NavalCrew && c.persons > 0 {
                        let d = c.persons.min(left);
                        c.persons -= d;
                        left -= d;
                        actually_taken += d;
                        detached.push(OwnedGroundSlice {
                            owner_polity: owner_polity.to_string(),
                            origin_planet: c.origin_planet.clone(),
                            unit_kind: GroundUnitKind::LineInfantry,
                            custom_unit_id: None,
                            heads: d,
                            is_non_human: false,
                            carrying_sample: false,
                        });
                    }
                }
                normalize_cohorts(cohorts);
            }
            if actually_taken > 0 {
                if let Some(ship) = world.assets.ships.get_mut(sid) {
                    ship.crew_assigned = ship.crew_assigned.saturating_sub(actually_taken as u32);
                }
                rem -= actually_taken;
                touched_ships.push(sid.clone());
            }
        }
    }

    touched_ships.sort();
    touched_ships.dedup();
    for sid in touched_ships {
        sync_ship_deck_cell_cohorts(world, &sid);
    }
    normalize_owned_slices(&mut detached);
    detached
}

/// Apply branch-level losses to a detached `Vec<OwnedGroundSlice>`, deducting exact deaths from
/// `PlanetPopPool` (`ground_garrison_persons` if `from_ground_bucket`, else `assigned_ship_persons`).
pub fn apply_losses_to_detached_slices(
    world: &mut WorldV2,
    slices: &mut Vec<OwnedGroundSlice>,
    losses_by_kind: &BTreeMap<GroundUnitKind, i64>,
    from_ground_bucket: bool,
) -> i64 {
    let losses_by_id: BTreeMap<String, i64> = losses_by_kind
        .iter()
        .map(|(k, &v)| (k.as_str().to_string(), v))
        .collect();
    apply_losses_to_detached_slices_by_id(world, slices, &losses_by_id, from_ground_bucket)
}

/// Open canonical-ID version of `apply_losses_to_detached_slices` supporting all 128 base & modded units.
pub fn apply_losses_to_detached_slices_by_id(
    world: &mut WorldV2,
    slices: &mut Vec<OwnedGroundSlice>,
    losses_by_id: &BTreeMap<String, i64>,
    from_ground_bucket: bool,
) -> i64 {
    let mut total_dead: i64 = 0;
    let mut origin_dead: BTreeMap<PlanetId, i64> = BTreeMap::new();
    for (unit_id, &loss_target) in losses_by_id {
        let mut rem = loss_target;
        for sl in slices.iter_mut() {
            if rem <= 0 {
                break;
            }
            if sl.canonical_unit_id() == unit_id.as_str() && sl.heads > 0 {
                let take = sl.heads.min(rem);
                sl.heads -= take;
                rem -= take;
                total_dead += take;
                if !sl.is_non_human {
                    *origin_dead.entry(sl.origin_planet.clone()).or_insert(0) += take;
                }
            }
        }
    }
    normalize_owned_slices(slices);
    for (orig_pl, dead) in origin_dead {
        deduct_origin_pool_casualties(world, &orig_pl, dead, from_ground_bucket);
    }
    total_dead
}

/// Distribute a total batch casualty count `dead_batch` across `slices` deterministically using
/// Exact Largest Remainder Method (guaranteeing split/permutation invariance — closes Codex B4!).
pub fn apply_batch_casualties_largest_remainder(
    world: &mut WorldV2,
    slices: &mut Vec<OwnedGroundSlice>,
    dead_batch: i64,
    from_ground_bucket: bool,
) -> i64 {
    let total_heads: i64 = slices.iter().map(|s| s.heads.max(0)).sum();
    if total_heads <= 0 || dead_batch <= 0 {
        return 0;
    }
    let clamped_dead = dead_batch.min(total_heads);
    let mut allocs: Vec<(usize, i64, i128)> = Vec::with_capacity(slices.len());
    let mut assigned: i64 = 0;
    for (idx, sl) in slices.iter().enumerate() {
        let h = sl.heads.max(0);
        let num = (h as i128) * (clamped_dead as i128);
        let floor_d = (num / (total_heads as i128)) as i64;
        let rem = num % (total_heads as i128);
        assigned += floor_d;
        allocs.push((idx, floor_d, rem));
    }
    let mut extra = clamped_dead - assigned;
    // Sort by largest remainder descending, deterministic tie-break by index (slices already normalized/sorted!)
    allocs.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(&b.0)));
    for entry in &mut allocs {
        if extra <= 0 {
            break;
        }
        let max_h = slices[entry.0].heads.max(0);
        if entry.1 < max_h {
            entry.1 += 1;
            extra -= 1;
        }
    }

    let mut total_dead: i64 = 0;
    let mut origin_dead: BTreeMap<PlanetId, i64> = BTreeMap::new();
    for (idx, d, _) in allocs {
        if d <= 0 {
            continue;
        }
        let take = slices[idx].heads.min(d);
        slices[idx].heads -= take;
        total_dead += take;
        if !slices[idx].is_non_human {
            *origin_dead
                .entry(slices[idx].origin_planet.clone())
                .or_insert(0) += take;
        }
    }
    normalize_owned_slices(slices);
    for (orig_pl, dead) in origin_dead {
        deduct_origin_pool_casualties(world, &orig_pl, dead, from_ground_bucket);
    }
    total_dead
}

/// Deposit human `OwnedGroundSlice`s directly onto an existing alive ship (`Marine` cohort + `ship_ground_slices`).
/// If `from_ground_bucket` is true, atomically shifts `ground_garrison_persons -> assigned_ship_persons`.
pub fn deposit_slices_onto_ship(
    world: &mut WorldV2,
    ship_id: &str,
    slices: Vec<OwnedGroundSlice>,
    from_ground_bucket: bool,
) {
    let mut touched = false;
    for sl in slices {
        if sl.heads <= 0 || sl.is_non_human {
            continue;
        }
        touched = true;
        if from_ground_bucket {
            shift_origin_pool_bucket(world, &sl.origin_planet, sl.heads, false);
        }
        let cohorts = world
            .assets
            .ship_cohorts
            .entry(ship_id.to_string())
            .or_default();
        cohorts.push(ShipOriginCohort {
            origin_planet: sl.origin_planet.clone(),
            role: ShipCohortRole::Marine,
            persons: sl.heads,
        });
        normalize_cohorts(cohorts);

        let gs = world
            .governance
            .ground_warfare
            .ship_ground_slices
            .entry(ship_id.to_string())
            .or_default();
        gs.push(GroundUnitSlice {
            origin_planet: sl.origin_planet,
            unit_kind: sl.unit_kind,
            custom_unit_id: sl.custom_unit_id,
            heads: sl.heads,
        });
        normalize_ground_slices(gs);
    }
    if touched {
        sync_ship_deck_cell_cohorts(world, ship_id);
    }
}

/// Explicit delivery confirmation returned by `return_detached_slices_with_report` (closes Codex B5!).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReturnSliceDelivery {
    pub to_ship_heads: i64,
    pub to_planet_heads: i64,
    pub to_pool_heads: i64,
    /// Strictly true ONLY when a `carrying_sample == true` slice actually boarded a live friendly ship!
    pub sample_delivered_to_ship: bool,
    pub sample_owner_polity: Option<PolityId>,
}

/// Return surviving detached `OwnedGroundSlice`s safely back to a surviving friendly ship, planet, or origin pool,
/// returning an explicit `ReturnSliceDelivery` confirmation report.
pub fn return_detached_slices_with_report(
    world: &mut WorldV2,
    system_id: &str,
    preferred_ship_id: Option<&str>,
    slices: Vec<OwnedGroundSlice>,
    from_ground_bucket: bool,
) -> ReturnSliceDelivery {
    let mut report = ReturnSliceDelivery::default();
    for sl in slices {
        if sl.heads <= 0 || sl.is_non_human {
            continue;
        }
        let carrying = sl.carrying_sample;
        let owner_pid = sl.owner_polity.clone();
        let heads = sl.heads;

        // 1. Try preferred ship if alive and in system and owned by `sl.owner_polity`
        let target_ship: Option<ShipId> = preferred_ship_id
            .and_then(|sid| world.assets.ships.get(sid))
            .filter(|s| {
                s.hp_milli > 0
                    && s.owner == OwnerId::Polity(sl.owner_polity.clone())
                    && matches!(&s.location, LocationId::System(sy) | LocationId::Depot(sy) if sy == system_id)
            })
            .map(|s| s.id.clone())
            .or_else(|| {
                // Any surviving ship of `sl.owner_polity` in `system_id`
                world
                    .assets
                    .ships
                    .values()
                    .find(|s| {
                        s.hp_milli > 0
                            && s.owner == OwnerId::Polity(sl.owner_polity.clone())
                            && matches!(&s.location, LocationId::System(sy) | LocationId::Depot(sy) if sy == system_id)
                    })
                    .map(|s| s.id.clone())
            });

        if let Some(sid) = target_ship {
            deposit_slices_onto_ship(world, &sid, vec![sl], from_ground_bucket);
            report.to_ship_heads = report.to_ship_heads.saturating_add(heads);
            if carrying {
                report.sample_delivered_to_ship = true;
                report.sample_owner_polity = Some(owner_pid);
            }
            continue;
        }

        // 2. Try friendly planet in `system_id` (NOTE: planet fallback does NOT deliver bio-excision ship samples!)
        let friendly_planet = world.galaxy.systems.get(system_id).and_then(|sys| {
            sys.planet_ids
                .iter()
                .find(|pid| {
                    world
                        .galaxy
                        .planets
                        .get(*pid)
                        .is_some_and(|p| p.owner_polity.as_deref() == Some(sl.owner_polity.as_str()))
                })
                .cloned()
        });
        if let Some(pl_id) = friendly_planet {
            if !from_ground_bucket {
                shift_origin_pool_bucket(world, &sl.origin_planet, sl.heads, true);
            }
            let pf = world
                .governance
                .ground_warfare
                .planet_forces
                .entry(pl_id.clone())
                .or_insert_with(|| crate::v2::ground_warfare::PlanetGroundForces {
                    planet_id: pl_id,
                    ..Default::default()
                });
            pf.garrison_slices.push(GroundUnitSlice {
                origin_planet: sl.origin_planet,
                unit_kind: sl.unit_kind,
                custom_unit_id: sl.custom_unit_id,
                heads: sl.heads,
            });
            normalize_ground_slices(&mut pf.garrison_slices);
            report.to_planet_heads = report.to_planet_heads.saturating_add(heads);
            continue;
        }

        // 3. Fallback: return survivors cleanly to `origin_planet`'s `PlanetPopPool::naval_reserve_persons` (`0` drift!)
        let mut actual_moved = 0i64;
        if let Some(pid) = find_polity_for_origin_pool(world, &sl.origin_planet) {
            if let Some(pool) = world
                .polities
                .get_mut(&pid)
                .and_then(|p| p.pop_pools.get_mut(&sl.origin_planet))
            {
                if from_ground_bucket {
                    let mv = pool.ground_garrison_persons.min(sl.heads);
                    pool.ground_garrison_persons -= mv;
                    pool.naval_reserve_persons += mv;
                    actual_moved = mv;
                } else {
                    let mv = pool.assigned_ship_persons.min(sl.heads);
                    pool.assigned_ship_persons -= mv;
                    pool.naval_reserve_persons += mv;
                    actual_moved = mv;
                }
            }
        }
        report.to_pool_heads = report.to_pool_heads.saturating_add(actual_moved);
    }
    report
}

/// Return surviving detached `OwnedGroundSlice`s safely back to:
/// 1) A preferred/same-system surviving ship owned by `sl.owner_polity`, OR
/// 2) A same-system friendly planet garrison, OR
/// 3) Their exact `origin_planet`'s `PlanetPopPool` (`naval_reserve_persons`), guaranteeing `0 persons` drift!
pub fn return_detached_slices_safely(
    world: &mut WorldV2,
    system_id: &str,
    preferred_ship_id: Option<&str>,
    slices: Vec<OwnedGroundSlice>,
    from_ground_bucket: bool,
) {
    let _ = return_detached_slices_with_report(
        world,
        system_id,
        preferred_ship_id,
        slices,
        from_ground_bucket,
    );
}

/// Atomically retire ALL human troops in a detached slice list (e.g., ship destroyed / scuttled).
pub fn retire_all_detached_slices(
    world: &mut WorldV2,
    slices: Vec<OwnedGroundSlice>,
    from_ground_bucket: bool,
) -> i64 {
    let mut total_dead: i64 = 0;
    for sl in slices {
        if sl.heads <= 0 {
            continue;
        }
        total_dead += sl.heads;
        if !sl.is_non_human {
            deduct_origin_pool_casualties(world, &sl.origin_planet, sl.heads, from_ground_bucket);
        }
    }
    total_dead
}

/// Zero-black-hole protocol when a non-human Wild Faction captures a human ship (closes Codex B5 & Party A-B2!):
/// - Applies `15%` capture/evacuation casualties via `deduct_origin_pool_casualties`;
/// - Immediately evacuates `85%` survivors straight back to each exact `origin_planet_id`'s `PlanetPopPool`
///   (keyed by `origin_planet`, so even if their original polity later falls, `0` drift is guaranteed!);
/// - Leaves the captured Wild Warhulk with ZERO human cohorts (`ship_cohorts`, `ship_ground_slices`, `cell_cohorts` empty).
pub fn evacuate_human_ship_for_wild_capture(world: &mut WorldV2, ship_id: &str) -> (i64, i64) {
    let cohorts = world
        .assets
        .ship_cohorts
        .remove(ship_id)
        .unwrap_or_default();
    world
        .governance
        .ground_warfare
        .ship_ground_slices
        .remove(ship_id);
    if let Some(rt) = world.assets.ship_deck_states.get_mut(ship_id) {
        rt.cell_cohorts.clear();
    }
    if let Some(ship) = world.assets.ships.get_mut(ship_id) {
        ship.crew_assigned = 0;
    }

    let evac_loss_bp = world
        .try_luts()
        .map(|l| l.rule_i64("/intel_mob/wild_capture_evac_loss_bp", 1_500))
        .unwrap_or_else(|| {
            world.data().i64_at(
                "/combat/intel_and_mobilization/force_transfer/wild_capture_evac_loss_bp",
                1_500,
            )
        })
        .clamp(0, 10_000);

    let mut total_dead: i64 = 0;
    let mut total_evacuated: i64 = 0;
    for c in cohorts {
        if c.persons <= 0 {
            continue;
        }
        let dead = (c.persons * evac_loss_bp + 5_000) / 10_000;
        let surv = (c.persons - dead).max(0);
        if dead > 0 {
            deduct_origin_pool_casualties(world, &c.origin_planet, dead, false);
            total_dead += dead;
        }
        if surv > 0 {
            let mut actual_evac = 0i64;
            if let Some(pid) = find_polity_for_origin_pool(world, &c.origin_planet) {
                if let Some(pool) = world
                    .polities
                    .get_mut(&pid)
                    .and_then(|p| p.pop_pools.get_mut(&c.origin_planet))
                {
                    let mv = pool.assigned_ship_persons.min(surv);
                    pool.assigned_ship_persons -= mv;
                    match c.role {
                        ShipCohortRole::Civilian | ShipCohortRole::Passenger => {
                            pool.civilian_persons += mv;
                        }
                        _ => {
                            pool.naval_reserve_persons += mv;
                        }
                    }
                    actual_evac = mv;
                }
            }
            total_evacuated += actual_evac;
        }
    }
    (total_dead, total_evacuated)
}

/// SINGLE authoritative ship-removal gate (`06_final_design.md §3.2`, closes Codex B5!):
/// MUST be invoked BEFORE removing any ship from `world.assets.ships` (combat kill, scuttle, enclave purge, scrap).
/// Settles active boarding campaigns, pending waves, human cohorts, deck state, and intel cleanly (`0` drift).
pub fn finalize_ship_removal(world: &mut WorldV2, ship_id: &str, reason: &str) {
    // 1. If this ship is currently the target of an active boarding campaign, settle & close it atomically!
    if world.assets.active_boardings.contains_key(ship_id) {
        let _ = crate::v2::boarding_combat::conclude_boarding_on_ship_destroyed(
            world,
            ship_id,
            reason,
        );
    }

    // 2. If this ship had pending waves heading to OTHER ships, detach its `source_ship_id` cleanly
    for camp in world.assets.active_boardings.values_mut() {
        for wave in &mut camp.pending_waves {
            if wave.source_ship_id.as_deref() == Some(ship_id) {
                wave.source_ship_id = None;
            }
        }
    }

    // 3. Retire any remaining human cohorts on this ship cleanly (no-op for non-human wild/swarm hulls)
    let is_non_civ = world
        .assets
        .ships
        .get(ship_id)
        .is_some_and(|s| crate::v2::wild_factions::is_non_civilized_owner(&s.owner));
    let cohorts = world
        .assets
        .ship_cohorts
        .remove(ship_id)
        .unwrap_or_default();
    if !is_non_civ {
        for c in cohorts {
            if c.persons > 0 {
                deduct_origin_pool_casualties(world, &c.origin_planet, c.persons, false);
            }
        }
    }

    // 3b. Extract remaining Starweave soul quota before dropping `ship_deck_states` (closes Codex B1/B2!).
    let is_starweave_ship = world
        .assets
        .ships
        .get(ship_id)
        .is_some_and(|s| s.owner == OwnerId::Polity(crate::v2::wild_factions::WILD_STARWEAVE_ID.to_string()));
    if is_starweave_ship {
        if let Some(rt) = world.assets.ship_deck_states.get_mut(ship_id) {
            if let Some(ar) = rt.alien_runtime.as_mut() {
                let rem_souls = ar.starweave_soul_quota;
                ar.starweave_soul_quota = 0;
                if rem_souls > 0 {
                    if let Some(sw) = world
                        .governance
                        .wild_factions
                        .factions
                        .get_mut(crate::v2::wild_factions::WILD_STARWEAVE_ID)
                    {
                        let mv = rem_souls.min(sw.starweave_souls_committed);
                        sw.starweave_souls_committed -= mv;
                        sw.starweave_souls_lost = sw.starweave_souls_lost.saturating_add(mv);
                    }
                }
            }
        }
    }

    // 4. Clean auxiliary ship maps
    world
        .governance
        .ground_warfare
        .ship_ground_slices
        .remove(ship_id);
    world.assets.ship_deck_states.remove(ship_id);
    world.assets.ship_internal_defenses.remove(ship_id);
    world.assets.ship_damage_profiles.remove(ship_id);
    world.assets.space_cities.remove(ship_id);
    world.assets.peacetime_ship_ops.remove(ship_id);
    crate::v2::ship_intel::cleanup_ship_intel_on_removal(world, ship_id);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::v2::engine::new_world_v2;
    use crate::v2::policy_host::{PolicyHost, V2LuaPolicyHost};
    use crate::v2::types::{GalaxySpec, V2RulesConfig};
    use std::sync::Arc;

    #[test]
    fn wild_capture_evac_loss_rate_respects_baked_lua_override_and_conserves_cohorts() {
        let mut w = new_world_v2(
            "ft_evac_override".into(),
            &GalaxySpec {
                map_seed: "ft_evac_seed".into(),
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
        let ship_id = w
            .assets
            .ships
            .values()
            .find(|s| s.owner == OwnerId::Polity(pid.clone()) && s.crew_assigned >= 1_000)
            .unwrap()
            .id
            .clone();
        let crew_before = w.assets.ships[&ship_id].crew_assigned as i64;

        let mut custom = (*sc_v2_data::types::CompiledV2Data::official_base()).clone();
        custom.bundle_hash = format!("{}-evac-override", custom.bundle_hash);
        *custom
            .merged_json_root
            .pointer_mut("/combat/intel_and_mobilization/force_transfer/wild_capture_evac_loss_bp")
            .unwrap() = serde_json::json!(2_500);
        let custom_arc = Arc::new(custom);
        let host = V2LuaPolicyHost::compile_and_bake(custom_arc.clone()).unwrap();
        w.bundle_hash = custom_arc.bundle_hash.clone();
        w.bind_runtime(custom_arc, host.luts());

        let (dead, evac) = evacuate_human_ship_for_wild_capture(&mut w, &ship_id);
        assert_eq!(dead, (crew_before * 2_500 + 5_000) / 10_000);
        assert_eq!(dead + evac, crew_before);
    }
}
