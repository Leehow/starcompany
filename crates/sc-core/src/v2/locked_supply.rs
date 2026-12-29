//! A materials contractor bears the price risk after a fixed-price sale.
//! One paid bill funds one account. Separate `MaterialPurchaseOrder` rows track
//! per-supplier/resource/batch obligations, overdue priority queues, independent
//! in-transit batches, partial cancellation/refunds with explicit receivables,
//! and idempotent domestic + cross-border auto-replacement.
use super::{
    corporate_market, haulers, ledger::Posting, military, mobilization, types::*,
    vic3_economy as market,
};
use crate::{hooks::CoreError, milli::Milli};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::v2) enum RouteState {
    Open { hops: u32 },
    TemporarilyBlocked,
    PermanentlySevered,
}

#[inline]
pub(in crate::v2) fn material_order_is_active(po: &MaterialPurchaseOrder) -> bool {
    po.receivable_balance > Milli::ZERO
        || (!po.cancellation_processed && po.pending_qty > Milli::ZERO)
        || po.in_transit_batches.iter().any(|b| {
            matches!(
                b.status,
                TransitBatchStatus::InTransit | TransitBatchStatus::DelayedBlockade
            )
        })
}

enum PoSlice<'a> {
    Indexed(Option<&'a BTreeSet<String>>),
    FullScan,
}

struct GalaxyRouteIndex {
    /// Sorted system IDs matching `w.galaxy.systems.keys()` order (O(log N) binary search, zero BTreeMap).
    sys_ids: Vec<String>,
    /// Reverse adjacency list: `u in rev_adj[v]` iff `v in u.neighbors` (exact directed-graph semantics).
    rev_adj: Vec<Vec<usize>>,
}

#[inline]
fn mix_topology_str(mut h1: u64, mut h2: u64, s: &str) -> (u64, u64) {
    let bytes = s.as_bytes();
    h1 ^= bytes.len() as u64;
    h1 = h1.wrapping_mul(0x100000001b3);
    h2 = h2
        .wrapping_add(bytes.len() as u64)
        .wrapping_mul(0x9e3779b97f4a7c15);
    for &b in bytes {
        h1 ^= u64::from(b);
        h1 = h1.wrapping_mul(0x100000001b3);
        h2 = h2.rotate_left(7) ^ u64::from(b).wrapping_mul(0xbf58476d1ce4e5b9);
    }
    h1 ^= 0xff;
    h1 = h1.wrapping_mul(0x100000001b3);
    h2 = h2.wrapping_add(0x94d049bb133111eb);
    (h1, h2)
}

/// Zero-allocation 128-bit structural fingerprint of `w.galaxy.systems` (system IDs + directed neighbor lists).
/// Guarantees 100% cache soundness even if unit tests mutate `sys.neighbors` in place without changing `map_seed`.
fn galaxy_topology_fingerprint(w: &WorldV2) -> (u64, u64, usize, usize) {
    let mut h1: u64 = 0xcbf29ce484222325;
    let mut h2: u64 = 0x517cc1b727220a95;
    let mut edges: usize = 0;
    for (id, sys) in &w.galaxy.systems {
        (h1, h2) = mix_topology_str(h1, h2, id);
        let deg = sys.neighbors.len();
        edges += deg;
        h1 ^= deg as u64;
        h1 = h1.wrapping_mul(0x100000001b3);
        h2 = h2.wrapping_add(deg as u64).wrapping_mul(0x9e3779b97f4a7c15);
        for nb in &sys.neighbors {
            (h1, h2) = mix_topology_str(h1, h2, nb);
        }
    }
    (h1, h2, w.galaxy.systems.len(), edges)
}

enum PlanetIter<'w, 'i> {
    All(std::collections::btree_map::Values<'w, PlanetId, PlanetNode>),
    Indexed {
        planets: &'w BTreeMap<PlanetId, PlanetNode>,
        ids: std::slice::Iter<'i, PlanetId>,
    },
}

impl<'w, 'i> Iterator for PlanetIter<'w, 'i> {
    type Item = &'w PlanetNode;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        match self {
            Self::All(it) => it.next(),
            Self::Indexed { planets, ids } => {
                for id in ids.by_ref() {
                    if let Some(pl) = planets.get(id) {
                        return Some(pl);
                    }
                }
                None
            }
        }
    }
}

impl GalaxyRouteIndex {
    #[inline]
    fn index_of(&self, sys_id: &str) -> Option<usize> {
        self.sys_ids
            .binary_search_by(|s| s.as_str().cmp(sys_id))
            .ok()
    }
}

struct PolityPassability {
    passable: Vec<bool>,
    structural_passable: Vec<bool>,
}

/// Per-day read/route & active-PO cache shared across all corps in `step_corp_industry_day`
/// (and monthly `stage_prepaid_phase3`). Eliminates repeated full scans over historical
/// `world.ledger.material_orders` and repeated galaxy BFS / hostile-fleet / freight-capacity scans.
#[derive(Default)]
pub(in crate::v2) struct DailySupplyCache {
    po_index_built: bool,
    waiting_job_ids: BTreeSet<String>,
    active_pos_by_corp: BTreeMap<String, BTreeSet<String>>,
    job_pos_by_job: BTreeMap<String, BTreeSet<String>>,
    hostile_by_polity: BTreeMap<String, BTreeSet<String>>,
    war_or_revolt_by_polity: BTreeMap<String, bool>,
    graph: Option<Arc<GalaxyRouteIndex>>,
    passability_by_polity: BTreeMap<String, PolityPassability>,
    rev_hop_maps: BTreeMap<String, BTreeMap<usize, Option<Vec<u32>>>>,
    rev_structural_maps: BTreeMap<String, BTreeMap<usize, Option<Vec<bool>>>>,
    self_route_states: BTreeMap<String, BTreeMap<String, RouteState>>,
    freight_cap_by_polity: BTreeMap<String, Milli>,
    op_planets_by_polity: BTreeMap<String, Arc<[PlanetId]>>,
}

impl DailySupplyCache {
    /// Build the daily active-PO and waiting-job PO index incrementally via `Ledger.active_po_cache`,
    /// scanning only currently tracked POs (~10–30) instead of all historical closed POs (15,000+).
    /// Falls back to a single full rebuild on first tick, after deserialization, or if external code
    /// mutated `w.ledger.material_orders` directly.
    pub(in crate::v2) fn build_for_day(w: &mut WorldV2) -> Self {
        let mut waiting_job_ids: BTreeSet<String> = BTreeSet::new();
        for corp in w.corps.values() {
            for job in &corp.shipyard_jobs {
                if !job.materials_due.is_empty() {
                    waiting_job_ids.insert(job.id.clone());
                }
            }
        }
        let mut active_pos_by_corp: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        let mut job_pos_by_job: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();

        let ledger = &mut w.ledger;
        let material_orders = &ledger.material_orders;
        let cache = &mut ledger.active_po_cache;
        let total_pos = material_orders.len();
        let need_rebuild = cache.ids.is_none() || cache.synced_len != total_pos;

        if need_rebuild {
            let mut tracked: BTreeSet<String> = BTreeSet::new();
            // Keep at most 1 inactive cancelled rep + 1 inactive fulfilled rep per `(job_id, resource_id)`
            // so long-waiting jobs with thousands of fulfilled micro-replacements stay O(jobs * resources)!
            let mut seen_cancelled_rep: BTreeSet<(&str, &str)> = BTreeSet::new();
            let mut seen_any_rep: BTreeSet<(&str, &str)> = BTreeSet::new();
            for (po_id, po) in material_orders {
                let is_active = material_order_is_active(po)
                    || po.pending_qty > Milli::ZERO
                    || po.in_transit_qty > Milli::ZERO;
                let is_waiting_job = waiting_job_ids.contains(&po.job_id);
                let keep_for_waiting = if is_waiting_job {
                    if is_active {
                        seen_any_rep.insert((po.job_id.as_str(), po.resource_id.as_str()));
                        true
                    } else if po.cancellation_processed {
                        seen_cancelled_rep.insert((po.job_id.as_str(), po.resource_id.as_str()))
                    } else {
                        !seen_cancelled_rep.contains(&(po.job_id.as_str(), po.resource_id.as_str()))
                            && seen_any_rep.insert((po.job_id.as_str(), po.resource_id.as_str()))
                    }
                } else {
                    false
                };
                if is_active {
                    active_pos_by_corp
                        .entry(po.corp_id.clone())
                        .or_default()
                        .insert(po_id.clone());
                }
                if keep_for_waiting {
                    job_pos_by_job
                        .entry(po.job_id.clone())
                        .or_default()
                        .insert(po_id.clone());
                }
                if is_active || keep_for_waiting {
                    tracked.insert(po_id.clone());
                }
            }
            cache.ids = Some(tracked);
            cache.synced_len = total_pos;
        } else if let Some(ref mut tracked) = cache.ids {
            let mut seen_cancelled_rep: BTreeSet<(&str, &str)> = BTreeSet::new();
            let mut seen_any_rep: BTreeSet<(&str, &str)> = BTreeSet::new();
            tracked.retain(|po_id| {
                let Some(po) = material_orders.get(po_id) else {
                    return false;
                };
                let is_active = material_order_is_active(po)
                    || po.pending_qty > Milli::ZERO
                    || po.in_transit_qty > Milli::ZERO;
                let is_waiting_job = waiting_job_ids.contains(&po.job_id);
                let keep_for_waiting = if is_waiting_job {
                    if is_active {
                        seen_any_rep.insert((po.job_id.as_str(), po.resource_id.as_str()));
                        true
                    } else if po.cancellation_processed {
                        seen_cancelled_rep.insert((po.job_id.as_str(), po.resource_id.as_str()))
                    } else {
                        !seen_cancelled_rep.contains(&(po.job_id.as_str(), po.resource_id.as_str()))
                            && seen_any_rep.insert((po.job_id.as_str(), po.resource_id.as_str()))
                    }
                } else {
                    false
                };
                if is_active {
                    active_pos_by_corp
                        .entry(po.corp_id.clone())
                        .or_default()
                        .insert(po_id.clone());
                }
                if keep_for_waiting {
                    job_pos_by_job
                        .entry(po.job_id.clone())
                        .or_default()
                        .insert(po_id.clone());
                }
                is_active || keep_for_waiting
            });
        }

        Self {
            po_index_built: true,
            waiting_job_ids,
            active_pos_by_corp,
            job_pos_by_job,
            hostile_by_polity: BTreeMap::new(),
            war_or_revolt_by_polity: BTreeMap::new(),
            graph: None,
            passability_by_polity: BTreeMap::new(),
            rev_hop_maps: BTreeMap::new(),
            rev_structural_maps: BTreeMap::new(),
            self_route_states: BTreeMap::new(),
            freight_cap_by_polity: BTreeMap::new(),
            op_planets_by_polity: BTreeMap::new(),
        }
    }

    #[inline]
    pub(in crate::v2) fn invalidate_routes(&mut self) {
        self.hostile_by_polity.clear();
        self.war_or_revolt_by_polity.clear();
        self.passability_by_polity.clear();
        self.rev_hop_maps.clear();
        self.rev_structural_maps.clear();
        self.self_route_states.clear();
        self.freight_cap_by_polity.clear();
    }

    #[inline]
    pub(in crate::v2) fn invalidate_freight_capacity(&mut self) {
        self.freight_cap_by_polity.clear();
    }

    #[inline]
    fn freight_capacity(&mut self, w: &WorldV2, polity_id: &str) -> Milli {
        if let Some(&cap) = self.freight_cap_by_polity.get(polity_id) {
            return cap;
        }
        let cap = mobilization::capacity(w, polity_id);
        self.freight_cap_by_polity
            .insert(polity_id.to_string(), cap);
        cap
    }

    fn op_planets_for_polity(&mut self, w: &WorldV2, polity_id: &str) -> Option<Arc<[PlanetId]>> {
        if let Some(cached) = self.op_planets_by_polity.get(polity_id) {
            return (!cached.is_empty()).then(|| Arc::clone(cached));
        }
        let mut list: Vec<PlanetId> = Vec::new();
        for (pid, pl) in &w.galaxy.planets {
            if pl.stage == ColonizationStage::Operational
                && pl.owner_polity.as_deref() == Some(polity_id)
            {
                list.push(pid.clone());
            }
        }
        let arc = Arc::<[PlanetId]>::from(list);
        let non_empty = !arc.is_empty();
        self.op_planets_by_polity
            .insert(polity_id.to_string(), Arc::clone(&arc));
        non_empty.then_some(arc)
    }

    #[inline]
    pub(in crate::v2) fn has_active_pos_for_corp(&self, cid: &str) -> bool {
        self.active_pos_by_corp
            .get(cid)
            .is_some_and(|s| !s.is_empty())
    }

    #[inline]
    pub(in crate::v2) fn record_new_po(
        &mut self,
        cid: &str,
        job_id: &str,
        po_id: &str,
        is_active: bool,
    ) {
        if !self.po_index_built {
            return;
        }
        if is_active {
            self.active_pos_by_corp
                .entry(cid.to_string())
                .or_default()
                .insert(po_id.to_string());
        }
        if self.waiting_job_ids.contains(job_id) {
            self.job_pos_by_job
                .entry(job_id.to_string())
                .or_default()
                .insert(po_id.to_string());
        }
    }

    #[inline]
    fn job_po_slice(&self, job_id: &str) -> PoSlice<'_> {
        if self.po_index_built && self.waiting_job_ids.contains(job_id) {
            PoSlice::Indexed(self.job_pos_by_job.get(job_id))
        } else {
            PoSlice::FullScan
        }
    }

    fn hostile_systems(&mut self, w: &WorldV2, polity_id: &str) -> &BTreeSet<String> {
        if !self.hostile_by_polity.contains_key(polity_id) {
            let set = if self.has_war_or_revolt(w, polity_id) {
                military::hostile_fleet_systems_for(w, polity_id)
            } else {
                BTreeSet::new()
            };
            self.hostile_by_polity.insert(polity_id.to_string(), set);
        }
        &self.hostile_by_polity[polity_id]
    }

    fn has_war_or_revolt(&mut self, w: &WorldV2, polity_id: &str) -> bool {
        if let Some(&v) = self.war_or_revolt_by_polity.get(polity_id) {
            return v;
        }
        let v = w.polities.get(polity_id).is_some_and(|p| {
            p.diplomacy
                .values()
                .any(|d| matches!(d, DiplomaticState::War { .. }))
        }) || w
            .governance
            .houses
            .values()
            .any(|h| h.polity_id == polity_id && h.stance == HouseStance::Revolting);
        self.war_or_revolt_by_polity
            .insert(polity_id.to_string(), v);
        v
    }

    fn ensure_graph(&mut self, w: &WorldV2) {
        if self.graph.is_some() {
            return;
        }
        let fp = galaxy_topology_fingerprint(w);
        thread_local! {
            static LAST_GRAPH: std::cell::RefCell<Option<((u64, u64, usize, usize), Arc<GalaxyRouteIndex>)>> =
                const { std::cell::RefCell::new(None) };
        }
        let cached = LAST_GRAPH.with(|cell| {
            cell.borrow()
                .as_ref()
                .and_then(|(last_fp, g)| (*last_fp == fp).then(|| Arc::clone(g)))
        });
        if let Some(g) = cached {
            self.graph = Some(g);
            return;
        }

        let n = w.galaxy.systems.len();
        let mut sys_ids: Vec<String> = Vec::with_capacity(n);
        for id in w.galaxy.systems.keys() {
            sys_ids.push(id.clone());
        }
        let mut rev_adj: Vec<Vec<usize>> = vec![Vec::new(); n];
        for (u_idx, sys) in w.galaxy.systems.values().enumerate() {
            for nb in &sys.neighbors {
                if let Ok(v_idx) = sys_ids.binary_search_by(|s| s.as_str().cmp(nb.as_str())) {
                    rev_adj[v_idx].push(u_idx);
                }
            }
        }
        let built = Arc::new(GalaxyRouteIndex { sys_ids, rev_adj });
        LAST_GRAPH.with(|cell| {
            cell.replace(Some((fp, Arc::clone(&built))));
        });
        self.graph = Some(built);
    }

    #[inline]
    fn ensure_and_lookup_pair(
        &mut self,
        w: &WorldV2,
        from_sys: &str,
        to_sys: &str,
    ) -> Option<(usize, usize)> {
        self.ensure_graph(w);
        let g = self.graph.as_ref().unwrap();
        Some((g.index_of(from_sys)?, g.index_of(to_sys)?))
    }

    fn ensure_polity_passability(&mut self, w: &WorldV2, polity_id: &str) {
        if self.passability_by_polity.contains_key(polity_id) {
            return;
        }
        let has_war = self.has_war_or_revolt(w, polity_id);
        if has_war && !self.hostile_by_polity.contains_key(polity_id) {
            let set = military::hostile_fleet_systems_for(w, polity_id);
            self.hostile_by_polity.insert(polity_id.to_string(), set);
        }
        let enemies = has_war.then(|| &self.hostile_by_polity[polity_id]);
        let pol_ref = w.polities.get(polity_id);
        let n = w.galaxy.systems.len();
        let mut passable = Vec::with_capacity(n);
        let mut structural_passable = Vec::with_capacity(n);
        for (sys_id, s) in &w.galaxy.systems {
            let owner_ok = s.owner_polity.as_deref().is_none_or(|owner| {
                owner == polity_id
                    || (pol_ref.is_some_and(|p| {
                        matches!(p.diplomacy.get(owner), Some(DiplomaticState::TradePact))
                    }) && !military::polities_at_war(w, polity_id, owner))
            });
            let struct_ok = s.occupied_by.is_none() && owner_ok;
            let active_ok = struct_ok
                && s.blockaded_days == 0
                && !enemies.is_some_and(|e| e.contains(sys_id.as_str()));
            structural_passable.push(struct_ok);
            passable.push(active_ok);
        }
        self.passability_by_polity.insert(
            polity_id.to_string(),
            PolityPassability {
                passable,
                structural_passable,
            },
        );
    }

    fn hop_distance_idx(
        &mut self,
        w: &WorldV2,
        polity_id: &str,
        from_idx: usize,
        to_idx: usize,
    ) -> Option<u32> {
        if let Some(opt_dist) = self
            .rev_hop_maps
            .get(polity_id)
            .and_then(|m| m.get(&to_idx))
        {
            return opt_dist.as_ref().and_then(|dist| {
                let d = dist[from_idx];
                (d != u32::MAX).then_some(d)
            });
        }
        self.ensure_polity_passability(w, polity_id);
        let dist_opt = {
            let g = self.graph.as_ref().unwrap();
            let passable = &self.passability_by_polity[polity_id].passable;
            if !passable[to_idx] {
                None
            } else {
                let mut dist = vec![u32::MAX; g.sys_ids.len()];
                let mut q: VecDeque<usize> = VecDeque::new();
                dist[to_idx] = 0;
                q.push_back(to_idx);
                while let Some(cur) = q.pop_front() {
                    let next_d = dist[cur] + 1;
                    for &prev in &g.rev_adj[cur] {
                        if dist[prev] == u32::MAX && passable[prev] {
                            dist[prev] = next_d;
                            q.push_back(prev);
                        }
                    }
                }
                Some(dist)
            }
        };
        let ans = dist_opt.as_ref().and_then(|dist| {
            let d = dist[from_idx];
            (d != u32::MAX).then_some(d)
        });
        self.rev_hop_maps
            .entry(polity_id.to_string())
            .or_default()
            .insert(to_idx, dist_opt);
        ans
    }

    fn structural_route_state_idx(
        &mut self,
        w: &WorldV2,
        polity_id: &str,
        from_idx: usize,
        to_idx: usize,
    ) -> RouteState {
        if let Some(opt_reach) = self
            .rev_structural_maps
            .get(polity_id)
            .and_then(|m| m.get(&to_idx))
        {
            return if opt_reach.as_ref().is_some_and(|r| r[from_idx]) {
                RouteState::TemporarilyBlocked
            } else {
                RouteState::PermanentlySevered
            };
        }
        self.ensure_polity_passability(w, polity_id);
        let reach_opt = {
            let g = self.graph.as_ref().unwrap();
            let struct_pass = &self.passability_by_polity[polity_id].structural_passable;
            if !struct_pass[to_idx] {
                None
            } else {
                let mut reachable = vec![false; g.sys_ids.len()];
                let mut q: VecDeque<usize> = VecDeque::new();
                reachable[to_idx] = true;
                q.push_back(to_idx);
                while let Some(cur) = q.pop_front() {
                    for &prev in &g.rev_adj[cur] {
                        if !reachable[prev] && struct_pass[prev] {
                            reachable[prev] = true;
                            q.push_back(prev);
                        }
                    }
                }
                Some(reachable)
            }
        };
        let ans = if reach_opt.as_ref().is_some_and(|r| r[from_idx]) {
            RouteState::TemporarilyBlocked
        } else {
            RouteState::PermanentlySevered
        };
        self.rev_structural_maps
            .entry(polity_id.to_string())
            .or_default()
            .insert(to_idx, reach_opt);
        ans
    }

    pub(in crate::v2) fn hop_distance(
        &mut self,
        w: &WorldV2,
        polity_id: &str,
        from_sys: &str,
        to_sys: &str,
    ) -> Option<u32> {
        if from_sys == to_sys {
            return Some(0);
        }
        let (from_idx, to_idx) = self.ensure_and_lookup_pair(w, from_sys, to_sys)?;
        self.hop_distance_idx(w, polity_id, from_idx, to_idx)
    }

    pub(in crate::v2) fn trade_hops(
        &mut self,
        w: &WorldV2,
        home: &str,
        partner: &str,
    ) -> Option<u32> {
        let from = w.polities.get(home)?.capital_system_id.as_str();
        let to = w.polities.get(partner)?.capital_system_id.as_str();
        self.hop_distance(w, home, from, to).map(|h| h.max(1))
    }
}

#[inline]
fn fmt_milli_3dp(m: Milli) -> String {
    let raw = m.raw();
    let sign = if raw < 0 { "-" } else { "" };
    let abs = raw.unsigned_abs();
    format!("{sign}{}.{:03}", abs / 1_000, abs % 1_000)
}

#[derive(Clone, Copy)]
struct SupplyDailyCfg {
    base_lead_days: u64,
    days_per_hop: u64,
    legacy_staging_horizon_months: u64,
    overdue_eta_ext_days: u64,
    domestic_firm_price_cap_bp: i64,
    intl_min_base_landed_milli: i64,
    smuggling_keep_none_bp: i64,
    smuggling_keep_discreet_bp: i64,
    smuggling_keep_aggressive_bp: i64,
}

impl SupplyDailyCfg {
    fn from_bundle(
        d: &sc_v2_data::types::CompiledV2Data,
        luts: Option<&sc_v2_data::ops::lut::BakedLutBank>,
    ) -> Self {
        let get = |lut_ptr: &str, data_ptr: &str, fb: i64| -> i64 {
            if let Some(v) = luts
                .and_then(|l| l.rule_at(lut_ptr))
                .and_then(serde_json::Value::as_i64)
            {
                return v;
            }
            d.i64_at(data_ptr, fb)
        };
        Self {
            base_lead_days: get(
                "/supply_daily/base_lead_days",
                "/economy/finance_contracts_supply/locked_supply/base_lead_days",
                DAYS_PER_MONTH_V2 as i64,
            )
            .max(1) as u64,
            days_per_hop: get(
                "/supply_daily/days_per_hop",
                "/economy/finance_contracts_supply/locked_supply/days_per_hop",
                8,
            )
            .max(1) as u64,
            legacy_staging_horizon_months: get(
                "/supply_daily/legacy_staging_horizon_months",
                "/economy/finance_contracts_supply/locked_supply/legacy_staging_horizon_months",
                2,
            )
            .max(1) as u64,
            overdue_eta_ext_days: get(
                "/supply_daily/overdue_eta_ext_days",
                "/economy/finance_contracts_supply/locked_supply/overdue_eta_ext_days",
                DAYS_PER_MONTH_V2 as i64,
            )
            .max(1) as u64,
            domestic_firm_price_cap_bp: get(
                "/supply_daily/domestic_firm_price_cap_bp",
                "/economy/finance_contracts_supply/locked_supply/domestic_firm_price_cap_bp",
                13_500,
            )
            .max(1),
            intl_min_base_landed_milli: get(
                "/supply_daily/intl_min_base_landed_milli",
                "/economy/finance_contracts_supply/locked_supply/intl_min_base_landed_milli",
                100,
            )
            .max(1),
            smuggling_keep_none_bp: get(
                "/supply_daily/smuggling_keep_none_bp",
                "/economy/finance_contracts_supply/locked_supply/smuggling_keep_bp/none",
                10_000,
            ),
            smuggling_keep_discreet_bp: get(
                "/supply_daily/smuggling_keep_discreet_bp",
                "/economy/finance_contracts_supply/locked_supply/smuggling_keep_bp/discreet",
                6_000,
            ),
            smuggling_keep_aggressive_bp: get(
                "/supply_daily/smuggling_keep_aggressive_bp",
                "/economy/finance_contracts_supply/locked_supply/smuggling_keep_bp/aggressive",
                2_500,
            ),
        }
    }

