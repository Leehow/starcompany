//! Pure-Integer Connected-Component Power, Thermal & Ordnance Network Operator (`MAX_CELLS = 64`).
//!
//! Architecture split:
//! - Layer-3 Rust operator: stack-allocated 64-node Union-Find connected-component extraction,
//!   ordnance direct-feed adjacency scan, and high-heat magazine hazard detection.
//! - Layer-2 Lua / Baked rules: priority load shedding & `PowerHeatGear` hysteresis live in
//!   `scripts/v2/shipbuilding/multideck_eval.lua::evaluate_network_shedding` (called live at
//!   blueprint preview) and `scripts/v2/formulas/baked_ship_damage.lua` (`ship_damage.networks_3d`,
//!   read at end-of-round daily combat so `DailyLuaCalls == 0`).

use std::collections::BTreeMap;
use std::sync::Arc;

use sc_v2_data::ops::lut::BakedLutBank;
use sc_v2_data::types::CompiledV2Data;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::v2::ship::geometry::{
    build_3d_structural_edges_with_data, fusion_scale_bp_with_data, is_extra_express_edge,
    DeckGeometryCanvas,
};
use crate::v2::ship::layout::{
    CellId, DeckLayout, FaceId, FixedCompartment, PowerHeatGear, SpaceBayShell, SurfaceMountKind,
};
use crate::v2::ship_blocks::BlockChassisTier;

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

#[derive(Debug, Clone, Default, Serialize)]
pub(crate) struct RawNetworkComponentBucket {
    pub power_gen: i64,
    pub reactor_aux: i64,
    pub cool_cap: i64,
    pub cool_pump_power: i64,
    pub life_bridge_pow: i64,
    pub min_prop_pow: i64,
    pub shield_pow: i64,
    pub workshop_pow: i64,
    pub weapon_pow: i64,
    pub heat_base: i64,
    pub heat_weapons: i64,
}

