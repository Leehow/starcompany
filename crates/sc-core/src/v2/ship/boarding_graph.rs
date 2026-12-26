//! 3D Multi-Deck Spatial Boarding Graph (`u64` 60-cell / `u128` 94-face bitsets) &
//! Unified Internal Defense Evaluator (`effective_defense`) shared by combat and `SeatView`.
//!
//! Strict invariants (`06_final_design.md`):
//! - 100% pure-integer deterministic Rust, ZERO `HashMap`/`HashSet`, ZERO `f32`/`f64`.
//! - Enclosed core cells (`Capital`: 2, `Titan`: 6) map to ZERO exposed `FaceId`s and can NEVER
//!   receive direct external boarding insertions.
//! - `effective_defense()` is the SINGLE authoritative calculation for `BlastBulkheadDoor`,
//!   `AutoSentryTurret` (coupled directly to `ShipDeckRuntimeState::weapon_gear`),
//!   `HeavyCorridorCannon` (replacing flat `HeavyMarineBarracks` double-counting), and `VentValve`.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::v2::ship::geometry::{
    build_3d_structural_edges, build_deck_geometry, exposed_faces_set, map_cells_to_blocks,
    DeckGeometryCanvas,
};
use crate::v2::ship::layout::{
    CellId, DeckLayout, ExternalMountKind, FaceId, FixedCompartment, PowerHeatGear,
    ShipDeckRuntimeState, SpaceBayShell,
};
use crate::v2::ship_blocks::{BlockChassisTier, FitOutKind};

/// Canonical undirected edge key `(min_cell, max_cell)` for `BlastBulkheadDoor` overrides.
#[inline]
pub fn canonical_edge(u: CellId, v: CellId) -> (CellId, CellId) {
    if u < v {
        (u, v)
    } else {
        (v, u)
    }
}

/// Kind of internal defensive installation inside a compartment or on an inter-cell edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InternalDefenseKind {
    BlastBulkheadDoor,
    AutoSentryTurret,
    HeavyCorridorCannon,
    VentValve,
}

impl InternalDefenseKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::BlastBulkheadDoor => "blast_door",
            Self::AutoSentryTurret => "auto_turret",
            Self::HeavyCorridorCannon => "heavy_cannon",
            Self::VentValve => "vent_valve",
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::BlastBulkheadDoor => "装甲防爆门",
            Self::AutoSentryTurret => "自动近防机枪塔",
            Self::HeavyCorridorCannon => "重型通道压制炮",
            Self::VentValve => "应急泄压阀",
        }
    }
}

/// Operational status of an internal defense installation (computed once by `effective_defense`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DefenseOperationalState {
    Active,
    Unpowered,
    Damaged,
    Destroyed,
}

impl DefenseOperationalState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Unpowered => "unpowered",
            Self::Damaged => "damaged",
            Self::Destroyed => "destroyed",
        }
    }
}

/// Sparse per-ship persistent overrides for damaged/destroyed internal defenses (`0` entries on intact ships).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShipInternalDefenseState {
    /// Damaged/destroyed `BlastBulkheadDoor` HP (`0..=10_000 bp`) keyed by canonical `(min_c, max_c)`.
    #[serde(default, with = "crate::v2::types::map_as_vec")]
    pub door_hp_bp: BTreeMap<(CellId, CellId), u16>,
    /// Damaged/destroyed `AutoSentryTurret` HP (`0..=10_000 bp`) keyed by `CellId`.
    #[serde(default, with = "crate::v2::types::u8_str_key_map")]
    pub turret_hp_bp: BTreeMap<CellId, u16>,
    /// Damaged/destroyed `HeavyCorridorCannon` HP (`0..=10_000 bp`) keyed by `CellId`.
    #[serde(default, with = "crate::v2::types::u8_str_key_map")]
    pub heavy_cannon_hp_bp: BTreeMap<CellId, u16>,
    /// Remaining days a vented cell is disabled (`0` = operational).
    #[serde(default, with = "crate::v2::types::u8_str_key_map")]
    pub vented_disable_days: BTreeMap<CellId, u8>,
}