    #[inline]
    fn from_world(w: &WorldV2) -> Self {
        use super::policy_host::DerivedRules;
        thread_local! {
            static LAST: std::cell::RefCell<Option<DerivedRules<SupplyDailyCfg>>> =
                const { std::cell::RefCell::new(None) };
        }
        *LAST.with(|cached| DerivedRules::load(cached, w, Self::from_bundle))
    }
}

pub(super) fn account(order: &str) -> AccountId {
    AccountId::NpcEco(format!("materials_contract:{order}"))
}

#[cfg(test)]
pub(super) fn deliver(
    w: &mut WorldV2,
    cid: &str,
    order: &str,
    res: &str,
    qty: Milli,
) -> Result<Milli, CoreError> {
    if !w.ledger.balances.contains_key(&account(order)) {
        return Ok(Milli::ZERO);
    }
    fill(w, cid, Some(order), res, qty, Milli::ZERO)
}

// A cancelled contractor cannot draw on the yard or the buffer pool.
// Replacement orders pay reachable sellers directly for actual spot fills.
#[cfg(test)]
pub(super) fn fill(
    w: &mut WorldV2,
    cid: &str,
    order: Option<&str>,
    res: &str,
    qty: Milli,
    cash: Milli,
) -> Result<Milli, CoreError> {
    let rules_data = w.data_arc();
    let rules_luts = w.runtime_luts.clone();
    if qty <= Milli::ZERO {
        return Ok(Milli::ZERO);
    }
    let corp = w
        .corps
        .get(cid)
        .ok_or_else(|| CoreError::InvalidAction("采购企业不存在".into()))?;
    let id = corp.host_polity_id.clone();
    let hq = &corp.hq_system_id;
    if w.galaxy
        .systems
        .get(hq)
        .is_none_or(|s| s.occupied_by.is_some() || s.blockaded_days > 0)
        || military::hostile_fleet_systems_for(w, &id).contains(hq)
    {
        return Ok(Milli::ZERO);
    }
    let Some(dest) = w
        .galaxy
        .planets
        .values()
        .find(|p| {
            p.system_id == *hq
                && p.owner_polity.as_deref() == Some(id.as_str())
                && p.stage == ColonizationStage::Operational
        })
        .map(|p| p.id.clone())
    else {
        return Ok(Milli::ZERO);
    };
    let Some(sector) = crate::v2::corporate_market::sector_for_commodity_with_bundle(&rules_data, rules_luts.as_deref(), res) else {
        return Ok(Milli::ZERO);
    };
    let prior: Vec<_> = w
        .galaxy
        .planets
        .values()
        .filter(|p| p.owner_polity.as_deref() == Some(&id))
        .filter_map(|p| {
            let f = p.dev.firms.get(&sector)?;
            Some((
                p.id.clone(),
                f.last_sales_volume,
                f.last_revenue,
                f.last_input_cost,
            ))
        })
        .collect();
    let mut delivered = Milli::ZERO;
    // The pool owns the capital buffer. Its own cash may subsidise another
    // manufacturer's invoice, never a zero-cost purchase from itself.
    let payers = match order {
        Some(job) => vec![
            (account(job), true),
            (AccountId::DomesticCorpPool(id.clone()), false),
        ],
        None => vec![(AccountId::Corp(cid.into()), true)],
    };
    for (payer, buffer) in payers {
        let budget = if order.is_some() {
            w.ledger.balance(&payer)
        } else {
            cash
        };
        if delivered >= qty {
            break;
        }
        if budget <= Milli::ZERO {
            continue;
        }
        let fill = corporate_market::execute_domestic_fill(
            w,
            &id,
            &dest,
            &payer,
            res,
            qty - delivered,
            budget,
            false,
            None,
            buffer,
        )?;
        delivered += fill.qty_filled;
    }
    // These are daily deliveries outside market clearing. Carry their
    // realised sales into the next tax period without charging anyone again.
    for (pid, volume, revenue, cogs) in prior {
        let f = w
            .galaxy
            .planets
            .get_mut(&pid)
            .unwrap()
            .dev
            .firms
            .get_mut(&sector)
            .unwrap();
        if f.last_sales_volume == volume {
            continue;
        }
        let sale = w
            .ledger
            .mobilization
            .entry(id.clone())
            .or_default()
            .pending_sales
            .entry(f.id.clone())
            .or_default();
        sale.0 += f.last_sales_volume - volume;
        sale.1 += f.last_revenue - revenue;
        sale.2 += f.last_input_cost - cogs;
        f.last_sales_volume = volume;
        f.last_revenue = revenue;
        f.last_input_cost = cogs;
    }
    if let Some(m) = w.markets.domestic.get_mut(&id) {
        *m.monthly_demand.entry(res.into()).or_default() += delivered;
    }
    Ok(delivered)
}

pub(super) fn finish(w: &mut WorldV2, cid: &str, order: &str) -> Result<(), CoreError> {
    let rules_data = w.data_arc();
    let id = &w
        .corps
        .get(cid)
        .ok_or_else(|| CoreError::InvalidAction("采购企业不存在".into()))?
        .host_polity_id;
    let bill = account(order);
    if !w.ledger.balances.contains_key(&bill) {
        return Ok(());
    }
    let profit = w.ledger.balance(&bill);
    let sector = FirmSector::HeavyAlloy;
    let rate = w
        .polities
        .get(id)
        .and_then(|p| p.fiscal.sector_tax_bp.get(&sector).copied())
        .unwrap_or_else(|| sector.default_tax_bp_with_data(&rules_data));
    let tax = profit.mul_bp_floor(i64::from(rate));
    // Daily completions use the same accrued tax account as yard jobs.
    w.ledger.transfer(
        bill.clone(),
        AccountId::NpcEco(format!("yard_profit_tax:{id}")),
        tax,
        "材料总包利润税",
        None,
    )?;
    w.ledger.transfer(
        bill.clone(),
        AccountId::Households(id.clone()),
        profit - tax,
        "材料总包税后分红",
        None,
    )?;
    w.ledger.close_account(&bill)
}

// ==================== Separated Material Purchase Orders & Supply Closure ====================

fn div_floor_milli(num: Milli, den: Milli) -> Milli {
    if den.raw() <= 0 || num.raw() <= 0 {
        return Milli::ZERO;
    }
    Milli(((i128::from(num.raw()) * 1_000) / i128::from(den.raw())).min(i64::MAX as i128) as i64)
}

fn prorate_prepaid(prepaid_total: Milli, qty: Milli, ordered_qty: Milli, unit_price: Milli) -> Milli {
    if qty.raw() <= 0 {
        return Milli::ZERO;
    }
    if ordered_qty.raw() > 0 && prepaid_total.raw() > 0 {
        Milli(((i128::from(prepaid_total.raw()) * i128::from(qty.raw()))
            / i128::from(ordered_qty.raw())) as i64)
    } else {
        market::mul_milli(qty, unit_price)
    }
}

fn structural_route_state(
    w: &WorldV2,
    polity_id: &str,
    from_sys: &str,
    to_sys: &str,
) -> RouteState {
    // Check structural connectivity ignoring temporary blockades and hostile fleets.
    let pol_ref = w.polities.get(polity_id);
    let structurally_passable = |s: &SystemNode| {
        s.occupied_by.is_none()
            && s.owner_polity.as_deref().is_none_or(|owner| {
                owner == polity_id
                    || (pol_ref.is_some_and(|p| {
                        matches!(p.diplomacy.get(owner), Some(DiplomaticState::TradePact))
                    }) && !military::polities_at_war(w, polity_id, owner))
            })
    };
    let (Some(from_node), Some(to_node)) = (
        w.galaxy.systems.get(from_sys),
        w.galaxy.systems.get(to_sys),
    ) else {
        return RouteState::PermanentlySevered;
    };
    if !structurally_passable(from_node) || !structurally_passable(to_node) {
        return RouteState::PermanentlySevered;
    }
    let systems: Vec<(&str, &SystemNode)> = w
        .galaxy
        .systems
        .iter()
        .map(|(k, v)| (k.as_str(), v))
        .collect();
    let index_of = |id: &str| systems.binary_search_by(|(k, _)| (*k).cmp(id)).ok();
    let Some(from_idx) = index_of(from_sys) else {
        return RouteState::PermanentlySevered;
    };
    let mut visited: Vec<bool> = vec![false; systems.len()];
    let mut q: VecDeque<usize> = VecDeque::new();
    visited[from_idx] = true;
    q.push_back(from_idx);
    while let Some(cur) = q.pop_front() {
        for nb in &systems[cur].1.neighbors {
            if nb.as_str() == to_sys {
                return RouteState::TemporarilyBlocked;
            }
            if let Some(ni) = index_of(nb.as_str()) {
                if !visited[ni] && structurally_passable(systems[ni].1) {
                    visited[ni] = true;
                    q.push_back(ni);
                }
            }
        }
    }
    RouteState::PermanentlySevered
}

/// Classify a system-to-system corridor into Open (with shortest active hops, automatically
/// rerouting around blockaded nodes if a detour exists), TemporarilyBlocked (structural route
/// still exists once temporary blockade/hostile fleet clears), or PermanentlySevered.
pub(in crate::v2) fn route_state(
    w: &WorldV2,
    polity_id: &str,
    from_sys: &str,
    to_sys: &str,
) -> RouteState {
    if from_sys == to_sys {
        let Some(sys) = w.galaxy.systems.get(from_sys) else {
            return RouteState::PermanentlySevered;
        };
        if sys.occupied_by.is_some() {
            return RouteState::PermanentlySevered;
        }
        if sys.blockaded_days > 0 || military::hostile_fleet_systems_for(w, polity_id).contains(from_sys) {
            return RouteState::TemporarilyBlocked;
        }
        return RouteState::Open { hops: 0 };
    }
    if let Some(hops) = corporate_market::system_hop_distance(w, polity_id, from_sys, to_sys) {
        return RouteState::Open { hops };
    }
    structural_route_state(w, polity_id, from_sys, to_sys)
}

pub(in crate::v2) fn route_state_cached(
    w: &WorldV2,
    cache: &mut DailySupplyCache,
    polity_id: &str,
    from_sys: &str,
    to_sys: &str,
) -> RouteState {
    if from_sys == to_sys {
        if let Some(st) = cache
            .self_route_states
            .get(polity_id)
            .and_then(|m| m.get(from_sys))
            .copied()
        {
            return st;
        }
        let st = match w.galaxy.systems.get(from_sys) {
            None => RouteState::PermanentlySevered,
            Some(sys) if sys.occupied_by.is_some() => RouteState::PermanentlySevered,
            Some(sys) => {
                if sys.blockaded_days > 0 || cache.hostile_systems(w, polity_id).contains(from_sys) {
                    RouteState::TemporarilyBlocked
                } else {
                    RouteState::Open { hops: 0 }
                }
            }
        };
        cache
            .self_route_states
            .entry(polity_id.to_string())
            .or_default()
            .insert(from_sys.to_string(), st);
        return st;
    }
    let Some((from_idx, to_idx)) = cache.ensure_and_lookup_pair(w, from_sys, to_sys) else {
        return RouteState::PermanentlySevered;
    };
    if let Some(hops) = cache.hop_distance_idx(w, polity_id, from_idx, to_idx) {
        RouteState::Open { hops }
    } else {
        cache.structural_route_state_idx(w, polity_id, from_idx, to_idx)
    }
}

#[inline]
fn route_state_opt(
    w: &WorldV2,
    cache: Option<&mut DailySupplyCache>,
    polity_id: &str,
    from_sys: &str,
    to_sys: &str,
) -> RouteState {
    match cache {
        Some(c) => route_state_cached(w, c, polity_id, from_sys, to_sys),
        None => route_state(w, polity_id, from_sys, to_sys),
    }
}

#[inline]
fn trade_hops_opt(
    w: &WorldV2,
    cache: Option<&mut DailySupplyCache>,
    home: &str,
    partner: &str,
) -> Option<u32> {
    match cache {
        Some(c) => c.trade_hops(w, home, partner),
        None => market::trade_hops(w, home, partner),
    }
}

fn has_open_market_partner_opt(
    w: &WorldV2,
    mut cache: Option<&mut DailySupplyCache>,
    polity_id: &str,
) -> bool {
    let Some(pol) = w.polities.get(polity_id) else {
        return false;
    };
    for (other, state) in &pol.diplomacy {
        if matches!(state, DiplomaticState::TradePact)
            && w.polities.get(other).is_some_and(|p| !p.defeated)
            && trade_hops_opt(w, cache.as_deref_mut(), polity_id, other).is_some()
        {
            return true;
        }
    }
    false
}

fn supplier_origin_system(w: &WorldV2, supplier: &MaterialSupplierKind) -> Option<String> {
    match supplier {
        MaterialSupplierKind::DomesticFirm { planet_id, .. } => {
            w.galaxy.planets.get(planet_id).map(|p| p.system_id.clone())
        }
        MaterialSupplierKind::DomesticMarket { polity_id }
        | MaterialSupplierKind::ForeignPartner { polity_id } => {
            w.polities.get(polity_id).map(|p| p.capital_system_id.clone())
        }
    }
}

fn supplier_route_state_opt(
    w: &WorldV2,
    mut cache: Option<&mut DailySupplyCache>,
    host_polity: &str,
    hq_sys: &str,
    supplier: &MaterialSupplierKind,
    res: &str,
) -> (RouteState, Option<&'static str>) {
    match supplier {
        MaterialSupplierKind::DomesticFirm { planet_id, firm_id } => {
            let Some(pl) = w.galaxy.planets.get(planet_id) else {
                return (RouteState::PermanentlySevered, Some("供应商所在星球已失效"));
            };
            if pl.owner_polity.as_deref() != Some(host_polity)
                || pl.stage != ColonizationStage::Operational
            {
                return (RouteState::PermanentlySevered, Some("供应商所在星球失守或停摆"));
            }
            let Some(sector) = crate::v2::corporate_market::sector_for_commodity_with_bundle(w.data(), w.try_luts(), res) else {
                return (RouteState::PermanentlySevered, Some("无对应生产行业"));
            };
            let Some(firm) = pl.dev.firms.get(&sector).filter(|f| f.id == *firm_id) else {
                return (RouteState::PermanentlySevered, Some("原供应商企业已不存在"));
            };
            if firm.suspended {
                return (RouteState::PermanentlySevered, Some("原供应商已停产"));
            }
            let st = route_state_opt(w, cache, host_polity, &pl.system_id, hq_sys);
            let reason = matches!(st, RouteState::PermanentlySevered).then_some("国内航路永久中断");
            (st, reason)
        }
        MaterialSupplierKind::DomesticMarket { polity_id } => {
            if polity_id != host_polity {
                return (RouteState::PermanentlySevered, Some("所属国内市场不匹配"));
            }
            let Some(cap) = w.polities.get(polity_id).map(|p| p.capital_system_id.as_str()) else {
                return (RouteState::PermanentlySevered, Some("国内市场不存在"));
            };
            let st = route_state_opt(w, cache, host_polity, cap, hq_sys);
            let reason = matches!(st, RouteState::PermanentlySevered).then_some("国内首都航路永久中断");
            (st, reason)
        }
        MaterialSupplierKind::ForeignPartner { polity_id: partner } => {
            let Some(p_pol) = w.polities.get(partner) else {
                return (RouteState::PermanentlySevered, Some("跨境伙伴已不存在"));
            };
            if p_pol.defeated || military::polities_at_war(w, host_polity, partner) {
                return (RouteState::PermanentlySevered, Some("与跨境伙伴交战或对方已灭亡"));
            }
            let has_pact = w.polities.get(host_polity).is_some_and(|h| {
                matches!(h.diplomacy.get(partner), Some(DiplomaticState::TradePact))
            });
            if !has_pact {
                return (RouteState::PermanentlySevered, Some("跨境贸易协定已终止"));
            }
            let embargoed = w
                .polities
                .get(host_polity)
                .and_then(|p| p.fiscal.tariffs.get(res))
                .is_some_and(|t| t.import_embargo);
            if embargoed {
                return (RouteState::PermanentlySevered, Some("本国已实施硬进口禁运"));
            }
            let Some(host_cap) = w.polities.get(host_polity).map(|p| p.capital_system_id.as_str()) else {
                return (RouteState::PermanentlySevered, Some("本国首都失效"));
            };
            let leg1 = route_state_opt(
                w,
                cache.as_deref_mut(),
                host_polity,
                &p_pol.capital_system_id,
                host_cap,
            );
            let leg2 = route_state_opt(w, cache, host_polity, host_cap, hq_sys);
            match (leg1, leg2) {
                (RouteState::Open { hops: h1 }, RouteState::Open { hops: h2 }) => {
                    (RouteState::Open { hops: h1.max(1) + h2 }, None)
                }
                (RouteState::PermanentlySevered, _) | (_, RouteState::PermanentlySevered) => {
                    (RouteState::PermanentlySevered, Some("跨境航路永久中断"))
                }
                _ => (RouteState::TemporarilyBlocked, None),
            }
        }
    }
}

fn choose_primary_domestic_supplier(
    w: &WorldV2,
    mut cache: Option<&mut DailySupplyCache>,
    host_polity: &str,
    hq_sys: &str,
    res: &str,
) -> (MaterialSupplierKind, u32) {
    if let Some(sector) = crate::v2::corporate_market::sector_for_commodity_with_bundle(w.data(), w.try_luts(), res) {
        let mut candidates: Vec<(u32, i64, String, String)> = Vec::new();
        for pl in w.galaxy.planets.values() {
            if pl.owner_polity.as_deref() != Some(host_polity)
                || pl.stage != ColonizationStage::Operational
            {
                continue;
            }
            let Some(f) = pl.dev.firms.get(&sector) else {
                continue;
            };
            if f.suspended {
                continue;
            }
            let hops = match route_state_opt(
                w,
                cache.as_deref_mut(),
                host_polity,
                &pl.system_id,
                hq_sys,
            ) {
                RouteState::Open { hops } => hops,
                RouteState::TemporarilyBlocked => 1,
                RouteState::PermanentlySevered => continue,
            };
            let inv = f.output_inventory.get(res).copied().unwrap_or_default().raw();
            candidates.push((hops, -inv, pl.id.clone(), f.id.clone()));
        }
        candidates.sort();
        if let Some((hops, _, planet_id, firm_id)) = candidates.into_iter().next() {
            return (MaterialSupplierKind::DomesticFirm { planet_id, firm_id }, hops);
        }
    }
    let hops = w
        .polities
        .get(host_polity)
        .and_then(|p| {
            match route_state_opt(w, cache, host_polity, &p.capital_system_id, hq_sys) {
                RouteState::Open { hops } => Some(hops),
                _ => None,
            }
        })
        .unwrap_or(0);
    (
        MaterialSupplierKind::DomesticMarket {
            polity_id: host_polity.to_string(),
        },
        hops,
    )
}

/// Create separated `MaterialPurchaseOrder` rows linked to `job_id` when locking a staged build.
pub(in crate::v2) fn create_purchase_orders_for_job(
    w: &mut WorldV2,
    cid: &str,
    job_id: &str,
    staging_deadline_day: u64,
    q: &ShipBuildQuoteV2,
) {
    let cfg = SupplyDailyCfg::from_world(w);
    let Some(corp) = w.corps.get(cid) else {
        return;
    };
    let host_polity = corp.host_polity_id.clone();
    let hq_sys = corp.hq_system_id.clone();
    let now_day = w.clock.day;

    for line in &q.material_lines {
        if line.order_qty <= Milli::ZERO {
            continue;
        }
        let (supplier, hops) =
            choose_primary_domestic_supplier(w, None, &host_polity, &hq_sys, &line.resource_id);
        let supplier_key = supplier.key();
        let lead_days = cfg.base_lead_days + u64::from(hops) * cfg.days_per_hop;
        let original_due_day = now_day + lead_days;
        let unit_price = if line.order_qty.raw() > 0 && line.subtotal.raw() > 0 {
            div_floor_milli(line.subtotal, line.order_qty).max(Milli(1))
        } else {
            line.unit_price.max(Milli(1))
        };
        let po_id = w.ids.alloc("mpo");
        w.ledger.insert_material_order(
            po_id.clone(),
            MaterialPurchaseOrder {
                id: po_id,
                job_id: job_id.to_string(),
                corp_id: cid.to_string(),
                resource_id: line.resource_id.clone(),
                supplier,
                supplier_key,
                is_replacement: false,
                parent_po_id: None,
                order_day: now_day,
                original_due_day,
                latest_eta_day: original_due_day,
                staging_deadline_day: staging_deadline_day.max(now_day + 1),
                unit_price,
                prepaid_total: line.subtotal,
                prepaid_remaining: line.subtotal,
                ordered_qty: line.order_qty,
                received_qty: Milli::ZERO,
                in_transit_qty: Milli::ZERO,
                pending_qty: line.order_qty,
                cancelled_qty: Milli::ZERO,
                refunded_qty: Milli::ZERO,
                refund_cash_paid: Milli::ZERO,
                receivable_balance: Milli::ZERO,
                status: MaterialOrderStatus::Open,
                route_temporarily_blocked: false,
                cancel_reason: None,
                in_transit_batches: Vec::new(),
                cancellation_processed: false,
            },
        );
    }
}

/// Lazy migration for legacy saves that have `ShipyardJobV2.materials_due` without PO records.
#[allow(dead_code)]
pub(in crate::v2) fn ensure_purchase_orders_for_job(w: &mut WorldV2, cid: &str, job_id: &str) {
    ensure_purchase_orders_for_job_with_cache(w, cid, job_id, None);
}

pub(in crate::v2) fn ensure_purchase_orders_for_job_with_cache(
    w: &mut WorldV2,
    cid: &str,
    job_id: &str,
    mut cache: Option<&mut DailySupplyCache>,
) {
    let (host_polity, hq_sys, keel_laid_day, job_staging_deadline_day, missing) = {
        let w_ro: &WorldV2 = &*w;
        let Some(corp) = w_ro.corps.get(cid) else {
            return;
        };
        let Some(job) = corp.shipyard_jobs.iter().find(|j| j.id == job_id) else {
            return;
        };
        if job.materials_due.is_empty() || job.spot_replacement {
            return;
        }
        let mut missing: Vec<(String, Milli, Milli, Option<Milli>)> = Vec::new();
        match cache.as_deref().map(|c| c.job_po_slice(job_id)) {
            Some(PoSlice::Indexed(Some(ids))) => {
                for (res, &due_qty) in &job.materials_due {
                    if due_qty <= Milli::ZERO {
                        continue;
                    }
                    let exists = ids.iter().any(|id| {
                        w_ro.ledger
                            .material_orders
                            .get(id)
                            .is_some_and(|po| po.job_id == job_id && po.resource_id == *res)
                    });
                    if !exists {
                        let ordered_qty = job
                            .materials_ordered
                            .get(res)
                            .copied()
                            .unwrap_or(due_qty)
                            .max(due_qty);
                        let prepaid_opt = job.materials_prepaid.get(res).copied();
                        missing.push((res.clone(), due_qty, ordered_qty, prepaid_opt));
                    }
                }
            }
            Some(PoSlice::Indexed(None)) => {
                for (res, &due_qty) in &job.materials_due {
                    if due_qty <= Milli::ZERO {
                        continue;
                    }
                    let ordered_qty = job
                        .materials_ordered
                        .get(res)
                        .copied()
                        .unwrap_or(due_qty)
                        .max(due_qty);
                    let prepaid_opt = job.materials_prepaid.get(res).copied();
                    missing.push((res.clone(), due_qty, ordered_qty, prepaid_opt));
                }
            }
            Some(PoSlice::FullScan) | None => {
                let existing_res: BTreeSet<&str> = w_ro
                    .ledger
                    .material_orders
                    .values()
                    .filter(|po| po.job_id == job_id)
                    .map(|po| po.resource_id.as_str())
                    .collect();
                for (res, &due_qty) in &job.materials_due {
                    if due_qty <= Milli::ZERO || existing_res.contains(res.as_str()) {
                        continue;
                    }
                    let ordered_qty = job
                        .materials_ordered
                        .get(res)
                        .copied()
                        .unwrap_or(due_qty)
                        .max(due_qty);
                    let prepaid_opt = job.materials_prepaid.get(res).copied();
                    missing.push((res.clone(), due_qty, ordered_qty, prepaid_opt));
                }
            }
        }
        if missing.is_empty() {
            return;
        }
        (
            corp.host_polity_id.clone(),
            corp.hq_system_id.clone(),
            job.keel_laid_day,
            job.staging_deadline_day,
            missing,
        )
    };
    let cfg = SupplyDailyCfg::from_world(w);
    let staging_deadline_day = if job_staging_deadline_day > 0 {
        job_staging_deadline_day
    } else {
        keel_laid_day + cfg.legacy_staging_horizon_months * DAYS_PER_MONTH_V2
    };
    for (res, due_qty, ordered_qty, prepaid_opt) in missing {
        let received_qty = (ordered_qty - due_qty).max(Milli::ZERO);
        let prepaid_total = prepaid_opt.unwrap_or_else(|| {
            market::mul_milli(ordered_qty, market::domestic_price(w, &host_polity, &res))
        });
        let unit_price = if ordered_qty.raw() > 0 && prepaid_total.raw() > 0 {
            div_floor_milli(prepaid_total, ordered_qty).max(Milli(1))
        } else {
            market::domestic_price(w, &host_polity, &res).max(Milli(1))
        };
        let prepaid_remaining = prorate_prepaid(prepaid_total, due_qty, ordered_qty, unit_price);
        let (supplier, hops) =
            choose_primary_domestic_supplier(w, cache.as_deref_mut(), &host_polity, &hq_sys, &res);
        let supplier_key = supplier.key();
        let original_due_day =
            keel_laid_day + cfg.base_lead_days + u64::from(hops) * cfg.days_per_hop;
        let po_id = w.ids.alloc("mpo");
        w.ledger.insert_material_order(
            po_id.clone(),
            MaterialPurchaseOrder {
                id: po_id.clone(),
                job_id: job_id.to_string(),
                corp_id: cid.to_string(),
                resource_id: res,
                supplier,
                supplier_key,
                is_replacement: false,
                parent_po_id: None,
                order_day: keel_laid_day,
                original_due_day,
                latest_eta_day: original_due_day.max(w.clock.day),
                staging_deadline_day,
                unit_price,
                prepaid_total,
                prepaid_remaining,
                ordered_qty,
                received_qty,
                in_transit_qty: Milli::ZERO,
                pending_qty: due_qty,
                cancelled_qty: Milli::ZERO,
                refunded_qty: Milli::ZERO,
                refund_cash_paid: Milli::ZERO,
                receivable_balance: Milli::ZERO,
                status: if w.clock.day >= original_due_day {
                    MaterialOrderStatus::OverduePriority
                } else {
                    MaterialOrderStatus::Open
                },
                route_temporarily_blocked: false,
                cancel_reason: None,
                in_transit_batches: Vec::new(),
                cancellation_processed: false,
            },
        );
        if let Some(c) = cache.as_deref_mut() {
            c.record_new_po(cid, job_id, &po_id, true);
        }
    }
}

