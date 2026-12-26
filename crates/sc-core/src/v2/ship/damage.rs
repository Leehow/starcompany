//! Pure-Integer Two-Stage Combat Penetration, Per-Compartment Functional Damage,
//! Single-Deduction Inventory & `OriginCohort` Conservation, Non-Recursive Aggregated Cook-Off,
//! Unified `MobilityState`, and Read-Only 5-Region Projection (closes B3, B4, B5, B7, M3, M4).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::v2::regional_combat::{
    DamageRegion, ShipRegionalDamageState, TargetRegionDoctrine, LIMP_HOME_SUBSYSTEM_THRESHOLD_BP,
    THRUSTER_IMMOBILIZED_THRESHOLD_BP,
};
use crate::v2::ship::geometry::{
    build_3d_structural_edges, build_coord_id_maps, build_deck_geometry, DeckGeometryCanvas,
};
use crate::v2::ship::layout::{
    CellId, DeckHitTelemetryEvent, DeckLayout, Dir6, FaceId, FixedCompartment, MobilityState,
    PowerHeatGear, ShipDeckRuntimeState, SpaceBayShell, SurfaceMountKind, SystemGroupMountHealth,
};
use crate::v2::ship::networks::evaluate_ship_networks;
use crate::v2::ship::physics::evaluate_deck_layout;
use crate::v2::ship_cohorts::ShipOriginCohort;
use crate::v2::types::ComponentCategory;

/// Maximum aggregated secondary cook-off blast damage on any single cell per round (closes M4!).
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