pub(crate) struct RawNetworkGraphFacts {
    pub components: Vec<RawNetworkComponentBucket>,
    pub connected_component_count: u8,
    pub disconnected_weapons: Vec<FaceId>,
    pub magazine_heat_warnings: Vec<CellId>,
    pub ammo_weapon_count: u16,
    pub direct_fed_weapons: u16,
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

/// Layer-3 stack-allocated 64-node Union-Find connected-component extractor.
pub(crate) fn extract_network_graph_facts(
    data: &CompiledV2Data,
    geo: &DeckGeometryCanvas,
    layout: &DeckLayout,
    cell_comp: &BTreeMap<CellId, FixedCompartment>,
    cell_hp_bp: &[u16],
    mount_hp_bp: &BTreeMap<FaceId, u16>,
) -> RawNetworkGraphFacts {
    let n = (geo.cell_count as usize).min(MAX_SHIP_CELLS);
    let edges = build_3d_structural_edges_with_data(data, layout.chassis, layout.legacy_topology_v1);
    let min_cell_hp = data.u16_at(
        "/shipbuilding/modules_3d_catalog/networks_3d/min_active_cell_hp_bp",
        2_000,
    );
    let min_mount_hp = data.u16_at(
        "/shipbuilding/modules_3d_catalog/networks_3d/min_active_mount_hp_bp",
        2_500,
    );
    let trunk_ok_bp = i128::from(data.i64_at(
        "/shipbuilding/modules_3d_catalog/networks_3d/interdeck_trunk_eff_bp",
        10_000,
    ));
    let no_trunk_bp = i128::from(data.i64_at(
        "/shipbuilding/modules_3d_catalog/networks_3d/interdeck_no_trunk_eff_bp",
        9_400,
    ));

    let mut active = [false; MAX_SHIP_CELLS];
    let mut comp_kind = [FixedCompartment::SealedLegacyVoid; MAX_SHIP_CELLS];
    for c in 0..n {
        let cid = c as u8;
        if let Some(&ck) = cell_comp.get(&cid) {
            comp_kind[c] = ck;
            let hp = cell_hp_bp.get(c).copied().unwrap_or(10_000);
            if !ck.is_sealed_legacy() && hp >= min_cell_hp {
                active[c] = true;
            }
        }
    }

    let mut parent = [0u8; MAX_SHIP_CELLS];
    for (i, slot) in parent.iter_mut().enumerate().take(n) {
        *slot = i as u8;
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
                    || matches!(comp_kind[vi], FixedCompartment::ServiceTrunk)
                    || is_extra_express_edge(data, layout.chassis, u, v))
            {
                interdeck_trunk_bonus[ui] = true;
                interdeck_trunk_bonus[vi] = true;
            }
        }
    }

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

    let fusion_scale_bp = fusion_scale_bp_with_data(data, layout.chassis);
    let spin_pow = data.i64_at(
        "/shipbuilding/modules_3d_catalog/space_bay_extras/spin_ring_power_milli",
        5_000,
    );

    for i in 0..n {
        if !active[i] {
            continue;
        }
        let r = comp_root[i] as usize;
        let hp = i128::from(cell_hp_bp.get(i).copied().unwrap_or(10_000));
        let trunk_eff_bp = if geo.deck_count <= 1 || interdeck_trunk_bonus[i] {
            trunk_ok_bp
        } else {
            no_trunk_bp
        };

        if let Some(fk) = comp_kind[i].fixed_catalog_key() {
            let p_base = format!("/shipbuilding/modules_3d_catalog/fixed_compartments/{fk}");
            let base_gen = i128::from(data.i64_at(&format!("{p_base}/power_gen_milli"), 0));
            if base_gen > 0 {
                let hp_sq_bp = round_div_i128(hp * hp, 10_000);
                c_power_gen[r] +=
                    round_div_i128(base_gen * fusion_scale_bp * hp_sq_bp, 100_000_000) as i64;
            }
            c_reactor_aux[r] += data.i64_at(&format!("{p_base}/reactor_aux_milli"), 0);
            let base_cool = i128::from(data.i64_at(&format!("{p_base}/cooling_cap_milli"), 0));
            if base_cool > 0 {
                c_cool_cap[r] += round_div_i128(base_cool * hp * trunk_eff_bp, 100_000_000) as i64;
            }
            c_cool_pump_power[r] += data.i64_at(&format!("{p_base}/cool_pump_power_milli"), 0);
            c_life_bridge_pow[r] += data.i64_at(&format!("{p_base}/life_bridge_power_milli"), 0);
            c_min_prop_pow[r] += data.i64_at(&format!("{p_base}/min_prop_power_milli"), 0);
            let base_h = i128::from(data.i64_at(&format!("{p_base}/base_heat_milli"), 0));
            if matches!(comp_kind[i], FixedCompartment::EnergyPool) {
                c_heat_base[r] += round_div_i128(base_h * hp, 10_000) as i64;
            } else {
                c_heat_base[r] += base_h as i64;
            }
            if matches!(comp_kind[i], FixedCompartment::OrdnanceMagazine) {
                c_has_magazine[r] = true;
            }
        } else if let FixedCompartment::SpaceBay {
            fitout: Some(fo),
            spin_grav_ring,
            ..
        } = comp_kind[i]
        {
            let p = fo.base_power_draw_unit_milli_with_data(data)
                + if spin_grav_ring { spin_pow } else { 0 };
            let h = fo.base_heat_gen_unit_milli_with_data(data);
            let ws_tier_ptr = format!(
                "/shipbuilding/modules_3d_catalog/space_bay_fitouts_3d/{}/is_workshop_power_tier",
                fo.as_str()
            );
            if data.bool_at(&ws_tier_ptr, false) {
                c_workshop_pow[r] += p;
            } else {
                c_life_bridge_pow[r] += p;
            }
            c_heat_base[r] += h;
        }
    }

    let mut disconnected_weapons = Vec::new();
    for (&face, &skin) in &layout.surface_mounts {
        let ci = face.cell as usize;
        if ci < n && active[ci] {
            let r = comp_root[ci] as usize;
            let p = skin.base_power_draw_milli_with_data(data);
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
        if m_hp < min_mount_hp {
            continue;
        }
        let fp = mount.firepower_profile_with_data(data);
        let has_fp = fp.0 + fp.1 + fp.2 > 0;
        if ci >= n || !active[ci] {
            if has_fp {
                disconnected_weapons.push(face);
            }
            continue;
        }
        let r = comp_root[ci] as usize;
        if c_power_gen[r] <= 0 && has_fp {
            disconnected_weapons.push(face);
        }
        if mount.consumes_ordnance_with_data(data) {
            ammo_weapon_count += 1;
            if !c_has_magazine[r] && layout.chassis != BlockChassisTier::Small {
                disconnected_weapons.push(face);
            }
            let is_direct = matches!(comp_kind[ci], FixedCompartment::OrdnanceMagazine)
                || edges.iter().any(|&(u, v, _)| {
                    (u == face.cell
                        && matches!(comp_kind[v as usize], FixedCompartment::OrdnanceMagazine))
                        || (v == face.cell
                            && matches!(comp_kind[u as usize], FixedCompartment::OrdnanceMagazine))
                });
            if is_direct {
                direct_fed_weapons += 1;
            }
        }
        let hd = mount.base_heat_delta_milli_with_data(data);
        let pd = mount.base_power_draw_milli_with_data(data);
        if hd < 0 {
            let eff_cool = round_div_i128(i128::from(-hd) * i128::from(m_hp), 10_000) as i64;
            c_cool_cap[r] += eff_cool;
            c_cool_pump_power[r] += pd;
        } else {
            c_weapon_pow[r] += pd;
            c_heat_weapons[r] += hd;
        }
    }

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

    let mut components = Vec::with_capacity(component_count as usize);
    for r in 0..n {
        if roots_seen[r] {
            components.push(RawNetworkComponentBucket {
                power_gen: c_power_gen[r],
                reactor_aux: c_reactor_aux[r],
                cool_cap: c_cool_cap[r],
                cool_pump_power: c_cool_pump_power[r],
                life_bridge_pow: c_life_bridge_pow[r],
                min_prop_pow: c_min_prop_pow[r],
                shield_pow: c_shield_pow[r],
                workshop_pow: c_workshop_pow[r],
                weapon_pow: c_weapon_pow[r],
                heat_base: c_heat_base[r],
                heat_weapons: c_heat_weapons[r],
            });
        }
    }

    RawNetworkGraphFacts {
        components,
        connected_component_count: component_count,
        disconnected_weapons,
        magazine_heat_warnings,
        ammo_weapon_count,
        direct_fed_weapons,
    }
}

