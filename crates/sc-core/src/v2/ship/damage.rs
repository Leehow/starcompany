//! Pure-Integer Two-Stage Combat Penetration, Per-Compartment Functional Damage,
//! Single-Deduction Inventory & `OriginCohort` Conservation, Non-Recursive Aggregated Cook-Off,
//! Unified `MobilityState`, and Read-Only 5-Region Projection (closes B3, B4, B5, B7, M3, M4).
//!
//! All shield channel multipliers, mount/armor deflection thresholds, bulkhead penetration
//! absorptions, magazine cook-off splash & attenuation, depressurization casualty rates,
//! aim-doctrine weights, mobility caps, and dockyard repair thresholds are read from
//! `BakedLutBank.baked_rules["/ship_damage/..."]` (baked from `data/v2/shipbuilding/alien_and_damage.json`
//! + `scripts/v2/formulas/baked_ship_damage.lua`), keeping `DailyLuaCalls == 0`.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::Arc;

use sc_v2_data::ops::lut::BakedLutBank;
use sc_v2_data::types::CompiledV2Data;
use serde::{Deserialize, Serialize};

use crate::v2::regional_combat::{
    DamageRegion, ShipRegionalDamageState, TargetRegionDoctrine, LIMP_HOME_SUBSYSTEM_THRESHOLD_BP,
    THRUSTER_IMMOBILIZED_THRESHOLD_BP,
};
use crate::v2::ship::geometry::{
    cached_chassis_geometry_with_data, CachedChassisGeometry, DeckGeometryCanvas,
};
use crate::v2::ship::layout::{
    CellId, DeckHitTelemetryEvent, DeckLayout, Dir6, ExternalMountKind, FaceId, FixedCompartment,
    MobilityState, PowerHeatGear, ShipDeckRuntimeState, SpaceBayShell, SurfaceMountKind,
    SystemGroupMountHealth,
};
use crate::v2::ship::networks::evaluate_ship_networks_baked;
use crate::v2::ship_blocks::{BlockChassisTier, FitOutKind};
use crate::v2::ship_cohorts::ShipOriginCohort;
use crate::v2::types::ComponentCategory;

/// Default maximum aggregated secondary cook-off blast damage on any single cell per round (closes M4!).
/// Runtime combat reads `/ship_damage/max_cookoff_secondary_bp_per_round` from `BakedLutBank`.
pub const MAX_COOKOFF_SECONDARY_BP_PER_ROUND: u16 = 3_500;

#[inline]
fn round_div_i128(n: i128, d: i128) -> i128 {
    if d <= 0 {
        return 0;
    }
    if n >= 0 {
        (n + d / 2) / d
    } else {
        (n - d / 2) / d
    }
}

#[inline]
fn chassis_idx(chassis: BlockChassisTier) -> usize {
    match chassis {
        BlockChassisTier::Small => 0,
        BlockChassisTier::Medium => 1,
        BlockChassisTier::Capital => 2,
        BlockChassisTier::Titan => 3,
    }
}

#[inline]
fn dir6_idx(dir: Dir6) -> usize {
    match dir {
        Dir6::Fore => 0,
        Dir6::Aft => 1,
        Dir6::Port => 2,
        Dir6::Starboard => 3,
        Dir6::Dorsal => 4,
        Dir6::Ventral => 5,
    }
}

#[inline]
fn surface_mount_idx(skin: SurfaceMountKind) -> usize {
    match skin {
        SurfaceMountKind::BareReinforcedHull => 0,
        SurfaceMountKind::CompositeKineticArmor => 1,
        SurfaceMountKind::AblativeThermalArmor => 2,
        SurfaceMountKind::DeflectorShieldEmitter => 3,
        SurfaceMountKind::StealthEcmSkin => 4,
        SurfaceMountKind::ReactiveSpallLiner => 5,
    }
}

#[inline]
fn external_mount_idx(ext: ExternalMountKind) -> usize {
    match ext {
        ExternalMountKind::HeavyRailTurret => 0,
        ExternalMountKind::SpinalEmitter => 1,
        ExternalMountKind::ThermalLanceBattery => 2,
        ExternalMountKind::MissileSalvoPod => 3,
        ExternalMountKind::PointDefenseCluster => 4,
        ExternalMountKind::ExternalCraftDockRack => 5,
        ExternalMountKind::DeployableRadiatorFin => 6,
        ExternalMountKind::LightReconPdPod => 7,
    }
}

#[inline]
fn fitout_idx(fo: FitOutKind) -> usize {
    match fo {
        FitOutKind::BulkCargoRacks => 0,
        FitOutKind::ShipboardArmsFactory => 1,
        FitOutKind::ShipboardComponentWorkshop => 2,
        FitOutKind::StarCommercialPromenade => 3,
        FitOutKind::AssaultShuttleHangar => 4,
        FitOutKind::HeavyOreSolarRefinery => 5,
        FitOutKind::CivilianHabitatCity => 6,
        FitOutKind::HeavyMarineBarracks => 7,
        FitOutKind::FireControlSupercomputer => 8,
        FitOutKind::FieldHospitalBioLab => 9,
        FitOutKind::FusionReactorCore => 10,
        FitOutKind::ArmoredCommandBridge => 11,
        FitOutKind::HeavyTurretOrSpinalMount => 12,
        FitOutKind::PointDefenseArray => 13,
        FitOutKind::ThermalRadiatorWing => 14,
        FitOutKind::MagneticTorchEngine => 15,
    }
}

const FIXED_COMP_VARIANTS: [FixedCompartment; 8] = [
    FixedCompartment::EngineRoom {
        is_auxiliary_backup: false,
    },
    FixedCompartment::EngineRoom {
        is_auxiliary_backup: true,
    },
    FixedCompartment::EnergyPool,
    FixedCompartment::ThermalChamber,
    FixedCompartment::OrdnanceMagazine,
    FixedCompartment::CitadelBridge,
    FixedCompartment::ServiceTrunk,
    FixedCompartment::SealedLegacyVoid,
];

#[inline]
fn fixed_comp_idx(comp: FixedCompartment) -> Option<usize> {
    match comp {
        FixedCompartment::EngineRoom {
            is_auxiliary_backup: false,
        } => Some(0),
        FixedCompartment::EngineRoom {
            is_auxiliary_backup: true,
        } => Some(1),
        FixedCompartment::EnergyPool => Some(2),
        FixedCompartment::ThermalChamber => Some(3),
        FixedCompartment::OrdnanceMagazine => Some(4),
        FixedCompartment::CitadelBridge => Some(5),
        FixedCompartment::ServiceTrunk => Some(6),
        FixedCompartment::SealedLegacyVoid => Some(7),
        FixedCompartment::SpaceBay { .. } => None,
    }
}

/// Pre-bundled per-`(bundle_hash, BakedLutBank)` damage rules and static enum tables
/// eliminating per-hit `luts.rule_i64` / `fast_json_pointer` / `format!` overhead.
struct ShipDamageRuleCache {
    max_recent_hit_events: usize,
    shield_mult_thermal_bp: i128,
    shield_mult_kinetic_bp: i128,
    shield_mult_missile_bp: i128,
    mount_armor_base: i128,
    mount_dmg_div_mult: i128,
    mount_dmg_min_bp: i128,
    mount_dmg_max_bp: i128,
    mount_missile_loss_den: i128,
    mount_residual_pct: i128,
    armor_scale_mult: i128,
    armor_min_skin_hp_bp: i128,
    armor_deflect_pen_mult: i128,
    armor_deflect_min_bp: i128,
    armor_skin_mit_min_bp: i128,
    armor_dmg_min_scale: i128,
    armor_dmg_div_mult: i128,
    armor_dmg_min_bp: i128,
    armor_dmg_max_bp: i128,
    armor_thick_stop_min_hp_bp: u16,
    armor_thick_stop_max_deflect_bp: i128,
    armor_thick_stop_residual_pct: i128,
    armor_telemetry_min_dmg_bp: u16,
    ray_max_depth: u8,
    ray_abs_honeycomb_bp: i128,
    ray_abs_citadel_bp: i128,
    ray_abs_open_bay_bp: i128,
    ray_abs_default_bp: i128,
    ray_cell_hp_scale_base: i128,
    ray_cell_dmg_div_mult: i128,
    ray_cell_dmg_min_bp: i128,
    ray_cell_dmg_max_bp: i128,
    ray_dirty_hp_quantum: u16,
    ray_overpen_hp_threshold_bp: u16,
    ray_next_cell_energy_den: i128,
    cookoff_hp_bp: u16,
    cookoff_ammo_div: i64,
    cookoff_raw_min: i64,
    cookoff_raw_max: i64,
    cookoff_atten_honey: i128,
    cookoff_atten_citadel: i128,
    cookoff_atten_default: i128,
    max_cookoff_sec_bp: u16,
    depress_breach_hp: u16,
    depress_open_first_cas_pct: i128,
    depress_open_first_min_bp: i128,
    depress_open_first_max_bp: i128,
    depress_sealed_cas_pct: i128,
    depress_sealed_min_bp: i128,
    depress_sealed_max_bp: i128,
    aim_w_base: u32,
    aim_w_thruster: u32,
    aim_w_weapons: u32,
    aim_w_pd: u32,
    aim_w_thermal: u32,
    aim_w_bridge: u32,
    aim_w_bal_mount: u32,
    mob_main_cap: i128,
    mob_aux_cap: i128,
    mob_aux_min_hp: i128,
    mob_asym_yaw_max_bp: i128,
    mob_min_avg_hull_bp: i128,
    mob_safe_thrust_pct: i32,
    mob_aux_escape_floor_bp: u16,
    mob_sku_damaged_threshold_bp: u16,
    thruster_immob_bp: u16,
    limp_home_subsys_bp: u16,
    clear_breach_hp: u16,
    clear_cookoff_hp: u16,
    chassis_mass_scale: [i128; 4],
    deck_face_shield_pool_milli: [[i64; 6]; 4],
    ext_aperture_bp: [u16; 8],
    ext_has_firepower: [bool; 8],
    ext_short_zh: [String; 8],
    ext_workshop_cat: [ComponentCategory; 8],
    skin_base_armor_points: [i128; 6],
    skin_resist_bp: [(i128, i128, i128); 6],
    skin_short_zh: [String; 6],
    skin_workshop_cat: [ComponentCategory; 6],
    dir_label_zh: [String; 6],
    fixed_workshop_cat: [ComponentCategory; 8],
    fitout_workshop_cat: [ComponentCategory; 16],
}

