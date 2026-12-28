//! Deterministic pure-integer generator for Asymmetric Non-Human Wild Faction &
//! Living Void Bio-Swarm Ship Interior Architectures (`06_final_design.md §2–§3`).
//!
//! Architecture split:
//! - Layer-3 Rust topological operators: SplitMix64 PRNG, Union-Find spanning tree `T`,
//!   BFS minimum-hop distance solver, and topological invariant verifier.
//! - Layer-2 Data + Lua procedural grammar: all faction room quotas, edge probabilities,
//!   Rift phase fold counts, VoidOrganism immune/entry hop requirements, and internal reserve heads
//!   are read from `BakedLutBank.baked_rules["/alien_hulls/grammar/..."]`
//!   (`data/v2/shipbuilding/alien_and_damage.json` + `scripts/v2/formulas/baked_ship_damage.lua`),
//!   preserving `DailyLuaCalls == 0` during daily brood/raider spawns!

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use sc_v2_data::ops::lut::BakedLutBank;
use sc_v2_data::types::CompiledV2Data;
use serde_json::Value;

use crate::v2::ship::boarding_graph::{canonical_edge, BoardingGraph};
use crate::v2::ship::geometry::{
    build_3d_structural_edges_with_data, build_deck_geometry_with_data, DeckGeometryCanvas,
};
use crate::v2::ship::layout::{
    AlienCellKind, AlienLayout, AlienRuntime, CellId, DeckBlockPlacement, DeckLayout,
    HullArchitectureStyle, MobilityState, PhaseEdge, PowerHeatGear, ShipDeckRuntimeState,
};
use crate::v2::ship_blocks::{BlockChassisTier, KeelMaterialTier};
use crate::v2::types::MaterialFamily;

/// Deterministic SplitMix64 PRNG (pure integer, zero external state).
#[derive(Clone)]
struct DetRng {
    state: u64,
}

impl DetRng {
    fn new(seed: u64) -> Self {
        Self {
            state: seed ^ 0x9E37_79B9_7F4A_7C15,
        }
    }

    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn next_bp(&mut self) -> u32 {
        (self.next_u64() % 10_000) as u32
    }

    fn shuffle<T>(&mut self, items: &mut [T]) {
        if items.len() <= 1 {
            return;
        }
        for i in (1..items.len()).rev() {
            let j = (self.next_u64() % ((i + 1) as u64)) as usize;
            items.swap(i, j);
        }
    }
}

#[inline]
fn lut_bool(luts: &BakedLutBank, pointer: &str, fallback: bool) -> bool {
    luts.rule_at(pointer)
        .and_then(Value::as_bool)
        .unwrap_or(fallback)
}

/// Deterministic FNV-1a 64-bit hash for `(world_seed, ship_id, style)` seeding.
pub fn alien_hull_seed(world_seed: &str, ship_id: &str, style: HullArchitectureStyle) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in world_seed
        .bytes()
        .chain([0xff])
        .chain(ship_id.bytes())
        .chain([0xfe])
        .chain(style.as_str().bytes())
    {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01B3);
    }
    h
}

struct UnionFind {
    parent: Vec<usize>,
}

impl UnionFind {
    fn new(n: usize) -> Self {
        Self {
            parent: (0..n).collect(),
        }
    }

    fn find(&mut self, mut x: usize) -> usize {
        while self.parent[x] != x {
            self.parent[x] = self.parent[self.parent[x]];
            x = self.parent[x];
        }
        x
    }

    fn union(&mut self, a: usize, b: usize) -> bool {
        let ra = self.find(a);
        let rb = self.find(b);
        if ra == rb {
            return false;
        }
        if ra < rb {
            self.parent[rb] = ra;
        } else {
            self.parent[ra] = rb;
        }
        true
    }
}

/// Build a deterministic spanning tree `T` over `0..cell_count` from candidate undirected 3D edges,
/// preferring same-deck edges first (and spine shafts for cross-deck hops) so every tree edge is
/// cleanly traversable by regular infantry without vertical drilling!
fn build_spanning_tree(
    geo: &DeckGeometryCanvas,
    all_edges: &[(CellId, CellId, bool)],
    rng: &mut DetRng,
    prefer_spine_shafts: bool,
) -> (Vec<(CellId, CellId)>, Vec<(CellId, CellId, bool)>) {
    let n = geo.cells.len();
    let mut same_deck: Vec<(CellId, CellId, bool)> = Vec::new();
    let mut cross_spine: Vec<(CellId, CellId, bool)> = Vec::new();
    let mut cross_other: Vec<(CellId, CellId, bool)> = Vec::new();

    for &(u, v, cross) in all_edges {
        if !cross {
            same_deck.push((u, v, false));
        } else if prefer_spine_shafts
            && geo.cells.get(u as usize).is_some_and(|c| c.is_spine)
            && geo.cells.get(v as usize).is_some_and(|c| c.is_spine)
        {
            cross_spine.push((u, v, true));
        } else {
            cross_other.push((u, v, true));
        }
    }
    rng.shuffle(&mut same_deck);
    rng.shuffle(&mut cross_spine);
    rng.shuffle(&mut cross_other);

    let mut ordered = Vec::with_capacity(all_edges.len());
    ordered.extend(same_deck);
    ordered.extend(cross_spine);
    ordered.extend(cross_other);

    let mut uf = UnionFind::new(n);
    let mut tree = Vec::with_capacity(n.saturating_sub(1));
    let mut leftovers = Vec::new();

    for (u, v, cross) in ordered {
        let e = canonical_edge(u, v);
        if uf.union(e.0 as usize, e.1 as usize) {
            tree.push(e);
        } else {
            leftovers.push((e.0, e.1, cross));
        }
    }
    tree.sort();
    tree.dedup();
    (tree, leftovers)
}

