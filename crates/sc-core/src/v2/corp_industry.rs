//! Hardcore 4-Tier Industrial Chain (L0 Raw -> L1 Multi-Input Materials -> L2 Certified Subsystems -> L3 Drydock),
//! 4 Parallel Specialized Workshops, Tooling Improvements, Shift Policy, Planetary Workforce Coupling,
//! Slot-Topology Modular Ship Engineering (Power / Thermal / Structural Mass / Tsiolkovsky Delta-v),
//! Whole-Ship Prototype Sea Trials -> Series Maturity Curve, and True Noble House / Lien Shipyard Closure.
//!
//! Hard invariants:
//! - 100% pure-integer fixed-point arithmetic (`Milli(i64)` / `i64` / `i128` / `bp`), ZERO `f64`.
//! - Deterministic `BTreeMap` / `BTreeSet` only (ZERO `HashMap`), ZERO Lua calls.
//! - Every monetary & escrow leg commits via `world.ledger` honoring SFC I1–I4.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::hooks::CoreError;
use crate::milli::{ln_milli_ratio, Milli};
use crate::v2::contracts;
use crate::v2::corp_science::{
    init_corp_science, is_process_unlocked, record_whole_ship_sea_trial_feedback,
};
use crate::v2::ledger::Posting;
use crate::v2::military::is_warship;
use crate::v2::types::{
    AccountId, BlueprintSlotInstallV2, BlueprintV2, ComponentCategory, ComponentDevStage,
    CorpDoctrine, CorpState, DeliveryLotStatus, EscrowSubAccount, ExternalTxKind, FactoryJobV2,
    FleetDoctrine, FleetV2, FrozenShipSpecs, HouseDealOffer, HullClass, HullSlotDefV2, ItemKey,
    LocationId, OwnerId, ProcurementStatus, ShipInstance, ShipyardJobV2, WorkshopLineState,
    WorldV2,
};
use crate::v2::vic3_economy;