impl ShipDamageRuleCache {
    fn build(data: &CompiledV2Data, luts: &BakedLutBank) -> Self {
        let shield_face_mult = i128::from(data.i64_at(
            "/shipbuilding/modules_3d_catalog/physics_synthesis_3d/shield_face_mult",
            1,
        ));
        let deck_face_shield_pool_milli = std::array::from_fn(|ci| {
            let chassis = BlockChassisTier::ALL[ci];
            let shield_by_skin = luts
                .rule_at("/industry_daily/deck_face_shield_pool_milli")
                .and_then(|v| v.get(chassis.as_str()));
            let topo = data.hull_topologies.chassis.get(chassis.as_str());
            let scale_div = i128::from(
                topo.map(|t| t.deck_scale_divisor_bp)
                    .unwrap_or(10_000)
                    .max(1),
            );
            let fusion_gain = i128::from(topo.map(|t| t.fusion_scale_bp).unwrap_or(10_000));
            let raw_mass_scale = i128::from(data.i64_at(
                &format!(
                    "/shipbuilding/macro_blocks_and_presets/chassis_2d/{}/mass_scale",
                    chassis.as_str()
                ),
                1,
            ));
            std::array::from_fn(|si| {
                let skin = SurfaceMountKind::ALL[si];
                shield_by_skin
                    .and_then(|m| m.get(skin.as_str()))
                    .and_then(serde_json::Value::as_i64)
                    .unwrap_or_else(|| {
                        let base_sh = skin.base_shield_points_with_data(data);
                        if base_sh <= 0 {
                            0
                        } else {
                            (round_div_i128(base_sh * fusion_gain * raw_mass_scale, scale_div)
                                * shield_face_mult) as i64
                        }
                    })
            })
        });

        Self {
            max_recent_hit_events: luts
                .rule_i64("/ship_damage/dockyard_repair/max_recent_hit_events", 24)
                .max(1) as usize,
            shield_mult_thermal_bp: i128::from(
                luts.rule_i64("/ship_damage/shield_channel_mult_bp/thermal", 12_000),
            )
            .max(1),
            shield_mult_kinetic_bp: i128::from(
                luts.rule_i64("/ship_damage/shield_channel_mult_bp/kinetic", 8_500),
            )
            .max(1),
            shield_mult_missile_bp: i128::from(
                luts.rule_i64("/ship_damage/shield_channel_mult_bp/missile", 10_000),
            )
            .max(1),
            mount_armor_base: i128::from(
                luts.rule_i64("/ship_damage/mount_hit/mount_armor_base", 18_000),
            ),
            mount_dmg_div_mult: i128::from(
                luts.rule_i64("/ship_damage/mount_hit/dmg_div_mult", 8),
            )
            .max(1),
            mount_dmg_min_bp: i128::from(
                luts.rule_i64("/ship_damage/mount_hit/dmg_min_bp", 400),
            ),
            mount_dmg_max_bp: i128::from(
                luts.rule_i64("/ship_damage/mount_hit/dmg_max_bp", 10_000),
            ),
            mount_missile_loss_den: i128::from(
                luts.rule_i64("/ship_damage/mount_hit/missile_pod_ammo_loss_den", 20_000),
            )
            .max(1),
            mount_residual_pct: i128::from(
                luts.rule_i64("/ship_damage/mount_hit/residual_energy_pct", 45),
            ),
            armor_scale_mult: i128::from(
                luts.rule_i64("/ship_damage/armor_hit/scale_armor_mult", 1_200),
            ),
            armor_min_skin_hp_bp: i128::from(
                luts.rule_i64("/ship_damage/armor_hit/min_skin_hp_bp", 1_500),
            ),
            armor_deflect_pen_mult: i128::from(
                luts.rule_i64("/ship_damage/armor_hit/deflect_pen_mult", 3),
            ),
            armor_deflect_min_bp: i128::from(
                luts.rule_i64("/ship_damage/armor_hit/deflect_min_bp", 1_500),
            ),
            armor_skin_mit_min_bp: i128::from(
                luts.rule_i64("/ship_damage/armor_hit/skin_mit_min_bp", 1_000),
            ),
            armor_dmg_min_scale: i128::from(
                luts.rule_i64("/ship_damage/armor_hit/armor_dmg_min_scale", 5_000),
            ),
            armor_dmg_div_mult: i128::from(
                luts.rule_i64("/ship_damage/armor_hit/armor_dmg_div_mult", 14),
            )
            .max(1),
            armor_dmg_min_bp: i128::from(
                luts.rule_i64("/ship_damage/armor_hit/armor_dmg_min_bp", 150),
            ),
            armor_dmg_max_bp: i128::from(
                luts.rule_i64("/ship_damage/armor_hit/armor_dmg_max_bp", 6_500),
            ),
            armor_thick_stop_min_hp_bp: luts
                .rule_i64("/ship_damage/armor_hit/thick_stop_min_hp_bp", 3_000)
                as u16,
            armor_thick_stop_max_deflect_bp: i128::from(
                luts.rule_i64("/ship_damage/armor_hit/thick_stop_max_deflect_bp", 3_500),
            ),
            armor_thick_stop_residual_pct: i128::from(
                luts.rule_i64("/ship_damage/armor_hit/thick_stop_residual_pct", 20),
            ),
            armor_telemetry_min_dmg_bp: luts
                .rule_i64("/ship_damage/armor_hit/telemetry_min_dmg_bp", 800)
                as u16,
            ray_max_depth: luts
                .rule_i64("/ship_damage/ray_penetration/max_depth", 3)
                .clamp(1, 16) as u8,
            ray_abs_honeycomb_bp: i128::from(luts.rule_i64(
                "/ship_damage/ray_penetration/bulkhead_abs_honeycomb_bp",
                4_200,
            )),
            ray_abs_citadel_bp: i128::from(luts.rule_i64(
                "/ship_damage/ray_penetration/bulkhead_abs_citadel_energy_bp",
                3_600,
            )),
            ray_abs_open_bay_bp: i128::from(luts.rule_i64(
                "/ship_damage/ray_penetration/bulkhead_abs_open_bay_bp",
                1_200,
            )),
            ray_abs_default_bp: i128::from(luts.rule_i64(
                "/ship_damage/ray_penetration/bulkhead_abs_default_bp",
                2_500,
            )),
            ray_cell_hp_scale_base: i128::from(luts.rule_i64(
                "/ship_damage/ray_penetration/cell_hp_scale_base",
                24_000,
            )),
            ray_cell_dmg_div_mult: i128::from(
                luts.rule_i64("/ship_damage/ray_penetration/cell_dmg_div_mult", 10),
            )
            .max(1),
            ray_cell_dmg_min_bp: i128::from(
                luts.rule_i64("/ship_damage/ray_penetration/cell_dmg_min_bp", 120),
            ),
            ray_cell_dmg_max_bp: i128::from(
                luts.rule_i64("/ship_damage/ray_penetration/cell_dmg_max_bp", 8_500),
            ),
            ray_dirty_hp_quantum: luts
                .rule_i64("/ship_damage/ray_penetration/dirty_hp_quantum_bp", 2_000)
                .max(1) as u16,
            ray_overpen_hp_threshold_bp: luts
                .rule_i64("/ship_damage/ray_penetration/overpen_hp_threshold_bp", 3_500)
                as u16,
            ray_next_cell_energy_den: i128::from(luts.rule_i64(
                "/ship_damage/ray_penetration/next_cell_energy_den",
                20_000,
            ))
            .max(1),
            cookoff_hp_bp: luts.rule_i64("/ship_damage/cookoff/hp_threshold_bp", 3_000) as u16,
            cookoff_ammo_div: luts
                .rule_i64("/ship_damage/cookoff/ammo_splash_div", 4_000)
                .max(1),
            cookoff_raw_min: luts.rule_i64("/ship_damage/cookoff/raw_splash_min_bp", 800),
            cookoff_raw_max: luts.rule_i64("/ship_damage/cookoff/raw_splash_max_bp", 3_200),
            cookoff_atten_honey: i128::from(
                luts.rule_i64("/ship_damage/cookoff/atten_honeycomb_bp", 4_000),
            ),
            cookoff_atten_citadel: i128::from(
                luts.rule_i64("/ship_damage/cookoff/atten_citadel_bp", 5_000),
            ),
            cookoff_atten_default: i128::from(
                luts.rule_i64("/ship_damage/cookoff/atten_default_bp", 10_000),
            ),
            max_cookoff_sec_bp: luts
                .rule_i64(
                    "/ship_damage/max_cookoff_secondary_bp_per_round",
                    i64::from(MAX_COOKOFF_SECONDARY_BP_PER_ROUND),
                )
                .clamp(0, 10_000) as u16,
            depress_breach_hp: luts
                .rule_i64("/ship_damage/depressurization/breach_hp_threshold_bp", 4_500)
                as u16,
            depress_open_first_cas_pct: i128::from(
                luts.rule_i64("/ship_damage/depressurization/open_first_cas_pct", 45),
            ),
            depress_open_first_min_bp: i128::from(
                luts.rule_i64("/ship_damage/depressurization/open_first_min_bp", 300),
            ),
            depress_open_first_max_bp: i128::from(
                luts.rule_i64("/ship_damage/depressurization/open_first_max_bp", 3_500),
            ),
            depress_sealed_cas_pct: i128::from(
                luts.rule_i64("/ship_damage/depressurization/sealed_cas_pct", 18),
            ),
            depress_sealed_min_bp: i128::from(
                luts.rule_i64("/ship_damage/depressurization/sealed_min_bp", 80),
            ),
            depress_sealed_max_bp: i128::from(
                luts.rule_i64("/ship_damage/depressurization/sealed_max_bp", 1_400),
            ),
            aim_w_base: luts
                .rule_i64("/ship_damage/aim_doctrine_weights/base_weight", 10)
                .max(1) as u32,
            aim_w_thruster: luts
                .rule_i64("/ship_damage/aim_doctrine_weights/thruster_nozzles", 48)
                .max(1) as u32,
            aim_w_weapons: luts
                .rule_i64("/ship_damage/aim_doctrine_weights/weapon_mounts", 46)
                .max(1) as u32,
            aim_w_pd: luts
                .rule_i64(
                    "/ship_damage/aim_doctrine_weights/point_defense_airlocks",
                    42,
                )
                .max(1) as u32,
            aim_w_thermal: luts
                .rule_i64("/ship_damage/aim_doctrine_weights/thermal_power_trunk", 48)
                .max(1) as u32,
            aim_w_bridge: luts
                .rule_i64(
                    "/ship_damage/aim_doctrine_weights/command_bridge_sensors",
                    50,
                )
                .max(1) as u32,
            aim_w_bal_mount: luts
                .rule_i64("/ship_damage/aim_doctrine_weights/balanced_with_mount", 14)
                .max(1) as u32,
            mob_main_cap: i128::from(luts.rule_i64("/ship_damage/mobility/main_engine_cap", 120)),
            mob_aux_cap: i128::from(luts.rule_i64("/ship_damage/mobility/aux_engine_cap", 45)),
            mob_aux_min_hp: i128::from(
                luts.rule_i64("/ship_damage/mobility/aux_online_min_hp_bp", 2_500),
            ),
            mob_asym_yaw_max_bp: i128::from(
                luts.rule_i64("/ship_damage/mobility/asym_yaw_max_bp", 2_800),
            ),
            mob_min_avg_hull_bp: i128::from(
                luts.rule_i64("/ship_damage/mobility/min_avg_hull_bp", 1_500),
            ),
            mob_safe_thrust_pct: luts.rule_i64("/ship_damage/mobility/safe_thrust_pct", 115) as i32,
            mob_aux_escape_floor_bp: luts
                .rule_i64("/ship_damage/mobility/aux_escape_floor_bp", 1_500)
                as u16,
            mob_sku_damaged_threshold_bp: luts
                .rule_i64("/ship_damage/mobility/sku_damaged_threshold_bp", 7_000)
                as u16,
            thruster_immob_bp: luts
                .rule_i64(
                    "/regional/thresholds/thruster_immobilized_bp",
                    data.i64_at(
                        "/combat/naval_and_regional/regional_combat/thruster_immobilized_bp",
                        i64::from(THRUSTER_IMMOBILIZED_THRESHOLD_BP),
                    ),
                )
                .clamp(0, 10_000) as u16,
            limp_home_subsys_bp: luts
                .rule_i64(
                    "/regional/thresholds/limp_home_subsystem_bp",
                    data.i64_at(
                        "/combat/naval_and_regional/regional_combat/limp_home_subsystem_bp",
                        i64::from(LIMP_HOME_SUBSYSTEM_THRESHOLD_BP),
                    ),
                )
                .clamp(0, 10_000) as u16,
            clear_breach_hp: luts
                .rule_i64("/ship_damage/dockyard_repair/clear_breach_hp_bp", 7_500)
                as u16,
            clear_cookoff_hp: luts
                .rule_i64("/ship_damage/dockyard_repair/clear_cookoff_hp_bp", 9_000)
                as u16,
            chassis_mass_scale: std::array::from_fn(|i| {
                BlockChassisTier::ALL[i].mass_scale_with_data(data)
            }),
            deck_face_shield_pool_milli,
            ext_aperture_bp: std::array::from_fn(|i| {
                ExternalMountKind::ALL[i].aperture_bp_with_data(data)
            }),
            ext_has_firepower: std::array::from_fn(|i| {
                let fp = ExternalMountKind::ALL[i].firepower_profile_with_data(data);
                fp.0 + fp.1 + fp.2 > 0
            }),
            ext_short_zh: std::array::from_fn(|i| {
                ExternalMountKind::ALL[i].short_zh_with_data(data).to_string()
            }),
            ext_workshop_cat: std::array::from_fn(|i| {
                ExternalMountKind::ALL[i].workshop_category_with_data(data)
            }),
            skin_base_armor_points: std::array::from_fn(|i| {
                SurfaceMountKind::ALL[i].base_armor_points_with_data(data)
            }),
            skin_resist_bp: std::array::from_fn(|i| {
                SurfaceMountKind::ALL[i].resist_profile_bp_with_data(data)
            }),
            skin_short_zh: std::array::from_fn(|i| {
                SurfaceMountKind::ALL[i].short_zh_with_data(data).to_string()
            }),
            skin_workshop_cat: std::array::from_fn(|i| {
                SurfaceMountKind::ALL[i].workshop_category_with_data(data)
            }),
            dir_label_zh: std::array::from_fn(|i| Dir6::ALL[i].label_zh_with_data(data).to_string()),
            fixed_workshop_cat: std::array::from_fn(|i| {
                FIXED_COMP_VARIANTS[i].workshop_category_with_data(data)
            }),
            fitout_workshop_cat: std::array::from_fn(|i| {
                FixedCompartment::SpaceBay {
                    shell: SpaceBayShell::OpenMegaBay,
                    fitout: Some(FitOutKind::ALL[i]),
                    spin_grav_ring: false,
                }
                .workshop_category_with_data(data)
            }),
        }
    }

