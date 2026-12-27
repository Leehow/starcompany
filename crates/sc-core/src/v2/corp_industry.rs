//! Hardcore V2.3 Industrial Architecture:
//! - 7 Dedicated 1:1 Component Workshops (`propulsion_shop`, `power_shop`, `structures_shop`,
//!   `habitat_shop`, `electronics_shop`, `thermal_shop`, `ordnance_shop`) with real finite daily
//!   FIFO queues (`WorkshopOrderTaskV2`), `DedicatedFlowLine` / `FlexibleJobShop` / `OemOutsource`
//!   modes, and retooling cooldowns (`120` cash + `15d` retool).
//! - 3 Size-Scaled Final Assembly Yards (`Small` Slipway / `Medium` Drydock / `Capital` Megadock)
//!   with natural series mass production for Small hulls (`-25%` learning curve) vs bespoke
//!   ship-by-ship `ShipOriginV2` & `Block II/III` lineage for Medium & Capital ships (`0%` series discount).
//! - Strict Just-In-Time (JIT) Live-Price Ordering (`OrderIntent -> QuotePlan -> Commit`) with
//!   authoritative `quote_hash` lock, shared decreasing Polity subsidy budget, non-bypassable hard
//!   embargoes, concession self-ore credits, and ZERO speculative hoarding!
//! - Multi-Axis Orthogonal Anti-Dominant-Meta Engineering (`sustained_duty_bp`, `burst_rounds`,
//!   per-weapon-class firepower, kinetic/thermal resist, evasion, EW attack/resist, damage control,
//!   flagship command aura, supply savings).
//!
//! Hard invariants:
//! - 100% pure-integer fixed-point arithmetic (`Milli(i64)` / `i64` / `i128` / `bp`), ZERO `f64`.
//! - Deterministic `BTreeMap` / `BTreeSet` only (ZERO `HashMap`), ZERO Lua calls.
//! - Every monetary & escrow leg commits via `world.ledger` honoring SFC I1–I4.

#[path = "yard_orders.rs"]
mod yard_orders;
pub(super) use yard_orders::{contract_demand, stage_prepaid_phase3};

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::hooks::CoreError;
use crate::milli::{ln_milli_ratio, Milli};
use crate::v2::contracts;
use crate::v2::corp_science::{init_corp_science, is_process_unlocked};
use crate::v2::military::is_warship;
use crate::v2::types::{
    fnv1a64, AccountId, AssemblyYardState, BlueprintSlotInstallV2, BlueprintV2, ComponentCategory,
    ComponentDevStage, ComponentQuoteLineV2, CorpDoctrine, CorpState, DeliveryLotStatus,
    EscrowSubAccount, FleetDoctrine, FleetV2, FrozenShipSpecs, HouseDealOffer,
    HullClass, HullSlotDefV2, InstalledComponentSnapV2, JitProcurementChannel, LocationId, OwnerId,
    ProcurementStatus, ProductionLineMode, SettlementMode, ShipBuildQuoteV2, ShipInstance,
    ShipOriginV2, ShipyardJobV2, WorkshopLineState, WorkshopOrderTaskV2, WorldV2, YardScale,
};
use crate::v2::vic3_economy;

const RETOOL_FLOW_LINE_COST_TRADE: i64 = 120;
const RETOOL_FLOW_LINE_DAYS: u32 = 15;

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
        summary: "标准化轨道泊位激光定位夹具，全三级总装厂日合拢效率 +15%。",
        cash_cost: 260,
        material_id: "composites",
        material_qty: 12,
    },
    ToolingCatalogEntry {
        id: "imp_weld_phased_qa",
        name: "相控阵超声波自动焊缝质检",
        summary: "消除船壳焊缝微裂纹，全系定型舰船基础可靠度 +250 bp，船壳与武备车间日产能 +20%。",
        cash_cost: 320,
        material_id: "alloys",
        material_qty: 14,
    },
    ToolingCatalogEntry {
        id: "imp_cryo_reclaim_loop",
        name: "黑体辐射涂层与余热回收回路",
        summary: "全舰外壁有效辐射散热能力 +10%，飞控洁净室与热控车间日产能 +25%。",
        cash_cost: 360,
        material_id: "superconductors",
        material_qty: 10,
    },
];

/// Canonicalize legacy 4-workshop IDs into the V2.3 7-component-workshop IDs.
pub fn normalize_workshop_id(raw: &str) -> &str {
    match raw {
        "foundry" => "structures_shop",
        "synthetics" => "habitat_shop",
        "cleanroom" => "electronics_shop",
        "subsystem_line" => "ordnance_shop",
        other => other,
    }
}

/// Initialize the 7 dedicated 1:1 Component Workshops for a corporation (all start at Lv.1 FlexibleJobShop).
pub fn init_corp_workshops() -> BTreeMap<String, WorkshopLineState> {
    let mut map = BTreeMap::new();
    for cat in ComponentCategory::ALL {
        let base_daily = match cat {
            ComponentCategory::Thruster => 18,
            ComponentCategory::Reactor => 18,
            ComponentCategory::HullShell => 20,
            ComponentCategory::Cabin => 18,
            ComponentCategory::Control => 16,
            ComponentCategory::Radiator => 18,
            ComponentCategory::Weapon => 18,
        };
        map.insert(
            cat.workshop_id().to_string(),
            WorkshopLineState {
                id: cat.workshop_id().to_string(),
                name: cat.workshop_name_zh().to_string(),
                category: Some(cat),
                art_key: cat.art_key().to_string(),
                level: 1,
                base_daily_labor: base_daily,
                line_mode: ProductionLineMode::FlexibleJobShop,
                specialized_process: "proc_standard".to_string(),
                assigned_component_ids: Vec::new(),
                retool_days_left: 0,
            },
        );
    }
    map
}

/// Initialize the 3 Size-Scaled Final Assembly Yards (`Small=2`, `Medium=1`, `Capital=0`).
pub fn init_assembly_yards() -> BTreeMap<YardScale, AssemblyYardState> {
    let mut yards = BTreeMap::new();
    for scale in YardScale::ALL {
        let berths = match scale {
            YardScale::Small => 2,
            YardScale::Medium => 1,
            YardScale::Capital => 0,
        };
        yards.insert(
            scale,
            AssemblyYardState {
                scale,
                berths,
                daily_labor_per_berth: scale.base_daily_labor_per_berth(),
            },
        );
    }
    yards
}

/// Synchronize legacy `corp.shipyard_bays` KPI from authoritative `assembly_yards`.
pub fn sync_legacy_shipyard_bays(corp: &mut CorpState) {
    if corp.assembly_yards.is_empty() {
        corp.assembly_yards = init_assembly_yards();
    }
    corp.shipyard_bays = corp.assembly_yards.values().map(|y| y.berths).sum();
}

/// Versioned V2.2 -> V2.3 save/state migration helper:
/// - Ensures all 7 component workshops exist (migrating old 4-workshop levels cleanly);
/// - Ensures all 3 scaled assembly yards exist;
/// - Migrates any legacy `Payload` components with `reactive_armor` into `HullShell`.
pub fn migrate_corp_v23(corp: &mut CorpState, rng_secret: &str) {
    let already_v23 = !corp.science.physics_laws.is_empty()
        && corp.science.components.contains_key("comp_gen0_shell_stealth")
        && corp.science.components.contains_key("comp_gen0_ew_control")
        && !corp.science.components.values().any(|comp| {
            comp.category == ComponentCategory::Cabin
                && matches!(
                    comp.subtype.as_str(),
                    "reactive_armor"
                        | "composite_ceramic"
                        | "ablative_mirror"
                        | "nanoweave_frame"
                        | "stealth_ram"
                )
        })
        && ComponentCategory::ALL.iter().all(|cat| {
            corp.workshops
                .get(cat.workshop_id())
                .is_some_and(|w| w.category == Some(*cat) && !w.art_key.is_empty())
        })
        && !corp.assembly_yards.is_empty()
        && corp
            .blueprints
            .values()
            .any(|b| b.hull_class == HullClass::Survey && b.specs.valid);
    if already_v23 {
        sync_legacy_shipyard_bays(corp);
        return;
    }

    if corp.science.physics_laws.is_empty() || corp.science.components.is_empty() {
        corp.science = init_corp_science(rng_secret);
    } else {
        // Ensure new Gen-0 HullShell/Cabin/Control/Radiator/Thruster/Reactor parts exist for old saves!
        let fresh_sci = init_corp_science(rng_secret);
        for (cid, comp) in fresh_sci.components {
            corp.science.components.entry(cid).or_insert(comp);
        }
        for (rk, snap) in fresh_sci.certified_snapshots {
            corp.science.certified_snapshots.entry(rk).or_insert(snap);
        }
        for comp in corp.science.components.values_mut() {
            if comp.category == ComponentCategory::Cabin
                && matches!(
                    comp.subtype.as_str(),
                    "reactive_armor"
                        | "composite_ceramic"
                        | "ablative_mirror"
                        | "nanoweave_frame"
                        | "stealth_ram"
                )
            {
                comp.category = ComponentCategory::HullShell;
            }
        }
    }

    let has_v23_shops = ComponentCategory::ALL
        .iter()
        .all(|c| corp.workshops.contains_key(c.workshop_id()));
    if !has_v23_shops {
        let mut migrated = init_corp_workshops();
        for (old_id, old_w) in &corp.workshops {
            let mapped = normalize_workshop_id(old_id);
            if let Some(target) = migrated.get_mut(mapped) {
                target.level = target.level.max(old_w.level);
                target.specialized_process = old_w.specialized_process.clone();
            }
        }
        corp.workshops = migrated;
    } else {
        for cat in ComponentCategory::ALL {
            if let Some(w) = corp.workshops.get_mut(cat.workshop_id()) {
                w.category = Some(cat);
                if w.art_key.is_empty() {
                    w.art_key = cat.art_key().to_string();
                }
            }
        }
    }

    if corp.assembly_yards.is_empty() {
        corp.assembly_yards = init_assembly_yards();
        if corp.shipyard_bays > 3 {
            let extra = corp.shipyard_bays - 3;
            if let Some(sm) = corp.assembly_yards.get_mut(&YardScale::Small) {
                sm.berths = (sm.berths + extra).min(YardScale::Small.max_berths());
            }
        }
    }
    sync_legacy_shipyard_bays(corp);

    // Ensure every Corp (including restored rooms) carries the starter low-cost Survey Scout blueprint!
    if !corp
        .blueprints
        .values()
        .any(|b| b.hull_class == HullClass::Survey && b.specs.valid)
    {
        let slots = synthesize_slots_for_role(Some(corp), HullClass::Survey, "survey_scout");
        let specs = evaluate_modular_blueprint_specs(
            Some(corp),
            HullClass::Survey,
            &slots,
            "proc_budget_cast",
        );
        corp.blueprints
            .entry("bp_survey_mk1".to_string())
            .or_insert_with(|| BlueprintV2 {
                id: "bp_survey_mk1".to_string(),
                owner_corp: corp.id.clone(),
                name: "微光级深空探测艇".to_string(),
                hull_class: HullClass::Survey,
                thruster_tier: 1,
                armor_tier: 1,
                weapon_tier: 0,
                automation_tier: 0,
                process_id: "proc_budget_cast".to_string(),
                slots,
                parent_blueprint_id: None,
                block_number: 1,
                prototype_tested: true,
                maturity_bp: 1_000,
                patent_id: None,
                specs,
                built_count: 0,
                created_day: 0,
                // --- [lego-ship-architect] ---
                block_layout: None,
                block_eval: None,
            });
    }
}

/// Authoritative 2D modular slot topology for all 7 V2 hull classes (`hull_shell / stern / internal / exterior / hardpoint`).
/// Every ship mandates 1 dedicated `hull_shell` slot!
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
            s("shell_1", "hull_shell", "主舰体外壳/装甲壳", 146, 26),
            s("stern_1", "stern", "主推进尾舱", 52, 75),
            s("core_1", "internal", "核心动力反应堆", 118, 75),
            s("bridge_1", "internal", "飞控与航电舰桥", 174, 75),
            s("util_1", "internal", "功能舱室/燃料舱", 146, 102),
            s("ext_1", "exterior", "上舷热控散热/挂甲", 146, 48),
            s("ext_2", "exterior", "下舷热控散热/挂甲", 202, 104),
            s("hp_1", "hardpoint", "舰首主武备挂架", 236, 75),
        ],
        HullClass::Destroyer => vec![
            s("shell_1", "hull_shell", "驱逐舰主船壳装甲", 144, 22),
            s("stern_1", "stern", "左舷推进尾舱", 48, 58),
            s("stern_2", "stern", "右舷推进尾舱", 48, 92),
            s("core_1", "internal", "主反应堆舱", 114, 75),
            s("bridge_1", "internal", "战术飞控/EW舰桥", 172, 75),
            s("util_1", "internal", "功能舱室/损管/燃料", 144, 98),
            s("ext_1", "exterior", "左舷主散热阵", 136, 42),
            s("ext_2", "exterior", "右舷散热/挂甲带", 136, 112),
            s("hp_1", "hardpoint", "前甲板一号炮塔", 224, 58),
            s("hp_2", "hardpoint", "前甲板二号炮塔", 224, 92),
        ],
        HullClass::Cruiser => vec![
            s("shell_1", "hull_shell", "巡洋舰主龙骨船壳", 144, 18),
            s("stern_1", "stern", "一号主推进阵列", 42, 56),
            s("stern_2", "stern", "二号主推进阵列", 42, 94),
            s("core_1", "internal", "一号主反应堆舱", 104, 62),
            s("core_2", "internal", "二号副堆/燃料舱", 104, 88),
            s("bridge_1", "internal", "装甲飞控指挥桥", 164, 75),
            s("util_1", "internal", "旗舰/损管/居住舱", 164, 102),
            s("ext_1", "exterior", "左舷主散热翼阵", 134, 34),
            s("ext_2", "exterior", "右舷主散热翼阵", 134, 118),
            s("ext_3", "exterior", "外挂装甲/辅助散热", 196, 36),
            s("hp_1", "hardpoint", "舰首左联装重炮", 238, 56),
            s("hp_2", "hardpoint", "舰首右联装重炮", 238, 94),
        ],
        HullClass::Battleship => vec![
            s("shell_1", "hull_shell", "主力舰重型复合船壳", 150, 14),
            s("stern_1", "stern", "左翼重型推进器", 36, 50),
            s("stern_2", "stern", "中轴重型推进器", 36, 75),
            s("stern_3", "stern", "右翼重型推进器", 36, 100),
            s("core_1", "internal", "前主反应堆核心", 98, 60),
            s("core_2", "internal", "后主反应堆核心", 98, 90),
            s("bridge_1", "internal", "旗舰中央飞控核心", 158, 75),
            s("util_1", "internal", "一号旗舰/损管舱", 158, 50),
            s("util_2", "internal", "二号燃料/居住舱", 158, 100),
            s("ext_1", "exterior", "左舷主散热阵列", 128, 28),
            s("ext_2", "exterior", "右舷主散热阵列", 128, 126),
            s("ext_3", "exterior", "重型主装甲侧翼", 196, 32),
            s("hp_1", "hardpoint", "一号主炮塔基座", 224, 52),
            s("hp_2", "hardpoint", "二号主炮塔基座", 254, 75),
            s("hp_3", "hardpoint", "三号副炮/防空基座", 224, 98),
        ],
        HullClass::Mining => vec![
            s("shell_1", "hull_shell", "工业耐撞矿船船壳", 140, 24),
            s("stern_1", "stern", "工业推进尾舱", 54, 75),
            s("core_1", "internal", "工业反应堆舱", 112, 75),
            s("bridge_1", "internal", "作业飞控驾驶舱", 164, 58),
            s("util_1", "internal", "主选矿激光阵列舱", 216, 75),
            s("util_2", "internal", "矿石集装货舱/燃料舱", 164, 94),
            s("ext_1", "exterior", "外壁工业散热翼", 138, 44),
        ],
        HullClass::Freighter => vec![
            s("shell_1", "hull_shell", "远洋轻量化货船壳", 146, 20),
            s("stern_1", "stern", "远洋主推进舱", 46, 75),
            s("core_1", "internal", "长航时动力舱", 102, 75),
            s("bridge_1", "internal", "航运导航舰桥", 232, 75),
            s("util_1", "internal", "一号标准化重货舱", 146, 58),
            s("util_2", "internal", "二号标准化重货舱", 146, 92),
            s("util_3", "internal", "远洋燃料/维生舱", 190, 75),
            s("ext_1", "exterior", "外壁散热与护板", 146, 36),
        ],
        HullClass::Colony => vec![
            s("shell_1", "hull_shell", "深空辐射防护船壳", 142, 18),
            s("stern_1", "stern", "左推进尾舱", 44, 58),
            s("stern_2", "stern", "右推进尾舱", 44, 92),
            s("core_1", "internal", "大功率维生反应堆", 104, 75),
            s("bridge_1", "internal", "深空拓荒舰桥", 236, 75),
            s("util_1", "internal", "一号生态休眠建城舱", 156, 58),
            s("util_2", "internal", "二号远航燃料/维生舱", 156, 92),
            s("ext_1", "exterior", "左舷维生散热翼", 142, 34),
            s("ext_2", "exterior", "右舷辐射防护甲", 142, 118),
        ],
        HullClass::Survey => vec![
            s("shell_1", "hull_shell", "轻量化深空测绘壳", 148, 28),
            s("stern_1", "stern", "远航轻型推进尾舱", 56, 75),
            s("core_1", "internal", "紧凑型供能反应堆", 118, 75),
            s("bridge_1", "internal", "深空测绘传感舰桥", 214, 75),
            s("util_1", "internal", "增程燃料/探测舱", 162, 100),
            s("ext_1", "exterior", "外壁热控散热翼", 154, 48),
        ],
    }
}

