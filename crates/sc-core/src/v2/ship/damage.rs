//! Pure-Integer Two-Stage Combat Penetration, Per-Compartment Functional Damage,
//! Single-Deduction Inventory & `OriginCohort` Conservation, Non-Recursive Aggregated Cook-Off,
//! Unified `MobilityState`, and Read-Only 5-Region Projection (closes B3, B4, B5, B7, M3, M4).
//!
//! All shield channel multipliers, mount/armor deflection thresholds, bulkhead penetration
//! absorptions, magazine cook-off splash & attenuation, depressurization casualty rates,
//! aim-doctrine weights, mobility caps, and dockyard repair thresholds are read from
//! `BakedLutBank.baked_rules["/ship_damage/..."]` (baked from `data/v2/shipbuilding/alien_and_damage.json`
//! + `scripts/v2/formulas/baked_ship_damage.lua`), keeping `DailyLuaCalls == 0`.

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
    build_3d_structural_edges_with_data, build_coord_id_maps_with_data,
    build_deck_geometry_with_data, DeckGeometryCanvas,
};
use crate::v2::ship::layout::{
    CellId, DeckHitTelemetryEvent, DeckLayout, Dir6, ExternalMountKind, FaceId, FixedCompartment,
    MobilityState, PowerHeatGear, ShipDeckRuntimeState, SpaceBayShell, SurfaceMountKind,
    SystemGroupMountHealth,
};
use crate::v2::ship::networks::evaluate_ship_networks_baked;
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
    let geo = build_deck_geometry_with_data(data, layout.chassis);
    let cell_comp = build_cell_comp_map(data, &geo, &layout);
    let shield_by_skin = luts
        .rule_at("/industry_daily/deck_face_shield_pool_milli")
        .and_then(|v| v.get(layout.chassis.as_str()));
    let mut max_shield_pool_milli = 0i64;
    for cdef in &geo.cells {
        if cell_comp
            .get(&cdef.cell_id)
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
            let face_sh = shield_by_skin
                .and_then(|m| m.get(skin.as_str()))
                .and_then(serde_json::Value::as_i64)
                .unwrap_or_else(|| {
                    // Fallback purely from active JSON data if baked table absent (0 Lua calls!)
                    let base_sh = skin.base_shield_points_with_data(data);
                    if base_sh <= 0 {
                        0
                    } else {
                        let topo = data.hull_topologies.chassis.get(layout.chassis.as_str());
                        let scale_div = i128::from(
                            topo.map(|t| t.deck_scale_divisor_bp)
                                .unwrap_or(10_000)
                                .max(1),
                        );
                        let fusion_gain = i128::from(
                            topo.map(|t| t.fusion_scale_bp).unwrap_or(10_000),
                        );
                        let mass_scale = i128::from(data.i64_at(
                            &format!(
                                "/shipbuilding/macro_blocks_and_presets/chassis_2d/{}/mass_scale",
                                layout.chassis.as_str()
                            ),
                            1,
                        ));
                        let mult = i128::from(data.i64_at(
                            "/shipbuilding/modules_3d_catalog/physics_synthesis_3d/shield_face_mult",
                            1,
                        ));
                        (round_div_i128(base_sh * fusion_gain * mass_scale, scale_div) * mult) as i64
                    }
                });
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
        &geo,
        &layout,
        total_ordnance_milli.max(0),
        &mut cell_ordnance_milli,
    );
    let cell_cohorts = distribute_cohorts_to_cells(&geo, &layout, ship_cohorts);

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

    let geo = build_deck_geometry_with_data(data, state.layout.chassis);
    let (coord_to_id, id_to_coord) = build_coord_id_maps_with_data(data, state.layout.chassis);
    let cell_comp = build_cell_comp_map(data, &geo, &state.layout);
    let mass_scale = state.layout.chassis.mass_scale_with_data(data);
    let max_events = luts
        .rule_i64("/ship_damage/dockyard_repair/max_recent_hit_events", 24)
        .max(1) as usize;
    let mut remaining_e = pkt.energy_submilli;

    // Step 1: Surface Deflector Shield Array (active only if power priority #3 online)
    if state.shield_online && state.shield_pool_milli > 0 {
        let shield_mult_bp: i128 = match pkt.channel {
            WeaponChannel::Thermal => {
                i128::from(luts.rule_i64("/ship_damage/shield_channel_mult_bp/thermal", 12_000))
            }
            WeaponChannel::Kinetic => {
                i128::from(luts.rule_i64("/ship_damage/shield_channel_mult_bp/kinetic", 8_500))
            }
            WeaponChannel::Missile => {
                i128::from(luts.rule_i64("/ship_damage/shield_channel_mult_bp/missile", 10_000))
            }
        }
        .max(1);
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
        data,
        luts,
        &geo,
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
    let aperture_bp = ext.map(|e| e.aperture_bp_with_data(data)).unwrap_or(0);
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
            let mount_armor_base =
                i128::from(luts.rule_i64("/ship_damage/mount_hit/mount_armor_base", 18_000));
            let dmg_div_mult =
                i128::from(luts.rule_i64("/ship_damage/mount_hit/dmg_div_mult", 8)).max(1);
            let dmg_min_bp =
                i128::from(luts.rule_i64("/ship_damage/mount_hit/dmg_min_bp", 400));
            let dmg_max_bp =
                i128::from(luts.rule_i64("/ship_damage/mount_hit/dmg_max_bp", 10_000));
            let missile_loss_den = i128::from(
                luts.rule_i64("/ship_damage/mount_hit/missile_pod_ammo_loss_den", 20_000),
            )
            .max(1);
            let residual_pct =
                i128::from(luts.rule_i64("/ship_damage/mount_hit/residual_energy_pct", 45));

            let mount_armor = mount_armor_base * mass_scale;
            let dmg_bp = round_div_i128(remaining_e, mount_armor.max(1) * dmg_div_mult)
                .clamp(dmg_min_bp, dmg_max_bp) as u16;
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
                        missile_loss_den,
                    ) as i64;
                    let actual = lost.min(state.cell_ordnance_milli[ci]);
                    state.cell_ordnance_milli[ci] -= actual;
                    delta.ordnance_destroyed_milli += actual;
                }
            }
            remaining_e = (remaining_e * residual_pct) / 100;
            push_hit_event(
                state,
                pkt.day,
                id_to_coord.get(&entry_face.cell).map(|t| t.2).unwrap_or(0),
                entry_face.cell,
                entry_face.dir,
                format!(
                    "外挂「{}」中弹 ({}%→{}%)",
                    m_kind.short_zh_with_data(data),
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
        let scale_armor_mult =
            i128::from(luts.rule_i64("/ship_damage/armor_hit/scale_armor_mult", 1_200));
        let min_skin_hp_bp =
            i128::from(luts.rule_i64("/ship_damage/armor_hit/min_skin_hp_bp", 1_500));
        let deflect_pen_mult =
            i128::from(luts.rule_i64("/ship_damage/armor_hit/deflect_pen_mult", 3));
        let deflect_min_bp =
            i128::from(luts.rule_i64("/ship_damage/armor_hit/deflect_min_bp", 1_500));
        let skin_mit_min_bp =
            i128::from(luts.rule_i64("/ship_damage/armor_hit/skin_mit_min_bp", 1_000));
        let armor_dmg_min_scale =
            i128::from(luts.rule_i64("/ship_damage/armor_hit/armor_dmg_min_scale", 5_000));
        let armor_dmg_div_mult =
            i128::from(luts.rule_i64("/ship_damage/armor_hit/armor_dmg_div_mult", 14)).max(1);
        let armor_dmg_min_bp =
            i128::from(luts.rule_i64("/ship_damage/armor_hit/armor_dmg_min_bp", 150));
        let armor_dmg_max_bp =
            i128::from(luts.rule_i64("/ship_damage/armor_hit/armor_dmg_max_bp", 6_500));
        let thick_stop_min_hp_bp =
            luts.rule_i64("/ship_damage/armor_hit/thick_stop_min_hp_bp", 3_000) as u16;
        let thick_stop_max_deflect_bp =
            i128::from(luts.rule_i64("/ship_damage/armor_hit/thick_stop_max_deflect_bp", 3_500));
        let thick_stop_residual_pct =
            i128::from(luts.rule_i64("/ship_damage/armor_hit/thick_stop_residual_pct", 20));
        let telemetry_min_dmg_bp =
            luts.rule_i64("/ship_damage/armor_hit/telemetry_min_dmg_bp", 800) as u16;

        let scale_armor = skin.base_armor_points_with_data(data)
            * mass_scale
            * scale_armor_mult
            * i128::from(cur_skin_hp).max(min_skin_hp_bp)
            / 10_000;
        let pen = i128::from(pkt.pen_milli.max(1));

        let deflect_bp = if scale_armor > pen * deflect_pen_mult {
            round_div_i128(pen * deflect_pen_mult * 10_000, scale_armor)
                .clamp(deflect_min_bp, 10_000)
        } else {
            10_000
        };
        let (kr, tr, mr) = skin.resist_profile_bp_with_data(data);
        let res_bp = match pkt.channel {
            WeaponChannel::Kinetic => kr,
            WeaponChannel::Thermal => tr,
            WeaponChannel::Missile => mr,
        };
        let skin_mit_bp =
            round_div_i128((10_000 - res_bp) * deflect_bp, 10_000).clamp(skin_mit_min_bp, 10_000);
        let armor_dmg_bp = round_div_i128(
            remaining_e,
            scale_armor.max(armor_dmg_min_scale) * armor_dmg_div_mult,
        )
        .clamp(armor_dmg_min_bp, armor_dmg_max_bp) as u16;
        let next_skin_hp = cur_skin_hp.saturating_sub(armor_dmg_bp);
        if skin != SurfaceMountKind::BareReinforcedHull || next_skin_hp < 10_000 {
            state.face_hp_bp.insert(entry_face, next_skin_hp);
        }
        remaining_e = round_div_i128(remaining_e * skin_mit_bp, 10_000);
        if next_skin_hp >= thick_stop_min_hp_bp && deflect_bp <= thick_stop_max_deflect_bp {
            remaining_e = (remaining_e * thick_stop_residual_pct) / 100;
        }
        if armor_dmg_bp >= telemetry_min_dmg_bp {
            push_hit_event(
                state,
                pkt.day,
                id_to_coord.get(&entry_face.cell).map(|t| t.2).unwrap_or(0),
                entry_face.cell,
                entry_face.dir,
                format!(
                    "{}「{}」受创 ({}%)",
                    entry_face.dir.label_zh_with_data(data),
                    skin.short_zh_with_data(data),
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
    let max_depth = luts
        .rule_i64("/ship_damage/ray_penetration/max_depth", 3)
        .clamp(1, 16) as u8;
    let abs_honeycomb_bp = i128::from(
        luts.rule_i64("/ship_damage/ray_penetration/bulkhead_abs_honeycomb_bp", 4_200),
    );
    let abs_citadel_bp = i128::from(luts.rule_i64(
        "/ship_damage/ray_penetration/bulkhead_abs_citadel_energy_bp",
        3_600,
    ));
    let abs_open_bay_bp =
        i128::from(luts.rule_i64("/ship_damage/ray_penetration/bulkhead_abs_open_bay_bp", 1_200));
    let abs_default_bp =
        i128::from(luts.rule_i64("/ship_damage/ray_penetration/bulkhead_abs_default_bp", 2_500));
    let cell_hp_scale_base =
        i128::from(luts.rule_i64("/ship_damage/ray_penetration/cell_hp_scale_base", 24_000));
    let cell_dmg_div_mult =
        i128::from(luts.rule_i64("/ship_damage/ray_penetration/cell_dmg_div_mult", 10)).max(1);
    let cell_dmg_min_bp =
        i128::from(luts.rule_i64("/ship_damage/ray_penetration/cell_dmg_min_bp", 120));
    let cell_dmg_max_bp =
        i128::from(luts.rule_i64("/ship_damage/ray_penetration/cell_dmg_max_bp", 8_500));
    let dirty_hp_quantum = luts
        .rule_i64("/ship_damage/ray_penetration/dirty_hp_quantum_bp", 2_000)
        .max(1) as u16;
    let overpen_hp_threshold_bp =
        luts.rule_i64("/ship_damage/ray_penetration/overpen_hp_threshold_bp", 3_500) as u16;
    let next_cell_energy_den =
        i128::from(luts.rule_i64("/ship_damage/ray_penetration/next_cell_energy_den", 20_000))
            .max(1);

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
            .get(&cur_cid)
            .copied()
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
            } => abs_honeycomb_bp,
            FixedCompartment::CitadelBridge | FixedCompartment::EnergyPool => abs_citadel_bp,
            FixedCompartment::SpaceBay {
                shell: SpaceBayShell::OpenMegaBay,
                ..
            } => abs_open_bay_bp,
            _ => abs_default_bp,
        };
        let deposited = round_div_i128(remaining_e * (10_000 - bulkhead_abs_bp / 2), 10_000);
        let cell_hp_scale = cell_hp_scale_base * mass_scale;
        let prev_hp = state.cell_hp_bp[ci];
        let dmg_bp = round_div_i128(deposited, cell_hp_scale.max(1) * cell_dmg_div_mult)
            .clamp(cell_dmg_min_bp, cell_dmg_max_bp) as u16;
        let next_hp = prev_hp.saturating_sub(dmg_bp);
        state.cell_hp_bp[ci] = next_hp;
        delta.hull_hp_lost_milli += round_div_i128(deposited, 1_000).max(1) as i64;

        if (prev_hp / dirty_hp_quantum) != (next_hp / dirty_hp_quantum) || next_hp == 0 {
            state.dirty_networks = true;
        }

        let deck_z = id_to_coord.get(&cur_cid).map(|t| t.2).unwrap_or(0);
        apply_compartment_functional_damage(
            data,
            luts,
            state,
            &geo,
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

        let can_overpenetrate = next_hp < overpen_hp_threshold_bp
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
        remaining_e = round_div_i128(remaining_e * (10_000 - bulkhead_abs_bp), next_cell_energy_den);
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
    data: &CompiledV2Data,
    luts: &BakedLutBank,
    state: &mut ShipDeckRuntimeState,
    geo: &DeckGeometryCanvas,
    cell_comp: &BTreeMap<CellId, FixedCompartment>,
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

                let cookoff_hp_bp =
                    luts.rule_i64("/ship_damage/cookoff/hp_threshold_bp", 3_000) as u16;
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

                    let ammo_div = luts
                        .rule_i64("/ship_damage/cookoff/ammo_splash_div", 4_000)
                        .max(1);
                    let raw_min = luts.rule_i64("/ship_damage/cookoff/raw_splash_min_bp", 800);
                    let raw_max = luts.rule_i64("/ship_damage/cookoff/raw_splash_max_bp", 3_200);
                    let atten_honey =
                        i128::from(luts.rule_i64("/ship_damage/cookoff/atten_honeycomb_bp", 4_000));
                    let atten_citadel =
                        i128::from(luts.rule_i64("/ship_damage/cookoff/atten_citadel_bp", 5_000));
                    let atten_default =
                        i128::from(luts.rule_i64("/ship_damage/cookoff/atten_default_bp", 10_000));
                    let max_sec_bp = luts
                        .rule_i64(
                            "/ship_damage/max_cookoff_secondary_bp_per_round",
                            i64::from(MAX_COOKOFF_SECONDARY_BP_PER_ROUND),
                        )
                        .clamp(0, 10_000) as u16;

                    let edges = build_3d_structural_edges_with_data(
                        data,
                        state.layout.chassis,
                        state.layout.legacy_topology_v1,
                    );
                    let raw_splash: u16 =
                        ((detonated_ammo / ammo_div).clamp(raw_min, raw_max)) as u16;
                    for &(u, v, _) in &edges {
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
                            .get(&nb)
                            .copied()
                            .unwrap_or(FixedCompartment::SealedLegacyVoid);
                        if nb_comp.is_sealed_legacy() {
                            continue;
                        }
                        let atten_bp = match nb_comp {
                            FixedCompartment::SpaceBay {
                                shell: SpaceBayShell::HoneycombCellDeck,
                                ..
                            } => atten_honey,
                            FixedCompartment::CitadelBridge => atten_citadel,
                            _ => atten_default,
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
            let breach_hp = luts
                .rule_i64("/ship_damage/depressurization/breach_hp_threshold_bp", 4_500)
                as u16;
            if next_hp < breach_hp {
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
                        let pct = i128::from(
                            luts.rule_i64("/ship_damage/depressurization/open_first_cas_pct", 45),
                        );
                        let lo = i128::from(
                            luts.rule_i64("/ship_damage/depressurization/open_first_min_bp", 300),
                        );
                        let hi = i128::from(luts.rule_i64(
                            "/ship_damage/depressurization/open_first_max_bp",
                            3_500,
                        ));
                        (i128::from(dmg_bp) * pct / 100).clamp(lo, hi)
                    } else {
                        let pct = i128::from(
                            luts.rule_i64("/ship_damage/depressurization/sealed_cas_pct", 18),
                        );
                        let lo = i128::from(
                            luts.rule_i64("/ship_damage/depressurization/sealed_min_bp", 80),
                        );
                        let hi = i128::from(
                            luts.rule_i64("/ship_damage/depressurization/sealed_max_bp", 1_400),
                        );
                        (i128::from(dmg_bp) * pct / 100).clamp(lo, hi)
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
    let geo = build_deck_geometry_with_data(data, state.layout.chassis);
    let cell_comp = build_cell_comp_map(data, &geo, &state.layout);
    let net = evaluate_ship_networks_baked(
        data,
        luts,
        &geo,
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

    let main_cap = i128::from(luts.rule_i64("/ship_damage/mobility/main_engine_cap", 120));
    let aux_cap = i128::from(luts.rule_i64("/ship_damage/mobility/aux_engine_cap", 45));
    let aux_min_hp = i128::from(luts.rule_i64("/ship_damage/mobility/aux_online_min_hp_bp", 2_500));
    let asym_yaw_max_bp =
        i128::from(luts.rule_i64("/ship_damage/mobility/asym_yaw_max_bp", 2_800));
    let min_avg_hull_bp =
        i128::from(luts.rule_i64("/ship_damage/mobility/min_avg_hull_bp", 1_500));
    let safe_thrust_pct = luts.rule_i64("/ship_damage/mobility/safe_thrust_pct", 115) as i32;
    let aux_escape_floor_bp =
        luts.rule_i64("/ship_damage/mobility/aux_escape_floor_bp", 1_500) as u16;
    let sku_damaged_threshold_bp =
        luts.rule_i64("/ship_damage/mobility/sku_damaged_threshold_bp", 7_000) as u16;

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

    let thruster_immob_bp = luts
        .rule_i64(
            "/regional/thresholds/thruster_immobilized_bp",
            data.i64_at(
                "/combat/naval_and_regional/regional_combat/thruster_immobilized_bp",
                i64::from(THRUSTER_IMMOBILIZED_THRESHOLD_BP),
            ),
        )
        .clamp(0, 10_000) as u16;
    let limp_home_subsys_bp = luts
        .rule_i64(
            "/regional/thresholds/limp_home_subsystem_bp",
            data.i64_at(
                "/combat/naval_and_regional/regional_combat/limp_home_subsystem_bp",
                i64::from(LIMP_HOME_SUBSYSTEM_THRESHOLD_BP),
            ),
        )
        .clamp(0, 10_000) as u16;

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
            .entry(comp.workshop_category_with_data(data))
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
            .entry(ext.workshop_category_with_data(data))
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
            .entry(skin.workshop_category_with_data(data))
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
    let geo = build_deck_geometry_with_data(data, state.layout.chassis);
    let cell_comp = build_cell_comp_map(data, &geo, &state.layout);

    let avg_of = |vals: &[u16]| -> u16 {
        if vals.is_empty() {
            return 10_000;
        }
        let sum: u64 = vals.iter().map(|&v| u64::from(v)).sum();
        (sum / vals.len() as u64).min(10_000) as u16
    };

    let mut wp = Vec::new();
    let mut pd = Vec::new();
    let mut th = Vec::new();
    let mut br = Vec::new();

    for (&cid, &comp) in &cell_comp {
        let hp = state.cell_hp_bp.get(cid as usize).copied().unwrap_or(10_000);
        match comp {
            FixedCompartment::EnergyPool | FixedCompartment::ThermalChamber => th.push(hp),
            FixedCompartment::OrdnanceMagazine => wp.push(hp),
            FixedCompartment::CitadelBridge => br.push(hp),
            _ => {}
        }
    }
    for (&face, &ext) in &state.layout.external_mounts {
        let hp = state.mount_hp_bp.get(&face).copied().unwrap_or(10_000);
        match ext {
            ExternalMountKind::PointDefenseCluster
            | ExternalMountKind::LightReconPdPod
            | ExternalMountKind::ExternalCraftDockRack => pd.push(hp),
            ExternalMountKind::DeployableRadiatorFin => th.push(hp),
            _ => wp.push(hp),
        }
    }

    dst.region_integrity_bp
        .insert(DamageRegion::ThrusterNozzles, state.mobility.effective_thrust_bp);
    dst.region_integrity_bp
        .insert(DamageRegion::WeaponMounts, avg_of(&wp));
    dst.region_integrity_bp
        .insert(DamageRegion::PointDefenseAirlocks, avg_of(&pd));
    dst.region_integrity_bp
        .insert(DamageRegion::ThermalPowerTrunk, avg_of(&th));
    dst.region_integrity_bp
        .insert(DamageRegion::CommandBridgeSensors, avg_of(&br));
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
        let clear_breach_hp =
            luts.rule_i64("/ship_damage/dockyard_repair/clear_breach_hp_bp", 7_500) as u16;
        let clear_cookoff_hp =
            luts.rule_i64("/ship_damage/dockyard_repair/clear_cookoff_hp_bp", 9_000) as u16;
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
    data: &CompiledV2Data,
    geo: &DeckGeometryCanvas,
    layout: &DeckLayout,
) -> BTreeMap<CellId, FixedCompartment> {
    let mut out = BTreeMap::new();
    let (coord_to_id, id_to_coord) = build_coord_id_maps_with_data(data, geo.chassis);
    for blk in &layout.blocks {
        if let Some(&(r0, c0, z0)) = id_to_coord.get(&blk.anchor_cell) {
            for dr in 0..blk.span_rows.max(1) {
                for dc in 0..blk.span_cols.max(1) {
                    if let Some(&cid) = coord_to_id.get(&(r0 + dr, c0 + dc, z0)) {
                        out.insert(cid, blk.compartment);
                    }
                }
            }
        }
    }
    out
}

fn pick_weighted_entry_face(
    data: &CompiledV2Data,
    luts: &BakedLutBank,
    geo: &DeckGeometryCanvas,
    layout: &DeckLayout,
    cell_comp: &BTreeMap<CellId, FixedCompartment>,
    doctrine: TargetRegionDoctrine,
    seed: u64,
) -> Option<FaceId> {
    let w_base = luts
        .rule_i64("/ship_damage/aim_doctrine_weights/base_weight", 10)
        .max(1) as u32;
    let w_thruster = luts
        .rule_i64("/ship_damage/aim_doctrine_weights/thruster_nozzles", 48)
        .max(1) as u32;
    let w_weapons = luts
        .rule_i64("/ship_damage/aim_doctrine_weights/weapon_mounts", 46)
        .max(1) as u32;
    let w_pd = luts
        .rule_i64(
            "/ship_damage/aim_doctrine_weights/point_defense_airlocks",
            42,
        )
        .max(1) as u32;
    let w_thermal = luts
        .rule_i64("/ship_damage/aim_doctrine_weights/thermal_power_trunk", 48)
        .max(1) as u32;
    let w_bridge = luts
        .rule_i64(
            "/ship_damage/aim_doctrine_weights/command_bridge_sensors",
            50,
        )
        .max(1) as u32;
    let w_bal_mount = luts
        .rule_i64("/ship_damage/aim_doctrine_weights/balanced_with_mount", 14)
        .max(1) as u32;

    let mut candidates: Vec<(FaceId, u32)> = Vec::new();
    let mut total_w = 0u32;

    for cdef in &geo.cells {
        if cdef.is_enclosed_core {
            continue;
        }
        let comp = cell_comp
            .get(&cdef.cell_id)
            .copied()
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
                        || ext.is_some_and(|e| {
                            let fp = e.firepower_profile_with_data(data);
                            fp.0 + fp.1 + fp.2 > 0
                        })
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