    #[inline]
    fn comp_workshop_category(&self, comp: FixedCompartment) -> ComponentCategory {
        if let Some(idx) = fixed_comp_idx(comp) {
            return self.fixed_workshop_cat[idx];
        }
        match comp {
            FixedCompartment::SpaceBay {
                fitout: Some(fo), ..
            } => self.fitout_workshop_cat[fitout_idx(fo)],
            FixedCompartment::SpaceBay { fitout: None, .. } => ComponentCategory::Cabin,
            _ => ComponentCategory::HullShell,
        }
    }
}

struct ShipDamageCacheEntry {
    luts_ptr: usize,
    ship_damage_ptr: usize,
    regional_ptr: usize,
    industry_daily_ptr: usize,
    bake_us: u64,
    rules: Arc<ShipDamageRuleCache>,
}

thread_local! {
    /// Deterministic per-thread ship-damage rule cache keyed by `data.bundle_hash` + `BakedLutBank` identity (max 4 bundles).
    static SHIP_DAMAGE_RULE_CACHE: RefCell<BTreeMap<String, ShipDamageCacheEntry>> =
        const { RefCell::new(BTreeMap::new()) };
}

fn cached_ship_damage_rules(
    data: &CompiledV2Data,
    luts: &BakedLutBank,
) -> Arc<ShipDamageRuleCache> {
    if data.bundle_hash.is_empty() {
        return Arc::new(ShipDamageRuleCache::build(data, luts));
    }
    let luts_ptr = luts as *const BakedLutBank as usize;
    let ship_damage_ptr = luts
        .baked_rules
        .get("ship_damage")
        .map(|v| v as *const serde_json::Value as usize)
        .unwrap_or(0);
    let regional_ptr = luts
        .baked_rules
        .get("regional")
        .map(|v| v as *const serde_json::Value as usize)
        .unwrap_or(0);
    let industry_daily_ptr = luts
        .baked_rules
        .get("industry_daily")
        .map(|v| v as *const serde_json::Value as usize)
        .unwrap_or(0);
    let bake_us = luts.bake_us;

    if let Some(hit) = SHIP_DAMAGE_RULE_CACHE.with(|cell| {
        cell.borrow().get(data.bundle_hash.as_str()).and_then(|e| {
            if e.luts_ptr == luts_ptr
                && e.ship_damage_ptr == ship_damage_ptr
                && e.regional_ptr == regional_ptr
                && e.industry_daily_ptr == industry_daily_ptr
                && e.bake_us == bake_us
            {
                Some(Arc::clone(&e.rules))
            } else {
                None
            }
        })
    }) {
        return hit;
    }

    let rules = Arc::new(ShipDamageRuleCache::build(data, luts));
    SHIP_DAMAGE_RULE_CACHE.with(|cell| {
        let mut cache = cell.borrow_mut();
        if !cache.contains_key(data.bundle_hash.as_str()) && cache.len() >= 4 {
            if let Some(oldest) = cache.keys().next().cloned() {
                cache.remove(&oldest);
            }
        }
        cache.insert(
            data.bundle_hash.clone(),
            ShipDamageCacheEntry {
                luts_ptr,
                ship_damage_ptr,
                regional_ptr,
                industry_daily_ptr,
                bake_us,
                rules: Arc::clone(&rules),
            },
        );
    });
    rules
}

/// Stack-first per-cell compartment map (zero heap allocations for all `<= 64`-cell ships; `BTreeMap` overflow for modded >64 hulls).
struct FastCellComp {
    small: [Option<FixedCompartment>; 64],
    overflow: BTreeMap<CellId, FixedCompartment>,
}