/// Compute BFS distances from a target cell over an undirected edge list.
fn bfs_distances_from(cell_count: usize, edges: &[(CellId, CellId)], start: CellId) -> Vec<u8> {
    let mut adj: Vec<Vec<CellId>> = vec![Vec::new(); cell_count];
    for &(u, v) in edges {
        if (u as usize) < cell_count && (v as usize) < cell_count {
            adj[u as usize].push(v);
            adj[v as usize].push(u);
        }
    }
    let mut dist = vec![u8::MAX; cell_count];
    if (start as usize) >= cell_count {
        return dist;
    }
    let mut queue = std::collections::VecDeque::new();
    dist[start as usize] = 0;
    queue.push_back(start);
    while let Some(c) = queue.pop_front() {
        let next_d = dist[c as usize].saturating_add(1);
        for &nb in &adj[c as usize] {
            if dist[nb as usize] == u8::MAX {
                dist[nb as usize] = next_d;
                queue.push_back(nb);
            }
        }
    }
    dist
}

fn exposed_mask_from_geo(geo: &DeckGeometryCanvas) -> u64 {
    let mut mask = 0u64;
    for c in &geo.cells {
        if !c.is_enclosed_core {
            mask |= BoardingGraph::cell_bit(c.cell_id);
        }
    }
    mask
}