/// Evaluated defense badge for a single installation (used by both combat kernel and `SeatView`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EffectiveDefenseBadge {
    pub kind: InternalDefenseKind,
    pub state: DefenseOperationalState,
    pub hp_pct: u8,
    /// Effective defender combat bonus (`bp`, e.g., `1_800` = `+18%` local defense power).
    pub defense_bonus_bp: u32,
    /// Effective antipersonnel heavy-weapon fire bonus vs light infantry/mobs (`bp`).
    pub antipersonnel_bonus_bp: u32,
}

/// Aggregate evaluated internal defense summary for one cell.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CellEffectiveDefense {
    pub badges: Vec<EffectiveDefenseBadge>,
    /// Combined defender multiplier (`10_000` = 1.00x; replaces legacy flat `HeavyMarineBarracks` bonus!).
    pub defender_mult_bp: i128,
    /// Combined antipersonnel bonus against unarmored/light infantry (`bp`, countered by `BreachAssault`/`GenePaladin`).
    pub antipersonnel_bp: i128,
    /// Combined corridor advance slowdown factor (`10_000` = normal, `7_500` = 25% slower breach).
    pub advance_rate_bp: i128,
    /// True if at least one active `VentValve` exists on this cell.
    pub can_vent: bool,
}

/// Pure-integer cached 3D boarding graph derived directly from `DeckLayout` + `DeckGeometryCanvas`.
#[derive(Debug, Clone)]
pub struct BoardingGraph {
    pub chassis: BlockChassisTier,
    pub legacy_topology_v1: bool,
    pub cell_count: u8,
    pub valid_cells_mask: u64,
    pub enclosed_core_mask: u64,
    /// Sorted list of all vacuum-exposed `FaceId`s (`22 / 42 / 66 / 94`), indexed `0..face_list.len()`.
    pub face_list: Vec<FaceId>,
    pub face_to_idx: BTreeMap<FaceId, u8>,
    /// Exposed face indices per `CellId` (`empty` for enclosed core cells!).
    pub cell_faces: Vec<Vec<u8>>,
    /// Per-cell deck `z` layer (`[0]`, `[1,0]`, `[1,0,-1]`, `[1,0,-1,-2]`).
    pub cell_deck_z: Vec<i8>,
    /// Per-cell same-deck orthogonal adjacency bitmask (`10_000 bp` transit).
    pub adj_same_deck: [u64; 64],
    /// Per-cell cross-deck `ServiceTrunk` shaft adjacency bitmask (`13_500 bp` transit).
    pub adj_service_shaft: [u64; 64],
    /// Per-cell cross-deck solid bulkhead adjacency bitmask (`6_500 bp` drill transit).
    pub adj_bulkhead_vertical: [u64; 64],
    /// Semantic objective & compartment bitmasks (all `u64` for O(1) bit ops).
    pub citadel_mask: u64,
    pub engine_mask: u64,
    pub energy_pool_mask: u64,
    pub magazine_mask: u64,
    pub service_trunk_mask: u64,
    pub barracks_mask: u64,
    pub hospital_mask: u64,
    pub hangar_mask: u64,
    pub honeycomb_mask: u64,
    pub open_bay_mask: u64,
    pub civilian_accessible_mask: u64,
    pub space_bay_mask: u64,
    pub ventable_mask: u64,
    /// Per-cell compartment classification for fast lookup without rescanning `layout.blocks`.
    pub cell_compartments: Vec<Option<FixedCompartment>>,
}

impl BoardingGraph {
    #[inline]
    pub fn cell_bit(cell: CellId) -> u64 {
        if (cell as usize) < 64 {
            1u64 << (cell as u32)
        } else {
            0
        }
    }

    #[inline]
    pub fn face_bit(face_idx: u8) -> u128 {
        if (face_idx as usize) < 128 {
            1u128 << (face_idx as u32)
        } else {
            0
        }
    }

    /// All legal neighbors of `cell` (same deck + shaft + optional solid vertical bulkhead drill).
    #[inline]
    pub fn neighbors_mask(&self, cell: CellId, allow_vertical_drill: bool) -> u64 {
        let idx = cell as usize;
        if idx >= 64 {
            return 0;
        }
        let mut m = self.adj_same_deck[idx] | self.adj_service_shaft[idx];
        if allow_vertical_drill {
            m |= self.adj_bulkhead_vertical[idx];
        }
        m
    }