/// Parse `multideck_eval.lua::evaluate_network_shedding` output JSON into `NetworkEvaluation`.
pub(crate) fn network_eval_from_lua_json(
    net_val: &Value,
    facts: RawNetworkGraphFacts,
) -> NetworkEvaluation {
    let gear_str = net_val
        .get("weapon_gear")
        .and_then(Value::as_str)
        .unwrap_or("full100");
    let weapon_gear = PowerHeatGear::from_key(gear_str);
    NetworkEvaluation {
        power_supply_milli: net_val
            .get("power_supply_milli")
            .and_then(Value::as_i64)
            .unwrap_or(0),
        power_demand_milli: net_val
            .get("power_demand_milli")
            .and_then(Value::as_i64)
            .unwrap_or(0),
        essential_power_demand_milli: net_val
            .get("essential_power_demand_milli")
            .and_then(Value::as_i64)
            .unwrap_or(0),
        power_margin_milli: net_val
            .get("power_margin_milli")
            .and_then(Value::as_i64)
            .unwrap_or(0),
        cooling_capacity_milli: net_val
            .get("cooling_capacity_milli")
            .and_then(Value::as_i64)
            .unwrap_or(0),
        heat_load_milli: net_val
            .get("heat_load_milli")
            .and_then(Value::as_i64)
            .unwrap_or(0),
        heat_margin_milli: net_val
            .get("heat_margin_milli")
            .and_then(Value::as_i64)
            .unwrap_or(0),
        power_available_bp: net_val
            .get("power_available_bp")
            .and_then(Value::as_i64)
            .unwrap_or(10_000) as u16,
        cooling_available_bp: net_val
            .get("cooling_available_bp")
            .and_then(Value::as_i64)
            .unwrap_or(10_000) as u16,
        shield_online: net_val
            .get("shield_online")
            .and_then(Value::as_bool)
            .unwrap_or(true),
        weapon_gear,
        weapon_duty_cycle_bp: net_val
            .get("weapon_duty_cycle_bp")
            .and_then(Value::as_i64)
            .unwrap_or_else(|| i64::from(weapon_gear.bp())) as u16,
        connected_component_count: facts.connected_component_count,
        disconnected_weapons: facts.disconnected_weapons,
        magazine_heat_warnings: facts.magazine_heat_warnings,
        ammo_direct_feed_bonus_bp: net_val
            .get("ammo_direct_feed_bonus_bp")
            .and_then(Value::as_i64)
            .unwrap_or(0) as u16,
    }
}