/// Apply received physical quantity strictly to the linked job's `materials_due` (or fallback
/// warehouse stock if the job was already cancelled while the batch was in transit).
fn credit_received_to_job(
    w: &mut WorldV2,
    cid: &str,
    job_id: &str,
    res: &str,
    qty: Milli,
    unit_price: Milli,
    fallback_owner: Option<OwnerId>,
    fallback_loc: Option<LocationId>,
) -> Result<(), CoreError> {
    if qty <= Milli::ZERO {
        return Ok(());
    }
    if let Some(corp) = w.corps.get_mut(cid) {
        if let Some(job) = corp.shipyard_jobs.iter_mut().find(|j| j.id == job_id) {
            if let Some(due) = job.materials_due.get_mut(res) {
                if qty >= *due {
                    let excess = qty - *due;
                    job.materials_due.remove(res);
                    if excess > Milli::ZERO {
                        let hq = LocationId::System(corp.hq_system_id.clone());
                        w.assets.add_costed_stock(
                            OwnerId::Corp(cid.to_string()),
                            hq,
                            ItemKey::resource(res),
                            None,
                            excess,
                            market::mul_milli(excess, unit_price),
                        )?;
                    }
                } else {
                    *due -= qty;
                }
            }
            return Ok(());
        }
    }
    // Job already cancelled/removed while goods were in transit: conserve physical goods in warehouse!
    let owner = fallback_owner.unwrap_or_else(|| OwnerId::Corp(cid.to_string()));
    let loc = fallback_loc.unwrap_or_else(|| {
        let sys = w
            .corps
            .get(cid)
            .map(|c| c.hq_system_id.clone())
            .unwrap_or_default();
        LocationId::System(sys)
    });
    if !matches!(&loc, LocationId::System(s) if s.is_empty()) {
        w.assets.add_costed_stock(
            owner,
            loc,
            ItemKey::resource(res),
            None,
            qty,
            market::mul_milli(qty, unit_price),
        )?;
    }
    Ok(())
}

fn refresh_po_status(po: &mut MaterialPurchaseOrder, now_day: u64) {
    if po.pending_qty <= Milli::ZERO && po.in_transit_qty <= Milli::ZERO {
        if po.cancelled_qty <= Milli::ZERO {
            po.status = MaterialOrderStatus::Fulfilled;
        } else if po.received_qty > Milli::ZERO {
            po.status = MaterialOrderStatus::PartiallyCancelled;
        } else {
            po.status = MaterialOrderStatus::Cancelled;
        }
    } else if po.cancellation_processed {
        po.status = if po.received_qty > Milli::ZERO || po.in_transit_qty > Milli::ZERO {
            MaterialOrderStatus::PartiallyCancelled
        } else {
            MaterialOrderStatus::Cancelled
        };
    } else if po.pending_qty > Milli::ZERO && now_day >= po.original_due_day {
        po.status = MaterialOrderStatus::OverduePriority;
    } else {
        po.status = MaterialOrderStatus::Open;
    }
}

/// Idempotent delivery confirmation for a specific in-transit batch.
/// Late duplicate arrival notices return `Ok(Milli::ZERO)` with zero mutation!
pub fn confirm_transit_batch_delivered(
    w: &mut WorldV2,
    po_id: &str,
    batch_id: &str,
    notice_id: Option<&str>,
) -> Result<Milli, CoreError> {
    let Some(po) = w.ledger.material_orders.get_mut(po_id) else {
        return Ok(Milli::ZERO);
    };
    let Some(batch) = po
        .in_transit_batches
        .iter_mut()
        .find(|b| b.batch_id == batch_id)
    else {
        return Ok(Milli::ZERO);
    };
    if matches!(
        batch.status,
        TransitBatchStatus::Delivered | TransitBatchStatus::LostOrAborted
    ) {
        return Ok(Milli::ZERO);
    }
    let qty = batch.qty;
    let unit_price = batch.unit_price;
    let cid = po.corp_id.clone();
    let job_id = po.job_id.clone();
    let res = po.resource_id.clone();
    let fb_owner = batch.fallback_owner.clone();
    let fb_loc = batch.fallback_location.clone();

    batch.status = TransitBatchStatus::Delivered;
    batch.settled_notice_id = notice_id.map(str::to_owned);
    po.in_transit_qty = (po.in_transit_qty - qty).max(Milli::ZERO);
    po.received_qty += qty;
    let now_day = w.clock.day;
    refresh_po_status(po, now_day);

    credit_received_to_job(w, &cid, &job_id, &res, qty, unit_price, fb_owner, fb_loc)?;
    Ok(qty)
}

/// Idempotent loss/abort confirmation for a specific in-transit batch.
/// Releases `in_transit_qty` so auto-replacement can cover the newly exposed gap.
pub fn confirm_transit_batch_lost(
    w: &mut WorldV2,
    po_id: &str,
    batch_id: &str,
    notice_id: Option<&str>,
    reason: &str,
) -> Result<Milli, CoreError> {
    let Some(po) = w.ledger.material_orders.get_mut(po_id) else {
        return Ok(Milli::ZERO);
    };
    let Some(batch) = po
        .in_transit_batches
        .iter_mut()
        .find(|b| b.batch_id == batch_id)
    else {
        return Ok(Milli::ZERO);
    };
    if matches!(
        batch.status,
        TransitBatchStatus::Delivered | TransitBatchStatus::LostOrAborted
    ) {
        return Ok(Milli::ZERO);
    }
    let qty = batch.qty;
    batch.status = TransitBatchStatus::LostOrAborted;
    batch.settled_notice_id = notice_id.map(str::to_owned);
    po.in_transit_qty = (po.in_transit_qty - qty).max(Milli::ZERO);
    po.cancelled_qty += qty;
    if po.cancel_reason.is_none() {
        po.cancel_reason = Some(reason.to_string());
    }
    let now_day = w.clock.day;
    refresh_po_status(po, now_day);
    Ok(qty)
}

/// Step all active in-transit batches for `cid_filter` (or all corps if `None`).
#[allow(dead_code)]
pub(in crate::v2) fn step_in_transit_batches(
    w: &mut WorldV2,
    cid_filter: Option<&str>,
    notes: &mut Vec<String>,
) -> Result<(), CoreError> {
    step_in_transit_batches_with_cache(w, cid_filter, None, notes)
}

pub(in crate::v2) fn step_in_transit_batches_with_cache(
    w: &mut WorldV2,
    cid_filter: Option<&str>,
    mut cache: Option<&mut DailySupplyCache>,
    notes: &mut Vec<String>,
) -> Result<(), CoreError> {
    let now_day = w.clock.day;
    let push_po_batches = |po: &MaterialPurchaseOrder,
                           out: &mut Vec<(String, String, String, String, String)>| {
        for b in &po.in_transit_batches {
            if matches!(
                b.status,
                TransitBatchStatus::InTransit | TransitBatchStatus::DelayedBlockade
            ) {
                out.push((
                    po.id.clone(),
                    b.batch_id.clone(),
                    po.corp_id.clone(),
                    b.origin_system_id.clone(),
                    b.dest_system_id.clone(),
                ));
            }
        }
    };
    let mut targets: Vec<(String, String, String, String, String)> = Vec::new();
    match cache.as_deref().filter(|c| c.po_index_built) {
        Some(c) => match cid_filter {
            Some(cid) => {
                if let Some(ids) = c.active_pos_by_corp.get(cid) {
                    for id in ids {
                        if let Some(po) = w.ledger.material_orders.get(id) {
                            if po.corp_id == cid {
                                push_po_batches(po, &mut targets);
                            }
                        }
                    }
                }
            }
            None => {
                let mut all_ids: Vec<&str> = c
                    .active_pos_by_corp
                    .values()
                    .flat_map(|s| s.iter().map(String::as_str))
                    .collect();
                all_ids.sort_unstable();
                all_ids.dedup();
                for id in all_ids {
                    if let Some(po) = w.ledger.material_orders.get(id) {
                        push_po_batches(po, &mut targets);
                    }
                }
            }
        },
        None => {
            for po in w.ledger.material_orders.values() {
                if cid_filter.is_none_or(|c| po.corp_id == c) {
                    push_po_batches(po, &mut targets);
                }
            }
        }
    }
    if targets.is_empty() {
        return Ok(());
    }

    for (po_id, batch_id, cid, origin_sys, dest_sys) in targets {
        let host_polity = w
            .corps
            .get(&cid)
            .map(|c| c.host_polity_id.clone())
            .unwrap_or_default();
        let st = if host_polity.is_empty() {
            RouteState::PermanentlySevered
        } else {
            route_state_opt(w, cache.as_deref_mut(), &host_polity, &origin_sys, &dest_sys)
        };
        let should_deliver = {
            let Some(po) = w.ledger.material_orders.get_mut(&po_id) else {
                continue;
            };
            let Some(batch) = po
                .in_transit_batches
                .iter_mut()
                .find(|b| b.batch_id == batch_id)
            else {
                continue;
            };
            match st {
                RouteState::Open { .. } => {
                    batch.status = TransitBatchStatus::InTransit;
                    now_day >= batch.latest_eta_day
                }
                RouteState::TemporarilyBlocked => {
                    batch.status = TransitBatchStatus::DelayedBlockade;
                    batch.latest_eta_day = batch.latest_eta_day.max(now_day + 1);
                    false
                }
                RouteState::PermanentlySevered => {
                    // Keep in-transit tracking until explicitly confirmed lost or aborted
                    // (or destination occupied prevents arrival).
                    batch.status = TransitBatchStatus::DelayedBlockade;
                    batch.latest_eta_day = batch.latest_eta_day.max(now_day + 1);
                    false
                }
            }
        };
        if should_deliver {
            let qty = confirm_transit_batch_delivered(w, &po_id, &batch_id, Some("auto_arrival"))?;
            if qty > Milli::ZERO {
                if let Some(po) = w.ledger.material_orders.get(&po_id) {
                    notes.push(format!(
                        "在途批次 {} 到港：工单 {} 签收 {} {}",
                        batch_id,
                        po.job_id,
                        po.resource_id,
                        fmt_milli_3dp(qty)
                    ));
                }
            }
        }
    }
    Ok(())
}

/// Fill a single DomesticFirm supplier directly for a PO, updating inventory, cash,
/// freight, and sales telemetry (daily `pending_sales` vs Phase 3 direct `record`).
#[allow(clippy::too_many_arguments)]
fn fill_from_domestic_firm(
    w: &mut WorldV2,
    polity_id: &str,
    planet_id: &str,
    firm_id: &str,
    res: &str,
    req_qty: Milli,
    hops: u32,
    payers: &[(AccountId, bool)],
    in_phase3: bool,
    freight_cap: Option<Milli>,
    record: &mut dyn FnMut(&str, Milli, &corporate_market::FillSummary),
) -> Result<(Milli, Milli), CoreError> {
    if req_qty <= Milli::ZERO {
        return Ok((Milli::ZERO, Milli::ZERO));
    }
    let Some(sector) = crate::v2::corporate_market::sector_for_commodity_with_bundle(
        w.data(),
        w.try_luts(),
        res,
    ) else {
        return Ok((Milli::ZERO, Milli::ZERO));
    };
    let (have, unit_cost, markup_bp, suspended) = match w
        .galaxy
        .planets
        .get(planet_id)
        .and_then(|p| p.dev.firms.get(&sector))
        .filter(|f| f.id == firm_id)
    {
        Some(f) => (
            f.output_inventory.get(res).copied().unwrap_or_default(),
            f.inventory_unit_cost
                .get(res)
                .copied()
                .unwrap_or_else(|| market::domestic_price(w, polity_id, res)),
            f.markup_bp,
            f.suspended,
        ),
        None => return Ok((Milli::ZERO, Milli::ZERO)),
    };
    if suspended || have <= Milli::ZERO {
        return Ok((Milli::ZERO, Milli::ZERO));
    }
    let mut cap_qty = req_qty.min(have);
    if hops > 0 {
        let free_f = match freight_cap {
            Some(cap) => mobilization::free_with_cap(w, polity_id, cap),
            None => mobilization::free(w, polity_id),
        };
        cap_qty = cap_qty.min(free_f);
    }
    if cap_qty <= Milli::ZERO {
        return Ok((Milli::ZERO, Milli::ZERO));
    }

    let cfg = SupplyDailyCfg::from_world(w);
    let dom_p = market::domestic_price(w, polity_id, res).max(Milli(1));
    let goods_unit = unit_cost
        .mul_bp(10_000 + i64::from(markup_bp))
        .max(Milli(1))
        .min(dom_p.mul_bp(cfg.domestic_firm_price_cap_bp));
    let freight_unit = if hops > 0 {
        market::route_cost(w, polity_id, hops)
    } else {
        Milli::ZERO
    };
    let landed_unit = (goods_unit + freight_unit).max(Milli(1));

    let mut total_filled = Milli::ZERO;
    let mut total_spent = Milli::ZERO;
    let mut bill_spent = Milli::ZERO;
    let seller_acc = AccountId::DomesticFirm(firm_id.to_string());
    let hauler_acc = haulers::account(polity_id);

    for (idx, (payer, _allow_buf)) in payers.iter().enumerate() {
        let rem = cap_qty - total_filled;
        if rem <= Milli::ZERO {
            break;
        }
        let budget = w.ledger.balance(payer);
        if budget <= Milli::ZERO {
            continue;
        }
        let max_q = div_floor_milli(budget, landed_unit).min(rem);
        if max_q <= Milli::ZERO {
            continue;
        }
        let goods_amt = market::mul_milli(max_q, goods_unit);
        let freight_amt = market::mul_milli(max_q, freight_unit);
        let mut postings = Vec::new();
        if goods_amt > Milli::ZERO {
            postings.push(Posting {
                from: payer.clone(),
                to: seller_acc.clone(),
                amount: goods_amt,
                reason: format!("预付原料采购货款 {res}"),
                external_kind: None,
            });
        }
        if freight_amt > Milli::ZERO {
            postings.push(Posting {
                from: payer.clone(),
                to: hauler_acc.clone(),
                amount: freight_amt,
                reason: format!("预付原料采购运费 {res}"),
                external_kind: None,
            });
        }
        if !postings.is_empty() {
            w.ledger.commit_batch(postings)?;
        }
        total_filled += max_q;
        total_spent += goods_amt + freight_amt;
        if idx == 0 {
            bill_spent += goods_amt + freight_amt;
        }
    }

    if total_filled <= Milli::ZERO {
        return Ok((Milli::ZERO, Milli::ZERO));
    }

    let cogs = market::mul_milli(total_filled, unit_cost);
    let goods_rev = market::mul_milli(total_filled, goods_unit);
    if let Some(firm) = w
        .galaxy
        .planets
        .get_mut(planet_id)
        .and_then(|p| p.dev.firms.get_mut(&sector))
    {
        let left = (firm.output_inventory.get(res).copied().unwrap_or_default() - total_filled)
            .max(Milli::ZERO);
        if left > Milli::ZERO {
            firm.output_inventory.insert(res.to_string(), left);
        } else {
            firm.output_inventory.remove(res);
        }
        firm.cash = w.ledger.balance(&seller_acc);
        if in_phase3 {
            firm.last_sales_volume += total_filled;
            firm.last_revenue += goods_rev;
            firm.last_input_cost += cogs;
        } else {
            let sale = w
                .ledger
                .mobilization
                .entry(polity_id.to_string())
                .or_default()
                .pending_sales
                .entry(firm.id.clone())
                .or_default();
            sale.0 += total_filled;
            sale.1 += goods_rev;
            sale.2 += cogs;
        }
    }

    if in_phase3 {
        let fill_summary = corporate_market::FillSummary {
            qty_filled: total_filled,
            total_spent,
            barrier_paid: Milli::ZERO,
            weighted_unit_price: goods_unit,
        };
        record(res, req_qty, &fill_summary);
    } else if let Some(m) = w.markets.domestic.get_mut(polity_id) {
        *m.monthly_demand.entry(res.to_string()).or_default() += total_filled;
    }
    Ok((total_filled, bill_spent))
}

/// Fill from domestic capital `OwnerId::Market(polity_id)` directly.
#[allow(clippy::too_many_arguments)]
fn fill_from_domestic_market(
    w: &mut WorldV2,
    polity_id: &str,
    res: &str,
    req_qty: Milli,
    hops: u32,
    payers: &[(AccountId, bool)],
    in_phase3: bool,
    freight_cap: Option<Milli>,
    record: &mut dyn FnMut(&str, Milli, &corporate_market::FillSummary),
) -> Result<(Milli, Milli), CoreError> {
    if req_qty <= Milli::ZERO {
        return Ok((Milli::ZERO, Milli::ZERO));
    }
    let Some(cap_sys) = w.polities.get(polity_id).map(|p| p.capital_system_id.clone()) else {
        return Ok((Milli::ZERO, Milli::ZERO));
    };
    let mkt_owner = OwnerId::Market(polity_id.to_string());
    let cap_loc = LocationId::System(cap_sys);
    let key = ItemKey::resource(res);
    let have = w.assets.stock(&mkt_owner, &cap_loc, &key, None);
    if have <= Milli::ZERO {
        return Ok((Milli::ZERO, Milli::ZERO));
    }
    let mut cap_qty = req_qty.min(have);
    if hops > 0 {
        let free_f = match freight_cap {
            Some(cap) => mobilization::free_with_cap(w, polity_id, cap),
            None => mobilization::free(w, polity_id),
        };
        cap_qty = cap_qty.min(free_f);
    }
    if cap_qty <= Milli::ZERO {
        return Ok((Milli::ZERO, Milli::ZERO));
    }

    let goods_unit = market::domestic_price(w, polity_id, res).max(Milli(1));
    let freight_unit = if hops > 0 {
        market::route_cost(w, polity_id, hops)
    } else {
        Milli::ZERO
    };
    let landed_unit = (goods_unit + freight_unit).max(Milli(1));
    let hh_acc = AccountId::Households(polity_id.to_string());
    let hauler_acc = haulers::account(polity_id);

    let mut total_filled = Milli::ZERO;
    let mut total_spent = Milli::ZERO;
    let mut bill_spent = Milli::ZERO;

    for (idx, (payer, allow_buf)) in payers.iter().enumerate() {
        if !*allow_buf && idx > 0 {
            // DomesticCorpPool may still subsidise market inventory if bill ran low.
        }
        let rem = cap_qty - total_filled;
        if rem <= Milli::ZERO {
            break;
        }
        let budget = w.ledger.balance(payer);
        if budget <= Milli::ZERO {
            continue;
        }
        let max_q = div_floor_milli(budget, landed_unit).min(rem);
        if max_q <= Milli::ZERO {
            continue;
        }
        let goods_amt = market::mul_milli(max_q, goods_unit);
        let freight_amt = market::mul_milli(max_q, freight_unit);
        let mut postings = Vec::new();
        if goods_amt > Milli::ZERO {
            postings.push(Posting {
                from: payer.clone(),
                to: hh_acc.clone(),
                amount: goods_amt,
                reason: format!("预付原料国内现货货款 {res}"),
                external_kind: None,
            });
        }
        if freight_amt > Milli::ZERO {
            postings.push(Posting {
                from: payer.clone(),
                to: hauler_acc.clone(),
                amount: freight_amt,
                reason: format!("预付原料国内现货运费 {res}"),
                external_kind: None,
            });
        }
        if !postings.is_empty() {
            w.ledger.commit_batch(postings)?;
        }
        total_filled += max_q;
        total_spent += goods_amt + freight_amt;
        if idx == 0 {
            bill_spent += goods_amt + freight_amt;
        }
    }

    if total_filled <= Milli::ZERO {
        return Ok((Milli::ZERO, Milli::ZERO));
    }
    w.assets
        .remove_stock(&mkt_owner, &cap_loc, &key, None, total_filled)?;
    if in_phase3 {
        let fill_summary = corporate_market::FillSummary {
            qty_filled: total_filled,
            total_spent,
            barrier_paid: Milli::ZERO,
            weighted_unit_price: goods_unit,
        };
        record(res, req_qty, &fill_summary);
    } else if let Some(m) = w.markets.domestic.get_mut(polity_id) {
        *m.monthly_demand.entry(res.to_string()).or_default() += total_filled;
    }
    Ok((total_filled, bill_spent))
}

/// Deterministic overdue-first priority queue delivery for all open/overdue POs in `polity_id`.
/// - Overdue deliverable remainders (`original_due_day <= now_day`) are served BEFORE new orders,
///   sorted strictly by `(overdue_tier, original_due_day, order_day, po_id)`.
/// - Temporarily blocked routes retain their exact queue rank without blocking deliverable orders.
/// - Partial deliveries leave the remaining `pending_qty` at its original rank.
#[allow(dead_code)]
pub(in crate::v2) fn deliver_priority_queue(
    w: &mut WorldV2,
    polity_id: &str,
    cid_filter: Option<&str>,
    in_phase3: bool,
    record: &mut dyn FnMut(&str, Milli, &corporate_market::FillSummary),
    notes: &mut Vec<String>,
) -> Result<(), CoreError> {
    deliver_priority_queue_with_cache(w, polity_id, cid_filter, in_phase3, None, record, notes)
}