#[inline]
fn round_div_i128(num: i128, den: i128) -> i128 {
    if den <= 0 {
        return 0;
    }
    if num >= 0 {
        (num + den / 2) / den
    } else {
        (num - den / 2) / den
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

/// Static catalog metadata for the 3 Turn-1/Mid-game Industrial Tooling Utility Improvements.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolingCatalogEntry {
    pub id: &'static str,
    pub name: &'static str,
    pub summary: &'static str,
    pub cash_cost: i64,
    pub material_id: &'static str,
    pub material_qty: i64,
}

pub const TOOLING_CATALOG: &[ToolingCatalogEntry] = &[
    ToolingCatalogEntry {
        id: "imp_quick_jig",
        name: "模块化快换龙骨工装夹具",
        summary: "标准化轨道泊位激光定位夹具，全船坞日总装工时效率 +15%。",
        cash_cost: 260,
        material_id: "composites",
        material_qty: 12,
    },
    ToolingCatalogEntry {
        id: "imp_weld_phased_qa",
        name: "相控阵超声波自动焊缝质检",
        summary: "消除船壳焊缝微裂纹，全系定型舰船基础可靠度 +250 bp，L2 部件总装线日产能 +20%。",
        cash_cost: 320,
        material_id: "alloys",
        material_qty: 14,
    },
    ToolingCatalogEntry {
        id: "imp_cryo_reclaim_loop",
        name: "黑体辐射涂层与余热回收回路",
        summary: "全舰外壁有效辐射散热能力 +10%，超导洁净室日产能 +25%。",
        cash_cost: 360,
        material_id: "superconductors",
        material_qty: 10,
    },
];

/// Initialize the 4 specialized parallel industrial workshops for a corporation.
pub fn init_corp_workshops() -> BTreeMap<String, WorkshopLineState> {
    let mut map = BTreeMap::new();
    for (id, name, daily) in [
        ("foundry", "重冶金与装甲轧制车间", 16u32),
        ("synthetics", "复合材料与民品合成坊", 16u32),
        ("cleanroom", "超导微电子洁净室", 14u32),
        ("subsystem_line", "L2 核心子系统总装线", 20u32),
    ] {
        map.insert(
            id.to_string(),
            WorkshopLineState {
                id: id.to_string(),
                name: name.to_string(),
                level: 1,
                base_daily_labor: daily,
            },
        );
    }
    map
}

/// Authoritative 2D modular slot topology for all 7 V2 hull classes (`stern / internal / exterior / hardpoint`).
pub fn hull_slot_layout(hull_class: HullClass) -> Vec<HullSlotDefV2> {
    let s = |slot_id: &str, zone: &str, label: &str, x: i32, y: i32| HullSlotDefV2 {
        slot_id: slot_id.to_string(),
        zone: zone.to_string(),
        label: label.to_string(),
        x,
        y,
    };
    match hull_class {
        HullClass::Corvette => vec![
            s("stern_1", "stern", "主推进尾舱", 52, 75),
            s("core_1", "internal", "核心动力舱", 118, 75),
            s("bridge_1", "internal", "战术飞控舰桥", 174, 75),
            s("util_1", "internal", "通用燃料/结构舱", 146, 102),
            s("ext_1", "exterior", "上舷外壁散热/装甲", 146, 44),
            s("ext_2", "exterior", "下舷外壁散热/装甲", 202, 104),
            s("hp_1", "hardpoint", "舰首主武器挂架", 236, 75),
        ],
        HullClass::Destroyer => vec![
            s("stern_1", "stern", "左舷推进尾舱", 48, 58),
            s("stern_2", "stern", "右舷推进尾舱", 48, 92),
            s("core_1", "internal", "主反应堆舱", 114, 75),
            s("bridge_1", "internal", "战术飞控舰桥", 172, 75),
            s("util_1", "internal", "辅助燃料/承力舱", 144, 98),
            s("ext_1", "exterior", "左舷热控/装甲带", 136, 38),
            s("ext_2", "exterior", "右舷热控/装甲带", 136, 112),
            s("hp_1", "hardpoint", "前甲板一号炮塔", 224, 58),
            s("hp_2", "hardpoint", "前甲板二号炮塔", 224, 92),
        ],
        HullClass::Cruiser => vec![
            s("stern_1", "stern", "一号主推进阵列", 42, 56),
            s("stern_2", "stern", "二号主推进阵列", 42, 94),
            s("core_1", "internal", "一号主聚变堆舱", 104, 62),
            s("core_2", "internal", "二号副堆/增程燃料舱", 104, 88),
            s("bridge_1", "internal", "装甲指挥舰桥", 164, 75),
            s("util_1", "internal", "中段龙骨/损管舱", 164, 102),
            s("ext_1", "exterior", "左舷主散热翼阵", 134, 32),
            s("ext_2", "exterior", "右舷主散热翼阵", 134, 118),
            s("ext_3", "exterior", "重装防弹装甲穹顶", 196, 36),
            s("hp_1", "hardpoint", "舰首左联装重炮", 238, 56),
            s("hp_2", "hardpoint", "舰首右联装重炮", 238, 94),
        ],
        HullClass::Battleship => vec![
            s("stern_1", "stern", "左翼重型推进器", 36, 50),
            s("stern_2", "stern", "中轴重型推进器", 36, 75),
            s("stern_3", "stern", "右翼重型推进器", 36, 100),
            s("core_1", "internal", "前主反应堆核心", 98, 60),
            s("core_2", "internal", "后主反应堆核心", 98, 90),
            s("bridge_1", "internal", "旗舰中央指挥核心", 158, 75),
            s("util_1", "internal", "一号承力/燃料舱", 158, 50),
            s("util_2", "internal", "二号承力/燃料舱", 158, 100),
            s("ext_1", "exterior", "左舷超导散热阵列", 128, 24),
            s("ext_2", "exterior", "右舷超导散热阵列", 128, 126),
            s("ext_3", "exterior", "主装甲带侧翼", 196, 28),
            s("hp_1", "hardpoint", "一号主炮塔基座", 224, 52),
            s("hp_2", "hardpoint", "二号主炮塔基座", 254, 75),
            s("hp_3", "hardpoint", "三号副炮/防空基座", 224, 98),
        ],
        HullClass::Mining => vec![
            s("stern_1", "stern", "工业推进尾舱", 54, 75),
            s("core_1", "internal", "工业反应堆舱", 112, 75),
            s("bridge_1", "internal", "作业飞控驾驶舱", 164, 58),
            s("util_1", "internal", "主选矿激光阵列舱", 216, 75),
            s("util_2", "internal", "矿石集装货舱/燃料舱", 164, 94),
            s("ext_1", "exterior", "外壁工业散热翼", 138, 40),
        ],
        HullClass::Freighter => vec![
            s("stern_1", "stern", "远洋主推进舱", 46, 75),
            s("core_1", "internal", "长航时动力舱", 102, 75),
            s("bridge_1", "internal", "航运导航舰桥", 232, 75),
            s("util_1", "internal", "一号标准化重货舱", 146, 58),
            s("util_2", "internal", "二号标准化重货舱", 146, 92),
            s("util_3", "internal", "远洋增程燃料/三号舱", 190, 75),
            s("ext_1", "exterior", "外壁散热与护板", 146, 34),
        ],
        HullClass::Colony => vec![
            s("stern_1", "stern", "左推进尾舱", 44, 58),
            s("stern_2", "stern", "右推进尾舱", 44, 92),
            s("core_1", "internal", "大功率维生反应堆", 104, 75),
            s("bridge_1", "internal", "深空拓荒舰桥", 236, 75),
            s("util_1", "internal", "一号生态休眠建城舱", 156, 58),
            s("util_2", "internal", "二号物资/远航燃料舱", 156, 92),
            s("ext_1", "exterior", "左舷维生散热翼", 142, 32),
            s("ext_2", "exterior", "右舷辐射防护甲", 142, 118),
        ],
    }
}

/// Hull structural baseline constants:
/// `(base_dry_mass, base_max_struct_mass, base_fuel_mass, base_hp, base_armor, base_labor, hull_scale_bp)`
fn hull_frame_constants(hull_class: HullClass) -> (i64, i64, i64, i64, i64, u32, i64) {
    match hull_class {
        HullClass::Corvette => (95_000, 470_000, 95_000, 190_000, 26_000, 130, 10_000),
        HullClass::Destroyer => (220_000, 950_000, 210_000, 440_000, 52_000, 280, 16_000),
        HullClass::Cruiser => (640_000, 2_350_000, 520_000, 1_150_000, 112_000, 640, 32_000),
        HullClass::Battleship => (1_580_000, 5_350_000, 1_150_000, 2_650_000, 205_000, 1_320, 56_000),
        HullClass::Mining => (180_000, 680_000, 135_000, 180_000, 18_000, 150, 11_500),
        HullClass::Freighter => (250_000, 1_180_000, 210_000, 220_000, 20_000, 175, 13_500),
        HullClass::Colony => (520_000, 1_850_000, 410_000, 390_000, 28_000, 420, 22_000),
    }
}

/// Auto-synthesize a valid balanced slot loadout using the corporation's best Certified components
/// (or Gen-0 baseline parts) matching a requested preset/tier profile.
pub fn synthesize_slots_for_hull(
    corp: Option<&CorpState>,
    hull_class: HullClass,
    automation_tier: u8,
    armor_heavy: bool,
) -> Vec<BlueprintSlotInstallV2> {
    let fallback_sci = init_corp_science("synth_default");
    let sci = corp.map(|c| &c.science).unwrap_or(&fallback_sci);

    let best_for = |cat: ComponentCategory, pref_sub: Option<&str>, fallback_id: &str| -> String {
        sci.components
            .values()
            .filter(|c| {
                c.stage == ComponentDevStage::Certified
                    && c.category == cat
                    && pref_sub.is_none_or(|ps| c.subtype == ps)
            })
            .max_by(|a, b| {
                let sa = a.measured_specs.as_ref().unwrap_or(&a.predicted_specs);
                let sb = b.measured_specs.as_ref().unwrap_or(&b.predicted_specs);
                sa.innovation_score_bp
                    .cmp(&sb.innovation_score_bp)
                    .then_with(|| a.id.cmp(&b.id))
            })
            .map(|c| c.id.clone())
            .unwrap_or_else(|| fallback_id.to_string())
    };

    let thr_id = best_for(ComponentCategory::Thruster, None, "comp_gen0_thruster");
    let reac_id = best_for(ComponentCategory::Reactor, None, "comp_gen0_reactor");
    let rad_id = best_for(ComponentCategory::Radiator, None, "comp_gen0_radiator");
    let wpn_id = best_for(ComponentCategory::Weapon, None, "comp_gen0_railgun");
    let av_id = if automation_tier > 0 {
        best_for(
            ComponentCategory::Avionics,
            Some("neural_auto_bridge"),
            "comp_gen0_auto_cic",
        )
    } else {
        best_for(
            ComponentCategory::Avionics,
            Some("manual_cic"),
            "comp_gen0_avionics",
        )
    };
    let arm_id = best_for(
        ComponentCategory::Payload,
        Some("reactive_armor"),
        "comp_gen0_armor",
    );
    let fuel_id = best_for(
        ComponentCategory::Payload,
        Some("fuel_tank"),
        "comp_gen0_fuel",
    );
    let brace_id = best_for(
        ComponentCategory::Payload,
        Some("keel_brace"),
        "comp_gen0_brace",
    );
    let mine_id = best_for(
        ComponentCategory::Payload,
        Some("mining_rig"),
        "comp_gen0_mining",
    );
    let cargo_id = best_for(
        ComponentCategory::Payload,
        Some("cargo_bay"),
        "comp_gen0_cargo",
    );
    let col_id = best_for(
        ComponentCategory::Payload,
        Some("colony_pod"),
        "comp_gen0_colony",
    );

    let layout = hull_slot_layout(hull_class);
    let mut installs = Vec::with_capacity(layout.len());
    let mut ext_idx = 0usize;
    let mut util_idx = 0usize;

    for slot in layout {
        let comp_id = match slot.zone.as_str() {
            "stern" => thr_id.clone(),
            "hardpoint" => wpn_id.clone(),
            "exterior" => {
                ext_idx += 1;
                // Always install at least 1 Radiator (2 on Cruiser/Battleship) so thermal balance holds!
                let min_rads = if matches!(hull_class, HullClass::Cruiser | HullClass::Battleship) {
                    2
                } else {
                    1
                };
                if ext_idx <= min_rads || !armor_heavy {
                    if ext_idx <= min_rads {
                        rad_id.clone()
                    } else {
                        arm_id.clone()
                    }
                } else {
                    arm_id.clone()
                }
            }
            _ => {
                // "internal"
                if slot.slot_id.starts_with("core") {
                    reac_id.clone()
                } else if slot.slot_id.starts_with("bridge") {
                    av_id.clone()
                } else {
                    util_idx += 1;
                    match hull_class {
                        HullClass::Mining => {
                            if util_idx == 1 {
                                mine_id.clone()
                            } else {
                                cargo_id.clone()
                            }
                        }
                        HullClass::Freighter => {
                            if util_idx <= 2 {
                                cargo_id.clone()
                            } else {
                                fuel_id.clone()
                            }
                        }
                        HullClass::Colony => {
                            if util_idx == 1 {
                                col_id.clone()
                            } else {
                                fuel_id.clone()
                            }
                        }
                        _ => {
                            if armor_heavy && util_idx == 1 {
                                brace_id.clone()
                            } else {
                                fuel_id.clone()
                            }
                        }
                    }
                }
            }
        };
        installs.push(BlueprintSlotInstallV2 {
            slot_id: slot.slot_id,
            component_id: comp_id,
        });
    }

    installs
}

/// Authoritative Pure-Integer Modular Ship Blueprint Evaluator:
/// Enforces slot-zone placement, component certification, Power Balance (`P_gen >= P_draw`),
/// Thermal Balance (`Q_rad >= Q_heat`), Structural Mass Limit (`m_wet <= M_max_struct`),
/// and Tsiolkovsky Rocket Equation (`Delta-v`).
pub fn evaluate_modular_blueprint_specs(
    corp: Option<&CorpState>,
    hull_class: HullClass,
    slots: &[BlueprintSlotInstallV2],
    process_id: &str,
) -> FrozenShipSpecs {
    let fallback_sci = init_corp_science("eval_default");
    let sci = corp.map(|c| &c.science).unwrap_or(&fallback_sci);
    let empty_tooling = std::collections::BTreeSet::new();
    let tooling = corp.map(|c| &c.unlocked_tooling).unwrap_or(&empty_tooling);

    let (base_dry, base_max_struct, base_fuel, base_hp, base_armor, base_labor, hull_scale_bp) =
        hull_frame_constants(hull_class);
    let layout = hull_slot_layout(hull_class);

    // Frame process modifier:
    let (proc_mass_bp, proc_rel_delta, proc_labor_bp, proc_bom_bp): (i64, i64, i64, i64) =
        match process_id {
            "proc_budget_cast" => (11_000, -400, 8_600, 8_600),
            "proc_precision_light" => (8_500, 350, 11_600, 11_400),
            "proc_mil_spec" => (10_400, 650, 12_400, 12_400),
            "proc_cryo_thermal" => (9_300, 450, 11_800, 11_800),
            _ => (10_000, 0, 10_000, 10_000),
        };

    let mut errors = Vec::new();
    if let Some(c) = corp {
        if !is_process_unlocked(&c.science, &c.unlocked_tags, process_id) {
            errors.push(format!(
                "船体工艺 `{process_id}` 尚未通过材料科学表征解锁"
            ));
        }
    }

    let mut dry_mass = round_div_i128(base_dry as i128 * proc_mass_bp as i128, 10_000) as i64;
    let mut max_struct = base_max_struct;
    let mut fuel_mass = base_fuel;
    let mut cargo_cap = 0i64;
    let mut hp_milli = base_hp;
    let mut armor_milli = base_armor;
    let mut firepower_milli = 0i64;
    let mut pen_max_milli = 15_000i64;
    let mut power_gen = 0i64;
    let mut power_draw = 4_000i64; // Hull life-support baseline
    let mut heat_gen = 3_500i64;
    let mut heat_diss: i64; // Hull passive blackbody skin radiation (scaled by hull size)
    let mut total_thrust = 0i64;
    let mut isp_weighted_num: i128 = 0;
    let mut thrust_for_isp: i128 = 0;
    let mut crew_red_bp = 0u32;
    let mut mining_yield_bp = 0u32;
    let mut colony_speed_bp = 0u32;
    let mut screen_bonus_bp = 0u32;
    let mut rel_sum: i64 = 0;
    let mut rel_cnt: i64 = 0;
    let mut total_labor: u32 =
        (round_div_i128(base_labor as i128 * proc_labor_bp as i128, 10_000) as u32).max(30);

    let mut material_bom: BTreeMap<String, Milli> = BTreeMap::new();
    let mut part_bom: BTreeMap<String, u32> = BTreeMap::new();

    // Base hull frame structural alloys + composites + armor_plate
    let scale_frame_mat = |base_milli: i64| -> Milli {
        let q = round_div_i128(
            round_div_i128(base_milli as i128 * hull_scale_bp as i128, 10_000)
                * proc_bom_bp as i128,
            10_000,
        )
        .max(1_000) as i64;
        Milli(q)
    };
    material_bom.insert("alloys".into(), scale_frame_mat(16_000));
    material_bom.insert("composites".into(), scale_frame_mat(6_000));
    material_bom.insert("armor_plate".into(), scale_frame_mat(5_000));
    material_bom.insert("energy".into(), scale_frame_mat(8_000));

    let mut seen_slots = std::collections::BTreeSet::new();
    let mut thr_cnt = 0u32;
    let mut reac_cnt = 0u32;
    let mut rad_cnt = 0u32;
    let mut av_cnt = 0u32;
    let mut wpn_cnt = 0u32;
    let mut doctrine_counts: BTreeMap<String, u32> = BTreeMap::new();

    // Scale component output cleanly with hull frame size (capital ship slots mount capital-scale arrays)
    let slot_scale_bp: i64 = match hull_class {
        HullClass::Corvette | HullClass::Mining => 10_000,
        HullClass::Freighter => 12_000,
        HullClass::Destroyer | HullClass::Colony => 15_000,
        HullClass::Cruiser => 26_000,
        HullClass::Battleship => 42_000,
    };
    // Larger hull outer skin radiates proportionally more passive blackbody heat
    heat_diss = round_div_i128(10_000i128 * slot_scale_bp as i128, 10_000) as i64;

    for inst in slots {
        if !seen_slots.insert(inst.slot_id.clone()) {
            errors.push(format!("槽位 `{}` 存在重复安装", inst.slot_id));
            continue;
        }
        let Some(slot_def) = layout.iter().find(|s| s.slot_id == inst.slot_id) else {
            errors.push(format!(
                "舰体 {:?} 不存在槽位 `{}`",
                hull_class, inst.slot_id
            ));
            continue;
        };
        let Some(comp) = sci
            .components
            .get(&inst.component_id)
            .or_else(|| fallback_sci.components.get(&inst.component_id))
        else {
            errors.push(format!(
                "槽位 `{}` 引用了不存在的部件 `{}`",
                slot_def.label, inst.component_id
            ));
            continue;
        };

        if comp.stage != ComponentDevStage::Certified {
            errors.push(format!(
                "部件「{}」尚未通过台架试车定型 (Certified)，不可装舰量产",
                comp.name
            ));
        }

        let req_zone = comp.category.allowed_zone(&comp.subtype);
        if req_zone != slot_def.zone {
            errors.push(format!(
                "部件「{}」仅限安装于 `{}` 分区，不能装入 `{}` ({})",
                comp.name, req_zone, slot_def.label, slot_def.zone
            ));
            continue;
        }

        let cs = comp.measured_specs.as_ref().unwrap_or(&comp.predicted_specs);
        let sc = |v: i64| -> i64 { round_div_i128(v as i128 * slot_scale_bp as i128, 10_000) as i64 };

        dry_mass += sc(cs.mass_milli);
        max_struct += sc(cs.struct_cap_bonus_milli);
        fuel_mass += sc(cs.fuel_cap_milli);
        cargo_cap += sc(cs.cargo_cap_milli);
        hp_milli += sc(cs.hp_bonus_milli);
        armor_milli += sc(cs.armor_milli);
        firepower_milli += sc(cs.firepower_milli);
        if cs.penetration_milli > 0 {
            pen_max_milli = pen_max_milli.max(sc(cs.penetration_milli));
        }
        power_gen += sc(cs.power_gen_milli);
        power_draw += sc(cs.power_draw_milli);
        heat_gen += sc(cs.heat_gen_milli);
        heat_diss += sc(cs.heat_diss_milli);
        if cs.thrust_milli > 0 {
            let t = sc(cs.thrust_milli);
            total_thrust += t;
            isp_weighted_num += (t as i128) * (cs.isp_milli as i128);
            thrust_for_isp += t as i128;
        }
        crew_red_bp = crew_red_bp.max(cs.crew_reduction_bp);
        mining_yield_bp = mining_yield_bp.saturating_add(cs.mining_yield_bp);
        colony_speed_bp = colony_speed_bp.max(cs.colony_speed_bp);
        screen_bonus_bp = screen_bonus_bp.saturating_add(cs.screen_bonus_bp);
        rel_sum += cs.reliability_bp as i64;
        rel_cnt += 1;

        let part_mult = ((slot_scale_bp + 5_000) / 10_000).max(1) as u32;
        total_labor += cs.unit_labor_hours * part_mult;
        *part_bom.entry(comp.id.clone()).or_insert(0) += part_mult;
        for (mat_id, &q) in &cs.unit_bom {
            let scaled_q = q.mul_bp(slot_scale_bp);
            *material_bom.entry(mat_id.clone()).or_insert(Milli::ZERO) += scaled_q;
        }

        match comp.category {
            ComponentCategory::Thruster => thr_cnt += 1,
            ComponentCategory::Reactor => reac_cnt += 1,
            ComponentCategory::Radiator => rad_cnt += 1,
            ComponentCategory::Avionics => av_cnt += 1,
            ComponentCategory::Weapon => {
                wpn_cnt += 1;
                *doctrine_counts.entry(comp.subtype.clone()).or_insert(0) += 1;
            }
            ComponentCategory::Payload => {}
        }
    }

    if tooling.contains("imp_cryo_reclaim_loop") {
        heat_diss = round_div_i128(heat_diss as i128 * 11_000, 10_000) as i64;
    }

    // Core subsystem presence rules
    if thr_cnt == 0 {
        errors.push("缺少尾部推进器总成 (stern)".into());
    }
    if reac_cnt == 0 {
        errors.push("缺少内舱反应堆堆芯 (internal)".into());
    }
    if rad_cnt == 0 {
        errors.push("缺少外壁散热翼阵 (exterior)".into());
    }
    if av_cnt == 0 {
        errors.push("缺少飞控舰桥核心 (internal)".into());
    }
    if is_warship(hull_class) && wpn_cnt == 0 {
        errors.push("军用作战舰体必须至少挂载 1 门主武备 (hardpoint)".into());
    }
    if hull_class == HullClass::Mining && mining_yield_bp == 0 {
        errors.push("深空采矿船必须安装至少 1 座「激光选矿阵列」".into());
    }
    if hull_class == HullClass::Freighter && cargo_cap == 0 {
        errors.push("星际货船必须安装至少 1 座「标准化集装箱货舱」".into());
    }
    if hull_class == HullClass::Colony && colony_speed_bp == 0 {
        errors.push("拓荒殖民船必须安装至少 1 座「生态建城休眠舱」".into());
    }

    let wet_mass_milli = dry_mass + fuel_mass + cargo_cap / 2;

    // 3 Hard Coupled Physics Constraints: Power, Thermal, Structural Load
    if power_gen < power_draw {
        errors.push(format!(
            "能源赤字：发电 {}.{} MW < 满载功耗 {}.{} MW（请换装更高输出聚变堆或降低高耗能武备/自动化）",
            power_gen / 1_000,
            (power_gen.unsigned_abs() % 1_000) / 100,
            power_draw / 1_000,
            (power_draw.unsigned_abs() % 1_000) / 100
        ));
    }
    if heat_diss < heat_gen {
        errors.push(format!(
            "热控过载：外壁散热 {}.{} MW < 满载产热 {}.{} MW（请在外壁槽增设散热翼阵或研发微通道热控）",
            heat_diss / 1_000,
            (heat_diss.unsigned_abs() % 1_000) / 100,
            heat_gen / 1_000,
            (heat_gen.unsigned_abs() % 1_000) / 100
        ));
    }
    if wet_mass_milli > max_struct {
        errors.push(format!(
            "龙骨超重：满载湿重 {} t > 结构承重上限 {} t（请加装龙骨加强桁架或采用纳米复合轻量化工艺）",
            wet_mass_milli / 1000,
            max_struct / 1000
        ));
    }

    let eff_isp_milli = if thrust_for_isp > 0 {
        (isp_weighted_num / thrust_for_isp) as i64
    } else {
        14_000
    };
    let ln_ratio = ln_milli_ratio((dry_mass + fuel_mass).max(1) as u64, dry_mass.max(1) as u64);
    let delta_v_milli = round_div_i128(eff_isp_milli as i128 * ln_ratio as i128, 1_000) as i64;
    let accel_milli = if wet_mass_milli > 0 {
        (round_div_i128(total_thrust as i128 * 1_000, wet_mass_milli as i128) as i64)
            .clamp(600, 18_000)
    } else {
        1_000
    };

    let avg_comp_rel = if rel_cnt > 0 {
        rel_sum / rel_cnt
    } else {
        8_800
    };
    let weld_qa_bonus = if tooling.contains("imp_weld_phased_qa") {
        250
    } else {
        0
    };
    let reliability_bp = (avg_comp_rel + proc_rel_delta + weld_qa_bonus).clamp(5_500, 9_950) as u32;

    let base_crew = hull_class.base_crew_nominal() as i128;
    let crew_nominal =
        (round_div_i128(base_crew * (10_000 - crew_red_bp.min(5_500) as i128), 10_000) as u32)
            .max(4);
    let crew_min = crew_nominal.div_ceil(2);

    let supply_per_day_milli = (hull_class.command_size() as i64) * 550 + power_draw / 25;

    // Reference estimated cost in Milli trade
    let mut bom_cost_raw: i128 = 0;
    for (res, &q) in &material_bom {
        let ref_p: i128 = match res.as_str() {
            "alloys" => 6,
            "armor_plate" => 8,
            "composites" => 6,
            "superconductors" => 10,
            "consumer_goods" => 4,
            "energy" => 2,
            _ => 3,
        };
        bom_cost_raw += (q.raw() as i128) * ref_p;
    }
    let labor_cost_raw: i128 = (total_labor as i128) * 320;
    let estimated_cost = Milli((bom_cost_raw + labor_cost_raw) as i64);

    let weapon_doctrine = doctrine_counts
        .into_iter()
        .max_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)))
        .map(|(k, _)| k)
        .unwrap_or_else(|| {
            if is_warship(hull_class) {
                "railgun".to_string()
            } else {
                "civilian".to_string()
            }
        });

    FrozenShipSpecs {
        hull_class,
        dry_mass_milli: dry_mass,
        wet_mass_milli,
        accel_milli,
        delta_v_milli,
        armor_milli,
        firepower_milli: firepower_milli.max(if is_warship(hull_class) { 10_000 } else { 6_000 }),
        penetration_milli: pen_max_milli,
        max_hp_milli: hp_milli,
        reliability_bp,
        crew_nominal,
        crew_min,
        automation_bp: crew_red_bp,
        supply_per_day_milli,
        labor_hours: total_labor,
        material_bom,
        estimated_cost,
        max_structural_mass_milli: max_struct,
        power_gen_milli: power_gen,
        power_draw_milli: power_draw,
        heat_gen_milli: heat_gen,
        heat_diss_milli: heat_diss,
        cargo_cap_milli: cargo_cap,
        mining_yield_bp,
        colony_speed_bp,
        screen_bonus_bp,
        weapon_doctrine,
        part_bom,
        valid: errors.is_empty(),
        validation_errors: errors,
    }
}