/// Zero-Lua-call baked solver for daily combat round-end recomputation (`DailyLuaCalls == 0`),
/// reading all shedding & hysteresis coefficients from `luts.baked_rules["/ship_damage/networks_3d"]`!
pub fn evaluate_ship_networks_baked(
    data: &CompiledV2Data,
    luts: &BakedLutBank,
    geo: &DeckGeometryCanvas,
    layout: &DeckLayout,
    cell_comp: &BTreeMap<CellId, FixedCompartment>,
    cell_hp_bp: &[u16],
    mount_hp_bp: &BTreeMap<FaceId, u16>,
    prev_weapon_gear: PowerHeatGear,
) -> NetworkEvaluation {
    let facts =
        extract_network_graph_facts(data, geo, layout, cell_comp, cell_hp_bp, mount_hp_bp);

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

    for c in &facts.components {
        let bootstrap_need = c.reactor_aux + c.cool_pump_power;
        let mut gen = c.power_gen;
        let mut cool = c.cool_cap;
        if gen < bootstrap_need {
            let ratio = if bootstrap_need > 0 {
                round_div_i128(i128::from(gen) * 10_000, i128::from(bootstrap_need))
                    .clamp(0, 10_000)
            } else {
                10_000
            };
            cool = round_div_i128(i128::from(cool) * ratio, 10_000) as i64;
            gen = round_div_i128(i128::from(gen) * ratio, 10_000) as i64;
        }
        let mut rem_pow = (gen - bootstrap_need).max(0);
        rem_pow = (rem_pow - c.life_bridge_pow).max(0);
        rem_pow = (rem_pow - c.min_prop_pow).max(0);
        let sh_give = rem_pow.min(c.shield_pow);
        rem_pow -= sh_give;
        shield_funded_total += sh_give;
        shield_demand_total += c.shield_pow;
        let ws_give = rem_pow.min(c.workshop_pow);
        rem_pow -= ws_give;
        let wp_give = rem_pow.min(c.weapon_pow);
        weapon_power_funded += wp_give;
        weapon_power_demand += c.weapon_pow;

        let rem_cool = (cool - c.heat_base).max(0);
        let wc_give = rem_cool.min(c.heat_weapons);
        weapon_cool_funded += wc_give;
        weapon_heat_demand += c.heat_weapons;

        total_power_supply += gen;
        let ess = bootstrap_need + c.life_bridge_pow + c.min_prop_pow;
        total_essential_power_demand += ess;
        total_power_demand += ess + c.shield_pow + c.workshop_pow + c.weapon_pow;
        total_cooling_cap += cool;
        total_heat_load += c.heat_base + c.heat_weapons;
    }

    let power_available_bp = if total_power_demand > 0 {
        round_div_i128(
            i128::from(total_power_supply) * 10_000,
            i128::from(total_power_demand),
        )
        .clamp(0, 10_000) as u16
    } else {
        10_000
    };
    let cooling_available_bp = if total_heat_load > 0 {
        round_div_i128(
            i128::from(total_cooling_cap) * 10_000,
            i128::from(total_heat_load),
        )
        .clamp(0, 10_000) as u16
    } else {
        10_000
    };
    let wp_pow_ratio = if weapon_power_demand > 0 {
        round_div_i128(
            i128::from(weapon_power_funded) * 10_000,
            i128::from(weapon_power_demand),
        )
    } else {
        10_000
    };
    let wp_cool_ratio = if weapon_heat_demand > 0 {
        round_div_i128(
            i128::from(weapon_cool_funded) * 10_000,
            i128::from(weapon_heat_demand),
        )
    } else {
        10_000
    };
    let joint_wp_ratio = wp_pow_ratio.min(wp_cool_ratio);
    let weapon_gear = PowerHeatGear::from_ratio_bp_with_luts(luts, joint_wp_ratio, prev_weapon_gear);

    let sh_num = luts.rule_i64("/ship_damage/networks_3d/shield_online_num", 7);
    let sh_den = luts.rule_i64("/ship_damage/networks_3d/shield_online_den", 10);
    let shield_online =
        shield_demand_total == 0 || shield_funded_total * sh_den >= shield_demand_total * sh_num;

    let max_feed_bp = i128::from(luts.rule_i64(
        "/ship_damage/networks_3d/ammo_direct_feed_max_bp",
        800,
    ));
    let ammo_direct_feed_bonus_bp = if facts.ammo_weapon_count > 0 {
        round_div_i128(
            i128::from(facts.direct_fed_weapons) * max_feed_bp,
            i128::from(facts.ammo_weapon_count),
        )
        .min(max_feed_bp) as u16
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
        weapon_duty_cycle_bp: weapon_gear.bp_with_luts(luts),
        connected_component_count: facts.connected_component_count,
        disconnected_weapons: facts.disconnected_weapons,
        magazine_heat_warnings: facts.magazine_heat_warnings,
        ammo_direct_feed_bonus_bp,
    }
}