#[allow(clippy::too_many_arguments)]
pub(in crate::v2) fn deliver_priority_queue_with_cache(
    w: &mut WorldV2,
    polity_id: &str,
    cid_filter: Option<&str>,
    in_phase3: bool,
    mut cache: Option<&mut DailySupplyCache>,
    record: &mut dyn FnMut(&str, Milli, &corporate_market::FillSummary),
    notes: &mut Vec<String>,
) -> Result<(), CoreError> {
    let cfg = SupplyDailyCfg::from_world(w);
    let now_day = w.clock.day;

    // 1. Collect active POs linked to live shipyard jobs in this polity.
    let po_matches = |po: &MaterialPurchaseOrder| {
        po.pending_qty > Milli::ZERO
            && !po.cancellation_processed
            && cid_filter.is_none_or(|c| po.corp_id == c)
            && w.corps.get(&po.corp_id).is_some_and(|c| {
                c.host_polity_id == polity_id
                    && c.shipyard_jobs.iter().any(|j| j.id == po.job_id)
            })
    };
    let active_ids: Vec<String> = match cache.as_deref().filter(|c| c.po_index_built) {
        Some(c) => match cid_filter {
            Some(cid) => match c.active_pos_by_corp.get(cid) {
                Some(ids) => ids
                    .iter()
                    .filter(|id| {
                        w.ledger
                            .material_orders
                            .get(*id)
                            .is_some_and(&po_matches)
                    })
                    .cloned()
                    .collect(),
                None => return Ok(()),
            },
            None => {
                let mut ids: Vec<String> = c
                    .active_pos_by_corp
                    .values()
                    .flat_map(|s| s.iter())
                    .filter(|id| {
                        w.ledger
                            .material_orders
                            .get(*id)
                            .is_some_and(&po_matches)
                    })
                    .cloned()
                    .collect();
                ids.sort();
                ids.dedup();
                ids
            }
        },
        None => w
            .ledger
            .material_orders
            .values()
            .filter(|po| po_matches(po))
            .map(|po| po.id.clone())
            .collect(),
    };
    if active_ids.is_empty() {
        return Ok(());
    }

    // Update overdue status & latest ETA without ever resetting `original_due_day`.
    for po_id in &active_ids {
        let Some(po) = w.ledger.material_orders.get_mut(po_id) else {
            continue;
        };
        if now_day >= po.original_due_day {
            if po.status != MaterialOrderStatus::OverduePriority {
                po.status = MaterialOrderStatus::OverduePriority;
                notes.push(format!(
                    "采购单 {}（工单 {} · {}）余料延期，进入优先供货队列（原定第 {} 天）",
                    po.id, po.job_id, po.resource_id, po.original_due_day
                ));
            }
            // Extend latest ETA while preserving original_due_day and NEVER extending ship deadline.
            if po.latest_eta_day < now_day {
                let next_eta = (now_day + cfg.overdue_eta_ext_days).min(po.staging_deadline_day);
                po.latest_eta_day = po.latest_eta_day.max(next_eta);
            }
        }
    }

    // 2. Group by (supplier_key, resource_id) and sort strictly by (overdue, original_due_day, order_day, id).
    let mut groups: BTreeMap<(String, String), Vec<String>> = BTreeMap::new();
    for po_id in &active_ids {
        if let Some(po) = w.ledger.material_orders.get(po_id) {
            groups
                .entry((po.supplier_key.clone(), po.resource_id.clone()))
                .or_default()
                .push(po_id.clone());
        }
    }

    let mut route_cache: BTreeMap<(String, String, String), RouteState> = BTreeMap::new();
    for ((_, res), mut po_ids) in groups {
        po_ids.sort_by(|a, b| {
            let pa = &w.ledger.material_orders[a];
            let pb = &w.ledger.material_orders[b];
            let ka = (
                if pa.original_due_day <= now_day { 0u8 } else { 1u8 },
                pa.original_due_day,
                pa.order_day,
                &pa.id,
            );
            let kb = (
                if pb.original_due_day <= now_day { 0u8 } else { 1u8 },
                pb.original_due_day,
                pb.order_day,
                &pb.id,
            );
            ka.cmp(&kb)
        });

        for po_id in po_ids {
            let (cid, job_id, supplier, supplier_key, pending, is_replacement, unit_price) = {
                let Some(po) = w.ledger.material_orders.get(&po_id) else {
                    continue;
                };
                if po.pending_qty <= Milli::ZERO || po.cancellation_processed {
                    continue;
                }
                (
                    po.corp_id.clone(),
                    po.job_id.clone(),
                    po.supplier.clone(),
                    po.supplier_key.clone(),
                    po.pending_qty,
                    po.is_replacement,
                    po.unit_price,
                )
            };
            let hq_sys = w.corps[&cid].hq_system_id.clone();
            let cache_k = (hq_sys.clone(), supplier_key, res.clone());
            let st = match route_cache.get(&cache_k).copied() {
                Some(cached) => cached,
                None => {
                    let (computed, _) = supplier_route_state_opt(
                        w,
                        cache.as_deref_mut(),
                        polity_id,
                        &hq_sys,
                        &supplier,
                        &res,
                    );
                    route_cache.insert(cache_k, computed);
                    computed
                }
            };
            match st {
                RouteState::TemporarilyBlocked => {
                    // Retain exact queue rank; do NOT block subsequent deliverable orders!
                    if let Some(po) = w.ledger.material_orders.get_mut(&po_id) {
                        po.route_temporarily_blocked = true;
                        po.latest_eta_day = po.latest_eta_day.max(now_day + 1);
                    }
                    continue;
                }
                RouteState::PermanentlySevered => {
                    continue;
                }
                RouteState::Open { hops } => {
                    if let Some(po) = w.ledger.material_orders.get_mut(&po_id) {
                        po.route_temporarily_blocked = false;
                    }
                    let bill = account(&job_id);
                    if !is_replacement && !w.ledger.balances.contains_key(&bill) {
                        continue;
                    }
                    let payers = if is_replacement {
                        vec![(AccountId::Corp(cid.clone()), true)]
                    } else {
                        vec![
                            (bill, true),
                            (AccountId::DomesticCorpPool(polity_id.to_string()), false),
                        ]
                    };
                    let pol_freight_cap = if hops > 0 {
                        cache.as_deref_mut().map(|c| c.freight_capacity(w, polity_id))
                    } else {
                        None
                    };
                    let (got, bill_spent) = match &supplier {
                        MaterialSupplierKind::DomesticFirm { planet_id, firm_id } => {
                            fill_from_domestic_firm(
                                w,
                                polity_id,
                                planet_id,
                                firm_id,
                                &res,
                                pending,
                                hops,
                                &payers,
                                in_phase3,
                                pol_freight_cap,
                                record,
                            )?
                        }
                        MaterialSupplierKind::DomesticMarket { polity_id: mp } => {
                            let mp_cap = if hops > 0 {
                                if mp.as_str() == polity_id {
                                    pol_freight_cap
                                } else {
                                    cache.as_deref_mut().map(|c| c.freight_capacity(w, mp))
                                }
                            } else {
                                None
                            };
                            fill_from_domestic_market(
                                w, mp, &res, pending, hops, &payers, in_phase3, mp_cap, record,
                            )?
                        }
                        MaterialSupplierKind::ForeignPartner { .. } => (Milli::ZERO, Milli::ZERO),
                    };
                    if got > Milli::ZERO {
                        apply_po_shipment(
                            w,
                            &po_id,
                            &cid,
                            &job_id,
                            &res,
                            &supplier,
                            &hq_sys,
                            got,
                            bill_spent,
                            unit_price,
                            hops,
                            pol_freight_cap,
                        )?;
                    }
                }
            }
        }
    }

    // 3. Pass 2 (Domestic market pool fallback for original locked-price POs whose assigned
    // domestic firm is operational & unblocked, sorted globally in strict overdue-first order!).
    let mut market_fallback_ids: Vec<String> = active_ids
        .into_iter()
        .filter(|id| {
            w.ledger.material_orders.get(id).is_some_and(|po| {
                !po.is_replacement
                    && !po.cancellation_processed
                    && po.pending_qty > Milli::ZERO
                    && !po.route_temporarily_blocked
                    && matches!(po.supplier, MaterialSupplierKind::DomesticFirm { .. })
            })
        })
        .collect();
    market_fallback_ids.sort_by(|a, b| {
        let pa = &w.ledger.material_orders[a];
        let pb = &w.ledger.material_orders[b];
        let ka = (
            if pa.original_due_day <= now_day { 0u8 } else { 1u8 },
            pa.original_due_day,
            pa.order_day,
            &pa.id,
        );
        let kb = (
            if pb.original_due_day <= now_day { 0u8 } else { 1u8 },
            pb.original_due_day,
            pb.order_day,
            &pb.id,
        );
        ka.cmp(&kb)
    });

    for po_id in market_fallback_ids {
        let (cid, job_id, res, supplier, pending, unit_price) = {
            let Some(po) = w.ledger.material_orders.get(&po_id) else {
                continue;
            };
            if po.pending_qty <= Milli::ZERO || po.cancellation_processed {
                continue;
            }
            (
                po.corp_id.clone(),
                po.job_id.clone(),
                po.resource_id.clone(),
                po.supplier.clone(),
                po.pending_qty,
                po.unit_price,
            )
        };
        let hq_sys = w.corps[&cid].hq_system_id.clone();
        // Only use domestic pool/multi-planet backup if the assigned firm itself is healthy (NOT halted/severed!)
        let (st, _) = supplier_route_state_opt(
            w,
            cache.as_deref_mut(),
            polity_id,
            &hq_sys,
            &supplier,
            &res,
        );
        if !matches!(st, RouteState::Open { .. }) {
            continue;
        }
        let bill = account(&job_id);
        if !w.ledger.balances.contains_key(&bill) {
            continue;
        }
        let payers = vec![
            (bill, true),
            (AccountId::DomesticCorpPool(polity_id.to_string()), false),
        ];
        let mut remaining = pending;
        // 3a. Capital domestic market pool
        if let Some(cap_sys) = w.polities.get(polity_id).map(|p| p.capital_system_id.clone()) {
            if let RouteState::Open { hops } =
                route_state_opt(w, cache.as_deref_mut(), polity_id, &cap_sys, &hq_sys)
            {
                let pol_freight_cap = if hops > 0 {
                    cache.as_deref_mut().map(|c| c.freight_capacity(w, polity_id))
                } else {
                    None
                };
                let (got, bill_spent) = fill_from_domestic_market(
                    w,
                    polity_id,
                    &res,
                    remaining,
                    hops,
                    &payers,
                    in_phase3,
                    pol_freight_cap,
                    record,
                )?;
                if got > Milli::ZERO {
                    let mkt_supplier = MaterialSupplierKind::DomesticMarket {
                        polity_id: polity_id.to_string(),
                    };
                    apply_po_shipment(
                        w,
                        &po_id,
                        &cid,
                        &job_id,
                        &res,
                        &mkt_supplier,
                        &hq_sys,
                        got,
                        bill_spent,
                        unit_price,
                        hops,
                        pol_freight_cap,
                    )?;
                    remaining = (remaining - got).max(Milli::ZERO);
                }
            }
        }
        // 3b. Other operational domestic firms in the same polity (nearest hops first)
        if remaining > Milli::ZERO {
            if let Some(sector) =
                corporate_market::sector_for_commodity_with_bundle(w.data(), w.try_luts(), &res)
            {
                let mut alt_firms: Vec<(u32, String, String)> = Vec::new();
                let op_pls = cache
                    .as_deref_mut()
                    .map(|c| c.op_planets_for_polity(w, polity_id));
                let sup_key = supplier.key();
                let planets_iter = match &op_pls {
                    Some(Some(ids)) => PlanetIter::Indexed {
                        planets: &w.galaxy.planets,
                        ids: ids.iter(),
                    },
                    Some(None) => PlanetIter::Indexed {
                        planets: &w.galaxy.planets,
                        ids: (&[] as &[PlanetId]).iter(),
                    },
                    None => PlanetIter::All(w.galaxy.planets.values()),
                };
                for p in planets_iter {
                    if p.owner_polity.as_deref() != Some(polity_id)
                        || p.stage != ColonizationStage::Operational
                    {
                        continue;
                    }
                    let Some(f) = p.dev.firms.get(&sector) else {
                        continue;
                    };
                    if f.suspended
                        || f.output_inventory.get(&res).copied().unwrap_or_default() <= Milli::ZERO
                    {
                        continue;
                    }
                    let k = MaterialSupplierKind::DomesticFirm {
                        planet_id: p.id.clone(),
                        firm_id: f.id.clone(),
                    }
                    .key();
                    if k == sup_key {
                        continue;
                    }
                    let RouteState::Open { hops } =
                        route_state_opt(w, cache.as_deref_mut(), polity_id, &p.system_id, &hq_sys)
                    else {
                        continue;
                    };
                    alt_firms.push((hops, p.id.clone(), f.id.clone()));
                }
                alt_firms.sort();
                for (hops, pid, fid) in alt_firms {
                    if remaining <= Milli::ZERO {
                        break;
                    }
                    let pol_freight_cap = if hops > 0 {
                        cache.as_deref_mut().map(|c| c.freight_capacity(w, polity_id))
                    } else {
                        None
                    };
                    let (got, bill_spent) = fill_from_domestic_firm(
                        w,
                        polity_id,
                        &pid,
                        &fid,
                        &res,
                        remaining,
                        hops,
                        &payers,
                        in_phase3,
                        pol_freight_cap,
                        record,
                    )?;
                    if got > Milli::ZERO {
                        let alt_sup = MaterialSupplierKind::DomesticFirm {
                            planet_id: pid,
                            firm_id: fid,
                        };
                        apply_po_shipment(
                            w,
                            &po_id,
                            &cid,
                            &job_id,
                            &res,
                            &alt_sup,
                            &hq_sys,
                            got,
                            bill_spent,
                            unit_price,
                            hops,
                            pol_freight_cap,
                        )?;
                        remaining = (remaining - got).max(Milli::ZERO);
                    }
                }
            }
        }
    }

    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn apply_po_shipment(
    w: &mut WorldV2,
    po_id: &str,
    cid: &str,
    job_id: &str,
    res: &str,
    supplier: &MaterialSupplierKind,
    hq_sys: &str,
    qty: Milli,
    bill_spent: Milli,
    unit_price: Milli,
    hops: u32,
    freight_cap: Option<Milli>,
) -> Result<(), CoreError> {
    let cfg = SupplyDailyCfg::from_world(w);
    let now_day = w.clock.day;
    let host_polity = w.corps[cid].host_polity_id.clone();
    if hops == 0 {
        if let Some(po) = w.ledger.material_orders.get_mut(po_id) {
            po.pending_qty = (po.pending_qty - qty).max(Milli::ZERO);
            po.received_qty += qty;
            po.prepaid_remaining = (po.prepaid_remaining - bill_spent).max(Milli::ZERO);
            refresh_po_status(po, now_day);
        }
        credit_received_to_job(w, cid, job_id, res, qty, unit_price, None, None)?;
    } else {
        let days = u64::from(hops) * cfg.days_per_hop;
        mobilization::reserve_with_cap(w, &host_polity, qty, days, freight_cap);
        let origin_sys = supplier_origin_system(w, supplier).unwrap_or_else(|| hq_sys.to_string());
        let batch_id = w.ids.alloc("mtb");
        if let Some(po) = w.ledger.material_orders.get_mut(po_id) {
            po.pending_qty = (po.pending_qty - qty).max(Milli::ZERO);
            po.in_transit_qty += qty;
            po.prepaid_remaining = (po.prepaid_remaining - bill_spent).max(Milli::ZERO);
            po.in_transit_batches.push(MaterialTransitBatch {
                batch_id,
                po_id: po_id.to_string(),
                job_id: job_id.to_string(),
                resource_id: res.to_string(),
                supplier: supplier.clone(),
                origin_system_id: origin_sys,
                dest_system_id: hq_sys.to_string(),
                qty,
                unit_price,
                dispatched_day: now_day,
                original_eta_day: now_day + days,
                latest_eta_day: now_day + days,
                freight_reserved_days: days,
                status: TransitBatchStatus::InTransit,
                settled_notice_id: None,
                fallback_owner: None,
                fallback_location: None,
            });
            refresh_po_status(po, now_day);
        }
    }
    Ok(())
}

/// Cancel ONLY the undeliverable `pending_qty` of a PO and refund at original unit price
/// from the real prepaid account (recording explicit `receivable_balance` if insufficient —
/// ZERO money creation!). Strictly idempotent!
pub(in crate::v2) fn cancel_po_pending_and_refund(
    w: &mut WorldV2,
    po_id: &str,
    refund_to: AccountId,
    reason: &str,
    notes: &mut Vec<String>,
) -> Result<(Milli, Milli, Milli), CoreError> {
    let (cid, job_id, res, supplier_key, cancel_qty, refund_due, is_replacement) = {
        let Some(po) = w.ledger.material_orders.get(po_id) else {
            return Ok((Milli::ZERO, Milli::ZERO, Milli::ZERO));
        };
        if po.cancellation_processed || po.pending_qty <= Milli::ZERO {
            return Ok((Milli::ZERO, Milli::ZERO, Milli::ZERO));
        }
        let qty = po.pending_qty;
        let due = prorate_prepaid(po.prepaid_total, qty, po.ordered_qty, po.unit_price);
        (
            po.corp_id.clone(),
            po.job_id.clone(),
            po.resource_id.clone(),
            po.supplier_key.clone(),
            qty,
            due,
            po.is_replacement,
        )
    };

    let bill = account(&job_id);
    let paid_cash = if !is_replacement && w.ledger.balances.contains_key(&bill) {
        let avail = w.ledger.balance(&bill).min(refund_due);
        if avail > Milli::ZERO {
            w.ledger.transfer(
                bill,
                refund_to.clone(),
                avail,
                format!("原料单 {po_id}（工单 {job_id}）未发余量退款 ({reason})"),
                None,
            )?;
        }
        avail
    } else {
        Milli::ZERO
    };
    let unpaid_receivable = (refund_due - paid_cash).max(Milli::ZERO);

    let now_day = w.clock.day;
    if let Some(po) = w.ledger.material_orders.get_mut(po_id) {
        po.pending_qty = Milli::ZERO;
        po.cancelled_qty += cancel_qty;
        po.refunded_qty += cancel_qty;
        po.refund_cash_paid += paid_cash;
        po.receivable_balance += unpaid_receivable;
        po.prepaid_remaining = (po.prepaid_remaining - refund_due).max(Milli::ZERO);
        po.cancellation_processed = true;
        po.cancel_reason = Some(reason.to_string());
        refresh_po_status(po, now_day);
    }

    if let Some(corp) = w.corps.get_mut(&cid) {
        if refund_to == AccountId::Corp(cid.clone()) && paid_cash > Milli::ZERO {
            corp.monthly_cogs_acc -= paid_cash;
        }
        if let Some(job) = corp.shipyard_jobs.iter_mut().find(|j| j.id == job_id) {
            if refund_to == AccountId::Corp(cid.clone()) && paid_cash > Milli::ZERO {
                job.bom_cost_paid -= paid_cash;
            }
            job.spot_replacement = true;
            let list = job.failed_suppliers.entry(res.clone()).or_default();
            if !list.contains(&supplier_key) {
                list.push(supplier_key);
            }
        }
    }

    if unpaid_receivable > Milli::ZERO {
        notes.push(format!(
            "原料单 {po_id} 撤销未发 {res} {}（{}）：实退现金 {}，预付账户不足部分记应收 {}",
            fmt_milli_3dp(cancel_qty),
            reason,
            fmt_milli_3dp(paid_cash),
            fmt_milli_3dp(unpaid_receivable)
        ));
    } else {
        notes.push(format!(
            "原料单 {po_id} 撤销未发 {res} {}（{}）：按原单价退回 {}，转自动补购",
            fmt_milli_3dp(cancel_qty),
            reason,
            fmt_milli_3dp(paid_cash)
        ));
    }
    Ok((cancel_qty, paid_cash, unpaid_receivable))
}

/// Evaluate all open/overdue POs for `cid`: trigger partial cancellation & refund ONLY when
/// supplier halted, route permanently severed, ETA > staging_deadline_day, or now_day >= staging_deadline_day.
#[allow(dead_code)]
pub(in crate::v2) fn evaluate_po_cancellations(
    w: &mut WorldV2,
    cid: &str,
    notes: &mut Vec<String>,
) -> Result<(), CoreError> {
    evaluate_po_cancellations_with_cache(w, cid, None, notes)
}

pub(in crate::v2) fn evaluate_po_cancellations_with_cache(
    w: &mut WorldV2,
    cid: &str,
    mut cache: Option<&mut DailySupplyCache>,
    notes: &mut Vec<String>,
) -> Result<(), CoreError> {
    let Some(corp) = w.corps.get(cid) else {
        return Ok(());
    };
    if cache
        .as_deref()
        .is_some_and(|c| c.po_index_built && !c.has_active_pos_for_corp(cid))
    {
        return Ok(());
    }
    let host_polity = corp.host_polity_id.clone();
    let hq_sys = corp.hq_system_id.clone();
    let live_jobs: BTreeSet<String> = corp.shipyard_jobs.iter().map(|j| j.id.clone()).collect();
    let now_day = w.clock.day;

    let matching_po_ids: Vec<String> = match cache.as_deref().filter(|c| c.po_index_built) {
        Some(c) => match c.active_pos_by_corp.get(cid) {
            Some(ids) => ids
                .iter()
                .filter(|id| {
                    w.ledger.material_orders.get(*id).is_some_and(|po| {
                        po.corp_id == cid
                            && po.pending_qty > Milli::ZERO
                            && !po.cancellation_processed
                            && live_jobs.contains(&po.job_id)
                    })
                })
                .cloned()
                .collect(),
            None => return Ok(()),
        },
        None => w
            .ledger
            .material_orders
            .values()
            .filter(|po| {
                po.corp_id == cid
                    && po.pending_qty > Milli::ZERO
                    && !po.cancellation_processed
                    && live_jobs.contains(&po.job_id)
            })
            .map(|po| po.id.clone())
            .collect(),
    };
    if matching_po_ids.is_empty() {
        return Ok(());
    }

    let mut cancel_route_cache: BTreeMap<(String, String), (RouteState, Option<&'static str>)> =
        BTreeMap::new();
    let mut candidates: Vec<(String, Option<String>)> = Vec::with_capacity(matching_po_ids.len());
    for po_id in matching_po_ids {
        let Some(po) = w.ledger.material_orders.get(&po_id) else {
            continue;
        };
        let ck = (po.supplier_key.clone(), po.resource_id.clone());
        let (st, sev_reason) = match cancel_route_cache.get(&ck).copied() {
            Some(cached) => cached,
            None => {
                let computed = supplier_route_state_opt(
                    w,
                    cache.as_deref_mut(),
                    &host_polity,
                    &hq_sys,
                    &po.supplier,
                    &po.resource_id,
                );
                cancel_route_cache.insert(ck, computed);
                computed
            }
        };
        let reason = if matches!(st, RouteState::PermanentlySevered) {
            Some(sev_reason.unwrap_or("供应商停产或航路永久中断").to_string())
        } else if now_day >= po.staging_deadline_day {
            Some(format!("已达最迟备料日（第 {} 天）仍未交齐", po.staging_deadline_day))
        } else if po.latest_eta_day > po.staging_deadline_day {
            Some(format!(
                "预计到货日（第 {} 天）晚于最迟备料日（第 {} 天）",
                po.latest_eta_day, po.staging_deadline_day
            ))
        } else {
            None
        };
        candidates.push((po.id.clone(), reason));
    }

    let corp_acc = AccountId::Corp(cid.to_string());
    for (po_id, reason) in candidates {
        if let Some(reason) = reason {
            cancel_po_pending_and_refund(w, &po_id, corp_acc.clone(), &reason, notes)?;
        }
    }
    Ok(())
}

/// Settle any unpaid `receivable_balance` on POs for `cid` when the real prepaid account
/// holds surplus cash above remaining active original PO obligations (ZERO money creation!).
#[allow(dead_code)]
pub(in crate::v2) fn settle_receivables(
    w: &mut WorldV2,
    cid: &str,
    notes: &mut Vec<String>,
) -> Result<(), CoreError> {
    settle_receivables_with_cache(w, cid, None, notes)
}

pub(in crate::v2) fn settle_receivables_with_cache(
    w: &mut WorldV2,
    cid: &str,
    cache: Option<&DailySupplyCache>,
    notes: &mut Vec<String>,
) -> Result<(), CoreError> {
    let recv_ids: Vec<(String, String)> = match cache.filter(|c| c.po_index_built) {
        Some(c) => match c.active_pos_by_corp.get(cid) {
            Some(ids) => ids
                .iter()
                .filter_map(|id| w.ledger.material_orders.get(id))
                .filter(|po| po.corp_id == cid && po.receivable_balance > Milli::ZERO)
                .map(|po| (po.id.clone(), po.job_id.clone()))
                .collect(),
            None => return Ok(()),
        },
        None => w
            .ledger
            .material_orders
            .values()
            .filter(|po| po.corp_id == cid && po.receivable_balance > Milli::ZERO)
            .map(|po| (po.id.clone(), po.job_id.clone()))
            .collect(),
    };
    if recv_ids.is_empty() {
        return Ok(());
    }
    let corp_acc = AccountId::Corp(cid.to_string());
    for (po_id, job_id) in recv_ids {
        let bill = account(&job_id);
        let bill_bal = w.ledger.balance(&bill);
        if bill_bal <= Milli::ZERO {
            continue;
        }
        // Keep enough in `bill` to cover any still-active original POs sharing this job.
        let reserved_for_active: Milli = match cache.filter(|c| c.po_index_built) {
            Some(c) => match c.active_pos_by_corp.get(cid) {
                Some(ids) => ids
                    .iter()
                    .filter_map(|id| w.ledger.material_orders.get(id))
                    .filter(|po| {
                        po.job_id == job_id
                            && !po.is_replacement
                            && !po.cancellation_processed
                            && po.pending_qty > Milli::ZERO
                    })
                    .fold(Milli::ZERO, |acc, po| {
                        acc + prorate_prepaid(
                            po.prepaid_total,
                            po.pending_qty,
                            po.ordered_qty,
                            po.unit_price,
                        )
                    }),
                None => Milli::ZERO,
            },
            None => w
                .ledger
                .material_orders
                .values()
                .filter(|po| {
                    po.job_id == job_id
                        && !po.is_replacement
                        && !po.cancellation_processed
                        && po.pending_qty > Milli::ZERO
                })
                .fold(Milli::ZERO, |acc, po| {
                    acc + prorate_prepaid(
                        po.prepaid_total,
                        po.pending_qty,
                        po.ordered_qty,
                        po.unit_price,
                    )
                }),
        };
        let surplus = (bill_bal - reserved_for_active).max(Milli::ZERO);
        if surplus <= Milli::ZERO {
            continue;
        }
        let want = w.ledger.material_orders[&po_id].receivable_balance;
        let pay = want.min(surplus);
        if pay <= Milli::ZERO {
            continue;
        }
        w.ledger.transfer(
            bill,
            corp_acc.clone(),
            pay,
            format!("原料单 {po_id} 应收退款清偿"),
            None,
        )?;
        if let Some(po) = w.ledger.material_orders.get_mut(&po_id) {
            po.receivable_balance -= pay;
            po.refund_cash_paid += pay;
        }
        if let Some(corp) = w.corps.get_mut(cid) {
            corp.monthly_cogs_acc -= pay;
            if let Some(job) = corp.shipyard_jobs.iter_mut().find(|j| j.id == job_id) {
                job.bom_cost_paid -= pay;
            }
        }
        notes.push(format!("原料单 {po_id} 回收应收退款 {}", fmt_milli_3dp(pay)));
    }
    Ok(())
}

/// Sum active `(in_transit_qty, valid_pending_qty)` across all POs for `(job_id, res)`.
pub(in crate::v2) fn po_coverage(w: &WorldV2, job_id: &str, res: &str) -> (Milli, Milli) {
    let mut in_transit = Milli::ZERO;
    let mut valid_pending = Milli::ZERO;
    for po in w.ledger.material_orders.values() {
        if po.job_id == job_id && po.resource_id == res {
            in_transit += po.in_transit_qty;
            if !po.cancellation_processed {
                valid_pending += po.pending_qty;
            }
        }
    }
    (in_transit, valid_pending)
}

#[allow(dead_code)]
fn po_coverage_with_cache(
    w: &WorldV2,
    cache: Option<&DailySupplyCache>,
    job_id: &str,
    res: &str,
) -> (Milli, Milli) {
    match cache.map(|c| c.job_po_slice(job_id)) {
        Some(PoSlice::Indexed(Some(ids))) => {
            let mut in_transit = Milli::ZERO;
            let mut valid_pending = Milli::ZERO;
            for id in ids {
                if let Some(po) = w.ledger.material_orders.get(id) {
                    if po.job_id == job_id && po.resource_id == res {
                        in_transit += po.in_transit_qty;
                        if !po.cancellation_processed {
                            valid_pending += po.pending_qty;
                        }
                    }
                }
            }
            (in_transit, valid_pending)
        }
        Some(PoSlice::Indexed(None)) => (Milli::ZERO, Milli::ZERO),
        Some(PoSlice::FullScan) | None => po_coverage(w, job_id, res),
    }
}

/// Exact auto-replacement quantity formula:
/// `repl_qty = max(0, job_remaining_need - locked_unused_stock - in_transit - valid_pending)`.
pub fn compute_replacement_qty(w: &WorldV2, job: &ShipyardJobV2, res: &str) -> Milli {
    let remaining_need = job.materials_due.get(res).copied().unwrap_or(Milli::ZERO);
    let locked_unused = job.locked_unused_stock.get(res).copied().unwrap_or(Milli::ZERO);
    let (in_transit, valid_pending) = po_coverage(w, &job.id, res);
    (remaining_need - locked_unused - in_transit - valid_pending).max(Milli::ZERO)
}

#[allow(dead_code)]
fn is_supplier_recovered(
    w: &WorldV2,
    host_polity: &str,
    hq_sys: &str,
    supplier: &MaterialSupplierKind,
    res: &str,
) -> bool {
    let (st, _) = supplier_route_state_opt(w, None, host_polity, hq_sys, supplier, res);
    if !matches!(st, RouteState::Open { .. }) {
        return false;
    }
    match supplier {
        MaterialSupplierKind::DomesticFirm { planet_id, firm_id } => {
            let Some(sector) = crate::v2::corporate_market::sector_for_commodity_with_bundle(w.data(), w.try_luts(), res) else {
                return false;
            };
            w.galaxy
                .planets
                .get(planet_id)
                .and_then(|p| p.dev.firms.get(&sector))
                .is_some_and(|f| {
                    f.id == *firm_id
                        && !f.suspended
                        && f.output_inventory.get(res).copied().unwrap_or_default() > Milli::ZERO
                })
        }
        MaterialSupplierKind::DomesticMarket { polity_id } => w
            .polities
            .get(polity_id)
            .is_some_and(|p| {
                w.assets.stock(
                    &OwnerId::Market(polity_id.clone()),
                    &LocationId::System(p.capital_system_id.clone()),
                    &ItemKey::resource(res),
                    None,
                ) > Milli::ZERO
            }),
        MaterialSupplierKind::ForeignPartner { polity_id: partner } => w
            .polities
            .get(partner)
            .is_some_and(|p| {
                let stock = w.assets.stock(
                    &OwnerId::Market(partner.clone()),
                    &LocationId::System(p.capital_system_id.clone()),
                    &ItemKey::resource(res),
                    None,
                );
                stock.min(mobilization::exportable(w, partner, res)) > Milli::ZERO
            }),
    }
}

#[derive(Clone)]
struct ReplacementCandidate {
    supplier: MaterialSupplierKind,
    supplier_key: String,
    origin_sys: String,
    hops: u32,
    transit_days: u64,
    eta_day: u64,
    on_time: bool,
    available_qty: Milli,
    goods_unit: Milli,
    freight_unit: Milli,
    tariff_unit: Milli, // signed (positive = import duty, negative = subsidy)
    landed_unit: Milli,
}

#[allow(clippy::too_many_arguments)]
fn discover_replacement_candidates(
    w: &WorldV2,
    cid: &str,
    job: &ShipyardJobV2,
    res: &str,
    staging_deadline_day: u64,
    freight_free: Milli,
    subsidy_budget: Milli,
    need_qty: Milli,
    mut cache: Option<&mut DailySupplyCache>,
) -> (Vec<ReplacementCandidate>, Option<&'static str>) {
    let cfg = SupplyDailyCfg::from_world(w);
    let corp = &w.corps[cid];
    let host_polity = &corp.host_polity_id;
    let hq_sys = &corp.hq_system_id;
    let now_day = w.clock.day;
    let failed_keys: BTreeSet<&str> = job
        .failed_suppliers
        .get(res)
        .into_iter()
        .flat_map(|v| v.iter().map(String::as_str))
        .collect();
    let mut skipped_failed = false;
    let mut freight_limited = false;
    let mut cands = Vec::new();
    let res_item = ItemKey::resource(res);

    // 1. Domestic candidates (allowed unless InternationalOnly)
    let mut sys_route_cache: BTreeMap<&str, RouteState> = BTreeMap::new();
    if job.procurement_channel != JitProcurementChannel::InternationalOnly {
        if let Some(sector) = crate::v2::corporate_market::sector_for_commodity_with_bundle(
            w.data(),
            w.try_luts(),
            res,
        ) {
            let dom_p = market::domestic_price(w, host_polity, res).max(Milli(1));
            let op_pls = cache
                .as_deref_mut()
                .map(|c| c.op_planets_for_polity(w, host_polity));
            let planets_iter = match &op_pls {
                Some(Some(ids)) => PlanetIter::Indexed {
                    planets: &w.galaxy.planets,
                    ids: ids.iter(),
                },
                Some(None) => PlanetIter::Indexed {
                    planets: &w.galaxy.planets,
                    ids: (&[] as &[PlanetId]).iter(),
                },
                None => PlanetIter::All(w.galaxy.planets.values()),
            };
            for pl in planets_iter {
                if pl.owner_polity.as_deref() != Some(host_polity.as_str())
                    || pl.stage != ColonizationStage::Operational
                {
                    continue;
                }
                let Some(f) = pl.dev.firms.get(&sector) else {
                    continue;
                };
                if f.suspended {
                    continue;
                }
                let have = f.output_inventory.get(res).copied().unwrap_or_default();
                if have <= Milli::ZERO {
                    if !failed_keys.is_empty() {
                        let key = (MaterialSupplierKind::DomesticFirm {
                            planet_id: pl.id.clone(),
                            firm_id: f.id.clone(),
                        })
                        .key();
                        if failed_keys.contains(key.as_str()) {
                            skipped_failed = true;
                        }
                    }
                    continue;
                }
                let st = match sys_route_cache.get(pl.system_id.as_str()).copied() {
                    Some(cached) => cached,
                    None => {
                        let computed = route_state_opt(
                            w,
                            cache.as_deref_mut(),
                            host_polity,
                            &pl.system_id,
                            hq_sys,
                        );
                        sys_route_cache.insert(pl.system_id.as_str(), computed);
                        computed
                    }
                };
                let RouteState::Open { hops } = st else {
                    if !failed_keys.is_empty() {
                        let key = (MaterialSupplierKind::DomesticFirm {
                            planet_id: pl.id.clone(),
                            firm_id: f.id.clone(),
                        })
                        .key();
                        if failed_keys.contains(key.as_str()) {
                            skipped_failed = true;
                        }
                    }
                    continue;
                };
                let avail = if hops > 0 {
                    if freight_free <= Milli::ZERO {
                        freight_limited = true;
                        continue;
                    }
                    have.min(freight_free)
                } else {
                    have
                };
                let supplier = MaterialSupplierKind::DomesticFirm {
                    planet_id: pl.id.clone(),
                    firm_id: f.id.clone(),
                };
                let key = supplier.key();
                let unit_cost = f
                    .inventory_unit_cost
                    .get(res)
                    .copied()
                    .unwrap_or(dom_p);
                let goods_unit = unit_cost
                    .mul_bp(10_000 + i64::from(f.markup_bp))
                    .max(Milli(1))
                    .min(dom_p.mul_bp(cfg.domestic_firm_price_cap_bp));
                let freight_unit = if hops > 0 {
                    market::route_cost(w, host_polity, hops)
                } else {
                    Milli::ZERO
                };
                let transit_days = u64::from(hops) * cfg.days_per_hop;
                let eta_day = now_day + transit_days;
                cands.push(ReplacementCandidate {
                    supplier,
                    supplier_key: key,
                    origin_sys: pl.system_id.clone(),
                    hops,
                    transit_days,
                    eta_day,
                    on_time: eta_day <= staging_deadline_day,
                    available_qty: avail,
                    goods_unit,
                    freight_unit,
                    tariff_unit: Milli::ZERO,
                    landed_unit: (goods_unit + freight_unit).max(Milli(1)),
                });
            }
        }
        // Domestic capital market stock
        if let Some(cap_sys) = w.polities.get(host_polity).map(|p| p.capital_system_id.as_str()) {
            let have = w.assets.stock(
                &OwnerId::Market(host_polity.clone()),
                &LocationId::System(cap_sys.to_string()),
                &res_item,
                None,
            );
            if have <= Milli::ZERO {
                if !failed_keys.is_empty() {
                    let key = (MaterialSupplierKind::DomesticMarket {
                        polity_id: host_polity.clone(),
                    })
                    .key();
                    if failed_keys.contains(key.as_str()) {
                        skipped_failed = true;
                    }
                }
            } else {
                let st = match sys_route_cache.get(cap_sys).copied() {
                    Some(cached) => cached,
                    None => {
                        let computed =
                            route_state_opt(w, cache.as_deref_mut(), host_polity, cap_sys, hq_sys);
                        sys_route_cache.insert(cap_sys, computed);
                        computed
                    }
                };
                if let RouteState::Open { hops } = st {
                    let avail = if hops > 0 {
                        if freight_free <= Milli::ZERO {
                            freight_limited = true;
                            Milli::ZERO
                        } else {
                            have.min(freight_free)
                        }
                    } else {
                        have
                    };
                    if avail > Milli::ZERO {
                        let supplier = MaterialSupplierKind::DomesticMarket {
                            polity_id: host_polity.clone(),
                        };
                        let key = supplier.key();
                        let goods_unit = market::domestic_price(w, host_polity, res).max(Milli(1));
                        let freight_unit = if hops > 0 {
                            market::route_cost(w, host_polity, hops)
                        } else {
                            Milli::ZERO
                        };
                        let transit_days = u64::from(hops) * cfg.days_per_hop;
                        let eta_day = now_day + transit_days;
                        cands.push(ReplacementCandidate {
                            supplier,
                            supplier_key: key,
                            origin_sys: cap_sys.to_string(),
                            hops,
                            transit_days,
                            eta_day,
                            on_time: eta_day <= staging_deadline_day,
                            available_qty: avail,
                            goods_unit,
                            freight_unit,
                            tariff_unit: Milli::ZERO,
                            landed_unit: (goods_unit + freight_unit).max(Milli(1)),
                        });
                    }
                } else if !failed_keys.is_empty() {
                    let key = (MaterialSupplierKind::DomesticMarket {
                        polity_id: host_polity.clone(),
                    })
                    .key();
                    if failed_keys.contains(key.as_str()) {
                        skipped_failed = true;
                    }
                }
            }
        }
    }

    // 2. Cross-border candidates (allowed unless DomesticOnly or import_embargo).
    // Check partner exportable market stock FIRST (`O(log N)`) before running any galaxy BFS!
    let host_pol_opt = w.polities.get(host_polity);
    let embargoed = host_pol_opt
        .and_then(|p| p.fiscal.tariffs.get(res))
        .is_some_and(|t| t.import_embargo);
    if job.procurement_channel != JitProcurementChannel::DomesticOnly && !embargoed {
        if let Some(pol) = host_pol_opt {
            let host_cap = pol.capital_system_id.as_str();
            let smug_keep_bp: i64 = match corp.smuggling_level {
                SmugglingLevel::None => cfg.smuggling_keep_none_bp,
                SmugglingLevel::Discreet => cfg.smuggling_keep_discreet_bp,
                SmugglingLevel::Aggressive => cfg.smuggling_keep_aggressive_bp,
            };
            let import_bp = pol
                .fiscal
                .tariffs
                .get(res)
                .map(|t| t.import_bp)
                .unwrap_or(w.rules_cfg.tariff_import_bp[1]);
            let mut cached_cap_to_hq: Option<RouteState> = None;
            for (partner, d) in &pol.diplomacy {
                if !matches!(d, DiplomaticState::TradePact) {
                    continue;
                }
                let Some(partner_pol) = w.polities.get(partner).filter(|p| !p.defeated) else {
                    continue;
                };
                let p_cap = partner_pol.capital_system_id.as_str();
                let raw_stock = w.assets.stock(
                    &OwnerId::Market(partner.clone()),
                    &LocationId::System(p_cap.to_string()),
                    &res_item,
                    None,
                );
                if raw_stock <= Milli::ZERO {
                    if !failed_keys.is_empty() {
                        let key = (MaterialSupplierKind::ForeignPartner {
                            polity_id: partner.clone(),
                        })
                        .key();
                        if failed_keys.contains(key.as_str()) {
                            skipped_failed = true;
                        }
                    }
                    continue;
                }
                let exportable = raw_stock.min(mobilization::exportable(w, partner, res));
                if exportable <= Milli::ZERO {
                    if !failed_keys.is_empty() {
                        let key = (MaterialSupplierKind::ForeignPartner {
                            polity_id: partner.clone(),
                        })
                        .key();
                        if failed_keys.contains(key.as_str()) {
                            skipped_failed = true;
                        }
                    }
                    continue;
                }
                let Some(h1) = trade_hops_opt(w, cache.as_deref_mut(), host_polity, partner) else {
                    if !failed_keys.is_empty() {
                        let key = (MaterialSupplierKind::ForeignPartner {
                            polity_id: partner.clone(),
                        })
                        .key();
                        if failed_keys.contains(key.as_str()) {
                            skipped_failed = true;
                        }
                    }
                    continue;
                };
                let cap_hq_st = match cached_cap_to_hq {
                    Some(st) => st,
                    None => {
                        let st =
                            route_state_opt(w, cache.as_deref_mut(), host_polity, host_cap, hq_sys);
                        cached_cap_to_hq = Some(st);
                        st
                    }
                };
                let RouteState::Open { hops: h2 } = cap_hq_st else {
                    if !failed_keys.is_empty() {
                        let key = (MaterialSupplierKind::ForeignPartner {
                            polity_id: partner.clone(),
                        })
                        .key();
                        if failed_keys.contains(key.as_str()) {
                            skipped_failed = true;
                        }
                    }
                    continue;
                };
                let total_hops = h1 + h2;
                if freight_free <= Milli::ZERO {
                    freight_limited = true;
                    continue;
                }
                let supplier = MaterialSupplierKind::ForeignPartner {
                    polity_id: partner.clone(),
                };
                let key = supplier.key();
                let avail = exportable.min(freight_free);
                let p_partner = market::domestic_price(w, partner, res);
                let raw_tariff_unit = p_partner.mul_bp(import_bp as i64);
                let ship_intl_unit = market::route_cost(w, host_polity, h1.max(1));
                let base_landed = (p_partner + raw_tariff_unit + ship_intl_unit)
                    .max(Milli(cfg.intl_min_base_landed_milli));
                let goods_unit = (base_landed - ship_intl_unit - raw_tariff_unit).max(Milli(1));
                let local_hop_ship = if h2 > 0 {
                    market::route_cost(w, host_polity, h2)
                } else {
                    Milli::ZERO
                };
                let freight_unit = ship_intl_unit + local_hop_ship;
                let eff_tariff_unit = if raw_tariff_unit.raw() > 0 {
                    raw_tariff_unit.mul_bp_floor(smug_keep_bp)
                } else if raw_tariff_unit.raw() < 0 && need_qty.raw() > 0 {
                    let want_sub =
                        market::mul_milli(need_qty.min(avail), Milli(-raw_tariff_unit.raw()));
                    let actual_sub = want_sub.min(subsidy_budget);
                    Milli(-div_floor_milli(actual_sub, need_qty.min(avail)).raw())
                } else {
                    Milli::ZERO
                };
                let landed_unit = (goods_unit + freight_unit + eff_tariff_unit).max(Milli(1));
                let transit_days = u64::from(total_hops) * cfg.days_per_hop;
                let eta_day = now_day + transit_days;
                cands.push(ReplacementCandidate {
                    supplier,
                    supplier_key: key,
                    origin_sys: p_cap.to_string(),
                    hops: total_hops,
                    transit_days,
                    eta_day,
                    on_time: eta_day <= staging_deadline_day,
                    available_qty: avail,
                    goods_unit,
                    freight_unit,
                    tariff_unit: eff_tariff_unit,
                    landed_unit,
                });
            }
        }
    }

    // Rank strictly: on-time first, then lowest landed cost, then earliest ETA, then supplier_key.
    cands.sort_by(|a, b| {
        b.on_time
            .cmp(&a.on_time)
            .then(a.landed_unit.cmp(&b.landed_unit))
            .then(a.eta_day.cmp(&b.eta_day))
            .then(a.supplier_key.cmp(&b.supplier_key))
    });

    let empty_hint = if !cands.is_empty() {
        None
    } else if job.procurement_channel == JitProcurementChannel::InternationalOnly && embargoed {
        Some("国际进口受硬禁运限制且渠道锁定为仅国际")
    } else if job.procurement_channel == JitProcurementChannel::InternationalOnly
        && !has_open_market_partner_opt(w, cache.as_deref_mut(), host_polity)
    {
        Some("渠道锁定为仅国际且无可通航贸易伙伴")
    } else if freight_limited {
        Some("公共货运舱位不足，等待商船返航后自动重试")
    } else if skipped_failed {
        Some("原供应商尚未恢复且无其他可用替代渠道")
    } else if job.procurement_channel == JitProcurementChannel::DomesticOnly {
        Some("渠道锁定为仅国内且国内无可用现货")
    } else {
        Some("当前无满足渠道/贸易/航路约束的可用现货")
    };
    (cands, empty_hint)
}

/// Auto-replace ONLY the uncovered gap (`repl_qty = max(0, due - locked_unused - in_transit - valid_pending)`)
/// using real cash (ZERO auto-borrowing!), full prepayment on replacement, domestic + cross-border
/// candidate splitting, and explicit `MaterialGapNotice` diagnostics when blocked.
#[allow(dead_code)]
pub(in crate::v2) fn auto_replace_missing_materials(
    w: &mut WorldV2,
    cid: &str,
    cash_available_fn: impl Fn(&WorldV2, &CorpState, &ShipyardJobV2) -> Milli,
    in_phase3: bool,
    record: &mut dyn FnMut(&str, Milli, &corporate_market::FillSummary),
    notes: &mut Vec<String>,
) -> Result<(), CoreError> {
    auto_replace_missing_materials_with_cache(
        w,
        cid,
        cash_available_fn,
        in_phase3,
        None,
        record,
        notes,
    )
}

#[allow(clippy::too_many_arguments)]
pub(in crate::v2) fn auto_replace_missing_materials_with_cache(
    w: &mut WorldV2,
    cid: &str,
    cash_available_fn: impl Fn(&WorldV2, &CorpState, &ShipyardJobV2) -> Milli,
    in_phase3: bool,
    mut cache: Option<&mut DailySupplyCache>,
    record: &mut dyn FnMut(&str, Milli, &corporate_market::FillSummary),
    notes: &mut Vec<String>,
) -> Result<(), CoreError> {
    // Fast read-only scan over `&w.corps[cid].shipyard_jobs`: zero `ShipyardJobV2::clone()`
    // and single-pass per-job PO coverage + parent-PO accumulation.
    let mut locked_offsets: Vec<(String, String, Milli)> = Vec::new();
    let mut stale_gap_keys: Vec<String> = Vec::new();
    let mut gaps: Vec<(u64, String, u64, String, Milli, Option<String>)> = Vec::new();
    {
        let w_ro: &WorldV2 = &*w;
        let Some(corp) = w_ro.corps.get(cid) else {
            return Ok(());
        };
        let has_any_gaps = !w_ro.ledger.material_gaps.is_empty();
        for job in &corp.shipyard_jobs {
            if job.materials_due.is_empty() {
                continue;
            }
            let mut job_cov: BTreeMap<&str, (Milli, Milli, Option<&str>)> = BTreeMap::new();
            match cache.as_deref().map(|c| c.job_po_slice(&job.id)) {
                Some(PoSlice::Indexed(Some(ids))) => {
                    for id in ids {
                        if let Some(po) = w_ro.ledger.material_orders.get(id) {
                            if po.job_id == job.id {
                                let e = job_cov
                                    .entry(po.resource_id.as_str())
                                    .or_insert((Milli::ZERO, Milli::ZERO, None));
                                e.0 += po.in_transit_qty;
                                if !po.cancellation_processed {
                                    e.1 += po.pending_qty;
                                } else if e.2.is_none() {
                                    e.2 = Some(po.id.as_str());
                                }
                            }
                        }
                    }
                }
                Some(PoSlice::Indexed(None)) => {}
                Some(PoSlice::FullScan) | None => {
                    for po in w_ro.ledger.material_orders.values() {
                        if po.job_id == job.id {
                            let e = job_cov
                                .entry(po.resource_id.as_str())
                                .or_insert((Milli::ZERO, Milli::ZERO, None));
                            e.0 += po.in_transit_qty;
                            if !po.cancellation_processed {
                                e.1 += po.pending_qty;
                            } else if e.2.is_none() {
                                e.2 = Some(po.id.as_str());
                            }
                        }
                    }
                }
            }
            for (res, &need) in &job.materials_due {
                let locked_unused = job
                    .locked_unused_stock
                    .get(res)
                    .copied()
                    .unwrap_or(Milli::ZERO);
                let (in_transit, valid_pending, parent_po) = job_cov
                    .get(res.as_str())
                    .copied()
                    .unwrap_or((Milli::ZERO, Milli::ZERO, None));
                if need > Milli::ZERO
                    && in_transit <= Milli::ZERO
                    && valid_pending <= Milli::ZERO
                    && locked_unused >= need
                {
                    locked_offsets.push((job.id.clone(), res.clone(), locked_unused - need));
                    if has_any_gaps {
                        let gk = format!("{}:{res}", job.id);
                        if w_ro.ledger.material_gaps.contains_key(&gk) {
                            stale_gap_keys.push(gk);
                        }
                    }
                    continue;
                }
                let repl_qty =
                    (need - locked_unused - in_transit - valid_pending).max(Milli::ZERO);
                if repl_qty <= Milli::ZERO {
                    if has_any_gaps {
                        let gk = format!("{}:{res}", job.id);
                        if w_ro.ledger.material_gaps.contains_key(&gk) {
                            stale_gap_keys.push(gk);
                        }
                    }
                    continue;
                }
                gaps.push((
                    job.keel_laid_day,
                    job.id.clone(),
                    job.staging_deadline_day,
                    res.clone(),
                    repl_qty,
                    parent_po.map(str::to_string),
                ));
            }
        }
    }

    for (job_id, res, rem_locked) in locked_offsets {
        if let Some(j_mut) = w
            .corps
            .get_mut(cid)
            .and_then(|c| c.shipyard_jobs.iter_mut().find(|j| j.id == job_id))
        {
            j_mut.materials_due.remove(&res);
            if rem_locked > Milli::ZERO {
                j_mut.locked_unused_stock.insert(res, rem_locked);
            } else {
                j_mut.locked_unused_stock.remove(&res);
            }
        }
    }
    for gk in stale_gap_keys {
        w.ledger.material_gaps.remove(&gk);
    }
    if gaps.is_empty() {
        return Ok(());
    }

    // Preserve exact `(keel_laid_day, job_id, res)` processing order.
    gaps.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| a.1.cmp(&b.1))
            .then_with(|| a.3.cmp(&b.3))
    });

    let cfg = SupplyDailyCfg::from_world(w);
    let host_polity = w.corps[cid].host_polity_id.clone();
    let hq_sys = w.corps[cid].hq_system_id.clone();
    let hq_route_open = matches!(
        route_state_opt(w, cache.as_deref_mut(), &host_polity, &hq_sys, &hq_sys),
        RouteState::Open { .. }
    );
    let corp_acc = AccountId::Corp(cid.to_string());
    let pol_acc = AccountId::Polity(host_polity.clone());
    let hauler_acc = haulers::account(&host_polity);
    let host_freight_cap = if hq_route_open {
        cache
            .as_deref_mut()
            .map(|c| c.freight_capacity(w, &host_polity))
    } else {
        None
    };

    for (keel_laid_day, job_id, raw_staging_deadline_day, res, mut repl_qty, parent_po_id) in gaps {
        let staging_deadline_day = if raw_staging_deadline_day > 0 {
            raw_staging_deadline_day
        } else {
            keel_laid_day + cfg.legacy_staging_horizon_months * DAYS_PER_MONTH_V2
        };
        let gap_key = format!("{job_id}:{res}");

        // HQ blockaded/occupied prevents replacement deliveries to HQ right now.
        if !hq_route_open {
            let est = market::mul_milli(repl_qty, market::domestic_price(w, &host_polity, &res));
            let avail_cash = {
                let w_ro: &WorldV2 = &*w;
                let corp_ref = &w_ro.corps[cid];
                match corp_ref.shipyard_jobs.iter().find(|j| j.id == job_id) {
                    Some(j_ref) => cash_available_fn(w_ro, corp_ref, j_ref),
                    None => Milli::ZERO,
                }
            };
            w.ledger.material_gaps.insert(
                gap_key,
                MaterialGapNotice {
                    job_id,
                    resource_id: res,
                    gap_qty: repl_qty,
                    estimated_cost: est,
                    available_cash: avail_cash,
                    reason: "总部星系遭封锁或占领，暂无法接收补购原料".into(),
                    last_checked_day: w.clock.day,
                },
            );
            continue;
        }

        // Fast path: if replacement budget is strictly 0 and this gap was already diagnosed as
        // cash-insufficient, skip expensive daily galaxy-wide candidate discovery until cash returns!
        let pre_avail_cash = {
            let w_ro: &WorldV2 = &*w;
            let corp_ref = &w_ro.corps[cid];
            match corp_ref.shipyard_jobs.iter().find(|j| j.id == job_id) {
                Some(j_ref) => cash_available_fn(w_ro, corp_ref, j_ref),
                None => continue,
            }
        };
        if pre_avail_cash <= Milli::ZERO {
            if let Some(existing) = w.ledger.material_gaps.get_mut(&gap_key) {
                if existing.reason.contains("可用现金不足") {
                    existing.gap_qty = repl_qty;
                    existing.available_cash = pre_avail_cash;
                    existing.last_checked_day = w.clock.day;
                    continue;
                }
            }
        }

        let mut freight_free = match host_freight_cap {
            Some(cap) => mobilization::free_with_cap(w, &host_polity, cap),
            None => mobilization::free(w, &host_polity),
        };
        let mut subsidy_budget = w.ledger.balance(&pol_acc);
        let (cands, empty_hint) = {
            let w_ro: &WorldV2 = &*w;
            let Some(job_ref) = w_ro
                .corps
                .get(cid)
                .and_then(|c| c.shipyard_jobs.iter().find(|j| j.id == job_id))
            else {
                continue;
            };
            discover_replacement_candidates(
                w_ro,
                cid,
                job_ref,
                &res,
                staging_deadline_day,
                freight_free,
                subsidy_budget,
                repl_qty,
                cache.as_deref_mut(),
            )
        };

        let mut budget_limited = false;
        let mut min_unit_seen: Option<Milli> = None;

        for cand in cands {
            if repl_qty <= Milli::ZERO {
                break;
            }
            min_unit_seen =
                Some(min_unit_seen.map_or(cand.landed_unit, |m| m.min(cand.landed_unit)));
            let avail_cash = {
                let w_ro: &WorldV2 = &*w;
                let corp_ref = &w_ro.corps[cid];
                let Some(current_job) = corp_ref.shipyard_jobs.iter().find(|j| j.id == job_id)
                else {
                    break;
                };
                cash_available_fn(w_ro, corp_ref, current_job)
            };
            let max_aff = div_floor_milli(avail_cash, cand.landed_unit);
            if max_aff <= Milli::ZERO {
                budget_limited = true;
                continue;
            }
            let mut take = repl_qty.min(cand.available_qty).min(max_aff);
            if cand.hops > 0 {
                take = take.min(freight_free);
            }
            if take <= Milli::ZERO {
                continue;
            }

            // Execute real full-prepayment purchase & physical stock deduction!
            let mut spent_cash = Milli::ZERO;
            let mut actually_bought = Milli::ZERO;
            match &cand.supplier {
                MaterialSupplierKind::DomesticFirm { planet_id, firm_id } => {
                    let before = w.ledger.balance(&corp_acc);
                    let (got, _) = fill_from_domestic_firm(
                        w,
                        &host_polity,
                        planet_id,
                        firm_id,
                        &res,
                        take,
                        cand.hops,
                        &[(corp_acc.clone(), true)],
                        in_phase3,
                        host_freight_cap,
                        record,
                    )?;
                    spent_cash = before - w.ledger.balance(&corp_acc);
                    actually_bought = got;
                }
                MaterialSupplierKind::DomesticMarket { polity_id: mp } => {
                    let before = w.ledger.balance(&corp_acc);
                    let mp_cap = if mp.as_str() == host_polity.as_str() {
                        host_freight_cap
                    } else if cand.hops > 0 {
                        cache.as_deref_mut().map(|c| c.freight_capacity(w, mp))
                    } else {
                        None
                    };
                    let (got, _) = fill_from_domestic_market(
                        w,
                        mp,
                        &res,
                        take,
                        cand.hops,
                        &[(corp_acc.clone(), true)],
                        in_phase3,
                        mp_cap,
                        record,
                    )?;
                    spent_cash = before - w.ledger.balance(&corp_acc);
                    actually_bought = got;
                }
                MaterialSupplierKind::ForeignPartner { polity_id: partner } => {
                    let goods_amt = market::mul_milli(take, cand.goods_unit);
                    let freight_amt = market::mul_milli(take, cand.freight_unit);
                    let raw_tariff = market::mul_milli(take, cand.tariff_unit);
                    let mut postings = Vec::new();
                    if goods_amt > Milli::ZERO {
                        postings.push(Posting {
                            from: corp_acc.clone(),
                            to: AccountId::DomesticCorpPool(partner.clone()),
                            amount: goods_amt,
                            reason: format!("跨境补购货款 {res} ({partner})"),
                            external_kind: None,
                        });
                    }
                    if freight_amt > Milli::ZERO {
                        postings.push(Posting {
                            from: corp_acc.clone(),
                            to: hauler_acc.clone(),
                            amount: freight_amt,
                            reason: format!("跨境补购运费 {res} ({partner})"),
                            external_kind: None,
                        });
                    }
                    let mut net_tariff = Milli::ZERO;
                    if raw_tariff.raw() > 0 {
                        postings.push(Posting {
                            from: corp_acc.clone(),
                            to: pol_acc.clone(),
                            amount: raw_tariff,
                            reason: format!("跨境补购进口关税 {res}"),
                            external_kind: None,
                        });
                        net_tariff = raw_tariff;
                    } else if raw_tariff.raw() < 0 {
                        let sub = Milli(-raw_tariff.raw()).min(subsidy_budget);
                        if sub > Milli::ZERO {
                            postings.push(Posting {
                                from: pol_acc.clone(),
                                to: corp_acc.clone(),
                                amount: sub,
                                reason: format!("跨境补购进口补贴 {res}"),
                                external_kind: None,
                            });
                            subsidy_budget -= sub;
                            net_tariff = Milli(-sub.raw());
                        }
                    }
                    let total_out = (goods_amt + freight_amt + net_tariff).max(Milli::ZERO);
                    if total_out <= avail_cash {
                        let before = w.ledger.balance(&corp_acc);
                        w.ledger.commit_batch(postings)?;
                        spent_cash = before - w.ledger.balance(&corp_acc);
                        let Some(p_cap) =
                            w.polities.get(partner).map(|p| p.capital_system_id.clone())
                        else {
                            continue;
                        };
                        w.assets.remove_stock(
                            &OwnerId::Market(partner.clone()),
                            &LocationId::System(p_cap),
                            &ItemKey::resource(&res),
                            None,
                            take,
                        )?;
                        if let Some(dm) = w.markets.domestic.get_mut(&host_polity) {
                            *dm.monthly_demand.entry(res.clone()).or_default() += take;
                        }
                        actually_bought = take;
                    } else {
                        budget_limited = true;
                    }
                }
            }

            if actually_bought <= Milli::ZERO {
                continue;
            }
            if cand.hops > 0 {
                freight_free = (freight_free - actually_bought).max(Milli::ZERO);
            }

            let eff_unit = if actually_bought.raw() > 0 && spent_cash.raw() > 0 {
                div_floor_milli(spent_cash, actually_bought).max(Milli(1))
            } else {
                cand.landed_unit
            };
            let now_day = w.clock.day;
            let po_id = w.ids.alloc("mpo");
            let mut new_po = MaterialPurchaseOrder {
                id: po_id.clone(),
                job_id: job_id.clone(),
                corp_id: cid.to_string(),
                resource_id: res.clone(),
                supplier: cand.supplier.clone(),
                supplier_key: cand.supplier_key.clone(),
                is_replacement: true,
                parent_po_id: parent_po_id.clone(),
                order_day: now_day,
                original_due_day: cand.eta_day,
                latest_eta_day: cand.eta_day,
                staging_deadline_day,
                unit_price: eff_unit,
                prepaid_total: spent_cash,
                prepaid_remaining: Milli::ZERO,
                ordered_qty: actually_bought,
                received_qty: Milli::ZERO,
                in_transit_qty: Milli::ZERO,
                pending_qty: Milli::ZERO,
                cancelled_qty: Milli::ZERO,
                refunded_qty: Milli::ZERO,
                refund_cash_paid: Milli::ZERO,
                receivable_balance: Milli::ZERO,
                status: MaterialOrderStatus::Open,
                route_temporarily_blocked: false,
                cancel_reason: None,
                in_transit_batches: Vec::new(),
                cancellation_processed: false,
            };
            if cand.hops == 0 {
                new_po.received_qty = actually_bought;
                new_po.status = MaterialOrderStatus::Fulfilled;
                w.ledger.insert_material_order(po_id.clone(), new_po);
                if let Some(c) = cache.as_deref_mut() {
                    c.record_new_po(cid, &job_id, &po_id, false);
                }
                credit_received_to_job(
                    w,
                    cid,
                    &job_id,
                    &res,
                    actually_bought,
                    eff_unit,
                    None,
                    None,
                )?;
            } else {
                mobilization::reserve_with_cap(
                    w,
                    &host_polity,
                    actually_bought,
                    cand.transit_days,
                    host_freight_cap,
                );
                let batch_id = w.ids.alloc("mtb");
                new_po.in_transit_qty = actually_bought;
                new_po.in_transit_batches.push(MaterialTransitBatch {
                    batch_id,
                    po_id: po_id.clone(),
                    job_id: job_id.clone(),
                    resource_id: res.clone(),
                    supplier: cand.supplier.clone(),
                    origin_system_id: cand.origin_sys.clone(),
                    dest_system_id: hq_sys.clone(),
                    qty: actually_bought,
                    unit_price: eff_unit,
                    dispatched_day: now_day,
                    original_eta_day: cand.eta_day,
                    latest_eta_day: cand.eta_day,
                    freight_reserved_days: cand.transit_days,
                    status: TransitBatchStatus::InTransit,
                    settled_notice_id: None,
                    fallback_owner: None,
                    fallback_location: None,
                });
                w.ledger.insert_material_order(po_id.clone(), new_po);
                if let Some(c) = cache.as_deref_mut() {
                    c.record_new_po(cid, &job_id, &po_id, true);
                }
            }

            if let Some(c) = w.corps.get_mut(cid) {
                c.monthly_cogs_acc += spent_cash;
                if let Some(j_mut) = c.shipyard_jobs.iter_mut().find(|j| j.id == job_id) {
                    j_mut.bom_cost_paid += spent_cash;
                    // If a previously failed supplier has recovered and delivered, clear it from failed list.
                    if let Some(list) = j_mut.failed_suppliers.get_mut(&res) {
                        list.retain(|k| k != &cand.supplier_key);
                    }
                }
            }
            notes.push(format!(
                "工单 {job_id} 自动补购 {res} {}（{} · 实付 {}{}）",
                fmt_milli_3dp(actually_bought),
                cand.supplier.label_zh(),
                fmt_milli_3dp(spent_cash),
                if cand.hops > 0 {
                    format!(" · 在途 {}d", cand.transit_days)
                } else {
                    " · 即时到货".to_string()
                }
            ));
            repl_qty = (repl_qty - actually_bought).max(Milli::ZERO);
        }

        if repl_qty > Milli::ZERO {
            let ref_unit = min_unit_seen
                .unwrap_or_else(|| market::domestic_price(w, &host_polity, &res).max(Milli(1)));
            let est = market::mul_milli(repl_qty, ref_unit);
            let avail_cash = {
                let w_ro: &WorldV2 = &*w;
                let corp_ref = &w_ro.corps[cid];
                match corp_ref.shipyard_jobs.iter().find(|j| j.id == job_id) {
                    Some(j_ref) => cash_available_fn(w_ro, corp_ref, j_ref),
                    None => Milli::ZERO,
                }
            };
            let reason = if budget_limited {
                "可用现金不足（禁止自动借款），待资金回流后自动重试"
            } else {
                empty_hint.unwrap_or("可用现货或运力不足，待条件恢复后自动重试")
            };
            w.ledger.material_gaps.insert(
                gap_key,
                MaterialGapNotice {
                    job_id,
                    resource_id: res,
                    gap_qty: repl_qty,
                    estimated_cost: est,
                    available_cash: avail_cash,
                    reason: reason.to_string(),
                    last_checked_day: w.clock.day,
                },
            );
        } else {
            w.ledger.material_gaps.remove(&gap_key);
        }
    }
    Ok(())
}