/// Series Production Learning Curve: returns `(maturity_bp, effective_labor_mult_bp, reliability_bonus_bp)`.
/// - First build (`!prototype_tested && built_count == 0`): Prototype Sea Trial (`11200 bp` = +12% labor).
/// - Mature series builds: `maturity_bp` climbs `0 -> 10000`, cutting drydock labor down to `7800 bp` (-22%)
///   and adding up to `+450 bp` reliability!
pub fn blueprint_maturity_profile(prototype_tested: bool, built_count: u32) -> (u32, i64, u32) {
    if !prototype_tested && built_count == 0 {
        return (0, 11_200, 0);
    }
    let mat_bp = (built_count.saturating_mul(1_850)).min(10_000);
    let labor_mult_bp = 10_000 - ((mat_bp as i64 * 2_200) / 10_000); // down to 7800 (-22%)
    let rel_bonus_bp = (mat_bp * 450) / 10_000;
    (mat_bp, labor_mult_bp, rel_bonus_bp)
}

/// Compute local HQ planet workforce staffing ratio (`4000..=10000 bp`) linking corporate capacity
/// to real planetary `civilian_persons`!
pub fn compute_corp_workforce_efficiency_bp(world: &WorldV2, corp: &CorpState) -> u32 {
    let Some(pol) = world.polities.get(&corp.host_polity_id) else {
        return 10_000;
    };
    let hq_planet_id = world
        .galaxy
        .systems
        .get(&corp.hq_system_id)
        .and_then(|s| s.planet_ids.first())
        .unwrap_or(&pol.capital_planet_id);
    let Some(pool) = pol.pop_pools.get(hq_planet_id) else {
        return 10_000;
    };

    let workshop_levels: u32 = corp.workshops.values().map(|w| w.level as u32).sum();
    let corp_staff_need =
        (corp.shipyard_bays.max(1) as i64) * 140 + (workshop_levels.max(4) as i64) * 60;
    // Survival agriculture/grid floor is 25% of total planet pop; remainder is available industrial civilian pool.
    let survival_floor = (pool.total_persons() * 2_500) / 10_000;
    let avail_industrial = (pool.civilian_persons - survival_floor).max(120);

    if avail_industrial >= corp_staff_need {
        10_000
    } else {
        (((avail_industrial as i128 * 10_000) / (corp_staff_need.max(1) as i128))
            .clamp(4_000, 10_000)) as u32
    }
}

