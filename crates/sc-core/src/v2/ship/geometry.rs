//! Deterministic 3D Multi-Deck Geometry, Vacuum-Exposed `FaceId` Derivation,
//! `blocked_edges` / `extra_edges` / `forced_enclosed_core_cells` Moddable Topology Operators,
//! Legacy ID Preservation, Symmetry Mirror Lookup, Normalized SVG Blueprint Coordinates,
//! and Data+Lua Placement Rule Validation (`data/v2/shipbuilding/hull_topologies.json` +
//! `scripts/v2/shipbuilding/hull_topology_rules.lua`).

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use sc_v2_data::types::{CompiledV2Data, HullChassisTopologyDef};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::v2::ship::layout::{
    CellId, DeckLayout, Dir6, ExternalMountKind, FaceId, FixedCompartment, SpaceBayShell,
    SurfaceMountKind,
};
use crate::v2::ship_blocks::BlockChassisTier;

/// Authoritative 3D deck metadata for one vertical deck level.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeckLevelDef {
    pub deck_index: u8,
    pub z: i8,
    pub code: String,
    pub label_zh: String,
    pub has_dorsal_exposure: bool,
    pub has_ventral_exposure: bool,
    pub is_core_deck: bool,
    pub backdrop_asset: String,
}

/// Authoritative 3D coordinate + exposure + normalized SVG layout for a single atomic cell (`CellId = u8`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeckCellDef {
    pub cell_id: CellId,
    pub row: u8,
    pub col: u8,
    pub z: i8,
    pub deck_index: u8,
    pub label_zh: String,
    pub is_spine: bool,
    pub is_bow_row: bool,
    pub is_stern_row: bool,
    /// True when `exposed_dirs` is empty (6-sided enclosed core cell: FORBIDS all Surface & External mounts!).
    pub is_enclosed_core: bool,
    pub exposed_dirs: Vec<Dir6>,
    /// Mirror cell across port/starboard axis (`col -> cols - 1 - col`, same `row` & `z`).
    pub mirror_cell_id: CellId,
    /// Normalized SVG coordinates inside canonical `viewBox` (zero JS geometry math!).
    pub svg_x: u16,
    pub svg_y: u16,
    pub svg_w: u16,
    pub svg_h: u16,
}

/// Single-source geometry canvas transmitted to Web UI & CLI (derived from `hull_topologies.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeckGeometryCanvas {
    pub chassis: BlockChassisTier,
    pub rows: u8,
    pub cols: u8,
    pub deck_count: u8,
    pub cell_count: u8,
    pub exposed_face_count: u16,
    pub enclosed_core_count: u8,
    pub viewbox_w: u16,
    pub viewbox_h: u16,
    pub backdrop_asset: String,
    pub decks: Vec<DeckLevelDef>,
    pub cells: Vec<DeckCellDef>,
}

#[inline]
pub fn chassis_topology_def<'a>(
    data: &'a CompiledV2Data,
    chassis: BlockChassisTier,
) -> &'a HullChassisTopologyDef {
    data.hull_topologies
        .chassis
        .get(chassis.as_str())
        .expect("hull_topologies.json must define all 4 chassis tiers")
}

/// Return ordered deck `z` coordinates from top (dorsal) to bottom (ventral) from `data`.
pub fn chassis_deck_zs_with_data<'a>(
    data: &'a CompiledV2Data,
    chassis: BlockChassisTier,
) -> &'a [i8] {
    chassis_topology_def(data, chassis).deck_zs.as_slice()
}

pub fn chassis_deck_zs(chassis: BlockChassisTier) -> &'static [i8] {
    chassis_deck_zs_with_data(CompiledV2Data::official_base_static(), chassis)
}

pub fn chassis_deck_count_with_data(data: &CompiledV2Data, chassis: BlockChassisTier) -> u8 {
    chassis_deck_zs_with_data(data, chassis).len() as u8
}

pub fn chassis_deck_count(chassis: BlockChassisTier) -> u8 {
    chassis_deck_count_with_data(CompiledV2Data::official_base_static(), chassis)
}

pub fn chassis_total_cells_with_data(data: &CompiledV2Data, chassis: BlockChassisTier) -> u8 {
    let topo = chassis_topology_def(data, chassis);
    topo.rows * topo.cols * (topo.deck_zs.len() as u8)
}

pub fn chassis_total_cells(chassis: BlockChassisTier) -> u8 {
    chassis_total_cells_with_data(CompiledV2Data::official_base_static(), chassis)
}

pub fn chassis_backdrop_asset_with_data<'a>(
    data: &'a CompiledV2Data,
    chassis: BlockChassisTier,
) -> &'a str {
    chassis_topology_def(data, chassis).backdrop_asset.as_str()
}

pub fn chassis_backdrop_asset(chassis: BlockChassisTier) -> &'static str {
    chassis_backdrop_asset_with_data(CompiledV2Data::official_base_static(), chassis)
}