/// Settle and close the job's original prepaid bill account when no active original POs or
/// unpaid receivables remain on `job_id`.
#[allow(dead_code)]
pub(in crate::v2) fn maybe_close_job_bill(
    w: &mut WorldV2,
    cid: &str,
    job_id: &str,
) -> Result<(), CoreError> {
    maybe_close_job_bill_with_cache(w, cid, job_id, None)
}

pub(in crate::v2) fn maybe_close_job_bill_with_cache(
    w: &mut WorldV2,
    cid: &str,
    job_id: &str,
    cache: Option<&DailySupplyCache>,
) -> Result<(), CoreError> {
    let bill = account(job_id);
    if !w.ledger.balances.contains_key(&bill) {
        return Ok(());
    }
    let po_keeps_open = |po: &MaterialPurchaseOrder| {
        po.job_id == job_id
            && !po.is_replacement
            && (po.pending_qty > Milli::ZERO || po.receivable_balance > Milli::ZERO)
    };
    let still_open = match cache.map(|c| c.job_po_slice(job_id)) {
        Some(PoSlice::Indexed(Some(ids))) => ids
            .iter()
            .filter_map(|id| w.ledger.material_orders.get(id))
            .any(po_keeps_open),
        Some(PoSlice::Indexed(None)) => false,
        Some(PoSlice::FullScan) | None => w.ledger.material_orders.values().any(po_keeps_open),
    };
    if still_open {
        return Ok(());
    }
    finish(w, cid, job_id)
}