impl FastCellComp {
    #[inline]
    fn from_layout(cached_geo: &CachedChassisGeometry, layout: &DeckLayout) -> Self {
        let mut out = Self {
            small: [None; 64],
            overflow: BTreeMap::new(),
        };
        for blk in &layout.blocks {
            if let Some(&(r0, c0, z0)) = cached_geo.id_to_coord.get(&blk.anchor_cell) {
                for dr in 0..blk.span_rows.max(1) {
                    for dc in 0..blk.span_cols.max(1) {
                        if let Some(&cid) = cached_geo.coord_to_id.get(&(r0 + dr, c0 + dc, z0)) {
                            let ci = cid as usize;
                            if ci < 64 {
                                out.small[ci] = Some(blk.compartment);
                            } else {
                                out.overflow.insert(cid, blk.compartment);
                            }
                        }
                    }
                }
            }
        }
        out
    }

    #[inline]
    fn get(&self, cid: CellId) -> Option<FixedCompartment> {
        let ci = cid as usize;
        if ci < 64 {
            self.small[ci]
        } else {
            self.overflow.get(&cid).copied()
        }
    }
}

/// Weapon damage channel for Stage-2 exclusive armor/shield/penetration resolution (closes B3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WeaponChannel {
    Kinetic,
    Thermal,
    Missile,
}

/// Incoming hit packet produced by fleet targeting/PD/EW stage and resolved exclusively by `resolve_hit_packet`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HitPacket {
    pub day: u64,
    pub channel: WeaponChannel,
    pub pen_milli: i64,
    pub energy_submilli: i128,
    pub aim_doctrine: TargetRegionDoctrine,
    pub det_seed: u64,
}

/// Atomic damage outcome returned by `resolve_hit_packet` so callers apply inventory & cohort deductions ONCE (closes B4).
#[derive(Debug, Clone, Default)]
pub struct DamageDelta {
    pub hull_hp_lost_milli: i64,
    pub shield_absorbed_milli: i64,
    pub ordnance_destroyed_milli: i64,
    pub cargo_destroyed_milli: i64,
    pub killed_by_origin: BTreeMap<String, i64>,
    pub total_killed_persons: i64,
    pub cookoffs_triggered: u8,
    pub mounts_destroyed: Vec<FaceId>,
    pub breached_cells: Vec<CellId>,
}

/// Construct a fresh, 100%-intact `ShipDeckRuntimeState` aligned with `ordnance_milli` & `cohorts` bound to `(data, luts)`.
pub fn init_ship_deck_runtime_state_with_data(
    data: &Arc<CompiledV2Data>,
    luts: &BakedLutBank,
    layout: DeckLayout,
    total_ordnance_milli: i64,
    ship_cohorts: &[ShipOriginCohort],
) -> ShipDeckRuntimeState {
    let cached_geo = cached_chassis_geometry_with_data(data, layout.chassis);
    let geo = &cached_geo.canvas;
    let rules = cached_ship_damage_rules(data, luts);
    let cell_comp = FastCellComp::from_layout(&cached_geo, &layout);
    let shield_row = &rules.deck_face_shield_pool_milli[chassis_idx(layout.chassis)];
    let mut max_shield_pool_milli = 0i64;
    for cdef in &geo.cells {
        if cell_comp
            .get(cdef.cell_id)
            .is_some_and(|c| c.is_sealed_legacy())
        {
            continue;
        }
        for &dir in &cdef.exposed_dirs {
            let face = FaceId {
                cell: cdef.cell_id,
                dir,
            };
            let skin = layout
                .surface_mounts
                .get(&face)
                .copied()
                .unwrap_or(SurfaceMountKind::BareReinforcedHull);
            let face_sh = shield_row[surface_mount_idx(skin)];
            max_shield_pool_milli = max_shield_pool_milli.saturating_add(face_sh);
        }
    }
    let n = geo.cell_count as usize;
    let cell_hp_bp = vec![10_000u16; n];

    let mut face_hp_bp = BTreeMap::new();
    for (&face, &skin) in &layout.surface_mounts {
        if skin != SurfaceMountKind::BareReinforcedHull {
            face_hp_bp.insert(face, 10_000u16);
        }
    }
    let mut mount_hp_bp = BTreeMap::new();
    for &face in layout.external_mounts.keys() {
        mount_hp_bp.insert(face, 10_000u16);
    }

    let mut cell_ordnance_milli = vec![0i64; n];
    distribute_ordnance_to_cells(
        geo,
        &layout,
        total_ordnance_milli.max(0),
        &mut cell_ordnance_milli,
    );
    let cell_cohorts = distribute_cohorts_to_cells(geo, &layout, ship_cohorts);

    let mut state = ShipDeckRuntimeState {
        layout,
        cell_hp_bp,
        face_hp_bp,
        mount_hp_bp,
        shield_pool_milli: max_shield_pool_milli,
        max_shield_pool_milli,
        cell_ordnance_milli,
        cell_cohorts,
        depressurized_blocks: Vec::new(),
        cooked_off_cells: Vec::new(),
        breached_entry_cells: Vec::new(),
        dirty_networks: false,
        weapon_gear: PowerHeatGear::Full100,
        shield_online: true,
        power_available_bp: 10_000,
        cooling_available_bp: 10_000,
        mobility: MobilityState::default(),
        system_groups: Vec::new(),
        recent_hit_events: Vec::new(),
        alien_runtime: None,
    };
    recompute_end_of_round_systems_with_data(data, luts, &mut state);
    state
}

/// Construct a fresh, 100%-intact `ShipDeckRuntimeState` aligned with `ordnance_milli` & `cohorts`.
pub fn init_ship_deck_runtime_state(
    layout: DeckLayout,
    total_ordnance_milli: i64,
    ship_cohorts: &[ShipOriginCohort],
) -> ShipDeckRuntimeState {
    init_ship_deck_runtime_state_with_data(
        &CompiledV2Data::official_base(),
        &crate::v2::policy_host::official_base_luts(),
        layout,
        total_ordnance_milli,
        ship_cohorts,
    )
}

/// Strictly partition `total_ordnance_milli` into per-cell ammo sub-ledger (`sum == total_ordnance_milli`).
pub fn distribute_ordnance_to_cells(
    geo: &DeckGeometryCanvas,
    layout: &DeckLayout,
    total_ordnance_milli: i64,
    out: &mut [i64],
) {
    for v in out.iter_mut() {
        *v = 0;
    }
    if total_ordnance_milli <= 0 || out.is_empty() {
        return;
    }
    let mut mag_cells: Vec<CellId> = Vec::new();
    let mut fallback_cells: Vec<CellId> = Vec::new();
    for blk in &layout.blocks {
        if matches!(blk.compartment, FixedCompartment::OrdnanceMagazine) {
            mag_cells.push(blk.anchor_cell);
        } else if !blk.compartment.is_sealed_legacy() {
            fallback_cells.push(blk.anchor_cell);
        }
    }
    let targets = if !mag_cells.is_empty() {
        mag_cells
    } else if !fallback_cells.is_empty() {
        fallback_cells
    } else {
        geo.cells.iter().take(1).map(|c| c.cell_id).collect()
    };
    let k = targets.len() as i64;
    if k == 0 {
        return;
    }
    let base = total_ordnance_milli / k;
    let rem = total_ordnance_milli % k;
    for (idx, &cid) in targets.iter().enumerate() {
        if (cid as usize) < out.len() {
            out[cid as usize] = base + if (idx as i64) < rem { 1 } else { 0 };
        }
    }
}

/// Strictly partition `ship_cohorts` across active compartments using largest-remainder integer conservation!
pub fn distribute_cohorts_to_cells(
    geo: &DeckGeometryCanvas,
    layout: &DeckLayout,
    ship_cohorts: &[ShipOriginCohort],
) -> BTreeMap<CellId, Vec<ShipOriginCohort>> {
    let mut out: BTreeMap<CellId, Vec<ShipOriginCohort>> = BTreeMap::new();
    let active_cells: Vec<CellId> = layout
        .blocks
        .iter()
        .filter(|b| !b.compartment.is_sealed_legacy())
        .map(|b| b.anchor_cell)
        .collect();
    let targets = if !active_cells.is_empty() {
        active_cells
    } else {
        geo.cells.iter().take(1).map(|c| c.cell_id).collect()
    };
    let k = targets.len() as i64;
    if k == 0 {
        return out;
    }
    for coh in ship_cohorts {
        if coh.persons <= 0 {
            continue;
        }
        let base = coh.persons / k;
        let rem = coh.persons % k;
        for (idx, &cid) in targets.iter().enumerate() {
            let share = base + if (idx as i64) < rem { 1 } else { 0 };
            if share > 0 {
                out.entry(cid).or_default().push(ShipOriginCohort {
                    origin_planet: coh.origin_planet.clone(),
                    role: coh.role,
                    persons: share,
                });
            }
        }
    }
    out
}

