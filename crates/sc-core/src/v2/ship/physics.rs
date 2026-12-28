//! Pure-Integer 3D Multi-Deck Physics Operator + Lua Synthesis Host (`i128` / `bp` / `isqrt`, ZERO floats, ZERO `HashMap`):
//! - Layer-3 Rust operators ONLY:
//!   * Per-cell physical mass preparation from `CompiledV2Data`
//!   * 3D Center of Mass vector sum
//!   * Pairwise $O(N^2)$ 3D Newtonian softened self-gravity vector sum & 6-face tidal gradient (`nm/s²`)
//!   * 3-Axis cross-section mass/moment/stiffness raw tensor sums
//!   * 64-node Union-Find connected-component extraction (`networks.rs`)
//! - Layer-2 Lua gameplay synthesis (`scripts/v2/shipbuilding/multideck_eval.lua`):
//!   * Scale economy breakthroughs, aperture armor/shield/resist/firepower synthesis,
//!   * Priority load shedding & `PowerHeatGear` hysteresis,
//!   * Gravity comfort-zone classification & efficiency modifiers,
//!   * Cross-section utilization & `launch_safe` redline,
//!   * Blueprint cost, labor, cost-efficiency index, core penetration depth, and dynamic class naming!

use std::collections::BTreeMap;
use std::sync::Arc;

use sc_v2_data::types::CompiledV2Data;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::v2::ship::geometry::{
    build_3d_structural_edges_with_data, build_coord_id_maps_with_data,
    build_deck_geometry_with_data, mass_unit_to_kg_with_data, validate_deck_topology_with_data,
};
use crate::v2::ship::layout::{CellId, DeckLayout, FaceId, FixedCompartment, SurfaceMountKind};
use crate::v2::ship::networks::{
    extract_network_graph_facts, network_eval_from_lua_json, NetworkEvaluation,
};
use crate::v2::ship_blocks::BlockChassisTier;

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
    MicroGravityGold,
    ComfortGold,
    Neutral,
    HighStressWarn,
}

impl GravityZoneTag {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::MicroGravityGold => "micro_gravity_gold",
            Self::ComfortGold => "comfort_gold",
            Self::Neutral => "neutral",
            Self::HighStressWarn => "high_stress_warn",
        }
    }

    pub fn from_key(k: &str) -> Self {
        match k {
            "micro_gravity_gold" => Self::MicroGravityGold,
            "comfort_gold" => Self::ComfortGold,
            "high_stress_warn" => Self::HighStressWarn,
            _ => Self::Neutral,
        }
    }

    pub fn label_zh_with_data<'a>(self, data: &'a CompiledV2Data) -> &'a str {
        let ptr = format!(
            "/shipbuilding/modules_3d_catalog/physics_synthesis_3d/gravity_zone_labels_zh/{}",
            self.as_str()
        );
        data.str_at(&ptr, self.as_str())
    }

    pub fn label_zh(self) -> &'static str {
        self.label_zh_with_data(CompiledV2Data::official_base_static())
    }
}

/// Per-cell telemetry projected to the Blueprint Gravity / Thermal / Structural overlays.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeckCellPhysicsTelemetry {
    pub cell_id: CellId,
    pub mass_kg: i128,
    pub self_grav_nm_s2: i64,
    pub tidal_grad_nm_s2: i64,
    pub coast_app_milli_g: i32,
    pub cruise_app_milli_g: i32,
    pub combat_app_milli_g: i32,
    pub engine_vibration_bp: u16,
    pub zone_efficiency_bp: i32,
    pub zone_tag: GravityZoneTag,
    pub zone_note_zh: String,
}