/// Cleanly cancel all linked POs & gaps when a shipyard job is cancelled or defaulted:
/// - Pending portions are cancelled & refunded from real prepaid account to `refund_to`
///   (with explicit `receivable_balance` if insufficient — ZERO money creation).
/// - Already in-transit batches remain tracked and deliver physical goods to `fallback_owner`/`fallback_loc`.
/// - Gaps are cleared and no future auto-replacement will ever run for `job_id`.
pub(in crate::v2) fn cancel_job_orders(
    w: &mut WorldV2,
    cid: &str,
    job_id: &str,
    refund_to: AccountId,
    fallback_owner: OwnerId,
    fallback_loc: LocationId,
    reason: &str,
    notes: &mut Vec<String>,
) -> Result<(), CoreError> {
    let po_ids: Vec<String> = w
        .ledger
        .material_orders
        .values()
        .filter(|po| po.job_id == job_id)
        .map(|po| po.id.clone())
        .collect();
    for po_id in &po_ids {
        cancel_po_pending_and_refund(w, po_id, refund_to.clone(), reason, notes)?;
        if let Some(po) = w.ledger.material_orders.get_mut(po_id) {
            for b in &mut po.in_transit_batches {
                if matches!(
                    b.status,
                    TransitBatchStatus::InTransit | TransitBatchStatus::DelayedBlockade
                ) {
                    b.fallback_owner = Some(fallback_owner.clone());
                    b.fallback_location = Some(fallback_loc.clone());
                }
            }
        }
    }
    w.ledger
        .material_gaps
        .retain(|_, g| g.job_id != job_id);

    // If any unallocated balance still sits in the job's prepaid account (e.g. legacy job without POs),
    // refund it cleanly to `refund_to` and close the bill if no receivables remain.
    let bill = account(job_id);
    if w.ledger.balances.contains_key(&bill) {
        let rem = w.ledger.balance(&bill);
        if rem > Milli::ZERO {
            w.ledger.transfer(
                bill.clone(),
                refund_to,
                rem,
                format!("工单 {job_id} 取消退回剩余材料预付款"),
                None,
            )?;
        }
        let has_recv = w
            .ledger
            .material_orders
            .values()
            .any(|po| po.job_id == job_id && po.receivable_balance > Milli::ZERO);
        if !has_recv {
            w.ledger.close_account(&bill)?;
        }
    }
    let _ = cid;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locked_price_uses_an_isolated_order_and_real_suppliers() {
        let mut w = super::super::engine::new_world_v2(
            "locked".into(),
            &GalaxySpec {
                map_seed: "locked".into(),
                system_count: 30,
                empire_count: 2,
                use_static_test_map: false,
            },
            "领主".into(),
            "船厂".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap();
        let cid = w.player_corp_id.clone();
        let corp = AccountId::Corp(cid.clone());
        let id = w.player_polity_id.clone();
        let sys = w.polities[&id].capital_system_id.clone();
        let pid = w.polities[&id].capital_planet_id.clone();
        let res = "alloys";
        let seller = &w.galaxy.planets[&pid].dev.firms[&FirmSector::HeavyAlloy];
        let fid = seller.id.clone();
        let inventory = seller.output_inventory[res];
        let supplier = AccountId::DomesticFirm(fid.clone());
        let pool = AccountId::DomesticCorpPool(id.clone());
        let available = w.ledger.balance(&pool);
        let revenue = w.ledger.balance(&supplier);
        let q = Milli::from_int(1);
        assert!(inventory >= q);
        assert_eq!(
            deliver(&mut w, &cid, "unpaid", res, q).unwrap(),
            Milli::ZERO
        );
        for (order, amount) in [("a", Milli(1)), ("b", Milli::from_int(100))] {
            w.ledger
                .transfer(corp.clone(), account(order), amount, "prepaid", None)
                .unwrap();
        }
        let cash = w.ledger.balance(&corp);
        w.galaxy.systems.get_mut(&sys).unwrap().blockaded_days = 1;
        assert_eq!(deliver(&mut w, &cid, "a", res, q).unwrap(), Milli::ZERO);
        w.galaxy.systems.get_mut(&sys).unwrap().blockaded_days = 0;
        assert_eq!(deliver(&mut w, &cid, "a", res, q).unwrap(), q);
        assert_eq!(w.ledger.balance(&account("b")), Milli::from_int(100));
        assert!(w.ledger.balance(&pool) < available);
        assert!(w.ledger.balance(&supplier) > revenue);
        assert_eq!(
            w.galaxy.planets[&pid].dev.firms[&FirmSector::HeavyAlloy].output_inventory[res],
            inventory - q
        );
        assert_eq!(w.ledger.mobilization[&id].pending_sales[&fid].0, q);
        finish(&mut w, &cid, "a").unwrap();
        assert_eq!(deliver(&mut w, &cid, "a", res, q).unwrap(), Milli::ZERO);
        assert_eq!(deliver(&mut w, &cid, "b", res, q).unwrap(), q);
        finish(&mut w, &cid, "b").unwrap();
        assert_eq!(w.ledger.balance(&account("b")), Milli::ZERO);
        assert_eq!(w.ledger.balance(&corp), cash);
        w.ledger.verify_invariants().unwrap();
    }

    fn test_world(seed: &str) -> WorldV2 {
        super::super::engine::new_world_v2(
            format!("po_{seed}"),
            &GalaxySpec {
                map_seed: seed.into(),
                system_count: 30,
                empire_count: 3,
                use_static_test_map: false,
            },
            "领主".into(),
            "船厂".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap()
    }

    fn push_waiting_job(
        w: &mut WorldV2,
        cid: &str,
        job_id: &str,
        res: &str,
        ordered: Milli,
        due: Milli,
        prepaid: Milli,
        channel: JitProcurementChannel,
        staging_deadline_day: u64,
    ) {
        let sys = w.corps[cid].hq_system_id.clone();
        w.corps.get_mut(cid).unwrap().shipyard_jobs.push(ShipyardJobV2 {
            materials_prepaid: BTreeMap::from([(res.to_string(), prepaid)]),
            spot_replacement: false,
            materials_ordered: BTreeMap::from([(res.to_string(), ordered)]),
            materials_due: BTreeMap::from([(res.to_string(), due)]),
            procurement_channel: channel,
            staging_deadline_day,
            locked_unused_stock: BTreeMap::new(),
            failed_suppliers: BTreeMap::new(),
            id: job_id.to_string(),
            blueprint_id: "bp_corvette_mk1".into(),
            contract_id: None,
            lot_id: None,
            house_deal_id: None,
            deployment_mode: "export".into(),
            yard_scale: Some(YardScale::Small),
            hull_custom_name: None,
            keel_laid_day: w.clock.day,
            frozen_origin: None,
            is_prototype_trial: false,
            l2_parts_prestocked: 0,
            total_labor: 240,
            completed_labor: 0,
            stage_index: 0,
            spec_revision: 0,
            law_epoch: 0,
            bom_cost_paid: prepaid,
            system_id: sys,
            frozen_blueprint: None,
            settlement_mode: Default::default(),
            milestone_schedule: None,
        });
    }

    fn zero_domestic_stock(w: &mut WorldV2, polity_id: &str, res: &str) {
        let cap = w.polities[polity_id].capital_system_id.clone();
        let mkt = OwnerId::Market(polity_id.to_string());
        let loc = LocationId::System(cap);
        let key = ItemKey::resource(res);
        let have = w.assets.stock(&mkt, &loc, &key, None);
        if have > Milli::ZERO {
            w.assets.remove_stock(&mkt, &loc, &key, None, have).unwrap();
        }
        for pl in w.galaxy.planets.values_mut() {
            if pl.owner_polity.as_deref() == Some(polity_id) {
                for f in pl.dev.firms.values_mut() {
                    f.output_inventory.remove(res);
                }
            }
        }
    }

    #[test]
    fn exact_100_ordered_60_received_15_in_transit_25_undeliverable_reload_idempotent() {
        let mut w = test_world("case_100_60_15_25");
        let cid = w.player_corp_id.clone();
        let pid = w.player_polity_id.clone();
        let corp_acc = AccountId::Corp(cid.clone());
        let cap_pid = w.polities[&pid].capital_planet_id.clone();
        let cap_sys = w.polities[&pid].capital_system_id.clone();
        let res = "alloys";
        let unit_price = Milli::from_int(10);
        let ordered = Milli::from_int(100);
        let received = Milli::from_int(60);
        let in_transit = Milli::from_int(15);
        let pending = Milli::from_int(25);
        let due = in_transit + pending; // 40 remaining unreceived
        let prepaid_total = Milli::from_int(1_000);
        let remaining_bill = Milli::from_int(250); // exact prepaid remainder for 25 pending

        zero_domestic_stock(&mut w, &pid, res);
        w.markets
            .domestic
            .get_mut(&pid)
            .unwrap()
            .prices
            .insert(res.into(), unit_price);

        let f1_id = w.galaxy.planets[&cap_pid].dev.firms[&FirmSector::HeavyAlloy]
            .id
            .clone();
        let job_id = "sjob_exact_case".to_string();
        let bill = account(&job_id);
        w.ledger
            .transfer(corp_acc.clone(), bill.clone(), remaining_bill, "prepaid_rem", None)
            .unwrap();
        let stage_dl = w.clock.day + 60;
        push_waiting_job(
            &mut w,
            &cid,
            &job_id,
            res,
            ordered,
            due,
            prepaid_total,
            JitProcurementChannel::DomesticOnly,
            stage_dl,
        );
        let po_id = "mpo_orig".to_string();
        let batch_id = "mtb_15".to_string();
        let supplier = MaterialSupplierKind::DomesticFirm {
            planet_id: cap_pid.clone(),
            firm_id: f1_id.clone(),
        };
        let remote_sys = w
            .galaxy
            .systems
            .get(&cap_sys)
            .unwrap()
            .neighbors
            .first()
            .cloned()
            .unwrap();
        w.galaxy.systems.get_mut(&remote_sys).unwrap().owner_polity = Some(pid.clone());
        w.ledger.insert_material_order(
            po_id.clone(),
            MaterialPurchaseOrder {
                id: po_id.clone(),
                job_id: job_id.clone(),
                corp_id: cid.clone(),
                resource_id: res.into(),
                supplier: supplier.clone(),
                supplier_key: supplier.key(),
                is_replacement: false,
                parent_po_id: None,
                order_day: w.clock.day,
                original_due_day: w.clock.day + 30,
                latest_eta_day: w.clock.day + 30,
                staging_deadline_day: w.clock.day + 60,
                unit_price,
                prepaid_total,
                prepaid_remaining: remaining_bill,
                ordered_qty: ordered,
                received_qty: received,
                in_transit_qty: in_transit,
                pending_qty: pending,
                cancelled_qty: Milli::ZERO,
                refunded_qty: Milli::ZERO,
                refund_cash_paid: Milli::ZERO,
                receivable_balance: Milli::ZERO,
                status: MaterialOrderStatus::Open,
                route_temporarily_blocked: false,
                cancel_reason: None,
                in_transit_batches: vec![MaterialTransitBatch {
                    batch_id: batch_id.clone(),
                    po_id: po_id.clone(),
                    job_id: job_id.clone(),
                    resource_id: res.into(),
                    supplier: supplier.clone(),
                    origin_system_id: remote_sys,
                    dest_system_id: cap_sys.clone(),
                    qty: in_transit,
                    unit_price,
                    dispatched_day: w.clock.day,
                    original_eta_day: w.clock.day + 8,
                    latest_eta_day: w.clock.day + 8,
                    freight_reserved_days: 8,
                    status: TransitBatchStatus::InTransit,
                    settled_notice_id: None,
                    fallback_owner: None,
                    fallback_location: None,
                }],
                cancellation_processed: false,
            },
        );

        // Supplier F1 halts; domestic capital market has 100 alloys available for replacement.
        w.galaxy
            .planets
            .get_mut(&cap_pid)
            .unwrap()
            .dev
            .firms
            .get_mut(&FirmSector::HeavyAlloy)
            .unwrap()
            .suspended = true;
        let mkt = OwnerId::Market(pid.clone());
        let cap_loc = LocationId::System(cap_sys.clone());
        w.assets
            .add_stock(mkt.clone(), cap_loc.clone(), ItemKey::resource(res), None, Milli::from_int(100))
            .unwrap();

        let cash_before = w.ledger.balance(&corp_acc);
        let money_before = w.ledger.cumulative_external_flow;
        let mut notes = Vec::new();
        evaluate_po_cancellations(&mut w, &cid, &mut notes).unwrap();
        let po = &w.ledger.material_orders[&po_id];
        assert_eq!(po.status, MaterialOrderStatus::PartiallyCancelled);
        assert_eq!(po.received_qty, received);
        assert_eq!(po.in_transit_qty, in_transit);
        assert_eq!(po.pending_qty, Milli::ZERO);
        assert_eq!(po.cancelled_qty, pending);
        assert_eq!(po.refunded_qty, pending);
        assert_eq!(po.refund_cash_paid, remaining_bill);
        assert_eq!(po.receivable_balance, Milli::ZERO);
        assert_eq!(w.ledger.balance(&corp_acc), cash_before + remaining_bill);

        // Replacement qty MUST be exact 25 (= 40 remaining - 15 in transit)!
        let job_ref = w.corps[&cid].shipyard_jobs.iter().find(|j| j.id == job_id).unwrap();
        assert_eq!(compute_replacement_qty(&w, job_ref, res), pending);

        let mut noop = |_: &str, _: Milli, _: &corporate_market::FillSummary| {};
        auto_replace_missing_materials(
            &mut w,
            &cid,
            |world, c, _| world.ledger.balance(&AccountId::Corp(c.id.clone())),
            false,
            &mut noop,
            &mut notes,
        )
        .unwrap();

        // Only 25 bought from market (75 remain); 15 still due awaiting the in-transit batch!
        assert_eq!(
            w.assets.stock(&mkt, &cap_loc, &ItemKey::resource(res), None),
            Milli::from_int(75)
        );
        let job_after = w.corps[&cid].shipyard_jobs.iter().find(|j| j.id == job_id).unwrap();
        assert_eq!(job_after.materials_due[res], in_transit);
        assert_eq!(compute_replacement_qty(&w, job_after, res), Milli::ZERO);
        let repl_pos: Vec<_> = w
            .ledger
            .material_orders
            .values()
            .filter(|p| p.is_replacement)
            .collect();
        assert_eq!(repl_pos.len(), 1);
        assert_eq!(repl_pos[0].ordered_qty, pending);
        assert_eq!(repl_pos[0].parent_po_id.as_deref(), Some(po_id.as_str()));

        let cash_after_repl = w.ledger.balance(&corp_acc);
        let tx_after_repl = w.ledger.tx_count;

        // Full WorldV2 serialize/deserialize reload + repeated retries must be 100% idempotent!
        let bytes = serde_json::to_vec(&w).unwrap();
        let mut reloaded = serde_json::from_slice::<WorldV2>(&bytes)
            .unwrap()
            .into_bound_world(w.data_arc(), w.runtime_luts.clone().unwrap(), false)
            .unwrap();
        for _ in 0..3 {
            evaluate_po_cancellations(&mut reloaded, &cid, &mut notes).unwrap();
            auto_replace_missing_materials(
                &mut reloaded,
                &cid,
                |world, c, _| world.ledger.balance(&AccountId::Corp(c.id.clone())),
                false,
                &mut noop,
                &mut notes,
            )
            .unwrap();
        }
        assert_eq!(reloaded.ledger.balance(&corp_acc), cash_after_repl);
        assert_eq!(reloaded.ledger.tx_count, tx_after_repl);
        assert_eq!(
            reloaded.assets.stock(&mkt, &cap_loc, &ItemKey::resource(res), None),
            Milli::from_int(75)
        );
        assert_eq!(
            reloaded.ledger.material_orders.values().filter(|p| p.is_replacement).count(),
            1
        );

        // Advance 8 days so the 15 in-transit batch arrives -> job finishes staging!
        reloaded.clock.day += 8;
        step_in_transit_batches(&mut reloaded, Some(&cid), &mut notes).unwrap();
        let po_end = &reloaded.ledger.material_orders[&po_id];
        assert_eq!(po_end.received_qty, received + in_transit);
        assert_eq!(po_end.in_transit_qty, Milli::ZERO);
        let job_end = reloaded.corps[&cid].shipyard_jobs.iter().find(|j| j.id == job_id).unwrap();
        assert!(job_end.materials_due.is_empty());
        assert_eq!(reloaded.ledger.cumulative_external_flow, money_before);
        reloaded.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn overdue_priority_queue_preserves_rank_and_never_resets_due_or_ship_deadline() {
        let mut w = test_world("overdue_prio");
        let cid = w.player_corp_id.clone();
        let pid = w.player_polity_id.clone();
        let corp_acc = AccountId::Corp(cid.clone());
        let cap_pid = w.polities[&pid].capital_planet_id.clone();
        let res = "alloys";
        zero_domestic_stock(&mut w, &pid, res);
        let f_id = w.galaxy.planets[&cap_pid].dev.firms[&FirmSector::HeavyAlloy]
            .id
            .clone();
        let supplier = MaterialSupplierKind::DomesticFirm {
            planet_id: cap_pid.clone(),
            firm_id: f_id.clone(),
        };
        let p_unit = Milli::from_int(6);
        w.markets.domestic.get_mut(&pid).unwrap().prices.insert(res.into(), p_unit);
        w.galaxy.planets.get_mut(&cap_pid).unwrap().dev.firms.get_mut(&FirmSector::HeavyAlloy).unwrap().inventory_unit_cost.insert(res.into(), Milli::from_int(5));

        // Create 3 jobs & POs on the SAME supplier:
        // PO_A: order_day=1, original_due=31 (overdue earliest)
        // PO_B: order_day=5, original_due=31 (overdue second)
        // PO_C: order_day=35, original_due=65 (new order!)
        let ship_dl = 120u64;
        w.contracts.procurements.insert(
            "ctr_a".into(),
            ProcurementContract {
                id: "ctr_a".into(),
                buyer_polity: pid.clone(),
                seller_is_player_corp: true,
                seller_id: cid.clone(),
                blueprint_id: Some("bp_corvette_mk1".into()),
                hull_class: HullClass::Corvette,
                total_price: Milli::from_int(1000),
                tax_bp_at_award: 0,
                deadline_day: ship_dl,
                is_requisition: false,
                lots: vec![],
                status: ProcurementStatus::Active,
                settlement_mode: Default::default(),
                milestone_schedule: None,
                spec_revision: 0,
                law_epoch: 0,
            },
        );
        for (jid, poid, oday, dday) in [
            ("job_a", "mpo_a", 1u64, 31u64),
            ("job_b", "mpo_b", 5u64, 31u64),
            ("job_c", "mpo_c", 35u64, 65u64),
        ] {
            let qty = Milli::from_int(10);
            let pre = Milli::from_int(100);
            w.ledger.transfer(corp_acc.clone(), account(jid), pre, "pre", None).unwrap();
            push_waiting_job(&mut w, &cid, jid, res, qty, qty, pre, JitProcurementChannel::DomesticOnly, 100);
            if jid == "job_a" {
                w.corps.get_mut(&cid).unwrap().shipyard_jobs.last_mut().unwrap().contract_id = Some("ctr_a".into());
            }
            w.ledger.insert_material_order(
                poid.into(),
                MaterialPurchaseOrder {
                    id: poid.into(),
                    job_id: jid.into(),
                    corp_id: cid.clone(),
                    resource_id: res.into(),
                    supplier: supplier.clone(),
                    supplier_key: supplier.key(),
                    is_replacement: false,
                    parent_po_id: None,
                    order_day: oday,
                    original_due_day: dday,
                    latest_eta_day: dday,
                    staging_deadline_day: 100,
                    unit_price: p_unit,
                    prepaid_total: pre,
                    prepaid_remaining: pre,
                    ordered_qty: qty,
                    received_qty: Milli::ZERO,
                    in_transit_qty: Milli::ZERO,
                    pending_qty: qty,
                    cancelled_qty: Milli::ZERO,
                    refunded_qty: Milli::ZERO,
                    refund_cash_paid: Milli::ZERO,
                    receivable_balance: Milli::ZERO,
                    status: MaterialOrderStatus::Open,
                    route_temporarily_blocked: false,
                    cancel_reason: None,
                    in_transit_batches: vec![],
                    cancellation_processed: false,
                },
            );
        }

        w.clock.day = 40;
        let corp_cash_day40 = w.ledger.balance(&corp_acc);
        let mut notes = Vec::new();
        let mut noop = |_: &str, _: Milli, _: &corporate_market::FillSummary| {};

        // Supply batch #1: only 6 units -> MUST go 100% to PO_A (partial delivery)!
        w.galaxy.planets.get_mut(&cap_pid).unwrap().dev.firms.get_mut(&FirmSector::HeavyAlloy).unwrap().output_inventory.insert(res.into(), Milli::from_int(6));
        deliver_priority_queue(&mut w, &pid, Some(&cid), false, &mut noop, &mut notes).unwrap();
        assert_eq!(w.ledger.material_orders["mpo_a"].received_qty, Milli::from_int(6));
        assert_eq!(w.ledger.material_orders["mpo_a"].pending_qty, Milli::from_int(4));
        assert_eq!(w.ledger.material_orders["mpo_a"].original_due_day, 31); // NEVER reset!
        assert_eq!(w.ledger.material_orders["mpo_a"].status, MaterialOrderStatus::OverduePriority);
        assert_eq!(w.ledger.material_orders["mpo_b"].received_qty, Milli::ZERO);
        assert_eq!(w.ledger.material_orders["mpo_c"].received_qty, Milli::ZERO);
        assert_eq!(w.contracts.procurements["ctr_a"].deadline_day, ship_dl); // Ship deadline NEVER extended!
        assert_eq!(w.ledger.balance(&corp_acc), corp_cash_day40); // ZERO double charge!

        // Supply batch #2: 8 units -> PO_A remainder (4) FIRST (retained rank!), then PO_B (4), PO_C STILL 0!
        w.galaxy.planets.get_mut(&cap_pid).unwrap().dev.firms.get_mut(&FirmSector::HeavyAlloy).unwrap().output_inventory.insert(res.into(), Milli::from_int(8));
        deliver_priority_queue(&mut w, &pid, Some(&cid), false, &mut noop, &mut notes).unwrap();
        assert_eq!(w.ledger.material_orders["mpo_a"].received_qty, Milli::from_int(10));
        assert_eq!(w.ledger.material_orders["mpo_a"].status, MaterialOrderStatus::Fulfilled);
        assert_eq!(w.ledger.material_orders["mpo_b"].received_qty, Milli::from_int(4));
        assert_eq!(w.ledger.material_orders["mpo_c"].received_qty, Milli::ZERO);

        // Supply batch #3: 10 units -> PO_B remainder (6) FIRST, then new order PO_C gets remaining (4)!
        w.galaxy.planets.get_mut(&cap_pid).unwrap().dev.firms.get_mut(&FirmSector::HeavyAlloy).unwrap().output_inventory.insert(res.into(), Milli::from_int(10));
        deliver_priority_queue(&mut w, &pid, Some(&cid), false, &mut noop, &mut notes).unwrap();
        assert_eq!(w.ledger.material_orders["mpo_b"].received_qty, Milli::from_int(10));
        assert_eq!(w.ledger.material_orders["mpo_c"].received_qty, Milli::from_int(4));
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn blockade_retains_rank_without_blocking_other_orders_and_reroutes_around_detour() {
        let mut w = test_world("blockade_reroute");
        let cid = w.player_corp_id.clone();
        let pid = w.player_polity_id.clone();
        let cap_pid = w.polities[&pid].capital_planet_id.clone();
        let cap_sys = w.polities[&pid].capital_system_id.clone();
        let res = "alloys";
        zero_domestic_stock(&mut w, &pid, res);

        // Build explicit diamond graph: cap_sys -> mid_a -> dest_sys AND cap_sys -> mid_b -> dest_sys.
        let mut other_sys: Vec<String> = w
            .galaxy
            .systems
            .keys()
            .filter(|s| **s != cap_sys)
            .take(3)
            .cloned()
            .collect();
        let mid_a = other_sys.remove(0);
        let mid_b = other_sys.remove(0);
        let dest_sys = other_sys.remove(0);
        for s in [&mid_a, &mid_b, &dest_sys] {
            w.galaxy.systems.get_mut(s).unwrap().owner_polity = Some(pid.clone());
            w.galaxy.systems.get_mut(s).unwrap().neighbors.clear();
        }
        w.galaxy.systems.get_mut(&cap_sys).unwrap().neighbors = vec![mid_a.clone(), mid_b.clone()];
        w.galaxy.systems.get_mut(&mid_a).unwrap().neighbors = vec![cap_sys.clone(), dest_sys.clone()];
        w.galaxy.systems.get_mut(&mid_b).unwrap().neighbors = vec![cap_sys.clone(), dest_sys.clone()];
        w.galaxy.systems.get_mut(&dest_sys).unwrap().neighbors = vec![mid_a.clone(), mid_b.clone()];

        // Blockading mid_a still routes cleanly via mid_b (detour reroute!)
        w.galaxy.systems.get_mut(&mid_a).unwrap().blockaded_days = 10;
        assert_eq!(route_state(&w, &pid, &cap_sys, &dest_sys), RouteState::Open { hops: 2 });
        // Blockading BOTH mid_a and mid_b is TemporarilyBlocked (NOT PermanentlySevered!)
        w.galaxy.systems.get_mut(&mid_b).unwrap().blockaded_days = 10;
        assert_eq!(route_state(&w, &pid, &cap_sys, &dest_sys), RouteState::TemporarilyBlocked);
        // Occupying BOTH mid_a and mid_b is PermanentlySevered!
        w.galaxy.systems.get_mut(&mid_a).unwrap().occupied_by = Some("empire_1".into());
        w.galaxy.systems.get_mut(&mid_b).unwrap().occupied_by = Some("empire_1".into());
        assert_eq!(route_state(&w, &pid, &cap_sys, &dest_sys), RouteState::PermanentlySevered);

        // Reset mid_b open, mid_a open; add a second Corp stationed at dest_sys whose HQ is temporarily blockaded.
        w.galaxy.systems.get_mut(&mid_a).unwrap().occupied_by = None;
        w.galaxy.systems.get_mut(&mid_b).unwrap().occupied_by = None;
        w.galaxy.systems.get_mut(&mid_a).unwrap().blockaded_days = 0;
        w.galaxy.systems.get_mut(&mid_b).unwrap().blockaded_days = 0;
        w.galaxy.systems.get_mut(&dest_sys).unwrap().blockaded_days = 5;

        let mut corp2 = w.corps[&cid].clone();
        corp2.id = "corp_remote".into();
        corp2.hq_system_id = dest_sys.clone();
        corp2.shipyard_jobs.clear();
        w.corps.insert("corp_remote".into(), corp2);
        let corp_acc1 = AccountId::Corp(cid.clone());
        let corp_acc2 = AccountId::Corp("corp_remote".into());
        w.ledger.transfer(corp_acc1.clone(), corp_acc2.clone(), Milli::from_int(500), "seed", None).unwrap();

        let f_id = w.galaxy.planets[&cap_pid].dev.firms[&FirmSector::HeavyAlloy].id.clone();
        let supplier = MaterialSupplierKind::DomesticFirm { planet_id: cap_pid.clone(), firm_id: f_id };
        let qty = Milli::from_int(5);
        let pre = Milli::from_int(100);
        w.ledger.transfer(corp_acc2, account("job_blk"), pre, "pre_blk", None).unwrap();
        w.ledger.transfer(corp_acc1, account("job_open"), pre, "pre_open", None).unwrap();
        push_waiting_job(&mut w, "corp_remote", "job_blk", res, qty, qty, pre, JitProcurementChannel::DomesticOnly, 100);
        push_waiting_job(&mut w, &cid, "job_open", res, qty, qty, pre, JitProcurementChannel::DomesticOnly, 100);
        for (poid, jid, c, due_day) in [("mpo_blk", "job_blk", "corp_remote", 20u64), ("mpo_open", "job_open", cid.as_str(), 35u64)] {
            w.ledger.insert_material_order(
                poid.into(),
                MaterialPurchaseOrder {
                    id: poid.into(),
                    job_id: jid.into(),
                    corp_id: c.into(),
                    resource_id: res.into(),
                    supplier: supplier.clone(),
                    supplier_key: supplier.key(),
                    is_replacement: false,
                    parent_po_id: None,
                    order_day: 1,
                    original_due_day: due_day,
                    latest_eta_day: due_day,
                    staging_deadline_day: 100,
                    unit_price: Milli::from_int(6),
                    prepaid_total: pre,
                    prepaid_remaining: pre,
                    ordered_qty: qty,
                    received_qty: Milli::ZERO,
                    in_transit_qty: Milli::ZERO,
                    pending_qty: qty,
                    cancelled_qty: Milli::ZERO,
                    refunded_qty: Milli::ZERO,
                    refund_cash_paid: Milli::ZERO,
                    receivable_balance: Milli::ZERO,
                    status: MaterialOrderStatus::OverduePriority,
                    route_temporarily_blocked: false,
                    cancel_reason: None,
                    in_transit_batches: vec![],
                    cancellation_processed: false,
                },
            );
        }

        w.clock.day = 40;
        w.galaxy.planets.get_mut(&cap_pid).unwrap().dev.firms.get_mut(&FirmSector::HeavyAlloy).unwrap().output_inventory.insert(res.into(), qty);
        let mut notes = Vec::new();
        let mut noop = |_: &str, _: Milli, _: &corporate_market::FillSummary| {};
        deliver_priority_queue(&mut w, &pid, None, false, &mut noop, &mut notes).unwrap();
        // mpo_blk is temporarily blocked (retains rank 20, NOT cancelled), MUST NOT block mpo_open!
        assert!(w.ledger.material_orders["mpo_blk"].route_temporarily_blocked);
        assert_eq!(w.ledger.material_orders["mpo_blk"].original_due_day, 20);
        assert!(!w.ledger.material_orders["mpo_blk"].cancellation_processed);
        assert_eq!(w.ledger.material_orders["mpo_open"].received_qty, qty);

        // Once blockade lifts, mpo_blk dispatches immediately as a real 2-hop in-transit batch!
        w.galaxy.systems.get_mut(&dest_sys).unwrap().blockaded_days = 0;
        w.galaxy.planets.get_mut(&cap_pid).unwrap().dev.firms.get_mut(&FirmSector::HeavyAlloy).unwrap().output_inventory.insert(res.into(), qty);
        deliver_priority_queue(&mut w, &pid, None, false, &mut noop, &mut notes).unwrap();
        assert!(!w.ledger.material_orders["mpo_blk"].route_temporarily_blocked);
        assert_eq!(w.ledger.material_orders["mpo_blk"].in_transit_qty, qty);
        assert_eq!(w.ledger.material_orders["mpo_blk"].in_transit_batches.len(), 1);
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn insufficient_refund_records_explicit_receivable_without_money_creation_and_recovers() {
        let mut w = test_world("insufficient_refund");
        let cid = w.player_corp_id.clone();
        let pid = w.player_polity_id.clone();
        let corp_acc = AccountId::Corp(cid.clone());
        let cap_pid = w.polities[&pid].capital_planet_id.clone();
        let res = "alloys";
        let f_id = w.galaxy.planets[&cap_pid].dev.firms[&FirmSector::HeavyAlloy].id.clone();
        let supplier = MaterialSupplierKind::DomesticFirm { planet_id: cap_pid.clone(), firm_id: f_id };
        let job_id = "job_short_refund";
        let bill = account(job_id);
        // Prepaid total was 1000 for 100 units (250 due on 25 pending), but real prepaid account only has 80 left!
        w.ledger.transfer(corp_acc.clone(), bill.clone(), Milli::from_int(80), "short_bill", None).unwrap();
        push_waiting_job(&mut w, &cid, job_id, res, Milli::from_int(100), Milli::from_int(25), Milli::from_int(1_000), JitProcurementChannel::DomesticOnly, 60);
        w.ledger.insert_material_order(
            "mpo_short".into(),
            MaterialPurchaseOrder {
                id: "mpo_short".into(),
                job_id: job_id.into(),
                corp_id: cid.clone(),
                resource_id: res.into(),
                supplier: supplier.clone(),
                supplier_key: supplier.key(),
                is_replacement: false,
                parent_po_id: None,
                order_day: 1,
                original_due_day: 31,
                latest_eta_day: 31,
                staging_deadline_day: 60,
                unit_price: Milli::from_int(10),
                prepaid_total: Milli::from_int(1_000),
                prepaid_remaining: Milli::from_int(250),
                ordered_qty: Milli::from_int(100),
                received_qty: Milli::from_int(75),
                in_transit_qty: Milli::ZERO,
                pending_qty: Milli::from_int(25),
                cancelled_qty: Milli::ZERO,
                refunded_qty: Milli::ZERO,
                refund_cash_paid: Milli::ZERO,
                receivable_balance: Milli::ZERO,
                status: MaterialOrderStatus::Open,
                route_temporarily_blocked: false,
                cancel_reason: None,
                in_transit_batches: vec![],
                cancellation_processed: false,
            },
        );
        w.galaxy.planets.get_mut(&cap_pid).unwrap().dev.firms.get_mut(&FirmSector::HeavyAlloy).unwrap().suspended = true;

        let money_before = w.ledger.cumulative_external_flow;
        let cash_before = w.ledger.balance(&corp_acc);
        let mut notes = Vec::new();
        evaluate_po_cancellations(&mut w, &cid, &mut notes).unwrap();
        let po = &w.ledger.material_orders["mpo_short"];
        assert_eq!(po.refund_cash_paid, Milli::from_int(80));
        assert_eq!(po.receivable_balance, Milli::from_int(170));
        assert_eq!(w.ledger.balance(&corp_acc), cash_before + Milli::from_int(80));
        assert_eq!(w.ledger.cumulative_external_flow, money_before);

        // Reload & retry: zero double payout!
        let mut w2: WorldV2 = serde_json::from_slice(&serde_json::to_vec(&w).unwrap()).unwrap();
        evaluate_po_cancellations(&mut w2, &cid, &mut notes).unwrap();
        assert_eq!(w2.ledger.balance(&corp_acc), cash_before + Milli::from_int(80));
        assert_eq!(w2.ledger.material_orders["mpo_short"].receivable_balance, Milli::from_int(170));

        // Contractor account receives real funds from DomesticCorpPool -> receivable settles cleanly!
        w2.ledger
            .transfer(AccountId::DomesticCorpPool(pid), bill, Milli::from_int(200), "contractor_topup", None)
            .unwrap();
        settle_receivables(&mut w2, &cid, &mut notes).unwrap();
        assert_eq!(w2.ledger.material_orders["mpo_short"].receivable_balance, Milli::ZERO);
        assert_eq!(w2.ledger.material_orders["mpo_short"].refund_cash_paid, Milli::from_int(250));
        assert_eq!(w2.ledger.balance(&corp_acc), cash_before + Milli::from_int(250));
        assert_eq!(w2.ledger.cumulative_external_flow, money_before);
        w2.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn no_alternative_channel_embargo_and_budget_cap_never_borrow_and_auto_retry() {
        let mut w = test_world("no_channel_budget");
        let cid = w.player_corp_id.clone();
        let pid = w.player_polity_id.clone();
        let partner = w.polities.keys().find(|p| **p != pid).unwrap().clone();
        let res = "alloys";
        zero_domestic_stock(&mut w, &pid, res);

        // Open TradePact with foreign partner who has plenty of alloys.
        let p_cap = w.polities[&partner].capital_system_id.clone();
        let h_cap = w.polities[&pid].capital_system_id.clone();
        w.galaxy.systems.get_mut(&h_cap).unwrap().neighbors.push(p_cap.clone());
        w.galaxy.systems.get_mut(&p_cap).unwrap().neighbors.push(h_cap.clone());
        w.polities.get_mut(&pid).unwrap().diplomacy.insert(partner.clone(), DiplomaticState::TradePact);
        w.polities.get_mut(&partner).unwrap().diplomacy.insert(pid.clone(), DiplomaticState::TradePact);
        w.assets
            .add_stock(OwnerId::Market(partner.clone()), LocationId::System(p_cap.clone()), ItemKey::resource(res), None, Milli::from_int(50))
            .unwrap();

        // DomesticOnly job MUST NOT buy from foreign partner, MUST NOT borrow, and MUST record gap!
        push_waiting_job(&mut w, &cid, "job_dom", res, Milli::from_int(10), Milli::from_int(10), Milli::from_int(60), JitProcurementChannel::DomesticOnly, 60);
        w.corps.get_mut(&cid).unwrap().shipyard_jobs.last_mut().unwrap().spot_replacement = true;
        let mut notes = Vec::new();
        let mut noop = |_: &str, _: Milli, _: &corporate_market::FillSummary| {};
        auto_replace_missing_materials(
            &mut w,
            &cid,
            |world, c, _| world.ledger.balance(&AccountId::Corp(c.id.clone())),
            false,
            &mut noop,
            &mut notes,
        )
        .unwrap();
        assert_eq!(w.corps[&cid].shipyard_jobs[0].materials_due[res], Milli::from_int(10));
        assert!(w.ledger.material_gaps.contains_key("job_dom:alloys"));
        assert!(w.ledger.material_gaps["job_dom:alloys"].reason.contains("国内"));
        let debt = super::super::banking::view(&w, &Seat::Corp { corp_id: cid.clone() })
            .map_or(Milli::ZERO, |v| v.principal);
        assert_eq!(debt, Milli::ZERO);

        // Now restrict cash to 0 while domestic stock returns -> budget cap blocks with zero auto-borrowing!
        w.assets
            .add_stock(OwnerId::Market(pid.clone()), LocationId::System(h_cap.clone()), ItemKey::resource(res), None, Milli::from_int(20))
            .unwrap();
        auto_replace_missing_materials(&mut w, &cid, |_, _, _| Milli::ZERO, false, &mut noop, &mut notes).unwrap();
        assert_eq!(w.corps[&cid].shipyard_jobs[0].materials_due[res], Milli::from_int(10));
        assert!(w.ledger.material_gaps["job_dom:alloys"].reason.contains("现金不足"));
        let debt2 = super::super::banking::view(&w, &Seat::Corp { corp_id: cid.clone() })
            .map_or(Milli::ZERO, |v| v.principal);
        assert_eq!(debt2, Milli::ZERO);

        // Once cash is available, auto-retry immediately fills the gap and clears MaterialGapNotice!
        auto_replace_missing_materials(
            &mut w,
            &cid,
            |world, c, _| world.ledger.balance(&AccountId::Corp(c.id.clone())),
            false,
            &mut noop,
            &mut notes,
        )
        .unwrap();
        assert!(w.corps[&cid].shipyard_jobs[0].materials_due.is_empty());
        assert!(!w.ledger.material_gaps.contains_key("job_dom:alloys"));

        // InternationalOnly + hard import embargo -> blocked & gap recorded!
        w.polities.get_mut(&pid).unwrap().fiscal.tariffs.insert(
            res.into(),
            ResourceTariffConfig { import_embargo: true, ..Default::default() },
        );
        push_waiting_job(&mut w, &cid, "job_intl_emb", res, Milli::from_int(5), Milli::from_int(5), Milli::from_int(30), JitProcurementChannel::InternationalOnly, 60);
        w.corps.get_mut(&cid).unwrap().shipyard_jobs.last_mut().unwrap().spot_replacement = true;
        auto_replace_missing_materials(
            &mut w,
            &cid,
            |world, c, _| world.ledger.balance(&AccountId::Corp(c.id.clone())),
            false,
            &mut noop,
            &mut notes,
        )
        .unwrap();
        assert!(w.ledger.material_gaps.contains_key("job_intl_emb:alloys"));
        assert!(w.ledger.material_gaps["job_intl_emb:alloys"].reason.contains("禁运"));
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn late_duplicate_transit_arrival_and_loss_notices_are_idempotent() {
        let mut w = test_world("dup_notice");
        let cid = w.player_corp_id.clone();
        let pid = w.player_polity_id.clone();
        let cap_sys = w.polities[&pid].capital_system_id.clone();
        let res = "alloys";
        push_waiting_job(&mut w, &cid, "job_dup", res, Milli::from_int(20), Milli::from_int(20), Milli::from_int(200), JitProcurementChannel::DomesticOnly, 60);
        let sup = MaterialSupplierKind::DomesticMarket { polity_id: pid.clone() };
        w.ledger.insert_material_order(
            "mpo_dup".into(),
            MaterialPurchaseOrder {
                id: "mpo_dup".into(),
                job_id: "job_dup".into(),
                corp_id: cid.clone(),
                resource_id: res.into(),
                supplier: sup.clone(),
                supplier_key: sup.key(),
                is_replacement: false,
                parent_po_id: None,
                order_day: 1,
                original_due_day: 10,
                latest_eta_day: 10,
                staging_deadline_day: 60,
                unit_price: Milli::from_int(10),
                prepaid_total: Milli::from_int(200),
                prepaid_remaining: Milli::ZERO,
                ordered_qty: Milli::from_int(20),
                received_qty: Milli::ZERO,
                in_transit_qty: Milli::from_int(20),
                pending_qty: Milli::ZERO,
                cancelled_qty: Milli::ZERO,
                refunded_qty: Milli::ZERO,
                refund_cash_paid: Milli::ZERO,
                receivable_balance: Milli::ZERO,
                status: MaterialOrderStatus::Open,
                route_temporarily_blocked: false,
                cancel_reason: None,
                in_transit_batches: vec![
                    MaterialTransitBatch {
                        batch_id: "b1".into(),
                        po_id: "mpo_dup".into(),
                        job_id: "job_dup".into(),
                        resource_id: res.into(),
                        supplier: sup.clone(),
                        origin_system_id: cap_sys.clone(),
                        dest_system_id: cap_sys.clone(),
                        qty: Milli::from_int(12),
                        unit_price: Milli::from_int(10),
                        dispatched_day: 1,
                        original_eta_day: 9,
                        latest_eta_day: 9,
                        freight_reserved_days: 8,
                        status: TransitBatchStatus::InTransit,
                        settled_notice_id: None,
                        fallback_owner: None,
                        fallback_location: None,
                    },
                    MaterialTransitBatch {
                        batch_id: "b2".into(),
                        po_id: "mpo_dup".into(),
                        job_id: "job_dup".into(),
                        resource_id: res.into(),
                        supplier: sup,
                        origin_system_id: cap_sys.clone(),
                        dest_system_id: cap_sys,
                        qty: Milli::from_int(8),
                        unit_price: Milli::from_int(10),
                        dispatched_day: 1,
                        original_eta_day: 9,
                        latest_eta_day: 9,
                        freight_reserved_days: 8,
                        status: TransitBatchStatus::InTransit,
                        settled_notice_id: None,
                        fallback_owner: None,
                        fallback_location: None,
                    },
                ],
                cancellation_processed: false,
            },
        );

        assert_eq!(confirm_transit_batch_delivered(&mut w, "mpo_dup", "b1", Some("n1")).unwrap(), Milli::from_int(12));
        // Duplicate late arrival notice AND late loss notice on b1 are 100% no-ops!
        assert_eq!(confirm_transit_batch_delivered(&mut w, "mpo_dup", "b1", Some("n1_late")).unwrap(), Milli::ZERO);
        assert_eq!(confirm_transit_batch_lost(&mut w, "mpo_dup", "b1", Some("n1_lost"), "late").unwrap(), Milli::ZERO);
        assert_eq!(w.ledger.material_orders["mpo_dup"].received_qty, Milli::from_int(12));
        assert_eq!(w.corps[&cid].shipyard_jobs[0].materials_due[res], Milli::from_int(8));

        // Confirm b2 lost -> releases in_transit_qty so compute_replacement_qty exposes exact 8!
        assert_eq!(confirm_transit_batch_lost(&mut w, "mpo_dup", "b2", Some("n2_lost"), "raided").unwrap(), Milli::from_int(8));
        assert_eq!(confirm_transit_batch_lost(&mut w, "mpo_dup", "b2", Some("n2_dup"), "raided").unwrap(), Milli::ZERO);
        assert_eq!(confirm_transit_batch_delivered(&mut w, "mpo_dup", "b2", Some("n2_late")).unwrap(), Milli::ZERO);
        assert_eq!(w.ledger.material_orders["mpo_dup"].in_transit_qty, Milli::ZERO);
        assert_eq!(compute_replacement_qty(&w, &w.corps[&cid].shipyard_jobs[0], res), Milli::from_int(8));
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn job_cancellation_refunds_pending_conserves_in_transit_and_stops_replacement() {
        let mut w = test_world("job_cancel");
        let cid = w.player_corp_id.clone();
        let pid = w.player_polity_id.clone();
        let corp_acc = AccountId::Corp(cid.clone());
        let cap_sys = w.polities[&pid].capital_system_id.clone();
        let res = "alloys";
        let job_id = "job_cancel_me";
        let bill = account(job_id);
        w.ledger.transfer(corp_acc.clone(), bill.clone(), Milli::from_int(100), "pre", None).unwrap();
        push_waiting_job(&mut w, &cid, job_id, res, Milli::from_int(20), Milli::from_int(20), Milli::from_int(200), JitProcurementChannel::DomesticOnly, 60);
        w.corps.get_mut(&cid).unwrap().shipyard_jobs[0].spot_replacement = true;
        let sup = MaterialSupplierKind::DomesticMarket { polity_id: pid.clone() };
        w.ledger.insert_material_order(
            "mpo_c".into(),
            MaterialPurchaseOrder {
                id: "mpo_c".into(),
                job_id: job_id.into(),
                corp_id: cid.clone(),
                resource_id: res.into(),
                supplier: sup.clone(),
                supplier_key: sup.key(),
                is_replacement: false,
                parent_po_id: None,
                order_day: 1,
                original_due_day: 31,
                latest_eta_day: 31,
                staging_deadline_day: 60,
                unit_price: Milli::from_int(10),
                prepaid_total: Milli::from_int(200),
                prepaid_remaining: Milli::from_int(100),
                ordered_qty: Milli::from_int(20),
                received_qty: Milli::ZERO,
                in_transit_qty: Milli::from_int(10),
                pending_qty: Milli::from_int(10),
                cancelled_qty: Milli::ZERO,
                refunded_qty: Milli::ZERO,
                refund_cash_paid: Milli::ZERO,
                receivable_balance: Milli::ZERO,
                status: MaterialOrderStatus::Open,
                route_temporarily_blocked: false,
                cancel_reason: None,
                in_transit_batches: vec![MaterialTransitBatch {
                    batch_id: "b_keep".into(),
                    po_id: "mpo_c".into(),
                    job_id: job_id.into(),
                    resource_id: res.into(),
                    supplier: sup,
                    origin_system_id: cap_sys.clone(),
                    dest_system_id: cap_sys.clone(),
                    qty: Milli::from_int(10),
                    unit_price: Milli::from_int(10),
                    dispatched_day: 1,
                    original_eta_day: 9,
                    latest_eta_day: 9,
                    freight_reserved_days: 8,
                    status: TransitBatchStatus::InTransit,
                    settled_notice_id: None,
                    fallback_owner: None,
                    fallback_location: None,
                }],
                cancellation_processed: false,
            },
        );
        w.ledger.material_gaps.insert(
            format!("{job_id}:{res}"),
            MaterialGapNotice {
                job_id: job_id.into(),
                resource_id: res.into(),
                gap_qty: Milli::from_int(10),
                estimated_cost: Milli::from_int(100),
                available_cash: Milli::from_int(50),
                reason: "test".into(),
                last_checked_day: 1,
            },
        );

        let cash_before = w.ledger.balance(&corp_acc);
        super::super::corp_industry::cancel_ship_build(&mut w, &cid, job_id).unwrap();
        assert!(w.corps[&cid].shipyard_jobs.is_empty());
        assert!(!w.ledger.material_gaps.contains_key(&format!("{job_id}:{res}")));
        assert_eq!(w.ledger.material_orders["mpo_c"].pending_qty, Milli::ZERO);
        assert_eq!(w.ledger.material_orders["mpo_c"].refund_cash_paid, Milli::from_int(100));
        assert!(w.ledger.balance(&corp_acc) >= cash_before + Milli::from_int(100));

        // Subsequent auto-replacement does nothing for cancelled job!
        let cash_post = w.ledger.balance(&corp_acc);
        let mut notes = Vec::new();
        let mut noop = |_: &str, _: Milli, _: &corporate_market::FillSummary| {};
        auto_replace_missing_materials(
            &mut w,
            &cid,
            |world, c, _| world.ledger.balance(&AccountId::Corp(c.id.clone())),
            false,
            &mut noop,
            &mut notes,
        )
        .unwrap();
        assert_eq!(w.ledger.balance(&corp_acc), cash_post);

        // When the already in-transit batch arrives, physical goods land in Corp HQ stock!
        let hq_loc = LocationId::System(cap_sys);
        let stock_before = w.assets.stock(&OwnerId::Corp(cid.clone()), &hq_loc, &ItemKey::resource(res), None);
        w.clock.day += 10;
        step_in_transit_batches(&mut w, Some(&cid), &mut notes).unwrap();
        assert_eq!(
            w.assets.stock(&OwnerId::Corp(cid), &hq_loc, &ItemKey::resource(res), None),
            stock_before + Milli::from_int(10)
        );
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn cross_border_replacement_splits_suppliers_skips_unrecovered_failed_and_respects_locked_unused() {
        let mut w = test_world("cross_border_split");
        let cid = w.player_corp_id.clone();
        let pid = w.player_polity_id.clone();
        let partner = w.polities.keys().find(|p| **p != pid).unwrap().clone();
        let cap_pid = w.polities[&pid].capital_planet_id.clone();
        let cap_sys = w.polities[&pid].capital_system_id.clone();
        let p_cap = w.polities[&partner].capital_system_id.clone();
        let res = "alloys";
        zero_domestic_stock(&mut w, &pid, res);

        // Connect host capital directly to partner capital (1 hop) with TradePact + 10% import tariff.
        // Price domestic lower than partner so candidate ranking chooses domestic first (10 units)
        // and splits the remaining 15 units onto the cross-border partner!
        w.markets.domestic.get_mut(&pid).unwrap().prices.insert(res.into(), Milli::from_int(5));
        w.markets.domestic.get_mut(&partner).unwrap().prices.insert(res.into(), Milli::from_int(8));
        w.galaxy.systems.get_mut(&cap_sys).unwrap().neighbors.push(p_cap.clone());
        w.galaxy.systems.get_mut(&p_cap).unwrap().neighbors.push(cap_sys.clone());
        w.polities.get_mut(&pid).unwrap().diplomacy.insert(partner.clone(), DiplomaticState::TradePact);
        w.polities.get_mut(&partner).unwrap().diplomacy.insert(pid.clone(), DiplomaticState::TradePact);
        w.polities.get_mut(&pid).unwrap().fiscal.tariffs.insert(
            res.into(),
            ResourceTariffConfig { import_bp: 1_000, import_embargo: false, ..Default::default() },
        );

        // Domestic F1 halted (even if it had leftover inventory, suspended == true -> skipped!)
        let f1_id = w.galaxy.planets[&cap_pid].dev.firms[&FirmSector::HeavyAlloy].id.clone();
        {
            let f1 = w.galaxy.planets.get_mut(&cap_pid).unwrap().dev.firms.get_mut(&FirmSector::HeavyAlloy).unwrap();
            f1.suspended = true;
            f1.output_inventory.insert(res.into(), Milli::from_int(50));
        }
        let f1_key = MaterialSupplierKind::DomesticFirm { planet_id: cap_pid.clone(), firm_id: f1_id }.key();

        // Domestic capital market has only 10 units; Foreign Partner has 50 units!
        zero_domestic_stock(&mut w, &partner, res);
        w.assets
            .add_stock(OwnerId::Market(pid.clone()), LocationId::System(cap_sys.clone()), ItemKey::resource(res), None, Milli::from_int(10))
            .unwrap();
        w.assets
            .add_stock(OwnerId::Market(partner.clone()), LocationId::System(p_cap.clone()), ItemKey::resource(res), None, Milli::from_int(50))
            .unwrap();

        // Job needs 35 remaining, has 10 locked_unused_stock -> exact repl_qty = 25 (splits: 10 domestic + 15 cross-border!).
        let stage_dl_xb = w.clock.day + 60;
        push_waiting_job(&mut w, &cid, "job_xb", res, Milli::from_int(35), Milli::from_int(35), Milli::from_int(350), JitProcurementChannel::AutoCheapest, stage_dl_xb);
        {
            let j = w.corps.get_mut(&cid).unwrap().shipyard_jobs.last_mut().unwrap();
            j.spot_replacement = true;
            j.locked_unused_stock.insert(res.into(), Milli::from_int(10));
            j.failed_suppliers.insert(res.into(), vec![f1_key.clone()]);
        }
        assert_eq!(compute_replacement_qty(&w, &w.corps[&cid].shipyard_jobs[0], res), Milli::from_int(25));

        let partner_pool_before = w.ledger.balance(&AccountId::DomesticCorpPool(partner.clone()));
        let pol_before = w.ledger.balance(&AccountId::Polity(pid.clone()));
        let hauler_before = w.ledger.balance(&haulers::account(&pid));
        let freight_before = mobilization::free(&w, &pid);
        let money_before = w.ledger.cumulative_external_flow;

        let mut notes = Vec::new();
        let mut noop = |_: &str, _: Milli, _: &corporate_market::FillSummary| {};
        auto_replace_missing_materials(
            &mut w,
            &cid,
            |world, c, _| world.ledger.balance(&AccountId::Corp(c.id.clone())),
            false,
            &mut noop,
            &mut notes,
        )
        .unwrap();

        // F1 was skipped (50 still untouched); 10 bought domestic (immediate), 15 bought cross-border (in transit 8d)!
        assert_eq!(
            w.galaxy.planets[&cap_pid].dev.firms[&FirmSector::HeavyAlloy].output_inventory[res],
            Milli::from_int(50)
        );
        assert_eq!(
            w.assets.stock(&OwnerId::Market(pid.clone()), &LocationId::System(cap_sys.clone()), &ItemKey::resource(res), None),
            Milli::ZERO
        );
        assert_eq!(
            w.assets.stock(&OwnerId::Market(partner.clone()), &LocationId::System(p_cap), &ItemKey::resource(res), None),
            Milli::from_int(35)
        );
        assert!(w.ledger.balance(&AccountId::DomesticCorpPool(partner.clone())) > partner_pool_before);
        assert!(w.ledger.balance(&AccountId::Polity(pid.clone())) > pol_before); // real import duty collected!
        assert!(w.ledger.balance(&haulers::account(&pid)) > hauler_before); // real freight paid!
        assert_eq!(mobilization::free(&w, &pid), freight_before - Milli::from_int(15));

        // 15 cross-border in transit + 10 locked_unused = 25 remaining due; repl_qty == 0!
        let j_mid = &w.corps[&cid].shipyard_jobs[0];
        assert_eq!(j_mid.materials_due[res], Milli::from_int(25));
        assert_eq!(compute_replacement_qty(&w, j_mid, res), Milli::ZERO);

        // Verify SeatView privacy: Lord without audit_right sees empty POs; Lord with audit_right & Corp see both split POs!
        w.charter.audit_right = false;
        let lord_view = super::super::projection::project_seat_view(&w, &Seat::Lord { polity_id: pid.clone() });
        assert!(lord_view.corp.shipyard_jobs[0].material_orders.is_empty());
        assert!(lord_view.corp.total_material_receivables.is_none());
        w.charter.audit_right = true;
        let lord_audit_view = super::super::projection::project_seat_view(&w, &Seat::Lord { polity_id: pid.clone() });
        assert_eq!(lord_audit_view.corp.shipyard_jobs[0].material_orders.len(), 2);
        let corp_view = super::super::projection::project_seat_view(&w, &Seat::Corp { corp_id: cid.clone() });
        assert_eq!(corp_view.corp.shipyard_jobs[0].material_orders.len(), 2);

        // Advance 8 days -> cross-border 15 arrives, then locked_unused 10 offsets remaining -> materials_due empty!
        w.clock.day += 8;
        step_in_transit_batches(&mut w, Some(&cid), &mut notes).unwrap();
        auto_replace_missing_materials(
            &mut w,
            &cid,
            |world, c, _| world.ledger.balance(&AccountId::Corp(c.id.clone())),
            false,
            &mut noop,
            &mut notes,
        )
        .unwrap();
        assert!(w.corps[&cid].shipyard_jobs[0].materials_due.is_empty());
        assert_eq!(w.ledger.cumulative_external_flow, money_before);
        w.ledger.verify_invariants().unwrap();
    }
}