pub fn recalibrated_habitat_persons_per_cell_with_data(
    data: &CompiledV2Data,
    chassis: BlockChassisTier,
) -> i64 {
    chassis_topology_def(data, chassis).habitat_persons_per_cell
}

pub fn recalibrated_habitat_persons_per_cell(chassis: BlockChassisTier) -> i64 {
    recalibrated_habitat_persons_per_cell_with_data(
        CompiledV2Data::official_base_static(),
        chassis,
    )
}

pub fn recalibrated_marine_persons_per_cell_with_data(
    data: &CompiledV2Data,
    chassis: BlockChassisTier,
) -> i64 {
    chassis_topology_def(data, chassis).marine_persons_per_cell
}

pub fn recalibrated_marine_persons_per_cell(chassis: BlockChassisTier) -> i64 {
    recalibrated_marine_persons_per_cell_with_data(CompiledV2Data::official_base_static(), chassis)
}

pub fn recalibrated_watch_crew_per_cell_with_data(
    data: &CompiledV2Data,
    chassis: BlockChassisTier,
) -> i64 {
    chassis_topology_def(data, chassis).watch_crew_per_cell
}

pub fn recalibrated_watch_crew_per_cell(chassis: BlockChassisTier) -> i64 {
    recalibrated_watch_crew_per_cell_with_data(CompiledV2Data::official_base_static(), chassis)
}

pub fn mass_unit_to_kg_with_data(data: &CompiledV2Data, chassis: BlockChassisTier) -> i128 {
    chassis_topology_def(data, chassis).mass_unit_to_kg
}

pub fn mass_unit_to_kg(chassis: BlockChassisTier) -> i128 {
    mass_unit_to_kg_with_data(CompiledV2Data::official_base_static(), chassis)
}

pub fn deck_scale_divisor_bp_with_data(data: &CompiledV2Data, chassis: BlockChassisTier) -> i128 {
    chassis_topology_def(data, chassis).deck_scale_divisor_bp
}

pub fn deck_scale_divisor_bp(chassis: BlockChassisTier) -> i128 {
    deck_scale_divisor_bp_with_data(CompiledV2Data::official_base_static(), chassis)
}

pub fn fusion_scale_bp_with_data(data: &CompiledV2Data, chassis: BlockChassisTier) -> i128 {
    chassis_topology_def(data, chassis).fusion_scale_bp
}

/// Cached per-`(bundle_hash, BlockChassisTier)` 3D geometry canvas, coordinate maps, and v1/v2 edges.
#[derive(Debug, Clone)]
pub(crate) struct CachedChassisGeometry {
    pub canvas: DeckGeometryCanvas,
    pub coord_to_id: BTreeMap<(u8, u8, i8), CellId>,
    pub id_to_coord: BTreeMap<CellId, (u8, u8, i8)>,
    pub edges_v2: Vec<(CellId, CellId, bool)>,
    pub edges_v1: Vec<(CellId, CellId, bool)>,
}

#[inline]
fn chassis_cache_index(chassis: BlockChassisTier) -> usize {
    match chassis {
        BlockChassisTier::Small => 0,
        BlockChassisTier::Medium => 1,
        BlockChassisTier::Capital => 2,
        BlockChassisTier::Titan => 3,
    }
}

thread_local! {
    /// Deterministic per-thread 3D chassis geometry cache keyed by `data.bundle_hash` (max 4 bundles).
    static CHASSIS_GEOMETRY_CACHE: RefCell<
        BTreeMap<String, [Option<Arc<CachedChassisGeometry>>; 4]>,
    > = const { RefCell::new(BTreeMap::new()) };
}

fn build_coord_id_maps_uncached(
    data: &CompiledV2Data,
    chassis: BlockChassisTier,
) -> (BTreeMap<(u8, u8, i8), CellId>, BTreeMap<CellId, (u8, u8, i8)>) {
    let topo = chassis_topology_def(data, chassis);
    let rows = topo.rows;
    let cols = topo.cols;
    let zs = topo.deck_zs.as_slice();

    let mut coord_to_id: BTreeMap<(u8, u8, i8), CellId> = BTreeMap::new();
    let mut id_to_coord: BTreeMap<CellId, (u8, u8, i8)> = BTreeMap::new();
    let mut used_ids: BTreeSet<CellId> = BTreeSet::new();

    // 1. Preserve legacy z=0 numbering verbatim: 0..(rows*cols) if z=0 exists in deck_zs
    if zs.contains(&0) {
        for r in 0..rows {
            for c in 0..cols {
                let cid = r * cols + c;
                coord_to_id.insert((r, c, 0), cid);
                id_to_coord.insert(cid, (r, c, 0));
                used_ids.insert(cid);
            }
        }
    }

    // 2. Preserve legacy Titan DeepCore cell coordinate if present in deck_zs
    if chassis == BlockChassisTier::Titan {
        let dc_id = data.u16_at("/shipbuilding/hull_topologies/legacy_titan/deep_core_cell_id", 15) as u8;
        let dc_r = data.u16_at("/shipbuilding/hull_topologies/legacy_titan/deep_core_row", 2) as u8;
        let dc_c = data.u16_at("/shipbuilding/hull_topologies/legacy_titan/deep_core_col", 1) as u8;
        let dc_z = data.i64_at("/shipbuilding/hull_topologies/legacy_titan/deep_core_z", -1) as i8;
        if dc_r < rows && dc_c < cols && zs.contains(&dc_z) {
            coord_to_id.insert((dc_r, dc_c, dc_z), dc_id);
            id_to_coord.insert(dc_id, (dc_r, dc_c, dc_z));
            used_ids.insert(dc_id);
        }
    }

    // 3. Assign remaining decks deterministically in `(z order, row asc, col asc)` skipping used IDs
    let mut next_id: u8 = 0;
    for &z in zs {
        for r in 0..rows {
            for c in 0..cols {
                if coord_to_id.contains_key(&(r, c, z)) {
                    continue;
                }
                while used_ids.contains(&next_id) {
                    next_id += 1;
                }
                coord_to_id.insert((r, c, z), next_id);
                id_to_coord.insert(next_id, (r, c, z));
                used_ids.insert(next_id);
                next_id += 1;
            }
        }
    }

    (coord_to_id, id_to_coord)
}