/// Compile a deterministic non-human `DeckLayout` with `alien: Some(AlienLayout)` bound to `(data, luts)`.
pub fn compile_alien_deck_layout_with_data(
    data: &Arc<CompiledV2Data>,
    luts: &BakedLutBank,
    style: HullArchitectureStyle,
    chassis: BlockChassisTier,
    seed: u64,
) -> DeckLayout {
    if style == HullArchitectureStyle::ImperialModular {
        return crate::v2::ship::synthesize_multideck_preset_with_data(data, chassis, "balanced");
    }

    let geo = build_deck_geometry_with_data(data, chassis);
    let n = geo.cells.len();
    let all_edges = build_3d_structural_edges_with_data(data, chassis, false);
    let exposed_mask = exposed_mask_from_geo(&geo);
    let mut rng = DetRng::new(seed);

    let (cells, base_edges, blocked_edges, phase_edges, phase_offset, boarding_entry_mask) =
        match style {
            HullArchitectureStyle::IronfangScrap => {
                let prefer_spine = lut_bool(
                    luts,
                    "/alien_hulls/grammar/ironfang_scrap/prefer_spine_shafts",
                    false,
                );
                let extra_prob = luts.rule_i64(
                    "/alien_hulls/grammar/ironfang_scrap/extra_base_edge_prob_bp",
                    3_500,
                ) as u32;
                let blocked_cum_prob = luts.rule_i64(
                    "/alien_hulls/grammar/ironfang_scrap/blocked_edge_cum_prob_bp",
                    6_000,
                ) as u32;
                let boiler_div = luts
                    .rule_i64("/alien_hulls/grammar/ironfang_scrap/boiler_div", 5)
                    .max(1) as usize;
                let barricade_div = luts
                    .rule_i64("/alien_hulls/grammar/ironfang_scrap/barricade_div", 5)
                    .max(1) as usize;
                let bilge_div = luts
                    .rule_i64("/alien_hulls/grammar/ironfang_scrap/bilge_div", 7)
                    .max(1) as usize;

                let (tree, leftovers) = build_spanning_tree(&geo, &all_edges, &mut rng, prefer_spine);
                let mut base_edges = tree.clone();
                let mut blocked_edges = Vec::new();
                for (u, v, _cross) in leftovers {
                    let r = rng.next_bp();
                    if r < extra_prob {
                        base_edges.push(canonical_edge(u, v));
                    } else if r < blocked_cum_prob {
                        blocked_edges.push(canonical_edge(u, v));
                    }
                }
                base_edges.sort();
                base_edges.dedup();
                blocked_edges.sort();
                blocked_edges.dedup();

                let mut cells = vec![AlienCellKind::IronfangShantyWarren; n];
                let throne_cell = geo
                    .cells
                    .iter()
                    .find(|c| c.is_enclosed_core)
                    .or_else(|| geo.cells.iter().rev().find(|c| c.is_spine && c.is_stern_row))
                    .map(|c| c.cell_id)
                    .unwrap_or(0);
                cells[throne_cell as usize] = AlienCellKind::IronfangWarbossThrone;

                let mut pool: Vec<CellId> = (0..n as u8).filter(|&c| c != throne_cell).collect();
                rng.shuffle(&mut pool);
                let boiler_cnt = (n / boiler_div).max(1);
                let barricade_cnt = (n / barricade_div).max(1);
                let bilge_cnt = (n / bilge_div).max(1);
                for (i, cid) in pool.into_iter().enumerate() {
                    cells[cid as usize] = if i < boiler_cnt {
                        AlienCellKind::IronfangSlagBoiler
                    } else if i < boiler_cnt + barricade_cnt {
                        AlienCellKind::IronfangJunkBarricade
                    } else if i < boiler_cnt + barricade_cnt + bilge_cnt {
                        AlienCellKind::IronfangFungalBilge
                    } else {
                        AlienCellKind::IronfangShantyWarren
                    };
                }
                (cells, base_edges, blocked_edges, Vec::new(), 0, exposed_mask)
            }

            HullArchitectureStyle::StarweaveCrystal => {
                let prefer_spine = lut_bool(
                    luts,
                    "/alien_hulls/grammar/starweave_crystal/prefer_spine_shafts",
                    true,
                );
                let cross_prob = luts.rule_i64(
                    "/alien_hulls/grammar/starweave_crystal/cross_deck_edge_prob_bp",
                    2_500,
                ) as u32;
                let (tree, leftovers) = build_spanning_tree(&geo, &all_edges, &mut rng, prefer_spine);
                let mut base_edges = tree;
                for (u, v, cross) in leftovers {
                    if !cross || rng.next_bp() < cross_prob {
                        base_edges.push(canonical_edge(u, v));
                    }
                }
                base_edges.sort();
                base_edges.dedup();

                let mut cells = vec![AlienCellKind::StarweaveCrystalGallery; n];
                let core_ids: Vec<CellId> = geo
                    .cells
                    .iter()
                    .filter(|c| c.is_enclosed_core)
                    .map(|c| c.cell_id)
                    .collect();
                let spire_cell = core_ids
                    .first()
                    .copied()
                    .or_else(|| {
                        geo.cells
                            .iter()
                            .find(|c| c.is_spine && c.is_bow_row)
                            .map(|c| c.cell_id)
                    })
                    .unwrap_or(0);
                let sanctum_cell = core_ids
                    .get(1)
                    .copied()
                    .or_else(|| {
                        geo.cells
                            .iter()
                            .find(|c| c.is_spine && c.cell_id != spire_cell)
                            .map(|c| c.cell_id)
                    })
                    .unwrap_or((n.saturating_sub(1)) as u8);
                let sail_cell = geo
                    .cells
                    .iter()
                    .rev()
                    .find(|c| c.is_spine && c.cell_id != spire_cell && c.cell_id != sanctum_cell)
                    .map(|c| c.cell_id)
                    .unwrap_or((n.saturating_sub(2)) as u8);

                cells[spire_cell as usize] = AlienCellKind::StarweaveSpireBridge;
                cells[sanctum_cell as usize] = AlienCellKind::StarweaveSoulSanctum;
                cells[sail_cell as usize] = AlienCellKind::StarweaveSailHeart;

                let prism_target = match chassis {
                    BlockChassisTier::Small => {
                        luts.rule_i64("/alien_hulls/grammar/starweave_crystal/prisms_small", 1)
                    }
                    BlockChassisTier::Medium => {
                        luts.rule_i64("/alien_hulls/grammar/starweave_crystal/prisms_medium", 2)
                    }
                    BlockChassisTier::Capital | BlockChassisTier::Titan => luts.rule_i64(
                        "/alien_hulls/grammar/starweave_crystal/prisms_capital_plus",
                        4,
                    ),
                }
                .max(0) as usize;
                let mut prism_cands: Vec<CellId> = (0..n as u8)
                    .filter(|&c| c != spire_cell && c != sanctum_cell && c != sail_cell)
                    .collect();
                rng.shuffle(&mut prism_cands);
                for cid in prism_cands.into_iter().take(prism_target) {
                    cells[cid as usize] = AlienCellKind::StarweaveResonancePrism;
                }
                (cells, base_edges, Vec::new(), Vec::new(), 0, exposed_mask)
            }

            HullArchitectureStyle::SilicantForge => {
                let mut base_edges = Vec::new();
                for &(u, v, cross) in &all_edges {
                    let spine_pair = geo.cells.get(u as usize).is_some_and(|c| c.is_spine)
                        && geo.cells.get(v as usize).is_some_and(|c| c.is_spine);
                    if !cross || spine_pair {
                        base_edges.push(canonical_edge(u, v));
                    }
                }
                base_edges.sort();
                base_edges.dedup();

                let mut cells = vec![AlienCellKind::SilicantVacuumFoundry; n];
                let core_ids: Vec<CellId> = geo
                    .cells
                    .iter()
                    .filter(|c| c.is_enclosed_core)
                    .map(|c| c.cell_id)
                    .collect();
                let nexus_cell = core_ids
                    .first()
                    .copied()
                    .or_else(|| {
                        geo.cells
                            .iter()
                            .find(|c| c.is_spine && c.is_bow_row)
                            .map(|c| c.cell_id)
                    })
                    .unwrap_or(0);
                let vault_cell = core_ids
                    .get(1)
                    .copied()
                    .or_else(|| {
                        geo.cells
                            .iter()
                            .rev()
                            .find(|c| c.is_spine && c.cell_id != nexus_cell)
                            .map(|c| c.cell_id)
                    })
                    .unwrap_or((n.saturating_sub(1)) as u8);
                cells[nexus_cell as usize] = AlienCellKind::SilicantCogNexus;
                cells[vault_cell as usize] = AlienCellKind::SilicantRelicVault;

                let furnace_target = match chassis {
                    BlockChassisTier::Small => {
                        luts.rule_i64("/alien_hulls/grammar/silicant_forge/furnaces_small", 1)
                    }
                    BlockChassisTier::Medium => {
                        luts.rule_i64("/alien_hulls/grammar/silicant_forge/furnaces_medium", 2)
                    }
                    BlockChassisTier::Capital | BlockChassisTier::Titan => luts.rule_i64(
                        "/alien_hulls/grammar/silicant_forge/furnaces_capital_plus",
                        4,
                    ),
                }
                .max(0) as usize;
                let mut furnace_cands: Vec<CellId> = geo
                    .cells
                    .iter()
                    .filter(|c| c.cell_id != nexus_cell && c.cell_id != vault_cell)
                    .map(|c| c.cell_id)
                    .collect();
                furnace_cands.sort_by_key(|&cid| {
                    let c = &geo.cells[cid as usize];
                    (
                        if c.is_stern_row { 0u8 } else { 1u8 },
                        c.z,
                        if c.is_spine { 0u8 } else { 1u8 },
                        cid,
                    )
                });
                let mut placed_furnaces = BTreeSet::new();
                for cid in furnace_cands.into_iter().take(furnace_target) {
                    cells[cid as usize] = AlienCellKind::SilicantInductionFurnace;
                    placed_furnaces.insert(cid);
                }
                for c in &geo.cells {
                    if c.is_spine
                        && c.cell_id != nexus_cell
                        && c.cell_id != vault_cell
                        && !placed_furnaces.contains(&c.cell_id)
                    {
                        cells[c.cell_id as usize] = AlienCellKind::SilicantCoolantConduit;
                    }
                }
                (cells, base_edges, Vec::new(), Vec::new(), 0, exposed_mask)
            }

            HullArchitectureStyle::InversewakeRift => {
                let prefer_spine = lut_bool(
                    luts,
                    "/alien_hulls/grammar/inversewake_rift/prefer_spine_shafts",
                    true,
                );
                let phase_count = luts
                    .rule_i64("/alien_hulls/grammar/inversewake_rift/phase_count", 3)
                    .max(1) as usize;
                let cap_min_cells = luts
                    .rule_i64("/alien_hulls/grammar/inversewake_rift/capital_min_cells", 36)
                    .max(1) as usize;
                let med_min_cells = luts
                    .rule_i64("/alien_hulls/grammar/inversewake_rift/medium_min_cells", 18)
                    .max(1) as usize;
                let wells_cap = luts
                    .rule_i64("/alien_hulls/grammar/inversewake_rift/wells_capital_plus", 2)
                    .max(0) as usize;
                let wells_def = luts
                    .rule_i64("/alien_hulls/grammar/inversewake_rift/wells_default", 1)
                    .max(0) as usize;
                let gates_cap = luts
                    .rule_i64("/alien_hulls/grammar/inversewake_rift/gates_capital_plus", 6)
                    .max(0) as usize;
                let gates_med = luts
                    .rule_i64("/alien_hulls/grammar/inversewake_rift/gates_medium", 4)
                    .max(0) as usize;
                let gates_sm = luts
                    .rule_i64("/alien_hulls/grammar/inversewake_rift/gates_small", 2)
                    .max(0) as usize;

                let (tree, mut leftovers) =
                    build_spanning_tree(&geo, &all_edges, &mut rng, prefer_spine);
                let mut base_edges = tree;
                let mut phase_edges = Vec::new();
                rng.shuffle(&mut leftovers);
                for (i, (u, v, _cross)) in leftovers.into_iter().enumerate() {
                    let (a, b) = canonical_edge(u, v);
                    phase_edges.push(PhaseEdge {
                        a,
                        b,
                        open_phase: (i % phase_count) as u8,
                    });
                }
                let mut gates: Vec<CellId> = Vec::new();
                let mut cells = vec![AlienCellKind::InversewakeEntropyHall; n];
                let core_ids: Vec<CellId> = geo
                    .cells
                    .iter()
                    .filter(|c| c.is_enclosed_core)
                    .map(|c| c.cell_id)
                    .collect();
                let helm_cell = core_ids
                    .first()
                    .copied()
                    .or_else(|| {
                        geo.cells
                            .iter()
                            .find(|c| c.is_spine && c.is_bow_row)
                            .map(|c| c.cell_id)
                    })
                    .unwrap_or(0);
                let altar_cell = core_ids
                    .get(1)
                    .copied()
                    .or_else(|| {
                        geo.cells
                            .iter()
                            .rev()
                            .find(|c| c.is_spine && c.cell_id != helm_cell)
                            .map(|c| c.cell_id)
                    })
                    .unwrap_or((n.saturating_sub(1)) as u8);
                cells[helm_cell as usize] = AlienCellKind::InversewakeWhisperHelm;
                cells[altar_cell as usize] = AlienCellKind::InversewakeBoneAltar;

                let mut rem: Vec<CellId> = (0..n as u8)
                    .filter(|&c| c != helm_cell && c != altar_cell)
                    .collect();
                rng.shuffle(&mut rem);
                let well_cnt = if n >= cap_min_cells {
                    wells_cap
                } else {
                    wells_def
                };
                let gate_cnt = if n >= cap_min_cells {
                    gates_cap
                } else if n >= med_min_cells {
                    gates_med
                } else {
                    gates_sm
                };
                for (i, cid) in rem.into_iter().enumerate() {
                    if i < well_cnt {
                        cells[cid as usize] = AlienCellKind::InversewakeRiftWell;
                    } else if i < well_cnt + gate_cnt {
                        cells[cid as usize] = AlienCellKind::InversewakePhaseGate;
                        gates.push(cid);
                    }
                }
                let existing: BTreeSet<(CellId, CellId)> = base_edges
                    .iter()
                    .copied()
                    .chain(phase_edges.iter().map(|pe| (pe.a, pe.b)))
                    .collect();
                for pair_idx in 0..(gates.len() / 2) {
                    let e = canonical_edge(gates[pair_idx * 2], gates[pair_idx * 2 + 1]);
                    if !existing.contains(&e) {
                        phase_edges.push(PhaseEdge {
                            a: e.0,
                            b: e.1,
                            open_phase: (pair_idx % phase_count) as u8,
                        });
                    }
                }
                base_edges.sort();
                base_edges.dedup();
                phase_edges.sort();
                phase_edges.dedup();
                let phase_offset = (seed % (phase_count as u64)) as u8;
                (cells, base_edges, Vec::new(), phase_edges, phase_offset, exposed_mask)
            }

            HullArchitectureStyle::VoidOrganism => {
                let prefer_spine = lut_bool(
                    luts,
                    "/alien_hulls/grammar/void_organism/prefer_spine_shafts",
                    true,
                );
                let same_deck_prob = luts.rule_i64(
                    "/alien_hulls/grammar/void_organism/same_deck_extra_prob_bp",
                    5_000,
                ) as u32;
                let imm_cap = luts
                    .rule_i64(
                        "/alien_hulls/grammar/void_organism/immune_nodes_capital_plus",
                        4,
                    )
                    .max(0) as usize;
                let imm_med = luts
                    .rule_i64("/alien_hulls/grammar/void_organism/immune_nodes_medium", 2)
                    .max(0) as usize;
                let hops_cap = luts
                    .rule_i64(
                        "/alien_hulls/grammar/void_organism/min_entry_hops_capital_plus",
                        3,
                    )
                    .max(1) as u8;
                let hops_med = luts
                    .rule_i64(
                        "/alien_hulls/grammar/void_organism/min_entry_hops_medium",
                        2,
                    )
                    .max(1) as u8;
                let des_cap = luts
                    .rule_i64(
                        "/alien_hulls/grammar/void_organism/desired_entries_capital_plus",
                        8,
                    )
                    .max(1) as usize;
                let des_med = luts
                    .rule_i64(
                        "/alien_hulls/grammar/void_organism/desired_entries_medium",
                        5,
                    )
                    .max(1) as usize;
                let fallback_entries = luts
                    .rule_i64("/alien_hulls/grammar/void_organism/fallback_entries", 4)
                    .max(1) as usize;

                let mut cells = vec![AlienCellKind::SwarmDigestiveCavity; n];
                let core_ids: Vec<CellId> = geo
                    .cells
                    .iter()
                    .filter(|c| c.is_enclosed_core)
                    .map(|c| c.cell_id)
                    .collect();

                let (nucleus_cell, heart_cells, immune_target, min_entry_hops, desired_entries) =
                    match chassis {
                        BlockChassisTier::Capital | BlockChassisTier::Titan => {
                            let nuc = core_ids.first().copied().unwrap_or(16);
                            let heart_core = core_ids.get(1).copied().unwrap_or(19);
                            let heart_inner = geo
                                .cells
                                .iter()
                                .find(|c| {
                                    !c.is_enclosed_core
                                        && c.is_spine
                                        && !c.is_bow_row
                                        && !c.is_stern_row
                                        && c.z <= 0
                                        && c.cell_id != nuc
                                        && c.cell_id != heart_core
                                })
                                .map(|c| c.cell_id)
                                .unwrap_or((n.saturating_sub(2)) as u8);
                            (nuc, vec![heart_core, heart_inner], imm_cap, hops_cap, des_cap)
                        }
                        _ => {
                            let nuc = geo
                                .cells
                                .iter()
                                .find(|c| c.z == 0 && c.is_spine && c.is_stern_row)
                                .map(|c| c.cell_id)
                                .unwrap_or((n.saturating_sub(2)) as u8);
                            let heart = geo
                                .cells
                                .iter()
                                .find(|c| {
                                    c.z == 0
                                        && c.is_spine
                                        && !c.is_stern_row
                                        && !c.is_bow_row
                                        && c.cell_id != nuc
                                })
                                .map(|c| c.cell_id)
                                .unwrap_or((n.saturating_sub(5)) as u8);
                            (nuc, vec![heart], imm_med, hops_med, des_med)
                        }
                    };

                let (tree, leftovers) = build_spanning_tree(&geo, &all_edges, &mut rng, prefer_spine);
                let mut base_edges = tree;
                for (u, v, cross) in leftovers {
                    if u == nucleus_cell || v == nucleus_cell {
                        continue;
                    }
                    let spine_pair = geo.cells.get(u as usize).is_some_and(|c| c.is_spine)
                        && geo.cells.get(v as usize).is_some_and(|c| c.is_spine);
                    if spine_pair || (!cross && rng.next_bp() < same_deck_prob) {
                        base_edges.push(canonical_edge(u, v));
                    }
                }
                base_edges.sort();
                base_edges.dedup();

                let dist_to_nuc = bfs_distances_from(n, &base_edges, nucleus_cell);

                let mut entry_cells: Vec<CellId> = geo
                    .cells
                    .iter()
                    .filter(|c| {
                        !c.is_enclosed_core
                            && c.cell_id != nucleus_cell
                            && !heart_cells.contains(&c.cell_id)
                            && dist_to_nuc[c.cell_id as usize] >= min_entry_hops
                            && dist_to_nuc[c.cell_id as usize] < u8::MAX
                    })
                    .map(|c| c.cell_id)
                    .collect();
                entry_cells.sort_by(|&a, &b| {
                    dist_to_nuc[b as usize]
                        .cmp(&dist_to_nuc[a as usize])
                        .then_with(|| a.cmp(&b))
                });
                if entry_cells.len() > desired_entries {
                    entry_cells.truncate(desired_entries);
                }
                if entry_cells.is_empty() {
                    let mut fallback: Vec<CellId> = geo
                        .cells
                        .iter()
                        .filter(|c| {
                            !c.is_enclosed_core
                                && c.cell_id != nucleus_cell
                                && !heart_cells.contains(&c.cell_id)
                        })
                        .map(|c| c.cell_id)
                        .collect();
                    fallback.sort_by(|&a, &b| {
                        dist_to_nuc[b as usize]
                            .cmp(&dist_to_nuc[a as usize])
                            .then_with(|| a.cmp(&b))
                    });
                    entry_cells = fallback.into_iter().take(fallback_entries).collect();
                }

                let mut boarding_entry_mask = 0u64;
                for &ec in &entry_cells {
                    boarding_entry_mask |= BoardingGraph::cell_bit(ec);
                    cells[ec as usize] = AlienCellKind::SwarmChitinWall;
                }

                cells[nucleus_cell as usize] = AlienCellKind::SwarmSynapticNucleus;
                for &hc in &heart_cells {
                    cells[hc as usize] = AlienCellKind::SwarmBioPlasmaHeart;
                }

                let mut immune_cands: Vec<CellId> = (0..n as u8)
                    .filter(|&cid| {
                        cid != nucleus_cell
                            && !heart_cells.contains(&cid)
                            && (boarding_entry_mask & BoardingGraph::cell_bit(cid)) == 0
                    })
                    .collect();
                immune_cands.sort_by_key(|&cid| (dist_to_nuc[cid as usize], cid));
                let mut placed_immune = BTreeSet::new();
                for cid in immune_cands.into_iter().take(immune_target) {
                    cells[cid as usize] = AlienCellKind::SwarmImmuneNode;
                    placed_immune.insert(cid);
                }

                for c in &geo.cells {
                    let cid = c.cell_id;
                    if cid == nucleus_cell
                        || heart_cells.contains(&cid)
                        || placed_immune.contains(&cid)
                        || (boarding_entry_mask & BoardingGraph::cell_bit(cid)) != 0
                    {
                        continue;
                    }
                    if c.is_spine {
                        cells[cid as usize] = AlienCellKind::SwarmVascularArtery;
                    } else if (cid as usize + (seed as usize)) % 2 == 0 {
                        cells[cid as usize] = AlienCellKind::SwarmAcidSac;
                    } else {
                        cells[cid as usize] = AlienCellKind::SwarmDigestiveCavity;
                    }
                }

                (cells, base_edges, Vec::new(), Vec::new(), 0, boarding_entry_mask)
            }

            HullArchitectureStyle::ImperialModular => unreachable!(),
        };

    let blocks: Vec<DeckBlockPlacement> = cells
        .iter()
        .enumerate()
        .map(|(idx, &ak)| DeckBlockPlacement {
            block_id: idx as u8,
            anchor_cell: idx as u8,
            span_rows: 1,
            span_cols: 1,
            compartment: ak.compat_fixed_compartment_with_data(data),
        })
        .collect();

    DeckLayout {
        schema_version: 2,
        chassis,
        legacy_topology_v1: false,
        blocks,
        surface_mounts: BTreeMap::new(),
        external_mounts: BTreeMap::new(),
        reinforce_steel_girders: matches!(chassis, BlockChassisTier::Capital | BlockChassisTier::Titan),
        keel_material: KeelMaterialTier::StandardSteel,
        material_family: MaterialFamily::Superalloy,
        process_id: "proc_standard".to_string(),
        alien: Some(AlienLayout {
            style,
            generator_rev: 1,
            cells,
            base_edges,
            blocked_edges,
            phase_edges,
            phase_offset,
            boarding_entry_mask,
        }),
    }
}