/// Hull structural baseline constants calibrated to realistic V2.3 build durations:
/// `(base_dry_mass, base_max_struct_mass, base_fuel_mass, base_hp, base_armor, base_labor, hull_scale_bp)`
/// - Small (`30h/d/berth`): Corvette ~11-14d, Mining ~10-12d, Freighter ~11-14d
/// - Medium (`26h/d/berth`): Destroyer ~44-50d, Colony ~52-60d, Cruiser ~78-92d
/// - Capital (`22h/d/berth`): Battleship ~170-195d
fn hull_frame_constants(hull_class: HullClass) -> (i64, i64, i64, i64, i64, u32, i64) {
    // Slow-tempo generational frame baselines (`Small` 30h/d, `Medium` 26h/d, `Capital` 22h/d):
    // Small: ~2–6 months | Medium: ~3–5 years | Capital: ~15 years
    match hull_class {
        HullClass::Corvette => (95_000, 520_000, 95_000, 190_000, 24_000, 4_500, 10_000),
        HullClass::Destroyer => (220_000, 1_050_000, 210_000, 440_000, 48_000, 28_080, 16_000),
        HullClass::Cruiser => (640_000, 2_550_000, 520_000, 1_150_000, 105_000, 46_800, 32_000),
        HullClass::Battleship => (
            1_580_000, 5_800_000, 1_150_000, 2_650_000, 195_000, 118_800, 56_000,
        ),
        HullClass::Mining => (180_000, 740_000, 135_000, 180_000, 18_000, 3_600, 11_500),
        HullClass::Freighter => (250_000, 1_260_000, 210_000, 220_000, 20_000, 4_200, 13_500),
        HullClass::Colony => (520_000, 1_980_000, 410_000, 390_000, 28_000, 33_800, 22_000),
        HullClass::Survey => (48_000, 360_000, 72_000, 90_000, 10_000, 2_100, 5_000),
    }
}

/// Pick the newest certified component matching `(category, subtype)` WITHOUT meta-biasing across different subtypes!
fn pick_certified_subtype(
    sci: &crate::v2::types::CorpScienceBook,
    cat: ComponentCategory,
    subtype: &str,
    fallback_id: &str,
) -> String {
    sci.components
        .values()
        .filter(|c| {
            c.stage == ComponentDevStage::Certified && c.category == cat && c.subtype == subtype
        })
        .max_by(|a, b| {
            a.created_day
                .cmp(&b.created_day)
                .then_with(|| a.revision.cmp(&b.revision))
                .then_with(|| a.id.cmp(&b.id))
        })
        .map(|c| c.id.clone())
        .unwrap_or_else(|| fallback_id.to_string())
}