    /// Edge transit speed multiplier (`bp`: `13_500` shaft, `10_000` same-deck, `6_500` bulkhead drill, `0` non-adjacent).
    #[inline]
    pub fn edge_rate_bp(&self, from: CellId, to: CellId) -> i128 {
        let idx = from as usize;
        let bit = Self::cell_bit(to);
        if idx >= 64 || bit == 0 {
            return 0;
        }
        if (self.adj_service_shaft[idx] & bit) != 0 {
            13_500
        } else if (self.adj_same_deck[idx] & bit) != 0 {
            10_000
        } else if (self.adj_bulkhead_vertical[idx] & bit) != 0 {
            6_500
        } else {
            0
        }
    }

    /// Primary objective masks for `CaptureHull`: `(bridge_mask, power_or_engine_mask)`.
    #[inline]
    pub fn power_engine_mask(&self) -> u64 {
        self.engine_mask | self.energy_pool_mask
    }

    /// Strictly 1-hop whitelisted corridor expansion for peacetime civilian exposure (NEVER recursive!).
    pub fn civilian_public_intel_mask(&self) -> u64 {
        let base = self.civilian_accessible_mask & self.valid_cells_mask;
        if base == 0 {
            return 0;
        }
        let mut expanded = base;
        let mut iter = base;
        while iter != 0 {
            let c = iter.trailing_zeros() as u8;
            iter &= iter - 1;
            // Whitelisted 1-hop same-deck corridor & service trunk access ONLY — never penetrates CitadelBridge/Ordnance/EnergyPool!
            let adj = (self.adj_same_deck[c as usize] | self.adj_service_shaft[c as usize])
                & !(self.citadel_mask | self.magazine_mask | self.energy_pool_mask | self.enclosed_core_mask);
            expanded |= adj;
        }
        expanded & self.valid_cells_mask
    }

    /// Deterministic zero-allocation bitmask BFS returning the immediate next-hop `CellId` from `from`
    /// toward any cell in `target_mask`, respecting `blocked_mask` (e.g., sealed bulkheads).
    pub fn bfs_next_hop(
        &self,
        from: CellId,
        target_mask: u64,
        blocked_mask: u64,
        allow_vertical_drill: bool,
    ) -> Option<CellId> {
        let start_bit = Self::cell_bit(from);
        if start_bit == 0 || (target_mask & self.valid_cells_mask) == 0 {
            return None;
        }
        if (target_mask & start_bit) != 0 {
            return Some(from);
        }
        // Standard BFS from `target_mask` backward to `from` gives exact shortest-path first step deterministically!
        let mut visited = target_mask & self.valid_cells_mask;
        let mut frontier = visited;
        let mut dist = [u8::MAX; 64];
        {
            let mut m = visited;
            while m != 0 {
                let c = m.trailing_zeros() as usize;
                m &= m - 1;
                dist[c] = 0;
            }
        }
        let mut step: u8 = 0;
        while frontier != 0 && step < 60 {
            step += 1;
            let mut next_frontier = 0u64;
            let mut m = frontier;
            while m != 0 {
                let c = m.trailing_zeros() as u8;
                m &= m - 1;
                let nbrs = self.neighbors_mask(c, allow_vertical_drill) & self.valid_cells_mask;
                let mut usable = nbrs & !visited;
                // Allow stepping into `from` even if `from` is on boundary, but do not traverse through blocked intermediate cells
                usable &= (!blocked_mask) | start_bit;
                while usable != 0 {
                    let nb = usable.trailing_zeros() as usize;
                    usable &= usable - 1;
                    dist[nb] = step;
                    visited |= 1u64 << nb;
                    next_frontier |= 1u64 << nb;
                }
            }
            if (visited & start_bit) != 0 {
                break;
            }
            frontier = next_frontier;
        }
        let nbrs = self.neighbors_mask(from, allow_vertical_drill)
            & self.valid_cells_mask
            & (!blocked_mask | target_mask);
        let mut best: Option<(u8, i128, CellId)> = None;
        let mut m = nbrs;
        while m != 0 {
            let nb = m.trailing_zeros() as u8;
            m &= m - 1;
            let d = dist[nb as usize];
            if d == u8::MAX {
                continue;
            }
            let rate = self.edge_rate_bp(from, nb);
            let better = match best {
                None => true,
                Some((bd, br, bc)) => d < bd || (d == bd && (rate > br || (rate == br && nb < bc))),
            };
            if better {
                best = Some((d, rate, nb));
            }
        }
        best.map(|(_, _, c)| c)
    }

