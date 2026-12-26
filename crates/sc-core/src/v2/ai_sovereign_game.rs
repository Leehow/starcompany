//! Phase 5B (`p5b-sovereign-game-ai`): Sovereign Game-Theoretic AI Engine.
//!
//! Implements:
//! 1. **Walt's Balance-of-Threat Geopolitics, Powell War Bargaining & `socialsim B2` Stable-Set
//!    Coalitions (`§2.1`)**:
//!    - Observable composite power $P_k$ (warships + planetary industrial output + active chartered
//!      and regional slipways) and galaxy power share $\text{PowerShare}_k \in [0, 10\,000]\text{ bp}$.
//!    - Dynamic existential crisis detection $T_{i \leftarrow \text{Swarm}}$ (`"void_swarm"` brood
//!      power & hyperlane hop proximity, zero scripted story flags).
//!    - Unified payoff & coalition solver yielding three emergent international orders:
//!      - **Equilibrium 1 · Multipolar Predatory Expansion**: optimal frontier governance-mode
//!        choice (`"direct_rule"` vs `"appointed_gov"` vs `"feudal_fief"`) and opportunistic war
//!        bargaining $U_{\text{war}}(i \to j) > 0$.
//!      - **Equilibrium 2 · Anti-Hegemon Balancing Coalition**: Hegemon relative-gain penalty stops
//!        inter-minor wars (`offer_peace` + `trade_pact`), and `socialsim B2` bounded stable-set
//!        coalition $S \subseteq \{k \ne H\}$ coordinates synchronized containment wars against $H$.
//!      - **Equilibrium 3 · Pan-Galactic Anti-Swarm Defense Front**: inter-human ceasefire,
//!        pan-galactic `trade_pact`s, `ProposeCharter { arms_export: true, .. }`, and expeditionary
//!        fleet routing (`MoveFleet`) to chokepoints, allied borders, and infested hive systems;
//!        re-fracturing automatically once $T_{\text{Swarm}} == 0$.
//! 2. **Intra-Empire Stackelberg Divide-and-Rule & `1A` Parliamentary Prime Minister AI (`§2.2`)**:
//!    - Counter-intelligence `AuditPlanet` on high-risk industrial provinces;
//!    - Minimum-cost 4-pillar closed-loop bottleneck pacification (`SetGovernorRetention` /
//!      `AppeaseHouse` on the sole industrial/shipyard hub rather than bribing redundant backwaters);
//!    - Strategic `SetGovernorShipyardShutdown` (only when host Corp is distressed AND Crown
//!      garrison safely deters revolt; reopened during Swarm/Hegemon crises);
//!    - Rational `RespondPeacePetition` & `ReviewVoyageCharter` evaluation;
//!    - `1A` `ParliamentaryRepublic` Prime Minister AI (`ProposeParliamentBill` + exact minimum-cost
//!      `WhipParliamentVote` grants targeting undecided/swing seats).
//! 3. **Mancur Olson Stationary-Bandit Marginal Pop Extraction (`§2.3`)**:
//!    - Cheap subsistence imports (`TariffPolicy::Encourage` on `"food"` & `"consumer_goods"` when
//!      `purchasing_power_loss_bp > 800`) + calibrated `security` funding + Laffer-unrest frontier
//!      taxation (`max_fatigue` maintained around `3_800..4_450 bp`, avoiding `Strike`/`Sabotage`),
//!      shortening discount horizon under homeland/Swarm emergencies (`"war"` mode, `defense_credit`,
//!      `IssueWarBond`).
//! 4. **Admiralty Counter-Threat Pitch Review & Tactical Aiming/Boarding Doctrine**:
//!    - Counter-threat prototype pitch valuation & sea-trial certification (`ReviewBlueprintPitch`,
//!      `SettleSeaTrialCalibration`);
//!    - Tactical 5-region aiming (`SetFleetTargetRegionDoctrine`: `"thruster_nozzles"` vs fast kiters,
//!      `"point_defense_airlocks"` when preparing `LaunchMarineBoardingAssault` on enemy Capital/Titan
//!      hulls, `"weapon_mounts"` vs Bio-Swarm broods).
//!
//! Hard Engineering & `vtruth`-Isolation Invariants:
//! - 100% pure-integer fixed-point arithmetic (`Milli(i64)` / `i128` / `bp`), ZERO `f64`/`f32`.
//! - Deterministic `BTreeMap` / `BTreeSet` ONLY (ZERO `HashMap`/`HashSet`), zero `Uuid::new_v4()`.
//! - Strictly stateless read-only `&WorldV2` evaluation compatible with `rayon::par_iter()`.
//! - **Strict `vtruth` Isolation (`socialsim DESIGN_CONSTITUTION` §3–§4)**: NEVER reads
//!   `world.rng_secret`, `Governor::greed_bp`, `GovCandidate::greed_bp`, `Governor::death_month`,
//!   unaudited `GovernorEstate` / `last_month_skim` / `cumulative_skim`, hidden `true_*` science
//!   constants, or undetected `UndergroundPact`s (`!pact.detected_by_lord && pact.stage != Triggered`).

use std::collections::{BTreeMap, BTreeSet};

use crate::milli::Milli;
use crate::v2::boarding_combat::check_target_compromised_for_boarding;
use crate::v2::governance::{
    compute_feudal_charter_fee, DEFAULT_NEW_FIEF_DUE_BP,
};
use crate::v2::military::{is_warship, HOP_DELTA_V_COST_MILLI};
use crate::v2::planetary::{
    civic_project_level, compute_polity_domain_stats, count_building, initial_colony_freight_cost,
};
use crate::v2::policy::{self, Plan, UnrestStage};
use crate::v2::rebellion_regime::{
    evaluate_closed_loop_status, polity_regime, ParliamentBill, ParliamentBillStatus,
    PeacePetitionStatus, RegimeKind, UndergroundPactStage,
};
use crate::v2::regional_combat::TargetRegionDoctrine;
use crate::v2::regional_shipyards::{
    imperial_corp_proficiency_bp, RegionalYardSponsorKind,
};
use crate::v2::ship_blocks::{
    resolve_ship_macro_state, BlockChassisTier, FitOutKind, HullShellKind,
};
use crate::v2::ship_cohorts::ShipCohortRole;
use crate::v2::ship_pitch::{
    self, PitchStage, SeaTrialOutcome,
};
use crate::v2::types::{
    canonical_war_key, AccountId, ColonizationStage, CorpState, DiplomaticState,
    FirmSector, FleetV2, HouseStance, HullClass, ImperialProjectKind, LocationId, OwnerId,
    PlanetBuildingKind, PlanetGovernance, PolityState, PollTaxTier, Seat,
    SeatCommand, ShipInstance, TariffPolicy, WarGoal, WorldV2, YardScale,
    MAX_GOV_RETENTION_BP, PLANET_RECLAMATION_COST_TRADE,
};
use crate::v2::vic3_economy::poll_tax_rate_bp;
use crate::v2::voyagers::{
    compute_voyage_charter_fee, VoyageCharterStage, DEFAULT_VOYAGE_DUE_BP, MAX_VOYAGE_DUE_BP,
    MIN_VOYAGE_DUE_BP, VOYAGER_SEED_AND_6M_RESERVE_CR,
};

/// Canonical ID of the alien biological crisis faction (`深空噬星虫潮`).
pub const VOID_SWARM_POLITY_ID: &str = "void_swarm";
/// Base power-share threshold (`2_350 bp` = `23.5%`) at which a polity triggers Anti-Hegemon balancing
/// in multipolar (`>= 5`-polity) galaxies.
pub const HEGEMON_POWER_SHARE_THRESHOLD_BP: i64 = 2_350;
/// `socialsim B2` coalition power sufficiency threshold (`8_500 bp` = `85.0%` of Hegemon power).
pub const B2_COALITION_CONTAINMENT_RATIO_BP: i64 = 8_500;
/// Maximum Swarm threat (`1_500 bp`) under which normal Multipolar Predatory Expansion operates.
pub const SWARM_MULTIPOLAR_CEILING_BP: i64 = 1_500;
/// Existential Swarm threat threshold (`2_200 bp`) activating Pan-Galactic Anti-Swarm Defense Front.
pub const SWARM_UNITY_FRONT_THRESHOLD_BP: i64 = 2_200;
/// Minimum peacetime baseline public support (`1_650 bp`, where peacetime baseline is `stability_bp / 4`
/// `~ 1_875..2_500 bp`) required to initiate an opportunistic predatory war.
pub const MULTIPOLAR_WAR_SUPPORT_FLOOR_BP: i64 = 1_650;

// ============================= 0. Deterministic All-Pairs Hyperlane BFS =============================

/// Precomputed all-pairs shortest-path hyperlane hop table over `world.galaxy.systems`.
/// Produces 100% deterministic lexicographical tie-breaks with zero per-query allocations.
#[derive(Debug, Clone)]
pub struct SovereignRouteTable {
    sys_ids: Vec<String>,
    n: usize,
    dist: Vec<u16>,
    parent: Vec<u16>,
}

impl SovereignRouteTable {
    fn topology_fingerprint(world: &WorldV2) -> (usize, u64) {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for (sid, sys) in &world.galaxy.systems {
            for &b in sid.as_bytes() {
                h ^= u64::from(b);
                h = h.wrapping_mul(0x0100_0000_01b3);
            }
            h ^= 0xff;
            h = h.wrapping_mul(0x0100_0000_01b3);
            for nb in &sys.neighbors {
                for &b in nb.as_bytes() {
                    h ^= u64::from(b);
                    h = h.wrapping_mul(0x0100_0000_01b3);
                }
                h ^= 0xfe;
                h = h.wrapping_mul(0x0100_0000_01b3);
            }
        }
        (world.galaxy.systems.len(), h)
    }

    pub fn build_cached(world: &WorldV2) -> std::sync::Arc<Self> {
        use std::cell::RefCell;
        use std::sync::Arc;
        thread_local! {
            static ROUTE_CACHE: RefCell<Option<((usize, u64), Arc<SovereignRouteTable>)>> =
                const { RefCell::new(None) };
        }
        let fp = Self::topology_fingerprint(world);
        ROUTE_CACHE.with(|slot| {
            if let Some((cached_fp, ref arc)) = *slot.borrow() {
                if cached_fp == fp {
                    return Arc::clone(arc);
                }
            }
            let built = Arc::new(Self::build(world));
            *slot.borrow_mut() = Some((fp, Arc::clone(&built)));
            built
        })
    }

    pub fn build(world: &WorldV2) -> Self {
        let sys_ids: Vec<String> = world.galaxy.systems.keys().cloned().collect();
        let n = sys_ids.len();
        if n == 0 {
            return Self {
                sys_ids,
                n: 0,
                dist: Vec::new(),
                parent: Vec::new(),
            };
        }
        let idx_of = |id: &str| -> Option<u16> {
            sys_ids
                .binary_search_by(|s| s.as_str().cmp(id))
                .ok()
                .map(|i| i as u16)
        };
        let mut adj: Vec<Vec<u16>> = Vec::with_capacity(n);
        for sid in &sys_ids {
            let mut nbr_idx: Vec<u16> = world
                .galaxy
                .systems
                .get(sid)
                .map(|sys| sys.neighbors.iter().filter_map(|nb| idx_of(nb)).collect())
                .unwrap_or_default();
            nbr_idx.sort_unstable();
            nbr_idx.dedup();
            adj.push(nbr_idx);
        }

        let mut dist = vec![u16::MAX; n * n];
        let mut parent = vec![u16::MAX; n * n];
        let mut queue: Vec<u16> = Vec::with_capacity(n);

        for src in 0..n {
            let row = src * n;
            dist[row + src] = 0;
            queue.clear();
            queue.push(src as u16);
            let mut head = 0usize;
            while head < queue.len() {
                let curr = queue[head] as usize;
                head += 1;
                let next_d = dist[row + curr].saturating_add(1);
                for &nxt_u16 in &adj[curr] {
                    let nxt = nxt_u16 as usize;
                    if dist[row + nxt] == u16::MAX {
                        dist[row + nxt] = next_d;
                        parent[row + nxt] = curr as u16;
                        queue.push(nxt_u16);
                    }
                }
            }
        }

        Self {
            sys_ids,
            n,
            dist,
            parent,
        }
    }

    #[inline]
    pub fn idx(&self, id: &str) -> Option<usize> {
        self.sys_ids
            .binary_search_by(|s| s.as_str().cmp(id))
            .ok()
    }

    #[inline]
    pub fn hops(&self, from: &str, to: &str) -> Option<usize> {
        let u = self.idx(from)?;
        let v = self.idx(to)?;
        let d = self.dist[u * self.n + v];
        (d != u16::MAX).then_some(d as usize)
    }

    pub fn path<'a>(&'a self, from: &str, to: &str) -> Option<Vec<&'a str>> {
        let u = self.idx(from)?;
        let v = self.idx(to)?;
        let d = self.dist[u * self.n + v];
        if d == u16::MAX {
            return None;
        }
        let mut out: Vec<&'a str> = Vec::with_capacity(d as usize + 1);
        let mut cur = v;
        out.push(self.sys_ids[cur].as_str());
        let row = u * self.n;
        while cur != u {
            let p = self.parent[row + cur];
            if p == u16::MAX {
                return None;
            }
            cur = p as usize;
            out.push(self.sys_ids[cur].as_str());
        }
        out.reverse();
        Some(out)
    }
}

/// Resolve the primary Chartered MegaCorp hosted in `polity_id` (works across 1-corp and 7-corp worlds).
pub fn host_corp_for_polity<'a>(world: &'a WorldV2, polity_id: &str) -> Option<&'a CorpState> {
    if polity_id == world.player_polity_id {
        if let Some(c) = world.corps.get(&world.player_corp_id) {
            if c.host_polity_id == polity_id {
                return Some(c);
            }
        }
    }
    world.corps.values().find(|c| c.host_polity_id == polity_id)
}

/// True iff `polity_id` is an alien existential crisis faction (`"void_swarm"`).
pub fn is_crisis_polity(world: &WorldV2, polity_id: &str) -> bool {
    if polity_id == VOID_SWARM_POLITY_ID {
        return true;
    }
    let Some(p) = world.polities.get(polity_id) else {
        return false;
    };
    if p.defeated {
        return false;
    }
    if polity_id.starts_with("void_swarm") {
        let active_wars = p
            .diplomacy
            .values()
            .filter(|d| matches!(d, DiplomaticState::War { .. }))
            .count();
        return active_wars >= 3;
    }
    false
}

/// True iff `a` and `b` are locked in an internal civil war (`Secession`/`Usurpation` march).
fn is_internal_civil_war_pair(world: &WorldV2, a: &str, b: &str) -> bool {
    world
        .governance
        .regime_book
        .active_civil_wars
        .get(a)
        .is_some_and(|cw| cw.parent_polity_id == b)
        || world
            .governance
            .regime_book
            .active_civil_wars
            .get(b)
            .is_some_and(|cw| cw.parent_polity_id == a)
}

/// Matches `military::set_diplomacy` first-contact check for `"trade_pact"`.
pub fn polity_has_diplomatic_contact(world: &WorldV2, polity_id: &str, target_id: &str) -> bool {
    if world.galaxy.systems.len() <= 6 {
        return true;
    }
    world.galaxy.systems.values().any(|s| {
        s.owner_polity.as_deref() == Some(target_id)
            && (s.surveyed_by.contains(polity_id)
                || s.neighbors.iter().any(|nbr| {
                    world.galaxy.systems.get(nbr).is_some_and(|ns| {
                        ns.owner_polity.as_deref() == Some(polity_id)
                            || ns.surveyed_by.contains(polity_id)
                    })
                }))
    })
}

/// Minimum hyperlane hop distance between any owned systems of `a` and `b` (fallback: capitals).
pub fn min_border_hops(
    world: &WorldV2,
    routes: &SovereignRouteTable,
    a: &str,
    b: &str,
) -> Option<usize> {
    let mut best: Option<usize> = None;
    let a_systems: Vec<&str> = world
        .galaxy
        .systems
        .values()
        .filter(|s| s.owner_polity.as_deref() == Some(a))
        .map(|s| s.id.as_str())
        .collect();
    let b_systems: Vec<&str> = world
        .galaxy
        .systems
        .values()
        .filter(|s| s.owner_polity.as_deref() == Some(b))
        .map(|s| s.id.as_str())
        .collect();

    for &sa in &a_systems {
        for &sb in &b_systems {
            if let Some(h) = routes.hops(sa, sb) {
                best = Some(best.map_or(h, |prev| prev.min(h)));
                if best == Some(1) || best == Some(0) {
                    return best;
                }
            }
        }
    }
    if best.is_none() {
        let (Some(pa), Some(pb)) = (world.polities.get(a), world.polities.get(b)) else {
            return None;
        };
        best = routes.hops(&pa.capital_system_id, &pb.capital_system_id);
    }
    best
}