/// Compile a deterministic non-human `DeckLayout` with `alien: Some(AlienLayout)`.
pub fn compile_alien_deck_layout(
    style: HullArchitectureStyle,
    chassis: BlockChassisTier,
    seed: u64,
) -> DeckLayout {
    compile_alien_deck_layout_with_data(
        &CompiledV2Data::official_base(),
        &crate::v2::policy_host::official_base_luts(),
        style,
        chassis,
        seed,
    )
}

/// Initialize a lightweight `ShipDeckRuntimeState` for a Wild Faction or Void Bio-Swarm ship bound to `(data, luts)`.
pub fn init_alien_ship_deck_runtime_with_data(
    data: &Arc<CompiledV2Data>,
    luts: &BakedLutBank,
    style: HullArchitectureStyle,
    chassis: BlockChassisTier,
    seed: u64,
    starweave_soul_quota: i64,
    registered_salvage_bom: BTreeMap<String, i64>,
) -> ShipDeckRuntimeState {
    let layout = compile_alien_deck_layout_with_data(data, luts, style, chassis, seed);
    let n = crate::v2::ship::geometry::chassis_total_cells_with_data(data, layout.chassis) as usize;
    let internal_reserve_heads = match (style, chassis) {
        (HullArchitectureStyle::VoidOrganism, BlockChassisTier::Medium) => luts.rule_i64(
            "/alien_hulls/grammar/void_organism/reserve_heads_medium",
            3_600,
        ),
        (
            HullArchitectureStyle::VoidOrganism,
            BlockChassisTier::Capital | BlockChassisTier::Titan,
        ) => luts.rule_i64(
            "/alien_hulls/grammar/void_organism/reserve_heads_capital_plus",
            7_200,
        ),
        _ => 0,
    };
    ShipDeckRuntimeState {
        layout,
        cell_hp_bp: vec![10_000; n],
        face_hp_bp: BTreeMap::new(),
        mount_hp_bp: BTreeMap::new(),
        shield_pool_milli: 0,
        max_shield_pool_milli: 0,
        cell_ordnance_milli: vec![0; n],
        cell_cohorts: BTreeMap::new(),
        depressurized_blocks: Vec::new(),
        cooked_off_cells: Vec::new(),
        breached_entry_cells: Vec::new(),
        dirty_networks: false,
        weapon_gear: PowerHeatGear::Full100,
        shield_online: false,
        power_available_bp: 10_000,
        cooling_available_bp: 10_000,
        mobility: MobilityState::default(),
        system_groups: Vec::new(),
        recent_hit_events: Vec::new(),
        alien_runtime: Some(AlienRuntime {
            sample_extracted: false,
            internal_reserve_heads,
            starweave_soul_quota,
            detonated_boilers: Vec::new(),
            pending_demo_detonation_day: None,
            pending_demo_owner: None,
            registered_salvage_bom,
        }),
    }
}