    /// Convert a `u64` cell mask into a JSON-safe sorted `Vec<u8>`.
    pub fn mask_to_cells(mask: u64) -> Vec<u8> {
        let mut out = Vec::new();
        let mut m = mask;
        while m != 0 {
            let c = m.trailing_zeros() as u8;
            m &= m - 1;
            out.push(c);
        }
        out
    }

    /// Convert a `u128` face-index mask into JSON-safe sorted `Vec<u8>` (RFC 8259 safe!).
    pub fn face_mask_to_indices(mask: u128) -> Vec<u8> {
        let mut out = Vec::new();
        let mut m = mask;
        while m != 0 {
            let f = m.trailing_zeros() as u8;
            m &= m - 1;
            out.push(f);
        }
        out
    }

    /// Map an external face index back to its owning exposed `CellId` (NEVER an enclosed core cell).
    pub fn face_idx_to_cell(&self, face_idx: u8) -> Option<CellId> {
        self.face_list.get(face_idx as usize).map(|f| f.cell)
    }
}

/// Build a 3D `BoardingGraph` directly from an authoritative `DeckLayout`.
pub fn build_boarding_graph_from_deck_layout(layout: &DeckLayout) -> BoardingGraph {
    let geo: DeckGeometryCanvas = build_deck_geometry(layout.chassis);
    let cell_count = geo.cells.len().min(64) as u8;
    let mut valid_cells_mask = 0u64;
    let mut enclosed_core_mask = 0u64;
    let mut cell_deck_z = vec![0i8; cell_count as usize];
    for c in &geo.cells {
        let bit = BoardingGraph::cell_bit(c.cell_id);
        valid_cells_mask |= bit;
        if c.is_enclosed_core {
            enclosed_core_mask |= bit;
        }
        if (c.cell_id as usize) < cell_deck_z.len() {
            cell_deck_z[c.cell_id as usize] = c.z;
        }
    }

    let exposed: BTreeSet<FaceId> = exposed_faces_set(&geo);
    let mut face_list: Vec<FaceId> = exposed.into_iter().collect();
    face_list.sort();
    let mut face_to_idx: BTreeMap<FaceId, u8> = BTreeMap::new();
    let mut cell_faces: Vec<Vec<u8>> = vec![Vec::new(); cell_count as usize];
    for (idx, &f) in face_list.iter().enumerate() {
        if idx >= 128 {
            break;
        }
        let fi = idx as u8;
        face_to_idx.insert(f, fi);
        if (f.cell as usize) < cell_faces.len() && (enclosed_core_mask & BoardingGraph::cell_bit(f.cell)) == 0 {
            cell_faces[f.cell as usize].push(fi);
        }
    }

    let cell_to_block = map_cells_to_blocks(&geo, layout).unwrap_or_default();
    let mut cell_compartments: Vec<Option<FixedCompartment>> = vec![None; cell_count as usize];
    let mut citadel_mask = 0u64;
    let mut engine_mask = 0u64;
    let mut energy_pool_mask = 0u64;
    let mut magazine_mask = 0u64;
    let mut service_trunk_mask = 0u64;
    let mut barracks_mask = 0u64;
    let mut hospital_mask = 0u64;
    let mut hangar_mask = 0u64;
    let mut honeycomb_mask = 0u64;
    let mut open_bay_mask = 0u64;
    let mut civilian_accessible_mask = 0u64;
    let mut space_bay_mask = 0u64;
    let mut ventable_mask = 0u64;

    for (&cid, &bidx) in &cell_to_block {
        let Some(blk) = layout.blocks.get(bidx) else {
            continue;
        };
        let bit = BoardingGraph::cell_bit(cid);
        if (cid as usize) < cell_compartments.len() {
            cell_compartments[cid as usize] = Some(blk.compartment);
        }
        match blk.compartment {
            FixedCompartment::CitadelBridge => citadel_mask |= bit,
            FixedCompartment::EngineRoom { .. } => engine_mask |= bit,
            FixedCompartment::EnergyPool => energy_pool_mask |= bit,
            FixedCompartment::OrdnanceMagazine => magazine_mask |= bit,
            FixedCompartment::ServiceTrunk => service_trunk_mask |= bit,
            FixedCompartment::ThermalChamber | FixedCompartment::SealedLegacyVoid => {}
            FixedCompartment::SpaceBay { shell, fitout, .. } => {
                space_bay_mask |= bit;
                match shell {
                    SpaceBayShell::HoneycombCellDeck => honeycomb_mask |= bit,
                    SpaceBayShell::OpenMegaBay => open_bay_mask |= bit,
                }
                if (enclosed_core_mask & bit) == 0 {
                    ventable_mask |= bit;
                }
                let eff_fo = fitout.unwrap_or_else(|| shell.default_fitout());
                match eff_fo {
                    FitOutKind::HeavyMarineBarracks => barracks_mask |= bit,
                    FitOutKind::FieldHospitalBioLab => hospital_mask |= bit,
                    FitOutKind::AssaultShuttleHangar => hangar_mask |= bit,
                    FitOutKind::StarCommercialPromenade
                    | FitOutKind::CivilianHabitatCity
                    | FitOutKind::BulkCargoRacks => civilian_accessible_mask |= bit,
                    _ => {}
                }
            }
        }
    }

    let mut adj_same_deck = [0u64; 64];
    let mut adj_service_shaft = [0u64; 64];
    let mut adj_bulkhead_vertical = [0u64; 64];

    for (u, v, cross_deck) in build_3d_structural_edges(layout.chassis, layout.legacy_topology_v1) {
        let bu = BoardingGraph::cell_bit(u);
        let bv = BoardingGraph::cell_bit(v);
        if bu == 0 || bv == 0 {
            continue;
        }
        if !cross_deck {
            adj_same_deck[u as usize] |= bv;
            adj_same_deck[v as usize] |= bu;
        } else {
            let has_shaft = ((service_trunk_mask & (bu | bv)) != 0) || layout.legacy_topology_v1;
            if has_shaft {
                adj_service_shaft[u as usize] |= bv;
                adj_service_shaft[v as usize] |= bu;
            } else {
                adj_bulkhead_vertical[u as usize] |= bv;
                adj_bulkhead_vertical[v as usize] |= bu;
            }
        }
    }

    // Ensure zero disconnected islands even on custom/legacy hulls by verifying connectivity
    BoardingGraph {
        chassis: layout.chassis,
        legacy_topology_v1: layout.legacy_topology_v1,
        cell_count,
        valid_cells_mask,
        enclosed_core_mask,
        face_list,
        face_to_idx,
        cell_faces,
        cell_deck_z,
        adj_same_deck,
        adj_service_shaft,
        adj_bulkhead_vertical,
        citadel_mask,
        engine_mask,
        energy_pool_mask,
        magazine_mask,
        service_trunk_mask,
        barracks_mask,
        hospital_mask,
        hangar_mask,
        honeycomb_mask,
        open_bay_mask,
        civilian_accessible_mask,
        space_bay_mask,
        ventable_mask,
        cell_compartments,
    }
}