/// Exclusive 7-step combat hit resolver bound to `(data, luts)` (`DailyLuaCalls == 0`):
/// `Shield -> Local Skin/Aperture -> External -> Bulkhead -> Cell -> Part -> NextCell`.
pub fn resolve_hit_packet_with_data(
    data: &CompiledV2Data,
    luts: &BakedLutBank,
    state: &mut ShipDeckRuntimeState,
    pkt: HitPacket,
    round_secondary_accum: &mut BTreeMap<CellId, u16>,
) -> DamageDelta {
    let mut delta = DamageDelta::default();
    if pkt.energy_submilli <= 0 {
        return delta;
    }

    let cached_geo = cached_chassis_geometry_with_data(data, state.layout.chassis);
    let geo = &cached_geo.canvas;
    let coord_to_id = &cached_geo.coord_to_id;
    let id_to_coord = &cached_geo.id_to_coord;
    let rules = cached_ship_damage_rules(data, luts);
    let cell_comp = FastCellComp::from_layout(&cached_geo, &state.layout);
    let mass_scale = rules.chassis_mass_scale[chassis_idx(state.layout.chassis)];
    let max_events = rules.max_recent_hit_events;
    let mut remaining_e = pkt.energy_submilli;

    // Step 1: Surface Deflector Shield Array (active only if power priority #3 online)
    if state.shield_online && state.shield_pool_milli > 0 {
        let shield_mult_bp: i128 = match pkt.channel {
            WeaponChannel::Thermal => rules.shield_mult_thermal_bp,
            WeaponChannel::Kinetic => rules.shield_mult_kinetic_bp,
            WeaponChannel::Missile => rules.shield_mult_missile_bp,
        };
        let eff_vs_shield = round_div_i128(remaining_e * shield_mult_bp, 10_000);
        let shield_cap_sub = i128::from(state.shield_pool_milli) * 1_000;
        let absorbed_eff = eff_vs_shield.min(shield_cap_sub);
        let absorbed_milli =
            round_div_i128(absorbed_eff, 1_000).min(i128::from(state.shield_pool_milli)) as i64;
        state.shield_pool_milli = (state.shield_pool_milli - absorbed_milli).max(0);
        delta.shield_absorbed_milli += absorbed_milli;
        let consumed_raw = round_div_i128(absorbed_eff * 10_000, shield_mult_bp);
        remaining_e = (remaining_e - consumed_raw).max(0);
        if remaining_e <= 0 {
            return delta;
        }
    }

    // Choose target exposed entry face deterministically weighted by `TargetRegionDoctrine`
    let Some(entry_face) = pick_weighted_entry_face(
        &rules,
        geo,
        &state.layout,
        &cell_comp,
        pkt.aim_doctrine,
        pkt.det_seed,
    ) else {
        return delta;
    };

    // Step 2 & 3: Local Hit-Zone Aperture Model (M3 — zero double reduction!)
    let skin = state
        .layout
        .surface_mounts
        .get(&entry_face)
        .copied()
        .unwrap_or(SurfaceMountKind::BareReinforcedHull);
    let ext = state.layout.external_mounts.get(&entry_face).copied();
    let aperture_bp = ext
        .map(|e| rules.ext_aperture_bp[external_mount_idx(e)])
        .unwrap_or(0);
    let roll_bp = ((pkt
        .det_seed
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407)
        >> 33)
        % 10_000) as u16;

    let hit_aperture = ext.is_some() && roll_bp < aperture_bp;

    if hit_aperture {
        if let Some(m_kind) = ext {
            let cur_m = state.mount_hp_bp.get(&entry_face).copied().unwrap_or(10_000);
            let mount_armor = rules.mount_armor_base * mass_scale;
            let dmg_bp = round_div_i128(remaining_e, mount_armor.max(1) * rules.mount_dmg_div_mult)
                .clamp(rules.mount_dmg_min_bp, rules.mount_dmg_max_bp) as u16;
            let next_m = cur_m.saturating_sub(dmg_bp);
            state.mount_hp_bp.insert(entry_face, next_m);
            state.dirty_networks = true;
            if cur_m > 0 && next_m == 0 {
                delta.mounts_destroyed.push(entry_face);
            }
            if m_kind == ExternalMountKind::MissileSalvoPod {
                let ci = entry_face.cell as usize;
                if ci < state.cell_ordnance_milli.len() && state.cell_ordnance_milli[ci] > 0 {
                    let lost = round_div_i128(
                        i128::from(state.cell_ordnance_milli[ci]) * i128::from(dmg_bp),
                        rules.mount_missile_loss_den,
                    ) as i64;
                    let actual = lost.min(state.cell_ordnance_milli[ci]);
                    state.cell_ordnance_milli[ci] -= actual;
                    delta.ordnance_destroyed_milli += actual;
                }
            }
            remaining_e = (remaining_e * rules.mount_residual_pct) / 100;
            push_hit_event(
                state,
                pkt.day,
                id_to_coord.get(&entry_face.cell).map(|t| t.2).unwrap_or(0),
                entry_face.cell,
                entry_face.dir,
                format!(
                    "外挂「{}」中弹 ({}%→{}%)",
                    rules.ext_short_zh[external_mount_idx(m_kind)],
                    cur_m / 100,
                    next_m / 100
                ),
                "mount",
                max_events,
            );
        }
    } else {
        // Direct hit on FULL-THICKNESS solid surface armor zone (no double reduction!)
        let cur_skin_hp = state.face_hp_bp.get(&entry_face).copied().unwrap_or(10_000);
        let skin_i = surface_mount_idx(skin);
        let scale_armor = rules.skin_base_armor_points[skin_i]
            * mass_scale
            * rules.armor_scale_mult
            * i128::from(cur_skin_hp).max(rules.armor_min_skin_hp_bp)
            / 10_000;
        let pen = i128::from(pkt.pen_milli.max(1));

        let deflect_bp = if scale_armor > pen * rules.armor_deflect_pen_mult {
            round_div_i128(pen * rules.armor_deflect_pen_mult * 10_000, scale_armor)
                .clamp(rules.armor_deflect_min_bp, 10_000)
        } else {
            10_000
        };
        let (kr, tr, mr) = rules.skin_resist_bp[skin_i];
        let res_bp = match pkt.channel {
            WeaponChannel::Kinetic => kr,
            WeaponChannel::Thermal => tr,
            WeaponChannel::Missile => mr,
        };
        let skin_mit_bp = round_div_i128((10_000 - res_bp) * deflect_bp, 10_000)
            .clamp(rules.armor_skin_mit_min_bp, 10_000);
        let armor_dmg_bp = round_div_i128(
            remaining_e,
            scale_armor.max(rules.armor_dmg_min_scale) * rules.armor_dmg_div_mult,
        )
        .clamp(rules.armor_dmg_min_bp, rules.armor_dmg_max_bp) as u16;
        let next_skin_hp = cur_skin_hp.saturating_sub(armor_dmg_bp);
        if skin != SurfaceMountKind::BareReinforcedHull || next_skin_hp < 10_000 {
            state.face_hp_bp.insert(entry_face, next_skin_hp);
        }
        remaining_e = round_div_i128(remaining_e * skin_mit_bp, 10_000);
        if next_skin_hp >= rules.armor_thick_stop_min_hp_bp
            && deflect_bp <= rules.armor_thick_stop_max_deflect_bp
        {
            remaining_e = (remaining_e * rules.armor_thick_stop_residual_pct) / 100;
        }
        if armor_dmg_bp >= rules.armor_telemetry_min_dmg_bp {
            push_hit_event(
                state,
                pkt.day,
                id_to_coord.get(&entry_face.cell).map(|t| t.2).unwrap_or(0),
                entry_face.cell,
                entry_face.dir,
                format!(
                    "{}「{}」受创 ({}%)",
                    rules.dir_label_zh[dir6_idx(entry_face.dir)],
                    rules.skin_short_zh[skin_i],
                    next_skin_hp / 100
                ),
                "armor",
                max_events,
            );
        }
    }

    if remaining_e <= 0 {
        return delta;
    }

    // Step 4..7: Ray traversal from entry outer cell inward along `-entry_face.dir`
    let max_depth = rules.ray_max_depth;
    let inward = entry_face.dir.opposite().delta();
    let mut cur_cid = entry_face.cell;

    for depth in 0..max_depth {
        if remaining_e <= 0 {
            break;
        }
        let ci = cur_cid as usize;
        if ci >= state.cell_hp_bp.len() {
            break;
        }
        let comp = cell_comp
            .get(cur_cid)
            .unwrap_or(FixedCompartment::SealedLegacyVoid);
        if comp.is_sealed_legacy() {
            if let Some(&(r, c, z)) = id_to_coord.get(&cur_cid) {
                let nr = i16::from(r) + i16::from(inward.0);
                let nc = i16::from(c) + i16::from(inward.1);
                let nz = i16::from(z) + i16::from(inward.2);
                if nr >= 0 && nc >= 0 {
                    if let Some(&next_id) = coord_to_id.get(&(nr as u8, nc as u8, nz as i8)) {
                        cur_cid = next_id;
                        continue;
                    }
                }
            }
            break;
        }

        let bulkhead_abs_bp: i128 = match comp {
            FixedCompartment::SpaceBay {
                shell: SpaceBayShell::HoneycombCellDeck,
                ..
            } => rules.ray_abs_honeycomb_bp,
            FixedCompartment::CitadelBridge | FixedCompartment::EnergyPool => {
                rules.ray_abs_citadel_bp
            }
            FixedCompartment::SpaceBay {
                shell: SpaceBayShell::OpenMegaBay,
                ..
            } => rules.ray_abs_open_bay_bp,
            _ => rules.ray_abs_default_bp,
        };
        let deposited = round_div_i128(remaining_e * (10_000 - bulkhead_abs_bp / 2), 10_000);
        let cell_hp_scale = rules.ray_cell_hp_scale_base * mass_scale;
        let prev_hp = state.cell_hp_bp[ci];
        let dmg_bp = round_div_i128(
            deposited,
            cell_hp_scale.max(1) * rules.ray_cell_dmg_div_mult,
        )
        .clamp(rules.ray_cell_dmg_min_bp, rules.ray_cell_dmg_max_bp) as u16;
        let next_hp = prev_hp.saturating_sub(dmg_bp);
        state.cell_hp_bp[ci] = next_hp;
        delta.hull_hp_lost_milli += round_div_i128(deposited, 1_000).max(1) as i64;

        if (prev_hp / rules.ray_dirty_hp_quantum) != (next_hp / rules.ray_dirty_hp_quantum)
            || next_hp == 0
        {
            state.dirty_networks = true;
        }

        let deck_z = id_to_coord.get(&cur_cid).map(|t| t.2).unwrap_or(0);
        apply_compartment_functional_damage(
            &rules,
            state,
            &cached_geo,
            &cell_comp,
            cur_cid,
            deck_z,
            entry_face.dir,
            comp,
            dmg_bp,
            next_hp,
            pkt,
            round_secondary_accum,
            &mut delta,
            max_events,
        );

        let can_overpenetrate = next_hp < rules.ray_overpen_hp_threshold_bp
            || matches!(
                comp,
                FixedCompartment::SpaceBay {
                    shell: SpaceBayShell::OpenMegaBay,
                    ..
                }
            );
        if !can_overpenetrate || depth + 1 == max_depth {
            break;
        }
        remaining_e = round_div_i128(
            remaining_e * (10_000 - bulkhead_abs_bp),
            rules.ray_next_cell_energy_den,
        );
        if let Some(&(r, c, z)) = id_to_coord.get(&cur_cid) {
            let nr = i16::from(r) + i16::from(inward.0);
            let nc = i16::from(c) + i16::from(inward.1);
            let nz = i16::from(z) + i16::from(inward.2);
            if nr >= 0 && nc >= 0 {
                if let Some(&next_id) = coord_to_id.get(&(nr as u8, nc as u8, nz as i8)) {
                    cur_cid = next_id;
                    continue;
                }
            }
        }
        break;
    }

    delta
}

