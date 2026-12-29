//! Conserved Natural-Person Shipboard Population Ledger (`OriginCohort`).
//!
//! Invariants:
//! - Pure-integer (`i64` / `i128`) natural-person accounting (`ZERO f64`, `ZERO HashMap`).
//! - Every person aboard a polity-backed ship is tracked by `(origin_planet, role, persons)`
//!   in `world.assets.ship_cohorts[ship_id]`.
//! - Across the entire galaxy, for every `PlanetPopPool` on every `planet_id`:
//!   `sum_{ship, cohort.origin_planet == planet_id} cohort.persons == pool.assigned_ship_persons`.
//! - Boarding capture converts `NavalCrew` and `Marine` cohorts into `Prisoner` keeping their
//!   exact `origin_planet`, setting `ship.crew_assigned = 0` while preserving 100% planetary
//!   `PlanetPopPool` balance.
//! - Casualties allocate deterministically via Hamilton's largest-remainder method in `i128`
//!   and deduct back to each cohort's exact `origin_planet` (`assigned_ship_persons` +
//!   telescoping `PERSONS_PER_POP` brackets on `galaxy.planets[origin].population`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::hooks::CoreError;
use crate::v2::types::{
    ColonizationStage, LocationId, OwnerId, PlanetId, PolityId, ShipId, WorldV2, PERSONS_PER_POP,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShipCohortRole {
    NavalCrew,
    Marine,
    Civilian,
    Passenger,
    Prisoner,
}

impl ShipCohortRole {
    pub fn label_zh(self) -> &'static str {
        match self {
            ShipCohortRole::NavalCrew => "舰员",
            ShipCohortRole::Marine => "陆战队",
            ShipCohortRole::Civilian => "随舰平民",
            ShipCohortRole::Passenger => "旅客",
            ShipCohortRole::Prisoner => "战俘",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ShipOriginCohort {
    pub origin_planet: PlanetId,
    pub role: ShipCohortRole,
    pub persons: i64,
}

/// Normalize a cohort slice in-place: drop `<= 0` entries, sort by `(origin_planet, role)`,
/// and merge adjacent identical `(origin_planet, role)` rows.
pub(crate) fn normalize_cohorts(cohorts: &mut Vec<ShipOriginCohort>) {
    cohorts.retain(|c| c.persons > 0);
    cohorts.sort_by(|a, b| {
        a.origin_planet
            .cmp(&b.origin_planet)
            .then_with(|| a.role.cmp(&b.role))
    });
    let mut merged: Vec<ShipOriginCohort> = Vec::with_capacity(cohorts.len());
    for c in cohorts.drain(..) {
        if let Some(last) = merged.last_mut() {
            if last.origin_planet == c.origin_planet && last.role == c.role {
                last.persons = last.persons.saturating_add(c.persons);
                continue;
            }
        }
        merged.push(c);
    }
    *cohorts = merged;
}

/// Atomically merge a transferred `PlanetPopPool` into `dst` without overwriting an existing pool.
pub(crate) fn merge_planet_pop_pool(
    dst: &mut BTreeMap<PlanetId, crate::v2::types::PlanetPopPool>,
    pl_id: PlanetId,
    src: crate::v2::types::PlanetPopPool,
) {
    match dst.entry(pl_id) {
        std::collections::btree_map::Entry::Vacant(v) => {
            v.insert(src);
        }
        std::collections::btree_map::Entry::Occupied(mut o) => {
            let e = o.get_mut();
            e.civilian_persons = e.civilian_persons.saturating_add(src.civilian_persons);
            e.training_persons = e.training_persons.saturating_add(src.training_persons);
            e.naval_reserve_persons = e
                .naval_reserve_persons
                .saturating_add(src.naval_reserve_persons);
            e.demob_persons = e.demob_persons.saturating_add(src.demob_persons);
            e.assigned_ship_persons = e
                .assigned_ship_persons
                .saturating_add(src.assigned_ship_persons);
            e.ground_training_persons = e
                .ground_training_persons
                .saturating_add(src.ground_training_persons);
            e.ground_garrison_persons = e
                .ground_garrison_persons
                .saturating_add(src.ground_garrison_persons);
            e.monthly_drafted_persons = e
                .monthly_drafted_persons
                .saturating_add(src.monthly_drafted_persons);
            e.training_cohorts.extend(src.training_cohorts);
            e.demob_cohorts.extend(src.demob_cohorts);
        }
    }
}

/// Find the polity holding the authoritative `PlanetPopPool` for `planet_id`.
pub fn find_polity_for_origin_pool(world: &WorldV2, planet_id: &str) -> Option<PolityId> {
    if let Some(owner_pid) = world
        .galaxy
        .planets
        .get(planet_id)
        .and_then(|p| p.owner_polity.as_ref())
    {
        if world
            .polities
            .get(owner_pid)
            .is_some_and(|pol| pol.pop_pools.contains_key(planet_id))
        {
            return Some(owner_pid.clone());
        }
    }
    for (pid, pol) in &world.polities {
        if pol.pop_pools.contains_key(planet_id) {
            return Some(pid.clone());
        }
    }
    None
}

/// Total active operating `NavalCrew` persons recorded in `cohorts`.
pub fn naval_crew_persons(cohorts: &[ShipOriginCohort]) -> i64 {
    cohorts
        .iter()
        .filter(|c| c.role == ShipCohortRole::NavalCrew && c.persons > 0)
        .map(|c| c.persons)
        .sum()
}

/// Total natural persons across all roles aboard `ship_id`.
pub fn total_shipboard_persons(world: &WorldV2, ship_id: &str) -> i64 {
    world
        .assets
        .ship_cohorts
        .get(ship_id)
        .map(|cs| cs.iter().filter(|c| c.persons > 0).map(|c| c.persons).sum())
        .unwrap_or(0)
}

fn sync_ship_crew_assigned(world: &mut WorldV2, ship_id: &str) {
    let nav = world
        .assets
        .ship_cohorts
        .get(ship_id)
        .map(|cs| naval_crew_persons(cs))
        .unwrap_or(0)
        .max(0);
    if let Some(ship) = world.assets.ships.get_mut(ship_id) {
        if matches!(&ship.owner, OwnerId::Polity(_)) || nav > 0 {
            ship.crew_assigned = u32::try_from(nav).unwrap_or(u32::MAX);
        }
    }
}

/// Seamlessly migrate any legacy ship with `crew_assigned > 0` and missing/incomplete `ship_cohorts`
/// by attributing `NavalCrew` cohorts to the owning polity's unattributed `assigned_ship_persons` planets.
pub fn reconcile_or_migrate_ship_cohorts(world: &mut WorldV2) {
    // 1. Collect civilized planets with `assigned_ship_persons > 0` into a compact sorted flat Vec
    //    `(pl_id, max_assigned, tracked)` (L1-resident, ZERO BTreeMap allocations on steady state!),
    //    then fuse Step 1 (lockstep two-pointer walk over `ship_cohorts` & `ships`) with the clean-state
    //    cohort tally so steady-state ticks perform ONE linear scan with ZERO `ships.get` lookups!
    let mut dirty_remove: Vec<ShipId> = Vec::new();
    let mut dirty_norm: Vec<ShipId> = Vec::new();

    // Scoped read pass: lockstep prune/norm detection + clean-state planet tally without mutating `world`.
    let clean_early_done: bool = {
        let mut planet_tracked: Vec<(&str, i64, i64)> = Vec::new();
        for (pid, pol) in &world.polities {
            if crate::v2::wild_factions::is_non_civilized_polity(pid) {
                continue;
            }
            for (pl_id, pool) in &pol.pop_pools {
                if pool.assigned_ship_persons > 0 {
                    planet_tracked.push((pl_id.as_str(), pool.assigned_ship_persons, 0));
                }
            }
        }
        planet_tracked.sort_unstable_by_key(|&(pl, _, _)| pl);
        // Deduplicate planet IDs (keeping max `assigned_ship_persons` if a synthetic test puts one
        // planet in two polities' `pop_pools`, preserving 100% exact per-planet semantics).
        let mut write = 0usize;
        for read in 0..planet_tracked.len() {
            let cur = planet_tracked[read];
            if write > 0 && planet_tracked[write - 1].0 == cur.0 {
                if cur.1 > planet_tracked[write - 1].1 {
                    planet_tracked[write - 1].1 = cur.1;
                }
            } else {
                planet_tracked[write] = cur;
                write += 1;
            }
        }
        planet_tracked.truncate(write);

        let mut last_hit: Option<(&str, usize)> = None;
        let has_assigned_planets = !planet_tracked.is_empty();

        // Lockstep two-pointer walk over ascending `ship_cohorts` and ascending `ships` (ZERO `BTreeMap::get`!).
        let mut ships_iter = world.assets.ships.iter().peekable();
        for (sid, list) in &world.assets.ship_cohorts {
            let mut ship_opt: Option<&crate::v2::types::ShipInstance> = None;
            while let Some(&(ship_key, ship)) = ships_iter.peek() {
                match ship_key.cmp(sid) {
                    std::cmp::Ordering::Less => {
                        ships_iter.next();
                    }
                    std::cmp::Ordering::Equal => {
                        ship_opt = Some(ship);
                        ships_iter.next();
                        break;
                    }
                    std::cmp::Ordering::Greater => {
                        break;
                    }
                }
            }
            let remove = match ship_opt {
                None => true,
                Some(s) => {
                    list.is_empty()
                        || crate::v2::wild_factions::is_non_civilized_owner(&s.owner)
                }
            };
            if remove {
                dirty_remove.push(sid.clone());
                continue;
            }
            let mut needs_norm = false;
            for i in 0..list.len() {
                if list[i].persons <= 0 {
                    needs_norm = true;
                    break;
                }
                if i > 0
                    && (&list[i - 1].origin_planet, list[i - 1].role)
                        >= (&list[i].origin_planet, list[i].role)
                {
                    needs_norm = true;
                    break;
                }
            }
            if needs_norm {
                dirty_norm.push(sid.clone());
                continue;
            }
            // Accumulate clean-state `ship_cohorts` totals directly in the SAME pass!
            if has_assigned_planets && dirty_remove.is_empty() && dirty_norm.is_empty() {
                for c in list {
                    let pl = c.origin_planet.as_str();
                    if let Some((lpl, lidx)) = last_hit {
                        if lpl == pl {
                            planet_tracked[lidx].2 += c.persons;
                            continue;
                        }
                    }
                    if let Ok(idx) = planet_tracked.binary_search_by_key(&pl, |&(k, _, _)| k) {
                        planet_tracked[idx].2 += c.persons;
                        last_hit = Some((planet_tracked[idx].0, idx));
                    }
                }
            }
        }

        if dirty_remove.is_empty() && dirty_norm.is_empty() {
            if !has_assigned_planets {
                true
            } else {
                for camp in world.assets.active_boardings.values() {
                    for wave in &camp.pending_waves {
                        for sl in &wave.slices {
                            if !sl.is_non_human && sl.heads > 0 {
                                let pl = sl.origin_planet.as_str();
                                if let Some((lpl, lidx)) = last_hit {
                                    if lpl == pl {
                                        planet_tracked[lidx].2 += sl.heads;
                                        continue;
                                    }
                                }
                                if let Ok(idx) =
                                    planet_tracked.binary_search_by_key(&pl, |&(k, _, _)| k)
                                {
                                    planet_tracked[idx].2 += sl.heads;
                                    last_hit = Some((planet_tracked[idx].0, idx));
                                }
                            }
                        }
                    }
                    for slices in camp.attacker_by_cell.values() {
                        for sl in slices {
                            if !sl.is_non_human && sl.heads > 0 {
                                let pl = sl.origin_planet.as_str();
                                if let Some((lpl, lidx)) = last_hit {
                                    if lpl == pl {
                                        planet_tracked[lidx].2 += sl.heads;
                                        continue;
                                    }
                                }
                                if let Ok(idx) =
                                    planet_tracked.binary_search_by_key(&pl, |&(k, _, _)| k)
                                {
                                    planet_tracked[idx].2 += sl.heads;
                                    last_hit = Some((planet_tracked[idx].0, idx));
                                }
                            }
                        }
                    }
                }
                // Steady-state fast exit: if every planet has `tracked >= max_assigned`, no polity
                // can have `assigned_ship_persons > tracked` -> return immediately!
                planet_tracked
                    .iter()
                    .all(|&(_, max_assigned, tracked)| tracked >= max_assigned)
            }
        } else {
            false
        }
    };

    if clean_early_done {
        return;
    }

    for sid in dirty_remove {
        world.assets.ship_cohorts.remove(&sid);
    }
    for sid in dirty_norm {
        if let Some(list) = world.assets.ship_cohorts.get_mut(&sid) {
            normalize_cohorts(list);
            if list.is_empty() {
                world.assets.ship_cohorts.remove(&sid);
            }
        }
    }

    // 2. Slow path (only when dirty entries were pruned/normalized OR unattributed persons exist):
    //    tally tracked persons per planet and collect polities with `assigned_ship_persons > tracked`.
    let work_polities: Vec<(PolityId, PlanetId, BTreeMap<PlanetId, i64>)> = {
        let mut planet_tracked: Vec<(&str, i64, i64)> = Vec::new();
        for (pid, pol) in &world.polities {
            if crate::v2::wild_factions::is_non_civilized_polity(pid) {
                continue;
            }
            for (pl_id, pool) in &pol.pop_pools {
                if pool.assigned_ship_persons > 0 {
                    planet_tracked.push((pl_id.as_str(), pool.assigned_ship_persons, 0));
                }
            }
        }
        if planet_tracked.is_empty() {
            return;
        }
        planet_tracked.sort_unstable_by_key(|&(pl, _, _)| pl);
        let mut write = 0usize;
        for read in 0..planet_tracked.len() {
            let cur = planet_tracked[read];
            if write > 0 && planet_tracked[write - 1].0 == cur.0 {
                if cur.1 > planet_tracked[write - 1].1 {
                    planet_tracked[write - 1].1 = cur.1;
                }
            } else {
                planet_tracked[write] = cur;
                write += 1;
            }
        }
        planet_tracked.truncate(write);

        let mut last_hit: Option<(&str, usize)> = None;
        let mut add_tracked = |pl: &str, persons: i64| {
            if let Some((lpl, lidx)) = last_hit {
                if lpl == pl {
                    planet_tracked[lidx].2 += persons;
                    return;
                }
            }
            if let Ok(idx) = planet_tracked.binary_search_by_key(&pl, |&(k, _, _)| k) {
                planet_tracked[idx].2 += persons;
                last_hit = Some((planet_tracked[idx].0, idx));
            }
        };
        for list in world.assets.ship_cohorts.values() {
            for c in list {
                add_tracked(c.origin_planet.as_str(), c.persons);
            }
        }
        for camp in world.assets.active_boardings.values() {
            for wave in &camp.pending_waves {
                for sl in &wave.slices {
                    if !sl.is_non_human && sl.heads > 0 {
                        add_tracked(sl.origin_planet.as_str(), sl.heads);
                    }
                }
            }
            for slices in camp.attacker_by_cell.values() {
                for sl in slices {
                    if !sl.is_non_human && sl.heads > 0 {
                        add_tracked(sl.origin_planet.as_str(), sl.heads);
                    }
                }
            }
        }
        if planet_tracked
            .iter()
            .all(|&(_, max_assigned, tracked)| tracked >= max_assigned)
        {
            return;
        }
        let mut out: Vec<(PolityId, PlanetId, BTreeMap<PlanetId, i64>)> = Vec::new();
        for (pid, pol) in &world.polities {
            if crate::v2::wild_factions::is_non_civilized_polity(pid) {
                continue;
            }
            let mut map: Option<BTreeMap<PlanetId, i64>> = None;
            for (pl_id, pool) in &pol.pop_pools {
                if pool.assigned_ship_persons <= 0 {
                    continue;
                }
                let tracked = planet_tracked
                    .binary_search_by_key(&pl_id.as_str(), |&(k, _, _)| k)
                    .map(|idx| planet_tracked[idx].2)
                    .unwrap_or(0);
                let rem = pool.assigned_ship_persons.saturating_sub(tracked);
                if rem > 0 {
                    map.get_or_insert_with(BTreeMap::new)
                        .insert(pl_id.clone(), rem);
                }
            }
            if let Some(m) = map {
                out.push((pid.clone(), pol.capital_planet_id.clone(), m));
            }
        }
        out
    };
    if work_polities.is_empty() {
        return;
    }

    // 3. For each polity with unattributed persons, attribute onto legacy Polity ships.
    for (pid, cap_planet_id, mut unattributed) in work_polities {

        // Collect ships owned by `OwnerId::Polity(pid)` whose tracked NavalCrew < ship.crew_assigned.
        let candidate_ships: Vec<(ShipId, Option<String>, i64)> = world
            .assets
            .ships
            .values()
            .filter_map(|s| {
                if s.owner != OwnerId::Polity(pid.clone()) || s.crew_assigned == 0 {
                    return None;
                }
                let tracked_nav = world
                    .assets
                    .ship_cohorts
                    .get(&s.id)
                    .map(|cs| naval_crew_persons(cs))
                    .unwrap_or(0);
                let gap = (s.crew_assigned as i64).saturating_sub(tracked_nav);
                if gap <= 0 {
                    return None;
                }
                let sys = match &s.location {
                    LocationId::System(sys_id) | LocationId::Depot(sys_id) => Some(sys_id.clone()),
                    LocationId::InTransit { from, .. } => Some(from.clone()),
                    LocationId::TradeGate => None,
                };
                Some((s.id.clone(), sys, gap))
            })
            .collect();

        for (sid, ship_sys, mut need) in candidate_ships {
            if need <= 0 || unattributed.values().all(|&v| v <= 0) {
                break;
            }
            let mut ordered_planets: Vec<PlanetId> = Vec::new();
            if let Some(ref sys_id) = ship_sys {
                if let Some(sys) = world.galaxy.systems.get(sys_id) {
                    for pl_id in &sys.planet_ids {
                        let is_owned_op = world.galaxy.planets.get(pl_id).is_some_and(|p| {
                            p.owner_polity.as_deref() == Some(pid.as_str())
                                && p.stage == ColonizationStage::Operational
                        });
                        if is_owned_op && unattributed.contains_key(pl_id) {
                            ordered_planets.push(pl_id.clone());
                        }
                    }
                }
            }
            if !ordered_planets.contains(&cap_planet_id) && unattributed.contains_key(&cap_planet_id)
            {
                ordered_planets.push(cap_planet_id.clone());
            }
            for pl_id in unattributed.keys() {
                if !ordered_planets.contains(pl_id) {
                    ordered_planets.push(pl_id.clone());
                }
            }

            let entry = world.assets.ship_cohorts.entry(sid.clone()).or_default();
            for pl_id in ordered_planets {
                if need == 0 {
                    break;
                }
                if let Some(avail) = unattributed.get_mut(&pl_id) {
                    let take = (*avail).min(need);
                    if take > 0 {
                        *avail -= take;
                        need -= take;
                        entry.push(ShipOriginCohort {
                            origin_planet: pl_id,
                            role: ShipCohortRole::NavalCrew,
                            persons: take,
                        });
                    }
                }
            }
            normalize_cohorts(entry);
            let is_empty = entry.is_empty();
            if is_empty {
                world.assets.ship_cohorts.remove(&sid);
            } else {
                sync_ship_crew_assigned(world, &sid);
            }
        }
    }

    // --- [phase2-voyager-nomads] ---
    // 4. Reconcile any remaining unattributed `assigned_ship_persons` onto non-Polity ships
    //    (Chartered Voyager Houses `OwnerId::NobleHouse` and Neutral `NomadGuild`s `OwnerId::NpcEco`).
    let mut tracked_after: BTreeMap<PlanetId, i64> = BTreeMap::new();
    for list in world.assets.ship_cohorts.values() {
        for c in list {
            *tracked_after.entry(c.origin_planet.clone()).or_insert(0) += c.persons;
        }
    }
    for camp in world.assets.active_boardings.values() {
        for wave in &camp.pending_waves {
            for sl in &wave.slices {
                if !sl.is_non_human && sl.heads > 0 {
                    *tracked_after.entry(sl.origin_planet.clone()).or_insert(0) += sl.heads;
                }
            }
        }
        for slices in camp.attacker_by_cell.values() {
            for sl in slices {
                if !sl.is_non_human && sl.heads > 0 {
                    *tracked_after.entry(sl.origin_planet.clone()).or_insert(0) += sl.heads;
                }
            }
        }
    }
    let mut global_unattributed: BTreeMap<PlanetId, i64> = BTreeMap::new();
    for pol in world.polities.values() {
        for (pl_id, pool) in &pol.pop_pools {
            let rem = pool
                .assigned_ship_persons
                .saturating_sub(tracked_after.get(pl_id).copied().unwrap_or(0));
            if rem > 0 {
                *global_unattributed.entry(pl_id.clone()).or_insert(0) += rem;
            }
        }
    }
    if !global_unattributed.is_empty() {
        let non_polity_ships: Vec<(ShipId, Option<String>, i64)> = world
            .assets
            .ships
            .values()
            .filter_map(|s| {
                if matches!(s.owner, OwnerId::Polity(_)) || s.crew_assigned == 0 {
                    return None;
                }
                let tracked_nav = world
                    .assets
                    .ship_cohorts
                    .get(&s.id)
                    .map(|cs| naval_crew_persons(cs))
                    .unwrap_or(0);
                let gap = (s.crew_assigned as i64).saturating_sub(tracked_nav);
                if gap <= 0 {
                    return None;
                }
                let sys = match &s.location {
                    LocationId::System(sys_id) | LocationId::Depot(sys_id) => Some(sys_id.clone()),
                    LocationId::InTransit { from, .. } => Some(from.clone()),
                    LocationId::TradeGate => None,
                };
                Some((s.id.clone(), sys, gap))
            })
            .collect();

        for (sid, ship_sys, mut need) in non_polity_ships {
            if need <= 0 || global_unattributed.values().all(|&v| v <= 0) {
                break;
            }
            let mut ordered_planets: Vec<PlanetId> = Vec::new();
            if let Some(ref sys_id) = ship_sys {
                if let Some(sys) = world.galaxy.systems.get(sys_id) {
                    for pl_id in &sys.planet_ids {
                        if global_unattributed.contains_key(pl_id) {
                            ordered_planets.push(pl_id.clone());
                        }
                    }
                }
            }
            for pl_id in global_unattributed.keys() {
                if !ordered_planets.contains(pl_id) {
                    ordered_planets.push(pl_id.clone());
                }
            }
            let entry = world.assets.ship_cohorts.entry(sid.clone()).or_default();
            for pl_id in ordered_planets {
                if need == 0 {
                    break;
                }
                if let Some(avail) = global_unattributed.get_mut(&pl_id) {
                    let take = (*avail).min(need);
                    if take > 0 {
                        *avail -= take;
                        need -= take;
                        entry.push(ShipOriginCohort {
                            origin_planet: pl_id,
                            role: ShipCohortRole::NavalCrew,
                            persons: take,
                        });
                    }
                }
            }
            normalize_cohorts(entry);
            let is_empty = entry.is_empty();
            if is_empty {
                world.assets.ship_cohorts.remove(&sid);
            } else {
                sync_ship_crew_assigned(world, &sid);
            }
        }
    }
}

/// Disembark all tracked `ShipOriginCohort` entries on `ship_id` back to their exact `origin_planet`
/// `PlanetPopPool`s (`assigned_ship_persons -> naval_reserve_persons` or `civilian_persons`) and set
/// `ship.crew_assigned = 0`. Used before converting a prototype/hull into a private non-pool vessel.
pub fn disembark_all_cohorts_to_origin_pools(
    world: &mut WorldV2,
    ship_id: &str,
) -> Result<(), CoreError> {
    let Some(existing) = world.assets.ship_cohorts.get(ship_id) else {
        if let Some(ship) = world.assets.ships.get_mut(ship_id) {
            if matches!(&ship.owner, OwnerId::Polity(pid) if !crate::v2::wild_factions::is_non_civilized_polity(pid)) {
                ship.crew_assigned = 0;
            }
        }
        return Ok(());
    };

    // Pre-validate every origin pool and required `assigned_ship_persons` balance BEFORE any mutation (`B26`).
    let mut planned_by_planet: BTreeMap<PlanetId, (PolityId, i64)> = BTreeMap::new();
    for c in existing {
        if c.persons <= 0 {
            continue;
        }
        let pol_id = find_polity_for_origin_pool(world, &c.origin_planet).ok_or_else(|| {
            CoreError::InvalidAction(format!(
                "找不到来源星球 `{}` 对应的人口池政权",
                c.origin_planet
            ))
        })?;
        let entry = planned_by_planet
            .entry(c.origin_planet.clone())
            .or_insert_with(|| (pol_id, 0));
        entry.1 += c.persons;
    }
    for (pl_id, (pol_id, need)) in &planned_by_planet {
        let pool = world
            .polities
            .get(pol_id)
            .and_then(|p| p.pop_pools.get(pl_id))
            .ok_or_else(|| {
                CoreError::InvalidAction(format!("找不到来源星球 `{pl_id}` 的人口池"))
            })?;
        if pool.assigned_ship_persons < *need {
            return Err(CoreError::InvalidAction(format!(
                "来源星球 `{pl_id}` 在舰人口账本余额不足：仅有 {} 人，需退回 {} 人",
                pool.assigned_ship_persons, need
            )));
        }
    }

    // Commit removal and origin credits atomically.
    let cohorts = world.assets.ship_cohorts.remove(ship_id).unwrap_or_default();
    for c in cohorts {
        if c.persons <= 0 {
            continue;
        }
        let (pol_id, _) = &planned_by_planet[&c.origin_planet];
        let pool = world
            .polities
            .get_mut(pol_id)
            .and_then(|p| p.pop_pools.get_mut(&c.origin_planet))
            .expect("origin pool pre-validated above");
        pool.assigned_ship_persons -= c.persons;
        match c.role {
            ShipCohortRole::NavalCrew | ShipCohortRole::Marine | ShipCohortRole::Prisoner => {
                pool.naval_reserve_persons += c.persons;
            }
            ShipCohortRole::Civilian | ShipCohortRole::Passenger => {
                pool.civilian_persons += c.persons;
            }
        }
    }
    if let Some(ship) = world.assets.ships.get_mut(ship_id) {
        ship.crew_assigned = 0;
    }
    Ok(())
}

/// Synchronize `ship_cohorts` and `ship.crew_assigned` whenever a ship transfers into sovereign
/// `OwnerId::Polity(_)` ownership:
/// - If the ship already carries conserved `OriginCohort`s, `crew_assigned` is synced to `naval_crew_persons`.
/// - If the ship carried private non-pool retainers (e.g. `NobleHouse` Marcher retainers not drawn from
///   `PlanetPopPool::assigned_ship_persons`), those retainers stand down (`crew_assigned = 0`) so Royal
///   `AssignShipCrew` staffs the hull cleanly from `PlanetPopPool::naval_reserve_persons` with zero drift.
pub fn normalize_ship_cohorts_on_owner_change(
    world: &mut WorldV2,
    ship_id: &str,
    new_owner: &OwnerId,
) {
    if let OwnerId::Polity(pid) = new_owner {
        if crate::v2::wild_factions::is_non_civilized_polity(pid) {
            world.assets.ship_cohorts.remove(ship_id);
            if let Some(ship) = world.assets.ships.get_mut(ship_id) {
                ship.crew_assigned = 0;
            }
            return;
        }
        if world.assets.ship_cohorts.contains_key(ship_id) {
            sync_ship_crew_assigned(world, ship_id);
        } else if let Some(ship) = world.assets.ships.get_mut(ship_id) {
            ship.crew_assigned = 0;
        }
    }
}

/// Embark `persons` of `role` from `polity_id`'s `origin_planet` `PlanetPopPool` onto `ship_id`.
///
/// - `NavalCrew` / `Marine` draw from `naval_reserve_persons -> assigned_ship_persons`.
/// - `Civilian` / `Passenger` draw from `civilian_persons -> assigned_ship_persons`.
/// - `PlanetPopPool::total_persons()` remains 100% invariant.
pub fn embark_persons_to_ship(
    world: &mut WorldV2,
    polity_id: &str,
    origin_planet: &str,
    ship_id: &str,
    role: ShipCohortRole,
    persons: i64,
) -> Result<(), CoreError> {
    if persons <= 0 {
        return Err(CoreError::InvalidAction("登舰人数必须大于 0".into()));
    }
    if role == ShipCohortRole::Prisoner {
        return Err(CoreError::InvalidAction(
            "战俘队列仅可由跳帮俘获转化，不可从星球直接征召登舰".into(),
        ));
    }
    if !world.assets.ships.contains_key(ship_id) {
        return Err(CoreError::InvalidAction(format!("找不到舰船: {ship_id}")));
    }

    let pol = world
        .polities
        .get_mut(polity_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到政权: {polity_id}")))?;
    let pool = pol
        .pop_pools
        .get_mut(origin_planet)
        .ok_or_else(|| CoreError::InvalidAction(format!("星球 {origin_planet} 无人口池")))?;

    match role {
        ShipCohortRole::NavalCrew | ShipCohortRole::Marine => {
            if pool.naval_reserve_persons < persons {
                return Err(CoreError::InvalidAction(format!(
                    "星球 {origin_planet} 海军预备役不足：仅有 {} 人，需 {persons} 人",
                    pool.naval_reserve_persons
                )));
            }
            pool.naval_reserve_persons -= persons;
            pool.assigned_ship_persons += persons;
        }
        ShipCohortRole::Civilian | ShipCohortRole::Passenger => {
            if pool.civilian_persons < persons {
                return Err(CoreError::InvalidAction(format!(
                    "星球 {origin_planet} 平民人口不足：仅有 {} 人，需 {persons} 人",
                    pool.civilian_persons
                )));
            }
            pool.civilian_persons -= persons;
            pool.assigned_ship_persons += persons;
        }
        ShipCohortRole::Prisoner => unreachable!(),
    }

    let list = world
        .assets
        .ship_cohorts
        .entry(ship_id.to_string())
        .or_default();
    list.push(ShipOriginCohort {
        origin_planet: origin_planet.to_string(),
        role,
        persons,
    });
    normalize_cohorts(list);
    sync_ship_crew_assigned(world, ship_id);
    Ok(())
}

/// Disembark `persons` of `role` from `ship_id` back to their exact `origin_planet` `PlanetPopPool`s.
///
/// - When `origin_planet_filter` is `Some(pid)`, only disembarks from that origin planet's cohort.
/// - When `preferred_planets` is provided, drains matching cohorts in that planet priority order first,
///   then remaining matching cohorts in deterministic `BTreeMap`/sorted order.
/// - Returns a map of `origin_planet -> disembarked_persons`.
pub fn disembark_persons_from_ship_ordered(
    world: &mut WorldV2,
    ship_id: &str,
    origin_planet_filter: Option<&str>,
    preferred_planets: &[PlanetId],
    role: ShipCohortRole,
    persons: i64,
    to_civilian: bool,
) -> Result<BTreeMap<PlanetId, i64>, CoreError> {
    if persons <= 0 {
        return Err(CoreError::InvalidAction("离舰人数必须大于 0".into()));
    }
    if !world.assets.ships.contains_key(ship_id) {
        return Err(CoreError::InvalidAction(format!("找不到舰船: {ship_id}")));
    }

    let available: i64 = world
        .assets
        .ship_cohorts
        .get(ship_id)
        .map(|cs| {
            cs.iter()
                .filter(|c| {
                    c.role == role
                        && origin_planet_filter.is_none_or(|flt| c.origin_planet == flt)
                })
                .map(|c| c.persons)
                .sum()
        })
        .unwrap_or(0);

    if available < persons {
        return Err(CoreError::InvalidAction(format!(
            "舰船 {ship_id} 上可离舰的 {} 人数不足：仅有 {available} 人，申请 {persons} 人",
            role.label_zh()
        )));
    }

    // Build deterministic planet drain order.
    let mut planet_order: Vec<PlanetId> = Vec::new();
    if let Some(flt) = origin_planet_filter {
        planet_order.push(flt.to_string());
    } else {
        for p in preferred_planets {
            if !planet_order.contains(p) {
                planet_order.push(p.clone());
            }
        }
        if let Some(cs) = world.assets.ship_cohorts.get(ship_id) {
            for c in cs {
                if c.role == role && !planet_order.contains(&c.origin_planet) {
                    planet_order.push(c.origin_planet.clone());
                }
            }
        }
    }

    // Pre-validate that every affected origin_planet pool exists and holds enough `assigned_ship_persons`.
    let mut planned_by_planet: BTreeMap<PlanetId, i64> = BTreeMap::new();
    {
        let cs = world.assets.ship_cohorts.get(ship_id).unwrap();
        let mut rem = persons;
        for pl_id in &planet_order {
            if rem == 0 {
                break;
            }
            if let Some(c) = cs
                .iter()
                .find(|c| c.role == role && &c.origin_planet == pl_id)
            {
                let take = c.persons.min(rem);
                if take > 0 {
                    *planned_by_planet.entry(pl_id.clone()).or_insert(0) += take;
                    rem -= take;
                }
            }
        }
    }

    for (pl_id, &take) in &planned_by_planet {
        let Some(pol_id) = find_polity_for_origin_pool(world, pl_id) else {
            return Err(CoreError::InvalidAction(format!(
                "找不到来源星球 {pl_id} 所属的人口池"
            )));
        };
        let assigned = world.polities[&pol_id].pop_pools[pl_id].assigned_ship_persons;
        if assigned < take {
            return Err(CoreError::InvalidAction(format!(
                "来源星球 {pl_id} 在舰人口账本余额不足：仅有 {assigned} 人，需扣减 {take} 人"
            )));
        }
    }

    // Commit mutations atomically.
    if let Some(list) = world.assets.ship_cohorts.get_mut(ship_id) {
        for c in list.iter_mut() {
            if c.role == role {
                if let Some(&take) = planned_by_planet.get(&c.origin_planet) {
                    c.persons -= take;
                }
            }
        }
        normalize_cohorts(list);
        if list.is_empty() {
            world.assets.ship_cohorts.remove(ship_id);
        }
    }

    let return_to_civ =
        to_civilian || matches!(role, ShipCohortRole::Civilian | ShipCohortRole::Passenger);
    for (pl_id, &take) in &planned_by_planet {
        let pol_id = find_polity_for_origin_pool(world, pl_id).unwrap();
        let pool = world
            .polities
            .get_mut(&pol_id)
            .unwrap()
            .pop_pools
            .get_mut(pl_id)
            .unwrap();
        pool.assigned_ship_persons -= take;
        if return_to_civ {
            pool.civilian_persons += take;
        } else {
            pool.naval_reserve_persons += take;
        }
    }

    sync_ship_crew_assigned(world, ship_id);
    Ok(planned_by_planet)
}

/// Disembark `persons` of `role` from `ship_id` back to their exact `origin_planet` `PlanetPopPool`s.
pub fn disembark_persons_from_ship(
    world: &mut WorldV2,
    ship_id: &str,
    origin_planet_filter: Option<&str>,
    role: ShipCohortRole,
    persons: i64,
    to_civilian: bool,
) -> Result<BTreeMap<PlanetId, i64>, CoreError> {
    disembark_persons_from_ship_ordered(
        world,
        ship_id,
        origin_planet_filter,
        &[],
        role,
        persons,
        to_civilian,
    )
}

/// Repatriate/disembark 100% of `Prisoner` cohorts aboard `ship_id` back to their exact `origin_planet` pools.
pub fn repatriate_prisoners_from_ship(
    world: &mut WorldV2,
    ship_id: &str,
    to_civilian: bool,
) -> Result<BTreeMap<PlanetId, i64>, CoreError> {
    let prisoner_total: i64 = world
        .assets
        .ship_cohorts
        .get(ship_id)
        .map(|cs| {
            cs.iter()
                .filter(|c| c.role == ShipCohortRole::Prisoner)
                .map(|c| c.persons)
                .sum()
        })
        .unwrap_or(0);
    if prisoner_total <= 0 {
        return Ok(BTreeMap::new());
    }
    disembark_persons_from_ship(
        world,
        ship_id,
        None,
        ShipCohortRole::Prisoner,
        prisoner_total,
        to_civilian,
    )
}

/// Apply permanent casualties across cohorts aboard `ship_id` using deterministic `i128` Hamilton
/// largest-remainder proportional allocation, deducting casualties back to each cohort's exact
/// `origin_planet` (`PlanetPopPool::assigned_ship_persons`, telescoping `galaxy.planets[origin].population`,
/// and `policy::record_casualties`).
pub fn apply_cohort_casualties_by_origin(
    world: &mut WorldV2,
    ship_id: &str,
    casualties: i64,
) -> Result<BTreeMap<PlanetId, i64>, CoreError> {
    if casualties <= 0 {
        return Ok(BTreeMap::new());
    }
    if world
        .assets
        .ships
        .get(ship_id)
        .is_some_and(|s| crate::v2::wild_factions::is_non_civilized_owner(&s.owner))
    {
        world.assets.ship_cohorts.remove(ship_id);
        return Ok(BTreeMap::new());
    }
    let Some(cohorts) = world.assets.ship_cohorts.get_mut(ship_id) else {
        return Ok(BTreeMap::new());
    };
    normalize_cohorts(cohorts);
    let total_onboard: i64 = cohorts.iter().map(|c| c.persons).sum();
    if total_onboard <= 0 {
        world.assets.ship_cohorts.remove(ship_id);
        return Ok(BTreeMap::new());
    }

    let actual_loss = casualties.min(total_onboard);
    let n = total_onboard as i128;
    let loss_i128 = actual_loss as i128;

    let mut losses: Vec<i64> = vec![0; cohorts.len()];
    let mut remainders: Vec<(usize, i128, i64)> = Vec::with_capacity(cohorts.len());
    let mut assigned_loss_sum: i64 = 0;

    if actual_loss == total_onboard {
        for (idx, c) in cohorts.iter().enumerate() {
            losses[idx] = c.persons;
        }
    } else {
        for (idx, c) in cohorts.iter().enumerate() {
            let prod = (c.persons as i128) * loss_i128;
            let q = (prod / n) as i64;
            let r = prod % n;
            losses[idx] = q;
            assigned_loss_sum += q;
            remainders.push((idx, r, c.persons - q));
        }
        let mut rem_to_distribute = actual_loss - assigned_loss_sum;
        // Deterministic tie-break: largest fractional remainder DESC, largest remaining headcount DESC, index ASC.
        remainders.sort_by(|a, b| {
            b.1.cmp(&a.1)
                .then_with(|| b.2.cmp(&a.2))
                .then_with(|| a.0.cmp(&b.0))
        });
        for (idx, _, spare) in remainders {
            if rem_to_distribute <= 0 {
                break;
            }
            if spare > 0 {
                losses[idx] += 1;
                rem_to_distribute -= 1;
            }
        }
    }

    let mut lost_by_planet: BTreeMap<PlanetId, i64> = BTreeMap::new();
    for (c, &loss) in cohorts.iter().zip(losses.iter()) {
        if loss > 0 {
            *lost_by_planet.entry(c.origin_planet.clone()).or_insert(0) += loss;
        }
    }

    // Pre-validate every affected origin pool BEFORE mutating shipboard cohorts or planetary pools (`B26`).
    let mut validated_origins: BTreeMap<PlanetId, PolityId> = BTreeMap::new();
    for (origin_planet, &lost) in &lost_by_planet {
        if lost <= 0 {
            continue;
        }
        let pol_id = find_polity_for_origin_pool(world, origin_planet).ok_or_else(|| {
            CoreError::InvalidAction(format!(
                "阵亡结算失败：找不到来源星球 `{origin_planet}` 对应的人口池政权"
            ))
        })?;
        let pool = world
            .polities
            .get(&pol_id)
            .and_then(|p| p.pop_pools.get(origin_planet))
            .ok_or_else(|| {
                CoreError::InvalidAction(format!(
                    "阵亡结算失败：找不到来源星球 `{origin_planet}` 的人口池"
                ))
            })?;
        if pool.assigned_ship_persons < lost {
            return Err(CoreError::InvalidAction(format!(
                "阵亡结算失败：来源星球 `{origin_planet}` 在舰人口账本余额不足（仅有 {} 人，需核销 {} 人）",
                pool.assigned_ship_persons, lost
            )));
        }
        validated_origins.insert(origin_planet.clone(), pol_id);
    }

    if let Some(cohorts_mut) = world.assets.ship_cohorts.get_mut(ship_id) {
        for (c, &loss) in cohorts_mut.iter_mut().zip(losses.iter()) {
            if loss > 0 {
                c.persons -= loss;
            }
        }
        normalize_cohorts(cohorts_mut);
        if cohorts_mut.is_empty() {
            world.assets.ship_cohorts.remove(ship_id);
        }
    }

    // Deduct each planet's casualties from its exact PlanetPopPool::assigned_ship_persons,
    // update `galaxy.planets[origin].population` via telescoping PERSONS_PER_POP brackets,
    // and feed `policy::record_casualties`.
    let mut recorded_policy: Vec<(PolityId, PlanetId, i64)> = Vec::new();
    for (origin_planet, &lost) in &lost_by_planet {
        if lost <= 0 {
            continue;
        }
        if let Some(pol_id) = validated_origins.get(origin_planet).cloned() {
            let mut delta_pop: i64 = 0;
            if let Some(pol) = world.polities.get_mut(&pol_id) {
                if let Some(pool) = pol.pop_pools.get_mut(origin_planet) {
                    let prev_total = pool.total_persons();
                    pool.assigned_ship_persons -= lost;
                    let next_total = pool.total_persons();
                    delta_pop = prev_total.div_euclid(PERSONS_PER_POP)
                        - next_total.div_euclid(PERSONS_PER_POP);
                }
            }
            if delta_pop > 0 {
                if let Some(pl) = world.galaxy.planets.get_mut(origin_planet) {
                    pl.population = (pl.population - delta_pop).max(0);
                }
            }
            recorded_policy.push((pol_id, origin_planet.clone(), lost));
        }
    }

    for (pol_id, origin_planet, take) in recorded_policy {
        super::policy::record_casualties(world, &pol_id, &origin_planet, take);
    }

    if world.assets.ships.contains_key(ship_id) {
        sync_ship_crew_assigned(world, ship_id);
    }
    Ok(lost_by_planet)
}

/// Kill and settle 100% of remaining onboard cohorts when a ship is destroyed (`next_hp == 0`).
pub fn apply_all_cohorts_destroyed(
    world: &mut WorldV2,
    ship_id: &str,
) -> Result<BTreeMap<PlanetId, i64>, CoreError> {
    let total = total_shipboard_persons(world, ship_id);
    if total <= 0 {
        world.assets.ship_cohorts.remove(ship_id);
        return Ok(BTreeMap::new());
    }
    let res = apply_cohort_casualties_by_origin(world, ship_id, total)?;
    world.assets.ship_cohorts.remove(ship_id);
    Ok(res)
}

/// On boarding capture: transfer `ship_id` to `new_owner` and convert all original `NavalCrew`
/// and `Marine` cohorts aboard into `Prisoner`, keeping their original `origin_planet` so every
/// planetary `PlanetPopPool` remains 100% balanced while `ship.crew_assigned` drops to `0`.
pub fn convert_captured_cohorts_to_prisoners(
    world: &mut WorldV2,
    ship_id: &str,
    new_owner: OwnerId,
) -> Result<i64, CoreError> {
    // NEVER invoke global `reconcile_or_migrate_ship_cohorts(world)` here because boarding capture
    // holds detached attacking slices in a local `ShipBoardingCampaign` outside `active_boardings`!
    // Target ship cohorts are already reconciled at boarding launch.

    let old_owner = world
        .assets
        .ships
        .get(ship_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到被俘舰船: {ship_id}")))?
        .owner
        .clone();

    // Detach captured ship from any fleet belonging to the previous polity.
    if let OwnerId::Polity(old_pid) = old_owner {
        if Some(old_pid.as_str()) != match &new_owner {
            OwnerId::Polity(np) => Some(np.as_str()),
            _ => None,
        } {
            if let Some(pol) = world.polities.get_mut(&old_pid) {
                for flt in pol.fleets.values_mut() {
                    flt.ship_ids.retain(|x| x != ship_id);
                }
            }
        }
    }

    let mut converted_persons: i64 = 0;
    if let Some(list) = world.assets.ship_cohorts.get_mut(ship_id) {
        for c in list.iter_mut() {
            if matches!(c.role, ShipCohortRole::NavalCrew | ShipCohortRole::Marine) {
                c.role = ShipCohortRole::Prisoner;
                converted_persons += c.persons;
            }
        }
        normalize_cohorts(list);
    }

    if let Some(ship) = world.assets.ships.get_mut(ship_id) {
        ship.owner = new_owner;
        ship.fleet_id = None;
        ship.crew_assigned = 0;
    }

    Ok(converted_persons)
}

/// Authoritative galaxy-wide conservation check across all `PlanetPopPool`s and `ship_cohorts`.
pub fn verify_all_ship_cohorts_conserved(world: &WorldV2) -> Result<(), CoreError> {
    let mut tracked_by_planet: BTreeMap<PlanetId, i64> = BTreeMap::new();

    for (sid, cohorts) in &world.assets.ship_cohorts {
        let Some(ship) = world.assets.ships.get(sid) else {
            return Err(CoreError::InvalidAction(format!(
                "在舰人口守恒失败：ship_cohorts 存在已销毁舰船 `{sid}` 的孤儿记录"
            )));
        };
        if crate::v2::wild_factions::is_non_civilized_owner(&ship.owner) {
            continue;
        }
        let mut nav_sum: i64 = 0;
        for c in cohorts {
            if c.persons <= 0 {
                return Err(CoreError::InvalidAction(format!(
                    "在舰人口守恒失败：舰船 `{sid}` 存在非正人数队列 ({})",
                    c.persons
                )));
            }
            if find_polity_for_origin_pool(world, &c.origin_planet).is_none() {
                return Err(CoreError::InvalidAction(format!(
                    "在舰人口守恒失败：舰船 `{sid}` 队列来源星球 `{}` 无对应人口池",
                    c.origin_planet
                )));
            }
            if c.role == ShipCohortRole::NavalCrew {
                nav_sum += c.persons;
            }
            *tracked_by_planet.entry(c.origin_planet.clone()).or_insert(0) += c.persons;
        }
        let is_sovereign_polity_ship = matches!(&ship.owner, OwnerId::Polity(_));
        if is_sovereign_polity_ship {
            if nav_sum != ship.crew_assigned as i64 {
                return Err(CoreError::InvalidAction(format!(
                    "在舰人口守恒失败：主权舰船 `{sid}` (owner={:?}, hull={:?}, name={}) 的 NavalCrew 队列合计 ({nav_sum}) != crew_assigned ({}) [cohorts={:?}]",
                    ship.owner, ship.specs.hull_class, ship.name, ship.crew_assigned, cohorts
                )));
            }
        } else if nav_sum > 0 && nav_sum != ship.crew_assigned as i64 {
            return Err(CoreError::InvalidAction(format!(
                "在舰人口守恒失败：私营/远洋舰船 `{sid}` (owner={:?}, hull={:?}, name={}) 的 NavalCrew 队列合计 ({nav_sum}) != crew_assigned ({}) [cohorts={:?}]",
                ship.owner, ship.specs.hull_class, ship.name, ship.crew_assigned, cohorts
            )));
        }
    }

    // Verify civilized sovereign Polity ships with no `ship_cohorts` entry cannot hold positive `crew_assigned` (`B25`).
    for (sid, ship) in &world.assets.ships {
        if let OwnerId::Polity(ref pid) = ship.owner {
            if !crate::v2::wild_factions::is_non_civilized_polity(pid)
                && ship.crew_assigned > 0
                && !world.assets.ship_cohorts.contains_key(sid)
            {
                return Err(CoreError::InvalidAction(format!(
                    "在舰人口守恒失败：主权舰船 `{sid}` (owner={pid}) crew_assigned={} 但缺少 ship_cohorts 队列记录",
                    ship.crew_assigned
                )));
            }
        }
    }

    // Also include human troops actively detached in boarding waves & boarding interiors (Codex B1 zero-mirror accounting!).
    for camp in world.assets.active_boardings.values() {
        for wave in &camp.pending_waves {
            for sl in &wave.slices {
                if !sl.is_non_human && sl.heads > 0 {
                    *tracked_by_planet.entry(sl.origin_planet.clone()).or_insert(0) += sl.heads;
                }
            }
        }
        for slices in camp.attacker_by_cell.values() {
            for sl in slices {
                if !sl.is_non_human && sl.heads > 0 {
                    *tracked_by_planet.entry(sl.origin_planet.clone()).or_insert(0) += sl.heads;
                }
            }
        }
    }

    let mut seen_pools: BTreeMap<PlanetId, i64> = BTreeMap::new();
    for (pid, pol) in &world.polities {
        if crate::v2::wild_factions::is_non_civilized_polity(pid) {
            continue;
        }
        for (pl_id, pool) in &pol.pop_pools {
            if pool.civilian_persons < 0
                || pool.training_persons < 0
                || pool.naval_reserve_persons < 0
                || pool.demob_persons < 0
                || pool.assigned_ship_persons < 0
            {
                return Err(CoreError::InvalidAction(format!(
                    "在舰人口守恒失败：政权 `{pid}` 星球 `{pl_id}` 人口池出现负值: {pool:?}"
                )));
            }
            *seen_pools.entry(pl_id.clone()).or_insert(0) += pool.assigned_ship_persons;
        }
    }

    for (pl_id, pool_assigned) in &seen_pools {
        let ship_sum = tracked_by_planet.get(pl_id).copied().unwrap_or(0);
        if ship_sum != *pool_assigned {
            return Err(CoreError::InvalidAction(format!(
                "在舰人口守恒失败：星球 `{pl_id}` 在舰队列总和 ({ship_sum}) != PlanetPopPool::assigned_ship_persons ({pool_assigned})"
            )));
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::v2::engine::new_world_v2;
    use crate::v2::military::compute_frozen_blueprint_specs;
    use crate::v2::types::{
        GalaxySpec, HullClass, PlanetNode, PlanetPopPool, ShipInstance, V2RulesConfig,
    };

    fn make_cohort_world() -> WorldV2 {
        let spec = GalaxySpec {
            map_seed: "ship_cohorts_conservation_seed".into(),
            system_count: 24,
            empire_count: 2,
            use_static_test_map: false,
        };
        new_world_v2(
            "room_cohorts".into(),
            &spec,
            "星穹皇室".into(),
            "轨道造船".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap()
    }

    #[test]
    fn legacy_ship_migration_preserves_exact_pool_balance() {
        let mut w = make_cohort_world();
        verify_all_ship_cohorts_conserved(&w).unwrap();

        // Simulate loading a legacy save where starter Polity warships had `crew_assigned > 0`
        // and `assigned_ship_persons > 0` across starter fleets, but empty `assets.ship_cohorts`
        // (preserving Phase-2 Nomad Guild multi-role civilian/marine cohorts).
        let before_pools: BTreeMap<String, (i64, i64)> = w.polities[&w.player_polity_id]
            .pop_pools
            .iter()
            .map(|(pid, p)| (pid.clone(), (p.assigned_ship_persons, p.total_persons())))
            .collect();
        let polity_ship_ids: Vec<String> = w
            .assets
            .ships
            .values()
            .filter(|s| matches!(s.owner, OwnerId::Polity(_)))
            .map(|s| s.id.clone())
            .collect();
        for sid in polity_ship_ids {
            w.assets.ship_cohorts.remove(&sid);
        }
        assert!(verify_all_ship_cohorts_conserved(&w).is_err());

        reconcile_or_migrate_ship_cohorts(&mut w);
        verify_all_ship_cohorts_conserved(&w).unwrap();

        for (pid, (exp_assigned, exp_total)) in before_pools {
            let pool = &w.polities[&w.player_polity_id].pop_pools[&pid];
            assert_eq!(pool.assigned_ship_persons, exp_assigned);
            assert_eq!(pool.total_persons(), exp_total);
        }
    }

    #[test]
    fn multi_planet_embark_multi_battle_casualties_boarding_prisoner_capture_and_repatriation_zero_drift() {
        let mut w = make_cohort_world();
        let emp0 = "empire_0".to_string();
        let emp1 = "empire_1".to_string();
        let cap_sys0 = w.polities[&emp0].capital_system_id.clone();
        let pl_a = w.polities[&emp0].capital_planet_id.clone();
        let pl_e = w.polities[&emp1].capital_planet_id.clone();

        // Add two additional operational home planets (`pl_b`, `pl_c`) for empire_0 with distinct reserves & civilians.
        for (pid, pname, pop_units, reserve_persons) in [
            ("pl_cohort_b", "铁卫二号星", 1_800i64, 1_500i64),
            ("pl_cohort_c", "天仓三号星", 2_200i64, 800i64),
        ] {
            w.galaxy
                .systems
                .get_mut(&cap_sys0)
                .unwrap()
                .planet_ids
                .push(pid.into());
            w.galaxy.planets.insert(
                pid.into(),
                PlanetNode {
                    id: pid.into(),
                    system_id: cap_sys0.clone(),
                    name: pname.into(),
                    planet_class: "continental".into(),
                    habitable: true,
                    stage: ColonizationStage::Operational,
                    owner_polity: Some(emp0.clone()),
                    population: pop_units,
                    infra_score_bp: 10_000,
                    stability_bp: 8_200,
                    happiness_bp: 7_800,
                    crime_bp: 200,
                    deposits: Vec::new(),
                    endowment: Default::default(),
                    surface: None,
                    dev: Default::default(),
                    tax: Default::default(),
                },
            );
            let total_p = pop_units * PERSONS_PER_POP;
            w.polities.get_mut(&emp0).unwrap().pop_pools.insert(
                pid.into(),
                PlanetPopPool {
                    civilian_persons: total_p - reserve_persons,
                    naval_reserve_persons: reserve_persons,
                    ..Default::default()
                },
            );
        }
        // Ensure pl_a and pl_e also have ample reserve for boarding test.
        {
            let pool_a = w
                .polities
                .get_mut(&emp0)
                .unwrap()
                .pop_pools
                .get_mut(&pl_a)
                .unwrap();
            pool_a.civilian_persons -= 1_000;
            pool_a.naval_reserve_persons += 1_000;
            let pool_e = w
                .polities
                .get_mut(&emp1)
                .unwrap()
                .pop_pools
                .get_mut(&pl_e)
                .unwrap();
            pool_e.civilian_persons -= 1_000;
            pool_e.naval_reserve_persons += 1_000;
        }
        verify_all_ship_cohorts_conserved(&w).unwrap();

        let pl_b = "pl_cohort_b".to_string();
        let pl_c = "pl_cohort_c".to_string();
        let tracked_planets = [
            (emp0.clone(), pl_a.clone()),
            (emp0.clone(), pl_b.clone()),
            (emp0.clone(), pl_c.clone()),
            (emp1.clone(), pl_e.clone()),
        ];

        let init_pool_totals: BTreeMap<String, i64> = tracked_planets
            .iter()
            .map(|(pol_id, pid)| {
                (
                    pid.clone(),
                    w.polities[pol_id].pop_pools[pid].total_persons(),
                )
            })
            .collect();
        let init_planet_pops: BTreeMap<String, i64> = tracked_planets
            .iter()
            .map(|(_, pid)| (pid.clone(), w.galaxy.planets[pid].population))
            .collect();

        // Register a Capital Battleship for empire_0 (starting uncrewed).
        let specs = compute_frozen_blueprint_specs(HullClass::Battleship, 2, 2, 2, 0, "proc_mil_spec");
        let ship_id = w.ids.alloc("shp");
        w.assets
            .register_ship(ShipInstance {
                id: ship_id.clone(),
                name: "天枢移动舰城号".into(),
                owner: OwnerId::Polity(emp0.clone()),
                blueprint_id: "bp_cap_ark".into(),
                hp_milli: specs.max_hp_milli,
                remaining_dv_milli: specs.delta_v_milli,
                specs,
                crew_assigned: 0,
                training_bp: 10_500,
                fuel_ratio_bp: 10_000,
                supply_ratio_bp: 10_000,
                location: LocationId::System(cap_sys0.clone()),
                fleet_id: None,
                damage_remainder: 0,
                age_months: 0,
                origin: None,
            })
            .unwrap();

        // 1. Multi-planet embark across 4 roles (500 natural persons total; 300 NavalCrew).
        embark_persons_to_ship(&mut w, &emp0, &pl_a, &ship_id, ShipCohortRole::NavalCrew, 180).unwrap();
        embark_persons_to_ship(&mut w, &emp0, &pl_b, &ship_id, ShipCohortRole::NavalCrew, 120).unwrap();
        embark_persons_to_ship(&mut w, &emp0, &pl_b, &ship_id, ShipCohortRole::Marine, 75).unwrap();
        embark_persons_to_ship(&mut w, &emp0, &pl_c, &ship_id, ShipCohortRole::Civilian, 95).unwrap();
        embark_persons_to_ship(&mut w, &emp0, &pl_c, &ship_id, ShipCohortRole::Passenger, 30).unwrap();

        assert_eq!(w.assets.ships[&ship_id].crew_assigned, 300);
        assert_eq!(total_shipboard_persons(&w, &ship_id), 500);
        verify_all_ship_cohorts_conserved(&w).unwrap();
        // Embarking NEVER alters any planet's total_persons!
        for (pol_id, pid) in &tracked_planets {
            assert_eq!(
                w.polities[pol_id].pop_pools[pid].total_persons(),
                init_pool_totals[pid]
            );
        }

        // 2. Multi-battle fractional casualties (Battle 1 = 37, Battle 2 = 63 -> 100 total).
        let mut cum_lost_by_planet: BTreeMap<String, i64> = BTreeMap::new();
        for loss in [37i64, 63i64] {
            let lost_map = apply_cohort_casualties_by_origin(&mut w, &ship_id, loss).unwrap();
            let round_sum: i64 = lost_map.values().copied().sum();
            assert_eq!(round_sum, loss, "Hamilton allocation must conserve exact casualty count");
            for (pid, cnt) in lost_map {
                *cum_lost_by_planet.entry(pid).or_insert(0) += cnt;
            }
            verify_all_ship_cohorts_conserved(&w).unwrap();
        }
        assert_eq!(total_shipboard_persons(&w, &ship_id), 400);

        // 3. Boarding capture by empire_1: original NavalCrew & Marine become Prisoner keeping exact origin_planet!
        let converted = convert_captured_cohorts_to_prisoners(
            &mut w,
            &ship_id,
            OwnerId::Polity(emp1.clone()),
        )
        .unwrap();
        assert!(converted > 0);
        assert_eq!(
            w.assets.ships[&ship_id].owner,
            OwnerId::Polity(emp1.clone())
        );
        assert_eq!(
            w.assets.ships[&ship_id].crew_assigned, 0,
            "captured prisoners must NOT operate weapons for the enemy"
        );
        assert_eq!(
            total_shipboard_persons(&w, &ship_id),
            400,
            "boarding conversion must not lose or invent a single person"
        );
        verify_all_ship_cohorts_conserved(&w).unwrap();

        // 4. Captor empire_1 embarks 140 of its own NavalCrew from pl_e, then ship suffers 29 casualties in Battle 3!
        embark_persons_to_ship(&mut w, &emp1, &pl_e, &ship_id, ShipCohortRole::NavalCrew, 140).unwrap();
        assert_eq!(w.assets.ships[&ship_id].crew_assigned, 140);
        assert_eq!(total_shipboard_persons(&w, &ship_id), 540);
        verify_all_ship_cohorts_conserved(&w).unwrap();

        let b3_lost = apply_cohort_casualties_by_origin(&mut w, &ship_id, 29).unwrap();
        assert_eq!(b3_lost.values().copied().sum::<i64>(), 29);
        for (pid, cnt) in b3_lost {
            *cum_lost_by_planet.entry(pid).or_insert(0) += cnt;
        }
        assert_eq!(total_shipboard_persons(&w, &ship_id), 511);
        verify_all_ship_cohorts_conserved(&w).unwrap();

        // 5. Repatriate prisoners and disembark all remaining cohorts back to their origin planets.
        let rep = repatriate_prisoners_from_ship(&mut w, &ship_id, false).unwrap();
        assert!(rep.contains_key(&pl_a) && rep.contains_key(&pl_b));
        verify_all_ship_cohorts_conserved(&w).unwrap();

        for role in [
            ShipCohortRole::NavalCrew,
            ShipCohortRole::Civilian,
            ShipCohortRole::Passenger,
        ] {
            let rem_role: i64 = w
                .assets
                .ship_cohorts
                .get(&ship_id)
                .map(|cs| cs.iter().filter(|c| c.role == role).map(|c| c.persons).sum())
                .unwrap_or(0);
            if rem_role > 0 {
                disembark_persons_from_ship(&mut w, &ship_id, None, role, rem_role, false).unwrap();
            }
        }

        assert_eq!(total_shipboard_persons(&w, &ship_id), 0);
        assert_eq!(w.assets.ships[&ship_id].crew_assigned, 0);
        assert!(!w.assets.ship_cohorts.contains_key(&ship_id));
        verify_all_ship_cohorts_conserved(&w).unwrap();

        // Zero 1-person drift check across every single PlanetPopPool AND galaxy.planets[origin].population!
        for (pol_id, pid) in &tracked_planets {
            let lost = cum_lost_by_planet.get(pid).copied().unwrap_or(0);
            let pool = &w.polities[pol_id].pop_pools[pid];
            assert_eq!(
                pool.total_persons() + lost,
                init_pool_totals[pid],
                "1-person drift detected on planet {pid}!"
            );
            let expected_pop_units = init_planet_pops[pid]
                - (init_pool_totals[pid].div_euclid(PERSONS_PER_POP)
                    - pool.total_persons().div_euclid(PERSONS_PER_POP));
            assert_eq!(
                w.galaxy.planets[pid].population, expected_pop_units,
                "telescoping planet.population mismatch on {pid}"
            );
        }
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn confiscated_damaged_noble_ship_restaffed_by_polity_preserves_exact_cohort_conservation() {
        let mut w = make_cohort_world();
        let emp0 = w.player_polity_id.clone();
        let cap_sys = w.polities[&emp0].capital_system_id.clone();

        // Reproduce the exact Year-22 200y-stress-test bug (`shp_729`):
        // A NobleHouse Destroyer (`crew_nominal = 90`, `crew_assigned = 55` after combat damage,
        // private retainers with NO `ship_cohorts`) is confiscated/transferred to `OwnerId::Polity(emp0)`
        // and then topped up to `90` via `military::assign_ship_crew`.
        let specs =
            compute_frozen_blueprint_specs(HullClass::Destroyer, 1, 1, 1, 0, "proc_standard");
        assert_eq!(specs.crew_nominal, 8_000);
        w.assets
            .register_ship(ShipInstance {
                id: "shp_729".into(),
                name: "边疆私军驱逐舰".into(),
                owner: OwnerId::NobleHouse("house_test_1".into()),
                blueprint_id: "noble_marcher_destroyer".into(),
                hp_milli: specs.max_hp_milli,
                remaining_dv_milli: specs.delta_v_milli,
                specs,
                crew_assigned: 5_000,
                training_bp: 10_000,
                fuel_ratio_bp: 10_000,
                supply_ratio_bp: 10_000,
                location: LocationId::System(cap_sys),
                fleet_id: None,
                damage_remainder: 0,
                age_months: 0,
                origin: None,
            })
            .unwrap();

        let pol_owner = OwnerId::Polity(emp0.clone());
        w.assets
            .transfer_ship_owner("shp_729", pol_owner.clone())
            .unwrap();
        normalize_ship_cohorts_on_owner_change(&mut w, "shp_729", &pol_owner);
        assert_eq!(w.assets.ships["shp_729"].crew_assigned, 0);

        crate::v2::military::assign_ship_crew(&mut w, &emp0, "shp_729", 8_000).unwrap();
        assert_eq!(w.assets.ships["shp_729"].crew_assigned, 8_000);
        assert_eq!(
            naval_crew_persons(&w.assets.ship_cohorts["shp_729"]),
            8_000,
            "NavalCrew cohort total must match crew_assigned 1-for-1 (8000 == 8000)"
        );
        verify_all_ship_cohorts_conserved(&w).unwrap();
    }

    #[test]
    fn private_corp_freighter_hosting_defending_marines_preserves_zero_drift_conservation() {
        let mut w = make_cohort_world();
        let emp0 = w.player_polity_id.clone();
        let corp0 = w.player_corp_id.clone();
        let cap_sys = w.polities[&emp0].capital_system_id.clone();
        let cap_pl = w.polities[&emp0].capital_planet_id.clone();

        let specs = compute_frozen_blueprint_specs(HullClass::Freighter, 1, 1, 1, 0, "proc_standard");
        w.assets
            .register_ship(ShipInstance {
                id: "shp_corp_merchant".into(),
                name: "改建重型远洋商船".into(),
                owner: OwnerId::Corp(corp0),
                blueprint_id: "merchant_conv".into(),
                hp_milli: specs.max_hp_milli,
                remaining_dv_milli: specs.delta_v_milli,
                specs,
                crew_assigned: 15_000,
                training_bp: 10_000,
                fuel_ratio_bp: 10_000,
                supply_ratio_bp: 10_000,
                location: LocationId::System(cap_sys),
                fleet_id: None,
                damage_remainder: 0,
                age_months: 0,
                origin: None,
            })
            .unwrap();

        let pool_before = w.polities[&emp0].pop_pools[&cap_pl].total_persons();
        let nav_res_before = w.polities[&emp0].pop_pools[&cap_pl].naval_reserve_persons;
        assert!(nav_res_before >= 400);
        embark_persons_to_ship(&mut w, &emp0, &cap_pl, "shp_corp_merchant", ShipCohortRole::Marine, 400)
            .unwrap();

        // Private Corp crew stays intact (15000) while 400 defending Marines remain 100% conserved!
        assert_eq!(w.assets.ships["shp_corp_merchant"].crew_assigned, 15_000);
        assert_eq!(w.polities[&emp0].pop_pools[&cap_pl].total_persons(), pool_before);
        verify_all_ship_cohorts_conserved(&w).unwrap();

        // Disembarking those Marines returns all 400 back to exact origin_planet pool with zero drift.
        disembark_persons_from_ship(&mut w, "shp_corp_merchant", None, ShipCohortRole::Marine, 400, false)
            .unwrap();
        assert_eq!(w.polities[&emp0].pop_pools[&cap_pl].naval_reserve_persons, nav_res_before);
        assert_eq!(w.assets.ships["shp_corp_merchant"].crew_assigned, 15_000);
        verify_all_ship_cohorts_conserved(&w).unwrap();
    }
}