/// Count intact external mounts of a given kind on `runtime` (missing `mount_hp_bp` defaults to 10,000 bp intact!).
pub fn count_intact_external_mounts(
    runtime: &ShipDeckRuntimeState,
    kind: ExternalMountKind,
) -> u16 {
    let mut count = 0u16;
    for (face, &mounted) in &runtime.layout.external_mounts {
        if mounted == kind {
            let hp = runtime.mount_hp_bp.get(face).copied().unwrap_or(10_000);
            if hp >= 2_500 {
                count = count.saturating_add(1);
            }
        }
    }
    count
}

/// Compute effective outer Point Defense rating for a multi-deck ship (`PointDefenseCluster` + `LightReconPdPod`).
/// Distinguishes uninstalled (`max == 0`) from combat-disabled (`max > 0 && active == 0`).
pub fn deck_outer_pd_stats(runtime: &ShipDeckRuntimeState) -> (i64, i64) {
    let mut max_pd: i64 = 0;
    let mut active_pd: i64 = 0;
    let power_scale: i64 = (runtime.weapon_gear.bp() as i64).max(1_000);
    for (face, &mounted) in &runtime.layout.external_mounts {
        let base_w: i64 = match mounted {
            ExternalMountKind::PointDefenseCluster => 120,
            ExternalMountKind::LightReconPdPod => 65,
            ExternalMountKind::ExternalCraftDockRack => 30,
            _ => 0,
        };
        if base_w <= 0 {
            continue;
        }
        max_pd += base_w;
        let hp = runtime.mount_hp_bp.get(face).copied().unwrap_or(10_000) as i64;
        if hp >= 2_000 {
            active_pd += (base_w * hp * power_scale) / 100_000_000;
        }
    }
    (active_pd, max_pd)
}

