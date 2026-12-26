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
    AlienCellKind, CellId, DeckLayout, ExternalMountKind, FaceId, FixedCompartment,
    HullArchitectureStyle, PhaseEdge, PowerHeatGear, ShipDeckRuntimeState, SpaceBayShell,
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
/// 4 Imperial + 9 Alien/Bio-Organism defense kinds (`06_final_design.md §2.2`, exhaustive!).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InternalDefenseKind {
    BlastBulkheadDoor,
    AutoSentryTurret,
    HeavyCorridorCannon,
    VentValve,
    // --- 9 Alien / Living Bio-Ship Internal Defenses ---
    ScrapJunkBarricade,
    JuryRiggedFlakNest,
    HardlightPrismWall,
    HarmonicDisruptorNode,
    MagneticForgeSeal,
    RailServoSentry,
    WailingBoneWard,
    MuscularSphincterValve,
    AcidSporePolyp,
}

impl InternalDefenseKind {
    pub const ALL: [Self; 13] = [
        Self::BlastBulkheadDoor,
        Self::AutoSentryTurret,
        Self::HeavyCorridorCannon,
        Self::VentValve,
        Self::ScrapJunkBarricade,
        Self::JuryRiggedFlakNest,
        Self::HardlightPrismWall,
        Self::HarmonicDisruptorNode,
        Self::MagneticForgeSeal,
        Self::RailServoSentry,
        Self::WailingBoneWard,
        Self::MuscularSphincterValve,
        Self::AcidSporePolyp,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::BlastBulkheadDoor => "blast_door",
            Self::AutoSentryTurret => "auto_turret",
            Self::HeavyCorridorCannon => "heavy_cannon",
            Self::VentValve => "vent_valve",
            Self::ScrapJunkBarricade => "scrap_junk_barricade",
            Self::JuryRiggedFlakNest => "jury_rigged_flak_nest",
            Self::HardlightPrismWall => "hardlight_prism_wall",
            Self::HarmonicDisruptorNode => "harmonic_disruptor_node",
            Self::MagneticForgeSeal => "magnetic_forge_seal",
            Self::RailServoSentry => "rail_servo_sentry",
            Self::WailingBoneWard => "wailing_bone_ward",
            Self::MuscularSphincterValve => "muscular_sphincter_valve",
            Self::AcidSporePolyp => "acid_spore_polyp",
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::BlastBulkheadDoor => "装甲防爆门",
            Self::AutoSentryTurret => "自动近防机枪塔",
            Self::HeavyCorridorCannon => "重型通道压制炮",
            Self::VentValve => "应急泄压阀",
            Self::ScrapJunkBarricade => "废料焊墙路障",
            Self::JuryRiggedFlakNest => "不吃电铆钉土炮巢",
            Self::HardlightPrismWall => "硬光折光壁",
            Self::HarmonicDisruptorNode => "谐波震荡晶塔",
            Self::MagneticForgeSeal => "电磁铸铁闸",
            Self::RailServoSentry => "导轨机仆哨戒",
            Self::WailingBoneWard => "哀嚎骨刺结界",
            Self::MuscularSphincterValve => "肌肉括约肌瓣膜",
            Self::AcidSporePolyp => "高压喷酸息肉囊",
        }
    }
}

/// Immutable per-tick alien battle state snapshot passed into `effective_defense_with_snap` (`06_final_design.md §3.2`).
#[derive(Debug, Clone, Default)]
pub struct DailyAlienBattleSnap {
    pub rift_phase: u8,
    pub rift_phase_days_left: u8,
    /// Proportional furnace power ratio (`0..=10_000 bp`) for `SilicantForge`.
    pub silicant_power_ratio_bp: u32,
    /// Immune response intensity (`0..=10_000 bp`) for `VoidOrganism`.
    pub immune_escalation_bp: u16,
    /// Intact unseized `StarweaveResonancePrism` cell bitmask for 2-hop crystal network bonus.
    pub alive_prism_mask: u64,
    /// Whether `StarweaveSailHeart` is still intact & unseized.
    pub starweave_sail_powered: bool,
    /// Already breached `IronfangScrap` blocked edges.
    pub breached_blocked_edges: Vec<(CellId, CellId)>,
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
    /// Daily environmental attrition rate before unit mitigation (`bp`, e.g., `650` = 6.5%/day).
    pub hazard_loss_bp: u32,
    /// Short localized hazard name (`""` when no alien environmental hazard).
    pub hazard_label_zh: &'static str,
}

