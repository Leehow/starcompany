//! Deterministic pure-integer generator for Asymmetric Non-Human Wild Faction &
//! Living Void Bio-Swarm Ship Interior Architectures (`06_final_design.md §2–§3`).
//!
//! Invariants:
//! - ZERO `HashMap`/`HashSet`, ZERO `f32`/`f64`, 100% deterministic SplitMix64 PRNG.
//! - Every generated `AlienLayout` persists a normalized infantry-passable spanning tree `T`
//!   inside `base_edges` so all cells are provably connected on EVERY seed and EVERY Rift phase
//!   without requiring vertical bulkhead drilling (closes Codex B3).
//! - `VoidOrganism` strictly enforces `boarding_entry_mask ⊆ exposed_cells_mask` with verified
//!   minimum-hop distance (`>= 2` Medium, `>= 3` Capital) to `SwarmSynapticNucleus`, and puts
//!   exactly `1 Heart + 1 SynapticNucleus` inside Capital's 2 enclosed core cells (closes Codex B4).

use std::collections::{BTreeMap, BTreeSet};

use crate::v2::ship::boarding_graph::{canonical_edge, BoardingGraph};
use crate::v2::ship::geometry::{build_3d_structural_edges, build_deck_geometry, DeckGeometryCanvas};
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
            let j = (self.next_u64() as usize) % (i + 1);
            items.swap(i, j);
        }
    }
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
        h ^= b as u64;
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

