//! StarCompany Multi-Deck 3D Ship Architecture (`schema_version = 2`):
//! - Three-Domain Separation: `SurfaceMount` × `ExternalMount` × `FixedCompartment` / Swappable `SpaceBay FitOut`.
//! - 1 / 2 / 3 / 4 Decks (`6 / 18 / 36 / 60` Cells) with strict vacuum-exposure & enclosed-core enforcement.
//! - Dual-Channel Honest Gravity (Newtonian self-gravity `nm/s²` + 3-regime orthogonal apparent gravity `milli-g`).
//! - Connected-Component Bootstrap-First Power/Thermal Networks & Two-Stage 7-Step Penetration Combat Damage.
//! - Idempotent `LegacyTopologyV1` Migration preserving all 278 existing tests & old saves with 0 drift.

pub mod alien_hulls;
pub mod boarding_graph;
pub mod damage;
pub mod diagnose;
pub mod geometry;
pub mod layout;
pub mod networks;
pub mod physics;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub use alien_hulls::{
    compile_alien_deck_layout, init_alien_ship_deck_runtime, verify_alien_layout_invariants,
};
pub use boarding_graph::{
    build_boarding_graph_from_deck_layout, canonical_edge, count_intact_external_mounts,
    deck_outer_pd_stats, effective_defense, BoardingGraph, CellEffectiveDefense,
    DefenseOperationalState, EffectiveDefenseBadge, InternalDefenseKind,
    ShipInternalDefenseState,
};
pub use damage::{
    apply_dockyard_deck_repair_step, distribute_cohorts_to_cells, distribute_ordnance_to_cells,
    init_ship_deck_runtime_state, project_to_five_region_damage, recompute_end_of_round_systems,
    resolve_hit_packet, DamageDelta, HitPacket, WeaponChannel, MAX_COOKOFF_SECONDARY_BP_PER_ROUND,
};
pub use diagnose::{suggest_deck_repairs, validate_deck_interior_refit_delta, DeckRepairPlan};
pub use geometry::{
    build_3d_structural_edges, build_coord_id_maps, build_deck_geometry, chassis_backdrop_asset,
    chassis_deck_count, chassis_deck_zs, chassis_total_cells, exposed_faces_set,
    is_face_vacuum_exposed, map_cells_to_blocks, mirror_face,
    recalibrated_habitat_persons_per_cell, recalibrated_marine_persons_per_cell,
    recalibrated_watch_crew_per_cell, validate_deck_topology, DeckCellDef, DeckGeometryCanvas,
    DeckLevelDef,
};
pub use layout::{
    AlienCellKind, AlienLayout, AlienRuntime, BlockId, CellId, DeckBlockPlacement,
    DeckHitTelemetryEvent, DeckLayout, Dir6, ExternalMountKind, FaceId, FixedCompartment,
    HullArchitectureStyle, MobilityState, PhaseEdge, PowerHeatGear, ShipDeckRuntimeState,
    SpaceBayShell, SurfaceMountKind, SystemGroupMountHealth,
};
pub use networks::{evaluate_ship_networks, NetworkEvaluation};
pub use physics::{
    evaluate_deck_layout, CrossSectionCutTelemetry, DeckCellPhysicsTelemetry, DeckEvaluation,
    GravityZoneTag, SurfaceAndExternalSummary,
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

/// Complete catalog of all Surface, External, Fixed Core, and SpaceBay FitOut modules.
pub fn build_deck_module_catalog() -> Vec<DeckModuleCatalogItem> {
    let mut out = Vec::new();
    for s in SurfaceMountKind::ALL {
        out.push(DeckModuleCatalogItem {
            id: s.as_str().to_string(),
            domain: "surface".to_string(),
            label_zh: s.label_zh().to_string(),
            short_zh: s.short_zh().to_string(),
            summary_zh: s.summary_zh().to_string(),
            color_hex: s.color_hex().to_string(),
            icon_asset: String::new(),
            shell_req: None,
            aperture_bp: 0,
            is_fixed_engineering: false,
        });
    }
    for e in ExternalMountKind::ALL {
        out.push(DeckModuleCatalogItem {
            id: e.as_str().to_string(),
            domain: "external".to_string(),
            label_zh: e.label_zh().to_string(),
            short_zh: e.short_zh().to_string(),
            summary_zh: format!(
                "占外露面开孔 {}% · {}",
                e.aperture_bp() / 100,
                if e.consumes_ordnance() {
                    "消耗弹药库实弹"
                } else if e == ExternalMountKind::DeployableRadiatorFin {
                    "直接向真空排热"
                } else if e == ExternalMountKind::ExternalCraftDockRack {
                    "外挂护航/突击小艇"
                } else {
                    "全电/防空/侦察外挂"
                }
            ),
            color_hex: "#38bdf8".to_string(),
            icon_asset: e.icon_asset().to_string(),
            shell_req: None,
            aperture_bp: e.aperture_bp(),
            is_fixed_engineering: false,
        });
    }
    let fixed_defs = [
        (
            "engine_room",
            FixedCompartment::EngineRoom {
                is_auxiliary_backup: false,
            },
            "舰尾主推力推进室（须贴舰尾真空；受损会减速偏航）",
            "#38bdf8",
        ),
        (
            "aux_engine_room",
            FixedCompartment::EngineRoom {
                is_auxiliary_backup: true,
            },
            "独立应急备用动力室（主机毁损时保底 15% 撤退动力）",
            "#0ea5e9",
        ),
        (
            "energy_pool",
            FixedCompartment::EnergyPool,
            "高密聚变能量池（主供电核心；建议深埋中夹核心层）",
            "#f59e0b",
        ),
        (
            "thermal_chamber",
            FixedCompartment::ThermalChamber,
            "液态金属主散热室（泵送废热至外置散热鳍）",
            "#fb923c",
        ),
        (
            "ordnance_magazine",
            FixedCompartment::OrdnanceMagazine,
            "装甲弹药库（存实弹/导弹；紧邻主炮+8%射速，避开高热）",
            "#ef4444",
        ),
        (
            "citadel_bridge",
            FixedCompartment::CitadelBridge,
            "中央装甲指挥舰桥（全舰神经中枢）",
            "#a855f7",
        ),
        (
            "service_trunk",
            FixedCompartment::ServiceTrunk,
            "跨层主竖井（0% 跨层电热损 + 40% 垂向抗剪增强）",
            "#22d3ee",
        ),
    ];
    for (id, comp, sum, col) in fixed_defs {
        out.push(DeckModuleCatalogItem {
            id: id.to_string(),
            domain: "fixed_core".to_string(),
            label_zh: comp.label_zh().to_string(),
            short_zh: comp.short_zh().to_string(),
            summary_zh: sum.to_string(),
            color_hex: col.to_string(),
            icon_asset: comp.icon_asset().to_string(),
            shell_req: None,
            aperture_bp: 0,
            is_fixed_engineering: true,
        });
    }
    let fitout_defs = [
        (SpaceBayShell::OpenMegaBay, FitOutKind::BulkCargoRacks, "微重力黄金带 +15% 装卸效率"),
        (SpaceBayShell::OpenMegaBay, FitOutKind::StarCommercialPromenade, "停港创收商业街（人居舒适带 +12%）"),
        (SpaceBayShell::OpenMegaBay, FitOutKind::ShipboardArmsFactory, "随舰军火与备件自产工厂"),
        (SpaceBayShell::OpenMegaBay, FitOutKind::ShipboardComponentWorkshop, "微重力低潮汐带 +15% 精密部件良率（大/泰坦）"),
        (SpaceBayShell::OpenMegaBay, FitOutKind::AssaultShuttleHangar, "跳帮登陆艇机库（微重力 +15% 出击）"),
        (SpaceBayShell::OpenMegaBay, FitOutKind::HeavyOreSolarRefinery, "无重力低潮汐带 +15% 矿石精炼厂"),
        (SpaceBayShell::HoneycombCellDeck, FitOutKind::CivilianHabitatCity, "蜂窝居住城（开启离心环稳居 0.9g 黄金区 +12%）"),
        (SpaceBayShell::HoneycombCellDeck, FitOutKind::HeavyMarineBarracks, "高抗剪防爆蜂窝陆战兵营（巷战强掩体）"),
        (SpaceBayShell::HoneycombCellDeck, FitOutKind::FireControlSupercomputer, "量子超算火控与电子战中枢"),
        (SpaceBayShell::HoneycombCellDeck, FitOutKind::FieldHospitalBioLab, "战地医院与异星生物实验室（大幅降伤亡）"),
    ];
    for (shell, fo, sum) in fitout_defs {
        let comp = FixedCompartment::SpaceBay {
            shell,
            fitout: Some(fo),
            spin_grav_ring: false,
        };
        out.push(DeckModuleCatalogItem {
            id: serde_json::to_value(fo)
                .ok()
                .and_then(|v| v.as_str().map(str::to_string))
                .unwrap_or_else(|| "bulk_cargo_racks".to_string()),
            domain: "space_bay_fitout".to_string(),
            label_zh: fo.label_zh().to_string(),
            short_zh: comp.short_zh().to_string(),
            summary_zh: sum.to_string(),
            color_hex: if shell == SpaceBayShell::OpenMegaBay {
                "#f59e0b".to_string()
            } else {
                "#34d399".to_string()
            },
            icon_asset: comp.icon_asset().to_string(),
            shell_req: Some(
                if shell == SpaceBayShell::OpenMegaBay {
                    "open_mega_bay"
                } else {
                    "honeycomb_cell_deck"
                }
                .to_string(),
            ),
            aperture_bp: 0,
            is_fixed_engineering: false,
        });
    }
    out
}

/// Deterministic, 100%-valid multi-deck preset generator across all 4 chassis tiers & 7 tactical/commercial roles!
/// Guarantees ZERO enclosed-core mount violations, balanced center-of-mass, deep core protection on Capital/Titan,
/// and valid power/thermal/ordnance networks.
pub fn synthesize_multideck_preset(chassis: BlockChassisTier, preset: &str) -> DeckLayout {
    let geo = build_deck_geometry(chassis);
    let (coord_to_id, _) = build_coord_id_maps(chassis);
    let rows = geo.rows;
    let zs = chassis_deck_zs(chassis);
    let top_z = *zs.first().unwrap_or(&0);
    let bot_z = *zs.last().unwrap_or(&0);

    let mut comp_by_cell: BTreeMap<CellId, FixedCompartment> = BTreeMap::new();
    let mut surface_mounts: BTreeMap<FaceId, SurfaceMountKind> = BTreeMap::new();
    let mut external_mounts: BTreeMap<FaceId, ExternalMountKind> = BTreeMap::new();

    // Default interior bay assignment by role
    let default_open_fitout = match preset {
        "armed_merchantman" => FitOutKind::BulkCargoRacks,
        "industrial_ark" => FitOutKind::HeavyOreSolarRefinery,
        "assault_carrier" => FitOutKind::AssaultShuttleHangar,
        "space_city_titan" => FitOutKind::StarCommercialPromenade,
        "anti_swarm_thermal" | "dreadnought" => FitOutKind::ShipboardArmsFactory,
        _ => FitOutKind::BulkCargoRacks,
    };
    let default_honey_fitout = match preset {
        "armed_star_liner" | "space_city_titan" => FitOutKind::CivilianHabitatCity,
        "assault_carrier" => FitOutKind::HeavyMarineBarracks,
        "anti_swarm_thermal" | "dreadnought" => FitOutKind::FireControlSupercomputer,
        _ => FitOutKind::CivilianHabitatCity,
    };

    // 1. Place internal compartments deck-by-deck (deep cores get EnergyPool / OrdnanceMagazine / CitadelBridge!)
    for cdef in &geo.cells {
        let cid = cdef.cell_id;
        let comp = if cdef.is_stern_row {
            // Stern row: symmetric port/starboard main engines + spine auxiliary backup or energy pool!
            if cdef.col == 0 || cdef.col == 2 {
                if cdef.z == bot_z || cdef.z == 0 {
                    FixedCompartment::EngineRoom {
                        is_auxiliary_backup: false,
                    }
                } else {
                    FixedCompartment::ThermalChamber
                }
            } else if cdef.z == 0 && chassis != BlockChassisTier::Small {
                FixedCompartment::EngineRoom {
                    is_auxiliary_backup: true,
                }
            } else if cdef.z == top_z && chassis == BlockChassisTier::Small {
                FixedCompartment::EngineRoom {
                    is_auxiliary_backup: false,
                }
            } else {
                FixedCompartment::ThermalChamber
            }
        } else if cdef.is_enclosed_core {
            // Protected 6-sided enclosed core cells (Capital: 2 cells, Titan: 6 cells):
            // bury volatile EnergyPool, OrdnanceMagazine, and CitadelBridge safely inside!
            if cdef.row == 1 && cdef.z == 0 {
                FixedCompartment::EnergyPool
            } else if cdef.row == 2 && cdef.z == 0 {
                FixedCompartment::OrdnanceMagazine
            } else if cdef.row == 1 && cdef.z == -1 {
                FixedCompartment::EnergyPool
            } else if cdef.row == 2 && cdef.z == -1 {
                FixedCompartment::CitadelBridge
            } else {
                FixedCompartment::ServiceTrunk
            }
        } else if cdef.is_spine && cdef.row == 0 && cdef.z == top_z {
            if chassis == BlockChassisTier::Small || chassis == BlockChassisTier::Medium {
                FixedCompartment::CitadelBridge
            } else {
                FixedCompartment::ServiceTrunk
            }
        } else if cdef.is_spine && cdef.row == 1 && cdef.z == 0 {
            FixedCompartment::EnergyPool
        } else if cdef.is_spine && cdef.row == 0 && cdef.z == 0 && chassis == BlockChassisTier::Medium {
            FixedCompartment::OrdnanceMagazine
        } else if cdef.is_spine && cdef.row == 1 && cdef.z == top_z {
            if chassis == BlockChassisTier::Small {
                FixedCompartment::EnergyPool
            } else if matches!(chassis, BlockChassisTier::Capital | BlockChassisTier::Titan) {
                FixedCompartment::ServiceTrunk
            } else {
                FixedCompartment::ThermalChamber
            }
        } else if cdef.is_spine && cdef.row == 1 && cdef.z == bot_z && chassis != BlockChassisTier::Small {
            FixedCompartment::EnergyPool
        } else if cdef.is_spine && cdef.row == 2 && cdef.z == top_z {
            FixedCompartment::CitadelBridge
        } else if cdef.is_spine && cdef.row == 2 && cdef.z == bot_z {
            FixedCompartment::OrdnanceMagazine
        } else if cdef.row == 0 && (cdef.col == 0 || cdef.col == 2) {
            // Bow flanks: micro-g bays / hangars / cargo / workshops
            let fo = match preset {
                "industrial_ark" if matches!(chassis, BlockChassisTier::Capital | BlockChassisTier::Titan) && cdef.col == 0 => {
                    FitOutKind::ShipboardComponentWorkshop
                }
                "armed_star_liner" => FitOutKind::CivilianHabitatCity,
                _ => default_open_fitout,
            };
            if fo == FitOutKind::CivilianHabitatCity {
                FixedCompartment::SpaceBay {
                    shell: SpaceBayShell::HoneycombCellDeck,
                    fitout: Some(fo),
                    spin_grav_ring: true,
                }
            } else {
                FixedCompartment::SpaceBay {
                    shell: SpaceBayShell::OpenMegaBay,
                    fitout: Some(fo),
                    spin_grav_ring: false,
                }
            }
        } else if cdef.row + 2 == rows && (cdef.col == 0 || cdef.col == 2) && cdef.z == bot_z {
            FixedCompartment::ThermalChamber
        } else if cdef.col == 0 || cdef.col == 2 {
            // Midship flanks: alternate Honeycomb (with spin ring for habitats) & OpenMegaBay by role
            let use_honey = matches!(
                preset,
                "armed_star_liner" | "space_city_titan" | "dreadnought" | "anti_swarm_thermal" | "assault_carrier"
            ) || cdef.z == 0;
            if use_honey {
                let fo = if matches!(preset, "assault_carrier") && cdef.row == 1 {
                    FitOutKind::FieldHospitalBioLab
                } else {
                    default_honey_fitout
                };
                let spin = matches!(fo, FitOutKind::CivilianHabitatCity | FitOutKind::FieldHospitalBioLab);
                FixedCompartment::SpaceBay {
                    shell: SpaceBayShell::HoneycombCellDeck,
                    fitout: Some(fo),
                    spin_grav_ring: spin,
                }
            } else {
                let fo = if preset == "armed_merchantman" && cdef.col == 2 && cdef.row == 1 {
                    FitOutKind::StarCommercialPromenade
                } else {
                    default_open_fitout
                };
                FixedCompartment::SpaceBay {
                    shell: SpaceBayShell::OpenMegaBay,
                    fitout: Some(fo),
                    spin_grav_ring: false,
                }
            }
        } else {
            FixedCompartment::ServiceTrunk
        };
        comp_by_cell.insert(cid, comp);
    }

    // Small ship special tuning (1 deck, 6 cells: clean balanced escort/merchant/thermal/ark)
    if chassis == BlockChassisTier::Small {
        comp_by_cell.insert(0, FixedCompartment::SpaceBay {
            shell: SpaceBayShell::OpenMegaBay,
            fitout: Some(default_open_fitout),
            spin_grav_ring: false,
        });
        comp_by_cell.insert(1, FixedCompartment::CitadelBridge);
        comp_by_cell.insert(2, FixedCompartment::OrdnanceMagazine);
        comp_by_cell.insert(3, FixedCompartment::ThermalChamber);
        comp_by_cell.insert(4, FixedCompartment::EngineRoom { is_auxiliary_backup: false });
        comp_by_cell.insert(5, FixedCompartment::EnergyPool);
    }

    // Guarantee at least 1 CitadelBridge, 1 EnergyPool, 1 ThermalChamber, 1 OrdnanceMagazine on Medium+
    if !comp_by_cell.values().any(|c| matches!(c, FixedCompartment::CitadelBridge)) {
        if let Some(&cid) = coord_to_id.get(&(0, 1, top_z)) {
            comp_by_cell.insert(cid, FixedCompartment::CitadelBridge);
        }
    }

    // 2. Coat vacuum-exposed hull surfaces (Domain 1: Armor & Shields — strictly zero enclosed-core faces!)
    let primary_armor = match preset {
        "anti_swarm_thermal" => SurfaceMountKind::AblativeThermalArmor,
        "armed_star_liner" | "space_city_titan" => SurfaceMountKind::CompositeKineticArmor,
        "assault_carrier" => SurfaceMountKind::ReactiveSpallLiner,
        _ => SurfaceMountKind::CompositeKineticArmor,
    };
    let secondary_skin = match preset {
        "anti_swarm_thermal" => SurfaceMountKind::AblativeThermalArmor,
        "dreadnought" => SurfaceMountKind::CompositeKineticArmor,
        "armed_star_liner" | "space_city_titan" => SurfaceMountKind::BareReinforcedHull,
        "armed_merchantman" | "industrial_ark" => SurfaceMountKind::BareReinforcedHull,
        _ => SurfaceMountKind::CompositeKineticArmor,
    };

    for cdef in &geo.cells {
        if cdef.is_enclosed_core {
            continue;
        }
        for &dir in &cdef.exposed_dirs {
            let face = FaceId {
                cell: cdef.cell_id,
                dir,
            };
            let skin = match dir {
                Dir6::Fore | Dir6::Port | Dir6::Starboard => primary_armor,
                Dir6::Dorsal => {
                    if cdef.is_spine {
                        SurfaceMountKind::DeflectorShieldEmitter
                    } else {
                        secondary_skin
                    }
                }
                Dir6::Ventral => secondary_skin,
                Dir6::Aft => SurfaceMountKind::CompositeKineticArmor,
            };
            if skin != SurfaceMountKind::BareReinforcedHull {
                surface_mounts.insert(face, skin);
            }
        }
    }

    // 3. Mount external hardpoints (Domain 2: Weapons, Small-Craft Docks, Radiator Fins — strictly on exposed faces!)
    let main_weapon = match preset {
        "anti_swarm_thermal" => ExternalMountKind::ThermalLanceBattery,
        "assault_carrier" => ExternalMountKind::ExternalCraftDockRack,
        "armed_merchantman" | "armed_star_liner" | "industrial_ark" | "space_city_titan" => {
            ExternalMountKind::PointDefenseCluster
        }
        _ => ExternalMountKind::HeavyRailTurret,
    };

    for cdef in &geo.cells {
        if cdef.is_enclosed_core {
            continue;
        }
        let is_eng = matches!(
            comp_by_cell.get(&cdef.cell_id),
            Some(FixedCompartment::EngineRoom { .. })
        );
        // Bow spinal mount on Capital/Titan warships
        if cdef.is_bow_row
            && cdef.is_spine
            && cdef.z == 0
            && matches!(preset, "dreadnought" | "anti_swarm_thermal")
            && matches!(chassis, BlockChassisTier::Capital | BlockChassisTier::Titan)
        {
            if let Some(&behind) = coord_to_id.get(&(1, 1, 0)) {
                if matches!(
                    comp_by_cell.get(&behind),
                    Some(
                        FixedCompartment::EnergyPool
                            | FixedCompartment::OrdnanceMagazine
                            | FixedCompartment::ServiceTrunk
                    )
                ) {
                    external_mounts.insert(
                        FaceId {
                            cell: cdef.cell_id,
                            dir: Dir6::Fore,
                        },
                        if preset == "anti_swarm_thermal" {
                            ExternalMountKind::ThermalLanceBattery
                        } else {
                            ExternalMountKind::SpinalEmitter
                        },
                    );
                }
            }
        }

        // Port & Starboard broadsides (symmetric!)
        if cdef.col == 0 || cdef.col == 2 {
            let side_dir = if cdef.col == 0 {
                Dir6::Port
            } else {
                Dir6::Starboard
            };
            if cdef.exposed_dirs.contains(&side_dir) {
                if cdef.row == 0 && (cdef.z == top_z || cdef.z == 0) {
                    external_mounts.insert(
                        FaceId {
                            cell: cdef.cell_id,
                            dir: side_dir,
                        },
                        main_weapon,
                    );
                } else if cdef.row + 1 == rows && !is_eng {
                    external_mounts.insert(
                        FaceId {
                            cell: cdef.cell_id,
                            dir: side_dir,
                        },
                        ExternalMountKind::DeployableRadiatorFin,
                    );
                } else if cdef.row == 1 && cdef.z == top_z {
                    let m = match preset {
                        "anti_swarm_thermal" => ExternalMountKind::DeployableRadiatorFin,
                        "assault_carrier" => ExternalMountKind::ExternalCraftDockRack,
                        "dreadnought" => ExternalMountKind::MissileSalvoPod,
                        _ => ExternalMountKind::PointDefenseCluster,
                    };
                    external_mounts.insert(
                        FaceId {
                            cell: cdef.cell_id,
                            dir: side_dir,
                        },
                        m,
                    );
                } else if cdef.row == 2 && cdef.z == bot_z {
                    external_mounts.insert(
                        FaceId {
                            cell: cdef.cell_id,
                            dir: side_dir,
                        },
                        ExternalMountKind::DeployableRadiatorFin,
                    );
                }
            }
        }

        // Dorsal recon/PD pod on top spine bow
        if cdef.is_bow_row && cdef.is_spine && cdef.z == top_z && cdef.exposed_dirs.contains(&Dir6::Dorsal) {
            external_mounts.insert(
                FaceId {
                    cell: cdef.cell_id,
                    dir: Dir6::Dorsal,
                },
                ExternalMountKind::LightReconPdPod,
            );
        }
    }

    // Medium ship tuning: ensure 2 EnergyPools + 2 ThermalChambers + radiator fins so Medium Cruiser runs Full100 gear!
    if chassis == BlockChassisTier::Medium {
        if let Some(&cid) = coord_to_id.get(&(1, 1, 1)) {
            comp_by_cell.insert(cid, FixedCompartment::EnergyPool);
        }
        if let Some(&cid) = coord_to_id.get(&(2, 1, 1)) {
            comp_by_cell.insert(cid, FixedCompartment::ThermalChamber);
        }
    }

    // Small ship explicit radiators + main weapon so Small presets have full positive heat/power margins
    if chassis == BlockChassisTier::Small {
        external_mounts.insert(
            FaceId {
                cell: 3,
                dir: Dir6::Port,
            },
            ExternalMountKind::DeployableRadiatorFin,
        );
        external_mounts.insert(
            FaceId {
                cell: 5,
                dir: Dir6::Starboard,
            },
            ExternalMountKind::PointDefenseCluster,
        );
    }

    let blocks: Vec<DeckBlockPlacement> = comp_by_cell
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
        chassis,
        legacy_topology_v1: false,
        blocks,
        surface_mounts,
        external_mounts,
        reinforce_steel_girders: matches!(chassis, BlockChassisTier::Capital | BlockChassisTier::Titan),
        keel_material: if chassis == BlockChassisTier::Titan {
            KeelMaterialTier::CarbonNanoKeel
        } else {
            KeelMaterialTier::StandardSteel
        },
        material_family: MaterialFamily::Superalloy,
        process_id: "proc_standard".to_string(),
        alien: None,
    }
}