/// Exclusive 7-step combat hit resolver (`Shield -> Local Skin/Aperture -> External -> Bulkhead -> Cell -> Part -> NextCell`).
pub fn resolve_hit_packet(
    state: &mut ShipDeckRuntimeState,
    pkt: HitPacket,
    round_secondary_accum: &mut BTreeMap<CellId, u16>,
) -> DamageDelta {
    resolve_hit_packet_with_data(
        CompiledV2Data::official_base_static(),
        &crate::v2::policy_host::official_base_luts(),
        state,
        pkt,
        round_secondary_accum,
    )
}

#[allow(clippy::too_many_arguments)]
fn apply_compartment_functional_damage(
    rules: &ShipDamageRuleCache,
    state: &mut ShipDeckRuntimeState,
    cached_geo: &CachedChassisGeometry,
    cell_comp: &FastCellComp,
    cid: CellId,
    deck_z: i8,
    dir: Dir6,
    comp: FixedCompartment,
    dmg_bp: u16,
    next_hp: u16,
    pkt: HitPacket,
    round_secondary_accum: &mut BTreeMap<CellId, u16>,
    delta: &mut DamageDelta,
    max_events: usize,
) {
    let ci = cid as usize;
    let geo = &cached_geo.canvas;
    match comp {
        FixedCompartment::OrdnanceMagazine => {
            if ci < state.cell_ordnance_milli.len() && state.cell_ordnance_milli[ci] > 0 {
                let burn = round_div_i128(
                    i128::from(state.cell_ordnance_milli[ci]) * i128::from(dmg_bp),
                    10_000,
                ) as i64;
                let actual = burn.min(state.cell_ordnance_milli[ci]).max(0);
                state.cell_ordnance_milli[ci] -= actual;
                delta.ordnance_destroyed_milli += actual;

                let cookoff_hp_bp = rules.cookoff_hp_bp;
                let already_cooked = state.cooked_off_cells.contains(&cid);
                let high_heat_hit =
                    matches!(pkt.channel, WeaponChannel::Thermal | WeaponChannel::Missile);
                if !already_cooked
                    && next_hp < cookoff_hp_bp
                    && high_heat_hit
                    && state.cell_ordnance_milli[ci] > 0
                {
                    let detonated_ammo = state.cell_ordnance_milli[ci];
                    state.cell_ordnance_milli[ci] = 0;
                    delta.ordnance_destroyed_milli += detonated_ammo;
                    state.cooked_off_cells.push(cid);
                    state.cell_hp_bp[ci] = 0;
                    state.dirty_networks = true;
                    delta.cookoffs_triggered += 1;

                    let max_sec_bp = rules.max_cookoff_sec_bp;
                    let edges: &[(CellId, CellId, bool)] = if state.layout.legacy_topology_v1 {
                        &cached_geo.edges_v1
                    } else {
                        &cached_geo.edges_v2
                    };
                    let raw_splash: u16 = ((detonated_ammo / rules.cookoff_ammo_div)
                        .clamp(rules.cookoff_raw_min, rules.cookoff_raw_max))
                        as u16;
                    for &(u, v, _) in edges {
                        let nb = if u == cid {
                            v
                        } else if v == cid {
                            u
                        } else {
                            continue;
                        };
                        let nbi = nb as usize;
                        if nbi >= state.cell_hp_bp.len() {
                            continue;
                        }
                        let nb_comp = cell_comp
                            .get(nb)
                            .unwrap_or(FixedCompartment::SealedLegacyVoid);
                        if nb_comp.is_sealed_legacy() {
                            continue;
                        }
                        let atten_bp = match nb_comp {
                            FixedCompartment::SpaceBay {
                                shell: SpaceBayShell::HoneycombCellDeck,
                                ..
                            } => rules.cookoff_atten_honey,
                            FixedCompartment::CitadelBridge => rules.cookoff_atten_citadel,
                            _ => rules.cookoff_atten_default,
                        };
                        let eff_splash =
                            round_div_i128(i128::from(raw_splash) * atten_bp, 10_000) as u16;
                        let used = round_secondary_accum.get(&nb).copied().unwrap_or(0);
                        let cap_left = max_sec_bp.saturating_sub(used);
                        let applied = eff_splash.min(cap_left);
                        if applied > 0 {
                            round_secondary_accum.insert(nb, used + applied);
                            state.cell_hp_bp[nbi] = state.cell_hp_bp[nbi].saturating_sub(applied);
                            state.dirty_networks = true;
                        }
                    }

                    push_hit_event(
                        state,
                        pkt.day,
                        deck_z,
                        cid,
                        dir,
                        format!(
                            "弹药库 #{} 发生殉爆！损毁弹药 {}.{}t（邻格防爆封顶 {}%）",
                            cid,
                            detonated_ammo / 1000,
                            (detonated_ammo.abs() % 1000) / 100,
                            max_sec_bp / 100
                        ),
                        "cookoff",
                        max_events,
                    );
                    return;
                }
            }
            push_hit_event(
                state,
                pkt.day,
                deck_z,
                cid,
                dir,
                format!(
                    "弹药库 #{} 遭击穿，损失弹药 {}.{}t",
                    cid,
                    delta.ordnance_destroyed_milli / 1000,
                    (delta.ordnance_destroyed_milli.abs() % 1000) / 100
                ),
                "compartment",
                max_events,
            );
        }
        FixedCompartment::EngineRoom { .. } => {
            push_hit_event(
                state,
                pkt.day,
                deck_z,
                cid,
                dir,
                format!("动力室 #{} 受损（剩余 {}%），航速下降", cid, next_hp / 100),
                "compartment",
                max_events,
            );
        }
        FixedCompartment::EnergyPool => {
            push_hit_event(
                state,
                pkt.day,
                deck_z,
                cid,
                dir,
                format!(
                    "聚变能量池 #{} 受损（剩余 {}%），触发功率降载",
                    cid,
                    next_hp / 100
                ),
                "compartment",
                max_events,
            );
        }
        FixedCompartment::ThermalChamber => {
            push_hit_event(
                state,
                pkt.day,
                deck_z,
                cid,
                dir,
                format!(
                    "主散热室 #{} 受损（剩余 {}%），排热上限下滑",
                    cid,
                    next_hp / 100
                ),
                "compartment",
                max_events,
            );
        }
        FixedCompartment::SpaceBay { shell, .. } => {
            if next_hp < rules.depress_breach_hp {
                if let Some(cdef) = geo.cells.iter().find(|c| c.cell_id == cid) {
                    if !cdef.is_enclosed_core && !state.breached_entry_cells.contains(&cid) {
                        state.breached_entry_cells.push(cid);
                        delta.breached_cells.push(cid);
                    }
                }
                if let Some(blk) = state.layout.blocks.iter().find(|b| b.anchor_cell == cid) {
                    let is_open = shell == SpaceBayShell::OpenMegaBay;
                    let first_depress = !state.depressurized_blocks.contains(&blk.block_id);
                    if is_open && first_depress {
                        state.depressurized_blocks.push(blk.block_id);
                    }
                    let cas_bp: i128 = if is_open && first_depress {
                        (i128::from(dmg_bp) * rules.depress_open_first_cas_pct / 100).clamp(
                            rules.depress_open_first_min_bp,
                            rules.depress_open_first_max_bp,
                        )
                    } else {
                        (i128::from(dmg_bp) * rules.depress_sealed_cas_pct / 100)
                            .clamp(rules.depress_sealed_min_bp, rules.depress_sealed_max_bp)
                    };
                    deduct_cell_cohort_casualties(state, cid, cas_bp, delta);
                }
            }
        }
        _ => {}
    }
}

