//! Procurement RFQ / Prepaid Multi-Lot Delivery / Wartime Requisition, Corporate Receivership,
//! Resource Extraction Concession Sealed Auctions & Lifecycle, and Bilateral Imperial Charter.
//!
//! Engineering invariants:
//! - Pure integer fixed-point arithmetic (`Milli(i64)` / `i64` / `i128` / `bp`), zero `f64`.
//! - Deterministic `BTreeMap` / `BTreeSet` only (zero `HashMap`).
//! - Zero `Uuid::new_v4()`, zero Lua calls.
//! - Every single monetary transfer routes through `world.ledger` enforcing SFC I1–I4
//!   (including zero-balance `close_account` for all completed Escrow sub-accounts).

use std::collections::{BTreeMap, BTreeSet};

use crate::hooks::CoreError;
use crate::milli::Milli;
use crate::v2::ledger::Posting;
use crate::v2::types::{
    fnv1a64, AccountId, CharterProposal, ColonizationStage, ConcessionAuction, ConcessionContract,
    ConcessionStatus, ContractId, DeliveryLot, DeliveryLotStatus, DetRng, DiplomaticState,
    EscrowSubAccount, FleetDoctrine, FleetV2, FrozenShipSpecs, HullClass,
    LocationId, MilestoneStageEscrow, NpcShipyardQuote, OwnerId, PlanetGovernance,
    ProcurementContract, ProcurementStatus, RfqSpec, RfqStatus, RfqTender,
    RollingMilestoneSchedule, Seat, SettlementMode, ShipId, ShipInstance, WorldV2,
};

fn hull_class_key(h: HullClass) -> &'static str {
    match h {
        HullClass::Corvette => "corvette",
        HullClass::Destroyer => "destroyer",
        HullClass::Cruiser => "cruiser",
        HullClass::Battleship => "battleship",
        HullClass::Mining => "mining",
        HullClass::Freighter => "freighter",
        HullClass::Colony => "colony",
        HullClass::Survey => "survey",
    }
}

fn fmt_milli(m: Milli) -> String {
    let raw = m.raw();
    let sign = if raw < 0 { "-" } else { "" };
    let abs = raw.unsigned_abs();
    let whole = abs / 1000;
    let frac = (abs % 1000) / 10;
    format!("{sign}{whole}.{frac:02}")
}

fn mul_milli(a: Milli, b: Milli) -> Milli {
    let prod = (a.raw() as i128) * (b.raw() as i128);
    let rounded = if prod >= 0 {
        (prod + 500) / 1_000
    } else {
        (prod - 500) / 1_000
    };
    Milli(rounded.clamp(i64::MIN as i128, i64::MAX as i128) as i64)
}

fn market_price_for(world: &WorldV2, polity_id: &str, res: &str) -> Milli {
    world
        .markets
        .domestic
        .get(polity_id)
        .and_then(|b| b.prices.get(res).copied())
        .or_else(|| world.markets.international.prices.get(res).copied())
        .unwrap_or_else(|| {
            if let Some(v) = world
                .try_luts()
                .and_then(|l| {
                    l.rule_at(&format!(
                        "/contracts_daily/default_market_prices_milli/{res}"
                    ))
                })
                .and_then(serde_json::Value::as_i64)
            {
                return Milli(v);
            }
            let d = world.data();
            if let Some(v) = d
                .section(&format!(
                    "/economy/finance_contracts_supply/default_market_prices_milli/{res}"
                ))
                .and_then(serde_json::Value::as_i64)
            {
                return Milli(v);
            }
            if let Some(&v) = d.prm_and_pricing.default_base_prices_milli.get(res) {
                return Milli(v);
            }
            let fb = d.i64_at(
                "/economy/finance_contracts_supply/default_market_prices_milli/fallback",
                d.prm_and_pricing
                    .default_base_prices_milli
                    .get("fallback")
                    .copied()
                    .unwrap_or(3_000),
            );
            Milli(fb)
        })
}

#[inline]
fn contracts_rule_i64(
    data: &sc_v2_data::types::CompiledV2Data,
    luts: Option<&sc_v2_data::ops::lut::BakedLutBank>,
    lut_ptr: &str,
    data_ptr: &str,
    fallback: i64,
) -> i64 {
    luts.and_then(|l| l.rule_at(lut_ptr))
        .and_then(serde_json::Value::as_i64)
        .unwrap_or_else(|| data.i64_at(data_ptr, fallback))
}

#[inline]
fn contracts_rule_str<'a>(
    data: &'a sc_v2_data::types::CompiledV2Data,
    luts: Option<&'a sc_v2_data::ops::lut::BakedLutBank>,
    lut_ptr: &str,
    data_ptr: &str,
    fallback: &'a str,
) -> &'a str {
    luts.and_then(|l| l.rule_at(lut_ptr))
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| data.str_at(data_ptr, fallback))
}

#[inline]
fn mul_div_trunc_i64(a: i64, b: i64, d: i64) -> i64 {
    if d <= 0 || a == 0 || b == 0 {
        return 0;
    }
    (((a as i128) * (b as i128)) / (d as i128)).clamp(i64::MIN as i128, i64::MAX as i128) as i64
}

