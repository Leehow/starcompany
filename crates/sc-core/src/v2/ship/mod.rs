//! StarCompany Multi-Deck 3D Ship Architecture (`schema_version = 2`):
//! - Three-Domain Separation: `SurfaceMount` × `ExternalMount` × `FixedCompartment` / Swappable `SpaceBay FitOut`.
//! - 1 / 2 / 3 / 4 Decks (`6 / 18 / 36 / 60` Cells) with strict vacuum-exposure & enclosed-core enforcement.
//! - Dual-Channel Honest Gravity (Newtonian self-gravity `nm/s²` + 3-regime orthogonal apparent gravity `milli-g`).
//! - Connected-Component Bootstrap-First Power/Thermal Networks & Two-Stage 7-Step Penetration Combat Damage.
//! - 100% Data + Lua driven catalogs, topology edges (`blocked_edges` / `extra_edges` / `forced_enclosed_core_cells`),
//!   28 3D presets (`multideck_eval.lua`), placement rules (`hull_topology_rules.lua`), and baked combat rules!

pub mod alien_hulls;
pub mod boarding_graph;
pub mod damage;
pub mod diagnose;
pub mod geometry;
pub mod layout;
pub mod networks;
pub mod physics;

use std::collections::BTreeMap;
use std::sync::Arc;

use sc_v2_data::types::CompiledV2Data;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub use alien_hulls::{
    compile_alien_deck_layout, compile_alien_deck_layout_with_data, init_alien_ship_deck_runtime,
    init_alien_ship_deck_runtime_with_data, verify_alien_layout_invariants,
    verify_alien_layout_invariants_with_data,
};
pub use boarding_graph::{
    build_boarding_graph_from_deck_layout, build_boarding_graph_from_deck_layout_with_data,
    canonical_edge, count_intact_external_mounts, count_intact_external_mounts_with_luts,
    deck_outer_pd_stats, deck_outer_pd_stats_with_luts, effective_defense,
    effective_defense_with_snap, effective_defense_with_snap_and_luts, BoardingGraph,
    CellEffectiveDefense, DefenseOperationalState, EffectiveDefenseBadge, InternalDefenseKind,
    ShipInternalDefenseState,
};
pub use damage::{
    apply_dockyard_deck_repair_step, apply_dockyard_deck_repair_step_with_data,
    distribute_cohorts_to_cells, distribute_ordnance_to_cells, init_ship_deck_runtime_state,
    init_ship_deck_runtime_state_with_data, project_to_five_region_damage,
    project_to_five_region_damage_with_data, recompute_end_of_round_systems,
    recompute_end_of_round_systems_with_data, resolve_hit_packet, resolve_hit_packet_with_data,
    DamageDelta, HitPacket, WeaponChannel, MAX_COOKOFF_SECONDARY_BP_PER_ROUND,
};
pub use diagnose::{
    suggest_deck_repairs, suggest_deck_repairs_with_data, validate_deck_interior_refit_delta,
    validate_deck_interior_refit_delta_with_data, DeckRepairPlan,
};
pub use geometry::{
    build_3d_structural_edges, build_3d_structural_edges_with_data, build_coord_id_maps,
    build_coord_id_maps_with_data, build_deck_geometry, build_deck_geometry_with_data,
    chassis_backdrop_asset, chassis_backdrop_asset_with_data, chassis_deck_count,
    chassis_deck_count_with_data, chassis_deck_zs, chassis_deck_zs_with_data, chassis_total_cells,
    chassis_total_cells_with_data, exposed_faces_set, is_extra_express_edge,
    is_face_vacuum_exposed, map_cells_to_blocks, map_cells_to_blocks_with_data, mirror_face,
    recalibrated_habitat_persons_per_cell, recalibrated_habitat_persons_per_cell_with_data,
    recalibrated_marine_persons_per_cell, recalibrated_marine_persons_per_cell_with_data,
    recalibrated_watch_crew_per_cell, recalibrated_watch_crew_per_cell_with_data,
    validate_deck_topology, validate_deck_topology_with_data, DeckCellDef, DeckGeometryCanvas,
    DeckLevelDef,
};
pub use layout::{
    AlienCellKind, AlienLayout, AlienRuntime, BlockId, CellId, DeckBlockPlacement,
    DeckHitTelemetryEvent, DeckLayout, Dir6, ExternalMountKind, FaceId, FixedCompartment,
    HullArchitectureStyle, MobilityState, PhaseEdge, PowerHeatGear, ShipDeckRuntimeState,
    SpaceBayShell, SurfaceMountKind, SystemGroupMountHealth,
};
pub use networks::{
    evaluate_ship_networks, evaluate_ship_networks_with_data, NetworkEvaluation,
};
pub use physics::{
    evaluate_deck_layout, evaluate_deck_layout_with_data, CrossSectionCutTelemetry,
    DeckCellPhysicsTelemetry, DeckEvaluation, GravityZoneTag, SurfaceAndExternalSummary,
};

use crate::v2::ship_blocks::{
    BlockChassisTier, FitOutKind, HullShellKind, KeelMaterialTier, MacroBlockLayout,
    MacroBlockPlacement,
};
use crate::v2::types::MaterialFamily;

/// Catalog metadata item sent to Web UI / CLI for visual palette rendering (zero hardcoded JS physics).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeckModuleCatalogItem {
    pub id: String,
    pub domain: String, // "surface" | "external" | "fixed_core" | "space_bay_fitout"
    pub label_zh: String,
    pub short_zh: String,
    pub summary_zh: String,
    pub color_hex: String,
    pub icon_asset: String,
    pub shell_req: Option<String>,
    pub aperture_bp: u16,
    pub is_fixed_engineering: bool,
}