/// Construct a fresh, 100%-intact `ShipDeckRuntimeState` aligned with `ordnance_milli` & `cohorts`.
pub fn init_ship_deck_runtime_state(
    layout: DeckLayout,
    total_ordnance_milli: i64,
    ship_cohorts: &[ShipOriginCohort],
) -> ShipDeckRuntimeState {
    let geo = build_deck_geometry(layout.chassis);
    let ev = evaluate_deck_layout(&layout);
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

    // Partition initial ordnance strictly across OrdnanceMagazine cells (or all active cells if Small has none)
    let mut cell_ordnance_milli = vec![0i64; n];
    distribute_ordnance_to_cells(&geo, &layout, total_ordnance_milli.max(0), &mut cell_ordnance_milli);

    // Partition initial cohorts strictly across occupied compartments so `sum(cell_cohorts) == ship_cohorts`!
    let cell_cohorts = distribute_cohorts_to_cells(&geo, &layout, ship_cohorts);

    let mut state = ShipDeckRuntimeState {
        layout,
        cell_hp_bp,
        face_hp_bp,
        mount_hp_bp,
        shield_pool_milli: ev.surface_summary.max_shield_pool_milli,
        max_shield_pool_milli: ev.surface_summary.max_shield_pool_milli,
        cell_ordnance_milli,
        cell_cohorts,
        depressurized_blocks: Vec::new(),
        cooked_off_cells: Vec::new(),
        breached_entry_cells: Vec::new(),
        dirty_networks: false,
        weapon_gear: ev.network_eval.weapon_gear,
        shield_online: ev.network_eval.shield_online,
        power_available_bp: ev.network_eval.power_available_bp,
        cooling_available_bp: ev.network_eval.cooling_available_bp,
        mobility: MobilityState::default(),
        system_groups: Vec::new(),
        recent_hit_events: Vec::new(),
        alien_runtime: None,
    };
    recompute_end_of_round_systems(&mut state);
    state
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

/// Exclusive 7-step combat hit resolver:
/// `Shield -> Local Skin/Aperture -> External -> Bulkhead -> Cell -> Part -> NextCell`
/// with aggregated per-round cook-off cap `<= 3500 bp` (closes B3, B4, M3, M4).
pub fn resolve_hit_packet(
    state: &mut ShipDeckRuntimeState,
    pkt: HitPacket,
    round_secondary_accum: &mut BTreeMap<CellId, u16>,
) -> DamageDelta {
    let mut delta = DamageDelta::default();
    if pkt.energy_submilli <= 0 {
        return delta;
    }

    let geo = build_deck_geometry(state.layout.chassis);
    let (_coord_to_id, id_to_coord) = build_coord_id_maps(state.layout.chassis);
    let cell_comp = build_cell_comp_map(&geo, &state.layout);
    let mut remaining_e = pkt.energy_submilli;

    // Step 1: Surface Deflector Shield Array (active only if power priority #3 online)
    if state.shield_online && state.shield_pool_milli > 0 {
        let shield_mult_bp: i128 = match pkt.channel {
            WeaponChannel::Thermal => 12_000, // thermal strips shields +20% faster
            WeaponChannel::Kinetic => 8_500,  // kinetic -15% vs deflector fields
            WeaponChannel::Missile => 10_000,
        };
        let eff_vs_shield = round_div_i128(remaining_e * shield_mult_bp, 10_000);
        let shield_cap_sub = (state.shield_pool_milli as i128) * 1_000;
        let absorbed_eff = eff_vs_shield.min(shield_cap_sub);
        let absorbed_milli = round_div_i128(absorbed_eff, 1_000).min(state.shield_pool_milli as i128) as i64;
        state.shield_pool_milli = (state.shield_pool_milli - absorbed_milli).max(0);
        delta.shield_absorbed_milli += absorbed_milli;
        let consumed_raw = round_div_i128(absorbed_eff * 10_000, shield_mult_bp);
        remaining_e = (remaining_e - consumed_raw).max(0);
        if remaining_e <= 0 {
            return delta;
        }
    }

    // Choose target exposed entry face deterministically weighted by `TargetRegionDoctrine`
    let Some(entry_face) = pick_weighted_entry_face(&geo, &state.layout, &cell_comp, pkt.aim_doctrine, pkt.det_seed) else {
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
    let aperture_bp = ext.map(|e| e.aperture_bp()).unwrap_or(0);
    let roll_bp = ((pkt.det_seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407) >> 33) % 10_000) as u16;

    let hit_aperture = ext.is_some() && roll_bp < aperture_bp;

    if hit_aperture {
        // Direct hit on External Mount socket!
        if let Some(m_kind) = ext {
            let cur_m = state.mount_hp_bp.get(&entry_face).copied().unwrap_or(10_000);
            let mount_armor = 18_000i128 * state.layout.chassis.mass_scale();
            let dmg_bp = round_div_i128(remaining_e, mount_armor.max(1) * 8).clamp(400, 10_000) as u16;
            let next_m = cur_m.saturating_sub(dmg_bp);
            state.mount_hp_bp.insert(entry_face, next_m);
            state.dirty_networks = true;
            if cur_m > 0 && next_m == 0 {
                delta.mounts_destroyed.push(entry_face);
            }
            // Missile pod hit destroys proportional ready ordnance in host cell
            if m_kind == crate::v2::ship::layout::ExternalMountKind::MissileSalvoPod {
                let ci = entry_face.cell as usize;
                if ci < state.cell_ordnance_milli.len() && state.cell_ordnance_milli[ci] > 0 {
                    let lost = round_div_i128(state.cell_ordnance_milli[ci] as i128 * dmg_bp as i128, 20_000) as i64;
                    let actual = lost.min(state.cell_ordnance_milli[ci]);
                    state.cell_ordnance_milli[ci] -= actual;
                    delta.ordnance_destroyed_milli += actual;
                }
            }
            // External mount absorbs 55% of hit energy before remaining energy enters bulkhead
            remaining_e = (remaining_e * 45) / 100;
            push_hit_event(
                state,
                pkt.day,
                id_to_coord.get(&entry_face.cell).map(|t| t.2).unwrap_or(0),
                entry_face.cell,
                entry_face.dir,
                format!("外挂「{}」中弹 ({}%→{}%)", m_kind.short_zh(), cur_m / 100, next_m / 100),
                "mount",
            );
        }
    } else {
        // Direct hit on FULL-THICKNESS solid surface armor zone (no double reduction!)
        let cur_skin_hp = state.face_hp_bp.get(&entry_face).copied().unwrap_or(10_000);
        let scale_armor = skin.base_armor_points()
            * state.layout.chassis.mass_scale()
            * 1_200
            * (cur_skin_hp as i128).max(1_500)
            / 10_000;
        let pen = pkt.pen_milli.max(1) as i128;

        // Qualitative Heavy-Armor Physical Deflection (`armor > pen * 3`)
        let deflect_bp = if scale_armor > pen * 3 {
            round_div_i128(pen * 3 * 10_000, scale_armor).clamp(1_500, 10_000)
        } else {
            10_000
        };
        let (kr, tr, mr) = skin.resist_profile_bp();
        let res_bp = match pkt.channel {
            WeaponChannel::Kinetic => kr,
            WeaponChannel::Thermal => tr,
            WeaponChannel::Missile => mr,
        };
        let skin_mit_bp = round_div_i128((10_000 - res_bp) * deflect_bp, 10_000).clamp(1_000, 10_000);
        let armor_dmg_bp = round_div_i128(remaining_e, scale_armor.max(5_000) * 14).clamp(150, 6_500) as u16;
        let next_skin_hp = cur_skin_hp.saturating_sub(armor_dmg_bp);
        if skin != SurfaceMountKind::BareReinforcedHull || next_skin_hp < 10_000 {
            state.face_hp_bp.insert(entry_face, next_skin_hp);
        }
        remaining_e = round_div_i128(remaining_e * skin_mit_bp, 10_000);
        // Intact thick armor (>30%) stops weak residual rounds cleanly
        if next_skin_hp >= 3_000 && deflect_bp <= 3_500 {
            remaining_e = (remaining_e * 20) / 100;
        }
        if armor_dmg_bp >= 800 {
            push_hit_event(
                state,
                pkt.day,
                id_to_coord.get(&entry_face.cell).map(|t| t.2).unwrap_or(0),
                entry_face.cell,
                entry_face.dir,
                format!("{}「{}」受创 ({}%)", entry_face.dir.label_zh(), skin.short_zh(), next_skin_hp / 100),
                "armor",
            );
        }
    }

    if remaining_e <= 0 {
        return delta;
    }

    // Step 4..7: Ray traversal from entry outer cell inward along `-entry_face.dir` (max 3 cells deep)
    let (coord_to_id, _) = build_coord_id_maps(state.layout.chassis);
    let inward = entry_face.dir.opposite().delta();
    let mut cur_cid = entry_face.cell;

    for depth in 0..3u8 {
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
            // B2 invariant: SealedLegacyVoid NEVER absorbs damage or blocks ray!
            if let Some(&(r, c, z)) = id_to_coord.get(&cur_cid) {
                let nr = r as i16 + inward.0 as i16;
                let nc = c as i16 + inward.1 as i16;
                let nz = z as i16 + inward.2 as i16;
                if nr >= 0 && nc >= 0 {
                    if let Some(&next_id) = coord_to_id.get(&(nr as u8, nc as u8, nz as i8)) {
                        cur_cid = next_id;
                        continue;
                    }
                }
            }
            break;
        }

        // Step 4: Bulkhead absorption (HoneycombCellDeck absorbs 42%, OpenMegaBay only 12%)
        let bulkhead_abs_bp: i128 = match comp {
            FixedCompartment::SpaceBay {
                shell: SpaceBayShell::HoneycombCellDeck,
                ..
            } => 4_200,
            FixedCompartment::CitadelBridge | FixedCompartment::EnergyPool => 3_600,
            FixedCompartment::SpaceBay {
                shell: SpaceBayShell::OpenMegaBay,
                ..
            } => 1_200,
            _ => 2_500,
        };
        let deposited = round_div_i128(remaining_e * (10_000 - bulkhead_abs_bp / 2), 10_000);
        let cell_hp_scale = 24_000i128 * state.layout.chassis.mass_scale();
        let prev_hp = state.cell_hp_bp[ci];
        let dmg_bp = round_div_i128(deposited, cell_hp_scale.max(1) * 10).clamp(120, 8_500) as u16;
        let next_hp = prev_hp.saturating_sub(dmg_bp);
        state.cell_hp_bp[ci] = next_hp;
        delta.hull_hp_lost_milli += round_div_i128(deposited, 1_000).max(1) as i64;

        // Mark network dirty whenever a cell crosses a degradation threshold
        if (prev_hp / 2_000) != (next_hp / 2_000) || next_hp == 0 {
            state.dirty_networks = true;
        }

        // Step 5: Compartment-specific functional battle damage!
        let deck_z = id_to_coord.get(&cur_cid).map(|t| t.2).unwrap_or(0);
        apply_compartment_functional_damage(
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
        );

        // Step 7: Continue inward ONLY if outer compartment is breached (`<35%` or OpenMegaBay)
        let can_overpenetrate = next_hp < 3_500
            || matches!(
                comp,
                FixedCompartment::SpaceBay {
                    shell: SpaceBayShell::OpenMegaBay,
                    ..
                }
            );
        if !can_overpenetrate || depth == 2 {
            break;
        }
        remaining_e = round_div_i128(remaining_e * (10_000 - bulkhead_abs_bp), 20_000);
        if let Some(&(r, c, z)) = id_to_coord.get(&cur_cid) {
            let nr = r as i16 + inward.0 as i16;
            let nc = c as i16 + inward.1 as i16;
            let nz = z as i16 + inward.2 as i16;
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

#[allow(clippy::too_many_arguments)]
fn apply_compartment_functional_damage(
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
) {
    let ci = cid as usize;
    match comp {
        FixedCompartment::OrdnanceMagazine => {
            // Direct proportional ordnance destruction from this cell's authoritative sub-ledger
            if ci < state.cell_ordnance_milli.len() && state.cell_ordnance_milli[ci] > 0 {
                let burn = round_div_i128(state.cell_ordnance_milli[ci] as i128 * dmg_bp as i128, 10_000) as i64;
                let actual = burn.min(state.cell_ordnance_milli[ci]).max(0);
                state.cell_ordnance_milli[ci] -= actual;
                delta.ordnance_destroyed_milli += actual;

                // Non-recursive magazine cook-off check: `<30%` HP + thermal/missile hit + remaining ammo > 0
                let already_cooked = state.cooked_off_cells.contains(&cid);
                let high_heat_hit = matches!(pkt.channel, WeaponChannel::Thermal | WeaponChannel::Missile);
                if !already_cooked && next_hp < 3_000 && high_heat_hit && state.cell_ordnance_milli[ci] > 0 {
                    // Deduct ALL remaining ammo FIRST before computing blast energy (closes M4!)
                    let detonated_ammo = state.cell_ordnance_milli[ci];
                    state.cell_ordnance_milli[ci] = 0;
                    delta.ordnance_destroyed_milli += detonated_ammo;
                    state.cooked_off_cells.push(cid);
                    state.cell_hp_bp[ci] = 0;
                    state.dirty_networks = true;
                    delta.cookoffs_triggered += 1;

                    // Splash to 6-connected neighbors (capped globally per `(round, target_cell) <= 3500 bp`!)
                    let edges = build_3d_structural_edges(state.layout.chassis, state.layout.legacy_topology_v1);
                    let raw_splash: u16 = ((detonated_ammo / 4_000).clamp(800, 3_200)) as u16;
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
                        // HoneycombCellDeck attenuates blast splash by 60%!
                        let atten_bp = match nb_comp {
                            FixedCompartment::SpaceBay {
                                shell: SpaceBayShell::HoneycombCellDeck,
                                ..
                            } => 4_000,
                            FixedCompartment::CitadelBridge => 5_000,
                            _ => 10_000,
                        };
                        let eff_splash = round_div_i128(raw_splash as i128 * atten_bp, 10_000) as u16;
                        let used = round_secondary_accum.get(&nb).copied().unwrap_or(0);
                        let cap_left = MAX_COOKOFF_SECONDARY_BP_PER_ROUND.saturating_sub(used);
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
                            "弹药库 #{} 发生殉爆！损毁弹药 {}.{}t（邻格防爆封顶 35%）",
                            cid,
                            detonated_ammo / 1000,
                            (detonated_ammo.abs() % 1000) / 100
                        ),
                        "cookoff",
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
            );
        }
        FixedCompartment::EnergyPool => {
            push_hit_event(
                state,
                pkt.day,
                deck_z,
                cid,
                dir,
                format!("聚变能量池 #{} 受损（剩余 {}%），触发功率降载", cid, next_hp / 100),
                "compartment",
            );
        }
        FixedCompartment::ThermalChamber => {
            push_hit_event(
                state,
                pkt.day,
                deck_z,
                cid,
                dir,
                format!("主散热室 #{} 受损（剩余 {}%），排热上限下滑", cid, next_hp / 100),
                "compartment",
            );
        }
        FixedCompartment::SpaceBay { shell, .. } => {
            // Breach & deduplicated whole-bay depressurization (closes M5!)
            if next_hp < 4_500 {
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
                    // Casualty rate: OpenMegaBay depressurization suffers 2x casualties vs sealed Honeycomb!
                    let cas_bp: i128 = if is_open && first_depress {
                        (dmg_bp as i128 * 45 / 100).clamp(300, 3_500)
                    } else {
                        (dmg_bp as i128 * 18 / 100).clamp(80, 1_400)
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
    let target_killed = round_div_i128(total_here as i128 * casualty_bp, 10_000)
        .clamp(0, total_here as i128) as i64;
    if target_killed == 0 {
        return;
    }

    // Largest-remainder exact integer distribution across origin buckets
    let mut assigned: Vec<(usize, i64, i128)> = Vec::with_capacity(list.len());
    let mut sum_floor = 0i64;
    for (idx, coh) in list.iter().enumerate() {
        let num = (coh.persons as i128) * (target_killed as i128);
        let q = (num / (total_here as i128)).min(coh.persons as i128) as i64;
        let rem = num % (total_here as i128);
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

/// End-of-round single batch recomputation of connected networks, `MobilityState`, and 7-workshop SKU group health (closes A3, B5, B6, B7).
pub fn recompute_end_of_round_systems(state: &mut ShipDeckRuntimeState) {
    let geo = build_deck_geometry(state.layout.chassis);
    let cell_comp = build_cell_comp_map(&geo, &state.layout);
    let net = evaluate_ship_networks(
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

    // Unified MobilityState (single arbiter closing B7)
    let mut total_eng_cap = 0i128;
    let mut intact_eng_out = 0i128;
    let mut port_out = 0i128;
    let mut stbd_out = 0i128;
    let mut aux_backup_online = false;

    for cdef in &geo.cells {
        if let Some(FixedCompartment::EngineRoom { is_auxiliary_backup }) = cell_comp.get(&cdef.cell_id) {
            let hp = state.cell_hp_bp.get(cdef.cell_id as usize).copied().unwrap_or(10_000) as i128;
            let cap = if *is_auxiliary_backup { 45 } else { 120 };
            let out = round_div_i128(cap * hp, 10_000);
            total_eng_cap += cap;
            intact_eng_out += out;
            if cdef.col == 0 {
                port_out += out;
            } else if cdef.col == 2 {
                stbd_out += out;
            }
            if *is_auxiliary_backup && hp >= 2_500 {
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
        round_div_i128(asym_diff * 2_800, (port_out + stbd_out).max(1)).clamp(0, 2_800) as u16
    } else {
        0
    };

    // Structural safe thrust cap from overall hull compartment average health
    let mut active_cnt = 0i128;
    let mut hp_sum = 0i128;
    for (&cid, comp) in &cell_comp {
        if !comp.is_sealed_legacy() {
            active_cnt += 1;
            hp_sum += state.cell_hp_bp.get(cid as usize).copied().unwrap_or(10_000) as i128;
        }
    }
    let avg_hull_bp = if active_cnt > 0 {
        round_div_i128(hp_sum, active_cnt).clamp(1_500, 10_000) as u16
    } else {
        10_000
    };
    let structural_safe_thrust_bp = ((avg_hull_bp as i32 * 115) / 100).clamp(1_500, 10_000) as u16;

    let mut effective_thrust_bp = raw_thrust_bp
        .saturating_sub(yaw_penalty_bp)
        .min(structural_safe_thrust_bp);
    // Independent intact auxiliary backup engine guarantees minimum 15% emergency retreat thrust!
    if aux_backup_online && effective_thrust_bp < 1_500 {
        effective_thrust_bp = 1_500;
    }

    let immobilized = effective_thrust_bp <= THRUSTER_IMMOBILIZED_THRESHOLD_BP;
    let limp_home_eligible = !immobilized
        && (effective_thrust_bp <= LIMP_HOME_SUBSYSTEM_THRESHOLD_BP
            || state.weapon_gear == PowerHeatGear::Offline0
            || state.power_available_bp <= LIMP_HOME_SUBSYSTEM_THRESHOLD_BP);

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
        let e = groups.entry(comp.workshop_category()).or_insert((0, 0, 0, 0));
        e.0 += 1;
        if hp == 0 {
            e.3 += 1;
        } else if hp < 7_000 {
            e.2 += 1;
            e.1 += 1;
        } else {
            e.1 += 1;
        }
    }
    for (&face, &ext) in &state.layout.external_mounts {
        let hp = state.mount_hp_bp.get(&face).copied().unwrap_or(10_000);
        let e = groups.entry(ext.workshop_category()).or_insert((0, 0, 0, 0));
        e.0 += 1;
        if hp == 0 {
            e.3 += 1;
        } else if hp < 7_000 {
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
        let e = groups.entry(skin.workshop_category()).or_insert((0, 0, 0, 0));
        e.0 += 1;
        if hp == 0 {
            e.3 += 1;
        } else if hp < 7_000 {
            e.2 += 1;
            e.1 += 1;
        } else {
            e.1 += 1;
        }
    }
    state.system_groups = groups
        .into_iter()
        .map(|(category, (total_units, active_units, damaged_units, destroyed_units))| {
            SystemGroupMountHealth {
                category,
                total_units,
                active_units,
                damaged_units,
                destroyed_units,
            }
        })
        .collect();
}

/// Project actual per-compartment & per-mount health into `ShipRegionalDamageState` 5 regions (read-only projection!).
pub fn project_to_five_region_damage(
    state: &ShipDeckRuntimeState,
    dst: &mut ShipRegionalDamageState,
) {
    let geo = build_deck_geometry(state.layout.chassis);
    let cell_comp = build_cell_comp_map(&geo, &state.layout);

    let avg_of = |vals: &[u16]| -> u16 {
        if vals.is_empty() {
            return 10_000;
        }
        let sum: u64 = vals.iter().map(|&v| v as u64).sum();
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
            crate::v2::ship::layout::ExternalMountKind::PointDefenseCluster
            | crate::v2::ship::layout::ExternalMountKind::LightReconPdPod
            | crate::v2::ship::layout::ExternalMountKind::ExternalCraftDockRack => pd.push(hp),
            crate::v2::ship::layout::ExternalMountKind::DeployableRadiatorFin => th.push(hp),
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

/// Dockyard full/partial repair on actual damaged cells, faces & mounts (closes B7 repair loop!).
pub fn apply_dockyard_deck_repair_step(state: &mut ShipDeckRuntimeState, repair_bp_step: u16) -> bool {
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
        state.breached_entry_cells.retain(|&c| {
            state.cell_hp_bp.get(c as usize).copied().unwrap_or(10_000) < 7_500
        });
        state.cooked_off_cells.retain(|&c| {
            state.cell_hp_bp.get(c as usize).copied().unwrap_or(10_000) < 9_000
        });
        state.depressurized_blocks.clear();
        recompute_end_of_round_systems(state);
    }
    any_repaired
}

fn build_cell_comp_map(
    geo: &DeckGeometryCanvas,
    layout: &DeckLayout,
) -> BTreeMap<CellId, FixedCompartment> {
    let mut out = BTreeMap::new();
    let (coord_to_id, id_to_coord) = build_coord_id_maps(geo.chassis);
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
    geo: &DeckGeometryCanvas,
    layout: &DeckLayout,
    cell_comp: &BTreeMap<CellId, FixedCompartment>,
    doctrine: TargetRegionDoctrine,
    seed: u64,
) -> Option<FaceId> {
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
            let mut w = 10u32;
            match doctrine {
                TargetRegionDoctrine::ThrusterNozzles => {
                    if matches!(comp, FixedCompartment::EngineRoom { .. }) || dir == Dir6::Aft {
                        w = 48;
                    }
                }
                TargetRegionDoctrine::WeaponMounts => {
                    if matches!(comp, FixedCompartment::OrdnanceMagazine)
                        || ext.is_some_and(|e| e.firepower_profile().0 + e.firepower_profile().1 + e.firepower_profile().2 > 0)
                    {
                        w = 46;
                    }
                }
                TargetRegionDoctrine::PointDefenseAirlocks => {
                    if matches!(
                        ext,
                        Some(
                            crate::v2::ship::layout::ExternalMountKind::PointDefenseCluster
                                | crate::v2::ship::layout::ExternalMountKind::ExternalCraftDockRack
                                | crate::v2::ship::layout::ExternalMountKind::LightReconPdPod
                        )
                    ) || comp.is_space_bay()
                    {
                        w = 42;
                    }
                }
                TargetRegionDoctrine::ThermalPowerTrunk => {
                    if matches!(
                        comp,
                        FixedCompartment::EnergyPool | FixedCompartment::ThermalChamber
                    ) || matches!(
                        ext,
                        Some(crate::v2::ship::layout::ExternalMountKind::DeployableRadiatorFin)
                    ) {
                        w = 48;
                    }
                }
                TargetRegionDoctrine::CommandBridgeSensors => {
                    if matches!(comp, FixedCompartment::CitadelBridge)
                        || matches!(
                            ext,
                            Some(crate::v2::ship::layout::ExternalMountKind::LightReconPdPod)
                        )
                    {
                        w = 50;
                    }
                }
                TargetRegionDoctrine::Balanced => {
                    if ext.is_some() {
                        w = 14;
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
    let pick = (seed % total_w as u64) as u32;
    let mut acc = 0u32;
    for (face, w) in candidates {
        acc += w;
        if pick < acc {
            return Some(face);
        }
    }
    None
}

fn push_hit_event(
    state: &mut ShipDeckRuntimeState,
    day: u64,
    deck_z: i8,
    cell_id: CellId,
    face_dir: Dir6,
    summary_zh: String,
    severity: &str,
) {
    state.recent_hit_events.push(DeckHitTelemetryEvent {
        day,
        deck_z,
        cell_id,
        face_dir,
        summary_zh,
        severity: severity.to_string(),
    });
    if state.recent_hit_events.len() > 24 {
        let excess = state.recent_hit_events.len() - 24;
        state.recent_hit_events.drain(0..excess);
    }
}