/// Strictly deduct casualties from `state.cell_cohorts[cid]` using largest-remainder integer math (0 person drift!).
fn deduct_cell_cohort_casualties(
    state: &mut ShipDeckRuntimeState,
    cid: CellId,
    casualty_bp: i128,
    delta: &mut DamageDelta,
) {
    let Some(list) = state.cell_cohorts.get_mut(&cid) else {
        return;
    };
    let total_here: i64 = list.iter().map(|c| c.persons).sum();
    if total_here <= 0 || casualty_bp <= 0 {
        return;
    }
    let target_killed =
        round_div_i128(i128::from(total_here) * casualty_bp, 10_000).clamp(0, i128::from(total_here))
            as i64;
    if target_killed == 0 {
        return;
    }

    let mut assigned: Vec<(usize, i64, i128)> = Vec::with_capacity(list.len());
    let mut sum_floor = 0i64;
    for (idx, coh) in list.iter().enumerate() {
        let num = i128::from(coh.persons) * i128::from(target_killed);
        let q = (num / i128::from(total_here)).min(i128::from(coh.persons)) as i64;
        let rem = num % i128::from(total_here);
        sum_floor += q;
        assigned.push((idx, q, rem));
    }
    let mut leftover = target_killed - sum_floor;
    assigned.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(&b.0)));
    for item in &mut assigned {
        if leftover <= 0 {
            break;
        }
        if item.1 < list[item.0].persons {
            item.1 += 1;
            leftover -= 1;
        }
    }
    for (idx, k, _) in assigned {
        if k > 0 {
            list[idx].persons -= k;
            *delta
                .killed_by_origin
                .entry(list[idx].origin_planet.clone())
                .or_insert(0) += k;
            delta.total_killed_persons += k;
        }
    }
    list.retain(|c| c.persons > 0);
}

/// End-of-round single batch recomputation of connected networks, `MobilityState`, and 7-workshop SKU group health (`DailyLuaCalls == 0`).
pub fn recompute_end_of_round_systems_with_data(
    data: &CompiledV2Data,
    luts: &BakedLutBank,
    state: &mut ShipDeckRuntimeState,
) {
    let cached_geo = cached_chassis_geometry_with_data(data, state.layout.chassis);
    let geo = &cached_geo.canvas;
    let rules = cached_ship_damage_rules(data, luts);
    let cell_comp = build_cell_comp_map(&cached_geo, &state.layout);
    let net = evaluate_ship_networks_baked(
        data,
        luts,
        geo,
        &state.layout,
        &cell_comp,
        &state.cell_hp_bp,
        &state.mount_hp_bp,
        state.weapon_gear,
    );

    state.weapon_gear = net.weapon_gear;
    state.shield_online = net.shield_online;
    state.power_available_bp = net.power_available_bp;
    state.cooling_available_bp = net.cooling_available_bp;
    state.dirty_networks = false;

    let main_cap = rules.mob_main_cap;
    let aux_cap = rules.mob_aux_cap;
    let aux_min_hp = rules.mob_aux_min_hp;
    let asym_yaw_max_bp = rules.mob_asym_yaw_max_bp;
    let min_avg_hull_bp = rules.mob_min_avg_hull_bp;
    let safe_thrust_pct = rules.mob_safe_thrust_pct;
    let aux_escape_floor_bp = rules.mob_aux_escape_floor_bp;
    let sku_damaged_threshold_bp = rules.mob_sku_damaged_threshold_bp;

    let mut total_eng_cap = 0i128;
    let mut intact_eng_out = 0i128;
    let mut port_out = 0i128;
    let mut stbd_out = 0i128;
    let mut aux_backup_online = false;

    let stbd_col = geo.cols.saturating_sub(1);
    for cdef in &geo.cells {
        if let Some(FixedCompartment::EngineRoom {
            is_auxiliary_backup,
        }) = cell_comp.get(&cdef.cell_id)
        {
            let hp = i128::from(
                state
                    .cell_hp_bp
                    .get(cdef.cell_id as usize)
                    .copied()
                    .unwrap_or(10_000),
            );
            let cap = if *is_auxiliary_backup {
                aux_cap
            } else {
                main_cap
            };
            let out = round_div_i128(cap * hp, 10_000);
            total_eng_cap += cap;
            intact_eng_out += out;
            if cdef.col == 0 {
                port_out += out;
            } else if cdef.col == stbd_col && stbd_col > 0 {
                stbd_out += out;
            }
            if *is_auxiliary_backup && hp >= aux_min_hp {
                aux_backup_online = true;
            }
        }
    }

    let raw_thrust_bp = if total_eng_cap > 0 {
        round_div_i128(intact_eng_out * 10_000, total_eng_cap).clamp(0, 10_000) as u16
    } else {
        10_000
    };
    let asym_diff = (port_out - stbd_out).abs();
    let yaw_penalty_bp = if port_out + stbd_out > 0 {
        round_div_i128(asym_diff * asym_yaw_max_bp, (port_out + stbd_out).max(1))
            .clamp(0, asym_yaw_max_bp) as u16
    } else {
        0
    };

    let mut active_cnt = 0i128;
    let mut hp_sum = 0i128;
    for (&cid, comp) in &cell_comp {
        if !comp.is_sealed_legacy() {
            active_cnt += 1;
            hp_sum += i128::from(
                state
                    .cell_hp_bp
                    .get(cid as usize)
                    .copied()
                    .unwrap_or(10_000),
            );
        }
    }
    let avg_hull_bp = if active_cnt > 0 {
        round_div_i128(hp_sum, active_cnt).clamp(min_avg_hull_bp, 10_000) as u16
    } else {
        10_000
    };
    let structural_safe_thrust_bp = ((i32::from(avg_hull_bp) * safe_thrust_pct) / 100)
        .clamp(min_avg_hull_bp as i32, 10_000) as u16;

    let mut effective_thrust_bp = raw_thrust_bp
        .saturating_sub(yaw_penalty_bp)
        .min(structural_safe_thrust_bp);
    if aux_backup_online && effective_thrust_bp < aux_escape_floor_bp {
        effective_thrust_bp = aux_escape_floor_bp;
    }

    let thruster_immob_bp = rules.thruster_immob_bp;
    let limp_home_subsys_bp = rules.limp_home_subsys_bp;

    let immobilized = effective_thrust_bp <= thruster_immob_bp;
    let limp_home_eligible = !immobilized
        && (effective_thrust_bp <= limp_home_subsys_bp
            || state.weapon_gear == PowerHeatGear::Offline0
            || state.power_available_bp <= limp_home_subsys_bp);

    state.mobility = MobilityState {
        structural_safe_thrust_bp,
        effective_thrust_bp,
        yaw_penalty_bp,
        auxiliary_backup_online: aux_backup_online,
        immobilized,
        limp_home_eligible,
    };

    // 7-Workshop SKU-Grouped Active/Damaged/Destroyed Counter (closes B5 / A2!)
    let mut groups: BTreeMap<ComponentCategory, (u16, u16, u16, u16)> = BTreeMap::new();
    for (&cid, &comp) in &cell_comp {
        if comp.is_sealed_legacy() {
            continue;
        }
        let hp = state.cell_hp_bp.get(cid as usize).copied().unwrap_or(10_000);
        let e = groups
            .entry(rules.comp_workshop_category(comp))
            .or_insert((0, 0, 0, 0));
        e.0 += 1;
        if hp == 0 {
            e.3 += 1;
        } else if hp < sku_damaged_threshold_bp {
            e.2 += 1;
            e.1 += 1;
        } else {
            e.1 += 1;
        }
    }
    for (&face, &ext) in &state.layout.external_mounts {
        let hp = state.mount_hp_bp.get(&face).copied().unwrap_or(10_000);
        let e = groups
            .entry(rules.ext_workshop_cat[external_mount_idx(ext)])
            .or_insert((0, 0, 0, 0));
        e.0 += 1;
        if hp == 0 {
            e.3 += 1;
        } else if hp < sku_damaged_threshold_bp {
            e.2 += 1;
            e.1 += 1;
        } else {
            e.1 += 1;
        }
    }
    for (&face, &skin) in &state.layout.surface_mounts {
        if skin == SurfaceMountKind::BareReinforcedHull {
            continue;
        }
        let hp = state.face_hp_bp.get(&face).copied().unwrap_or(10_000);
        let e = groups
            .entry(rules.skin_workshop_cat[surface_mount_idx(skin)])
            .or_insert((0, 0, 0, 0));
        e.0 += 1;
        if hp == 0 {
            e.3 += 1;
        } else if hp < sku_damaged_threshold_bp {
            e.2 += 1;
            e.1 += 1;
        } else {
            e.1 += 1;
        }
    }
    state.system_groups = groups
        .into_iter()
        .map(
            |(category, (total_units, active_units, damaged_units, destroyed_units))| {
                SystemGroupMountHealth {
                    category,
                    total_units,
                    active_units,
                    damaged_units,
                    destroyed_units,
                }
            },
        )
        .collect();
}

/// End-of-round single batch recomputation of connected networks, `MobilityState`, and 7-workshop SKU group health.
pub fn recompute_end_of_round_systems(state: &mut ShipDeckRuntimeState) {
    recompute_end_of_round_systems_with_data(
        CompiledV2Data::official_base_static(),
        &crate::v2::policy_host::official_base_luts(),
        state,
    );
}

