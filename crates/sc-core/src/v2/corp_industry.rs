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
use std::sync::{Arc, OnceLock};

use sc_v2_data::ops::lut::BakedLutBank;
use sc_v2_data::types::CompiledV2Data;
use serde::{Deserialize, Serialize};

use crate::hooks::CoreError;
use crate::milli::{ln_milli_ratio, Milli};
use crate::v2::contracts;
use crate::v2::corp_science::init_corp_science_with_data;
use crate::v2::military::is_warship;
use crate::v2::types::{
    component_category_key, fnv1a64, AccountId, AssemblyYardState, BlueprintSlotInstallV2,
    BlueprintV2, ComponentCategory, ComponentDevStage, ComponentQuoteLineV2, CorpDoctrine,
    CorpState, DeliveryLotStatus, EscrowSubAccount, FleetDoctrine, FleetV2, FrozenShipSpecs,
    HouseDealOffer, HullClass, HullSlotDefV2, InstalledComponentSnapV2, JitProcurementChannel,
    LocationId, OwnerId, ProcurementStatus, ProductionLineMode, SettlementMode, ShipBuildQuoteV2,
    ShipInstance, ShipOriginV2, ShipyardJobV2, WorkshopLineState, WorkshopOrderTaskV2, WorldV2,
    YardScale,
};
use crate::v2::vic3_economy;
use super::{work_orders,types::CorpInfraBuildKind as Infra};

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

#[inline]
pub fn hull_class_key(hull_class: HullClass) -> &'static str {
    match hull_class {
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

#[inline]
pub fn hull_class_zh(hull_class: HullClass) -> &'static str {
    match hull_class {
        HullClass::Corvette => "护卫舰",
        HullClass::Destroyer => "驱逐舰",
        HullClass::Cruiser => "巡洋舰",
        HullClass::Battleship => "战列舰",
        HullClass::Mining => "采矿船",
        HullClass::Freighter => "货船",
        HullClass::Colony => "殖民船",
        HullClass::Survey => "探测艇",
    }
}

#[inline]
pub fn yard_scale_key(scale: YardScale) -> &'static str {
    match scale {
        YardScale::Small => "small",
        YardScale::Medium => "medium",
        YardScale::Capital => "capital",
    }
}

#[inline]
pub fn production_line_mode_key(mode: ProductionLineMode) -> &'static str {
    match mode {
        ProductionLineMode::DedicatedFlowLine => "dedicated_flow_line",
        ProductionLineMode::FlexibleJobShop => "flexible_job_shop",
        ProductionLineMode::OemOutsource => "oem_outsource",
    }
}

/// Read `(expand_capex_cr, base_daily_labor_per_berth, workforce_per_berth, monthly_opex_per_berth_cr, max_berths)`
/// from Layer-1 `data/v2/shipbuilding/workshops_and_yards.json`.
pub fn yard_scale_spec_with_data(
    data: &CompiledV2Data,
    scale: YardScale,
) -> (i64, u32, i64, i64, u32) {
    if let Some(sp) = data.workshops_and_yards.yard_scale_specs.get(yard_scale_key(scale)) {
        (
            sp.expand_capex_cr,
            sp.base_daily_labor_per_berth,
            sp.workforce_per_berth,
            sp.monthly_opex_per_berth_cr,
            u32::from(sp.max_berths),
        )
    } else {
        (
            scale.expand_capex_trade_with_data(data),
            scale.base_daily_labor_per_berth_with_data(data),
            scale.workforce_per_berth_with_data(data),
            scale.monthly_opex_per_berth_with_data(data),
            scale.max_berths_with_data(data),
        )
    }
}

/// Catalog metadata for Industrial Tooling Utility Improvements (sourced 100% from `workshops_and_yards.json`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolingCatalogEntry {
    pub id: &'static str,
    pub name: &'static str,
    pub summary: &'static str,
    pub cash_cost: i64,
    pub material_id: &'static str,
    pub material_qty: i64,
}

static OFFICIAL_TOOLING_CATALOG_CACHE: OnceLock<Vec<ToolingCatalogEntry>> = OnceLock::new();

#[derive(Debug, Clone, Copy)]
pub struct ToolingCatalogView;

impl ToolingCatalogView {
    pub fn as_slice(&self) -> &'static [ToolingCatalogEntry] {
        OFFICIAL_TOOLING_CATALOG_CACHE
            .get_or_init(|| {
                CompiledV2Data::official_base_static()
                    .workshops_and_yards
                    .tooling_catalog
                    .iter()
                    .map(|def| ToolingCatalogEntry {
                        id: Box::leak(def.id.clone().into_boxed_str()),
                        name: Box::leak(def.name.clone().into_boxed_str()),
                        summary: Box::leak(def.summary.clone().into_boxed_str()),
                        cash_cost: def.cash_cost_cr,
                        material_id: Box::leak(def.material_id.clone().into_boxed_str()),
                        material_qty: def.material_qty,
                    })
                    .collect()
            })
            .as_slice()
    }

    #[inline]
    pub fn iter(&self) -> std::slice::Iter<'static, ToolingCatalogEntry> {
        self.as_slice().iter()
    }
}

impl std::ops::Deref for ToolingCatalogView {
    type Target = [ToolingCatalogEntry];
    fn deref(&self) -> &'static [ToolingCatalogEntry] {
        self.as_slice()
    }
}

impl IntoIterator for ToolingCatalogView {
    type Item = &'static ToolingCatalogEntry;
    type IntoIter = std::slice::Iter<'static, ToolingCatalogEntry>;
    fn into_iter(self) -> Self::IntoIter {
        self.as_slice().iter()
    }
}

impl IntoIterator for &ToolingCatalogView {
    type Item = &'static ToolingCatalogEntry;
    type IntoIter = std::slice::Iter<'static, ToolingCatalogEntry>;
    fn into_iter(self) -> Self::IntoIter {
        self.as_slice().iter()
    }
}

pub const TOOLING_CATALOG: ToolingCatalogView = ToolingCatalogView;

/// Canonicalize legacy 4-workshop IDs into the V2.3 7-component-workshop IDs using `workshops_and_yards.json`.
pub fn normalize_workshop_id_with_data<'a>(data: &'a CompiledV2Data, raw: &'a str) -> &'a str {
    data.section("/shipbuilding/workshops_and_yards/legacy_workshop_aliases")
        .and_then(|v| v.get(raw))
        .and_then(|v| v.as_str())
        .unwrap_or(raw)
}

/// Canonicalize legacy 4-workshop IDs into the V2.3 7-component-workshop IDs.
pub fn normalize_workshop_id(raw: &str) -> &str {
    normalize_workshop_id_with_data(CompiledV2Data::official_base_static(), raw)
}