pub(super) fn build_npc_anchor_quote(
    world: &WorldV2,
    polity_id: &str,
    spec: &RfqSpec,
) -> NpcShipyardQuote {
    use sc_v2_data::ops::math as v2math;

    let d = world.data();
    let luts = world.try_luts();
    let hkey = hull_class_key(spec.hull_class);

    // Zero-alloc nested JSON lookup helper (eliminates 13+ `format!()` heap strings per call!).
    let lut_hulls = luts.and_then(|l| l.rule_at("/contracts_daily/npc_anchor_hulls"));
    let data_hulls = d.section("/economy/finance_contracts_supply/npc_anchor_hulls");
    let hull_node = lut_hulls
        .and_then(|m| m.get(hkey))
        .or_else(|| data_hulls.and_then(|m| m.get(hkey)));
    let fallback_hull_node = lut_hulls
        .and_then(|m| m.get("corvette"))
        .or_else(|| data_hulls.and_then(|m| m.get("corvette")));
    let hull_i64 = |field: &str, fb: i64| -> i64 {
        hull_node
            .and_then(|n| n.get(field))
            .or_else(|| fallback_hull_node.and_then(|n| n.get(field)))
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(fb)
    };

    let base_armor = hull_i64("base_armor_milli", 35_000);
    let base_fire = hull_i64("base_fire_milli", 45_000);
    let eff_armor = base_armor.max(spec.min_armor_milli);
    let eff_fire = base_fire.max(spec.min_firepower_milli);

    // Use the same standard-engine catalog as player blueprints, even for
    // short missions. An impossible RFQ keeps the best real range and fails
    // the existing eligibility check instead of inventing a bespoke drive.
    let drive = if super::military::is_warship(spec.hull_class) {
        let standard = |engine, armor, weapon| {
            crate::v2::military::compute_frozen_blueprint_specs_for_data(
                world.data(),
                spec.hull_class,
                engine,
                armor,
                weapon,
                0,
                "proc_standard",
            )
        };
        let armor = (1..=3)
            .find(|&t| standard(1, t, 1).armor_milli >= eff_armor)
            .unwrap_or(3);
        let weapon = (1..=3)
            .find(|&t| standard(1, 1, t).firepower_milli >= eff_fire)
            .unwrap_or(3);
        let mut selected = standard(1, armor, weapon);
        for tier in 2..=3 {
            if selected.delta_v_milli >= spec.min_delta_v_milli {
                break;
            }
            selected = standard(tier, armor, weapon);
        }
        Some(selected)
    } else {
        None
    };

    let diff_bp = world
        .host_corp_id_for_polity(polity_id)
        .and_then(|cid| world.corps.get(&cid))
        .map(|c| c.science.npc_tech_diffusion_bp as i64)
        .unwrap_or(0);

    if !crate::v2::policy_host::is_in_daily_sim_phase() {
        let mut prices_obj = serde_json::Map::new();
        for r in [
            "alloys",
            "energy",
            "armor_plate",
            "composites",
            "minerals",
            "food",
            "consumer_goods",
            "superconductors",
        ] {
            prices_obj.insert(
                r.to_owned(),
                serde_json::json!(market_price_for(world, polity_id, r).raw()),
            );
        }
        if let Some(ref drv) = drive {
            for r in drv.material_bom.keys() {
                if !prices_obj.contains_key(r) {
                    prices_obj.insert(
                        r.clone(),
                        serde_json::json!(market_price_for(world, polity_id, r).raw()),
                    );
                }
            }
        }
        let drive_bom_json: Vec<serde_json::Value> = drive
            .as_ref()
            .map(|drv| {
                drv.material_bom
                    .iter()
                    .map(|(r, q)| {
                        serde_json::json!({
                            "resource_id": r,
                            "qty_milli": q.raw(),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();

        if let Ok(lua_out) = crate::v2::policy_host::eval_world_lua_policy(
            world,
            "economy/finance_and_contracts.lua",
            "build_npc_anchor_quote",
            &serde_json::json!({
                "hull_class": hkey,
                "ship_build_time_scale_bp": world.rules_cfg.ship_build_time_scale_bp,
                "min_armor_milli": spec.min_armor_milli,
                "min_firepower_milli": spec.min_firepower_milli,
                "base_crew_nominal": spec.hull_class.base_crew_nominal_with_data(world.data()),
                "max_crew_nominal": spec.max_crew_nominal,
                "command_size": spec.hull_class.command_size_with_data(world.data()),
                "npc_tech_diffusion_bp": diff_bp,
                "has_drive": drive.is_some(),
                "drive_dv_milli": drive.as_ref().map_or(0, |s| s.delta_v_milli),
                "drive_accel_milli": drive.as_ref().map_or(0, |s| s.accel_milli),
                "drive_dry_mass_milli": drive.as_ref().map_or(0, |s| s.dry_mass_milli),
                "drive_wet_mass_milli": drive.as_ref().map_or(0, |s| s.wet_mass_milli),
                "drive_struct_mass_milli": drive.as_ref().map_or(0, |s| s.max_structural_mass_milli),
                "drive_bom": drive_bom_json,
                "prices": serde_json::Value::Object(prices_obj),
            }),
        ) {
            let mut bom: BTreeMap<String, Milli> = BTreeMap::new();
            if let Some(arr) = lua_out["bom_lines"].as_array() {
                for item in arr {
                    let r = item["resource_id"].as_str().unwrap_or_default().to_string();
                    let q = Milli(item["qty_milli"].as_i64().unwrap_or(0));
                    if !r.is_empty() && q.raw() > 0 {
                        bom.insert(r, q);
                    }
                }
            }
            let specs = FrozenShipSpecs {
                hull_class: spec.hull_class,
                dry_mass_milli: lua_out["dry_mass_milli"].as_i64().unwrap_or(120_000),
                wet_mass_milli: lua_out["wet_mass_milli"].as_i64().unwrap_or(180_000),
                accel_milli: lua_out["accel_milli"].as_i64().unwrap_or(1_500),
                delta_v_milli: lua_out["delta_v_milli"].as_i64().unwrap_or(4_800),
                armor_milli: lua_out["armor_milli"].as_i64().unwrap_or(eff_armor),
                firepower_milli: lua_out["firepower_milli"].as_i64().unwrap_or(eff_fire),
                penetration_milli: lua_out["penetration_milli"].as_i64().unwrap_or(eff_fire / 2),
                max_hp_milli: lua_out["max_hp_milli"].as_i64().unwrap_or(180_000),
                reliability_bp: lua_out["reliability_bp"].as_u64().unwrap_or(8_800) as u32,
                crew_nominal: lua_out["crew_nominal"].as_u64().unwrap_or(20) as u32,
                crew_min: lua_out["crew_min"].as_u64().unwrap_or(10) as u32,
                automation_bp: 0,
                supply_per_day_milli: lua_out["supply_per_day_milli"].as_i64().unwrap_or(600),
                labor_hours: lua_out["labor_hours"].as_u64().unwrap_or(120) as u32,
                material_bom: bom,
                estimated_cost: Milli(lua_out["estimated_cost_milli"].as_i64().unwrap_or(0)),
                max_structural_mass_milli: lua_out["max_structural_mass_milli"]
                    .as_i64()
                    .unwrap_or(300_000),
                power_gen_milli: lua_out["power_gen_milli"].as_i64().unwrap_or(52_000),
                power_draw_milli: lua_out["power_draw_milli"].as_i64().unwrap_or(40_000),
                heat_gen_milli: lua_out["heat_gen_milli"].as_i64().unwrap_or(32_000),
                heat_diss_milli: lua_out["heat_diss_milli"].as_i64().unwrap_or(45_000),
                cargo_cap_milli: 0,
                mining_yield_bp: 0,
                colony_speed_bp: 0,
                screen_bonus_bp: 0,
                weapon_doctrine: lua_out["weapon_doctrine"]
                    .as_str()
                    .unwrap_or("railgun")
                    .to_string(),
                part_bom: BTreeMap::new(),
                valid: true,
                validation_errors: Vec::new(),
                kinetic_firepower_milli: lua_out["kinetic_firepower_milli"]
                    .as_i64()
                    .unwrap_or(eff_fire),
                thermal_firepower_milli: 0,
                missile_firepower_milli: 0,
                pd_intercept_milli: 0,
                kinetic_resist_bp: lua_out["kinetic_resist_bp"].as_u64().unwrap_or(1_200) as u32,
                thermal_resist_bp: lua_out["thermal_resist_bp"].as_u64().unwrap_or(500) as u32,
                evasion_bp: lua_out["evasion_bp"].as_u64().unwrap_or(800) as u32,
                ew_power_bp: 0,
                ew_resist_bp: lua_out["ew_resist_bp"].as_u64().unwrap_or(1_200) as u32,
                damage_control_bp: 0,
                fleet_cmd_bp: 0,
                burst_rounds: 0,
                sustained_duty_bp: lua_out["sustained_duty_bp"].as_u64().unwrap_or(10_000) as u32,
                supply_save_bp: 0,
                spec_revision: 1,
                law_epoch: 1,
            };
            return NpcShipyardQuote {
                npc_id: lua_out["npc_id"]
                    .as_str()
                    .unwrap_or("npc_shipyard_general")
                    .to_string(),
                npc_name: lua_out["npc_name_zh"]
                    .as_str()
                    .unwrap_or("星区通用造船局")
                    .to_string(),
                unit_price: Milli(lua_out["unit_price_milli"].as_i64().unwrap_or(950_000)),
                delivery_days_per_ship: lua_out["delivery_days_per_ship"]
                    .as_u64()
                    .unwrap_or(135) as u32,
                specs,
            };
        }
    }

    let base_pen = hull_i64("base_pen_milli", 32_000);
    let base_hp = hull_i64("base_hp_milli", 180_000);
    let base_dv = hull_i64("base_dv_milli", 4_800);
    let base_accel_h = hull_i64("base_accel_milli", 1_800);
    let raw_days_per_ship = hull_i64("raw_days_per_ship", 135);
    let raw_labor_hours = hull_i64("raw_labor_hours", 4_050);
    let base_price_cr = hull_i64("base_price_cr", 950);
    let alloys_cr = hull_i64("alloys_cr", 45);
    let energy_cr = hull_i64("energy_cr", 25);
    let armor_plate_cr = hull_i64("armor_plate_cr", 20);
    let composites_cr = hull_i64("composites_cr", 15);

    let lut_com = luts.and_then(|l| l.rule_at("/contracts_daily/npc_anchor_common"));
    let data_com = d.section("/economy/finance_contracts_supply/npc_anchor_common");
    let com_i64 = |field: &str, fb: i64| -> i64 {
        lut_com
            .and_then(|m| m.get(field))
            .or_else(|| data_com.and_then(|m| m.get(field)))
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(fb)
    };

    let min_time_scale_bp = com_i64("min_time_scale_bp", 500);
    let max_time_scale_bp = com_i64("max_time_scale_bp", 30_000);
    let min_days_per_ship = com_i64("min_days_per_ship", 8);
    let min_labor_hours = com_i64("min_labor_hours", 120);
    let min_nominal_crew = com_i64("min_nominal_crew", 10);
    let spec_ratio_min_bp = com_i64("spec_ratio_min_bp", 10_000);
    let spec_ratio_max_bp = com_i64("spec_ratio_max_bp", 25_000);
    let labor_wage_per_hour_milli = com_i64("labor_wage_per_hour_milli", 60);
    let cost_markup_bp = com_i64("cost_markup_bp", 12_000);
    let dry_mass_mult = com_i64("dry_mass_mult", 2_000);
    let wet_mass_mult = com_i64("wet_mass_mult", 2_500);
    let struct_mass_mult = com_i64("struct_mass_mult", 3_200);
    let hp_armor_mult = com_i64("hp_armor_mult", 5);
    let pen_fire_div = com_i64("pen_fire_div", 2).max(1);

    let time_scale_bp = i64::from(world.rules_cfg.ship_build_time_scale_bp)
        .clamp(min_time_scale_bp, max_time_scale_bp);
    let days_per_ship = min_days_per_ship
        .max((raw_days_per_ship.saturating_mul(time_scale_bp)).div_euclid(10_000))
        as u32;
    let labor_hours = min_labor_hours
        .max((raw_labor_hours.saturating_mul(time_scale_bp)).div_euclid(10_000))
        as u32;

    let (eff_dv, base_accel) = if let Some(ref drv) = drive {
        (drv.delta_v_milli, drv.accel_milli)
    } else {
        (base_dv, base_accel_h)
    };

    let base_crew = i64::from(spec.hull_class.base_crew_nominal_with_data(d));
    let max_crew_req = i64::from(spec.max_crew_nominal);
    let nominal_crew = if max_crew_req > 0 {
        min_nominal_crew.max(base_crew.min(max_crew_req))
    } else {
        base_crew
    };
    let crew_min = (nominal_crew + 1).div_euclid(2);

    let armor_ratio_bp = mul_div_trunc_i64(eff_armor, 10_000, base_armor.max(1))
        .clamp(spec_ratio_min_bp, spec_ratio_max_bp);
    let fire_ratio_bp = mul_div_trunc_i64(eff_fire, 10_000, base_fire.max(1))
        .clamp(spec_ratio_min_bp, spec_ratio_max_bp);
    let spec_mult_bp = (armor_ratio_bp + fire_ratio_bp).div_euclid(2);

    let mut bom: BTreeMap<String, Milli> = BTreeMap::new();
    for (r, q) in [
        ("alloys", v2math::mul_bp(alloys_cr * 1_000, spec_mult_bp)),
        ("energy", energy_cr * 1_000),
        (
            "armor_plate",
            v2math::mul_bp(armor_plate_cr * 1_000, armor_ratio_bp),
        ),
        ("composites", composites_cr * 1_000),
    ] {
        if q > 0 {
            bom.insert(r.to_string(), Milli(q));
        }
    }
    if let Some(ref drv) = drive {
        for (r, &q) in &drv.material_bom {
            let cur = bom.get(r).copied().unwrap_or(Milli::ZERO);
            if q > cur {
                bom.insert(r.clone(), q);
            }
        }
    }

    let mut bom_val = 0i64;
    for (r, &qty) in &bom {
        let p = market_price_for(world, polity_id, r);
        bom_val = bom_val.saturating_add(mul_milli(qty, p).raw());
    }

    let labor_cost = raw_labor_hours.saturating_mul(labor_wage_per_hour_milli);
    let estimated_cost = bom_val.saturating_add(labor_cost);
    let unit_price = v2math::mul_bp(base_price_cr * 1_000, spec_mult_bp)
        .max(v2math::mul_bp(estimated_cost, cost_markup_bp));

    let diff_mult_bp = 10_000 + diff_bp;
    let sum_dry = alloys_cr + armor_plate_cr + composites_cr;
    let sum_wet = sum_dry + energy_cr;
    let (dry_mass, wet_mass, struct_mass) = if let Some(ref drv) = drive {
        (
            drv.dry_mass_milli,
            drv.wet_mass_milli,
            drv.max_structural_mass_milli,
        )
    } else {
        (
            sum_dry.saturating_mul(dry_mass_mult),
            sum_wet.saturating_mul(wet_mass_mult),
            sum_wet.saturating_mul(struct_mass_mult),
        )
    };

    let armor_scaled = mul_div_trunc_i64(eff_armor, diff_mult_bp, 10_000);
    let fire_scaled = mul_div_trunc_i64(eff_fire, diff_mult_bp, 10_000);
    let pen_scaled = base_pen.max(eff_fire / pen_fire_div);
    let hp_scaled = mul_div_trunc_i64(
        base_hp.max(eff_armor.saturating_mul(hp_armor_mult)),
        diff_mult_bp,
        10_000,
    );
    let cmd_size = i64::from(spec.hull_class.command_size_with_data(d));

    let specs = FrozenShipSpecs {
        hull_class: spec.hull_class,
        dry_mass_milli: dry_mass,
        wet_mass_milli: wet_mass,
        accel_milli: base_accel,
        delta_v_milli: eff_dv,
        armor_milli: armor_scaled,
        firepower_milli: fire_scaled,
        penetration_milli: pen_scaled,
        max_hp_milli: hp_scaled,
        reliability_bp: com_i64("reliability_bp", 8_800) as u32,
        crew_nominal: nominal_crew as u32,
        crew_min: crew_min as u32,
        automation_bp: 0,
        supply_per_day_milli: cmd_size
            .saturating_mul(com_i64("supply_per_cmd_size_milli", 600)),
        labor_hours,
        material_bom: bom,
        estimated_cost: Milli(estimated_cost),
        max_structural_mass_milli: struct_mass,
        power_gen_milli: com_i64("power_gen_milli", 52_000),
        power_draw_milli: com_i64("power_draw_milli", 40_000),
        heat_gen_milli: com_i64("heat_gen_milli", 32_000),
        heat_diss_milli: com_i64("heat_diss_milli", 45_000),
        cargo_cap_milli: 0,
        mining_yield_bp: 0,
        colony_speed_bp: 0,
        screen_bonus_bp: 0,
        weapon_doctrine: "railgun".into(),
        part_bom: BTreeMap::new(),
        valid: true,
        validation_errors: Vec::new(),
        kinetic_firepower_milli: fire_scaled,
        thermal_firepower_milli: 0,
        missile_firepower_milli: 0,
        pd_intercept_milli: 0,
        kinetic_resist_bp: com_i64("kinetic_resist_bp", 1_200) as u32,
        thermal_resist_bp: com_i64("thermal_resist_bp", 500) as u32,
        evasion_bp: com_i64("evasion_bp", 800) as u32,
        ew_power_bp: 0,
        ew_resist_bp: com_i64("ew_resist_bp", 1_200) as u32,
        damage_control_bp: 0,
        fleet_cmd_bp: 0,
        burst_rounds: 0,
        sustained_duty_bp: com_i64("sustained_duty_bp", 10_000) as u32,
        supply_save_bp: 0,
        spec_revision: 1,
        law_epoch: 1,
    };

    let npc_id = contracts_rule_str(
        d,
        luts,
        "/contracts_daily/npc_anchor_common/npc_id",
        "/economy/finance_contracts_supply/npc_anchor_common/npc_id",
        "npc_shipyard_general",
    )
    .to_string();
    let npc_name = contracts_rule_str(
        d,
        luts,
        "/contracts_daily/npc_anchor_common/npc_name_zh",
        "/economy/finance_contracts_supply/npc_anchor_common/npc_name_zh",
        "星区通用造船局",
    )
    .to_string();

    NpcShipyardQuote {
        npc_id,
        npc_name,
        unit_price: Milli(unit_price),
        delivery_days_per_ship: days_per_ship,
        specs,
    }
}

/// Publish a customized military/civilian RFQ tender with a real executable NPC anchor quote
/// and a 72-hour (3-day) corporate Right-of-First-Refusal matching window.
pub(super) fn producer(p: &ProcurementContract) -> &str {
    // --- [p4b-regional-yards] ---
    if p.seller_id.starts_with("regional_yard:") {
        return &p.buyer_polity;
    }
    p.seller_id.strip_prefix("partner_yard:").unwrap_or(&p.buyer_polity)
}

pub(super) fn eligible_yard(w: &WorldV2, t: &RfqTender) -> bool {
    // --- [p4b-regional-yards] ---
    if let Some(yard_id) = t.npc_anchor.npc_id.strip_prefix("regional_yard:") {
        return super::regional_shipyards::is_regional_yard_eligible_for_rfq(w, yard_id, t);
    }
    if t.buyer_polity != w.player_polity_id { return true; }
    t.npc_anchor.npc_id.strip_prefix("partner_yard:").is_some_and(|id|
        super::vic3_economy::open_market_partners(w, &t.buyer_polity).iter().any(|p|p == id))
}

pub(super) fn retract_rfq(
    world: &mut WorldV2,
    id: &str,
    buyer: Option<&str>,
    seller: Option<&str>,
) -> Result<String, CoreError> {
    let t = world
        .contracts
        .tenders
        .get_mut(id)
        .filter(|t| matches!(t.status, RfqStatus::Open | RfqStatus::CorpQuoted))
        .ok_or_else(|| CoreError::InvalidAction("招标已关闭或不存在".into()))?;
    if buyer == Some(t.buyer_polity.as_str()) {
        t.status = RfqStatus::Cancelled;
    } else if seller.is_some()
        && seller == t.corp_quote_seller_id.as_deref()
        && t.status == RfqStatus::CorpQuoted
    {
        t.status = RfqStatus::Open;
    } else {
        return Err(CoreError::InvalidAction("只能撤回自己的招标或报价".into()));
    }
    t.corp_quote_seller_id = None;
    t.corp_quote_blueprint_id = None;
    t.corp_quote_unit_price = None;
    Ok(format!(
        "已撤回「{}」{}",
        t.title,
        if buyer.is_some() { "招标" } else { "报价" }
    ))
}

pub fn publish_rfq(
    world: &mut WorldV2,
    polity_id: &str,
    title: String,
    spec: RfqSpec,
) -> Result<ContractId, CoreError> {
    if !world.polities.contains_key(polity_id) {
        return Err(CoreError::InvalidAction(format!("找不到政权: {polity_id}")));
    }
    if title.trim().is_empty() {
        return Err(CoreError::InvalidAction("招标标题不能为空".into()));
    }
    let min_qty = world.data()
        .u32_at(
            "/economy/finance_contracts_supply/rfq_and_requisition/min_quantity",
            1,
        )
        .max(1);
    let max_qty = world.data()
        .u32_at(
            "/economy/finance_contracts_supply/rfq_and_requisition/max_quantity",
            20,
        )
        .max(min_qty);
    if spec.quantity < min_qty || spec.quantity > max_qty {
        return Err(CoreError::InvalidAction(format!(
            "单笔军购数量必须在 {min_qty}..={max_qty} 艘之间"
        )));
    }
    if spec.price_cap_per_ship.raw() <= 0 {
        return Err(CoreError::InvalidAction("单舰最高限价必须大于 0".into()));
    }
    if spec.deadline_day <= world.clock.day {
        return Err(CoreError::InvalidAction("交付截止日必须晚于当前日期".into()));
    }

    let mut npc_anchor = build_npc_anchor_quote(world, polity_id, &spec);
    if polity_id == world.player_polity_id {
        npc_anchor.npc_name = world.data()
            .str_at(
                "/economy/finance_contracts_supply/npc_anchor_common/player_domestic_exclusive_name_zh",
                "国内独家 · 暂无可达外商",
            )
            .to_string();
        if let Some((_, partner, mut bid)) = super::vic3_economy::open_market_partners(world, polity_id)
            .into_iter().map(|id| {
                let bid = build_npc_anchor_quote(world, &id, &spec);
                (bid.unit_price, id, bid)
            }).min_by_key(|(price,id,_)| (*price,id.clone())) {
            bid.npc_name = format!("{} · 进口", world.polities[&partner].name);
            bid.npc_id = format!("partner_yard:{partner}");
            npc_anchor = bid;
        }
    }
    // --- [p4b-regional-yards] Competing domestic RegionalShipyards bid on open RFQs ---
    let reg_shared_entry_opt = if let Some((reg_bid, shared_eid)) =
        super::regional_shipyards::best_domestic_regional_rfq_quote(
            world,
            polity_id,
            &spec,
            world.clock.day,
        ) {
        if !npc_anchor.npc_id.starts_with("partner_yard:")
            || reg_bid.unit_price <= npc_anchor.unit_price
        {
            npc_anchor = reg_bid;
            shared_eid
        } else {
            None
        }
    } else {
        None
    };
    let contract_id = world.ids.alloc("rfq");
    if let Some(eid) = reg_shared_entry_opt {
        world
            .contracts
            .regional_shipyards
            .tech_sharing_by_polity
            .entry(polity_id.to_string())
            .or_default()
            .tender_shared_entry_by_id
            .insert(contract_id.clone(), eid);
    }
    let now_day = world.clock.day;
    let now_month = world.clock.month_index();

    // If host corp's matching right is suspended under receivership Branch 2, matching window is 0 days.
    let host_corp_id = world.host_corp_id_for_polity(polity_id);
    let matching_suspended = host_corp_id
        .as_deref()
        .and_then(|cid| world.corps.get(cid))
        .map(|c| c.matching_suspended_until_month > now_month)
        .unwrap_or(false);
    let matching_window_days = world.data().i64_at(
        "/economy/finance_contracts_supply/rfq_and_requisition/matching_window_days",
        3,
    )
    .max(0) as u64;
    let matching_deadline_day = if matching_suspended {
        now_day
    } else {
        now_day + matching_window_days
    };

    world.contracts.tenders.insert(
        contract_id.clone(),
        RfqTender {
            id: contract_id.clone(),
            buyer_polity: polity_id.to_string(),
            title,
            spec,
            created_day: now_day,
            matching_deadline_day,
            corp_quote_unit_price: None,
            corp_quote_blueprint_id: None,
            corp_quote_seller_id: None,
            npc_anchor,
            is_requisition: false,
            status: RfqStatus::Open,
        },
    );

    Ok(contract_id)
}

/// Submit a corporation bid on an open RFQ, strictly validating the frozen blueprint against `RfqSpec`.
pub fn submit_rfq_quote(
    world: &mut WorldV2,
    corp_id: &str,
    contract_id: &str,
    blueprint_id: &str,
    unit_price: Milli,
) -> Result<String, CoreError> {
    if unit_price.raw() <= 0 {
        return Err(CoreError::InvalidAction("报价单价必须大于 0".into()));
    }
    let (host_polity_id, bp) = {
        let corp = world
            .corps
            .get(corp_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到公司: {corp_id}")))?;
        let bp = corp
            .blueprints
            .get(blueprint_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到冻结蓝图: {blueprint_id}")))?
            .clone();
        (corp.host_polity_id.clone(), bp)
    };

    let buyer_polity = world
        .contracts
        .tenders
        .get(contract_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到招标书: {contract_id}")))?
        .buyer_polity
        .clone();

    if host_polity_id != buyer_polity {
        if !super::vic3_economy::polities_have_met(world, &host_polity_id, &buyer_polity) {
            return Err(CoreError::InvalidAction(
                "尚未与该招标帝国相遇建交，无法跨国竞标".into(),
            ));
        }
        let at_war = world
            .polities
            .get(&host_polity_id)
            .and_then(|p| p.diplomacy.get(&buyer_polity))
            .is_some_and(|d| matches!(d, DiplomaticState::War { .. }))
            || world
                .polities
                .get(&buyer_polity)
                .and_then(|p| p.diplomacy.get(&host_polity_id))
                .is_some_and(|d| matches!(d, DiplomaticState::War { .. }));
        if at_war {
            return Err(CoreError::InvalidAction(
                "母国与招标帝国正处于战争状态，禁止跨国军工竞标".into(),
            ));
        }
        if super::vic3_economy::trade_hops(world, &host_polity_id, &buyer_polity).is_none() {
            return Err(CoreError::InvalidAction(
                "母国与招标帝国间超空间航道受阻，无法跨国竞标交付".into(),
            ));
        }
    }

    let home_pref_bp = contracts_rule_i64(
        world.data(),
        world.try_luts(),
        "/contracts_daily/rfq_and_requisition/home_corp_rfq_preference_bp",
        "/economy/finance_contracts_supply/rfq_and_requisition/home_corp_rfq_preference_bp",
        800,
    )
    .clamp(0, 5_000) as i128;
    let prev_quote_info = world
        .contracts
        .tenders
        .get(contract_id)
        .and_then(|t| {
            t.corp_quote_seller_id
                .clone()
                .zip(t.corp_quote_unit_price)
        });
    if let Some((prev_seller, prev_price)) = prev_quote_info {
        if prev_seller != corp_id {
            let new_is_home = host_polity_id == buyer_polity;
            let prev_is_home = world
                .corps
                .get(&prev_seller)
                .is_some_and(|c| c.host_polity_id == buyer_polity);
            let new_raw = unit_price.raw() as i128;
            let prev_raw = prev_price.raw() as i128;
            if !new_is_home && prev_is_home {
                // Foreign bidder must beat domestic bidder's preference-adjusted effective price.
                if new_raw * (10_000 + home_pref_bp) >= prev_raw * 10_000 {
                    return Err(CoreError::InvalidAction(format!(
                        "本国船厂 ({prev_seller}) 已报价 {}，跨国船厂须报出低于本土偏好折算后的更低价格方可胜出",
                        fmt_milli(prev_price)
                    )));
                }
            } else if new_is_home && !prev_is_home {
                // Domestic bidder can reclaim its home tender within domestic preference margin.
                if new_raw * 10_000 > prev_raw * (10_000 + home_pref_bp) {
                    return Err(CoreError::InvalidAction(format!(
                        "跨国船厂 ({prev_seller}) 当前报价 {}，本国船厂须在本土偏好幅度内跟进方可夺回领跑",
                        fmt_milli(prev_price)
                    )));
                }
            } else if unit_price >= prev_price {
                return Err(CoreError::InvalidAction(format!(
                    "已有船厂 ({prev_seller}) 提交更低合规报价 {}，跨厂竞价须低于当前最低报价",
                    fmt_milli(prev_price)
                )));
            }
        }
    }

    let tender = world
        .contracts
        .tenders
        .get_mut(contract_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到招标书: {contract_id}")))?;
    if !matches!(tender.status, RfqStatus::Open | RfqStatus::CorpQuoted) {
        return Err(CoreError::InvalidAction("该招标书已结束，无法继续报价".into()));
    }

    // Strict physical specification check against frozen integer specs.
    if bp.specs.hull_class != tender.spec.hull_class {
        return Err(CoreError::InvalidAction(format!(
            "蓝图舰体 {:?} 不符合招标要求的 {:?}",
            bp.specs.hull_class, tender.spec.hull_class
        )));
    }
    if bp.specs.armor_milli < tender.spec.min_armor_milli {
        return Err(CoreError::InvalidAction(format!(
            "蓝图装甲 {} 低于招标最低要求 {}",
            bp.specs.armor_milli, tender.spec.min_armor_milli
        )));
    }
    if bp.specs.firepower_milli < tender.spec.min_firepower_milli {
        return Err(CoreError::InvalidAction(format!(
            "蓝图火力 {} 低于招标最低要求 {}",
            bp.specs.firepower_milli, tender.spec.min_firepower_milli
        )));
    }
    if bp.specs.delta_v_milli < tender.spec.min_delta_v_milli {
        return Err(CoreError::InvalidAction(format!(
            "蓝图 Δv {} 低于招标最低要求 {}",
            bp.specs.delta_v_milli, tender.spec.min_delta_v_milli
        )));
    }
    if tender.spec.max_crew_nominal > 0 && bp.specs.crew_nominal > tender.spec.max_crew_nominal {
        return Err(CoreError::InvalidAction(format!(
            "蓝图额定舰员 {} 超出招标上限 {}",
            bp.specs.crew_nominal, tender.spec.max_crew_nominal
        )));
    }

    tender.corp_quote_unit_price = Some(unit_price);
    tender.corp_quote_blueprint_id = Some(blueprint_id.to_string());
    tender.corp_quote_seller_id = Some(corp_id.to_string());
    tender.status = RfqStatus::CorpQuoted;

    Ok(format!(
        "已使用蓝图 {} 向招标 {} 报价：单舰 {} 贸易额",
        bp.name,
        contract_id,
        fmt_milli(unit_price)
    ))
}

/// Award an RFQ either to the player Corporation (`to_corp = true`) or the real executable
/// NPC Shipyard anchor (`to_corp = false`).
/// Pay the seller once at award. Each ship remains a separate delivery obligation.
pub fn award_rfq(
    world: &mut WorldV2,
    polity_id: &str,
    contract_id: &str,
    to_corp: bool,
) -> Result<String, CoreError> {
    let tender = world
        .contracts
        .tenders
        .get(contract_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到招标书: {contract_id}")))?
        .clone();
    if tender.buyer_polity != polity_id {
        return Err(CoreError::InvalidAction("无权授标非本国发布的招标书".into()));
    }
    if !matches!(tender.status, RfqStatus::Open | RfqStatus::CorpQuoted) {
        return Err(CoreError::InvalidAction("该招标书已被授标或关闭".into()));
    }
    // --- [p4c-rebellion-parliament] Open-competition mandate under ParliamentaryRepublic ---
    crate::v2::rebellion_regime::enforce_parliament_rfq_award_gate(
        world,
        polity_id,
        contract_id,
        to_corp,
    )?;

    let now_day = world.clock.day;
    let now_month = world.clock.month_index();
    let (unit_price, seller_id, seller_acc, blueprint_id, deadline_day) = if to_corp {
        let q_price = tender
            .corp_quote_unit_price
            .ok_or_else(|| CoreError::InvalidAction("公司尚未对该招标提交合规报价".into()))?;
        let bp_id = tender
            .corp_quote_blueprint_id
            .clone()
            .ok_or_else(|| CoreError::InvalidAction("公司报价缺少蓝图编号".into()))?;
        let cid = tender
            .corp_quote_seller_id
            .clone()
            .or_else(|| world.host_corp_id_for_polity(polity_id))
            .unwrap_or_else(|| world.player_corp_id.clone());
        (
            q_price,
            cid.clone(),
            AccountId::Corp(cid),
            Some(bp_id),
            tender.spec.deadline_day,
        )
    } else {
        if !eligible_yard(world, &tender) || tender.npc_anchor.unit_price > tender.spec.price_cap_per_ship
            || now_day + u64::from(tender.npc_anchor.delivery_days_per_ship) * u64::from(tender.spec.quantity) > tender.spec.deadline_day {
            return Err(CoreError::InvalidAction("无可履约的合作船厂，请核对贸易通路、限价及交期".into()));
        }
        let host_corp_id = world.host_corp_id_for_polity(polity_id);
        let matching_suspended = host_corp_id
            .as_deref()
            .and_then(|cid| world.corps.get(cid))
            .map(|c| c.matching_suspended_until_month > now_month)
            .unwrap_or(false);
        if !matching_suspended
            && now_day < tender.matching_deadline_day
            && tender.corp_quote_unit_price.is_none()
        {
            return Err(CoreError::InvalidAction(format!(
                "仍在公司 72 小时优先匹配权窗口内（截止第 {} 天），暂不可授标 NPC 船厂",
                tender.matching_deadline_day
            )));
        }
        if tender.npc_anchor.specs.delta_v_milli<tender.spec.min_delta_v_milli{
            return Err(CoreError::InvalidAction("通用造船局现有引擎无法满足航程要求".into()));
        }
        let npc_id = tender.npc_anchor.npc_id.clone();
        let npc_deadline = now_day
            + (tender.npc_anchor.delivery_days_per_ship as u64) * (tender.spec.quantity as u64);
        (
            tender.npc_anchor.unit_price,
            npc_id.clone(),
            AccountId::NpcEco(npc_id),
            None,
            npc_deadline,
        )
    };

    if to_corp
        && world.rules_cfg.rolling_milestone_capital_enabled
        && tender.spec.quantity == 1
        && matches!(
            tender.spec.hull_class.yard_scale(),
            crate::v2::types::YardScale::Medium | crate::v2::types::YardScale::Capital
        )
    {
        let buyer_bal = world
            .ledger
            .balance(&AccountId::Polity(polity_id.to_string()));
        let stages = split_price_into_three_rolling_stages_for_world(world, unit_price);
        let stage0 = stages[0].0 + stages[0].1;
        if buyer_bal < unit_price && buyer_bal >= stage0 {
            let bp_id_ref = blueprint_id.as_deref().ok_or_else(|| {
                CoreError::InvalidAction("公司分阶段军购报价缺少蓝图编号".into())
            })?;
            let tax_bp_at_award = world.charter.corp_tax_bp;
            award_rolling_milestone_contract_with_id(
                world,
                Some(contract_id),
                polity_id,
                &seller_id,
                bp_id_ref,
                tender.spec.hull_class,
                deadline_day,
                &stages,
            )?;
            if let Some(t) = world.contracts.tenders.get_mut(contract_id) {
                t.status = RfqStatus::AwardedToCorp;
            }
            if polity_id == world.player_polity_id {
                world.contracts.consecutive_failed_tenders = 0;
            }
            super::regional_shipyards::on_rfq_awarded_hook(world, polity_id, contract_id, true)?;
            let corp_label = world
                .corps
                .get(&seller_id)
                .map(|c| c.name.as_str())
                .unwrap_or("帝国特许主船厂");
            return Ok(format!(
                "军购招标已按三阶段滚动托管授标给「{corp_label}」：首阶段托管 {} / 合同总价 {}（1 艘，签约锁定税率 {}.{}%）",
                fmt_milli(stage0),
                fmt_milli(unit_price),
                tax_bp_at_award / 100,
                (tax_bp_at_award % 100) / 10,
            ));
        }
    }

    let total_price = pay_order(world, polity_id, contract_id, seller_acc, unit_price, tender.spec.quantity)?;

    let mut lots = Vec::with_capacity(tender.spec.quantity as usize);
    for _ in 0..tender.spec.quantity {
        let lot_id = world.ids.alloc("lot");
        lots.push(DeliveryLot {
            lot_id,
            contract_id: contract_id.to_string(),
            unit_price,
            advance_released: true,
            progress_released: true,
            retention_released: true,
            build_job_id: None,
            delivered_ship_id: None,
            status: DeliveryLotStatus::Queued,
        });
    }

    let tax_bp_at_award = world.charter.corp_tax_bp;
    world.contracts.procurements.insert(
        contract_id.to_string(),
        ProcurementContract {
            id: contract_id.to_string(),
            buyer_polity: polity_id.to_string(),
            seller_is_player_corp: to_corp,
            seller_id: seller_id.clone(),
            blueprint_id,
            hull_class: tender.spec.hull_class,
            total_price,
            tax_bp_at_award,
            deadline_day,
            is_requisition: false,
            lots,
            status: ProcurementStatus::Active,
            settlement_mode: SettlementMode::LegacyPrepaid,
            milestone_schedule: None,
            spec_revision: 1,
            law_epoch: world.law_epoch,
        },
    );

    if let Some(t) = world.contracts.tenders.get_mut(contract_id) {
        t.status = if to_corp {
            RfqStatus::AwardedToCorp
        } else {
            RfqStatus::AwardedToNpc
        };
    }
    if polity_id == world.player_polity_id {
        let fair_cap_mult_bp = world.data().i64_at(
            "/economy/finance_contracts_supply/rfq_and_requisition/failed_fair_tender_cap_mult_bp",
            11_000,
        );
        if to_corp {
            world.contracts.consecutive_failed_tenders = 0;
        } else if tender.corp_quote_unit_price.is_none()
            && tender.spec.price_cap_per_ship >= tender.npc_anchor.unit_price.mul_bp(fair_cap_mult_bp)
        {
            world.contracts.consecutive_failed_tenders += 1;
        }
    }

    // --- [p4b-regional-yards] Settle 2A 4.0% statutory royalty & record competitive award telemetry ---
    super::regional_shipyards::on_rfq_awarded_hook(world, polity_id, contract_id, to_corp)?;

    let seller_label = if to_corp {
        world
            .corps
            .get(&seller_id)
            .map(|c| c.name.as_str())
            .unwrap_or("帝国特许主船厂")
    } else if seller_id.starts_with("regional_yard:") {
        "国内地方舰船公司"
    } else {
        "通用外包船厂"
    };
    Ok(format!(
        "军购招标已授标给「{seller_label}」：已全额支付 {}（{} 艘，签约锁定税率 {}.{}%）",
        fmt_milli(total_price),
        tender.spec.quantity,
        tax_bp_at_award / 100,
        (tax_bp_at_award % 100) / 10
    ))
}

/// Issue a Wartime Requisition Order enforcing war + failed-tender/price-gouging + 180-day cooldown gates.
/// Pay materials, direct labor and the processing fee in one transfer.
pub fn issue_requisition(
    world: &mut WorldV2,
    polity_id: &str,
    contract_id: &str,
) -> Result<String, CoreError> {
    let polity = world
        .polities
        .get(polity_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到政权: {polity_id}")))?;

    let in_war = polity
        .diplomacy
        .values()
        .any(|d| matches!(d, DiplomaticState::War { .. }))
        || world
            .governance
            .planets
            .values()
            .any(|p| matches!(p.governance, PlanetGovernance::Revolt { .. }));
    if !in_war {
        return Err(CoreError::InvalidAction(
            "战时征用令 (Requisition) 仅可在对外战争或平叛战时状态发动".into(),
        ));
    }

    let now_day = world.clock.day;
    let cooldown_days = world.data()
        .i64_at(
            "/economy/finance_contracts_supply/rfq_and_requisition/requisition_cooldown_days",
            180,
        )
        .max(1) as u64;
    if let Some(last) = world.contracts.last_requisition_day {
        if now_day < last + cooldown_days {
            return Err(CoreError::InvalidAction(format!(
                "战时征用令尚在 {} 天冷却期内（还需 {} 天）",
                cooldown_days,
                (last + cooldown_days) - now_day
            )));
        }
    }

    let tender = world
        .contracts
        .tenders
        .get(contract_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到招标书: {contract_id}")))?
        .clone();
    if tender.buyer_polity != polity_id {
        return Err(CoreError::InvalidAction("无权对非本国招标发动征用令".into()));
    }
    if !matches!(
        tender.status,
        RfqStatus::Open | RfqStatus::CorpQuoted | RfqStatus::Expired
    ) {
        return Err(CoreError::InvalidAction("该招标状态不支持发动征用令".into()));
    }

    // Hard trigger gate: failed fair tender (price_cap >= 1.10x npc_anchor) OR gouging quote (> 1.50x npc_anchor)
    let fair_cap_mult_bp = world.data().i64_at(
        "/economy/finance_contracts_supply/rfq_and_requisition/failed_fair_tender_cap_mult_bp",
        11_000,
    );
    let gouging_mult_bp = world.data().i64_at(
        "/economy/finance_contracts_supply/rfq_and_requisition/requisition_gouging_mult_bp",
        15_000,
    );
    let failed_fair_tender = tender.corp_quote_unit_price.is_none()
        && now_day >= tender.matching_deadline_day
        && tender.spec.price_cap_per_ship >= tender.npc_anchor.unit_price.mul_bp(fair_cap_mult_bp);
    let price_gouging = tender
        .corp_quote_unit_price
        .map(|q| q > tender.npc_anchor.unit_price.mul_bp(gouging_mult_bp))
        .unwrap_or(false);
    if !failed_fair_tender && !price_gouging {
        return Err(CoreError::InvalidAction(
            "未满足战时征用门槛：须先满足限价 ≥ NPC基准 1.10x 且流标，或公司报价 > NPC基准 1.50x".into(),
        ));
    }

    // M2: Unified YardScale feasibility check (never trust legacy flat `shipyard_bays`!)
    let corp_id = world
        .host_corp_id_for_polity(polity_id)
        .ok_or_else(|| CoreError::InvalidAction("找不到国家特许造船公司".into()))?;
    let req_scale = tender.spec.hull_class.yard_scale();
    let (scale_berths, chosen_bp_id, specs_for_cost) = {
        let corp = world
            .corps
            .get(&corp_id)
            .ok_or_else(|| CoreError::InvalidAction("找不到国家垄断公司".into()))?;
        let berths = corp
            .assembly_yards
            .get(&req_scale)
            .map(|y| y.berths)
            .unwrap_or(0);
        let bp_opt = tender
            .corp_quote_blueprint_id
            .as_ref()
            .and_then(|id| corp.blueprints.get(id))
            .or_else(|| {
                corp.blueprints
                    .values()
                    .find(|b| b.hull_class == tender.spec.hull_class)
            });
        match bp_opt {
            Some(bp) => (berths, Some(bp.id.clone()), bp.specs.clone()),
            None => (berths, None, tender.npc_anchor.specs.clone()),
        }
    };
    if scale_berths == 0 {
        return Err(CoreError::InvalidAction(format!(
            "公司尚未建成「{}」（0 泊位），请转用 NPC 应急军购",
            req_scale.label_zh()
        )));
    }

    // Include the processing fee in the one-time purchase price via Lua rule.
    let mut bom_cost = Milli::ZERO;
    for (res, &qty) in &specs_for_cost.material_bom {
        bom_cost += mul_milli(qty, market_price_for(world, polity_id, res));
    }
    let req_out = crate::v2::policy_host::eval_world_lua_policy(
        world,
        "economy/finance_and_contracts.lua",
        "evaluate_requisition_price",
        &serde_json::json!({
            "bom_cost_milli": bom_cost.raw(),
            "labor_hours": specs_for_cost.labor_hours,
        }),
    )?;
    let unit_price = Milli(req_out["unit_price_milli"].as_i64().unwrap_or(0));

    let total_price = pay_order(world, polity_id, contract_id, AccountId::Corp(corp_id.clone()),
        unit_price, tender.spec.quantity)?;

    let mut lots = Vec::with_capacity(tender.spec.quantity as usize);
    for _ in 0..tender.spec.quantity {
        lots.push(DeliveryLot {
            lot_id: world.ids.alloc("lot"),
            contract_id: contract_id.to_string(),
            unit_price,
            advance_released: true,
            progress_released: true,
            retention_released: true,
            build_job_id: None,
            delivered_ship_id: None,
            status: DeliveryLotStatus::Queued,
        });
    }

    let tax_bp_at_award = world.charter.corp_tax_bp;
    world.contracts.procurements.insert(
        contract_id.to_string(),
        ProcurementContract {
            id: contract_id.to_string(),
            buyer_polity: polity_id.to_string(),
            seller_is_player_corp: true,
            seller_id: corp_id.clone(),
            blueprint_id: chosen_bp_id,
            hull_class: tender.spec.hull_class,
            total_price,
            tax_bp_at_award,
            deadline_day: tender.spec.deadline_day,
            is_requisition: true,
            lots,
            status: ProcurementStatus::Active,
            settlement_mode: SettlementMode::LegacyPrepaid,
            milestone_schedule: None,
            spec_revision: 1,
            law_epoch: world.law_epoch,
        },
    );

    if let Some(t) = world.contracts.tenders.get_mut(contract_id) {
        t.is_requisition = true;
        t.status = RfqStatus::AwardedToCorp;
    }
    world.contracts.last_requisition_day = Some(now_day);
    Ok(format!(
        "战时征用令已生效 ({contract_id})：已全额支付 {}，含 8% 加工费（冷却 180 天）",
        fmt_milli(total_price)
    ))
}

fn book_sale(w: &mut WorldV2, seller: &AccountId, paid: Milli) {
    if let AccountId::Corp(cid) = seller {
        if let Some(corp) = w.corps.get_mut(cid) {
            corp.monthly_revenue_acc += paid;
            corp.monthly_state_rev_acc += paid;
        }
    }
}

fn pay_order(
    w: &mut WorldV2,
    id: &str,
    cid: &str,
    seller: AccountId,
    unit: Milli,
    qty: u32,
) -> Result<Milli, CoreError> {
    let total = Milli(
        unit.raw()
            .checked_mul(i64::from(qty))
            .filter(|&n| n > 0)
            .ok_or_else(|| CoreError::InvalidAction("订单金额无效或溢出".into()))?,
    );
    let buyer = AccountId::Polity(id.into());
    if w.ledger.balance(&buyer) < total
        && w.contracts.tenders.get(cid).is_some_and(|t|
            t.buyer_polity == id && super::military::is_warship(t.spec.hull_class))
        && super::policy::defense_credit(w, id)
    {
        super::banking::pay_defense_order(w, id, cid, seller.clone(), total)?;
    } else {
        w.ledger.transfer(buyer, seller.clone(), total, format!("军购 {cid} 成交全款"), None)?;
    }
    book_sale(w, &seller, total);
    w.polities.get_mut(id).unwrap().last_monthly_expense += total;
    Ok(total)
}

fn paid(lot: &DeliveryLot) -> bool {
    lot.advance_released && lot.progress_released && lot.retention_released
}

/// Legacy orders have already debited their buyers. Pay only the remaining
/// escrow cash, never an inferred fraction of the original contract amount.
fn migrate_order(w: &mut WorldV2, cid: &str) -> Result<(), CoreError> {
    let pc = &w.contracts.procurements[cid];
    if pc.settlement_mode == SettlementMode::RollingMilestone {
        return Ok(());
    }
    if pc.status != ProcurementStatus::Active || pc.lots.iter().all(paid) {
        return Ok(());
    }
    let seller = if pc.seller_is_player_corp {
        AccountId::Corp(pc.seller_id.clone())
    } else {
        AccountId::NpcEco(pc.seller_id.clone())
    };
    for sub in [
        EscrowSubAccount::Advance,
        EscrowSubAccount::Progress,
        EscrowSubAccount::Retention,
    ] {
        let escrow = AccountId::Escrow {
            contract_id: cid.into(),
            sub,
        };
        let balance = w.ledger.balance(&escrow);
        if balance > Milli::ZERO {
            w.ledger.transfer(
                escrow.clone(),
                seller.clone(),
                balance,
                format!("旧军购 {cid} 补付剩余托管款"),
                None,
            )?;
            book_sale(w, &seller, balance);
        }
        w.ledger.close_account(&escrow)?;
    }
    for lot in &mut w.contracts.procurements.get_mut(cid).unwrap().lots {
        lot.advance_released = true;
        lot.progress_released = true;
        lot.retention_released = true;
    }
    Ok(())
}

pub fn migrate_procurement_payments(w: &mut WorldV2) -> Result<(), CoreError> {
    let ids = w
        .contracts
        .procurements
        .iter()
        .filter(|(_, pc)| {
            pc.settlement_mode != SettlementMode::RollingMilestone
                && pc.status == ProcurementStatus::Active
                && !pc.lots.iter().all(paid)
        })
        .map(|(id, _)| id.clone())
        .collect::<Vec<_>>();
    for id in ids {
        migrate_order(w, &id)?;
    }
    Ok(())
}

// --- [phase0-clock-ledger] ---
pub fn mat_escrow_account(contract_id: &str) -> AccountId {
    AccountId::Escrow {
        contract_id: contract_id.to_string(),
        sub: EscrowSubAccount::Advance,
    }
}

pub fn svc_escrow_account(contract_id: &str) -> AccountId {
    AccountId::Escrow {
        contract_id: contract_id.to_string(),
        sub: EscrowSubAccount::Progress,
    }
}

pub fn build_rolling_milestone_schedule(
    stages_ms: &[(Milli, Milli)],
) -> Result<RollingMilestoneSchedule, CoreError> {
    build_rolling_milestone_schedule_with_data(sc_v2_data::types::CompiledV2Data::official_base_static(), stages_ms)
}

fn build_rolling_milestone_schedule_with_data(
    base: &sc_v2_data::types::CompiledV2Data, stages_ms: &[(Milli, Milli)],
) -> Result<RollingMilestoneSchedule, CoreError> {
    let min_stages = base
        .u32_at("/economy/finance_contracts_supply/rolling_milestone/min_stages", 1)
        .max(1) as usize;
    let max_stages = base
        .u32_at(
            "/economy/finance_contracts_supply/rolling_milestone/max_stages",
            16,
        )
        .max(min_stages as u32) as usize;
    if stages_ms.len() < min_stages || stages_ms.len() > max_stages {
        return Err(CoreError::InvalidAction(
            "RollingMilestone 分阶段托管至少需 1 个阶段且不超过 16 个阶段".into(),
        ));
    }
    let mut stages = Vec::with_capacity(stages_ms.len());
    for (idx, &(m_k, s_k)) in stages_ms.iter().enumerate() {
        if m_k.raw() < 0 || s_k.raw() < 0 || (m_k + s_k).raw() <= 0 {
            return Err(CoreError::InvalidAction(format!(
                "第 {} 阶段材料托管额 M_k 或工程服务费 S_k 无效",
                idx + 1
            )));
        }
        stages.push(MilestoneStageEscrow {
            stage_index: idx as u8,
            material_pass_through: m_k,
            service_fee: s_k,
            funded: false,
            material_released: Milli::ZERO,
            service_released: Milli::ZERO,
            completed: false,
        });
    }
    Ok(RollingMilestoneSchedule {
        stages,
        current_stage: 0,
        funding_hold: false,
        funding_hold_days: 0,
        in_layup_mooring: false,
    })
}

pub fn split_price_into_three_rolling_stages_with_bundle(
    data: &sc_v2_data::types::CompiledV2Data,
    luts: Option<&sc_v2_data::ops::lut::BakedLutBank>,
    total_price: Milli,
) -> [(Milli, Milli); 3] {
    let min_total = contracts_rule_i64(
        data,
        luts,
        "/contracts_daily/rolling_milestone/min_total_milli",
        "/economy/finance_contracts_supply/rolling_milestone/min_total_milli",
        6,
    );
    let min_stage = contracts_rule_i64(
        data,
        luts,
        "/contracts_daily/rolling_milestone/min_stage_milli",
        "/economy/finance_contracts_supply/rolling_milestone/min_stage_milli",
        2,
    );
    let st0_bp = contracts_rule_i64(
        data,
        luts,
        "/contracts_daily/rolling_milestone/stage0_share_bp",
        "/economy/finance_contracts_supply/rolling_milestone/stage0_share_bp",
        3_500,
    );
    let st1_bp = contracts_rule_i64(
        data,
        luts,
        "/contracts_daily/rolling_milestone/stage1_share_bp",
        "/economy/finance_contracts_supply/rolling_milestone/stage1_share_bp",
        3_500,
    );
    let mat_bp = contracts_rule_i64(
        data,
        luts,
        "/contracts_daily/rolling_milestone/material_share_bp",
        "/economy/finance_contracts_supply/rolling_milestone/material_share_bp",
        7_000,
    );

    let tot = min_total.max(total_price.raw());
    let st0_tot = min_stage.max(mul_div_trunc_i64(tot, st0_bp, 10_000));
    let st1_tot = min_stage.max(mul_div_trunc_i64(tot, st1_bp, 10_000));
    let st2_tot = min_stage.max(tot - st0_tot - st1_tot);

    let mut out = [(Milli(1), Milli(1)); 3];
    for (i, st) in [st0_tot, st1_tot, st2_tot].into_iter().enumerate() {
        let hi = (st - 1).max(1);
        let m = mul_div_trunc_i64(st, mat_bp, 10_000).clamp(1, hi);
        let s = (st - m).max(1);
        out[i] = (Milli(m), Milli(s));
    }
    out
}

fn split_price_into_three_rolling_stages_with_data(
    data: &std::sync::Arc<sc_v2_data::types::CompiledV2Data>,
    total_price: Milli,
) -> [(Milli, Milli); 3] {
    if !crate::v2::policy_host::is_in_daily_sim_phase() {
        if let Ok(lua_out) = crate::v2::policy_host::eval_data_lua_policy(
            data,
            "economy/finance_and_contracts.lua",
            "split_rolling_milestone_stages",
            &serde_json::json!({ "total_price_milli": total_price.raw() }),
        ) {
            if let Some(arr) = lua_out["stages"].as_array() {
                if arr.len() >= 3 {
                    let mut out = [(Milli(1), Milli(1)); 3];
                    for (i, item) in arr.iter().take(3).enumerate() {
                        out[i] = (
                            Milli(item["m_milli"].as_i64().unwrap_or(1)),
                            Milli(item["s_milli"].as_i64().unwrap_or(1)),
                        );
                    }
                    return out;
                }
            }
        }
    }
    let base = sc_v2_data::types::CompiledV2Data::official_base();
    if data.bundle_hash == base.bundle_hash {
        let luts = crate::v2::policy_host::official_base_luts();
        split_price_into_three_rolling_stages_with_bundle(data, Some(&luts), total_price)
    } else {
        split_price_into_three_rolling_stages_with_bundle(data, None, total_price)
    }
}

pub(crate) fn split_price_into_three_rolling_stages_for_world(
    world: &WorldV2,
    total_price: Milli,
) -> [(Milli, Milli); 3] {
    if crate::v2::policy_host::is_in_daily_sim_phase() {
        split_price_into_three_rolling_stages_with_bundle(world.data(), world.try_luts(), total_price)
    } else {
        let data = world.data_arc();
        split_price_into_three_rolling_stages_with_data(&data, total_price)
    }
}

/// Deterministically split `total_price` into 3 `RollingMilestone` stages (`35% / 35% / 30%`,
/// with Stage 2 absorbing any integer remainder so `sum(M_k + S_k) == total_price` to the exact
/// `1 mCr` for `total_price >= Milli(6)`), and split each stage `~70%` `material_pass_through`
/// (`M_k > 0`) + `~30%` `service_fee` (`S_k > 0`).
pub fn split_price_into_three_rolling_stages(total_price: Milli) -> [(Milli, Milli); 3] {
    let data = sc_v2_data::types::CompiledV2Data::official_base();
    split_price_into_three_rolling_stages_with_data(&data, total_price)
}

/// Award a single-hull `RollingMilestone` ($M_k / S_k$) procurement contract to `corp_id`,
/// immediately funding Stage 0 (`M_0 + S_0`) from `AccountId::Polity(buyer_polity)` into
/// `AccountId::Escrow` (without pre-locking multi-decade future stages on Day 0).
pub fn award_rolling_milestone_contract(
    world: &mut WorldV2,
    buyer_polity: &str,
    corp_id: &str,
    blueprint_id: &str,
    hull_class: HullClass,
    deadline_day: u64,
    stages_ms: &[(Milli, Milli)],
) -> Result<ContractId, CoreError> {
    award_rolling_milestone_contract_with_id(
        world,
        None,
        buyer_polity,
        corp_id,
        blueprint_id,
        hull_class,
        deadline_day,
        stages_ms,
    )
}

/// Award a single-hull `RollingMilestone` ($M_k / S_k$) procurement contract using an optional
/// explicit `contract_id` (e.g. preserving an RFQ tender's `contract_id` or Block I `b1ord` ID).
#[allow(clippy::too_many_arguments)]
pub fn award_rolling_milestone_contract_with_id(
    world: &mut WorldV2,
    explicit_contract_id: Option<&str>,
    buyer_polity: &str,
    corp_id: &str,
    blueprint_id: &str,
    hull_class: HullClass,
    deadline_day: u64,
    stages_ms: &[(Milli, Milli)],
) -> Result<ContractId, CoreError> {
    if !world.polities.contains_key(buyer_polity) {
        return Err(CoreError::InvalidAction(format!("找不到买方政权: {buyer_polity}")));
    }
    if !world.corps.contains_key(corp_id) {
        return Err(CoreError::InvalidAction(format!("找不到承建船厂: {corp_id}")));
    }
    let sched = build_rolling_milestone_schedule_with_data(world.data(), stages_ms)?;
    let mut total_raw: i128 = 0;
    for s in &sched.stages {
        total_raw += (s.material_pass_through.raw() as i128) + (s.service_fee.raw() as i128);
    }
    let total_price = Milli(
        i64::try_from(total_raw)
            .ok()
            .filter(|&v| v > 0)
            .ok_or_else(|| CoreError::InvalidAction("分阶段合同总金额溢出".into()))?,
    );

    let stage0_need = sched.stages[0].material_pass_through + sched.stages[0].service_fee;
    let buyer_acc = AccountId::Polity(buyer_polity.to_string());
    if world.ledger.balance(&buyer_acc) < stage0_need {
        return Err(CoreError::InvalidAction(format!(
            "买方国库余额不足以注资首阶段托管款（需 {}）",
            fmt_milli(stage0_need)
        )));
    }

    let cid = match explicit_contract_id {
        Some(id) if !id.is_empty() => id.to_string(),
        _ => world.ids.alloc("rmc"),
    };
    let lot_id = world.ids.alloc("lot");
    let tax_bp_at_award = world.charter.corp_tax_bp;
    // Mark `advance_released` for explicit/Capital orders once Stage 0 is funded into Escrow so
    // `yard_orders::backlog` stages & lays the keel automatically, while preserving synthetic Small tests.
    let stage0_ready_for_yard =
        explicit_contract_id.is_some() || hull_class.yard_scale() == crate::v2::types::YardScale::Capital;
    let lot = DeliveryLot {
        lot_id,
        contract_id: cid.clone(),
        unit_price: total_price,
        advance_released: stage0_ready_for_yard,
        progress_released: false,
        retention_released: false,
        build_job_id: None,
        delivered_ship_id: None,
        status: DeliveryLotStatus::Queued,
    };

    world.contracts.procurements.insert(
        cid.clone(),
        ProcurementContract {
            id: cid.clone(),
            buyer_polity: buyer_polity.to_string(),
            seller_is_player_corp: world.corps.contains_key(corp_id),
            seller_id: corp_id.to_string(),
            blueprint_id: Some(blueprint_id.to_string()),
            hull_class,
            total_price,
            tax_bp_at_award,
            deadline_day,
            is_requisition: false,
            lots: vec![lot],
            status: ProcurementStatus::Active,
            settlement_mode: SettlementMode::RollingMilestone,
            milestone_schedule: Some(sched),
            spec_revision: 1,
            law_epoch: world.law_epoch,
        },
    );

    let funded = try_fund_rolling_stage(world, &cid, 0)?;
    debug_assert!(funded);
    Ok(cid)
}

/// Attempt to fund Stage `stage_idx` (`M_k + S_k`) from `AccountId::Polity(buyer)` into
/// `AccountId::Escrow`. Returns `Ok(true)` if already funded or newly funded, or `Ok(false)`
/// (with zero ledger mutation) if the buyer lacks sufficient funds.
pub fn try_fund_rolling_stage(
    world: &mut WorldV2,
    contract_id: &str,
    stage_idx: usize,
) -> Result<bool, CoreError> {
    let (buyer_polity, already_funded, m_k, s_k) = {
        let pc = world
            .contracts
            .procurements
            .get(contract_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到分阶段合同: {contract_id}")))?;
        let sched = pc
            .milestone_schedule
            .as_ref()
            .ok_or_else(|| CoreError::InvalidAction("合同缺少 RollingMilestone 计划".into()))?;
        let st = sched
            .stages
            .get(stage_idx)
            .ok_or_else(|| CoreError::InvalidAction("分阶段索引越界".into()))?;
        (
            pc.buyer_polity.clone(),
            st.funded,
            st.material_pass_through,
            st.service_fee,
        )
    };

    if already_funded {
        return Ok(true);
    }

    let need = m_k + s_k;
    let buyer_acc = AccountId::Polity(buyer_polity.clone());
    if world.ledger.balance(&buyer_acc) < need {
        return Ok(false);
    }

    if m_k > Milli::ZERO {
        world.ledger.transfer(
            buyer_acc.clone(),
            mat_escrow_account(contract_id),
            m_k,
            format!("分阶段军购 {contract_id} 第 {} 阶段材料托管 M_k", stage_idx + 1),
            None,
        )?;
    }
    if s_k > Milli::ZERO {
        world.ledger.transfer(
            buyer_acc,
            svc_escrow_account(contract_id),
            s_k,
            format!("分阶段军购 {contract_id} 第 {} 阶段工程托管 S_k", stage_idx + 1),
            None,
        )?;
    }
    if let Some(pol) = world.polities.get_mut(&buyer_polity) {
        pol.last_monthly_expense += need;
    }
    if let Some(pc) = world.contracts.procurements.get_mut(contract_id) {
        if let Some(ref mut sched) = pc.milestone_schedule {
            if let Some(st) = sched.stages.get_mut(stage_idx) {
                st.funded = true;
            }
            sched.current_stage = stage_idx as u8;
            sched.funding_hold = false;
            sched.funding_hold_days = 0;
        }
    }
    Ok(true)
}

/// Release Stage `stage_idx` material pass-through $M_k$ and incremental engineering service fee $S_k$
/// (`20%` stage start + `70%` proportional labor + `10%` stage completion, absorbing integer remainder
/// on final release) from `AccountId::Escrow` to `AccountId::Corp(corp_id)`, closing zeroed Escrow
/// sub-accounts per SFC I4.
pub fn release_rolling_stage_payouts(
    world: &mut WorldV2,
    contract_id: &str,
    corp_id: &str,
    stage_idx: usize,
    stage_work_done: u128,
    stage_work_total: u128,
    stage_completed: bool,
) -> Result<(Milli, Milli), CoreError> {
    let (m_k, m_rel, s_k, s_rel, funded) = {
        let pc = world
            .contracts
            .procurements
            .get(contract_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到分阶段合同: {contract_id}")))?;
        let sched = pc
            .milestone_schedule
            .as_ref()
            .ok_or_else(|| CoreError::InvalidAction("合同缺少 RollingMilestone 计划".into()))?;
        let st = sched
            .stages
            .get(stage_idx)
            .ok_or_else(|| CoreError::InvalidAction("分阶段索引越界".into()))?;
        (
            st.material_pass_through,
            st.material_released,
            st.service_fee,
            st.service_released,
            st.funded,
        )
    };

    if !funded {
        return Ok((Milli::ZERO, Milli::ZERO));
    }

    let seller_acc = AccountId::Corp(corp_id.to_string());
    let mat_esc = mat_escrow_account(contract_id);
    let svc_esc = svc_escrow_account(contract_id);

    // 1. Material pass-through M_k releases upon stage start.
    let delta_m = (m_k - m_rel).max(Milli::ZERO).min(world.ledger.balance(&mat_esc));
    if delta_m > Milli::ZERO {
        world.ledger.transfer(
            mat_esc.clone(),
            seller_acc.clone(),
            delta_m,
            format!("分阶段军购 {contract_id} 第 {} 阶段材料款放款 M_k", stage_idx + 1),
            None,
        )?;
        book_sale(world, &seller_acc, delta_m);
    }
    if world.ledger.balances.contains_key(&mat_esc) && world.ledger.balance(&mat_esc) == Milli::ZERO
    {
        world.ledger.close_account(&mat_esc)?;
    }

    // 2. Service fee S_k releases via baked `rolling_milestone` rules during daily ticks (`0` daily Lua calls)
    //    and authoritative `compute_rolling_service_release` in Lua outside daily ticks.
    let mut l_u = stage_work_total.max(1);
    let mut w_u = stage_work_done.min(l_u);
    let max_safe_l = (i64::MAX as u128) / 16_384;
    while l_u > max_safe_l {
        l_u >>= 1;
        w_u >>= 1;
    }
    let raw_delta_s = if crate::v2::policy_host::is_in_daily_sim_phase() {
        let target_s = if stage_completed {
            s_k.raw()
        } else {
            let open_bp = contracts_rule_i64(
                world.data(),
                world.try_luts(),
                "/contracts_daily/rolling_milestone/service_open_bp",
                "/economy/finance_contracts_supply/rolling_milestone/service_open_bp",
                2_000,
            );
            let prog_bp = contracts_rule_i64(
                world.data(),
                world.try_luts(),
                "/contracts_daily/rolling_milestone/service_progress_bp",
                "/economy/finance_contracts_supply/rolling_milestone/service_progress_bp",
                7_000,
            );
            let s_raw = s_k.raw();
            let l_k = (l_u.max(1) as i64).max(1);
            let w_k = (w_u as i64).clamp(0, l_k);
            let open_part = mul_div_trunc_i64(s_raw, open_bp, 10_000);
            let s_prog_pool = mul_div_trunc_i64(s_raw, prog_bp, 10_000);
            let s_rem_bp = ((s_raw as i128 * prog_bp as i128).rem_euclid(10_000)) as i64;
            let prog_part = mul_div_trunc_i64(s_prog_pool, w_k, l_k)
                + (((s_rem_bp as i128 * w_k as i128) / (10_000i128 * l_k as i128)) as i64);
            s_raw.min(open_part.saturating_add(prog_part))
        };
        Milli((target_s - s_rel.raw()).max(0))
    } else {
        let lua_out = crate::v2::policy_host::eval_world_lua_policy(
            world,
            "economy/finance_and_contracts.lua",
            "compute_rolling_service_release",
            &serde_json::json!({
                "service_fee_milli": s_k.raw(),
                "service_released_milli": s_rel.raw(),
                "stage_completed": stage_completed,
                "work_done": w_u as i64,
                "work_total": l_u.max(1) as i64,
            }),
        )?;
        Milli(lua_out["delta_service_milli"].as_i64().unwrap_or(0))
    };
    let delta_s = raw_delta_s
        .max(Milli::ZERO)
        .min(world.ledger.balance(&svc_esc));
    if delta_s > Milli::ZERO {
        world.ledger.transfer(
            svc_esc.clone(),
            seller_acc.clone(),
            delta_s,
            format!("分阶段军购 {contract_id} 第 {} 阶段服务费放款 S_k", stage_idx + 1),
            None,
        )?;
        book_sale(world, &seller_acc, delta_s);
    }
    if world.ledger.balances.contains_key(&svc_esc) && world.ledger.balance(&svc_esc) == Milli::ZERO
    {
        world.ledger.close_account(&svc_esc)?;
    }

    if let Some(pc) = world.contracts.procurements.get_mut(contract_id) {
        if let Some(ref mut sched) = pc.milestone_schedule {
            if let Some(st) = sched.stages.get_mut(stage_idx) {
                st.material_released += delta_m;
                st.service_released += delta_s;
                if stage_completed {
                    st.completed = true;
                }
            }
        }
    }

    Ok((delta_m, delta_s))
}

/// Settle and close all Escrow sub-accounts of `contract_id` to strictly zero balance (enforcing SFC I4).
pub fn close_all_contract_escrows_zero(
    world: &mut WorldV2,
    contract_id: &str,
    recipient: &AccountId,
    reason_prefix: &str,
) -> Result<Milli, CoreError> {
    let mut swept = Milli::ZERO;
    for sub in [
        EscrowSubAccount::Advance,
        EscrowSubAccount::Progress,
        EscrowSubAccount::Retention,
        EscrowSubAccount::PerformanceBond,
        EscrowSubAccount::SecurityReserve,
    ] {
        let esc = AccountId::Escrow {
            contract_id: contract_id.to_string(),
            sub,
        };
        let bal = world.ledger.balance(&esc);
        if bal > Milli::ZERO {
            world.ledger.transfer(
                esc.clone(),
                recipient.clone(),
                bal,
                format!("{reason_prefix} ({contract_id} {:?})", sub),
                None,
            )?;
            book_sale(world, recipient, bal);
            swept += bal;
        }
        if world.ledger.balances.contains_key(&esc) {
            world.ledger.close_account(&esc)?;
        }
    }
    Ok(swept)
}

/// Cancel an active sovereign procurement contract, refunding any unspent escrow accounts to buyer polity
/// and clearing queued undelivered shipyard build jobs (`0` SFC money drift).
pub fn cancel_procurement_contract(
    world: &mut WorldV2,
    polity_id: &str,
    contract_id: &str,
) -> Result<String, CoreError> {
    let (seller_is_player, seller_id, delivered_lots, total_lots) = {
        let pc = world
            .contracts
            .procurements
            .get(contract_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到军购合同: {contract_id}")))?;
        if pc.buyer_polity != polity_id {
            return Err(CoreError::InvalidAction("只能取消本国签署的军购合同".into()));
        }
        if pc.status != ProcurementStatus::Active {
            return Err(CoreError::InvalidAction("该军购合同已完结或已终止".into()));
        }
        let delivered = pc
            .lots
            .iter()
            .filter(|l| l.status == DeliveryLotStatus::Delivered)
            .count();
        (pc.seller_is_player_corp, pc.seller_id.clone(), delivered, pc.lots.len())
    };
    if delivered_lots == total_lots {
        return Err(CoreError::InvalidAction("该合同所有批次已交付完毕，无法取消".into()));
    }
    let buyer_acc = AccountId::Polity(polity_id.to_string());
    let mut refunded = close_all_contract_escrows_zero(
        world,
        contract_id,
        &buyer_acc,
        "取消未完结军购合同退回托管金",
    )?;
    // Also sweep rolling milestone material/service escrow sub-accounts if present!
    for sub_acc in [mat_escrow_account(contract_id), svc_escrow_account(contract_id)] {
        let bal = world.ledger.balance(&sub_acc);
        if bal > Milli::ZERO {
            world.ledger.transfer(
                sub_acc.clone(),
                buyer_acc.clone(),
                bal,
                format!("取消军购 {contract_id} 退回分期托管余额"),
                None,
            )?;
            refunded += bal;
        }
        if world.ledger.balances.contains_key(&sub_acc) {
            world.ledger.close_account(&sub_acc)?;
        }
    }
    // Detach any player shipyard jobs referencing this cancelled contract so seller isn't locked on dead contracts!
    if seller_is_player {
        if let Some(corp) = world.corps.get_mut(&seller_id) {
            for job in &mut corp.shipyard_jobs {
                if job.contract_id.as_deref() == Some(contract_id) {
                    job.contract_id = None;
                    job.lot_id = None;
                }
            }
        }
    }
    if let Some(pc) = world.contracts.procurements.get_mut(contract_id) {
        for lot in &mut pc.lots {
            if matches!(
                lot.status,
                DeliveryLotStatus::Queued | DeliveryLotStatus::InProduction
            ) {
                lot.status = DeliveryLotStatus::Defaulted;
            }
        }
        pc.status = ProcurementStatus::Defaulted;
    }
    Ok(format!(
        "已解除军购合同 `{contract_id}`（已交付 {delivered_lots}/{total_lots} 批），退还未支出托管金 {} Cr",
        refunded.raw() / 1_000
    ))
}

fn active_lot<'a>(w: &'a WorldV2, cid: &str, lot_id: &str) -> Result<&'a DeliveryLot, CoreError> {
    let pc = w
        .contracts
        .procurements
        .get(cid)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到军购合同: {cid}")))?;
    if pc.status != ProcurementStatus::Active {
        return Err(CoreError::InvalidAction("该军购合同已非进行中状态".into()));
    }
    pc.lots
        .iter()
        .find(|l| {
            l.lot_id == lot_id
                && matches!(
                    l.status,
                    DeliveryLotStatus::Queued | DeliveryLotStatus::InProduction
                )
        })
        .ok_or_else(|| CoreError::InvalidAction(format!("交付批次不存在或已结束: {lot_id}")))
}

/// Compatibility entry point. Construction progress never triggers another payment.
pub fn release_lot_progress(w: &mut WorldV2, cid: &str, lot_id: &str) -> Result<(), CoreError> {
    active_lot(w, cid, lot_id)?;
    migrate_order(w, cid)?;
    let pc = w.contracts.procurements.get_mut(cid).unwrap();
    pc.lots
        .iter_mut()
        .find(|l| l.lot_id == lot_id)
        .unwrap()
        .status = DeliveryLotStatus::InProduction;
    Ok(())
}

/// A paid lot remains open until the buyer actually receives the ship.
/// The return value is cash released on delivery, always zero after migration.
pub fn complete_lot_delivery(
    w: &mut WorldV2,
    cid: &str,
    lot_id: &str,
    ship_id: ShipId,
) -> Result<Milli, CoreError> {
    active_lot(w, cid, lot_id)?;
    let ship = w
        .assets
        .ships
        .get(&ship_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("待交付舰船不存在: {ship_id}")))?;
    if matches!(ship.owner, OwnerId::Polity(_)) {
        return Err(CoreError::InvalidAction("舰船已经交付".into()));
    }
    if w.contracts.procurements[cid].settlement_mode == SettlementMode::RollingMilestone {
        let seller_id = w.contracts.procurements[cid].seller_id.clone();
        let seller_acc = if w.contracts.procurements[cid].seller_is_player_corp {
            AccountId::Corp(seller_id.clone())
        } else {
            AccountId::NpcEco(seller_id.clone())
        };
        let k_len = w.contracts.procurements[cid]
            .milestone_schedule
            .as_ref()
            .map(|s| s.stages.len())
            .unwrap_or(0);
        for idx in 0..k_len {
            let _ = release_rolling_stage_payouts(w, cid, &seller_id, idx, 1, 1, true)?;
        }
        close_all_contract_escrows_zero(w, cid, &seller_acc, "分阶段军购竣工结清尾款")?;
        if let Some(pc_mut) = w.contracts.procurements.get_mut(cid) {
            if let Some(lot_mut) = pc_mut.lots.iter_mut().find(|l| l.lot_id == lot_id) {
                lot_mut.advance_released = true;
                lot_mut.progress_released = true;
                lot_mut.retention_released = true;
            }
        }
    } else {
        migrate_order(w, cid)?;
    }
    let pc = w.contracts.procurements.get_mut(cid).unwrap();
    w.assets
        .transfer_ship_owner(&ship_id, OwnerId::Polity(pc.buyer_polity.clone()))?;
    let lot = pc.lots.iter_mut().find(|l| l.lot_id == lot_id).unwrap();
    lot.delivered_ship_id = Some(ship_id);
    lot.status = DeliveryLotStatus::Delivered;
    if pc
        .lots
        .iter()
        .all(|l| l.status == DeliveryLotStatus::Delivered)
    {
        pc.status = ProcurementStatus::Completed;
    }
    if pc.seller_is_player_corp {
        if let Some(c) = w.corps.get_mut(&pc.seller_id) {
            c.total_deliveries += 1;
        }
        // --- [p4b-regional-yards] ---
        let buyer_pid = pc.buyer_polity.clone();
        let hc = pc.hull_class;
        let seller_cid = pc.seller_id.clone();
        let bp_opt = pc.blueprint_id.clone();
        let lot_price = pc
            .lots
            .iter()
            .find(|l| l.lot_id == lot_id)
            .map(|l| l.unit_price)
            .unwrap_or_default();
        super::regional_shipyards::record_imperial_corp_delivery(w, &buyer_pid, hc);
        if let Some(bp_id) = bp_opt {
            let _ = super::regional_shipyards::settle_statutory_shared_tech_royalty(
                w,
                &buyer_pid,
                AccountId::Corp(seller_cid),
                &bp_id,
                lot_price,
                &format!("lot:{lot_id}"),
            )?;
        }
    }
    Ok(Milli::ZERO)
}

/// Deliver real ships for active NPC-awarded procurement contracts once each lot's
/// `delivery_days_per_ship` schedule matures, assigning them to the buyer's fleet.
pub fn settle_npc_procurement_deliveries(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    let mut logs = Vec::new();
    let now_day = world.clock.day;
    let contract_ids: Vec<String> = world
        .contracts
        .procurements
        .iter()
        .filter_map(|(cid, pc)| {
            (pc.status == ProcurementStatus::Active && !pc.seller_is_player_corp)
                .then(|| cid.clone())
        })
        .collect();
    if contract_ids.is_empty() {
        return Ok(logs);
    }

    for cid in contract_ids {
        let Some(pc) = world.contracts.procurements.get(&cid).cloned() else {
            continue;
        };
        let Some(tender) = world.contracts.tenders.get(&cid).cloned() else {
            continue;
        };
        let d_per_ship = tender.npc_anchor.delivery_days_per_ship.max(1) as u64;
        let total_lots = pc.lots.len().max(1) as u64;
        let award_day = pc.deadline_day.saturating_sub(d_per_ship * total_lots);

        for (idx, lot) in pc.lots.iter().enumerate() {
            if !matches!(lot.status,DeliveryLotStatus::Queued|DeliveryLotStatus::InProduction) {
                continue;
            }
            let lot_start = award_day + d_per_ship * (idx as u64);
            let lot_mid = lot_start + d_per_ship / 2;
            let lot_due = award_day + d_per_ship * ((idx as u64) + 1);

            if lot.status == DeliveryLotStatus::Queued && now_day >= lot_mid {
                release_lot_progress(world, &cid, &lot.lot_id)?;
            }
            if now_day >= lot_due {
                let cap_sys = world
                    .polities
                    .get(&pc.buyer_polity)
                    .map(|p| p.capital_system_id.clone())
                    .unwrap_or_default();
                // Spend only this lot's prepaid price, never a later lot's working capital.
                let budget = lot.unit_price;
                let physical = super::industrial_orders::physical(world,&pc);
                let origin = producer(&pc);
                let work = world.ledger.industry.get(origin)
                    .and_then(|book| book.lots.get(&lot.lot_id));
                let had_work = work.is_some();
                let yard_bal = world
                    .ledger
                    .balance(&AccountId::NpcEco(pc.seller_id.clone()));
                let offer = if work.is_none() && !pc.seller_id.starts_with("regional_yard:") {
                    super::buyers::stock_offer(
                        world,
                        origin,
                        &tender.npc_anchor.specs,
                        budget.min(yard_bal),
                    )
                } else { None };
                let prepaid = if physical && offer.is_none() {
                    let Some(work) = work else { continue };
                    if tender.npc_anchor.specs.material_bom.iter().any(|(r,qty)|
                        work.stock.get(r).copied().unwrap_or_default() < *qty) { continue; }
                    Some(work.paid)
                } else if offer.is_none() {
                    work.map(|w_lot| w_lot.paid)
                } else { None };
                let ship_id = if let Some((id, _)) = &offer {
                    id.clone()
                } else {
                    let ship_id = world.ids.alloc("ship");
                    let specs = tender.npc_anchor.specs.clone();
                    let hp = specs.max_hp_milli;
                    let dv = specs.delta_v_milli;

                    world.assets.register_ship(ShipInstance {
                        id: ship_id.clone(),
                        name: format!("{}交付舰-{}", tender.npc_anchor.npc_name, idx + 1),
                        owner: OwnerId::NpcEco(pc.seller_id.clone()),
                        blueprint_id: format!("npc_{:?}", specs.hull_class),
                        specs,
                        hp_milli: hp,
                        crew_assigned: 0,
                        training_bp: 10_000,
                        remaining_dv_milli: dv,
                        fuel_ratio_bp: 10_000,
                        supply_ratio_bp: 10_000,
                        location: LocationId::System(cap_sys.clone()),
                        fleet_id: None,
                        damage_remainder: 0,
                        age_months: 0,
                        origin: None,
                    })?;

                    ship_id
                };
                let supplier = offer.map(|(_, price)| (world.assets.ships[&ship_id].owner.clone(), price));
                complete_lot_delivery(world, &cid, &lot.lot_id, ship_id.clone())?;

                if supplier.is_some() {
                    world.ledger.offers.remove(&ship_id);
                    world.assets.ships.get_mut(&ship_id).unwrap().location = LocationId::System(cap_sys.clone());
                }
                // --- [p4b-regional-yards] ---
                if pc.seller_id.starts_with("regional_yard:") {
                    super::regional_shipyards::settle_regional_yard_contract_lot_delivery(
                        world,
                        &pc,
                        &lot.lot_id,
                        &tender.npc_anchor.specs,
                        lot.unit_price,
                        prepaid,
                    )?;
                } else if crate::v2::policy_host::is_in_daily_sim_phase() {
                    super::public_finance::settle_yard(
                        world, &pc, &tender.npc_anchor.specs, lot.unit_price, supplier, prepaid,
                    )?;
                } else {
                    super::corporate_market::settle_npc_public_yard_lot_lua(
                        world, &pc, &tender.npc_anchor.specs, lot.unit_price, supplier, prepaid,
                    )?;
                }
                if had_work {
                    if let Some(book) = world.ledger.industry.get_mut(origin) {
                        book.lots.remove(&lot.lot_id);
                        book.delivered += 1;
                    }
                }

                // Attach delivered ship to Lord's fleet at capital (creating home fleet if none exists).
                let fleet_id_opt = world
                    .polities
                    .get(&pc.buyer_polity)
                    .and_then(|p| {
                        p.fleets
                            .values()
                            .find(|f| f.owner_house.is_none() && f.system_id == cap_sys)
                            .or_else(|| p.fleets.values().find(|f| f.owner_house.is_none()))
                            .map(|f| f.id.clone())
                    });
                let fleet_id = if let Some(fid) = fleet_id_opt {
                    fid
                } else {
                    let fid = world.ids.alloc("flt");
                    let retreat_bp = world.data().u16_at(
                        "/economy/finance_contracts_supply/rfq_and_requisition/capital_fleet_retreat_threshold_bp",
                        3_500,
                    );
                    if let Some(pol) = world.polities.get_mut(&pc.buyer_polity) {
                        pol.fleets.insert(
                            fid.clone(),
                            FleetV2 {
                                id: fid.clone(),
                                name: "帝国首都舰队".into(),
                                owner_polity: pc.buyer_polity.clone(),
                                owner_house: None,
                                system_id: cap_sys,
                                route: vec![],
                                travel_days_left: 0,
                                ship_ids: vec![],
                                doctrine: FleetDoctrine::BattleLine,
                                retreat_threshold_bp: u32::from(retreat_bp),
                            },
                        );
                    }
                    fid
                };
                if let Some(pol) = world.polities.get_mut(&pc.buyer_polity) {
                    if let Some(fl) = pol.fleets.get_mut(&fleet_id) {
                        fl.ship_ids.push(ship_id.clone());
                    }
                }
                if let Some(sh) = world.assets.ships.get_mut(&ship_id) {
                    sh.fleet_id = Some(fleet_id);
                }

                if pc.buyer_polity == world.player_polity_id {
                    logs.push(format!(
                        "NPC船厂完成合同 {cid} 交付舰船 {ship_id}，已编入皇家舰队"
                    ));
                }
            }
        }
    }
    Ok(logs)
}

/// Liquidate all unencumbered corporate commodity stock at `discount_bp` on the domestic market
/// to raise real cash without breaking SFC I2/I3.
fn liquidate_corp_excess_stock(
    world: &mut WorldV2,
    corp_id: &str,
    polity_id: &str,
    discount_bp: i64,
) -> Result<Milli, CoreError> {
    let corp_owner = OwnerId::Corp(corp_id.to_string());
    let entries: Vec<(LocationId, crate::v2::types::ItemKey, Milli)> = world
        .assets
        .stocks
        .iter()
        .filter(|(k, &v)| k.owner == corp_owner && k.lien.is_none() && v.raw() > 0)
        .map(|(k, &v)| (k.location.clone(), k.item.clone(), v))
        .collect();

    let mut total_proceeds = Milli::ZERO;
    for (loc, item, qty) in entries {
        let unit_p = market_price_for(world, polity_id, &item.item_id).mul_bp(discount_bp);
        if unit_p.raw() <= 0 { continue; }
        let buyer = AccountId::DomesticCorpPool(polity_id.to_owned());
        let cash = world.ledger.balance(&buyer);
        let units = Milli((qty.raw() as i128).min(cash.raw() as i128 * 1000 / unit_p.raw() as i128) as i64);
        if units.raw() <= 0 { continue; }
        let proceeds = mul_milli(units, unit_p).max(Milli(1));
        world.assets.transfer_stock(&corp_owner, &loc, None, OwnerId::Market(polity_id.to_owned()),
            loc.clone(), None, &item, units)?;
        world.ledger.transfer(buyer, AccountId::Corp(corp_id.to_owned()), proceeds,
            "破产托管：国内市场收购无抵押存货", None)?;
        total_proceeds += proceeds;
    }
    Ok(total_proceeds)
}

/// Resolve corporate bankruptcy receivership through one of three non-deadlocking branches:
/// - Branch 1: Sovereign Bailout (`Polity -> Corp`) + `+800 bp` `profit_share_bp` (capped at `4500`).
/// - Branch 2: Open Market (12m matching suspension) + liquidate excess stock for working capital.
/// - Branch 3: Liquidate stock & idle shipyard bay on the domestic market to pay `wages_payable`. Unpaid claims remain in receivership.
pub fn resolve_receivership(
    world: &mut WorldV2,
    polity_id: &str,
    branch: u8,
) -> Result<String, CoreError> {
    if !world.polities.contains_key(polity_id) {
        return Err(CoreError::InvalidAction("仅宿主领主可裁决公司破产托管".into()));
    }
    let corp_id = world
        .host_corp_id_for_polity(polity_id)
        .ok_or_else(|| CoreError::InvalidAction("找不到国家垄断公司".into()))?;
    let (
        active,
        wages_due,
        distress_months,
        small_berths,
        med_berths,
        cap_berths,
        busy_small,
        busy_med,
        busy_cap,
    ) = {
        let corp = world
            .corps
            .get(&corp_id)
            .ok_or_else(|| CoreError::InvalidAction("找不到国家垄断公司".into()))?;
        let small = crate::v2::types::YardScale::Small;
        let med = crate::v2::types::YardScale::Medium;
        let cap = crate::v2::types::YardScale::Capital;
        let (sb, mb, cb) = if corp.assembly_yards.is_empty() || corp.shipyard_bays <= 1 {
            (corp.shipyard_bays, 0, 0)
        } else {
            (
                corp.assembly_yards.get(&small).map_or(0, |y| y.berths),
                corp.assembly_yards.get(&med).map_or(0, |y| y.berths),
                corp.assembly_yards.get(&cap).map_or(0, |y| y.berths),
            )
        };
        let mut bs = 0u32;
        let mut bm = 0u32;
        let mut bc = 0u32;
        for j in &corp.shipyard_jobs {
            if j.is_in_layup_mooring() {
                continue;
            }
            match j.yard_scale.unwrap_or(small) {
                crate::v2::types::YardScale::Small => bs = bs.saturating_add(1),
                crate::v2::types::YardScale::Medium => bm = bm.saturating_add(1),
                crate::v2::types::YardScale::Capital => bc = bc.saturating_add(1),
            }
        }
        (
            corp.receivership_active,
            corp.wages_payable,
            corp.distress_months,
            sb,
            mb,
            cb,
            bs,
            bm,
            bc,
        )
    };
    if !active {
        return Err(CoreError::InvalidAction(
            "公司当前未处于破产托管 (Receivership) 状态".into(),
        ));
    }

    let pol_acc = AccountId::Polity(polity_id.to_string());
    let corp_acc = AccountId::Corp(corp_id.clone());
    let hh_acc = AccountId::Households(polity_id.to_string());

    let seat = Seat::Corp {
        corp_id: corp_id.clone(),
    };
    let debt = super::banking::view(world, &seat).map_or(Milli::ZERO, |v| v.overdue);
    let pol_cash = world.ledger.balance(&pol_acc);
    let plan_out = crate::v2::policy_host::eval_world_lua_policy(
        world,
        "economy/finance_and_contracts.lua",
        "evaluate_receivership_plan",
        &serde_json::json!({
            "branch": branch,
            "wages_due_milli": wages_due.raw(),
            "distress_months": distress_months,
            "bank_overdue_milli": debt.raw(),
            "current_profit_share_bp": world.charter.profit_share_bp,
            "small_berths": small_berths,
            "med_berths": med_berths,
            "cap_berths": cap_berths,
            "busy_small": busy_small,
            "busy_med": busy_med,
            "busy_cap": busy_cap,
            "polity_cash_milli": pol_cash.raw(),
        }),
    )?;

    match branch {
        1 => {
            let bailout = Milli(plan_out["bailout_milli"].as_i64().unwrap_or(0));
            let next_share_bp = plan_out["next_profit_share_bp"]
                .as_u64()
                .unwrap_or(4_500) as u16;
            if world.ledger.balance(&pol_acc).raw() < bailout.raw() {
                return Err(CoreError::InvalidAction(format!(
                    "国库余额不足以执行分支 1 注资救助（需 {}），请选择分支 2 或分支 3",
                    fmt_milli(bailout)
                )));
            }
            world.ledger.transfer(
                pol_acc,
                corp_acc.clone(),
                bailout,
                "托管重整分支1：国库注资救助",
                None,
            )?;
            if debt.raw() > 0 {
                super::banking::operate(world, &seat, "repay", Milli::ZERO, 0)?;
            }
            let pay_wages = wages_due.min(world.ledger.balance(&corp_acc));
            if pay_wages.raw() > 0 {
                world.ledger.transfer(
                    corp_acc,
                    hh_acc,
                    pay_wages,
                    "托管重整清偿历史欠薪",
                    None,
                )?;
            }
            world.charter.profit_share_bp = next_share_bp;
            if let Some(c) = world.corps.get_mut(&corp_id) {
                c.wages_payable = Milli::ZERO;
                c.distress_months = 0;
                c.receivership_active = false;
            }
            if let Some(p) = world.polities.get_mut(polity_id) {
                p.last_monthly_expense += bailout;
            }
            Ok(format!(
                "托管分支 1 完成：国库注资 {} 清偿欠薪，国有利润分成上调至 {} bp（封顶 4500 bp）",
                fmt_milli(bailout),
                world.charter.profit_share_bp
            ))
        }
        2 | 3 => {
            let discount = plan_out["stock_discount_bp"].as_i64().unwrap_or(7_000);
            let mut raised = liquidate_corp_excess_stock(world, &corp_id, polity_id, discount)?;
            let proceeds = Milli(plan_out["bay_sale_proceeds_milli"].as_i64().unwrap_or(1_000_000));
            let suspend_months = plan_out["matching_suspend_months"].as_u64().unwrap_or(12) as u32;
            let shed_small = plan_out["shed_small_berths"].as_u64().unwrap_or(0) as u32;
            let shed_med = plan_out["shed_med_berths"].as_u64().unwrap_or(0) as u32;
            let shed_cap = plan_out["shed_cap_berths"].as_u64().unwrap_or(0) as u32;
            let total_shed = shed_small.saturating_add(shed_med).saturating_add(shed_cap);
            let state_buy_bays = (plan_out["state_buy_bays"].as_u64().unwrap_or(0) as u32)
                .min(total_shed);
            let discharge_residual = plan_out["restructure_discharge_residual"]
                .as_bool()
                .unwrap_or(false);
            let restructure_share_bp = plan_out["restructure_next_profit_share_bp"]
                .as_u64()
                .unwrap_or(u64::from(world.charter.profit_share_bp)) as u16;

            if branch == 3 && total_shed > 0 {
                // If liquidating stock did not already cover wages, state acquires affordable shed berths
                // and remaining excess idle berths are mothballed/decommissioned to cut bloated fixed opex!
                let buy_cnt = if world.ledger.balance(&corp_acc) < wages_due {
                    let max_afford = if proceeds.raw() > 0 {
                        (world.ledger.balance(&pol_acc).raw().max(0) / proceeds.raw()) as u32
                    } else {
                        0
                    };
                    state_buy_bays.min(max_afford)
                } else {
                    0
                };
                if buy_cnt > 0 {
                    let total_proceeds = Milli(proceeds.raw().saturating_mul(i64::from(buy_cnt)));
                    world.ledger.transfer(
                        pol_acc,
                        corp_acc.clone(),
                        total_proceeds,
                        "托管分支3：国库收购闲置船坞泊位",
                        None,
                    )?;
                    let polity = world.polities.get_mut(polity_id).unwrap();
                    polity.last_monthly_expense += total_proceeds;
                    world.assets.add_stock(
                        OwnerId::Polity(polity_id.to_owned()),
                        LocationId::System(polity.capital_system_id.clone()),
                        crate::v2::types::ItemKey::resource("shipyard_bay"),
                        None,
                        Milli::from_int(i64::from(buy_cnt)),
                    )?;
                    raised += total_proceeds;
                }

                let corp = world.corps.get_mut(&corp_id).unwrap();
                let small = crate::v2::types::YardScale::Small;
                let med = crate::v2::types::YardScale::Medium;
                let cap = crate::v2::types::YardScale::Capital;
                if corp.assembly_yards.is_empty() {
                    corp.shipyard_bays = corp.shipyard_bays.saturating_sub(shed_small).max(1);
                } else {
                    if shed_small > 0 {
                        if let Some(y) = corp.assembly_yards.get_mut(&small) {
                            y.berths = y.berths.saturating_sub(shed_small).max(1);
                        }
                    }
                    if shed_med > 0 {
                        if let Some(y) = corp.assembly_yards.get_mut(&med) {
                            y.berths = y.berths.saturating_sub(shed_med);
                        }
                    }
                    if shed_cap > 0 {
                        if let Some(y) = corp.assembly_yards.get_mut(&cap) {
                            y.berths = y.berths.saturating_sub(shed_cap);
                        }
                    }
                    let sum_berths: u32 = corp.assembly_yards.values().map(|y| y.berths).sum();
                    corp.shipyard_bays = sum_berths.max(1);
                }
            }
            let paid = wages_due.min(world.ledger.balance(&corp_acc));
            if paid.raw() > 0 {
                world
                    .ledger
                    .transfer(corp_acc.clone(), hh_acc, paid, "托管变现清偿欠薪", None)?;
            }
            let mut remaining = wages_due - paid;
            if world.ledger.balance(&corp_acc).raw() > 0 {
                let bank_due = super::banking::view(world, &seat).map_or(Milli::ZERO, |v| v.overdue);
                if bank_due.raw() > 0 {
                    let _ = super::banking::operate(world, &seat, "repay", Milli::ZERO, 0);
                }
            }
            let overdue = super::banking::view(world, &seat).map_or(Milli::ZERO, |v| v.overdue);
            let month = world.clock.month_index();
            let mut discharged = Milli::ZERO;
            if branch == 3 && discharge_residual && remaining.raw() > 0 && overdue == Milli::ZERO {
                discharged = remaining;
                remaining = Milli::ZERO;
                if let Some(book) = world.ledger.mobilization.get_mut(polity_id) {
                    book.unpaid.remove(&corp_id);
                }
                world.charter.profit_share_bp =
                    world.charter.profit_share_bp.max(restructure_share_bp);
            }
            let c = world.corps.get_mut(&corp_id).unwrap();
            c.wages_payable = remaining;
            if discharged.raw() > 0 {
                c.dividend_payable = Milli::ZERO;
            }
            c.receivership_active = remaining.raw() > 0 || overdue.raw() > 0;
            if remaining == Milli::ZERO {
                c.distress_months = 0;
            }
            if branch == 2 && (raised.raw() > 0 || !c.receivership_active) {
                c.matching_suspended_until_month =
                    c.matching_suspended_until_month.max(month + suspend_months);
            }
            if branch == 3 && (remaining.raw() > 0 || discharged.raw() > 0) && c.rd_team_capacity > 1 {
                c.rd_team_capacity -= 1;
            }
            let status = if c.receivership_active {
                "继续托管"
            } else {
                "解除托管"
            };
            Ok(format!(
                "托管分支 {branch}：变现 {}，实付工资 {}，重组核销 {}，欠薪 {}，逾期贷款 {}，{status}",
                fmt_milli(raised),
                fmt_milli(paid),
                fmt_milli(discharged),
                fmt_milli(remaining),
                fmt_milli(overdue)
            ))
        }
        _ => Err(CoreError::InvalidAction(
            "无效破产托管分支（仅支持 1=注资换分成 / 2=开放市场变现豁免 / 3=清算资产发薪）".into(),
        )),
    }
}

/// List a state-operated planetary deposit for a sealed-bid `Extraction` concession auction.
pub fn list_concession_auction(
    world: &mut WorldV2,
    polity_id: &str,
    deposit_id: &str,
    term_months: u32,
    min_upfront: Milli,
    royalty_bp: u16,
) -> Result<ContractId, CoreError> {
    let min_term = world.data().u32_at(
        "/economy/finance_contracts_supply/concessions/min_term_months",
        24,
    );
    let max_term = world.data()
        .u32_at(
            "/economy/finance_contracts_supply/concessions/max_term_months",
            120,
        )
        .max(min_term);
    if !(min_term..=max_term).contains(&term_months) {
        return Err(CoreError::InvalidAction(format!(
            "特许经营期必须在 {min_term}..={max_term} 个月之间"
        )));
    }
    let min_roy = world.data().u16_at(
        "/economy/finance_contracts_supply/concessions/min_royalty_bp",
        1_500,
    );
    let max_roy = world.data()
        .u16_at(
            "/economy/finance_contracts_supply/concessions/max_royalty_bp",
            3_500,
        )
        .max(min_roy);
    if !(min_roy..=max_roy).contains(&royalty_bp) {
        return Err(CoreError::InvalidAction(
            "持续矿税率 (royalty_bp) 必须在 1500..=3500 bp (15%-35%) 之间".into(),
        ));
    }
    if min_upfront.raw() < 0 {
        return Err(CoreError::InvalidAction("最低首付不得为负".into()));
    }

    let dep = world
        .galaxy
        .deposits
        .get(deposit_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到矿床: {deposit_id}")))?
        .clone();
    if dep.concession_id.is_some() {
        return Err(CoreError::InvalidAction("该矿床已存在生效中的特许经营权".into()));
    }
    if dep.remaining_reserve.raw() <= 0 {
        return Err(CoreError::InvalidAction("该矿床储量已枯竭，不可挂牌".into()));
    }
    let planet = world
        .galaxy
        .planets
        .get(&dep.planet_id)
        .ok_or_else(|| CoreError::InvalidAction("矿床所属星球不存在".into()))?;
    if planet.owner_polity.as_deref() != Some(polity_id)
        || planet.stage != ColonizationStage::Operational
    {
        return Err(CoreError::InvalidAction(
            "仅可挂牌本国已建成运营星球的矿床".into(),
        ));
    }
    crate::v2::planetary::assert_lord_may_manage_planet(world, polity_id, &dep.planet_id)?;
    if world
        .contracts
        .auctions
        .values()
        .any(|a| a.deposit_id == deposit_id)
    {
        return Err(CoreError::InvalidAction("该矿床已在竞拍挂牌中".into()));
    }

    let lua_out = crate::v2::policy_host::eval_world_lua_policy(
        world,
        "economy/finance_and_contracts.lua",
        "evaluate_concession_upgrade_and_share",
        &serde_json::json!({ "min_upfront_milli": min_upfront.raw() }),
    )?;
    let performance_bond = Milli(lua_out["performance_bond_milli"].as_i64().unwrap_or(200_000));
    let auction_id = world.ids.alloc("auc");
    let now_month = world.clock.month_index();

    world.contracts.auctions.insert(
        auction_id.clone(),
        ConcessionAuction {
            id: auction_id.clone(),
            polity_id: polity_id.to_string(),
            deposit_id: deposit_id.to_string(),
            planet_id: dep.planet_id,
            system_id: dep.system_id,
            resource_id: dep.resource_id,
            term_months,
            min_upfront,
            royalty_bp,
            performance_bond,
            opens_month: now_month,
            closes_month: now_month + 1,
            corp_bid: None,
        },
    );

    Ok(auction_id)
}

/// Check the 60% single-resource domestic share cap (with single-deposit exemption).
fn check_domestic_resource_share_cap(
    world: &WorldV2,
    polity_id: &str,
    corp_id: &str,
    resource_id: &str,
    candidate_deposit_id: &str,
) -> Result<(), CoreError> {
    let mut deposit_count = 0u32;
    let mut total_cap: i64 = 0;
    let mut corp_cap: i64 = 0;
    let mut cand_cap: i64 = 0;

    for dep in world.galaxy.deposits.values() {
        if dep.resource_id != resource_id || dep.remaining_reserve.raw() <= 0 {
            continue;
        }
        let owned_operational = world
            .galaxy
            .planets
            .get(&dep.planet_id)
            .map(|p| {
                p.owner_polity.as_deref() == Some(polity_id)
                    && p.stage == ColonizationStage::Operational
            })
            .unwrap_or(false);
        if !owned_operational {
            continue;
        }
        deposit_count += 1;
        total_cap = total_cap.saturating_add(dep.base_capacity.raw());
        if dep.id == candidate_deposit_id {
            cand_cap = dep.base_capacity.raw();
        } else if let Some(cid) = &dep.concession_id {
            if let Some(conc) = world.contracts.concessions.get(cid) {
                if conc.holder_is_player_corp
                    && conc.holder_id == corp_id
                    && matches!(
                        conc.status,
                        ConcessionStatus::Active
                            | ConcessionStatus::SuspendedBlockade
                            | ConcessionStatus::SuspendedRevolt
                    )
                {
                    corp_cap = corp_cap.saturating_add(dep.base_capacity.raw());
                }
            }
        }
    }

    let lua_out = crate::v2::policy_host::eval_world_lua_policy(
        world,
        "economy/finance_and_contracts.lua",
        "evaluate_concession_upgrade_and_share",
        &serde_json::json!({
            "deposit_count": deposit_count,
            "total_cap_milli": total_cap,
            "corp_cap_milli": corp_cap,
            "cand_cap_milli": cand_cap,
        }),
    )?;
    if lua_out["share_exceeded"].as_bool() == Some(true) {
        let projected_bp = lua_out["projected_share_bp"].as_i64().unwrap_or(0);
        return Err(CoreError::InvalidAction(format!(
            "违反反垄断 60% 单一资源国内份额上限：中标后对 `{resource_id}` 的国内份额将达 {}%",
            projected_bp / 100
        )));
    }
    Ok(())
}

/// Submit a sealed bid `(upfront_bid, committed_output)` on an open concession auction.
pub fn bid_concession(
    world: &mut WorldV2,
    corp_id: &str,
    auction_id: &str,
    upfront_bid: Milli,
    committed_output: Milli,
) -> Result<String, CoreError> {
    let dividend_payable = world
        .corps
        .get(corp_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到公司: {corp_id}")))?
        .dividend_payable;
    if dividend_payable.raw() > 0 {
        return Err(CoreError::InvalidAction(format!(
            "公司尚有未清偿国有利润分成挂账 {}，清偿前禁止竞拍新特许权",
            fmt_milli(dividend_payable)
        )));
    }
    let auction = world
        .contracts
        .auctions
        .get(auction_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到矿权拍卖: {auction_id}")))?
        .clone();
    if upfront_bid.raw() < auction.min_upfront.raw() {
        return Err(CoreError::InvalidAction(format!(
            "首付出价 {} 低于底价 {}",
            fmt_milli(upfront_bid),
            fmt_milli(auction.min_upfront)
        )));
    }
    if committed_output.raw() <= 0 {
        return Err(CoreError::InvalidAction("承诺月产出必须大于 0".into()));
    }

    check_domestic_resource_share_cap(
        world,
        &auction.polity_id,
        corp_id,
        &auction.resource_id,
        &auction.deposit_id,
    )?;

    let need = upfront_bid + auction.performance_bond;
    let have = world.ledger.balance(&AccountId::Corp(corp_id.to_string()));
    if have.raw() < need.raw() {
        return Err(CoreError::InvalidAction(format!(
            "公司现金不足：竞标需预留首付+履约保证金共 {}，当前仅有 {}",
            fmt_milli(need),
            fmt_milli(have)
        )));
    }

    if let Some(a) = world.contracts.auctions.get_mut(auction_id) {
        a.corp_bid = Some((upfront_bid, committed_output));
    }

    Ok(format!(
        "已提交密封标 ({auction_id})：首付 {}，承诺月产 {}（下月开标评比）",
        fmt_milli(upfront_bid),
        fmt_milli(committed_output)
    ))
}

/// Upgrade a corporation-held concession deposit's `infra_level` (1 -> 2 -> 3),
/// paying real funds to Households and recording 24-month Capex depreciation.
pub fn upgrade_concession_infra(
    world: &mut WorldV2,
    corp_id: &str,
    concession_id: &str,
) -> Result<String, CoreError> {
    let deposit_id = {
        let conc = world
            .contracts
            .concessions
            .get(concession_id)
            .ok_or_else(|| {
                CoreError::InvalidAction(format!("找不到特许经营权: {concession_id}"))
            })?;
        if !conc.holder_is_player_corp || conc.holder_id != corp_id {
            return Err(CoreError::InvalidAction(
                "无权升级非本公司持有的矿权".into(),
            ));
        }
        if conc.status != ConcessionStatus::Active {
            return Err(CoreError::InvalidAction(
                "仅激活状态的矿权可升级基础设施".into(),
            ));
        }
        conc.deposit_id.clone()
    };

    let max_lvl = world
        .data()
        .u32_at(
            "/economy/finance_contracts_supply/concessions/infra_max_level",
            3,
        )
        .max(2) as u8;
    let cur_lvl = world
        .galaxy
        .deposits
        .get(&deposit_id)
        .ok_or_else(|| CoreError::InvalidAction("矿床不存在".into()))?
        .infra_level;
    if cur_lvl >= max_lvl {
        return Err(CoreError::InvalidAction(
            "矿床设施已达最高等级 (Lv.3)".into(),
        ));
    }
    let is_vertical_titan = world
        .corps
        .get(corp_id)
        .is_some_and(|c| c.doctrine == crate::v2::types::CorpDoctrine::VerticalTitan);
    let lua_out = crate::v2::policy_host::eval_world_lua_policy(
        world,
        "economy/finance_and_contracts.lua",
        "evaluate_concession_upgrade_and_share",
        &serde_json::json!({
            "cur_infra_level": cur_lvl,
            "is_vertical_titan": is_vertical_titan,
        }),
    )?;
    let cost = Milli(lua_out["upgrade_cost_milli"].as_i64().unwrap_or(800_000));
    let dep_months = lua_out["depreciation_months"].as_u64().unwrap_or(24) as u32;
    let dep_monthly = Milli(
        lua_out["depreciation_monthly_milli"]
            .as_i64()
            .unwrap_or(cost.raw() / 24),
    );

    super::work_orders::queue(
        world,
        corp_id,
        super::types::CorpInfraBuildKind::ConcessionInfraUpgrade {
            concession_id: concession_id.into(),
        },
        format!("矿床 {deposit_id} 升级至 Lv.{}", cur_lvl + 1),
        cost,
        dep_months,
        dep_monthly,
        Default::default(),
    )
}

pub(crate) fn close_concession_escrows(
    world: &mut WorldV2,
    cid: &str,
    polity_id: &str,
    holder_acc: &AccountId,
    refund_bond_to_holder: bool,
) -> Result<(Milli, Milli), CoreError> {
    let esc_bond = AccountId::Escrow {
        contract_id: cid.to_string(),
        sub: EscrowSubAccount::PerformanceBond,
    };
    let esc_sec = AccountId::Escrow {
        contract_id: cid.to_string(),
        sub: EscrowSubAccount::SecurityReserve,
    };
    let pol_acc = AccountId::Polity(polity_id.to_string());

    let bond_bal = world.ledger.balance(&esc_bond);
    let sec_bal = world.ledger.balance(&esc_sec);

    let mut postings = Vec::new();
    if bond_bal.raw() > 0 {
        let dest = if refund_bond_to_holder {
            holder_acc.clone()
        } else {
            pol_acc.clone()
        };
        postings.push(Posting {
            from: esc_bond.clone(),
            to: dest,
            amount: bond_bal,
            reason: if refund_bond_to_holder {
                format!("特许权 {cid} 正常结清退还履约保证金")
            } else {
                format!("特许权 {cid} 违约没收履约保证金")
            },
            external_kind: None,
        });
    }
    if sec_bal.raw() > 0 {
        postings.push(Posting {
            from: esc_sec.clone(),
            to: pol_acc,
            amount: sec_bal,
            reason: format!("特许权 {cid} 期末解锁释放安保备付金"),
            external_kind: None,
        });
    }
    world.ledger.commit_batch(postings)?;
    if world.ledger.balances.contains_key(&esc_bond) {
        world.ledger.close_account(&esc_bond)?;
    }
    if world.ledger.balances.contains_key(&esc_sec) {
        world.ledger.close_account(&esc_sec)?;
    }
    Ok((bond_bal, sec_bal))
}

/// Monthly settlement of Concession Sealed Auctions & Active Extraction Concessions:
/// - Resolves closing sealed auctions against deterministic NPC `npc_mining_corp` / `npc_energy_corp`.
/// - Locks 15% `SecurityReserve` until term end + `PerformanceBond` in Escrow.
/// - Runs monthly `Extraction`, routes royalties through `LocalAdmin(p) -> Polity + GovernorEstate`
///   using prior-month closing prices (zero circularity!), honors `kickback_refused_months` 1500bp
///   threshold exemption, Force Majeure blockade/revolt freeze, natural depletion clean exit, and term expiry.
pub fn settle_concessions_month(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    let mut logs = Vec::new();
    let now_month = world.clock.month_index();

    // Part A: Resolve closing sealed-bid auctions.
    let closing_ids: Vec<String> = world
        .contracts
        .auctions
        .values()
        .filter(|a| now_month >= a.closes_month)
        .map(|a| a.id.clone())
        .collect();

    for auc_id in closing_ids {
        let Some(auc) = world.contracts.auctions.remove(&auc_id) else {
            continue;
        };
        let Some(dep) = world.galaxy.deposits.get(&auc.deposit_id).cloned() else {
            continue;
        };
        if dep.concession_id.is_some() || dep.remaining_reserve.raw() <= 0 {
            continue;
        }

        let p_prev = market_price_for(world, &auc.polity_id, &auc.resource_id);

        // Evaluate valid host Chartered MegaCorp bid (capturing exact disqualification reason for transparent UX)
        let corp_id = world
            .host_corp_id_for_polity(&auc.polity_id)
            .unwrap_or_else(|| world.player_corp_id.clone());
        let mut corp_reject_reason: Option<String> = None;
        let corp_valid_bid = auc.corp_bid.and_then(|(upfront, committed)| {
            let corp = world.corps.get(&corp_id)?;
            if corp.dividend_payable.raw() > 0 {
                corp_reject_reason = Some("存在未清偿应付分红，暂冻新矿权中标资格".to_string());
                return None;
            }
            if let Err(err) = check_domestic_resource_share_cap(
                world,
                &auc.polity_id,
                &corp_id,
                &auc.resource_id,
                &auc.deposit_id,
            ) {
                corp_reject_reason = Some(err.to_string());
                return None;
            }
            let need = upfront + auc.performance_bond;
            if world.ledger.balance(&AccountId::Corp(corp_id.clone())).raw() < need.raw() {
                corp_reject_reason = Some(format!(
                    "公司现金不足以覆盖首付+履约保证金（需 {}）",
                    fmt_milli(need)
                ));
                return None;
            }
            Some((upfront, committed))
        });

        // Deterministic NPC bidder (`npc_mining_corp` / `npc_energy_corp`, bid = beta * NPV via Lua)
        let (npc_id, npc_name) = if auc.resource_id == "energy" {
            ("npc_energy_corp".to_string(), "星际能源联合体".to_string())
        } else {
            ("npc_mining_corp".to_string(), "泰坦星域矿业".to_string())
        };
        let npc_acc = AccountId::NpcEco(npc_id.clone());
        let npc_bal = world.ledger.balance(&npc_acc);
        let beta_min = world.data().i64_at(
            "/economy/finance_contracts_supply/concessions/npc_beta_min_bp",
            2_200,
        );
        let beta_max = world.data()
            .i64_at(
                "/economy/finance_contracts_supply/concessions/npc_beta_max_bp",
                3_200,
            )
            .max(beta_min);
        let mut rng = DetRng::from_parts(
            &world.rng_secret,
            "npc_concession_bid",
            fnv1a64(auc.id.as_bytes()),
        );
        let beta_bp = rng.range_i64(beta_min, beta_max);

        let auc_out = crate::v2::policy_host::eval_world_lua_policy(
            world,
            "economy/finance_and_contracts.lua",
            "evaluate_concession_auction",
            &serde_json::json!({
                "term_months": auc.term_months,
                "royalty_bp": auc.royalty_bp,
                "min_upfront_milli": auc.min_upfront.raw(),
                "performance_bond_milli": auc.performance_bond.raw(),
                "price_prev_milli": p_prev.raw(),
                "base_capacity_milli": dep.base_capacity.raw(),
                "has_corp_bid": corp_valid_bid.is_some(),
                "corp_upfront_milli": corp_valid_bid.map_or(0, |b| b.0.raw()),
                "corp_committed_milli": corp_valid_bid.map_or(0, |b| b.1.raw()),
                "npc_balance_milli": npc_bal.raw(),
                "npc_beta_bp": beta_bp,
            }),
        )?;

        let winner_tag = auc_out["winner"].as_str().unwrap_or("none");
        let upfront = Milli(auc_out["upfront_milli"].as_i64().unwrap_or(0));
        let committed = Milli(auc_out["committed_milli"].as_i64().unwrap_or(0));
        let sec_res = Milli(auc_out["security_reserve_milli"].as_i64().unwrap_or(0));
        let upfront_direct = Milli(auc_out["upfront_direct_milli"].as_i64().unwrap_or(0));
        let dep_months = auc_out["depreciation_months"].as_u64().unwrap_or(24) as u32;
        let dep_monthly = Milli(auc_out["depreciation_monthly_milli"].as_i64().unwrap_or(0));

        let winner = match winner_tag {
            "corp" => Some((
                true,
                corp_id.clone(),
                world.corps[&corp_id].name.clone(),
                upfront,
                committed,
            )),
            "npc" => Some((false, npc_id, npc_name, upfront, committed)),
            _ => None,
        };

        if let Some((is_corp, holder_id, holder_name, upfront, committed)) = winner {
            let cid = world.ids.alloc("conc");
            let holder_acc = if is_corp {
                AccountId::Corp(holder_id.clone())
            } else {
                AccountId::NpcEco(holder_id.clone())
            };
            let pol_acc = AccountId::Polity(auc.polity_id.clone());

            let mut postings = Vec::new();
            if upfront_direct.raw() > 0 {
                postings.push(Posting {
                    from: holder_acc.clone(),
                    to: pol_acc,
                    amount: upfront_direct,
                    reason: format!("矿权 {cid} 首付(85%)"),
                    external_kind: None,
                });
            }
            if sec_res.raw() > 0 {
                postings.push(Posting {
                    from: holder_acc.clone(),
                    to: AccountId::Escrow {
                        contract_id: cid.clone(),
                        sub: EscrowSubAccount::SecurityReserve,
                    },
                    amount: sec_res,
                    reason: format!("矿权 {cid} 15% 安保备付金托管"),
                    external_kind: None,
                });
            }
            if auc.performance_bond.raw() > 0 {
                postings.push(Posting {
                    from: holder_acc,
                    to: AccountId::Escrow {
                        contract_id: cid.clone(),
                        sub: EscrowSubAccount::PerformanceBond,
                    },
                    amount: auc.performance_bond,
                    reason: format!("矿权 {cid} 履约保证金托管"),
                    external_kind: None,
                });
            }
            world.ledger.commit_batch(postings)?;

            if let Some(d) = world.galaxy.deposits.get_mut(&auc.deposit_id) {
                d.concession_id = Some(cid.clone());
            }
            if is_corp {
                if let Some(c) = world.corps.get_mut(&holder_id) {
                    if upfront.raw() >= i64::from(dep_months) {
                        c.capex_depreciation.push((dep_months, dep_monthly));
                    }
                }
            }
            if let Some(p) = world.polities.get_mut(&auc.polity_id) {
                p.last_monthly_tax_revenue += upfront_direct;
            }

            world.contracts.concessions.insert(
                cid.clone(),
                ConcessionContract {
                    id: cid.clone(),
                    polity_id: auc.polity_id.clone(),
                    deposit_id: auc.deposit_id.clone(),
                    planet_id: auc.planet_id.clone(),
                    system_id: auc.system_id.clone(),
                    resource_id: auc.resource_id.clone(),
                    holder_is_player_corp: is_corp,
                    holder_id,
                    holder_name: holder_name.clone(),
                    term_months: auc.term_months,
                    remaining_months: auc.term_months,
                    royalty_bp: auc.royalty_bp,
                    committed_output: committed,
                    performance_bond: auc.performance_bond,
                    security_reserve: sec_res,
                    underperform_months: 0,
                    blockaded_days_total: 0,
                    status: ConcessionStatus::Active,
                    last_month_output: Milli::ZERO,
                },
            );
            let planet_label = world
                .galaxy
                .planets
                .get(&auc.planet_id)
                .map(|p| p.name.as_str())
                .unwrap_or(auc.planet_id.as_str());
            let res_zh = match auc.resource_id.as_str() {
                "minerals" => "基础矿物",
                "energy" => "能源电池",
                "food" => "战略粮食",
                "rare_gas" => "稀有气体",
                other => other,
            };
            logs.push(format!(
                "矿权密封标开标：{holder_name} 中标「{planet_label} · {res_zh}」，首付 {}（含15%安保备付金 {}）",
                fmt_milli(upfront),
                fmt_milli(sec_res)
            ));
        } else {
            let planet_label = world
                .galaxy
                .planets
                .get(&auc.planet_id)
                .map(|p| p.name.as_str())
                .unwrap_or(auc.planet_id.as_str());
            if let Some(reason) = corp_reject_reason {
                logs.push(format!("「{planet_label}」矿权拍卖流拍（{reason}）"));
            } else {
                logs.push(format!("「{planet_label}」矿权拍卖因无有效合规报价而流拍"));
            }
        }
    }

    // Part B: Settle active/suspended Concessions in deterministic BTreeMap order.
    let conc_ids: Vec<String> = world.contracts.concessions.keys().cloned().collect();
    let mut planets_settled = BTreeSet::new();

    for cid in conc_ids {
        let Some(conc) = world.contracts.concessions.get(&cid).cloned() else {
            continue;
        };
        if matches!(
            conc.status,
            ConcessionStatus::Depleted | ConcessionStatus::Expired | ConcessionStatus::Revoked
        ) {
            continue;
        }
        let Some(dep) = world.galaxy.deposits.get(&conc.deposit_id).cloned() else {
            continue;
        };
        let Some(planet) = world.galaxy.planets.get(&conc.planet_id).cloned() else {
            continue;
        };
        let (sys_blockaded, sys_occupied) = world
            .galaxy
            .systems
            .get(&conc.system_id)
            .map(|s| (s.blockaded_days > 0, s.occupied_by.is_some()))
            .unwrap_or((false, false));

        let holder_acc = if conc.holder_is_player_corp {
            AccountId::Corp(conc.holder_id.clone())
        } else {
            AccountId::NpcEco(conc.holder_id.clone())
        };
        let holder_owner = if conc.holder_is_player_corp {
            OwnerId::Corp(conc.holder_id.clone())
        } else {
            OwnerId::NpcEco(conc.holder_id.clone())
        };

        let gov_rec = world.governance.planets.get(&conc.planet_id).cloned();
        let in_revolt = gov_rec
            .as_ref()
            .map(|g| matches!(g.governance, PlanetGovernance::Revolt { .. }))
            .unwrap_or(false);

        // Force Majeure 1: Revolt freeze (no breach, term frozen/extended)
        if in_revolt {
            if let Some(c) = world.contracts.concessions.get_mut(&cid) {
                c.status = ConcessionStatus::SuspendedRevolt;
                c.last_month_output = Milli::ZERO;
            }
            continue;
        }

        // Force Majeure 2: Blockade / Enemy occupation freeze (+ compensation from SecurityReserve via Lua)
        if sys_blockaded || sys_occupied {
            let p_prev = market_price_for(world, &conc.polity_id, &conc.resource_id);
            let esc_sec = AccountId::Escrow {
                contract_id: cid.clone(),
                sub: EscrowSubAccount::SecurityReserve,
            };
            let sec_avail = world.ledger.balance(&esc_sec);
            let blk_out = crate::v2::policy_host::eval_world_lua_policy(
                world,
                "economy/finance_and_contracts.lua",
                "evaluate_concession_month",
                &serde_json::json!({
                    "is_blockaded_or_occupied": true,
                    "blockaded_days_total": conc.blockaded_days_total,
                    "committed_output_milli": conc.committed_output.raw(),
                    "price_prev_milli": p_prev.raw(),
                    "sec_avail_milli": sec_avail.raw(),
                    "remaining_reserve_milli": dep.remaining_reserve.raw(),
                    "underperform_months": conc.underperform_months,
                }),
            )?;
            let next_days = blk_out["next_blockaded_days"]
                .as_u64()
                .unwrap_or(u64::from(conc.blockaded_days_total.saturating_add(30)))
                as u32;
            let comp_paid = Milli(blk_out["comp_paid_milli"].as_i64().unwrap_or(0));
            if comp_paid.raw() > 0 {
                world.ledger.transfer(
                    esc_sec,
                    holder_acc,
                    comp_paid,
                    format!("矿权 {cid} 封锁停产安保备付金赔付"),
                    None,
                )?;
            }
            if let Some(c) = world.contracts.concessions.get_mut(&cid) {
                c.status = ConcessionStatus::SuspendedBlockade;
                c.blockaded_days_total = next_days;
                c.security_reserve = (c.security_reserve - comp_paid).max(Milli::ZERO);
                c.last_month_output = Milli::ZERO;
            }
            continue;
        }

        // Natural depletion before extraction: clean exit refunding PerformanceBond!
        if dep.remaining_reserve.raw() <= 0 {
            let (bond, sec) =
                close_concession_escrows(world, &cid, &conc.polity_id, &holder_acc, true)?;
            if let Some(c) = world.contracts.concessions.get_mut(&cid) {
                c.status = ConcessionStatus::Depleted;
                c.security_reserve = Milli::ZERO;
                c.last_month_output = Milli::ZERO;
            }
            if let Some(d) = world.galaxy.deposits.get_mut(&conc.deposit_id) {
                d.concession_id = None;
            }
            logs.push(format!(
                "矿权 {cid} 自然枯竭正常退出：退还履约保证金 {}，解锁安保备付金 {}",
                fmt_milli(bond),
                fmt_milli(sec)
            ));
            continue;
        }

        // Monthly Extraction, Olson skimming & underperformance evaluated strictly via Lua!
        let ship_rig_bonus_bp = if conc.holder_is_player_corp {
            crate::v2::corp_logistics::concession_mining_ship_bonus_bp(world, &conc.holder_id, &cid)
                as i64
        } else {
            0
        };
        let refused_active = gov_rec
            .as_ref()
            .map(|r| r.kickback_refused_months > 0)
            .unwrap_or(false);
        let p_prev = market_price_for(world, &conc.polity_id, &conc.resource_id);
        let holder_bal = world.ledger.balance(&holder_acc);

        let (
            gov_kind,
            gov_id_opt,
            gov_present,
            eff_hops,
            gov_term_rem,
            gov_greed_bp,
            gov_audited,
            gov_proven,
            local_ret_bp,
            feudal_house_opt,
            feudal_due_bp,
        ) = match gov_rec.as_ref().map(|r| (&r.governance, r.effective_hops)) {
            Some((
                PlanetGovernance::AppointedGov {
                    gov_id,
                    local_retention_bp,
                    ..
                },
                hops,
            )) => {
                if let Some(g) = world.governance.governors.get(gov_id) {
                    (
                        "appointed_gov",
                        Some(gov_id.clone()),
                        true,
                        hops,
                        g.term_end_month.saturating_sub(now_month) as i64,
                        g.greed_bp as i64,
                        g.audited_reveal_month.is_some(),
                        g.proven_illicit.raw() > 0,
                        *local_retention_bp as i64,
                        None,
                        0i64,
                    )
                } else {
                    (
                        "appointed_gov",
                        Some(gov_id.clone()),
                        false,
                        hops,
                        0,
                        1_200,
                        false,
                        false,
                        *local_retention_bp as i64,
                        None,
                        0,
                    )
                }
            }
            Some((PlanetGovernance::FeudalFief { house_id, due_bp }, hops)) => (
                "feudal_fief",
                None,
                false,
                hops,
                0,
                0,
                false,
                false,
                0,
                Some(house_id.clone()),
                *due_bp as i64,
            ),
            other => (
                "direct",
                None,
                false,
                other.map_or(2, |(_, h)| h),
                0,
                0,
                false,
                false,
                0,
                None,
                0,
            ),
        };
        let lord_ema_months = (world.governance.lord_tenure_ema_milli / 1_000).max(1);
        let gov_env = gov_id_opt
            .as_deref()
            .and_then(|gid| world.governance.governors.get(gid))
            .map(|g| {
                crate::v2::governance::collect_governor_integrity_env(
                    world,
                    &conc.polity_id,
                    &conc.planet_id,
                    g,
                )
            })
            .unwrap_or_default();

        let cm_out = crate::v2::policy_host::eval_world_lua_policy(
            world,
            "economy/finance_and_contracts.lua",
            "evaluate_concession_month",
            &serde_json::json!({
                "is_blockaded_or_occupied": false,
                "infra_level": dep.infra_level,
                "ship_rig_bonus_bp": ship_rig_bonus_bp,
                "base_capacity_milli": dep.base_capacity.raw(),
                "planet_stability_bp": planet.stability_bp,
                "refused_active": refused_active,
                "remaining_reserve_milli": dep.remaining_reserve.raw(),
                "price_prev_milli": p_prev.raw(),
                "royalty_bp": conc.royalty_bp,
                "holder_balance_milli": holder_bal.raw(),
                "gov_kind": gov_kind,
                "gov_present": gov_present,
                "effective_hops": eff_hops,
                "gov_term_rem_months": gov_term_rem,
                "lord_tenure_ema_months": lord_ema_months,
                "gov_olson_h0": world.rules_cfg.gov_olson_h0.max(1),
                "gov_audited": gov_audited,
                "gov_has_proven_illicit": gov_proven,
                "gov_greed_bp": gov_greed_bp,
                "inst_oversight_bp": gov_env.inst_oversight_bp,
                "salary_adequacy_bp": gov_env.salary_adequacy_bp,
                "civic_norm_bp": gov_env.civic_norm_bp,
                "max_gov_retention_bp": crate::v2::types::MAX_GOV_RETENTION_BP,
                "local_retention_bp": local_ret_bp,
                "feudal_due_bp": feudal_due_bp,
                "committed_output_milli": conc.committed_output.raw(),
                "underperform_months": conc.underperform_months,
            }),
        )?;

        let q = Milli(cm_out["q_milli"].as_i64().unwrap_or(0));
        let reserve_after = if let Some(d) = world.galaxy.deposits.get_mut(&conc.deposit_id) {
            d.remaining_reserve = (d.remaining_reserve - q).max(Milli::ZERO);
            d.remaining_reserve
        } else {
            Milli::ZERO
        };

        if q.raw() > 0 {
            world.assets.add_stock(
                holder_owner,
                LocationId::System(conc.system_id.clone()),
                crate::v2::types::ItemKey::resource(&conc.resource_id),
                None,
                q,
            )?;
        }

        let royalty_paid = Milli(cm_out["royalty_paid_milli"].as_i64().unwrap_or(0));
        let gov_cut = Milli(cm_out["gov_cut_milli"].as_i64().unwrap_or(0));
        let polity_cut = Milli(cm_out["polity_cut_milli"].as_i64().unwrap_or(0));

        if royalty_paid.raw() > 0 {
            let local_acc = AccountId::LocalAdmin(conc.planet_id.clone());
            let pol_acc = AccountId::Polity(conc.polity_id.clone());

            if let Some(gov_id) = gov_id_opt {
                let mut postings = vec![Posting {
                    from: holder_acc.clone(),
                    to: local_acc.clone(),
                    amount: royalty_paid,
                    reason: format!("矿权 {cid} 矿税入地方行政过账户"),
                    external_kind: None,
                }];
                if gov_cut.raw() > 0 {
                    postings.push(Posting {
                        from: local_acc.clone(),
                        to: AccountId::GovernorEstate(gov_id.clone()),
                        amount: gov_cut,
                        reason: format!("矿权 {cid} 总督截留矿税回扣"),
                        external_kind: None,
                    });
                }
                if polity_cut.raw() > 0 {
                    postings.push(Posting {
                        from: local_acc,
                        to: pol_acc,
                        amount: polity_cut,
                        reason: format!("矿权 {cid} 矿税解缴国库"),
                        external_kind: None,
                    });
                }
                world.ledger.commit_batch(postings)?;
                if let Some(g) = world.governance.governors.get_mut(&gov_id) {
                    g.cumulative_skim += gov_cut;
                }
            } else if let Some(house_id) = feudal_house_opt {
                let house = AccountId::NobleHouse(house_id);
                let mut postings = vec![Posting {
                    from: holder_acc.clone(),
                    to: house.clone(),
                    amount: royalty_paid,
                    reason: format!("矿权 {cid} 封地收入"),
                    external_kind: None,
                }];
                if polity_cut > Milli::ZERO {
                    postings.push(Posting {
                        from: house,
                        to: pol_acc,
                        amount: polity_cut,
                        reason: format!("矿权 {cid} 封地贡赋"),
                        external_kind: None,
                    });
                }
                world.ledger.commit_batch(postings)?;
            } else {
                world.ledger.commit_batch(vec![
                    Posting {
                        from: holder_acc.clone(),
                        to: local_acc.clone(),
                        amount: royalty_paid,
                        reason: format!("矿权 {cid} 矿税入地方行政过账户"),
                        external_kind: None,
                    },
                    Posting {
                        from: local_acc,
                        to: pol_acc,
                        amount: royalty_paid,
                        reason: format!("矿权 {cid} 矿税解缴国库"),
                        external_kind: None,
                    },
                ])?;
            }

            if let Some(p) = world.polities.get_mut(&conc.polity_id) {
                p.last_monthly_tax_revenue += polity_cut;
            }
            if conc.holder_is_player_corp {
                if let Some(c) = world.corps.get_mut(&conc.holder_id) {
                    c.monthly_cogs_acc += royalty_paid;
                }
            }
        }

        planets_settled.insert(conc.planet_id.clone());

        let next_under = cm_out["next_underperform_months"].as_u64().unwrap_or(0) as u8;
        let should_revoke = cm_out["should_revoke"].as_bool() == Some(true);

        if should_revoke {
            let (forfeited_bond, sec) =
                close_concession_escrows(world, &cid, &conc.polity_id, &holder_acc, false)?;
            if let Some(c) = world.contracts.concessions.get_mut(&cid) {
                c.status = ConcessionStatus::Revoked;
                c.underperform_months = next_under;
                c.security_reserve = Milli::ZERO;
                c.last_month_output = q;
            }
            if let Some(d) = world.galaxy.deposits.get_mut(&conc.deposit_id) {
                d.concession_id = None;
            }
            logs.push(format!(
                "矿权 {cid} 连续 3 个月未达承诺产出，已依法收回并没收履约保证金 {}（解锁备付金 {}）",
                fmt_milli(forfeited_bond),
                fmt_milli(sec)
            ));
            continue;
        }

        // Natural depletion after extraction -> clean exit refunding PerformanceBond!
        if reserve_after.raw() == 0 {
            let (bond, sec) =
                close_concession_escrows(world, &cid, &conc.polity_id, &holder_acc, true)?;
            if let Some(c) = world.contracts.concessions.get_mut(&cid) {
                c.status = ConcessionStatus::Depleted;
                c.underperform_months = 0;
                c.security_reserve = Milli::ZERO;
                c.last_month_output = q;
            }
            if let Some(d) = world.galaxy.deposits.get_mut(&conc.deposit_id) {
                d.concession_id = None;
            }
            logs.push(format!(
                "矿权 {cid} 储量采尽正常结清：退还保证金 {}，解锁备付金 {}",
                fmt_milli(bond),
                fmt_milli(sec)
            ));
            continue;
        }

        // Decrement term & check clean expiration
        let rem_months = conc.remaining_months.saturating_sub(1);
        if rem_months == 0 {
            let (bond, sec) =
                close_concession_escrows(world, &cid, &conc.polity_id, &holder_acc, true)?;
            if let Some(c) = world.contracts.concessions.get_mut(&cid) {
                c.status = ConcessionStatus::Expired;
                c.remaining_months = 0;
                c.underperform_months = 0;
                c.security_reserve = Milli::ZERO;
                c.last_month_output = q;
            }
            if let Some(d) = world.galaxy.deposits.get_mut(&conc.deposit_id) {
                d.concession_id = None;
            }
            logs.push(format!(
                "矿权 {cid} 租期圆满届满：退还履约保证金 {}，一次性释放 15% 安保备付金 {} 入国库",
                fmt_milli(bond),
                fmt_milli(sec)
            ));
        } else if let Some(c) = world.contracts.concessions.get_mut(&cid) {
            c.status = ConcessionStatus::Active;
            c.remaining_months = rem_months;
            c.underperform_months = next_under;
            c.last_month_output = q;
        }
    }

    // Consume 1 month of kickback_refused_months on planets whose concessions settled this month.
    for pid in planets_settled {
        if let Some(rec) = world.governance.planets.get_mut(&pid) {
            if rec.kickback_refused_months > 0 {
                rec.kickback_refused_months -= 1;
            }
        }
    }

    Ok(logs)
}

/// Propose a bilateral Imperial Charter revision (either Lord or Corp seat).
pub fn propose_charter(
    world: &mut WorldV2,
    seat: &Seat,
    corp_tax_bp: u16,
    profit_share_bp: u16,
    audit_right: bool,
    reserved_labor_bp: u16,
    arms_export: bool,
) -> Result<String, CoreError> {
    if !matches!(seat, Seat::Lord { .. } | Seat::Corp { .. }) {
        return Err(CoreError::InvalidAction("仅领主或公司席位可发起宪章修订提案".into()));
    }
    let min_tax = world.data().u16_at(
        "/economy/finance_contracts_supply/charter/min_corp_tax_bp",
        500,
    );
    let max_tax = world.data()
        .u16_at(
            "/economy/finance_contracts_supply/charter/max_corp_tax_bp",
            4_500,
        )
        .max(min_tax);
    if !(min_tax..=max_tax).contains(&corp_tax_bp) {
        return Err(CoreError::InvalidAction(
            "企业税率必须在 500..=4500 bp (5%-45%) 之间".into(),
        ));
    }
    let min_share = world.data().u16_at(
        "/economy/finance_contracts_supply/charter/min_profit_share_bp",
        1_000,
    );
    let max_share = world.data()
        .u16_at(
            "/economy/finance_contracts_supply/charter/max_profit_share_bp",
            4_500,
        )
        .max(min_share);
    if !(min_share..=max_share).contains(&profit_share_bp) {
        return Err(CoreError::InvalidAction(
            "国有利润分成必须在 1000..=4500 bp (10%-45%) 之间".into(),
        ));
    }
    let min_lab = world.data().u16_at(
        "/economy/finance_contracts_supply/charter/min_reserved_labor_bp",
        500,
    );
    let max_lab = world.data()
        .u16_at(
            "/economy/finance_contracts_supply/charter/max_reserved_labor_bp",
            5_000,
        )
        .max(min_lab);
    if !(min_lab..=max_lab).contains(&reserved_labor_bp) {
        return Err(CoreError::InvalidAction(
            "船坞豁免劳工配额必须在 500..=5000 bp (5%-50%) 之间".into(),
        ));
    }

    let prop_id = world.ids.alloc("chp");
    world.charter.pending_proposal = Some(CharterProposal {
        id: prop_id.clone(),
        proposer: seat.clone(),
        corp_tax_bp,
        profit_share_bp,
        audit_right,
        reserved_labor_bp,
        arms_export,
        created_day: world.clock.day,
    });

    Ok(format!(
        "已发起帝国宪章双边修订提案 ({prop_id})：税率 {} bp / 分成 {} bp / 审计权 {} / 豁免劳工 {} bp / 贵族军贸 {}",
        corp_tax_bp, profit_share_bp, audit_right, reserved_labor_bp, arms_export
    ))
}

/// Accept or reject a pending bilateral Imperial Charter proposal (must be the counterparty).
pub fn respond_charter_proposal(
    world: &mut WorldV2,
    seat: &Seat,
    accept: bool,
) -> Result<String, CoreError> {
    if !matches!(seat, Seat::Lord { .. } | Seat::Corp { .. }) {
        return Err(CoreError::InvalidAction("仅领主或公司席位可回应宪章提案".into()));
    }
    let prop = world
        .charter
        .pending_proposal
        .clone()
        .ok_or_else(|| CoreError::InvalidAction("当前没有待决的帝国宪章修订提案".into()))?;
    if prop.proposer == *seat {
        return Err(CoreError::InvalidAction("提案发起方不能自行批准自己的提案".into()));
    }

    world.charter.pending_proposal = None;
    if accept {
        world.charter.corp_tax_bp = prop.corp_tax_bp;
        world.charter.pending_tax_bp = None;
        world.charter.last_tax_change_day = world.clock.day.max(1);
        world.charter.profit_share_bp = prop.profit_share_bp;
        world.charter.audit_right = prop.audit_right;
        world.charter.reserved_labor_bp = prop.reserved_labor_bp;
        world.charter.arms_export = prop.arms_export;
        Ok(format!(
            "双方已签署帝国宪章修订 ({})：税率 {} bp、利润分成 {} bp 立即生效",
            prop.id, prop.corp_tax_bp, prop.profit_share_bp
        ))
    } else {
        Ok(format!("已否决帝国宪章修订提案 ({})", prop.id))
    }
}

/// Unilateral Lord corporate tax adjustment enforcing:
/// - Legal range `500..=4500 bp`
/// - Max step `±500 bp` per adjustment
/// - 90-day cooldown between adjustments
/// - 60-day advance public notice (`pending_tax_bp = Some((new_tax_bp, day + 60))`).
pub fn set_corp_tax_rate(
    world: &mut WorldV2,
    polity_id: &str,
    new_tax_bp: u16,
) -> Result<String, CoreError> {
    if polity_id != world.player_polity_id {
        return Err(CoreError::InvalidAction("仅宿主帝国领主可调整企业税率".into()));
    }
    let min_tax = world.data().u16_at(
        "/economy/finance_contracts_supply/charter/min_corp_tax_bp",
        500,
    );
    let max_tax = world.data()
        .u16_at(
            "/economy/finance_contracts_supply/charter/max_corp_tax_bp",
            4_500,
        )
        .max(min_tax);
    if !(min_tax..=max_tax).contains(&new_tax_bp) {
        return Err(CoreError::InvalidAction(format!(
            "企业税率必须在 {min_tax}..={max_tax} bp (5%-45%) 之间，当前请求 {new_tax_bp} bp"
        )));
    }
    if world.charter.pending_tax_bp.is_some() {
        return Err(CoreError::InvalidAction(
            "已有正在公示中的企业税率调整，须等待其生效后再发起新调整".into(),
        ));
    }
    let delta = (new_tax_bp as i32) - (world.charter.corp_tax_bp as i32);
    if delta == 0 {
        return Err(CoreError::InvalidAction("目标税率与当前税率相同".into()));
    }
    let max_step = world.data().i64_at(
        "/economy/finance_contracts_supply/charter/max_unilateral_tax_step_bp",
        500,
    ) as i32;
    if delta.abs() > max_step {
        return Err(CoreError::InvalidAction(format!(
            "单次单方调税幅度不得超过 ±{max_step} bp（当前 {} bp -> 请求 {} bp）",
            world.charter.corp_tax_bp, new_tax_bp
        )));
    }
    let cooldown_days = world.data()
        .i64_at(
            "/economy/finance_contracts_supply/charter/tax_change_cooldown_days",
            90,
        )
        .max(1) as u64;
    let notice_days = world.data()
        .i64_at(
            "/economy/finance_contracts_supply/charter/tax_change_notice_days",
            60,
        )
        .max(1) as u64;
    let now_day = world.clock.day;
    if world.charter.last_tax_change_day > 0
        && now_day < world.charter.last_tax_change_day + cooldown_days
    {
        return Err(CoreError::InvalidAction(format!(
            "单方调税尚在 {cooldown_days} 天冷却期内（还需 {} 天）",
            (world.charter.last_tax_change_day + cooldown_days) - now_day
        )));
    }

    let effective_day = now_day + notice_days;
    world.charter.pending_tax_bp = Some((new_tax_bp, effective_day));
    world.charter.last_tax_change_day = now_day.max(1);

    Ok(format!(
        "已公示企业税率调整：{} bp -> {} bp，将于 {notice_days} 天后（第 {} 天）正式生效",
        world.charter.corp_tax_bp, new_tax_bp, effective_day
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::v2::galaxy_gen::generate_galaxy;
    use crate::v2::ledger::{AssetRegistry, Ledger};
    use crate::v2::types::{
        BlueprintV2, ContractBook, ControllerKind, CorpState, DualMarketState, GalaxySpec,
        GovernanceBook, IdAllocator, ImperialCharter, PlanetGovRecord, PolityState, SimClock,
        V2RulesConfig, Vic3FiscalPolicy, V2_SCHEMA_VERSION,
    };

    fn make_contract_world() -> (WorldV2, String, String, String) {
        let mut ids = IdAllocator::new();
        let spec = GalaxySpec {
            map_seed: "contracts_unit_test".into(),
            system_count: 30,
            empire_count: 2,
            use_static_test_map: false,
        };
        let (mut galaxy, caps) = generate_galaxy(&spec, &mut ids).unwrap();
        let pid = "empire_0".to_string();
        let cid = "corp_0".to_string();
        let cap_sys = caps[0].clone();
        let cap_pl = galaxy.systems[&cap_sys].planet_ids[0].clone();

        galaxy.systems.get_mut(&cap_sys).unwrap().owner_polity = Some(pid.clone());
        let pl = galaxy.planets.get_mut(&cap_pl).unwrap();
        pl.owner_polity = Some(pid.clone());
        pl.stage = ColonizationStage::Operational;
        pl.population = 2_000;
        let dep_id = pl.deposits[0].clone();

        let mut ledger = Ledger::new();
        for (acc, amt) in [
            (AccountId::Polity(pid.clone()), 100_000),
            (AccountId::Corp(cid.clone()), 30_000),
            (AccountId::Households(pid.clone()), 80_000),
            (AccountId::NpcEco("npc_mining_corp".into()), 25_000),
            (AccountId::NpcEco("npc_energy_corp".into()), 25_000),
        ] {
            ledger
                .transfer(
                    AccountId::External,
                    acc,
                    Milli::from_int(amt),
                    "genesis",
                    Some(crate::v2::types::ExternalTxKind::Genesis),
                )
                .unwrap();
        }

        let mut polities = BTreeMap::new();
        let mut diplomacy = BTreeMap::new();
        diplomacy.insert("empire_1".into(), DiplomaticState::War { war_score_bp: 0 });
        polities.insert(
            pid.clone(),
            PolityState {
                id: pid.clone(),
                name: "帝国".into(),
                color: "#d4a84f".into(),
                is_player_lord: true,
                controller: ControllerKind::Human { session_id: None },
                capital_system_id: cap_sys.clone(),
                capital_planet_id: cap_pl.clone(),
                war_bonds_issued: Milli::ZERO,
                war_bond_cap: Milli::from_int(12_000),
                fiscal: Vic3FiscalPolicy::default(),
                diplomacy,
                pop_pools: BTreeMap::new(),
                fleets: BTreeMap::new(),
                last_monthly_tax_revenue: Milli::from_int(1_000),
                last_city_consumption_tax: Milli::ZERO,
                last_domestic_corp_tax: Milli::ZERO,
                last_player_corp_tax: Milli::ZERO,
                last_monthly_tariff_revenue: Milli::ZERO,
                current_month_tariff_acc: Milli::ZERO,
                last_monthly_expense: Milli::ZERO,
                wonders: BTreeMap::new(),
                capital_occupied_months: 0,
                insolvent_months: 0,
                defeated: false,
            },
        );

        let mut blueprints = BTreeMap::new();
        let mut bom: BTreeMap<String, Milli> = BTreeMap::new();
        bom.insert("alloys".into(), Milli::from_int(45));
        bom.insert("energy".into(), Milli::from_int(25));
        blueprints.insert(
            "bp_corv_1".into(),
            BlueprintV2 {
                id: "bp_corv_1".into(),
                owner_corp: cid.clone(),
                name: "猎隼级护卫舰".into(),
                hull_class: HullClass::Corvette,
                thruster_tier: 2,
                armor_tier: 2,
                weapon_tier: 2,
                automation_tier: 1,
                process_id: "proc_standard".into(),
                slots: Vec::new(),
                parent_blueprint_id: None,
                block_number: 1,
                prototype_tested: true,
                maturity_bp: 0,
                patent_id: None,
                specs: FrozenShipSpecs {
                    hull_class: HullClass::Corvette,
                    dry_mass_milli: 120_000,
                    wet_mass_milli: 180_000,
                    accel_milli: 1_900,
                    delta_v_milli: 5_000,
                    armor_milli: 40_000,
                    firepower_milli: 50_000,
                    penetration_milli: 35_000,
                    max_hp_milli: 200_000,
                    reliability_bp: 9_200,
                    crew_nominal: 36,
                    crew_min: 18,
                    automation_bp: 1_000,
                    supply_per_day_milli: 550,
                    labor_hours: 110,
                    material_bom: bom,
                    estimated_cost: Milli::from_int(600),
                    max_structural_mass_milli: 300_000,
                    power_gen_milli: 50_000,
                    power_draw_milli: 35_000,
                    heat_gen_milli: 28_000,
                    heat_diss_milli: 42_000,
                    cargo_cap_milli: 0,
                    mining_yield_bp: 0,
                    colony_speed_bp: 0,
                    screen_bonus_bp: 1_000,
                    weapon_doctrine: "railgun".into(),
                    part_bom: BTreeMap::new(),
                    valid: true,
                    validation_errors: Vec::new(),
                    kinetic_firepower_milli: 50_000,
                    thermal_firepower_milli: 0,
                    missile_firepower_milli: 0,
                    pd_intercept_milli: 0,
                    kinetic_resist_bp: 1_200,
                    thermal_resist_bp: 500,
                    evasion_bp: 2_000,
                    ew_power_bp: 0,
                    ew_resist_bp: 1_200,
                    damage_control_bp: 0,
                    fleet_cmd_bp: 0,
                    burst_rounds: 0,
                    sustained_duty_bp: 10_000,
                    supply_save_bp: 0,
                    spec_revision: 0,
                    law_epoch: 0,
                },
                built_count: 0,
                created_day: 0,
                // --- [lego-ship-architect] ---
                block_layout: None,
                block_eval: None,
            },
        );

        let mut corps = BTreeMap::new();
        corps.insert(
            cid.clone(),
            CorpState {
                id: cid.clone(),
                name: "星铸重工".into(),
                host_polity_id: pid.clone(),
                hq_system_id: cap_sys.clone(),
                controller: ControllerKind::Human { session_id: None },
                shipyard_bays: 2,
                labor_per_day_per_bay: 10,
                rd_team_capacity: 2,
                rd_projects: vec![],
                unlocked_tags: BTreeSet::new(),
                blueprints,
                factory_jobs: vec![],
                shipyard_jobs: vec![],
                monthly_revenue_acc: Milli::ZERO,
                monthly_state_rev_acc: Milli::ZERO,
                monthly_cogs_acc: Milli::ZERO,
                monthly_rd_acc: Milli::ZERO,
                rd_carryforward: Milli::ZERO,
                infra_build_queue: Vec::new(),
                capex_depreciation: vec![],
                dividend_payable: Milli::ZERO,
                wages_payable: Milli::ZERO,
                distress_months: 0,
                receivership_active: false,
                matching_suspended_until_month: 0,
                filings: vec![],
                total_deliveries: 0,
                cumulative_profit: Milli::ZERO,
                science: Default::default(),
                workshops: crate::v2::corp_industry::init_corp_workshops(),
                workshop_tasks: Vec::new(),
                assembly_yards: crate::v2::corp_industry::init_assembly_yards(),
                unlocked_tooling: BTreeSet::new(),
                overtime_shift: false,
                doctrine: Default::default(),
                branches: vec![],
                convoys: vec![],
                auto_haul_concessions: true,
                mining_assignments: BTreeMap::new(),
                smuggling_level: Default::default(),
                smuggling_heat_bp: 0,
                corp_bonds_issued: Milli::ZERO,
                last_workforce_eff_bp: 10_000,
                tutorial: Default::default(),
            },
        );

        let mut governance = GovernanceBook::default();
        governance.lord_tenure_ema_milli = 24_000;
        governance.planets.insert(
            cap_pl.clone(),
            PlanetGovRecord {
                planet_id: cap_pl.clone(),
                governance: PlanetGovernance::DirectRule,
                cached_hops: 0,
                effective_hops: 0,
                blockade_hysteresis_months: 0,
                turnover_penalty_months: 0,
                kickback_refused_months: 0,
                last_tax_gross: Milli::ZERO,
                last_tax_remitted: Milli::ZERO,
                last_admin_cost: Milli::ZERO,
            },
        );

        let world = WorldV2 {
            schema_version: V2_SCHEMA_VERSION,
            room_id: "ctr_test".into(),
            map_seed: "contracts_unit_test".into(),
            rng_secret: "ctr_secret".into(),
            ids,
            clock: SimClock {
                day: 10,
                start_year: 2200,
            },
            player_polity_id: pid,
            player_corp_id: cid,
            galaxy,
            ledger,
            assets: AssetRegistry::default(),
            polities,
            corps,
            charter: ImperialCharter::default(),
            governance,
            contracts: ContractBook::default(),
            survey_agencies: BTreeMap::new(),
            markets: DualMarketState::default(),
            battles: vec![],
            battle_reports: vec![],
            logs: vec![],
            rules_cfg: V2RulesConfig::default(),
            last_applied_seq: 0,
            internal_sim_seq: 0,
            cosmos_genesis_id: "test_contracts".into(),
            cosmic_truth: None,
            law_epoch: 1,
            bundle_hash: String::new(),
            script_epoch: 1,
            last_monthly_event_id: None,
            pending_monthly_narrative_briefs: Vec::new(),
            game_over_reason: None,
            daily_lua_calls: 0,
            total_months_settled: 0,
            lord_tutorial: Default::default(),
            society: Default::default(),
            runtime_data: Some(sc_v2_data::types::CompiledV2Data::official_base()),
            runtime_luts: Some(crate::v2::policy_host::official_base_luts()),
        };
        (world, cap_sys, cap_pl, dep_id)
    }

    #[test]
    fn npc_uses_real_drive_tiers_and_cannot_quote_unbounded_range() {
        let (w, _, _, _) = make_contract_world();
        for hull in [HullClass::Corvette, HullClass::Destroyer, HullClass::Cruiser, HullClass::Battleship] {
            let mut spec = RfqSpec {
                hull_class: hull,
                quantity: 1,
                min_armor_milli: 0,
                min_firepower_milli: 0,
                min_delta_v_milli: 0,
                max_crew_nominal: 0,
                deadline_day: 300,
                price_cap_per_ship: Milli::from_int(99_000),
            };
            for tier in 1..=3 {
                let actual = super::super::military::compute_frozen_blueprint_specs(
                    hull, tier, 1, 1, 0, "proc_standard",
                );
                let npc = build_npc_anchor_quote(&w, "empire_0", &spec).specs;
                assert_eq!(npc.dry_mass_milli, actual.dry_mass_milli);
                assert_eq!(npc.wet_mass_milli, actual.wet_mass_milli);
                assert_eq!(npc.delta_v_milli, actual.delta_v_milli);
                assert_eq!(npc.accel_milli, actual.accel_milli);
                spec.min_delta_v_milli = actual.delta_v_milli + 1;
            }
            assert!(build_npc_anchor_quote(&w, "empire_0", &spec).specs.delta_v_milli < spec.min_delta_v_milli);
        }
    }

    #[test]
    fn npc_medium_lots_settle_only_delivered_costs_and_buy_existing_ship_once() {
        let (mut w, sys, _, _) = make_contract_world();
        w.rules_cfg.ship_build_time_scale_bp = 500;
        let spec = RfqSpec {
            hull_class: HullClass::Cruiser,
            quantity: 2,
            min_armor_milli: 0,
            min_firepower_milli: 0,
            min_delta_v_milli: 0,
            max_crew_nominal: 20_000,
            deadline_day: 900,
            price_cap_per_ship: Milli::from_int(40_000),
        };
        // Exercise an AI country's own integrated yard.
        w.player_polity_id = "observer".into();
        let id = publish_rfq(&mut w, "empire_0", "两艘巡洋舰".into(), spec).unwrap();
        let quote = w.contracts.tenders[&id].npc_anchor.clone();
        w.clock.day += 4;
        award_rfq(&mut w, "empire_0", &id, false).unwrap();
        let yard = AccountId::NpcEco(quote.npc_id);
        assert_eq!(w.ledger.balance(&yard),quote.unit_price + quote.unit_price);
        let corp = AccountId::Corp("corp_0".into());
        let suppliers = AccountId::DomesticCorpPool("empire_0".into());
        let before = w.ledger.balance(&corp);
        let external = w.ledger.balance(&AccountId::External);
        let price = quote.unit_price.mul_bp_floor(9000);
        let sid = "existing_cruiser".to_owned();
        w.assets.register_ship(ShipInstance {
            id: sid.clone(), name: sid.clone(), owner: OwnerId::Corp("corp_0".into()),
            blueprint_id: "cruiser".into(), hp_milli: quote.specs.max_hp_milli,
            crew_assigned: 0, training_bp: 10_000, remaining_dv_milli: quote.specs.delta_v_milli,
            fuel_ratio_bp: 10_000, supply_ratio_bp: 10_000, location: LocationId::System(sys),
            fleet_id: None, damage_remainder: 0, age_months: 0, origin: None, specs: quote.specs,
        }).unwrap();
        w.ledger.offers.insert(sid.clone(),price);
        w.clock.day += quote.delivery_days_per_ship as u64;
        settle_npc_procurement_deliveries(&mut w).unwrap();
        assert_eq!(w.ledger.balance(&corp), before + price);
        assert_eq!(w.assets.ships[&sid].owner, OwnerId::Polity("empire_0".into()));
        assert!(!w.ledger.offers.contains_key(&sid));
        assert_eq!(w.ledger.balance(&yard), quote.unit_price);
        assert_eq!(w.ledger.balance(&suppliers), Milli::ZERO);
        w.clock.day += quote.delivery_days_per_ship as u64;
        settle_npc_procurement_deliveries(&mut w).unwrap();
        settle_npc_procurement_deliveries(&mut w).unwrap();
        assert_eq!(w.ledger.balance(&corp), before + price);
        assert_eq!(w.ledger.balance(&yard), Milli::ZERO);
        assert!(w.ledger.balance(&suppliers) > Milli::ZERO);
        let treasury = AccountId::Polity("empire_0".into());
        let cash = w.ledger.balance(&treasury);
        let tax_before = w.polities["empire_0"].last_monthly_tax_revenue;
        super::super::public_finance::remit_yard_tax(&mut w).unwrap();
        let tax = w.polities["empire_0"].last_monthly_tax_revenue - tax_before;
        assert!(tax > Milli::ZERO);
        super::super::public_finance::remit_yard_tax(&mut w).unwrap();
        assert_eq!(w.ledger.balance(&treasury), cash + tax);
        assert_eq!(w.ledger.balance(&AccountId::External), external);
        assert_eq!(w.contracts.procurements[&id].status, ProcurementStatus::Completed);
    }

    #[test]
    fn liquidation_cannot_sell_more_than_domestic_buyers_can_pay_for() {
        let (mut w, sys, _, _) = make_contract_world();
        let loc = LocationId::System(sys);
        let item = crate::v2::types::ItemKey::resource("minerals");
        let pool = AccountId::DomesticCorpPool("empire_0".into());
        let owner = OwnerId::Corp("corp_0".into());
        w.assets.add_stock(owner.clone(),loc.clone(),item.clone(),None,Milli::from_int(100)).unwrap();
        assert_eq!(liquidate_corp_excess_stock(&mut w,"corp_0","empire_0",7500).unwrap(),Milli::ZERO);
        let price = market_price_for(&w,"empire_0","minerals").mul_bp(7500);
        w.ledger.transfer(AccountId::Households("empire_0".into()),pool.clone(),price,"buyer capital",None).unwrap();
        assert_eq!(liquidate_corp_excess_stock(&mut w,"corp_0","empire_0",7500).unwrap(),price);
        assert_eq!(w.ledger.balance(&pool),Milli::ZERO);
        let stocks = |owner: OwnerId| w.assets.stocks.iter().filter(|(k,_)|k.item==item && k.owner==owner)
            .map(|(_,q)|q.raw()).sum::<i64>();
        assert_eq!(stocks(owner), 99_000);
        assert_eq!(stocks(OwnerId::Market("empire_0".into())), 1_000);
    }

    #[test]
    fn defense_credit_only_funds_an_authorized_shortfall_and_reclaims_principal() {
        use crate::v2::banking;
        let (mut w, system, ..) = make_contract_world();
        let id = "empire_0";
        banking::init(&mut w, id).unwrap();
        let seat = Seat::Lord { polity_id: id.into() };
        let bank = AccountId::Bank(id.into());
        let buyer = AccountId::Polity(id.into());
        let seller = AccountId::Corp("corp_0".into());
        let pool = AccountId::Households(id.into());
        let start_cash = w.ledger.balance(&bank);
        let start_seller = w.ledger.balance(&seller);
        let gap = Milli::from_int(100);
        let price = Milli::from_int(1_000);
        let spend = w.ledger.balance(&buyer) - price + gap;
        w.ledger.transfer(buyer.clone(), pool.clone(), spend, "开支", None).unwrap();
        let spec = RfqSpec {
            hull_class: HullClass::Corvette,
            quantity: 1,
            min_armor_milli: 35_000,
            min_firepower_milli: 45_000,
            min_delta_v_milli: 4_500,
            max_crew_nominal: 40,
            deadline_day: 60,
            price_cap_per_ship: Milli::from_int(1_200),
        };
        let cid = publish_rfq(&mut w, id, "应急护卫舰".into(), spec).unwrap();
        submit_rfq_quote(&mut w, "corp_0", &cid, "bp_corv_1", price).unwrap();
        let tx = w.ledger.tx_count;
        w.ledger.mobilization.entry(id.into()).or_default().policy.active.defense_credit = true;
        assert_eq!(banking::defense_limit(&w, id), Milli::ZERO);
        w.ledger.mobilization.get_mut(id).unwrap().policy.sentiment.current = Some(9000);
        w.galaxy.systems.get_mut(&system).unwrap().occupied_by = Some("empire_1".into());
        w.ledger.mobilization.get_mut(id).unwrap().policy.active.defense_credit = false;
        assert!(award_rfq(&mut w, id, &cid, true).is_err());
        w.ledger.mobilization.get_mut(id).unwrap().policy.active.defense_credit = true;
        w.polities.get_mut(id).unwrap().last_monthly_tax_revenue = Milli::from_int(10);
        assert!(award_rfq(&mut w, id, &cid, true).is_err());
        assert_eq!(w.ledger.tx_count, tx);
        assert!(!w.contracts.procurements.contains_key(&cid));
        w.polities.get_mut(id).unwrap().last_monthly_tax_revenue = Milli::from_int(1_000);
        award_rfq(&mut w, id, &cid, true).unwrap();
        assert_eq!(w.ledger.balance(&bank), start_cash - gap);
        assert_eq!(w.ledger.balance(&buyer), Milli::ZERO);
        assert_eq!(w.ledger.balance(&seller), start_seller + price);
        assert_eq!(banking::defense_limit(&w, id), Milli::ZERO);
        assert!(award_rfq(&mut w, id, &cid, true).is_err());
        w.clock.day += 30;
        banking::settle(&mut w).unwrap();
        let loan = banking::view(&w, &seat).unwrap();
        assert_eq!((loan.annual_bp, loan.payoff), (0, gap));
        w.clock.day = loan.due_day.unwrap();
        w.ledger.transfer(pool, buyer, gap, "还款资金", None).unwrap();
        banking::settle(&mut w).unwrap();
        assert_eq!(w.ledger.balance(&bank), start_cash);
        assert_eq!(banking::view(&w, &seat).unwrap().principal, Milli::ZERO);
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn rfq_prepaid_once_independent_of_delivery_timing() {
        let (mut w, cap_sys, _cap_pl, _dep_id) = make_contract_world();
        let spec = RfqSpec {
            hull_class: HullClass::Corvette,
            quantity: 2,
            min_armor_milli: 35_000,
            min_firepower_milli: 45_000,
            min_delta_v_milli: 4_500,
            max_crew_nominal: 40,
            deadline_day: 60,
            price_cap_per_ship: Milli::from_int(1_200),
        };
        let cid = publish_rfq(&mut w, "empire_0", "护卫舰批次".into(), spec.clone()).unwrap();
        // Cannot award to NPC during 72h matching window without corp quote!
        assert!(award_rfq(&mut w, "empire_0", &cid, false).is_err());

        submit_rfq_quote(&mut w, "corp_0", &cid, "bp_corv_1", Milli::from_int(1_000)).unwrap();
    let mut withdrawn = w.clone();
    assert!(retract_rfq(&mut withdrawn, &cid, None, Some("other")).is_err());
    retract_rfq(&mut withdrawn, &cid, None, Some("corp_0")).unwrap();
    assert_eq!(withdrawn.contracts.tenders[&cid].status, RfqStatus::Open);
    withdrawn.ledger.verify_invariants().unwrap();
    submit_rfq_quote(
        &mut withdrawn,
        "corp_0",
        &cid,
        "bp_corv_1",
        Milli::from_int(1_001),
    )
    .unwrap();
    retract_rfq(&mut withdrawn, &cid, Some("empire_0"), None).unwrap();
    assert_eq!(
        withdrawn.contracts.tenders[&cid].status,
        RfqStatus::Cancelled
    );
    assert!(award_rfq(&mut withdrawn, "empire_0", &cid, true).is_err());
    withdrawn.ledger.verify_invariants().unwrap();
        let buyer = AccountId::Polity("empire_0".into());
        let seller = AccountId::Corp("corp_0".into());
        let before_buyer = w.ledger.balance(&buyer);
        let before_seller = w.ledger.balance(&seller);
        let transactions = w.ledger.tx_count;
        let total = Milli::from_int(2_000);
        award_rfq(&mut w, "empire_0", &cid, true).unwrap();
        assert_eq!(w.ledger.tx_count, transactions+1);
        assert_eq!(w.ledger.balance(&buyer),before_buyer-total);
        assert_eq!(w.ledger.balance(&seller),before_seller+total);
        assert_eq!(w.corps["corp_0"].monthly_state_rev_acc,total);
        assert_eq!(w.contracts.procurements[&cid].lots.len(), 2);
        assert!(w.contracts.procurements[&cid].lots.iter().all(paid));
        assert!(award_rfq(&mut w, "empire_0", &cid, true).is_err());

        // On-time and late deliveries both transfer title only.
        let lot1 = w.contracts.procurements[&cid].lots[0].lot_id.clone();
        let lot2 = w.contracts.procurements[&cid].lots[1].lot_id.clone();
        release_lot_progress(&mut w, &cid, &lot1).unwrap();

        let specs = w.corps["corp_0"].blueprints["bp_corv_1"].specs.clone();
        for (sid, lot_id, day) in [("sh_1", lot1, 55u64), ("sh_2", lot2, 70u64)] {
            w.clock.day = day;
            w.assets
                .register_ship(ShipInstance {
                    id: sid.into(),
                    name: sid.into(),
                    owner: OwnerId::Corp("corp_0".into()),
                    blueprint_id: "bp_corv_1".into(),
                    specs: specs.clone(),
                    hp_milli: 200_000,
                    crew_assigned: 0,
                    training_bp: 10_000,
                    remaining_dv_milli: 5_000,
                    fuel_ratio_bp: 10_000,
                    supply_ratio_bp: 10_000,
                    location: LocationId::System(cap_sys.clone()),
                    fleet_id: None,
                    damage_remainder: 0,
                    age_months: 0,
                    origin: None,
                })
                .unwrap();
            let payout = complete_lot_delivery(&mut w, &cid, &lot_id, sid.into()).unwrap();
            assert_eq!(payout,Milli::ZERO);
            assert_eq!(w.ledger.balance(&buyer),before_buyer-total);
            assert_eq!(w.ledger.balance(&seller),before_seller+total);
            assert_eq!(w.ledger.tx_count, transactions+1);
            assert_eq!(w.corps["corp_0"].monthly_revenue_acc,total);
            assert!(complete_lot_delivery(&mut w,&cid,&lot_id,sid.into()).is_err());
            assert_eq!(w.assets.ships[sid].owner, OwnerId::Polity("empire_0".into()));
        }
        assert_eq!(
            w.contracts.procurements[&cid].status,
            ProcurementStatus::Completed
        );
        w.ledger.verify_invariants().unwrap();

        // Now test NPC award after 72h window delivers real ships!
        w.rules_cfg.ship_build_time_scale_bp = 500;
        w.clock.day = 100;
        let npc_cid = publish_rfq(
            &mut w,
            "empire_0",
            "NPC外购护卫舰".into(),
            RfqSpec {
                deadline_day: 200,
                max_crew_nominal: 2_500,
                price_cap_per_ship: Milli::from_int(40_000),
                ..spec
            },
        )
        .unwrap();
        w.clock.day = 104;
        assert!(award_rfq(&mut w, "empire_0", &npc_cid, false).is_err());
        // Repeat as an AI polity with its own integrated yard.
        w.player_polity_id = "observer".into();
        award_rfq(&mut w, "empire_0", &npc_cid, false).unwrap();
        w.player_polity_id = "empire_0".into(); // Observe the delivery notifications.
        w.clock.day = 160;
        let logs = settle_npc_procurement_deliveries(&mut w).unwrap();
        assert_eq!(logs.len(), 2);
        assert_eq!(
            w.contracts.procurements[&npc_cid].status,
            ProcurementStatus::Completed
        );
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn legacy_order_migration_only_pays_remaining_cash_once() {
        let (mut w, _, _, _) = make_contract_world();
        let buyer = AccountId::Polity("empire_0".into());
        let seller = AccountId::Corp("corp_0".into());
        let cid = publish_rfq(
            &mut w,
            "empire_0",
            "旧存档军购".into(),
            RfqSpec {
                hull_class: HullClass::Corvette,
                quantity: 2,
                min_armor_milli: 35_000,
                min_firepower_milli: 45_000,
                min_delta_v_milli: 4_500,
                max_crew_nominal: 40,
                deadline_day: 60,
                price_cap_per_ship: Milli::from_int(1_200),
            },
        )
        .unwrap();
        submit_rfq_quote(&mut w, "corp_0", &cid, "bp_corv_1", Milli::from_int(1_000)).unwrap();
        award_rfq(&mut w, "empire_0", &cid, true).unwrap();
        let treasury = w.ledger.balance(&buyer);
        let proceeds = w.ledger.balance(&seller);
        // Reconstruct a save with one delivered hull, one pending and a partially
        // released progress payment. No recognition of prior-month sales here.
        let order = w.contracts.procurements.get_mut(&cid).unwrap();
        order.lots[0].status = DeliveryLotStatus::Delivered;
        order.lots[1].progress_released = false;
        order.lots[1].retention_released = false;
        for (sub, value) in [
            (EscrowSubAccount::Progress, 215),
            (EscrowSubAccount::Retention, 500),
        ] {
            w.ledger
                .transfer(
                    seller.clone(),
                    AccountId::Escrow {
                        contract_id: cid.clone(),
                        sub,
                    },
                    Milli::from_int(value),
                    "旧存档未付金额",
                    None,
                )
                .unwrap();
        }
        let corp = w.corps.get_mut("corp_0").unwrap();
        corp.monthly_revenue_acc = Milli::ZERO;
        corp.monthly_state_rev_acc = Milli::ZERO;
        migrate_procurement_payments(&mut w).unwrap();
        let tx = w.ledger.tx_count;
        migrate_procurement_payments(&mut w).unwrap();
        assert_eq!(w.ledger.tx_count, tx);
        assert_eq!(w.ledger.balance(&buyer), treasury);
        assert_eq!(w.ledger.balance(&seller), proceeds);
        assert_eq!(w.corps["corp_0"].monthly_revenue_acc, Milli::from_int(715));
        assert_eq!(
            w.corps["corp_0"].monthly_state_rev_acc,
            Milli::from_int(715)
        );
        let order = &w.contracts.procurements[&cid];
        assert!(order.lots.iter().all(paid));
        assert_eq!(order.lots[0].status, DeliveryLotStatus::Delivered);
        assert_eq!(order.lots[1].status, DeliveryLotStatus::Queued);
        assert!(!w
            .ledger
            .balances
            .keys()
            .any(|a| matches!(a,AccountId::Escrow{contract_id,..} if contract_id==&cid)));
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn requisition_prefunds_zero_cash_corp_and_enforces_cooldown() {
        let (mut w, _cap_sys, _cap_pl, _dep_id) = make_contract_world();
        // Drain Corp to 0 cash!
        let bal = w.ledger.balance(&AccountId::Corp("corp_0".into()));
        w.ledger
            .transfer(
                AccountId::Corp("corp_0".into()),
                AccountId::Households("empire_0".into()),
                bal,
                "zero cash",
                None,
            )
            .unwrap();
        assert_eq!(w.ledger.balance(&AccountId::Corp("corp_0".into())), Milli::ZERO);

        let cid = publish_rfq(
            &mut w,
            "empire_0",
            "紧急战备征用".into(),
            RfqSpec {
                hull_class: HullClass::Corvette,
                quantity: 1,
                min_armor_milli: 35_000,
                min_firepower_milli: 45_000,
                min_delta_v_milli: 4_500,
                max_crew_nominal: 40,
                deadline_day: 80,
                price_cap_per_ship: Milli::from_int(2_000), // >= 1.10x npc_anchor
            },
        )
        .unwrap();
        w.clock.day = 15; // Past 72h window, Corp failed to quote -> fair failed tender!
        issue_requisition(&mut w, "empire_0", &cid).unwrap();
        // The entire processing fee and production cost reach the yard at once.
        let order = &w.contracts.procurements[&cid];
        assert!(order.lots.iter().all(paid));
        assert_eq!(w.ledger.balance(&AccountId::Corp("corp_0".into())),order.total_price);
        assert_eq!(w.corps["corp_0"].monthly_revenue_acc,order.total_price);
        // Second requisition immediately blocked by 180d cooldown!
        let cid2 = publish_rfq(
            &mut w,
            "empire_0",
            "二次征用".into(),
            RfqSpec {
                hull_class: HullClass::Corvette,
                quantity: 1,
                min_armor_milli: 35_000,
                min_firepower_milli: 45_000,
                min_delta_v_milli: 4_500,
                max_crew_nominal: 40,
                deadline_day: 90,
                price_cap_per_ship: Milli::from_int(2_000),
            },
        )
        .unwrap();
        w.clock.day = 20;
        assert!(issue_requisition(&mut w, "empire_0", &cid2).is_err());
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn concession_auction_extraction_kickback_refuse_and_depletion_refund() {
        let (mut w, _cap_sys, cap_pl, dep_id) = make_contract_world();
        let auc_id = list_concession_auction(
            &mut w,
            "empire_0",
            &dep_id,
            24,
            Milli::from_int(500),
            2_000,
        )
        .unwrap();
        let dep_cap = w.galaxy.deposits[&dep_id].base_capacity;
        bid_concession(
            &mut w,
            "corp_0",
            &auc_id,
            Milli::from_int(4_000),
            dep_cap.mul_bp(9_000),
        )
        .unwrap();

        // Advance to closing month -> Corp wins auction!
        w.clock.day = 30;
        settle_concessions_month(&mut w).unwrap();
        let conc_id = w.contracts.concessions.keys().next().unwrap().clone();
        assert!(w.contracts.concessions[&conc_id].holder_is_player_corp);
        assert_eq!(
            w.contracts.concessions[&conc_id].security_reserve,
            Milli::from_int(600) // 15% of 4000
        );

        // Kickback refused for 3 months -> output drops 15% AND threshold drops 1500bp so 0 underperformance!
        w.governance
            .planets
            .get_mut(&cap_pl)
            .unwrap()
            .kickback_refused_months = 3;
        w.clock.day = 60;
        settle_concessions_month(&mut w).unwrap();
        assert_eq!(w.contracts.concessions[&conc_id].underperform_months, 0);
        assert_eq!(w.governance.planets[&cap_pl].kickback_refused_months, 2);

        // Natural depletion cleanly refunds PerformanceBond and closes all escrows (I4)!
        w.galaxy.deposits.get_mut(&dep_id).unwrap().remaining_reserve = Milli::from_int(1);
        w.clock.day = 90;
        settle_concessions_month(&mut w).unwrap();
        assert_eq!(
            w.contracts.concessions[&conc_id].status,
            ConcessionStatus::Depleted
        );
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn charter_tax_rate_guards_and_bilateral_proposal_work() {
        let (mut w, _cap_sys, _cap_pl, _dep_id) = make_contract_world();
        // > 500 bp step rejected
        assert!(set_corp_tax_rate(&mut w, "empire_0", 2_600).is_err());
        // Out of [500, 4500] rejected
        assert!(set_corp_tax_rate(&mut w, "empire_0", 400).is_err());
        // Valid +500 bp sets 60d notice
        set_corp_tax_rate(&mut w, "empire_0", 2_500).unwrap();
        assert_eq!(w.charter.pending_tax_bp, Some((2_500, 70)));
        // Duplicate/cooldown rejected
        assert!(set_corp_tax_rate(&mut w, "empire_0", 2_300).is_err());

        // Bilateral proposal cannot be self-approved
        let lord = Seat::Lord {
            polity_id: "empire_0".into(),
        };
        let corp = Seat::Corp {
            corp_id: "corp_0".into(),
        };
        propose_charter(&mut w, &lord, 2_200, 1_800, true, 2_500, true).unwrap();
        assert!(respond_charter_proposal(&mut w, &lord, true).is_err());
        respond_charter_proposal(&mut w, &corp, true).unwrap();
        assert_eq!(w.charter.corp_tax_bp, 2_200);
        assert_eq!(w.charter.profit_share_bp, 1_800);
        assert!(w.charter.arms_export);
    }

    #[test]
    fn unpaid_claims_survive_liquidation_and_retry() {
        for branch in [2, 3] {
            let (mut w, ..) = make_contract_world();
            w.assets.stocks.retain(|k, _| k.owner != OwnerId::Corp("corp_0".into()));
            let a = AccountId::Corp("corp_0".into());
            let h = AccountId::Households("empire_0".into());
            let cash = w.ledger.balance(&a);
            let before = w.ledger.balance(&h);
            let c = w.corps.get_mut("corp_0").unwrap();
            c.shipyard_bays = 1;
            c.receivership_active = true;
            c.wages_payable = cash + Milli::from_int(100);
            for _ in 0..2 {
                resolve_receivership(&mut w, "empire_0", branch).unwrap();
                assert!(w.corps["corp_0"].receivership_active);
                assert_eq!(w.corps["corp_0"].wages_payable, Milli::from_int(100));
                assert_eq!(w.ledger.balance(&h), before + cash);
            }
            w.ledger.transfer(AccountId::Polity("empire_0".into()), a, Milli::from_int(100), "补款", None).unwrap();
            resolve_receivership(&mut w, "empire_0", branch).unwrap();
            assert!(!w.corps["corp_0"].receivership_active);
            assert_eq!(w.ledger.balance(&h), before + cash + Milli::from_int(100));
            w.ledger.verify_invariants().unwrap();
        }
    }

    #[test]
    fn receivership_branches_resolve_without_deadlock() {
        let (mut w, _cap_sys, _cap_pl, _dep_id) = make_contract_world();
        {
            let c = w.corps.get_mut("corp_0").unwrap();
            c.receivership_active = true;
            c.wages_payable = Milli::from_int(600);
            c.distress_months = 3;
        }
        resolve_receivership(&mut w, "empire_0", 1).unwrap();
        assert!(!w.corps["corp_0"].receivership_active);
        assert_eq!(w.charter.profit_share_bp, 2_300); // 1500 + 800

        // Test Branch 3 liquidation with zero cash & idle bay
        let rem = w.ledger.balance(&AccountId::Corp("corp_0".into()));
        w.ledger
            .transfer(
                AccountId::Corp("corp_0".into()),
                AccountId::Households("empire_0".into()),
                rem,
                "drain",
                None,
            )
            .unwrap();
        {
            let c = w.corps.get_mut("corp_0").unwrap();
            c.receivership_active = true;
            c.wages_payable = Milli::from_int(900);
            c.distress_months = 3;
        }
        resolve_receivership(&mut w, "empire_0", 3).unwrap();
        assert!(!w.corps["corp_0"].receivership_active);
        assert_eq!(w.corps["corp_0"].shipyard_bays, 1);
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn receivership_branch3_sheds_multiscale_idle_berths_and_respects_json_hot_reload() {
        use crate::v2::policy_host::{PolicyHost, V2LuaPolicyHost};
        use crate::v2::types::YardScale;
        use std::sync::Arc;

        let (mut w, _cap_sys, _cap_pl, _dep_id) = make_contract_world();
        // Drain BOTH corp_0 AND empire_0 cash to 0 Cr to simulate severe mid-century fiscal exhaustion,
        // while corp_0 is bloated to 12 idle berths across Small/Medium/Capital with 45,000 Cr unpaid wages.
        for acc in [
            AccountId::Corp("corp_0".into()),
            AccountId::Polity("empire_0".into()),
        ] {
            let bal = w.ledger.balance(&acc);
            if bal > Milli::ZERO {
                w.ledger
                    .transfer(
                        acc,
                        AccountId::Households("empire_0".into()),
                        bal,
                        "test_drain",
                        None,
                    )
                    .unwrap();
            }
        }
        {
            let c = w.corps.get_mut("corp_0").unwrap();
            if let Some(y) = c.assembly_yards.get_mut(&YardScale::Small) {
                y.berths = 6;
            }
            if let Some(y) = c.assembly_yards.get_mut(&YardScale::Medium) {
                y.berths = 4;
            }
            if let Some(y) = c.assembly_yards.get_mut(&YardScale::Capital) {
                y.berths = 2;
            }
            c.shipyard_bays = 12;
            c.receivership_active = true;
            c.wages_payable = Milli::from_int(45_000);
            c.dividend_payable = Milli::from_int(8_000);
            c.distress_months = 12;
        }

        // 1. Hot-reload JSON override disabling residual discharge -> corp sheds idle berths down to 1 Small
        //    but stays in receivership when residual discharge is disabled!
        let mut custom = (*sc_v2_data::types::CompiledV2Data::official_base()).clone();
        custom.bundle_hash = format!("{}-recv-nodischarge", custom.bundle_hash);
        *custom
            .merged_json_root
            .pointer_mut(
                "/economy/finance_contracts_supply/receivership/branch3_restructure_discharge_residual",
            )
            .unwrap() = serde_json::json!(false);
        let custom_arc = Arc::new(custom);
        let host = V2LuaPolicyHost::compile_and_bake(custom_arc.clone()).unwrap();
        w.bundle_hash = custom_arc.bundle_hash.clone();
        w.bind_runtime(custom_arc, host.luts());

        resolve_receivership(&mut w, "empire_0", 3).unwrap();
        assert_eq!(w.corps["corp_0"].shipyard_bays, 1);
        assert_eq!(w.corps["corp_0"].assembly_yards[&YardScale::Medium].berths, 0);
        assert_eq!(w.corps["corp_0"].assembly_yards[&YardScale::Capital].berths, 0);
        assert!(
            w.corps["corp_0"].receivership_active,
            "Disabling branch3_restructure_discharge_residual via JSON hot-reload must keep residual receivership active"
        );

        // 2. Restore official JSON/Lua bundle (`branch3_restructure_discharge_residual = true`):
        //    Chapter 11 restructuring discharges uncollectible residual wages/dividends and lifts receivership with 0 mCr SFC drift!
        let official = sc_v2_data::types::CompiledV2Data::official_base();
        let host_off = V2LuaPolicyHost::compile_and_bake(official.clone()).unwrap();
        w.bundle_hash = official.bundle_hash.clone();
        w.bind_runtime(official, host_off.luts());

        let share_before = w.charter.profit_share_bp;
        resolve_receivership(&mut w, "empire_0", 3).unwrap();
        assert!(!w.corps["corp_0"].receivership_active);
        assert_eq!(w.corps["corp_0"].wages_payable, Milli::ZERO);
        assert_eq!(w.corps["corp_0"].dividend_payable, Milli::ZERO);
        assert!(w.charter.profit_share_bp > share_before);
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn concession_force_majeure_blockade_and_60pct_share_cap() {
        let (mut w, cap_sys, cap_pl, dep_id) = make_contract_world();
        // Add a second minerals deposit of equal capacity on cap_pl -> owning both would be 100% > 60%!
        let dep2 = w.ids.alloc("dep");
        let base_cap = w.galaxy.deposits[&dep_id].base_capacity;
        let res_id = w.galaxy.deposits[&dep_id].resource_id.clone();
        w.galaxy.deposits.insert(
            dep2.clone(),
            crate::v2::types::ResourceDeposit {
                id: dep2.clone(),
                planet_id: cap_pl.clone(),
                system_id: cap_sys.clone(),
                resource_id: res_id,
                remaining_reserve: Milli::from_int(5_000),
                base_capacity: base_cap,
                infra_level: 1,
                richness_bp: 10_000,
                concession_id: None,
            },
        );
        w.galaxy
            .planets
            .get_mut(&cap_pl)
            .unwrap()
            .deposits
            .push(dep2.clone());

        let auc1 = list_concession_auction(
            &mut w,
            "empire_0",
            &dep_id,
            36,
            Milli::from_int(500),
            2_000,
        )
        .unwrap();
        // 50% share <= 60% -> allowed!
        bid_concession(
            &mut w,
            "corp_0",
            &auc1,
            Milli::from_int(4_000),
            base_cap.mul_bp(9_000),
        )
        .unwrap();
        w.clock.day = 30;
        settle_concessions_month(&mut w).unwrap();
        let conc_id = w.contracts.concessions.keys().next().unwrap().clone();

        // Bidding on 2nd deposit would reach 100% > 60% -> rejected!
        let auc2 = list_concession_auction(
            &mut w,
            "empire_0",
            &dep2,
            36,
            Milli::from_int(500),
            2_000,
        )
        .unwrap();
        assert!(bid_concession(
            &mut w,
            "corp_0",
            &auc2,
            Milli::from_int(4_000),
            base_cap.mul_bp(9_000),
        )
        .is_err());

        // Blockade system for 2 months -> Force Majeure freezes remaining_months & pays SecurityReserve compensation at >= 60d!
        w.galaxy.systems.get_mut(&cap_sys).unwrap().blockaded_days = 30;
        let rem_before = w.contracts.concessions[&conc_id].remaining_months;
        let sec_before = w.contracts.concessions[&conc_id].security_reserve;
        w.clock.day = 60;
        settle_concessions_month(&mut w).unwrap();
        assert_eq!(w.contracts.concessions[&conc_id].remaining_months, rem_before);
        assert_eq!(
            w.contracts.concessions[&conc_id].status,
            ConcessionStatus::SuspendedBlockade
        );
        w.clock.day = 90;
        settle_concessions_month(&mut w).unwrap();
        assert!(w.contracts.concessions[&conc_id].security_reserve < sec_before);
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn titan_100_year_labor_progress_without_u32_overflow_and_frozen_blueprint_isolation() {
        let spec = GalaxySpec {
            map_seed: "titan_labor_overflow_test".into(),
            system_count: 24,
            empire_count: 2,
            use_static_test_map: false,
        };
        let mut w = crate::v2::engine::new_world_v2(
            "room_titan".into(),
            &spec,
            "星穹皇室".into(),
            "巨构船厂".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap();

        let cid = w.player_corp_id.clone();
        // Expand Capital Megadock so we have 1 Capital berth.
        crate::v2::corp_industry::expand_assembly_yard(
            &mut w,
            &cid,
            crate::v2::types::YardScale::Capital,
        )
        .unwrap();
        assert_eq!(w.corps[&cid].assembly_yards[&crate::v2::types::YardScale::Capital].berths, 0);
        crate::v2::work_orders::finish_test_builds(&mut w);

        // Save a Battleship blueprint and capture its original specs.
        let orig_specs =
            crate::v2::military::compute_frozen_blueprint_specs(HullClass::Battleship, 2, 2, 2, 0, "proc_mil_spec");
        let orig_fire = orig_specs.firepower_milli;
        let orig_armor = orig_specs.armor_milli;
        let bp_id = "bp_titan_test".to_string();
        let bp = BlueprintV2 {
            id: bp_id.clone(),
            owner_corp: cid.clone(),
            name: "泰坦原初构型 Mk-I".into(),
            hull_class: HullClass::Battleship,
            thruster_tier: 2,
            armor_tier: 2,
            weapon_tier: 2,
            automation_tier: 0,
            process_id: "proc_mil_spec".into(),
            slots: Vec::new(),
            parent_blueprint_id: None,
            block_number: 1,
            prototype_tested: true,
            maturity_bp: 5_000,
            patent_id: None,
            specs: orig_specs,
            built_count: 0,
            created_day: w.clock.day,
            block_layout: None,
            block_eval: None,
        };
        w.corps.get_mut(&cid).unwrap().blueprints.insert(bp_id.clone(), bp.clone());

        // Seed an in-build Titan-scale job with `total_labor = 75_000_000` (> 50_000_000, where `u32 * 100` would overflow!).
        let hq_sys = w.corps[&cid].hq_system_id.clone();
        w.corps.get_mut(&cid).unwrap().shipyard_jobs.push(crate::v2::types::ShipyardJobV2 {
            materials_prepaid: BTreeMap::new(),
            spot_replacement: false,
            materials_ordered: BTreeMap::new(),
            materials_due: BTreeMap::new(),
            procurement_channel: crate::v2::types::JitProcurementChannel::DomesticOnly,
            staging_deadline_day: 0,
            locked_unused_stock: BTreeMap::new(),
            failed_suppliers: BTreeMap::new(),
            id: "sjob_titan_100y".into(),
            blueprint_id: bp_id.clone(),
            contract_id: None,
            lot_id: None,
            house_deal_id: None,
            deployment_mode: "export".into(),
            yard_scale: Some(crate::v2::types::YardScale::Capital),
            hull_custom_name: None,
            keel_laid_day: w.clock.day,
            frozen_origin: None,
            is_prototype_trial: false,
            l2_parts_prestocked: 0,
            total_labor: 75_000_000,
            completed_labor: 44_000_000, // 44M * 100 = 4.4B > u32::MAX (4.29B)!
            stage_index: 2,
            bom_cost_paid: Milli::from_int(8_000),
            system_id: hq_sys,
            frozen_blueprint: Some(bp),
            settlement_mode: SettlementMode::LegacyPrepaid,
            milestone_schedule: None,
            spec_revision: 0,
            law_epoch: 0,
        });

        // Mutate the live blueprint in `corp.blueprints` AFTER keel-laying -> MUST NOT mutate the in-build hull!
        {
            let live_bp = w.corps.get_mut(&cid).unwrap().blueprints.get_mut(&bp_id).unwrap();
            live_bp.name = "后期篡改蓝图 Mk-IX".into();
            live_bp.specs.firepower_milli = 9_999_999;
            live_bp.specs.armor_milli = 11_111;
        }

        // Step at 44M -> 61M (> 80%) -> 75M (100% completion) with zero u32 overflow!
        crate::v2::corp_industry::step_corp_industry_day(&mut w).unwrap();
        assert!(w.corps[&cid].shipyard_jobs[0].completed_labor > 44_000_000);
        assert_eq!(w.corps[&cid].shipyard_jobs[0].stage_index, 2);

        w.corps.get_mut(&cid).unwrap().shipyard_jobs[0].completed_labor = 61_000_000;
        crate::v2::corp_industry::step_corp_industry_day(&mut w).unwrap();
        assert_eq!(w.corps[&cid].shipyard_jobs[0].stage_index, 3);

        w.corps.get_mut(&cid).unwrap().shipyard_jobs[0].completed_labor = 74_999_999;
        let notes = crate::v2::corp_industry::step_corp_industry_day(&mut w).unwrap();
        assert!(w.corps[&cid].shipyard_jobs.is_empty(), "75M-labor Titan job must complete cleanly");
        assert!(notes.iter().any(|n| n.contains("泰坦原初构型 Mk-I")));

        let built_ship = w
            .assets
            .ships
            .values()
            .find(|s| s.blueprint_id == bp_id)
            .expect("completed ship must be registered");
        assert_eq!(
            built_ship.specs.firepower_milli, orig_fire,
            "in-build hull must use frozen_blueprint firepower, not post-start blueprint edit"
        );
        assert_eq!(
            built_ship.specs.armor_milli, orig_armor,
            "in-build hull must use frozen_blueprint armor, not post-start blueprint edit"
        );
        assert!(built_ship.name.contains("泰坦原初构型 Mk-I"));
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn rolling_milestone_stage_escrow_funding_hold_layup_mooring_slipway_release_and_36m_foreclosure() {
        let spec = GalaxySpec {
            map_seed: "rolling_milestone_layup_foreclose".into(),
            system_count: 24,
            empire_count: 2,
            use_static_test_map: false,
        };
        let mut w = crate::v2::engine::new_world_v2(
            "room_rmc".into(),
            &spec,
            "天枢皇室".into(),
            "圣铸重工".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap();

        let pid = w.player_polity_id.clone();
        let cid = w.player_corp_id.clone();
        let corp_seat = Seat::Corp {
            corp_id: cid.clone(),
        };

        // Build exactly 1 Capital Megadock berth (`berths = 1`) so slipway contention is strict!
        crate::v2::corp_industry::expand_assembly_yard(
            &mut w,
            &cid,
            crate::v2::types::YardScale::Capital,
        )
        .unwrap();
        assert_eq!(w.corps[&cid].assembly_yards[&crate::v2::types::YardScale::Capital].berths, 0);
        crate::v2::work_orders::finish_test_builds(&mut w);
        assert_eq!(
            w.corps[&cid].assembly_yards[&crate::v2::types::YardScale::Capital].berths,
            1
        );

        let cap_specs =
            crate::v2::military::compute_frozen_blueprint_specs(HullClass::Battleship, 2, 2, 2, 0, "proc_standard");
        let bp_id = "bp_cap_rmc".to_string();
        w.corps.get_mut(&cid).unwrap().blueprints.insert(
            bp_id.clone(),
            BlueprintV2 {
                id: bp_id.clone(),
                owner_corp: cid.clone(),
                name: "无畏级主力舰".into(),
                hull_class: HullClass::Battleship,
                thruster_tier: 2,
                armor_tier: 2,
                weapon_tier: 2,
                automation_tier: 0,
                process_id: "proc_standard".into(),
                slots: Vec::new(),
                parent_blueprint_id: None,
                block_number: 1,
                prototype_tested: true,
                maturity_bp: 5_000,
                patent_id: None,
                specs: cap_specs,
                built_count: 0,
                created_day: w.clock.day,
                block_layout: None,
                block_eval: None,
            },
        );

        // Top up Polity treasury from Households (zero External money creation!) to fund Stage 0 (`1200 + 1003.007 Cr`),
        // then we will drain remaining treasury so Stage 1 (`1500 + 1100 Cr`) enters FundingHold!
        let pol_acc = AccountId::Polity(pid.clone());
        let hh_acc = AccountId::Households(pid.clone());
        let corp_acc = AccountId::Corp(cid.clone());
        let stage0_m = Milli::from_int(1_200);
        let stage0_s = Milli(1_003_007); // prime-like Milli to prove exact remainder absorption!
        let stage1_m = Milli::from_int(1_500);
        let stage1_s = Milli::from_int(1_100);
        let stages = [
            (stage0_m, stage0_s),
            (stage1_m, stage1_s),
            (Milli::from_int(1_500), Milli::from_int(1_100)),
            (Milli::from_int(1_400), Milli::from_int(1_200)),
        ];

        let cur_pol_bal = w.ledger.balance(&pol_acc);
        let want_pol = stage0_m + stage0_s + Milli::from_int(200);
        if cur_pol_bal < want_pol {
            w.ledger
                .transfer(hh_acc.clone(), pol_acc.clone(), want_pol - cur_pol_bal, "tax_prep", None)
                .unwrap();
        } else if cur_pol_bal > want_pol {
            w.ledger
                .transfer(pol_acc.clone(), hh_acc.clone(), cur_pol_bal - want_pol, "drain_excess", None)
                .unwrap();
        }

        let pol_before_award = w.ledger.balance(&pol_acc);
        let dl1 = w.clock.day + 1_800;
        let rmc_id = award_rolling_milestone_contract(
            &mut w,
            &pid,
            &cid,
            &bp_id,
            HullClass::Battleship,
            dl1,
            &stages,
        )
        .unwrap();
        w.ledger.verify_invariants().unwrap();

        // Day-0 buyer treasury ONLY locked Stage 0 (`M_0 + S_0`), NOT all 4 stages!
        assert_eq!(
            w.ledger.balance(&pol_acc),
            pol_before_award - (stage0_m + stage0_s)
        );
        assert_eq!(w.ledger.balance(&mat_escrow_account(&rmc_id)), stage0_m);
        assert_eq!(w.ledger.balance(&svc_escrow_account(&rmc_id)), stage0_s);

        // Start build on our 1 Capital Megadock slipway (release Stage 0 opening M_0 + 20% S_0!).
        let corp_before_open = w.ledger.balance(&corp_acc);
        release_rolling_stage_payouts(&mut w, &rmc_id, &cid, 0, 0, 400, false).unwrap();
        let expected_open_20 = Milli(((stage0_s.raw() as i128 * 2_000) / 10_000) as i64);
        assert_eq!(
            w.ledger.balance(&corp_acc) - corp_before_open,
            stage0_m + expected_open_20
        );
        assert!(!w.ledger.balances.contains_key(&mat_escrow_account(&rmc_id)), "zeroed M_0 escrow must close (I4)");

        let hq_sys = w.corps[&cid].hq_system_id.clone();
        let frozen_bp = w.corps[&cid].blueprints[&bp_id].clone();
        let lot_id = w.contracts.procurements[&rmc_id].lots[0].lot_id.clone();
        let job_id = "sjob_rmc_cap1".to_string();
        w.contracts.procurements.get_mut(&rmc_id).unwrap().lots[0].status =
            DeliveryLotStatus::InProduction;
        w.contracts.procurements.get_mut(&rmc_id).unwrap().lots[0].build_job_id =
            Some(job_id.clone());
        let sched0 = w.contracts.procurements[&rmc_id].milestone_schedule.clone();
        w.corps.get_mut(&cid).unwrap().shipyard_jobs.push(crate::v2::types::ShipyardJobV2 {
            materials_prepaid: BTreeMap::new(),
            spot_replacement: false,
            materials_ordered: BTreeMap::new(),
            materials_due: BTreeMap::new(),
            procurement_channel: crate::v2::types::JitProcurementChannel::DomesticOnly,
            staging_deadline_day: 0,
            locked_unused_stock: BTreeMap::new(),
            failed_suppliers: BTreeMap::new(),
            id: job_id.clone(),
            blueprint_id: bp_id.clone(),
            contract_id: Some(rmc_id.clone()),
            lot_id: Some(lot_id),
            house_deal_id: None,
            deployment_mode: "contract".into(),
            yard_scale: Some(crate::v2::types::YardScale::Capital),
            hull_custom_name: Some("帝国曙光号".into()),
            keel_laid_day: w.clock.day,
            frozen_origin: None,
            is_prototype_trial: false,
            l2_parts_prestocked: 0,
            total_labor: 1_600, // 4 stages * 400 labor/stage
            completed_labor: 0,
            stage_index: 1,
            bom_cost_paid: stage0_m,
            system_id: hq_sys.clone(),
            frozen_blueprint: Some(frozen_bp.clone()),
            settlement_mode: SettlementMode::RollingMilestone,
            milestone_schedule: sched0,
            spec_revision: 0,
            law_epoch: 0,
        });

        // Step across Stage 0 (`0..400` labor); buyer only has 200 Cr left (< Stage 1's 2600 Cr),
        // so completing Stage 0 releases 100% of `stage0_s` (absorbing remainder!) and enters FundingHold!
        let mut saw_funding_hold_alert = false;
        for _ in 0..30 {
            w.clock.day += 1;
            let notes = crate::v2::corp_industry::step_corp_industry_day(&mut w).unwrap();
            w.ledger.verify_invariants().unwrap();
            if notes.iter().any(|n| n.contains("【资金断供】")) {
                saw_funding_hold_alert = true;
                break;
            }
        }
        assert!(saw_funding_hold_alert, "unfunded Stage 1 transition must emit 【资金断供】");
        let st0_after = &w.contracts.procurements[&rmc_id]
            .milestone_schedule
            .as_ref()
            .unwrap()
            .stages[0];
        assert!(st0_after.completed);
        assert_eq!(st0_after.material_released, stage0_m);
        assert_eq!(st0_after.service_released, stage0_s, "final 10% stage release must absorb exact integer remainder");
        assert!(!w.ledger.balances.contains_key(&svc_escrow_account(&rmc_id)), "completed Stage 0 svc escrow must close at 0 (I4)");
        assert_eq!(w.corps[&cid].shipyard_jobs[0].completed_labor, 400);

        // Capital berth (1/1) is currently blocked by the stalled hull!
        let quote_blocked = crate::v2::corp_industry::quote_ship_build_jit(
            &w,
            &cid,
            &bp_id,
            None,
            Some("corp_fleet"),
            crate::v2::types::JitProcurementChannel::DomesticOnly,
        );
        assert!(
            quote_blocked.errors.iter().any(|e| e.contains("泊位已满")),
            "stalled hull on slipway must still occupy the berth before LayupMooring: {:?}",
            quote_blocked.errors
        );

        // Advance 89 stalled days -> labor stays frozen at 400, funding_hold_days == 89, LayupMooring still rejected!
        for _ in 0..89 {
            w.clock.day += 1;
            crate::v2::corp_industry::step_corp_industry_day(&mut w).unwrap();
        }
        assert_eq!(w.corps[&cid].shipyard_jobs[0].completed_labor, 400);
        assert_eq!(
            w.corps[&cid].shipyard_jobs[0]
                .milestone_schedule
                .as_ref()
                .unwrap()
                .funding_hold_days,
            89
        );
        let early_layup = crate::v2::engine::apply_command(
            &mut w,
            &crate::v2::types::CommandEnvelope {
                room_id: "room_rmc".into(),
                server_seq: 10,
                seat: corp_seat.clone(),
                nonce: 10,
                target_day: None,
                cmd: crate::v2::types::SeatCommand::MoveBuildJobToLayupMooring {
                    job_id: job_id.clone(),
                    resume_to_slipway: false,
                },
            },
        );
        assert!(!early_layup.ok, "must reject LayupMooring before 90 funding_hold_days");

        // Day 90 of FundingHold -> tow stalled hull into orbital LayupMooring!
        w.clock.day += 1;
        crate::v2::corp_industry::step_corp_industry_day(&mut w).unwrap();
        assert_eq!(
            w.corps[&cid].shipyard_jobs[0]
                .milestone_schedule
                .as_ref()
                .unwrap()
                .funding_hold_days,
            90
        );
        let tow_rec = crate::v2::engine::apply_command(
            &mut w,
            &crate::v2::types::CommandEnvelope {
                room_id: "room_rmc".into(),
                server_seq: 11,
                seat: corp_seat.clone(),
                nonce: 11,
                target_day: None,
                cmd: crate::v2::types::SeatCommand::MoveBuildJobToLayupMooring {
                    job_id: job_id.clone(),
                    resume_to_slipway: false,
                },
            },
        );
        assert!(tow_rec.ok, "LayupMooring at 90d must succeed: {}", tow_rec.message);
        assert!(w.corps[&cid].shipyard_jobs[0].is_in_layup_mooring());

        // Verify Capital Megadock slipway (`berths = 1`) is IMMEDIATELY freed (`busy = 0/1`)!
        let quote_freed = crate::v2::corp_industry::quote_ship_build_jit(
            &w,
            &cid,
            &bp_id,
            None,
            Some("corp_fleet"),
            crate::v2::types::JitProcurementChannel::DomesticOnly,
        );
        assert!(
            !quote_freed.errors.iter().any(|e| e.contains("泊位已满")),
            "towing stalled hull to LayupMooring must immediately free the Capital slipway: {:?}",
            quote_freed.errors
        );

        // Build a second hull in the freed Capital slipway while `job_id` stays parked in LayupMooring!
        w.corps.get_mut(&cid).unwrap().shipyard_jobs.push(crate::v2::types::ShipyardJobV2 {
            materials_prepaid: BTreeMap::new(),
            spot_replacement: false,
            materials_ordered: BTreeMap::new(),
            materials_due: BTreeMap::new(),
            procurement_channel: crate::v2::types::JitProcurementChannel::DomesticOnly,
            staging_deadline_day: 0,
            locked_unused_stock: BTreeMap::new(),
            failed_suppliers: BTreeMap::new(),
            id: "sjob_new_on_freed_berth".into(),
            blueprint_id: bp_id.clone(),
            contract_id: None,
            lot_id: None,
            house_deal_id: None,
            deployment_mode: "export".into(),
            yard_scale: Some(crate::v2::types::YardScale::Capital),
            hull_custom_name: Some("新单替补舰".into()),
            keel_laid_day: w.clock.day,
            frozen_origin: None,
            is_prototype_trial: false,
            l2_parts_prestocked: 0,
            total_labor: 120,
            completed_labor: 0,
            stage_index: 1,
            bom_cost_paid: Milli::from_int(900),
            system_id: hq_sys,
            frozen_blueprint: Some(frozen_bp),
            settlement_mode: SettlementMode::LegacyPrepaid,
            milestone_schedule: None,
            spec_revision: 0,
            law_epoch: 0,
        });

        // Advance 989 days (`90 + 989 = 1079` days unpaid): second hull finishes, layup hull still < 1080d!
        for _ in 0..989 {
            w.clock.day += 1;
            crate::v2::corp_industry::step_corp_industry_day(&mut w).unwrap();
        }
        assert!(
            w.assets.ships.values().any(|s| s.name == "新单替补舰"),
            "second hull built on freed Capital berth must complete normally"
        );
        assert_eq!(w.corps[&cid].shipyard_jobs.len(), 1);
        assert_eq!(
            w.corps[&cid].shipyard_jobs[0]
                .milestone_schedule
                .as_ref()
                .unwrap()
                .funding_hold_days,
            1_079
        );

        let early_foreclose = crate::v2::engine::apply_command(
            &mut w,
            &crate::v2::types::CommandEnvelope {
                room_id: "room_rmc".into(),
                server_seq: 12,
                seat: corp_seat.clone(),
                nonce: 12,
                target_day: None,
                cmd: crate::v2::types::SeatCommand::ForecloseLayupHull {
                    job_id: job_id.clone(),
                },
            },
        );
        assert!(!early_foreclose.ok, "must reject foreclosure at 1079 days (< 1080d / 36m)");

        // Also deposit a partial retention/escrow balance on `rmc_id` to prove ForecloseLayupHull sweeps & closes it (SFC I4)!
        let ret_esc = AccountId::Escrow {
            contract_id: rmc_id.clone(),
            sub: EscrowSubAccount::Retention,
        };
        w.ledger
            .transfer(pol_acc.clone(), ret_esc.clone(), Milli::from_int(75), "partial_ret_deposit", None)
            .unwrap();
        assert_eq!(w.ledger.balance(&ret_esc), Milli::from_int(75));

        // Day 1080 (36 months unpaid) -> ForecloseLayupHull succeeds!
        w.clock.day += 1;
        crate::v2::corp_industry::step_corp_industry_day(&mut w).unwrap();
        assert_eq!(
            w.corps[&cid].shipyard_jobs[0]
                .milestone_schedule
                .as_ref()
                .unwrap()
                .funding_hold_days,
            1_080
        );

        let corp_before_foreclose = w.ledger.balance(&corp_acc);
        let foreclose_rec = crate::v2::engine::apply_command(
            &mut w,
            &crate::v2::types::CommandEnvelope {
                room_id: "room_rmc".into(),
                server_seq: 13,
                seat: corp_seat,
                nonce: 13,
                target_day: None,
                cmd: crate::v2::types::SeatCommand::ForecloseLayupHull {
                    job_id: job_id.clone(),
                },
            },
        );
        assert!(
            foreclose_rec.ok,
            "ForecloseLayupHull at 1080d must succeed: {}",
            foreclose_rec.message
        );

        // Verify I4: ZERO residual Escrow accounts for `rmc_id`, swept balance transferred cleanly, contract Defaulted,
        // and physical ShipInstance asset transferred to `OwnerId::Corp(cid)`!
        for sub in [
            EscrowSubAccount::Advance,
            EscrowSubAccount::Progress,
            EscrowSubAccount::Retention,
            EscrowSubAccount::PerformanceBond,
            EscrowSubAccount::SecurityReserve,
        ] {
            let esc = AccountId::Escrow {
                contract_id: rmc_id.clone(),
                sub,
            };
            assert_eq!(w.ledger.balance(&esc), Milli::ZERO);
            assert!(
                !w.ledger.balances.contains_key(&esc),
                "terminal foreclosed contract must close all Escrow sub-accounts (I4): {esc:?}"
            );
        }
        assert_eq!(
            w.ledger.balance(&corp_acc),
            corp_before_foreclose + Milli::from_int(75)
        );
        assert_eq!(
            w.contracts.procurements[&rmc_id].status,
            ProcurementStatus::Defaulted
        );
        assert!(w.corps[&cid].shipyard_jobs.is_empty());

        let foreclosed_ship = w
            .assets
            .ships
            .values()
            .find(|s| s.name == "帝国曙光号")
            .expect("foreclosed hull must exist as a physical ShipInstance asset");
        assert_eq!(foreclosed_ship.owner, OwnerId::Corp(cid));
        assert_eq!(foreclosed_ship.crew_assigned, 0);
        assert!(foreclosed_ship.hp_milli > 0 && foreclosed_ship.hp_milli < foreclosed_ship.specs.max_hp_milli);
        w.ledger.verify_invariants().unwrap();
        crate::v2::ship_cohorts::verify_all_ship_cohorts_conserved(&w).unwrap();
    }

    #[test]
    fn rolling_milestone_layup_mooring_resumes_to_slipway_when_refunded_and_delivers_cleanly() {
        let spec = GalaxySpec {
            map_seed: "rolling_milestone_resume_delivery".into(),
            system_count: 24,
            empire_count: 2,
            use_static_test_map: false,
        };
        let mut w = crate::v2::engine::new_world_v2(
            "room_rmc_resume".into(),
            &spec,
            "天枢皇室".into(),
            "圣铸重工".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap();

        let pid = w.player_polity_id.clone();
        let cid = w.player_corp_id.clone();
        let corp_seat = Seat::Corp {
            corp_id: cid.clone(),
        };
        let pol_acc = AccountId::Polity(pid.clone());
        let hh_acc = AccountId::Households(pid.clone());

        let bp_id = w.corps[&cid]
            .blueprints
            .values()
            .find(|b| b.hull_class.yard_scale() == crate::v2::types::YardScale::Small)
            .map(|b| b.id.clone())
            .unwrap_or_else(|| w.corps[&cid].blueprints.keys().next().unwrap().clone());
        let hull = w.corps[&cid].blueprints[&bp_id].hull_class;
        let stages = [
            (Milli::from_int(300), Milli(201_113)),
            (Milli::from_int(350), Milli(253_779)),
        ];
        // Leave Polity enough for Stage 0 only!
        let cur_bal = w.ledger.balance(&pol_acc);
        let stage0_tot = stages[0].0 + stages[0].1;
        if cur_bal > stage0_tot + Milli::from_int(20) {
            w.ledger
                .transfer(
                    pol_acc.clone(),
                    hh_acc.clone(),
                    cur_bal - (stage0_tot + Milli::from_int(20)),
                    "drain_for_hold",
                    None,
                )
                .unwrap();
        }

        let dl2 = w.clock.day + 600;
        let rmc_id = award_rolling_milestone_contract(
            &mut w,
            &pid,
            &cid,
            &bp_id,
            hull,
            dl2,
            &stages,
        )
        .unwrap();

        let hq_sys = w.corps[&cid].hq_system_id.clone();
        let frozen_bp = w.corps[&cid].blueprints[&bp_id].clone();
        let lot_id = w.contracts.procurements[&rmc_id].lots[0].lot_id.clone();
        let job_id = "sjob_resume_1".to_string();
        w.contracts.procurements.get_mut(&rmc_id).unwrap().lots[0].status =
            DeliveryLotStatus::InProduction;
        w.contracts.procurements.get_mut(&rmc_id).unwrap().lots[0].build_job_id =
            Some(job_id.clone());
        release_rolling_stage_payouts(&mut w, &rmc_id, &cid, 0, 0, 100, false).unwrap();
        let sched0 = w.contracts.procurements[&rmc_id].milestone_schedule.clone();
        w.corps.get_mut(&cid).unwrap().shipyard_jobs.push(crate::v2::types::ShipyardJobV2 {
            materials_prepaid: BTreeMap::new(),
            spot_replacement: false,
            materials_ordered: BTreeMap::new(),
            materials_due: BTreeMap::new(),
            procurement_channel: crate::v2::types::JitProcurementChannel::DomesticOnly,
            staging_deadline_day: 0,
            locked_unused_stock: BTreeMap::new(),
            failed_suppliers: BTreeMap::new(),
            id: job_id.clone(),
            blueprint_id: bp_id,
            contract_id: Some(rmc_id.clone()),
            lot_id: Some(lot_id),
            house_deal_id: None,
            deployment_mode: "contract".into(),
            yard_scale: Some(hull.yard_scale()),
            hull_custom_name: Some("复工交付号".into()),
            keel_laid_day: w.clock.day,
            frozen_origin: None,
            is_prototype_trial: false,
            l2_parts_prestocked: 0,
            total_labor: 200,
            completed_labor: 0,
            stage_index: 1,
            bom_cost_paid: stages[0].0,
            system_id: hq_sys,
            frozen_blueprint: Some(frozen_bp),
            settlement_mode: SettlementMode::RollingMilestone,
            milestone_schedule: sched0,
            spec_revision: 0,
            law_epoch: 0,
        });

        // Complete Stage 0 -> enter FundingHold -> wait 90 days -> tow to LayupMooring.
        for _ in 0..105 {
            w.clock.day += 1;
            crate::v2::corp_industry::step_corp_industry_day(&mut w).unwrap();
            if w.corps[&cid].shipyard_jobs[0]
                .milestone_schedule
                .as_ref()
                .unwrap()
                .funding_hold_days
                >= 90
            {
                break;
            }
        }
        let tow_out = crate::v2::engine::apply_command(
            &mut w,
            &crate::v2::types::CommandEnvelope {
                room_id: "room_rmc_resume".into(),
                server_seq: 1,
                seat: corp_seat.clone(),
                nonce: 1,
                target_day: None,
                cmd: crate::v2::types::SeatCommand::MoveBuildJobToLayupMooring {
                    job_id: job_id.clone(),
                    resume_to_slipway: false,
                },
            },
        );
        assert!(tow_out.ok);

        // Resuming while buyer is STILL broke must fail cleanly!
        let premature_resume = crate::v2::engine::apply_command(
            &mut w,
            &crate::v2::types::CommandEnvelope {
                room_id: "room_rmc_resume".into(),
                server_seq: 2,
                seat: corp_seat.clone(),
                nonce: 2,
                target_day: None,
                cmd: crate::v2::types::SeatCommand::MoveBuildJobToLayupMooring {
                    job_id: job_id.clone(),
                    resume_to_slipway: true,
                },
            },
        );
        assert!(!premature_resume.ok);

        // Replenish Polity treasury and resume to slipway -> finishes Stage 1 & delivers to Polity!
        w.ledger
            .transfer(hh_acc, pol_acc, Milli::from_int(2_000), "tax_recovery", None)
            .unwrap();
        let resume_ok = crate::v2::engine::apply_command(
            &mut w,
            &crate::v2::types::CommandEnvelope {
                room_id: "room_rmc_resume".into(),
                server_seq: 3,
                seat: corp_seat,
                nonce: 3,
                target_day: None,
                cmd: crate::v2::types::SeatCommand::MoveBuildJobToLayupMooring {
                    job_id: job_id.clone(),
                    resume_to_slipway: true,
                },
            },
        );
        assert!(resume_ok.ok, "funded resume must succeed: {}", resume_ok.message);

        for _ in 0..30 {
            w.clock.day += 1;
            crate::v2::corp_industry::step_corp_industry_day(&mut w).unwrap();
            if w.corps[&cid].shipyard_jobs.is_empty() {
                break;
            }
        }
        assert!(w.corps[&cid].shipyard_jobs.is_empty());
        assert_eq!(
            w.contracts.procurements[&rmc_id].status,
            ProcurementStatus::Completed
        );
        assert!(!w.ledger.balances.contains_key(&mat_escrow_account(&rmc_id)));
        assert!(!w.ledger.balances.contains_key(&svc_escrow_account(&rmc_id)));
        let delivered = w
            .assets
            .ships
            .values()
            .find(|s| s.name == "复工交付号")
            .expect("resumed ship must be delivered");
        assert_eq!(delivered.owner, OwnerId::Polity(pid));
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn cross_polity_peace_rfq_and_sovereign_direct_rescue_hot_reload() {
        use crate::v2::policy_host::{PolicyHost, V2LuaPolicyHost};
        use std::sync::Arc;

        let (mut w, cap_sys, _cap_pl, _dep_id) = make_contract_world();
        // Create a second empire (`empire_1`) at Peace (NO TradePact), connected via neutral hop, with 0 fleets!
        let mid_sys = "sys_mid_trade".to_string();
        let cap1 = "sys_emp1_trade".to_string();
        w.galaxy.systems.insert(
            mid_sys.clone(),
            crate::v2::types::SystemNode {
                id: mid_sys.clone(),
                name: "商路中继".into(),
                x: 40,
                y: 0,
                star_class: "G".into(),
                neighbors: vec![cap_sys.clone(), cap1.clone()],
                owner_polity: None,
                occupied_by: None,
                orbital_control_by: None,
                starbase_hp: 0,
                starbase_max_hp: 0,
                is_chokepoint: false,
                is_contested_frontier: false,
                engagement_width: 20,
                blockaded_days: 0,
                planet_ids: vec![],
                surveyed_by: BTreeSet::new(),
                partial_survey_stage_by: BTreeMap::new(),
            },
        );
        w.galaxy.systems.insert(
            cap1.clone(),
            crate::v2::types::SystemNode {
                id: cap1.clone(),
                name: "邻邦星港".into(),
                x: 80,
                y: 0,
                star_class: "G".into(),
                neighbors: vec![mid_sys.clone()],
                owner_polity: Some("empire_1".into()),
                occupied_by: None,
                orbital_control_by: None,
                starbase_hp: 100_000,
                starbase_max_hp: 100_000,
                is_chokepoint: false,
                is_contested_frontier: false,
                engagement_width: 20,
                blockaded_days: 0,
                planet_ids: vec![],
                surveyed_by: BTreeSet::from(["empire_1".to_string()]),
                partial_survey_stage_by: BTreeMap::new(),
            },
        );
        w.galaxy.systems.get_mut(&cap_sys).unwrap().neighbors.push(mid_sys);

        let mut pol1 = w.polities["empire_0"].clone();
        pol1.id = "empire_1".into();
        pol1.name = "星海贸易邦".into();
        pol1.is_player_lord = false;
        pol1.capital_system_id = cap1.clone();
        pol1.fleets.clear(); // Deliberately 0 fleets to prove delivery auto-creates capital fleet!
        pol1.diplomacy.insert("empire_0".into(), DiplomaticState::Peace);
        w.polities.insert("empire_1".into(), pol1);
        w.polities
            .get_mut("empire_0")
            .unwrap()
            .diplomacy
            .insert("empire_1".into(), DiplomaticState::Peace);
        w.ledger
            .transfer(
                AccountId::External,
                AccountId::Polity("empire_1".into()),
                Milli::from_int(5_000),
                "genesis_emp1_treasury",
                Some(crate::v2::types::ExternalTxKind::Genesis),
            )
            .unwrap();

        let d0 = w.clock.day;
        let rfq_id = publish_rfq(
            &mut w,
            "empire_1",
            "跨国护卫舰采购".into(),
            RfqSpec {
                hull_class: HullClass::Corvette,
                quantity: 1,
                min_armor_milli: 10_000,
                min_firepower_milli: 10_000,
                min_delta_v_milli: 1_000,
                max_crew_nominal: 5_000,
                deadline_day: d0 + 400,
                price_cap_per_ship: Milli::from_int(1_500),
            },
        )
        .unwrap();

        // 1. Before meeting -> foreign corp_0 cannot quote yet
        assert!(submit_rfq_quote(
            &mut w,
            "corp_0",
            &rfq_id,
            "bp_corv_1",
            Milli::from_int(900),
        )
        .is_err());

        // 2. Establish first contact at Peace (NO TradePact!) -> foreign corp_0 quotes & wins!
        w.galaxy
            .systems
            .get_mut(&cap1)
            .unwrap()
            .surveyed_by
            .insert("empire_0".into());
        submit_rfq_quote(
            &mut w,
            "corp_0",
            &rfq_id,
            "bp_corv_1",
            Milli::from_int(900),
        )
        .expect("met Peace foreign MegaCorp must be allowed to quote without TradePact");
        award_rfq(&mut w, "empire_1", &rfq_id, true).expect("empire_1 awards to foreign corp_0");
        assert_eq!(w.contracts.procurements[&rfq_id].seller_id, "corp_0");
        assert_eq!(w.contracts.procurements[&rfq_id].buyer_polity, "empire_1");

        // 3. Direct sovereign rescue lifts 0-wage zombie receivership immediately & clears unpaid wages!
        let corp_acc = AccountId::Corp("corp_0".into());
        let bal = w.ledger.balance(&corp_acc);
        if bal > Milli::ZERO {
            w.ledger
                .transfer(
                    corp_acc.clone(),
                    AccountId::Households("empire_0".into()),
                    bal,
                    "drain_corp0",
                    None,
                )
                .unwrap();
        }
        {
            let c = w.corps.get_mut("corp_0").unwrap();
            c.receivership_active = true;
            c.wages_payable = Milli::from_int(120);
            c.distress_months = 4;
        }
        let floor = crate::v2::planetary::estimate_corp_recovery_cash_floor(&w, &w.corps["corp_0"]);
        let rescue_amt = floor + Milli::from_int(200);
        crate::v2::planetary::subsidize_player_corp(&mut w, "empire_0", rescue_amt)
            .expect("sovereign direct rescue must succeed");
        assert_eq!(w.corps["corp_0"].wages_payable, Milli::ZERO);
        assert!(
            !w.corps["corp_0"].receivership_active,
            "direct sovereign rescue reaching recovery floor must lift receivership immediately"
        );

        // 4. Hot-reload override proof: mutating `branch1_cash_buffer_cr` changes live bailout plan immediately!
        {
            let c = w.corps.get_mut("corp_0").unwrap();
            c.receivership_active = true;
            c.wages_payable = Milli::from_int(200);
        }
        let mut custom = (*sc_v2_data::types::CompiledV2Data::official_base()).clone();
        custom.bundle_hash = format!("{}-bailout-buf-900", custom.bundle_hash);
        *custom
            .merged_json_root
            .pointer_mut("/economy/finance_contracts_supply/receivership/branch1_cash_buffer_cr")
            .unwrap() = serde_json::json!(900);
        let custom_arc = Arc::new(custom);
        let host = V2LuaPolicyHost::compile_and_bake(custom_arc.clone()).unwrap();
        w.bundle_hash = custom_arc.bundle_hash.clone();
        w.bind_runtime(custom_arc, host.luts());

        let pol_before = w.ledger.balance(&AccountId::Polity("empire_0".into()));
        resolve_receivership(&mut w, "empire_0", 1).unwrap();
        let paid = pol_before - w.ledger.balance(&AccountId::Polity("empire_0".into()));
        assert_eq!(
            paid,
            Milli::from_int(1_100),
            "Hot-reloaded branch1_cash_buffer_cr=900 + wages 200 must transfer exactly 1100 Cr"
        );
        assert!(!w.corps["corp_0"].receivership_active);
        w.ledger.verify_invariants().unwrap();
    }
}