fn build_deck_geometry_uncached(
    data: &CompiledV2Data,
    chassis: BlockChassisTier,
    coord_to_id: &BTreeMap<(u8, u8, i8), CellId>,
    id_to_coord: &BTreeMap<CellId, (u8, u8, i8)>,
) -> DeckGeometryCanvas {
    let topo = chassis_topology_def(data, chassis);
    let rows = topo.rows.max(1);
    let cols = topo.cols.max(1);
    let zs = topo.deck_zs.as_slice();
    let max_z = *zs.first().unwrap_or(&0);
    let min_z = *zs.last().unwrap_or(&0);
    let backdrop = topo.backdrop_asset.clone();
    let forced_cores: BTreeSet<CellId> = topo.forced_enclosed_core_cells.iter().copied().collect();

    let decks: Vec<DeckLevelDef> = zs
        .iter()
        .enumerate()
        .map(|(idx, &z)| {
            let has_dorsal = z == max_z;
            let has_ventral = z == min_z;
            let is_core = !has_dorsal && !has_ventral;
            let code = if z > 0 {
                format!("D+{z}")
            } else {
                format!("D{z}")
            };
            let z_key = z.to_string();
            let label_zh = topo
                .deck_labels_zh
                .get(&z_key)
                .cloned()
                .unwrap_or_else(|| format!("甲板层 {code}"));
            DeckLevelDef {
                deck_index: idx as u8,
                z,
                code,
                label_zh,
                has_dorsal_exposure: has_dorsal,
                has_ventral_exposure: has_ventral,
                is_core_deck: is_core,
                backdrop_asset: backdrop.clone(),
            }
        })
        .collect();

    let viewbox_w = data.u16_at("/shipbuilding/hull_topologies/svg_canvas/viewbox_w", 600);
    let viewbox_h = data.u16_at("/shipbuilding/hull_topologies/svg_canvas/viewbox_h", 800);
    let grid_left = data.u16_at("/shipbuilding/hull_topologies/svg_canvas/grid_left", 114);
    let grid_w = data.u16_at("/shipbuilding/hull_topologies/svg_canvas/grid_w", 372);
    let cell_gap = data.u16_at("/shipbuilding/hull_topologies/svg_canvas/cell_gap", 10);
    let cols_u16 = u16::from(cols);
    let rows_u16 = u16::from(rows);
    let cell_w = grid_w.saturating_sub(cell_gap * cols_u16.saturating_sub(1)) / cols_u16.max(1);

    let default_top = data.u16_at(
        "/shipbuilding/hull_topologies/svg_canvas/grid_top_by_rows/default",
        104,
    );
    let grid_top = data.u16_at(
        &format!("/shipbuilding/hull_topologies/svg_canvas/grid_top_by_rows/{rows}"),
        default_top,
    );
    let default_gh = data.u16_at(
        "/shipbuilding/hull_topologies/svg_canvas/grid_h_by_rows/default",
        592,
    );
    let grid_h = data.u16_at(
        &format!("/shipbuilding/hull_topologies/svg_canvas/grid_h_by_rows/{rows}"),
        default_gh,
    );
    let cell_h = grid_h.saturating_sub(cell_gap * rows_u16.saturating_sub(1)) / rows_u16.max(1);

    let col_labels: Vec<&str> = data
        .section("/shipbuilding/hull_topologies/svg_canvas/col_labels_zh")
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().filter_map(|x| x.as_str()).collect())
        .unwrap_or_default();
    let bow_lbl = data.str_at("/shipbuilding/hull_topologies/svg_canvas/bow_label_zh", "舰首");
    let stern_lbl = data.str_at("/shipbuilding/hull_topologies/svg_canvas/stern_label_zh", "舰尾");
    let mid_prefix = data.str_at("/shipbuilding/hull_topologies/svg_canvas/mid_prefix_zh", "中段");
    let spine_col = cols / 2;

    let mut cells = Vec::with_capacity(id_to_coord.len());
    let mut exposed_face_count: u16 = 0;
    let mut enclosed_core_count: u8 = 0;

    for (&cid, &(r, c, z)) in id_to_coord {
        let deck_index = zs.iter().position(|&dz| dz == z).unwrap_or(0) as u8;
        let mut exposed_dirs = Vec::new();
        if !forced_cores.contains(&cid) {
            for d in Dir6::ALL {
                let (dx, dy, dz) = d.delta();
                let nr = i16::from(r) + i16::from(dx);
                let nc = i16::from(c) + i16::from(dy);
                let nz = i16::from(z) + i16::from(dz);
                let has_neighbor = nr >= 0
                    && nc >= 0
                    && nr < i16::from(rows)
                    && nc < i16::from(cols)
                    && coord_to_id.contains_key(&(nr as u8, nc as u8, nz as i8));
                if !has_neighbor {
                    exposed_dirs.push(d);
                }
            }
        }
        let is_enclosed_core = exposed_dirs.is_empty();
        if is_enclosed_core {
            enclosed_core_count += 1;
        }
        exposed_face_count += exposed_dirs.len() as u16;

        let mirror_col = (cols - 1).saturating_sub(c);
        let mirror_cell_id = *coord_to_id.get(&(r, mirror_col, z)).unwrap_or(&cid);

        let col_lbl = col_labels
            .get(c as usize)
            .copied()
            .unwrap_or_else(|| col_labels.last().copied().unwrap_or(""));
        let row_lbl = if r == 0 {
            bow_lbl.to_string()
        } else if r + 1 == rows {
            stern_lbl.to_string()
        } else {
            format!("{mid_prefix}{r}")
        };
        let deck_tag = if z > 0 {
            format!("D+{z}")
        } else {
            format!("D{z}")
        };
        let svg_x = grid_left + u16::from(c) * (cell_w + cell_gap);
        let svg_y = grid_top + u16::from(r) * (cell_h + cell_gap);

        cells.push(DeckCellDef {
            cell_id: cid,
            row: r,
            col: c,
            z,
            deck_index,
            label_zh: format!("{deck_tag}·{row_lbl}{col_lbl} (#{cid})"),
            is_spine: c == spine_col,
            is_bow_row: r == 0,
            is_stern_row: r + 1 == rows,
            is_enclosed_core,
            exposed_dirs,
            mirror_cell_id,
            svg_x,
            svg_y,
            svg_w: cell_w,
            svg_h: cell_h,
        });
    }

    DeckGeometryCanvas {
        chassis,
        rows,
        cols,
        deck_count: zs.len() as u8,
        cell_count: cells.len() as u8,
        exposed_face_count,
        enclosed_core_count,
        viewbox_w,
        viewbox_h,
        backdrop_asset: backdrop,
        decks,
        cells,
    }
}