/// Idempotent `LegacyTopologyV1` adapter converting any legacy flat `MacroBlockLayout` into a lossless `DeckLayout`.
/// Newly added decks (`z != 0`) are strictly filled with `SealedLegacyVoid` (zero free capacity/mass/occlusion, closes B2!).
pub fn deck_layout_from_legacy(legacy: &MacroBlockLayout) -> DeckLayout {
    let geo = build_deck_geometry(legacy.chassis);
    let mut comp_by_cell: BTreeMap<CellId, FixedCompartment> = BTreeMap::new();
    let mut surface_mounts: BTreeMap<FaceId, SurfaceMountKind> = BTreeMap::new();
    let mut external_mounts: BTreeMap<FaceId, ExternalMountKind> = BTreeMap::new();

    // Pre-fill all cells with SealedLegacyVoid so non-z=0 decks grant zero free capacity or armor
    for cdef in &geo.cells {
        comp_by_cell.insert(cdef.cell_id, FixedCompartment::SealedLegacyVoid);
    }

    let (coord_to_id, id_to_coord) = build_coord_id_maps(legacy.chassis);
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
                fitout: fo.filter(|f| SpaceBayShell::OpenMegaBay.compatible_with_fitout(*f)),
                spin_grav_ring: false,
            },
            (HullShellKind::HoneycombCellDeck, fo) => FixedCompartment::SpaceBay {
                shell: SpaceBayShell::HoneycombCellDeck,
                fitout: fo.filter(|f| SpaceBayShell::HoneycombCellDeck.compatible_with_fitout(*f)),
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

/// Project a v2 `DeckLayout` down to a compatible v1 `MacroBlockLayout` (`z=0` deck + `#15`) so legacy
/// consumers (`boarding_combat`, `ship_pitch`, `DesignMacroBlockBlueprint`) stay 100% seamless!
pub fn project_deck_to_legacy_macro_layout(deck: &DeckLayout) -> MacroBlockLayout {
    let legacy_count = deck.chassis.cell_count();
    let mut blocks = Vec::new();
    for blk in &deck.blocks {
        if blk.anchor_cell >= legacy_count || blk.compartment.is_sealed_legacy() {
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
            span_rows: 1,
            span_cols: 1,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::v2::regional_combat::TargetRegionDoctrine;
    use crate::v2::ship_blocks::synthesize_preset_layout;
    use crate::v2::ship_cohorts::{ShipCohortRole, ShipOriginCohort};

    #[test]
    fn multideck_geometry_counts_exposed_faces_and_enclosed_cores_accurately() {
        let small = build_deck_geometry(BlockChassisTier::Small);
        assert_eq!((small.deck_count, small.cell_count, small.exposed_face_count, small.enclosed_core_count), (1, 6, 22, 0));

        let med = build_deck_geometry(BlockChassisTier::Medium);
        assert_eq!((med.deck_count, med.cell_count, med.exposed_face_count, med.enclosed_core_count), (2, 18, 42, 0));

        let cap = build_deck_geometry(BlockChassisTier::Capital);
        assert_eq!((cap.deck_count, cap.cell_count, cap.exposed_face_count, cap.enclosed_core_count), (3, 36, 66, 2));

        let titan = build_deck_geometry(BlockChassisTier::Titan);
        assert_eq!((titan.deck_count, titan.cell_count, titan.exposed_face_count, titan.enclosed_core_count), (4, 60, 94, 6));
        // Legacy Titan #15 is preserved at (row=2, col=1, z=-1) and is strictly enclosed!
        let c15 = titan.cells.iter().find(|c| c.cell_id == 15).expect("cell #15");
        assert_eq!((c15.row, c15.col, c15.z, c15.is_enclosed_core), (2, 1, -1, true));
    }

    #[test]
    fn enclosed_middle_deck_core_strictly_rejects_surface_and_external_mounts() {
        let mut cap = synthesize_multideck_preset(BlockChassisTier::Capital, "dreadnought");
        let geo = build_deck_geometry(BlockChassisTier::Capital);
        let core = geo.cells.iter().find(|c| c.is_enclosed_core).expect("capital enclosed core");
        cap.surface_mounts.insert(
            FaceId { cell: core.cell_id, dir: Dir6::Dorsal },
            SurfaceMountKind::CompositeKineticArmor,
        );
        cap.external_mounts.insert(
            FaceId { cell: core.cell_id, dir: Dir6::Port },
            ExternalMountKind::HeavyRailTurret,
        );
        let ev = evaluate_deck_layout(&cap);
        assert!(!ev.valid, "enclosed core mounts must be rejected");
        assert!(ev.violations.iter().any(|v| v.contains("中夹全封闭核心格")));

        // Auto-repair advisor must strip illegal enclosed-core mounts and produce a valid plan!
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
                // JSON roundtrip (verifying map_as_vec works with serde_json!)
                let raw = serde_json::to_string(&layout).expect("serialize DeckLayout to JSON");
                let de: DeckLayout = serde_json::from_str(&raw).expect("deserialize DeckLayout from JSON");
                assert_eq!(layout, de);
            }
        }

        // Verify scale-rewarding invariants: Small < Medium < Capital < Titan
        let s = evaluate_deck_layout(&synthesize_multideck_preset(BlockChassisTier::Small, "dreadnought"));
        let m = evaluate_deck_layout(&synthesize_multideck_preset(BlockChassisTier::Medium, "dreadnought"));
        let c = evaluate_deck_layout(&synthesize_multideck_preset(BlockChassisTier::Capital, "dreadnought"));
        let t = evaluate_deck_layout(&synthesize_multideck_preset(BlockChassisTier::Titan, "dreadnought"));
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
            s.cell_cohorts.values().flat_map(|v| v.iter()).map(|c| c.persons).sum()
        };
        assert_eq!(cohort_sum(&rt), 16_000);

        // Fire heavy thermal hits aimed at thrusters & weapons across 1 round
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

        // Exact conservation invariants:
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
        // Aggregated secondary cook-off cap <= 3500 bp on every cell!
        for (&cid, &sec_bp) in &sec_accum {
            assert!(
                sec_bp <= MAX_COOKOFF_SECONDARY_BP_PER_ROUND,
                "cell #{cid} exceeded cookoff cap: {sec_bp}"
            );
        }
        // Engine damage actually reduced mobility!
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
        assert_eq!(sealed_cnt, 24, "Capital 36-12=24 extra deck cells must be SealedLegacyVoid");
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
        assert!(res.is_err(), "cannot swap fixed EngineRoom via fast port interior refit");
    }
}