/// Initialize a lightweight `ShipDeckRuntimeState` for a Wild Faction or Void Bio-Swarm ship.
pub fn init_alien_ship_deck_runtime(
    style: HullArchitectureStyle,
    chassis: BlockChassisTier,
    seed: u64,
    starweave_soul_quota: i64,
    registered_salvage_bom: BTreeMap<String, i64>,
) -> ShipDeckRuntimeState {
    init_alien_ship_deck_runtime_with_data(
        &CompiledV2Data::official_base(),
        &crate::v2::policy_host::official_base_luts(),
        style,
        chassis,
        seed,
        starweave_soul_quota,
        registered_salvage_bom,
    )
}

/// Verify all mathematical topological invariants of an `AlienLayout` bound to `(data, luts)`.
pub fn verify_alien_layout_invariants_with_data(
    data: &CompiledV2Data,
    luts: &BakedLutBank,
    layout: &DeckLayout,
) -> Result<(), String> {
    let Some(alien) = layout.alien.as_ref() else {
        return Err("expected alien layout".to_string());
    };
    let geo = build_deck_geometry_with_data(data, layout.chassis);
    let n = geo.cells.len();
    if alien.cells.len() != n {
        return Err(format!("cell count mismatch: {} != {n}", alien.cells.len()));
    }
    let exposed_mask = exposed_mask_from_geo(&geo);
    if alien.boarding_entry_mask == 0 || (alien.boarding_entry_mask & !exposed_mask) != 0 {
        return Err(format!(
            "invalid boarding_entry_mask: {:#x} vs exposed {:#x}",
            alien.boarding_entry_mask, exposed_mask
        ));
    }
    let base_set: BTreeSet<(CellId, CellId)> = alien.base_edges.iter().copied().collect();
    for e in &alien.blocked_edges {
        if base_set.contains(e) {
            return Err(format!("blocked edge {:?} overlaps base_edges", e));
        }
    }
    let dist = bfs_distances_from(n, &alien.base_edges, 0);
    if dist.iter().any(|&d| d == u8::MAX) {
        return Err(format!("disconnected base_edges for {:?}", alien.style));
    }
    if alien.style == HullArchitectureStyle::VoidOrganism {
        let nuc = alien
            .cells
            .iter()
            .position(|&k| k == AlienCellKind::SwarmSynapticNucleus)
            .ok_or_else(|| "VoidOrganism missing SwarmSynapticNucleus".to_string())?
            as u8;
        let d_nuc = bfs_distances_from(n, &alien.base_edges, nuc);
        let min_req = if matches!(layout.chassis, BlockChassisTier::Capital | BlockChassisTier::Titan)
        {
            luts.rule_i64(
                "/alien_hulls/grammar/void_organism/min_entry_hops_capital_plus",
                3,
            ) as u8
        } else {
            luts.rule_i64(
                "/alien_hulls/grammar/void_organism/min_entry_hops_medium",
                2,
            ) as u8
        };
        let mut m = alien.boarding_entry_mask;
        while m != 0 {
            let c = m.trailing_zeros() as usize;
            m &= m - 1;
            if d_nuc[c] < min_req {
                return Err(format!(
                    "VoidOrganism entry cell #{c} too close to Nucleus #{nuc}: {} < {min_req}",
                    d_nuc[c]
                ));
            }
        }
        if layout.chassis == BlockChassisTier::Capital {
            let core_kinds: Vec<AlienCellKind> = geo
                .cells
                .iter()
                .filter(|c| c.is_enclosed_core)
                .map(|c| alien.cells[c.cell_id as usize])
                .collect();
            let has_nuc = core_kinds.contains(&AlienCellKind::SwarmSynapticNucleus);
            let has_heart = core_kinds.contains(&AlienCellKind::SwarmBioPlasmaHeart);
            if core_kinds.len() != 2 || !has_nuc || !has_heart {
                return Err(format!(
                    "Capital VoidOrganism enclosed cores must be 1 Nucleus + 1 Heart, got {:?}",
                    core_kinds
                ));
            }
        }
    }
    Ok(())
}

