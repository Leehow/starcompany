//! Deterministic 3D Multi-Deck Geometry (`1 / 2 / 3 / 4` Decks = `6 / 18 / 36 / 60` Cells),
//! Vacuum-Exposed `FaceId` Derivation, Enclosed-Core Enforcement, Legacy ID Preservation,
//! Symmetry Mirror Lookup, and Single-Source Normalized SVG Blueprint Coordinates.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::v2::ship::layout::{CellId, DeckLayout, Dir6, FaceId, FixedCompartment};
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
    /// Mirror cell across port/starboard axis (`col -> 2 - col`, same `row` & `z`).
    pub mirror_cell_id: CellId,
    /// Normalized SVG coordinates inside canonical `viewBox="0 0 600 800"` (zero JS geometry math!).
    pub svg_x: u16,
    pub svg_y: u16,
    pub svg_w: u16,
    pub svg_h: u16,
}

/// Single-source geometry canvas transmitted to Web UI & CLI (cached per chassis tier).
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

/// Return ordered deck `z` coordinates from top (dorsal) to bottom (ventral).
pub fn chassis_deck_zs(chassis: BlockChassisTier) -> &'static [i8] {
    match chassis {
        BlockChassisTier::Small => &[0],
        BlockChassisTier::Medium => &[1, 0],
        BlockChassisTier::Capital => &[1, 0, -1],
        BlockChassisTier::Titan => &[1, 0, -1, -2],
    }
}

pub fn chassis_deck_count(chassis: BlockChassisTier) -> u8 {
    chassis_deck_zs(chassis).len() as u8
}

pub fn chassis_total_cells(chassis: BlockChassisTier) -> u8 {
    chassis.grid_rows() * chassis.grid_cols() * chassis_deck_count(chassis)
}

pub fn chassis_backdrop_asset(chassis: BlockChassisTier) -> &'static str {
    match chassis {
        BlockChassisTier::Small => "/assets/ship_designer/deck_backdrop_small.webp",
        BlockChassisTier::Medium => "/assets/ship_designer/deck_backdrop_medium.webp",
        BlockChassisTier::Capital => "/assets/ship_designer/deck_backdrop_capital.webp",
        BlockChassisTier::Titan => "/assets/ship_designer/deck_backdrop_titan.webp",
    }
}

/// Per-chassis cell-capacity re-calibration table (closes A1 / M1: prevents 3x–4x stat explosion!).
pub fn recalibrated_habitat_persons_per_cell(chassis: BlockChassisTier) -> i64 {
    match chassis {
        BlockChassisTier::Small => 1_000,
        BlockChassisTier::Medium => 6_000,
        BlockChassisTier::Capital => 33_000,
        BlockChassisTier::Titan => 215_000,
    }
}

pub fn recalibrated_marine_persons_per_cell(chassis: BlockChassisTier) -> i64 {
    match chassis {
        BlockChassisTier::Small => 1_000,
        BlockChassisTier::Medium => 1_000,
        BlockChassisTier::Capital => 7_000,
        BlockChassisTier::Titan => 40_000,
    }
}

pub fn recalibrated_watch_crew_per_cell(chassis: BlockChassisTier) -> i64 {
    match chassis {
        BlockChassisTier::Small => 500,
        BlockChassisTier::Medium => 1_000,
        BlockChassisTier::Capital => 1_800,
        BlockChassisTier::Titan => 5_500,
    }
}

/// Versioned physical calibration from abstract cell mass units to real kilograms (`i128`, closes Codex §3.1).
/// Keeps Titan full hull in `~1e11–3e11 kg` range so Newtonian self-gravity (`nm/s²`) stays physically honest.
pub fn mass_unit_to_kg(chassis: BlockChassisTier) -> i128 {
    match chassis {
        BlockChassisTier::Small => 12_000,          // ~10^7 kg total
        BlockChassisTier::Medium => 90_000,         // ~2×10^8 kg total
        BlockChassisTier::Capital => 1_100_000,     // ~5×10^9 kg total
        BlockChassisTier::Titan => 24_000_000,      // ~2×10^11 kg total
    }
}