/// 3-axis cross-section stress telemetry (X = longitudinal, Y = transverse, Z = vertical deck shear).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrossSectionCutTelemetry {
    pub axis: String,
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
    pub com_x_milli: i32,
    pub com_y_milli: i32,
    pub com_z_milli: i32,
    pub thrust_yaw_offset_bp: u16,
    pub yaw_agility_penalty_bp: u16,
    pub max_section_util_bp: i32,
    pub cross_sections: Vec<CrossSectionCutTelemetry>,
    pub cruise_accel_milli_g: i32,
    pub delta_v_milli: i64,
    pub hop_days: u32,
    pub habitat_capacity_persons: i64,
    pub marine_capacity_persons: i64,
    pub watch_crew_nominal: u32,
    pub cargo_capacity_milli: i64,
    pub ordnance_capacity_milli: i64,
    pub commercial_income_milli: i64,
    pub estimated_cost_milli: i64,
    pub surface_and_external_cost_share_bp: u16,
    pub build_labor_hours: i64,
    pub cost_efficiency_index_bp: i32,
    pub core_penetration_depth_x100: u16,
    pub surface_summary: SurfaceAndExternalSummary,
    pub network_eval: NetworkEvaluation,
    pub cell_physics: Vec<DeckCellPhysicsTelemetry>,
    pub violations: Vec<String>,
    pub advisories: Vec<String>,
}