/// Verify all mathematical topological invariants of an `AlienLayout` (used by contract tests!).
pub fn verify_alien_layout_invariants(layout: &DeckLayout) -> Result<(), String> {
    verify_alien_layout_invariants_with_data(
        CompiledV2Data::official_base_static(),
        &crate::v2::policy_host::official_base_luts(),
        layout,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::v2::ship::boarding_graph::{
        build_boarding_graph_from_deck_layout, effective_defense_with_snap, DailyAlienBattleSnap,
        InternalDefenseKind, ShipInternalDefenseState,
    };
    use std::path::Path;

    #[test]
    fn alien_hulls_all_5_styles_all_eligible_chassis_invariants_and_3_phase_connectivity() {
        for style in HullArchitectureStyle::ALIEN_STYLES {
            let tiers: &[BlockChassisTier] = if style == HullArchitectureStyle::VoidOrganism {
                &[BlockChassisTier::Medium, BlockChassisTier::Capital]
            } else {
                &[
                    BlockChassisTier::Small,
                    BlockChassisTier::Medium,
                    BlockChassisTier::Capital,
                ]
            };
            for &chassis in tiers {
                for seed_idx in 0u64..5 {
                    let seed = alien_hull_seed(
                        "test_seed",
                        &format!("ship_{}_{:?}_{seed_idx}", style.as_str(), chassis),
                        style,
                    );
                    let layout = compile_alien_deck_layout(style, chassis, seed);
                    verify_alien_layout_invariants(&layout).unwrap_or_else(|e| {
                        panic!(
                            "invariant failed for {:?}/{:?}/seed{seed_idx}: {e}",
                            style, chassis
                        )
                    });
                    let graph = build_boarding_graph_from_deck_layout(&layout);
                    assert_eq!(graph.architecture_style, style);
                    assert_eq!(
                        graph.alien_cells.len(),
                        crate::v2::ship::geometry::chassis_total_cells(chassis) as usize
                    );

                    for phase in 0u8..=2 {
                        let mut visited = 1u64;
                        let mut frontier = 1u64;
                        while frontier != 0 {
                            let c = frontier.trailing_zeros() as u8;
                            frontier &= frontier - 1;
                            let nxt = graph.active_neighbors(c, phase, &[], false)
                                & graph.valid_cells_mask
                                & !visited;
                            visited |= nxt;
                            frontier |= nxt;
                        }
                        assert_eq!(
                            visited, graph.valid_cells_mask,
                            "non-drill connectivity failed for {:?}/{:?}/phase{phase}",
                            style, chassis
                        );
                    }
                }
            }
        }

        let s1 = alien_hull_seed(
            "iron_test",
            "iron_hulk_alpha",
            HullArchitectureStyle::IronfangScrap,
        );
        let s2 = alien_hull_seed(
            "iron_test",
            "iron_hulk_beta",
            HullArchitectureStyle::IronfangScrap,
        );
        let l1 = compile_alien_deck_layout(
            HullArchitectureStyle::IronfangScrap,
            BlockChassisTier::Capital,
            s1,
        );
        let l2 = compile_alien_deck_layout(
            HullArchitectureStyle::IronfangScrap,
            BlockChassisTier::Capital,
            s2,
        );
        assert_ne!(
            l1.alien.as_ref().unwrap().cells,
            l2.alien.as_ref().unwrap().cells,
            "Distinct Ironfang hulls must randomize cell layouts!"
        );
    }

    #[test]
    fn alien_defense_kind_all_13_exhaustive_and_assets_exist() {
        let mut seen_keys = BTreeSet::new();
        for kind in InternalDefenseKind::ALL {
            assert!(!kind.as_str().is_empty());
            assert!(!kind.label_zh().is_empty());
            assert!(
                seen_keys.insert(kind.as_str()),
                "duplicate InternalDefenseKind key: {}",
                kind.as_str()
            );
        }
        assert_eq!(seen_keys.len(), 13);

        assert_ne!(
            AlienCellKind::SwarmBioPlasmaHeart.art_asset(),
            AlienCellKind::SwarmSynapticNucleus.art_asset(),
            "SwarmBioPlasmaHeart and SwarmSynapticNucleus must have distinct art assets!"
        );

        let repo_root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(Path::parent)
            .unwrap();
        let web_root = repo_root.join("web");
        let mut unique_assets = BTreeSet::new();
        for style in HullArchitectureStyle::ALIEN_STYLES {
            let bg = style.backdrop_asset().expect("alien style must have backdrop");
            assert!(bg.starts_with("/assets/ship_designer/alien/"));
            unique_assets.insert(bg);
            let p = web_root.join(bg.trim_start_matches('/'));
            assert!(p.exists(), "missing alien backdrop asset: {}", p.display());
        }
        let all_kinds = [
            AlienCellKind::IronfangShantyWarren,
            AlienCellKind::IronfangJunkBarricade,
            AlienCellKind::IronfangSlagBoiler,
            AlienCellKind::IronfangFungalBilge,
            AlienCellKind::IronfangWarbossThrone,
            AlienCellKind::StarweaveCrystalGallery,
            AlienCellKind::StarweaveResonancePrism,
            AlienCellKind::StarweaveSoulSanctum,
            AlienCellKind::StarweaveSailHeart,
            AlienCellKind::StarweaveSpireBridge,
            AlienCellKind::SilicantVacuumFoundry,
            AlienCellKind::SilicantInductionFurnace,
            AlienCellKind::SilicantCoolantConduit,
            AlienCellKind::SilicantRelicVault,
            AlienCellKind::SilicantCogNexus,
            AlienCellKind::InversewakeEntropyHall,
            AlienCellKind::InversewakePhaseGate,
            AlienCellKind::InversewakeBoneAltar,
            AlienCellKind::InversewakeRiftWell,
            AlienCellKind::InversewakeWhisperHelm,
            AlienCellKind::SwarmChitinWall,
            AlienCellKind::SwarmVascularArtery,
            AlienCellKind::SwarmDigestiveCavity,
            AlienCellKind::SwarmAcidSac,
            AlienCellKind::SwarmImmuneNode,
            AlienCellKind::SwarmBioPlasmaHeart,
            AlienCellKind::SwarmSynapticNucleus,
        ];
        for ak in all_kinds {
            let tile = ak.art_asset();
            assert!(tile.starts_with("/assets/ship_designer/alien/"));
            unique_assets.insert(tile);
            let p = web_root.join(tile.trim_start_matches('/'));
            assert!(p.exists(), "missing alien tile asset: {}", p.display());
        }
        assert_eq!(
            unique_assets.len(),
            26,
            "expected exact 26 unique alien .webp assets"
        );
    }

    #[test]
    fn starweave_2hop_prism_ironfang_unpowered_flak_and_silicant_furnace_eval() {
        let def_st = ShipInternalDefenseState::default();

        let mut iron_rt = init_alien_ship_deck_runtime(
            HullArchitectureStyle::IronfangScrap,
            BlockChassisTier::Medium,
            alien_hull_seed("flak_test", "hulk_1", HullArchitectureStyle::IronfangScrap),
            0,
            BTreeMap::new(),
        );
        iron_rt.weapon_gear = PowerHeatGear::Offline0;
        let iron_g = build_boarding_graph_from_deck_layout(&iron_rt.layout);
        let flak_cid = iron_g
            .alien_cells
            .iter()
            .position(|&k| {
                matches!(
                    k,
                    AlienCellKind::IronfangWarbossThrone | AlienCellKind::IronfangShantyWarren
                )
            })
            .expect("flak cell") as u8;
        let eval_iron = effective_defense_with_snap(
            &iron_g,
            Some(&iron_rt),
            &def_st,
            flak_cid,
            0,
            0,
            Some(&DailyAlienBattleSnap::default()),
        );
        assert!(
            eval_iron.badges.iter().any(|b| {
                b.kind == InternalDefenseKind::JuryRiggedFlakNest
                    && b.state == crate::v2::ship::boarding_graph::DefenseOperationalState::Active
            }),
            "Ironfang flak nest must stay Active without grid power!"
        );

        let sw_rt = init_alien_ship_deck_runtime(
            HullArchitectureStyle::StarweaveCrystal,
            BlockChassisTier::Capital,
            alien_hull_seed("prism_test", "ark_1", HullArchitectureStyle::StarweaveCrystal),
            2_200,
            BTreeMap::new(),
        );
        let sw_g = build_boarding_graph_from_deck_layout(&sw_rt.layout);
        let prism_cid = sw_g.resonance_prism_mask.trailing_zeros() as u8;
        let snap_on = DailyAlienBattleSnap {
            alive_prism_mask: sw_g.resonance_prism_mask,
            starweave_sail_powered: true,
            ..Default::default()
        };
        let snap_off = DailyAlienBattleSnap {
            alive_prism_mask: 0,
            starweave_sail_powered: true,
            ..Default::default()
        };
        let d_on =
            effective_defense_with_snap(&sw_g, Some(&sw_rt), &def_st, prism_cid, 0, 0, Some(&snap_on));
        let d_off = effective_defense_with_snap(
            &sw_g,
            Some(&sw_rt),
            &def_st,
            prism_cid,
            0,
            0,
            Some(&snap_off),
        );
        assert!(
            d_on.defender_mult_bp > d_off.defender_mult_bp,
            "Seizing Starweave ResonancePrisms must reduce 2-hop crystal defense multiplier!"
        );

        let sil_rt = init_alien_ship_deck_runtime(
            HullArchitectureStyle::SilicantForge,
            BlockChassisTier::Capital,
            alien_hull_seed("sil_test", "forge_1", HullArchitectureStyle::SilicantForge),
            0,
            BTreeMap::new(),
        );
        let sil_g = build_boarding_graph_from_deck_layout(&sil_rt.layout);
        let f_cid = sil_g.induction_furnace_mask.trailing_zeros() as u8;
        let h_full = effective_defense_with_snap(
            &sil_g,
            Some(&sil_rt),
            &def_st,
            f_cid,
            0,
            0,
            Some(&DailyAlienBattleSnap {
                silicant_power_ratio_bp: 10_000,
                ..Default::default()
            }),
        );
        let h_zero = effective_defense_with_snap(
            &sil_g,
            Some(&sil_rt),
            &def_st,
            f_cid,
            0,
            0,
            Some(&DailyAlienBattleSnap {
                silicant_power_ratio_bp: 0,
                ..Default::default()
            }),
        );
        assert!(h_full.hazard_loss_bp > h_zero.hazard_loss_bp);
        assert!(
            h_zero.hazard_loss_bp > 0,
            "Permanent vacuum baseline must persist even at 0 furnace power!"
        );
    }

    #[test]
    fn alien_layout_and_runtime_non_empty_json_roundtrip() {
        let mut bom = BTreeMap::new();
        bom.insert("titanium".to_string(), 42);
        let mut rt = init_alien_ship_deck_runtime(
            HullArchitectureStyle::InversewakeRift,
            BlockChassisTier::Capital,
            alien_hull_seed("rt_test", "rift_1", HullArchitectureStyle::InversewakeRift),
            0,
            bom,
        );
        let ar = rt.alien_runtime.as_mut().unwrap();
        ar.detonated_boilers.push(3);
        ar.pending_demo_detonation_day = Some(1234);
        ar.pending_demo_owner = Some("empire_0".to_string());
        ar.sample_extracted = true;

        let encoded = serde_json::to_string(&rt).expect("serialize alien ShipDeckRuntimeState");
        let decoded: ShipDeckRuntimeState =
            serde_json::from_str(&encoded).expect("deserialize alien ShipDeckRuntimeState");
        assert_eq!(rt, decoded);
    }
}
