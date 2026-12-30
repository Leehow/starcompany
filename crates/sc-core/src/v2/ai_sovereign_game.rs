//! Phase 5B (`p5b-sovereign-game-ai`): Sovereign Game-Theoretic AI Engine (Layer-1 JSON + Layer-2 Lua Driven).
//!
//! Architecture:
//! - Structural graph caching (`SovereignRouteTable` all-pairs BFS) and `vtruth`-isolated observable fact
//!   extraction run in deterministic pure-integer Rust (`BTreeMap`/`BTreeSet` only, ZERO `HashMap`, ZERO `f64`).
//! - Monthly & standalone game-theoretic solvers (composite power, Swarm threat, Hegemon detection,
//!   3-equilibrium classification, Walt Balance-of-Threat, `socialsim B2` bounded stable-set coalition solver,
//!   Powell war bargaining, 72-month NPV frontier governance-mode optimizer, geopolitical diplomacy/charter
//!   planner, Pan-Galactic Anti-Swarm expeditionary target tiering, 4-pillar Divide-and-Rule court solver,
//!   1A Parliamentary Prime Minister vote-whipping optimizer, and Mancur Olson Stationary-Bandit fiscal
//!   optimizer) execute in `scripts/v2/ai/geopolitical_game_ai.lua` over `data/v2/ai/sovereign_geopolitics.json`.
//! - Daily hot-path functions (`evaluate_geopolitical_system_with_routes_baked`,
//!   `plan_parliament_prime_minister_whip_daily`, `plan_crisis_expeditionary_fleet_routing_daily`,
//!   `plan_admiralty_counter_threat_pitches_daily`, `plan_tactical_fleet_aim_and_boarding_commands`)
//!   read pre-computed rule tables from `world.luts().baked_rules` (`scripts/v2/formulas/baked_ai.lua`),
//!   preserving `DailyLuaCalls == 0` while reflecting 100% of JSON + Lua hot-reload edits!

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};

use crate::milli::Milli;
use crate::v2::boarding_combat::check_target_compromised_for_boarding;
use crate::v2::governance::compute_feudal_charter_fee_with_bundle;
use crate::v2::military::{is_warship, HOP_DELTA_V_COST_MILLI};
use crate::v2::planetary::{
    civic_project_level, compute_polity_domain_stats, count_building,
};
use crate::v2::policy::{self, Plan, UnrestStage};
use crate::v2::policy_host::{eval_data_lua_policy, eval_world_lua_policy};
use crate::v2::rebellion_regime::{
    evaluate_closed_loop_status, polity_regime, ParliamentBill, ParliamentBillStatus,
    PeacePetitionStatus, RegimeKind, UndergroundPactStage,
};
use crate::v2::regional_combat::TargetRegionDoctrine;
use crate::v2::regional_shipyards::{
    imperial_corp_proficiency_bp, RegionalYardSponsorKind,
};
use crate::v2::ship_blocks::{
    with_ship_macro_layout, BlockChassisTier, FitOutKind, HullShellKind,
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
    PLANET_RECLAMATION_COST_TRADE,
};
use crate::v2::vic3_economy::poll_tax_rate_bp;
use crate::v2::voyagers::{
    compute_voyage_charter_fee_with_data, VoyageCharterStage,
};

/// Canonical ID of the alien biological crisis faction (`深空噬星虫潮`).
pub const VOID_SWARM_POLITY_ID: &str = "void_swarm";
/// Compatibility baseline constant (runtime logic reads `DATA.ai.sovereign_geopolitics.thresholds`).
pub const HEGEMON_POWER_SHARE_THRESHOLD_BP: i64 = 2_350;
/// Compatibility baseline constant (runtime logic reads `DATA.ai.sovereign_geopolitics.thresholds`).
pub const B2_COALITION_CONTAINMENT_RATIO_BP: i64 = 8_500;
/// Compatibility baseline constant (runtime logic reads `DATA.ai.sovereign_geopolitics.thresholds`).
pub const SWARM_MULTIPOLAR_CEILING_BP: i64 = 1_500;
/// Compatibility baseline constant (runtime logic reads `DATA.ai.sovereign_geopolitics.thresholds`).
pub const SWARM_UNITY_FRONT_THRESHOLD_BP: i64 = 2_200;
/// Compatibility baseline constant (runtime logic reads `DATA.ai.sovereign_geopolitics.thresholds`).
pub const MULTIPOLAR_WAR_SUPPORT_FLOOR_BP: i64 = 1_650;

const GEO_SCRIPT: &str = "ai/geopolitical_game_ai.lua";
const SOV_CORP_SCRIPT: &str = "ai/sovereign_and_corp_ai.lua";

#[inline]
fn baked_cfg_i64(obj: Option<&Value>, key: &str, fallback: i64) -> i64 {
    obj.and_then(|m| m.get(key))
        .and_then(Value::as_i64)
        .unwrap_or(fallback)
}

#[derive(Clone, Copy)]
struct WarshipPowerFactors {
    uncrewed_bp: i64,
    hp_div: i64,
    arm_div: i64,
}

impl WarshipPowerFactors {
    #[inline]
    fn from_world(world: &WorldV2) -> Self {
        let cp_cfg = world
            .luts()
            .rule_at("/daily_polity/geopolitics/composite_power");
        Self {
            uncrewed_bp: baked_cfg_i64(cp_cfg, "uncrewed_warship_factor_bp", 2_000),
            hp_div: baked_cfg_i64(cp_cfg, "warship_hp_div", 5).max(1),
            arm_div: baked_cfg_i64(cp_cfg, "warship_armor_div", 4).max(1),
        }
    }

    #[inline]
    fn ship_contrib(&self, ship: &ShipInstance, non_civ: bool) -> i64 {
        let base_i128 = i128::from(ship.specs.firepower_milli.max(0))
            + i128::from(ship.specs.max_hp_milli.max(0) / self.hp_div)
            + i128::from(ship.specs.armor_milli.max(0) / self.arm_div);
        if non_civ {
            base_i128 as i64
        } else if ship.crew_assigned < ship.specs.crew_min {
            if self.uncrewed_bp == 10_000 {
                base_i128 as i64
            } else if base_i128 <= (i64::MAX / 100_000) as i128
                && self.uncrewed_bp.unsigned_abs() <= 100_000
            {
                ((base_i128 as i64) * self.uncrewed_bp) / 10_000
            } else {
                ((base_i128 * i128::from(self.uncrewed_bp)) / 10_000) as i64
            }
        } else if ship.specs.crew_nominal == 0 || ship.crew_assigned >= ship.specs.crew_nominal {
            base_i128 as i64
        } else {
            let crew_factor_bp =
                (i64::from(ship.crew_assigned) * 10_000) / i64::from(ship.specs.crew_nominal);
            if base_i128 <= (i64::MAX / 10_000) as i128 {
                ((base_i128 as i64) * crew_factor_bp) / 10_000
            } else {
                ((base_i128 * i128::from(crew_factor_bp)) / 10_000) as i64
            }
        }
    }
}

// ============================= 0. Deterministic All-Pairs Hyperlane BFS =============================

/// Precomputed all-pairs shortest-path hyperlane hop table over `world.galaxy.systems`.
/// Produces 100% deterministic lexicographical tie-breaks with zero per-query allocations.
#[derive(Debug, Clone)]
pub struct SovereignRouteTable {
    sys_ids: Vec<String>,
    adj: Vec<Vec<u16>>,
    rev_adj: Vec<Vec<u16>>,
    n: usize,
    dist: Vec<u16>,
    parent: Vec<u16>,
}

impl SovereignRouteTable {
    #[inline]
    fn mix_topology_str_fast(mut h: u64, s: &str) -> u64 {
        let b = s.as_bytes();
        let len = b.len();
        h = (h ^ (len as u64)).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        match len {
            0 => {}
            1..=3 => {
                let w = u64::from(b[0])
                    | (u64::from(b[len >> 1]) << 8)
                    | (u64::from(b[len - 1]) << 16);
                h = (h ^ w).wrapping_mul(0x9e37_79b9_7f4a_7c15);
            }
            4..=7 => {
                let lo = u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as u64;
                let hi =
                    u32::from_le_bytes([b[len - 4], b[len - 3], b[len - 2], b[len - 1]]) as u64;
                h = (h ^ (lo | (hi << 32))).wrapping_mul(0x9e37_79b9_7f4a_7c15);
            }
            8 => {
                let w = u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]);
                h = (h ^ w).wrapping_mul(0x9e37_79b9_7f4a_7c15);
            }
            _ => {
                let mut i = 0usize;
                while i + 8 <= len {
                    let w = u64::from_le_bytes([
                        b[i], b[i + 1], b[i + 2], b[i + 3], b[i + 4], b[i + 5], b[i + 6], b[i + 7],
                    ]);
                    h = (h ^ w).wrapping_mul(0x9e37_79b9_7f4a_7c15);
                    i += 8;
                }
                if i < len {
                    let w = u64::from_le_bytes([
                        b[len - 8],
                        b[len - 7],
                        b[len - 6],
                        b[len - 5],
                        b[len - 4],
                        b[len - 3],
                        b[len - 2],
                        b[len - 1],
                    ]);
                    h = (h ^ w).wrapping_mul(0x9e37_79b9_7f4a_7c15);
                }
            }
        }
        h
    }

    fn topology_fingerprint(world: &WorldV2) -> (usize, usize, u64) {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mut total_edges: usize = 0;
        for (sid, sys) in &world.galaxy.systems {
            h = Self::mix_topology_str_fast(h, sid);
            let deg = sys.neighbors.len();
            total_edges += deg;
            h = (h ^ (deg as u64)).wrapping_mul(0x9e37_79b9_7f4a_7c15);
            for nb in &sys.neighbors {
                h = Self::mix_topology_str_fast(h, nb);
            }
        }
        (world.galaxy.systems.len(), total_edges, h)
    }

    pub fn build_cached(world: &WorldV2) -> std::sync::Arc<Self> {
        use std::cell::RefCell;
        use std::sync::Arc;
        thread_local! {
            static ROUTE_CACHE: RefCell<Option<((usize, usize, u64), Arc<SovereignRouteTable>)>> =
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
                adj: Vec::new(),
                rev_adj: Vec::new(),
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

        let mut rev_adj: Vec<Vec<u16>> = vec![Vec::new(); n];
        for (u, nbrs) in adj.iter().enumerate() {
            let u_u16 = u as u16;
            for &v in nbrs {
                rev_adj[v as usize].push(u_u16);
            }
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
            adj,
            rev_adj,
            n,
            dist,
            parent,
        }
    }

    #[inline]
    pub(crate) fn sys_ids(&self) -> &[String] {
        &self.sys_ids
    }

    #[inline]
    pub(crate) fn adj(&self) -> &[Vec<u16>] {
        &self.adj
    }

    #[inline]
    pub(crate) fn rev_adj(&self) -> &[Vec<u16>] {
        &self.rev_adj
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

    #[inline]
    fn hops_from_idx(&self, u: usize, to: &str) -> Option<usize> {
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

fn in_unexpired_truce(world: &WorldV2, a: &str, b: &str) -> bool {
    let now_m = world.clock.month_index();
    matches!(
        world.polities.get(a).and_then(|p| p.diplomacy.get(b)),
        Some(DiplomaticState::Truce { until_month }) if now_m < *until_month
    )
}

fn dip_state_slug(d: Option<&DiplomaticState>) -> &'static str {
    match d {
        Some(DiplomaticState::TradePact) => "trade_pact",
        Some(DiplomaticState::War { .. }) => "war",
        Some(DiplomaticState::Truce { .. }) => "truce",
        _ => "peace",
    }
}

fn parse_equilibrium_slug(s: &str) -> GeopoliticalEquilibrium {
    match s {
        "pan_galactic_anti_swarm_front" => GeopoliticalEquilibrium::PanGalacticAntiSwarmFront,
        "anti_hegemon_balancing_coalition" => GeopoliticalEquilibrium::AntiHegemonBalancingCoalition,
        _ => GeopoliticalEquilibrium::MultipolarPredatoryExpansion,
    }
}

fn equilibrium_to_slug(eq: GeopoliticalEquilibrium) -> &'static str {
    match eq {
        GeopoliticalEquilibrium::PanGalacticAntiSwarmFront => "pan_galactic_anti_swarm_front",
        GeopoliticalEquilibrium::AntiHegemonBalancingCoalition => "anti_hegemon_balancing_coalition",
        GeopoliticalEquilibrium::MultipolarPredatoryExpansion => "multipolar_predatory_expansion",
    }
}

fn poll_tier_to_slug(t: PollTaxTier) -> &'static str {
    match t {
        PollTaxTier::VeryLow => "very_low",
        PollTaxTier::Low => "low",
        PollTaxTier::Medium => "medium",
        PollTaxTier::High => "high",
        PollTaxTier::VeryHigh => "very_high",
    }
}

fn parse_poll_tier_slug(s: &str) -> PollTaxTier {
    match s {
        "very_low" => PollTaxTier::VeryLow,
        "low" => PollTaxTier::Low,
        "high" => PollTaxTier::High,
        "very_high" => PollTaxTier::VeryHigh,
        _ => PollTaxTier::Medium,
    }
}

fn tariff_policy_to_slug(p: TariffPolicy) -> &'static str {
    match p {
        TariffPolicy::Encourage => "encourage",
        TariffPolicy::Protect => "protect",
        TariffPolicy::Balanced => "balanced",
    }
}

fn parse_tariff_policy_slug(s: &str) -> TariffPolicy {
    match s {
        "encourage" => TariffPolicy::Encourage,
        "protect" => TariffPolicy::Protect,
        _ => TariffPolicy::Balanced,
    }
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

/// Group identical observable ship records `(fp, hp, arm, crew_assigned, crew_min, crew_nominal, non_civ)`
/// deterministically so even galaxies with thousands of warships pass compact integer records into Lua.
fn collect_polity_warship_records(world: &WorldV2, polity_id: &str) -> Vec<Value> {
    let royal_owner = OwnerId::Polity(polity_id.to_string());
    let loyal_houses: BTreeSet<&str> = world
        .governance
        .houses
        .values()
        .filter(|h| h.polity_id == polity_id && h.stance != HouseStance::Revolting)
        .map(|h| h.id.as_str())
        .collect();
    let non_civ = crate::v2::wild_factions::is_non_civilized_polity(polity_id);

    let mut grouped: BTreeMap<(i64, i64, i64, u32, u32, u32, bool), i64> = BTreeMap::new();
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
        let key = (
            ship.specs.firepower_milli.max(0),
            ship.specs.max_hp_milli.max(0),
            ship.specs.armor_milli.max(0),
            ship.crew_assigned,
            ship.specs.crew_min,
            ship.specs.crew_nominal,
            non_civ,
        );
        *grouped.entry(key).or_insert(0) += 1;
    }

    grouped
        .into_iter()
        .map(|((fp, hp, arm, ca, cmin, cnom, nc), count)| {
            json!({
                "firepower_milli": fp,
                "max_hp_milli": hp,
                "armor_milli": arm,
                "crew_assigned": ca,
                "crew_min": cmin,
                "crew_nominal": cnom,
                "non_civ": nc,
                "count": count,
            })
        })
        .collect()
}

pub(crate) fn observable_polity_warship_power_baked(world: &WorldV2, polity_id: &str) -> i64 {
    let factors = WarshipPowerFactors::from_world(world);
    let royal_owner = OwnerId::Polity(polity_id.to_string());
    let loyal_houses: BTreeSet<&str> = world
        .governance
        .houses
        .values()
        .filter(|h| h.polity_id == polity_id && h.stance != HouseStance::Revolting)
        .map(|h| h.id.as_str())
        .collect();
    let non_civ = crate::v2::wild_factions::is_non_civilized_polity(polity_id);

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
        power = power.saturating_add(factors.ship_contrib(ship, non_civ));
    }
    power
}

/// Compute observable operational warship combat power of `polity_id` via Layer-2 Lua (`zero vtruth`).
pub fn observable_polity_warship_power(world: &WorldV2, polity_id: &str) -> i64 {
    let ships = collect_polity_warship_records(world, polity_id);
    if ships.is_empty() {
        return 0;
    }
    let ctx = json!({ "ships": ships });
    if let Ok(val) = eval_world_lua_policy(world, GEO_SCRIPT, "compute_observable_warship_power", &ctx)
    {
        if let Some(p) = val.get("warship_power").and_then(Value::as_i64) {
            return p;
        }
    }
    observable_polity_warship_power_baked(world, polity_id)
}

fn collect_swarm_facts(world: &WorldV2, use_lua: bool) -> (i64, i64, BTreeSet<String>, bool) {
    let mut swarm_warship_power: i64 = 0;
    let mut swarm_hive_nodes: i64 = 0;
    let mut swarm_systems: BTreeSet<String> = BTreeSet::new();
    let mut swarm_has_active_presence = false;

    for (pid, pol) in &world.polities {
        if pol.defeated || !is_crisis_polity(world, pid) {
            continue;
        }
        let sp = if use_lua {
            observable_polity_warship_power(world, pid)
        } else {
            observable_polity_warship_power_baked(world, pid)
        };
        swarm_warship_power = swarm_warship_power.saturating_add(sp);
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
                swarm_hive_nodes += 1;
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
            swarm_hive_nodes += 1;
            swarm_has_active_presence = true;
        }
    }

    (
        swarm_warship_power,
        swarm_hive_nodes,
        swarm_systems,
        swarm_has_active_presence,
    )
}

const PAR_GEO_POLITY_THRESHOLD: usize = 3;

fn index_systems_by_owner<'a>(world: &'a WorldV2) -> BTreeMap<&'a str, Vec<&'a str>> {
    let mut map: BTreeMap<&'a str, Vec<&'a str>> = BTreeMap::new();
    for sys in world.galaxy.systems.values() {
        if let Some(owner) = sys.owner_polity.as_deref() {
            map.entry(owner).or_default().push(sys.id.as_str());
        }
    }
    map
}