// ============================= 1. Inter-Civilization Geopolitics (§2.1) =============================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GeopoliticalEquilibrium {
    MultipolarPredatoryExpansion,
    AntiHegemonBalancingCoalition,
    PanGalacticAntiSwarmFront,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PolityCompositePower {
    pub polity_id: String,
    pub warship_power: i64,
    pub industrial_power: i64,
    pub slipway_power: i64,
    pub total_power: i64,
    pub power_share_bp: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeopoliticalSystemEvaluation {
    pub power_by_polity: BTreeMap<String, PolityCompositePower>,
    pub total_civilized_power: i64,
    pub max_power_share_bp: i64,
    pub hegemon_threshold_bp: i64,
    pub hegemon_polity_id: Option<String>,
    pub b2_balancing_coalition: BTreeSet<String>,
    pub b2_coalition_ready_to_contain: bool,
    pub swarm_active: bool,
    pub swarm_total_power: i64,
    pub swarm_systems: BTreeSet<String>,
    pub swarm_threat_bp_by_polity: BTreeMap<String, i64>,
}

/// Compute observable operational warship combat power of `polity_id` (pure integer, zero `vtruth`).
pub fn observable_polity_warship_power(world: &WorldV2, polity_id: &str) -> i64 {
    let royal_owner = OwnerId::Polity(polity_id.to_string());
    let loyal_houses: BTreeSet<&str> = world
        .governance
        .houses
        .values()
        .filter(|h| h.polity_id == polity_id && h.stance != HouseStance::Revolting)
        .map(|h| h.id.as_str())
        .collect();

    let mut power: i64 = 0;
    for ship in world.assets.ships.values() {
        if ship.hp_milli <= 0 || !is_warship(ship.specs.hull_class) {
            continue;
        }
        let belongs = match &ship.owner {
            OwnerId::Polity(pid) => pid == polity_id,
            OwnerId::NobleHouse(hid) => loyal_houses.contains(hid.as_str()),
            _ => false,
        };
        if !belongs && ship.owner != royal_owner {
            continue;
        }
        let crew_factor_bp: i128 = if crate::v2::wild_factions::is_non_civilized_polity(polity_id) {
            10_000
        } else if ship.crew_assigned < ship.specs.crew_min {
            2_000
        } else if ship.specs.crew_nominal > 0 {
            ((ship.crew_assigned.min(ship.specs.crew_nominal) as i128) * 10_000)
                / (ship.specs.crew_nominal as i128)
        } else {
            10_000
        };
        let base = (ship.specs.firepower_milli.max(0) as i128)
            + (ship.specs.max_hp_milli.max(0) as i128) / 5
            + (ship.specs.armor_milli.max(0) as i128) / 4;
        power = power.saturating_add(((base * crew_factor_bp) / 10_000) as i64);
    }
    power
}

/// Compute observable planetary industrial output capacity of `polity_id`.
#[allow(dead_code)]
fn observable_polity_industrial_power(world: &WorldV2, polity_id: &str) -> i64 {
    let mut ind: i64 = 0;
    for pl in world.galaxy.planets.values() {
        if pl.owner_polity.as_deref() != Some(polity_id)
            || pl.stage != ColonizationStage::Operational
        {
            continue;
        }
        let occupied_hostile = world
            .galaxy
            .systems
            .get(&pl.system_id)
            .and_then(|s| s.occupied_by.as_deref())
            .is_some_and(|occ| occ != polity_id);
        if occupied_hostile {
            continue;
        }
        let districts: i64 = pl
            .dev
            .districts
            .values()
            .map(|&v| i64::from(v))
            .sum::<i64>()
            .max(1);
        let foundries = i64::from(count_building(&pl.dev, PlanetBuildingKind::AlloyFoundry));
        let hitech = i64::from(count_building(&pl.dev, PlanetBuildingKind::HiTechFab));
        let fortresses = i64::from(count_building(&pl.dev, PlanetBuildingKind::PlanetaryFortress));
        let gdp_term = (pl.dev.economy.monthly_gdp.raw().max(0)) / 8;
        let pop_term = pl.population.max(0) * 18;
        let raw_planet = districts * 16_000
            + (foundries + hitech) * 48_000
            + fortresses * 24_000
            + gdp_term
            + pop_term;
        let infra_bp = i128::from(pl.infra_score_bp.clamp(3_000, 14_000));
        ind = ind.saturating_add(((raw_planet as i128 * infra_bp) / 10_000) as i64);
    }
    ind
}

/// Compute observable active slipway capacity (Chartered MegaCorps + open RegionalShipyards).
#[allow(dead_code)]
fn observable_polity_slipway_power(world: &WorldV2, polity_id: &str) -> i64 {
    let mut slip: i64 = 0;
    for corp in world.corps.values() {
        if corp.host_polity_id != polity_id || corp.receivership_active {
            continue;
        }
        for (scale, yard) in &corp.assembly_yards {
            let per_berth: i64 = match scale {
                YardScale::Small => 32_000,
                YardScale::Medium => 78_000,
                YardScale::Capital => 165_000,
            };
            slip = slip.saturating_add(per_berth * i64::from(yard.berths));
        }
    }
    for yard in world.contracts.regional_shipyards.yards.values() {
        if yard.polity_id != polity_id || yard.is_shutdown_by_crown {
            continue;
        }
        if world
            .governance
            .regime_book
            .shutdown_governor_shipyards
            .contains(&yard.planet_id)
        {
            continue;
        }
        let base_bay: i64 = match yard.max_yard_scale {
            YardScale::Small => 24_000,
            YardScale::Medium => 58_000,
            YardScale::Capital => 125_000,
        };
        let prof_bp = i128::from(yard.proficiency_bp(yard.max_yard_scale).clamp(3_000, 13_000));
        let term = ((base_bay as i128 * i128::from(yard.slipway_bays.max(1))) * prof_bp) / 10_000;
        slip = slip.saturating_add(term as i64);
    }
    slip
}

fn proximity_weight_bp(hops: Option<usize>) -> i64 {
    match hops {
        Some(0 | 1) => 13_500,
        Some(2) => 11_500,
        Some(3) => 9_500,
        Some(4 | 5) => 7_800,
        Some(6..=8) => 5_800,
        Some(_) => 3_800,
        None => 2_500,
    }
}

fn swarm_proximity_weight_bp(hops: Option<usize>) -> i64 {
    match hops {
        Some(0) => 16_000,
        Some(1) => 14_200,
        Some(2) => 12_600,
        Some(3 | 4) => 11_200,
        Some(5..=7) => 9_800,
        _ => 8_400,
    }
}

/// Evaluate global geopolitical power distribution, external Swarm threat $T_{i \leftarrow \text{Swarm}}$,
/// Hegemon identification $H$, and the `socialsim B2` bounded stable-set containment coalition $S$.
pub fn evaluate_geopolitical_system(world: &WorldV2) -> GeopoliticalSystemEvaluation {
    let routes = SovereignRouteTable::build_cached(world);
    evaluate_geopolitical_system_with_routes(world, &routes)
}

pub fn evaluate_geopolitical_system_with_routes(
    world: &WorldV2,
    routes: &SovereignRouteTable,
) -> GeopoliticalSystemEvaluation {
    let mut power_by_polity: BTreeMap<String, PolityCompositePower> = BTreeMap::new();
    let mut total_civilized_power: i64 = 0;

    // Single-pass aggregation of warship, industrial & slipway power across all polities (100% bit-exact!)
    let mut house_to_loyal_polity: BTreeMap<&str, &str> = BTreeMap::new();
    for (hid, h) in &world.governance.houses {
        if h.stance != HouseStance::Revolting {
            house_to_loyal_polity.insert(hid.as_str(), h.polity_id.as_str());
        }
    }
    let mut warship_power_map: BTreeMap<&str, i64> = BTreeMap::new();
    for ship in world.assets.ships.values() {
        if ship.hp_milli <= 0 || !is_warship(ship.specs.hull_class) {
            continue;
        }
        let owner_pid: Option<&str> = match &ship.owner {
            OwnerId::Polity(pid) => Some(pid.as_str()),
            OwnerId::NobleHouse(hid) => house_to_loyal_polity.get(hid.as_str()).copied(),
            _ => None,
        };
        let Some(pid) = owner_pid else {
            continue;
        };
        let crew_factor_bp: i128 = if crate::v2::wild_factions::is_non_civilized_polity(pid) {
            10_000
        } else if ship.crew_assigned < ship.specs.crew_min {
            2_000
        } else if ship.specs.crew_nominal > 0 {
            ((ship.crew_assigned.min(ship.specs.crew_nominal) as i128) * 10_000)
                / (ship.specs.crew_nominal as i128)
        } else {
            10_000
        };
        let base = (ship.specs.firepower_milli.max(0) as i128)
            + (ship.specs.max_hp_milli.max(0) as i128) / 5
            + (ship.specs.armor_milli.max(0) as i128) / 4;
        let p = warship_power_map.entry(pid).or_insert(0);
        *p = p.saturating_add(((base * crew_factor_bp) / 10_000) as i64);
    }
    let mut ind_power_map: BTreeMap<&str, i64> = BTreeMap::new();
    for pl in world.galaxy.planets.values() {
        let Some(pid) = pl.owner_polity.as_deref() else {
            continue;
        };
        if pl.stage != ColonizationStage::Operational {
            continue;
        }
        let occupied_hostile = world
            .galaxy
            .systems
            .get(&pl.system_id)
            .and_then(|s| s.occupied_by.as_deref())
            .is_some_and(|occ| occ != pid);
        if occupied_hostile {
            continue;
        }
        let districts: i64 = pl
            .dev
            .districts
            .values()
            .map(|&v| i64::from(v))
            .sum::<i64>()
            .max(1);
        let foundries = i64::from(count_building(&pl.dev, PlanetBuildingKind::AlloyFoundry));
        let hitech = i64::from(count_building(&pl.dev, PlanetBuildingKind::HiTechFab));
        let fortresses = i64::from(count_building(&pl.dev, PlanetBuildingKind::PlanetaryFortress));
        let gdp_term = (pl.dev.economy.monthly_gdp.raw().max(0)) / 8;
        let pop_term = pl.population.max(0) * 18;
        let raw_planet = districts * 16_000
            + (foundries + hitech) * 48_000
            + fortresses * 24_000
            + gdp_term
            + pop_term;
        let infra_bp = i128::from(pl.infra_score_bp.clamp(3_000, 14_000));
        let ind = ind_power_map.entry(pid).or_insert(0);
        *ind = ind.saturating_add(((raw_planet as i128 * infra_bp) / 10_000) as i64);
    }
    let mut slip_power_map: BTreeMap<&str, i64> = BTreeMap::new();
    for corp in world.corps.values() {
        if corp.receivership_active {
            continue;
        }
        let slip = slip_power_map.entry(corp.host_polity_id.as_str()).or_insert(0);
        for (scale, yard) in &corp.assembly_yards {
            let per_berth: i64 = match scale {
                YardScale::Small => 32_000,
                YardScale::Medium => 78_000,
                YardScale::Capital => 165_000,
            };
            *slip = slip.saturating_add(per_berth * i64::from(yard.berths));
        }
    }
    for yard in world.contracts.regional_shipyards.yards.values() {
        if yard.is_shutdown_by_crown
            || world
                .governance
                .regime_book
                .shutdown_governor_shipyards
                .contains(&yard.planet_id)
        {
            continue;
        }
        let base_bay: i64 = match yard.max_yard_scale {
            YardScale::Small => 24_000,
            YardScale::Medium => 58_000,
            YardScale::Capital => 125_000,
        };
        let prof_bp = i128::from(yard.proficiency_bp(yard.max_yard_scale).clamp(3_000, 13_000));
        let term = ((base_bay as i128 * i128::from(yard.slipway_bays.max(1))) * prof_bp) / 10_000;
        let slip = slip_power_map.entry(yard.polity_id.as_str()).or_insert(0);
        *slip = slip.saturating_add(term as i64);
    }

    for (pid, pol) in &world.polities {
        if pol.defeated
            || is_crisis_polity(world, pid)
            || crate::v2::wild_factions::is_wild_faction_polity(pid)
        {
            continue;
        }
        if world
            .governance
            .regime_book
            .active_civil_wars
            .contains_key(pid)
        {
            continue;
        }
        let warship_power = warship_power_map.get(pid.as_str()).copied().unwrap_or(0);
        let industrial_power = ind_power_map.get(pid.as_str()).copied().unwrap_or(0);
        let slipway_power = slip_power_map.get(pid.as_str()).copied().unwrap_or(0);
        let total_power = (warship_power + industrial_power + slipway_power).max(1);
        total_civilized_power = total_civilized_power.saturating_add(total_power);
        power_by_polity.insert(
            pid.clone(),
            PolityCompositePower {
                polity_id: pid.clone(),
                warship_power,
                industrial_power,
                slipway_power,
                total_power,
                power_share_bp: 0,
            },
        );
    }

    let mut max_power_share_bp: i64 = 0;
    let mut top_polity: Option<(i64, i64, String)> = None;
    for entry in power_by_polity.values_mut() {
        let share = ((entry.total_power as i128 * 10_000)
            / (total_civilized_power.max(1) as i128))
            .clamp(0, 10_000) as i64;
        entry.power_share_bp = share;
        if share > max_power_share_bp {
            max_power_share_bp = share;
        }
        let cand = (share, entry.total_power);
        let replace = match &top_polity {
            None => true,
            Some((bs, bp, bid)) => {
                cand.0 > *bs
                    || (cand.0 == *bs && (cand.1 > *bp || (cand.1 == *bp && entry.polity_id < *bid)))
            }
        };
        if replace {
            top_polity = Some((share, entry.total_power, entry.polity_id.clone()));
        }
    }

    // Dynamic existential crisis detection (`"void_swarm"` or multi-front crisis faction):
    let mut swarm_total_power: i64 = 0;
    let mut swarm_systems: BTreeSet<String> = BTreeSet::new();
    let mut swarm_has_active_presence = false;

    for (pid, pol) in &world.polities {
        if pol.defeated || !is_crisis_polity(world, pid) {
            continue;
        }
        let sp = observable_polity_warship_power(world, pid);
        swarm_total_power = swarm_total_power.saturating_add(sp);
        for flt in pol.fleets.values() {
            if !flt.ship_ids.is_empty()
                && flt
                    .ship_ids
                    .iter()
                    .any(|sid| world.assets.ships.get(sid).is_some_and(|s| s.hp_milli > 0))
            {
                swarm_systems.insert(flt.system_id.clone());
                swarm_has_active_presence = true;
            }
        }
        for sys in world.galaxy.systems.values() {
            if sys.owner_polity.as_deref() == Some(pid.as_str())
                || sys.occupied_by.as_deref() == Some(pid.as_str())
            {
                swarm_systems.insert(sys.id.clone());
                swarm_total_power = swarm_total_power.saturating_add(85_000);
                swarm_has_active_presence = true;
            }
        }
        if sp > 0 {
            swarm_has_active_presence = true;
        }
    }
    if world.governance.void_swarm.enabled
        && world.governance.void_swarm.stage == crate::v2::void_swarm::VoidSwarmStage::BroodInvasion
    {
        for hsid in &world.governance.void_swarm.hive_system_ids {
            swarm_systems.insert(hsid.clone());
            swarm_total_power = swarm_total_power.saturating_add(85_000);
            swarm_has_active_presence = true;
        }
    }

    let swarm_active = swarm_has_active_presence && swarm_total_power > 0;
    let mut swarm_threat_bp_by_polity: BTreeMap<String, i64> = BTreeMap::new();
    if swarm_active {
        let ref_denom = (total_civilized_power / 3).max(1);
        let base_swarm_ratio_bp = ((swarm_total_power as i128 * 10_000) / (ref_denom as i128))
            .clamp(2_650, 10_000) as i64;
        for pid in power_by_polity.keys() {
            let owned_sys: Vec<&str> = world
                .galaxy
                .systems
                .values()
                .filter(|s| s.owner_polity.as_deref() == Some(pid.as_str()))
                .map(|s| s.id.as_str())
                .collect();
            let mut min_d: Option<usize> = None;
            for &os in &owned_sys {
                for ss in &swarm_systems {
                    if let Some(h) = routes.hops(os, ss) {
                        min_d = Some(min_d.map_or(h, |p| p.min(h)));
                    }
                }
            }
            if min_d.is_none() {
                if let Some(cap) = world.polities.get(pid).map(|p| p.capital_system_id.as_str()) {
                    for ss in &swarm_systems {
                        if let Some(h) = routes.hops(cap, ss) {
                            min_d = Some(min_d.map_or(h, |p| p.min(h)));
                        }
                    }
                }
            }
            let prox_bp = swarm_proximity_weight_bp(min_d);
            let t_bp = ((base_swarm_ratio_bp as i128 * prox_bp as i128) / 10_000)
                .clamp(SWARM_UNITY_FRONT_THRESHOLD_BP as i128, 10_000) as i64;
            let engine_t =
                i64::from(crate::v2::void_swarm::void_swarm_threat_bp_for_polity(world, pid));
            swarm_threat_bp_by_polity.insert(pid.clone(), t_bp.max(engine_t));
        }
    } else {
        for pid in power_by_polity.keys() {
            let engine_t =
                i64::from(crate::v2::void_swarm::void_swarm_threat_bp_for_polity(world, pid));
            swarm_threat_bp_by_polity.insert(pid.clone(), engine_t);
        }
    }

    // Hegemon threshold: in >=5-polity multipolar systems equals `2,800 bp` (28%);
    // in 3–4 polity systems scales above equal share `(10_000 / |C| + 700)` so symmetric starts don't false-trigger;
    // in <=2-polity duels there are no 3rd-party balancers (`None`).
    let civ_count = power_by_polity.len();
    let hegemon_threshold_bp = if civ_count <= 2 {
        10_001
    } else {
        let sym_plus = (10_000 / (civ_count as i64)) + 700;
        HEGEMON_POWER_SHARE_THRESHOLD_BP.max(sym_plus)
    };

    let hegemon_polity_id = top_polity.and_then(|(share, _, hid)| {
        if civ_count >= 3 && share >= hegemon_threshold_bp {
            Some(hid)
        } else {
            None
        }
    });

    let mut eval = GeopoliticalSystemEvaluation {
        power_by_polity,
        total_civilized_power,
        max_power_share_bp,
        hegemon_threshold_bp,
        hegemon_polity_id: hegemon_polity_id.clone(),
        b2_balancing_coalition: BTreeSet::new(),
        b2_coalition_ready_to_contain: false,
        swarm_active,
        swarm_total_power,
        swarm_systems,
        swarm_threat_bp_by_polity,
    };

    // Solve `socialsim B2` bounded stable-set anti-hegemon coalition `D(n) ⊆ S ⊆ E(n)` when no Swarm front overrides it.
    if !swarm_active {
        if let Some(ref hid) = hegemon_polity_id {
            let (coalition, ready) = solve_b2_anti_hegemon_stable_set(world, &eval, routes, hid);
            eval.b2_balancing_coalition = coalition;
            eval.b2_coalition_ready_to_contain = ready;
        }
    }

    eval
}

/// Classify the active emergent international equilibrium for `polity_id` (zero scripted flags).
pub fn classify_polity_equilibrium(
    eval: &GeopoliticalSystemEvaluation,
    polity_id: &str,
) -> GeopoliticalEquilibrium {
    let t_swarm = eval
        .swarm_threat_bp_by_polity
        .get(polity_id)
        .copied()
        .unwrap_or(0);
    if t_swarm >= SWARM_UNITY_FRONT_THRESHOLD_BP {
        GeopoliticalEquilibrium::PanGalacticAntiSwarmFront
    } else if eval.hegemon_polity_id.is_some() {
        GeopoliticalEquilibrium::AntiHegemonBalancingCoalition
    } else {
        GeopoliticalEquilibrium::MultipolarPredatoryExpansion
    }
}

/// Compute observable offensive aggression posture of `target_id` in basis points (`6_000..=22_000 bp`).
pub fn observable_aggression_posture_bp(
    world: &WorldV2,
    eval: &GeopoliticalSystemEvaluation,
    observer_id: &str,
    target_id: &str,
) -> i64 {
    let mut posture_bp: i64 = 10_000;
    for war in world.ledger.wars.values() {
        if war.initiator == target_id
            && matches!(war.initiator_goal, WarGoal::Annex | WarGoal::Vassalize)
        {
            posture_bp += 2_500;
        }
    }
    let occupied_foreign = world
        .galaxy
        .systems
        .values()
        .filter(|s| {
            s.occupied_by.as_deref() == Some(target_id)
                && s.owner_polity.as_deref() != Some(target_id)
        })
        .count() as i64;
    posture_bp += (occupied_foreign * 1_200).min(4_800);

    let share = eval
        .power_by_polity
        .get(target_id)
        .map(|p| p.power_share_bp)
        .unwrap_or(0);
    if share >= HEGEMON_POWER_SHARE_THRESHOLD_BP {
        posture_bp += 1_800;
    }

    if let Some(dip) = world
        .polities
        .get(observer_id)
        .and_then(|p| p.diplomacy.get(target_id))
    {
        match dip {
            DiplomaticState::TradePact => posture_bp -= 1_600,
            DiplomaticState::War { .. } => posture_bp += 2_200,
            _ => {}
        }
    }
    posture_bp.clamp(6_000, 22_000)
}

/// Stephen Walt (1987) Perceived Balance-of-Threat score $T_{i \leftarrow j}$ in basis points.
pub fn compute_walt_threat_bp(
    world: &WorldV2,
    eval: &GeopoliticalSystemEvaluation,
    routes: &SovereignRouteTable,
    observer_id: &str,
    target_id: &str,
) -> i64 {
    if observer_id == target_id {
        return 0;
    }
    let share_j = eval
        .power_by_polity
        .get(target_id)
        .map(|p| p.power_share_bp)
        .unwrap_or(0);
    let prox_bp = proximity_weight_bp(min_border_hops(world, routes, observer_id, target_id));
    let aggr_bp = observable_aggression_posture_bp(world, eval, observer_id, target_id);
    (((share_j as i128) * (prox_bp as i128) * (aggr_bp as i128)) / 100_000_000)
        .clamp(0, 25_000) as i64
}

fn in_unexpired_truce(world: &WorldV2, a: &str, b: &str) -> bool {
    let now_m = world.clock.month_index();
    matches!(
        world.polities.get(a).and_then(|p| p.diplomacy.get(b)),
        Some(DiplomaticState::Truce { until_month }) if now_m < *until_month
    )
}

/// `socialsim B2` (§2.2) Bounded Non-Monotone Stable-Set Conditional Coalition Solver (`D(n) ⊆ S ⊆ E(n)`).
///
/// Finds the maximal internally & conditionally stable balancing coalition $S \subseteq \{k \ne H\}$
/// against Hegemon $H$, and checks whether combined power clears `8_500 bp` of $P_H$ (or $H$ is
/// already pinned on an active war front).
fn solve_b2_anti_hegemon_stable_set(
    world: &WorldV2,
    eval: &GeopoliticalSystemEvaluation,
    routes: &SovereignRouteTable,
    hegemon_id: &str,
) -> (BTreeSet<String>, bool) {
    let p_h = eval
        .power_by_polity
        .get(hegemon_id)
        .map(|p| p.total_power)
        .unwrap_or(1)
        .max(1);
    let hegemon_already_at_war = world
        .polities
        .get(hegemon_id)
        .is_some_and(|hp| {
            hp.diplomacy
                .iter()
                .any(|(oid, d)| matches!(d, DiplomaticState::War { .. }) && !world.polities.get(oid).is_none_or(|p| p.defeated))
        });

    // Build D (committed/directly threatened core) and E (eligible non-hegemon balancers).
    let mut committed_d: BTreeSet<String> = BTreeSet::new();
    let mut eligible_e: BTreeSet<String> = BTreeSet::new();

    for pid in eval.power_by_polity.keys() {
        if pid == hegemon_id {
            continue;
        }
        let Some(pol) = world.polities.get(pid) else {
            continue;
        };
        let already_fighting_h = matches!(
            pol.diplomacy.get(hegemon_id),
            Some(DiplomaticState::War { .. })
        );
        if already_fighting_h {
            committed_d.insert(pid.clone());
            eligible_e.insert(pid.clone());
            continue;
        }
        if in_unexpired_truce(world, pid, hegemon_id) {
            continue;
        }
        let pol_report = policy::report(world, pid);
        let max_fat = pol_report
            .state
            .planets
            .values()
            .map(|p| p.fatigue_bp)
            .max()
            .unwrap_or(0);
        if max_fat >= 8_200 {
            continue;
        }
        let hops_to_h = min_border_hops(world, routes, pid, hegemon_id);
        // Reachable within galaxy network
        if hops_to_h.is_none() {
            continue;
        }
        eligible_e.insert(pid.clone());
        let threat_from_h = compute_walt_threat_bp(world, eval, routes, pid, hegemon_id);
        if hops_to_h.is_some_and(|h| h <= 3) || threat_from_h >= 2_400 {
            committed_d.insert(pid.clone());
        }
    }

    // Bounded fixed-point refinement `D ⊆ S ⊆ E`: prune any non-core candidate `s in S \ D`
    // whose hostile non-coalition flank threat exceeds its threat from `H` AND isn't needed or refuses to join.
    let mut coalition_s = eligible_e.clone();
    for _pass in 0..eval.power_by_polity.len() {
        let mut to_remove: Option<String> = None;
        for cand in &coalition_s {
            if committed_d.contains(cand) {
                continue;
            }
            let threat_h = compute_walt_threat_bp(world, eval, routes, cand, hegemon_id);
            let mut outside_flank_threat: i64 = 0;
            for other in eval.power_by_polity.keys() {
                if other == cand || other == hegemon_id || coalition_s.contains(other) {
                    continue;
                }
                if min_border_hops(world, routes, cand, other).is_some_and(|h| h <= 2) {
                    outside_flank_threat +=
                        compute_walt_threat_bp(world, eval, routes, cand, other) / 2;
                }
            }
            // A peripheral state defects from S only if outside flank peril exceeds 2x Hegemon threat.
            if outside_flank_threat > threat_h.saturating_mul(2) + 1_200 {
                to_remove = Some(cand.clone());
                break;
            }
        }
        if let Some(rem) = to_remove {
            coalition_s.remove(&rem);
        } else {
            break;
        }
    }

    let sum_s_power: i128 = coalition_s
        .iter()
        .filter_map(|s| eval.power_by_polity.get(s))
        .map(|p| p.total_power as i128)
        .sum();
    let threshold_power: i128 =
        ((p_h as i128) * (B2_COALITION_CONTAINMENT_RATIO_BP as i128)) / 10_000;
    let ready = coalition_s.len() >= 2
        && (sum_s_power >= threshold_power || (hegemon_already_at_war && sum_s_power * 10_000 >= (p_h as i128) * 5_500));

    (coalition_s, ready)
}

/// Powell War-Bargaining Expected Net Surplus $U_{\text{war}}(i \to j)$ in basis points:
/// $$U_{\text{war}}(i \to j) = p_{ij}^{\text{win}} \cdot V_{\text{border}}(j) / 10\,000 - C_{\text{fatigue}}(i) - R_{\text{flank}}(i, j) - \Pi_{\text{Hegemon}}(i, j) - \Pi_{\text{Swarm}}(i, j)$$
pub fn compute_war_bargaining_surplus_bp(
    world: &WorldV2,
    eval: &GeopoliticalSystemEvaluation,
    routes: &SovereignRouteTable,
    attacker_id: &str,
    target_id: &str,
) -> i64 {
    if attacker_id == target_id {
        return -50_000;
    }
    if is_crisis_polity(world, target_id) {
        return 15_000;
    }

    let own_ship_pwr = observable_polity_warship_power(world, attacker_id);
    let own_comp_pwr = eval
        .power_by_polity
        .get(attacker_id)
        .map(|p| p.total_power)
        .unwrap_or(own_ship_pwr)
        .max(1);
    let raw_target_ship_pwr = observable_polity_warship_power(world, target_id);
    let raw_target_comp_pwr = eval
        .power_by_polity
        .get(target_id)
        .map(|p| p.total_power)
        .unwrap_or(raw_target_ship_pwr)
        .max(1);

    // Blend live warship power (70%) + industrial/slipway sustainment (30%)
    let mut eff_att_pwr: i128 =
        (own_ship_pwr as i128 * 7 + own_comp_pwr as i128 * 3) / 10;
    // Add 55% of allied co-belligerent power if containing Hegemon or target already fighting others!
    let is_containing_hegemon = eval.hegemon_polity_id.as_deref() == Some(target_id)
        && eval.b2_balancing_coalition.contains(attacker_id)
        && eval.b2_coalition_ready_to_contain;
    if is_containing_hegemon {
        for ally in &eval.b2_balancing_coalition {
            if ally != attacker_id {
                let ap = eval
                    .power_by_polity
                    .get(ally)
                    .map(|p| p.total_power)
                    .unwrap_or(0);
                eff_att_pwr += (ap as i128 * 55) / 100;
            }
        }
    }

    // Discount target's effective power when distracted by other active wars or internal revolt!
    let target_other_wars = world
        .polities
        .get(target_id)
        .map(|tp| {
            tp.diplomacy
                .iter()
                .filter(|(oid, d)| {
                    oid.as_str() != attacker_id && matches!(d, DiplomaticState::War { .. })
                })
                .count()
        })
        .unwrap_or(0) as i128;
    let target_has_revolt = world
        .governance
        .houses
        .values()
        .any(|h| h.polity_id == target_id && h.stance == HouseStance::Revolting)
        || world
            .governance
            .regime_book
            .active_civil_wars
            .values()
            .any(|cw| cw.parent_polity_id == target_id);
    let distraction_discount_bp: i128 = (10_000
        - target_other_wars * 2_200
        - if target_has_revolt { 2_400 } else { 0 })
    .clamp(3_500, 10_000);
    let base_def_pwr: i128 =
        (raw_target_ship_pwr.max(80_000) as i128 * 7 + raw_target_comp_pwr as i128 * 3) / 10;
    let eff_def_pwr = ((base_def_pwr * distraction_discount_bp) / 10_000).max(1);

    let p_win_bp = ((eff_att_pwr * 10_000) / (eff_att_pwr + eff_def_pwr).max(1)).clamp(0, 10_000) as i64;

    // Border & strategic prize value V_border(j):
    let mut border_planets: i64 = 0;
    let mut border_chokepoints: i64 = 0;
    for sys in world.galaxy.systems.values() {
        if sys.owner_polity.as_deref() != Some(target_id) {
            continue;
        }
        let near_att = sys.neighbors.iter().any(|nb| {
            world
                .galaxy
                .systems
                .get(nb)
                .is_some_and(|ns| ns.owner_polity.as_deref() == Some(attacker_id))
        });
        if near_att {
            if sys.is_chokepoint {
                border_chokepoints += 1;
            }
            border_planets += sys
                .planet_ids
                .iter()
                .filter(|pid| {
                    world
                        .galaxy
                        .planets
                        .get(*pid)
                        .is_some_and(|pl| pl.habitable || pl.stage == ColonizationStage::Operational)
                })
                .count() as i64;
        }
    }
    let hops = min_border_hops(world, routes, attacker_id, target_id).unwrap_or(12);
    let dist_drag = (hops.saturating_sub(1) as i64) * 260;
    let containment_bonus = if is_containing_hegemon { 3_800 } else { 0 };
    // Once open neutral frontier adjacent to `attacker_id` closes (`!has_open_frontier`),
    // expansion becomes zero-sum across sovereign borders (`+1_650 bp` prize urgency).
    let has_open_frontier = world.galaxy.systems.values().any(|s| {
        s.owner_polity.is_none()
            && s.neighbors.iter().any(|nb| {
                world
                    .galaxy
                    .systems
                    .get(nb)
                    .is_some_and(|ns| ns.owner_polity.as_deref() == Some(attacker_id))
            })
    });
    let closed_frontier_drive_bp = if has_open_frontier { 0 } else { 1_650 };
    let v_border_bp = (3_200
        + (border_planets * 750 + border_chokepoints * 450).min(3_200)
        + containment_bonus
        + closed_frontier_drive_bp
        - dist_drag)
        .max(800);

    // Domestic war-fatigue & fiscal cost C_fatigue(i) above peacetime Stationary-Bandit baseline (~2,800 bp):
    let rep = policy::report(world, attacker_id);
    let max_fat = rep
        .state
        .planets
        .values()
        .map(|p| p.fatigue_bp)
        .max()
        .unwrap_or(0);
    let treasury = world.ledger.balance(&AccountId::Polity(attacker_id.to_string()));
    let low_cash_pen = if treasury < Milli::from_int(700) {
        950
    } else {
        0
    };
    let excess_fat = (max_fat - 2_800).max(0);
    let c_fatigue_bp = 1_100 + (excess_fat * 55) / 100 + low_cash_pen;

    // Opportunistic 3rd-party exposed flank risk R_flank(i, j): dominated by the strongest
    // non-pact neighbor plus 12% of secondary flank (preventing 7-civ ring over-summation).
    let mut flank_threats: Vec<i64> = Vec::new();
    for other_id in eval.power_by_polity.keys() {
        if other_id == attacker_id || other_id == target_id {
            continue;
        }
        // Coalition allies do not backstab during active anti-hegemon containment!
        if is_containing_hegemon && eval.b2_balancing_coalition.contains(other_id) {
            continue;
        }
        let rel = world
            .polities
            .get(attacker_id)
            .and_then(|p| p.diplomacy.get(other_id))
            .copied()
            .unwrap_or(DiplomaticState::Peace);
        if matches!(rel, DiplomaticState::TradePact) || in_unexpired_truce(world, attacker_id, other_id) {
            continue;
        }
        let other_busy = world.polities.get(other_id).is_some_and(|op| {
            op.diplomacy
                .values()
                .any(|d| matches!(d, DiplomaticState::War { .. }))
        });
        if other_busy {
            continue;
        }
        if min_border_hops(world, routes, attacker_id, other_id).is_some_and(|h| h <= 3) {
            let t_m = compute_walt_threat_bp(world, eval, routes, attacker_id, other_id);
            flank_threats.push(t_m);
        }
    }
    flank_threats.sort_unstable_by(|a, b| b.cmp(a));
    let r_flank_bp: i64 = flank_threats.first().copied().unwrap_or(0) * 30 / 100
        + flank_threats.get(1).copied().unwrap_or(0) * 12 / 100;

    // Hegemon Relative-Gain Penalty (-lambda_BoP * PowerShare_H) for non-hegemons fighting each other!
    let hegemon_penalty_bp = match &eval.hegemon_polity_id {
        Some(hid) if attacker_id != hid && target_id != hid => {
            let share_h = eval
                .power_by_polity
                .get(hid)
                .map(|p| p.power_share_bp)
                .unwrap_or(HEGEMON_POWER_SHARE_THRESHOLD_BP);
            ((18_500i128 * share_h as i128) / 10_000) as i64
        }
        _ => 0,
    };

    // Existential Bio-Swarm Survival Penalty against inter-human war!
    let t_swarm = eval
        .swarm_threat_bp_by_polity
        .get(attacker_id)
        .copied()
        .unwrap_or(0);
    let swarm_penalty_bp = if t_swarm >= SWARM_MULTIPOLAR_CEILING_BP {
        t_swarm.saturating_mul(3)
    } else {
        0
    };

    let expected_prize = ((p_win_bp as i128 * v_border_bp as i128) / 10_000) as i64;
    expected_prize - c_fatigue_bp - r_flank_bp - hegemon_penalty_bp - swarm_penalty_bp
}

// ============================= 1B. Frontier Expansion Mode Optimizer =============================

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrontierSettlementChoice {
    pub system_id: String,
    pub planet_id: String,
    /// `"direct_rule"` | `"appointed_gov"` | `"feudal_fief"`
    pub mode: String,
    pub expected_net_sovereign_36m: Milli,
    pub candidate_id: Option<String>,
    pub local_retention_bp: Option<u16>,
    pub house_id: Option<String>,
    pub due_bp: Option<u16>,
}

/// Compare 36-month net expected Crown revenue across `"direct_rule"`, `"appointed_gov"`, and
/// `"feudal_fief"` for settling a surveyed habitable planet (`§2.1` Equilibrium 1).
///
/// Strictly `vtruth`-isolated: reads `GovCandidate::ability_bp` and `expected_salary` ONLY
/// (NEVER `GovCandidate::greed_bp`!).
pub fn choose_optimal_frontier_settlement(
    world: &WorldV2,
    polity: &PolityState,
    routes: &SovereignRouteTable,
    spendable: Milli,
) -> Option<FrontierSettlementChoice> {
    choose_optimal_frontier_settlement_with_bias(
        world,
        polity,
        routes,
        spendable,
        crate::v2::ai::V2AiWeights::default().gov_vs_fief_bias_bp,
    )
}

pub fn choose_optimal_frontier_settlement_with_bias(
    world: &WorldV2,
    polity: &PolityState,
    routes: &SovereignRouteTable,
    spendable: Milli,
    gov_vs_fief_bias_bp: i64,
) -> Option<FrontierSettlementChoice> {
    let regime = polity_regime(world, &polity.id);
    let domain_stats = compute_polity_domain_stats(world, &polity.id);
    let owned_houses_count = world
        .governance
        .houses
        .values()
        .filter(|h| h.polity_id == polity.id)
        .count();

    // Collect candidate surveyed habitable planets (in owned systems or adjacent surveyed neutral systems).
    let mut target_planets: Vec<(u8, u32, String, String, bool)> = Vec::new();
    for pl in world.galaxy.planets.values() {
        if !pl.habitable
            || pl.owner_polity.is_some()
            || !matches!(
                pl.stage,
                ColonizationStage::Claimed | ColonizationStage::Unexplored
            )
        {
            continue;
        }
        let Some(sys) = world.galaxy.systems.get(&pl.system_id) else {
            continue;
        };
        let is_owned = sys.owner_polity.as_deref() == Some(polity.id.as_str())
            && sys.occupied_by.is_none();
        let is_adj_surveyed_neutral = sys.owner_polity.is_none()
            && sys.surveyed_by.contains(&polity.id)
            && sys.neighbors.iter().any(|nbr| {
                world.galaxy.systems.get(nbr).is_some_and(|ns| {
                    ns.owner_polity.as_deref() == Some(polity.id.as_str())
                        && ns.occupied_by.is_none()
                })
            });
        if !is_owned && !is_adj_surveyed_neutral {
            continue;
        }
        let hops = routes
            .hops(&polity.capital_system_id, &sys.id)
            .map_or(1, |h| h as u32);
        let prio = if is_owned { 0u8 } else { 1u8 };
        target_planets.push((prio, hops, pl.id.clone(), sys.id.clone(), is_owned));
    }
    target_planets.sort();

    let existing_direct_gross: Milli = world
        .governance
        .planets
        .iter()
        .filter(|(pid, r)| {
            matches!(r.governance, PlanetGovernance::DirectRule)
                && world
                    .galaxy
                    .planets
                    .get(*pid)
                    .is_some_and(|p| p.owner_polity.as_deref() == Some(polity.id.as_str()))
        })
        .fold(Milli::ZERO, |acc, (_, r)| acc + r.last_tax_gross.max(Milli::from_int(80)));

    // Sort candidates strictly by observable `ability_bp` desc, `expected_salary` asc, `id` asc (NEVER `greed_bp`!),
    // then deterministically rotate by polity ID so 7 parallel AI polities do not all collide on `candidates[0]`!
    let mut best_gov_cand: Vec<&crate::v2::types::GovCandidate> =
        world.governance.candidates.iter().collect();
    best_gov_cand.sort_by(|a, b| {
        b.ability_bp
            .cmp(&a.ability_bp)
            .then_with(|| a.expected_salary.cmp(&b.expected_salary))
            .then_with(|| a.id.cmp(&b.id))
    });
    if best_gov_cand.len() > 1 {
        let mut ph: usize = 0x811c_9dc5;
        for &b in polity.id.as_bytes() {
            ph ^= usize::from(b);
            ph = ph.wrapping_mul(0x0100_0193);
        }
        let rot = ph % best_gov_cand.len();
        best_gov_cand.rotate_left(rot);
    }

    let gov_bias_bp = gov_vs_fief_bias_bp.max(0);

    for (_prio, hops, pid, sys_id, is_owned) in target_planets {
        let claim_cost = if is_owned {
            Milli::ZERO
        } else {
            Milli::from_int(150)
        };
        let reclamation_cost = Milli::from_int(PLANET_RECLAMATION_COST_TRADE);
        let freight_cost = initial_colony_freight_cost(hops);
        let crown_outlay = claim_cost + reclamation_cost + freight_cost;

        // Baseline monthly gross tax potential of a newly operational colony (~95 Cr/month)
        // evaluated over a 72-month (6-year operational) Stationary-Bandit discounting horizon.
        let base_monthly_gross = Milli::from_int(95);
        let op_months: i64 = 72;

        let due_bp: u16 = DEFAULT_NEW_FIEF_DUE_BP; // 3_000 bp (30% tribute + zero grievance)
        let charter_fee = compute_feudal_charter_fee(claim_cost, due_bp);
        let required_startup = charter_fee + reclamation_cost + freight_cost;
        let funded_legacy_family: Option<String> = if regime == RegimeKind::FeudalEmpire
            && owned_houses_count < 6
            && polity.id == world.player_polity_id
        {
            world
                .ledger
                .exchange
                .families
                .keys()
                .filter(|fid| !crate::v2::voyagers::has_committed_voyage_charter(world, fid))
                .filter_map(|fid| {
                    let bal = world.ledger.balance(&AccountId::NobleHouse(fid.clone()));
                    if bal >= required_startup {
                        Some((bal, fid.clone()))
                    } else {
                        None
                    }
                })
                .max_by(|a, b| a.0.cmp(&b.0).then_with(|| b.1.cmp(&a.1)))
                .map(|(_, fid)| fid)
        } else {
            None
        };

        let mut best_mode: Option<FrontierSettlementChoice> = None;

        // Option 1: `"direct_rule"` (100% Crown tax share, zero noble alienation when within direct_limit)
        if spendable >= crown_outlay {
            let direct_eff_bp = (10_000i64 - (hops as i64) * 1_450).clamp(2_200, 10_000);
            let over_domain_after = domain_stats.direct_used >= domain_stats.direct_limit;
            let over_pen = if over_domain_after {
                let tax_drag = existing_direct_gross
                    .mul_bp_floor(i64::from(world.rules_cfg.over_domain_tax_pen_bp.max(0)));
                let admin_drag = Milli::from_int(110);
                Milli((tax_drag + admin_drag).raw().saturating_mul(op_months))
            } else {
                Milli::ZERO
            };
            let monthly_net =
                base_monthly_gross.mul_bp_floor(direct_eff_bp) - Milli::from_int(18 + hops as i64 * 4);
            let net_horizon =
                Milli(monthly_net.raw().saturating_mul(op_months)) - crown_outlay - over_pen;
            best_mode = Some(FrontierSettlementChoice {
                system_id: sys_id.clone(),
                planet_id: pid.clone(),
                mode: "direct_rule".to_string(),
                expected_net_sovereign_36m: net_horizon,
                candidate_id: None,
                local_retention_bp: None,
                house_id: None,
                due_bp: None,
            });
        }

        // Option 2: `"appointed_gov"`
        if let Some(cand) = best_gov_cand.first() {
            let salary_reserve = Milli(cand.expected_salary.raw().saturating_mul(6));
            if spendable >= crown_outlay + salary_reserve {
                let retention_bp: u16 = if hops >= 3 { 3_500 } else { 2_500 };
                // Higher retention accelerates local district/firm growth (+18%..+30% tax base),
                // and governor ability buffers distance decay!
                let ability_eff_bp =
                    (6_500i64 + i64::from(cand.ability_bp) / 3 - (hops as i64) * 350)
                        .clamp(4_500, 9_600);
                let growth_mult_bp = 10_000i64 + (i64::from(retention_bp) * 45) / 100;
                let grown_gross = base_monthly_gross
                    .mul_bp_floor(growth_mult_bp)
                    .mul_bp_floor(ability_eff_bp);
                let remitted = grown_gross.mul_bp_floor(10_000 - i64::from(retention_bp))
                    - cand.expected_salary;
                // Sovereign centralization & revocable Crown asset ownership bonus on inner/mid-ring
                // worlds (`hops <= 3`) once direct domain is filled, >= 1 noble house exists, and
                // Crown cash comfortably covers startup + salary reserve + 450 Cr buffer.
                let centralization_bonus = if hops <= 3
                    && domain_stats.direct_used >= domain_stats.direct_limit
                    && owned_houses_count >= 1
                    && funded_legacy_family.is_none()
                    && gov_bias_bp > 0
                    && spendable >= crown_outlay + salary_reserve + Milli::from_int(450)
                {
                    let revocable_asset_val = crown_outlay.mul_bp_floor(5_500);
                    let local_admin_reinvest_val = Milli(
                        grown_gross
                            .mul_bp_floor((i64::from(retention_bp) * gov_bias_bp) / 3_600)
                            .raw()
                            .saturating_mul(op_months),
                    );
                    let tax_growth_bias = Milli(
                        base_monthly_gross
                            .mul_bp_floor(gov_bias_bp)
                            .raw()
                            .saturating_mul(op_months),
                    );
                    revocable_asset_val + local_admin_reinvest_val + tax_growth_bias
                } else {
                    Milli::ZERO
                };
                let net_horizon = Milli(remitted.raw().saturating_mul(op_months)) - crown_outlay
                    + centralization_bonus;
                let replace = best_mode
                    .as_ref()
                    .is_none_or(|b| net_horizon > b.expected_net_sovereign_36m);
                if replace {
                    best_mode = Some(FrontierSettlementChoice {
                        system_id: sys_id.clone(),
                        planet_id: pid.clone(),
                        mode: "appointed_gov".to_string(),
                        expected_net_sovereign_36m: net_horizon,
                        candidate_id: Some(cand.id.clone()),
                        local_retention_bp: Some(retention_bp),
                        house_id: None,
                        due_bp: None,
                    });
                }
            }
        }

        // Option 3: `"feudal_fief"` (strictly under `FeudalEmpire`; prohibited under `ParliamentaryRepublic`!)
        if regime == RegimeKind::FeudalEmpire && owned_houses_count < 6 {
            let can_seed_new_house = world.clock.month_index() >= 6
                && domain_stats.direct_used >= domain_stats.direct_limit
                && (owned_houses_count < 3 || spendable < crown_outlay + Milli::from_int(150))
                && if polity.id == world.player_polity_id {
                    world.ledger.exchange.families.is_empty()
                } else {
                    true
                }
                && {
                    let min_charter =
                        Milli::from_int(1_500).max(required_startup + Milli::from_int(350));
                    world
                        .ledger
                        .balance(&AccountId::Households(polity.id.clone()))
                        >= min_charter + Milli::from_int(800)
                };

            if funded_legacy_family.is_some() || can_seed_new_house {
                // Noble pays `0 Cr` from Crown treasury AND remits `+charter_fee` upfront into Crown treasury,
                // plus 92% local tax efficiency * `due_bp` tribute + private retinue defense value
                // minus hereditary autonomy agency drag; Liquidity bonus ONLY when Crown treasury is tight
                // (`spendable < crown_outlay + 600 Cr`) or relocating an unlanded capital family!
                let fief_monthly_tribute = base_monthly_gross
                    .mul_bp_floor(11_500)
                    .mul_bp_floor(9_200)
                    .mul_bp_floor(i64::from(due_bp));
                let retinue_minus_agency =
                    Milli::from_int(10 * (hops.min(5) as i64) - 8);
                let liquidity_bonus = if funded_legacy_family.is_some()
                    && domain_stats.direct_used >= domain_stats.direct_limit
                    && owned_houses_count < 4
                {
                    Milli::from_int(1_550)
                } else if funded_legacy_family.is_some()
                    || spendable < crown_outlay + Milli::from_int(600)
                {
                    Milli::from_int(650)
                } else {
                    Milli::ZERO
                };
                let net_horizon = charter_fee
                    + liquidity_bonus
                    + Milli(
                        (fief_monthly_tribute + retinue_minus_agency)
                            .raw()
                            .saturating_mul(op_months),
                    );
                let replace = best_mode
                    .as_ref()
                    .is_none_or(|b| net_horizon > b.expected_net_sovereign_36m);
                if replace {
                    best_mode = Some(FrontierSettlementChoice {
                        system_id: sys_id,
                        planet_id: pid,
                        mode: "feudal_fief".to_string(),
                        expected_net_sovereign_36m: net_horizon,
                        candidate_id: None,
                        local_retention_bp: None,
                        house_id: funded_legacy_family,
                        due_bp: Some(due_bp),
                    });
                }
            }
        }

        if let Some(choice) = best_mode {
            return Some(choice);
        }
    }

    None
}

// ============================= 1C. Geopolitical Diplomacy & Expeditionary Routing =============================

pub fn has_unconsumed_parliament_mandate(
    world: &WorldV2,
    polity_id: &str,
    bill_kind: &str,
    target_id: Option<&str>,
    min_param_bp: Option<u16>,
) -> bool {
    let now_day = world.clock.day;
    let Some(st) = world.governance.regime_book.polities.get(polity_id) else {
        return false;
    };
    st.parliament.approved_mandates.iter().any(|m| {
        !m.consumed
            && m.expires_day >= now_day
            && m.bill_kind == bill_kind
            && target_id.is_none_or(|req| m.target_id.as_deref() == Some(req))
            && min_param_bp.is_none_or(|req_bp| m.param_bp.is_none_or(|gbp| gbp >= req_bp))
    })
}

pub fn has_open_parliament_bill(
    world: &WorldV2,
    polity_id: &str,
    bill_kind: &str,
    target_id: Option<&str>,
) -> bool {
    let now_day = world.clock.day;
    let Some(st) = world.governance.regime_book.polities.get(polity_id) else {
        return false;
    };
    st.parliament.active_bills.iter().any(|b| {
        b.status == ParliamentBillStatus::OpenForVote
            && b.expires_day >= now_day
            && b.bill_kind == bill_kind
            && target_id.is_none_or(|req| b.target_id.as_deref() == Some(req))
    })
}

/// Emit `SetDiplomacy` (`declare_war`, `offer_peace`, `trade_pact`), `SetWarGoal`, `ProposeCharter`,
/// and (when `ParliamentaryRepublic`) war-mandate `ProposeParliamentBill` commands for `polity`.
pub fn plan_geopolitical_diplomacy_and_charter(
    world: &WorldV2,
    polity: &PolityState,
    eval: &GeopoliticalSystemEvaluation,
    routes: &SovereignRouteTable,
    aggr_bp: u32,
    war_strength_ratio_bp: u32,
) -> Vec<(Seat, SeatCommand)> {
    let mut cmds = Vec::new();
    if polity.defeated
        || is_crisis_polity(world, &polity.id)
        || crate::v2::wild_factions::is_wild_faction_polity(&polity.id)
    {
        return cmds;
    }
    let seat = Seat::Lord {
        polity_id: polity.id.clone(),
    };
    let regime = polity_regime(world, &polity.id);
    let eq = classify_polity_equilibrium(eval, &polity.id);
    let now_month = world.clock.month_index();
    let own_power = observable_polity_warship_power(world, &polity.id);
    let war_support_bp = policy::support_bp(world, &polity.id);
    let homeland_threatened = policy::homeland_threatened(world, &polity.id);
    let pol_report = policy::report(world, &polity.id);
    let max_fatigue = pol_report
        .state
        .planets
        .values()
        .map(|p| p.fatigue_bp)
        .max()
        .unwrap_or(0);

    // Respond to pending Corp-proposed charter if favorable or during Swarm emergency.
    if polity.id == world.player_polity_id {
        if let Some(ref prop) = world.charter.pending_proposal {
            if matches!(prop.proposer, Seat::Corp { .. }) {
                let crisis_arms = eq == GeopoliticalEquilibrium::PanGalacticAntiSwarmFront
                    && prop.arms_export
                    && prop.corp_tax_bp >= 800;
                let fair_peacetime = prop.corp_tax_bp >= 1_500
                    && prop.profit_share_bp >= 1_200
                    && prop.reserved_labor_bp <= 3_500;
                cmds.push((
                    seat.clone(),
                    SeatCommand::RespondCharterProposal {
                        accept: crisis_arms || fair_peacetime,
                    },
                ));
            }
        }
    }

    // Equilibrium 3: Pan-Galactic Anti-Swarm Defense Front (`T_Swarm >= 2_200 bp`)!
    if eq == GeopoliticalEquilibrium::PanGalacticAntiSwarmFront {
        // 1. Ensure active war state with crisis polity if somehow still at Peace.
        for (cid, cpol) in &world.polities {
            if !cpol.defeated && is_crisis_polity(world, cid) {
                let dip = polity
                    .diplomacy
                    .get(cid)
                    .copied()
                    .unwrap_or(DiplomaticState::Peace);
                if !matches!(dip, DiplomaticState::War { .. }) && !in_unexpired_truce(world, &polity.id, cid) {
                    if regime == RegimeKind::ParliamentaryRepublic {
                        if has_unconsumed_parliament_mandate(world, &polity.id, "declare_war", Some(cid), None) {
                            cmds.push((
                                seat.clone(),
                                SeatCommand::SetDiplomacy {
                                    target_polity: cid.clone(),
                                    action: "declare_war".into(),
                                },
                            ));
                        } else if !has_open_parliament_bill(world, &polity.id, "declare_war", Some(cid)) {
                            cmds.push((
                                seat.clone(),
                                SeatCommand::ProposeParliamentBill {
                                    bill_kind: "declare_war".into(),
                                    target_id: Some(cid.clone()),
                                    param_bp: None,
                                },
                            ));
                        }
                    } else {
                        cmds.push((
                            seat.clone(),
                            SeatCommand::SetDiplomacy {
                                target_polity: cid.clone(),
                                action: "declare_war".into(),
                            },
                        ));
                    }
                }
            }
        }

        // 2. Immediately cease all inter-human wars (`offer_peace`) and open `trade_pact`s across surviving civilizations!
        for (other_id, other_pol) in &world.polities {
            if *other_id == polity.id
                || other_pol.defeated
                || is_crisis_polity(world, other_id)
                || crate::v2::wild_factions::is_wild_faction_polity(other_id)
                || is_internal_civil_war_pair(world, &polity.id, other_id)
            {
                continue;
            }
            let dip = polity
                .diplomacy
                .get(other_id)
                .copied()
                .unwrap_or(DiplomaticState::Peace);
            if matches!(dip, DiplomaticState::War { .. }) {
                cmds.push((
                    seat.clone(),
                    SeatCommand::SetDiplomacy {
                        target_polity: other_id.clone(),
                        action: "offer_peace".into(),
                    },
                ));
            }
            if !matches!(dip, DiplomaticState::TradePact)
                && polity_has_diplomatic_contact(world, &polity.id, other_id)
            {
                cmds.push((
                    seat.clone(),
                    SeatCommand::SetDiplomacy {
                        target_polity: other_id.clone(),
                        action: "trade_pact".into(),
                    },
                ));
            }
        }

        // 3. Open cross-border arms export charter (`ProposeCharter { arms_export: true, .. }`)
        //    with Corp-acceptable terms (`corp_tax_bp <= 3_000, profit_share_bp <= 2_500, reserved_labor_bp >= 1_500`).
        if !world.charter.arms_export && world.charter.pending_proposal.is_none() {
            cmds.push((
                seat,
                SeatCommand::ProposeCharter {
                    corp_tax_bp: world.charter.corp_tax_bp.clamp(1_000, 2_500),
                    profit_share_bp: world.charter.profit_share_bp.clamp(1_000, 2_000),
                    audit_right: world.charter.audit_right,
                    reserved_labor_bp: world.charter.reserved_labor_bp.clamp(1_500, 3_500),
                    arms_export: true,
                },
            ));
        }
        return cmds;
    }

    // Equilibrium 2: Anti-Hegemon Balancing Coalition (`PowerShare_H >= threshold` & `T_Swarm < 2_200 bp`)!
    if eq == GeopoliticalEquilibrium::AntiHegemonBalancingCoalition {
        if let Some(ref hid) = eval.hegemon_polity_id {
            if polity.id != *hid {
                // 1) Non-hegemons apply heavy Hegemon Relative-Gain Penalty to fighting each other:
                //    offer bilateral peace on all inter-minor wars & sign `trade_pact`s!
                for (other_id, other_pol) in &world.polities {
                    if *other_id == polity.id
                        || *other_id == *hid
                        || other_pol.defeated
                        || is_crisis_polity(world, other_id)
                        || crate::v2::wild_factions::is_wild_faction_polity(other_id)
                        || is_internal_civil_war_pair(world, &polity.id, other_id)
                    {
                        continue;
                    }
                    let dip = polity
                        .diplomacy
                        .get(other_id)
                        .copied()
                        .unwrap_or(DiplomaticState::Peace);
                    if matches!(dip, DiplomaticState::War { .. }) {
                        cmds.push((
                            seat.clone(),
                            SeatCommand::SetDiplomacy {
                                target_polity: other_id.clone(),
                                action: "offer_peace".into(),
                            },
                        ));
                    }
                    if !matches!(dip, DiplomaticState::TradePact)
                        && polity_has_diplomatic_contact(world, &polity.id, other_id)
                    {
                        cmds.push((
                            seat.clone(),
                            SeatCommand::SetDiplomacy {
                                target_polity: other_id.clone(),
                                action: "trade_pact".into(),
                            },
                        ));
                    }
                }

                // 2) `socialsim B2` Stable-Set Containment War Declaration against Hegemon `H`!
                let dip_h = polity
                    .diplomacy
                    .get(hid)
                    .copied()
                    .unwrap_or(DiplomaticState::Peace);
                if eval.b2_coalition_ready_to_contain
                    && eval.b2_balancing_coalition.contains(&polity.id)
                    && !matches!(dip_h, DiplomaticState::War { .. })
                    && !in_unexpired_truce(world, &polity.id, hid)
                {
                    if regime == RegimeKind::ParliamentaryRepublic {
                        if has_unconsumed_parliament_mandate(
                            world,
                            &polity.id,
                            "declare_war",
                            Some(hid),
                            None,
                        ) {
                            cmds.push((
                                seat.clone(),
                                SeatCommand::SetDiplomacy {
                                    target_polity: hid.clone(),
                                    action: "declare_war".into(),
                                },
                            ));
                        } else if !has_open_parliament_bill(
                            world,
                            &polity.id,
                            "declare_war",
                            Some(hid),
                        ) {
                            cmds.push((
                                seat.clone(),
                                SeatCommand::ProposeParliamentBill {
                                    bill_kind: "declare_war".into(),
                                    target_id: Some(hid.clone()),
                                    param_bp: None,
                                },
                            ));
                        }
                    } else {
                        cmds.push((
                            seat.clone(),
                            SeatCommand::SetDiplomacy {
                                target_polity: hid.clone(),
                                action: "declare_war".into(),
                            },
                        ));
                    }
                } else if let DiplomaticState::War { war_score_bp } = dip_h {
                    // Manage active war against Hegemon (upgrade war goal if counter-invading, or peace on extreme collapse).
                    maybe_push_active_war_goal_or_peace(
                        world,
                        polity,
                        hid,
                        war_score_bp,
                        own_power,
                        war_support_bp,
                        homeland_threatened,
                        max_fatigue,
                        &seat,
                        &mut cmds,
                    );
                }
                return cmds;
            }
        }
    }

    // Equilibrium 1 (or Hegemon's own perspective): Multipolar Predatory Expansion & War Bargaining!
    let at_war_human = polity.diplomacy.iter().any(|(oid, d)| {
        matches!(d, DiplomaticState::War { .. })
            && !is_crisis_polity(world, oid)
            && !crate::v2::wild_factions::is_wild_faction_polity(oid)
    });

    // First handle ongoing wars (`SetWarGoal` counter-offensive upgrade & `offer_peace` exit conditions).
    for (other_id, other_pol) in &world.polities {
        if *other_id == polity.id
            || other_pol.defeated
            || is_crisis_polity(world, other_id)
            || crate::v2::wild_factions::is_wild_faction_polity(other_id)
        {
            continue;
        }
        if let Some(DiplomaticState::War { war_score_bp }) = polity.diplomacy.get(other_id).copied()
        {
            maybe_push_active_war_goal_or_peace(
                world,
                polity,
                other_id,
                war_score_bp,
                own_power,
                war_support_bp,
                homeland_threatened,
                max_fatigue,
                &seat,
                &mut cmds,
            );
        }
    }

    // Next evaluate Powell war bargaining U_war(i -> j) across reachable peacetime targets (past Year-1 grace).
    if !at_war_human && now_month >= 12 && max_fatigue < 4_600 {
        let has_open_frontier = world.galaxy.systems.values().any(|s| {
            s.owner_polity.is_none()
                && s.neighbors.iter().any(|nb| {
                    world
                        .galaxy
                        .systems
                        .get(nb)
                        .is_some_and(|ns| ns.owner_polity.as_deref() == Some(polity.id.as_str()))
                })
        });
        let mut best_war_target: Option<(i64, String)> = None;
        for (other_id, other_pol) in &world.polities {
            if *other_id == polity.id
                || other_pol.defeated
                || is_crisis_polity(world, other_id)
                || crate::v2::wild_factions::is_wild_faction_polity(other_id)
            {
                continue;
            }
            let dip = polity
                .diplomacy
                .get(other_id)
                .copied()
                .unwrap_or(DiplomaticState::Peace);
            if matches!(dip, DiplomaticState::War { .. })
                || in_unexpired_truce(world, &polity.id, other_id)
            {
                continue;
            }
            let Some(hops) = min_border_hops(world, routes, &polity.id, other_id) else {
                continue;
            };
            if hops > 6 {
                continue;
            }

            let u_war_bp =
                compute_war_bargaining_surplus_bp(world, eval, routes, &polity.id, other_id);
            let target_power = observable_polity_warship_power(world, other_id).max(80_000);
            let target_has_revolt = world
                .governance
                .houses
                .values()
                .any(|h| h.polity_id == *other_id && h.stance == HouseStance::Revolting)
                || world
                    .governance
                    .regime_book
                    .active_civil_wars
                    .values()
                    .any(|cw| cw.parent_polity_id == *other_id);
            let target_distracted = other_pol
                .diplomacy
                .values()
                .any(|d| matches!(d, DiplomaticState::War { .. }));
            let mut strength_thresh_bp = ((war_strength_ratio_bp as i128) * 10_000)
                / (aggr_bp.max(1_000) as i128);
            if !has_open_frontier {
                strength_thresh_bp = (strength_thresh_bp * 8_800) / 10_000;
            }
            if target_has_revolt || target_distracted {
                strength_thresh_bp = (strength_thresh_bp * 7_800) / 10_000;
            }
            let fleet_ready = own_power >= 400_000
                && (now_month >= 26 || !has_open_frontier)
                && (own_power as i128) * 10_000 >= (target_power as i128) * strength_thresh_bp;
            // Allow breaking a stale non-crisis peacetime `TradePact` (e.g. post-Swarm re-fracturing!)
            // when predatory/revanchist bargaining surplus is strongly positive (`u_war_bp >= 750`).
            let pact_allows_war =
                !matches!(dip, DiplomaticState::TradePact) || (!has_open_frontier && u_war_bp >= 750);

            if u_war_bp > 0
                && war_support_bp >= MULTIPOLAR_WAR_SUPPORT_FLOOR_BP
                && fleet_ready
                && pact_allows_war
            {
                let replace = best_war_target
                    .as_ref()
                    .is_none_or(|(bs, bid)| u_war_bp > *bs || (u_war_bp == *bs && *other_id < *bid));
                if replace {
                    best_war_target = Some((u_war_bp, other_id.clone()));
                }
            } else if matches!(dip, DiplomaticState::Peace)
                && (target_power as i128) * 10_000 > (own_power.max(1) as i128) * 14_500
                && now_month % 6 == 0
                && polity_has_diplomatic_contact(world, &polity.id, other_id)
            {
                cmds.push((
                    seat.clone(),
                    SeatCommand::SetDiplomacy {
                        target_polity: other_id.clone(),
                        action: "trade_pact".into(),
                    },
                ));
            }
        }

        if let Some((_best_u, target_id)) = best_war_target {
            if regime == RegimeKind::ParliamentaryRepublic {
                if has_unconsumed_parliament_mandate(
                    world,
                    &polity.id,
                    "declare_war",
                    Some(&target_id),
                    None,
                ) {
                    cmds.push((
                        seat,
                        SeatCommand::SetDiplomacy {
                            target_polity: target_id,
                            action: "declare_war".into(),
                        },
                    ));
                } else if !has_open_parliament_bill(
                    world,
                    &polity.id,
                    "declare_war",
                    Some(&target_id),
                ) {
                    cmds.push((
                        seat,
                        SeatCommand::ProposeParliamentBill {
                            bill_kind: "declare_war".into(),
                            target_id: Some(target_id),
                            param_bp: None,
                        },
                    ));
                }
            } else {
                cmds.push((
                    seat,
                    SeatCommand::SetDiplomacy {
                        target_polity: target_id,
                        action: "declare_war".into(),
                    },
                ));
            }
        }
    }

    cmds
}

#[allow(clippy::too_many_arguments)]
fn maybe_push_active_war_goal_or_peace(
    world: &WorldV2,
    polity: &PolityState,
    other_id: &str,
    war_score_bp: i32,
    own_power: i64,
    war_support_bp: i64,
    homeland_threatened: bool,
    max_fatigue: i64,
    seat: &Seat,
    cmds: &mut Vec<(Seat, SeatCommand)>,
) {
    let Some(other_pol) = world.polities.get(other_id) else {
        return;
    };
    let war_key = canonical_war_key(&polity.id, other_id);
    if let Some(war) = world.ledger.wars.get(&war_key) {
        if war.defender == polity.id
            && !war.defender_goal_switched
            && war.defender_goal == WarGoal::DefeatInvader
            && war_support_bp >= 4_500
            && policy::is_defender_homeland_safe(world, war)
            && (war.defender_counter_offensive || policy::defender_in_enemy_territory(world, war))
        {
            let mut occupied_enemy_total = 0usize;
            let mut occupied_enemy_non_cap = 0usize;
            for sys in world.galaxy.systems.values() {
                if sys.owner_polity.as_deref() == Some(other_id)
                    && sys.occupied_by.as_deref() == Some(polity.id.as_str())
                {
                    occupied_enemy_total += 1;
                    if sys.id != other_pol.capital_system_id {
                        occupied_enemy_non_cap += 1;
                    }
                }
            }
            let enemy_power = observable_polity_warship_power(world, other_id);
            let clear_superiority = own_power >= 120_000
                && (own_power as i128) * 10_000 >= (enemy_power.max(1) as i128) * 13_500;
            if occupied_enemy_total > 0 && clear_superiority {
                let goal = if occupied_enemy_non_cap > 0 && war_support_bp >= 5_500 {
                    WarGoal::Annex
                } else {
                    WarGoal::Vassalize
                };
                cmds.push((
                    seat.clone(),
                    SeatCommand::SetWarGoal {
                        target_polity: other_id.to_string(),
                        goal,
                    },
                ));
            }
        }
    }

    let pair_homeland_secure = !homeland_threatened
        && !world.galaxy.systems.values().any(|s| {
            s.owner_polity.as_deref() == Some(polity.id.as_str())
                && s.occupied_by.as_deref() == Some(other_id)
        });
    let war_stalemated = war_score_bp.abs() <= 2_500;
    let fatigue_peace = max_fatigue >= 8_500 && (pair_homeland_secure || war_stalemated);
    let has_active_invasion_lock =
        crate::v2::ground_warfare::polity_has_active_invasion_lock(world, &polity.id, other_id);
    let emergency_collapse = war_score_bp <= -6_000 && own_power < 80_000;
    if emergency_collapse
        || (!has_active_invasion_lock
            && (war_score_bp >= 4_500
                || (war_score_bp <= -4_500 && own_power < 150_000)
                || fatigue_peace))
    {
        cmds.push((
            seat.clone(),
            SeatCommand::SetDiplomacy {
                target_polity: other_id.to_string(),
                action: "offer_peace".into(),
            },
        ));
    }
}

/// Route expeditionary Royal fleets during Pan-Galactic Anti-Swarm Defense Front (`§2.1` Equilibrium 3)
/// to intercept `"void_swarm"` brood fleets at threatened chokepoints, allied border worlds, and
/// infested hive systems!
pub fn plan_crisis_expeditionary_fleet_routing(
    world: &WorldV2,
    polity: &PolityState,
    eval: &GeopoliticalSystemEvaluation,
    routes: &SovereignRouteTable,
) -> Vec<(Seat, SeatCommand)> {
    let mut cmds = Vec::new();
    if polity.defeated
        || is_crisis_polity(world, &polity.id)
        || crate::v2::wild_factions::is_wild_faction_polity(&polity.id)
        || classify_polity_equilibrium(eval, &polity.id)
            != GeopoliticalEquilibrium::PanGalacticAntiSwarmFront
    {
        return cmds;
    }

    let seat = Seat::Lord {
        polity_id: polity.id.clone(),
    };
    let in_battle_sys: BTreeSet<&str> = world
        .battles
        .iter()
        .map(|b| b.system_id.as_str())
        .collect();

    // Rank Swarm interception & hive-purge targets directly (avoiding non-swarm neighbor ping-pong!):
    // Tier 0: Own systems occupied/entered by Swarm, or populated allied/human worlds occupied by Swarm
    // Tier 1: Active Void Swarm hive nodes (`hive_system_ids`) and Swarm-occupied allied systems
    // Tier 2: Other active Swarm brood fleet systems
    let mut swarm_targets: Vec<(u8, String)> = Vec::new();
    for sid in &eval.swarm_systems {
        let Some(sys) = world.galaxy.systems.get(sid) else {
            continue;
        };
        let is_own = sys.owner_polity.as_deref() == Some(polity.id.as_str());
        let is_allied_human = sys
            .owner_polity
            .as_deref()
            .is_some_and(|op| {
                op != polity.id
                    && !is_crisis_polity(world, op)
                    && !crate::v2::wild_factions::is_wild_faction_polity(op)
            });
        let is_populated_human = is_allied_human
            && (world
                .polities
                .get(sys.owner_polity.as_deref().unwrap_or(""))
                .is_some_and(|ep| ep.capital_system_id == sys.id)
                || sys.planet_ids.iter().any(|pid| {
                    world
                        .galaxy
                        .planets
                        .get(pid)
                        .is_some_and(|pl| pl.stage == ColonizationStage::Operational)
                }));
        let is_active_hive = world.governance.void_swarm.hive_system_ids.contains(sid);
        let tier = if is_own || is_populated_human {
            0
        } else if is_active_hive || is_allied_human || sys.is_chokepoint {
            1
        } else {
            2
        };
        swarm_targets.push((tier, sid.clone()));
    }
    swarm_targets.sort();
    swarm_targets.dedup_by(|a, b| a.1 == b.1);
    if swarm_targets.is_empty() {
        return cmds;
    }

    let is_friendly_or_allied_port = |sid: &str| -> bool {
        world.galaxy.systems.get(sid).is_some_and(|s| {
            s.occupied_by.is_none()
                && s.blockaded_days == 0
                && s.owner_polity.as_deref().is_some_and(|op| {
                    op == polity.id
                        || (!is_crisis_polity(world, op)
                            && !crate::v2::wild_factions::is_wild_faction_polity(op)
                            && matches!(
                                polity.diplomacy.get(op),
                                Some(DiplomaticState::TradePact)
                            ))
                })
        })
    };

    let hop_dv = HOP_DELTA_V_COST_MILLI.max(1);
    let royal_fleets: Vec<&FleetV2> = polity
        .fleets
        .values()
        .filter(|f| f.owner_house.is_none() && !f.ship_ids.is_empty())
        .collect();
    let swarm_near_cap = eval
        .swarm_systems
        .iter()
        .any(|ss| routes.hops(&polity.capital_system_id, ss).is_some_and(|h| h <= 2));
    let mut kept_cap_guard = !swarm_near_cap || royal_fleets.len() <= 1;

    for fleet in royal_fleets {
        if in_battle_sys.contains(fleet.system_id.as_str())
            || !fleet.route.is_empty()
            || eval.swarm_systems.contains(&fleet.system_id)
        {
            continue;
        }
        if !kept_cap_guard && fleet.system_id == polity.capital_system_id {
            kept_cap_guard = true;
            continue;
        }

        let mut ready_ship_count = 0usize;
        let mut min_rem_dv = i64::MAX;
        let mut min_fuel_bp = 10_000u32;
        let mut low_hp = false;
        for sid in &fleet.ship_ids {
            let Some(ship) = world.assets.ships.get(sid) else {
                continue;
            };
            if is_warship(ship.specs.hull_class) && ship.crew_assigned < ship.specs.crew_min {
                continue;
            }
            ready_ship_count += 1;
            min_rem_dv = min_rem_dv.min(ship.remaining_dv_milli.max(0));
            min_fuel_bp = min_fuel_bp.min(ship.fuel_ratio_bp);
            if ship.hp_milli * 100 < ship.specs.max_hp_milli.max(1) * 45 {
                low_hp = true;
            }
        }
        if ready_ship_count == 0 || low_hp || min_fuel_bp < 4_500 || min_rem_dv == i64::MAX {
            continue;
        }

        let mut best_dest: Option<(u8, usize, String)> = None;
        for (tier, target_sys) in &swarm_targets {
            if target_sys == &fleet.system_id {
                continue;
            }
            let Some(path) = routes.path(&fleet.system_id, target_sys) else {
                continue;
            };
            let hops = path.len().saturating_sub(1);
            let needed_dv = ((hops as i64) + 1) * hop_dv;
            let one_way_dv = (hops as i64) * hop_dv;
            if min_rem_dv >= needed_dv
                || (is_friendly_or_allied_port(&fleet.system_id)
                    && min_fuel_bp >= 9_000
                    && min_rem_dv >= one_way_dv)
            {
                let cand = (*tier, hops, target_sys.clone());
                if best_dest.as_ref().is_none_or(|b| cand < *b) {
                    best_dest = Some(cand);
                }
            } else if let Some(fi) = (1..path.len()).rev().find(|&i| {
                is_friendly_or_allied_port(path[i]) && ((i as i64) * hop_dv) <= min_rem_dv
            }) {
                let cand = (*tier + 1, hops, path[fi].to_string());
                if best_dest.as_ref().is_none_or(|b| cand < *b) {
                    best_dest = Some(cand);
                }
            }
        }

        if let Some((_, _, dest)) = best_dest {
            if dest != fleet.system_id {
                cmds.push((
                    seat.clone(),
                    SeatCommand::MoveFleet {
                        fleet_id: fleet.id.clone(),
                        destination: dest,
                    },
                ));
            }
        }
    }

    cmds
}

// ============================= 2. Stackelberg Divide-and-Rule & 1A Parliament (§2.2) =============================

#[derive(Debug, Clone)]
pub struct BottleneckPacificationPlan {
    pub planet_id: String,
    pub pillars_broken: u8,
    pub breaks_complete_loop: bool,
    pub industrial_weight: u32,
    pub estimated_fiscal_cost: Milli,
    pub command: SeatCommand,
}

fn observable_fleet_power_for_planets_and_houses(
    world: &WorldV2,
    polity_id: &str,
    planets: &BTreeSet<String>,
    houses: &BTreeSet<String>,
) -> (i64, i64) {
    let Some(pol) = world.polities.get(polity_id) else {
        return (0, 0);
    };
    let cap_sys = &pol.capital_system_id;
    let member_systems: BTreeSet<String> = planets
        .iter()
        .filter_map(|pid| world.galaxy.planets.get(pid).map(|p| p.system_id.clone()))
        .collect();
    let mut crown_power: i64 = 0;
    let mut provincial_power: i64 = 0;

    for flt in pol.fleets.values() {
        let mut pwr: i64 = 0;
        for sid in &flt.ship_ids {
            if let Some(s) = world.assets.ships.get(sid) {
                if s.hp_milli > 0 && s.crew_assigned >= s.specs.crew_min {
                    pwr += s.hp_milli / 1_000 + s.specs.firepower_milli / 100;
                }
            }
        }
        let is_prov = if let Some(ref hid) = flt.owner_house {
            houses.contains(hid)
        } else {
            flt.system_id != *cap_sys && member_systems.contains(&flt.system_id)
        };
        if is_prov {
            provincial_power += pwr;
        } else {
            crown_power += pwr;
        }
    }
    (crown_power, provincial_power)
}

/// Compute the minimum-cost bottleneck Divide-and-Rule pacification action to prevent or shatter
/// a 4-pillar closed-loop provincial rebellion (`§2.2.1`).
///
/// Strictly `vtruth`-isolated: inspects ONLY observable planetary buildings/districts, Lord-visible
/// `house_grievance_bp` / `planet_grievance_bp` / `loyalty_bp` / `fatigue_bp`, and ONLY `UndergroundPact`s
/// where `pact.detected_by_lord || pact.stage == Triggered`!
pub fn compute_bottleneck_divide_and_rule(
    world: &WorldV2,
    polity: &PolityState,
    spendable: Milli,
) -> Option<BottleneckPacificationPlan> {
    let pol_report = policy::report(world, &polity.id);

    // 1. Gather observable dissatisfied coalition candidates (`(risk_planets, risk_houses)`).
    let mut risk_planets: BTreeSet<String> = BTreeSet::new();
    let mut risk_houses: BTreeSet<String> = BTreeSet::new();

    // Include members of any ALREADY-DETECTED underground pact (`detected_by_lord == true` ONLY!).
    for pact in world.governance.regime_book.underground_pacts.values() {
        if pact.polity_id == polity.id
            && (pact.detected_by_lord || pact.stage == UndergroundPactStage::Triggered)
            && matches!(
                pact.stage,
                UndergroundPactStage::Forming | UndergroundPactStage::ClosedLoopReady
            )
        {
            risk_planets.extend(pact.member_planets.iter().cloned());
            risk_houses.extend(pact.member_houses.iter().cloned());
        }
    }

    // Independently infer at-risk provinces from observable grievances, loyalty, and war fatigue.
    for (pl_id, rec) in &world.governance.planets {
        if pl_id == &polity.capital_planet_id {
            continue;
        }
        let Some(pl) = world.galaxy.planets.get(pl_id) else {
            continue;
        };
        if pl.owner_polity.as_deref() != Some(polity.id.as_str())
            || pl.stage != ColonizationStage::Operational
        {
            continue;
        }
        let fat = pol_report
            .state
            .planets
            .get(pl_id)
            .map(|p| p.fatigue_bp)
            .unwrap_or(0);
        match &rec.governance {
            PlanetGovernance::FeudalFief { house_id, .. } => {
                let g = world
                    .governance
                    .regime_book
                    .house_grievance_bp
                    .get(house_id)
                    .copied()
                    .unwrap_or(0);
                let loy = world
                    .governance
                    .houses
                    .get(house_id)
                    .map(|h| h.loyalty_bp)
                    .unwrap_or(7_500);
                if g >= 4_200 || loy < 5_000 || fat >= 5_500 {
                    risk_planets.insert(pl_id.clone());
                    risk_houses.insert(house_id.clone());
                }
            }
            PlanetGovernance::AppointedGov { gov_id, .. } => {
                let g = world
                    .governance
                    .regime_book
                    .planet_grievance_bp
                    .get(pl_id)
                    .copied()
                    .unwrap_or(0);
                let loy = world
                    .governance
                    .governors
                    .get(gov_id)
                    .map(|gv| gv.loyalty_bp)
                    .unwrap_or(7_500);
                if g >= 4_200 || loy < 5_000 || fat >= 5_500 {
                    risk_planets.insert(pl_id.clone());
                }
            }
            _ => {}
        }
    }

    if risk_planets.is_empty() {
        return None;
    }

    let full_status = evaluate_closed_loop_status(world, &polity.id, &risk_planets, &risk_houses);
    if full_status.completed_count() < 2 && risk_planets.len() < 2 {
        return None;
    }

    // 2. Counterfactual single-province removal search: find the bottleneck industrial/shipyard hub!
    let mut best_plan: Option<BottleneckPacificationPlan> = None;

    for pl_id in &risk_planets {
        let Some(rec) = world.governance.planets.get(pl_id) else {
            continue;
        };
        let Some(pl) = world.galaxy.planets.get(pl_id) else {
            continue;
        };

        let mut without_pl = risk_planets.clone();
        without_pl.remove(pl_id);
        let mut without_house = risk_houses.clone();
        if let PlanetGovernance::FeudalFief { ref house_id, .. } = rec.governance {
            without_house.remove(house_id);
        }

        let reduced = evaluate_closed_loop_status(world, &polity.id, &without_pl, &without_house);
        let pillars_broken = full_status
            .completed_count()
            .saturating_sub(reduced.completed_count());
        let breaks_complete_loop = full_status.is_complete() && !reduced.is_complete();
        let breaks_rare_pillar = (full_status.has_shipbuilding_capacity
            && !reduced.has_shipbuilding_capacity)
            || (full_status.has_refined_industry && !reduced.has_refined_industry);

        let foundry_cnt = count_building(&pl.dev, PlanetBuildingKind::AlloyFoundry);
        let hitech_cnt = count_building(&pl.dev, PlanetBuildingKind::HiTechFab);
        let hub_lvl = civic_project_level(&pl.dev, ImperialProjectKind::OrbitalTradeHub) as u32;
        let has_reg_yard = u32::from(
            world
                .contracts
                .regional_shipyards
                .yard_by_planet
                .contains_key(pl_id),
        );
        let industrial_weight = has_reg_yard * 120
            + u32::from(breaks_rare_pillar) * 150
            + (foundry_cnt + hitech_cnt) * 45
            + hub_lvl * 35;

        // Build concrete minimum-cost pacification command for `pl_id`:
        let action_opt: Option<(Milli, SeatCommand)> = match &rec.governance {
            PlanetGovernance::AppointedGov {
                local_retention_bp, ..
            } => {
                // Raising `local_retention_bp` >= 3_500 immediately relieves -450 bp grievance
                // (and eliminates low-retention monthly grievance drift) at 0 immediate cash cost!
                if *local_retention_bp < MAX_GOV_RETENTION_BP {
                    let target_ret = (*local_retention_bp + 1_600)
                        .max(4_000)
                        .min(MAX_GOV_RETENTION_BP);
                    if target_ret > *local_retention_bp {
                        let delta_bp = i64::from(target_ret - *local_retention_bp);
                        let est_12m_cost = Milli(
                            rec.last_tax_gross
                                .max(Milli::from_int(60))
                                .mul_bp_floor(delta_bp)
                                .raw()
                                .saturating_mul(6),
                        );
                        Some((
                            est_12m_cost,
                            SeatCommand::SetGovernorRetention {
                                planet_id: pl_id.clone(),
                                local_retention_bp: target_ret,
                            },
                        ))
                    } else {
                        None
                    }
                } else {
                    None
                }
            }
            PlanetGovernance::FeudalFief { house_id, .. } => {
                let Some(house) = world.governance.houses.get(house_id) else {
                    continue;
                };
                if house.stance == HouseStance::Revolting || house.appease_count >= 3 {
                    None
                } else {
                    let g = world
                        .governance
                        .regime_book
                        .house_grievance_bp
                        .get(house_id)
                        .copied()
                        .unwrap_or(0);
                    // In `rebellion_regime::on_lord_command_applied`, `relief = ((gift_cr / 100) * 250).clamp(350, 1_600)`.
                    // Compute exact gift to drop grievance safely below `world.rules_cfg.pact_join_grievance_bp`!
                    let needed_drop = (i32::from(g)
                        - i32::from(world.rules_cfg.pact_join_grievance_bp)
                        + 350)
                        .max(350);
                    let needed_hundreds = ((needed_drop + 249) / 250).clamp(2, 7) as i64;
                    let ideal_gift = Milli::from_int(needed_hundreds * 100);
                    let gift = if spendable >= ideal_gift {
                        ideal_gift
                    } else if spendable >= Milli::from_int(180) {
                        spendable.min(Milli::from_int(250))
                    } else {
                        Milli::ZERO
                    };
                    (gift >= Milli::from_int(180)).then(|| {
                        (
                            gift,
                            SeatCommand::AppeaseHouse {
                                house_id: house_id.clone(),
                                gift,
                            },
                        )
                    })
                }
            }
            _ => None,
        };

        let Some((fiscal_cost, command)) = action_opt else {
            continue;
        };

        let cand = BottleneckPacificationPlan {
            planet_id: pl_id.clone(),
            pillars_broken,
            breaks_complete_loop,
            industrial_weight,
            estimated_fiscal_cost: fiscal_cost,
            command,
        };

        let better = match &best_plan {
            None => true,
            Some(prev) => {
                (
                    cand.breaks_complete_loop,
                    cand.pillars_broken,
                    cand.industrial_weight,
                ) > (
                    prev.breaks_complete_loop,
                    prev.pillars_broken,
                    prev.industrial_weight,
                ) || ((
                    cand.breaks_complete_loop,
                    cand.pillars_broken,
                    cand.industrial_weight,
                ) == (
                    prev.breaks_complete_loop,
                    prev.pillars_broken,
                    prev.industrial_weight,
                ) && (cand.estimated_fiscal_cost < prev.estimated_fiscal_cost
                    || (cand.estimated_fiscal_cost == prev.estimated_fiscal_cost
                        && cand.planet_id < prev.planet_id)))
            }
        };
        if better {
            best_plan = Some(cand);
        }
    }

    best_plan
}

/// Evaluate Stackelberg internal court commands (`RespondPeacePetition`, `ReviewVoyageCharter`,
/// counter-intelligence `AuditPlanet` / `PurgeGovernor`, bottleneck Divide-and-Rule, and strategic
/// `SetGovernorShipyardShutdown`).
pub fn plan_stackelberg_internal_governance(
    world: &WorldV2,
    polity: &PolityState,
    eval: &GeopoliticalSystemEvaluation,
    spendable: &mut Milli,
) -> Vec<(Seat, SeatCommand)> {
    let mut cmds = Vec::new();
    if polity.defeated
        || is_crisis_polity(world, &polity.id)
        || crate::v2::wild_factions::is_wild_faction_polity(&polity.id)
    {
        return cmds;
    }
    let seat = Seat::Lord {
        polity_id: polity.id.clone(),
    };
    let regime = polity_regime(world, &polity.id);
    let eq = classify_polity_equilibrium(eval, &polity.id);
    let t_swarm = eval
        .swarm_threat_bp_by_polity
        .get(&polity.id)
        .copied()
        .unwrap_or(0);
    let support_bp = policy::support_bp(world, &polity.id);
    let homeland_threatened = policy::homeland_threatened(world, &polity.id);

    // 1. Evaluate pending `PeacePetition`s (`RespondPeacePetition`):
    //    Accept when `support_bp < 3_500`, Swarm/Hegemon emergency opposes this war, or internal
    //    4-pillar rebellion risk exceeds foreign war value; reject ONLY when victory is imminent
    //    (`war_score_bp >= 3_500`) and homeland garrison safely deters revolt!
    for pet in &world.governance.regime_book.peace_petitions {
        if pet.polity_id != polity.id || pet.status != PeacePetitionStatus::Pending {
            continue;
        }
        let war_score_bp = match polity.diplomacy.get(&pet.war_target_polity) {
            Some(DiplomaticState::War { war_score_bp }) => *war_score_bp,
            _ => 0,
        };
        let post_reject_loop = evaluate_closed_loop_status(
            world,
            &polity.id,
            &pet.signatory_planets,
            &pet.signatory_houses,
        );
        let (crown_pwr, sig_pwr) = observable_fleet_power_for_planets_and_houses(
            world,
            &polity.id,
            &pet.signatory_planets,
            &pet.signatory_houses,
        );
        let homeland_garrison_secure =
            !homeland_threatened && crown_pwr >= sig_pwr.saturating_mul(2).max(3_000);
        let rebellion_risk_exceeds_war =
            post_reject_loop.completed_count() >= 3 && !homeland_garrison_secure;
        let wrong_war_under_crisis = t_swarm >= SWARM_MULTIPOLAR_CEILING_BP
            || (eq == GeopoliticalEquilibrium::AntiHegemonBalancingCoalition
                && eval.hegemon_polity_id.as_deref() != Some(pet.war_target_polity.as_str()));

        let accept = if support_bp < 3_500 || wrong_war_under_crisis || rebellion_risk_exceeds_war {
            true
        } else {
            !(war_score_bp >= 3_500 && homeland_garrison_secure)
        };
        cmds.push((
            seat.clone(),
            SeatCommand::RespondPeacePetition {
                petition_id: pet.petition_id.clone(),
                accept,
            },
        ));
    }

    // 2. Review pending `VoyageCharter` petitions (`ReviewVoyageCharter`):
    //    Balance upfront `compute_voyage_charter_fee(due_bp)` (`350..800 Cr`) vs long-term trade tribute.
    for rec in world.governance.voyager_book.charters.values() {
        if rec.polity_id != polity.id {
            continue;
        }
        let VoyageCharterStage::Petitioned { proposed_due_bp } = rec.state else {
            continue;
        };
        let holds_fief = world.governance.houses.contains_key(&rec.house_id)
            || world.governance.planets.values().any(|p| {
                matches!(&p.governance, PlanetGovernance::FeudalFief { house_id, .. } if house_id == &rec.house_id)
            });
        if holds_fief {
            continue;
        }
        let at_war = polity
            .diplomacy
            .values()
            .any(|d| matches!(d, DiplomaticState::War { .. }));
        let treasury = world.ledger.balance(&AccountId::Polity(polity.id.clone()));
        let desired_due = if at_war || treasury < Milli::from_int(1_800) {
            // Maximize upfront sovereign charter fee liquidity (`2,000 bp` -> `743.75 Cr` immediate!)
            2_000u16
        } else {
            // Maximize sustainable long-term trade profit share (`2,800..3,500 bp`)
            proposed_due_bp.clamp(DEFAULT_VOYAGE_DUE_BP, 3_500)
        }
        .clamp(MIN_VOYAGE_DUE_BP, MAX_VOYAGE_DUE_BP);

        let house_cash = world.ledger.balance(&AccountId::NobleHouse(rec.house_id.clone()));
        let fee = compute_voyage_charter_fee(desired_due);
        let chosen_due = if house_cash >= fee + Milli::from_int(VOYAGER_SEED_AND_6M_RESERVE_CR / 2)
        {
            desired_due
        } else {
            // Higher `due_bp` lowers upfront charter fee to `350 Cr` so moderately funded houses still launch!
            4_500u16.clamp(MIN_VOYAGE_DUE_BP, MAX_VOYAGE_DUE_BP)
        };
        cmds.push((
            seat.clone(),
            SeatCommand::ReviewVoyageCharter {
                house_id: rec.house_id.clone(),
                approve: true,
                voyage_due_bp: chosen_due,
            },
        ));
    }

    // 3. Counter-Intelligence & Anti-Corruption `AuditPlanet` / `PurgeGovernor` (Strict `vtruth` Isolation!):
    //    NEVER reads `greed_bp`, `death_month`, or unaudited `GovernorEstate`!
    let now_month = world.clock.month_index();
    let mut purged_any = false;
    for g in world.governance.governors.values() {
        if g.polity_id != polity.id {
            continue;
        }
        let audit_revealed = g
            .audited_reveal_month
            .is_some_and(|reveal_m| now_month > reveal_m);
        let revealed_estate = if audit_revealed {
            world.ledger.balance(&AccountId::GovernorEstate(g.id.clone()))
        } else {
            Milli::ZERO
        };
        if g.proven_illicit >= Milli::from_int(100)
            || (audit_revealed && revealed_estate >= Milli::from_int(180))
        {
            cmds.push((
                seat.clone(),
                SeatCommand::PurgeGovernor {
                    planet_id: g.planet_id.clone(),
                },
            ));
            purged_any = true;
            break;
        }
    }

    if !purged_any && *spendable >= Milli::from_int(140) {
        // Prioritize auditing high-risk industrial governor/fief provinces (which also runs counter-espionage
        // detection of forming `UndergroundPact`s!).
        let mut best_audit: Option<(i64, String)> = None;
        for (pl_id, rec) in &world.governance.planets {
            if pl_id == &polity.capital_planet_id {
                continue;
            }
            let Some(pl) = world.galaxy.planets.get(pl_id) else {
                continue;
            };
            if pl.owner_polity.as_deref() != Some(polity.id.as_str())
                || pl.stage != ColonizationStage::Operational
            {
                continue;
            }
            let foundry_hitech = i64::from(
                count_building(&pl.dev, PlanetBuildingKind::AlloyFoundry)
                    + count_building(&pl.dev, PlanetBuildingKind::HiTechFab),
            );
            let has_yard = i64::from(
                world
                    .contracts
                    .regional_shipyards
                    .yard_by_planet
                    .contains_key(pl_id),
            );
            let score_opt: Option<i64> = match &rec.governance {
                PlanetGovernance::AppointedGov { gov_id, .. } => {
                    let Some(g) = world.governance.governors.get(gov_id) else {
                        continue;
                    };
                    let recently_audited = g
                        .audited_reveal_month
                        .is_some_and(|rm| now_month <= rm.saturating_add(6));
                    if recently_audited {
                        None
                    } else {
                        let griev = i64::from(
                            world
                                .governance
                                .regime_book
                                .planet_grievance_bp
                                .get(pl_id)
                                .copied()
                                .unwrap_or(0),
                        );
                        let tenure_m = now_month.saturating_sub(g.appointed_month) as i64;
                        let high_risk_ind =
                            (foundry_hitech > 0 || has_yard > 0) && (griev >= 3_600 || g.loyalty_bp < 5_500);
                        let routine_tenure = g.audited_reveal_month.is_none() && tenure_m >= 12;
                        if high_risk_ind || routine_tenure {
                            Some(
                                griev
                                    + foundry_hitech * 800
                                    + has_yard * 1_400
                                    + tenure_m * 40
                                    + i64::from((6_500 - g.loyalty_bp).max(0)),
                            )
                        } else {
                            None
                        }
                    }
                }
                PlanetGovernance::FeudalFief { house_id, .. } => {
                    let griev = i64::from(
                        world
                            .governance
                            .regime_book
                            .house_grievance_bp
                            .get(house_id)
                            .copied()
                            .unwrap_or(0),
                    );
                    if griev >= 5_000 && (foundry_hitech > 0 || has_yard > 0) && now_month % 3 == 0
                    {
                        Some(griev + foundry_hitech * 700 + has_yard * 1_200 - 500)
                    } else {
                        None
                    }
                }
                _ => None,
            };

            if let Some(sc) = score_opt {
                let replace = best_audit
                    .as_ref()
                    .is_none_or(|(bs, bid)| sc > *bs || (sc == *bs && pl_id < bid));
                if replace {
                    best_audit = Some((sc, pl_id.clone()));
                }
            }
        }

        if let Some((_, audit_pid)) = best_audit {
            let budget = Milli::from_int(110);
            *spendable = spendable.saturating_sub(budget);
            cmds.push((
                seat.clone(),
                SeatCommand::AuditPlanet {
                    planet_id: audit_pid,
                    budget,
                },
            ));
        }
    }

    // 4. Bottleneck Divide-and-Rule (`SetGovernorRetention` / `AppeaseHouse` on the bottleneck industrial/shipyard province!):
    let mut appeased_house_this_month = false;
    if let Some(plan) = compute_bottleneck_divide_and_rule(world, polity, *spendable) {
        if let SeatCommand::AppeaseHouse { gift, .. } = &plan.command {
            *spendable = spendable.saturating_sub(*gift);
            appeased_house_this_month = true;
        }
        cmds.push((seat.clone(), plan.command));
    }

    // Fallback single-house loyalty safeguard when no multi-province closed loop is forming.
    if !appeased_house_this_month {
        for h in world.governance.houses.values() {
            if h.polity_id == polity.id
                && h.loyalty_bp < 4_200
                && h.stance != HouseStance::Revolting
                && h.appease_count < 2
                && *spendable >= Milli::from_int(200)
            {
                *spendable = spendable.saturating_sub(Milli::from_int(180));
                cmds.push((
                    seat.clone(),
                    SeatCommand::AppeaseHouse {
                        house_id: h.id.clone(),
                        gift: Milli::from_int(180),
                    },
                ));
                break;
            }
        }
    }

    // 5. Strategic `SetGovernorShipyardShutdown` & Crisis Reopening:
    let host_corp = host_corp_for_polity(world, &polity.id);
    let corp_starved = host_corp.is_some_and(|c| {
        let cap_prof = imperial_corp_proficiency_bp(world, &polity.id, YardScale::Capital);
        let med_prof = imperial_corp_proficiency_bp(world, &polity.id, YardScale::Medium);
        c.distress_months > 0 || (c.shipyard_jobs.is_empty() && cap_prof.min(med_prof) < 7_200)
    });
    let at_major_war = t_swarm >= SWARM_MULTIPOLAR_CEILING_BP
        || homeland_threatened
        || (eq == GeopoliticalEquilibrium::AntiHegemonBalancingCoalition
            && polity
                .diplomacy
                .values()
                .any(|d| matches!(d, DiplomaticState::War { .. })));

    let all_non_cap_planets: BTreeSet<String> = world
        .galaxy
        .planets
        .values()
        .filter(|p| {
            p.owner_polity.as_deref() == Some(polity.id.as_str())
                && p.id != polity.capital_planet_id
                && p.stage == ColonizationStage::Operational
        })
        .map(|p| p.id.clone())
        .collect();
    let all_houses: BTreeSet<String> = world
        .governance
        .houses
        .values()
        .filter(|h| h.polity_id == polity.id)
        .map(|h| h.id.clone())
        .collect();
    let (crown_garrison_pwr, total_prov_pwr) = observable_fleet_power_for_planets_and_houses(
        world,
        &polity.id,
        &all_non_cap_planets,
        &all_houses,
    );
    let crown_safely_deters =
        crown_garrison_pwr >= total_prov_pwr.saturating_mul(2).max(3_000);

    for yard in world.contracts.regional_shipyards.yards.values() {
        if yard.polity_id != polity.id || yard.sponsor_kind != RegionalYardSponsorKind::Governor {
            continue;
        }
        let is_gov_planet = matches!(
            world.governance.planets.get(&yard.planet_id).map(|r| &r.governance),
            Some(PlanetGovernance::AppointedGov { .. })
        );
        if !is_gov_planet {
            continue;
        }
        let currently_shutdown = yard.is_shutdown_by_crown
            || world
                .governance
                .regime_book
                .shutdown_governor_shipyards
                .contains(&yard.planet_id);

        if currently_shutdown {
            // Reopen during Bio-Swarm crisis, Hegemon containment / homeland war, or if Crown deterrence weakens!
            if at_major_war || !crown_safely_deters || regime == RegimeKind::ParliamentaryRepublic {
                cmds.push((
                    seat.clone(),
                    SeatCommand::SetGovernorShipyardShutdown {
                        planet_id: yard.planet_id.clone(),
                        shutdown: false,
                    },
                ));
            }
        } else if regime == RegimeKind::FeudalEmpire
            && !at_major_war
            && corp_starved
            && crown_safely_deters
        {
            let cur_griev = world
                .governance
                .regime_book
                .planet_grievance_bp
                .get(&yard.planet_id)
                .copied()
                .unwrap_or(0);
            // Shutdown adds +1,800 bp grievance: only shut down if it stays safely controllable or Crown dominates!
            if cur_griev + 1_800 < world.rules_cfg.pact_join_grievance_bp.saturating_add(800) {
                cmds.push((
                    seat.clone(),
                    SeatCommand::SetGovernorShipyardShutdown {
                        planet_id: yard.planet_id.clone(),
                        shutdown: true,
                    },
                ));
                break; // Shut down at most 1 competing governor yard per month
            }
        }
    }

    cmds
}

// ============================= 2B. 1A Parliamentary Prime Minister AI =============================

/// Compute the exact minimum-cost `WhipParliamentVote` grant `(tactic, grant_amount)` required
/// to flip enough `"undecided"` (`25 Cr/seat`) and, if still short, `"nay"` (`55 Cr/seat`)
/// planetary delegations & industrial blocs so `yea_seats >= bill.majority_seats`.
pub fn compute_minimum_whip_grant_for_bill(
    world: &WorldV2,
    polity_id: &str,
    bill: &ParliamentBill,
) -> Option<(String, Milli)> {
    if bill.status != ParliamentBillStatus::OpenForVote || bill.yea_seats >= bill.majority_seats {
        return None;
    }
    let st = world.governance.regime_book.polities.get(polity_id)?;
    let seats_needed = bill.majority_seats.saturating_sub(bill.yea_seats);

    // Mirror `rebellion_regime::whip_parliament_vote` exact deterministic flip order:
    // 1) undecided planets -> 2) undecided blocs -> 3) nay planets -> 4) nay blocs
    let mut flip_steps: Vec<(u16, i64)> = Vec::new();
    for (pl_id, vote) in &bill.planet_votes {
        if vote == "undecided" {
            let s = st.parliament.seats_by_planet.get(pl_id).copied().unwrap_or(2);
            let cost_milli = (i64::from(s) * 25_000).max(40_000);
            flip_steps.push((s, cost_milli));
        }
    }
    for bloc in &st.parliament.industrial_blocs {
        if bill.bloc_votes.get(&bloc.bloc_id).map(String::as_str) == Some("undecided") {
            flip_steps.push((bloc.seats, i64::from(bloc.seats) * 25_000));
        }
    }
    for (pl_id, vote) in &bill.planet_votes {
        if vote == "nay" {
            let s = st.parliament.seats_by_planet.get(pl_id).copied().unwrap_or(2);
            flip_steps.push((s, i64::from(s) * 55_000));
        }
    }
    for bloc in &st.parliament.industrial_blocs {
        if bill.bloc_votes.get(&bloc.bloc_id).map(String::as_str) == Some("nay") {
            flip_steps.push((bloc.seats, i64::from(bloc.seats) * 55_000));
        }
    }

    let mut acc_seats: u16 = 0;
    let mut acc_cost_milli: i64 = 0;
    for (s, cost) in flip_steps {
        if acc_seats >= seats_needed {
            break;
        }
        acc_seats = acc_seats.saturating_add(s);
        acc_cost_milli = acc_cost_milli.saturating_add(cost);
    }
    if acc_cost_milli <= 0 {
        return None;
    }

    let tactic = match bill.bill_kind.as_str() {
        "declare_war" | "emergency_defense_budget" => "defense_pork",
        "tax_reform" => "fiscal_concession",
        _ => "infra_grant",
    };
    Some((tactic.to_string(), Milli(acc_cost_milli)))
}

/// Whip open `ParliamentBill`s to majority passage (`yea_seats >= majority_seats`) using minimum-cost
/// provincial grants (`AccountId::Polity -> AccountId::LocalAdmin`).
pub fn plan_parliament_prime_minister_whip(
    world: &WorldV2,
    polity: &PolityState,
    spendable: &mut Milli,
) -> Vec<(Seat, SeatCommand)> {
    let mut cmds = Vec::new();
    if polity.defeated
        || is_crisis_polity(world, &polity.id)
        || crate::v2::wild_factions::is_wild_faction_polity(&polity.id)
        || polity_regime(world, &polity.id) != RegimeKind::ParliamentaryRepublic
    {
        return cmds;
    }
    let Some(st) = world.governance.regime_book.polities.get(&polity.id) else {
        return cmds;
    };
    let seat = Seat::Lord {
        polity_id: polity.id.clone(),
    };
    let now_day = world.clock.day;

    for bill in &st.parliament.active_bills {
        if bill.status != ParliamentBillStatus::OpenForVote || bill.expires_day < now_day {
            continue;
        }
        let Some((tactic, exact_grant)) =
            compute_minimum_whip_grant_for_bill(world, &polity.id, bill)
        else {
            continue;
        };
        let grant = if *spendable >= exact_grant {
            exact_grant
        } else if *spendable >= Milli::from_int(50) {
            spendable.mul_bp_floor(8_000).max(Milli::from_int(40))
        } else {
            continue;
        };
        *spendable = spendable.saturating_sub(grant);
        cmds.push((
            seat.clone(),
            SeatCommand::WhipParliamentVote {
                bill_id: bill.bill_id.clone(),
                tactic,
                grant_amount: grant,
            },
        ));
    }

    cmds
}

// ============================= 3. Olson Stationary-Bandit Extraction (§2.3) =============================

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StationaryBanditFiscalPlan {
    pub mode: String,
    pub rates: [u16; 8],
    pub security: Milli,
    pub defense_credit: bool,
    pub poll_tax_tier: PollTaxTier,
    pub city_consumption_tax_bp: u16,
    pub high_margin_sector_tax_bp: u16,
    pub subsidize_subsistence_imports: bool,
    pub war_bond_issue: Milli,
}

/// Mancur Olson (1993) Stationary-Bandit Marginal Extraction Optimizer (`§2.3`):
/// $$\max_{\tau, S_{\text{sec}}, T_{\text{living}}} \Big[ \text{TreasuryNet}(\tau) - S_{\text{sec}} - \gamma \cdot \text{ExpectedUnrestAndBirthLoss}(\text{fatigue}) \Big]$$
///
/// Discovers the **"Cheap Subsistence + Calibrated Security -> High Sustainable Extraction"**
/// equilibrium: subsidizing `"food"` & `"consumer_goods"` imports (`TariffPolicy::Encourage`) to
/// compress `purchasing_power_loss_bp`, funding `security` to suppress unrest rolls, and pushing
/// `PollTaxTier` / `CityConsumptionTax` / `SectorTax` up to the marginal Laffer-unrest frontier
/// (`max_fatigue` maintained around `3_800..4_450 bp` — strictly avoiding `Strike`/`Sabotage`!).
pub fn compute_stationary_bandit_fiscal_plan(
    world: &WorldV2,
    polity: &PolityState,
    eval: &GeopoliticalSystemEvaluation,
    target_procurement_order: Milli,
    treasury_floor: Milli,
) -> StationaryBanditFiscalPlan {
    let pol_report = policy::report(world, &polity.id);
    let t_swarm = eval
        .swarm_threat_bp_by_polity
        .get(&polity.id)
        .copied()
        .unwrap_or(0);
    let at_war = polity
        .diplomacy
        .values()
        .any(|d| matches!(d, DiplomaticState::War { .. }));
    let existential_emergency =
        pol_report.homeland_threatened || t_swarm >= SWARM_UNITY_FRONT_THRESHOLD_BP;

    let mut max_fatigue: i64 = 0;
    let mut max_pp_loss_bp: i64 = 0;
    let mut any_warning_or_worse = false;
    let mut total_sec_need = Milli::ZERO;
    let mut total_pop: i64 = 0;
    let mut total_consumption_spend: i64 = 0;
    let mut delegated_provinces: usize = 0;

    for pl in world.galaxy.planets.values() {
        if pl.owner_polity.as_deref() != Some(polity.id.as_str())
            || pl.stage != ColonizationStage::Operational
        {
            continue;
        }
        if world.governance.planets.get(&pl.id).is_some_and(|r| {
            matches!(
                r.governance,
                PlanetGovernance::FeudalFief { .. } | PlanetGovernance::AppointedGov { .. }
            )
        }) {
            delegated_provinces += 1;
        }
        total_pop += pl.population.max(0);
        total_consumption_spend += pl.dev.economy.city_consumption_spend.raw().max(0);
        if let Some(pr) = pol_report.state.planets.get(&pl.id) {
            max_fatigue = max_fatigue.max(pr.fatigue_bp);
            max_pp_loss_bp = max_pp_loss_bp.max(pr.purchasing_power_loss_bp);
            total_sec_need += pr.need;
            if pr.stage >= UnrestStage::Warning || pr.unrest {
                any_warning_or_worse = true;
            }
        }
    }

    // 1. Cheap Subsistence Lever (`"food"` and `"consumer_goods"`):
    let dom_book = world.markets.domestic.get(&polity.id);
    let intl_book = &world.markets.international;
    let living_prices_elevated = ["food", "consumer_goods"].iter().any(|res| {
        let dom_p = dom_book
            .and_then(|b| b.prices.get(*res))
            .copied()
            .unwrap_or(Milli::ZERO);
        let ref_p = intl_book
            .prices
            .get(*res)
            .or_else(|| intl_book.base_prices.get(*res))
            .copied()
            .unwrap_or(Milli::from_int(2));
        ref_p.raw() > 0 && (dom_p.raw() as i128) * 10_000 > (ref_p.raw() as i128) * 10_400
    });
    let subsidize_subsistence_imports =
        max_pp_loss_bp > 800 || living_prices_elevated || max_fatigue >= 2_600;

    let unrest_cliff_bp = world.rules_cfg.policy_unrest_threshold_bp.max(3_500); // default 4_500 bp
    let treasury = world.ledger.balance(&AccountId::Polity(polity.id.clone()));
    let hh_cash = world.ledger.balance(&AccountId::Households(polity.id.clone()));
    // Stationary-Bandit tax-base preservation: avoid draining private Households into an idle
    // overflowing peacetime vault (`VeryHigh` reserved for active fiscal/procurement demand,
    // subsidized cheap-subsistence extraction, or wartime mobilization).
    let preserve_private_liquidity = !at_war
        && !existential_emergency
        && !subsidize_subsistence_imports
        && (treasury > Milli(treasury_floor.raw().saturating_mul(3)) + target_procurement_order
            || hh_cash < Milli::from_int((total_pop.max(400)) * 2));

    // Discount horizon weight gamma (higher in peacetime, shorter under existential invasion!):
    let gamma_bp: i128 = if existential_emergency {
        3_500
    } else if at_war {
        8_500
    } else {
        14_500
    };

    let desired_mode = if existential_emergency {
        "war"
    } else if at_war {
        "mobilization"
    } else {
        "peace"
    };
    let desired_credit = pol_report.homeland_threatened || existential_emergency;

    // 2. Evaluate discrete candidate extraction bundles `(poll_tier, city_tax_bp, sector_tax_bp, payroll_tax_bp)`
    //    against `policy::preview_plan` + poll/city tax yield - security - gamma * unrest/birth loss!
    let base_preset = policy::presets()
        .into_iter()
        .find(|p| p.mode == desired_mode)
        .unwrap_or_default();

    let candidate_bundles: &[(PollTaxTier, u16, u16, u16)] = &[
        (PollTaxTier::Low, 900, 1_400, 900),
        (PollTaxTier::Medium, 1_100, 1_600, 1_100),
        (PollTaxTier::High, 1_350, 1_900, 1_350),
        (PollTaxTier::High, 1_650, 2_200, 1_500),
        (PollTaxTier::VeryHigh, 1_850, 2_450, 1_750),
    ];

    let cur_poll_bp = i64::from(poll_tax_rate_bp(&world.rules_cfg, polity.fiscal.poll_tax_tier));
    let cur_city_bp = i64::from(polity.fiscal.city_consumption_tax_bp);

    let mut best_bundle = (PollTaxTier::Medium, 1_100u16, 1_600u16, 1_100u16);
    let mut best_rates = base_preset.rates;
    let mut best_sec = Milli::ZERO;
    let mut best_obj: i128 = i128::MIN;

    for &(poll_tier, city_bp, sector_bp, payroll_bp) in candidate_bundles {
        if preserve_private_liquidity {
            if !matches!(poll_tier, PollTaxTier::Low | PollTaxTier::Medium) || city_bp > 1_100 {
                continue;
            }
        }
        // Hard safety guard against Strike/Sabotage escalation in non-existential horizon:
        if !existential_emergency
            && (any_warning_or_worse || max_fatigue >= unrest_cliff_bp - 120)
            && (payroll_bp > 1_100 || city_bp > 1_150)
        {
            continue;
        }

        let mut rates = base_preset.rates;
        rates[0] = sector_bp;
        rates[1] = payroll_bp;
        rates[4] = rates[4].min(1_000);
        rates[5] = rates[5].min(1_000);
        if subsidize_subsistence_imports {
            rates[2] = 0; // Encourage raw / food / energy imports!
            rates[4] = 0; // Encourage consumer_goods imports!
        }
        if at_war || existential_emergency {
            rates[3] = 0; // Encourage alloys for wartime shipbuilding!
        }

        let probe_plan = Plan {
            mode: desired_mode.to_string(),
            rates,
            security: Milli::ZERO,
            defense_credit: desired_credit,
        };
        let preview = policy::preview_plan(world, &polity.id, &probe_plan);
        let proj_fatigue =
            (max_fatigue + preview.projected_max_fatigue_delta_bp).clamp(0, 10_000);

        // Calibrate security budget to cover projected planetary need when fatigue >= 1_600 bp:
        let sec_need = preview.projected_security_need.max(total_sec_need);
        let sec_cap = polity
            .last_monthly_tax_revenue
            .max(Milli::from_int(350))
            .mul_bp_floor(3_200)
            .max(treasury.mul_bp_floor(650));
        let security = if proj_fatigue >= 1_600 || any_warning_or_worse {
            sec_need.min(sec_cap).max(Milli::ZERO)
        } else {
            Milli::ZERO
        };

        // Incremental poll tax + city consumption tax yield (mCr/month):
        let new_poll_bp = i64::from(poll_tax_rate_bp(&world.rules_cfg, poll_tier));
        // Each pop generates ~65 mCr/pop monthly poll-tax base (`total_pop * 65` mCr at 100%, scaled by bp)
        let poll_delta_milli =
            ((total_pop.max(400) as i128) * 58 * ((new_poll_bp - cur_poll_bp) as i128)) / 10_000;
        let cons_base_milli = (total_consumption_spend.max(total_pop * 30)) as i128;
        let city_delta_milli =
            (cons_base_milli * ((i64::from(city_bp) - cur_city_bp) as i128)) / 10_000;

        // City tax above 1,200 bp adds slight living basket pressure; cheap subsistence subsidy offsets it:
        let basket_fatigue_adj = ((i64::from(city_bp) - 1_100).max(0) / 8)
            - if subsidize_subsistence_imports { 110 } else { 0 };
        let eff_fatigue = (proj_fatigue + basket_fatigue_adj).clamp(0, 10_000);

        // Expected unrest & demographic birth loss penalty:
        // Gently convex up to `4_350 bp`, then steep Laffer-Strike cliff past `unrest_cliff_bp - 150` (`4_350 bp`)!
        let cliff_start = (unrest_cliff_bp - 150).max(3_600);
        let over_cliff = (eff_fatigue - cliff_start).max(0) as i128;
        let birth_loss_milli = ((total_pop.max(400) as i128) * (eff_fatigue as i128) * 12) / 10_000;
        let cov_bp: i128 = if sec_need.raw() > 0 {
            ((security.raw() as i128) * 10_000 / (sec_need.raw() as i128)).clamp(0, 10_000)
        } else {
            10_000
        };
        let strike_cliff_milli =
            (over_cliff * over_cliff * 18 * 5_000) / (5_000 + cov_bp).max(1);
        let unrest_and_birth_penalty =
            ((birth_loss_milli + strike_cliff_milli) * gamma_bp) / 10_000;

        // Provincial elite rebellion-grievance hazard: in sprawling multi-province peacetime realms
        // (`delegated_provinces >= 3`), PollTaxTier::High (+220 bp/mo) / VeryHigh (+500 bp/mo) risks
        // pushing closed-loop provincial pacts past 5,200 bp unless wartime mobilization justifies it.
        let elite_rebellion_hazard_milli: i128 =
            if delegated_provinces >= 3 && !at_war && !existential_emergency {
                match poll_tier {
                    PollTaxTier::VeryHigh => (delegated_provinces as i128) * 180_000,
                    PollTaxTier::High => (delegated_provinces as i128) * 75_000,
                    _ => 0,
                }
            } else {
                0
            };

        let treasury_net_milli = (preview.projected_treasury_net.raw() as i128)
            + poll_delta_milli
            + city_delta_milli
            - (security.raw() as i128);
        let obj = treasury_net_milli - unrest_and_birth_penalty - elite_rebellion_hazard_milli;

        if obj > best_obj {
            best_obj = obj;
            best_bundle = (poll_tier, city_bp, sector_bp, payroll_bp);
            best_rates = rates;
            best_sec = security;
        }
    }

    // 3. Emergency War Bond Liquidity (`IssueWarBond`) when existential threat / war procurement needs cash!
    let avail_bond_limit = crate::v2::mobilization::report(world, &polity.id).available;
    let liquidity_gap = (treasury_floor + target_procurement_order - treasury).max(Milli::ZERO);
    let war_bond_issue = if (existential_emergency || (at_war && treasury < treasury_floor))
        && avail_bond_limit >= Milli::from_int(150)
    {
        let desired_issue = if liquidity_gap > Milli::ZERO {
            liquidity_gap.max(Milli::from_int(400))
        } else {
            Milli::from_int(600)
        };
        desired_issue.min(avail_bond_limit)
    } else {
        Milli::ZERO
    };

    StationaryBanditFiscalPlan {
        mode: desired_mode.to_string(),
        rates: best_rates,
        security: best_sec,
        defense_credit: desired_credit,
        poll_tax_tier: best_bundle.0,
        city_consumption_tax_bp: best_bundle.1,
        high_margin_sector_tax_bp: best_bundle.2,
        subsidize_subsistence_imports,
        war_bond_issue,
    }
}

/// Emit Mancur Olson Stationary-Bandit fiscal, tariff, security, and emergency war-bond commands
/// (honoring `1A` `ParliamentaryRepublic` `"tax_reform"` & `"emergency_defense_budget"` gates!).
pub fn plan_stationary_bandit_extraction_commands(
    world: &WorldV2,
    polity: &PolityState,
    eval: &GeopoliticalSystemEvaluation,
    target_procurement_order: Milli,
    treasury_floor: Milli,
    tariff_protect_ratio_bp: u32,
) -> Vec<(Seat, SeatCommand)> {
    let mut cmds = Vec::new();
    if polity.defeated
        || is_crisis_polity(world, &polity.id)
        || crate::v2::wild_factions::is_wild_faction_polity(&polity.id)
    {
        return cmds;
    }
    let seat = Seat::Lord {
        polity_id: polity.id.clone(),
    };
    let regime = polity_regime(world, &polity.id);
    let plan = compute_stationary_bandit_fiscal_plan(
        world,
        polity,
        eval,
        target_procurement_order,
        treasury_floor,
    );
    let pol_report = policy::report(world, &polity.id);
    let at_war = polity
        .diplomacy
        .values()
        .any(|d| matches!(d, DiplomaticState::War { .. }));
    let t_swarm = eval
        .swarm_threat_bp_by_polity
        .get(&polity.id)
        .copied()
        .unwrap_or(0);
    let existential_emergency =
        pol_report.homeland_threatened || t_swarm >= SWARM_UNITY_FRONT_THRESHOLD_BP;

    // 1. Cheap Subsistence Tariffs (`"food"` & `"consumer_goods"` -> `Encourage`) + industrial resource tariffs!
    if plan.subsidize_subsistence_imports {
        let max_pp_loss = pol_report
            .state
            .planets
            .values()
            .map(|p| p.purchasing_power_loss_bp)
            .max()
            .unwrap_or(0);
        let want_exp = if max_pp_loss > 800 {
            TariffPolicy::Protect
        } else {
            TariffPolicy::Balanced
        };
        for res_id in ["food", "consumer_goods"] {
            let changed = polity
                .fiscal
                .tariffs
                .get(res_id)
                .is_none_or(|c| c.import_policy != TariffPolicy::Encourage || c.export_policy != want_exp);
            if changed {
                cmds.push((
                    seat.clone(),
                    SeatCommand::SetResourceTariff {
                        resource_id: res_id.to_string(),
                        import_policy: TariffPolicy::Encourage,
                        export_policy: want_exp,
                    },
                ));
            }
        }
    }

    if let Some(dom_book) = world.markets.domestic.get(&polity.id) {
        let intl_book = &world.markets.international;
        for res_id in ["minerals", "energy", "alloys"] {
            let (Some(&dom_p), Some(&intl_p)) =
                (dom_book.prices.get(res_id), intl_book.prices.get(res_id))
            else {
                continue;
            };
            if intl_p.raw() <= 0 {
                continue;
            }
            let (want_imp, want_exp) = if (at_war || existential_emergency) && res_id == "alloys" {
                (TariffPolicy::Encourage, TariffPolicy::Protect)
            } else if res_id == "energy" && plan.subsidize_subsistence_imports {
                (TariffPolicy::Encourage, TariffPolicy::Balanced)
            } else if (dom_p.raw() as i128) * 10_000
                < (intl_p.raw() as i128) * (tariff_protect_ratio_bp as i128)
            {
                (TariffPolicy::Protect, TariffPolicy::Balanced)
            } else if (dom_p.raw() as i128) * 10_000 > (intl_p.raw() as i128) * 12_500 {
                (TariffPolicy::Encourage, TariffPolicy::Protect)
            } else {
                (TariffPolicy::Balanced, TariffPolicy::Balanced)
            };
            let changed = polity
                .fiscal
                .tariffs
                .get(res_id)
                .is_none_or(|c| c.import_policy != want_imp || c.export_policy != want_exp);
            if changed {
                cmds.push((
                    seat.clone(),
                    SeatCommand::SetResourceTariff {
                        resource_id: res_id.to_string(),
                        import_policy: want_imp,
                        export_policy: want_exp,
                    },
                ));
            }
        }
    }

    // 2. City Consumption Tax (`SetCityConsumptionTax` — not blocked by Parliament gate):
    if plan.city_consumption_tax_bp != polity.fiscal.city_consumption_tax_bp {
        cmds.push((
            seat.clone(),
            SeatCommand::SetCityConsumptionTax {
                tax_bp: plan.city_consumption_tax_bp,
                planet_id: None,
            },
        ));
    }

    // 3. Poll Tax Tier & High-Margin Luxury/Consumer Sector Tax (respecting internal grievance headroom & 1A Parliament gate!):
    let max_prov_grievance = world
        .governance
        .regime_book
        .house_grievance_bp
        .iter()
        .filter(|(hid, _)| {
            world
                .governance
                .houses
                .get(*hid)
                .is_some_and(|h| h.polity_id == polity.id)
        })
        .map(|(_, &g)| g)
        .chain(
            world
                .governance
                .regime_book
                .planet_grievance_bp
                .iter()
                .filter(|(pid, _)| {
                    world
                        .galaxy
                        .planets
                        .get(*pid)
                        .is_some_and(|p| p.owner_polity.as_deref() == Some(polity.id.as_str()))
                })
                .map(|(_, &g)| g),
        )
        .max()
        .unwrap_or(0);

    let cur_poll_bp = poll_tax_rate_bp(&world.rules_cfg, polity.fiscal.poll_tax_tier);
    let want_poll_bp = poll_tax_rate_bp(&world.rules_cfg, plan.poll_tax_tier);
    let grievance_blocks_hike = regime == RegimeKind::FeudalEmpire
        && !existential_emergency
        && max_prov_grievance >= world.rules_cfg.pact_join_grievance_bp.saturating_sub(500)
        && want_poll_bp > cur_poll_bp;

    let mut proposed_tax_bill = false;
    if plan.poll_tax_tier != polity.fiscal.poll_tax_tier && !grievance_blocks_hike {
        if regime == RegimeKind::ParliamentaryRepublic && want_poll_bp > cur_poll_bp {
            if has_unconsumed_parliament_mandate(
                world,
                &polity.id,
                "tax_reform",
                None,
                Some(want_poll_bp),
            ) {
                cmds.push((
                    seat.clone(),
                    SeatCommand::SetPollTaxTier {
                        tier: plan.poll_tax_tier,
                    },
                ));
            } else if !has_open_parliament_bill(world, &polity.id, "tax_reform", None) {
                let req_bp = want_poll_bp.max(plan.high_margin_sector_tax_bp);
                cmds.push((
                    seat.clone(),
                    SeatCommand::ProposeParliamentBill {
                        bill_kind: "tax_reform".into(),
                        target_id: None,
                        param_bp: Some(req_bp),
                    },
                ));
                proposed_tax_bill = true;
            }
        } else {
            cmds.push((
                seat.clone(),
                SeatCommand::SetPollTaxTier {
                    tier: plan.poll_tax_tier,
                },
            ));
        }
    }

    // High-margin LuxuryAtelier sector extraction (`<= 2_800 bp` avoids province sector-tax grievance spike!)
    let target_lux_bp = plan.high_margin_sector_tax_bp.min(2_600);
    let cur_lux_bp = polity
        .fiscal
        .sector_tax_bp
        .get(&FirmSector::LuxuryAtelier)
        .copied()
        .unwrap_or_else(|| FirmSector::LuxuryAtelier.default_tax_bp());
    if target_lux_bp != cur_lux_bp && !grievance_blocks_hike {
        if regime == RegimeKind::ParliamentaryRepublic && target_lux_bp > cur_lux_bp {
            // Do not consume the single mandate on sector tax in the same batch as poll tax
            if !proposed_tax_bill
                && plan.poll_tax_tier == polity.fiscal.poll_tax_tier
                && has_unconsumed_parliament_mandate(
                    world,
                    &polity.id,
                    "tax_reform",
                    None,
                    Some(target_lux_bp),
                )
            {
                cmds.push((
                    seat.clone(),
                    SeatCommand::SetSectorTax {
                        sector: FirmSector::LuxuryAtelier,
                        tax_bp: target_lux_bp,
                        planet_id: None,
                    },
                ));
            } else if !proposed_tax_bill
                && !has_open_parliament_bill(world, &polity.id, "tax_reform", None)
            {
                cmds.push((
                    seat.clone(),
                    SeatCommand::ProposeParliamentBill {
                        bill_kind: "tax_reform".into(),
                        target_id: None,
                        param_bp: Some(target_lux_bp),
                    },
                ));
            }
        } else {
            cmds.push((
                seat.clone(),
                SeatCommand::SetSectorTax {
                    sector: FirmSector::LuxuryAtelier,
                    tax_bp: target_lux_bp,
                    planet_id: None,
                },
            ));
        }
    }

    // 4. National Economic Policy, Calibrated Security & Defensive Credit (`SetEconomicPolicy`):
    let max_fatigue = pol_report
        .state
        .planets
        .values()
        .map(|p| p.fatigue_bp)
        .max()
        .unwrap_or(0);
    let active_policy_needed = pol_report.state.applied_month > 0
        || existential_emergency
        || at_war
        || plan.subsidize_subsistence_imports
        || max_fatigue >= 1_800
        || plan.security > Milli::ZERO;
    let cur_plan = pol_report
        .state
        .pending
        .as_ref()
        .unwrap_or(&pol_report.state.active);
    let sec_diff = (plan.security - cur_plan.security).raw().abs();
    if active_policy_needed
        && (cur_plan.mode != plan.mode
            || cur_plan.rates != plan.rates
            || cur_plan.defense_credit != plan.defense_credit
            || sec_diff > Milli::from_int(4).raw())
    {
        cmds.push((
            seat.clone(),
            SeatCommand::SetEconomicPolicy {
                mode: plan.mode,
                rates: Some(plan.rates),
                security: plan.security,
                defense_credit: plan.defense_credit,
            },
        ));
    }

    // 5. Emergency Defense Budget Bill (`1A` Parliament) & War Bond Liquidity (`IssueWarBond`):
    if regime == RegimeKind::ParliamentaryRepublic
        && (existential_emergency
            || (at_war && polity.war_bonds_issued.mul_bp(10_000) >= polity.war_bond_cap.mul_bp(7_000)))
        && !has_unconsumed_parliament_mandate(
            world,
            &polity.id,
            "emergency_defense_budget",
            None,
            None,
        )
        && !has_open_parliament_bill(world, &polity.id, "emergency_defense_budget", None)
    {
        cmds.push((
            seat.clone(),
            SeatCommand::ProposeParliamentBill {
                bill_kind: "emergency_defense_budget".into(),
                target_id: None,
                param_bp: Some(2_500),
            },
        ));
    }

    if plan.war_bond_issue >= Milli::from_int(100) {
        cmds.push((
            seat,
            SeatCommand::IssueWarBond {
                amount: plan.war_bond_issue,
            },
        ));
    }

    cmds
}

// ============================= 4. Admiralty Pitch Review & Tactical Aiming Doctrine =============================

/// True iff `specs` (and optional `layout`) specifically counters the polity's active observed threats
/// (Bio-Swarm thermal/PD sweep, high-penetration anti-armor vs Hegemon/heavy fleets, or PD wall vs boarders).
fn specs_counter_active_threats(
    _world: &WorldV2,
    polity: &PolityState,
    eval: &GeopoliticalSystemEvaluation,
    specs: &crate::v2::types::FrozenShipSpecs,
    layout: Option<&crate::v2::ship_blocks::MacroBlockLayout>,
) -> bool {
    let t_swarm = eval
        .swarm_threat_bp_by_polity
        .get(&polity.id)
        .copied()
        .unwrap_or(0);
    if t_swarm >= SWARM_MULTIPOLAR_CEILING_BP {
        let has_thermal_or_pd = specs.thermal_firepower_milli * 2 >= specs.firepower_milli.max(1)
            || specs.pd_intercept_milli > 0
            || layout.is_some_and(|l| {
                l.blocks.iter().any(|b| {
                    matches!(
                        b.fitout,
                        Some(FitOutKind::PointDefenseArray | FitOutKind::ThermalRadiatorWing)
                    )
                })
            });
        if has_thermal_or_pd {
            return true;
        }
    }

    let at_war = polity
        .diplomacy
        .values()
        .any(|d| matches!(d, DiplomaticState::War { .. }));
    if at_war || eval.hegemon_polity_id.as_deref().is_some_and(|h| h != polity.id) {
        // High penetration / kinetic / heavy PD counter-designs during active wartime or hegemon balancing
        if specs.penetration_milli > 0 && specs.firepower_milli > 0 {
            return true;
        }
    }
    false
}

/// Daily Admiralty prototype pitch review & sea-trial calibration enhanced with counter-threat valuation.
/// Strictly preserves baseline peacetime rejection rules (`ship_pitch::plan_admiralty_daily_commands`)
/// while unlocking rapid counter-threat prototype approval & certification under Swarm/war threats.
pub fn plan_admiralty_counter_threat_pitches_daily(
    world: &WorldV2,
    polity: &PolityState,
    eval: &GeopoliticalSystemEvaluation,
) -> Vec<(Seat, SeatCommand)> {
    let mut base_cmds = ship_pitch::plan_admiralty_daily_commands(world, polity);
    if polity.defeated
        || is_crisis_polity(world, &polity.id)
        || crate::v2::wild_factions::is_wild_faction_polity(&polity.id)
    {
        return Vec::new();
    }

    let seat = Seat::Lord {
        polity_id: polity.id.clone(),
    };
    let treasury = world.ledger.balance(&AccountId::Polity(polity.id.clone()));
    let reserve = crate::v2::public_finance::reserve(world, polity) + Milli::from_int(800);
    let spendable = (treasury - reserve).max(Milli::ZERO);

    // Upgrade rejected/unsettled pitches ONLY when active threats are present AND the design counters them!
    let handled_ids: BTreeSet<String> = base_cmds
        .iter()
        .filter_map(|(_, c)| match c {
            SeatCommand::ReviewBlueprintPitch { pitch_id, .. }
            | SeatCommand::SettleSeaTrialCalibration { pitch_id, .. } => Some(pitch_id.clone()),
            _ => None,
        })
        .collect();

    for (_, cmd) in &mut base_cmds {
        if let SeatCommand::ReviewBlueprintPitch {
            pitch_id,
            decision,
            counter_price,
            overrun_share_bp,
            reason,
        } = cmd
        {
            if decision == "reject" {
                if let Some(prop) = world.contracts.pitch_book.proposals.get(pitch_id) {
                    if prop.predicted_specs.valid
                        && specs_counter_active_threats(
                            world,
                            polity,
                            eval,
                            &prop.predicted_specs,
                            prop.frozen_blueprint.block_layout.as_ref(),
                        )
                    {
                        let max_val = prop
                            .schedule
                            .monopoly_series_unit_price
                            .mul_bp(11_500)
                            .min(spendable.mul_bp_floor(6_500));
                        let scale = prop.hull_class.yard_scale();
                        let berth_and_supply_ready = world.corps.get(&prop.corp_id).is_some_and(|c| {
                            let berths = c.assembly_yards.get(&scale).map(|y| y.berths).unwrap_or(0);
                            let busy = c
                                .shipyard_jobs
                                .iter()
                                .filter(|j| !j.is_in_layup_mooring() && j.yard_scale.unwrap_or(scale) == scale)
                                .count() as u32;
                            if busy >= berths {
                                return false;
                            }
                            let any_firms = world.galaxy.planets.values().any(|p| !p.dev.firms.is_empty());
                            if any_firms && c.blueprints.contains_key(&prop.blueprint_id) {
                                let q = crate::v2::corp_industry::quote_with_advance(
                                    world,
                                    &prop.corp_id,
                                    &prop.blueprint_id,
                                    None,
                                    Some("pitch_prototype"),
                                    crate::v2::types::JitProcurementChannel::AutoCheapest,
                                    prop.current_ask_price.mul_bp_floor(3_500),
                                );
                                q.valid || q.can_stage
                            } else {
                                true
                            }
                        });
                        if max_val >= prop.current_ask_price && prop.current_ask_price.raw() > 0 {
                            if berth_and_supply_ready {
                                *decision = "approve_prototype".to_string();
                                *counter_price = Some(prop.current_ask_price);
                                *overrun_share_bp = Some(prop.cost_overrun_share_bp);
                                *reason = Some("战时反制威胁急需，海军部特批原型立项".to_string());
                            }
                        } else if max_val >= prop.schedule.estimated_direct_cost.mul_bp(11_200) {
                            *decision = "counter_offer".to_string();
                            *counter_price = Some(max_val);
                            *overrun_share_bp = Some(5_000);
                            *reason = Some("海军部按反制威胁战备估值发出紧急还价".to_string());
                        }
                    }
                }
            }
        }
    }

    // Also settle `MinorShortfall` / `RectificationOffered` pitches from human/AI corps when measured specs counter current threats!
    for prop in world.contracts.pitch_book.proposals.values() {
        if prop.target_polity_id != polity.id || handled_ids.contains(&prop.id) {
            continue;
        }
        match &prop.stage {
            PitchStage::SeaTrialCompleted {
                measured_specs,
                outcome: SeaTrialOutcome::MinorShortfall,
                ..
            } => {
                if specs_counter_active_threats(
                    world,
                    polity,
                    eval,
                    measured_specs,
                    prop.frozen_blueprint.block_layout.as_ref(),
                ) {
                    base_cmds.push((
                        seat.clone(),
                        SeatCommand::SettleSeaTrialCalibration {
                            pitch_id: prop.id.clone(),
                            action: "accept_adjusted_budget".into(),
                        },
                    ));
                }
            }
            PitchStage::RectificationOffered {
                adjusted_ceiling_price,
                ..
            } => {
                if let Some(ref rep) = prop.sea_trial_report {
                    if spendable >= *adjusted_ceiling_price
                        && specs_counter_active_threats(
                            world,
                            polity,
                            eval,
                            &rep.measured_specs,
                            prop.frozen_blueprint.block_layout.as_ref(),
                        )
                    {
                        base_cmds.push((
                            seat.clone(),
                            SeatCommand::SettleSeaTrialCalibration {
                                pitch_id: prop.id.clone(),
                                action: "accept_adjusted_budget".into(),
                            },
                        ));
                    }
                }
            }
            _ => {}
        }
    }

    base_cmds
}

fn fleet_has_boarding_capability(world: &WorldV2, fleet: &FleetV2) -> bool {
    for sid in &fleet.ship_ids {
        let marines: i64 = world
            .assets
            .ship_cohorts
            .get(sid)
            .map(|cs| {
                cs.iter()
                    .filter(|c| c.role == ShipCohortRole::Marine && c.persons > 0)
                    .map(|c| c.persons)
                    .sum()
            })
            .unwrap_or(0);
        if marines > 0 {
            return true;
        }
        if let Some((layout, _)) = resolve_ship_macro_state(world, sid) {
            if layout.blocks.iter().any(|b| {
                matches!(
                    b.fitout,
                    Some(FitOutKind::AssaultShuttleHangar | FitOutKind::HeavyMarineBarracks)
                )
            }) {
                return true;
            }
        }
        if let Some(sh) = world.assets.ships.get(sid) {
            if sh.hp_milli > 0 && sh.crew_assigned > sh.specs.crew_min.saturating_add(30) {
                return true;
            }
        }
    }
    false
}

fn ship_is_high_value_boarding_prize(world: &WorldV2, ship: &ShipInstance) -> bool {
    if matches!(ship.specs.hull_class, HullClass::Battleship | HullClass::Cruiser) {
        return true;
    }
    if let Some((layout, _)) = resolve_ship_macro_state(world, &ship.id) {
        if matches!(
            layout.chassis,
            BlockChassisTier::Capital | BlockChassisTier::Titan
        ) || layout
            .blocks
            .iter()
            .any(|b| b.shell == HullShellKind::OpenMegaBay)
        {
            return true;
        }
    }
    false
}

/// Set tactical 5-region aiming doctrine (`SetFleetTargetRegionDoctrine`) and (on daily ticks when
/// `allow_boarding_launch` is true) initiate `LaunchMarineBoardingAssault` on compromised enemy
/// Capital/Titan prizes!
///
/// Authoritative `TargetRegionDoctrine` strings (`regional_combat::TargetRegionDoctrine::as_str()`):
/// - `"weapon_mounts"` against `"void_swarm"` biological broods;
/// - `"point_defense_airlocks"` when preparing `LaunchMarineBoardingAssault` against enemy Capital/Titan hulls;
/// - `"thruster_nozzles"` against fast high-accel / high-evasion kiters;
/// - `"balanced"` otherwise.
pub fn plan_tactical_fleet_aim_and_boarding_commands(
    world: &WorldV2,
    polity: &PolityState,
    eval: &GeopoliticalSystemEvaluation,
    routes: &SovereignRouteTable,
    allow_boarding_launch: bool,
) -> Vec<(Seat, SeatCommand)> {
    let mut cmds = Vec::new();
    if polity.defeated
        || is_crisis_polity(world, &polity.id)
        || crate::v2::wild_factions::is_wild_faction_polity(&polity.id)
    {
        return cmds;
    }
    let seat = Seat::Lord {
        polity_id: polity.id.clone(),
    };

    let active_war_enemies: BTreeSet<&str> = polity
        .diplomacy
        .iter()
        .filter_map(|(oid, d)| matches!(d, DiplomaticState::War { .. }).then_some(oid.as_str()))
        .collect();
    let t_swarm = eval
        .swarm_threat_bp_by_polity
        .get(&polity.id)
        .copied()
        .unwrap_or(0);
    if active_war_enemies.is_empty() && t_swarm < SWARM_UNITY_FRONT_THRESHOLD_BP {
        return cmds;
    }

    let mut claimed_boarding_targets: BTreeSet<String> =
        world.assets.active_boardings.keys().cloned().collect();

    // Pre-aggregate hostile warships ONCE per system (O(ships + fleets * hostile_systems), 100% bit-exact!).
    struct HostileSysAgg<'a> {
        has_swarm: bool,
        enemy_accel_sum: i128,
        enemy_evasion_sum: i128,
        enemy_cnt: i128,
        has_capital_prize: bool,
        prize_ships: Vec<(&'a str, i64, &'a str)>, // (ship_id, val, owner_polity)
    }
    let mut hostile_by_sys: BTreeMap<&str, HostileSysAgg<'_>> = BTreeMap::new();
    for ship in world.assets.ships.values() {
        if ship.hp_milli <= 0 || !is_warship(ship.specs.hull_class) {
            continue;
        }
        let OwnerId::Polity(ref ep) = ship.owner else {
            continue;
        };
        let is_crisis = is_crisis_polity(world, ep);
        let is_war_enemy = active_war_enemies.contains(ep.as_str());
        let is_hostile =
            is_war_enemy || (t_swarm >= SWARM_UNITY_FRONT_THRESHOLD_BP && is_crisis);
        if !is_hostile {
            continue;
        }
        let Some(ship_sys) = (match &ship.location {
            LocationId::System(s) | LocationId::Depot(s) => Some(s.as_str()),
            _ => None,
        }) else {
            continue;
        };
        let agg = hostile_by_sys.entry(ship_sys).or_insert_with(|| HostileSysAgg {
            has_swarm: false,
            enemy_accel_sum: 0,
            enemy_evasion_sum: 0,
            enemy_cnt: 0,
            has_capital_prize: false,
            prize_ships: Vec::new(),
        });
        if is_crisis {
            agg.has_swarm = true;
            continue;
        }
        agg.enemy_accel_sum += ship.specs.accel_milli.max(1) as i128;
        agg.enemy_evasion_sum += i128::from(ship.specs.evasion_bp);
        agg.enemy_cnt += 1;
        if !crate::v2::wild_factions::is_wild_faction_polity(ep)
            && ship_is_high_value_boarding_prize(world, ship)
        {
            agg.has_capital_prize = true;
            if allow_boarding_launch && is_war_enemy {
                let val = ship.specs.max_hp_milli + ship.specs.firepower_milli * 4;
                agg.prize_ships.push((ship.id.as_str(), val, ep.as_str()));
            }
        }
    }

    for fleet in polity.fleets.values() {
        if fleet.owner_house.is_some() || fleet.ship_ids.is_empty() {
            continue;
        }
        let focus_sys = fleet
            .route
            .last()
            .map(String::as_str)
            .unwrap_or(fleet.system_id.as_str());

        // Compute own fleet average acceleration (`accel_milli`):
        let mut own_accel_sum: i128 = 0;
        let mut own_cnt: i128 = 0;
        for sid in &fleet.ship_ids {
            if let Some(sh) = world.assets.ships.get(sid) {
                if sh.hp_milli > 0 {
                    own_accel_sum += sh.specs.accel_milli.max(1) as i128;
                    own_cnt += 1;
                }
            }
        }
        if own_cnt == 0 {
            continue;
        }
        let own_avg_accel = own_accel_sum / own_cnt;
        let any_own_ship_being_boarded = fleet
            .ship_ids
            .iter()
            .any(|sid| world.assets.active_boardings.contains_key(sid));
        let can_board = !any_own_ship_being_boarded && fleet_has_boarding_capability(world, fleet);

        // Inspect pre-aggregated hostile systems within <= 2 hops of `focus_sys` (100% bit-exact!).
        let mut facing_swarm = eval.swarm_systems.contains(focus_sys)
            || eval.swarm_systems.contains(&fleet.system_id);
        let mut enemy_has_capital_prize = false;
        let mut enemy_accel_sum: i128 = 0;
        let mut enemy_evasion_sum: i128 = 0;
        let mut enemy_cnt: i128 = 0;
        let mut same_sys_compromised_prize: Option<(i64, String)> = None;

        for (&ship_sys, agg) in &hostile_by_sys {
            let near = ship_sys == fleet.system_id
                || ship_sys == focus_sys
                || routes.hops(focus_sys, ship_sys).is_some_and(|h| h <= 2);
            if !near {
                continue;
            }
            if agg.has_swarm {
                facing_swarm = true;
            }
            enemy_accel_sum += agg.enemy_accel_sum;
            enemy_evasion_sum += agg.enemy_evasion_sum;
            enemy_cnt += agg.enemy_cnt;
            if agg.has_capital_prize {
                enemy_has_capital_prize = true;
                if allow_boarding_launch
                    && can_board
                    && fleet.travel_days_left == 0
                    && ship_sys == fleet.system_id
                {
                    for &(ship_id, val, _ep) in &agg.prize_ships {
                        if !claimed_boarding_targets.contains(ship_id)
                            && check_target_compromised_for_boarding(world, ship_id).is_some()
                        {
                            if same_sys_compromised_prize
                                .as_ref()
                                .is_none_or(|(bv, _)| val > *bv)
                            {
                                same_sys_compromised_prize = Some((val, ship_id.to_string()));
                            }
                        }
                    }
                }
            }
        }

        if !facing_swarm && enemy_cnt == 0 && t_swarm >= SWARM_UNITY_FRONT_THRESHOLD_BP {
            facing_swarm = true;
        }

        let desired_doc = if any_own_ship_being_boarded {
            TargetRegionDoctrine::Balanced
        } else if facing_swarm {
            TargetRegionDoctrine::WeaponMounts
        } else if can_board && enemy_has_capital_prize {
            TargetRegionDoctrine::PointDefenseAirlocks
        } else if enemy_cnt > 0 {
            let enemy_avg_accel = enemy_accel_sum / enemy_cnt;
            let enemy_avg_evasion = enemy_evasion_sum / enemy_cnt;
            let enemy_is_fast_kiter = enemy_avg_accel * 10_000 >= own_avg_accel * 11_200
                || enemy_avg_accel >= 9_000
                || enemy_avg_evasion >= 1_800;
            if enemy_is_fast_kiter {
                TargetRegionDoctrine::ThrusterNozzles
            } else {
                TargetRegionDoctrine::Balanced
            }
        } else {
            TargetRegionDoctrine::Balanced
        };

        let cur_doc = world
            .assets
            .fleet_aim_doctrines
            .get(&fleet.id)
            .copied()
            .unwrap_or(TargetRegionDoctrine::Balanced);
        if cur_doc != desired_doc {
            cmds.push((
                seat.clone(),
                SeatCommand::SetFleetTargetRegionDoctrine {
                    fleet_id: fleet.id.clone(),
                    target_region: desired_doc.as_str().to_string(),
                },
            ));
        }

        if let Some((_, prize_ship_id)) = same_sys_compromised_prize {
            claimed_boarding_targets.insert(prize_ship_id.clone());
            cmds.push((
                seat.clone(),
                SeatCommand::LaunchMarineBoardingAssault {
                    attacker_fleet_id: fleet.id.clone(),
                    target_ship_id: prize_ship_id,
                },
            ));
        }
    }

    cmds
}