/// Evaluate a complete 3D `DeckLayout` against an explicit `Arc<CompiledV2Data>` bundle
/// (honoring all JSON catalog/topology mods and live `multideck_eval.lua` formula edits!).
pub fn evaluate_deck_layout_with_data(
    data: &Arc<CompiledV2Data>,
    layout: &DeckLayout,
) -> DeckEvaluation {
    let geo = build_deck_geometry_with_data(data, layout.chassis);
    let (cell_comp, mut violations) = validate_deck_topology_with_data(data, &geo, layout);
    let (_coord_to_id, id_to_coord) = build_coord_id_maps_with_data(data, layout.chassis);

    let span_m = layout.chassis.cell_span_meters_with_data(data).max(20);
    let unit_kg = mass_unit_to_kg_with_data(data, layout.chassis);
    let hull_econ_bp = i128::from(data.i64_at(
        &format!(
            "/shipbuilding/modules_3d_catalog/scale_breakthroughs_3d/{}/hull_econ_bp",
            layout.chassis.as_str()
        ),
        10_000,
    ));

    // 1. Collect exposed face descriptors & per-cell face mass units for 3D mass distribution
    let mut cell_face_mass_units: BTreeMap<CellId, i128> = BTreeMap::new();
    let mut exposed_faces_json: Vec<Value> = Vec::with_capacity(geo.exposed_face_count as usize);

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
            let q_bp = ext
                .map(|e| i128::from(e.aperture_bp_with_data(data)))
                .unwrap_or(0);

            let skin_mass =
                round_div_i128(skin.base_mass_units_with_data(data) * (10_000 - q_bp), 10_000);
            let ext_mass = ext.map(|e| e.base_mass_units_with_data(data)).unwrap_or(0);
            *cell_face_mass_units.entry(cdef.cell_id).or_insert(0) += skin_mass + ext_mass;

            exposed_faces_json.push(json!({
                "cell_id": cdef.cell_id,
                "skin": skin.as_str(),
                "ext": ext.map(|e| e.as_str()).unwrap_or(""),
            }));
        }
    }

    // 2. Per-cell physical mass (kg & units) + engine coordinate collection
    let mut cell_mass_kg: BTreeMap<CellId, i128> = BTreeMap::new();
    let mut cell_mass_units: BTreeMap<CellId, i128> = BTreeMap::new();
    let mut total_mass_kg: i128 = 0;
    let mut engine_coords: Vec<(u8, u8, i8)> = Vec::new();

    for cdef in &geo.cells {
        let comp = cell_comp
            .get(&cdef.cell_id)
            .copied()
            .unwrap_or(FixedCompartment::SealedLegacyVoid);
        if comp.is_sealed_legacy() {
            continue;
        }
        let (dry_u, pay_u) = comp.mass_units_with_data(data);
        let ext_u = cell_face_mass_units.get(&cdef.cell_id).copied().unwrap_or(0);
        let total_u = round_div_i128((dry_u + pay_u) * hull_econ_bp, 10_000) + ext_u;
        let m_kg = total_u.saturating_mul(unit_kg).max(unit_kg);
        cell_mass_units.insert(cdef.cell_id, total_u);
        cell_mass_kg.insert(cdef.cell_id, m_kg);
        total_mass_kg = total_mass_kg.saturating_add(m_kg);

        if matches!(comp, FixedCompartment::EngineRoom { .. }) {
            engine_coords.push((cdef.row, cdef.col, cdef.z));
        }
    }

    // 3. Layer-3 3D Center of Mass vector sum
    let mut com_x_num: i128 = 0;
    let mut com_y_num: i128 = 0;
    let mut com_z_num: i128 = 0;
    for (&cid, &m_kg) in &cell_mass_kg {
        if let Some(&(r, c, z)) = id_to_coord.get(&cid) {
            com_x_num += m_kg * (i128::from(r) * 1_000);
            com_y_num += m_kg * (i128::from(c) * 1_000);
            com_z_num += m_kg * (i128::from(z) * 1_000);
        }
    }
    let den_m = total_mass_kg.max(1);
    let com_x_milli = round_div_i128(com_x_num, den_m) as i32;
    let com_y_milli = round_div_i128(com_y_num, den_m) as i32;
    let com_z_milli = round_div_i128(com_z_num, den_m) as i32;
    let total_mass_units: i64 = cell_mass_units
        .values()
        .copied()
        .sum::<i128>()
        .clamp(1, i128::from(i64::MAX)) as i64;

    // 4. Layer-3 Pairwise O(N^2) 3D Newtonian softened self-gravity vector sum & 6-face tidal gradient (`nm/s²`)
    let eps_m = (span_m / 2).max(10);
    let eps2 = eps_m * eps_m;
    let active_sources: Vec<(CellId, i128, i128, i128, i128)> = cell_mass_kg
        .iter()
        .filter_map(|(&cid, &m)| {
            let &(r, c, z) = id_to_coord.get(&cid)?;
            Some((
                cid,
                m,
                i128::from(r) * span_m,
                i128::from(c) * span_m,
                i128::from(z) * span_m,
            ))
        })
        .collect();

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
            let denom = 1_000_000_i128.saturating_mul(r3);
            let coeff = 66_743_i128.saturating_mul(m_kg);
            gx += coeff.saturating_mul(dx) / denom;
            gy += coeff.saturating_mul(dy) / denom;
            gz += coeff.saturating_mul(dz) / denom;
        }
        (gx, gy, gz)
    };

    let mut raw_grav_by_cell: Vec<(CellId, i128, i64, i64)> =
        Vec::with_capacity(active_sources.len());
    let mut active_cells_json: Vec<Value> = Vec::with_capacity(active_sources.len());

    for cdef in &geo.cells {
        let Some(&m_kg) = cell_mass_kg.get(&cdef.cell_id) else {
            continue;
        };
        let comp = cell_comp
            .get(&cdef.cell_id)
            .copied()
            .unwrap_or(FixedCompartment::SealedLegacyVoid);
        let px = i128::from(cdef.row) * span_m;
        let py = i128::from(cdef.col) * span_m;
        let pz = i128::from(cdef.z) * span_m;

        let (gx, gy, gz) = sample_self_g(px, py, pz);
        let self_mag = isqrt_i128(gx * gx + gy * gy + gz * gz) as i64;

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
        raw_grav_by_cell.push((cdef.cell_id, m_kg, self_mag, tidal_grad_nm_s2));

        let mut min_eng_dist = 99i64;
        for &(er, ec, ez) in &engine_coords {
            let dist = i64::from((i16::from(cdef.row) - i16::from(er)).abs())
                + i64::from((i16::from(cdef.col) - i16::from(ec)).abs())
                + i64::from((i16::from(cdef.z) - i16::from(ez)).abs());
            if dist < min_eng_dist {
                min_eng_dist = dist;
            }
        }

        let (comp_tag, shell_str, fitout_str, spin_ring) = match comp {
            FixedCompartment::SpaceBay {
                shell,
                fitout,
                spin_grav_ring,
            } => (
                "space_bay",
                shell.as_str(),
                fitout.map(|f| f.as_str()).unwrap_or(""),
                spin_grav_ring,
            ),
            other => (
                other.fixed_catalog_key().unwrap_or("service_trunk"),
                "",
                "",
                false,
            ),
        };

        active_cells_json.push(json!({
            "cell_id": cdef.cell_id,
            "row": cdef.row,
            "col": cdef.col,
            "z": cdef.z,
            "is_enclosed_core": cdef.is_enclosed_core,
            "comp_tag": comp_tag,
            "shell": shell_str,
            "fitout": fitout_str,
            "spin_grav_ring": spin_ring,
            "tidal_grad_nm_s2": tidal_grad_nm_s2,
            "min_eng_dist": min_eng_dist,
        }));
    }

    // 5. Layer-3 3-Axis Cross-Section Raw Mass/Moment/Stiffness Tensor Sums
    let edges =
        build_3d_structural_edges_with_data(data, layout.chassis, layout.legacy_topology_v1);
    let min_stiff_floor = i128::from(data.i64_at(
        "/shipbuilding/modules_3d_catalog/physics_synthesis_3d/min_cap_floor",
        40,
    ));
    let z_trunk_pct = i128::from(data.i64_at(
        "/shipbuilding/modules_3d_catalog/physics_synthesis_3d/z_trunk_shear_pct",
        140,
    ));

    let mut x_cuts_json = Vec::new();
    for r_cut in 0..geo.rows.saturating_sub(1) {
        let mut forward_mass_u: i128 = 0;
        let mut moment_u: i128 = 0;
        for (&cid, &mu) in &cell_mass_units {
            if let Some(&(r, _, _)) = id_to_coord.get(&cid) {
                if r <= r_cut {
                    forward_mass_u += mu;
                    moment_u += mu * i128::from(r_cut - r + 1);
                }
            }
        }
        let mut cap_sum: i128 = 0;
        for &(u, v, _) in &edges {
            if let (Some(&(ru, _, _)), Some(&(rv, _, _))) =
                (id_to_coord.get(&u), id_to_coord.get(&v))
            {
                if (ru == r_cut && rv == r_cut + 1) || (rv == r_cut && ru == r_cut + 1) {
                    let su = cell_comp
                        .get(&u)
                        .map(|c| c.shear_stiffness_units_with_data(data))
                        .unwrap_or(min_stiff_floor);
                    let sv = cell_comp
                        .get(&v)
                        .map(|c| c.shear_stiffness_units_with_data(data))
                        .unwrap_or(min_stiff_floor);
                    cap_sum += (su + sv) / 2;
                }
            }
        }
        x_cuts_json.push(json!({
            "cut_index": r_cut as i8,
            "forward_mass_u": forward_mass_u as i64,
            "moment_u": moment_u as i64,
            "cap_sum": cap_sum as i64,
        }));
    }

    let mut z_cuts_json = Vec::new();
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
                    let cu = cell_comp
                        .get(&u)
                        .copied()
                        .unwrap_or(FixedCompartment::SealedLegacyVoid);
                    let cv = cell_comp
                        .get(&v)
                        .copied()
                        .unwrap_or(FixedCompartment::SealedLegacyVoid);
                    let mut edge_s = (cu.shear_stiffness_units_with_data(data)
                        + cv.shear_stiffness_units_with_data(data))
                        / 2;
                    if matches!(cu, FixedCompartment::ServiceTrunk)
                        || matches!(cv, FixedCompartment::ServiceTrunk)
                    {
                        edge_s = (edge_s * z_trunk_pct) / 100;
                    }
                    cap_sum += edge_s;
                }
            }
        }
        z_cuts_json.push(json!({
            "cut_index": z_hi,
            "upper_mass_u": upper_mass_u as i64,
            "cap_sum": cap_sum as i64,
        }));
    }

    // 6. Layer-3 64-node Union-Find connected-component extraction
    let full_hp = vec![10_000u16; geo.cell_count as usize];
    let net_facts = extract_network_graph_facts(
        data,
        &geo,
        layout,
        &cell_comp,
        &full_hp,
        &BTreeMap::new(),
    );

    // 7. Layer-2 Lua synthesis (`scripts/v2/shipbuilding/multideck_eval.lua::evaluate_multideck_synthesis`)
    let lua_ctx = json!({
        "chassis": layout.chassis.as_str(),
        "keel_material": layout.keel_material.as_str(),
        "reinforce_steel_girders": layout.reinforce_steel_girders,
        "exposed_face_count": geo.exposed_face_count,
        "com_y_milli": com_y_milli,
        "total_mass_units": total_mass_units,
        "exposed_faces": exposed_faces_json,
        "active_cells": active_cells_json,
        "x_cuts": x_cuts_json,
        "z_cuts": z_cuts_json,
        "network_components": net_facts.components,
        "disconnected_weapons_count": net_facts.disconnected_weapons.len(),
        "magazine_heat_warnings_count": net_facts.magazine_heat_warnings.len(),
        "magazine_heat_warnings_text": format!("{:?}", net_facts.magazine_heat_warnings),
        "ammo_weapon_count": net_facts.ammo_weapon_count,
        "direct_fed_weapons": net_facts.direct_fed_weapons,
    });

    let lua_out = crate::v2::policy_host::eval_data_lua_policy(
        data,
        "shipbuilding/multideck_eval.lua",
        "evaluate_multideck_synthesis",
        &lua_ctx,
    )
    .expect("multideck_eval.lua::evaluate_multideck_synthesis must evaluate cleanly");

    let launch_safe = lua_out
        .get("launch_safe")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    if let Some(extra_v) = lua_out.get("extra_violations").and_then(Value::as_array) {
        for item in extra_v {
            if let Some(s) = item.as_str() {
                violations.push(s.to_string());
            }
        }
    }
    let advisories: Vec<String> = lua_out
        .get("advisories")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();

    let surface_summary: SurfaceAndExternalSummary = lua_out
        .get("surface_summary")
        .cloned()
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default();

    let cross_sections: Vec<CrossSectionCutTelemetry> = lua_out
        .get("cross_sections")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .map(|c| CrossSectionCutTelemetry {
                    axis: c
                        .get("axis")
                        .and_then(Value::as_str)
                        .unwrap_or("x")
                        .to_string(),
                    cut_index: c.get("cut_index").and_then(Value::as_i64).unwrap_or(0) as i8,
                    util_bp: c.get("util_bp").and_then(Value::as_i64).unwrap_or(0) as i32,
                    shear_load: i128::from(c.get("shear_load").and_then(Value::as_i64).unwrap_or(0)),
                    shear_cap: i128::from(c.get("shear_cap").and_then(Value::as_i64).unwrap_or(1)),
                })
                .collect()
        })
        .unwrap_or_default();

    let net_val = lua_out.get("network").cloned().unwrap_or(Value::Null);
    let network_eval = network_eval_from_lua_json(&net_val, net_facts);

    let zone_arr = lua_out.get("cell_zones").and_then(Value::as_array);
    let mut cell_physics = Vec::with_capacity(raw_grav_by_cell.len());
    for (idx, &(cid, m_kg, self_grav, tidal_grad)) in raw_grav_by_cell.iter().enumerate() {
        let zitem = zone_arr.and_then(|a| a.get(idx));
        let tag_str = zitem
            .and_then(|z| z.get("zone_tag"))
            .and_then(Value::as_str)
            .unwrap_or("neutral");
        let zone_tag = GravityZoneTag::from_key(tag_str);
        cell_physics.push(DeckCellPhysicsTelemetry {
            cell_id: cid,
            mass_kg: m_kg,
            self_grav_nm_s2: self_grav,
            tidal_grad_nm_s2: tidal_grad,
            coast_app_milli_g: zitem
                .and_then(|z| z.get("coast_app_milli_g"))
                .and_then(Value::as_i64)
                .unwrap_or(0) as i32,
            cruise_app_milli_g: zitem
                .and_then(|z| z.get("cruise_app_milli_g"))
                .and_then(Value::as_i64)
                .unwrap_or(0) as i32,
            combat_app_milli_g: zitem
                .and_then(|z| z.get("combat_app_milli_g"))
                .and_then(Value::as_i64)
                .unwrap_or(0) as i32,
            engine_vibration_bp: zitem
                .and_then(|z| z.get("engine_vibration_bp"))
                .and_then(Value::as_i64)
                .unwrap_or(0) as u16,
            zone_efficiency_bp: zitem
                .and_then(|z| z.get("zone_efficiency_bp"))
                .and_then(Value::as_i64)
                .unwrap_or(10_000) as i32,
            zone_tag,
            zone_note_zh: zitem
                .and_then(|z| z.get("zone_note_zh"))
                .and_then(Value::as_str)
                .unwrap_or_else(|| zone_tag.label_zh_with_data(data))
                .to_string(),
        });
    }

    let valid = violations.is_empty() && launch_safe;

    DeckEvaluation {
        chassis: layout.chassis,
        valid,
        launch_safe,
        dynamic_class_name: lua_out
            .get("dynamic_class_name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        total_mass_kg,
        com_x_milli,
        com_y_milli,
        com_z_milli,
        thrust_yaw_offset_bp: lua_out
            .get("thrust_yaw_offset_bp")
            .and_then(Value::as_i64)
            .unwrap_or(0) as u16,
        yaw_agility_penalty_bp: lua_out
            .get("yaw_agility_penalty_bp")
            .and_then(Value::as_i64)
            .unwrap_or(0) as u16,
        max_section_util_bp: lua_out
            .get("max_section_util_bp")
            .and_then(Value::as_i64)
            .unwrap_or(0) as i32,
        cross_sections,
        cruise_accel_milli_g: lua_out
            .get("cruise_accel_milli_g")
            .and_then(Value::as_i64)
            .unwrap_or(0) as i32,
        delta_v_milli: lua_out
            .get("delta_v_milli")
            .and_then(Value::as_i64)
            .unwrap_or(0),
        hop_days: lua_out
            .get("hop_days")
            .and_then(Value::as_i64)
            .unwrap_or(10) as u32,
        habitat_capacity_persons: lua_out
            .get("habitat_capacity_persons")
            .and_then(Value::as_i64)
            .unwrap_or(0),
        marine_capacity_persons: lua_out
            .get("marine_capacity_persons")
            .and_then(Value::as_i64)
            .unwrap_or(0),
        watch_crew_nominal: lua_out
            .get("watch_crew_nominal")
            .and_then(Value::as_i64)
            .unwrap_or(1_000) as u32,
        cargo_capacity_milli: lua_out
            .get("cargo_capacity_milli")
            .and_then(Value::as_i64)
            .unwrap_or(0),
        ordnance_capacity_milli: lua_out
            .get("ordnance_capacity_milli")
            .and_then(Value::as_i64)
            .unwrap_or(0),
        commercial_income_milli: lua_out
            .get("commercial_income_milli")
            .and_then(Value::as_i64)
            .unwrap_or(0),
        estimated_cost_milli: lua_out
            .get("estimated_cost_milli")
            .and_then(Value::as_i64)
            .unwrap_or(120_000),
        surface_and_external_cost_share_bp: lua_out
            .get("surface_and_external_cost_share_bp")
            .and_then(Value::as_i64)
            .unwrap_or(0) as u16,
        build_labor_hours: lua_out
            .get("build_labor_hours")
            .and_then(Value::as_i64)
            .unwrap_or(1_200),
        cost_efficiency_index_bp: lua_out
            .get("cost_efficiency_index_bp")
            .and_then(Value::as_i64)
            .unwrap_or(10_000) as i32,
        core_penetration_depth_x100: lua_out
            .get("core_penetration_depth_x100")
            .and_then(Value::as_i64)
            .unwrap_or(100) as u16,
        surface_summary,
        network_eval,
        cell_physics,
        violations,
        advisories,
    }
}

/// Zero-arg wrapper delegating to `CompiledV2Data::official_base()` for backward compatibility.
pub fn evaluate_deck_layout(layout: &DeckLayout) -> DeckEvaluation {
    evaluate_deck_layout_with_data(&CompiledV2Data::official_base(), layout)
}
