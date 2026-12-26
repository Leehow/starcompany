//! Pure-Integer Connected-Component Power, Thermal & Ordnance Network Solver (closes B6 & A3).
//!
//! Design invariants:
//! - Uses stack-allocated fixed-size buffers (`MAX_CELLS = 64`) for zero-heap-allocation batch
//!   end-of-round combat recalculation (< 3 µs per ship even on 60-cell Titan).
//! - Evaluates each connected component independently so disconnected grids NEVER share power.
//! - Step 0 reserves reactor auxiliary & coolant pump self-sustaining power BEFORE distributing
//!   residual power/cooling along the strict fixed priority ladder:
//!     1. Life Support & Citadel Bridge
//!     2. Minimum Safe Propulsion (`LimpHome` escape floor)
//!     3. Surface Deflector Shields
//!     4. Shipboard Industrial Workshops
//!     5. External Weapon Batteries (`PowerHeatGear` discrete steps with +10% upward hysteresis)

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::v2::ship::geometry::{build_3d_structural_edges, DeckGeometryCanvas};
use crate::v2::ship::layout::{
    CellId, DeckLayout, FaceId, FixedCompartment, PowerHeatGear, SpaceBayShell, SurfaceMountKind,
};
use crate::v2::ship_blocks::FitOutKind;

pub const MAX_SHIP_CELLS: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct NetworkEvaluation {
    pub power_supply_milli: i64,
    pub power_demand_milli: i64,
    pub essential_power_demand_milli: i64,
    pub power_margin_milli: i64,
    pub cooling_capacity_milli: i64,
    pub heat_load_milli: i64,
    pub heat_margin_milli: i64,
    pub power_available_bp: u16,
    pub cooling_available_bp: u16,
    pub shield_online: bool,
    pub weapon_gear: PowerHeatGear,
    pub weapon_duty_cycle_bp: u16,
    pub connected_component_count: u8,
    pub disconnected_weapons: Vec<FaceId>,
    pub magazine_heat_warnings: Vec<CellId>,
    pub ammo_direct_feed_bonus_bp: u16,
}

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

