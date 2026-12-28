//! 3D Multi-Deck Spatial Boarding Graph (`u64` 60-cell / `u128` 94-face bitsets) &
//! Unified Internal Defense Evaluator (`effective_defense`) shared by combat and `SeatView`.
//!
//! Strict invariants (`06_final_design.md`):
//! - 100% pure-integer deterministic Rust, ZERO `HashMap`/`HashSet`, ZERO `f32`/`f64`.
//! - Enclosed core cells (`Capital`: 2, `Titan`: 6, plus modded `forced_enclosed_core_cells`) map to
//!   ZERO exposed `FaceId`s and can NEVER receive direct external boarding insertions.
//! - All 13 internal defense kinds, transit rates, outer PD weights, caps, and environmental hazard
//!   scaling coefficients live in `data/v2/shipbuilding/alien_and_damage.json` +
//!   `scripts/v2/formulas/baked_ship_damage.lua` (`BakedLutBank.baked_rules["/boarding_defenses/..."]`),
//!   preserving `DailyLuaCalls == 0`.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use sc_v2_data::ops::lut::BakedLutBank;
use sc_v2_data::types::CompiledV2Data;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::v2::ship::geometry::{
    build_3d_structural_edges_with_data, build_deck_geometry_with_data, exposed_faces_set,
    is_extra_express_edge, map_cells_to_blocks_with_data, DeckGeometryCanvas,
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

#[inline]
fn lut_str(luts: &BakedLutBank, pointer: &str, fallback: &'static str) -> Cow<'static, str> {
    match luts.rule_at(pointer).and_then(Value::as_str) {
        Some(s) if s == fallback => Cow::Borrowed(fallback),
        Some(s) => Cow::Owned(s.to_string()),
        None => Cow::Borrowed(fallback),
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

    pub fn label_zh_with_data<'a>(self, data: &'a CompiledV2Data) -> &'a str {
        let ptr = format!(
            "/shipbuilding/alien_and_damage/internal_defenses/{}/label_zh",
            self.as_str()
        );
        data.str_at(&ptr, self.as_str())
    }

    pub fn label_zh(self) -> &'static str {
        self.label_zh_with_data(CompiledV2Data::official_base_static())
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
    pub hazard_label_zh: Cow<'static, str>,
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
    /// Per-cell same-deck orthogonal adjacency bitmask.
    pub adj_same_deck: [u64; 64],
    /// Per-cell cross-deck `ServiceTrunk` / `extra_edges` express shaft adjacency bitmask.
    pub adj_service_shaft: [u64; 64],
    /// Per-cell cross-deck solid bulkhead adjacency bitmask.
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
            1u64 << u32::from(cell)
        } else {
            0
        }
    }

    #[inline]
    pub fn face_bit(face_idx: u8) -> u128 {
        if (face_idx as usize) < 128 {
            1u128 << u32::from(face_idx)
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

    /// Edge transit speed multiplier (`bp`) bound to `luts`, respecting alien arteries and active Rift phase shortcuts.
    #[inline]
    pub fn active_edge_rate_bp_with_luts(
        &self,
        luts: &BakedLutBank,
        from: CellId,
        to: CellId,
        rift_phase: u8,
        breached_blocked_edges: &[(CellId, CellId)],
    ) -> i128 {
        if self.architecture_style == HullArchitectureStyle::ImperialModular {
            return self.edge_rate_bp_with_luts(luts, from, to);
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
            return i128::from(luts.rule_i64(
                "/boarding_defenses/boarding_rules/edge_rates_bp/rift_phase_shortcut_bp",
                14_500,
            ));
        }
        if (self.adj_alien_base[from as usize] & bit) != 0
            || breached_blocked_edges.contains(&edge)
        {
            if self.architecture_style == HullArchitectureStyle::VoidOrganism
                && ((self.swarm_artery_mask & (Self::cell_bit(from) | bit)) != 0)
            {
                return i128::from(luts.rule_i64(
                    "/boarding_defenses/boarding_rules/edge_rates_bp/swarm_artery_bp",
                    13_500,
                ));
            }
            if self.architecture_style == HullArchitectureStyle::InversewakeRift {
                return i128::from(luts.rule_i64(
                    "/boarding_defenses/boarding_rules/edge_rates_bp/rift_normal_corridor_bp",
                    7_500,
                ));
            }
            if (self.adj_service_shaft[from as usize] & bit) != 0 {
                return i128::from(luts.rule_i64(
                    "/boarding_defenses/boarding_rules/edge_rates_bp/service_shaft_bp",
                    13_500,
                ));
            }
            return i128::from(luts.rule_i64(
                "/boarding_defenses/boarding_rules/edge_rates_bp/same_deck_bp",
                10_000,
            ));
        }
        if (self.adj_bulkhead_vertical[from as usize] & bit) != 0 {
            return i128::from(luts.rule_i64(
                "/boarding_defenses/boarding_rules/edge_rates_bp/bulkhead_drill_bp",
                6_500,
            ));
        }
        0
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
        self.active_edge_rate_bp_with_luts(
            &crate::v2::policy_host::official_base_luts(),
            from,
            to,
            rift_phase,
            breached_blocked_edges,
        )
    }

    /// Deterministic BFS using unified `active_neighbors` bound to `luts` (closes Codex B3!).
    pub fn bfs_next_hop_active_with_luts(
        &self,
        luts: &BakedLutBank,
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
                let nbrs = self.active_neighbors(
                    c,
                    rift_phase,
                    breached_blocked_edges,
                    allow_vertical_drill,
                ) & self.valid_cells_mask;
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
            let rate =
                self.active_edge_rate_bp_with_luts(luts, from, nb, rift_phase, breached_blocked_edges);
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
        self.bfs_next_hop_active_with_luts(
            &crate::v2::policy_host::official_base_luts(),
            from,
            target_mask,
            blocked_mask,
            rift_phase,
            breached_blocked_edges,
            allow_vertical_drill,
        )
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

    /// Compute active Rift phase `(phase_idx, days_left)` for a given simulation day bound to `luts`.
    #[inline]
    pub fn rift_phase_at_day_with_luts(&self, luts: &BakedLutBank, day: u64) -> (u8, u8) {
        let period = luts
            .rule_i64(
                "/boarding_defenses/boarding_rules/hazards/rift_phase_period_days",
                3,
            )
            .max(1) as u64;
        let count = luts
            .rule_i64("/boarding_defenses/boarding_rules/hazards/rift_phase_count", 3)
            .max(1) as u64;
        let shifted = day.saturating_add(u64::from(self.phase_offset));
        let phase = ((shifted / period) % count) as u8;
        let days_left = (period - (shifted % period)) as u8;
        (phase, days_left)
    }

    /// Compute active Rift phase `(phase_idx: 0..=2, days_left: 1..=3)` for a given simulation day.
    #[inline]
    pub fn rift_phase_at_day(&self, day: u64) -> (u8, u8) {
        self.rift_phase_at_day_with_luts(&crate::v2::policy_host::official_base_luts(), day)
    }

    /// Edge transit speed multiplier (`bp`) bound to `luts`.
    #[inline]
    pub fn edge_rate_bp_with_luts(&self, luts: &BakedLutBank, from: CellId, to: CellId) -> i128 {
        let idx = from as usize;
        let bit = Self::cell_bit(to);
        if idx >= 64 || bit == 0 {
            return 0;
        }
        if (self.adj_service_shaft[idx] & bit) != 0 {
            i128::from(luts.rule_i64(
                "/boarding_defenses/boarding_rules/edge_rates_bp/service_shaft_bp",
                13_500,
            ))
        } else if (self.adj_same_deck[idx] & bit) != 0 {
            i128::from(luts.rule_i64(
                "/boarding_defenses/boarding_rules/edge_rates_bp/same_deck_bp",
                10_000,
            ))
        } else if (self.adj_bulkhead_vertical[idx] & bit) != 0 {
            i128::from(luts.rule_i64(
                "/boarding_defenses/boarding_rules/edge_rates_bp/bulkhead_drill_bp",
                6_500,
            ))
        } else {
            0
        }
    }

    /// Edge transit speed multiplier (`bp`).
    #[inline]
    pub fn edge_rate_bp(&self, from: CellId, to: CellId) -> i128 {
        self.edge_rate_bp_with_luts(&crate::v2::policy_host::official_base_luts(), from, to)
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
            let adj = (self.adj_same_deck[c as usize] | self.adj_service_shaft[c as usize])
                & !(self.citadel_mask
                    | self.magazine_mask
                    | self.energy_pool_mask
                    | self.enclosed_core_mask);
            expanded |= adj;
        }
        expanded & self.valid_cells_mask
    }

    /// Deterministic zero-allocation bitmask BFS bound to `luts`.
    pub fn bfs_next_hop_with_luts(
        &self,
        luts: &BakedLutBank,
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
            let rate = self.edge_rate_bp_with_luts(luts, from, nb);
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

    /// Deterministic zero-allocation bitmask BFS returning the immediate next-hop `CellId` from `from`
    /// toward any cell in `target_mask`, respecting `blocked_mask`.
    pub fn bfs_next_hop(
        &self,
        from: CellId,
        target_mask: u64,
        blocked_mask: u64,
        allow_vertical_drill: bool,
    ) -> Option<CellId> {
        self.bfs_next_hop_with_luts(
            &crate::v2::policy_host::official_base_luts(),
            from,
            target_mask,
            blocked_mask,
            allow_vertical_drill,
        )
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

/// Build a 3D `BoardingGraph` directly from an authoritative `DeckLayout` bound to `data`,
/// honoring `blocked_edges`, `extra_edges` (express cross-deck shafts/tunnels), and `forced_enclosed_core_cells`!
pub fn build_boarding_graph_from_deck_layout_with_data(
    data: &CompiledV2Data,
    layout: &DeckLayout,
) -> BoardingGraph {
    let geo: DeckGeometryCanvas = build_deck_geometry_with_data(data, layout.chassis);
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
        if (f.cell as usize) < cell_faces.len()
            && (enclosed_core_mask & BoardingGraph::cell_bit(f.cell)) == 0
        {
            cell_faces[f.cell as usize].push(fi);
        }
    }

    let cell_to_block = map_cells_to_blocks_with_data(data, &geo, layout).unwrap_or_default();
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
                let eff_fo = fitout.unwrap_or_else(|| shell.default_fitout_with_data(data));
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

    for (u, v, cross_deck) in
        build_3d_structural_edges_with_data(data, layout.chassis, layout.legacy_topology_v1)
    {
        let bu = BoardingGraph::cell_bit(u);
        let bv = BoardingGraph::cell_bit(v);
        if bu == 0 || bv == 0 {
            continue;
        }
        let express = !layout.legacy_topology_v1 && is_extra_express_edge(data, layout.chassis, u, v);
        if express {
            adj_service_shaft[u as usize] |= bv;
            adj_service_shaft[v as usize] |= bu;
        } else if !cross_deck {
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
        civilian_accessible_mask = 0;
        ventable_mask = 0;
    }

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

/// Build a 3D `BoardingGraph` directly from an authoritative `DeckLayout`.
pub fn build_boarding_graph_from_deck_layout(layout: &DeckLayout) -> BoardingGraph {
    build_boarding_graph_from_deck_layout_with_data(CompiledV2Data::official_base_static(), layout)
}

/// Count intact external mounts of a given kind on `runtime` bound to `luts`.
pub fn count_intact_external_mounts_with_luts(
    luts: &BakedLutBank,
    runtime: &ShipDeckRuntimeState,
    kind: ExternalMountKind,
) -> u16 {
    let min_hp = luts.rule_i64(
        "/boarding_defenses/boarding_rules/outer_pd/intact_mount_min_hp_bp",
        2_500,
    ) as u16;
    let mut count = 0u16;
    for (face, &mounted) in &runtime.layout.external_mounts {
        if mounted == kind {
            let hp = runtime.mount_hp_bp.get(face).copied().unwrap_or(10_000);
            if hp >= min_hp {
                count = count.saturating_add(1);
            }
        }
    }
    count
}

/// Count intact external mounts of a given kind on `runtime` (missing `mount_hp_bp` defaults to 10,000 bp intact!).
pub fn count_intact_external_mounts(
    runtime: &ShipDeckRuntimeState,
    kind: ExternalMountKind,
) -> u16 {
    count_intact_external_mounts_with_luts(
        &crate::v2::policy_host::official_base_luts(),
        runtime,
        kind,
    )
}

/// Compute effective outer Point Defense rating for a multi-deck ship bound to `luts`.
pub fn deck_outer_pd_stats_with_luts(
    luts: &BakedLutBank,
    runtime: &ShipDeckRuntimeState,
) -> (i64, i64) {
    let min_pwr_bp = luts.rule_i64(
        "/boarding_defenses/boarding_rules/outer_pd/min_power_scale_bp",
        1_000,
    );
    let min_hp_bp = luts.rule_i64(
        "/boarding_defenses/boarding_rules/outer_pd/pd_active_min_hp_bp",
        2_000,
    );
    let w_pd = luts.rule_i64(
        "/boarding_defenses/boarding_rules/outer_pd/point_defense_cluster_weight",
        120,
    );
    let w_recon = luts.rule_i64(
        "/boarding_defenses/boarding_rules/outer_pd/light_recon_pd_pod_weight",
        65,
    );
    let w_dock = luts.rule_i64(
        "/boarding_defenses/boarding_rules/outer_pd/external_craft_dock_rack_weight",
        30,
    );

    let mut max_pd: i64 = 0;
    let mut active_pd: i64 = 0;
    let power_scale: i64 = i64::from(runtime.weapon_gear.bp_with_luts(luts)).max(min_pwr_bp);
    for (face, &mounted) in &runtime.layout.external_mounts {
        let base_w: i64 = match mounted {
            ExternalMountKind::PointDefenseCluster => w_pd,
            ExternalMountKind::LightReconPdPod => w_recon,
            ExternalMountKind::ExternalCraftDockRack => w_dock,
            _ => 0,
        };
        if base_w <= 0 {
            continue;
        }
        max_pd += base_w;
        let hp = i64::from(runtime.mount_hp_bp.get(face).copied().unwrap_or(10_000));
        if hp >= min_hp_bp {
            active_pd += (base_w * hp * power_scale) / 100_000_000;
        }
    }
    (active_pd, max_pd)
}

/// Compute effective outer Point Defense rating for a multi-deck ship (`PointDefenseCluster` + `LightReconPdPod`).
pub fn deck_outer_pd_stats(runtime: &ShipDeckRuntimeState) -> (i64, i64) {
    deck_outer_pd_stats_with_luts(&crate::v2::policy_host::official_base_luts(), runtime)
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
    effective_defense_with_snap(
        graph,
        runtime,
        defense_state,
        cell,
        sealed_mask,
        seized_mask,
        None,
    )
}

/// Single authoritative evaluator for a cell's internal defenses & environmental hazards.
pub fn effective_defense_with_snap(
    graph: &BoardingGraph,
    runtime: Option<&ShipDeckRuntimeState>,
    defense_state: &ShipInternalDefenseState,
    cell: CellId,
    sealed_mask: u64,
    seized_mask: u64,
    alien_snap: Option<&DailyAlienBattleSnap>,
) -> CellEffectiveDefense {
    effective_defense_with_snap_and_luts(
        &crate::v2::policy_host::official_base_luts(),
        graph,
        runtime,
        defense_state,
        cell,
        sealed_mask,
        seized_mask,
        alien_snap,
    )
}

/// Single authoritative evaluator bound to `luts` (`DailyLuaCalls == 0`) across Imperial Modular
/// + all 5 Non-Human/Bio-Organism hull styles (`06_final_design.md §3.2`).
#[allow(clippy::too_many_arguments)]
pub fn effective_defense_with_snap_and_luts(
    luts: &BakedLutBank,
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
        let mut hazard_label_zh: Cow<'static, str> = Cow::Borrowed("");

        match graph.architecture_style {
            HullArchitectureStyle::IronfangScrap => {
                if matches!(ak, Some(AlienCellKind::IronfangJunkBarricade)) {
                    let dmg_hp = luts.rule_i64(
                        "/boarding_defenses/internal_defenses/scrap_junk_barricade/damaged_hp_bp",
                        5_000,
                    ) as u16;
                    let act_db = luts.rule_i64(
                        "/boarding_defenses/internal_defenses/scrap_junk_barricade/active_def_bp",
                        1_800,
                    ) as u32;
                    let dmg_db = luts.rule_i64(
                        "/boarding_defenses/internal_defenses/scrap_junk_barricade/damaged_def_bp",
                        800,
                    ) as u32;
                    let act_adv = i128::from(luts.rule_i64(
                        "/boarding_defenses/internal_defenses/scrap_junk_barricade/active_advance_rate_bp",
                        7_500,
                    ));
                    let st = if turret_hp == 0 {
                        DefenseOperationalState::Destroyed
                    } else if turret_hp < dmg_hp {
                        DefenseOperationalState::Damaged
                    } else {
                        DefenseOperationalState::Active
                    };
                    let db = match st {
                        DefenseOperationalState::Active => act_db,
                        DefenseOperationalState::Damaged => dmg_db,
                        _ => 0,
                    };
                    if matches!(st, DefenseOperationalState::Active) {
                        advance_rate_bp = act_adv;
                    }
                    def_bonus_bp += i128::from(db);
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
                    Some(
                        AlienCellKind::IronfangWarbossThrone
                            | AlienCellKind::IronfangShantyWarren
                            | AlienCellKind::IronfangFungalBilge
                    )
                ) {
                    let dmg_hp = luts.rule_i64(
                        "/boarding_defenses/internal_defenses/jury_rigged_flak_nest/damaged_hp_bp",
                        5_000,
                    ) as u16;
                    let act_db = luts.rule_i64(
                        "/boarding_defenses/internal_defenses/jury_rigged_flak_nest/active_def_bp",
                        1_600,
                    ) as u32;
                    let dmg_db = luts.rule_i64(
                        "/boarding_defenses/internal_defenses/jury_rigged_flak_nest/damaged_def_bp",
                        750,
                    ) as u32;
                    let act_ap = luts.rule_i64(
                        "/boarding_defenses/internal_defenses/jury_rigged_flak_nest/active_ap_bp",
                        1_800,
                    ) as u32;
                    let dmg_ap = luts.rule_i64(
                        "/boarding_defenses/internal_defenses/jury_rigged_flak_nest/damaged_ap_bp",
                        850,
                    ) as u32;

                    let st = if turret_hp == 0 {
                        DefenseOperationalState::Destroyed
                    } else if seized {
                        DefenseOperationalState::Unpowered
                    } else if turret_hp < dmg_hp {
                        DefenseOperationalState::Damaged
                    } else {
                        DefenseOperationalState::Active
                    };
                    let (db, ap) = match st {
                        DefenseOperationalState::Active => (act_db, act_ap),
                        DefenseOperationalState::Damaged => (dmg_db, dmg_ap),
                        _ => (0, 0),
                    };
                    def_bonus_bp += i128::from(db);
                    ap_bonus_bp += i128::from(ap);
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
                        hazard_label_zh = lut_str(
                            luts,
                            "/boarding_defenses/boarding_rules/hazards/ironfang_boiler_label_zh",
                            "高压沸渣锅炉(易爆)",
                        );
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
                let max_hops = luts
                    .rule_i64(
                        "/boarding_defenses/internal_defenses/hardlight_prism_wall/max_prism_hops",
                        2,
                    )
                    .clamp(0, 16) as u8;
                let max_stack = luts
                    .rule_i64(
                        "/boarding_defenses/internal_defenses/hardlight_prism_wall/max_prism_stack",
                        3,
                    )
                    .max(1) as u32;
                let per_def = luts.rule_i64(
                    "/boarding_defenses/internal_defenses/hardlight_prism_wall/per_prism_def_bp",
                    1_600,
                ) as u32;
                let per_slow = i128::from(luts.rule_i64(
                    "/boarding_defenses/internal_defenses/hardlight_prism_wall/per_prism_slow_bp",
                    800,
                ));

                let k = graph
                    .count_cells_within_hops(cell, alive_prisms, max_hops, 0, &[])
                    .min(max_stack);
                if k > 0 && sail_on && !seized {
                    let bonus = per_def * k;
                    def_bonus_bp += i128::from(bonus);
                    advance_rate_bp = 10_000 - (per_slow * i128::from(k));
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
                    Some(
                        AlienCellKind::StarweaveResonancePrism
                            | AlienCellKind::StarweaveSpireBridge
                            | AlienCellKind::StarweaveSoulSanctum
                    )
                ) {
                    let dmg_hp = luts.rule_i64(
                        "/boarding_defenses/internal_defenses/harmonic_disruptor_node/damaged_hp_bp",
                        5_000,
                    ) as u16;
                    let act_db = luts.rule_i64(
                        "/boarding_defenses/internal_defenses/harmonic_disruptor_node/active_def_bp",
                        1_400,
                    ) as u32;
                    let dmg_db = luts.rule_i64(
                        "/boarding_defenses/internal_defenses/harmonic_disruptor_node/damaged_def_bp",
                        650,
                    ) as u32;
                    let act_ap = luts.rule_i64(
                        "/boarding_defenses/internal_defenses/harmonic_disruptor_node/active_ap_bp",
                        1_500,
                    ) as u32;
                    let dmg_ap = luts.rule_i64(
                        "/boarding_defenses/internal_defenses/harmonic_disruptor_node/damaged_ap_bp",
                        700,
                    ) as u32;

                    let st = if turret_hp == 0 {
                        DefenseOperationalState::Destroyed
                    } else if !sail_on || seized {
                        DefenseOperationalState::Unpowered
                    } else if turret_hp < dmg_hp {
                        DefenseOperationalState::Damaged
                    } else {
                        DefenseOperationalState::Active
                    };
                    let (db, ap) = match st {
                        DefenseOperationalState::Active => (act_db, act_ap),
                        DefenseOperationalState::Damaged => (dmg_db, dmg_ap),
                        _ => (0, 0),
                    };
                    def_bonus_bp += i128::from(db);
                    ap_bonus_bp += i128::from(ap);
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
                let vac_base = luts.rule_i64(
                    "/boarding_defenses/boarding_rules/hazards/silicant_vacuum_base_bp",
                    200,
                ) as u32;
                let fur_extra = luts.rule_i64(
                    "/boarding_defenses/boarding_rules/hazards/silicant_furnace_extra_bp",
                    650,
                ) as u32;
                hazard_loss_bp = vac_base + (fur_extra * p) / 10_000;
                hazard_label_zh = if p > 0 {
                    lut_str(
                        luts,
                        "/boarding_defenses/boarding_rules/hazards/silicant_powered_label_zh",
                        "无氧硬真空/熔炉热蚀",
                    )
                } else {
                    lut_str(
                        luts,
                        "/boarding_defenses/boarding_rules/hazards/silicant_unpowered_label_zh",
                        "无氧硬真空",
                    )
                };

                let seal_max_def = luts.rule_i64(
                    "/boarding_defenses/internal_defenses/magnetic_forge_seal/max_def_bp",
                    2_200,
                ) as u32;
                let seal_max_slow = i128::from(luts.rule_i64(
                    "/boarding_defenses/internal_defenses/magnetic_forge_seal/max_slow_bp",
                    1_800,
                ));
                let seal_bonus = if !seized && p > 0 {
                    (seal_max_def * p) / 10_000
                } else {
                    0
                };
                def_bonus_bp += i128::from(seal_bonus);
                if p > 0 && !seized {
                    advance_rate_bp = 10_000 - ((seal_max_slow * i128::from(p)) / 10_000);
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

                let dmg_hp = luts.rule_i64(
                    "/boarding_defenses/internal_defenses/rail_servo_sentry/damaged_hp_bp",
                    5_000,
                ) as u16;
                let act_db = luts.rule_i64(
                    "/boarding_defenses/internal_defenses/rail_servo_sentry/active_def_bp",
                    2_000,
                ) as u32;
                let dmg_db = luts.rule_i64(
                    "/boarding_defenses/internal_defenses/rail_servo_sentry/damaged_def_bp",
                    900,
                ) as u32;
                let act_ap = luts.rule_i64(
                    "/boarding_defenses/internal_defenses/rail_servo_sentry/active_ap_bp",
                    2_200,
                ) as u32;
                let dmg_ap = luts.rule_i64(
                    "/boarding_defenses/internal_defenses/rail_servo_sentry/damaged_ap_bp",
                    1_000,
                ) as u32;

                let st = if turret_hp == 0 {
                    DefenseOperationalState::Destroyed
                } else if p == 0 || seized {
                    DefenseOperationalState::Unpowered
                } else if turret_hp < dmg_hp {
                    DefenseOperationalState::Damaged
                } else {
                    DefenseOperationalState::Active
                };
                let (db, ap) = match st {
                    DefenseOperationalState::Active => {
                        ((act_db * p) / 10_000, (act_ap * p) / 10_000)
                    }
                    DefenseOperationalState::Damaged => {
                        ((dmg_db * p) / 10_000, (dmg_ap * p) / 10_000)
                    }
                    _ => (0, 0),
                };
                def_bonus_bp += i128::from(db);
                ap_bonus_bp += i128::from(ap);
                badges.push(EffectiveDefenseBadge {
                    kind: InternalDefenseKind::RailServoSentry,
                    state: st,
                    hp_pct: (turret_hp / 100).min(100) as u8,
                    defense_bonus_bp: db,
                    antipersonnel_bonus_bp: ap,
                });
            }
            HullArchitectureStyle::InversewakeRift => {
                hazard_loss_bp = luts.rule_i64(
                    "/boarding_defenses/boarding_rules/hazards/inversewake_entropy_bp",
                    650,
                ) as u32;
                hazard_label_zh = lut_str(
                    luts,
                    "/boarding_defenses/boarding_rules/hazards/inversewake_label_zh",
                    "亚空间熵蚀场",
                );
                let dmg_hp = luts.rule_i64(
                    "/boarding_defenses/internal_defenses/wailing_bone_ward/damaged_hp_bp",
                    5_000,
                ) as u16;
                let act_db = luts.rule_i64(
                    "/boarding_defenses/internal_defenses/wailing_bone_ward/active_def_bp",
                    1_800,
                ) as u32;
                let dmg_db = luts.rule_i64(
                    "/boarding_defenses/internal_defenses/wailing_bone_ward/damaged_def_bp",
                    850,
                ) as u32;
                let act_ap = luts.rule_i64(
                    "/boarding_defenses/internal_defenses/wailing_bone_ward/active_ap_bp",
                    1_400,
                ) as u32;
                let dmg_ap = luts.rule_i64(
                    "/boarding_defenses/internal_defenses/wailing_bone_ward/damaged_ap_bp",
                    650,
                ) as u32;

                let st = if turret_hp == 0 {
                    DefenseOperationalState::Destroyed
                } else if seized {
                    DefenseOperationalState::Unpowered
                } else if turret_hp < dmg_hp {
                    DefenseOperationalState::Damaged
                } else {
                    DefenseOperationalState::Active
                };
                let (db, ap) = match st {
                    DefenseOperationalState::Active => (act_db, act_ap),
                    DefenseOperationalState::Damaged => (dmg_db, dmg_ap),
                    _ => (0, 0),
                };
                def_bonus_bp += i128::from(db);
                ap_bonus_bp += i128::from(ap);
                badges.push(EffectiveDefenseBadge {
                    kind: InternalDefenseKind::WailingBoneWard,
                    state: st,
                    hp_pct: (turret_hp / 100).min(100) as u8,
                    defense_bonus_bp: db,
                    antipersonnel_bonus_bp: ap,
                });
            }
            HullArchitectureStyle::VoidOrganism => {
                let default_imm = luts.rule_i64(
                    "/boarding_defenses/boarding_rules/hazards/swarm_default_immune_bp",
                    1_500,
                ) as u32;
                let imm = alien_snap
                    .map(|s| u32::from(s.immune_escalation_bp))
                    .unwrap_or(default_imm);
                let organ_acid = matches!(
                    ak,
                    Some(AlienCellKind::SwarmDigestiveCavity | AlienCellKind::SwarmAcidSac)
                );
                hazard_loss_bp = if organ_acid {
                    let b = luts.rule_i64(
                        "/boarding_defenses/boarding_rules/hazards/swarm_organ_acid_base_bp",
                        500,
                    ) as u32;
                    let im = luts.rule_i64(
                        "/boarding_defenses/boarding_rules/hazards/swarm_organ_acid_immune_bp",
                        1_100,
                    ) as u32;
                    b + (im * imm) / 10_000
                } else {
                    let b = luts.rule_i64(
                        "/boarding_defenses/boarding_rules/hazards/swarm_cavity_base_bp",
                        250,
                    ) as u32;
                    let im = luts.rule_i64(
                        "/boarding_defenses/boarding_rules/hazards/swarm_cavity_immune_bp",
                        650,
                    ) as u32;
                    b + (im * imm) / 10_000
                };
                hazard_label_zh = if organ_acid {
                    lut_str(
                        luts,
                        "/boarding_defenses/boarding_rules/hazards/swarm_organ_acid_label_zh",
                        "强酸胃液/免疫炎蚀",
                    )
                } else {
                    lut_str(
                        luts,
                        "/boarding_defenses/boarding_rules/hazards/swarm_cavity_label_zh",
                        "活体体腔免疫应答",
                    )
                };

                if matches!(
                    ak,
                    Some(
                        AlienCellKind::SwarmChitinWall
                            | AlienCellKind::SwarmImmuneNode
                            | AlienCellKind::SwarmSynapticNucleus
                    )
                ) && !seized
                {
                    let base_db = luts.rule_i64(
                        "/boarding_defenses/internal_defenses/muscular_sphincter_valve/base_def_bp",
                        1_400,
                    ) as u32;
                    let imm_db = luts.rule_i64(
                        "/boarding_defenses/internal_defenses/muscular_sphincter_valve/immune_scale_def_bp",
                        1_200,
                    ) as u32;
                    let act_adv = i128::from(luts.rule_i64(
                        "/boarding_defenses/internal_defenses/muscular_sphincter_valve/active_advance_rate_bp",
                        7_500,
                    ));
                    let db = base_db + (imm_db * imm) / 10_000;
                    def_bonus_bp += i128::from(db);
                    advance_rate_bp = act_adv;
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
                    Some(
                        AlienCellKind::SwarmAcidSac
                            | AlienCellKind::SwarmImmuneNode
                            | AlienCellKind::SwarmBioPlasmaHeart
                    )
                ) {
                    let dmg_hp = luts.rule_i64(
                        "/boarding_defenses/internal_defenses/acid_spore_polyp/damaged_hp_bp",
                        5_000,
                    ) as u16;
                    let act_b_db = luts.rule_i64(
                        "/boarding_defenses/internal_defenses/acid_spore_polyp/active_base_def_bp",
                        1_200,
                    ) as u32;
                    let act_im_db = luts.rule_i64(
                        "/boarding_defenses/internal_defenses/acid_spore_polyp/active_immune_def_bp",
                        1_000,
                    ) as u32;
                    let act_b_ap = luts.rule_i64(
                        "/boarding_defenses/internal_defenses/acid_spore_polyp/active_base_ap_bp",
                        1_600,
                    ) as u32;
                    let act_im_ap = luts.rule_i64(
                        "/boarding_defenses/internal_defenses/acid_spore_polyp/active_immune_ap_bp",
                        1_200,
                    ) as u32;
                    let dmg_db = luts.rule_i64(
                        "/boarding_defenses/internal_defenses/acid_spore_polyp/damaged_def_bp",
                        600,
                    ) as u32;
                    let dmg_ap = luts.rule_i64(
                        "/boarding_defenses/internal_defenses/acid_spore_polyp/damaged_ap_bp",
                        800,
                    ) as u32;

                    let st = if turret_hp == 0 {
                        DefenseOperationalState::Destroyed
                    } else if seized {
                        DefenseOperationalState::Unpowered
                    } else if turret_hp < dmg_hp {
                        DefenseOperationalState::Damaged
                    } else {
                        DefenseOperationalState::Active
                    };
                    let (db, ap) = match st {
                        DefenseOperationalState::Active => (
                            act_b_db + (act_im_db * imm) / 10_000,
                            act_b_ap + (act_im_ap * imm) / 10_000,
                        ),
                        DefenseOperationalState::Damaged => (dmg_db, dmg_ap),
                        _ => (0, 0),
                    };
                    def_bonus_bp += i128::from(db);
                    ap_bonus_bp += i128::from(ap);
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

        let max_def_mult = i128::from(luts.rule_i64(
            "/boarding_defenses/boarding_rules/alien_caps/max_defender_mult_bp",
            19_000,
        ));
        let max_ap = i128::from(luts.rule_i64(
            "/boarding_defenses/boarding_rules/alien_caps/max_antipersonnel_bp",
            4_500,
        ));
        let min_adv = i128::from(luts.rule_i64(
            "/boarding_defenses/boarding_rules/alien_caps/min_advance_rate_bp",
            4_500,
        ));
        let max_adv = i128::from(luts.rule_i64(
            "/boarding_defenses/boarding_rules/alien_caps/max_advance_rate_bp",
            14_500,
        ));

        return CellEffectiveDefense {
            badges,
            defender_mult_bp: (10_000 + def_bonus_bp).min(max_def_mult),
            antipersonnel_bp: ap_bonus_bp.min(max_ap),
            advance_rate_bp: advance_rate_bp.clamp(min_adv, max_adv),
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

    // 1. BlastBulkheadDoor
    let has_heavy_door = (graph.honeycomb_mask & bit) != 0
        || (graph.citadel_mask & bit) != 0
        || (graph.enclosed_core_mask & bit) != 0
        || (sealed_mask & bit) != 0;
    if has_heavy_door {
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
        let dmg_hp = luts.rule_i64(
            "/boarding_defenses/internal_defenses/blast_door/damaged_hp_bp",
            5_000,
        ) as u16;
        let act_db = luts.rule_i64(
            "/boarding_defenses/internal_defenses/blast_door/active_def_bp",
            1_800,
        ) as u32;
        let dmg_db = luts.rule_i64(
            "/boarding_defenses/internal_defenses/blast_door/damaged_def_bp",
            800,
        ) as u32;
        let sealed_extra_cfg = luts.rule_i64(
            "/boarding_defenses/internal_defenses/blast_door/sealed_extra_def_bp",
            2_200,
        ) as u32;
        let unsealed_adv = i128::from(luts.rule_i64(
            "/boarding_defenses/internal_defenses/blast_door/unsealed_advance_rate_bp",
            8_200,
        ));
        let sealed_adv = i128::from(luts.rule_i64(
            "/boarding_defenses/internal_defenses/blast_door/sealed_advance_rate_bp",
            6_000,
        ));

        let state = if min_door_hp == 0 {
            DefenseOperationalState::Destroyed
        } else if min_door_hp < dmg_hp {
            DefenseOperationalState::Damaged
        } else {
            DefenseOperationalState::Active
        };
        let sealed_extra: u32 = if (sealed_mask & bit) != 0 {
            sealed_extra_cfg
        } else {
            0
        };
        let bonus = match state {
            DefenseOperationalState::Active => act_db + sealed_extra,
            DefenseOperationalState::Damaged => dmg_db + sealed_extra / 2,
            _ => 0,
        };
        if matches!(state, DefenseOperationalState::Active) {
            advance_rate_bp =
                (advance_rate_bp * if sealed_extra > 0 { sealed_adv } else { unsealed_adv })
                    / 10_000;
        }
        def_bonus_bp += i128::from(bonus);
        badges.push(EffectiveDefenseBadge {
            kind: InternalDefenseKind::BlastBulkheadDoor,
            state,
            hp_pct: (min_door_hp / 100).min(100) as u8,
            defense_bonus_bp: bonus,
            antipersonnel_bonus_bp: 0,
        });
    }

    // 2. AutoSentryTurret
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
        let dmg_hp = luts.rule_i64(
            "/boarding_defenses/internal_defenses/auto_turret/damaged_hp_bp",
            5_000,
        ) as u16;
        let act_db = luts.rule_i64(
            "/boarding_defenses/internal_defenses/auto_turret/active_def_bp",
            1_400,
        ) as u32;
        let dmg_db = luts.rule_i64(
            "/boarding_defenses/internal_defenses/auto_turret/damaged_def_bp",
            650,
        ) as u32;
        let act_ap = luts.rule_i64(
            "/boarding_defenses/internal_defenses/auto_turret/active_ap_bp",
            1_200,
        ) as u32;
        let dmg_ap = luts.rule_i64(
            "/boarding_defenses/internal_defenses/auto_turret/damaged_ap_bp",
            550,
        ) as u32;

        let state = if hp == 0 {
            DefenseOperationalState::Destroyed
        } else if !is_powered || is_vented_disabled || (seized_mask & bit) != 0 {
            DefenseOperationalState::Unpowered
        } else if hp < dmg_hp {
            DefenseOperationalState::Damaged
        } else {
            DefenseOperationalState::Active
        };
        let (db, ap) = match state {
            DefenseOperationalState::Active => (act_db, act_ap),
            DefenseOperationalState::Damaged => (dmg_db, dmg_ap),
            _ => (0, 0),
        };
        def_bonus_bp += i128::from(db);
        ap_bonus_bp += i128::from(ap);
        badges.push(EffectiveDefenseBadge {
            kind: InternalDefenseKind::AutoSentryTurret,
            state,
            hp_pct: (hp / 100).min(100) as u8,
            defense_bonus_bp: db,
            antipersonnel_bonus_bp: ap,
        });
    }

    // 3. HeavyCorridorCannon
    let has_heavy_cannon = (graph.barracks_mask & bit) != 0 || (graph.citadel_mask & bit) != 0;
    if has_heavy_cannon {
        let hp = defense_state
            .heavy_cannon_hp_bp
            .get(&cell)
            .copied()
            .unwrap_or(cell_hp_bp.min(10_000));
        let dmg_hp = luts.rule_i64(
            "/boarding_defenses/internal_defenses/heavy_cannon/damaged_hp_bp",
            5_000,
        ) as u16;
        let act_db = luts.rule_i64(
            "/boarding_defenses/internal_defenses/heavy_cannon/active_def_bp",
            2_200,
        ) as u32;
        let dmg_db = luts.rule_i64(
            "/boarding_defenses/internal_defenses/heavy_cannon/damaged_def_bp",
            1_000,
        ) as u32;
        let act_ap = luts.rule_i64(
            "/boarding_defenses/internal_defenses/heavy_cannon/active_ap_bp",
            2_400,
        ) as u32;
        let dmg_ap = luts.rule_i64(
            "/boarding_defenses/internal_defenses/heavy_cannon/damaged_ap_bp",
            1_100,
        ) as u32;

        let state = if hp == 0 {
            DefenseOperationalState::Destroyed
        } else if is_vented_disabled {
            DefenseOperationalState::Unpowered
        } else if hp < dmg_hp {
            DefenseOperationalState::Damaged
        } else {
            DefenseOperationalState::Active
        };
        let (db, ap) = match state {
            DefenseOperationalState::Active => (act_db, act_ap),
            DefenseOperationalState::Damaged => (dmg_db, dmg_ap),
            _ => (0, 0),
        };
        def_bonus_bp += i128::from(db);
        ap_bonus_bp += i128::from(ap);
        badges.push(EffectiveDefenseBadge {
            kind: InternalDefenseKind::HeavyCorridorCannon,
            state,
            hp_pct: (hp / 100).min(100) as u8,
            defense_bonus_bp: db,
            antipersonnel_bonus_bp: ap,
        });
    }

    // 4. VentValve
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

    let max_def_mult = i128::from(luts.rule_i64(
        "/boarding_defenses/boarding_rules/imperial_caps/max_defender_mult_bp",
        18_500,
    ));
    let max_ap = i128::from(luts.rule_i64(
        "/boarding_defenses/boarding_rules/imperial_caps/max_antipersonnel_bp",
        4_000,
    ));
    let min_adv = i128::from(luts.rule_i64(
        "/boarding_defenses/boarding_rules/imperial_caps/min_advance_rate_bp",
        4_500,
    ));
    let max_adv = i128::from(luts.rule_i64(
        "/boarding_defenses/boarding_rules/imperial_caps/max_advance_rate_bp",
        12_000,
    ));

    CellEffectiveDefense {
        badges,
        defender_mult_bp: (10_000 + def_bonus_bp).min(max_def_mult),
        antipersonnel_bp: ap_bonus_bp.min(max_ap),
        advance_rate_bp: advance_rate_bp.clamp(min_adv, max_adv),
        can_vent,
        hazard_loss_bp: 0,
        hazard_label_zh: Cow::Borrowed(""),
    }
}