/// Queue a Layer-1 multi-input refining job OR a Layer-2 Certified Subsystem assembly job
/// into the corresponding specialized parallel workshop (`foundry`, `synthetics`, `cleanroom`, `subsystem_line`).
pub fn queue_workshop_job_v2(
    world: &mut WorldV2,
    corp_id: &str,
    item_id: &str,
    quantity: u32,
    process_id: Option<String>,
) -> Result<String, CoreError> {
    if quantity == 0 || quantity > 50 {
        return Err(CoreError::InvalidAction(
            "单批车间排产数量须在 1..=50 单位之间".into(),
        ));
    }

    let (hq_sys, workshop_id, inputs, unit_labor, out_proc, item_label) = {
        let corp = world
            .corps
            .get_mut(corp_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到公司: {corp_id}")))?;
        if corp.workshops.is_empty() {
            corp.workshops = init_corp_workshops();
        }
        if corp.science.components.is_empty() {
            corp.science = init_corp_science(&world.rng_secret);
        }

        // Check if `item_id` is a Layer-1 industrial commodity or a Layer-2 Certified Component!
        match item_id {
            "alloys" => (
                corp.hq_system_id.clone(),
                "foundry".to_string(),
                vec![("minerals".to_string(), Milli::from_int(2)), ("energy".to_string(), Milli::from_int(1))],
                4u32,
                None,
                "星舰合金".to_string(),
            ),
            "armor_plate" => (
                corp.hq_system_id.clone(),
                "foundry".to_string(),
                vec![
                    ("alloys".to_string(), Milli::from_int(2)),
                    ("minerals".to_string(), Milli::from_int(1)),
                    ("energy".to_string(), Milli::from_int(1)),
                ],
                6u32,
                None,
                "舰用复合装甲板".to_string(),
            ),
            "composites" => (
                corp.hq_system_id.clone(),
                "synthetics".to_string(),
                vec![("minerals".to_string(), Milli::from_int(2)), ("energy".to_string(), Milli::from_int(1))],
                5u32,
                None,
                "轻量化复合材料".to_string(),
            ),
            "consumer_goods" => (
                corp.hq_system_id.clone(),
                "synthetics".to_string(),
                vec![("minerals".to_string(), Milli::from_int(1)), ("energy".to_string(), Milli::from_int(1))],
                4u32,
                None,
                "民用消费品".to_string(),
            ),
            "luxury_goods" => (
                corp.hq_system_id.clone(),
                "synthetics".to_string(),
                vec![
                    ("rare_gas".to_string(), Milli::from_int(1)),
                    ("consumer_goods".to_string(), Milli::from_int(1)),
                    ("energy".to_string(), Milli::from_int(1)),
                ],
                6u32,
                None,
                "贵族奢侈品".to_string(),
            ),
            "superconductors" => (
                corp.hq_system_id.clone(),
                "cleanroom".to_string(),
                vec![
                    ("minerals".to_string(), Milli::from_int(1)),
                    ("alloys".to_string(), Milli::from_int(1)),
                    ("energy".to_string(), Milli::from_int(2)),
                ],
                7u32,
                None,
                "高温超导元件".to_string(),
            ),
            comp_id => {
                let comp = corp
                    .science
                    .components
                    .get(comp_id)
                    .ok_or_else(|| {
                        CoreError::InvalidAction(format!("未知的工业品或部件编号: {comp_id}"))
                    })?;
                if comp.stage != ComponentDevStage::Certified {
                    return Err(CoreError::InvalidAction(format!(
                        "部件「{}」尚未通过台架试车定型，无法排产 L2 预制件",
                        comp.name
                    )));
                }
                let chosen_proc = process_id.unwrap_or_else(|| comp.process_id.clone());
                if !is_process_unlocked(&corp.science, &corp.unlocked_tags, &chosen_proc) {
                    return Err(CoreError::InvalidAction(format!(
                        "工艺 `{chosen_proc}` 尚未通过材料科学解锁"
                    )));
                }
                let cs = comp.measured_specs.as_ref().unwrap_or(&comp.predicted_specs);
                let in_vec: Vec<(String, Milli)> =
                    cs.unit_bom.iter().map(|(k, &v)| (k.clone(), v)).collect();
                (
                    corp.hq_system_id.clone(),
                    "subsystem_line".to_string(),
                    in_vec,
                    cs.unit_labor_hours,
                    Some(chosen_proc),
                    format!("L2部件·{}", comp.name),
                )
            }
        }
    };

    // Strict local HQ warehouse raw/L1 input verification & deduction (no cross-galaxy teleportation!).
    let owner = OwnerId::Corp(corp_id.to_string());
    let hq_loc = LocationId::System(hq_sys.clone());
    for (res, unit_need) in &inputs {
        let total_need = Milli(unit_need.raw() * (quantity as i64));
        let local_have = world
            .assets
            .stock(&owner, &hq_loc, &ItemKey::resource(res), None);
        if local_have < total_need {
            return Err(CoreError::InvalidAction(format!(
                "总部星系仓库 `{res}` 库存不足：当地仅有 {}，需 {}（外环矿产需经物流船队运回总部，或在市场采购）",
                fmt_milli(local_have),
                fmt_milli(total_need)
            )));
        }
    }
    for (res, unit_need) in &inputs {
        let total_need = Milli(unit_need.raw() * (quantity as i64));
        world
            .assets
            .remove_stock(&owner, &hq_loc, &ItemKey::resource(res), None, total_need)?;
    }

    let job_id = world.ids.alloc("fjob");
    if let Some(corp) = world.corps.get_mut(corp_id) {
        corp.tutorial.workshop_or_trade_done = true;
        corp.factory_jobs.push(FactoryJobV2 {
            id: job_id,
            workshop_id: workshop_id.clone(),
            item_id: item_id.to_string(),
            process_id: out_proc,
            quantity,
            total_labor: (unit_labor * quantity).max(4),
            completed_labor: 0,
            location: hq_loc,
        });
    }

    Ok(format!(
        "车间 `{workshop_id}` 已排产 {quantity}× {item_label}"
    ))
}

/// Upgrade one of the 4 parallel workshops (`Lv.1 -> Lv.2 -> Lv.3`), capitalized over 24 months.
pub fn upgrade_workshop(
    world: &mut WorldV2,
    corp_id: &str,
    workshop_id: &str,
) -> Result<String, CoreError> {
    let (host_pid, cur_lvl, w_name) = {
        let corp = world
            .corps
            .get_mut(corp_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到公司: {corp_id}")))?;
        if corp.workshops.is_empty() {
            corp.workshops = init_corp_workshops();
        }
        let w = corp
            .workshops
            .get(workshop_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("未知车间: {workshop_id}")))?;
        if w.level >= 3 {
            return Err(CoreError::InvalidAction(format!(
                "「{}」已达最高等级 Lv.3",
                w.name
            )));
        }
        (corp.host_polity_id.clone(), w.level, w.name.clone())
    };

    let cost = if cur_lvl == 1 {
        Milli::from_int(550)
    } else {
        Milli::from_int(950)
    };
    world.ledger.transfer(
        AccountId::Corp(corp_id.to_string()),
        AccountId::Households(host_pid),
        cost,
        format!("扩建工业车间 {w_name} -> Lv.{}", cur_lvl + 1),
        None,
    )?;

    let corp = world.corps.get_mut(corp_id).unwrap();
    if let Some(w) = corp.workshops.get_mut(workshop_id) {
        w.level += 1;
    }
    corp.capex_depreciation.push((24, Milli(cost.raw() / 24)));
    Ok(format!(
        "「{w_name}」已扩建至 Lv.{}（日工时产能提升 +55%，资本化 24 个月折旧）",
        cur_lvl + 1
    ))
}

/// Unlock an industrial workshop/drydock tooling utility improvement (real cash + HQ physical material).
pub fn unlock_tooling_improvement(
    world: &mut WorldV2,
    corp_id: &str,
    tooling_id: &str,
) -> Result<String, CoreError> {
    let entry = TOOLING_CATALOG
        .iter()
        .find(|e| e.id == tooling_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("未知工装改造项: {tooling_id}")))?;

    let (host_pid, hq_sys) = {
        let corp = world
            .corps
            .get(corp_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到公司: {corp_id}")))?;
        if corp.unlocked_tooling.contains(tooling_id) {
            return Err(CoreError::InvalidAction(format!(
                "工装改造「{}」已安装生效",
                entry.name
            )));
        }
        (corp.host_polity_id.clone(), corp.hq_system_id.clone())
    };

    let owner = OwnerId::Corp(corp_id.to_string());
    let hq_loc = LocationId::System(hq_sys);
    let mat_need = Milli::from_int(entry.material_qty);
    let have_mat = world
        .assets
        .stock(&owner, &hq_loc, &ItemKey::resource(entry.material_id), None);
    if have_mat < mat_need {
        return Err(CoreError::InvalidAction(format!(
            "工装改造缺少总部库存 `{}`：需 {}，当前 {}",
            entry.material_id,
            fmt_milli(mat_need),
            fmt_milli(have_mat)
        )));
    }

    let cash_cost = Milli::from_int(entry.cash_cost);
    world.ledger.transfer(
        AccountId::Corp(corp_id.to_string()),
        AccountId::Households(host_pid),
        cash_cost,
        format!("轨道工装改造: {}", entry.name),
        None,
    )?;
    world.assets.remove_stock(
        &owner,
        &hq_loc,
        &ItemKey::resource(entry.material_id),
        None,
        mat_need,
    )?;

    if let Some(corp) = world.corps.get_mut(corp_id) {
        corp.unlocked_tooling.insert(tooling_id.to_string());
        corp.capex_depreciation
            .push((24, Milli(cash_cost.raw() / 24)));
    }

    Ok(format!("工装专利改造「{}」已投产：{}", entry.name, entry.summary))
}

/// Start a ship build in the Orbital Drydock:
/// - Consumes pre-built Layer-2 subsystems (`ItemKey::part(comp_id, _)`) from HQ stock first,
///   cutting drydock assembly labor by up to `-35%`!
/// - Consumes remaining Layer-1 BOM strictly from local HQ warehouse (`LocationId::System(hq_sys)`),
///   auto-procuring missing L1 from Domestic Market ONLY when HQ system is NOT blockaded!
/// - Applies Prototype Sea-Trial (+12% labor on hull #1) or Series Maturity (-22% labor on veteran blueprints).
pub fn start_ship_build_v2(
    world: &mut WorldV2,
    corp_id: &str,
    blueprint_id: &str,
    contract_id: Option<&str>,
    lot_id: Option<&str>,
    house_deal_id: Option<&str>,
    deployment_mode: Option<&str>,
) -> Result<String, CoreError> {
    let (bays, active_jobs, hq_sys, host_polity, doctrine, has_quick_jig, bp) = {
        let corp = world
            .corps
            .get(corp_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到公司: {corp_id}")))?;
        let bp = corp
            .blueprints
            .get(blueprint_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到蓝图: {blueprint_id}")))?
            .clone();
        if !bp.specs.valid {
            return Err(CoreError::InvalidAction(format!(
                "蓝图「{}」存在未解决的物理工程违规：{}",
                bp.name,
                bp.specs.validation_errors.join("；")
            )));
        }
        (
            corp.shipyard_bays,
            corp.shipyard_jobs.len() as u32,
            corp.hq_system_id.clone(),
            corp.host_polity_id.clone(),
            corp.doctrine,
            corp.unlocked_tooling.contains("imp_quick_jig"),
            bp,
        )
    };
    if active_jobs >= bays {
        return Err(CoreError::InvalidAction(format!(
            "轨道船坞泊位已满 ({active_jobs}/{bays})，请等待完工下水或扩建泊位"
        )));
    }

    let hq_blockaded = world
        .galaxy
        .systems
        .get(&hq_sys)
        .is_some_and(|s| s.blockaded_days > 0 || s.occupied_by.is_some());

    let owner = OwnerId::Corp(corp_id.to_string());
    let hq_loc = LocationId::System(hq_sys.clone());

    // 1. Check HQ warehouse for pre-stocked Layer-2 Certified Subsystems (`ItemKey::part(comp_id, proc)`)!
    let mut parts_to_consume: Vec<(ItemKey, u32)> = Vec::new();
    let mut total_req_parts = 0u32;
    let mut prestocked_parts = 0u32;
    let mut remaining_l1_bom = bp.specs.material_bom.clone();

    if !bp.specs.part_bom.is_empty() {
        let sci_opt = world.corps.get(corp_id).map(|c| &c.science);
        for (comp_id, &need_cnt) in &bp.specs.part_bom {
            total_req_parts += need_cnt;
            let mut rem_cnt = need_cnt;
            // Find matching L2 part batches in HQ stock
            let matching_keys: Vec<(ItemKey, u32)> = world
                .assets
                .stocks
                .iter()
                .filter(|(k, &v)| {
                    k.owner == owner
                        && k.location == hq_loc
                        && k.lien.is_none()
                        && k.item.process_id.is_some()
                        && k.item.item_id == *comp_id
                        && v.raw() >= 1_000
                })
                .map(|(k, &v)| (k.item.clone(), (v.raw() / 1_000) as u32))
                .collect();

            for (ikey, avail_u) in matching_keys {
                if rem_cnt == 0 {
                    break;
                }
                let take_u = avail_u.min(rem_cnt);
                if take_u > 0 {
                    parts_to_consume.push((ikey, take_u));
                    prestocked_parts += take_u;
                    rem_cnt -= take_u;

                    // Deduct this pre-built component's L1 unit_bom from `remaining_l1_bom`!
                    if let Some(comp) = sci_opt.and_then(|s| s.components.get(comp_id)) {
                        let cs = comp.measured_specs.as_ref().unwrap_or(&comp.predicted_specs);
                        for (mat_id, &u_qty) in &cs.unit_bom {
                            if let Some(rem_m) = remaining_l1_bom.get_mut(mat_id) {
                                let credit = Milli(u_qty.raw() * (take_u as i64));
                                *rem_m = (*rem_m - credit).max(Milli::ZERO);
                            }
                        }
                    }
                }
            }
        }
    }

    // 2. Plan L1 BOM deduction strictly from local HQ warehouse (or contract-liened HQ stock!),
    //    auto-procuring deficit from Domestic Market ONLY if HQ is NOT blockaded!
    let mut lien_deducts: Vec<(String, Milli)> = Vec::new();
    let mut hq_stock_deducts: Vec<(String, Milli)> = Vec::new();
    let mut buy_lines: Vec<(String, Milli, Milli)> = Vec::new();
    let mut cash_to_buy = Milli::ZERO;
    let mut bom_value = Milli::ZERO;

    for (res, &need) in &remaining_l1_bom {
        if need.raw() <= 0 {
            continue;
        }
        let unit_p = vic3_economy::domestic_price(world, &host_polity, res);
        bom_value += vic3_economy::mul_milli(need, unit_p);

        let mut still_need = need;
        if let Some(cid) = contract_id {
            let cid_str = cid.to_string();
            let lien_have =
                world
                    .assets
                    .stock(&owner, &hq_loc, &ItemKey::resource(res), Some(&cid_str));
            let take_lien = lien_have.min(still_need);
            if take_lien.raw() > 0 {
                lien_deducts.push((res.clone(), take_lien));
                still_need -= take_lien;
            }
        }

        let free_hq = world
            .assets
            .stock(&owner, &hq_loc, &ItemKey::resource(res), None);
        let take_hq = free_hq.min(still_need);
        if take_hq.raw() > 0 {
            hq_stock_deducts.push((res.clone(), take_hq));
            still_need -= take_hq;
        }

        if still_need.raw() > 0 {
            if hq_blockaded {
                return Err(CoreError::InvalidAction(format!(
                    "总部船坞星系正遭敌军封锁！无法从外部市场临时补采缺口物料 `{res}` ({})，仅能动用总部本地仓库现货",
                    fmt_milli(still_need)
                )));
            }
            let line_cost = vic3_economy::mul_milli(still_need, unit_p);
            cash_to_buy += line_cost;
            buy_lines.push((res.clone(), still_need, line_cost));
        }
    }

    if cash_to_buy.raw() > 0 {
        let mut paid_from_escrow = false;
        if let Some(cid) = contract_id {
            let adv_acc = AccountId::Escrow {
                contract_id: cid.to_string(),
                sub: EscrowSubAccount::Advance,
            };
            if world.ledger.balance(&adv_acc) >= cash_to_buy {
                world.ledger.transfer(
                    adv_acc,
                    AccountId::Households(host_polity.clone()),
                    cash_to_buy,
                    "ship_build_bom_from_requisition_escrow",
                    None,
                )?;
                paid_from_escrow = true;
            }
        }
        if !paid_from_escrow {
            world.ledger.transfer(
                AccountId::Corp(corp_id.to_string()),
                AccountId::Households(host_polity.clone()),
                cash_to_buy,
                "ship_build_bom_domestic_procure",
                None,
            )?;
        }
        if let Some(dm) = world.markets.domestic.get_mut(&host_polity) {
            for (res, qty, _) in &buy_lines {
                *dm.monthly_demand.entry(res.clone()).or_insert(Milli::ZERO) += *qty;
                // Deduct physical domestic market stock when present
                let mkt_owner = OwnerId::Market(host_polity.clone());
                let cap_sys = world
                    .polities
                    .get(&host_polity)
                    .map(|p| p.capital_system_id.clone())
                    .unwrap_or_else(|| hq_sys.clone());
                let mkt_have = world.assets.total_owner_stock(&mkt_owner, res);
                let take_m = mkt_have.min(*qty);
                if take_m.raw() > 0 {
                    let _ = world.assets.consume_any_location(
                        &mkt_owner,
                        &LocationId::System(cap_sys),
                        &ItemKey::resource(res),
                        take_m,
                    );
                }
            }
        }
    }

    // Commit physical L2 part & L1 material deductions from HQ stock!
    for (ikey, cnt) in parts_to_consume {
        world
            .assets
            .remove_stock(&owner, &hq_loc, &ikey, None, Milli::from_int(cnt as i64))?;
    }
    if let Some(cid) = contract_id {
        let cid_str = cid.to_string();
        for (res, qty) in lien_deducts {
            world.assets.remove_stock(
                &owner,
                &hq_loc,
                &ItemKey::resource(res),
                Some(&cid_str),
                qty,
            )?;
        }
    }
    for (res, qty) in hq_stock_deducts {
        world
            .assets
            .remove_stock(&owner, &hq_loc, &ItemKey::resource(res), None, qty)?;
    }

    // 3. Compute effective drydock labor hours:
    //    Base * Maturity/Prototype * Pre-stocked L2 Parts (-35% scaled) * Quick-Jig (-13%) * DefensePrime (-12%)
    let is_prototype_trial = !bp.prototype_tested && bp.built_count == 0;
    let (_mat_bp, mat_labor_bp, _rel_bonus) =
        blueprint_maturity_profile(bp.prototype_tested, bp.built_count);
    let l2_ratio_bp: i64 = if total_req_parts > 0 {
        ((prestocked_parts.min(total_req_parts) as i64) * 10_000) / (total_req_parts as i64)
    } else {
        0
    };
    let l2_labor_bp = 10_000 - (l2_ratio_bp * 3_500) / 10_000; // Up to -35% labor when 100% L2 pre-stocked!
    let jig_bp: i64 = if has_quick_jig { 8_700 } else { 10_000 };
    let doc_bp: i64 = if doctrine == CorpDoctrine::DefensePrime && contract_id.is_some() {
        8_800
    } else {
        10_000
    };

    let eff_labor = (round_div_i128(
        round_div_i128(
            round_div_i128(bp.specs.labor_hours as i128 * mat_labor_bp as i128, 10_000)
                * l2_labor_bp as i128,
            10_000,
        ) * (jig_bp * doc_bp) as i128,
        100_000_000,
    ) as u32)
        .max(20);

    // Bind procurement lot if applicable
    let mut chosen_lot_id = lot_id.map(|s| s.to_string());
    let job_id = world.ids.alloc("sjob");
    if let Some(cid) = contract_id {
        if let Some(ctr) = world.contracts.procurements.get_mut(cid) {
            let lot = if let Some(lid) = lot_id {
                ctr.lots.iter_mut().find(|l| l.lot_id == lid)
            } else {
                ctr.lots
                    .iter_mut()
                    .find(|l| matches!(l.status, DeliveryLotStatus::Queued))
            };
            if let Some(l) = lot {
                l.status = DeliveryLotStatus::InProduction;
                l.build_job_id = Some(job_id.clone());
                chosen_lot_id = Some(l.lot_id.clone());
            }
        }
    }

    let mode = if contract_id.is_some() {
        "contract".to_string()
    } else if house_deal_id.is_some() {
        "house_deal".to_string()
    } else {
        match deployment_mode {
            Some("corp_fleet") => "corp_fleet".to_string(),
            _ => "export".to_string(),
        }
    };

    if let Some(c) = world.corps.get_mut(corp_id) {
        c.monthly_cogs_acc += bom_value;
        c.tutorial.order_or_build_done = true;
        c.shipyard_jobs.push(ShipyardJobV2 {
            id: job_id,
            blueprint_id: blueprint_id.to_string(),
            contract_id: contract_id.map(|s| s.to_string()),
            lot_id: chosen_lot_id,
            house_deal_id: house_deal_id.map(|s| s.to_string()),
            deployment_mode: mode.clone(),
            is_prototype_trial,
            l2_parts_prestocked: prestocked_parts,
            total_labor: eff_labor,
            completed_labor: 0,
            stage_index: 0,
            bom_cost_paid: bom_value,
            system_id: hq_sys,
        });
    }

    Ok(format!(
        "船坞入坞开工「{}」（工时 {}h{}，预制 L2 部件抵扣 {} 件，用途：{}）",
        bp.name,
        eff_labor,
        if is_prototype_trial {
            " · 首舰原型试航"
        } else {
            ""
        },
        prestocked_parts,
        match mode.as_str() {
            "contract" => "国家军购",
            "house_deal" => "贵族商单",
            "corp_fleet" => "编入企业自有船队",
            _ => "外贸出口",
        }
    ))
}

/// Accept a Noble House commercial or gray-market arms deal WITHOUT magic instant ship spawning!
/// Locks Noble House funds in `Escrow(deal.id, Retention)` and starts (or reserves) a real Shipyard build!
pub fn respond_house_deal_v2(
    world: &mut WorldV2,
    corp_id: &str,
    deal_id: &str,
    accept: bool,
    blueprint_id: Option<&str>,
) -> Result<String, CoreError> {
    if !world.corps.contains_key(corp_id) {
        return Err(CoreError::InvalidAction(format!("找不到公司: {corp_id}")));
    }
    let pos = world
        .governance
        .active_house_deals
        .iter()
        .position(|d| d.id == deal_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到贵族订单: {deal_id}")))?;
    let deal: HouseDealOffer = world.governance.active_house_deals[pos].clone();

    if world.clock.day > deal.expires_day {
        world.governance.active_house_deals.remove(pos);
        return Err(CoreError::InvalidAction("该贵族订单已过有效期".into()));
    }
    if !accept {
        world.governance.active_house_deals.remove(pos);
        return Ok(format!("已婉拒 {} 的订单询价", deal.house_name));
    }

    // Pick matching valid corporate blueprint (or auto-synthesize one of `deal.hull_class` if none exists yet!)
    let chosen_bp_id = {
        let existing = world.corps.get(corp_id).and_then(|c| {
            if let Some(bid) = blueprint_id {
                c.blueprints
                    .get(bid)
                    .filter(|b| b.hull_class == deal.hull_class && b.specs.valid)
                    .map(|b| b.id.clone())
            } else {
                c.blueprints
                    .values()
                    .filter(|b| b.hull_class == deal.hull_class && b.specs.valid)
                    .min_by(|a, b| a.specs.estimated_cost.cmp(&b.specs.estimated_cost))
                    .map(|b| b.id.clone())
            }
        });
        if let Some(bid) = existing {
            bid
        } else {
            // Auto-register a standard Gen-0 blueprint for this civilian/escort hull class so the shipyard can build it!
            let slots = synthesize_slots_for_hull(world.corps.get(corp_id), deal.hull_class, 0, false);
            let specs = evaluate_modular_blueprint_specs(
                world.corps.get(corp_id),
                deal.hull_class,
                &slots,
                "proc_standard",
            );
            let bid = world.ids.alloc("bp");
            if let Some(c) = world.corps.get_mut(corp_id) {
                c.blueprints.insert(
                    bid.clone(),
                    BlueprintV2 {
                        id: bid.clone(),
                        owner_corp: corp_id.to_string(),
                        name: format!("贵族定制 {:?} 标准型", deal.hull_class),
                        hull_class: deal.hull_class,
                        thruster_tier: 1,
                        armor_tier: 1,
                        weapon_tier: 1,
                        automation_tier: 0,
                        process_id: "proc_standard".to_string(),
                        slots,
                        prototype_tested: true,
                        maturity_bp: 1_800,
                        patent_id: None,
                        specs,
                        built_count: 0,
                        created_day: world.clock.day,
                    },
                );
            }
            bid
        }
    };

    // Check free drydock bay BEFORE locking NobleHouse escrow so transaction is atomic!
    let (bays, busy) = world
        .corps
        .get(corp_id)
        .map(|c| (c.shipyard_bays, c.shipyard_jobs.len() as u32))
        .unwrap_or((0, 0));
    if busy >= bays {
        return Err(CoreError::InvalidAction(format!(
            "承接贵族造船单需占用真实船坞泊位，当前泊位已满 ({busy}/{bays})，请待空出泊位或扩建船坞后再签约"
        )));
    }

    let house_acc = AccountId::NobleHouse(deal.house_id.clone());
    let pay = deal.reward_trade.min(world.ledger.balance(&house_acc));
    if pay.raw() <= 0 {
        return Err(CoreError::InvalidAction(
            "贵族金库余额不足，无法托管该笔订单款项".into(),
        ));
    }

    // Lock 20% advance directly to Corp + 80% in Escrow(deal_key, Retention) released upon Stage-4 launch!
    let escrow_key = format!(
        "hdeal|{}|{}|{}|{}",
        deal.id,
        deal.house_id,
        deal.planet_id,
        if deal.is_arms_contraband { "arms" } else { "civ" }
    );
    let adv = pay.mul_bp_floor(2_000);
    let ret = pay - adv;
    let esc_ret = AccountId::Escrow {
        contract_id: escrow_key.clone(),
        sub: EscrowSubAccount::Retention,
    };

    let mut postings = Vec::new();
    if adv.raw() > 0 {
        postings.push(Posting {
            from: house_acc.clone(),
            to: AccountId::Corp(corp_id.to_string()),
            amount: adv,
            reason: format!("贵族 {} 订单 20% 备料定金", deal.house_name),
            external_kind: None,
        });
    }
    if ret.raw() > 0 {
        postings.push(Posting {
            from: house_acc,
            to: esc_ret.clone(),
            amount: ret,
            reason: format!("贵族 {} 订单 80% 交船托管款", deal.house_name),
            external_kind: None,
        });
    }
    world.ledger.commit_batch(postings)?;

    // Start the REAL physical drydock build! If BOM fails, rollback the escrow transfer cleanly!
    match start_ship_build_v2(
        world,
        corp_id,
        &chosen_bp_id,
        None,
        None,
        Some(&escrow_key),
        Some("house_deal"),
    ) {
        Ok(_) => {
            if let Some(corp) = world.corps.get_mut(corp_id) {
                corp.monthly_revenue_acc += adv;
            }
            if deal.is_arms_contraband && !world.charter.arms_export {
                if let Some(corp) = world.corps.get_mut(corp_id) {
                    corp.smuggling_heat_bp = (corp.smuggling_heat_bp + 2_200).min(10_000);
                }
            }
            world.governance.active_house_deals.remove(pos);
            Ok(format!(
                "已签约贵族「{}」订单并真实入坞排产（收 20% 定金 {}，托管尾款 {} 待完工交船释放）",
                deal.house_name,
                fmt_milli(adv),
                fmt_milli(ret)
            ))
        }
        Err(e) => {
            // Rollback ledger postings cleanly so zero money is stuck!
            let mut rb = Vec::new();
            if adv.raw() > 0 {
                rb.push(Posting {
                    from: AccountId::Corp(corp_id.to_string()),
                    to: AccountId::NobleHouse(deal.house_id.clone()),
                    amount: adv,
                    reason: "贵族订单排产失败退回定金".into(),
                    external_kind: None,
                });
            }
            if ret.raw() > 0 {
                rb.push(Posting {
                    from: esc_ret.clone(),
                    to: AccountId::NobleHouse(deal.house_id.clone()),
                    amount: ret,
                    reason: "贵族订单排产失败退回托管".into(),
                    external_kind: None,
                });
            }
            let _ = world.ledger.commit_batch(rb);
            if world.ledger.balances.contains_key(&esc_ret) {
                let _ = world.ledger.close_account(&esc_ret);
            }
            Err(e)
        }
    }
}

/// Tag HQ raw/L1 stocks up to 20% Advance value with `lien: Some(contract_id)` when a state contract is awarded,
/// and enforce 30-day overdue contract default liquidation in the daily tick!
pub fn enforce_overdue_contract_defaults_day(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    let mut notes = Vec::new();
    let now_day = world.clock.day;
    let overdue_ids: Vec<String> = world
        .contracts
        .procurements
        .values()
        .filter(|pc| {
            pc.status == ProcurementStatus::Active
                && pc.seller_is_player_corp
                && now_day > pc.deadline_day.saturating_add(30)
        })
        .map(|pc| pc.id.clone())
        .collect();

    for cid in overdue_ids {
        let Some(pc) = world.contracts.procurements.get(&cid).cloned() else {
            continue;
        };
        let pol_acc = AccountId::Polity(pc.buyer_polity.clone());
        let cap_sys = world
            .polities
            .get(&pc.buyer_polity)
            .map(|p| p.capital_system_id.clone())
            .unwrap_or_default();

        // Refund all remaining Escrow sub-accounts back to Polity & close them cleanly (I4)!
        let mut refunded = Milli::ZERO;
        for sub in [
            EscrowSubAccount::Advance,
            EscrowSubAccount::Progress,
            EscrowSubAccount::Retention,
        ] {
            let esc = AccountId::Escrow {
                contract_id: cid.clone(),
                sub,
            };
            let bal = world.ledger.balance(&esc);
            if bal.raw() > 0 {
                world.ledger.transfer(
                    esc.clone(),
                    pol_acc.clone(),
                    bal,
                    format!("军购 {cid} 超期 30 天违约退回托管款"),
                    None,
                )?;
                refunded += bal;
            }
            if world.ledger.balances.contains_key(&esc) {
                world.ledger.close_account(&esc)?;
            }
        }

        // Liquidate any liened corporate materials to Polity Depot!
        let moved_liens = world.assets.liquidate_lien(
            &cid,
            OwnerId::Polity(pc.buyer_polity.clone()),
            LocationId::Depot(cap_sys),
        );

        if let Some(p_mut) = world.contracts.procurements.get_mut(&cid) {
            p_mut.status = ProcurementStatus::Defaulted;
            for lot in &mut p_mut.lots {
                if lot.status != DeliveryLotStatus::Delivered {
                    lot.status = DeliveryLotStatus::Defaulted;
                }
            }
        }
        // Detach contract link from any still-unfinished drydock jobs
        if let Some(corp) = world.corps.get_mut(&pc.seller_id) {
            for job in &mut corp.shipyard_jobs {
                if job.contract_id.as_deref() == Some(cid.as_str()) {
                    job.contract_id = None;
                    job.lot_id = None;
                    job.deployment_mode = "export".to_string();
                }
            }
        }

        notes.push(format!(
            "军购合同 {cid} 逾期超过 30 天触发违约清算 (Defaulted)：退回国库托管款 {}，移交留置物料 {} 批",
            fmt_milli(refunded),
            moved_liens
        ));
    }

    Ok(notes)
}

/// Pure-Rust daily tick for the 4 Parallel Specialized Workshops & Multi-Bay Orbital Drydock (0 Lua!).
pub fn step_corp_industry_day(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    let mut notes = Vec::new();
    let now_day = world.clock.day;
    let corp_ids: Vec<String> = world.corps.keys().cloned().collect();

    for cid in corp_ids {
        // Compute real planetary workforce staffing efficiency first!
        let wf_eff_bp = world
            .corps
            .get(&cid)
            .map(|c| compute_corp_workforce_efficiency_bp(world, c))
            .unwrap_or(10_000);

        // 1. Advance the 4 Parallel Workshops (`foundry`, `synthetics`, `cleanroom`, `subsystem_line`) independently!
        let mut finished_factory: Vec<FactoryJobV2> = Vec::new();
        if let Some(corp) = world.corps.get_mut(&cid) {
            if corp.workshops.is_empty() {
                corp.workshops = init_corp_workshops();
            }
            corp.last_workforce_eff_bp = wf_eff_bp;

            let shift_bp: i64 = if corp.overtime_shift { 16_000 } else { 10_000 };
            let doc_bp: i64 = if corp.doctrine == CorpDoctrine::VerticalTitan {
                11_500
            } else {
                10_000
            };
            let has_weld_qa = corp.unlocked_tooling.contains("imp_weld_phased_qa");
            let has_cryo = corp.unlocked_tooling.contains("imp_cryo_reclaim_loop");

            // Track which workshop lines have already worked on their frontmost job today (1 active parallel stream per workshop!).
            let mut worked_lines = std::collections::BTreeSet::new();
            let mut remaining_jobs = Vec::with_capacity(corp.factory_jobs.len());

            for mut job in corp.factory_jobs.drain(..) {
                if !worked_lines.contains(&job.workshop_id) {
                    worked_lines.insert(job.workshop_id.clone());
                    let (lvl, base_d) = corp
                        .workshops
                        .get(&job.workshop_id)
                        .map(|w| (w.level as i64, w.base_daily_labor as i64))
                        .unwrap_or((1, 14));
                    let lvl_mult_bp = 10_000 + (lvl - 1) * 5_500; // Lv1 1.0x, Lv2 1.55x, Lv3 2.10x
                    let tool_bp: i64 = if job.workshop_id == "subsystem_line" && has_weld_qa {
                        12_000
                    } else if job.workshop_id == "cleanroom" && has_cryo {
                        12_500
                    } else {
                        10_000
                    };
                    let daily_h = (round_div_i128(
                        round_div_i128(
                            base_d as i128 * (lvl_mult_bp * shift_bp) as i128,
                            100_000_000,
                        ) * (doc_bp * tool_bp * (wf_eff_bp as i64)) as i128,
                        1_000_000_000_000,
                    ) as u32)
                        .max(3);

                    job.completed_labor = (job.completed_labor + daily_h).min(job.total_labor);
                }

                if job.completed_labor >= job.total_labor {
                    if let Some(ref _proc) = job.process_id {
                        if let Some(comp) = corp.science.components.get_mut(&job.item_id) {
                            comp.built_units += job.quantity;
                        }
                    }
                    finished_factory.push(job);
                } else {
                    remaining_jobs.push(job);
                }
            }
            corp.factory_jobs = remaining_jobs;
        }

        for fj in finished_factory {
            let ikey = if let Some(ref proc_id) = fj.process_id {
                ItemKey::part(fj.item_id.clone(), proc_id.clone())
            } else {
                ItemKey::resource(fj.item_id.clone())
            };
            let is_l2 = fj.process_id.is_some();
            world.assets.add_stock(
                OwnerId::Corp(cid.clone()),
                fj.location,
                ikey,
                None,
                Milli::from_int(fj.quantity as i64),
            )?;
            notes.push(format!(
                "车间 `{}` 完工入库：{}× {}{}",
                fj.workshop_id,
                fj.quantity,
                fj.item_id,
                if is_l2 { " (L2核心预制件)" } else { "" }
            ));
        }

        // 2. Advance Orbital Drydock Bays -> 50% Keel Milestone -> 100% Launch & Delivery!
        let mut progress_milestones: Vec<(String, String)> = Vec::new();
        let mut completed_builds: Vec<(ShipyardJobV2, BlueprintV2, String, bool)> = Vec::new();

        if let Some(corp) = world.corps.get_mut(&cid) {
            let shift_bp: i64 = if corp.overtime_shift { 16_000 } else { 10_000 };
            let jig_bp: i64 = if corp.unlocked_tooling.contains("imp_quick_jig") {
                11_500
            } else {
                10_000
            };
            let raw_bay_rate = round_div_i128(
                (corp.labor_per_day_per_bay.max(6) as i128)
                    * (shift_bp * jig_bp * (wf_eff_bp as i64)) as i128,
                1_000_000_000_000,
            ) as u32;
            let daily_rate = raw_bay_rate.max(4);
            let host_polity = corp.host_polity_id.clone();

            let mut remaining = Vec::new();
            let old_jobs = std::mem::take(&mut corp.shipyard_jobs);
            for mut job in old_jobs {
                let prev_pct = (job.completed_labor * 100) / job.total_labor.max(1);
                job.completed_labor = (job.completed_labor + daily_rate).min(job.total_labor);
                let new_pct = (job.completed_labor * 100) / job.total_labor.max(1);
                job.stage_index = match new_pct {
                    0..=24 => 0,
                    25..=49 => 1,
                    50..=79 => 2,
                    _ => 3,
                };
                if prev_pct < 50 && new_pct >= 50 {
                    if let (Some(ctr_id), Some(lid)) = (&job.contract_id, &job.lot_id) {
                        progress_milestones.push((ctr_id.clone(), lid.clone()));
                    }
                }
                if job.completed_labor >= job.total_labor {
                    let mut was_first_proto = false;
                    let bp_opt = if let Some(bp) = corp.blueprints.get_mut(&job.blueprint_id) {
                        if !bp.prototype_tested {
                            bp.prototype_tested = true;
                            was_first_proto = true;
                        }
                        bp.built_count += 1;
                        let (mat_bp, _, rel_bonus) =
                            blueprint_maturity_profile(bp.prototype_tested, bp.built_count);
                        bp.maturity_bp = mat_bp;
                        let mut snap = bp.clone();
                        snap.specs.reliability_bp =
                            (snap.specs.reliability_bp + rel_bonus).min(9_950);
                        Some(snap)
                    } else {
                        None
                    };
                    if was_first_proto {
                        record_whole_ship_sea_trial_feedback(corp, now_day);
                    }
                    if let Some(bp_snap) = bp_opt {
                        completed_builds.push((job, bp_snap, host_polity.clone(), was_first_proto));
                    }
                } else {
                    remaining.push(job);
                }
            }
            corp.shipyard_jobs = remaining;
        }

        for (ctr_id, lid) in progress_milestones {
            let _ = contracts::release_lot_progress(world, &ctr_id, &lid);
        }

        for (job, bp, host_polity, was_proto) in completed_builds {
            let ship_id = world.ids.alloc("shp");
            let cap_sys = world
                .polities
                .get(&host_polity)
                .map(|p| p.capital_system_id.clone())
                .unwrap_or_else(|| job.system_id.clone());

            world.assets.register_ship(ShipInstance {
                id: ship_id.clone(),
                name: format!("{} #{:02}", bp.name, bp.built_count),
                owner: OwnerId::Corp(cid.clone()),
                blueprint_id: bp.id.clone(),
                hp_milli: bp.specs.max_hp_milli,
                remaining_dv_milli: bp.specs.delta_v_milli,
                specs: bp.specs.clone(),
                crew_assigned: 0,
                training_bp: 10_000,
                fuel_ratio_bp: 10_000,
                supply_ratio_bp: 10_000,
                location: LocationId::System(job.system_id.clone()),
                fleet_id: None,
                damage_remainder: 0,
                age_months: 0,
            })?;

            if was_proto {
                notes.push(format!(
                    "首舰试航验证完成！「{}」多子系统耦合数据已反哺四大物理定律，后续同型舰进入量产降本曲线",
                    bp.name
                ));
            }

            if let (Some(ctr_id), Some(lid)) = (job.contract_id, job.lot_id) {
                if let Some(s) = world.assets.ships.get_mut(&ship_id) {
                    s.location = LocationId::System(cap_sys.clone());
                }
                let payout =
                    contracts::complete_lot_delivery(world, &ctr_id, &lid, ship_id.clone())?;
                if let Some(pol) = world.polities.get_mut(&host_polity) {
                    if let Some(flt) = pol.fleets.values_mut().find(|f| f.owner_house.is_none()) {
                        flt.ship_ids.push(ship_id.clone());
                        if let Some(s) = world.assets.ships.get_mut(&ship_id) {
                            s.fleet_id = Some(flt.id.clone());
                        }
                    }
                }
                notes.push(format!(
                    "船坞交付军购舰「{}」入列皇家舰队（尾款 {}，待领主配员）",
                    bp.name,
                    fmt_milli(payout)
                ));
            } else if let Some(escrow_key) = job.house_deal_id {
                // Deliver real drydock-built ship to Noble House & release 80% Retention escrow!
                let parts: Vec<&str> = escrow_key.split('|').collect();
                let house_id = parts.get(2).copied().unwrap_or("");
                let planet_id = parts.get(3).copied().unwrap_or("");
                let is_arms = parts.get(4).copied() == Some("arms");

                let esc_ret = AccountId::Escrow {
                    contract_id: escrow_key.clone(),
                    sub: EscrowSubAccount::Retention,
                };
                let ret_bal = world.ledger.balance(&esc_ret);
                if ret_bal.raw() > 0 {
                    world.ledger.transfer(
                        esc_ret.clone(),
                        AccountId::Corp(cid.clone()),
                        ret_bal,
                        format!("贵族造船单交舰释放 80% 尾款 ({})", bp.name),
                        None,
                    )?;
                }
                if world.ledger.balances.contains_key(&esc_ret) {
                    world.ledger.close_account(&esc_ret)?;
                }

                if let Some(c) = world.corps.get_mut(&cid) {
                    c.monthly_revenue_acc += ret_bal;
                    c.total_deliveries += 1;
                }

                let planet_sys = world
                    .galaxy
                    .planets
                    .get(planet_id)
                    .map(|p| p.system_id.clone())
                    .unwrap_or_else(|| cap_sys.clone());

                if (is_arms || is_warship(bp.hull_class))
                    && world.governance.houses.contains_key(house_id)
                {
                    let house_name = world.governance.houses[house_id].name.clone();
                    let house_pol = world.governance.houses[house_id].polity_id.clone();
                    let fid = if let Some(existing_fid) =
                        world.governance.houses[house_id].fleet_id.clone()
                    {
                        existing_fid
                    } else {
                        let new_fid = world.ids.alloc("flt");
                        if let Some(pol) = world.polities.get_mut(&house_pol) {
                            pol.fleets.insert(
                                new_fid.clone(),
                                FleetV2 {
                                    id: new_fid.clone(),
                                    name: format!("{house_name}私军护航队"),
                                    owner_polity: house_pol.clone(),
                                    owner_house: Some(house_id.to_string()),
                                    system_id: planet_sys.clone(),
                                    route: Vec::new(),
                                    travel_days_left: 0,
                                    ship_ids: Vec::new(),
                                    doctrine: FleetDoctrine::RaiderScreen,
                                    retreat_threshold_bp: 3_000,
                                },
                            );
                        }
                        if let Some(h) = world.governance.houses.get_mut(house_id) {
                            h.fleet_id = Some(new_fid.clone());
                        }
                        new_fid
                    };
                    if let Some(sh) = world.assets.ships.get_mut(&ship_id) {
                        sh.owner = OwnerId::NobleHouse(house_id.to_string());
                        sh.crew_assigned = sh.specs.crew_nominal;
                        sh.location = LocationId::System(planet_sys);
                        sh.fleet_id = Some(fid.clone());
                    }
                    if let Some(pol) = world.polities.get_mut(&house_pol) {
                        if let Some(fl) = pol.fleets.get_mut(&fid) {
                            fl.ship_ids.push(ship_id.clone());
                        }
                    }
                    notes.push(format!(
                        "船坞完工交付贵族私军舰「{}」予 {}（尾款 {} 到账）",
                        bp.name,
                        house_name,
                        fmt_milli(ret_bal)
                    ));
                } else {
                    // Civilian infrastructure/merchant vessel delivered to fief -> boosts planetary infra!
                    world.assets.ships.remove(&ship_id);
                    if let Some(pl) = world.galaxy.planets.get_mut(planet_id) {
                        pl.infra_score_bp = (pl.infra_score_bp + 550).min(22_000);
                    }
                    notes.push(format!(
                        "船坞完工交付贵族民用基建船「{}」（尾款 {} 到账，封地基建提升）",
                        bp.name,
                        fmt_milli(ret_bal)
                    ));
                }
            } else if job.deployment_mode == "corp_fleet"
                && matches!(
                    bp.hull_class,
                    HullClass::Freighter | HullClass::Mining | HullClass::Colony
                )
            {
                // Commission into the Corporation's own Commercial / Logistics / Colony Showroom Fleet!
                if let Some(sh) = world.assets.ships.get_mut(&ship_id) {
                    sh.crew_assigned = sh.specs.crew_nominal;
                }
                if let Some(c) = world.corps.get_mut(&cid) {
                    c.total_deliveries += 1;
                }
                notes.push(format!(
                    "企业自营舰「{}」({:?}) 竣工入列公司船队（可执行跨星系矿产转运、矿区增产或殖民配套）！",
                    bp.name, bp.hull_class
                ));
            } else {
                // Standard external commercial ship export via Sector Trade Gate:
                // Modest baseline margin (+16% standard / +24% FreeTrader + up to +6.5% quality/maturity),
                // leaving high margins (+30%..+55%) for State RFQs, Noble House Orders, Overhauls, & Patents!
                let margin_bp = if world
                    .corps
                    .get(&cid)
                    .is_some_and(|c| c.doctrine == CorpDoctrine::FreeTrader)
                {
                    12_900
                } else {
                    12_100
                };
                let labor_val = Milli((bp.specs.labor_hours as i64) * 400);
                let cost_basis = bp.specs.estimated_cost.max(job.bom_cost_paid + labor_val);
                let quality_bonus_bp: i64 = if bp.prototype_tested {
                    ((bp.specs.reliability_bp as i64 - 8_800).max(0) / 3).min(400)
                        + (bp.maturity_bp as i64 / 40).min(250)
                } else {
                    0
                };
                let sale_val = cost_basis.mul_bp(margin_bp + quality_bonus_bp);
                let _ = world.ledger.transfer(
                    AccountId::External,
                    AccountId::Corp(cid.clone()),
                    sale_val,
                    "commercial_ship_export",
                    Some(ExternalTxKind::TradeGate),
                );
                if let Some(c) = world.corps.get_mut(&cid) {
                    c.monthly_revenue_acc += sale_val;
                    c.total_deliveries += 1;
                }
                world.assets.ships.remove(&ship_id);
                notes.push(format!(
                    "商船「{}」外销跨星区贸易门，营收 {} 贸易额",
                    bp.name,
                    fmt_milli(sale_val)
                ));
            }
        }
    }

    notes.extend(enforce_overdue_contract_defaults_day(world)?);
    Ok(notes)
}