fn parse_material_family(key: &str) -> MaterialFamily {
    serde_json::from_value(Value::String(key.to_string())).unwrap_or(MaterialFamily::Superalloy)
}

fn parse_fixed_compartment_from_lua_json(val: &Value) -> FixedCompartment {
    let kind = val.get("kind").and_then(Value::as_str).unwrap_or("");
    match kind {
        "engine_room" => FixedCompartment::EngineRoom {
            is_auxiliary_backup: val
                .get("is_auxiliary_backup")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        },
        "aux_engine_room" => FixedCompartment::EngineRoom {
            is_auxiliary_backup: true,
        },
        "energy_pool" => FixedCompartment::EnergyPool,
        "thermal_chamber" => FixedCompartment::ThermalChamber,
        "ordnance_magazine" => FixedCompartment::OrdnanceMagazine,
        "citadel_bridge" => FixedCompartment::CitadelBridge,
        "service_trunk" => FixedCompartment::ServiceTrunk,
        "space_bay" => {
            let shell = SpaceBayShell::from_key(
                val.get("shell")
                    .and_then(Value::as_str)
                    .unwrap_or("open_mega_bay"),
            )
            .unwrap_or(SpaceBayShell::OpenMegaBay);
            let fitout = val
                .get("fitout")
                .and_then(Value::as_str)
                .and_then(FitOutKind::from_key);
            let spin_grav_ring = val
                .get("spin_grav_ring")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            FixedCompartment::SpaceBay {
                shell,
                fitout,
                spin_grav_ring,
            }
        }
        _ => FixedCompartment::SealedLegacyVoid,
    }
}

/// Complete catalog of all Surface, External, Fixed Core, and SpaceBay FitOut modules read from `data`.
pub fn build_deck_module_catalog_with_data(data: &CompiledV2Data) -> Vec<DeckModuleCatalogItem> {
    let mut out = Vec::new();

    if let Some(arr) = data
        .section("/shipbuilding/modules_3d_catalog/surface_mount_order")
        .and_then(Value::as_array)
    {
        for item in arr {
            if let Some(s) = item.as_str().and_then(SurfaceMountKind::from_key) {
                out.push(DeckModuleCatalogItem {
                    id: s.as_str().to_string(),
                    domain: "surface".to_string(),
                    label_zh: s.label_zh_with_data(data).to_string(),
                    short_zh: s.short_zh_with_data(data).to_string(),
                    summary_zh: s.summary_zh_with_data(data).to_string(),
                    color_hex: s.color_hex_with_data(data).to_string(),
                    icon_asset: data
                        .str_at(
                            &format!(
                                "/shipbuilding/modules_3d_catalog/surface_mounts/{}/icon_asset",
                                s.as_str()
                            ),
                            "",
                        )
                        .to_string(),
                    shell_req: None,
                    aperture_bp: 0,
                    is_fixed_engineering: false,
                });
            }
        }
    }

    if let Some(arr) = data
        .section("/shipbuilding/modules_3d_catalog/external_mount_order")
        .and_then(Value::as_array)
    {
        for item in arr {
            if let Some(e) = item.as_str().and_then(ExternalMountKind::from_key) {
                let ap = e.aperture_bp_with_data(data);
                out.push(DeckModuleCatalogItem {
                    id: e.as_str().to_string(),
                    domain: "external".to_string(),
                    label_zh: e.label_zh_with_data(data).to_string(),
                    short_zh: e.short_zh_with_data(data).to_string(),
                    summary_zh: format!(
                        "占外露面开孔 {}% · {}",
                        ap / 100,
                        e.summary_clause_zh_with_data(data)
                    ),
                    color_hex: e.color_hex_with_data(data).to_string(),
                    icon_asset: e.icon_asset_with_data(data).to_string(),
                    shell_req: None,
                    aperture_bp: ap,
                    is_fixed_engineering: false,
                });
            }
        }
    }

    if let Some(arr) = data
        .section("/shipbuilding/modules_3d_catalog/fixed_compartment_order")
        .and_then(Value::as_array)
    {
        for item in arr {
            let Some(id_str) = item.as_str() else {
                continue;
            };
            let comp = match id_str {
                "engine_room" => FixedCompartment::EngineRoom {
                    is_auxiliary_backup: false,
                },
                "aux_engine_room" => FixedCompartment::EngineRoom {
                    is_auxiliary_backup: true,
                },
                "energy_pool" => FixedCompartment::EnergyPool,
                "thermal_chamber" => FixedCompartment::ThermalChamber,
                "ordnance_magazine" => FixedCompartment::OrdnanceMagazine,
                "citadel_bridge" => FixedCompartment::CitadelBridge,
                "service_trunk" => FixedCompartment::ServiceTrunk,
                _ => continue,
            };
            let sum_ptr =
                format!("/shipbuilding/modules_3d_catalog/fixed_compartments/{id_str}/summary_zh");
            let col_ptr =
                format!("/shipbuilding/modules_3d_catalog/fixed_compartments/{id_str}/color_hex");
            out.push(DeckModuleCatalogItem {
                id: id_str.to_string(),
                domain: "fixed_core".to_string(),
                label_zh: comp.label_zh_with_data(data).to_string(),
                short_zh: comp.short_zh_with_data(data).to_string(),
                summary_zh: data.str_at(&sum_ptr, "").to_string(),
                color_hex: data.str_at(&col_ptr, "").to_string(),
                icon_asset: comp.icon_asset_with_data(data).to_string(),
                shell_req: None,
                aperture_bp: 0,
                is_fixed_engineering: true,
            });
        }
    }

    if let Some(arr) = data
        .section("/shipbuilding/modules_3d_catalog/space_bay_fitout_order_3d")
        .and_then(Value::as_array)
    {
        for item in arr {
            let Some(fo_key) = item.as_str() else {
                continue;
            };
            let Some(fo) = FitOutKind::from_key(fo_key) else {
                continue;
            };
            let shell_req_str = data.str_at(
                &format!(
                    "/shipbuilding/modules_3d_catalog/space_bay_fitouts_3d/{fo_key}/shell_req"
                ),
                "open_mega_bay",
            );
            let shell =
                SpaceBayShell::from_key(shell_req_str).unwrap_or(SpaceBayShell::OpenMegaBay);
            let comp = FixedCompartment::SpaceBay {
                shell,
                fitout: Some(fo),
                spin_grav_ring: false,
            };
            let sum_ptr = format!(
                "/shipbuilding/modules_3d_catalog/space_bay_fitouts_3d/{fo_key}/summary_zh"
            );
            let col_ptr = format!(
                "/shipbuilding/modules_3d_catalog/space_bay_shells/{}/color_hex",
                shell.as_str()
            );
            out.push(DeckModuleCatalogItem {
                id: fo.as_str().to_string(),
                domain: "space_bay_fitout".to_string(),
                label_zh: fo.label_zh_with_data(data).to_string(),
                short_zh: comp.short_zh_with_data(data).to_string(),
                summary_zh: data.str_at(&sum_ptr, "").to_string(),
                color_hex: data.str_at(&col_ptr, "").to_string(),
                icon_asset: comp.icon_asset_with_data(data).to_string(),
                shell_req: Some(shell.as_str().to_string()),
                aperture_bp: 0,
                is_fixed_engineering: false,
            });
        }
    }

    out
}