fn build_3d_structural_edges_uncached(
    data: &CompiledV2Data,
    chassis: BlockChassisTier,
    legacy_topology_v1: bool,
    coord_to_id: &BTreeMap<(u8, u8, i8), CellId>,
    id_to_coord: &BTreeMap<CellId, (u8, u8, i8)>,
) -> Vec<(CellId, CellId, bool)> {
    let topo = chassis_topology_def(data, chassis);
    let mut edges: BTreeMap<(CellId, CellId), bool> = BTreeMap::new();

    for (&cid, &(r, c, z)) in id_to_coord {
        for d in [Dir6::Aft, Dir6::Starboard, Dir6::Dorsal] {
            let (dx, dy, dz) = d.delta();
            let nr = i16::from(r) + i16::from(dx);
            let nc = i16::from(c) + i16::from(dy);
            let nz = i16::from(z) + i16::from(dz);
            if nr >= 0 && nc >= 0 {
                if let Some(&nb) = coord_to_id.get(&(nr as u8, nc as u8, nz as i8)) {
                    let (u, v) = if cid < nb { (cid, nb) } else { (nb, cid) };
                    edges.insert((u, v), dz != 0);
                }
            }
        }
    }

    if legacy_topology_v1 && chassis == BlockChassisTier::Titan {
        let dc_id = data.u16_at(
            "/shipbuilding/hull_topologies/legacy_titan/deep_core_cell_id",
            15,
        ) as u8;
        if let Some(arr) = data
            .section("/shipbuilding/hull_topologies/legacy_titan/bracing_neighbors")
            .and_then(|v| v.as_array())
        {
            for item in arr {
                if let Some(nb_i) = item.as_i64() {
                    let nb = nb_i as u8;
                    if nb != dc_id && id_to_coord.contains_key(&nb) && id_to_coord.contains_key(&dc_id)
                    {
                        let (u, v) = if nb < dc_id {
                            (nb, dc_id)
                        } else {
                            (dc_id, nb)
                        };
                        edges.insert((u, v), true);
                    }
                }
            }
        }
    } else if !legacy_topology_v1 {
        for &[a, b] in &topo.blocked_edges {
            if a != b {
                let pair = if a < b { (a, b) } else { (b, a) };
                edges.remove(&pair);
            }
        }
        for &[a, b] in &topo.extra_edges {
            if a != b {
                if let (Some(&(_, _, za)), Some(&(_, _, zb))) =
                    (id_to_coord.get(&a), id_to_coord.get(&b))
                {
                    let pair = if a < b { (a, b) } else { (b, a) };
                    edges.insert(pair, za != zb);
                }
            }
        }
    }

    edges.into_iter().map(|((u, v), cross)| (u, v, cross)).collect()
}