/// Compile a deterministic non-human `DeckLayout` with `alien: Some(AlienLayout)`.
pub fn compile_alien_deck_layout(
    style: HullArchitectureStyle,
    chassis: BlockChassisTier,
    seed: u64,
) -> DeckLayout {
    if style == HullArchitectureStyle::ImperialModular {
        return crate::v2::ship::synthesize_multideck_preset(chassis, "balanced");
    }

    let geo = build_deck_geometry(chassis);
    let n = geo.cells.len();
    let all_edges = build_3d_structural_edges(chassis, false);
    let exposed_mask = exposed_mask_from_geo(&geo);
    let mut rng = DetRng::new(seed);

    let (cells, base_edges, blocked_edges, phase_edges, phase_offset, boarding_entry_mask) =
        match style {
            HullArchitectureStyle::IronfangScrap => {
                let (tree, leftovers) = build_spanning_tree(&geo, &all_edges, &mut rng, false);
                let mut base_edges = tree.clone();
                let mut blocked_edges = Vec::new();
                for (u, v, _cross) in leftovers {
                    let r = rng.next_bp();
                    if r < 3_500 {
                        base_edges.push(canonical_edge(u, v));
                    } else if r < 6_000 {
                        blocked_edges.push(canonical_edge(u, v));
                    }
                }
                base_edges.sort();
                base_edges.dedup();
                blocked_edges.sort();
                blocked_edges.dedup();

                let mut cells = vec![AlienCellKind::IronfangShantyWarren; n];
                // Place Warboss Throne in enclosed core if present, else deepest stern spine cell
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
                let boiler_cnt = (n / 5).max(1);
                let barricade_cnt = (n / 5).max(1);
                let bilge_cnt = (n / 7).max(1);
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
                let (tree, leftovers) = build_spanning_tree(&geo, &all_edges, &mut rng, true);
                let mut base_edges = tree;
                for (u, v, cross) in leftovers {
                    // Graceful open crystal galleries on each deck + spine light-shafts
                    if !cross || rng.next_bp() < 2_500 {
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
                    .or_else(|| geo.cells.iter().find(|c| c.is_spine && c.is_bow_row).map(|c| c.cell_id))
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
                    BlockChassisTier::Small => 1,
                    BlockChassisTier::Medium => 2,
                    BlockChassisTier::Capital | BlockChassisTier::Titan => 4,
                };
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
                // Rigid bilateral symmetry: all same-deck corridors + spine coolant vertical conduits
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
                    .or_else(|| geo.cells.iter().find(|c| c.is_spine && c.is_bow_row).map(|c| c.cell_id))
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
                    BlockChassisTier::Small => 1,
                    BlockChassisTier::Medium => 2,
                    BlockChassisTier::Capital | BlockChassisTier::Titan => 4,
                };
                // Place induction furnaces symmetrically on stern/lower spine & flanks
                let mut furnace_cands: Vec<CellId> = geo
                    .cells
                    .iter()
                    .filter(|c| c.cell_id != nexus_cell && c.cell_id != vault_cell)
                    .map(|c| (if c.is_stern_row { 0u8 } else { 1u8 }, c.z, c.cell_id))
                    .collect::<Vec<_>>()
                    .into_iter()
                    .map(|(_, _, cid)| cid)
                    .collect();
                // Deterministic stern-first ordering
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
                // Spine non-core remaining cells become vertical coolant conduits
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
                let (tree, mut leftovers) = build_spanning_tree(&geo, &all_edges, &mut rng, true);
                let mut base_edges = tree;
                let mut phase_edges = Vec::new();
                rng.shuffle(&mut leftovers);
                for (i, (u, v, _cross)) in leftovers.into_iter().enumerate() {
                    let (a, b) = canonical_edge(u, v);
                    phase_edges.push(PhaseEdge {
                        a,
                        b,
                        open_phase: (i % 3) as u8,
                    });
                }
                // Add up to 3 long-range subspace phase shortcuts (non-adjacent deck fold gates!)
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
                    .or_else(|| geo.cells.iter().find(|c| c.is_spine && c.is_bow_row).map(|c| c.cell_id))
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
                let well_cnt = if n >= 36 { 2 } else { 1 };
                let gate_cnt = if n >= 36 { 6 } else if n >= 18 { 4 } else { 2 };
                for (i, cid) in rem.into_iter().enumerate() {
                    if i < well_cnt {
                        cells[cid as usize] = AlienCellKind::InversewakeRiftWell;
                    } else if i < well_cnt + gate_cnt {
                        cells[cid as usize] = AlienCellKind::InversewakePhaseGate;
                        gates.push(cid);
                    }
                }
                // Pair phase gates with additive 3-phase fold shortcuts (strictly additive on top of T!)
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
                            open_phase: (pair_idx % 3) as u8,
                        });
                    }
                }
                base_edges.sort();
                base_edges.dedup();
                phase_edges.sort();
                phase_edges.dedup();
                let phase_offset = (seed % 3) as u8;
                (cells, base_edges, Vec::new(), phase_edges, phase_offset, exposed_mask)
            }

            HullArchitectureStyle::VoidOrganism => {
                // Organic vascular tree + arterial bridges; Capital enclosed core (2 cells) = 1 Nucleus + 1 Heart!
                let mut cells = vec![AlienCellKind::SwarmDigestiveCavity; n];
                let core_ids: Vec<CellId> = geo
                    .cells
                    .iter()
                    .filter(|c| c.is_enclosed_core)
                    .map(|c| c.cell_id)
                    .collect();

                let (nucleus_cell, heart_cells, immune_target, min_entry_hops) = match chassis {
                    BlockChassisTier::Capital | BlockChassisTier::Titan => {
                        let nuc = core_ids.first().copied().unwrap_or(16);
                        let heart_core = core_ids.get(1).copied().unwrap_or(19);
                        // 2nd Heart in inner non-core lower/mid spine cell behind immune defense ring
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
                        (nuc, vec![heart_core, heart_inner], 4usize, 3u8)
                    }
                    _ => {
                        // Medium (18c, 2 decks): deepest stern lower spine = Nucleus, mid lower spine = Heart
                        let nuc = geo
                            .cells
                            .iter()
                            .find(|c| c.z == 0 && c.is_spine && c.is_stern_row)
                            .map(|c| c.cell_id)
                            .unwrap_or((n.saturating_sub(2)) as u8);
                        let heart = geo
                            .cells
                            .iter()
                            .find(|c| c.z == 0 && c.is_spine && !c.is_stern_row && !c.is_bow_row && c.cell_id != nuc)
                            .map(|c| c.cell_id)
                            .unwrap_or((n.saturating_sub(5)) as u8);
                        (nuc, vec![heart], 2usize, 2u8)
                    }
                };

                // Build clean anatomical vascular graph: spanning tree + selective same-deck & spine artery edges
                let (tree, leftovers) = build_spanning_tree(&geo, &all_edges, &mut rng, true);
                let mut base_edges = tree;
                for (u, v, cross) in leftovers {
                    let touches_nuc = u == nucleus_cell || v == nucleus_cell;
                    // Keep nucleus approach narrow & guarded (never shortcut directly from outer skin!)
                    if touches_nuc {
                        continue;
                    }
                    let spine_pair = geo.cells.get(u as usize).is_some_and(|c| c.is_spine)
                        && geo.cells.get(v as usize).is_some_and(|c| c.is_spine);
                    if spine_pair || (!cross && rng.next_bp() < 5_000) {
                        base_edges.push(canonical_edge(u, v));
                    }
                }
                base_edges.sort();
                base_edges.dedup();

                let dist_to_nuc = bfs_distances_from(n, &base_edges, nucleus_cell);

                // Select SwarmChitinWall exterior entry cells strictly >= min_entry_hops from Nucleus!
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
                // Sort descending by distance from nucleus so outer carapace breach points are deepest-shielded
                entry_cells.sort_by(|&a, &b| {
                    dist_to_nuc[b as usize]
                        .cmp(&dist_to_nuc[a as usize])
                        .then_with(|| a.cmp(&b))
                });
                let desired_entries = match chassis {
                    BlockChassisTier::Capital | BlockChassisTier::Titan => 8,
                    _ => 5,
                };
                if entry_cells.len() > desired_entries {
                    entry_cells.truncate(desired_entries);
                }
                // Safety fallback if a rare small seed had fewer nodes at min_entry_hops: pick farthest exposed cells
                if entry_cells.is_empty() {
                    let mut fallback: Vec<CellId> = geo
                        .cells
                        .iter()
                        .filter(|c| !c.is_enclosed_core && c.cell_id != nucleus_cell && !heart_cells.contains(&c.cell_id))
                        .map(|c| c.cell_id)
                        .collect();
                    fallback.sort_by(|&a, &b| dist_to_nuc[b as usize].cmp(&dist_to_nuc[a as usize]).then_with(|| a.cmp(&b)));
                    entry_cells = fallback.into_iter().take(4).collect();
                }

                let mut boarding_entry_mask = 0u64;
                for &ec in &entry_cells {
                    boarding_entry_mask |= BoardingGraph::cell_bit(ec);
                    cells[ec as usize] = AlienCellKind::SwarmChitinWall;
                }

                // Assign Nucleus & Hearts
                cells[nucleus_cell as usize] = AlienCellKind::SwarmSynapticNucleus;
                for &hc in &heart_cells {
                    cells[hc as usize] = AlienCellKind::SwarmBioPlasmaHeart;
                }

                // Place Immune Nodes at intermediate distance (1..=2 hops from Nucleus, NEVER in entry_cells!)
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

                // Spine cells not yet special become pulsing Vascular Arteries; remaining alternate DigestiveCavity & AcidSac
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
            compartment: ak.compat_fixed_compartment(),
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

/// Initialize a lightweight `ShipDeckRuntimeState` for a Wild Faction or Void Bio-Swarm ship.
/// Skips human network/physics evaluation completely (`O(cells)` microseconds on spawn!).
pub fn init_alien_ship_deck_runtime(
    style: HullArchitectureStyle,
    chassis: BlockChassisTier,
    seed: u64,
    starweave_soul_quota: i64,
    registered_salvage_bom: BTreeMap<String, i64>,
) -> ShipDeckRuntimeState {
    let layout = compile_alien_deck_layout(style, chassis, seed);
    let n = layout.chassis.cell_count() as usize;
    let internal_reserve_heads = match (style, chassis) {
        (HullArchitectureStyle::VoidOrganism, BlockChassisTier::Medium) => 3_600,
        (HullArchitectureStyle::VoidOrganism, BlockChassisTier::Capital | BlockChassisTier::Titan) => {
            7_200
        }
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

/// Verify all mathematical topological invariants of an `AlienLayout` (used by contract tests!):
/// 1. `cells.len() == chassis.cell_count()`
/// 2. `base_edges` alone connects 100% of cells without vertical drilling (across all 3 Rift phases!).
/// 3. `blocked_edges` is strictly disjoint from `base_edges`.
/// 4. `boarding_entry_mask != 0` and `boarding_entry_mask ⊆ exposed_cells_mask`.
/// 5. For `VoidOrganism`: Capital enclosed core has exactly 1 Nucleus + 1 Heart, and min hop from
///    every entry cell to `SwarmSynapticNucleus` is `>= 2` (Medium) / `>= 3` (Capital).
pub fn verify_alien_layout_invariants(layout: &DeckLayout) -> Result<(), String> {
    let Some(alien) = layout.alien.as_ref() else {
        return Err("expected alien layout".to_string());
    };
    let geo = build_deck_geometry(layout.chassis);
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
    // Check base_edges connectivity (zero drill needed!)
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
        let min_req = if matches!(layout.chassis, BlockChassisTier::Capital | BlockChassisTier::Titan) {
            3u8
        } else {
            2u8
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

                    // Verify 100% non-drill reachability via `active_neighbors` across ALL 3 Rift phases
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

        // Verify Ironfang hulls randomize interior topology per individual ship seed
        let s1 = alien_hull_seed("iron_test", "iron_hulk_alpha", HullArchitectureStyle::IronfangScrap);
        let s2 = alien_hull_seed("iron_test", "iron_hulk_beta", HullArchitectureStyle::IronfangScrap);
        let l1 = compile_alien_deck_layout(HullArchitectureStyle::IronfangScrap, BlockChassisTier::Capital, s1);
        let l2 = compile_alien_deck_layout(HullArchitectureStyle::IronfangScrap, BlockChassisTier::Capital, s2);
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

        // Heart vs Nucleus MUST use two visually distinct assets
        assert_ne!(
            AlienCellKind::SwarmBioPlasmaHeart.art_asset(),
            AlienCellKind::SwarmSynapticNucleus.art_asset(),
            "SwarmBioPlasmaHeart and SwarmSynapticNucleus must have distinct art assets!"
        );

        // Verify all 26 offline .webp files referenced by backdrops & tiles exist on disk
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
        assert_eq!(unique_assets.len(), 26, "expected exact 26 unique alien .webp assets");
    }

    #[test]
    fn starweave_2hop_prism_ironfang_unpowered_flak_and_silicant_furnace_eval() {
        let def_st = ShipInternalDefenseState::default();

        // 1. Ironfang flak stays Active even when ship weapon_gear == Offline0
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
            eval_iron
                .badges
                .iter()
                .any(|b| b.kind == InternalDefenseKind::JuryRiggedFlakNest
                    && b.state == crate::v2::ship::boarding_graph::DefenseOperationalState::Active),
            "Ironfang flak nest must stay Active without grid power!"
        );

        // 2. Starweave 2-hop prism bonus drops once prisms are seized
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
        let d_on = effective_defense_with_snap(&sw_g, Some(&sw_rt), &def_st, prism_cid, 0, 0, Some(&snap_on));
        let d_off = effective_defense_with_snap(&sw_g, Some(&sw_rt), &def_st, prism_cid, 0, 0, Some(&snap_off));
        assert!(
            d_on.defender_mult_bp > d_off.defender_mult_bp,
            "Seizing Starweave ResonancePrisms must reduce 2-hop crystal defense multiplier!"
        );

        // 3. Silicant vacuum/thermal hazard scales down when InductionFurnaces fall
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
        assert!(h_zero.hazard_loss_bp > 0, "Permanent vacuum baseline must persist even at 0 furnace power!");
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