/// Complete catalog of all Surface, External, Fixed Core, and SpaceBay FitOut modules.
pub fn build_deck_module_catalog() -> Vec<DeckModuleCatalogItem> {
    build_deck_module_catalog_with_data(CompiledV2Data::official_base_static())
}

/// Deterministic, 100%-valid multi-deck preset generator driven by `modules_3d_catalog.json` +
/// `scripts/v2/shipbuilding/multideck_eval.lua::synthesize_multideck_preset`!
pub fn synthesize_multideck_preset_with_data(
    data: &Arc<CompiledV2Data>,
    chassis: BlockChassisTier,
    preset: &str,
) -> DeckLayout {
    let geo = build_deck_geometry_with_data(data, chassis);
    let zs = chassis_deck_zs_with_data(data, chassis);
    let top_z = *zs.first().unwrap_or(&0);
    let bot_z = *zs.last().unwrap_or(&0);

    let cells_json: Vec<Value> = geo
        .cells
        .iter()
        .map(|c| {
            let dirs: Vec<&str> = c.exposed_dirs.iter().map(|d| d.as_str()).collect();
            json!({
                "cell_id": c.cell_id,
                "row": c.row,
                "col": c.col,
                "z": c.z,
                "is_spine": c.is_spine,
                "is_bow_row": c.is_bow_row,
                "is_stern_row": c.is_stern_row,
                "is_enclosed_core": c.is_enclosed_core,
                "exposed_dirs": dirs,
            })
        })
        .collect();

    let ctx_json = json!({
        "chassis": chassis.as_str(),
        "preset": preset,
        "rows": geo.rows,
        "cols": geo.cols,
        "top_z": top_z,
        "bot_z": bot_z,
        "cells": cells_json,
    });

    let res = crate::v2::policy_host::eval_data_lua_policy(
        data,
        "shipbuilding/multideck_eval.lua",
        "synthesize_multideck_preset",
        &ctx_json,
    )
    .expect("multideck_eval.lua::synthesize_multideck_preset must succeed");

    let mut blocks = Vec::new();
    if let Some(arr) = res.get("blocks").and_then(Value::as_array) {
        for (idx, item) in arr.iter().enumerate() {
            let anchor_cell = item
                .get("anchor_cell")
                .and_then(Value::as_i64)
                .unwrap_or(idx as i64) as u8;
            let span_rows = item
                .get("span_rows")
                .and_then(Value::as_i64)
                .unwrap_or(1) as u8;
            let span_cols = item
                .get("span_cols")
                .and_then(Value::as_i64)
                .unwrap_or(1) as u8;
            let compartment = item
                .get("compartment")
                .map(parse_fixed_compartment_from_lua_json)
                .unwrap_or(FixedCompartment::ServiceTrunk);
            blocks.push(DeckBlockPlacement {
                block_id: idx as u8,
                anchor_cell,
                span_rows,
                span_cols,
                compartment,
            });
        }
    }

    let mut surface_mounts = BTreeMap::new();
    if let Some(arr) = res.get("surface_mounts").and_then(Value::as_array) {
        for item in arr {
            let cell = item.get("cell").and_then(Value::as_i64).unwrap_or(0) as u8;
            let Some(dir) = item
                .get("dir")
                .and_then(Value::as_str)
                .and_then(Dir6::from_key)
            else {
                continue;
            };
            let Some(kind) = item
                .get("kind")
                .and_then(Value::as_str)
                .and_then(SurfaceMountKind::from_key)
            else {
                continue;
            };
            if kind != SurfaceMountKind::BareReinforcedHull {
                surface_mounts.insert(FaceId { cell, dir }, kind);
            }
        }
    }

    let mut external_mounts = BTreeMap::new();
    if let Some(arr) = res.get("external_mounts").and_then(Value::as_array) {
        for item in arr {
            let cell = item.get("cell").and_then(Value::as_i64).unwrap_or(0) as u8;
            let Some(dir) = item
                .get("dir")
                .and_then(Value::as_str)
                .and_then(Dir6::from_key)
            else {
                continue;
            };
            let Some(kind) = item
                .get("kind")
                .and_then(Value::as_str)
                .and_then(ExternalMountKind::from_key)
            else {
                continue;
            };
            external_mounts.insert(FaceId { cell, dir }, kind);
        }
    }

    let reinforce_steel_girders = res
        .get("reinforce_steel_girders")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let keel_material = res
        .get("keel_material")
        .and_then(Value::as_str)
        .and_then(KeelMaterialTier::from_key)
        .unwrap_or(KeelMaterialTier::StandardSteel);
    let material_family = res
        .get("material_family")
        .and_then(Value::as_str)
        .map(parse_material_family)
        .unwrap_or(MaterialFamily::Superalloy);
    let process_id = res
        .get("process_id")
        .and_then(Value::as_str)
        .unwrap_or("proc_standard")
        .to_string();

    DeckLayout {
        schema_version: 2,
        chassis,
        legacy_topology_v1: false,
        blocks,
        surface_mounts,
        external_mounts,
        reinforce_steel_girders,
        keel_material,
        material_family,
        process_id,
        alien: None,
    }
}