// ============================= 5. Unit & Integration Tests (Phase 5B Gate) =============================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::v2::ai::{plan_month_ai, react_daily, V2AiWeights};
    use crate::v2::engine::{apply_command, new_world_v2, step_day_v2};
    use crate::v2::military::compute_frozen_blueprint_specs;
    use crate::v2::rebellion_regime::{
        bump_planet_grievance, transition_polity_to_parliamentary_republic,
        update_underground_pacts_for_polity, PactLeaderKind, PactWarGoal, UndergroundPact,
    };
    use crate::v2::regional_shipyards::{
        RegionalShipyard, RegionalYardSpecialization,
    };
    use crate::v2::ship_cohorts::embark_persons_to_ship;
    use crate::v2::types::{
        CommandEnvelope, ControllerKind, FleetDoctrine, GalaxySpec, GovCandidate, Governor,
        PlanetDistrictKind, PlanetPopPool, V2RulesConfig, Vic3FiscalPolicy, DAYS_PER_MONTH_V2,
    };

    fn apply_ai_cmds(world: &mut WorldV2, cmds: Vec<(Seat, SeatCommand)>) -> Vec<String> {
        let mut applied = Vec::new();
        for (seat, cmd) in cmds {
            assert!(
                cmd.allowed_for(&seat),
                "disallowed command {:?} for {:?}",
                cmd,
                seat
            );
            let kind = cmd.kind_name().to_string();
            let seq = world.last_applied_seq + 1;
            let rec = apply_command(
                world,
                &CommandEnvelope {
                    room_id: world.room_id.clone(),
                    server_seq: seq,
                    seat,
                    nonce: seq,
                    target_day: Some(world.clock.day),
                    cmd,
                },
            );
            assert!(rec.ok, "AI command `{kind}` rejected: {}", rec.message);
            applied.push(kind);
        }
        world.ledger.verify_invariants().unwrap();
        applied
    }

    fn add_test_warships(
        world: &mut WorldV2,
        polity_id: &str,
        fleet_id: &str,
        system_id: &str,
        hull: HullClass,
        count: usize,
        tier: u8,
    ) -> Vec<String> {
        let specs = compute_frozen_blueprint_specs(hull, tier, tier, tier, 1, "proc_standard");
        let cap_pl = world.polities[polity_id].capital_planet_id.clone();
        let mut ship_ids = Vec::new();
        for idx in 0..count {
            let sid = world.ids.alloc("tshp");
            let crew = if polity_id == VOID_SWARM_POLITY_ID {
                specs.crew_nominal
            } else {
                0
            };
            world
                .assets
                .register_ship(ShipInstance {
                    id: sid.clone(),
                    name: format!("{polity_id}-{hull:?}-{idx}"),
                    owner: OwnerId::Polity(polity_id.to_string()),
                    blueprint_id: "bp_corvette_mk1".into(),
                    specs: specs.clone(),
                    hp_milli: specs.max_hp_milli,
                    crew_assigned: crew,
                    training_bp: 10_000,
                    remaining_dv_milli: specs.delta_v_milli,
                    fuel_ratio_bp: 10_000,
                    supply_ratio_bp: 10_000,
                    location: LocationId::System(system_id.to_string()),
                    fleet_id: Some(fleet_id.to_string()),
                    damage_remainder: 0,
                    age_months: 0,
                    origin: None,
                })
                .unwrap();
            if polity_id != VOID_SWARM_POLITY_ID {
                if let Some(pool) = world
                    .polities
                    .get_mut(polity_id)
                    .and_then(|p| p.pop_pools.get_mut(&cap_pl))
                {
                    let need = i64::from(specs.crew_nominal);
                    if pool.naval_reserve_persons < need {
                        let shift = (need - pool.naval_reserve_persons).min(pool.civilian_persons);
                        pool.civilian_persons -= shift;
                        pool.naval_reserve_persons += shift;
                    }
                }
                let avail = world.polities[polity_id].pop_pools[&cap_pl].naval_reserve_persons;
                let embark = avail.min(i64::from(specs.crew_nominal));
                if embark > 0 {
                    embark_persons_to_ship(
                        world,
                        polity_id,
                        &cap_pl,
                        &sid,
                        ShipCohortRole::NavalCrew,
                        embark,
                    )
                    .unwrap();
                }
            }
            ship_ids.push(sid);
        }

        let pol = world.polities.get_mut(polity_id).unwrap();
        let entry = pol.fleets.entry(fleet_id.to_string()).or_insert_with(|| FleetV2 {
            id: fleet_id.to_string(),
            name: format!("{polity_id}主力舰队"),
            owner_polity: polity_id.to_string(),
            owner_house: None,
            system_id: system_id.to_string(),
            route: Vec::new(),
            travel_days_left: 0,
            ship_ids: Vec::new(),
            doctrine: FleetDoctrine::BattleLine,
            retreat_threshold_bp: 2_500,
        });
        entry.ship_ids.extend(ship_ids.clone());
        ship_ids
    }

    fn establish_mutual_contact_all(world: &mut WorldV2) {
        let pids: Vec<String> = world.polities.keys().cloned().collect();
        for sys in world.galaxy.systems.values_mut() {
            for pid in &pids {
                if pid != VOID_SWARM_POLITY_ID {
                    sys.surveyed_by.insert(pid.clone());
                }
            }
        }
    }

    // (a) Anti-Hegemon Balancing Coalition: when 1 of 5+ polities holds >= 35% galaxy power,
    //     non-hegemons stop fighting each other and form a containment coalition against the hegemon!
    #[test]
    fn test_anti_hegemon_balancing_coalition_stops_infighting_and_contains_hegemon() {
        let spec = GalaxySpec {
            map_seed: "p5b_hegemon_5civ".into(),
            system_count: 60,
            empire_count: 5,
            use_static_test_map: false,
        };
        let mut w = new_world_v2(
            "room_p5b_heg".into(),
            &spec,
            "霸权帝国".into(),
            "星铸重工".into(),
            true,
            true,
            V2RulesConfig::default(),
        )
        .unwrap();
        w.clock.day = 18 * DAYS_PER_MONTH_V2;
        establish_mutual_contact_all(&mut w);

        // Make empire_0 a Hegemon (~42% galaxy composite power >= 35%) with 3 Tier-2 Battleships,
        // while empire_1..empire_4 hold ~14.5% each (combined ~58% >= 85% of empire_0's power!).
        let cap0 = w.polities["empire_0"].capital_system_id.clone();
        add_test_warships(&mut w, "empire_0", "flt_heg_bb", &cap0, HullClass::Battleship, 3, 2);
        for k in 1..5 {
            let pid = format!("empire_{k}");
            let csys = w.polities[&pid].capital_system_id.clone();
            add_test_warships(&mut w, &pid, &format!("flt_m{k}"), &csys, HullClass::Cruiser, 2, 2);
        }

        // Put two non-hegemons (`empire_1` and `empire_2`) in an active bilateral war!
        crate::v2::military::set_diplomacy(&mut w, "empire_1", "empire_2", "declare_war").unwrap();
        assert!(matches!(
            w.polities["empire_1"].diplomacy.get("empire_2"),
            Some(DiplomaticState::War { .. })
        ));

        let eval = evaluate_geopolitical_system(&w);
        let heg_share = eval.power_by_polity["empire_0"].power_share_bp;
        assert!(
            heg_share >= 3_500,
            "empire_0 must hold >= 35% power share, got {heg_share} bp"
        );
        assert_eq!(eval.hegemon_polity_id.as_deref(), Some("empire_0"));
        assert!(
            eval.b2_coalition_ready_to_contain,
            "B2 stable-set coalition must clear 85% containment threshold: {:?}",
            eval.b2_balancing_coalition
        );
        assert!(eval.b2_balancing_coalition.len() >= 3);

        let weights = V2AiWeights::default();
        let cmds = plan_month_ai(&w, &weights);

        // Non-hegemons empire_1 & empire_2 must offer peace to each other, sign trade_pacts,
        // and coalition members must declare containment war against empire_0!
        assert!(
            cmds.iter().any(|(s, c)| {
                matches!(s, Seat::Lord { polity_id } if polity_id == "empire_1" || polity_id == "empire_2")
                    && matches!(c, SeatCommand::SetDiplomacy { target_polity, action }
                        if (target_polity == "empire_1" || target_polity == "empire_2") && action == "offer_peace")
            }),
            "Warring non-hegemons must offer bilateral peace when Hegemon >= 35% emerges"
        );
        let containment_declarations = cmds
            .iter()
            .filter(|(s, c)| {
                matches!(s, Seat::Lord { polity_id } if polity_id != "empire_0")
                    && matches!(c, SeatCommand::SetDiplomacy { target_polity, action }
                        if target_polity == "empire_0" && action == "declare_war")
            })
            .count();
        assert!(
            containment_declarations >= 2,
            "At least 2 B2 coalition members must synchronize war declarations against empire_0, got {containment_declarations}"
        );

        // Apply commands cleanly and verify post-state!
        for (seat, cmd) in cmds {
            let seq = w.last_applied_seq + 1;
            let room_id = w.room_id.clone();
            let day = w.clock.day;
            let _ = apply_command(
                &mut w,
                &CommandEnvelope {
                    room_id,
                    server_seq: seq,
                    seat,
                    nonce: seq,
                    target_day: Some(day),
                    cmd,
                },
            );
        }
        w.ledger.verify_invariants().unwrap();
        assert!(
            !matches!(
                w.polities["empire_1"].diplomacy.get("empire_2"),
                Some(DiplomaticState::War { .. })
            ),
            "Inter-minor war between empire_1 and empire_2 must have ended!"
        );
        assert!(
            matches!(
                w.polities["empire_1"].diplomacy.get("empire_2"),
                Some(DiplomaticState::TradePact)
            ),
            "Non-hegemons should form TradePact!"
        );
        let at_war_with_hegemon = (1..5)
            .filter(|k| {
                matches!(
                    w.polities[&format!("empire_{k}")].diplomacy.get("empire_0"),
                    Some(DiplomaticState::War { .. })
                )
            })
            .count();
        assert!(at_war_with_hegemon >= 2);
    }

    // (b) Anti-Swarm Unity & Post-Swarm Re-Fracturing: active `"void_swarm"` crisis causes warring
    //     human polities to offer peace, sign `trade_pact`s, open `arms_export` charter, and dispatch
    //     fleets toward swarm systems; defeating `"void_swarm"` restores multipolar/balancing competition!
    #[test]
    fn test_anti_swarm_pan_galactic_unity_and_post_swarm_refracturing() {
        let spec = GalaxySpec {
            map_seed: "p5b_swarm_unity".into(),
            system_count: 60,
            empire_count: 5,
            use_static_test_map: false,
        };
        let mut w = new_world_v2(
            "room_p5b_swarm".into(),
            &spec,
            "人类第一帝国".into(),
            "天穹造船".into(),
            true,
            true,
            V2RulesConfig::default(),
        )
        .unwrap();
        w.clock.day = 24 * DAYS_PER_MONTH_V2;
        w.charter.arms_export = false;
        establish_mutual_contact_all(&mut w);

        // Give all human empires healthy warships and put empire_0 <-> empire_1 & empire_2 <-> empire_3 at War!
        for k in 0..5 {
            let pid = format!("empire_{k}");
            let csys = w.polities[&pid].capital_system_id.clone();
            add_test_warships(&mut w, &pid, &format!("flt_hum_{k}"), &csys, HullClass::Cruiser, 2, 2);
        }
        crate::v2::military::set_diplomacy(&mut w, "empire_0", "empire_1", "declare_war").unwrap();
        crate::v2::military::set_diplomacy(&mut w, "empire_2", "empire_3", "declare_war").unwrap();

        // Spawn active `"void_swarm"` crisis faction occupying an outer neutral system!
        let hive_sys = w
            .galaxy
            .systems
            .values()
            .find(|s| s.owner_polity.is_none())
            .unwrap()
            .id
            .clone();
        w.galaxy.systems.get_mut(&hive_sys).unwrap().occupied_by = Some(VOID_SWARM_POLITY_ID.into());

        let mut swarm_dip = BTreeMap::new();
        for k in 0..5 {
            let pid = format!("empire_{k}");
            swarm_dip.insert(pid.clone(), DiplomaticState::War { war_score_bp: 0 });
            w.polities
                .get_mut(&pid)
                .unwrap()
                .diplomacy
                .insert(VOID_SWARM_POLITY_ID.into(), DiplomaticState::War { war_score_bp: 0 });
        }
        w.polities.insert(
            VOID_SWARM_POLITY_ID.into(),
            PolityState {
                id: VOID_SWARM_POLITY_ID.into(),
                name: "噬星母巢虫群".into(),
                color: "#7e22ce".into(),
                is_player_lord: false,
                controller: ControllerKind::Ai {
                    profile: "void_swarm".into(),
                },
                capital_system_id: hive_sys.clone(),
                capital_planet_id: String::new(),
                war_bonds_issued: Milli::ZERO,
                war_bond_cap: Milli::ZERO,
                fiscal: Vic3FiscalPolicy::default(),
                diplomacy: swarm_dip,
                pop_pools: BTreeMap::new(),
                fleets: BTreeMap::new(),
                last_monthly_tax_revenue: Milli::ZERO,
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
        add_test_warships(
            &mut w,
            VOID_SWARM_POLITY_ID,
            "flt_brood_1",
            &hive_sys,
            HullClass::Battleship,
            6,
            3,
        );

        let eval = evaluate_geopolitical_system(&w);
        assert!(eval.swarm_active);
        for k in 0..5 {
            let pid = format!("empire_{k}");
            assert!(eval.swarm_threat_bp_by_polity[&pid] >= SWARM_UNITY_FRONT_THRESHOLD_BP);
            assert_eq!(
                classify_polity_equilibrium(&eval, &pid),
                GeopoliticalEquilibrium::PanGalacticAntiSwarmFront
            );
        }

        let weights = V2AiWeights::default();
        let cmds = plan_month_ai(&w, &weights);

        // Verify `"void_swarm"` itself emits ZERO sovereign AI commands!
        assert!(!cmds
            .iter()
            .any(|(s, _)| matches!(s, Seat::Lord { polity_id } if polity_id == VOID_SWARM_POLITY_ID)));

        // Verify ProposeCharter(arms_export: true) & MoveFleet toward swarm & WeaponMounts doctrine!
        assert!(
            cmds.iter().any(|(_, c)| matches!(
                c,
                SeatCommand::ProposeCharter { arms_export: true, .. }
            )),
            "Swarm crisis must trigger ProposeCharter(arms_export=true)"
        );
        assert!(
            cmds.iter()
                .any(|(_, c)| matches!(c, SeatCommand::MoveFleet { .. })),
            "Human civilizations must route expeditionary fleets toward Swarm systems"
        );
        assert!(
            cmds.iter().any(|(_, c)| matches!(
                c,
                SeatCommand::SetFleetTargetRegionDoctrine { target_region, .. }
                    if target_region == "weapon_mounts"
            )),
            "Human fleets must adopt weapon_mounts aiming doctrine against Bio-Swarm broods"
        );

        for (seat, cmd) in cmds {
            let seq = w.last_applied_seq + 1;
            let room_id = w.room_id.clone();
            let day = w.clock.day;
            let _ = apply_command(
                &mut w,
                &CommandEnvelope {
                    room_id,
                    server_seq: seq,
                    seat,
                    nonce: seq,
                    target_day: Some(day),
                    cmd,
                },
            );
        }
        // Next monthly pass lets AI Corp accept the pending `arms_export: true` charter proposal!
        let cmds_m2 = plan_month_ai(&w, &weights);
        for (seat, cmd) in cmds_m2 {
            let seq = w.last_applied_seq + 1;
            let room_id = w.room_id.clone();
            let day = w.clock.day;
            let _ = apply_command(
                &mut w,
                &CommandEnvelope {
                    room_id,
                    server_seq: seq,
                    seat,
                    nonce: seq,
                    target_day: Some(day),
                    cmd,
                },
            );
        }
        w.ledger.verify_invariants().unwrap();
        assert!(w.charter.arms_export, "Charter arms_export must be opened");
        for a in 0..5 {
            for b in (a + 1)..5 {
                let pa = format!("empire_{a}");
                let pb = format!("empire_{b}");
                assert_eq!(
                    w.polities[&pa].diplomacy.get(&pb),
                    Some(&DiplomaticState::TradePact),
                    "All surviving human polities ({pa}, {pb}) must have stopped fighting and signed TradePact!"
                );
            }
        }

        // Now purge/defeat `"void_swarm"` and give `empire_0` post-war hegemonic fleet superiority:
        w.polities.get_mut(VOID_SWARM_POLITY_ID).unwrap().defeated = true;
        w.galaxy.systems.get_mut(&hive_sys).unwrap().occupied_by = None;
        let swarm_sids: Vec<String> = w
            .assets
            .ships
            .iter()
            .filter(|(_, s)| s.owner == OwnerId::Polity(VOID_SWARM_POLITY_ID.into()))
            .map(|(id, _)| id.clone())
            .collect();
        for sid in swarm_sids {
            w.assets.ships.remove(&sid);
        }
        let cap0 = w.polities["empire_0"].capital_system_id.clone();
        add_test_warships(&mut w, "empire_0", "flt_postwar_heg", &cap0, HullClass::Battleship, 8, 3);

        let eval_after = evaluate_geopolitical_system(&w);
        assert!(!eval_after.swarm_active, "Swarm threat must drop to 0 after defeat");
        assert_eq!(eval_after.swarm_threat_bp_by_polity["empire_1"], 0);
        assert_eq!(
            classify_polity_equilibrium(&eval_after, "empire_1"),
            GeopoliticalEquilibrium::AntiHegemonBalancingCoalition,
            "Post-swarm galaxy must immediately re-fracture out of Anti-Swarm unity into balancing/rivalry!"
        );
    }

    // (b2) Multipolar Frontier Governance-Mode Optimization (`direct_rule` vs `appointed_gov` vs `feudal_fief`):
    #[test]
    fn test_multipolar_frontier_expansion_chooses_optimal_governance_mode() {
        let spec = GalaxySpec {
            map_seed: "p5b_frontier_modes".into(),
            system_count: 48,
            empire_count: 4,
            use_static_test_map: false,
        };
        let mut w = new_world_v2(
            "room_p5b_frontier".into(),
            &spec,
            "拓荒皇室".into(),
            "星港集团".into(),
            true,
            true,
            V2RulesConfig::default(),
        )
        .unwrap();
        let pid = w.player_polity_id.clone();
        let cap_sys = w.polities[&pid].capital_system_id.clone();

        // Ensure an adjacent neutral system has an uncolonized habitable planet and is surveyed.
        let adj_sys = w.galaxy.systems[&cap_sys].neighbors[0].clone();
        w.galaxy.systems.get_mut(&adj_sys).unwrap().owner_polity = None;
        w.galaxy
            .systems
            .get_mut(&adj_sys)
            .unwrap()
            .surveyed_by
            .insert(pid.clone());
        let hab_pid = if let Some(existing) = w.galaxy.systems[&adj_sys]
            .planet_ids
            .iter()
            .find(|pl_id| w.galaxy.planets[*pl_id].habitable)
            .cloned()
        {
            w.galaxy.planets.get_mut(&existing).unwrap().owner_polity = None;
            w.galaxy.planets.get_mut(&existing).unwrap().stage = ColonizationStage::Claimed;
            existing
        } else {
            let new_pid = "pl_test_frontier_hab".to_string();
            let mut pl = w.galaxy.planets[&w.polities[&pid].capital_planet_id].clone();
            pl.id = new_pid.clone();
            pl.system_id = adj_sys.clone();
            pl.owner_polity = None;
            pl.stage = ColonizationStage::Claimed;
            pl.population = 0;
            w.galaxy.planets.insert(new_pid.clone(), pl);
            w.galaxy
                .systems
                .get_mut(&adj_sys)
                .unwrap()
                .planet_ids
                .push(new_pid.clone());
            new_pid
        };

        let routes = SovereignRouteTable::build(&w);

        // Case 1: Expand direct_domain_base_limit to 2, clear candidates & families -> 1-hop `direct_rule` wins!
        w.rules_cfg.direct_domain_base_limit = 2;
        w.governance.candidates.clear();
        w.ledger.exchange.families.clear();
        let choice_direct =
            choose_optimal_frontier_settlement(&w, &w.polities[&pid], &routes, Milli::from_int(3_000))
                .unwrap();
        assert_eq!(choice_direct.planet_id, hab_pid);
        assert_eq!(choice_direct.mode, "direct_rule");

        // Case 2: `direct_domain_base_limit = 1` (at cap!) +funded unlanded noble family -> `feudal_fief` wins!
        w.rules_cfg.direct_domain_base_limit = 1;
        w.ledger
            .exchange
            .families
            .insert("fam_frontier_1".into(), "北境侯府".into());
        w.ledger
            .transfer(
                AccountId::Households(pid.clone()),
                AccountId::NobleHouse("fam_frontier_1".into()),
                Milli::from_int(1_400),
                "test_seed_family",
                None,
            )
            .unwrap();
        let choice_fief =
            choose_optimal_frontier_settlement(&w, &w.polities[&pid], &routes, Milli::from_int(3_000))
                .unwrap();
        assert_eq!(choice_fief.mode, "feudal_fief");
        assert_eq!(choice_fief.house_id.as_deref(), Some("fam_frontier_1"));

        // Case 3: Transition to `ParliamentaryRepublic` (feudal fiefs prohibited!) with an elite governor candidate -> `appointed_gov` wins!
        transition_polity_to_parliamentary_republic(&mut w, &pid, "测试改制共和").unwrap();
        w.governance.candidates.push(GovCandidate {
            id: "cand_rep_1".into(),
            name: "顾景行".into(),
            ability_bp: 9_200,
            greed_bp: 2_200,
            trait_hint: "干练".into(),
            expected_salary: Milli::from_int(18),
        });
        let choice_gov =
            choose_optimal_frontier_settlement(&w, &w.polities[&pid], &routes, Milli::from_int(3_000))
                .unwrap();
        assert_eq!(choice_gov.mode, "appointed_gov");
        assert_eq!(choice_gov.candidate_id.as_deref(), Some("cand_rep_1"));
    }

    // (c) Divide-and-Rule: Sovereign AI targets the sole bottleneck industrial/shipyard province
    //     to shatter a 4-pillar closed-loop revolt at minimum fiscal cost!
    #[test]
    fn test_stackelberg_divide_and_rule_targets_bottleneck_industrial_shipyard_province() {
        let spec = GalaxySpec {
            map_seed: "p5b_divide_and_rule".into(),
            system_count: 32,
            empire_count: 2,
            use_static_test_map: false,
        };
        let mut w = new_world_v2(
            "room_p5b_dar".into(),
            &spec,
            "中央皇室".into(),
            "帝国重工".into(),
            true,
            true,
            V2RulesConfig::default(),
        )
        .unwrap();
        let pid = w.player_polity_id.clone();
        let cap_pl = w.polities[&pid].capital_planet_id.clone();

        // Pick 4 non-capital systems/planets and make them operational governor provinces of `pid`:
        // 3 redundant raw-material + garrison backwaters (`raw_0..2`) and 1 sole heavy industrial + shipyard hub (`hub_3`)!
        let mut prov_planets: Vec<String> = Vec::new();
        for sys in w.galaxy.systems.values_mut() {
            if sys.id == w.polities[&pid].capital_system_id || prov_planets.len() >= 4 {
                continue;
            }
            if sys.owner_polity.is_some() {
                continue;
            }
            sys.owner_polity = Some(pid.clone());
            let pl_id = if let Some(first) = sys.planet_ids.first().cloned() {
                first
            } else {
                continue;
            };
            prov_planets.push(pl_id);
        }
        assert_eq!(prov_planets.len(), 4);

        for (idx, pl_id) in prov_planets.iter().enumerate() {
            let sys_id = w.galaxy.planets[pl_id].system_id.clone();
            let pl = w.galaxy.planets.get_mut(pl_id).unwrap();
            pl.habitable = true;
            pl.owner_polity = Some(pid.clone());
            pl.stage = ColonizationStage::Operational;
            pl.population = 1_200;
            pl.dev.districts.clear();
            pl.dev.buildings.clear();
            pl.dev.firms.clear();

            if idx < 3 {
                // Redundant raw subsistence + local garrison backwater (0 foundries, 0 shipyards!)
                pl.dev.districts.insert(PlanetDistrictKind::Mining, 2);
                pl.dev.districts.insert(PlanetDistrictKind::Energy, 2);
                pl.dev.districts.insert(PlanetDistrictKind::Agri, 2);
            } else {
                // Sole industrial & regional-shipyard bottleneck hub!
                pl.dev.districts.insert(PlanetDistrictKind::City, 4);
                pl.dev.districts.insert(PlanetDistrictKind::Mining, 2);
                pl.dev.buildings.extend([
                    PlanetBuildingKind::AlloyFoundry,
                    PlanetBuildingKind::AlloyFoundry,
                    PlanetBuildingKind::HiTechFab,
                    PlanetBuildingKind::HiTechFab,
                ]);
            }

            w.polities.get_mut(&pid).unwrap().pop_pools.insert(
                pl_id.clone(),
                PlanetPopPool {
                    civilian_persons: 11_500,
                    naval_reserve_persons: 500,
                    ..Default::default()
                },
            );
            let gov_id = format!("gov_dar_{idx}");
            w.governance.governors.insert(
                gov_id.clone(),
                Governor {
                    id: gov_id.clone(),
                    polity_id: pid.clone(),
                    name: format!("总督{idx}"),
                    planet_id: pl_id.clone(),
                    appointed_month: 0,
                    term_end_month: 36,
                    death_month: 999,
                    greed_bp: 1_400,
                    ability_bp: 7_800,
                    loyalty_bp: 4_600,
                    proven_illicit: Milli::ZERO,
                    cumulative_skim: Milli::ZERO,
                    last_month_skim: Milli::ZERO,
                    audited_reveal_month: None,
                },
            );
            let mut rec = w.governance.planets[&cap_pl].clone();
            rec.planet_id = pl_id.clone();
            rec.governance = PlanetGovernance::AppointedGov {
                gov_id,
                salary: Milli::from_int(20),
                local_retention_bp: 1_200,
            };
            rec.last_tax_gross = Milli::from_int(140);
            w.governance.planets.insert(pl_id.clone(), rec);

            // Push all 4 provinces just above PACT_JOIN_GRIEVANCE_THRESHOLD_BP (5,200 -> 5,450 bp)
            bump_planet_grievance(&mut w, pl_id, 5_450, "战时重税积怨");

            // Give raw_0 a local defense warship so Pillar 4 (`has_armed_forces`) holds even without hub_3!
            if idx == 0 {
                add_test_warships(&mut w, &pid, "flt_prov_local", &sys_id, HullClass::Corvette, 2, 1);
            }
        }

        let hub_planet_id = prov_planets[3].clone();
        let all_set: BTreeSet<String> = prov_planets.iter().cloned().collect();
        let before_loop = evaluate_closed_loop_status(&w, &pid, &all_set, &BTreeSet::new());
        assert!(
            before_loop.is_complete(),
            "All 4 dissatisfied provinces together must complete the 4-pillar closed loop: {before_loop:?}"
        );

        // Verify bottleneck solver pinpoints `hub_planet_id` (breaking BOTH refined_industry & shipbuilding)!
        let plan =
            compute_bottleneck_divide_and_rule(&w, &w.polities[&pid], Milli::from_int(2_000))
                .expect("must produce bottleneck divide-and-rule plan");
        assert_eq!(
            plan.planet_id, hub_planet_id,
            "Sovereign AI must target the sole industrial/shipyard bottleneck province rather than backwaters!"
        );
        assert!(plan.breaks_complete_loop);
        assert!(plan.pillars_broken >= 2);

        // Execute Sovereign AI internal governance commands -> verify AuditPlanet + SetGovernorRetention on `hub_planet_id`!
        let eval = evaluate_geopolitical_system(&w);
        let mut spendable = Milli::from_int(2_000);
        let cmds = plan_stackelberg_internal_governance(&w, &w.polities[&pid], &eval, &mut spendable);
        assert!(
            cmds.iter().any(|(_, c)| matches!(
                c,
                SeatCommand::AuditPlanet { planet_id, .. } if planet_id == &hub_planet_id
            )),
            "Sovereign AI must dispatch AuditPlanet counter-intelligence on high-risk industrial hub: {cmds:?}"
        );
        assert!(
            cmds.iter().any(|(_, c)| matches!(
                c,
                SeatCommand::SetGovernorRetention { planet_id, local_retention_bp }
                    if planet_id == &hub_planet_id && *local_retention_bp >= 3_500
            )),
            "Sovereign AI must raise retention on bottleneck hub: {cmds:?}"
        );
        apply_ai_cmds(&mut w, cmds);

        // Because `SetGovernorRetention >= 3_500` drops `hub_planet_id` grievance by -450 bp (5,450 -> 5,000 < 5,200),
        // running `update_underground_pacts_for_polity` leaves ONLY the 3 raw-material backwaters above 5,200 bp,
        // shattering the 4-pillar closed loop!
        update_underground_pacts_for_polity(&mut w, &pid);
        for pact in w.governance.regime_book.underground_pacts.values() {
            if pact.polity_id == pid {
                assert!(
                    !pact.member_planets.contains(&hub_planet_id),
                    "Pacified industrial hub must drop out of underground pact!"
                );
                assert!(
                    !pact.closed_loop_checklist.is_complete(),
                    "Remaining raw-material backwaters cannot complete 4-pillar rebellion closed loop!"
                );
                assert_ne!(pact.stage, UndergroundPactStage::ClosedLoopReady);
            }
        }
    }

    // (c2) Strategic Governor Shipyard Shutdown & Crisis Reopening:
    #[test]
    fn test_strategic_governor_shipyard_shutdown_and_crisis_reopening() {
        let spec = GalaxySpec {
            map_seed: "p5b_yard_shutdown".into(),
            system_count: 24,
            empire_count: 2,
            use_static_test_map: false,
        };
        let mut w = new_world_v2(
            "room_p5b_yshut".into(),
            &spec,
            "天枢皇室".into(),
            "皇家船厂".into(),
            true,
            true,
            V2RulesConfig::default(),
        )
        .unwrap();
        let pid = w.player_polity_id.clone();
        let corp_id = w.player_corp_id.clone();
        let cap_sys = w.polities[&pid].capital_system_id.clone();

        // Set up an operational governor province with an open Governor `RegionalShipyard`.
        let gov_pl_id = w
            .galaxy
            .planets
            .values()
            .find(|p| p.id != w.polities[&pid].capital_planet_id)
            .unwrap()
            .id
            .clone();
        let gov_sys_id = w.galaxy.planets[&gov_pl_id].system_id.clone();
        w.galaxy.systems.get_mut(&gov_sys_id).unwrap().owner_polity = Some(pid.clone());
        w.galaxy.planets.get_mut(&gov_pl_id).unwrap().owner_polity = Some(pid.clone());
        w.galaxy.planets.get_mut(&gov_pl_id).unwrap().stage = ColonizationStage::Operational;
        let mut rec = w.governance.planets[&w.polities[&pid].capital_planet_id].clone();
        rec.planet_id = gov_pl_id.clone();
        rec.governance = PlanetGovernance::AppointedGov {
            gov_id: "gov_yard_1".into(),
            salary: Milli::from_int(20),
            local_retention_bp: 3_000,
        };
        w.governance.planets.insert(gov_pl_id.clone(), rec);
        w.contracts.regional_shipyards.yards.insert(
            "ry_gov_1".into(),
            RegionalShipyard {
                yard_id: "ry_gov_1".into(),
                name_zh: "行省官办船坞".into(),
                planet_id: gov_pl_id.clone(),
                system_id: gov_sys_id,
                polity_id: pid.clone(),
                sponsor_kind: RegionalYardSponsorKind::Governor,
                sponsor_house_id: None,
                sponsor_gov_id: Some("gov_yard_1".into()),
                max_yard_scale: YardScale::Medium,
                slipway_bays: 2,
                proficiency_bp_by_scale: BTreeMap::new(),
                specialization: RegionalYardSpecialization::CruiserLine,
                is_shutdown_by_crown: false,
                active_jobs: Vec::new(),
                completed_deliveries: 0,
                rd_contribution_bp: 200,
                rd_progress_milli: 0,
                innovations_count: 0,
                local_tech_gen: 1,
                royalties_earned: Milli::ZERO,
                royalties_paid: Milli::ZERO,
                deliveries_this_month_by_scale: BTreeMap::new(),
                idle_months_by_scale: BTreeMap::new(),
                founded_day: 0,
            },
        );
        w.contracts
            .regional_shipyards
            .yard_by_planet
            .insert(gov_pl_id.clone(), "ry_gov_1".into());

        // Give Crown strong capital fleet deterrence and put host Chartered MegaCorp into order-drought distress:
        add_test_warships(&mut w, &pid, "flt_crown_guard", &cap_sys, HullClass::Battleship, 2, 2);
        w.corps.get_mut(&corp_id).unwrap().distress_months = 2;

        let eval_peace = evaluate_geopolitical_system(&w);
        let mut spendable = Milli::from_int(1_500);
        let cmds_shut =
            plan_stackelberg_internal_governance(&w, &w.polities[&pid], &eval_peace, &mut spendable);
        assert!(
            cmds_shut.iter().any(|(_, c)| matches!(
                c,
                SeatCommand::SetGovernorShipyardShutdown { planet_id, shutdown: true }
                    if planet_id == &gov_pl_id
            )),
            "Distressed host Corp + strong Crown deterrence must trigger strategic governor yard shutdown"
        );
        apply_ai_cmds(&mut w, cmds_shut);
        assert!(w.contracts.regional_shipyards.yards["ry_gov_1"].is_shutdown_by_crown);

        // Now trigger an existential Bio-Swarm crisis (`T_Swarm >= 2_200 bp`): Sovereign AI MUST reopen the yard!
        let mut eval_crisis = eval_peace.clone();
        eval_crisis.swarm_active = true;
        eval_crisis
            .swarm_threat_bp_by_polity
            .insert(pid.clone(), 4_500);
        let mut spendable2 = Milli::from_int(1_500);
        let cmds_reopen = plan_stackelberg_internal_governance(
            &w,
            &w.polities[&pid],
            &eval_crisis,
            &mut spendable2,
        );
        assert!(
            cmds_reopen.iter().any(|(_, c)| matches!(
                c,
                SeatCommand::SetGovernorShipyardShutdown { planet_id, shutdown: false }
                    if planet_id == &gov_pl_id
            )),
            "Bio-Swarm crisis must immediately reopen shutdown governor shipyards to maximize national slipways"
        );
        apply_ai_cmds(&mut w, cmds_reopen);
        assert!(!w.contracts.regional_shipyards.yards["ry_gov_1"].is_shutdown_by_crown);
    }

    // (d) `1A` Parliamentary Republic Prime Minister AI: proposes bill and whips undecided/swing
    //     seats at minimum cost until `yea_seats >= majority_seats` (`ParliamentBillStatus::Passed`)!
    #[test]
    fn test_parliamentary_republic_1a_prime_minister_proposes_and_whips_bill_to_passage() {
        let spec = GalaxySpec {
            map_seed: "p5b_parliament_pm".into(),
            system_count: 60,
            empire_count: 5,
            use_static_test_map: false,
        };
        let mut w = new_world_v2(
            "room_p5b_parl".into(),
            &spec,
            "共和联省".into(),
            "联邦造船".into(),
            true,
            true,
            V2RulesConfig::default(),
        )
        .unwrap();
        w.clock.day = 18 * DAYS_PER_MONTH_V2;
        establish_mutual_contact_all(&mut w);

        let pm_id = "empire_1".to_string();
        // Give empire_1 two constituent provincial planets so parliament has meaningful provincial swing delegations!
        let mut extra_prov = 0;
        for sys in w.galaxy.systems.values_mut() {
            if sys.owner_polity.is_none() && !sys.planet_ids.is_empty() && extra_prov < 2 {
                sys.owner_polity = Some(pm_id.clone());
                let pl_id = sys.planet_ids[0].clone();
                let pl = w.galaxy.planets.get_mut(&pl_id).unwrap();
                pl.habitable = true;
                pl.owner_polity = Some(pm_id.clone());
                pl.stage = ColonizationStage::Operational;
                pl.population = 1_400;
                extra_prov += 1;
            }
        }
        transition_polity_to_parliamentary_republic(&mut w, &pm_id, "1A 议会共和宪制").unwrap();
        assert_eq!(polity_regime(&w, &pm_id), RegimeKind::ParliamentaryRepublic);

        // Make empire_0 a Hegemon (~42% galaxy power >= 35%) while empire_1..empire_4 collectively exceed 85% of empire_0's power!
        let cap0 = w.polities["empire_0"].capital_system_id.clone();
        add_test_warships(&mut w, "empire_0", "flt_heg0", &cap0, HullClass::Battleship, 3, 2);
        for k in 1..5 {
            let pid = format!("empire_{k}");
            let csys = w.polities[&pid].capital_system_id.clone();
            add_test_warships(&mut w, &pid, &format!("flt_c{k}"), &csys, HullClass::Cruiser, 2, 2);
        }

        // Step 1 (Monthly Pass): AI Prime Minister of `empire_1` MUST submit `ProposeParliamentBill(declare_war)`
        // rather than emitting an illegal autocratic `declare_war`!
        let weights = V2AiWeights::default();
        let m_cmds: Vec<(Seat, SeatCommand)> = plan_month_ai(&w, &weights)
            .into_iter()
            .filter(|(s, _)| matches!(s, Seat::Lord { polity_id } if polity_id == &pm_id))
            .collect();
        assert!(
            m_cmds.iter().any(|(_, c)| matches!(
                c,
                SeatCommand::ProposeParliamentBill { bill_kind, target_id: Some(tid), .. }
                    if bill_kind == "declare_war" && tid == "empire_0"
            )),
            "1A Parliamentary AI Prime Minister must propose declare_war bill first: {m_cmds:?}"
        );
        assert!(
            !m_cmds.iter().any(|(_, c)| matches!(
                c,
                SeatCommand::SetDiplomacy { action, .. } if action == "declare_war"
            )),
            "Prime Minister must not emit unmandated declare_war before bill passes"
        );
        apply_ai_cmds(&mut w, m_cmds);

        // Verify bill was created; if OpenForVote (`yea_seats < majority_seats`), Step 2 (`react_daily`)
        // whips it to exact majority passage!
        let bill_before = w.governance.regime_book.polities[&pm_id]
            .parliament
            .active_bills
            .last()
            .unwrap()
            .clone();
        if bill_before.status == ParliamentBillStatus::OpenForVote {
            let d_cmds: Vec<(Seat, SeatCommand)> = react_daily(&w)
                .into_iter()
                .filter(|(s, _)| matches!(s, Seat::Lord { polity_id } if polity_id == &pm_id))
                .collect();
            assert!(
                d_cmds
                    .iter()
                    .any(|(_, c)| matches!(c, SeatCommand::WhipParliamentVote { .. })),
                "AI Prime Minister must emit WhipParliamentVote on open bill: {d_cmds:?}"
            );
            apply_ai_cmds(&mut w, d_cmds);
        }

        let bill_after = w.governance.regime_book.polities[&pm_id]
            .parliament
            .active_bills
            .last()
            .unwrap();
        assert_eq!(bill_after.status, ParliamentBillStatus::Passed);
        assert!(bill_after.yea_seats >= bill_after.majority_seats);
        assert!(has_unconsumed_parliament_mandate(
            &w,
            &pm_id,
            "declare_war",
            Some("empire_0"),
            None
        ));

        // Step 3: With approved mandate in hand, Prime Minister now legally declares containment war on `empire_0`!
        let m_cmds_2: Vec<(Seat, SeatCommand)> = plan_month_ai(&w, &weights)
            .into_iter()
            .filter(|(s, _)| matches!(s, Seat::Lord { polity_id } if polity_id == &pm_id))
            .collect();
        assert!(m_cmds_2.iter().any(|(_, c)| matches!(
            c,
            SeatCommand::SetDiplomacy { target_polity, action }
                if target_polity == "empire_0" && action == "declare_war"
        )));
        apply_ai_cmds(&mut w, m_cmds_2);
        assert!(matches!(
            w.polities[&pm_id].diplomacy.get("empire_0"),
            Some(DiplomaticState::War { .. })
        ));
    }

    // (e) Stationary-Bandit Marginal Extraction: pairs cheap food/consumer_goods tariffs (`Encourage`)
    //     + calibrated security to extract strictly higher net treasury revenue than static `Medium`
    //     tax without triggering `Strike`!
    #[test]
    fn test_olson_stationary_bandit_cheap_subsistence_and_security_outperforms_static_medium_tax() {
        let spec = GalaxySpec {
            map_seed: "p5b_olson_bandit".into(),
            system_count: 24,
            empire_count: 2,
            use_static_test_map: false,
        };
        let mut w_bandit = new_world_v2(
            "room_p5b_bandit".into(),
            &spec,
            "坐寇君主".into(),
            "皇家造船".into(),
            true,
            false,
            V2RulesConfig::default(),
        )
        .unwrap();
        let pid = w_bandit.player_polity_id.clone();
        let cap_pl = w_bandit.polities[&pid].capital_planet_id.clone();

        // Open TradePact with empire_1 so `Encourage` import tariff actively lowers domestic food/consumer_goods basket cost,
        // and inject elevated domestic subsistence prices (`purchasing_power_loss_bp > 800`) + baseline fatigue!
        establish_mutual_contact_all(&mut w_bandit);
        crate::v2::military::set_diplomacy(&mut w_bandit, &pid, "empire_1", "trade_pact").unwrap();
        w_bandit.clock.day = 5 * DAYS_PER_MONTH_V2;
        policy::schedule(&mut w_bandit, &pid, "peace", None, Milli::ZERO, false).unwrap();
        if let Some(dom) = w_bandit.markets.domestic.get_mut(&pid) {
            dom.prices.insert("food".into(), Milli::from_int(3));
            dom.prices
                .insert("consumer_goods".into(), Milli::from_int(6));
        }
        policy::settle(&mut w_bandit).unwrap();
        w_bandit.clock.day = 6 * DAYS_PER_MONTH_V2;
        if let Some(dom) = w_bandit.markets.domestic.get_mut(&pid) {
            dom.prices.insert("food".into(), Milli(4_800));
            dom.prices
                .insert("consumer_goods".into(), Milli(9_800));
        }
        policy::settle(&mut w_bandit).unwrap();
        {
            let pr = w_bandit
                .ledger
                .mobilization
                .entry(pid.clone())
                .or_default()
                .policy
                .planets
                .entry(cap_pl.clone())
                .or_default();
            pr.fatigue_bp = pr.fatigue_bp.max(2_600);
            assert!(
                pr.purchasing_power_loss_bp > 800,
                "fixture must start with purchasing_power_loss_bp > 800, got {}",
                pr.purchasing_power_loss_bp
            );
        }
        // Keep empire_1 human-controlled so neither side starts a war or buys ships during pure fiscal comparison
        for pol in w_bandit.polities.values_mut() {
            if pol.id != pid {
                pol.controller = ControllerKind::Human { session_id: None };
            }
        }
        let mut w_static = w_bandit.clone();
        w_static.polities.get_mut(&pid).unwrap().controller =
            ControllerKind::Human { session_id: None };

        // Verify direct Stationary-Bandit command output first:
        let eval = evaluate_geopolitical_system(&w_bandit);
        let fiscal_cmds = plan_stationary_bandit_extraction_commands(
            &w_bandit,
            &w_bandit.polities[&pid],
            &eval,
            Milli::ZERO,
            Milli::from_int(800),
            8_800,
        );
        assert!(
            fiscal_cmds.iter().any(|(_, c)| matches!(
                c,
                SeatCommand::SetResourceTariff {
                    resource_id,
                    import_policy: TariffPolicy::Encourage,
                    ..
                } if resource_id == "food"
            )),
            "Stationary-Bandit AI must set food import tariff to Encourage when pp_loss > 800: {fiscal_cmds:?}"
        );
        assert!(
            fiscal_cmds.iter().any(|(_, c)| matches!(
                c,
                SeatCommand::SetResourceTariff {
                    resource_id,
                    import_policy: TariffPolicy::Encourage,
                    ..
                } if resource_id == "consumer_goods"
            )),
            "Stationary-Bandit AI must set consumer_goods import tariff to Encourage: {fiscal_cmds:?}"
        );
        assert!(
            fiscal_cmds.iter().any(|(_, c)| matches!(
                c,
                SeatCommand::SetEconomicPolicy { security, .. } if *security > Milli::ZERO
            )),
            "Stationary-Bandit AI must fund security > 0 to suppress Strike risk: {fiscal_cmds:?}"
        );
        apply_ai_cmds(&mut w_bandit, fiscal_cmds);

        // Simulate 8 months of real macro economy (`settle_planetary_economy_month` + `policy::settle` + `vic3_economy`)
        // comparing cumulative net fiscal tax revenue (tax + tariffs - security) with zero procurement noise!
        let mut cum_net_bandit = Milli::ZERO;
        let mut cum_net_static = Milli::ZERO;

        for m in 7..=14u64 {
            for w_cur in [&mut w_bandit, &mut w_static] {
                w_cur.clock.day = m * DAYS_PER_MONTH_V2;
                for pol in w_cur.polities.values_mut() {
                    pol.last_monthly_tax_revenue = Milli::ZERO;
                    pol.last_monthly_expense = Milli::ZERO;
                    pol.last_monthly_tariff_revenue = pol.current_month_tariff_acc;
                    pol.current_month_tariff_acc = Milli::ZERO;
                }
                policy::apply_pending(w_cur);
                crate::v2::planetary::settle_planetary_economy_month(w_cur).unwrap();
                policy::settle(w_cur).unwrap();
                crate::v2::governance::settle_governance_month(w_cur).unwrap();
                crate::v2::vic3_economy::settle_monthly_markets_and_charter(w_cur).unwrap();
            }

            let bandit_net = w_bandit.polities[&pid].last_monthly_tax_revenue
                + w_bandit.polities[&pid].last_monthly_tariff_revenue
                - w_bandit.polities[&pid].last_monthly_expense;
            let static_net = w_static.polities[&pid].last_monthly_tax_revenue
                + w_static.polities[&pid].last_monthly_tariff_revenue
                - w_static.polities[&pid].last_monthly_expense;
            cum_net_bandit += bandit_net;
            cum_net_static += static_net;

            let ev_m = evaluate_geopolitical_system(&w_bandit);
            let next_cmds = plan_stationary_bandit_extraction_commands(
                &w_bandit,
                &w_bandit.polities[&pid],
                &ev_m,
                Milli::ZERO,
                Milli::from_int(800),
                8_800,
            );
            apply_ai_cmds(&mut w_bandit, next_cmds);
        }

        let rep_bandit = policy::report(&w_bandit, &pid);
        let strikes: u32 = rep_bandit
            .state
            .planets
            .values()
            .map(|p| p.strike_count + p.sabotage_count + p.rebellion_count)
            .sum();
        assert_eq!(
            strikes, 0,
            "Stationary-Bandit AI must avoid triggering any Strike/Sabotage/Rebellion, got {strikes}"
        );
        assert!(
            cum_net_bandit > cum_net_static,
            "Stationary-Bandit net fiscal extraction ({cum_net_bandit:?}) must exceed static Medium tax ({cum_net_static:?})!"
        );
    }

    // (f) Tactical Aiming Doctrines (`thruster_nozzles` vs kiters, `point_defense_airlocks` for boarding
    //     Capital/Titan prizes, `weapon_mounts` vs Swarm) + Strict `vtruth` Isolation + `rayon` Bit-Exact Determinism!
    #[test]
    fn test_tactical_aiming_vtruth_isolation_and_rayon_bit_exact_determinism() {
        let spec = GalaxySpec {
            map_seed: "p5b_vtruth_rayon".into(),
            system_count: 112,
            empire_count: 7,
            use_static_test_map: false,
        };
        let mut w = new_world_v2(
            "room_p5b_det".into(),
            &spec,
            "天枢皇室".into(),
            "星铸重工".into(),
            true,
            true,
            V2RulesConfig::default(),
        )
        .unwrap();
        w.clock.day = 15 * DAYS_PER_MONTH_V2;
        establish_mutual_contact_all(&mut w);

        // Part A: Tactical aiming doctrine checks (`thruster_nozzles` vs fast kiter, `point_defense_airlocks` vs Capital prize with Marines):
        let sys0 = w.polities["empire_0"].capital_system_id.clone();
        let nbr0 = w.galaxy.systems[&sys0].neighbors[0].clone();
        crate::v2::military::set_diplomacy(&mut w, "empire_0", "empire_1", "declare_war").unwrap();

        // Place a slow Cruiser for empire_0 at sys0 and a fast high-accel Tier-3 Corvette kiter for empire_1 at nbr0:
        add_test_warships(&mut w, "empire_0", "flt_aim_0", &sys0, HullClass::Cruiser, 1, 1);
        let kiter_sids =
            add_test_warships(&mut w, "empire_1", "flt_kiter_1", &nbr0, HullClass::Corvette, 2, 3);
        for ksid in &kiter_sids {
            w.assets.ships.get_mut(ksid).unwrap().specs.accel_milli = 16_000;
            w.assets.ships.get_mut(ksid).unwrap().specs.evasion_bp = 2_400;
        }
        let routes = SovereignRouteTable::build(&w);
        let eval = evaluate_geopolitical_system_with_routes(&w, &routes);
        let aim_kiter = plan_tactical_fleet_aim_and_boarding_commands(
            &w,
            &w.polities["empire_0"],
            &eval,
            &routes,
            false,
        );
        assert!(
            aim_kiter.iter().any(|(_, c)| matches!(
                c,
                SeatCommand::SetFleetTargetRegionDoctrine { target_region, .. }
                    if target_region == "thruster_nozzles"
            )),
            "Must select thruster_nozzles against fast enemy kiters: {aim_kiter:?}"
        );
        apply_ai_cmds(&mut w, aim_kiter);

        // Now embark Marines onto empire_0's fleet and place an enemy Battleship Capital prize at nbr0 -> switches to `point_defense_airlocks`!
        let cap_pl0 = w.polities["empire_0"].capital_planet_id.clone();
        let carrier_sid = w.polities["empire_0"].fleets["flt_aim_0"].ship_ids[0].clone();
        w.polities
            .get_mut("empire_0")
            .unwrap()
            .pop_pools
            .get_mut(&cap_pl0)
            .unwrap()
            .civilian_persons -= 120;
        w.polities
            .get_mut("empire_0")
            .unwrap()
            .pop_pools
            .get_mut(&cap_pl0)
            .unwrap()
            .naval_reserve_persons += 120;
        embark_persons_to_ship(
            &mut w,
            "empire_0",
            &cap_pl0,
            &carrier_sid,
            ShipCohortRole::Marine,
            120,
        )
        .unwrap();
        add_test_warships(&mut w, "empire_1", "flt_cap_prize", &nbr0, HullClass::Battleship, 1, 2);

        let aim_board = plan_tactical_fleet_aim_and_boarding_commands(
            &w,
            &w.polities["empire_0"],
            &eval,
            &routes,
            true,
        );
        assert!(
            aim_board.iter().any(|(_, c)| matches!(
                c,
                SeatCommand::SetFleetTargetRegionDoctrine { target_region, .. }
                    if target_region == "point_defense_airlocks"
            )),
            "Marine-equipped fleet facing enemy Battleship must aim at point_defense_airlocks for boarding capture: {aim_board:?}"
        );
        apply_ai_cmds(&mut w, aim_board);

        // Part B: Strict `vtruth` Non-Interference Proof!
        // Add an un-audited governor with hidden estate & skim, candidates with hidden greed, and an UNDETECTED Forming UndergroundPact.
        w.governance.governors.insert(
            "gov_vtruth_1".into(),
            Governor {
                id: "gov_vtruth_1".into(),
                polity_id: "empire_0".into(),
                name: "沈怀仁".into(),
                planet_id: cap_pl0.clone(),
                appointed_month: 2,
                term_end_month: 30,
                death_month: 44,
                greed_bp: 700,
                ability_bp: 8_200,
                loyalty_bp: 7_000,
                proven_illicit: Milli::ZERO,
                cumulative_skim: Milli::from_int(45),
                last_month_skim: Milli::from_int(9),
                audited_reveal_month: None,
            },
        );
        w.governance.candidates.push(GovCandidate {
            id: "cand_vtruth_1".into(),
            name: "萧清河".into(),
            ability_bp: 8_500,
            greed_bp: 650,
            trait_hint: "沉稳".into(),
            expected_salary: Milli::from_int(22),
        });
        w.governance.regime_book.underground_pacts.insert(
            "secret_pact_1".into(),
            UndergroundPact {
                pact_id: "secret_pact_1".into(),
                polity_id: "empire_0".into(),
                leader_kind: PactLeaderKind::GovernorCoalition(cap_pl0.clone()),
                member_planets: BTreeSet::from([cap_pl0.clone()]),
                member_houses: BTreeSet::new(),
                goal: PactWarGoal::Usurpation,
                secrecy_bp: 8_500,
                detected_by_lord: false,
                stage: UndergroundPactStage::Forming,
                closed_loop_checklist: Default::default(),
                formed_month: 12,
                outbreak_polity_id: None,
            },
        );

        let mut w_secret_mutated = w.clone();
        w_secret_mutated.rng_secret = "COMPLETELY_DIFFERENT_HIDDEN_RNG_SECRET_999999".into();
        let gov_m = w_secret_mutated
            .governance
            .governors
            .get_mut("gov_vtruth_1")
            .unwrap();
        gov_m.greed_bp = 2_400;
        gov_m.death_month = 16;
        gov_m.last_month_skim = Milli::from_int(999);
        gov_m.cumulative_skim = Milli::from_int(4_500);
        w_secret_mutated
            .ledger
            .transfer(
                AccountId::Households("empire_0".into()),
                AccountId::GovernorEstate("gov_vtruth_1".into()),
                Milli::from_int(300),
                "hidden_unaudited_skim",
                None,
            )
            .unwrap();
        for cand in &mut w_secret_mutated.governance.candidates {
            cand.greed_bp = 2_399;
        }
        w_secret_mutated
            .governance
            .regime_book
            .underground_pacts
            .insert(
                "secret_pact_2_hidden".into(),
                UndergroundPact {
                    pact_id: "secret_pact_2_hidden".into(),
                    polity_id: "empire_0".into(),
                    leader_kind: PactLeaderKind::GovernorCoalition(cap_pl0.clone()),
                    member_planets: BTreeSet::from([cap_pl0]),
                    member_houses: BTreeSet::new(),
                    goal: PactWarGoal::Secession,
                    secrecy_bp: 9_200,
                    detected_by_lord: false,
                    stage: UndergroundPactStage::Forming,
                    closed_loop_checklist: Default::default(),
                    formed_month: 14,
                    outbreak_polity_id: None,
                },
            );

        let weights = V2AiWeights::default();
        let m1 = serde_json::to_string(&plan_month_ai(&w, &weights)).unwrap();
        let m2 = serde_json::to_string(&plan_month_ai(&w_secret_mutated, &weights)).unwrap();
        assert_eq!(
            m1, m2,
            "Strict vtruth violation: monthly AI output changed when hidden rng_secret / greed_bp / death_month / unaudited GovernorEstate / undetected UndergroundPact changed!"
        );
        let d1 = serde_json::to_string(&react_daily(&w)).unwrap();
        let d2 = serde_json::to_string(&react_daily(&w_secret_mutated)).unwrap();
        assert_eq!(
            d1, d2,
            "Strict vtruth violation: daily AI output changed when hidden vtruth fields changed!"
        );

        // Part C: `rayon::par_iter()` (>= 12 AI polities) Bit-Exact Multi-Core Determinism!
        for extra in 7..14 {
            let mut ep = w.polities["empire_1"].clone();
            ep.id = format!("empire_extra_{extra}");
            ep.name = format!("远星邦联{extra}");
            ep.fleets.clear();
            ep.pop_pools.clear();
            w.polities.insert(ep.id.clone(), ep);
        }
        assert!(w.polities.len() >= 14);
        let ref_monthly = serde_json::to_string(&plan_month_ai(&w, &weights)).unwrap();
        let ref_daily = serde_json::to_string(&react_daily(&w)).unwrap();
        for run in 0..6 {
            assert_eq!(
                ref_monthly,
                serde_json::to_string(&plan_month_ai(&w, &weights)).unwrap(),
                "Rayon par_iter monthly non-determinism on run {run}"
            );
            assert_eq!(
                ref_daily,
                serde_json::to_string(&react_daily(&w)).unwrap(),
                "Rayon par_iter daily non-determinism on run {run}"
            );
        }

        // Also advance 1 full tick to verify 0 SFC & cohort drift!
        step_day_v2(&mut w, &weights).unwrap();
        w.ledger.verify_invariants().unwrap();
    }
}
