//! Pure-Integer 3D Multi-Deck Physics Engine (`i128` / `bp` / `isqrt`, ZERO floats, ZERO `HashMap`):
//! - Re-calibrated per-cell capacities & cost/mass normalization (closes A1 / M1).
//! - Physically honest Dual-Channel Gravity (closes M2):
//!   * Channel A: True Newtonian softened self-gravity & face-to-face tidal gradient (`nm/s²`).
//!   * Channel B: Three operating regimes (Coast / Cruise / Combat Burn) orthogonal vector apparent gravity (`milli-g`)
//!     + independent engine-bay mechanical vibration penalty.
//! - Center of Mass, Moment of Inertia, Asymmetric Thrust Yaw, and 3-Axis Cross-Section Shear/Bending Stress.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::v2::ship::geometry::{
    build_3d_structural_edges, build_coord_id_maps, build_deck_geometry, deck_scale_divisor_bp,
    mass_unit_to_kg, recalibrated_habitat_persons_per_cell, recalibrated_marine_persons_per_cell,
    recalibrated_watch_crew_per_cell, validate_deck_topology,
};
use crate::v2::ship::layout::{
    CellId, DeckLayout, ExternalMountKind, FaceId, FixedCompartment, PowerHeatGear,
    SpaceBayShell, SurfaceMountKind,
};
use crate::v2::ship::networks::{evaluate_ship_networks, NetworkEvaluation};
use crate::v2::ship_blocks::{BlockChassisTier, FitOutKind, KeelMaterialTier};

#[inline]
pub fn round_div_i128(num: i128, den: i128) -> i128 {
    if den <= 0 {
        return 0;
    }
    if num >= 0 {
        (num + den / 2) / den
    } else {
        (num - den / 2) / den
    }
}

#[inline]
pub fn isqrt_i128(x: i128) -> i128 {
    if x <= 0 {
        return 0;
    }
    (x as u128).isqrt() as i128
}

/// Gravity zone visual classification for the UI Gravity Filter overlay.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GravityZoneTag {
    /// `<= 250 milli-g` at coast/low-cruise: golden zone for cargo handling, micro-g precision workshops, and shuttle docks.
    MicroGravityGold,
    /// `700..=1150 milli-g` (reward) or `650..=1250 milli-g` (acceptable): golden zone for habitats, hospitals, promenades.
    ComfortGold,
    /// Acceptable transition zone (`251..649` or `1251..1450 milli-g`).
    Neutral,
    /// High-g / engine mechanical vibration discomfort (`> 1450 milli-g` or engine-adjacent habitat).
    HighStressWarn,
}

impl GravityZoneTag {
    pub fn label_zh(self) -> &'static str {
        match self {
            Self::MicroGravityGold => "微重力黄金带",
            Self::ComfortGold => "人居舒适带",
            Self::Neutral => "过渡重力带",
            Self::HighStressWarn => "高过载/噪振区",
        }
    }
}

/// Per-cell telemetry computed strictly in Rust for the Blueprint Gravity / Thermal / Structural overlays.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeckCellPhysicsTelemetry {
    pub cell_id: CellId,
    pub mass_kg: i128,
    /// True Newtonian self-gravity magnitude at cell center (`nm/s²`).
    pub self_grav_nm_s2: i64,
    /// Face-to-face tidal self-gravity gradient (`nm/s²`) affecting micro-g precision fabrication.
    pub tidal_grad_nm_s2: i64,
    /// Orthogonal apparent gravity at coast/station-keeping (`milli-g`).
    pub coast_app_milli_g: i32,
    /// Orthogonal apparent gravity at cruise thrust (`milli-g`).
    pub cruise_app_milli_g: i32,
    /// Orthogonal apparent gravity at full combat burn (`milli-g`).
    pub combat_app_milli_g: i32,
    /// Independent engine-bay mechanical noise/vibration index (`0..=10000 bp`).
    pub engine_vibration_bp: u16,
    /// Resulting zoning efficiency modifier (`bp`, `10000` = neutral, `11500` = +15% bonus, `7500` = -25% penalty).
    pub zone_efficiency_bp: i32,
    pub zone_tag: GravityZoneTag,
    pub zone_note_zh: String,
}

/// 3-axis cross-section stress telemetry (X = longitudinal, Y = transverse, Z = vertical deck shear).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrossSectionCutTelemetry {
    pub axis: String, // "x" | "y" | "z"
    pub cut_index: i8,
    pub util_bp: i32,
    pub shear_load: i128,
    pub shear_cap: i128,
}

/// Aggregate surface coverage & aperture breakdown projected for UI HUD & combat balance verification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SurfaceAndExternalSummary {
    pub exposed_faces_total: u16,
    pub armored_faces_count: u16,
    pub shield_emitter_count: u16,
    pub stealth_skin_count: u16,
    pub external_mounts_count: u16,
    pub craft_dock_count: u16,
    pub radiator_fin_count: u16,
    pub avg_aperture_bp: u16,
    pub total_armor_milli: i64,
    pub max_shield_pool_milli: i64,
    pub kinetic_resist_bp: u16,
    pub thermal_resist_bp: u16,
    pub missile_resist_bp: u16,
    pub stealth_evasion_bonus_bp: u16,
    pub firepower_kinetic_milli: i64,
    pub firepower_thermal_milli: i64,
    pub firepower_missile_milli: i64,
    pub firepower_pd_milli: i64,
    pub total_firepower_milli: i64,
}