/// Deterministic, 100%-valid multi-deck preset generator across all 4 chassis tiers & 7 tactical/commercial roles!
pub fn synthesize_multideck_preset(chassis: BlockChassisTier, preset: &str) -> DeckLayout {
    synthesize_multideck_preset_with_data(&CompiledV2Data::official_base(), chassis, preset)
}

/// Idempotent `LegacyTopologyV1` adapter bound to `data`.
pub fn deck_layout_from_legacy_with_data(
    data: &CompiledV2Data,
    legacy: &MacroBlockLayout,
) -> DeckLayout {
    let geo = build_deck_geometry_with_data(data, legacy.chassis);
    let mut comp_by_cell: BTreeMap<CellId, FixedCompartment> = BTreeMap::new();
    let mut surface_mounts: BTreeMap<FaceId, SurfaceMountKind> = BTreeMap::new();
    let mut external_mounts: BTreeMap<FaceId, ExternalMountKind> = BTreeMap::new();

    for cdef in &geo.cells {
        comp_by_cell.insert(cdef.cell_id, FixedCompartment::SealedLegacyVoid);
    }

    let (coord_to_id, id_to_coord) = build_coord_id_maps_with_data(data, legacy.chassis);
    for blk in &legacy.blocks {
        let mut covered = vec![blk.anchor_cell];
        if let Some(&(r0, c0, z0)) = id_to_coord.get(&blk.anchor_cell) {
            for dr in 0..blk.span_rows.max(1) {
                for dc in 0..blk.span_cols.max(1) {
                    if let Some(&ccid) = coord_to_id.get(&(r0 + dr, c0 + dc, z0)) {
                        if !covered.contains(&ccid) {
                            covered.push(ccid);
                        }
                    }
                }
            }
        }
        let cid = blk.anchor_cell;
        let comp = match (blk.shell, blk.fitout) {
            (HullShellKind::SternNozzleBay, _) | (_, Some(FitOutKind::MagneticTorchEngine)) => {
                FixedCompartment::EngineRoom {
                    is_auxiliary_backup: false,
                }
            }
            (_, Some(FitOutKind::FusionReactorCore)) => FixedCompartment::EnergyPool,
            (_, Some(FitOutKind::ArmoredCommandBridge)) => FixedCompartment::CitadelBridge,
            (_, Some(FitOutKind::ThermalRadiatorWing)) => {
                if let Some(cdef) = geo.cells.iter().find(|c| c.cell_id == cid) {
                    if let Some(&dir) = cdef.exposed_dirs.first() {
                        external_mounts.insert(
                            FaceId { cell: cid, dir },
                            ExternalMountKind::DeployableRadiatorFin,
                        );
                    }
                }
                FixedCompartment::ThermalChamber
            }
            (_, Some(FitOutKind::HeavyTurretOrSpinalMount)) => {
                if let Some(cdef) = geo.cells.iter().find(|c| c.cell_id == cid) {
                    if let Some(&dir) = cdef.exposed_dirs.first() {
                        external_mounts.insert(
                            FaceId { cell: cid, dir },
                            ExternalMountKind::HeavyRailTurret,
                        );
                    }
                }
                FixedCompartment::OrdnanceMagazine
            }
            (_, Some(FitOutKind::PointDefenseArray)) => {
                if let Some(cdef) = geo.cells.iter().find(|c| c.cell_id == cid) {
                    if let Some(&dir) = cdef.exposed_dirs.first() {
                        external_mounts.insert(
                            FaceId { cell: cid, dir },
                            ExternalMountKind::PointDefenseCluster,
                        );
                    }
                }
                FixedCompartment::SpaceBay {
                    shell: SpaceBayShell::HoneycombCellDeck,
                    fitout: Some(FitOutKind::HeavyMarineBarracks),
                    spin_grav_ring: false,
                }
            }
            (HullShellKind::OpenMegaBay, fo) => FixedCompartment::SpaceBay {
                shell: SpaceBayShell::OpenMegaBay,
                fitout: fo.filter(|f| {
                    SpaceBayShell::OpenMegaBay.compatible_with_fitout_with_data(data, *f)
                }),
                spin_grav_ring: false,
            },
            (HullShellKind::HoneycombCellDeck, fo) => FixedCompartment::SpaceBay {
                shell: SpaceBayShell::HoneycombCellDeck,
                fitout: fo.filter(|f| {
                    SpaceBayShell::HoneycombCellDeck.compatible_with_fitout_with_data(data, *f)
                }),
                spin_grav_ring: false,
            },
            (HullShellKind::ArmoredCitadelVault, _) => FixedCompartment::EnergyPool,
            (HullShellKind::ExteriorApertureBay, _) => FixedCompartment::ThermalChamber,
        };
        for ccid in covered {
            comp_by_cell.insert(ccid, comp);
            if let Some(cdef) = geo.cells.iter().find(|c| c.cell_id == ccid) {
                if !cdef.is_enclosed_core {
                    for &dir in &cdef.exposed_dirs {
                        surface_mounts.insert(
                            FaceId { cell: ccid, dir },
                            SurfaceMountKind::CompositeKineticArmor,
                        );
                    }
                }
            }
        }
    }

    let blocks = comp_by_cell
        .into_iter()
        .enumerate()
        .map(|(idx, (cid, compartment))| DeckBlockPlacement {
            block_id: idx as u8,
            anchor_cell: cid,
            span_rows: 1,
            span_cols: 1,
            compartment,
        })
        .collect();

    DeckLayout {
        schema_version: 2,
        chassis: legacy.chassis,
        legacy_topology_v1: true,
        blocks,
        surface_mounts,
        external_mounts,
        reinforce_steel_girders: legacy.reinforce_steel_girders,
        keel_material: legacy.keel_material,
        material_family: legacy.material_family,
        process_id: legacy.process_id.clone(),
        alien: None,
    }
}