/// Mission-Role Slot Loadout Synthesizer (strictly purpose-built trade-offs, ZERO `innovation_score_bp` meta-bias!):
/// Supported `role` presets:
/// - `"balanced"` (general fleet duty)
/// - `"stealth_raider"` (`stealth_ram` + `chemical_vector` + `heatsink_bank` + `capacitor_pulse` + `missile`)
/// - `"laser_hunter"` (`nanoweave_frame` + `chemical_vector` + `compact_fusion` + `droplet_fin` + `laser` + `ew_firecontrol`)
/// - `"mirror_escort"` (`ablative_mirror` + `plasma_pinch` + `fission_pile` + `point_defense` + `manual_cic`)
/// - `"heavy_brawler"` (`composite_ceramic` + `compact_fusion` + `railgun` + `damage_control` + `manual_cic`)
/// - `"missile_barrage"` (`ablative_mirror` + `ion_cruiser` + `missile` + `ew_firecontrol` + `crew_habitat`)
/// - `"automated_expedition"` (`nanoweave_frame` + `ion_cruiser` + `neural_auto_bridge` + `crew_habitat` + `fuel_bunker`)
pub fn synthesize_slots_for_role(
    corp: Option<&CorpState>,
    hull_class: HullClass,
    role: &str,
) -> Vec<BlueprintSlotInstallV2> {
    let fallback_sci = init_corp_science("synth_role_default");
    let sci = corp.map(|c| &c.science).unwrap_or(&fallback_sci);

    let (shell_sub, shell_fb, thr_sub, thr_fb, reac_sub, reac_fb, rad_sub, rad_fb, ctrl_sub, ctrl_fb, wpn_sub, wpn_fb, util_sub, util_fb) =
        match role {
            "stealth_raider" => (
                "stealth_ram", "comp_gen0_shell_stealth",
                "chemical_vector", "comp_gen0_chem_thruster",
                "capacitor_pulse", "comp_gen0_pulse_reactor",
                "heatsink_bank", "comp_gen0_heatsink",
                "manual_cic", "comp_gen0_avionics",
                "missile", "comp_gen0_missile",
                "fuel_bunker", "comp_gen0_fuel",
            ),
            "laser_hunter" => (
                "nanoweave_frame", "comp_gen0_shell_nanoweave",
                "chemical_vector", "comp_gen0_chem_thruster",
                "compact_fusion", "comp_gen0_fusion_reactor",
                "droplet_fin", "comp_gen0_radiator",
                "ew_firecontrol", "comp_gen0_ew_control",
                "laser", "comp_gen0_laser",
                "fuel_bunker", "comp_gen0_fuel",
            ),
            "mirror_escort" => (
                "ablative_mirror", "comp_gen0_shell_mirror",
                "plasma_pinch", "comp_gen0_thruster",
                "fission_pile", "comp_gen0_reactor",
                "droplet_fin", "comp_gen0_radiator",
                "manual_cic", "comp_gen0_avionics",
                "point_defense", "comp_gen0_pd",
                "damage_control", "comp_gen0_dmg_ctrl",
            ),
            "heavy_brawler" => (
                "composite_ceramic", "comp_gen0_shell_ceramic",
                "plasma_pinch", "comp_gen0_thruster",
                "compact_fusion", "comp_gen0_fusion_reactor",
                "droplet_fin", "comp_gen0_radiator",
                "manual_cic", "comp_gen0_avionics",
                "railgun", "comp_gen0_railgun",
                "damage_control", "comp_gen0_dmg_ctrl",
            ),
            "missile_barrage" => (
                "ablative_mirror", "comp_gen0_shell_mirror",
                "ion_cruiser", "comp_gen0_ion_thruster",
                "fission_pile", "comp_gen0_reactor",
                "droplet_fin", "comp_gen0_radiator",
                "ew_firecontrol", "comp_gen0_ew_control",
                "missile", "comp_gen0_missile",
                "crew_habitat", "comp_gen0_crew_hab",
            ),
            "automated_expedition" => (
                "nanoweave_frame", "comp_gen0_shell_nanoweave",
                "ion_cruiser", "comp_gen0_ion_thruster",
                "compact_fusion", "comp_gen0_fusion_reactor",
                "droplet_fin", "comp_gen0_radiator",
                "neural_auto_bridge", "comp_gen0_auto_cic",
                "railgun", "comp_gen0_railgun",
                "crew_habitat", "comp_gen0_crew_hab",
            ),
            "survey_scout" => (
                "nanoweave_frame", "comp_gen0_shell_nanoweave",
                "ion_cruiser", "comp_gen0_ion_thruster",
                "fission_pile", "comp_gen0_reactor",
                "droplet_fin", "comp_gen0_radiator",
                "manual_cic", "comp_gen0_avionics",
                "point_defense", "comp_gen0_pd",
                "fuel_bunker", "comp_gen0_fuel",
            ),
            _ => (
                "composite_ceramic", "comp_gen0_shell_ceramic",
                "plasma_pinch", "comp_gen0_thruster",
                "fission_pile", "comp_gen0_reactor",
                "droplet_fin", "comp_gen0_radiator",
                "manual_cic", "comp_gen0_avionics",
                "railgun", "comp_gen0_railgun",
                "fuel_bunker", "comp_gen0_fuel",
            ),
        };

    let shell_id = pick_certified_subtype(sci, ComponentCategory::HullShell, shell_sub, shell_fb);
    let thr_id = pick_certified_subtype(sci, ComponentCategory::Thruster, thr_sub, thr_fb);
    let reac_id = pick_certified_subtype(sci, ComponentCategory::Reactor, reac_sub, reac_fb);
    let rad_id = pick_certified_subtype(sci, ComponentCategory::Radiator, rad_sub, rad_fb);
    let ctrl_id = pick_certified_subtype(sci, ComponentCategory::Control, ctrl_sub, ctrl_fb);
    let wpn_id = pick_certified_subtype(sci, ComponentCategory::Weapon, wpn_sub, wpn_fb);
    let pd_id = pick_certified_subtype(sci, ComponentCategory::Weapon, "point_defense", "comp_gen0_pd");
    let arm_id = pick_certified_subtype(sci, ComponentCategory::HullShell, "reactive_armor", "comp_gen0_armor");
    let util_id = pick_certified_subtype(sci, ComponentCategory::Cabin, util_sub, util_fb);
    let flag_id = pick_certified_subtype(sci, ComponentCategory::Cabin, "flag_command", "comp_gen0_flag_cmd");
    let fuel_id = pick_certified_subtype(sci, ComponentCategory::Cabin, "fuel_bunker", "comp_gen0_fuel");
    let mine_id = pick_certified_subtype(sci, ComponentCategory::Cabin, "mining_rig", "comp_gen0_mining");
    let cargo_id = pick_certified_subtype(sci, ComponentCategory::Cabin, "cargo_bay", "comp_gen0_cargo");
    let col_id = pick_certified_subtype(sci, ComponentCategory::Cabin, "colony_pod", "comp_gen0_colony");

    let layout = hull_slot_layout(hull_class);
    let mut installs = Vec::with_capacity(layout.len());
    let mut ext_idx = 0usize;
    let mut util_idx = 0usize;
    let mut hp_idx = 0usize;

    for slot in layout {
        let comp_id = match slot.zone.as_str() {
            "hull_shell" => {
                if matches!(hull_class, HullClass::Freighter | HullClass::Mining | HullClass::Survey)
                    && role == "balanced"
                {
                    pick_certified_subtype(sci, ComponentCategory::HullShell, "nanoweave_frame", "comp_gen0_shell_nanoweave")
                } else {
                    shell_id.clone()
                }
            }
            "stern" => thr_id.clone(),
            "hardpoint" => {
                hp_idx += 1;
                if hull_class == HullClass::Battleship && hp_idx == 3 && role == "heavy_brawler" {
                    pd_id.clone()
                } else {
                    wpn_id.clone()
                }
            }
            "exterior" => {
                ext_idx += 1;
                let min_rads = if matches!(hull_class, HullClass::Cruiser | HullClass::Battleship) {
                    2
                } else {
                    1
                };
                if ext_idx <= min_rads || role == "stealth_raider" || role == "laser_hunter" {
                    rad_id.clone()
                } else {
                    arm_id.clone()
                }
            }
            _ => {
                if slot.slot_id.starts_with("core") {
                    reac_id.clone()
                } else if slot.slot_id.starts_with("bridge") {
                    ctrl_id.clone()
                } else {
                    util_idx += 1;
                    match hull_class {
                        HullClass::Mining => {
                            if util_idx == 1 { mine_id.clone() } else { cargo_id.clone() }
                        }
                        HullClass::Freighter => {
                            if util_idx <= 2 { cargo_id.clone() } else { fuel_id.clone() }
                        }
                        HullClass::Colony => {
                            if util_idx == 1 { col_id.clone() } else { fuel_id.clone() }
                        }
                        HullClass::Battleship => {
                            if util_idx == 1 && role == "heavy_brawler" {
                                flag_id.clone()
                            } else {
                                util_id.clone()
                            }
                        }
                        _ => util_id.clone(),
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

/// Backward-compatible slot synthesizer used by legacy `SaveBlueprint` calls without explicit `slots`.
pub fn synthesize_slots_for_hull(
    corp: Option<&CorpState>,
    hull_class: HullClass,
    automation_tier: u8,
    armor_heavy: bool,
) -> Vec<BlueprintSlotInstallV2> {
    let role = if automation_tier > 0 {
        "automated_expedition"
    } else if armor_heavy {
        "heavy_brawler"
    } else {
        "balanced"
    };
    synthesize_slots_for_role(corp, hull_class, role)
}

/// Authoritative Pure-Integer Modular Ship Blueprint Evaluator (V2.3):
/// - Enforces all 7 component categories & mandatory `hull_shell`, `stern`, `core`, `bridge`, `exterior`.
/// - Separates BASE power/heat (100% mandatory!) from WEAPON peak power/heat (determines `sustained_duty_bp` & `burst_rounds`!).
/// - Freezes per-weapon-class firepower (`kinetic / thermal / missile / pd_intercept`) and multi-axis combat profile.
pub fn evaluate_modular_blueprint_specs(
    corp: Option<&CorpState>,
    hull_class: HullClass,
    slots: &[BlueprintSlotInstallV2],
    process_id: &str,
) -> FrozenShipSpecs {
    let fallback_sci = init_corp_science("eval_default");
    let sci = corp.map(|c| &c.science).unwrap_or(&fallback_sci);
    let empty_tooling = BTreeSet::new();
    let tooling = corp.map(|c| &c.unlocked_tooling).unwrap_or(&empty_tooling);

    let (base_dry, base_max_struct, base_fuel, base_hp, base_armor, base_labor, hull_scale_bp) =
        hull_frame_constants(hull_class);
    let layout = hull_slot_layout(hull_class);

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
            errors.push(format!("船体工艺 `{process_id}` 尚未通过材料科学表征解锁"));
        }
    }

    let mut dry_mass = round_div_i128(base_dry as i128 * proc_mass_bp as i128, 10_000) as i64;
    let mut max_struct = base_max_struct;
    let mut fuel_mass = base_fuel;
    let mut cargo_cap = 0i64;
    let mut hp_milli = base_hp;
    let mut armor_milli = base_armor;
    let mut firepower_milli = 0i64;
    let mut kinetic_firepower_milli = 0i64;
    let mut thermal_firepower_milli = 0i64;
    let mut missile_firepower_milli = 0i64;
    let mut pd_intercept_milli = 0i64;
    let mut pen_max_milli = 15_000i64;

    let mut power_gen = 0i64;
    let mut base_power_draw = 4_000i64;
    let mut weapon_power_draw = 0i64;
    let mut base_heat_gen = 3_500i64;
    let mut weapon_heat_gen = 0i64;
    let mut total_thrust = 0i64;
    let mut isp_weighted_num: i128 = 0;
    let mut thrust_for_isp: i128 = 0;

    let mut crew_red_bp = 0u32;
    let mut mining_yield_bp = 0u32;
    let mut colony_speed_bp = 0u32;
    let mut screen_bonus_bp = 0u32;
    let mut kinetic_resist_bp = 0u32;
    let mut thermal_resist_bp = 0u32;
    let mut evasion_mod_bp: i32 = 0;
    let mut ew_power_bp = 0u32;
    let mut ew_resist_acc: i32 = 1_000;
    let mut damage_control_bp = 0u32;
    let mut fleet_cmd_bp = 0u32;
    let mut supply_save_bp = 0u32;
    let mut has_burst_cap = false;

    let mut rel_sum: i64 = 0;
    let mut rel_cnt: i64 = 0;
    let mut total_labor: u32 =
        (round_div_i128(base_labor as i128 * proc_labor_bp as i128, 10_000) as u32).max(40);

    let mut material_bom: BTreeMap<String, Milli> = BTreeMap::new();
    let mut part_bom: BTreeMap<String, u32> = BTreeMap::new();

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

    let mut seen_slots = BTreeSet::new();
    let mut shell_cnt = 0u32;
    let mut thr_cnt = 0u32;
    let mut reac_cnt = 0u32;
    let mut rad_cnt = 0u32;
    let mut ctrl_cnt = 0u32;
    let mut wpn_cnt = 0u32;
    let mut doctrine_counts: BTreeMap<String, u32> = BTreeMap::new();

    let slot_scale_bp: i64 = match hull_class {
        HullClass::Survey => 5_500,
        HullClass::Corvette | HullClass::Mining => 10_000,
        HullClass::Freighter => 12_000,
        HullClass::Destroyer | HullClass::Colony => 15_000,
        HullClass::Cruiser => 26_000,
        HullClass::Battleship => 42_000,
    };
    let mut heat_diss = round_div_i128(10_000i128 * slot_scale_bp as i128, 10_000) as i64;

    for inst in slots {
        if !seen_slots.insert(inst.slot_id.clone()) {
            errors.push(format!("槽位 `{}` 存在重复安装", inst.slot_id));
            continue;
        }
        let Some(slot_def) = layout.iter().find(|s| s.slot_id == inst.slot_id) else {
            errors.push(format!("舰体 {:?} 不存在槽位 `{}`", hull_class, inst.slot_id));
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

        let scaled_fp = sc(cs.firepower_milli);
        firepower_milli += scaled_fp;
        if cs.penetration_milli > 0 {
            pen_max_milli = pen_max_milli.max(sc(cs.penetration_milli));
        }
        power_gen += sc(cs.power_gen_milli);
        if comp.category == ComponentCategory::Weapon {
            weapon_power_draw += sc(cs.power_draw_milli);
            weapon_heat_gen += sc(cs.heat_gen_milli);
        } else {
            base_power_draw += sc(cs.power_draw_milli);
            base_heat_gen += sc(cs.heat_gen_milli);
        }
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
        kinetic_resist_bp = (kinetic_resist_bp + cs.kinetic_resist_bp).min(5_500);
        thermal_resist_bp = (thermal_resist_bp + cs.thermal_resist_bp).min(5_500);
        evasion_mod_bp = evasion_mod_bp.saturating_add(cs.evasion_bp);
        ew_power_bp = ew_power_bp.max(cs.ew_power_bp);
        ew_resist_acc = ew_resist_acc.saturating_add(cs.ew_resist_bp);
        damage_control_bp = (damage_control_bp + cs.damage_control_bp).min(2_500);
        fleet_cmd_bp = fleet_cmd_bp.max(cs.fleet_cmd_bp);
        supply_save_bp = (supply_save_bp + cs.supply_save_bp).min(4_500);
        if cs.burst_capacity_bp > 0 {
            has_burst_cap = true;
        }
        if cs.pd_intercept_milli > 0 {
            pd_intercept_milli += sc(cs.pd_intercept_milli);
        }

        rel_sum += cs.reliability_bp as i64;
        rel_cnt += 1;

        let part_mult = ((slot_scale_bp + 5_000) / 10_000).max(1) as u32;
        total_labor = total_labor.saturating_add(cs.unit_labor_hours.saturating_mul(part_mult));
        *part_bom.entry(comp.id.clone()).or_insert(0) += part_mult;
        for (mat_id, &q) in &cs.unit_bom {
            let scaled_q = q.mul_bp(slot_scale_bp);
            *material_bom.entry(mat_id.clone()).or_insert(Milli::ZERO) += scaled_q;
        }

        match comp.category {
            ComponentCategory::HullShell => {
                if slot_def.zone == "hull_shell" {
                    shell_cnt += 1;
                }
            }
            ComponentCategory::Thruster => thr_cnt += 1,
            ComponentCategory::Reactor => reac_cnt += 1,
            ComponentCategory::Radiator => rad_cnt += 1,
            ComponentCategory::Control => ctrl_cnt += 1,
            ComponentCategory::Weapon => {
                wpn_cnt += 1;
                *doctrine_counts.entry(comp.subtype.clone()).or_insert(0) += 1;
                match comp.subtype.as_str() {
                    "laser" => thermal_firepower_milli += scaled_fp,
                    "missile" => missile_firepower_milli += scaled_fp,
                    _ => kinetic_firepower_milli += scaled_fp,
                }
            }
            ComponentCategory::Cabin => {}
        }
    }

    if tooling.contains("imp_cryo_reclaim_loop") {
        heat_diss = round_div_i128(heat_diss as i128 * 11_000, 10_000) as i64;
    }

    // Core 7-category subsystem presence rules
    if shell_cnt == 0 {
        errors.push("缺少主舰体外壳/装甲壳 (hull_shell)".into());
    }
    if thr_cnt == 0 {
        errors.push("缺少尾部推进器总成 (stern)".into());
    }
    if reac_cnt == 0 {
        errors.push("缺少内舱反应堆堆芯 (internal)".into());
    }
    if rad_cnt == 0 {
        errors.push("缺少外壁散热/热控系统 (exterior)".into());
    }
    if ctrl_cnt == 0 {
        errors.push("缺少飞控与航电舰桥核心 (internal)".into());
    }
    if is_warship(hull_class) && wpn_cnt == 0 {
        errors.push("军用作战舰体必须至少挂载 1 门主武备 (hardpoint)".into());
    }
    if hull_class == HullClass::Mining && mining_yield_bp == 0 {
        errors.push("深空采矿船必须安装至少 1 座「激光选矿阵列舱」".into());
    }
    if hull_class == HullClass::Freighter && cargo_cap == 0 {
        errors.push("星际货船必须安装至少 1 座「标准化集装箱货舱」".into());
    }
    if hull_class == HullClass::Colony && colony_speed_bp == 0 {
        errors.push("拓荒殖民船必须安装至少 1 座「生态建城休眠舱」".into());
    }

    let wet_mass_milli = dry_mass + fuel_mass + cargo_cap / 2;
    let power_draw = base_power_draw + weapon_power_draw;
    let heat_gen = base_heat_gen + weapon_heat_gen;

    // M3: Separate Base Load (100% hard check) vs Weapon Sustained Duty Cycle (`sustained_duty_bp` + `burst_rounds`)!
    if power_gen < base_power_draw {
        errors.push(format!(
            "基础供电赤字：发电 {}.{} MW < 舰体推进/飞控基础功耗 {}.{} MW（无法起航）",
            power_gen / 1_000,
            (power_gen.unsigned_abs() % 1_000) / 100,
            base_power_draw / 1_000,
            (base_power_draw.unsigned_abs() % 1_000) / 100
        ));
    }
    if !has_burst_cap && power_gen < power_draw {
        errors.push(format!(
            "能源赤字：发电 {}.{} MW < 满载功耗 {}.{} MW（请换装更高输出聚变堆或脉冲电容堆）",
            power_gen / 1_000,
            (power_gen.unsigned_abs() % 1_000) / 100,
            power_draw / 1_000,
            (power_draw.unsigned_abs() % 1_000) / 100
        ));
    }
    if heat_diss < base_heat_gen {
        errors.push(format!(
            "基础热控过载：稳态散热 {}.{} MW < 航行基础产热 {}.{} MW（请增设散热翼阵）",
            heat_diss / 1_000,
            (heat_diss.unsigned_abs() % 1_000) / 100,
            base_heat_gen / 1_000,
            (base_heat_gen.unsigned_abs() % 1_000) / 100
        ));
    }
    if !has_burst_cap && heat_diss < heat_gen {
        errors.push(format!(
            "热控过载：外壁散热 {}.{} MW < 满载产热 {}.{} MW（请增设散热翼阵或装配封闭相变吸热罐）",
            heat_diss / 1_000,
            (heat_diss.unsigned_abs() % 1_000) / 100,
            heat_gen / 1_000,
            (heat_gen.unsigned_abs() % 1_000) / 100
        ));
    }
    if wet_mass_milli > max_struct {
        errors.push(format!(
            "龙骨超重：满载湿重 {} t > 结构承重上限 {} t（请加装龙骨加强舱或采用纳米轻量化船壳）",
            wet_mass_milli / 1000,
            max_struct / 1000
        ));
    }

    let power_duty_bp: i64 = if weapon_power_draw <= 0 {
        10_000
    } else {
        let spare = (power_gen - base_power_draw).max(0);
        round_div_i128(spare as i128 * 10_000, weapon_power_draw as i128).clamp(4_500, 10_000)
            as i64
    };
    let heat_duty_bp: i64 = if weapon_heat_gen <= 0 {
        10_000
    } else {
        let spare = (heat_diss - base_heat_gen).max(0);
        round_div_i128(spare as i128 * 10_000, weapon_heat_gen as i128).clamp(4_500, 10_000) as i64
    };
    let sustained_duty_bp = power_duty_bp.min(heat_duty_bp) as u32;
    let burst_rounds: u8 = if has_burst_cap { 2 } else { 0 };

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

    // Evasion derives from hull size agility + real acceleration + shell/radiator signature modifiers
    let hull_base_evasion: i32 = match hull_class {
        HullClass::Corvette => 2_200,
        HullClass::Survey => 1_800,
        HullClass::Destroyer => 1_300,
        HullClass::Cruiser => 650,
        HullClass::Battleship => 250,
        _ => 400,
    };
    let accel_evasion = ((accel_milli - 3_000) / 5).clamp(-600, 1_800) as i32;
    let evasion_bp = (hull_base_evasion + accel_evasion + evasion_mod_bp).clamp(0, 6_500) as u32;
    let ew_resist_bp = ew_resist_acc.clamp(0, 5_000) as u32;

    let avg_comp_rel = if rel_cnt > 0 { rel_sum / rel_cnt } else { 8_800 };
    let weld_qa_bonus = if tooling.contains("imp_weld_phased_qa") {
        250
    } else {
        0
    };
    let reliability_bp = (avg_comp_rel + proc_rel_delta + weld_qa_bonus).clamp(5_500, 9_950) as u32;

    let base_crew = hull_class.base_crew_nominal() as i128;
    let raw_crew = round_div_i128(base_crew * (10_000 - crew_red_bp.min(5_500) as i128), 10_000);
    let crew_nominal = (((raw_crew + 500) / 1_000).max(1) * 1_000) as u32;
    let crew_min = crew_nominal.div_ceil(2);

    let raw_supply = (hull_class.command_size() as i64) * 550 + power_draw / 25;
    let supply_per_day_milli = round_div_i128(
        raw_supply as i128 * (10_000 - supply_save_bp as i128),
        10_000,
    )
    .max(200) as i64;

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
    let labor_cost_raw: i128 = (total_labor as i128) * 15;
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
        kinetic_firepower_milli,
        thermal_firepower_milli,
        missile_firepower_milli,
        pd_intercept_milli,
        kinetic_resist_bp,
        thermal_resist_bp,
        evasion_bp,
        ew_power_bp,
        ew_resist_bp,
        damage_control_bp,
        fleet_cmd_bp,
        burst_rounds,
        sustained_duty_bp,
        supply_save_bp,
        spec_revision: 1,
        law_epoch: 1,
    }
}

/// Series Production Learning Curve (Small hulls ONLY! Medium/Capital = 0% whole-ship learning discount!):
/// Returns `(maturity_bp, effective_labor_mult_bp, reliability_bonus_bp)`.
/// - `!prototype_tested && series_index == 0`: `(0, 6_200, 0)` (62% fast prototype assembly; starts at teething `reliability_bp` and matures via sea-trial & Duane operating part-months).
/// - `series_index` = `built_count + currently_queued_same_bp`.
/// - Small hulls: `L(idx) = max(7500, 10000 - 250 * min(idx, 10))` (up to `-25%` labor & `+450bp` rel!).
/// - Medium/Capital hulls: `10000 bp` (0% mass-production curve; bespoke one-off ships!).
pub fn blueprint_maturity_profile(
    hull_class: HullClass,
    prototype_tested: bool,
    series_index: u32,
) -> (u32, i64, u32) {
    if !prototype_tested && series_index == 0 {
        return (0, 6_200, 0);
    }
    if hull_class.yard_scale() != YardScale::Small {
        let maturity=series_index.min(10)*1000;
        return (maturity, 10_000, maturity*450/10000);
    }
    let n = series_index.min(10);
    let mat_bp = (n * 1_000).min(10_000);
    let labor_mult_bp = (10_000 - (n as i64) * 250).max(7_500);
    let rel_bonus_bp = (mat_bp * 450) / 10_000;
    (mat_bp, labor_mult_bp, rel_bonus_bp)
}

pub fn staff_need(corp:&CorpState)->i64 {
    let yard_staff: i64 = if corp.assembly_yards.is_empty() {
        (corp.shipyard_bays.max(1) as i64) * 105
    } else {
        corp.assembly_yards
            .values()
            .map(|y| (y.berths as i64) * y.scale.workforce_per_berth())
            .sum()
    };
    let workshop_staff: i64 = corp
        .workshops
        .values()
        .map(|w| {
            let extra = (w.level.saturating_sub(1)) as i64;
            match w.line_mode {
                ProductionLineMode::OemOutsource => 8,
                ProductionLineMode::FlexibleJobShop => 28 + extra * 12,
                ProductionLineMode::DedicatedFlowLine => 36 + extra * 16,
            }
        })
        .sum();
    (yard_staff + workshop_staff).max(120)
}

/// Re-anchored local HQ planet workforce staffing ratio (`0..=10000 bp`) across 3 Scaled Yards + 7 Workshops (M7).
/// Day-0 total staff need: `2*85 + 1*140 + 7*28 = 506` persons (matching legacy `520` persons with zero shock!).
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

    let corp_staff_need = staff_need(corp);
    let survival_floor = (pool.total_persons() * 2_500) / 10_000;
    let available = (pool.civilian_persons - survival_floor).max(0);
    let combined: i64 = world.corps.values().filter(|c| c.host_polity_id==corp.host_polity_id && c.hq_system_id==corp.hq_system_id).map(staff_need).sum();
    let avail_industrial = (available as i128 * corp_staff_need as i128 / combined.max(corp_staff_need) as i128) as i64;

    if avail_industrial >= corp_staff_need {
        10_000
    } else {
        (((avail_industrial as i128 * 10_000) / (corp_staff_need.max(1) as i128))
            .clamp(0, 10_000)) as u32
    }
}

/// Compute effective daily labor output of a specific component workshop.
pub fn workshop_effective_daily_labor(corp: &CorpState, workshop: &WorkshopLineState, wf_eff_bp: u32) -> u32 {
    let lvl = workshop.level.max(1) as i64;
    let lvl_mult_bp = 10_000 + (lvl - 1) * 5_000; // Lv1 1.0x, Lv2 1.5x, Lv3 2.0x, Lv4 2.5x
    let shift_bp: i64 = if corp.overtime_shift { 16_000 } else { 10_000 };
    let doc_bp: i64 = if corp.doctrine == CorpDoctrine::VerticalTitan {
        11_500
    } else {
        10_000
    };
    let tool_bp: i64 = if matches!(workshop.id.as_str(), "structures_shop" | "ordnance_shop")
        && corp.unlocked_tooling.contains("imp_weld_phased_qa")
    {
        12_000
    } else if matches!(workshop.id.as_str(), "electronics_shop" | "thermal_shop")
        && corp.unlocked_tooling.contains("imp_cryo_reclaim_loop")
    {
        12_500
    } else {
        10_000
    };
    (round_div_i128(
        round_div_i128(
            (workshop.base_daily_labor.max(8) as i128) * (lvl_mult_bp * shift_bp) as i128,
            100_000_000,
        ) * (doc_bp * tool_bp * (wf_eff_bp as i64)) as i128,
        1_000_000_000_000,
    ) as u32)
        .max(4)
}

/// Compute effective daily assembly labor output of a single berth in `scale`.
pub fn yard_effective_daily_labor(corp: &CorpState, scale: YardScale, wf_eff_bp: u32) -> u32 {
    let base = corp
        .assembly_yards
        .get(&scale)
        .map(|y| y.daily_labor_per_berth)
        .unwrap_or_else(|| scale.base_daily_labor_per_berth());
    let shift_bp: i64 = if corp.overtime_shift { 16_000 } else { 10_000 };
    let jig_bp: i64 = if corp.unlocked_tooling.contains("imp_quick_jig") {
        11_500
    } else {
        10_000
    };
    (round_div_i128(
        (base.max(10) as i128) * (shift_bp * jig_bp * (wf_eff_bp as i64)) as i128,
        1_000_000_000_000,
    ) as u32)
        .max(6)
}

/// Unified build feasibility planner (`M2`) used by RFQ bidding, Requisitions, Noble Deals & AI.
/// Returns `(can_start_now, estimated_days_for_quantity, summary)`.
pub fn plan_feasible_build(
    world: &WorldV2,
    corp_id: &str,
    hull_class: HullClass,
    quantity: u32,
) -> (bool, u32, String) {
    let Some(corp) = world.corps.get(corp_id) else {
        return (false, 999, "未知公司".into());
    };
    let scale = hull_class.yard_scale();
    let berths = corp
        .assembly_yards
        .get(&scale)
        .map(|y| y.berths)
        .unwrap_or(0);
    if berths == 0 {
        return (
            false,
            999,
            format!("尚未建成「{}」（需先扩建对应规模总装厂）", scale.label_zh()),
        );
    }
    let active_on_scale = corp
        .shipyard_jobs
        .iter()
        .filter(|j| j.yard_scale.unwrap_or(scale) == scale)
        .count() as u32;
    let wf_eff = compute_corp_workforce_efficiency_bp(world, corp);
    let daily_h = yard_effective_daily_labor(corp, scale, wf_eff);
    let (_, _, _, _, _, base_labor, _) = hull_frame_constants(hull_class);
    let time_scale_bp = world.rules_cfg.ship_build_time_scale_bp.clamp(500, 30_000) as u64;
    let scaled_labor = ((base_labor as u64) * time_scale_bp / 10_000).max(60) as u32;
    let est_single_days = ((scaled_labor + 120) / daily_h.max(1)).max(7) + 4;
    let waves = quantity.max(1).div_ceil(berths);
    let total_days = est_single_days * waves;
    let free_now = active_on_scale < berths;
    (
        free_now,
        total_days,
        format!(
            "{}（当前占用 {active_on_scale}/{berths}，预计 {quantity} 艘需约 {total_days} 日）",
            scale.label_zh()
        ),
    )
}

/// Configure one of the 7 Component Workshops (`DedicatedFlowLine`, `FlexibleJobShop`, `OemOutsource`).
/// Entering or changing locked SKUs on a `DedicatedFlowLine` charges `120` trade retooling fee + `15d` retool cooldown!
pub fn configure_production_line(
    world: &mut WorldV2,
    corp_id: &str,
    workshop_id: &str,
    line_mode: ProductionLineMode,
    specialized_process: &str,
    assigned_component_ids: Vec<String>,
) -> Result<String, CoreError> {
    let norm_id = normalize_workshop_id(workshop_id).to_string();
    let rng_secret = world.rng_secret.clone();

    let (host_pid, w_name, needs_retool_fee, clean_ids) = {
        let corp = world
            .corps
            .get_mut(corp_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到公司: {corp_id}")))?;
        migrate_corp_v23(corp, &rng_secret);

        if !is_process_unlocked(&corp.science, &corp.unlocked_tags, specialized_process) {
            return Err(CoreError::InvalidAction(format!(
                "工艺 `{specialized_process}` 尚未通过材料科学解锁"
            )));
        }
        let w = corp
            .workshops
            .get(&norm_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("未知组件车间: {workshop_id}")))?;
        let req_cat = w
            .category
            .or_else(|| ComponentCategory::from_workshop_id(&norm_id))
            .ok_or_else(|| CoreError::InvalidAction(format!("车间 `{norm_id}` 未绑定组件类别")))?;
        let cap = (w.level as usize).max(1) * 2;

        let mut dedup_ids = Vec::new();
        if line_mode == ProductionLineMode::DedicatedFlowLine {
            for cid in &assigned_component_ids {
                if dedup_ids.contains(cid) {
                    continue;
                }
                let comp = corp
                    .science
                    .components
                    .get(cid)
                    .ok_or_else(|| CoreError::InvalidAction(format!("找不到部件: {cid}")))?;
                if comp.stage != ComponentDevStage::Certified {
                    return Err(CoreError::InvalidAction(format!(
                        "部件「{}」尚未定型 (Certified)，不能上专精流水线",
                        comp.name
                    )));
                }
                if comp.category != req_cat {
                    return Err(CoreError::InvalidAction(format!(
                        "部件「{}」属于「{}」，不能挂到「{}」（应前往 {}）",
                        comp.name,
                        comp.category.label_zh(),
                        w.name,
                        comp.category.workshop_name_zh()
                    )));
                }
                dedup_ids.push(cid.clone());
            }
            if dedup_ids.len() > cap {
                return Err(CoreError::InvalidAction(format!(
                    "「{}」Lv.{} 最多绑定 {cap} 款专精量产部件（当前传入 {} 款，请先扩建车间升级）",
                    w.name,
                    w.level,
                    dedup_ids.len()
                )));
            }
        }

        let changing_flow = line_mode == ProductionLineMode::DedicatedFlowLine
            && (w.line_mode != ProductionLineMode::DedicatedFlowLine
                || w.assigned_component_ids != dedup_ids);
        (
            corp.host_polity_id.clone(),
            w.name.clone(),
            changing_flow,
            dedup_ids,
        )
    };

    if needs_retool_fee {
        let fee = Milli::from_int(RETOOL_FLOW_LINE_COST_TRADE);
        world.ledger.transfer(
            AccountId::Corp(corp_id.to_string()),
            AccountId::Households(host_pid),
            fee,
            format!("车间「{w_name}」专精流水线工装换线费"),
            None,
        )?;
        if let Some(c) = world.corps.get_mut(corp_id) {
            c.monthly_cogs_acc += fee;
        }
    }

    if let Some(corp) = world.corps.get_mut(corp_id) {
        corp.tutorial.workshop_or_trade_done = true;
        if let Some(w) = corp.workshops.get_mut(&norm_id) {
            w.line_mode = line_mode;
            w.specialized_process = specialized_process.to_string();
            w.assigned_component_ids = clean_ids.clone();
            w.retool_days_left = if needs_retool_fee {
                RETOOL_FLOW_LINE_DAYS
            } else {
                0
            };
        }
    }

    let mode_zh = match line_mode {
        ProductionLineMode::DedicatedFlowLine => {
            if needs_retool_fee {
                format!(
                    "专精流水线（锁 {} 款 SKU，换线费 {RETOOL_FLOW_LINE_COST_TRADE} 信用，{RETOOL_FLOW_LINE_DAYS} 日磨合后享 -10% 料 / -30% 工时）",
                    clean_ids.len()
                )
            } else {
                format!("专精流水线（锁 {} 款 SKU）", clean_ids.len())
            }
        }
        ProductionLineMode::FlexibleJobShop => "柔性定制工坊（通用认证件，零换线冷却）".to_string(),
        ProductionLineMode::OemOutsource => "外包采购接口（大幅降月运维与用工，标准件绕开车间排队 +26% 外包加价）".to_string(),
    };
    Ok(format!(
        "车间「{w_name}」产线已配置为：{mode_zh} · 专精工艺 `{specialized_process}`"
    ))
}

/// Upgrade one of the 7 dedicated Component Workshops (`Lv.1 -> Lv.4`), capitalized over 24 months.
pub fn upgrade_workshop(
    world: &mut WorldV2,
    corp_id: &str,
    workshop_id: &str,
) -> Result<String, CoreError> {
    let norm_id = normalize_workshop_id(workshop_id).to_string();
    let rng_secret = world.rng_secret.clone();
    let (host_pid, cur_lvl, w_name) = {
        let corp = world
            .corps
            .get_mut(corp_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到公司: {corp_id}")))?;
        migrate_corp_v23(corp, &rng_secret);
        let w = corp
            .workshops
            .get(&norm_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("未知组件车间: {workshop_id}")))?;
        if w.level >= 4 {
            return Err(CoreError::InvalidAction(format!(
                "「{}」已达最高等级 Lv.4",
                w.name
            )));
        }
        (corp.host_polity_id.clone(), w.level, w.name.clone())
    };

    let cost = match cur_lvl {
        1 => Milli::from_int(480),
        2 => Milli::from_int(820),
        _ => Milli::from_int(1_250),
    };
    world.ledger.transfer(
        AccountId::Corp(corp_id.to_string()),
        AccountId::Households(host_pid),
        cost,
        format!("扩建组件车间 {w_name} -> Lv.{}", cur_lvl + 1),
        None,
    )?;

    let corp = world.corps.get_mut(corp_id).unwrap();
    if let Some(w) = corp.workshops.get_mut(&norm_id) {
        w.level += 1;
    }
    corp.capex_depreciation.push((24, Milli(cost.raw() / 24)));
    Ok(format!(
        "「{w_name}」已扩建至 Lv.{}（日产能 +50%，专精流水线可锁 SKU 上限增至 {} 款）",
        cur_lvl + 1,
        (cur_lvl + 1) * 2
    ))
}

/// Capitalize and construct 1 new Final Assembly Yard berth of a specific `YardScale` (`Small / Medium / Capital`).
pub fn expand_assembly_yard(
    world: &mut WorldV2,
    corp_id: &str,
    scale: YardScale,
) -> Result<String, CoreError> {
    let rng_secret = world.rng_secret.clone();
    let (host_pid, _cur_berths) = {
        let corp = world
            .corps
            .get_mut(corp_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到公司: {corp_id}")))?;
        migrate_corp_v23(corp, &rng_secret);
        let cur = corp
            .assembly_yards
            .get(&scale)
            .map(|y| y.berths)
            .unwrap_or(0);
        if cur >= scale.max_berths() {
            return Err(CoreError::InvalidAction(format!(
                "「{}」泊位已达上限 ({}/{})",
                scale.label_zh(),
                cur,
                scale.max_berths()
            )));
        }
        (corp.host_polity_id.clone(), cur)
    };

    let capex = Milli::from_int(scale.expand_capex_trade());
    world.ledger.transfer(
        AccountId::Corp(corp_id.to_string()),
        AccountId::Households(host_pid),
        capex,
        format!("扩建 {} 泊位", scale.label_zh()),
        None,
    )?;

    let corp = world.corps.get_mut(corp_id).unwrap();
    let entry = corp
        .assembly_yards
        .entry(scale)
        .or_insert(AssemblyYardState {
            scale,
            berths: 0,
            daily_labor_per_berth: scale.base_daily_labor_per_berth(),
        });
    entry.berths += 1;
    let new_berths = entry.berths;
    sync_legacy_shipyard_bays(corp);
    corp.capex_depreciation.push((24, Milli(capex.raw() / 24)));

    Ok(format!(
        "「{}」扩建完工：泊位增至 {new_berths}/{}（资本支出 {}，24个月折旧）",
        scale.label_zh(),
        scale.max_berths(),
        fmt_milli(capex)
    ))
}

/// Unlock an industrial workshop/drydock tooling utility improvement via JIT material ordering (zero hoarding!).
pub fn unlock_tooling_improvement(
    world: &mut WorldV2,
    corp_id: &str,
    tooling_id: &str,
) -> Result<String, CoreError> {
    let entry = TOOLING_CATALOG
        .iter()
        .find(|e| e.id == tooling_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("未知工装改造项: {tooling_id}")))?;

    let host_pid = {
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
        corp.host_polity_id.clone()
    };

    let mut mat_demands = BTreeMap::new();
    mat_demands.insert(entry.material_id.to_string(), Milli::from_int(entry.material_qty));
    let (_, est_mat, _) = vic3_economy::jit_quote_materials_batch(
        world,
        corp_id,
        &mat_demands,
        JitProcurementChannel::AutoCheapest,
        None,
    )?;
    let cash_cost = Milli::from_int(entry.cash_cost);
    let bal = world.ledger.balance(&AccountId::Corp(corp_id.to_string()));
    if bal < cash_cost + est_mat {
        return Err(CoreError::InvalidAction(format!(
            "工装改造资金不足：工程费 {} + 实时材料费 {}，当前余额 {}",
            fmt_milli(cash_cost),
            fmt_milli(est_mat),
            fmt_milli(bal)
        )));
    }

    let (mat_paid, _, _) = vic3_economy::jit_procure_materials(
        world,
        corp_id,
        &mat_demands,
        JitProcurementChannel::AutoCheapest,
        None,
        &format!("工装改造 {}", entry.name),
    )?;
    world.ledger.transfer(
        AccountId::Corp(corp_id.to_string()),
        AccountId::Households(host_pid),
        cash_cost,
        format!("轨道工装改造: {}", entry.name),
        None,
    )?;

    if let Some(corp) = world.corps.get_mut(corp_id) {
        corp.unlocked_tooling.insert(tooling_id.to_string());
        corp.monthly_cogs_acc += mat_paid;
        corp.capex_depreciation
            .push((24, Milli(cash_cost.raw() / 24)));
    }

    Ok(format!(
        "工装专利改造「{}」已实时采料 ({}) 并投产：{}",
        entry.name,
        fmt_milli(mat_paid),
        entry.summary
    ))
}

/// Clone an existing blueprint into `Block N+1` with optional slot upgrades (enabling bespoke Medium/Capital lineage!).
pub fn clone_blueprint_block(
    world: &mut WorldV2,
    corp_id: &str,
    source_blueprint_id: &str,
    new_name: String,
    slot_overrides: Vec<BlueprintSlotInstallV2>,
) -> Result<String, CoreError> {
    let clean_name = new_name.trim();
    if clean_name.is_empty() {
        return Err(CoreError::InvalidAction("新改型蓝图名称不能为空".into()));
    }
    let rng_secret = world.rng_secret.clone();
    if let Some(c) = world.corps.get_mut(corp_id) {
        migrate_corp_v23(c, &rng_secret);
    }
    let has_slot_overrides = !slot_overrides.is_empty();
    let (src_bp, merged_slots, next_block) = {
        let corp = world
            .corps
            .get(corp_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到公司: {corp_id}")))?;
        let src = corp
            .blueprints
            .get(source_blueprint_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到源蓝图: {source_blueprint_id}")))?
            .clone();
        let mut slot_map: BTreeMap<String, String> = src
            .slots
            .iter()
            .map(|s| (s.slot_id.clone(), s.component_id.clone()))
            .collect();
        for ov in slot_overrides {
            slot_map.insert(ov.slot_id, ov.component_id);
        }
        let layout = hull_slot_layout(src.hull_class);
        let mut ordered = Vec::with_capacity(layout.len());
        for def in layout {
            if let Some(cid) = slot_map.get(&def.slot_id) {
                ordered.push(BlueprintSlotInstallV2 {
                    slot_id: def.slot_id,
                    component_id: cid.clone(),
                });
            }
        }
        (src.clone(), ordered, src.block_number.saturating_add(1))
    };

    let (specs, next_block_layout, next_block_eval) =
        if let (Some(ref bl), false) = (&src_bp.block_layout, has_slot_overrides) {
            let eval = crate::v2::ship_blocks::evaluate_macro_block_layout(
                world.corps.get(corp_id),
                bl,
            );
            if !eval.synthesized_specs.valid {
                return Err(CoreError::InvalidAction(format!(
                    "积木改型蓝图物理校验未通过：{}",
                    eval.synthesized_specs.validation_errors.join("；")
                )));
            }
            (eval.synthesized_specs.clone(), Some(bl.clone()), Some(eval))
        } else {
            let sp = evaluate_modular_blueprint_specs(
                world.corps.get(corp_id),
                src_bp.hull_class,
                &merged_slots,
                &src_bp.process_id,
            );
            if !sp.valid {
                return Err(CoreError::InvalidAction(format!(
                    "改型蓝图物理校验未通过：{}",
                    sp.validation_errors.join("；")
                )));
            }
            // Slot-level override diverges from prior macro-block layout; clear stale block cache
            (sp, None, None)
        };

    let bp_id = world.ids.alloc("bp");
    let now_day = world.clock.day;
    let corp = world.corps.get_mut(corp_id).unwrap();
    corp.tutorial.blueprint_saved = true;
    corp.blueprints.insert(
        bp_id.clone(),
        BlueprintV2 {
            id: bp_id.clone(),
            owner_corp: corp_id.to_string(),
            name: clean_name.chars().take(36).collect(),
            hull_class: src_bp.hull_class,
            thruster_tier: src_bp.thruster_tier,
            armor_tier: src_bp.armor_tier,
            weapon_tier: src_bp.weapon_tier,
            automation_tier: src_bp.automation_tier,
            process_id: src_bp.process_id.clone(),
            slots: merged_slots,
            parent_blueprint_id: Some(src_bp.id.clone()),
            block_number: next_block,
            prototype_tested: false,
            maturity_bp: 0,
            patent_id: None,
            specs,
            built_count: 0,
            created_day: now_day,
            // --- [lego-ship-architect] ---
            block_layout: next_block_layout,
            block_eval: next_block_eval,
        },
    );

    Ok(format!(
        "已基于「{}」派生 Block {next_block} 新蓝图「{clean_name}」({bp_id})",
        src_bp.name
    ))
}

/// Pure-Rust Authoritative JIT Ship Build Quote (`OrderIntent -> QuotePlan`, zero side effects!):
/// Computes exact live prices, workshop queue lead times, bottleneck workshop, Small-hull learning curve,
/// shared decreasing Polity subsidy budget, and deterministic `quote_hash` (B1/B3/B5)!
pub fn quote_ship_build_jit(
    world: &WorldV2,
    corp_id: &str,
    blueprint_id: &str,
    contract_id: Option<&str>,
    deployment_mode: Option<&str>,
    channel_pref: JitProcurementChannel,
) -> ShipBuildQuoteV2 {
    // --- [phase0-clock-ledger] ---
    let posted_stage0_advance = contract_id
        .and_then(|cid| world.contracts.procurements.get(cid))
        .filter(|pc| {
            pc.status == ProcurementStatus::Active
                && pc.settlement_mode == SettlementMode::RollingMilestone
        })
        .and_then(|pc| {
            let st0 = pc.milestone_schedule.as_ref()?.stages.first()?;
            if !st0.funded {
                return None;
            }
            let mat_avail = (st0.material_pass_through - st0.material_released)
                .max(Milli::ZERO)
                .min(world.ledger.balance(&contracts::mat_escrow_account(&pc.id)));
            let open_20 = Milli(((st0.service_fee.raw() as i128 * 2_000) / 10_000) as i64);
            let svc_avail = (open_20 - st0.service_released)
                .max(Milli::ZERO)
                .min(world.ledger.balance(&contracts::svc_escrow_account(&pc.id)));
            Some(mat_avail + svc_avail)
        })
        .unwrap_or(Milli::ZERO);
    quote_with_advance(
        world,
        corp_id,
        blueprint_id,
        contract_id,
        deployment_mode,
        channel_pref,
        posted_stage0_advance,
    )
}

// Bid feasibility may count the first prepaid hull. Execution always calls
// the public wrapper, so only real posted funds can pay the suppliers.
pub(super) fn quote_with_advance(
    world: &WorldV2, corp_id: &str, blueprint_id: &str, contract_id: Option<&str>,
    deployment_mode: Option<&str>, channel_pref: JitProcurementChannel, advance: Milli
) -> ShipBuildQuoteV2 {
    let empty_err = |msg: String| ShipBuildQuoteV2 {
        blueprint_id: blueprint_id.to_string(),
        blueprint_name: String::new(),
        hull_class: HullClass::Corvette,
        yard_scale: YardScale::Small,
        process_id: "proc_standard".into(),
        deployment_mode: deployment_mode.unwrap_or("export").into(),
        channel_mode: channel_pref,
        quote_hash: String::new(),
        valid: false,
        can_stage: false,
        batch_due: Milli::ZERO,
        errors: vec![msg],
        is_prototype_trial: false,
        series_index: 0,
        series_learning_bp: 10_000,
        effective_labor_hours: 0,
        workshop_wait_days: 0,
        assembly_days: 0,
        estimated_build_days: 0,
        bottleneck_workshop_id: None,
        process_match_bonus: false,
        component_lines: Vec::new(),
        material_lines: Vec::new(),
        components_oem_surcharge: Milli::ZERO,
        materials_total: Milli::ZERO,
        tariff_net_total: Milli::ZERO,
        concession_savings: Milli::ZERO,
        grand_total_cash_due: Milli::ZERO,
        corp_cash_available: Milli::ZERO,
        affordable: false,
        hq_blockaded: false,
    };

    let Some(corp) = world.corps.get(corp_id) else {
        return empty_err(format!("找不到公司: {corp_id}"));
    };
    let Some(bp) = corp.blueprints.get(blueprint_id) else {
        return empty_err(format!("找不到蓝图: {blueprint_id}"));
    };

    let scale = bp.hull_class.yard_scale();
    let mut errors = Vec::new();
    if contract_id.is_none()
        && !matches!(
            deployment_mode,
            Some("contract" | "house_deal" | "survey_ship" | "pitch_prototype" | "carrier_prepaid")
        )
        && corp.shipyard_jobs.iter().any(|j| j.contract_id.is_none() && j.house_deal_id.is_none()
            && j.blueprint_id == blueprint_id && !j.materials_due.is_empty()) {
        errors.push("该型舰已全款锁价，正在自动收货".into());
    }
    if contract_id.is_none()
        && !matches!(
            deployment_mode,
            Some(
                "contract"
                    | "corp_fleet"
                    | "survey_ship"
                    | "house_deal"
                    | "pitch_prototype"
                    | "carrier_prepaid"
            )
        )
        && super::buyers::unsold(world, corp_id, bp.hull_class)
    {
        errors.push("同级成舰尚未售出，请等待买家或选择有合同的批次".into());
    }
    if !bp.specs.valid {
        errors.extend(bp.specs.validation_errors.clone());
    }

    let berths = corp
        .assembly_yards
        .get(&scale)
        .map(|y| y.berths)
        .unwrap_or(0);
    let busy_on_scale = corp
        .shipyard_jobs
        .iter()
        .filter(|j| !j.is_in_layup_mooring() && j.yard_scale.unwrap_or(scale) == scale)
        .count() as u32;
    if berths == 0 {
        errors.push(format!(
            "尚未建成「{}」（无法承建 {:?} 级舰体，请先扩建对应级别总装厂）",
            scale.label_zh(),
            bp.hull_class
        ));
    } else if busy_on_scale >= berths
        && !(contract_id.is_none() && deployment_mode == Some("contract"))
    {
        errors.push(format!(
            "「{}」泊位已满 ({busy_on_scale}/{berths})",
            scale.label_zh()
        ));
    }

    let hq_blockaded = world
        .galaxy
        .systems
        .get(&corp.hq_system_id)
        .is_some_and(|s| s.blockaded_days > 0 || s.occupied_by.is_some());
    let wf_eff_bp = compute_corp_workforce_efficiency_bp(world, corp);

    // Precompute existing queued workshop backlog labor per workshop ID
    let mut backlog_by_shop: BTreeMap<String, u32> = BTreeMap::new();
    for task in &corp.workshop_tasks {
        let rem = task.total_labor.saturating_sub(task.completed_labor);
        *backlog_by_shop.entry(task.workshop_id.clone()).or_insert(0) += rem;
    }

    // Series learning index (Small hulls ONLY!)
    let queued_same_bp = corp
        .shipyard_jobs
        .iter()
        .filter(|j| j.blueprint_id == bp.id)
        .count() as u32;
    let series_index = bp.built_count.saturating_add(queued_same_bp);
    let is_prototype_trial = !bp.prototype_tested && series_index == 0;
    let (_mat_bp, series_learning_bp_i64, _rel_bonus) =
        blueprint_maturity_profile(bp.hull_class, bp.prototype_tested, bp.built_count);

    // Evaluate every mounted component against its dedicated 1:1 Component Workshop!
    let mut adjusted_bom = bp.specs.material_bom.clone();
    let mut component_lines = Vec::new();
    let mut total_oem_surcharge = Milli::ZERO;
    let mut total_labor_saved = 0u32;
    let mut process_match_hits = 0u32;
    let mut new_shop_labor: BTreeMap<String, u32> = BTreeMap::new();

    for (comp_id, &qty) in &bp.specs.part_bom {
        let Some(comp) = corp.science.components.get(comp_id) else {
            continue;
        };
        let cs = comp.measured_specs.as_ref().unwrap_or(&comp.predicted_specs);
        let shop_id = comp.category.workshop_id();
        let shop_opt = corp.workshops.get(shop_id);
        let mode = shop_opt
            .map(|w| w.line_mode)
            .unwrap_or(ProductionLineMode::FlexibleJobShop);
        let retool_active = shop_opt.is_some_and(|w| w.retool_days_left > 0);
        let locked_here = shop_opt.is_some_and(|w| w.assigned_component_ids.contains(comp_id));
        let proc_matches = shop_opt.is_some_and(|w| w.specialized_process == bp.process_id);
        if proc_matches {
            process_match_hits += 1;
        }

        // Reference base value of 1 component unit for OEM/setup surcharge calculation
        let mut comp_ref_val = Milli::ZERO;
        for (res, &q) in &cs.unit_bom {
            let p = vic3_economy::domestic_price(world, &corp.host_polity_id, res);
            comp_ref_val += vic3_economy::mul_milli(q, p);
        }
        let unit_ref = comp_ref_val.max(Milli::from_int(18));

        let (source_kind, surcharge_bp, labor_save_bp, mat_disc_bp, shop_labor_bp, uses_shop_queue) =
            if mode == ProductionLineMode::DedicatedFlowLine && locked_here && !retool_active {
                // True Dedicated Flow Line: 0% surcharge, -10% component material, -30% labor!
                ("inhouse_dedicated_line", 0i64, 3_000i64, 1_000i64, 7_000i64, true)
            } else if mode == ProductionLineMode::OemOutsource && comp.is_baseline_gen0 {
                // Outsource standard Gen-0 component: +26% OEM markup, ZERO local workshop queue wait!
                ("external_oem", 2_600i64, 0i64, 0i64, 0i64, false)
            } else if mode == ProductionLineMode::OemOutsource && !comp.is_baseline_gen0 {
                // Proprietary self-developed parts CANNOT be outsourced to external OEM -> artisan batch (+18%)!
                ("artisan_prototype_batch", 1_800i64, 0i64, 0i64, 11_000i64, true)
            } else {
                // FlexibleJobShop (or DedicatedFlowLine still in 15d retooling or unlocked SKU)
                ("inhouse_flexible_line", 800i64, 1_000i64, 0i64, 9_000i64, true)
            };

        // Small-hull series learning also trims non-raw surcharge up to -10%!
        let series_surcharge_mult_bp: i64 = if scale == YardScale::Small {
            10_000 - ((bp.built_count.min(10) as i64) * 100)
        } else {
            10_000
        };
        let unit_surcharge = unit_ref
            .mul_bp(surcharge_bp)
            .mul_bp(series_surcharge_mult_bp);
        let subtotal_surcharge = Milli(unit_surcharge.raw() * (qty as i64));
        total_oem_surcharge += subtotal_surcharge;

        let raw_comp_labor = (cs.unit_labor_hours as u64) * (qty as u64);
        let labor_saved = ((raw_comp_labor as i128 * labor_save_bp as i128) / 10_000) as u32;
        total_labor_saved = total_labor_saved.saturating_add(labor_saved);

        let shop_labor = if uses_shop_queue {
            let l = ((raw_comp_labor as i128 * shop_labor_bp as i128) / 10_000)
                .max(4)
                .min(u32::MAX as i128) as u32;
            let entry = new_shop_labor.entry(shop_id.to_string()).or_insert(0);
            *entry = entry.saturating_add(l);
            l
        } else {
            0
        };

        if mat_disc_bp > 0 {
            for (res, &u_q) in &cs.unit_bom {
                if let Some(entry) = adjusted_bom.get_mut(res) {
                    let disc = Milli(u_q.raw() * (qty as i64)).mul_bp_floor(mat_disc_bp);
                    *entry = (*entry - disc).max(Milli(500));
                }
            }
        }

        component_lines.push(ComponentQuoteLineV2 {
            component_id: comp_id.clone(),
            component_name: comp.name.clone(),
            category: comp.category,
            workshop_id: shop_id.to_string(),
            quantity: qty,
            source_kind: source_kind.to_string(),
            unit_surcharge,
            subtotal_surcharge,
            labor_saved_hours: labor_saved,
            workshop_labor_hours: shop_labor,
            queue_wait_days: 0, // filled below once shop totals known
        });
    }

    // Compute real workshop wait days & identify bottleneck workshop (B5)!
    let mut workshop_wait_days = 0u32;
    let mut bottleneck_workshop_id: Option<String> = None;
    let mut shop_wait_map: BTreeMap<String, u32> = BTreeMap::new();
    for (shop_id, add_labor) in &new_shop_labor {
        let existing_q = backlog_by_shop.get(shop_id).copied().unwrap_or(0);
        let daily = corp
            .workshops
            .get(shop_id)
            .map(|w| workshop_effective_daily_labor(corp, w, wf_eff_bp))
            .unwrap_or(14);
        let wait_d = ((existing_q as u64) + (*add_labor as u64)).div_ceil(daily.max(1) as u64) as u32;
        shop_wait_map.insert(shop_id.clone(), wait_d);
        if wait_d > workshop_wait_days {
            workshop_wait_days = wait_d;
            bottleneck_workshop_id = Some(shop_id.clone());
        }
    }
    for line in &mut component_lines {
        if line.workshop_labor_hours > 0 {
            line.queue_wait_days = shop_wait_map.get(&line.workshop_id).copied().unwrap_or(0);
        }
    }

    // JIT live material quote with shared decreasing Polity subsidy budget (B3)!
    let (material_lines, materials_total, tariff_net_total) = vic3_economy::jit_quote_materials_batch(
        world,
        corp_id,
        &adjusted_bom,
        channel_pref,
        contract_id,
    )
    .unwrap_or_default();

    let mut concession_savings = Milli::ZERO;
    for ml in &material_lines {
        if ml.channel == "blocked" {
            errors.push(format!("物资 {} 订货受阻：{}", ml.resource_id, ml.note));
        }
        if ml.concession_credit_qty.raw() > 0 {
            let ref_p = vic3_economy::domestic_price(world, &corp.host_polity_id, &ml.resource_id);
            concession_savings += vic3_economy::mul_milli(ml.concession_credit_qty, ref_p);
        }
    }

    // Assembly yard labor calculation
    let process_match_bonus = process_match_hits >= 2;
    let proc_bonus_bp: i64 = if process_match_bonus { 9_200 } else { 10_000 };
    let jig_bp: i64 = if corp.unlocked_tooling.contains("imp_quick_jig") {
        8_700
    } else {
        10_000
    };
    let doc_bp: i64 = if corp.doctrine == CorpDoctrine::DefensePrime && contract_id.is_some() {
        8_800
    } else {
        10_000
    };
    let time_scale_bp = world.rules_cfg.ship_build_time_scale_bp.clamp(500, 30_000) as i128;
    let scaled_bp_labor = round_div_i128((bp.specs.labor_hours as i128) * time_scale_bp, 10_000).max(40) as u32;
    let net_base_labor = scaled_bp_labor.saturating_sub(total_labor_saved.min(scaled_bp_labor / 4)).max(40);
    let effective_labor_hours = (round_div_i128(
        round_div_i128(
            (net_base_labor as i128) * (series_learning_bp_i64 as i128),
            10_000,
        ) * (proc_bonus_bp * jig_bp * doc_bp) as i128,
        1_000_000_000_000,
    ) as u32)
        .max(30);

    let yard_daily = yard_effective_daily_labor(corp, scale, wf_eff_bp);
    let assembly_days = effective_labor_hours.div_ceil(yard_daily.max(1)).max(3);
    let estimated_build_days = workshop_wait_days.saturating_add(assembly_days);

    let grand_total_cash_due = materials_total + total_oem_surcharge;
    let corp_cash_available = world.ledger.balance(&AccountId::Corp(corp_id.to_string()));
    let affordable = corp_cash_available.raw().saturating_add(advance.raw()) >= grand_total_cash_due.raw();
    if !affordable {
        errors.push(format!(
            "现金不足：实时总价 {} > 可用资金 {}",
            fmt_milli(grand_total_cash_due),
            fmt_milli(corp_cash_available)
        ));
    }

    // Deterministic binding `quote_hash` covering every material & schedule commitment (B1)!
    let mut sig = format!(
        "v23|{}|{}|{}|{:?}|{:?}|{}|{}|{}|{}|{}",
        corp_id,
        bp.id,
        bp.created_day,
        scale,
        channel_pref,
        contract_id.unwrap_or("-"),
        world.clock.day,
        workshop_wait_days,
        assembly_days,
        grand_total_cash_due.raw(),
    );
    for cl in &component_lines {
        sig.push_str(&format!(
            "|C:{}:{}:{}:{}",
            cl.component_id, cl.source_kind, cl.subtotal_surcharge.raw(), cl.workshop_labor_hours
        ));
    }
    for ml in &material_lines {
        sig.push_str(&format!(
            "|M:{}:{}:{}:{}:{}",
            ml.resource_id,
            ml.channel,
            ml.concession_credit_qty.raw(),
            ml.order_qty.raw(),
            ml.subtotal.raw()
        ));
    }
    let quote_hash = format!("q{:016x}", fnv1a64(sig.as_bytes()));

    let mut quote = ShipBuildQuoteV2 {
        blueprint_id: bp.id.clone(),
        can_stage: false,
        batch_due: Milli::ZERO,
        blueprint_name: bp.name.clone(),
        hull_class: bp.hull_class,
        yard_scale: scale,
        process_id: bp.process_id.clone(),
        deployment_mode: deployment_mode.unwrap_or("export").to_string(),
        channel_mode: channel_pref,
        quote_hash,
        valid: errors.is_empty(),
        errors,
        is_prototype_trial,
        series_index,
        series_learning_bp: series_learning_bp_i64 as u32,
        effective_labor_hours,
        workshop_wait_days,
        assembly_days,
        estimated_build_days,
        bottleneck_workshop_id,
        process_match_bonus,
        component_lines,
        material_lines,
        components_oem_surcharge: total_oem_surcharge,
        materials_total,
        tariff_net_total,
        concession_savings,
        grand_total_cash_due,
        corp_cash_available,
        affordable,
        hq_blockaded,
    };
    quote.can_stage = super::mobilization::can_stage(&quote)
        && quote.material_lines.iter().all(|l| l.order_qty <= Milli::ZERO || l.subtotal > Milli::ZERO);
    if quote.can_stage {
        if channel_pref == JitProcurementChannel::AutoCheapest {
            return quote_with_advance(world,corp_id,blueprint_id,contract_id,deployment_mode,
                JitProcurementChannel::DomesticOnly,advance);
        }
        quote.batch_due = quote.grand_total_cash_due;
    }
    quote
}

// Consume existing credits once. Outstanding quantities belong exclusively to this hull.
fn lock_inputs(w:&mut WorldV2,cid:&str,contract:Option<&str>,job:&str,q:&ShipBuildQuoteV2)
    -> Result<(Milli,Milli,BTreeMap<String,Milli>),CoreError> {
    let owner=OwnerId::Corp(cid.into());
    let loc=LocationId::System(w.corps[cid].hq_system_id.clone());
    let lien=contract.map(str::to_owned);
    let mut due=BTreeMap::new();
    let mut basis=Milli::ZERO;
    for l in &q.material_lines {
        let key=super::types::ItemKey::resource(&l.resource_id);
        let mut credit=l.concession_credit_qty;
        if credit>Milli::ZERO {
            if let Some(id)=&lien {
                let qty=credit.min(w.assets.stock(&owner,&loc,&key,Some(id)));
                basis+=w.assets.take_costed_stock(&owner,&loc,&key,Some(id),qty)?;
                credit-=qty;
            }
            basis+=w.assets.take_costed_stock(&owner,&loc,&key,None,credit)?;
        }
        if l.order_qty>Milli::ZERO {due.insert(l.resource_id.clone(),l.order_qty);}
    }
    w.ledger.transfer(AccountId::Corp(cid.into()),super::locked_supply::account(job),
        q.materials_total,format!("自动订料 · 全款锁价 {job}"),None)?;
    Ok((q.materials_total,basis,due))
}

/// - Atomically settles JIT materials + OEM/setup surcharge via `Ledger`;
/// - Spawns real FIFO `WorkshopOrderTaskV2` tasks into each in-house Component Workshop queue;
/// - Freezes immutable `ShipOriginV2` provenance on keel laying!
#[allow(clippy::too_many_arguments)]
pub fn start_ship_build_v2(
    world: &mut WorldV2,
    corp_id: &str,
    blueprint_id: &str,
    contract_id: Option<&str>,
    lot_id: Option<&str>,
    house_deal_id: Option<&str>,
    deployment_mode: Option<&str>,
    hull_custom_name: Option<&str>,
    procurement_channel: Option<JitProcurementChannel>,
    max_quote_total: Option<Milli>,
    expected_quote_hash: Option<&str>,
) -> Result<String, CoreError> {
    let rng_secret = world.rng_secret.clone();
    if let Some(c) = world.corps.get_mut(corp_id) {
        migrate_corp_v23(c, &rng_secret);
    }

    let channel_pref = procurement_channel.unwrap_or(JitProcurementChannel::AutoCheapest);
    let quote = quote_ship_build_jit(
        world,
        corp_id,
        blueprint_id,
        contract_id,
        deployment_mode,
        channel_pref,
    );

    // B1: Strict QuoteHash binding check BEFORE any state mutation!
    if let Some(exp_hash) = expected_quote_hash {
        if !exp_hash.trim().is_empty() && exp_hash.trim() != quote.quote_hash {
            return Err(CoreError::InvalidAction(format!(
                "QuoteStale：实时行情/关税/产线已变动（期望哈希 {}，最新哈希 {}，最新实付 {}），请重新核价确认",
                exp_hash.trim(),
                quote.quote_hash,
                fmt_milli(quote.grand_total_cash_due)
            )));
        }
    }
    if let Some(id) = contract_id {
        let queued = world.contracts.procurements.get(id).is_some_and(|pc| {
            pc.status == ProcurementStatus::Active
                && pc.seller_id == corp_id
                && pc.hull_class == quote.hull_class
                && pc.blueprint_id.as_deref().is_none_or(|bid| bid == blueprint_id)
                && pc.lots.iter().any(|lot| {
                    lot_id.is_none_or(|lid| lid == lot.lot_id)
                        && lot.status == DeliveryLotStatus::Queued
                        && lot.build_job_id.is_none()
                })
        });
        if !queued {
            return Err(CoreError::InvalidAction("合同或待生产批次不匹配".into()));
        }
    }
    if !quote.valid && !quote.can_stage {
        if super::mobilization::can_stage(&quote) {
            super::mobilization::request(world, corp_id, blueprint_id, &quote);
        }
        return Err(CoreError::InvalidAction(format!(
            "无法开造「{}」：{}",
            quote.blueprint_name,
            quote.errors.join("；")
        )));
    }
    if let Some(cap) = max_quote_total {
        if quote.grand_total_cash_due > cap {
            return Err(CoreError::InvalidAction(format!(
                "实时报价 {} 超出您设定的防滑点上限 {}，订单已取消（零扣款）",
                fmt_milli(quote.grand_total_cash_due),
                fmt_milli(cap)
            )));
        }
    }

    let (hq_sys, host_polity, bp) = {
        let corp = world
            .corps
            .get(corp_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到公司: {corp_id}")))?;
        let bp = corp
            .blueprints
            .get(blueprint_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到蓝图: {blueprint_id}")))?
            .clone();
        (corp.hq_system_id.clone(), corp.host_polity_id.clone(), bp)
    };

    // Build exact adjusted material demand map from the verified quote lines
    let mut adjusted_demands: BTreeMap<String, Milli> = BTreeMap::new();
    for ml in &quote.material_lines {
        adjusted_demands.insert(ml.resource_id.clone(), ml.required_qty);
    }

    let now_day = world.clock.day;
    let staging_deadline_day = {
        let base = now_day + 2 * crate::v2::types::DAYS_PER_MONTH_V2;
        if let Some(cid) = contract_id {
            if let Some(ctr) = world.contracts.procurements.get(cid) {
                if ctr.deadline_day > now_day {
                    let safe_stage = ctr
                        .deadline_day
                        .saturating_sub(u64::from(quote.estimated_build_days));
                    if ctr.deadline_day > base {
                        // Long-horizon contracts (e.g. Cruiser 180-220d) use real latest staging deadline
                        // `contract_deadline - build_days`, never prematurely cancelling at +60d while healthy.
                        safe_stage.max(base)
                    } else {
                        // Tight contracts preserve at least 1 month overdue priority window before staging cutoff.
                        safe_stage
                            .max(now_day + crate::v2::types::DAYS_PER_MONTH_V2 + 1)
                            .min(ctr.deadline_day)
                    }
                } else {
                    base
                }
            } else {
                base
            }
        } else {
            base
        }
    };

    let job_id = world.ids.alloc("sjob");
    // --- [phase0-clock-ledger] ---
    // If starting a RollingMilestone contract whose Stage 0 is funded in Escrow, release M_0 + 20% S_0
    // opening tranche before JIT material locking so real posted escrow funds pay Stage 0 inputs.
    let (contract_settlement_mode, mut initial_milestone_schedule) = if let Some(cid) = contract_id {
        if world
            .contracts
            .procurements
            .get(cid)
            .is_some_and(|pc| pc.settlement_mode == SettlementMode::RollingMilestone)
        {
            let _ = contracts::release_rolling_stage_payouts(world, cid, corp_id, 0, 0, 1, false)?;
            let sched = world
                .contracts
                .procurements
                .get(cid)
                .and_then(|pc| pc.milestone_schedule.clone());
            (SettlementMode::RollingMilestone, sched)
        } else {
            (SettlementMode::LegacyPrepaid, None)
        }
    } else {
        (SettlementMode::LegacyPrepaid, None)
    };
    let (mat_paid,stock_basis,materials_due) = if quote.can_stage {
        let res = lock_inputs(world,corp_id,contract_id,&job_id,&quote)?;
        super::locked_supply::create_purchase_orders_for_job(
            world,
            corp_id,
            &job_id,
            staging_deadline_day,
            &quote,
        );
        res
    } else {
        let (paid,_,_,basis)=vic3_economy::settle_jit(world,corp_id,&adjusted_demands,
            quote.channel_mode,contract_id,&format!("自动订料 {}",bp.name),vic3_economy::JitUse::Consume)?;
        (paid,basis,BTreeMap::new())
    };

    // 2. Settle OEM / flexible-line setup surcharge (`Corp -> Households`)
    if quote.components_oem_surcharge.raw() > 0 {
        world.ledger.transfer(
            AccountId::Corp(corp_id.to_string()),
            AccountId::Households(host_polity),
            quote.components_oem_surcharge,
            format!("组件车间/外包即时加工费 ({})", bp.name),
            None,
        )?;
    }

    super::mobilization::filled(world,corp_id,blueprint_id);
    let total_paid = mat_paid + quote.components_oem_surcharge;

    // Bind procurement lot if applicable
    let mut chosen_lot_id = lot_id.map(|s| s.to_string());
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

    // Freeze immutable `ShipOriginV2` provenance on keel laying (M1)!
    let frozen_origin = {
        let corp = world.corps.get(corp_id).unwrap();
        let mut installed_components = Vec::with_capacity(bp.slots.len());
        for sl in &bp.slots {
            if let Some(comp) = corp.science.components.get(&sl.component_id) {
                let cs = comp.measured_specs.as_ref().unwrap_or(&comp.predicted_specs);
                installed_components.push(InstalledComponentSnapV2 {
                    slot_id: sl.slot_id.clone(),
                    category: comp.category,
                    component_id: comp.id.clone(),
                    component_name: comp.name.clone(),
                    revision: comp.revision,
                    subtype: comp.subtype.clone(),
                    process_id: comp.process_id.clone(),
                    innovation_score_bp: cs.innovation_score_bp,
                });
            }
        }
        let scale_tag = match quote.yard_scale {
            YardScale::Small => "S",
            YardScale::Medium => "M",
            YardScale::Capital => "C",
        };
        ShipOriginV2 {
            hull_serial: format!(
                "{}-{}-{:02}",
                scale_tag,
                world.clock.year(),
                quote.series_index + 1
            ),
            block_label: format!("Block {}", bp.block_number.max(1)),
            keel_laid_day: now_day,
            commissioned_day: 0,
            yard_scale: quote.yard_scale,
            installed_components,
        }
    };

    // Spawn real finite-capacity FIFO `WorkshopOrderTaskV2` tasks for every in-house component!
    let mut new_tasks = Vec::new();
    for cl in &quote.component_lines {
        if cl.workshop_labor_hours > 0 {
            let tid = world.ids.alloc("wtask");
            new_tasks.push(WorkshopOrderTaskV2 {
                id: tid,
                ship_job_id: job_id.clone(),
                workshop_id: cl.workshop_id.clone(),
                component_id: cl.component_id.clone(),
                component_name: cl.component_name.clone(),
                quantity: cl.quantity,
                total_labor: cl.workshop_labor_hours,
                completed_labor: 0,
                dedicated_applied: cl.source_kind == "inhouse_dedicated_line",
            });
        }
    }

    let mode = if contract_id.is_some() {
        "contract".to_string()
    } else if house_deal_id.is_some() {
        if deployment_mode == Some("survey_ship") {
            "survey_ship".to_string()
        } else {
            "house_deal".to_string()
        }
    } else {
        match deployment_mode {
            Some("corp_fleet") => "corp_fleet".to_string(),
            _ => "export".to_string(),
        }
    };

    let clean_custom_name = hull_custom_name
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().take(40).collect::<String>());

    if let Some(c) = world.corps.get_mut(corp_id) {
        c.monthly_cogs_acc += total_paid;
        c.tutorial.order_or_build_done = true;
        c.workshop_tasks.extend(new_tasks);
        c.shipyard_jobs.push(ShipyardJobV2 {
            materials_prepaid: quote.material_lines.iter()
                .filter(|l| materials_due.contains_key(&l.resource_id))
                .map(|l| (l.resource_id.clone(), l.subtotal)).collect(),
            spot_replacement: false,
            materials_ordered: materials_due.clone(),
            materials_due,
            procurement_channel: channel_pref,
            staging_deadline_day,
            locked_unused_stock: BTreeMap::new(),
            failed_suppliers: BTreeMap::new(),
            id: job_id,
            blueprint_id: blueprint_id.to_string(),
            contract_id: contract_id.map(|s| s.to_string()),
            lot_id: chosen_lot_id,
            house_deal_id: house_deal_id.map(|s| s.to_string()),
            deployment_mode: mode.clone(),
            yard_scale: Some(quote.yard_scale),
            hull_custom_name: clean_custom_name,
            keel_laid_day: now_day,
            frozen_origin: Some(frozen_origin),
            is_prototype_trial: quote.is_prototype_trial,
            l2_parts_prestocked: quote
                .component_lines
                .iter()
                .filter(|l| l.source_kind == "inhouse_dedicated_line")
                .map(|l| l.quantity)
                .sum(),
            total_labor: quote.effective_labor_hours,
            completed_labor: 0,
            stage_index: 0,
            // Export, cancellation and forfeiture all use the full historic cost.
            bom_cost_paid: total_paid + stock_basis,
            system_id: hq_sys,
            // --- [phase0-clock-ledger] ---
            frozen_blueprint: Some(bp.clone()),
            settlement_mode: contract_settlement_mode,
            milestone_schedule: initial_milestone_schedule.take(),
            spec_revision: bp.specs.spec_revision.max(1),
            law_epoch: world.law_epoch,
        });
    }

    if quote.can_stage {
        return Ok(format!("「{}」已全款锁价 {}，自动收货，备齐后开工",bp.name,fmt_milli(total_paid)));
    }
    Ok(format!(
        "即时核价直订开造「{}」（{} · 实付 {} · 车间备件约 {}d + 总装约 {}d = 合计 {}d）",
        bp.name,
        quote.yard_scale.label_zh(),
        fmt_milli(total_paid),
        quote.workshop_wait_days,
        quote.assembly_days,
        quote.estimated_build_days
    ))
}

/// Cancel a private build. Salvage requires available domestic funds.
pub fn cancel_ship_build(
    world: &mut WorldV2,
    corp_id: &str,
    job_id: &str,
) -> Result<String, CoreError> {
    let job = {
        let corp = world
            .corps
            .get(corp_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到公司: {corp_id}")))?;
        corp.shipyard_jobs
            .iter()
            .find(|j| j.id == job_id)
            .cloned()
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到在建船坞任务: {job_id}")))?
    };

    if !job.materials_due.is_empty()
        && !job.spot_replacement
        && (super::locked_supply::job_has_active_locked_pos(world, job_id)
            || !world
                .ledger
                .material_orders
                .values()
                .any(|po| po.job_id == job_id))
    {
        return Err(CoreError::InvalidAction("订单已锁价，正在自动收货".into()));
    }
    if job.deployment_mode == "carrier_prepaid"
        || job.deployment_mode == "pitch_prototype"
        || job.contract_id.is_some()
        || job.house_deal_id.is_some()
    {
        return Err(CoreError::InvalidAction(
            "国家军购合同、原型机托管合同或已付款直单不可自行拆解取消".into(),
        ));
    }

    // Cancel any remaining linked material purchase orders & refund unspent prepaid funds
    // (in-transit batches remain tracked and land in Corp HQ stock for full physical conservation).
    let mut po_notes = Vec::new();
    let hq_loc = LocationId::System(job.system_id.clone());
    super::locked_supply::cancel_job_orders(
        world,
        corp_id,
        job_id,
        AccountId::Corp(corp_id.to_string()),
        OwnerId::Corp(corp_id.to_string()),
        hq_loc,
        "船厂工单取消",
        &mut po_notes,
    )?;

    // Refresh bom_cost_paid after any prepaid refund before calculating physical scrap salvage.
    let net_bom_paid = world
        .corps
        .get(corp_id)
        .and_then(|c| c.shipyard_jobs.iter().find(|j| j.id == job_id))
        .map(|j| j.bom_cost_paid.max(Milli::ZERO))
        .unwrap_or(job.bom_cost_paid);

    // Recover at most what the recycler can pay for the scrap.
    let recycler = AccountId::NpcEco("npc_shipyard_iron".into());
    let salvage_cash = net_bom_paid.mul_bp_floor(4_500).min(world.ledger.balance(&recycler));
    if salvage_cash.raw() > 0 {
        world.ledger.transfer(
            recycler,
            AccountId::Corp(corp_id.to_string()),
            salvage_cash,
            format!("在建舰体拆解废钢残值回收 ({job_id})"),
            None,
        )?;
    }

    if let Some(corp) = world.corps.get_mut(corp_id) {
        corp.monthly_revenue_acc += salvage_cash;
        corp.shipyard_jobs.retain(|j| j.id != job_id);
        corp.workshop_tasks.retain(|t| t.ship_job_id != job_id);
    }

    Ok(format!(
        "已拆解取消在建订单 `{job_id}`（回收废钢残值 {} 信用，严禁返还实物囤积）",
        fmt_milli(salvage_cash)
    ))
}

/// Accept a Noble House commercial or gray-market arms deal using real `YardScale` berth capacity + JIT ordering!
pub fn respond_house_deal_v2(
    world: &mut WorldV2,
    corp_id: &str,
    deal_id: &str,
    accept: bool,
    blueprint_id: Option<&str>,
) -> Result<String, CoreError> {
    let rng_secret = world.rng_secret.clone();
    if let Some(c) = world.corps.get_mut(corp_id) {
        migrate_corp_v23(c, &rng_secret);
    } else {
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

    let house_acc = AccountId::NobleHouse(deal.house_id.clone());
    let pay = deal.reward_trade;
    if pay <= Milli::ZERO || world.ledger.balance(&house_acc) < pay {
        return Err(CoreError::InvalidAction("贵族金库余额不足，无法一次付清订单".into()));
    }

    // Accepting an offer is a single transaction, including any synthesized
    // blueprint, the buyer's payment, the JIT purchase and the berth.
    let mut next = world.clone();
    accept_house_order(&mut next, corp_id, blueprint_id, &deal, house_acc, pay)?;
    next.governance.active_house_deals.remove(pos);
    *world = next;
    Ok(format!(
        "已签约贵族「{}」订单并入坞排产，实收全款 {}",
        deal.house_name,
        fmt_milli(pay)
    ))
}

fn accept_house_order(
    world: &mut WorldV2,
    corp_id: &str,
    blueprint_id: Option<&str>,
    deal: &HouseDealOffer,
    house_acc: AccountId,
    pay: Milli,
) -> Result<(), CoreError> {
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
                        parent_blueprint_id: None,
                        block_number: 1,
                        prototype_tested: true,
                        maturity_bp: 1_000,
                        patent_id: None,
                        specs,
                        built_count: 0,
                        created_day: world.clock.day,
                        // --- [lego-ship-architect] ---
                        block_layout: None,
                        block_eval: None,
                    },
                );
            }
            bid
        }
    };

    // Check the berth before charging the noble house.
    let scale = deal.hull_class.yard_scale();
    let (berths, busy) = world
        .corps
        .get(corp_id)
        .map(|c| {
            let b = c.assembly_yards.get(&scale).map(|y| y.berths).unwrap_or(0);
            let u = c
                .shipyard_jobs
                .iter()
                .filter(|j| !j.is_in_layup_mooring() && j.yard_scale.unwrap_or(scale) == scale)
                .count() as u32;
            (b, u)
        })
        .unwrap_or((0, 0));
    if busy >= berths {
        return Err(CoreError::InvalidAction(format!(
            "承接贵族造船单需占用「{}」泊位，当前已满 ({busy}/{berths})",
            scale.label_zh()
        )));
    }

    let escrow_key = format!(
        "hdeal|{}|{}|{}|{}",
        deal.id,
        deal.house_id,
        deal.planet_id,
        if deal.is_arms_contraband { "arms" } else { "civ" }
    );
    world.ledger.transfer(
        house_acc,
        AccountId::Corp(corp_id.to_string()),
        pay,
        format!("贵族 {} 造船订单 {} 全款", deal.house_name, deal.id),
        None,
    )?;
    start_ship_build_v2(
        world,
        corp_id,
        &chosen_bp_id,
        None,
        None,
        Some(&escrow_key),
        Some("house_deal"),
        None,
        Some(JitProcurementChannel::AutoCheapest),
        None,
        None,
    )?;
    let corp = world.corps.get_mut(corp_id).unwrap();
    corp.monthly_revenue_acc += pay;
    if deal.is_arms_contraband && !world.charter.arms_export {
        corp.smuggling_heat_bp = (corp.smuggling_heat_bp + 2_200).min(10_000);
    }
    Ok(())
}

/// Old saves paid a deposit and already debited the house for the balance.
/// Release only cash actually held for a matching live job. No second debit.
pub(super) fn settle_legacy_house_orders(world: &mut WorldV2) -> Result<(), CoreError> {
    for (cid, corp) in &mut world.corps {
        for job in &corp.shipyard_jobs {
            let Some(key) = job.house_deal_id.as_ref().filter(|k| k.starts_with("hdeal|")) else {
                continue;
            };
            let escrow = AccountId::Escrow {
                contract_id: key.clone(),
                sub: EscrowSubAccount::Retention,
            };
            if !world.ledger.balances.contains_key(&escrow) {
                continue;
            }
            let amount = world.ledger.balance(&escrow);
            if amount > Milli::ZERO {
                world.ledger.transfer(
                    escrow.clone(), AccountId::Corp(cid.clone()), amount,
                    format!("贵族旧订单 {key} 结清已托管余额"), None,
                )?;
                corp.monthly_revenue_acc += amount;
            }
            world.ledger.close_account(&escrow)?;
        }
    }
    Ok(())
}

/// Enforce 30-day overdue state contract default liquidation (B4: NEVER convert state-funded WIP hull to private export!).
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
                && !(pc.settlement_mode == SettlementMode::RollingMilestone
                    && pc
                        .milestone_schedule
                        .as_ref()
                        .is_some_and(|s| s.funding_hold || s.in_layup_mooring))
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

        // B4: Forfeit state-funded WIP hulls & remove their workshop tasks (ZERO private export conversion!).
        let mut dropped_jobs: Vec<String> = Vec::new();
        let mut forfeited_wip_salvage = Milli::ZERO;
        if let Some(corp) = world.corps.get_mut(&pc.seller_id) {
            let mut drop_job_ids = BTreeSet::new();
            corp.shipyard_jobs.retain(|j| {
                if j.contract_id.as_deref() == Some(cid.as_str()) {
                    if j.materials_due.is_empty(){
                        forfeited_wip_salvage += j.bom_cost_paid.mul_bp_floor(4_000);
                    }
                    drop_job_ids.insert(j.id.clone());
                    dropped_jobs.push(j.id.clone());
                    false
                } else {
                    true
                }
            });
            corp.workshop_tasks
                .retain(|t| !drop_job_ids.contains(&t.ship_job_id));
        }
        let fallback_owner = OwnerId::Polity(pc.buyer_polity.clone());
        let fallback_loc = LocationId::Depot(
            world
                .polities
                .get(&pc.buyer_polity)
                .map(|p| p.capital_system_id.clone())
                .unwrap_or_default(),
        );
        for jid in dropped_jobs {
            super::locked_supply::cancel_job_orders(
                world,
                &pc.seller_id,
                &jid,
                pol_acc.clone(),
                fallback_owner.clone(),
                fallback_loc.clone(),
                "军购合同违约取消",
                &mut notes,
            )?;
        }
        let recycler = AccountId::NpcEco("npc_shipyard_iron".into());
        forfeited_wip_salvage = forfeited_wip_salvage.min(world.ledger.balance(&recycler));
        if forfeited_wip_salvage.raw() > 0 {
            world.ledger.transfer(
                recycler,
                pol_acc,
                forfeited_wip_salvage,
                format!("军购 {cid} 违约在建船体收归拆解赔付国库"),
                None,
            )?;
        }

        notes.push(format!(
            "军购合同 {cid} 逾期超过 30 天触发违约清算 (Defaulted)：退回国库托管款 {}，在建船体罚没折抵国库 {}，移交留置物料 {} 批",
            fmt_milli(refunded),
            fmt_milli(forfeited_wip_salvage),
            moved_liens
        ));
    }

    Ok(notes)
}

/// Pure-Rust daily tick for the 7 Component Workshops (real FIFO order tasks + retooling cooldown)
/// and 3 Size-Scaled Final Assembly Yards (Stage 0 Workshop -> Stage 1..3 Scaled Berth Assembly -> Launch)!
pub fn step_corp_industry_day(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {

    let mut notes = Vec::new();
    let now_day = world.clock.day;
    let rng_secret = world.rng_secret.clone();
    let corp_ids: Vec<String> = world.corps.keys().cloned().collect();

    for cid in corp_ids {
        if let Some(corp) = world.corps.get_mut(&cid) {
            migrate_corp_v23(corp, &rng_secret);
        }
        yard_orders::stage(world, &cid, &mut notes)?;
        let wf_eff_bp = world
            .corps
            .get(&cid)
            .map(|c| compute_corp_workforce_efficiency_bp(world, c))
            .unwrap_or(10_000);

        // 1. Tick 7 Component Workshops: decrement retool cooldowns & advance real finite-capacity FIFO queues!
        let mut progress_milestones: Vec<(String, String)> = Vec::new();
        let mut completed_builds: Vec<(ShipyardJobV2, BlueprintV2, String, bool)> = Vec::new();

        let (pending, blocked_job_ids, host_polity, old_jobs) =
            if let Some(corp) = world.corps.get_mut(&cid) {
                corp.last_workforce_eff_bp = wf_eff_bp;

                let mut shop_daily_budget: BTreeMap<String, u32> = BTreeMap::new();
                for w in corp.workshops.values_mut() {
                    if w.retool_days_left > 0 {
                        w.retool_days_left -= 1;
                    }
                }
                for (wid, w) in &corp.workshops {
                    let cap = workshop_effective_daily_labor(corp, w, wf_eff_bp);
                    shop_daily_budget.insert(wid.clone(), cap);
                }

                // Deterministic FIFO work across all 7 workshops independently in parallel
                let mut still_pending_tasks = Vec::with_capacity(corp.workshop_tasks.len());
                let pending: BTreeSet<_> = corp
                    .shipyard_jobs
                    .iter()
                    .filter(|j| !j.materials_due.is_empty() || j.is_in_layup_mooring())
                    .map(|j| j.id.clone())
                    .collect();
                let mut old_tasks = std::mem::take(&mut corp.workshop_tasks);
                for mut task in old_tasks.drain(..) {
                    if pending.contains(&task.ship_job_id) {
                        still_pending_tasks.push(task);
                        continue;
                    }
                    if let Some(rem_budget) = shop_daily_budget.get_mut(&task.workshop_id) {
                        if *rem_budget > 0 {
                            let need = task.total_labor.saturating_sub(task.completed_labor);
                            let work = need.min(*rem_budget);
                            task.completed_labor = task.completed_labor.saturating_add(work);
                            *rem_budget -= work;
                        }
                    }
                    if task.completed_labor >= task.total_labor {
                        if let Some(comp) = corp.science.components.get_mut(&task.component_id) {
                            comp.built_units = comp.built_units.saturating_add(task.quantity);
                        }
                    } else {
                        still_pending_tasks.push(task);
                    }
                }
                corp.workshop_tasks = still_pending_tasks;

                let blocked_job_ids: BTreeSet<String> = corp
                    .workshop_tasks
                    .iter()
                    .map(|t| t.ship_job_id.clone())
                    .collect();
                let host_polity = corp.host_polity_id.clone();
                let old_jobs = std::mem::take(&mut corp.shipyard_jobs);
                (pending, blocked_job_ids, host_polity, old_jobs)
            } else {
                continue;
            };

        // 2. Advance Final Assembly Yard Berths (ONLY for jobs whose component workshops have finished!)
        let mut remaining = Vec::new();
        for mut job in old_jobs {
            // --- [phase0-clock-ledger] ---
            // Orbital LayupMooring jobs occupy ZERO drydock slipways, pause labor, and accrue funding_hold_days.
            if job.is_in_layup_mooring() {
                if let Some(ref mut sched) = job.milestone_schedule {
                    if sched.funding_hold {
                        sched.funding_hold_days = sched.funding_hold_days.saturating_add(1);
                    }
                }
                if let Some(ref ctr_id) = job.contract_id {
                    if let Some(pc) = world.contracts.procurements.get_mut(ctr_id) {
                        pc.milestone_schedule = job.milestone_schedule.clone();
                        if job.milestone_schedule.as_ref().is_some_and(|s| s.funding_hold) {
                            pc.deadline_day = pc.deadline_day.saturating_add(1);
                        }
                    }
                }
                remaining.push(job);
                continue;
            }

            if pending.contains(&job.id) || blocked_job_ids.contains(&job.id) {
                // Stage 0: waiting on 7 Component Workshops to finish sub-assemblies
                job.stage_index = 0;
                remaining.push(job);
                continue;
            }

            let (_scale, daily_rate) = {
                let corp_ref = &world.corps[&cid];
                let sc = job
                    .yard_scale
                    .or_else(|| job.frozen_blueprint.as_ref().map(|b| b.hull_class.yard_scale()))
                    .unwrap_or_else(|| {
                        corp_ref
                            .blueprints
                            .get(&job.blueprint_id)
                            .map(|b| b.hull_class.yard_scale())
                            .unwrap_or(YardScale::Small)
                    });
                (sc, yard_effective_daily_labor(corp_ref, sc, wf_eff_bp))
            };

            // RollingMilestone ($M_k / S_k$) stage escrow funding, incremental S_k release & FundingHold!
            if job.settlement_mode == SettlementMode::RollingMilestone {
                if let Some(ctr_id) = job.contract_id.clone() {
                    // Sync schedule from authoritative contract if missing on job
                    if job.milestone_schedule.is_none() {
                        job.milestone_schedule = world
                            .contracts
                            .procurements
                            .get(&ctr_id)
                            .and_then(|pc| pc.milestone_schedule.clone());
                    }
                    let stage_count = job
                        .milestone_schedule
                        .as_ref()
                        .map(|s| s.stages.len())
                        .unwrap_or(0);
                    if stage_count > 0 {
                        let cur_idx = job
                            .milestone_schedule
                            .as_ref()
                            .map(|s| (s.current_stage as usize).min(stage_count - 1))
                            .unwrap_or(0);
                        let (was_hold, is_funded) = job
                            .milestone_schedule
                            .as_ref()
                            .map(|s| (s.funding_hold, s.stages[cur_idx].funded))
                            .unwrap_or((false, false));

                        if !is_funded || was_hold {
                            let funded_now =
                                contracts::try_fund_rolling_stage(world, &ctr_id, cur_idx)?;
                            if !funded_now {
                                let mut hold_days = 1u32;
                                if let Some(ref mut sched) = job.milestone_schedule {
                                    if !sched.funding_hold {
                                        sched.funding_hold = true;
                                        notes.push(format!(
                                            "【资金断供】军购合同 {ctr_id} 第 {} 阶段托管注资不足，在建船体 `{}` 停工待资 (FundingHold)",
                                            cur_idx + 1,
                                            job.id
                                        ));
                                    }
                                    sched.funding_hold_days =
                                        sched.funding_hold_days.saturating_add(1);
                                    hold_days = sched.funding_hold_days;
                                }
                                if let Some(pc) = world.contracts.procurements.get_mut(&ctr_id) {
                                    pc.milestone_schedule = job.milestone_schedule.clone();
                                    pc.deadline_day = pc.deadline_day.saturating_add(1);
                                }
                                if hold_days == 90 {
                                    notes.push(format!(
                                        "[CORP_ONLY] 合同 {ctr_id} 在建船体 `{}` 断供已满 90 天，现可拖入轨道封存锚地 (LayupMooring) 释放主干船台",
                                        job.id
                                    ));
                                }
                                remaining.push(job);
                                continue;
                            } else {
                                // Funded! Sync back & release opening M_k + 20% S_k before today's labor.
                                let (s_start, s_end) =
                                    rolling_stage_labor_bounds(job.total_labor, stage_count, cur_idx);
                                let l_k = (s_end.saturating_sub(s_start)).max(1) as u128;
                                contracts::release_rolling_stage_payouts(
                                    world, &ctr_id, &cid, cur_idx, 0, l_k, false,
                                )?;
                                job.milestone_schedule = world
                                    .contracts
                                    .procurements
                                    .get(&ctr_id)
                                    .and_then(|pc| pc.milestone_schedule.clone());
                            }
                        }

                        // Advance labor strictly within current stage `[s_start, s_end]` so we never cross
                        // into Stage `cur_idx + 1` without gating on Stage `cur_idx + 1` funding!
                        let (s_start, s_end) =
                            rolling_stage_labor_bounds(job.total_labor, stage_count, cur_idx);
                        job.completed_labor = job
                            .completed_labor
                            .saturating_add(daily_rate)
                            .min(s_end)
                            .min(job.total_labor);
                        let w_k = job.completed_labor.saturating_sub(s_start) as u128;
                        let l_k = s_end.saturating_sub(s_start).max(1) as u128;
                        let stage_done = job.completed_labor >= s_end;
                        contracts::release_rolling_stage_payouts(
                            world, &ctr_id, &cid, cur_idx, w_k, l_k, stage_done,
                        )?;

                        let new_pct =
                            ((job.completed_labor as u128) * 100) / (job.total_labor.max(1) as u128);
                        job.stage_index = match new_pct {
                            0..=39 => 1,
                            40..=79 => 2,
                            _ => 3,
                        };

                        if stage_done && cur_idx + 1 < stage_count {
                            let next_idx = cur_idx + 1;
                            if let Some(pc) = world.contracts.procurements.get_mut(&ctr_id) {
                                if let Some(ref mut sched) = pc.milestone_schedule {
                                    sched.current_stage = next_idx as u8;
                                }
                            }
                            let next_funded =
                                contracts::try_fund_rolling_stage(world, &ctr_id, next_idx)?;
                            if next_funded {
                                let (ns_start, ns_end) = rolling_stage_labor_bounds(
                                    job.total_labor,
                                    stage_count,
                                    next_idx,
                                );
                                let nl_k = ns_end.saturating_sub(ns_start).max(1) as u128;
                                contracts::release_rolling_stage_payouts(
                                    world, &ctr_id, &cid, next_idx, 0, nl_k, false,
                                )?;
                            } else {
                                if let Some(pc) = world.contracts.procurements.get_mut(&ctr_id) {
                                    if let Some(ref mut sched) = pc.milestone_schedule {
                                        sched.funding_hold = true;
                                        sched.funding_hold_days = 0;
                                    }
                                }
                                notes.push(format!(
                                    "【资金断供】军购合同 {ctr_id} 进入第 {} 阶段时买方托管注资不足，船体 `{}` 转入停工待资 (FundingHold)",
                                    next_idx + 1,
                                    job.id
                                ));
                            }
                        }

                        job.milestone_schedule = world
                            .contracts
                            .procurements
                            .get(&ctr_id)
                            .and_then(|pc| pc.milestone_schedule.clone());
                    }
                }
            } else {
                // Legacy / private build progress using overflow-free u128 percentage math!
                let prev_pct =
                    ((job.completed_labor as u128) * 100) / (job.total_labor.max(1) as u128);
                job.completed_labor = job
                    .completed_labor
                    .saturating_add(daily_rate)
                    .min(job.total_labor);
                let new_pct =
                    ((job.completed_labor as u128) * 100) / (job.total_labor.max(1) as u128);
                job.stage_index = match new_pct {
                    0..=39 => 1,
                    40..=79 => 2,
                    _ => 3,
                };
                if prev_pct < 50 && new_pct >= 50 {
                    if let (Some(ctr_id), Some(lid)) = (&job.contract_id, &job.lot_id) {
                        progress_milestones.push((ctr_id.clone(), lid.clone()));
                    }
                }
            }

            if job.completed_labor >= job.total_labor {
                let mut was_first_proto = false;
                let bp_opt = if let Some(corp) = world.corps.get_mut(&cid) {
                    let mut series_built_count = 1u32;
                    let mut series_proto_tested = true;
                    if let Some(live_bp) = corp.blueprints.get_mut(&job.blueprint_id) {
                        if !live_bp.prototype_tested {
                            live_bp.prototype_tested = true;
                            was_first_proto = true;
                        }
                        live_bp.built_count = live_bp.built_count.saturating_add(1);
                        let (mat_bp, _, _) = blueprint_maturity_profile(
                            live_bp.hull_class,
                            live_bp.prototype_tested,
                            live_bp.built_count,
                        );
                        live_bp.maturity_bp = mat_bp;
                        series_built_count = live_bp.built_count;
                        series_proto_tested = live_bp.prototype_tested;
                    } else if job.is_prototype_trial {
                        was_first_proto = true;
                    }

                    // Prefer immutable `job.frozen_blueprint` captured at keel-laying so later edits to
                    // `corp.blueprints[&job.blueprint_id]` NEVER mutate an in-build hull!
                    let base_bp = job
                        .frozen_blueprint
                        .clone()
                        .or_else(|| corp.blueprints.get(&job.blueprint_id).cloned());
                    if let Some(mut snap) = base_bp {
                        snap.built_count = series_built_count;
                        snap.prototype_tested = series_proto_tested;
                        let (mat_bp, _, rel_bonus) = blueprint_maturity_profile(
                            snap.hull_class,
                            snap.prototype_tested,
                            snap.built_count,
                        );
                        snap.maturity_bp = mat_bp;
                        snap.specs.reliability_bp =
                            (snap.specs.reliability_bp + rel_bonus).min(9_950);
                        Some(snap)
                    } else {
                        None
                    }
                } else {
                    None
                };
                if let Some(bp_snap) = bp_opt {
                    completed_builds.push((job, bp_snap, host_polity.clone(), was_first_proto));
                }
            } else {
                remaining.push(job);
            }
        }
        if let Some(corp) = world.corps.get_mut(&cid) {
            corp.shipyard_jobs = remaining;
        }

        for (ctr_id, lid) in progress_milestones {
            contracts::release_lot_progress(world, &ctr_id, &lid)?;
        }

        for (mut job, bp, host_polity, was_proto) in completed_builds {
            let was_proto = if was_proto {
                crate::v2::corp_science::record_whole_ship_sea_trial_feedback_world(world, &cid, &bp) > 0
            } else {
                false
            };
            let ship_id = world.ids.alloc("shp");
            let cap_sys = world
                .polities
                .get(&host_polity)
                .map(|p| p.capital_system_id.clone())
                .unwrap_or_else(|| job.system_id.clone());

            if let Some(ref mut orig) = job.frozen_origin {
                orig.commissioned_day = now_day;
            }
            let ship_name = job.hull_custom_name.clone().unwrap_or_else(|| {
                if bp.hull_class.yard_scale() == YardScale::Small {
                    format!("{} #{:02}", bp.name, bp.built_count)
                } else {
                    format!(
                        "{} (Block {} · {}年型)",
                        bp.name,
                        bp.block_number.max(1),
                        world.clock.year()
                    )
                }
            });

            world.assets.register_ship(ShipInstance {
                id: ship_id.clone(),
                name: ship_name.clone(),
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
                origin: job.frozen_origin.clone(),
            })?;
            if let Some(layout) = bp.block_layout.clone() {
                let deck_l = world
                    .assets
                    .blueprint_deck_layouts
                    .get(&bp.id)
                    .cloned()
                    .unwrap_or_else(|| crate::v2::ship::deck_layout_from_legacy(&layout));
                let rt = crate::v2::ship::init_ship_deck_runtime_state(deck_l, 45_000, &[]);
                world.assets.ship_deck_states.insert(ship_id.clone(), rt);
                world.assets.ship_block_layouts.insert(ship_id.clone(), layout);
            }
            if let Some(eval) = bp.block_eval.clone() {
                world.assets.ship_block_evals.insert(ship_id.clone(), eval);
            }
            crate::v2::corp_logistics::register_or_refresh_ship_maintenance_ledger(
                world, &ship_id, &cid,
            );
            crate::v2::patent_ecosystem::settle_corp_job_vendor_royalties(world, &cid, &job.id)?;

            if was_proto {
                notes.push(format!(
                    "首舰试航验证完成！「{ship_name}」实测公开工况数据已反哺对应物理定律拟合"
                ));
            }

            if let (Some(ctr_id), Some(lid)) = (job.contract_id, job.lot_id) {
                let buyer = world.contracts.procurements.get(&ctr_id)
                    .ok_or_else(|| CoreError::InvalidAction(format!("找不到军购合同: {ctr_id}")))?
                    .buyer_polity.clone();
                contracts::complete_lot_delivery(world, &ctr_id, &lid, ship_id.clone())?;
                if let Some(pol) = world.polities.get_mut(&buyer) {
                    if let Some(s) = world.assets.ships.get_mut(&ship_id) {
                        s.location = LocationId::System(pol.capital_system_id.clone());
                    }
                    if let Some(flt) = pol.fleets.values_mut().find(|f| f.owner_house.is_none()) {
                        flt.ship_ids.push(ship_id.clone());
                        if let Some(s) = world.assets.ships.get_mut(&ship_id) {
                            s.fleet_id = Some(flt.id.clone());
                        }
                    }
                }
                notes.push(format!(
                    "军购舰「{ship_name}」交付入列，订单已付清，待领主配员"
                ));
            } else if let Some(escrow_key) = job.house_deal_id {
                if escrow_key.starts_with("sdeal|") {
                    let note = crate::v2::survey::complete_survey_ship_delivery(
                        world,
                        &cid,
                        &escrow_key,
                        &ship_name,
                        &bp,
                        &ship_id,
                    )?;
                    notes.push(note);
                // --- [phase2-voyager-nomads] ---
                } else if escrow_key.starts_with("vdeal|") {
                    let note = crate::v2::voyagers::complete_voyager_or_nomad_ship_delivery(
                        world,
                        &cid,
                        &escrow_key,
                        &ship_name,
                        &bp,
                        &ship_id,
                    )?;
                    notes.push(note);
                } else {
                    let parts: Vec<&str> = escrow_key.split('|').collect();
                    let house_id = parts.get(2).copied().unwrap_or("");
                    let planet_id = parts.get(3).copied().unwrap_or("");
                    let is_arms = parts.get(4).copied() == Some("arms");

                    if let Some(c) = world.corps.get_mut(&cid) {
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
                        crate::v2::ship_cohorts::disembark_all_cohorts_to_origin_pools(
                            world, &ship_id,
                        )?;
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
                            "总装厂交付贵族私军舰「{ship_name}」予 {house_name}，订单已付清"
                        ));
                    } else {
                        let _ = crate::v2::ship_cohorts::disembark_all_cohorts_to_origin_pools(
                            world, &ship_id,
                        );
                        world.assets.ships.remove(&ship_id);
                        world.assets.ship_cohorts.remove(&ship_id);
                        world.assets.ship_maintenance.remove(&ship_id);
                        if let Some(pl) = world.galaxy.planets.get_mut(planet_id) {
                            pl.infra_score_bp = (pl.infra_score_bp + 550).min(22_000);
                        }
                        notes.push(format!(
                            "贵族民用基建船「{ship_name}」已交付，封地基建提升"
                        ));
                    }
                }
            } else if job.deployment_mode == "carrier_prepaid" {
                let home = world.corps[&cid].host_polity_id.clone();
                let carrier = &mut world.ledger.mobilization.get_mut(&home).unwrap().carrier;
                if carrier.prepaid_job.as_ref() != Some(&job.id) {
                    return Err(CoreError::InvalidAction("货船与预付订单不匹配".into()));
                }
                carrier.prepaid_job = None;
                carrier.purchased += 1;
                carrier.from_player += 1;
                crate::v2::ship_cohorts::disembark_all_cohorts_to_origin_pools(world, &ship_id)?;
                world.assets.transfer_ship_owner(&ship_id, super::haulers::owner(&home))?;
                let sh = world.assets.ships.get_mut(&ship_id).unwrap();
                sh.location = LocationId::System(world.polities[&home].capital_system_id.clone());
                sh.crew_assigned = sh.specs.crew_nominal;
                world.corps.get_mut(&cid).unwrap().total_deliveries += 1;
                notes.push(format!("预付货船「{ship_name}」已交付航运公司"));
            } else if job.deployment_mode == "corp_fleet"
                && matches!(
                    bp.hull_class,
                    HullClass::Freighter | HullClass::Mining | HullClass::Colony
                )
            {
                crate::v2::ship_cohorts::disembark_all_cohorts_to_origin_pools(world, &ship_id)?;
                if let Some(sh) = world.assets.ships.get_mut(&ship_id) {
                    sh.crew_assigned = sh.specs.crew_nominal;
                }
                if let Some(c) = world.corps.get_mut(&cid) {
                    c.total_deliveries += 1;
                }
                notes.push(format!(
                    "企业自营舰「{ship_name}」({:?}) 竣工入列公司船队！",
                    bp.hull_class
                ));
            } else {
                let price = super::buyers::ask(world, &cid, &bp.specs);
                world.ledger.offers.insert(ship_id.clone(), price);
                notes.push(format!("「{ship_name}」完工挂牌，待买家验收，报价 {}", fmt_milli(price)));
            }
        }
    }

    if now_day % super::types::DAYS_PER_MONTH_V2 == 0 || !notes.is_empty() {
        super::buyers::clear(world, &mut notes)?;
    }
    notes.extend(enforce_overdue_contract_defaults_day(world)?);
    Ok(notes)
}