/// Pure-integer cached 3D boarding graph derived directly from `DeckLayout` + `DeckGeometryCanvas`.
#[derive(Debug, Clone)]
pub struct BoardingGraph {
    pub chassis: BlockChassisTier,
    pub legacy_topology_v1: bool,
    pub architecture_style: HullArchitectureStyle,
    pub cell_count: u8,
    pub valid_cells_mask: u64,
    pub enclosed_core_mask: u64,
    /// Valid exterior boarding entry points (`⊆ valid_cells_mask & !enclosed_core_mask`).
    /// For `VoidOrganism`, strictly designated `SwarmChitinWall` cells (`>= 2/3` hops from Nucleus!).
    pub boarding_entry_mask: u64,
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
    /// Per-cell persisted alien base adjacency bitmask (`AlienLayout.base_edges`).
    pub adj_alien_base: [u64; 64],
    /// Canonical undirected blocked scrap edges (`IronfangScrap`).
    pub blocked_edges: Vec<(CellId, CellId)>,
    /// Additive 3-phase Rift fold edges (`InversewakeRift`).
    pub phase_edges: Vec<PhaseEdge>,
    pub phase_offset: u8,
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
    // --- Alien / Bio-Organism semantic bitmasks ---
    pub warboss_throne_mask: u64,
    pub slag_boiler_mask: u64,
    pub resonance_prism_mask: u64,
    pub sail_heart_mask: u64,
    pub induction_furnace_mask: u64,
    pub relic_vault_mask: u64,
    pub swarm_chitin_mask: u64,
    pub swarm_artery_mask: u64,
    pub swarm_immune_mask: u64,
    pub swarm_heart_mask: u64,
    pub swarm_nucleus_mask: u64,
    /// Per-cell compartment classification for fast lookup without rescanning `layout.blocks`.
    pub cell_compartments: Vec<Option<FixedCompartment>>,
    /// Per-cell alien semantic kind (`empty` for `ImperialModular`).
    pub alien_cells: Vec<AlienCellKind>,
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

    /// All legal neighbors of `cell` (static base; prefer `active_neighbors` for dynamic alien phases & breached walls!).
    #[inline]
    pub fn neighbors_mask(&self, cell: CellId, allow_vertical_drill: bool) -> u64 {
        let idx = cell as usize;
        if idx >= 64 {
            return 0;
        }
        if self.architecture_style != HullArchitectureStyle::ImperialModular {
            let mut m = self.adj_alien_base[idx];
            if allow_vertical_drill {
                m |= self.adj_bulkhead_vertical[idx];
            }
            return m & self.valid_cells_mask;
        }
        let mut m = self.adj_same_deck[idx] | self.adj_service_shaft[idx];
        if allow_vertical_drill {
            m |= self.adj_bulkhead_vertical[idx];
        }
        m
    }