fn min_border_hops_indexed(
    world: &WorldV2,
    routes: &SovereignRouteTable,
    systems_by_owner: &BTreeMap<&str, Vec<&str>>,
    a: &str,
    b: &str,
) -> Option<usize> {
    let mut best: Option<usize> = None;
    if let (Some(a_systems), Some(b_systems)) =
        (systems_by_owner.get(a), systems_by_owner.get(b))
    {
        for &sa in a_systems {
            for &sb in b_systems {
                if let Some(h) = routes.hops(sa, sb) {
                    best = Some(best.map_or(h, |prev| prev.min(h)));
                    if best == Some(1) || best == Some(0) {
                        return best;
                    }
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

/// Precomputed shortest hop index from every system / owner polity to `swarm_systems`,
/// eliminating `O(|polities| × |owned_systems| × |swarm_systems|)` binary searches per call.
struct SwarmHopIndex<'a> {
    has_targets: bool,
    min_hops_by_sys_idx: Vec<u16>,
    min_owned_hops: BTreeMap<&'a str, usize>,
}

impl<'a> SwarmHopIndex<'a> {
    fn build(
        world: &'a WorldV2,
        routes: &SovereignRouteTable,
        swarm_systems: &BTreeSet<String>,
    ) -> Self {
        if swarm_systems.is_empty() || routes.n == 0 {
            return Self {
                has_targets: !swarm_systems.is_empty(),
                min_hops_by_sys_idx: Vec::new(),
                min_owned_hops: BTreeMap::new(),
            };
        }
        let target_idxs: Vec<usize> = swarm_systems
            .iter()
            .filter_map(|ss| routes.idx(ss))
            .collect();
        if target_idxs.is_empty() {
            return Self {
                has_targets: true,
                min_hops_by_sys_idx: vec![u16::MAX; routes.n],
                min_owned_hops: BTreeMap::new(),
            };
        }
        let mut min_hops_by_sys_idx = vec![u16::MAX; routes.n];
        for (u, out_slot) in min_hops_by_sys_idx.iter_mut().enumerate() {
            let row = u * routes.n;
            let mut best = u16::MAX;
            for &v in &target_idxs {
                let d = routes.dist[row + v];
                if d < best {
                    best = d;
                    if best == 0 {
                        break;
                    }
                }
            }
            *out_slot = best;
        }
        let mut min_owned_hops: BTreeMap<&'a str, usize> = BTreeMap::new();
        for (i, sys) in world.galaxy.systems.values().enumerate() {
            let Some(owner) = sys.owner_polity.as_deref() else {
                continue;
            };
            let u_opt = if routes.sys_ids.get(i).map(String::as_str) == Some(sys.id.as_str()) {
                Some(i)
            } else {
                routes.idx(&sys.id)
            };
            if let Some(u) = u_opt {
                let d = min_hops_by_sys_idx[u];
                if d != u16::MAX {
                    let h = d as usize;
                    min_owned_hops
                        .entry(owner)
                        .and_modify(|cur| *cur = (*cur).min(h))
                        .or_insert(h);
                }
            }
        }
        Self {
            has_targets: true,
            min_hops_by_sys_idx,
            min_owned_hops,
        }
    }

    #[inline]
    fn min_hops_for_polity(
        &self,
        world: &WorldV2,
        routes: &SovereignRouteTable,
        pid: &str,
    ) -> Option<usize> {
        if !self.has_targets || self.min_hops_by_sys_idx.is_empty() {
            return None;
        }
        if let Some(&h) = self.min_owned_hops.get(pid) {
            return Some(h);
        }
        let cap = world.polities.get(pid)?.capital_system_id.as_str();
        let u = routes.idx(cap)?;
        let d = self.min_hops_by_sys_idx[u];
        (d != u16::MAX).then_some(d as usize)
    }
}

/// Evaluate global geopolitical power distribution, Swarm threat, Hegemon identification, and
/// `socialsim B2` bounded stable-set containment coalition via `ai/geopolitical_game_ai.lua`.
pub fn evaluate_geopolitical_system(world: &WorldV2) -> GeopoliticalSystemEvaluation {
    let routes = SovereignRouteTable::build_cached(world);
    evaluate_geopolitical_system_with_routes(world, &routes)
}

pub fn evaluate_geopolitical_system_with_routes(
    world: &WorldV2,
    routes: &SovereignRouteTable,
) -> GeopoliticalSystemEvaluation {
    let (swarm_wp, swarm_nodes, swarm_systems, swarm_presence) = collect_swarm_facts(world, true);

    let civ_pids: Vec<String> = world
        .polities
        .iter()
        .filter(|(pid, pol)| {
            !pol.defeated
                && !is_crisis_polity(world, pid)
                && !crate::v2::wild_factions::is_wild_faction_polity(pid)
                && !world
                    .governance
                    .regime_book
                    .active_civil_wars
                    .contains_key(*pid)
        })
        .map(|(pid, _)| pid.clone())
        .collect();

    let systems_by_owner = index_systems_by_owner(world);
    let swarm_hop_idx = SwarmHopIndex::build(world, routes, &swarm_systems);

    let build_polity_json = |pid: &String| -> Value {
        let pol = &world.polities[pid];
        let ships = collect_polity_warship_records(world, pid);

        let mut planets_json: Vec<Value> = Vec::new();
        for pl in world.galaxy.planets.values() {
            if pl.owner_polity.as_deref() != Some(pid.as_str())
                || pl.stage != ColonizationStage::Operational
            {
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
            planets_json.push(json!({
                "districts": districts,
                "foundries": count_building(&pl.dev, PlanetBuildingKind::AlloyFoundry),
                "hitech": count_building(&pl.dev, PlanetBuildingKind::HiTechFab),
                "fortresses": count_building(&pl.dev, PlanetBuildingKind::PlanetaryFortress),
                "monthly_gdp_milli": pl.dev.economy.monthly_gdp.raw().max(0),
                "population": pl.population.max(0),
                "infra_score_bp": pl.infra_score_bp,
            }));
        }

        let mut corp_small: i64 = 0;
        let mut corp_med: i64 = 0;
        let mut corp_cap: i64 = 0;
        for corp in world.corps.values() {
            if corp.host_polity_id != *pid || corp.receivership_active {
                continue;
            }
            for (scale, yard) in &corp.assembly_yards {
                match scale {
                    YardScale::Small => corp_small += i64::from(yard.berths),
                    YardScale::Medium => corp_med += i64::from(yard.berths),
                    YardScale::Capital => corp_cap += i64::from(yard.berths),
                }
            }
        }

        let mut reg_yards_json: Vec<Value> = Vec::new();
        for yard in world.contracts.regional_shipyards.yards.values() {
            if yard.polity_id != *pid
                || yard.is_shutdown_by_crown
                || world
                    .governance
                    .regime_book
                    .shutdown_governor_shipyards
                    .contains(&yard.planet_id)
            {
                continue;
            }
            let sc_str = match yard.max_yard_scale {
                YardScale::Small => "small",
                YardScale::Medium => "medium",
                YardScale::Capital => "capital",
            };
            reg_yards_json.push(json!({
                "scale": sc_str,
                "bays": yard.slipway_bays.max(1),
                "prof_bp": yard.proficiency_bp_with_luts(world.luts(), yard.max_yard_scale),
            }));
        }

        let offensive_wars = world
            .ledger
            .wars
            .values()
            .filter(|w| {
                w.initiator == *pid
                    && matches!(w.initiator_goal, WarGoal::Annex | WarGoal::Vassalize)
            })
            .count() as i64;
        let occupied_foreign = world
            .galaxy
            .systems
            .values()
            .filter(|s| {
                s.occupied_by.as_deref() == Some(pid.as_str())
                    && s.owner_polity.as_deref() != Some(pid.as_str())
            })
            .count() as i64;

        let max_fat = policy::max_planet_fatigue_bp(world, pid);
        let at_war_any_alive = pol.diplomacy.iter().any(|(oid, d)| {
            matches!(d, DiplomaticState::War { .. })
                && world.polities.get(oid).is_some_and(|op| !op.defeated)
        });

        let mut dip_map = serde_json::Map::new();
        let mut truce_map = serde_json::Map::new();
        let mut hops_map = serde_json::Map::new();
        for oid in &civ_pids {
            if oid == pid {
                continue;
            }
            dip_map.insert(
                oid.clone(),
                Value::String(dip_state_slug(pol.diplomacy.get(oid)).to_string()),
            );
            truce_map.insert(oid.clone(), Value::Bool(in_unexpired_truce(world, pid, oid)));
            let h_val = min_border_hops_indexed(world, routes, &systems_by_owner, pid, oid)
                .map(|h| h as i64)
                .unwrap_or(-1);
            hops_map.insert(oid.clone(), json!(h_val));
        }

        let min_sw_hops = swarm_hop_idx
            .min_hops_for_polity(world, routes, pid)
            .map(|h| h as i64)
            .unwrap_or(-1);
        let engine_t = i64::from(crate::v2::void_swarm::void_swarm_threat_bp_for_polity(
            world, pid,
        ));

        json!({
            "id": pid,
            "ships": ships,
            "planets": planets_json,
            "corp_small_berths": corp_small,
            "corp_medium_berths": corp_med,
            "corp_capital_berths": corp_cap,
            "regional_yards": reg_yards_json,
            "offensive_wars_initiated": offensive_wars,
            "occupied_foreign_systems": occupied_foreign,
            "max_fatigue_bp": max_fat,
            "at_war_any_alive": at_war_any_alive,
            "diplomacy": dip_map,
            "truce_map": truce_map,
            "hops_map": hops_map,
            "min_swarm_hops": min_sw_hops,
            "engine_swarm_threat_bp": engine_t,
        })
    };

    let polities_json: Vec<Value> = if civ_pids.len() >= PAR_GEO_POLITY_THRESHOLD {
        crate::v2::daily_pool::daily_par_map(&civ_pids, build_polity_json)
    } else {
        civ_pids.iter().map(build_polity_json).collect()
    };

    let ctx = json!({
        "polities": polities_json,
        "swarm_warship_power": swarm_wp,
        "swarm_hive_node_count": swarm_nodes,
        "swarm_has_active_presence": swarm_presence,
    });

    if let Ok(val) = eval_world_lua_policy(world, GEO_SCRIPT, "evaluate_geopolitical_system", &ctx) {
        if let Some(parsed) = parse_lua_geo_eval(&val, swarm_systems.clone()) {
            return parsed;
        }
    }
    evaluate_geopolitical_system_with_routes_baked(world, routes)
}

fn parse_lua_geo_eval(
    val: &Value,
    swarm_systems: BTreeSet<String>,
) -> Option<GeopoliticalSystemEvaluation> {
    let powers_arr = val.get("powers")?.as_array()?;
    let mut power_by_polity = BTreeMap::new();
    for item in powers_arr {
        let pid = item.get("polity_id")?.as_str()?.to_string();
        power_by_polity.insert(
            pid.clone(),
            PolityCompositePower {
                polity_id: pid,
                warship_power: item.get("warship_power")?.as_i64()?,
                industrial_power: item.get("industrial_power")?.as_i64()?,
                slipway_power: item.get("slipway_power")?.as_i64()?,
                total_power: item.get("total_power")?.as_i64()?,
                power_share_bp: item.get("power_share_bp")?.as_i64()?,
            },
        );
    }
    let hid_raw = val.get("hegemon_polity_id").and_then(Value::as_str).unwrap_or("");
    let hegemon_polity_id = (!hid_raw.is_empty()).then(|| hid_raw.to_string());

    let mut b2_balancing_coalition = BTreeSet::new();
    if let Some(arr) = val.get("b2_balancing_coalition").and_then(Value::as_array) {
        for x in arr {
            if let Some(s) = x.as_str() {
                b2_balancing_coalition.insert(s.to_string());
            }
        }
    }

    let mut swarm_threat_bp_by_polity = BTreeMap::new();
    if let Some(obj) = val.get("swarm_threat_bp_by_polity").and_then(Value::as_object) {
        for (k, v) in obj {
            if let Some(t) = v.as_i64() {
                swarm_threat_bp_by_polity.insert(k.clone(), t);
            }
        }
    }

    Some(GeopoliticalSystemEvaluation {
        power_by_polity,
        total_civilized_power: val.get("total_civilized_power")?.as_i64()?,
        max_power_share_bp: val.get("max_power_share_bp")?.as_i64()?,
        hegemon_threshold_bp: val.get("hegemon_threshold_bp")?.as_i64()?,
        hegemon_polity_id,
        b2_balancing_coalition,
        b2_coalition_ready_to_contain: val
            .get("b2_coalition_ready_to_contain")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        swarm_active: val.get("swarm_active").and_then(Value::as_bool).unwrap_or(false),
        swarm_total_power: val.get("swarm_total_power").and_then(Value::as_i64).unwrap_or(0),
        swarm_systems,
        swarm_threat_bp_by_polity,
    })
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct WarshipSysStats {
    pub(crate) accel_sum: i128,
    pub(crate) evasion_sum: i128,
    pub(crate) cnt: i128,
    pub(crate) has_capital_prize: bool,
}

/// Single-pass daily ship index built alongside `evaluate_geopolitical_system_with_routes_baked`,
/// eliminating redundant per-polity `world.assets.ships.values()` scans in `react_daily`.
#[derive(Default)]
pub(crate) struct DailyTacticalShipIndex<'a> {
    pub(crate) undercrewed_by_polity: BTreeMap<&'a str, Vec<(u8, &'a ShipInstance)>>,
    pub(crate) crisis_warship_systems_by_polity: BTreeMap<&'a str, BTreeSet<&'a str>>,
    pub(crate) polity_warship_sys_stats: BTreeMap<&'a str, BTreeMap<&'a str, WarshipSysStats>>,
}

#[inline]
fn compute_single_warship_contrib(
    ship: &ShipInstance,
    non_civ: bool,
    hp_div_i64: i64,
    arm_div_i64: i64,
    uncrewed_bp_i64: i64,
) -> i64 {
    let base_i128 = i128::from(ship.specs.firepower_milli.max(0))
        + i128::from(ship.specs.max_hp_milli.max(0) / hp_div_i64)
        + i128::from(ship.specs.armor_milli.max(0) / arm_div_i64);
    if non_civ {
        base_i128 as i64
    } else if ship.crew_assigned < ship.specs.crew_min {
        if uncrewed_bp_i64 == 10_000 {
            base_i128 as i64
        } else if base_i128 <= (i64::MAX / 100_000) as i128
            && uncrewed_bp_i64.unsigned_abs() <= 100_000
        {
            ((base_i128 as i64) * uncrewed_bp_i64) / 10_000
        } else {
            ((base_i128 * i128::from(uncrewed_bp_i64)) / 10_000) as i64
        }
    } else if ship.specs.crew_nominal == 0 || ship.crew_assigned >= ship.specs.crew_nominal {
        base_i128 as i64
    } else {
        let crew_factor_bp =
            (i64::from(ship.crew_assigned) * 10_000) / i64::from(ship.specs.crew_nominal);
        if base_i128 <= (i64::MAX / 10_000) as i128 {
            ((base_i128 as i64) * crew_factor_bp) / 10_000
        } else {
            ((base_i128 * i128::from(crew_factor_bp)) / 10_000) as i64
        }
    }
}

#[inline]
fn engine_swarm_ship_composite_power(specs: &crate::v2::types::FrozenShipSpecs) -> i64 {
    specs
        .firepower_milli
        .saturating_add(specs.armor_milli / 2)
        .saturating_add(specs.max_hp_milli / 10)
        .max(1)
}

/// Zero-Lua (`DailyLuaCalls == 0`) daily geopolitical evaluator backed 100% by `baked_ai.lua`
/// (`world.luts().baked_rules`).
pub(crate) fn evaluate_geopolitical_system_with_routes_baked(
    world: &WorldV2,
    routes: &SovereignRouteTable,
) -> GeopoliticalSystemEvaluation {
    evaluate_geopolitical_and_tactical_daily_baked_inner(world, routes, false, false).0
}

/// Fused single-pass daily geopolitical evaluator + tactical ship index (`DailyLuaCalls == 0`).
pub(crate) fn evaluate_geopolitical_and_tactical_daily_baked<'a>(
    world: &'a WorldV2,
    routes: &SovereignRouteTable,
    collect_warship_sys: bool,
) -> (GeopoliticalSystemEvaluation, DailyTacticalShipIndex<'a>) {
    evaluate_geopolitical_and_tactical_daily_baked_inner(world, routes, true, collect_warship_sys)
}

#[derive(Debug, Clone, Copy)]
struct GeoCompositePowerCfg {
    uncrewed_bp_i64: i64,
    hp_div_i64: i64,
    arm_div_i64: i64,
    dist_w: i64,
    fh_w: i64,
    fort_w: i64,
    gdp_div: i64,
    pop_mult: i64,
    infra_min: i64,
    infra_max: i64,
    cb_small: i64,
    cb_med: i64,
    cb_cap: i64,
    rb_small: i64,
    rb_med: i64,
    rb_cap: i64,
    rprof_min: i64,
    rprof_max: i64,
}

impl GeoCompositePowerCfg {
    fn from_world(world: &WorldV2) -> Self {
        thread_local! {
            static GEO_CFG_CACHE: std::cell::RefCell<
                Option<(String, usize, GeoCompositePowerCfg)>,
            > = const { std::cell::RefCell::new(None) };
        }
        let data = world.data();
        let luts = world.luts();
        let luts_ptr = luts as *const sc_v2_data::ops::lut::BakedLutBank as usize;
        if let Some(hit) = GEO_CFG_CACHE.with(|c| {
            let b = c.borrow();
            if let Some((ref bh, lp, cfg)) = *b {
                if bh == &data.bundle_hash && lp == luts_ptr {
                    return Some(cfg);
                }
            }
            None
        }) {
            return hit;
        }
        let geo_cfg = luts.rule_at("/daily_polity/geopolitics");
        let cp_cfg = geo_cfg.and_then(|v| v.get("composite_power"));
        let cfg = Self {
            uncrewed_bp_i64: baked_cfg_i64(cp_cfg, "uncrewed_warship_factor_bp", 2_000),
            hp_div_i64: baked_cfg_i64(cp_cfg, "warship_hp_div", 5).max(1),
            arm_div_i64: baked_cfg_i64(cp_cfg, "warship_armor_div", 4).max(1),
            dist_w: baked_cfg_i64(cp_cfg, "planet_district_weight", 16_000),
            fh_w: baked_cfg_i64(cp_cfg, "planet_foundry_hitech_weight", 48_000),
            fort_w: baked_cfg_i64(cp_cfg, "planet_fortress_weight", 24_000),
            gdp_div: baked_cfg_i64(cp_cfg, "planet_gdp_div", 8).max(1),
            pop_mult: baked_cfg_i64(cp_cfg, "planet_pop_mult", 18),
            infra_min: baked_cfg_i64(cp_cfg, "planet_infra_min_bp", 3_000),
            infra_max: baked_cfg_i64(cp_cfg, "planet_infra_max_bp", 14_000),
            cb_small: baked_cfg_i64(cp_cfg, "corp_berth_small", 32_000),
            cb_med: baked_cfg_i64(cp_cfg, "corp_berth_medium", 78_000),
            cb_cap: baked_cfg_i64(cp_cfg, "corp_berth_capital", 165_000),
            rb_small: baked_cfg_i64(cp_cfg, "regional_bay_small", 24_000),
            rb_med: baked_cfg_i64(cp_cfg, "regional_bay_medium", 58_000),
            rb_cap: baked_cfg_i64(cp_cfg, "regional_bay_capital", 125_000),
            rprof_min: baked_cfg_i64(cp_cfg, "regional_prof_min_bp", 3_000),
            rprof_max: baked_cfg_i64(cp_cfg, "regional_prof_max_bp", 13_000),
        };
        GEO_CFG_CACHE.with(|c| {
            *c.borrow_mut() = Some((data.bundle_hash.clone(), luts_ptr, cfg));
        });
        cfg
    }
}

fn evaluate_geopolitical_and_tactical_daily_baked_inner<'a>(
    world: &'a WorldV2,
    routes: &SovereignRouteTable,
    collect_undercrewed: bool,
    collect_warship_sys: bool,
) -> (GeopoliticalSystemEvaluation, DailyTacticalShipIndex<'a>) {
    let luts = world.luts();
    let geo_cfg = luts.rule_at("/daily_polity/geopolitics");
    let thr_cfg = geo_cfg.and_then(|v| v.get("thresholds"));
    let prox_cfg = geo_cfg.and_then(|v| v.get("swarm_proximity_decay_bp"));
    let GeoCompositePowerCfg {
        uncrewed_bp_i64,
        hp_div_i64,
        arm_div_i64,
        dist_w,
        fh_w,
        fort_w,
        gdp_div,
        pop_mult,
        infra_min,
        infra_max,
        cb_small,
        cb_med,
        cb_cap,
        rb_small,
        rb_med,
        rb_cap,
        rprof_min,
        rprof_max,
    } = GeoCompositePowerCfg::from_world(world);

    let n_pol = world.polities.len();
    let mut pol_keys: Vec<&'a str> = Vec::with_capacity(n_pol);
    let mut pol_non_civ: Vec<bool> = Vec::with_capacity(n_pol);
    let mut pol_defeated: Vec<bool> = Vec::with_capacity(n_pol);
    let mut pol_is_crisis: Vec<bool> = Vec::with_capacity(n_pol);
    let mut pol_is_wild: Vec<bool> = Vec::with_capacity(n_pol);
    let mut active_crisis_indices: Vec<usize> = Vec::new();

    for (pid, pol) in &world.polities {
        let ps = pid.as_str();
        let idx = pol_keys.len();
        let is_crisis = is_crisis_polity(world, ps);
        pol_keys.push(ps);
        pol_non_civ.push(crate::v2::wild_factions::is_non_civilized_polity(ps));
        pol_defeated.push(pol.defeated);
        pol_is_crisis.push(is_crisis);
        pol_is_wild.push(crate::v2::wild_factions::is_wild_faction_polity(ps));
        if !pol.defeated && is_crisis {
            active_crisis_indices.push(idx);
        }
    }

    // Sorted by house_id (since `world.governance.houses` is a `BTreeMap`):
    // `(house_id, polity_idx, polity_id, is_loyal, polity_alive)`.
    let house_info: Vec<(&'a str, Option<usize>, &'a str, bool, bool)> = world
        .governance
        .houses
        .iter()
        .map(|(hid, h)| {
            let p_idx = pol_keys.binary_search(&h.polity_id.as_str()).ok();
            let p_alive = p_idx.is_some_and(|i| !pol_defeated[i]);
            (
                hid.as_str(),
                p_idx,
                h.polity_id.as_str(),
                h.stance != HouseStance::Revolting,
                p_alive,
            )
        })
        .collect();

    let swarm_book = &world.governance.void_swarm;
    let is_brood_invasion = swarm_book.enabled
        && swarm_book.stage == crate::v2::void_swarm::VoidSwarmStage::BroodInvasion;

    // 1) SINGLE pass over `world.assets.ships`: computes polity composite warship power,
    //    Swarm/Civilized engine fleet power (during BroodInvasion), undercrewed ship lists,
    //    and per-(polity, system) tactical warship aggregates simultaneously!
    let mut pol_warship: Vec<i64> = vec![0; n_pol];
    let mut swarm_engine_fleet_power: i64 = 0;
    let mut civ_engine_fleet_power: i64 = 0;
    let mut tactical_idx = DailyTacticalShipIndex::default();

    let mut last_pid: &str = "";
    let mut last_idx: Option<usize> = None;
    let mut last_non_civ = false;
    let mut last_crisis = false;
    let mut last_wild = false;
    let mut last_alive = false;

    for ship in world.assets.ships.values() {
        if collect_undercrewed && ship.crew_assigned < ship.specs.crew_nominal {
            if let OwnerId::Polity(ref pid) = ship.owner {
                let prio = if is_warship(ship.specs.hull_class) {
                    if ship.crew_assigned < ship.specs.crew_min {
                        0u8
                    } else {
                        1u8
                    }
                } else {
                    2u8
                };
                tactical_idx
                    .undercrewed_by_polity
                    .entry(pid.as_str())
                    .or_default()
                    .push((prio, ship));
            }
        }

        if ship.hp_milli <= 0 {
            continue;
        }

        if is_brood_invasion {
            if let OwnerId::Polity(ref pid) = ship.owner {
                if pid == VOID_SWARM_POLITY_ID {
                    swarm_engine_fleet_power = swarm_engine_fleet_power
                        .saturating_add(engine_swarm_ship_composite_power(&ship.specs));
                }
            }
        }

        if !is_warship(ship.specs.hull_class) {
            continue;
        }

        match &ship.owner {
            OwnerId::Polity(ref pid_s) => {
                let pid = pid_s.as_str();
                let (idx_opt, non_civ, is_crisis, is_wild, is_alive) =
                    if pid == last_pid && !last_pid.is_empty() {
                        (last_idx, last_non_civ, last_crisis, last_wild, last_alive)
                    } else {
                        let found = pol_keys.binary_search(&pid).ok();
                        let (nc, cr, wl, al) = match found {
                            Some(i) => (
                                pol_non_civ[i],
                                pol_is_crisis[i],
                                pol_is_wild[i],
                                !pol_defeated[i],
                            ),
                            None => (
                                crate::v2::wild_factions::is_non_civilized_polity(pid),
                                is_crisis_polity(world, pid),
                                crate::v2::wild_factions::is_wild_faction_polity(pid),
                                false,
                            ),
                        };
                        last_pid = pid;
                        last_idx = found;
                        last_non_civ = nc;
                        last_crisis = cr;
                        last_wild = wl;
                        last_alive = al;
                        (found, nc, cr, wl, al)
                    };

                if is_brood_invasion && !non_civ && is_alive {
                    civ_engine_fleet_power = civ_engine_fleet_power
                        .saturating_add(engine_swarm_ship_composite_power(&ship.specs));
                }

                if let Some(i) = idx_opt {
                    let contrib = compute_single_warship_contrib(
                        ship,
                        non_civ,
                        hp_div_i64,
                        arm_div_i64,
                        uncrewed_bp_i64,
                    );
                    pol_warship[i] = pol_warship[i].saturating_add(contrib);
                }

                if collect_warship_sys {
                    if let LocationId::System(ref s) | LocationId::Depot(ref s) = ship.location {
                        let ship_sys = s.as_str();
                        if is_crisis {
                            tactical_idx
                                .crisis_warship_systems_by_polity
                                .entry(pid)
                                .or_default()
                                .insert(ship_sys);
                        } else {
                            let agg = tactical_idx
                                .polity_warship_sys_stats
                                .entry(pid)
                                .or_default()
                                .entry(ship_sys)
                                .or_default();
                            agg.accel_sum += ship.specs.accel_milli.max(1) as i128;
                            agg.evasion_sum += i128::from(ship.specs.evasion_bp);
                            agg.cnt += 1;
                            if !is_wild
                                && !agg.has_capital_prize
                                && ship_is_high_value_boarding_prize(world, ship)
                            {
                                agg.has_capital_prize = true;
                            }
                        }
                    }
                }
            }
            OwnerId::NobleHouse(ref hid_s) => {
                if let Ok(hi) = house_info.binary_search_by_key(&hid_s.as_str(), |x| x.0) {
                    let (_, idx_opt, _, is_loyal, is_alive) = house_info[hi];
                    if is_brood_invasion && is_alive {
                        civ_engine_fleet_power = civ_engine_fleet_power
                            .saturating_add(engine_swarm_ship_composite_power(&ship.specs));
                    }
                    if is_loyal {
                        if let Some(i) = idx_opt {
                            let contrib = compute_single_warship_contrib(
                                ship,
                                pol_non_civ[i],
                                hp_div_i64,
                                arm_div_i64,
                                uncrewed_bp_i64,
                            );
                            pol_warship[i] = pol_warship[i].saturating_add(contrib);
                        }
                    }
                }
            }
            _ => {}
        }
    }
    if collect_undercrewed {
        for vec in tactical_idx.undercrewed_by_polity.values_mut() {
            vec.sort_by_key(|&(prio, _)| prio);
        }
    }

    // 2) Collect Swarm facts + detect whether any star system is currently occupied (single galaxy pass).
    let mut swarm_wp: i64 = 0;
    let mut swarm_nodes: i64 = 0;
    let mut swarm_systems: BTreeSet<String> = BTreeSet::new();
    let mut swarm_presence = false;
    let mut any_occupied_system = false;

    for &ci in &active_crisis_indices {
        let cpid = pol_keys[ci];
        let sp = pol_warship[ci];
        swarm_wp = swarm_wp.saturating_add(sp);
        if sp > 0 {
            swarm_presence = true;
        }
        if let Some(pol) = world.polities.get(cpid) {
            for flt in pol.fleets.values() {
                if !flt.ship_ids.is_empty()
                    && flt
                        .ship_ids
                        .iter()
                        .any(|sid| world.assets.ships.get(sid).is_some_and(|s| s.hp_milli > 0))
                {
                    swarm_systems.insert(flt.system_id.clone());
                    swarm_presence = true;
                }
            }
        }
    }
    for sys in world.galaxy.systems.values() {
        if sys.occupied_by.is_some() {
            any_occupied_system = true;
        }
        if !active_crisis_indices.is_empty() {
            let own = sys.owner_polity.as_deref();
            let occ = sys.occupied_by.as_deref();
            for &ci in &active_crisis_indices {
                let cpid = pol_keys[ci];
                if own == Some(cpid) || occ == Some(cpid) {
                    swarm_systems.insert(sys.id.clone());
                    swarm_nodes += 1;
                    swarm_presence = true;
                }
            }
        }
    }
    if is_brood_invasion {
        for hsid in &swarm_book.hive_system_ids {
            swarm_systems.insert(hsid.clone());
            swarm_nodes += 1;
            swarm_presence = true;
        }
    }

    // 3) Industrial power (flat `Vec<i64>`, skips `systems.get` completely when no system is occupied).
    let mut pol_ind: Vec<i64> = vec![0; n_pol];
    let mut last_ind_pid: &str = "";
    let mut last_ind_idx: Option<usize> = None;
    for pl in world.galaxy.planets.values() {
        let Some(pid) = pl.owner_polity.as_deref() else {
            continue;
        };
        if pl.stage != ColonizationStage::Operational {
            continue;
        }
        if any_occupied_system
            && world
                .galaxy
                .systems
                .get(&pl.system_id)
                .and_then(|s| s.occupied_by.as_deref())
                .is_some_and(|occ| occ != pid)
        {
            continue;
        }
        let idx_opt = if pid == last_ind_pid && !last_ind_pid.is_empty() {
            last_ind_idx
        } else {
            let found = pol_keys.binary_search(&pid).ok();
            last_ind_pid = pid;
            last_ind_idx = found;
            found
        };
        let Some(pi) = idx_opt else {
            continue;
        };
        let districts: i64 = pl
            .dev
            .districts
            .values()
            .map(|&v| i64::from(v))
            .sum::<i64>()
            .max(1);
        let mut foundries: i64 = 0;
        let mut hitech: i64 = 0;
        let mut fortresses: i64 = 0;
        for &b in &pl.dev.buildings {
            match b {
                PlanetBuildingKind::AlloyFoundry => foundries += 1,
                PlanetBuildingKind::HiTechFab => hitech += 1,
                PlanetBuildingKind::PlanetaryFortress => fortresses += 1,
                _ => {}
            }
        }
        let raw_planet = districts * dist_w
            + (foundries + hitech) * fh_w
            + fortresses * fort_w
            + (pl.dev.economy.monthly_gdp.raw().max(0)) / gdp_div
            + pl.population.max(0) * pop_mult;
        let infra_bp = i64::from(pl.infra_score_bp).clamp(infra_min, infra_max);
        let term: i64 = if raw_planet.unsigned_abs() <= (i64::MAX / 100_000) as u64
            && infra_bp.unsigned_abs() <= 100_000
        {
            (raw_planet * infra_bp) / 10_000
        } else {
            ((i128::from(raw_planet) * i128::from(infra_bp)) / 10_000) as i64
        };
        pol_ind[pi] = pol_ind[pi].saturating_add(term);
    }

    // 4) Slipway power (flat `Vec<i64>`, zero intermediate `BTreeMap`).
    let mut pol_slip: Vec<i64> = vec![0; n_pol];
    for corp in world.corps.values() {
        if corp.receivership_active {
            continue;
        }
        let Ok(pi) = pol_keys.binary_search(&corp.host_polity_id.as_str()) else {
            continue;
        };
        let slip = &mut pol_slip[pi];
        for (scale, yard) in &corp.assembly_yards {
            let per_berth = match scale {
                YardScale::Small => cb_small,
                YardScale::Medium => cb_med,
                YardScale::Capital => cb_cap,
            };
            *slip = slip.saturating_add(per_berth * i64::from(yard.berths));
        }
    }
    let has_shutdown_gov = !world
        .governance
        .regime_book
        .shutdown_governor_shipyards
        .is_empty();
    for yard in world.contracts.regional_shipyards.yards.values() {
        if yard.is_shutdown_by_crown
            || (has_shutdown_gov
                && world
                    .governance
                    .regime_book
                    .shutdown_governor_shipyards
                    .contains(&yard.planet_id))
        {
            continue;
        }
        let Ok(pi) = pol_keys.binary_search(&yard.polity_id.as_str()) else {
            continue;
        };
        let base_bay = match yard.max_yard_scale {
            YardScale::Small => rb_small,
            YardScale::Medium => rb_med,
            YardScale::Capital => rb_cap,
        };
        let prof_bp = i64::from(yard.proficiency_bp_with_luts(luts, yard.max_yard_scale))
            .clamp(rprof_min, rprof_max);
        let bays = i64::from(yard.slipway_bays.max(1));
        let term: i64 = if base_bay.unsigned_abs() <= (i64::MAX / 1_000_000) as u64
            && bays <= 10
            && prof_bp.unsigned_abs() <= 100_000
        {
            ((base_bay * bays) * prof_bp) / 10_000
        } else {
            (((i128::from(base_bay) * i128::from(bays)) * i128::from(prof_bp)) / 10_000) as i64
        };
        pol_slip[pi] = pol_slip[pi].saturating_add(term);
    }

    // 5) Civilized polity composite power table.
    let mut power_by_polity: BTreeMap<String, PolityCompositePower> = BTreeMap::new();
    let mut civ_pol_indices: Vec<(usize, &'a str)> = Vec::with_capacity(n_pol);
    let mut total_civilized_power: i64 = 0;
    for (i, &pid) in pol_keys.iter().enumerate() {
        if pol_defeated[i]
            || pol_is_crisis[i]
            || pol_is_wild[i]
            || world.governance.regime_book.active_civil_wars.contains_key(pid)
        {
            continue;
        }
        let wp = pol_warship[i];
        let ip = pol_ind[i];
        let sp = pol_slip[i];
        let tot = (wp + ip + sp).max(1);
        total_civilized_power = total_civilized_power.saturating_add(tot);
        civ_pol_indices.push((i, pid));
        power_by_polity.insert(
            pid.to_string(),
            PolityCompositePower {
                polity_id: pid.to_string(),
                warship_power: wp,
                industrial_power: ip,
                slipway_power: sp,
                total_power: tot,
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

    let hive_node_pwr = baked_cfg_i64(thr_cfg, "swarm_hive_node_power", 85_000);
    let swarm_total_power = swarm_wp.saturating_add(swarm_nodes.saturating_mul(hive_node_pwr));
    let swarm_active = swarm_presence && swarm_total_power > 0;
    let swarm_unity_thr = baked_cfg_i64(thr_cfg, "swarm_unity_front_threshold_bp", 2_200);
    let swarm_ratio_floor = baked_cfg_i64(thr_cfg, "swarm_base_ratio_floor_bp", 2_650);
    let swarm_ref_div = baked_cfg_i64(thr_cfg, "swarm_civ_power_ref_div", 3).max(1);

    let hop_0_bp = baked_cfg_i64(prox_cfg, "hop_0", 16_000);
    let hop_1_bp = baked_cfg_i64(prox_cfg, "hop_1", 14_200);
    let hop_2_bp = baked_cfg_i64(prox_cfg, "hop_2", 12_600);
    let hop_3_4_bp = baked_cfg_i64(prox_cfg, "hop_3_4", 11_200);
    let hop_5_7_bp = baked_cfg_i64(prox_cfg, "hop_5_7", 9_800);
    let hop_far_bp = baked_cfg_i64(prox_cfg, "hop_far", 8_400);

    // 6) Engine Swarm threat via `routes.dist` directly (ZERO redundant ship scans, ZERO BFS BTreeMap!).
    let mut engine_threat_by_pol: Vec<i64> = vec![0; n_pol];
    if swarm_book.enabled {
        match swarm_book.stage {
            crate::v2::void_swarm::VoidSwarmStage::Dormant
            | crate::v2::void_swarm::VoidSwarmStage::Purged => {}
            crate::v2::void_swarm::VoidSwarmStage::SubspaceTremors => {
                let daily = luts.rule_at("/swarm_daily").unwrap();
                let threat_bp =
                    i64::from(daily["threat"]["tremors_threat_bp"].as_i64().unwrap() as u32);
                for &(pi, pid) in &civ_pol_indices {
                    if pid != VOID_SWARM_POLITY_ID {
                        engine_threat_by_pol[pi] = threat_bp;
                    }
                }
            }
            crate::v2::void_swarm::VoidSwarmStage::BroodInvasion => {
                let daily = luts.rule_at("/swarm_daily").unwrap();
                let tm = |key: &str| i128::from(daily["threat"][key].as_i64().unwrap());
                let base = tm("invasion_base_bp");
                let power = (i128::from(swarm_engine_fleet_power) * tm("power_weight_bp")
                    / i128::from(civ_engine_fleet_power.max(1)))
                .clamp(tm("power_floor_bp"), tm("power_cap_bp"));
                let hives = (swarm_book.hive_system_ids.len() as i128
                    * tm("per_hive_pressure_bp"))
                .min(tm("max_hive_pressure_bp"));
                let pressure_offset_bp = tm("pressure_offset_bp");
                let hop_far_bonus_bp = tm("hop_far_bonus_bp");
                let proximity_by_hop: Vec<i128> = daily["proximity"]
                    .as_array()
                    .map(|arr| {
                        arr.iter()
                            .map(|v| v.as_i64().map(i128::from).unwrap_or(hop_far_bonus_bp))
                            .collect()
                    })
                    .unwrap_or_default();

                let mut swarm_sources: BTreeSet<&str> = swarm_book
                    .hive_system_ids
                    .iter()
                    .map(String::as_str)
                    .collect();
                if let Some(sw) = world.polities.get(VOID_SWARM_POLITY_ID) {
                    for f in sw.fleets.values() {
                        if !f.ship_ids.is_empty() {
                            swarm_sources.insert(f.system_id.as_str());
                        }
                    }
                }
                if swarm_sources.is_empty() {
                    for sid in &swarm_book.tremor_system_ids {
                        swarm_sources.insert(sid.as_str());
                    }
                }

                let mut src_idxs: Vec<usize> = Vec::with_capacity(swarm_sources.len());
                let mut has_unmapped_source = false;
                for &src in &swarm_sources {
                    if let Some(u) = routes.idx(src) {
                        src_idxs.push(u);
                    } else {
                        has_unmapped_source = true;
                    }
                }

                let mut dist_from_swarm: Vec<u16> = vec![u16::MAX; routes.n];
                for &src in &src_idxs {
                    let row = &routes.dist[src * routes.n..(src + 1) * routes.n];
                    for (dst, &d) in row.iter().enumerate() {
                        if d < dist_from_swarm[dst] {
                            dist_from_swarm[dst] = d;
                        }
                    }
                }

                let mut min_owned_hops_by_pol: Vec<u16> = vec![u16::MAX; n_pol];
                if !src_idxs.is_empty() {
                    for (i, sys) in world.galaxy.systems.values().enumerate() {
                        let Some(owner) = sys.owner_polity.as_deref() else {
                            continue;
                        };
                        let u_opt =
                            if routes.sys_ids.get(i).map(String::as_str) == Some(sys.id.as_str()) {
                                Some(i)
                            } else {
                                routes.idx(&sys.id)
                            };
                        if let Some(u) = u_opt {
                            let d = dist_from_swarm[u];
                            if d != u16::MAX {
                                if let Ok(pi) = pol_keys.binary_search(&owner) {
                                    if d < min_owned_hops_by_pol[pi] {
                                        min_owned_hops_by_pol[pi] = d;
                                    }
                                }
                            }
                        }
                    }
                }

                for &(pi, pid) in &civ_pol_indices {
                    if pid == VOID_SWARM_POLITY_ID {
                        continue;
                    }
                    let owned_d =
                        (min_owned_hops_by_pol[pi] != u16::MAX).then_some(min_owned_hops_by_pol[pi]);
                    let cap_d = world.polities.get(pid).and_then(|pol| {
                        let cap = pol.capital_system_id.as_str();
                        if has_unmapped_source && swarm_sources.contains(cap) {
                            return Some(0u16);
                        }
                        routes
                            .idx(cap)
                            .map(|u| dist_from_swarm[u])
                            .filter(|&d| d != u16::MAX)
                    });
                    let hops = match (owned_d, cap_d) {
                        (Some(a), Some(b)) => a.min(b) as usize,
                        (Some(a), None) | (None, Some(a)) => a as usize,
                        (None, None) => 99,
                    };
                    let proximity = proximity_by_hop
                        .get(hops)
                        .copied()
                        .unwrap_or(hop_far_bonus_bp);
                    engine_threat_by_pol[pi] = i64::from(
                        (base + power + proximity + hives - pressure_offset_bp)
                            .clamp(base, 10_000) as u32,
                    );
                }
            }
        }
    }

    let swarm_hop_idx = if swarm_active {
        Some(SwarmHopIndex::build(world, routes, &swarm_systems))
    } else {
        None
    };
    let ref_denom = (total_civilized_power / swarm_ref_div).max(1);
    let base_ratio = if swarm_active {
        ((swarm_total_power as i128 * 10_000) / (ref_denom as i128))
            .clamp(swarm_ratio_floor as i128, 10_000) as i64
    } else {
        0
    };

    let mut swarm_threat_bp_by_polity: BTreeMap<String, i64> = BTreeMap::new();
    for &(pi, pid) in &civ_pol_indices {
        let engine_t = engine_threat_by_pol[pi];
        let val = if let Some(ref hop_idx) = swarm_hop_idx {
            let min_d = hop_idx.min_hops_for_polity(world, routes, pid);
            let prox_bp = match min_d {
                Some(0) => hop_0_bp,
                Some(1) => hop_1_bp,
                Some(2) => hop_2_bp,
                Some(3 | 4) => hop_3_4_bp,
                Some(5..=7) => hop_5_7_bp,
                _ => hop_far_bp,
            };
            let t_bp = ((base_ratio as i128 * prox_bp as i128) / 10_000)
                .clamp(swarm_unity_thr as i128, 10_000) as i64;
            t_bp.max(engine_t)
        } else {
            engine_t
        };
        swarm_threat_bp_by_polity.insert(pid.to_string(), val);
    }

    let civ_count = power_by_polity.len();
    let min_pols = baked_cfg_i64(thr_cfg, "hegemon_min_polities", 3) as usize;
    let heg_base_thr = baked_cfg_i64(thr_cfg, "hegemon_power_share_threshold_bp", 2_350);
    let heg_sym_margin = baked_cfg_i64(thr_cfg, "hegemon_symmetric_margin_bp", 700);
    let hegemon_threshold_bp = if civ_count < min_pols {
        baked_cfg_i64(thr_cfg, "hegemon_disabled_threshold_bp", 10_001)
    } else {
        heg_base_thr.max((10_000 / (civ_count as i64)) + heg_sym_margin)
    };
    let hegemon_polity_id = top_polity.and_then(|(share, _, hid)| {
        (civ_count >= min_pols && share >= hegemon_threshold_bp).then_some(hid)
    });

    (
        GeopoliticalSystemEvaluation {
            power_by_polity,
            total_civilized_power,
            max_power_share_bp,
            hegemon_threshold_bp,
            hegemon_polity_id,
            b2_balancing_coalition: BTreeSet::new(),
            b2_coalition_ready_to_contain: false,
            swarm_active,
            swarm_total_power,
            swarm_systems,
            swarm_threat_bp_by_polity,
        },
        tactical_idx,
    )
}

pub(crate) fn classify_polity_equilibrium_with_world(
    world: &WorldV2,
    eval: &GeopoliticalSystemEvaluation,
    polity_id: &str,
) -> GeopoliticalEquilibrium {
    let t_swarm = eval
        .swarm_threat_bp_by_polity
        .get(polity_id)
        .copied()
        .unwrap_or(0);
    let ctx = json!({
        "swarm_threat_bp": t_swarm,
        "has_hegemon": eval.hegemon_polity_id.is_some(),
    });
    if let Ok(val) = eval_world_lua_policy(world, GEO_SCRIPT, "classify_polity_equilibrium", &ctx) {
        if let Some(s) = val.get("equilibrium").and_then(Value::as_str) {
            return parse_equilibrium_slug(s);
        }
    }
    classify_polity_equilibrium_baked(world, eval, polity_id)
}

pub(crate) fn classify_polity_equilibrium_baked(
    world: &WorldV2,
    eval: &GeopoliticalSystemEvaluation,
    polity_id: &str,
) -> GeopoliticalEquilibrium {
    let t_swarm = eval
        .swarm_threat_bp_by_polity
        .get(polity_id)
        .copied()
        .unwrap_or(0);
    let thr = world
        .luts()
        .rule_i64("/tactical_aim_boarding/swarm_unity_front_threshold_bp", 2_200);
    if t_swarm >= thr {
        GeopoliticalEquilibrium::PanGalacticAntiSwarmFront
    } else if eval.hegemon_polity_id.is_some() {
        GeopoliticalEquilibrium::AntiHegemonBalancingCoalition
    } else {
        GeopoliticalEquilibrium::MultipolarPredatoryExpansion
    }
}

/// Classify the active emergent international equilibrium for `polity_id` via Layer-2 Lua.
pub fn classify_polity_equilibrium(
    eval: &GeopoliticalSystemEvaluation,
    polity_id: &str,
) -> GeopoliticalEquilibrium {
    let t_swarm = eval
        .swarm_threat_bp_by_polity
        .get(polity_id)
        .copied()
        .unwrap_or(0);
    let ctx = json!({
        "swarm_threat_bp": t_swarm,
        "has_hegemon": eval.hegemon_polity_id.is_some(),
    });
    if let Ok(val) = eval_data_lua_policy(
        &sc_v2_data::types::CompiledV2Data::official_base(),
        GEO_SCRIPT,
        "classify_polity_equilibrium",
        &ctx,
    ) {
        if let Some(s) = val.get("equilibrium").and_then(Value::as_str) {
            return parse_equilibrium_slug(s);
        }
    }
    GeopoliticalEquilibrium::MultipolarPredatoryExpansion
}

fn build_walt_ctx(
    world: &WorldV2,
    eval: &GeopoliticalSystemEvaluation,
    observer_id: &str,
    target_id: &str,
    min_hops: Option<usize>,
) -> Value {
    let offensive_wars = world
        .ledger
        .wars
        .values()
        .filter(|w| {
            w.initiator == target_id
                && matches!(w.initiator_goal, WarGoal::Annex | WarGoal::Vassalize)
        })
        .count() as i64;
    let occupied_foreign = world
        .galaxy
        .systems
        .values()
        .filter(|s| {
            s.occupied_by.as_deref() == Some(target_id)
                && s.owner_polity.as_deref() != Some(target_id)
        })
        .count() as i64;
    let share = eval
        .power_by_polity
        .get(target_id)
        .map(|p| p.power_share_bp)
        .unwrap_or(0);
    let dip = world
        .polities
        .get(observer_id)
        .and_then(|p| p.diplomacy.get(target_id));
    json!({
        "observer_id": observer_id,
        "target_id": target_id,
        "offensive_wars_initiated": offensive_wars,
        "occupied_foreign_systems": occupied_foreign,
        "target_power_share_bp": share,
        "dip_state": dip_state_slug(dip),
        "min_border_hops": min_hops.map(|h| h as i64).unwrap_or(-1),
    })
}

/// Compute observable offensive aggression posture of `target_id` in basis points via Layer-2 Lua.
pub fn observable_aggression_posture_bp(
    world: &WorldV2,
    eval: &GeopoliticalSystemEvaluation,
    observer_id: &str,
    target_id: &str,
) -> i64 {
    let ctx = build_walt_ctx(world, eval, observer_id, target_id, None);
    eval_world_lua_policy(world, GEO_SCRIPT, "compute_aggression_and_walt_threat", &ctx)
        .ok()
        .and_then(|v| v.get("aggression_posture_bp").and_then(Value::as_i64))
        .unwrap_or(10_000)
}

/// Stephen Walt (1987) Perceived Balance-of-Threat score $T_{i \leftarrow j}$ via Layer-2 Lua.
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
    let hops = min_border_hops(world, routes, observer_id, target_id);
    let ctx = build_walt_ctx(world, eval, observer_id, target_id, hops);
    eval_world_lua_policy(world, GEO_SCRIPT, "compute_aggression_and_walt_threat", &ctx)
        .ok()
        .and_then(|v| v.get("walt_threat_bp").and_then(Value::as_i64))
        .unwrap_or(0)
}

/// Powell War-Bargaining Expected Net Surplus $U_{\text{war}}(i \to j)$ via Layer-2 Lua.
pub fn compute_war_bargaining_surplus_bp(
    world: &WorldV2,
    eval: &GeopoliticalSystemEvaluation,
    routes: &SovereignRouteTable,
    attacker_id: &str,
    target_id: &str,
) -> i64 {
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

    let is_containing_hegemon = eval.hegemon_polity_id.as_deref() == Some(target_id)
        && eval.b2_balancing_coalition.contains(attacker_id)
        && eval.b2_coalition_ready_to_contain;
    let mut coalition_allies_power: i64 = 0;
    if is_containing_hegemon {
        for ally in &eval.b2_balancing_coalition {
            if ally != attacker_id {
                coalition_allies_power = coalition_allies_power.saturating_add(
                    eval.power_by_polity
                        .get(ally)
                        .map(|p| p.total_power)
                        .unwrap_or(0),
                );
            }
        }
    }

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
        .unwrap_or(0) as i64;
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

    let max_fat = policy::max_planet_fatigue_bp(world, attacker_id);
    let treasury = world.ledger.balance(&AccountId::Polity(attacker_id.to_string()));

    let flank_max_hops = world.data().i64_at(
        "/ai/sovereign_geopolitics/powell_war_bargaining/flank_max_hops",
        3,
    ) as usize;
    let mut flank_threats: Vec<i64> = Vec::new();
    for other_id in eval.power_by_polity.keys() {
        if other_id == attacker_id || other_id == target_id {
            continue;
        }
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
        if min_border_hops(world, routes, attacker_id, other_id).is_some_and(|h| h <= flank_max_hops)
        {
            flank_threats.push(compute_walt_threat_bp(world, eval, routes, attacker_id, other_id));
        }
    }

    let heg_id = eval.hegemon_polity_id.clone().unwrap_or_default();
    let heg_share = eval
        .hegemon_polity_id
        .as_ref()
        .and_then(|hid| eval.power_by_polity.get(hid).map(|p| p.power_share_bp))
        .unwrap_or(0);
    let hops = min_border_hops(world, routes, attacker_id, target_id)
        .map(|h| h as i64)
        .unwrap_or(-1);
    let t_swarm = eval
        .swarm_threat_bp_by_polity
        .get(attacker_id)
        .copied()
        .unwrap_or(0);

    let ctx = json!({
        "attacker_id": attacker_id,
        "target_id": target_id,
        "target_is_crisis": is_crisis_polity(world, target_id),
        "own_ship_power": own_ship_pwr,
        "own_comp_power": own_comp_pwr,
        "target_ship_power": raw_target_ship_pwr,
        "target_comp_power": raw_target_comp_pwr,
        "is_containing_hegemon": is_containing_hegemon,
        "coalition_allies_power": coalition_allies_power,
        "target_other_wars": target_other_wars,
        "target_has_revolt": target_has_revolt,
        "border_planets": border_planets,
        "border_chokepoints": border_chokepoints,
        "min_border_hops": hops,
        "has_open_frontier": has_open_frontier,
        "treasury_milli": treasury.raw(),
        "max_fatigue_bp": max_fat,
        "flank_walt_threats": flank_threats,
        "hegemon_polity_id": heg_id,
        "hegemon_power_share_bp": heg_share,
        "swarm_threat_bp": t_swarm,
    });

    eval_world_lua_policy(world, GEO_SCRIPT, "compute_war_bargaining_surplus", &ctx)
        .ok()
        .and_then(|v| v.get("u_war_bp").and_then(Value::as_i64))
        .unwrap_or(-50_000)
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
        world.data().ai_weights.gov_vs_fief_bias_bp,
    )
}

pub fn choose_optimal_frontier_settlement_with_bias(
    world: &WorldV2,
    polity: &PolityState,
    routes: &SovereignRouteTable,
    spendable: Milli,
    gov_vs_fief_bias_bp: i64,
) -> Option<FrontierSettlementChoice> {
    let data = world.data();
    let regime = polity_regime(world, &polity.id);
    let domain_stats = compute_polity_domain_stats(world, &polity.id);
    let owned_houses_count = world
        .governance
        .houses
        .values()
        .filter(|h| h.polity_id == polity.id)
        .count();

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
    if target_planets.is_empty() {
        return None;
    }
    target_planets.sort();

    let min_direct_gross = Milli(data.i64_at(
        "/ai/sovereign_geopolitics/frontier_settlement_npv/existing_direct_min_gross_milli",
        80_000,
    ));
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
        .fold(Milli::ZERO, |acc, (_, r)| acc + r.last_tax_gross.max(min_direct_gross));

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
    let best_cand_json = best_gov_cand.first().map(|c| {
        json!({
            "id": c.id,
            "ability_bp": c.ability_bp,
            "expected_salary_milli": c.expected_salary.raw(),
        })
    });

    let claim_cost_cfg = Milli(data.i64_at(
        "/ai/sovereign_geopolitics/frontier_settlement_npv/claim_cost_milli",
        150_000,
    ));
    let due_bp: u16 = data.u16_at(
        "/ai/sovereign_geopolitics/frontier_settlement_npv/fief_default_due_bp",
        3_000,
    );
    let max_fief_houses = data.i64_at(
        "/ai/sovereign_geopolitics/frontier_settlement_npv/fief_max_houses",
        6,
    ) as usize;

    let mut targets_json: Vec<Value> = Vec::with_capacity(target_planets.len());
    for (_prio, hops, pid, sys_id, is_owned) in target_planets {
        let claim_cost = if is_owned { Milli::ZERO } else { claim_cost_cfg };
        let reclamation_cost = Milli::from_int(PLANET_RECLAMATION_COST_TRADE);
        let freight_cost = crate::v2::planetary::initial_colony_freight_cost_with_data(&world.data_arc(), hops);
        let crown_outlay = claim_cost + reclamation_cost + freight_cost;
        let charter_fee = compute_feudal_charter_fee_with_bundle(&world.data_arc(), claim_cost, due_bp);
        let required_startup = charter_fee + reclamation_cost + freight_cost;

        let funded_legacy_family: String = if regime == RegimeKind::FeudalEmpire
            && owned_houses_count < max_fief_houses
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
                    (bal >= required_startup).then_some((bal, fid.clone()))
                })
                .max_by(|a, b| a.0.cmp(&b.0).then_with(|| b.1.cmp(&a.1)))
                .map(|(_, fid)| fid)
                .unwrap_or_default()
        } else {
            String::new()
        };

        targets_json.push(json!({
            "planet_id": pid,
            "system_id": sys_id,
            "hops": hops,
            "crown_outlay_milli": crown_outlay.raw(),
            "feudal_charter_fee_milli": charter_fee.raw(),
            "feudal_required_startup_milli": required_startup.raw(),
            "funded_legacy_family_id": funded_legacy_family,
            "due_bp": due_bp,
        }));
    }

    let hh_cash = world.ledger.balance(&AccountId::Households(polity.id.clone()));
    let ctx = json!({
        "spendable_milli": spendable.raw(),
        "gov_vs_fief_bias_bp": gov_vs_fief_bias_bp,
        "direct_used": domain_stats.direct_used,
        "direct_limit": domain_stats.direct_limit,
        "over_domain_tax_pen_bp": world.rules_cfg.over_domain_tax_pen_bp,
        "existing_direct_gross_milli": existing_direct_gross.raw(),
        "owned_houses_count": owned_houses_count,
        "is_feudal": regime == RegimeKind::FeudalEmpire,
        "month": world.clock.month_index(),
        "is_player_polity": polity.id == world.player_polity_id,
        "has_exchange_families": !world.ledger.exchange.families.is_empty(),
        "households_cash_milli": hh_cash.raw(),
        "best_gov_candidate": best_cand_json,
        "target_planets": targets_json,
    });

    let val = eval_world_lua_policy(world, GEO_SCRIPT, "choose_optimal_frontier_settlement", &ctx).ok()?;
    if !val.get("found").and_then(Value::as_bool).unwrap_or(false) {
        return None;
    }
    let mode = val.get("mode")?.as_str()?.to_string();
    let cand_str = val.get("candidate_id").and_then(Value::as_str).unwrap_or("");
    let ret_bp = val.get("local_retention_bp").and_then(Value::as_i64).unwrap_or(0);
    let house_str = val.get("house_id").and_then(Value::as_str).unwrap_or("");
    let out_due = val.get("due_bp").and_then(Value::as_i64).unwrap_or(0);

    Some(FrontierSettlementChoice {
        system_id: val.get("system_id")?.as_str()?.to_string(),
        planet_id: val.get("planet_id")?.as_str()?.to_string(),
        mode: mode.clone(),
        expected_net_sovereign_36m: Milli(val.get("expected_net_sovereign_milli")?.as_i64()?),
        candidate_id: (mode == "appointed_gov" && !cand_str.is_empty()).then(|| cand_str.to_string()),
        local_retention_bp: (mode == "appointed_gov" && ret_bp > 0).then_some(ret_bp as u16),
        house_id: (mode == "feudal_fief" && !house_str.is_empty()).then(|| house_str.to_string()),
        due_bp: (mode == "feudal_fief" && out_due > 0).then_some(out_due as u16),
    })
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

/// Emit `SetDiplomacy`, `SetWarGoal`, `ProposeCharter`, `RespondCharterProposal`, and `ProposeParliamentBill`
/// via `ai/geopolitical_game_ai.lua::plan_geopolitical_diplomacy_and_charter`.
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
    let eq = classify_polity_equilibrium_with_world(world, eval, &polity.id);
    let now_month = world.clock.month_index();
    let own_power = observable_polity_warship_power(world, &polity.id);
    let war_support_bp = policy::support_bp(world, &polity.id);
    let homeland_threatened = policy::homeland_threatened(world, &polity.id);
    let max_fatigue = policy::max_planet_fatigue_bp(world, &polity.id);

    let pending_corp_charter = if polity.id == world.player_polity_id {
        world.charter.pending_proposal.as_ref().and_then(|prop| {
            matches!(prop.proposer, Seat::Corp { .. }).then(|| {
                json!({
                    "arms_export": prop.arms_export,
                    "corp_tax_bp": prop.corp_tax_bp,
                    "profit_share_bp": prop.profit_share_bp,
                    "reserved_labor_bp": prop.reserved_labor_bp,
                })
            })
        })
    } else {
        None
    };

    let mut crisis_polities: Vec<Value> = Vec::new();
    for (cid, cpol) in &world.polities {
        if !cpol.defeated && is_crisis_polity(world, cid) {
            let dip = polity.diplomacy.get(cid).copied().unwrap_or(DiplomaticState::Peace);
            crisis_polities.push(json!({
                "id": cid,
                "at_war": matches!(dip, DiplomaticState::War { .. }),
                "in_truce": in_unexpired_truce(world, &polity.id, cid),
                "has_war_mandate": has_unconsumed_parliament_mandate(world, &polity.id, "declare_war", Some(cid), None),
                "has_open_war_bill": has_open_parliament_bill(world, &polity.id, "declare_war", Some(cid)),
            }));
        }
    }

    let at_war_human = polity.diplomacy.iter().any(|(oid, d)| {
        matches!(d, DiplomaticState::War { .. })
            && !is_crisis_polity(world, oid)
            && !crate::v2::wild_factions::is_wild_faction_polity(oid)
    });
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

    let max_war_hops = world.data().i64_at(
        "/ai/sovereign_geopolitics/diplomacy_and_war_goals/max_war_hops",
        6,
    ) as usize;
    let peacetime_grace = world.data().u32_at(
        "/ai/sovereign_geopolitics/diplomacy_and_war_goals/peacetime_grace_months",
        12,
    );
    let max_init_fat = world.data().i64_at(
        "/ai/sovereign_geopolitics/diplomacy_and_war_goals/max_war_init_fatigue_bp",
        4_600,
    );
    let need_powell = eq != GeopoliticalEquilibrium::PanGalacticAntiSwarmFront
        && !(eq == GeopoliticalEquilibrium::AntiHegemonBalancingCoalition
            && eval.hegemon_polity_id.as_deref().is_some_and(|h| h != polity.id))
        && !at_war_human
        && now_month >= peacetime_grace
        && max_fatigue < max_init_fat;

    let mut other_human: Vec<Value> = Vec::new();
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
        let hops_opt = min_border_hops(world, routes, &polity.id, other_id);
        let war_info = if let DiplomaticState::War { war_score_bp } = dip {
            let war_key = canonical_war_key(&polity.id, other_id);
            let mut can_switch = false;
            let mut occ_total = 0usize;
            let mut occ_non_cap = 0usize;
            if let Some(war) = world.ledger.wars.get(&war_key) {
                if war.defender == polity.id
                    && !war.defender_goal_switched
                    && war.defender_goal == WarGoal::DefeatInvader
                    && policy::is_defender_homeland_safe(world, war)
                    && (war.defender_counter_offensive || policy::defender_in_enemy_territory(world, war))
                {
                    can_switch = true;
                    for sys in world.galaxy.systems.values() {
                        if sys.owner_polity.as_deref() == Some(other_id.as_str())
                            && sys.occupied_by.as_deref() == Some(polity.id.as_str())
                        {
                            occ_total += 1;
                            if sys.id != other_pol.capital_system_id {
                                occ_non_cap += 1;
                            }
                        }
                    }
                }
            }
            let enemy_occupies_own = world.galaxy.systems.values().any(|s| {
                s.owner_polity.as_deref() == Some(polity.id.as_str())
                    && s.occupied_by.as_deref() == Some(other_id.as_str())
            });
            let has_lock = crate::v2::ground_warfare::polity_has_active_invasion_lock(
                world, &polity.id, other_id,
            );
            Some(json!({
                "other_id": other_id,
                "war_score_bp": war_score_bp,
                "can_switch_defender_goal": can_switch,
                "occupied_enemy_total": occ_total,
                "occupied_enemy_non_cap": occ_non_cap,
                "enemy_power": observable_polity_warship_power(world, other_id),
                "enemy_occupies_own": enemy_occupies_own,
                "has_active_invasion_lock": has_lock,
            }))
        } else {
            None
        };

        let u_war_bp = if need_powell
            && !matches!(dip, DiplomaticState::War { .. })
            && !in_unexpired_truce(world, &polity.id, other_id)
            && hops_opt.is_some_and(|h| h <= max_war_hops)
        {
            compute_war_bargaining_surplus_bp(world, eval, routes, &polity.id, other_id)
        } else {
            world.data().i64_at("/ai/sovereign_geopolitics/powell_war_bargaining/self_target_surplus_bp", i64::MIN)
        };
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

        other_human.push(json!({
            "id": other_id,
            "dip_state": dip_state_slug(Some(&dip)),
            "is_civil_war_pair": is_internal_civil_war_pair(world, &polity.id, other_id),
            "has_contact": polity_has_diplomatic_contact(world, &polity.id, other_id),
            "in_truce": in_unexpired_truce(world, &polity.id, other_id),
            "hops": hops_opt.map(|h| h as i64).unwrap_or(-1),
            "u_war_bp": u_war_bp,
            "target_warship_power": observable_polity_warship_power(world, other_id),
            "target_has_revolt": target_has_revolt,
            "target_distracted": target_distracted,
            "has_war_mandate": has_unconsumed_parliament_mandate(world, &polity.id, "declare_war", Some(other_id), None),
            "has_open_war_bill": has_open_parliament_bill(world, &polity.id, "declare_war", Some(other_id)),
            "war_info": war_info,
        }));
    }

    let ctx = json!({
        "polity_id": polity.id,
        "equilibrium": equilibrium_to_slug(eq),
        "is_republic": regime == RegimeKind::ParliamentaryRepublic,
        "war_requires_assembly": crate::v2::rebellion_regime::polity_war_requires_assembly(world, &polity.id),
        "now_month": now_month,
        "own_power": own_power,
        "war_support_bp": war_support_bp,
        "homeland_threatened": homeland_threatened,
        "max_fatigue_bp": max_fatigue,
        "pending_corp_charter": pending_corp_charter,
        "crisis_polities": crisis_polities,
        "other_human_polities": other_human,
        "charter_arms_export": world.charter.arms_export,
        "has_pending_charter": world.charter.pending_proposal.is_some(),
        "cur_corp_tax_bp": world.charter.corp_tax_bp,
        "cur_profit_share_bp": world.charter.profit_share_bp,
        "cur_audit_right": world.charter.audit_right,
        "cur_reserved_labor_bp": world.charter.reserved_labor_bp,
        "hegemon_polity_id": eval.hegemon_polity_id.clone().unwrap_or_default(),
        "b2_ready": eval.b2_coalition_ready_to_contain,
        "in_b2_coalition": eval.b2_balancing_coalition.contains(&polity.id),
        "at_war_human": at_war_human,
        "has_open_frontier": has_open_frontier,
        "aggr_bp": aggr_bp,
        "war_strength_ratio_bp": war_strength_ratio_bp,
    });

    if let Ok(val) = eval_world_lua_policy(
        world,
        GEO_SCRIPT,
        "plan_geopolitical_diplomacy_and_charter",
        &ctx,
    ) {
        if let Some(arr) = val.get("actions").and_then(Value::as_array) {
            for act in arr {
                let kind = act.get("kind").and_then(Value::as_str).unwrap_or("");
                match kind {
                    "respond_charter" => {
                        let accept = act.get("accept").and_then(Value::as_bool).unwrap_or(false);
                        cmds.push((seat.clone(), SeatCommand::RespondCharterProposal { accept }));
                    }
                    "propose_charter" => {
                        cmds.push((
                            seat.clone(),
                            SeatCommand::ProposeCharter {
                                corp_tax_bp: act.get("corp_tax_bp").and_then(Value::as_i64).unwrap_or(1_500) as u16,
                                profit_share_bp: act.get("profit_share_bp").and_then(Value::as_i64).unwrap_or(1_200) as u16,
                                audit_right: act.get("audit_right").and_then(Value::as_bool).unwrap_or(false),
                                reserved_labor_bp: act.get("reserved_labor_bp").and_then(Value::as_i64).unwrap_or(2_000) as u16,
                                arms_export: act.get("arms_export").and_then(Value::as_bool).unwrap_or(true),
                            },
                        ));
                    }
                    "set_diplomacy" => {
                        if let (Some(tp), Some(a)) = (
                            act.get("target_polity").and_then(Value::as_str),
                            act.get("action").and_then(Value::as_str),
                        ) {
                            cmds.push((
                                seat.clone(),
                                SeatCommand::SetDiplomacy {
                                    target_polity: tp.to_string(),
                                    action: a.to_string(),
                                },
                            ));
                        }
                    }
                    "set_war_goal" => {
                        if let (Some(tp), Some(g)) = (
                            act.get("target_polity").and_then(Value::as_str),
                            act.get("goal").and_then(Value::as_str),
                        ) {
                            let goal = if g == "annex" {
                                WarGoal::Annex
                            } else {
                                WarGoal::Vassalize
                            };
                            cmds.push((
                                seat.clone(),
                                SeatCommand::SetWarGoal {
                                    target_polity: tp.to_string(),
                                    goal,
                                },
                            ));
                        }
                    }
                    "propose_bill" => {
                        if let Some(bk) = act.get("bill_kind").and_then(Value::as_str) {
                            let tid = act
                                .get("target_id")
                                .and_then(Value::as_str)
                                .filter(|s| !s.is_empty())
                                .map(ToString::to_string);
                            let pbp = act
                                .get("param_bp")
                                .and_then(Value::as_i64)
                                .filter(|&v| v > 0)
                                .map(|v| v as u16);
                            cmds.push((
                                seat.clone(),
                                SeatCommand::ProposeParliamentBill {
                                    bill_kind: bk.to_string(),
                                    target_id: tid,
                                    param_bp: pbp,
                                },
                            ));
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    cmds
}

#[inline]
fn compute_observable_fleet_warship_power_baked_with_factors(
    world: &WorldV2,
    fleet: &FleetV2,
    non_civ: bool,
    factors: WarshipPowerFactors,
) -> i64 {
    let mut power: i64 = 0;
    for sid in &fleet.ship_ids {
        let Some(ship) = world.assets.ships.get(sid) else {
            continue;
        };
        if ship.hp_milli <= 0 || !is_warship(ship.specs.hull_class) {
            continue;
        }
        power = power.saturating_add(factors.ship_contrib(ship, non_civ));
    }
    power
}

fn collect_crisis_warship_power_by_system_with_factors(
    world: &WorldV2,
    factors: WarshipPowerFactors,
) -> BTreeMap<String, i64> {
    let mut by_sys: BTreeMap<String, i64> = BTreeMap::new();
    for (pid, pol) in &world.polities {
        if pol.defeated || !is_crisis_polity(world, pid) {
            continue;
        }
        for flt in pol.fleets.values() {
            if flt.ship_ids.is_empty() {
                continue;
            }
            let pwr = compute_observable_fleet_warship_power_baked_with_factors(
                world, flt, true, factors,
            );
            if pwr > 0 {
                let target_key = flt.route.last().unwrap_or(&flt.system_id).clone();
                let entry = by_sys.entry(flt.system_id.clone()).or_insert(0);
                *entry = entry.saturating_add(pwr);
                if target_key != flt.system_id {
                    by_sys.entry(target_key).or_insert(0);
                }
            }
        }
    }
    by_sys
}

fn plan_crisis_expeditionary_fleet_routing_inner(
    world: &WorldV2,
    polity: &PolityState,
    eval: &GeopoliticalSystemEvaluation,
    routes: &SovereignRouteTable,
    use_lua: bool,
) -> Vec<(Seat, SeatCommand)> {
    let mut cmds = Vec::new();
    if polity.defeated
        || is_crisis_polity(world, &polity.id)
        || crate::v2::wild_factions::is_wild_faction_polity(&polity.id)
    {
        return cmds;
    }
    let eq = if use_lua {
        classify_polity_equilibrium_with_world(world, eval, &polity.id)
    } else {
        classify_polity_equilibrium_baked(world, eval, &polity.id)
    };
    if eq != GeopoliticalEquilibrium::PanGalacticAntiSwarmFront {
        return cmds;
    }

    let wp_factors = WarshipPowerFactors::from_world(world);
    let swarm_power_by_sys =
        collect_crisis_warship_power_by_system_with_factors(world, wp_factors);
    let mut swarm_targets: Vec<(u8, String)> = Vec::new();
    if use_lua {
        let mut sys_facts: Vec<Value> = Vec::new();
        for sid in &eval.swarm_systems {
            let Some(sys) = world.galaxy.systems.get(sid) else {
                continue;
            };
            let is_own = sys.owner_polity.as_deref() == Some(polity.id.as_str());
            let is_allied_human = sys.owner_polity.as_deref().is_some_and(|op| {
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
            let sp = swarm_power_by_sys.get(sid).copied().unwrap_or(0);
            sys_facts.push(json!({
                "system_id": sid,
                "is_own": is_own,
                "is_allied_human": is_allied_human,
                "is_populated_human": is_populated_human,
                "is_active_hive": is_active_hive,
                "is_chokepoint": sys.is_chokepoint,
                "swarm_power": sp,
            }));
        }
        let ctx = json!({ "swarm_systems": sys_facts });
        if let Ok(val) = eval_world_lua_policy(
            world,
            GEO_SCRIPT,
            "score_crisis_expeditionary_targets",
            &ctx,
        ) {
            if let Some(arr) = val.get("targets").and_then(Value::as_array) {
                for t in arr {
                    if let (Some(sid), Some(tier)) = (
                        t.get("system_id").and_then(Value::as_str),
                        t.get("tier").and_then(Value::as_i64),
                    ) {
                        swarm_targets.push((tier.clamp(0, 255) as u8, sid.to_string()));
                    }
                }
            }
        }
    } else {
        // Zero-Lua daily mirror of `geopolitical_game_ai.lua::score_crisis_expeditionary_targets`
        let mut primary_focus_id: Option<&str> = None;
        let mut best_focus_pwr: i64 = 0;
        let mut best_focus_human = false;
        let mut metas: Vec<(&str, bool, bool, i64)> = Vec::with_capacity(eval.swarm_systems.len());
        for sid in &eval.swarm_systems {
            let Some(sys) = world.galaxy.systems.get(sid) else {
                continue;
            };
            let is_own = sys.owner_polity.as_deref() == Some(polity.id.as_str());
            let is_allied_human = sys.owner_polity.as_deref().is_some_and(|op| {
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
            let sp = swarm_power_by_sys.get(sid).copied().unwrap_or(0);
            let hum = is_own || is_populated_human;
            if sp > 0 {
                let better = match primary_focus_id {
                    None => true,
                    Some(prev_id) => {
                        if sp != best_focus_pwr {
                            sp < best_focus_pwr
                        } else if hum != best_focus_human {
                            hum && !best_focus_human
                        } else {
                            sid.as_str() < prev_id
                        }
                    }
                };
                if better {
                    primary_focus_id = Some(sid.as_str());
                    best_focus_pwr = sp;
                    best_focus_human = hum;
                }
            }
            metas.push((sid.as_str(), is_own, is_populated_human, sp));
        }
        for (sid, is_own, is_populated_human, sp) in metas {
            let tier = if sp <= 0 {
                if is_own || is_populated_human {
                    0
                } else {
                    1
                }
            } else if primary_focus_id == Some(sid) {
                2
            } else if is_own || is_populated_human {
                3
            } else {
                4
            };
            swarm_targets.push((tier, sid.to_string()));
        }
    }

    swarm_targets.sort();
    swarm_targets.dedup_by(|a, b| a.1 == b.1);
    if swarm_targets.is_empty() {
        return cmds;
    }

    let tf_cfg = world.luts().rule_at("/tactical_fleet");
    let cap_guard_hops = baked_cfg_i64(tf_cfg, "expedition_swarm_cap_guard_hops", 2).max(0) as usize;
    let min_hp_pct = baked_cfg_i64(tf_cfg, "expedition_min_hp_pct", 45);
    let min_fuel_gate = baked_cfg_i64(tf_cfg, "expedition_min_fuel_bp", 4_500) as u32;
    let full_port_fuel = baked_cfg_i64(tf_cfg, "expedition_port_full_fuel_bp", 9_000) as u32;
    let empty_hive_local_max_hops =
        baked_cfg_i64(tf_cfg, "expedition_empty_hive_local_max_hops", 3).max(1) as usize;
    let focus_engage_ratio_bp = baked_cfg_i64(tf_cfg, "expedition_focus_engage_ratio_bp", 7_500)
        .clamp(1_000, 30_000) as i128;
    let galaxy_muster_share_bp = baked_cfg_i64(tf_cfg, "expedition_galaxy_muster_share_bp", 6_000)
        .clamp(1_000, 10_000) as i128;
    let desperate_min_ratio_bp = baked_cfg_i64(tf_cfg, "expedition_desperate_min_ratio_bp", 3_000)
        .clamp(500, 10_000) as i128;
    let rally_max_hops = baked_cfg_i64(tf_cfg, "expedition_rally_max_hops", 2).max(1) as usize;

    // Observable coalition fleet readiness map across surviving civilized polities (anti-piecemeal rally!)
    let mut ready_civ_power_by_sys: BTreeMap<&str, i64> = BTreeMap::new();
    let mut enroute_civ_power_by_dest: BTreeMap<&str, i64> = BTreeMap::new();
    let mut total_ready_civ_power: i64 = 0;
    for (cpid, cpol) in &world.polities {
        if cpol.defeated
            || is_crisis_polity(world, cpid)
            || crate::v2::wild_factions::is_wild_faction_polity(cpid)
        {
            continue;
        }
        for cflt in cpol.fleets.values() {
            if cflt.ship_ids.is_empty() {
                continue;
            }
            let fpwr = compute_observable_fleet_warship_power_baked_with_factors(
                world, cflt, false, wp_factors,
            );
            if fpwr <= 0 {
                continue;
            }
            total_ready_civ_power = total_ready_civ_power.saturating_add(fpwr);
            if let Some(dest) = cflt.route.last() {
                let e = enroute_civ_power_by_dest.entry(dest.as_str()).or_insert(0);
                *e = e.saturating_add(fpwr);
            } else {
                let e = ready_civ_power_by_sys
                    .entry(cflt.system_id.as_str())
                    .or_insert(0);
                *e = e.saturating_add(fpwr);
            }
        }
    }

    let seat = Seat::Lord {
        polity_id: polity.id.clone(),
    };
    let in_battle_sys: BTreeSet<&str> = world
        .battles
        .iter()
        .map(|b| b.system_id.as_str())
        .collect();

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
        .any(|ss| routes.hops(&polity.capital_system_id, ss).is_some_and(|h| h <= cap_guard_hops));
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
            if ship.hp_milli * 100 < ship.specs.max_hp_milli.max(1) * min_hp_pct {
                low_hp = true;
            }
        }
        if ready_ship_count == 0 || low_hp || min_fuel_bp < min_fuel_gate || min_rem_dv == i64::MAX {
            continue;
        }
        let own_flt_power = compute_observable_fleet_warship_power_baked_with_factors(
            world, fleet, false, wp_factors,
        );

        // Pick best target system (and whether we can reach it directly vs via intermediate fuel hop)
        let mut best_choice: Option<((u8, usize, String), String, bool)> = None;
        for (tier, target_sys) in &swarm_targets {
            if target_sys == &fleet.system_id {
                continue;
            }
            let Some(path) = routes.path(&fleet.system_id, target_sys) else {
                continue;
            };
            let hops = path.len().saturating_sub(1);
            let target_sp = swarm_power_by_sys.get(target_sys).copied().unwrap_or(0);
            let is_own_sys = world
                .galaxy
                .systems
                .get(target_sys)
                .and_then(|s| s.owner_polity.as_deref())
                == Some(polity.id.as_str());
            // Distant empires (>3 hops) defer undefended empty hives to nearby liberators while
            // marching on the coalition's primary focus-fire Swarm fleet first!
            let eff_tier = if target_sp <= 0 && !is_own_sys && hops > empty_hive_local_max_hops {
                tier.saturating_add(2)
            } else {
                *tier
            };

            let needed_dv = ((hops as i64) + 1) * hop_dv;
            let one_way_dv = (hops as i64) * hop_dv;
            let can_reach_target = min_rem_dv >= needed_dv
                || (is_friendly_or_allied_port(&fleet.system_id)
                    && min_fuel_bp >= full_port_fuel
                    && min_rem_dv >= one_way_dv);

            if can_reach_target {
                let key = (eff_tier, hops, target_sys.clone());
                if best_choice.as_ref().is_none_or(|b| key < b.0) {
                    best_choice = Some((key, target_sys.clone(), true));
                }
            } else if let Some(fi) = (1..path.len()).rev().find(|&i| {
                is_friendly_or_allied_port(path[i]) && ((i as i64) * hop_dv) <= min_rem_dv
            }) {
                let key = (eff_tier.saturating_add(1), hops, path[fi].to_string());
                if best_choice.as_ref().is_none_or(|b| key < b.0) {
                    best_choice = Some((key, path[fi].to_string(), false));
                }
            }
        }

        if let Some(((_, _, chosen_target_or_hop), mut dest, direct_to_swarm)) = best_choice {
            if direct_to_swarm {
                let target_sys = &chosen_target_or_hop;
                let target_sp = swarm_power_by_sys.get(target_sys).copied().unwrap_or(0);
                if target_sp > 0 && target_sys != &polity.capital_system_id {
                    // Sum coalition power already en route to `target_sys` or ready within `<= rally_max_hops`
                    let mut committed_pwr: i128 = enroute_civ_power_by_dest
                        .get(target_sys.as_str())
                        .copied()
                        .unwrap_or(0) as i128;
                    for (&rsys, &rpwr) in &ready_civ_power_by_sys {
                        if routes
                            .hops(rsys, target_sys)
                            .is_some_and(|h| h <= rally_max_hops)
                        {
                            committed_pwr += rpwr as i128;
                        }
                    }
                    let solo_ok =
                        (own_flt_power as i128) * 10_000 >= (target_sp as i128) * focus_engage_ratio_bp;
                    let coalition_ok =
                        committed_pwr * 10_000 >= (target_sp as i128) * focus_engage_ratio_bp;
                    let full_muster_ok = total_ready_civ_power > 0
                        && committed_pwr * 10_000
                            >= (total_ready_civ_power as i128) * galaxy_muster_share_bp
                        && committed_pwr * 10_000
                            >= (target_sp as i128) * desperate_min_ratio_bp;

                    if !(solo_ok || coalition_ok || full_muster_ok) {
                        // Rally inside the front-line staging ring (`1..=rally_max_hops` outside `target_sys`)
                        // instead of suicide-trickling 1 fleet at a time; distant fleets march forward to the ring!
                        if let Some(path) = routes.path(&fleet.system_id, target_sys) {
                            let total_hops = path.len().saturating_sub(1);
                            let ring_port = (0..total_hops).rev().find(|&i| {
                                (total_hops - i) <= rally_max_hops
                                    && !eval.swarm_systems.contains(path[i])
                                    && is_friendly_or_allied_port(path[i])
                                    && (i == 0 || ((i as i64) * hop_dv) <= min_rem_dv)
                            });
                            if let Some(si) = ring_port {
                                dest = path[si].to_string();
                            } else if let Some(fwd_port) = (1..total_hops).rev().find(|&i| {
                                !eval.swarm_systems.contains(path[i])
                                    && is_friendly_or_allied_port(path[i])
                                    && ((i as i64) * hop_dv) <= min_rem_dv
                            }) {
                                dest = path[fwd_port].to_string();
                            } else if let Some(fwd_step) = (1..total_hops).rev().find(|&i| {
                                !eval.swarm_systems.contains(path[i])
                                    && ((i as i64) * hop_dv) <= min_rem_dv
                            }) {
                                dest = path[fwd_step].to_string();
                            } else {
                                dest = fleet.system_id.clone();
                            }
                        }
                    }
                }
            }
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

pub(crate) fn plan_crisis_expeditionary_fleet_routing_daily(
    world: &WorldV2,
    polity: &PolityState,
    eval: &GeopoliticalSystemEvaluation,
    routes: &SovereignRouteTable,
) -> Vec<(Seat, SeatCommand)> {
    plan_crisis_expeditionary_fleet_routing_inner(world, polity, eval, routes, false)
}

pub fn plan_crisis_expeditionary_fleet_routing(
    world: &WorldV2,
    polity: &PolityState,
    eval: &GeopoliticalSystemEvaluation,
    routes: &SovereignRouteTable,
) -> Vec<(Seat, SeatCommand)> {
    plan_crisis_expeditionary_fleet_routing_inner(world, polity, eval, routes, true)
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

fn extract_bottleneck_candidates_ctx(world: &WorldV2, polity: &PolityState) -> Option<Value> {
    let data = world.data();
    let risk_griev_thr = data.u16_at(
        "/ai/sovereign_geopolitics/divide_and_rule_and_court/risk_grievance_bp",
        4_200,
    );
    let risk_loy_thr = data.i64_at(
        "/ai/sovereign_geopolitics/divide_and_rule_and_court/risk_loyalty_bp",
        5_000,
    ) as i32;
    let risk_fat_thr = data.i64_at(
        "/ai/sovereign_geopolitics/divide_and_rule_and_court/risk_fatigue_bp",
        5_500,
    );

    let pol_state = policy::state_ref(world, &polity.id);
    let mut risk_planets: BTreeSet<String> = BTreeSet::new();
    let mut risk_houses: BTreeSet<String> = BTreeSet::new();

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
        let fat = pol_state
            .and_then(|s| s.planets.get(pl_id))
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
                if g >= risk_griev_thr || loy < risk_loy_thr || fat >= risk_fat_thr {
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
                if g >= risk_griev_thr || loy < risk_loy_thr || fat >= risk_fat_thr {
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
    let mut cands_json: Vec<Value> = Vec::new();

    for pl_id in &risk_planets {
        let (Some(rec), Some(pl)) = (
            world.governance.planets.get(pl_id),
            world.galaxy.planets.get(pl_id),
        ) else {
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
        let has_regional_yard = world
            .contracts
            .regional_shipyards
            .yard_by_planet
            .contains_key(pl_id);

        match &rec.governance {
            PlanetGovernance::AppointedGov {
                local_retention_bp, ..
            } => {
                cands_json.push(json!({
                    "planet_id": pl_id,
                    "gov_kind": "appointed_gov",
                    "pillars_broken": pillars_broken,
                    "breaks_complete_loop": breaks_complete_loop,
                    "breaks_rare_pillar": breaks_rare_pillar,
                    "has_regional_yard": has_regional_yard,
                    "foundry_cnt": foundry_cnt,
                    "hitech_cnt": hitech_cnt,
                    "hub_lvl": hub_lvl,
                    "local_retention_bp": local_retention_bp,
                    "last_tax_gross_milli": rec.last_tax_gross.raw(),
                }));
            }
            PlanetGovernance::FeudalFief { house_id, .. } => {
                let Some(house) = world.governance.houses.get(house_id) else {
                    continue;
                };
                let g = world
                    .governance
                    .regime_book
                    .house_grievance_bp
                    .get(house_id)
                    .copied()
                    .unwrap_or(0);
                cands_json.push(json!({
                    "planet_id": pl_id,
                    "gov_kind": "feudal_fief",
                    "pillars_broken": pillars_broken,
                    "breaks_complete_loop": breaks_complete_loop,
                    "breaks_rare_pillar": breaks_rare_pillar,
                    "has_regional_yard": has_regional_yard,
                    "foundry_cnt": foundry_cnt,
                    "hitech_cnt": hitech_cnt,
                    "hub_lvl": hub_lvl,
                    "house_id": house_id,
                    "house_revolting": house.stance == HouseStance::Revolting,
                    "house_appease_count": house.appease_count,
                    "house_grievance_bp": g,
                }));
            }
            _ => {}
        }
    }

    Some(json!({
        "full_completed_pillars": full_status.completed_count(),
        "risk_planet_count": risk_planets.len(),
        "candidates": cands_json,
    }))
}

/// Compute the minimum-cost bottleneck Divide-and-Rule pacification action via Layer-2 Lua (`§2.2.1`).
pub fn compute_bottleneck_divide_and_rule(
    world: &WorldV2,
    polity: &PolityState,
    spendable: Milli,
) -> Option<BottleneckPacificationPlan> {
    let mut ctx = extract_bottleneck_candidates_ctx(world, polity)?;
    if let Some(obj) = ctx.as_object_mut() {
        obj.insert("spendable_milli".into(), json!(spendable.raw()));
        obj.insert(
            "pact_join_grievance_bp".into(),
            json!(world.rules_cfg.pact_join_grievance_bp),
        );
    }
    let val = eval_world_lua_policy(
        world,
        GEO_SCRIPT,
        "compute_bottleneck_divide_and_rule",
        &ctx,
    )
    .ok()?;
    if !val.get("found").and_then(Value::as_bool).unwrap_or(false) {
        return None;
    }

    let planet_id = val.get("planet_id")?.as_str()?.to_string();
    let act_kind = val.get("action_kind")?.as_str()?;
    let command = match act_kind {
        "set_governor_retention" => SeatCommand::SetGovernorRetention {
            planet_id: planet_id.clone(),
            local_retention_bp: val.get("local_retention_bp")?.as_i64()? as u16,
        },
        "appease_house" => SeatCommand::AppeaseHouse {
            house_id: val.get("house_id")?.as_str()?.to_string(),
            gift: Milli(val.get("gift_milli")?.as_i64()?),
        },
        _ => return None,
    };

    Some(BottleneckPacificationPlan {
        planet_id,
        pillars_broken: val.get("pillars_broken").and_then(Value::as_i64).unwrap_or(0) as u8,
        breaks_complete_loop: val
            .get("breaks_complete_loop")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        industrial_weight: val
            .get("industrial_weight")
            .and_then(Value::as_i64)
            .unwrap_or(0) as u32,
        estimated_fiscal_cost: Milli(
            val.get("estimated_fiscal_cost_milli")
                .and_then(Value::as_i64)
                .unwrap_or(0),
        ),
        command,
    })
}

/// Evaluate Stackelberg internal court commands via `ai/geopolitical_game_ai.lua`.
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
    let eq = classify_polity_equilibrium_with_world(world, eval, &polity.id);
    let t_swarm = eval
        .swarm_threat_bp_by_polity
        .get(&polity.id)
        .copied()
        .unwrap_or(0);
    let support_bp = policy::support_bp(world, &polity.id);
    let homeland_threatened = policy::homeland_threatened(world, &polity.id);
    let at_war = polity
        .diplomacy
        .values()
        .any(|d| matches!(d, DiplomaticState::War { .. }));
    let treasury = world.ledger.balance(&AccountId::Polity(polity.id.clone()));
    let now_month = world.clock.month_index();

    let mut peace_petitions: Vec<Value> = Vec::new();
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
        peace_petitions.push(json!({
            "petition_id": pet.petition_id,
            "war_target_polity": pet.war_target_polity,
            "war_score_bp": war_score_bp,
            "completed_pillars": post_reject_loop.completed_count(),
            "crown_power": crown_pwr,
            "sig_power": sig_pwr,
        }));
    }

    let data = world.data();
    let wart_tr = Milli(data.i64_at(
        "/ai/sovereign_geopolitics/divide_and_rule_and_court/voyage_wartime_treasury_milli",
        1_800_000,
    ));
    let wart_due = data.u16_at(
        "/ai/sovereign_geopolitics/divide_and_rule_and_court/voyage_wartime_due_bp",
        2_000,
    );
    let def_due = data.u16_at(
        "/ai/sovereign_geopolitics/divide_and_rule_and_court/voyage_default_due_bp",
        2_800,
    );
    let max_peace_due = data.u16_at(
        "/ai/sovereign_geopolitics/divide_and_rule_and_court/voyage_peacetime_max_due_bp",
        3_500,
    );
    let min_v_due = data.u16_at(
        "/ai/sovereign_geopolitics/divide_and_rule_and_court/voyage_min_due_bp",
        1_500,
    );
    let max_v_due = data.u16_at(
        "/ai/sovereign_geopolitics/divide_and_rule_and_court/voyage_max_due_bp",
        4_500,
    );

    let mut voyage_petitions: Vec<Value> = Vec::new();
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
        let desired_due = if at_war || treasury < wart_tr {
            wart_due
        } else {
            proposed_due_bp.clamp(def_due, max_peace_due)
        }
        .clamp(min_v_due, max_v_due);
        let house_cash = world.ledger.balance(&AccountId::NobleHouse(rec.house_id.clone()));
        let fee = compute_voyage_charter_fee_with_data(&world.data_arc(), desired_due);
        let voyager_res_cr = world
            .data()
            .world_systems
            .voyagers
            .voyager_seed_and_6m_reserve_cr;
        let can_afford = house_cash >= fee + Milli::from_int(voyager_res_cr / 2);
        voyage_petitions.push(json!({
            "house_id": rec.house_id,
            "proposed_due_bp": proposed_due_bp,
            "can_afford_desired_fee": can_afford,
        }));
    }

    let mut governors_json: Vec<Value> = Vec::new();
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
        governors_json.push(json!({
            "planet_id": g.planet_id,
            "proven_illicit_milli": g.proven_illicit.raw(),
            "audit_revealed": audit_revealed,
            "revealed_estate_milli": revealed_estate.raw(),
        }));
    }

    let audit_cooldown = data.u32_at(
        "/ai/sovereign_geopolitics/divide_and_rule_and_court/audit_cooldown_months",
        6,
    );
    let mut audit_provinces: Vec<Value> = Vec::new();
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
        let fh = count_building(&pl.dev, PlanetBuildingKind::AlloyFoundry)
            + count_building(&pl.dev, PlanetBuildingKind::HiTechFab);
        let hy = u32::from(
            world
                .contracts
                .regional_shipyards
                .yard_by_planet
                .contains_key(pl_id),
        );
        match &rec.governance {
            PlanetGovernance::AppointedGov { gov_id, .. } => {
                let Some(g) = world.governance.governors.get(gov_id) else {
                    continue;
                };
                let recently = g
                    .audited_reveal_month
                    .is_some_and(|rm| now_month <= rm.saturating_add(audit_cooldown));
                let griev = world
                    .governance
                    .regime_book
                    .planet_grievance_bp
                    .get(pl_id)
                    .copied()
                    .unwrap_or(0);
                audit_provinces.push(json!({
                    "planet_id": pl_id,
                    "gov_kind": "appointed_gov",
                    "recently_audited": recently,
                    "ever_audited": g.audited_reveal_month.is_some(),
                    "grievance_bp": griev,
                    "loyalty_bp": g.loyalty_bp,
                    "tenure_months": now_month.saturating_sub(g.appointed_month),
                    "foundry_hitech": fh,
                    "has_yard": hy,
                }));
            }
            PlanetGovernance::FeudalFief { house_id, .. } => {
                let griev = world
                    .governance
                    .regime_book
                    .house_grievance_bp
                    .get(house_id)
                    .copied()
                    .unwrap_or(0);
                audit_provinces.push(json!({
                    "planet_id": pl_id,
                    "gov_kind": "feudal_fief",
                    "grievance_bp": griev,
                    "foundry_hitech": fh,
                    "has_yard": hy,
                }));
            }
            _ => {}
        }
    }

    let fallback_houses: Vec<Value> = world
        .governance
        .houses
        .values()
        .filter(|h| h.polity_id == polity.id)
        .map(|h| {
            json!({
                "house_id": h.id,
                "loyalty_bp": h.loyalty_bp,
                "revolting": h.stance == HouseStance::Revolting,
                "appease_count": h.appease_count,
            })
        })
        .collect();

    let prof_floor = data.u32_at(
        "/ai/sovereign_geopolitics/divide_and_rule_and_court/yard_shutdown_prof_floor_bp",
        7_200,
    );
    let host_corp = host_corp_for_polity(world, &polity.id);
    let corp_starved = host_corp.is_some_and(|c| {
        let cap_prof = imperial_corp_proficiency_bp(world, &polity.id, YardScale::Capital);
        let med_prof = imperial_corp_proficiency_bp(world, &polity.id, YardScale::Medium);
        c.distress_months > 0 || (c.shipyard_jobs.is_empty() && cap_prof.min(med_prof) < prof_floor)
    });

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

    let mut governor_yards: Vec<Value> = Vec::new();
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
        let cur_griev = world
            .governance
            .regime_book
            .planet_grievance_bp
            .get(&yard.planet_id)
            .copied()
            .unwrap_or(0);
        governor_yards.push(json!({
            "planet_id": yard.planet_id,
            "currently_shutdown": currently_shutdown,
            "grievance_bp": cur_griev,
        }));
    }

    let ctx = json!({
        "spendable_milli": spendable.raw(),
        "equilibrium": equilibrium_to_slug(eq),
        "hegemon_polity_id": eval.hegemon_polity_id.clone().unwrap_or_default(),
        "swarm_threat_bp": t_swarm,
        "support_bp": support_bp,
        "homeland_threatened": homeland_threatened,
        "is_republic": regime == RegimeKind::ParliamentaryRepublic,
        "at_war": at_war,
        "treasury_milli": treasury.raw(),
        "now_month": now_month,
        "pact_join_grievance_bp": world.rules_cfg.pact_join_grievance_bp,
        "peace_petitions": peace_petitions,
        "voyage_petitions": voyage_petitions,
        "governors": governors_json,
        "audit_provinces": audit_provinces,
        "bottleneck_ctx": extract_bottleneck_candidates_ctx(world, polity),
        "fallback_houses": fallback_houses,
        "corp_starved": corp_starved,
        "crown_garrison_power": crown_garrison_pwr,
        "total_prov_power": total_prov_pwr,
        "governor_yards": governor_yards,
    });

    if let Ok(val) = eval_world_lua_policy(
        world,
        GEO_SCRIPT,
        "plan_stackelberg_internal_governance",
        &ctx,
    ) {
        if let Some(rem) = val.get("remaining_spendable_milli").and_then(Value::as_i64) {
            *spendable = Milli(rem.max(0));
        }
        if let Some(arr) = val.get("actions").and_then(Value::as_array) {
            for act in arr {
                match act.get("kind").and_then(Value::as_str).unwrap_or("") {
                    "respond_peace_petition" => {
                        if let Some(pid) = act.get("petition_id").and_then(Value::as_str) {
                            let accept = act.get("accept").and_then(Value::as_bool).unwrap_or(true);
                            cmds.push((
                                seat.clone(),
                                SeatCommand::RespondPeacePetition {
                                    petition_id: pid.to_string(),
                                    accept,
                                },
                            ));
                        }
                    }
                    "review_voyage_charter" => {
                        if let Some(hid) = act.get("house_id").and_then(Value::as_str) {
                            let approve = act.get("approve").and_then(Value::as_bool).unwrap_or(true);
                            let due = act.get("voyage_due_bp").and_then(Value::as_i64).unwrap_or(2_800) as u16;
                            cmds.push((
                                seat.clone(),
                                SeatCommand::ReviewVoyageCharter {
                                    house_id: hid.to_string(),
                                    approve,
                                    voyage_due_bp: due,
                                },
                            ));
                        }
                    }
                    "purge_governor" => {
                        if let Some(pid) = act.get("planet_id").and_then(Value::as_str) {
                            cmds.push((
                                seat.clone(),
                                SeatCommand::PurgeGovernor {
                                    planet_id: pid.to_string(),
                                },
                            ));
                        }
                    }
                    "audit_planet" => {
                        if let Some(pid) = act.get("planet_id").and_then(Value::as_str) {
                            let pending_audit = world.governance.timed_ops.dispatches.iter().any(|d| {
                                d.polity_id == polity.id
                                    && matches!(
                                        &d.payload,
                                        crate::v2::timed_ops::ImperialDispatchPayload::AuditPlanet { planet_id, .. }
                                            if planet_id == pid
                                    )
                            });
                            if !pending_audit {
                                let b = Milli(act.get("budget_milli").and_then(Value::as_i64).unwrap_or(110_000));
                                cmds.push((
                                    seat.clone(),
                                    SeatCommand::AuditPlanet {
                                        planet_id: pid.to_string(),
                                        budget: b,
                                    },
                                ));
                            }
                        }
                    }
                    "set_governor_retention" => {
                        if let Some(pid) = act.get("planet_id").and_then(Value::as_str) {
                            let ret = act.get("local_retention_bp").and_then(Value::as_i64).unwrap_or(4_000) as u16;
                            cmds.push((
                                seat.clone(),
                                SeatCommand::SetGovernorRetention {
                                    planet_id: pid.to_string(),
                                    local_retention_bp: ret,
                                },
                            ));
                        }
                    }
                    "appease_house" => {
                        if let Some(hid) = act.get("house_id").and_then(Value::as_str) {
                            let gift = Milli(act.get("gift_milli").and_then(Value::as_i64).unwrap_or(180_000));
                            cmds.push((
                                seat.clone(),
                                SeatCommand::AppeaseHouse {
                                    house_id: hid.to_string(),
                                    gift,
                                },
                            ));
                        }
                    }
                    "set_governor_shipyard_shutdown" => {
                        if let Some(pid) = act.get("planet_id").and_then(Value::as_str) {
                            let shut = act.get("shutdown").and_then(Value::as_bool).unwrap_or(false);
                            cmds.push((
                                seat.clone(),
                                SeatCommand::SetGovernorShipyardShutdown {
                                    planet_id: pid.to_string(),
                                    shutdown: shut,
                                },
                            ));
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    cmds
}

// ============================= 2B. 1A Parliamentary Prime Minister AI =============================

fn compute_minimum_whip_grant_for_bill_baked_with_cfg(
    world: &WorldV2,
    polity_id: &str,
    bill: &ParliamentBill,
    dp_cfg: Option<&Value>,
) -> Option<(String, Milli)> {
    if bill.status != ParliamentBillStatus::OpenForVote || bill.yea_seats >= bill.majority_seats {
        return None;
    }
    let st = world.governance.regime_book.polities.get(polity_id)?;
    let soc_fx = crate::v2::society::effects::authoritative_polity_effects(world, polity_id);
    let lit_bp = soc_fx.hooks.literate_plus_bp;
    let open_bp = soc_fx.hooks.edu_openness_bp;
    let lit_w = crate::v2::society::effects::coupling_i64(world, "literacy_feudal_grievance_bp", 2_500);
    let whip_mult_bp = (10_000 + (((lit_bp - 5_000).max(0) + open_bp.max(0)) * lit_w) / 15_000)
        .clamp(9_000, 16_000);
    let und_per = sc_v2_data::ops::math::mul_div_round(
        baked_cfg_i64(dp_cfg, "whip_undecided_per_seat_milli", 25_000),
        whip_mult_bp,
        10_000,
    );
    let und_min = baked_cfg_i64(dp_cfg, "whip_undecided_planet_min_milli", 40_000);
    let nay_per = sc_v2_data::ops::math::mul_div_round(
        baked_cfg_i64(dp_cfg, "whip_nay_per_seat_milli", 55_000),
        whip_mult_bp,
        10_000,
    );

    let seats_needed = bill.majority_seats.saturating_sub(bill.yea_seats);
    let mut flip_steps: Vec<(u16, i64)> = Vec::new();
    for (pl_id, vote) in &bill.planet_votes {
        if vote == "undecided" {
            let s = st.parliament.seats_by_planet.get(pl_id).copied().unwrap_or(2);
            flip_steps.push((s, (i64::from(s) * und_per).max(und_min)));
        }
    }
    for bloc in &st.parliament.industrial_blocs {
        if bill.bloc_votes.get(&bloc.bloc_id).map(String::as_str) == Some("undecided") {
            flip_steps.push((bloc.seats, i64::from(bloc.seats) * und_per));
        }
    }
    for (pl_id, vote) in &bill.planet_votes {
        if vote == "nay" {
            let s = st.parliament.seats_by_planet.get(pl_id).copied().unwrap_or(2);
            flip_steps.push((s, i64::from(s) * nay_per));
        }
    }
    for bloc in &st.parliament.industrial_blocs {
        if bill.bloc_votes.get(&bloc.bloc_id).map(String::as_str) == Some("nay") {
            flip_steps.push((bloc.seats, i64::from(bloc.seats) * nay_per));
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

/// Compute exact minimum-cost `WhipParliamentVote` grant via `ai/geopolitical_game_ai.lua`.
pub fn compute_minimum_whip_grant_for_bill(
    world: &WorldV2,
    polity_id: &str,
    bill: &ParliamentBill,
) -> Option<(String, Milli)> {
    if bill.status != ParliamentBillStatus::OpenForVote || bill.yea_seats >= bill.majority_seats {
        return None;
    }
    let st = world.governance.regime_book.polities.get(polity_id)?;

    let mut u_planets: Vec<u16> = Vec::new();
    let mut n_planets: Vec<u16> = Vec::new();
    for (pl_id, vote) in &bill.planet_votes {
        let s = st.parliament.seats_by_planet.get(pl_id).copied().unwrap_or(2);
        if vote == "undecided" {
            u_planets.push(s);
        } else if vote == "nay" {
            n_planets.push(s);
        }
    }
    let mut u_blocs: Vec<u16> = Vec::new();
    let mut n_blocs: Vec<u16> = Vec::new();
    for bloc in &st.parliament.industrial_blocs {
        match bill.bloc_votes.get(&bloc.bloc_id).map(String::as_str) {
            Some("undecided") => u_blocs.push(bloc.seats),
            Some("nay") => n_blocs.push(bloc.seats),
            _ => {}
        }
    }

    let (lit_bp, open_bp) = {
        let mut tot = 0i64;
        let mut lit = 0i64;
        let mut opn_sum = 0i128;
        let mut pop_w = 0i128;
        for pl in world.galaxy.planets.values() {
            if pl.owner_polity.as_deref() == Some(polity_id)
                && pl.stage == ColonizationStage::Operational
            {
                let pe = crate::v2::society::effects::planet_society_effects(world, polity_id, &pl.id);
                let w_p = i128::from(pl.population.max(1));
                pop_w += w_p;
                opn_sum += w_p * i128::from(pe.edu_openness_bp);
                if let Some(sv) = world.society.strata.planet_civilians.get(&pl.id) {
                    tot += sv.total();
                    lit += sv.literate + sv.skilled + sv.researcher;
                }
            }
        }
        let l = if tot > 0 { ((i128::from(lit) * 10_000) / i128::from(tot)) as i64 } else { 3_000 };
        let o = if pop_w > 0 { (opn_sum / pop_w) as i64 } else { 0 };
        (l, o)
    };
    let ctx = json!({
        "bill_kind": bill.bill_kind,
        "yea_seats": bill.yea_seats,
        "majority_seats": bill.majority_seats,
        "undecided_planet_seats": u_planets,
        "undecided_bloc_seats": u_blocs,
        "nay_planet_seats": n_planets,
        "nay_bloc_seats": n_blocs,
        "literate_plus_bp": lit_bp,
        "edu_openness_bp": open_bp,
    });
    if let Ok(val) = eval_world_lua_policy(world, GEO_SCRIPT, "compute_parliament_whip_plan", &ctx) {
        if !val.get("needed").and_then(Value::as_bool).unwrap_or(false) {
            return None;
        }
        let tactic = val.get("tactic")?.as_str()?.to_string();
        let grant = Milli(val.get("grant_amount_milli")?.as_i64()?);
        return Some((tactic, grant));
    }
    compute_minimum_whip_grant_for_bill_baked_with_cfg(
        world,
        polity_id,
        bill,
        world.luts().rule_at("/daily_polity"),
    )
}

fn plan_parliament_prime_minister_whip_inner(
    world: &WorldV2,
    polity: &PolityState,
    spendable: &mut Milli,
    use_lua: bool,
) -> Vec<(Seat, SeatCommand)> {
    let mut cmds = Vec::new();
    if polity.defeated
        || is_crisis_polity(world, &polity.id)
        || crate::v2::wild_factions::is_wild_faction_polity(&polity.id)
        || !crate::v2::rebellion_regime::polity_has_assembly(world, &polity.id)
    {
        return cmds;
    }
    let Some(st) = world.governance.regime_book.polities.get(&polity.id) else {
        return cmds;
    };
    let dp_cfg = world.luts().rule_at("/daily_polity");
    let partial_min = Milli(baked_cfg_i64(dp_cfg, "whip_partial_min_spend_milli", 50_000));
    let partial_share = baked_cfg_i64(dp_cfg, "whip_partial_share_bp", 8_000);
    let partial_floor = Milli(baked_cfg_i64(dp_cfg, "whip_partial_floor_milli", 40_000));

    let seat = Seat::Lord {
        polity_id: polity.id.clone(),
    };
    let now_day = world.clock.day;

    for bill in &st.parliament.active_bills {
        if bill.status != ParliamentBillStatus::OpenForVote || bill.expires_day < now_day {
            continue;
        }
        let res = if use_lua {
            compute_minimum_whip_grant_for_bill(world, &polity.id, bill)
        } else {
            compute_minimum_whip_grant_for_bill_baked_with_cfg(world, &polity.id, bill, dp_cfg)
        };
        let Some((tactic, exact_grant)) = res else {
            continue;
        };
        let grant = if *spendable >= exact_grant {
            exact_grant
        } else if *spendable >= partial_min {
            spendable.mul_bp_floor(partial_share).max(partial_floor)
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

pub(crate) fn plan_parliament_prime_minister_whip_daily(
    world: &WorldV2,
    polity: &PolityState,
    spendable: &mut Milli,
) -> Vec<(Seat, SeatCommand)> {
    plan_parliament_prime_minister_whip_inner(world, polity, spendable, false)
}

pub fn plan_parliament_prime_minister_whip(
    world: &WorldV2,
    polity: &PolityState,
    spendable: &mut Milli,
) -> Vec<(Seat, SeatCommand)> {
    plan_parliament_prime_minister_whip_inner(world, polity, spendable, true)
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

fn build_stationary_bandit_ctx(
    world: &WorldV2,
    polity: &PolityState,
    eval: &GeopoliticalSystemEvaluation,
    target_procurement_order: Milli,
    treasury_floor: Milli,
    tariff_protect_ratio_bp: u32,
) -> Value {
    let data = world.data();
    let pol_state = policy::state_ref(world, &polity.id);
    let homeland_threatened = policy::homeland_threatened(world, &polity.id);
    let t_swarm = eval
        .swarm_threat_bp_by_polity
        .get(&polity.id)
        .copied()
        .unwrap_or(0);
    let at_war = polity
        .diplomacy
        .values()
        .any(|d| matches!(d, DiplomaticState::War { .. }));
    let swarm_unity_thr = data.i64_at(
        "/ai/sovereign_geopolitics/thresholds/swarm_unity_front_threshold_bp",
        2_200,
    );
    let existential_emergency = homeland_threatened || t_swarm >= swarm_unity_thr;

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
        if let Some(pr) = pol_state.and_then(|s| s.planets.get(&pl.id)) {
            max_fatigue = max_fatigue.max(pr.fatigue_bp);
            max_pp_loss_bp = max_pp_loss_bp.max(pr.purchasing_power_loss_bp);
            total_sec_need += pr.need;
            if pr.stage >= UnrestStage::Warning || pr.unrest {
                any_warning_or_worse = true;
            }
        }
    }

    let elev_bp = data.i64_at(
        "/ai/sovereign_geopolitics/stationary_bandit_fiscal/living_price_elevation_bp",
        10_400,
    ) as i128;
    let pp_loss_thr = data.i64_at(
        "/ai/sovereign_geopolitics/stationary_bandit_fiscal/subsistence_pp_loss_bp",
        800,
    );
    let sub_fat_thr = data.i64_at(
        "/ai/sovereign_geopolitics/stationary_bandit_fiscal/subsistence_fatigue_bp",
        2_600,
    );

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
        ref_p.raw() > 0 && (dom_p.raw() as i128) * 10_000 > (ref_p.raw() as i128) * elev_bp
    });
    let subsidize_subsistence_imports =
        max_pp_loss_bp > pp_loss_thr || living_prices_elevated || max_fatigue >= sub_fat_thr;

    let desired_mode = if existential_emergency {
        "war"
    } else if at_war {
        "mobilization"
    } else {
        "peace"
    };
    let desired_credit = homeland_threatened || existential_emergency;
    let base_preset = policy::presets_with_data(data)
        .into_iter()
        .find(|p| p.mode == desired_mode)
        .unwrap_or_default();

    let raw_bundles: Vec<(PollTaxTier, u16, u16, u16)> = data
        .section("/ai/sovereign_geopolitics/stationary_bandit_fiscal/candidate_bundles")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|item| {
                    let pt = parse_poll_tier_slug(item.get("poll_tier")?.as_str()?);
                    let cb = item.get("city_bp")?.as_i64()? as u16;
                    let sb = item.get("sector_bp")?.as_i64()? as u16;
                    let pb = item.get("payroll_bp")?.as_i64()? as u16;
                    Some((pt, cb, sb, pb))
                })
                .collect()
        })
        .unwrap_or_else(|| vec![(PollTaxTier::Medium, 1_100, 1_600, 1_100)]);

    let mut probe_plans: Vec<Plan> = Vec::with_capacity(raw_bundles.len());
    let mut bundle_meta: Vec<(PollTaxTier, u16, u16, u16, [u16; 8])> =
        Vec::with_capacity(raw_bundles.len());
    for (poll_tier, city_bp, sector_bp, payroll_bp) in raw_bundles {
        let mut rates = base_preset.rates;
        rates[0] = sector_bp;
        rates[1] = payroll_bp;
        rates[4] = rates[4].min(1_000);
        rates[5] = rates[5].min(1_000);
        if subsidize_subsistence_imports {
            rates[2] = 0;
            rates[4] = 0;
        }
        if at_war || existential_emergency {
            rates[3] = 0;
        }
        probe_plans.push(Plan {
            mode: desired_mode.to_string(),
            rates,
            security: Milli::ZERO,
            defense_credit: desired_credit,
        });
        bundle_meta.push((poll_tier, city_bp, sector_bp, payroll_bp, rates));
    }
    let previews = policy::preview_plans_batch(world, &polity.id, &probe_plans);
    let mut bundle_previews: Vec<Value> = Vec::with_capacity(bundle_meta.len());
    for ((poll_tier, city_bp, sector_bp, payroll_bp, rates), preview) in
        bundle_meta.into_iter().zip(previews)
    {
        bundle_previews.push(json!({
            "poll_tier": poll_tier_to_slug(poll_tier),
            "poll_rate_bp": poll_tax_rate_bp(&world.rules_cfg, poll_tier),
            "city_bp": city_bp,
            "sector_bp": sector_bp,
            "payroll_bp": payroll_bp,
            "rates": rates,
            "projected_max_fatigue_delta_bp": preview.projected_max_fatigue_delta_bp,
            "projected_security_need_milli": preview.projected_security_need.raw(),
            "projected_treasury_net_milli": preview.projected_treasury_net.raw(),
        }));
    }

    let subs_tariffs: Vec<Value> = ["food", "consumer_goods"]
        .iter()
        .map(|res_id| {
            let cur = polity.fiscal.tariffs.get(*res_id);
            json!({
                "resource_id": res_id,
                "cur_import": cur.map(|c| tariff_policy_to_slug(c.import_policy)).unwrap_or(""),
                "cur_export": cur.map(|c| tariff_policy_to_slug(c.export_policy)).unwrap_or(""),
            })
        })
        .collect();

    let mut ind_tariffs: Vec<Value> = Vec::new();
    if let Some(dbook) = dom_book {
        for res_id in ["minerals", "energy", "alloys"] {
            if let (Some(&dom_p), Some(&intl_p)) =
                (dbook.prices.get(res_id), intl_book.prices.get(res_id))
            {
                let cur = polity.fiscal.tariffs.get(res_id);
                ind_tariffs.push(json!({
                    "resource_id": res_id,
                    "dom_price_milli": dom_p.raw(),
                    "intl_price_milli": intl_p.raw(),
                    "cur_import": cur.map(|c| tariff_policy_to_slug(c.import_policy)).unwrap_or(""),
                    "cur_export": cur.map(|c| tariff_policy_to_slug(c.export_policy)).unwrap_or(""),
                }));
            }
        }
    }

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

    let max_tax_mandate_bp = world
        .governance
        .regime_book
        .polities
        .get(&polity.id)
        .and_then(|st| {
            st.parliament
                .approved_mandates
                .iter()
                .filter(|m| !m.consumed && m.expires_day >= world.clock.day && m.bill_kind == "tax_reform")
                .map(|m| m.param_bp.unwrap_or(u16::MAX))
                .max()
        })
        .unwrap_or(0);

    let regime = polity_regime(world, &polity.id);
    let cur_plan = policy::active_or_pending_plan(world, &polity.id);
    let cur_lux_bp = polity
        .fiscal
        .sector_tax_bp
        .get(&FirmSector::LuxuryAtelier)
        .copied()
        .unwrap_or_else(|| FirmSector::LuxuryAtelier.default_tax_bp_with_data(world.data()));

    json!({
        "swarm_threat_bp": t_swarm,
        "at_war": at_war,
        "homeland_threatened": homeland_threatened,
        "is_republic": regime == RegimeKind::ParliamentaryRepublic,
        "tax_requires_assembly": crate::v2::rebellion_regime::polity_tax_requires_assembly(world, &polity.id),
        "is_feudal": regime == RegimeKind::FeudalEmpire
            && !crate::v2::rebellion_regime::polity_has_assembly(world, &polity.id),
        "max_fatigue_bp": max_fatigue,
        "max_pp_loss_bp": max_pp_loss_bp,
        "any_warning_or_worse": any_warning_or_worse,
        "total_sec_need_milli": total_sec_need.raw(),
        "total_pop": total_pop,
        "total_consumption_spend_milli": total_consumption_spend,
        "delegated_provinces": delegated_provinces,
        "living_prices_elevated": living_prices_elevated,
        "policy_unrest_threshold_bp": world.rules_cfg.policy_unrest_threshold_bp,
        "treasury_milli": world.ledger.balance(&AccountId::Polity(polity.id.clone())).raw(),
        "households_cash_milli": world.ledger.balance(&AccountId::Households(polity.id.clone())).raw(),
        "treasury_floor_milli": treasury_floor.raw(),
        "target_procurement_order_milli": target_procurement_order.raw(),
        "cur_poll_tier": poll_tier_to_slug(polity.fiscal.poll_tax_tier),
        "cur_poll_bp": poll_tax_rate_bp(&world.rules_cfg, polity.fiscal.poll_tax_tier),
        "cur_city_bp": polity.fiscal.city_consumption_tax_bp,
        "cur_lux_tax_bp": cur_lux_bp,
        "last_monthly_tax_revenue_milli": polity.last_monthly_tax_revenue.raw(),
        "default_rates": base_preset.rates,
        "bundle_previews": bundle_previews,
        "avail_bond_limit_milli": crate::v2::mobilization::limit(world, &polity.id).raw(),
        "subsistence_tariffs": subs_tariffs,
        "industrial_tariffs": ind_tariffs,
        "tariff_protect_ratio_bp": tariff_protect_ratio_bp,
        "pact_join_grievance_bp": world.rules_cfg.pact_join_grievance_bp,
        "max_prov_grievance_bp": max_prov_grievance,
        "poll_rate_by_tier": {
            "very_low": poll_tax_rate_bp(&world.rules_cfg, PollTaxTier::VeryLow),
            "low": poll_tax_rate_bp(&world.rules_cfg, PollTaxTier::Low),
            "medium": poll_tax_rate_bp(&world.rules_cfg, PollTaxTier::Medium),
            "high": poll_tax_rate_bp(&world.rules_cfg, PollTaxTier::High),
            "very_high": poll_tax_rate_bp(&world.rules_cfg, PollTaxTier::VeryHigh),
        },
        "has_poll_tax_mandate": has_unconsumed_parliament_mandate(world, &polity.id, "tax_reform", None, None),
        "max_tax_mandate_bp": max_tax_mandate_bp,
        "has_open_tax_bill": has_open_parliament_bill(world, &polity.id, "tax_reform", None),
        "policy_applied_month": pol_state.map(|s| s.applied_month).unwrap_or(0),
        "cur_plan_mode": cur_plan.mode,
        "cur_plan_rates": cur_plan.rates,
        "cur_plan_security_milli": cur_plan.security.raw(),
        "cur_plan_defense_credit": cur_plan.defense_credit,
        "war_bonds_issued_milli": polity.war_bonds_issued.raw(),
        "war_bond_cap_milli": polity.war_bond_cap.raw(),
        "has_emergency_budget_mandate": has_unconsumed_parliament_mandate(world, &polity.id, "emergency_defense_budget", None, None),
        "has_open_emergency_budget_bill": has_open_parliament_bill(world, &polity.id, "emergency_defense_budget", None),
    })
}

fn parse_lua_bandit_plan(val: &Value) -> Option<StationaryBanditFiscalPlan> {
    let rates_arr = val.get("rates")?.as_array()?;
    if rates_arr.len() != 8 {
        return None;
    }
    let mut rates = [0u16; 8];
    for i in 0..8 {
        rates[i] = rates_arr[i].as_i64()? as u16;
    }
    Some(StationaryBanditFiscalPlan {
        mode: val.get("mode")?.as_str()?.to_string(),
        rates,
        security: Milli(val.get("security_milli")?.as_i64()?),
        defense_credit: val.get("defense_credit")?.as_bool()?,
        poll_tax_tier: parse_poll_tier_slug(val.get("poll_tax_tier")?.as_str()?),
        city_consumption_tax_bp: val.get("city_consumption_tax_bp")?.as_i64()? as u16,
        high_margin_sector_tax_bp: val.get("high_margin_sector_tax_bp")?.as_i64()? as u16,
        subsidize_subsistence_imports: val.get("subsidize_subsistence_imports")?.as_bool()?,
        war_bond_issue: Milli(val.get("war_bond_issue_milli")?.as_i64()?),
    })
}

/// Mancur Olson (1993) Stationary-Bandit Marginal Extraction Optimizer via Layer-2 Lua (`§2.3`).
pub fn compute_stationary_bandit_fiscal_plan(
    world: &WorldV2,
    polity: &PolityState,
    eval: &GeopoliticalSystemEvaluation,
    target_procurement_order: Milli,
    treasury_floor: Milli,
) -> StationaryBanditFiscalPlan {
    let ctx = build_stationary_bandit_ctx(
        world,
        polity,
        eval,
        target_procurement_order,
        treasury_floor,
        world.data().ai_weights.tariff_protect_ratio_bp,
    );
    eval_world_lua_policy(world, GEO_SCRIPT, "optimize_stationary_bandit_fiscal", &ctx)
        .ok()
        .and_then(|v| parse_lua_bandit_plan(&v))
        .expect("ai/geopolitical_game_ai.lua:optimize_stationary_bandit_fiscal must evaluate")
}

/// Emit Mancur Olson Stationary-Bandit fiscal, tariff, security, and emergency war-bond commands
/// via `ai/geopolitical_game_ai.lua::plan_stationary_bandit_commands`.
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
    let ctx = build_stationary_bandit_ctx(
        world,
        polity,
        eval,
        target_procurement_order,
        treasury_floor,
        tariff_protect_ratio_bp,
    );
    if let Ok(val) = eval_world_lua_policy(
        world,
        GEO_SCRIPT,
        "plan_stationary_bandit_commands",
        &ctx,
    ) {
        if let Some(arr) = val.get("actions").and_then(Value::as_array) {
            for act in arr {
                match act.get("kind").and_then(Value::as_str).unwrap_or("") {
                    "set_resource_tariff" => {
                        if let (Some(res), Some(imp), Some(exp)) = (
                            act.get("resource_id").and_then(Value::as_str),
                            act.get("import_policy").and_then(Value::as_str),
                            act.get("export_policy").and_then(Value::as_str),
                        ) {
                            cmds.push((
                                seat.clone(),
                                SeatCommand::SetResourceTariff {
                                    resource_id: res.to_string(),
                                    import_policy: parse_tariff_policy_slug(imp),
                                    export_policy: parse_tariff_policy_slug(exp),
                                },
                            ));
                        }
                    }
                    "set_city_consumption_tax" => {
                        if let Some(bp) = act.get("tax_bp").and_then(Value::as_i64) {
                            cmds.push((
                                seat.clone(),
                                SeatCommand::SetCityConsumptionTax {
                                    tax_bp: bp as u16,
                                    planet_id: None,
                                },
                            ));
                        }
                    }
                    "set_poll_tax_tier" => {
                        if let Some(ts) = act.get("tier").and_then(Value::as_str) {
                            cmds.push((
                                seat.clone(),
                                SeatCommand::SetPollTaxTier {
                                    tier: parse_poll_tier_slug(ts),
                                },
                            ));
                        }
                    }
                    "set_luxury_sector_tax" => {
                        if let Some(bp) = act.get("tax_bp").and_then(Value::as_i64) {
                            cmds.push((
                                seat.clone(),
                                SeatCommand::SetSectorTax {
                                    sector: FirmSector::LuxuryAtelier,
                                    tax_bp: bp as u16,
                                    planet_id: None,
                                },
                            ));
                        }
                    }
                    "propose_bill" => {
                        if let Some(bk) = act.get("bill_kind").and_then(Value::as_str) {
                            let pbp = act.get("param_bp").and_then(Value::as_i64).map(|x| x as u16);
                            cmds.push((
                                seat.clone(),
                                SeatCommand::ProposeParliamentBill {
                                    bill_kind: bk.to_string(),
                                    target_id: None,
                                    param_bp: pbp,
                                },
                            ));
                        }
                    }
                    "set_economic_policy" => {
                        if let (Some(mode), Some(rates_arr), Some(sec), Some(dc)) = (
                            act.get("mode").and_then(Value::as_str),
                            act.get("rates").and_then(Value::as_array),
                            act.get("security_milli").and_then(Value::as_i64),
                            act.get("defense_credit").and_then(Value::as_bool),
                        ) {
                            if rates_arr.len() == 8 {
                                let mut r = [0u16; 8];
                                for i in 0..8 {
                                    r[i] = rates_arr[i].as_i64().unwrap_or(1_000) as u16;
                                }
                                cmds.push((
                                    seat.clone(),
                                    SeatCommand::SetEconomicPolicy {
                                        mode: mode.to_string(),
                                        rates: Some(r),
                                        security: Milli(sec),
                                        defense_credit: dc,
                                    },
                                ));
                            }
                        }
                    }
                    "issue_war_bond" => {
                        if let Some(amt) = act.get("amount_milli").and_then(Value::as_i64) {
                            cmds.push((
                                seat.clone(),
                                SeatCommand::IssueWarBond { amount: Milli(amt) },
                            ));
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    cmds
}

// ============================= 4. Admiralty Pitch Review & Tactical Aiming Doctrine =============================

fn specs_counter_active_threats(
    world: &WorldV2,
    polity: &PolityState,
    eval: &GeopoliticalSystemEvaluation,
    specs: &crate::v2::types::FrozenShipSpecs,
    layout: Option<&crate::v2::ship_blocks::MacroBlockLayout>,
) -> bool {
    let swarm_ceil = world
        .luts()
        .rule_i64("/tactical_aim_boarding/swarm_multipolar_ceiling_bp", 1_500);
    let t_swarm = eval
        .swarm_threat_bp_by_polity
        .get(&polity.id)
        .copied()
        .unwrap_or(0);
    if t_swarm >= swarm_ceil {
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
        if specs.penetration_milli > 0 && specs.firepower_milli > 0 {
            return true;
        }
    }
    false
}

fn map_sea_trial_choice_to_command(
    prop: &crate::v2::ship_pitch::BlueprintPitchProposal,
    outcome: SeaTrialOutcome,
    action: &str,
    revision_directive: &str,
) -> Option<SeatCommand> {
    match action {
        "sell_bare_hull_to_voyager" if !prop.merchant_converted => {
            Some(SeatCommand::SettleSeaTrialCalibration {
                pitch_id: prop.id.clone(),
                action: "sell_bare_hull_to_voyager".into(),
            })
        }
        "reject_convert_merchant" if !prop.merchant_converted => {
            Some(SeatCommand::SettleSeaTrialCalibration {
                pitch_id: prop.id.clone(),
                action: "convert_failed_hull_to_merchant".into(),
            })
        }
        "request_revision" if prop.revision_count < 3 && !revision_directive.is_empty() => {
            Some(SeatCommand::RevisePitchDesign {
                pitch_id: prop.id.clone(),
                directive: revision_directive.to_string(),
                revised_ask_price: None,
                note: Some("海军部海试后定向改图指令".into()),
            })
        }
        "accept_lead_truncate_series"
            if matches!(
                outcome,
                SeaTrialOutcome::OnTargetOrExceeded | SeaTrialOutcome::MinorShortfall
            ) =>
        {
            Some(SeatCommand::SettleSeaTrialCalibration {
                pitch_id: prop.id.clone(),
                action: "accept_lead_truncate_series".into(),
            })
        }
        "outfit_bare_hull_to_lead_ship"
            if prop.bare_hull_core_stage
                && matches!(
                    outcome,
                    SeaTrialOutcome::OnTargetOrExceeded | SeaTrialOutcome::MinorShortfall
                ) =>
        {
            Some(SeatCommand::SettleSeaTrialCalibration {
                pitch_id: prop.id.clone(),
                action: "outfit_bare_hull_to_lead_ship".into(),
            })
        }
        "accept_recalibrated" => {
            let cal_act = match outcome {
                SeaTrialOutcome::OnTargetOrExceeded => "certify_and_order_series",
                SeaTrialOutcome::MinorShortfall => "accept_adjusted_budget",
                SeaTrialOutcome::SafetyRedlineFailed => "convert_failed_hull_to_merchant",
            };
            Some(SeatCommand::SettleSeaTrialCalibration {
                pitch_id: prop.id.clone(),
                action: cal_act.into(),
            })
        }
        _ => None,
    }
}

/// Monthly Layer-2 Lua sea-trial settlement evaluator (`ai/sovereign_and_corp_ai.lua::evaluate_sea_trial_settlement_choice`).
pub(crate) fn plan_sea_trial_settlements_monthly_lua(
    world: &WorldV2,
    polity: &PolityState,
    eval: &GeopoliticalSystemEvaluation,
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
    let treasury = world.ledger.balance(&AccountId::Polity(polity.id.clone()));

    for prop in world.contracts.pitch_book.proposals.values() {
        if prop.target_polity_id != polity.id {
            continue;
        }
        let (outcome, pd_milli) = match &prop.stage {
            PitchStage::SeaTrialCompleted {
                measured_specs,
                outcome,
                ..
            } => (*outcome, measured_specs.pd_intercept_milli),
            PitchStage::RectificationOffered { .. } => {
                let pd = prop
                    .sea_trial_report
                    .as_ref()
                    .map(|r| r.measured_specs.pd_intercept_milli)
                    .unwrap_or(prop.predicted_specs.pd_intercept_milli);
                (SeaTrialOutcome::MinorShortfall, pd)
            }
            PitchStage::RedlineFailed { .. } if !prop.merchant_converted => {
                (SeaTrialOutcome::SafetyRedlineFailed, 0)
            }
            _ => continue,
        };
        let outcome_str = match outcome {
            SeaTrialOutcome::OnTargetOrExceeded => "on_target_or_exceeded",
            SeaTrialOutcome::MinorShortfall => "minor_shortfall",
            SeaTrialOutcome::SafetyRedlineFailed => "safety_redline_failed",
        };
        let agreed = prop
            .agreed_prototype_price
            .unwrap_or(prop.current_ask_price);
        let ctx = json!({
            "outcome": outcome_str,
            "swarm_active": eval.swarm_active,
            "treasury_milli": treasury.raw(),
            "agreed_price_milli": agreed.raw(),
            "revision_count": prop.revision_count,
            "bare_hull_core_stage": prop.bare_hull_core_stage,
            "pd_intercept_milli": pd_milli,
        });
        if let Ok(val) = eval_world_lua_policy(
            world,
            SOV_CORP_SCRIPT,
            "evaluate_sea_trial_settlement_choice",
            &ctx,
        ) {
            let act = val.get("action").and_then(Value::as_str).unwrap_or("");
            let dir = val
                .get("revision_directive")
                .and_then(Value::as_str)
                .unwrap_or("");
            if let Some(cmd) = map_sea_trial_choice_to_command(prop, outcome, act, dir) {
                cmds.push((seat.clone(), cmd));
            }
        }
    }

    cmds
}

/// Daily Admiralty prototype pitch review & sea-trial calibration (`DailyLuaCalls == 0`),
/// driven 100% by `baked_ai.lua` (`world.luts().baked_rules`).
pub fn plan_admiralty_counter_threat_pitches_daily(
    world: &WorldV2,
    polity: &PolityState,
    eval: &GeopoliticalSystemEvaluation,
) -> Vec<(Seat, SeatCommand)> {
    plan_admiralty_counter_threat_pitches_daily_with_context(world, polity, eval, None, None)
}

pub(crate) fn plan_admiralty_counter_threat_pitches_daily_with_context(
    world: &WorldV2,
    polity: &PolityState,
    eval: &GeopoliticalSystemEvaluation,
    precomputed_sla: Option<Milli>,
    pre_filtered_pitches: Option<&[&ship_pitch::BlueprintPitchProposal]>,
) -> Vec<(Seat, SeatCommand)> {
    let mut base_cmds = ship_pitch::plan_admiralty_daily_commands(world, polity);
    if polity.defeated
        || is_crisis_polity(world, &polity.id)
        || crate::v2::wild_factions::is_wild_faction_polity(&polity.id)
    {
        return Vec::new();
    }

    let has_reject = base_cmds.iter().any(|(_, c)| {
        matches!(
            c,
            SeatCommand::ReviewBlueprintPitch { decision, .. } if decision == "reject"
        )
    });
    let has_candidate_pitches = match pre_filtered_pitches {
        Some(slice) => !slice.is_empty(),
        None => !world.contracts.pitch_book.proposals.is_empty(),
    };
    if !has_reject && !has_candidate_pitches {
        return base_cmds;
    }

    let dp_cfg = world.luts().rule_at("/daily_polity");
    let res_extra = Milli(baked_cfg_i64(dp_cfg, "admiralty_reserve_extra_milli", 800_000));
    let series_mult_bp = baked_cfg_i64(dp_cfg, "counter_pitch_series_mult_bp", 11_500);
    let spend_cap_bp = baked_cfg_i64(dp_cfg, "counter_pitch_spend_cap_bp", 6_500);
    let direct_floor_bp = baked_cfg_i64(dp_cfg, "counter_pitch_direct_cost_floor_bp", 11_200);
    let overrun_bp = baked_cfg_i64(dp_cfg, "counter_pitch_overrun_share_bp", 5_000) as u16;
    let adv_bp = baked_cfg_i64(dp_cfg, "counter_pitch_advance_bp", 3_500);
    let swarm_min_pd = baked_cfg_i64(dp_cfg, "sea_trial_swarm_min_pd_milli", 18_000);
    let trunc_mult = baked_cfg_i64(dp_cfg, "sea_trial_truncate_treasury_mult", 2);

    let seat = Seat::Lord {
        polity_id: polity.id.clone(),
    };
    let treasury = world.ledger.balance(&AccountId::Polity(polity.id.clone()));
    let mut spendable_cache: Option<Milli> = None;
    let mut get_spendable = || -> Milli {
        *spendable_cache.get_or_insert_with(|| {
            let base_reserve = match precomputed_sla {
                Some(sla) => crate::v2::public_finance::reserve_with_sla(world, polity, sla),
                None => crate::v2::public_finance::reserve(world, polity),
            };
            (treasury - (base_reserve + res_extra)).max(Milli::ZERO)
        })
    };

    let handled_ids: BTreeSet<String> = if has_candidate_pitches {
        base_cmds
            .iter()
            .filter_map(|(_, c)| match c {
                SeatCommand::ReviewBlueprintPitch { pitch_id, .. }
                | SeatCommand::SettleSeaTrialCalibration { pitch_id, .. }
                | SeatCommand::RevisePitchDesign { pitch_id, .. } => Some(pitch_id.clone()),
                _ => None,
            })
            .collect()
    } else {
        BTreeSet::new()
    };

    if has_reject {
        let spendable = get_spendable();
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
                                .mul_bp(series_mult_bp)
                                .min(spendable.mul_bp_floor(spend_cap_bp));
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
                                        prop.current_ask_price.mul_bp_floor(adv_bp),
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
                            } else if max_val >= prop.schedule.estimated_direct_cost.mul_bp(direct_floor_bp) {
                                *decision = "counter_offer".to_string();
                                *counter_price = Some(max_val);
                                *overrun_share_bp = Some(overrun_bp);
                                *reason = Some("海军部按反制威胁战备估值发出紧急还价".to_string());
                            }
                        }
                    }
                }
            }
        }
    }

    if has_candidate_pitches {
        let mut handle_prop = |prop: &ship_pitch::BlueprintPitchProposal| {
            if prop.target_polity_id != polity.id || handled_ids.contains(&prop.id) {
                return;
            }
            match &prop.stage {
                PitchStage::SeaTrialCompleted {
                    measured_specs,
                    outcome,
                    ..
                } => {
                    if *outcome == SeaTrialOutcome::MinorShortfall
                        && specs_counter_active_threats(
                            world,
                            polity,
                            eval,
                            measured_specs,
                            prop.frozen_blueprint.block_layout.as_ref(),
                        )
                    {
                        let agreed_cr = prop
                            .agreed_prototype_price
                            .unwrap_or(prop.current_ask_price)
                            .raw()
                            / 1_000;
                        let treasury_cr = treasury.raw() / 1_000;
                        let (act, dir) = if eval.swarm_active
                            && measured_specs.pd_intercept_milli < swarm_min_pd
                            && prop.revision_count == 0
                        {
                            ("request_revision", "boost_thermal_anti_swarm")
                        } else if treasury_cr * trunc_mult < agreed_cr && prop.bare_hull_core_stage {
                            ("accept_lead_truncate_series", "")
                        } else if prop.bare_hull_core_stage {
                            ("outfit_bare_hull_to_lead_ship", "")
                        } else {
                            ("accept_recalibrated", "")
                        };
                        if let Some(c) = map_sea_trial_choice_to_command(prop, *outcome, act, dir) {
                            base_cmds.push((seat.clone(), c));
                        }
                    }
                }
                PitchStage::RectificationOffered {
                    adjusted_ceiling_price,
                    ..
                } => {
                    if let Some(ref rep) = prop.sea_trial_report {
                        let spendable = get_spendable();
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
        };
        if let Some(slice) = pre_filtered_pitches {
            for prop in slice {
                handle_prop(prop);
            }
        } else {
            for prop in world.contracts.pitch_book.proposals.values() {
                handle_prop(prop);
            }
        }
    }

    base_cmds
}

fn fleet_has_boarding_capability(world: &WorldV2, fleet: &FleetV2, spare_crew_min: u32) -> bool {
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
        if with_ship_macro_layout(world, sid, |layout| {
            layout.blocks.iter().any(|b| {
                matches!(
                    b.fitout,
                    Some(FitOutKind::AssaultShuttleHangar | FitOutKind::HeavyMarineBarracks)
                )
            })
        })
        .unwrap_or(false)
        {
            return true;
        }
        if let Some(sh) = world.assets.ships.get(sid) {
            if sh.hp_milli > 0 && sh.crew_assigned > sh.specs.crew_min.saturating_add(spare_crew_min) {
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
    if with_ship_macro_layout(world, &ship.id, |layout| {
        matches!(
            layout.chassis,
            BlockChassisTier::Capital | BlockChassisTier::Titan
        ) || layout
            .blocks
            .iter()
            .any(|b| b.shell == HullShellKind::OpenMegaBay)
    })
    .unwrap_or(false)
    {
        return true;
    }
    false
}

/// Set tactical 5-region aiming doctrine (`SetFleetTargetRegionDoctrine`) and initiate
/// `LaunchMarineBoardingAssault` on compromised enemy Capital/Titan prizes (`DailyLuaCalls == 0`),
/// driven 100% by `baked_ai.lua` (`world.luts().baked_rules`).
pub fn plan_tactical_fleet_aim_and_boarding_commands(
    world: &WorldV2,
    polity: &PolityState,
    eval: &GeopoliticalSystemEvaluation,
    routes: &SovereignRouteTable,
    allow_boarding_launch: bool,
) -> Vec<(Seat, SeatCommand)> {
    plan_tactical_fleet_aim_and_boarding_commands_indexed(
        world,
        polity,
        eval,
        routes,
        allow_boarding_launch,
        None,
    )
}

pub(crate) fn plan_tactical_fleet_aim_and_boarding_commands_indexed<'a>(
    world: &'a WorldV2,
    polity: &PolityState,
    eval: &GeopoliticalSystemEvaluation,
    routes: &SovereignRouteTable,
    allow_boarding_launch: bool,
    ship_index: Option<&DailyTacticalShipIndex<'a>>,
) -> Vec<(Seat, SeatCommand)> {
    let mut cmds = Vec::new();
    if polity.defeated
        || is_crisis_polity(world, &polity.id)
        || crate::v2::wild_factions::is_wild_faction_polity(&polity.id)
    {
        return cmds;
    }
    let tab_cfg = world.luts().rule_at("/tactical_aim_boarding");
    let near_hops = baked_cfg_i64(tab_cfg, "aim_near_hops", 2).max(0) as usize;
    let rel_accel_bp = baked_cfg_i64(tab_cfg, "aim_kiter_rel_accel_bp", 11_200) as i128;
    let abs_accel_milli = baked_cfg_i64(tab_cfg, "aim_kiter_abs_accel_milli", 9_000) as i128;
    let kiter_evasion_bp = baked_cfg_i64(tab_cfg, "aim_kiter_evasion_bp", 1_800) as i128;
    let spare_crew_min = baked_cfg_i64(tab_cfg, "boarding_spare_crew_min", 30).max(0) as u32;
    let prize_fp_w = baked_cfg_i64(tab_cfg, "prize_firepower_weight", 4);
    let swarm_unity_thr = baked_cfg_i64(tab_cfg, "swarm_unity_front_threshold_bp", 2_200);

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
    if active_war_enemies.is_empty() && t_swarm < swarm_unity_thr {
        return cmds;
    }

    let has_active_boardings = !world.assets.active_boardings.is_empty();
    let mut claimed_boarding_targets: BTreeSet<String> = if allow_boarding_launch {
        world.assets.active_boardings.keys().cloned().collect()
    } else {
        BTreeSet::new()
    };

    struct HostileSysAgg<'a> {
        has_swarm: bool,
        enemy_accel_sum: i128,
        enemy_evasion_sum: i128,
        enemy_cnt: i128,
        has_capital_prize: bool,
        prize_ships: Vec<(&'a str, i64)>,
    }
    let mut hostile_by_sys: BTreeMap<&'a str, HostileSysAgg<'a>> = BTreeMap::new();
    if !allow_boarding_launch {
        if let Some(sidx) = ship_index {
            for (&ep, sys_set) in &sidx.crisis_warship_systems_by_polity {
                if active_war_enemies.contains(ep) || t_swarm >= swarm_unity_thr {
                    for &ship_sys in sys_set {
                        let agg = hostile_by_sys.entry(ship_sys).or_insert_with(|| HostileSysAgg {
                            has_swarm: false,
                            enemy_accel_sum: 0,
                            enemy_evasion_sum: 0,
                            enemy_cnt: 0,
                            has_capital_prize: false,
                            prize_ships: Vec::new(),
                        });
                        agg.has_swarm = true;
                    }
                }
            }
            for &ep in &active_war_enemies {
                if let Some(sys_map) = sidx.polity_warship_sys_stats.get(ep) {
                    for (&ship_sys, stats) in sys_map {
                        let agg = hostile_by_sys.entry(ship_sys).or_insert_with(|| HostileSysAgg {
                            has_swarm: false,
                            enemy_accel_sum: 0,
                            enemy_evasion_sum: 0,
                            enemy_cnt: 0,
                            has_capital_prize: false,
                            prize_ships: Vec::new(),
                        });
                        agg.enemy_accel_sum += stats.accel_sum;
                        agg.enemy_evasion_sum += stats.evasion_sum;
                        agg.enemy_cnt += stats.cnt;
                        agg.has_capital_prize |= stats.has_capital_prize;
                    }
                }
            }
        } else {
            for ship in world.assets.ships.values() {
                if ship.hp_milli <= 0 || !is_warship(ship.specs.hull_class) {
                    continue;
                }
                let OwnerId::Polity(ref ep) = ship.owner else {
                    continue;
                };
                let is_crisis = is_crisis_polity(world, ep);
                let is_war_enemy = active_war_enemies.contains(ep.as_str());
                let is_hostile = is_war_enemy || (t_swarm >= swarm_unity_thr && is_crisis);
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
                    && !agg.has_capital_prize
                    && ship_is_high_value_boarding_prize(world, ship)
                {
                    agg.has_capital_prize = true;
                }
            }
        }
    } else {
        for ship in world.assets.ships.values() {
            if ship.hp_milli <= 0 || !is_warship(ship.specs.hull_class) {
                continue;
            }
            let OwnerId::Polity(ref ep) = ship.owner else {
                continue;
            };
            let is_crisis = is_crisis_polity(world, ep);
            let is_war_enemy = active_war_enemies.contains(ep.as_str());
            let is_hostile = is_war_enemy || (t_swarm >= swarm_unity_thr && is_crisis);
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
                if is_war_enemy {
                    let val = ship.specs.max_hp_milli + ship.specs.firepower_milli * prize_fp_w;
                    agg.prize_ships.push((ship.id.as_str(), val));
                }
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
        let focus_sys_idx = routes.idx(focus_sys);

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
        let any_own_ship_being_boarded = has_active_boardings
            && fleet
                .ship_ids
                .iter()
                .any(|sid| world.assets.active_boardings.contains_key(sid));
        let mut can_board_cache: Option<bool> = None;
        let mut get_can_board = || -> bool {
            *can_board_cache.get_or_insert_with(|| {
                !any_own_ship_being_boarded
                    && fleet_has_boarding_capability(world, fleet, spare_crew_min)
            })
        };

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
                || focus_sys_idx
                    .and_then(|u| routes.hops_from_idx(u, ship_sys))
                    .is_some_and(|h| h <= near_hops);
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
                    && fleet.travel_days_left == 0
                    && ship_sys == fleet.system_id
                    && get_can_board()
                {
                    for &(ship_id, val) in &agg.prize_ships {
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

        if !facing_swarm && enemy_cnt == 0 && t_swarm >= swarm_unity_thr {
            facing_swarm = true;
        }

        let desired_doc = if any_own_ship_being_boarded {
            TargetRegionDoctrine::Balanced
        } else if facing_swarm {
            TargetRegionDoctrine::WeaponMounts
        } else if enemy_has_capital_prize && get_can_board() {
            TargetRegionDoctrine::PointDefenseAirlocks
        } else if enemy_cnt > 0 {
            let enemy_avg_accel = enemy_accel_sum / enemy_cnt;
            let enemy_avg_evasion = enemy_evasion_sum / enemy_cnt;
            let enemy_is_fast_kiter = enemy_avg_accel * 10_000 >= own_avg_accel * rel_accel_bp
                || enemy_avg_accel >= abs_accel_milli
                || enemy_avg_evasion >= kiter_evasion_bp;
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

// ============================= 5. Unit & Integration Tests (Phase 5B + Hot-Reload Gate) =============================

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

        let cap0 = w.polities["empire_0"].capital_system_id.clone();
        add_test_warships(&mut w, "empire_0", "flt_heg_bb", &cap0, HullClass::Battleship, 3, 2);
        for k in 1..5 {
            let pid = format!("empire_{k}");
            let csys = w.polities[&pid].capital_system_id.clone();
            add_test_warships(&mut w, &pid, &format!("flt_m{k}"), &csys, HullClass::Cruiser, 2, 2);
        }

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

        for k in 0..5 {
            let pid = format!("empire_{k}");
            let csys = w.polities[&pid].capital_system_id.clone();
            add_test_warships(&mut w, &pid, &format!("flt_hum_{k}"), &csys, HullClass::Cruiser, 2, 2);
        }
        crate::v2::military::set_diplomacy(&mut w, "empire_0", "empire_1", "declare_war").unwrap();
        crate::v2::military::set_diplomacy(&mut w, "empire_2", "empire_3", "declare_war").unwrap();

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

        assert!(!cmds
            .iter()
            .any(|(s, _)| matches!(s, Seat::Lord { polity_id } if polity_id == VOID_SWARM_POLITY_ID)));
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

        w.rules_cfg.direct_domain_base_limit = 2;
        w.governance.candidates.clear();
        w.ledger.exchange.families.clear();
        let choice_direct =
            choose_optimal_frontier_settlement(&w, &w.polities[&pid], &routes, Milli::from_int(3_000))
                .unwrap();
        assert_eq!(choice_direct.planet_id, hab_pid);
        assert_eq!(choice_direct.mode, "direct_rule");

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
                pl.dev.districts.insert(PlanetDistrictKind::Mining, 2);
                pl.dev.districts.insert(PlanetDistrictKind::Energy, 2);
                pl.dev.districts.insert(PlanetDistrictKind::Agri, 2);
            } else {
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

            bump_planet_grievance(&mut w, pl_id, 5_450, "战时重税积怨");
            if idx == 0 {
                add_test_warships(&mut w, &pid, "flt_prov_local", &sys_id, HullClass::Corvette, 2, 1);
            }
        }

        let hub_planet_id = prov_planets[3].clone();
        let all_set: BTreeSet<String> = prov_planets.iter().cloned().collect();
        let before_loop = evaluate_closed_loop_status(&w, &pid, &all_set, &BTreeSet::new());
        assert!(before_loop.is_complete());

        let plan =
            compute_bottleneck_divide_and_rule(&w, &w.polities[&pid], Milli::from_int(2_000))
                .expect("must produce bottleneck divide-and-rule plan");
        assert_eq!(plan.planet_id, hub_planet_id);
        assert!(plan.breaks_complete_loop);
        assert!(plan.pillars_broken >= 2);

        let eval = evaluate_geopolitical_system(&w);
        let mut spendable = Milli::from_int(2_000);
        let cmds = plan_stackelberg_internal_governance(&w, &w.polities[&pid], &eval, &mut spendable);
        assert!(cmds.iter().any(|(_, c)| matches!(
            c,
            SeatCommand::AuditPlanet { planet_id, .. } if planet_id == &hub_planet_id
        )));
        assert!(cmds.iter().any(|(_, c)| matches!(
            c,
            SeatCommand::SetGovernorRetention { planet_id, local_retention_bp }
                if planet_id == &hub_planet_id && *local_retention_bp >= 3_500
        )));
        apply_ai_cmds(&mut w, cmds);

        update_underground_pacts_for_polity(&mut w, &pid);
        for pact in w.governance.regime_book.underground_pacts.values() {
            if pact.polity_id == pid {
                assert!(!pact.member_planets.contains(&hub_planet_id));
                assert!(!pact.closed_loop_checklist.is_complete());
                assert_ne!(pact.stage, UndergroundPactStage::ClosedLoopReady);
            }
        }
    }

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

        add_test_warships(&mut w, &pid, "flt_crown_guard", &cap_sys, HullClass::Battleship, 2, 2);
        w.corps.get_mut(&corp_id).unwrap().distress_months = 2;

        let eval_peace = evaluate_geopolitical_system(&w);
        let mut spendable = Milli::from_int(1_500);
        let cmds_shut =
            plan_stackelberg_internal_governance(&w, &w.polities[&pid], &eval_peace, &mut spendable);
        assert!(cmds_shut.iter().any(|(_, c)| matches!(
            c,
            SeatCommand::SetGovernorShipyardShutdown { planet_id, shutdown: true }
                if planet_id == &gov_pl_id
        )));
        apply_ai_cmds(&mut w, cmds_shut);
        assert!(w.contracts.regional_shipyards.yards["ry_gov_1"].is_shutdown_by_crown);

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
        assert!(cmds_reopen.iter().any(|(_, c)| matches!(
            c,
            SeatCommand::SetGovernorShipyardShutdown { planet_id, shutdown: false }
                if planet_id == &gov_pl_id
        )));
        apply_ai_cmds(&mut w, cmds_reopen);
        assert!(!w.contracts.regional_shipyards.yards["ry_gov_1"].is_shutdown_by_crown);
    }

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

        let cap0 = w.polities["empire_0"].capital_system_id.clone();
        add_test_warships(&mut w, "empire_0", "flt_heg0", &cap0, HullClass::Battleship, 3, 2);
        for k in 1..5 {
            let pid = format!("empire_{k}");
            let csys = w.polities[&pid].capital_system_id.clone();
            add_test_warships(&mut w, &pid, &format!("flt_c{k}"), &csys, HullClass::Cruiser, 2, 2);
        }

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

        let bill_before = w.governance.regime_book.polities[&pm_id]
            .parliament
            .active_bills
            .iter()
            .find(|b| b.bill_kind == "declare_war")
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
            .iter()
            .find(|b| b.bill_kind == "declare_war")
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
            assert!(pr.purchasing_power_loss_bp > 800);
        }
        for pol in w_bandit.polities.values_mut() {
            if pol.id != pid {
                pol.controller = ControllerKind::Human { session_id: None };
            }
        }
        let mut w_static = w_bandit.clone();
        w_static.polities.get_mut(&pid).unwrap().controller =
            ControllerKind::Human { session_id: None };

        let eval = evaluate_geopolitical_system(&w_bandit);
        let fiscal_cmds = plan_stationary_bandit_extraction_commands(
            &w_bandit,
            &w_bandit.polities[&pid],
            &eval,
            Milli::ZERO,
            Milli::from_int(800),
            8_800,
        );
        assert!(fiscal_cmds.iter().any(|(_, c)| matches!(
            c,
            SeatCommand::SetResourceTariff {
                resource_id,
                import_policy: TariffPolicy::Encourage,
                ..
            } if resource_id == "food"
        )));
        assert!(fiscal_cmds.iter().any(|(_, c)| matches!(
            c,
            SeatCommand::SetResourceTariff {
                resource_id,
                import_policy: TariffPolicy::Encourage,
                ..
            } if resource_id == "consumer_goods"
        )));
        assert!(fiscal_cmds.iter().any(|(_, c)| matches!(
            c,
            SeatCommand::SetEconomicPolicy { security, .. } if *security > Milli::ZERO
        )));
        apply_ai_cmds(&mut w_bandit, fiscal_cmds);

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
        assert_eq!(strikes, 0);
        assert!(
            cum_net_bandit > cum_net_static,
            "Stationary-Bandit net fiscal extraction ({cum_net_bandit:?}) must exceed static Medium tax ({cum_net_static:?})!"
        );
    }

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

        let sys0 = w.polities["empire_0"].capital_system_id.clone();
        let nbr0 = w.galaxy.systems[&sys0].neighbors[0].clone();
        crate::v2::military::set_diplomacy(&mut w, "empire_0", "empire_1", "declare_war").unwrap();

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
        assert!(aim_kiter.iter().any(|(_, c)| matches!(
            c,
            SeatCommand::SetFleetTargetRegionDoctrine { target_region, .. }
                if target_region == "thruster_nozzles"
        )));
        apply_ai_cmds(&mut w, aim_kiter);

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
        assert!(aim_board.iter().any(|(_, c)| matches!(
            c,
            SeatCommand::SetFleetTargetRegionDoctrine { target_region, .. }
                if target_region == "point_defense_airlocks"
        )));
        apply_ai_cmds(&mut w, aim_board);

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
        assert_eq!(m1, m2, "Strict vtruth violation in monthly AI!");
        let d1 = serde_json::to_string(&react_daily(&w)).unwrap();
        let d2 = serde_json::to_string(&react_daily(&w_secret_mutated)).unwrap();
        assert_eq!(d1, d2, "Strict vtruth violation in daily AI!");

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

        step_day_v2(&mut w, &weights).unwrap();
        w.ledger.verify_invariants().unwrap();
    }

    #[cfg(feature = "lua-runtime")]
    #[test]
    fn geopolitical_game_ai_lua_hot_reload_overrides_coalition_and_stationary_bandit_tax_without_recompile() {
        use std::sync::Arc;
        use crate::v2::policy_host::{PolicyHost, V2LuaPolicyHost};

        let spec = GalaxySpec {
            map_seed: "p5b_lua_hot_reload_gate".into(),
            system_count: 60,
            empire_count: 5,
            use_static_test_map: false,
        };
        let mut w = new_world_v2(
            "room_p5b_lua_reload".into(),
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

        // Give empire_0 Hegemon superiority (~42% power share) while empire_1..4 hold ~58% combined (>= 85% of empire_0).
        let cap0 = w.polities["empire_0"].capital_system_id.clone();
        add_test_warships(&mut w, "empire_0", "flt_heg_rl", &cap0, HullClass::Battleship, 3, 2);
        for k in 1..5 {
            let pid = format!("empire_{k}");
            let csys = w.polities[&pid].capital_system_id.clone();
            add_test_warships(&mut w, &pid, &format!("flt_rl_{k}"), &csys, HullClass::Cruiser, 2, 2);
        }

        // Baseline official Lua + JSON: empire_0 is Hegemon, B2 coalition is ready, and Stationary-Bandit picks >= Medium tax under war!
        let eval_base = evaluate_geopolitical_system(&w);
        assert_eq!(eval_base.hegemon_polity_id.as_deref(), Some("empire_0"));
        assert!(eval_base.b2_coalition_ready_to_contain);

        let routes = SovereignRouteTable::build(&w);
        let diplo_base = plan_geopolitical_diplomacy_and_charter(
            &w,
            &w.polities["empire_1"],
            &eval_base,
            &routes,
            10_000,
            13_500,
        );
        assert!(diplo_base.iter().any(|(_, c)| matches!(
            c,
            SeatCommand::SetDiplomacy { target_polity, action }
                if target_polity == "empire_0" && action == "declare_war"
        )));

        let bandit_base = compute_stationary_bandit_fiscal_plan(
            &w,
            &w.polities["empire_0"],
            &eval_base,
            Milli::from_int(4_000),
            Milli::from_int(800),
        );

        // Now live hot-reload `scripts/v2/ai/geopolitical_game_ai.lua` WITHOUT recompiling Rust:
        // 1) Raise B2 coalition containment ratio requirement Inside Lua to impossible 95,000 bp so B2 refuses to launch containment war;
        // 2) Override `optimize_stationary_bandit_fiscal` in Lua to force `poll_tax_tier = "very_low"` and `city_consumption_tax_bp = 555`!
        let base_data = sc_v2_data::types::CompiledV2Data::official_base();
        let mut custom = (*base_data).clone();
        custom.bundle_hash = format!("{}-geo-lua-override", custom.bundle_hash);
        let orig_lua = custom
            .lua_sources
            .get(GEO_SCRIPT)
            .expect("geopolitical_game_ai.lua must be mounted")
            .clone();
        let orig_lua = orig_lua.trim_end().strip_suffix("return M").unwrap();
        let patched_lua = format!(
            "{orig_lua}\n\
            local _orig_eval_geo = M.evaluate_geopolitical_system\n\
            function M.evaluate_geopolitical_system(ctx)\n\
              local res = _orig_eval_geo(ctx)\n\
              res.b2_coalition_ready_to_contain = false\n\
              return res\n\
            end\n\
            local _orig_bandit = M.optimize_stationary_bandit_fiscal\n\
            function M.optimize_stationary_bandit_fiscal(ctx)\n\
              local res = _orig_bandit(ctx)\n\
              res.poll_tax_tier = \"very_low\"\n\
              res.city_consumption_tax_bp = 555\n\
              return res\n\
            end\nreturn M\n"
        );
        // Note: reassigning table fields on `M` writes to table `M` (`OP_SETTABUP`/`OP_SETFIELD`), zero `OP_SETUPVAL`!
        custom.lua_sources.insert(GEO_SCRIPT.to_string(), patched_lua);

        let custom_arc = Arc::new(custom);
        let host = V2LuaPolicyHost::compile_and_bake(custom_arc.clone()).unwrap();
        w.bundle_hash = custom_arc.bundle_hash.clone();
        w.bind_runtime(custom_arc, host.luts());

        let eval_after = evaluate_geopolitical_system(&w);
        assert!(
            !eval_after.b2_coalition_ready_to_contain,
            "Hot-reloaded geopolitical_game_ai.lua must override B2 coalition readiness live!"
        );
        let diplo_after = plan_geopolitical_diplomacy_and_charter(
            &w,
            &w.polities["empire_1"],
            &eval_after,
            &routes,
            10_000,
            13_500,
        );
        assert!(
            !diplo_after.iter().any(|(_, c)| matches!(
                c,
                SeatCommand::SetDiplomacy { target_polity, action }
                    if target_polity == "empire_0" && action == "declare_war"
            )),
            "Disabled B2 readiness via Lua hot-reload must prevent containment war declaration!"
        );

        let bandit_after = compute_stationary_bandit_fiscal_plan(
            &w,
            &w.polities["empire_0"],
            &eval_after,
            Milli::from_int(4_000),
            Milli::from_int(800),
        );
        assert_ne!(bandit_base.poll_tax_tier, PollTaxTier::VeryLow);
        assert_eq!(bandit_after.poll_tax_tier, PollTaxTier::VeryLow);
        assert_eq!(bandit_after.city_consumption_tax_bp, 555);
        assert_eq!(w.daily_lua_calls, 0);
    }

    #[test]
    fn crisis_focus_fire_prioritizes_empty_hives_and_weakest_wave_and_hot_reloads() {
        use crate::v2::policy_host::V2LuaPolicyHost;
        use std::sync::Arc;

        let out_sovereign_insolv = crate::v2::policy_host::eval_data_lua_policy(
            &sc_v2_data::types::CompiledV2Data::official_base(),
            "economy/macro_and_market.lua",
            "evaluate_sovereign_month",
            &json!({
                "insolvent_months": 5,
                "treasury_after_milli": 0,
                "at_bond_cap": false,
                "orderly_amortizing": false,
                "bond_default": true,
                "fiscal_deficit": false,
                "capital_falls_now": false,
                "relocation_candidates": [],
                "is_human_player": false,
                "has_operational_world": true,
            }),
        )
        .unwrap();
        assert_eq!(
            out_sovereign_insolv["trigger_ai_debt_restructure"].as_bool(),
            Some(true),
            "Matured bond default at 0 Cr treasury MUST trigger AI debt restructuring even below theoretical war_bond_cap!"
        );

        let score_ctx = json!({
            "swarm_systems": [
                { "system_id": "sys_heavy", "is_own": false, "is_populated_human": true, "is_active_hive": true, "swarm_power": 5_000_000 },
                { "system_id": "sys_weak", "is_own": false, "is_populated_human": false, "is_active_hive": true, "swarm_power": 1_200_000 },
                { "system_id": "sys_empty_pop", "is_own": false, "is_populated_human": true, "is_active_hive": true, "swarm_power": 0 },
                { "system_id": "sys_empty_hive", "is_own": false, "is_populated_human": false, "is_active_hive": true, "swarm_power": 0 },
            ]
        });
        let base_data = sc_v2_data::types::CompiledV2Data::official_base();
        let scored = crate::v2::policy_host::eval_data_lua_policy(
            &base_data,
            GEO_SCRIPT,
            "score_crisis_expeditionary_targets",
            &score_ctx,
        )
        .unwrap();
        assert_eq!(
            scored["primary_focus_system_id"].as_str(),
            Some("sys_weak"),
            "Coalition focus-fire must designate weakest active Swarm stack as primary_focus_system_id"
        );
        let mut tiers = BTreeMap::new();
        for t in scored["targets"].as_array().unwrap() {
            tiers.insert(
                t["system_id"].as_str().unwrap().to_string(),
                t["tier"].as_i64().unwrap(),
            );
        }
        assert_eq!(tiers["sys_empty_pop"], 0);
        assert_eq!(tiers["sys_empty_hive"], 1);
        assert_eq!(tiers["sys_weak"], 2);
        assert_eq!(tiers["sys_heavy"], 3);

        // Hot-reload `geopolitical_game_ai.lua` to flip primary focus onto `sys_heavy` without recompiling Rust!
        let mut custom = (*base_data).clone();
        custom.bundle_hash = format!("{}-focus-override", custom.bundle_hash);
        let orig_lua = custom
            .lua_sources
            .get(GEO_SCRIPT)
            .unwrap()
            .trim_end()
            .strip_suffix("return M")
            .unwrap()
            .to_string();
        let patched_lua = format!(
            "{orig_lua}\n\
            function M.score_crisis_expeditionary_targets(ctx)\n\
              local list = ctx.swarm_systems or {{}}\n\
              local out = {{}}\n\
              for i = 1, #list do\n\
                local sid = list[i].system_id\n\
                local t = 4\n\
                if sid == \"sys_heavy\" then t = 0 end\n\
                out[i] = {{ system_id = sid, tier = t }}\n\
              end\n\
              return {{ targets = out, primary_focus_system_id = \"sys_heavy\" }}\n\
            end\nreturn M\n"
        );
        custom.lua_sources.insert(GEO_SCRIPT.to_string(), patched_lua);
        let custom_arc = Arc::new(custom);
        let _host = V2LuaPolicyHost::compile_and_bake(custom_arc.clone()).unwrap();
        let scored_after = crate::v2::policy_host::eval_data_lua_policy(
            &custom_arc,
            GEO_SCRIPT,
            "score_crisis_expeditionary_targets",
            &score_ctx,
        )
        .unwrap();
        assert_eq!(
            scored_after["primary_focus_system_id"].as_str(),
            Some("sys_heavy")
        );
    }
}