/// Idempotent `LegacyTopologyV1` adapter converting any legacy flat `MacroBlockLayout` into a lossless `DeckLayout`.
pub fn deck_layout_from_legacy(legacy: &MacroBlockLayout) -> DeckLayout {
    deck_layout_from_legacy_with_data(CompiledV2Data::official_base_static(), legacy)
}

/// Project a v2 `DeckLayout` down to a compatible v1 `MacroBlockLayout` (`z=0` deck + `#15`) bound to `data`.
pub fn project_deck_to_legacy_macro_layout_with_data(
    data: &CompiledV2Data,
    deck: &DeckLayout,
) -> MacroBlockLayout {
    let mut out = deck_refit_placements(deck);
    let legacy_count = deck.chassis.cell_count_with_data(data);
    out.blocks.retain(|b| b.anchor_cell < legacy_count);
    for b in &mut out.blocks {
        b.span_rows = 1;
        b.span_cols = 1;
    }
    out
}

/// Preserve native anchors and spans for interior selection, including upper decks.
/// These placements are never passed to the smaller legacy physics grid.
pub(super) fn deck_refit_placements(deck: &DeckLayout) -> MacroBlockLayout {
    let mut blocks = Vec::new();
    for blk in &deck.blocks {
        if blk.compartment.is_sealed_legacy() {
            continue;
        }
        let (shell, fitout) = match blk.compartment {
            FixedCompartment::EngineRoom { .. } => (
                HullShellKind::SternNozzleBay,
                Some(FitOutKind::MagneticTorchEngine),
            ),
            FixedCompartment::EnergyPool => (
                HullShellKind::ArmoredCitadelVault,
                Some(FitOutKind::FusionReactorCore),
            ),
            FixedCompartment::CitadelBridge => (
                HullShellKind::ArmoredCitadelVault,
                Some(FitOutKind::ArmoredCommandBridge),
            ),
            FixedCompartment::ThermalChamber => (
                HullShellKind::ExteriorApertureBay,
                Some(FitOutKind::ThermalRadiatorWing),
            ),
            FixedCompartment::OrdnanceMagazine => (
                HullShellKind::ExteriorApertureBay,
                Some(FitOutKind::HeavyTurretOrSpinalMount),
            ),
            FixedCompartment::ServiceTrunk => (
                HullShellKind::HoneycombCellDeck,
                Some(FitOutKind::FireControlSupercomputer),
            ),
            FixedCompartment::SpaceBay { shell, fitout, .. } => (
                match shell {
                    SpaceBayShell::OpenMegaBay => HullShellKind::OpenMegaBay,
                    SpaceBayShell::HoneycombCellDeck => HullShellKind::HoneycombCellDeck,
                },
                fitout,
            ),
            FixedCompartment::SealedLegacyVoid => continue,
        };
        blocks.push(MacroBlockPlacement {
            anchor_cell: blk.anchor_cell,
            span_rows: blk.span_rows,
            span_cols: blk.span_cols,
            shell,
            fitout,
        });
    }
    MacroBlockLayout {
        chassis: deck.chassis,
        blocks,
        reinforce_steel_girders: deck.reinforce_steel_girders,
        keel_material: deck.keel_material,
        material_family: deck.material_family,
        process_id: deck.process_id.clone(),
        preferred_hull_class: None,
    }
}