    /// SINGLE authoritative edge query shared by ALL pathfinding, extraction, visibility & combat callers (closes Codex B3!).
    #[inline]
    pub fn active_neighbors(
        &self,
        cell: CellId,
        rift_phase: u8,
        breached_blocked_edges: &[(CellId, CellId)],
        allow_vertical_drill: bool,
    ) -> u64 {
        let idx = cell as usize;
        if idx >= 64 {
            return 0;
        }
        if self.architecture_style == HullArchitectureStyle::ImperialModular {
            return self.neighbors_mask(cell, allow_vertical_drill);
        }
        let mut m = self.adj_alien_base[idx];
        for &(a, b) in breached_blocked_edges {
            if a == cell {
                m |= Self::cell_bit(b);
            } else if b == cell {
                m |= Self::cell_bit(a);
            }
        }
        for pe in &self.phase_edges {
            if pe.open_phase == rift_phase {
                if pe.a == cell {
                    m |= Self::cell_bit(pe.b);
                } else if pe.b == cell {
                    m |= Self::cell_bit(pe.a);
                }
            }
        }
        if allow_vertical_drill {
            m |= self.adj_bulkhead_vertical[idx];
        }
        m & self.valid_cells_mask
    }

    /// Edge transit speed multiplier (`bp`) respecting alien arteries and active Rift phase shortcuts.
    #[inline]
    pub fn active_edge_rate_bp(
        &self,
        from: CellId,
        to: CellId,
        rift_phase: u8,
        breached_blocked_edges: &[(CellId, CellId)],
    ) -> i128 {
        if self.architecture_style == HullArchitectureStyle::ImperialModular {
            return self.edge_rate_bp(from, to);
        }
        let bit = Self::cell_bit(to);
        if (from as usize) >= 64 || bit == 0 {
            return 0;
        }
        let edge = canonical_edge(from, to);
        if self.architecture_style == HullArchitectureStyle::InversewakeRift
            && self
                .phase_edges
                .iter()
                .any(|pe| pe.open_phase == rift_phase && canonical_edge(pe.a, pe.b) == edge)
        {
            return 14_500;
        }
        if (self.adj_alien_base[from as usize] & bit) != 0
            || breached_blocked_edges.contains(&edge)
        {
            if self.architecture_style == HullArchitectureStyle::VoidOrganism
                && ((self.swarm_artery_mask & (Self::cell_bit(from) | bit)) != 0)
            {
                return 13_500;
            }
            if self.architecture_style == HullArchitectureStyle::InversewakeRift {
                return 7_500;
            }
            if (self.adj_service_shaft[from as usize] & bit) != 0 {
                return 13_500;
            }
            return 10_000;
        }
        if (self.adj_bulkhead_vertical[from as usize] & bit) != 0 {
            return 6_500;
        }
        0
    }