/// Live Lua-driven network evaluator bound to `data` (honors live edits to `multideck_eval.lua`).
pub fn evaluate_ship_networks_with_data(
    data: &Arc<CompiledV2Data>,
    geo: &DeckGeometryCanvas,
    layout: &DeckLayout,
    cell_comp: &BTreeMap<CellId, FixedCompartment>,
    cell_hp_bp: &[u16],
    mount_hp_bp: &BTreeMap<FaceId, u16>,
    prev_weapon_gear: PowerHeatGear,
) -> NetworkEvaluation {
    let facts =
        extract_network_graph_facts(data, geo, layout, cell_comp, cell_hp_bp, mount_hp_bp);
    let ctx_json = json!({
        "components": facts.components,
        "ammo_weapon_count": facts.ammo_weapon_count,
        "direct_fed_weapons": facts.direct_fed_weapons,
        "prev_weapon_gear": prev_weapon_gear.as_str(),
    });
    if let Ok(net_val) = crate::v2::policy_host::eval_data_lua_policy(
        data,
        "shipbuilding/multideck_eval.lua",
        "evaluate_network_shedding",
        &ctx_json,
    ) {
        return network_eval_from_lua_json(&net_val, facts);
    }
    evaluate_ship_networks_baked(
        data,
        &crate::v2::policy_host::official_base_luts(),
        geo,
        layout,
        cell_comp,
        cell_hp_bp,
        mount_hp_bp,
        prev_weapon_gear,
    )
}

/// Default entry point preserving existing signature (zero daily Lua calls!).
pub fn evaluate_ship_networks(
    geo: &DeckGeometryCanvas,
    layout: &DeckLayout,
    cell_comp: &BTreeMap<CellId, FixedCompartment>,
    cell_hp_bp: &[u16],
    mount_hp_bp: &BTreeMap<FaceId, u16>,
    prev_weapon_gear: PowerHeatGear,
) -> NetworkEvaluation {
    evaluate_ship_networks_baked(
        CompiledV2Data::official_base_static(),
        &crate::v2::policy_host::official_base_luts(),
        geo,
        layout,
        cell_comp,
        cell_hp_bp,
        mount_hp_bp,
        prev_weapon_gear,
    )
}