/// Project actual per-compartment & per-mount health into `ShipRegionalDamageState` 5 regions bound to `data`.
pub fn project_to_five_region_damage_with_data(
    data: &CompiledV2Data,
    state: &ShipDeckRuntimeState,
    dst: &mut ShipRegionalDamageState,
) {
    let cached_geo = cached_chassis_geometry_with_data(data, state.layout.chassis);
    let cell_comp = FastCellComp::from_layout(&cached_geo, &state.layout);

    let avg_of = |sum: u64, count: u64| -> u16 {
        if count == 0 {
            return 10_000;
        }
        (sum / count).min(10_000) as u16
    };

    let mut wp_sum = 0u64;
    let mut wp_cnt = 0u64;
    let mut pd_sum = 0u64;
    let mut pd_cnt = 0u64;
    let mut th_sum = 0u64;
    let mut th_cnt = 0u64;
    let mut br_sum = 0u64;
    let mut br_cnt = 0u64;

    for (ci, slot) in cell_comp.small.iter().enumerate() {
        let Some(comp) = *slot else {
            continue;
        };
        let hp = u64::from(state.cell_hp_bp.get(ci).copied().unwrap_or(10_000));
        match comp {
            FixedCompartment::EnergyPool | FixedCompartment::ThermalChamber => {
                th_sum += hp;
                th_cnt += 1;
            }
            FixedCompartment::OrdnanceMagazine => {
                wp_sum += hp;
                wp_cnt += 1;
            }
            FixedCompartment::CitadelBridge => {
                br_sum += hp;
                br_cnt += 1;
            }
            _ => {}
        }
    }
    for (&cid, &comp) in &cell_comp.overflow {
        let hp = u64::from(state.cell_hp_bp.get(cid as usize).copied().unwrap_or(10_000));
        match comp {
            FixedCompartment::EnergyPool | FixedCompartment::ThermalChamber => {
                th_sum += hp;
                th_cnt += 1;
            }
            FixedCompartment::OrdnanceMagazine => {
                wp_sum += hp;
                wp_cnt += 1;
            }
            FixedCompartment::CitadelBridge => {
                br_sum += hp;
                br_cnt += 1;
            }
            _ => {}
        }
    }
    for (&face, &ext) in &state.layout.external_mounts {
        let hp = u64::from(state.mount_hp_bp.get(&face).copied().unwrap_or(10_000));
        match ext {
            ExternalMountKind::PointDefenseCluster
            | ExternalMountKind::LightReconPdPod
            | ExternalMountKind::ExternalCraftDockRack => {
                pd_sum += hp;
                pd_cnt += 1;
            }
            ExternalMountKind::DeployableRadiatorFin => {
                th_sum += hp;
                th_cnt += 1;
            }
            _ => {
                wp_sum += hp;
                wp_cnt += 1;
            }
        }
    }

    dst.region_integrity_bp
        .insert(DamageRegion::ThrusterNozzles, state.mobility.effective_thrust_bp);
    dst.region_integrity_bp
        .insert(DamageRegion::WeaponMounts, avg_of(wp_sum, wp_cnt));
    dst.region_integrity_bp
        .insert(DamageRegion::PointDefenseAirlocks, avg_of(pd_sum, pd_cnt));
    dst.region_integrity_bp
        .insert(DamageRegion::ThermalPowerTrunk, avg_of(th_sum, th_cnt));
    dst.region_integrity_bp
        .insert(DamageRegion::CommandBridgeSensors, avg_of(br_sum, br_cnt));
}

/// Project actual per-compartment & per-mount health into `ShipRegionalDamageState` 5 regions (read-only projection!).
pub fn project_to_five_region_damage(
    state: &ShipDeckRuntimeState,
    dst: &mut ShipRegionalDamageState,
) {
    project_to_five_region_damage_with_data(CompiledV2Data::official_base_static(), state, dst);
}

/// Dockyard full/partial repair on actual damaged cells, faces & mounts bound to `(data, luts)`.
pub fn apply_dockyard_deck_repair_step_with_data(
    data: &CompiledV2Data,
    luts: &BakedLutBank,
    state: &mut ShipDeckRuntimeState,
    repair_bp_step: u16,
) -> bool {
    let mut any_repaired = false;
    for hp in &mut state.cell_hp_bp {
        if *hp < 10_000 {
            *hp = (*hp).saturating_add(repair_bp_step).min(10_000);
            any_repaired = true;
        }
    }
    for hp in state.face_hp_bp.values_mut() {
        if *hp < 10_000 {
            *hp = (*hp).saturating_add(repair_bp_step).min(10_000);
            any_repaired = true;
        }
    }
    for hp in state.mount_hp_bp.values_mut() {
        if *hp < 10_000 {
            *hp = (*hp).saturating_add(repair_bp_step).min(10_000);
            any_repaired = true;
        }
    }
    if state.shield_pool_milli < state.max_shield_pool_milli {
        state.shield_pool_milli = state.max_shield_pool_milli;
    }
    if any_repaired {
        let rules = cached_ship_damage_rules(data, luts);
        let clear_breach_hp = rules.clear_breach_hp;
        let clear_cookoff_hp = rules.clear_cookoff_hp;
        state.breached_entry_cells.retain(|&c| {
            state
                .cell_hp_bp
                .get(c as usize)
                .copied()
                .unwrap_or(10_000)
                < clear_breach_hp
        });
        state.cooked_off_cells.retain(|&c| {
            state
                .cell_hp_bp
                .get(c as usize)
                .copied()
                .unwrap_or(10_000)
                < clear_cookoff_hp
        });
        state.depressurized_blocks.clear();
        recompute_end_of_round_systems_with_data(data, luts, state);
    }
    any_repaired
}

/// Dockyard full/partial repair on actual damaged cells, faces & mounts (closes B7 repair loop!).
pub fn apply_dockyard_deck_repair_step(
    state: &mut ShipDeckRuntimeState,
    repair_bp_step: u16,
) -> bool {
    apply_dockyard_deck_repair_step_with_data(
        CompiledV2Data::official_base_static(),
        &crate::v2::policy_host::official_base_luts(),
        state,
        repair_bp_step,
    )
}

fn build_cell_comp_map(
    cached_geo: &CachedChassisGeometry,
    layout: &DeckLayout,
) -> BTreeMap<CellId, FixedCompartment> {
    let mut out = BTreeMap::new();
    for blk in &layout.blocks {
        if let Some(&(r0, c0, z0)) = cached_geo.id_to_coord.get(&blk.anchor_cell) {
            for dr in 0..blk.span_rows.max(1) {
                for dc in 0..blk.span_cols.max(1) {
                    if let Some(&cid) = cached_geo.coord_to_id.get(&(r0 + dr, c0 + dc, z0)) {
                        out.insert(cid, blk.compartment);
                    }
                }
            }
        }
    }
    out
}

fn pick_weighted_entry_face(
    rules: &ShipDamageRuleCache,
    geo: &DeckGeometryCanvas,
    layout: &DeckLayout,
    cell_comp: &FastCellComp,
    doctrine: TargetRegionDoctrine,
    seed: u64,
) -> Option<FaceId> {
    let w_base = rules.aim_w_base;
    let w_thruster = rules.aim_w_thruster;
    let w_weapons = rules.aim_w_weapons;
    let w_pd = rules.aim_w_pd;
    let w_thermal = rules.aim_w_thermal;
    let w_bridge = rules.aim_w_bridge;
    let w_bal_mount = rules.aim_w_bal_mount;

    let mut candidates: Vec<(FaceId, u32)> = Vec::with_capacity(geo.exposed_face_count as usize);
    let mut total_w = 0u32;

    for cdef in &geo.cells {
        if cdef.is_enclosed_core {
            continue;
        }
        let comp = cell_comp
            .get(cdef.cell_id)
            .unwrap_or(FixedCompartment::SealedLegacyVoid);
        if comp.is_sealed_legacy() {
            continue;
        }
        for &dir in &cdef.exposed_dirs {
            let face = FaceId {
                cell: cdef.cell_id,
                dir,
            };
            let ext = layout.external_mounts.get(&face).copied();
            let mut w = w_base;
            match doctrine {
                TargetRegionDoctrine::ThrusterNozzles => {
                    if matches!(comp, FixedCompartment::EngineRoom { .. }) || dir == Dir6::Aft {
                        w = w_thruster;
                    }
                }
                TargetRegionDoctrine::WeaponMounts => {
                    if matches!(comp, FixedCompartment::OrdnanceMagazine)
                        || ext.is_some_and(|e| rules.ext_has_firepower[external_mount_idx(e)])
                    {
                        w = w_weapons;
                    }
                }
                TargetRegionDoctrine::PointDefenseAirlocks => {
                    if matches!(
                        ext,
                        Some(
                            ExternalMountKind::PointDefenseCluster
                                | ExternalMountKind::ExternalCraftDockRack
                                | ExternalMountKind::LightReconPdPod
                        )
                    ) || comp.is_space_bay()
                    {
                        w = w_pd;
                    }
                }
                TargetRegionDoctrine::ThermalPowerTrunk => {
                    if matches!(
                        comp,
                        FixedCompartment::EnergyPool | FixedCompartment::ThermalChamber
                    ) || matches!(ext, Some(ExternalMountKind::DeployableRadiatorFin))
                    {
                        w = w_thermal;
                    }
                }
                TargetRegionDoctrine::CommandBridgeSensors => {
                    if matches!(comp, FixedCompartment::CitadelBridge)
                        || matches!(ext, Some(ExternalMountKind::LightReconPdPod))
                    {
                        w = w_bridge;
                    }
                }
                TargetRegionDoctrine::Balanced => {
                    if ext.is_some() {
                        w = w_bal_mount;
                    }
                }
            }
            candidates.push((face, w));
            total_w += w;
        }
    }

    if total_w == 0 {
        return None;
    }
    let pick = (seed % u64::from(total_w)) as u32;
    let mut acc = 0u32;
    for (face, w) in candidates {
        acc += w;
        if pick < acc {
            return Some(face);
        }
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn push_hit_event(
    state: &mut ShipDeckRuntimeState,
    day: u64,
    deck_z: i8,
    cell_id: CellId,
    face_dir: Dir6,
    summary_zh: String,
    severity: &str,
    max_events: usize,
) {
    state.recent_hit_events.push(DeckHitTelemetryEvent {
        day,
        deck_z,
        cell_id,
        face_dir,
        summary_zh,
        severity: severity.to_string(),
    });
    if state.recent_hit_events.len() > max_events {
        let excess = state.recent_hit_events.len() - max_events;
        state.recent_hit_events.drain(0..excess);
    }
}