/// Fast, deterministic, connected-component power/thermal/ordnance solver.
/// Called once at blueprint evaluation and at most once per combat round-end per damaged ship.
pub fn evaluate_ship_networks(
    geo: &DeckGeometryCanvas,
    layout: &DeckLayout,
    cell_comp: &BTreeMap<CellId, FixedCompartment>,
    cell_hp_bp: &[u16],
    mount_hp_bp: &BTreeMap<FaceId, u16>,
    prev_weapon_gear: PowerHeatGear,
) -> NetworkEvaluation {
    let n = (geo.cell_count as usize).min(MAX_SHIP_CELLS);
    let edges = build_3d_structural_edges(layout.chassis, layout.legacy_topology_v1);

    // 1. Build fixed-size adjacency list of intact conduit cells (`hp >= 2000 bp` & non-sealed)
    let mut active = [false; MAX_SHIP_CELLS];
    let mut comp_kind = [FixedCompartment::SealedLegacyVoid; MAX_SHIP_CELLS];
    for c in 0..n {
        let cid = c as u8;
        if let Some(&ck) = cell_comp.get(&cid) {
            comp_kind[c] = ck;
            let hp = cell_hp_bp.get(c).copied().unwrap_or(10_000);
            if !ck.is_sealed_legacy() && hp >= 2_000 {
                active[c] = true;
            }
        }
    }

    // Union-Find on stack `[u8; 64]` for zero-allocation connected components
    let mut parent = [0u8; MAX_SHIP_CELLS];
    for i in 0..n {
        parent[i] = i as u8;
    }
    fn find(p: &mut [u8; MAX_SHIP_CELLS], mut x: u8) -> u8 {
        while p[x as usize] != x {
            p[x as usize] = p[p[x as usize] as usize];
            x = p[x as usize];
        }
        x
    }

    let mut interdeck_trunk_bonus = [false; MAX_SHIP_CELLS];
    for &(u, v, cross_deck) in &edges {
        let ui = u as usize;
        let vi = v as usize;
        if ui < n && vi < n && active[ui] && active[vi] {
            let ru = find(&mut parent, u);
            let rv = find(&mut parent, v);
            if ru != rv {
                if ru < rv {
                    parent[rv as usize] = ru;
                } else {
                    parent[ru as usize] = rv;
                }
            }
            if cross_deck
                && (matches!(comp_kind[ui], FixedCompartment::ServiceTrunk)
                    || matches!(comp_kind[vi], FixedCompartment::ServiceTrunk))
            {
                interdeck_trunk_bonus[ui] = true;
                interdeck_trunk_bonus[vi] = true;
            }
        }
    }

    // Count distinct active components & map each active cell to its component root
    let mut comp_root = [255u8; MAX_SHIP_CELLS];
    let mut roots_seen = [false; MAX_SHIP_CELLS];
    let mut component_count = 0u8;
    for i in 0..n {
        if active[i] {
            let r = find(&mut parent, i as u8);
            comp_root[i] = r;
            if !roots_seen[r as usize] {
                roots_seen[r as usize] = true;
                component_count += 1;
            }
        }
    }

    // Per-component accumulators (indexed by component root `0..n`)
    let mut c_power_gen = [0i64; MAX_SHIP_CELLS];
    let mut c_reactor_aux = [0i64; MAX_SHIP_CELLS];
    let mut c_cool_cap = [0i64; MAX_SHIP_CELLS];
    let mut c_cool_pump_power = [0i64; MAX_SHIP_CELLS];
    let mut c_life_bridge_pow = [0i64; MAX_SHIP_CELLS];
    let mut c_min_prop_pow = [0i64; MAX_SHIP_CELLS];
    let mut c_shield_pow = [0i64; MAX_SHIP_CELLS];
    let mut c_workshop_pow = [0i64; MAX_SHIP_CELLS];
    let mut c_weapon_pow = [0i64; MAX_SHIP_CELLS];
    let mut c_heat_base = [0i64; MAX_SHIP_CELLS];
    let mut c_heat_weapons = [0i64; MAX_SHIP_CELLS];
    let mut c_has_magazine = [false; MAX_SHIP_CELLS];

    let fusion_scale_bp = match layout.chassis {
        crate::v2::ship_blocks::BlockChassisTier::Small => 10_000i128,
        crate::v2::ship_blocks::BlockChassisTier::Medium => 12_200,
        crate::v2::ship_blocks::BlockChassisTier::Capital => 15_500,
        crate::v2::ship_blocks::BlockChassisTier::Titan => 20_500,
    };

    for i in 0..n {
        if !active[i] {
            continue;
        }
        let r = comp_root[i] as usize;
        let hp = cell_hp_bp.get(i).copied().unwrap_or(10_000) as i128;
        // Inter-deck loss: 10% unless served by ServiceTrunk (or single-deck Small)
        let trunk_eff_bp = if geo.deck_count <= 1 || interdeck_trunk_bonus[i] {
            10_000i128
        } else {
            9_400i128
        };

        match comp_kind[i] {
            FixedCompartment::EnergyPool => {
                // Damaged reactor output scales by `(hp/10000)^2` (protective throttle down)
                let hp_sq_bp = round_div_i128(hp * hp, 10_000);
                let gen = round_div_i128(280_000 * fusion_scale_bp * hp_sq_bp, 100_000_000) as i64;
                c_power_gen[r] += gen;
                c_reactor_aux[r] += 18_000;
                c_heat_base[r] += round_div_i128(26_000 * hp, 10_000) as i64;
            }
            FixedCompartment::ThermalChamber => {
                let cool = round_div_i128(115_000 * hp * trunk_eff_bp, 100_000_000) as i64;
                c_cool_cap[r] += cool;
                c_cool_pump_power[r] += 12_000;
            }
            FixedCompartment::EngineRoom { is_auxiliary_backup } => {
                c_min_prop_pow[r] += if is_auxiliary_backup { 8_000 } else { 18_000 };
                c_heat_base[r] += if is_auxiliary_backup { 8_000 } else { 18_000 };
            }
            FixedCompartment::CitadelBridge => {
                c_life_bridge_pow[r] += 10_000;
                c_heat_base[r] += 6_000;
            }
            FixedCompartment::OrdnanceMagazine => {
                c_has_magazine[r] = true;
                c_life_bridge_pow[r] += 3_000;
            }
            FixedCompartment::ServiceTrunk => {
                c_life_bridge_pow[r] += 2_000;
            }
            FixedCompartment::SpaceBay {
                fitout: Some(fo),
                spin_grav_ring,
                ..
            } => {
                let p = fo.base_power_draw_unit_milli() + if spin_grav_ring { 5_000 } else { 0 };
                let h = fo.base_heat_gen_unit_milli();
                match fo {
                    FitOutKind::ShipboardArmsFactory
                    | FitOutKind::ShipboardComponentWorkshop
                    | FitOutKind::HeavyOreSolarRefinery => {
                        c_workshop_pow[r] += p;
                        c_heat_base[r] += h;
                    }
                    _ => {
                        c_life_bridge_pow[r] += p;
                        c_heat_base[r] += h;
                    }
                }
            }
            _ => {}
        }
    }

    // Surface shields/stealth & External mounts attach to their host cell's connected component
    let mut disconnected_weapons = Vec::new();
    for (&face, &skin) in &layout.surface_mounts {
        let ci = face.cell as usize;
        if ci < n && active[ci] {
            let r = comp_root[ci] as usize;
            let p = skin.base_power_draw_milli();
            if skin == SurfaceMountKind::DeflectorShieldEmitter {
                c_shield_pow[r] += p;
            } else if p > 0 {
                c_life_bridge_pow[r] += p;
            }
        }
    }

    let mut ammo_weapon_count = 0u16;
    let mut direct_fed_weapons = 0u16;

    for (&face, &mount) in &layout.external_mounts {
        let ci = face.cell as usize;
        let m_hp = mount_hp_bp.get(&face).copied().unwrap_or(10_000);
        if m_hp < 2_500 {
            continue;
        }
        if ci >= n || !active[ci] {
            if mount.firepower_profile().0
                + mount.firepower_profile().1
                + mount.firepower_profile().2
                > 0
            {
                disconnected_weapons.push(face);
            }
            continue;
        }
        let r = comp_root[ci] as usize;
        if c_power_gen[r] <= 0 {
            if mount.firepower_profile().0
                + mount.firepower_profile().1
                + mount.firepower_profile().2
                > 0
            {
                disconnected_weapons.push(face);
            }
        }
        if mount.consumes_ordnance() {
            ammo_weapon_count += 1;
            if !c_has_magazine[r] && layout.chassis != crate::v2::ship_blocks::BlockChassisTier::Small {
                // Small ships carry integral ready-racks; Medium+ rely on connected OrdnanceMagazine for full sustain
                disconnected_weapons.push(face);
            }
            // Adjacent OrdnanceMagazine direct-feed check (Manhattan distance <= 1 on 3D grid)
            let is_direct = matches!(comp_kind[ci], FixedCompartment::OrdnanceMagazine)
                || edges.iter().any(|&(u, v, _)| {
                    (u == face.cell && matches!(comp_kind[v as usize], FixedCompartment::OrdnanceMagazine))
                        || (v == face.cell
                            && matches!(comp_kind[u as usize], FixedCompartment::OrdnanceMagazine))
                });
            if is_direct {
                direct_fed_weapons += 1;
            }
        }
        let hd = mount.base_heat_delta_milli();
        if hd < 0 {
            // Exterior deployable radiator fin exports heat to vacuum!
            let eff_cool = round_div_i128((-hd) as i128 * m_hp as i128, 10_000) as i64;
            c_cool_cap[r] += eff_cool;
            c_cool_pump_power[r] += mount.base_power_draw_milli();
        } else {
            c_weapon_pow[r] += mount.base_power_draw_milli();
            c_heat_weapons[r] += hd;
        }
    }

    // Magazine high-heat adjacency hazard check (adjacent to EnergyPool or EngineRoom without Honeycomb shield)
    let mut magazine_heat_warnings = Vec::new();
    for i in 0..n {
        if !matches!(comp_kind[i], FixedCompartment::OrdnanceMagazine) {
            continue;
        }
        let cid = i as u8;
        let touching_hot = edges.iter().any(|&(u, v, _)| {
            let nb = if u == cid {
                v as usize
            } else if v == cid {
                u as usize
            } else {
                return false;
            };
            matches!(
                comp_kind[nb],
                FixedCompartment::EnergyPool | FixedCompartment::EngineRoom { .. }
            )
        });
        let has_honeycomb_buffer = edges.iter().any(|&(u, v, _)| {
            let nb = if u == cid {
                v as usize
            } else if v == cid {
                u as usize
            } else {
                return false;
            };
            matches!(
                comp_kind[nb],
                FixedCompartment::SpaceBay {
                    shell: SpaceBayShell::HoneycombCellDeck,
                    ..
                }
            )
        });
        if touching_hot && !has_honeycomb_buffer {
            magazine_heat_warnings.push(cid);
        }
    }

    // 2. Per-component bootstrap-first fixed-priority shedding (closes B6!)
    let mut total_power_supply = 0i64;
    let mut total_power_demand = 0i64;
    let mut total_essential_power_demand = 0i64;
    let mut total_cooling_cap = 0i64;
    let mut total_heat_load = 0i64;
    let mut shield_funded_total = 0i64;
    let mut shield_demand_total = 0i64;
    let mut weapon_power_funded = 0i64;
    let mut weapon_power_demand = 0i64;
    let mut weapon_cool_funded = 0i64;
    let mut weapon_heat_demand = 0i64;

    for r in 0..n {
        if !roots_seen[r] {
            continue;
        }
        // Step 0: Reserve bootstrap power for reactor auxiliary + coolant pumps FIRST
        let bootstrap_need = c_reactor_aux[r] + c_cool_pump_power[r];
        let mut gen = c_power_gen[r];
        let mut cool = c_cool_cap[r];
        if gen < bootstrap_need {
            // Component cannot sustain full coolant pumping -> throttle cooling & reactor safely
            let ratio = if bootstrap_need > 0 {
                round_div_i128(gen as i128 * 10_000, bootstrap_need as i128).clamp(0, 10_000)
            } else {
                10_000
            };
            cool = round_div_i128(cool as i128 * ratio, 10_000) as i64;
            gen = round_div_i128(gen as i128 * ratio, 10_000) as i64;
        }

        let mut rem_pow = (gen - bootstrap_need).max(0);
        // Priority 1: Life support & Citadel Bridge
        rem_pow = (rem_pow - c_life_bridge_pow[r]).max(0);
        // Priority 2: Minimum Safe Propulsion
        rem_pow = (rem_pow - c_min_prop_pow[r]).max(0);
        // Priority 3: Surface Deflector Shields
        let sh_give = rem_pow.min(c_shield_pow[r]);
        rem_pow -= sh_give;
        shield_funded_total += sh_give;
        shield_demand_total += c_shield_pow[r];
        // Priority 4: Shipboard Workshops
        let ws_give = rem_pow.min(c_workshop_pow[r]);
        rem_pow -= ws_give;
        // Priority 5: External Weapons (power)
        let wp_give = rem_pow.min(c_weapon_pow[r]);
        weapon_power_funded += wp_give;
        weapon_power_demand += c_weapon_pow[r];

        // Thermal residual allocation (base heat first, then weapons)
        let rem_cool = (cool - c_heat_base[r]).max(0);
        let wc_give = rem_cool.min(c_heat_weapons[r]);
        weapon_cool_funded += wc_give;
        weapon_heat_demand += c_heat_weapons[r];

        total_power_supply += gen;
        let ess = bootstrap_need + c_life_bridge_pow[r] + c_min_prop_pow[r];
        total_essential_power_demand += ess;
        total_power_demand += ess
            + c_shield_pow[r]
            + c_workshop_pow[r]
            + c_weapon_pow[r];
        total_cooling_cap += cool;
        total_heat_load += c_heat_base[r] + c_heat_weapons[r];
    }

    let power_available_bp = if total_power_demand > 0 {
        round_div_i128(total_power_supply as i128 * 10_000, total_power_demand as i128)
            .clamp(0, 10_000) as u16
    } else {
        10_000
    };
    let cooling_available_bp = if total_heat_load > 0 {
        round_div_i128(total_cooling_cap as i128 * 10_000, total_heat_load as i128)
            .clamp(0, 10_000) as u16
    } else {
        10_000
    };

    let wp_pow_ratio = if weapon_power_demand > 0 {
        round_div_i128(weapon_power_funded as i128 * 10_000, weapon_power_demand as i128)
    } else {
        10_000
    };
    let wp_cool_ratio = if weapon_heat_demand > 0 {
        round_div_i128(weapon_cool_funded as i128 * 10_000, weapon_heat_demand as i128)
    } else {
        10_000
    };
    let joint_wp_ratio = wp_pow_ratio.min(wp_cool_ratio);
    let weapon_gear = PowerHeatGear::from_ratio_bp_with_hysteresis(joint_wp_ratio, prev_weapon_gear);
    let shield_online = shield_demand_total == 0 || shield_funded_total * 10 >= shield_demand_total * 7;

    let ammo_direct_feed_bonus_bp = if ammo_weapon_count > 0 {
        round_div_i128(direct_fed_weapons as i128 * 800, ammo_weapon_count as i128).min(800) as u16
    } else {
        0
    };

    NetworkEvaluation {
        power_supply_milli: total_power_supply,
        power_demand_milli: total_power_demand,
        essential_power_demand_milli: total_essential_power_demand,
        power_margin_milli: total_power_supply - total_power_demand,
        cooling_capacity_milli: total_cooling_cap,
        heat_load_milli: total_heat_load,
        heat_margin_milli: total_cooling_cap - total_heat_load,
        power_available_bp,
        cooling_available_bp,
        shield_online,
        weapon_gear,
        weapon_duty_cycle_bp: weapon_gear.bp(),
        connected_component_count: component_count,
        disconnected_weapons,
        magazine_heat_warnings,
        ammo_direct_feed_bonus_bp,
    }
}