fn build_cached_chassis_geometry_uncached(
    data: &CompiledV2Data,
    chassis: BlockChassisTier,
) -> CachedChassisGeometry {
    let (coord_to_id, id_to_coord) = build_coord_id_maps_uncached(data, chassis);
    let canvas = build_deck_geometry_uncached(data, chassis, &coord_to_id, &id_to_coord);
    let edges_v2 =
        build_3d_structural_edges_uncached(data, chassis, false, &coord_to_id, &id_to_coord);
    let edges_v1 =
        build_3d_structural_edges_uncached(data, chassis, true, &coord_to_id, &id_to_coord);
    CachedChassisGeometry {
        canvas,
        coord_to_id,
        id_to_coord,
        edges_v2,
        edges_v1,
    }
}

/// Return cached `Arc<CachedChassisGeometry>` for `(data.bundle_hash, chassis)` with zero per-call JSON/format overhead.
pub(crate) fn cached_chassis_geometry_with_data(
    data: &CompiledV2Data,
    chassis: BlockChassisTier,
) -> Arc<CachedChassisGeometry> {
    if data.bundle_hash.is_empty() {
        return Arc::new(build_cached_chassis_geometry_uncached(data, chassis));
    }
    let idx = chassis_cache_index(chassis);
    if let Some(hit) = CHASSIS_GEOMETRY_CACHE.with(|cell| {
        cell.borrow()
            .get(data.bundle_hash.as_str())
            .and_then(|slots| slots[idx].as_ref())
            .map(Arc::clone)
    }) {
        return hit;
    }
    let built = Arc::new(build_cached_chassis_geometry_uncached(data, chassis));
    CHASSIS_GEOMETRY_CACHE.with(|cell| {
        let mut cache = cell.borrow_mut();
        if !cache.contains_key(data.bundle_hash.as_str()) {
            if cache.len() >= 4 {
                if let Some(oldest) = cache.keys().next().cloned() {
                    cache.remove(&oldest);
                }
            }
            cache.insert(data.bundle_hash.clone(), [None, None, None, None]);
        }
        if let Some(slots) = cache.get_mut(data.bundle_hash.as_str()) {
            slots[idx] = Some(Arc::clone(&built));
        }
    });
    built
}

/// Build exact deterministic `(row, col, z) <-> CellId` bijection from `data.hull_topologies`
/// preserving legacy `z=0` IDs and Titan `#15=(2,1,-1)`.
pub fn build_coord_id_maps_with_data(
    data: &CompiledV2Data,
    chassis: BlockChassisTier,
) -> (BTreeMap<(u8, u8, i8), CellId>, BTreeMap<CellId, (u8, u8, i8)>) {
    let cached = cached_chassis_geometry_with_data(data, chassis);
    (cached.coord_to_id.clone(), cached.id_to_coord.clone())
}

pub fn build_coord_id_maps(
    chassis: BlockChassisTier,
) -> (BTreeMap<(u8, u8, i8), CellId>, BTreeMap<CellId, (u8, u8, i8)>) {
    build_coord_id_maps_with_data(CompiledV2Data::official_base_static(), chassis)
}

/// Build the complete canonical single-source `DeckGeometryCanvas` from `data.hull_topologies`,
/// honoring `deck_zs`, `deck_labels_zh`, `backdrop_asset`, and `forced_enclosed_core_cells`!
pub fn build_deck_geometry_with_data(
    data: &CompiledV2Data,
    chassis: BlockChassisTier,
) -> DeckGeometryCanvas {
    cached_chassis_geometry_with_data(data, chassis).canvas.clone()
}

pub fn build_deck_geometry(chassis: BlockChassisTier) -> DeckGeometryCanvas {
    build_deck_geometry_with_data(CompiledV2Data::official_base_static(), chassis)
}

/// Return all valid vacuum-exposed `FaceId`s for a chassis tier.
pub fn exposed_faces_set(geo: &DeckGeometryCanvas) -> BTreeSet<FaceId> {
    let mut set = BTreeSet::new();
    for cell in &geo.cells {
        for &dir in &cell.exposed_dirs {
            set.insert(FaceId {
                cell: cell.cell_id,
                dir,
            });
        }
    }
    set
}

/// Check if a specific `(cell, dir)` is vacuum-exposed (NEVER true for enclosed core cells or internal walls).
pub fn is_face_vacuum_exposed(geo: &DeckGeometryCanvas, face: FaceId) -> bool {
    geo.cells
        .iter()
        .find(|c| c.cell_id == face.cell)
        .is_some_and(|c| !c.is_enclosed_core && c.exposed_dirs.contains(&face.dir))
}