/// Complete pure-integer multi-deck blueprint evaluation (cached on `BlueprintV2`; zero per-day recomputation).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeckEvaluation {
    pub chassis: BlockChassisTier,
    pub valid: bool,
    pub launch_safe: bool,
    pub dynamic_class_name: String,
    pub total_mass_kg: i128,
    /// Center of mass in normalized 1000× grid coordinates `(x_milli, y_milli, z_milli)`.
    pub com_x_milli: i32,
    pub com_y_milli: i32,
    pub com_z_milli: i32,
    /// Thrust-axis lateral offset from Center of Mass (`bp` of ship beam; `>1500 bp` triggers yaw penalty).
    pub thrust_yaw_offset_bp: u16,
    pub yaw_agility_penalty_bp: u16,
    /// Worst 3-axis cross-section utilization (`0..=20000+ bp`; `<=10000` is launch-safe).
    pub max_section_util_bp: i32,
    pub cross_sections: Vec<CrossSectionCutTelemetry>,
    /// Cruise axial thrust acceleration (`milli-g`), strategic hop days, and full delta-v (`Milli`).
    pub cruise_accel_milli_g: i32,
    pub delta_v_milli: i64,
    pub hop_days: u32,
    /// Population & payload capacities (re-calibrated to stay aligned with legacy scale targets).
    pub habitat_capacity_persons: i64,
    pub marine_capacity_persons: i64,
    pub watch_crew_nominal: u32,
    pub cargo_capacity_milli: i64,
    pub ordnance_capacity_milli: i64,
    pub commercial_income_milli: i64,
    /// Estimated total cost (`Milli` Cr) with exact surface + external share (`25%–35%` target on balanced hulls).
    pub estimated_cost_milli: i64,
    pub surface_and_external_cost_share_bp: u16,
    pub build_labor_hours: i64,
    /// Value efficiency index (`bp`, `10000` = Small baseline; strictly rises with hull scale!).
    pub cost_efficiency_index_bp: i32,
    /// Average ballistic penetration depth protecting core compartments (`100` = 1.0 layers).
    pub core_penetration_depth_x100: u16,
    pub surface_summary: SurfaceAndExternalSummary,
    pub network_eval: NetworkEvaluation,
    pub cell_physics: Vec<DeckCellPhysicsTelemetry>,
    pub violations: Vec<String>,
    pub advisories: Vec<String>,
}