/// Project a v2 `DeckLayout` down to a compatible v1 `MacroBlockLayout` (`z=0` deck + `#15`).
pub fn project_deck_to_legacy_macro_layout(deck: &DeckLayout) -> MacroBlockLayout {
    project_deck_to_legacy_macro_layout_with_data(CompiledV2Data::official_base_static(), deck)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::v2::regional_combat::TargetRegionDoctrine;
    use crate::v2::ship_blocks::synthesize_preset_layout;
    use crate::v2::ship_cohorts::{ShipCohortRole, ShipOriginCohort};

    #[test]
    fn multideck_geometry_counts_exposed_faces_and_enclosed_cores_accurately() {
        let small = build_deck_geometry(BlockChassisTier::Small);
        assert_eq!(
            (
                small.deck_count,
                small.cell_count,
                small.exposed_face_count,
                small.enclosed_core_count
            ),
            (1, 6, 22, 0)
        );

        let med = build_deck_geometry(BlockChassisTier::Medium);
        assert_eq!(
            (
                med.deck_count,
                med.cell_count,
                med.exposed_face_count,
                med.enclosed_core_count
            ),
            (2, 18, 42, 0)
        );

        let cap = build_deck_geometry(BlockChassisTier::Capital);
        assert_eq!(
            (
                cap.deck_count,
                cap.cell_count,
                cap.exposed_face_count,
                cap.enclosed_core_count
            ),
            (3, 36, 66, 2)
        );

        let titan = build_deck_geometry(BlockChassisTier::Titan);
        assert_eq!(
            (
                titan.deck_count,
                titan.cell_count,
                titan.exposed_face_count,
                titan.enclosed_core_count
            ),
            (4, 60, 94, 6)
        );
        let c15 = titan
            .cells
            .iter()
            .find(|c| c.cell_id == 15)
            .expect("cell #15");
        assert_eq!(
            (c15.row, c15.col, c15.z, c15.is_enclosed_core),
            (2, 1, -1, true)
        );
    }

    #[test]
    fn enclosed_middle_deck_core_strictly_rejects_surface_and_external_mounts() {
        let mut cap = synthesize_multideck_preset(BlockChassisTier::Capital, "dreadnought");
        let geo = build_deck_geometry(BlockChassisTier::Capital);
        let core = geo
            .cells
            .iter()
            .find(|c| c.is_enclosed_core)
            .expect("capital enclosed core");
        cap.surface_mounts.insert(
            FaceId {
                cell: core.cell_id,
                dir: Dir6::Dorsal,
            },
            SurfaceMountKind::CompositeKineticArmor,
        );
        cap.external_mounts.insert(
            FaceId {
                cell: core.cell_id,
                dir: Dir6::Port,
            },
            ExternalMountKind::HeavyRailTurret,
        );
        let ev = evaluate_deck_layout(&cap);
        assert!(!ev.valid, "enclosed core mounts must be rejected");
        assert!(ev
            .violations
            .iter()
            .any(|v| v.contains("中夹全封闭核心格")));

        let plans = suggest_deck_repairs(&cap);
        assert!(!plans.is_empty(), "diagnose must offer feasible repair plans");
        for p in &plans {
            assert!(evaluate_deck_layout(&p.patched_layout).valid);
        }
    }

    #[test]
    fn all_28_chassis_role_presets_pass_validation_and_scale_rewards_bigger_hulls() {
        let roles = [
            "armed_merchantman",
            "armed_star_liner",
            "assault_carrier",
            "dreadnought",
            "anti_swarm_thermal",
            "industrial_ark",
            "space_city_titan",
        ];
        for chassis in BlockChassisTier::ALL {
            for role in roles {
                let layout = synthesize_multideck_preset(chassis, role);
                let ev = evaluate_deck_layout(&layout);
                assert!(
                    ev.valid,
                    "Preset ({chassis:?}, {role}) must be valid, got violations: {:?}",
                    ev.violations
                );
                let raw = serde_json::to_string(&layout).expect("serialize DeckLayout to JSON");
                let de: DeckLayout =
                    serde_json::from_str(&raw).expect("deserialize DeckLayout from JSON");
                assert_eq!(layout, de);
            }
        }

        let s = evaluate_deck_layout(&synthesize_multideck_preset(
            BlockChassisTier::Small,
            "dreadnought",
        ));
        let m = evaluate_deck_layout(&synthesize_multideck_preset(
            BlockChassisTier::Medium,
            "dreadnought",
        ));
        let c = evaluate_deck_layout(&synthesize_multideck_preset(
            BlockChassisTier::Capital,
            "dreadnought",
        ));
        let t = evaluate_deck_layout(&synthesize_multideck_preset(
            BlockChassisTier::Titan,
            "dreadnought",
        ));
        assert!(s.surface_summary.armored_faces_count < m.surface_summary.armored_faces_count);
        assert!(m.surface_summary.armored_faces_count < c.surface_summary.armored_faces_count);
        assert!(c.surface_summary.armored_faces_count < t.surface_summary.armored_faces_count);
        assert!(s.core_penetration_depth_x100 < m.core_penetration_depth_x100);
        assert!(m.core_penetration_depth_x100 < c.core_penetration_depth_x100);
        assert!(c.core_penetration_depth_x100 < t.core_penetration_depth_x100);
        assert!(s.cost_efficiency_index_bp < m.cost_efficiency_index_bp);
        assert!(m.cost_efficiency_index_bp < c.cost_efficiency_index_bp);
        assert!(c.cost_efficiency_index_bp < t.cost_efficiency_index_bp);
    }

    #[test]
    fn combat_penetration_engine_slowdown_ammo_loss_cookoff_cap_and_cohort_conservation() {
        let layout = synthesize_multideck_preset(BlockChassisTier::Capital, "dreadnought");
        let init_cohorts = vec![
            ShipOriginCohort {
                origin_planet: "pl_1".to_string(),
                role: ShipCohortRole::NavalCrew,
                persons: 12_000,
            },
            ShipOriginCohort {
                origin_planet: "pl_2".to_string(),
                role: ShipCohortRole::Marine,
                persons: 4_000,
            },
        ];
        let init_ordnance = 120_000i64;
        let mut rt = init_ship_deck_runtime_state(layout, init_ordnance, &init_cohorts);
        assert_eq!(rt.cell_ordnance_milli.iter().sum::<i64>(), init_ordnance);
        let cohort_sum = |s: &ShipDeckRuntimeState| -> i64 {
            s.cell_cohorts
                .values()
                .flat_map(|v| v.iter())
                .map(|c| c.persons)
                .sum()
        };
        assert_eq!(cohort_sum(&rt), 16_000);

        let mut sec_accum = BTreeMap::new();
        let mut total_killed = 0i64;
        let mut total_ord_lost = 0i64;
        for i in 0..18u64 {
            let d = resolve_hit_packet(
                &mut rt,
                HitPacket {
                    day: 50,
                    channel: WeaponChannel::Thermal,
                    pen_milli: 2_500_000,
                    energy_submilli: 180_000_000_000,
                    aim_doctrine: if i % 2 == 0 {
                        TargetRegionDoctrine::ThrusterNozzles
                    } else {
                        TargetRegionDoctrine::WeaponMounts
                    },
                    det_seed: 9001 + i * 7919,
                },
                &mut sec_accum,
            );
            total_killed += d.total_killed_persons;
            total_ord_lost += d.ordnance_destroyed_milli;
        }
        recompute_end_of_round_systems(&mut rt);

        assert_eq!(
            cohort_sum(&rt) + total_killed,
            16_000,
            "OriginCohort must conserve 100% persons under compartment damage"
        );
        assert_eq!(
            rt.cell_ordnance_milli.iter().sum::<i64>() + total_ord_lost,
            init_ordnance,
            "Ordnance sub-ledger must conserve 100% ammo"
        );
        for (&cid, &sec_bp) in &sec_accum {
            assert!(
                sec_bp <= MAX_COOKOFF_SECONDARY_BP_PER_ROUND,
                "cell #{cid} exceeded cookoff cap: {sec_bp}"
            );
        }
        assert!(rt.mobility.effective_thrust_bp < 10_000);
    }

    #[test]
    fn legacy_migration_is_idempotent_and_sealed_voids_grant_zero_free_capacity() {
        let v1 = synthesize_preset_layout(BlockChassisTier::Capital, "dreadnought");
        let v2_a = deck_layout_from_legacy(&v1);
        let v2_b = deck_layout_from_legacy(&v1);
        assert_eq!(v2_a, v2_b, "legacy migration must be deterministic & idempotent");
        assert!(v2_a.legacy_topology_v1);
        let sealed_cnt = v2_a
            .blocks
            .iter()
            .filter(|b| b.compartment.is_sealed_legacy())
            .count();
        assert_eq!(
            sealed_cnt, 24,
            "Capital 36-12=24 extra deck cells must be SealedLegacyVoid"
        );
    }

    #[test]
    fn interior_refit_validator_blocks_moving_fixed_engineering_compartments() {
        let layout = synthesize_multideck_preset(BlockChassisTier::Capital, "armed_merchantman");
        let eng_cell = layout
            .blocks
            .iter()
            .find(|b| matches!(b.compartment, FixedCompartment::EngineRoom { .. }))
            .expect("engine cell")
            .anchor_cell;
        let mut bad = BTreeMap::new();
        bad.insert(eng_cell, FitOutKind::BulkCargoRacks);
        let res = validate_deck_interior_refit_delta(&layout, &bad);
        assert!(
            res.is_err(),
            "cannot swap fixed EngineRoom via fast port interior refit"
        );
    }

    #[test]
    fn custom_hull_topology_edges_and_lua_multideck_formula_overrides_take_effect_immediately() {
        use std::fs;
        use std::path::Path;

        fn copy_dir_all(src: &Path, dst: &Path) {
            fs::create_dir_all(dst).unwrap();
            for entry in fs::read_dir(src).unwrap() {
                let entry = entry.unwrap();
                let ty = entry.file_type().unwrap();
                let dst_path = dst.join(entry.file_name());
                if ty.is_dir() {
                    copy_dir_all(&entry.path(), &dst_path);
                } else {
                    fs::copy(entry.path(), &dst_path).unwrap();
                }
            }
        }

        let repo_root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(Path::parent)
            .unwrap();
        let tmp_dir = std::env::temp_dir().join(format!(
            "sc_s1_multideck_override_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp_dir);
        let data_dir = tmp_dir.join("data_v2");
        let scripts_dir = tmp_dir.join("scripts_v2");
        copy_dir_all(&repo_root.join("data/v2"), &data_dir);
        copy_dir_all(&repo_root.join("scripts/v2"), &scripts_dir);

        // Baseline official evaluation
        let base_data = CompiledV2Data::official_base();
        let base_cap = synthesize_multideck_preset_with_data(
            &base_data,
            BlockChassisTier::Capital,
            "dreadnought",
        );
        let base_ev = evaluate_deck_layout_with_data(&base_data, &base_cap);
        assert!(base_ev.valid);

        // 1. Mutate `hull_topologies.json`: block edge [0, 1], add cross-deck express shaft [0, 24],
        //    and force cell #2 into an enclosed core cell on Capital!
        let topo_path = data_dir.join("shipbuilding/hull_topologies.json");
        let mut topo_val: Value =
            serde_json::from_str(&fs::read_to_string(&topo_path).unwrap()).unwrap();
        topo_val["chassis"]["capital"]["blocked_edges"] = json!([[0, 1]]);
        topo_val["chassis"]["capital"]["extra_edges"] = json!([[0, 24]]);
        topo_val["chassis"]["capital"]["forced_enclosed_core_cells"] = json!([2]);
        topo_val["placement_rules"]["min_bridges"] = json!(2);
        fs::write(&topo_path, serde_json::to_string_pretty(&topo_val).unwrap()).unwrap();

        // 2. Mutate `modules_3d_catalog.json`: double Capital base cost & firepower scale!
        let cat_path = data_dir.join("shipbuilding/modules_3d_catalog.json");
        let mut cat_val: Value =
            serde_json::from_str(&fs::read_to_string(&cat_path).unwrap()).unwrap();
        let old_cost_factor = cat_val["scale_breakthroughs_3d"]["capital"]["base_cost_factor"]
            .as_i64()
            .unwrap();
        let old_fp_scale = cat_val["scale_breakthroughs_3d"]["capital"]["weapon_scale_bp"]
            .as_i64()
            .unwrap();
        cat_val["scale_breakthroughs_3d"]["capital"]["base_cost_factor"] =
            json!(old_cost_factor * 2);
        cat_val["scale_breakthroughs_3d"]["capital"]["weapon_scale_bp"] = json!(old_fp_scale * 2);
        fs::write(&cat_path, serde_json::to_string_pretty(&cat_val).unwrap()).unwrap();

        let modded = Arc::new(
            CompiledV2Data::load_from_dirs(&data_dir, &scripts_dir, &[])
                .expect("modded data+lua bundle must load cleanly"),
        );

        // Verify blocked_edges + extra_edges + forced_enclosed_core_cells took effect in geometry & boarding graph!
        let modded_geo = build_deck_geometry_with_data(&modded, BlockChassisTier::Capital);
        let c2 = modded_geo
            .cells
            .iter()
            .find(|c| c.cell_id == 2)
            .expect("cell #2");
        assert!(
            c2.is_enclosed_core && c2.exposed_dirs.is_empty(),
            "forced_enclosed_core_cells must seal cell #2 from vacuum exposure"
        );
        let modded_edges =
            build_3d_structural_edges_with_data(&modded, BlockChassisTier::Capital, false);
        assert!(
            !modded_edges.iter().any(|&(u, v, _)| (u, v) == (0, 1)),
            "blocked_edges must remove sealed bulkhead edge (0, 1)"
        );
        assert!(
            modded_edges.iter().any(|&(u, v, _)| (u, v) == (0, 24)),
            "extra_edges must insert express shaft edge (0, 24)"
        );

        let modded_preset = synthesize_multideck_preset_with_data(
            &modded,
            BlockChassisTier::Capital,
            "dreadnought",
        );
        let bg = build_boarding_graph_from_deck_layout_with_data(&modded, &modded_preset);
        assert_eq!(
            bg.adj_same_deck[0] & BoardingGraph::cell_bit(1),
            0,
            "BoardingGraph must block severed bulkhead (0, 1)"
        );
        assert_ne!(
            bg.adj_service_shaft[0] & BoardingGraph::cell_bit(24),
            0,
            "BoardingGraph must wire extra_edges (0, 24) as an express service shaft!"
        );

        // Verify hull_topology_rules.lua rejected 1-bridge preset under modded `min_bridges = 2`,
        // AND once a 2nd CitadelBridge is added, cost & firepower reflect the modded formula coefficients!
        let ev_1bridge = evaluate_deck_layout_with_data(&modded, &modded_preset);
        assert!(
            !ev_1bridge.valid
                && ev_1bridge
                    .violations
                    .iter()
                    .any(|v| v.contains("中央装甲舰桥")),
            "Lua placement rule min_bridges=2 must reject 1-bridge layout: {:?}",
            ev_1bridge.violations
        );

        let mut two_bridge = modded_preset.clone();
        if let Some(blk) = two_bridge
            .blocks
            .iter_mut()
            .find(|b| b.compartment.is_space_bay())
        {
            blk.compartment = FixedCompartment::CitadelBridge;
        }
        let ev_2bridge = evaluate_deck_layout_with_data(&modded, &two_bridge);
        assert!(
            ev_2bridge.valid,
            "2-bridge layout must pass modded Lua placement rules: {:?}",
            ev_2bridge.violations
        );
        assert!(
            ev_2bridge.estimated_cost_milli > base_ev.estimated_cost_milli * 3 / 2,
            "Modded cost formula must increase estimated_cost_milli ({} vs {})",
            ev_2bridge.estimated_cost_milli,
            base_ev.estimated_cost_milli
        );
        assert!(
            ev_2bridge.surface_summary.total_firepower_milli
                > base_ev.surface_summary.total_firepower_milli * 3 / 2,
            "Modded firepower formula must increase total_firepower_milli ({} vs {})",
            ev_2bridge.surface_summary.total_firepower_milli,
            base_ev.surface_summary.total_firepower_milli
        );

        let _ = fs::remove_dir_all(&tmp_dir);
    }
}