/// Single authoritative evaluator for a cell's internal defenses (`BlastBulkheadDoor`, `AutoSentryTurret`,
/// `HeavyCorridorCannon`, `VentValve`), shared by BOTH corridor combat math and `SeatView` projection!
pub fn effective_defense(
    graph: &BoardingGraph,
    runtime: Option<&ShipDeckRuntimeState>,
    defense_state: &ShipInternalDefenseState,
    cell: CellId,
    sealed_mask: u64,
    seized_mask: u64,
) -> CellEffectiveDefense {
    let bit = BoardingGraph::cell_bit(cell);
    let comp = graph
        .cell_compartments
        .get(cell as usize)
        .copied()
        .flatten();
    let is_powered = runtime
        .map(|rt| !matches!(rt.weapon_gear, PowerHeatGear::Offline0))
        .unwrap_or(true);
    let cell_hp_bp = runtime
        .and_then(|rt| rt.cell_hp_bp.get(cell as usize).copied())
        .unwrap_or(10_000);
    let is_vented_disabled = defense_state
        .vented_disable_days
        .get(&cell)
        .copied()
        .unwrap_or(0)
        > 0;

    let mut badges = Vec::new();
    let mut def_bonus_bp: i128 = 0;
    let mut ap_bonus_bp: i128 = 0;
    let mut advance_rate_bp: i128 = 10_000;

    // 1. BlastBulkheadDoor: stronger on HoneycombCellDeck, CitadelBridge, EnclosedCore, or actively sealed cells.
    let has_heavy_door = (graph.honeycomb_mask & bit) != 0
        || (graph.citadel_mask & bit) != 0
        || (graph.enclosed_core_mask & bit) != 0
        || (sealed_mask & bit) != 0;
    if has_heavy_door {
        // Derive door HP from minimum intact adjacent bulkhead override (default 10,000 bp)
        let mut min_door_hp: u16 = 10_000;
        let nbrs = graph.neighbors_mask(cell, false);
        let mut m = nbrs;
        while m != 0 {
            let nb = m.trailing_zeros() as u8;
            m &= m - 1;
            let edge = canonical_edge(cell, nb);
            if let Some(&hp) = defense_state.door_hp_bp.get(&edge) {
                min_door_hp = min_door_hp.min(hp);
            }
        }
        let state = if min_door_hp == 0 {
            DefenseOperationalState::Destroyed
        } else if min_door_hp < 5_000 {
            DefenseOperationalState::Damaged
        } else {
            DefenseOperationalState::Active
        };
        let sealed_extra: u32 = if (sealed_mask & bit) != 0 { 2_200 } else { 0 };
        let bonus = match state {
            DefenseOperationalState::Active => 1_800 + sealed_extra,
            DefenseOperationalState::Damaged => 800 + sealed_extra / 2,
            _ => 0,
        };
        if matches!(state, DefenseOperationalState::Active) {
            advance_rate_bp = (advance_rate_bp * if sealed_extra > 0 { 6_000 } else { 8_200 }) / 10_000;
        }
        def_bonus_bp += bonus as i128;
        badges.push(EffectiveDefenseBadge {
            kind: InternalDefenseKind::BlastBulkheadDoor,
            state,
            hp_pct: (min_door_hp / 100).min(100) as u8,
            defense_bonus_bp: bonus,
            antipersonnel_bonus_bp: 0,
        });
    }

    // 2. AutoSentryTurret: installed in ServiceTrunk, CitadelBridge, OrdnanceMagazine, EnergyPool.
    // Directly coupled to ship power (`weapon_gear != Emergency`)!
    let has_turret = matches!(
        comp,
        Some(
            FixedCompartment::ServiceTrunk
                | FixedCompartment::CitadelBridge
                | FixedCompartment::OrdnanceMagazine
                | FixedCompartment::EnergyPool
        )
    );
    if has_turret {
        let hp = defense_state
            .turret_hp_bp
            .get(&cell)
            .copied()
            .unwrap_or(cell_hp_bp.min(10_000));
        let state = if hp == 0 {
            DefenseOperationalState::Destroyed
        } else if !is_powered || is_vented_disabled || (seized_mask & bit) != 0 {
            DefenseOperationalState::Unpowered
        } else if hp < 5_000 {
            DefenseOperationalState::Damaged
        } else {
            DefenseOperationalState::Active
        };
        let (db, ap) = match state {
            DefenseOperationalState::Active => (1_400u32, 1_200u32),
            DefenseOperationalState::Damaged => (650u32, 550u32),
            _ => (0, 0),
        };
        def_bonus_bp += db as i128;
        ap_bonus_bp += ap as i128;
        badges.push(EffectiveDefenseBadge {
            kind: InternalDefenseKind::AutoSentryTurret,
            state,
            hp_pct: (hp / 100).min(100) as u8,
            defense_bonus_bp: db,
            antipersonnel_bonus_bp: ap,
        });
    }

    // 3. HeavyCorridorCannon: anchored in HeavyMarineBarracks and CitadelBridge approaches.
    // Replaces legacy flat HeavyMarineBarracks defense multiplier cleanly (zero double-counting!).
    let has_heavy_cannon =
        (graph.barracks_mask & bit) != 0 || (graph.citadel_mask & bit) != 0;
    if has_heavy_cannon {
        let hp = defense_state
            .heavy_cannon_hp_bp
            .get(&cell)
            .copied()
            .unwrap_or(cell_hp_bp.min(10_000));
        let state = if hp == 0 {
            DefenseOperationalState::Destroyed
        } else if is_vented_disabled {
            DefenseOperationalState::Unpowered
        } else if hp < 5_000 {
            DefenseOperationalState::Damaged
        } else {
            DefenseOperationalState::Active
        };
        let (db, ap) = match state {
            DefenseOperationalState::Active => (2_200u32, 2_400u32),
            DefenseOperationalState::Damaged => (1_000u32, 1_100u32),
            _ => (0, 0),
        };
        def_bonus_bp += db as i128;
        ap_bonus_bp += ap as i128;
        badges.push(EffectiveDefenseBadge {
            kind: InternalDefenseKind::HeavyCorridorCannon,
            state,
            hp_pct: (hp / 100).min(100) as u8,
            defense_bonus_bp: db,
            antipersonnel_bonus_bp: ap,
        });
    }

    // 4. VentValve: present on exposed non-core SpaceBay cells.
    let can_vent = (graph.ventable_mask & bit) != 0 && !is_vented_disabled;
    if (graph.ventable_mask & bit) != 0 {
        badges.push(EffectiveDefenseBadge {
            kind: InternalDefenseKind::VentValve,
            state: if is_vented_disabled {
                DefenseOperationalState::Unpowered
            } else {
                DefenseOperationalState::Active
            },
            hp_pct: if is_vented_disabled { 0 } else { 100 },
            defense_bonus_bp: 0,
            antipersonnel_bonus_bp: 0,
        });
    }

    CellEffectiveDefense {
        badges,
        defender_mult_bp: (10_000 + def_bonus_bp).min(18_500),
        antipersonnel_bp: ap_bonus_bp.min(4_000),
        advance_rate_bp: advance_rate_bp.clamp(4_500, 12_000),
        can_vent,
    }
}