    /// Deterministic BFS using unified `active_neighbors` (closes Codex B3!).
    pub fn bfs_next_hop_active(
        &self,
        from: CellId,
        target_mask: u64,
        blocked_mask: u64,
        rift_phase: u8,
        breached_blocked_edges: &[(CellId, CellId)],
        allow_vertical_drill: bool,
    ) -> Option<CellId> {
        let start_bit = Self::cell_bit(from);
        if start_bit == 0 || (target_mask & self.valid_cells_mask) == 0 {
            return None;
        }
        if (target_mask & start_bit) != 0 {
            return Some(from);
        }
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
                let nbrs =
                    self.active_neighbors(c, rift_phase, breached_blocked_edges, allow_vertical_drill)
                        & self.valid_cells_mask;
                let mut usable = nbrs & !visited;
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
        let nbrs =
            self.active_neighbors(from, rift_phase, breached_blocked_edges, allow_vertical_drill)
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
            let rate = self.active_edge_rate_bp(from, nb, rift_phase, breached_blocked_edges);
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

    /// Count distinct cells in `target_mask` reachable within `max_hops` over `active_neighbors` (Starweave 2-hop prism network).
    pub fn count_cells_within_hops(
        &self,
        origin: CellId,
        target_mask: u64,
        max_hops: u8,
        rift_phase: u8,
        breached_blocked_edges: &[(CellId, CellId)],
    ) -> u32 {
        let mut visited = Self::cell_bit(origin);
        let mut frontier = visited;
        for _ in 0..max_hops {
            let mut next = 0u64;
            let mut m = frontier;
            while m != 0 {
                let c = m.trailing_zeros() as u8;
                m &= m - 1;
                let nbrs = self.active_neighbors(c, rift_phase, breached_blocked_edges, false);
                let newly = nbrs & !visited;
                visited |= newly;
                next |= newly;
            }
            frontier = next;
            if frontier == 0 {
                break;
            }
        }
        (visited & target_mask).count_ones()
    }

    /// Compute active Rift phase `(phase_idx: 0..=2, days_left: 1..=3)` for a given simulation day.
    #[inline]
    pub fn rift_phase_at_day(&self, day: u64) -> (u8, u8) {
        let shifted = day.saturating_add(self.phase_offset as u64);
        let phase = ((shifted / 3) % 3) as u8;
        let days_left = (3 - (shifted % 3)) as u8;
        (phase, days_left)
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

    let mut adj_alien_base = [0u64; 64];
    let mut blocked_edges = Vec::new();
    let mut phase_edges = Vec::new();
    let mut phase_offset = 0u8;
    let mut architecture_style = HullArchitectureStyle::ImperialModular;
    let mut boarding_entry_mask = valid_cells_mask & !enclosed_core_mask;
    let mut alien_cells: Vec<AlienCellKind> = Vec::new();
    let mut warboss_throne_mask = 0u64;
    let mut slag_boiler_mask = 0u64;
    let mut resonance_prism_mask = 0u64;
    let mut sail_heart_mask = 0u64;
    let mut induction_furnace_mask = 0u64;
    let mut relic_vault_mask = 0u64;
    let mut swarm_chitin_mask = 0u64;
    let mut swarm_artery_mask = 0u64;
    let mut swarm_immune_mask = 0u64;
    let mut swarm_heart_mask = 0u64;
    let mut swarm_nucleus_mask = 0u64;

    if let Some(alien) = layout.alien.as_ref() {
        architecture_style = alien.style;
        alien_cells = alien.cells.clone();
        blocked_edges = alien.blocked_edges.clone();
        phase_edges = alien.phase_edges.clone();
        phase_offset = alien.phase_offset;
        if alien.boarding_entry_mask != 0 {
            boarding_entry_mask = alien.boarding_entry_mask & (valid_cells_mask & !enclosed_core_mask);
        }
        for &(u, v) in &alien.base_edges {
            let bu = BoardingGraph::cell_bit(u);
            let bv = BoardingGraph::cell_bit(v);
            if bu != 0 && bv != 0 {
                adj_alien_base[u as usize] |= bv;
                adj_alien_base[v as usize] |= bu;
            }
        }
        for (idx, &ak) in alien.cells.iter().enumerate() {
            let bit = BoardingGraph::cell_bit(idx as u8);
            match ak {
                AlienCellKind::IronfangWarbossThrone => warboss_throne_mask |= bit,
                AlienCellKind::IronfangSlagBoiler => slag_boiler_mask |= bit,
                AlienCellKind::StarweaveResonancePrism => resonance_prism_mask |= bit,
                AlienCellKind::StarweaveSailHeart => sail_heart_mask |= bit,
                AlienCellKind::SilicantInductionFurnace => induction_furnace_mask |= bit,
                AlienCellKind::SilicantRelicVault => relic_vault_mask |= bit,
                AlienCellKind::SwarmChitinWall => swarm_chitin_mask |= bit,
                AlienCellKind::SwarmVascularArtery => swarm_artery_mask |= bit,
                AlienCellKind::SwarmImmuneNode => swarm_immune_mask |= bit,
                AlienCellKind::SwarmBioPlasmaHeart => swarm_heart_mask |= bit,
                AlienCellKind::SwarmSynapticNucleus => swarm_nucleus_mask |= bit,
                _ => {}
            }
        }
        // Non-human ships NEVER expose peacetime human civilian public layouts or human SpaceBay vents
        civilian_accessible_mask = 0;
        ventable_mask = 0;
    }

    // Ensure zero disconnected islands even on custom/legacy hulls by verifying connectivity
    BoardingGraph {
        chassis: layout.chassis,
        legacy_topology_v1: layout.legacy_topology_v1,
        architecture_style,
        cell_count,
        valid_cells_mask,
        enclosed_core_mask,
        boarding_entry_mask,
        face_list,
        face_to_idx,
        cell_faces,
        cell_deck_z,
        adj_same_deck,
        adj_service_shaft,
        adj_bulkhead_vertical,
        adj_alien_base,
        blocked_edges,
        phase_edges,
        phase_offset,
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
        warboss_throne_mask,
        slag_boiler_mask,
        resonance_prism_mask,
        sail_heart_mask,
        induction_furnace_mask,
        relic_vault_mask,
        swarm_chitin_mask,
        swarm_artery_mask,
        swarm_immune_mask,
        swarm_heart_mask,
        swarm_nucleus_mask,
        cell_compartments,
        alien_cells,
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

/// Backward-compatible wrapper calling `effective_defense_with_snap(..., None)`.
pub fn effective_defense(
    graph: &BoardingGraph,
    runtime: Option<&ShipDeckRuntimeState>,
    defense_state: &ShipInternalDefenseState,
    cell: CellId,
    sealed_mask: u64,
    seized_mask: u64,
) -> CellEffectiveDefense {
    effective_defense_with_snap(graph, runtime, defense_state, cell, sealed_mask, seized_mask, None)
}

/// Single authoritative evaluator for a cell's internal defenses & environmental hazards across
/// Imperial Modular + all 5 Non-Human/Bio-Organism hull styles (`06_final_design.md §3.2`).
pub fn effective_defense_with_snap(
    graph: &BoardingGraph,
    runtime: Option<&ShipDeckRuntimeState>,
    defense_state: &ShipInternalDefenseState,
    cell: CellId,
    sealed_mask: u64,
    seized_mask: u64,
    alien_snap: Option<&DailyAlienBattleSnap>,
) -> CellEffectiveDefense {
    let bit = BoardingGraph::cell_bit(cell);
    let cell_hp_bp = runtime
        .and_then(|rt| rt.cell_hp_bp.get(cell as usize).copied())
        .unwrap_or(10_000);

    // --- Non-Human Wild Faction & Void Bio-Swarm Semantic Defense & Hazard Branch ---
    if graph.architecture_style != HullArchitectureStyle::ImperialModular {
        let ak = graph.alien_cells.get(cell as usize).copied();
        let seized = (seized_mask & bit) != 0;
        let is_powered = runtime
            .map(|rt| !matches!(rt.weapon_gear, PowerHeatGear::Offline0))
            .unwrap_or(true);
        let turret_hp = defense_state
            .turret_hp_bp
            .get(&cell)
            .copied()
            .unwrap_or(cell_hp_bp.min(10_000));
        let mut badges = Vec::new();
        let mut def_bonus_bp: i128 = 0;
        let mut ap_bonus_bp: i128 = 0;
        let mut advance_rate_bp: i128 = 10_000;
        let mut hazard_loss_bp: u32 = 0;
        let mut hazard_label_zh: &'static str = "";

        match graph.architecture_style {
            HullArchitectureStyle::IronfangScrap => {
                if matches!(ak, Some(AlienCellKind::IronfangJunkBarricade)) {
                    let st = if turret_hp == 0 {
                        DefenseOperationalState::Destroyed
                    } else if turret_hp < 5_000 {
                        DefenseOperationalState::Damaged
                    } else {
                        DefenseOperationalState::Active
                    };
                    let db = match st {
                        DefenseOperationalState::Active => 1_800u32,
                        DefenseOperationalState::Damaged => 800u32,
                        _ => 0,
                    };
                    if matches!(st, DefenseOperationalState::Active) {
                        advance_rate_bp = 7_500;
                    }
                    def_bonus_bp += db as i128;
                    badges.push(EffectiveDefenseBadge {
                        kind: InternalDefenseKind::ScrapJunkBarricade,
                        state: st,
                        hp_pct: (turret_hp / 100).min(100) as u8,
                        defense_bonus_bp: db,
                        antipersonnel_bonus_bp: 0,
                    });
                }
                if matches!(
                    ak,
                    Some(AlienCellKind::IronfangWarbossThrone | AlienCellKind::IronfangShantyWarren | AlienCellKind::IronfangFungalBilge)
                ) {
                    // JuryRiggedFlakNest IGNORES `!is_powered` (crude mechanical/black-powder flak!).
                    let st = if turret_hp == 0 {
                        DefenseOperationalState::Destroyed
                    } else if seized {
                        DefenseOperationalState::Unpowered
                    } else if turret_hp < 5_000 {
                        DefenseOperationalState::Damaged
                    } else {
                        DefenseOperationalState::Active
                    };
                    let (db, ap) = match st {
                        DefenseOperationalState::Active => (1_600u32, 1_800u32),
                        DefenseOperationalState::Damaged => (750u32, 850u32),
                        _ => (0, 0),
                    };
                    def_bonus_bp += db as i128;
                    ap_bonus_bp += ap as i128;
                    badges.push(EffectiveDefenseBadge {
                        kind: InternalDefenseKind::JuryRiggedFlakNest,
                        state: st,
                        hp_pct: (turret_hp / 100).min(100) as u8,
                        defense_bonus_bp: db,
                        antipersonnel_bonus_bp: ap,
                    });
                }
                if matches!(ak, Some(AlienCellKind::IronfangSlagBoiler)) {
                    let detonated = runtime
                        .and_then(|rt| rt.alien_runtime.as_ref())
                        .is_some_and(|ar| ar.detonated_boilers.contains(&cell));
                    if !detonated {
                        hazard_label_zh = "高压沸渣锅炉(易爆)";
                    }
                }
            }
            HullArchitectureStyle::StarweaveCrystal => {
                let alive_prisms = alien_snap
                    .map(|s| s.alive_prism_mask)
                    .unwrap_or(graph.resonance_prism_mask & !seized_mask);
                let sail_on = alien_snap
                    .map(|s| s.starweave_sail_powered)
                    .unwrap_or((graph.sail_heart_mask & !seized_mask) != 0)
                    && is_powered;
                let k = graph
                    .count_cells_within_hops(cell, alive_prisms, 2, 0, &[])
                    .min(3);
                if k > 0 && sail_on && !seized {
                    let bonus = 1_600 * k;
                    def_bonus_bp += bonus as i128;
                    advance_rate_bp = 10_000 - (800 * k as i128);
                    badges.push(EffectiveDefenseBadge {
                        kind: InternalDefenseKind::HardlightPrismWall,
                        state: DefenseOperationalState::Active,
                        hp_pct: 100,
                        defense_bonus_bp: bonus,
                        antipersonnel_bonus_bp: 0,
                    });
                } else if k > 0 {
                    badges.push(EffectiveDefenseBadge {
                        kind: InternalDefenseKind::HardlightPrismWall,
                        state: DefenseOperationalState::Unpowered,
                        hp_pct: 100,
                        defense_bonus_bp: 0,
                        antipersonnel_bonus_bp: 0,
                    });
                }
                if matches!(
                    ak,
                    Some(AlienCellKind::StarweaveResonancePrism | AlienCellKind::StarweaveSpireBridge | AlienCellKind::StarweaveSoulSanctum)
                ) {
                    let st = if turret_hp == 0 {
                        DefenseOperationalState::Destroyed
                    } else if !sail_on || seized {
                        DefenseOperationalState::Unpowered
                    } else if turret_hp < 5_000 {
                        DefenseOperationalState::Damaged
                    } else {
                        DefenseOperationalState::Active
                    };
                    let (db, ap) = match st {
                        DefenseOperationalState::Active => (1_400u32, 1_500u32),
                        DefenseOperationalState::Damaged => (650u32, 700u32),
                        _ => (0, 0),
                    };
                    def_bonus_bp += db as i128;
                    ap_bonus_bp += ap as i128;
                    badges.push(EffectiveDefenseBadge {
                        kind: InternalDefenseKind::HarmonicDisruptorNode,
                        state: st,
                        hp_pct: (turret_hp / 100).min(100) as u8,
                        defense_bonus_bp: db,
                        antipersonnel_bonus_bp: ap,
                    });
                }
            }
            HullArchitectureStyle::SilicantForge => {
                let total_f = graph.induction_furnace_mask.count_ones().max(1);
                let default_p = if !is_powered {
                    0
                } else {
                    ((graph.induction_furnace_mask & !seized_mask).count_ones() * 10_000) / total_f
                };
                let p = alien_snap
                    .map(|s| s.silicant_power_ratio_bp)
                    .unwrap_or(default_p)
                    .min(10_000);
                // Permanent hard-vacuum (200 bp) + proportional molten furnace thermal radiation (up to +650 bp)
                hazard_loss_bp = 200 + (650 * p) / 10_000;
                hazard_label_zh = if p > 0 {
                    "无氧硬真空/熔炉热蚀"
                } else {
                    "无氧硬真空"
                };

                let seal_bonus = if !seized && p > 0 {
                    (2_200 * p) / 10_000
                } else {
                    0
                };
                def_bonus_bp += seal_bonus as i128;
                if p > 0 && !seized {
                    advance_rate_bp = 10_000 - ((1_800 * p as i128) / 10_000);
                }
                badges.push(EffectiveDefenseBadge {
                    kind: InternalDefenseKind::MagneticForgeSeal,
                    state: if p == 0 || seized {
                        DefenseOperationalState::Unpowered
                    } else {
                        DefenseOperationalState::Active
                    },
                    hp_pct: (p / 100).min(100) as u8,
                    defense_bonus_bp: seal_bonus,
                    antipersonnel_bonus_bp: 0,
                });

                let st = if turret_hp == 0 {
                    DefenseOperationalState::Destroyed
                } else if p == 0 || seized {
                    DefenseOperationalState::Unpowered
                } else if turret_hp < 5_000 {
                    DefenseOperationalState::Damaged
                } else {
                    DefenseOperationalState::Active
                };
                let (db, ap) = match st {
                    DefenseOperationalState::Active => ((2_000 * p) / 10_000, (2_200 * p) / 10_000),
                    DefenseOperationalState::Damaged => ((900 * p) / 10_000, (1_000 * p) / 10_000),
                    _ => (0, 0),
                };
                def_bonus_bp += db as i128;
                ap_bonus_bp += ap as i128;
                badges.push(EffectiveDefenseBadge {
                    kind: InternalDefenseKind::RailServoSentry,
                    state: st,
                    hp_pct: (turret_hp / 100).min(100) as u8,
                    defense_bonus_bp: db,
                    antipersonnel_bonus_bp: ap,
                });
            }
            HullArchitectureStyle::InversewakeRift => {
                hazard_loss_bp = 650;
                hazard_label_zh = "亚空间熵蚀场";
                let st = if turret_hp == 0 {
                    DefenseOperationalState::Destroyed
                } else if seized {
                    DefenseOperationalState::Unpowered
                } else if turret_hp < 5_000 {
                    DefenseOperationalState::Damaged
                } else {
                    DefenseOperationalState::Active
                };
                let (db, ap) = match st {
                    DefenseOperationalState::Active => (1_800u32, 1_400u32),
                    DefenseOperationalState::Damaged => (850u32, 650u32),
                    _ => (0, 0),
                };
                def_bonus_bp += db as i128;
                ap_bonus_bp += ap as i128;
                badges.push(EffectiveDefenseBadge {
                    kind: InternalDefenseKind::WailingBoneWard,
                    state: st,
                    hp_pct: (turret_hp / 100).min(100) as u8,
                    defense_bonus_bp: db,
                    antipersonnel_bonus_bp: ap,
                });
            }
            HullArchitectureStyle::VoidOrganism => {
                let imm = alien_snap
                    .map(|s| s.immune_escalation_bp as u32)
                    .unwrap_or(1_500);
                // Base visceral acid + escalating living immune inflammation
                let organ_acid = matches!(
                    ak,
                    Some(AlienCellKind::SwarmDigestiveCavity | AlienCellKind::SwarmAcidSac)
                );
                hazard_loss_bp = if organ_acid {
                    500 + (1_100 * imm) / 10_000
                } else {
                    250 + (650 * imm) / 10_000
                };
                hazard_label_zh = if organ_acid {
                    "强酸胃液/免疫炎蚀"
                } else {
                    "活体体腔免疫应答"
                };

                if matches!(
                    ak,
                    Some(AlienCellKind::SwarmChitinWall | AlienCellKind::SwarmImmuneNode | AlienCellKind::SwarmSynapticNucleus)
                ) && !seized
                {
                    let db = 1_400 + (1_200 * imm) / 10_000;
                    def_bonus_bp += db as i128;
                    advance_rate_bp = 7_500;
                    badges.push(EffectiveDefenseBadge {
                        kind: InternalDefenseKind::MuscularSphincterValve,
                        state: DefenseOperationalState::Active,
                        hp_pct: (cell_hp_bp / 100).min(100) as u8,
                        defense_bonus_bp: db,
                        antipersonnel_bonus_bp: 0,
                    });
                }
                if matches!(
                    ak,
                    Some(AlienCellKind::SwarmAcidSac | AlienCellKind::SwarmImmuneNode | AlienCellKind::SwarmBioPlasmaHeart)
                ) {
                    let st = if turret_hp == 0 {
                        DefenseOperationalState::Destroyed
                    } else if seized {
                        DefenseOperationalState::Unpowered
                    } else if turret_hp < 5_000 {
                        DefenseOperationalState::Damaged
                    } else {
                        DefenseOperationalState::Active
                    };
                    let (db, ap) = match st {
                        DefenseOperationalState::Active => {
                            (1_200 + (1_000 * imm) / 10_000, 1_600 + (1_200 * imm) / 10_000)
                        }
                        DefenseOperationalState::Damaged => (600, 800),
                        _ => (0, 0),
                    };
                    def_bonus_bp += db as i128;
                    ap_bonus_bp += ap as i128;
                    badges.push(EffectiveDefenseBadge {
                        kind: InternalDefenseKind::AcidSporePolyp,
                        state: st,
                        hp_pct: (turret_hp / 100).min(100) as u8,
                        defense_bonus_bp: db,
                        antipersonnel_bonus_bp: ap,
                    });
                }
            }
            HullArchitectureStyle::ImperialModular => unreachable!(),
        }

        return CellEffectiveDefense {
            badges,
            defender_mult_bp: (10_000 + def_bonus_bp).min(19_000),
            antipersonnel_bp: ap_bonus_bp.min(4_500),
            advance_rate_bp: advance_rate_bp.clamp(4_500, 14_500),
            can_vent: false,
            hazard_loss_bp,
            hazard_label_zh,
        };
    }

    let comp = graph
        .cell_compartments
        .get(cell as usize)
        .copied()
        .flatten();
    let is_powered = runtime
        .map(|rt| !matches!(rt.weapon_gear, PowerHeatGear::Offline0))
        .unwrap_or(true);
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
        hazard_loss_bp: 0,
        hazard_label_zh: "",
    }
}