/// Compute the port/starboard symmetric mirror `FaceId` (returns `None` if identical to input).
pub fn mirror_face(geo: &DeckGeometryCanvas, face: FaceId) -> Option<FaceId> {
    let cell = geo.cells.iter().find(|c| c.cell_id == face.cell)?;
    let mirrored = FaceId {
        cell: cell.mirror_cell_id,
        dir: face.dir.mirror_port_starboard(),
    };
    if mirrored == face || !is_face_vacuum_exposed(geo, mirrored) {
        None
    } else {
        Some(mirrored)
    }
}

/// Check whether `(u, v)` is configured as an express cross-deck shaft/tunnel in `topo.extra_edges`.
pub fn is_extra_express_edge(
    data: &CompiledV2Data,
    chassis: BlockChassisTier,
    u: CellId,
    v: CellId,
) -> bool {
    let (lo, hi) = if u < v { (u, v) } else { (v, u) };
    let topo = chassis_topology_def(data, chassis);
    topo.extra_edges.iter().any(|&[a, b]| {
        let (x, y) = if a < b { (a, b) } else { (b, a) };
        x == lo && y == hi
    })
}

/// Return 3D 6-connected undirected neighbor pairs `(u, v)` (`u < v`) + whether the edge crosses decks,
/// applying `blocked_edges` (removing sealed bulkhead pairs) and `extra_edges` (adding express shafts/tunnels)!
pub fn build_3d_structural_edges_with_data(
    data: &CompiledV2Data,
    chassis: BlockChassisTier,
    legacy_topology_v1: bool,
) -> Vec<(CellId, CellId, bool)> {
    let cached = cached_chassis_geometry_with_data(data, chassis);
    if legacy_topology_v1 {
        cached.edges_v1.clone()
    } else {
        cached.edges_v2.clone()
    }
}

pub fn build_3d_structural_edges(
    chassis: BlockChassisTier,
    legacy_topology_v1: bool,
) -> Vec<(CellId, CellId, bool)> {
    build_3d_structural_edges_with_data(
        CompiledV2Data::official_base_static(),
        chassis,
        legacy_topology_v1,
    )
}

/// Expand all atomic `CellId`s covered by each block in a `DeckLayout`, reading span limits from `placement_rules`.
pub fn map_cells_to_blocks_with_data(
    data: &CompiledV2Data,
    geo: &DeckGeometryCanvas,
    layout: &DeckLayout,
) -> Result<BTreeMap<CellId, usize>, Vec<String>> {
    let cached = cached_chassis_geometry_with_data(data, geo.chassis);
    let coord_to_id = &cached.coord_to_id;
    let id_to_coord = &cached.id_to_coord;
    let max_sr = data
        .hull_topologies
        .placement_rules
        .max_block_span_rows
        .max(1);
    let max_sc = data
        .hull_topologies
        .placement_rules
        .max_block_span_cols
        .max(1);
    let mut cell_to_block_idx: BTreeMap<CellId, usize> = BTreeMap::new();
    let mut errs = Vec::new();

    for (idx, blk) in layout.blocks.iter().enumerate() {
        let Some(&(r0, c0, z0)) = id_to_coord.get(&blk.anchor_cell) else {
            errs.push(format!(
                "舱块 #{} 的锚点格 #{} 超出船壳包络",
                blk.block_id, blk.anchor_cell
            ));
            continue;
        };
        let sr = blk.span_rows.max(1);
        let sc = blk.span_cols.max(1);
        if sr > max_sr || sc > max_sc {
            errs.push(format!(
                "舱块 #{} 跨度 ({sr}×{sc}) 超过最大 {max_sr}×{max_sc} 限制",
                blk.block_id
            ));
            continue;
        }
        if (sr > 1 || sc > 1) && !blk.compartment.is_space_bay() {
            errs.push(format!(
                "固定工程舱「{}」(#{}) 仅支持 1×1 单格布置（跨格宏块仅限大舱与蜂窝舱）",
                blk.compartment.label_zh_with_data(data),
                blk.anchor_cell
            ));
            continue;
        }
        for dr in 0..sr {
            for dc in 0..sc {
                let r = r0 + dr;
                let c = c0 + dc;
                let Some(&cid) = coord_to_id.get(&(r, c, z0)) else {
                    errs.push(format!(
                        "舱块 #{} (锚点 #{}, 跨度 {sr}×{sc}) 越出甲板边界",
                        blk.block_id, blk.anchor_cell
                    ));
                    continue;
                };
                if cell_to_block_idx.contains_key(&cid) {
                    errs.push(format!("舱格 #{cid} 存在多个舱块重叠占用"));
                } else {
                    cell_to_block_idx.insert(cid, idx);
                }
            }
        }
    }

    if errs.is_empty() {
        Ok(cell_to_block_idx)
    } else {
        Err(errs)
    }
}