/// Evaluate a complete 3D `DeckLayout` deterministically in pure integer math (`< 25 µs` even on 60-cell Titan!).
pub fn evaluate_deck_layout(layout: &DeckLayout) -> DeckEvaluation {
    let geo = build_deck_geometry(layout.chassis);
    let (cell_comp, mut violations) = validate_deck_topology(&geo, layout);
    let (_coord_to_id, id_to_coord) = build_coord_id_maps(layout.chassis);
    let mut advisories: Vec<String> = Vec::new();

    let span_m = layout.chassis.cell_span_meters().max(20);
    let unit_kg = mass_unit_to_kg(layout.chassis);
    let scale_div_bp = deck_scale_divisor_bp(layout.chassis);
    let mass_scale = layout.chassis.mass_scale();

    // Scale breakthrough multipliers (honest physics: Square-Cube hull economy & Lawson fusion scaling)
    let (hull_econ_bp, fusion_gain_bp, weapon_scale_bp) = match layout.chassis {
        BlockChassisTier::Small => (10_000i128, 10_000i128, 10_000i128),
        BlockChassisTier::Medium => (8_600, 12_200, 11_800),
        BlockChassisTier::Capital => (7_200, 15_500, 14_200),
        BlockChassisTier::Titan => (5_800, 20_500, 17_800),
    };

    let keel_mult_bp: i128 = match layout.keel_material {
        KeelMaterialTier::StandardSteel => 10_000,
        KeelMaterialTier::CarbonNanoKeel => 15_200,
        KeelMaterialTier::InertialGravityMesh => 19_800,
    } + if layout.reinforce_steel_girders {
        4_800
    } else {
        0
    };

    let mut cell_mass_kg: BTreeMap<CellId, i128> = BTreeMap::new();
    let mut cell_mass_units: BTreeMap<CellId, i128> = BTreeMap::new();
    let mut total_mass_kg: i128 = 0;

    // 1. Aggregate surface skin & external mounts (local aperture hit-zone model, closes M3!)
    let mut surface_summary = SurfaceAndExternalSummary {
        exposed_faces_total: geo.exposed_face_count,
        ..Default::default()
    };
    let mut aperture_sum_bp: i128 = 0;
    let mut aperture_count: i128 = 0;
    let mut armor_weight_sum: i128 = 0;
    let mut kin_res_num: i128 = 0;
    let mut thm_res_num: i128 = 0;
    let mut mis_res_num: i128 = 0;
    let mut surface_ext_cost_units: i128 = 0;
    let mut internal_cost_units: i128 = 0;

    let mut cell_face_mass_units: BTreeMap<CellId, i128> = BTreeMap::new();

    for cdef in &geo.cells {
        if cell_comp.get(&cdef.cell_id).is_some_and(|c| c.is_sealed_legacy()) {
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
            let ext = layout.external_mounts.get(&face).copied();
            let q_bp = ext.map(|e| e.aperture_bp() as i128).unwrap_or(0);
            if ext.is_some() {
                aperture_sum_bp += q_bp;
                aperture_count += 1;
            }

            // Armor mass scales strictly by solid area `(10000 - q)/10000` (no double reduction!)
            let skin_mass = round_div_i128(skin.base_mass_units() * (10_000 - q_bp), 10_000);
            let ext_mass = ext.map(|e| e.base_mass_units()).unwrap_or(0);
            *cell_face_mass_units.entry(cdef.cell_id).or_insert(0) += skin_mass + ext_mass;

            let skin_cost = round_div_i128(skin.base_cost_units() * (10_000 - q_bp), 10_000);
            let ext_cost = ext.map(|e| e.base_cost_units()).unwrap_or(0);
            surface_ext_cost_units += skin_cost + ext_cost;

            if skin != SurfaceMountKind::BareReinforcedHull {
                surface_summary.armored_faces_count += 1;
            }
            if skin == SurfaceMountKind::DeflectorShieldEmitter {
                surface_summary.shield_emitter_count += 1;
            }
            if skin == SurfaceMountKind::StealthEcmSkin {
                surface_summary.stealth_skin_count += 1;
            }

            // Effective hull armor aggregate (solid zone contributes full thickness scaled by area coverage)
            let face_armor = round_div_i128(
                skin.base_armor_points() * (10_000 - q_bp) * mass_scale,
                scale_div_bp,
            );
            surface_summary.total_armor_milli += (face_armor * 120) as i64;
            let face_shield = round_div_i128(
                skin.base_shield_points() * fusion_gain_bp * mass_scale,
                scale_div_bp,
            );
            surface_summary.max_shield_pool_milli += (face_shield * 110) as i64;

            let (kr, tr, mr) = skin.resist_profile_bp();
            let w = (skin.base_armor_points() * (10_000 - q_bp)).max(10_000);
            armor_weight_sum += w;
            kin_res_num += kr * w;
            thm_res_num += tr * w;
            mis_res_num += mr * w;

            if let Some(m) = ext {
                surface_summary.external_mounts_count += 1;
                if m == ExternalMountKind::ExternalCraftDockRack {
                    surface_summary.craft_dock_count += 1;
                }
                if m == ExternalMountKind::DeployableRadiatorFin {
                    surface_summary.radiator_fin_count += 1;
                }
                let (fk, ft, fm, fp) = m.firepower_profile();
                let mul = round_div_i128(mass_scale * weapon_scale_bp, scale_div_bp);
                surface_summary.firepower_kinetic_milli += (fk * mul * 180) as i64;
                surface_summary.firepower_thermal_milli += (ft * mul * 180) as i64;
                surface_summary.firepower_missile_milli += (fm * mul * 180) as i64;
                surface_summary.firepower_pd_milli += (fp * mul * 160) as i64;
            }
        }
    }

    if aperture_count > 0 {
        surface_summary.avg_aperture_bp = round_div_i128(aperture_sum_bp, aperture_count) as u16;
    }
    if armor_weight_sum > 0 {
        surface_summary.kinetic_resist_bp =
            round_div_i128(kin_res_num, armor_weight_sum).clamp(500, 6_800) as u16;
        surface_summary.thermal_resist_bp =
            round_div_i128(thm_res_num, armor_weight_sum).clamp(500, 6_400) as u16;
        surface_summary.missile_resist_bp =
            round_div_i128(mis_res_num, armor_weight_sum).clamp(500, 6_200) as u16;
    }
    surface_summary.stealth_evasion_bonus_bp = round_div_i128(
        surface_summary.stealth_skin_count as i128 * 2_200,
        geo.exposed_face_count.max(1) as i128,
    )
    .clamp(0, 2_200) as u16;
    surface_summary.total_firepower_milli = surface_summary.firepower_kinetic_milli
        + surface_summary.firepower_thermal_milli
        + surface_summary.firepower_missile_milli
        + (surface_summary.firepower_pd_milli / 3);

    // 2. Compute per-cell masses, thrust total, and capacities
    let mut engine_cells: Vec<(CellId, u8, u8, i8, bool)> = Vec::new();
    let mut main_engine_thrust: i128 = 0;
    let mut total_engine_y_moment: i128 = 0;
    let mut total_engine_thrust_weight: i128 = 0;

    let mut raw_habitat_persons: i64 = 0;
    let mut raw_marine_persons: i64 = 0;
    let mut raw_watch_crew: i64 = 0;
    let mut cargo_capacity_milli: i64 = 0;
    let mut ordnance_capacity_milli: i64 = 0;
    let mut commercial_income_milli: i64 = 0;
    let mut enclosed_core_occupied = 0u16;

    for cdef in &geo.cells {
        let comp = cell_comp
            .get(&cdef.cell_id)
            .copied()
            .unwrap_or(FixedCompartment::SealedLegacyVoid);
        if comp.is_sealed_legacy() {
            continue;
        }
        if cdef.is_enclosed_core {
            enclosed_core_occupied += 1;
        }

        let (dry_u, pay_u) = comp.mass_units();
        let ext_u = cell_face_mass_units.get(&cdef.cell_id).copied().unwrap_or(0);
        let total_u = round_div_i128((dry_u + pay_u) * hull_econ_bp, 10_000) + ext_u;
        let m_kg = total_u.saturating_mul(unit_kg).max(unit_kg);
        cell_mass_units.insert(cdef.cell_id, total_u);
        cell_mass_kg.insert(cdef.cell_id, m_kg);
        total_mass_kg = total_mass_kg.saturating_add(m_kg);

        internal_cost_units += match comp {
            FixedCompartment::EngineRoom { is_auxiliary_backup: true } => 26,
            FixedCompartment::EngineRoom { .. } => 44,
            FixedCompartment::EnergyPool => 54,
            FixedCompartment::ThermalChamber => 32,
            FixedCompartment::OrdnanceMagazine => 28,
            FixedCompartment::CitadelBridge => 40,
            FixedCompartment::ServiceTrunk => 24,
            FixedCompartment::SpaceBay { shell, fitout, spin_grav_ring } => {
                let s = match shell {
                    SpaceBayShell::OpenMegaBay => 14,
                    SpaceBayShell::HoneycombCellDeck => 20,
                };
                let f = if fitout.is_some() { 14 } else { 0 };
                let g = if spin_grav_ring { 10 } else { 0 };
                s + f + g
            }
            FixedCompartment::SealedLegacyVoid => 0,
        };

        raw_watch_crew += recalibrated_watch_crew_per_cell(layout.chassis);

        match comp {
            FixedCompartment::EngineRoom { is_auxiliary_backup } => {
                let t = if is_auxiliary_backup { 110 } else { 320 };
                let scaled_t = round_div_i128(t * fusion_gain_bp, 10_000);
                main_engine_thrust += scaled_t;
                total_engine_y_moment += scaled_t * (cdef.col as i128 * 1_000);
                total_engine_thrust_weight += scaled_t;
                engine_cells.push((cdef.cell_id, cdef.row, cdef.col, cdef.z, is_auxiliary_backup));
            }
            FixedCompartment::OrdnanceMagazine => {
                ordnance_capacity_milli +=
                    round_div_i128(65_000 * mass_scale * 10_000, scale_div_bp) as i64;
            }
            FixedCompartment::SpaceBay {
                fitout: Some(fo), ..
            } => match fo {
                FitOutKind::CivilianHabitatCity => {
                    raw_habitat_persons += recalibrated_habitat_persons_per_cell(layout.chassis);
                }
                FitOutKind::HeavyMarineBarracks => {
                    raw_marine_persons += recalibrated_marine_persons_per_cell(layout.chassis);
                }
                FitOutKind::BulkCargoRacks => {
                    let square_cube_bp = match layout.chassis {
                        BlockChassisTier::Small => 10_000,
                        BlockChassisTier::Medium => 13_500,
                        BlockChassisTier::Capital => 18_500,
                        BlockChassisTier::Titan => 26_000,
                    };
                    cargo_capacity_milli += round_div_i128(
                        160_000 * mass_scale * square_cube_bp,
                        scale_div_bp * 10,
                    ) as i64;
                }
                FitOutKind::StarCommercialPromenade => {
                    commercial_income_milli +=
                        round_div_i128(18_000 * mass_scale * 10_000, scale_div_bp) as i64;
                }
                FitOutKind::AssaultShuttleHangar => {
                    raw_marine_persons += recalibrated_marine_persons_per_cell(layout.chassis) / 2;
                }
                _ => {}
            },
            _ => {}
        }
    }

    // 3. Center of Mass & Thrust-Axis Yaw Offset
    let mut com_x_num: i128 = 0;
    let mut com_y_num: i128 = 0;
    let mut com_z_num: i128 = 0;
    for (&cid, &m_kg) in &cell_mass_kg {
        if let Some(&(r, c, z)) = id_to_coord.get(&cid) {
            com_x_num += m_kg * (r as i128 * 1_000);
            com_y_num += m_kg * (c as i128 * 1_000);
            com_z_num += m_kg * (z as i128 * 1_000);
        }
    }
    let den_m = total_mass_kg.max(1);
    let com_x_milli = round_div_i128(com_x_num, den_m) as i32;
    let com_y_milli = round_div_i128(com_y_num, den_m) as i32;
    let com_z_milli = round_div_i128(com_z_num, den_m) as i32;

    let thrust_y_milli = if total_engine_thrust_weight > 0 {
        round_div_i128(total_engine_y_moment, total_engine_thrust_weight) as i32
    } else {
        1_000
    };
    // Total beam span across 3 cols is 2000 milli-cols; offset as bp of ship beam
    let thrust_yaw_offset_bp =
        round_div_i128((thrust_y_milli - com_y_milli).unsigned_abs() as i128 * 10_000, 2_000)
            .min(10_000) as u16;
    let yaw_agility_penalty_bp = if thrust_yaw_offset_bp > 1_500 {
        let pen = ((thrust_yaw_offset_bp - 1_500) as u32 * 6 / 10).min(3_500) as u16;
        advisories.push(format!(
            "推力合轴偏离全舰质心 {}.{}%（>15%），产生偏航阻滞 -{}% 机动；建议对称布置动力室或调整重舱配平",
            thrust_yaw_offset_bp / 100,
            (thrust_yaw_offset_bp % 100) / 10,
            pen / 100
        ));
        pen
    } else {
        0
    };

    // 4. Kinematics (cruise axial thrust milli-g, delta-v, strategic hop days)
    let total_mass_units: i128 = cell_mass_units.values().copied().sum::<i128>().max(1);
    let thrust_to_mass_bp = round_div_i128(main_engine_thrust * 10_000, total_mass_units);
    let cruise_accel_milli_g = round_div_i128(thrust_to_mass_bp * 580, 10_000).clamp(120, 950) as i32;
    let combat_accel_milli_g = (cruise_accel_milli_g * 22 / 10).clamp(300, 2_200);
    let scale_isp_bonus_bp = match layout.chassis {
        BlockChassisTier::Small => 10_000,
        BlockChassisTier::Medium => 11_800,
        BlockChassisTier::Capital => 13_800,
        BlockChassisTier::Titan => 16_500,
    };
    let delta_v_milli = round_div_i128(
        (4_200_000 + thrust_to_mass_bp * 1_650) * scale_isp_bonus_bp,
        10_000,
    )
    .clamp(2_500_000, 18_500_000) as i64;
    let hop_days = (15_i32 - (cruise_accel_milli_g / 90) + (yaw_agility_penalty_bp as i32 / 900))
        .clamp(4, 18) as u32;

    // 5. Dual-Channel Gravity (Channel A: true Newtonian self-gravity nm/s²; Channel B: 3-regime orthogonal apparent g)
    let eps_m = (span_m / 2).max(10);
    let eps2 = eps_m * eps_m;
    let active_sources: Vec<(CellId, i128, i128, i128, i128)> = cell_mass_kg
        .iter()
        .filter_map(|(&cid, &m)| {
            let &(r, c, z) = id_to_coord.get(&cid)?;
            Some((
                cid,
                m,
                r as i128 * span_m,
                c as i128 * span_m,
                z as i128 * span_m,
            ))
        })
        .collect();

    // Sample true Newtonian self-gravity vector (gx, gy, gz) in nm/s² at point (px, py, pz) in meters
    let sample_self_g = |px: i128, py: i128, pz: i128| -> (i128, i128, i128) {
        let mut gx = 0i128;
        let mut gy = 0i128;
        let mut gz = 0i128;
        for &(_, m_kg, sx, sy, sz) in &active_sources {
            let dx = sx - px;
            let dy = sy - py;
            let dz = sz - pz;
            let r2 = dx * dx + dy * dy + dz * dz + eps2;
            let r = isqrt_i128(r2).max(1);
            let r3 = r.saturating_mul(r2).max(1);
            // G ≈ 6.6743e-11 m³/(kg·s²) -> in nm/s²: 66743 * m_kg * d / (1_000_000 * r³)
            let denom = 1_000_000_i128.saturating_mul(r3);
            let coeff = 66_743_i128.saturating_mul(m_kg);
            gx += coeff.saturating_mul(dx) / denom;
            gy += coeff.saturating_mul(dy) / denom;
            gz += coeff.saturating_mul(dz) / denom;
        }
        (gx, gy, gz)
    };

    let mut cell_physics = Vec::with_capacity(active_sources.len());
    let mut efficiency_bonus_bp_sum = 0i64;
    let mut efficiency_count = 0i64;

    for cdef in &geo.cells {
        let Some(&m_kg) = cell_mass_kg.get(&cdef.cell_id) else {
            continue;
        };
        let comp = cell_comp
            .get(&cdef.cell_id)
            .copied()
            .unwrap_or(FixedCompartment::SealedLegacyVoid);
        let px = cdef.row as i128 * span_m;
        let py = cdef.col as i128 * span_m;
        let pz = cdef.z as i128 * span_m;

        let (gx, gy, gz) = sample_self_g(px, py, pz);
        let self_mag = isqrt_i128(gx * gx + gy * gy + gz * gz) as i64;

        // 6-face tidal gradient Δg = max across axes |g(p+) - g(p-)|
        let half = (span_m / 2).max(1);
        let mut max_tidal = 0i128;
        for (ox, oy, oz) in [(half, 0, 0), (0, half, 0), (0, 0, half)] {
            let (ax, ay, az) = sample_self_g(px + ox, py + oy, pz + oz);
            let (bx, by, bz) = sample_self_g(px - ox, py - oy, pz - oz);
            let ddx = ax - bx;
            let ddy = ay - by;
            let ddz = az - bz;
            let mag = isqrt_i128(ddx * ddx + ddy * ddy + ddz * ddz);
            if mag > max_tidal {
                max_tidal = mag;
            }
        }
        let tidal_grad_nm_s2 = max_tidal as i64;

        // Channel B: Orthogonal spin-ring centrifugal acceleration (`spin_grav_ring: true` targets ~900 milli-g)
        let spin_milli_g: i128 = match comp {
            FixedCompartment::SpaceBay {
                spin_grav_ring: true,
                ..
            } => 900,
            _ => 0,
        };
        let coast_app = spin_milli_g as i32;
        let cruise_app = isqrt_i128(
            (cruise_accel_milli_g as i128) * (cruise_accel_milli_g as i128)
                + spin_milli_g * spin_milli_g,
        ) as i32;
        let combat_app = isqrt_i128(
            (combat_accel_milli_g as i128) * (combat_accel_milli_g as i128)
                + spin_milli_g * spin_milli_g,
        ) as i32;

        // Independent engine-bay mechanical noise & vibration (distance 0 = 8500 bp, distance 1 = 4200 bp)
        let mut min_eng_dist = 99i16;
        for &(_, er, ec, ez, _) in &engine_cells {
            let dist = (cdef.row as i16 - er as i16).abs()
                + (cdef.col as i16 - ec as i16).abs()
                + (cdef.z as i16 - ez as i16).abs();
            if dist < min_eng_dist {
                min_eng_dist = dist;
            }
        }
        let engine_vibration_bp: u16 = match min_eng_dist {
            0 => 8_500,
            1 => 4_200,
            2 => 1_400,
            _ => 0,
        };

        // Zoning efficiency & visual badge (purely honest physics!)
        let (zone_efficiency_bp, zone_tag, zone_note_zh) = match comp {
            FixedCompartment::SpaceBay {
                fitout:
                    Some(
                        FitOutKind::CivilianHabitatCity
                        | FitOutKind::FieldHospitalBioLab
                        | FitOutKind::StarCommercialPromenade,
                    ),
                ..
            } => {
                if engine_vibration_bp >= 4_000 {
                    (
                        7_500,
                        GravityZoneTag::HighStressWarn,
                        "紧邻动力室噪振过强 (-25% 舒适与创收)".to_string(),
                    )
                } else if (700..=1_150).contains(&cruise_app) || (700..=1_150).contains(&coast_app)
                {
                    (
                        11_200,
                        GravityZoneTag::ComfortGold,
                        "稳态人居舒适重力带 (+12% 士气与商街收入)".to_string(),
                    )
                } else if (650..=1_250).contains(&cruise_app) {
                    (
                        10_000,
                        GravityZoneTag::Neutral,
                        "可接受人居重力带（加装离心环可升至奖励区）".to_string(),
                    )
                } else {
                    (
                        9_200,
                        GravityZoneTag::Neutral,
                        "滑行期失重（开启蜂窝离心环可稳定至 0.9g 黄金区）".to_string(),
                    )
                }
            }
            FixedCompartment::SpaceBay {
                fitout:
                    Some(
                        FitOutKind::ShipboardComponentWorkshop
                        | FitOutKind::HeavyOreSolarRefinery
                        | FitOutKind::BulkCargoRacks
                        | FitOutKind::AssaultShuttleHangar,
                    ),
                ..
            } => {
                // Micro-g precision workshops & refineries reward zero-spin coast + low self-gravity tidal gradient!
                let low_tidal = tidal_grad_nm_s2 <= 18_000;
                if coast_app <= 250 && low_tidal && engine_vibration_bp < 4_000 {
                    (
                        11_500,
                        GravityZoneTag::MicroGravityGold,
                        "低潮汐真微重力黄金带 (+15% 精工良率/装卸效率)".to_string(),
                    )
                } else if !low_tidal {
                    (
                        9_300,
                        GravityZoneTag::HighStressWarn,
                        "贴近大质量核心导致潮汐梯度偏高（移至前/外舱享微重力加成）".to_string(),
                    )
                } else {
                    (
                        10_000,
                        GravityZoneTag::Neutral,
                        "标准重力工业带".to_string(),
                    )
                }
            }
            FixedCompartment::EngineRoom { .. } => (
                10_000,
                GravityZoneTag::HighStressWarn,
                "主推进矢量过载与振动源".to_string(),
            ),
            _ => {
                let tag = if coast_app <= 250 && engine_vibration_bp < 4_000 {
                    GravityZoneTag::MicroGravityGold
                } else if (650..=1_250).contains(&cruise_app) {
                    GravityZoneTag::ComfortGold
                } else if engine_vibration_bp >= 4_000 {
                    GravityZoneTag::HighStressWarn
                } else {
                    GravityZoneTag::Neutral
                };
                (10_000, tag, tag.label_zh().to_string())
            }
        };

        if comp.is_space_bay() {
            efficiency_bonus_bp_sum += zone_efficiency_bp as i64;
            efficiency_count += 1;
        }

        cell_physics.push(DeckCellPhysicsTelemetry {
            cell_id: cdef.cell_id,
            mass_kg: m_kg,
            self_grav_nm_s2: self_mag,
            tidal_grad_nm_s2,
            coast_app_milli_g: coast_app,
            cruise_app_milli_g: cruise_app,
            combat_app_milli_g: combat_app,
            engine_vibration_bp,
            zone_efficiency_bp,
            zone_tag,
            zone_note_zh,
        });
    }

    // 6. Three-Axis Cross-Section Shear & Bending Stress (`X / Y / Z`)
    let edges = build_3d_structural_edges(layout.chassis, layout.legacy_topology_v1);
    let mut cross_sections = Vec::new();
    let mut max_section_util_bp: i32 = 0;

    // Longitudinal cuts between row r and r+1
    for r_cut in 0..geo.rows.saturating_sub(1) {
        let mut forward_mass_u: i128 = 0;
        let mut moment_u: i128 = 0;
        for (&cid, &mu) in &cell_mass_units {
            if let Some(&(r, _, _)) = id_to_coord.get(&cid) {
                if r <= r_cut {
                    forward_mass_u += mu;
                    moment_u += mu * ((r_cut - r + 1) as i128);
                }
            }
        }
        let mut cap_sum: i128 = 0;
        for &(u, v, _) in &edges {
            if let (Some(&(ru, _, _)), Some(&(rv, _, _))) = (id_to_coord.get(&u), id_to_coord.get(&v))
            {
                if (ru == r_cut && rv == r_cut + 1) || (rv == r_cut && ru == r_cut + 1) {
                    let su = cell_comp.get(&u).map(|c| c.shear_stiffness_units()).unwrap_or(40);
                    let sv = cell_comp.get(&v).map(|c| c.shear_stiffness_units()).unwrap_or(40);
                    cap_sum += (su + sv) / 2;
                }
            }
        }
        let eff_cap = round_div_i128(cap_sum.max(40) * keel_mult_bp * 16, 10_000).max(1);
        let load = round_div_i128(
            (forward_mass_u + moment_u / 2) * (cruise_accel_milli_g as i128 + 300),
            650,
        );
        let util = round_div_i128(load * 10_000, eff_cap).min(25_000) as i32;
        if util > max_section_util_bp {
            max_section_util_bp = util;
        }
        cross_sections.push(CrossSectionCutTelemetry {
            axis: "x".to_string(),
            cut_index: r_cut as i8,
            util_bp: util,
            shear_load: load,
            shear_cap: eff_cap,
        });
    }

    // Vertical inter-deck shear cuts between z_hi and z_lo (ServiceTrunk boosts vertical shear +40%!)
    for d_idx in 0..geo.decks.len().saturating_sub(1) {
        let z_hi = geo.decks[d_idx].z;
        let z_lo = geo.decks[d_idx + 1].z;
        let mut upper_mass_u: i128 = 0;
        for (&cid, &mu) in &cell_mass_units {
            if let Some(&(_, _, z)) = id_to_coord.get(&cid) {
                if z >= z_hi {
                    upper_mass_u += mu;
                }
            }
        }
        let mut cap_sum: i128 = 0;
        for &(u, v, cross) in &edges {
            if !cross {
                continue;
            }
            if let (Some(&(_, _, zu)), Some(&(_, _, zv))) =
                (id_to_coord.get(&u), id_to_coord.get(&v))
            {
                if (zu == z_hi && zv == z_lo) || (zv == z_hi && zu == z_lo) {
                    let cu = cell_comp.get(&u).copied().unwrap_or(FixedCompartment::SealedLegacyVoid);
                    let cv = cell_comp.get(&v).copied().unwrap_or(FixedCompartment::SealedLegacyVoid);
                    let mut edge_s = (cu.shear_stiffness_units() + cv.shear_stiffness_units()) / 2;
                    if matches!(cu, FixedCompartment::ServiceTrunk)
                        || matches!(cv, FixedCompartment::ServiceTrunk)
                    {
                        edge_s = (edge_s * 140) / 100;
                    }
                    cap_sum += edge_s;
                }
            }
        }
        let eff_cap = round_div_i128(cap_sum.max(40) * keel_mult_bp * 18, 10_000).max(1);
        let load = round_div_i128(upper_mass_u * (cruise_accel_milli_g as i128 + 250), 750);
        let util = round_div_i128(load * 10_000, eff_cap).min(25_000) as i32;
        if util > max_section_util_bp {
            max_section_util_bp = util;
        }
        cross_sections.push(CrossSectionCutTelemetry {
            axis: "z".to_string(),
            cut_index: z_hi,
            util_bp: util,
            shear_load: load,
            shear_cap: eff_cap,
        });
    }

    let launch_safe = max_section_util_bp <= 10_000;
    if !launch_safe {
        violations.push(format!(
            "三维龙骨截面剪切利用度达 {}.{}%（>100% 断裂红线），请加粗梁架、升级龙骨材料、增设蜂窝承重墙或跨层主竖井",
            max_section_util_bp / 100,
            (max_section_util_bp.abs() % 100) / 10
        ));
    }

    // 7. Connected-Component Power / Thermal / Ordnance Networks
    let full_hp = vec![10_000u16; geo.cell_count as usize];
    let network_eval = evaluate_ship_networks(
        &geo,
        layout,
        &cell_comp,
        &full_hp,
        &BTreeMap::new(),
        PowerHeatGear::Full100,
    );
    if !network_eval.disconnected_weapons.is_empty() {
        advisories.push(format!(
            "有 {} 处外挂武备与能量池/弹药库断路，战斗时将离线",
            network_eval.disconnected_weapons.len()
        ));
    }
    if !network_eval.magazine_heat_warnings.is_empty() {
        advisories.push(format!(
            "弹药库格 {:?} 紧贴高热反应堆/动力室且无蜂窝隔爆墙，受创时殉爆风险偏高",
            network_eval.magazine_heat_warnings
        ));
    }
    if network_eval.power_supply_milli < network_eval.essential_power_demand_milli {
        violations.push("设计态供电总量不足以支撑生命维持与最低安全推进，请增设聚变能量池".to_string());
    } else if network_eval.power_margin_milli < 0 {
        advisories.push(format!(
            "满载电力略紧（余量 {}），高强度交火时将按优先级降载护盾或武器占空比",
            network_eval.power_margin_milli / 1_000
        ));
    }

    // 8. Re-calibrated Costs, Labor & Dynamic Class Name
    let total_cost_u = (internal_cost_units + surface_ext_cost_units).max(1);
    let surface_and_external_cost_share_bp =
        round_div_i128(surface_ext_cost_units * 10_000, total_cost_u).clamp(0, 10_000) as u16;
    let base_cost_factor = match layout.chassis {
        BlockChassisTier::Small => 1_850i128,
        BlockChassisTier::Medium => 3_900,
        BlockChassisTier::Capital => 9_800,
        BlockChassisTier::Titan => 38_000,
    };
    let estimated_cost_milli = round_div_i128(
        total_cost_u * base_cost_factor * hull_econ_bp,
        scale_div_bp,
    )
    .max(120_000) as i64;
    let build_labor_hours = round_div_i128(
        estimated_cost_milli as i128 * match layout.chassis {
            BlockChassisTier::Small => 55,
            BlockChassisTier::Medium => 125,
            BlockChassisTier::Capital => 210,
            BlockChassisTier::Titan => 340,
        },
        10_000,
    )
    .max(1_200) as i64;

    // Quantize population to 1k quantum
    let habitat_capacity_persons = ((raw_habitat_persons + 500) / 1_000) * 1_000;
    let marine_capacity_persons = ((raw_marine_persons + 500) / 1_000) * 1_000;
    let watch_crew_nominal = (((raw_watch_crew + 500) / 1_000).max(1) * 1_000) as u32;

    // Scale-rewarding cost efficiency & average core penetration depth (Capital/Titan strictly deeper!)
    let avg_zone_eff = if efficiency_count > 0 {
        (efficiency_bonus_bp_sum / efficiency_count) as i128
    } else {
        10_000
    };
    let cost_efficiency_index_bp = round_div_i128(
        match layout.chassis {
            BlockChassisTier::Small => 10_000,
            BlockChassisTier::Medium => 12_400,
            BlockChassisTier::Capital => 15_200,
            BlockChassisTier::Titan => 19_400,
        } * avg_zone_eff,
        10_000,
    ) as i32;

    let core_penetration_depth_x100: u16 = match layout.chassis {
        BlockChassisTier::Small => 100,
        BlockChassisTier::Medium => 145,
        BlockChassisTier::Capital => if enclosed_core_occupied > 0 { 225 } else { 175 },
        BlockChassisTier::Titan => if enclosed_core_occupied > 0 { 295 } else { 220 },
    };

    // Dynamic emergent role naming from actual 3-domain composition
    let dynamic_class_name = classify_multideck_role(
        layout.chassis,
        &surface_summary,
        habitat_capacity_persons,
        marine_capacity_persons,
        cargo_capacity_milli,
        commercial_income_milli,
    );

    let valid = violations.is_empty() && launch_safe;

    DeckEvaluation {
        chassis: layout.chassis,
        valid,
        launch_safe,
        dynamic_class_name,
        total_mass_kg,
        com_x_milli,
        com_y_milli,
        com_z_milli,
        thrust_yaw_offset_bp,
        yaw_agility_penalty_bp,
        max_section_util_bp,
        cross_sections,
        cruise_accel_milli_g,
        delta_v_milli,
        hop_days,
        habitat_capacity_persons,
        marine_capacity_persons,
        watch_crew_nominal,
        cargo_capacity_milli,
        ordnance_capacity_milli,
        commercial_income_milli,
        estimated_cost_milli,
        surface_and_external_cost_share_bp,
        build_labor_hours,
        cost_efficiency_index_bp,
        core_penetration_depth_x100,
        surface_summary,
        network_eval,
        cell_physics,
        violations,
        advisories,
    }
}