/// Initialize the 7 dedicated 1:1 Component Workshops from Layer-1 `workshops_and_yards.json`.
pub fn init_corp_workshops_with_data(
    data: &CompiledV2Data,
) -> BTreeMap<String, WorkshopLineState> {
    let mut map = BTreeMap::new();
    for cat in ComponentCategory::ALL {
        let base_daily = data
            .workshops_and_yards
            .initial_workshop_daily_labor
            .get(component_category_key(cat))
            .copied()
            .unwrap_or(18);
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

/// Initialize the 7 dedicated 1:1 Component Workshops for a corporation (all start at Lv.1 FlexibleJobShop).
pub fn init_corp_workshops() -> BTreeMap<String, WorkshopLineState> {
    init_corp_workshops_with_data(CompiledV2Data::official_base_static())
}

/// Initialize the 3 Size-Scaled Final Assembly Yards from Layer-1 `workshops_and_yards.json`.
pub fn init_assembly_yards_with_data(
    data: &CompiledV2Data,
) -> BTreeMap<YardScale, AssemblyYardState> {
    let mut yards = BTreeMap::new();
    for scale in YardScale::ALL {
        let berths = data
            .workshops_and_yards
            .initial_assembly_berths
            .get(yard_scale_key(scale))
            .copied()
            .unwrap_or(0);
        let (_, base_daily, _, _, _) = yard_scale_spec_with_data(data, scale);
        yards.insert(
            scale,
            AssemblyYardState {
                scale,
                berths: u32::from(berths),
                daily_labor_per_berth: base_daily,
            },
        );
    }
    yards
}

/// Initialize the 3 Size-Scaled Final Assembly Yards (`Small=2`, `Medium=1`, `Capital=0`).
pub fn init_assembly_yards() -> BTreeMap<YardScale, AssemblyYardState> {
    init_assembly_yards_with_data(CompiledV2Data::official_base_static())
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
    migrate_corp_v23_with_data(&CompiledV2Data::official_base(), corp, rng_secret)
}

#[inline]
fn has_starter_survey_bp_fast(corp: &CorpState) -> bool {
    if corp
        .blueprints
        .get("bp_survey_mk1")
        .is_some_and(|b| b.hull_class == HullClass::Survey && b.specs.valid)
    {
        return true;
    }
    if let Some(suffix) = corp.id.strip_prefix("corp_") {
        if !suffix.is_empty() && suffix.bytes().all(|b| b.is_ascii_digit()) {
            let prefix = b"bp_c";
            let tail = b"_survey_mk1";
            let total = prefix.len() + suffix.len() + tail.len();
            let mut buf = [0u8; 32];
            if total <= buf.len() {
                buf[..prefix.len()].copy_from_slice(prefix);
                buf[prefix.len()..prefix.len() + suffix.len()].copy_from_slice(suffix.as_bytes());
                buf[prefix.len() + suffix.len()..total].copy_from_slice(tail);
                if let Ok(key) = std::str::from_utf8(&buf[..total]) {
                    if corp
                        .blueprints
                        .get(key)
                        .is_some_and(|b| b.hull_class == HullClass::Survey && b.specs.valid)
                    {
                        return true;
                    }
                }
            }
        }
    }
    false
}

#[inline]
fn is_corp_migrated_v23_fast(corp: &CorpState) -> bool {
    !corp.science.physics_laws.is_empty()
        && !corp.assembly_yards.is_empty()
        && has_starter_survey_bp_fast(corp)
        && corp
            .science
            .components
            .contains_key("comp_gen0_shell_stealth")
        && corp.science.components.contains_key("comp_gen0_ew_control")
        && [
            "comp_gen0_armor",
            "comp_gen0_shell_ceramic",
            "comp_gen0_shell_mirror",
            "comp_gen0_shell_nanoweave",
            "comp_gen0_shell_stealth",
        ]
        .iter()
        .all(|id| {
            corp.science
                .components
                .get(*id)
                .is_none_or(|c| c.category != ComponentCategory::Cabin)
        })
        && ComponentCategory::ALL.iter().all(|cat| {
            corp.workshops
                .get(cat.workshop_id())
                .is_some_and(|w| w.category == Some(*cat) && !w.art_key.is_empty())
        })
}

pub(super) fn migrate_corp_v23_with_data(data: &Arc<CompiledV2Data>, corp: &mut CorpState, rng_secret: &str) {
    if is_corp_migrated_v23_fast(corp) {
        let expected_bays: u32 = corp.assembly_yards.values().map(|y| y.berths).sum();
        if corp.shipyard_bays != expected_bays {
            corp.shipyard_bays = expected_bays;
        }
        return;
    }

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
        corp.science = init_corp_science_with_data(rng_secret,data);
    } else {
        // Ensure new Gen-0 HullShell/Cabin/Control/Radiator/Thruster/Reactor parts exist for old saves!
        let fresh_sci = init_corp_science_with_data(rng_secret,data);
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
        let mut migrated = init_corp_workshops_with_data(data);
        for (old_id, old_w) in &corp.workshops {
            let mapped = normalize_workshop_id_with_data(data,old_id);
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
        let base_data = data;
        corp.assembly_yards = init_assembly_yards_with_data(base_data);
        let init_total: u32 = corp.assembly_yards.values().map(|y| y.berths).sum();
        if corp.shipyard_bays > init_total {
            let extra = corp.shipyard_bays - init_total;
            let max_sm = yard_scale_spec_with_data(base_data, YardScale::Small).4;
            if let Some(sm) = corp.assembly_yards.get_mut(&YardScale::Small) {
                sm.berths = (sm.berths + extra).min(max_sm);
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
        let base_arc = data.clone();
        let starter_mat = base_arc.u32_at(
            "/shipbuilding/workshops_and_yards/maturity_and_quote/starter_survey_maturity_bp",
            1_000,
        );
        let slots = synthesize_slots_for_role_with_data(&base_arc, Some(corp), HullClass::Survey, "survey_scout");
        let specs = evaluate_modular_blueprint_specs_with_data(
            &base_arc,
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
                maturity_bp: starter_mat,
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

/// Authoritative 2D modular slot topology loaded directly from `data/v2/shipbuilding/workshops_and_yards.json`.
pub fn hull_slot_layout_with_data(
    data: &CompiledV2Data,
    hull_class: HullClass,
) -> Vec<HullSlotDefV2> {
    let ptr = format!(
        "/shipbuilding/workshops_and_yards/hull_slot_layouts/{}",
        hull_class_key(hull_class)
    );
    data.section(&ptr)
        .and_then(|v| serde_json::from_value::<Vec<HullSlotDefV2>>(v.clone()).ok())
        .unwrap_or_default()
}

/// Authoritative 2D modular slot topology for all V2 hull classes (`hull_shell / stern / internal / exterior / hardpoint`).
pub fn hull_slot_layout(hull_class: HullClass) -> Vec<HullSlotDefV2> {
    hull_slot_layout_with_data(CompiledV2Data::official_base_static(), hull_class)
}

/// Hull structural baseline constants loaded directly from `data/v2/shipbuilding/workshops_and_yards.json`:
/// `(base_dry_mass, base_max_struct_mass, base_fuel_mass, base_hp, base_armor, base_labor, hull_scale_bp, slot_scale_bp, base_evasion_bp)`
pub fn hull_frame_constants_with_data(
    data: &CompiledV2Data,
    hull_class: HullClass,
) -> (i64, i64, i64, i64, i64, u32, i64, i64, i32) {
    let prefix = format!(
        "/shipbuilding/workshops_and_yards/hull_frame_constants/{}",
        hull_class_key(hull_class)
    );
    (
        data.i64_at(&format!("{prefix}/base_dry_mass"), 95_000),
        data.i64_at(&format!("{prefix}/base_max_struct_mass"), 520_000),
        data.i64_at(&format!("{prefix}/base_fuel_mass"), 95_000),
        data.i64_at(&format!("{prefix}/base_hp"), 190_000),
        data.i64_at(&format!("{prefix}/base_armor"), 24_000),
        data.u32_at(&format!("{prefix}/base_labor"), 4_500),
        data.i64_at(&format!("{prefix}/hull_scale_bp"), 10_000),
        data.i64_at(&format!("{prefix}/slot_scale_bp"), 10_000),
        data.i64_at(&format!("{prefix}/base_evasion_bp"), 400) as i32,
    )
}

/// Pick the newest certified component matching `(category, subtype)` WITHOUT meta-biasing across different subtypes!
fn pick_certified_subtype(
    data: &CompiledV2Data,
    science: Option<&crate::v2::types::CorpScienceBook>,
    cat: ComponentCategory,
    subtype: &str,
    fallback_id: &str,
) -> String {
    // Diffusion and stock layouts only need the Gen-0 catalog IDs. Do not
    // initialize an entire science lab (or evaluate physics) during daily ticks.
    let Some(sci) = science else {
        let category = crate::v2::corp_science::category_slug(cat);
        return data.gen0_components.components.values()
            .filter(|c| c.category == category && c.subtype == subtype)
            .map(|c| c.id.as_str())
            .max()
            .unwrap_or(fallback_id)
            .to_owned();
    };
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

/// Mission-Role Slot Loadout Synthesizer reading presets from `workshops_and_yards.json`.
pub fn synthesize_slots_for_role_with_data(
    data: &CompiledV2Data,
    corp: Option<&CorpState>,
    hull_class: HullClass,
    role: &str,
) -> Vec<BlueprintSlotInstallV2> {
    let sci = corp.map(|c| &c.science);

    let role_ptr = format!(
        "/shipbuilding/workshops_and_yards/role_loadout_presets/roles/{role}"
    );
    let base_ptr = if data.section(&role_ptr).is_some() {
        role_ptr
    } else {
        "/shipbuilding/workshops_and_yards/role_loadout_presets/roles/balanced".to_string()
    };
    let aux_ptr = "/shipbuilding/workshops_and_yards/role_loadout_presets/aux_defaults";

    let shell_sub = data.str_at(&format!("{base_ptr}/shell_sub"), "composite_ceramic");
    let shell_fb = data.str_at(&format!("{base_ptr}/shell_fb"), "comp_gen0_shell_ceramic");
    let thr_sub = data.str_at(&format!("{base_ptr}/thr_sub"), "plasma_pinch");
    let thr_fb = data.str_at(&format!("{base_ptr}/thr_fb"), "comp_gen0_thruster");
    let reac_sub = data.str_at(&format!("{base_ptr}/reac_sub"), "fission_pile");
    let reac_fb = data.str_at(&format!("{base_ptr}/reac_fb"), "comp_gen0_reactor");
    let rad_sub = data.str_at(&format!("{base_ptr}/rad_sub"), "droplet_fin");
    let rad_fb = data.str_at(&format!("{base_ptr}/rad_fb"), "comp_gen0_radiator");
    let ctrl_sub = data.str_at(&format!("{base_ptr}/ctrl_sub"), "manual_cic");
    let ctrl_fb = data.str_at(&format!("{base_ptr}/ctrl_fb"), "comp_gen0_avionics");
    let wpn_sub = data.str_at(&format!("{base_ptr}/wpn_sub"), "railgun");
    let wpn_fb = data.str_at(&format!("{base_ptr}/wpn_fb"), "comp_gen0_railgun");
    let util_sub = data.str_at(&format!("{base_ptr}/util_sub"), "fuel_bunker");
    let util_fb = data.str_at(&format!("{base_ptr}/util_fb"), "comp_gen0_fuel");

    let shell_id = pick_certified_subtype(data, sci, ComponentCategory::HullShell, shell_sub, shell_fb);
    let thr_id = pick_certified_subtype(data, sci, ComponentCategory::Thruster, thr_sub, thr_fb);
    let reac_id = pick_certified_subtype(data, sci, ComponentCategory::Reactor, reac_sub, reac_fb);
    let rad_id = pick_certified_subtype(data, sci, ComponentCategory::Radiator, rad_sub, rad_fb);
    let ctrl_id = pick_certified_subtype(data, sci, ComponentCategory::Control, ctrl_sub, ctrl_fb);
    let wpn_id = pick_certified_subtype(data, sci, ComponentCategory::Weapon, wpn_sub, wpn_fb);
    let pd_id = pick_certified_subtype(
        data,
        sci,
        ComponentCategory::Weapon,
        data.str_at(&format!("{aux_ptr}/pd_sub"), "point_defense"),
        data.str_at(&format!("{aux_ptr}/pd_fb"), "comp_gen0_pd"),
    );
    let arm_id = pick_certified_subtype(
        data,
        sci,
        ComponentCategory::HullShell,
        data.str_at(&format!("{aux_ptr}/armor_sub"), "reactive_armor"),
        data.str_at(&format!("{aux_ptr}/armor_fb"), "comp_gen0_armor"),
    );
    let util_id = pick_certified_subtype(data, sci, ComponentCategory::Cabin, util_sub, util_fb);
    let flag_id = pick_certified_subtype(
        data,
        sci,
        ComponentCategory::Cabin,
        data.str_at(&format!("{aux_ptr}/flag_sub"), "flag_command"),
        data.str_at(&format!("{aux_ptr}/flag_fb"), "comp_gen0_flag_cmd"),
    );
    let fuel_id = pick_certified_subtype(
        data,
        sci,
        ComponentCategory::Cabin,
        data.str_at(&format!("{aux_ptr}/fuel_sub"), "fuel_bunker"),
        data.str_at(&format!("{aux_ptr}/fuel_fb"), "comp_gen0_fuel"),
    );
    let mine_id = pick_certified_subtype(
        data,
        sci,
        ComponentCategory::Cabin,
        data.str_at(&format!("{aux_ptr}/mine_sub"), "mining_rig"),
        data.str_at(&format!("{aux_ptr}/mine_fb"), "comp_gen0_mining"),
    );
    let cargo_id = pick_certified_subtype(
        data,
        sci,
        ComponentCategory::Cabin,
        data.str_at(&format!("{aux_ptr}/cargo_sub"), "cargo_bay"),
        data.str_at(&format!("{aux_ptr}/cargo_fb"), "comp_gen0_cargo"),
    );
    let col_id = pick_certified_subtype(
        data,
        sci,
        ComponentCategory::Cabin,
        data.str_at(&format!("{aux_ptr}/colony_sub"), "colony_pod"),
        data.str_at(&format!("{aux_ptr}/colony_fb"), "comp_gen0_colony"),
    );

    let civ_shell_sub = data.str_at(
        "/shipbuilding/workshops_and_yards/role_loadout_presets/civilian_balanced_shell_sub",
        "nanoweave_frame",
    );
    let civ_shell_fb = data.str_at(
        "/shipbuilding/workshops_and_yards/role_loadout_presets/civilian_balanced_shell_fb",
        "comp_gen0_shell_nanoweave",
    );
    let cap_min_rads = data.u32_at(
        "/shipbuilding/workshops_and_yards/role_loadout_presets/capital_cruiser_min_rads",
        2,
    ) as usize;
    let def_min_rads = data.u32_at(
        "/shipbuilding/workshops_and_yards/role_loadout_presets/default_min_rads",
        1,
    ) as usize;

    let layout = hull_slot_layout_with_data(data, hull_class);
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
                    pick_certified_subtype(data, sci, ComponentCategory::HullShell, civ_shell_sub, civ_shell_fb)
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
                    cap_min_rads
                } else {
                    def_min_rads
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

pub fn synthesize_slots_for_role(
    corp: Option<&CorpState>,
    hull_class: HullClass,
    role: &str,
) -> Vec<BlueprintSlotInstallV2> {
    synthesize_slots_for_role_with_data(
        CompiledV2Data::official_base_static(),
        corp,
        hull_class,
        role,
    )
}

/// Backward-compatible slot synthesizer used by legacy `SaveBlueprint` calls without explicit `slots`.
pub fn synthesize_slots_for_hull(
    corp: Option<&CorpState>,
    hull_class: HullClass,
    automation_tier: u8,
    armor_heavy: bool,
) -> Vec<BlueprintSlotInstallV2> {
    synthesize_slots_for_hull_with_data(CompiledV2Data::official_base_static(), corp, hull_class, automation_tier, armor_heavy)
}

pub(super) fn synthesize_slots_for_hull_with_data(
    data: &CompiledV2Data,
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
    synthesize_slots_for_role_with_data(data, corp, hull_class, role)
}

/// Authoritative Pure-Integer Modular Ship Blueprint Evaluator backed by `workshops_and_yards.json`
/// and `scripts/v2/shipbuilding/workshops_and_quotes.lua::evaluate_modular_blueprint_numbers`.
pub fn evaluate_modular_blueprint_specs_with_data(
    data: &Arc<CompiledV2Data>,
    corp: Option<&CorpState>,
    hull_class: HullClass,
    slots: &[BlueprintSlotInstallV2],
    process_id: &str,
) -> FrozenShipSpecs {
    let fallback_sci = std::cell::LazyCell::new(|| init_corp_science_with_data("eval_default", data));
    let sci = corp.map(|c| &c.science).unwrap_or_else(|| &*fallback_sci);
    let empty_tooling = BTreeSet::new();
    let tooling = corp.map(|c| &c.unlocked_tooling).unwrap_or(&empty_tooling);

    let (_, _, _, _, _, _, hull_scale_bp, slot_scale_bp, _) =
        hull_frame_constants_with_data(data, hull_class);
    let layout = hull_slot_layout_with_data(data, hull_class);

    let proc_ptr = format!("/shipbuilding/workshops_and_yards/hull_processes/{process_id}");
    let proc_bom_bp = if data.section(&proc_ptr).is_some() {
        data.i64_at(&format!("{proc_ptr}/bom_bp"), 10_000)
    } else {
        data.i64_at(
            "/shipbuilding/workshops_and_yards/hull_processes/proc_standard/bom_bp",
            10_000,
        )
    };
    let ev_ptr = "/shipbuilding/workshops_and_yards/blueprint_spec_eval";
    let min_frame_mat = data.i64_at(&format!("{ev_ptr}/min_frame_mat_milli"), 1_000);
    let kin_cap_bp = data.u32_at(&format!("{ev_ptr}/kinetic_resist_cap_bp"), 5_500);
    let thm_cap_bp = data.u32_at(&format!("{ev_ptr}/thermal_resist_cap_bp"), 5_500);
    let dc_cap_bp = data.u32_at(&format!("{ev_ptr}/damage_control_cap_bp"), 2_500);
    let sup_cap_bp = data.u32_at(&format!("{ev_ptr}/supply_save_cap_bp"), 4_500);
    let fallback_isp = data.i64_at(&format!("{ev_ptr}/fallback_isp_milli"), 14_000);

    let mut errors = Vec::new();
    if let Some(c) = corp {
        if !crate::v2::corp_science::is_process_unlocked_with_data(data, &c.science, &c.unlocked_tags, process_id) {
            errors.push(format!("船体工艺 `{process_id}` 尚未通过材料科学表征解锁"));
        }
    }

    let mut add_dry_mass = 0i64;
    let mut add_struct_mass = 0i64;
    let mut add_fuel_mass = 0i64;
    let mut cargo_cap = 0i64;
    let mut add_hp_milli = 0i64;
    let mut add_armor_milli = 0i64;
    let mut raw_firepower_milli = 0i64;
    let mut kinetic_firepower_milli = 0i64;
    let mut thermal_firepower_milli = 0i64;
    let mut missile_firepower_milli = 0i64;
    let mut pd_intercept_milli = 0i64;
    let mut max_comp_pen_milli = 0i64;

    let mut power_gen = 0i64;
    let mut add_base_power_draw = 0i64;
    let mut weapon_power_draw = 0i64;
    let mut add_base_heat_gen = 0i64;
    let mut weapon_heat_gen = 0i64;
    let mut add_heat_diss = 0i64;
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
    let mut add_ew_resist_bp: i32 = 0;
    let mut damage_control_bp = 0u32;
    let mut fleet_cmd_bp = 0u32;
    let mut supply_save_bp = 0u32;
    let mut has_burst_cap = false;

    let mut rel_sum: i64 = 0;
    let mut rel_cnt: i64 = 0;
    let mut add_part_labor_hours: u32 = 0;

    let mut material_bom: BTreeMap<String, Milli> = BTreeMap::new();
    let mut part_bom: BTreeMap<String, u32> = BTreeMap::new();

    let scale_frame_mat = |base_milli: i64| -> Milli {
        let q = round_div_i128(
            round_div_i128(base_milli as i128 * hull_scale_bp as i128, 10_000)
                * proc_bom_bp as i128,
            10_000,
        )
        .max(i128::from(min_frame_mat)) as i64;
        Milli(q)
    };
    if let Some(obj) = data
        .section(&format!("{ev_ptr}/frame_base_materials_milli"))
        .and_then(|v| v.as_object())
    {
        for (res, val) in obj {
            if let Some(base_m) = val.as_i64() {
                material_bom.insert(res.clone(), scale_frame_mat(base_m));
            }
        }
    }

    let mut seen_slots = BTreeSet::new();
    let mut shell_cnt = 0u32;
    let mut thr_cnt = 0u32;
    let mut reac_cnt = 0u32;
    let mut rad_cnt = 0u32;
    let mut ctrl_cnt = 0u32;
    let mut wpn_cnt = 0u32;
    let mut doctrine_counts: BTreeMap<String, u32> = BTreeMap::new();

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
        let sc =
            |v: i64| -> i64 { round_div_i128(v as i128 * slot_scale_bp as i128, 10_000) as i64 };

        add_dry_mass += sc(cs.mass_milli);
        add_struct_mass += sc(cs.struct_cap_bonus_milli);
        add_fuel_mass += sc(cs.fuel_cap_milli);
        cargo_cap += sc(cs.cargo_cap_milli);
        add_hp_milli += sc(cs.hp_bonus_milli);
        add_armor_milli += sc(cs.armor_milli);

        let scaled_fp = sc(cs.firepower_milli);
        raw_firepower_milli += scaled_fp;
        if cs.penetration_milli > 0 {
            max_comp_pen_milli = max_comp_pen_milli.max(sc(cs.penetration_milli));
        }
        power_gen += sc(cs.power_gen_milli);
        if comp.category == ComponentCategory::Weapon {
            weapon_power_draw += sc(cs.power_draw_milli);
            weapon_heat_gen += sc(cs.heat_gen_milli);
        } else {
            add_base_power_draw += sc(cs.power_draw_milli);
            add_base_heat_gen += sc(cs.heat_gen_milli);
        }
        add_heat_diss += sc(cs.heat_diss_milli);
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
        kinetic_resist_bp = (kinetic_resist_bp + cs.kinetic_resist_bp).min(kin_cap_bp);
        thermal_resist_bp = (thermal_resist_bp + cs.thermal_resist_bp).min(thm_cap_bp);
        evasion_mod_bp = evasion_mod_bp.saturating_add(cs.evasion_bp);
        ew_power_bp = ew_power_bp.max(cs.ew_power_bp);
        add_ew_resist_bp = add_ew_resist_bp.saturating_add(cs.ew_resist_bp);
        damage_control_bp = (damage_control_bp + cs.damage_control_bp).min(dc_cap_bp);
        fleet_cmd_bp = fleet_cmd_bp.max(cs.fleet_cmd_bp);
        supply_save_bp = (supply_save_bp + cs.supply_save_bp).min(sup_cap_bp);
        if cs.burst_capacity_bp > 0 {
            has_burst_cap = true;
        }
        if cs.pd_intercept_milli > 0 {
            pd_intercept_milli += sc(cs.pd_intercept_milli);
        }

        rel_sum += cs.reliability_bp as i64;
        rel_cnt += 1;

        let part_mult = ((slot_scale_bp + 5_000) / 10_000).max(1) as u32;
        add_part_labor_hours =
            add_part_labor_hours.saturating_add(cs.unit_labor_hours.saturating_mul(part_mult));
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

    let bom_raw_map: BTreeMap<String, i64> = material_bom
        .iter()
        .map(|(k, v)| (k.clone(), v.raw()))
        .collect();
    let lua_ctx = serde_json::json!({
        "hull_key": hull_class_key(hull_class),
        "process_id": process_id,
        "is_warship": is_warship(hull_class),
        "base_crew_nominal": i64::from(hull_class.base_crew_nominal_with_data(data)),
        "command_size": i64::from(hull_class.command_size_with_data(data)),
        "add_dry_mass_milli": add_dry_mass,
        "add_struct_mass_milli": add_struct_mass,
        "add_fuel_mass_milli": add_fuel_mass,
        "cargo_cap_milli": cargo_cap,
        "add_hp_milli": add_hp_milli,
        "add_armor_milli": add_armor_milli,
        "raw_firepower_milli": raw_firepower_milli,
        "max_comp_penetration_milli": max_comp_pen_milli,
        "power_gen_milli": power_gen,
        "add_base_power_draw_milli": add_base_power_draw,
        "weapon_power_draw_milli": weapon_power_draw,
        "add_base_heat_gen_milli": add_base_heat_gen,
        "weapon_heat_gen_milli": weapon_heat_gen,
        "add_heat_diss_milli": add_heat_diss,
        "total_thrust_milli": total_thrust,
        "crew_red_bp": i64::from(crew_red_bp),
        "evasion_mod_bp": i64::from(evasion_mod_bp),
        "add_ew_resist_bp": i64::from(add_ew_resist_bp),
        "supply_save_bp": i64::from(supply_save_bp),
        "has_burst_cap": has_burst_cap,
        "has_cryo_reclaim": tooling.contains("imp_cryo_reclaim_loop"),
        "has_weld_qa": tooling.contains("imp_weld_phased_qa"),
        "rel_sum": rel_sum,
        "rel_cnt": rel_cnt,
        "add_part_labor_hours": i64::from(add_part_labor_hours),
        "material_bom_milli": bom_raw_map,
    });
    let lua_out = crate::v2::policy_host::eval_data_lua_policy(
        data,
        "shipbuilding/workshops_and_quotes.lua",
        "evaluate_modular_blueprint_numbers",
        &lua_ctx,
    )
    .expect("shipbuilding/workshops_and_quotes.lua:evaluate_modular_blueprint_numbers must evaluate");

    let dry_mass = lua_out["dry_mass_milli"].as_i64().unwrap_or(0);
    let wet_mass_milli = lua_out["wet_mass_milli"].as_i64().unwrap_or(0);
    let max_struct = lua_out["max_structural_mass_milli"].as_i64().unwrap_or(0);
    let fuel_mass = lua_out["fuel_mass_milli"].as_i64().unwrap_or(0);
    let hp_milli = lua_out["hp_milli"].as_i64().unwrap_or(0);
    let armor_milli = lua_out["armor_milli"].as_i64().unwrap_or(0);
    let firepower_milli = lua_out["firepower_milli"].as_i64().unwrap_or(0);
    let pen_max_milli = lua_out["penetration_milli"].as_i64().unwrap_or(0);
    let base_power_draw = lua_out["base_power_draw_milli"].as_i64().unwrap_or(0);
    let power_draw = lua_out["power_draw_milli"].as_i64().unwrap_or(0);
    let base_heat_gen = lua_out["base_heat_gen_milli"].as_i64().unwrap_or(0);
    let heat_gen = lua_out["heat_gen_milli"].as_i64().unwrap_or(0);
    let heat_diss = lua_out["heat_diss_milli"].as_i64().unwrap_or(0);
    let sustained_duty_bp = lua_out["sustained_duty_bp"].as_i64().unwrap_or(10_000) as u32;
    let burst_rounds = lua_out["burst_rounds"].as_i64().unwrap_or(0) as u8;
    let accel_milli = lua_out["accel_milli"].as_i64().unwrap_or(1_000);
    let evasion_bp = lua_out["evasion_bp"].as_i64().unwrap_or(0) as u32;
    let ew_resist_bp = lua_out["ew_resist_bp"].as_i64().unwrap_or(0) as u32;
    let reliability_bp = lua_out["reliability_bp"].as_i64().unwrap_or(8_800) as u32;
    let crew_nominal = lua_out["crew_nominal"].as_i64().unwrap_or(1_000) as u32;
    let crew_min = lua_out["crew_min"].as_i64().unwrap_or(500) as u32;
    let supply_per_day_milli = lua_out["supply_per_day_milli"].as_i64().unwrap_or(200);
    let total_labor = lua_out["labor_hours"].as_i64().unwrap_or(40) as u32;
    let estimated_cost = Milli(lua_out["estimated_cost_milli"].as_i64().unwrap_or(0));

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

    let eff_isp_milli = if thrust_for_isp > 0 {
        (isp_weighted_num / thrust_for_isp) as i64
    } else {
        fallback_isp
    };
    let ln_ratio = ln_milli_ratio((dry_mass + fuel_mass).max(1) as u64, dry_mass.max(1) as u64);
    let delta_v_milli = round_div_i128(eff_isp_milli as i128 * ln_ratio as i128, 1_000) as i64;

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
        firepower_milli,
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

pub fn evaluate_modular_blueprint_specs(
    corp: Option<&CorpState>,
    hull_class: HullClass,
    slots: &[BlueprintSlotInstallV2],
    process_id: &str,
) -> FrozenShipSpecs {
    evaluate_modular_blueprint_specs_with_data(
        &CompiledV2Data::official_base(),
        corp,
        hull_class,
        slots,
        process_id,
    )
}

/// Zero-Lua daily-safe series learning evaluator reading pre-baked Lua maturity arrays from
/// `BakedLutBank` (`/industry_daily/maturity_profiles`), falling back to `workshops_and_yards.json`.
pub fn blueprint_maturity_profile_with_bundle(
    data: &CompiledV2Data,
    luts: Option<&sc_v2_data::ops::lut::BakedLutBank>,
    hull_class: HullClass,
    prototype_tested: bool,
    series_index: u32,
) -> (u32, i64, u32) {
    let is_small = hull_class.yard_scale() == YardScale::Small;
    if let Some(mp) = luts.and_then(|l| l.rule_at("/industry_daily/maturity_profiles")) {
        if !prototype_tested && series_index == 0 {
            let p_labor = mp
                .get("prototype_labor_mult_bp")
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(data.workshops_and_yards.prototype_labor_mult_bp);
            return (0, p_labor, 0);
        }
        let arr_key = if is_small { "small" } else { "large" };
        if let Some(arr) = mp.get(arr_key).and_then(serde_json::Value::as_array) {
            if !arr.is_empty() {
                let idx = (series_index as usize).min(arr.len() - 1);
                let row = &arr[idx];
                if let (Some(m), Some(l), Some(r)) = (
                    row.get("maturity_bp").and_then(serde_json::Value::as_i64),
                    row.get("labor_mult_bp").and_then(serde_json::Value::as_i64),
                    row.get("reliability_bonus_bp")
                        .and_then(serde_json::Value::as_i64),
                ) {
                    return (m.max(0) as u32, l, r.max(0) as u32);
                }
            }
        }
    }
    blueprint_maturity_profile_baked(data, hull_class, prototype_tested, series_index)
}

/// Zero-Lua daily-safe series learning evaluator reading directly from `workshops_and_yards.json`.
pub fn blueprint_maturity_profile_baked(
    data: &CompiledV2Data,
    hull_class: HullClass,
    prototype_tested: bool,
    series_index: u32,
) -> (u32, i64, u32) {
    let ws = &data.workshops_and_yards;
    if !prototype_tested && series_index == 0 {
        return (0, ws.prototype_labor_mult_bp, 0);
    }
    let max_steps = data.u32_at(
        "/shipbuilding/workshops_and_yards/maturity_and_quote/max_series_steps",
        10,
    );
    let mat_step = data.u32_at(
        "/shipbuilding/workshops_and_yards/maturity_and_quote/maturity_step_bp",
        1_000,
    );
    let n = series_index.min(max_steps);
    let mat_bp = (n.saturating_mul(mat_step)).min(10_000);
    let rel_bonus_bp =
        ((u64::from(mat_bp) * (ws.small_series_reliability_bonus_bp.max(0) as u64)) / 10_000) as u32;
    if hull_class.yard_scale() != YardScale::Small {
        return (mat_bp, 10_000, rel_bonus_bp);
    }
    let min_labor_bp = 10_000 - ws.small_series_max_discount_bp;
    let labor_mult_bp = (10_000 - i64::from(n) * ws.small_series_step_discount_bp).max(min_labor_bp);
    (mat_bp, labor_mult_bp, rel_bonus_bp)
}

/// Series Production Learning Curve evaluated via `scripts/v2/shipbuilding/workshops_and_quotes.lua`
/// (automatically zero-Lua during daily simulation ticks!).
pub fn blueprint_maturity_profile_with_data(
    data: &Arc<CompiledV2Data>,
    hull_class: HullClass,
    prototype_tested: bool,
    series_index: u32,
) -> (u32, i64, u32) {
    if crate::v2::policy_host::is_in_daily_sim_phase() {
        return blueprint_maturity_profile_baked(data, hull_class, prototype_tested, series_index);
    }
    let ctx = serde_json::json!({
        "is_small_yard": hull_class.yard_scale() == YardScale::Small,
        "prototype_tested": prototype_tested,
        "series_index": i64::from(series_index),
    });
    if let Ok(val) = crate::v2::policy_host::eval_data_lua_policy(
        data,
        "shipbuilding/workshops_and_quotes.lua",
        "compute_blueprint_maturity_profile",
        &ctx,
    ) {
        if let (Some(m), Some(l), Some(r)) = (
            val.get("maturity_bp").and_then(|v| v.as_i64()),
            val.get("labor_mult_bp").and_then(|v| v.as_i64()),
            val.get("reliability_bonus_bp").and_then(|v| v.as_i64()),
        ) {
            return (m.max(0) as u32, l, r.max(0) as u32);
        }
    }
    blueprint_maturity_profile_baked(data, hull_class, prototype_tested, series_index)
}

pub fn blueprint_maturity_profile(
    hull_class: HullClass,
    prototype_tested: bool,
    series_index: u32,
) -> (u32, i64, u32) {
    blueprint_maturity_profile_with_data(
        &CompiledV2Data::official_base(),
        hull_class,
        prototype_tested,
        series_index,
    )
}

#[inline]
fn ind_rule_i64(
    data: &CompiledV2Data,
    luts: Option<&BakedLutBank>,
    lut_ptr: &str,
    data_ptr: &str,
    fallback: i64,
) -> i64 {
    if let Some(v) = luts
        .and_then(|l| l.rule_at(lut_ptr))
        .and_then(serde_json::Value::as_i64)
    {
        return v;
    }
    data.i64_at(data_ptr, fallback)
}

#[inline]
fn yard_scale_idx(scale: YardScale) -> usize {
    match scale {
        YardScale::Small => 0,
        YardScale::Medium => 1,
        YardScale::Capital => 2,
    }
}

#[derive(Clone, Copy)]
struct IndustryDailyParams {
    legacy_per_bay: i64,
    oem_workshop_staff: i64,
    flex_base_staff: i64,
    flex_step_staff: i64,
    flow_base_staff: i64,
    flow_step_staff: i64,
    min_total_corp_staff: i64,
    planet_survival_floor_bp: i64,
    yard_workforce_per_berth: [i64; 3],
    yard_base_daily_labor: [u32; 3],
    workshop_level_labor_step_bp: i64,
    overtime_shift_labor_mult_bp: i64,
    vertical_titan_workshop_mult_bp: i64,
    weld_qa_workshop_mult_bp: i64,
    cryo_reclaim_workshop_mult_bp: i64,
    min_workshop_base_daily_labor: u32,
    min_workshop_effective_daily_labor: u32,
    quick_jig_yard_daily_mult_bp: i64,
    min_yard_base_daily_labor: u32,
    min_yard_effective_daily_labor: u32,
    layup_trigger_days: u32,
    stage_p1_max: u128,
    stage_p2_max: u128,
    legacy_prog_pct: u128,
    completed_rel_cap_bp: u32,
    deck_default_integrity_bp: i64,
    house_retreat_bp: u32,
    house_infra_add_bp: u32,
    house_infra_cap_bp: u32,
    contract_overdue_grace_days: u64,
    default_forfeit_salvage_bp: i64,
}

impl IndustryDailyParams {
    fn from_bundle(data: &CompiledV2Data, luts: Option<&BakedLutBank>) -> Self {
        let sm = yard_scale_spec_with_data(data, YardScale::Small);
        let md = yard_scale_spec_with_data(data, YardScale::Medium);
        let cp = yard_scale_spec_with_data(data, YardScale::Capital);
        let stage_p1_i64 = ind_rule_i64(
            data,
            luts,
            "/industry_daily/stage_pct_phase1_max",
            "/shipbuilding/workshops_and_yards/staging_and_salvage/stage_pct_phase1_max",
            39,
        )
        .max(0);
        let stage_p2_i64 = ind_rule_i64(
            data,
            luts,
            "/industry_daily/stage_pct_phase2_max",
            "/shipbuilding/workshops_and_yards/staging_and_salvage/stage_pct_phase2_max",
            79,
        )
        .max(stage_p1_i64);
        Self {
            legacy_per_bay: ind_rule_i64(
                data,
                luts,
                "/industry_daily/legacy_staff_per_bay",
                "/shipbuilding/workshops_and_yards/workforce_staffing/legacy_staff_per_bay",
                105,
            ),
            oem_workshop_staff: ind_rule_i64(
                data,
                luts,
                "/industry_daily/oem_workshop_staff",
                "/shipbuilding/workshops_and_yards/workforce_staffing/oem_workshop_staff",
                8,
            ),
            flex_base_staff: ind_rule_i64(
                data,
                luts,
                "/industry_daily/flexible_base_staff",
                "/shipbuilding/workshops_and_yards/workforce_staffing/flexible_base_staff",
                28,
            ),
            flex_step_staff: ind_rule_i64(
                data,
                luts,
                "/industry_daily/flexible_per_extra_level_staff",
                "/shipbuilding/workshops_and_yards/workforce_staffing/flexible_per_extra_level_staff",
                12,
            ),
            flow_base_staff: ind_rule_i64(
                data,
                luts,
                "/industry_daily/flow_line_base_staff",
                "/shipbuilding/workshops_and_yards/workforce_staffing/flow_line_base_staff",
                36,
            ),
            flow_step_staff: ind_rule_i64(
                data,
                luts,
                "/industry_daily/flow_line_per_extra_level_staff",
                "/shipbuilding/workshops_and_yards/workforce_staffing/flow_line_per_extra_level_staff",
                16,
            ),
            min_total_corp_staff: ind_rule_i64(
                data,
                luts,
                "/industry_daily/min_total_corp_staff",
                "/shipbuilding/workshops_and_yards/workforce_staffing/min_total_corp_staff",
                120,
            ),
            planet_survival_floor_bp: ind_rule_i64(
                data,
                luts,
                "/industry_daily/planet_survival_floor_bp",
                "/shipbuilding/workshops_and_yards/workforce_staffing/planet_survival_floor_bp",
                2_500,
            ),
            yard_workforce_per_berth: [sm.2, md.2, cp.2],
            yard_base_daily_labor: [sm.1, md.1, cp.1],
            workshop_level_labor_step_bp: ind_rule_i64(
                data,
                luts,
                "/industry_daily/workshop_level_labor_step_bp",
                "/shipbuilding/workshops_and_yards/workshop_level_labor_step_bp",
                5_000,
            ),
            overtime_shift_labor_mult_bp: ind_rule_i64(
                data,
                luts,
                "/industry_daily/overtime_shift_labor_mult_bp",
                "/shipbuilding/workshops_and_yards/overtime_shift_labor_mult_bp",
                16_000,
            ),
            vertical_titan_workshop_mult_bp: ind_rule_i64(
                data,
                luts,
                "/industry_daily/vertical_titan_workshop_mult_bp",
                "/shipbuilding/workshops_and_yards/vertical_titan_workshop_mult_bp",
                11_500,
            ),
            weld_qa_workshop_mult_bp: ind_rule_i64(
                data,
                luts,
                "/industry_daily/weld_qa_workshop_mult_bp",
                "/shipbuilding/workshops_and_yards/weld_qa_workshop_mult_bp",
                12_000,
            ),
            cryo_reclaim_workshop_mult_bp: ind_rule_i64(
                data,
                luts,
                "/industry_daily/cryo_reclaim_workshop_mult_bp",
                "/shipbuilding/workshops_and_yards/cryo_reclaim_workshop_mult_bp",
                12_500,
            ),
            min_workshop_base_daily_labor: ind_rule_i64(
                data,
                luts,
                "/industry_daily/min_workshop_base_daily_labor",
                "/shipbuilding/workshops_and_yards/min_workshop_base_daily_labor",
                8,
            )
            .max(1) as u32,
            min_workshop_effective_daily_labor: ind_rule_i64(
                data,
                luts,
                "/industry_daily/min_workshop_effective_daily_labor",
                "/shipbuilding/workshops_and_yards/min_workshop_effective_daily_labor",
                4,
            )
            .max(1) as u32,
            quick_jig_yard_daily_mult_bp: ind_rule_i64(
                data,
                luts,
                "/industry_daily/quick_jig_yard_daily_mult_bp",
                "/shipbuilding/workshops_and_yards/quick_jig_yard_daily_mult_bp",
                11_500,
            ),
            min_yard_base_daily_labor: ind_rule_i64(
                data,
                luts,
                "/industry_daily/min_yard_base_daily_labor",
                "/shipbuilding/workshops_and_yards/min_yard_base_daily_labor",
                10,
            )
            .max(1) as u32,
            min_yard_effective_daily_labor: ind_rule_i64(
                data,
                luts,
                "/industry_daily/min_yard_effective_daily_labor",
                "/shipbuilding/workshops_and_yards/min_yard_effective_daily_labor",
                6,
            )
            .max(1) as u32,
            layup_trigger_days: ind_rule_i64(
                data,
                luts,
                "/industry_daily/layup_trigger_days",
                "/shipbuilding/workshops_and_yards/layup_trigger_days",
                90,
            )
            .max(1) as u32,
            stage_p1_max: stage_p1_i64 as u128,
            stage_p2_max: stage_p2_i64 as u128,
            legacy_prog_pct: ind_rule_i64(
                data,
                luts,
                "/industry_daily/legacy_progress_milestone_pct",
                "/shipbuilding/workshops_and_yards/staging_and_salvage/legacy_progress_milestone_pct",
                50,
            )
            .max(1) as u128,
            completed_rel_cap_bp: ind_rule_i64(
                data,
                luts,
                "/industry_daily/completed_ship_reliability_cap_bp",
                "/shipbuilding/workshops_and_yards/staging_and_salvage/completed_ship_reliability_cap_bp",
                9_950,
            )
            .max(5_000) as u32,
            deck_default_integrity_bp: ind_rule_i64(
                data,
                luts,
                "/industry_daily/deck_init_default_integrity_bp",
                "/shipbuilding/workshops_and_yards/staging_and_salvage/deck_init_default_integrity_bp",
                45_000,
            )
            .max(1),
            house_retreat_bp: ind_rule_i64(
                data,
                luts,
                "/industry_daily/house_private_fleet_retreat_bp",
                "/shipbuilding/workshops_and_yards/staging_and_salvage/house_private_fleet_retreat_bp",
                3_000,
            )
            .max(0) as u32,
            house_infra_add_bp: ind_rule_i64(
                data,
                luts,
                "/industry_daily/house_civilian_ship_infra_bonus_bp",
                "/shipbuilding/workshops_and_yards/staging_and_salvage/house_civilian_ship_infra_bonus_bp",
                550,
            )
            .max(0) as u32,
            house_infra_cap_bp: ind_rule_i64(
                data,
                luts,
                "/industry_daily/house_civilian_ship_infra_cap_bp",
                "/shipbuilding/workshops_and_yards/staging_and_salvage/house_civilian_ship_infra_cap_bp",
                22_000,
            )
            .max(0) as u32,
            contract_overdue_grace_days: ind_rule_i64(
                data,
                luts,
                "/industry_daily/contract_overdue_grace_days",
                "/shipbuilding/workshops_and_yards/staging_and_salvage/contract_overdue_grace_days",
                30,
            )
            .max(0) as u64,
            default_forfeit_salvage_bp: ind_rule_i64(
                data,
                luts,
                "/industry_daily/default_forfeit_salvage_bp",
                "/shipbuilding/workshops_and_yards/staging_and_salvage/default_forfeit_salvage_bp",
                4_000,
            ),
        }
    }

    #[inline]
    fn from_world(world: &WorldV2) -> Arc<Self> {
        use super::policy_host::DerivedRules;
        thread_local! {
            static LAST: std::cell::RefCell<Option<DerivedRules<IndustryDailyParams>>> =
                const { std::cell::RefCell::new(None) };
        }
        LAST.with(|cached| DerivedRules::load(cached, world, Self::from_bundle))
    }

    #[inline]
    fn staff_need(&self, corp: &CorpState) -> i64 {
        let yard_staff: i64 = if corp.assembly_yards.is_empty() {
            (corp.shipyard_bays.max(1) as i64) * self.legacy_per_bay
        } else {
            corp.assembly_yards
                .values()
                .map(|y| (y.berths as i64) * self.yard_workforce_per_berth[yard_scale_idx(y.scale)])
                .sum()
        };
        let workshop_staff: i64 = corp
            .workshops
            .values()
            .map(|w| {
                let extra = (w.level.saturating_sub(1)) as i64;
                match w.line_mode {
                    ProductionLineMode::OemOutsource => self.oem_workshop_staff,
                    ProductionLineMode::FlexibleJobShop => {
                        self.flex_base_staff + extra * self.flex_step_staff
                    }
                    ProductionLineMode::DedicatedFlowLine => {
                        self.flow_base_staff + extra * self.flow_step_staff
                    }
                }
            })
            .sum();
        (yard_staff + workshop_staff).max(self.min_total_corp_staff)
    }

    #[inline]
    fn workshop_effective_daily_labor(
        &self,
        corp: &CorpState,
        workshop: &WorkshopLineState,
        wf_eff_bp: u32,
    ) -> u32 {
        let lvl = workshop.level.max(1) as i64;
        let lvl_mult_bp = 10_000 + (lvl - 1) * self.workshop_level_labor_step_bp;
        let shift_bp: i64 = if corp.overtime_shift {
            self.overtime_shift_labor_mult_bp
        } else {
            10_000
        };
        let doc_bp: i64 = if corp.doctrine == CorpDoctrine::VerticalTitan {
            self.vertical_titan_workshop_mult_bp
        } else {
            10_000
        };
        let tool_bp: i64 = if matches!(workshop.id.as_str(), "structures_shop" | "ordnance_shop")
            && corp.unlocked_tooling.contains("imp_weld_phased_qa")
        {
            self.weld_qa_workshop_mult_bp
        } else if matches!(workshop.id.as_str(), "electronics_shop" | "thermal_shop")
            && corp.unlocked_tooling.contains("imp_cryo_reclaim_loop")
        {
            self.cryo_reclaim_workshop_mult_bp
        } else {
            10_000
        };
        (round_div_i128(
            round_div_i128(
                (workshop.base_daily_labor.max(self.min_workshop_base_daily_labor) as i128)
                    * (lvl_mult_bp * shift_bp) as i128,
                100_000_000,
            ) * (doc_bp * tool_bp * (wf_eff_bp as i64)) as i128,
            1_000_000_000_000,
        ) as u32)
            .max(self.min_workshop_effective_daily_labor)
    }

    #[inline]
    fn yard_effective_daily_labor(
        &self,
        corp: &CorpState,
        scale: YardScale,
        wf_eff_bp: u32,
    ) -> u32 {
        let base = corp
            .assembly_yards
            .get(&scale)
            .map(|y| y.daily_labor_per_berth)
            .unwrap_or(self.yard_base_daily_labor[yard_scale_idx(scale)]);
        let shift_bp: i64 = if corp.overtime_shift {
            self.overtime_shift_labor_mult_bp
        } else {
            10_000
        };
        let jig_bp: i64 = if corp.unlocked_tooling.contains("imp_quick_jig") {
            self.quick_jig_yard_daily_mult_bp
        } else {
            10_000
        };
        (round_div_i128(
            (base.max(self.min_yard_base_daily_labor) as i128)
                * (shift_bp * jig_bp * (wf_eff_bp as i64)) as i128,
            1_000_000_000_000,
        ) as u32)
            .max(self.min_yard_effective_daily_labor)
    }

    #[inline]
    fn all_yard_daily_labor(&self, corp: &CorpState, wf_eff_bp: u32) -> [u32; 3] {
        [
            self.yard_effective_daily_labor(corp, YardScale::Small, wf_eff_bp),
            self.yard_effective_daily_labor(corp, YardScale::Medium, wf_eff_bp),
            self.yard_effective_daily_labor(corp, YardScale::Capital, wf_eff_bp),
        ]
    }
}

fn compute_corp_workforce_efficiency_bp_with_params(
    world: &WorldV2,
    params: &IndustryDailyParams,
    corp: &CorpState,
) -> u32 {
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

    let corp_staff_need = params.staff_need(corp);
    let survival_floor = (pool.total_persons() * params.planet_survival_floor_bp) / 10_000;
    let available = (pool.civilian_persons - survival_floor).max(0);
    let combined: i64 = world
        .corps
        .values()
        .filter(|c| c.host_polity_id == corp.host_polity_id && c.hq_system_id == corp.hq_system_id)
        .map(|c| params.staff_need(c))
        .sum();
    let avail_industrial =
        (available as i128 * corp_staff_need as i128 / combined.max(corp_staff_need) as i128) as i64;

    if avail_industrial >= corp_staff_need {
        10_000
    } else {
        (((avail_industrial as i128 * 10_000) / (corp_staff_need.max(1) as i128)).clamp(0, 10_000))
            as u32
    }
}

pub fn staff_need_with_bundle(
    data: &CompiledV2Data,
    luts: Option<&BakedLutBank>,
    corp: &CorpState,
) -> i64 {
    let legacy_per_bay = ind_rule_i64(
        data,
        luts,
        "/industry_daily/legacy_staff_per_bay",
        "/shipbuilding/workshops_and_yards/workforce_staffing/legacy_staff_per_bay",
        105,
    );
    let oem_staff = ind_rule_i64(
        data,
        luts,
        "/industry_daily/oem_workshop_staff",
        "/shipbuilding/workshops_and_yards/workforce_staffing/oem_workshop_staff",
        8,
    );
    let flex_base = ind_rule_i64(
        data,
        luts,
        "/industry_daily/flexible_base_staff",
        "/shipbuilding/workshops_and_yards/workforce_staffing/flexible_base_staff",
        28,
    );
    let flex_step = ind_rule_i64(
        data,
        luts,
        "/industry_daily/flexible_per_extra_level_staff",
        "/shipbuilding/workshops_and_yards/workforce_staffing/flexible_per_extra_level_staff",
        12,
    );
    let flow_base = ind_rule_i64(
        data,
        luts,
        "/industry_daily/flow_line_base_staff",
        "/shipbuilding/workshops_and_yards/workforce_staffing/flow_line_base_staff",
        36,
    );
    let flow_step = ind_rule_i64(
        data,
        luts,
        "/industry_daily/flow_line_per_extra_level_staff",
        "/shipbuilding/workshops_and_yards/workforce_staffing/flow_line_per_extra_level_staff",
        16,
    );
    let min_staff = ind_rule_i64(
        data,
        luts,
        "/industry_daily/min_total_corp_staff",
        "/shipbuilding/workshops_and_yards/workforce_staffing/min_total_corp_staff",
        120,
    );

    let yard_staff: i64 = if corp.assembly_yards.is_empty() {
        (corp.shipyard_bays.max(1) as i64) * legacy_per_bay
    } else {
        corp.assembly_yards
            .values()
            .map(|y| (y.berths as i64) * yard_scale_spec_with_data(data, y.scale).2)
            .sum()
    };
    let workshop_staff: i64 = corp
        .workshops
        .values()
        .map(|w| {
            let extra = (w.level.saturating_sub(1)) as i64;
            match w.line_mode {
                ProductionLineMode::OemOutsource => oem_staff,
                ProductionLineMode::FlexibleJobShop => flex_base + extra * flex_step,
                ProductionLineMode::DedicatedFlowLine => flow_base + extra * flow_step,
            }
        })
        .sum();
    (yard_staff + workshop_staff).max(min_staff)
}

pub fn staff_need(corp: &CorpState) -> i64 {
    staff_need_with_bundle(
        CompiledV2Data::official_base_static(),
        Some(&crate::v2::policy_host::official_base_luts()),
        corp,
    )
}

/// Re-anchored local HQ planet workforce staffing ratio (`0..=10000 bp`) across 3 Scaled Yards + 7 Workshops (M7).
pub fn compute_corp_workforce_efficiency_bp(world: &WorldV2, corp: &CorpState) -> u32 {
    let params = IndustryDailyParams::from_world(world);
    compute_corp_workforce_efficiency_bp_with_params(world, &params, corp)
}

/// Compute effective daily labor output of a specific component workshop (`DailyLuaCalls == 0` via `baked_industry.lua`).
pub fn workshop_effective_daily_labor_with_bundle(
    data: &CompiledV2Data,
    luts: Option<&BakedLutBank>,
    corp: &CorpState,
    workshop: &WorkshopLineState,
    wf_eff_bp: u32,
) -> u32 {
    let lvl = workshop.level.max(1) as i64;
    let lvl_step_bp = ind_rule_i64(
        data,
        luts,
        "/industry_daily/workshop_level_labor_step_bp",
        "/shipbuilding/workshops_and_yards/workshop_level_labor_step_bp",
        5_000,
    );
    let overtime_bp = ind_rule_i64(
        data,
        luts,
        "/industry_daily/overtime_shift_labor_mult_bp",
        "/shipbuilding/workshops_and_yards/overtime_shift_labor_mult_bp",
        16_000,
    );
    let vtitan_bp = ind_rule_i64(
        data,
        luts,
        "/industry_daily/vertical_titan_workshop_mult_bp",
        "/shipbuilding/workshops_and_yards/vertical_titan_workshop_mult_bp",
        11_500,
    );
    let weld_bp = ind_rule_i64(
        data,
        luts,
        "/industry_daily/weld_qa_workshop_mult_bp",
        "/shipbuilding/workshops_and_yards/weld_qa_workshop_mult_bp",
        12_000,
    );
    let cryo_bp = ind_rule_i64(
        data,
        luts,
        "/industry_daily/cryo_reclaim_workshop_mult_bp",
        "/shipbuilding/workshops_and_yards/cryo_reclaim_workshop_mult_bp",
        12_500,
    );
    let min_base = ind_rule_i64(
        data,
        luts,
        "/industry_daily/min_workshop_base_daily_labor",
        "/shipbuilding/workshops_and_yards/min_workshop_base_daily_labor",
        8,
    )
    .max(1) as u32;
    let min_eff = ind_rule_i64(
        data,
        luts,
        "/industry_daily/min_workshop_effective_daily_labor",
        "/shipbuilding/workshops_and_yards/min_workshop_effective_daily_labor",
        4,
    )
    .max(1) as u32;

    let lvl_mult_bp = 10_000 + (lvl - 1) * lvl_step_bp;
    let shift_bp: i64 = if corp.overtime_shift {
        overtime_bp
    } else {
        10_000
    };
    let doc_bp: i64 = if corp.doctrine == CorpDoctrine::VerticalTitan {
        vtitan_bp
    } else {
        10_000
    };
    let tool_bp: i64 = if matches!(workshop.id.as_str(), "structures_shop" | "ordnance_shop")
        && corp.unlocked_tooling.contains("imp_weld_phased_qa")
    {
        weld_bp
    } else if matches!(workshop.id.as_str(), "electronics_shop" | "thermal_shop")
        && corp.unlocked_tooling.contains("imp_cryo_reclaim_loop")
    {
        cryo_bp
    } else {
        10_000
    };
    (round_div_i128(
        round_div_i128(
            (workshop.base_daily_labor.max(min_base) as i128) * (lvl_mult_bp * shift_bp) as i128,
            100_000_000,
        ) * (doc_bp * tool_bp * (wf_eff_bp as i64)) as i128,
        1_000_000_000_000,
    ) as u32)
        .max(min_eff)
}

pub fn workshop_effective_daily_labor(
    corp: &CorpState,
    workshop: &WorkshopLineState,
    wf_eff_bp: u32,
) -> u32 {
    workshop_effective_daily_labor_with_bundle(
        CompiledV2Data::official_base_static(),
        Some(&crate::v2::policy_host::official_base_luts()),
        corp,
        workshop,
        wf_eff_bp,
    )
}

/// Compute effective daily assembly labor output of a single berth in `scale` (`DailyLuaCalls == 0`).
pub fn yard_effective_daily_labor_with_bundle(
    data: &CompiledV2Data,
    luts: Option<&BakedLutBank>,
    corp: &CorpState,
    scale: YardScale,
    wf_eff_bp: u32,
) -> u32 {
    let base = corp
        .assembly_yards
        .get(&scale)
        .map(|y| y.daily_labor_per_berth)
        .unwrap_or_else(|| yard_scale_spec_with_data(data, scale).1);
    let overtime_bp = ind_rule_i64(
        data,
        luts,
        "/industry_daily/overtime_shift_labor_mult_bp",
        "/shipbuilding/workshops_and_yards/overtime_shift_labor_mult_bp",
        16_000,
    );
    let quick_jig_bp = ind_rule_i64(
        data,
        luts,
        "/industry_daily/quick_jig_yard_daily_mult_bp",
        "/shipbuilding/workshops_and_yards/quick_jig_yard_daily_mult_bp",
        11_500,
    );
    let min_base = ind_rule_i64(
        data,
        luts,
        "/industry_daily/min_yard_base_daily_labor",
        "/shipbuilding/workshops_and_yards/min_yard_base_daily_labor",
        10,
    )
    .max(1) as u32;
    let min_eff = ind_rule_i64(
        data,
        luts,
        "/industry_daily/min_yard_effective_daily_labor",
        "/shipbuilding/workshops_and_yards/min_yard_effective_daily_labor",
        6,
    )
    .max(1) as u32;

    let shift_bp: i64 = if corp.overtime_shift {
        overtime_bp
    } else {
        10_000
    };
    let jig_bp: i64 = if corp.unlocked_tooling.contains("imp_quick_jig") {
        quick_jig_bp
    } else {
        10_000
    };
    (round_div_i128(
        (base.max(min_base) as i128) * (shift_bp * jig_bp * (wf_eff_bp as i64)) as i128,
        1_000_000_000_000,
    ) as u32)
        .max(min_eff)
}

pub fn yard_effective_daily_labor(corp: &CorpState, scale: YardScale, wf_eff_bp: u32) -> u32 {
    yard_effective_daily_labor_with_bundle(
        CompiledV2Data::official_base_static(),
        Some(&crate::v2::policy_host::official_base_luts()),
        corp,
        scale,
        wf_eff_bp,
    )
}

/// Unified build feasibility planner (`M2`) used by RFQ bidding, Requisitions, Noble Deals & AI.
/// Returns `(can_start_now, estimated_days_for_quantity, summary)`.
pub fn plan_feasible_build(
    world: &WorldV2,
    corp_id: &str,
    hull_class: HullClass,
    quantity: u32,
) -> (bool, u32, String) {
    let data = world.data();
    let unknown_days = data.u32_at(
        "/shipbuilding/workshops_and_yards/maturity_and_quote/feasible_unknown_days",
        999,
    );
    let Some(corp) = world.corps.get(corp_id) else {
        return (false, unknown_days, "未知公司".into());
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
            unknown_days,
            format!("尚未建成「{}」（需先扩建对应规模总装厂）", scale.label_zh()),
        );
    }
    let active_on_scale = corp
        .shipyard_jobs
        .iter()
        .filter(|j| j.yard_scale.unwrap_or(scale) == scale)
        .count() as u32;
    let wf_eff = compute_corp_workforce_efficiency_bp(world, corp);
    let daily_h = yard_effective_daily_labor_with_bundle(data, world.try_luts(), corp, scale, wf_eff);
    let (_, _, _, _, _, base_labor, _, _, _) = hull_frame_constants_with_data(data, hull_class);
    let ts_min = data.u32_at(
        "/shipbuilding/workshops_and_yards/maturity_and_quote/time_scale_min_bp",
        500,
    );
    let ts_max = data.u32_at(
        "/shipbuilding/workshops_and_yards/maturity_and_quote/time_scale_max_bp",
        30_000,
    );
    let min_scaled = u64::from(data.u32_at(
        "/shipbuilding/workshops_and_yards/maturity_and_quote/feasible_min_scaled_labor",
        60,
    ));
    let overhead_labor = data.u32_at(
        "/shipbuilding/workshops_and_yards/maturity_and_quote/feasible_overhead_labor",
        120,
    );
    let min_single_days = data.u32_at(
        "/shipbuilding/workshops_and_yards/maturity_and_quote/feasible_min_single_days",
        7,
    );
    let buffer_days = data.u32_at(
        "/shipbuilding/workshops_and_yards/maturity_and_quote/feasible_buffer_days",
        4,
    );
    let time_scale_bp = world.rules_cfg.ship_build_time_scale_bp.clamp(ts_min, ts_max) as u64;
    let scaled_labor = ((base_labor as u64) * time_scale_bp / 10_000).max(min_scaled) as u32;
    let est_single_days =
        ((scaled_labor + overhead_labor) / daily_h.max(1)).max(min_single_days) + buffer_days;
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
pub fn configure_production_line(
    world: &mut WorldV2,
    corp_id: &str,
    workshop_id: &str,
    line_mode: ProductionLineMode,
    specialized_process: &str,
    assigned_component_ids: Vec<String>,
) -> Result<String, CoreError> {
    let rules_data = world.data_arc();
    let norm_id = normalize_workshop_id_with_data(world.data(), workshop_id).to_string();
    let retool_cost_cr = world.data().workshops_and_yards.retool_flow_line_cost_cr;
    let retool_days = world.data().workshops_and_yards.retool_flow_line_days;
    let sku_cap_per_lvl = world
        .data()
        .u32_at("/shipbuilding/workshops_and_yards/workshop_sku_cap_per_level", 2)
        .max(1) as usize;
    let rng_secret = world.rng_secret.clone();
    let migration_data = world.data_arc();

    let (host_pid, w_name, needs_retool_fee, clean_ids) = {
        let corp = world
            .corps
            .get_mut(corp_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到公司: {corp_id}")))?;
        migrate_corp_v23_with_data(&migration_data, corp, &rng_secret);

        if !crate::v2::corp_science::is_process_unlocked_with_data(&rules_data, &corp.science, &corp.unlocked_tags, specialized_process) {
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
        let cap = (w.level as usize).max(1) * sku_cap_per_lvl;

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
        let fee = Milli::from_int(retool_cost_cr);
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
                retool_days
            } else {
                0
            };
        }
    }

    let mode_zh = match line_mode {
        ProductionLineMode::DedicatedFlowLine => {
            if needs_retool_fee {
                format!(
                    "专精流水线（锁 {} 款 SKU，换线费 {retool_cost_cr} 信用，{retool_days} 日磨合后享专精减料减工时）",
                    clean_ids.len()
                )
            } else {
                format!("专精流水线（锁 {} 款 SKU）", clean_ids.len())
            }
        }
        ProductionLineMode::FlexibleJobShop => "柔性定制工坊（通用认证件，零换线冷却）".to_string(),
        ProductionLineMode::OemOutsource => "外包采购接口（大幅降月运维与用工，标准件绕开车间排队外包供应）".to_string(),
    };
    Ok(format!(
        "车间「{w_name}」产线已配置为：{mode_zh} · 专精工艺 `{specialized_process}`"
    ))
}

/// Upgrade one of the 7 dedicated Component Workshops via `workshops_and_quotes.lua::compute_workshop_upgrade`.
pub fn upgrade_workshop(
    world: &mut WorldV2,
    corp_id: &str,
    workshop_id: &str,
) -> Result<String, CoreError> {
    let norm_id = normalize_workshop_id_with_data(world.data(), workshop_id).to_string();
    let rng_secret = world.rng_secret.clone();
    let migration_data = world.data_arc();
    let (cur_lvl, w_name) = {
        let corp = world
            .corps
            .get_mut(corp_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到公司: {corp_id}")))?;
        migrate_corp_v23_with_data(&migration_data, corp, &rng_secret);
        let w = corp
            .workshops
            .get(&norm_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("未知组件车间: {workshop_id}")))?;
        (w.level, w.name.clone())
    };

    let up_ctx = serde_json::json!({ "current_level": i64::from(cur_lvl) });
    let up_res = crate::v2::policy_host::eval_world_lua_policy(
        world,
        "shipbuilding/workshops_and_quotes.lua",
        "compute_workshop_upgrade",
        &up_ctx,
    )?;
    if !up_res.get("ok").and_then(|v| v.as_bool()).unwrap_or(false) {
        let max_lvl = up_res
            .get("max_level")
            .and_then(|v| v.as_i64())
            .unwrap_or(4);
        return Err(CoreError::InvalidAction(format!(
            "「{w_name}」已达最高等级 Lv.{max_lvl}"
        )));
    }
    let next_lvl = up_res["next_level"]
        .as_i64()
        .unwrap_or(i64::from(cur_lvl + 1)) as u8;
    let cost = Milli(up_res["cost_milli"].as_i64().unwrap_or(480_000));
    let depr_months = up_res["depreciation_months"].as_i64().unwrap_or(24).max(1) as u32;
    let monthly_depr = Milli(
        up_res["monthly_depreciation_milli"]
            .as_i64()
            .unwrap_or(cost.raw() / i64::from(depr_months)),
    );
    work_orders::queue(
        world,
        corp_id,
        Infra::WorkshopUpgrade {
            workshop_id: norm_id,
            target_level: next_lvl,
        },
        format!("{w_name} 扩建至 Lv.{next_lvl}"),
        cost,
        depr_months,
        monthly_depr,
        BTreeMap::new(),
    )
}

/// Capitalize and construct 1 new Final Assembly Yard berth of a specific `YardScale` (`Small / Medium / Capital`).
pub fn expand_assembly_yard(
    world: &mut WorldV2,
    corp_id: &str,
    scale: YardScale,
) -> Result<String, CoreError> {
    let rng_secret = world.rng_secret.clone();
    let migration_data = world.data_arc();
    let (expand_capex_cr, _, _, _, max_berths) = yard_scale_spec_with_data(world.data(), scale);
    let depr_months = world
        .data()
        .workshops_and_yards
        .capex_depreciation_months
        .max(1);
    {
        let corp = world
            .corps
            .get_mut(corp_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到公司: {corp_id}")))?;
        migrate_corp_v23_with_data(&migration_data, corp, &rng_secret);
        let cur = corp
            .assembly_yards
            .get(&scale)
            .map(|y| y.berths)
            .unwrap_or(0);
        if cur >= max_berths {
            return Err(CoreError::InvalidAction(format!(
                "「{}」泊位已达上限 ({cur}/{max_berths})",
                scale.label_zh(),
            )));
        }
    }
    let capex = Milli::from_int(expand_capex_cr);
    work_orders::queue(
        world,
        corp_id,
        Infra::AssemblyYardExpand { scale },
        format!("扩建{}泊位", scale.label_zh()),
        capex,
        depr_months,
        Milli(capex.raw() / i64::from(depr_months)),
        BTreeMap::new(),
    )
}

/// Unlock an industrial workshop/drydock tooling utility improvement via JIT material ordering (zero hoarding!).
pub fn unlock_tooling_improvement(
    world: &mut WorldV2,
    corp_id: &str,
    tooling_id: &str,
) -> Result<String, CoreError> {
    let entry = world
        .data()
        .workshops_and_yards
        .tooling_catalog
        .iter()
        .find(|e| e.id == tooling_id)
        .cloned()
        .ok_or_else(|| CoreError::InvalidAction(format!("未知工装改造项: {tooling_id}")))?;
    let depr_months = world
        .data()
        .workshops_and_yards
        .capex_depreciation_months
        .max(1);

    {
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
    }
    let mut mat_demands = BTreeMap::new();
    mat_demands.insert(
        entry.material_id.clone(),
        Milli::from_int(entry.material_qty),
    );
    let (_, est_mat, _) = vic3_economy::jit_quote_materials_batch(
        world,
        corp_id,
        &mat_demands,
        JitProcurementChannel::AutoCheapest,
        None,
    )?;
    let cash_cost = Milli::from_int(entry.cash_cost_cr);
    let bal = world.ledger.balance(&AccountId::Corp(corp_id.to_string()));
    if bal < cash_cost + est_mat {
        return Err(CoreError::InvalidAction(format!(
            "工装改造资金不足：工程费 {} + 实时材料费 {}，当前余额 {}",
            fmt_milli(cash_cost),
            fmt_milli(est_mat),
            fmt_milli(bal)
        )));
    }

    work_orders::queue(
        world,
        corp_id,
        Infra::ToolingInstall {
            tooling_id: tooling_id.into(),
        },
        format!("安装{}", entry.name),
        cash_cost,
        depr_months,
        Milli(cash_cost.raw() / i64::from(depr_months)),
        mat_demands,
    )
}

/// Clone an existing blueprint into `Block N+1` with optional slot upgrades (enabling bespoke Medium/Capital lineage!).
pub fn clone_blueprint_block(
    world: &mut WorldV2,
    corp_id: &str,
    source_blueprint_id: &str,
    new_name: String,
    slot_overrides: Vec<BlueprintSlotInstallV2>,
) -> Result<String, CoreError> {
    let rules_data = world.data_arc();
    let clean_name = new_name.trim();
    if clean_name.is_empty() {
        return Err(CoreError::InvalidAction("新改型蓝图名称不能为空".into()));
    }
    let rng_secret = world.rng_secret.clone();
    let migration_data = world.data_arc();
    if let Some(c) = world.corps.get_mut(corp_id) {
        migrate_corp_v23_with_data(&migration_data, c, &rng_secret);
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
        let layout = hull_slot_layout_with_data(world.data(), src.hull_class);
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
            let eval = crate::v2::ship_blocks::evaluate_macro_block_layout_with_data(
                &rules_data,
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
            let data_arc = world.data_arc();
            let sp = evaluate_modular_blueprint_specs_with_data(
                &data_arc,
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

#[derive(Clone, Copy)]
struct BakedQuoteTermsCfg {
    max_series_steps: i64,
    small_surcharge_step_bp: i64,
    min_ref_milli: i64,
    min_shop_labor: i64,
    flex_markup_bp: i64,
    flex_labor_bp: i64,
    flow_labor_bp: i64,
    flow_mat_bp: i64,
    oem_out_markup_bp: i64,
    oem_prop_markup_bp: i64,
    oem_prop_labor_bp: i64,
    fb_daily: i64,
    min_hits: i64,
    proc_bonus_bp: i64,
    jig_bp: i64,
    doc_bp: i64,
    time_scale_min_bp: i64,
    time_scale_max_bp: i64,
    min_scaled_labor: i64,
    max_saved_div: i64,
    min_eff_labor: i64,
    min_asm_days: i64,
    min_adj_bom_milli: i64,
}

impl BakedQuoteTermsCfg {
    fn from_bundle(
        data: &CompiledV2Data,
        luts: Option<&sc_v2_data::ops::lut::BakedLutBank>,
    ) -> Self {
        let qcfg = luts.and_then(|l| l.rule_at("/industry_daily/quote_terms"));
        let gi = |k: &str, data_ptr: &str, fb: i64| -> i64 {
            let df = data.i64_at(data_ptr, fb);
            qcfg.and_then(|v| v.get(k))
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(df)
        };
        Self {
            max_series_steps: gi(
                "max_series_steps",
                "/shipbuilding/workshops_and_yards/maturity_and_quote/max_series_steps",
                10,
            ),
            small_surcharge_step_bp: gi(
                "small_series_surcharge_step_bp",
                "/shipbuilding/workshops_and_yards/maturity_and_quote/small_series_surcharge_step_bp",
                300,
            ),
            min_ref_milli: gi(
                "component_min_ref_value_cr",
                "/shipbuilding/workshops_and_yards/maturity_and_quote/component_min_ref_value_cr",
                5,
            )
            .saturating_mul(1_000),
            min_shop_labor: gi(
                "min_component_shop_labor_hours",
                "/shipbuilding/workshops_and_yards/maturity_and_quote/min_component_shop_labor_hours",
                1,
            ),
            flex_markup_bp: gi(
                "flexible_job_shop_markup_bp",
                "/shipbuilding/workshops_and_yards/flexible_job_shop_markup_bp",
                10_800,
            ),
            flex_labor_bp: gi(
                "flexible_job_shop_labor_mult_bp",
                "/shipbuilding/workshops_and_yards/flexible_job_shop_labor_mult_bp",
                10_000,
            ),
            flow_labor_bp: gi(
                "flow_line_labor_mult_bp",
                "/shipbuilding/workshops_and_yards/flow_line_labor_mult_bp",
                7_500,
            ),
            flow_mat_bp: gi(
                "flow_line_material_mult_bp",
                "/shipbuilding/workshops_and_yards/flow_line_material_mult_bp",
                9_200,
            ),
            oem_out_markup_bp: gi(
                "oem_outsource_markup_bp",
                "/shipbuilding/workshops_and_yards/oem_outsource_markup_bp",
                12_500,
            ),
            oem_prop_markup_bp: gi(
                "oem_proprietary_markup_bp",
                "/shipbuilding/workshops_and_yards/oem_proprietary_markup_bp",
                14_500,
            ),
            oem_prop_labor_bp: gi(
                "oem_proprietary_labor_mult_bp",
                "/shipbuilding/workshops_and_yards/oem_proprietary_labor_mult_bp",
                11_500,
            ),
            fb_daily: gi(
                "fallback_workshop_daily_labor",
                "/shipbuilding/workshops_and_yards/fallback_workshop_daily_labor",
                10,
            ),
            min_hits: gi(
                "process_match_min_hits",
                "/shipbuilding/workshops_and_yards/maturity_and_quote/process_match_min_hits",
                2,
            ),
            proc_bonus_bp: gi(
                "process_match_labor_mult_bp",
                "/shipbuilding/workshops_and_yards/process_match_labor_mult_bp",
                9_000,
            ),
            jig_bp: gi(
                "quick_jig_labor_mult_bp",
                "/shipbuilding/workshops_and_yards/quick_jig_labor_mult_bp",
                9_200,
            ),
            doc_bp: gi(
                "defense_prime_labor_mult_bp",
                "/shipbuilding/workshops_and_yards/defense_prime_labor_mult_bp",
                9_000,
            ),
            time_scale_min_bp: gi(
                "time_scale_min_bp",
                "/shipbuilding/workshops_and_yards/maturity_and_quote/time_scale_min_bp",
                500,
            ),
            time_scale_max_bp: gi(
                "time_scale_max_bp",
                "/shipbuilding/workshops_and_yards/maturity_and_quote/time_scale_max_bp",
                30_000,
            ),
            min_scaled_labor: gi(
                "min_scaled_bp_labor_hours",
                "/shipbuilding/workshops_and_yards/maturity_and_quote/min_scaled_bp_labor_hours",
                40,
            ),
            max_saved_div: gi(
                "max_labor_saved_divisor",
                "/shipbuilding/workshops_and_yards/maturity_and_quote/max_labor_saved_divisor",
                3,
            )
            .max(1),
            min_eff_labor: gi(
                "min_effective_labor_hours",
                "/shipbuilding/workshops_and_yards/maturity_and_quote/min_effective_labor_hours",
                30,
            ),
            min_asm_days: gi(
                "min_assembly_days",
                "/shipbuilding/workshops_and_yards/maturity_and_quote/min_assembly_days",
                3,
            ),
            min_adj_bom_milli: data.i64_at(
                "/shipbuilding/workshops_and_yards/maturity_and_quote/min_adjusted_bom_qty_milli",
                500,
            ),
        }
    }

    #[inline]
    fn load(
        data: &CompiledV2Data,
        luts: Option<&sc_v2_data::ops::lut::BakedLutBank>,
    ) -> Self {
        let luts_ptr = luts.map(|l| l as *const _ as usize).unwrap_or(0);
        thread_local! {
            static CACHE: std::cell::RefCell<Option<(String, usize, BakedQuoteTermsCfg)>> =
                const { std::cell::RefCell::new(None) };
        }
        CACHE.with(|slot| {
            if let Some((ref bh, lp, cfg)) = *slot.borrow() {
                if lp == luts_ptr && bh == &data.bundle_hash {
                    return cfg;
                }
            }
            let cfg = Self::from_bundle(data, luts);
            *slot.borrow_mut() = Some((data.bundle_hash.clone(), luts_ptr, cfg));
            cfg
        })
    }
}

struct NativeQuoteCompInput<'a> {
    comp_id: &'a str,
    comp_name: &'a str,
    cat: ComponentCategory,
    shop_id: &'static str,
    mode: ProductionLineMode,
    locked_here: bool,
    retool_active: bool,
    proc_matches: bool,
    is_baseline_gen0: bool,
    comp_ref_val_milli: i64,
    unit_labor_hours: i64,
    quantity: u32,
    unit_bom: &'a BTreeMap<String, Milli>,
}

struct NativeQuoteTermsOut {
    component_lines: Vec<ComponentQuoteLineV2>,
    total_oem_surcharge: Milli,
    workshop_wait_days: u32,
    bottleneck_workshop_id: Option<String>,
    process_match_bonus: bool,
    effective_labor_hours: u32,
    assembly_days: u32,
    estimated_build_days: u32,
}

#[allow(clippy::too_many_arguments)]
fn evaluate_ship_quote_terms_baked_native(
    cfg: &BakedQuoteTermsCfg,
    is_small: bool,
    built_count: i64,
    series_learning_bp: i64,
    bp_labor_hours: i64,
    ship_build_time_scale_bp: i64,
    has_quick_jig: bool,
    is_defense_prime_contract: bool,
    yard_daily: i64,
    comps: &[NativeQuoteCompInput<'_>],
    shop_backlogs: &BTreeMap<&'static str, u32>,
    shop_daily_labors: &BTreeMap<&'static str, i64>,
    adjusted_bom: &mut BTreeMap<String, Milli>,
) -> NativeQuoteTermsOut {
    use sc_v2_data::ops::math::{clamp_i64, mul_bp, mul_div_round};

    let capped_built = built_count.max(0).min(cfg.max_series_steps);
    let series_surcharge_mult_bp = if is_small {
        10_000 - capped_built * cfg.small_surcharge_step_bp
    } else {
        10_000
    };

    let mut new_shop_labor: BTreeMap<&'static str, i64> = BTreeMap::new();
    let mut total_oem_surcharge_milli = 0i64;
    let mut total_labor_saved = 0i64;
    let mut process_match_hits = 0i64;
    let mut raw_lines: Vec<(&'static str, i64, i64, i64, i64)> = Vec::with_capacity(comps.len());

    for c in comps {
        if c.proc_matches {
            process_match_hits += 1;
        }
        let unit_ref = c.comp_ref_val_milli.max(cfg.min_ref_milli);
        let (source_kind, surcharge_bp, labor_save_bp, mat_disc_bp, shop_labor_bp, uses_queue) =
            match c.mode {
                ProductionLineMode::DedicatedFlowLine if c.locked_here && !c.retool_active => (
                    "inhouse_dedicated_line",
                    0,
                    10_000 - cfg.flow_labor_bp,
                    10_000 - cfg.flow_mat_bp,
                    cfg.flow_labor_bp,
                    true,
                ),
                ProductionLineMode::OemOutsource if c.is_baseline_gen0 => (
                    "external_oem",
                    cfg.oem_out_markup_bp - 10_000,
                    0,
                    0,
                    0,
                    false,
                ),
                ProductionLineMode::OemOutsource => (
                    "artisan_prototype_batch",
                    cfg.oem_prop_markup_bp - 10_000,
                    0,
                    0,
                    cfg.oem_prop_labor_bp,
                    true,
                ),
                _ => (
                    "inhouse_flexible_line",
                    cfg.flex_markup_bp - 10_000,
                    10_000 - cfg.flex_labor_bp,
                    0,
                    cfg.flex_labor_bp,
                    true,
                ),
            };

        let qty = i64::from(c.quantity).max(1);
        let unit_surcharge = mul_bp(mul_bp(unit_ref, surcharge_bp), series_surcharge_mult_bp);
        let subtotal_surcharge = unit_surcharge * qty;
        total_oem_surcharge_milli += subtotal_surcharge;

        let raw_comp_labor = c.unit_labor_hours * qty;
        let labor_saved = (raw_comp_labor * labor_save_bp) / 10_000;
        total_labor_saved += labor_saved;

        let mut shop_labor = 0i64;
        if uses_queue {
            shop_labor = ((raw_comp_labor * shop_labor_bp) / 10_000).max(cfg.min_shop_labor);
            *new_shop_labor.entry(c.shop_id).or_insert(0) += shop_labor;
        }
        if mat_disc_bp > 0 {
            for (res, &u_q) in c.unit_bom {
                if let Some(entry) = adjusted_bom.get_mut(res) {
                    let disc = Milli(u_q.raw() * qty).mul_bp_floor(mat_disc_bp);
                    *entry = (*entry - disc).max(Milli(cfg.min_adj_bom_milli));
                }
            }
        }
        raw_lines.push((
            source_kind,
            unit_surcharge,
            subtotal_surcharge,
            labor_saved,
            shop_labor,
        ));
    }

    let mut shop_waits: BTreeMap<&'static str, u32> = BTreeMap::new();
    let mut workshop_wait_days = 0i64;
    let mut bottleneck_workshop_id: Option<String> = None;
    for (&shop_id, &add_labor) in &new_shop_labor {
        let existing_q = i64::from(shop_backlogs.get(shop_id).copied().unwrap_or(0));
        let daily = shop_daily_labors
            .get(shop_id)
            .copied()
            .unwrap_or(cfg.fb_daily)
            .max(1);
        let wait_d = (existing_q + add_labor + daily - 1) / daily;
        shop_waits.insert(shop_id, wait_d.max(0) as u32);
        if wait_d > workshop_wait_days {
            workshop_wait_days = wait_d;
            bottleneck_workshop_id = Some(shop_id.to_string());
        }
    }

    let mut component_lines = Vec::with_capacity(comps.len());
    for (c, (source_kind, unit_surcharge, subtotal_surcharge, labor_saved, shop_labor)) in
        comps.iter().zip(raw_lines.into_iter())
    {
        let queue_wait_days = if shop_labor > 0 {
            shop_waits.get(c.shop_id).copied().unwrap_or(0)
        } else {
            0
        };
        component_lines.push(ComponentQuoteLineV2 {
            component_id: c.comp_id.to_string(),
            component_name: c.comp_name.to_string(),
            category: c.cat,
            workshop_id: c.shop_id.to_string(),
            quantity: c.quantity,
            source_kind: source_kind.to_string(),
            unit_surcharge: Milli(unit_surcharge),
            subtotal_surcharge: Milli(subtotal_surcharge),
            labor_saved_hours: labor_saved.max(0) as u32,
            workshop_labor_hours: shop_labor.max(0) as u32,
            queue_wait_days,
        });
    }

    let process_match_bonus = process_match_hits >= cfg.min_hits;
    let proc_bonus_bp = if process_match_bonus {
        cfg.proc_bonus_bp
    } else {
        10_000
    };
    let jig_bp = if has_quick_jig { cfg.jig_bp } else { 10_000 };
    let doc_bp = if is_defense_prime_contract {
        cfg.doc_bp
    } else {
        10_000
    };

    let time_scale_bp = clamp_i64(
        ship_build_time_scale_bp,
        cfg.time_scale_min_bp,
        cfg.time_scale_max_bp,
    );
    let scaled_bp_labor = cfg
        .min_scaled_labor
        .max(mul_bp(bp_labor_hours, time_scale_bp));
    let capped_saved = total_labor_saved.min(scaled_bp_labor / cfg.max_saved_div);
    let net_base_labor = cfg.min_scaled_labor.max(scaled_bp_labor - capped_saved);
    let step1 = mul_bp(net_base_labor, series_learning_bp);
    let mult_triple = proc_bonus_bp * jig_bp * doc_bp;
    let effective_labor_hours = cfg
        .min_eff_labor
        .max(mul_div_round(step1, mult_triple, 1_000_000_000_000));
    let yard_daily = yard_daily.max(1);
    let assembly_days = cfg
        .min_asm_days
        .max((effective_labor_hours + yard_daily - 1) / yard_daily);
    let est_days = (workshop_wait_days + assembly_days).max(1) as u32;

    NativeQuoteTermsOut {
        component_lines,
        total_oem_surcharge: Milli(total_oem_surcharge_milli),
        workshop_wait_days: workshop_wait_days.max(0) as u32,
        bottleneck_workshop_id,
        process_match_bonus,
        effective_labor_hours: effective_labor_hours.max(1) as u32,
        assembly_days: assembly_days.max(1) as u32,
        estimated_build_days: est_days,
    }
}

fn compute_staging_deadline_day_baked(
    data: &CompiledV2Data,
    luts: Option<&sc_v2_data::ops::lut::BakedLutBank>,
    now_day: u64,
    ctr_deadline: Option<u64>,
    estimated_build_days: u32,
) -> u64 {
    let scfg = luts.and_then(|l| l.rule_at("/industry_daily/staging_deadline"));
    let gi = |k: &str, data_ptr: &str, fb: i64| -> i64 {
        let df = data.i64_at(data_ptr, fb);
        scfg.and_then(|v| v.get(k))
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(df)
    };
    let now = now_day as i64;
    let dpm = crate::v2::types::DAYS_PER_MONTH_V2 as i64;
    let def_months = gi(
        "default_staging_months",
        "/shipbuilding/workshops_and_yards/staging_and_salvage/default_staging_months",
        2,
    );
    let base = now + def_months * dpm;
    let Some(cd_u64) = ctr_deadline else {
        return base.max(0) as u64;
    };
    let ctr = cd_u64 as i64;
    if ctr <= now {
        return base.max(0) as u64;
    }
    let safe_stage = (ctr - i64::from(estimated_build_days)).max(0);
    if ctr > base {
        return base.max(safe_stage).max(0) as u64;
    }
    let tight_min_m = gi(
        "tight_staging_min_months",
        "/shipbuilding/workshops_and_yards/staging_and_salvage/tight_staging_min_months",
        1,
    );
    let tight_extra_d = gi(
        "tight_staging_extra_days",
        "/shipbuilding/workshops_and_yards/staging_and_salvage/tight_staging_extra_days",
        5,
    );
    let tight_floor = now + tight_min_m * dpm + tight_extra_d;
    ctr.min(safe_stage.max(tight_floor)).max(0) as u64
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
            let open_svc_bp = world.data().i64_at(
                "/shipbuilding/workshops_and_yards/maturity_and_quote/rolling_stage0_open_service_bp",
                2_000,
            );
            let open_svc = Milli(((st0.service_fee.raw() as i128 * open_svc_bp as i128) / 10_000) as i64);
            let svc_avail = (open_svc - st0.service_released)
                .max(Milli::ZERO)
                .min(world.ledger.balance(&contracts::svc_escrow_account(&pc.id)));
            Some(mat_avail + svc_avail)
        })
        .unwrap_or(Milli::ZERO);
    quote_with_advance_ex(
        world,
        corp_id,
        blueprint_id,
        contract_id,
        deployment_mode,
        channel_pref,
        posted_stage0_advance,
        crate::v2::policy_host::is_in_daily_sim_phase(),
        None,
    )
}

/// Zero-Lua autonomous daily quote entry point for `yard_orders` & daily AI (`DailyLuaCalls == 0`).
pub(super) fn quote_ship_build_jit_daily(
    world: &WorldV2,
    corp_id: &str,
    blueprint_id: &str,
    contract_id: Option<&str>,
    deployment_mode: Option<&str>,
    channel_pref: JitProcurementChannel,
) -> ShipBuildQuoteV2 {
    quote_ship_build_jit_daily_with_plan_ctx(
        world,
        corp_id,
        blueprint_id,
        contract_id,
        deployment_mode,
        channel_pref,
        None,
    )
}

pub(super) fn quote_ship_build_jit_daily_with_plan_ctx(
    world: &WorldV2,
    corp_id: &str,
    blueprint_id: &str,
    contract_id: Option<&str>,
    deployment_mode: Option<&str>,
    channel_pref: JitProcurementChannel,
    pre_plan_ctx: Option<&super::mobilization::OwnedDomesticPlanCtx>,
) -> ShipBuildQuoteV2 {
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
            let open_svc_bp = world.data().i64_at(
                "/shipbuilding/workshops_and_yards/maturity_and_quote/rolling_stage0_open_service_bp",
                2_000,
            );
            let open_svc =
                Milli(((st0.service_fee.raw() as i128 * open_svc_bp as i128) / 10_000) as i64);
            let svc_avail = (open_svc - st0.service_released)
                .max(Milli::ZERO)
                .min(world.ledger.balance(&contracts::svc_escrow_account(&pc.id)));
            Some(mat_avail + svc_avail)
        })
        .unwrap_or(Milli::ZERO);
    quote_with_advance_ex(
        world,
        corp_id,
        blueprint_id,
        contract_id,
        deployment_mode,
        channel_pref,
        posted_stage0_advance,
        true,
        pre_plan_ctx,
    )
}

// Bid feasibility may count the first prepaid hull. Execution always calls
// the public wrapper, so only real posted funds can pay the suppliers.
pub(super) fn quote_with_advance(
    world: &WorldV2,
    corp_id: &str,
    blueprint_id: &str,
    contract_id: Option<&str>,
    deployment_mode: Option<&str>,
    channel_pref: JitProcurementChannel,
    advance: Milli,
) -> ShipBuildQuoteV2 {
    quote_with_advance_ex(
        world,
        corp_id,
        blueprint_id,
        contract_id,
        deployment_mode,
        channel_pref,
        advance,
        crate::v2::policy_host::is_in_daily_sim_phase(),
        None,
    )
}

pub(super) fn quote_with_advance_daily(
    world: &WorldV2,
    corp_id: &str,
    blueprint_id: &str,
    contract_id: Option<&str>,
    deployment_mode: Option<&str>,
    channel_pref: JitProcurementChannel,
    advance: Milli,
) -> ShipBuildQuoteV2 {
    quote_with_advance_ex(
        world,
        corp_id,
        blueprint_id,
        contract_id,
        deployment_mode,
        channel_pref,
        advance,
        true,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn quote_with_advance_with_ctx(
    world: &WorldV2,
    corp_id: &str,
    blueprint_id: &str,
    contract_id: Option<&str>,
    deployment_mode: Option<&str>,
    channel_pref: JitProcurementChannel,
    advance: Milli,
    force_baked: bool,
    pre_plan_ctx: Option<&super::mobilization::OwnedDomesticPlanCtx>,
) -> ShipBuildQuoteV2 {
    quote_with_advance_ex(
        world,
        corp_id,
        blueprint_id,
        contract_id,
        deployment_mode,
        channel_pref,
        advance,
        force_baked,
        pre_plan_ctx,
    )
}

#[allow(clippy::too_many_arguments)]
fn quote_with_advance_ex(
    world: &WorldV2,
    corp_id: &str,
    blueprint_id: &str,
    contract_id: Option<&str>,
    deployment_mode: Option<&str>,
    channel_pref: JitProcurementChannel,
    advance: Milli,
    force_baked: bool,
    pre_plan_ctx: Option<&super::mobilization::OwnedDomesticPlanCtx>,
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
            "尚未建成「{}」（无法承建{}级舰体，请先在船坞扩建对应船台）",
            scale.label_zh(),
            hull_class_zh(bp.hull_class)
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
    let data_arc = world.data_arc();
    let queued_same_bp = corp
        .shipyard_jobs
        .iter()
        .filter(|j| j.blueprint_id == bp.id)
        .count() as u32;
    let series_index = bp.built_count.saturating_add(queued_same_bp);
    let is_prototype_trial = !bp.prototype_tested && series_index == 0;
    let (_mat_bp, series_learning_bp_i64, _rel_bonus) = if force_baked {
        blueprint_maturity_profile_with_bundle(
            world.data(),
            world.try_luts(),
            bp.hull_class,
            bp.prototype_tested,
            bp.built_count,
        )
    } else {
        blueprint_maturity_profile_with_data(
            &data_arc,
            bp.hull_class,
            bp.prototype_tested,
            bp.built_count,
        )
    };

    let mut adjusted_bom = bp.specs.material_bom.clone();
    let yard_daily = yard_effective_daily_labor_with_bundle(
        world.data(),
        world.try_luts(),
        corp,
        scale,
        wf_eff_bp,
    );

    let (
        component_lines,
        total_oem_surcharge,
        workshop_wait_days,
        bottleneck_workshop_id,
        process_match_bonus,
        effective_labor_hours,
        assembly_days,
        estimated_build_days,
    ) = if force_baked {
        let qcfg = BakedQuoteTermsCfg::load(world.data(), world.try_luts());
        let mut native_comps = Vec::with_capacity(bp.specs.part_bom.len());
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
            let mut comp_ref_val = Milli::ZERO;
            for (res, &q) in &cs.unit_bom {
                let p = vic3_economy::domestic_price(world, &corp.host_polity_id, res);
                comp_ref_val += vic3_economy::mul_milli(q, p);
            }
            native_comps.push(NativeQuoteCompInput {
                comp_id: comp_id.as_str(),
                comp_name: comp.name.as_str(),
                cat: comp.category,
                shop_id,
                mode,
                locked_here,
                retool_active,
                proc_matches,
                is_baseline_gen0: comp.is_baseline_gen0,
                comp_ref_val_milli: comp_ref_val.raw(),
                unit_labor_hours: i64::from(cs.unit_labor_hours),
                quantity: qty,
                unit_bom: &cs.unit_bom,
            });
        }
        let mut shop_backlogs_static: BTreeMap<&'static str, u32> = BTreeMap::new();
        for (k, &v) in &backlog_by_shop {
            for cat in ComponentCategory::ALL {
                let sid = cat.workshop_id();
                if sid == k.as_str() {
                    shop_backlogs_static.insert(sid, v);
                    break;
                }
            }
        }
        let mut shop_daily_static: BTreeMap<&'static str, i64> = BTreeMap::new();
        for cat in ComponentCategory::ALL {
            let sid = cat.workshop_id();
            if let Some(w) = corp.workshops.get(sid) {
                shop_daily_static.insert(
                    sid,
                    i64::from(workshop_effective_daily_labor_with_bundle(
                        world.data(),
                        world.try_luts(),
                        corp,
                        w,
                        wf_eff_bp,
                    )),
                );
            }
        }
        let out = evaluate_ship_quote_terms_baked_native(
            &qcfg,
            scale == YardScale::Small,
            i64::from(bp.built_count),
            series_learning_bp_i64,
            i64::from(bp.specs.labor_hours),
            i64::from(world.rules_cfg.ship_build_time_scale_bp),
            corp.unlocked_tooling.contains("imp_quick_jig"),
            corp.doctrine == CorpDoctrine::DefensePrime && contract_id.is_some(),
            i64::from(yard_daily),
            &native_comps,
            &shop_backlogs_static,
            &shop_daily_static,
            &mut adjusted_bom,
        );
        (
            out.component_lines,
            out.total_oem_surcharge,
            out.workshop_wait_days,
            out.bottleneck_workshop_id,
            out.process_match_bonus,
            out.effective_labor_hours,
            out.assembly_days,
            out.estimated_build_days,
        )
    } else {
        // Evaluate every mounted component against its dedicated 1:1 Component Workshop via Layer-2 Lua!
        let mut comp_metas: Vec<(String, String, ComponentCategory, String, u32, BTreeMap<String, Milli>)> =
            Vec::new();
        let mut comps_ctx = Vec::new();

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

            let mut comp_ref_val = Milli::ZERO;
            for (res, &q) in &cs.unit_bom {
                let p = vic3_economy::domestic_price(world, &corp.host_polity_id, res);
                comp_ref_val += vic3_economy::mul_milli(q, p);
            }

            comps_ctx.push(serde_json::json!({
                "workshop_id": shop_id,
                "mode": production_line_mode_key(mode),
                "locked_here": locked_here,
                "retool_active": retool_active,
                "proc_matches": proc_matches,
                "is_baseline_gen0": comp.is_baseline_gen0,
                "comp_ref_val_milli": comp_ref_val.raw(),
                "unit_labor_hours": i64::from(cs.unit_labor_hours),
                "quantity": i64::from(qty),
            }));
            comp_metas.push((
                comp_id.clone(),
                comp.name.clone(),
                comp.category,
                shop_id.to_string(),
                qty,
                cs.unit_bom.clone(),
            ));
        }

        let mut shop_daily_map: BTreeMap<String, i64> = BTreeMap::new();
        for (shop_id, w) in &corp.workshops {
            shop_daily_map.insert(
                shop_id.clone(),
                i64::from(workshop_effective_daily_labor_with_bundle(
                    world.data(),
                    world.try_luts(),
                    corp,
                    w,
                    wf_eff_bp,
                )),
            );
        }
        let shop_backlogs_i64: BTreeMap<String, i64> = backlog_by_shop
            .iter()
            .map(|(k, &v)| (k.clone(), i64::from(v)))
            .collect();

        let quote_lua_ctx = serde_json::json!({
            "is_small_yard": scale == YardScale::Small,
            "built_count": i64::from(bp.built_count),
            "series_learning_bp": series_learning_bp_i64,
            "bp_labor_hours": i64::from(bp.specs.labor_hours),
            "ship_build_time_scale_bp": i64::from(world.rules_cfg.ship_build_time_scale_bp),
            "has_quick_jig": corp.unlocked_tooling.contains("imp_quick_jig"),
            "is_defense_prime_contract": corp.doctrine == CorpDoctrine::DefensePrime && contract_id.is_some(),
            "yard_daily_labor": i64::from(yard_daily),
            "components": comps_ctx,
            "shop_backlogs": shop_backlogs_i64,
            "shop_daily_labors": shop_daily_map,
        });
        let quote_terms = crate::v2::policy_host::eval_world_lua_policy(
            world,
            "shipbuilding/workshops_and_quotes.lua",
            "evaluate_ship_quote_terms",
            &quote_lua_ctx,
        )
        .expect("shipbuilding/workshops_and_quotes.lua:evaluate_ship_quote_terms must evaluate");

        let min_adj_bom_milli = world.data().i64_at(
            "/shipbuilding/workshops_and_yards/maturity_and_quote/min_adjusted_bom_qty_milli",
            500,
        );
        let lua_lines = quote_terms["lines"].as_array().cloned().unwrap_or_default();
        let shop_waits_obj = quote_terms["shop_waits"].as_object();
        let mut component_lines = Vec::with_capacity(comp_metas.len());

        for (idx, (comp_id, comp_name, cat, shop_id, qty, unit_bom)) in
            comp_metas.into_iter().enumerate()
        {
            let lval = lua_lines.get(idx);
            let source_kind = lval
                .and_then(|v| v.get("source_kind"))
                .and_then(|v| v.as_str())
                .unwrap_or("inhouse_flexible_line")
                .to_string();
            let unit_surcharge = Milli(
                lval.and_then(|v| v.get("unit_surcharge_milli"))
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0),
            );
            let subtotal_surcharge = Milli(
                lval.and_then(|v| v.get("subtotal_surcharge_milli"))
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0),
            );
            let labor_saved = lval
                .and_then(|v| v.get("labor_saved_hours"))
                .and_then(|v| v.as_i64())
                .unwrap_or(0)
                .max(0) as u32;
            let shop_labor = lval
                .and_then(|v| v.get("workshop_labor_hours"))
                .and_then(|v| v.as_i64())
                .unwrap_or(0)
                .max(0) as u32;
            let mat_disc_bp = lval
                .and_then(|v| v.get("mat_disc_bp"))
                .and_then(|v| v.as_i64())
                .unwrap_or(0);

            if mat_disc_bp > 0 {
                for (res, &u_q) in &unit_bom {
                    if let Some(entry) = adjusted_bom.get_mut(res) {
                        let disc = Milli(u_q.raw() * (qty as i64)).mul_bp_floor(mat_disc_bp);
                        *entry = (*entry - disc).max(Milli(min_adj_bom_milli));
                    }
                }
            }

            let queue_wait_days = if shop_labor > 0 {
                shop_waits_obj
                    .and_then(|m| m.get(&shop_id))
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0)
                    .max(0) as u32
            } else {
                0
            };

            component_lines.push(ComponentQuoteLineV2 {
                component_id: comp_id,
                component_name: comp_name,
                category: cat,
                workshop_id: shop_id,
                quantity: qty,
                source_kind,
                unit_surcharge,
                subtotal_surcharge,
                labor_saved_hours: labor_saved,
                workshop_labor_hours: shop_labor,
                queue_wait_days,
            });
        }

        let total_oem_surcharge = Milli(
            quote_terms["components_oem_surcharge_milli"]
                .as_i64()
                .unwrap_or(0),
        );
        let workshop_wait_days = quote_terms["workshop_wait_days"]
            .as_i64()
            .unwrap_or(0)
            .max(0) as u32;
        let bottleneck_raw = quote_terms["bottleneck_workshop_id"]
            .as_str()
            .unwrap_or("");
        let bottleneck_workshop_id = if bottleneck_raw.is_empty() {
            None
        } else {
            Some(bottleneck_raw.to_string())
        };
        let process_match_bonus = quote_terms["process_match_bonus"]
            .as_bool()
            .unwrap_or(false);
        let effective_labor_hours = quote_terms["effective_labor_hours"]
            .as_i64()
            .unwrap_or(30)
            .max(1) as u32;
        let assembly_days = quote_terms["assembly_days"]
            .as_i64()
            .unwrap_or(3)
            .max(1) as u32;
        let estimated_build_days = quote_terms["estimated_build_days"]
            .as_i64()
            .unwrap_or(i64::from(workshop_wait_days.saturating_add(assembly_days)))
            .max(1) as u32;
        (
            component_lines,
            total_oem_surcharge,
            workshop_wait_days,
            bottleneck_workshop_id,
            process_match_bonus,
            effective_labor_hours,
            assembly_days,
            estimated_build_days,
        )
    };

    // JIT live material quote with shared decreasing Polity subsidy budget (B3)!
    let (material_lines, materials_total, tariff_net_total) =
        vic3_economy::jit_quote_materials_batch_with_plan_ctx(
            world,
            corp_id,
            &adjusted_bom,
            channel_pref,
            contract_id,
            pre_plan_ctx,
        )
        .unwrap_or_default();

    let mut concession_savings = Milli::ZERO;
    for ml in &material_lines {
        if ml.channel == "blocked" {
            let note = ml.note.trim();
            if note.is_empty() {
                errors.push(format!("{}订货受阻", ml.resource_id));
            } else {
                errors.push(format!("订货受阻：{}", note));
            }
        }
        if ml.concession_credit_qty.raw() > 0 {
            let ref_p = vic3_economy::domestic_price(world, &corp.host_polity_id, &ml.resource_id);
            concession_savings += vic3_economy::mul_milli(ml.concession_credit_qty, ref_p);
        }
    }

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
    use std::fmt::Write as _;
    let mut sig = String::with_capacity(256);
    let _ = write!(
        &mut sig,
        // Bind the settlement period and active rules, not the day a player opened the drawer.
        "v24|{}|{}|{}|{:?}|{:?}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
        corp_id,
        bp.id,
        bp.created_day,
        scale,
        channel_pref,
        contract_id.unwrap_or("-"),
        world.clock.month_index(),
        world.rules_cfg.lua_revision,
        berths,
        busy_on_scale,
        effective_labor_hours,
        workshop_wait_days,
        assembly_days,
        grand_total_cash_due.raw(),
    );
    for cl in &component_lines {
        let _ = write!(
            &mut sig,
            "|C:{}:{}:{}:{}",
            cl.component_id, cl.source_kind, cl.subtotal_surcharge.raw(), cl.workshop_labor_hours
        );
    }
    for ml in &material_lines {
        let _ = write!(
            &mut sig,
            "|M:{}:{}:{}:{}:{}",
            ml.resource_id,
            ml.channel,
            ml.concession_credit_qty.raw(),
            ml.order_qty.raw(),
            ml.subtotal.raw()
        );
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
    start_ship_build_v2_ex(
        world,
        corp_id,
        blueprint_id,
        contract_id,
        lot_id,
        house_deal_id,
        deployment_mode,
        hull_custom_name,
        procurement_channel,
        max_quote_total,
        expected_quote_hash,
        crate::v2::policy_host::is_in_daily_sim_phase(),
        None,
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn start_ship_build_v2_daily(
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
    precomputed_quote: Option<ShipBuildQuoteV2>,
) -> Result<String, CoreError> {
    start_ship_build_v2_ex(
        world,
        corp_id,
        blueprint_id,
        contract_id,
        lot_id,
        house_deal_id,
        deployment_mode,
        hull_custom_name,
        procurement_channel,
        max_quote_total,
        expected_quote_hash,
        true,
        precomputed_quote,
    )
}

#[allow(clippy::too_many_arguments)]
fn start_ship_build_v2_ex(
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
    force_baked: bool,
    precomputed_quote: Option<ShipBuildQuoteV2>,
) -> Result<String, CoreError> {
    let mut migrated_in_place = false;
    if let Some(c) = world.corps.get(corp_id) {
        if is_corp_migrated_v23_fast(c) {
            let expected_bays: u32 = c.assembly_yards.values().map(|y| y.berths).sum();
            if c.shipyard_bays != expected_bays {
                if let Some(cm) = world.corps.get_mut(corp_id) {
                    cm.shipyard_bays = expected_bays;
                }
            }
            migrated_in_place = true;
        }
    }
    if !migrated_in_place {
        let rng_secret = world.rng_secret.clone();
        let migration_data = world.data_arc();
        if let Some(c) = world.corps.get_mut(corp_id) {
            migrate_corp_v23_with_data(&migration_data, c, &rng_secret);
        }
    }

    let channel_pref = procurement_channel.unwrap_or(JitProcurementChannel::AutoCheapest);
    let quote = match precomputed_quote {
        Some(q) if migrated_in_place => q,
        _ => {
            if force_baked {
                quote_ship_build_jit_daily(
                    world,
                    corp_id,
                    blueprint_id,
                    contract_id,
                    deployment_mode,
                    channel_pref,
                )
            } else {
                quote_ship_build_jit(
                    world,
                    corp_id,
                    blueprint_id,
                    contract_id,
                    deployment_mode,
                    channel_pref,
                )
            }
        }
    };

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
    let ctr_deadline = contract_id
        .and_then(|cid| world.contracts.procurements.get(cid))
        .map(|ctr| ctr.deadline_day);
    let staging_deadline_day = if force_baked {
        compute_staging_deadline_day_baked(
            world.data(),
            world.try_luts(),
            now_day,
            ctr_deadline,
            quote.estimated_build_days,
        )
    } else {
        let stage_ctx = serde_json::json!({
            "now_day": now_day as i64,
            "days_per_month": crate::v2::types::DAYS_PER_MONTH_V2 as i64,
            "has_contract": ctr_deadline.is_some(),
            "contract_deadline_day": ctr_deadline.unwrap_or(0) as i64,
            "estimated_build_days": i64::from(quote.estimated_build_days),
        });
        crate::v2::policy_host::eval_world_lua_policy(
            world,
            "shipbuilding/workshops_and_quotes.lua",
            "compute_staging_deadline_day",
            &stage_ctx,
        )?
        .get("staging_deadline_day")
        .and_then(|v| v.as_i64())
        .unwrap_or((now_day + 2 * crate::v2::types::DAYS_PER_MONTH_V2) as i64)
        .max(0) as u64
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
    let private = contract_id.is_none()
        && house_deal_id.is_none()
        && deployment_mode != Some("pitch_prototype");
    let (mat_paid, stock_basis, materials_due) = if quote.can_stage {
        let res = lock_inputs(world, corp_id, contract_id, &job_id, &quote)?;
        super::locked_supply::create_purchase_orders_for_job(
            world,
            corp_id,
            &job_id,
            staging_deadline_day,
            &quote,
        );
        res
    } else if private {
        let (paid, basis) = vic3_economy::reserve_inputs(
            world,
            corp_id,
            &job_id,
            &adjusted_demands,
            quote.channel_mode,
        )?;
        (paid, basis, BTreeMap::new())
    } else {
        let (paid, _, _, basis) = vic3_economy::settle_jit(
            world,
            corp_id,
            &adjusted_demands,
            quote.channel_mode,
            contract_id,
            &format!("自动订料 {}", bp.name),
            vic3_economy::JitUse::Consume,
        )?;
        (paid, basis, BTreeMap::new())
    };

    // 2. Settle OEM / flexible-line setup surcharge (`Corp -> Households`)
    if private {
        let total = u64::from(quote.effective_labor_hours)
            + quote
                .component_lines
                .iter()
                .map(|cl| u64::from(cl.workshop_labor_hours))
                .sum::<u64>();
        work_orders::hold(
            world,
            &job_id,
            AccountId::Corp(corp_id.into()),
            AccountId::Households(host_polity),
            quote.components_oem_surcharge,
            total.max(1),
            format!("{} 加工费托管", bp.name),
        )?;
        world.ledger.work_funds.get_mut(&job_id).unwrap().inputs = adjusted_demands;
    } else if quote.components_oem_surcharge.raw() > 0 {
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

/// Cancel a private build without paying scrap value for returned materials.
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

    if !job.can_cancel() {
        return Err(CoreError::InvalidAction(
            "国家军购合同、原型机托管合同或已付款直单不可自行拆解取消".into(),
        ));
    }

    // Cancel any remaining linked material purchase orders & refund unspent prepaid funds
    // (in-transit batches remain tracked and land in Corp HQ stock for full physical conservation).
    let mut po_notes = Vec::new();
    let hq_loc = LocationId::System(world.corps[corp_id].hq_system_id.clone());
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

    let corp = &world.corps[corp_id];
    let left = u64::from(job.total_labor.saturating_sub(job.completed_labor))
        + corp
            .workshop_tasks
            .iter()
            .filter(|t| t.ship_job_id == job_id)
            .map(|t| u64::from(t.total_labor.saturating_sub(t.completed_labor)))
            .sum::<u64>();
    let materials = vic3_economy::return_inputs(world, corp_id, job_id, &job.materials_due)?;
    let processing = if world.ledger.work_funds.contains_key(job_id) {
        work_orders::settle(&mut world.ledger, job_id, left)?
    } else {
        Milli::ZERO
    };
    let corp = world.corps.get_mut(corp_id).unwrap();
    corp.monthly_cogs_acc -= materials + processing;
    for (res, qty) in &job.locked_unused_stock {
        world.assets.add_stock(
            OwnerId::Corp(corp_id.into()),
            LocationId::System(corp.hq_system_id.clone()),
            super::types::ItemKey::resource(res),
            None,
            *qty,
        )?;
    }
    corp.shipyard_jobs.retain(|j| j.id != job_id);
    corp.workshop_tasks.retain(|t| t.ship_job_id != job_id);
    Ok(format!(
        "已取消造船 {job_id}，未结预付款退回，已交付材料归入总部库存"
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
    let migration_data = world.data_arc();
    if let Some(c) = world.corps.get_mut(corp_id) {
        migrate_corp_v23_with_data(&migration_data, c, &rng_secret);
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

    // Zero-clone preflight check BEFORE `world.clone()`: verify existing blueprint & JIT quote.
    let preflight_bp = world.corps.get(corp_id).and_then(|c| {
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
    if let Some(ref pre_bp_id) = preflight_bp {
        let q = quote_with_advance(
            world,
            corp_id,
            pre_bp_id,
            None,
            Some("house_deal"),
            JitProcurementChannel::AutoCheapest,
            pay,
        );
        if !q.valid && !q.can_stage {
            return Err(CoreError::InvalidAction(format!(
                "无法开造贵族订单「{}」：{}",
                q.blueprint_name,
                q.errors.join("；")
            )));
        }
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
            let data_arc = world.data_arc();
            let synth_mat = data_arc.u32_at(
                "/shipbuilding/workshops_and_yards/maturity_and_quote/house_synth_maturity_bp",
                1_000,
            );
            let slots = synthesize_slots_for_role_with_data(
                &data_arc,
                world.corps.get(corp_id),
                deal.hull_class,
                "balanced",
            );
            let specs = evaluate_modular_blueprint_specs_with_data(
                &data_arc,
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
                        maturity_bp: synth_mat,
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
    let heat_add = world.data().u32_at(
        "/shipbuilding/workshops_and_yards/staging_and_salvage/house_contraband_smuggling_heat_add_bp",
        2_200,
    );
    let heat_max = world.data().u32_at(
        "/shipbuilding/workshops_and_yards/staging_and_salvage/smuggling_heat_max_bp",
        10_000,
    );
    let corp = world.corps.get_mut(corp_id).unwrap();
    corp.monthly_revenue_acc += pay;
    if deal.is_arms_contraband && !world.charter.arms_export {
        corp.smuggling_heat_bp = (corp.smuggling_heat_bp + heat_add).min(heat_max);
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
    let ind_params = IndustryDailyParams::from_world(world);
    let grace_days = ind_params.contract_overdue_grace_days;
    let forfeit_salvage_bp = ind_params.default_forfeit_salvage_bp;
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
                && now_day > pc.deadline_day.saturating_add(grace_days)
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
                        forfeited_wip_salvage += j.bom_cost_paid.mul_bp_floor(forfeit_salvage_bp);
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
    let rules_data = world.data_arc();
    let rules_luts = world
        .runtime_luts
        .clone()
        .expect("WorldV2.runtime_luts must be bound");
    let ind_params = IndustryDailyParams::from_world(world);

    let mut notes = Vec::new();
    work_orders::step_infra(world, &mut notes)?;
    let now_day = world.clock.day;
    const PAR_CORP_DAILY_THRESHOLD: usize = 32;
    let needs_corp_migration = if now_day <= 1 || now_day % crate::v2::types::DAYS_PER_MONTH_V2 == 0 {
        world.corps.values().any(|corp| {
            !is_corp_migrated_v23_fast(corp)
                || corp.shipyard_bays != corp.assembly_yards.values().map(|y| y.berths).sum::<u32>()
        })
    } else {
        world.corps.values().any(|corp| {
            corp.science.physics_laws.is_empty()
                || corp.assembly_yards.is_empty()
                || corp.workshops.len() < ComponentCategory::ALL.len()
                || corp.shipyard_bays != corp.assembly_yards.values().map(|y| y.berths).sum::<u32>()
        })
    };
    if needs_corp_migration {
        let rng_secret = world.rng_secret.clone();
        if world.corps.len() >= PAR_CORP_DAILY_THRESHOLD {
            let mut corps: Vec<&mut CorpState> = world.corps.values_mut().collect();
            crate::v2::daily_pool::daily_par_for_each_mut(&mut corps, |corp| {
                migrate_corp_v23_with_data(&rules_data, *corp, &rng_secret);
            });
        } else {
            for corp in world.corps.values_mut() {
                migrate_corp_v23_with_data(&rules_data, corp, &rng_secret);
            }
        }
    }

    let corp_ids: Vec<String> = world.corps.keys().cloned().collect();
    let pre_corp_inputs: Vec<(String, u32, [u32; 3])> = if corp_ids.len() >= PAR_CORP_DAILY_THRESHOLD {
        let world_ref: &WorldV2 = &*world;
        crate::v2::daily_pool::daily_par_map(&corp_ids, |cid| {
            let c = &world_ref.corps[cid];
            let wf = compute_corp_workforce_efficiency_bp_with_params(world_ref, &ind_params, c);
            let yr = ind_params.all_yard_daily_labor(c, wf);
            (cid.clone(), wf, yr)
        })
    } else {
        corp_ids
            .iter()
            .map(|cid| {
                let c = &world.corps[cid];
                let wf = compute_corp_workforce_efficiency_bp_with_params(&*world, &ind_params, c);
                let yr = ind_params.all_yard_daily_labor(c, wf);
                (cid.clone(), wf, yr)
            })
            .collect()
    };

    let mut supply_cache = crate::v2::locked_supply::DailySupplyCache::build_for_day(world);
    let mut active_procurements_by_corp: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for p in world.contracts.procurements.values() {
        if p.seller_is_player_corp && p.status == ProcurementStatus::Active {
            active_procurements_by_corp
                .entry(p.seller_id.clone())
                .or_default()
                .push(p.id.clone());
        }
    }

    let layup_trigger_days = ind_params.layup_trigger_days;
    let stage_p1_max = ind_params.stage_p1_max;
    let stage_p2_max = ind_params.stage_p2_max;
    let legacy_prog_pct = ind_params.legacy_prog_pct;
    let completed_rel_cap_bp = ind_params.completed_rel_cap_bp;
    let deck_default_integrity_bp = ind_params.deck_default_integrity_bp;
    let house_retreat_bp = ind_params.house_retreat_bp;
    let house_infra_add_bp = ind_params.house_infra_add_bp;
    let house_infra_cap_bp = ind_params.house_infra_cap_bp;
    let mut any_delivery_completed = false;

    for (cid, pre_wf_eff_bp, pre_yard_rates) in pre_corp_inputs {
        yard_orders::stage_with_supply_cache(
            world,
            &cid,
            &mut supply_cache,
            Some(
                active_procurements_by_corp
                    .get(&cid)
                    .map(Vec::as_slice)
                    .unwrap_or(&[]),
            ),
            &mut notes,
        )?;
        let (wf_eff_bp, yard_rates) = if any_delivery_completed {
            world
                .corps
                .get(&cid)
                .map(|c| {
                    let wf =
                        compute_corp_workforce_efficiency_bp_with_params(world, &ind_params, c);
                    (wf, ind_params.all_yard_daily_labor(c, wf))
                })
                .unwrap_or((10_000, pre_yard_rates))
        } else {
            (pre_wf_eff_bp, pre_yard_rates)
        };

        // 1. Tick 7 Component Workshops: decrement retool cooldowns & advance real finite-capacity FIFO queues!
        let mut progress_milestones: Vec<(String, String)> = Vec::new();
        let mut completed_builds: Vec<(ShipyardJobV2, BlueprintV2, String, bool)> = Vec::new();

        let (pending, blocked_job_ids, host_polity, old_jobs) =
            if let Some(corp) = world.corps.get_mut(&cid) {
                corp.last_workforce_eff_bp = wf_eff_bp;

                for w in corp.workshops.values_mut() {
                    if w.retool_days_left > 0 {
                        w.retool_days_left -= 1;
                    }
                }
                if corp.workshop_tasks.is_empty() && corp.shipyard_jobs.is_empty() {
                    continue;
                }

                let pending: BTreeSet<String> = corp
                    .shipyard_jobs
                    .iter()
                    .filter(|j| !j.materials_due.is_empty() || j.is_in_layup_mooring())
                    .map(|j| j.id.clone())
                    .collect();

                if !corp.workshop_tasks.is_empty() {
                    let mut shop_daily_budget: BTreeMap<String, u32> = BTreeMap::new();
                    for (wid, w) in &corp.workshops {
                        let cap = ind_params.workshop_effective_daily_labor(corp, w, wf_eff_bp);
                        shop_daily_budget.insert(wid.clone(), cap);
                    }

                    let mut still_pending_tasks = Vec::with_capacity(corp.workshop_tasks.len());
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
                            if let Some(comp) =
                                corp.science.components.get_mut(&task.component_id)
                            {
                                comp.built_units = comp.built_units.saturating_add(task.quantity);
                            }
                        } else {
                            still_pending_tasks.push(task);
                        }
                    }
                    corp.workshop_tasks = still_pending_tasks;
                }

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
            vic3_economy::commit_inputs(&mut world.ledger, &job.id)?;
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

            let daily_rate = {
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
                yard_rates[yard_scale_idx(sc)]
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
                                if hold_days == layup_trigger_days {
                                    notes.push(format!(
                                        "[CORP_ONLY] 合同 {ctr_id} 在建船体 `{}` 断供已满 {layup_trigger_days} 天，现可拖入轨道封存锚地 (LayupMooring) 释放主干船台",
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
                        job.stage_index = if new_pct <= stage_p1_max {
                            1
                        } else if new_pct <= stage_p2_max {
                            2
                        } else {
                            3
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
                job.stage_index = if new_pct <= stage_p1_max {
                    1
                } else if new_pct <= stage_p2_max {
                    2
                } else {
                    3
                };
                if prev_pct < legacy_prog_pct && new_pct >= legacy_prog_pct {
                    if let (Some(ctr_id), Some(lid)) = (&job.contract_id, &job.lot_id) {
                        progress_milestones.push((ctr_id.clone(), lid.clone()));
                    }
                }
            }

            if job.completed_labor >= job.total_labor {
                work_orders::settle(&mut world.ledger, &job.id, 0)?;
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
                        let (mat_bp, _, _) = blueprint_maturity_profile_with_bundle(
                            &rules_data,
                            Some(&rules_luts),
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
                        let (mat_bp, _, rel_bonus) = blueprint_maturity_profile_with_bundle(
                            &rules_data,
                            Some(&rules_luts),
                            snap.hull_class,
                            snap.prototype_tested,
                            snap.built_count,
                        );
                        snap.maturity_bp = mat_bp;
                        snap.specs.reliability_bp =
                            (snap.specs.reliability_bp + rel_bonus).min(completed_rel_cap_bp);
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

        let had_completed_builds = !completed_builds.is_empty();
        if had_completed_builds {
            any_delivery_completed = true;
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
                    .unwrap_or_else(|| crate::v2::ship::deck_layout_from_legacy_with_data(&rules_data, &layout));
                let rt = crate::v2::ship::init_ship_deck_runtime_state_with_data(
                    &rules_data, &rules_luts,
                    deck_l,
                    deck_default_integrity_bp,
                    &[],
                );
                world.assets.ship_deck_states.insert(ship_id.clone(), rt);
                let eval = bp.block_eval.clone().unwrap_or_else(|| {
                    crate::v2::ship_blocks::evaluate_macro_block_layout_with_data(
                        &rules_data,
                        world.corps.get(&cid),
                        &layout,
                    )
                });
                world.assets.ship_block_layouts.insert(ship_id.clone(), layout);
                world.assets.ship_block_evals.insert(ship_id.clone(), eval);
            } else if let Some(eval) = bp.block_eval.clone() {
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
                let retreat_bp = world.data().u16_at(
                    "/economy/finance_contracts_supply/rfq_and_requisition/capital_fleet_retreat_threshold_bp",
                    3_500,
                );
                let buyer_cap_sys = world
                    .polities
                    .get(&buyer)
                    .map(|p| p.capital_system_id.clone())
                    .unwrap_or_default();
                if let Some(s) = world.assets.ships.get_mut(&ship_id) {
                    s.location = LocationId::System(buyer_cap_sys.clone());
                }
                let existing_fid = world.polities.get(&buyer).and_then(|pol| {
                    pol.fleets
                        .values()
                        .find(|f| f.owner_house.is_none() && f.system_id == buyer_cap_sys)
                        .or_else(|| pol.fleets.values().find(|f| f.owner_house.is_none()))
                        .map(|f| f.id.clone())
                });
                let target_fid = match existing_fid {
                    Some(fid) => fid,
                    None => {
                        let fid = world.ids.alloc("flt");
                        if let Some(pol) = world.polities.get_mut(&buyer) {
                            pol.fleets.insert(
                                fid.clone(),
                                FleetV2 {
                                    id: fid.clone(),
                                    name: "帝国首都舰队".into(),
                                    owner_polity: buyer.clone(),
                                    owner_house: None,
                                    system_id: buyer_cap_sys,
                                    route: vec![],
                                    travel_days_left: 0,
                                    ship_ids: vec![],
                                    doctrine: FleetDoctrine::BattleLine,
                                    retreat_threshold_bp: u32::from(retreat_bp),
                                },
                            );
                        }
                        fid
                    }
                };
                if let Some(pol) = world.polities.get_mut(&buyer) {
                    if let Some(flt) = pol.fleets.get_mut(&target_fid) {
                        flt.ship_ids.push(ship_id.clone());
                    }
                }
                if let Some(s) = world.assets.ships.get_mut(&ship_id) {
                    s.fleet_id = Some(target_fid);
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
                        let fid = if let Some(existing_fid) = world.governance.houses[house_id]
                            .fleet_id
                            .clone()
                            .filter(|fid| {
                                world
                                    .polities
                                    .get(&house_pol)
                                    .is_some_and(|pol| pol.fleets.contains_key(fid))
                            })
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
                                        retreat_threshold_bp: house_retreat_bp,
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
                        crate::v2::ship_cohorts::disembark_all_cohorts_to_origin_pools(
                            world, &ship_id,
                        )?;
                        crate::v2::force_transfer::finalize_ship_removal(
                            world,
                            &ship_id,
                            "house_civilian_infra_delivery",
                        );
                        world.assets.ships.remove(&ship_id);
                        world.assets.ship_cohorts.remove(&ship_id);
                        world.assets.ship_maintenance.remove(&ship_id);
                        if let Some(pl) = world.galaxy.planets.get_mut(planet_id) {
                            pl.infra_score_bp =
                                (pl.infra_score_bp + house_infra_add_bp).min(house_infra_cap_bp);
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
        if had_completed_builds {
            supply_cache.invalidate_routes();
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
    let migration_data = world.data_arc();
    if let Some(c) = world.corps.get_mut(corp_id) {
        migrate_corp_v23_with_data(&migration_data, c, &rng_secret);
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

    let layup_trigger_days = world.data().workshops_and_yards.layup_trigger_days.max(1);
    let layup_foreclosure_days = world.data().workshops_and_yards.layup_foreclosure_days.max(1);
    if !resume_to_slipway {
        if sched.in_layup_mooring {
            return Err(CoreError::InvalidAction(
                "该在建船体已处于轨道封存锚地 (LayupMooring)".into(),
            ));
        }
        if !sched.funding_hold || sched.funding_hold_days < layup_trigger_days {
            return Err(CoreError::InvalidAction(format!(
                "买方断供停工满 {layup_trigger_days} 天方可拖入轨道封存锚地（当前断供 {} 天）",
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
            "已将断供船体 `{job_id}` 拖入轨道封存锚地（已释放「{}」主干泊位，满 {layup_foreclosure_days} 天可依法收归船厂）",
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
    let rules_data = world.data_arc();
    let rules_luts = world.runtime_luts.clone().expect("bound simulation LUTs");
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
    let foreclosure_days = world.data().workshops_and_yards.layup_foreclosure_days.max(1);
    let foreclosure_months = foreclosure_days / 30;
    if sched.funding_hold_days < foreclosure_days {
        return Err(CoreError::InvalidAction(format!(
            "轨道封存断供未满 {foreclosure_days} 天（{foreclosure_months} 个月，当前 {} 天），尚不可执行留置没收",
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

    let min_progress_bp = world
        .data()
        .i64_at(
            "/shipbuilding/workshops_and_yards/staging_and_salvage/foreclose_min_progress_bp",
            1_000,
        )
        .clamp(1, 10_000) as u128;
    let deck_default_integrity_bp = world.data().u32_at(
        "/shipbuilding/workshops_and_yards/staging_and_salvage/deck_init_default_integrity_bp",
        45_000,
    );
    let ship_id = world.ids.alloc("shp");
    let progress_bp = (((job.completed_labor as u128) * 10_000) / (job.total_labor.max(1) as u128))
        .clamp(min_progress_bp, 10_000) as i128;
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
            .unwrap_or_else(|| crate::v2::ship::deck_layout_from_legacy_with_data(&rules_data, &layout));
        let rt =
            crate::v2::ship::init_ship_deck_runtime_state_with_data(&rules_data, &rules_luts, deck_l, i64::from(deck_default_integrity_bp), &[]);
        world.assets.ship_deck_states.insert(ship_id.clone(), rt);
        let eval = bp.block_eval.clone().unwrap_or_else(|| {
            crate::v2::ship_blocks::evaluate_macro_block_layout_with_data(
                &rules_data,
                world.corps.get(corp_id),
                &layout,
            )
        });
        world.assets.ship_block_layouts.insert(ship_id.clone(), layout);
        world.assets.ship_block_evals.insert(ship_id.clone(), eval);
    } else if let Some(eval) = bp.block_eval.clone() {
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
    fn jit_lock_survives_ordinary_ticks_but_not_settlement_or_rule_reload() {
        let mut w = world();
        let cid = w.player_corp_id.clone();
        let bp = "bp_corvette_mk1";
        let quote = |w: &WorldV2| {
            quote_ship_build_jit(w, &cid, bp, None, Some("export"), JitProcurementChannel::AutoCheapest)
        };
        let first = quote(&w);
        assert!(first.valid && first.affordable);
        for _ in 0..3 {
            crate::v2::engine::step_day_v2(&mut w, &Default::default()).unwrap();
            assert_eq!(quote(&w).quote_hash, first.quote_hash);
        }
        let submit = |w: &mut WorldV2| {
            start_ship_build_v2(w, &cid, bp, None, None, None, Some("export"), None,
                None, Some(first.grand_total_cash_due), Some(&first.quote_hash))
        };
        let mut changed = w.clone();
        changed.rules_cfg.lua_revision += 1;
        let tx = changed.ledger.tx_count;
        assert!(submit(&mut changed).unwrap_err().to_string().contains("QuoteStale"));
        changed.rules_cfg.lua_revision = w.rules_cfg.lua_revision;
        changed.clock.day += crate::v2::types::DAYS_PER_MONTH_V2;
        assert!(submit(&mut changed).unwrap_err().to_string().contains("QuoteStale"));
        assert_eq!(changed.ledger.tx_count, tx);
        assert!(changed.corps[&cid].shipyard_jobs.is_empty());
        submit(&mut w).unwrap();
        w.ledger.verify_invariants().unwrap();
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
    let mut partial = w.clone();
    cancel_ship_build(&mut partial, &cid, &jid).unwrap();
    assert_eq!(partial.assets.stock(&corp, &loc, &item, None), first);
    assert!(
        partial.corps[&cid].shipyard_jobs.is_empty()
            && partial.corps[&cid].workshop_tasks.is_empty()
    );
    assert!(partial
        .ledger
        .material_orders
        .values()
        .filter(|p| p.job_id == jid)
        .all(|p| p.pending_qty == Milli::ZERO));
    partial.ledger.verify_invariants().unwrap();
        w.assets.add_stock(market, loc.clone(), item.clone(), None, withheld).unwrap();
        yard_orders::stage(&mut w,&cid,&mut vec![]).unwrap();
        assert!(w.corps[&cid].shipyard_jobs[0].materials_due.is_empty());
        assert_eq!(w.assets.stock(&corp,&loc,&item,None),Milli::ZERO);
        assert_eq!(before - w.ledger.balance(&cash), total);
        assert_eq!(w.corps[&cid].monthly_cogs_acc - cogs, total);
        assert_eq!(w.corps[&cid].shipyard_jobs[0].bom_cost_paid, total);
        let job_id = w.corps[&cid].shipyard_jobs[0].id.clone();
        cancel_ship_build(&mut w, &cid, &job_id).unwrap();
        assert_eq!(w.assets.stock(&corp,&loc,&item,None),need);
        assert_eq!(w.ledger.balance(&cash), before - total + first_quote.components_oem_surcharge);
        w.ledger.verify_invariants().unwrap();
    }

    #[cfg(feature = "lua-runtime")]
    #[test]
    fn workshops_json_and_lua_hot_reload_changes_ship_quote_and_upgrade_live() {
        use crate::v2::policy_host::PolicyHost;

        let mut w = world();
        let cid = w.player_corp_id.clone();
        let bp = "bp_corvette_mk1";

        let base_quote =
            quote_ship_build_jit(&w, &cid, bp, None, None, JitProcurementChannel::AutoCheapest);
        assert!(base_quote.valid, "{:?}", base_quote.errors);
        assert!(base_quote.components_oem_surcharge > Milli::ZERO);

        // Override BOTH `workshops_and_yards.json` AND `workshops_and_quotes.lua` on disk and hot-reload!
        let tmp_root = std::env::temp_dir().join(format!(
            "sc_opt2_workshops_hotreload_{}",
            std::process::id()
        ));
        let data_dir = tmp_root.join("data");
        let scripts_dir = tmp_root.join("scripts");
        std::fs::create_dir_all(data_dir.join("shipbuilding")).unwrap();
        std::fs::create_dir_all(scripts_dir.join("shipbuilding")).unwrap();

        let base_bundle = CompiledV2Data::official_base();
        let mut ws_json = base_bundle
            .merged_json_root
            .pointer("/shipbuilding/workshops_and_yards")
            .cloned()
            .expect("official_base has /shipbuilding/workshops_and_yards");
        ws_json["construction"]["days"]["workshop"]["2"] = serde_json::json!(17);
        ws_json["construction"]["unbuilt_refund_bp"] = serde_json::json!(8000);
        ws_json["flexible_job_shop_markup_bp"] = serde_json::json!(15000);
        ws_json["workshop_upgrade_costs_cr"] = serde_json::json!([111, 222, 333]);
        std::fs::write(
            data_dir.join("shipbuilding/workshops_and_yards.json"),
            serde_json::to_string_pretty(&ws_json).unwrap(),
        )
        .unwrap();

        let orig_lua = base_bundle
            .lua_sources
            .get("shipbuilding/workshops_and_quotes.lua")
            .expect("official_base has shipbuilding/workshops_and_quotes.lua");
        let mod_lua = orig_lua.replace(
            "effective_labor_hours = effective_labor_hours,",
            "effective_labor_hours = effective_labor_hours * 2,",
        );
        assert_ne!(orig_lua, &mod_lua);
        std::fs::write(
            scripts_dir.join("shipbuilding/workshops_and_quotes.lua"),
            mod_lua,
        )
        .unwrap();

        let mod_data = CompiledV2Data::load_from_dirs(&data_dir, &scripts_dir, &[])
            .expect("hot-reloaded workshops JSON + Lua bundle must compile cleanly");
        let _ = std::fs::remove_dir_all(&tmp_root);

        let mod_host = crate::v2::policy_host::V2LuaPolicyHost::compile_and_bake(mod_data.clone())
            .expect("hot-reloaded workshops bundle must bake cleanly");
        let rules_cfg = w.rules_cfg.clone();
        crate::v2::engine::update_runtime_bundle_v2(&mut w, mod_data, mod_host.luts(), rules_cfg);

        let mod_quote =
            quote_ship_build_jit(&w, &cid, bp, None, None, JitProcurementChannel::AutoCheapest);
        assert!(
            mod_quote.components_oem_surcharge > base_quote.components_oem_surcharge,
            "JSON override flexible_job_shop_markup_bp 10800 -> 15000 must raise surcharge live ({:?} vs {:?})",
            mod_quote.components_oem_surcharge,
            base_quote.components_oem_surcharge
        );
        assert_eq!(
            mod_quote.effective_labor_hours,
            base_quote.effective_labor_hours * 2,
            "Lua formula edit doubling effective_labor_hours must take effect live without recompiling Rust"
        );
        assert_ne!(mod_quote.quote_hash, base_quote.quote_hash);

        let bal_before = w.ledger.balance(&AccountId::Corp(cid.clone()));
        upgrade_workshop(&mut w, &cid, "propulsion_shop").unwrap();
        let job=&w.corps[&cid].infra_build_queue[0];
        assert_eq!(job.total_days,17);
        assert_eq!(w.ledger.work_funds[&job.id].refund(10), Milli(111_000*10*8/170));
        let bal_after = w.ledger.balance(&AccountId::Corp(cid));
        assert_eq!(
            bal_before - bal_after,
            Milli::from_int(111),
            "Workshop Lv1->Lv2 upgrade must charge overridden 111 Cr from workshops_and_yards.json"
        );
        assert_eq!(w.daily_lua_calls, 0);
        w.ledger.verify_invariants().unwrap();
    }
}