pub fn map_cells_to_blocks(
    geo: &DeckGeometryCanvas,
    layout: &DeckLayout,
) -> Result<BTreeMap<CellId, usize>, Vec<String>> {
    map_cells_to_blocks_with_data(CompiledV2Data::official_base_static(), geo, layout)
}

/// Validate strict 3D topology rules on a `DeckLayout` against `DATA.shipbuilding.hull_topologies.placement_rules`
/// AND `scripts/v2/shipbuilding/hull_topology_rules.lua::validate_custom_deck_constraints`!
pub fn validate_deck_topology_with_data(
    data: &Arc<CompiledV2Data>,
    geo: &DeckGeometryCanvas,
    layout: &DeckLayout,
) -> (BTreeMap<CellId, FixedCompartment>, Vec<String>) {
    let mut errs = Vec::new();
    let cell_to_idx = match map_cells_to_blocks_with_data(data, geo, layout) {
        Ok(m) => m,
        Err(e) => {
            errs.extend(e);
            BTreeMap::new()
        }
    };

    let req_eng_aft = data.bool_at(
        "/shipbuilding/hull_topologies/placement_rules/require_engine_aft_vacuum",
        true,
    );
    let forbid_eng_aft_ext = data.bool_at(
        "/shipbuilding/hull_topologies/placement_rules/forbid_engine_aft_external_mount",
        true,
    );
    let req_spinal_fore = data.bool_at(
        "/shipbuilding/hull_topologies/placement_rules/require_spinal_fore_spine",
        true,
    );
    let req_spinal_back = data.bool_at(
        "/shipbuilding/hull_topologies/placement_rules/require_spinal_backing_non_small",
        true,
    );
    let spin_req_shell = SpaceBayShell::from_key(data.str_at(
        "/shipbuilding/hull_topologies/placement_rules/spin_ring_required_shell",
        "honeycomb_cell_deck",
    ))
    .unwrap_or(SpaceBayShell::HoneycombCellDeck);

    let mut cell_comp: BTreeMap<CellId, FixedCompartment> = BTreeMap::new();
    let mut cell_def_map: BTreeMap<CellId, &DeckCellDef> = BTreeMap::new();
    for c in &geo.cells {
        cell_def_map.insert(c.cell_id, c);
    }

    let mut engine_count = 0usize;
    let mut energy_count = 0usize;
    let mut bridge_count = 0usize;
    let mut service_trunk_count = 0usize;

    for (&cid, &bidx) in &cell_to_idx {
        let comp = layout.blocks[bidx].compartment;
        cell_comp.insert(cid, comp);
        let Some(cdef) = cell_def_map.get(&cid) else {
            continue;
        };
        match comp {
            FixedCompartment::EngineRoom { .. } => {
                engine_count += 1;
                if req_eng_aft && !cdef.exposed_dirs.contains(&Dir6::Aft) {
                    errs.push(format!(
                        "动力室「{}」必须位于舰尾末排以保证喷管朝向真空尾流",
                        cdef.label_zh
                    ));
                }
            }
            FixedCompartment::EnergyPool => {
                energy_count += 1;
            }
            FixedCompartment::CitadelBridge => {
                bridge_count += 1;
            }
            FixedCompartment::ServiceTrunk => {
                service_trunk_count += 1;
            }
            FixedCompartment::SpaceBay {
                shell,
                fitout,
                spin_grav_ring,
            } => {
                if let Some(fo) = fitout {
                    if !shell.compatible_with_fitout_with_data(data, fo) {
                        errs.push(format!(
                            "格 #{} 的内饰「{}」与骨架「{}」不兼容",
                            cid,
                            fo.label_zh_with_data(data),
                            shell.label_zh_with_data(data)
                        ));
                    }
                    if !fo.is_chassis_compatible_with_data(data, geo.chassis) {
                        errs.push(format!(
                            "格 #{} 的内饰「{}」仅适用于大型/泰坦船壳",
                            cid,
                            fo.label_zh_with_data(data)
                        ));
                    }
                }
                if spin_grav_ring && shell != spin_req_shell {
                    errs.push(format!("格 #{cid} 离心重力环仅可安装在多分隔蜂窝格舱上"));
                }
            }
            _ => {}
        }
    }

    let cached_geo = cached_chassis_geometry_with_data(data, geo.chassis);
    let edges: &[(CellId, CellId, bool)] = if layout.legacy_topology_v1 {
        &cached_geo.edges_v1
    } else {
        &cached_geo.edges_v2
    };
    let bridge_adjacent_to_magazine = edges.iter().any(|&(u, v, _)| {
        let cu = cell_comp.get(&u);
        let cv = cell_comp.get(&v);
        (matches!(cu, Some(FixedCompartment::CitadelBridge))
            && matches!(cv, Some(FixedCompartment::OrdnanceMagazine)))
            || (matches!(cv, Some(FixedCompartment::CitadelBridge))
                && matches!(cu, Some(FixedCompartment::OrdnanceMagazine)))
    });

    // Delegate custom deck & minimum-count constraints to `hull_topology_rules.lua`
    let lua_ctx = json!({
        "chassis": geo.chassis.as_str(),
        "legacy_topology_v1": layout.legacy_topology_v1,
        "engine_count": engine_count as i64,
        "energy_count": energy_count as i64,
        "bridge_count": bridge_count as i64,
        "service_trunk_count": service_trunk_count as i64,
        "bridge_adjacent_to_magazine": bridge_adjacent_to_magazine,
    });
    match crate::v2::policy_host::eval_data_lua_policy(
        data,
        "shipbuilding/hull_topology_rules.lua",
        "validate_custom_deck_constraints",
        &lua_ctx,
    ) {
        Ok(res) => {
            if let Some(arr) = res.get("extra_errors").and_then(|v| v.as_array()) {
                for item in arr {
                    if let Some(msg) = item.as_str() {
                        errs.push(msg.to_string());
                    }
                }
            }
        }
        Err(e) => {
            errs.push(format!("Lua 拓扑规则校验失败: {e}"));
        }
    }

    // Validate Domain 1 (Surface Mounts): strictly vacuum-exposed faces ONLY!
    for (&face, &skin) in &layout.surface_mounts {
        if skin == SurfaceMountKind::BareReinforcedHull {
            continue;
        }
        let Some(cdef) = cell_def_map.get(&face.cell) else {
            errs.push(format!("表面模块绑定了无效舱格 #{}", face.cell));
            continue;
        };
        if cdef.is_enclosed_core {
            errs.push(format!(
                "中夹全封闭核心格「{}」严禁安装表面模块「{}」",
                cdef.label_zh,
                skin.label_zh_with_data(data)
            ));
        } else if !cdef.exposed_dirs.contains(&face.dir) {
            errs.push(format!(
                "格 #{} 的「{}」方向为内部隔墙而非真空外露面，不能贴装「{}」",
                face.cell,
                face.dir.label_zh_with_data(data),
                skin.label_zh_with_data(data)
            ));
        } else if cell_comp.get(&face.cell).is_some_and(|c| c.is_sealed_legacy()) {
            errs.push(format!("旧制封存空腔格 #{} 禁止安装表面模块", face.cell));
        }
    }

    // Validate Domain 2 (External Hardpoint Mounts): strictly vacuum-exposed faces ONLY + directional rules!
    let coord_to_id = &cached_geo.coord_to_id;
    for (&face, &mount) in &layout.external_mounts {
        let Some(cdef) = cell_def_map.get(&face.cell) else {
            errs.push(format!("外挂模块绑定了无效舱格 #{}", face.cell));
            continue;
        };
        if cdef.is_enclosed_core {
            errs.push(format!(
                "中夹全封闭核心格「{}」严禁挂载外部设备「{}」",
                cdef.label_zh,
                mount.label_zh_with_data(data)
            ));
            continue;
        }
        if !cdef.exposed_dirs.contains(&face.dir) {
            errs.push(format!(
                "格 #{} 的「{}」方向不面向太空，不能挂载「{}」",
                face.cell,
                face.dir.label_zh_with_data(data),
                mount.label_zh_with_data(data)
            ));
            continue;
        }
        if cell_comp.get(&face.cell).is_some_and(|c| c.is_sealed_legacy()) {
            errs.push(format!("旧制封存空腔格 #{} 禁止挂载外部设备", face.cell));
            continue;
        }
        if forbid_eng_aft_ext
            && face.dir == Dir6::Aft
            && matches!(
                cell_comp.get(&face.cell),
                Some(FixedCompartment::EngineRoom { .. })
            )
        {
            errs.push(format!(
                "格 #{} 舰尾面为动力室主喷管尾流口，不可遮挡挂载「{}」",
                face.cell,
                mount.label_zh_with_data(data)
            ));
        }
        if mount == ExternalMountKind::SpinalEmitter {
            if req_spinal_fore && (!cdef.is_spine || face.dir != Dir6::Fore) {
                errs.push(format!(
                    "脊柱超炮口（格 #{}）必须安装在舰首中轴正面朝前",
                    face.cell
                ));
            } else if req_spinal_back {
                if let Some(&behind_id) = coord_to_id.get(&(cdef.row + 1, cdef.col, cdef.z)) {
                    let backed = matches!(
                        cell_comp.get(&behind_id),
                        Some(
                            FixedCompartment::EnergyPool
                                | FixedCompartment::OrdnanceMagazine
                                | FixedCompartment::ServiceTrunk
                        )
                    );
                    if !backed && geo.chassis != BlockChassisTier::Small {
                        errs.push(format!(
                            "舰首脊柱超炮（格 #{}）后方格 #{} 须串联能量池、弹药库或主竖井以支撑炮膛",
                            face.cell, behind_id
                        ));
                    }
                }
            }
        }
    }

    (cell_comp, errs)
}

pub fn validate_deck_topology(
    geo: &DeckGeometryCanvas,
    layout: &DeckLayout,
) -> (BTreeMap<CellId, FixedCompartment>, Vec<String>) {
    validate_deck_topology_with_data(&CompiledV2Data::official_base(), geo, layout)
}