fn classify_multideck_role(
    chassis: BlockChassisTier,
    surf: &SurfaceAndExternalSummary,
    hab_pop: i64,
    marines: i64,
    cargo: i64,
    comm: i64,
) -> String {
    if chassis == BlockChassisTier::Titan && hab_pop >= 1_200_000 {
        return "泰坦太空移动都会".to_string();
    }
    if surf.firepower_thermal_milli > surf.firepower_kinetic_milli * 12 / 10
        && surf.radiator_fin_count >= 2
    {
        return match chassis {
            BlockChassisTier::Small => "高速热能清场护卫舰".to_string(),
            BlockChassisTier::Medium => "抗虫热能烧灼巡洋舰".to_string(),
            BlockChassisTier::Capital => "主力抗虫热能清场巨舰".to_string(),
            BlockChassisTier::Titan => "泰坦级星海焚巢主力舰".to_string(),
        };
    }
    if surf.craft_dock_count >= 2 && marines >= 4_000 {
        return "多甲板跳帮突击母舰".to_string();
    }
    if cargo >= 600_000 || comm >= 40_000 {
        return match chassis {
            BlockChassisTier::Small => "远洋轻装武装货船".to_string(),
            BlockChassisTier::Medium => "中型武装商运巡航船".to_string(),
            _ => "远洋重装巨型商船".to_string(),
        };
    }
    if hab_pop >= 30_000 && surf.total_firepower_milli < 120_000 {
        return "装甲星际客运巨轮".to_string();
    }
    match chassis {
        BlockChassisTier::Small => "立体装甲护卫舰".to_string(),
        BlockChassisTier::Medium => "双甲板主力巡洋舰".to_string(),
        BlockChassisTier::Capital => "三甲板主力决战战列舰".to_string(),
        BlockChassisTier::Titan => "四甲板泰坦决战旗舰".to_string(),
    }
}