/// Normalized cost/mass divisor relative to legacy flat 1-deck cell count (`N_new / N_old`) so reference
/// multi-deck hulls stay within ±10% of legacy v1 hull cost and shipyard labor hours.
pub fn deck_scale_divisor_bp(chassis: BlockChassisTier) -> i128 {
    match chassis {
        BlockChassisTier::Small => 10_000,  // 6 / 6 = 1.00x
        BlockChassisTier::Medium => 20_000, // 18 / 9 = 2.00x
        BlockChassisTier::Capital => 30_000, // 36 / 12 = 3.00x
        BlockChassisTier::Titan => 37_500,  // 60 / 16 = 3.75x
    }
}

/// Build exact deterministic `(row, col, z) <-> CellId` mapping preserving legacy `z=0` IDs and Titan `#15=(2,1,-1)`.
pub fn build_coord_id_maps(
    chassis: BlockChassisTier,
) -> (BTreeMap<(u8, u8, i8), CellId>, BTreeMap<CellId, (u8, u8, i8)>) {
    let rows = chassis.grid_rows();
    let cols = chassis.grid_cols();
    let zs = chassis_deck_zs(chassis);

    let mut coord_to_id: BTreeMap<(u8, u8, i8), CellId> = BTreeMap::new();
    let mut id_to_coord: BTreeMap<CellId, (u8, u8, i8)> = BTreeMap::new();
    let mut used_ids: BTreeSet<CellId> = BTreeSet::new();

    // 1. Preserve legacy z=0 numbering verbatim: 0..(rows*3)
    for r in 0..rows {
        for c in 0..cols {
            let cid = r * cols + c;
            coord_to_id.insert((r, c, 0), cid);
            id_to_coord.insert(cid, (r, c, 0));
            used_ids.insert(cid);
        }
    }

    // 2. Preserve legacy Titan DeepCore #15 at (row=2, col=1, z=-1)
    if chassis == BlockChassisTier::Titan {
        let cid = 15u8;
        coord_to_id.insert((2, 1, -1), cid);
        id_to_coord.insert(cid, (2, 1, -1));
        used_ids.insert(cid);
    }

    // 3. Assign remaining decks deterministically in `(z desc, row asc, col asc)` skipping used IDs
    let mut next_id: u8 = 0;
    for &z in zs {
        if z == 0 {
            continue;
        }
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

/// Build the complete canonical single-source `DeckGeometryCanvas` for a chassis tier.
pub fn build_deck_geometry(chassis: BlockChassisTier) -> DeckGeometryCanvas {
    let rows = chassis.grid_rows();
    let cols = chassis.grid_cols();
    let zs = chassis_deck_zs(chassis);
    let max_z = *zs.first().unwrap_or(&0);
    let min_z = *zs.last().unwrap_or(&0);
    let (coord_to_id, id_to_coord) = build_coord_id_maps(chassis);
    let backdrop = chassis_backdrop_asset(chassis).to_string();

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
            let label_zh = match (chassis, z) {
                (BlockChassisTier::Small, 0) => "主甲板 (单层全外露)".to_string(),
                (BlockChassisTier::Medium, 1) => "上甲板 (背甲/炮台)".to_string(),
                (BlockChassisTier::Medium, 0) => "下主甲板 (腹甲/龙骨)".to_string(),
                (BlockChassisTier::Capital, 1) => "顶甲板 (背甲外皮层)".to_string(),
                (BlockChassisTier::Capital, 0) => "中夹核心层 (内舱禁外挂)".to_string(),
                (BlockChassisTier::Capital, -1) => "底甲板 (腹甲龙骨层)".to_string(),
                (BlockChassisTier::Titan, 1) => "穹顶甲板 (背甲炮阵层)".to_string(),
                (BlockChassisTier::Titan, 0) => "上核心层 (深埋夹心层)".to_string(),
                (BlockChassisTier::Titan, -1) => "下核心层 (主龙骨深核)".to_string(),
                (BlockChassisTier::Titan, -2) => "龙骨底甲板 (腹甲重盾层)".to_string(),
                _ => format!("甲板层 {code}"),
            };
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

    // Canonical viewBox: 600 × 800 portrait orthographic hull blueprint.
    // Interior clickable grid sits squarely inside x ∈ [114, 486] (width 372), y ∈ [112, 688] (height 576),
    // leaving 114px port/starboard margins for 18px armor bands + protruding external hardpoints!
    let viewbox_w: u16 = 600;
    let viewbox_h: u16 = 800;
    let grid_left: u16 = 114;
    let grid_w: u16 = 372;
    let cell_gap: u16 = 10;
    let cell_w: u16 = (grid_w - cell_gap * 2) / 3; // 117px per column
    let grid_top: u16 = match rows {
        2 => 220,
        3 => 165,
        4 => 126,
        _ => 104,
    };
    let grid_h: u16 = match rows {
        2 => 360,
        3 => 470,
        4 => 548,
        _ => 592,
    };
    let cell_h: u16 = (grid_h - cell_gap * (rows as u16 - 1)) / (rows as u16);

    let mut cells = Vec::with_capacity(id_to_coord.len());
    let mut exposed_face_count: u16 = 0;
    let mut enclosed_core_count: u8 = 0;

    for (&cid, &(r, c, z)) in &id_to_coord {
        let deck_index = zs.iter().position(|&dz| dz == z).unwrap_or(0) as u8;
        let mut exposed_dirs = Vec::new();
        for d in Dir6::ALL {
            let (dx, dy, dz) = d.delta();
            let nr = r as i16 + dx as i16;
            let nc = c as i16 + dy as i16;
            let nz = z as i16 + dz as i16;
            let has_neighbor = nr >= 0
                && nc >= 0
                && nr < rows as i16
                && nc < cols as i16
                && coord_to_id.contains_key(&(nr as u8, nc as u8, nz as i8));
            if !has_neighbor {
                exposed_dirs.push(d);
            }
        }
        let is_enclosed_core = exposed_dirs.is_empty();
        if is_enclosed_core {
            enclosed_core_count += 1;
        }
        exposed_face_count += exposed_dirs.len() as u16;

        let mirror_col = (cols - 1).saturating_sub(c);
        let mirror_cell_id = *coord_to_id.get(&(r, mirror_col, z)).unwrap_or(&cid);

        let col_lbl = match c {
            0 => "左舷",
            1 => "中轴",
            _ => "右舷",
        };
        let row_lbl = if r == 0 {
            "舰首".to_string()
        } else if r + 1 == rows {
            "舰尾".to_string()
        } else {
            format!("中段{r}")
        };
        let deck_tag = if z > 0 { format!("D+{z}") } else { format!("D{z}") };
        let svg_x = grid_left + (c as u16) * (cell_w + cell_gap);
        let svg_y = grid_top + (r as u16) * (cell_h + cell_gap);

        cells.push(DeckCellDef {
            cell_id: cid,
            row: r,
            col: c,
            z,
            deck_index,
            label_zh: format!("{deck_tag}·{row_lbl}{col_lbl} (#{cid})"),
            is_spine: c == 1,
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

/// Compute the port/starboard symmetric mirror `FaceId` (returns `None` if identical to input, preventing mirror dedup bugs per M7).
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

/// Return 3D 6-connected undirected neighbor pairs `(u, v)` (`u < v`) + whether the edge crosses decks.
/// For `legacy_topology_v1` Titan ships, preserves `#15` bracing `#4, #6, #7, #8, #10` (closes B2!).
pub fn build_3d_structural_edges(
    chassis: BlockChassisTier,
    legacy_topology_v1: bool,
) -> Vec<(CellId, CellId, bool)> {
    let (coord_to_id, id_to_coord) = build_coord_id_maps(chassis);
    let mut edges: BTreeMap<(CellId, CellId), bool> = BTreeMap::new();

    for (&cid, &(r, c, z)) in &id_to_coord {
        for d in [Dir6::Aft, Dir6::Starboard, Dir6::Dorsal] {
            let (dx, dy, dz) = d.delta();
            let nr = r as i16 + dx as i16;
            let nc = c as i16 + dy as i16;
            let nz = z as i16 + dz as i16;
            if nr >= 0 && nc >= 0 {
                if let Some(&nb) = coord_to_id.get(&(nr as u8, nc as u8, nz as i8)) {
                    let (u, v) = if cid < nb { (cid, nb) } else { (nb, cid) };
                    edges.insert((u, v), dz != 0);
                }
            }
        }
    }

    if legacy_topology_v1 && chassis == BlockChassisTier::Titan {
        for nb in [4u8, 6, 7, 8, 10] {
            let (u, v) = if nb < 15 { (nb, 15) } else { (15, nb) };
            edges.insert((u, v), true);
        }
    }

    edges.into_iter().map(|((u, v), cross)| (u, v, cross)).collect()
}

/// Expand all atomic `CellId`s covered by each block in a `DeckLayout`, validating non-overlap and same-deck spans.
pub fn map_cells_to_blocks(
    geo: &DeckGeometryCanvas,
    layout: &DeckLayout,
) -> Result<BTreeMap<CellId, usize>, Vec<String>> {
    let (coord_to_id, id_to_coord) = build_coord_id_maps(geo.chassis);
    let mut cell_to_block_idx: BTreeMap<CellId, usize> = BTreeMap::new();
    let mut errs = Vec::new();

    for (idx, blk) in layout.blocks.iter().enumerate() {
        let Some(&(r0, c0, z0)) = id_to_coord.get(&blk.anchor_cell) else {
            errs.push(format!("舱块 #{} 的锚点格 #{} 超出船壳包络", blk.block_id, blk.anchor_cell));
            continue;
        };
        let sr = blk.span_rows.max(1);
        let sc = blk.span_cols.max(1);
        if sr > 2 || sc > 2 {
            errs.push(format!("舱块 #{} 跨度 ({sr}×{sc}) 超过最大 2×2 限制", blk.block_id));
            continue;
        }
        if (sr > 1 || sc > 1) && !blk.compartment.is_space_bay() {
            errs.push(format!(
                "固定工程舱「{}」(#{}) 仅支持 1×1 单格布置（跨格宏块仅限大舱与蜂窝舱）",
                blk.compartment.label_zh(),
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

/// Validate strict 3D topology rules on a `DeckLayout` (closes enclosed-core, aft exhaust, spinal, and FitOut rules).
pub fn validate_deck_topology(
    geo: &DeckGeometryCanvas,
    layout: &DeckLayout,
) -> (BTreeMap<CellId, FixedCompartment>, Vec<String>) {
    let mut errs = Vec::new();
    let cell_to_idx = match map_cells_to_blocks(geo, layout) {
        Ok(m) => m,
        Err(e) => {
            errs.extend(e);
            BTreeMap::new()
        }
    };

    let mut cell_comp: BTreeMap<CellId, FixedCompartment> = BTreeMap::new();
    let mut cell_def_map: BTreeMap<CellId, &DeckCellDef> = BTreeMap::new();
    for c in &geo.cells {
        cell_def_map.insert(c.cell_id, c);
    }

    let mut engine_count = 0usize;
    let mut energy_count = 0usize;
    let mut bridge_count = 0usize;

    for (&cid, &bidx) in &cell_to_idx {
        let comp = layout.blocks[bidx].compartment;
        cell_comp.insert(cid, comp);
        let Some(cdef) = cell_def_map.get(&cid) else {
            continue;
        };
        match comp {
            FixedCompartment::EngineRoom { .. } => {
                engine_count += 1;
                if !cdef.exposed_dirs.contains(&Dir6::Aft) {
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
            FixedCompartment::SpaceBay {
                shell,
                fitout,
                spin_grav_ring,
            } => {
                if let Some(fo) = fitout {
                    if !shell.compatible_with_fitout(fo) {
                        errs.push(format!(
                            "格 #{} 的内饰「{}」与骨架「{}」不兼容",
                            cid,
                            fo.label_zh(),
                            shell.label_zh()
                        ));
                    }
                    if !fo.is_chassis_compatible(geo.chassis) {
                        errs.push(format!(
                            "格 #{} 的内饰「{}」仅适用于大型/泰坦船壳",
                            cid,
                            fo.label_zh()
                        ));
                    }
                }
                if spin_grav_ring && shell != crate::v2::ship::layout::SpaceBayShell::HoneycombCellDeck {
                    errs.push(format!(
                        "格 #{} 离心重力环仅可安装在多分隔蜂窝格舱上",
                        cid
                    ));
                }
            }
            _ => {}
        }
    }

    if !layout.legacy_topology_v1 {
        if engine_count == 0 {
            errs.push("全舰至少需要 1 座位于舰尾的动力推进室".to_string());
        }
        if energy_count == 0 {
            errs.push("全舰至少需要 1 座聚变能量池提供能源".to_string());
        }
        if bridge_count == 0 {
            errs.push("全舰至少需要 1 座中央装甲舰桥作为指挥核心".to_string());
        }
    }

    // Validate Domain 1 (Surface Mounts): strictly vacuum-exposed faces ONLY!
    for (&face, &skin) in &layout.surface_mounts {
        if skin == crate::v2::ship::layout::SurfaceMountKind::BareReinforcedHull {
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
                skin.label_zh()
            ));
        } else if !cdef.exposed_dirs.contains(&face.dir) {
            errs.push(format!(
                "格 #{} 的「{}」方向为内部隔墙而非真空外露面，不能贴装「{}」",
                face.cell,
                face.dir.label_zh(),
                skin.label_zh()
            ));
        } else if cell_comp.get(&face.cell).is_some_and(|c| c.is_sealed_legacy()) {
            errs.push(format!("旧制封存空腔格 #{} 禁止安装表面模块", face.cell));
        }
    }

    // Validate Domain 2 (External Hardpoint Mounts): strictly vacuum-exposed faces ONLY + directional rules!
    let (coord_to_id, _) = build_coord_id_maps(geo.chassis);
    for (&face, &mount) in &layout.external_mounts {
        let Some(cdef) = cell_def_map.get(&face.cell) else {
            errs.push(format!("外挂模块绑定了无效舱格 #{}", face.cell));
            continue;
        };
        if cdef.is_enclosed_core {
            errs.push(format!(
                "中夹全封闭核心格「{}」严禁挂载外部设备「{}」",
                cdef.label_zh,
                mount.label_zh()
            ));
            continue;
        }
        if !cdef.exposed_dirs.contains(&face.dir) {
            errs.push(format!(
                "格 #{} 的「{}」方向不面向太空，不能挂载「{}」",
                face.cell,
                face.dir.label_zh(),
                mount.label_zh()
            ));
            continue;
        }
        if cell_comp.get(&face.cell).is_some_and(|c| c.is_sealed_legacy()) {
            errs.push(format!("旧制封存空腔格 #{} 禁止挂载外部设备", face.cell));
            continue;
        }
        // Engine exhaust nozzle faces cannot be obstructed by external weapons/mounts
        if face.dir == Dir6::Aft
            && matches!(
                cell_comp.get(&face.cell),
                Some(FixedCompartment::EngineRoom { .. })
            )
        {
            errs.push(format!(
                "格 #{} 舰尾面为动力室主喷管尾流口，不可遮挡挂载「{}」",
                face.cell,
                mount.label_zh()
            ));
        }
        // Spinal emitter requires Fore face on central spine with axial support behind
        if mount == crate::v2::ship::layout::ExternalMountKind::SpinalEmitter {
            if !cdef.is_spine || face.dir != Dir6::Fore {
                errs.push(format!(
                    "脊柱超炮口（格 #{}）必须安装在舰首中轴正面朝前",
                    face.cell
                ));
            } else if let Some(&behind_id) = coord_to_id.get(&(cdef.row + 1, cdef.col, cdef.z)) {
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

    (cell_comp, errs)
}