// --- [phase0-clock-ledger] ---
#[inline]
pub fn rolling_stage_labor_bounds(total_labor: u32, stage_count: usize, stage_idx: usize) -> (u32, u32) {
    let k = stage_count.max(1) as u128;
    let t = total_labor as u128;
    let idx = stage_idx.min(stage_count.saturating_sub(1)) as u128;
    let start = ((t * idx) / k) as u32;
    let end = if (idx + 1) >= k {
        total_labor
    } else {
        ((t * (idx + 1)) / k) as u32
    };
    (start, end)
}

/// Tow a `FundingHold` (`>= 90` days) `RollingMilestone` hull into orbital `LayupMooring`
/// (immediately freeing its drydock slipway for new builds), or tow it back onto an open slipway
/// once the buyer funds the next milestone stage.
pub fn move_build_job_to_layup_mooring(
    world: &mut WorldV2,
    corp_id: &str,
    job_id: &str,
    resume_to_slipway: bool,
) -> Result<String, CoreError> {
    let rng_secret = world.rng_secret.clone();
    if let Some(c) = world.corps.get_mut(corp_id) {
        migrate_corp_v23(c, &rng_secret);
    }

    let (job_idx, job_snap, scale, berths, busy_active) = {
        let corp = world
            .corps
            .get(corp_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到公司: {corp_id}")))?;
        let (idx, job) = corp
            .shipyard_jobs
            .iter()
            .enumerate()
            .find(|(_, j)| j.id == job_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到在建船坞任务: {job_id}")))?;
        if job.settlement_mode != SettlementMode::RollingMilestone {
            return Err(CoreError::InvalidAction(
                "仅分阶段滚动托管 (RollingMilestone) 在建舰支持轨道封存锚地调度".into(),
            ));
        }
        let sc = job
            .yard_scale
            .or_else(|| job.frozen_blueprint.as_ref().map(|b| b.hull_class.yard_scale()))
            .unwrap_or_else(|| {
                corp.blueprints
                    .get(&job.blueprint_id)
                    .map(|b| b.hull_class.yard_scale())
                    .unwrap_or(YardScale::Small)
            });
        let b = corp.assembly_yards.get(&sc).map(|y| y.berths).unwrap_or(0);
        let busy = corp
            .shipyard_jobs
            .iter()
            .filter(|j| !j.is_in_layup_mooring() && j.yard_scale.unwrap_or(sc) == sc)
            .count() as u32;
        (idx, job.clone(), sc, b, busy)
    };

    let sched = job_snap
        .milestone_schedule
        .clone()
        .ok_or_else(|| CoreError::InvalidAction("该工单缺少分阶段托管进度表".into()))?;

    if !resume_to_slipway {
        if sched.in_layup_mooring {
            return Err(CoreError::InvalidAction(
                "该在建船体已处于轨道封存锚地 (LayupMooring)".into(),
            ));
        }
        if !sched.funding_hold || sched.funding_hold_days < 90 {
            return Err(CoreError::InvalidAction(format!(
                "买方断供停工满 90 天方可拖入轨道封存锚地（当前断供 {} 天）",
                sched.funding_hold_days
            )));
        }

        if let Some(corp) = world.corps.get_mut(corp_id) {
            if let Some(ref mut s) = corp.shipyard_jobs[job_idx].milestone_schedule {
                s.in_layup_mooring = true;
            }
        }
        if let Some(ref ctr_id) = job_snap.contract_id {
            if let Some(pc) = world.contracts.procurements.get_mut(ctr_id) {
                if let Some(ref mut s) = pc.milestone_schedule {
                    s.in_layup_mooring = true;
                }
            }
        }

        Ok(format!(
            "已将断供船体 `{job_id}` 拖入轨道封存锚地（已释放「{}」主干泊位，满 1080 天可依法收归船厂）",
            scale.label_zh()
        ))
    } else {
        if !sched.in_layup_mooring {
            return Err(CoreError::InvalidAction(
                "该船体当前不在轨道封存锚地，无需拖回船台".into(),
            ));
        }
        if berths == 0 || busy_active >= berths {
            return Err(CoreError::InvalidAction(format!(
                "「{}」主干泊位当前已满 ({busy_active}/{berths})，请待空闲泊位后再拖回船台",
                scale.label_zh()
            )));
        }

        let stage_count = sched.stages.len().max(1);
        let cur_idx = (sched.current_stage as usize).min(stage_count - 1);
        let mut updated_sched = sched;

        if let Some(ref ctr_id) = job_snap.contract_id {
            if !updated_sched.stages[cur_idx].funded {
                let funded = contracts::try_fund_rolling_stage(world, ctr_id, cur_idx)?;
                if !funded {
                    return Err(CoreError::InvalidAction(format!(
                        "买方国库仍不足以注资合同 {ctr_id} 第 {} 阶段托管款，无法拖回主干船台恢复施工",
                        cur_idx + 1
                    )));
                }
                let (s_start, s_end) =
                    rolling_stage_labor_bounds(job_snap.total_labor, stage_count, cur_idx);
                let l_k = s_end.saturating_sub(s_start).max(1) as u128;
                contracts::release_rolling_stage_payouts(
                    world, ctr_id, corp_id, cur_idx, 0, l_k, false,
                )?;
            }
            if let Some(pc) = world.contracts.procurements.get_mut(ctr_id) {
                if let Some(ref mut s) = pc.milestone_schedule {
                    s.in_layup_mooring = false;
                    s.funding_hold = false;
                    s.funding_hold_days = 0;
                    updated_sched = s.clone();
                }
            }
        } else {
            updated_sched.in_layup_mooring = false;
            updated_sched.funding_hold = false;
            updated_sched.funding_hold_days = 0;
        }

        if let Some(corp) = world.corps.get_mut(corp_id) {
            corp.shipyard_jobs[job_idx].milestone_schedule = Some(updated_sched);
        }

        Ok(format!(
            "买方阶段托管款已到位，船体 `{job_id}` 已拖回「{}」主干船台恢复施工",
            scale.label_zh()
        ))
    }
}

/// Foreclose an unpaid hull in `LayupMooring` once `funding_hold_days >= 1080` (36 months):
/// settles and closes every remaining `AccountId::Escrow` sub-account to zero (strictly preserving
/// SFC I1–I4), terminates the defaulted contract, and transfers physical hull asset ownership
/// directly to `OwnerId::Corp(corp_id)`.
pub fn foreclose_layup_hull(
    world: &mut WorldV2,
    corp_id: &str,
    job_id: &str,
) -> Result<String, CoreError> {
    let job = {
        let corp = world
            .corps
            .get(corp_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到公司: {corp_id}")))?;
        corp.shipyard_jobs
            .iter()
            .find(|j| j.id == job_id)
            .cloned()
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到船坞任务: {job_id}")))?
    };

    if job.settlement_mode != SettlementMode::RollingMilestone {
        return Err(CoreError::InvalidAction(
            "仅分阶段滚动托管 (RollingMilestone) 封存船体可执行 36 个月断供留置抵债".into(),
        ));
    }
    let sched = job
        .milestone_schedule
        .as_ref()
        .ok_or_else(|| CoreError::InvalidAction("工单缺少分阶段托管进度表".into()))?;
    if !sched.in_layup_mooring {
        return Err(CoreError::InvalidAction(
            "船体须先转入轨道封存锚地 (LayupMooring) 方可执行留置没收".into(),
        ));
    }
    if sched.funding_hold_days < 1_080 {
        return Err(CoreError::InvalidAction(format!(
            "轨道封存断供未满 1080 天（36 个月，当前 {} 天），尚不可执行留置没收",
            sched.funding_hold_days
        )));
    }

    let bp = job
        .frozen_blueprint
        .clone()
        .or_else(|| {
            world
                .corps
                .get(corp_id)
                .and_then(|c| c.blueprints.get(&job.blueprint_id))
                .cloned()
        })
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到关联蓝图: {}", job.blueprint_id)))?;

    let corp_acc = AccountId::Corp(corp_id.to_string());
    let mut notes = Vec::new();
    super::locked_supply::cancel_job_orders(
        world,
        corp_id,
        job_id,
        corp_acc.clone(),
        OwnerId::Corp(corp_id.to_string()),
        LocationId::System(job.system_id.clone()),
        "封存满36个月留置结清",
        &mut notes,
    )?;

    if let Some(ref ctr_id) = job.contract_id {
        // Settle and close all Escrow sub-accounts on `ctr_id` to strictly 0 (SFC I4).
        contracts::close_all_contract_escrows_zero(
            world,
            ctr_id,
            &corp_acc,
            "封存满36个月断供留置结清托管户",
        )?;
        let _ = world.assets.liquidate_lien(
            ctr_id,
            OwnerId::Corp(corp_id.to_string()),
            LocationId::System(job.system_id.clone()),
        );
        if let Some(pc) = world.contracts.procurements.get_mut(ctr_id) {
            for lot in &mut pc.lots {
                if job.lot_id.as_deref() == Some(lot.lot_id.as_str())
                    || lot.build_job_id.as_deref() == Some(job_id)
                    || lot.status != DeliveryLotStatus::Delivered
                {
                    lot.status = DeliveryLotStatus::Defaulted;
                }
            }
            if pc
                .lots
                .iter()
                .all(|l| matches!(l.status, DeliveryLotStatus::Delivered | DeliveryLotStatus::Defaulted))
            {
                pc.status = ProcurementStatus::Defaulted;
            }
        }
    }

    if let Some(corp) = world.corps.get_mut(corp_id) {
        corp.shipyard_jobs.retain(|j| j.id != job_id);
        corp.workshop_tasks.retain(|t| t.ship_job_id != job_id);
    }

    let ship_id = world.ids.alloc("shp");
    let progress_bp = (((job.completed_labor as u128) * 10_000) / (job.total_labor.max(1) as u128))
        .clamp(1_000, 10_000) as i128;
    let hull_hp = if job.completed_labor >= job.total_labor {
        bp.specs.max_hp_milli
    } else {
        ((bp.specs.max_hp_milli as i128 * progress_bp) / 10_000).max(1) as i64
    };
    let mut origin = job.frozen_origin.clone();
    if let Some(ref mut orig) = origin {
        orig.commissioned_day = world.clock.day;
    }
    let ship_name = job
        .hull_custom_name
        .clone()
        .unwrap_or_else(|| format!("{} (留置船体)", bp.name));

    world.assets.register_ship(ShipInstance {
        id: ship_id.clone(),
        name: ship_name.clone(),
        owner: OwnerId::Corp(corp_id.to_string()),
        blueprint_id: bp.id.clone(),
        specs: bp.specs.clone(),
        hp_milli: hull_hp,
        crew_assigned: 0,
        training_bp: 10_000,
        remaining_dv_milli: bp.specs.delta_v_milli,
        fuel_ratio_bp: 10_000,
        supply_ratio_bp: 10_000,
        location: LocationId::System(job.system_id.clone()),
        fleet_id: None,
        damage_remainder: 0,
        age_months: 0,
        origin,
    })?;
    if let Some(layout) = bp.block_layout.clone() {
        let deck_l = world
            .assets
            .blueprint_deck_layouts
            .get(&bp.id)
            .cloned()
            .unwrap_or_else(|| crate::v2::ship::deck_layout_from_legacy(&layout));
        let rt = crate::v2::ship::init_ship_deck_runtime_state(deck_l, 45_000, &[]);
        world.assets.ship_deck_states.insert(ship_id.clone(), rt);
        world.assets.ship_block_layouts.insert(ship_id.clone(), layout);
    }
    if let Some(eval) = bp.block_eval.clone() {
        world.assets.ship_block_evals.insert(ship_id.clone(), eval);
    }
    crate::v2::corp_logistics::register_or_refresh_ship_maintenance_ledger(
        world, &ship_id, corp_id,
    );

    world.ledger.verify_invariants()?;

    Ok(format!(
        "轨道封存断供满 36 个月，已依法结清归零阶段托管户并将船体资产「{ship_name}」(`{ship_id}`) 收归船厂名下"
    ))
}

#[cfg(test)]
mod staging_tests {
    use super::*;
    use crate::v2::types::{GalaxySpec, ItemKey, V2RulesConfig};

    fn world() -> WorldV2 {
        crate::v2::engine::new_world_v2(
            "staging".into(),
            &GalaxySpec { map_seed: "convoy".into(), empire_count: 2, ..Default::default() },
            "财政测试".into(),
            "造船厂".into(),
            false,
            false,
            V2RulesConfig::default(),
        ).unwrap()
    }

    #[test]
    fn house_order_is_paid_once_even_across_legacy_migration_and_delivery() {
        let mut w = world();
        w.rules_cfg.ship_build_time_scale_bp = 500;
        let cid = w.player_corp_id.clone();
        let house = AccountId::NobleHouse("house".into());
        let yard = AccountId::Corp(cid.clone());
        let price = Milli::from_int(600);
        let revenue = w.corps[&cid].monthly_revenue_acc;
        let deliveries = w.corps[&cid].total_deliveries;
        let capital = w.polities[&w.player_polity_id].capital_planet_id.clone();
        w.governance.active_house_deals.push(HouseDealOffer {
            id: "direct".into(), house_id: "house".into(), house_name: "公爵府".into(),
            planet_id: capital, is_arms_contraband: false, ship_role: "护航".into(),
            hull_class: HullClass::Corvette, reward_trade: price, expires_day: w.clock.day + 10,
        });
        let accept = |w: &mut WorldV2| respond_house_deal_v2(w, &cid, "direct", true, Some("bp_corvette_mk1"));
        let payer = AccountId::Polity(w.player_polity_id.clone());
        w.ledger.transfer(payer.clone(), house.clone(), price - Milli(1), "封地拨款", None).unwrap();
        assert!(accept(&mut w).is_err());
        assert_eq!(w.ledger.balance(&house), price - Milli(1));
        assert!(w.corps[&cid].shipyard_jobs.is_empty());
        w.ledger.transfer(payer, house.clone(), Milli(1), "补足", None).unwrap();
        let hq = w.corps[&cid].hq_system_id.clone();
        w.galaxy.systems.get_mut(&hq).unwrap().blockaded_days = 1;
        let tx = w.ledger.tx_count;
        assert!(accept(&mut w).is_err());
        assert_eq!(w.ledger.tx_count, tx);
        w.galaxy.systems.get_mut(&hq).unwrap().blockaded_days = 0;
        accept(&mut w).unwrap();
        assert!(accept(&mut w).is_err());
        assert_eq!(w.ledger.balance(&house), Milli::ZERO);
        assert_eq!(w.corps[&cid].monthly_revenue_acc, revenue + price);
        assert_eq!(w.corps[&cid].total_deliveries, deliveries);
        let key = w.corps[&cid].shipyard_jobs[0].house_deal_id.clone().unwrap();
        let escrow = AccountId::Escrow { contract_id: key, sub: EscrowSubAccount::Retention };
        assert!(!w.ledger.balances.contains_key(&escrow));
        let paid_cash = w.ledger.balance(&yard);
        // Reconstruct an older save with a partly settled escrow.
        let old = price.mul_bp_floor(7_500) - Milli(1);
        w.ledger.transfer(yard.clone(), escrow.clone(), old, "模拟旧存档", None).unwrap();
        w.corps.get_mut(&cid).unwrap().monthly_revenue_acc -= old;
        settle_legacy_house_orders(&mut w).unwrap();
        settle_legacy_house_orders(&mut w).unwrap();
        assert!(!w.ledger.balances.contains_key(&escrow));
        assert_eq!(w.ledger.balance(&yard), paid_cash);
        for _ in 0..60 {
            w.clock.day += 1;
            step_corp_industry_day(&mut w).unwrap();
            if w.corps[&cid].shipyard_jobs.is_empty() {break;}
        }
        assert_eq!(w.corps[&cid].total_deliveries, deliveries + 1);
        assert_eq!(w.corps[&cid].monthly_revenue_acc, revenue + price);
        assert_eq!(w.ledger.balance(&yard), paid_cash);
        assert_eq!(w.ledger.balance(&house), Milli::ZERO);
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn partial_ship_order_accumulates_once_then_consumes_stock_on_launch() {
        let mut w = world();
        let cid = w.player_corp_id.clone();
        let id = w.player_polity_id.clone();
        let loc = LocationId::System(w.corps[&cid].hq_system_id.clone());
        let market = OwnerId::Market(id.clone());
        let corp = OwnerId::Corp(cid.clone());
        let cash = AccountId::Corp(cid.clone());
        let item = ItemKey::resource("alloys");
        let bp = "bp_corvette_mk1";
        let pref = JitProcurementChannel::DomesticOnly;
        let quote = |w: &WorldV2| quote_ship_build_jit(w, &cid, bp, None, None, pref);
        let buy = |w: &mut WorldV2, cap| {
            start_ship_build_v2(w, &cid, bp, None, None, None, None, None, Some(pref), cap, None)
        };
        let cogs = w.corps[&cid].monthly_cogs_acc;
        let original = quote(&w);
        assert!(original.valid, "{:?}", original.errors);
        let need = original.material_lines.iter().find(|l| l.resource_id == "alloys").unwrap().order_qty;
        let available = w.assets.stock(&market, &loc, &item, None);
        let first = need.mul_bp_floor(5_000);
        let withheld = available - first;
        w.assets.remove_stock(&market, &loc, &item, None, withheld).unwrap();
        for planet in w.galaxy.planets.values_mut() {
            for firm in planet.dev.firms.values_mut() {
                firm.output_inventory.remove("alloys");
            }
        }
        let first_quote = quote(&w);
        assert!(first_quote.can_stage);
        assert!(first_quote.batch_due > Milli::ZERO);
        let before = w.ledger.balance(&cash);
        assert!(buy(&mut w, Some(Milli::ZERO)).is_err());
        assert_eq!(w.ledger.balance(&cash), before);
        assert!(buy(&mut w, None).unwrap().contains("已全款锁价"));
        let total=first_quote.grand_total_cash_due;
        assert_eq!(before-w.ledger.balance(&cash),total);
        assert!(buy(&mut w,None).is_err());
        yard_orders::stage(&mut w,&cid,&mut vec![]).unwrap();
        let job=&w.corps[&cid].shipyard_jobs[0];
        assert_eq!(job.materials_due["alloys"],need-first);
        assert_eq!(job.completed_labor,0);
        let jid=job.id.clone();
        assert!(cancel_ship_build(&mut w,&cid,&jid).is_err());
        w.assets.add_stock(market, loc.clone(), item.clone(), None, withheld).unwrap();
        yard_orders::stage(&mut w,&cid,&mut vec![]).unwrap();
        assert!(w.corps[&cid].shipyard_jobs[0].materials_due.is_empty());
        assert_eq!(w.assets.stock(&corp,&loc,&item,None),Milli::ZERO);
        assert_eq!(before - w.ledger.balance(&cash), total);
        assert_eq!(w.corps[&cid].monthly_cogs_acc - cogs, total);
        assert_eq!(w.corps[&cid].shipyard_jobs[0].bom_cost_paid, total);
        let job_id = w.corps[&cid].shipyard_jobs[0].id.clone();
        cancel_ship_build(&mut w, &cid, &job_id).unwrap();
        assert_eq!(w.ledger.balance(&cash), before - total + total.mul_bp_floor(4_500));
        w.ledger.verify_invariants().unwrap();
    }
}
